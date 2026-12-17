//! Concurrent 3-worker offline track downloader via yt-dlp (+ optional FFmpeg conversion)
//! with isolated temp staging, UTF-8 --print-to-file + directory-scan discovery,
//! letterbox-trimmed square JPEG cover art, verified metadata tagging, atomic moves,
//! and stream-to-local swap.
use crate::config::Settings;
use crate::library::db::{Library, Track};
use crate::library::streaming::{
    extract_ytdlp_error, ffmpeg_path, js_runtime_arg, kill_process_tree, ytdlp_path,
};
use crate::library::tags::{read_tags, write_tags, TagPatch};
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

static STAGE_SEQ: AtomicU64 = AtomicU64::new(1);

struct TempDirGuard(PathBuf);

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        // Retry briefly on Windows so killed child processes finish releasing open .part/.m4a handles
        for attempt in 0..12 {
            match fs::remove_dir_all(&self.0) {
                Ok(()) => break,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => break,
                Err(_) if attempt < 11 => thread::sleep(Duration::from_millis(40)),
                Err(_) => break,
            }
        }
    }
}

struct ActiveWorkerGuard(Arc<Mutex<usize>>);

impl Drop for ActiveWorkerGuard {
    fn drop(&mut self) {
        if let Ok(mut a) = self.0.lock() {
            *a = a.saturating_sub(1);
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DownloadStatus {
    Queued,
    Downloading,
    Done(String),
    Failed(String),
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub enum DownloadEvent {
    Updated(String, DownloadStatus),
    Started(String),
    Completed {
        title: String,
        stream_path: String,
        stream_track_id: i64,
        local_path: String,
        local_track_id: i64,
        tags_incomplete: bool,
        no_cover_art: bool,
    },
}

pub struct Downloader {
    lib: Library,
    queue: Arc<Mutex<VecDeque<(Track, PathBuf, String, String)>>>,
    states: Arc<Mutex<HashMap<String, DownloadStatus>>>,
    active_workers: Arc<Mutex<usize>>,
    cancel_token: Arc<Mutex<Arc<AtomicBool>>>,
    tx: Sender<DownloadEvent>,
    rx: Receiver<DownloadEvent>,
}

/// Check whether a process ID is currently alive so startup cleanup never disturbs
/// another running Beats instance.
fn is_pid_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    if pid == std::process::id() {
        return true;
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ACCESS_DENIED};
        use windows_sys::Win32::System::Threading::{
            GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
        };
        unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if handle.is_null() {
                return GetLastError() == ERROR_ACCESS_DENIED;
            }
            let mut exit_code: u32 = 0;
            let ok = GetExitCodeProcess(handle, &mut exit_code);
            CloseHandle(handle);
            // STILL_ACTIVE == 259
            ok != 0 && exit_code == 259u32
        }
    }
    #[cfg(not(windows))]
    {
        // `kill -0 <pid>` works on both macOS and Linux; default to true on launch error
        Command::new("kill")
            .args(["-0", &pid.to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(true)
    }
}

/// Parse `<pid>` from a staging directory name like `job_<pid>_<seq>`.
fn parse_stage_pid(name: &str) -> Option<u32> {
    let rest = name.strip_prefix("job_")?;
    let (pid_str, _) = rest.split_once('_')?;
    pid_str.parse::<u32>().ok()
}

/// Remove orphaned staging folders for dead PIDs and leftover `.beats_part` files.
/// Safe when multiple Beats instances run concurrently.
pub fn sweep_orphan_staging(extra_dirs: &[PathBuf]) {
    let temp_stage_root = std::env::temp_dir().join("beats_dl_stage");
    if let Ok(entries) = fs::read_dir(&temp_stage_root) {
        for entry in entries.flatten() {
            let p = entry.path();
            if !p.is_dir() {
                continue;
            }
            let Some(name) = p.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if let Some(pid) = parse_stage_pid(name) {
                if !is_pid_alive(pid) {
                    let _ = fs::remove_dir_all(&p);
                }
            }
        }
    }

    for dir in extra_dirs {
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            let Some(name) = p.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if name.ends_with(".beats_part") && p.is_file() {
                let _ = fs::remove_file(&p);
            }
        }
    }
}

impl Downloader {
    pub fn new(lib: Library) -> Self {
        let (tx, rx) = mpsc::channel();
        // Sweep orphaned temp staging directories belonging to dead PIDs only
        let known_folders: Vec<PathBuf> = lib
            .list_folders()
            .into_iter()
            .map(|(p, _)| PathBuf::from(p))
            .collect();
        sweep_orphan_staging(&known_folders);

        Self {
            lib,
            queue: Arc::new(Mutex::new(VecDeque::new())),
            states: Arc::new(Mutex::new(HashMap::new())),
            active_workers: Arc::new(Mutex::new(0)),
            cancel_token: Arc::new(Mutex::new(Arc::new(AtomicBool::new(false)))),
            tx,
            rx,
        }
    }

    #[allow(dead_code)]
    pub fn state(&self, path: &str) -> Option<DownloadStatus> {
        self.states.lock().ok()?.get(path).cloned()
    }

    pub fn active_count(&self) -> usize {
        let active = self.active_workers.lock().map(|g| *g).unwrap_or(0);
        let queued = self.queue.lock().map(|g| g.len()).unwrap_or(0);
        active + queued
    }

    pub fn enqueue(&self, track: Track, settings: &Settings) {
        if let Ok(mut st) = self.states.lock() {
            if matches!(
                st.get(&track.path),
                Some(DownloadStatus::Queued | DownloadStatus::Downloading)
            ) {
                return;
            }
            st.insert(track.path.clone(), DownloadStatus::Queued);
        }
        let dest_dir = settings.resolved_download_dir();
        let fmt = settings.download_format.clone();
        let cookies = settings.ytdlp_cookies.clone();
        if let Ok(mut q) = self.queue.lock() {
            q.push_back((track.clone(), dest_dir, fmt, cookies));
        }
        let _ = self
            .tx
            .send(DownloadEvent::Updated(track.path, DownloadStatus::Queued));
        self.spawn_workers();
    }

    pub fn enqueue_many(&self, tracks: &[Track], settings: &Settings) {
        for t in tracks {
            if t.source != "local" {
                self.enqueue(t.clone(), settings);
            }
        }
    }

    /// Cancel all queued and in-progress downloads immediately (kills active yt-dlp/ffmpeg trees).
    pub fn cancel_all(&self) {
        if let Ok(mut q) = self.queue.lock() {
            q.clear();
        }
        if let Ok(mut st) = self.states.lock() {
            st.retain(|_, v| !matches!(v, DownloadStatus::Queued | DownloadStatus::Downloading));
        }
        if let Ok(mut tok) = self.cancel_token.lock() {
            tok.store(true, Ordering::Relaxed);
            *tok = Arc::new(AtomicBool::new(false));
        }
    }

    pub fn poll(&self) -> Vec<DownloadEvent> {
        let mut out = Vec::new();
        while let Ok(ev) = self.rx.try_recv() {
            out.push(ev);
        }
        out
    }

    fn spawn_workers(&self) {
        let mut active = match self.active_workers.lock() {
            Ok(g) => g,
            Err(_) => return,
        };
        while *active < 3 {
            let next = self.queue.lock().ok().and_then(|mut q| q.pop_front());
            let Some((track, dest_dir, fmt, cookies)) = next else {
                break;
            };
            *active += 1;
            let lib = self.lib.clone();
            let queue = Arc::clone(&self.queue);
            let states = Arc::clone(&self.states);
            let active_arc = Arc::clone(&self.active_workers);
            let cancel_slot = Arc::clone(&self.cancel_token);
            let tx = self.tx.clone();

            let spawn_res = thread::Builder::new()
                .name("beats-dl".into())
                .spawn(move || {
                    let _worker_guard = ActiveWorkerGuard(active_arc);
                    let mut current = Some((track, dest_dir, fmt, cookies));
                    while let Some((t, dir, format, ck)) = current {
                        let cancel = cancel_slot
                            .lock()
                            .map(|g| Arc::clone(&g))
                            .unwrap_or_else(|_| Arc::new(AtomicBool::new(false)));
                        if cancel.load(Ordering::Relaxed) {
                            break;
                        }
                        if let Ok(mut st) = states.lock() {
                            st.insert(t.path.clone(), DownloadStatus::Downloading);
                        }
                        let _ = tx.send(DownloadEvent::Started(t.title.clone()));
                        let _ = tx.send(DownloadEvent::Updated(
                            t.path.clone(),
                            DownloadStatus::Downloading,
                        ));

                        let run_res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            run_one_download(&t, &dir, &format, &ck, &cancel)
                        }))
                        .unwrap_or_else(|_| Err("internal downloader error".to_string()));

                        match run_res {
                            Ok((local_path, tags_incomplete, no_cover_art)) => {
                                let local_str = local_path.to_string_lossy().to_string();
                                let folder_str = dir.to_string_lossy().to_string();
                                lib.add_folder(&folder_str);
                                let scanned = read_tags(&local_path, &folder_str);
                                let local_id = lib.upsert_track(&scanned).unwrap_or(0);
                                if local_id > 0 && t.id > 0 {
                                    lib.replace_stream_with_local(t.id, local_id);
                                }
                                if let Ok(mut st) = states.lock() {
                                    st.insert(t.path.clone(), DownloadStatus::Done(local_str.clone()));
                                }
                                let _ = tx.send(DownloadEvent::Completed {
                                    title: t.title.clone(),
                                    stream_path: t.path.clone(),
                                    stream_track_id: t.id,
                                    local_path: local_str,
                                    local_track_id: local_id,
                                    tags_incomplete,
                                    no_cover_art,
                                });
                            }
                            Err(err) => {
                                if cancel.load(Ordering::Relaxed) || err == "cancelled" {
                                    if let Ok(mut st) = states.lock() {
                                        st.remove(&t.path);
                                    }
                                    break;
                                }
                                if crate::ui::style::is_offline_error(&err) {
                                    // Stop batch cascade when offline: clear queued items and emit one offline notice
                                    if let Ok(mut q) = queue.lock() {
                                        q.clear();
                                    }
                                    if let Ok(mut st) = states.lock() {
                                        st.retain(|_, v| !matches!(v, DownloadStatus::Queued));
                                        st.insert(
                                            t.path.clone(),
                                            DownloadStatus::Failed(crate::ui::style::OFFLINE_MSG.to_string()),
                                        );
                                    }
                                    let _ = tx.send(DownloadEvent::Updated(
                                        t.path.clone(),
                                        DownloadStatus::Failed(crate::ui::style::OFFLINE_MSG.to_string()),
                                    ));
                                    break;
                                }
                                if let Ok(mut st) = states.lock() {
                                    st.insert(t.path.clone(), DownloadStatus::Failed(err.clone()));
                                }
                                let _ = tx.send(DownloadEvent::Updated(
                                    t.path.clone(),
                                    DownloadStatus::Failed(err),
                                ));
                            }
                        }
                        current = queue.lock().ok().and_then(|mut q| q.pop_front());
                    }
                });
            if spawn_res.is_err() {
                *active = active.saturating_sub(1);
            }
        }
    }
}

/// Sanitize a track filename stem for Windows/NTFS:
/// strips illegal characters, control characters, trailing dots/spaces, reserved device names,
/// and caps length so full paths never exceed MAX_PATH.
fn sanitize_name(s: &str) -> String {
    let mut cleaned = String::with_capacity(s.len());
    let mut prev_space = false;
    for c in s.chars() {
        let mapped = match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => ' ',
            _ => c,
        };
        if mapped.is_whitespace() {
            if !prev_space {
                cleaned.push(' ');
                prev_space = true;
            }
        } else {
            cleaned.push(mapped);
            prev_space = false;
        }
    }
    let trimmed = cleaned.trim().trim_end_matches(['.', ' ']);
    let mut truncated: String = trimmed.chars().take(140).collect();
    truncated = truncated.trim_end_matches(['.', ' ']).to_string();
    if truncated.is_empty() {
        return "Unknown Track".to_string();
    }
    let upper = truncated.to_ascii_uppercase();
    let is_reserved = matches!(
        upper.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    );
    if is_reserved {
        format!("_{truncated}")
    } else {
        truncated
    }
}

/// Trim solid/near-black horizontal or vertical letterbox bars (such as YouTube's
/// 4:3 hqdefault 45px top/bottom black bars), capped at 25% per edge so dark artwork stays intact.
fn trim_letterbox_bars(rgb: &image::RgbImage) -> image::DynamicImage {
    let (w, h) = (rgb.width(), rgb.height());
    let max_trim_y = h / 4;
    let max_trim_x = w / 4;
    let is_black_row = |y: u32| -> bool {
        let mut sum: u64 = 0;
        let step = (w / 48).max(1);
        let mut count: u64 = 0;
        let mut x = 0;
        while x < w {
            let p = rgb.get_pixel(x, y).0;
            sum += p[0].max(p[1]).max(p[2]) as u64;
            count += 1;
            x += step;
        }
        count > 0 && (sum / count) < 16
    };
    let is_black_col = |x: u32, y0: u32, y1: u32| -> bool {
        let mut sum: u64 = 0;
        let span = y1.saturating_sub(y0);
        let step = (span / 48).max(1);
        let mut count: u64 = 0;
        let mut y = y0;
        while y < y1 {
            let p = rgb.get_pixel(x, y).0;
            sum += p[0].max(p[1]).max(p[2]) as u64;
            count += 1;
            y += step;
        }
        count > 0 && (sum / count) < 16
    };

    let mut top = 0u32;
    while top < max_trim_y && is_black_row(top) {
        top += 1;
    }
    let mut bottom = h;
    while h - bottom < max_trim_y && bottom > top + 16 && is_black_row(bottom - 1) {
        bottom -= 1;
    }
    let mut left = 0u32;
    while left < max_trim_x && is_black_col(left, top, bottom) {
        left += 1;
    }
    let mut right = w;
    while w - right < max_trim_x && right > left + 16 && is_black_col(right - 1, top, bottom) {
        right -= 1;
    }

    let cw = right.saturating_sub(left);
    let ch = bottom.saturating_sub(top);
    let dyn_img = image::DynamicImage::ImageRgb8(rgb.clone());
    if cw >= 32 && ch >= 32 && (left > 0 || top > 0 || right < w || bottom < h) {
        dyn_img.crop_imm(left, top, cw, ch)
    } else {
        dyn_img
    }
}

/// Fetch, validate, trim YouTube letterbox bars, center-crop to square, and always re-encode
/// cover art as RGB8 JPEG. Rejects HTTP errors and YouTube's 120x90 grey 404 placeholder JPEG.
fn fetch_square_jpeg_artwork(url: &str) -> Option<Vec<u8>> {
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .ok()?;
    let resp = client.get(url).send().ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let raw = resp.bytes().ok()?;
    if raw.len() < 1024 {
        return None;
    }
    let img = image::load_from_memory(&raw).ok()?;
    let (w, h) = (img.width(), img.height());
    // YouTube returns a 120x90 grey placeholder JPEG when a thumbnail URL is missing
    if w == 0 || h == 0 || (w <= 120 && h <= 90) {
        return None;
    }
    let trimmed = trim_letterbox_bars(&img.to_rgb8());
    let (tw, th) = (trimmed.width(), trimmed.height());
    let side = tw.min(th);
    let cropped = if tw != th {
        trimmed.crop_imm((tw - side) / 2, (th - side) / 2, side, side)
    } else {
        trimmed
    };
    let mut cur = Cursor::new(Vec::new());
    cropped.write_to(&mut cur, image::ImageFormat::Jpeg).ok()?;
    Some(cur.into_inner())
}

/// Locate the downloaded audio file inside the isolated staging directory.
/// Checks yt-dlp's UTF-8 --print-to-file manifest first, then falls back to scanning stage_dir.
fn find_staged_audio(stage_dir: &Path, manifest_path: &Path) -> Option<PathBuf> {
    if let Ok(contents) = fs::read_to_string(manifest_path) {
        for line in contents.lines().rev() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed == "NA" {
                continue;
            }
            let p = PathBuf::from(trimmed);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    // Fallback: scan staging directory directly (completely immune to stdout/codepage issues)
    let mut candidates: Vec<(u64, PathBuf)> = Vec::new();
    if let Ok(entries) = fs::read_dir(stage_dir) {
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
            if matches!(
                ext.as_str(),
                "" | "part" | "ytdl" | "tmp" | "jpg" | "jpeg" | "png" | "webp" | "json" | "txt" | "lrc"
            ) {
                continue;
            }
            let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
            if size > 0 {
                candidates.push((size, p));
            }
        }
    }
    candidates.sort_by(|a, b| b.0.cmp(&a.0));
    candidates.into_iter().next().map(|(_, p)| p)
}

fn dir_total_bytes(dir: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    entries
        .flatten()
        .filter_map(|e| e.metadata().ok())
        .filter(|m| m.is_file())
        .map(|m| m.len())
        .sum()
}

/// Run a child process with cancellation, inactivity stall detection (based on staging folder
/// growth), and a hard wall-clock cap—terminating the entire process tree on cancel/timeout.
fn run_cmd_monitored(
    cmd: &mut Command,
    watch_dir: Option<&Path>,
    inactivity_timeout: Duration,
    hard_timeout: Duration,
    cancel: &AtomicBool,
    label: &str,
) -> Result<Output, String> {
    if cancel.load(Ordering::Relaxed) {
        return Err("cancelled".to_string());
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| format!("{label} launch: {e}"))?;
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

    let started = Instant::now();
    let mut last_progress = Instant::now();
    let mut last_check = Instant::now();
    let mut last_bytes = watch_dir.map(dir_total_bytes).unwrap_or(0);

    let status = loop {
        if cancel.load(Ordering::Relaxed) {
            kill_process_tree(&mut child);
            drop(out_handle);
            drop(err_handle);
            return Err("cancelled".to_string());
        }
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) => {
                if let Some(dir) = watch_dir {
                    if last_check.elapsed() >= Duration::from_secs(1) {
                        last_check = Instant::now();
                        let now_bytes = dir_total_bytes(dir);
                        if now_bytes != last_bytes {
                            last_bytes = now_bytes;
                            last_progress = Instant::now();
                        }
                    }
                }
                if started.elapsed() >= hard_timeout {
                    kill_process_tree(&mut child);
                    drop(out_handle);
                    drop(err_handle);
                    return Err(format!("{label} exceeded time limit"));
                }
                if last_progress.elapsed() >= inactivity_timeout {
                    kill_process_tree(&mut child);
                    drop(out_handle);
                    drop(err_handle);
                    return Err(format!("{label} stalled (no progress)"));
                }
                thread::sleep(Duration::from_millis(50));
            }
            Err(e) => {
                kill_process_tree(&mut child);
                drop(out_handle);
                drop(err_handle);
                return Err(format!("{label} wait failed: {e}"));
            }
        }
    };

    let stdout = out_handle.join().unwrap_or_default();
    let stderr = err_handle.join().unwrap_or_default();
    Ok(Output { status, stdout, stderr })
}

/// Fallback metadata embedding via FFmpeg stream-copy for containers Lofty cannot tag (e.g., .webm).
fn fallback_ffmpeg_tag(path: &Path, t: &Track, cancel: &AtomicBool) -> bool {
    let Some(ffmpeg) = ffmpeg_path() else {
        return false;
    };
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("mka");
    let tmp_out = path.with_file_name(format!("tagged.{ext}"));
    let mut cmd = Command::new(ffmpeg);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    cmd.args(["-y", "-v", "error", "-i"])
        .arg(path)
        .args(["-c", "copy"]);
    if !t.title.is_empty() {
        cmd.args(["-metadata", &format!("title={}", t.title)]);
    }
    if !t.artist.is_empty() {
        cmd.args(["-metadata", &format!("artist={}", t.artist)]);
    }
    let album_artist = if t.albumartist.is_empty() {
        &t.artist
    } else {
        &t.albumartist
    };
    if !album_artist.is_empty() {
        cmd.args(["-metadata", &format!("album_artist={album_artist}")]);
    }
    if !t.album.is_empty() {
        cmd.args(["-metadata", &format!("album={}", t.album)]);
    }
    if !t.genre.is_empty() {
        cmd.args(["-metadata", &format!("genre={}", t.genre)]);
    }
    if t.year > 0 {
        cmd.args(["-metadata", &format!("date={}", t.year)]);
    }
    cmd.arg(&tmp_out);
    if run_cmd_monitored(
        &mut cmd,
        None,
        Duration::from_secs(60),
        Duration::from_secs(120),
        cancel,
        "ffmpeg tag",
    )
        .map(|o| o.status.success())
        .unwrap_or(false)
        && tmp_out.is_file()
    {
        if fs::rename(&tmp_out, path).is_ok() {
            return true;
        }
    }
    let _ = fs::remove_file(&tmp_out);
    false
}

/// Verify that written tags actually persisted by reading them back from disk.
fn verify_tags_written(path: &Path, expected: &Track) -> bool {
    let read_back = read_tags(path, "");
    let title_ok = expected.title.trim().is_empty()
        || read_back.title.trim().eq_ignore_ascii_case(expected.title.trim());
    let artist_ok = expected.artist.trim().is_empty()
        || !read_back.artist.trim().is_empty();
    title_ok && artist_ok
}

/// Choose a non-destructive destination path in `dest_dir`, appending ` (2)`, ` (3)`, ...
/// if a file with the same name already exists.
fn unique_destination_path(dest_dir: &Path, base: &str, ext: &str) -> PathBuf {
    let first = dest_dir.join(format!("{base}.{ext}"));
    if !first.exists() {
        return first;
    }
    for n in 2..=999 {
        let candidate = dest_dir.join(format!("{base} ({n}).{ext}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    let seq = STAGE_SEQ.fetch_add(1, Ordering::Relaxed);
    dest_dir.join(format!("{base} ({seq}).{ext}"))
}

/// Atomically move a completed file from staging into `dest`.
/// Falls back to a cancellable 64 KB chunked copy into a `.beats_part` temp file then atomic rename,
/// guaranteeing zero half-copied files remain if the user cancels mid-transfer.
fn move_to_destination(src: &Path, dest: &Path, cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(Ordering::Relaxed) {
        return Err("cancelled".to_string());
    }
    if fs::rename(src, dest).is_ok() {
        return Ok(());
    }
    let part_name = format!(
        "{}.beats_part",
        dest.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("track")
    );
    let part_path = dest.with_file_name(part_name);
    let copy_res: Result<(), String> = (|| {
        let mut reader = fs::File::open(src)
            .map_err(|e| format!("failed to open staged file: {e}"))?;
        let mut writer = fs::File::create(&part_path)
            .map_err(|e| format!("failed to create destination part file: {e}"))?;
        let mut buf = [0u8; 64 * 1024];
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err("cancelled".to_string());
            }
            let n = reader
                .read(&mut buf)
                .map_err(|e| format!("failed to read staged file: {e}"))?;
            if n == 0 {
                break;
            }
            writer
                .write_all(&buf[..n])
                .map_err(|e| format!("failed to write downloaded file: {e}"))?;
        }
        writer
            .flush()
            .map_err(|e| format!("failed to flush downloaded file: {e}"))?;
        Ok(())
    })();
    if let Err(e) = copy_res {
        let _ = fs::remove_file(&part_path);
        return Err(e);
    }
    if cancel.load(Ordering::Relaxed) {
        let _ = fs::remove_file(&part_path);
        return Err("cancelled".to_string());
    }
    if let Err(e) = fs::rename(&part_path, dest) {
        let _ = fs::remove_file(&part_path);
        return Err(format!("failed to finalize downloaded file: {e}"));
    }
    let _ = fs::remove_file(src);
    Ok(())
}

/// Returns `(final_local_path, tags_incomplete, no_cover_art)`.
fn run_one_download(
    t: &Track,
    dest_dir: &PathBuf,
    format: &str,
    cookies: &str,
    cancel: &AtomicBool,
) -> Result<(PathBuf, bool, bool), String> {
    let bin = ytdlp_path().ok_or_else(|| "yt-dlp not found".to_string())?;
    let has_ffmpeg = ffmpeg_path().is_some();

    fs::create_dir_all(dest_dir)
        .map_err(|e| format!("cannot create download folder: {e}"))?;

    // Stage outside dest_dir in temp_dir/beats_dl_stage so the library file watcher
    // never fires on intermediate yt-dlp/ffmpeg writes and directory scan always finds the file.
    let seq = STAGE_SEQ.fetch_add(1, Ordering::Relaxed);
    let stage_dir = std::env::temp_dir()
        .join("beats_dl_stage")
        .join(format!("job_{}_{}", std::process::id(), seq));
    fs::create_dir_all(&stage_dir)
        .map_err(|e| format!("cannot create staging folder: {e}"))?;
    let _guard = TempDirGuard(stage_dir.clone());

    let out_template = stage_dir.join("track.%(ext)s");
    let manifest_path = stage_dir.join("filepath.txt");

    let target = if t.source == "spotify" || t.url.as_deref().unwrap_or("").is_empty() {
        format!("ytsearch1:{} - {} audio", t.artist, t.title)
    } else {
        t.url.clone().unwrap_or_default()
    };

    let run_cmd = |use_fallback_client: bool| -> Result<std::process::Output, String> {
        let mut cmd = Command::new(&bin);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        cmd.args(["--no-warnings", "--no-playlist", "--no-cache-dir"]);
        if let Some(rt) = js_runtime_arg() {
            cmd.args(["--js-runtimes", &rt]);
        }
        if use_fallback_client {
            cmd.args([
                "--extractor-args",
                "youtube:player_client=android_vr,android,ios,mweb",
                "-f",
                "bestaudio[ext=m4a]/bestaudio/best/18",
            ]);
        } else {
            cmd.args(["-f", "bestaudio[ext=m4a]/bestaudio/best"]);
        }
        cmd.args([
            "-o",
            &out_template.to_string_lossy(),
            "--print-to-file",
            "after_move:filepath",
            &manifest_path.to_string_lossy(),
        ]);
        if has_ffmpeg && format != "native" {
            cmd.args(["-x", "--audio-format", format]);
            if format == "mp3" {
                cmd.args(["--audio-quality", "320K"]);
            }
        }
        if !use_fallback_client && !cookies.is_empty() && cookies != "none" {
            cmd.args(["--cookies-from-browser", cookies]);
        }
        cmd.arg("--").arg(&target);
        run_cmd_monitored(
            &mut cmd,
            Some(&stage_dir),
            Duration::from_secs(90),
            Duration::from_secs(1800),
            cancel,
            "yt-dlp download",
        )
    };

    let first_res = run_cmd(false);
    let first_ok = matches!(&first_res, Ok(o) if o.status.success());
    if !first_ok {
        if cancel.load(Ordering::Relaxed) {
            return Err("cancelled".to_string());
        }
        if let Ok(entries) = fs::read_dir(&stage_dir) {
            for entry in entries.flatten() {
                let _ = fs::remove_file(entry.path());
            }
        }
        match run_cmd(true) {
            Ok(fb) if fb.status.success() => {}
            Ok(fb) => {
                let fb_err = String::from_utf8_lossy(&fb.stderr);
                if !fb_err.trim().is_empty() {
                    return Err(extract_ytdlp_error(&fb_err));
                }
                return Err(match first_res {
                    Ok(o) => extract_ytdlp_error(&String::from_utf8_lossy(&o.stderr)),
                    Err(e) => e,
                });
            }
            Err(fb_err) => {
                if cancel.load(Ordering::Relaxed) || fb_err == "cancelled" {
                    return Err("cancelled".to_string());
                }
                return Err(fb_err);
            }
        }
    }

    if cancel.load(Ordering::Relaxed) {
        return Err("cancelled".to_string());
    }
    let staged_path = find_staged_audio(&stage_dir, &manifest_path)
        .ok_or_else(|| "downloaded file not found".to_string())?;

    // Fetch letterbox-trimmed square JPEG artwork (with timeout, status check, and 404 filter)
    let expected_artwork = t.thumb.as_deref().is_some_and(|u| !u.trim().is_empty());
    let art_bytes = if cancel.load(Ordering::Relaxed) {
        return Err("cancelled".to_string());
    } else {
        t.thumb.as_deref().and_then(fetch_square_jpeg_artwork)
    };
    if cancel.load(Ordering::Relaxed) {
        return Err("cancelled".to_string());
    }
    let mut no_cover_art = expected_artwork && art_bytes.is_none();

    let album_artist = if t.albumartist.is_empty() {
        t.artist.clone()
    } else {
        t.albumartist.clone()
    };
    let mut patch = TagPatch {
        title: Some(t.title.clone()),
        artist: Some(t.artist.clone()),
        albumartist: Some(album_artist),
        album: Some(t.album.clone()),
        genre: if t.genre.is_empty() {
            None
        } else {
            Some(t.genre.clone())
        },
        year: if t.year > 0 { Some(t.year) } else { None },
        artwork: art_bytes.map(Some),
        ..Default::default()
    };

    let had_artwork = patch.artwork.is_some();
    let mut tagged_ok = write_tags(&staged_path, &patch).is_ok();
    let mut used_ffmpeg_fallback = false;
    if !tagged_ok && patch.artwork.is_some() {
        patch.artwork = None;
        no_cover_art = true;
        tagged_ok = write_tags(&staged_path, &patch).is_ok();
    }
    if !tagged_ok {
        tagged_ok = fallback_ffmpeg_tag(&staged_path, t, cancel);
        used_ffmpeg_fallback = tagged_ok;
        if had_artwork {
            no_cover_art = true;
        }
    }
    if cancel.load(Ordering::Relaxed) {
        return Err("cancelled".to_string());
    }
    // Skip Lofty read-back verification when FFmpeg fallback succeeded (e.g. native .webm).
    let tags_incomplete = if used_ffmpeg_fallback {
        false
    } else {
        !tagged_ok || !verify_tags_written(&staged_path, t)
    };

    let ext = staged_path
        .extension()
        .and_then(|e| e.to_str())
        .filter(|e| !e.is_empty())
        .unwrap_or("m4a");
    let raw_stem = if t.artist.trim().is_empty() {
        t.title.clone()
    } else {
        format!("{} - {}", t.artist, t.title)
    };
    let base = sanitize_name(&raw_stem);
    let final_path = unique_destination_path(dest_dir, &base, ext);

    move_to_destination(&staged_path, &final_path, cancel)?;

    Ok((final_path, tags_incomplete, no_cover_art))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_handles_unicode_percent_and_reserved_names() {
        assert_eq!(
            sanitize_name("100% Ünïcode… / Artist: \"Test\"?..."),
            "100% Ünïcode… _ Artist_ _Test__"
        );
        assert_eq!(sanitize_name("CON"), "_CON");
        assert_eq!(sanitize_name("   ...   "), "Unknown Track");
        let long = "a".repeat(200);
        assert_eq!(sanitize_name(&long).chars().count(), 140);
    }

    #[test]
    fn staged_discovery_finds_audio_via_manifest_and_scan_fallback() {
        let dir = std::env::temp_dir().join(format!(
            "beats_dl_unit_test_{}",
            STAGE_SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let _guard = TempDirGuard(dir.clone());
        fs::create_dir_all(&dir).unwrap();

        let audio = dir.join("track.m4a");
        fs::write(&audio, b"fake audio bytes").unwrap();
        let manifest = dir.join("filepath.txt");

        // Case 1: manifest missing -> directory scan fallback finds track.m4a
        assert_eq!(find_staged_audio(&dir, &manifest), Some(audio.clone()));

        // Case 2: manifest contains UTF-8 path -> direct manifest hit
        fs::write(&manifest, format!("{}\n", audio.to_string_lossy())).unwrap();
        assert_eq!(find_staged_audio(&dir, &manifest), Some(audio));
    }

    #[test]
    fn unique_destination_appends_counter_without_overwriting() {
        let dir = std::env::temp_dir().join(format!(
            "beats_dl_uniq_test_{}",
            STAGE_SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let _guard = TempDirGuard(dir.clone());
        fs::create_dir_all(&dir).unwrap();

        let p1 = unique_destination_path(&dir, "100% Ünïcode…", "m4a");
        assert_eq!(p1, dir.join("100% Ünïcode….m4a"));
        fs::write(&p1, b"v1").unwrap();

        let p2 = unique_destination_path(&dir, "100% Ünïcode…", "m4a");
        assert_eq!(p2, dir.join("100% Ünïcode… (2).m4a"));
    }

    #[test]
    fn trim_letterbox_removes_youtube_hqdefault_black_bars() {
        // 480x360 with 45px black bars top & bottom (classic YouTube hqdefault)
        let mut img = image::RgbImage::from_pixel(480, 360, image::Rgb([0, 0, 0]));
        for y in 45..315 {
            for x in 0..480 {
                img.put_pixel(x, y, image::Rgb([200, 120, 60]));
            }
        }
        let trimmed = trim_letterbox_bars(&img);
        assert_eq!(trimmed.width(), 480);
        assert_eq!(trimmed.height(), 270);
    }

    #[test]
    fn parse_stage_pid_extracts_pid() {
        assert_eq!(parse_stage_pid("job_12345_1"), Some(12345));
        assert_eq!(parse_stage_pid("other_dir"), None);
    }
}
