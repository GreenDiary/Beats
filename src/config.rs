use directories::{BaseDirs, UserDirs};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

pub const APP_NAME: &str = "Beats";
pub const APP_VERSION: &str = "2.0.11";
pub const APP_REPO: &str = "https://github.com/GreenDiary/Beats";
pub const APP_ID: &str = "GreenDiary.Beats";

pub const AUDIO_EXTS: &[&str] = &[
    "mp3", "mp2", "flac", "wav", "ogg", "oga", "opus", "m4a", "m4b", "mp4", "aac",
    "wma", "aif", "aiff", "ape", "wv", "alac", "dsf", "mka", "webm", "3gp", "3ga",
    "amr", "awb", "ac3",
];

pub fn is_audio_ext(ext: &str) -> bool {
    let lower = ext.to_ascii_lowercase();
    AUDIO_EXTS.contains(&lower.as_str())
}

pub fn data_dir() -> PathBuf {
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

pub const BACKUP_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BackupPlaylist {
    pub name: String,
    #[serde(default)]
    pub track_paths: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BeatsBackupPayload {
    pub schema_version: u32,
    #[serde(default)]
    pub app_version: String,
    #[serde(default)]
    pub platform: String,
    #[serde(default)]
    pub exported_at_unix: u64,
    #[serde(default)]
    pub settings: Settings,
    #[serde(default)]
    pub favorite_paths: Vec<String>,
    #[serde(default)]
    pub playlists: Vec<BackupPlaylist>,
}

pub fn serialize_backup(payload: &BeatsBackupPayload) -> Result<String, String> {
    serde_json::to_string_pretty(payload).map_err(|e| format!("Failed to serialize backup: {e}"))
}

pub fn parse_backup(raw: &str) -> Result<BeatsBackupPayload, String> {
    let payload: BeatsBackupPayload =
        serde_json::from_str(raw).map_err(|e| format!("Invalid backup JSON: {e}"))?;
    if payload.schema_version == 0 || payload.schema_version > BACKUP_SCHEMA_VERSION {
        return Err(format!(
            "Unsupported backup schema version {} (supported: 1..={})",
            payload.schema_version, BACKUP_SCHEMA_VERSION
        ));
    }
    Ok(payload)
}

#[cfg(test)]
mod backup_tests {
    use super::*;

    #[test]
    fn backup_roundtrip_preserves_settings_favorites_and_playlists() {
        let mut s = Settings::default();
        s.mono = true;
        s.gapless = false;
        s.crossfade = 4.5;
        s.eq_enabled = true;
        s.eq_gains = [2.0, 1.5, 0.0, -1.0, 0.5, 1.0, 1.5, 2.0, 2.5, 3.0];

        let payload = BeatsBackupPayload {
            schema_version: BACKUP_SCHEMA_VERSION,
            app_version: APP_VERSION.to_string(),
            platform: "windows".to_string(),
            exported_at_unix: 1_767_000_000,
            settings: s,
            favorite_paths: vec![r"C:\Music\track1.flac".to_string()],
            playlists: vec![BackupPlaylist {
                name: "Late Night".to_string(),
                track_paths: vec![
                    r"C:\Music\track1.flac".to_string(),
                    r"C:\Music\track2.opus".to_string(),
                ],
            }],
        };

        let json = serialize_backup(&payload).expect("serialize backup");
        let parsed = parse_backup(&json).expect("parse backup");
        assert_eq!(parsed.schema_version, BACKUP_SCHEMA_VERSION);
        assert!(parsed.settings.mono);
        assert!(!parsed.settings.gapless);
        assert!((parsed.settings.crossfade - 4.5).abs() < 1e-6);
        assert_eq!(parsed.favorite_paths, payload.favorite_paths);
        assert_eq!(parsed.playlists, payload.playlists);
    }

    #[test]
    fn backup_rejects_future_schema_version() {
        let raw = r#"{"schema_version": 99, "settings": {}}"#;
        assert!(parse_backup(raw).is_err());
    }

    #[test]
    fn backup_rejects_malformed_json() {
        assert!(parse_backup("{not valid json").is_err());
    }
}

