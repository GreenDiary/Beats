//! About Beats view and diagnostics export trigger.

use super::super::*;
use super::widgets::*;

impl BeatsApp {
    pub(in crate::ui::app) fn show_about(&mut self, ui: &mut Ui) {
        let upd_status = crate::platform::updater::current_status();
        ScrollArea::vertical().id_salt("about_scroll").auto_shrink([false, false]).show(ui, |ui| {
            let content_w = (ui.available_width() - 12.0).max(200.0);
            ui.vertical_centered(|ui| {
                ui.add_space(16.0);
                if let Some(ref tex) = self.logo_tex {
                    ui.add(egui::Image::new(tex).max_size(vec2(84.0, 84.0)).rounding(18.0));
                }
                ui.add_space(10.0);
                ui.label(RichText::new(APP_NAME).size(26.0).strong().color(ACCENT_WHITE));
                ui.add_space(4.0);
                ui.label(RichText::new(format!("v{APP_VERSION}")).size(13.5).color(TEXT_SECONDARY));
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    let avail = ui.available_width();
                    let row_w = 276.0_f32.min(avail);
                    ui.add_space(((avail - row_w) * 0.5).max(0.0));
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
                    ui.add_space(8.0);
                    if pill_button(ui, "Open GitHub", false).clicked() {
                        let _ = open::that(APP_REPO);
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
            settings_card(ui, content_w, "LEGAL & LICENSING", |ui| {
                let row_w = ui.available_width();
                for (idx, (heading, body)) in [
                    (
                        "Software License",
                        "MIT License — free and open-source software distributed without warranty.",
                    ),
                    (
                        "Audio & UI Engine",
                        "Native Rust audio and interface stack powered by Symphonia, Opus-Pure, Rodio, CPAL, Lofty, RustFFT, SQLite, and egui/eframe.",
                    ),
                    (
                        "External Media Tools",
                        "Beats does not bundle or redistribute yt-dlp or FFmpeg. Optional streaming, format conversion, and offline downloads use binaries installed independently from their official sources.",
                    ),
                    (
                        "Privacy & Storage",
                        "All library databases, playback history, lyrics caches, and preferences remain strictly local on your device. No telemetry or analytics are collected.",
                    ),
                ]
                .iter()
                .enumerate()
                {
                    if idx > 0 {
                        settings_divider(ui);
                    }
                    setting_label_block(ui, row_w, heading, Some(body));
                }
            });

            ui.add_space(14.0);
            settings_card(ui, content_w, "BACKUP & DIAGNOSTICS", |ui| {
                ui.add(
                    egui::Label::new(
                        RichText::new(
                            "Export or restore settings, favorites, and playlists as JSON, or save a local diagnostics summary.",
                        )
                        .small()
                        .color(TEXT_MUTED),
                    )
                    .wrap(),
                );
                ui.add_space(12.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                    if pill_button(ui, "Export Backup", true).clicked() {
                        self.export_backup();
                    }
                    if pill_button(ui, "Import Backup", false).clicked() {
                        self.import_backup();
                    }
                    if pill_button(ui, "Export Diagnostics", false).clicked() {
                        self.export_diagnostics();
                    }
                });
            });
            ui.add_space(12.0);
        });
    }
}
