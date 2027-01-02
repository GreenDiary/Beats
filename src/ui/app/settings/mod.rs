//! Settings tabs (Audio, Equalizer, Library, Lyrics, Streaming, Shortcuts) and About view.

mod about;
mod audio;
mod backup;
mod eq;
mod library;
mod lyrics;
mod shortcuts;
mod streaming;
mod widgets;

use super::*;

impl BeatsApp {
    pub(super) fn show_settings(&mut self, ui: &mut Ui, tab: SettingsTab) {
        paint_nothing_text(ui, "Settings", 18.0, ACCENT_WHITE);
        ui.add_space(10.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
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
                    if t == SettingsTab::Audio {
                        self.output_devices = list_output_devices();
                        self.last_dev_refresh = Instant::now();
                    }
                }
            }
        });
        ui.add_space(14.0);

        let mut changed = false;
        let full_w = (ui.available_width() - 12.0).max(200.0);
        let content_w = full_w.min(860.0);

        ScrollArea::vertical()
            .id_salt("settings_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_min_width(full_w);
                match tab {
                    SettingsTab::Audio => changed |= self.show_settings_audio(ui, content_w),
                    SettingsTab::Eq => changed |= self.show_settings_eq(ui, full_w),
                    SettingsTab::Library => changed |= self.show_settings_library(ui, content_w),
                    SettingsTab::Lyrics => changed |= self.show_settings_lyrics(ui, content_w),
                    SettingsTab::Streaming => changed |= self.show_settings_streaming(ui, content_w),
                    SettingsTab::Shortcuts => self.show_settings_shortcuts(ui, content_w),
                }
                ui.add_space(20.0);
            });

        if changed {
            self.settings_dirty_at = Some(Instant::now());
            self.player.sync_settings(&self.settings);
        }
    }
}
