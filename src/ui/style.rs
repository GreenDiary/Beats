//! Beats AMOLED Pure-Black Design System (Nothing-inspired: #000000 canvas, #FFFFFF accents, #D71921 dot).
use egui::{Color32, Context, FontId, Rounding, Stroke, Style, TextStyle, Visuals};

pub const BG_BLACK: Color32 = Color32::from_rgb(0, 0, 0);
pub const SURFACE_CARD: Color32 = Color32::from_rgb(8, 8, 8);
pub const SURFACE_HOVER: Color32 = Color32::from_rgb(18, 18, 18);
pub const BORDER_HAIRLINE: Color32 = Color32::from_rgb(34, 34, 34);
pub const BORDER_STRONG: Color32 = Color32::from_rgb(72, 72, 72);
pub const ACCENT_WHITE: Color32 = Color32::from_rgb(255, 255, 255);
pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(255, 255, 255);
pub const TEXT_SECONDARY: Color32 = Color32::from_rgb(142, 142, 142);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(86, 86, 86);
/// Signature red dot pulled from the Beats turntable tonearm & spindle.
pub const ACCENT_RED: Color32 = Color32::from_rgb(215, 25, 33);

pub fn apply_amoled_style(ctx: &Context) {
    let mut style = Style::default();
    let mut visuals = Visuals::dark();

    visuals.panel_fill = BG_BLACK;
    visuals.window_fill = BG_BLACK;
    visuals.extreme_bg_color = BG_BLACK;
    visuals.faint_bg_color = SURFACE_CARD;
    visuals.code_bg_color = SURFACE_CARD;
    visuals.override_text_color = Some(TEXT_PRIMARY);

    visuals.window_rounding = Rounding::same(12.0);
    visuals.window_stroke = Stroke::new(1.0_f32, BORDER_HAIRLINE);
    visuals.popup_shadow = egui::epaint::Shadow::NONE;
    visuals.window_shadow = egui::epaint::Shadow::NONE;

    // Selection: stark white highlight with pure black text
    visuals.selection.bg_fill = ACCENT_WHITE;
    visuals.selection.stroke = Stroke::new(1.0_f32, BG_BLACK);

    // Widgets: pure black with 1px crisp borders, white on active
    visuals.widgets.noninteractive.bg_fill = BG_BLACK;
    visuals.widgets.noninteractive.weak_bg_fill = SURFACE_CARD;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER_HAIRLINE);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.noninteractive.rounding = Rounding::same(8.0);

    visuals.widgets.inactive.bg_fill = SURFACE_CARD;
    visuals.widgets.inactive.weak_bg_fill = SURFACE_CARD;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER_HAIRLINE);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.inactive.rounding = Rounding::same(8.0);

    visuals.widgets.hovered.bg_fill = SURFACE_HOVER;
    visuals.widgets.hovered.weak_bg_fill = SURFACE_HOVER;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, ACCENT_WHITE);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, ACCENT_WHITE);
    visuals.widgets.hovered.rounding = Rounding::same(8.0);

    visuals.widgets.active.bg_fill = ACCENT_WHITE;
    visuals.widgets.active.weak_bg_fill = ACCENT_WHITE;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, ACCENT_WHITE);
    visuals.widgets.active.fg_stroke = Stroke::new(1.5_f32, BG_BLACK);
    visuals.widgets.active.rounding = Rounding::same(8.0);

    visuals.widgets.open.bg_fill = SURFACE_HOVER;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, ACCENT_WHITE);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0_f32, ACCENT_WHITE);

    style.visuals = visuals;
    style.spacing.item_spacing = egui::vec2(10.0, 8.0);
    style.spacing.button_padding = egui::vec2(12.0, 6.0);
    style.spacing.slider_width = 160.0;
    style.spacing.scroll = egui::style::ScrollStyle::thin();

    style.text_styles.insert(TextStyle::Heading, FontId::proportional(22.0));
    style.text_styles.insert(TextStyle::Body, FontId::proportional(13.5));
    style.text_styles.insert(TextStyle::Button, FontId::proportional(13.0));
    style.text_styles.insert(TextStyle::Small, FontId::proportional(11.5));
    style.text_styles.insert(TextStyle::Monospace, FontId::monospace(12.0));

    ctx.set_style(style);
}

pub fn card_frame() -> egui::Frame {
    egui::Frame::none()
        .fill(SURFACE_CARD)
        .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
        .rounding(Rounding::same(12.0))
        .inner_margin(egui::Margin::same(14.0))
}

pub fn pill_button(ui: &mut egui::Ui, text: &str, primary: bool) -> egui::Response {
    let (fill, fg, stroke) = if primary {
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
