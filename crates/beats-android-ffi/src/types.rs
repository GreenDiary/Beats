//! UniFFI data records, enums, error types, and event listener callback interface.
use beats_core::library::db::{
    AlbumSummary, ArtistSummary, GenreSummary, LibraryStats, Playlist, Track,
};
use beats_core::library::lyrics::{LyricLine, Lyrics};
use thiserror::Error;
use uniffi::{Enum, Record};

#[derive(Debug, Error, uniffi::Error)]
pub enum BeatsFfiError {
    #[error("{detail}")]
    Internal { detail: String },
}

impl From<String> for BeatsFfiError {
    fn from(detail: String) -> Self {
        Self::Internal { detail }
    }
}

#[derive(Debug, Clone, Record)]
pub struct FfiTrack {
    pub id: i64,
    pub path: String,
    pub title: String,
    pub artist: String,
    pub album_artist: String,
    pub album: String,
    pub genre: String,
    pub year: i32,
    pub track_number: i32,
    pub duration_sec: f64,
    pub play_count: i32,
    pub favorite: bool,
    pub codec: String,
    pub sample_rate_hz: u32,
    pub bit_depth: u16,
    pub channels: u16,
    pub bitrate_kbps: u32,
    pub lossless: bool,
    pub is_hires: bool,
    pub quality_badge: String,
    pub spec_line: String,
}

impl From<&Track> for FfiTrack {
    fn from(t: &Track) -> Self {
        let is_hires = t.is_hires();
        let codec_upper = if t.codec.is_empty() {
            "AUDIO".to_string()
        } else {
            t.codec.to_ascii_uppercase()
        };
        let quality_badge = if is_hires {
            "HI-RES".to_string()
        } else if t.lossless {
            "LOSSLESS".to_string()
        } else {
            codec_upper.clone()
        };
        let sr_khz = if t.samplerate > 0 {
            let khz = t.samplerate as f64 / 1000.0;
            if (khz - khz.round()).abs() < 0.05 {
                format!("{:.0} kHz", khz)
            } else {
                format!("{:.1} kHz", khz)
            }
        } else {
            String::new()
        };
        let mut parts = vec![codec_upper.clone()];
        if !sr_khz.is_empty() {
            parts.push(sr_khz);
        }
        if t.bitdepth > 0 {
            parts.push(format!("{}-bit", t.bitdepth));
        } else if t.bitrate > 0 {
            parts.push(format!("{} kbps", t.bitrate));
        }
        if t.channels > 0 {
            parts.push(format!("{} ch", t.channels));
        }
        Self {
            id: t.id,
            path: t.path.clone(),
            title: t.title.clone(),
            artist: t.artist.clone(),
            album_artist: t.albumartist.clone(),
            album: t.album.clone(),
            genre: t.genre.clone(),
            year: t.year,
            track_number: t.track,
            duration_sec: t.duration,
            play_count: t.play_count,
            favorite: t.favorite,
            codec: codec_upper,
            sample_rate_hz: t.samplerate.max(0) as u32,
            bit_depth: t.bitdepth.max(0) as u16,
            channels: t.channels.max(0) as u16,
            bitrate_kbps: t.bitrate.max(0) as u32,
            lossless: t.lossless,
            is_hires,
            quality_badge,
            spec_line: parts.join(" · "),
        }
    }
}

#[derive(Debug, Clone, Record)]
pub struct FfiPlaylist {
    pub id: i64,
    pub name: String,
    pub track_count: u32,
    pub sample_track_id: Option<i64>,
}

impl FfiPlaylist {
    pub fn from_playlist(p: &Playlist, sample_track_id: Option<i64>) -> Self {
        Self {
            id: p.id,
            name: p.name.clone(),
            track_count: p.count as u32,
            sample_track_id,
        }
    }
}

#[derive(Debug, Clone, Record)]
pub struct FfiAlbumSummary {
    pub album: String,
    pub album_artist: String,
    pub year: i32,
    pub track_count: u32,
    pub sample_track_id: i64,
}

impl From<&AlbumSummary> for FfiAlbumSummary {
    fn from(a: &AlbumSummary) -> Self {
        Self {
            album: a.album.clone(),
            album_artist: a.album_artist.clone(),
            year: a.year,
            track_count: a.track_count as u32,
            sample_track_id: a.sample_track_id,
        }
    }
}

#[derive(Debug, Clone, Record)]
pub struct FfiArtistSummary {
    pub name: String,
    pub track_count: u32,
    pub album_count: u32,
    pub sample_track_id: i64,
}

impl From<&ArtistSummary> for FfiArtistSummary {
    fn from(a: &ArtistSummary) -> Self {
        Self {
            name: a.name.clone(),
            track_count: a.track_count as u32,
            album_count: a.album_count as u32,
            sample_track_id: a.sample_track_id,
        }
    }
}

#[derive(Debug, Clone, Record)]
pub struct FfiGenreSummary {
    pub name: String,
    pub track_count: u32,
}

impl From<&GenreSummary> for FfiGenreSummary {
    fn from(g: &GenreSummary) -> Self {
        Self {
            name: g.name.clone(),
            track_count: g.track_count as u32,
        }
    }
}

#[derive(Debug, Clone, Record)]
pub struct FfiFolderSummary {
    pub path: String,
    pub track_count: u32,
}

#[derive(Debug, Clone, Record)]
pub struct FfiLibraryStats {
    pub total_tracks: u32,
    pub total_albums: u32,
    pub total_artists: u32,
    pub total_duration_sec: f64,
    pub lossless_count: u32,
    pub total_plays: i64,
}

impl From<LibraryStats> for FfiLibraryStats {
    fn from(s: LibraryStats) -> Self {
        Self {
            total_tracks: s.total_tracks as u32,
            total_albums: s.total_albums as u32,
            total_artists: s.total_artists as u32,
            total_duration_sec: s.total_duration,
            lossless_count: s.lossless_count as u32,
            total_plays: s.total_plays,
        }
    }
}

#[derive(Debug, Clone, Record)]
pub struct FfiSearchResults {
    pub tracks: Vec<FfiTrack>,
    pub albums: Vec<FfiAlbumSummary>,
    pub artists: Vec<FfiArtistSummary>,
    pub playlists: Vec<FfiPlaylist>,
}

#[derive(Debug, Clone, Record)]
pub struct FfiLyricLine {
    pub time_sec: f64,
    pub text: String,
}

impl From<&LyricLine> for FfiLyricLine {
    fn from(l: &LyricLine) -> Self {
        Self {
            time_sec: l.time,
            text: l.text.clone(),
        }
    }
}

#[derive(Debug, Clone, Record)]
pub struct FfiLyrics {
    pub synced: Vec<FfiLyricLine>,
    pub plain: String,
    pub source: String,
}

impl From<&Lyrics> for FfiLyrics {
    fn from(l: &Lyrics) -> Self {
        Self {
            synced: l.synced.iter().map(FfiLyricLine::from).collect(),
            plain: l.plain.clone(),
            source: l.source.clone(),
        }
    }
}

#[derive(Debug, Clone, Record)]
pub struct FfiEqState {
    pub enabled: bool,
    pub preset_name: String,
    pub gains_db: Vec<f32>,
    pub preamp_db: f32,
    pub bass_boost_pct: f32,
}

#[derive(Debug, Clone, Record)]
pub struct FfiAudioSettings {
    pub gapless: bool,
    pub mono: bool,
    pub crossfade_sec: f32,
    pub loudness_mode: FfiLoudnessMode,
    pub auto_fetch_lyrics: bool,
    pub lyrics_save_sidecar: bool,
    pub lyrics_offset_sec: f32,
    pub lyrics_font_sp: f32,
    pub lyrics_align_center: bool,
    pub resume_session_on_start: bool,
    pub scan_on_start: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Enum)]
pub enum FfiRepeatMode {
    Off,
    All,
    One,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Enum)]
pub enum FfiSleepMode {
    Off,
    Minutes { mins: u32 },
    EndOfTrack,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Enum)]
pub enum FfiLoudnessMode {
    Off,
    ReplayGainTrack,
    ReplayGainAlbum,
    SmartLufs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Enum)]
pub enum FfiSongSort {
    Artist,
    Title,
    Album,
    Added,
    Plays,
    Year,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Enum)]
pub enum FfiSmartList {
    RecentlyPlayed,
    MostPlayed,
    RecentlyAdded,
    Favorites,
    NeverPlayed,
    RandomDiscovery,
    Lossless,
    HiRes,
}

#[derive(Debug, Clone, Record)]
pub struct FfiPlaybackSnapshot {
    pub is_playing: bool,
    pub position_sec: f64,
    pub duration_sec: f64,
    pub shuffle: bool,
    pub repeat: FfiRepeatMode,
    pub sleep_mode: FfiSleepMode,
    pub sleep_remaining_sec: Option<u32>,
    pub current_track: Option<FfiTrack>,
    pub queue_index: Option<u32>,
    pub queue_len: u32,
}

#[uniffi::export(callback_interface)]
pub trait BeatsEventListener: Send + Sync {
    fn on_playback_changed(&self, snapshot: FfiPlaybackSnapshot);
    fn on_queue_changed(&self, queue: Vec<FfiTrack>, current_index: Option<u32>);
    fn on_lyrics_loaded(&self, track_id: i64, lyrics: Option<FfiLyrics>);
    fn on_scan_progress(&self, scanned: u32, total: u32, finished: bool);
    fn on_toast(&self, message: String);
    fn on_audio_error(&self, message: String);
}

#[derive(Debug, Clone, Record)]
pub struct FfiMediaOpenResult {
    pub handle: i64,
    pub sample_rate: u32,
    pub channels: u16,
    pub duration_sec: f64,
    pub codec: String,
    pub error: Option<String>,
}

#[uniffi::export(callback_interface)]
pub trait AndroidMediaDecoderBridge: Send + Sync {
    fn open_track(&self, path: String, start_sec: f64) -> FfiMediaOpenResult;
    fn read_pcm(&self, handle: i64, max_frames: u32) -> Vec<u8>;
    fn current_sample_rate(&self, handle: i64) -> u32;
    fn seek_to(&self, handle: i64, seconds: f64) -> bool;
    fn close_track(&self, handle: i64);
}

#[uniffi::export(callback_interface)]
pub trait AndroidAudioOutputBridge: Send + Sync {
    /// Opens an Android `AudioTrack` (`ENCODING_PCM_16BIT`, `USAGE_MEDIA`, `CONTENT_TYPE_MUSIC`)
    /// and broadcasts `ACTION_OPEN_AUDIO_EFFECT_CONTROL_SESSION`. Returns actual sample rate in Hz,
    /// or `0` if opening failed.
    fn open_output(&self, preferred_sample_rate: u32) -> u32;
    /// Stops and releases the active `AudioTrack` and broadcasts `ACTION_CLOSE_AUDIO_EFFECT_CONTROL_SESSION`.
    fn close_output(&self);
    /// Returns true while the `AudioTrack` writer thread and hardware track are healthy.
    fn is_output_healthy(&self) -> bool;
}
