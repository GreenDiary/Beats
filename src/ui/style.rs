//! Beats AMOLED Pure-Black Design System (Nothing-inspired: absolute #000000 canvas, #FFFFFF accents, #D71921 red).
use egui::{
    pos2, vec2, Color32, Context, FontId, Pos2, Rect, Response, Rounding, Sense, Stroke, Style,
    TextStyle, Ui, Visuals,
};

pub const BG_BLACK: Color32 = Color32::from_rgb(0, 0, 0);
pub const SURFACE_CARD: Color32 = Color32::from_rgb(0, 0, 0);
pub const SURFACE_HOVER: Color32 = Color32::from_rgb(18, 18, 18);
pub const SURFACE_ACTIVE: Color32 = Color32::from_rgb(24, 24, 24);
pub const BORDER_HAIRLINE: Color32 = Color32::from_rgb(64, 64, 64);
/// Striking crisp white partition divider line separating primary UI regions.
pub const DIVIDER_WHITE: Color32 = Color32::from_rgb(215, 215, 215);
pub const TRACK_RAIL: Color32 = Color32::from_rgb(48, 48, 48);
pub const ACCENT_WHITE: Color32 = Color32::from_rgb(255, 255, 255);
pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(255, 255, 255);
pub const TEXT_SECONDARY: Color32 = Color32::from_rgb(148, 148, 148);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(92, 92, 92);
/// Signature Beats red accent.
pub const ACCENT_RED: Color32 = Color32::from_rgb(215, 25, 33);
pub const ACCENT_RED_HOVER: Color32 = Color32::from_rgb(238, 38, 48);
/// Success status accent (e.g. saved tags).
pub const ACCENT_GREEN: Color32 = Color32::from_rgb(34, 197, 94);

/// Load Windows system regional Unicode fallback font (Bengali, Hindi/Devanagari, Tamil, Telugu, etc.)
/// while keeping RAM minimal by loading only the single best comprehensive Indic font present.
pub fn install_system_fallback_fonts(ctx: &Context) {
    let mut fonts = egui::FontDefinitions::default();
    let mut added = false;

    // Nirmala UI (Win10/Win11) covers ALL Indian regional scripts (Bengali, Devanagari/Hindi,
    // Tamil, Telugu, Gujarati, Gurmukhi, Kannada, Malayalam, Oriya) in one file.
    // Prefer single-weight TTF (~1.4 MB) over multi-weight TTC (~3.5 MB) to keep RAM minimal,
    // and attach only to Proportional (lyrics & titles) so Monospace doesn't duplicate glyph atlases.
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

    // Fallback to individual Bengali + Devanagari fonts only if Nirmala was not found
    if !has_indic {
        for &(name, path) in &[
            ("win_vrinda", r"C:\Windows\Fonts\vrinda.ttf"),
            ("win_shonar", r"C:\Windows\Fonts\Shonar.ttf"),
            ("win_mangal", r"C:\Windows\Fonts\mangal.ttf"),
            ("win_kokila", r"C:\Windows\Fonts\kokila.ttf"),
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

    if added {
        ctx.set_fonts(fonts);
    }
}

pub fn apply_amoled_style(ctx: &Context) {
    let mut style = Style::default();
    let mut visuals = Visuals::dark();

    // True absolute #000000 AMOLED black everywhere
    visuals.panel_fill = BG_BLACK;
    visuals.window_fill = BG_BLACK;
    visuals.extreme_bg_color = BG_BLACK;
    visuals.faint_bg_color = BG_BLACK;
    visuals.code_bg_color = BG_BLACK;
    visuals.override_text_color = None;

    visuals.window_rounding = Rounding::same(16.0);
    visuals.window_stroke = Stroke::new(1.0_f32, BORDER_HAIRLINE);
    visuals.popup_shadow = egui::epaint::Shadow::NONE;
    visuals.window_shadow = egui::epaint::Shadow::NONE;

    // Translucent selection highlight so selecting text NEVER covers or hides existing text!
    visuals.selection.bg_fill = Color32::from_rgba_unmultiplied(215, 25, 33, 125);
    visuals.selection.stroke = Stroke::new(1.0_f32, ACCENT_WHITE);

    visuals.widgets.noninteractive.bg_fill = BG_BLACK;
    visuals.widgets.noninteractive.weak_bg_fill = BG_BLACK;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, DIVIDER_WHITE);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.noninteractive.rounding = Rounding::same(10.0);

    visuals.widgets.inactive.bg_fill = BG_BLACK;
    visuals.widgets.inactive.weak_bg_fill = BG_BLACK;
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

/// Pure-black AMOLED rounded-edge partition frame with dimmed white hairline border.
pub fn panel_frame(margin_x: f32, margin_y: f32) -> egui::Frame {
    egui::Frame::none()
        .fill(BG_BLACK)
        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(56, 56, 56)))
        .rounding(Rounding::same(16.0))
        .inner_margin(egui::Margin::symmetric(margin_x, margin_y))
}

pub fn card_frame() -> egui::Frame {
    egui::Frame::none()
        .fill(BG_BLACK)
        .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
        .rounding(Rounding::same(14.0))
        .inner_margin(egui::Margin::same(14.0))
}

/// Pill button with guaranteed high contrast: solid white + black text when active, pure black + white text otherwise.
pub fn pill_button(ui: &mut Ui, text: &str, active: bool) -> Response {
    let (fill, fg, stroke) = if active {
        (ACCENT_WHITE, BG_BLACK, Stroke::new(1.0_f32, ACCENT_WHITE))
    } else {
        (BG_BLACK, TEXT_PRIMARY, Stroke::new(1.0_f32, BORDER_HAIRLINE))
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
        (BG_BLACK, TEXT_SECONDARY, Stroke::new(1.0_f32, BORDER_HAIRLINE))
    };
    let btn = egui::Button::new(egui::RichText::new(text).small().color(fg).strong())
        .fill(fill)
        .stroke(stroke)
        .rounding(Rounding::same(999.0));
    ui.add(btn)
}

/// Signature rounded-rectangle red hardware indicator (Nothing-inspired accent everywhere).
pub fn paint_red_dot(ui: &mut Ui, radius: f32) {
    let side = (radius * 2.0).max(6.0);
    let (rect, _) = ui.allocate_exact_size(vec2(side + 4.0, side + 4.0), Sense::hover());
    let r = Rect::from_center_size(rect.center(), vec2(side, side));
    ui.painter().rect_filled(r, Rounding::same((side * 0.28).clamp(1.6, 3.0)), ACCENT_RED);
}

/// Signature rounded-rectangle red indicator block (Nothing-inspired branding accent).
pub fn paint_red_rect(ui: &mut Ui, w: f32, h: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(w + 4.0, h + 4.0), Sense::hover());
    let r = Rect::from_center_size(rect.center(), vec2(w, h));
    ui.painter().rect_filled(r, Rounding::same(2.2), ACCENT_RED);
}

fn nothing_glyph_5x7(ch: char) -> [&'static str; 7] {
    match ch.to_ascii_uppercase() {
        'A' => [".###.", "#...#", "#...#", "#####", "#...#", "#...#", "#...#"],
        'B' => ["####.", "#...#", "#...#", "####.", "#...#", "#...#", "####."],
        'C' => [".####", "#....", "#....", "#....", "#....", "#....", ".####"],
        'D' => ["####.", "#...#", "#...#", "#...#", "#...#", "#...#", "####."],
        'E' => ["#####", "#....", "#....", "####.", "#....", "#....", "#####"],
        'F' => ["#####", "#....", "#....", "####.", "#....", "#....", "#...."],
        'G' => [".####", "#....", "#....", "#..##", "#...#", "#...#", ".####"],
        'H' => ["#...#", "#...#", "#...#", "#####", "#...#", "#...#", "#...#"],
        'I' => [".###.", "..#..", "..#..", "..#..", "..#..", "..#..", ".###."],
        'J' => ["..###", "...#.", "...#.", "...#.", "#..#.", "#..#.", ".##.."],
        'K' => ["#...#", "#..#.", "#.#..", "##...", "#.#..", "#..#.", "#...#"],
        'L' => ["#....", "#....", "#....", "#....", "#....", "#....", "#####"],
        'M' => ["#...#", "##.##", "#.#.#", "#...#", "#...#", "#...#", "#...#"],
        'N' => ["#...#", "##..#", "#.#.#", "#..##", "#...#", "#...#", "#...#"],
        'O' => [".###.", "#...#", "#...#", "#...#", "#...#", "#...#", ".###."],
        'P' => ["####.", "#...#", "#...#", "####.", "#....", "#....", "#...."],
        'Q' => [".###.", "#...#", "#...#", "#...#", "#.#.#", "#..#.", ".##.#"],
        'R' => ["####.", "#...#", "#...#", "####.", "#.#..", "#..#.", "#...#"],
        'S' => [".####", "#....", "#....", ".###.", "....#", "....#", "####."],
        'T' => ["#####", "..#..", "..#..", "..#..", "..#..", "..#..", "..#.."],
        'U' => ["#...#", "#...#", "#...#", "#...#", "#...#", "#...#", ".###."],
        'V' => ["#...#", "#...#", "#...#", "#...#", ".#.#.", ".#.#.", "..#.."],
        'W' => ["#...#", "#...#", "#...#", "#...#", "#.#.#", "##.##", "#...#"],
        'X' => ["#...#", ".#.#.", "..#..", "..#..", "..#..", ".#.#.", "#...#"],
        'Y' => ["#...#", ".#.#.", "..#..", "..#..", "..#..", "..#..", "..#.."],
        'Z' => ["#####", "....#", "...#.", "..#..", ".#...", "#....", "#####"],
        '0' => [".###.", "#..##", "#.#.#", "#.#.#", "##..#", "#...#", ".###."],
        '1' => ["..#..", ".##..", "..#..", "..#..", "..#..", "..#..", ".###."],
        '2' => [".###.", "#...#", "....#", "..##.", ".#...", "#....", "#####"],
        '3' => ["####.", "....#", "....#", ".###.", "....#", "....#", "####."],
        '4' => ["#...#", "#...#", "#...#", "#####", "....#", "....#", "....#"],
        '5' => ["#####", "#....", "####.", "....#", "....#", "#...#", ".###."],
        '6' => [".###.", "#....", "####.", "#...#", "#...#", "#...#", ".###."],
        '7' => ["#####", "....#", "...#.", "..#..", ".#...", ".#...", ".#..."],
        '8' => [".###.", "#...#", "#...#", ".###.", "#...#", "#...#", ".###."],
        '9' => [".###.", "#...#", "#...#", ".####", "....#", "....#", ".###."],
        '-' => [".....", ".....", ".....", ".###.", ".....", ".....", "....."],
        '.' => [".....", ".....", ".....", ".....", ".....", "..#..", "..#.."],
        ':' => [".....", "..#..", ".....", ".....", ".....", "..#..", "....."],
        '/' => ["....#", "...#.", "...#.", "..#..", ".#...", ".#...", "#...."],
        '+' => [".....", "..#..", "..#..", "#####", "..#..", "..#..", "....."],
        '&' => [".##..", "#..#.", ".##..", ".#.#.", "#..#.", "#..#.", ".##.#"],
        '\'' => ["..#..", "..#..", ".....", ".....", ".....", ".....", "....."],
        '(' => ["...#.", "..#..", ".#...", ".#...", ".#...", "..#..", "...#."],
        ')' => [".#...", "..#..", "...#.", "...#.", "...#.", "..#..", ".#..."],
        _ => [".....", ".....", ".....", ".....", ".....", ".....", "....."],
    }
}

fn paint_nothing_glyphs_at(
    painter: &egui::Painter,
    origin: Pos2,
    text: &str,
    dot_pitch: f32,
    color: Color32,
) {
    let char_w = 5.0 * dot_pitch;
    let gap = dot_pitch * 1.35;
    let r = (dot_pitch * 0.39).max(0.72);
    let mut x = origin.x;
    for ch in text.chars() {
        if ch == ' ' {
            x += dot_pitch * 3.4;
            continue;
        }
        let g = nothing_glyph_5x7(ch);
        for (row, line) in g.iter().enumerate() {
            for (col, b) in line.bytes().enumerate() {
                if b == b'#' {
                    let cx = x + (col as f32 + 0.5) * dot_pitch;
                    let cy = origin.y + (row as f32 + 0.5) * dot_pitch;
                    painter.circle_filled(pos2(cx, cy), r, color);
                }
            }
        }
        x += char_w + gap;
    }
}

fn measure_nothing_width(text: &str, dot_pitch: f32) -> f32 {
    let char_w = 5.0 * dot_pitch;
    let gap = dot_pitch * 1.35;
    let mut w = 0.0_f32;
    let mut first = true;
    for ch in text.chars() {
        if ch == ' ' {
            w += dot_pitch * 3.4;
            first = true;
            continue;
        }
        if !first {
            w += gap;
        }
        w += char_w;
        first = false;
    }
    w
}

/// Paint any ASCII heading or label in authentic Nothing OS 5x7 dot-matrix typography at exact `height_px`.
/// Falls back cleanly to standard Unicode text for non-ASCII playlist titles.
pub fn paint_nothing_text(ui: &mut Ui, text: &str, height_px: f32, color: Color32) {
    if !text.is_ascii() {
        ui.label(egui::RichText::new(text).size(height_px * 1.15).strong().color(color));
        return;
    }
    let dot_pitch = (height_px / 7.0).max(1.25);
    let w = measure_nothing_width(text, dot_pitch).max(4.0);
    let (rect, _) = ui.allocate_exact_size(vec2(w, height_px), Sense::hover());
    paint_nothing_glyphs_at(ui.painter(), rect.min, text, dot_pitch, color);
}

/// Nothing-inspired 5x7 dot-matrix LED wordmark painted cleanly in vector circles.
pub fn paint_nothing_wordmark(ui: &mut Ui, text: &str, dot_pitch: f32) {
    paint_nothing_text(ui, text, dot_pitch * 7.0, ACCENT_WHITE);
}

/// Sidebar pill button rendered in compact Nothing OS dot-matrix font without increasing size.
pub const SIDEBAR_ICON_COUNT: usize = 18;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(usize)]
pub enum SidebarIcon {
    Home = 0,
    Songs = 1,
    Albums = 2,
    Artists = 3,
    Genres = 4,
    Folders = 5,
    RecentlyPlayed = 6,
    MostPlayed = 7,
    RecentlyAdded = 8,
    Favorites = 9,
    NeverPlayed = 10,
    Discovery = 11,
    Lossless = 12,
    HiRes = 13,
    YouTubeMusic = 14,
    SpotifyImport = 15,
    Settings = 16,
    About = 17,
}

pub fn nothing_nav_button(
    ui: &mut Ui,
    label: &str,
    active: bool,
    icon: Option<(&egui::TextureHandle, SidebarIcon)>,
) -> Response {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 30.0), Sense::click());
    let (fill, fg) = if active {
        (ACCENT_WHITE, BG_BLACK)
    } else if resp.hovered() {
        (SURFACE_HOVER, ACCENT_WHITE)
    } else {
        (BG_BLACK, TEXT_SECONDARY)
    };
    let p = ui.painter();
    p.rect_filled(rect, Rounding::same(999.0), fill);

    let text_left = if let Some((sheet, ic)) = icon {
        let idx = ic as usize;
        let u0 = idx as f32 / SIDEBAR_ICON_COUNT as f32;
        let u1 = (idx + 1) as f32 / SIDEBAR_ICON_COUNT as f32;
        let icon_sz = 15.0_f32;
        let icon_rect = Rect::from_center_size(
            pos2(rect.left() + 19.0, rect.center().y),
            vec2(icon_sz, icon_sz),
        );
        p.image(
            sheet.id(),
            icon_rect,
            Rect::from_min_max(pos2(u0, 0.0), pos2(u1, 1.0)),
            fg,
        );
        rect.left() + 35.0
    } else {
        rect.left() + 14.0
    };

    let max_w = (rect.right() - text_left - 12.0).max(36.0);
    if !label.is_ascii() {
        p.text(
            pos2(text_left, rect.center().y),
            egui::Align2::LEFT_CENTER,
            label,
            FontId::proportional(13.0),
            fg,
        );
    } else {
        let mut h = 9.6_f32;
        let mut pitch = h / 7.0;
        let measured = measure_nothing_width(label, pitch);
        if measured > max_w {
            let scale = max_w / measured;
            pitch = (pitch * scale).max(1.0);
            h = pitch * 7.0;
        }
        let oy = rect.center().y - h * 0.5;
        paint_nothing_glyphs_at(p, pos2(text_left, oy), label, pitch, fg);
    }
    resp
}

/// Close button: pure black with subtle border by default, solid RED only on hover.
pub fn close_button(ui: &mut Ui, size: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    let (fill, border, fg) = if resp.hovered() {
        (ACCENT_RED, ACCENT_RED_HOVER, ACCENT_WHITE)
    } else {
        (BG_BLACK, BORDER_HAIRLINE, TEXT_SECONDARY)
    };
    let p = ui.painter();
    p.rect_filled(rect, Rounding::same(8.0), fill);
    p.rect_stroke(rect, Rounding::same(8.0), Stroke::new(1.0_f32, border));
    let c = rect.center();
    let d = size * 0.22;
    let st = Stroke::new(1.8_f32, fg);
    p.line_segment([pos2(c.x - d, c.y - d), pos2(c.x + d, c.y + d)], st);
    p.line_segment([pos2(c.x + d, c.y - d), pos2(c.x - d, c.y + d)], st);
    resp
}

/// Minimalist rounded window control button (minimize / maximize).
pub fn window_ctrl_button(ui: &mut Ui, is_maximize: bool, size: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    let fill = if resp.hovered() { SURFACE_HOVER } else { BG_BLACK };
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

/// Solid white circular vector Play / Pause button (black triangle or twin pause bars).
pub fn play_pause_icon_button(ui: &mut Ui, playing: bool, size: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    let fill = if resp.hovered() {
        Color32::from_gray(235)
    } else {
        ACCENT_WHITE
    };
    let p = ui.painter();
    p.circle_filled(rect.center(), size * 0.5, fill);
    let c = rect.center();
    if playing {
        let bw = (size * 0.11).max(3.0);
        let bh = size * 0.34;
        let gap = size * 0.08;
        let left_bar = Rect::from_center_size(pos2(c.x - gap - bw * 0.5, c.y), vec2(bw, bh));
        let right_bar = Rect::from_center_size(pos2(c.x + gap + bw * 0.5, c.y), vec2(bw, bh));
        p.rect_filled(left_bar, Rounding::same(1.5), BG_BLACK);
        p.rect_filled(right_bar, Rounding::same(1.5), BG_BLACK);
    } else {
        let r = size * 0.21;
        let ox = size * 0.03; // optical center for play triangle
        let tri = vec![
            pos2(c.x - r * 0.72 + ox, c.y - r),
            pos2(c.x + r * 1.05 + ox, c.y),
            pos2(c.x - r * 0.72 + ox, c.y + r),
        ];
        p.add(egui::Shape::convex_polygon(tri, BG_BLACK, Stroke::NONE));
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
        (BG_BLACK, TEXT_SECONDARY, BORDER_HAIRLINE)
    };
    let p = ui.painter();
    p.rect_filled(rect, Rounding::same(999.0), fill);
    p.rect_stroke(rect, Rounding::same(999.0), Stroke::new(1.0_f32, border));

    let c = rect.center();
    let w = size * 0.24;
    let h = size * 0.16;
    let st = Stroke::new(1.6_f32, fg);
    p.line_segment([pos2(c.x - w, c.y - h), pos2(c.x + w, c.y + h)], st);
    p.line_segment([pos2(c.x - w, c.y + h), pos2(c.x + w, c.y - h)], st);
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
        (BG_BLACK, TEXT_SECONDARY, BORDER_HAIRLINE)
    };
    let p = ui.painter();
    p.rect_filled(rect, Rounding::same(999.0), fill);
    p.rect_stroke(rect, Rounding::same(999.0), Stroke::new(1.0_f32, border));

    let c = rect.center();
    let r = Rect::from_center_size(c, vec2(size * 0.46, size * 0.30));
    let st = Stroke::new(1.6_f32, fg);
    p.rect_stroke(r, Rounding::same(4.0), st);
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
    let fill = if resp.hovered() { SURFACE_HOVER } else { BG_BLACK };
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

/// Clean dotless horizontal slider: dark track rail + solid white progress bar (zero thumb dots).
pub fn beats_slider(
    ui: &mut Ui,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    width: f32,
) -> Response {
    let min = *range.start();
    let max = *range.end();
    let span = (max - min).max(1e-6);
    let height = 20.0_f32;
    let (rect, mut resp) = ui.allocate_exact_size(vec2(width.max(40.0), height), Sense::click_and_drag());

    let pad = 4.0_f32;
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
    let fill_x = rail_left + t * rail_w;
    let half_h = if resp.hovered() || resp.dragged() { 3.0 } else { 2.2 };
    let p = ui.painter();

    let rail_rect = Rect::from_min_max(pos2(rail_left, cy - half_h), pos2(rail_right, cy + half_h));
    p.rect_filled(rail_rect, Rounding::same(half_h), TRACK_RAIL);

    if fill_x > rail_left + 0.5 {
        let fill_rect = Rect::from_min_max(pos2(rail_left, cy - half_h), pos2(fill_x, cy + half_h));
        p.rect_filled(fill_rect, Rounding::same(half_h), ACCENT_WHITE);
    }

    resp
}

/// Clean dotless vertical slider for the 10-band Equalizer: dark rail + white center-anchored bar (zero dots).
pub fn beats_vslider(ui: &mut Ui, value: &mut f32, range: std::ops::RangeInclusive<f32>, height: f32) -> Response {
    let min = *range.start();
    let max = *range.end();
    let span = (max - min).max(1e-6);
    let width = 24.0_f32;
    let (rect, mut resp) = ui.allocate_exact_size(vec2(width, height.max(60.0)), Sense::click_and_drag());

    let pad = 6.0_f32;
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
    let val_y = bottom - t * rail_h;
    let zero_t = ((0.0 - min) / span).clamp(0.0, 1.0);
    let zero_y = bottom - zero_t * rail_h;
    let half_w = if resp.hovered() || resp.dragged() { 3.2 } else { 2.4 };
    let p = ui.painter();

    let rail_rect = Rect::from_min_max(pos2(cx - half_w, top), pos2(cx + half_w, bottom));
    p.rect_filled(rail_rect, Rounding::same(half_w), TRACK_RAIL);

    let f_top = val_y.min(zero_y);
    let f_bot = val_y.max(zero_y);
    if (f_bot - f_top) > 0.5 {
        p.rect_filled(
            Rect::from_min_max(pos2(cx - half_w, f_top), pos2(cx + half_w, f_bot)),
            Rounding::same(half_w),
            ACCENT_WHITE,
        );
    } else {
        p.rect_filled(
            Rect::from_min_max(pos2(cx - half_w - 1.0, zero_y - 1.0), pos2(cx + half_w + 1.0, zero_y + 1.0)),
            Rounding::same(1.0),
            ACCENT_WHITE,
        );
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
        (BG_BLACK, TEXT_SECONDARY, BORDER_HAIRLINE)
    };
    let p = ui.painter();
    p.rect_filled(rect, Rounding::same(8.0), fill);
    p.rect_stroke(rect, Rounding::same(8.0), Stroke::new(1.0_f32, border));

    let c = rect.center();
    let r = size * 0.23;
    let arm = size * 0.12;
    let st = Stroke::new(1.6_f32, fg);
    if !is_fullscreen {
        p.line_segment([pos2(c.x - r, c.y - r + arm), pos2(c.x - r, c.y - r)], st);
        p.line_segment([pos2(c.x - r, c.y - r), pos2(c.x - r + arm, c.y - r)], st);
        p.line_segment([pos2(c.x + r - arm, c.y - r), pos2(c.x + r, c.y - r)], st);
        p.line_segment([pos2(c.x + r, c.y - r), pos2(c.x + r, c.y - r + arm)], st);
        p.line_segment([pos2(c.x - r, c.y + r - arm), pos2(c.x - r, c.y + r)], st);
        p.line_segment([pos2(c.x - r, c.y + r), pos2(c.x - r + arm, c.y + r)], st);
        p.line_segment([pos2(c.x + r - arm, c.y + r), pos2(c.x + r, c.y + r)], st);
        p.line_segment([pos2(c.x + r, c.y + r), pos2(c.x + r, c.y + r - arm)], st);
    } else {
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

