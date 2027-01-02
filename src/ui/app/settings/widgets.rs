//! Reusable settings card, divider, badge, and row input widgets.

use super::super::*;

pub(super) fn settings_card(
    ui: &mut Ui,
    width: f32,
    title: &str,
    body: impl FnOnce(&mut Ui),
) {
    let inner_w = (width - 4.0).max(200.0);
    egui::Frame::none()
        .fill(Color32::TRANSPARENT)
        .stroke(Stroke::NONE)
        .rounding(Rounding::ZERO)
        .inner_margin(egui::Margin::symmetric(2.0, 10.0))
        .show(ui, |ui| {
            ui.set_width(inner_w);
            ui.label(
                RichText::new(title)
                    .monospace()
                    .small()
                    .strong()
                    .color(TEXT_SECONDARY),
            );
            ui.add_space(10.0);
            body(ui);
        });
}

pub(super) fn settings_divider(ui: &mut Ui) {
    ui.add_space(7.0);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    let y = rect.center().y;
    ui.painter().line_segment(
        [pos2(rect.left(), y), pos2(rect.right(), y)],
        Stroke::new(0.5_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 11)),
    );
    ui.add_space(7.0);
}

pub(super) fn status_badge(ui: &mut Ui, text: &str, color: Color32) {
    let bg = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 26);
    let galley = ui.painter().layout_no_wrap(
        text.to_string(),
        egui::FontId::monospace(10.5),
        color,
    );
    let desired = galley.size() + vec2(18.0, 6.0);
    let (rect, _) = ui.allocate_exact_size(desired, Sense::hover());
    ui.painter().rect_filled(rect, Rounding::same(rect.height() * 0.5), bg);
    let text_pos = pos2(
        rect.center().x - galley.size().x * 0.5,
        rect.center().y - galley.size().y * 0.5,
    );
    ui.painter().galley(text_pos, galley, color);
}

pub(super) fn setting_label_block(ui: &mut Ui, width: f32, title: &str, subtitle: Option<&str>) {
    ui.vertical(|ui| {
        ui.set_width(width);
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.add(egui::Label::new(RichText::new(title).color(TEXT_PRIMARY)).wrap());
        if let Some(sub) = subtitle {
            ui.add(egui::Label::new(RichText::new(sub).small().color(TEXT_MUTED)).wrap());
        }
    });
}

pub(super) fn setting_toggle_row(ui: &mut Ui, title: &str, subtitle: Option<&str>, val: &mut bool) -> bool {
    let row_w = ui.available_width();
    let left_w = (row_w - 58.0).max(120.0);
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.set_width(row_w);
        setting_label_block(ui, left_w, title, subtitle);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            changed = beats_toggle(ui, val).changed();
        });
    });
    changed
}

pub(super) fn setting_slider_row(
    ui: &mut Ui,
    title: &str,
    subtitle: Option<&str>,
    val: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    format_readout: impl FnOnce(f32) -> String,
) -> bool {
    let readout = format_readout(*val);
    let row_w = ui.available_width();
    let mut changed = false;
    if row_w >= 480.0 {
        let ctrl_w = 282.0;
        let left_w = (row_w - ctrl_w - 16.0).max(120.0);
        ui.horizontal(|ui| {
            ui.set_width(row_w);
            setting_label_block(ui, left_w, title, subtitle);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_sized(
                    vec2(64.0, 20.0),
                    egui::Label::new(
                        RichText::new(&readout)
                            .monospace()
                            .small()
                            .color(TEXT_SECONDARY),
                    ),
                );
                ui.add_space(6.0);
                changed = beats_slider(ui, val, range, 200.0).changed();
            });
        });
    } else {
        setting_label_block(ui, row_w, title, subtitle);
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let sw = (row_w - 72.0).max(120.0);
            changed = beats_slider(ui, val, range, sw).changed();
            ui.label(
                RichText::new(readout)
                    .monospace()
                    .small()
                    .color(TEXT_SECONDARY),
            );
        });
    }
    changed
}

pub(super) fn setting_pills_row(
    ui: &mut Ui,
    title: &str,
    subtitle: Option<&str>,
    current: &mut String,
    options: &[(&str, &str)],
) -> bool {
    let row_w = ui.available_width();
    let mut changed = false;
    let min_split = if options.len() >= 5 { 660.0 } else { 580.0 };
    let pills_reserve = if options.len() >= 5 { 380.0 } else { 320.0 };
    if row_w >= min_split {
        let left_w = (row_w - pills_reserve - 16.0).clamp(150.0, 320.0);
        ui.horizontal(|ui| {
            ui.set_width(row_w);
            setting_label_block(ui, left_w, title, subtitle);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                for &(k, lbl) in options.iter().rev() {
                    if chip_button(ui, lbl, current.as_str() == k).clicked() {
                        *current = k.into();
                        changed = true;
                    }
                }
            });
        });
    } else {
        setting_label_block(ui, row_w, title, subtitle);
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            for &(k, lbl) in options {
                if chip_button(ui, lbl, current.as_str() == k).clicked() {
                    *current = k.into();
                    changed = true;
                }
            }
        });
    }
    changed
}

pub(super) fn setting_input_row(
    ui: &mut Ui,
    label: &str,
    value: &mut String,
    hint: &str,
    password: bool,
) -> bool {
    let row_w = ui.available_width();
    let mut changed = false;
    let draw_pill_input = |ui: &mut Ui, val: &mut String, w: f32| -> bool {
        let mut c = false;
        egui::Frame::none()
            .fill(SURFACE_PILL)
            .stroke(Stroke::NONE)
            .rounding(Rounding::same(999.0))
            .inner_margin(egui::Margin::symmetric(14.0, 6.0))
            .show(ui, |ui| {
                let edit = egui::TextEdit::singleline(val)
                    .frame(false)
                    .password(password)
                    .desired_width((w - 28.0).max(120.0))
                    .hint_text(RichText::new(hint).color(TEXT_MUTED));
                c = ui.add(edit).changed();
            });
        c
    };
    if row_w >= 460.0 {
        let input_w = (row_w * 0.56).clamp(220.0, 360.0);
        let left_w = (row_w - input_w - 16.0).max(100.0);
        ui.horizontal(|ui| {
            ui.set_width(row_w);
            ui.vertical(|ui| {
                ui.set_width(left_w);
                ui.label(RichText::new(label).color(TEXT_PRIMARY));
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.allocate_ui_with_layout(
                    vec2(input_w, 28.0),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        changed = draw_pill_input(ui, value, input_w);
                    },
                );
            });
        });
    } else {
        ui.label(RichText::new(label).color(TEXT_PRIMARY));
        ui.add_space(4.0);
        changed = draw_pill_input(ui, value, row_w);
    }
    changed
}

pub(super) fn shortcut_row(ui: &mut Ui, keys: &str, desc: &str) {
    let row_w = ui.available_width();
    let left_w = (row_w - 156.0).max(120.0);
    ui.horizontal(|ui| {
        ui.set_width(row_w);
        ui.vertical(|ui| {
            ui.set_width(left_w);
            ui.add(egui::Label::new(RichText::new(desc).color(TEXT_PRIMARY)).wrap());
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            egui::Frame::none()
                .fill(SURFACE_PILL)
                .stroke(Stroke::NONE)
                .rounding(Rounding::same(999.0))
                .inner_margin(egui::Margin::symmetric(12.0, 4.0))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(keys)
                            .monospace()
                            .small()
                            .strong()
                            .color(ACCENT_WHITE),
                    );
                });
        });
    });
}
