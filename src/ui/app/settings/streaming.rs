//! Settings — Streaming binaries, YouTube, and Spotify credentials tab.

use super::super::*;
use super::widgets::*;

impl BeatsApp {
    pub(super) fn show_settings_streaming(&mut self, ui: &mut Ui, content_w: f32) -> bool {
        let mut changed = false;
        let ytdlp_ok = self.cached_ytdlp.clone();
        let ffmpeg_ok = self.cached_ffmpeg.clone();
        let js_ok = self.cached_js_runtime.clone();

        settings_card(
            ui,
            content_w,
            "EXTERNAL RUNTIME TOOLS",
            |ui| {
                let row_w = ui.available_width();

                let wide_tools = row_w >= 560.0;

                // yt-dlp row
                if wide_tools {
                    ui.horizontal(|ui| {
                        ui.set_width(row_w);
                        ui.label(RichText::new("yt-dlp").strong().color(TEXT_PRIMARY));
                        if ytdlp_ok.is_some() {
                            status_badge(ui, "INSTALLED", ACCENT_GREEN);
                        } else {
                            status_badge(ui, "NOT INSTALLED", ACCENT_RED);
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                            if ytdlp_ok.is_none() {
                                if chip_button(ui, "Official Source", false).clicked() {
                                    let _ = open::that(YTDLP_OFFICIAL_URL);
                                }
                                let lbl = if self.ytdlp_downloading {
                                    "Downloading…"
                                } else {
                                    "Download yt-dlp (Official)"
                                };
                                if pill_button(ui, lbl, true).clicked()
                                    && !self.ytdlp_downloading
                                {
                                    self.ytdlp_downloading = true;
                                    let tx = self.bg_tx.clone();
                                    self.toast("Downloading official yt-dlp.exe…");
                                    thread::spawn(move || {
                                        let _ = tx.send(BgResult::YtDlpInstall(
                                            download_ytdlp_binary(),
                                        ));
                                    });
                                }
                            } else {
                                let lbl = if self.ytdlp_downloading {
                                    "Updating…"
                                } else {
                                    "Update yt-dlp"
                                };
                                if chip_button(ui, lbl, false).clicked()
                                    && !self.ytdlp_downloading
                                {
                                    self.ytdlp_downloading = true;
                                    let tx = self.bg_tx.clone();
                                    self.toast("Updating yt-dlp.exe to latest release…");
                                    thread::spawn(move || {
                                        let _ = tx.send(BgResult::YtDlpInstall(
                                            download_ytdlp_binary(),
                                        ));
                                    });
                                }
                            }
                        });
                    });
                } else {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("yt-dlp").strong().color(TEXT_PRIMARY));
                        if ytdlp_ok.is_some() {
                            status_badge(ui, "INSTALLED", ACCENT_GREEN);
                        } else {
                            status_badge(ui, "NOT INSTALLED", ACCENT_RED);
                        }
                    });
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                        if ytdlp_ok.is_none() {
                            let lbl = if self.ytdlp_downloading {
                                "Downloading…"
                            } else {
                                "Download yt-dlp (Official)"
                            };
                            if pill_button(ui, lbl, true).clicked()
                                && !self.ytdlp_downloading
                            {
                                self.ytdlp_downloading = true;
                                let tx = self.bg_tx.clone();
                                self.toast("Downloading official yt-dlp.exe…");
                                thread::spawn(move || {
                                    let _ = tx.send(BgResult::YtDlpInstall(
                                        download_ytdlp_binary(),
                                    ));
                                });
                            }
                            if chip_button(ui, "Official Source", false).clicked() {
                                let _ = open::that(YTDLP_OFFICIAL_URL);
                            }
                        } else {
                            let lbl = if self.ytdlp_downloading {
                                "Updating…"
                            } else {
                                "Update yt-dlp"
                            };
                            if chip_button(ui, lbl, false).clicked()
                                && !self.ytdlp_downloading
                            {
                                self.ytdlp_downloading = true;
                                let tx = self.bg_tx.clone();
                                self.toast("Updating yt-dlp.exe to latest release…");
                                thread::spawn(move || {
                                    let _ = tx.send(BgResult::YtDlpInstall(
                                        download_ytdlp_binary(),
                                    ));
                                });
                            }
                        }
                    });
                }
                if let Some(ref path) = ytdlp_ok {
                    ui.add_space(3.0);
                    ui.add(
                        egui::Label::new(
                            RichText::new(path)
                                .monospace()
                                .small()
                                .color(TEXT_MUTED),
                        )
                        .wrap(),
                    );
                }

                settings_divider(ui);

                // ffmpeg row
                if wide_tools {
                    ui.horizontal(|ui| {
                        ui.set_width(row_w);
                        ui.label(RichText::new("FFmpeg").strong().color(TEXT_PRIMARY));
                        if ffmpeg_ok.is_some() {
                            status_badge(ui, "INSTALLED", ACCENT_GREEN);
                        } else {
                            status_badge(ui, "NOT INSTALLED", ACCENT_RED);
                        }
                        if ffmpeg_ok.is_none() {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                                if chip_button(ui, "Official Source", false).clicked() {
                                    let _ = open::that(FFMPEG_OFFICIAL_URL);
                                }
                                let lbl = if self.ffmpeg_downloading {
                                    "Downloading…"
                                } else {
                                    "Download FFmpeg (Official)"
                                };
                                if pill_button(ui, lbl, true).clicked()
                                    && !self.ffmpeg_downloading
                                {
                                    self.ffmpeg_downloading = true;
                                    let tx = self.bg_tx.clone();
                                    self.toast("Downloading official FFmpeg essentials…");
                                    thread::spawn(move || {
                                        let _ = tx.send(BgResult::FfmpegInstall(
                                            download_ffmpeg_binary(),
                                        ));
                                    });
                                }
                            });
                        }
                    });
                } else {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("FFmpeg").strong().color(TEXT_PRIMARY));
                        if ffmpeg_ok.is_some() {
                            status_badge(ui, "INSTALLED", ACCENT_GREEN);
                        } else {
                            status_badge(ui, "NOT INSTALLED", ACCENT_RED);
                        }
                    });
                    if ffmpeg_ok.is_none() {
                        ui.add_space(6.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                            let lbl = if self.ffmpeg_downloading {
                                "Downloading…"
                            } else {
                                "Download FFmpeg (Official)"
                            };
                            if pill_button(ui, lbl, true).clicked()
                                && !self.ffmpeg_downloading
                            {
                                self.ffmpeg_downloading = true;
                                let tx = self.bg_tx.clone();
                                self.toast("Downloading official FFmpeg essentials…");
                                thread::spawn(move || {
                                    let _ = tx.send(BgResult::FfmpegInstall(
                                        download_ffmpeg_binary(),
                                    ));
                                });
                            }
                            if chip_button(ui, "Official Source", false).clicked() {
                                let _ = open::that(FFMPEG_OFFICIAL_URL);
                            }
                        });
                    }
                }
                if let Some(ref path) = ffmpeg_ok {
                    ui.add_space(3.0);
                    ui.add(
                        egui::Label::new(
                            RichText::new(path)
                                .monospace()
                                .small()
                                .color(TEXT_MUTED),
                        )
                        .wrap(),
                    );
                }

                settings_divider(ui);

                // js runtime row
                if wide_tools {
                    ui.horizontal(|ui| {
                        ui.set_width(row_w);
                        ui.label(
                            RichText::new("JS Runtime").strong().color(TEXT_PRIMARY),
                        );
                        if let Some((ref rt, _)) = js_ok {
                            status_badge(ui, &rt.to_uppercase(), ACCENT_GREEN);
                        } else {
                            status_badge(ui, "NOT INSTALLED", ACCENT_RED);
                        }
                        if js_ok.is_none() {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                                if chip_button(ui, "Official Source", false).clicked() {
                                    let _ = open::that(DENO_OFFICIAL_URL);
                                }
                                let lbl = if self.deno_downloading {
                                    "Downloading…"
                                } else {
                                    "Download Deno (Official)"
                                };
                                if pill_button(ui, lbl, true).clicked()
                                    && !self.deno_downloading
                                {
                                    self.deno_downloading = true;
                                    let tx = self.bg_tx.clone();
                                    self.toast("Downloading official Deno runtime…");
                                    thread::spawn(move || {
                                        let _ = tx.send(BgResult::DenoInstall(
                                            download_deno_binary(),
                                        ));
                                    });
                                }
                            });
                        }
                    });
                } else {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("JS Runtime").strong().color(TEXT_PRIMARY),
                        );
                        if let Some((ref rt, _)) = js_ok {
                            status_badge(ui, &rt.to_uppercase(), ACCENT_GREEN);
                        } else {
                            status_badge(ui, "NOT INSTALLED", ACCENT_RED);
                        }
                    });
                    if js_ok.is_none() {
                        ui.add_space(6.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                            let lbl = if self.deno_downloading {
                                "Downloading…"
                            } else {
                                "Download Deno (Official)"
                            };
                            if pill_button(ui, lbl, true).clicked()
                                && !self.deno_downloading
                            {
                                self.deno_downloading = true;
                                let tx = self.bg_tx.clone();
                                self.toast("Downloading official Deno runtime…");
                                thread::spawn(move || {
                                    let _ = tx.send(BgResult::DenoInstall(
                                        download_deno_binary(),
                                    ));
                                });
                            }
                            if chip_button(ui, "Official Source", false).clicked() {
                                let _ = open::that(DENO_OFFICIAL_URL);
                            }
                        });
                    }
                }
                ui.add_space(3.0);
                let js_sub = js_ok
                    .as_ref()
                    .map(|(rt, p)| format!("{rt} ({p})"))
                    .unwrap_or_else(|| {
                        "Recommended for YouTube streaming (Deno, Node.js, QuickJS, or Bun)".into()
                    });
                ui.add(
                    egui::Label::new(
                        RichText::new(js_sub)
                            .monospace()
                            .small()
                            .color(TEXT_MUTED),
                    )
                    .wrap(),
                );

                ui.add_space(10.0);
                ui.add(
                    egui::Label::new(
                        RichText::new("YouTube streaming uses yt-dlp + FFmpeg + a JS runtime (auto-detected from PATH or the Beats folder). Local playback uses built-in Symphonia decoders and requires no external tools.")
                            .small()
                            .color(TEXT_MUTED),
                    )
                    .wrap(),
                );
            },
        );

        ui.add_space(12.0);

        settings_card(ui, content_w, "DOWNLOADS & SYNC", |ui| {
            let dl_dir = self.settings.resolved_download_dir();
            ui.label(RichText::new("Download location").color(TEXT_PRIMARY));
            ui.add_space(6.0);
            egui::Frame::none()
                .fill(SURFACE_PANEL)
                .stroke(Stroke::NONE)
                .rounding(Rounding::same(8.0))
                .inner_margin(egui::Margin::symmetric(12.0, 8.0))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width().max(120.0));
                    ui.add(
                        egui::Label::new(
                            RichText::new(dl_dir.to_string_lossy().to_string())
                                .monospace()
                                .small()
                                .color(ACCENT_WHITE),
                        )
                        .wrap(),
                    );
                });
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                if pill_button(ui, "Choose Folder…", true).clicked() {
                    if let Some(dir) =
                        rfd::FileDialog::new().set_directory(&dl_dir).pick_folder()
                    {
                        self.settings.download_dir =
                            dir.to_string_lossy().to_string();
                        changed = true;
                        self.toast("Download folder updated");
                    }
                }
                if pill_button(ui, "Open Folder", false).clicked() {
                    let _ = open::that(&dl_dir);
                }
                if !self.settings.download_dir.is_empty()
                    && pill_button(ui, "Reset Default", false).clicked()
                {
                    self.settings.download_dir.clear();
                    changed = true;
                    self.toast(r"Download folder reset to Music\Beats Downloads");
                }
            });

            settings_divider(ui);

            changed |= setting_pills_row(
                ui,
                "Download format",
                Some("Preferred container/codec for offline downloads."),
                &mut self.settings.download_format,
                &[
                    ("m4a", "M4A"),
                    ("mp3", "MP3"),
                    ("opus", "OPUS"),
                    ("flac", "FLAC"),
                    ("native", "NATIVE"),
                ],
            );

            settings_divider(ui);

            changed |= setting_pills_row(
                ui,
                "Browser cookies",
                Some("Use browser session cookies for age-restricted or member streams."),
                &mut self.settings.ytdlp_cookies,
                &[
                    ("none", "None"),
                    ("chrome", "Chrome"),
                    ("edge", "Edge"),
                    ("firefox", "Firefox"),
                    ("brave", "Brave"),
                ],
            );

            settings_divider(ui);

            changed |= setting_toggle_row(
                ui,
                "Auto-download new tracks on playlist sync",
                Some("Automatically save newly added tracks when syncing external playlists."),
                &mut self.settings.playlist_autodownload,
            );
        });

        ui.add_space(12.0);

        settings_card(ui, content_w, "SPOTIFY API (OPTIONAL)", |ui| {
            ui.add(
                egui::Label::new(
                    RichText::new("Only needed for importing Spotify playlists with more than 100 tracks.")
                        .small()
                        .color(TEXT_MUTED),
                )
                .wrap(),
            );
            ui.add_space(10.0);
            changed |= setting_input_row(
                ui,
                "Client ID",
                &mut self.settings.spotify_client_id,
                "Enter Spotify Client ID",
                false,
            );
            ui.add_space(8.0);
            changed |= setting_input_row(
                ui,
                "Client Secret",
                &mut self.settings.spotify_client_secret,
                "Enter Spotify Client Secret",
                true,
            );
        });
        changed
    }
}
