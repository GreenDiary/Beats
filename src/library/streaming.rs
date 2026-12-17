//! Streaming & playlist import: external yt-dlp CLI (+ in-app downloader) + pure-Rust Spotify embed/API.
use crate::audio::decoder::find_binary;
use crate::config::{bin_dir, Settings};
use regex::Regex;
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use std::thread;
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct StreamItem {
    pub id: String,
    pub source: String, // "youtube" | "spotify"
    pub url: Option<String>,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration: f64,
    pub thumb: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ImportedCollection {
    pub name: String,
    pub origin: String,
    pub link: String,
    pub thumb: Option<String>,
    pub tracks: Vec<StreamItem>,
}

pub fn ytdlp_path() -> Option<String> {
    find_binary("yt-dlp")
}

pub const YTDLP_OFFICIAL_URL: &str = "https://github.com/yt-dlp/yt-dlp/releases/latest";
pub const FFMPEG_OFFICIAL_URL: &str = "https://ffmpeg.org/download.html#build-windows";
pub const DENO_OFFICIAL_URL: &str = "https://deno.com/";

pub fn ffmpeg_path() -> Option<String> {
    find_binary("ffmpeg")
}

/// Detect a supported JavaScript runtime for yt-dlp's YouTube EJS challenge solver.
/// Returns `(ytdlp_runtime_name, resolved_binary_path)` in yt-dlp's priority order.
pub fn js_runtime_path() -> Option<(&'static str, String)> {
    for (rt, bin) in [
        ("deno", "deno"),
        ("node", "node"),
        ("quickjs", "qjs"),
        ("quickjs", "quickjs"),
        ("bun", "bun"),
    ] {
        if let Some(path) = find_binary(bin) {
            return Some((rt, path));
        }
    }
    None
}

/// Format `--js-runtimes` value (`runtime:path`) if a JS runtime is installed.
pub fn js_runtime_arg() -> Option<String> {
    js_runtime_path().map(|(rt, path)| format!("{rt}:{path}"))
}

/// Extract the real actionable error line from yt-dlp stderr, ignoring non-fatal
/// `Deprecated Feature:` and `WARNING:` lines that precede the actual `ERROR:`.
pub fn extract_ytdlp_error(stderr: &str) -> String {
    let mut best_error: Option<&str> = None;
    let mut first_non_warning: Option<&str> = None;
    let mut last_non_empty: Option<&str> = None;

    for raw in stderr.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        last_non_empty = Some(line);
        if let Some(rest) = line.strip_prefix("ERROR:").or_else(|| line.strip_prefix("error:")) {
            best_error = Some(rest.trim());
        } else if first_non_warning.is_none()
            && !line.starts_with("WARNING:")
            && !line.starts_with("Deprecated Feature:")
            && !line.starts_with("Please remove them")
            && !line.starts_with("See https://")
        {
            first_non_warning = Some(line);
        }
    }

    let core = best_error
        .or(first_non_warning)
        .or(last_non_empty)
        .unwrap_or("unknown");

    let low = core.to_ascii_lowercase();
    if low.contains("requested format is not available")
        || low.contains("javascript runtime")
        || low.contains("n challenge")
    {
        format!("{core} (install Deno or update yt-dlp in Settings → Streaming)")
    } else {
        core.to_string()
    }
}

/// Download or atomically update the official yt-dlp binary into `%APPDATA%\Beats\bin\yt-dlp.exe`.
pub fn download_ytdlp_binary() -> Result<String, String> {
    let url = if cfg!(windows) {
        "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe"
    } else {
        "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp"
    };
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(120))
        .build()
        .map_err(|e| format!("http client error: {e}"))?;
    let resp = client
        .get(url)
        .send()
        .map_err(|e| format!("download failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("official server returned HTTP {}", resp.status()));
    }
    let bytes = resp.bytes().map_err(|e| format!("read failed: {e}"))?;
    if bytes.len() < 1_000_000 {
        return Err("downloaded yt-dlp binary appears incomplete".into());
    }
    let dest = bin_dir().join(if cfg!(windows) { "yt-dlp.exe" } else { "yt-dlp" });
    let tmp = bin_dir().join(if cfg!(windows) { "yt-dlp.exe.tmp" } else { "yt-dlp.tmp" });
    fs::write(&tmp, &bytes).map_err(|e| format!("write failed: {e}"))?;
    if let Err(e) = fs::rename(&tmp, &dest) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("replace failed (close active streams and retry): {e}"));
    }
    Ok(dest.to_string_lossy().to_string())
}

/// Download the official Windows Deno runtime (`deno.exe`) into `%APPDATA%\Beats\bin\`
/// so yt-dlp can solve YouTube's EJS JavaScript challenges automatically.
pub fn download_deno_binary() -> Result<String, String> {
    #[cfg(not(windows))]
    {
        return Err("Automatic Deno download is available on Windows; install Deno from deno.com.".into());
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let url = "https://github.com/denoland/deno/releases/latest/download/deno-x86_64-pc-windows-msvc.zip";
        let client = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(180))
            .build()
            .map_err(|e| format!("http client error: {e}"))?;
        let mut resp = client
            .get(url)
            .send()
            .map_err(|e| format!("download failed: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("official server returned HTTP {}", resp.status()));
        }

        let tmp_dir = std::env::temp_dir().join("beats_deno_install");
        let _ = fs::remove_dir_all(&tmp_dir);
        fs::create_dir_all(&tmp_dir).map_err(|e| format!("temp dir failed: {e}"))?;

        let result: Result<String, String> = (|| {
            let zip_path = tmp_dir.join("deno.zip");
            {
                let mut file = fs::File::create(&zip_path).map_err(|e| format!("create zip failed: {e}"))?;
                std::io::copy(&mut resp, &mut file).map_err(|e| format!("write zip failed: {e}"))?;
            }

            let extract_dir = tmp_dir.join("extracted");
            let ps_cmd = format!(
                "Expand-Archive -LiteralPath '{}' -DestinationPath '{}' -Force",
                zip_path.to_string_lossy().replace("'", "''"),
                extract_dir.to_string_lossy().replace("'", "''"),
            );
            let out = Command::new("powershell")
                .creation_flags(0x08000000)
                .args(["-NoProfile", "-NonInteractive", "-Command", &ps_cmd])
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .output()
                .map_err(|e| format!("extract failed: {e}"))?;
            if !out.status.success() {
                return Err("Failed to extract Deno archive".into());
            }

            let target_bin = bin_dir();
            for entry in walkdir::WalkDir::new(&extract_dir).into_iter().flatten() {
                if !entry.file_type().is_file() {
                    continue;
                }
                if entry.file_name().to_string_lossy().eq_ignore_ascii_case("deno.exe") {
                    let dst = target_bin.join("deno.exe");
                    let tmp_dst = target_bin.join("deno.exe.tmp");
                    fs::copy(entry.path(), &tmp_dst).map_err(|e| format!("copy deno.exe failed: {e}"))?;
                    if let Err(e) = fs::rename(&tmp_dst, &dst) {
                        let _ = fs::remove_file(&tmp_dst);
                        return Err(format!("install deno.exe failed: {e}"));
                    }
                    return Ok(dst.to_string_lossy().to_string());
                }
            }
            Err("deno.exe was not found inside the downloaded archive".into())
        })();
        let _ = fs::remove_dir_all(&tmp_dir);
        result
    }
}

/// Download the official Windows FFmpeg essentials build (Gyan.dev, linked from ffmpeg.org)
/// and extract `ffmpeg.exe` & `ffprobe.exe` into `%APPDATA%\Beats\bin\`.
pub fn download_ffmpeg_binary() -> Result<String, String> {
    #[cfg(not(windows))]
    {
        return Err("Automatic FFmpeg download is available on Windows; install FFmpeg from ffmpeg.org.".into());
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let url = "https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip";
        let client = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(300))
            .build()
            .map_err(|e| format!("http client error: {e}"))?;
        let mut resp = client
            .get(url)
            .send()
            .map_err(|e| format!("download failed: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("official server returned HTTP {}", resp.status()));
        }

        let tmp_dir = std::env::temp_dir().join("beats_ffmpeg_install");
        let _ = fs::remove_dir_all(&tmp_dir);
        fs::create_dir_all(&tmp_dir).map_err(|e| format!("temp dir failed: {e}"))?;

        let result: Result<String, String> = (|| {
            let zip_path = tmp_dir.join("ffmpeg-essentials.zip");
            {
                let mut file = fs::File::create(&zip_path).map_err(|e| format!("create zip failed: {e}"))?;
                std::io::copy(&mut resp, &mut file).map_err(|e| format!("write zip failed: {e}"))?;
            }

            let extract_dir = tmp_dir.join("extracted");
            let ps_cmd = format!(
                "Expand-Archive -LiteralPath '{}' -DestinationPath '{}' -Force",
                zip_path.to_string_lossy().replace("'", "''"),
                extract_dir.to_string_lossy().replace("'", "''"),
            );
            let out = Command::new("powershell")
                .creation_flags(0x08000000)
                .args(["-NoProfile", "-NonInteractive", "-Command", &ps_cmd])
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .output()
                .map_err(|e| format!("extract failed: {e}"))?;
            if !out.status.success() {
                return Err("Failed to extract FFmpeg archive".into());
            }

            let target_bin = bin_dir();
            let mut installed_ffmpeg: Option<std::path::PathBuf> = None;
            for entry in walkdir::WalkDir::new(&extract_dir).into_iter().flatten() {
                if !entry.file_type().is_file() {
                    continue;
                }
                let fname = entry.file_name().to_string_lossy().to_ascii_lowercase();
                if fname == "ffmpeg.exe" || fname == "ffprobe.exe" {
                    let dst = target_bin.join(&fname);
                    let tmp_dst = target_bin.join(format!("{fname}.tmp"));
                    fs::copy(entry.path(), &tmp_dst).map_err(|e| format!("copy {fname} failed: {e}"))?;
                    if let Err(e) = fs::rename(&tmp_dst, &dst) {
                        let _ = fs::remove_file(&tmp_dst);
                        return Err(format!("install {fname} failed: {e}"));
                    }
                    if fname == "ffmpeg.exe" {
                        installed_ffmpeg = Some(dst);
                    }
                }
            }
            installed_ffmpeg
                .map(|p| p.to_string_lossy().to_string())
                .ok_or_else(|| "ffmpeg.exe was not found inside the downloaded archive".into())
        })();
        let _ = fs::remove_dir_all(&tmp_dir);
        result
    }
}

pub fn kill_process_tree(child: &mut std::process::Child) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let pid = child.id().to_string();
        let mut tk = Command::new("taskkill");
        tk.creation_flags(0x08000000)
            .args(["/PID", &pid, "/T", "/F"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let _ = tk.status();
    }
    let _ = child.kill();
    let _ = child.wait();
}

fn run_ytdlp(args: &[String], cookies: &str) -> Result<String, String> {
    run_ytdlp_cancellable(args, cookies, None)
}

fn run_ytdlp_cancellable(
    args: &[String],
    cookies: &str,
    cancel: Option<&AtomicBool>,
) -> Result<String, String> {
    if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
        return Err("cancelled".to_string());
    }
    let bin = ytdlp_path().ok_or_else(|| {
        "yt-dlp not found. Install it or click 'Download yt-dlp' in Settings → Streaming."
            .to_string()
    })?;
    let mut cmd = Command::new(bin);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    cmd.args(["--no-warnings", "--no-cache-dir"]);
    if let Some(rt) = js_runtime_arg() {
        cmd.args(["--js-runtimes", &rt]);
    }
    if !cookies.is_empty() && cookies != "none" {
        cmd.args(["--cookies-from-browser", cookies]);
    }
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("failed to run yt-dlp: {e}"))?;

    // Drain stdout & stderr on helper threads so pipe buffers never deadlock while polling cancel
    let mut stdout_pipe = child.stdout.take();
    let mut stderr_pipe = child.stderr.take();
    let out_handle = thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(ref mut r) = stdout_pipe {
            let _ = r.read_to_end(&mut buf);
        }
        buf
    });
    let err_handle = thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(ref mut r) = stderr_pipe {
            let _ = r.read_to_end(&mut buf);
        }
        buf
    });

    let status = loop {
        if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
            kill_process_tree(&mut child);
            // Detach pipe reader threads so cancel never blocks if a grandchild briefly holds a handle
            drop(out_handle);
            drop(err_handle);
            return Err("cancelled".to_string());
        }
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) => thread::sleep(Duration::from_millis(25)),
            Err(e) => {
                kill_process_tree(&mut child);
                drop(out_handle);
                drop(err_handle);
                return Err(format!("yt-dlp wait failed: {e}"));
            }
        }
    };

    let stdout_bytes = out_handle.join().unwrap_or_default();
    let stderr_bytes = err_handle.join().unwrap_or_default();
    if !status.success() {
        let err = String::from_utf8_lossy(&stderr_bytes);
        return Err(format!("yt-dlp error: {}", extract_ytdlp_error(&err)));
    }
    Ok(String::from_utf8_lossy(&stdout_bytes).to_string())
}

pub fn search_youtube(query: &str, limit: usize, cookies: &str) -> Result<Vec<StreamItem>, String> {
    let spec = format!("ytsearch{}:{}", limit.clamp(1, 30), query.trim());
    let stdout = run_ytdlp(
        &[
            "--flat-playlist".into(),
            "--dump-single-json".into(),
            "--".into(),
            spec,
        ],
        cookies,
    )?;
    let v: Value = serde_json::from_str(&stdout).map_err(|e| format!("json parse: {e}"))?;
    let mut items = Vec::new();
    if let Some(entries) = v["entries"].as_array() {
        for e in entries {
            let id = e["id"].as_str().unwrap_or("").to_string();
            if id.is_empty() {
                continue;
            }
            let raw_title = e["title"].as_str().unwrap_or("Unknown").to_string();
            let mut artist = e["uploader"]
                .as_str()
                .or_else(|| e["channel"].as_str())
                .unwrap_or("")
                .to_string();
            let mut title = raw_title;
            if let Some((a, t)) = title.split_once(" - ") {
                artist = a.trim().to_string();
                title = t.trim().to_string();
            }
            let thumb = e["thumbnails"]
                .as_array()
                .and_then(|arr| arr.last())
                .and_then(|t| t["url"].as_str())
                .or_else(|| e["thumbnail"].as_str())
                .map(|s| s.to_string());
            items.push(StreamItem {
                url: Some(format!("https://www.youtube.com/watch?v={id}")),
                id,
                source: "youtube".into(),
                title,
                artist,
                album: String::new(),
                duration: e["duration"].as_f64().unwrap_or(0.0),
                thumb,
            });
        }
    }
    Ok(items)
}

fn collect_headers(primary: &Value, fallback: &Value) -> HashMap<String, String> {
    let mut headers = HashMap::new();
    let obj = primary["http_headers"]
        .as_object()
        .or_else(|| fallback["http_headers"].as_object());
    if let Some(obj) = obj {
        for (k, val) in obj {
            if let Some(s) = val.as_str() {
                headers.insert(k.clone(), s.to_string());
            }
        }
    }
    headers
}

/// Extract a direct playable audio URL + HTTP headers from yt-dlp JSON,
/// handling top-level `url`, `requested_formats`, and `formats` arrays.
pub fn extract_playable_url(entry: &Value) -> Option<(String, HashMap<String, String>)> {
    if let Some(u) = entry["url"].as_str().filter(|s| !s.is_empty()) {
        return Some((u.to_string(), collect_headers(entry, entry)));
    }
    if let Some(reqs) = entry["requested_formats"].as_array() {
        if let Some(fmt) = reqs
            .iter()
            .find(|f| f["acodec"].as_str().unwrap_or("none") != "none" && f["url"].as_str().is_some_and(|s| !s.is_empty()))
            .or_else(|| reqs.iter().find(|f| f["url"].as_str().is_some_and(|s| !s.is_empty())))
        {
            if let Some(u) = fmt["url"].as_str() {
                return Some((u.to_string(), collect_headers(fmt, entry)));
            }
        }
    }
    if let Some(fmts) = entry["formats"].as_array() {
        let best_audio = fmts
            .iter()
            .filter(|f| {
                f["acodec"].as_str().unwrap_or("none") != "none"
                    && f["url"].as_str().is_some_and(|s| s.starts_with("http"))
            })
            .max_by(|a, b| {
                let a_only = a["vcodec"].as_str().unwrap_or("none") == "none";
                let b_only = b["vcodec"].as_str().unwrap_or("none") == "none";
                let a_br = a["abr"].as_f64().or_else(|| a["tbr"].as_f64()).unwrap_or(0.0);
                let b_br = b["abr"].as_f64().or_else(|| b["tbr"].as_f64()).unwrap_or(0.0);
                a_only.cmp(&b_only).then_with(|| a_br.total_cmp(&b_br))
            });
        if let Some(fmt) = best_audio {
            if let Some(u) = fmt["url"].as_str() {
                return Some((u.to_string(), collect_headers(fmt, entry)));
            }
        }
    }
    None
}

#[allow(dead_code)]
pub fn resolve_stream_url(
    source_kind: &str,
    url: Option<&str>,
    artist: &str,
    title: &str,
    cookies: &str,
) -> Result<(String, HashMap<String, String>), String> {
    let never = AtomicBool::new(false);
    resolve_stream_url_cancellable(source_kind, url, artist, title, cookies, &never)
}

pub fn resolve_stream_url_cancellable(
    source_kind: &str,
    url: Option<&str>,
    artist: &str,
    title: &str,
    cookies: &str,
    cancel: &AtomicBool,
) -> Result<(String, HashMap<String, String>), String> {
    resolve_stream_url_with_mode(source_kind, url, artist, title, cookies, false, cancel)
}

pub fn resolve_stream_url_with_mode(
    source_kind: &str,
    url: Option<&str>,
    artist: &str,
    title: &str,
    cookies: &str,
    force_fallback: bool,
    cancel: &AtomicBool,
) -> Result<(String, HashMap<String, String>), String> {
    if cancel.load(Ordering::Relaxed) {
        return Err("cancelled".to_string());
    }
    let target = if source_kind == "spotify" || url.unwrap_or("").is_empty() {
        format!("ytsearch1:{artist} - {title} audio")
    } else {
        url.unwrap_or_default().to_string()
    };

    let run_fallback = |t: String| {
        run_ytdlp_cancellable(
            &[
                "--extractor-args".into(),
                "youtube:player_client=android_vr,android,ios,mweb".into(),
                "-f".into(),
                "bestaudio/best/18".into(),
                "--dump-single-json".into(),
                "--no-playlist".into(),
                "--".into(),
                t,
            ],
            "none",
            Some(cancel),
        )
    };

    let stdout = if force_fallback {
        run_fallback(target)?
    } else {
        let primary = run_ytdlp_cancellable(
            &[
                "-f".into(),
                "bestaudio/best".into(),
                "--dump-single-json".into(),
                "--no-playlist".into(),
                "--".into(),
                target.clone(),
            ],
            cookies,
            Some(cancel),
        );

        match primary {
            Ok(s) => s,
            Err(first_err) => {
                if cancel.load(Ordering::Relaxed) {
                    return Err("cancelled".to_string());
                }
                // Resilient fallback for YouTube SABR / missing JS runtime / locked browser cookie DB:
                // retry anonymously with mobile/VR player clients and broader audio-capable fallback format.
                match run_fallback(target) {
                    Ok(s) => s,
                    Err(fb_err) => {
                        return Err(if fb_err.trim().is_empty() {
                            first_err
                        } else {
                            fb_err
                        });
                    }
                }
            }
        }
    };

    let v: Value = serde_json::from_str(&stdout).map_err(|e| format!("resolve json: {e}"))?;
    let entry = if let Some(arr) = v["entries"].as_array() {
        arr.first().unwrap_or(&v)
    } else {
        &v
    };
    extract_playable_url(entry)
        .ok_or_else(|| "no playable audio URL returned (try updating yt-dlp or installing Deno in Settings → Streaming)".to_string())
}

pub fn is_supported_link(text: &str) -> bool {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"(open\.spotify\.com/|spotify:(track|album|playlist):|youtube\.com/|youtu\.be/)").unwrap());
    re.is_match(text)
}

pub fn fetch_link(link: &str, settings: &Settings) -> Result<ImportedCollection, String> {
    if link.contains("spotify") {
        fetch_spotify(link, settings)
    } else {
        fetch_youtube_playlist(link, &settings.ytdlp_cookies)
    }
}

pub fn fetch_youtube_playlist(link: &str, cookies: &str) -> Result<ImportedCollection, String> {
    let stdout = run_ytdlp(
        &[
            "--flat-playlist".into(),
            "--dump-single-json".into(),
            "--".into(),
            link.to_string(),
        ],
        cookies,
    )?;
    let v: Value = serde_json::from_str(&stdout).map_err(|e| format!("yt json: {e}"))?;
    let name = v["title"].as_str().unwrap_or("YouTube Playlist").to_string();
    let pid = v["id"].as_str().unwrap_or("list").to_string();
    let mut tracks = Vec::new();
    if let Some(entries) = v["entries"].as_array() {
        for e in entries {
            let id = e["id"].as_str().unwrap_or("").to_string();
            if id.is_empty() {
                continue;
            }
            let title = e["title"].as_str().unwrap_or("Unknown").to_string();
            let artist = e["uploader"]
                .as_str()
                .or_else(|| e["channel"].as_str())
                .unwrap_or("")
                .to_string();
            let thumb = e["thumbnails"]
                .as_array()
                .and_then(|arr| arr.last())
                .and_then(|t| t["url"].as_str())
                .map(|s| s.to_string());
            tracks.push(StreamItem {
                url: Some(format!("https://www.youtube.com/watch?v={id}")),
                id,
                source: "youtube".into(),
                title,
                artist,
                album: name.clone(),
                duration: e["duration"].as_f64().unwrap_or(0.0),
                thumb,
            });
        }
    }
    let thumb = tracks.first().and_then(|t| t.thumb.clone());
    Ok(ImportedCollection {
        name,
        origin: format!("youtube:{pid}"),
        link: link.to_string(),
        thumb,
        tracks,
    })
}

pub fn fetch_spotify(link: &str, settings: &Settings) -> Result<ImportedCollection, String> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"(?:open\.spotify\.com/(?:intl-\w+/)?|spotify:)(track|album|playlist)[/:]([A-Za-z0-9]+)").unwrap());
    let caps = re
        .captures(link)
        .ok_or_else(|| "Unrecognized Spotify link".to_string())?;
    let kind = caps[1].to_string();
    let sid = caps[2].to_string();

    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(15))
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64)")
        .build()
        .map_err(|e| e.to_string())?;

    let embed_url = format!("https://open.spotify.com/embed/{kind}/{sid}");
    let html = client
        .get(&embed_url)
        .send()
        .map_err(|e| format!("spotify fetch failed: {e}"))?
        .text()
        .map_err(|e| e.to_string())?;

    static NEXT_RE: OnceLock<Regex> = OnceLock::new();
    let next_re = NEXT_RE.get_or_init(|| Regex::new(r#"<script id="__NEXT_DATA__"[^>]*>(.*?)</script>"#).unwrap());
    let json_str = next_re
        .captures(&html)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str())
        .ok_or_else(|| "could not parse Spotify embed data".to_string())?;

    let root: Value = serde_json::from_str(json_str).map_err(|e| format!("spotify json: {e}"))?;
    let entity = &root["props"]["pageProps"]["state"]["data"]["entity"];
    let name = entity["name"]
        .as_str()
        .or_else(|| entity["title"].as_str())
        .unwrap_or("Spotify Import")
        .to_string();
    let thumb = entity["visualIdentity"]["image"]
        .as_array()
        .and_then(|a| a.first())
        .and_then(|i| i["url"].as_str())
        .map(|s| s.to_string());

    let mut tracks = Vec::new();
    if kind == "track" {
        let artist = entity["artists"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|x| x["name"].as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_default();
        tracks.push(StreamItem {
            id: sid.clone(),
            source: "spotify".into(),
            url: None,
            title: name.clone(),
            artist,
            album: String::new(),
            duration: entity["duration"].as_f64().unwrap_or(0.0) / 1000.0,
            thumb: thumb.clone(),
        });
    } else if let Some(list) = entity["trackList"].as_array() {
        for item in list {
            let uid = item["uri"]
                .as_str()
                .unwrap_or("")
                .rsplit(':')
                .next()
                .unwrap_or("")
                .to_string();
            let title = item["title"].as_str().unwrap_or("Unknown").to_string();
            let artist = item["subtitle"].as_str().unwrap_or("").to_string();
            let dur = item["duration"].as_f64().unwrap_or(0.0) / 1000.0;
            tracks.push(StreamItem {
                id: if uid.is_empty() { title.clone() } else { uid },
                source: "spotify".into(),
                url: None,
                title,
                artist,
                album: if kind == "album" { name.clone() } else { String::new() },
                duration: dur,
                thumb: thumb.clone(),
            });
        }
    }

    // Optional Spotify Client Credentials API pagination for playlists > 100 tracks
    if kind == "playlist"
        && tracks.len() >= 100
        && !settings.spotify_client_id.trim().is_empty()
        && !settings.spotify_client_secret.trim().is_empty()
    {
        if let Ok(token) = fetch_spotify_token(
            &client,
            settings.spotify_client_id.trim(),
            settings.spotify_client_secret.trim(),
        ) {
            let mut offset = tracks.len();
            loop {
                let api_url = format!(
                    "https://api.spotify.com/v1/playlists/{sid}/tracks?offset={offset}&limit=100&market=US"
                );
                let Ok(resp) = client
                    .get(&api_url)
                    .bearer_auth(&token)
                    .send()
                    .and_then(|r| r.json::<Value>())
                else {
                    break;
                };
                let Some(items) = resp["items"].as_array() else {
                    break;
                };
                if items.is_empty() {
                    break;
                }
                for it in items {
                    let tr = &it["track"];
                    let Some(title) = tr["name"].as_str() else {
                        continue;
                    };
                    let artist = tr["artists"]
                        .as_array()
                        .map(|a| {
                            a.iter()
                                .filter_map(|x| x["name"].as_str())
                                .collect::<Vec<_>>()
                                .join(", ")
                        })
                        .unwrap_or_default();
                    let album = tr["album"]["name"].as_str().unwrap_or("").to_string();
                    let t_thumb = tr["album"]["images"]
                        .as_array()
                        .and_then(|a| a.first())
                        .and_then(|i| i["url"].as_str())
                        .map(|s| s.to_string())
                        .or_else(|| thumb.clone());
                    tracks.push(StreamItem {
                        id: tr["id"].as_str().unwrap_or(title).to_string(),
                        source: "spotify".into(),
                        url: None,
                        title: title.to_string(),
                        artist,
                        album,
                        duration: tr["duration_ms"].as_f64().unwrap_or(0.0) / 1000.0,
                        thumb: t_thumb,
                    });
                }
                offset += items.len();
                if resp["next"].is_null() {
                    break;
                }
            }
        }
    }

    Ok(ImportedCollection {
        name,
        origin: format!("spotify:{kind}:{sid}"),
        link: format!("https://open.spotify.com/{kind}/{sid}"),
        thumb,
        tracks,
    })
}

fn fetch_spotify_token(
    client: &reqwest::blocking::Client,
    client_id: &str,
    client_secret: &str,
) -> Result<String, String> {
    let resp: Value = client
        .post("https://accounts.spotify.com/api/token")
        .basic_auth(client_id, Some(client_secret))
        .form(&[("grant_type", "client_credentials")])
        .send()
        .map_err(|e| e.to_string())?
        .json()
        .map_err(|e| e.to_string())?;
    resp["access_token"]
        .as_str()
        .map(|s| s.to_string())
        .ok_or_else(|| "missing spotify token".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_real_ytdlp_error_past_deprecation_warnings() {
        let stderr = "Deprecated Feature: The following options have been deprecated: --no-call-home\nPlease remove them from your command/configuration to avoid future errors.\nWARNING: [youtube] No supported JavaScript runtime could be found.\nERROR: [youtube] abc123: Requested format is not available. Use --list-formats for a list of available formats.\n";
        let msg = extract_ytdlp_error(stderr);
        assert!(msg.contains("Requested format is not available"));
        assert!(msg.contains("install Deno"));
        assert!(!msg.contains("--no-call-home"));
    }

    #[test]
    fn extracts_url_from_requested_formats_when_top_level_missing() {
        let v: Value = serde_json::json!({
            "requested_formats": [
                { "vcodec": "avc1", "acodec": "none", "url": "https://example.com/video" },
                { "vcodec": "none", "acodec": "opus", "url": "https://example.com/audio", "http_headers": { "User-Agent": "Test" } }
            ]
        });
        let (url, hdrs) = extract_playable_url(&v).expect("should find audio url");
        assert_eq!(url, "https://example.com/audio");
        assert_eq!(hdrs.get("User-Agent").map(String::as_str), Some("Test"));
    }
}
