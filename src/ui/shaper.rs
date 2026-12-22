//! Native Windows OpenType complex-script text shaper for regional lyrics
//! (Hindi/Devanagari, Bengali, Punjabi/Gurmukhi, Tamil, Telugu, Kannada, Malayalam,
//! Gujarati, Odia, Urdu/Arabic, Thai, etc.).
//!
//! `egui 0.29` renders text through `ab_glyph` without OpenType GSUB/GPOS shaping,
//! which causes Indic pre-base matras, conjuncts/ligatures, and mark positioning to
//! appear misordered. This module uses Windows' built-in Uniscribe/GDI `DrawTextW`
//! shaper with automatic system font linking (`Nirmala UI` + fallbacks) to rasterize
//! complex-script lines into white+alpha GPU textures that `egui` tints cleanly.
use egui::{Color32, Response, RichText, Sense, TextureHandle, TextureOptions, Ui, Vec2};
use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};

const MAX_CACHE_ENTRIES: usize = 64;

/// Returns true if `text` contains any Unicode character from a complex-shaping script
/// (Indic, Arabic/Hebrew/Urdu, Southeast Asian, or ZWJ/ZWNJ joiners).
pub fn needs_complex_shaping(text: &str) -> bool {
    text.chars().any(|c| {
        let cp = c as u32;
        matches!(
            cp,
            0x0590..=0x109F   // Hebrew, Arabic, Syriac, Thaana, Devanagari, Bengali, Gurmukhi, Gujarati, Oriya, Tamil, Telugu, Kannada, Malayalam, Sinhala, Thai, Lao, Tibetan, Myanmar
            | 0x1780..=0x17FF // Khmer
            | 0x1900..=0x197F // Limbu, Tai Le
            | 0x1B00..=0x1B7F // Balinese
            | 0x200C..=0x200D // ZWNJ / ZWJ
            | 0xA800..=0xABFF // Syloti Nagri, Devanagari Extended, Saurashtra, Meetei Mayek, etc.
            | 0xFB50..=0xFDFF // Arabic Presentation Forms-A
            | 0xFE70..=0xFEFF // Arabic Presentation Forms-B
        )
    })
}

#[cfg(windows)]
struct ShapedEntry {
    tex: TextureHandle,
    size_pts: Vec2,
    last_used: u64,
}

#[derive(Default)]
pub struct ShapedTextCache {
    #[cfg(windows)]
    entries: HashMap<u64, ShapedEntry>,
    #[cfg(windows)]
    tick: u64,
}

impl ShapedTextCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        #[cfg(windows)]
        {
            self.entries.clear();
        }
    }

    /// Render a lyric line with full native complex-script shaping when needed,
    /// falling back to standard `egui::Label` for pure Latin/ASCII lines or non-Windows.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_line(
        &mut self,
        ui: &mut Ui,
        text: &str,
        font_size: f32,
        bold: bool,
        color: Color32,
        align_center: bool,
        clickable: bool,
    ) -> Response {
        #[cfg(windows)]
        {
            if needs_complex_shaping(text) {
                let avail_w = ui.available_width().max(64.0);
                let width_bucket = ((avail_w as u32) / 4).max(16) * 4;
                let ppp = ui.ctx().pixels_per_point().clamp(1.0, 4.0);
                let font_px = (font_size * ppp).round().clamp(10.0, 160.0) as i32;
                let max_w_px = ((width_bucket as f32) * ppp).round().clamp(64.0, 4096.0) as i32;

                let mut h = DefaultHasher::new();
                text.hash(&mut h);
                max_w_px.hash(&mut h);
                font_px.hash(&mut h);
                bold.hash(&mut h);
                align_center.hash(&mut h);
                let key = h.finish();

                self.tick = self.tick.wrapping_add(1);
                let now_tick = self.tick;

                if !self.entries.contains_key(&key) {
                    if let Some((img, w_px, h_px)) =
                        win_shaper::rasterize_shaped_line(text, max_w_px, font_px, bold, align_center)
                    {
                        if self.entries.len() >= MAX_CACHE_ENTRIES {
                            if let Some(oldest_k) = self
                                .entries
                                .iter()
                                .min_by_key(|(_, v)| v.last_used)
                                .map(|(&k, _)| k)
                            {
                                self.entries.remove(&oldest_k);
                            }
                        }
                        let tex = ui.ctx().load_texture(
                            format!("shaped_lyr_{key:016x}"),
                            img,
                            TextureOptions::LINEAR,
                        );
                        let size_pts = egui::vec2(w_px as f32 / ppp, h_px as f32 / ppp);
                        self.entries.insert(
                            key,
                            ShapedEntry {
                                tex,
                                size_pts,
                                last_used: now_tick,
                            },
                        );
                    }
                }

                if let Some(entry) = self.entries.get_mut(&key) {
                    entry.last_used = now_tick;
                    let sense = if clickable { Sense::click() } else { Sense::hover() };
                    let img_widget = egui::Image::new(&entry.tex)
                        .fit_to_exact_size(entry.size_pts)
                        .tint(color)
                        .sense(sense);
                    return if align_center {
                        ui.with_layout(egui::Layout::top_down(egui::Align::Center), |ui| {
                            ui.add(img_widget)
                        })
                        .inner
                    } else {
                        ui.add(img_widget)
                    };
                }
            }
        }

        // Standard egui text path (Latin/ASCII or fallback)
        let mut rt = RichText::new(text).size(font_size).color(color);
        if bold {
            rt = rt.strong();
        }
        let lbl = if clickable {
            egui::Label::new(rt).sense(Sense::click()).wrap()
        } else {
            egui::Label::new(rt).wrap()
        };
        if align_center {
            ui.with_layout(egui::Layout::top_down(egui::Align::Center), |ui| ui.add(lbl))
                .inner
        } else {
            ui.add(lbl)
        }
    }
}

#[cfg(windows)]
mod win_shaper {
    use egui::ColorImage;
    use std::ffi::c_void;
    use std::mem::size_of;
    use std::ptr;

    #[repr(C)]
    struct WinRect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    #[repr(C)]
    struct BitmapInfoHeader {
        bi_size: u32,
        bi_width: i32,
        bi_height: i32,
        bi_planes: u16,
        bi_bit_count: u16,
        bi_compression: u32,
        bi_size_image: u32,
        bi_x_pels_per_meter: i32,
        bi_y_pels_per_meter: i32,
        bi_clr_used: u32,
        bi_clr_important: u32,
    }

    #[repr(C)]
    struct RgbQuad {
        b: u8,
        g: u8,
        r: u8,
        reserved: u8,
    }

    #[repr(C)]
    struct BitmapInfo {
        bmi_header: BitmapInfoHeader,
        bmi_colors: [RgbQuad; 1],
    }

    #[link(name = "gdi32")]
    extern "system" {
        fn CreateCompatibleDC(hdc: *mut c_void) -> *mut c_void;
        fn DeleteDC(hdc: *mut c_void) -> i32;
        fn CreateDIBSection(
            hdc: *mut c_void,
            pbmi: *const BitmapInfo,
            usage: u32,
            ppv_bits: *mut *mut c_void,
            hsection: *mut c_void,
            offset: u32,
        ) -> *mut c_void;
        fn SelectObject(hdc: *mut c_void, h: *mut c_void) -> *mut c_void;
        fn DeleteObject(ho: *mut c_void) -> i32;
        fn CreateFontW(
            c_height: i32,
            c_width: i32,
            c_escapement: i32,
            c_orientation: i32,
            c_weight: i32,
            b_italic: u32,
            b_underline: u32,
            b_strike_out: u32,
            i_char_set: u32,
            i_out_precision: u32,
            i_clip_precision: u32,
            i_quality: u32,
            i_pitch_and_family: u32,
            psz_face_name: *const u16,
        ) -> *mut c_void;
        fn SetBkMode(hdc: *mut c_void, mode: i32) -> i32;
        fn SetTextColor(hdc: *mut c_void, color: u32) -> u32;
    }

    #[link(name = "user32")]
    extern "system" {
        fn DrawTextW(
            hdc: *mut c_void,
            lpch_text: *const u16,
            cch_text: i32,
            lprc: *mut WinRect,
            format: u32,
        ) -> i32;
    }

    const DIB_RGB_COLORS: u32 = 0;
    const DEFAULT_CHARSET: u32 = 1;
    const OUT_TT_PRECIS: u32 = 4;
    const CLIP_DEFAULT_PRECIS: u32 = 0;
    const ANTIALIASED_QUALITY: u32 = 4;
    const DEFAULT_PITCH: u32 = 0;
    const TRANSPARENT: i32 = 1;
    const DT_LEFT: u32 = 0x0000;
    const DT_CENTER: u32 = 0x0001;
    const DT_WORDBREAK: u32 = 0x0010;
    const DT_CALCRECT: u32 = 0x0400;
    const DT_NOPREFIX: u32 = 0x0800;

    pub fn rasterize_shaped_line(
        text: &str,
        max_w_px: i32,
        font_px: i32,
        bold: bool,
        align_center: bool,
    ) -> Option<(ColorImage, u32, u32)> {
        if text.is_empty() || max_w_px <= 0 || font_px <= 0 {
            return None;
        }
        let utf16: Vec<u16> = text.encode_utf16().collect();
        if utf16.is_empty() {
            return None;
        }
        let face_utf16: Vec<u16> = "Nirmala UI\0".encode_utf16().collect();

        unsafe {
            let hdc = CreateCompatibleDC(ptr::null_mut());
            if hdc.is_null() {
                return None;
            }

            let weight = if bold { 700 } else { 400 };
            let hfont = CreateFontW(
                -font_px,
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_TT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                ANTIALIASED_QUALITY,
                DEFAULT_PITCH,
                face_utf16.as_ptr(),
            );
            if hfont.is_null() {
                DeleteDC(hdc);
                return None;
            }
            let old_font = SelectObject(hdc, hfont);

            let align_flag = if align_center { DT_CENTER } else { DT_LEFT };
            let flags_base = DT_WORDBREAK | DT_NOPREFIX | align_flag;

            let mut calc_rc = WinRect {
                left: 0,
                top: 0,
                right: max_w_px,
                bottom: 0,
            };
            DrawTextW(
                hdc,
                utf16.as_ptr(),
                utf16.len() as i32,
                &mut calc_rc,
                flags_base | DT_CALCRECT,
            );

            let pad_x = 4_i32;
            let pad_y = (font_px / 6).clamp(3, 12);
            let dib_w = if align_center {
                max_w_px.clamp(1, 4096)
            } else {
                (calc_rc.right + pad_x * 2).clamp(1, max_w_px.min(4096))
            };
            let dib_h = (calc_rc.bottom + pad_y * 2).clamp(1, 2048);

            let bmi = BitmapInfo {
                bmi_header: BitmapInfoHeader {
                    bi_size: size_of::<BitmapInfoHeader>() as u32,
                    bi_width: dib_w,
                    bi_height: -dib_h, // Top-down DIB
                    bi_planes: 1,
                    bi_bit_count: 32,
                    bi_compression: 0,
                    bi_size_image: 0,
                    bi_x_pels_per_meter: 0,
                    bi_y_pels_per_meter: 0,
                    bi_clr_used: 0,
                    bi_clr_important: 0,
                },
                bmi_colors: [RgbQuad {
                    b: 0,
                    g: 0,
                    r: 0,
                    reserved: 0,
                }],
            };

            let mut bits: *mut c_void = ptr::null_mut();
            let hbmp = CreateDIBSection(
                hdc,
                &bmi,
                DIB_RGB_COLORS,
                &mut bits,
                ptr::null_mut(),
                0,
            );
            if hbmp.is_null() || bits.is_null() {
                if !hbmp.is_null() {
                    DeleteObject(hbmp);
                }
                SelectObject(hdc, old_font);
                DeleteObject(hfont);
                DeleteDC(hdc);
                return None;
            }

            let byte_len = (dib_w as usize) * (dib_h as usize) * 4;
            ptr::write_bytes(bits as *mut u8, 0, byte_len);

            let old_bmp = SelectObject(hdc, hbmp);
            SetBkMode(hdc, TRANSPARENT);
            SetTextColor(hdc, 0x00FF_FFFF);

            let mut draw_rc = WinRect {
                left: if align_center { 0 } else { pad_x },
                top: pad_y,
                right: if align_center { dib_w } else { (dib_w - pad_x).max(1) },
                bottom: dib_h,
            };
            DrawTextW(
                hdc,
                utf16.as_ptr(),
                utf16.len() as i32,
                &mut draw_rc,
                flags_base,
            );

            let src = std::slice::from_raw_parts(bits as *const u8, byte_len);
            let mut rgba = vec![255u8; byte_len];
            for (dst_px, src_px) in rgba.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
                let alpha = src_px[0].max(src_px[1]).max(src_px[2]);
                dst_px[3] = alpha;
            }

            SelectObject(hdc, old_bmp);
            DeleteObject(hbmp);
            SelectObject(hdc, old_font);
            DeleteObject(hfont);
            DeleteDC(hdc);

            Some((
                ColorImage::from_rgba_unmultiplied([dib_w as usize, dib_h as usize], &rgba),
                dib_w as u32,
                dib_h as u32,
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_regional_indic_and_arabic_scripts() {
        assert!(needs_complex_shaping("बरसो रे मेघा मेघा")); // Hindi (Devanagari)
        assert!(needs_complex_shaping("আমার সোনার বাংলা")); // Bengali
        assert!(needs_complex_shaping("ਸਤਿ ਸ੍ਰੀ ਅਕਾਲ")); // Punjabi (Gurmukhi)
        assert!(needs_complex_shaping("தமிழ் பாடல்")); // Tamil
        assert!(needs_complex_shaping("తెలుగు పాట")); // Telugu
        assert!(needs_complex_shaping("ಕನ್ನಡ ಹಾಡು")); // Kannada
        assert!(needs_complex_shaping("മലയാളം ഗാനം")); // Malayalam
        assert!(needs_complex_shaping("ગુજરાતી ગીત")); // Gujarati
        assert!(needs_complex_shaping("اردو شاعری")); // Urdu (Arabic)
        assert!(!needs_complex_shaping("Bohemian Rhapsody - Queen (1975)"));
        assert!(!needs_complex_shaping("· · ·"));
    }
}
