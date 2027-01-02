//! High-level Player controller: queue, shuffle/repeat, ReplayGain leveling, sleep timer, session.
use crate::audio::dsp::DspParams;
use crate::audio::engine::{AudioEngine, EngineEvent, PlaybackState, ResolvedStream, TrackSource};
use crate::config::{SessionState, Settings};
use crate::library::db::{Library, Track};
use crate::library::streaming::{
    js_runtime_arg, resolve_stream_url_with_mode, stream_target, ytdlp_path,
};
use rand::seq::SliceRandom;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SleepMode {
    Off,
    Minutes(u32),
    EndOfTrack,
}

pub struct Player {
    pub lib: Library,
    pub engine: AudioEngine,
    pub queue: Vec<i64>,
    pub orig_queue: Vec<i64>,
    pub index: Option<usize>,
    pub current: Option<Track>,
    pub counted_play: bool,
    pub sleep_mode: SleepMode,
    sleep_deadline: Option<Instant>,
    sleep_orig_vol: Option<f32>,
    sleep_restore_at: Option<(Instant, f32)>,
    cookies: Arc<Mutex<String>>,
}

impl Player {
    pub fn new(lib: Library, settings: &Settings) -> Self {
        let cookies = Arc::new(Mutex::new(settings.ytdlp_cookies.clone()));
        let cookies_c = Arc::clone(&cookies);
        let resolver = Arc::new(move |src: &TrackSource, tier: u8, cancel: &AtomicBool| {
            let ck = cookies_c.lock().map(|g| g.clone()).unwrap_or_default();
            if tier >= 2 {
                let ytdlp_bin = ytdlp_path().ok_or_else(|| {
                    "yt-dlp not found. Install it or click 'Download yt-dlp' in Settings → Streaming."
                        .to_string()
                })?;
                let target = stream_target(&src.source_kind, src.url.as_deref(), &src.artist, &src.title);
                return Ok(ResolvedStream::YtDlpPipe {
                    ytdlp_bin,
                    target,
                    cookies: "none".into(),
                    js_runtime: js_runtime_arg(),
                });
            }
            let (url, headers) = resolve_stream_url_with_mode(
                &src.source_kind,
                src.url.as_deref(),
                &src.artist,
                &src.title,
                &ck,
                tier == 1,
                cancel,
            )?;
            Ok(ResolvedStream::DirectUrl(url, headers))
        });

        let dsp = dsp_from_settings(settings);
        let engine = AudioEngine::new(
            dsp,
            settings.volume,
            settings.muted,
            settings.crossfade,
            settings.gapless,
            settings.exclusive_mode,
            settings.output_device.clone(),
            settings.fade_pause_ms,
            resolver,
        );

        Self {
            lib,
            engine,
            queue: Vec::new(),
            orig_queue: Vec::new(),
            index: None,
            current: None,
            counted_play: false,
            sleep_mode: SleepMode::Off,
            sleep_deadline: None,
            sleep_orig_vol: None,
            sleep_restore_at: None,
            cookies,
        }
    }

    pub fn sync_settings(&self, s: &Settings) {
        self.engine.update_dsp(dsp_from_settings(s));
        self.engine.set_volume(s.volume);
        self.engine.set_muted(s.muted);
        self.engine.set_crossfade(s.crossfade);
        self.engine.set_gapless(s.gapless);
        if let Ok(mut ck) = self.cookies.lock() {
            *ck = s.ytdlp_cookies.clone();
        }
    }

    pub fn gain_for(&self, t: &Track, s: &Settings) -> f32 {
        let db = match s.leveling.as_str() {
            "rg_track" => t.rg_track.or(t.rg_album).unwrap_or(0.0) + s.leveling_preamp as f64,
            "rg_album" => t.rg_album.or(t.rg_track).unwrap_or(0.0) + s.leveling_preamp as f64,
            "smart" => {
                if let Some(lufs) = t.lufs {
                    (s.leveling_target as f64 - lufs).clamp(-12.0, 12.0) + s.leveling_preamp as f64
                } else {
                    t.rg_track.unwrap_or(0.0) + s.leveling_preamp as f64
                }
            }
            _ => return 1.0,
        };
        10.0_f64.powf(db / 20.0) as f32
    }

    fn make_source(&self, t: &Track, qindex: usize, s: &Settings) -> TrackSource {
        TrackSource {
            track_id: t.id,
            queue_index: qindex,
            path: t.path.clone(),
            source_kind: t.source.clone(),
            url: t.url.clone(),
            title: t.title.clone(),
            artist: t.artist.clone(),
            duration: t.duration,
            gain_linear: self.gain_for(t, s),
        }
    }

    fn peek_next_index(&self, s: &Settings) -> Option<usize> {
        let idx = self.index?;
        if self.queue.is_empty() {
            return None;
        }
        match s.repeat.as_str() {
            "one" => Some(idx),
            "all" => Some((idx + 1) % self.queue.len()),
            _ => {
                if idx + 1 < self.queue.len() {
                    Some(idx + 1)
                } else {
                    None
                }
            }
        }
    }

    pub fn sync_next_hint(&self, s: &Settings) {
        if self.sleep_mode == SleepMode::EndOfTrack {
            self.engine.set_next_track(None);
            return;
        }
        let next_src = self
            .peek_next_index(s)
            .and_then(|ni| self.queue.get(ni).copied().map(|id| (ni, id)))
            .and_then(|(ni, id)| self.lib.get_track(id).map(|t| self.make_source(&t, ni, s)));
        self.engine.set_next_track(next_src);
    }

    pub fn play_tracks(&mut self, ids: Vec<i64>, start: usize, s: &Settings) {
        if ids.is_empty() {
            return;
        }
        let start = start.min(ids.len() - 1);
        self.orig_queue = ids.clone();
        if s.shuffle && ids.len() > 1 {
            let chosen = ids[start];
            let mut rest: Vec<i64> = ids
                .into_iter()
                .enumerate()
                .filter(|&(i, _)| i != start)
                .map(|(_, id)| id)
                .collect();
            rest.shuffle(&mut rand::thread_rng());
            self.queue = std::iter::once(chosen).chain(rest).collect();
            self.play_index(0, 0.0, true, s);
        } else {
            self.queue = ids;
            self.play_index(start, 0.0, true, s);
        }
    }

    pub fn set_user_volume(&mut self, vol: f32) {
        self.sleep_restore_at = None;
        if self.sleep_orig_vol.is_some() {
            self.sleep_orig_vol = Some(vol);
        }
        self.engine.set_volume(vol);
    }

    fn flush_sleep_restore(&mut self) {
        if let Some((_, orig)) = self.sleep_restore_at.take() {
            self.engine.set_volume(orig);
        }
    }

    pub fn play_index(&mut self, idx: usize, start_sec: f64, autoplay: bool, s: &Settings) {
        if autoplay {
            self.flush_sleep_restore();
        }
        let Some(&tid) = self.queue.get(idx) else {
            return;
        };
        let Some(track) = self.lib.get_track(tid) else {
            return;
        };
        self.maybe_record_skip(s);
        self.index = Some(idx);
        self.current = Some(track.clone());
        self.counted_play = false;
        if autoplay {
            self.lib.touch_last_played(tid);
        }
        let src = self.make_source(&track, idx, s);
        self.engine.load(src, start_sec, autoplay);
        self.sync_next_hint(s);
    }

    /// Seamlessly reopens the current local track's file handle in-place after an atomic
    /// tag/artwork/lyrics write without flushing the live SPSC ring buffer or flickering audio.
    pub fn reopen_current_after_write(&mut self, tid: i64, s: &Settings) {
        let Some(track) = self.lib.get_track(tid) else {
            return;
        };
        self.current = Some(track.clone());
        self.engine.reopen_current(tid, track.path);
        self.sync_next_hint(s);
    }

    fn maybe_record_skip(&self, s: &Settings) {
        if let Some(ref cur) = self.current {
            if !self.counted_play && cur.duration > 10.0 {
                let pos = self.engine.position();
                if pos > 3.0 && pos < cur.duration * s.play_count_threshold as f64 {
                    self.lib.record_skip(cur.id);
                }
            }
        }
    }

    pub fn toggle(&mut self, s: &Settings) {
        if self.queue.is_empty() {
            return;
        }
        if self.current.is_none() {
            self.play_index(0, 0.0, true, s);
        } else if self.engine.state == PlaybackState::Stopped {
            let idx = self.index.unwrap_or(0).min(self.queue.len() - 1);
            self.play_index(idx, 0.0, true, s);
        } else {
            if self.engine.state != PlaybackState::Playing {
                self.flush_sleep_restore();
            }
            self.engine.toggle();
        }
    }

    pub fn next(&mut self, s: &Settings) {
        if self.queue.is_empty() {
            return;
        }
        let next_idx = match self.index {
            Some(idx) => (idx + 1) % self.queue.len(),
            None => 0,
        };
        self.play_index(next_idx, 0.0, true, s);
    }

    pub fn prev(&mut self, s: &Settings) {
        if self.queue.is_empty() {
            return;
        }
        if self.engine.state != PlaybackState::Stopped && self.engine.position() > 3.0 {
            self.engine.seek(0.0);
            return;
        }
        let prev_idx = match self.index {
            Some(idx) if idx > 0 => idx - 1,
            _ => self.queue.len() - 1,
        };
        self.play_index(prev_idx, 0.0, true, s);
    }

    pub fn seek(&mut self, sec: f64, s: &Settings) {
        let target = sec.max(0.0);
        if self.engine.state == PlaybackState::Stopped {
            if let Some(idx) = self.index {
                self.play_index(idx, target, true, s);
                return;
            }
        }
        self.engine.seek(target);
    }

    pub fn seek_rel(&self, delta: f64) {
        let dur = self.current.as_ref().map(|t| t.duration).unwrap_or(0.0);
        let target = (self.engine.position() + delta).clamp(0.0, dur.max(0.0));
        self.engine.seek(target);
    }

    pub fn toggle_shuffle(&mut self, s: &mut Settings) {
        s.shuffle = !s.shuffle;
        s.save();
        if self.queue.len() <= 1 {
            return;
        }
        let cur_id = self.current.as_ref().map(|t| t.id);
        if s.shuffle {
            let mut rest: Vec<i64> = self
                .queue
                .iter()
                .copied()
                .filter(|&id| Some(id) != cur_id)
                .collect();
            rest.shuffle(&mut rand::thread_rng());
            if let Some(cid) = cur_id {
                self.queue = std::iter::once(cid).chain(rest).collect();
                self.index = Some(0);
            } else {
                self.queue = rest;
            }
        } else if !self.orig_queue.is_empty() {
            self.queue = self.orig_queue.clone();
            if let Some(cid) = cur_id {
                self.index = self.queue.iter().position(|&id| id == cid);
            }
        }
        self.sync_next_hint(s);
    }

    pub fn cycle_repeat(&mut self, s: &mut Settings) {
        s.repeat = match s.repeat.as_str() {
            "off" => "all".into(),
            "all" => "one".into(),
            _ => "off".into(),
        };
        s.save();
        self.sync_next_hint(s);
    }

    pub fn add_to_queue(&mut self, ids: &[i64], s: &Settings) {
        self.queue.extend_from_slice(ids);
        self.orig_queue.extend_from_slice(ids);
        self.sync_next_hint(s);
    }

    pub fn play_next(&mut self, ids: &[i64], s: &Settings) {
        let pos = self.index.map(|i| i + 1).unwrap_or(0).min(self.queue.len());
        for (offset, &id) in ids.iter().enumerate() {
            self.queue.insert(pos + offset, id);
        }
        self.sync_next_hint(s);
    }

    pub fn remove_from_queue(&mut self, pos: usize, s: &Settings) {
        if pos >= self.queue.len() {
            return;
        }
        self.queue.remove(pos);
        if let Some(idx) = self.index {
            if pos < idx {
                self.index = Some(idx - 1);
            } else if pos == idx {
                self.index = None;
            }
        }
        self.sync_next_hint(s);
    }

    pub fn move_queue_item(&mut self, from: usize, to: usize, s: &Settings) {
        if from >= self.queue.len() || to >= self.queue.len() || from == to {
            return;
        }
        let item = self.queue.remove(from);
        self.queue.insert(to, item);
        if let Some(idx) = self.index {
            self.index = Some(if idx == from {
                to
            } else if from < idx && idx <= to {
                idx - 1
            } else if to <= idx && idx < from {
                idx + 1
            } else {
                idx
            });
        }
        if !s.shuffle {
            self.orig_queue = self.queue.clone();
        }
        self.sync_next_hint(s);
    }

    pub fn clear_upcoming(&mut self, s: &Settings) {
        if let Some(idx) = self.index {
            self.queue.truncate(idx + 1);
        } else {
            self.queue.clear();
        }
        self.sync_next_hint(s);
    }


    pub fn add_similar(&mut self, count: usize, s: &Settings) -> usize {
        let Some(ref cur) = self.current else {
            return 0;
        };
        if count == 0 {
            return 0;
        }
        let existing: std::collections::HashSet<i64> = self.queue.iter().copied().collect();
        let pool = self.lib.similar_tracks(cur, count.saturating_mul(4).max(60));
        let mut remaining: Vec<Track> = pool
            .into_iter()
            .filter(|t| !existing.contains(&t.id))
            .collect();

        // Lightweight artist anti-clumping: avoid scheduling the exact same artist back-to-back
        // when other high-scoring candidates are available.
        let mut picked: Vec<i64> = Vec::with_capacity(count);
        let mut last_artist = cur.artist.trim().to_lowercase();
        while picked.len() < count && !remaining.is_empty() {
            let idx = remaining
                .iter()
                .position(|t| t.artist.trim().to_lowercase() != last_artist)
                .unwrap_or(0);
            let chosen = remaining.remove(idx);
            last_artist = chosen.artist.trim().to_lowercase();
            picked.push(chosen.id);
        }

        let n = picked.len();
        if n > 0 {
            self.add_to_queue(&picked, s);
        }
        n
    }

    pub fn toggle_favorite(&mut self, tid: Option<i64>) -> Option<bool> {
        let id = tid.or_else(|| self.current.as_ref().map(|t| t.id))?;
        let t = self.lib.get_track(id)?;
        let next = !t.favorite;
        self.lib.set_favorite(id, next);
        if let Some(ref mut cur) = self.current {
            if cur.id == id {
                cur.favorite = next;
            }
        }
        Some(next)
    }

    pub fn set_sleep(&mut self, mode: SleepMode, s: &Settings) {
        self.sleep_mode = mode;
        self.flush_sleep_restore();
        if let Some(orig) = self.sleep_orig_vol.take() {
            self.engine.set_volume(orig);
        }
        match mode {
            SleepMode::Off => self.sleep_deadline = None,
            SleepMode::Minutes(m) => {
                self.sleep_deadline = Some(Instant::now() + Duration::from_secs(m as u64 * 60));
            }
            SleepMode::EndOfTrack => {
                self.sleep_deadline = None;
            }
        }
        self.sync_next_hint(s);
    }

    pub fn sleep_remaining_secs(&self) -> Option<u64> {
        self.sleep_deadline
            .map(|d| d.saturating_duration_since(Instant::now()).as_secs())
    }

    /// Returns true while the sleep timer is inside its 15-second perceptual fade-out window
    /// or waiting for the post-pause silent volume restore to settle.
    pub fn is_sleep_fading(&self) -> bool {
        if self.sleep_restore_at.is_some() {
            return true;
        }
        self.sleep_deadline
            .map(|d| d.saturating_duration_since(Instant::now()) <= Duration::from_secs(16))
            .unwrap_or(false)
    }

    /// Tick called every UI frame: polls engine events, updates play count threshold & sleep fade.
    pub fn tick(&mut self, s: &Settings) -> Vec<String> {
        let mut notices = Vec::new();
        let events = self.engine.poll_events();
        for ev in events {
            match ev {
                EngineEvent::TrackStarted(src) => {
                    if self.queue.get(src.queue_index) == Some(&src.track_id) {
                        self.index = Some(src.queue_index);
                    } else {
                        self.index = self.queue.iter().position(|&id| id == src.track_id);
                    }
                    self.current = self.lib.get_track(src.track_id);
                    self.counted_play = false;
                    self.sync_next_hint(s);
                }
                EngineEvent::TrackEnded(finished_src) => {
                    // Ignore stale TrackEnded events from an already-superseded track
                    if self.current.as_ref().map(|t| t.id) != Some(finished_src.track_id)
                        && self.index != Some(finished_src.queue_index)
                    {
                        continue;
                    }
                    self.counted_play = true;
                    if self.sleep_mode == SleepMode::EndOfTrack {
                        self.sleep_mode = SleepMode::Off;
                        if s.repeat != "one" {
                            if let Some(ni) = self.peek_next_index(s) {
                                self.index = Some(ni);
                                self.current = self
                                    .queue
                                    .get(ni)
                                    .copied()
                                    .and_then(|id| self.lib.get_track(id));
                            }
                        }
                        self.engine.stop();
                        self.sync_next_hint(s);
                        notices.push("Sleep timer paused playback".into());
                    } else if let Some(ni) = self.peek_next_index(s) {
                        self.play_index(ni, 0.0, true, s);
                    } else {
                        self.engine.stop();
                        self.sync_next_hint(s);
                    }
                }
                EngineEvent::AnalysisDone(tid, summary) => {
                    self.lib
                        .save_analysis(tid, summary.lufs, summary.peak_db, summary.dr);
                    if let Some(ref mut cur) = self.current {
                        if cur.id == tid {
                            if summary.lufs.is_some() {
                                cur.lufs = summary.lufs;
                            }
                            if summary.peak_db.is_some() {
                                cur.peak = summary.peak_db;
                            }
                            if summary.dr.is_some() {
                                cur.dr = summary.dr;
                            }
                        }
                    }
                }
                EngineEvent::FormatChanged(fmt) => {
                    crate::diagnostics::record(
                        "INFO",
                        "Audio",
                        format!(
                            "Format: {} {} Hz {}-bit {}ch",
                            fmt.codec, fmt.sample_rate, fmt.bit_depth, fmt.channels
                        ),
                    );
                    if fmt.duration > 0.5 {
                        if let Some(ref mut cur) = self.current {
                            if cur.duration <= 0.1 {
                                cur.duration = fmt.duration;
                            }
                        }
                    }
                }
                EngineEvent::Error(msg) => {
                    crate::diagnostics::record_error("Audio", &msg);
                    notices.push(format!("Playback error: {msg}"));
                }
                _ => {}
            }
        }

        // Play count threshold check
        if self.engine.state == PlaybackState::Playing && !self.counted_play {
            if let Some(ref mut cur) = self.current {
                let dur = cur.duration.max(1.0);
                if self.engine.position() >= dur * s.play_count_threshold as f64 {
                    self.counted_play = true;
                    cur.play_count += 1;
                    self.lib.record_play(cur.id);
                }
            }
        }

        // Restore volume silently AFTER the audio pause-fade & output ring have fully drained
        if let Some((restore_at, orig)) = self.sleep_restore_at {
            if Instant::now() >= restore_at && self.engine.state != PlaybackState::Playing {
                self.sleep_restore_at = None;
                self.engine.set_volume(orig);
            }
        }

        // Sleep timer countdown with smooth 15-second perceptual fade-out and spike-free pause
        if let Some(deadline) = self.sleep_deadline {
            let now = Instant::now();
            if now >= deadline {
                self.sleep_deadline = None;
                self.sleep_mode = SleepMode::Off;
                // Clamp gain strictly to 0.0 before pausing and defer volume restore until
                // after fade_pause_ms + output ring drain so audio never spikes before stopping.
                self.engine.set_volume(0.0);
                self.engine.pause();
                let orig = self.sleep_orig_vol.take().unwrap_or(s.volume);
                let settle_ms = (s.fade_pause_ms as u64).saturating_add(240);
                self.sleep_restore_at = Some((now + Duration::from_millis(settle_ms), orig));
                notices.push("Sleep timer paused playback".into());
            } else {
                let rem = deadline.duration_since(now).as_secs_f32();
                if rem < 15.0 {
                    let orig = *self.sleep_orig_vol.get_or_insert(s.volume);
                    let t = (rem / 15.0).clamp(0.0, 1.0);
                    // BeatsAudioSource applies perceptual v^2 gain, so linear t yields a smooth t^2 fade.
                    self.engine.set_volume(orig * t);
                }
            }
        }

        notices
    }

    pub fn save_session(&self, s: &mut Settings) {
        if let Some(idx) = self.index {
            s.session = Some(SessionState {
                queue: self.queue.clone(),
                index: idx,
                position: self.engine.position(),
            });
            s.save();
        }
    }

    pub fn restore_session(&mut self, s: &Settings) {
        if !s.resume_session {
            return;
        }
        if let Some(ref sess) = s.session {
            if !sess.queue.is_empty() && sess.index < sess.queue.len() {
                let tid = sess.queue[sess.index];
                if self.lib.get_track(tid).is_some() {
                    self.queue = sess.queue.clone();
                    self.orig_queue = sess.queue.clone();
                    self.play_index(sess.index, sess.position, false, s);
                    return;
                }
            }
        }
        // Fallback after abrupt Windows shutdown/sleep: restore most recently played track from SQLite
        let recent = self.lib.smart_tracks("recent_played");
        if !recent.is_empty() {
            let ids: Vec<i64> = recent.iter().map(|t| t.id).collect();
            self.queue = ids.clone();
            self.orig_queue = ids;
            self.play_index(0, 0.0, false, s);
        }
    }
}

pub fn dsp_from_settings(s: &Settings) -> DspParams {
    DspParams {
        eq_enabled: s.eq_enabled,
        eq_gains: s.eq_gains,
        eq_preamp: s.eq_preamp,
        bass_boost: s.bass_boost,
        swap_channels: s.swap_channels,
        mono: s.mono,
        stereo_width: s.stereo_width,
        balance: s.balance,
        limiter: s.limiter,
    }
}
