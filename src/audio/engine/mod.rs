//! Threaded audio engine powered by Symphonia + FFmpeg with dual WASAPI backends:
//! RodioWasapiSharedBackend (Shared Mode) and WasapiExclusiveBackend (Bit-Perfect Exclusive Mode).

mod backend;
mod commands;
mod playback;
mod producer;
mod ring;

pub use backend::{list_output_devices, AudioBackend, RodioWasapiSharedBackend};
pub use ring::BeatsAudioSource;
pub(crate) use ring::SpscAudioRing;

use crate::audio::analyzer::{AnalysisSummary, SharedAnalyzer};
use crate::audio::decoder::StreamFormat;
use crate::audio::dsp::DspParams;
use producer::producer_loop;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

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
    exclusive_fallback: Arc<AtomicBool>,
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
        let exclusive_fallback = Arc::new(AtomicBool::new(false));

        let analyzer_t = Arc::clone(&analyzer);
        let paused_t = Arc::clone(&paused);
        let vol_t = Arc::clone(&volume_bits);
        let muted_t = Arc::clone(&muted_flag);
        let ring_t = Arc::clone(&ring);
        let played_t = Arc::clone(&played_frames);
        let sr_t = Arc::clone(&current_sr);
        let base_pos_t = Arc::clone(&base_pos_bits);
        let excl_active_t = Arc::clone(&exclusive_active);
        let excl_fallback_t = Arc::clone(&exclusive_fallback);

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
                    excl_fallback_t,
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
            exclusive_fallback,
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

    pub fn take_exclusive_fallback(&self) -> bool {
        self.exclusive_fallback.swap(false, Ordering::AcqRel)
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

