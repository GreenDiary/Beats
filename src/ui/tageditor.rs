//! Batch Tag Editor in-window AMOLED modal: edit metadata, artwork (file/paste/iTunes), grouped
//! auto-number, smart title case, tags <-> filename, safe DB-synced rename, cancel & retry.
//!
//! Rendered as an in-window overlay instead of a secondary OS `winit` viewport so opening or
//! closing it in borderless fullscreen never triggers a Windows DWM titlebar or taskbar flash.
use crate::library::db::{Library, Track};
use crate::library::lyrics::{lrclib_fetch_result, save_lyrics};
use crate::library::tags::{
    fetch_itunes_artwork, filename_from_tags_bounded, find_folder_art, get_embedded_art,
    get_embedded_lyrics, normalize_cover_art, parse_from_filename, read_tags, write_tags, TagPatch,
};
use crate::ui::art::decode_square_thumb;
use crate::ui::style::{
    card_frame, close_button, is_offline_error, paint_offline_icon, pill_button, ACCENT_GREEN,
    ACCENT_RED, ACCENT_WHITE, BG_BLACK, BORDER_HAIRLINE, OFFLINE_MSG, SURFACE_CARD, TEXT_MUTED,
    TEXT_PRIMARY, TEXT_SECONDARY,
};
use egui::{Align2, Color32, Context, Order, Rounding, Sense, Stroke, TextureHandle, TextureOptions};
use std::cmp::Ordering as CmpOrdering;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::thread;

const LARGE_BATCH_THRESHOLD: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenOutcome {
    Opened,
    Empty,
    Busy,
    ConfirmDiscard,
}

#[derive(Default, Clone)]
struct FieldDirty {
    title: bool,
    artist: bool,
    albumartist: bool,
    album: bool,
    genre: bool,
    year: bool,
    track_num: bool,
    track_total: bool,
    disc_num: bool,
    disc_total: bool,
    composer: bool,
    comment: bool,
    lyrics: bool,
}

impl FieldDirty {
    fn any(&self) -> bool {
        self.title
            || self.artist
            || self.albumartist
            || self.album
            || self.genre
            || self.year
            || self.track_num
            || self.track_total
            || self.disc_num
            || self.disc_total
            || self.composer
            || self.comment
            || self.lyrics
    }
}

#[derive(Default, Clone)]
struct FieldMixed {
    artist: bool,
    albumartist: bool,
    album: bool,
    genre: bool,
    year: bool,
    track_total: bool,
    disc_num: bool,
    disc_total: bool,
    composer: bool,
    comment: bool,
}

#[derive(Clone)]
struct AutoNumberGroup {
    label: String,
    track_ids: Vec<i64>,
    file_names: Vec<String>,
    album_total: usize,
    existing_max: i32,
    is_partial: bool,
}

#[derive(Clone)]
enum PendingAction {
    Save,
    AutoNumber {
        groups: Vec<AutoNumberGroup>,
        continue_after_max: bool,
    },
    TagsFromFilename,
    TitleCaseTitles,
    RenameFiles,
    RemoveArt,
    DiscardAndOpen(Vec<Track>),
    CloseWithUnsaved,
}

#[derive(Clone)]
enum RetryableOp {
    Save {
        patch: TagPatch,
        lyrics_dirty: bool,
        lyrics_text: String,
    },
    AutoNumber {
        groups: Vec<AutoNumberGroup>,
        continue_after_max: bool,
    },
    TagsFromFilename,
    TitleCaseTitles,
    RenameFiles {
        pattern: String,
    },
}

enum AsyncMsg {
    Art(u64, Result<Vec<u8>, String>),
    Lyrics(u64, Result<Option<String>, String>),
    Progress(usize, usize, String),
    BatchDone {
        updated_tracks: Vec<Track>,
        modified_ids: Vec<i64>,
        failed_items: Vec<(Track, String)>,
        clear_dirty: bool,
        status: String,
        is_error: bool,
    },
}

pub struct TagEditorState {
    pub open: bool,
    pub tracks: Vec<Track>,
    pub title: String,
    pub artist: String,
    pub albumartist: String,
    pub album: String,
    pub genre: String,
    pub year: String,
    pub track_num: String,
    pub track_total: String,
    pub disc_num: String,
    pub disc_total: String,
    pub composer: String,
    pub comment: String,
    pub lyrics: String,
    pub rename_pattern: String,
    pub art_bytes: Option<Vec<u8>>,
    pub art_removed: bool,
    pub art_changed: bool,
    pub art_tex: Option<TextureHandle>,
    pub status: String,
    pub status_is_error: bool,
    pub busy: bool,
    pub fetching_art: bool,
    dirty: FieldDirty,
    mixed: FieldMixed,
    pending_confirm: Option<PendingAction>,
    failed_items: Vec<(Track, String)>,
    last_op: Option<RetryableOp>,
    cancel: Arc<AtomicBool>,
    session_id: u64,
    tx: Sender<AsyncMsg>,
    rx: Receiver<AsyncMsg>,
}

impl TagEditorState {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            open: false,
            tracks: Vec::new(),
            title: String::new(),
            artist: String::new(),
            albumartist: String::new(),
            album: String::new(),
            genre: String::new(),
            year: String::new(),
            track_num: String::new(),
            track_total: String::new(),
            disc_num: String::new(),
            disc_total: String::new(),
            composer: String::new(),
            comment: String::new(),
            lyrics: String::new(),
            rename_pattern: "%track% - %artist% - %title%".into(),
            art_bytes: None,
            art_removed: false,
            art_changed: false,
            art_tex: None,
            status: String::new(),
            status_is_error: false,
            busy: false,
            fetching_art: false,
            dirty: FieldDirty::default(),
            mixed: FieldMixed::default(),
            pending_confirm: None,
            failed_items: Vec::new(),
            last_op: None,
            cancel: Arc::new(AtomicBool::new(false)),
            session_id: 0,
            tx,
            rx,
        }
    }

    pub fn has_unsaved_edits(&self) -> bool {
        self.dirty.any() || self.art_changed
    }

    /// Opens the Tag Editor for the given tracks (filtering to editable local tracks only).
    pub fn open_for(&mut self, tracks: Vec<Track>, ctx: &Context) -> OpenOutcome {
        if self.busy {
            self.open = true;
            self.status = "Wait for or cancel the active batch before opening another selection".into();
            self.status_is_error = true;
            return OpenOutcome::Busy;
        }
        let local_tracks: Vec<Track> = tracks
            .into_iter()
            .filter(|t| t.source == "local")
            .collect();
        if local_tracks.is_empty() {
            return OpenOutcome::Empty;
        }
        if self.open && self.has_unsaved_edits() {
            self.pending_confirm = Some(PendingAction::DiscardAndOpen(local_tracks));
            return OpenOutcome::ConfirmDiscard;
        }
        self.load_tracks(local_tracks, ctx);
        OpenOutcome::Opened
    }

    fn load_tracks(&mut self, local_tracks: Vec<Track>, ctx: &Context) {
        self.session_id = self.session_id.wrapping_add(1);
        self.open = true;
        self.tracks = local_tracks;
        self.art_changed = false;
        self.art_removed = false;
        self.busy = false;
        self.fetching_art = false;
        self.dirty = FieldDirty::default();
        self.pending_confirm = None;
        self.failed_items.clear();
        self.last_op = None;
        self.cancel.store(false, Ordering::SeqCst);
        self.status.clear();
        self.status_is_error = false;
        self.populate_fields(ctx, true);
    }

    fn populate_fields(&mut self, ctx: &Context, force_all: bool) {
        let Some(first) = self.tracks.first() else {
            return;
        };
        let multi = self.tracks.len() > 1;
        let same_str = |f: fn(&Track) -> &str| -> (String, bool) {
            if !multi || self.tracks.iter().all(|t| f(t) == f(first)) {
                (f(first).to_string(), false)
            } else {
                (String::new(), true)
            }
        };
        let same_int = |f: fn(&Track) -> i32| -> (String, bool) {
            let v = f(first);
            if !multi || self.tracks.iter().all(|t| f(t) == v) {
                (if v > 0 { v.to_string() } else { String::new() }, false)
            } else {
                (String::new(), true)
            }
        };

        if force_all || !self.dirty.title {
            self.title = if multi {
                String::new()
            } else {
                first.title.clone()
            };
        }
        let (v, m) = same_str(|t| &t.artist);
        self.mixed.artist = m;
        if force_all || !self.dirty.artist {
            self.artist = v;
        }
        let (v, m) = same_str(|t| &t.albumartist);
        self.mixed.albumartist = m;
        if force_all || !self.dirty.albumartist {
            self.albumartist = v;
        }
        let (v, m) = same_str(|t| &t.album);
        self.mixed.album = m;
        if force_all || !self.dirty.album {
            self.album = v;
        }
        let (v, m) = same_str(|t| &t.genre);
        self.mixed.genre = m;
        if force_all || !self.dirty.genre {
            self.genre = v;
        }
        let (v, m) = same_str(|t| &t.composer);
        self.mixed.composer = m;
        if force_all || !self.dirty.composer {
            self.composer = v;
        }
        let (v, m) = same_str(|t| &t.comment);
        self.mixed.comment = m;
        if force_all || !self.dirty.comment {
            self.comment = v;
        }
        let (v, m) = same_int(|t| t.year);
        self.mixed.year = m;
        if force_all || !self.dirty.year {
            self.year = v;
        }
        if force_all || !self.dirty.track_num {
            self.track_num = if !multi && first.track > 0 {
                first.track.to_string()
            } else {
                String::new()
            };
        }
        let (v, m) = same_int(|t| t.tracktotal);
        self.mixed.track_total = m;
        if force_all || !self.dirty.track_total {
            self.track_total = v;
        }
        let (v, m) = same_int(|t| t.disc);
        self.mixed.disc_num = m;
        if force_all || !self.dirty.disc_num {
            self.disc_num = v;
        }
        let (v, m) = same_int(|t| t.disctotal);
        self.mixed.disc_total = m;
        if force_all || !self.dirty.disc_total {
            self.disc_total = v;
        }
        if force_all || !self.dirty.lyrics {
            self.lyrics = if !multi {
                get_embedded_lyrics(Path::new(&first.path)).unwrap_or_default()
            } else {
                String::new()
            };
        }
        if force_all || !self.art_changed {
            self.art_bytes = get_embedded_art(Path::new(&first.path));
            self.refresh_tex(ctx);
        }
    }

    fn refresh_tex(&mut self, ctx: &Context) {
        self.art_tex = self.art_bytes.as_deref().and_then(|b| {
            decode_square_thumb(b, 256)
                .map(|img| ctx.load_texture("tag_editor_art", img, TextureOptions::LINEAR))
        });
    }

    fn set_normalized_art(&mut self, raw: &[u8], ctx: &Context, ok_msg: &str) {
        match normalize_cover_art(raw) {
            Ok(jpeg) => {
                self.art_bytes = Some(jpeg);
                self.art_changed = true;
                self.art_removed = false;
                self.refresh_tex(ctx);
                self.status = ok_msg.into();
                self.status_is_error = false;
            }
            Err(e) => {
                self.status = format!("Invalid image: {e}");
                self.status_is_error = true;
            }
        }
    }

    /// Requests closing the Tag Editor modal safely (respecting active batches and unsaved edits).
    pub fn request_close(&mut self) {
        if self.busy {
            self.cancel.store(true, Ordering::SeqCst);
            self.status = "Cancelling current batch…".into();
            self.status_is_error = false;
        } else if self.has_unsaved_edits() {
            self.pending_confirm = Some(PendingAction::CloseWithUnsaved);
        } else {
            self.open = false;
        }
    }

    /// Drains background tag/artwork/lyrics worker messages even while the main window is hidden.
    /// Returns the IDs of any tracks modified this frame.
    pub fn poll_background(&mut self, ctx: &Context) -> Vec<i64> {
        let mut modified_ids: Vec<i64> = Vec::new();

        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                AsyncMsg::Art(sid, Ok(bytes)) if sid == self.session_id => {
                    self.fetching_art = false;
                    self.set_normalized_art(&bytes, ctx, "Fetched artwork from iTunes — click Save Tags");
                }
                AsyncMsg::Art(sid, Err(e)) if sid == self.session_id => {
                    self.fetching_art = false;
                    self.status = if is_offline_error(&e) {
                        OFFLINE_MSG.into()
                    } else {
                        format!("Artwork lookup failed: {e}")
                    };
                    self.status_is_error = true;
                }
                AsyncMsg::Lyrics(sid, Ok(Some(l))) if sid == self.session_id => {
                    self.lyrics = l;
                    self.dirty.lyrics = true;
                    self.status = "Fetched lyrics online — click Save Tags".into();
                    self.status_is_error = false;
                }
                AsyncMsg::Lyrics(sid, Ok(None)) if sid == self.session_id => {
                    self.status = "No lyrics found online (LRCLIB / Unison)".into();
                    self.status_is_error = true;
                }
                AsyncMsg::Lyrics(sid, Err(e)) if sid == self.session_id => {
                    self.status = if is_offline_error(&e) {
                        OFFLINE_MSG.into()
                    } else {
                        format!("Lyrics lookup failed: {e}")
                    };
                    self.status_is_error = true;
                }
                AsyncMsg::Art(_, _) | AsyncMsg::Lyrics(_, _) => {}
                AsyncMsg::Progress(done, total, label) => {
                    self.status = format!("{label} {done}/{total}…");
                    self.status_is_error = false;
                }
                AsyncMsg::BatchDone {
                    updated_tracks,
                    modified_ids: ids,
                    failed_items,
                    clear_dirty,
                    status,
                    is_error,
                } => {
                    self.busy = false;
                    self.cancel.store(false, Ordering::SeqCst);
                    self.tracks = updated_tracks;
                    self.failed_items = failed_items;
                    if clear_dirty && self.failed_items.is_empty() {
                        self.dirty = FieldDirty::default();
                        self.art_changed = false;
                        self.art_removed = false;
                    }
                    if !ids.is_empty() {
                        self.populate_fields(ctx, false);
                    }
                    self.status = status;
                    self.status_is_error = is_error;
                    modified_ids.extend(ids);
                }
            }
        }

        modified_ids
    }

    /// Renders the zero-flash in-window AMOLED Tag Editor modal.
    pub fn show(&mut self, ctx: &Context, lib: &Library, folder_art_names: &str, mut on_before_write: impl FnMut(&[Track])) {
        if !self.open {
            return;
        }
        if self.busy || self.fetching_art {
            ctx.request_repaint_after(std::time::Duration::from_millis(66));
        }

        let screen = ctx.screen_rect();
        // Dimmed backdrop absorbing clicks behind the modal (click outside safely requests close)
        egui::Area::new(egui::Id::new("beats_tag_editor_backdrop"))
            .order(Order::Foreground)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (rect, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
                ui.painter().rect_filled(
                    rect,
                    Rounding::ZERO,
                    Color32::from_rgba_unmultiplied(0, 0, 0, 178),
                );
                if resp.clicked() {
                    self.request_close();
                }
            });

        if !self.open {
            return;
        }

        let modal_w = (screen.width() - 48.0)
            .clamp(360.0, 740.0)
            .min((screen.width() - 20.0).max(320.0));
        let modal_h = (screen.height() - 56.0)
            .clamp(320.0, 600.0)
            .min((screen.height() - 20.0).max(280.0));
        let mut close_requested = false;

        egui::Window::new("Tag Editor")
            .id(egui::Id::new("beats_tag_editor_modal"))
            .order(Order::Tooltip)
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .fixed_size(egui::vec2(modal_w, modal_h))
            .frame(
                egui::Frame::none()
                    .fill(BG_BLACK)
                    .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
                    .rounding(Rounding::same(16.0))
                    .inner_margin(2.0),
            )
            .show(ctx, |ui| {
                // Pinned bottom action bar so Save/Cancel/Close never get pushed off-screen
                egui::TopBottomPanel::bottom("tag_editor_footer")
                    .show_separator_line(false)
                    .frame(
                        egui::Frame::none()
                            .fill(Color32::TRANSPARENT)
                            .inner_margin(egui::Margin {
                                left: 16.0,
                                right: 16.0,
                                top: 8.0,
                                bottom: 12.0,
                            }),
                    )
                    .show_inside(ui, |ui| {
                        ui.horizontal(|ui| {
                            if !self.status.is_empty() {
                                let status_col = if self.status_is_error {
                                    ACCENT_RED
                                } else {
                                    ACCENT_GREEN
                                };
                                if self.status == OFFLINE_MSG {
                                    paint_offline_icon(ui, 13.5, status_col);
                                }
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(&self.status).small().color(status_col),
                                    )
                                    .truncate(),
                                );
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if self.busy {
                                    if pill_button(ui, "Cancel", false).clicked() {
                                        self.cancel.store(true, Ordering::SeqCst);
                                        self.status = "Cancelling…".into();
                                        self.status_is_error = false;
                                    }
                                } else {
                                    if pill_button(ui, "Save Tags", true).clicked() {
                                        if self.tracks.len() > LARGE_BATCH_THRESHOLD {
                                            self.pending_confirm = Some(PendingAction::Save);
                                        } else {
                                            on_before_write(&self.tracks);
                                            self.trigger_save(lib.clone(), None);
                                        }
                                    }
                                    if pill_button(ui, "Close", false).clicked() {
                                        close_requested = true;
                                    }
                                }
                            });
                        });
                    });

                egui::CentralPanel::default()
                    .frame(
                        egui::Frame::none()
                            .fill(Color32::TRANSPARENT)
                            .inner_margin(egui::Margin {
                                left: 16.0,
                                right: 16.0,
                                top: 14.0,
                                bottom: 6.0,
                            }),
                    )
                    .show_inside(ui, |ui| {
                        let multi = self.tracks.len() > 1;
                        let unsaved = self.has_unsaved_edits();
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new("TAG EDITOR")
                                    .monospace()
                                    .strong()
                                    .size(13.0)
                                    .color(ACCENT_WHITE),
                            );
                            if multi {
                                ui.label(
                                    egui::RichText::new(format!("({} selected)", self.tracks.len()))
                                        .small()
                                        .color(TEXT_SECONDARY),
                                );
                                ui.label(
                                    egui::RichText::new("· untouched fields stay unchanged; clear to erase")
                                        .small()
                                        .color(TEXT_MUTED),
                                );
                            } else if let Some(tr) = self.tracks.first() {
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(format!("·  {}", tr.title))
                                            .small()
                                            .color(TEXT_SECONDARY),
                                    )
                                    .truncate(),
                                );
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if close_button(ui, 26.0).on_hover_text("Close (Esc)").clicked() {
                                    close_requested = true;
                                }
                            });
                        });
                        ui.add_space(6.0);

                        // Inline confirmation banner (Auto-number preview, >200 batch guard, Remove art, Discard edits, Close)
                        if let Some(mut pending) = self.pending_confirm.take() {
                            let mut confirm_now = false;
                            let mut cancel_now = false;
                            egui::Frame::none()
                                .fill(SURFACE_CARD)
                                .stroke(egui::Stroke::new(1.0_f32, ACCENT_GREEN))
                                .rounding(egui::Rounding::same(8.0))
                                .inner_margin(egui::Margin::symmetric(12.0, 8.0))
                                .show(ui, |ui| {
                                    match &mut pending {
                                        PendingAction::AutoNumber {
                                            groups,
                                            continue_after_max,
                                        } => {
                                            let total_tr: usize = groups.iter().map(|g| g.track_ids.len()).sum();
                                            let any_partial = groups.iter().any(|g| g.is_partial && g.existing_max > 0);
                                            ui.label(
                                                egui::RichText::new(format!(
                                                    "Auto-number {total_tr} track(s) across {} album/disc group(s)?",
                                                    groups.len()
                                                ))
                                                .strong()
                                                .small()
                                                .color(TEXT_PRIMARY),
                                            );
                                            if any_partial {
                                                ui.checkbox(
                                                    continue_after_max,
                                                    egui::RichText::new("Continue after existing highest track # in partial albums")
                                                        .small()
                                                        .color(TEXT_PRIMARY),
                                                );
                                            }
                                            let mut shown_files = 0usize;
                                            for g in groups.iter().take(3) {
                                                let start_n = if *continue_after_max && g.is_partial && g.existing_max > 0 {
                                                    g.existing_max + 1
                                                } else {
                                                    1
                                                };
                                                let tot = g
                                                    .album_total
                                                    .max((start_n as usize - 1) + g.track_ids.len());
                                                ui.label(
                                                    egui::RichText::new(format!(
                                                        "• {} ({} of {} tracks → {start_n}–{} / {tot}):",
                                                        g.label,
                                                        g.track_ids.len(),
                                                        g.album_total,
                                                        start_n as usize + g.track_ids.len() - 1
                                                    ))
                                                    .small()
                                                    .color(TEXT_PRIMARY),
                                                );
                                                for (idx, fname) in g.file_names.iter().take(3).enumerate() {
                                                    if shown_files >= 4 {
                                                        break;
                                                    }
                                                    let n = start_n + idx as i32;
                                                    ui.label(
                                                        egui::RichText::new(format!("    {n:02}/{tot:02} — {fname}"))
                                                            .monospace()
                                                            .small()
                                                            .color(TEXT_SECONDARY),
                                                    );
                                                    shown_files += 1;
                                                }
                                            }
                                            if groups.len() > 3 || total_tr > shown_files {
                                                ui.label(
                                                    egui::RichText::new(format!(
                                                        "  …and {} more track(s)",
                                                        total_tr.saturating_sub(shown_files)
                                                    ))
                                                    .small()
                                                    .color(TEXT_MUTED),
                                                );
                                            }
                                        }
                                        PendingAction::Save => {
                                            ui.label(
                                                egui::RichText::new(format!(
                                                    "Large batch: save tag edits to {} tracks?",
                                                    self.tracks.len()
                                                ))
                                                .strong()
                                                .small()
                                                .color(TEXT_PRIMARY),
                                            );
                                        }
                                        PendingAction::TagsFromFilename => {
                                            ui.label(
                                                egui::RichText::new(format!(
                                                    "Large batch: parse tags from {} filenames and write to disk?",
                                                    self.tracks.len()
                                                ))
                                                .strong()
                                                .small()
                                                .color(TEXT_PRIMARY),
                                            );
                                        }
                                        PendingAction::TitleCaseTitles => {
                                            ui.label(
                                                egui::RichText::new(format!(
                                                    "Apply Title Case to all {} track titles on disk?",
                                                    self.tracks.len()
                                                ))
                                                .strong()
                                                .small()
                                                .color(TEXT_PRIMARY),
                                            );
                                        }
                                        PendingAction::RenameFiles => {
                                            ui.label(
                                                egui::RichText::new(format!(
                                                    "Large batch: rename {} files on disk using '{}'?",
                                                    self.tracks.len(),
                                                    self.rename_pattern
                                                ))
                                                .strong()
                                                .small()
                                                .color(TEXT_PRIMARY),
                                            );
                                        }
                                        PendingAction::RemoveArt => {
                                            ui.label(
                                                egui::RichText::new(format!(
                                                    "Mark embedded artwork for removal on all {} tracks?",
                                                    self.tracks.len()
                                                ))
                                                .strong()
                                                .small()
                                                .color(TEXT_PRIMARY),
                                            );
                                        }
                                        PendingAction::DiscardAndOpen(new_tracks) => {
                                            ui.label(
                                                egui::RichText::new(format!(
                                                    "You have unsaved tag edits. Discard them and open {} new track(s)?",
                                                    new_tracks.len()
                                                ))
                                                .strong()
                                                .small()
                                                .color(TEXT_PRIMARY),
                                            );
                                        }
                                        PendingAction::CloseWithUnsaved => {
                                            ui.label(
                                                egui::RichText::new(
                                                    "You have unsaved tag edits. Discard changes and close?",
                                                )
                                                .strong()
                                                .small()
                                                .color(TEXT_PRIMARY),
                                            );
                                        }
                                    }
                                    ui.add_space(6.0);
                                    ui.horizontal(|ui| {
                                        let ok_lbl = match pending {
                                            PendingAction::DiscardAndOpen(_) => "Discard & Open",
                                            PendingAction::CloseWithUnsaved => "Discard & Close",
                                            _ => "Confirm",
                                        };
                                        if pill_button(ui, ok_lbl, true).clicked() {
                                            confirm_now = true;
                                        }
                                        if pill_button(ui, "Cancel", false).clicked() {
                                            cancel_now = true;
                                        }
                                    });
                                });
                            ui.add_space(6.0);
                            if confirm_now {
                                if matches!(
                                    pending,
                                    PendingAction::Save
                                        | PendingAction::AutoNumber { .. }
                                        | PendingAction::TagsFromFilename
                                        | PendingAction::TitleCaseTitles
                                        | PendingAction::RenameFiles
                                ) {
                                    on_before_write(&self.tracks);
                                }
                                match pending {
                                    PendingAction::Save => self.trigger_save(lib.clone(), None),
                                    PendingAction::AutoNumber {
                                        groups,
                                        continue_after_max,
                                    } => {
                                        self.spawn_auto_number(lib.clone(), groups, continue_after_max, None);
                                    }
                                    PendingAction::TagsFromFilename => {
                                        self.spawn_tags_from_filename(lib.clone(), None);
                                    }
                                    PendingAction::TitleCaseTitles => {
                                        self.spawn_title_case_titles(lib.clone(), None);
                                    }
                                    PendingAction::RenameFiles => {
                                        self.spawn_rename_files(lib.clone(), self.rename_pattern.clone(), None);
                                    }
                                    PendingAction::RemoveArt => {
                                        self.art_bytes = None;
                                        self.art_tex = None;
                                        self.art_changed = true;
                                        self.art_removed = true;
                                        self.status = "Artwork marked for removal — click Save Tags".into();
                                        self.status_is_error = false;
                                    }
                                    PendingAction::DiscardAndOpen(new_tracks) => {
                                        self.load_tracks(new_tracks, ctx);
                                    }
                                    PendingAction::CloseWithUnsaved => {
                                        self.dirty = FieldDirty::default();
                                        self.art_changed = false;
                                        self.art_removed = false;
                                        self.open = false;
                                    }
                                }
                            } else if !cancel_now {
                                // Keep banner active (preserving checkbox state)
                                self.pending_confirm = Some(pending);
                            }
                        }

                        egui::ScrollArea::vertical()
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                let avail_w = ui.available_width();
                                let art_col_w = 152.0_f32;
                                let field_w = (avail_w - art_col_w - 115.0).clamp(180.0, 360.0);

                                ui.horizontal_top(|ui| {
                                    // Left: Artwork column
                                    card_frame().show(ui, |ui| {
                                        ui.vertical(|ui| {
                                            ui.set_width(art_col_w);
                                            if let Some(ref tex) = self.art_tex {
                                                ui.add(
                                                    egui::Image::new(tex)
                                                        .max_size(egui::vec2(140.0, 140.0))
                                                        .rounding(8.0),
                                                );
                                            } else {
                                                let (rect, _) = ui.allocate_exact_size(
                                                    egui::vec2(140.0, 140.0),
                                                    egui::Sense::hover(),
                                                );
                                                ui.painter().rect_stroke(
                                                    rect,
                                                    8.0,
                                                    egui::Stroke::new(1.0_f32, BORDER_HAIRLINE),
                                                );
                                                ui.painter().text(
                                                    rect.center(),
                                                    egui::Align2::CENTER_CENTER,
                                                    "NO ART",
                                                    egui::FontId::monospace(11.0),
                                                    TEXT_SECONDARY,
                                                );
                                            }
                                            ui.add_space(6.0);
                                            let btn_sz = egui::vec2(144.0, 26.0);
                                            ui.add_enabled_ui(!self.busy, |ui| {
                                                if ui.add_sized(btn_sz, egui::Button::new("Choose image…")).clicked() {
                                                    if let Some(p) = rfd::FileDialog::new()
                                                        .add_filter("Images", &["png", "jpg", "jpeg", "webp"])
                                                        .pick_file()
                                                    {
                                                        if let Ok(bytes) = std::fs::read(&p) {
                                                            self.set_normalized_art(
                                                                &bytes,
                                                                ctx,
                                                                "Loaded image (normalized JPEG) — click Save Tags",
                                                            );
                                                        }
                                                    }
                                                }
                                                ui.add_space(3.0);
                                                if ui.add_sized(btn_sz, egui::Button::new("Paste clipboard")).clicked() {
                                                    let mut pasted = false;
                                                    if let Ok(mut cb) = arboard::Clipboard::new() {
                                                        if let Ok(img) = cb.get_image() {
                                                            let mut png_bytes = Vec::new();
                                                            let rgba = image::RgbaImage::from_raw(
                                                                img.width as u32,
                                                                img.height as u32,
                                                                img.bytes.into_owned(),
                                                            );
                                                            if let Some(buf) = rgba {
                                                                let dyn_img = image::DynamicImage::ImageRgba8(buf);
                                                                let mut cursor = std::io::Cursor::new(&mut png_bytes);
                                                                if dyn_img.write_to(&mut cursor, image::ImageFormat::Png).is_ok() {
                                                                    self.set_normalized_art(
                                                                        &png_bytes,
                                                                        ctx,
                                                                        "Pasted artwork — click Save Tags",
                                                                    );
                                                                    pasted = true;
                                                                }
                                                            }
                                                        }
                                                    }
                                                    if !pasted {
                                                        self.status = "No image in clipboard".into();
                                                        self.status_is_error = true;
                                                    }
                                                }
                                                ui.add_space(3.0);
                                                if ui.add_sized(btn_sz, egui::Button::new("Use folder art")).clicked() {
                                                    let mut found = false;
                                                    if let Some(first) = self.tracks.first() {
                                                        if let Some(fp) = find_folder_art(Path::new(&first.path), folder_art_names) {
                                                            if let Ok(bytes) = std::fs::read(&fp) {
                                                                self.set_normalized_art(
                                                                    &bytes,
                                                                    ctx,
                                                                    "Loaded folder artwork — click Save Tags",
                                                                );
                                                                found = true;
                                                            }
                                                        }
                                                    }
                                                    if !found {
                                                        self.status = "No folder art found".into();
                                                        self.status_is_error = true;
                                                    }
                                                }
                                                ui.add_space(3.0);
                                                if ui
                                                    .add_enabled(
                                                        !self.fetching_art,
                                                        egui::Button::new(if self.fetching_art {
                                                            "Searching…"
                                                        } else {
                                                            "Fetch online (iTunes)"
                                                        })
                                                        .min_size(btn_sz),
                                                    )
                                                    .clicked()
                                                {
                                                    let a = if !self.artist.is_empty() {
                                                        self.artist.clone()
                                                    } else if !self.albumartist.is_empty()
                                                        && !self.albumartist.eq_ignore_ascii_case("various artists")
                                                    {
                                                        self.albumartist.clone()
                                                    } else if !multi {
                                                        self.tracks
                                                            .first()
                                                            .map(|t| t.artist.clone())
                                                            .unwrap_or_default()
                                                    } else {
                                                        String::new()
                                                    };
                                                    let q = if !self.album.is_empty() {
                                                        self.album.clone()
                                                    } else if !self.title.is_empty() {
                                                        self.title.clone()
                                                    } else {
                                                        self.tracks
                                                            .first()
                                                            .map(|t| {
                                                                if !t.album.is_empty() {
                                                                    t.album.clone()
                                                                } else {
                                                                    t.title.clone()
                                                                }
                                                            })
                                                            .unwrap_or_default()
                                                    };
                                                    let tx = self.tx.clone();
                                                    let sid = self.session_id;
                                                    self.fetching_art = true;
                                                    self.status = "Searching iTunes…".into();
                                                    self.status_is_error = false;
                                                    thread::spawn(move || {
                                                        let _ = tx.send(AsyncMsg::Art(sid, fetch_itunes_artwork(&a, &q)));
                                                    });
                                                }
                                                ui.add_space(3.0);
                                                if ui.add_sized(btn_sz, egui::Button::new("Remove art")).clicked() {
                                                    if multi {
                                                        self.pending_confirm = Some(PendingAction::RemoveArt);
                                                    } else {
                                                        self.art_bytes = None;
                                                        self.art_tex = None;
                                                        self.art_changed = true;
                                                        self.art_removed = true;
                                                        self.status = "Artwork marked for removal — click Save Tags".into();
                                                        self.status_is_error = false;
                                                    }
                                                }
                                            });
                                        });
                                    });

                                    ui.add_space(10.0);

                                    // Right: Metadata fields with per-field dirty tracking & <mixed> hints
                                    ui.vertical(|ui| {
                                        let hint = |is_mixed: bool, is_dirty: bool| -> &'static str {
                                            if is_mixed && !is_dirty {
                                                "<mixed>"
                                            } else {
                                                ""
                                            }
                                        };
                                        egui::Grid::new("tag_fields")
                                            .num_columns(2)
                                            .spacing([8.0, 6.0])
                                            .show(ui, |ui| {
                                                if !multi {
                                                    ui.label("Title");
                                                    if ui
                                                        .add(
                                                            egui::TextEdit::singleline(&mut self.title)
                                                                .desired_width(field_w),
                                                        )
                                                        .changed()
                                                    {
                                                        self.dirty.title = true;
                                                    }
                                                    ui.end_row();
                                                }
                                                ui.label("Artist");
                                                if ui
                                                    .add(
                                                        egui::TextEdit::singleline(&mut self.artist)
                                                            .desired_width(field_w)
                                                            .hint_text(hint(self.mixed.artist, self.dirty.artist)),
                                                    )
                                                    .changed()
                                                {
                                                    self.dirty.artist = true;
                                                }
                                                ui.end_row();

                                                ui.label("Album Artist");
                                                if ui
                                                    .add(
                                                        egui::TextEdit::singleline(&mut self.albumartist)
                                                            .desired_width(field_w)
                                                            .hint_text(hint(self.mixed.albumartist, self.dirty.albumartist)),
                                                    )
                                                    .changed()
                                                {
                                                    self.dirty.albumartist = true;
                                                }
                                                ui.end_row();

                                                ui.label("Album");
                                                if ui
                                                    .add(
                                                        egui::TextEdit::singleline(&mut self.album)
                                                            .desired_width(field_w)
                                                            .hint_text(hint(self.mixed.album, self.dirty.album)),
                                                    )
                                                    .changed()
                                                {
                                                    self.dirty.album = true;
                                                }
                                                ui.end_row();

                                                ui.label("Genre");
                                                if ui
                                                    .add(
                                                        egui::TextEdit::singleline(&mut self.genre)
                                                            .desired_width(field_w)
                                                            .hint_text(hint(self.mixed.genre, self.dirty.genre)),
                                                    )
                                                    .changed()
                                                {
                                                    self.dirty.genre = true;
                                                }
                                                ui.end_row();

                                                ui.label(if multi { "Year / Disc" } else { "Year / Track" });
                                                ui.horizontal(|ui| {
                                                    let yr_hint = if self.mixed.year && !self.dirty.year {
                                                        "<mix>"
                                                    } else {
                                                        "Year"
                                                    };
                                                    if ui
                                                        .add(
                                                            egui::TextEdit::singleline(&mut self.year)
                                                                .desired_width(54.0)
                                                                .hint_text(yr_hint),
                                                        )
                                                        .changed()
                                                    {
                                                        self.dirty.year = true;
                                                    }
                                                    if !multi {
                                                        if ui
                                                            .add(
                                                                egui::TextEdit::singleline(&mut self.track_num)
                                                                    .desired_width(38.0)
                                                                    .hint_text("#"),
                                                            )
                                                            .changed()
                                                        {
                                                            self.dirty.track_num = true;
                                                        }
                                                        ui.label("/");
                                                    } else {
                                                        ui.label("Total");
                                                    }
                                                    let tot_hint = if self.mixed.track_total && !self.dirty.track_total {
                                                        "<mix>"
                                                    } else {
                                                        "Tot"
                                                    };
                                                    if ui
                                                        .add(
                                                            egui::TextEdit::singleline(&mut self.track_total)
                                                                .desired_width(38.0)
                                                                .hint_text(tot_hint),
                                                        )
                                                        .changed()
                                                    {
                                                        self.dirty.track_total = true;
                                                    }
                                                    ui.label("Disc");
                                                    let d_hint = if self.mixed.disc_num && !self.dirty.disc_num {
                                                        "<m>"
                                                    } else {
                                                        ""
                                                    };
                                                    if ui
                                                        .add(
                                                            egui::TextEdit::singleline(&mut self.disc_num)
                                                                .desired_width(34.0)
                                                                .hint_text(d_hint),
                                                        )
                                                        .changed()
                                                    {
                                                        self.dirty.disc_num = true;
                                                    }
                                                    ui.label("/");
                                                    let dt_hint = if self.mixed.disc_total && !self.dirty.disc_total {
                                                        "<m>"
                                                    } else {
                                                        ""
                                                    };
                                                    if ui
                                                        .add(
                                                            egui::TextEdit::singleline(&mut self.disc_total)
                                                                .desired_width(34.0)
                                                                .hint_text(dt_hint),
                                                        )
                                                        .changed()
                                                    {
                                                        self.dirty.disc_total = true;
                                                    }
                                                });
                                                ui.end_row();

                                                ui.label("Composer");
                                                if ui
                                                    .add(
                                                        egui::TextEdit::singleline(&mut self.composer)
                                                            .desired_width(field_w)
                                                            .hint_text(hint(self.mixed.composer, self.dirty.composer)),
                                                    )
                                                    .changed()
                                                {
                                                    self.dirty.composer = true;
                                                }
                                                ui.end_row();

                                                ui.label("Comment");
                                                if ui
                                                    .add(
                                                        egui::TextEdit::singleline(&mut self.comment)
                                                            .desired_width(field_w)
                                                            .hint_text(hint(self.mixed.comment, self.dirty.comment)),
                                                    )
                                                    .changed()
                                                {
                                                    self.dirty.comment = true;
                                                }
                                                ui.end_row();
                                            });

                                        ui.add_space(8.0);
                                        // Batch tools row
                                        ui.add_enabled_ui(!self.busy, |ui| {
                                            ui.horizontal_wrapped(|ui| {
                                                let auto_btn = ui.add_enabled(
                                                    !unsaved,
                                                    egui::Button::new("Auto-number").small(),
                                                );
                                                if auto_btn.on_disabled_hover_text("Save pending tag edits first").clicked() {
                                                    let groups = build_autonumber_groups(&self.tracks, lib);
                                                    self.pending_confirm = Some(PendingAction::AutoNumber {
                                                        groups,
                                                        continue_after_max: false,
                                                    });
                                                }

                                                if ui.small_button("Title Case").clicked() {
                                                    let mut form_changed = false;
                                                    if !multi {
                                                        let c = to_title_case(&self.title);
                                                        if c != self.title {
                                                            self.title = c;
                                                            self.dirty.title = true;
                                                            form_changed = true;
                                                        }
                                                    }
                                                    if !self.artist.is_empty() {
                                                        let c = to_title_case(&self.artist);
                                                        if c != self.artist {
                                                            self.artist = c;
                                                            self.dirty.artist = true;
                                                            form_changed = true;
                                                        }
                                                    }
                                                    if !self.albumartist.is_empty() {
                                                        let c = to_title_case(&self.albumartist);
                                                        if c != self.albumartist {
                                                            self.albumartist = c;
                                                            self.dirty.albumartist = true;
                                                            form_changed = true;
                                                        }
                                                    }
                                                    if !self.album.is_empty() {
                                                        let c = to_title_case(&self.album);
                                                        if c != self.album {
                                                            self.album = c;
                                                            self.dirty.album = true;
                                                            form_changed = true;
                                                        }
                                                    }
                                                    if multi && !unsaved && !form_changed {
                                                        self.pending_confirm = Some(PendingAction::TitleCaseTitles);
                                                    } else if form_changed {
                                                        self.status = "Applied Title Case — click Save Tags to write".into();
                                                        self.status_is_error = false;
                                                    } else {
                                                        self.status = "Fields already in Title Case".into();
                                                        self.status_is_error = false;
                                                    }
                                                }

                                                let fn_btn = ui.add_enabled(
                                                    !multi || !unsaved,
                                                    egui::Button::new("Tags from Filename").small(),
                                                );
                                                if fn_btn
                                                    .on_disabled_hover_text("Save pending tag edits first")
                                                    .clicked()
                                                {
                                                    if multi {
                                                        if self.tracks.len() > LARGE_BATCH_THRESHOLD {
                                                            self.pending_confirm = Some(PendingAction::TagsFromFilename);
                                                        } else {
                                                            on_before_write(&self.tracks);
                                                            self.spawn_tags_from_filename(lib.clone(), None);
                                                        }
                                                    } else if let Some(first) = self.tracks.first() {
                                                        let (tr, ar, ti) = parse_from_filename(Path::new(&first.path));
                                                        if let Some(n) = tr {
                                                            self.track_num = n.to_string();
                                                            self.dirty.track_num = true;
                                                        }
                                                        if let Some(a) = ar.filter(|s| !s.is_empty()) {
                                                            self.artist = a;
                                                            self.dirty.artist = true;
                                                        }
                                                        if !ti.is_empty() {
                                                            self.title = ti;
                                                            self.dirty.title = true;
                                                        }
                                                        self.status = "Parsed tags from filename — click Save Tags".into();
                                                        self.status_is_error = false;
                                                    }
                                                }

                                                if !multi && ui.small_button("Fetch Lyrics").clicked() {
                                                    if let Some(first) = self.tracks.first().cloned() {
                                                        let tx = self.tx.clone();
                                                        let sid = self.session_id;
                                                        self.status = "Fetching lyrics…".into();
                                                        self.status_is_error = false;
                                                        thread::spawn(move || {
                                                            let _ = tx.send(AsyncMsg::Lyrics(sid, lrclib_fetch_result(&first)));
                                                        });
                                                    }
                                                }
                                            });

                                            ui.add_space(6.0);
                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    egui::RichText::new("Rename:")
                                                        .small()
                                                        .color(TEXT_SECONDARY),
                                                );
                                                ui.add(
                                                    egui::TextEdit::singleline(&mut self.rename_pattern)
                                                        .desired_width((field_w - 86.0).max(120.0)),
                                                );
                                                let ren_btn = ui.add_enabled(
                                                    !unsaved,
                                                    egui::Button::new("Rename files").small(),
                                                );
                                                if ren_btn
                                                    .on_disabled_hover_text("Save pending tag edits first")
                                                    .clicked()
                                                {
                                                    if self.tracks.len() > LARGE_BATCH_THRESHOLD {
                                                        self.pending_confirm = Some(PendingAction::RenameFiles);
                                                    } else {
                                                        on_before_write(&self.tracks);
                                                        self.spawn_rename_files(lib.clone(), self.rename_pattern.clone(), None);
                                                    }
                                                }
                                            });
                                        });
                                    });
                                });

                                // Detailed failure list with in-place Retry Failed (preserves full self.tracks!)
                                if !self.failed_items.is_empty() && !self.busy {
                                    ui.add_space(8.0);
                                    let mut retry_failed = false;
                                    egui::Frame::none()
                                        .fill(SURFACE_CARD)
                                        .stroke(egui::Stroke::new(1.0_f32, ACCENT_RED))
                                        .rounding(egui::Rounding::same(8.0))
                                        .inner_margin(egui::Margin::symmetric(10.0, 6.0))
                                        .show(ui, |ui| {
                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    egui::RichText::new(format!(
                                                        "{} file(s) failed:",
                                                        self.failed_items.len()
                                                    ))
                                                    .strong()
                                                    .small()
                                                    .color(ACCENT_RED),
                                                );
                                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                    if self.last_op.is_some()
                                                        && ui.small_button("Retry Failed").clicked()
                                                    {
                                                        retry_failed = true;
                                                    }
                                                });
                                            });
                                            egui::ScrollArea::vertical()
                                                .id_salt("tag_failed_list")
                                                .max_height(72.0)
                                                .show(ui, |ui| {
                                                    for (tr, err) in &self.failed_items {
                                                        let fname = Path::new(&tr.path)
                                                            .file_name()
                                                            .and_then(|s| s.to_str())
                                                            .unwrap_or(&tr.title);
                                                        ui.label(
                                                            egui::RichText::new(format!("• {fname}: {err}"))
                                                                .small()
                                                                .color(TEXT_SECONDARY),
                                                        );
                                                    }
                                                });
                                        });
                                    if retry_failed {
                                        let failed_ids: HashSet<i64> =
                                            self.failed_items.iter().map(|(t, _)| t.id).collect();
                                        if let Some(op) = self.last_op.clone() {
                                            on_before_write(&self.tracks);
                                            match op {
                                                RetryableOp::Save {
                                                    patch,
                                                    lyrics_dirty,
                                                    lyrics_text,
                                                } => self.spawn_save_patch(
                                                    lib.clone(),
                                                    patch,
                                                    lyrics_dirty,
                                                    lyrics_text,
                                                    Some(failed_ids),
                                                ),
                                                RetryableOp::AutoNumber {
                                                    groups,
                                                    continue_after_max,
                                                } => self.spawn_auto_number(
                                                    lib.clone(),
                                                    groups,
                                                    continue_after_max,
                                                    Some(failed_ids),
                                                ),
                                                RetryableOp::TagsFromFilename => {
                                                    self.spawn_tags_from_filename(lib.clone(), Some(failed_ids));
                                                }
                                                RetryableOp::TitleCaseTitles => {
                                                    self.spawn_title_case_titles(lib.clone(), Some(failed_ids));
                                                }
                                                RetryableOp::RenameFiles { pattern } => {
                                                    self.spawn_rename_files(lib.clone(), pattern, Some(failed_ids));
                                                }
                                            }
                                        }
                                    }
                                }

                                if !multi {
                                    ui.add_space(8.0);
                                    ui.label(
                                        egui::RichText::new("LYRICS (PLAIN OR .LRC)")
                                            .monospace()
                                            .small()
                                            .color(TEXT_SECONDARY),
                                    );
                                    if ui
                                        .add(
                                            egui::TextEdit::multiline(&mut self.lyrics)
                                                .desired_rows(5)
                                                .desired_width(f32::INFINITY),
                                        )
                                        .changed()
                                    {
                                        self.dirty.lyrics = true;
                                    }
                                }
                            });
                    });
            });

        if close_requested {
            self.request_close();
        }
    }

    fn parse_dirty_num(raw: &str, dirty: bool, label: &str) -> Result<Option<i32>, String> {
        if !dirty {
            return Ok(None);
        }
        let s = raw.trim();
        if s.is_empty() {
            return Ok(Some(0));
        }
        match s.parse::<i32>() {
            Ok(v) if v >= 0 => Ok(Some(v)),
            _ => Err(format!("Invalid {label}: '{s}' (must be a non-negative number)")),
        }
    }

    fn trigger_save(&mut self, lib: Library, only_ids: Option<HashSet<i64>>) {
        let multi = self.tracks.len() > 1;
        let year = match Self::parse_dirty_num(&self.year, self.dirty.year, "Year") {
            Ok(v) => v,
            Err(e) => {
                self.status = e;
                self.status_is_error = true;
                return;
            }
        };
        let track = match Self::parse_dirty_num(&self.track_num, !multi && self.dirty.track_num, "Track #") {
            Ok(v) => v,
            Err(e) => {
                self.status = e;
                self.status_is_error = true;
                return;
            }
        };
        let tracktotal = match Self::parse_dirty_num(&self.track_total, self.dirty.track_total, "Track Total") {
            Ok(v) => v,
            Err(e) => {
                self.status = e;
                self.status_is_error = true;
                return;
            }
        };
        let disc = match Self::parse_dirty_num(&self.disc_num, self.dirty.disc_num, "Disc #") {
            Ok(v) => v,
            Err(e) => {
                self.status = e;
                self.status_is_error = true;
                return;
            }
        };
        let disctotal = match Self::parse_dirty_num(&self.disc_total, self.dirty.disc_total, "Disc Total") {
            Ok(v) => v,
            Err(e) => {
                self.status = e;
                self.status_is_error = true;
                return;
            }
        };

        let patch = TagPatch {
            title: (!multi && self.dirty.title).then(|| self.title.clone()),
            artist: self.dirty.artist.then(|| self.artist.clone()),
            albumartist: self.dirty.albumartist.then(|| self.albumartist.clone()),
            album: self.dirty.album.then(|| self.album.clone()),
            genre: self.dirty.genre.then(|| self.genre.clone()),
            year,
            track,
            tracktotal,
            disc,
            disctotal,
            composer: self.dirty.composer.then(|| self.composer.clone()),
            comment: self.dirty.comment.then(|| self.comment.clone()),
            lyrics: (!multi && self.dirty.lyrics).then(|| self.lyrics.clone()),
            artwork: if self.art_changed {
                if self.art_removed {
                    Some(None)
                } else {
                    Some(self.art_bytes.clone())
                }
            } else {
                None
            },
        };
        if patch_is_empty(&patch) {
            self.status = "Nothing changed — edit a field or artwork first".into();
            self.status_is_error = true;
            return;
        }
        let lyrics_dirty = !multi && self.dirty.lyrics;
        let lyrics_text = self.lyrics.clone();
        self.spawn_save_patch(lib, patch, lyrics_dirty, lyrics_text, only_ids);
    }

    fn spawn_save_patch(
        &mut self,
        lib: Library,
        patch: TagPatch,
        lyrics_dirty: bool,
        lyrics_text: String,
        only_ids: Option<HashSet<i64>>,
    ) {
        self.last_op = Some(RetryableOp::Save {
            patch: patch.clone(),
            lyrics_dirty,
            lyrics_text: lyrics_text.clone(),
        });
        let tracks = self.tracks.clone();
        let target_count = only_ids.as_ref().map(|s| s.len()).unwrap_or(tracks.len());
        let tx = self.tx.clone();
        let cancel = Arc::clone(&self.cancel);
        cancel.store(false, Ordering::SeqCst);
        self.busy = true;
        self.failed_items.clear();
        self.status = format!("Saving 0/{target_count}…");
        self.status_is_error = false;

        let fallback_tracks = tracks.clone();
        thread::spawn(move || {
            let tx_prog = tx.clone();
            let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
                let mut updated_tracks = Vec::with_capacity(tracks.len());
                let mut modified_ids = Vec::new();
                let mut failed_items = Vec::new();
                let mut saved = 0usize;
                let mut processed = 0usize;
                let mut cancelled = false;

                for t in tracks {
                    if let Some(ref filter) = only_ids {
                        if !filter.contains(&t.id) {
                            updated_tracks.push(t);
                            continue;
                        }
                    }
                    if cancel.load(Ordering::Relaxed) {
                        cancelled = true;
                        updated_tracks.push(t);
                        continue;
                    }
                    if t.source != "local" {
                        updated_tracks.push(t);
                        continue;
                    }
                    match write_tags(Path::new(&t.path), &patch) {
                        Ok(()) => {
                            if lyrics_dirty && !lyrics_text.trim().is_empty() {
                                let _ = save_lyrics(&t, &lyrics_text, "lrc");
                            }
                            let mut rescanned = read_tags(Path::new(&t.path), &t.folder);
                            rescanned.id = t.id;
                            rescanned.favorite = t.favorite;
                            rescanned.play_count = t.play_count;
                            rescanned.last_played = t.last_played;
                            rescanned.added = t.added;
                            let _ = lib.upsert_track(&rescanned);
                            modified_ids.push(t.id);
                            updated_tracks.push(rescanned);
                            saved += 1;
                        }
                        Err(e) => {
                            failed_items.push((t.clone(), e));
                            updated_tracks.push(t);
                        }
                    }
                    processed += 1;
                    if target_count > 1 {
                        let _ = tx_prog.send(AsyncMsg::Progress(processed, target_count, "Saving".into()));
                    }
                }

                let failed = failed_items.len();
                let (status, is_error) = if cancelled {
                    (format!("Cancelled — saved {saved} track(s), {failed} failed"), true)
                } else if failed == 0 && saved > 0 {
                    (format!("Saved {saved} track(s)"), false)
                } else if saved > 0 {
                    (format!("Saved {saved} track(s), {failed} failed"), true)
                } else {
                    (format!("Failed to save {failed} track(s)"), true)
                };

                (updated_tracks, modified_ids, failed_items, status, is_error)
            }));
            match res {
                Ok((updated_tracks, modified_ids, failed_items, status, is_error)) => {
                    let _ = tx.send(AsyncMsg::BatchDone {
                        updated_tracks,
                        modified_ids,
                        failed_items,
                        clear_dirty: true,
                        status,
                        is_error,
                    });
                }
                Err(_) => {
                    let _ = tx.send(AsyncMsg::BatchDone {
                        updated_tracks: fallback_tracks,
                        modified_ids: Vec::new(),
                        failed_items: Vec::new(),
                        clear_dirty: false,
                        status: "Save aborted due to unexpected error".into(),
                        is_error: true,
                    });
                }
            }
        });
    }

    fn spawn_auto_number(
        &mut self,
        lib: Library,
        groups: Vec<AutoNumberGroup>,
        continue_after_max: bool,
        only_ids: Option<HashSet<i64>>,
    ) {
        self.last_op = Some(RetryableOp::AutoNumber {
            groups: groups.clone(),
            continue_after_max,
        });
        let tracks = self.tracks.clone();
        let target_count = only_ids.as_ref().map(|s| s.len()).unwrap_or(tracks.len());
        let tx = self.tx.clone();
        let cancel = Arc::clone(&self.cancel);
        cancel.store(false, Ordering::SeqCst);
        self.busy = true;
        self.failed_items.clear();
        self.status = format!("Auto-numbering 0/{target_count}…");
        self.status_is_error = false;

        let mut plan: HashMap<i64, (i32, i32)> = HashMap::new();
        for g in &groups {
            let start_n = if continue_after_max && g.is_partial && g.existing_max > 0 {
                g.existing_max + 1
            } else {
                1
            };
            let tot = g
                .album_total
                .max((start_n as usize - 1) + g.track_ids.len()) as i32;
            for (idx, tid) in g.track_ids.iter().enumerate() {
                plan.insert(*tid, (start_n + idx as i32, tot));
            }
        }
        let group_count = groups.len();

        let fallback_tracks = tracks.clone();
        thread::spawn(move || {
            let tx_prog = tx.clone();
            let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
                let mut updated_tracks = Vec::with_capacity(tracks.len());
                let mut modified_ids = Vec::new();
                let mut failed_items = Vec::new();
                let mut saved = 0usize;
                let mut processed = 0usize;
                let mut cancelled = false;

                for t in tracks {
                    if let Some(ref filter) = only_ids {
                        if !filter.contains(&t.id) {
                            updated_tracks.push(t);
                            continue;
                        }
                    }
                    if cancel.load(Ordering::Relaxed) {
                        cancelled = true;
                        updated_tracks.push(t);
                        continue;
                    }
                    let Some(&(tr_num, tr_tot)) = plan.get(&t.id) else {
                        updated_tracks.push(t);
                        continue;
                    };
                    let patch = TagPatch {
                        track: Some(tr_num),
                        tracktotal: Some(tr_tot),
                        ..Default::default()
                    };
                    match write_tags(Path::new(&t.path), &patch) {
                        Ok(()) => {
                            let mut rescanned = read_tags(Path::new(&t.path), &t.folder);
                            rescanned.id = t.id;
                            rescanned.favorite = t.favorite;
                            rescanned.play_count = t.play_count;
                            rescanned.last_played = t.last_played;
                            rescanned.added = t.added;
                            let _ = lib.upsert_track(&rescanned);
                            modified_ids.push(t.id);
                            updated_tracks.push(rescanned);
                            saved += 1;
                        }
                        Err(e) => {
                            failed_items.push((t.clone(), e));
                            updated_tracks.push(t);
                        }
                    }
                    processed += 1;
                    if target_count > 1 {
                        let _ = tx_prog.send(AsyncMsg::Progress(
                            processed,
                            target_count,
                            "Auto-numbering".into(),
                        ));
                    }
                }

                let failed = failed_items.len();
                let (status, is_error) = if cancelled {
                    (format!("Cancelled — auto-numbered {saved} track(s), {failed} failed"), true)
                } else if failed == 0 {
                    (format!("Auto-numbered {saved} track(s) across {group_count} group(s)"), false)
                } else {
                    (format!("Auto-numbered {saved} track(s), {failed} failed"), true)
                };
                (updated_tracks, modified_ids, failed_items, status, is_error)
            }));
            match res {
                Ok((updated_tracks, modified_ids, failed_items, status, is_error)) => {
                    let _ = tx.send(AsyncMsg::BatchDone {
                        updated_tracks,
                        modified_ids,
                        failed_items,
                        clear_dirty: false,
                        status,
                        is_error,
                    });
                }
                Err(_) => {
                    let _ = tx.send(AsyncMsg::BatchDone {
                        updated_tracks: fallback_tracks,
                        modified_ids: Vec::new(),
                        failed_items: Vec::new(),
                        clear_dirty: false,
                        status: "Auto-number aborted due to unexpected error".into(),
                        is_error: true,
                    });
                }
            }
        });
    }

    fn spawn_tags_from_filename(&mut self, lib: Library, only_ids: Option<HashSet<i64>>) {
        self.last_op = Some(RetryableOp::TagsFromFilename);
        let tracks = self.tracks.clone();
        let target_count = only_ids.as_ref().map(|s| s.len()).unwrap_or(tracks.len());
        let tx = self.tx.clone();
        let cancel = Arc::clone(&self.cancel);
        cancel.store(false, Ordering::SeqCst);
        self.busy = true;
        self.failed_items.clear();
        self.status = format!("Parsing filenames 0/{target_count}…");
        self.status_is_error = false;

        let fallback_tracks = tracks.clone();
        thread::spawn(move || {
            let tx_prog = tx.clone();
            let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
                let mut updated_tracks = Vec::with_capacity(tracks.len());
                let mut modified_ids = Vec::new();
                let mut failed_items = Vec::new();
                let mut saved = 0usize;
                let mut processed = 0usize;
                let mut cancelled = false;

                for t in tracks {
                    if let Some(ref filter) = only_ids {
                        if !filter.contains(&t.id) {
                            updated_tracks.push(t);
                            continue;
                        }
                    }
                    if cancel.load(Ordering::Relaxed) {
                        cancelled = true;
                        updated_tracks.push(t);
                        continue;
                    }
                    if t.source != "local" {
                        updated_tracks.push(t);
                        continue;
                    }
                    let (tr, ar, ti) = parse_from_filename(Path::new(&t.path));
                    let patch = TagPatch {
                        track: tr,
                        artist: ar.filter(|s| !s.is_empty()),
                        title: (!ti.is_empty()).then_some(ti),
                        ..Default::default()
                    };
                    if patch_is_empty(&patch) {
                        updated_tracks.push(t);
                        processed += 1;
                        continue;
                    }
                    match write_tags(Path::new(&t.path), &patch) {
                        Ok(()) => {
                            let mut rescanned = read_tags(Path::new(&t.path), &t.folder);
                            rescanned.id = t.id;
                            rescanned.favorite = t.favorite;
                            rescanned.play_count = t.play_count;
                            rescanned.last_played = t.last_played;
                            rescanned.added = t.added;
                            let _ = lib.upsert_track(&rescanned);
                            modified_ids.push(t.id);
                            updated_tracks.push(rescanned);
                            saved += 1;
                        }
                        Err(e) => {
                            failed_items.push((t.clone(), e));
                            updated_tracks.push(t);
                        }
                    }
                    processed += 1;
                    if target_count > 1 {
                        let _ = tx_prog.send(AsyncMsg::Progress(processed, target_count, "Parsing".into()));
                    }
                }

                let failed = failed_items.len();
                let (status, is_error) = if cancelled {
                    (format!("Cancelled — parsed {saved} filename(s), {failed} failed"), true)
                } else if failed == 0 {
                    (format!("Parsed tags from {saved} filename(s)"), false)
                } else {
                    (format!("Parsed {saved} filename(s), {failed} failed"), true)
                };
                (updated_tracks, modified_ids, failed_items, status, is_error)
            }));
            match res {
                Ok((updated_tracks, modified_ids, failed_items, status, is_error)) => {
                    let _ = tx.send(AsyncMsg::BatchDone {
                        updated_tracks,
                        modified_ids,
                        failed_items,
                        clear_dirty: false,
                        status,
                        is_error,
                    });
                }
                Err(_) => {
                    let _ = tx.send(AsyncMsg::BatchDone {
                        updated_tracks: fallback_tracks,
                        modified_ids: Vec::new(),
                        failed_items: Vec::new(),
                        clear_dirty: false,
                        status: "Filename parse aborted due to unexpected error".into(),
                        is_error: true,
                    });
                }
            }
        });
    }

    fn spawn_title_case_titles(&mut self, lib: Library, only_ids: Option<HashSet<i64>>) {
        self.last_op = Some(RetryableOp::TitleCaseTitles);
        let tracks = self.tracks.clone();
        let target_count = only_ids.as_ref().map(|s| s.len()).unwrap_or(tracks.len());
        let tx = self.tx.clone();
        let cancel = Arc::clone(&self.cancel);
        cancel.store(false, Ordering::SeqCst);
        self.busy = true;
        self.failed_items.clear();
        self.status = format!("Title-casing 0/{target_count}…");
        self.status_is_error = false;

        let fallback_tracks = tracks.clone();
        thread::spawn(move || {
            let tx_prog = tx.clone();
            let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
                let mut updated_tracks = Vec::with_capacity(tracks.len());
                let mut modified_ids = Vec::new();
                let mut failed_items = Vec::new();
                let mut saved = 0usize;
                let mut processed = 0usize;
                let mut cancelled = false;

                for t in tracks {
                    if let Some(ref filter) = only_ids {
                        if !filter.contains(&t.id) {
                            updated_tracks.push(t);
                            continue;
                        }
                    }
                    if cancel.load(Ordering::Relaxed) {
                        cancelled = true;
                        updated_tracks.push(t);
                        continue;
                    }
                    let cased = to_title_case(&t.title);
                    if cased == t.title {
                        updated_tracks.push(t);
                        processed += 1;
                        continue;
                    }
                    let patch = TagPatch {
                        title: Some(cased),
                        ..Default::default()
                    };
                    match write_tags(Path::new(&t.path), &patch) {
                        Ok(()) => {
                            let mut rescanned = read_tags(Path::new(&t.path), &t.folder);
                            rescanned.id = t.id;
                            rescanned.favorite = t.favorite;
                            rescanned.play_count = t.play_count;
                            rescanned.last_played = t.last_played;
                            rescanned.added = t.added;
                            let _ = lib.upsert_track(&rescanned);
                            modified_ids.push(t.id);
                            updated_tracks.push(rescanned);
                            saved += 1;
                        }
                        Err(e) => {
                            failed_items.push((t.clone(), e));
                            updated_tracks.push(t);
                        }
                    }
                    processed += 1;
                    if target_count > 1 {
                        let _ = tx_prog.send(AsyncMsg::Progress(
                            processed,
                            target_count,
                            "Title-casing".into(),
                        ));
                    }
                }

                let failed = failed_items.len();
                let (status, is_error) = if cancelled {
                    (format!("Cancelled — updated {saved} title(s), {failed} failed"), true)
                } else if failed == 0 {
                    (format!("Title-cased {saved} track title(s)"), false)
                } else {
                    (format!("Title-cased {saved} track(s), {failed} failed"), true)
                };
                (updated_tracks, modified_ids, failed_items, status, is_error)
            }));
            match res {
                Ok((updated_tracks, modified_ids, failed_items, status, is_error)) => {
                    let _ = tx.send(AsyncMsg::BatchDone {
                        updated_tracks,
                        modified_ids,
                        failed_items,
                        clear_dirty: false,
                        status,
                        is_error,
                    });
                }
                Err(_) => {
                    let _ = tx.send(AsyncMsg::BatchDone {
                        updated_tracks: fallback_tracks,
                        modified_ids: Vec::new(),
                        failed_items: Vec::new(),
                        clear_dirty: false,
                        status: "Title Case aborted due to unexpected error".into(),
                        is_error: true,
                    });
                }
            }
        });
    }

    fn spawn_rename_files(
        &mut self,
        lib: Library,
        pattern: String,
        only_ids: Option<HashSet<i64>>,
    ) {
        self.last_op = Some(RetryableOp::RenameFiles {
            pattern: pattern.clone(),
        });
        let tracks = self.tracks.clone();
        let target_count = only_ids.as_ref().map(|s| s.len()).unwrap_or(tracks.len());
        let tx = self.tx.clone();
        let cancel = Arc::clone(&self.cancel);
        cancel.store(false, Ordering::SeqCst);
        self.busy = true;
        self.failed_items.clear();
        self.status = format!("Renaming 0/{target_count}…");
        self.status_is_error = false;

        let fallback_tracks = tracks.clone();
        thread::spawn(move || {
            let tx_prog = tx.clone();
            let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
                let mut updated_tracks = Vec::with_capacity(tracks.len());
                let mut modified_ids = Vec::new();
                let mut failed_items = Vec::new();
                let mut renamed = 0usize;
                let mut skipped = 0usize;
                let mut processed = 0usize;
                let mut cancelled = false;

                for mut t in tracks {
                    if let Some(ref filter) = only_ids {
                        if !filter.contains(&t.id) {
                            updated_tracks.push(t);
                            continue;
                        }
                    }
                    if cancel.load(Ordering::Relaxed) {
                        cancelled = true;
                        updated_tracks.push(t);
                        continue;
                    }
                    if t.source != "local" {
                        updated_tracks.push(t);
                        continue;
                    }
                    let p = Path::new(&t.path).to_path_buf();
                    if let (Some(parent), Some(ext)) = (p.parent(), p.extension().and_then(|e| e.to_str())) {
                        let parent_len = parent.to_string_lossy().chars().count();
                        let max_stem = 245usize.saturating_sub(parent_len + ext.len() + 2);
                        let stem = filename_from_tags_bounded(&t, &pattern, max_stem);
                        if !stem.is_empty() {
                            let dest = parent.join(format!("{stem}.{ext}"));
                            #[cfg(windows)]
                            let same_ci = dest
                                .to_string_lossy()
                                .eq_ignore_ascii_case(&p.to_string_lossy());
                            #[cfg(not(windows))]
                            let same_ci = false;

                            if dest == p {
                                updated_tracks.push(t);
                            } else if dest.exists() && !same_ci {
                                skipped += 1;
                                updated_tracks.push(t);
                            } else {
                                match std::fs::rename(&p, &dest) {
                                    Ok(()) => {
                                        let new_path = dest.to_string_lossy().to_string();
                                        let old_lrc = p.with_extension("lrc");
                                        let new_lrc = dest.with_extension("lrc");
                                        let moved_lrc = old_lrc.exists()
                                            && (!new_lrc.exists() || same_ci)
                                            && std::fs::rename(&old_lrc, &new_lrc).is_ok();
                                        match lib.update_track_path(t.id, &new_path) {
                                            Ok(()) => {
                                                t.path = new_path;
                                                modified_ids.push(t.id);
                                                renamed += 1;
                                            }
                                            Err(e) => {
                                                let _ = std::fs::rename(&dest, &p);
                                                if moved_lrc {
                                                    let _ = std::fs::rename(&new_lrc, &old_lrc);
                                                }
                                                failed_items.push((t.clone(), e));
                                            }
                                        }
                                        updated_tracks.push(t);
                                    }
                                    Err(e) => {
                                        failed_items.push((t.clone(), format!("rename failed: {e}")));
                                        updated_tracks.push(t);
                                    }
                                }
                            }
                        } else {
                            skipped += 1;
                            updated_tracks.push(t);
                        }
                    } else {
                        updated_tracks.push(t);
                    }
                    processed += 1;
                    if target_count > 1 {
                        let _ = tx_prog.send(AsyncMsg::Progress(processed, target_count, "Renaming".into()));
                    }
                }

                let failed = failed_items.len();
                let mut parts = Vec::new();
                if cancelled {
                    parts.push(format!("Cancelled — renamed {renamed} file(s)"));
                } else {
                    parts.push(format!("Renamed {renamed} file(s)"));
                }
                if skipped > 0 {
                    parts.push(format!("{skipped} skipped (exists/empty)"));
                }
                if failed > 0 {
                    parts.push(format!("{failed} failed"));
                }
                let status = parts.join(", ");
                let is_error = cancelled || failed > 0;
                (updated_tracks, modified_ids, failed_items, status, is_error)
            }));
            match res {
                Ok((updated_tracks, modified_ids, failed_items, status, is_error)) => {
                    let _ = tx.send(AsyncMsg::BatchDone {
                        updated_tracks,
                        modified_ids,
                        failed_items,
                        clear_dirty: false,
                        status,
                        is_error,
                    });
                }
                Err(_) => {
                    let _ = tx.send(AsyncMsg::BatchDone {
                        updated_tracks: fallback_tracks,
                        modified_ids: Vec::new(),
                        failed_items: Vec::new(),
                        clear_dirty: false,
                        status: "Rename aborted due to unexpected error".into(),
                        is_error: true,
                    });
                }
            }
        });
    }
}

/// Natural sort comparator so `2 - Song.mp3` sorts before `10 - Song.mp3`.
fn natural_cmp(a: &str, b: &str) -> CmpOrdering {
    let mut ia = a.chars().peekable();
    let mut ib = b.chars().peekable();
    loop {
        match (ia.peek(), ib.peek()) {
            (None, None) => return CmpOrdering::Equal,
            (None, Some(_)) => return CmpOrdering::Less,
            (Some(_), None) => return CmpOrdering::Greater,
            (Some(&ca), Some(&cb)) if ca.is_ascii_digit() && cb.is_ascii_digit() => {
                let mut na = String::new();
                while let Some(&c) = ia.peek() {
                    if c.is_ascii_digit() {
                        na.push(c);
                        ia.next();
                    } else {
                        break;
                    }
                }
                let mut nb = String::new();
                while let Some(&c) = ib.peek() {
                    if c.is_ascii_digit() {
                        nb.push(c);
                        ib.next();
                    } else {
                        break;
                    }
                }
                let va = na.trim_start_matches('0');
                let vb = nb.trim_start_matches('0');
                let ord = va
                    .len()
                    .cmp(&vb.len())
                    .then_with(|| va.cmp(vb))
                    .then_with(|| na.len().cmp(&nb.len()));
                if ord != CmpOrdering::Equal {
                    return ord;
                }
            }
            (Some(&ca), Some(&cb)) => {
                let ord = ca.to_ascii_lowercase().cmp(&cb.to_ascii_lowercase());
                if ord != CmpOrdering::Equal {
                    return ord;
                }
                ia.next();
                ib.next();
            }
        }
    }
}

fn build_autonumber_groups(tracks: &[Track], lib: &Library) -> Vec<AutoNumberGroup> {
    let mut map: BTreeMap<(String, String, String, i32), Vec<&Track>> = BTreeMap::new();
    for t in tracks {
        let dir = Path::new(&t.path)
            .parent()
            .map(|p| p.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        let aa = t.albumartist.trim().to_ascii_lowercase();
        let alb = t.album.trim().to_ascii_lowercase();
        map.entry((dir, aa, alb, t.disc)).or_default().push(t);
    }
    let mut groups = Vec::with_capacity(map.len());
    for ((_, _, _, disc), mut items) in map {
        items.sort_by(|a, b| {
            let a_zero = a.track <= 0;
            let b_zero = b.track <= 0;
            a_zero
                .cmp(&b_zero)
                .then_with(|| a.track.cmp(&b.track))
                .then_with(|| {
                    let af = Path::new(&a.path)
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("");
                    let bf = Path::new(&b.path)
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("");
                    natural_cmp(af, bf)
                })
        });
        let first = items[0];
        let (db_count, db_max) = match (!first.album.trim().is_empty(), Path::new(&first.path).parent()) {
            (true, Some(dir)) => {
                lib.album_track_count_and_max(&first.folder, dir, &first.album, &first.albumartist, disc)
            }
            _ => (items.len(), 0),
        };
        let album_total = db_count.max(items.len());
        let is_partial = album_total > items.len();
        let alb_display = if first.album.trim().is_empty() {
            "(No Album)".to_string()
        } else {
            first.album.clone()
        };
        let label = if disc > 0 {
            format!("{alb_display} (Disc {disc})")
        } else {
            alb_display
        };
        let file_names = items
            .iter()
            .map(|t| {
                Path::new(&t.path)
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or(&t.title)
                    .to_string()
            })
            .collect();
        groups.push(AutoNumberGroup {
            label,
            track_ids: items.iter().map(|t| t.id).collect(),
            file_names,
            album_total,
            existing_max: db_max,
            is_partial,
        });
    }
    groups
}

fn patch_is_empty(p: &TagPatch) -> bool {
    p.title.is_none()
        && p.artist.is_none()
        && p.albumartist.is_none()
        && p.album.is_none()
        && p.genre.is_none()
        && p.year.is_none()
        && p.track.is_none()
        && p.tracktotal.is_none()
        && p.disc.is_none()
        && p.disctotal.is_none()
        && p.composer.is_none()
        && p.comment.is_none()
        && p.lyrics.is_none()
        && p.artwork.is_none()
}

/// Smart Title Case: preserves short all-caps tokens & slash acronyms (e.g. AC/DC, DJ, II, UK, OST),
/// keeps English small connector words lowercase except at start/end, and preserves original spacing.
fn to_title_case(s: &str) -> String {
    const SMALL_WORDS: &[&str] = &[
        "a", "an", "the", "and", "but", "or", "nor", "for", "of", "in", "on", "at", "to", "by",
        "vs", "feat", "ft",
    ];
    let mut tokens: Vec<(bool, String)> = Vec::new();
    let mut cur = String::new();
    let mut cur_ws: Option<bool> = None;
    for ch in s.chars() {
        let is_ws = ch.is_whitespace();
        if cur_ws == Some(is_ws) {
            cur.push(ch);
        } else {
            if let Some(ws) = cur_ws {
                tokens.push((ws, std::mem::take(&mut cur)));
            }
            cur.push(ch);
            cur_ws = Some(is_ws);
        }
    }
    if let Some(ws) = cur_ws {
        tokens.push((ws, cur));
    }

    let word_indices: Vec<usize> = tokens
        .iter()
        .enumerate()
        .filter_map(|(i, (ws, _))| (!ws).then_some(i))
        .collect();
    let first_word = word_indices.first().copied();
    let last_word = word_indices.last().copied();

    let mut out = String::with_capacity(s.len());
    for (idx, (is_ws, tok)) in tokens.into_iter().enumerate() {
        if is_ws {
            out.push_str(&tok);
            continue;
        }
        let letters: Vec<char> = tok.chars().filter(|c| c.is_alphabetic()).collect();
        let all_upper = !letters.is_empty() && letters.iter().all(|c| c.is_uppercase());
        if all_upper && (letters.len() <= 4 || tok.contains('/')) {
            out.push_str(&tok);
            continue;
        }
        let lower = tok.to_lowercase();
        let edge = Some(idx) == first_word || Some(idx) == last_word;
        if !edge && SMALL_WORDS.contains(&lower.as_str()) {
            out.push_str(&lower);
            continue;
        }
        let mut cap_done = false;
        for ch in lower.chars() {
            if !cap_done && ch.is_alphabetic() {
                for uc in ch.to_uppercase() {
                    out.push(uc);
                }
                cap_done = true;
            } else {
                out.push(ch);
            }
        }
    }
    out
}
