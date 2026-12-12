//! Background folder scanner and live filesystem watcher.
use crate::config::is_audio_ext;
use crate::library::db::Library;
use crate::library::tags::read_tags;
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
    _watcher: Option<RecommendedWatcher>,
    fs_dirty: Arc<AtomicBool>,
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
            _watcher: None,
            fs_dirty: Arc::new(AtomicBool::new(false)),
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

    pub fn take_fs_dirty(&self) -> bool {
        self.fs_dirty.swap(false, Ordering::Relaxed)
    }

    pub fn refresh_watch(&mut self, enabled: bool) {
        self._watcher = None;
        if !enabled {
            return;
        }
        let dirty = Arc::clone(&self.fs_dirty);
        let Ok(mut watcher) = notify::recommended_watcher(move |res: Result<Event, notify::Error>| {
            if res.is_ok() {
                dirty.store(true, Ordering::Relaxed);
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
                    for entry in WalkDir::new(root).follow_links(true).into_iter().flatten() {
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

    #[allow(dead_code)]
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}
