//! YouTube and YouTube Music streaming discovery and import view.

use super::*;

impl BeatsApp {
    pub(super) fn show_stream_page(&mut self, ui: &mut Ui, service: &str) {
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

}
