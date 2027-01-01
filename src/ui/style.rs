//! Beats v2.0.7 Borderless Tonal Design System (Spotify-inspired: #000000 shell, #121212 floating panels,
//! zero lines/borders, ambient cross-fade header glow, and vibrant #1ED760 green + #FFFFFF accents).
use egui::{
    epaint::{Mesh, Vertex, WHITE_UV},
    pos2, vec2, Color32, Context, FontId, Pos2, Rect, Response, Rounding, Sense, Stroke, Style,
    TextStyle, Ui, Visuals,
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

/// Borderless Spotify-style pill button: solid white + black text when active, #2A2A2A + white text otherwise.
pub fn pill_button(ui: &mut Ui, text: &str, active: bool) -> Response {
    let (fill, fg) = if active {
        (ACCENT_WHITE, BG_BLACK)
    } else {
        (Color32::from_rgba_unmultiplied(255, 255, 255, 22), TEXT_PRIMARY)
    };
    let btn = egui::Button::new(egui::RichText::new(text).color(fg).strong())
        .fill(fill)
        .stroke(Stroke::NONE)
        .rounding(Rounding::same(999.0));
    ui.add(btn)
}

/// Uniform header action pill button: identical height, min width, and fill for every button
/// in a track-list or playlist header. Active toggles (e.g. Shuffle) use green text;
/// destructive actions (e.g. Delete) tint red on hover only.
pub fn header_action_button(ui: &mut Ui, label: &str, active: bool, destructive: bool) -> Response {
    let font = FontId::proportional(13.0);
    let galley = ui.fonts(|f| f.layout_no_wrap(label.to_owned(), font.clone(), TEXT_PRIMARY));
    let w = (galley.size().x + 28.0_f32).max(76.0_f32);
    let h = 30.0_f32;
    let (rect, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
    let (fill, fg) = if resp.hovered() && destructive {
        (ACCENT_RED, ACCENT_WHITE)
    } else if resp.hovered() {
        (
            Color32::from_rgba_unmultiplied(255, 255, 255, 38),
            if active { ACCENT_GREEN } else { ACCENT_WHITE },
        )
    } else {
        (
            Color32::from_rgba_unmultiplied(255, 255, 255, 22),
            if active { ACCENT_GREEN } else { TEXT_PRIMARY },
        )
    };
    let p = ui.painter();
    p.rect_filled(rect, Rounding::same(999.0), fill);
    p.text(rect.center(), egui::Align2::CENTER_CENTER, label, font, fg);
    resp
}

/// Borderless compact selectable chip.
pub fn chip_button(ui: &mut Ui, text: &str, selected: bool) -> Response {
    let (fill, fg) = if selected {
        (ACCENT_WHITE, BG_BLACK)
    } else {
        (SURFACE_PILL, TEXT_SECONDARY)
    };
    let btn = egui::Button::new(egui::RichText::new(text).small().color(fg).strong())
        .fill(fill)
        .stroke(Stroke::NONE)
        .rounding(Rounding::same(999.0));
    ui.add(btn)
}

/// Borderless pill-shaped toggle switch matching Beats's tonal palette (#1ED760 green when active).
pub fn beats_toggle(ui: &mut Ui, on: &mut bool) -> Response {
    let desired = vec2(38.0, 20.0);
    let enabled = ui.is_enabled();
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, mut resp) = ui.allocate_exact_size(desired, sense);
    if enabled && resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, enabled, *on, ""));
    let how_on = ui.ctx().animate_bool(resp.id, *on);
    let radius = rect.height() * 0.5;
    let track_col = if !enabled {
        Color32::from_rgb(42, 42, 42)
    } else if *on {
        if resp.hovered() {
            Color32::from_rgb(45, 226, 108)
        } else {
            ACCENT_GREEN
        }
    } else if resp.hovered() {
        Color32::from_rgb(68, 68, 68)
    } else {
        Color32::from_rgb(54, 54, 54)
    };
    let thumb_col = if !enabled {
        Color32::from_rgb(130, 130, 130)
    } else if *on || resp.hovered() {
        ACCENT_WHITE
    } else {
        Color32::from_rgb(214, 214, 214)
    };
    let p = ui.painter();
    p.rect_filled(rect, Rounding::same(radius), track_col);
    let cx = (rect.left() + radius) + how_on * ((rect.right() - radius) - (rect.left() + radius));
    p.circle_filled(pos2(cx, rect.center().y), radius - 3.0, thumb_col);
    if enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    }
}

/// Spotify-style audio-reactive 3-bar vibrant green playing indicator.
pub fn paint_playing_bars(ui: &mut Ui, radius: f32, levels: [f32; 3]) {
    let h = (radius * 3.0).clamp(10.0, 14.0);
    let w = (h * 0.92).max(10.0);
    let (rect, _) = ui.allocate_exact_size(vec2(w + 2.0, h + 2.0), Sense::hover());
    let p = ui.painter();
    let bw = (w * 0.22).max(2.0);
    let gap = (w - bw * 3.0) * 0.5;
    let base_y = rect.bottom() - 1.0;
    for (idx, &frac) in levels.iter().enumerate() {
        let bh = (h * frac.clamp(0.16, 1.0)).max(2.0);
        let x0 = rect.left() + 1.0 + idx as f32 * (bw + gap);
        let r = Rect::from_min_max(pos2(x0, base_y - bh), pos2(x0 + bw, base_y));
        p.rect_filled(r, Rounding::same(1.0), ACCENT_GREEN);
    }
}

/// Paint a crisp modern sans-serif section heading.
pub fn paint_nothing_text(ui: &mut Ui, text: &str, height_px: f32, color: Color32) {
    ui.label(
        egui::RichText::new(text)
            .size((height_px * 1.28).clamp(15.0, 28.0))
            .strong()
            .color(color),
    );
}

/// Borderless circular Back (<) / Forward (>) navigation button beside the top-left app logo.
pub fn nav_arrow_button(ui: &mut Ui, is_forward: bool, enabled: bool) -> Response {
    let size = 30.0_f32;
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), sense);
    let (fill, fg) = if !enabled {
        (Color32::from_rgb(18, 18, 18), Color32::from_rgb(76, 76, 76))
    } else if resp.hovered() {
        (SURFACE_HOVER, ACCENT_WHITE)
    } else {
        (Color32::from_rgb(24, 24, 24), TEXT_SECONDARY)
    };
    let p = ui.painter();
    p.circle_filled(rect.center(), size * 0.5, fill);
    let c = rect.center();
    let dx = 3.2_f32;
    let dy = 5.0_f32;
    let st = Stroke::new(1.7_f32, fg);
    if is_forward {
        p.line_segment([pos2(c.x - dx * 0.6, c.y - dy), pos2(c.x + dx, c.y)], st);
        p.line_segment([pos2(c.x + dx, c.y), pos2(c.x - dx * 0.6, c.y + dy)], st);
    } else {
        p.line_segment([pos2(c.x + dx * 0.6, c.y - dy), pos2(c.x - dx, c.y)], st);
        p.line_segment([pos2(c.x - dx, c.y), pos2(c.x + dx * 0.6, c.y + dy)], st);
    }
    resp
}

/// Borderless sidebar collapse/expand toggle button matching modern panel-with-chevron SVG icons.
pub fn sidebar_collapse_button(ui: &mut Ui, collapsed: bool) -> Response {
    let size = 30.0_f32;
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    let (fill, fg) = if resp.hovered() {
        (SURFACE_HOVER, ACCENT_WHITE)
    } else {
        (Color32::TRANSPARENT, TEXT_SECONDARY)
    };
    let p = ui.painter();
    if fill != Color32::TRANSPARENT {
        p.rect_filled(rect, Rounding::same(8.0), fill);
    }
    let c = rect.center();
    // Exact 24x24 viewBox geometry from sidebar-collapse.svg / sidebar-expand.svg
    let icon_sz = 18.0_f32;
    let sc = icon_sz / 24.0;
    let ox = c.x - icon_sz * 0.5;
    let oy = c.y - icon_sz * 0.5;
    let pt = |x: f32, y: f32| pos2(ox + x * sc, oy + y * sc);
    let st = Stroke::new((2.0 * sc).max(1.45), fg);

    // Outer panel rect (x=3..21, y=3..21, rx=2) + left sidebar divider (x=9, y=3..21)
    let box_rect = Rect::from_min_max(pt(3.0, 3.0), pt(21.0, 21.0));
    p.rect_stroke(box_rect, Rounding::same(2.0 * sc), st);
    p.line_segment([pt(9.0, 3.0), pt(9.0, 21.0)], st);

    if collapsed {
        // sidebar-expand.svg: right-pointing chevron (14,9) -> (17,12) -> (14,15)
        p.add(egui::Shape::line(vec![pt(14.0, 9.0), pt(17.0, 12.0), pt(14.0, 15.0)], st));
    } else {
        // sidebar-collapse.svg: left-pointing chevron (16,15) -> (13,12) -> (16,9)
        p.add(egui::Shape::line(vec![pt(16.0, 15.0), pt(13.0, 12.0), pt(16.0, 9.0)], st));
    }
    resp
}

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

/// Number of 64×64 Now Playing icons in `assets/action_icons.png`.
pub const ACTION_ICON_COUNT: usize = 3;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ActionIcon {
    Lyrics = 0,
    SearchLyrics = 1,
    Analyzer = 2,
}

/// Paint a crisp tinted icon from the embedded `assets/action_icons.png` sprite sheet.
pub fn paint_action_icon(
    painter: &egui::Painter,
    center: Pos2,
    size: f32,
    sheet: &egui::TextureHandle,
    icon: ActionIcon,
    tint: Color32,
) {
    let idx = icon as usize;
    let u0 = idx as f32 / ACTION_ICON_COUNT as f32;
    let u1 = (idx + 1) as f32 / ACTION_ICON_COUNT as f32;
    let rect = Rect::from_center_size(center, vec2(size, size));
    painter.image(
        sheet.id(),
        rect,
        Rect::from_min_max(pos2(u0, 0.0), pos2(u1, 1.0)),
        tint,
    );
}

/// Borderless circular icon button powered by `assets/action_icons.png` (Now Playing controls).
pub fn action_icon_button(
    ui: &mut Ui,
    sheet: Option<&egui::TextureHandle>,
    icon: ActionIcon,
    active: bool,
    btn_size: f32,
    icon_size: f32,
    pill_bg: bool,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(btn_size, btn_size), Sense::click());
    let (fill, fg) = if active {
        (ACCENT_WHITE, BG_BLACK)
    } else if resp.hovered() {
        (SURFACE_HOVER, ACCENT_WHITE)
    } else if pill_bg {
        (SURFACE_PILL, TEXT_SECONDARY)
    } else {
        (Color32::TRANSPARENT, TEXT_SECONDARY)
    };
    if fill != Color32::TRANSPARENT {
        ui.painter().circle_filled(rect.center(), btn_size * 0.5, fill);
    }
    if let Some(tex) = sheet {
        paint_action_icon(ui.painter(), rect.center(), icon_size, tex, icon, fg);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Pure-vector player-strip Queue icon button (matches Queue.svg geometry, razor-sharp at any DPI).
pub fn queue_icon_button(ui: &mut Ui, active: bool, btn_size: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(btn_size, btn_size), Sense::click());
    let (fill, fg) = if active {
        (ACCENT_WHITE, BG_BLACK)
    } else if resp.hovered() {
        (SURFACE_HOVER, ACCENT_WHITE)
    } else {
        (Color32::TRANSPARENT, TEXT_SECONDARY)
    };
    let p = ui.painter();
    if fill != Color32::TRANSPARENT {
        p.circle_filled(rect.center(), btn_size * 0.5, fill);
    }
    let icon_sz = 17.0_f32;
    let ox = rect.center().x - icon_sz * 0.5;
    let oy = rect.center().y - icon_sz * 0.5;
    let s = icon_sz / 24.0;
    let pt = |x: f32, y: f32| pos2(ox + x * s, oy + y * s);
    let st = Stroke::new((2.0 * s).max(1.35), fg);
    // M16 5H3 m8 7H3 m8 7H3 m18-3V5 + circle(18, 16, r=3)
    p.line_segment([pt(3.0, 5.0), pt(16.0, 5.0)], st);
    p.line_segment([pt(3.0, 12.0), pt(11.0, 12.0)], st);
    p.line_segment([pt(3.0, 19.0), pt(11.0, 19.0)], st);
    p.line_segment([pt(21.0, 5.0), pt(21.0, 16.0)], st);
    p.circle_stroke(pt(18.0, 16.0), 3.0 * s, st);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Pure-vector player-strip Sleep Timer icon button (matches Sleep timer.svg `zZ` geometry).
pub fn sleep_timer_icon_button(ui: &mut Ui, active: bool, btn_size: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(btn_size, btn_size), Sense::click());
    let (fill, fg) = if active {
        (ACCENT_WHITE, BG_BLACK)
    } else if resp.hovered() {
        (SURFACE_HOVER, ACCENT_WHITE)
    } else {
        (Color32::TRANSPARENT, TEXT_SECONDARY)
    };
    let p = ui.painter();
    if fill != Color32::TRANSPARENT {
        p.circle_filled(rect.center(), btn_size * 0.5, fill);
    }
    let icon_sz = 17.0_f32;
    let ox = rect.center().x - icon_sz * 0.5;
    let oy = rect.center().y - icon_sz * 0.5;
    let s = icon_sz / 24.0;
    let pt = |x: f32, y: f32| pos2(ox + x * s, oy + y * s);
    let st = Stroke::new((2.0 * s).max(1.35), fg);
    // Lower z: (4,12)->(10,12)->(4,20)->(10,20)
    p.add(egui::Shape::line(
        vec![pt(4.0, 12.0), pt(10.0, 12.0), pt(4.0, 20.0), pt(10.0, 20.0)],
        st,
    ));
    // Upper Z: (14,4)->(20,4)->(14,12)->(20,12)
    p.add(egui::Shape::line(
        vec![pt(14.0, 4.0), pt(20.0, 4.0), pt(14.0, 12.0), pt(20.0, 12.0)],
        st,
    ));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Pure-vector player-strip Volume icon button (dynamic Mute / Min / Max matching user SVGs).
pub fn volume_icon_button(ui: &mut Ui, muted: bool, volume: f32, btn_size: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(btn_size, btn_size), Sense::click());
    let (fill, fg) = if muted {
        (ACCENT_WHITE, BG_BLACK)
    } else if resp.hovered() {
        (SURFACE_HOVER, ACCENT_WHITE)
    } else {
        (Color32::TRANSPARENT, TEXT_SECONDARY)
    };
    let p = ui.painter();
    if fill != Color32::TRANSPARENT {
        p.circle_filled(rect.center(), btn_size * 0.5, fill);
    }
    let icon_sz = 18.0_f32;
    let ox = rect.center().x - icon_sz * 0.5;
    let oy = rect.center().y - icon_sz * 0.5;
    let s = icon_sz / 24.0;
    let pt = |x: f32, y: f32| pos2(ox + x * s, oy + y * s);
    let st = Stroke::new((1.65 * s).max(1.3), fg);
    // Speaker body outline (matches speaker cone in mute / volume min / volume max SVGs)
    p.add(egui::Shape::closed_line(
        vec![
            pt(3.0, 9.0),
            pt(7.8, 9.0),
            pt(13.8, 4.2),
            pt(13.8, 19.8),
            pt(7.8, 15.0),
            pt(3.0, 15.0),
        ],
        st,
    ));
    let draw_arc = |radius: f32| {
        let segs = 10usize;
        let a0 = -0.66_f32;
        let a1 = 0.66_f32;
        let c = pt(13.0, 12.0);
        let pts: Vec<Pos2> = (0..=segs)
            .map(|k| {
                let a = a0 + (a1 - a0) * (k as f32 / segs as f32);
                pos2(c.x + radius * s * a.cos(), c.y + radius * s * a.sin())
            })
            .collect();
        p.add(egui::Shape::line(pts, st));
    };
    let is_muted = muted || volume <= 0.001;
    if is_muted {
        draw_arc(5.2);
        draw_arc(8.2);
        // Diagonal slash matching mute.svg
        p.line_segment([pt(2.8, 2.8), pt(21.2, 21.2)], Stroke::new((1.85 * s).max(1.45), fg));
    } else if volume <= 0.5 {
        draw_arc(5.2);
    } else {
        draw_arc(5.2);
        draw_arc(8.2);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Pure-vector sidebar New Playlist `+` icon button aligned to the 20 px sidebar icon axis.
pub fn new_playlist_plus_button(ui: &mut Ui, active: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(40.0, 28.0), Sense::click());
    let center = pos2(rect.left() + 20.0, rect.center().y);
    let (fill, fg) = if active {
        (ACCENT_WHITE, BG_BLACK)
    } else if resp.hovered() {
        (SURFACE_HOVER, ACCENT_WHITE)
    } else {
        (SURFACE_PILL, TEXT_SECONDARY)
    };
    let p = ui.painter();
    p.circle_filled(center, 13.0, fill);
    let half = 5.0_f32;
    let st = Stroke::new(1.75_f32, fg);
    p.line_segment([pos2(center.x - half, center.y), pos2(center.x + half, center.y)], st);
    p.line_segment([pos2(center.x, center.y - half), pos2(center.x, center.y + half)], st);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Paint a deep, glossy Obsidian Liquid Glass capsule pill matching Beats Android's bottom nav:
/// rich smoked-obsidian vertical gradient (zero milky haze) with a sub-pixel anti-aliased
/// specular rim border.
pub fn paint_liquid_glass_pill(painter: &egui::Painter, rect: Rect, active: bool) {
    let w = rect.width();
    let h = rect.height();
    if w <= 2.0 || h <= 2.0 {
        return;
    }
    let r = (h * 0.5).min(w * 0.5);
    let lerp_f = |a: f32, b: f32, u: f32| -> f32 { a + (b - a) * u.clamp(0.0, 1.0) };
    let sample_stops = |t: f32, stops: &[(f32, [f32; 4])]| -> Color32 {
        let t = t.clamp(0.0, 1.0);
        for w_pair in stops.windows(2) {
            let (t0, c0) = w_pair[0];
            let (t1, c1) = w_pair[1];
            if t <= t1 {
                let u = if (t1 - t0).abs() > 1e-5 { (t - t0) / (t1 - t0) } else { 0.0 };
                return Color32::from_rgba_unmultiplied(
                    lerp_f(c0[0], c1[0], u).round().clamp(0.0, 255.0) as u8,
                    lerp_f(c0[1], c1[1], u).round().clamp(0.0, 255.0) as u8,
                    lerp_f(c0[2], c1[2], u).round().clamp(0.0, 255.0) as u8,
                    lerp_f(c0[3], c1[3], u).round().clamp(0.0, 255.0) as u8,
                );
            }
        }
        let c = stops.last().unwrap().1;
        Color32::from_rgba_unmultiplied(c[0] as u8, c[1] as u8, c[2] as u8, c[3] as u8)
    };

    // 1. Native anti-aliased obsidian base silhouette so the capsule edge is razor-smooth
    let base_col = if active {
        Color32::from_rgb(24, 24, 26)
    } else {
        Color32::from_rgba_unmultiplied(20, 20, 22, 165)
    };
    painter.rect_filled(rect, Rounding::same(r), base_col);

    // 2. Exact Android BeatsBottomNav vertical gradient (0x36FFFFFF @ 0.0 -> 0x18FFFFFF @ 0.48 -> 0x24FFFFFF @ 1.0 over VoidBlack)
    let fill_rect = rect.shrink(0.5);
    let fh = fill_rect.height().max(1.0);
    let fr = (r - 0.5).max(0.5);
    let active_fill: [(f32, [f32; 4]); 3] = [
        (0.00, [54.0, 54.0, 56.0, 255.0]),
        (0.48, [24.0, 24.0, 26.0, 255.0]),
        (1.00, [36.0, 36.0, 38.0, 255.0]),
    ];
    let hover_fill: [(f32, [f32; 4]); 3] = [
        (0.00, [46.0, 46.0, 49.0, 185.0]),
        (0.48, [20.0, 20.0, 22.0, 165.0]),
        (1.00, [28.0, 28.0, 30.0, 175.0]),
    ];
    const SLICES: usize = 32;
    let mut fill_mesh = Mesh::default();
    for k in 0..=SLICES {
        let frac = 0.5 * (1.0 - (std::f32::consts::PI * (k as f32) / (SLICES as f32)).cos());
        let y = fill_rect.top() + frac * fh;
        let dx = if y < fill_rect.top() + fr {
            let dy = (fill_rect.top() + fr) - y;
            fr - (fr * fr - dy * dy).max(0.0).sqrt()
        } else if y > fill_rect.bottom() - fr {
            let dy = y - (fill_rect.bottom() - fr);
            fr - (fr * fr - dy * dy).max(0.0).sqrt()
        } else {
            0.0
        };
        let x_l = (fill_rect.left() + dx).min(fill_rect.center().x);
        let x_r = (fill_rect.right() - dx).max(fill_rect.center().x);
        let col = if active {
            sample_stops(frac, &active_fill)
        } else {
            sample_stops(frac, &hover_fill)
        };
        fill_mesh.vertices.push(Vertex { pos: pos2(x_l, y), uv: WHITE_UV, color: col });
        fill_mesh.vertices.push(Vertex { pos: pos2(x_r, y), uv: WHITE_UV, color: col });
        if k > 0 {
            let base = ((k - 1) * 2) as u32;
            fill_mesh.add_triangle(base, base + 1, base + 3);
            fill_mesh.add_triangle(base, base + 3, base + 2);
        }
    }
    painter.add(egui::Shape::mesh(fill_mesh));

    // 3. Exact Android 1px specular vertical-gradient rim (0x66FFFFFF @ 0.0 -> 0x1CFFFFFF @ 0.55 -> 0x3DFFFFFF @ 1.0)
    let rim_stops: [(f32, [f32; 4]); 3] = if active {
        [
            (0.00, [255.0, 255.0, 255.0, 102.0]),
            (0.55, [255.0, 255.0, 255.0, 28.0]),
            (1.00, [255.0, 255.0, 255.0, 61.0]),
        ]
    } else {
        [
            (0.00, [255.0, 255.0, 255.0, 51.0]),
            (0.55, [255.0, 255.0, 255.0, 14.0]),
            (1.00, [255.0, 255.0, 255.0, 30.0]),
        ]
    };
    let inner = rect.shrink(0.5);
    let cr = (r - 0.5).max(0.5);
    const ARC_STEPS: usize = 20;
    let corners = [
        (pos2(inner.right() - cr, inner.top() + cr), -std::f32::consts::FRAC_PI_2, 0.0_f32),
        (pos2(inner.right() - cr, inner.bottom() - cr), 0.0_f32, std::f32::consts::FRAC_PI_2),
        (pos2(inner.left() + cr, inner.bottom() - cr), std::f32::consts::FRAC_PI_2, std::f32::consts::PI),
        (pos2(inner.left() + cr, inner.top() + cr), std::f32::consts::PI, std::f32::consts::PI * 1.5),
    ];
    let mut rim_mesh = Mesh::default();
    let mut ring_count: u32 = 0;
    let feather = 0.75_f32;
    for &(center, a_start, a_end) in &corners {
        for s in 0..=ARC_STEPS {
            let a = a_start + (a_end - a_start) * (s as f32 / ARC_STEPS as f32);
            let (sin_a, cos_a) = a.sin_cos();
            let px = center.x + cr * cos_a;
            let py = center.y + cr * sin_a;
            let t = ((py - rect.top()) / h).clamp(0.0, 1.0);
            let col = sample_stops(t, &rim_stops);
            rim_mesh.vertices.push(Vertex {
                pos: pos2(px + feather * cos_a, py + feather * sin_a),
                uv: WHITE_UV,
                color: Color32::TRANSPARENT,
            });
            rim_mesh.vertices.push(Vertex {
                pos: pos2(px, py),
                uv: WHITE_UV,
                color: col,
            });
            rim_mesh.vertices.push(Vertex {
                pos: pos2(px - feather * cos_a, py - feather * sin_a),
                uv: WHITE_UV,
                color: Color32::TRANSPARENT,
            });
            ring_count += 1;
        }
    }
    for i in 0..ring_count {
        let j = (i + 1) % ring_count;
        let i0 = i * 3;
        let j0 = j * 3;
        // Outer feather quad
        rim_mesh.add_triangle(i0, j0, j0 + 1);
        rim_mesh.add_triangle(i0, j0 + 1, i0 + 1);
        // Inner feather quad
        rim_mesh.add_triangle(i0 + 1, j0 + 1, j0 + 2);
        rim_mesh.add_triangle(i0 + 1, j0 + 2, i0 + 2);
    }
    painter.add(egui::Shape::mesh(rim_mesh));
}

/// Liquid-glass circular Home icon button for the upper-middle header beside the pill search bar.
pub fn home_circle_button(
    ui: &mut Ui,
    active: bool,
    icon: Option<(&egui::TextureHandle, SidebarIcon)>,
) -> Response {
    let size = 38.0_f32;
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    let fg = if active || resp.hovered() {
        ACCENT_WHITE
    } else {
        TEXT_SECONDARY
    };
    let p = ui.painter();
    if active {
        paint_liquid_glass_pill(p, rect, true);
    } else if resp.hovered() {
        paint_liquid_glass_pill(p, rect, false);
    } else {
        p.circle_filled(rect.center(), size * 0.5, Color32::from_rgb(31, 31, 31));
    }
    if let Some((sheet, ic)) = icon {
        let idx = ic as usize;
        let u0 = idx as f32 / SIDEBAR_ICON_COUNT as f32;
        let u1 = (idx + 1) as f32 / SIDEBAR_ICON_COUNT as f32;
        let icon_rect = Rect::from_center_size(rect.center(), vec2(18.0, 18.0));
        p.image(
            sheet.id(),
            icon_rect,
            Rect::from_min_max(pos2(u0, 0.0), pos2(u1, 1.0)),
            fg,
        );
    }
    resp
}

/// Paint a crisp vector magnifying glass icon inside the pill search bar.
/// Crisp vector Lucide `square-pen` icon (matching `edit-title-lucide-square-pen.svg`).
pub fn paint_edit_title_icon(painter: &egui::Painter, center: Pos2, size: f32, color: Color32) {
    let s = size / 24.0;
    let ox = center.x - 12.0 * s;
    let oy = center.y - 12.0 * s;
    let pt = |x: f32, y: f32| pos2(ox + x * s, oy + y * s);
    let stroke = Stroke::new((1.8_f32 * s).max(1.2), color);
    // Open rounded square border (top-right left open for pen tip)
    let box_pts = vec![
        pt(12.0, 3.0),
        pt(5.0, 3.0),
        pt(3.5, 3.5),
        pt(3.0, 5.0),
        pt(3.0, 19.0),
        pt(3.5, 20.5),
        pt(5.0, 21.0),
        pt(19.0, 21.0),
        pt(20.5, 20.5),
        pt(21.0, 19.0),
        pt(21.0, 12.0),
    ];
    painter.add(egui::Shape::line(box_pts, stroke));
    let nib_pts = vec![
        pt(8.5, 15.5),
        pt(9.3, 12.6),
        pt(18.4, 2.6),
        pt(21.4, 5.6),
        pt(11.4, 14.7),
        pt(8.5, 15.5),
    ];
    painter.add(egui::Shape::line(nib_pts, stroke));
}

/// Crisp vector Bootstrap `check-circle` icon (16×16 viewBox) for compact Save action.
pub fn paint_check_circle_icon(painter: &egui::Painter, center: Pos2, size: f32, color: Color32) {
    let s = size / 16.0;
    let ox = center.x - 8.0 * s;
    let oy = center.y - 8.0 * s;
    let pt = |x: f32, y: f32| pos2(ox + x * s, oy + y * s);
    let stroke = Stroke::new((1.35_f32 * s).max(1.2), color);
    painter.circle_stroke(center, 7.2 * s, stroke);
    let check_pts = vec![pt(4.8, 8.3), pt(7.0, 10.5), pt(11.2, 5.5)];
    painter.add(egui::Shape::line(check_pts, stroke));
}

/// Crisp vector Bootstrap `x-circle` icon (16×16 viewBox) for compact Cancel action.
pub fn paint_x_circle_icon(painter: &egui::Painter, center: Pos2, size: f32, color: Color32) {
    let s = size / 16.0;
    let ox = center.x - 8.0 * s;
    let oy = center.y - 8.0 * s;
    let pt = |x: f32, y: f32| pos2(ox + x * s, oy + y * s);
    let stroke = Stroke::new((1.35_f32 * s).max(1.2), color);
    painter.circle_stroke(center, 7.2 * s, stroke);
    painter.line_segment([pt(5.3, 5.3), pt(10.7, 10.7)], stroke);
    painter.line_segment([pt(10.7, 5.3), pt(5.3, 10.7)], stroke);
}

pub fn paint_search_icon(painter: &egui::Painter, center: Pos2, radius: f32, color: Color32) {
    let st = Stroke::new(1.7_f32, color);
    let c = pos2(center.x - 1.5, center.y - 1.5);
    painter.circle_stroke(c, radius, st);
    let d = radius * 0.72;
    painter.line_segment(
        [pos2(c.x + d, c.y + d), pos2(c.x + d + 4.2, c.y + d + 4.2)],
        st,
    );
}

/// Liquid Glass capsule sidebar navigation button (matching Beats Android bottom nav glass pill)
/// supporting both expanded and icon-only collapsed modes.
pub fn nothing_nav_button(
    ui: &mut Ui,
    label: &str,
    active: bool,
    compact: bool,
    icon: Option<(&egui::TextureHandle, SidebarIcon)>,
) -> Response {
    let avail_w = ui.available_width();
    if compact {
        let h = 36.0;
        let (rect, resp) = ui.allocate_exact_size(vec2(avail_w, h), Sense::click());
        let fg = if active || resp.hovered() {
            ACCENT_WHITE
        } else {
            TEXT_SECONDARY
        };
        let p = ui.painter();
        if active {
            paint_liquid_glass_pill(p, rect, true);
        } else if resp.hovered() {
            paint_liquid_glass_pill(p, rect, false);
        }
        if let Some((sheet, ic)) = icon {
            let idx = ic as usize;
            let u0 = idx as f32 / SIDEBAR_ICON_COUNT as f32;
            let u1 = (idx + 1) as f32 / SIDEBAR_ICON_COUNT as f32;
            let icon_rect = Rect::from_center_size(rect.center(), vec2(18.0, 18.0));
            p.image(
                sheet.id(),
                icon_rect,
                Rect::from_min_max(pos2(u0, 0.0), pos2(u1, 1.0)),
                if active { ACCENT_WHITE } else { fg },
            );
        } else {
            let ch = label.chars().next().unwrap_or('♪').to_ascii_uppercase().to_string();
            p.text(rect.center(), egui::Align2::CENTER_CENTER, ch, FontId::proportional(13.0), fg);
        }
        return resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(label);
    }

    // Expanded sidebar: content-fitted Obsidian Liquid Glass capsule aligned flush left,
    // with symmetrical horizontal padding matching the pill's capsule curve.
    let h = 32.0_f32;
    let pad_x = 13.0_f32;
    let font = FontId::proportional(13.2);
    let max_text_w = (avail_w - pad_x * 2.0).max(32.0);
    let mut display = label.to_string();
    let mut truncated = false;
    let mut text_w = ui.painter().layout_no_wrap(display.clone(), font.clone(), ACCENT_WHITE).size().x;
    if text_w > max_text_w {
        truncated = true;
        let mut raw = label.to_string();
        while raw.chars().count() > 1 {
            raw.pop();
            let candidate = format!("{raw}\u{2026}");
            let cw = ui.painter().layout_no_wrap(candidate.clone(), font.clone(), ACCENT_WHITE).size().x;
            display = candidate;
            text_w = cw;
            if cw <= max_text_w {
                break;
            }
        }
    }
    let pill_w = (text_w + pad_x * 2.0).min(avail_w.max(36.0));
    let (rect, resp) = ui.allocate_exact_size(vec2(pill_w, h), Sense::click());
    let fg = if active || resp.hovered() {
        ACCENT_WHITE
    } else {
        TEXT_SECONDARY
    };
    let p = ui.painter();
    if active {
        paint_liquid_glass_pill(p, rect, true);
    } else if resp.hovered() {
        paint_liquid_glass_pill(p, rect, false);
    }
    p.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        display,
        font,
        fg,
    );
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    if truncated { resp.on_hover_text(label) } else { resp }
}

/// Borderless close button: transparent by default, crisp red fill only on hover.
pub fn close_button(ui: &mut Ui, size: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    let (fill, fg) = if resp.hovered() {
        (ACCENT_RED, ACCENT_WHITE)
    } else {
        (Color32::TRANSPARENT, TEXT_SECONDARY)
    };
    let p = ui.painter();
    if fill != Color32::TRANSPARENT {
        p.rect_filled(rect, Rounding::same(6.0), fill);
    }
    let c = rect.center();
    let d = size * 0.21;
    let st = Stroke::new(1.6_f32, fg);
    p.line_segment([pos2(c.x - d, c.y - d), pos2(c.x + d, c.y + d)], st);
    p.line_segment([pos2(c.x + d, c.y - d), pos2(c.x - d, c.y + d)], st);
    resp
}

/// Beats custom rounded titlebar window control kind (Minimize / Maximize-Restore).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum WindowCtrlKind {
    Minimize,
    Maximize,
}

/// Custom Beats rounded 28x28 window control button (matching Beats's signature borderless
/// rounded aesthetic while supporting external Win32 `HTMAXBUTTON` hover/press state for the
/// native Windows 11 Snap Layouts flyout and twin-square Restore Down glyph).
pub fn window_ctrl_button(
    ui: &mut Ui,
    kind: WindowCtrlKind,
    is_maximized: bool,
    external_hover: bool,
    external_pressed: bool,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
    let pressed = external_pressed || resp.is_pointer_button_down_on();
    let hovered = external_hover || resp.hovered();
    let (fill, fg) = if pressed {
        (SURFACE_ACTIVE, ACCENT_WHITE)
    } else if hovered {
        (SURFACE_HOVER, ACCENT_WHITE)
    } else {
        (Color32::TRANSPARENT, TEXT_SECONDARY)
    };
    let p = ui.painter();
    if fill != Color32::TRANSPARENT {
        p.rect_filled(rect, Rounding::same(6.0), fill);
    }
    let c = rect.center();
    let st = Stroke::new(1.5_f32, fg);
    match kind {
        WindowCtrlKind::Minimize => {
            p.line_segment([pos2(c.x - 5.0, c.y + 0.5), pos2(c.x + 5.0, c.y + 0.5)], st);
        }
        WindowCtrlKind::Maximize => {
            if is_maximized {
                // Crisp overlapping twin-square Restore Down glyph in Beats stroke weight
                let front = Rect::from_min_max(pos2(c.x - 5.0, c.y - 2.5), pos2(c.x + 2.5, c.y + 5.0));
                p.rect_stroke(front, Rounding::same(1.5), st);
                p.line_segment([pos2(c.x - 2.5, c.y - 2.5), pos2(c.x - 2.5, c.y - 5.0)], st);
                p.line_segment([pos2(c.x - 2.5, c.y - 5.0), pos2(c.x + 5.0, c.y - 5.0)], st);
                p.line_segment([pos2(c.x + 5.0, c.y - 5.0), pos2(c.x + 5.0, c.y + 2.5)], st);
                p.line_segment([pos2(c.x + 5.0, c.y + 2.5), pos2(c.x + 2.5, c.y + 2.5)], st);
            } else {
                let r = Rect::from_min_max(pos2(c.x - 4.8, c.y - 4.8), pos2(c.x + 4.8, c.y + 4.8));
                p.rect_stroke(r, Rounding::same(1.5), st);
            }
        }
    }
    resp
}

/// Solid white circular Play / Pause button (black triangle or twin pause bars)
/// with an animated green buffer ring while streaming audio is loading.
pub fn play_pause_icon_button(ui: &mut Ui, playing: bool, buffering: bool, size: f32) -> Response {
    // Allocate size + 8.0 so the outer green buffer ring stays strictly inside the widget rect
    let (rect, resp) = ui.allocate_exact_size(vec2(size + 8.0_f32, size + 8.0_f32), Sense::click());
    let fill = if resp.hovered() {
        Color32::from_gray(236)
    } else {
        ACCENT_WHITE
    };
    let p = ui.painter();
    let center = rect.center();
    if buffering {
        let ring_r = size * 0.5 + 2.6_f32;
        let track_col = Color32::from_rgba_unmultiplied(30, 215, 96, 52);
        p.circle_stroke(center, ring_r, Stroke::new(2.2_f32, track_col));
        let t = ui.input(|i| i.time) as f32;
        let start_ang = t * 4.6_f32;
        let sweep = std::f32::consts::TAU * 0.34_f32;
        const STEPS: usize = 28;
        let mut pts = Vec::with_capacity(STEPS + 1);
        for idx in 0..=STEPS {
            let a = start_ang + sweep * (idx as f32 / STEPS as f32);
            pts.push(pos2(center.x + ring_r * a.cos(), center.y + ring_r * a.sin()));
        }
        p.add(egui::Shape::line(pts, Stroke::new(2.4_f32, ACCENT_GREEN)));
    }
    p.circle_filled(center, size * 0.5, fill);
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
        let ox = size * 0.03;
        let tri = vec![
            pos2(c.x - r * 0.72 + ox, c.y - r),
            pos2(c.x + r * 1.05 + ox, c.y),
            pos2(c.x - r * 0.72 + ox, c.y + r),
        ];
        p.add(egui::Shape::convex_polygon(tri, BG_BLACK, Stroke::NONE));
    }
    resp
}

/// Borderless vector Shuffle icon button (exact shuffle.svg 24x24 geometry) — turns green when active.
pub fn shuffle_icon_button(ui: &mut Ui, active: bool, size: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    let fg = if active {
        ACCENT_GREEN
    } else if resp.hovered() {
        ACCENT_WHITE
    } else {
        TEXT_SECONDARY
    };
    let p = ui.painter();
    let c = rect.center();
    let icon_sz = size * 0.60;
    let sc = icon_sz / 24.0;
    let ox = c.x - icon_sz * 0.5;
    let oy = c.y - icon_sz * 0.5;
    let pt = |x: f32, y: f32| pos2(ox + x * sc, oy + y * sc);
    let st = Stroke::new((2.0 * sc).max(1.5), fg);

    // Continuous bottom-left to top-right crossing path
    p.add(egui::Shape::line(
        vec![
            pt(2.0, 18.0),
            pt(4.0, 18.0),
            pt(5.8, 17.5),
            pt(7.27, 16.3),
            pt(12.73, 7.7),
            pt(14.2, 6.5),
            pt(16.0, 6.0),
            pt(22.0, 6.0),
        ],
        st,
    ));
    // Broken top-left to bottom-right path (clean gap at crossing)
    p.add(egui::Shape::line(
        vec![pt(2.0, 6.0), pt(4.0, 6.0), pt(5.9, 6.6), pt(7.57, 8.2)],
        st,
    ));
    p.add(egui::Shape::line(
        vec![
            pt(12.3, 15.75),
            pt(12.66, 16.2),
            pt(14.3, 17.5),
            pt(16.0, 18.0),
            pt(22.0, 18.0),
        ],
        st,
    ));
    // Top-right & bottom-right arrowheads
    p.add(egui::Shape::line(vec![pt(18.0, 2.0), pt(22.0, 6.0), pt(18.0, 10.0)], st));
    p.add(egui::Shape::line(vec![pt(18.0, 14.0), pt(22.0, 18.0), pt(18.0, 22.0)], st));

    if active {
        p.circle_filled(pos2(c.x, rect.bottom() - 2.2), 1.8, ACCENT_GREEN);
    }
    resp
}

/// Borderless vector Repeat / Repeat-1 icon button — turns vibrant Spotify Green (#1ED760) when active.
pub fn repeat_icon_button(ui: &mut Ui, mode: &str, size: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    let active = mode != "off";
    let fg = if active {
        ACCENT_GREEN
    } else if resp.hovered() {
        ACCENT_WHITE
    } else {
        TEXT_SECONDARY
    };
    let p = ui.painter();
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
    if active {
        p.circle_filled(pos2(c.x, rect.bottom() - 2.2), 1.8, ACCENT_GREEN);
    }
    resp
}

/// Borderless vector Prev / Next transport icon buttons.
pub fn transport_icon_button(ui: &mut Ui, is_next: bool, size: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    let fg = if resp.hovered() {
        ACCENT_WHITE
    } else {
        TEXT_SECONDARY
    };
    let p = ui.painter();
    let c = rect.center();
    let s = size * 0.19;
    if is_next {
        let tri = vec![
            pos2(c.x - s, c.y - s),
            pos2(c.x + s * 0.6, c.y),
            pos2(c.x - s, c.y + s),
        ];
        p.add(egui::Shape::convex_polygon(tri, fg, Stroke::NONE));
        p.rect_filled(
            Rect::from_min_max(pos2(c.x + s * 0.7, c.y - s), pos2(c.x + s * 1.15, c.y + s)),
            Rounding::same(1.0),
            fg,
        );
    } else {
        let tri = vec![
            pos2(c.x + s, c.y - s),
            pos2(c.x - s * 0.6, c.y),
            pos2(c.x + s, c.y + s),
        ];
        p.add(egui::Shape::convex_polygon(tri, fg, Stroke::NONE));
        p.rect_filled(
            Rect::from_min_max(pos2(c.x - s * 1.15, c.y - s), pos2(c.x - s * 0.7, c.y + s)),
            Rounding::same(1.0),
            fg,
        );
    }
    resp
}

/// Clean borderless Spotify-style horizontal slider: #4D4D4D rail + white bar turning #1ED760 green on hover/drag.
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
    let enabled = ui.is_enabled();
    let sense = if enabled { Sense::click_and_drag() } else { Sense::hover() };
    let (rect, mut resp) = ui.allocate_exact_size(vec2(width.max(40.0), height), sense);

    let pad = 4.0_f32;
    let rail_left = rect.left() + pad;
    let rail_right = rect.right() - pad;
    let rail_w = (rail_right - rail_left).max(1.0);

    if enabled && (resp.dragged() || resp.clicked()) {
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
    let active = enabled && (resp.hovered() || resp.dragged());
    let half_h = if active { 2.6 } else { 2.0 };
    let fill_col = if !enabled {
        Color32::from_rgb(96, 96, 96)
    } else if active {
        ACCENT_GREEN
    } else {
        ACCENT_WHITE
    };
    let p = ui.painter();

    let rail_rect = Rect::from_min_max(pos2(rail_left, cy - half_h), pos2(rail_right, cy + half_h));
    p.rect_filled(rail_rect, Rounding::same(half_h), TRACK_RAIL);

    if fill_x > rail_left + 0.5 {
        let fill_rect = Rect::from_min_max(pos2(rail_left, cy - half_h), pos2(fill_x, cy + half_h));
        p.rect_filled(fill_rect, Rounding::same(half_h), fill_col);
    }

    resp
}

/// Clean borderless vertical slider for the 10-band Equalizer: #4D4D4D rail + white/green center-anchored bar.
pub fn beats_vslider(ui: &mut Ui, value: &mut f32, range: std::ops::RangeInclusive<f32>, height: f32) -> Response {
    let min = *range.start();
    let max = *range.end();
    let span = (max - min).max(1e-6);
    let width = 24.0_f32;
    let enabled = ui.is_enabled();
    let sense = if enabled { Sense::click_and_drag() } else { Sense::hover() };
    let (rect, mut resp) = ui.allocate_exact_size(vec2(width, height.max(60.0)), sense);

    let pad = 6.0_f32;
    let top = rect.top() + pad;
    let bottom = rect.bottom() - pad;
    let rail_h = (bottom - top).max(1.0);

    if enabled && (resp.dragged() || resp.clicked()) {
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
    let active = enabled && (resp.hovered() || resp.dragged());
    let half_w = if active { 3.0 } else { 2.3 };
    let fill_col = if !enabled {
        Color32::from_rgb(96, 96, 96)
    } else if active {
        ACCENT_GREEN
    } else {
        ACCENT_WHITE
    };
    let p = ui.painter();

    let rail_rect = Rect::from_min_max(pos2(cx - half_w, top), pos2(cx + half_w, bottom));
    p.rect_filled(rail_rect, Rounding::same(half_w), TRACK_RAIL);

    let f_top = val_y.min(zero_y);
    let f_bot = val_y.max(zero_y);
    if (f_bot - f_top) > 0.5 {
        p.rect_filled(
            Rect::from_min_max(pos2(cx - half_w, f_top), pos2(cx + half_w, f_bot)),
            Rounding::same(half_w),
            fill_col,
        );
    } else {
        p.rect_filled(
            Rect::from_min_max(pos2(cx - half_w - 1.0, zero_y - 1.0), pos2(cx + half_w + 1.0, zero_y + 1.0)),
            Rounding::same(1.0),
            fill_col,
        );
    }

    resp
}

/// Borderless vector Fullscreen expand / exit icon button.
pub fn fullscreen_icon_button(ui: &mut Ui, is_fullscreen: bool, size: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    let fg = if is_fullscreen {
        ACCENT_GREEN
    } else if resp.hovered() {
        ACCENT_WHITE
    } else {
        TEXT_SECONDARY
    };
    let p = ui.painter();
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

/// Paint a crisp vector download icon: 270° circular arc with two dots in the
/// upper-right quadrant and a centered downward arrow (zero font-glyph dependency).
pub fn paint_download_icon(p: &egui::Painter, center: Pos2, radius: f32, color: Color32) {
    let sw = (radius * 0.22).clamp(1.25, 2.2);
    let st = Stroke::new(sw, color);

    // 270° arc from 3 o'clock (0 rad) clockwise around bottom & left to 12 o'clock (3π/2)
    const STEPS: usize = 28;
    let end_ang = std::f32::consts::FRAC_PI_2 * 3.0;
    let mut pts = Vec::with_capacity(STEPS + 1);
    for i in 0..=STEPS {
        let a = end_ang * (i as f32 / STEPS as f32);
        pts.push(pos2(center.x + radius * a.cos(), center.y + radius * a.sin()));
    }
    p.add(egui::Shape::line(pts, st));

    // Two dots along the open upper-right quadrant (-60° and -30°)
    let dot_r = (sw * 0.62).max(1.0);
    for ang in [-std::f32::consts::FRAC_PI_3, -std::f32::consts::FRAC_PI_6] {
        p.circle_filled(
            pos2(center.x + radius * ang.cos(), center.y + radius * ang.sin()),
            dot_r,
            color,
        );
    }

    // Centered downward arrow (shaft + 45° chevron)
    let tip_y = center.y + radius * 0.40;
    p.line_segment(
        [pos2(center.x, center.y - radius * 0.44), pos2(center.x, tip_y - sw * 0.25)],
        st,
    );
    p.add(egui::Shape::line(
        vec![
            pos2(center.x - radius * 0.34, center.y + radius * 0.06),
            pos2(center.x, tip_y),
            pos2(center.x + radius * 0.34, center.y + radius * 0.06),
        ],
        st,
    ));
}

/// Borderless circular vector download button matching the Beats pill aesthetic.
pub fn download_icon_button(ui: &mut Ui, size: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    let (fill, fg) = if resp.hovered() {
        (Color32::from_rgba_unmultiplied(255, 255, 255, 32), ACCENT_WHITE)
    } else {
        (SURFACE_PILL, TEXT_SECONDARY)
    };
    let p = ui.painter();
    p.circle_filled(rect.center(), size * 0.5, fill);
    paint_download_icon(p, rect.center(), size * 0.31, fg);
    resp
}

/// Compact vector download icon for the top-bar active downloads indicator.
pub fn paint_download_indicator(ui: &mut Ui, size: f32, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    paint_download_icon(ui.painter(), rect.center(), size * 0.40, color);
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

/// User-facing offline toast/status message.
pub const OFFLINE_MSG: &str = "Uh oh, you are offline";

/// Detect network/DNS/connection errors so raw backend URLs and tracebacks are never shown when offline.
pub fn is_offline_error(msg: &str) -> bool {
    let lower = msg.to_ascii_lowercase();
    [
        "uh oh, you are offline",
        "getaddrinfo failed",
        "failed to resolve",
        "error sending request",
        "transporterror",
        "name or service not known",
        "no such host",
        "temporary failure in name resolution",
        "network is unreachable",
        "errno 11001",
        "dns error",
        "unable to download webpage",
        "connection refused",
        "connection reset",
        "nodename nor servname",
        "failed to lookup address",
        "no internet",
        "stream connection lost",
        "i/o error",
        "input/output error",
        "error number -10054",
        "error number -10060",
        "error number -10051",
        "error number -10065",
        "error number -138",
        "error number -5",
        "timed out",
        "host is unreachable",
        "network is down",
        "tls fatal alert",
        "could not resolve",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

/// Crisp procedural vector broken-internet (offline Wi-Fi + slash) icon.
pub fn paint_offline_icon(ui: &mut Ui, size: f32, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    let p = ui.painter();
    let c = pos2(rect.center().x, rect.bottom() - size * 0.22);
    let sw = (size * 0.105).max(1.4);
    let stroke = Stroke::new(sw, color);

    // Three concentric Wi-Fi arcs (-135 deg .. -45 deg)
    for frac in [0.68_f32, 0.45_f32, 0.24_f32] {
        let r = size * frac;
        let segs = 12usize;
        let a0 = -std::f32::consts::FRAC_PI_4 * 3.0;
        let a1 = -std::f32::consts::FRAC_PI_4;
        let pts: Vec<Pos2> = (0..=segs)
            .map(|k| {
                let a = a0 + (a1 - a0) * (k as f32 / segs as f32);
                pos2(c.x + r * a.cos(), c.y + r * a.sin())
            })
            .collect();
        p.add(egui::Shape::line(pts, stroke));
    }
    // Bottom dot
    p.circle_filled(c, (size * 0.08).max(1.3), color);
    // Diagonal slash across the icon
    let pad = size * 0.14;
    p.line_segment(
        [
            pos2(rect.left() + pad, rect.top() + pad),
            pos2(rect.right() - pad, rect.bottom() - pad),
        ],
        Stroke::new((sw * 1.15).max(1.6), color),
    );
}
