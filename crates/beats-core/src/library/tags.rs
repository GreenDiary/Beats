//! Audio metadata reader/writer via lofty + embedded/folder/iTunes artwork helpers.
use crate::library::db::Track;
use lofty::config::{ParseOptions, ParsingMode, WriteOptions};
use lofty::file::{AudioFile, TaggedFile, TaggedFileExt};
use lofty::picture::{MimeType, Picture, PictureType};
use lofty::probe::Probe;
use lofty::tag::{Accessor, ItemKey, Tag};
use regex::Regex;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;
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

/// Open an audio file using magic-byte format detection + relaxed tag parsing so
/// misnamed extensions (e.g. MP3/M4A saved as .flac) and malformed timestamp frames work cleanly.
fn open_tagged_relaxed(path: &Path, fallback_no_tags: bool) -> Result<TaggedFile, String> {
    let relaxed = ParseOptions::new().parsing_mode(ParsingMode::Relaxed);
    let try_read = |opts: ParseOptions| -> Result<TaggedFile, String> {
        // First try sniffing actual magic bytes so misnamed extensions don't fail
        if let Ok(p) = Probe::open(path) {
            if let Ok(guessed) = p.guess_file_type() {
                if let Ok(tf) = guessed.options(opts).read() {
                    return Ok(tf);
                }
            }
        }
        Probe::open(path)
            .map_err(|e| format!("open failed: {e}"))?
            .options(opts)
            .read()
            .map_err(|e| format!("read failed: {e}"))
    };

    match try_read(relaxed) {
        Ok(tf) => Ok(tf),
        Err(first_err) if fallback_no_tags => {
            let no_tags = ParseOptions::new()
                .read_tags(false)
                .parsing_mode(ParsingMode::Relaxed);
            try_read(no_tags).map_err(|_| first_err)
        }
        Err(e) => Err(e),
    }
}

/// Some taggers prepend an invalid ID3v2 header before a FLAC file's "fLaC" stream marker,
/// causing `Flac: File missing "fLaC" stream marker` on save. If the file starts with "ID3"
/// followed by "fLaC" after the ID3v2 tag, strip the invalid prefix atomically.
fn strip_prepended_id3v2_from_flac(path: &Path) -> Result<bool, String> {
    let mut hdr = [0u8; 10];
    {
        let mut f = fs::File::open(path).map_err(|e| format!("open failed: {e}"))?;
        if f.read_exact(&mut hdr).is_err() || &hdr[0..3] != b"ID3" {
            return Ok(false);
        }
    }
    let id3_size = (((hdr[6] & 0x7F) as usize) << 21)
        | (((hdr[7] & 0x7F) as usize) << 14)
        | (((hdr[8] & 0x7F) as usize) << 7)
        | ((hdr[9] & 0x7F) as usize);
    let has_footer = (hdr[5] & 0x10) != 0;
    let id3_end = 10 + id3_size + if has_footer { 10 } else { 0 };

    let raw = fs::read(path).map_err(|e| format!("read failed: {e}"))?;
    if id3_end + 4 > raw.len() {
        return Ok(false);
    }
    let search_end = (id3_end + 64).min(raw.len());
    let marker_rel = raw[id3_end..search_end]
        .windows(4)
        .position(|w| w == b"fLaC");
    let Some(rel) = marker_rel else {
        return Ok(false);
    };
    let flac_start = id3_end + rel;

    let tmp_path = path.with_extension("flac.beats_tmp");
    let write_res: Result<(), String> = (|| {
        let mut out = fs::File::create(&tmp_path).map_err(|e| format!("temp create failed: {e}"))?;
        out.write_all(&raw[flac_start..])
            .map_err(|e| format!("temp write failed: {e}"))?;
        out.flush().map_err(|e| format!("temp flush failed: {e}"))?;
        Ok(())
    })();
    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(e);
    }
    fs::rename(&tmp_path, path).map_err(|e| {
        let _ = fs::remove_file(&tmp_path);
        format!("replace repaired FLAC failed: {e}")
    })?;
    Ok(true)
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

fn normalize_art_stem(stem: &str) -> String {
    let s = stem.trim();
    // Strip leading track-number prefix such as "01 - ", "01. ", "01 ", or "01_"
    let mut rest = s;
    let bytes = rest.as_bytes();
    let mut i = 0;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i > 0 && i < bytes.len() {
        let after_digits = &rest[i..];
        let trimmed = after_digits.trim_start_matches(|c: char| {
            c.is_whitespace() || c == '-' || c == '.' || c == '_' || c == ')'
        });
        if !trimmed.is_empty() && trimmed.len() < after_digits.len() {
            rest = trimmed;
        }
    }
    rest.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

/// Finds cover art for `audio_path` in the same folder with strict per-song accuracy:
/// 1. Exact filename stem match (`<song_stem>.jpg/.png/...`)
/// 2. Normalized stem match (ignoring leading track numbers & punctuation)
/// 3. Configured album-folder art filenames (`cover`, `folder`, `front`, `album`, `artwork`)
/// Never falls back to an arbitrary unrelated image in a mixed multi-song folder.
pub fn find_folder_art(audio_path: &Path, names_csv: &str) -> Option<PathBuf> {
    let dir = audio_path.parent()?;
    let track_stem_raw = audio_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let track_stem_norm = normalize_art_stem(&track_stem_raw);
    let names: Vec<String> = names_csv
        .split(',')
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    let entries = fs::read_dir(dir).ok()?;
    let mut norm_match: Option<PathBuf> = None;
    let mut folder_match: Option<PathBuf> = None;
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
        if !track_stem_raw.is_empty() && stem == track_stem_raw {
            return Some(p);
        }
        if norm_match.is_none() && track_stem_norm.len() >= 3 {
            let img_norm = normalize_art_stem(&stem);
            if img_norm == track_stem_norm {
                norm_match = Some(p.clone());
            }
        }
        if folder_match.is_none() && names.iter().any(|n| stem == *n) {
            folder_match = Some(p);
        }
    }
    norm_match.or(folder_match)
}

static TAG_TMP_SEQ: AtomicU64 = AtomicU64::new(1);

/// Writes tags to a sibling temp copy and atomically replaces the target file so an
/// interrupted write never corrupts the audio file and open decoders stay safe.
/// Note: best-effort property preservation — follows symlinks and copies standard file
/// permissions, but hard links, extended ACLs, and original creation times are not preserved.
pub fn write_tags(path: &Path, patch: &TagPatch) -> Result<(), String> {
    // Follow symlinks so atomic replace never overwrites a symlink with a regular file.
    let target = if fs::symlink_metadata(path)
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(false)
    {
        fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
    } else {
        path.to_path_buf()
    };
    let parent = target
        .parent()
        .ok_or_else(|| "invalid file path".to_string())?;
    let fname = target
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("track");
    let seq = TAG_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = parent.join(format!("{fname}.beats_tag_tmp_{}_{}", std::process::id(), seq));
    fs::copy(&target, &tmp).map_err(|e| format!("create temp copy failed: {e}"))?;
    if let Ok(meta) = fs::metadata(&target) {
        let _ = fs::set_permissions(&tmp, meta.permissions());
    }
    if let Err(e) = write_tags_inner(&tmp, patch, true) {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    let mut last_err = None;
    for attempt in 0..5 {
        match fs::rename(&tmp, &target) {
            Ok(()) => {
                last_err = None;
                break;
            }
            Err(e) => {
                last_err = Some(e);
                if attempt < 4 {
                    std::thread::sleep(std::time::Duration::from_millis(50));
                }
            }
        }
    }
    if let Some(e) = last_err {
        let _ = fs::remove_file(&tmp);
        return Err(format!("replace audio file failed (file may be in use): {e}"));
    }
    Ok(())
}

/// Normalizes cover art to <=1000x1000 RGB8 JPEG so 10-20 MB raw images aren't embedded per track.
pub fn normalize_cover_art(raw: &[u8]) -> Result<Vec<u8>, String> {
    let img = image::load_from_memory(raw).map_err(|e| format!("decode image failed: {e}"))?;
    let resized = if img.width() > 1000 || img.height() > 1000 {
        img.resize(1000, 1000, image::imageops::FilterType::Lanczos3)
    } else {
        img
    };
    let rgb = image::DynamicImage::ImageRgb8(resized.to_rgb8());
    let mut cur = std::io::Cursor::new(Vec::new());
    rgb.write_to(&mut cur, image::ImageFormat::Jpeg)
        .map_err(|e| format!("encode jpeg failed: {e}"))?;
    Ok(cur.into_inner())
}

fn write_tags_inner(path: &Path, patch: &TagPatch, allow_flac_repair: bool) -> Result<(), String> {
    let mut tagged = open_tagged_relaxed(path, true)?;

    let tag_type = tagged.primary_tag_type();
    if tagged.primary_tag().is_none() {
        tagged.insert_tag(Tag::new(tag_type));
    }
    let tag = tagged
        .primary_tag_mut()
        .ok_or_else(|| "no writable tag".to_string())?;

    if let Some(ref v) = patch.title {
        if v.is_empty() {
            tag.remove_title();
        } else {
            tag.set_title(v.clone());
        }
    }
    if let Some(ref v) = patch.artist {
        if v.is_empty() {
            tag.remove_artist();
        } else {
            tag.set_artist(v.clone());
        }
    }
    if let Some(ref v) = patch.albumartist {
        if v.is_empty() {
            tag.remove_key(&ItemKey::AlbumArtist);
        } else {
            tag.insert_text(ItemKey::AlbumArtist, v.clone());
        }
    }
    if let Some(ref v) = patch.album {
        if v.is_empty() {
            tag.remove_album();
        } else {
            tag.set_album(v.clone());
        }
    }
    if let Some(ref v) = patch.genre {
        if v.is_empty() {
            tag.remove_genre();
        } else {
            tag.set_genre(v.clone());
        }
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
        if v.is_empty() {
            tag.remove_comment();
        } else {
            tag.set_comment(v.clone());
        }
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

    let save_detected = |tf: &TaggedFile| -> Result<(), String> {
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
            .map_err(|e| format!("open for write failed: {e}"))?;
        tf.save_to(&mut file, WriteOptions::default())
            .map_err(|e| format!("save tags failed: {e}"))
    };

    if let Err(first_err) = save_detected(&tagged) {
        let lower = first_err.to_ascii_lowercase();
        if lower.contains("timestamp") {
            if let Some(tag) = tagged.primary_tag_mut() {
                tag.remove_key(&ItemKey::RecordingDate);
                tag.remove_key(&ItemKey::ReleaseDate);
                tag.remove_key(&ItemKey::OriginalReleaseDate);
                if let Some(v) = patch.year {
                    if v > 0 {
                        tag.set_year(v as u32);
                    }
                }
            }
            save_detected(&tagged)?;
        } else if allow_flac_repair && lower.contains("flac") && lower.contains("marker") {
            if strip_prepended_id3v2_from_flac(path)? {
                return write_tags_inner(path, patch, false);
            }
            return Err(first_err);
        } else {
            return Err(first_err);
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
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"^(?:(\d{1,3})\s*[-._]\s*)?(?:(.+?)\s*-\s*)?(.+)$").unwrap());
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

/// Formats a safe Windows/POSIX filename stem from tags, stripping illegal/control chars,
/// avoiding reserved Windows device names, trimming trailing dots/spaces, and respecting `max_stem_chars`.
pub fn filename_from_tags_bounded(t: &Track, pattern: &str, max_stem_chars: usize) -> String {
    let clean = |s: &str| -> String {
        s.chars()
            .map(|c| match c {
                '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
                c if c.is_control() => '_',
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
    let raw = pattern
        .replace("%track%", &track_str)
        .replace("%artist%", &clean(&t.artist))
        .replace("%album%", &clean(&t.album))
        .replace("%title%", &clean(&t.title));
    // Sanitize any literal illegal characters and collapse stray separators from empty tokens
    // (e.g. "- Artist - Title" -> "Artist - Title", "01 -  - Title" -> "01 - Title").
    let sanitized = clean(&raw);
    let mut toks: Vec<&str> = Vec::new();
    for tok in sanitized.split_whitespace() {
        // drop a standalone "-" if it's first or directly follows another "-"
        if tok == "-" && matches!(toks.last(), None | Some(&"-")) {
            continue;
        }
        toks.push(tok);
    }
    while toks.last() == Some(&"-") {
        toks.pop();
    }
    let mut stem = toks
        .join(" ")
        .trim_end_matches(|c: char| c == ' ' || c == '.')
        .to_string();
    // Cap length to stay safely under Windows 260-char MAX_PATH
    let cap = max_stem_chars.max(16);
    if stem.chars().count() > cap {
        stem = stem
            .chars()
            .take(cap)
            .collect::<String>()
            .trim_end_matches(|c: char| c == ' ' || c == '.' || c == '-')
            .to_string();
    }
    let upper = stem.to_ascii_uppercase();
    if matches!(
        upper.as_str(),
        "CON" | "PRN" | "AUX" | "NUL"
            | "COM1" | "COM2" | "COM3" | "COM4" | "COM5" | "COM6" | "COM7" | "COM8" | "COM9"
            | "LPT1" | "LPT2" | "LPT3" | "LPT4" | "LPT5" | "LPT6" | "LPT7" | "LPT8" | "LPT9"
    ) {
        stem.push('_');
    }
    stem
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

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_track(track: i32, artist: &str, title: &str) -> Track {
        Track {
            track,
            artist: artist.into(),
            title: title.into(),
            ..Default::default()
        }
    }

    #[test]
    fn filename_from_tags_collapses_empty_tokens_and_preserves_dots() {
        let pat = "%track% - %artist% - %title%";
        // Missing middle field: "01 -  - Title"
        assert_eq!(
            filename_from_tags_bounded(&mk_track(1, "", "Title"), pat, 180),
            "01 - Title"
        );
        // Missing leading field: " - Artist - Title"
        assert_eq!(
            filename_from_tags_bounded(&mk_track(0, "Artist", "Title"), pat, 180),
            "Artist - Title"
        );
        // Missing trailing field: "01 - Artist - "
        assert_eq!(
            filename_from_tags_bounded(&mk_track(1, "Artist", ""), pat, 180),
            "01 - Artist"
        );
        // Internal dots preserved: "01 - R.E.M. - Title"
        assert_eq!(
            filename_from_tags_bounded(&mk_track(1, "R.E.M.", "Title"), pat, 180),
            "01 - R.E.M. - Title"
        );
        // Leading dots and internal hyphens preserved
        assert_eq!(
            filename_from_tags_bounded(&mk_track(0, "", "...Baby One More Time"), pat, 180),
            "...Baby One More Time"
        );
        assert_eq!(
            filename_from_tags_bounded(&mk_track(3, "Taylor Swift", "Anti-Hero"), pat, 180),
            "03 - Taylor Swift - Anti-Hero"
        );
    }
}

#[cfg(test)]
mod folder_art_tests {
    use super::find_folder_art;
    use std::fs;

    #[test]
    fn find_folder_art_matches_per_song_and_never_bleeds_other_song_art() {
        let base = std::env::temp_dir().join(format!(
            "beats_folder_art_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();

        let song_a = base.join("01 Bijuria.opus");
        let song_b = base.join("02 Ehsan Tera Hoga Mujh Par.opus");
        let song_c = base.join("03 Unmatched Track.opus");
        let art_a = base.join("Bijuria.jpg");
        let art_b = base.join("02 Ehsan Tera Hoga Mujh Par.png");
        fs::write(&song_a, b"").unwrap();
        fs::write(&song_b, b"").unwrap();
        fs::write(&song_c, b"").unwrap();
        fs::write(&art_a, b"jpg").unwrap();
        fs::write(&art_b, b"png").unwrap();

        let csv = "cover,folder,front,album,artwork";
        assert_eq!(find_folder_art(&song_a, csv), Some(art_a));
        assert_eq!(find_folder_art(&song_b, csv), Some(art_b));
        assert_eq!(find_folder_art(&song_c, csv), None);

        let cover = base.join("cover.jpg");
        fs::write(&cover, b"cover").unwrap();
        assert_eq!(find_folder_art(&song_c, csv), Some(cover));

        let _ = fs::remove_dir_all(&base);
    }
}
