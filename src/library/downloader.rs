//! Concurrent 3-worker offline track downloader via yt-dlp (+ optional FFmpeg conversion)
//! with automatic metadata/artwork tagging and stream-to-local library replacement.
use crate::config::Settings;
use crate::library::db::{Library, Track};
use crate::library::streaming::{extract_ytdlp_error, ffmpeg_path, js_runtime_arg, ytdlp_path};
use crate::library::tags::{read_tags, write_tags, TagPatch};
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;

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
    },
}

pub struct Downloader {
    lib: Library,
    queue: Arc<Mutex<VecDeque<(Track, PathBuf, String, String)>>>,
    states: Arc<Mutex<HashMap<String, DownloadStatus>>>,
    active_workers: Arc<Mutex<usize>>,
    tx: Sender<DownloadEvent>,
    rx: Receiver<DownloadEvent>,
}

impl Downloader {
    pub fn new(lib: Library) -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            lib,
            queue: Arc::new(Mutex::new(VecDeque::new())),
            states: Arc::new(Mutex::new(HashMap::new())),
            active_workers: Arc::new(Mutex::new(0)),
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
            let tx = self.tx.clone();

            thread::Builder::new()
                .name("beats-dl".into())
                .spawn(move || {
                    let mut current = Some((track, dest_dir, fmt, cookies));
                    while let Some((t, dir, format, ck)) = current {
                        if let Ok(mut st) = states.lock() {
                            st.insert(t.path.clone(), DownloadStatus::Downloading);
                        }
                        let _ = tx.send(DownloadEvent::Started(t.title.clone()));
                        let _ = tx.send(DownloadEvent::Updated(
                            t.path.clone(),
                            DownloadStatus::Downloading,
                        ));

                        match run_one_download(&t, &dir, &format, &ck) {
                            Ok(local_path) => {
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
                                });
                            }
                            Err(err) => {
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
                    if let Ok(mut a) = active_arc.lock() {
                        *a = a.saturating_sub(1);
                    }
                })
                .ok();
        }
    }
}

fn sanitize_name(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            _ => c,
        })
        .collect::<String>()
        .trim()
        .to_string()
}

fn run_one_download(
    t: &Track,
    dest_dir: &PathBuf,
    format: &str,
    cookies: &str,
) -> Result<PathBuf, String> {
    let bin = ytdlp_path().ok_or_else(|| "yt-dlp not found".to_string())?;
    let has_ffmpeg = ffmpeg_path().is_some();
    let base = sanitize_name(&format!("{} - {}", t.artist, t.title));
    let out_template = dest_dir.join(format!("{base}.%(ext)s"));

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
        cmd.args(["--no-warnings", "--no-playlist"]);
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
            "--print",
            "after_move:filepath",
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
        cmd.arg("--")
            .arg(&target)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        cmd.output().map_err(|e| format!("yt-dlp launch: {e}"))
    };

    let first_out = run_cmd(false)?;
    let out = if first_out.status.success() {
        first_out
    } else {
        match run_cmd(true) {
            Ok(fb) if fb.status.success() => fb,
            _ => {
                let err = String::from_utf8_lossy(&first_out.stderr);
                return Err(extract_ytdlp_error(&err));
            }
        }
    };
    let filepath = String::from_utf8_lossy(&out.stdout)
        .lines()
        .last()
        .unwrap_or("")
        .trim()
        .to_string();
    let final_path = PathBuf::from(&filepath);
    if !final_path.exists() {
        return Err("downloaded file not found".into());
    }

    // Fetch thumbnail artwork if available and write tags
    let art_bytes = t.thumb.as_deref().and_then(|u| {
        reqwest::blocking::get(u)
            .ok()
            .and_then(|r| r.bytes().ok())
            .map(|b| b.to_vec())
    });
    let _ = write_tags(
        &final_path,
        &TagPatch {
            title: Some(t.title.clone()),
            artist: Some(t.artist.clone()),
            albumartist: Some(if t.albumartist.is_empty() {
                t.artist.clone()
            } else {
                t.albumartist.clone()
            }),
            album: Some(t.album.clone()),
            artwork: art_bytes.map(Some),
            ..Default::default()
        },
    );

    Ok(final_path)
}
