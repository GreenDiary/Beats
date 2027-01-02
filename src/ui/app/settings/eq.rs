//! Settings — Modern full-width 10-Band Parametric Equalizer tab (matching Beats Android UI).

use super::super::*;

impl BeatsApp {
    pub(super) fn show_settings_eq(&mut self, ui: &mut Ui, eq_w: f32) -> bool {
        let mut changed = false;
        let excl_on = self.settings.exclusive_mode || self.player.engine.is_exclusive_active();
        let inner_w = eq_w.max(200.0);
        let card_fill = Color32::from_rgba_unmultiplied(255, 255, 255, 10);
        let card_stroke = Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 16));

        ui.set_width(inner_w);
        ui.add_enabled_ui(!excl_on, |ui| {
            let is_flat = self.settings.eq_gains.iter().all(|g| g.abs() < 0.05)
                && self.settings.eq_preamp.abs() < 0.05
                && self.settings.bass_boost.abs() < 0.05;
            let mut reset_eq = false;

            // Header row: Enable toggle + title on the left, Reset Flat pill on the right
            if inner_w >= 340.0 {
                ui.horizontal(|ui| {
                    ui.set_width(inner_w);
                    changed |= beats_toggle(ui, &mut self.settings.eq_enabled).changed();
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new("10-Band Parametric EQ")
                            .size(15.0)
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
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new("10-Band Parametric EQ")
                            .size(15.0)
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

            // Full-width smooth frequency response curve (#08080A box with green fill when active)
            paint_eq_curve(
                ui,
                &self.settings.eq_gains,
                self.settings.eq_preamp,
                self.settings.bass_boost,
                self.settings.eq_enabled && !excl_on,
            );

            ui.add_space(12.0);

            // Curated preset pills (excluding duplicate "Flat")
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(7.0, 7.0);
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

            ui.add_space(14.0);

            // 10 equal-width vertical fader cards filling 100% of the panel width
            // (only wrap in horizontal ScrollArea on narrow < 540px windows to prevent phantom scrollbars)
            let eq_active = self.settings.eq_enabled && !excl_on;
            let mut render_bands = |ui: &mut Ui, total_w: f32| {
                ui.set_width(total_w);
                ui.spacing_mut().item_spacing.x = 7.0;
                ui.columns(10, |cols| {
                    for i in 0..10 {
                        let col_w = cols[i].available_width();
                        egui::Frame::none()
                            .fill(card_fill)
                            .stroke(card_stroke)
                            .rounding(Rounding::same(10.0))
                            .inner_margin(egui::Margin::symmetric(4.0, 10.0))
                            .show(&mut cols[i], |ui| {
                                ui.set_width((col_w - 10.0).max(30.0));
                                ui.vertical_centered(|ui| {
                                    let g = self.settings.eq_gains[i];
                                    let db_col = if eq_active && g.abs() >= 0.5 {
                                        ACCENT_GREEN
                                    } else {
                                        TEXT_SECONDARY
                                    };
                                    ui.label(
                                        RichText::new(format!("{:+.0}", g))
                                            .monospace()
                                            .small()
                                            .color(db_col),
                                    );
                                    ui.add_space(4.0);
                                    if beats_vslider(
                                        ui,
                                        &mut self.settings.eq_gains[i],
                                        -12.0..=12.0,
                                        148.0,
                                    )
                                    .changed()
                                    {
                                        self.settings.eq_preset = "Custom".into();
                                        changed = true;
                                    }
                                    ui.add_space(4.0);
                                    ui.label(
                                        RichText::new(EQ_LABELS[i])
                                            .monospace()
                                            .small()
                                            .strong()
                                            .color(TEXT_PRIMARY),
                                    );
                                });
                            });
                    }
                });
            };
            if inner_w >= 540.0 {
                render_bands(ui, inner_w);
            } else {
                ScrollArea::horizontal()
                    .id_salt("eq_bands_scroll")
                    .auto_shrink([false, true])
                    .show(ui, |ui| render_bands(ui, 540.0));
            }

            ui.add_space(14.0);

            // Side-by-side full-width Preamp & Bass Boost cards (stacked on narrow screens)
            let show_gain_card = |ui: &mut Ui,
                                  title: &str,
                                  val: &mut f32,
                                  range: std::ops::RangeInclusive<f32>|
             -> bool {
                let mut card_changed = false;
                let w = ui.available_width();
                egui::Frame::none()
                    .fill(card_fill)
                    .stroke(card_stroke)
                    .rounding(Rounding::same(10.0))
                    .inner_margin(egui::Margin::symmetric(14.0, 12.0))
                    .show(ui, |ui| {
                        let cw = (w - 30.0).max(100.0);
                        ui.set_width(cw);
                        ui.horizontal(|ui| {
                            ui.set_width(cw);
                            ui.label(RichText::new(title).size(13.0).color(TEXT_SECONDARY));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(
                                    RichText::new(format!("{:+.1} dB", *val))
                                        .monospace()
                                        .size(13.0)
                                        .strong()
                                        .color(TEXT_PRIMARY),
                                );
                            });
                        });
                        ui.add_space(6.0);
                        card_changed |= beats_slider(ui, val, range, cw).changed();
                    });
                card_changed
            };

            if inner_w >= 520.0 {
                ui.spacing_mut().item_spacing.x = 10.0;
                ui.columns(2, |cols| {
                    changed |= show_gain_card(
                        &mut cols[0],
                        "Preamp",
                        &mut self.settings.eq_preamp,
                        -12.0..=12.0,
                    );
                    changed |= show_gain_card(
                        &mut cols[1],
                        "Bass Boost",
                        &mut self.settings.bass_boost,
                        0.0..=12.0,
                    );
                });
            } else {
                changed |= show_gain_card(ui, "Preamp", &mut self.settings.eq_preamp, -12.0..=12.0);
                ui.add_space(8.0);
                changed |= show_gain_card(ui, "Bass Boost", &mut self.settings.bass_boost, 0.0..=12.0);
            }
        });
        changed
    }
}
