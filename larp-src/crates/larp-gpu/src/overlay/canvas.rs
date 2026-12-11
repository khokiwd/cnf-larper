//! What the F1 menu ([`super::f1`]) is drawn with: a canvas of Windows' own
//! text drawing (GDI, anti-aliased: Bahnschrift, Tahoma where it is
//! missing), the colours of its theme and the measures it is scaled by.
//! Ported from Darner's darner-gpu/src/host/font.rs (its canvas, faces and
//! theme; the swap-chain packing is CNF's own, [`super::encode`]).

use std::ffi::c_void;
use std::sync::OnceLock;

use super::Picture;

/// A colour (sRGB, 0 to 255 each).
pub type Rgb = (u8, u8, u8);

/// The menu's face (Windows' own; GDI falls back to another where it is missing).
const UI: &str = "Bahnschrift";
const CJK: &str = "Microsoft YaHei UI";
/// The performance panel's face.
const MONO: &str = "Consolas";
/// The heavy display face of the box's edges (its title, page names and
/// build), built into the program ([`EDGE_FONT`]).
const EDGE: &str = "Pricedown Black";
/// Pricedown Black (an OpenType font of 64 KB), loaded for this process only;
/// empty where the build had no `assets/PricedownBl.otf`.
static EDGE_FONT: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/edge_font.otf"));

/// The colours of the menu.
pub mod theme {
    use super::Rgb;
    /// The box's background, its border, and the line between its parts.
    pub const BG: Rgb = (6, 6, 7);
    pub const BORDER: Rgb = (255, 255, 255);
    pub const DIVIDER: Rgb = (74, 74, 78);
    /// The bar behind the row picked.
    pub const ROW_HI: Rgb = (56, 56, 60);
    /// The two accents: the bar on top runs from one to the other.
    pub const PINK: Rgb = (238, 238, 242);
    pub const CYAN: Rgb = (190, 190, 196);
    /// On and live; changed and notes; warnings.
    pub const MINT: Rgb = (150, 255, 212);
    pub const AMBER: Rgb = (255, 214, 150);
    pub const CORAL: Rgb = (255, 156, 176);
    /// Warning red (the Crysis preset).
    pub const RED: Rgb = (255, 128, 128);
    /// A description's sentence about another mod it conflicts with.
    pub const ORANGE: Rgb = (255, 152, 48);
    /// Text, a label beside a value, and what matters less (hints, off, the link).
    pub const TEXT: Rgb = (244, 240, 252);
    pub const LABEL: Rgb = (214, 208, 230);
    pub const MUTED: Rgb = (168, 160, 192);
    /// The shadow under the performance panel's text, and a graph's ground.
    pub const SHADOW: Rgb = (0, 0, 0);
    pub const GRAPH_BG: Rgb = (22, 22, 24);
}

/// `base` pixels at 100% at `pct` percent.
pub(super) const fn s(base: u32, pct: u32) -> u32 {
    (base * pct + 50) / 100
}

/// The height of a text of `base` pixels (at 100%) at `pct` percent: never
/// under the smallest that still reads.
pub(super) const fn text_px(base: u32, pct: u32) -> u32 {
    let px = s(base, pct);
    if px < SMALLEST { SMALLEST } else { px }
}

/// How far the shadow under a text lies at `pct` percent.
pub(super) const fn shadow(pct: u32) -> i32 {
    if pct < 220 { 1 } else { (pct / 110) as i32 }
}

/// The scale of the menu in percent for a picture `height` lines high: 100 at
/// about 920 lines, never under 95 nor over 275. `LARP_UI_PCT` (50 or more)
/// replaces it.
pub(super) fn ui_scale(height: u32) -> u32 {
    static OVER: OnceLock<Option<u32>> = OnceLock::new();
    let over = *OVER.get_or_init(|| std::env::var("LARP_UI_PCT").ok().and_then(|v| v.trim().parse().ok()));
    over.filter(|&pct| pct >= 50).map_or_else(|| (height * 117 / 1080).clamp(95, 275), |pct| pct.min(400))
}

/// The scale the box's measures are taken at for `pct` percent: under 73 the
/// text would not read, so its room is not made smaller either.
pub(super) const fn layout_scale(pct: u32) -> u32 {
    if pct < 73 { 73 } else { pct }
}

/// How thick a border is at `pct` percent.
pub(super) const fn border(pct: u32) -> u32 {
    if pct < 200 { 1 } else { pct / 100 }
}

#[repr(C)]
struct BitmapInfoHeader {
    size: u32,
    width: i32,
    height: i32,
    planes: u16,
    bit_count: u16,
    compression: u32,
    size_image: u32,
    x_pels_per_meter: i32,
    y_pels_per_meter: i32,
    clr_used: u32,
    clr_important: u32,
}

#[repr(C)]
struct BitmapInfo {
    header: BitmapInfoHeader,
    colors: [u32; 1],
}

#[repr(C)]
struct GdiSize {
    cx: i32,
    cy: i32,
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn CreateCompatibleDC(hdc: *mut c_void) -> *mut c_void;
    fn DeleteDC(hdc: *mut c_void) -> i32;
    fn CreateDIBSection(
        hdc: *mut c_void,
        info: *const BitmapInfo,
        usage: u32,
        bits: *mut *mut c_void,
        section: *mut c_void,
        offset: u32,
    ) -> *mut c_void;
    fn SelectObject(hdc: *mut c_void, object: *mut c_void) -> *mut c_void;
    fn DeleteObject(object: *mut c_void) -> i32;
    fn CreateFontW(
        height: i32,
        width: i32,
        escapement: i32,
        orientation: i32,
        weight: i32,
        italic: u32,
        underline: u32,
        strikeout: u32,
        charset: u32,
        out_precision: u32,
        clip_precision: u32,
        quality: u32,
        pitch_and_family: u32,
        face: *const u16,
    ) -> *mut c_void;
    fn AddFontMemResourceEx(data: *const c_void, size: u32, reserved: *mut c_void, fonts: *mut u32) -> *mut c_void;
    fn IntersectClipRect(hdc: *mut c_void, left: i32, top: i32, right: i32, bottom: i32) -> i32;
    fn SelectClipRgn(hdc: *mut c_void, region: *mut c_void) -> i32;
    fn SetBkMode(hdc: *mut c_void, mode: i32) -> i32;
    fn SetTextColor(hdc: *mut c_void, color: u32) -> u32;
    fn TextOutW(hdc: *mut c_void, x: i32, y: i32, text: *const u16, count: i32) -> i32;
    fn GetTextExtentPoint32W(hdc: *mut c_void, text: *const u16, count: i32, size: *mut GdiSize) -> i32;
    fn GetTextExtentExPointW(
        hdc: *mut c_void,
        text: *const u16,
        count: i32,
        room: i32,
        fit: *mut i32,
        widths: *mut i32,
        size: *mut GdiSize,
    ) -> i32;
    fn GetTextFaceW(hdc: *mut c_void, count: i32, face: *mut u16) -> i32;
    fn GdiFlush() -> i32;
}

const TRANSPARENT: i32 = 1;
const ANTIALIASED_QUALITY: u32 = 4;
const FW_LIGHT: i32 = 300;
const FW_NORMAL: i32 = 400;
const FW_BOLD: i32 = 700;
/// The smallest text drawn, in pixels.
const SMALLEST: u32 = 8;

fn wide(name: &str) -> Vec<u16> {
    name.encode_utf16().chain([0]).collect()
}

/// The host's name for the first of `families` it has (Wine has no
/// Bahnschrift and draws another face in its place).
fn installed(families: &[&str]) -> Vec<u16> {
    // SAFETY: a device context and fonts of our own, each deleted after its
    // test; every name is a terminated string that outlives its call.
    let found = unsafe {
        let dc = CreateCompatibleDC(std::ptr::null_mut());
        if dc.is_null() {
            return wide(families[0]);
        }
        let found = families.iter().copied().find(|family| {
            let asked = wide(family);
            let font = CreateFontW(-16, 0, 0, 0, FW_NORMAL, 0, 0, 0, 1, 0, 0, 0, 0, asked.as_ptr());
            if font.is_null() {
                return false;
            }
            let old = SelectObject(dc, font);
            if old.is_null() {
                DeleteObject(font);
                return false;
            }
            let mut got = [0u16; 64];
            let len = GetTextFaceW(dc, got.len() as i32, got.as_mut_ptr());
            SelectObject(dc, old);
            DeleteObject(font);
            let len = usize::try_from(len).unwrap_or(0).min(got.len());
            let got = String::from_utf16_lossy(&got[..len]);
            got.trim_end_matches('\0').eq_ignore_ascii_case(family)
        });
        DeleteDC(dc);
        found
    };
    wide(found.unwrap_or(families[0]))
}

/// The face drawn for `name` on this host, looked up once.
fn host_face(name: &'static str) -> &'static [u16] {
    static UI_FACE: OnceLock<Vec<u16>> = OnceLock::new();
    static CJK_FACE: OnceLock<Vec<u16>> = OnceLock::new();
    static EDGE_FACE: OnceLock<Vec<u16>> = OnceLock::new();
    static MONO_FACE: OnceLock<Vec<u16>> = OnceLock::new();
    match name {
        MONO => MONO_FACE.get_or_init(|| installed(&[MONO, "Courier New", "Lucida Console"])),
        CJK => CJK_FACE.get_or_init(|| installed(&[CJK, "Microsoft YaHei"])),
        EDGE => EDGE_FACE.get_or_init(|| {
            let mut fonts = 0u32;
            // SAFETY: the font's bytes are static; the resource is private to the process and kept.
            let added = unsafe { AddFontMemResourceEx(EDGE_FONT.as_ptr().cast(), EDGE_FONT.len() as u32, std::ptr::null_mut(), &mut fonts) };
            if added.is_null() || fonts == 0 {
                tracing::warn!("overlay: the built-in font did not load; the interface face is used");
                installed(&[UI, "Tahoma"])
            } else {
                wide(EDGE)
            }
        }),
        _ => UI_FACE.get_or_init(|| installed(&[UI, "Tahoma"])),
    }
}

/// The names of the menu's two faces on this host (terminated UTF-16), the
/// heavy one loaded: for a window of the program's own drawn as the menu is.
pub(super) fn menu_faces() -> (&'static [u16], &'static [u16]) {
    (host_face(UI), host_face(EDGE))
}

fn colorref((r, g, b): Rgb) -> u32 {
    u32::from(r) | (u32::from(g) << 8) | (u32::from(b) << 16)
}

/// A text as it is drawn: its face, its height in pixels, and whether it is bold.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct Face {
    name: &'static str,
    px: u32,
    bold: bool,
}

impl Face {
    pub(super) const fn ui(px: u32, bold: bool) -> Face {
        Face { name: UI, px, bold }
    }

    pub(super) const fn mono(px: u32, bold: bool) -> Face {
        Face { name: MONO, px, bold }
    }

    pub(super) const fn px(self) -> u32 {
        self.px
    }

    /// The heavy face of the box's edges.
    pub(super) const fn edge(px: u32) -> Face {
        Face { name: EDGE, px, bold: false }
    }

    fn for_text(self, text: &str) -> Face {
        if !text.is_ascii() && text.chars().any(|c| ('\u{3400}'..='\u{9fff}').contains(&c)) {
            Face { name: CJK, ..self }
        } else {
            self
        }
    }
}

/// `text` as UTF-16 with a terminating NUL.
fn utf16(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// A picture in memory that GDI draws into: 32 bits a pixel (blue, green,
/// red, unused), the top row first.
pub(super) struct Canvas {
    hdc: *mut c_void,
    bitmap: *mut c_void,
    old_bitmap: *mut c_void,
    bits: *mut u8,
    pub(super) width: u32,
    pub(super) height: u32,
    /// The fonts made so far, kept until the canvas goes: a box measures
    /// and draws a few hundred texts in a handful of faces.
    fonts: Vec<(Face, *mut c_void)>,
    /// The bitmap's font before ours was picked into it.
    old_font: Option<*mut c_void>,
    /// Only the rows `clip.0` to before `clip.1` are drawn on (the list while it scrolls).
    clip: (i32, i32),
}

impl Canvas {
    pub(super) fn new(width: u32, height: u32) -> Option<Canvas> {
        if width == 0 || height == 0 {
            return None;
        }
        // SAFETY: a device context and a bitmap of our own, freed in `drop`;
        // the bitmap's memory is `width * height * 4` bytes for as long as
        // the bitmap lives.
        unsafe {
            let hdc = CreateCompatibleDC(std::ptr::null_mut());
            if hdc.is_null() {
                return None;
            }
            let info = BitmapInfo {
                header: BitmapInfoHeader {
                    size: std::mem::size_of::<BitmapInfoHeader>() as u32,
                    width: width as i32,
                    // Negative: the top row first.
                    height: -(height as i32),
                    planes: 1,
                    bit_count: 32,
                    compression: 0,
                    size_image: 0,
                    x_pels_per_meter: 0,
                    y_pels_per_meter: 0,
                    clr_used: 0,
                    clr_important: 0,
                },
                colors: [0],
            };
            let mut bits: *mut c_void = std::ptr::null_mut();
            let bitmap = CreateDIBSection(hdc, &info, 0, &mut bits, std::ptr::null_mut(), 0);
            if bitmap.is_null() || bits.is_null() {
                DeleteDC(hdc);
                return None;
            }
            let old_bitmap = SelectObject(hdc, bitmap);
            SetBkMode(hdc, TRANSPARENT);
            Some(Canvas { hdc, bitmap, old_bitmap, bits: bits.cast::<u8>(), width, height, fonts: Vec::new(), old_font: None, clip: (0, height as i32) })
        }
    }

    fn pixels(&self) -> &[u8] {
        // SAFETY: the bitmap's memory (`new`); GDI has finished what it was asked to draw.
        unsafe {
            GdiFlush();
            std::slice::from_raw_parts(self.bits, self.width as usize * self.height as usize * 4)
        }
    }

    fn pixels_mut(&mut self) -> &mut [u8] {
        // SAFETY: as `pixels`, and ours alone.
        unsafe {
            GdiFlush();
            std::slice::from_raw_parts_mut(self.bits, self.width as usize * self.height as usize * 4)
        }
    }

    /// Fills the pixels from `(x0, y0)` to before `(x1, y1)`, as far as they lie in the picture.
    pub(super) fn fill_rect(&mut self, x0: u32, y0: u32, x1: u32, y1: u32, (r, g, b): Rgb) {
        let (x0, x1) = (x0.min(self.width), x1.min(self.width));
        let (y0, y1) = (y0.min(self.height), y1.min(self.height));
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let w = self.width as usize;
        let px = [b, g, r, 0xFF];
        let buf = self.pixels_mut();
        for y in y0..y1 {
            let row = y as usize * w * 4;
            for chunk in buf[row + x0 as usize * 4..row + x1 as usize * 4].chunks_exact_mut(4) {
                chunk.copy_from_slice(&px);
            }
        }
    }

    /// A border `thickness` wide round the picture's first `height` rows.
    pub(super) fn stroke_border(&mut self, thickness: u32, height: u32, col: Rgb) {
        let t = thickness.max(1);
        let (w, h) = (self.width, height.min(self.height));
        self.fill_rect(0, 0, w, t, col);
        self.fill_rect(0, h.saturating_sub(t), w, h, col);
        self.fill_rect(0, 0, t, h, col);
        self.fill_rect(w.saturating_sub(t), 0, w, h, col);
    }

    /// The pixels from `x0` to `x1` and `y0` to `y1` (fractions of a pixel
    /// count, as far as they are covered), in a colour that runs from `left`
    /// to `right` across them and over what is there by `alpha_left` to
    /// `alpha_right`.
    pub(super) fn shade(&mut self, (x0, y0, x1, y1): (f32, f32, f32, f32), left: Rgb, right: Rgb, alpha_left: f32, alpha_right: f32) {
        let (w, h) = (self.width as i32, self.height as i32);
        let span = (x1 - x0).max(1.0);
        let (px0, px1) = ((x0.floor() as i32).max(0), (x1.ceil() as i32).min(w));
        if px0 >= px1 {
            return;
        }
        // Each column's colour and alpha once, not once a pixel.
        let columns: Vec<([f32; 3], f32)> = (px0..px1)
            .map(|px| {
                let cover_x = ((px + 1) as f32).min(x1) - (px as f32).max(x0);
                let t = ((px as f32 + 0.5 - x0) / span).clamp(0.0, 1.0);
                let alpha = (alpha_left + (alpha_right - alpha_left) * t) * cover_x.clamp(0.0, 1.0);
                let lerp = |a: u8, b: u8| f32::from(a) + (f32::from(b) - f32::from(a)) * t;
                ([lerp(left.0, right.0), lerp(left.1, right.1), lerp(left.2, right.2)], alpha)
            })
            .collect();
        // Opaque all across: what is under a whole row does not show.
        let opaque = columns.iter().all(|&(_, alpha)| alpha >= 1.0);
        // A wholly covered opaque row, made once for each of the dither's
        // four rows and copied: most of the box's pixels are its ground's.
        let mut made: [Vec<u8>; 4] = Default::default();
        let (clip0, clip1) = self.clip;
        let buf = self.pixels_mut();
        for py in (y0.floor() as i32).max(0).max(clip0)..(y1.ceil() as i32).min(h).min(clip1) {
            let cover_y = (((py + 1) as f32).min(y1) - (py as f32).max(y0)).clamp(0.0, 1.0);
            let row = (py * w + px0) as usize * 4;
            let row = &mut buf[row..row + (px1 - px0) as usize * 4];
            let whole = opaque && cover_y >= 1.0;
            let kept = (py & 3) as usize;
            if whole && !made[kept].is_empty() {
                row.copy_from_slice(&made[kept]);
                continue;
            }
            for (i, (pixel, (colour, alpha))) in row.chunks_exact_mut(4).zip(&columns).enumerate() {
                // Ordered dither: a gradient over a few dozen levels in 8 bits
                // would show bands; the noise of one level hides them.
                const BAYER: [f32; 16] = [0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0];
                let d = (BAYER[((py & 3) * 4 + ((px0 as usize + i) & 3) as i32) as usize] + 0.5) / 16.0;
                let q = |v: f32| (v + d).floor().clamp(0.0, 255.0) as u8;
                let (r, g, b) = (q(colour[0]), q(colour[1]), q(colour[2]));
                let a = ((alpha * cover_y).clamp(0.0, 1.0) * 256.0) as u32;
                if a >= 256 {
                    pixel.copy_from_slice(&[b, g, r, 0xFF]);
                } else if a > 0 {
                    let m = |old: u8, new: u8| ((u32::from(old) * (256 - a) + u32::from(new) * a) >> 8) as u8;
                    pixel[0] = m(pixel[0], b);
                    pixel[1] = m(pixel[1], g);
                    pixel[2] = m(pixel[2], r);
                    pixel[3] = 0xFF;
                }
            }
            if whole {
                made[kept] = row.to_vec();
            }
        }
    }

    /// A rectangle filled with a colour that runs from `left` to `right`
    /// across it (or only its outline, `line` wide), over what is there by
    /// `alpha`. In pixels. Its corners are sharp: `radius` is not used.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn round_rect(
        &mut self,
        (x0, y0, x1, y1): (f32, f32, f32, f32),
        _radius: f32,
        left: Rgb,
        right: Rgb,
        alpha: f32,
        line: Option<f32>,
    ) {
        let Some(l) = line else {
            self.shade((x0, y0, x1, y1), left, right, alpha, alpha);
            return;
        };
        self.shade((x0, y0, x1, y0 + l), left, right, alpha, alpha);
        self.shade((x0, y1 - l, x1, y1), left, right, alpha, alpha);
        self.shade((x0, y0 + l, x0 + l, y1 - l), left, left, alpha, alpha);
        self.shade((x1 - l, y0 + l, x1, y1 - l), right, right, alpha, alpha);
    }

    /// Runs `drawn` with `face` picked into the picture's device context.
    fn with_face<R>(&mut self, face: Face, drawn: impl FnOnce(*mut c_void) -> R) -> R {
        let font = match self.fonts.iter().find(|(f, _)| *f == face) {
            Some(&(_, font)) => font,
            None => {
                let name = host_face(face.name);
                let charset = if face.name == CJK { 134 } else { 0 }; // GB2312_CHARSET
                let px = face.px.max(SMALLEST);
                // SAFETY: a font of our own, kept in `fonts` and deleted with
                // the canvas; `name` is a terminated string that outlives the call.
                let font = unsafe {
                    CreateFontW(
                        -(px as i32),
                        0,
                        0,
                        0,
                        // The heavy face is heavy as it is; the performance panel's
                        // is regular or bold; the menu's are light.
                        match face.name {
                            EDGE => FW_NORMAL,
                            MONO if face.bold => FW_BOLD,
                            MONO => FW_NORMAL,
                            _ => FW_LIGHT,
                        },
                        0,
                        0,
                        0,
                        charset,
                        0,
                        0,
                        ANTIALIASED_QUALITY,
                        0,
                        name.as_ptr(),
                    )
                };
                if !font.is_null() {
                    self.fonts.push((face, font));
                }
                font
            }
        };
        if !font.is_null() {
            // SAFETY: the canvas's device context and a font of its own.
            let old = unsafe { SelectObject(self.hdc, font) };
            self.old_font.get_or_insert(old);
        }
        drawn(self.hdc)
    }

    /// How wide and how high `text` is in `face`, in pixels.
    pub(super) fn text_size(&mut self, text: &str, face: Face) -> (i32, i32) {
        let measured = utf16(if text.is_empty() { "Hg" } else { text });
        let size = self.with_face(face.for_text(text), |hdc| {
            let mut size = GdiSize { cx: 0, cy: 0 };
            // SAFETY: the count excludes the terminating NUL; room for the answer.
            unsafe { GetTextExtentPoint32W(hdc, measured.as_ptr(), (measured.len() - 1) as i32, &mut size) };
            (size.cx, size.cy)
        });
        if text.is_empty() { (0, size.1) } else { size }
    }

    /// How wide `text` is in `face`, in pixels.
    pub(super) fn text_width(&mut self, text: &str, face: Face) -> i32 {
        if text.is_empty() { 0 } else { self.text_size(text, face).0 }
    }

    /// As much of `text` from its start as is at most `room` pixels wide in `face`.
    pub(super) fn fitted<'a>(&mut self, text: &'a str, face: Face, room: i32) -> &'a str {
        if text.is_empty() || room <= 0 {
            return "";
        }
        let selected = face.for_text(text);
        let units = utf16(text);
        let fit = self.with_face(selected, |hdc| {
            let mut fit = 0;
            let mut size = GdiSize { cx: 0, cy: 0 };
            // SAFETY: the count excludes the terminating NUL; both outputs have room.
            unsafe {
                GetTextExtentExPointW(
                    hdc,
                    units.as_ptr(),
                    (units.len() - 1) as i32,
                    room,
                    &mut fit,
                    std::ptr::null_mut(),
                    &mut size,
                );
            }
            fit.max(0) as usize
        });
        let mut left = fit;
        let end = text
            .char_indices()
            .find_map(|(at, c)| {
                let n = c.len_utf16();
                if n > left {
                    return Some(at);
                }
                left -= n;
                None
            })
            .unwrap_or(text.len());
        let prefix = &text[..end];
        // Clipping can remove the last CJK character and change the face used to draw.
        if prefix.len() < text.len() && selected != face.for_text(prefix) {
            return self.fitted(prefix, face, room);
        }
        prefix
    }

    /// Draws `text` with its middle at height `mid`, its left edge (or, with
    /// `from_right`, its right edge) at `x`. How wide it is.
    pub(super) fn text_mid(&mut self, x: i32, mid: i32, text: &str, face: Face, color: Rgb, from_right: bool) -> i32 {
        let (w, h) = self.text_size(text, face);
        let left = if from_right { x - w } else { x };
        if !text.is_empty() {
            let units = utf16(text);
            let clip = self.clip;
            let wide = self.width as i32;
            self.with_face(face.for_text(text), |hdc| {
                // SAFETY: the count excludes the terminating NUL; GDI clips to the picture.
                unsafe {
                    SelectClipRgn(hdc, std::ptr::null_mut());
                    IntersectClipRect(hdc, 0, clip.0, wide, clip.1);
                    SetTextColor(hdc, colorref(color));
                    TextOutW(hdc, left, mid - h / 2, units.as_ptr(), (units.len() - 1) as i32);
                }
            });
        }
        w
    }

    /// Draws only on the rows `y0` to before `y1` from now on (`None`: all).
    pub(super) fn set_clip(&mut self, rows: Option<(i32, i32)>) {
        self.clip = rows.map_or((0, self.height as i32), |(a, b)| (a.max(0), b.min(self.height as i32)));
    }

    /// Draws `text` with its upper left corner (or, with `from_right`, its
    /// upper right) at `(x, y)`, over a shadow `shadow` pixels down and right
    /// (none at 0).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn text_at(&mut self, x: i32, y: i32, text: &str, face: Face, color: Rgb, shadow: i32, from_right: bool) {
        if text.is_empty() {
            return;
        }
        let x = if from_right { x - self.text_size(text, face).0 } else { x };
        let units = utf16(text);
        let count = (units.len() - 1) as i32;
        self.with_face(face.for_text(text), |hdc| {
            // SAFETY: the count excludes the terminating NUL; GDI clips to the picture.
            unsafe {
                SelectClipRgn(hdc, std::ptr::null_mut());
                if shadow > 0 {
                    SetTextColor(hdc, colorref(theme::SHADOW));
                    TextOutW(hdc, x + shadow, y + shadow, units.as_ptr(), count);
                }
                SetTextColor(hdc, colorref(color));
                TextOutW(hdc, x, y, units.as_ptr(), count);
            }
        });
    }

    /// The picture as the overlay copies it: RGB, the top row first.
    pub(super) fn picture(&self) -> Picture {
        let pixels = self.pixels().chunks_exact(4).map(|p| [p[2], p[1], p[0]]).collect();
        Picture { width: self.width, height: self.height, pixels }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        // SAFETY: the objects `new` made, given back in the order they were taken.
        unsafe {
            if let Some(old) = self.old_font {
                SelectObject(self.hdc, old);
            }
            for &(_, font) in &self.fonts {
                DeleteObject(font);
            }
            SelectObject(self.hdc, self.old_bitmap);
            DeleteObject(self.bitmap);
            DeleteDC(self.hdc);
        }
    }
}
