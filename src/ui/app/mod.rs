//! Main Beats egui/eframe application shell and all views.

mod background;
mod chrome;
mod library_views;
mod now_playing;
mod queue;
mod settings;
mod stream;
mod update;

pub(super) use crate::audio::analyzer::SpectrumAnalyzer;
pub(super) use crate::audio::dsp::{EQ_LABELS, EQ_PRESETS};
pub(super) use crate::audio::engine::{list_output_devices, PlaybackState};
pub(super) use crate::config::{Settings, APP_NAME, APP_REPO, APP_VERSION};
pub(super) use crate::library::db::{AlbumSummary, ArtistSummary, GenreSummary, Library, Playlist, Track};
pub(super) use crate::library::downloader::{DownloadEvent, DownloadStatus, Downloader};
pub(super) use crate::library::lyrics::{load_lyrics_with_status, BatchLyricsEvent, Lyrics, LyricsBatchRunner};
pub(super) use crate::library::scanner::{ScanEvent, Scanner};
pub(super) use crate::library::streaming::{
    download_deno_binary, download_ffmpeg_binary, download_ytdlp_binary, fetch_link, ffmpeg_path,
    is_supported_link, js_runtime_path, search_youtube, ytdlp_path, ImportedCollection, StreamItem,
    DENO_OFFICIAL_URL, FFMPEG_OFFICIAL_URL, YTDLP_OFFICIAL_URL,
};
pub(super) use crate::platform::windows::{apply_dark_rounded_frame, is_borderless_fullscreen, is_window_maximized, is_window_occluded, local_hour, max_button_visual_state, minimize_window, restore_and_focus_window, set_borderless_fullscreen, set_max_button_rect, toggle_maximize_window, trim_working_set, PlatformBridge, PlatformEvent};
pub(super) use crate::player::{Player, SleepMode};
pub(super) use crate::ui::art::{cleanup_smtc_covers, export_smtc_cover, ArtCache};
pub(super) use crate::ui::lyrics_search::LyricsSearchState;
pub(super) use crate::ui::shaper::ShapedTextCache;
pub(super) use crate::ui::style::{
    apply_amoled_style, beats_slider, beats_toggle, beats_vslider, card_frame, chip_button, close_button,
    download_icon_button, paint_download_indicator,
    fmt_time, fullscreen_icon_button, header_action_button, home_circle_button, install_system_fallback_fonts,
    nav_arrow_button, new_playlist_plus_button, nothing_nav_button, paint_action_icon,
    paint_nothing_text, paint_panel_crossfade,
    action_icon_button, is_offline_error, paint_check_circle_icon, paint_edit_title_icon, paint_offline_icon, paint_playing_bars, paint_search_icon, paint_x_circle_icon,
    panel_frame, pill_button, play_pause_icon_button, OFFLINE_MSG,
    repeat_icon_button, shuffle_icon_button, sidebar_collapse_button, transport_icon_button,
    queue_icon_button, sleep_timer_icon_button, volume_icon_button, window_ctrl_button, ActionIcon, SidebarIcon, WindowCtrlKind, ACCENT_GREEN, ACCENT_GREEN_TITLE, ACCENT_RED, ACCENT_WHITE, AMBIENT_GLOW_TOP,
    BG_BLACK, BORDER_HAIRLINE, SURFACE_ACTIVE, SURFACE_CARD, SURFACE_HOVER, SURFACE_PANEL, SURFACE_PILL, SURFACE_PLAYING_ROW, SURFACE_PLAYING_ROW_HOVER,
    TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY,
};
pub(super) use crate::ui::tageditor::{OpenOutcome, TagEditorState};
pub(super) use crate::ui::visuals::{
    paint_eq_curve, paint_vinyl_hero, show_analyzer_card, show_lyrics_view,
};
pub(super) use egui::{
    pos2, vec2, Align, Color32, Context, Key, Layout, Pos2, Rect, RichText, Rounding, ScrollArea,
    Sense, Stroke, TextureHandle, TextureOptions, Ui, ViewportCommand,
};
pub(super) use std::collections::HashMap;
pub(super) use std::path::Path;
pub(super) use std::sync::mpsc::{self, Receiver, Sender};
pub(super) use std::sync::Arc;
pub(super) use std::thread;
pub(super) use std::time::{Duration, Instant};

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

pub(super) enum BgResult {
    LyricsLoaded(i64, Lyrics, bool),
    StreamSearch(Result<Vec<StreamItem>, String>),
    StreamImport(Result<ImportedCollection, String>),
    PlaylistSynced(i64, Result<ImportedCollection, String>),
    YtDlpInstall(Result<String, String>),
    FfmpegInstall(Result<String, String>),
    DenoInstall(Result<String, String>),
}

#[derive(Clone)]
pub(super) struct HomeStarterCard {
    title: String,
    subtitle: String,
    sample_track_id: Option<i64>,
    target: Page,
}

/// Paint a clean borderless rounded cover art thumbnail (or minimalist vinyl fallback).
pub(super) fn paint_cover_thumb(ui: &mut Ui, size: f32, tex: Option<&TextureHandle>, rounding: f32) -> egui::Response {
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
pub(super) fn paint_frameless_art(ui: &mut Ui, size: f32, tex: Option<&TextureHandle>, rounding: f32) -> egui::Response {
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
    rename_playlist_id: Option<i64>,
    rename_playlist_buf: String,
    rename_playlist_focus: bool,

    // Output devices list
    pub output_devices: Vec<String>,
    pub(super) last_dev_refresh: Instant,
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
    tag_edit_resume: Option<i64>,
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

        const SIDEBAR_ICONS_PNG: &[u8] = include_bytes!("../../../assets/sidebar_icons.png");
        let sidebar_icons_tex = image::load_from_memory(SIDEBAR_ICONS_PNG).ok().map(|im| {
            let rgba = im.to_rgba8();
            let (w, h) = rgba.dimensions();
            let cimg = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], rgba.as_raw());
            cc.egui_ctx
                .load_texture("beats_sidebar_icons", cimg, TextureOptions::LINEAR)
        });
        const ACTION_ICONS_PNG: &[u8] = include_bytes!("../../../assets/action_icons.png");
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
            rename_playlist_id: None,
            rename_playlist_buf: String::new(),
            rename_playlist_focus: false,
            output_devices: list_output_devices(),
            last_dev_refresh: Instant::now(),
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
            tag_edit_resume: None,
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
        self.rename_playlist_id = None;
        self.rename_playlist_buf.clear();
        self.rename_playlist_focus = false;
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

}

pub(super) enum TrackMenuAction {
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

pub(super) fn show_track_context_menu(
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
