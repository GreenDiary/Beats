//! Main Beats egui/eframe application shell and all views.
use crate::audio::analyzer::SpectrumAnalyzer;
use crate::audio::dsp::{EQ_LABELS, EQ_PRESETS};
use crate::audio::engine::{list_output_devices, PlaybackState};
use crate::config::{Settings, APP_NAME, APP_REPO, APP_TAGLINE, APP_VERSION};
use crate::library::db::{AlbumSummary, ArtistSummary, GenreSummary, Library, Playlist, Track};
use crate::library::downloader::{DownloadEvent, DownloadStatus, Downloader};
use crate::library::lyrics::{load_lyrics, BatchLyricsEvent, Lyrics, LyricsBatchRunner};
use crate::library::scanner::{ScanEvent, Scanner};
use crate::library::streaming::{
    download_ytdlp_binary, fetch_link, ffmpeg_path, is_supported_link, search_youtube, ytdlp_path,
    ImportedCollection, StreamItem,
};
use crate::platform::windows::{apply_dark_rounded_frame, PlatformBridge, PlatformEvent};
use crate::player::{Player, SleepMode};
use crate::ui::art::ArtCache;
use crate::ui::lyrics_search::LyricsSearchState;
use crate::ui::mini::{show_compact_viewport, CompactMode};
use crate::ui::style::{
    apply_amoled_style, card_frame, fmt_duration_long, fmt_time, pill_button, ACCENT_RED,
    ACCENT_WHITE, BG_BLACK, BORDER_HAIRLINE, SURFACE_CARD, SURFACE_HOVER, TEXT_MUTED, TEXT_PRIMARY,
    TEXT_SECONDARY,
};
use crate::ui::tageditor::TagEditorState;
use crate::ui::visuals::{
    paint_eq_curve, paint_vinyl_hero, show_analyzer_card, show_lyrics_view, VisualizerWidget,
    VISUALIZER_STYLES,
};
use egui::{
    vec2, Align, Color32, Context, Key, Layout, RichText, Rounding, ScrollArea, Sense, Stroke,
    TextureHandle, TextureOptions, Ui, ViewportCommand,
};
use std::path::Path;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Page {
    Home,
    Songs,
    Albums,
    AlbumDetail { album: String, album_artist: String },
    Artists,
    ArtistDetail { name: String },
    Genres,
    GenreDetail { name: String },
    Folders,
    Smart(String),
    Playlist(i64),
    Search,
    Stream { service: String },
    NowPlaying,
    Settings(SettingsTab),
    About,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    Audio,
    Eq,
    Library,
    Lyrics,
    Streaming,
    Shortcuts,
}

enum BgResult {
    LyricsLoaded(i64, Lyrics),
    StreamSearch(Result<Vec<StreamItem>, String>),
    StreamImport(Result<ImportedCollection, String>),
    PlaylistSynced(i64, Result<ImportedCollection, String>),
    YtDlpInstall(Result<String, String>),
}

pub struct BeatsApp {
    pub settings: Settings,
    pub lib: Library,
    pub player: Player,
    pub scanner: Scanner,
    pub downloader: Downloader,
    pub lyrics_batch: LyricsBatchRunner,
    pub platform: PlatformBridge,

    pub page: Page,
    pub prev_page: Page,
    pub show_queue: bool,
    pub fullscreen_np: bool,
    pub compact_mode: CompactMode,
    pub compact_pinned: bool,
    pub show_remaining: bool,

    // Cached view data
    pub track_cache: Vec<Track>,
    pub albums_cache: Vec<AlbumSummary>,
    pub artists_cache: Vec<ArtistSummary>,
    pub genres_cache: Vec<GenreSummary>,
    pub playlists_cache: Vec<Playlist>,
    pub sort_order: String,
    pub track_filter: String,
    pub global_search: String,
    pub focus_search: bool,

    // Active lyrics
    pub lyrics_track_id: Option<i64>,
    pub current_lyrics: Lyrics,
    pub lyrics_loading: bool,

    // Batch lyrics progress
    pub batch_progress: Option<(usize, usize, usize, String)>,

    // Stream page state
    pub stream_query: String,
    pub stream_busy: bool,
    pub stream_results: Vec<StreamItem>,
    pub stream_collection: Option<ImportedCollection>,

    // New playlist input
    pub new_playlist_open: bool,
    pub new_playlist_name: String,
    pub custom_eq_name: String,

    // Output devices list
    pub output_devices: Vec<String>,
    pub scan_status: Option<String>,
    pub toast: Option<(String, Instant)>,

    // Visual helpers & viewports
    pub art: ArtCache,
    pub viz: VisualizerWidget,
    pub fft: SpectrumAnalyzer,
    pub logo_tex: Option<TextureHandle>,
    pub tag_editor: TagEditorState,
    pub lyrics_search: LyricsSearchState,

    bg_tx: Sender<BgResult>,
    bg_rx: Receiver<BgResult>,
    dwm_applied: bool,
    last_fs_scan: Instant,
}

impl BeatsApp {
    pub fn new(cc: &eframe::CreationContext<'_>, logo_rgba: Vec<u8>, lw: u32, lh: u32) -> Self {
        apply_amoled_style(&cc.egui_ctx);
        let logo_img = egui::ColorImage::from_rgba_unmultiplied([lw as usize, lh as usize], &logo_rgba);
        let logo_tex = cc
            .egui_ctx
            .load_texture("beats_logo", logo_img, TextureOptions::LINEAR);

        let settings = Settings::load();
        let lib = Library::open_default().expect("open library.db");
        let mut player = Player::new(lib.clone(), &settings);
        let mut scanner = Scanner::new(lib.clone());
        scanner.refresh_watch(settings.watch_folders);
        if settings.scan_on_start && !lib.list_folders().is_empty() {
            scanner.scan_all();
        }
        player.restore_session(&settings);

        let downloader = Downloader::new(lib.clone());
        let platform = PlatformBridge::new(&logo_rgba, lw, lh);
        let (bg_tx, bg_rx) = mpsc::channel();

        let mut app = Self {
            settings,
            lib,
            player,
            scanner,
            downloader,
            lyrics_batch: LyricsBatchRunner::new(),
            platform,
            page: Page::Home,
            prev_page: Page::Home,
            show_queue: false,
            fullscreen_np: false,
            compact_mode: CompactMode::None,
            compact_pinned: true,
            show_remaining: false,
            track_cache: Vec::new(),
            albums_cache: Vec::new(),
            artists_cache: Vec::new(),
            genres_cache: Vec::new(),
            playlists_cache: Vec::new(),
            sort_order: "artist".into(),
            track_filter: String::new(),
            global_search: String::new(),
            focus_search: false,
            lyrics_track_id: None,
            current_lyrics: Lyrics::default(),
            lyrics_loading: false,
            batch_progress: None,
            stream_query: String::new(),
            stream_busy: false,
            stream_results: Vec::new(),
            stream_collection: None,
            new_playlist_open: false,
            new_playlist_name: String::new(),
            custom_eq_name: String::new(),
            output_devices: list_output_devices(),
            scan_status: None,
            toast: None,
            art: ArtCache::new(),
            viz: VisualizerWidget::new(),
            fft: SpectrumAnalyzer::new(),
            logo_tex: Some(logo_tex),
            tag_editor: TagEditorState::new(),
            lyrics_search: LyricsSearchState::new(),
            bg_tx,
            bg_rx,
            dwm_applied: false,
            last_fs_scan: Instant::now(),
        };
        app.refresh_caches();
        app
    }

    pub fn toast(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), Instant::now() + Duration::from_secs(4)));
    }

    pub fn navigate(&mut self, target: Page) {
        if self.page != Page::NowPlaying && target == Page::NowPlaying {
            self.prev_page = self.page.clone();
        }
        self.page = target;
        self.track_filter.clear();
        self.refresh_page_data();
    }

    pub fn refresh_caches(&mut self) {
        self.playlists_cache = self.lib.list_playlists();
        self.refresh_page_data();
    }

    pub fn refresh_page_data(&mut self) {
        match &self.page {
            Page::Songs => self.track_cache = self.lib.all_tracks(&self.sort_order),
            Page::Albums => self.albums_cache = self.lib.list_albums(),
            Page::AlbumDetail { album, album_artist } => {
                self.track_cache = self.lib.album_tracks(album, album_artist);
            }
            Page::Artists => self.artists_cache = self.lib.list_artists(),
            Page::ArtistDetail { name } => self.track_cache = self.lib.artist_tracks(name),
            Page::Genres => self.genres_cache = self.lib.list_genres(),
            Page::GenreDetail { name } => self.track_cache = self.lib.genre_tracks(name),
            Page::Smart(kind) => self.track_cache = self.lib.smart_tracks(kind),
            Page::Playlist(pid) => self.track_cache = self.lib.playlist_tracks(*pid),
            Page::Search => {
                if self.global_search.trim().is_empty() {
                    self.track_cache.clear();
                } else {
                    self.track_cache = self.lib.search_tracks(&self.global_search);
                }
            }
            _ => {}
        }
    }

    fn ensure_lyrics_loaded(&mut self) {
        let Some(ref cur) = self.player.current else {
            self.lyrics_track_id = None;
            self.current_lyrics = Lyrics::default();
            return;
        };
        if self.lyrics_track_id == Some(cur.id) {
            return;
        }
        self.lyrics_track_id = Some(cur.id);
        self.lyrics_loading = true;
        self.current_lyrics = Lyrics::default();
        let track = cur.clone();
        let allow_online = self.settings.online_lyrics;
        let tx = self.bg_tx.clone();
        thread::spawn(move || {
            let lyr = load_lyrics(&track, allow_online);
            let _ = tx.send(BgResult::LyricsLoaded(track.id, lyr));
        });
    }

    fn poll_background(&mut self, ctx: &Context) {
        // Player engine events
        for msg in self.player.tick(&self.settings) {
            self.toast(msg);
        }
        self.ensure_lyrics_loaded();

        // Art cache
        self.art.poll(ctx);

        // Scanner events
        if self.scanner.take_fs_dirty() && self.last_fs_scan.elapsed() > Duration::from_secs(3) {
            self.last_fs_scan = Instant::now();
            self.scanner.scan_all();
        }
        for ev in self.scanner.poll_events() {
            match ev {
                ScanEvent::Started => self.scan_status = Some("Scanning library…".into()),
                ScanEvent::Progress { done, total } => {
                    self.scan_status = Some(format!("Scanning {done}/{total}…"));
                }
                ScanEvent::Finished { added, updated } => {
                    self.scan_status = None;
                    if added > 0 || updated > 0 {
                        self.toast(format!("Library updated (+{added} new, {updated} updated)"));
                        self.refresh_caches();
                    }
                }
            }
        }

        // Downloader events
        for ev in self.downloader.poll() {
            match ev {
                DownloadEvent::Completed {
                    stream_path,
                    local_path,
                    ..
                } => {
                    self.settings.downloaded.insert(stream_path, local_path);
                    self.settings.save();
                    self.refresh_caches();
                    self.toast("Download finished and added to library");
                }
                DownloadEvent::Updated(_, DownloadStatus::Failed(err)) => {
                    self.toast(format!("Download failed: {err}"));
                }
                _ => {}
            }
        }

        // Batch lyrics events
        for ev in self.lyrics_batch.poll() {
            match ev {
                BatchLyricsEvent::Progress {
                    done,
                    total,
                    found,
                    current,
                } => {
                    self.batch_progress = Some((done, total, found, current));
                }
                BatchLyricsEvent::Finished {
                    found,
                    total,
                    skipped,
                    cancelled,
                } => {
                    self.batch_progress = None;
                    let note = if cancelled {
                        format!("Lyrics fetch cancelled ({found} saved)")
                    } else {
                        format!("Fetched lyrics: {found} saved, {skipped} already present / {total}")
                    };
                    self.toast(note);
                }
            }
        }

        // Misc background worker results
        while let Ok(res) = self.bg_rx.try_recv() {
            match res {
                BgResult::LyricsLoaded(tid, lyr) => {
                    if self.lyrics_track_id == Some(tid) {
                        self.current_lyrics = lyr;
                        self.lyrics_loading = false;
                    }
                }
                BgResult::StreamSearch(r) => {
                    self.stream_busy = false;
                    match r {
                        Ok(items) => {
                            self.stream_collection = None;
                            self.stream_results = items;
                        }
                        Err(e) => self.toast(e),
                    }
                }
                BgResult::StreamImport(r) => {
                    self.stream_busy = false;
                    match r {
                        Ok(col) => {
                            self.stream_results = col.tracks.clone();
                            self.stream_collection = Some(col);
                        }
                        Err(e) => self.toast(e),
                    }
                }
                BgResult::PlaylistSynced(pid, r) => match r {
                    Ok(col) => {
                        let ids = self.upsert_stream_items(&col.tracks);
                        self.lib.replace_playlist_items(pid, &ids);
                        if self.settings.playlist_autodownload {
                            let tracks = self.lib.playlist_tracks(pid);
                            self.downloader.enqueue_many(&tracks, &self.settings);
                        }
                        self.refresh_caches();
                        self.toast(format!("Synced '{}' ({} tracks)", col.name, ids.len()));
                    }
                    Err(e) => self.toast(format!("Sync failed: {e}")),
                },
                BgResult::YtDlpInstall(r) => match r {
                    Ok(path) => self.toast(format!("Installed yt-dlp at {path}")),
                    Err(e) => self.toast(format!("yt-dlp download failed: {e}")),
                },
            }
        }

        // Windows global media keys & tray menu
        for pev in self.platform.poll() {
            match pev {
                PlatformEvent::PlayPause => self.player.toggle(&self.settings),
                PlatformEvent::Next => self.player.next(&self.settings),
                PlatformEvent::Prev => self.player.prev(&self.settings),
                PlatformEvent::Stop => self.player.engine.stop(),
                PlatformEvent::ShowWindow => {
                    ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(ViewportCommand::Focus);
                }
                PlatformEvent::Quit => {
                    self.player.save_session(&mut self.settings);
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
            }
        }
    }

    fn upsert_stream_items(&self, items: &[StreamItem]) -> Vec<i64> {
        let mut ids = Vec::new();
        for item in items {
            let key = format!("{}://{}", item.source, item.id);
            if let Some(local_path) = self.settings.downloaded.get(&key) {
                if let Some(t) = self.lib.get_track_by_path(local_path) {
                    ids.push(t.id);
                    continue;
                }
            }
            let t = Track {
                path: key,
                source: item.source.clone(),
                url: item.url.clone(),
                thumb: item.thumb.clone(),
                title: item.title.clone(),
                artist: item.artist.clone(),
                album: item.album.clone(),
                duration: item.duration,
                codec: item.source.to_ascii_uppercase(),
                ..Default::default()
            };
            if let Ok(id) = self.lib.upsert_track(&t) {
                ids.push(id);
            }
        }
        ids
    }

    fn handle_shortcuts(&mut self, ctx: &Context) {
        let typing = ctx.wants_keyboard_input();
        let mut actions = Vec::new();
        ctx.input(|i| {
            let ctrl = i.modifiers.ctrl;
            let shift = i.modifiers.shift;
            if ctrl && i.key_pressed(Key::K) {
                actions.push("search");
            }
            if ctrl && i.key_pressed(Key::Q) {
                actions.push("queue");
            }
            if ctrl && i.key_pressed(Key::L) {
                actions.push("lyrics");
            }
            if ctrl && i.key_pressed(Key::Comma) {
                actions.push("settings");
            }
            if ctrl && i.key_pressed(Key::D) {
                actions.push("fav");
            }
            if ctrl && i.key_pressed(Key::E) {
                actions.push("tags");
            }
            if ctrl && i.key_pressed(Key::S) {
                actions.push("shuffle");
            }
            if ctrl && i.key_pressed(Key::R) {
                actions.push("repeat");
            }
            if ctrl && shift && i.key_pressed(Key::M) {
                actions.push("small");
            } else if ctrl && i.key_pressed(Key::M) {
                actions.push("mini");
            }
            if i.key_pressed(Key::F11) {
                actions.push("f11");
            }
            if ctrl && i.key_pressed(Key::ArrowRight) {
                actions.push("next");
            }
            if ctrl && i.key_pressed(Key::ArrowLeft) {
                actions.push("prev");
            }
            if ctrl && i.key_pressed(Key::ArrowUp) {
                actions.push("vol_up");
            }
            if ctrl && i.key_pressed(Key::ArrowDown) {
                actions.push("vol_down");
            }
            if !typing && !ctrl {
                if i.key_pressed(Key::Space) {
                    actions.push("toggle");
                }
                if i.key_pressed(Key::M) {
                    actions.push("mute");
                }
                if i.key_pressed(Key::ArrowRight) {
                    actions.push(if shift { "seek_p30" } else { "seek_p5" });
                }
                if i.key_pressed(Key::ArrowLeft) {
                    actions.push(if shift { "seek_m30" } else { "seek_m5" });
                }
            }
        });

        for a in actions {
            match a {
                "toggle" => self.player.toggle(&self.settings),
                "next" => self.player.next(&self.settings),
                "prev" => self.player.prev(&self.settings),
                "seek_p5" => self.player.seek_rel(5.0),
                "seek_m5" => self.player.seek_rel(-5.0),
                "seek_p30" => self.player.seek_rel(30.0),
                "seek_m30" => self.player.seek_rel(-30.0),
                "vol_up" => {
                    self.settings.volume = (self.settings.volume + 0.05).min(1.0);
                    self.player.engine.set_volume(self.settings.volume);
                    self.settings.save();
                }
                "vol_down" => {
                    self.settings.volume = (self.settings.volume - 0.05).max(0.0);
                    self.player.engine.set_volume(self.settings.volume);
                    self.settings.save();
                }
                "mute" => {
                    self.settings.muted = !self.settings.muted;
                    self.player.engine.set_muted(self.settings.muted);
                    self.settings.save();
                }
                "shuffle" => self.player.toggle_shuffle(&mut self.settings),
                "repeat" => self.player.cycle_repeat(&mut self.settings),
                "fav" => {
                    if let Some(fav) = self.player.toggle_favorite(None) {
                        self.toast(if fav { "Added to Favorites" } else { "Removed from Favorites" });
                    }
                }
                "queue" => self.show_queue = !self.show_queue,
                "lyrics" => {
                    self.settings.np_lyrics = !self.settings.np_lyrics;
                    self.settings.save();
                }
                "settings" => self.navigate(Page::Settings(SettingsTab::Audio)),
                "search" => {
                    self.navigate(Page::Search);
                    self.focus_search = true;
                }
                "tags" => {
                    if let Some(cur) = self.player.current.clone() {
                        self.tag_editor.open_for(vec![cur], ctx);
                    }
                }
                "mini" => {
                    self.compact_mode = if self.compact_mode == CompactMode::Mini {
                        CompactMode::None
                    } else {
                        CompactMode::Mini
                    };
                }
                "small" => {
                    self.compact_mode = if self.compact_mode == CompactMode::Small {
                        CompactMode::None
                    } else {
                        CompactMode::Small
                    };
                }
                "f11" => {
                    self.fullscreen_np = !self.fullscreen_np;
                    ctx.send_viewport_cmd(ViewportCommand::Fullscreen(self.fullscreen_np));
                    if self.fullscreen_np {
                        self.navigate(Page::NowPlaying);
                    }
                }
                _ => {}
            }
        }
    }

    fn show_titlebar(&mut self, ctx: &Context) {
        egui::TopBottomPanel::top("beats_titlebar")
            .exact_height(46.0)
            .frame(
                egui::Frame::none()
                    .fill(BG_BLACK)
                    .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
                    .inner_margin(egui::Margin::symmetric(14.0, 6.0)),
            )
            .show(ctx, |ui| {
                let bar_resp = ui
                    .horizontal_centered(|ui| {
                        // Brand logo + wordmark
                        if let Some(ref tex) = self.logo_tex {
                            ui.add(egui::Image::new(tex).max_size(vec2(24.0, 24.0)).rounding(6.0));
                        }
                        ui.label(
                            RichText::new("BEATS")
                                .monospace()
                                .strong()
                                .size(14.0)
                                .color(ACCENT_WHITE),
                        );
                        if self.player.engine.state == PlaybackState::Playing {
                            ui.label(RichText::new("●").small().color(ACCENT_RED));
                        }

                        ui.add_space(16.0);
                        // Global search input
                        let search_resp = ui.add(
                            egui::TextEdit::singleline(&mut self.global_search)
                                .desired_width(280.0)
                                .hint_text("Search library… (Ctrl+K)"),
                        );
                        if self.focus_search {
                            search_resp.request_focus();
                            self.focus_search = false;
                        }
                        if search_resp.changed() {
                            if self.page != Page::Search {
                                self.page = Page::Search;
                            }
                            self.refresh_page_data();
                        }

                        if let Some(ref status) = self.scan_status {
                            ui.add_space(10.0);
                            ui.label(RichText::new(status).monospace().small().color(TEXT_SECONDARY));
                        }
                        let dl_cnt = self.downloader.active_count();
                        if dl_cnt > 0 {
                            ui.add_space(8.0);
                            ui.label(
                                RichText::new(format!("↓ {dl_cnt}"))
                                    .monospace()
                                    .small()
                                    .color(ACCENT_WHITE),
                            );
                        }

                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.small_button("✕").on_hover_text("Close").clicked() {
                                self.player.save_session(&mut self.settings);
                                ctx.send_viewport_cmd(ViewportCommand::Close);
                            }
                            let is_max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
                            if ui.small_button(if is_max { "❐" } else { "□" }).clicked() {
                                ctx.send_viewport_cmd(ViewportCommand::Maximized(!is_max));
                            }
                            if ui.small_button("—").clicked() {
                                ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
                            }
                            ui.add_space(8.0);
                            if ui.small_button("Mini").on_hover_text("Mini Player (Ctrl+M)").clicked() {
                                self.compact_mode = CompactMode::Mini;
                            }
                            if ui.small_button("Small").on_hover_text("Small Player (Ctrl+Shift+M)").clicked() {
                                self.compact_mode = CompactMode::Small;
                            }
                            let q_btn = ui.small_button(if self.show_queue { "Queue ●" } else { "Queue" });
                            if q_btn.clicked() {
                                self.show_queue = !self.show_queue;
                            }
                        });
                    })
                    .response;

                if bar_resp.interact(Sense::drag()).dragged() {
                    ctx.send_viewport_cmd(ViewportCommand::StartDrag);
                }
                if bar_resp.interact(Sense::click()).double_clicked() {
                    let is_max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
                    ctx.send_viewport_cmd(ViewportCommand::Maximized(!is_max));
                }
            });
    }

    fn show_sidebar(&mut self, ctx: &Context) {
        let width = if self.settings.sidebar_compact { 64.0 } else { 216.0 };
        egui::SidePanel::left("beats_sidebar")
            .exact_width(width)
            .resizable(false)
            .frame(
                egui::Frame::none()
                    .fill(BG_BLACK)
                    .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
                    .inner_margin(egui::Margin::symmetric(10.0, 12.0)),
            )
            .show(ctx, |ui| {
                ScrollArea::vertical().show(ui, |ui| {
                    let compact = self.settings.sidebar_compact;
                    let current_page = self.page.clone();
                    let nav_item = |ui: &mut Ui, label: &str, short: &str, target: Page| {
                        let active = current_page == target;
                        let text = if compact { short } else { label };
                        let (fill, fg) = if active {
                            (ACCENT_WHITE, BG_BLACK)
                        } else {
                            (BG_BLACK, TEXT_SECONDARY)
                        };
                        let resp = ui.add_sized(
                            vec2(ui.available_width(), 30.0),
                            egui::Button::new(RichText::new(text).color(fg).strong())
                                .fill(fill)
                                .stroke(Stroke::NONE)
                                .rounding(Rounding::same(8.0)),
                        );
                        if resp.clicked() {
                            return Some(target);
                        }
                        None
                    };

                    let mut next_page = None;
                    if !compact {
                        ui.label(RichText::new("LIBRARY").monospace().small().color(TEXT_MUTED));
                        ui.add_space(4.0);
                    }
                    for (lbl, sh, pg) in [
                        ("Home", "HM", Page::Home),
                        ("Songs", "SG", Page::Songs),
                        ("Albums", "AL", Page::Albums),
                        ("Artists", "AR", Page::Artists),
                        ("Genres", "GN", Page::Genres),
                        ("Folders", "FD", Page::Folders),
                    ] {
                        if let Some(p) = nav_item(ui, lbl, sh, pg) {
                            next_page = Some(p);
                        }
                    }

                    ui.add_space(12.0);
                    if !compact {
                        ui.label(RichText::new("SMART LISTS").monospace().small().color(TEXT_MUTED));
                        ui.add_space(4.0);
                    }
                    for (lbl, sh, key) in [
                        ("Recently Played", "RP", "recent_played"),
                        ("Most Played", "MP", "most_played"),
                        ("Recently Added", "RA", "recent_added"),
                        ("Favorites", "FV", "favorites"),
                        ("Never Played", "NP", "never_played"),
                        ("Discovery", "DS", "discovery"),
                        ("Lossless", "LL", "lossless"),
                        ("Hi-Res", "HR", "hires"),
                    ] {
                        if let Some(p) = nav_item(ui, lbl, sh, Page::Smart(key.into())) {
                            next_page = Some(p);
                        }
                    }

                    ui.add_space(12.0);
                    if !compact {
                        ui.label(RichText::new("STREAM").monospace().small().color(TEXT_MUTED));
                        ui.add_space(4.0);
                    }
                    if let Some(p) = nav_item(ui, "YouTube Music", "YT", Page::Stream { service: "ytmusic".into() }) {
                        next_page = Some(p);
                    }
                    if let Some(p) = nav_item(ui, "Spotify Import", "SP", Page::Stream { service: "spotify".into() }) {
                        next_page = Some(p);
                    }

                    ui.add_space(12.0);
                    if !compact {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("PLAYLISTS").monospace().small().color(TEXT_MUTED));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.small_button("+").on_hover_text("New playlist").clicked() {
                                    self.new_playlist_open = !self.new_playlist_open;
                                }
                                if ui.small_button("M3U").on_hover_text("Import M3U/M3U8").clicked() {
                                    if let Some(p) = rfd::FileDialog::new()
                                        .add_filter("Playlists", &["m3u", "m3u8"])
                                        .pick_file()
                                    {
                                        match self.lib.import_m3u(&p) {
                                            Ok(pid) => {
                                                self.refresh_caches();
                                                next_page = Some(Page::Playlist(pid));
                                                self.toast("Imported M3U playlist");
                                            }
                                            Err(e) => self.toast(e),
                                        }
                                    }
                                }
                            });
                        });
                        if self.new_playlist_open {
                            ui.horizontal(|ui| {
                                let r = ui.add(
                                    egui::TextEdit::singleline(&mut self.new_playlist_name)
                                        .desired_width(120.0)
                                        .hint_text("Name…"),
                                );
                                if ui.small_button("Add").clicked()
                                    || (r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)))
                                {
                                    let n = self.new_playlist_name.trim().to_string();
                                    if !n.is_empty() {
                                        if let Ok(pid) = self.lib.create_playlist(&n, None, None, None) {
                                            self.new_playlist_name.clear();
                                            self.new_playlist_open = false;
                                            self.playlists_cache = self.lib.list_playlists();
                                            next_page = Some(Page::Playlist(pid));
                                        }
                                    }
                                }
                            });
                        }
                        ui.add_space(4.0);
                    }
                    let pls = self.playlists_cache.clone();
                    for pl in pls {
                        let lbl = format!("{} ({})", pl.name, pl.count);
                        if let Some(p) = nav_item(ui, &lbl, "PL", Page::Playlist(pl.id)) {
                            next_page = Some(p);
                        }
                    }

                    ui.add_space(16.0);
                    if let Some(p) = nav_item(ui, "Settings", "ST", Page::Settings(SettingsTab::Audio)) {
                        next_page = Some(p);
                    }
                    if let Some(p) = nav_item(ui, "About Beats", "AB", Page::About) {
                        next_page = Some(p);
                    }

                    if let Some(p) = next_page {
                        self.navigate(p);
                    }
                });
            });
    }

    fn show_player_bar(&mut self, ctx: &Context) {
        egui::TopBottomPanel::bottom("beats_player_bar")
            .exact_height(82.0)
            .frame(
                egui::Frame::none()
                    .fill(BG_BLACK)
                    .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
                    .inner_margin(egui::Margin::symmetric(16.0, 10.0)),
            )
            .show(ctx, |ui| {
                let cur = self.player.current.clone();
                let playing = self.player.engine.state == PlaybackState::Playing;
                let pos = self.player.engine.position();
                let dur = cur.as_ref().map(|t| t.duration).unwrap_or(0.0);

                ui.columns(3, |cols| {
                    // Left: Artwork + Title/Artist (click art to toggle Now Playing)
                    cols[0].horizontal_centered(|ui| {
                        let tex = cur
                            .as_ref()
                            .and_then(|t| self.art.get(t, &self.settings.folder_art_names));
                        let (rect, resp) = ui.allocate_exact_size(vec2(54.0, 54.0), Sense::click());
                        let p = ui.painter_at(rect);
                        p.rect_filled(rect, Rounding::same(8.0), SURFACE_CARD);
                        p.rect_stroke(rect, Rounding::same(8.0), Stroke::new(1.0_f32, BORDER_HAIRLINE));
                        if let Some(t) = tex {
                            p.image(
                                t.id(),
                                rect.shrink(1.0),
                                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                                Color32::WHITE,
                            );
                        } else {
                            p.circle_filled(rect.center(), 16.0, ACCENT_WHITE);
                            p.circle_filled(rect.center(), 5.0, BG_BLACK);
                            p.circle_filled(rect.center(), 2.0, ACCENT_RED);
                        }
                        if resp.clicked() {
                            if self.page == Page::NowPlaying {
                                let prev = self.prev_page.clone();
                                self.navigate(prev);
                            } else {
                                self.navigate(Page::NowPlaying);
                            }
                        }
                        ui.add_space(8.0);
                        ui.vertical(|ui| {
                            let title = cur.as_ref().map(|t| t.title.as_str()).unwrap_or("No track loaded");
                            let artist = cur.as_ref().map(|t| t.artist.as_str()).unwrap_or("Add music folders to begin");
                            ui.label(RichText::new(title).strong().color(TEXT_PRIMARY));
                            if ui
                                .add(egui::Label::new(RichText::new(artist).small().color(TEXT_SECONDARY)).sense(Sense::click()))
                                .clicked()
                            {
                                if let Some(ref c) = cur {
                                    if !c.artist.is_empty() {
                                        self.navigate(Page::ArtistDetail { name: c.artist.clone() });
                                    }
                                }
                            }
                        });
                    });

                    // Center: Transport + Scrub bar
                    cols[1].vertical_centered(|ui| {
                        ui.horizontal(|ui| {
                            let sh_col = if self.settings.shuffle { ACCENT_WHITE } else { TEXT_MUTED };
                            if ui.button(RichText::new("SHF").monospace().small().color(sh_col)).clicked() {
                                self.player.toggle_shuffle(&mut self.settings);
                            }
                            if ui.button("⏮").clicked() {
                                self.player.prev(&self.settings);
                            }
                            if pill_button(ui, if playing { "PAUSE" } else { "PLAY" }, true).clicked() {
                                self.player.toggle(&self.settings);
                            }
                            if ui.button("⏭").clicked() {
                                self.player.next(&self.settings);
                            }
                            let (rep_lbl, rep_col) = match self.settings.repeat.as_str() {
                                "all" => ("RPT", ACCENT_WHITE),
                                "one" => ("RPT1", ACCENT_RED),
                                _ => ("RPT", TEXT_MUTED),
                            };
                            if ui.button(RichText::new(rep_lbl).monospace().small().color(rep_col)).clicked() {
                                self.player.cycle_repeat(&mut self.settings);
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(fmt_time(pos)).monospace().small().color(TEXT_SECONDARY));
                            let mut p_val = pos as f32;
                            let max_d = (dur as f32).max(1.0);
                            if ui
                                .add(
                                    egui::Slider::new(&mut p_val, 0.0..=max_d)
                                        .show_value(false),
                                )
                                .changed()
                            {
                                self.player.seek(p_val as f64);
                            }
                            let right_txt = if self.show_remaining {
                                format!("-{}", fmt_time((dur - pos).max(0.0)))
                            } else {
                                fmt_time(dur)
                            };
                            if ui
                                .add(egui::Label::new(RichText::new(right_txt).monospace().small().color(TEXT_SECONDARY)).sense(Sense::click()))
                                .clicked()
                            {
                                self.show_remaining = !self.show_remaining;
                            }
                        });
                    });

                    // Right: Fav, Sleep Timer, Volume
                    cols[2].with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let mut vol = self.settings.volume;
                        if ui
                            .add(egui::Slider::new(&mut vol, 0.0..=1.0).show_value(false))
                            .changed()
                        {
                            self.settings.volume = vol;
                            self.settings.muted = false;
                            self.player.engine.set_volume(vol);
                            self.player.engine.set_muted(false);
                            self.settings.save();
                        }
                        let mute_lbl = if self.settings.muted { "MUTE" } else { "VOL" };
                        if ui.small_button(mute_lbl).clicked() {
                            self.settings.muted = !self.settings.muted;
                            self.player.engine.set_muted(self.settings.muted);
                            self.settings.save();
                        }

                        // Sleep timer menu
                        let sleep_lbl = match self.player.sleep_mode {
                            SleepMode::Off => "Sleep".to_string(),
                            SleepMode::EndOfTrack => "Sleep: End".to_string(),
                            SleepMode::Minutes(_) => {
                                let rem = self.player.sleep_remaining_secs().unwrap_or(0);
                                format!("Sleep: {}m", (rem + 59) / 60)
                            }
                        };
                        ui.menu_button(sleep_lbl, |ui| {
                            for m in [15u32, 30, 45, 60, 90] {
                                if ui.button(format!("{m} minutes")).clicked() {
                                    self.player.set_sleep(SleepMode::Minutes(m), &self.settings);
                                    self.toast(format!("Sleep timer set for {m} min"));
                                    ui.close_menu();
                                }
                            }
                            if ui.button("End of track").clicked() {
                                self.player.set_sleep(SleepMode::EndOfTrack, &self.settings);
                                self.toast("Sleep timer: end of current track");
                                ui.close_menu();
                            }
                            if self.player.sleep_mode != SleepMode::Off && ui.button("Cancel sleep timer").clicked() {
                                self.player.set_sleep(SleepMode::Off, &self.settings);
                                ui.close_menu();
                            }
                        });

                        let fav = cur.as_ref().map(|t| t.favorite).unwrap_or(false);
                        if ui
                            .button(RichText::new(if fav { "♥" } else { "♡" }).color(if fav { ACCENT_RED } else { TEXT_SECONDARY }))
                            .clicked()
                        {
                            self.player.toggle_favorite(None);
                        }
                    });
                });
            });
    }

    fn show_queue_drawer(&mut self, ctx: &Context) {
        if !self.show_queue {
            return;
        }
        egui::SidePanel::right("beats_queue_panel")
            .exact_width(300.0)
            .resizable(false)
            .frame(
                egui::Frame::none()
                    .fill(BG_BLACK)
                    .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
                    .inner_margin(12.0),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("QUEUE").monospace().strong().color(ACCENT_WHITE));
                    ui.label(
                        RichText::new(format!("({})", self.player.queue.len()))
                            .monospace()
                            .small()
                            .color(TEXT_SECONDARY),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.small_button("Clear").clicked() {
                            self.player.clear_upcoming(&self.settings);
                        }
                        if ui.small_button("Shuffle").clicked() {
                            self.player.shuffle_upcoming(&self.settings);
                        }
                        if ui.small_button("+Similar").clicked() {
                            let n = self.player.add_similar(15, &self.settings);
                            self.toast(format!("Queued {n} similar tracks"));
                        }
                    });
                });
                ui.add_space(8.0);
                let tracks = self.lib.get_tracks_by_ids(&self.player.queue);
                let cur_idx = self.player.index;
                let mut play_i = None;
                let mut rem_i = None;
                ScrollArea::vertical().show_rows(ui, 42.0, tracks.len(), |ui, range| {
                    for i in range {
                        let t = &tracks[i];
                        let is_cur = cur_idx == Some(i);
                        ui.horizontal(|ui| {
                            let col = if is_cur { ACCENT_RED } else { TEXT_MUTED };
                            ui.label(RichText::new(if is_cur { "●" } else { "·" }).color(col));
                            let resp = ui
                                .vertical(|ui| {
                                    ui.label(
                                        RichText::new(&t.title)
                                            .color(if is_cur { ACCENT_WHITE } else { TEXT_PRIMARY })
                                            .strong(),
                                    );
                                    ui.label(RichText::new(&t.artist).small().color(TEXT_SECONDARY));
                                })
                                .response;
                            if resp.interact(Sense::click()).clicked() {
                                play_i = Some(i);
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.small_button("✕").clicked() {
                                    rem_i = Some(i);
                                }
                            });
                        });
                    }
                });
                if let Some(i) = play_i {
                    self.player.play_index(i, 0.0, true, &self.settings);
                }
                if let Some(i) = rem_i {
                    self.player.remove_from_queue(i, &self.settings);
                }
            });
    }

    fn show_track_table(&mut self, ui: &mut Ui, ctx: &Context, title: &str, subtitle: &str, tracks: &[Track], playlist_id: Option<i64>) {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new(title).size(24.0).strong().color(ACCENT_WHITE));
                ui.label(RichText::new(subtitle).small().color(TEXT_SECONDARY));
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if !tracks.is_empty() {
                    if pill_button(ui, "Play All", true).clicked() {
                        let ids: Vec<i64> = tracks.iter().map(|t| t.id).collect();
                        self.player.play_tracks(ids, 0, &self.settings);
                    }
                    if pill_button(ui, "Shuffle", false).clicked() {
                        self.settings.shuffle = true;
                        let ids: Vec<i64> = tracks.iter().map(|t| t.id).collect();
                        self.player.play_tracks(ids, 0, &self.settings);
                    }
                }
                if let Some(pid) = playlist_id {
                    if let Some(pl) = self.playlists_cache.iter().find(|p| p.id == pid).cloned() {
                        if let Some(link) = pl.link.clone() {
                            if pill_button(ui, "Sync", false).clicked() {
                                let tx = self.bg_tx.clone();
                                let s = self.settings.clone();
                                self.toast("Syncing remote playlist…");
                                thread::spawn(move || {
                                    let _ = tx.send(BgResult::PlaylistSynced(pid, fetch_link(&link, &s)));
                                });
                            }
                        }
                        if tracks.iter().any(|t| t.source != "local") && pill_button(ui, "Download All", false).clicked() {
                            self.downloader.enqueue_many(tracks, &self.settings);
                            self.toast("Queued playlist for offline download");
                        }
                        if ui.small_button("Export M3U").clicked() {
                            if let Some(dest) = rfd::FileDialog::new()
                                .set_file_name(format!("{}.m3u8", pl.name))
                                .save_file()
                            {
                                match self.lib.export_m3u(pid, &dest) {
                                    Ok(()) => self.toast("Exported M3U8 playlist"),
                                    Err(e) => self.toast(e),
                                }
                            }
                        }
                        if ui.small_button("Delete").clicked() {
                            self.lib.delete_playlist(pid);
                            self.refresh_caches();
                            self.navigate(Page::Home);
                            return;
                        }
                    }
                }
            });
        });

        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.track_filter)
                    .desired_width(240.0)
                    .hint_text("Filter tracks…"),
            );
            if matches!(self.page, Page::Songs) {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    for (key, lbl) in [
                        ("artist", "Artist"),
                        ("title", "Title"),
                        ("album", "Album"),
                        ("added", "Added"),
                        ("plays", "Plays"),
                        ("year", "Year"),
                    ] {
                        let active = self.sort_order == key;
                        if ui
                            .selectable_label(active, RichText::new(lbl).small())
                            .clicked()
                        {
                            self.sort_order = key.into();
                            self.refresh_page_data();
                        }
                    }
                });
            }
        });

        ui.add_space(8.0);
        let q = self.track_filter.trim().to_ascii_lowercase();
        let filtered: Vec<&Track> = if q.is_empty() {
            tracks.iter().collect()
        } else {
            tracks
                .iter()
                .filter(|t| {
                    t.title.to_ascii_lowercase().contains(&q)
                        || t.artist.to_ascii_lowercase().contains(&q)
                        || t.album.to_ascii_lowercase().contains(&q)
                })
                .collect()
        };

        let cur_id = self.player.current.as_ref().map(|t| t.id);
        let mut play_idx: Option<usize> = None;
        let mut edit_track: Option<Track> = None;
        let mut queue_next: Option<i64> = None;
        let mut queue_add: Option<i64> = None;
        let mut fav_toggle: Option<i64> = None;
        let mut dl_track: Option<Track> = None;
        let mut add_to_pl: Option<(i64, i64)> = None;
        let playlists = self.playlists_cache.clone();

        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show_rows(ui, 40.0, filtered.len(), |ui, range| {
                for row_i in range {
                    let t = filtered[row_i];
                    let is_cur = cur_id == Some(t.id);
                    let row_bg = if is_cur { SURFACE_HOVER } else { BG_BLACK };
                    let resp = egui::Frame::none()
                        .fill(row_bg)
                        .rounding(Rounding::same(6.0))
                        .inner_margin(egui::Margin::symmetric(10.0, 6.0))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(if is_cur { "●".to_string() } else { format!("{:02}", row_i + 1) })
                                        .monospace()
                                        .small()
                                        .color(if is_cur { ACCENT_RED } else { TEXT_MUTED }),
                                );
                                ui.add_space(6.0);
                                ui.vertical(|ui| {
                                    ui.label(
                                        RichText::new(&t.title)
                                            .color(if is_cur { ACCENT_WHITE } else { TEXT_PRIMARY })
                                            .strong(),
                                    );
                                    let sub = if t.album.is_empty() {
                                        t.artist.clone()
                                    } else {
                                        format!("{} · {}", t.artist, t.album)
                                    };
                                    ui.label(RichText::new(sub).small().color(TEXT_SECONDARY));
                                });
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(
                                        RichText::new(fmt_time(t.duration))
                                            .monospace()
                                            .small()
                                            .color(TEXT_SECONDARY),
                                    );
                                    ui.add_space(10.0);
                                    let badge = if t.is_hires() {
                                        "HI-RES"
                                    } else if t.lossless {
                                        "LOSSLESS"
                                    } else if t.source != "local" {
                                        "STREAM"
                                    } else {
                                        &t.codec
                                    };
                                    ui.label(RichText::new(badge).monospace().small().color(TEXT_MUTED));
                                    if t.favorite {
                                        ui.label(RichText::new("♥").small().color(ACCENT_RED));
                                    }
                                });
                            });
                        })
                        .response
                        .interact(Sense::click());

                    if resp.double_clicked() {
                        play_idx = Some(row_i);
                    }
                    resp.context_menu(|ui| {
                        if ui.button("Play now").clicked() {
                            play_idx = Some(row_i);
                            ui.close_menu();
                        }
                        if ui.button("Play next").clicked() {
                            queue_next = Some(t.id);
                            ui.close_menu();
                        }
                        if ui.button("Add to queue").clicked() {
                            queue_add = Some(t.id);
                            ui.close_menu();
                        }
                        if ui.button(if t.favorite { "Remove favorite" } else { "Add to favorites" }).clicked() {
                            fav_toggle = Some(t.id);
                            ui.close_menu();
                        }
                        if t.source == "local" {
                            if ui.button("Edit tags…").clicked() {
                                edit_track = Some(t.clone());
                                ui.close_menu();
                            }
                            if ui.button("Reveal in Explorer").clicked() {
                                if let Some(parent) = Path::new(&t.path).parent() {
                                    let _ = open::that(parent);
                                }
                                ui.close_menu();
                            }
                        } else if ui.button("Download offline").clicked() {
                            dl_track = Some(t.clone());
                            ui.close_menu();
                        }
                        if !playlists.is_empty() {
                            ui.menu_button("Add to playlist", |ui| {
                                for pl in &playlists {
                                    if ui.button(&pl.name).clicked() {
                                        add_to_pl = Some((pl.id, t.id));
                                        ui.close_menu();
                                    }
                                }
                            });
                        }
                    });
                }
            });

        if let Some(i) = play_idx {
            let ids: Vec<i64> = filtered.iter().map(|t| t.id).collect();
            self.player.play_tracks(ids, i, &self.settings);
        }
        if let Some(id) = queue_next {
            self.player.play_next(&[id], &self.settings);
            self.toast("Queued next");
        }
        if let Some(id) = queue_add {
            self.player.add_to_queue(&[id], &self.settings);
            self.toast("Added to queue");
        }
        if let Some(id) = fav_toggle {
            self.player.toggle_favorite(Some(id));
            self.refresh_page_data();
        }
        if let Some(tr) = edit_track {
            self.tag_editor.open_for(vec![tr], ctx);
        }
        if let Some(tr) = dl_track {
            self.downloader.enqueue(tr, &self.settings);
            self.toast("Queued download");
        }
        if let Some((pid, tid)) = add_to_pl {
            self.lib.add_to_playlist(pid, &[tid]);
            self.playlists_cache = self.lib.list_playlists();
            self.toast("Added to playlist");
        }
    }

    fn show_home(&mut self, ui: &mut Ui) {
        let stats = self.lib.stats();
        ui.horizontal(|ui| {
            ui.label(RichText::new("BEATS").monospace().size(28.0).strong().color(ACCENT_WHITE));
            ui.label(RichText::new("●").size(16.0).color(ACCENT_RED));
        });
        ui.label(RichText::new(APP_TAGLINE).color(TEXT_SECONDARY));
        ui.add_space(14.0);

        if stats.total_tracks == 0 {
            card_frame().show(ui, |ui| {
                ui.label(RichText::new("Welcome to Beats").size(18.0).strong().color(ACCENT_WHITE));
                ui.add_space(4.0);
                ui.label(
                    RichText::new("Add a local music folder or import a Spotify / YouTube playlist to get started.")
                        .color(TEXT_SECONDARY),
                );
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if pill_button(ui, "Add Music Folder", true).clicked() {
                        if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                            self.lib.add_folder(&dir.to_string_lossy());
                            self.scanner.refresh_watch(self.settings.watch_folders);
                            self.scanner.scan_all();
                        }
                    }
                    if pill_button(ui, "Import Spotify / YouTube", false).clicked() {
                        self.navigate(Page::Stream { service: "spotify".into() });
                    }
                });
            });
            return;
        }

        // Stats strip
        ui.columns(4, |cols| {
            for (i, (label, value)) in [
                ("TRACKS", stats.total_tracks.to_string()),
                ("ALBUMS", stats.total_albums.to_string()),
                ("LOSSLESS", stats.lossless_count.to_string()),
                ("PLAYTIME", fmt_duration_long(stats.total_duration)),
            ]
            .into_iter()
            .enumerate()
            {
                card_frame().show(&mut cols[i], |ui| {
                    ui.label(RichText::new(label).monospace().small().color(TEXT_MUTED));
                    ui.label(RichText::new(value).monospace().size(20.0).strong().color(ACCENT_WHITE));
                });
            }
        });

        ui.add_space(14.0);
        // Quick Mixes
        ui.label(RichText::new("QUICK MIXES").monospace().small().color(TEXT_SECONDARY));
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            for (lbl, kind) in [
                ("Play Discovery Mix", "discovery"),
                ("Favorites", "favorites"),
                ("Most Played", "most_played"),
                ("Lossless Only", "lossless"),
                ("Hi-Res Only", "hires"),
            ] {
                if pill_button(ui, lbl, kind == "discovery").clicked() {
                    let tracks = self.lib.smart_tracks(kind);
                    let ids: Vec<i64> = tracks.into_iter().map(|t| t.id).collect();
                    self.player.play_tracks(ids, 0, &self.settings);
                }
            }
        });

        ui.add_space(16.0);
        // Recently played list
        let recent = self.lib.smart_tracks("recent_played");
        if !recent.is_empty() {
            ui.label(RichText::new("RECENTLY PLAYED").monospace().small().color(TEXT_SECONDARY));
            ui.add_space(6.0);
            for (i, t) in recent.iter().take(8).enumerate() {
                ui.horizontal(|ui| {
                    if ui.small_button("▶").clicked() {
                        let ids: Vec<i64> = recent.iter().map(|x| x.id).collect();
                        self.player.play_tracks(ids, i, &self.settings);
                    }
                    ui.label(RichText::new(&t.title).strong().color(TEXT_PRIMARY));
                    ui.label(RichText::new(&t.artist).small().color(TEXT_SECONDARY));
                });
            }
        }
    }

    fn show_now_playing(&mut self, ui: &mut Ui) {
        let cur = self.player.current.clone();
        let playing = self.player.engine.state == PlaybackState::Playing;
        let pos = self.player.engine.position();

        ui.horizontal(|ui| {
            ui.label(RichText::new("NOW PLAYING").monospace().strong().color(ACCENT_WHITE));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                for (k, lbl) in VISUALIZER_STYLES {
                    let act = self.settings.visualizer_style == *k;
                    if ui.selectable_label(act, RichText::new(*lbl).small()).clicked() {
                        self.settings.visualizer_style = (*k).into();
                        self.settings.save();
                    }
                }
                if ui.small_button(if self.settings.np_lyrics { "Lyrics ●" } else { "Lyrics" }).clicked() {
                    self.settings.np_lyrics = !self.settings.np_lyrics;
                    self.settings.save();
                }
                if ui.small_button(if self.settings.np_analyzer { "Analyzer ●" } else { "Analyzer" }).clicked() {
                    self.settings.np_analyzer = !self.settings.np_analyzer;
                    self.settings.save();
                }
            });
        });
        ui.add_space(10.0);

        let cols_n = if self.settings.np_lyrics { 2 } else { 1 };
        let mut open_lyr_search = false;
        let mut seek_from_lyr = None;

        ui.columns(cols_n, |cols| {
            cols[0].vertical_centered(|ui| {
                let tex = cur
                    .as_ref()
                    .and_then(|t| self.art.get(t, &self.settings.folder_art_names));
                paint_vinyl_hero(ui, 260.0, tex, playing, ui.input(|i| i.time));
                ui.add_space(12.0);
                let title = cur.as_ref().map(|t| t.title.as_str()).unwrap_or("Nothing playing");
                let artist = cur.as_ref().map(|t| t.artist.as_str()).unwrap_or("");
                let album = cur.as_ref().map(|t| t.album.as_str()).unwrap_or("");
                ui.label(RichText::new(title).size(22.0).strong().color(ACCENT_WHITE));
                ui.label(RichText::new(format!("{artist} · {album}")).color(TEXT_SECONDARY));
                ui.add_space(12.0);
                if self.settings.np_analyzer {
                    show_analyzer_card(
                        ui,
                        &self.player.engine.analyzer,
                        &self.fft,
                        &self.player.engine.format,
                        cur.as_ref(),
                    );
                }
            });

            if self.settings.np_lyrics && cols.len() > 1 {
                seek_from_lyr = show_lyrics_view(
                    &mut cols[1],
                    &self.current_lyrics,
                    self.lyrics_loading,
                    pos,
                    self.settings.lyrics_offset,
                    self.settings.lyrics_size,
                    self.settings.lyrics_align == "center",
                    &mut open_lyr_search,
                );
            }
        });

        if let Some(sec) = seek_from_lyr {
            self.player.seek(sec);
        }
        if open_lyr_search {
            if let Some(t) = cur {
                self.lyrics_search.open_for(t);
            }
        }

        if self.settings.np_visualizer {
            ui.add_space(12.0);
            self.viz.paint(
                ui,
                &self.player.engine.analyzer,
                &self.settings.visualizer_style,
                self.settings.visualizer_bands,
                92.0,
                playing,
            );
        }
    }

    fn show_stream_page(&mut self, ui: &mut Ui, service: &str) {
        let heading = if service == "spotify" {
            "SPOTIFY IMPORT"
        } else {
            "YOUTUBE MUSIC & STREAMING"
        };
        ui.label(RichText::new(heading).monospace().size(20.0).strong().color(ACCENT_WHITE));
        ui.label(
            RichText::new("Search YouTube Music or paste any Spotify / YouTube track, album, or playlist link.")
                .small()
                .color(TEXT_SECONDARY),
        );
        ui.add_space(10.0);

        ui.horizontal(|ui| {
            let resp = ui.add(
                egui::TextEdit::singleline(&mut self.stream_query)
                    .desired_width(ui.available_width() - 120.0)
                    .hint_text("Search song/artist or paste Spotify / YouTube URL…"),
            );
            let go = pill_button(ui, if self.stream_busy { "Working…" } else { "Go" }, true).clicked()
                || (resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)));
            if go && !self.stream_busy && !self.stream_query.trim().is_empty() {
                self.stream_busy = true;
                let q = self.stream_query.trim().to_string();
                let tx = self.bg_tx.clone();
                let s = self.settings.clone();
                if is_supported_link(&q) {
                    thread::spawn(move || {
                        let _ = tx.send(BgResult::StreamImport(fetch_link(&q, &s)));
                    });
                } else {
                    thread::spawn(move || {
                        let _ = tx.send(BgResult::StreamSearch(search_youtube(&q, 20, &s.ytdlp_cookies)));
                    });
                }
            }
        });

        ui.add_space(10.0);
        if let Some(col) = self.stream_collection.clone() {
            card_frame().show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(RichText::new(&col.name).size(16.0).strong().color(ACCENT_WHITE));
                        ui.label(
                            RichText::new(format!("{} tracks · {}", col.tracks.len(), col.origin))
                                .small()
                                .color(TEXT_SECONDARY),
                        );
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if pill_button(ui, "Save as Playlist", true).clicked() {
                            if let Ok(pid) = self.lib.create_playlist(
                                &col.name,
                                Some(&col.origin),
                                Some(&col.link),
                                col.thumb.as_deref(),
                            ) {
                                let ids = self.upsert_stream_items(&col.tracks);
                                self.lib.add_to_playlist(pid, &ids);
                                self.refresh_caches();
                                self.toast(format!("Saved '{}' to Playlists", col.name));
                            }
                        }
                        if pill_button(ui, "Download All", false).clicked() {
                            let ids = self.upsert_stream_items(&col.tracks);
                            let tracks = self.lib.get_tracks_by_ids(&ids);
                            self.downloader.enqueue_many(&tracks, &self.settings);
                            self.toast("Queued all tracks for download");
                        }
                    });
                });
            });
            ui.add_space(8.0);
        }

        let results = self.stream_results.clone();
        ScrollArea::vertical().show(ui, |ui| {
            for item in &results {
                ui.horizontal(|ui| {
                    if ui.small_button("▶").clicked() {
                        let ids = self.upsert_stream_items(std::slice::from_ref(item));
                        self.player.play_tracks(ids, 0, &self.settings);
                    }
                    if ui.small_button("↓").on_hover_text("Download offline").clicked() {
                        let ids = self.upsert_stream_items(std::slice::from_ref(item));
                        if let Some(&id) = ids.first() {
                            if let Some(t) = self.lib.get_track(id) {
                                self.downloader.enqueue(t, &self.settings);
                                self.toast(format!("Queued download: {}", item.title));
                            }
                        }
                    }
                    ui.label(RichText::new(&item.title).strong().color(TEXT_PRIMARY));
                    ui.label(RichText::new(&item.artist).small().color(TEXT_SECONDARY));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(RichText::new(fmt_time(item.duration)).monospace().small().color(TEXT_MUTED));
                    });
                });
            }
        });
    }

    fn show_settings(&mut self, ui: &mut Ui, tab: SettingsTab) {
        ui.horizontal(|ui| {
            for (t, lbl) in [
                (SettingsTab::Audio, "Audio"),
                (SettingsTab::Eq, "Equalizer"),
                (SettingsTab::Library, "Library"),
                (SettingsTab::Lyrics, "Lyrics"),
                (SettingsTab::Streaming, "Streaming"),
                (SettingsTab::Shortcuts, "Shortcuts"),
            ] {
                if pill_button(ui, lbl, tab == t).clicked() {
                    self.page = Page::Settings(t);
                }
            }
        });
        ui.add_space(12.0);

        let mut changed = false;
        ScrollArea::vertical().show(ui, |ui| match tab {
            SettingsTab::Audio => {
                card_frame().show(ui, |ui| {
                    ui.label(RichText::new("OUTPUT DEVICE (WASAPI SHARED)").monospace().small().color(TEXT_SECONDARY));
                    ui.add_space(6.0);
                    let cur_dev = self
                        .settings
                        .output_device
                        .clone()
                        .unwrap_or_else(|| "System Default".into());
                    egui::ComboBox::from_id_salt("output_device_combo")
                        .selected_text(cur_dev)
                        .width(340.0)
                        .show_ui(ui, |ui| {
                            if ui.selectable_label(self.settings.output_device.is_none(), "System Default").clicked() {
                                self.settings.output_device = None;
                                self.player.engine.set_device(None);
                                changed = true;
                            }
                            for dev in &self.output_devices {
                                let sel = self.settings.output_device.as_deref() == Some(dev.as_str());
                                if ui.selectable_label(sel, dev).clicked() {
                                    self.settings.output_device = Some(dev.clone());
                                    self.player.engine.set_device(Some(dev.clone()));
                                    changed = true;
                                }
                            }
                        });
                    ui.add_space(8.0);
                    changed |= ui.checkbox(&mut self.settings.gapless, "Gapless playback").changed();
                    ui.horizontal(|ui| {
                        ui.label("Crossfade (s)");
                        changed |= ui.add(egui::Slider::new(&mut self.settings.crossfade, 0.0..=12.0)).changed();
                    });
                    ui.horizontal(|ui| {
                        ui.label("Loudness leveling");
                        for (k, lbl) in [("off", "Off"), ("rg_track", "RG Track"), ("rg_album", "RG Album"), ("smart", "Smart LUFS")] {
                            if ui.selectable_label(self.settings.leveling == k, lbl).clicked() {
                                self.settings.leveling = k.into();
                                changed = true;
                            }
                        }
                    });
                    ui.add_space(6.0);
                    changed |= ui.checkbox(&mut self.settings.limiter, "Soft limiter (prevent clipping)").changed();
                    changed |= ui.checkbox(&mut self.settings.mono, "Downmix to Mono").changed();
                    changed |= ui.checkbox(&mut self.settings.swap_channels, "Swap L / R channels").changed();
                    ui.horizontal(|ui| {
                        ui.label("Stereo width");
                        changed |= ui.add(egui::Slider::new(&mut self.settings.stereo_width, 0.0..=2.0)).changed();
                    });
                    ui.horizontal(|ui| {
                        ui.label("Balance");
                        changed |= ui.add(egui::Slider::new(&mut self.settings.balance, -1.0..=1.0)).changed();
                    });
                });
            }
            SettingsTab::Eq => {
                card_frame().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        changed |= ui.checkbox(&mut self.settings.eq_enabled, "Enable 10-Band Parametric EQ").changed();
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.small_button("Reset Flat").clicked() {
                                self.settings.eq_gains = [0.0; 10];
                                self.settings.eq_preamp = 0.0;
                                self.settings.bass_boost = 0.0;
                                self.settings.eq_preset = "Flat".into();
                                changed = true;
                            }
                        });
                    });
                    ui.add_space(8.0);
                    paint_eq_curve(ui, &self.settings.eq_gains, self.settings.eq_preamp, self.settings.bass_boost);
                    ui.add_space(10.0);

                    ui.horizontal_wrapped(|ui| {
                        for &(name, gains) in EQ_PRESETS {
                            if ui.selectable_label(self.settings.eq_preset == name, name).clicked() {
                                self.settings.eq_preset = name.into();
                                self.settings.eq_gains = gains;
                                self.settings.eq_enabled = true;
                                changed = true;
                            }
                        }
                    });
                    ui.add_space(10.0);

                    ui.columns(10, |cols| {
                        for i in 0..10 {
                            cols[i].vertical_centered(|ui| {
                                ui.label(RichText::new(format!("{:+.0}", self.settings.eq_gains[i])).monospace().small().color(TEXT_SECONDARY));
                                changed |= ui
                                    .add(
                                        egui::Slider::new(&mut self.settings.eq_gains[i], -12.0..=12.0)
                                            .vertical()
                                            .show_value(false),
                                    )
                                    .changed();
                                ui.label(RichText::new(EQ_LABELS[i]).monospace().small().color(TEXT_PRIMARY));
                            });
                        }
                    });
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        ui.label("Preamp (dB)");
                        changed |= ui.add(egui::Slider::new(&mut self.settings.eq_preamp, -12.0..=12.0)).changed();
                        ui.label("Bass Boost (dB)");
                        changed |= ui.add(egui::Slider::new(&mut self.settings.bass_boost, 0.0..=12.0)).changed();
                    });
                });
            }
            SettingsTab::Library => {
                card_frame().show(ui, |ui| {
                    changed |= ui.checkbox(&mut self.settings.scan_on_start, "Scan watched folders on startup").changed();
                    if ui.checkbox(&mut self.settings.watch_folders, "Watch folders for live changes").changed() {
                        self.scanner.refresh_watch(self.settings.watch_folders);
                        changed = true;
                    }
                    changed |= ui.checkbox(&mut self.settings.resume_session, "Resume playback queue on startup").changed();
                    changed |= ui.checkbox(&mut self.settings.sidebar_compact, "Compact sidebar").changed();
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if pill_button(ui, "Rescan All Folders", true).clicked() {
                            self.scanner.scan_all();
                        }
                        if pill_button(ui, "Reset Play Stats", false).clicked() {
                            self.lib.reset_stats();
                            self.toast("Play counts & history cleared");
                        }
                    });
                });
            }
            SettingsTab::Lyrics => {
                card_frame().show(ui, |ui| {
                    changed |= ui.checkbox(&mut self.settings.online_lyrics, "Auto-fetch lyrics online (LRCLIB)").changed();
                    ui.horizontal(|ui| {
                        ui.label("Font size");
                        changed |= ui.add(egui::Slider::new(&mut self.settings.lyrics_size, 16.0..=38.0)).changed();
                    });
                    ui.horizontal(|ui| {
                        ui.label("Sync offset (s)");
                        changed |= ui.add(egui::Slider::new(&mut self.settings.lyrics_offset, -5.0..=5.0)).changed();
                    });
                    ui.horizontal(|ui| {
                        ui.label("Save mode:");
                        for (k, lbl) in [("lrc", ".lrc Sidecar"), ("embed", "Embed in File"), ("cache", "Cache Only")] {
                            if ui.selectable_label(self.settings.lyrics_batch_mode == k, lbl).clicked() {
                                self.settings.lyrics_batch_mode = k.into();
                                changed = true;
                            }
                        }
                    });
                    ui.add_space(10.0);
                    if let Some((done, total, found, ref cur)) = self.batch_progress {
                        ui.label(RichText::new(format!("Fetching {done}/{total} ({found} found) — {cur}")).small().color(TEXT_SECONDARY));
                        if pill_button(ui, "Cancel Batch Fetch", false).clicked() {
                            self.lyrics_batch.cancel();
                        }
                    } else if pill_button(ui, "Fetch All Lyrics for Library", true).clicked() {
                        let all = self.lib.all_tracks("artist");
                        self.lyrics_batch.start(all, self.settings.lyrics_batch_mode.clone(), true);
                    }
                });
            }
            SettingsTab::Streaming => {
                card_frame().show(ui, |ui| {
                    let ytdlp_ok = ytdlp_path();
                    let ffmpeg_ok = ffmpeg_path();
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("yt-dlp:").monospace().color(TEXT_SECONDARY));
                        ui.label(
                            RichText::new(ytdlp_ok.as_deref().unwrap_or("Not found"))
                                .monospace()
                                .color(if ytdlp_ok.is_some() { ACCENT_WHITE } else { ACCENT_RED }),
                        );
                        if ytdlp_ok.is_none() && pill_button(ui, "Download yt-dlp.exe", true).clicked() {
                            let tx = self.bg_tx.clone();
                            self.toast("Downloading official yt-dlp.exe…");
                            thread::spawn(move || {
                                let _ = tx.send(BgResult::YtDlpInstall(download_ytdlp_binary()));
                            });
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("ffmpeg:").monospace().color(TEXT_SECONDARY));
                        ui.label(
                            RichText::new(ffmpeg_ok.as_deref().unwrap_or("Not found (optional: winget install Gyan.FFmpeg)"))
                                .monospace()
                                .color(if ffmpeg_ok.is_some() { ACCENT_WHITE } else { TEXT_MUTED }),
                        );
                    });
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        ui.label("Download format:");
                        for fmt in ["m4a", "mp3", "opus", "flac", "native"] {
                            if ui.selectable_label(self.settings.download_format == fmt, fmt.to_uppercase()).clicked() {
                                self.settings.download_format = fmt.into();
                                changed = true;
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("Browser cookies:");
                        for ck in ["none", "chrome", "edge", "firefox", "brave"] {
                            if ui.selectable_label(self.settings.ytdlp_cookies == ck, ck).clicked() {
                                self.settings.ytdlp_cookies = ck.into();
                                changed = true;
                            }
                        }
                    });
                    changed |= ui.checkbox(&mut self.settings.playlist_autodownload, "Auto-download new tracks on playlist sync").changed();
                    ui.add_space(8.0);
                    ui.label(RichText::new("OPTIONAL SPOTIFY API (FOR PLAYLISTS > 100 TRACKS)").monospace().small().color(TEXT_MUTED));
                    ui.horizontal(|ui| {
                        ui.label("Client ID");
                        changed |= ui.text_edit_singleline(&mut self.settings.spotify_client_id).changed();
                    });
                    ui.horizontal(|ui| {
                        ui.label("Client Secret");
                        changed |= ui.add(egui::TextEdit::singleline(&mut self.settings.spotify_client_secret).password(true)).changed();
                    });
                });
            }
            SettingsTab::Shortcuts => {
                card_frame().show(ui, |ui| {
                    egui::Grid::new("shortcuts_grid").num_columns(2).spacing([28.0, 6.0]).show(ui, |ui| {
                        for (k, desc) in [
                            ("Space", "Play / Pause"),
                            ("Ctrl + ← / →", "Previous / Next track"),
                            ("← / →  (Shift)", "Seek ±5s (±30s)"),
                            ("Ctrl + ↑ / ↓", "Volume up / down"),
                            ("M", "Mute / Unmute"),
                            ("Ctrl + S / R", "Toggle Shuffle / Cycle Repeat"),
                            ("Ctrl + K", "Global Search"),
                            ("Ctrl + Q", "Toggle Queue drawer"),
                            ("Ctrl + L", "Toggle Lyrics in Now Playing"),
                            ("Ctrl + D", "Toggle Favorite"),
                            ("Ctrl + E", "Open Tag Editor for current track"),
                            ("Ctrl + M / Ctrl+Shift+M", "Mini Player / Small Player"),
                            ("F11", "Immersive Fullscreen Now Playing"),
                            ("Ctrl + ,", "Open Settings"),
                        ] {
                            ui.label(RichText::new(k).monospace().strong().color(ACCENT_WHITE));
                            ui.label(RichText::new(desc).color(TEXT_SECONDARY));
                            ui.end_row();
                        }
                    });
                });
            }
        });

        if changed {
            self.settings.save();
            self.player.sync_settings(&self.settings);
        }
    }

    fn show_about(&self, ui: &mut Ui) {
        let stats = self.lib.stats();
        ui.vertical_centered(|ui| {
            ui.add_space(20.0);
            if let Some(ref tex) = self.logo_tex {
                ui.add(egui::Image::new(tex).max_size(vec2(96.0, 96.0)).rounding(20.0));
            }
            ui.add_space(12.0);
            ui.label(RichText::new(APP_NAME).monospace().size(30.0).strong().color(ACCENT_WHITE));
            ui.label(RichText::new(format!("v{APP_VERSION} · {APP_TAGLINE}")).color(TEXT_SECONDARY));
            ui.add_space(14.0);
            ui.label(
                RichText::new(format!(
                    "{} tracks  ·  {} albums  ·  {} artists  ·  {} lossless",
                    stats.total_tracks, stats.total_albums, stats.total_artists, stats.lossless_count
                ))
                .monospace()
                .small()
                .color(TEXT_MUTED),
            );
            ui.add_space(16.0);
            if pill_button(ui, "Open GitHub Repository", false).clicked() {
                let _ = open::that(APP_REPO);
            }
        });
    }
}

impl eframe::App for BeatsApp {
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        if !self.dwm_applied {
            apply_dark_rounded_frame();
            self.dwm_applied = true;
        }

        self.poll_background(ctx);
        self.handle_shortcuts(ctx);

        // Request smooth repaint while playing for visualizer & progress bar
        if self.player.engine.state == PlaybackState::Playing || self.scanner.is_running() {
            ctx.request_repaint_after(Duration::from_millis(33));
        }

        // Secondary viewports
        if self.tag_editor.show(ctx, &self.lib, &self.settings.folder_art_names) {
            if let Some(ref cur) = self.player.current {
                self.art.invalidate(cur.id);
                self.player.current = self.lib.get_track(cur.id);
            }
            self.refresh_caches();
        }
        if let Some(saved_lyr) = self.lyrics_search.show(ctx, &self.settings.lyrics_batch_mode) {
            self.current_lyrics = Lyrics::from_text(&saved_lyr, "LRCLIB");
            self.toast("Lyrics saved to track");
        }
        show_compact_viewport(
            ctx,
            &mut self.compact_mode,
            &mut self.compact_pinned,
            &mut self.player,
            &mut self.settings,
            &mut self.art,
            &mut self.viz,
        );

        // Main window chrome
        if !self.fullscreen_np {
            self.show_titlebar(ctx);
            self.show_sidebar(ctx);
        }
        self.show_player_bar(ctx);
        if !self.fullscreen_np {
            self.show_queue_drawer(ctx);
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(BG_BLACK).inner_margin(20.0))
            .show(ctx, |ui| {
                let page = self.page.clone();
                match page {
                    Page::Home => self.show_home(ui),
                    Page::Songs => {
                        let list = self.track_cache.clone();
                        self.show_track_table(ui, ctx, "Songs", &format!("{} tracks", list.len()), &list, None);
                    }
                    Page::Albums => {
                        ui.label(RichText::new("Albums").size(24.0).strong().color(ACCENT_WHITE));
                        ui.add_space(10.0);
                        let albums = self.albums_cache.clone();
                        let mut open_album = None;
                        ScrollArea::vertical().show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                for a in &albums {
                                    card_frame().show(ui, |ui| {
                                        ui.set_width(170.0);
                                        ui.label(RichText::new(&a.album).strong().color(TEXT_PRIMARY));
                                        ui.label(RichText::new(&a.album_artist).small().color(TEXT_SECONDARY));
                                        ui.label(RichText::new(format!("{} tracks", a.track_count)).monospace().small().color(TEXT_MUTED));
                                        if ui.small_button("Open").clicked() {
                                            open_album = Some((a.album.clone(), a.album_artist.clone()));
                                        }
                                    });
                                }
                            });
                        });
                        if let Some((album, album_artist)) = open_album {
                            self.navigate(Page::AlbumDetail { album, album_artist });
                        }
                    }
                    Page::AlbumDetail { album, album_artist } => {
                        let list = self.track_cache.clone();
                        self.show_track_table(ui, ctx, &album, &album_artist, &list, None);
                    }
                    Page::Artists => {
                        ui.label(RichText::new("Artists").size(24.0).strong().color(ACCENT_WHITE));
                        ui.add_space(10.0);
                        let artists = self.artists_cache.clone();
                        let mut open_artist = None;
                        ScrollArea::vertical().show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                for a in &artists {
                                    card_frame().show(ui, |ui| {
                                        ui.set_width(170.0);
                                        ui.label(RichText::new(&a.name).strong().color(TEXT_PRIMARY));
                                        ui.label(
                                            RichText::new(format!("{} albums · {} tracks", a.album_count, a.track_count))
                                                .small()
                                                .color(TEXT_SECONDARY),
                                        );
                                        if ui.small_button("Open").clicked() {
                                            open_artist = Some(a.name.clone());
                                        }
                                    });
                                }
                            });
                        });
                        if let Some(name) = open_artist {
                            self.navigate(Page::ArtistDetail { name });
                        }
                    }
                    Page::ArtistDetail { name } => {
                        let list = self.track_cache.clone();
                        self.show_track_table(ui, ctx, &name, &format!("{} tracks", list.len()), &list, None);
                    }
                    Page::Genres => {
                        ui.label(RichText::new("Genres").size(24.0).strong().color(ACCENT_WHITE));
                        ui.add_space(10.0);
                        let genres = self.genres_cache.clone();
                        let mut open_g = None;
                        ui.horizontal_wrapped(|ui| {
                            for g in &genres {
                                if pill_button(ui, &format!("{} ({})", g.name, g.track_count), false).clicked() {
                                    open_g = Some(g.name.clone());
                                }
                            }
                        });
                        if let Some(name) = open_g {
                            self.navigate(Page::GenreDetail { name });
                        }
                    }
                    Page::GenreDetail { name } => {
                        let list = self.track_cache.clone();
                        self.show_track_table(ui, ctx, &name, &format!("{} tracks", list.len()), &list, None);
                    }
                    Page::Folders => {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Music Folders").size(24.0).strong().color(ACCENT_WHITE));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if pill_button(ui, "+ Add Folder", true).clicked() {
                                    if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                                        self.lib.add_folder(&dir.to_string_lossy());
                                        self.scanner.refresh_watch(self.settings.watch_folders);
                                        self.scanner.scan_all();
                                    }
                                }
                                if pill_button(ui, "Rescan All", false).clicked() {
                                    self.scanner.scan_all();
                                }
                            });
                        });
                        ui.add_space(12.0);
                        for (path, cnt) in self.lib.list_folders() {
                            card_frame().show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.vertical(|ui| {
                                        ui.label(RichText::new(&path).strong().color(TEXT_PRIMARY));
                                        ui.label(RichText::new(format!("{cnt} tracks")).small().color(TEXT_SECONDARY));
                                    });
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if ui.small_button("Remove").clicked() {
                                            self.lib.remove_folder(&path);
                                            self.scanner.refresh_watch(self.settings.watch_folders);
                                            self.refresh_caches();
                                        }
                                    });
                                });
                            });
                            ui.add_space(6.0);
                        }
                    }
                    Page::Smart(kind) => {
                        let list = self.track_cache.clone();
                        let heading = match kind.as_str() {
                            "recent_played" => "Recently Played",
                            "most_played" => "Most Played",
                            "recent_added" => "Recently Added",
                            "favorites" => "Favorites",
                            "never_played" => "Never Played",
                            "discovery" => "Random Discovery",
                            "lossless" => "Lossless",
                            "hires" => "Hi-Res Audio",
                            _ => "Smart List",
                        };
                        self.show_track_table(ui, ctx, heading, &format!("{} tracks", list.len()), &list, None);
                    }
                    Page::Playlist(pid) => {
                        let list = self.track_cache.clone();
                        let name = self
                            .playlists_cache
                            .iter()
                            .find(|p| p.id == pid)
                            .map(|p| p.name.clone())
                            .unwrap_or_else(|| "Playlist".into());
                        self.show_track_table(ui, ctx, &name, &format!("{} tracks", list.len()), &list, Some(pid));
                    }
                    Page::Search => {
                        let list = self.track_cache.clone();
                        let sub = format!("Results for '{}'", self.global_search.trim());
                        self.show_track_table(ui, ctx, "Search", &sub, &list, None);
                    }
                    Page::Stream { service } => self.show_stream_page(ui, &service),
                    Page::NowPlaying => self.show_now_playing(ui),
                    Page::Settings(tab) => self.show_settings(ui, tab),
                    Page::About => self.show_about(ui),
                }
            });

        // Floating toast banner
        if let Some((ref msg, until)) = self.toast {
            if Instant::now() < until {
                egui::Area::new(egui::Id::new("beats_toast"))
                    .anchor(egui::Align2::CENTER_BOTTOM, vec2(0.0, -96.0))
                    .show(ctx, |ui| {
                        egui::Frame::none()
                            .fill(ACCENT_WHITE)
                            .rounding(Rounding::same(999.0))
                            .inner_margin(egui::Margin::symmetric(16.0, 8.0))
                            .show(ui, |ui| {
                                ui.label(RichText::new(msg).color(BG_BLACK).strong());
                            });
                    });
            } else {
                self.toast = None;
            }
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.player.save_session(&mut self.settings);
        self.player.engine.shutdown();
    }
}
