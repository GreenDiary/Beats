//! Background folder scanner and live filesystem watcher.
use crate::config::is_audio_ext;
use crate::library::db::Library;
use crate::library::tags::read_tags;
#[cfg(feature = "desktop-watch")]
use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};
use std::collections::HashSet;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::thread;
use std::time::UNIX_EPOCH;
use walkdir::WalkDir;

#[derive(Debug, Clone)]
pub enum ScanEvent {
    Started,
    Progress { done: usize, total: usize },
    Finished { added: usize, updated: usize },
}

pub struct Scanner {
    lib: Library,
    tx: Sender<ScanEvent>,
    rx: Receiver<ScanEvent>,
    running: Arc<AtomicBool>,
    cancel: Arc<AtomicBool>,
    #[cfg(feature = "desktop-watch")]
    _watcher: Option<RecommendedWatcher>,
    fs_dirty: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
}

impl Scanner {
    pub fn new(lib: Library) -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            lib,
            tx,
            rx,
            running: Arc::new(AtomicBool::new(false)),
            cancel: Arc::new(AtomicBool::new(false)),
            #[cfg(feature = "desktop-watch")]
            _watcher: None,
            fs_dirty: Arc::new(AtomicBool::new(false)),
            paused: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::Relaxed)
    }

    pub fn poll_events(&mut self) -> Vec<ScanEvent> {
        let mut out = Vec::new();
        while let Ok(ev) = self.rx.try_recv() {
            out.push(ev);
        }
        out
    }

    pub fn set_paused(&self, paused: bool) {
        let was_paused = self.paused.swap(paused, Ordering::SeqCst);
        if was_paused && !paused {
            // Queue one clean rescan after unpausing so changes during the batch are never lost.
            self.fs_dirty.store(true, Ordering::Relaxed);
        }
    }

    pub fn take_fs_dirty(&self) -> bool {
        if self.paused.load(Ordering::Relaxed) {
            // Withhold rescan while paused without losing the dirty flag.
            return false;
        }
        self.fs_dirty.swap(false, Ordering::Relaxed)
    }

    /// Removes orphaned `.beats_tag_tmp_*` files left behind by an abrupt crash.
    pub fn sweep_stale_tag_temps(&self) {
        let folders: Vec<String> = self.lib.list_folders().into_iter().map(|(p, _)| p).collect();
        if folders.is_empty() {
            return;
        }
        thread::spawn(move || {
            for folder in folders {
                let root = Path::new(&folder);
                if !root.exists() {
                    continue;
                }
                for entry in WalkDir::new(root).into_iter().flatten() {
                    if !entry.file_type().is_file() {
                        continue;
                    }
                    if let Some(name) = entry.file_name().to_str() {
                        if name.contains(".beats_tag_tmp_") {
                            let is_stale = entry
                                .metadata()
                                .ok()
                                .and_then(|m| m.modified().ok())
                                .and_then(|t| t.elapsed().ok())
                                .map(|age| age >= std::time::Duration::from_secs(600))
                                .unwrap_or(false);
                            if is_stale {
                                let _ = std::fs::remove_file(entry.path());
                            }
                        }
                    }
                }
            }
        });
    }

    #[cfg(feature = "desktop-watch")]
    pub fn refresh_watch(&mut self, enabled: bool) {
        self._watcher = None;
        if !enabled {
            return;
        }
        let dirty = Arc::clone(&self.fs_dirty);
        let Ok(mut watcher) = notify::recommended_watcher(move |res: Result<Event, notify::Error>| {
            if let Ok(ev) = res {
                let relevant = ev.paths.is_empty()
                    || ev.paths.iter().any(|p| {
                        let s = p.to_string_lossy();
                        !s.ends_with(".beats_part") && !s.contains(".beats_tag_tmp")
                    });
                if relevant {
                    dirty.store(true, Ordering::Relaxed);
                }
            }
        }) else {
            return;
        };
        for (folder, _) in self.lib.list_folders() {
            let p = Path::new(&folder);
            if p.exists() {
                let _ = watcher.watch(p, RecursiveMode::Recursive);
            }
        }
        self._watcher = Some(watcher);
    }

    #[cfg(not(feature = "desktop-watch"))]
    pub fn refresh_watch(&mut self, _enabled: bool) {}

    pub fn scan_all(&mut self) {
        if self.running.swap(true, Ordering::SeqCst) {
            return;
        }
        self.cancel.store(false, Ordering::Relaxed);
        let lib = self.lib.clone();
        let tx = self.tx.clone();
        let running = Arc::clone(&self.running);
        let cancel = Arc::clone(&self.cancel);

        thread::Builder::new()
            .name("beats-scanner".into())
            .spawn(move || {
                let _ = tx.send(ScanEvent::Started);
                let folders: Vec<String> = lib.list_folders().into_iter().map(|(p, _)| p).collect();
                let mut files: Vec<(String, std::path::PathBuf)> = Vec::new();
                for folder in &folders {
                    let root = Path::new(folder);
                    if !root.exists() {
                        continue;
                    }
                    for entry in WalkDir::new(root)
                        .follow_links(true)
                        .into_iter()
                        .filter_entry(|e| {
                            !e.file_name()
                                .to_str()
                                .map(|n| n.ends_with(".beats_part") || n.contains(".beats_tag_tmp"))
                                .unwrap_or(false)
                        })
                        .flatten()
                    {
                        if cancel.load(Ordering::Relaxed) {
                            break;
                        }
                        if entry.file_type().is_file() {
                            if let Some(ext) = entry.path().extension().and_then(|e| e.to_str()) {
                                if is_audio_ext(ext) {
                                    files.push((folder.clone(), entry.into_path()));
                                }
                            }
                        }
                    }
                }

                let total = files.len();
                let mut added = 0usize;
                let mut updated = 0usize;
                let mut seen_by_folder: std::collections::HashMap<String, HashSet<String>> =
                    std::collections::HashMap::new();
                let mut mtimes_by_folder: std::collections::HashMap<
                    String,
                    std::collections::HashMap<String, f64>,
                > = std::collections::HashMap::new();
                for folder in &folders {
                    mtimes_by_folder.insert(folder.clone(), lib.folder_mtimes(folder));
                    seen_by_folder.insert(folder.clone(), HashSet::new());
                }

                for (idx, (folder, path)) in files.into_iter().enumerate() {
                    if cancel.load(Ordering::Relaxed) {
                        break;
                    }
                    let key = path.to_string_lossy().to_string();
                    if let Some(set) = seen_by_folder.get_mut(&folder) {
                        set.insert(key.clone());
                    }
                    let mtime = std::fs::metadata(&path)
                        .ok()
                        .and_then(|m| m.modified().ok())
                        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                        .map(|d| d.as_secs_f64())
                        .unwrap_or(0.0);

                    let existing_mtime = mtimes_by_folder
                        .get(&folder)
                        .and_then(|m| m.get(&key))
                        .copied();

                    if let Some(prev) = existing_mtime {
                        if (prev - mtime).abs() < 0.5 {
                            if idx % 25 == 0 {
                                let _ = tx.send(ScanEvent::Progress { done: idx + 1, total });
                            }
                            continue;
                        }
                        updated += 1;
                    } else {
                        added += 1;
                    }

                    let track = read_tags(&path, &folder);
                    let _ = lib.upsert_track(&track);

                    if idx % 10 == 0 || idx + 1 == total {
                        let _ = tx.send(ScanEvent::Progress { done: idx + 1, total });
                    }
                }

                if !cancel.load(Ordering::Relaxed) {
                    for (folder, seen) in seen_by_folder {
                        lib.prune_missing_in_folder(&folder, &seen);
                    }
                }

                running.store(false, Ordering::SeqCst);
                let _ = tx.send(ScanEvent::Finished { added, updated });
            })
            .ok();
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}
