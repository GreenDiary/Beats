//! Async cover artwork loader & RAM-bounded LRU/FIFO texture cache (max 32 thumbnails @ 192px).
use crate::library::db::Track;
use crate::library::tags::{find_folder_art, get_embedded_art};
use egui::{ColorImage, Context, TextureHandle, TextureOptions};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

const MAX_CACHED_TEXTURES: usize = 32;

pub struct ArtCache {
    textures: HashMap<i64, TextureHandle>,
    order: VecDeque<i64>,
    in_flight: HashSet<i64>,
    missing: HashSet<i64>,
    tx: Sender<(i64, Option<ColorImage>)>,
    rx: Receiver<(i64, Option<ColorImage>)>,
}

impl ArtCache {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            textures: HashMap::new(),
            order: VecDeque::new(),
            in_flight: HashSet::new(),
            missing: HashSet::new(),
            tx,
            rx,
        }
    }

    pub fn invalidate(&mut self, track_id: i64) {
        self.textures.remove(&track_id);
        self.order.retain(|&k| k != track_id);
        self.missing.remove(&track_id);
    }

    /// Release cached cover textures when minimized/idle, optionally keeping only the active track.
    pub fn trim_to(&mut self, keep_id: Option<i64>) {
        self.textures.retain(|&k, _| Some(k) == keep_id);
        self.order.retain(|&k| Some(k) == keep_id);
        self.missing.clear();
    }

    pub fn poll(&mut self, ctx: &Context) {
        while let Ok((id, img_opt)) = self.rx.try_recv() {
            self.in_flight.remove(&id);
            if let Some(img) = img_opt {
                let tex = ctx.load_texture(format!("art_{id}"), img, TextureOptions::LINEAR);
                while self.textures.len() >= MAX_CACHED_TEXTURES {
                    if let Some(old_id) = self.order.pop_front() {
                        self.textures.remove(&old_id);
                    } else {
                        break;
                    }
                }
                self.textures.insert(id, tex);
                self.order.push_back(id);
            } else {
                self.missing.insert(id);
            }
        }
    }

    pub fn get(&mut self, track: &Track, folder_art_names: &str) -> Option<&TextureHandle> {
        if self.textures.contains_key(&track.id) {
            return self.textures.get(&track.id);
        }
        if !self.in_flight.contains(&track.id) && !self.missing.contains(&track.id) {
            self.in_flight.insert(track.id);
            let id = track.id;
            let path = track.path.clone();
            let source = track.source.clone();
            let thumb = track.thumb.clone();
            let names = folder_art_names.to_string();
            let tx = self.tx.clone();
            thread::spawn(move || {
                let bytes = if source == "local" && !path.is_empty() {
                    let p = Path::new(&path);
                    get_embedded_art(p).or_else(|| {
                        find_folder_art(p, &names).and_then(|fp| std::fs::read(fp).ok())
                    })
                } else {
                    thumb.as_deref().and_then(|u| {
                        reqwest::blocking::get(u)
                            .ok()
                            .and_then(|r| r.bytes().ok())
                            .map(|b| b.to_vec())
                    })
                };
                let color_img = bytes.and_then(|raw| decode_square_thumb(&raw, 192));
                let _ = tx.send((id, color_img));
            });
        }
        None
    }
}

pub fn decode_square_thumb(raw: &[u8], max_dim: u32) -> Option<ColorImage> {
    let img = image::load_from_memory(raw).ok()?;
    let resized = img.thumbnail(max_dim, max_dim).to_rgba8();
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
    let resized = img.thumbnail(300, 300).to_rgb8();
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
