//! Lean Android audio playback thread: Symphonia decode -> LinearResampler -> 10-band DspChain
//! -> lock-free SpscAudioRing -> Oboe/AAudio output, with gapless preload and configurable crossfade.
use crate::oboe_backend::{AudioPullState, OboeOutput, OutputSharedState};
use crate::types::{AndroidAudioOutputBridge, AndroidMediaDecoderBridge};
use beats_core::audio::decoder::{open_decoder, AudioDecoder, StreamFormat};
use beats_core::audio::dsp::{DspChain, DspParams, LinearResampler};
use beats_core::audio::ring::{SpscAudioRing, RING_CAP};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const DECODE_CHUNK: usize = 2048;

struct AndroidBridgeDecoder {
    bridge: Arc<dyn AndroidMediaDecoderBridge>,
    handle: i64,
    info: StreamFormat,
}

impl AndroidBridgeDecoder {
    fn open(
        bridge: Arc<dyn AndroidMediaDecoderBridge>,
        path: &str,
        start_sec: f64,
    ) -> Result<Self, String> {
        let res = bridge.open_track(path.to_string(), start_sec.max(0.0));
        if let Some(err) = res.error {
            return Err(err);
        }
        if res.handle <= 0 {
            return Err("Android MediaCodec returned invalid handle".to_string());
        }
        let sr = if res.sample_rate >= 8_000 {
            res.sample_rate
        } else {
            48_000
        };
        Ok(Self {
            bridge,
            handle: res.handle,
            info: StreamFormat {
                codec: res.codec,
                sample_rate: sr,
                bit_depth: 16,
                channels: res.channels.max(1),
                bitrate: 0,
                duration: res.duration_sec.max(0.0),
                lossless: false,
            },
        })
    }
}

impl AudioDecoder for AndroidBridgeDecoder {
    fn format(&self) -> StreamFormat {
        let mut fmt = self.info.clone();
        let live_sr = self.bridge.current_sample_rate(self.handle);
        if live_sr >= 8_000 {
            fmt.sample_rate = live_sr;
        }
        fmt
    }

    fn read_frames(&mut self, max_frames: usize) -> Vec<[f32; 2]> {
        let want = max_frames.clamp(1, 16_384) as u32;
        let bytes = self.bridge.read_pcm(self.handle, want);
        if bytes.len() < 8 {
            return Vec::new();
        }
        let mut out = Vec::with_capacity(bytes.len() / 8);
        for chunk in bytes.chunks_exact(8) {
            let l = f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
            let r = f32::from_le_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]);
            out.push([
                if l.is_finite() { l.clamp(-4.0, 4.0) } else { 0.0 },
                if r.is_finite() { r.clamp(-4.0, 4.0) } else { 0.0 },
            ]);
        }
        out
    }

    fn seek(&mut self, seconds: f64) -> Result<(), String> {
        if self.bridge.seek_to(self.handle, seconds.max(0.0)) {
            Ok(())
        } else {
            Err("Android MediaCodec seek failed".to_string())
        }
    }
}

impl Drop for AndroidBridgeDecoder {
    fn drop(&mut self) {
        self.bridge.close_track(self.handle);
    }
}

fn open_android_decoder(
    path: &str,
    start_sec: f64,
    known_duration: f64,
    bridge_slot: &Arc<Mutex<Option<Arc<dyn AndroidMediaDecoderBridge>>>>,
) -> Result<Box<dyn AudioDecoder>, String> {
    match open_decoder(path, HashMap::new(), start_sec, known_duration) {
        Ok(dec) => Ok(dec),
        Err(sym_err) => {
            let bridge = bridge_slot
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clone();
            if let Some(b) = bridge {
                match AndroidBridgeDecoder::open(b, path, start_sec) {
                    Ok(dec) => Ok(Box::new(dec)),
                    Err(mc_err) => Err(format!(
                        "{sym_err}; Android MediaCodec fallback failed: {mc_err}"
                    )),
                }
            } else {
                Err(sym_err)
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct AndroidTrackSource {
    pub track_id: i64,
    pub path: String,
    pub duration: f64,
    pub gain_linear: f32,
}

#[derive(Debug)]
pub enum AndroidEngineEvent {
    TrackEnded(i64),
    GaplessAdvanced(i64),
    Error(String),
}

enum EngineCmd {
    Load {
        src: AndroidTrackSource,
        start_sec: f64,
        load_seq: u64,
    },
    PreloadNext(Option<AndroidTrackSource>),
    Seek(f64),
    Stop {
        load_seq: u64,
    },
    SetDsp(DspParams),
    SetTrackGain(f32),
    SetGapless(bool),
    SetCrossfade(f32),
    EnsureOutput,
    ReopenOutput,
    Shutdown,
}

pub struct AndroidAudioEngine {
    cmd_tx: Sender<EngineCmd>,
    paused: Arc<AtomicBool>,
    has_active: Arc<AtomicBool>,
    load_gen: Arc<AtomicU64>,
    volume_bits: Arc<AtomicU32>,
    ducked: Arc<AtomicBool>,
    played_frames: Arc<AtomicU64>,
    base_pos_bits: Arc<AtomicU64>,
    current_sr: Arc<AtomicU32>,
    callback_ticks: Arc<AtomicU64>,
    stream_error: Arc<AtomicBool>,
    ring: Arc<SpscAudioRing>,
    pull_state: Arc<Mutex<AudioPullState>>,
    media_decoder_bridge: Arc<Mutex<Option<Arc<dyn AndroidMediaDecoderBridge>>>>,
    audio_output_bridge: Arc<Mutex<Option<Arc<dyn AndroidAudioOutputBridge>>>>,
}

impl AndroidAudioEngine {
    pub fn new(
        dsp: DspParams,
        gapless: bool,
        crossfade_sec: f32,
        on_event: Arc<dyn Fn(AndroidEngineEvent) + Send + Sync>,
    ) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let paused = Arc::new(AtomicBool::new(true));
        let has_active = Arc::new(AtomicBool::new(false));
        let load_gen = Arc::new(AtomicU64::new(0));
        let volume_bits = Arc::new(AtomicU32::new(1.0_f32.to_bits()));
        let ducked = Arc::new(AtomicBool::new(false));
        let played_frames = Arc::new(AtomicU64::new(0));
        let base_pos_bits = Arc::new(AtomicU64::new(0.0_f64.to_bits()));
        let current_sr = Arc::new(AtomicU32::new(48_000));
        let callback_ticks = Arc::new(AtomicU64::new(0));
        let stream_error = Arc::new(AtomicBool::new(false));
        let ring = Arc::new(SpscAudioRing::new());
        let pull_state = Arc::new(Mutex::new(AudioPullState::new(
            48_000,
            ring.flush_gen().wrapping_sub(1),
        )));
        let media_decoder_bridge: Arc<Mutex<Option<Arc<dyn AndroidMediaDecoderBridge>>>> =
            Arc::new(Mutex::new(None));
        let audio_output_bridge: Arc<Mutex<Option<Arc<dyn AndroidAudioOutputBridge>>>> =
            Arc::new(Mutex::new(None));

        let paused_c = Arc::clone(&paused);
        let has_active_c = Arc::clone(&has_active);
        let load_gen_c = Arc::clone(&load_gen);
        let vol_c = Arc::clone(&volume_bits);
        let duck_c = Arc::clone(&ducked);
        let played_c = Arc::clone(&played_frames);
        let base_c = Arc::clone(&base_pos_bits);
        let sr_c = Arc::clone(&current_sr);
        let ticks_c = Arc::clone(&callback_ticks);
        let err_c = Arc::clone(&stream_error);
        let ring_c = Arc::clone(&ring);
        let pull_c = Arc::clone(&pull_state);
        let bridge_c = Arc::clone(&media_decoder_bridge);
        let out_bridge_c = Arc::clone(&audio_output_bridge);

        thread::Builder::new()
            .name("beats-android-audio".into())
            .spawn(move || {
                audio_worker(
                    cmd_rx,
                    dsp,
                    gapless,
                    crossfade_sec,
                    paused_c,
                    has_active_c,
                    load_gen_c,
                    vol_c,
                    duck_c,
                    played_c,
                    base_c,
                    sr_c,
                    ticks_c,
                    err_c,
                    ring_c,
                    pull_c,
                    bridge_c,
                    out_bridge_c,
                    on_event,
                );
            })
            .expect("spawn beats-android-audio thread");

        Self {
            cmd_tx,
            paused,
            has_active,
            load_gen,
            volume_bits,
            ducked,
            played_frames,
            base_pos_bits,
            current_sr,
            callback_ticks,
            stream_error,
            ring,
            pull_state,
            media_decoder_bridge,
            audio_output_bridge,
        }
    }

    pub fn set_media_decoder_bridge(&self, bridge: Arc<dyn AndroidMediaDecoderBridge>) {
        let mut slot = self
            .media_decoder_bridge
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        *slot = Some(bridge);
    }

    pub fn set_audio_output_bridge(&self, bridge: Arc<dyn AndroidAudioOutputBridge>) {
        let mut slot = self
            .audio_output_bridge
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        *slot = Some(bridge);
    }

    pub fn pull_output_pcm_i16(&self, max_frames: u32) -> Vec<u8> {
        let shared = OutputSharedState {
            ring: Arc::clone(&self.ring),
            paused: Arc::clone(&self.paused),
            volume_bits: Arc::clone(&self.volume_bits),
            ducked: Arc::clone(&self.ducked),
            played_frames: Arc::clone(&self.played_frames),
            callback_ticks: Arc::clone(&self.callback_ticks),
            stream_error: Arc::clone(&self.stream_error),
        };
        let mut pull = self.pull_state.lock().unwrap_or_else(|p| p.into_inner());
        pull.pull_pcm_i16_le(&shared, max_frames as usize)
    }

    pub fn load(&self, src: AndroidTrackSource, start_sec: f64, auto_play: bool) {
        let safe_start = if src.duration > 1.5 && start_sec >= src.duration - 1.5 {
            0.0
        } else {
            start_sec.max(0.0)
        };
        let load_seq = self.load_gen.fetch_add(1, Ordering::AcqRel).wrapping_add(1);
        self.base_pos_bits
            .store(safe_start.to_bits(), Ordering::Relaxed);
        self.played_frames.store(0, Ordering::Relaxed);
        self.paused.store(!auto_play, Ordering::Release);
        let _ = self.cmd_tx.send(EngineCmd::Load {
            src,
            start_sec: safe_start,
            load_seq,
        });
    }

    pub fn preload_next(&self, next: Option<AndroidTrackSource>) {
        let _ = self.cmd_tx.send(EngineCmd::PreloadNext(next));
    }

    pub fn set_paused(&self, is_paused: bool) {
        self.paused.store(is_paused, Ordering::Release);
        if !is_paused {
            let _ = self.cmd_tx.send(EngineCmd::EnsureOutput);
        }
    }

    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::Acquire)
    }

    pub fn has_active_decoder(&self) -> bool {
        self.has_active.load(Ordering::Acquire)
    }

    pub fn set_volume(&self, vol: f32) {
        self.volume_bits
            .store(vol.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    }

    pub fn set_ducking(&self, ducked: bool) {
        self.ducked.store(ducked, Ordering::Relaxed);
    }

    pub fn seek(&self, sec: f64) {
        let target = sec.max(0.0);
        self.base_pos_bits.store(target.to_bits(), Ordering::Relaxed);
        self.played_frames.store(0, Ordering::Relaxed);
        let _ = self.cmd_tx.send(EngineCmd::Seek(target));
    }

    pub fn stop(&self) {
        let load_seq = self.load_gen.fetch_add(1, Ordering::AcqRel).wrapping_add(1);
        self.paused.store(true, Ordering::Release);
        self.has_active.store(false, Ordering::Release);
        let _ = self.cmd_tx.send(EngineCmd::Stop { load_seq });
    }

    pub fn update_dsp(&self, params: DspParams) {
        let _ = self.cmd_tx.send(EngineCmd::SetDsp(params));
    }

    pub fn set_track_gain(&self, gain_linear: f32) {
        let _ = self.cmd_tx.send(EngineCmd::SetTrackGain(gain_linear));
    }

    pub fn set_gapless(&self, enabled: bool) {
        let _ = self.cmd_tx.send(EngineCmd::SetGapless(enabled));
    }

    pub fn set_crossfade(&self, sec: f32) {
        let _ = self
            .cmd_tx
            .send(EngineCmd::SetCrossfade(sec.clamp(0.0, 12.0)));
    }

    pub fn reopen_output(&self) {
        let _ = self.cmd_tx.send(EngineCmd::ReopenOutput);
    }

    pub fn position_sec(&self) -> f64 {
        let sr = self.current_sr.load(Ordering::Relaxed).max(1) as f64;
        let base = f64::from_bits(self.base_pos_bits.load(Ordering::Relaxed));
        let frames = self.played_frames.load(Ordering::Relaxed) as f64;
        (base + frames / sr).max(0.0)
    }
}

impl Drop for AndroidAudioEngine {
    fn drop(&mut self) {
        let _ = self.cmd_tx.send(EngineCmd::Shutdown);
    }
}

struct ActiveDecoder {
    src: AndroidTrackSource,
    dec: Box<dyn AudioDecoder>,
    src_sr: u32,
    resampler: Option<LinearResampler>,
    decoded_eof: bool,
}

enum OutputSink {
    Bridge {
        bridge: Arc<dyn AndroidAudioOutputBridge>,
        sample_rate: u32,
    },
    Oboe(OboeOutput),
}

impl OutputSink {
    fn sample_rate(&self) -> u32 {
        match self {
            Self::Bridge { sample_rate, .. } => *sample_rate,
            Self::Oboe(o) => o.sample_rate(),
        }
    }

    fn is_healthy(&self) -> bool {
        match self {
            Self::Bridge { bridge, .. } => bridge.is_output_healthy(),
            Self::Oboe(o) => o.is_healthy(),
        }
    }
}

impl Drop for OutputSink {
    fn drop(&mut self) {
        if let Self::Bridge { bridge, .. } = self {
            bridge.close_output();
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn audio_worker(
    cmd_rx: Receiver<EngineCmd>,
    initial_dsp: DspParams,
    mut gapless: bool,
    mut crossfade_sec: f32,
    paused: Arc<AtomicBool>,
    has_active: Arc<AtomicBool>,
    load_gen: Arc<AtomicU64>,
    volume_bits: Arc<AtomicU32>,
    ducked: Arc<AtomicBool>,
    played_frames: Arc<AtomicU64>,
    base_pos_bits: Arc<AtomicU64>,
    current_sr: Arc<AtomicU32>,
    callback_ticks: Arc<AtomicU64>,
    stream_error: Arc<AtomicBool>,
    ring: Arc<SpscAudioRing>,
    pull_state: Arc<Mutex<AudioPullState>>,
    media_decoder_bridge: Arc<Mutex<Option<Arc<dyn AndroidMediaDecoderBridge>>>>,
    audio_output_bridge: Arc<Mutex<Option<Arc<dyn AndroidAudioOutputBridge>>>>,
    on_event: Arc<dyn Fn(AndroidEngineEvent) + Send + Sync>,
) {
    let mut dsp = DspChain::new(initial_dsp);
    let mut output: Option<OutputSink> = None;
    let mut active: Option<ActiveDecoder> = None;
    let mut last_src: Option<AndroidTrackSource> = None;
    let mut next_src: Option<AndroidTrackSource> = None;
    let mut next_dec: Option<ActiveDecoder> = None;
    let mut pending: Vec<[f32; 2]> = Vec::new();
    let mut pending_pos: usize = 0;
    let mut worker_gen: u64 = 0;
    let mut last_tick: u64 = callback_ticks.load(Ordering::Relaxed);
    let mut stall_since: Option<Instant> = None;
    let mut paused_since: Option<Instant> = None;
    let mut last_reopen_attempt: Option<Instant> = None;

    let open_output = |pref_sr: u32| -> Result<OutputSink, String> {
        let bridge_opt = audio_output_bridge
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        if let Some(bridge) = bridge_opt {
            stream_error.store(false, Ordering::Release);
            {
                let mut pull = pull_state.lock().unwrap_or_else(|p| p.into_inner());
                pull.reset(pref_sr, ring.flush_gen().wrapping_sub(1));
            }
            let actual_sr = bridge.open_output(pref_sr);
            if actual_sr >= 8_000 {
                if actual_sr != pref_sr {
                    let mut pull = pull_state.lock().unwrap_or_else(|p| p.into_inner());
                    pull.set_sample_rate(actual_sr);
                }
                return Ok(OutputSink::Bridge {
                    bridge,
                    sample_rate: actual_sr,
                });
            }
        }
        OboeOutput::open(
            pref_sr,
            OutputSharedState {
                ring: Arc::clone(&ring),
                paused: Arc::clone(&paused),
                volume_bits: Arc::clone(&volume_bits),
                ducked: Arc::clone(&ducked),
                played_frames: Arc::clone(&played_frames),
                callback_ticks: Arc::clone(&callback_ticks),
                stream_error: Arc::clone(&stream_error),
            },
        )
        .map(OutputSink::Oboe)
    };

    let build_resampler = |src_sr: u32, dst_sr: u32| -> Option<LinearResampler> {
        if src_sr != dst_sr && src_sr > 0 && dst_sr > 0 {
            Some(LinearResampler::new(src_sr, dst_sr))
        } else {
            None
        }
    };

    let reopen_stream = |output: &mut Option<OutputSink>,
                         active: &mut Option<ActiveDecoder>,
                         next_dec: &mut Option<ActiveDecoder>,
                         pending: &mut Vec<[f32; 2]>,
                         pending_pos: &mut usize,
                         dsp: &mut DspChain,
                         current_sr: &Arc<AtomicU32>,
                         callback_ticks: &Arc<AtomicU64>,
                         last_tick: &mut u64,
                         stall_since: &mut Option<Instant>|
     -> Result<(), String> {
        let prev_sr = {
            let sr = current_sr.load(Ordering::Relaxed);
            if sr >= 8_000 { sr } else { 48_000 }
        };
        *output = None;
        let new_out = open_output(prev_sr)?;
        let actual_sr = new_out.sample_rate();
        current_sr.store(actual_sr, Ordering::Relaxed);
        let sr_changed = actual_sr != prev_sr;
        if sr_changed {
            // Hardware mixer chose a different rate than what was pre-buffered while paused;
            // flush stale-rate frames and seek decoder back to the exact current position.
            ring.request_flush();
            pending.clear();
            *pending_pos = 0;
            dsp.reset();
        }
        if let Some(ref mut a) = active {
            a.src_sr = a.dec.format().sample_rate;
            a.resampler = build_resampler(a.src_sr, actual_sr);
            if sr_changed {
                let base = f64::from_bits(base_pos_bits.load(Ordering::Relaxed));
                let frames = played_frames.load(Ordering::Relaxed) as f64;
                let cur_pos = (base + frames / (prev_sr.max(1) as f64)).max(0.0);
                if a.dec.seek(cur_pos).is_ok() {
                    a.decoded_eof = false;
                    base_pos_bits.store(cur_pos.to_bits(), Ordering::Relaxed);
                    played_frames.store(0, Ordering::Relaxed);
                }
            }
        }
        if sr_changed {
            if let Some(ref mut nd) = next_dec {
                nd.src_sr = nd.dec.format().sample_rate;
                nd.resampler = build_resampler(nd.src_sr, actual_sr);
            }
        }
        *output = Some(new_out);
        *last_tick = callback_ticks.load(Ordering::Relaxed);
        *stall_since = None;
        Ok(())
    };

    loop {
        let mut pending_seek: Option<f64> = None;
        let mut ensure_output_now = false;
        while let Ok(cmd) = cmd_rx.try_recv() {
            match cmd {
                EngineCmd::Shutdown => return,
                EngineCmd::Stop { load_seq } => {
                    worker_gen = load_seq;
                    pending_seek = None;
                    active = None;
                    last_src = None;
                    next_dec = None;
                    pending.clear();
                    pending_pos = 0;
                    has_active.store(false, Ordering::Release);
                    paused.store(true, Ordering::Release);
                    output = None;
                    ring.clear_when_stopped();
                    played_frames.store(0, Ordering::Relaxed);
                    base_pos_bits.store(0.0_f64.to_bits(), Ordering::Relaxed);
                    stall_since = None;
                    paused_since = None;
                }
                EngineCmd::SetDsp(p) => dsp.update_params(p),
                EngineCmd::SetTrackGain(g) => {
                    if let Some(ref mut a) = active {
                        a.src.gain_linear = g;
                    }
                    if let Some(ref mut ls) = last_src {
                        ls.gain_linear = g;
                    }
                }
                EngineCmd::SetGapless(g) => gapless = g,
                EngineCmd::SetCrossfade(s) => crossfade_sec = s.clamp(0.0, 12.0),
                EngineCmd::PreloadNext(src) => {
                    next_src = src;
                    next_dec = None;
                }
                EngineCmd::EnsureOutput => {
                    ensure_output_now = true;
                }
                EngineCmd::ReopenOutput => {
                    if paused.load(Ordering::Acquire) {
                        output = None;
                        stall_since = None;
                        paused_since = None;
                    } else if let Err(e) = reopen_stream(
                        &mut output,
                        &mut active,
                        &mut next_dec,
                        &mut pending,
                        &mut pending_pos,
                        &mut dsp,
                        &current_sr,
                        &callback_ticks,
                        &mut last_tick,
                        &mut stall_since,
                    ) {
                        last_reopen_attempt = Some(Instant::now());
                        on_event(AndroidEngineEvent::Error(e));
                    } else {
                        last_reopen_attempt = None;
                    }
                }
                EngineCmd::Seek(sec) => {
                    // Coalesce rapid scrub seeks so only the latest target position is decoded.
                    pending_seek = Some(sec.max(0.0));
                }
                EngineCmd::Load {
                    src,
                    start_sec,
                    load_seq,
                } => {
                    worker_gen = load_seq;
                    pending_seek = None;
                    if output.is_none() {
                        ring.clear_when_stopped();
                    } else {
                        ring.request_flush();
                    }
                    pending.clear();
                    pending_pos = 0;
                    dsp.reset();
                    next_dec = None;
                    last_src = Some(src.clone());
                    stall_since = None;
                    let safe_start = if src.duration > 1.5 && start_sec >= src.duration - 1.5 {
                        0.0
                    } else {
                        start_sec.max(0.0)
                    };
                    match open_android_decoder(&src.path, safe_start, src.duration, &media_decoder_bridge) {
                        Ok(dec) => {
                            let fmt = dec.format();
                            let pref_sr = if fmt.sample_rate > 0 {
                                fmt.sample_rate
                            } else {
                                48_000
                            };
                            // Never open an Oboe/AAudio stream while paused (e.g. cold-boot
                            // restoreSession before audio focus / HAL routing settles).
                            let should_open_now = !paused.load(Ordering::Acquire);
                            let needs_open = should_open_now
                                && (stream_error.load(Ordering::Acquire)
                                    || output.as_ref().map(|o| !o.is_healthy()).unwrap_or(true));
                            if needs_open {
                                output = None;
                                match open_output(pref_sr) {
                                    Ok(o) => {
                                        current_sr.store(o.sample_rate(), Ordering::Relaxed);
                                        output = Some(o);
                                        last_tick = callback_ticks.load(Ordering::Relaxed);
                                        last_reopen_attempt = None;
                                    }
                                    Err(e) => {
                                        // Keep decoder active so the recovery watchdog retries once
                                        // Android's post-boot AudioFlinger HAL finishes starting.
                                        last_reopen_attempt = Some(Instant::now());
                                        on_event(AndroidEngineEvent::Error(e));
                                    }
                                }
                            } else if !should_open_now && output.is_none() {
                                let target_sr = if pref_sr == 44_100 { 44_100 } else { 48_000 };
                                current_sr.store(target_sr, Ordering::Relaxed);
                            }
                            let out_sr = {
                                let sr = current_sr.load(Ordering::Relaxed);
                                if sr >= 8_000 { sr } else { 48_000 }
                            };
                            let resampler = build_resampler(fmt.sample_rate, out_sr);
                            played_frames.store(0, Ordering::Relaxed);
                            base_pos_bits.store(safe_start.to_bits(), Ordering::Relaxed);
                            active = Some(ActiveDecoder {
                                src,
                                dec,
                                src_sr: fmt.sample_rate,
                                resampler,
                                decoded_eof: false,
                            });
                            has_active.store(true, Ordering::Release);
                        }
                        Err(e) => {
                            active = None;
                            has_active.store(false, Ordering::Release);
                            paused.store(true, Ordering::Release);
                            on_event(AndroidEngineEvent::Error(e));
                        }
                    }
                }
            }
        }

        // If a newer Load/Stop arrived on the FFI thread while we were draining, loop immediately
        // so we never decode or fire a stale TrackEnded for the superseded track.
        if load_gen.load(Ordering::Acquire) != worker_gen {
            continue;
        }

        // Auto-recover if Android AudioFlinger disconnected, errored, or silently stalled the Oboe
        // stream; and cleanly release the Oboe stream after 1.5s of pause so cold-boot, Doze, or
        // route switches never leave a stale silent stream open.
        let is_playing = !paused.load(Ordering::Acquire);
        if is_playing {
            paused_since = None;
            let had_error = stream_error.load(Ordering::Acquire);
            let unhealthy = had_error
                || output.as_ref().map(|o| !o.is_healthy()).unwrap_or(active.is_some());
            let backoff_ok = ensure_output_now
                || last_reopen_attempt
                    .map(|t| t.elapsed() >= Duration::from_millis(300))
                    .unwrap_or(true);
            if unhealthy && active.is_some() && backoff_ok {
                if reopen_stream(
                    &mut output,
                    &mut active,
                    &mut next_dec,
                    &mut pending,
                    &mut pending_pos,
                    &mut dsp,
                    &current_sr,
                    &callback_ticks,
                    &mut last_tick,
                    &mut stall_since,
                )
                .is_ok()
                {
                    last_reopen_attempt = None;
                } else {
                    last_reopen_attempt = Some(Instant::now());
                }
            } else if is_playing && active.is_some() && !ring.is_empty() && output.is_some() {
                let now_tick = callback_ticks.load(Ordering::Relaxed);
                if now_tick != last_tick {
                    last_tick = now_tick;
                    stall_since = None;
                } else {
                    let started = *stall_since.get_or_insert_with(Instant::now);
                    if started.elapsed() >= Duration::from_millis(600) && backoff_ok {
                        if reopen_stream(
                            &mut output,
                            &mut active,
                            &mut next_dec,
                            &mut pending,
                            &mut pending_pos,
                            &mut dsp,
                            &current_sr,
                            &callback_ticks,
                            &mut last_tick,
                            &mut stall_since,
                        )
                        .is_ok()
                        {
                            last_reopen_attempt = None;
                        } else {
                            last_reopen_attempt = Some(Instant::now());
                        }
                    }
                }
            } else {
                stall_since = None;
            }
        } else {
            stall_since = None;
            last_reopen_attempt = None;
            if output.is_some() {
                let since = *paused_since.get_or_insert_with(Instant::now);
                // Close Oboe after 1.5s paused (well past the 25ms click-free fade-out)
                if since.elapsed() >= Duration::from_millis(1500) {
                    output = None;
                    paused_since = None;
                }
            } else {
                paused_since = None;
            }
        }

        // Execute coalesced seek immediately before decoding the next chunk
        if let Some(raw_sec) = pending_seek {
            if let Some(ref mut a) = active {
                let sec = if a.src.duration > 1.0 {
                    raw_sec.clamp(0.0, (a.src.duration - 0.5).max(0.0))
                } else {
                    raw_sec.max(0.0)
                };
                if output.is_none() {
                    ring.clear_when_stopped();
                } else {
                    ring.request_flush();
                }
                pending.clear();
                pending_pos = 0;
                dsp.reset();
                if let Some(ref mut r) = a.resampler {
                    r.reset();
                }
                if let Err(e) = a.dec.seek(sec) {
                    on_event(AndroidEngineEvent::Error(e));
                } else {
                    a.decoded_eof = false;
                    base_pos_bits.store(sec.to_bits(), Ordering::Relaxed);
                    played_frames.store(0, Ordering::Relaxed);
                }
            } else if let Some(ref src) = last_src {
                // Recover cleanly if user seeks after a track previously reached EOF
                let sec = if src.duration > 1.0 {
                    raw_sec.clamp(0.0, (src.duration - 0.5).max(0.0))
                } else {
                    raw_sec.max(0.0)
                };
                if output.is_none() {
                    ring.clear_when_stopped();
                } else {
                    ring.request_flush();
                }
                pending.clear();
                pending_pos = 0;
                dsp.reset();
                if let Ok(dec) = open_android_decoder(&src.path, sec, src.duration, &media_decoder_bridge) {
                    let out_sr = {
                        let sr = current_sr.load(Ordering::Relaxed);
                        if sr >= 8_000 { sr } else { 48_000 }
                    };
                    let src_sr = dec.format().sample_rate;
                    let resampler = build_resampler(src_sr, out_sr);
                    base_pos_bits.store(sec.to_bits(), Ordering::Relaxed);
                    played_frames.store(0, Ordering::Relaxed);
                    active = Some(ActiveDecoder {
                        src: src.clone(),
                        dec,
                        src_sr,
                        resampler,
                        decoded_eof: false,
                    });
                    has_active.store(true, Ordering::Release);
                }
            }
        }

        // Flush any leftover pending frames into SpscAudioRing first
        if pending_pos < pending.len() {
            let pushed = ring.push_slice(&pending[pending_pos..]);
            pending_pos += pushed;
            if pending_pos >= pending.len() {
                pending.clear();
                pending_pos = 0;
            } else {
                thread::sleep(Duration::from_millis(4));
                continue;
            }
        }

        let target_fill = (RING_CAP / 2).min(current_sr.load(Ordering::Relaxed) as usize * 2);
        if active.is_none() || ring.len() >= target_fill {
            thread::sleep(Duration::from_millis(5));
            continue;
        }

        // Pre-open next decoder for gapless/crossfade when nearing EOF
        if (gapless || crossfade_sec > 0.05) && next_dec.is_none() {
            if let Some(ref ns) = next_src {
                if let Ok(dec) = open_android_decoder(&ns.path, 0.0, ns.duration, &media_decoder_bridge) {
                    let out_sr = {
                        let sr = current_sr.load(Ordering::Relaxed);
                        if sr >= 8_000 { sr } else { 48_000 }
                    };
                    let src_sr = dec.format().sample_rate;
                    let resampler = build_resampler(src_sr, out_sr);
                    next_dec = Some(ActiveDecoder {
                        src: ns.clone(),
                        dec,
                        src_sr,
                        resampler,
                        decoded_eof: false,
                    });
                }
            }
        }

        let out_sr = {
            let sr = current_sr.load(Ordering::Relaxed);
            if sr >= 8_000 { sr } else { 48_000 }
        };
        let mut finished_id: Option<i64> = None;

        if let Some(ref mut a) = active {
            if !a.decoded_eof {
                let cur_src_sr = a.dec.format().sample_rate;
                if cur_src_sr > 0 && cur_src_sr != a.src_sr {
                    a.src_sr = cur_src_sr;
                    a.resampler = build_resampler(cur_src_sr, out_sr);
                }
                let mut frames = if let Some(ref mut rs) = a.resampler {
                    let dec = &mut a.dec;
                    rs.pull_frames(DECODE_CHUNK, |n| dec.read_frames(n))
                } else {
                    a.dec.read_frames(DECODE_CHUNK)
                };
                // Re-check after first decoded packet (e.g. HE-AAC/SBR where probe reports half-rate).
                let post_src_sr = a.dec.format().sample_rate;
                if post_src_sr > 0 && post_src_sr != a.src_sr {
                    a.src_sr = post_src_sr;
                    a.resampler = build_resampler(post_src_sr, out_sr);
                }
                if frames.is_empty() {
                    a.decoded_eof = true;
                } else {
                    let gain = a.src.gain_linear;
                    if (gain - 1.0).abs() > 0.001 {
                        for f in &mut frames {
                            f[0] *= gain;
                            f[1] *= gain;
                        }
                    }
                    dsp.process(&mut frames, out_sr);
                    let pushed = ring.push_slice(&frames);
                    if pushed < frames.len() {
                        pending = frames;
                        pending_pos = pushed;
                    }
                }
            } else if let Some(mut next_active) = if gapless || crossfade_sec > 0.05 { next_dec.take() } else { None } {
                // Seamless gapless handoff while ring buffer continues draining uninterrupted
                next_active.src_sr = next_active.dec.format().sample_rate;
                next_active.resampler = build_resampler(next_active.src_sr, out_sr);
                let next_id = next_active.src.track_id;
                last_src = Some(next_active.src.clone());
                next_src = None;
                active = Some(next_active);
                played_frames.store(0, Ordering::Relaxed);
                base_pos_bits.store(0.0_f64.to_bits(), Ordering::Relaxed);
                on_event(AndroidEngineEvent::GaplessAdvanced(next_id));
            } else if ring.is_empty() && !paused.load(Ordering::Acquire) {
                if load_gen.load(Ordering::Acquire) == worker_gen {
                    finished_id = Some(a.src.track_id);
                }
            } else {
                thread::sleep(Duration::from_millis(5));
            }
        }

        if let Some(ended_id) = finished_id {
            active = None;
            has_active.store(false, Ordering::Release);
            on_event(AndroidEngineEvent::TrackEnded(ended_id));
        }
    }
}
