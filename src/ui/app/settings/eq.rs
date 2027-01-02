//! Settings — Parametric Equalizer tab.

use super::super::*;
use super::widgets::*;

impl BeatsApp {
    pub(super) fn show_settings_eq(&mut self, ui: &mut Ui, eq_w: f32) -> bool {
        let mut changed = false;
        let excl_on = self.settings.exclusive_mode || self.player.engine.is_exclusive_active();

        let inner_w = (eq_w - 36.0).max(200.0);
        egui::Frame::none()
            .fill(SURFACE_CARD)
            .stroke(Stroke::NONE)
            .rounding(Rounding::same(12.0))
            .inner_margin(egui::Margin::symmetric(18.0, 16.0))
            .show(ui, |ui| {
                ui.set_width(inner_w);
                ui.add_enabled_ui(!excl_on, |ui| {
                    let is_flat = self.settings.eq_gains.iter().all(|g| g.abs() < 0.05)
                        && self.settings.eq_preamp.abs() < 0.05
                        && self.settings.bass_boost.abs() < 0.05;
                    let mut reset_eq = false;

                    if inner_w >= 340.0 {
                        ui.horizontal(|ui| {
                            ui.set_width(inner_w);
                            changed |= beats_toggle(ui, &mut self.settings.eq_enabled).changed();
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new("10-Band Parametric EQ")
                                    .strong()
                                    .color(TEXT_PRIMARY),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if chip_button(ui, "Reset Flat", is_flat).clicked() {
                                    reset_eq = true;
                                }
                            });
                        });
                    } else {
                        ui.horizontal(|ui| {
                            changed |= beats_toggle(ui, &mut self.settings.eq_enabled).changed();
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new("10-Band Parametric EQ")
                                    .strong()
                                    .color(TEXT_PRIMARY),
                            );
                        });
                        ui.add_space(6.0);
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

                    ui.add_space(12.0);
                    paint_eq_curve(
                        ui,
                        &self.settings.eq_gains,
                        self.settings.eq_preamp,
                        self.settings.bass_boost,
                    );
                    ui.add_space(12.0);

                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                        for &(name, gains) in EQ_PRESETS {
                            if name == "Flat" {
                                continue;
                            }
                            if chip_button(ui, name, self.settings.eq_preset == name)
                                .clicked()
                            {
                                self.settings.eq_preset = name.into();
                                self.settings.eq_gains = gains;
                                self.settings.eq_enabled = true;
                                changed = true;
                            }
                        }
                    });
                    ui.add_space(12.0);

                    egui::Frame::none()
                        .fill(SURFACE_PANEL)
                        .stroke(Stroke::NONE)
                        .rounding(Rounding::same(10.0))
                        .inner_margin(egui::Margin::symmetric(8.0, 12.0))
                        .show(ui, |ui| {
                            ScrollArea::horizontal()
                                .id_salt("eq_bands_scroll")
                                .auto_shrink([false, true])
                                .show(ui, |ui| {
                                    ui.set_min_width(360.0);
                                    ui.columns(10, |cols| {
                                for i in 0..10 {
                                    cols[i].vertical_centered(|ui| {
                                        ui.label(
                                            RichText::new(format!(
                                                "{:+.0}",
                                                self.settings.eq_gains[i]
                                            ))
                                            .monospace()
                                            .small()
                                            .color(TEXT_SECONDARY),
                                        );
                                        if beats_vslider(
                                            ui,
                                            &mut self.settings.eq_gains[i],
                                            -12.0..=12.0,
                                            140.0,
                                        )
                                        .changed()
                                        {
                                            self.settings.eq_preset =
                                                "Custom".into();
                                            changed = true;
                                        }
                                        ui.label(
                                            RichText::new(EQ_LABELS[i])
                                                .monospace()
                                                .small()
                                                .color(TEXT_PRIMARY),
                                        );
                                    });
                                }
                                    });
                                });
                        });

                    settings_divider(ui);

                    if inner_w >= 620.0 {
                        ui.columns(2, |cols| {
                            cols[0].horizontal(|ui| {
                                ui.label(RichText::new("Preamp").color(TEXT_PRIMARY));
                                ui.add_space(6.0);
                                let sw = (ui.available_width() - 78.0).clamp(110.0, 200.0);
                                changed |= beats_slider(
                                    ui,
                                    &mut self.settings.eq_preamp,
                                    -12.0..=12.0,
                                    sw,
                                )
                                .changed();
                                ui.label(
                                    RichText::new(format!(
                                        "{:+.1} dB",
                                        self.settings.eq_preamp
                                    ))
                                    .monospace()
                                    .small()
                                    .color(TEXT_SECONDARY),
                                );
                            });
                            cols[1].horizontal(|ui| {
                                ui.label(RichText::new("Bass Boost").color(TEXT_PRIMARY));
                                ui.add_space(6.0);
                                let sw = (ui.available_width() - 78.0).clamp(110.0, 200.0);
                                changed |= beats_slider(
                                    ui,
                                    &mut self.settings.bass_boost,
                                    0.0..=12.0,
                                    sw,
                                )
                                .changed();
                                ui.label(
                                    RichText::new(format!(
                                        "{:+.1} dB",
                                        self.settings.bass_boost
                                    ))
                                    .monospace()
                                    .small()
                                    .color(TEXT_SECONDARY),
                                );
                            });
                        });
                    } else {
                        changed |= setting_slider_row(
                            ui,
                            "Preamp",
                            None,
                            &mut self.settings.eq_preamp,
                            -12.0..=12.0,
                            |v| format!("{:+.1} dB", v),
                        );
                        ui.add_space(6.0);
                        changed |= setting_slider_row(
                            ui,
                            "Bass Boost",
                            None,
                            &mut self.settings.bass_boost,
                            0.0..=12.0,
                            |v| format!("{:+.1} dB", v),
                        );
                    }
                });
            });
        changed
    }
}
