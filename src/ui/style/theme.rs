//! Color palette constants, system fallback fonts, AMOLED theme, and panel frames.

use egui::{
    epaint::{Mesh, Vertex, WHITE_UV},
    pos2, vec2, Color32, Context, FontId, Rect, Rounding, Stroke, Style, TextStyle, Ui, Visuals,
};

pub const BG_BLACK: Color32 = Color32::from_rgb(0, 0, 0);
/// Primary floating panel surface (#121212) — separated purely by #000000 gutters (zero borders).
pub const SURFACE_PANEL: Color32 = Color32::from_rgb(18, 18, 18);
/// Elevated card / row surface (#1A1A1A).
pub const SURFACE_CARD: Color32 = Color32::from_rgb(26, 26, 26);
/// Pill search bar / chip surface (#242424).
pub const SURFACE_PILL: Color32 = Color32::from_rgb(36, 36, 36);
/// Hover tonal lift (#2A2A2A).
pub const SURFACE_HOVER: Color32 = Color32::from_rgb(42, 42, 42);
/// Active / selected row surface (#2E2E2E).
pub const SURFACE_ACTIVE: Color32 = Color32::from_rgb(46, 46, 46);
/// Subtle green accent highlight for the currently playing track row (exact match to Android PlayingRowBg 0x1C1ED760).
pub const SURFACE_PLAYING_ROW: Color32 = Color32::from_rgba_premultiplied(3, 24, 11, 28);
/// Lifted subtle green accent highlight when hovering the currently playing track row.
pub const SURFACE_PLAYING_ROW_HOVER: Color32 = Color32::from_rgba_premultiplied(5, 37, 17, 44);
/// Subtle transparent-first hairline (kept ultra-soft only for popups/inputs where needed).
pub const BORDER_HAIRLINE: Color32 = Color32::from_rgb(44, 44, 44);
/// Sleek slider background rail (#4D4D4D).
pub const TRACK_RAIL: Color32 = Color32::from_rgb(77, 77, 77);
pub const ACCENT_WHITE: Color32 = Color32::from_rgb(255, 255, 255);
pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(255, 255, 255);
/// Crisp cool gray secondary text (#B3B3B3).
pub const TEXT_SECONDARY: Color32 = Color32::from_rgb(179, 179, 179);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(114, 114, 114);
/// Vibrant signature Beats Signal Green accent (#1ED760) for active playback, likes, and states.
pub const ACCENT_GREEN: Color32 = Color32::from_rgb(30, 215, 96);
/// Playing track title green tuned to visually match Android's rendered Signal Green title on dark obsidian.
pub const ACCENT_GREEN_TITLE: Color32 = Color32::from_rgb(44, 216, 104);
/// Destructive / error accent (Close hover, error alerts).
pub const ACCENT_RED: Color32 = Color32::from_rgb(235, 68, 78);
/// Warm ambient olive-gold top tint for the floating center panel cross-fade glow.
pub const AMBIENT_GLOW_TOP: Color32 = Color32::from_rgb(46, 42, 26);

/// Load Windows system regional Unicode fallback font (Bengali, Hindi/Devanagari, Tamil, Telugu, etc.)
/// while keeping RAM minimal by loading only the single best comprehensive Indic font present.
pub fn install_system_fallback_fonts(ctx: &Context) {
    let mut fonts = egui::FontDefinitions::default();
    let mut added = false;

    let indic_primary: &[(&str, &str)] = &[
        ("win_nirmala_ttf", r"C:\Windows\Fonts\Nirmala.ttf"),
        ("win_nirmala_ui", r"C:\Windows\Fonts\NirmalaUI.ttf"),
        ("win_nirmala_s", r"C:\Windows\Fonts\NirmalaS.ttf"),
        ("win_nirmala_ttc", r"C:\Windows\Fonts\Nirmala.ttc"),
    ];
    let mut has_indic = false;
    for &(name, path) in indic_primary {
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert(name.to_owned(), egui::FontData::from_owned(bytes));
            if let Some(fam) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
                fam.push(name.to_owned());
            }
            has_indic = true;
            added = true;
            break;
        }
    }

    if !has_indic {
        for &(name, path) in &[
            ("win_vrinda", r"C:\Windows\Fonts\vrinda.ttf"),
            ("win_shonar", r"C:\Windows\Fonts\Shonar.ttf"),
            ("win_mangal", r"C:\Windows\Fonts\mangal.ttf"),
            ("win_kokila", r"C:\Windows\Fonts\kokila.ttf"),
            ("win_raavi", r"C:\Windows\Fonts\raavi.ttf"),
            ("win_latha", r"C:\Windows\Fonts\latha.ttf"),
            ("win_gautami", r"C:\Windows\Fonts\gautami.ttf"),
            ("win_shruti", r"C:\Windows\Fonts\shruti.ttf"),
            ("win_tunga", r"C:\Windows\Fonts\tunga.ttf"),
            ("win_kartika", r"C:\Windows\Fonts\kartika.ttf"),
            ("win_kalinga", r"C:\Windows\Fonts\kalinga.ttf"),
        ] {
            if let Ok(bytes) = std::fs::read(path) {
                fonts
                    .font_data
                    .insert(name.to_owned(), egui::FontData::from_owned(bytes));
                if let Some(fam) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
                    fam.push(name.to_owned());
                }
                added = true;
            }
        }
    }

    // Lightweight Arabic/Urdu/Hebrew system fallback (single file, <1 MB) for UI titles & buttons
    for &(name, path) in &[
        ("win_tahoma", r"C:\Windows\Fonts\tahoma.ttf"),
        ("win_segoeui", r"C:\Windows\Fonts\segoeui.ttf"),
        ("win_arial", r"C:\Windows\Fonts\arial.ttf"),
    ] {
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert(name.to_owned(), egui::FontData::from_owned(bytes));
            if let Some(fam) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
                fam.push(name.to_owned());
            }
            added = true;
            break;
        }
    }

    // Share loaded fallback font names with Monospace at zero extra RAM cost
    if added {
        let fallback_names: Vec<String> = fonts
            .families
            .get(&egui::FontFamily::Proportional)
            .map(|f| f.iter().filter(|n| n.starts_with("win_")).cloned().collect())
            .unwrap_or_default();
        if let Some(mono) = fonts.families.get_mut(&egui::FontFamily::Monospace) {
            for n in fallback_names {
                if !mono.contains(&n) {
                    mono.push(n);
                }
            }
        }
        ctx.set_fonts(fonts);
    }
}

pub fn apply_amoled_style(ctx: &Context) {
    let mut style = Style::default();
    let mut visuals = Visuals::dark();

    // Pure #000000 outer shell with #121212 floating panels and #242424 borderless inputs
    visuals.panel_fill = BG_BLACK;
    visuals.window_fill = BG_BLACK;
    visuals.extreme_bg_color = SURFACE_PILL;
    visuals.faint_bg_color = SURFACE_CARD;
    visuals.code_bg_color = SURFACE_CARD;
    visuals.override_text_color = None;

    visuals.window_rounding = Rounding::same(10.0);
    visuals.window_stroke = Stroke::NONE;
    visuals.popup_shadow = egui::epaint::Shadow::NONE;
    visuals.window_shadow = egui::epaint::Shadow::NONE;

    // Translucent Spotify-green selection highlight
    visuals.selection.bg_fill = Color32::from_rgba_unmultiplied(30, 215, 96, 90);
    visuals.selection.stroke = Stroke::new(1.0_f32, ACCENT_WHITE);

    visuals.widgets.noninteractive.bg_fill = SURFACE_PANEL;
    visuals.widgets.noninteractive.weak_bg_fill = SURFACE_PANEL;
    visuals.widgets.noninteractive.bg_stroke = Stroke::NONE;
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.noninteractive.rounding = Rounding::same(8.0);

    visuals.widgets.inactive.bg_fill = SURFACE_PILL;
    visuals.widgets.inactive.weak_bg_fill = SURFACE_PILL;
    visuals.widgets.inactive.bg_stroke = Stroke::NONE;
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.inactive.rounding = Rounding::same(8.0);

    visuals.widgets.hovered.bg_fill = SURFACE_HOVER;
    visuals.widgets.hovered.weak_bg_fill = SURFACE_HOVER;
    visuals.widgets.hovered.bg_stroke = Stroke::NONE;
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, ACCENT_WHITE);
    visuals.widgets.hovered.rounding = Rounding::same(8.0);

    visuals.widgets.active.bg_fill = ACCENT_WHITE;
    visuals.widgets.active.weak_bg_fill = ACCENT_WHITE;
    visuals.widgets.active.bg_stroke = Stroke::NONE;
    visuals.widgets.active.fg_stroke = Stroke::new(1.5_f32, BG_BLACK);
    visuals.widgets.active.rounding = Rounding::same(8.0);

    visuals.widgets.open.bg_fill = SURFACE_HOVER;
    visuals.widgets.open.bg_stroke = Stroke::NONE;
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

/// Borderless floating #121212 rounded panel separated purely by #000000 gutters.
pub fn panel_frame(margin_x: f32, margin_y: f32) -> egui::Frame {
    egui::Frame::none()
        .fill(SURFACE_PANEL)
        .stroke(Stroke::NONE)
        .rounding(Rounding::same(10.0))
        .inner_margin(egui::Margin::symmetric(margin_x, margin_y))
}

/// Borderless elevated #1A1A1A card.
pub fn card_frame() -> egui::Frame {
    egui::Frame::none()
        .fill(SURFACE_CARD)
        .stroke(Stroke::NONE)
        .rounding(Rounding::same(10.0))
        .inner_margin(egui::Margin::same(14.0))
}

/// Paint a silky GPU-interpolated vertical cross-fade glow across the top of a floating panel
/// while preserving crisp 10px rounded top corners.
pub fn paint_panel_crossfade(ui: &Ui, rect: Rect, top_color: Color32, bottom_color: Color32) {
    let glow_h = 220.0_f32.min(rect.height());
    if glow_h <= 12.0 {
        return;
    }
    let cap_h = 10.0_f32;
    let cap_rect = Rect::from_min_max(rect.min, pos2(rect.max.x, rect.min.y + cap_h));
    ui.painter().rect_filled(
        cap_rect,
        Rounding { nw: 10.0, ne: 10.0, sw: 0.0, se: 0.0 },
        top_color,
    );
    let fade_rect = Rect::from_min_max(
        pos2(rect.min.x, rect.min.y + cap_h),
        pos2(rect.max.x, rect.min.y + glow_h),
    );
    let mut mesh = Mesh::default();
    mesh.vertices.push(Vertex {
        pos: fade_rect.left_top(),
        uv: WHITE_UV,
        color: top_color,
    });
    mesh.vertices.push(Vertex {
        pos: fade_rect.right_top(),
        uv: WHITE_UV,
        color: top_color,
    });
    mesh.vertices.push(Vertex {
        pos: fade_rect.right_bottom(),
        uv: WHITE_UV,
        color: bottom_color,
    });
    mesh.vertices.push(Vertex {
        pos: fade_rect.left_bottom(),
        uv: WHITE_UV,
        color: bottom_color,
    });
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    ui.painter().add(egui::Shape::mesh(mesh));
}
