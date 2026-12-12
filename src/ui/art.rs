//! Bounded single-worker async cover artwork loader & true-LRU texture cache
//! (max 96 thumbnails @ 128px ≈ 6 MB total RAM; zero thread storms or cache thrashing).
use crate::library::db::Track;
use crate::library::tags::{find_folder_art, get_embedded_art};
use egui::{ColorImage, Context, TextureHandle, TextureOptions};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;

const MAX_CACHED_TEXTURES: usize = 96;
const MAX_PENDING_JOBS: usize = 16;
const MAX_MISSING_ENTRIES: usize = 2048;
const THUMB_DIM: u32 = 128;

struct ArtJob {
    id: i64,
    path: String,
    source: String,
    thumb: Option<String>,
    folder_art_names: String,
}

struct WorkerQueue {
    pending: VecDeque<ArtJob>,
    ctx: Option<Context>,
}

struct CacheEntry {
    tex: TextureHandle,
    last_used: u64,
}

pub struct ArtCache {
    textures: HashMap<i64, CacheEntry>,
    lru_tick: u64,
    in_flight: HashSet<i64>,
    missing: HashSet<i64>,
    queue: Arc<(Mutex<WorkerQueue>, Condvar)>,
    rx: Receiver<(i64, Option<ColorImage>)>,
}

impl ArtCache {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        let queue = Arc::new((
            Mutex::new(WorkerQueue {
                pending: VecDeque::with_capacity(MAX_PENDING_JOBS),
                ctx: None,
            }),
            Condvar::new(),
        ));
        let worker_q = Arc::clone(&queue);
        let _ = thread::Builder::new()
            .name("beats-art-worker".into())
            .spawn(move || {
                let (lock, cvar) = &*worker_q;
                loop {
                    let (job, wake_ctx) = {
                        let mut q = match lock.lock() {
                            Ok(g) => g,
                            Err(e) => e.into_inner(),
                        };
                        while q.pending.is_empty() {
                            q = match cvar.wait(q) {
                                Ok(g) => g,
                                Err(e) => e.into_inner(),
                            };
                        }
                        // Pop from the back (LIFO) so the most recently visible covers decode first
                        // when the user scrolls rapidly through large libraries.
                        let job = q.pending.pop_back().unwrap();
                        (job, q.ctx.clone())
                    };
                    let color_img = decode_job_thumb(&job);
                    if tx.send((job.id, color_img)).is_err() {
                        break;
                    }
                    if let Some(ctx) = wake_ctx {
                        ctx.request_repaint();
                    }
                }
            });

        Self {
            textures: HashMap::with_capacity(MAX_CACHED_TEXTURES),
            lru_tick: 0,
            in_flight: HashSet::new(),
            missing: HashSet::new(),
            queue,
            rx,
        }
    }

    pub fn invalidate(&mut self, track_id: i64) {
        self.textures.remove(&track_id);
        self.missing.remove(&track_id);
    }

    /// Release cached cover textures when minimized/idle, optionally keeping only the active track.
    pub fn trim_to(&mut self, keep_id: Option<i64>) {
        self.textures.retain(|&k, _| Some(k) == keep_id);
        self.missing.clear();
        if let Ok(mut q) = self.queue.0.lock() {
            while let Some(dropped) = q.pending.pop_front() {
                self.in_flight.remove(&dropped.id);
            }
        }
    }

    pub fn poll(&mut self, ctx: &Context) {
        if let Ok(mut q) = self.queue.0.lock() {
            if q.ctx.is_none() {
                q.ctx = Some(ctx.clone());
            }
        }
        while let Ok((id, img_opt)) = self.rx.try_recv() {
            self.in_flight.remove(&id);
            if let Some(img) = img_opt {
                let tex = ctx.load_texture(format!("art_{id}"), img, TextureOptions::LINEAR);
                while self.textures.len() >= MAX_CACHED_TEXTURES {
                    let lru_key = self
                        .textures
                        .iter()
                        .min_by_key(|(_, entry)| entry.last_used)
                        .map(|(&k, _)| k);
                    if let Some(lru_key) = lru_key {
                        self.textures.remove(&lru_key);
                    } else {
                        break;
                    }
                }
                self.lru_tick = self.lru_tick.wrapping_add(1);
                self.textures.insert(
                    id,
                    CacheEntry {
                        tex,
                        last_used: self.lru_tick,
                    },
                );
            } else {
                if self.missing.len() >= MAX_MISSING_ENTRIES {
                    self.missing.clear();
                }
                self.missing.insert(id);
            }
        }
    }

    pub fn get(&mut self, track: &Track, folder_art_names: &str) -> Option<&TextureHandle> {
        if let Some(entry) = self.textures.get_mut(&track.id) {
            self.lru_tick = self.lru_tick.wrapping_add(1);
            entry.last_used = self.lru_tick;
            return Some(&entry.tex);
        }
        if !self.in_flight.contains(&track.id) && !self.missing.contains(&track.id) {
            let (lock, cvar) = &*self.queue;
            if let Ok(mut q) = lock.lock() {
                // Drop oldest stale off-screen job when the queue is full so scrolling fast
                // never builds an unbounded backlog.
                while q.pending.len() >= MAX_PENDING_JOBS {
                    if let Some(evicted) = q.pending.pop_front() {
                        self.in_flight.remove(&evicted.id);
                    } else {
                        break;
                    }
                }
                q.pending.push_back(ArtJob {
                    id: track.id,
                    path: track.path.clone(),
                    source: track.source.clone(),
                    thumb: track.thumb.clone(),
                    folder_art_names: folder_art_names.to_string(),
                });
                self.in_flight.insert(track.id);
                cvar.notify_one();
            }
        }
        None
    }
}

fn decode_job_thumb(job: &ArtJob) -> Option<ColorImage> {
    let bytes = if job.source == "local" && !job.path.is_empty() {
        let p = Path::new(&job.path);
        get_embedded_art(p).or_else(|| {
            find_folder_art(p, &job.folder_art_names).and_then(|fp| std::fs::read(fp).ok())
        })
    } else {
        job.thumb.as_deref().and_then(|u| {
            reqwest::blocking::get(u)
                .ok()
                .and_then(|r| r.bytes().ok())
                .map(|b| b.to_vec())
        })
    }?;
    decode_square_thumb(&bytes, THUMB_DIM)
}

pub fn decode_square_thumb(raw: &[u8], max_dim: u32) -> Option<ColorImage> {
    let img = image::load_from_memory(raw).ok()?;
    let resized = img
        .resize(max_dim, max_dim, image::imageops::FilterType::Triangle)
        .to_rgba8();
    drop(img);
    let (w, h) = resized.dimensions();
    Some(ColorImage::from_rgba_unmultiplied(
        [w as usize, h as usize],
        resized.as_raw(),
    ))
}

/// Extract/fetch the active track's cover art and write a lightweight 300x300 JPEG to a single
/// overwritten temp file so Windows SMTC can display live Now Playing artwork with minimal footprint.
pub fn export_smtc_cover(track: &Track, folder_art_names: &str) -> Option<String> {
    let bytes = if track.source == "local" && !track.path.is_empty() {
        let p = Path::new(&track.path);
        get_embedded_art(p).or_else(|| {
            find_folder_art(p, folder_art_names).and_then(|fp| std::fs::read(fp).ok())
        })
    } else {
        track.thumb.as_deref().and_then(|u| {
            reqwest::blocking::get(u)
                .ok()
                .and_then(|r| r.bytes().ok())
                .map(|b| b.to_vec())
        })
    }?;
    let img = image::load_from_memory(&bytes).ok()?;
    let resized = img
        .resize(300, 300, image::imageops::FilterType::Triangle)
        .to_rgb8();
    let tmp_dir = std::env::temp_dir();
    let out_name = format!("beats_smtc_{}.jpg", track.id);
    let out_path = tmp_dir.join(&out_name);
    // Clean up any previous track's SMTC cover file so temp storage stays ~20 KB
    if let Ok(entries) = std::fs::read_dir(&tmp_dir) {
        for e in entries.flatten() {
            let fname = e.file_name();
            let s = fname.to_string_lossy();
            if s.starts_with("beats_smtc_") && s.ends_with(".jpg") && s != out_name {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    resized.save_with_format(&out_path, image::ImageFormat::Jpeg).ok()?;
    // souvlaki strips "file://" and hands the remainder to WinRT StorageFile::GetFileFromPathAsync,
    // which requires a native Windows path with backslashes and no leading slash (file://C:\...).
    #[cfg(windows)]
    {
        Some(format!("file://{}", out_path.display()))
    }
    #[cfg(not(windows))]
    {
        Some(format!("file://{}", out_path.to_string_lossy()))
    }
}

/// Remove any temporary SMTC cover file on application exit so zero temp storage remains.
pub fn cleanup_smtc_covers() {
    let tmp_dir = std::env::temp_dir();
    if let Ok(entries) = std::fs::read_dir(&tmp_dir) {
        for e in entries.flatten() {
            let fname = e.file_name();
            let s = fname.to_string_lossy();
            if s.starts_with("beats_smtc_") && s.ends_with(".jpg") {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}
