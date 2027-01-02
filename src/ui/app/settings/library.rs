//! Settings — Library scanning, watch folders, and backup tab.

use super::super::*;
use super::widgets::*;

impl BeatsApp {
    pub(super) fn show_settings_library(&mut self, ui: &mut Ui, content_w: f32) -> bool {
        let mut changed = false;
        settings_card(ui, content_w, "STARTUP & MONITORING", |ui| {
            changed |= setting_toggle_row(
                ui,
                "Scan watched folders on startup",
                Some("Automatically detect new or modified tracks when Beats launches."),
                &mut self.settings.scan_on_start,
            );
            settings_divider(ui);
            if setting_toggle_row(
                ui,
                "Watch folders for live changes",
                Some("Update your library automatically as files are added or removed."),
                &mut self.settings.watch_folders,
            ) {
                self.scanner.refresh_watch(self.settings.watch_folders);
                changed = true;
            }
            settings_divider(ui);
            changed |= setting_toggle_row(
                ui,
                "Resume playback queue on startup",
                Some("Restore your previous track and queue when reopening Beats."),
                &mut self.settings.resume_session,
            );
        });

        ui.add_space(12.0);

        settings_card(ui, content_w, "MAINTENANCE", |ui| {
            let row_w = ui.available_width();
            if row_w >= 460.0 {
                let left_w = (row_w - 190.0).max(120.0);
                ui.horizontal(|ui| {
                    ui.set_width(row_w);
                    setting_label_block(
                        ui,
                        left_w,
                        "Library index",
                        Some("Rescan all watched folders for new audio files and updated metadata."),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if pill_button(ui, "Rescan All Folders", true).clicked() {
                            self.scanner.scan_all();
                        }
                    });
                });
            } else {
                setting_label_block(
                    ui,
                    row_w,
                    "Library index",
                    Some("Rescan all watched folders for new audio files and updated metadata."),
                );
                ui.add_space(6.0);
                if pill_button(ui, "Rescan All Folders", true).clicked() {
                    self.scanner.scan_all();
                }
            }

            settings_divider(ui);

            if row_w >= 460.0 {
                let left_w = (row_w - 190.0).max(120.0);
                ui.horizontal(|ui| {
                    ui.set_width(row_w);
                    setting_label_block(
                        ui,
                        left_w,
                        "Play history & stats",
                        Some("Clear play counts and listening history across your library."),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if header_action_button(ui, "Reset Play Stats", false, true)
                            .clicked()
                        {
                            self.lib.reset_stats();
                            self.toast("Play counts & history cleared");
                        }
                    });
                });
            } else {
                setting_label_block(
                    ui,
                    row_w,
                    "Play history & stats",
                    Some("Clear play counts and listening history across your library."),
                );
                ui.add_space(6.0);
                if header_action_button(ui, "Reset Play Stats", false, true).clicked()
                {
                    self.lib.reset_stats();
                    self.toast("Play counts & history cleared");
                }
            }
        });
        changed
    }
}
