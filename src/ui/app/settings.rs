//! Settings tabs (Audio, Equalizer, Library, Lyrics, Streaming, Shortcuts) and About view.

use super::*;

impl BeatsApp {
    pub(super) fn show_settings(&mut self, ui: &mut Ui, tab: SettingsTab) {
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
                    if excl_on {
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("Crossfade, fade-in/out, leveling, and DSP controls are bypassed in WASAPI Exclusive Mode for true bit-perfect output.")
                                .small()
                                .color(ACCENT_GREEN),
                        );
                    }
                    ui.add_enabled_ui(!excl_on, |ui| {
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
                });
            }
            SettingsTab::Eq => {
                let excl_on = self.player.engine.is_exclusive_active();
                if excl_on {
                    ui.label(
                        RichText::new("Equalizer bypassed while WASAPI Exclusive Mode (Bit-Perfect) is active.")
                            .small()
                            .color(ACCENT_GREEN),
                    );
                    ui.add_space(6.0);
                }
                card_frame().show(ui, |ui| {
                    ui.add_enabled_ui(!excl_on, |ui| {
                    let is_flat = self.settings.eq_gains.iter().all(|g| g.abs() < 0.05)
                        && self.settings.eq_preamp.abs() < 0.05
                        && self.settings.bass_boost.abs() < 0.05;
                    let mut reset_eq = false;
                    if ui.available_width() >= 340.0 {
                        ui.horizontal(|ui| {
                            changed |= ui.checkbox(&mut self.settings.eq_enabled, "Enable 10-Band Parametric EQ").changed();
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if chip_button(ui, "Reset Flat", is_flat).clicked() {
                                    reset_eq = true;
                                }
                            });
                        });
                    } else {
                        changed |= ui.checkbox(&mut self.settings.eq_enabled, "Enable 10-Band Parametric EQ").changed();
                        ui.add_space(4.0);
                        if chip_button(ui, "Reset Flat", is_flat).clicked() {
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
                            if name == "Flat" {
                                continue;
                            }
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
                                if beats_vslider(ui, &mut self.settings.eq_gains[i], -12.0..=12.0, 140.0).changed() {
                                    self.settings.eq_preset = "Custom".into();
                                    changed = true;
                                }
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
                    changed |= ui.checkbox(&mut self.settings.online_lyrics, "Auto-fetch lyrics online (LRCLIB · Unison)").changed();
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

    pub(super) fn show_about(&mut self, ui: &mut Ui) {
        const LICENSE_TEXT: &str = include_str!("../../../LICENSE");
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
