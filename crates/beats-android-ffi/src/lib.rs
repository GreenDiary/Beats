//! UniFFI Android FFI entrypoint (`BeatsCoreHandle`) exposing all 25 Beats Android v1 features.
pub mod engine;
pub mod oboe_backend;
pub mod types;

use crate::engine::{AndroidAudioEngine, AndroidEngineEvent, AndroidTrackSource};
use crate::types::{
    BeatsEventListener, BeatsFfiError, FfiAlbumSummary, FfiArtistSummary, FfiAudioSettings,
    FfiEqState, FfiFolderSummary, FfiGenreSummary, FfiLibraryStats, FfiLoudnessMode, FfiLyrics,
    FfiPlaybackSnapshot, FfiPlaylist, FfiRepeatMode, FfiSearchResults, FfiSleepMode, FfiSmartList,
    FfiSongSort, FfiTrack,
};
use beats_core::audio::dsp::{DspParams, EQ_PRESETS};
use beats_core::config::{set_data_dir, SessionState, Settings};
use beats_core::library::db::{Library, Track};
use beats_core::library::lyrics::{load_lyrics_detailed, load_lyrics_with_status, save_lyrics, Lyrics};
use beats_core::library::scanner::{ScanEvent, Scanner};
use beats_core::library::tags::{find_folder_art, get_embedded_art};
use rand::seq::SliceRandom;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Weak};
use std::thread;
use std::time::{Duration, SystemTime};

uniffi::setup_scaffolding!();

struct CoreState {
    lib: Library,
    settings: Settings,
    queue: Vec<i64>,
    orig_queue: Vec<i64>,
    index: Option<usize>,
    current: Option<Track>,
    sleep_mode: FfiSleepMode,
    sleep_deadline: Option<SystemTime>,
}

fn dsp_from_settings(s: &Settings) -> DspParams {
    DspParams {
        eq_enabled: s.eq_enabled,
        eq_gains: s.eq_gains,
        eq_preamp: s.eq_preamp,
        bass_boost: s.bass_boost,
        swap_channels: false,
        mono: false,
        stereo_width: 1.0,
        balance: 0.0,
        limiter: true,
    }
}

fn repeat_from_str(s: &str) -> FfiRepeatMode {
    match s {
        "all" => FfiRepeatMode::All,
        "one" => FfiRepeatMode::One,
        _ => FfiRepeatMode::Off,
    }
}

fn repeat_to_str(m: FfiRepeatMode) -> &'static str {
    match m {
        FfiRepeatMode::Off => "off",
        FfiRepeatMode::All => "all",
        FfiRepeatMode::One => "one",
    }
}

fn loudness_from_str(s: &str) -> FfiLoudnessMode {
    match s {
        "rg_track" => FfiLoudnessMode::ReplayGainTrack,
        "rg_album" => FfiLoudnessMode::ReplayGainAlbum,
        "smart" => FfiLoudnessMode::SmartLufs,
        _ => FfiLoudnessMode::Off,
    }
}

fn loudness_to_str(m: FfiLoudnessMode) -> &'static str {
    match m {
        FfiLoudnessMode::Off => "off",
        FfiLoudnessMode::ReplayGainTrack => "rg_track",
        FfiLoudnessMode::ReplayGainAlbum => "rg_album",
        FfiLoudnessMode::SmartLufs => "smart",
    }
}

fn compute_leveling_gain(t: &Track, s: &Settings) -> f32 {
    let db = match s.leveling.as_str() {
        "rg_track" => t.rg_track.map(|g| g as f32 + s.leveling_preamp),
        "rg_album" => t
            .rg_album
            .or(t.rg_track)
            .map(|g| g as f32 + s.leveling_preamp),
        "smart" => t
            .lufs
            .map(|l| s.leveling_target - l as f32)
            .or_else(|| t.rg_track.map(|g| g as f32)),
        _ => None,
    };
    match db {
        Some(d) => 10.0_f32.powf(d.clamp(-18.0, 12.0) / 20.0),
        None => 1.0,
    }
}

#[derive(uniffi::Object)]
pub struct BeatsCoreHandle {
    state: Mutex<CoreState>,
    engine: AndroidAudioEngine,
    listener: Arc<dyn BeatsEventListener>,
    scanner_running: Arc<Mutex<bool>>,
}

impl BeatsCoreHandle {
    fn snapshot_locked(&self, st: &CoreState) -> FfiPlaybackSnapshot {
        let sleep_remaining_sec = st.sleep_deadline.map(|dl| {
            dl.duration_since(SystemTime::now())
                .map(|d| d.as_secs() as u32)
                .unwrap_or(0)
        });
        FfiPlaybackSnapshot {
            is_playing: !self.engine.is_paused() && st.current.is_some(),
            position_sec: self.engine.position_sec(),
            duration_sec: st.current.as_ref().map(|t| t.duration).unwrap_or(0.0),
            shuffle: st.settings.shuffle,
            repeat: repeat_from_str(&st.settings.repeat),
            sleep_mode: st.sleep_mode,
            sleep_remaining_sec,
            current_track: st.current.as_ref().map(FfiTrack::from),
            queue_index: st.index.map(|i| i as u32),
            queue_len: st.queue.len() as u32,
        }
    }

    fn emit_playback(&self) {
        if let Ok(st) = self.state.lock() {
            let snap = self.snapshot_locked(&st);
            drop(st);
            self.listener.on_playback_changed(snap);
        }
    }

    fn emit_queue(&self) {
        if let Ok(st) = self.state.lock() {
            let tracks: Vec<FfiTrack> = st
                .lib
                .get_tracks_by_ids(&st.queue)
                .iter()
                .map(FfiTrack::from)
                .collect();
            let idx = st.index.map(|i| i as u32);
            drop(st);
            self.listener.on_queue_changed(tracks, idx);
        }
    }

    fn preload_next_locked(&self, st: &CoreState) {
        // Never gaplessly preload the next track when Repeat One or Sleep EndOfTrack is active;
        // let TrackEnded fire so Repeat One cleanly rewinds and EndOfTrack cleanly pauses.
        if st.settings.repeat == "one" || matches!(st.sleep_mode, FfiSleepMode::EndOfTrack) {
            self.engine.preload_next(None);
            return;
        }
        let next_idx = match st.index {
            Some(i) if i + 1 < st.queue.len() => Some(i + 1),
            Some(_) if st.settings.repeat == "all" && !st.queue.is_empty() => Some(0),
            _ => None,
        };
        let next_src = next_idx
            .and_then(|i| st.queue.get(i).copied())
            .and_then(|id| st.lib.get_track(id))
            .map(|t| AndroidTrackSource {
                track_id: t.id,
                path: t.path.clone(),
                duration: t.duration,
                gain_linear: compute_leveling_gain(&t, &st.settings),
            });
        self.engine.preload_next(next_src);
    }

    fn load_index_locked(&self, st: &mut CoreState, idx: usize, start_sec: f64, auto_play: bool) {
        if idx >= st.queue.len() {
            return;
        }
        let tid = st.queue[idx];
        if let Some(t) = st.lib.get_track(tid) {
            let src = AndroidTrackSource {
                track_id: t.id,
                path: t.path.clone(),
                duration: t.duration,
                gain_linear: compute_leveling_gain(&t, &st.settings),
            };
            st.index = Some(idx);
            st.current = Some(t);
            st.lib.touch_last_played(tid);
            self.engine.load(src, start_sec, auto_play);
            self.preload_next_locked(st);
        }
    }

    fn handle_engine_event(&self, ev: AndroidEngineEvent) {
        match ev {
            AndroidEngineEvent::Error(msg) => {
                self.listener.on_audio_error(msg);
                self.emit_playback();
            }
            AndroidEngineEvent::GaplessAdvanced(next_id) => {
                if let Ok(mut st) = self.state.lock() {
                    if let Some(prev) = st.current.as_ref() {
                        st.lib.record_play(prev.id);
                    }
                    let expected_pos = st.index.and_then(|i| {
                        if i + 1 < st.queue.len() && st.queue[i + 1] == next_id {
                            Some(i + 1)
                        } else if st.settings.repeat == "all"
                            && !st.queue.is_empty()
                            && st.queue[0] == next_id
                        {
                            Some(0)
                        } else {
                            None
                        }
                    });
                    if let Some(pos) = expected_pos.or_else(|| st.queue.iter().position(|&id| id == next_id)) {
                        st.index = Some(pos);
                        st.current = st.lib.get_track(next_id);
                        st.lib.touch_last_played(next_id);
                        self.preload_next_locked(&st);
                    }
                }
                self.emit_playback();
                self.emit_queue();
            }
            AndroidEngineEvent::TrackEnded(ended_id) => {
                let mut should_emit = false;
                if let Ok(mut st) = self.state.lock() {
                    st.lib.record_play(ended_id);
                    if st.sleep_mode == FfiSleepMode::EndOfTrack {
                        st.sleep_mode = FfiSleepMode::Off;
                        st.sleep_deadline = None;
                        if let Some(idx) = st.index {
                            self.load_index_locked(&mut st, idx, 0.0, false);
                        } else {
                            self.engine.set_paused(true);
                        }
                        self.listener
                            .on_toast("Sleep timer paused playback".to_string());
                        should_emit = true;
                    } else if st.settings.repeat == "one" {
                        if let Some(idx) = st.index {
                            self.load_index_locked(&mut st, idx, 0.0, true);
                            should_emit = true;
                        }
                    } else if let Some(idx) = st.index {
                        if idx + 1 < st.queue.len() {
                            self.load_index_locked(&mut st, idx + 1, 0.0, true);
                            should_emit = true;
                        } else if st.settings.repeat == "all" && !st.queue.is_empty() {
                            self.load_index_locked(&mut st, 0, 0.0, true);
                            should_emit = true;
                        } else {
                            // Keep current track cleanly loaded & paused at 0:00 so Play/Seek/Prev never freeze
                            self.load_index_locked(&mut st, idx, 0.0, false);
                            should_emit = true;
                        }
                    }
                }
                if should_emit {
                    self.emit_playback();
                    self.emit_queue();
                }
            }
        }
    }
}

#[uniffi::export]
impl BeatsCoreHandle {
    #[uniffi::constructor]
    pub fn new(
        app_data_dir: String,
        listener: Box<dyn BeatsEventListener>,
    ) -> Result<Arc<Self>, BeatsFfiError> {
        set_data_dir(PathBuf::from(&app_data_dir));
        let settings = Settings::load();
        let lib = Library::open_default()?;
        let dsp = dsp_from_settings(&settings);
        let gapless = settings.gapless;
        let crossfade = settings.crossfade;
        let listener_arc: Arc<dyn BeatsEventListener> = Arc::from(listener);

        let weak_slot: Arc<Mutex<Weak<BeatsCoreHandle>>> = Arc::new(Mutex::new(Weak::new()));
        let weak_for_cb = Arc::clone(&weak_slot);
        let listener_for_err = Arc::clone(&listener_arc);

        let engine = AndroidAudioEngine::new(
            dsp,
            gapless,
            crossfade,
            Arc::new(move |ev| {
                if let Ok(guard) = weak_for_cb.lock() {
                    if let Some(handle) = guard.upgrade() {
                        handle.handle_engine_event(ev);
                        return;
                    }
                }
                if let AndroidEngineEvent::Error(msg) = ev {
                    listener_for_err.on_audio_error(msg);
                }
            }),
        );
        // Android uses OS hardware media volume; keep the Rust engine at true unity gain (1.0).
        engine.set_volume(1.0);

        let handle = Arc::new(Self {
            state: Mutex::new(CoreState {
                lib,
                settings,
                queue: Vec::new(),
                orig_queue: Vec::new(),
                index: None,
                current: None,
                sleep_mode: FfiSleepMode::Off,
                sleep_deadline: None,
            }),
            engine,
            listener: listener_arc,
            scanner_running: Arc::new(Mutex::new(false)),
        });

        if let Ok(mut guard) = weak_slot.lock() {
            *guard = Arc::downgrade(&handle);
        }

        // Background sleep-timer watchdog (1 Hz, exits when handle is dropped)
        let weak_sleep = Arc::downgrade(&handle);
        thread::spawn(move || loop {
            thread::sleep(Duration::from_secs(1));
            let Some(h) = weak_sleep.upgrade() else {
                break;
            };
            let mut expired = false;
            if let Ok(mut st) = h.state.lock() {
                if let Some(dl) = st.sleep_deadline {
                    if SystemTime::now() >= dl {
                        st.sleep_deadline = None;
                        st.sleep_mode = FfiSleepMode::Off;
                        h.engine.set_paused(true);
                        expired = true;
                    }
                }
            }
            if expired {
                h.listener
                    .on_toast("Sleep timer paused playback".to_string());
                h.emit_playback();
            }
        });

        Ok(handle)
    }

    // --- Transport, Session & Android Focus ---
    pub fn play(&self) {
        let mut reloaded = false;
        if let Ok(mut st) = self.state.lock() {
            if let Some(idx) = st.index {
                let dur = st.current.as_ref().map(|t| t.duration).unwrap_or(0.0);
                let pos = self.engine.position_sec();
                let at_eof = dur > 1.5 && pos >= dur - 1.0;
                if !self.engine.has_active_decoder() || at_eof {
                    let start = if at_eof { 0.0 } else { pos.max(0.0) };
                    self.load_index_locked(&mut st, idx, start, true);
                    reloaded = true;
                }
            }
        }
        if !reloaded {
            self.engine.set_paused(false);
        }
        self.emit_playback();
    }

    pub fn pause(&self) {
        self.engine.set_paused(true);
        self.emit_playback();
    }

    pub fn toggle_play_pause(&self) {
        if self.engine.is_paused() || !self.engine.has_active_decoder() {
            self.play();
        } else {
            self.pause();
        }
    }

    pub fn next_track(&self) {
        if let Ok(mut st) = self.state.lock() {
            if let Some(idx) = st.index {
                let next = if idx + 1 < st.queue.len() {
                    Some(idx + 1)
                } else if st.settings.repeat == "all" && !st.queue.is_empty() {
                    Some(0)
                } else {
                    None
                };
                if let Some(ni) = next {
                    self.load_index_locked(&mut st, ni, 0.0, true);
                }
            }
        }
        self.emit_playback();
        self.emit_queue();
    }

    pub fn prev_track(&self) {
        if self.engine.position_sec() > 3.0 {
            if !self.engine.has_active_decoder() {
                if let Ok(mut st) = self.state.lock() {
                    if let Some(idx) = st.index {
                        self.load_index_locked(&mut st, idx, 0.0, true);
                    }
                }
            } else {
                self.engine.seek(0.0);
            }
            self.emit_playback();
            return;
        }
        if let Ok(mut st) = self.state.lock() {
            if let Some(idx) = st.index {
                let prev = if idx > 0 {
                    idx - 1
                } else if st.settings.repeat == "all" && !st.queue.is_empty() {
                    st.queue.len() - 1
                } else {
                    0
                };
                self.load_index_locked(&mut st, prev, 0.0, true);
            }
        }
        self.emit_playback();
        self.emit_queue();
    }

    pub fn seek_sec(&self, position_sec: f64) {
        let target = position_sec.max(0.0);
        if !self.engine.has_active_decoder() {
            if let Ok(mut st) = self.state.lock() {
                if let Some(idx) = st.index {
                    let keep_playing = !self.engine.is_paused();
                    self.load_index_locked(&mut st, idx, target, keep_playing);
                }
            }
        } else {
            self.engine.seek(target);
        }
        self.emit_playback();
    }

    pub fn get_position_sec(&self) -> f64 {
        self.engine.position_sec()
    }

    pub fn get_snapshot(&self) -> FfiPlaybackSnapshot {
        match self.state.lock() {
            Ok(st) => self.snapshot_locked(&st),
            Err(_) => FfiPlaybackSnapshot {
                is_playing: false,
                position_sec: 0.0,
                duration_sec: 0.0,
                shuffle: false,
                repeat: FfiRepeatMode::Off,
                sleep_mode: FfiSleepMode::Off,
                sleep_remaining_sec: None,
                current_track: None,
                queue_index: None,
                queue_len: 0,
            },
        }
    }

    pub fn set_shuffle(&self, enabled: bool) {
        if let Ok(mut st) = self.state.lock() {
            st.settings.shuffle = enabled;
            st.settings.save();
            if enabled && st.queue.len() > 1 {
                let cur_id = st.index.and_then(|i| st.queue.get(i).copied());
                let mut rest: Vec<i64> = st
                    .queue
                    .iter()
                    .copied()
                    .filter(|&id| Some(id) != cur_id)
                    .collect();
                rest.shuffle(&mut rand::thread_rng());
                if let Some(cid) = cur_id {
                    let mut new_q = Vec::with_capacity(rest.len() + 1);
                    new_q.push(cid);
                    new_q.extend(rest);
                    st.queue = new_q;
                    st.index = Some(0);
                } else {
                    st.queue = rest;
                }
            } else if !enabled && !st.orig_queue.is_empty() {
                let cur_id = st.index.and_then(|i| st.queue.get(i).copied());
                st.queue = st.orig_queue.clone();
                st.index = cur_id.and_then(|cid| st.queue.iter().position(|&id| id == cid));
            }
            self.preload_next_locked(&st);
        }
        self.emit_playback();
        self.emit_queue();
    }

    pub fn set_repeat(&self, mode: FfiRepeatMode) {
        if let Ok(mut st) = self.state.lock() {
            st.settings.repeat = repeat_to_str(mode).to_string();
            st.settings.save();
            self.preload_next_locked(&st);
        }
        self.emit_playback();
    }

    pub fn set_sleep_timer(&self, mode: FfiSleepMode) {
        if let Ok(mut st) = self.state.lock() {
            st.sleep_mode = mode;
            st.sleep_deadline = match mode {
                FfiSleepMode::Minutes { mins } if mins > 0 => {
                    Some(SystemTime::now() + Duration::from_secs(mins as u64 * 60))
                }
                _ => None,
            };
            self.preload_next_locked(&st);
        }
        self.emit_playback();
    }

    pub fn set_audio_ducking(&self, ducked: bool) {
        self.engine.set_ducking(ducked);
    }

    pub fn reopen_output(&self) {
        self.engine.reopen_output();
    }

    pub fn save_session(&self) {
        if let Ok(mut st) = self.state.lock() {
            if let Some(idx) = st.index {
                let dur = st.current.as_ref().map(|t| t.duration).unwrap_or(0.0);
                let raw_pos = self.engine.position_sec();
                let safe_pos = if dur > 1.5 && raw_pos >= dur - 1.5 {
                    0.0
                } else {
                    raw_pos.max(0.0)
                };
                st.settings.session = Some(SessionState {
                    queue: st.queue.clone(),
                    index: idx,
                    position: safe_pos,
                });
                st.settings.save();
            }
        }
    }

    pub fn restore_session(&self) -> bool {
        let restored = if let Ok(mut st) = self.state.lock() {
            if !st.settings.resume_session {
                return false;
            }
            if let Some(sess) = st.settings.session.clone() {
                if !sess.queue.is_empty() {
                    let target_id = sess.queue.get(sess.index).copied();
                    let valid_queue: Vec<i64> = sess
                        .queue
                        .iter()
                        .copied()
                        .filter(|&id| st.lib.get_track(id).is_some())
                        .collect();
                    if valid_queue.is_empty() {
                        st.settings.session = None;
                        st.settings.save();
                        false
                    } else {
                        let new_idx = target_id
                            .and_then(|tid| valid_queue.iter().position(|&id| id == tid))
                            .unwrap_or(0);
                        st.queue = valid_queue.clone();
                        st.orig_queue = valid_queue;
                        let safe_pos = st
                            .lib
                            .get_track(st.queue[new_idx])
                            .map(|t| {
                                if t.duration > 1.5 && sess.position >= t.duration - 1.5 {
                                    0.0
                                } else {
                                    sess.position.max(0.0)
                                }
                            })
                            .unwrap_or(0.0);
                        self.load_index_locked(&mut st, new_idx, safe_pos, false);
                        true
                    }
                } else {
                    false
                }
            } else {
                false
            }
        } else {
            false
        };
        if restored {
            self.emit_playback();
            self.emit_queue();
        }
        restored
    }

    // --- Queue Operations ---
    pub fn play_track_list(&self, track_ids: Vec<i64>, start_index: u32, shuffle: bool) {
        if track_ids.is_empty() {
            return;
        }
        if let Ok(mut st) = self.state.lock() {
            st.orig_queue = track_ids.clone();
            let mut q = track_ids;
            let mut idx = (start_index as usize).min(q.len() - 1);
            if shuffle && q.len() > 1 {
                let first = q.remove(idx);
                q.shuffle(&mut rand::thread_rng());
                q.insert(0, first);
                idx = 0;
                st.settings.shuffle = true;
                st.settings.save();
            }
            st.queue = q;
            self.load_index_locked(&mut st, idx, 0.0, true);
        }
        self.emit_playback();
        self.emit_queue();
    }

    pub fn get_queue(&self) -> Vec<FfiTrack> {
        match self.state.lock() {
            Ok(st) => st
                .lib
                .get_tracks_by_ids(&st.queue)
                .iter()
                .map(FfiTrack::from)
                .collect(),
            Err(_) => Vec::new(),
        }
    }

    pub fn play_next(&self, track_id: i64) {
        if let Ok(mut st) = self.state.lock() {
            let insert_at = st.index.map(|i| (i + 1).min(st.queue.len())).unwrap_or(0);
            st.queue.insert(insert_at, track_id);
            st.orig_queue.push(track_id);
            self.preload_next_locked(&st);
        }
        self.listener.on_toast("Queued to play next".to_string());
        self.emit_queue();
    }

    pub fn enqueue_track(&self, track_id: i64) {
        if let Ok(mut st) = self.state.lock() {
            st.queue.push(track_id);
            st.orig_queue.push(track_id);
            self.preload_next_locked(&st);
        }
        self.listener.on_toast("Added to queue".to_string());
        self.emit_queue();
    }

    pub fn reorder_queue(&self, from_index: u32, to_index: u32) {
        if let Ok(mut st) = self.state.lock() {
            let from = from_index as usize;
            let to = to_index as usize;
            if from < st.queue.len() && to < st.queue.len() && from != to {
                let cur_id = st.index.and_then(|i| st.queue.get(i).copied());
                let item = st.queue.remove(from);
                st.queue.insert(to, item);
                if let Some(cid) = cur_id {
                    st.index = st.queue.iter().position(|&id| id == cid);
                }
                self.preload_next_locked(&st);
            }
        }
        self.emit_queue();
    }

    pub fn remove_from_queue(&self, index: u32) {
        if let Ok(mut st) = self.state.lock() {
            let i = index as usize;
            if i < st.queue.len() {
                let is_cur = st.index == Some(i);
                st.queue.remove(i);
                if let Some(cur) = st.index {
                    if is_cur {
                        if st.queue.is_empty() {
                            st.index = None;
                            st.current = None;
                            self.engine.stop();
                        } else {
                            let next = cur.min(st.queue.len() - 1);
                            self.load_index_locked(&mut st, next, 0.0, !self.engine.is_paused());
                        }
                    } else if i < cur {
                        st.index = Some(cur - 1);
                    }
                }
                self.preload_next_locked(&st);
            }
        }
        self.emit_playback();
        self.emit_queue();
    }

    pub fn add_similar_to_queue(&self) -> u32 {
        let added = if let Ok(mut st) = self.state.lock() {
            if let Some(seed) = st.current.clone() {
                let sim = st.lib.similar_tracks(&seed, 8);
                let mut count = 0u32;
                for t in sim {
                    if !st.queue.contains(&t.id) {
                        st.queue.push(t.id);
                        count += 1;
                    }
                }
                self.preload_next_locked(&st);
                count
            } else {
                0
            }
        } else {
            0
        };
        if added > 0 {
            self.listener
                .on_toast(format!("Added {added} similar tracks"));
            self.emit_queue();
        }
        added
    }

    pub fn shuffle_queue(&self) {
        self.set_shuffle(true);
    }

    pub fn clear_upcoming_queue(&self) {
        if let Ok(mut st) = self.state.lock() {
            if let Some(cur) = st.index {
                st.queue.truncate(cur + 1);
                self.preload_next_locked(&st);
            }
        }
        self.emit_queue();
    }

    // --- 10-Band EQ, Preamp, Bass Boost & Audio Settings ---
    pub fn get_eq_state(&self) -> FfiEqState {
        match self.state.lock() {
            Ok(st) => FfiEqState {
                enabled: st.settings.eq_enabled,
                preset_name: st.settings.eq_preset.clone(),
                gains_db: st.settings.eq_gains.to_vec(),
                preamp_db: st.settings.eq_preamp,
                bass_boost_pct: st.settings.bass_boost * 100.0,
            },
            Err(_) => FfiEqState {
                enabled: false,
                preset_name: "Flat".to_string(),
                gains_db: vec![0.0; 10],
                preamp_db: 0.0,
                bass_boost_pct: 0.0,
            },
        }
    }

    pub fn list_eq_presets(&self) -> Vec<String> {
        EQ_PRESETS.iter().map(|(n, _)| (*n).to_string()).collect()
    }

    pub fn set_eq_enabled(&self, enabled: bool) {
        if let Ok(mut st) = self.state.lock() {
            st.settings.eq_enabled = enabled;
            st.settings.save();
            self.engine.update_dsp(dsp_from_settings(&st.settings));
        }
    }

    pub fn set_eq_band(&self, band_index: u32, gain_db: f32) {
        if let Ok(mut st) = self.state.lock() {
            if (band_index as usize) < 10 {
                st.settings.eq_gains[band_index as usize] = gain_db.clamp(-12.0, 12.0);
                st.settings.eq_preset = "Custom".to_string();
                st.settings.eq_enabled = true;
                st.settings.save();
                self.engine.update_dsp(dsp_from_settings(&st.settings));
            }
        }
    }

    pub fn apply_eq_preset(&self, preset_name: String) {
        if let Some((_, gains)) = EQ_PRESETS.iter().find(|(n, _)| *n == preset_name) {
            if let Ok(mut st) = self.state.lock() {
                st.settings.eq_gains = *gains;
                st.settings.eq_preset = preset_name;
                st.settings.eq_enabled = true;
                st.settings.save();
                self.engine.update_dsp(dsp_from_settings(&st.settings));
            }
        }
    }

    pub fn reset_eq_flat(&self) {
        if let Ok(mut st) = self.state.lock() {
            st.settings.eq_gains = [0.0; 10];
            st.settings.eq_preamp = 0.0;
            st.settings.bass_boost = 0.0;
            st.settings.eq_preset = "Flat".to_string();
            st.settings.save();
            self.engine.update_dsp(dsp_from_settings(&st.settings));
        }
    }

    pub fn set_preamp_db(&self, db: f32) {
        if let Ok(mut st) = self.state.lock() {
            st.settings.eq_preamp = db.clamp(-12.0, 12.0);
            st.settings.save();
            self.engine.update_dsp(dsp_from_settings(&st.settings));
        }
    }

    pub fn set_bass_boost_pct(&self, pct: f32) {
        if let Ok(mut st) = self.state.lock() {
            st.settings.bass_boost = (pct / 100.0).clamp(0.0, 1.0);
            st.settings.save();
            self.engine.update_dsp(dsp_from_settings(&st.settings));
        }
    }

    pub fn get_audio_settings(&self) -> FfiAudioSettings {
        match self.state.lock() {
            Ok(st) => FfiAudioSettings {
                gapless: st.settings.gapless,
                crossfade_sec: st.settings.crossfade,
                loudness_mode: loudness_from_str(&st.settings.leveling),
                auto_fetch_lyrics: st.settings.online_lyrics,
                lyrics_save_sidecar: st.settings.lyrics_batch_mode == "lrc",
                lyrics_offset_sec: st.settings.lyrics_offset,
                lyrics_font_sp: st.settings.lyrics_size,
                lyrics_align_center: st.settings.lyrics_align == "center",
                resume_session_on_start: st.settings.resume_session,
                scan_on_start: st.settings.scan_on_start,
            },
            Err(_) => FfiAudioSettings {
                gapless: true,
                crossfade_sec: 0.0,
                loudness_mode: FfiLoudnessMode::Off,
                auto_fetch_lyrics: true,
                lyrics_save_sidecar: true,
                lyrics_offset_sec: 0.0,
                lyrics_font_sp: 22.0,
                lyrics_align_center: false,
                resume_session_on_start: true,
                scan_on_start: true,
            },
        }
    }

    pub fn update_audio_settings(&self, s: FfiAudioSettings) {
        if let Ok(mut st) = self.state.lock() {
            st.settings.gapless = s.gapless;
            st.settings.crossfade = s.crossfade_sec.clamp(0.0, 12.0);
            st.settings.leveling = loudness_to_str(s.loudness_mode).to_string();
            st.settings.online_lyrics = s.auto_fetch_lyrics;
            st.settings.lyrics_batch_mode = if s.lyrics_save_sidecar {
                "lrc".to_string()
            } else {
                "cache".to_string()
            };
            st.settings.lyrics_offset = s.lyrics_offset_sec.clamp(-5.0, 5.0);
            st.settings.lyrics_size = s.lyrics_font_sp.clamp(14.0, 34.0);
            st.settings.lyrics_align = if s.lyrics_align_center {
                "center".to_string()
            } else {
                "left".to_string()
            };
            st.settings.resume_session = s.resume_session_on_start;
            st.settings.scan_on_start = s.scan_on_start;
            st.settings.save();
            self.engine.set_gapless(st.settings.gapless);
            self.engine.set_crossfade(st.settings.crossfade);
        }
    }

    // --- Library, Smart Lists, Search & Cover Art ---
    pub fn get_library_stats(&self) -> FfiLibraryStats {
        match self.state.lock() {
            Ok(st) => FfiLibraryStats::from(st.lib.stats()),
            Err(_) => FfiLibraryStats {
                total_tracks: 0,
                total_albums: 0,
                total_artists: 0,
                total_duration_sec: 0.0,
                lossless_count: 0,
                total_plays: 0,
            },
        }
    }

    pub fn list_tracks(&self, sort: FfiSongSort, filter: Option<String>) -> Vec<FfiTrack> {
        let ord = match sort {
            FfiSongSort::Artist => "artist",
            FfiSongSort::Title => "title",
            FfiSongSort::Album => "album",
            FfiSongSort::Added => "added",
            FfiSongSort::Plays => "plays",
            FfiSongSort::Year => "year",
        };
        let q = filter.unwrap_or_default().trim().to_ascii_lowercase();
        match self.state.lock() {
            Ok(st) => st
                .lib
                .all_tracks(ord)
                .iter()
                .filter(|t| {
                    q.is_empty()
                        || t.title.to_ascii_lowercase().contains(&q)
                        || t.artist.to_ascii_lowercase().contains(&q)
                        || t.album.to_ascii_lowercase().contains(&q)
                })
                .map(FfiTrack::from)
                .collect(),
            Err(_) => Vec::new(),
        }
    }

    pub fn list_albums(&self) -> Vec<FfiAlbumSummary> {
        match self.state.lock() {
            Ok(st) => st
                .lib
                .list_albums()
                .iter()
                .map(FfiAlbumSummary::from)
                .collect(),
            Err(_) => Vec::new(),
        }
    }

    pub fn list_album_tracks(&self, album: String, album_artist: String) -> Vec<FfiTrack> {
        match self.state.lock() {
            Ok(st) => st
                .lib
                .album_tracks(&album, &album_artist)
                .iter()
                .map(FfiTrack::from)
                .collect(),
            Err(_) => Vec::new(),
        }
    }

    pub fn list_artists(&self) -> Vec<FfiArtistSummary> {
        match self.state.lock() {
            Ok(st) => st
                .lib
                .list_artists()
                .iter()
                .map(FfiArtistSummary::from)
                .collect(),
            Err(_) => Vec::new(),
        }
    }

    pub fn list_artist_tracks(&self, artist: String) -> Vec<FfiTrack> {
        match self.state.lock() {
            Ok(st) => st
                .lib
                .artist_tracks(&artist)
                .iter()
                .map(FfiTrack::from)
                .collect(),
            Err(_) => Vec::new(),
        }
    }

    pub fn list_genres(&self) -> Vec<FfiGenreSummary> {
        match self.state.lock() {
            Ok(st) => st
                .lib
                .list_genres()
                .iter()
                .map(FfiGenreSummary::from)
                .collect(),
            Err(_) => Vec::new(),
        }
    }

    pub fn list_genre_tracks(&self, genre: String) -> Vec<FfiTrack> {
        match self.state.lock() {
            Ok(st) => st
                .lib
                .genre_tracks(&genre)
                .iter()
                .map(FfiTrack::from)
                .collect(),
            Err(_) => Vec::new(),
        }
    }

    pub fn list_smart_list(&self, kind: FfiSmartList) -> Vec<FfiTrack> {
        let key = match kind {
            FfiSmartList::RecentlyPlayed => "recent_played",
            FfiSmartList::MostPlayed => "most_played",
            FfiSmartList::RecentlyAdded => "recent_added",
            FfiSmartList::Favorites => "favorites",
            FfiSmartList::NeverPlayed => "never_played",
            FfiSmartList::RandomDiscovery => "discovery",
            FfiSmartList::Lossless => "lossless",
            FfiSmartList::HiRes => "hires",
        };
        match self.state.lock() {
            Ok(st) => st
                .lib
                .smart_tracks(key)
                .iter()
                .map(FfiTrack::from)
                .collect(),
            Err(_) => Vec::new(),
        }
    }

    pub fn search_library(&self, query: String) -> FfiSearchResults {
        let q = query.trim().to_ascii_lowercase();
        let Ok(st) = self.state.lock() else {
            return FfiSearchResults {
                tracks: Vec::new(),
                albums: Vec::new(),
                artists: Vec::new(),
                playlists: Vec::new(),
            };
        };
        let tracks = st
            .lib
            .search_tracks(&query)
            .iter()
            .map(FfiTrack::from)
            .collect();
        let albums = st
            .lib
            .list_albums()
            .iter()
            .filter(|a| {
                a.album.to_ascii_lowercase().contains(&q)
                    || a.album_artist.to_ascii_lowercase().contains(&q)
            })
            .map(FfiAlbumSummary::from)
            .collect();
        let artists = st
            .lib
            .list_artists()
            .iter()
            .filter(|a| a.name.to_ascii_lowercase().contains(&q))
            .map(FfiArtistSummary::from)
            .collect();
        let playlists = st
            .lib
            .list_playlists()
            .iter()
            .filter(|p| p.name.to_ascii_lowercase().contains(&q))
            .map(|p| {
                let sample = st.lib.playlist_tracks(p.id).first().map(|t| t.id);
                FfiPlaylist::from_playlist(p, sample)
            })
            .collect();
        FfiSearchResults {
            tracks,
            albums,
            artists,
            playlists,
        }
    }

    pub fn toggle_favorite(&self, track_id: i64) -> bool {
        let new_fav = if let Ok(mut st) = self.state.lock() {
            let cur_fav = st
                .lib
                .get_track(track_id)
                .map(|t| t.favorite)
                .unwrap_or(false);
            let next = !cur_fav;
            st.lib.set_favorite(track_id, next);
            if let Some(ref mut cur) = st.current {
                if cur.id == track_id {
                    cur.favorite = next;
                }
            }
            next
        } else {
            false
        };
        self.listener.on_toast(if new_fav {
            "Added to Favorites".to_string()
        } else {
            "Removed from Favorites".to_string()
        });
        self.emit_playback();
        new_fav
    }

    pub fn get_cover_art_bytes(&self, track_id: i64) -> Option<Vec<u8>> {
        let (path, art_names) = {
            let st = self.state.lock().ok()?;
            let t = st.lib.get_track(track_id)?;
            (t.path, st.settings.folder_art_names.clone())
        };
        let p = Path::new(&path);
        get_embedded_art(p)
            .or_else(|| find_folder_art(p, &art_names).and_then(|fp| std::fs::read(fp).ok()))
    }

    // --- Folders & Background Rescan ---
    pub fn list_folders(&self) -> Vec<FfiFolderSummary> {
        match self.state.lock() {
            Ok(st) => st
                .lib
                .list_folders()
                .into_iter()
                .map(|(path, count)| FfiFolderSummary {
                    path,
                    track_count: count as u32,
                })
                .collect(),
            Err(_) => Vec::new(),
        }
    }

    pub fn add_folder(&self, path: String) -> Result<(), BeatsFfiError> {
        if let Ok(st) = self.state.lock() {
            st.lib.add_folder(&path);
        }
        self.start_rescan();
        Ok(())
    }

    pub fn remove_folder(&self, path: String) -> Result<(), BeatsFfiError> {
        if let Ok(st) = self.state.lock() {
            st.lib.remove_folder(&path);
        }
        Ok(())
    }

    pub fn start_rescan(&self) {
        {
            let Ok(mut running) = self.scanner_running.lock() else {
                return;
            };
            if *running {
                return;
            }
            *running = true;
        }
        let lib = match self.state.lock() {
            Ok(st) => st.lib.clone(),
            Err(_) => return,
        };
        let listener = Arc::clone(&self.listener);
        let running_flag = Arc::clone(&self.scanner_running);
        thread::spawn(move || {
            let mut scanner = Scanner::new(lib);
            scanner.scan_all();
            loop {
                for ev in scanner.poll_events() {
                    match ev {
                        ScanEvent::Started => listener.on_scan_progress(0, 0, false),
                        ScanEvent::Progress { done, total } => {
                            listener.on_scan_progress(done as u32, total as u32, false);
                        }
                        ScanEvent::Finished { added, updated } => {
                            listener.on_scan_progress(
                                (added + updated) as u32,
                                (added + updated) as u32,
                                true,
                            );
                            if let Ok(mut r) = running_flag.lock() {
                                *r = false;
                            }
                            return;
                        }
                    }
                }
                if !scanner.is_running() {
                    listener.on_scan_progress(0, 0, true);
                    if let Ok(mut r) = running_flag.lock() {
                        *r = false;
                    }
                    return;
                }
                thread::sleep(Duration::from_millis(80));
            }
        });
    }

    // --- Custom Playlists & M3U/M3U8 ---
    pub fn list_playlists(&self) -> Vec<FfiPlaylist> {
        match self.state.lock() {
            Ok(st) => st
                .lib
                .list_playlists()
                .iter()
                .map(|p| {
                    let sample = st.lib.playlist_tracks(p.id).first().map(|t| t.id);
                    FfiPlaylist::from_playlist(p, sample)
                })
                .collect(),
            Err(_) => Vec::new(),
        }
    }

    pub fn get_playlist_tracks(&self, playlist_id: i64) -> Vec<FfiTrack> {
        match self.state.lock() {
            Ok(st) => st
                .lib
                .playlist_tracks(playlist_id)
                .iter()
                .map(FfiTrack::from)
                .collect(),
            Err(_) => Vec::new(),
        }
    }

    pub fn create_playlist(&self, name: String) -> Result<i64, BeatsFfiError> {
        let st = self
            .state
            .lock()
            .map_err(|_| BeatsFfiError::Internal {
                detail: "state lock poisoned".into(),
            })?;
        st.lib
            .create_playlist(name.trim(), None, None, None)
            .map_err(BeatsFfiError::from)
    }

    pub fn rename_playlist(&self, playlist_id: i64, new_name: String) -> Result<(), BeatsFfiError> {
        let st = self
            .state
            .lock()
            .map_err(|_| BeatsFfiError::Internal {
                detail: "state lock poisoned".into(),
            })?;
        st.lib
            .rename_playlist(playlist_id, new_name.trim())
            .map_err(BeatsFfiError::from)
    }

    pub fn delete_playlist(&self, playlist_id: i64) -> Result<(), BeatsFfiError> {
        if let Ok(st) = self.state.lock() {
            st.lib.delete_playlist(playlist_id);
        }
        Ok(())
    }

    pub fn add_track_to_playlist(
        &self,
        playlist_id: i64,
        track_id: i64,
    ) -> Result<(), BeatsFfiError> {
        if let Ok(st) = self.state.lock() {
            st.lib.add_to_playlist(playlist_id, &[track_id]);
        }
        Ok(())
    }

    pub fn remove_track_from_playlist(
        &self,
        playlist_id: i64,
        track_id: i64,
    ) -> Result<(), BeatsFfiError> {
        if let Ok(st) = self.state.lock() {
            st.lib.remove_from_playlist(playlist_id, track_id);
        }
        Ok(())
    }

    // --- Lyrics (Embedded + .lrc + LRCLIB -> Unison async fetch) ---
    pub fn get_lyrics_local(&self, track_id: i64) -> Option<FfiLyrics> {
        let track = self.state.lock().ok()?.lib.get_track(track_id)?;
        let (lyr, _) = load_lyrics_with_status(&track, false);
        if lyr.is_empty() {
            None
        } else {
            Some(FfiLyrics::from(&lyr))
        }
    }

    pub fn fetch_lyrics_async(&self, track_id: i64, force_online: bool) {
        let (track_opt, auto_online, save_mode) = match self.state.lock() {
            Ok(st) => (
                st.lib.get_track(track_id),
                st.settings.online_lyrics,
                st.settings.lyrics_batch_mode.clone(),
            ),
            Err(_) => {
                self.listener.on_lyrics_loaded(track_id, None);
                return;
            }
        };
        let Some(track) = track_opt else {
            self.listener.on_lyrics_loaded(track_id, None);
            return;
        };
        let allow_online = force_online || auto_online;
        let listener = Arc::clone(&self.listener);
        thread::spawn(move || {
            let (lyr, fetched_online, err_msg) = load_lyrics_detailed(&track, allow_online);
            if fetched_online && !lyr.is_empty() {
                let raw = if lyr.is_synced() {
                    lyr.synced
                        .iter()
                        .map(|l| {
                            let m = (l.time / 60.0).floor() as u32;
                            let s = l.time % 60.0;
                            format!("[{:02}:{:05.2}]{}", m, s, l.text)
                        })
                        .collect::<Vec<_>>()
                        .join("\n")
                } else {
                    lyr.plain.clone()
                };
                let mode = if save_mode == "lrc" { "lrc" } else { "cache" };
                let _ = save_lyrics(&track, &raw, mode);
            }
            let result = if lyr.is_empty() {
                None
            } else {
                Some(FfiLyrics::from(&lyr))
            };
            let source_label = lyr.source.clone();
            let found = result.is_some();
            listener.on_lyrics_loaded(track_id, result);
            if force_online {
                if found {
                    listener.on_toast(format!("Lyrics loaded ({source_label})"));
                } else if let Some(err) = err_msg {
                    let short = if err.chars().count() > 80 {
                        format!("{}…", err.chars().take(80).collect::<String>())
                    } else {
                        err
                    };
                    listener.on_toast(format!("Lyrics fetch failed: {short}"));
                } else {
                    listener.on_toast("No lyrics found on LRCLIB or Unison".into());
                }
            }
        });
    }

    pub fn set_lyrics_offset_sec(&self, offset_sec: f32) {
        if let Ok(mut st) = self.state.lock() {
            st.settings.lyrics_offset = offset_sec.clamp(-5.0, 5.0);
            st.settings.save();
        }
    }

    pub fn get_track_path(&self, track_id: i64) -> Option<String> {
        let st = self.state.lock().ok()?;
        st.lib.get_track(track_id).map(|t| t.path)
    }

    pub fn parse_lyrics_text(&self, raw_text: String) -> Option<FfiLyrics> {
        let lyr = Lyrics::from_text(&raw_text, "lrc");
        if lyr.is_empty() {
            None
        } else {
            Some(FfiLyrics::from(&lyr))
        }
    }
}
