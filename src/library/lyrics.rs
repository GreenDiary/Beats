//! Lyrics engine: .lrc sidecars, embedded tags, ranked multi-provider online fetch/search
//! (1. LRCLIB -> 2. Unison -> 3. NetEase Cloud Music), TTML-to-LRC conversion, and batch fetcher.
use crate::config::{cache_dir, APP_NAME, APP_REPO, APP_VERSION};
use crate::library::db::Track;
use crate::library::tags::{get_embedded_lyrics, write_tags, TagPatch};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::hash_map::DefaultHasher;
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, OnceLock};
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
    pub source_url: Option<String>,
    pub submitter_name: Option<String>,
    pub submitter_url: Option<String>,
}

impl Lyrics {
    pub fn is_empty(&self) -> bool {
        self.synced.is_empty() && self.plain.trim().is_empty()
    }

    pub fn is_synced(&self) -> bool {
        !self.synced.is_empty()
    }

    pub fn from_text(text: &str, source: &str) -> Self {
        let (clean_body, meta_source, source_url, submitter_name, submitter_url) =
            extract_attribution_headers(text);
        let final_source = meta_source.unwrap_or_else(|| source.to_string());
        let synced = parse_lrc(&clean_body);
        if !synced.is_empty() {
            Self {
                synced,
                plain: String::new(),
                source: final_source,
                source_url,
                submitter_name,
                submitter_url,
            }
        } else {
            Self {
                synced: Vec::new(),
                plain: clean_body.trim().to_string(),
                source: final_source,
                source_url,
                submitter_name,
                submitter_url,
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

/// Extract optional Beats/Unison attribution headers stored in LRC metadata tags
/// (`[re:Unison]`, `[unison_url:...]`, `[unison_by:...]`, `[unison_curator:...]`)
/// while returning the clean lyrics body for display or parsing.
fn extract_attribution_headers(
    text: &str,
) -> (
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
) {
    let mut meta_source = None;
    let mut source_url = None;
    let mut submitter_name = None;
    let mut submitter_url = None;
    let mut body_lines = Vec::new();

    for raw in text.trim_start_matches('\u{feff}').lines() {
        let trimmed = raw.trim();
        if let Some(val) = trimmed
            .strip_prefix("[re:")
            .and_then(|s| s.strip_suffix(']'))
        {
            let v = val.trim();
            if v.eq_ignore_ascii_case("unison") {
                meta_source = Some("Unison".to_string());
            }
            continue;
        }
        if let Some(val) = trimmed
            .strip_prefix("[unison_url:")
            .and_then(|s| s.strip_suffix(']'))
        {
            let v = val.trim();
            if !v.is_empty() {
                source_url = Some(v.to_string());
            }
            continue;
        }
        if let Some(val) = trimmed
            .strip_prefix("[unison_by:")
            .and_then(|s| s.strip_suffix(']'))
        {
            let v = val.trim();
            if !v.is_empty() {
                submitter_name = Some(v.to_string());
            }
            continue;
        }
        if let Some(val) = trimmed
            .strip_prefix("[unison_curator:")
            .and_then(|s| s.strip_suffix(']'))
        {
            let v = val.trim();
            if !v.is_empty() {
                submitter_url = Some(v.to_string());
            }
            continue;
        }
        body_lines.push(raw);
    }

    (
        body_lines.join("\n"),
        meta_source,
        source_url,
        submitter_name,
        submitter_url,
    )
}

pub fn parse_lrc(text: &str) -> Vec<LyricLine> {
    let text = text.trim_start_matches('\u{feff}');
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        Regex::new(r"[\[\u{ff3b}](\d{1,2}):(\d{2})(?:[.:](\d{1,3}))?[\]\u{ff3d}]").unwrap()
    });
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

/// Convert Unison / Apple-style TTML (`<p begin="00:01:23.450">...</p>`) into standard LRC.
pub fn ttml_to_lrc(ttml: &str) -> String {
    static RE_P: OnceLock<Regex> = OnceLock::new();
    static RE_BR: OnceLock<Regex> = OnceLock::new();
    static RE_TAG: OnceLock<Regex> = OnceLock::new();
    static RE_WS: OnceLock<Regex> = OnceLock::new();

    let re_p = RE_P.get_or_init(|| {
        Regex::new(r#"(?is)<p\b[^>]*\bbegin\s*=\s*"([^"]+)"[^>]*>(.*?)</p>"#).unwrap()
    });
    let re_br = RE_BR.get_or_init(|| Regex::new(r"(?i)<br\s*/?>").unwrap());
    let re_tag = RE_TAG.get_or_init(|| Regex::new(r"<[^>]+>").unwrap());
    let re_ws = RE_WS.get_or_init(|| Regex::new(r"\s+").unwrap());

    let mut out = Vec::new();
    for caps in re_p.captures_iter(ttml) {
        let Some(secs) = parse_ttml_time(&caps[1]) else {
            continue;
        };
        let with_br = re_br.replace_all(&caps[2], " ");
        let stripped = re_tag.replace_all(&with_br, "");
        let unescaped = stripped
            .replace("&amp;", "&")
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&quot;", "\"")
            .replace("&apos;", "'")
            .replace("&#39;", "'")
            .replace("&#x27;", "'");
        let line = re_ws.replace_all(unescaped.trim(), " ");
        if line.is_empty() {
            continue;
        }
        let total_cs = (secs.max(0.0) * 100.0).round() as u64;
        let mins = total_cs / 6000;
        let rem_cs = total_cs % 6000;
        let whole_sec = rem_cs / 100;
        let cs = rem_cs % 100;
        out.push(format!("[{mins:02}:{whole_sec:02}.{cs:02}]{line}"));
    }
    out.join("\n")
}

fn parse_ttml_time(raw: &str) -> Option<f64> {
    let s = raw.trim().trim_end_matches('s');
    let parts: Vec<&str> = s.split(':').collect();
    match parts.len() {
        1 => parts[0].parse::<f64>().ok(),
        2 => {
            let m = parts[0].parse::<f64>().ok()?;
            let sec = parts[1].parse::<f64>().ok()?;
            Some(m * 60.0 + sec)
        }
        3 => {
            let h = parts[0].parse::<f64>().ok()?;
            let m = parts[1].parse::<f64>().ok()?;
            let sec = parts[2].parse::<f64>().ok()?;
            Some(h * 3600.0 + m * 60.0 + sec)
        }
        _ => None,
    }
}

/// Extract a standard 11-character YouTube video ID from a track URL if present.
pub fn extract_youtube_video_id(url: &str) -> Option<String> {
    static RE_YT: OnceLock<Regex> = OnceLock::new();
    let re = RE_YT.get_or_init(|| {
        Regex::new(r"(?:v=|youtu\.be/|/embed/|/shorts/)([A-Za-z0-9_-]{11})").unwrap()
    });
    re.captures(url).map(|c| c[1].to_string())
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

/// Unified lyrics search hit across ranked providers (1. LRCLIB -> 2. Unison -> 3. NetEase).
#[derive(Debug, Clone)]
pub struct LyricsHit {
    pub provider: String,
    pub track_name: String,
    pub artist_name: String,
    pub album_name: Option<String>,
    pub duration: Option<f64>,
    pub synced_lyrics: Option<String>,
    pub plain_lyrics: Option<String>,
    pub source_url: Option<String>,
    pub submitter_name: Option<String>,
    pub submitter_url: Option<String>,
}

impl LyricsHit {
    pub fn is_synced(&self) -> bool {
        self.synced_lyrics
            .as_deref()
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false)
    }

    pub fn preview_text(&self) -> &str {
        self.synced_lyrics
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .or(self.plain_lyrics.as_deref().filter(|s| !s.trim().is_empty()))
            .unwrap_or("(empty)")
    }

    /// Formats lyrics text for saving/caching, preserving mandatory Unison attribution headers.
    pub fn text_for_save(&self) -> Option<String> {
        let body = self
            .synced_lyrics
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .or(self.plain_lyrics.as_deref().filter(|s| !s.trim().is_empty()))?;
        if self.provider == "Unison" {
            Some(wrap_unison_headers(
                body,
                self.source_url.as_deref(),
                self.submitter_name.as_deref(),
                self.submitter_url.as_deref(),
            ))
        } else {
            Some(body.to_string())
        }
    }

    fn provider_rank(&self) -> u8 {
        match self.provider.as_str() {
            "LRCLIB" => 0,
            "Unison" => 1,
            "NetEase" => 2,
            _ => 3,
        }
    }
}

fn wrap_unison_headers(
    body: &str,
    source_url: Option<&str>,
    submitter_name: Option<&str>,
    submitter_url: Option<&str>,
) -> String {
    let mut header = String::from("[re:Unison]\n");
    if let Some(u) = source_url {
        header.push_str(&format!("[unison_url:{u}]\n"));
    }
    if let Some(name) = submitter_name {
        header.push_str(&format!("[unison_by:{name}]\n"));
    }
    if let Some(u) = submitter_url {
        header.push_str(&format!("[unison_curator:{u}]\n"));
    }
    header.push_str(body);
    header
}

fn cache_path(t: &Track) -> PathBuf {
    let mut h = DefaultHasher::new();
    t.artist.to_ascii_lowercase().hash(&mut h);
    t.title.to_ascii_lowercase().hash(&mut h);
    cache_dir("lyrics").join(format!("{:016x}.lrc", h.finish()))
}

/// Shared keep-alive HTTP client (reuses TLS sessions & pools to minimize RAM/CPU churn).
fn http_client() -> Result<&'static reqwest::blocking::Client, String> {
    static CLIENT: OnceLock<Result<reqwest::blocking::Client, String>> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            reqwest::blocking::Client::builder()
                .timeout(Duration::from_secs(7))
                .pool_max_idle_per_host(2)
                .user_agent(format!("{APP_NAME}/{APP_VERSION} ({APP_REPO})"))
                .build()
                .map_err(|e| e.to_string())
        })
        .as_ref()
        .map_err(|e| e.clone())
}

/// Clean YouTube/streaming noise while preserving all Unicode regional scripts (Bengali, Hindi, Urdu, Tamil, etc.).
fn clean_meta_for_lyrics(s: &str) -> String {
    static RE_BRACKETS: OnceLock<Regex> = OnceLock::new();
    let re_brackets = RE_BRACKETS.get_or_init(|| {
        Regex::new(r"(?i)[(\[{][^)\]}]*(?:official|video|audio|lyric|lyrical|full|song|hd|4k|status|feat\.?|ft\.?|from|ost|original|motion|picture|soundtrack|slowed|reverb)[^)\]}]*[)\]}]").unwrap()
    });
    let s = re_brackets.replace_all(s, " ");
    let first = s.split('|').next().unwrap_or(&s);
    static RE_WS: OnceLock<Regex> = OnceLock::new();
    let re_ws = RE_WS.get_or_init(|| Regex::new(r"\s+").unwrap());
    re_ws.replace_all(first.trim(), " ").to_string()
}

fn pick_best_hit(hits: Vec<LrcLibHit>, target_dur: f64) -> (Option<String>, Option<String>) {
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
    (best_synced.map(|(_, t)| t), best_plain.map(|(_, t)| t))
}

fn lrclib_hit_to_unified(h: LrcLibHit) -> Option<LyricsHit> {
    let synced = h.synced_lyrics.filter(|s| !s.trim().is_empty());
    let plain = h.plain_lyrics.filter(|s| !s.trim().is_empty());
    if synced.is_none() && plain.is_none() {
        return None;
    }
    Some(LyricsHit {
        provider: "LRCLIB".to_string(),
        track_name: h.track_name.unwrap_or_else(|| "Unknown".to_string()),
        artist_name: h.artist_name.unwrap_or_default(),
        album_name: h.album_name,
        duration: h.duration,
        synced_lyrics: synced,
        plain_lyrics: plain,
        source_url: None,
        submitter_name: None,
        submitter_url: None,
    })
}

fn parse_unison_item(item: &Value) -> Option<LyricsHit> {
    let raw_lyrics = item.get("lyrics")?.as_str()?.trim();
    if raw_lyrics.is_empty() {
        return None;
    }
    let format = item
        .get("format")
        .and_then(|v| v.as_str())
        .unwrap_or("lrc");
    let normalized = if format.eq_ignore_ascii_case("ttml") {
        let converted = ttml_to_lrc(raw_lyrics);
        if converted.is_empty() {
            return None;
        }
        converted
    } else {
        raw_lyrics.to_string()
    };

    let has_sync = !parse_lrc(&normalized).is_empty();
    let video_id = item
        .get("videoId")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty());
    let source_url = video_id.map(|v| format!("https://unison.betterlyrics.org/song/{v}"));

    let submitter = item.get("submitter");
    let submitter_name = submitter
        .and_then(|s| s.get("displayName"))
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.to_string());
    let submitter_url = submitter
        .and_then(|s| s.get("keyId"))
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .map(|k| format!("https://unison.betterlyrics.org/curator/{k}"));

    Some(LyricsHit {
        provider: "Unison".to_string(),
        track_name: item
            .get("song")
            .and_then(|v| v.as_str())
            .unwrap_or("Unknown")
            .to_string(),
        artist_name: item
            .get("artist")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        album_name: item
            .get("album")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
        duration: item.get("duration").and_then(|v| v.as_f64()),
        synced_lyrics: if has_sync { Some(normalized.clone()) } else { None },
        plain_lyrics: if has_sync { None } else { Some(normalized) },
        source_url,
        submitter_name,
        submitter_url,
    })
}

/// Provider 2: Unison direct lookup by YouTube videoId or song + artist.
fn unison_fetch_hit(
    video_id: Option<&str>,
    title: &str,
    artist: &str,
    duration: f64,
) -> Option<LyricsHit> {
    let client = http_client().ok()?;
    let url = if let Some(vid) = video_id {
        format!(
            "https://unison.betterlyrics.org/lyrics?v={}",
            urlencoding::encode(vid)
        )
    } else if !title.trim().is_empty() && !artist.trim().is_empty() {
        let mut u = format!(
            "https://unison.betterlyrics.org/lyrics?song={}&artist={}",
            urlencoding::encode(title.trim()),
            urlencoding::encode(artist.trim())
        );
        if duration > 1.0 {
            u.push_str(&format!("&duration={}", duration.round() as i64));
        }
        u
    } else {
        return None;
    };

    let resp = client.get(&url).send().ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let val: Value = resp.json().ok()?;
    if !val.get("success").and_then(|v| v.as_bool()).unwrap_or(false) {
        return None;
    }
    parse_unison_item(val.get("data")?)
}

/// Provider 2: Unison search endpoint (`GET /lyrics/search?q=...`).
fn unison_search(query: &str, video_id: Option<&str>) -> Vec<LyricsHit> {
    let mut out = Vec::new();
    if let Some(hit) = unison_fetch_hit(video_id, "", "", 0.0) {
        out.push(hit);
    }
    let Ok(client) = http_client() else {
        return out;
    };
    let q = query.trim();
    if q.is_empty() {
        return out;
    }
    let url = format!(
        "https://unison.betterlyrics.org/lyrics/search?q={}",
        urlencoding::encode(q)
    );
    let Ok(resp) = client.get(&url).send() else {
        return out;
    };
    if !resp.status().is_success() {
        return out;
    }
    let Ok(val) = resp.json::<Value>() else {
        return out;
    };
    let arr = val
        .get("data")
        .and_then(|d| d.as_array().or_else(|| d.get("results").and_then(|r| r.as_array())));
    if let Some(items) = arr {
        for item in items.iter().take(6) {
            if let Some(hit) = parse_unison_item(item) {
                if !out.iter().any(|existing| {
                    existing.source_url.is_some() && existing.source_url == hit.source_url
                }) {
                    out.push(hit);
                }
            }
        }
    }
    out
}

/// Provider 3: NetEase Cloud Music search + LRC fetch (free, keyless, strong regional/Bollywood/CJK coverage).
fn netease_fetch_lyric_by_id(song_id: i64) -> Option<String> {
    let client = http_client().ok()?;
    let url = format!("https://music.163.com/api/song/lyric?id={song_id}&lv=1&kv=1&tv=-1");
    let resp = client
        .get(&url)
        .header("Referer", "https://music.163.com/")
        .send()
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let val: Value = resp.json().ok()?;
    if val.get("nolyric").and_then(|v| v.as_bool()) == Some(true)
        || val.get("uncollected").and_then(|v| v.as_bool()) == Some(true)
    {
        return None;
    }
    let lrc = val
        .get("lrc")
        .and_then(|l| l.get("lyric"))
        .and_then(|v| v.as_str())?
        .trim();
    if lrc.is_empty() || (lrc.lines().count() <= 2 && lrc.contains("纯音乐")) {
        None
    } else {
        Some(lrc.to_string())
    }
}

fn netease_search_songs(query: &str, limit: usize) -> Vec<(i64, String, String, Option<String>, Option<f64>)> {
    let Ok(client) = http_client() else {
        return Vec::new();
    };
    let q = query.trim();
    if q.is_empty() {
        return Vec::new();
    }
    let url = format!(
        "https://music.163.com/api/search/get?s={}&type=1&limit={limit}",
        urlencoding::encode(q)
    );
    let Ok(resp) = client
        .get(&url)
        .header("Referer", "https://music.163.com/")
        .send()
    else {
        return Vec::new();
    };
    if !resp.status().is_success() {
        return Vec::new();
    }
    let Ok(val) = resp.json::<Value>() else {
        return Vec::new();
    };
    let Some(songs) = val
        .get("result")
        .and_then(|r| r.get("songs"))
        .and_then(|s| s.as_array())
    else {
        return Vec::new();
    };

    let mut out = Vec::new();
    for s in songs {
        let Some(id) = s.get("id").and_then(|v| v.as_i64()) else {
            continue;
        };
        let name = s
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("Unknown")
            .to_string();
        let artist = s
            .get("artists")
            .and_then(|a| a.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|x| x.get("name").and_then(|n| n.as_str()))
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_default();
        let album = s
            .get("album")
            .and_then(|a| a.get("name"))
            .and_then(|v| v.as_str())
            .map(|x| x.to_string());
        let dur_sec = s.get("duration").and_then(|v| v.as_f64()).map(|ms| ms / 1000.0);
        out.push((id, name, artist, album, dur_sec));
    }
    out
}

fn netease_fetch_best(query: &str, target_dur: f64) -> Option<LyricsHit> {
    let mut songs = netease_search_songs(query, 5);
    if target_dur > 1.0 {
        songs.sort_by(|a, b| {
            let da = a.4.map(|d| (d - target_dur).abs()).unwrap_or(999.0);
            let db = b.4.map(|d| (d - target_dur).abs()).unwrap_or(999.0);
            da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
        });
    }
    let mut best_plain = None;
    for (id, name, artist, album, dur) in songs.into_iter().take(3) {
        if let Some(lrc) = netease_fetch_lyric_by_id(id) {
            let has_sync = !parse_lrc(&lrc).is_empty();
            let hit = LyricsHit {
                provider: "NetEase".to_string(),
                track_name: name,
                artist_name: artist,
                album_name: album,
                duration: dur,
                synced_lyrics: if has_sync { Some(lrc.clone()) } else { None },
                plain_lyrics: if has_sync { None } else { Some(lrc) },
                source_url: None,
                submitter_name: None,
                submitter_url: None,
            };
            if has_sync {
                return Some(hit);
            }
            if best_plain.is_none() {
                best_plain = Some(hit);
            }
        }
    }
    best_plain
}

fn netease_search(query: &str) -> Vec<LyricsHit> {
    let mut out = Vec::new();
    for (id, name, artist, album, dur) in netease_search_songs(query, 5) {
        if let Some(lrc) = netease_fetch_lyric_by_id(id) {
            let has_sync = !parse_lrc(&lrc).is_empty();
            out.push(LyricsHit {
                provider: "NetEase".to_string(),
                track_name: name,
                artist_name: artist,
                album_name: album,
                duration: dur,
                synced_lyrics: if has_sync { Some(lrc.clone()) } else { None },
                plain_lyrics: if has_sync { None } else { Some(lrc) },
                source_url: None,
                submitter_name: None,
                submitter_url: None,
            });
        }
    }
    out
}

/// Ranked cascading auto-fetch: 1. LRCLIB -> 2. Unison -> 3. NetEase Cloud Music.
/// Stops immediately once a synced match is found; falls back to best plain lyrics if none synced.
pub fn fetch_online_lyrics_result(t: &Track) -> Result<Option<(String, String)>, String> {
    let client = http_client()?;
    let clean_title = clean_meta_for_lyrics(&t.title);
    let clean_artist = clean_meta_for_lyrics(&t.artist);
    let primary_artist = clean_artist
        .split(&[',', '&', '×'][..])
        .next()
        .unwrap_or(&clean_artist)
        .trim()
        .to_string();
    let mut best_plain: Option<(String, String)> = None;

    // --- Provider 1: LRCLIB ---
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
    // Short-circuit immediately on DNS/offline error; cascade to Unison/NetEase on single-host timeout.
    match client.get(&url).send() {
        Ok(resp) if resp.status().is_success() => {
            if let Ok(hit) = resp.json::<LrcLibHit>() {
                if let Some(s) = hit.synced_lyrics.filter(|s| !s.trim().is_empty()) {
                    return Ok(Some((s, "LRCLIB".to_string())));
                }
                if let Some(p) = hit.plain_lyrics.filter(|s| !s.trim().is_empty()) {
                    best_plain = Some((p, "LRCLIB".to_string()));
                }
            }
        }
        Ok(_) => {}
        Err(e) => {
            let es = e.to_string();
            if is_likely_offline_err(&es) {
                return Err(es);
            }
        }
    }

    if let Ok(hits) = lrclib_search("", &primary_artist, &clean_title) {
        let (synced, plain) = pick_best_hit(hits, t.duration);
        if let Some(s) = synced {
            return Ok(Some((s, "LRCLIB".to_string())));
        }
        if best_plain.is_none() {
            if let Some(p) = plain {
                best_plain = Some((p, "LRCLIB".to_string()));
            }
        }
    }

    let fuzzy = if primary_artist.is_empty() {
        clean_title.clone()
    } else {
        format!("{clean_title} {primary_artist}")
    };
    if let Ok(hits) = lrclib_search(&fuzzy, "", "") {
        let (synced, plain) = pick_best_hit(hits, t.duration);
        if let Some(s) = synced {
            return Ok(Some((s, "LRCLIB".to_string())));
        }
        if best_plain.is_none() {
            if let Some(p) = plain {
                best_plain = Some((p, "LRCLIB".to_string()));
            }
        }
    }

    if !clean_title.is_empty() && clean_title != fuzzy {
        if let Ok(hits) = lrclib_search(&clean_title, "", "") {
            let (synced, plain) = pick_best_hit(hits, t.duration);
            if let Some(s) = synced {
                return Ok(Some((s, "LRCLIB".to_string())));
            }
            if best_plain.is_none() {
                if let Some(p) = plain {
                    best_plain = Some((p, "LRCLIB".to_string()));
                }
            }
        }
    }

    // --- Provider 2: Unison (community-curated synced lyrics; videoId preferred, else song + artist) ---
    let yt_vid = t.url.as_deref().and_then(extract_youtube_video_id);
    let unison_hit = unison_fetch_hit(yt_vid.as_deref(), &clean_title, &primary_artist, t.duration)
        .or_else(|| {
            if yt_vid.is_some() {
                unison_fetch_hit(None, &clean_title, &primary_artist, t.duration)
            } else {
                None
            }
        });
    if let Some(hit) = unison_hit {
        if hit.is_synced() {
            if let Some(saved) = hit.text_for_save() {
                return Ok(Some((saved, "Unison".to_string())));
            }
        } else if best_plain.is_none() {
            if let Some(saved) = hit.text_for_save() {
                best_plain = Some((saved, "Unison".to_string()));
            }
        }
    }

    // --- Provider 3: NetEase Cloud Music (strong Bollywood/Hindi/Urdu/CJK/international synced fallback) ---
    if let Some(hit) = netease_fetch_best(&fuzzy, t.duration) {
        if hit.is_synced() {
            if let Some(saved) = hit.text_for_save() {
                return Ok(Some((saved, "NetEase".to_string())));
            }
        } else if best_plain.is_none() {
            if let Some(saved) = hit.text_for_save() {
                best_plain = Some((saved, "NetEase".to_string()));
            }
        }
    }

    Ok(best_plain)
}

/// Backward-compatible wrapper (used by Tag Editor & batch fetcher) backed by the
/// ranked 3-provider cascade (1. LRCLIB -> 2. Unison -> 3. NetEase).
pub fn lrclib_fetch_result(t: &Track) -> Result<Option<String>, String> {
    fetch_online_lyrics_result(t).map(|opt| opt.map(|(txt, _)| txt))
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

/// Ranked multi-provider online search for the Search Lyrics modal:
/// 1. LRCLIB -> 2. Unison -> 3. NetEase Cloud Music.
/// Short-circuits on offline/network error, ranks synced hits before plain, then by provider rank.
fn is_likely_offline_err(err: &str) -> bool {
    let l = err.to_ascii_lowercase();
    l.contains("dns")
        || l.contains("failed to lookup")
        || l.contains("no such host")
        || l.contains("network is unreachable")
        || l.contains("error sending request")
}

pub fn search_online_lyrics(query: &str, video_id: Option<&str>) -> Result<Vec<LyricsHit>, String> {
    let mut combined: Vec<LyricsHit> = Vec::new();
    let mut first_err: Option<String> = None;

    // 1. LRCLIB (short-circuit immediately on offline/DNS error; cascade on single-host hiccup)
    match lrclib_search(query, "", "") {
        Ok(lrclib_hits) => {
            for h in lrclib_hits.into_iter().take(12) {
                if let Some(u) = lrclib_hit_to_unified(h) {
                    combined.push(u);
                }
            }
        }
        Err(e) => {
            if is_likely_offline_err(&e) {
                return Err(e);
            }
            first_err = Some(e);
        }
    }

    // 2. Unison
    for h in unison_search(query, video_id) {
        combined.push(h);
    }

    // 3. NetEase Cloud Music
    for h in netease_search(query) {
        combined.push(h);
    }

    if combined.is_empty() {
        if let Some(e) = first_err {
            return Err(e);
        }
    }

    // Rank best-to-least-good: Synced first, then provider rank (LRCLIB -> Unison -> NetEase)
    combined.sort_by_key(|h| (!h.is_synced(), h.provider_rank()));
    Ok(combined)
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
    // 4. Online ranked cascade (LRCLIB -> Unison -> NetEase)
    if allow_online {
        match fetch_online_lyrics_result(t) {
            Ok(Some((online, provider))) => {
                let _ = fs::write(cache_path(t), &online);
                return (Lyrics::from_text(&online, &provider), false);
            }
            Ok(None) => return (Lyrics::default(), false),
            Err(_) => return (Lyrics::default(), true),
        }
    }
    (Lyrics::default(), false)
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

    #[test]
    fn converts_ttml_to_lrc() {
        let ttml = r#"<tt><body><div><p begin="00:01:05.250" end="00:01:09.000"><span>Hel</span><span>lo</span> &amp; <span>world</span></p></div></body></tt>"#;
        let lrc = ttml_to_lrc(ttml);
        assert_eq!(lrc, "[01:05.25]Hello & world");
    }

    #[test]
    fn extracts_unison_attribution_headers() {
        let raw = "[re:Unison]\n[unison_url:https://unison.betterlyrics.org/song/abc12345678]\n[unison_by:boidu]\n[unison_curator:https://unison.betterlyrics.org/curator/k1]\n[00:10.00]Line one";
        let lyr = Lyrics::from_text(raw, "cached");
        assert_eq!(lyr.source, "Unison");
        assert_eq!(
            lyr.source_url.as_deref(),
            Some("https://unison.betterlyrics.org/song/abc12345678")
        );
        assert_eq!(lyr.submitter_name.as_deref(), Some("boidu"));
        assert_eq!(lyr.synced.len(), 1);
    }

    #[test]
    fn extracts_youtube_video_id() {
        assert_eq!(
            extract_youtube_video_id("https://www.youtube.com/watch?v=Ugr4KKK_SqY&t=5s").as_deref(),
            Some("Ugr4KKK_SqY")
        );
        assert_eq!(
            extract_youtube_video_id("https://youtu.be/Ugr4KKK_SqY").as_deref(),
            Some("Ugr4KKK_SqY")
        );
    }
}
