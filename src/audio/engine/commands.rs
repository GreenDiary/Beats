//! EngineCmd dispatch and command handlers for ProducerState.

use super::producer::{open_src, ProducerState};
use super::{EngineCmd, EngineEvent, PlaybackState, TrackSource};
use crate::audio::decoder::{open_decoder, StreamFormat};
use crate::audio::dsp::LinearResampler;
use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::sync::mpsc::Sender;

impl ProducerState {
    /// Handle one `EngineCmd`. Returns `true` if the producer loop should exit.
    pub(super) fn handle_command(&mut self, cmd: EngineCmd) -> bool {
        match cmd {
            EngineCmd::Shutdown => return true,
            EngineCmd::UpdateDsp(p) => self.dsp.update_params(p),
            EngineCmd::SetCrossfade(c) => self.crossfade = c.max(0.0),
            EngineCmd::SetGapless(g) => self.gapless = g,
            EngineCmd::SetNextTrack(n) => {
                self.next_src_hint = n;
                self.cancel_preloaded_next();
            }
            EngineCmd::SetDevice(dev) => self.cmd_set_device(dev),
            EngineCmd::SetExclusiveMode(en) => self.cmd_set_exclusive_mode(en),
            EngineCmd::ReleasePreloadedNext(ack) => {
                self.cancel_preloaded_next();
                let _ = ack.send(());
            }
            EngineCmd::ReleaseHandles(ack) => self.cmd_release_handles(ack),
            EngineCmd::ReopenCurrent { track_id, new_path } => {
                self.cmd_reopen_current(track_id, new_path);
            }
            EngineCmd::Stop => self.cmd_stop(),
            EngineCmd::Seek(sec) => self.cmd_seek(sec),
            EngineCmd::Load {
                src,
                start_sec,
                autoplay,
            } => self.cmd_load(src, start_sec, autoplay),
        }
        false
    }

    fn cmd_set_device(&mut self, dev: Option<String>) {
        crate::diagnostics::record(
            "INFO",
            "Audio",
            format!("Output device -> {}", dev.as_deref().unwrap_or("System Default")),
        );
        self.device_name = dev;
        if (self.stream_open || self.active_dec.is_some()) && self.stream_sr > 0 {
            let sr = self.stream_sr;
            if let Err(e) = self.reopen_output(sr, true) {
                if !self.paused.load(Ordering::Relaxed) && self.active_dec.is_some() {
                    self.paused.store(true, Ordering::Relaxed);
                    let _ = self.ev_tx.send(EngineEvent::StateChanged(PlaybackState::Paused));
                }
                let _ = self.ev_tx.send(EngineEvent::Error(e));
            }
        }
    }

    fn cmd_set_exclusive_mode(&mut self, en: bool) {
        if en != self.exclusive_mode {
            crate::diagnostics::record("INFO", "WASAPI", format!("Exclusive mode requested -> {en}"));
            self.exclusive_mode = en;
            self.dsp.reset();
            if self.exclusive_mode {
                self.next_dec = None;
                self.xf_total = 0;
                self.xf_pos = 0;
            }
            if self.stream_open && self.stream_sr > 0 {
                let sr = self.stream_sr;
                if let Err(e) = self.reopen_output(sr, true) {
                    if !self.paused.load(Ordering::Relaxed) && self.active_dec.is_some() {
                        self.paused.store(true, Ordering::Relaxed);
                        let _ = self.ev_tx.send(EngineEvent::StateChanged(PlaybackState::Paused));
                    }
                    let _ = self.ev_tx.send(EngineEvent::Error(e));
                }
            } else if !self.exclusive_mode {
                self.exclusive_active.store(false, Ordering::Relaxed);
            }
        }
    }

    fn cmd_release_handles(&mut self, ack: Sender<()>) {
        if self.active_dec.is_some()
            && self.active_src.as_ref().is_some_and(|s| s.source_kind == "local")
        {
            let sr = self.stream_sr.max(1) as f64;
            let base = f64::from_bits(self.base_pos_bits.load(Ordering::Relaxed));
            let played = self.played_frames.load(Ordering::Relaxed);
            let queued = self.ring.len() as u64;
            self.released_resume_pos = Some(base + (played + queued) as f64 / sr);
            self.active_dec = None;
            self.active_resamp = None;
        }
        self.cancel_preloaded_next();
        self.xf_total = 0;
        self.xf_pos = 0;
        let _ = ack.send(());
    }

    fn cmd_reopen_current(&mut self, track_id: i64, new_path: String) {
        let is_target = self
            .active_src
            .as_ref()
            .is_some_and(|s| s.track_id == track_id && s.source_kind == "local")
            && self.active_dec.is_none();
        if is_target {
            let dur = if let Some(ref mut src) = self.active_src {
                src.path = new_path.clone();
                src.duration
            } else {
                0.0
            };
            let target_sec = self.released_resume_pos.take().unwrap_or_else(|| {
                let sr = self.stream_sr.max(1) as f64;
                let base = f64::from_bits(self.base_pos_bits.load(Ordering::Relaxed));
                let played = self.played_frames.load(Ordering::Relaxed);
                base + (played + self.ring.len() as u64) as f64 / sr
            });
            if dur > 0.5 && target_sec >= dur - 0.08 {
                // Remaining tail of the track is already decoded inside `ring`;
                // let it finish draining naturally instead of seeking past EOF.
                self.released_eof_drain = true;
            } else {
                let safe_target = if dur > 0.5 {
                    target_sec.clamp(0.0, (dur - 0.08).max(0.0))
                } else {
                    target_sec.max(0.0)
                };
                match open_decoder(&new_path, HashMap::new(), safe_target, dur) {
                    Ok(dec) => {
                        let dsr = dec.format().sample_rate.max(8000);
                        self.active_resamp = if self.stream_sr > 0 && dsr != self.stream_sr {
                            Some(LinearResampler::new(dsr, self.stream_sr))
                        } else {
                            None
                        };
                        self.active_dec = Some(dec);
                    }
                    Err(e) => {
                        self.paused.store(true, Ordering::Relaxed);
                        let _ = self.ev_tx.send(EngineEvent::StateChanged(PlaybackState::Paused));
                        let _ = self.ev_tx.send(EngineEvent::Error(format!(
                            "Reopen after tag edit failed: {e}"
                        )));
                    }
                }
            }
        } else {
            self.released_resume_pos = None;
        }
    }

    fn cmd_stop(&mut self) {
        self.released_resume_pos = None;
        self.released_eof_drain = false;
        self.load_gen = self.load_gen.wrapping_add(1);
        if let Some(pl) = self.pending_load.take() {
            pl.cancel.store(true, Ordering::Relaxed);
        }
        self.suspended_stream = None;
        self.load_tier = 0;
        self.paused_at = None;
        self.unpaused_at = None;
        self.active_dec = None;
        self.active_resamp = None;
        self.active_src = None;
        self.cancel_preloaded_next();
        self.xf_total = 0;
        self.xf_pos = 0;
        self.awaiting_first_frames = false;
        self.paused.store(true, Ordering::Relaxed);
        self.ring.request_flush();
        self.played_frames.store(0, Ordering::Relaxed);
        self.base_pos_bits.store(0.0_f64.to_bits(), Ordering::Relaxed);
        if let Ok(mut r) = self.analyzer.ring.lock() {
            r.clear();
        }
        let _ = self.ev_tx.send(EngineEvent::StateChanged(PlaybackState::Stopped));
    }

    fn cmd_seek(&mut self, sec: f64) {
        self.released_eof_drain = false;
        if self.released_resume_pos.is_some() && self.active_dec.is_none() {
            let target_sec = sec.max(0.0);
            self.released_resume_pos = Some(target_sec);
            self.ring.request_flush();
            self.played_frames.store(0, Ordering::Relaxed);
            self.base_pos_bits.store(target_sec.to_bits(), Ordering::Relaxed);
        } else if let Some(ref pl) = self.pending_load {
            let target_sec = sec.max(0.0);
            pl.seek_bits.store(target_sec.to_bits(), Ordering::Relaxed);
            self.base_pos_bits.store(target_sec.to_bits(), Ordering::Relaxed);
            self.played_frames.store(0, Ordering::Relaxed);
        } else if let Some((_, ref mut resume_pos)) = self.suspended_stream {
            let target_sec = sec.max(0.0);
            *resume_pos = target_sec;
            self.base_pos_bits.store(target_sec.to_bits(), Ordering::Relaxed);
            self.played_frames.store(0, Ordering::Relaxed);
        } else if self.active_dec.is_some()
            && self.active_src.as_ref().is_some_and(|s| s.source_kind != "local")
            && self.paused.load(Ordering::Relaxed)
        {
            // Seeking a paused stream: release idle FFmpeg pipe & park at target timestamp
            let target_sec = sec.max(0.0);
            if let Some(src) = self.active_src.take() {
                self.suspended_stream = Some((src, target_sec));
            }
            self.active_dec = None;
            self.active_resamp = None;
            self.ring.request_flush();
            self.played_frames.store(0, Ordering::Relaxed);
            self.base_pos_bits.store(target_sec.to_bits(), Ordering::Relaxed);
            self.paused_at = None;
            self.unpaused_at = None;
        } else if let Some(ref mut dec) = self.active_dec {
            let is_stream = self
                .active_src
                .as_ref()
                .map(|s| s.source_kind != "local")
                .unwrap_or(false);
            if is_stream && !self.paused.load(Ordering::Relaxed) {
                self.load_tier = 0;
                self.awaiting_first_frames = true;
                let _ = self.ev_tx.send(EngineEvent::StateChanged(PlaybackState::Buffering));
            }
            if let Ok(()) = dec.seek(sec) {
                self.ring.request_flush();
                self.played_frames.store(0, Ordering::Relaxed);
                self.base_pos_bits.store(sec.max(0.0).to_bits(), Ordering::Relaxed);
                if let Ok(mut l) = self.analyzer.loudness.lock() {
                    l.invalidate();
                }
                self.dsp.reset();
                if let Some(ref mut rs) = self.active_resamp {
                    rs.reset();
                }
                self.next_dec = None;
                if let Some((c, _)) = self.pending_next_rx.take() {
                    c.store(true, Ordering::Relaxed);
                }
                self.preloaded_next = None;
                self.preload_failed_for = None;
                self.xf_total = 0;
                self.xf_pos = 0;
            } else if self.awaiting_first_frames {
                self.awaiting_first_frames = false;
                let _ = self.ev_tx.send(EngineEvent::StateChanged(PlaybackState::Playing));
            }
        }
    }

    fn cmd_load(&mut self, src: TrackSource, start_sec: f64, autoplay: bool) {
        self.released_resume_pos = None;
        self.released_eof_drain = false;
        self.load_gen = self.load_gen.wrapping_add(1);
        let my_gen = self.load_gen;
        if let Some(pl) = self.pending_load.take() {
            pl.cancel.store(true, Ordering::Relaxed);
        }
        self.suspended_stream = None;
        self.load_tier = 0;
        self.paused_at = None;
        self.unpaused_at = None;
        self.awaiting_first_frames = false;
        self.active_dec = None;
        self.active_src = None;
        self.active_resamp = None;
        self.cancel_preloaded_next();
        self.xf_total = 0;
        self.xf_pos = 0;
        self.ring.request_flush();
        self.played_frames.store(0, Ordering::Relaxed);
        self.paused.store(!autoplay, Ordering::Relaxed);

        if src.source_kind != "local" {
            let eff_start = start_sec.max(0.0);
            self.base_pos_bits.store(eff_start.to_bits(), Ordering::Relaxed);
            if !autoplay {
                // Lazy-park paused streaming sessions (e.g. app restart) without spawning
                // yt-dlp/FFmpeg until the user presses Play, guaranteeing a fresh URL.
                self.suspended_stream = Some((src.clone(), eff_start));
                let fmt = StreamFormat {
                    codec: "STREAM".into(),
                    sample_rate: 48_000,
                    bit_depth: 32,
                    channels: 2,
                    bitrate: 0,
                    duration: src.duration,
                    lossless: false,
                };
                let _ = self.ev_tx.send(EngineEvent::FormatChanged(fmt));
                let _ = self.ev_tx.send(EngineEvent::TrackStarted(src));
                let _ = self.ev_tx.send(EngineEvent::StateChanged(PlaybackState::Paused));
            } else {
                let _ = self.ev_tx.send(EngineEvent::StateChanged(PlaybackState::Buffering));
                self.pending_load = Some(self.spawn_stream_load(my_gen, src, eff_start, true, 0));
            }
        } else {
            let _ = self.ev_tx.send(EngineEvent::StateChanged(PlaybackState::Buffering));
            match open_src(&self.resolver, &src, start_sec) {
                Ok(dec) => {
                    let fmt = dec.format();
                    let sr = fmt.sample_rate.max(8000);
                    if !self.stream_open
                        || sr != self.stream_sr
                        || (self.exclusive_mode && !self.exclusive_active.load(Ordering::Relaxed))
                    {
                        self.stream_sr = sr;
                        self.current_sr.store(sr, Ordering::Relaxed);
                        if let Ok(mut asr) = self.analyzer.sample_rate.lock() {
                            *asr = sr;
                        }
                        if let Err(e) = self.reopen_output(sr, false) {
                            let _ = self.ev_tx.send(EngineEvent::Error(e));
                            let _ = self.ev_tx.send(EngineEvent::StateChanged(PlaybackState::Stopped));
                            self.active_dec = None;
                            return;
                        }
                    }
                    self.base_pos_bits.store(start_sec.max(0.0).to_bits(), Ordering::Relaxed);
                    if let Ok(mut l) = self.analyzer.loudness.lock() {
                        l.reset(sr);
                        if start_sec > 0.5 {
                            l.invalidate();
                        }
                    }
                    self.dsp.reset();
                    let _ = self.ev_tx.send(EngineEvent::FormatChanged(fmt));
                    let _ = self.ev_tx.send(EngineEvent::TrackStarted(src.clone()));
                    self.active_dec = Some(dec);
                    self.active_src = Some(src);
                    let is_paused = self.paused.load(Ordering::Relaxed);
                    let _ = self.ev_tx.send(EngineEvent::StateChanged(if is_paused {
                        PlaybackState::Paused
                    } else {
                        PlaybackState::Playing
                    }));
                }
                Err(e) => {
                    self.active_dec = None;
                    self.active_src = None;
                    let _ = self.ev_tx.send(EngineEvent::Error(e));
                    let _ = self.ev_tx.send(EngineEvent::StateChanged(PlaybackState::Stopped));
                }
            }
        }
    }
}
