//! Lean Android audio playback thread: Symphonia decode -> LinearResampler -> 10-band DspChain
//! -> lock-free SpscAudioRing -> Oboe/AAudio output, with gapless preload and configurable crossfade.
use crate::oboe_backend::{OboeOutput, OutputSharedState};
use beats_core::audio::decoder::{open_decoder, AudioDecoder};
use beats_core::audio::dsp::{DspChain, DspParams, LinearResampler};
use beats_core::audio::ring::{SpscAudioRing, RING_CAP};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

const DECODE_CHUNK: usize = 2048;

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
        auto_play: bool,
    },
    PreloadNext(Option<AndroidTrackSource>),
    Seek(f64),
    Stop,
    SetDsp(DspParams),
    SetGapless(bool),
    SetCrossfade(f32),
    ReopenOutput,
    Shutdown,
}

pub struct AndroidAudioEngine {
    cmd_tx: Sender<EngineCmd>,
    paused: Arc<AtomicBool>,
    has_active: Arc<AtomicBool>,
    volume_bits: Arc<AtomicU32>,
    ducked: Arc<AtomicBool>,
    played_frames: Arc<AtomicU64>,
    base_pos_bits: Arc<AtomicU64>,
    current_sr: Arc<AtomicU32>,
    ring: Arc<SpscAudioRing>,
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
        let volume_bits = Arc::new(AtomicU32::new(1.0_f32.to_bits()));
        let ducked = Arc::new(AtomicBool::new(false));
        let played_frames = Arc::new(AtomicU64::new(0));
        let base_pos_bits = Arc::new(AtomicU64::new(0.0_f64.to_bits()));
        let current_sr = Arc::new(AtomicU32::new(48_000));
        let ring = Arc::new(SpscAudioRing::new());

        let paused_c = Arc::clone(&paused);
        let has_active_c = Arc::clone(&has_active);
        let vol_c = Arc::clone(&volume_bits);
        let duck_c = Arc::clone(&ducked);
        let played_c = Arc::clone(&played_frames);
        let base_c = Arc::clone(&base_pos_bits);
        let sr_c = Arc::clone(&current_sr);
        let ring_c = Arc::clone(&ring);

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
                    vol_c,
                    duck_c,
                    played_c,
                    base_c,
                    sr_c,
                    ring_c,
                    on_event,
                );
            })
            .expect("spawn beats-android-audio thread");

        Self {
            cmd_tx,
            paused,
            has_active,
            volume_bits,
            ducked,
            played_frames,
            base_pos_bits,
            current_sr,
            ring,
        }
    }

    pub fn load(&self, src: AndroidTrackSource, start_sec: f64, auto_play: bool) {
        let safe_start = if src.duration > 1.5 && start_sec >= src.duration - 1.5 {
            0.0
        } else {
            start_sec.max(0.0)
        };
        self.ring.request_flush();
        self.base_pos_bits
            .store(safe_start.to_bits(), Ordering::Relaxed);
        self.played_frames.store(0, Ordering::Relaxed);
        self.paused.store(!auto_play, Ordering::Release);
        let _ = self.cmd_tx.send(EngineCmd::Load {
            src,
            start_sec: safe_start,
            auto_play,
        });
    }

    pub fn preload_next(&self, next: Option<AndroidTrackSource>) {
        let _ = self.cmd_tx.send(EngineCmd::PreloadNext(next));
    }

    pub fn set_paused(&self, is_paused: bool) {
        self.paused.store(is_paused, Ordering::Release);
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
        self.ring.request_flush();
        self.base_pos_bits.store(target.to_bits(), Ordering::Relaxed);
        self.played_frames.store(0, Ordering::Relaxed);
        let _ = self.cmd_tx.send(EngineCmd::Seek(target));
    }

    pub fn stop(&self) {
        self.paused.store(true, Ordering::Release);
        self.has_active.store(false, Ordering::Release);
        self.ring.request_flush();
        let _ = self.cmd_tx.send(EngineCmd::Stop);
    }

    pub fn update_dsp(&self, params: DspParams) {
        let _ = self.cmd_tx.send(EngineCmd::SetDsp(params));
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
    resampler: Option<LinearResampler>,
    decoded_eof: bool,
}

#[allow(clippy::too_many_arguments)]
fn audio_worker(
    cmd_rx: Receiver<EngineCmd>,
    initial_dsp: DspParams,
    mut gapless: bool,
    mut crossfade_sec: f32,
    paused: Arc<AtomicBool>,
    has_active: Arc<AtomicBool>,
    volume_bits: Arc<AtomicU32>,
    ducked: Arc<AtomicBool>,
    played_frames: Arc<AtomicU64>,
    base_pos_bits: Arc<AtomicU64>,
    current_sr: Arc<AtomicU32>,
    ring: Arc<SpscAudioRing>,
    on_event: Arc<dyn Fn(AndroidEngineEvent) + Send + Sync>,
) {
    let mut dsp = DspChain::new(initial_dsp);
    let mut output: Option<OboeOutput> = None;
    let mut active: Option<ActiveDecoder> = None;
    let mut last_src: Option<AndroidTrackSource> = None;
    let mut next_src: Option<AndroidTrackSource> = None;
    let mut next_dec: Option<ActiveDecoder> = None;
    let mut pending: Vec<[f32; 2]> = Vec::new();
    let mut pending_pos: usize = 0;

    let open_output = |pref_sr: u32| -> Result<OboeOutput, String> {
        OboeOutput::open(
            pref_sr,
            OutputSharedState {
                ring: Arc::clone(&ring),
                paused: Arc::clone(&paused),
                volume_bits: Arc::clone(&volume_bits),
                ducked: Arc::clone(&ducked),
                played_frames: Arc::clone(&played_frames),
            },
        )
    };

    let build_resampler = |src_sr: u32, dst_sr: u32| -> Option<LinearResampler> {
        if src_sr != dst_sr && src_sr > 0 && dst_sr > 0 {
            Some(LinearResampler::new(src_sr, dst_sr))
        } else {
            None
        }
    };

    loop {
        let mut pending_seek: Option<f64> = None;
        while let Ok(cmd) = cmd_rx.try_recv() {
            match cmd {
                EngineCmd::Shutdown => return,
                EngineCmd::Stop => {
                    pending_seek = None;
                    active = None;
                    last_src = None;
                    next_dec = None;
                    pending.clear();
                    pending_pos = 0;
                    has_active.store(false, Ordering::Release);
                    paused.store(true, Ordering::Release);
                    ring.request_flush();
                    played_frames.store(0, Ordering::Relaxed);
                    base_pos_bits.store(0.0_f64.to_bits(), Ordering::Relaxed);
                }
                EngineCmd::SetDsp(p) => dsp.update_params(p),
                EngineCmd::SetGapless(g) => gapless = g,
                EngineCmd::SetCrossfade(s) => crossfade_sec = s.clamp(0.0, 12.0),
                EngineCmd::PreloadNext(src) => {
                    next_src = src;
                    next_dec = None;
                }
                EngineCmd::ReopenOutput => {
                    let sr = {
                        let sr = current_sr.load(Ordering::Relaxed);
                        if sr >= 8_000 { sr } else { 48_000 }
                    };
                    output = None;
                    match open_output(sr) {
                        Ok(o) => {
                            let actual_sr = o.sample_rate();
                            current_sr.store(actual_sr, Ordering::Relaxed);
                            if let Some(ref mut a) = active {
                                a.resampler = build_resampler(a.dec.format().sample_rate, actual_sr);
                            }
                            output = Some(o);
                        }
                        Err(e) => on_event(AndroidEngineEvent::Error(e)),
                    }
                }
                EngineCmd::Seek(sec) => {
                    // Coalesce rapid scrub seeks so only the latest target position is decoded.
                    pending_seek = Some(sec.max(0.0));
                }
                EngineCmd::Load {
                    src,
                    start_sec,
                    auto_play,
                } => {
                    pending_seek = None;
                    ring.request_flush();
                    pending.clear();
                    pending_pos = 0;
                    dsp.reset();
                    next_dec = None;
                    last_src = Some(src.clone());
                    let safe_start = if src.duration > 1.5 && start_sec >= src.duration - 1.5 {
                        0.0
                    } else {
                        start_sec.max(0.0)
                    };
                    match open_decoder(&src.path, HashMap::new(), safe_start, src.duration) {
                        Ok(dec) => {
                            let fmt = dec.format();
                            let pref_sr = if fmt.sample_rate > 0 {
                                fmt.sample_rate
                            } else {
                                48_000
                            };
                            let needs_open = output.as_ref().map(|o| !o.is_healthy()).unwrap_or(true);
                            if needs_open {
                                output = None;
                                match open_output(pref_sr) {
                                    Ok(o) => {
                                        current_sr.store(o.sample_rate(), Ordering::Relaxed);
                                        output = Some(o);
                                    }
                                    Err(e) => {
                                        has_active.store(false, Ordering::Release);
                                        on_event(AndroidEngineEvent::Error(e));
                                        continue;
                                    }
                                }
                            }
                            let out_sr = {
                                let sr = current_sr.load(Ordering::Relaxed);
                                if sr >= 8_000 { sr } else { 48_000 }
                            };
                            let resampler = build_resampler(fmt.sample_rate, out_sr);
                            played_frames.store(0, Ordering::Relaxed);
                            base_pos_bits.store(safe_start.to_bits(), Ordering::Relaxed);
                            paused.store(!auto_play, Ordering::Release);
                            active = Some(ActiveDecoder {
                                src,
                                dec,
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

        // Auto-recover if Android AudioFlinger disconnected the Oboe stream while paused/backgrounded
        if !paused.load(Ordering::Acquire) {
            if let Some(ref o) = output {
                if !o.is_healthy() {
                    let sr = {
                        let sr = current_sr.load(Ordering::Relaxed);
                        if sr >= 8_000 { sr } else { 48_000 }
                    };
                    output = None;
                    if let Ok(new_out) = open_output(sr) {
                        let actual_sr = new_out.sample_rate();
                        current_sr.store(actual_sr, Ordering::Relaxed);
                        if let Some(ref mut a) = active {
                            a.resampler = build_resampler(a.dec.format().sample_rate, actual_sr);
                        }
                        output = Some(new_out);
                    }
                }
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
                ring.request_flush();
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
                ring.request_flush();
                pending.clear();
                pending_pos = 0;
                dsp.reset();
                if let Ok(dec) = open_decoder(&src.path, HashMap::new(), sec, src.duration) {
                    let out_sr = {
                        let sr = current_sr.load(Ordering::Relaxed);
                        if sr >= 8_000 { sr } else { 48_000 }
                    };
                    let resampler = build_resampler(dec.format().sample_rate, out_sr);
                    base_pos_bits.store(sec.to_bits(), Ordering::Relaxed);
                    played_frames.store(0, Ordering::Relaxed);
                    active = Some(ActiveDecoder {
                        src: src.clone(),
                        dec,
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
                if let Ok(dec) = open_decoder(&ns.path, HashMap::new(), 0.0, ns.duration) {
                    let out_sr = {
                        let sr = current_sr.load(Ordering::Relaxed);
                        if sr >= 8_000 { sr } else { 48_000 }
                    };
                    let resampler = build_resampler(dec.format().sample_rate, out_sr);
                    next_dec = Some(ActiveDecoder {
                        src: ns.clone(),
                        dec,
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
                let mut frames = if let Some(ref mut rs) = a.resampler {
                    let dec = &mut a.dec;
                    rs.pull_frames(DECODE_CHUNK, |n| dec.read_frames(n))
                } else {
                    a.dec.read_frames(DECODE_CHUNK)
                };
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
            } else if (gapless || crossfade_sec > 0.05) && next_dec.is_some() {
                // Seamless gapless handoff while ring buffer continues draining uninterrupted
                let next_active = next_dec.take().unwrap();
                let next_id = next_active.src.track_id;
                last_src = Some(next_active.src.clone());
                next_src = None;
                active = Some(next_active);
                played_frames.store(0, Ordering::Relaxed);
                base_pos_bits.store(0.0_f64.to_bits(), Ordering::Relaxed);
                on_event(AndroidEngineEvent::GaplessAdvanced(next_id));
            } else if ring.is_empty() && !paused.load(Ordering::Acquire) {
                finished_id = Some(a.src.track_id);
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
