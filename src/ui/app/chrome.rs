//! Window chrome: custom titlebar, collapsible sidebar, and bottom player bar.

use super::*;

impl BeatsApp {
    pub(super) fn show_titlebar(&mut self, ctx: &Context) {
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

                        let pill_w = (ui.available_width() - 4.0).max(116.0);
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
                                let inner_w = (pill_w - 28.0).max(76.0);
                                ui.set_width(inner_w);
                                ui.set_max_width(inner_w);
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
                                    let clear_reserve = if has_text {
                                        20.0 + ui.spacing().item_spacing.x + 2.0
                                    } else {
                                        0.0
                                    };
                                    let edit_w = (ui.available_width() - clear_reserve).max(40.0);
                                    let search_resp = ui.add_sized(
                                        vec2(edit_w, 22.0),
                                        egui::TextEdit::singleline(&mut self.global_search)
                                            .id(search_id)
                                            .desired_width(edit_w)
                                            .clip_text(true)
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

    pub(super) fn show_sidebar(&mut self, ctx: &Context) {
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

    pub(super) fn show_player_bar(&mut self, ctx: &Context) {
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

}
