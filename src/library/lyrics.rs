//! Lyrics engine: .lrc sidecars, embedded tags, LRCLIB online fetch/search, and batch fetcher.
use crate::config::{cache_dir, APP_NAME, APP_REPO, APP_VERSION};
use crate::library::db::Track;
use crate::library::tags::{get_embedded_lyrics, write_tags, TagPatch};
use regex::Regex;
use std::sync::OnceLock;
use serde::{Deserialize, Serialize};
use std::collections::hash_map::DefaultHasher;
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

#[derive(Debug, Clone, Default)]
pub struct LyricLine {
    pub time: f64,
    pub text: String,
}

#[derive(Debug, Clone, Default)]
pub struct Lyrics {
    pub synced: Vec<LyricLine>,
    pub plain: String,
    pub source: String,
}

impl Lyrics {
    pub fn is_empty(&self) -> bool {
        self.synced.is_empty() && self.plain.trim().is_empty()
    }

    pub fn is_synced(&self) -> bool {
        !self.synced.is_empty()
    }

    pub fn from_text(text: &str, source: &str) -> Self {
        let synced = parse_lrc(text);
        if !synced.is_empty() {
            Self {
                synced,
                plain: String::new(),
                source: source.to_string(),
            }
        } else {
            Self {
                synced: Vec::new(),
                plain: text.trim().to_string(),
                source: source.to_string(),
            }
        }
    }

    pub fn active_index(&self, pos_sec: f64) -> Option<usize> {
        if self.synced.is_empty() {
            return None;
        }
        let mut idx = None;
        for (i, line) in self.synced.iter().enumerate() {
            if line.time <= pos_sec + 0.05 {
                idx = Some(i);
            } else {
                break;
            }
        }
        idx
    }
}

pub fn parse_lrc(text: &str) -> Vec<LyricLine> {
    let text = text.trim_start_matches('\u{feff}');
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"[\[\u{ff3b}](\d{1,2}):(\d{2})(?:[.:](\d{1,3}))?[\]\u{ff3d}]").unwrap());
    let mut lines = Vec::new();
    for raw in text.lines() {
        let mut stamps = Vec::new();
        for caps in re.captures_iter(raw) {
            let min: f64 = caps[1].parse().unwrap_or(0.0);
            let sec: f64 = caps[2].parse().unwrap_or(0.0);
            let frac_str = caps.get(3).map(|m| m.as_str()).unwrap_or("0");
            let frac: f64 = match frac_str.len() {
                1 => frac_str.parse::<f64>().unwrap_or(0.0) / 10.0,
                2 => frac_str.parse::<f64>().unwrap_or(0.0) / 100.0,
                3 => frac_str.parse::<f64>().unwrap_or(0.0) / 1000.0,
                _ => 0.0,
            };
            stamps.push(min * 60.0 + sec + frac);
        }
        if !stamps.is_empty() {
            let clean = re.replace_all(raw, "").trim().to_string();
            for t in stamps {
                lines.push(LyricLine {
                    time: t,
                    text: clean.clone(),
                });
            }
        }
    }
    lines.sort_by(|a, b| a.time.partial_cmp(&b.time).unwrap_or(std::cmp::Ordering::Equal));
    lines
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LrcLibHit {
    pub id: Option<i64>,
    #[serde(rename = "trackName")]
    pub track_name: Option<String>,
    #[serde(rename = "artistName")]
    pub artist_name: Option<String>,
    #[serde(rename = "albumName")]
    pub album_name: Option<String>,
    pub duration: Option<f64>,
    #[serde(rename = "syncedLyrics")]
    pub synced_lyrics: Option<String>,
    #[serde(rename = "plainLyrics")]
    pub plain_lyrics: Option<String>,
}

fn cache_path(t: &Track) -> PathBuf {
    let mut h = DefaultHasher::new();
    t.artist.to_ascii_lowercase().hash(&mut h);
    t.title.to_ascii_lowercase().hash(&mut h);
    cache_dir("lyrics").join(format!("{:016x}.lrc", h.finish()))
}

fn http_client() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(10))
        .user_agent(format!("{APP_NAME}/{APP_VERSION} ({APP_REPO})"))
        .build()
        .map_err(|e| e.to_string())
}

/// Clean YouTube/streaming noise while preserving all Unicode regional scripts (Bengali, Hindi, Tamil, etc.).
fn clean_meta_for_lyrics(s: &str) -> String {
    static RE_BRACKETS: OnceLock<Regex> = OnceLock::new();
    let re_brackets = RE_BRACKETS.get_or_init(|| Regex::new(r"(?i)[(\[{][^)\]}]*(?:official|video|audio|lyric|lyrical|full|song|hd|4k|status|feat\.?|ft\.?|from|ost|original|motion|picture|soundtrack|slowed|reverb)[^)\]}]*[)\]}]").unwrap());
    let s = re_brackets.replace_all(s, " ");
    let first = s.split('|').next().unwrap_or(&s);
    static RE_WS: OnceLock<Regex> = OnceLock::new();
    let re_ws = RE_WS.get_or_init(|| Regex::new(r"\s+").unwrap());
    re_ws.replace_all(first.trim(), " ").to_string()
}

fn pick_best_hit(hits: Vec<LrcLibHit>, target_dur: f64) -> Option<String> {
    let mut best_synced: Option<(f64, String)> = None;
    let mut best_plain: Option<(f64, String)> = None;
    for h in hits {
        let diff = match (h.duration, target_dur > 1.0) {
            (Some(d), true) => (d - target_dur).abs(),
            _ => 999.0,
        };
        if let Some(s) = h.synced_lyrics.filter(|s| !s.trim().is_empty()) {
            if best_synced.as_ref().map(|(bd, _)| diff < *bd).unwrap_or(true) {
                best_synced = Some((diff, s));
            }
        } else if let Some(p) = h.plain_lyrics.filter(|s| !s.trim().is_empty()) {
            if best_plain.as_ref().map(|(bd, _)| diff < *bd).unwrap_or(true) {
                best_plain = Some((diff, p));
            }
        }
    }
    best_synced.or(best_plain).map(|(_, txt)| txt)
}

pub fn lrclib_fetch_result(t: &Track) -> Result<Option<String>, String> {
    let client = http_client()?;
    let clean_title = clean_meta_for_lyrics(&t.title);
    let clean_artist = clean_meta_for_lyrics(&t.artist);
    let primary_artist = clean_artist
        .split(&[',', '&', '×'][..])
        .next()
        .unwrap_or(&clean_artist)
        .trim()
        .to_string();

    // 1. Exact /api/get — short-circuit immediately on transport/DNS/timeout error instead of 4x serial hangs
    let mut url = format!(
        "https://lrclib.net/api/get?track_name={}&artist_name={}",
        urlencoding::encode(&t.title),
        urlencoding::encode(&t.artist)
    );
    if !t.album.is_empty() {
        url.push_str(&format!("&album_name={}", urlencoding::encode(&t.album)));
    }
    if t.duration > 1.0 {
        url.push_str(&format!("&duration={}", t.duration.round() as i64));
    }
    let resp = client.get(&url).send().map_err(|e| e.to_string())?;
    if resp.status().is_success() {
        if let Ok(hit) = resp.json::<LrcLibHit>() {
            if let Some(s) = hit.synced_lyrics.filter(|s| !s.trim().is_empty()) {
                return Ok(Some(s));
            }
            if let Some(p) = hit.plain_lyrics.filter(|s| !s.trim().is_empty()) {
                return Ok(Some(p));
            }
        }
    }

    // 2. Structured search with cleaned title & primary artist (preserves Bengali/Hindi/Indic Unicode)
    let hits = lrclib_search("", &primary_artist, &clean_title)?;
    if let Some(found) = pick_best_hit(hits, t.duration) {
        return Ok(Some(found));
    }

    // 3. Broad fuzzy ?q= search (handles regional transliterations & streaming titles like "Title - Artist")
    let fuzzy = if primary_artist.is_empty() {
        clean_title.clone()
    } else {
        format!("{clean_title} {primary_artist}")
    };
    let hits = lrclib_search(&fuzzy, "", "")?;
    if let Some(found) = pick_best_hit(hits, t.duration) {
        return Ok(Some(found));
    }

    // 4. Title-only fallback when streaming title already includes artist or differs from tag
    if !clean_title.is_empty() && clean_title != fuzzy {
        let hits = lrclib_search(&clean_title, "", "")?;
        if let Some(found) = pick_best_hit(hits, t.duration) {
            return Ok(Some(found));
        }
    }
    Ok(None)
}

pub fn lrclib_fetch(t: &Track) -> Option<String> {
    lrclib_fetch_result(t).ok().flatten()
}

pub fn lrclib_search(query: &str, artist: &str, title: &str) -> Result<Vec<LrcLibHit>, String> {
    let client = http_client()?;
    let mut parts = Vec::new();
    if !query.trim().is_empty() {
        parts.push(format!("q={}", urlencoding::encode(query.trim())));
    }
    if !title.trim().is_empty() {
        parts.push(format!("track_name={}", urlencoding::encode(title.trim())));
    }
    if !artist.trim().is_empty() {
        parts.push(format!("artist_name={}", urlencoding::encode(artist.trim())));
    }
    let url = format!("https://lrclib.net/api/search?{}", parts.join("&"));
    let resp = client.get(&url).send().map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Ok(Vec::new());
    }
    resp.json::<Vec<LrcLibHit>>().map_err(|e| e.to_string())
}

pub fn save_lyrics(t: &Track, text: &str, mode: &str) -> Result<String, String> {
    let _ = fs::write(cache_path(t), text);
    if t.source == "local" && !t.path.is_empty() {
        let p = Path::new(&t.path);
        match mode {
            "embed" => {
                write_tags(
                    p,
                    &TagPatch {
                        lyrics: Some(text.to_string()),
                        ..Default::default()
                    },
                )?;
                return Ok("embedded tag".into());
            }
            "cache" => return Ok("Beats cache".into()),
            _ => {
                // "lrc" default: sidecar .lrc for synced, embedded for plain
                if !parse_lrc(text).is_empty() {
                    let lrc = p.with_extension("lrc");
                    fs::write(&lrc, text).map_err(|e| format!("write .lrc failed: {e}"))?;
                    return Ok(lrc
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or(".lrc")
                        .to_string());
                } else {
                    let _ = write_tags(
                        p,
                        &TagPatch {
                            lyrics: Some(text.to_string()),
                            ..Default::default()
                        },
                    );
                    return Ok("embedded tag".into());
                }
            }
        }
    }
    Ok("Beats cache".into())
}

pub fn has_offline_lyrics(t: &Track) -> bool {
    if t.source == "local" && !t.path.is_empty() {
        let p = Path::new(&t.path);
        if p.with_extension("lrc").exists() {
            return true;
        }
        if get_embedded_lyrics(p).is_some() {
            return true;
        }
    }
    cache_path(t).exists()
}

pub fn load_lyrics_with_status(t: &Track, allow_online: bool) -> (Lyrics, bool) {
    // 1. Sidecar .lrc
    if t.source == "local" && !t.path.is_empty() {
        let p = Path::new(&t.path);
        let lrc = p.with_extension("lrc");
        if let Ok(text) = fs::read_to_string(&lrc) {
            if !text.trim().is_empty() {
                return (Lyrics::from_text(&text, ".lrc sidecar"), false);
            }
        }
        // 2. Embedded tag
        if let Some(emb) = get_embedded_lyrics(p) {
            return (Lyrics::from_text(&emb, "embedded tag"), false);
        }
    }
    // 3. Local cache
    if let Ok(cached) = fs::read_to_string(cache_path(t)) {
        if !cached.trim().is_empty() {
            return (Lyrics::from_text(&cached, "cached"), false);
        }
    }
    // 4. Online LRCLIB
    if allow_online {
        match lrclib_fetch_result(t) {
            Ok(Some(online)) => {
                let _ = fs::write(cache_path(t), &online);
                return (Lyrics::from_text(&online, "LRCLIB"), false);
            }
            Ok(None) => return (Lyrics::default(), false),
            Err(_) => return (Lyrics::default(), true),
        }
    }
    (Lyrics::default(), false)
}

#[allow(dead_code)]
pub fn load_lyrics(t: &Track, allow_online: bool) -> Lyrics {
    load_lyrics_with_status(t, allow_online).0
}

#[derive(Debug, Clone)]
pub enum BatchLyricsEvent {
    Progress {
        done: usize,
        total: usize,
        found: usize,
        current: String,
    },
    Finished {
        found: usize,
        total: usize,
        skipped: usize,
        cancelled: bool,
    },
}

pub struct LyricsBatchRunner {
    running: Arc<AtomicBool>,
    cancel: Arc<AtomicBool>,
    tx: Sender<BatchLyricsEvent>,
    rx: Receiver<BatchLyricsEvent>,
}

impl LyricsBatchRunner {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            running: Arc::new(AtomicBool::new(false)),
            cancel: Arc::new(AtomicBool::new(false)),
            tx,
            rx,
        }
    }

    #[allow(dead_code)]
    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::Relaxed)
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    pub fn poll(&self) -> Vec<BatchLyricsEvent> {
        let mut out = Vec::new();
        while let Ok(ev) = self.rx.try_recv() {
            out.push(ev);
        }
        out
    }

    pub fn start(&self, tracks: Vec<Track>, mode: String, only_missing: bool) {
        if self.running.swap(true, Ordering::SeqCst) {
            return;
        }
        self.cancel.store(false, Ordering::Relaxed);
        let running = Arc::clone(&self.running);
        let cancel = Arc::clone(&self.cancel);
        let tx = self.tx.clone();

        thread::Builder::new()
            .name("beats-lyrics-batch".into())
            .spawn(move || {
                let total = tracks.len();
                let mut found = 0usize;
                let mut skipped = 0usize;
                let mut cancelled = false;

                for (i, t) in tracks.into_iter().enumerate() {
                    if cancel.load(Ordering::Relaxed) {
                        cancelled = true;
                        break;
                    }
                    let _ = tx.send(BatchLyricsEvent::Progress {
                        done: i,
                        total,
                        found,
                        current: format!("{} — {}", t.artist, t.title),
                    });
                    if only_missing && has_offline_lyrics(&t) {
                        skipped += 1;
                        continue;
                    }
                    if let Some(text) = lrclib_fetch(&t) {
                        if save_lyrics(&t, &text, &mode).is_ok() {
                            found += 1;
                        }
                    }
                    thread::sleep(Duration::from_millis(120));
                }

                running.store(false, Ordering::SeqCst);
                let _ = tx.send(BatchLyricsEvent::Finished {
                    found,
                    total,
                    skipped,
                    cancelled,
                });
            })
            .ok();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_lrc_timestamps() {
        let lines = parse_lrc("[00:12.50]First line\n[01:02.00][01:05.25]Chorus\n");
        assert_eq!(lines.len(), 3);
        assert!((lines[0].time - 12.5).abs() < 1e-3);
        assert_eq!(lines[0].text, "First line");
        assert!((lines[2].time - 65.25).abs() < 1e-3);
    }
}
