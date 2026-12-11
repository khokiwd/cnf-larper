//! Panels of text the layer draws over the frame it presents: the F1
//! settings menu (`larp_hle::settings`, drawn as Darner's F1 box by [`f1`])
//! in the middle, the performance panel
//! ([`perf`]) in the top left corner, and the pipelines' progress
//! (`crate::pipeline`) in the middle of the top, each shown and hidden on
//! its own.
//! Drawn on the host side, at the output size, after the title's frame is
//! copied into the swap chain's buffer.
//!
//! A panel is opaque. It is drawn into pixels on the processor once per
//! change of its content, on a drawing thread of its own (`draw`), never
//! on the present's: the present only copies the finished pixels into an
//! upload buffer of its own once, and each present while it shows copies
//! that buffer into the back buffer (`CopyTextureRegion`), on either path a
//! picture reaches the swap chain by (`Host::present`, and frame
//! generation's own presents). Until a changed panel is drawn the one
//! before stays. With none shown, the present reads one flag and nothing
//! else is done; nothing runs on the recording threads.

mod above;
mod canvas;
pub mod f1;
mod font;
pub mod perf;
mod limits;
mod stats;

/// The build's name, at the menu's foot and on the performance panel.
pub const BUILD: &str = "Larper V2026.12.09.00";

/// The menu's text face and heavy title face, as `CreateFontW` takes them.
pub fn menu_faces() -> (&'static [u16], &'static [u16]) {
    canvas::menu_faces()
}

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// The colour of a span of text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Heading,
    Text,
    Dim,
    /// A value as it stands.
    Value,
    /// A value fixed elsewhere (by the environment).
    Fixed,
    /// "Takes effect at once".
    Now,
    /// "Takes effect at the next start".
    Later,
    /// A colour of its own (the performance panel's memory pools).
    Rgb([u8; 3]),
}

/// What a row is, which sets its height and its background.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Band {
    Plain,
    /// The panel's title row.
    Title,
    /// The row the cursor is on.
    Selected,
    /// A thin row with a line across.
    Rule,
    /// A bar graph across the row, oldest bar first, the newest against
    /// the right margin: each bar's height (255 the row's) and colour.
    /// Its spans are not drawn.
    Bars(Vec<(u8, Tone)>),
    /// A row of two lines' height whose first span is drawn at twice the
    /// size (each of its characters takes two columns); the other spans
    /// stand on its baseline.
    Head,
    /// A thin bar across the row, `thick` pixels high before scaling, a
    /// pixel below the row's top: a dim track, the parts laid on it from
    /// the left (each's length in 65,535ths of the track, and its colour),
    /// and a light mark across the row's height at `mark` (the same
    /// scale). The row is three pixels higher than the bar. Its spans are
    /// not drawn.
    Meter { parts: Vec<(u16, [u8; 3])>, mark: Option<u16>, thick: u8 },
}

/// Text at a column of the panel's grid.
#[derive(Debug, Clone, PartialEq)]
pub struct Span {
    pub column: u16,
    pub text: String,
    pub tone: Tone,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub band: Band,
    pub spans: Vec<Span>,
}

/// A panel: rows of spans on a grid `columns` characters wide (what is
/// past the edge is cut).
#[derive(Debug, Clone, PartialEq)]
pub struct Panel {
    pub columns: u16,
    pub rows: Vec<Row>,
}

/// A place a panel is drawn at, each with a panel of its own: the middle
/// of the output (the menu's, [`show`]), its top left corner
///  and the middle of its top ([`show_at_top`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Middle = 0,
    Corner = 1,
    Top = 2,
}

const PLACES: [Place; 3] = [Place::Middle, Place::Corner, Place::Top];

/// What a place shows: a panel of text on the grid, or the F1 menu's box
/// ([`f1`]).
#[derive(Debug, Clone, PartialEq)]
enum Content {
    Grid(Panel),
    Menu(Box<f1::View>),
    Stats(Box<stats::View>),
}

impl From<Panel> for Content {
    fn from(panel: Panel) -> Content {
        Content::Grid(panel)
    }
}

/// A place's panel: whether it shows, the panel with its number (one more
/// at each show, over all places), and whether it was hidden since it was
/// last drawn (its old picture is not shown again).
struct Slot {
    shown: AtomicBool,
    panel: Mutex<Option<(u64, Content)>>,
    hidden: AtomicBool,
}

static SLOTS: [Slot; 3] =
    [const { Slot { shown: AtomicBool::new(false), panel: Mutex::new(None), hidden: AtomicBool::new(false) } }; 3];
/// Whether any panel shows: the one thing the present reads while none does.
static SHOWN: AtomicBool = AtomicBool::new(false);
/// Held while a place's flag and [`SHOWN`] change together, so that one
/// place hiding does not clear [`SHOWN`] while the other is being shown.
static CHANGING: Mutex<()> = Mutex::new(());
static NUMBER: AtomicU64 = AtomicU64::new(0);

/// Shows `panel` at `place`; the number it was given.
fn put(place: Place, panel: impl Into<Content>) -> u64 {
    let panel = panel.into();
    let slot = &SLOTS[place as usize];
    let number = NUMBER.fetch_add(1, Ordering::Relaxed) + 1;
    *slot.panel.lock().unwrap_or_else(|e| e.into_inner()) = Some((number, panel));
    let _changing = CHANGING.lock().unwrap_or_else(|e| e.into_inner());
    slot.shown.store(true, Ordering::Release);
    SHOWN.store(true, Ordering::Release);
    if place == Place::Middle {
        if matches!(*slot.panel.lock().unwrap_or_else(|e| e.into_inner()), Some((_, Content::Menu(_)))) {
            above::start();
        }
        // The menu's own window shows it: nothing is drawn for the picture.
        if above::takes() {
            return number;
        }
    }
    if place == Place::Corner && matches!(*slot.panel.lock().unwrap_or_else(|e| e.into_inner()), Some((_, Content::Stats(_)))) {
        above::start();
        if above::takes_stats() {
            return number;
        }
    }
    copy::prefetch(place, number);
    number
}

fn take_away(place: Place) {
    let _changing = CHANGING.lock().unwrap_or_else(|e| e.into_inner());
    SLOTS[place as usize].hidden.store(true, Ordering::Release);
    SLOTS[place as usize].shown.store(false, Ordering::Release);
    SHOWN.store(SLOTS.iter().any(|s| s.shown.load(Ordering::Acquire)), Ordering::Release);
}

/// Shows `panel` in the middle from the next present on, in place of the
/// one shown there.
pub fn show(panel: Panel) {
    put(Place::Middle, panel);
}

/// Shows no panel in the middle from the next present on.
pub fn hide() {
    take_away(Place::Middle);
}

/// Shows `panel` in the middle of the top from the next present on, in
/// place of the one shown there; its number, for [`hide_top_if`].
pub(crate) fn show_at_top(panel: Panel) -> u64 {
    put(Place::Top, panel)
}

/// Shows no panel at the top if the one there is still the one
/// [`show_at_top`] numbered `number` (the memory watch's notice,
/// `crate::memwatch`, leaves the pipelines' progress alone).
pub(crate) fn hide_top_if(number: u64) {
    let slot = &SLOTS[Place::Top as usize];
    if slot.panel.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|p| p.0 == number) {
        take_away(Place::Top);
    }
}

/// Shows no panel at the top from the next present on.
pub(crate) fn hide_top() {
    take_away(Place::Top);
}

/// Whether the mouse pointer is shown: not while it is held to look around.
fn cursor_showing() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{CURSOR_SHOWING, CURSORINFO, GetCursorInfo};
    let mut info = CURSORINFO { cbSize: size_of::<CURSORINFO>() as u32, ..Default::default() };
    // SAFETY: a sized structure to fill.
    unsafe { GetCursorInfo(&mut info).is_ok() && info.flags.0 & CURSOR_SHOWING.0 != 0 }
}

/// Whether a panel is to be drawn.
pub(crate) fn shown() -> bool {
    SHOWN.load(Ordering::Acquire)
}

// ---- The mouse over the panels (ported from Darner's overlay.rs) ----

/// The mouse in the window the picture is shown in, with one of this
/// process's windows in front: its place in the window's client area and
/// that area's size; none outside the area, or with another program's
/// window in front.
pub fn cursor_client() -> Option<(i32, i32, i32, i32)> {
    use windows::Win32::Foundation::{POINT, RECT};
    use windows::Win32::Graphics::Gdi::ScreenToClient;
    use windows::Win32::UI::WindowsAndMessaging::{GetClientRect, GetCursorPos, GetForegroundWindow, GetWindowThreadProcessId};
    let hwnd = crate::host::shown_window()?;
    // SAFETY: plain queries of the foreground window, the cursor and our window.
    unsafe {
        let front = GetForegroundWindow();
        if front.0.is_null() {
            return None;
        }
        let mut process = 0;
        GetWindowThreadProcessId(front, Some(&mut process));
        if process != std::process::id() {
            return None;
        }
        let mut pt = POINT::default();
        if GetCursorPos(&mut pt).is_err() || !ScreenToClient(hwnd, &mut pt).as_bool() {
            return None;
        }
        let mut rect = RECT::default();
        GetClientRect(hwnd, &mut rect).ok()?;
        let (w, h) = (rect.right - rect.left, rect.bottom - rect.top);
        (w > 0 && h > 0 && pt.x >= 0 && pt.y >= 0 && pt.x < w && pt.y < h).then_some((pt.x, pt.y, w, h))
    }
}

/// A place `(cx, cy)` in a client area `client_w` x `client_h` as a place in
/// the picture, `width` x `height`: the swap chain's buffers are stretched
/// over the whole client area, whatever the picture's size.
pub(crate) fn client_to_output((cx, cy, client_w, client_h): (i32, i32, i32, i32), (width, height): (u32, u32)) -> Option<(u32, u32)> {
    if client_w <= 0 || client_h <= 0 || width == 0 || height == 0 {
        return None;
    }
    if cx < 0 || cy < 0 || cx >= client_w || cy >= client_h {
        return None;
    }
    let x = ((cx as u64 * u64::from(width)) / client_w as u64) as u32;
    let y = ((cy as u64 * u64::from(height)) / client_h as u64) as u32;
    Some((x.min(width - 1), y.min(height - 1)))
}

/// The window the picture is shown in, as a number; 0 before there is one.
pub fn window() -> usize {
    crate::host::shown_window().map_or(0, |hwnd| hwnd.0 as usize)
}

/// A cell of the grid before scaling: the smoothed glyph (10 x 18) and a
/// pixel of space on either side and below it.
const CELL_W: u32 = 12;
const GLYPH_H: u32 = 18;
/// Rows' heights before scaling, and the panel's margin.
const ROW_H: u32 = 26;
const TITLE_H: u32 = 34;
const RULE_H: u32 = 12;
const MARGIN: u32 = 20;

/// How a panel is drawn: the scale of its pixels, and its spacing before
/// scaling.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Look {
    /// Pixels of the picture for one before scaling; need not be whole.
    scale: f32,
    /// Around the rows, and between the panel's sides and its text.
    margin: u32,
    /// A plain row's height.
    row: u32,
    /// A line around the panel.
    border: bool,
}

impl Look {
    /// The settings menu's, at a whole scale.
    fn menu(scale: u32) -> Look {
        Look { scale: scale as f32, margin: MARGIN, row: ROW_H, border: true }
    }

    /// The corner panel's: closer set, with no line around it.
    fn corner(scale: f32) -> Look {
        Look { scale, margin: 12, row: 22, border: false }
    }

    /// A length before scaling, in the picture's pixels.
    fn px(&self, v: u32) -> u32 {
        (v as f32 * self.scale).round() as u32
    }
}

const BACKGROUND: [u8; 3] = [6, 6, 7];
const BORDER: [u8; 3] = [255, 255, 255];
const TITLE_BAND: [u8; 3] = [24, 24, 26];
const SELECTED_BAND: [u8; 3] = [52, 52, 56];
const RULE: [u8; 3] = [74, 74, 78];
const MARK: [u8; 3] = [238, 241, 246];

fn tone(tone: Tone) -> [u8; 3] {
    match tone {
        Tone::Heading => [255, 255, 255],
        Tone::Text => [208, 208, 214],
        Tone::Dim => [128, 128, 134],
        Tone::Value => [226, 226, 230],
        Tone::Fixed => [190, 190, 196],
        Tone::Now => [200, 200, 206],
        Tone::Later => [160, 160, 166],
        Tone::Rgb(colour) => colour,
    }
}

fn row_height(band: &Band, look: &Look) -> u32 {
    match band {
        Band::Title => TITLE_H,
        Band::Rule => RULE_H,
        Band::Bars(_) | Band::Head => 2 * look.row,
        Band::Meter { thick, .. } => u32::from(*thick) + 3,
        Band::Plain | Band::Selected => look.row,
    }
}

/// Where the first row starts before scaling: a title row against the
/// border, any other a margin below it.
fn top(panel: &Panel, look: &Look) -> u32 {
    if panel.rows.first().is_some_and(|r| r.band == Band::Title) { 1 } else { look.margin }
}

/// The panel's size in pixels before scaling.
fn size(panel: &Panel, look: &Look) -> (u32, u32) {
    let width = 2 * look.margin + u32::from(panel.columns) * CELL_W;
    let height = top(panel, look) + look.margin + panel.rows.iter().map(|r| row_height(&r.band, look)).sum::<u32>();
    (width, height)
}

/// The largest whole scale at which the menu's panel fits the output, from
/// one for each 1080 rows of it; 0 if it does not fit at 1.
fn scale(panel: &Panel, width: u32, height: u32) -> u32 {
    let (w, h) = size(panel, &Look::menu(1));
    let mut s = (height / 1080).max(1);
    while s > 0 && (w * s > width || h * s > height) {
        s -= 1;
    }
    s
}

/// A panel drawn: `width` x `height` pixels, RGB, rows top to bottom.
pub(crate) struct Picture {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) pixels: Vec<[u8; 3]>,
}

/// Draws `panel` as `look` has it. An edge is its place before scaling
/// times the look's scale, rounded to a pixel. A glyph's pixels are laid
/// over the picture by how much of each of the picture's they cover, so
/// text keeps its shape at a scale that is not whole; at a whole scale
/// every pixel is covered wholly or not at all.
fn raster(panel: &Panel, look: Look) -> Picture {
    let (w, h) = size(panel, &look);
    let px = |v: u32| look.px(v);
    let (width, height) = (px(w).max(1), px(h).max(1));
    let one = px(1).max(1);
    let mut pixels = vec![BACKGROUND; (width * height) as usize];
    // A gradient from black at the top to dark grey at the bottom.
    for y in 0..height {
        let t = y as f32 / height.max(1) as f32;
        let v = (6.0 + 30.0 * t) as u8;
        let row = (y * width) as usize;
        pixels[row..row + width as usize].fill([v, v, v + 1]);
    }
    let mut fill = |x0: u32, y0: u32, x1: u32, y1: u32, colour: [u8; 3]| {
        let (x0, x1) = (x0.min(width), x1.min(width));
        for y in y0..y1.min(height) {
            let row = (y * width) as usize;
            if x0 < x1 {
                pixels[row + x0 as usize..row + x1 as usize].fill(colour);
            }
        }
    };
    if look.border {
        fill(0, 0, width, one, BORDER);
        fill(0, height - one, width, height, BORDER);
        fill(0, 0, one, height, BORDER);
        fill(width - one, 0, width, height, BORDER);
    }
    let mut y = top(panel, &look);
    // Text, drawn once the bands are down: column, top before scaling, the
    // glyphs' size (1, or 2 for a head row's first span), text, colour.
    let mut texts: Vec<(u32, u32, u32, &str, [u8; 3])> = Vec::new();
    for row in &panel.rows {
        let rh = row_height(&row.band, &look);
        let (y0, y1) = (px(y), px(y + rh));
        match &row.band {
            Band::Title => fill(one, y0, width - one, y1, TITLE_BAND),
            Band::Selected => fill(px(look.margin / 2), y0, width - px(look.margin / 2), y1, SELECTED_BAND),
            Band::Rule => {
                let line = px(y + rh / 2);
                fill(px(look.margin), line, width - px(look.margin), line + one, RULE);
            }
            Band::Bars(bars) => {
                // A baseline, and the bars standing on it in slots of three
                // (two of bar, one of gap) before scaling.
                let (left, right) = (look.margin, w - look.margin);
                let base = y + rh - 1;
                fill(px(left), px(base), px(right), y1, RULE);
                let shown = bars.len().min(((right - left) / 3) as usize);
                let mut x = right - shown as u32 * 3;
                for &(tall, tone_of) in &bars[bars.len() - shown..] {
                    let bar = (u32::from(tall) * (rh - 2) / 255).max(u32::from(tall > 0));
                    fill(px(x), px(base - bar), px(x + 2), px(base), tone(tone_of));
                    x += 3;
                }
                y += rh;
                continue;
            }
            Band::Meter { parts, mark, thick } => {
                let (left, right) = (px(look.margin), px(w - look.margin));
                let (top, bottom) = (px(y + 1), px(y + 1 + u32::from(*thick)));
                let bottom = bottom.max(top + 1);
                fill(left, top, right, bottom, RULE);
                let along = |at: u64| left + (at * u64::from(right - left) / u64::from(u16::MAX)) as u32;
                let mut at = 0u64;
                for &(len, colour) in parts {
                    let next = (at + u64::from(len)).min(u64::from(u16::MAX));
                    fill(along(at), top, along(next), bottom, colour);
                    at = next;
                }
                if let Some(mark) = mark {
                    let x = along(u64::from(*mark)).min(right - one);
                    fill(x, y0, x + one, y1, MARK);
                }
                y += rh;
                continue;
            }
            Band::Plain | Band::Head => {}
        }
        // Glyphs sit in the middle of their row. In a head row the first
        // span's are twice the size and the others stand on its baseline (a
        // glyph's is 14 of its 18 rows down).
        let head = row.band == Band::Head;
        let first = y + rh.saturating_sub(GLYPH_H * if head { 2 } else { 1 }) / 2;
        for (n, span) in row.spans.iter().enumerate() {
            let (big, at) = match (head, n) {
                (true, 0) => (2, first),
                (true, _) => (1, first + 14),
                (false, _) => (1, first),
            };
            texts.push((u32::from(span.column), at, big, span.text.as_str(), tone(span.tone)));
        }
        y += rh;
    }
    for (column, top, big, text, colour) in texts {
        for (i, c) in text.chars().enumerate() {
            let column = column + i as u32 * big;
            if column + big > u32::from(panel.columns) {
                break;
            }
            if c == ' ' {
                continue;
            }
            let glyph = font::glyph(c);
            let left = look.margin + column * CELL_W + big;
            // The picture's pixels for one of the glyph's.
            let k = look.scale * big as f32;
            let (x0, y0) = (px(left), px(top));
            let x1 = px(left + glyph[0].len() as u32 * big).min(width);
            let y1 = px(top + GLYPH_H * big).min(height);
            for y in y0..y1 {
                let (v0, v1) = ((y - y0) as f32 / k, (y + 1 - y0) as f32 / k);
                for x in x0..x1 {
                    let (u0, u1) = ((x - x0) as f32 / k, (x + 1 - x0) as f32 / k);
                    let mut cover = 0.0f32;
                    for gy in (v0 as usize)..glyph.len().min(v1.ceil() as usize) {
                        let tall = v1.min(gy as f32 + 1.0) - v0.max(gy as f32);
                        for gx in (u0 as usize)..glyph[gy].len().min(u1.ceil() as usize) {
                            if glyph[gy][gx] {
                                cover += tall * (u1.min(gx as f32 + 1.0) - u0.max(gx as f32));
                            }
                        }
                    }
                    let cover = (cover / ((u1 - u0) * (v1 - v0))).clamp(0.0, 1.0);
                    if cover > 0.0 {
                        let at = (y * width + x) as usize;
                        let under = pixels[at];
                        pixels[at] = std::array::from_fn(|n| {
                            (f32::from(under[n]) + (f32::from(colour[n]) - f32::from(under[n])) * cover).round() as u8
                        });
                    }
                }
            }
        }
    }
    Picture {
        width,
        height,
        pixels,
    }
}

/// How a back buffer's texel is laid out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Texel {
    Rgba8,
    Bgra8,
    Rgb10a2,
    /// Four half floats; the colours are made linear.
    Rgba16f,
}

impl Texel {
    pub(crate) fn bytes(self) -> usize {
        if self == Texel::Rgba16f { 8 } else { 4 }
    }
}

/// An f32 in [0, 1] as an IEEE half (normal values and zero only).
fn half(v: f32) -> u16 {
    if v <= 0.0 {
        return 0;
    }
    let bits = v.to_bits();
    let exp = ((bits >> 23) & 0xFF) as i32 - 127 + 15;
    if exp <= 0 {
        return 0;
    }
    ((exp as u16) << 10) | ((bits >> 13) & 0x3FF) as u16
}

/// Writes `picture` into `to`, rows `pitch` bytes apart, as `texel`s.
/// The colours are display values: stored as they are in the eight- and
/// ten-bit formats (which the title's frame fills with display values),
/// made linear for the float one.
///
/// # Safety
/// `to` must be writable for `pitch * picture.height` bytes, and `pitch`
/// at least `picture.width * texel.bytes()`.
pub(crate) unsafe fn encode(picture: &Picture, texel: Texel, (hdr, white): (bool, f32), to: *mut u8, pitch: usize) {
    // The float format's halves of each 8-bit value, made once: a power a
    // channel of every pixel was most of a large panel's drawing.
    static HALVES: std::sync::OnceLock<[u16; 256]> = std::sync::OnceLock::new();
    let halves = HALVES.get_or_init(|| {
        std::array::from_fn(|v| {
            let c = v as f32 / 255.0;
            half(if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) })
        })
    });
    // HDR10's words by colour: a panel has few colours (its ground, its
    // text's and their blends), and each word is nine powers.
    // A slot holds the colour (its top byte set, so no colour is an empty
    // slot) and its word; a colour that takes another's slot is worked out
    // again.
    let mut words = vec![(0u32, 0u32); if hdr && texel == Texel::Rgb10a2 { 4096 } else { 0 }];
    for y in 0..picture.height as usize {
        let row = &picture.pixels[y * picture.width as usize..(y + 1) * picture.width as usize];
        // SAFETY: inside the caller's rows.
        let out = unsafe { to.add(y * pitch) };
        for (x, &[r, g, b]) in row.iter().enumerate() {
            // SAFETY: as above; `x` is below the width.
            unsafe {
                match texel {
                    Texel::Rgba8 => out
                        .add(4 * x)
                        .cast::<[u8; 4]>()
                        .write_unaligned([r, g, b, 255]),
                    Texel::Bgra8 => out
                        .add(4 * x)
                        .cast::<[u8; 4]>()
                        .write_unaligned([b, g, r, 255]),
                    // On an HDR10 swap chain (`crate::hdr`): PQ, white at
                    // the paper white.
                    Texel::Rgb10a2 if hdr => {
                        let key = u32::from_le_bytes([r, g, b, 1]);
                        let slot = &mut words[(key.wrapping_mul(0x9E37_79B1) >> 20) as usize];
                        if slot.0 != key {
                            *slot = (key, crate::hdr::pq_word([r, g, b], white));
                        }
                        out.add(4 * x).cast::<u32>().write_unaligned(slot.1);
                    }
                    Texel::Rgb10a2 => {
                        let ten = |v: u8| u32::from(v) * 1023 / 255;
                        let v = ten(r) | ten(g) << 10 | ten(b) << 20 | 3 << 30;
                        out.add(4 * x).cast::<u32>().write_unaligned(v);
                    }
                    Texel::Rgba16f => {
                        let v = [halves[r as usize], halves[g as usize], halves[b as usize], half(1.0)];
                        out.add(8 * x).cast::<[u16; 4]>().write_unaligned(v);
                    }
                }
            }
        }
    }
}

/// A place's panel drawn into pixels, as the back buffer holds them.
struct Drawing {
    number: u64,
    /// The output it was drawn for (`copy`'s key).
    output: (u32, u32, i32),
    width: u32,
    height: u32,
    /// Bytes a row, a multiple of the copy's row alignment.
    pitch: usize,
    bytes: Vec<u8>,
    /// How far the picture stands in from the output's edges (the corner's
    /// and the top's panels).
    inset: u32,
}

/// The drawing thread: draws each place's newest panel into pixels away
/// from the present, which takes the finished pixels ([`draw::take`]). A
/// panel changed again before it was drawn is drawn only as it is last.
mod draw {
    use std::sync::{Condvar, Mutex, Once};

    use super::{Content, Drawing, Look, PLACES, Place, Texel, encode, f1, raster, scale, size, stats};

    /// What is asked of the thread for a place.
    #[derive(Clone)]
    pub(super) struct Job {
        pub(super) number: u64,
        pub(super) content: Content,
        pub(super) output: (u32, u32, i32),
        pub(super) width: u32,
        pub(super) height: u32,
        pub(super) texel: Texel,
        pub(super) hdr: (bool, f32),
        /// The corner's and the top's scale (the monitor's text scale).
        pub(super) corner_scale: f32,
    }

    /// Between the corner's panel and the output's edges, before scaling.
    pub(super) const CORNER_INSET: u32 = 16;

    static JOBS: Mutex<[Option<(Place, Job)>; 3]> = Mutex::new([const { None }; 3]);
    static WAKE: Condvar = Condvar::new();
    static DONE: Mutex<[Option<Drawing>; 3]> = Mutex::new([const { None }; 3]);
    static START: Once = Once::new();

    /// Asks for `job` at `place` in place of what was asked there before.
    pub(super) fn ask(place: Place, job: Job) {
        START.call_once(|| {
            let started = std::thread::Builder::new().name("larp: overlay drawing".to_owned()).spawn(run);
            if let Err(e) = started {
                tracing::warn!("overlay: no drawing thread ({e}); panels are not shown");
            }
        });
        JOBS.lock().unwrap_or_else(|e| e.into_inner())[place as usize] = Some((place, job));
        WAKE.notify_one();
    }

    /// The pixels of panel `number` at `place` drawn for `output`, once.
    pub(super) fn take(place: Place, number: u64, output: (u32, u32, i32)) -> Option<Drawing> {
        let mut done = DONE.lock().unwrap_or_else(|e| e.into_inner());
        let slot = &mut done[place as usize];
        if slot.as_ref().is_some_and(|d| d.output == output && d.number <= number) { slot.take() } else { None }
    }

    fn run() {
        loop {
            let (place, job) = {
                let mut jobs = JOBS.lock().unwrap_or_else(|e| e.into_inner());
                loop {
                    if let Some(job) = PLACES.iter().find_map(|&p| jobs[p as usize].take()) {
                        break job;
                    }
                    jobs = WAKE.wait(jobs).unwrap_or_else(|e| e.into_inner());
                }
            };
            let drawn = drawing(place, &job);
            if let Some(drawn) = drawn {
                DONE.lock().unwrap_or_else(|e| e.into_inner())[place as usize] = Some(drawn);
            }
        }
    }

    /// The job's panel in pixels, or none where it does not fit.
    fn drawing(place: Place, job: &Job) -> Option<Drawing> {
        let _zone = larp_tracy::zone!("overlay: draw panel");
        let (width, height) = (job.width, job.height);
        let (picture, inset) = match &job.content {
            Content::Menu(view) => (f1::picture(view, width, height)?, 0),
            Content::Stats(view) => (stats::picture(view, width, height)?, stats::margin(height)),
            Content::Grid(panel) => {
                let look = match place {
                    Place::Middle => {
                        let s = scale(panel, width, height);
                        (s > 0).then(|| Look::menu(s))?
                    }
                    Place::Corner | Place::Top => {
                        let look = Look::corner(job.corner_scale);
                        let (w, h) = size(panel, &look);
                        (look.px(w + 2 * CORNER_INSET) <= width && look.px(h + 2 * CORNER_INSET) <= height).then_some(look)?
                    }
                };
                let inset = if place == Place::Middle { 0 } else { look.px(CORNER_INSET) };
                (raster(panel, look), inset)
            }
        };
        let pitch = (picture.width as usize * job.texel.bytes()).next_multiple_of(256);
        let mut bytes = vec![0u8; pitch * picture.height as usize];
        // SAFETY: `bytes` is `pitch` bytes a row for the picture's rows.
        unsafe { encode(&picture, job.texel, job.hdr, bytes.as_mut_ptr(), pitch) };
        Some(Drawing { number: job.number, output: job.output, width: picture.width, height: picture.height, pitch, bytes, inset })
    }
}

pub(crate) use copy::record;

/// The copy of the drawn panel into the back buffer (D3D12).
mod copy {
    use std::sync::Mutex;
    use std::sync::atomic::Ordering;

    use windows::Win32::Graphics::Direct3D12::*;
    use windows::Win32::Graphics::Dxgi::Common::*;

    use super::{PLACES, Place, SLOTS, Texel, draw};

    /// A place's panel in the back buffer's format: an upload buffer laid
    /// out as a texture, for one output, and the number of the panel in it;
    /// and the panel last asked of the drawing thread. A changed panel is
    /// copied into a new buffer; the one before lives on with the lists
    /// that copy from it.
    struct Drawn {
        output: (u32, u32, i32),
        buffer: Option<(ID3D12Resource, D3D12_PLACED_SUBRESOURCE_FOOTPRINT)>,
        number: u64,
        asked: u64,
        inset: u32,
    }

    /// The scale the corner's panel is drawn at: the monitor's scale for
    /// text (its DPI over 96) times how much the picture is stretched into
    /// the window, so that the panel is as large on the screen as the
    /// system's setting asks of text. At 96 DPI it is 3/4: the font's lines
    /// are 18 pixels, a little above the system's own text. In eighths, so
    /// that the panel's edges fall the same from one drawing to the next.
    fn corner_scale(back_height: u32) -> f32 {
        const AT_96_DPI: f32 = 0.75;
        let (dpi, client_height) = crate::host::shown_dpi().unwrap_or((96, back_height));
        let stretch = if client_height > 0 { back_height as f32 / client_height as f32 } else { 1.0 };
        ((dpi as f32 / 96.0 * AT_96_DPI * stretch * 8.0).round() / 8.0).clamp(0.5, 4.0)
    }

    static DRAWN: [Mutex<Option<Drawn>>; 3] = [const { Mutex::new(None) }; 3];

    /// What the last present drew for: asks of the drawing thread at once
    /// when a panel changes, not at the next present (a frame or two
    /// later, which at a low frame rate is what made the menu feel slow).
    static LAST: Mutex<Option<(draw::Job, Place)>> = Mutex::new(None);

    /// Has panel `number` at `place` drawn now, for the output the last present had.
    pub(super) fn prefetch(place: Place, number: u64) {
        let Some(mut job) = LAST.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|(j, _)| j.clone()) else { return };
        let mut drawn = DRAWN[place as usize].lock().unwrap_or_else(|e| e.into_inner());
        let Some(d) = drawn.as_mut() else { return };
        if d.output != job.output || d.asked == number {
            return;
        }
        let content = SLOTS[place as usize].panel.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|(_, c)| c.clone());
        if let Some(content) = content {
            d.asked = number;
            job.number = number;
            job.content = content;
            draw::ask(place, job);
        }
    }

    fn texel(format: DXGI_FORMAT) -> Option<Texel> {
        Some(match format {
            DXGI_FORMAT_R8G8B8A8_UNORM => Texel::Rgba8,
            DXGI_FORMAT_B8G8R8A8_UNORM => Texel::Bgra8,
            DXGI_FORMAT_R10G10B10A2_UNORM => Texel::Rgb10a2,
            DXGI_FORMAT_R16G16B16A16_FLOAT => Texel::Rgba16f,
            _ => return None,
        })
    }

    /// Records into `list` the copies of the panels shown into `back` (in
    /// the copy-destination state, `width` x `height` of `format`), taking a
    /// changed panel's pixels once the drawing thread has them. Returns the
    /// buffers copied from, which the caller keeps until the list has run;
    /// `None` if nothing was recorded.
    pub(crate) fn record(
        host: &crate::host::Host,
        list: &ID3D12GraphicsCommandList,
        back: &ID3D12Resource,
        format: DXGI_FORMAT,
        width: u32,
        height: u32,
    ) -> Option<Vec<ID3D12Resource>> {
        let texel = texel(format)?;
        // In its own window, the performance panel is sized to the window.
        if !super::above::takes_stats() {
            super::stats::output(width, height);
        }
        let buffers: Vec<ID3D12Resource> = PLACES
            .iter()
            .filter(|&&place| SLOTS[place as usize].shown.load(Ordering::Acquire))
            // The menu's own window above the game's shows it (`above`).
            .filter(|&&place| !(place == Place::Middle && super::above::takes()))
            .filter(|&&place| !(place == Place::Corner && super::above::takes_stats()))
            .filter_map(|&place| record_one(host, list, back, format, texel, width, height, place))
            .collect();
        (!buffers.is_empty()).then_some(buffers)
    }

    /// [`record`] for the panel at `place`.
    #[allow(clippy::too_many_arguments)]
    fn record_one(
        host: &crate::host::Host,
        list: &ID3D12GraphicsCommandList,
        back: &ID3D12Resource,
        format: DXGI_FORMAT,
        texel: Texel,
        width: u32,
        height: u32,
        place: Place,
    ) -> Option<ID3D12Resource> {
        let mut drawn = DRAWN[place as usize].lock().unwrap_or_else(|e| e.into_inner());
        // Drawn again when the swap chain starts or stops showing HDR.
        let hdr = crate::hdr::hdr_active();
        let output = (width, height, format.0 | i32::from(hdr) << 16);
        let slot = &SLOTS[place as usize];
        // A panel hidden and shown again: its old picture is not shown while the new one is drawn.
        if drawn.as_ref().is_some_and(|d| d.output != output) || slot.hidden.swap(false, Ordering::AcqRel) {
            *drawn = None;
        }
        let d = drawn.get_or_insert_with(|| Drawn { output, buffer: None, number: 0, asked: 0, inset: 0 });
        let number = slot.panel.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map_or(0, |(n, _)| *n);
        if number != 0 && number != d.number {
            if let Some(drawing) = draw::take(place, number, output) {
                let (resource, data) =
                    host.upload_buffer(crate::hostmem::Pool::Upload, drawing.pitch as u64 * u64::from(drawing.height))?;
                // SAFETY: the new buffer, mapped, holds the drawing's bytes;
                // nothing reads it yet.
                unsafe { std::ptr::copy_nonoverlapping(drawing.bytes.as_ptr(), data, drawing.bytes.len()) };
                let footprint = D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                    Offset: 0,
                    Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                        Format: format,
                        Width: drawing.width,
                        Height: drawing.height,
                        Depth: 1,
                        RowPitch: drawing.pitch as u32,
                    },
                };
                d.buffer = Some((resource, footprint));
                d.number = drawing.number;
                d.inset = drawing.inset;
            }
            if number != d.number && d.asked != number {
                // Asked once a panel: the thread draws it, the present goes on.
                let content = slot.panel.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|(_, c)| c.clone());
                if let Some(content) = content {
                    d.asked = number;
                    let job = draw::Job {
                        number,
                        content,
                        output,
                        width,
                        height,
                        texel,
                        hdr: (hdr, crate::hdr::paper_white()),
                        corner_scale: corner_scale(height),
                    };
                    *LAST.lock().unwrap_or_else(|e| e.into_inner()) = Some((job.clone(), place));
                    draw::ask(place, job);
                }
            }
        }
        let (buffer, footprint) = d.buffer.as_ref()?;
        let f = footprint.Footprint;
        let inset = d.inset;
        if f.Width + inset > width || f.Height + inset > height {
            return None;
        }
        let (x, y) = match place {
            Place::Middle => super::f1::corner((width, height), (f.Width, f.Height)),
            Place::Corner => super::stats::corner((width, height), (f.Width, f.Height)),
            Place::Top => ((width - f.Width) / 2, inset),
        };
        let from = D3D12_TEXTURE_COPY_LOCATION {
            // SAFETY: a borrowed pointer the location never releases.
            pResource: unsafe { std::mem::transmute_copy(buffer) },
            Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: *footprint },
        };
        let to = D3D12_TEXTURE_COPY_LOCATION {
            // SAFETY: as above.
            pResource: unsafe { std::mem::transmute_copy(back) },
            Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
        };
        // SAFETY: an open list; the back buffer is a copy destination and
        // holds the footprint at (x, y); the caller keeps the buffer until
        // the list has run.
        unsafe { list.CopyTextureRegion(&to, x, y, 0, &from, None) };
        Some(buffer.clone())
    }
}
