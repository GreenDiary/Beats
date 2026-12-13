//! Threaded audio engine powered by Symphonia + FFmpeg with dual WASAPI backends:
//! RodioWasapiSharedBackend (Shared Mode) and WasapiExclusiveBackend (Bit-Perfect Exclusive Mode).
use crate::audio::analyzer::{AnalysisSummary, SharedAnalyzer};
use crate::audio::decoder::{open_decoder, AudioDecoder, StreamFormat};
use crate::audio::dsp::{DspChain, DspParams, LinearResampler};
use crate::audio::wasapi_exclusive::WasapiExclusiveBackend;
use cpal::traits::{DeviceTrait, HostTrait};
use rodio::{OutputStream, OutputStreamHandle, Sink, Source};
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const BLOCK_FRAMES: usize = 2048;
const AUDIO_CHUNK_FRAMES: usize = 512;
const INITIAL_BUF_CAPACITY: usize = 48000 * 2;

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

struct SharedPlaybackBuf {
    queue: VecDeque<[f32; 2]>,
}

/// Custom `rodio::Source<Item = f32>` pulling DSP-processed stereo frames in 512-frame batches
/// to minimize mutex contention on the real-time audio callback thread.
pub struct BeatsAudioSource {
    buf: Arc<Mutex<SharedPlaybackBuf>>,
    buf_gen: Arc<AtomicU64>,
    played_frames: Arc<AtomicU64>,
    analyzer: Arc<SharedAnalyzer>,
    sample_rate: u32,
    paused: Arc<AtomicBool>,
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
        buf: Arc<Mutex<SharedPlaybackBuf>>,
        buf_gen: Arc<AtomicU64>,
        played_frames: Arc<AtomicU64>,
        analyzer: Arc<SharedAnalyzer>,
        sample_rate: u32,
        paused: Arc<AtomicBool>,
        volume_bits: Arc<AtomicU32>,
        muted: Arc<AtomicBool>,
        consumer_ticks: Arc<AtomicU64>,
        fade_pause_ms: u32,
    ) -> Self {
        let fade_samples = ((sample_rate as f32) * (fade_pause_ms.max(10) as f32 / 1000.0)).max(1.0);
        let initial_gen = buf_gen.load(Ordering::Acquire);
        Self {
            buf,
            buf_gen,
            played_frames,
            analyzer,
            sample_rate,
            paused,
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
        let cur_gen = self.buf_gen.load(Ordering::Acquire);
        if cur_gen != self.local_gen {
            self.local_buf.clear();
            self.local_pos = 0;
            self.local_gen = cur_gen;
        }
        if self.local_pos >= self.local_buf.len() {
            self.local_buf.clear();
            self.local_pos = 0;
            if let Ok(mut guard) = self.buf.lock() {
                let take = guard.queue.len().min(AUDIO_CHUNK_FRAMES);
                if take > 0 {
                    self.local_buf.extend(guard.queue.drain(..take));
                }
            }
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

        let mut frame = [0.0_f32, 0.0_f32];
        if is_paused {
            self.fade_gain = (self.fade_gain - self.fade_step).max(0.0);
            if self.fade_gain > 0.0 {
                if let Some(f) = self.pop_frame() {
                    frame = [f[0] * self.fade_gain, f[1] * self.fade_gain];
                    self.played_frames.fetch_add(1, Ordering::Relaxed);
                }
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
    Shutdown,
}

pub type StreamResolver = Arc<dyn Fn(&TrackSource) -> Result<(String, HashMap<String, String>), String> + Send + Sync>;

pub struct AudioEngine {
    cmd_tx: Sender<EngineCmd>,
    events_rx: Receiver<EngineEvent>,
    pub analyzer: Arc<SharedAnalyzer>,
    paused: Arc<AtomicBool>,
    volume_bits: Arc<AtomicU32>,
    muted: Arc<AtomicBool>,
    played_frames: Arc<AtomicU64>,
    current_sr: Arc<AtomicU32>,
    base_pos_bits: Arc<Mutex<f64>>,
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
        let playback_buf = Arc::new(Mutex::new(SharedPlaybackBuf {
            queue: VecDeque::with_capacity(INITIAL_BUF_CAPACITY),
        }));
        let buf_gen = Arc::new(AtomicU64::new(0));
        let played_frames = Arc::new(AtomicU64::new(0));
        let current_sr = Arc::new(AtomicU32::new(48000));
        let base_pos_bits = Arc::new(Mutex::new(0.0_f64));
        let exclusive_active = Arc::new(AtomicBool::new(false));

        let analyzer_t = Arc::clone(&analyzer);
        let paused_t = Arc::clone(&paused);
        let vol_t = Arc::clone(&volume_bits);
        let muted_t = Arc::clone(&muted_flag);
        let buf_t = Arc::clone(&playback_buf);
        let gen_t = Arc::clone(&buf_gen);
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
                    buf_t,
                    gen_t,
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
        let base = self.base_pos_bits.lock().map(|g| *g).unwrap_or(0.0);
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
    playback_buf: Arc<Mutex<SharedPlaybackBuf>>,
    buf_gen: Arc<AtomicU64>,
    played_frames: Arc<AtomicU64>,
    current_sr: Arc<AtomicU32>,
    base_pos_bits: Arc<Mutex<f64>>,
    exclusive_active: Arc<AtomicBool>,
) {
    let consumer_ticks = Arc::new(AtomicU64::new(0));
    let exclusive_lost = Arc::new(AtomicBool::new(false));
    let mut shared_backend = RodioWasapiSharedBackend::new();
    let mut excl_backend = WasapiExclusiveBackend::new(Arc::clone(&exclusive_lost));
    let mut last_tick: u64 = 0;
    let mut last_tick_at = Instant::now();
    let mut stream_opened_at = Instant::now();

    let make_source = |sr: u32| -> BeatsAudioSource {
        BeatsAudioSource::new(
            Arc::clone(&playback_buf),
            Arc::clone(&buf_gen),
            Arc::clone(&played_frames),
            Arc::clone(&analyzer),
            sr,
            Arc::clone(&paused),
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
    let mut pending_next_rx: Option<Receiver<Result<(Box<dyn AudioDecoder>, TrackSource), String>>> = None;
    let mut preloaded_next: Option<(Box<dyn AudioDecoder>, TrackSource)> = None;
    let mut preload_failed_for: Option<(i64, usize)> = None;
    let mut xf_total: usize = 0;
    let mut xf_pos: usize = 0;
    let mut stream_sr: u32 = 0;
    let mut stream_open = false;

    let open_src = |src: &TrackSource, start_sec: f64| -> Result<Box<dyn AudioDecoder>, String> {
        if src.source_kind == "local" {
            open_decoder(&src.path, HashMap::new(), start_sec, src.duration)
        } else {
            let (url, headers) = resolver(src)?;
            open_decoder(&url, headers, start_sec, src.duration)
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
                    pending_next_rx = None;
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
                EngineCmd::Stop => {
                    active_dec = None;
                    active_resamp = None;
                    active_src = None;
                    next_dec = None;
                    pending_next_rx = None;
                    preloaded_next = None;
                    preload_failed_for = None;
                    xf_total = 0;
                    xf_pos = 0;
                    paused.store(true, Ordering::Relaxed);
                    if let Ok(mut g) = playback_buf.lock() {
                        g.queue.clear();
                    }
                    buf_gen.fetch_add(1, Ordering::Release);
                    played_frames.store(0, Ordering::Relaxed);
                    if let Ok(mut bp) = base_pos_bits.lock() {
                        *bp = 0.0;
                    }
                    if let Ok(mut r) = analyzer.ring.lock() {
                        r.clear();
                    }
                    let _ = ev_tx.send(EngineEvent::StateChanged(PlaybackState::Stopped));
                }
                EngineCmd::Seek(sec) => {
                    if let Some(ref mut dec) = active_dec {
                        if let Ok(()) = dec.seek(sec) {
                            if let Ok(mut g) = playback_buf.lock() {
                                g.queue.clear();
                            }
                            buf_gen.fetch_add(1, Ordering::Release);
                            played_frames.store(0, Ordering::Relaxed);
                            if let Ok(mut bp) = base_pos_bits.lock() {
                                *bp = sec.max(0.0);
                            }
                            if let Ok(mut l) = analyzer.loudness.lock() {
                                l.invalidate();
                            }
                            dsp.reset();
                            if let Some(ref mut rs) = active_resamp {
                                rs.reset();
                            }
                            next_dec = None;
                            pending_next_rx = None;
                            preloaded_next = None;
                            preload_failed_for = None;
                            xf_total = 0;
                            xf_pos = 0;
                        }
                    }
                }
                EngineCmd::Load {
                    src,
                    start_sec,
                    autoplay,
                } => {
                    let _ = ev_tx.send(EngineEvent::StateChanged(PlaybackState::Buffering));
                    active_resamp = None;
                    next_dec = None;
                    pending_next_rx = None;
                    preloaded_next = None;
                    preload_failed_for = None;
                    xf_total = 0;
                    xf_pos = 0;
                    if let Ok(mut g) = playback_buf.lock() {
                        g.queue.clear();
                    }
                    buf_gen.fetch_add(1, Ordering::Release);
                    played_frames.store(0, Ordering::Relaxed);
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
                                    active_dec = None;
                                    continue;
                                }
                                stream_open = true;
                                stream_opened_at = Instant::now();
                                last_tick = consumer_ticks.load(Ordering::Relaxed);
                                last_tick_at = Instant::now();
                                exclusive_lost.store(false, Ordering::Relaxed);
                            }
                            if let Ok(mut bp) = base_pos_bits.lock() {
                                *bp = start_sec.max(0.0);
                            }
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
                            paused.store(!autoplay, Ordering::Relaxed);
                            let _ = ev_tx.send(EngineEvent::StateChanged(if autoplay {
                                PlaybackState::Playing
                            } else {
                                PlaybackState::Paused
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
        if should_exit {
            shared_backend.stop_stream();
            excl_backend.stop_stream();
            exclusive_active.store(false, Ordering::Relaxed);
            break;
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

        // Check sample-rate-scaled buffer headroom (~1.5s at any sample rate)
        let max_queued = (stream_sr as usize).max(48_000) * 3 / 2;
        let queued = playback_buf.lock().map(|g| g.queue.len()).unwrap_or(0);
        if active_dec.is_none() || queued >= max_queued {
            thread::sleep(Duration::from_millis(4));
            continue;
        }

        // Poll background next-track preloader without ever blocking audio playback
        if let Some(ref rx) = pending_next_rx {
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
            if let Some(ref mut rs) = active_resamp {
                rs.pull_frames(BLOCK_FRAMES, |n| d.read_frames(n))
            } else {
                d.read_frames(BLOCK_FRAMES)
            }
        } else {
            Vec::new()
        };

        let eff_crossfade = if exclusive_mode { 0.0 } else { crossfade };
        // Asynchronously preload upcoming track ahead of crossfade / gapless boundary
        if (eff_crossfade > 0.1 || gapless)
            && next_dec.is_none()
            && preloaded_next.is_none()
            && pending_next_rx.is_none()
        {
            if let (Some(ref src), Some(ref ns)) = (&active_src, &next_src_hint) {
                if preload_failed_for != Some((ns.track_id, ns.queue_index)) {
                    let dur = src.duration;
                    let sr = stream_sr.max(1) as f64;
                    let base = base_pos_bits.lock().map(|g| *g).unwrap_or(0.0);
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
                        let res_clone = Arc::clone(&resolver);
                        thread::spawn(move || {
                            let opened = if ns_clone.source_kind == "local" {
                                open_decoder(&ns_clone.path, HashMap::new(), 0.0, ns_clone.duration)
                            } else {
                                res_clone(&ns_clone).and_then(|(url, headers)| {
                                    open_decoder(&url, headers, 0.0, ns_clone.duration)
                                })
                            };
                            let _ = tx.send(opened.map(|d| (d, ns_clone)));
                        });
                        pending_next_rx = Some(rx);
                    }
                }
            }
        }

        // Start crossfade once we enter the crossfade window and the preloaded decoder is ready
        if eff_crossfade > 0.1 && next_dec.is_none() {
            if let Some(ref src) = active_src {
                let dur = src.duration;
                let sr = stream_sr.max(1) as f64;
                let base = base_pos_bits.lock().map(|g| *g).unwrap_or(0.0);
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

        if frames.is_empty() {
            // If there is no gapless/crossfade next track queued, wait for remaining buffer to finish playing
            if next_dec.is_none() && !(gapless && (preloaded_next.is_some() || next_src_hint.is_some())) {
                let rem = playback_buf.lock().map(|g| g.queue.len()).unwrap_or(0);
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
                    let queued_now = playback_buf.lock().map(|g| g.queue.len()).unwrap_or(0);
                    let elapsed_sec =
                        xf_pos.saturating_sub(queued_now) as f64 / stream_sr.max(1) as f64;
                    active_dec = Some(nd);
                    active_resamp = resamp;
                    active_src = Some(ns.clone());
                    next_src_hint = None;
                    preload_failed_for = None;
                    xf_total = 0;
                    xf_pos = 0;
                    if let Ok(mut bp) = base_pos_bits.lock() {
                        *bp = elapsed_sec;
                    }
                    played_frames.store(0, Ordering::Relaxed);
                    if let Ok(mut l) = analyzer.loudness.lock() {
                        l.reset(stream_sr);
                    }
                    let _ = ev_tx.send(EngineEvent::FormatChanged(fmt));
                    let _ = ev_tx.send(EngineEvent::TrackStarted(ns));
                    continue;
                } else if gapless {
                    let candidate = preloaded_next.take().or_else(|| {
                        next_src_hint.take().and_then(|ns| {
                            open_src(&ns, 0.0).ok().map(|nd| (nd, ns))
                        })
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
                            if let Ok(mut bp) = base_pos_bits.lock() {
                                *bp = 0.0;
                            }
                            played_frames.store(0, Ordering::Relaxed);
                            if let Ok(mut l) = analyzer.loudness.lock() {
                                l.reset(stream_sr);
                            }
                            let _ = ev_tx.send(EngineEvent::FormatChanged(fmt));
                            let _ = ev_tx.send(EngineEvent::TrackStarted(ns));
                            continue;
                        }
                    }
                }
                active_dec = None;
                active_resamp = None;
                let _ = ev_tx.send(EngineEvent::TrackEnded(finished_src));
            }
            continue;
        }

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

        // Feed loudness meter (pre-DSP or post-gain)
        if let Ok(mut l) = analyzer.loudness.lock() {
            l.push(&frames);
        }

        // Apply 10-band EQ + stereo tools + soft limiter
        dsp.process(&mut frames, stream_sr);

        if let Ok(mut g) = playback_buf.lock() {
            g.queue.extend(frames);
        }
    }
}
