use directories::{BaseDirs, UserDirs};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::OnceLock;

static DATA_DIR_OVERRIDE: OnceLock<PathBuf> = OnceLock::new();

/// Sets an explicit app data directory (used on Android with `context.filesDir`).
pub fn set_data_dir(dir: PathBuf) {
    let _ = fs::create_dir_all(&dir);
    let _ = DATA_DIR_OVERRIDE.set(dir);
}

pub const APP_NAME: &str = "Beats";
pub const APP_VERSION: &str = "2.0.5";
pub const APP_REPO: &str = "https://github.com/GreenDiary/Beats";
pub const APP_ID: &str = "GreenDiary.Beats";

/// Supported audio file extensions.
/// Desktop builds with `desktop-subprocesses` also decode rare formats (WMA, APE, WavPack, DSF) via FFmpeg.
/// Native-only builds (Android) scan strictly the 8 codec families decoded 100% natively in Rust.
#[cfg(feature = "desktop-subprocesses")]
pub const AUDIO_EXTS: &[&str] = &[
    "mp3", "flac", "wav", "ogg", "oga", "opus", "m4a", "mp4", "aac",
    "wma", "aif", "aiff", "ape", "wv", "alac", "dsf", "mka", "webm",
];

#[cfg(not(feature = "desktop-subprocesses"))]
pub const AUDIO_EXTS: &[&str] = &[
    "mp3", "mp2", "flac", "wav", "ogg", "oga", "opus", "m4a", "m4b", "mp4", "aac",
    "aif", "aiff", "alac", "mka", "webm", "3gp", "3ga", "amr", "awb", "ac3", "wma",
];

pub fn is_audio_ext(ext: &str) -> bool {
    let lower = ext.to_ascii_lowercase();
    AUDIO_EXTS.contains(&lower.as_str())
}

pub fn data_dir() -> PathBuf {
    if let Some(override_dir) = DATA_DIR_OVERRIDE.get() {
        let _ = fs::create_dir_all(override_dir);
        return override_dir.clone();
    }
    let base = BaseDirs::new()
        .map(|b| b.config_dir().to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));
    let dir = base.join(APP_NAME);
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn cache_dir(sub: &str) -> PathBuf {
    let dir = data_dir().join("cache").join(sub);
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn bin_dir() -> PathBuf {
    let dir = data_dir().join("bin");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn default_download_dir() -> PathBuf {
    let base = UserDirs::new()
        .and_then(|u| u.audio_dir().map(|p| p.to_path_buf()))
        .or_else(|| UserDirs::new().map(|u| u.home_dir().join("Music")))
        .unwrap_or_else(|| data_dir().join("Downloads"));
    let dir = base.join("Beats Downloads");
    let _ = fs::create_dir_all(&dir);
    dir
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SessionState {
    pub queue: Vec<i64>,
    pub index: usize,
    pub position: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    // Layout & Now Playing visual toggles (pure-black AMOLED is fixed)
    pub np_lyrics: bool,
    pub np_analyzer: bool,
    pub sidebar_compact: bool,

    // Playback & Output
    pub volume: f32,
    pub muted: bool,
    pub shuffle: bool,
    pub repeat: String, // off | all | one
    pub output_device: Option<String>,
    pub exclusive_mode: bool,
    pub buffer_ms: u32,
    pub crossfade: f32,
    pub gapless: bool,
    pub fade_pause_ms: u32,
    pub leveling: String, // off | rg_track | rg_album | smart
    pub leveling_target: f32,
    pub leveling_preamp: f32,
    pub limiter: bool,
    pub mono: bool,
    pub swap_channels: bool,
    pub balance: f32,
    pub stereo_width: f32,

    // 10-band EQ
    pub eq_enabled: bool,
    pub eq_gains: [f32; 10],
    pub eq_preamp: f32,
    pub eq_preset: String,
    pub eq_custom: HashMap<String, [f32; 10]>,
    pub bass_boost: f32,

    // Playback stats & session
    pub play_count_threshold: f32,
    pub resume_session: bool,

    // Library
    pub scan_on_start: bool,
    pub watch_folders: bool,
    pub folder_art_names: String,

    // Lyrics
    pub online_lyrics: bool,
    pub lyrics_size: f32,
    pub lyrics_align: String, // left | center
    pub lyrics_offset: f32,
    pub lyrics_batch_mode: String, // lrc | embed | cache

    // Streaming & Downloads
    pub streaming_enabled: bool,
    pub stream_quality: String,
    pub download_dir: String,
    pub download_format: String, // m4a | mp3 | opus | flac | native
    pub download_add_library: bool,
    pub playlist_autodownload: bool,
    pub spotify_client_id: String,
    pub spotify_client_secret: String,
    pub ytdlp_cookies: String, // none | chrome | edge | firefox | brave
    pub downloaded: HashMap<String, String>,

    // Internal
    pub session: Option<SessionState>,
    pub first_run: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            np_lyrics: true,
            np_analyzer: true,
            sidebar_compact: false,

            volume: 0.8,
            muted: false,
            shuffle: false,
            repeat: "off".into(),
            output_device: None,
            exclusive_mode: false,
            buffer_ms: 120,
            crossfade: 0.0,
            gapless: true,
            fade_pause_ms: 180,
            leveling: "off".into(),
            leveling_target: -14.0,
            leveling_preamp: 0.0,
            limiter: false,
            mono: false,
            swap_channels: false,
            balance: 0.0,
            stereo_width: 1.0,

            eq_enabled: false,
            eq_gains: [0.0; 10],
            eq_preamp: 0.0,
            eq_preset: "Flat".into(),
            eq_custom: HashMap::new(),
            bass_boost: 0.0,

            play_count_threshold: 0.5,
            resume_session: true,

            scan_on_start: true,
            watch_folders: true,
            folder_art_names: "cover,folder,front,album,artwork".into(),

            online_lyrics: true,
            lyrics_size: 24.0,
            lyrics_align: "left".into(),
            lyrics_offset: 0.0,
            lyrics_batch_mode: "lrc".into(),

            streaming_enabled: true,
            stream_quality: "best".into(),
            download_dir: String::new(),
            download_format: "m4a".into(),
            download_add_library: true,
            playlist_autodownload: false,
            spotify_client_id: String::new(),
            spotify_client_secret: String::new(),
            ytdlp_cookies: "none".into(),
            downloaded: HashMap::new(),

            session: None,
            first_run: true,
        }
    }
}

impl Settings {
    pub fn file_path() -> PathBuf {
        data_dir().join("settings.json")
    }

    pub fn load() -> Self {
        let path = Self::file_path();
        if let Ok(raw) = fs::read_to_string(&path) {
            if let Ok(parsed) = serde_json::from_str::<Settings>(&raw) {
                return parsed;
            }
        }
        Self::default()
    }

    pub fn save(&self) {
        let path = Self::file_path();
        let tmp = path.with_extension("json.tmp");
        if let Ok(text) = serde_json::to_string_pretty(self) {
            if fs::write(&tmp, text).is_ok() {
                if fs::rename(&tmp, &path).is_err() {
                    let _ = fs::remove_file(&tmp);
                }
            } else {
                let _ = fs::remove_file(&tmp);
            }
        }
    }

    pub fn resolved_download_dir(&self) -> PathBuf {
        if self.download_dir.trim().is_empty() {
            default_download_dir()
        } else {
            let p = PathBuf::from(self.download_dir.trim());
            let _ = fs::create_dir_all(&p);
            p
        }
    }
}
