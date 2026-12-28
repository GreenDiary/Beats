//! Threaded audio engine powered by Symphonia + FFmpeg with dual WASAPI backends:
//! RodioWasapiSharedBackend (Shared Mode) and WasapiExclusiveBackend (Bit-Perfect Exclusive Mode).
use crate::audio::analyzer::{AnalysisSummary, SharedAnalyzer};
use crate::audio::decoder::{open_decoder, open_ytdlp_pipe_decoder, AudioDecoder, StreamFormat};
use crate::audio::dsp::{DspChain, DspParams, LinearResampler};
use crate::audio::wasapi_exclusive::WasapiExclusiveBackend;
use cpal::traits::{DeviceTrait, HostTrait};
use rodio::{OutputStream, OutputStreamHandle, Sink, Source};
use std::cell::UnsafeCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

const BLOCK_FRAMES: usize = 2048;
const AUDIO_CHUNK_FRAMES: usize = 512;
/// Power-of-two lock-free SPSC ring capacity: 262,144 stereo frames = 2.0 MB fixed RAM
/// (~5.9s at 44.1 kHz, ~5.5s at 48 kHz, ~2.7s at 96 kHz, ~1.36s at 192 kHz).
const RING_CAP: usize = 262_144;
const RING_MASK: usize = RING_CAP - 1;

#[derive(Debug, Clone)]
pub struct TrackSource {
    pub track_id: i64,
    pub queue_index: usize,
    pub path: String,
    pub source_kind: String, // "local" | "youtube" | "spotify"
    pub url: Option<String>,
    pub title: String,
    pub artist: String,
    pub duration: f64,
    pub gain_linear: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaybackState {
    Stopped,
    Buffering,
    Playing,
    Paused,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub enum EngineEvent {
    StateChanged(PlaybackState),
    TrackStarted(TrackSource),
    TrackEnded(TrackSource),
    AnalysisDone(i64, AnalysisSummary),
    FormatChanged(StreamFormat),
    Error(String),
}

/// Audio output backend trait implemented by RodioWasapiSharedBackend and WasapiExclusiveBackend.
pub trait AudioBackend {
    fn open_stream(
        &mut self,
        device_name: Option<&str>,
        sample_rate: u32,
        source: BeatsAudioSource,
    ) -> Result<(), String>;
    fn stop_stream(&mut self);
}

pub struct RodioWasapiSharedBackend {
    _stream: Option<OutputStream>,
    _handle: Option<OutputStreamHandle>,
    sink: Option<Sink>,
}

impl RodioWasapiSharedBackend {
    pub fn new() -> Self {
        Self {
            _stream: None,
            _handle: None,
            sink: None,
        }
    }
}

impl AudioBackend for RodioWasapiSharedBackend {
    fn open_stream(
        &mut self,
        device_name: Option<&str>,
        _sample_rate: u32,
        source: BeatsAudioSource,
    ) -> Result<(), String> {
        self.stop_stream();
        let host = cpal::default_host();
        let chosen = if let Some(name) = device_name {
            host.output_devices()
                .ok()
                .and_then(|mut devs| devs.find(|d| d.name().ok().as_deref() == Some(name)))
        } else {
            None
        };

        let (stream, handle) = match chosen {
            Some(dev) => OutputStream::try_from_device(&dev)
                .map_err(|e| format!("failed to open device: {e}"))?,
            None => OutputStream::try_default()
                .map_err(|e| format!("failed to open default audio output: {e}"))?,
        };
        let sink = Sink::try_new(&handle).map_err(|e| format!("failed to create sink: {e}"))?;
        sink.append(source);
        sink.play();
        self._stream = Some(stream);
        self._handle = Some(handle);
        self.sink = Some(sink);
        Ok(())
    }

    fn stop_stream(&mut self) {
        if let Some(s) = self.sink.take() {
            s.stop();
        }
        self._handle = None;
        self._stream = None;
    }
}

pub fn list_output_devices() -> Vec<String> {
    let host = cpal::default_host();
    let mut names = Vec::new();
    if let Ok(devs) = host.output_devices() {
        for d in devs {
            if let Ok(n) = d.name() {
                if !names.contains(&n) {
                    names.push(n);
                }
            }
        }
    }
    names
}

/// Lock-free, wait-free single-producer single-consumer (SPSC) stereo audio ring buffer.
/// Producer (`beats-audio` thread) only writes `tail` and `drop_until`/`flush_gen`.
/// Consumer (real-time audio callback) only writes `head`.
/// Zero mutexes and zero heap allocations on the real-time audio callback thread.
pub(crate) struct SpscAudioRing {
    buf: Box<[UnsafeCell<[f32; 2]>]>,
    head: AtomicUsize,
    tail: AtomicUsize,
    drop_until: AtomicUsize,
    flush_gen: AtomicU64,
}

// SAFETY: Single producer writes strictly into `[tail .. head + RING_CAP)` and publishes with
// Release ordering. Single consumer reads strictly from `[head .. tail)` after Acquire ordering
// and advances `head` with Release ordering. Disjoint slots are never mutably aliased.
unsafe impl Sync for SpscAudioRing {}
unsafe impl Send for SpscAudioRing {}

impl SpscAudioRing {
    fn new() -> Self {
        let mut v = Vec::with_capacity(RING_CAP);
        for _ in 0..RING_CAP {
            v.push(UnsafeCell::new([0.0_f32, 0.0_f32]));
        }
        Self {
            buf: v.into_boxed_slice(),
            head: AtomicUsize::new(0),
            tail: AtomicUsize::new(0),
            drop_until: AtomicUsize::new(0),
            flush_gen: AtomicU64::new(0),
        }
    }

    /// Approximate number of unplayed frames queued (called from producer thread).
    #[inline]
    fn len(&self) -> usize {
        let tail = self.tail.load(Ordering::Relaxed);
        let head = self.head.load(Ordering::Acquire);
        let du = self.drop_until.load(Ordering::Acquire);
        let eff_head = if du.wrapping_sub(head) <= RING_CAP && tail.wrapping_sub(du) <= RING_CAP {
            du
        } else {
            head
        };
        tail.wrapping_sub(eff_head).min(RING_CAP)
    }

    /// Lock-free flush request (called from producer on Stop/Seek/Load).
    #[inline]
    fn request_flush(&self) {
        let tail = self.tail.load(Ordering::Relaxed);
        self.drop_until.store(tail, Ordering::Release);
        self.flush_gen.fetch_add(1, Ordering::Release);
    }

    /// Push stereo frames into the ring (producer thread only). Returns number of frames pushed.
    #[inline]
    fn push_slice(&self, frames: &[[f32; 2]]) -> usize {
        let tail = self.tail.load(Ordering::Relaxed);
        let head = self.head.load(Ordering::Acquire);
        let used = tail.wrapping_sub(head);
        let free = RING_CAP.saturating_sub(used);
        let n = frames.len().min(free);
        for (i, &frame) in frames.iter().take(n).enumerate() {
            // SAFETY: Slot is within `[tail .. head + RING_CAP)` owned exclusively by producer.
            unsafe {
                *self.buf[tail.wrapping_add(i) & RING_MASK].get() = frame;
            }
        }
        if n > 0 {
            self.tail.store(tail.wrapping_add(n), Ordering::Release);
        }
        n
    }

    /// Apply any pending producer flush immediately (safe to call even when paused).
    #[inline]
    fn sync_flush(&self, local_buf: &mut Vec<[f32; 2]>, local_pos: &mut usize, local_gen: &mut u64) {
        let cur_gen = self.flush_gen.load(Ordering::Acquire);
        if cur_gen != *local_gen {
            let head = self.head.load(Ordering::Relaxed);
            let target = self.drop_until.load(Ordering::Acquire);
            let tail = self.tail.load(Ordering::Acquire);
            if target.wrapping_sub(head) <= RING_CAP && tail.wrapping_sub(target) <= RING_CAP {
                self.head.store(target, Ordering::Release);
            }
            local_buf.clear();
            *local_pos = 0;
            *local_gen = cur_gen;
        }
    }

    /// Pop up to `max_frames` stereo frames into `dst` (consumer audio callback only).
    #[inline]
    fn pop_into(&self, dst: &mut Vec<[f32; 2]>, max_frames: usize, local_gen: &mut u64) {
        let mut head = self.head.load(Ordering::Relaxed);
        let cur_gen = self.flush_gen.load(Ordering::Acquire);
        if cur_gen != *local_gen {
            let target = self.drop_until.load(Ordering::Acquire);
            let tail = self.tail.load(Ordering::Acquire);
            if target.wrapping_sub(head) <= RING_CAP && tail.wrapping_sub(target) <= RING_CAP {
                head = target;
                self.head.store(head, Ordering::Release);
            }
            dst.clear();
            *local_gen = cur_gen;
        }
        let tail = self.tail.load(Ordering::Acquire);
        let avail = tail.wrapping_sub(head);
        let take = avail.min(max_frames);
        if take == 0 {
            return;
        }
        for i in 0..take {
            // SAFETY: Producer published `[head .. tail)` with Release ordering and will not
            // overwrite these slots until `head` is advanced below with Release ordering.
            let f = unsafe { *self.buf[head.wrapping_add(i) & RING_MASK].get() };
            dst.push(f);
        }
        self.head.store(head.wrapping_add(take), Ordering::Release);
    }
}

/// Custom `rodio::Source<Item = f32>` pulling stereo frames from the lock-free SPSC ring
/// in 512-frame batches with zero mutexes on the real-time audio callback thread.
pub struct BeatsAudioSource {
    ring: Arc<SpscAudioRing>,
    played_frames: Arc<AtomicU64>,
    analyzer: Arc<SharedAnalyzer>,
    sample_rate: u32,
    paused: Arc<AtomicBool>,
    exclusive_active: Arc<AtomicBool>,
    volume_bits: Arc<AtomicU32>,
    muted: Arc<AtomicBool>,
    consumer_ticks: Arc<AtomicU64>,
    fade_step: f32,
    fade_gain: f32,
    local_buf: Vec<[f32; 2]>,
    local_pos: usize,
    local_gen: u64,
    pending_r: Option<f32>,
    tap_accum: Vec<[f32; 2]>,
}

impl BeatsAudioSource {
    #[allow(clippy::too_many_arguments)]
    fn new(
        ring: Arc<SpscAudioRing>,
        played_frames: Arc<AtomicU64>,
        analyzer: Arc<SharedAnalyzer>,
        sample_rate: u32,
        paused: Arc<AtomicBool>,
        exclusive_active: Arc<AtomicBool>,
        volume_bits: Arc<AtomicU32>,
        muted: Arc<AtomicBool>,
        consumer_ticks: Arc<AtomicU64>,
        fade_pause_ms: u32,
    ) -> Self {
        let fade_samples = ((sample_rate as f32) * (fade_pause_ms.max(10) as f32 / 1000.0)).max(1.0);
        // Start one behind current flush_gen so any pending flush is applied immediately on first pop
        let initial_gen = ring.flush_gen.load(Ordering::Acquire).wrapping_sub(1);
        Self {
            ring,
            played_frames,
            analyzer,
            sample_rate,
            paused,
            exclusive_active,
            volume_bits,
            muted,
            consumer_ticks,
            fade_step: 1.0 / fade_samples,
            fade_gain: 0.0,
            local_buf: Vec::with_capacity(AUDIO_CHUNK_FRAMES),
            local_pos: 0,
            local_gen: initial_gen,
            pending_r: None,
            tap_accum: Vec::with_capacity(256),
        }
    }

    #[inline]
    fn pop_frame(&mut self) -> Option<[f32; 2]> {
        let cur_gen = self.ring.flush_gen.load(Ordering::Acquire);
        if cur_gen != self.local_gen || self.local_pos >= self.local_buf.len() {
            self.local_buf.clear();
            self.local_pos = 0;
            self.ring.pop_into(&mut self.local_buf, AUDIO_CHUNK_FRAMES, &mut self.local_gen);
        }
        if self.local_pos < self.local_buf.len() {
            let f = self.local_buf[self.local_pos];
            self.local_pos += 1;
            Some(f)
        } else {
            None
        }
    }
}

impl Iterator for BeatsAudioSource {
    type Item = f32;

    fn next(&mut self) -> Option<Self::Item> {
        if let Some(r) = self.pending_r.take() {
            return Some(r);
        }

        self.consumer_ticks.fetch_add(1, Ordering::Relaxed);
        let is_paused = self.paused.load(Ordering::Relaxed);
        let vol = if self.muted.load(Ordering::Relaxed) {
            0.0
        } else {
            f32::from_bits(self.volume_bits.load(Ordering::Relaxed))
        };

        let bit_perfect = self.exclusive_active.load(Ordering::Relaxed);
        let mut frame = [0.0_f32, 0.0_f32];
        if is_paused {
            self.ring.sync_flush(&mut self.local_buf, &mut self.local_pos, &mut self.local_gen);
            if bit_perfect {
                self.fade_gain = 0.0;
            } else {
                self.fade_gain = (self.fade_gain - self.fade_step).max(0.0);
                if self.fade_gain > 0.0 {
                    if let Some(f) = self.pop_frame() {
                        frame = [f[0] * self.fade_gain, f[1] * self.fade_gain];
                        self.played_frames.fetch_add(1, Ordering::Relaxed);
                    }
                }
            }
        } else if bit_perfect {
            self.fade_gain = 1.0;
            if let Some(f) = self.pop_frame() {
                frame = f;
                self.played_frames.fetch_add(1, Ordering::Relaxed);
            }
        } else {
            self.fade_gain = (self.fade_gain + self.fade_step).min(1.0);
            if let Some(f) = self.pop_frame() {
                frame = [f[0] * self.fade_gain, f[1] * self.fade_gain];
                self.played_frames.fetch_add(1, Ordering::Relaxed);
            }
        }

        self.tap_accum.push(frame);
        if self.tap_accum.len() >= 256 {
            if let Ok(mut ring) = self.analyzer.ring.try_lock() {
                ring.push(&self.tap_accum);
            }
            self.tap_accum.clear();
        }

        let (l, r) = if (vol - 1.0).abs() < 1e-6 {
            (frame[0], frame[1])
        } else {
            (frame[0] * vol, frame[1] * vol)
        };
        let l = if l.is_finite() { l } else { 0.0 };
        let r = if r.is_finite() { r } else { 0.0 };
        self.pending_r = Some(r);
        Some(l)
    }
}

impl Source for BeatsAudioSource {
    fn current_frame_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> u16 {
        2
    }
    fn sample_rate(&self) -> u32 {
        self.sample_rate
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

enum EngineCmd {
    Load {
        src: TrackSource,
        start_sec: f64,
        autoplay: bool,
    },
    Seek(f64),
    Stop,
    UpdateDsp(DspParams),
    SetCrossfade(f32),
    SetGapless(bool),
    SetDevice(Option<String>),
    SetExclusiveMode(bool),
    SetNextTrack(Option<TrackSource>),
    ReleaseHandles(Sender<()>),
    ReopenCurrent {
        track_id: i64,
        new_path: String,
    },
    ReleasePreloadedNext(Sender<()>),
    Shutdown,
}

#[derive(Debug, Clone)]
pub enum ResolvedStream {
    DirectUrl(String, HashMap<String, String>),
    YtDlpPipe {
        ytdlp_bin: String,
        target: String,
        cookies: String,
        js_runtime: Option<String>,
    },
}

pub type StreamResolver =
    Arc<dyn Fn(&TrackSource, u8, &AtomicBool) -> Result<ResolvedStream, String> + Send + Sync>;

pub struct AudioEngine {
    cmd_tx: Sender<EngineCmd>,
    events_rx: Receiver<EngineEvent>,
    pub analyzer: Arc<SharedAnalyzer>,
    paused: Arc<AtomicBool>,
    volume_bits: Arc<AtomicU32>,
    muted: Arc<AtomicBool>,
    played_frames: Arc<AtomicU64>,
    current_sr: Arc<AtomicU32>,
    base_pos_bits: Arc<AtomicU64>,
    exclusive_active: Arc<AtomicBool>,
    pub state: PlaybackState,
    pub format: StreamFormat,
}

impl AudioEngine {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        dsp_params: DspParams,
        volume: f32,
        muted: bool,
        crossfade: f32,
        gapless: bool,
        exclusive_mode: bool,
        device_name: Option<String>,
        fade_pause_ms: u32,
        resolver: StreamResolver,
    ) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel::<EngineCmd>();
        let (ev_tx, events_rx) = mpsc::channel::<EngineEvent>();
        let analyzer = Arc::new(SharedAnalyzer::new());
        let paused = Arc::new(AtomicBool::new(true));
        let volume_bits = Arc::new(AtomicU32::new(volume.clamp(0.0, 1.0).to_bits()));
        let muted_flag = Arc::new(AtomicBool::new(muted));
        let ring = Arc::new(SpscAudioRing::new());
        let played_frames = Arc::new(AtomicU64::new(0));
        let current_sr = Arc::new(AtomicU32::new(48000));
        let base_pos_bits = Arc::new(AtomicU64::new(0.0_f64.to_bits()));
        let exclusive_active = Arc::new(AtomicBool::new(false));

        let analyzer_t = Arc::clone(&analyzer);
        let paused_t = Arc::clone(&paused);
        let vol_t = Arc::clone(&volume_bits);
        let muted_t = Arc::clone(&muted_flag);
        let ring_t = Arc::clone(&ring);
        let played_t = Arc::clone(&played_frames);
        let sr_t = Arc::clone(&current_sr);
        let base_pos_t = Arc::clone(&base_pos_bits);
        let excl_active_t = Arc::clone(&exclusive_active);

        thread::Builder::new()
            .name("beats-audio".into())
            .spawn(move || {
                producer_loop(
                    cmd_rx,
                    ev_tx,
                    dsp_params,
                    crossfade,
                    gapless,
                    exclusive_mode,
                    device_name,
                    fade_pause_ms,
                    resolver,
                    analyzer_t,
                    paused_t,
                    vol_t,
                    muted_t,
                    ring_t,
                    played_t,
                    sr_t,
                    base_pos_t,
                    excl_active_t,
                );
            })
            .expect("spawn audio producer thread");

        Self {
            cmd_tx,
            events_rx,
            analyzer,
            paused,
            volume_bits,
            muted: muted_flag,
            played_frames,
            current_sr,
            base_pos_bits,
            exclusive_active,
            state: PlaybackState::Stopped,
            format: StreamFormat::default(),
        }
    }

    pub fn load(&mut self, src: TrackSource, start_sec: f64, autoplay: bool) {
        self.state = PlaybackState::Buffering;
        let _ = self.cmd_tx.send(EngineCmd::Load {
            src,
            start_sec,
            autoplay,
        });
    }

    pub fn seek(&self, seconds: f64) {
        let _ = self.cmd_tx.send(EngineCmd::Seek(seconds));
    }

    pub fn play(&mut self) {
        self.paused.store(false, Ordering::Relaxed);
        if self.state == PlaybackState::Paused {
            self.state = PlaybackState::Playing;
        }
    }

    pub fn pause(&mut self) {
        self.paused.store(true, Ordering::Relaxed);
        if self.state == PlaybackState::Playing {
            self.state = PlaybackState::Paused;
        }
    }

    pub fn toggle(&mut self) {
        if self.paused.load(Ordering::Relaxed) {
            self.play();
        } else {
            self.pause();
        }
    }

    pub fn stop(&mut self) {
        self.paused.store(true, Ordering::Relaxed);
        self.state = PlaybackState::Stopped;
        let _ = self.cmd_tx.send(EngineCmd::Stop);
    }

    /// Synchronously drops open local decoder file handles while keeping the live in-memory
    /// SPSC ring buffer (~2.0 s headroom) playing uninterrupted so Windows tag/artwork/lyrics
    /// writes finish with zero audible flicker or playback pause.
    pub fn release_file_handles(&self) {
        let (tx, rx) = mpsc::channel();
        let _ = self.cmd_tx.send(EngineCmd::ReleaseHandles(tx));
        let _ = rx.recv_timeout(Duration::from_millis(400));
    }

    /// Reopens the currently playing local track's decoder in-place after an atomic file write
    /// and seeks to the exact tail of the live SPSC ring buffer without flushing a single frame.
    pub fn reopen_current(&self, track_id: i64, new_path: String) {
        let _ = self.cmd_tx.send(EngineCmd::ReopenCurrent { track_id, new_path });
    }

    /// Synchronously drops only the preloaded gapless next-track decoder handle without
    /// interrupting currently playing audio.
    pub fn release_preloaded_next(&self) {
        let (tx, rx) = mpsc::channel();
        let _ = self.cmd_tx.send(EngineCmd::ReleasePreloadedNext(tx));
        let _ = rx.recv_timeout(Duration::from_millis(400));
    }

    pub fn set_volume(&self, v: f32) {
        self.volume_bits
            .store(v.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    }

    pub fn set_muted(&self, m: bool) {
        self.muted.store(m, Ordering::Relaxed);
    }

    pub fn update_dsp(&self, params: DspParams) {
        let _ = self.cmd_tx.send(EngineCmd::UpdateDsp(params));
    }

    pub fn set_crossfade(&self, sec: f32) {
        let _ = self.cmd_tx.send(EngineCmd::SetCrossfade(sec));
    }

    pub fn set_gapless(&self, enabled: bool) {
        let _ = self.cmd_tx.send(EngineCmd::SetGapless(enabled));
    }

    pub fn set_device(&self, dev: Option<String>) {
        let _ = self.cmd_tx.send(EngineCmd::SetDevice(dev));
    }

    pub fn set_exclusive_mode(&self, enabled: bool) {
        let _ = self.cmd_tx.send(EngineCmd::SetExclusiveMode(enabled));
    }

    pub fn is_exclusive_active(&self) -> bool {
        self.exclusive_active.load(Ordering::Relaxed)
    }

    pub fn set_next_track(&self, next: Option<TrackSource>) {
        let _ = self.cmd_tx.send(EngineCmd::SetNextTrack(next));
    }

    pub fn position(&self) -> f64 {
        let sr = self.current_sr.load(Ordering::Relaxed).max(1) as f64;
        let base = f64::from_bits(self.base_pos_bits.load(Ordering::Relaxed));
        let played = self.played_frames.load(Ordering::Relaxed);
        base + played as f64 / sr
    }

    pub fn poll_events(&mut self) -> Vec<EngineEvent> {
        let mut out = Vec::new();
        while let Ok(ev) = self.events_rx.try_recv() {
            match &ev {
                EngineEvent::StateChanged(s) => self.state = *s,
                EngineEvent::FormatChanged(f) => self.format = f.clone(),
                _ => {}
            }
            out.push(ev);
        }
        out
    }

    pub fn shutdown(&self) {
        let _ = self.cmd_tx.send(EngineCmd::Shutdown);
    }
}

#[allow(clippy::too_many_arguments)]
fn producer_loop(
    cmd_rx: Receiver<EngineCmd>,
    ev_tx: Sender<EngineEvent>,
    dsp_params: DspParams,
    mut crossfade: f32,
    mut gapless: bool,
    mut exclusive_mode: bool,
    mut device_name: Option<String>,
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
) {
    crate::platform::windows::elevate_audio_thread_priority(false);
    let consumer_ticks = Arc::new(AtomicU64::new(0));
    let exclusive_lost = Arc::new(AtomicBool::new(false));
    let mut shared_backend = RodioWasapiSharedBackend::new();
    let mut excl_backend = WasapiExclusiveBackend::new(Arc::clone(&exclusive_lost));
    let mut last_tick: u64 = 0;
    let mut last_tick_at = Instant::now();
    let mut stream_opened_at = Instant::now();

    let make_source = |sr: u32| -> BeatsAudioSource {
        BeatsAudioSource::new(
            Arc::clone(&ring),
            Arc::clone(&played_frames),
            Arc::clone(&analyzer),
            sr,
            Arc::clone(&paused),
            Arc::clone(&exclusive_active),
            Arc::clone(&volume_bits),
            Arc::clone(&muted),
            Arc::clone(&consumer_ticks),
            fade_pause_ms,
        )
    };

    let open_output = |shared: &mut RodioWasapiSharedBackend,
                       excl: &mut WasapiExclusiveBackend,
                       use_excl: bool,
                       dev: Option<&str>,
                       sr: u32|
     -> Result<Option<String>, String> {
        shared.stop_stream();
        excl.stop_stream();
        if use_excl {
            match excl.open_stream(dev, sr, make_source(sr)) {
                Ok(()) => {
                    exclusive_active.store(true, Ordering::Relaxed);
                    return Ok(None);
                }
                Err(excl_err) => {
                    exclusive_active.store(false, Ordering::Relaxed);
                    shared.open_stream(dev, sr, make_source(sr))?;
                    return Ok(Some(excl_err));
                }
            }
        }
        exclusive_active.store(false, Ordering::Relaxed);
        shared.open_stream(dev, sr, make_source(sr))?;
        Ok(None)
    };
    let mut dsp = DspChain::new(dsp_params);
    let mut active_dec: Option<Box<dyn AudioDecoder>> = None;
    let mut active_resamp: Option<LinearResampler> = None;
    let mut active_src: Option<TrackSource> = None;
    let mut next_src_hint: Option<TrackSource> = None;
    let mut next_dec: Option<(Box<dyn AudioDecoder>, TrackSource, Option<LinearResampler>)> = None;
    let mut pending_next_rx: Option<(Arc<AtomicBool>, Receiver<Result<(Box<dyn AudioDecoder>, TrackSource), String>>)> = None;
    let mut preloaded_next: Option<(Box<dyn AudioDecoder>, TrackSource)> = None;
    struct PendingStreamLoad {
        load_id: u64,
        src: TrackSource,
        start_sec: f64,
        tier: u8,
        cancel: Arc<AtomicBool>,
        seek_bits: Arc<AtomicU64>,
        started_at: Instant,
        rx: Receiver<Result<(Box<dyn AudioDecoder>, TrackSource, f64, bool), String>>,
    }

    let mut pending_load: Option<PendingStreamLoad> = None;
    let mut suspended_stream: Option<(TrackSource, f64)> = None;
    let mut load_tier: u8 = 0;
    let mut paused_at: Option<Instant> = None;
    let mut unpaused_at: Option<Instant> = None;
    let mut load_gen: u64 = 0;
    let mut preload_failed_for: Option<(i64, usize)> = None;
    let mut xf_total: usize = 0;
    let mut xf_pos: usize = 0;
    let mut stream_sr: u32 = 0;
    let mut stream_open = false;
    let mut awaiting_first_frames = false;
    let mut released_resume_pos: Option<f64> = None;
    let mut released_eof_drain = false;

    fn open_resolved(
        resolved: ResolvedStream,
        start_sec: f64,
        duration: f64,
    ) -> Result<Box<dyn AudioDecoder>, String> {
        match resolved {
            ResolvedStream::DirectUrl(url, headers) => {
                open_decoder(&url, headers, start_sec, duration)
            }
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

    let spawn_stream_load = |my_gen: u64,
                             src: TrackSource,
                             start_sec: f64,
                             autoplay: bool,
                             tier: u8|
     -> PendingStreamLoad {
        let (tx, rx) = mpsc::channel();
        let src_clone = src.clone();
        let res_clone = Arc::clone(&resolver);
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
    };

    let open_src = |src: &TrackSource, start_sec: f64| -> Result<Box<dyn AudioDecoder>, String> {
        if src.source_kind == "local" {
            open_decoder(&src.path, HashMap::new(), start_sec, src.duration)
        } else {
            let never = AtomicBool::new(false);
            let resolved = resolver(src, 0, &never)?;
            open_resolved(resolved, start_sec, src.duration)
        }
    };

    loop {
        // Drain pending commands
        let mut should_exit = false;
        while let Ok(cmd) = cmd_rx.try_recv() {
            match cmd {
                EngineCmd::Shutdown => {
                    should_exit = true;
                    break;
                }
                EngineCmd::UpdateDsp(p) => dsp.update_params(p),
                EngineCmd::SetCrossfade(c) => crossfade = c.max(0.0),
                EngineCmd::SetGapless(g) => gapless = g,
                EngineCmd::SetNextTrack(n) => {
                    next_src_hint = n;
                    next_dec = None;
                    if let Some((c, _)) = pending_next_rx.take() {
                        c.store(true, Ordering::Relaxed);
                    }
                    preloaded_next = None;
                    preload_failed_for = None;
                }
                EngineCmd::SetDevice(dev) => {
                    device_name = dev;
                    if stream_open && stream_sr > 0 {
                        match open_output(
                            &mut shared_backend,
                            &mut excl_backend,
                            exclusive_mode,
                            device_name.as_deref(),
                            stream_sr,
                        ) {
                            Ok(_) => {
                                stream_opened_at = Instant::now();
                                last_tick = consumer_ticks.load(Ordering::Relaxed);
                                last_tick_at = Instant::now();
                                exclusive_lost.store(false, Ordering::Relaxed);
                            }
                            Err(e) => {
                                let _ = ev_tx.send(EngineEvent::Error(e));
                            }
                        }
                    }
                }
                EngineCmd::SetExclusiveMode(en) => {
                    if en != exclusive_mode {
                        exclusive_mode = en;
                        if exclusive_mode {
                            next_dec = None;
                            xf_total = 0;
                            xf_pos = 0;
                        }
                        if stream_open && stream_sr > 0 {
                            match open_output(
                                &mut shared_backend,
                                &mut excl_backend,
                                exclusive_mode,
                                device_name.as_deref(),
                                stream_sr,
                            ) {
                                Ok(Some(fallback_reason)) if exclusive_mode => {
                                    stream_opened_at = Instant::now();
                                    last_tick = consumer_ticks.load(Ordering::Relaxed);
                                    last_tick_at = Instant::now();
                                    exclusive_lost.store(false, Ordering::Relaxed);
                                    let _ = ev_tx.send(EngineEvent::Error(format!(
                                        "{fallback_reason} — fell back to Shared Mode"
                                    )));
                                }
                                Ok(_) => {
                                    stream_opened_at = Instant::now();
                                    last_tick = consumer_ticks.load(Ordering::Relaxed);
                                    last_tick_at = Instant::now();
                                    exclusive_lost.store(false, Ordering::Relaxed);
                                }
                                Err(e) => {
                                    let _ = ev_tx.send(EngineEvent::Error(e));
                                }
                            }
                        } else if !exclusive_mode {
                            exclusive_active.store(false, Ordering::Relaxed);
                        }
                    }
                }
                EngineCmd::ReleasePreloadedNext(ack) => {
                    next_dec = None;
                    if let Some((c, _)) = pending_next_rx.take() {
                        c.store(true, Ordering::Relaxed);
                    }
                    preloaded_next = None;
                    preload_failed_for = None;
                    let _ = ack.send(());
                }
                EngineCmd::ReleaseHandles(ack) => {
                    if active_dec.is_some()
                        && active_src.as_ref().is_some_and(|s| s.source_kind == "local")
                    {
                        let sr = stream_sr.max(1) as f64;
                        let base = f64::from_bits(base_pos_bits.load(Ordering::Relaxed));
                        let played = played_frames.load(Ordering::Relaxed);
                        let queued = ring.len() as u64;
                        released_resume_pos = Some(base + (played + queued) as f64 / sr);
                        active_dec = None;
                        active_resamp = None;
                    }
                    next_dec = None;
                    if let Some((c, _)) = pending_next_rx.take() {
                        c.store(true, Ordering::Relaxed);
                    }
                    preloaded_next = None;
                    preload_failed_for = None;
                    xf_total = 0;
                    xf_pos = 0;
                    let _ = ack.send(());
                }
                EngineCmd::ReopenCurrent { track_id, new_path } => {
                    let is_target = active_src
                        .as_ref()
                        .is_some_and(|s| s.track_id == track_id && s.source_kind == "local")
                        && active_dec.is_none();
                    if is_target {
                        let dur = if let Some(ref mut src) = active_src {
                            src.path = new_path.clone();
                            src.duration
                        } else {
                            0.0
                        };
                        let target_sec = released_resume_pos.take().unwrap_or_else(|| {
                            let sr = stream_sr.max(1) as f64;
                            let base = f64::from_bits(base_pos_bits.load(Ordering::Relaxed));
                            let played = played_frames.load(Ordering::Relaxed);
                            base + (played + ring.len() as u64) as f64 / sr
                        });
                        if dur > 0.5 && target_sec >= dur - 0.08 {
                            // Remaining tail of the track is already decoded inside `ring`;
                            // let it finish draining naturally instead of seeking past EOF.
                            released_eof_drain = true;
                        } else {
                            let safe_target = if dur > 0.5 {
                                target_sec.clamp(0.0, (dur - 0.08).max(0.0))
                            } else {
                                target_sec.max(0.0)
                            };
                            match open_decoder(&new_path, HashMap::new(), safe_target, dur) {
                                Ok(dec) => {
                                    let dsr = dec.format().sample_rate.max(8000);
                                    active_resamp = if stream_sr > 0 && dsr != stream_sr {
                                        Some(LinearResampler::new(dsr, stream_sr))
                                    } else {
                                        None
                                    };
                                    active_dec = Some(dec);
                                }
                                Err(e) => {
                                    paused.store(true, Ordering::Relaxed);
                                    let _ = ev_tx.send(EngineEvent::StateChanged(PlaybackState::Paused));
                                    let _ = ev_tx.send(EngineEvent::Error(format!(
                                        "Reopen after tag edit failed: {e}"
                                    )));
                                }
                            }
                        }
                    } else {
                        released_resume_pos = None;
                    }
                }
                EngineCmd::Stop => {
                    released_resume_pos = None;
                    released_eof_drain = false;
                    load_gen = load_gen.wrapping_add(1);
                    if let Some(pl) = pending_load.take() {
                        pl.cancel.store(true, Ordering::Relaxed);
                    }
                    suspended_stream = None;
                    load_tier = 0;
                    paused_at = None;
                    unpaused_at = None;
                    active_dec = None;
                    active_resamp = None;
                    active_src = None;
                    next_dec = None;
                    if let Some((c, _)) = pending_next_rx.take() {
                        c.store(true, Ordering::Relaxed);
                    }
                    preloaded_next = None;
                    preload_failed_for = None;
                    xf_total = 0;
                    xf_pos = 0;
                    awaiting_first_frames = false;
                    paused.store(true, Ordering::Relaxed);
                    ring.request_flush();
                    played_frames.store(0, Ordering::Relaxed);
                    base_pos_bits.store(0.0_f64.to_bits(), Ordering::Relaxed);
                    if let Ok(mut r) = analyzer.ring.lock() {
                        r.clear();
                    }
                    let _ = ev_tx.send(EngineEvent::StateChanged(PlaybackState::Stopped));
                }
                EngineCmd::Seek(sec) => {
                    released_eof_drain = false;
                    if released_resume_pos.is_some() && active_dec.is_none() {
                        let target_sec = sec.max(0.0);
                        released_resume_pos = Some(target_sec);
                        ring.request_flush();
                        played_frames.store(0, Ordering::Relaxed);
                        base_pos_bits.store(target_sec.to_bits(), Ordering::Relaxed);
                    } else if let Some(ref pl) = pending_load {
                        let target_sec = sec.max(0.0);
                        pl.seek_bits.store(target_sec.to_bits(), Ordering::Relaxed);
                        base_pos_bits.store(target_sec.to_bits(), Ordering::Relaxed);
                        played_frames.store(0, Ordering::Relaxed);
                    } else if let Some((_, ref mut resume_pos)) = suspended_stream {
                        let target_sec = sec.max(0.0);
                        *resume_pos = target_sec;
                        base_pos_bits.store(target_sec.to_bits(), Ordering::Relaxed);
                        played_frames.store(0, Ordering::Relaxed);
                    } else if active_dec.is_some()
                        && active_src.as_ref().is_some_and(|s| s.source_kind != "local")
                        && paused.load(Ordering::Relaxed)
                    {
                        // Seeking a paused stream: release idle FFmpeg pipe & park at target timestamp
                        let target_sec = sec.max(0.0);
                        if let Some(src) = active_src.take() {
                            suspended_stream = Some((src, target_sec));
                        }
                        active_dec = None;
                        active_resamp = None;
                        ring.request_flush();
                        played_frames.store(0, Ordering::Relaxed);
                        base_pos_bits.store(target_sec.to_bits(), Ordering::Relaxed);
                        paused_at = None;
                        unpaused_at = None;
                    } else if let Some(ref mut dec) = active_dec {
                        let is_stream = active_src
                            .as_ref()
                            .map(|s| s.source_kind != "local")
                            .unwrap_or(false);
                        if is_stream && !paused.load(Ordering::Relaxed) {
                            load_tier = 0;
                            awaiting_first_frames = true;
                            let _ = ev_tx.send(EngineEvent::StateChanged(PlaybackState::Buffering));
                        }
                        if let Ok(()) = dec.seek(sec) {
                            ring.request_flush();
                            played_frames.store(0, Ordering::Relaxed);
                            base_pos_bits.store(sec.max(0.0).to_bits(), Ordering::Relaxed);
                            if let Ok(mut l) = analyzer.loudness.lock() {
                                l.invalidate();
                            }
                            dsp.reset();
                            if let Some(ref mut rs) = active_resamp {
                                rs.reset();
                            }
                            next_dec = None;
                            if let Some((c, _)) = pending_next_rx.take() {
                                c.store(true, Ordering::Relaxed);
                            }
                            preloaded_next = None;
                            preload_failed_for = None;
                            xf_total = 0;
                            xf_pos = 0;
                        } else if awaiting_first_frames {
                            awaiting_first_frames = false;
                            let _ = ev_tx.send(EngineEvent::StateChanged(PlaybackState::Playing));
                        }
                    }
                }
                EngineCmd::Load {
                    src,
                    start_sec,
                    autoplay,
                } => {
                    released_resume_pos = None;
                    released_eof_drain = false;
                    load_gen = load_gen.wrapping_add(1);
                    let my_gen = load_gen;
                    if let Some(pl) = pending_load.take() {
                        pl.cancel.store(true, Ordering::Relaxed);
                    }
                    suspended_stream = None;
                    load_tier = 0;
                    paused_at = None;
                    unpaused_at = None;
                    awaiting_first_frames = false;
                    active_dec = None;
                    active_src = None;
                    active_resamp = None;
                    next_dec = None;
                    if let Some((c, _)) = pending_next_rx.take() {
                        c.store(true, Ordering::Relaxed);
                    }
                    preloaded_next = None;
                    preload_failed_for = None;
                    xf_total = 0;
                    xf_pos = 0;
                    ring.request_flush();
                    played_frames.store(0, Ordering::Relaxed);
                    paused.store(!autoplay, Ordering::Relaxed);

                    if src.source_kind != "local" {
                        let eff_start = start_sec.max(0.0);
                        base_pos_bits.store(eff_start.to_bits(), Ordering::Relaxed);
                        if !autoplay {
                            // Lazy-park paused streaming sessions (e.g. app restart) without spawning
                            // yt-dlp/FFmpeg until the user presses Play, guaranteeing a fresh URL.
                            suspended_stream = Some((src.clone(), eff_start));
                            let fmt = StreamFormat {
                                codec: "STREAM".into(),
                                sample_rate: 48_000,
                                bit_depth: 32,
                                channels: 2,
                                bitrate: 0,
                                duration: src.duration,
                                lossless: false,
                            };
                            let _ = ev_tx.send(EngineEvent::FormatChanged(fmt));
                            let _ = ev_tx.send(EngineEvent::TrackStarted(src));
                            let _ = ev_tx.send(EngineEvent::StateChanged(PlaybackState::Paused));
                        } else {
                            let _ = ev_tx.send(EngineEvent::StateChanged(PlaybackState::Buffering));
                            pending_load = Some(spawn_stream_load(my_gen, src, eff_start, true, 0));
                        }
                    } else {
                        let _ = ev_tx.send(EngineEvent::StateChanged(PlaybackState::Buffering));
                        match open_src(&src, start_sec) {
                            Ok(dec) => {
                                let fmt = dec.format();
                                let sr = fmt.sample_rate.max(8000);
                                if !stream_open || sr != stream_sr || (exclusive_mode && !exclusive_active.load(Ordering::Relaxed)) {
                                    stream_sr = sr;
                                    current_sr.store(sr, Ordering::Relaxed);
                                    if let Ok(mut asr) = analyzer.sample_rate.lock() {
                                        *asr = sr;
                                    }
                                    if let Err(e) = open_output(
                                        &mut shared_backend,
                                        &mut excl_backend,
                                        exclusive_mode,
                                        device_name.as_deref(),
                                        sr,
                                    ) {
                                        let _ = ev_tx.send(EngineEvent::Error(e));
                                        let _ = ev_tx.send(EngineEvent::StateChanged(PlaybackState::Stopped));
                                        active_dec = None;
                                        continue;
                                    }
                                    stream_open = true;
                                    stream_opened_at = Instant::now();
                                    last_tick = consumer_ticks.load(Ordering::Relaxed);
                                    last_tick_at = Instant::now();
                                    exclusive_lost.store(false, Ordering::Relaxed);
                                }
                                base_pos_bits.store(start_sec.max(0.0).to_bits(), Ordering::Relaxed);
                                if let Ok(mut l) = analyzer.loudness.lock() {
                                    l.reset(sr);
                                    if start_sec > 0.5 {
                                        l.invalidate();
                                    }
                                }
                                dsp.reset();
                                let _ = ev_tx.send(EngineEvent::FormatChanged(fmt));
                                let _ = ev_tx.send(EngineEvent::TrackStarted(src.clone()));
                                active_dec = Some(dec);
                                active_src = Some(src);
                                let is_paused = paused.load(Ordering::Relaxed);
                                let _ = ev_tx.send(EngineEvent::StateChanged(if is_paused {
                                    PlaybackState::Paused
                                } else {
                                    PlaybackState::Playing
                                }));
                            }
                            Err(e) => {
                                active_dec = None;
                                active_src = None;
                                let _ = ev_tx.send(EngineEvent::Error(e));
                                let _ = ev_tx.send(EngineEvent::StateChanged(PlaybackState::Stopped));
                            }
                        }
                    }
                }
            }
        }
        if should_exit {
            if let Some(pl) = pending_load.take() {
                pl.cancel.store(true, Ordering::Relaxed);
            }
            if let Some((c, _)) = pending_next_rx.take() {
                c.store(true, Ordering::Relaxed);
            }
            shared_backend.stop_stream();
            excl_backend.stop_stream();
            exclusive_active.store(false, Ordering::Relaxed);
            break;
        }

        // Poll non-blocking background stream load (with 30s timeout)
        let mut completed_load = None;
        let mut load_timed_out = false;
        if let Some(ref pl) = pending_load {
            match pl.rx.try_recv() {
                Ok(res) => completed_load = Some(res),
                Err(mpsc::TryRecvError::Disconnected) => {
                    completed_load = Some(Err("stream loader disconnected".into()));
                }
                Err(mpsc::TryRecvError::Empty) => {
                    if pl.started_at.elapsed() >= Duration::from_secs(30) {
                        pl.cancel.store(true, Ordering::Relaxed);
                        load_timed_out = true;
                    }
                }
            }
        }
        if load_timed_out {
            if let Some(pl) = pending_load.take() {
                let req = f64::from_bits(pl.seek_bits.load(Ordering::Relaxed));
                let resume_pos = if req.is_finite() { req.max(0.0) } else { pl.start_sec };
                suspended_stream = Some((pl.src, resume_pos));
                base_pos_bits.store(resume_pos.to_bits(), Ordering::Relaxed);
                played_frames.store(0, Ordering::Relaxed);
            }
            paused.store(true, Ordering::Relaxed);
            awaiting_first_frames = false;
            let _ = ev_tx.send(EngineEvent::Error("Stream timed out after 30s".into()));
            let _ = ev_tx.send(EngineEvent::StateChanged(PlaybackState::Paused));
        }
        if let Some(res) = completed_load {
            let pl = pending_load.take();
            if let Some(pl) = pl {
                if pl.load_id == load_gen {
                    match res {
                        Ok((mut dec, src, start_sec, autoplay)) => {
                            load_tier = pl.tier;
                            // Only re-seek if a newer seek arrived after open_decoder already started
                            let latest_req = f64::from_bits(pl.seek_bits.load(Ordering::Relaxed));
                            let eff_start = if latest_req.is_finite() && (latest_req - start_sec).abs() > 0.25 {
                                if dec.seek(latest_req).is_ok() {
                                    latest_req
                                } else {
                                    start_sec
                                }
                            } else {
                                start_sec
                            };
                            let fmt = dec.format();
                            let is_paused = paused.load(Ordering::Relaxed);
                            if !autoplay || is_paused {
                                // User paused while buffering — release FFmpeg pipe and park at eff_start
                                drop(dec);
                                suspended_stream = Some((src.clone(), eff_start.max(0.0)));
                                base_pos_bits.store(eff_start.max(0.0).to_bits(), Ordering::Relaxed);
                                played_frames.store(0, Ordering::Relaxed);
                                awaiting_first_frames = false;
                                let _ = ev_tx.send(EngineEvent::FormatChanged(fmt));
                                let _ = ev_tx.send(EngineEvent::TrackStarted(src));
                                let _ = ev_tx.send(EngineEvent::StateChanged(PlaybackState::Paused));
                            } else {
                                let sr = fmt.sample_rate.max(8000);
                                let mut output_ok = true;
                                if !stream_open || sr != stream_sr || (exclusive_mode && !exclusive_active.load(Ordering::Relaxed)) {
                                    stream_sr = sr;
                                    current_sr.store(sr, Ordering::Relaxed);
                                    if let Ok(mut asr) = analyzer.sample_rate.lock() {
                                        *asr = sr;
                                    }
                                    if let Err(e) = open_output(
                                        &mut shared_backend,
                                        &mut excl_backend,
                                        exclusive_mode,
                                        device_name.as_deref(),
                                        sr,
                                    ) {
                                        output_ok = false;
                                        let _ = ev_tx.send(EngineEvent::Error(e));
                                        let _ = ev_tx.send(EngineEvent::StateChanged(PlaybackState::Stopped));
                                    } else {
                                        stream_open = true;
                                        stream_opened_at = Instant::now();
                                        last_tick = consumer_ticks.load(Ordering::Relaxed);
                                        last_tick_at = Instant::now();
                                        exclusive_lost.store(false, Ordering::Relaxed);
                                    }
                                }
                                if output_ok {
                                    base_pos_bits.store(eff_start.max(0.0).to_bits(), Ordering::Relaxed);
                                    if let Ok(mut l) = analyzer.loudness.lock() {
                                        l.reset(sr);
                                        if eff_start > 0.5 {
                                            l.invalidate();
                                        }
                                    }
                                    dsp.reset();
                                    let _ = ev_tx.send(EngineEvent::FormatChanged(fmt));
                                    let _ = ev_tx.send(EngineEvent::TrackStarted(src.clone()));
                                    active_dec = Some(dec);
                                    active_src = Some(src);
                                    // Stay in Buffering until the first decoded PCM frames arrive from FFmpeg
                                    awaiting_first_frames = true;
                                }
                            }
                        }
                        Err(e) => {
                            let req = f64::from_bits(pl.seek_bits.load(Ordering::Relaxed));
                            let resume_pos = if req.is_finite() { req.max(0.0) } else { pl.start_sec };
                            suspended_stream = Some((pl.src, resume_pos));
                            base_pos_bits.store(resume_pos.to_bits(), Ordering::Relaxed);
                            played_frames.store(0, Ordering::Relaxed);
                            paused.store(true, Ordering::Relaxed);
                            awaiting_first_frames = false;
                            active_dec = None;
                            active_src = None;
                            let _ = ev_tx.send(EngineEvent::Error(e));
                            let _ = ev_tx.send(EngineEvent::StateChanged(PlaybackState::Paused));
                        }
                    }
                }
            }
        }

        // Track manual pause duration on active streams so long pauses (>=60s) refresh cleanly
        if paused.load(Ordering::Relaxed) {
            if paused_at.is_none() && active_src.as_ref().is_some_and(|s| s.source_kind != "local") {
                paused_at = Some(Instant::now());
            }
        } else if let Some(since) = paused_at.take() {
            if active_dec.is_some() && active_src.as_ref().is_some_and(|s| s.source_kind != "local") {
                if since.elapsed() >= Duration::from_secs(60) {
                    if let Some(src) = active_src.take() {
                        let sr = stream_sr.max(1) as f64;
                        let cur_pos = (f64::from_bits(base_pos_bits.load(Ordering::Relaxed))
                            + played_frames.load(Ordering::Relaxed) as f64 / sr)
                            .max(0.0);
                        active_dec = None;
                        active_resamp = None;
                        ring.request_flush();
                        played_frames.store(0, Ordering::Relaxed);
                        base_pos_bits.store(cur_pos.to_bits(), Ordering::Relaxed);
                        suspended_stream = Some((src, cur_pos));
                    }
                } else {
                    unpaused_at = Some(Instant::now());
                }
            }
        }

        // Resume a suspended stream (from startup, offline pause, or mid-stream disconnect) with a fresh URL
        if !paused.load(Ordering::Relaxed) && active_dec.is_none() && pending_load.is_none() {
            if let Some((src, resume_pos)) = suspended_stream.take() {
                load_gen = load_gen.wrapping_add(1);
                let my_gen = load_gen;
                load_tier = 0;
                awaiting_first_frames = false;
                ring.request_flush();
                played_frames.store(0, Ordering::Relaxed);
                base_pos_bits.store(resume_pos.max(0.0).to_bits(), Ordering::Relaxed);
                let _ = ev_tx.send(EngineEvent::StateChanged(PlaybackState::Buffering));
                pending_load = Some(spawn_stream_load(my_gen, src, resume_pos, true, 0));
            }
        }

        // Auto-reopen output stream when user resumes playback after a device disconnect
        let is_paused_now = paused.load(Ordering::Relaxed);
        if !is_paused_now && !stream_open && active_dec.is_some() && stream_sr > 0 {
            match open_output(
                &mut shared_backend,
                &mut excl_backend,
                exclusive_mode,
                device_name.as_deref(),
                stream_sr,
            ) {
                Ok(_) => {
                    stream_open = true;
                    stream_opened_at = Instant::now();
                    last_tick = consumer_ticks.load(Ordering::Relaxed);
                    last_tick_at = Instant::now();
                    exclusive_lost.store(false, Ordering::Relaxed);
                }
                Err(e) => {
                    paused.store(true, Ordering::Relaxed);
                    let _ = ev_tx.send(EngineEvent::StateChanged(PlaybackState::Paused));
                    let _ = ev_tx.send(EngineEvent::Error(e));
                }
            }
        }

        // Watchdog: detect disconnected headphones/DAC or stalled virtual endpoint
        if stream_open {
            let cur_tick = consumer_ticks.load(Ordering::Relaxed);
            if cur_tick != last_tick {
                last_tick = cur_tick;
                last_tick_at = Instant::now();
            } else if exclusive_lost.swap(false, Ordering::Relaxed)
                || last_tick_at.elapsed() >= Duration::from_millis(700)
            {
                if exclusive_active.load(Ordering::Relaxed)
                    && stream_opened_at.elapsed() < Duration::from_secs(3)
                {
                    // Exclusive endpoint accepted init but never pulled audio — fall back to Shared Mode
                    if open_output(
                        &mut shared_backend,
                        &mut excl_backend,
                        false,
                        device_name.as_deref(),
                        stream_sr,
                    )
                    .is_ok()
                    {
                        stream_opened_at = Instant::now();
                        last_tick = consumer_ticks.load(Ordering::Relaxed);
                        last_tick_at = Instant::now();
                    }
                } else {
                    // Output device was unplugged / invalidated (e.g., wired earphones disconnected)
                    shared_backend.stop_stream();
                    excl_backend.stop_stream();
                    stream_open = false;
                    exclusive_active.store(false, Ordering::Relaxed);
                    if !is_paused_now && active_dec.is_some() {
                        paused.store(true, Ordering::Relaxed);
                        let _ = ev_tx.send(EngineEvent::StateChanged(PlaybackState::Paused));
                        let _ = ev_tx.send(EngineEvent::Error(
                            "Audio output disconnected — playback paused".into(),
                        ));
                    }
                }
            }
        }

        // Sample-rate-scaled buffer headroom (~2.0s ahead, leaving slack in the 262k lock-free ring)
        let max_queued = ((stream_sr as usize).max(48_000) * 2).min(RING_CAP - BLOCK_FRAMES * 4);
        let queued = ring.len();
        if released_eof_drain && active_dec.is_none() && !paused.load(Ordering::Relaxed) && queued == 0 {
            released_eof_drain = false;
            if let Some(finished_src) = active_src.take() {
                let _ = ev_tx.send(EngineEvent::TrackEnded(finished_src));
            }
            continue;
        }
        if active_dec.is_none() || paused.load(Ordering::Relaxed) || queued >= max_queued {
            thread::sleep(Duration::from_millis(5));
            continue;
        }

        // Poll background next-track preloader without ever blocking audio playback
        if let Some((_, ref rx)) = pending_next_rx {
            match rx.try_recv() {
                Ok(Ok(pair)) => {
                    preloaded_next = Some(pair);
                    pending_next_rx = None;
                }
                Ok(Err(_)) | Err(mpsc::TryRecvError::Disconnected) => {
                    if let Some(ref ns) = next_src_hint {
                        preload_failed_for = Some((ns.track_id, ns.queue_index));
                    }
                    pending_next_rx = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }

        let gain = active_src.as_ref().map(|s| s.gain_linear).unwrap_or(1.0);
        let mut frames = if let Some(ref mut d) = active_dec {
            let out = if let Some(ref mut rs) = active_resamp {
                rs.pull_frames(BLOCK_FRAMES, |n| d.read_frames(n))
            } else {
                d.read_frames(BLOCK_FRAMES)
            };
            // Sync resampler if first decoded frame reveals true rate (e.g. HE-AAC/SBR 24->48 kHz)
            let actual_sr = d.format().sample_rate;
            if actual_sr > 0 && stream_sr > 0 && actual_sr != stream_sr && active_resamp.is_none() {
                active_resamp = Some(LinearResampler::new(actual_sr, stream_sr));
            }
            out
        } else {
            Vec::new()
        };

        let eff_crossfade = if exclusive_mode { 0.0 } else { crossfade };
        // Asynchronously preload upcoming local track ahead of crossfade / gapless boundary.
        // Streaming tracks transition cleanly via TrackEnded after ring drain so yt-dlp never
        // stalls the audio thread or triggers premature/skipped transitions on mismatched durations.
        if (eff_crossfade > 0.1 || gapless)
            && next_dec.is_none()
            && preloaded_next.is_none()
            && pending_next_rx.is_none()
        {
            if let (Some(ref src), Some(ref ns)) = (&active_src, &next_src_hint) {
                if src.source_kind == "local"
                    && ns.source_kind == "local"
                    && preload_failed_for != Some((ns.track_id, ns.queue_index))
                {
                    let dur = src.duration;
                    let sr = stream_sr.max(1) as f64;
                    let base = f64::from_bits(base_pos_bits.load(Ordering::Relaxed));
                    let played = played_frames.load(Ordering::Relaxed);
                    let pos = base + (played + queued as u64) as f64 / sr;
                    let preload_lead = if eff_crossfade > 0.1 {
                        eff_crossfade as f64 + 4.5
                    } else {
                        4.5
                    };
                    if dur > 1.0 && dur - pos <= preload_lead {
                        let (tx, rx) = mpsc::channel();
                        let ns_clone = ns.clone();
                        let cancel = Arc::new(AtomicBool::new(false));
                        let cancel_t = Arc::clone(&cancel);
                        thread::spawn(move || {
                            let opened = open_decoder(&ns_clone.path, HashMap::new(), 0.0, ns_clone.duration);
                            if cancel_t.load(Ordering::Relaxed) {
                                return;
                            }
                            let _ = tx.send(opened.map(|d| (d, ns_clone)));
                        });
                        pending_next_rx = Some((cancel, rx));
                    }
                }
            }
        }

        // Start crossfade once we enter the crossfade window and the preloaded decoder is ready
        if eff_crossfade > 0.1 && next_dec.is_none() {
            if let Some(ref src) = active_src {
                let dur = src.duration;
                let sr = stream_sr.max(1) as f64;
                let base = f64::from_bits(base_pos_bits.load(Ordering::Relaxed));
                let played = played_frames.load(Ordering::Relaxed);
                let pos = base + (played + queued as u64) as f64 / sr;
                if dur > eff_crossfade as f64 + 1.0 && dur - pos <= eff_crossfade as f64 {
                    if let Some((nd, ns)) = preloaded_next.take() {
                        let nsr = nd.format().sample_rate.max(8000);
                        let resamp = if nsr != stream_sr {
                            Some(LinearResampler::new(nsr, stream_sr))
                        } else {
                            None
                        };
                        xf_total = (eff_crossfade * stream_sr as f32) as usize;
                        xf_pos = 0;
                        next_dec = Some((nd, ns, resamp));
                    }
                }
            }
        }

        if !frames.is_empty() && awaiting_first_frames {
            awaiting_first_frames = false;
            let st = if paused.load(Ordering::Relaxed) {
                PlaybackState::Paused
            } else {
                PlaybackState::Playing
            };
            let _ = ev_tx.send(EngineEvent::StateChanged(st));
        }

        if frames.is_empty() {
            let local_gapless_ready = gapless
                && active_src.as_ref().map(|s| s.source_kind == "local").unwrap_or(false)
                && (preloaded_next
                    .as_ref()
                    .map(|(_, ns)| ns.source_kind == "local")
                    .unwrap_or(false)
                    || next_src_hint
                        .as_ref()
                        .map(|ns| ns.source_kind == "local")
                        .unwrap_or(false));
            // Wait for remaining ring buffer audio to finish playing before advancing (crucial for
            // streams so the last ~2s aren't cut off and the UI switches in exact sync with audio).
            if next_dec.is_none() && !local_gapless_ready {
                let rem = ring.len();
                if rem > 0 {
                    thread::sleep(Duration::from_millis(12));
                    continue;
                }
            }
            // Track finished! Emit loudness analysis if valid
            if let Some(finished_src) = active_src.take() {
                if let Ok(l) = analyzer.loudness.lock() {
                    if l.valid {
                        let _ = ev_tx.send(EngineEvent::AnalysisDone(
                            finished_src.track_id,
                            l.summary(),
                        ));
                    }
                }
                // Crossfade handoff: preserve active resampler & exact elapsed position in incoming track
                if let Some((nd, ns, resamp)) = next_dec.take() {
                    let fmt = nd.format();
                    let queued_now = ring.len();
                    let elapsed_sec =
                        xf_pos.saturating_sub(queued_now) as f64 / stream_sr.max(1) as f64;
                    active_dec = Some(nd);
                    active_resamp = resamp;
                    active_src = Some(ns.clone());
                    next_src_hint = None;
                    preload_failed_for = None;
                    xf_total = 0;
                    xf_pos = 0;
                    base_pos_bits.store(elapsed_sec.to_bits(), Ordering::Relaxed);
                    played_frames.store(0, Ordering::Relaxed);
                    if let Ok(mut l) = analyzer.loudness.lock() {
                        l.reset(stream_sr);
                    }
                    if awaiting_first_frames {
                        awaiting_first_frames = false;
                        let _ = ev_tx.send(EngineEvent::StateChanged(PlaybackState::Playing));
                    }
                    let _ = ev_tx.send(EngineEvent::FormatChanged(fmt));
                    let _ = ev_tx.send(EngineEvent::TrackStarted(ns));
                    continue;
                } else if gapless && finished_src.source_kind == "local" {
                    let candidate = preloaded_next
                        .take()
                        .filter(|(_, ns)| ns.source_kind == "local")
                        .or_else(|| {
                            next_src_hint
                                .take()
                                .filter(|ns| ns.source_kind == "local")
                                .and_then(|ns| open_src(&ns, 0.0).ok().map(|nd| (nd, ns)))
                        });
                    if let Some((nd, ns)) = candidate {
                        let fmt = nd.format();
                        let nsr = fmt.sample_rate.max(8000);
                        if nsr == stream_sr {
                            active_dec = Some(nd);
                            active_resamp = None;
                            active_src = Some(ns.clone());
                            next_src_hint = None;
                            preload_failed_for = None;
                            base_pos_bits.store(0.0_f64.to_bits(), Ordering::Relaxed);
                            played_frames.store(0, Ordering::Relaxed);
                            if let Ok(mut l) = analyzer.loudness.lock() {
                                l.reset(stream_sr);
                            }
                            if awaiting_first_frames {
                                awaiting_first_frames = false;
                                let _ = ev_tx.send(EngineEvent::StateChanged(PlaybackState::Playing));
                            }
                            let _ = ev_tx.send(EngineEvent::FormatChanged(fmt));
                            let _ = ev_tx.send(EngineEvent::TrackStarted(ns));
                            continue;
                        }
                    }
                }
                if let Some((c, _)) = pending_next_rx.take() {
                    c.store(true, Ordering::Relaxed);
                }
                preloaded_next = None;
                let dec_fail = active_dec.as_mut().and_then(|d| d.failure_reason());
                active_dec = None;
                active_resamp = None;
                let sr = stream_sr.max(1) as f64;
                let cur_pos = (f64::from_bits(base_pos_bits.load(Ordering::Relaxed))
                    + played_frames.load(Ordering::Relaxed) as f64 / sr)
                    .max(0.0);

                if awaiting_first_frames {
                    awaiting_first_frames = false;
                    let is_offline_fail = dec_fail
                        .as_deref()
                        .is_some_and(crate::ui::style::is_offline_error);
                    if finished_src.source_kind != "local" && load_tier < 2 && !is_offline_fail {
                        // Escalate 0-frame / HTTP 403 / SABR stream failures automatically:
                        // Tier 0 (primary URL) -> Tier 1 (tv/android_vr/web_safari) -> Tier 2 (zero-disk yt-dlp|ffmpeg RAM pipe).
                        load_gen = load_gen.wrapping_add(1);
                        let my_gen = load_gen;
                        let next_tier = load_tier + 1;
                        load_tier = next_tier;
                        let _ = ev_tx.send(EngineEvent::StateChanged(PlaybackState::Buffering));
                        pending_load = Some(spawn_stream_load(my_gen, finished_src, cur_pos, true, next_tier));
                    } else if finished_src.source_kind != "local" {
                        suspended_stream = Some((finished_src, cur_pos));
                        paused.store(true, Ordering::Relaxed);
                        base_pos_bits.store(cur_pos.to_bits(), Ordering::Relaxed);
                        played_frames.store(0, Ordering::Relaxed);
                        let _ = ev_tx.send(EngineEvent::Error(
                            dec_fail.unwrap_or_else(|| "Stream ended before audio started".into()),
                        ));
                        let _ = ev_tx.send(EngineEvent::StateChanged(PlaybackState::Paused));
                    } else {
                        let _ = ev_tx.send(EngineEvent::Error("Stream ended before audio started".into()));
                        let _ = ev_tx.send(EngineEvent::StateChanged(PlaybackState::Stopped));
                    }
                } else if finished_src.source_kind != "local"
                    && (dec_fail.is_some()
                        || (finished_src.duration > 15.0 && cur_pos < finished_src.duration - 10.0))
                {
                    if unpaused_at.take().is_some_and(|t| t.elapsed() < Duration::from_secs(2)) {
                        // CDN closed an idle socket during a manual pause — reconnect transparently in one click
                        load_gen = load_gen.wrapping_add(1);
                        let my_gen = load_gen;
                        load_tier = 0;
                        base_pos_bits.store(cur_pos.to_bits(), Ordering::Relaxed);
                        played_frames.store(0, Ordering::Relaxed);
                        let _ = ev_tx.send(EngineEvent::StateChanged(PlaybackState::Buffering));
                        pending_load = Some(spawn_stream_load(my_gen, finished_src, cur_pos, true, 0));
                    } else {
                        // Mid-stream network disconnect: pause at exact position instead of advancing/erroring,
                        // so reconnecting and pressing Play resumes seamlessly from where playback stopped.
                        suspended_stream = Some((finished_src, cur_pos));
                        paused.store(true, Ordering::Relaxed);
                        base_pos_bits.store(cur_pos.to_bits(), Ordering::Relaxed);
                        played_frames.store(0, Ordering::Relaxed);
                        let _ = ev_tx.send(EngineEvent::StateChanged(PlaybackState::Paused));
                        let _ = ev_tx.send(EngineEvent::Error(
                            dec_fail.unwrap_or_else(|| "stream connection lost".into()),
                        ));
                    }
                } else if let Some(reason) =
                    dec_fail.filter(|_| finished_src.source_kind == "local")
                {
                    // Local file on disconnected USB/network drive: pause cleanly instead of skipping the queue
                    paused.store(true, Ordering::Relaxed);
                    base_pos_bits.store(cur_pos.to_bits(), Ordering::Relaxed);
                    played_frames.store(0, Ordering::Relaxed);
                    let _ = ev_tx.send(EngineEvent::StateChanged(PlaybackState::Paused));
                    let _ = ev_tx.send(EngineEvent::Error(reason));
                } else {
                    let _ = ev_tx.send(EngineEvent::TrackEnded(finished_src));
                }
            }
            continue;
        }

        // True bit-perfect bypass: when WASAPI Exclusive Mode is active, skip software
        // loudness leveling, crossfade, EQ, stereo tools, and soft limiter so PCM reaches
        // the DAC untouched (unmodified when Beats and Windows volume are at 100%).
        let bit_perfect = exclusive_active.load(Ordering::Relaxed);

        if !bit_perfect {
            // Apply leveling gain
            if (gain - 1.0).abs() > 0.001 {
                for f in &mut frames {
                    f[0] *= gain;
                    f[1] *= gain;
                }
            }

            // Mix crossfade if active (exact output-frame pulling eliminates silence gaps and skips)
            if let Some((ref mut nd, ref ns, ref mut resamp)) = next_dec {
                let next_frames = if let Some(rs) = resamp.as_mut() {
                    rs.pull_frames(frames.len(), |n| nd.read_frames(n))
                } else {
                    nd.read_frames(frames.len())
                };
                let ng = ns.gain_linear;
                for (i, f) in frames.iter_mut().enumerate() {
                    let t = ((xf_pos + i) as f32 / xf_total.max(1) as f32).clamp(0.0, 1.0);
                    let out_g = (1.0 - t).sqrt();
                    let in_g = t.sqrt();
                    let nf = next_frames.get(i).copied().unwrap_or([0.0, 0.0]);
                    f[0] = f[0] * out_g + nf[0] * ng * in_g;
                    f[1] = f[1] * out_g + nf[1] * ng * in_g;
                }
                xf_pos += frames.len();
            }
        }

        // Feed loudness meter (read-only analysis; never modifies PCM frames)
        if let Ok(mut l) = analyzer.loudness.lock() {
            l.push(&frames);
        }

        if !bit_perfect {
            // Apply 10-band EQ + stereo tools + soft limiter
            dsp.process(&mut frames, stream_sr);
        }

        // Push into lock-free SPSC ring buffer (zero mutexes on the audio callback)
        let mut offset = 0;
        while offset < frames.len() {
            let pushed = ring.push_slice(&frames[offset..]);
            if pushed == 0 {
                thread::sleep(Duration::from_millis(2));
                if paused.load(Ordering::Relaxed) || !stream_open {
                    break;
                }
            } else {
                offset += pushed;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spsc_ring_push_pop_and_flush() {
        let ring = SpscAudioRing::new();
        let mut gen = ring.flush_gen.load(Ordering::Acquire);
        let input: Vec<[f32; 2]> = (0..1024).map(|i| [i as f32, -(i as f32)]).collect();
        assert_eq!(ring.push_slice(&input), 1024);
        assert_eq!(ring.len(), 1024);

        let mut out = Vec::new();
        ring.pop_into(&mut out, 512, &mut gen);
        assert_eq!(out.len(), 512);
        assert_eq!(out[0], [0.0, 0.0]);
        assert_eq!(out[511], [511.0, -511.0]);
        assert_eq!(ring.len(), 512);

        // Request lock-free flush and push new frames
        ring.request_flush();
        assert_eq!(ring.len(), 0);
        let fresh = [[42.0_f32, -42.0_f32]; 8];
        assert_eq!(ring.push_slice(&fresh), 8);
        assert_eq!(ring.len(), 8);

        out.clear();
        ring.pop_into(&mut out, 64, &mut gen);
        assert_eq!(out.len(), 8);
        assert_eq!(out[0], [42.0, -42.0]);
        assert_eq!(ring.len(), 0);
    }
}
