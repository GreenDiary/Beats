//! Audio metadata reader/writer via lofty + embedded/folder/iTunes artwork helpers.
use crate::library::db::Track;
use lofty::config::{ParseOptions, ParsingMode, WriteOptions};
use lofty::file::{AudioFile, TaggedFile, TaggedFileExt};
use lofty::picture::{MimeType, Picture, PictureType};
use lofty::probe::Probe;
use lofty::tag::{Accessor, ItemKey, Tag, TagExt};
use regex::Regex;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

#[derive(Debug, Clone, Default)]
pub struct TagPatch {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub albumartist: Option<String>,
    pub album: Option<String>,
    pub genre: Option<String>,
    pub year: Option<i32>,
    pub track: Option<i32>,
    pub tracktotal: Option<i32>,
    pub disc: Option<i32>,
    pub disctotal: Option<i32>,
    pub composer: Option<String>,
    pub comment: Option<String>,
    pub lyrics: Option<String>,
    pub artwork: Option<Option<Vec<u8>>>, // Some(Some(bytes)) = set, Some(None) = remove
}

fn parse_rg_db(s: &str) -> Option<f64> {
    let cleaned = s.trim().trim_end_matches("dB").trim_end_matches("db").trim();
    cleaned.parse::<f64>().ok()
}

/// Open an audio file with relaxed tag parsing so slightly non-standard frames
/// (e.g., malformed ID3v2 timestamps with spaces/slashes) are skipped instead of failing the read.
fn open_tagged_relaxed(path: &Path, fallback_no_tags: bool) -> Result<TaggedFile, String> {
    let relaxed = ParseOptions::new().parsing_mode(ParsingMode::Relaxed);
    match Probe::open(path)
        .map_err(|e| format!("open failed: {e}"))?
        .options(relaxed)
        .read()
    {
        Ok(tf) => Ok(tf),
        Err(first_err) if fallback_no_tags => {
            let no_tags = ParseOptions::new()
                .read_tags(false)
                .parsing_mode(ParsingMode::Relaxed);
            Probe::open(path)
                .map_err(|e| format!("open failed: {e}"))?
                .options(no_tags)
                .read()
                .map_err(|_| format!("read failed: {first_err}"))
        }
        Err(e) => Err(format!("read failed: {e}")),
    }
}

pub fn read_tags(path: &Path, folder_root: &str) -> Track {
    let meta = fs::metadata(path).ok();
    let filesize = meta.as_ref().map(|m| m.len() as i64).unwrap_or(0);
    let mtime = meta
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0);

    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Unknown")
        .to_string();
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_uppercase();
    let lossless = matches!(
        ext.as_str(),
        "FLAC" | "WAV" | "AIFF" | "AIF" | "ALAC" | "WV" | "APE" | "DSF"
    );

    let mut t = Track {
        path: path.to_string_lossy().to_string(),
        source: "local".into(),
        title: stem.clone(),
        codec: ext,
        lossless,
        filesize,
        mtime,
        folder: folder_root.to_string(),
        ..Default::default()
    };

    if let Ok(tagged) = open_tagged_relaxed(path, true) {
            let props = tagged.properties();
            t.duration = props.duration().as_secs_f64();
            t.bitrate = props.audio_bitrate().unwrap_or(0) as i32;
            t.samplerate = props.sample_rate().unwrap_or(0) as i32;
            t.bitdepth = props.bit_depth().unwrap_or(0) as i32;
            t.channels = props.channels().unwrap_or(2) as i32;

            if let Some(tag) = tagged.primary_tag().or_else(|| tagged.first_tag()) {
                if let Some(v) = tag.title() {
                    if !v.trim().is_empty() {
                        t.title = v.to_string();
                    }
                }
                if let Some(v) = tag.artist() {
                    t.artist = v.to_string();
                }
                if let Some(v) = tag.get_string(&ItemKey::AlbumArtist) {
                    t.albumartist = v.to_string();
                }
                if let Some(v) = tag.album() {
                    t.album = v.to_string();
                }
                if let Some(v) = tag.genre() {
                    t.genre = v.to_string();
                }
                if let Some(v) = tag.year() {
                    t.year = v as i32;
                }
                if let Some(v) = tag.track() {
                    t.track = v as i32;
                }
                if let Some(v) = tag.track_total() {
                    t.tracktotal = v as i32;
                }
                if let Some(v) = tag.disk() {
                    t.disc = v as i32;
                }
                if let Some(v) = tag.disk_total() {
                    t.disctotal = v as i32;
                }
                if let Some(v) = tag.get_string(&ItemKey::Composer) {
                    t.composer = v.to_string();
                }
                if let Some(v) = tag.comment() {
                    t.comment = v.to_string();
                }
                if let Some(v) = tag.get_string(&ItemKey::ReplayGainTrackGain) {
                    t.rg_track = parse_rg_db(v);
                }
                if let Some(v) = tag.get_string(&ItemKey::ReplayGainAlbumGain) {
                    t.rg_album = parse_rg_db(v);
                }
                t.has_art = !tag.pictures().is_empty();
            }
    }
    t
}

pub fn get_embedded_art(path: &Path) -> Option<Vec<u8>> {
    let tagged = open_tagged_relaxed(path, false).ok()?;
    let tag = tagged.primary_tag().or_else(|| tagged.first_tag())?;
    let pic = tag
        .pictures()
        .iter()
        .find(|p| p.pic_type() == PictureType::CoverFront)
        .or_else(|| tag.pictures().first())?;
    Some(pic.data().to_vec())
}

pub fn get_embedded_lyrics(path: &Path) -> Option<String> {
    let tagged = open_tagged_relaxed(path, false).ok()?;
    let tag = tagged.primary_tag().or_else(|| tagged.first_tag())?;
    tag.get_string(&ItemKey::Lyrics)
        .map(|s| s.to_string())
        .filter(|s| !s.trim().is_empty())
}

pub fn find_folder_art(audio_path: &Path, names_csv: &str) -> Option<PathBuf> {
    let dir = audio_path.parent()?;
    let names: Vec<String> = names_csv
        .split(',')
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    let entries = fs::read_dir(dir).ok()?;
    let mut fallback: Option<PathBuf> = None;
    for entry in entries.flatten() {
        let p = entry.path();
        if !p.is_file() {
            continue;
        }
        let ext = p
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !matches!(ext.as_str(), "jpg" | "jpeg" | "png" | "webp" | "bmp") {
            continue;
        }
        let stem = p
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if names.iter().any(|n| stem == *n) {
            return Some(p);
        }
        if fallback.is_none() {
            fallback = Some(p);
        }
    }
    fallback
}

pub fn write_tags(path: &Path, patch: &TagPatch) -> Result<(), String> {
    let mut tagged = open_tagged_relaxed(path, true)?;

    let tag_type = tagged.primary_tag_type();
    if tagged.primary_tag().is_none() {
        tagged.insert_tag(Tag::new(tag_type));
    }
    let tag = tagged
        .primary_tag_mut()
        .ok_or_else(|| "no writable tag".to_string())?;

    if let Some(ref v) = patch.title {
        tag.set_title(v.clone());
    }
    if let Some(ref v) = patch.artist {
        tag.set_artist(v.clone());
    }
    if let Some(ref v) = patch.albumartist {
        if v.is_empty() {
            tag.remove_key(&ItemKey::AlbumArtist);
        } else {
            tag.insert_text(ItemKey::AlbumArtist, v.clone());
        }
    }
    if let Some(ref v) = patch.album {
        tag.set_album(v.clone());
    }
    if let Some(ref v) = patch.genre {
        tag.set_genre(v.clone());
    }
    if let Some(v) = patch.year {
        tag.remove_key(&ItemKey::RecordingDate);
        tag.remove_key(&ItemKey::Year);
        if v > 0 {
            tag.set_year(v as u32);
        } else {
            tag.remove_year();
        }
    }
    if let Some(v) = patch.track {
        if v > 0 {
            tag.set_track(v as u32);
        } else {
            tag.remove_track();
        }
    }
    if let Some(v) = patch.tracktotal {
        if v > 0 {
            tag.set_track_total(v as u32);
        } else {
            tag.remove_track_total();
        }
    }
    if let Some(v) = patch.disc {
        if v > 0 {
            tag.set_disk(v as u32);
        } else {
            tag.remove_disk();
        }
    }
    if let Some(v) = patch.disctotal {
        if v > 0 {
            tag.set_disk_total(v as u32);
        } else {
            tag.remove_disk_total();
        }
    }
    if let Some(ref v) = patch.composer {
        if v.is_empty() {
            tag.remove_key(&ItemKey::Composer);
        } else {
            tag.insert_text(ItemKey::Composer, v.clone());
        }
    }
    if let Some(ref v) = patch.comment {
        tag.set_comment(v.clone());
    }
    if let Some(ref v) = patch.lyrics {
        if v.trim().is_empty() {
            tag.remove_key(&ItemKey::Lyrics);
        } else {
            tag.insert_text(ItemKey::Lyrics, v.clone());
        }
    }
    if let Some(ref art_opt) = patch.artwork {
        while !tag.pictures().is_empty() {
            tag.remove_picture(0);
        }
        if let Some(bytes) = art_opt {
            let mime = if bytes.starts_with(&[0x89, 0x50, 0x4E, 0x47]) {
                MimeType::Png
            } else {
                MimeType::Jpeg
            };
            let pic = Picture::new_unchecked(
                PictureType::CoverFront,
                Some(mime),
                None,
                bytes.clone(),
            );
            tag.push_picture(pic);
        }
    }

    if let Err(first_err) = tag.save_to_path(path, WriteOptions::default()) {
        // Some MP3/FLAC files carry non-ISO timestamp frames (e.g., spaces/slashes in TDRC/TDRL/TDOR).
        // Strip malformed date frames and retry once so valid edits still save cleanly.
        let msg = first_err.to_string();
        if msg.to_ascii_lowercase().contains("timestamp") {
            tag.remove_key(&ItemKey::RecordingDate);
            tag.remove_key(&ItemKey::ReleaseDate);
            tag.remove_key(&ItemKey::OriginalReleaseDate);
            if let Some(v) = patch.year {
                if v > 0 {
                    tag.set_year(v as u32);
                }
            }
            tag.save_to_path(path, WriteOptions::default())
                .map_err(|e| format!("save tags failed: {e}"))?;
        } else {
            return Err(format!("save tags failed: {first_err}"));
        }
    }
    Ok(())
}

/// Parse `01 - Artist - Title` or `Artist - Title` from filename.
pub fn parse_from_filename(path: &Path) -> (Option<i32>, Option<String>, String) {
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .trim();
    let re = Regex::new(r"^(?:(\d{1,3})\s*[-._]\s*)?(?:(.+?)\s*-\s*)?(.+)$").unwrap();
    if let Some(caps) = re.captures(stem) {
        let track = caps.get(1).and_then(|m| m.as_str().parse::<i32>().ok());
        let artist = caps.get(2).map(|m| m.as_str().trim().to_string());
        let title = caps
            .get(3)
            .map(|m| m.as_str().trim().to_string())
            .unwrap_or_else(|| stem.to_string());
        return (track, artist, title);
    }
    (None, None, stem.to_string())
}

pub fn filename_from_tags(t: &Track, pattern: &str) -> String {
    let clean = |s: &str| -> String {
        s.chars()
            .map(|c| match c {
                '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
                _ => c,
            })
            .collect::<String>()
            .trim()
            .to_string()
    };
    let track_str = if t.track > 0 {
        format!("{:02}", t.track)
    } else {
        String::new()
    };
    pattern
        .replace("%track%", &track_str)
        .replace("%artist%", &clean(&t.artist))
        .replace("%album%", &clean(&t.album))
        .replace("%title%", &clean(&t.title))
        .trim()
        .to_string()
}

/// Fetch high-resolution artwork from the iTunes Search API (no key required).
pub fn fetch_itunes_artwork(artist: &str, album_or_title: &str) -> Result<Vec<u8>, String> {
    let term = format!("{artist} {album_or_title}");
    let url = format!(
        "https://itunes.apple.com/search?term={}&entity=song&limit=1",
        urlencoding::encode(term.trim())
    );
    let client = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .build()
        .map_err(|e| e.to_string())?;
    let resp: serde_json::Value = client
        .get(&url)
        .send()
        .map_err(|e| e.to_string())?
        .json()
        .map_err(|e| e.to_string())?;
    let art_url = resp["results"]
        .as_array()
        .and_then(|a| a.first())
        .and_then(|r| r["artworkUrl100"].as_str())
        .ok_or_else(|| "no artwork found on iTunes".to_string())?
        .replace("100x100bb", "1000x1000bb");
    let bytes = client
        .get(&art_url)
        .send()
        .map_err(|e| e.to_string())?
        .bytes()
        .map_err(|e| e.to_string())?;
    Ok(bytes.to_vec())
}
