//! Producer thread state, WASAPI output open/fallback lifecycle, stream loader spawning, and main loop.

use super::{
    AudioBackend, BeatsAudioSource, EngineCmd, EngineEvent, ResolvedStream,
    RodioWasapiSharedBackend, SpscAudioRing, StreamResolver, TrackSource,
};
use crate::audio::analyzer::SharedAnalyzer;
use crate::audio::decoder::{open_decoder, open_ytdlp_pipe_decoder, AudioDecoder};
use crate::audio::dsp::{DspChain, DspParams, LinearResampler};
use crate::audio::wasapi_exclusive::WasapiExclusiveBackend;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

pub(super) struct PendingStreamLoad {
    pub(super) load_id: u64,
    pub(super) src: TrackSource,
    pub(super) start_sec: f64,
    pub(super) tier: u8,
    pub(super) cancel: Arc<AtomicBool>,
    pub(super) seek_bits: Arc<AtomicU64>,
    pub(super) started_at: Instant,
    pub(super) rx: Receiver<Result<(Box<dyn AudioDecoder>, TrackSource, f64, bool), String>>,
}

pub(super) struct ProducerState {
    pub(super) ev_tx: Sender<EngineEvent>,
    pub(super) crossfade: f32,
    pub(super) gapless: bool,
    pub(super) exclusive_mode: bool,
    pub(super) device_name: Option<String>,
    pub(super) fade_pause_ms: u32,
    pub(super) resolver: StreamResolver,
    pub(super) analyzer: Arc<SharedAnalyzer>,
    pub(super) paused: Arc<AtomicBool>,
    pub(super) volume_bits: Arc<AtomicU32>,
    pub(super) muted: Arc<AtomicBool>,
    pub(super) ring: Arc<SpscAudioRing>,
    pub(super) played_frames: Arc<AtomicU64>,
    pub(super) current_sr: Arc<AtomicU32>,
    pub(super) base_pos_bits: Arc<AtomicU64>,
    pub(super) exclusive_active: Arc<AtomicBool>,
    pub(super) exclusive_fallback: Arc<AtomicBool>,

    pub(super) consumer_ticks: Arc<AtomicU64>,
    pub(super) exclusive_lost: Arc<AtomicBool>,
    pub(super) shared_backend: RodioWasapiSharedBackend,
    pub(super) excl_backend: WasapiExclusiveBackend,
    pub(super) last_tick: u64,
    pub(super) last_tick_at: Instant,
    pub(super) stream_opened_at: Instant,
    pub(super) last_default_dev_id: Option<String>,
    pub(super) last_dev_poll: Instant,

    pub(super) dsp: DspChain,
    pub(super) active_dec: Option<Box<dyn AudioDecoder>>,
    pub(super) active_resamp: Option<LinearResampler>,
    pub(super) active_src: Option<TrackSource>,
    pub(super) next_src_hint: Option<TrackSource>,
    pub(super) next_dec: Option<(Box<dyn AudioDecoder>, TrackSource, Option<LinearResampler>)>,
    pub(super) pending_next_rx:
        Option<(Arc<AtomicBool>, Receiver<Result<(Box<dyn AudioDecoder>, TrackSource), String>>)>,
    pub(super) preloaded_next: Option<(Box<dyn AudioDecoder>, TrackSource)>,
    pub(super) pending_load: Option<PendingStreamLoad>,
    pub(super) suspended_stream: Option<(TrackSource, f64)>,
    pub(super) load_tier: u8,
    pub(super) paused_at: Option<Instant>,
    pub(super) unpaused_at: Option<Instant>,
    pub(super) load_gen: u64,
    pub(super) preload_failed_for: Option<(i64, usize)>,
    pub(super) xf_total: usize,
    pub(super) xf_pos: usize,
    pub(super) stream_sr: u32,
    pub(super) stream_open: bool,
    pub(super) awaiting_first_frames: bool,
    pub(super) released_resume_pos: Option<f64>,
    pub(super) released_eof_drain: bool,
}

#[cfg(windows)]
pub(super) fn default_render_device_id() -> Option<String> {
    use wasapi::{DeviceEnumerator, Direction};
    DeviceEnumerator::new()
        .ok()
        .and_then(|e| e.get_default_device(Direction::Render).ok())
        .and_then(|d| d.get_id().ok())
}

#[cfg(not(windows))]
pub(super) fn default_render_device_id() -> Option<String> {
    None
}

pub(super) fn open_resolved(
    resolved: ResolvedStream,
    start_sec: f64,
    duration: f64,
) -> Result<Box<dyn AudioDecoder>, String> {
    match resolved {
        ResolvedStream::DirectUrl(url, headers) => open_decoder(&url, headers, start_sec, duration),
        ResolvedStream::YtDlpPipe {
            ytdlp_bin,
            target,
            cookies,
            js_runtime,
        } => open_ytdlp_pipe_decoder(
            ytdlp_bin,
            target,
            cookies,
            js_runtime,
            start_sec,
            duration,
        ),
    }
}

pub(super) fn open_src(
    resolver: &StreamResolver,
    src: &TrackSource,
    start_sec: f64,
) -> Result<Box<dyn AudioDecoder>, String> {
    if src.source_kind == "local" {
        open_decoder(&src.path, HashMap::new(), start_sec, src.duration)
    } else {
        let never = AtomicBool::new(false);
        let resolved = resolver(src, 0, &never)?;
        open_resolved(resolved, start_sec, src.duration)
    }
}

impl ProducerState {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn new(
        ev_tx: Sender<EngineEvent>,
        dsp_params: DspParams,
        crossfade: f32,
        gapless: bool,
        exclusive_mode: bool,
        device_name: Option<String>,
        fade_pause_ms: u32,
        resolver: StreamResolver,
        analyzer: Arc<SharedAnalyzer>,
        paused: Arc<AtomicBool>,
        volume_bits: Arc<AtomicU32>,
        muted: Arc<AtomicBool>,
        ring: Arc<SpscAudioRing>,
        played_frames: Arc<AtomicU64>,
        current_sr: Arc<AtomicU32>,
        base_pos_bits: Arc<AtomicU64>,
        exclusive_active: Arc<AtomicBool>,
        exclusive_fallback: Arc<AtomicBool>,
    ) -> Self {
        let consumer_ticks = Arc::new(AtomicU64::new(0));
        let exclusive_lost = Arc::new(AtomicBool::new(false));
        let shared_backend = RodioWasapiSharedBackend::new();
        let excl_backend = WasapiExclusiveBackend::new(Arc::clone(&exclusive_lost));
        let now = Instant::now();
        Self {
            ev_tx,
            crossfade,
            gapless,
            exclusive_mode,
            device_name,
            fade_pause_ms,
            resolver,
            analyzer,
            paused,
            volume_bits,
            muted,
            ring,
            played_frames,
            current_sr,
            base_pos_bits,
            exclusive_active,
            exclusive_fallback,
            consumer_ticks,
            exclusive_lost,
            shared_backend,
            excl_backend,
            last_tick: 0,
            last_tick_at: now,
            stream_opened_at: now,
            last_default_dev_id: default_render_device_id(),
            last_dev_poll: now,
            dsp: DspChain::new(dsp_params),
            active_dec: None,
            active_resamp: None,
            active_src: None,
            next_src_hint: None,
            next_dec: None,
            pending_next_rx: None,
            preloaded_next: None,
            pending_load: None,
            suspended_stream: None,
            load_tier: 0,
            paused_at: None,
            unpaused_at: None,
            load_gen: 0,
            preload_failed_for: None,
            xf_total: 0,
            xf_pos: 0,
            stream_sr: 0,
            stream_open: false,
            awaiting_first_frames: false,
            released_resume_pos: None,
            released_eof_drain: false,
        }
    }

    pub(super) fn make_source(&self, sr: u32) -> BeatsAudioSource {
        BeatsAudioSource::new(
            Arc::clone(&self.ring),
            Arc::clone(&self.played_frames),
            Arc::clone(&self.analyzer),
            sr,
            Arc::clone(&self.paused),
            Arc::clone(&self.exclusive_active),
            Arc::clone(&self.volume_bits),
            Arc::clone(&self.muted),
            Arc::clone(&self.consumer_ticks),
            self.fade_pause_ms,
        )
    }

    pub(super) fn open_output(&mut self, use_excl: bool, sr: u32) -> Result<Option<String>, String> {
        self.shared_backend.stop_stream();
        self.excl_backend.stop_stream();
        self.ring.apply_pending_flush_stopped();
        if use_excl {
            // Give Windows Audio Service a brief window to release the just-dropped Shared
            // endpoint so Realtek/HDA drivers do not immediately fail with AUDCLNT_E_DEVICE_IN_USE (0x8889000A).
            let retry_waits = [60_u64, 120_u64, 200_u64];
            let mut last_err = String::new();
            for (attempt, wait_ms) in retry_waits.iter().enumerate() {
                thread::sleep(Duration::from_millis(*wait_ms));
                let src = self.make_source(sr);
                match self.excl_backend.open_stream(self.device_name.as_deref(), sr, src) {
                    Ok(()) => {
                        self.exclusive_active.store(true, Ordering::Relaxed);
                        self.exclusive_fallback.store(false, Ordering::Release);
                        return Ok(None);
                    }
                    Err(e) => {
                        let in_use = e.to_ascii_lowercase().contains("8889000a");
                        last_err = e;
                        if !in_use || attempt + 1 >= retry_waits.len() {
                            break;
                        }
                    }
                }
            }
            self.exclusive_active.store(false, Ordering::Relaxed);
            let src = self.make_source(sr);
            self.shared_backend.open_stream(self.device_name.as_deref(), sr, src)?;
            self.exclusive_fallback.store(true, Ordering::Release);
            let friendly = if last_err.to_ascii_lowercase().contains("8889000a") {
                "WASAPI Exclusive Mode unavailable (device in use or exclusive access disabled in Windows Sound settings)".to_string()
            } else {
                last_err
            };
            return Ok(Some(friendly));
        }
        self.exclusive_active.store(false, Ordering::Relaxed);
        let src = self.make_source(sr);
        self.shared_backend.open_stream(self.device_name.as_deref(), sr, src)?;
        Ok(None)
    }

    /// Open (or reopen) the output stream at `sr`, handling WASAPI Exclusive fallback consistently
    /// and refreshing watchdog timestamps on success.
    pub(super) fn reopen_output(&mut self, sr: u32, emit_fallback_toast: bool) -> Result<(), String> {
        let use_excl = self.exclusive_mode;
        match self.open_output(use_excl, sr) {
            Ok(fallback) => {
                if let Some(reason) = fallback {
                    crate::diagnostics::record(
                        "WARN",
                        "WASAPI",
                        format!("Exclusive fallback at {sr} Hz: {reason}"),
                    );
                    if self.exclusive_mode {
                        self.exclusive_mode = false;
                        if emit_fallback_toast {
                            let _ = self.ev_tx.send(EngineEvent::Error(format!(
                                "{reason} — fell back to Shared Mode"
                            )));
                        }
                    }
                } else if use_excl {
                    crate::diagnostics::record(
                        "INFO",
                        "WASAPI",
                        format!("Exclusive mode opened at {sr} Hz"),
                    );
                }
                self.stream_open = true;
                self.stream_opened_at = Instant::now();
                self.last_tick = self.consumer_ticks.load(Ordering::Relaxed);
                self.last_tick_at = Instant::now();
                self.last_default_dev_id = default_render_device_id();
                self.last_dev_poll = Instant::now();
                self.exclusive_lost.store(false, Ordering::Relaxed);
                Ok(())
            }
            Err(e) => {
                self.stream_open = false;
                self.exclusive_active.store(false, Ordering::Relaxed);
                crate::diagnostics::record_error(
                    "WASAPI",
                    format!("Output open failed at {sr} Hz (exclusive={use_excl}): {e}"),
                );
                Err(e)
            }
        }
    }

    pub(super) fn cancel_preloaded_next(&mut self) {
        self.next_dec = None;
        if let Some((c, _)) = self.pending_next_rx.take() {
            c.store(true, Ordering::Relaxed);
        }
        self.preloaded_next = None;
        self.preload_failed_for = None;
    }

    pub(super) fn spawn_stream_load(
        &self,
        my_gen: u64,
        src: TrackSource,
        start_sec: f64,
        autoplay: bool,
        tier: u8,
    ) -> PendingStreamLoad {
        let (tx, rx) = mpsc::channel();
        let src_clone = src.clone();
        let res_clone = Arc::clone(&self.resolver);
        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_t = Arc::clone(&cancel);
        let seek_bits = Arc::new(AtomicU64::new(f64::NAN.to_bits()));
        let seek_t = Arc::clone(&seek_bits);
        let eff_init = start_sec.max(0.0);
        thread::spawn(move || {
            let mut chosen_start = eff_init;
            let opened = res_clone(&src_clone, tier, &cancel_t).and_then(|resolved| {
                if cancel_t.load(Ordering::Relaxed) {
                    return Err("cancelled".to_string());
                }
                let req = f64::from_bits(seek_t.load(Ordering::Relaxed));
                if req.is_finite() {
                    chosen_start = req.max(0.0);
                }
                open_resolved(resolved, chosen_start, src_clone.duration)
            });
            if cancel_t.load(Ordering::Relaxed) {
                // Dropping `opened` here kills any spawned yt-dlp/FFmpeg child immediately
                return;
            }
            let _ = tx.send(opened.map(|d| (d, src_clone, chosen_start, autoplay)));
        });
        PendingStreamLoad {
            load_id: my_gen,
            src,
            start_sec: eff_init,
            tier,
            cancel,
            seek_bits,
            started_at: Instant::now(),
            rx,
        }
    }

    pub(super) fn shutdown(&mut self) {
        if let Some(pl) = self.pending_load.take() {
            pl.cancel.store(true, Ordering::Relaxed);
        }
        if let Some((c, _)) = self.pending_next_rx.take() {
            c.store(true, Ordering::Relaxed);
        }
        self.shared_backend.stop_stream();
        self.excl_backend.stop_stream();
        self.exclusive_active.store(false, Ordering::Relaxed);
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn producer_loop(
    cmd_rx: Receiver<EngineCmd>,
    ev_tx: Sender<EngineEvent>,
    dsp_params: DspParams,
    crossfade: f32,
    gapless: bool,
    exclusive_mode: bool,
    device_name: Option<String>,
    fade_pause_ms: u32,
    resolver: StreamResolver,
    analyzer: Arc<SharedAnalyzer>,
    paused: Arc<AtomicBool>,
    volume_bits: Arc<AtomicU32>,
    muted: Arc<AtomicBool>,
    ring: Arc<SpscAudioRing>,
    played_frames: Arc<AtomicU64>,
    current_sr: Arc<AtomicU32>,
    base_pos_bits: Arc<AtomicU64>,
    exclusive_active: Arc<AtomicBool>,
    exclusive_fallback: Arc<AtomicBool>,
) {
    crate::platform::windows::elevate_audio_thread_priority(false);
    #[cfg(windows)]
    let _ = wasapi::initialize_mta();
    let mut state = ProducerState::new(
        ev_tx,
        dsp_params,
        crossfade,
        gapless,
        exclusive_mode,
        device_name,
        fade_pause_ms,
        resolver,
        analyzer,
        paused,
        volume_bits,
        muted,
        ring,
        played_frames,
        current_sr,
        base_pos_bits,
        exclusive_active,
        exclusive_fallback,
    );

    loop {
        let mut should_exit = false;
        while let Ok(cmd) = cmd_rx.try_recv() {
            if state.handle_command(cmd) {
                should_exit = true;
                break;
            }
        }
        if should_exit {
            state.shutdown();
            break;
        }

        state.poll_pending_load();
        state.check_pause_and_resume();
        state.auto_reopen_output();
        state.check_default_device_change();
        state.check_watchdog();
        state.step_decode_and_mix();
    }
}
