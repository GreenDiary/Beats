//! Stream polling, watchdog recovery, decoding, crossfade/gapless handoff, DSP, and ring feeding.

use super::producer::{open_src, ProducerState};
use super::{AudioBackend, EngineEvent, PlaybackState, BLOCK_FRAMES, RING_CAP};
use crate::audio::decoder::open_decoder;
use crate::audio::dsp::LinearResampler;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

impl ProducerState {
    /// Poll non-blocking background stream load (with 30s timeout).
    pub(super) fn poll_pending_load(&mut self) {
        let mut completed_load = None;
        let mut load_timed_out = false;
        if let Some(ref pl) = self.pending_load {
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
            if let Some(pl) = self.pending_load.take() {
                let req = f64::from_bits(pl.seek_bits.load(Ordering::Relaxed));
                let resume_pos = if req.is_finite() { req.max(0.0) } else { pl.start_sec };
                self.suspended_stream = Some((pl.src, resume_pos));
                self.base_pos_bits.store(resume_pos.to_bits(), Ordering::Relaxed);
                self.played_frames.store(0, Ordering::Relaxed);
            }
            self.paused.store(true, Ordering::Relaxed);
            self.awaiting_first_frames = false;
            let _ = self.ev_tx.send(EngineEvent::Error("Stream timed out after 30s".into()));
            let _ = self.ev_tx.send(EngineEvent::StateChanged(PlaybackState::Paused));
        }
        if let Some(res) = completed_load {
            let pl = self.pending_load.take();
            if let Some(pl) = pl {
                if pl.load_id == self.load_gen {
                    match res {
                        Ok((mut dec, src, start_sec, autoplay)) => {
                            self.load_tier = pl.tier;
                            // Only re-seek if a newer seek arrived after open_decoder already started
                            let latest_req = f64::from_bits(pl.seek_bits.load(Ordering::Relaxed));
                            let eff_start =
                                if latest_req.is_finite() && (latest_req - start_sec).abs() > 0.25 {
                                    if dec.seek(latest_req).is_ok() {
                                        latest_req
                                    } else {
                                        start_sec
                                    }
                                } else {
                                    start_sec
                                };
                            let fmt = dec.format();
                            let is_paused = self.paused.load(Ordering::Relaxed);
                            if !autoplay || is_paused {
                                // User paused while buffering — release FFmpeg pipe and park at eff_start
                                drop(dec);
                                self.suspended_stream = Some((src.clone(), eff_start.max(0.0)));
                                self.base_pos_bits
                                    .store(eff_start.max(0.0).to_bits(), Ordering::Relaxed);
                                self.played_frames.store(0, Ordering::Relaxed);
                                self.awaiting_first_frames = false;
                                let _ = self.ev_tx.send(EngineEvent::FormatChanged(fmt));
                                let _ = self.ev_tx.send(EngineEvent::TrackStarted(src));
                                let _ = self.ev_tx.send(EngineEvent::StateChanged(PlaybackState::Paused));
                            } else {
                                let sr = fmt.sample_rate.max(8000);
                                let mut output_ok = true;
                                if !self.stream_open
                                    || sr != self.stream_sr
                                    || (self.exclusive_mode
                                        && !self.exclusive_active.load(Ordering::Relaxed))
                                {
                                    self.stream_sr = sr;
                                    self.current_sr.store(sr, Ordering::Relaxed);
                                    if let Ok(mut asr) = self.analyzer.sample_rate.lock() {
                                        *asr = sr;
                                    }
                                    if let Err(e) = self.reopen_output(sr, false) {
                                        output_ok = false;
                                        let _ = self.ev_tx.send(EngineEvent::Error(e));
                                        let _ = self
                                            .ev_tx
                                            .send(EngineEvent::StateChanged(PlaybackState::Stopped));
                                    }
                                }
                                if output_ok {
                                    self.base_pos_bits
                                        .store(eff_start.max(0.0).to_bits(), Ordering::Relaxed);
                                    if let Ok(mut l) = self.analyzer.loudness.lock() {
                                        l.reset(sr);
                                        if eff_start > 0.5 {
                                            l.invalidate();
                                        }
                                    }
                                    self.dsp.reset();
                                    let _ = self.ev_tx.send(EngineEvent::FormatChanged(fmt));
                                    let _ = self.ev_tx.send(EngineEvent::TrackStarted(src.clone()));
                                    self.active_dec = Some(dec);
                                    self.active_src = Some(src);
                                    // Stay in Buffering until the first decoded PCM frames arrive from FFmpeg
                                    self.awaiting_first_frames = true;
                                }
                            }
                        }
                        Err(e) => {
                            let req = f64::from_bits(pl.seek_bits.load(Ordering::Relaxed));
                            let resume_pos =
                                if req.is_finite() { req.max(0.0) } else { pl.start_sec };
                            self.suspended_stream = Some((pl.src, resume_pos));
                            self.base_pos_bits.store(resume_pos.to_bits(), Ordering::Relaxed);
                            self.played_frames.store(0, Ordering::Relaxed);
                            self.paused.store(true, Ordering::Relaxed);
                            self.awaiting_first_frames = false;
                            self.active_dec = None;
                            self.active_src = None;
                            let _ = self.ev_tx.send(EngineEvent::Error(e));
                            let _ = self.ev_tx.send(EngineEvent::StateChanged(PlaybackState::Paused));
                        }
                    }
                }
            }
        }
    }

    /// Track manual pause duration on active streams so long pauses (>=60s) refresh cleanly,
    /// and resume suspended streams with a fresh URL when unpaused.
    pub(super) fn check_pause_and_resume(&mut self) {
        if self.paused.load(Ordering::Relaxed) {
            if self.paused_at.is_none()
                && self.active_src.as_ref().is_some_and(|s| s.source_kind != "local")
            {
                self.paused_at = Some(Instant::now());
            }
        } else if let Some(since) = self.paused_at.take() {
            if self.active_dec.is_some()
                && self.active_src.as_ref().is_some_and(|s| s.source_kind != "local")
            {
                if since.elapsed() >= Duration::from_secs(60) {
                    if let Some(src) = self.active_src.take() {
                        let sr = self.stream_sr.max(1) as f64;
                        let cur_pos = (f64::from_bits(self.base_pos_bits.load(Ordering::Relaxed))
                            + self.played_frames.load(Ordering::Relaxed) as f64 / sr)
                            .max(0.0);
                        self.active_dec = None;
                        self.active_resamp = None;
                        self.ring.request_flush();
                        self.played_frames.store(0, Ordering::Relaxed);
                        self.base_pos_bits.store(cur_pos.to_bits(), Ordering::Relaxed);
                        self.suspended_stream = Some((src, cur_pos));
                    }
                } else {
                    self.unpaused_at = Some(Instant::now());
                }
            }
        }

        // Resume a suspended stream (from startup, offline pause, or mid-stream disconnect) with a fresh URL
        if !self.paused.load(Ordering::Relaxed)
            && self.active_dec.is_none()
            && self.pending_load.is_none()
        {
            if let Some((src, resume_pos)) = self.suspended_stream.take() {
                self.load_gen = self.load_gen.wrapping_add(1);
                let my_gen = self.load_gen;
                self.load_tier = 0;
                self.awaiting_first_frames = false;
                self.ring.request_flush();
                self.played_frames.store(0, Ordering::Relaxed);
                self.base_pos_bits.store(resume_pos.max(0.0).to_bits(), Ordering::Relaxed);
                let _ = self.ev_tx.send(EngineEvent::StateChanged(PlaybackState::Buffering));
                self.pending_load = Some(self.spawn_stream_load(my_gen, src, resume_pos, true, 0));
            }
        }
    }

    /// Auto-reopen output stream when user resumes playback after a device disconnect.
    pub(super) fn auto_reopen_output(&mut self) {
        let is_paused_now = self.paused.load(Ordering::Relaxed);
        if !is_paused_now && !self.stream_open && self.active_dec.is_some() && self.stream_sr > 0 {
            let sr = self.stream_sr;
            if let Err(e) = self.reopen_output(sr, true) {
                self.paused.store(true, Ordering::Relaxed);
                let _ = self.ev_tx.send(EngineEvent::StateChanged(PlaybackState::Paused));
                let _ = self.ev_tx.send(EngineEvent::Error(e));
            }
        }
    }

    /// Detect Windows System Default render device changes (e.g. headphones plugged in or
    /// default output switched in Windows taskbar) and seamlessly re-route playback when
    /// Beats is configured to "System Default".
    pub(super) fn check_default_device_change(&mut self) {
        if self.last_dev_poll.elapsed() < Duration::from_millis(500) {
            return;
        }
        self.last_dev_poll = Instant::now();
        let Some(cur_id) = super::producer::default_render_device_id() else {
            return;
        };
        if self.last_default_dev_id.as_deref() == Some(cur_id.as_str()) {
            return;
        }
        self.last_default_dev_id = Some(cur_id);
        if self.device_name.is_none() && self.stream_open && self.stream_sr > 0 {
            crate::diagnostics::record(
                "INFO",
                "Audio",
                "Default Windows output device changed — switching seamlessly",
            );
            let sr = self.stream_sr;
            if let Err(e) = self.reopen_output(sr, false) {
                crate::diagnostics::record_error(
                    "Audio",
                    format!("Seamless default-device switch failed: {e}"),
                );
                if !self.paused.load(Ordering::Relaxed) && self.active_dec.is_some() {
                    self.paused.store(true, Ordering::Relaxed);
                    let _ = self.ev_tx.send(EngineEvent::StateChanged(PlaybackState::Paused));
                    let _ = self.ev_tx.send(EngineEvent::Error(
                        "Audio output disconnected — playback paused".into(),
                    ));
                }
            }
        }
    }

    /// Watchdog: detect disconnected headphones/DAC or stalled virtual Exclusive endpoint.
    pub(super) fn check_watchdog(&mut self) {
        if !self.stream_open {
            return;
        }
        let is_paused_now = self.paused.load(Ordering::Relaxed);
        let cur_tick = self.consumer_ticks.load(Ordering::Relaxed);
        if cur_tick != self.last_tick {
            self.last_tick = cur_tick;
            self.last_tick_at = Instant::now();
        } else if self.exclusive_lost.swap(false, Ordering::Relaxed)
            || self.last_tick_at.elapsed() >= Duration::from_millis(700)
        {
            if self.exclusive_active.load(Ordering::Relaxed)
                && self.stream_opened_at.elapsed() < Duration::from_secs(3)
            {
                // Exclusive endpoint accepted init but never pulled audio — fall back to Shared Mode
                crate::diagnostics::record(
                    "WARN",
                    "Watchdog",
                    "Exclusive endpoint stalled; falling back to Shared Mode",
                );
                self.exclusive_mode = false;
                self.dsp.reset();
                self.stream_open = false;
                let sr = self.stream_sr;
                if self.reopen_output(sr, false).is_ok() {
                    self.exclusive_fallback.store(true, Ordering::Release);
                } else if !is_paused_now && self.active_dec.is_some() {
                    self.paused.store(true, Ordering::Relaxed);
                    let _ = self.ev_tx.send(EngineEvent::StateChanged(PlaybackState::Paused));
                    let _ = self.ev_tx.send(EngineEvent::Error(
                        "Audio output stalled — playback paused".into(),
                    ));
                }
            } else {
                // Output device was unplugged / invalidated (e.g., wired earphones or Bluetooth disconnected)
                let had_stable_stream = self.stream_opened_at.elapsed() >= Duration::from_secs(2);
                self.shared_backend.stop_stream();
                self.excl_backend.stop_stream();
                self.stream_open = false;
                self.exclusive_active.store(false, Ordering::Relaxed);
                // When set to System Default and actively playing, try seamlessly re-routing to
                // the active Windows default endpoint once before falling back to pausing.
                if had_stable_stream
                    && self.device_name.is_none()
                    && !is_paused_now
                    && self.active_dec.is_some()
                    && self.stream_sr > 0
                {
                    let sr = self.stream_sr;
                    if self.reopen_output(sr, false).is_ok() {
                        crate::diagnostics::record(
                            "INFO",
                            "Watchdog",
                            "Audio output disconnected — seamlessly switched to active System Default",
                        );
                        return;
                    }
                }
                crate::diagnostics::record("WARN", "Watchdog", "Audio output disconnected");
                if !is_paused_now && self.active_dec.is_some() {
                    self.paused.store(true, Ordering::Relaxed);
                    let _ = self.ev_tx.send(EngineEvent::StateChanged(PlaybackState::Paused));
                    let _ = self.ev_tx.send(EngineEvent::Error(
                        "Audio output disconnected — playback paused".into(),
                    ));
                }
            }
        }
    }

    /// Decode one block, manage preloading/crossfade/EOF, run DSP (or bit-perfect bypass), and feed ring.
    pub(super) fn step_decode_and_mix(&mut self) {
        // Sample-rate-scaled buffer headroom (~2.0s ahead, leaving slack in the 262k lock-free ring)
        let max_queued = ((self.stream_sr as usize).max(48_000) * 2).min(RING_CAP - BLOCK_FRAMES * 4);
        let queued = self.ring.len();
        if self.released_eof_drain
            && self.active_dec.is_none()
            && !self.paused.load(Ordering::Relaxed)
            && queued == 0
        {
            self.released_eof_drain = false;
            if let Some(finished_src) = self.active_src.take() {
                let _ = self.ev_tx.send(EngineEvent::TrackEnded(finished_src));
            }
            return;
        }
        if self.active_dec.is_none() || self.paused.load(Ordering::Relaxed) || queued >= max_queued {
            thread::sleep(Duration::from_millis(5));
            return;
        }

        self.poll_next_preloader();

        let gain = self.active_src.as_ref().map(|s| s.gain_linear).unwrap_or(1.0);
        let mut frames = if let Some(ref mut d) = self.active_dec {
            let out = if let Some(ref mut rs) = self.active_resamp {
                rs.pull_frames(BLOCK_FRAMES, |n| d.read_frames(n))
            } else {
                d.read_frames(BLOCK_FRAMES)
            };
            // Sync resampler if first decoded frame reveals true rate (e.g. HE-AAC/SBR 24->48 kHz)
            let actual_sr = d.format().sample_rate;
            if actual_sr > 0
                && self.stream_sr > 0
                && actual_sr != self.stream_sr
                && self.active_resamp.is_none()
            {
                self.active_resamp = Some(LinearResampler::new(actual_sr, self.stream_sr));
            }
            out
        } else {
            Vec::new()
        };

        let eff_crossfade = if self.exclusive_mode { 0.0 } else { self.crossfade };
        self.maybe_preload_next(eff_crossfade, queued);
        self.maybe_start_crossfade(eff_crossfade, queued);

        if !frames.is_empty() && self.awaiting_first_frames {
            self.awaiting_first_frames = false;
            let st = if self.paused.load(Ordering::Relaxed) {
                PlaybackState::Paused
            } else {
                PlaybackState::Playing
            };
            let _ = self.ev_tx.send(EngineEvent::StateChanged(st));
        }

        if frames.is_empty() {
            self.handle_eof();
            return;
        }

        // True bit-perfect bypass: when WASAPI Exclusive Mode is active, skip software
        // loudness leveling, crossfade, EQ, stereo tools, and soft limiter so PCM reaches
        // the DAC untouched (unmodified when Beats and Windows volume are at 100%).
        let bit_perfect = self.exclusive_active.load(Ordering::Relaxed);

        if !bit_perfect {
            // Apply leveling gain
            if (gain - 1.0).abs() > 0.001 {
                for f in &mut frames {
                    f[0] *= gain;
                    f[1] *= gain;
                }
            }

            // Mix crossfade if active (exact output-frame pulling eliminates silence gaps and skips)
            if let Some((ref mut nd, ref ns, ref mut resamp)) = self.next_dec {
                let next_frames = if let Some(rs) = resamp.as_mut() {
                    rs.pull_frames(frames.len(), |n| nd.read_frames(n))
                } else {
                    nd.read_frames(frames.len())
                };
                let ng = ns.gain_linear;
                for (i, f) in frames.iter_mut().enumerate() {
                    let t = ((self.xf_pos + i) as f32 / self.xf_total.max(1) as f32).clamp(0.0, 1.0);
                    let out_g = (1.0 - t).sqrt();
                    let in_g = t.sqrt();
                    let nf = next_frames.get(i).copied().unwrap_or([0.0, 0.0]);
                    f[0] = f[0] * out_g + nf[0] * ng * in_g;
                    f[1] = f[1] * out_g + nf[1] * ng * in_g;
                }
                self.xf_pos += frames.len();
            }
        }

        // Feed loudness meter (read-only analysis; never modifies PCM frames)
        if let Ok(mut l) = self.analyzer.loudness.lock() {
            l.push(&frames);
        }

        if !bit_perfect {
            // Apply 10-band EQ + stereo tools + soft limiter
            self.dsp.process(&mut frames, self.stream_sr);
        }

        // Push into lock-free SPSC ring buffer (zero mutexes on the audio callback)
        let mut offset = 0;
        while offset < frames.len() {
            let pushed = self.ring.push_slice(&frames[offset..]);
            if pushed == 0 {
                thread::sleep(Duration::from_millis(2));
                if self.paused.load(Ordering::Relaxed) || !self.stream_open {
                    break;
                }
            } else {
                offset += pushed;
            }
        }
    }

    fn poll_next_preloader(&mut self) {
        if let Some((_, ref rx)) = self.pending_next_rx {
            match rx.try_recv() {
                Ok(Ok(pair)) => {
                    self.preloaded_next = Some(pair);
                    self.pending_next_rx = None;
                }
                Ok(Err(_)) | Err(mpsc::TryRecvError::Disconnected) => {
                    if let Some(ref ns) = self.next_src_hint {
                        self.preload_failed_for = Some((ns.track_id, ns.queue_index));
                    }
                    self.pending_next_rx = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
    }

    fn maybe_preload_next(&mut self, eff_crossfade: f32, queued: usize) {
        // Asynchronously preload upcoming local track ahead of crossfade / gapless boundary.
        // Streaming tracks transition cleanly via TrackEnded after ring drain so yt-dlp never
        // stalls the audio thread or triggers premature/skipped transitions on mismatched durations.
        if (eff_crossfade > 0.1 || self.gapless)
            && self.next_dec.is_none()
            && self.preloaded_next.is_none()
            && self.pending_next_rx.is_none()
        {
            if let (Some(ref src), Some(ref ns)) = (&self.active_src, &self.next_src_hint) {
                if src.source_kind == "local"
                    && ns.source_kind == "local"
                    && self.preload_failed_for != Some((ns.track_id, ns.queue_index))
                {
                    let dur = src.duration;
                    let sr = self.stream_sr.max(1) as f64;
                    let base = f64::from_bits(self.base_pos_bits.load(Ordering::Relaxed));
                    let played = self.played_frames.load(Ordering::Relaxed);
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
                            let opened =
                                open_decoder(&ns_clone.path, HashMap::new(), 0.0, ns_clone.duration);
                            if cancel_t.load(Ordering::Relaxed) {
                                return;
                            }
                            let _ = tx.send(opened.map(|d| (d, ns_clone)));
                        });
                        self.pending_next_rx = Some((cancel, rx));
                    }
                }
            }
        }
    }

    fn maybe_start_crossfade(&mut self, eff_crossfade: f32, queued: usize) {
        if eff_crossfade > 0.1 && self.next_dec.is_none() {
            if let Some(ref src) = self.active_src {
                let dur = src.duration;
                let sr = self.stream_sr.max(1) as f64;
                let base = f64::from_bits(self.base_pos_bits.load(Ordering::Relaxed));
                let played = self.played_frames.load(Ordering::Relaxed);
                let pos = base + (played + queued as u64) as f64 / sr;
                if dur > eff_crossfade as f64 + 1.0 && dur - pos <= eff_crossfade as f64 {
                    if let Some((nd, ns)) = self.preloaded_next.take() {
                        let nsr = nd.format().sample_rate.max(8000);
                        let resamp = if nsr != self.stream_sr {
                            Some(LinearResampler::new(nsr, self.stream_sr))
                        } else {
                            None
                        };
                        self.xf_total = (eff_crossfade * self.stream_sr as f32) as usize;
                        self.xf_pos = 0;
                        self.next_dec = Some((nd, ns, resamp));
                    }
                }
            }
        }
    }

    fn handle_eof(&mut self) {
        let local_gapless_ready = self.gapless
            && self.active_src.as_ref().map(|s| s.source_kind == "local").unwrap_or(false)
            && (self
                .preloaded_next
                .as_ref()
                .map(|(_, ns)| ns.source_kind == "local")
                .unwrap_or(false)
                || self
                    .next_src_hint
                    .as_ref()
                    .map(|ns| ns.source_kind == "local")
                    .unwrap_or(false));
        // Wait for remaining ring buffer audio to finish playing before advancing (crucial for
        // streams so the last ~2s aren't cut off and the UI switches in exact sync with audio).
        if self.next_dec.is_none() && !local_gapless_ready {
            let rem = self.ring.len();
            if rem > 0 {
                thread::sleep(Duration::from_millis(12));
                return;
            }
        }
        // Track finished! Emit loudness analysis if valid
        if let Some(finished_src) = self.active_src.take() {
            if let Ok(l) = self.analyzer.loudness.lock() {
                if l.valid {
                    let _ = self.ev_tx.send(EngineEvent::AnalysisDone(
                        finished_src.track_id,
                        l.summary(),
                    ));
                }
            }
            // Crossfade handoff: preserve active resampler & exact elapsed position in incoming track
            if let Some((nd, ns, resamp)) = self.next_dec.take() {
                let fmt = nd.format();
                let queued_now = self.ring.len();
                let elapsed_sec =
                    self.xf_pos.saturating_sub(queued_now) as f64 / self.stream_sr.max(1) as f64;
                self.active_dec = Some(nd);
                self.active_resamp = resamp;
                self.active_src = Some(ns.clone());
                self.next_src_hint = None;
                self.preload_failed_for = None;
                self.xf_total = 0;
                self.xf_pos = 0;
                self.base_pos_bits.store(elapsed_sec.to_bits(), Ordering::Relaxed);
                self.played_frames.store(0, Ordering::Relaxed);
                if let Ok(mut l) = self.analyzer.loudness.lock() {
                    l.reset(self.stream_sr);
                }
                if self.awaiting_first_frames {
                    self.awaiting_first_frames = false;
                    let _ = self.ev_tx.send(EngineEvent::StateChanged(PlaybackState::Playing));
                }
                let _ = self.ev_tx.send(EngineEvent::FormatChanged(fmt));
                let _ = self.ev_tx.send(EngineEvent::TrackStarted(ns));
                return;
            } else if self.gapless && finished_src.source_kind == "local" {
                let candidate = self
                    .preloaded_next
                    .take()
                    .filter(|(_, ns)| ns.source_kind == "local")
                    .or_else(|| {
                        self.next_src_hint
                            .take()
                            .filter(|ns| ns.source_kind == "local")
                            .and_then(|ns| {
                                open_src(&self.resolver, &ns, 0.0).ok().map(|nd| (nd, ns))
                            })
                    });
                if let Some((nd, ns)) = candidate {
                    let fmt = nd.format();
                    let nsr = fmt.sample_rate.max(8000);
                    if nsr == self.stream_sr {
                        self.active_dec = Some(nd);
                        self.active_resamp = None;
                        self.active_src = Some(ns.clone());
                        self.next_src_hint = None;
                        self.preload_failed_for = None;
                        self.base_pos_bits.store(0.0_f64.to_bits(), Ordering::Relaxed);
                        self.played_frames.store(0, Ordering::Relaxed);
                        if let Ok(mut l) = self.analyzer.loudness.lock() {
                            l.reset(self.stream_sr);
                        }
                        if self.awaiting_first_frames {
                            self.awaiting_first_frames = false;
                            let _ = self.ev_tx.send(EngineEvent::StateChanged(PlaybackState::Playing));
                        }
                        let _ = self.ev_tx.send(EngineEvent::FormatChanged(fmt));
                        let _ = self.ev_tx.send(EngineEvent::TrackStarted(ns));
                        return;
                    }
                }
            }
            if let Some((c, _)) = self.pending_next_rx.take() {
                c.store(true, Ordering::Relaxed);
            }
            self.preloaded_next = None;
            let dec_fail = self.active_dec.as_mut().and_then(|d| d.failure_reason());
            self.active_dec = None;
            self.active_resamp = None;
            let sr = self.stream_sr.max(1) as f64;
            let cur_pos = (f64::from_bits(self.base_pos_bits.load(Ordering::Relaxed))
                + self.played_frames.load(Ordering::Relaxed) as f64 / sr)
                .max(0.0);

            if self.awaiting_first_frames {
                self.awaiting_first_frames = false;
                let is_offline_fail = dec_fail
                    .as_deref()
                    .is_some_and(crate::ui::style::is_offline_error);
                if finished_src.source_kind != "local" && self.load_tier < 2 && !is_offline_fail {
                    // Escalate 0-frame / HTTP 403 / SABR stream failures automatically:
                    // Tier 0 (primary URL) -> Tier 1 (tv/android_vr/web_safari) -> Tier 2 (zero-disk yt-dlp|ffmpeg RAM pipe).
                    self.load_gen = self.load_gen.wrapping_add(1);
                    let my_gen = self.load_gen;
                    let next_tier = self.load_tier + 1;
                    self.load_tier = next_tier;
                    let _ = self.ev_tx.send(EngineEvent::StateChanged(PlaybackState::Buffering));
                    self.pending_load =
                        Some(self.spawn_stream_load(my_gen, finished_src, cur_pos, true, next_tier));
                } else if finished_src.source_kind != "local" {
                    self.suspended_stream = Some((finished_src, cur_pos));
                    self.paused.store(true, Ordering::Relaxed);
                    self.base_pos_bits.store(cur_pos.to_bits(), Ordering::Relaxed);
                    self.played_frames.store(0, Ordering::Relaxed);
                    let _ = self.ev_tx.send(EngineEvent::Error(
                        dec_fail.unwrap_or_else(|| "Stream ended before audio started".into()),
                    ));
                    let _ = self.ev_tx.send(EngineEvent::StateChanged(PlaybackState::Paused));
                } else {
                    let _ = self.ev_tx.send(EngineEvent::Error("Stream ended before audio started".into()));
                    let _ = self.ev_tx.send(EngineEvent::StateChanged(PlaybackState::Stopped));
                }
            } else if finished_src.source_kind != "local"
                && (dec_fail.is_some()
                    || (finished_src.duration > 15.0 && cur_pos < finished_src.duration - 10.0))
            {
                if self.unpaused_at.take().is_some_and(|t| t.elapsed() < Duration::from_secs(2)) {
                    // CDN closed an idle socket during a manual pause — reconnect transparently in one click
                    self.load_gen = self.load_gen.wrapping_add(1);
                    let my_gen = self.load_gen;
                    self.load_tier = 0;
                    self.base_pos_bits.store(cur_pos.to_bits(), Ordering::Relaxed);
                    self.played_frames.store(0, Ordering::Relaxed);
                    let _ = self.ev_tx.send(EngineEvent::StateChanged(PlaybackState::Buffering));
                    self.pending_load =
                        Some(self.spawn_stream_load(my_gen, finished_src, cur_pos, true, 0));
                } else {
                    // Mid-stream network disconnect: pause at exact position instead of advancing/erroring,
                    // so reconnecting and pressing Play resumes seamlessly from where playback stopped.
                    self.suspended_stream = Some((finished_src, cur_pos));
                    self.paused.store(true, Ordering::Relaxed);
                    self.base_pos_bits.store(cur_pos.to_bits(), Ordering::Relaxed);
                    self.played_frames.store(0, Ordering::Relaxed);
                    let _ = self.ev_tx.send(EngineEvent::StateChanged(PlaybackState::Paused));
                    let _ = self.ev_tx.send(EngineEvent::Error(
                        dec_fail.unwrap_or_else(|| "stream connection lost".into()),
                    ));
                }
            } else if let Some(reason) = dec_fail.filter(|_| finished_src.source_kind == "local") {
                // Local file on disconnected USB/network drive: pause cleanly instead of skipping the queue
                self.paused.store(true, Ordering::Relaxed);
                self.base_pos_bits.store(cur_pos.to_bits(), Ordering::Relaxed);
                self.played_frames.store(0, Ordering::Relaxed);
                let _ = self.ev_tx.send(EngineEvent::StateChanged(PlaybackState::Paused));
                let _ = self.ev_tx.send(EngineEvent::Error(reason));
            } else {
                let _ = self.ev_tx.send(EngineEvent::TrackEnded(finished_src));
            }
        }
    }
}
