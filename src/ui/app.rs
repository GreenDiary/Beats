//! Main Beats egui/eframe application shell and all views.
use crate::audio::analyzer::SpectrumAnalyzer;
use crate::audio::dsp::{EQ_LABELS, EQ_PRESETS};
use crate::audio::engine::{list_output_devices, PlaybackState};
use crate::config::{Settings, APP_NAME, APP_REPO, APP_VERSION};
use crate::library::db::{AlbumSummary, ArtistSummary, GenreSummary, Library, Playlist, Track};
use crate::library::downloader::{DownloadEvent, DownloadStatus, Downloader};
use crate::library::lyrics::{load_lyrics_with_status, BatchLyricsEvent, Lyrics, LyricsBatchRunner};
use crate::library::scanner::{ScanEvent, Scanner};
use crate::library::streaming::{
    download_deno_binary, download_ffmpeg_binary, download_ytdlp_binary, fetch_link, ffmpeg_path,
    is_supported_link, js_runtime_path, search_youtube, ytdlp_path, ImportedCollection, StreamItem,
    DENO_OFFICIAL_URL, FFMPEG_OFFICIAL_URL, YTDLP_OFFICIAL_URL,
};
use crate::platform::windows::{apply_dark_rounded_frame, is_borderless_fullscreen, is_window_maximized, is_window_occluded, local_hour, max_button_visual_state, minimize_window, restore_and_focus_window, set_borderless_fullscreen, set_max_button_rect, toggle_maximize_window, trim_working_set, PlatformBridge, PlatformEvent};
use crate::player::{Player, SleepMode};
use crate::ui::art::{cleanup_smtc_covers, export_smtc_cover, ArtCache};
use crate::ui::lyrics_search::LyricsSearchState;
use crate::ui::shaper::ShapedTextCache;
use crate::ui::style::{
    apply_amoled_style, beats_slider, beats_vslider, card_frame, chip_button, close_button,
    download_icon_button, paint_download_indicator,
    fmt_time, fullscreen_icon_button, header_action_button, home_circle_button, install_system_fallback_fonts,
    nav_arrow_button, new_playlist_plus_button, nothing_nav_button, paint_action_icon,
    paint_nothing_text, paint_panel_crossfade,
    action_icon_button, is_offline_error, paint_offline_icon, paint_playing_bars, paint_search_icon,
    panel_frame, pill_button, play_pause_icon_button, OFFLINE_MSG,
    repeat_icon_button, shuffle_icon_button, sidebar_collapse_button, transport_icon_button,
    queue_icon_button, sleep_timer_icon_button, volume_icon_button, window_ctrl_button, ActionIcon, SidebarIcon, WindowCtrlKind, ACCENT_GREEN, ACCENT_RED, ACCENT_WHITE, AMBIENT_GLOW_TOP,
    BG_BLACK, BORDER_HAIRLINE, SURFACE_ACTIVE, SURFACE_CARD, SURFACE_HOVER, SURFACE_PANEL, SURFACE_PILL,
    TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY,
};
use crate::ui::tageditor::{OpenOutcome, TagEditorState};
use crate::ui::visuals::{
    paint_eq_curve, paint_vinyl_hero, show_analyzer_card, show_lyrics_view,
};
use egui::{
    pos2, vec2, Align, Color32, Context, Key, Layout, Pos2, Rect, RichText, Rounding, ScrollArea,
    Sense, Stroke, TextureHandle, TextureOptions, Ui, ViewportCommand,
};
use std::collections::HashMap;
use std::path::Path;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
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
    LyricsLoaded(i64, Lyrics, bool),
    StreamSearch(Result<Vec<StreamItem>, String>),
    StreamImport(Result<ImportedCollection, String>),
    PlaylistSynced(i64, Result<ImportedCollection, String>),
    YtDlpInstall(Result<String, String>),
    FfmpegInstall(Result<String, String>),
    DenoInstall(Result<String, String>),
}

#[derive(Clone)]
struct HomeStarterCard {
    title: String,
    subtitle: String,
    sample_track_id: Option<i64>,
    target: Page,
}

/// Paint a clean borderless rounded cover art thumbnail (or minimalist vinyl fallback).
fn paint_cover_thumb(ui: &mut Ui, size: f32, tex: Option<&TextureHandle>, rounding: f32) -> egui::Response {
    if let Some(t) = tex {
        ui.add(
            egui::Image::new(t)
                .fit_to_exact_size(vec2(size, size))
                .rounding(Rounding::same(rounding))
                .sense(Sense::click()),
        )
    } else {
        let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
        let p = ui.painter_at(rect);
        p.rect_filled(rect, Rounding::same(rounding), SURFACE_PILL);
        let r = size * 0.30;
        p.circle_filled(rect.center(), r, Color32::from_rgb(56, 56, 56));
        p.circle_filled(rect.center(), r * 0.36, SURFACE_PANEL);
        p.circle_filled(rect.center(), (r * 0.14).max(2.0), ACCENT_GREEN);
        resp
    }
}

/// Paint a clean frameless cover art tile (no outer box or border) for symmetrical Albums & Artists grids.
fn paint_frameless_art(ui: &mut Ui, size: f32, tex: Option<&TextureHandle>, rounding: f32) -> egui::Response {
    if let Some(t) = tex {
        ui.add(
            egui::Image::new(t)
                .fit_to_exact_size(vec2(size, size))
                .rounding(Rounding::same(rounding))
                .sense(Sense::click()),
        )
    } else {
        let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
        let p = ui.painter_at(rect);
        p.rect_filled(rect, Rounding::same(rounding), SURFACE_CARD);
        let r = size * 0.28;
        p.circle_filled(rect.center(), r, Color32::from_rgb(52, 52, 52));
        p.circle_filled(rect.center(), r * 0.36, SURFACE_PANEL);
        p.circle_filled(rect.center(), (r * 0.14).max(3.0), ACCENT_GREEN);
        resp
    }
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
    nav_back: Vec<Page>,
    nav_forward: Vec<Page>,
    ambient_color: [f32; 3],
    playing_bars: [f32; 3],
    pub show_queue: bool,
    pub fullscreen_np: bool,
    pub window_fullscreen: bool,
    pending_fs: Option<(bool, bool)>,
    lyrics_no_anim_frames: u8,
    pub show_remaining: bool,
    pub active_quick_mix: Option<String>,
    queue_btn_flash: Option<(&'static str, Instant)>,
    pub seek_drag: Option<f32>,

    // Cached view data
    pub track_cache: Vec<Track>,
    pub albums_cache: Vec<AlbumSummary>,
    pub artists_cache: Vec<ArtistSummary>,
    pub genres_cache: Vec<GenreSummary>,
    pub playlists_cache: Arc<Vec<Playlist>>,
    sample_tracks: HashMap<i64, Track>,
    queue_cache_ids: Vec<i64>,
    queue_tracks_cache: Vec<Track>,
    cache_gen: u64,
    home_total_tracks: usize,
    home_starter_cards: Vec<HomeStarterCard>,
    home_recent_tracks: Vec<Track>,
    settings_dirty_at: Option<Instant>,
    cached_ytdlp: Option<String>,
    cached_ffmpeg: Option<String>,
    cached_js_runtime: Option<(&'static str, String)>,
    pub sort_order: String,
    pub track_filter: String,
    pub global_search: String,
    pub focus_search: bool,

    // Active lyrics
    pub lyrics_track_id: Option<i64>,
    pub current_lyrics: Lyrics,
    pub lyrics_loading: bool,
    lyrics_network_failed: bool,
    lyrics_retry_after: Option<Instant>,

    // Batch lyrics progress
    pub batch_progress: Option<(usize, usize, usize, String)>,

    // Stream page state
    pub stream_query: String,
    pub stream_busy: bool,
    pub stream_results: Vec<StreamItem>,
    pub stream_collection: Option<ImportedCollection>,
    ytdlp_downloading: bool,
    ffmpeg_downloading: bool,
    deno_downloading: bool,

    // New playlist input
    pub new_playlist_open: bool,
    pub new_playlist_name: String,

    // Output devices list
    pub output_devices: Vec<String>,
    pub scan_status: Option<String>,
    pub active_download_title: Option<String>,
    pub toasts: Vec<(String, Instant)>,

    // Visual helpers & viewports
    pub art: ArtCache,
    pub fft: SpectrumAnalyzer,
    pub logo_tex: Option<TextureHandle>,
    sidebar_icons_tex: Option<TextureHandle>,
    action_icons_tex: Option<TextureHandle>,
    pub selected_track: Option<i64>,
    was_scanner_paused: bool,
    suppress_fs_scan_until: Option<Instant>,
    queue_selected_idx: Option<usize>,
    queue_drag_from: Option<usize>,
    queue_drag_origin: Option<Pos2>,
    queue_drag_active: bool,
    last_queue_active: Option<(Option<usize>, Option<i64>)>,
    queue_scroll_offset: f32,
    queue_scroll_anim: Option<(f32, f32)>,
    lyrics_search_slide: f32,
    last_row_play: Option<(i64, Instant)>,
    pub shaped_text: ShapedTextCache,
    pub tag_editor: TagEditorState,
    pub lyrics_search: LyricsSearchState,

    bg_tx: Sender<BgResult>,
    bg_rx: Receiver<BgResult>,
    dwm_applied: bool,
    was_minimized: bool,
    window_occluded: bool,
    last_occlusion_check: Instant,
    last_session_save: Instant,
    last_saved_track_id: Option<i64>,
    smtc_cover_track_id: Option<i64>,
    smtc_cover_url: Option<String>,
    smtc_cover_retry_after: Option<Instant>,
    smtc_cover_tx: mpsc::Sender<(i64, Option<String>)>,
    smtc_cover_rx: mpsc::Receiver<(i64, Option<String>)>,
    last_fs_scan: Instant,
    update_notified: bool,
}

impl BeatsApp {
    pub fn new(cc: &eframe::CreationContext<'_>, logo_rgba: Vec<u8>, lw: u32, lh: u32) -> Self {
        install_system_fallback_fonts(&cc.egui_ctx);
        apply_amoled_style(&cc.egui_ctx);
        let logo_img = if let Some(buf) = image::RgbaImage::from_raw(lw, lh, logo_rgba.clone()) {
            let small = image::imageops::resize(&buf, 128, 128, image::imageops::FilterType::Triangle);
            egui::ColorImage::from_rgba_unmultiplied([128, 128], small.as_raw())
        } else {
            egui::ColorImage::from_rgba_unmultiplied([lw as usize, lh as usize], &logo_rgba)
        };
        let logo_tex = cc
            .egui_ctx
            .load_texture("beats_logo", logo_img, TextureOptions::LINEAR);

        const SIDEBAR_ICONS_PNG: &[u8] = include_bytes!("../../assets/sidebar_icons.png");
        let sidebar_icons_tex = image::load_from_memory(SIDEBAR_ICONS_PNG).ok().map(|im| {
            let rgba = im.to_rgba8();
            let (w, h) = rgba.dimensions();
            let cimg = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], rgba.as_raw());
            cc.egui_ctx
                .load_texture("beats_sidebar_icons", cimg, TextureOptions::LINEAR)
        });
        const ACTION_ICONS_PNG: &[u8] = include_bytes!("../../assets/action_icons.png");
        let action_icons_tex = image::load_from_memory(ACTION_ICONS_PNG).ok().map(|im| {
            let rgba = im.to_rgba8();
            let (w, h) = rgba.dimensions();
            let cimg = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], rgba.as_raw());
            cc.egui_ctx
                .load_texture("beats_action_icons", cimg, TextureOptions::LINEAR)
        });

        let settings = Settings::load();
        let lib = Library::open_default().expect("open library.db");
        let mut player = Player::new(lib.clone(), &settings);
        let mut scanner = Scanner::new(lib.clone());
        scanner.refresh_watch(settings.watch_folders);
        scanner.sweep_stale_tag_temps();
        if settings.scan_on_start && !lib.list_folders().is_empty() {
            scanner.scan_all();
        }
        player.restore_session(&settings);
        let initial_track_id = player.current.as_ref().map(|t| t.id);
        let initial_lyrics_slide = if settings.np_lyrics { 1.0 } else { 0.0 };

        let downloader = Downloader::new(lib.clone());
        let platform = PlatformBridge::new(&cc.egui_ctx, &logo_rgba, lw, lh);
        let (bg_tx, bg_rx) = mpsc::channel();
        let (smtc_cover_tx, smtc_cover_rx) = mpsc::channel();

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
            nav_back: Vec::new(),
            nav_forward: Vec::new(),
            playing_bars: [0.22, 0.34, 0.26],
            ambient_color: [
                AMBIENT_GLOW_TOP.r() as f32,
                AMBIENT_GLOW_TOP.g() as f32,
                AMBIENT_GLOW_TOP.b() as f32,
            ],
            show_queue: false,
            fullscreen_np: false,
            window_fullscreen: false,
            pending_fs: None,
            lyrics_no_anim_frames: 0,
            show_remaining: false,
            active_quick_mix: None,
            queue_btn_flash: None,
            seek_drag: None,
            track_cache: Vec::new(),
            albums_cache: Vec::new(),
            artists_cache: Vec::new(),
            genres_cache: Vec::new(),
            playlists_cache: Arc::new(Vec::new()),
            sample_tracks: HashMap::new(),
            queue_cache_ids: Vec::new(),
            queue_tracks_cache: Vec::new(),
            cache_gen: 0,
            home_total_tracks: 0,
            home_starter_cards: Vec::new(),
            home_recent_tracks: Vec::new(),
            settings_dirty_at: None,
            cached_ytdlp: ytdlp_path(),
            cached_ffmpeg: ffmpeg_path(),
            cached_js_runtime: js_runtime_path(),
            sort_order: "artist".into(),
            track_filter: String::new(),
            global_search: String::new(),
            focus_search: false,
            lyrics_track_id: None,
            current_lyrics: Lyrics::default(),
            lyrics_loading: false,
            lyrics_network_failed: false,
            lyrics_retry_after: None,
            batch_progress: None,
            stream_query: String::new(),
            stream_busy: false,
            stream_results: Vec::new(),
            stream_collection: None,
            ytdlp_downloading: false,
            ffmpeg_downloading: false,
            deno_downloading: false,
            new_playlist_open: false,
            new_playlist_name: String::new(),
            output_devices: list_output_devices(),
            scan_status: None,
            active_download_title: None,
            toasts: Vec::new(),
            art: ArtCache::new(),
            fft: SpectrumAnalyzer::new(),
            logo_tex: Some(logo_tex),
            sidebar_icons_tex,
            action_icons_tex,
            selected_track: None,
            was_scanner_paused: false,
            suppress_fs_scan_until: None,
            queue_selected_idx: None,
            queue_drag_from: None,
            queue_drag_origin: None,
            queue_drag_active: false,
            last_queue_active: None,
            queue_scroll_offset: 0.0,
            queue_scroll_anim: None,
            lyrics_search_slide: initial_lyrics_slide,
            last_row_play: None,
            shaped_text: ShapedTextCache::new(),
            tag_editor: TagEditorState::new(),
            lyrics_search: LyricsSearchState::new(),
            bg_tx,
            bg_rx,
            dwm_applied: false,
            was_minimized: false,
            window_occluded: false,
            last_occlusion_check: Instant::now(),
            last_session_save: Instant::now(),
            last_saved_track_id: initial_track_id,
            smtc_cover_track_id: None,
            smtc_cover_url: None,
            smtc_cover_retry_after: None,
            smtc_cover_tx,
            smtc_cover_rx,
            last_fs_scan: Instant::now(),
            update_notified: false,
        };
        app.refresh_caches();
        app
    }

    /// Debounces rapid duplicate click+double-click triggers on the same song row.
    fn should_play_row(&mut self, track_id: i64) -> bool {
        let now = Instant::now();
        if let Some((prev_id, when)) = self.last_row_play {
            if prev_id == track_id && now.duration_since(when) < Duration::from_millis(450) {
                return false;
            }
        }
        self.last_row_play = Some((track_id, now));
        true
    }

    pub fn toast(&mut self, msg: impl Into<String>) {
        let raw = msg.into();
        let clean = if is_offline_error(&raw) {
            OFFLINE_MSG.to_string()
        } else {
            raw
        };
        let exp = Instant::now() + Duration::from_secs(4);
        if let Some(existing) = self.toasts.iter_mut().find(|(m, _)| m == &clean) {
            existing.1 = exp;
            return;
        }
        self.toasts.push((clean, exp));
        if self.toasts.len() > 3 {
            let excess = self.toasts.len() - 3;
            self.toasts.drain(0..excess);
        }
    }

    fn open_tag_editor(&mut self, tracks: Vec<Track>, ctx: &Context) {
        match self.tag_editor.open_for(tracks, ctx) {
            OpenOutcome::Opened => {
                self.lyrics_search.open = false;
                self.shaped_text.clear();
            }
            OpenOutcome::Empty => self.toast("No local tracks to edit tags"),
            OpenOutcome::Busy => {
                self.toast("Tag Editor is busy — wait or cancel the current batch first")
            }
            OpenOutcome::ConfirmDiscard => {
                self.toast("Tag Editor has unsaved edits — confirm in the Tag Editor window")
            }
        }
    }

    fn request_fullscreen(&mut self, ctx: &Context, window: bool, np: bool) {
        self.pending_fs = Some((window, np));
        set_borderless_fullscreen(window);
        ctx.request_repaint();
    }

    pub fn navigate(&mut self, target: Page) {
        if target != self.page {
            self.nav_back.push(self.page.clone());
            if self.nav_back.len() > 50 {
                self.nav_back.remove(0);
            }
            self.nav_forward.clear();
        }
        if self.page != Page::NowPlaying && target == Page::NowPlaying {
            self.prev_page = self.page.clone();
        }
        let is_discovery = matches!(&target, Page::Smart(k) if k == "discovery");
        self.page = target;
        self.track_filter.clear();
        self.selected_track = None;
        self.refresh_page_data();
        if is_discovery && !self.track_cache.is_empty() {
            let ids: Vec<i64> = self.track_cache.iter().map(|t| t.id).collect();
            self.player.play_tracks(ids, 0, &self.settings);
        }
    }

    fn navigate_back(&mut self) {
        if let Some(prev) = self.nav_back.pop() {
            self.nav_forward.push(self.page.clone());
            self.page = prev;
            self.track_filter.clear();
            self.selected_track = None;
            self.refresh_page_data();
        }
    }

    fn navigate_forward(&mut self) {
        if let Some(next) = self.nav_forward.pop() {
            self.nav_back.push(self.page.clone());
            self.page = next;
            self.track_filter.clear();
            self.selected_track = None;
            self.refresh_page_data();
        }
    }

    pub fn refresh_caches(&mut self) {
        self.playlists_cache = Arc::new(self.lib.list_playlists());
        self.queue_cache_ids.clear();
        self.refresh_page_data();
    }

    pub fn refresh_page_data(&mut self) {
        self.cache_gen = self.cache_gen.wrapping_add(1);
        match &self.page {
            Page::Home => {
                self.home_total_tracks = self.lib.stats().total_tracks;
                self.home_recent_tracks = self.lib.smart_tracks("recent_played");
                let mut cards: Vec<HomeStarterCard> = Vec::new();
                for (pl, sample_tid) in self.lib.list_recent_playlists(8) {
                    cards.push(HomeStarterCard {
                        title: pl.name,
                        subtitle: format!("Playlist · {} track{}", pl.count, if pl.count == 1 { "" } else { "s" }),
                        sample_track_id: sample_tid,
                        target: Page::Playlist(pl.id),
                    });
                }
                for (title, key) in [
                    ("Recently Played", "recent_played"),
                    ("Favorites", "favorites"),
                    ("Most Played", "most_played"),
                    ("Discovery Mix", "discovery"),
                    ("Lossless", "lossless"),
                    ("Recently Added", "recent_added"),
                ] {
                    if cards.len() >= 10 {
                        break;
                    }
                    let list = if key == "recent_played" {
                        self.home_recent_tracks.clone()
                    } else {
                        self.lib.smart_tracks(key)
                    };
                    if let Some(first) = list.first() {
                        let sub = if !first.artist.is_empty() {
                            format!("{} · {} tracks", first.artist, list.len())
                        } else {
                            format!("{} tracks", list.len())
                        };
                        cards.push(HomeStarterCard {
                            title: title.into(),
                            subtitle: sub,
                            sample_track_id: Some(first.id),
                            target: Page::Smart(key.into()),
                        });
                    }
                }
                let ids: Vec<i64> = cards.iter().filter_map(|c| c.sample_track_id).collect();
                self.sample_tracks = self
                    .lib
                    .get_tracks_by_ids(&ids)
                    .into_iter()
                    .map(|t| (t.id, t))
                    .collect();
                self.home_starter_cards = cards;
            }
            Page::Stream { .. } | Page::Settings(SettingsTab::Streaming) => {
                self.cached_ytdlp = ytdlp_path();
                self.cached_ffmpeg = ffmpeg_path();
                self.cached_js_runtime = js_runtime_path();
            }
            Page::Songs => self.track_cache = self.lib.all_tracks(&self.sort_order),
            Page::Albums => {
                self.albums_cache = self.lib.list_albums();
                let ids: Vec<i64> = self.albums_cache.iter().map(|a| a.sample_track_id).collect();
                self.sample_tracks = self
                    .lib
                    .get_tracks_by_ids(&ids)
                    .into_iter()
                    .map(|t| (t.id, t))
                    .collect();
            }
            Page::AlbumDetail { album, album_artist } => {
                self.track_cache = self.lib.album_tracks(album, album_artist);
            }
            Page::Artists => {
                self.artists_cache = self.lib.list_artists();
                let ids: Vec<i64> = self.artists_cache.iter().map(|a| a.sample_track_id).collect();
                self.sample_tracks = self
                    .lib
                    .get_tracks_by_ids(&ids)
                    .into_iter()
                    .map(|t| (t.id, t))
                    .collect();
            }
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
            if self.lyrics_track_id.is_some() {
                self.shaped_text.clear();
            }
            self.lyrics_track_id = None;
            self.lyrics_network_failed = false;
            self.lyrics_retry_after = None;
            self.current_lyrics = Lyrics::default();
            return;
        };
        let retry_ready = self.lyrics_network_failed
            && !self.lyrics_loading
            && (self.player.engine.state == PlaybackState::Playing || self.page == Page::NowPlaying)
            && self
                .lyrics_retry_after
                .map_or(true, |until| Instant::now() >= until);
        if self.lyrics_track_id == Some(cur.id) && !retry_ready {
            return;
        }
        if self.lyrics_track_id != Some(cur.id) {
            self.shaped_text.clear();
        }
        self.lyrics_track_id = Some(cur.id);
        self.lyrics_loading = true;
        self.lyrics_network_failed = false;
        self.current_lyrics = Lyrics::default();
        let track = cur.clone();
        let allow_online = self.settings.online_lyrics;
        let tx = self.bg_tx.clone();
        thread::spawn(move || {
            let (lyr, net_failed) = load_lyrics_with_status(&track, allow_online);
            let _ = tx.send(BgResult::LyricsLoaded(track.id, lyr, net_failed));
        });
    }

    fn poll_background(&mut self, ctx: &Context) {
        for msg in self.player.tick(&self.settings) {
            self.toast(msg);
        }
        self.ensure_lyrics_loaded();
        self.art.poll(ctx);

        let suppress_fs = self.downloader.active_count() > 0
            || self
                .suppress_fs_scan_until
                .map(|until| Instant::now() < until)
                .unwrap_or(false);
        if suppress_fs {
            let _ = self.scanner.take_fs_dirty();
        } else if self.scanner.take_fs_dirty() && self.last_fs_scan.elapsed() > Duration::from_secs(3) {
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

        for ev in self.downloader.poll() {
            match ev {
                DownloadEvent::Started(title) => {
                    self.active_download_title = Some(title);
                }
                DownloadEvent::Completed {
                    title,
                    stream_path,
                    local_path,
                    tags_incomplete,
                    no_cover_art,
                    ..
                } => {
                    self.settings.downloaded.insert(stream_path, local_path);
                    self.settings.save();
                    self.refresh_caches();
                    self.suppress_fs_scan_until = Some(Instant::now() + Duration::from_secs(6));
                    let _ = self.scanner.take_fs_dirty();
                    if self.downloader.active_count() == 0 {
                        self.active_download_title = None;
                    }
                    if tags_incomplete {
                        self.toast(format!("Downloaded (tags incomplete) · {title}"));
                    } else if no_cover_art {
                        self.toast(format!("Downloaded (no cover art) · {title}"));
                    } else {
                        self.toast(format!("Downloaded · {title}"));
                    }
                }
                DownloadEvent::Updated(_, DownloadStatus::Failed(err)) => {
                    if self.downloader.active_count() == 0 {
                        self.active_download_title = None;
                    }
                    self.toast(format!("Download failed · {err}"));
                }
                _ => {}
            }
        }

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

        while let Ok(res) = self.bg_rx.try_recv() {
            match res {
                BgResult::LyricsLoaded(tid, lyr, net_failed) => {
                    if self.lyrics_track_id == Some(tid) {
                        self.current_lyrics = lyr;
                        self.lyrics_loading = false;
                        self.lyrics_network_failed = net_failed;
                        self.lyrics_retry_after = if net_failed {
                            Some(Instant::now() + Duration::from_secs(20))
                        } else {
                            None
                        };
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
                BgResult::YtDlpInstall(r) => {
                    self.ytdlp_downloading = false;
                    self.cached_ytdlp = ytdlp_path();
                    match r {
                        Ok(path) => self.toast(format!("Installed yt-dlp at {path}")),
                        Err(e) => self.toast(format!("yt-dlp download failed: {e}")),
                    }
                }
                BgResult::FfmpegInstall(r) => {
                    self.ffmpeg_downloading = false;
                    self.cached_ffmpeg = ffmpeg_path();
                    match r {
                        Ok(path) => self.toast(format!("Installed FFmpeg at {path}")),
                        Err(e) => self.toast(format!("FFmpeg download failed: {e}")),
                    }
                }
                BgResult::DenoInstall(r) => {
                    self.deno_downloading = false;
                    self.cached_js_runtime = js_runtime_path();
                    match r {
                        Ok(path) => self.toast(format!("Installed Deno JS runtime at {path}")),
                        Err(e) => self.toast(format!("Deno download failed: {e}")),
                    }
                }
            }
        }

        for pev in self.platform.poll() {
            match pev {
                PlatformEvent::PlayPause => self.player.toggle(&self.settings),
                PlatformEvent::Play => {
                    if self.player.engine.state != PlaybackState::Playing {
                        self.player.toggle(&self.settings);
                    }
                }
                PlatformEvent::Pause => {
                    if self.player.engine.state == PlaybackState::Playing {
                        self.player.engine.pause();
                    }
                }
                PlatformEvent::Next => self.player.next(&self.settings),
                PlatformEvent::Prev => self.player.prev(&self.settings),
                PlatformEvent::Stop => self.player.engine.stop(),
                PlatformEvent::SeekTo(secs) => {
                    if secs.is_finite() {
                        let dur = self
                            .player
                            .current
                            .as_ref()
                            .map(|t| if t.duration > 0.1 { t.duration } else { self.player.engine.format.duration })
                            .unwrap_or(self.player.engine.format.duration);
                        let target = if dur.is_finite() && dur > 0.1 { secs.clamp(0.0, dur) } else { secs.max(0.0) };
                        self.player.engine.seek(target);
                    }
                }
                PlatformEvent::SeekBy(delta) => {
                    if delta.is_finite() {
                        let dur = self
                            .player
                            .current
                            .as_ref()
                            .map(|t| if t.duration > 0.1 { t.duration } else { self.player.engine.format.duration })
                            .unwrap_or(self.player.engine.format.duration);
                        let cur = self.player.engine.position();
                        let next = (cur + delta).max(0.0);
                        let target = if dur.is_finite() && dur > 0.1 { next.clamp(0.0, dur) } else { next };
                        self.player.engine.seek(target);
                    }
                }
                PlatformEvent::SetVolume(vol) => {
                    if !vol.is_finite() {
                        continue;
                    }
                    self.settings.volume = vol.clamp(0.0, 1.0);
                    if self.settings.volume > 0.0 && self.settings.muted {
                        self.settings.muted = false;
                    }
                    self.player.engine.set_muted(self.settings.muted);
                    self.player.set_user_volume(self.settings.volume);
                }
                PlatformEvent::ShowWindow => {
                    restore_and_focus_window();
                    ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(ViewportCommand::Focus);
                }
                PlatformEvent::Quit => {
                    self.player.save_session(&mut self.settings);
                    self.player.engine.shutdown();
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                    std::process::exit(0);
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
        let modal_open = self.tag_editor.open || self.lyrics_search.open;
        let typing = ctx.wants_keyboard_input();
        let mut actions = Vec::new();
        ctx.input(|i| {
            if i.key_pressed(Key::Escape) { actions.push("esc"); }
            if modal_open {
                return;
            }
            let ctrl = i.modifiers.ctrl;
            let shift = i.modifiers.shift;
            if ctrl && i.key_pressed(Key::K) { actions.push("search"); }
            if ctrl && i.key_pressed(Key::Q) { actions.push("queue"); }
            if ctrl && i.key_pressed(Key::L) { actions.push("lyrics"); }
            if ctrl && i.key_pressed(Key::Comma) { actions.push("settings"); }
            if ctrl && i.key_pressed(Key::D) { actions.push("fav"); }
            if ctrl && i.key_pressed(Key::E) { actions.push("tags"); }
            if ctrl && i.key_pressed(Key::S) { actions.push("shuffle"); }
            if ctrl && i.key_pressed(Key::R) { actions.push("repeat"); }
            if i.key_pressed(Key::F11) { actions.push("f11"); }
            if ctrl && i.key_pressed(Key::ArrowRight) { actions.push("next"); }
            if ctrl && i.key_pressed(Key::ArrowLeft) { actions.push("prev"); }
            if ctrl && i.key_pressed(Key::ArrowUp) { actions.push("vol_up"); }
            if ctrl && i.key_pressed(Key::ArrowDown) { actions.push("vol_down"); }
            if !typing && !ctrl {
                if i.key_pressed(Key::Space) { actions.push("toggle"); }
                if i.key_pressed(Key::M) { actions.push("mute"); }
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
                    if self.settings.muted && self.settings.volume > 0.0 {
                        self.settings.muted = false;
                        self.player.engine.set_muted(false);
                    }
                    self.player.set_user_volume(self.settings.volume);
                    self.settings.save();
                }
                "vol_down" => {
                    self.settings.volume = (self.settings.volume - 0.05).max(0.0);
                    self.player.set_user_volume(self.settings.volume);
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
                    if let Some(tid) = self.selected_track {
                        if let Some(tr) = self.track_cache.iter().find(|t| t.id == tid).cloned() {
                            self.open_tag_editor(vec![tr], ctx);
                        } else if let Some(cur) = self.player.current.clone() {
                            self.open_tag_editor(vec![cur], ctx);
                        }
                    } else if let Some(cur) = self.player.current.clone() {
                        self.open_tag_editor(vec![cur], ctx);
                    }
                }
                "f11" => {
                    let t = !self.fullscreen_np;
                    self.request_fullscreen(ctx, t, t);
                }
                "esc" => {
                    if self.tag_editor.open {
                        self.tag_editor.request_close();
                    } else if self.lyrics_search.open {
                        self.lyrics_search.open = false;
                        self.shaped_text.clear();
                    } else if self.queue_drag_from.is_some() {
                        self.queue_drag_from = None;
                        self.queue_drag_origin = None;
                        self.queue_drag_active = false;
                    } else if self.window_fullscreen || self.fullscreen_np {
                        self.request_fullscreen(ctx, false, false);
                    } else if self.selected_track.is_some() {
                        self.selected_track = None;
                    }
                }
                _ => {}
            }
        }
    }

    fn show_titlebar(&mut self, ctx: &Context) {
        egui::TopBottomPanel::top("beats_titlebar")
            .exact_height(52.0)
            .show_separator_line(false)
            .frame(egui::Frame::none().fill(BG_BLACK).inner_margin(egui::Margin::ZERO))
            .show(ctx, |ui| {
                let full_rect = ui.max_rect();
                let caption_w = 112.0_f32; // 3 x 28 px custom rounded controls + 6 px gaps + 8 px right margin
                let right_rect = Rect::from_min_max(
                    pos2((full_rect.right() - caption_w).max(full_rect.left()), full_rect.top() + 6.0),
                    pos2(full_rect.right() - 8.0, full_rect.bottom() - 4.0),
                );
                let drag_rect = Rect::from_min_max(
                    full_rect.min,
                    pos2(right_rect.left(), full_rect.bottom()),
                );
                // Register window drag area FIRST (excluding Win11 caption controls) so all
                // buttons & pill search box win hit-testing cleanly.
                let bg_drag = ui.interact(
                    drag_rect,
                    ui.id().with("tb_drag"),
                    Sense::click_and_drag(),
                );
                if bg_drag.double_clicked() {
                    if self.window_fullscreen {
                        self.request_fullscreen(ctx, false, false);
                    } else {
                        toggle_maximize_window();
                    }
                } else if !self.window_fullscreen && bg_drag.dragged_by(egui::PointerButton::Primary) {
                    // Require >= 5 px pointer travel before starting OS window drag so slight
                    // mouse jitter during a double-click never collides with toggle_maximize_window.
                    let moved_enough = ctx.input(|i| {
                        match (i.pointer.press_origin(), i.pointer.interact_pos()) {
                            (Some(origin), Some(pos)) => origin.distance(pos) >= 5.0,
                            _ => false,
                        }
                    });
                    if moved_enough {
                        ctx.send_viewport_cmd(ViewportCommand::StartDrag);
                    }
                }

                // Mathematically non-overlapping responsive titlebar zones across every window width
                let content_top = full_rect.top() + 6.0;
                let content_bot = full_rect.bottom() - 4.0;
                let total_w = full_rect.width();
                let left_min_w = if total_w >= 840.0 { 138.0 } else { 76.0 };
                let left_edge = full_rect.left() + 8.0;
                let right_edge = right_rect.left() - 8.0;
                let max_center_w = (right_edge - (left_edge + left_min_w + 8.0)).max(150.0);
                let center_w = (total_w * 0.44).clamp(150.0, 500.0).min(max_center_w);
                let ideal_left = full_rect.center().x - center_w * 0.5;
                let center_left = ideal_left
                    .max(left_edge + left_min_w + 8.0)
                    .min((right_edge - center_w).max(left_edge + left_min_w));
                let center_right = (center_left + center_w).min(right_edge);

                let left_rect = Rect::from_min_max(
                    pos2(left_edge, content_top),
                    pos2((center_left - 8.0).max(left_edge + 64.0), content_bot),
                );
                let center_rect = Rect::from_min_max(
                    pos2(center_left, content_top),
                    pos2(center_right, content_bot),
                );

                // Left: Back (<) & Forward (>) tab navigation buttons flush to top-left corner
                ui.allocate_new_ui(egui::UiBuilder::new().max_rect(left_rect), |ui| {
                    ui.set_clip_rect(ui.clip_rect().intersect(left_rect));
                    ui.horizontal_centered(|ui| {
                        let can_back = !self.nav_back.is_empty();
                        if nav_arrow_button(ui, false, can_back)
                            .on_hover_text("Go back")
                            .clicked()
                            && can_back
                        {
                            self.navigate_back();
                        }
                        ui.add_space(2.0);
                        let can_fwd = !self.nav_forward.is_empty();
                        if nav_arrow_button(ui, true, can_fwd)
                            .on_hover_text("Go forward")
                            .clicked()
                            && can_fwd
                        {
                            self.navigate_forward();
                        }
                        if let Some(ref status) = self.scan_status {
                            ui.add_space(10.0);
                            ui.label(RichText::new(status).small().color(TEXT_MUTED));
                        }
                        let dl_cnt = self.downloader.active_count();
                        if dl_cnt > 0 {
                            ui.add_space(10.0);
                            paint_download_indicator(ui, 20.0, ACCENT_GREEN);
                            ui.label(
                                RichText::new(format!("{dl_cnt}"))
                                    .size(13.0)
                                    .strong()
                                    .color(ACCENT_GREEN),
                            )
                            .on_hover_text(format!("{dl_cnt} active download(s)"));
                        }
                    });
                });

                // Upper-middle: Circular Home button + Spotify-style borderless pill Search Box
                ui.allocate_new_ui(egui::UiBuilder::new().max_rect(center_rect), |ui| {
                    ui.set_clip_rect(ui.clip_rect().intersect(center_rect));
                    ui.horizontal_centered(|ui| {
                        let home_icon = self.sidebar_icons_tex.as_ref().map(|t| (t, SidebarIcon::Home));
                        if home_circle_button(ui, self.page == Page::Home, home_icon)
                            .on_hover_text("Home")
                            .clicked()
                        {
                            self.navigate(Page::Home);
                        }
                        ui.add_space(6.0);

                        let pill_w = ui.available_width().max(116.0);
                        let search_id = ui.id().with("global_pill_search");
                        let is_focused = ctx.memory(|m| m.has_focus(search_id));
                        let pill_fill = if is_focused {
                            SURFACE_HOVER
                        } else {
                            Color32::from_rgb(31, 31, 31)
                        };
                        let pill_stroke = if is_focused {
                            Stroke::new(1.5_f32, ACCENT_WHITE)
                        } else {
                            Stroke::NONE
                        };
                        egui::Frame::none()
                            .fill(pill_fill)
                            .stroke(pill_stroke)
                            .rounding(Rounding::same(999.0))
                            .inner_margin(egui::Margin::symmetric(14.0, 6.0))
                            .show(ui, |ui| {
                                ui.set_width((pill_w - 28.0).max(76.0));
                                ui.set_height(26.0);
                                ui.horizontal_centered(|ui| {
                                    let (ic_rect, ic_resp) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::click());
                                    let ic_resp = ic_resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Search");
                                    paint_search_icon(
                                        ui.painter(),
                                        ic_rect.center(),
                                        5.5,
                                        if is_focused || ic_resp.hovered() { ACCENT_WHITE } else { TEXT_SECONDARY },
                                    );
                                    ui.add_space(4.0);
                                    let has_text = !self.global_search.is_empty();
                                    let clear_reserve = if has_text { 26.0 } else { 0.0 };
                                    let edit_w = (ui.available_width() - clear_reserve).max(40.0);
                                    let search_resp = ui.add_sized(
                                        vec2(edit_w, 22.0),
                                        egui::TextEdit::singleline(&mut self.global_search)
                                            .id(search_id)
                                            .frame(false)
                                            .hint_text(
                                                RichText::new("What do you want to play?")
                                                    .color(TEXT_SECONDARY),
                                            ),
                                    );
                                    if has_text {
                                        let (clr_rect, clr_resp) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::click());
                                        let clr_resp = clr_resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Clear search");
                                        let c = clr_rect.center();
                                        let d = 4.0;
                                        let col = if clr_resp.hovered() { ACCENT_WHITE } else { TEXT_SECONDARY };
                                        ui.painter().line_segment([pos2(c.x - d, c.y - d), pos2(c.x + d, c.y + d)], Stroke::new(1.5_f32, col));
                                        ui.painter().line_segment([pos2(c.x + d, c.y - d), pos2(c.x - d, c.y + d)], Stroke::new(1.5_f32, col));
                                        if clr_resp.clicked() {
                                            self.global_search.clear();
                                            search_resp.surrender_focus();
                                            if self.page == Page::Search {
                                                let mut target = Page::Home;
                                                while let Some(prev) = self.nav_back.pop() {
                                                    if prev != Page::Search {
                                                        target = prev;
                                                        break;
                                                    }
                                                }
                                                self.page = target;
                                                self.track_filter.clear();
                                            }
                                            self.refresh_page_data();
                                        }
                                    }
                                    if self.focus_search {
                                        search_resp.request_focus();
                                        self.focus_search = false;
                                    }
                                    let trigger_search = search_resp.changed()
                                        || (ic_resp.clicked() && !self.global_search.trim().is_empty())
                                        || (search_resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && !self.global_search.trim().is_empty());
                                    if ic_resp.clicked() && self.global_search.trim().is_empty() {
                                        search_resp.request_focus();
                                    }
                                    if trigger_search {
                                        if self.page != Page::Search {
                                            self.navigate(Page::Search);
                                        } else {
                                            self.refresh_page_data();
                                        }
                                    }
                                });
                            });
                    });
                });

                // Right: Custom Beats rounded 28x28 window controls with native Windows 11 behavior
                // (async WM_SYSCOMMAND + HTMAXBUTTON Snap Layouts 6-grid flyout on Maximize/Restore).
                ui.allocate_new_ui(egui::UiBuilder::new().max_rect(right_rect), |ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 0.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if close_button(ui, 28.0)
                            .on_hover_text("Close")
                            .clicked()
                        {
                            self.player.save_session(&mut self.settings);
                            ctx.send_viewport_cmd(ViewportCommand::Close);
                        }
                        let is_max = self.window_fullscreen || is_window_maximized();
                        let (nc_hover, nc_press) = if self.window_fullscreen {
                            (false, false)
                        } else {
                            max_button_visual_state()
                        };
                        let max_resp = window_ctrl_button(
                            ui,
                            WindowCtrlKind::Maximize,
                            is_max,
                            nc_hover,
                            nc_press,
                        );
                        if self.window_fullscreen || self.tag_editor.open || self.lyrics_search.open {
                            set_max_button_rect(0, 0, 0, 0);
                        } else {
                            let ppp = ctx.pixels_per_point();
                            let r = max_resp.rect;
                            set_max_button_rect(
                                (r.left() * ppp).round() as i32,
                                (r.top() * ppp).round() as i32,
                                (r.right() * ppp).round() as i32,
                                (r.bottom() * ppp).round() as i32,
                            );
                        }
                        if max_resp
                            .on_hover_text(if is_max { "Restore Down" } else { "Maximize" })
                            .clicked()
                        {
                            if self.window_fullscreen {
                                self.request_fullscreen(ctx, false, false);
                            } else {
                                toggle_maximize_window();
                            }
                        }
                        if window_ctrl_button(ui, WindowCtrlKind::Minimize, false, false, false)
                            .on_hover_text("Minimize")
                            .clicked()
                        {
                            minimize_window();
                        }
                    });
                });
            });
    }

    fn show_sidebar(&mut self, ctx: &Context) {
        // Automatically collapse to the 66 px icon rail on narrow/snapped windows without
        // mutating the user's saved sidebar preference.
        let win_w = ctx.screen_rect().width();
        let auto_compact = win_w < 960.0;
        let compact = self.settings.sidebar_compact || auto_compact;
        let panel_w = if compact { 66.0 } else { 222.0 };
        egui::SidePanel::left("beats_sidebar")
            .exact_width(panel_w)
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::none().fill(BG_BLACK).inner_margin(egui::Margin {
                left: 8.0,
                right: 4.0,
                top: 4.0,
                bottom: 8.0,
            }))
            .show(ctx, |ui| {
                panel_frame(if compact { 6.0 } else { 10.0 }, 10.0).show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    // Top collapse / expand toggle row
                    if compact {
                        ui.vertical_centered(|ui| {
                            let tip = if auto_compact && !self.settings.sidebar_compact {
                                "Widen window to expand sidebar"
                            } else {
                                "Expand sidebar"
                            };
                            if sidebar_collapse_button(ui, true)
                                .on_hover_text(tip)
                                .clicked()
                                && !auto_compact
                            {
                                self.settings.sidebar_compact = false;
                                self.settings.save();
                            }
                        });
                    } else {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("LIBRARY").monospace().small().color(TEXT_MUTED));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if sidebar_collapse_button(ui, false)
                                    .on_hover_text("Collapse sidebar")
                                    .clicked()
                                {
                                    self.settings.sidebar_compact = true;
                                    self.settings.save();
                                }
                            });
                        });
                    }
                    ui.add_space(4.0);

                    ScrollArea::vertical().id_salt("sidebar_scroll").auto_shrink([false, false]).show(ui, |ui| {
                        let current_page = self.page.clone();
                        let icons_tex = self.sidebar_icons_tex.clone();
                        let nav_item = |ui: &mut Ui, label: &str, target: Page, icon: Option<SidebarIcon>| {
                            let active = current_page == target;
                            let ic = icons_tex.as_ref().zip(icon);
                            if nothing_nav_button(ui, label, active, compact, ic).clicked() {
                                return Some(target);
                            }
                            None
                        };

                        let mut next_page = None;
                        for (lbl, pg, ic) in [
                            ("Songs", Page::Songs, SidebarIcon::Songs),
                            ("Albums", Page::Albums, SidebarIcon::Albums),
                            ("Artists", Page::Artists, SidebarIcon::Artists),
                            ("Genres", Page::Genres, SidebarIcon::Genres),
                            ("Folders", Page::Folders, SidebarIcon::Folders),
                        ] {
                            if let Some(p) = nav_item(ui, lbl, pg, Some(ic)) {
                                next_page = Some(p);
                            }
                        }

                        ui.add_space(if compact { 8.0 } else { 12.0 });
                        if !compact {
                            ui.label(RichText::new("SMART LISTS").monospace().small().color(TEXT_MUTED));
                            ui.add_space(4.0);
                        }
                        for (lbl, key, ic) in [
                            ("Recently Played", "recent_played", SidebarIcon::RecentlyPlayed),
                            ("Most Played", "most_played", SidebarIcon::MostPlayed),
                            ("Recently Added", "recent_added", SidebarIcon::RecentlyAdded),
                            ("Favorites", "favorites", SidebarIcon::Favorites),
                            ("Never Played", "never_played", SidebarIcon::NeverPlayed),
                            ("Discovery", "discovery", SidebarIcon::Discovery),
                            ("Lossless", "lossless", SidebarIcon::Lossless),
                            ("Hi-Res", "hires", SidebarIcon::HiRes),
                        ] {
                            if let Some(p) = nav_item(ui, lbl, Page::Smart(key.into()), Some(ic)) {
                                next_page = Some(p);
                            }
                        }

                        ui.add_space(if compact { 8.0 } else { 12.0 });
                        if !compact {
                            ui.label(RichText::new("STREAM").monospace().small().color(TEXT_MUTED));
                            ui.add_space(4.0);
                        }
                        if let Some(p) = nav_item(ui, "YouTube Music", Page::Stream { service: "ytmusic".into() }, Some(SidebarIcon::YouTubeMusic)) {
                            next_page = Some(p);
                        }
                        if let Some(p) = nav_item(ui, "Spotify Import", Page::Stream { service: "spotify".into() }, Some(SidebarIcon::SpotifyImport)) {
                            next_page = Some(p);
                        }

                        if !compact {
                            ui.add_space(12.0);
                            ui.label(RichText::new("PLAYLISTS").monospace().small().color(TEXT_MUTED));
                            ui.add_space(4.0);
                            if new_playlist_plus_button(ui, self.new_playlist_open)
                                .on_hover_text("New playlist")
                                .clicked()
                            {
                                self.new_playlist_open = !self.new_playlist_open;
                                if !self.new_playlist_open {
                                    self.new_playlist_name.clear();
                                }
                            }
                            if self.new_playlist_open {
                                ui.add_space(6.0);
                                let row_h = 28.0_f32;
                                let add_w = 46.0_f32;
                                let gap = 8.0_f32;
                                let total_w = ui.available_width().max(130.0);
                                let (row_rect, _) = ui.allocate_exact_size(vec2(total_w, row_h), Sense::hover());
                                let in_right = (row_rect.right() - add_w - gap).max(row_rect.left() + 64.0);
                                let in_rect = Rect::from_min_max(row_rect.min, pos2(in_right, row_rect.bottom()));
                                let add_rect = Rect::from_min_max(pos2(row_rect.right() - add_w, row_rect.top()), row_rect.max);

                                ui.painter().rect(
                                    in_rect,
                                    Rounding::same(8.0),
                                    SURFACE_CARD,
                                    Stroke::new(1.0_f32, BORDER_HAIRLINE),
                                );
                                let inner_in = in_rect.shrink2(vec2(8.0, 2.0));
                                let r = ui
                                    .allocate_new_ui(
                                        egui::UiBuilder::new()
                                            .max_rect(inner_in)
                                            .layout(Layout::left_to_right(Align::Center)),
                                        |ui| {
                                            ui.set_clip_rect(ui.clip_rect().intersect(inner_in));
                                            ui.add_sized(
                                                vec2(inner_in.width(), 18.0),
                                                egui::TextEdit::singleline(&mut self.new_playlist_name)
                                                    .frame(false)
                                                    .clip_text(true)
                                                    .hint_text(RichText::new("Name…").color(TEXT_SECONDARY)),
                                            )
                                        },
                                    )
                                    .inner;
                                if r.has_focus() {
                                    ui.painter().rect_stroke(
                                        in_rect,
                                        Rounding::same(8.0),
                                        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(30, 215, 96, 160)),
                                    );
                                }
                                let mut submit = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                                if r.has_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
                                    self.new_playlist_open = false;
                                    self.new_playlist_name.clear();
                                }

                                let has_name = !self.new_playlist_name.trim().is_empty();
                                let add_resp = ui
                                    .interact(add_rect, ui.id().with("sidebar_add_pl_btn"), Sense::click())
                                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                                let (add_fill, add_fg) = if has_name {
                                    if add_resp.hovered() {
                                        (Color32::from_rgb(235, 235, 235), BG_BLACK)
                                    } else {
                                        (ACCENT_WHITE, BG_BLACK)
                                    }
                                } else if add_resp.hovered() {
                                    (SURFACE_HOVER, ACCENT_WHITE)
                                } else {
                                    (SURFACE_PILL, TEXT_SECONDARY)
                                };
                                ui.painter().rect_filled(add_rect, Rounding::same(8.0), add_fill);
                                ui.painter().text(
                                    add_rect.center(),
                                    egui::Align2::CENTER_CENTER,
                                    "Add",
                                    egui::FontId::proportional(12.0),
                                    add_fg,
                                );
                                if add_resp.clicked() {
                                    submit = true;
                                }
                                if submit {
                                    let n = self.new_playlist_name.trim().to_string();
                                    if !n.is_empty() {
                                        if let Ok(pid) = self.lib.create_playlist(&n, None, None, None) {
                                            self.new_playlist_name.clear();
                                            self.new_playlist_open = false;
                                            self.playlists_cache = Arc::new(self.lib.list_playlists());
                                            next_page = Some(Page::Playlist(pid));
                                        }
                                    }
                                }
                            }
                            ui.add_space(4.0);
                        } else if !self.playlists_cache.is_empty() {
                            ui.add_space(8.0);
                        }

                        let pls = Arc::clone(&self.playlists_cache);
                        let mut del_pl_id: Option<i64> = None;
                        for pl in pls.iter() {
                            let lbl = format!("{} ({})", pl.name, pl.count);
                            if compact {
                                if let Some(p) = nav_item(ui, &lbl, Page::Playlist(pl.id), None) {
                                    next_page = Some(p);
                                }
                            } else {
                                let pl_row_rect = ui.available_rect_before_wrap();
                                let pl_row_rect = Rect::from_min_size(
                                    pl_row_rect.min,
                                    vec2(pl_row_rect.width(), 34.0),
                                );
                                let row_hovered = ui.rect_contains_pointer(pl_row_rect.intersect(ui.clip_rect()));
                                ui.horizontal(|ui| {
                                    let row_w = (ui.available_width() - 24.0).max(80.0);
                                    ui.allocate_ui(vec2(row_w, 34.0), |ui| {
                                        if let Some(p) = nav_item(ui, &lbl, Page::Playlist(pl.id), None) {
                                            next_page = Some(p);
                                        }
                                    });
                                    if row_hovered {
                                        let (x_rect, x_resp) = ui.allocate_exact_size(vec2(20.0, 34.0), Sense::click());
                                        let x_resp = x_resp
                                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                                            .on_hover_text("Remove playlist");
                                        let c = x_rect.center();
                                        let d = 3.8;
                                        let col = if x_resp.hovered() { ACCENT_RED } else { TEXT_MUTED };
                                        ui.painter().line_segment([pos2(c.x - d, c.y - d), pos2(c.x + d, c.y + d)], Stroke::new(1.4_f32, col));
                                        ui.painter().line_segment([pos2(c.x + d, c.y - d), pos2(c.x - d, c.y + d)], Stroke::new(1.4_f32, col));
                                        if x_resp.clicked() {
                                            del_pl_id = Some(pl.id);
                                        }
                                    } else {
                                        ui.allocate_space(vec2(20.0, 34.0));
                                    }
                                });
                            }
                        }
                        if let Some(pid) = del_pl_id {
                            self.lib.delete_playlist(pid);
                            self.refresh_caches();
                            if self.page == Page::Playlist(pid) {
                                next_page = Some(Page::Home);
                            }
                            self.toast("Playlist removed");
                        }

                        ui.add_space(if compact { 10.0 } else { 14.0 });
                        if let Some(p) = nav_item(ui, "Settings", Page::Settings(SettingsTab::Audio), Some(SidebarIcon::Settings)) {
                            next_page = Some(p);
                        }
                        if let Some(p) = nav_item(ui, "About Beats", Page::About, Some(SidebarIcon::About)) {
                            next_page = Some(p);
                        }

                        if let Some(p) = next_page {
                            self.navigate(p);
                        }
                    });
                });
            });
    }

    fn show_player_bar(&mut self, ctx: &Context) {
        egui::TopBottomPanel::bottom("beats_player_bar")
            .exact_height(84.0)
            .show_separator_line(false)
            .frame(egui::Frame::none().fill(BG_BLACK).inner_margin(egui::Margin::symmetric(16.0, 8.0)))
            .show(ctx, |ui| {
                    let cur = self.player.current.clone();
                    let is_stream_cur = cur.as_ref().is_some_and(|t| t.source != "local");
                    let raw_buffering = self.player.engine.state == PlaybackState::Buffering;
                    let buffering = raw_buffering && is_stream_cur;
                    let playing = self.player.engine.state == PlaybackState::Playing
                        || (raw_buffering && !is_stream_cur);
                    let pos = self.player.engine.position();
                    let dur = cur
                        .as_ref()
                        .map(|t| if t.duration > 0.1 { t.duration } else { self.player.engine.format.duration })
                        .unwrap_or(0.0);

                    // Mathematically non-overlapping 3-zone responsive player strip (zero collision down to 620 px)
                    let strip_rect = ui.max_rect();
                    let total_w = strip_rect.width();
                    let compact_bar = total_w < 860.0;
                    let show_vol_slider = total_w >= 700.0;
                    let vol_slider_w = if show_vol_slider {
                        (total_w - 640.0).clamp(56.0, 108.0)
                    } else {
                        0.0
                    };
                    let right_gap = if compact_bar { 4.0 } else { 8.0 };
                    // Exact width needed for Fullscreen + [VolSlider] + VolIcon + Sleep + Queue + Heart
                    let right_w = (28.0 + 30.0 + 30.0 + 30.0 + 34.0 + right_gap * 5.0
                        + if show_vol_slider { vol_slider_w + right_gap } else { 0.0 })
                        .min(total_w * 0.44);
                    let center_w = (total_w * 0.36).clamp(216.0, 460.0);
                    let ideal_center_left = strip_rect.center().x - center_w * 0.5;
                    let max_center_left = (strip_rect.right() - right_w - 10.0 - center_w).max(strip_rect.left() + 110.0);
                    let center_left = ideal_center_left.clamp(strip_rect.left() + 110.0, max_center_left);
                    let center_right = (center_left + center_w).min(strip_rect.right() - right_w - 8.0);

                    let left_rect = Rect::from_min_max(
                        strip_rect.min,
                        pos2((center_left - 10.0).max(strip_rect.left() + 96.0), strip_rect.max.y),
                    );
                    let center_rect = Rect::from_min_max(
                        pos2(center_left, strip_rect.min.y),
                        pos2(center_right, strip_rect.max.y),
                    );
                    let right_rect = Rect::from_min_max(
                        pos2((strip_rect.right() - right_w).max(center_right + 6.0), strip_rect.min.y),
                        strip_rect.max,
                    );

                    // Left: Artwork + Title/Artist
                    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(left_rect), |ui| {
                        ui.set_clip_rect(ui.clip_rect().intersect(left_rect));
                        let thumb_sz = if left_rect.width() < 200.0 { 44.0 } else { 54.0 };
                        ui.horizontal_centered(|ui| {
                            let tex = cur
                                .as_ref()
                                .and_then(|t| self.art.get(t, &self.settings.folder_art_names));
                            if paint_cover_thumb(ui, thumb_sz, tex, 6.0).clicked() {
                                if self.page == Page::NowPlaying {
                                    let prev = self.prev_page.clone();
                                    self.navigate(prev);
                                } else {
                                    self.navigate(Page::NowPlaying);
                                }
                            }
                            ui.add_space(if compact_bar { 6.0 } else { 10.0 });
                            ui.vertical(|ui| {
                                let title = cur.as_ref().map(|t| t.title.as_str()).unwrap_or("No track loaded");
                                let artist = cur.as_ref().map(|t| t.artist.as_str()).unwrap_or("Add music folders to begin");
                                ui.add(egui::Label::new(RichText::new(title).strong().color(TEXT_PRIMARY)).truncate());
                                if ui
                                    .add(egui::Label::new(RichText::new(artist).small().color(TEXT_SECONDARY)).sense(Sense::click()).truncate())
                                    .clicked()
                                {
                                    if let Some(ref c) = cur {
                                        if !c.artist.is_empty() {
                                            self.navigate(Page::ArtistDetail { name: c.artist.clone() });
                                        }
                                    }
                                }
                                if left_rect.width() >= 200.0 {
                                    if let Some(ref c) = cur {
                                        let fmt = &self.player.engine.format;
                                        let codec = if !fmt.codec.is_empty() {
                                            fmt.codec.as_str()
                                        } else if !c.codec.is_empty() {
                                            c.codec.as_str()
                                        } else {
                                            "AUDIO"
                                        };
                                        let sr = if fmt.sample_rate > 0 { fmt.sample_rate } else { c.samplerate.max(44100) as u32 };
                                        let bits = if fmt.bit_depth > 0 { fmt.bit_depth } else { c.bitdepth.max(16) as u32 };
                                        let ch = if fmt.channels > 0 { fmt.channels } else { c.channels.max(2) as u16 };
                                        let spec = format!("{codec}  ·  {:.1} kHz  ·  {bits}-bit  ·  {ch} ch", sr as f32 / 1000.0);
                                        ui.add(egui::Label::new(RichText::new(spec).monospace().size(10.0).color(TEXT_MUTED)).truncate());
                                    }
                                }
                            });
                        });
                    });

                    // Center: Isolated fixed-height Vector Transport + Seek Slider
                    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(center_rect), |ui| {
                        ui.set_clip_rect(ui.clip_rect().intersect(center_rect));
                        ui.vertical_centered(|ui| {
                            let row_h = 44.0_f32;
                            let btn_gap = if compact_bar { 4.0 } else { 8.0 };
                            let row_w = 30.0 * 4.0 + 44.0 + btn_gap * 4.0;
                            ui.allocate_ui_with_layout(
                                vec2(ui.available_width(), row_h),
                                Layout::left_to_right(Align::Center),
                                |ui| {
                                    ui.spacing_mut().item_spacing.x = btn_gap;
                                    ui.add_space(((ui.available_width() - row_w) * 0.5).max(0.0));
                                    if shuffle_icon_button(ui, self.settings.shuffle, 30.0)
                                        .on_hover_text("Shuffle (Ctrl+S)")
                                        .clicked()
                                    {
                                        self.player.toggle_shuffle(&mut self.settings);
                                    }
                                    if transport_icon_button(ui, false, 30.0).on_hover_text("Previous").clicked() {
                                        self.player.prev(&self.settings);
                                    }
                                    if play_pause_icon_button(ui, playing, buffering, 36.0)
                                        .on_hover_text(if buffering {
                                            "Buffering stream…"
                                        } else if playing {
                                            "Pause (Space)"
                                        } else {
                                            "Play (Space)"
                                        })
                                        .clicked()
                                    {
                                        self.player.toggle(&self.settings);
                                    }
                                    if transport_icon_button(ui, true, 30.0).on_hover_text("Next").clicked() {
                                        self.player.next(&self.settings);
                                    }
                                    if repeat_icon_button(ui, &self.settings.repeat, 30.0)
                                        .on_hover_text("Repeat (Ctrl+R)")
                                        .clicked()
                                    {
                                        self.player.cycle_repeat(&mut self.settings);
                                    }
                                },
                            );

                            ui.horizontal(|ui| {
                                let max_d = (dur as f32).max(1.0);
                                let mut p_val = self.seek_drag.unwrap_or((pos as f32).clamp(0.0, max_d));
                                ui.label(RichText::new(fmt_time(p_val as f64)).monospace().small().color(TEXT_SECONDARY));
                                let sw = (ui.available_width() - 48.0).max(48.0);
                                let sresp = beats_slider(ui, &mut p_val, 0.0..=max_d, sw);
                                if sresp.dragged() {
                                    self.seek_drag = Some(p_val);
                                }
                                if sresp.drag_stopped() || (sresp.clicked() && !sresp.dragged()) {
                                    self.player.seek(p_val as f64, &self.settings);
                                    self.seek_drag = None;
                                }
                                let right_txt = if self.show_remaining {
                                    format!("-{}", fmt_time((dur - p_val as f64).max(0.0)))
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
                    });

                    // Right: Fullscreen toggle, Volume Slider, Mute, Sleep Timer, Queue, Heart
                    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(right_rect), |ui| {
                        ui.set_clip_rect(ui.clip_rect().intersect(right_rect));
                        ui.spacing_mut().item_spacing.x = right_gap;
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if fullscreen_icon_button(ui, self.window_fullscreen, 28.0)
                                .on_hover_text(if self.window_fullscreen {
                                    "Exit Fullscreen (Esc)"
                                } else {
                                    "Fullscreen (hide taskbar)"
                                })
                                .clicked()
                            {
                                let w = !self.window_fullscreen;
                                self.request_fullscreen(ctx, w, w && self.fullscreen_np);
                            }
                            if show_vol_slider {
                                let mut vol = if self.settings.muted { 0.0 } else { self.settings.volume };
                                if beats_slider(ui, &mut vol, 0.0..=1.0, vol_slider_w).changed() {
                                    self.settings.volume = vol;
                                    self.settings.muted = false;
                                    self.player.set_user_volume(vol);
                                    self.player.engine.set_muted(false);
                                    self.settings_dirty_at = Some(Instant::now());
                                }
                            }
                            if volume_icon_button(ui, self.settings.muted, self.settings.volume, 30.0)
                                .on_hover_text(if self.settings.muted { "Unmute (M)" } else { "Mute (M)" })
                                .clicked()
                            {
                                self.settings.muted = !self.settings.muted;
                                self.player.engine.set_muted(self.settings.muted);
                                self.settings.save();
                            }

                            let sleep_tooltip = match self.player.sleep_mode {
                                SleepMode::Off => "Sleep timer".to_string(),
                                SleepMode::EndOfTrack => "Sleep timer: End of track".to_string(),
                                SleepMode::Minutes(_) => {
                                    let rem = self.player.sleep_remaining_secs().unwrap_or(0);
                                    format!("Sleep timer: {}m left", (rem + 59) / 60)
                                }
                            };
                            let sleep_active = self.player.sleep_mode != SleepMode::Off;
                            let sleep_popup_id = ui.make_persistent_id("beats_sleep_timer_popup");
                            let sleep_resp = sleep_timer_icon_button(ui, sleep_active, 30.0)
                                .on_hover_text(&sleep_tooltip);
                            if sleep_resp.clicked() {
                                ui.memory_mut(|m| m.toggle_popup(sleep_popup_id));
                            }
                            egui::popup_above_or_below_widget(
                                ui,
                                sleep_popup_id,
                                &sleep_resp,
                                egui::AboveOrBelow::Above,
                                egui::PopupCloseBehavior::CloseOnClick,
                                |ui| {
                                    ui.set_min_width(148.0);
                                    let mw = &mut ui.visuals_mut().widgets;
                                    mw.inactive.weak_bg_fill = Color32::TRANSPARENT;
                                    mw.inactive.bg_fill = Color32::TRANSPARENT;
                                    mw.inactive.rounding = Rounding::same(6.0);
                                    mw.hovered.weak_bg_fill = SURFACE_HOVER;
                                    mw.hovered.bg_fill = SURFACE_HOVER;
                                    mw.hovered.rounding = Rounding::same(6.0);
                                    mw.active.weak_bg_fill = SURFACE_ACTIVE;
                                    mw.active.bg_fill = SURFACE_ACTIVE;
                                    mw.active.rounding = Rounding::same(6.0);
                                    for m in [15u32, 30, 45, 60, 90] {
                                        if ui.button(format!("{m} minutes")).clicked() {
                                            self.player.set_sleep(SleepMode::Minutes(m), &self.settings);
                                            self.toast(format!("Sleep timer set for {m} min"));
                                            ui.memory_mut(|mem| mem.close_popup());
                                        }
                                    }
                                    if ui.button("End of track").clicked() {
                                        self.player.set_sleep(SleepMode::EndOfTrack, &self.settings);
                                        self.toast("Sleep timer: end of current track");
                                        ui.memory_mut(|mem| mem.close_popup());
                                    }
                                    if self.player.sleep_mode != SleepMode::Off
                                        && ui.button("Cancel sleep timer").clicked()
                                    {
                                        self.player.set_sleep(SleepMode::Off, &self.settings);
                                        ui.memory_mut(|mem| mem.close_popup());
                                    }
                                },
                            );

                            if queue_icon_button(ui, self.show_queue, 30.0)
                                .on_hover_text("Queue (Ctrl+Q)")
                                .clicked()
                            {
                                self.show_queue = !self.show_queue;
                            }

                            let fav = cur.as_ref().map(|t| t.favorite).unwrap_or(false);
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(if fav { "♥" } else { "♡" })
                                            .size(16.0)
                                            .color(if fav { ACCENT_GREEN } else { TEXT_SECONDARY }),
                                    )
                                    .fill(Color32::TRANSPARENT)
                                    .stroke(Stroke::NONE)
                                    .rounding(Rounding::same(999.0)),
                                )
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
            self.last_queue_active = None;
            self.queue_scroll_anim = None;
            self.queue_selected_idx = None;
            self.queue_drag_from = None;
            self.queue_drag_origin = None;
            self.queue_drag_active = false;
            return;
        }
        let q_w = (ctx.screen_rect().width() * 0.30).clamp(232.0, 316.0);
        egui::SidePanel::right("beats_queue_panel")
            .exact_width(q_w)
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::none().fill(BG_BLACK).inner_margin(egui::Margin {
                left: 4.0,
                right: 8.0,
                top: 4.0,
                bottom: 8.0,
            }))
            .show(ctx, |ui| {
                panel_frame(12.0, 12.0).show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    let q_flash = self.queue_btn_flash;
                    let flash_active = |key: &str| -> bool {
                        q_flash
                            .map(|(k, until)| k == key && Instant::now() < until)
                            .unwrap_or(false)
                    };
                    let mut q_act: Option<&str> = None;
                    let q_inline = ui.available_width() >= 268.0;
                    if q_inline {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("QUEUE").monospace().strong().color(ACCENT_WHITE));
                            ui.label(
                                RichText::new(format!("({})", self.player.queue.len()))
                                    .monospace()
                                    .small()
                                    .color(TEXT_SECONDARY),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if chip_button(ui, "Clear", flash_active("clear")).clicked() {
                                    q_act = Some("clear");
                                }
                                if chip_button(ui, "Shuffle", self.settings.shuffle).clicked() {
                                    q_act = Some("shuffle");
                                }
                                if chip_button(ui, "+Similar", flash_active("similar")).clicked() {
                                    q_act = Some("similar");
                                }
                            });
                        });
                    } else {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("QUEUE").monospace().strong().color(ACCENT_WHITE));
                            ui.label(
                                RichText::new(format!("({})", self.player.queue.len()))
                                    .monospace()
                                    .small()
                                    .color(TEXT_SECONDARY),
                            );
                        });
                        ui.add_space(6.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                            if chip_button(ui, "+Similar", flash_active("similar")).clicked() {
                                q_act = Some("similar");
                            }
                            if chip_button(ui, "Shuffle", self.settings.shuffle).clicked() {
                                q_act = Some("shuffle");
                            }
                            if chip_button(ui, "Clear", flash_active("clear")).clicked() {
                                q_act = Some("clear");
                            }
                        });
                    }
                    match q_act {
                        Some("clear") => {
                            self.player.clear_upcoming(&self.settings);
                            self.queue_selected_idx = None;
                            self.queue_drag_from = None;
                            self.queue_drag_origin = None;
                            self.queue_drag_active = false;
                            self.queue_btn_flash = Some(("clear", Instant::now() + Duration::from_millis(650)));
                            self.toast("Cleared upcoming queue");
                        }
                        Some("shuffle") => {
                            self.player.toggle_shuffle(&mut self.settings);
                            self.queue_selected_idx = None;
                            self.queue_drag_from = None;
                            self.queue_drag_origin = None;
                            self.queue_drag_active = false;
                            self.toast(if self.settings.shuffle { "Queue Shuffle On" } else { "Queue Shuffle Off" });
                        }
                        Some("similar") => {
                            let n = self.player.add_similar(15, &self.settings);
                            self.queue_btn_flash = Some(("similar", Instant::now() + Duration::from_millis(650)));
                            self.toast(if n > 0 {
                                format!("Queued {n} similar tracks")
                            } else {
                                "No similar tracks found in library".into()
                            });
                        }
                        _ => {}
                    }
                    ui.add_space(10.0);
                    if self.queue_cache_ids != self.player.queue {
                        self.queue_cache_ids = self.player.queue.clone();
                        self.queue_tracks_cache = self.lib.get_tracks_by_ids(&self.player.queue);
                    }
                    let tracks = std::mem::take(&mut self.queue_tracks_cache);
                    let cur_idx = self.player.index;
                    let cur_id = self.player.current.as_ref().map(|t| t.id);
                    let mut play_i: Option<usize> = None;
                    let mut rem_i: Option<usize> = None;
                    let mut menu_action: Option<(usize, TrackMenuAction)> = None;
                    let mut any_q_menu_open = false;
                    let mut any_q_secondary = false;
                    let mut drag_candidate: Option<(usize, Pos2)> = None;
                    let playlists = Arc::clone(&self.playlists_cache);

                    if self.queue_selected_idx.is_some_and(|si| si >= tracks.len()) {
                        self.queue_selected_idx = None;
                    }
                    if self.queue_drag_from.is_some_and(|f| f >= tracks.len()) {
                        self.queue_drag_from = None;
                        self.queue_drag_origin = None;
                        self.queue_drag_active = false;
                    }

                    let dt = ctx.input(|i| i.unstable_dt).clamp(0.001, 0.05);
                    let viewport_rect = ui.available_rect_before_wrap();
                    let view_h = viewport_rect.height().max(1.0);
                    let item_gap = ui.spacing().item_spacing.y;
                    let row_stride = 48.0 + item_gap;
                    let max_scroll = (tracks.len() as f32 * row_stride - view_h).max(0.0);
                    let active_row = cur_idx.or_else(|| {
                        cur_id.and_then(|cid| tracks.iter().position(|t| t.id == cid))
                    });
                    let cur_key = (active_row, cur_id);

                    let (pointer_pos, primary_down, primary_pressed) = ctx.input(|i| {
                        (
                            i.pointer.interact_pos().or_else(|| i.pointer.hover_pos()),
                            i.pointer.primary_down(),
                            i.pointer.primary_pressed(),
                        )
                    });

                    // Activate drag once pointer moves beyond 6 px deadzone
                    if let (Some(_), Some(origin), Some(cur_pos)) = (self.queue_drag_from, self.queue_drag_origin, pointer_pos) {
                        if primary_down && !self.queue_drag_active && origin.distance(cur_pos) > 6.0 {
                            self.queue_drag_active = true;
                            self.queue_scroll_anim = None;
                            self.queue_selected_idx = None;
                        }
                    }

                    let pointer_in_queue = ui.rect_contains_pointer(ui.max_rect());
                    let user_scrolled = pointer_in_queue
                        && ui.input(|i| {
                            i.raw_scroll_delta.y.abs() > 0.5 || i.smooth_scroll_delta.y.abs() > 0.5
                        });
                    if user_scrolled || self.queue_drag_active {
                        self.queue_scroll_anim = None;
                    }

                    if self.last_queue_active != Some(cur_key) {
                        self.last_queue_active = Some(cur_key);
                        if let Some(ci) = active_row {
                            let target = (ci as f32 * row_stride - (view_h - row_stride) * 0.5)
                                .clamp(0.0, max_scroll);
                            let cur_y = self
                                .queue_scroll_anim
                                .map(|(c, _)| c)
                                .unwrap_or(self.queue_scroll_offset)
                                .clamp(0.0, max_scroll);
                            let dist = (target - cur_y).abs();
                            if dist <= 1.0 {
                                self.queue_scroll_anim = None;
                            } else if dist <= view_h * 1.25 {
                                self.queue_scroll_anim = Some((cur_y, target));
                            } else {
                                let dir = (target - cur_y).signum();
                                let start = (target - dir * (row_stride * 3.0)).clamp(0.0, max_scroll);
                                self.queue_scroll_anim = Some((start, target));
                            }
                        } else {
                            self.queue_scroll_anim = None;
                        }
                    }

                    let mut q_scroll = ScrollArea::vertical()
                        .id_salt("queue_drawer_scroll")
                        .drag_to_scroll(false)
                        .auto_shrink([false, false]);

                    // Edge auto-scroll during active drag-and-drop
                    if self.queue_drag_active {
                        if let Some(pos) = pointer_pos {
                            let edge = 40.0_f32;
                            if pos.y < viewport_rect.top() + edge && self.queue_scroll_offset > 0.0 {
                                let factor = ((viewport_rect.top() + edge - pos.y) / edge).clamp(0.0, 1.0);
                                let next = (self.queue_scroll_offset - factor * 420.0 * dt).max(0.0);
                                q_scroll = q_scroll.vertical_scroll_offset(next);
                                ctx.request_repaint();
                            } else if pos.y > viewport_rect.bottom() - edge && self.queue_scroll_offset < max_scroll {
                                let factor = ((pos.y - (viewport_rect.bottom() - edge)) / edge).clamp(0.0, 1.0);
                                let next = (self.queue_scroll_offset + factor * 420.0 * dt).min(max_scroll);
                                q_scroll = q_scroll.vertical_scroll_offset(next);
                                ctx.request_repaint();
                            }
                        }
                    } else if let Some((cur_off, target_off)) = self.queue_scroll_anim {
                        let clamped_target = target_off.clamp(0.0, max_scroll);
                        let next_off = cur_off + (clamped_target - cur_off) * (1.0 - (-dt * 10.0).exp());
                        if (clamped_target - next_off).abs() <= 0.6 {
                            q_scroll = q_scroll.vertical_scroll_offset(clamped_target);
                            self.queue_scroll_anim = None;
                        } else {
                            q_scroll = q_scroll.vertical_scroll_offset(next_off);
                            self.queue_scroll_anim = Some((next_off, clamped_target));
                            ctx.request_repaint();
                        }
                    }

                    let drag_active_now = self.queue_drag_active;
                    let drag_from_now = self.queue_drag_from;
                    let drop_zone_pre = viewport_rect.expand2(vec2(24.0, 24.0));
                    let (hover_slot, pointer_in_drop_zone) = if drag_active_now && !tracks.is_empty() {
                        if let (Some(from), Some(pos)) = (drag_from_now, pointer_pos) {
                            if drop_zone_pre.contains(pos) {
                                let rel_y = (pos.y - viewport_rect.top()) + self.queue_scroll_offset;
                                let slot = ((rel_y / row_stride).floor() as isize)
                                    .clamp(0, (tracks.len() - 1) as isize)
                                    as usize;
                                (Some(slot), true)
                            } else {
                                (Some(from), false)
                            }
                        } else {
                            (drag_from_now, false)
                        }
                    } else {
                        (None, false)
                    };

                    let scroll_out = q_scroll.show_rows(ui, 48.0, tracks.len(), |ui, range| {
                        for vis_i in range {
                            let row_w = ui.available_width();
                            if drag_active_now && hover_slot == Some(vis_i) {
                                let (slot_rect, _) = ui.allocate_exact_size(vec2(row_w, 48.0), Sense::hover());
                                ui.painter().rect(
                                    slot_rect,
                                    Rounding::same(8.0),
                                    Color32::from_rgba_unmultiplied(255, 255, 255, 6),
                                    Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(30, 215, 96, 95)),
                                );
                                continue;
                            }
                            let i = if let (true, Some(from), Some(hov)) = (drag_active_now, drag_from_now, hover_slot) {
                                if hov > from && vis_i >= from && vis_i < hov {
                                    vis_i + 1
                                } else if hov < from && vis_i > hov && vis_i <= from {
                                    vis_i - 1
                                } else {
                                    vis_i
                                }
                            } else {
                                vis_i
                            };
                            let Some(t) = tracks.get(i) else {
                                continue;
                            };
                            let is_cur = cur_idx == Some(i) || (cur_idx.is_none() && cur_id == Some(t.id));
                            let (row_rect, row_resp) = ui.push_id(i, |ui| {
                                ui.allocate_exact_size(vec2(row_w, 48.0), Sense::click())
                            }).inner;
                            if !drag_active_now && row_resp.secondary_clicked() {
                                self.queue_selected_idx = Some(i);
                                any_q_secondary = true;
                            }
                            let is_q_sel = !drag_active_now && self.queue_selected_idx == Some(i);
                            let hovered = !drag_active_now && ui.rect_contains_pointer(row_rect.intersect(ui.clip_rect()));
                            let bg = if hovered {
                                SURFACE_HOVER
                            } else if is_cur {
                                SURFACE_ACTIVE
                            } else if is_q_sel {
                                SURFACE_HOVER
                            } else {
                                Color32::TRANSPARENT
                            };
                            if bg != Color32::TRANSPARENT {
                                ui.painter().rect_filled(row_rect, Rounding::same(8.0), bg);
                            }
                            if is_q_sel {
                                ui.painter().rect_stroke(
                                    row_rect,
                                    Rounding::same(8.0),
                                    Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(30, 215, 96, 140)),
                                );
                            }
                            let inner_rect = row_rect.shrink2(vec2(8.0, 5.0));
                            let mut close_clicked = false;
                            let mut thumb_rect_opt: Option<Rect> = None;
                            let mut close_rect_opt: Option<Rect> = None;
                            ui.allocate_new_ui(
                                egui::UiBuilder::new()
                                    .max_rect(inner_rect)
                                    .layout(Layout::left_to_right(Align::Center)),
                                |ui| {
                                    let tex = self.art.get(t, &self.settings.folder_art_names);
                                    let thumb_r = paint_cover_thumb(ui, 36.0, tex, 7.0);
                                    thumb_rect_opt = Some(thumb_r.rect);
                                    if !drag_active_now && (thumb_r.clicked() || thumb_r.double_clicked()) {
                                        play_i = Some(i);
                                    }
                                    if is_cur {
                                        paint_playing_bars(ui, 3.5, self.playing_bars);
                                    }
                                    let max_text_w = (ui.available_width() - 26.0).max(80.0);
                                    ui.vertical(|ui| {
                                        ui.set_max_width(max_text_w);
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(&t.title)
                                                    .color(if is_cur { ACCENT_GREEN } else { TEXT_PRIMARY })
                                                    .strong(),
                                            )
                                            .truncate(),
                                        );
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(&t.artist).small().color(TEXT_SECONDARY),
                                            )
                                            .truncate(),
                                        );
                                    });
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if hovered {
                                            let cr = close_button(ui, 18.0)
                                                .on_hover_text("Remove from queue");
                                            close_rect_opt = Some(cr.rect);
                                            if cr.clicked() {
                                                rem_i = Some(i);
                                                close_clicked = true;
                                            }
                                        } else {
                                            ui.allocate_space(vec2(18.0, 18.0));
                                        }
                                    });
                                },
                            );
                            // Start drag candidate only outside cover art & remove button
                            if primary_pressed && self.queue_drag_from.is_none() {
                                if let Some(pos) = pointer_pos {
                                    let in_thumb = thumb_rect_opt.is_some_and(|r| r.contains(pos));
                                    let in_close = close_rect_opt.is_some_and(|r| r.contains(pos));
                                    if row_rect.contains(pos) && !in_thumb && !in_close {
                                        drag_candidate = Some((i, pos));
                                    }
                                }
                            }
                            if !drag_active_now && row_resp.double_clicked() && !close_clicked {
                                play_i = Some(i);
                            }
                            row_resp.context_menu(|ui| {
                                any_q_menu_open = true;
                                if let Some(act) = show_track_context_menu(ui, t, &playlists, true, None) {
                                    menu_action = Some((i, act));
                                }
                            });
                        }
                    });
                    self.queue_scroll_offset = scroll_out.state.offset.y;

                    if let Some((from_i, pos)) = drag_candidate {
                        if !any_q_menu_open {
                            self.queue_drag_from = Some(from_i);
                            self.queue_drag_origin = Some(pos);
                            self.queue_drag_active = false;
                        }
                    }

                    // Floating dragged card + drop commit/cancel into the blank parking space
                    let mut move_req: Option<(usize, usize)> = None;
                    if let Some(from) = self.queue_drag_from {
                        if self.queue_drag_active {
                            ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
                            if let (Some(pos), Some(drag_tr)) = (pointer_pos, tracks.get(from)) {
                                let ghost_p = ctx.layer_painter(egui::LayerId::new(
                                    egui::Order::Tooltip,
                                    egui::Id::new("queue_drag_ghost"),
                                ));
                                let font = egui::FontId::proportional(12.5);
                                let galley = ghost_p.layout(
                                    drag_tr.title.clone(),
                                    font,
                                    ACCENT_WHITE,
                                    220.0,
                                );
                                let pill_sz = vec2(galley.size().x + 24.0, galley.size().y + 14.0);
                                let pill_rect = Rect::from_min_size(
                                    pos2(pos.x - pill_sz.x * 0.5, pos.y - pill_sz.y * 0.5),
                                    pill_sz,
                                );
                                ghost_p.rect(
                                    pill_rect,
                                    Rounding::same(8.0),
                                    BG_BLACK,
                                    Stroke::new(1.0_f32, BORDER_HAIRLINE),
                                );
                                ghost_p.galley(
                                    pos2(pill_rect.left() + 12.0, pill_rect.top() + 7.0),
                                    galley,
                                    ACCENT_WHITE,
                                );
                            }
                        }
                        if !primary_down {
                            if self.queue_drag_active && pointer_in_drop_zone {
                                if let Some(to) = hover_slot {
                                    if to != from {
                                        move_req = Some((from, to));
                                    }
                                }
                            }
                            self.queue_drag_from = None;
                            self.queue_drag_origin = None;
                            self.queue_drag_active = false;
                        }
                    }

                    if !any_q_menu_open && !any_q_secondary {
                        self.queue_selected_idx = None;
                    }
                    self.queue_tracks_cache = tracks;

                    if let Some((from, to)) = move_req {
                        self.player.move_queue_item(from, to, &self.settings);
                        self.last_queue_active = Some((
                            self.player.index,
                            self.player.current.as_ref().map(|t| t.id),
                        ));
                        ctx.request_repaint();
                    }
                    if let Some((i, act)) = menu_action {
                        match act {
                            TrackMenuAction::PlayNow => play_i = Some(i),
                            TrackMenuAction::RemoveFromQueue => rem_i = Some(i),
                            other => self.apply_track_menu_action(other, ctx, true),
                        }
                    }
                    if let Some(i) = rem_i {
                        self.player.remove_from_queue(i, &self.settings);
                        if let Some(si) = self.queue_selected_idx {
                            if si == i {
                                self.queue_selected_idx = None;
                            } else if si > i {
                                self.queue_selected_idx = Some(si - 1);
                            }
                        }
                    } else if let Some(i) = play_i {
                        if let Some(&tid) = self.player.queue.get(i) {
                            if self.should_play_row(tid) {
                                self.player.play_index(i, 0.0, true, &self.settings);
                            }
                        }
                    }
                });
            });
    }

    fn show_track_table(&mut self, ui: &mut Ui, ctx: &Context, title: &str, subtitle: &str, tracks: &[Track], playlist_id: Option<i64>) {
        enum HeaderBtnAction {
            PlayAll,
            Shuffle,
            EditTags,
            Sync(i64, String),
            DownloadAll,
            Delete(i64),
        }

        let has_tracks = !tracks.is_empty();
        let show_edit_tags = has_tracks
            && !matches!(self.page, Page::Songs | Page::Search)
            && tracks.iter().any(|t| t.source == "local");
        let pl_info = playlist_id
            .and_then(|pid| self.playlists_cache.iter().find(|p| p.id == pid).cloned());
        let pl_link = pl_info.as_ref().and_then(|p| p.link.clone());
        let show_download_all = pl_info.is_some() && tracks.iter().any(|t| t.source != "local");

        // Measure title + buttons width so narrow center panes (Sidebar + Queue open) stack
        // the action pills cleanly underneath instead of colliding with the title.
        let mut est_buttons_w = 0.0_f32;
        if has_tracks {
            est_buttons_w += 90.0 + 90.0; // Play All + Shuffle
            if show_edit_tags {
                est_buttons_w += 98.0;
            }
        }
        if pl_info.is_some() {
            if pl_link.is_some() {
                est_buttons_w += 84.0;
            }
            if show_download_all {
                est_buttons_w += 124.0;
            }
            est_buttons_w += 88.0; // Delete
        }
        let title_w = ui.fonts(|f| {
            f.layout_no_wrap(title.to_owned(), egui::FontId::proportional(19.0), ACCENT_WHITE)
                .size()
                .x
        });
        let fits_inline = ui.available_width() >= title_w + est_buttons_w + 32.0;

        let shuffle_on = self.settings.shuffle;
        let mut header_action: Option<HeaderBtnAction> = None;

        let render_buttons = |ui: &mut Ui, action: &mut Option<HeaderBtnAction>| {
            if has_tracks {
                if header_action_button(ui, "Play All", false, false).clicked() {
                    *action = Some(HeaderBtnAction::PlayAll);
                }
                if header_action_button(ui, "Shuffle", shuffle_on, false).clicked() {
                    *action = Some(HeaderBtnAction::Shuffle);
                }
                if show_edit_tags && header_action_button(ui, "Edit Tags", false, false).clicked() {
                    *action = Some(HeaderBtnAction::EditTags);
                }
            }
            if let Some(ref pl) = pl_info {
                if let Some(ref link) = pl_link {
                    if header_action_button(ui, "Sync", false, false).clicked() {
                        *action = Some(HeaderBtnAction::Sync(pl.id, link.clone()));
                    }
                }
                if show_download_all && header_action_button(ui, "Download All", false, false).clicked() {
                    *action = Some(HeaderBtnAction::DownloadAll);
                }
                if header_action_button(ui, "Delete", false, true).clicked() {
                    *action = Some(HeaderBtnAction::Delete(pl.id));
                }
            }
        };

        if fits_inline {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    paint_nothing_text(ui, title, 18.0, ACCENT_WHITE);
                    ui.label(RichText::new(subtitle).small().color(TEXT_SECONDARY));
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    render_buttons(ui, &mut header_action);
                });
            });
        } else {
            ui.vertical(|ui| {
                ui.add(
                    egui::Label::new(RichText::new(title).size(18.0).strong().color(ACCENT_WHITE))
                        .truncate(),
                );
                ui.label(RichText::new(subtitle).small().color(TEXT_SECONDARY));
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    render_buttons(ui, &mut header_action);
                });
            });
        }

        if let Some(act) = header_action {
            match act {
                HeaderBtnAction::PlayAll => {
                    let ids: Vec<i64> = tracks.iter().map(|t| t.id).collect();
                    self.player.play_tracks(ids, 0, &self.settings);
                }
                HeaderBtnAction::Shuffle => {
                    self.settings.shuffle = !self.settings.shuffle;
                    self.settings.save();
                    if self.settings.shuffle {
                        let ids: Vec<i64> = tracks.iter().map(|t| t.id).collect();
                        self.player.play_tracks(ids, 0, &self.settings);
                    }
                }
                HeaderBtnAction::EditTags => {
                    let q = self.track_filter.trim().to_ascii_lowercase();
                    let batch: Vec<Track> = tracks
                        .iter()
                        .filter(|t| {
                            t.source == "local"
                                && (q.is_empty()
                                    || t.title.to_ascii_lowercase().contains(&q)
                                    || t.artist.to_ascii_lowercase().contains(&q)
                                    || t.album.to_ascii_lowercase().contains(&q))
                        })
                        .cloned()
                        .collect();
                    self.open_tag_editor(batch, ctx);
                }
                HeaderBtnAction::Sync(pid, link) => {
                    let tx = self.bg_tx.clone();
                    let s = self.settings.clone();
                    self.toast("Syncing remote playlist…");
                    thread::spawn(move || {
                        let _ = tx.send(BgResult::PlaylistSynced(pid, fetch_link(&link, &s)));
                    });
                }
                HeaderBtnAction::DownloadAll => {
                    self.downloader.enqueue_many(tracks, &self.settings);
                    self.toast("Queued playlist for offline download");
                }
                HeaderBtnAction::Delete(pid) => {
                    self.lib.delete_playlist(pid);
                    self.refresh_caches();
                    self.navigate(Page::Home);
                    return;
                }
            }
        }

        ui.add_space(10.0);
        let filter_avail = ui.available_width();
        let show_sort = matches!(self.page, Page::Songs);
        let sort_inline = !show_sort || filter_avail >= 650.0;
        let filter_box_w = if !show_sort {
            (filter_avail - 24.0).clamp(100.0, 260.0)
        } else if sort_inline {
            (filter_avail - 390.0).clamp(180.0, 260.0)
        } else {
            (filter_avail - 24.0).max(80.0)
        };
        let mut new_sort: Option<&str> = None;
        if sort_inline {
            ui.horizontal(|ui| {
                egui::Frame::none()
                    .fill(SURFACE_CARD)
                    .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
                    .rounding(Rounding::same(10.0))
                    .inner_margin(egui::Margin::symmetric(12.0, 7.0))
                    .show(ui, |ui| {
                        let filter_resp = ui.add_sized(
                            vec2(filter_box_w, 22.0),
                            egui::TextEdit::singleline(&mut self.track_filter)
                                .frame(false)
                                .hint_text(RichText::new("Filter tracks…").color(TEXT_SECONDARY)),
                        );
                        if filter_resp.changed() {
                            self.selected_track = None;
                        }
                    });
                if show_sort {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        for (key, lbl) in [
                            ("year", "Year"),
                            ("plays", "Plays"),
                            ("added", "Added"),
                            ("album", "Album"),
                            ("title", "Title"),
                            ("artist", "Artist"),
                        ] {
                            let active = self.sort_order == key;
                            if chip_button(ui, lbl, active).clicked() {
                                new_sort = Some(key);
                            }
                        }
                    });
                }
            });
        } else {
            egui::Frame::none()
                .fill(SURFACE_CARD)
                .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
                .rounding(Rounding::same(10.0))
                .inner_margin(egui::Margin::symmetric(12.0, 7.0))
                .show(ui, |ui| {
                    let filter_resp = ui.add_sized(
                        vec2(filter_box_w, 22.0),
                        egui::TextEdit::singleline(&mut self.track_filter)
                            .frame(false)
                            .hint_text(RichText::new("Filter tracks…").color(TEXT_SECONDARY)),
                    );
                    if filter_resp.changed() {
                        self.selected_track = None;
                    }
                });
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                for (key, lbl) in [
                    ("artist", "Artist"),
                    ("title", "Title"),
                    ("album", "Album"),
                    ("added", "Added"),
                    ("plays", "Plays"),
                    ("year", "Year"),
                ] {
                    let active = self.sort_order == key;
                    if chip_button(ui, lbl, active).clicked() {
                        new_sort = Some(key);
                    }
                }
            });
        }
        if let Some(key) = new_sort {
            self.sort_order = key.into();
            self.refresh_page_data();
        }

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
        let mut menu_action: Option<(usize, TrackMenuAction)> = None;
        let playlists = Arc::clone(&self.playlists_cache);

        let mut remove_from_pl: Option<(i64, i64)> = None;
        let mut any_menu_open = false;
        let mut any_secondary_clicked = false;

        ScrollArea::vertical()
            .id_salt(("track_list_scroll", title))
            .auto_shrink([false, false])
            .show_rows(ui, 50.0, filtered.len(), |ui, range| {
                for row_i in range {
                    let t = filtered[row_i];
                    let is_cur = cur_id == Some(t.id);
                    let row_w = ui.available_width();
                    let (row_rect, resp) = ui.push_id(t.id, |ui| {
                        ui.allocate_exact_size(vec2(row_w, 50.0), Sense::click())
                    }).inner;
                    if resp.secondary_clicked() {
                        self.selected_track = Some(t.id);
                        any_secondary_clicked = true;
                    }
                    let is_sel = self.selected_track == Some(t.id);
                    let hovered = ui.rect_contains_pointer(row_rect.intersect(ui.clip_rect()));
                    let row_bg = if hovered {
                        SURFACE_HOVER
                    } else if is_cur {
                        SURFACE_ACTIVE
                    } else if is_sel {
                        SURFACE_HOVER
                    } else {
                        Color32::TRANSPARENT
                    };
                    if row_bg != Color32::TRANSPARENT {
                        ui.painter().rect_filled(row_rect, Rounding::same(8.0), row_bg);
                    }
                    if is_sel {
                        ui.painter().rect_stroke(
                            row_rect,
                            Rounding::same(8.0),
                            Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(30, 215, 96, 140)),
                        );
                    }
                    let inner_rect = row_rect.shrink2(vec2(10.0, 6.0));
                    let mut remove_clicked = false;
                    let show_index = is_cur || row_w >= 330.0;
                    let show_badge = row_w >= 380.0;
                    ui.allocate_new_ui(
                        egui::UiBuilder::new()
                            .max_rect(inner_rect)
                            .layout(Layout::left_to_right(Align::Center)),
                        |ui| {
                            ui.set_clip_rect(ui.clip_rect().intersect(inner_rect));
                            // Track index or live audio-reactive playing bars
                            if show_index {
                                if is_cur {
                                    paint_playing_bars(ui, 4.0, self.playing_bars);
                                } else {
                                    ui.label(
                                        RichText::new(format!("{:02}", row_i + 1))
                                            .monospace()
                                            .small()
                                            .color(TEXT_MUTED),
                                    );
                                }
                            }
                            // Cover art thumbnail for EVERY track row
                            let tex = self.art.get(t, &self.settings.folder_art_names);
                            let thumb_r = paint_cover_thumb(ui, 38.0, tex, 8.0);
                            if thumb_r.clicked() || thumb_r.double_clicked() {
                                play_idx = Some(row_i);
                            }
                            ui.add_space(6.0);
                            let base_reserve = if show_badge { 156.0 } else { 62.0 };
                            let fav_reserve = if t.favorite { 20.0 } else { 0.0 };
                            let right_reserve = base_reserve + fav_reserve + if playlist_id.is_some() { 26.0 } else { 0.0 };
                            let max_text_w = (ui.available_width() - right_reserve).max(60.0);
                            ui.vertical(|ui| {
                                ui.set_max_width(max_text_w);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&t.title)
                                            .color(if is_cur { ACCENT_GREEN } else { TEXT_PRIMARY })
                                            .strong(),
                                    )
                                    .truncate(),
                                );
                                let sub = if t.album.is_empty() {
                                    t.artist.clone()
                                } else {
                                    format!("{} · {}", t.artist, t.album)
                                };
                                ui.add(
                                    egui::Label::new(RichText::new(sub).small().color(TEXT_SECONDARY))
                                        .truncate(),
                                );
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if let Some(pid) = playlist_id {
                                    if hovered {
                                        if close_button(ui, 18.0)
                                            .on_hover_text("Remove from playlist")
                                            .clicked()
                                        {
                                            remove_from_pl = Some((pid, t.id));
                                            remove_clicked = true;
                                        }
                                    } else {
                                        ui.allocate_space(vec2(18.0, 18.0));
                                    }
                                    ui.add_space(6.0);
                                }
                                ui.label(
                                    RichText::new(fmt_time(t.duration))
                                        .monospace()
                                        .small()
                                        .color(TEXT_SECONDARY),
                                );
                                if show_badge {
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
                                }
                                if t.favorite {
                                    ui.label(RichText::new("♥").small().color(ACCENT_GREEN));
                                }
                            });
                        },
                    );

                    if !remove_clicked && resp.double_clicked() {
                        play_idx = Some(row_i);
                    }
                    resp.context_menu(|ui| {
                        any_menu_open = true;
                        if let Some(act) = show_track_context_menu(ui, t, &playlists, false, playlist_id) {
                            menu_action = Some((row_i, act));
                        }
                    });
                }
            });

        if !any_menu_open && !any_secondary_clicked {
            self.selected_track = None;
        }
        if let Some((pid, tid)) = remove_from_pl {
            if self.lib.remove_from_playlist(pid, tid) {
                if self.selected_track == Some(tid) {
                    self.selected_track = None;
                }
                self.playlists_cache = Arc::new(self.lib.list_playlists());
                self.refresh_page_data();
                self.toast("Removed from playlist");
            }
        }

        if let Some((i, act)) = menu_action {
            match act {
                TrackMenuAction::PlayNow => play_idx = Some(i),
                TrackMenuAction::RemoveFromQueue => {}
                other => self.apply_track_menu_action(other, ctx, false),
            }
        }
        if let Some(i) = play_idx {
            if let Some(tr) = filtered.get(i) {
                if self.should_play_row(tr.id) {
                    let ids: Vec<i64> = filtered.iter().map(|t| t.id).collect();
                    self.player.play_tracks(ids, i, &self.settings);
                }
            }
        }
    }

    fn apply_track_menu_action(&mut self, action: TrackMenuAction, ctx: &Context, refresh_queue: bool) {
        match action {
            TrackMenuAction::PlayNow | TrackMenuAction::RemoveFromQueue => {}
            TrackMenuAction::PlayNext(id) => {
                self.player.play_next(&[id], &self.settings);
                self.toast("Queued next");
            }
            TrackMenuAction::AddToQueue(id) => {
                self.player.add_to_queue(&[id], &self.settings);
                self.toast("Added to queue");
            }
            TrackMenuAction::ToggleFavorite(id) => {
                self.player.toggle_favorite(Some(id));
                if refresh_queue {
                    self.queue_cache_ids.clear();
                }
                self.refresh_page_data();
            }
            TrackMenuAction::EditTags(tr) => {
                self.open_tag_editor(vec![tr], ctx);
            }
            TrackMenuAction::RevealInExplorer(path) => {
                if let Some(parent) = Path::new(&path).parent() {
                    let _ = open::that(parent);
                }
            }
            TrackMenuAction::DownloadOffline(tr) => {
                self.downloader.enqueue(tr, &self.settings);
                self.toast("Queued download");
            }
            TrackMenuAction::AddToPlaylist(pid, tid) => {
                let (added, _) = self.lib.add_to_playlist(pid, &[tid]);
                self.playlists_cache = Arc::new(self.lib.list_playlists());
                if added > 0 {
                    self.toast("Added to playlist");
                } else {
                    self.toast("Already in playlist");
                }
            }
            TrackMenuAction::RemoveFromPlaylist(pid, tid) => {
                if self.lib.remove_from_playlist(pid, tid) {
                    if self.selected_track == Some(tid) {
                        self.selected_track = None;
                    }
                    self.playlists_cache = Arc::new(self.lib.list_playlists());
                    self.refresh_page_data();
                    self.toast("Removed from playlist");
                }
            }
        }
    }

    fn show_home(&mut self, ui: &mut Ui) {
        let total_tracks = self.home_total_tracks;
        let greeting = match local_hour() {
            5..=11 => "Good Morning",
            12..=16 => "Good Afternoon",
            17..=20 => "Good Evening",
            _ => "Good Night",
        };

        ScrollArea::vertical().id_salt("home_main_scroll").show(ui, |ui| {
            // 1. Top Filter / Quick-Mix Pills (Spotify-inspired borderless translucent pills)
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                if pill_button(ui, "All", self.active_quick_mix.is_none()).clicked() {
                    self.active_quick_mix = None;
                    let tracks = self.lib.all_tracks(&self.sort_order);
                    let ids: Vec<i64> = tracks.into_iter().map(|t| t.id).collect();
                    if ids.is_empty() {
                        self.toast("No tracks in library");
                    } else {
                        self.player.play_tracks(ids, 0, &self.settings);
                    }
                }
                for (lbl, kind) in [
                    ("Discovery", "discovery"),
                    ("Favorites", "favorites"),
                    ("Most Played", "most_played"),
                    ("Lossless", "lossless"),
                    ("Hi-Res", "hires"),
                ] {
                    let is_active = self.active_quick_mix.as_deref() == Some(kind);
                    if pill_button(ui, lbl, is_active).clicked() {
                        self.active_quick_mix = Some(kind.into());
                        let tracks = self.lib.smart_tracks(kind);
                        let ids: Vec<i64> = tracks.into_iter().map(|t| t.id).collect();
                        if ids.is_empty() {
                            self.toast(format!("No tracks in {lbl}"));
                        } else {
                            self.player.play_tracks(ids, 0, &self.settings);
                        }
                    }
                }
            });
            ui.add_space(16.0);

            if total_tracks == 0 {
                card_frame().show(ui, |ui| {
                    ui.label(RichText::new(greeting).size(22.0).strong().color(ACCENT_WHITE));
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

            // 2. Compact 4-column Quick-Access Horizontal Tiles (Spotify-style top shortcut grid)
            let starter_cards = self.home_starter_cards.clone();
            let mut open_target: Option<Page> = None;
            if !starter_cards.is_empty() {
                let avail = (ui.available_width() - 4.0).max(260.0);
                let gap = 10.0_f32;
                let cols = if avail >= 720.0 { 4 } else if avail >= 460.0 { 2 } else { 1 };
                let card_w = ((avail - gap * (cols as f32 - 1.0)) / cols as f32).floor().max(150.0);
                for row in starter_cards.iter().take(4).collect::<Vec<_>>().chunks(cols) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing = vec2(gap, 0.0);
                        for card in row {
                            let tex = card
                                .sample_track_id
                                .and_then(|id| self.sample_tracks.get(&id))
                                .and_then(|t| self.art.get(t, &self.settings.folder_art_names));
                            let tile_resp = egui::Frame::none()
                                .fill(Color32::from_rgba_unmultiplied(255, 255, 255, 18))
                                .stroke(Stroke::NONE)
                                .rounding(Rounding::same(6.0))
                                .inner_margin(egui::Margin::ZERO)
                                .show(ui, |ui| {
                                    ui.set_width(card_w);
                                    ui.set_height(48.0);
                                    ui.horizontal_centered(|ui| {
                                        if paint_cover_thumb(ui, 48.0, tex, 6.0).clicked() {
                                            open_target = Some(card.target.clone());
                                        }
                                        ui.add_space(6.0);
                                        let lbl_r = ui.add(
                                            egui::Label::new(
                                                RichText::new(&card.title).strong().size(13.0).color(ACCENT_WHITE),
                                            )
                                            .sense(Sense::click())
                                            .truncate(),
                                        );
                                        if lbl_r.clicked() {
                                            open_target = Some(card.target.clone());
                                        }
                                    });
                                })
                                .response
                                .interact(Sense::click());
                            if tile_resp.clicked() {
                                open_target = Some(card.target.clone());
                            }
                        }
                    });
                    ui.add_space(8.0);
                }
                ui.add_space(16.0);
            }

            // 3. Time-of-day greeting + "To get you started" horizontal playlist & mix cards
            ui.label(RichText::new(greeting).size(28.0).strong().color(ACCENT_WHITE));
            ui.add_space(4.0);
            ui.label(RichText::new("To get you started").size(16.0).color(TEXT_SECONDARY));
            ui.add_space(12.0);
            if !starter_cards.is_empty() {
                ScrollArea::horizontal()
                    .id_salt("home_recent_playlists")
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing = vec2(16.0, 0.0);
                            let tile_w = 154.0_f32;
                            for card in &starter_cards {
                                let tex = card
                                    .sample_track_id
                                    .and_then(|id| self.sample_tracks.get(&id))
                                    .and_then(|t| self.art.get(t, &self.settings.folder_art_names));
                                ui.allocate_ui_with_layout(
                                    vec2(tile_w, tile_w + 50.0),
                                    Layout::top_down(Align::Min),
                                    |ui| {
                                        ui.set_width(tile_w);
                                        ui.spacing_mut().item_spacing.y = 3.0;
                                        if paint_frameless_art(ui, tile_w, tex, 8.0).clicked() {
                                            open_target = Some(card.target.clone());
                                        }
                                        ui.add_space(4.0);
                                        let name_r = ui.add(
                                            egui::Label::new(
                                                RichText::new(&card.title).strong().size(13.5).color(TEXT_PRIMARY),
                                            )
                                            .sense(Sense::click())
                                            .truncate(),
                                        );
                                        let sub_r = ui.add(
                                            egui::Label::new(
                                                RichText::new(&card.subtitle).small().color(TEXT_SECONDARY),
                                            )
                                            .sense(Sense::click())
                                            .truncate(),
                                        );
                                        if name_r.clicked() || sub_r.clicked() {
                                            open_target = Some(card.target.clone());
                                        }
                                    },
                                );
                            }
                        });
                    });
                ui.add_space(18.0);
            }
            if let Some(target) = open_target {
                self.navigate(target);
                return;
            }

            ui.add_space(18.0);
            // 4. Recently Played songs list
            let recent = self.home_recent_tracks.clone();
            if !recent.is_empty() {
                ui.label(RichText::new("RECENTLY PLAYED").monospace().small().color(TEXT_SECONDARY));
                ui.add_space(8.0);
                let cur_id = self.player.current.as_ref().map(|t| t.id);
                for (i, t) in recent.iter().take(12).enumerate() {
                    let is_cur = cur_id == Some(t.id);
                    let bg = if is_cur { SURFACE_ACTIVE } else { Color32::TRANSPARENT };
                    egui::Frame::none()
                        .fill(bg)
                        .rounding(Rounding::same(10.0))
                        .inner_margin(egui::Margin::symmetric(10.0, 6.0))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let tex = self.art.get(t, &self.settings.folder_art_names);
                                let thumb_r = paint_cover_thumb(ui, 38.0, tex, 8.0);
                                let mut want_play = thumb_r.clicked() || thumb_r.double_clicked();
                                ui.add_space(6.0);
                                let resp = ui
                                    .vertical(|ui| {
                                        ui.label(RichText::new(&t.title).strong().color(if is_cur { ACCENT_GREEN } else { TEXT_PRIMARY }));
                                        ui.label(RichText::new(&t.artist).small().color(TEXT_SECONDARY));
                                    })
                                    .response
                                    .interact(Sense::click());
                                if resp.double_clicked() {
                                    want_play = true;
                                }
                                if want_play && self.should_play_row(t.id) {
                                    let ids: Vec<i64> = recent.iter().map(|x| x.id).collect();
                                    self.player.play_tracks(ids, i, &self.settings);
                                }
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(RichText::new(fmt_time(t.duration)).monospace().small().color(TEXT_MUTED));
                                    if is_cur {
                                        paint_playing_bars(ui, 3.5, self.playing_bars);
                                    }
                                });
                            });
                        });
                    ui.add_space(4.0);
                }
            }
        });
    }

    fn show_now_playing(&mut self, ui: &mut Ui) {
        let cur = self.player.current.clone();
        let playing = self.player.engine.state == PlaybackState::Playing;
        let pos = self.player.engine.position();

        let mut open_lyr_search = false;
        let dt = ui.input(|i| i.unstable_dt).clamp(0.001, 0.05);
        let slide_target = if self.settings.np_lyrics { 1.0_f32 } else { 0.0_f32 };
        if (self.lyrics_search_slide - slide_target).abs() > 0.005 {
            self.lyrics_search_slide += (slide_target - self.lyrics_search_slide) * (1.0 - (-dt * 14.0).exp());
            ui.ctx().request_repaint();
        } else {
            self.lyrics_search_slide = slide_target;
        }
        let slide_t = self.lyrics_search_slide.clamp(0.0, 1.0);

        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                // Lyrics subgroup capsule: [Lyrics] on the left, [Search Lyrics Online] slides out to its right
                let btn_sz = 28.0_f32;
                let gap = 4.0_f32;
                let pad_x = 3.0_f32;
                let pad_y = 3.0_f32;
                let cap_h = btn_sz + pad_y * 2.0;
                let cap_w = pad_x * 2.0 + btn_sz + (btn_sz + gap) * slide_t;
                let (cap_rect, _) = ui.allocate_exact_size(vec2(cap_w, cap_h), Sense::hover());
                ui.painter().rect_filled(cap_rect, Rounding::same(cap_h * 0.5), SURFACE_PILL);

                let lyr_center = pos2(cap_rect.left() + pad_x + btn_sz * 0.5, cap_rect.center().y);
                let srch_center = pos2(lyr_center.x + (btn_sz + gap) * slide_t, cap_rect.center().y);

                // Paint Search Lyrics Online first (underneath Lyrics) clipped to the capsule
                if slide_t > 0.05 {
                    let srch_rect = Rect::from_center_size(srch_center, vec2(btn_sz, btn_sz));
                    let srch_sense = if slide_t > 0.35 { Sense::click() } else { Sense::hover() };
                    let srch_resp = ui
                        .interact(srch_rect, ui.id().with("np_search_lyrics_btn"), srch_sense)
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text("Search lyrics online");
                    let clip_p = ui.painter().with_clip_rect(ui.clip_rect().intersect(cap_rect));
                    let alpha = (slide_t * 255.0).round() as u8;
                    if srch_resp.hovered() && slide_t > 0.35 {
                        clip_p.circle_filled(
                            srch_center,
                            btn_sz * 0.5,
                            Color32::from_rgba_unmultiplied(
                                SURFACE_HOVER.r(),
                                SURFACE_HOVER.g(),
                                SURFACE_HOVER.b(),
                                alpha,
                            ),
                        );
                    }
                    let base_fg = if srch_resp.hovered() && slide_t > 0.35 {
                        ACCENT_WHITE
                    } else {
                        TEXT_SECONDARY
                    };
                    let fg = Color32::from_rgba_unmultiplied(base_fg.r(), base_fg.g(), base_fg.b(), alpha);
                    if let Some(tex) = self.action_icons_tex.as_ref() {
                        paint_action_icon(&clip_p, srch_center, 16.0, tex, ActionIcon::SearchLyrics, fg);
                    }
                    if srch_resp.clicked() && slide_t > 0.35 {
                        open_lyr_search = true;
                    }
                }

                // Paint Lyrics button on top (left side of capsule)
                let lyr_rect = Rect::from_center_size(lyr_center, vec2(btn_sz, btn_sz));
                let lyr_resp = ui
                    .interact(lyr_rect, ui.id().with("np_lyrics_toggle_btn"), Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Lyrics (Ctrl+L)");
                let (lyr_fill, lyr_fg) = if self.settings.np_lyrics {
                    (ACCENT_WHITE, BG_BLACK)
                } else if lyr_resp.hovered() {
                    (SURFACE_HOVER, ACCENT_WHITE)
                } else {
                    (Color32::TRANSPARENT, TEXT_SECONDARY)
                };
                if lyr_fill != Color32::TRANSPARENT {
                    ui.painter().circle_filled(lyr_center, btn_sz * 0.5, lyr_fill);
                }
                if let Some(tex) = self.action_icons_tex.as_ref() {
                    paint_action_icon(ui.painter(), lyr_center, 16.0, tex, ActionIcon::Lyrics, lyr_fg);
                }
                if lyr_resp.clicked() {
                    self.settings.np_lyrics = !self.settings.np_lyrics;
                    self.settings.save();
                }

                ui.add_space(4.0);
                if action_icon_button(
                    ui,
                    self.action_icons_tex.as_ref(),
                    ActionIcon::Analyzer,
                    self.settings.np_analyzer,
                    34.0,
                    17.0,
                    true,
                )
                .on_hover_text("Signal Analyzer")
                .clicked()
                {
                    self.settings.np_analyzer = !self.settings.np_analyzer;
                    self.settings.save();
                }
            });
        });
        ui.add_space(10.0);

        let avail_w = ui.available_width();
        let content_h = ui.available_height().max(220.0);
        let side_by_side = self.settings.np_lyrics && avail_w >= 560.0;
        let mut seek_from_lyr = None;

        ui.allocate_ui_with_layout(
            vec2(avail_w, content_h),
            Layout::top_down(Align::Min),
            |ui| {
                if side_by_side {
                    ui.columns(2, |cols| {
                        let col_w = cols[0].available_width();
                        let hero_max = if self.settings.np_analyzer { 210.0 } else { 260.0 };
                        let hero_sz = (col_w * 0.68).clamp(132.0, hero_max);
                        ScrollArea::vertical()
                            .id_salt("np_left_scroll")
                            .max_height(content_h)
                            .show(&mut cols[0], |ui| {
                                ui.vertical_centered(|ui| {
                                    let tex = cur
                                        .as_ref()
                                        .and_then(|t| self.art.get(t, &self.settings.folder_art_names));
                                    paint_vinyl_hero(ui, hero_sz, tex, playing, ui.input(|i| i.time));
                                    ui.add_space(10.0);
                                    let title = cur.as_ref().map(|t| t.title.as_str()).unwrap_or("Nothing playing");
                                    let artist = cur.as_ref().map(|t| t.artist.as_str()).unwrap_or("");
                                    let album = cur.as_ref().map(|t| t.album.as_str()).unwrap_or("");
                                    ui.label(RichText::new(title).size(20.0).strong().color(ACCENT_WHITE));
                                    ui.label(RichText::new(format!("{artist} · {album}")).color(TEXT_SECONDARY));
                                    ui.add_space(10.0);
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
                            });

                        cols[1].allocate_ui(vec2(cols[1].available_width(), content_h), |ui| {
                            seek_from_lyr = show_lyrics_view(
                                ui,
                                &self.current_lyrics,
                                self.lyrics_loading,
                                pos,
                                self.settings.lyrics_offset,
                                self.settings.lyrics_size,
                                self.settings.lyrics_align == "center",
                                self.lyrics_no_anim_frames == 0,
                                &mut self.shaped_text,
                            );
                        });
                    });
                } else {
                    // Single-column / narrow snapped layout: stack Cover + Analyzer above Lyrics cleanly
                    let hero_max = if self.settings.np_analyzer { 190.0 } else { 240.0 };
                    let hero_sz = (avail_w * 0.54).clamp(124.0, hero_max);
                    ScrollArea::vertical()
                        .id_salt("np_stacked_scroll")
                        .max_height(content_h)
                        .show(ui, |ui| {
                            ui.vertical_centered(|ui| {
                                let tex = cur
                                    .as_ref()
                                    .and_then(|t| self.art.get(t, &self.settings.folder_art_names));
                                paint_vinyl_hero(ui, hero_sz, tex, playing, ui.input(|i| i.time));
                                ui.add_space(10.0);
                                let title = cur.as_ref().map(|t| t.title.as_str()).unwrap_or("Nothing playing");
                                let artist = cur.as_ref().map(|t| t.artist.as_str()).unwrap_or("");
                                let album = cur.as_ref().map(|t| t.album.as_str()).unwrap_or("");
                                ui.label(RichText::new(title).size(19.0).strong().color(ACCENT_WHITE));
                                ui.label(RichText::new(format!("{artist} · {album}")).color(TEXT_SECONDARY));
                                ui.add_space(10.0);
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
                            if self.settings.np_lyrics {
                                ui.add_space(14.0);
                                ui.allocate_ui(vec2(ui.available_width(), (content_h * 0.55).max(220.0)), |ui| {
                                    seek_from_lyr = show_lyrics_view(
                                        ui,
                                        &self.current_lyrics,
                                        self.lyrics_loading,
                                        pos,
                                        self.settings.lyrics_offset,
                                        self.settings.lyrics_size,
                                        self.settings.lyrics_align == "center",
                                        self.lyrics_no_anim_frames == 0,
                                        &mut self.shaped_text,
                                    );
                                });
                            }
                        });
                }
            },
        );

        if let Some(sec) = seek_from_lyr {
            self.player.seek(sec, &self.settings);
        }
        if open_lyr_search {
            if let Some(t) = cur {
                self.lyrics_search.open_for(t);
            }
        }


    }

    fn show_stream_page(&mut self, ui: &mut Ui, service: &str) {
        let heading = if service == "spotify" {
            "SPOTIFY IMPORT"
        } else {
            "YOUTUBE MUSIC & STREAMING"
        };
        paint_nothing_text(ui, heading, 16.0, ACCENT_WHITE);
        ui.label(
            RichText::new("Search YouTube Music or paste any Spotify / YouTube track, album, or playlist link.")
                .small()
                .color(TEXT_SECONDARY),
        );
        let ytdlp_missing = self.cached_ytdlp.is_none();
        let ffmpeg_missing = self.cached_ffmpeg.is_none();
        let js_missing = self.cached_js_runtime.is_none();
        if ytdlp_missing || ffmpeg_missing || js_missing {
            ui.add_space(8.0);
            card_frame().show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new("Optional media tools not detected on this device:")
                            .small()
                            .color(TEXT_SECONDARY),
                    );
                    if ytdlp_missing {
                        let lbl = if self.ytdlp_downloading { "Downloading yt-dlp…" } else { "Download yt-dlp (Official)" };
                        if pill_button(ui, lbl, true).clicked() && !self.ytdlp_downloading {
                            self.ytdlp_downloading = true;
                            let tx = self.bg_tx.clone();
                            self.toast("Downloading official yt-dlp.exe…");
                            thread::spawn(move || {
                                let _ = tx.send(BgResult::YtDlpInstall(download_ytdlp_binary()));
                            });
                        }
                        if chip_button(ui, "yt-dlp Official Site", false).clicked() {
                            let _ = open::that(YTDLP_OFFICIAL_URL);
                        }
                    }
                    if ffmpeg_missing {
                        let lbl = if self.ffmpeg_downloading { "Downloading FFmpeg…" } else { "Download FFmpeg (Official)" };
                        if pill_button(ui, lbl, !ytdlp_missing).clicked() && !self.ffmpeg_downloading {
                            self.ffmpeg_downloading = true;
                            let tx = self.bg_tx.clone();
                            self.toast("Downloading official FFmpeg essentials…");
                            thread::spawn(move || {
                                let _ = tx.send(BgResult::FfmpegInstall(download_ffmpeg_binary()));
                            });
                        }
                        if chip_button(ui, "FFmpeg Official Site", false).clicked() {
                            let _ = open::that(FFMPEG_OFFICIAL_URL);
                        }
                    }
                    if js_missing {
                        let lbl = if self.deno_downloading { "Downloading Deno…" } else { "Download Deno JS Runtime" };
                        if pill_button(ui, lbl, !ytdlp_missing && !ffmpeg_missing).clicked() && !self.deno_downloading {
                            self.deno_downloading = true;
                            let tx = self.bg_tx.clone();
                            self.toast("Downloading official Deno runtime for YouTube streaming…");
                            thread::spawn(move || {
                                let _ = tx.send(BgResult::DenoInstall(download_deno_binary()));
                            });
                        }
                        if chip_button(ui, "Deno Official Site", false).clicked() {
                            let _ = open::that(DENO_OFFICIAL_URL);
                        }
                    }
                });
            });
        }
        ui.add_space(10.0);

        ui.horizontal(|ui| {
            let q_w = (ui.available_width() - 140.0).max(100.0);
            let resp = egui::Frame::none()
                .fill(SURFACE_CARD)
                .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
                .rounding(Rounding::same(10.0))
                .inner_margin(egui::Margin::symmetric(12.0, 8.0))
                .show(ui, |ui| {
                    ui.add_sized(
                        vec2(q_w, 22.0),
                        egui::TextEdit::singleline(&mut self.stream_query)
                            .frame(false)
                            .hint_text(
                                RichText::new("Search song/artist or paste Spotify / YouTube URL…")
                                    .color(TEXT_SECONDARY),
                            ),
                    )
                })
                .inner;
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
                ui.vertical(|ui| {
                    ui.add(
                        egui::Label::new(
                            RichText::new(&col.name).size(16.0).strong().color(ACCENT_WHITE),
                        )
                        .truncate(),
                    );
                    ui.label(
                        RichText::new(format!("{} tracks · {}", col.tracks.len(), col.origin))
                            .small()
                            .color(TEXT_SECONDARY),
                    );
                    ui.add_space(8.0);
                    ui.horizontal_wrapped(|ui| {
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
        let mut stream_play_idx: Option<usize> = None;
        ScrollArea::vertical().show(ui, |ui| {
            for (idx, item) in results.iter().enumerate() {
                let row_w = ui.available_width();
                let (row_rect, row_resp) = ui.allocate_exact_size(vec2(row_w, 34.0), Sense::click());
                if ui.rect_contains_pointer(row_rect.intersect(ui.clip_rect())) {
                    ui.painter().rect_filled(row_rect, Rounding::same(6.0), SURFACE_HOVER);
                }
                let inner_rect = row_rect.shrink2(vec2(6.0, 2.0));
                let mut dl_clicked = false;
                ui.allocate_new_ui(
                    egui::UiBuilder::new()
                        .max_rect(inner_rect)
                        .layout(Layout::left_to_right(Align::Center)),
                    |ui| {
                        let play_r = chip_button(ui, "▶", false);
                        if play_r.clicked() || play_r.double_clicked() {
                            stream_play_idx = Some(idx);
                        }
                        if download_icon_button(ui, 24.0).on_hover_text("Download offline").clicked() {
                            dl_clicked = true;
                            let ids = self.upsert_stream_items(std::slice::from_ref(item));
                            if let Some(&id) = ids.first() {
                                if let Some(t) = self.lib.get_track(id) {
                                    self.downloader.enqueue(t, &self.settings);
                                    self.toast(format!("Queued download: {}", item.title));
                                }
                            }
                        }
                        let max_text_w = (ui.available_width() - 62.0).max(60.0);
                        ui.horizontal(|ui| {
                            ui.set_max_width(max_text_w);
                            ui.add(egui::Label::new(RichText::new(&item.title).strong().color(TEXT_PRIMARY)).truncate());
                            ui.add(egui::Label::new(RichText::new(&item.artist).small().color(TEXT_SECONDARY)).truncate());
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(RichText::new(fmt_time(item.duration)).monospace().small().color(TEXT_MUTED));
                        });
                    },
                );
                if !dl_clicked && row_resp.double_clicked() {
                    stream_play_idx = Some(idx);
                }
            }
        });
        if let Some(idx) = stream_play_idx {
            let mut ids = Vec::with_capacity(results.len());
            let mut start_idx = 0usize;
            for (j, r) in results.iter().enumerate() {
                if let Some(&id) = self.upsert_stream_items(std::slice::from_ref(r)).first() {
                    if j == idx {
                        start_idx = ids.len();
                    }
                    ids.push(id);
                }
            }
            if let Some(&start_id) = ids.get(start_idx) {
                if self.should_play_row(start_id) {
                    self.player.play_tracks(ids, start_idx, &self.settings);
                }
            }
        }
    }

    fn show_settings(&mut self, ui: &mut Ui, tab: SettingsTab) {
        paint_nothing_text(ui, "Settings", 18.0, ACCENT_WHITE);
        ui.add_space(10.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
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
        let full_w = (ui.available_width() - 12.0).max(200.0);
        ScrollArea::vertical().id_salt("settings_scroll").auto_shrink([false, false]).show(ui, |ui| {
            ui.set_min_width(full_w);
            match tab {
            SettingsTab::Audio => {
                ui.vertical(|ui| {
                    ui.set_width(full_w);
                    ui.add_space(4.0);
                    let excl_on = self.player.engine.is_exclusive_active();
                    if excl_on {
                        ui.label(RichText::new("OUTPUT DEVICE (WASAPI EXCLUSIVE · BIT-PERFECT)").monospace().small().color(ACCENT_GREEN));
                    } else {
                        ui.label(RichText::new("OUTPUT DEVICE (WASAPI SHARED)").monospace().small().color(TEXT_SECONDARY));
                    }
                    ui.add_space(6.0);
                    let cur_dev = self
                        .settings
                        .output_device
                        .clone()
                        .unwrap_or_else(|| "System Default".into());
                    egui::ComboBox::from_id_salt("output_device_combo")
                        .selected_text(cur_dev)
                        .width(full_w.min(340.0))
                        .show_ui(ui, |ui| {
                            if chip_button(ui, "System Default", self.settings.output_device.is_none()).clicked() {
                                self.settings.output_device = None;
                                self.player.engine.set_device(None);
                                changed = true;
                            }
                            for dev in &self.output_devices {
                                let sel = self.settings.output_device.as_deref() == Some(dev.as_str());
                                if chip_button(ui, dev, sel).clicked() {
                                    self.settings.output_device = Some(dev.clone());
                                    self.player.engine.set_device(Some(dev.clone()));
                                    changed = true;
                                }
                            }
                        });
                    ui.add_space(10.0);
                    if ui.checkbox(&mut self.settings.exclusive_mode, "WASAPI Exclusive Mode (Bit-Perfect DAC Output)").changed() {
                        self.player.engine.set_exclusive_mode(self.settings.exclusive_mode);
                        changed = true;
                    }
                    ui.label(
                        RichText::new("Bypasses the Windows mixer, DSP, EQ, and crossfade to send bit-perfect PCM at native sample rates to your DAC.\nSet Beats and Windows volume to 100% for unmodified output; falls back to Shared Mode if unsupported.")
                            .small()
                            .color(TEXT_MUTED),
                    );
                    ui.add_space(8.0);
                    changed |= ui.checkbox(&mut self.settings.gapless, "Gapless playback").changed();
                    ui.horizontal(|ui| {
                        ui.label("Crossfade");
                        changed |= beats_slider(ui, &mut self.settings.crossfade, 0.0..=12.0, 220.0).changed();
                        ui.label(RichText::new(format!("{:.1} s", self.settings.crossfade)).monospace().small().color(TEXT_SECONDARY));
                    });
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label("Loudness leveling");
                        for (k, lbl) in [("off", "Off"), ("rg_track", "RG Track"), ("rg_album", "RG Album"), ("smart", "Smart LUFS")] {
                            if chip_button(ui, lbl, self.settings.leveling == k).clicked() {
                                self.settings.leveling = k.into();
                                changed = true;
                            }
                        }
                    });
                    ui.add_space(8.0);
                    changed |= ui.checkbox(&mut self.settings.limiter, "Soft limiter (prevent clipping)").changed();
                    changed |= ui.checkbox(&mut self.settings.mono, "Downmix to Mono").changed();
                    changed |= ui.checkbox(&mut self.settings.swap_channels, "Swap L / R channels").changed();
                    ui.horizontal(|ui| {
                        ui.label("Stereo width");
                        changed |= beats_slider(ui, &mut self.settings.stereo_width, 0.0..=2.0, 220.0).changed();
                        ui.label(RichText::new(format!("{:.0}%", self.settings.stereo_width * 100.0)).monospace().small().color(TEXT_SECONDARY));
                    });
                    ui.horizontal(|ui| {
                        ui.label("Balance");
                        changed |= beats_slider(ui, &mut self.settings.balance, -1.0..=1.0, 220.0).changed();
                        ui.label(RichText::new(format!("{:+.2}", self.settings.balance)).monospace().small().color(TEXT_SECONDARY));
                    });
                });
            }
            SettingsTab::Eq => {
                card_frame().show(ui, |ui| {
                    let mut reset_eq = false;
                    if ui.available_width() >= 340.0 {
                        ui.horizontal(|ui| {
                            changed |= ui.checkbox(&mut self.settings.eq_enabled, "Enable 10-Band Parametric EQ").changed();
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if chip_button(ui, "Reset Flat", false).clicked() {
                                    reset_eq = true;
                                }
                            });
                        });
                    } else {
                        changed |= ui.checkbox(&mut self.settings.eq_enabled, "Enable 10-Band Parametric EQ").changed();
                        ui.add_space(4.0);
                        if chip_button(ui, "Reset Flat", false).clicked() {
                            reset_eq = true;
                        }
                    }
                    if reset_eq {
                        self.settings.eq_gains = [0.0; 10];
                        self.settings.eq_preamp = 0.0;
                        self.settings.bass_boost = 0.0;
                        self.settings.eq_preset = "Flat".into();
                        changed = true;
                    }
                    ui.add_space(8.0);
                    paint_eq_curve(ui, &self.settings.eq_gains, self.settings.eq_preamp, self.settings.bass_boost);
                    ui.add_space(10.0);

                    ui.horizontal_wrapped(|ui| {
                        for &(name, gains) in EQ_PRESETS {
                            if chip_button(ui, name, self.settings.eq_preset == name).clicked() {
                                self.settings.eq_preset = name.into();
                                self.settings.eq_gains = gains;
                                self.settings.eq_enabled = true;
                                changed = true;
                            }
                        }
                    });
                    ui.add_space(12.0);

                    ui.columns(10, |cols| {
                        for i in 0..10 {
                            cols[i].vertical_centered(|ui| {
                                ui.label(RichText::new(format!("{:+.0}", self.settings.eq_gains[i])).monospace().small().color(TEXT_SECONDARY));
                                changed |= beats_vslider(ui, &mut self.settings.eq_gains[i], -12.0..=12.0, 140.0).changed();
                                ui.label(RichText::new(EQ_LABELS[i]).monospace().small().color(TEXT_PRIMARY));
                            });
                        }
                    });
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        ui.label("Preamp");
                        changed |= beats_slider(ui, &mut self.settings.eq_preamp, -12.0..=12.0, 170.0).changed();
                        ui.label(RichText::new(format!("{:+.1} dB", self.settings.eq_preamp)).monospace().small().color(TEXT_SECONDARY));
                        ui.add_space(16.0);
                        ui.label("Bass Boost");
                        changed |= beats_slider(ui, &mut self.settings.bass_boost, 0.0..=12.0, 170.0).changed();
                        ui.label(RichText::new(format!("{:+.1} dB", self.settings.bass_boost)).monospace().small().color(TEXT_SECONDARY));
                    });
                });
            }
            SettingsTab::Library => {
                ui.vertical(|ui| {
                    ui.set_width(full_w);
                    ui.add_space(4.0);
                    changed |= ui.checkbox(&mut self.settings.scan_on_start, "Scan watched folders on startup").changed();
                    if ui.checkbox(&mut self.settings.watch_folders, "Watch folders for live changes").changed() {
                        self.scanner.refresh_watch(self.settings.watch_folders);
                        changed = true;
                    }
                    changed |= ui.checkbox(&mut self.settings.resume_session, "Resume playback queue on startup").changed();
                    ui.add_space(10.0);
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
                ui.vertical(|ui| {
                    ui.set_width(full_w);
                    ui.add_space(4.0);
                    changed |= ui.checkbox(&mut self.settings.online_lyrics, "Auto-fetch lyrics online (LRCLIB)").changed();
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label("Font size");
                        changed |= beats_slider(ui, &mut self.settings.lyrics_size, 16.0..=38.0, 220.0).changed();
                        ui.label(RichText::new(format!("{:.0} px", self.settings.lyrics_size)).monospace().small().color(TEXT_SECONDARY));
                    });
                    ui.horizontal(|ui| {
                        ui.label("Sync offset");
                        changed |= beats_slider(ui, &mut self.settings.lyrics_offset, -5.0..=5.0, 220.0).changed();
                        ui.label(RichText::new(format!("{:+.1} s", self.settings.lyrics_offset)).monospace().small().color(TEXT_SECONDARY));
                    });
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label("Save mode:");
                        for (k, lbl) in [("lrc", ".lrc Sidecar"), ("embed", "Embed in File"), ("cache", "Cache Only")] {
                            if chip_button(ui, lbl, self.settings.lyrics_batch_mode == k).clicked() {
                                self.settings.lyrics_batch_mode = k.into();
                                changed = true;
                            }
                        }
                    });
                    ui.add_space(12.0);
                    if let Some((done, total, found, ref cur)) = self.batch_progress {
                        ui.label(RichText::new(format!("Fetching {done}/{total} ({found} found) — {cur}")).small().color(TEXT_SECONDARY));
                        if pill_button(ui, "Cancel Batch Fetch", false).clicked() {
                            self.lyrics_batch.cancel();
                        }
                    } else if pill_button(ui, "Fetch All Lyrics for Library", true).clicked() {
                        let all = self.lib.all_tracks("artist");
                        if !all.is_empty() {
                            self.batch_progress = Some((0, all.len(), 0, "Starting…".into()));
                            self.was_scanner_paused = true;
                            self.scanner.set_paused(true);
                            self.scanner.cancel();
                        }
                        self.lyrics_batch.start(all, self.settings.lyrics_batch_mode.clone(), true);
                    }
                });
            }
            SettingsTab::Streaming => {
                ui.vertical(|ui| {
                    ui.set_width(full_w);
                    ui.add_space(4.0);
                    let ytdlp_ok = self.cached_ytdlp.clone();
                    let ffmpeg_ok = self.cached_ffmpeg.clone();
                    let js_ok = self.cached_js_runtime.clone();
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("yt-dlp:").monospace().color(TEXT_SECONDARY));
                        ui.add(
                            egui::Label::new(
                                RichText::new(ytdlp_ok.as_deref().unwrap_or("Not installed"))
                                    .monospace()
                                    .color(if ytdlp_ok.is_some() { ACCENT_WHITE } else { ACCENT_RED }),
                            )
                            .wrap(),
                        );
                        if ytdlp_ok.is_none() {
                            let lbl = if self.ytdlp_downloading { "Downloading…" } else { "Download yt-dlp (Official)" };
                            if pill_button(ui, lbl, true).clicked() && !self.ytdlp_downloading {
                                self.ytdlp_downloading = true;
                                let tx = self.bg_tx.clone();
                                self.toast("Downloading official yt-dlp.exe…");
                                thread::spawn(move || {
                                    let _ = tx.send(BgResult::YtDlpInstall(download_ytdlp_binary()));
                                });
                            }
                            if chip_button(ui, "Official Source", false).clicked() {
                                let _ = open::that(YTDLP_OFFICIAL_URL);
                            }
                        } else {
                            let lbl = if self.ytdlp_downloading { "Updating…" } else { "Update yt-dlp" };
                            if chip_button(ui, lbl, false).clicked() && !self.ytdlp_downloading {
                                self.ytdlp_downloading = true;
                                let tx = self.bg_tx.clone();
                                self.toast("Updating yt-dlp.exe to latest release…");
                                thread::spawn(move || {
                                    let _ = tx.send(BgResult::YtDlpInstall(download_ytdlp_binary()));
                                });
                            }
                        }
                    });
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("ffmpeg:").monospace().color(TEXT_SECONDARY));
                        ui.add(
                            egui::Label::new(
                                RichText::new(ffmpeg_ok.as_deref().unwrap_or("Not installed"))
                                    .monospace()
                                    .color(if ffmpeg_ok.is_some() { ACCENT_WHITE } else { ACCENT_RED }),
                            )
                            .wrap(),
                        );
                        if ffmpeg_ok.is_none() {
                            let lbl = if self.ffmpeg_downloading { "Downloading…" } else { "Download FFmpeg (Official)" };
                            if pill_button(ui, lbl, true).clicked() && !self.ffmpeg_downloading {
                                self.ffmpeg_downloading = true;
                                let tx = self.bg_tx.clone();
                                self.toast("Downloading official FFmpeg essentials…");
                                thread::spawn(move || {
                                    let _ = tx.send(BgResult::FfmpegInstall(download_ffmpeg_binary()));
                                });
                            }
                            if chip_button(ui, "Official Source", false).clicked() {
                                let _ = open::that(FFMPEG_OFFICIAL_URL);
                            }
                        }
                    });
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("js runtime:").monospace().color(TEXT_SECONDARY));
                        let js_text = js_ok
                            .as_ref()
                            .map(|(rt, p)| format!("{rt} ({p})"))
                            .unwrap_or_else(|| "Not installed (recommended for YouTube)".to_string());
                        ui.add(
                            egui::Label::new(
                                RichText::new(js_text)
                                    .monospace()
                                    .color(if js_ok.is_some() { ACCENT_WHITE } else { ACCENT_RED }),
                            )
                            .wrap(),
                        );
                        if js_ok.is_none() {
                            let lbl = if self.deno_downloading { "Downloading…" } else { "Download Deno (Official)" };
                            if pill_button(ui, lbl, true).clicked() && !self.deno_downloading {
                                self.deno_downloading = true;
                                let tx = self.bg_tx.clone();
                                self.toast("Downloading official Deno runtime…");
                                thread::spawn(move || {
                                    let _ = tx.send(BgResult::DenoInstall(download_deno_binary()));
                                });
                            }
                            if chip_button(ui, "Official Source", false).clicked() {
                                let _ = open::that(DENO_OFFICIAL_URL);
                            }
                        }
                    });
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new("Note: YouTube streaming uses yt-dlp + FFmpeg + a JS runtime (Deno, Node.js, QuickJS, or Bun — auto-detected from PATH or the Beats folder). Local playback uses built-in Symphonia decoders and requires no external tools.")
                            .small()
                            .color(TEXT_SECONDARY),
                    );
                    ui.add_space(10.0);
                    ui.label(RichText::new("DOWNLOAD LOCATION").monospace().small().color(TEXT_SECONDARY));
                    ui.add_space(4.0);
                    let dl_dir = self.settings.resolved_download_dir();
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(dl_dir.to_string_lossy().to_string())
                                .monospace()
                                .small()
                                .color(ACCENT_WHITE),
                        );
                    });
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if pill_button(ui, "Choose Folder…", true).clicked() {
                            if let Some(dir) = rfd::FileDialog::new().set_directory(&dl_dir).pick_folder() {
                                self.settings.download_dir = dir.to_string_lossy().to_string();
                                changed = true;
                                self.toast("Download folder updated");
                            }
                        }
                        if pill_button(ui, "Open Folder", false).clicked() {
                            let _ = open::that(&dl_dir);
                        }
                        if !self.settings.download_dir.is_empty() && pill_button(ui, "Reset Default", false).clicked() {
                            self.settings.download_dir.clear();
                            changed = true;
                            self.toast(r"Download folder reset to Music\Beats Downloads");
                        }
                    });
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        ui.label("Download format:");
                        for fmt in ["m4a", "mp3", "opus", "flac", "native"] {
                            if chip_button(ui, &fmt.to_uppercase(), self.settings.download_format == fmt).clicked() {
                                self.settings.download_format = fmt.into();
                                changed = true;
                            }
                        }
                    });
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label("Browser cookies:");
                        for ck in ["none", "chrome", "edge", "firefox", "brave"] {
                            if chip_button(ui, ck, self.settings.ytdlp_cookies == ck).clicked() {
                                self.settings.ytdlp_cookies = ck.into();
                                changed = true;
                            }
                        }
                    });
                    ui.add_space(6.0);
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
                ui.vertical(|ui| {
                    ui.set_width(full_w);
                    ui.add_space(4.0);
                    egui::Grid::new("shortcuts_grid").num_columns(2).spacing([28.0, 6.0]).show(ui, |ui| {
                        for (k, desc) in [
                            ("Space", "Play / Pause"),
                            ("Ctrl + ← / →", "Previous / Next track"),
                            ("← / →  (Shift)", "Seek ±5s (±30s)"),
                            ("Ctrl + Up / Down", "Volume up / down"),
                            ("M", "Mute / Unmute"),
                            ("Ctrl + S / R", "Toggle Shuffle / Cycle Repeat"),
                            ("Ctrl + K", "Global Search"),
                            ("Ctrl + Q", "Toggle Queue drawer"),
                            ("Ctrl + L", "Toggle Lyrics in Now Playing"),
                            ("Ctrl + D", "Toggle Favorite"),
                            ("Ctrl + E", "Open Tag Editor for current track"),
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
            }
            ui.add_space(16.0);
        });

        if changed {
            self.settings_dirty_at = Some(Instant::now());
            self.player.sync_settings(&self.settings);
        }
    }

    fn show_about(&mut self, ui: &mut Ui) {
        const LICENSE_TEXT: &str = include_str!("../../LICENSE");
        let upd_status = crate::platform::updater::current_status();
        ScrollArea::vertical().id_salt("about_scroll").auto_shrink([false, false]).show(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(16.0);
                if let Some(ref tex) = self.logo_tex {
                    ui.add(egui::Image::new(tex).max_size(vec2(84.0, 84.0)).rounding(18.0));
                }
                ui.add_space(10.0);
                ui.label(RichText::new(APP_NAME).size(26.0).strong().color(ACCENT_WHITE));
                ui.label(RichText::new(format!("v{APP_VERSION}")).color(TEXT_SECONDARY));
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    let avail = ui.available_width();
                    let row_w = 340.0_f32.min(avail);
                    ui.add_space(((avail - row_w) * 0.5).max(0.0));
                    if pill_button(ui, "Open GitHub Repository", false).clicked() {
                        let _ = open::that(APP_REPO);
                    }
                    ui.add_space(8.0);
                    match &upd_status {
                        crate::platform::updater::UpdateStatus::ReadyToRestart(ver) => {
                            if pill_button(ui, &format!("Restart to Apply {ver}"), true).clicked() {
                                self.settings.save();
                                if let Err(e) = crate::platform::updater::restart_into_updated_app() {
                                    self.toast(e);
                                }
                            }
                        }
                        crate::platform::updater::UpdateStatus::InstallerReady { version, path } => {
                            if pill_button(ui, &format!("Install Update {version}"), true).clicked() {
                                self.settings.save();
                                if let Err(e) = crate::platform::updater::launch_installer_and_exit(path) {
                                    self.toast(e);
                                }
                            }
                        }
                        crate::platform::updater::UpdateStatus::Checking => {
                            ui.label(RichText::new("Checking for updates...").small().color(TEXT_SECONDARY));
                        }
                        crate::platform::updater::UpdateStatus::Downloading(ver) => {
                            ui.label(RichText::new(format!("Downloading {ver}...")).small().color(ACCENT_GREEN));
                        }
                        _ => {
                            if pill_button(ui, "Check for Updates", false).clicked() {
                                crate::platform::updater::trigger_manual_check();
                            }
                        }
                    }
                });
                match &upd_status {
                    crate::platform::updater::UpdateStatus::UpToDate => {
                        ui.add_space(6.0);
                        ui.label(RichText::new(format!("You are on the latest version (v{APP_VERSION}).")).small().color(ACCENT_GREEN));
                    }
                    crate::platform::updater::UpdateStatus::Failed(err) => {
                        ui.add_space(6.0);
                        if is_offline_error(err) {
                            ui.horizontal(|ui| {
                                paint_offline_icon(ui, 13.5, ACCENT_RED);
                                ui.label(RichText::new(OFFLINE_MSG).small().color(ACCENT_RED));
                            });
                        } else {
                            ui.label(RichText::new(format!("Update check failed: {err}")).small().color(TEXT_MUTED));
                        }
                    }
                    _ => {}
                }
            });

            ui.add_space(18.0);
            card_frame().show(ui, |ui| {
                ui.set_width(ui.available_width());
                paint_nothing_text(ui, "LEGAL & LICENSING", 13.0, ACCENT_WHITE);
                ui.add_space(12.0);

                for (idx, (heading, body)) in [
                    (
                        "SOFTWARE LICENSE",
                        "MIT License — free and open-source software distributed without warranty.",
                    ),
                    (
                        "AUDIO & UI ENGINE",
                        "Native Rust audio and interface stack powered by Symphonia, Rodio, CPAL, Lofty, RustFFT, SQLite, and egui/eframe.",
                    ),
                    (
                        "EXTERNAL MEDIA TOOLS",
                        "Beats does not bundle or redistribute yt-dlp or FFmpeg. Optional streaming, format conversion, and offline downloads use binaries installed independently from their official sources.",
                    ),
                    (
                        "PRIVACY & STORAGE",
                        "All library databases, playback history, lyrics caches, and preferences remain strictly local on your device. No telemetry or analytics are collected.",
                    ),
                ]
                .iter()
                .enumerate()
                {
                    if idx > 0 {
                        ui.add_space(10.0);
                    }
                    ui.label(RichText::new(*heading).monospace().small().strong().color(ACCENT_WHITE));
                    ui.add_space(2.0);
                    ui.add(egui::Label::new(RichText::new(*body).small().color(TEXT_SECONDARY)).wrap());
                }
            });

            ui.add_space(14.0);
            card_frame().show(ui, |ui| {
                ui.set_width(ui.available_width());
                paint_nothing_text(ui, "MIT LICENSE", 12.0, ACCENT_WHITE);
                ui.add_space(8.0);
                let license_body = LICENSE_TEXT
                    .trim()
                    .strip_prefix("MIT License")
                    .map(str::trim_start)
                    .unwrap_or_else(|| LICENSE_TEXT.trim());
                ui.add(
                    egui::Label::new(
                        RichText::new(license_body)
                            .monospace()
                            .size(11.0)
                            .color(TEXT_SECONDARY),
                    )
                    .wrap(),
                );
            });
        });
    }
}

impl eframe::App for BeatsApp {
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        if !self.update_notified {
            match crate::platform::updater::current_status() {
                crate::platform::updater::UpdateStatus::ReadyToRestart(ver) => {
                    self.update_notified = true;
                    self.toast(format!("Beats {ver} downloaded — open About to restart & apply"));
                }
                crate::platform::updater::UpdateStatus::InstallerReady { version, .. } => {
                    self.update_notified = true;
                    self.toast(format!("Beats {version} ready — open About to install update"));
                }
                _ => {}
            }
        }
        if !self.dwm_applied && apply_dark_rounded_frame() {
            self.dwm_applied = true;
        }

        self.poll_background(ctx);
        if let Some((window, np)) = self.pending_fs {
            if is_borderless_fullscreen() == window {
                self.pending_fs = None;
                if np && !self.fullscreen_np {
                    self.navigate(Page::NowPlaying);
                }
                self.window_fullscreen = window;
                self.fullscreen_np = np;
                self.lyrics_no_anim_frames = 2;
            }
        }
        self.handle_shortcuts(ctx);

        while let Ok((tid, url)) = self.smtc_cover_rx.try_recv() {
            if self.smtc_cover_track_id == Some(tid) {
                self.smtc_cover_url = url;
            }
        }
        if let Some(cur) = self.player.current.clone() {
            if self.last_saved_track_id != Some(cur.id) {
                self.last_saved_track_id = Some(cur.id);
                self.player.save_session(&mut self.settings);
                self.last_session_save = Instant::now();
            }
            let smtc_track_changed = self.smtc_cover_track_id != Some(cur.id);
            let smtc_retry_remote = !smtc_track_changed
                && self.smtc_cover_url.is_none()
                && cur.source != "local"
                && self.player.engine.state == PlaybackState::Playing
                && self
                    .smtc_cover_retry_after
                    .is_some_and(|until| Instant::now() >= until);
            if smtc_track_changed || smtc_retry_remote {
                self.smtc_cover_track_id = Some(cur.id);
                if smtc_track_changed {
                    self.smtc_cover_url = None;
                    if matches!(self.page, Page::Home) || matches!(self.page, Page::Smart(ref k) if k == "recent_played") {
                        self.refresh_page_data();
                    }
                }
                self.smtc_cover_retry_after = if cur.source != "local" {
                    Some(Instant::now() + Duration::from_secs(20))
                } else {
                    None
                };
                let track_clone = cur;
                let names = self.settings.folder_art_names.clone();
                let tx = self.smtc_cover_tx.clone();
                let ctx_wake = ctx.clone();
                std::thread::spawn(move || {
                    let url = export_smtc_cover(&track_clone, &names);
                    let _ = tx.send((track_clone.id, url));
                    ctx_wake.request_repaint();
                });
            }
        } else if self.smtc_cover_track_id.is_some() {
            self.smtc_cover_track_id = None;
            self.smtc_cover_url = None;
            cleanup_smtc_covers();
        }

        let playing = self.player.engine.state == PlaybackState::Playing;
        let stopped = self.player.engine.state == PlaybackState::Stopped;
        {
            let cur = self.player.current.as_ref();
            self.platform.sync_playback(
                playing,
                stopped,
                cur.map(|t| t.title.as_str()),
                cur.map(|t| t.artist.as_str()),
                cur.map(|t| t.album.as_str()),
                self.smtc_cover_url.as_deref(),
                cur.map(|t| if t.duration > 0.1 { t.duration } else { self.player.engine.format.duration }),
                self.player.engine.position(),
            );
        }

        // Poll Tag Editor background workers even while minimized/occluded
        let modified_tag_ids = self.tag_editor.poll_background(ctx);
        let pause_scanner =
            self.tag_editor.busy || self.batch_progress.is_some() || self.downloader.active_count() > 0;
        if pause_scanner != self.was_scanner_paused {
            self.was_scanner_paused = pause_scanner;
            self.scanner.set_paused(pause_scanner);
            if pause_scanner {
                self.scanner.cancel();
            }
        }
        if !modified_tag_ids.is_empty() {
            for id in &modified_tag_ids {
                self.art.invalidate(*id);
            }
            if let Some(ref cur) = self.player.current {
                if modified_tag_ids.contains(&cur.id) {
                    self.player.current = self.lib.get_track(cur.id);
                }
            }
            self.refresh_caches();
        }
        // Low-RAM idle / minimized handling: release unused cover textures & trim Windows working set
        if playing && self.last_session_save.elapsed() >= Duration::from_secs(15) {
            self.player.save_session(&mut self.settings);
            self.last_session_save = Instant::now();
        }

        let (minimized, focused) = ctx.input(|i| {
            (
                i.viewport().minimized.unwrap_or(false),
                i.viewport().focused.unwrap_or(true),
            )
        });
        if focused {
            self.window_occluded = false;
        } else if minimized {
            self.window_occluded = true;
        } else if self.was_minimized || self.last_occlusion_check.elapsed() >= Duration::from_millis(250) {
            self.last_occlusion_check = Instant::now();
            self.window_occluded = is_window_occluded();
        }
        let hidden = minimized || self.window_occluded;
        if hidden {
            if !self.was_minimized {
                self.was_minimized = true;
                self.art.trim_to(self.player.current.as_ref().map(|t| t.id));
                self.shaped_text.clear();
                // Trim cold UI/GL pages whenever hidden; active audio buffers stay resident.
                trim_working_set();
            }
            let bg_ms = if self.player.is_sleep_fading() {
                60
            } else if playing || self.scanner.is_running() || self.downloader.active_count() > 0 {
                1000
            } else {
                2000
            };
            ctx.request_repaint_after(Duration::from_millis(bg_ms));
            return;
        } else if self.was_minimized {
            self.was_minimized = false;
            ctx.request_repaint();
        }

        // Flush debounced slider settings writes once movement settles (prevents per-frame C: writes).
        if let Some(dirty_at) = self.settings_dirty_at {
            if dirty_at.elapsed() >= Duration::from_millis(600) {
                self.settings_dirty_at = None;
                self.settings.save();
            }
        }

        // Update live 3-bar audio equalizer levels (non-blocking try_lock on audio ring).
        let target_bars = if playing {
            if let Ok(ring) = self.player.engine.analyzer.ring.try_lock() {
                ring.mini_eq_bars()
            } else {
                self.playing_bars
            }
        } else {
            [0.22, 0.34, 0.26]
        };
        for i in 0..3 {
            let alpha = if target_bars[i] > self.playing_bars[i] { 0.55 } else { 0.22 };
            self.playing_bars[i] += (target_bars[i] - self.playing_bars[i]) * alpha;
        }

        let is_stream_cur = self
            .player
            .current
            .as_ref()
            .is_some_and(|t| t.source != "local");
        let stream_buffering = self.player.engine.state == PlaybackState::Buffering && is_stream_cur;
        if stream_buffering {
            ctx.request_repaint_after(Duration::from_millis(33));
        } else if (playing && self.page == Page::NowPlaying && self.settings.np_analyzer)
            || self.scanner.is_running()
            || self.player.is_sleep_fading()
        {
            ctx.request_repaint_after(Duration::from_millis(50));
        } else if playing {
            ctx.request_repaint_after(Duration::from_millis(200));
        } else if !self.toasts.is_empty() || self.downloader.active_count() > 0 {
            ctx.request_repaint_after(Duration::from_millis(500));
        } else {
            ctx.request_repaint_after(Duration::from_millis(1500));
        }

        // Edge-to-edge pure AMOLED #000000 partitions separated by striking white lines.
        // Player bar is placed BEFORE side panels so it spans 100% left-to-right across the bottom.
        if !self.fullscreen_np {
            self.show_titlebar(ctx);
        } else {
            set_max_button_rect(0, 0, 0, 0);
        }
        self.show_player_bar(ctx);
        if !self.fullscreen_np {
            self.show_sidebar(ctx);
            self.show_queue_drawer(ctx);
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(BG_BLACK).inner_margin(egui::Margin {
                left: if self.fullscreen_np { 8.0 } else { 4.0 },
                right: if self.show_queue && !self.fullscreen_np { 4.0 } else { 8.0 },
                top: 4.0,
                bottom: 8.0,
            }))
            .show(ctx, |ui| {
                panel_frame(22.0, 18.0).show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    // Smoothly cross-fade top ambient glow to match the currently playing song's cover art
                    let target = self
                        .player
                        .current
                        .as_ref()
                        .and_then(|t| self.art.accent_color(t.id))
                        .unwrap_or(AMBIENT_GLOW_TOP);
                    let tr = [target.r() as f32, target.g() as f32, target.b() as f32];
                    let mut transitioning = false;
                    for i in 0..3 {
                        let diff = tr[i] - self.ambient_color[i];
                        if diff.abs() > 0.6 {
                            self.ambient_color[i] += diff * 0.12;
                            transitioning = true;
                        } else {
                            self.ambient_color[i] = tr[i];
                        }
                    }
                    if transitioning {
                        ctx.request_repaint_after(Duration::from_millis(33));
                    }
                    let cur_glow = Color32::from_rgb(
                        self.ambient_color[0].clamp(0.0, 255.0) as u8,
                        self.ambient_color[1].clamp(0.0, 255.0) as u8,
                        self.ambient_color[2].clamp(0.0, 255.0) as u8,
                    );
                    paint_panel_crossfade(
                        ui,
                        ui.max_rect().expand2(vec2(22.0, 18.0)),
                        cur_glow,
                        SURFACE_PANEL,
                    );
                    let page = self.page.clone();
                    match page {
                        Page::Home => self.show_home(ui),
                        Page::Songs => {
                            let prev_gen = self.cache_gen;
                            let list = std::mem::take(&mut self.track_cache);
                            self.show_track_table(ui, ctx, "Songs", &format!("{} tracks", list.len()), &list, None);
                            if self.cache_gen == prev_gen {
                                self.track_cache = list;
                            }
                        }
                        Page::Albums => {
                            paint_nothing_text(ui, "Albums", 18.0, ACCENT_WHITE);
                            ui.add_space(14.0);
                            let albums = std::mem::take(&mut self.albums_cache);
                            let mut open_album = None;
                            let mut edit_album = None;
                            let avail = (ui.available_width() - 16.0).max(160.0);
                            let gap = 18.0_f32;
                            let cols = ((avail + gap) / (168.0 + gap)).floor().max(2.0) as usize;
                            let tile_w = ((avail - gap * (cols as f32 - 1.0)) / cols as f32).floor().max(120.0);
                            let row_h = tile_w + 54.0 + 18.0;
                            let num_rows = (albums.len() + cols - 1) / cols;
                            ScrollArea::vertical()
                                .id_salt("albums_grid_scroll")
                                .auto_shrink([false, false])
                                .show_rows(ui, row_h, num_rows, |ui, row_range| {
                                    for row_idx in row_range {
                                        let start = row_idx * cols;
                                        let end = (start + cols).min(albums.len());
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing = vec2(gap, 0.0);
                                            for a in &albums[start..end] {
                                                let tex = self
                                                    .sample_tracks
                                                    .get(&a.sample_track_id)
                                                    .and_then(|t| self.art.get(t, &self.settings.folder_art_names));
                                                ui.allocate_ui_with_layout(
                                                    vec2(tile_w, tile_w + 54.0),
                                                    Layout::top_down(Align::Min),
                                                    |ui| {
                                                        ui.set_width(tile_w);
                                                        ui.spacing_mut().item_spacing.y = 3.0;
                                                        let art_r = paint_frameless_art(ui, tile_w, tex, 8.0);
                                                        if art_r.clicked() {
                                                            open_album = Some((a.album.clone(), a.album_artist.clone()));
                                                        }
                                                        ui.add_space(4.0);
                                                        let title_r = ui.add(
                                                            egui::Label::new(
                                                                RichText::new(&a.album).strong().size(13.0).color(TEXT_PRIMARY),
                                                            )
                                                            .sense(Sense::click())
                                                            .truncate(),
                                                        );
                                                        let sub = format!(
                                                            "{} · {} track{}",
                                                            a.album_artist,
                                                            a.track_count,
                                                            if a.track_count == 1 { "" } else { "s" }
                                                        );
                                                        let sub_r = ui.add(
                                                            egui::Label::new(
                                                                RichText::new(sub).small().color(TEXT_SECONDARY),
                                                            )
                                                            .sense(Sense::click())
                                                            .truncate(),
                                                        );
                                                        if title_r.clicked() || sub_r.clicked() {
                                                            open_album = Some((a.album.clone(), a.album_artist.clone()));
                                                        }
                                                        for r in [&art_r, &title_r, &sub_r] {
                                                            r.context_menu(|ui| {
                                                                if ui.button("Edit tags…").clicked() {
                                                                    edit_album = Some((a.album.clone(), a.album_artist.clone()));
                                                                    ui.close_menu();
                                                                }
                                                            });
                                                        }
                                                    },
                                                );
                                            }
                                        });
                                        ui.add_space(18.0);
                                    }
                                });
                            self.albums_cache = albums;
                            if let Some((album, album_artist)) = edit_album {
                                let trs = self.lib.album_tracks(&album, &album_artist);
                                self.open_tag_editor(trs, ctx);
                            }
                            if let Some((album, album_artist)) = open_album {
                                self.navigate(Page::AlbumDetail { album, album_artist });
                            }
                        }
                        Page::AlbumDetail { album, album_artist } => {
                            let prev_gen = self.cache_gen;
                            let list = std::mem::take(&mut self.track_cache);
                            self.show_track_table(ui, ctx, &album, &album_artist, &list, None);
                            if self.cache_gen == prev_gen {
                                self.track_cache = list;
                            }
                        }
                        Page::Artists => {
                            paint_nothing_text(ui, "Artists", 18.0, ACCENT_WHITE);
                            ui.add_space(14.0);
                            let artists = std::mem::take(&mut self.artists_cache);
                            let mut open_artist = None;
                            let mut edit_artist = None;
                            let avail = (ui.available_width() - 16.0).max(160.0);
                            let gap = 20.0_f32;
                            let cols = ((avail + gap) / (156.0 + gap)).floor().max(2.0) as usize;
                            let tile_w = ((avail - gap * (cols as f32 - 1.0)) / cols as f32).floor().max(116.0);
                            let row_h = tile_w + 52.0 + 18.0;
                            let num_rows = (artists.len() + cols - 1) / cols;
                            ScrollArea::vertical()
                                .id_salt("artists_grid_scroll")
                                .auto_shrink([false, false])
                                .show_rows(ui, row_h, num_rows, |ui, row_range| {
                                    for row_idx in row_range {
                                        let start = row_idx * cols;
                                        let end = (start + cols).min(artists.len());
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing = vec2(gap, 0.0);
                                            for a in &artists[start..end] {
                                                let tex = self
                                                    .sample_tracks
                                                    .get(&a.sample_track_id)
                                                    .and_then(|t| self.art.get(t, &self.settings.folder_art_names));
                                                ui.allocate_ui_with_layout(
                                                    vec2(tile_w, tile_w + 52.0),
                                                    Layout::top_down(Align::Center),
                                                    |ui| {
                                                        ui.set_width(tile_w);
                                                        ui.spacing_mut().item_spacing.y = 3.0;
                                                        let art_r = paint_frameless_art(ui, tile_w, tex, tile_w * 0.5);
                                                        if art_r.clicked() {
                                                            open_artist = Some(a.name.clone());
                                                        }
                                                        ui.add_space(5.0);
                                                        let name_r = ui.add(
                                                            egui::Label::new(
                                                                RichText::new(&a.name).strong().size(13.0).color(TEXT_PRIMARY),
                                                            )
                                                            .sense(Sense::click())
                                                            .truncate(),
                                                        );
                                                        let stats_r = ui.add(
                                                            egui::Label::new(
                                                                RichText::new(format!("{} albums · {} tracks", a.album_count, a.track_count))
                                                                    .small()
                                                                    .color(TEXT_SECONDARY),
                                                            )
                                                            .sense(Sense::click())
                                                            .truncate(),
                                                        );
                                                        if name_r.clicked() || stats_r.clicked() {
                                                            open_artist = Some(a.name.clone());
                                                        }
                                                        for r in [&art_r, &name_r, &stats_r] {
                                                            r.context_menu(|ui| {
                                                                if ui.button("Edit tags…").clicked() {
                                                                    edit_artist = Some(a.name.clone());
                                                                    ui.close_menu();
                                                                }
                                                            });
                                                        }
                                                    },
                                                );
                                            }
                                        });
                                        ui.add_space(18.0);
                                    }
                                });
                            self.artists_cache = artists;
                            if let Some(name) = edit_artist {
                                let trs = self.lib.artist_tracks(&name);
                                self.open_tag_editor(trs, ctx);
                            }
                            if let Some(name) = open_artist {
                                self.navigate(Page::ArtistDetail { name });
                            }
                        }
                        Page::ArtistDetail { name } => {
                            let prev_gen = self.cache_gen;
                            let list = std::mem::take(&mut self.track_cache);
                            self.show_track_table(ui, ctx, &name, &format!("{} tracks", list.len()), &list, None);
                            if self.cache_gen == prev_gen {
                                self.track_cache = list;
                            }
                        }
                        Page::Genres => {
                            paint_nothing_text(ui, "Genres", 18.0, ACCENT_WHITE);
                            ui.add_space(10.0);
                            let genres = self.genres_cache.clone();
                            let mut open_g = None;
                            let mut edit_g = None;
                            ui.horizontal_wrapped(|ui| {
                                for g in &genres {
                                    let resp = pill_button(ui, &format!("{} ({})", g.name, g.track_count), false);
                                    if resp.clicked() {
                                        open_g = Some(g.name.clone());
                                    }
                                    resp.context_menu(|ui| {
                                        if ui.button("Edit tags…").clicked() {
                                            edit_g = Some(g.name.clone());
                                            ui.close_menu();
                                        }
                                    });
                                }
                            });
                            if let Some(name) = edit_g {
                                let trs = self.lib.genre_tracks(&name);
                                self.open_tag_editor(trs, ctx);
                            }
                            if let Some(name) = open_g {
                                self.navigate(Page::GenreDetail { name });
                            }
                        }
                        Page::GenreDetail { name } => {
                            let prev_gen = self.cache_gen;
                            let list = std::mem::take(&mut self.track_cache);
                            self.show_track_table(ui, ctx, &name, &format!("{} tracks", list.len()), &list, None);
                            if self.cache_gen == prev_gen {
                                self.track_cache = list;
                            }
                        }
                        Page::Folders => {
                            let mut folder_act: Option<&str> = None;
                            if ui.available_width() >= 340.0 {
                                ui.horizontal(|ui| {
                                    paint_nothing_text(ui, "Folders", 18.0, ACCENT_WHITE);
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if pill_button(ui, "+ Add Folder", true).clicked() {
                                            folder_act = Some("add");
                                        }
                                        if pill_button(ui, "Rescan All", false).clicked() {
                                            folder_act = Some("rescan");
                                        }
                                    });
                                });
                            } else {
                                paint_nothing_text(ui, "Folders", 18.0, ACCENT_WHITE);
                                ui.add_space(6.0);
                                ui.horizontal_wrapped(|ui| {
                                    if pill_button(ui, "+ Add Folder", true).clicked() {
                                        folder_act = Some("add");
                                    }
                                    if pill_button(ui, "Rescan All", false).clicked() {
                                        folder_act = Some("rescan");
                                    }
                                });
                            }
                            match folder_act {
                                Some("add") => {
                                    if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                                        self.lib.add_folder(&dir.to_string_lossy());
                                        self.scanner.refresh_watch(self.settings.watch_folders);
                                        self.scanner.scan_all();
                                    }
                                }
                                Some("rescan") => self.scanner.scan_all(),
                                _ => {}
                            }
                            ui.add_space(12.0);
                            let mut edit_folder = None;
                            for (path, cnt) in self.lib.list_folders() {
                                let card_resp = card_frame()
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            let path_max_w = (ui.available_width() - 165.0).max(80.0);
                                            ui.vertical(|ui| {
                                                ui.set_max_width(path_max_w);
                                                ui.add(
                                                    egui::Label::new(
                                                        RichText::new(&path).strong().color(TEXT_PRIMARY),
                                                    )
                                                    .truncate(),
                                                );
                                                ui.label(RichText::new(format!("{cnt} tracks")).small().color(TEXT_SECONDARY));
                                            });
                                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                if chip_button(ui, "Remove", false).clicked() {
                                                    self.lib.remove_folder(&path);
                                                    self.scanner.refresh_watch(self.settings.watch_folders);
                                                    self.refresh_caches();
                                                }
                                                if cnt > 0 && chip_button(ui, "Edit Tags", false).clicked() {
                                                    edit_folder = Some(path.clone());
                                                }
                                            });
                                        });
                                    })
                                    .response
                                    .interact(Sense::click());
                                if cnt > 0 {
                                    card_resp.context_menu(|ui| {
                                        if ui.button("Edit tags…").clicked() {
                                            edit_folder = Some(path.clone());
                                            ui.close_menu();
                                        }
                                    });
                                }
                                ui.add_space(6.0);
                            }
                            if let Some(folder_path) = edit_folder {
                                let trs = self.lib.folder_tracks(&folder_path);
                                self.open_tag_editor(trs, ctx);
                            }
                        }
                        Page::Smart(kind) => {
                            let prev_gen = self.cache_gen;
                            let list = std::mem::take(&mut self.track_cache);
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
                            if self.cache_gen == prev_gen {
                                self.track_cache = list;
                            }
                        }
                        Page::Playlist(pid) => {
                            let prev_gen = self.cache_gen;
                            let list = std::mem::take(&mut self.track_cache);
                            let name = self
                                .playlists_cache
                                .iter()
                                .find(|p| p.id == pid)
                                .map(|p| p.name.clone())
                                .unwrap_or_else(|| "Playlist".into());
                            self.show_track_table(ui, ctx, &name, &format!("{} tracks", list.len()), &list, Some(pid));
                            if self.cache_gen == prev_gen {
                                self.track_cache = list;
                            }
                        }
                        Page::Search => {
                            let prev_gen = self.cache_gen;
                            let list = std::mem::take(&mut self.track_cache);
                            let sub = format!("Results for '{}'", self.global_search.trim());
                            self.show_track_table(ui, ctx, "Search", &sub, &list, None);
                            if self.cache_gen == prev_gen {
                                self.track_cache = list;
                            }
                        }
                        Page::Stream { service } => self.show_stream_page(ui, &service),
                        Page::NowPlaying => self.show_now_playing(ui),
                        Page::Settings(tab) => self.show_settings(ui, tab),
                        Page::About => self.show_about(ui),
                    }
                });
            });

        if let Some((saved_lyr, provider)) =
            self.lyrics_search
                .show(ctx, &self.settings.lyrics_batch_mode, &mut self.shaped_text)
        {
            self.current_lyrics = Lyrics::from_text(&saved_lyr, &provider);
            self.toast(&format!("Lyrics saved ({provider})"));
        }
        self.tag_editor.show(ctx, &self.lib, &self.settings.folder_art_names);

        // Unified non-overlapping AMOLED notification stack (identical borders, wrapping & vertical spacing)
        let now = Instant::now();
        self.toasts.retain(|(_, until)| *until > now);
        let active_dl = self.downloader.active_count();
        if !self.toasts.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
        if active_dl > 0 || !self.toasts.is_empty() {
            let max_toast_w = (ctx.screen_rect().width() - 48.0).clamp(240.0, 480.0);
            let active_toasts: Vec<String> = self.toasts.iter().map(|(m, _)| m.clone()).collect();
            egui::Area::new(egui::Id::new("beats_notifications"))
                .order(egui::Order::Foreground)
                .anchor(egui::Align2::RIGHT_BOTTOM, vec2(-18.0, -108.0))
                .show(ctx, |ui| {
                    ui.with_layout(Layout::top_down(Align::Max), |ui| {
                        ui.spacing_mut().item_spacing.y = 8.0;
                        let toast_font = egui::TextStyle::Small.resolve(ui.style());
                        let dl_font = egui::FontId::monospace(toast_font.size);
                        let pad_x = 14.0_f32;
                        let pad_y = 8.0_f32;
                        let gap = 8.0_f32;

                        for msg in active_toasts {
                            let is_offline = msg == OFFLINE_MSG;
                            let is_err = is_offline
                                || msg.starts_with("Download failed")
                                || msg.starts_with("Playback error")
                                || msg.starts_with("Sync failed")
                                || msg.contains("failed:");
                            let border_col = if is_err { ACCENT_RED } else { ACCENT_GREEN };
                            let icon_w = if is_offline { 16.0_f32 } else { 8.0_f32 };
                            let text_max_w = (max_toast_w - pad_x * 2.0 - icon_w - gap).max(120.0);
                            let galley = ui.painter().layout(msg, toast_font.clone(), ACCENT_WHITE, text_max_w);
                            let g_size = galley.size();
                            let pill_w = (pad_x * 2.0 + icon_w + gap + g_size.x).ceil();
                            let pill_h = (g_size.y.max(16.0) + pad_y * 2.0).ceil();
                            let (pill_rect, _) = ui.allocate_exact_size(vec2(pill_w, pill_h), Sense::hover());
                            ui.painter().rect(
                                pill_rect,
                                Rounding::same(14.0),
                                BG_BLACK,
                                Stroke::new(1.0_f32, border_col),
                            );
                            let cy = pill_rect.center().y;
                            let icon_left = pill_rect.left() + pad_x;
                            if is_offline {
                                let ic_rect = Rect::from_center_size(pos2(icon_left + 8.0, cy), vec2(16.0, 16.0));
                                ui.allocate_new_ui(egui::UiBuilder::new().max_rect(ic_rect), |ui| {
                                    paint_offline_icon(ui, 16.0, ACCENT_RED);
                                });
                            } else {
                                ui.painter().circle_filled(pos2(icon_left + 4.0, cy), 3.8, border_col);
                            }
                            let text_pos = pos2(icon_left + icon_w + gap, cy - g_size.y * 0.5);
                            ui.painter().galley(text_pos, galley, ACCENT_WHITE);
                        }

                        if active_dl > 0 {
                            let label = match self.active_download_title {
                                Some(ref t) if active_dl > 1 => format!("{t}  (+{} queued)", active_dl - 1),
                                Some(ref t) => t.clone(),
                                None => format!("{active_dl} track(s) in queue"),
                            };
                            let dl_galley = ui.painter().layout_no_wrap(
                                "DOWNLOADING".to_string(),
                                dl_font,
                                ACCENT_GREEN,
                            );
                            let dl_size = dl_galley.size();
                            let dot_w = 8.0_f32;
                            let close_w = 16.0_f32;
                            let fixed_w = pad_x * 2.0 + dot_w + gap + dl_size.x + gap + gap + close_w;
                            let text_max_w = (max_toast_w - fixed_w).max(120.0);
                            let galley = ui.painter().layout(label, toast_font, ACCENT_WHITE, text_max_w);
                            let g_size = galley.size();
                            let pill_w = (fixed_w + g_size.x).ceil();
                            let pill_h = (g_size.y.max(18.0) + pad_y * 2.0).ceil();
                            let (pill_rect, _) = ui.allocate_exact_size(vec2(pill_w, pill_h), Sense::hover());
                            ui.painter().rect(
                                pill_rect,
                                Rounding::same(14.0),
                                BG_BLACK,
                                Stroke::new(1.0_f32, ACCENT_GREEN),
                            );
                            let cy = pill_rect.center().y;
                            let mut x = pill_rect.left() + pad_x;
                            ui.painter().circle_filled(pos2(x + 4.0, cy), 3.8, ACCENT_GREEN);
                            x += dot_w + gap;
                            ui.painter().galley(pos2(x, cy - dl_size.y * 0.5), dl_galley, ACCENT_GREEN);
                            x += dl_size.x + gap;
                            ui.painter().galley(pos2(x, cy - g_size.y * 0.5), galley, ACCENT_WHITE);
                            x += g_size.x + gap;
                            let close_rect = Rect::from_center_size(pos2(x + close_w * 0.5, cy), vec2(close_w, close_w));
                            let mut cancel_clicked = false;
                            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(close_rect), |ui| {
                                if close_button(ui, close_w)
                                    .on_hover_text("Cancel downloads")
                                    .clicked()
                                {
                                    cancel_clicked = true;
                                }
                            });
                            if cancel_clicked {
                                self.downloader.cancel_all();
                                self.active_download_title = None;
                                self.toast("Cancelled downloads");
                            }
                        }
                    });
                });
        }
        if self.lyrics_no_anim_frames > 0 {
            self.lyrics_no_anim_frames -= 1;
        }
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 1.0]
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.player.save_session(&mut self.settings);
        self.player.engine.shutdown();
        cleanup_smtc_covers();
    }
}

enum TrackMenuAction {
    PlayNow,
    PlayNext(i64),
    AddToQueue(i64),
    RemoveFromQueue,
    ToggleFavorite(i64),
    EditTags(Track),
    RevealInExplorer(String),
    DownloadOffline(Track),
    AddToPlaylist(i64, i64),
    RemoveFromPlaylist(i64, i64),
}

fn show_track_context_menu(
    ui: &mut Ui,
    t: &Track,
    playlists: &[Playlist],
    in_queue: bool,
    playlist_id: Option<i64>,
) -> Option<TrackMenuAction> {
    let mut action = None;
    if ui.button("Play now").clicked() {
        action = Some(TrackMenuAction::PlayNow);
        ui.close_menu();
    }
    if ui.button("Play next").clicked() {
        action = Some(TrackMenuAction::PlayNext(t.id));
        ui.close_menu();
    }
    if ui.button("Add to queue").clicked() {
        action = Some(TrackMenuAction::AddToQueue(t.id));
        ui.close_menu();
    }
    if in_queue && ui.button("Remove from queue").clicked() {
        action = Some(TrackMenuAction::RemoveFromQueue);
        ui.close_menu();
    }
    if let Some(pid) = playlist_id {
        if ui.button("Remove from playlist").clicked() {
            action = Some(TrackMenuAction::RemoveFromPlaylist(pid, t.id));
            ui.close_menu();
        }
    }
    if ui
        .button(if t.favorite {
            "Remove favorite"
        } else {
            "Add to favorites"
        })
        .clicked()
    {
        action = Some(TrackMenuAction::ToggleFavorite(t.id));
        ui.close_menu();
    }
    if t.source == "local" {
        if ui.button("Edit tags…").clicked() {
            action = Some(TrackMenuAction::EditTags(t.clone()));
            ui.close_menu();
        }
        if ui.button("Reveal in Explorer").clicked() {
            action = Some(TrackMenuAction::RevealInExplorer(t.path.clone()));
            ui.close_menu();
        }
    } else if ui.button("Download offline").clicked() {
        action = Some(TrackMenuAction::DownloadOffline(t.clone()));
        ui.close_menu();
    }
    if !playlists.is_empty() {
        ui.menu_button("Add to playlist", |ui| {
            for pl in playlists {
                if ui.button(&pl.name).clicked() {
                    action = Some(TrackMenuAction::AddToPlaylist(pl.id, t.id));
                    ui.close_menu();
                }
            }
        });
    }
    action
}
