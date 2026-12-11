//! Beats AMOLED Pure-Black Design System (Nothing-inspired: #000000 canvas, #FFFFFF accents, #D71921 dot).
use egui::{
    pos2, vec2, Color32, Context, FontId, Pos2, Rect, Response, Rounding, Sense, Stroke, Style,
    TextStyle, Ui, Visuals,
};

pub const BG_BLACK: Color32 = Color32::from_rgb(0, 0, 0);
pub const SURFACE_CARD: Color32 = Color32::from_rgb(10, 10, 10);
pub const SURFACE_HOVER: Color32 = Color32::from_rgb(20, 20, 20);
pub const SURFACE_ACTIVE: Color32 = Color32::from_rgb(26, 26, 26);
pub const BORDER_HAIRLINE: Color32 = Color32::from_rgb(36, 36, 36);
pub const BORDER_STRONG: Color32 = Color32::from_rgb(76, 76, 76);
pub const TRACK_RAIL: Color32 = Color32::from_rgb(48, 48, 48);
pub const ACCENT_WHITE: Color32 = Color32::from_rgb(255, 255, 255);
pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(255, 255, 255);
pub const TEXT_SECONDARY: Color32 = Color32::from_rgb(148, 148, 148);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(92, 92, 92);
/// Signature red accent pulled from the Beats turntable tonearm & spindle.
pub const ACCENT_RED: Color32 = Color32::from_rgb(215, 25, 33);
pub const ACCENT_RED_HOVER: Color32 = Color32::from_rgb(240, 42, 50);


/// Load Windows system Unicode fallback fonts (Devanagari/Hindi, Indic, CJK, Arabic, Symbols)
/// so synced & plain lyrics in non-Latin scripts never render as tofu boxes.
pub fn install_system_fallback_fonts(ctx: &Context) {
    let mut fonts = egui::FontDefinitions::default();
    let candidates: &[(&str, &str)] = &[
        ("win_nirmala", r"C:\Windows\Fonts\Nirmala.ttf"),
        ("win_nirmala_ui", r"C:\Windows\Fonts\NirmalaUI.ttf"),
        ("win_mangal", r"C:\Windows\Fonts\mangal.ttf"),
        ("win_segoeui", r"C:\Windows\Fonts\segoeui.ttf"),
        ("win_malgun", r"C:\Windows\Fonts\malgun.ttf"),
        ("win_arial", r"C:\Windows\Fonts\arial.ttf"),
        ("win_seguisym", r"C:\Windows\Fonts\seguisym.ttf"),
    ];
    let mut added = false;
    for &(name, path) in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert(name.to_owned(), egui::FontData::from_owned(bytes));
            if let Some(fam) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
                fam.push(name.to_owned());
            }
            if let Some(fam) = fonts.families.get_mut(&egui::FontFamily::Monospace) {
                fam.push(name.to_owned());
            }
            added = true;
        }
    }
    if added {
        ctx.set_fonts(fonts);
    }
}

pub fn apply_amoled_style(ctx: &Context) {
    let mut style = Style::default();
    let mut visuals = Visuals::dark();

    visuals.panel_fill = BG_BLACK;
    visuals.window_fill = BG_BLACK;
    visuals.extreme_bg_color = Color32::from_rgb(16, 16, 16);
    visuals.faint_bg_color = SURFACE_CARD;
    visuals.code_bg_color = SURFACE_CARD;
    visuals.override_text_color = None;

    visuals.window_rounding = Rounding::same(16.0);
    visuals.window_stroke = Stroke::new(1.0_f32, BORDER_HAIRLINE);
    visuals.popup_shadow = egui::epaint::Shadow::NONE;
    visuals.window_shadow = egui::epaint::Shadow::NONE;

    // Selection: crisp white pill with black text
    visuals.selection.bg_fill = ACCENT_WHITE;
    visuals.selection.stroke = Stroke::new(1.0_f32, BG_BLACK);

    visuals.widgets.noninteractive.bg_fill = BG_BLACK;
    visuals.widgets.noninteractive.weak_bg_fill = SURFACE_CARD;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER_HAIRLINE);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.noninteractive.rounding = Rounding::same(10.0);

    visuals.widgets.inactive.bg_fill = SURFACE_CARD;
    visuals.widgets.inactive.weak_bg_fill = SURFACE_CARD;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER_HAIRLINE);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.inactive.rounding = Rounding::same(10.0);

    visuals.widgets.hovered.bg_fill = SURFACE_HOVER;
    visuals.widgets.hovered.weak_bg_fill = SURFACE_HOVER;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, ACCENT_WHITE);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, ACCENT_WHITE);
    visuals.widgets.hovered.rounding = Rounding::same(10.0);

    visuals.widgets.active.bg_fill = ACCENT_WHITE;
    visuals.widgets.active.weak_bg_fill = ACCENT_WHITE;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, ACCENT_WHITE);
    visuals.widgets.active.fg_stroke = Stroke::new(1.5_f32, BG_BLACK);
    visuals.widgets.active.rounding = Rounding::same(10.0);

    visuals.widgets.open.bg_fill = SURFACE_HOVER;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, ACCENT_WHITE);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0_f32, ACCENT_WHITE);

    style.visuals = visuals;
    style.spacing.item_spacing = vec2(10.0, 8.0);
    style.spacing.button_padding = vec2(12.0, 6.0);
    style.spacing.slider_width = 160.0;
    style.spacing.scroll = egui::style::ScrollStyle::thin();

    style.text_styles.insert(TextStyle::Heading, FontId::proportional(22.0));
    style.text_styles.insert(TextStyle::Body, FontId::proportional(13.5));
    style.text_styles.insert(TextStyle::Button, FontId::proportional(13.0));
    style.text_styles.insert(TextStyle::Small, FontId::proportional(11.5));
    style.text_styles.insert(TextStyle::Monospace, FontId::monospace(12.0));

    ctx.set_style(style);
}

/// Curved floating container frame used for main panels (titlebar, sidebar, player bar, content, queue).
pub fn panel_frame(margin_x: f32, margin_y: f32) -> egui::Frame {
    egui::Frame::none()
        .fill(SURFACE_CARD)
        .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
        .rounding(Rounding::same(16.0))
        .inner_margin(egui::Margin::symmetric(margin_x, margin_y))
}

pub fn card_frame() -> egui::Frame {
    egui::Frame::none()
        .fill(SURFACE_CARD)
        .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
        .rounding(Rounding::same(14.0))
        .inner_margin(egui::Margin::same(14.0))
}

/// Pill button with guaranteed high contrast: solid white + black text when active, dark + white text otherwise.
pub fn pill_button(ui: &mut Ui, text: &str, active: bool) -> Response {
    let (fill, fg, stroke) = if active {
        (ACCENT_WHITE, BG_BLACK, Stroke::new(1.0_f32, ACCENT_WHITE))
    } else {
        (SURFACE_CARD, TEXT_PRIMARY, Stroke::new(1.0_f32, BORDER_HAIRLINE))
    };
    let btn = egui::Button::new(egui::RichText::new(text).color(fg).strong())
        .fill(fill)
        .stroke(stroke)
        .rounding(Rounding::same(999.0));
    ui.add(btn)
}

/// Compact selectable chip (replaces egui::selectable_label so text never whites out).
pub fn chip_button(ui: &mut Ui, text: &str, selected: bool) -> Response {
    let (fill, fg, stroke) = if selected {
        (ACCENT_WHITE, BG_BLACK, Stroke::new(1.0_f32, ACCENT_WHITE))
    } else {
        (SURFACE_CARD, TEXT_SECONDARY, Stroke::new(1.0_f32, BORDER_HAIRLINE))
    };
    let btn = egui::Button::new(egui::RichText::new(text).small().color(fg).strong())
        .fill(fill)
        .stroke(stroke)
        .rounding(Rounding::same(999.0));
    ui.add(btn)
}

/// Solid filled red hardware dot (no Unicode glyph fallback issues).
pub fn paint_red_dot(ui: &mut Ui, radius: f32) {
    let d = radius * 2.0 + 4.0;
    let (rect, _) = ui.allocate_exact_size(vec2(d, d), Sense::hover());
    ui.painter().circle_filled(rect.center(), radius, ACCENT_RED);
}

/// Solid red rounded close button with crisp white X vector strokes.
pub fn close_button(ui: &mut Ui, size: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    let fill = if resp.hovered() { ACCENT_RED_HOVER } else { ACCENT_RED };
    let p = ui.painter();
    p.rect_filled(rect, Rounding::same(8.0), fill);
    let c = rect.center();
    let d = size * 0.22;
    let st = Stroke::new(1.8_f32, ACCENT_WHITE);
    p.line_segment([pos2(c.x - d, c.y - d), pos2(c.x + d, c.y + d)], st);
    p.line_segment([pos2(c.x + d, c.y - d), pos2(c.x - d, c.y + d)], st);
    resp
}

/// Minimalist rounded window control button (minimize / maximize).
pub fn window_ctrl_button(ui: &mut Ui, is_maximize: bool, size: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    let fill = if resp.hovered() { SURFACE_HOVER } else { SURFACE_CARD };
    let border = if resp.hovered() { ACCENT_WHITE } else { BORDER_HAIRLINE };
    let p = ui.painter();
    p.rect_filled(rect, Rounding::same(8.0), fill);
    p.rect_stroke(rect, Rounding::same(8.0), Stroke::new(1.0_f32, border));
    let c = rect.center();
    let st = Stroke::new(1.5_f32, ACCENT_WHITE);
    if is_maximize {
        let r = Rect::from_center_size(c, vec2(size * 0.38, size * 0.38));
        p.rect_stroke(r, Rounding::same(2.0), st);
    } else {
        let w = size * 0.24;
        p.line_segment([pos2(c.x - w, c.y), pos2(c.x + w, c.y)], st);
    }
    resp
}

/// Custom vector Shuffle icon button (crossed arrows).
pub fn shuffle_icon_button(ui: &mut Ui, active: bool, size: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    let (fill, fg, border) = if active {
        (ACCENT_WHITE, BG_BLACK, ACCENT_WHITE)
    } else if resp.hovered() {
        (SURFACE_HOVER, ACCENT_WHITE, ACCENT_WHITE)
    } else {
        (SURFACE_CARD, TEXT_SECONDARY, BORDER_HAIRLINE)
    };
    let p = ui.painter();
    p.rect_filled(rect, Rounding::same(999.0), fill);
    p.rect_stroke(rect, Rounding::same(999.0), Stroke::new(1.0_f32, border));

    let c = rect.center();
    let w = size * 0.24;
    let h = size * 0.16;
    let st = Stroke::new(1.6_f32, fg);
    // Two crossing diagonal lines
    p.line_segment([pos2(c.x - w, c.y - h), pos2(c.x + w, c.y + h)], st);
    p.line_segment([pos2(c.x - w, c.y + h), pos2(c.x + w, c.y - h)], st);
    // Arrowheads on right
    let a = 3.2_f32;
    p.line_segment([pos2(c.x + w - a, c.y - h), pos2(c.x + w, c.y - h)], st);
    p.line_segment([pos2(c.x + w, c.y - h + a), pos2(c.x + w, c.y - h)], st);
    p.line_segment([pos2(c.x + w - a, c.y + h), pos2(c.x + w, c.y + h)], st);
    p.line_segment([pos2(c.x + w, c.y + h - a), pos2(c.x + w, c.y + h)], st);
    resp
}

/// Custom vector Repeat / Repeat-1 icon button (loop arrows).
pub fn repeat_icon_button(ui: &mut Ui, mode: &str, size: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    let active = mode != "off";
    let (fill, fg, border) = if mode == "one" {
        (ACCENT_RED, ACCENT_WHITE, ACCENT_RED)
    } else if active {
        (ACCENT_WHITE, BG_BLACK, ACCENT_WHITE)
    } else if resp.hovered() {
        (SURFACE_HOVER, ACCENT_WHITE, ACCENT_WHITE)
    } else {
        (SURFACE_CARD, TEXT_SECONDARY, BORDER_HAIRLINE)
    };
    let p = ui.painter();
    p.rect_filled(rect, Rounding::same(999.0), fill);
    p.rect_stroke(rect, Rounding::same(999.0), Stroke::new(1.0_f32, border));

    let c = rect.center();
    let r = Rect::from_center_size(c, vec2(size * 0.46, size * 0.30));
    let st = Stroke::new(1.6_f32, fg);
    p.rect_stroke(r, Rounding::same(4.0), st);
    // Arrow notch top-right & bottom-left
    let a = 3.0_f32;
    p.line_segment([pos2(r.right() - a, r.top() - a), pos2(r.right(), r.top())], st);
    p.line_segment([pos2(r.left() + a, r.bottom() + a), pos2(r.left(), r.bottom())], st);
    if mode == "one" {
        p.text(
            c,
            egui::Align2::CENTER_CENTER,
            "1",
            FontId::monospace(9.5),
            fg,
        );
    }
    resp
}

/// Custom vector Prev / Next transport icon buttons.
pub fn transport_icon_button(ui: &mut Ui, is_next: bool, size: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    let fill = if resp.hovered() { SURFACE_HOVER } else { SURFACE_CARD };
    let border = if resp.hovered() { ACCENT_WHITE } else { BORDER_HAIRLINE };
    let p = ui.painter();
    p.rect_filled(rect, Rounding::same(999.0), fill);
    p.rect_stroke(rect, Rounding::same(999.0), Stroke::new(1.0_f32, border));

    let c = rect.center();
    let s = size * 0.18;
    if is_next {
        let tri = vec![
            pos2(c.x - s, c.y - s),
            pos2(c.x + s * 0.6, c.y),
            pos2(c.x - s, c.y + s),
        ];
        p.add(egui::Shape::convex_polygon(tri, ACCENT_WHITE, Stroke::NONE));
        p.rect_filled(
            Rect::from_min_max(pos2(c.x + s * 0.7, c.y - s), pos2(c.x + s * 1.15, c.y + s)),
            Rounding::same(1.0),
            ACCENT_WHITE,
        );
    } else {
        let tri = vec![
            pos2(c.x + s, c.y - s),
            pos2(c.x - s * 0.6, c.y),
            pos2(c.x + s, c.y + s),
        ];
        p.add(egui::Shape::convex_polygon(tri, ACCENT_WHITE, Stroke::NONE));
        p.rect_filled(
            Rect::from_min_max(pos2(c.x - s * 1.15, c.y - s), pos2(c.x - s * 0.7, c.y + s)),
            Rounding::same(1.0),
            ACCENT_WHITE,
        );
    }
    resp
}

/// Custom horizontal slider: visible #303030 rail, crisp #FFFFFF active fill, and #D71921 red thumb dot.
pub fn beats_slider(ui: &mut Ui, value: &mut f32, range: std::ops::RangeInclusive<f32>, width: f32) -> Response {
    let min = *range.start();
    let max = *range.end();
    let span = (max - min).max(1e-6);
    let height = 22.0_f32;
    let (rect, mut resp) = ui.allocate_exact_size(vec2(width.max(40.0), height), Sense::click_and_drag());

    let pad = 8.0_f32;
    let rail_left = rect.left() + pad;
    let rail_right = rect.right() - pad;
    let rail_w = (rail_right - rail_left).max(1.0);

    if resp.dragged() || resp.clicked() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let t = ((pos.x - rail_left) / rail_w).clamp(0.0, 1.0);
            let new_val = min + t * span;
            if (new_val - *value).abs() > 1e-5 {
                *value = new_val;
                resp.mark_changed();
            }
        }
    }

    let t = ((*value - min) / span).clamp(0.0, 1.0);
    let cy = rect.center().y;
    let knob_x = rail_left + t * rail_w;
    let p = ui.painter();

    // Background rail (clearly visible on AMOLED black)
    let rail_rect = Rect::from_min_max(pos2(rail_left, cy - 2.0), pos2(rail_right, cy + 2.0));
    p.rect_filled(rail_rect, Rounding::same(2.0), TRACK_RAIL);

    // Active white fill
    let fill_rect = Rect::from_min_max(pos2(rail_left, cy - 2.0), pos2(knob_x, cy + 2.0));
    p.rect_filled(fill_rect, Rounding::same(2.0), ACCENT_WHITE);

    // Red thumb dot
    let r = if resp.hovered() || resp.dragged() { 7.0 } else { 5.8 };
    let center = Pos2::new(knob_x, cy);
    p.circle_filled(center, r, ACCENT_RED);
    if resp.hovered() || resp.dragged() {
        p.circle_stroke(center, r + 1.2, Stroke::new(1.2_f32, ACCENT_WHITE));
    }

    resp
}

/// Custom vertical slider for the 10-band Equalizer: visible rail, white center-anchored fill, red thumb dot.
pub fn beats_vslider(ui: &mut Ui, value: &mut f32, range: std::ops::RangeInclusive<f32>, height: f32) -> Response {
    let min = *range.start();
    let max = *range.end();
    let span = (max - min).max(1e-6);
    let width = 26.0_f32;
    let (rect, mut resp) = ui.allocate_exact_size(vec2(width, height.max(60.0)), Sense::click_and_drag());

    let pad = 8.0_f32;
    let top = rect.top() + pad;
    let bottom = rect.bottom() - pad;
    let rail_h = (bottom - top).max(1.0);

    if resp.dragged() || resp.clicked() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let t = (1.0 - (pos.y - top) / rail_h).clamp(0.0, 1.0);
            let new_val = min + t * span;
            if (new_val - *value).abs() > 1e-4 {
                *value = new_val;
                resp.mark_changed();
            }
        }
    }

    let t = ((*value - min) / span).clamp(0.0, 1.0);
    let cx = rect.center().x;
    let knob_y = bottom - t * rail_h;
    let zero_t = ((0.0 - min) / span).clamp(0.0, 1.0);
    let zero_y = bottom - zero_t * rail_h;
    let p = ui.painter();

    // Background vertical rail
    let rail_rect = Rect::from_min_max(pos2(cx - 2.0, top), pos2(cx + 2.0, bottom));
    p.rect_filled(rail_rect, Rounding::same(2.0), TRACK_RAIL);

    // Active white fill from 0 dB to current value
    let f_top = knob_y.min(zero_y);
    let f_bot = knob_y.max(zero_y);
    p.rect_filled(
        Rect::from_min_max(pos2(cx - 2.0, f_top), pos2(cx + 2.0, f_bot)),
        Rounding::same(2.0),
        ACCENT_WHITE,
    );

    // Red thumb dot
    let r = if resp.hovered() || resp.dragged() { 7.0 } else { 5.8 };
    let center = Pos2::new(cx, knob_y);
    p.circle_filled(center, r, ACCENT_RED);
    if resp.hovered() || resp.dragged() {
        p.circle_stroke(center, r + 1.2, Stroke::new(1.2_f32, ACCENT_WHITE));
    }

    resp
}


/// Custom vector Fullscreen expand / exit icon button (placed beside volume slider).
pub fn fullscreen_icon_button(ui: &mut Ui, is_fullscreen: bool, size: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    let (fill, fg, border) = if is_fullscreen {
        (ACCENT_WHITE, BG_BLACK, ACCENT_WHITE)
    } else if resp.hovered() {
        (SURFACE_HOVER, ACCENT_WHITE, ACCENT_WHITE)
    } else {
        (SURFACE_CARD, TEXT_SECONDARY, BORDER_HAIRLINE)
    };
    let p = ui.painter();
    p.rect_filled(rect, Rounding::same(8.0), fill);
    p.rect_stroke(rect, Rounding::same(8.0), Stroke::new(1.0_f32, border));

    let c = rect.center();
    let r = size * 0.23;
    let arm = size * 0.12;
    let st = Stroke::new(1.6_f32, fg);
    if !is_fullscreen {
        // 4 outward corner brackets
        p.line_segment([pos2(c.x - r, c.y - r + arm), pos2(c.x - r, c.y - r)], st);
        p.line_segment([pos2(c.x - r, c.y - r), pos2(c.x - r + arm, c.y - r)], st);
        p.line_segment([pos2(c.x + r - arm, c.y - r), pos2(c.x + r, c.y - r)], st);
        p.line_segment([pos2(c.x + r, c.y - r), pos2(c.x + r, c.y - r + arm)], st);
        p.line_segment([pos2(c.x - r, c.y + r - arm), pos2(c.x - r, c.y + r)], st);
        p.line_segment([pos2(c.x - r, c.y + r), pos2(c.x - r + arm, c.y + r)], st);
        p.line_segment([pos2(c.x + r - arm, c.y + r), pos2(c.x + r, c.y + r)], st);
        p.line_segment([pos2(c.x + r, c.y + r), pos2(c.x + r, c.y + r - arm)], st);
    } else {
        // 4 inward corner brackets
        let m = r * 0.35;
        p.line_segment([pos2(c.x - r, c.y - m), pos2(c.x - m, c.y - m)], st);
        p.line_segment([pos2(c.x - m, c.y - r), pos2(c.x - m, c.y - m)], st);
        p.line_segment([pos2(c.x + r, c.y - m), pos2(c.x + m, c.y - m)], st);
        p.line_segment([pos2(c.x + m, c.y - r), pos2(c.x + m, c.y - m)], st);
        p.line_segment([pos2(c.x - r, c.y + m), pos2(c.x - m, c.y + m)], st);
        p.line_segment([pos2(c.x - m, c.y + r), pos2(c.x - m, c.y + m)], st);
        p.line_segment([pos2(c.x + r, c.y + m), pos2(c.x + m, c.y + m)], st);
        p.line_segment([pos2(c.x + m, c.y + r), pos2(c.x + m, c.y + m)], st);
    }
    resp
}

pub fn fmt_time(sec: f64) -> String {
    let total = sec.max(0.0).round() as u64;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

pub fn fmt_duration_long(sec: f64) -> String {
    let total = sec.max(0.0).round() as u64;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    if h > 0 {
        format!("{h}h {m}m")
    } else {
        format!("{m} min")
    }
}
