//! The F1 menu's box (`larp_hle::settings`, which says what is in it): drawn
//! as Darner's F1 menu is, anti-aliased text in its theme's colours on a dark
//! box with the accents' gradient (pink into cyan) along the top, on the tab
//! and the button picked, on a switch that is on and behind the row picked.
//! The tabs of the pages under the title, the list of the page's settings
//! (nine at once, a scroll bar past them), the actions as buttons under the
//! list, what the row picked is and does beside it, and a note at the foot.
//! Scaled by the picture's height (95% to 275%; `LARP_UI_PCT`, 50 or more,
//! sets the scale) and copied into the middle of the picture as the layer's
//! other panels are ([`super`]).
//!
//! The mouse works it as Darner's (`larp_hle::settings`): where each part
//! was drawn is kept ([`hit`]), so a place in the window is mapped to the
//! row, button or tab drawn there, at every scale and picture size; the tab
//! under the mouse is lit ([`View::hover_tab`]) and the part a left button
//! holds is shaded ([`View::pressed`]).
//!
//! Ported from Darner's darner-gpu/src/host/menu.rs (`Layout`, `View`,
//! `render_hits`, `Hits`, `hit_test_menu_box`, the text casing).

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

pub use super::canvas::{Rgb, theme};
use super::canvas::{Canvas, Face, border, layout_scale, ui_scale};
use super::{Content, Picture, Place};

/// The rows of the list shown at once.
pub const ROWS: usize = 9;
/// The Apply button's light grey, and its white under the mouse.
const APPLY_GREY: Rgb = (190, 190, 196);
const APPLY_LIT: Rgb = (255, 255, 255);
/// A row's height in units, and the space above a row that starts a group.
pub const ROW_H: f32 = 49.0;
pub const GAP: f32 = 37.5;
/// How thick the lines between the settings are, in units.
const RULE: f32 = 2.0;

/// The scroll bar's thumb as a part of its track, for a list of `total` rows
/// whose last first row is `last`.
pub fn thumb(total: usize, last: usize) -> f32 {
    (total.saturating_sub(last) as f32 / total.max(1) as f32).clamp(0.05, 1.0)
}

/// A row of the list as it is drawn.
#[derive(Clone, Debug, PartialEq)]
pub enum Row {
    /// A setting: its name, the value shown in `colour`, a line said under
    /// its description (`detail`), whether it was changed for the next start
    /// (`changed`, a `*` after its name), whether a change applies at once
    /// (`live`), a switch for an on/off one (`toggle`), else its place among
    /// its values (`place`, from 1) and arrows.
    Setting {
        label: String,
        value: String,
        detail: Option<String>,
        colour: Rgb,
        changed: bool,
        live: bool,
        toggle: Option<bool>,
        place: Option<(usize, usize)>,
        /// Starts a group: a space and a line above it.
        gap: bool,
        /// A switch's off side and on side, each with whose value it is.
        marks: Option<(String, String)>,
        /// Greyed out and not to be pressed (its name and value drawn muted).
        locked: bool,
    },
    /// A warning in a box of its own: not picked, not clicked.
    Warning { text: String },
    /// A line that does something when picked: an action of the settings
    /// (`action`, drawn as a button under the list), a save to import, the
    /// way back.
    Line { text: String, colour: Rgb, strong: bool, action: bool },
}

/// What the box shows. Texts are in capitals, as Darner's are: the box
/// shows them in ordinary letters ([`nice`], [`sentence`]).
#[derive(Clone, Debug, PartialEq)]
pub struct View {
    pub title: String,
    /// How the box closes (right of the title).
    pub hint: String,
    /// The list's help line, in the tabs' place when there are none.
    pub help: String,
    /// A line in the first row's place (the list of saves, while it is empty).
    pub lead: Option<String>,
    /// The settings shown (at most [`ROWS`] that are not actions) and the
    /// actions.
    pub rows: Vec<Row>,
    /// Which of `rows` is picked.
    pub picked: Option<usize>,
    /// What the row picked does.
    pub about: String,
    /// A notice in an amber box under that, shown as written; empty: none.
    pub notice: String,
    pub note: String,
    /// The tabs: their names, the one shown, and whether the tabs
    /// themselves are picked. None in the list of saves.
    pub tabs: Option<(Vec<String>, usize, bool)>,
    /// The list's first row shown, how many it has, and the last first row
    /// (a scroll bar when that is not 0).
    pub scroll: (f32, usize, usize),
    /// How far the list is shifted up from its first row's place, in rows
    /// (0 to 1: the list scrolling smoothly).
    pub shift: f32,
    /// The foot's right side: the build, then where it comes from.
    pub build: String,
    pub link: String,
    /// The tab (or the Q or E box) under the mouse, by its place in
    /// [`Hit::Tab`]: drawn lit, as a desktop tab is on hover.
    pub hover_tab: Option<usize>,
    /// What the left mouse button holds down: shaded until it is let go.
    pub pressed: Option<Hit>,
    /// An Apply button left of a setting's control: that row's place in
    /// [`View::rows`], and whether the mouse is on the button (lit).
    pub apply: Option<(usize, bool)>,
}

/// A part of the box the mouse can be on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    /// A row of [`View::rows`] (in the list, or a button under it), by its
    /// place there; `back`: on a setting's left arrow, which steps it back.
    Row { row: usize, back: bool },
    /// The Q box, the E box or a tab, by its place among them (Q 0, E 1,
    /// then the tabs from 2), and the tab it turns to.
    Tab { place: usize, to: usize },
    /// The scroll bar's track: how far down it the mouse is (0 to 1000).
    Bar { at: u32 },
    /// The Apply button ([`View::apply`]).
    Apply,
    /// A corner of the box, held to resize it ([`grab_corner`]): `right`
    /// and `bottom` say which.
    Corner { right: bool, bottom: bool },
    /// Anywhere else on the box: where it is held to be moved ([`grab`]).
    Box,
}

/// Where the parts of a drawn box are, in pixels from its upper left corner.
#[derive(Clone, Debug, Default, PartialEq)]
struct Hits {
    /// A row of the view (its place in [`View::rows`]), its rectangle, and
    /// the stretch of it (left and right) that steps a setting back.
    rows: Vec<(usize, [u32; 4], Option<(u32, u32)>)>,
    /// The Q and E boxes, then the tabs: the tab each turns to, and its
    /// rectangle.
    tabs: Vec<(usize, [u32; 4])>,
    /// The scroll bar's track, when there is one.
    bar: Option<[u32; 4]>,
    /// The Apply button, when it shows.
    apply: Option<[u32; 4]>,
}

impl Hits {
    fn at(&self, (x, y): (u32, u32)) -> Option<Hit> {
        let inside = |r: &[u32; 4]| x >= r[0] && x < r[2] && y >= r[1] && y < r[3];
        if let Some(place) = self.tabs.iter().position(|(_, r)| inside(r)) {
            return Some(Hit::Tab { place, to: self.tabs[place].0 });
        }
        if let Some(bar) = self.bar.filter(|r| inside(r)) {
            return Some(Hit::Bar { at: ((y - bar[1]) as f32 * 1000.0 / (bar[3] - bar[1]).max(1) as f32).clamp(0.0, 1000.0) as u32 });
        }
        if self.apply.is_some_and(|r| inside(&r)) {
            return Some(Hit::Apply);
        }
        let (row, _, back) = self.rows.iter().find(|(_, r, _)| inside(r))?;
        Some(Hit::Row { row: *row, back: back.is_some_and(|(l, r)| x >= l && x < r) })
    }

    fn rect(&self, hit: Hit) -> Option<[u32; 4]> {
        match hit {
            Hit::Row { row, .. } => self.rows.iter().find(|(i, ..)| *i == row).map(|(_, r, _)| *r),
            Hit::Tab { place, .. } => self.tabs.get(place).map(|(_, r)| *r),
            Hit::Bar { .. } => self.bar,
            Hit::Apply => self.apply,
            Hit::Corner { .. } | Hit::Box => None,
        }
    }
}

/// The box last drawn: the picture's size it was drawn for, the box's size,
/// and where its parts are. None while it is hidden.
struct Placed {
    output: (u32, u32),
    size: (u32, u32),
    hits: Hits,
}

static PLACED: Mutex<Option<Placed>> = Mutex::new(None);

/// Where the box is: how much of the room beside it and above it is to its
/// left and over it (half and half: in the middle). At first up and to the
/// left: (174, 146) on a 3840x2160 picture.
static AT: Mutex<(f32, f32)> = Mutex::new((0.104, 0.167));

/// Where on the box it was taken hold of, in the picture's pixels.
static GRABBED: Mutex<(i32, i32)> = Mutex::new((0, 0));

/// The upper left corner of a box of `size` on a picture of `output`: for the
/// copy into the picture, the menu's window and the mouse alike.
pub(super) fn corner(output: (u32, u32), size: (u32, u32)) -> (u32, u32) {
    // While a corner is held the opposite one stays where it is, whatever
    // size the box is drawn at by then: it does not jump about.
    if resizing() {
        let (right, bottom, ax, ay) = *RESIZING.lock().unwrap_or_else(|e| e.into_inner());
        let from = |anchor: u32, before: bool, part: u32, whole: u32| {
            (if before { anchor } else { anchor.saturating_sub(part) }).min(whole.saturating_sub(part))
        };
        return (from(ax, right, size.0, output.0), from(ay, bottom, size.1, output.1));
    }
    let (x, y) = *AT.lock().unwrap_or_else(|e| e.into_inner());
    let along = |room: u32, part: f32| (room as f32 * part).round() as u32;
    (along(output.0.saturating_sub(size.0), x), along(output.1.saturating_sub(size.1), y))
}

/// The part of the box at `client`, a place in the window's client area and
/// that area's size (`super::cursor_client`): mapped onto the picture the
/// box was last drawn on, then into the box ([`corner`]), as that drawing
/// laid out its parts.
pub fn hit(client: (i32, i32, i32, i32)) -> Option<Hit> {
    let placed = PLACED.lock().unwrap_or_else(|e| e.into_inner());
    let p = placed.as_ref()?;
    let (x, y) = super::client_to_output(client, p.output)?;
    let (w, h) = p.size;
    if w > p.output.0 || h > p.output.1 {
        return None;
    }
    let (left, top) = corner(p.output, p.size);
    if x < left || y < top || x >= left + w || y >= top + h {
        return None;
    }
    let (x, y) = (x - left, y - top);
    // The corners' reach, in the box's own measure.
    let reach = (w as f32 * CORNER / BOX_W).round() as u32;
    if (x < reach || x + reach >= w) && (y < reach || y + reach >= h) {
        return Some(Hit::Corner { right: x >= w / 2, bottom: y >= h / 2 });
    }
    Some(p.hits.at((x, y)).unwrap_or(Hit::Box))
}

/// Takes hold of the box at `client` if it has nothing to click there; true
/// if it did. [`drag`] then moves it.
pub fn grab(client: (i32, i32, i32, i32)) -> bool {
    if hit(client) != Some(Hit::Box) {
        return false;
    }
    let placed = PLACED.lock().unwrap_or_else(|e| e.into_inner());
    let Some(p) = placed.as_ref() else { return false };
    let Some((x, y)) = super::client_to_output(client, p.output) else { return false };
    let (left, top) = corner(p.output, p.size);
    *GRABBED.lock().unwrap_or_else(|e| e.into_inner()) = (x as i32 - left as i32, y as i32 - top as i32);
    true
}

/// Moves the box held so that the place it is held at is under `client`,
/// kept whole on the picture.
pub fn drag(client: (i32, i32, i32, i32)) {
    let placed = PLACED.lock().unwrap_or_else(|e| e.into_inner());
    let Some(p) = placed.as_ref() else { return };
    let Some((x, y)) = super::client_to_output(client, p.output) else { return };
    let (gx, gy) = *GRABBED.lock().unwrap_or_else(|e| e.into_inner());
    let part = |to: i32, room: u32| if room == 0 { 0.5 } else { (to as f32 / room as f32).clamp(0.0, 1.0) };
    *AT.lock().unwrap_or_else(|e| e.into_inner()) =
        (part(x as i32 - gx, p.output.0.saturating_sub(p.size.0)), part(y as i32 - gy, p.output.1.saturating_sub(p.size.1)));
}

/// The corner held: which it is, and the opposite one's place on the picture,
/// which stays where it is while the box is resized.
static RESIZING: Mutex<(bool, bool, u32, u32)> = Mutex::new((true, true, 0, 0));

/// The player's size of the box as a multiple of the picture's own.
/// At first 2168 x 1286 on a 3840x2160 picture.
static SIZE: Mutex<f32> = Mutex::new(0.919);

/// The scales a box can be resized between, in percent.
const SMALLEST_PCT: u32 = 73;
const LARGEST_PCT: u32 = 400;

/// A corner is held.
static HELD: AtomicBool = AtomicBool::new(false);

/// A corner of the box is held, to resize it.
pub(super) fn resizing() -> bool {
    HELD.load(Ordering::Acquire)
}

/// Lets go of the corner held, if one is: the box stays where it is.
pub fn release_corner() {
    if !resizing() {
        return;
    }
    // The size let go at is made a whole percent, which the box is drawn at.
    let lines = PLACED.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|p| p.output.1);
    if let Some(lines) = lines {
        let own = ui_scale(lines).max(1) as f32;
        {
            let mut size = SIZE.lock().unwrap_or_else(|e| e.into_inner());
            *size = (own * *size).round() / own;
        }
        held_size(lines);
    }
    let placed = PLACED.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(p) = placed.as_ref() {
        let (left, top) = corner(p.output, p.size);
        let part = |to: u32, room: u32| if room == 0 { 0.5 } else { (to as f32 / room as f32).clamp(0.0, 1.0) };
        *AT.lock().unwrap_or_else(|e| e.into_inner()) =
            (part(left, p.output.0.saturating_sub(p.size.0)), part(top, p.output.1.saturating_sub(p.size.1)));
    }
    HELD.store(false, Ordering::Release);
}

/// Takes hold of a corner of the box at `client`; true if there is one there.
/// The menu's window then sizes the box as the mouse moves (or [`resize`],
/// where the box is drawn in the picture) until [`release_corner`].
pub fn grab_corner(client: (i32, i32, i32, i32)) -> bool {
    let Some(Hit::Corner { right, bottom }) = hit(client) else { return false };
    let placed = PLACED.lock().unwrap_or_else(|e| e.into_inner());
    let Some(p) = placed.as_ref() else { return false };
    let (left, top) = corner(p.output, p.size);
    let anchor = (if right { left } else { left + p.size.0 }, if bottom { top } else { top + p.size.1 });
    *RESIZING.lock().unwrap_or_else(|e| e.into_inner()) = (right, bottom, anchor.0, anchor.1);
    HELD.store(true, Ordering::Release);
    true
}

/// The scale in percent that puts the corner held nearest to `to` pixels
/// from the opposite one, for a box that has `room` pixels to grow into.
fn resized(to: (f32, f32), room: (u32, u32)) -> f32 {
    // Not a whole percent: a percent is some ten pixels of the box's width,
    // and the box held would grow in steps.
    let pct = |k: f32| (k * 117.0).max(0.0);
    let wanted = pct((to.0 / BOX_W).max(to.1 / BOX_H));
    let fits = pct((room.0 as f32 / BOX_W).min(room.1 as f32 / BOX_H));
    wanted.min(fits).clamp(SMALLEST_PCT as f32, LARGEST_PCT as f32)
}

/// The box's size in pixels on a picture `height` lines high at the player's
/// size: what it is stretched to while a corner is held (`super::above`),
/// kept as its size for the mouse and for [`corner`].
pub(super) fn held_size(height: u32) -> (u32, u32) {
    let size = *SIZE.lock().unwrap_or_else(|e| e.into_inner());
    let k = (ui_scale(height) as f32 * size).clamp(SMALLEST_PCT as f32, LARGEST_PCT as f32) / 117.0;
    let held = ((BOX_W * k).round() as u32, (BOX_H * k).round() as u32);
    if let Some(p) = PLACED.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        p.size = held;
    }
    held
}

/// [`resize_to`] where the box is drawn in the picture: true if it is to be
/// shown again. The menu's window does its own sizing, at its own pace,
/// which is not held to the title's frame rate.
pub fn resize(client: (i32, i32, i32, i32)) -> bool {
    !super::above::showing() && resize_to(client)
}

/// Sizes the box for the corner held being at `client`: it is drawn again at
/// that scale (sharp at every size, nothing is stretched), the opposite
/// corner staying put ([`corner`]). True if the size changed.
pub(super) fn resize_to(client: (i32, i32, i32, i32)) -> bool {
    if !resizing() {
        return false;
    }
    let placed = PLACED.lock().unwrap_or_else(|e| e.into_inner());
    let Some(p) = placed.as_ref() else { return false };
    let Some((x, y)) = super::client_to_output(client, p.output) else { return false };
    let (right, bottom, ax, ay) = *RESIZING.lock().unwrap_or_else(|e| e.into_inner());
    let to = (
        if right { x.saturating_sub(ax) } else { ax.saturating_sub(x) } as f32,
        if bottom { y.saturating_sub(ay) } else { ay.saturating_sub(y) } as f32,
    );
    let room = (
        if right { p.output.0.saturating_sub(ax) } else { ax },
        if bottom { p.output.1.saturating_sub(ay) } else { ay },
    );
    let pct = resized(to, room);
    let own = ui_scale(p.output.1).max(1);
    let size = pct / own as f32;
    let mut held = SIZE.lock().unwrap_or_else(|e| e.into_inner());
    // Less than a pixel of the box's width: not another size.
    if (*held - size).abs() * (own as f32) * BOX_W / 117.0 < 1.0 {
        return false;
    }
    *held = size;
    true
}

/// How far down the scroll bar's track the mouse is (0 to 1, clamped), wherever it is
/// sideways: for dragging the bar's thumb beyond the track. None while there is no bar.
pub fn bar_at(client: (i32, i32, i32, i32)) -> Option<f32> {
    let placed = PLACED.lock().unwrap_or_else(|e| e.into_inner());
    let p = placed.as_ref()?;
    let bar = p.hits.bar?;
    let (_, y) = super::client_to_output(client, p.output)?;
    let top = corner(p.output, p.size).1;
    let y = y.saturating_sub(top) as f32;
    Some(((y - bar[1] as f32) / (bar[3] - bar[1]).max(1) as f32).clamp(0.0, 1.0))
}

/// Shows `view` in the middle of the picture from the next present on.
pub fn show(view: View) {
    // The menu moves at the pace of the frames shown: while it is open the
    // frame clock goes at least as fast as a 120 Hz screen.
    crate::frame::menu_open(true);
    super::put(Place::Middle, Content::Menu(Box::new(view)));
}

/// Hides the box from the next present on.
pub fn hide() {
    release_corner();
    crate::frame::menu_open(false);
    super::take_away(Place::Middle);
    *PLACED.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// The box in units (a pixel at 1080 lines): its size, the list (its left
/// and right, the first row's top, a row's height), the buttons under it,
/// and the description beside it.
const BOX_W: f32 = 1180.0;
const BOX_H: f32 = 700.0;
const LIST_LEFT: f32 = 24.0;
const LIST_RIGHT: f32 = 760.0;
const LIST_TOP: f32 = 136.0;
const BUTTONS_TOP: f32 = 592.0;
const BUTTON_H: f32 = 36.0;
const ABOUT_LEFT: f32 = 800.0;
/// How far from a corner of the box the mouse takes hold of it.
const CORNER: f32 = 22.0;
/// The Apply button's width, and its space to the control.
const APPLY_W: f32 = 84.0;
const APPLY_GAP: f32 = 12.0;
/// From where a name starts to where its control does: 750 pixels of a
/// 3840 x 2160 picture, in units (a pixel at 1080 lines).
const CONTROL_GAP: f32 = 375.0;

/// Pixels a unit at `pct` percent: 1 at 1080 lines.
fn unit(pct: u32) -> f32 {
    layout_scale(pct) as f32 / 117.0
}

thread_local! {
    /// The canvas of the last box drawn, for the next of its size: a new one
    /// is megabytes of fresh pages and its fonts made again, each redraw. The
    /// ground is drawn over all of it first.
    static SPARE: std::cell::RefCell<Option<Canvas>> = const { std::cell::RefCell::new(None) };
}

/// The box's picture for an output `width` x `height`: at the scale for its
/// height times the player's size ([`resize`]), smaller where the box would
/// not fit; none if it does not fit at
/// half size.
pub(super) fn picture(view: &View, width: u32, height: u32) -> Option<Picture> {
    let size = *SIZE.lock().unwrap_or_else(|e| e.into_inner());
    let mut pct = ((ui_scale(height) as f32 * size).round() as u32).min(LARGEST_PCT);
    loop {
        let k = unit(pct);
        if (BOX_W * k).round() as u32 <= width && (BOX_H * k).round() as u32 <= height {
            break;
        }
        if pct <= 50 {
            return None;
        }
        pct -= 5;
    }
    let (mut c, hits) = render(view, pct)?;
    if let Some([x0, y0, x1, y1]) = view.pressed.and_then(|held| hits.rect(held)) {
        // The control held, tinted with the box's ground, its colour still seen.
        c.shade((x0 as f32, y0 as f32, x1 as f32, y1 as f32), theme::BG, theme::BG, 0.25, 0.25);
    }
    let picture = c.picture();
    SPARE.with(|spare| *spare.borrow_mut() = Some(c));
    *PLACED.lock().unwrap_or_else(|e| e.into_inner()) =
        Some(Placed { output: (width, height), size: (picture.width, picture.height), hits });
    Some(picture)
}

/// Words kept in capitals when a text is shown in ordinary letters.
const CAPITALS: &[&str] = &[
    "DLSS", "DLAA", "NIS", "FPS", "GPU", "CPU", "RAM", "VRAM", "RTX", "MFG", "FSR", "HUD", "KB", "MB", "GB", "PC", "UI",
    "NVIDIA", "AMD", "IME", "ESC", "HDR", "BVH", "SSR", "LB", "RB", "LT", "RT", "LS", "RS", "LARP", "CNF", "NOT", "II", "TAA",
    "PS", "WASD", "ZIP", "USB", "EV",
];

/// `text` (in capitals) in ordinary letters: each word with a capital first
/// (`title`) or only a sentence's first (else). The names in [`CAPITALS`], a
/// letter before a digit (F1, L3) and a single letter stay as they are; a
/// letter after a digit (2X, 2560X1440) is made small, but not the K of 4K.
fn cased(text: &str, title: bool) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut start_of_sentence = true;
    let mut i = 0;
    while i < chars.len() {
        if !chars[i].is_ascii_alphabetic() {
            if (chars[i] == '.' || chars[i] == ':') && !chars.get(i + 1).is_some_and(char::is_ascii_alphanumeric) {
                start_of_sentence = true;
            } else if chars[i].is_ascii_digit() {
                start_of_sentence = false;
            }
            out.push(chars[i]);
            i += 1;
            continue;
        }
        let begin = i;
        while i < chars.len() && chars[i].is_ascii_alphabetic() {
            i += 1;
        }
        let word: String = chars[begin..i].iter().collect();
        let after_digit = begin > 0 && chars[begin - 1].is_ascii_digit();
        let before_digit = chars.get(i).is_some_and(char::is_ascii_digit);
        let upper = word.to_ascii_uppercase();
        // A name (bindings.ini), or the end of a word after an apostrophe (DON'T).
        let in_a_name = begin > 0 && matches!(chars[begin - 1], '.' | '\'');
        // A variable's name (LARP_HDR_PAPER_WHITE) stays as it is written.
        let in_a_variable = (begin > 0 && chars[begin - 1] == '_') || chars.get(i) == Some(&'_');
        let shown = if in_a_variable {
            word
        } else if in_a_name {
            word.to_ascii_lowercase()
        } else if after_digit {
            if matches!(upper.as_str(), "K" | "GB" | "MB" | "KB") { upper } else { word.to_ascii_lowercase() }
        } else if before_digit || CAPITALS.contains(&upper.as_str()) || (word.len() == 1 && (title || upper != "A")) {
            upper
        } else if title || start_of_sentence {
            let mut w = word.to_ascii_lowercase();
            w[..1].make_ascii_uppercase();
            w
        } else {
            word.to_ascii_lowercase()
        };
        out.push_str(&shown);
        start_of_sentence = false;
    }
    out
}

fn nice(text: &str) -> String {
    cased(text, true)
}

fn sentence(text: &str) -> String {
    // The consoles' names keep their capitals.
    cased(text, false)
        .replace("PS5 pro", "PS5 Pro")
        .replace("xbox", "Xbox")
        .replace("series X", "Series X")
        .replace("series S", "Series S")
}

/// An action's name on its button: without what it says in brackets (the
/// description beside the list says that while it is picked).
fn button_name(text: &str) -> &str {
    text.find(" (").map_or(text, |at| &text[..at])
}

/// `text` broken into lines at most `room` pixels wide in `face`.
fn wrapped(c: &mut Canvas, text: &str, face: Face, room: i32) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        let tried = if line.is_empty() { word.to_owned() } else { format!("{line} {word}") };
        if !line.is_empty() && c.text_width(&tried, face) > room {
            lines.push(std::mem::replace(&mut line, word.to_owned()));
        } else {
            line = tried;
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

/// The words of a description, each with whether it is part of a sentence
/// that names a conflict ("Conflicts with ..." to its full stop).
fn marked(about: &str) -> Vec<(&str, bool)> {
    let words: Vec<&str> = about.split_whitespace().collect();
    let mut conflict = false;
    words
        .iter()
        .enumerate()
        .map(|(i, &word)| {
            conflict |= word == "Conflicts" && words.get(i + 1) == Some(&"with");
            let part = (word, conflict);
            conflict &= !word.ends_with('.');
            part
        })
        .collect()
}

/// The box's picture, `view` drawn at `pct` percent, and where its parts are.
fn render(view: &View, pct: u32) -> Option<(Canvas, Hits)> {
    let k = unit(pct);
    let (width, height) = ((BOX_W * k).round() as u32, (BOX_H * k).round() as u32);
    let spare = SPARE.with(|spare| spare.borrow_mut().take());
    let mut c = match spare.filter(|c| (c.width, c.height) == (width, height)) {
        Some(c) => c,
        None => Canvas::new(width, height)?,
    };
    let mut hits = Hits::default();
    let p = |v: f32| v * k;
    let rect = |x0: f32, y0: f32, x1: f32, y1: f32| {
        [p(x0).round().max(0.0) as u32, p(y0).round().max(0.0) as u32, p(x1).round() as u32, p(y1).round() as u32]
    };
    let px = |v: f32| (v * k).round() as i32;
    let font = |size: f32, bold: bool| Face::ui(((size * k).round() as u32).max(8), bold);
    let edge = |size: f32| Face::edge(((size * k).round() as u32).max(8));
    let (w, h) = (BOX_W, BOX_H);
    let hair = p(1.0).max(1.0);

    // The ground: black to dark grey to the right, a white frame and bar on top.
    c.shade((0.0, 0.0, p(w), p(h)), theme::BG, theme::ROW_HI, 1.0, 1.0);
    c.stroke_border(border(pct), height, theme::BORDER);
    c.shade((0.0, 0.0, p(w), p(4.0)), theme::BORDER, theme::BORDER, 1.0, 1.0);

    // The title, and how the box closes.
    c.text_mid(px(36.0), px(44.0), &nice(&view.title), edge(44.0), theme::TEXT, false);
    c.text_mid(px(w - 36.0), px(44.0), &sentence(&view.hint), edge(19.0), theme::MUTED, true);

    // The tabs, or the list's help line.
    let (tab_top, tab_bottom) = (78.0, 112.0);
    let tab_mid = px((tab_top + tab_bottom) / 2.0);
    match &view.tabs {
        Some((names, tab, focused)) if !names.is_empty() => {
            let (tab, n) = (*tab, names.len());
            let small = edge(17.0);
            for (box_at, (x0, key, to)) in [(30.0, "Q", (tab + n - 1) % n), (w - 60.0, "E", (tab + 1) % n)].into_iter().enumerate() {
                let fill = if view.hover_tab == Some(box_at) { theme::TEXT } else { theme::LABEL };
                c.round_rect((p(x0), p(tab_top + 6.0), p(x0 + 30.0), p(tab_bottom - 6.0)), p(5.0), fill, fill, 0.9, None);
                let kw = c.text_size(key, small).0;
                c.text_mid(px(x0 + 15.0) - kw / 2, tab_mid, key, small, theme::BG, false);
                hits.tabs.push((to, rect(x0, tab_top, x0 + 30.0, tab_bottom)));
            }
            let (first, last) = (70.0, w - 70.0);
            // Wider tabs for longer names.
            let weight = |name: &String| name.chars().count() as f32 + 4.0;
            let total: f32 = names.iter().map(weight).sum();
            let face = edge(20.0);
            for (i, name) in names.iter().enumerate() {
                let before: f32 = names[..i].iter().map(weight).sum();
                let (x0, x1) = (first + (last - first) * before / total, first + (last - first) * (before + weight(name)) / total);
                let each = x1 - x0;
                let name = nice(name);
                let name = c.fitted(&name, face, px(each - 8.0)).to_owned();
                let tw = c.text_size(&name, face).0;
                let centre = px((x0 + x1) / 2.0) - tw / 2;
                if i == tab {
                    c.round_rect((p(x0 + 2.0), p(tab_top), p(x1 - 2.0), p(tab_bottom)), p(7.0), theme::PINK, theme::CYAN, 1.0, None);
                    if *focused {
                        c.round_rect(
                            (p(x0 - 1.0), p(tab_top - 3.0), p(x1 + 1.0), p(tab_bottom + 3.0)),
                            p(9.0),
                            theme::TEXT,
                            theme::TEXT,
                            1.0,
                            Some(p(2.0)),
                        );
                    }
                    c.text_mid(centre, tab_mid, &name, face, theme::BG, false);
                } else {
                    // Under the mouse: a soft pill inside the dividers, and the name lit.
                    let lit = view.hover_tab == Some(2 + i);
                    if lit {
                        c.round_rect((p(x0 + 8.0), p(tab_top + 5.0), p(x1 - 8.0), p(tab_bottom - 5.0)), p(6.0), theme::MUTED, theme::MUTED, 0.3, None);
                    }
                    c.text_mid(centre, tab_mid, &name, face, if lit { theme::TEXT } else { theme::LABEL }, false);
                    if i + 1 < n && i + 1 != tab {
                        c.shade(
                            (p(x1) - hair / 2.0, p(tab_top + 9.0), p(x1) + hair / 2.0, p(tab_bottom - 9.0)),
                            theme::MUTED,
                            theme::MUTED,
                            0.6,
                            0.6,
                        );
                    }
                }
                hits.tabs.push((i, rect(x0, tab_top, x1, tab_bottom)));
            }
        }
        _ => {
            c.text_mid(px(36.0), tab_mid, &sentence(&view.help.replace("  ", ". ")), font(15.0, false), theme::MUTED, false);
        }
    }
    c.shade((p(LIST_LEFT), p(124.0), p(w - LIST_LEFT), p(124.0) + hair), theme::BORDER, theme::BORDER, 0.8, 0.8);

    // The list.
    let row_face = |picked: bool| font(19.0, picked);
    let mut slot = usize::from(view.lead.is_some());
    if let Some(lead) = &view.lead {
        c.text_mid(px(LIST_LEFT + 16.0), px(LIST_TOP + ROW_H / 2.0), &sentence(lead), row_face(false), theme::AMBER, false);
    }
    let mut buttons = Vec::new();
    // The list scrolls under the tabs and above the buttons: nothing is drawn outside its band.
    let band = (px(LIST_TOP), px(LIST_TOP + ROWS as f32 * ROW_H));
    c.set_clip(Some(band));
    let first_gap = view.rows.iter().find_map(|r| match r {
        Row::Setting { gap, .. } => Some(if *gap { GAP } else { 0.0 }),
        _ => None,
    });
    let shifted = view.shift * (ROW_H + first_gap.unwrap_or(0.0));
    let mut extra = 0.0f32;
    for (i, row) in view.rows.iter().enumerate() {
        if let Row::Line { action: true, .. } = row {
            buttons.push(i);
            continue;
        }
        if LIST_TOP + slot as f32 * ROW_H + extra - shifted > LIST_TOP + ROWS as f32 * ROW_H {
            // Past the list's bottom: not drawn (the buttons after it are).
            continue;
        }
        let picked = view.picked == Some(i);
        let row_top = LIST_TOP + slot as f32 * ROW_H + extra - shifted;
        // A row that starts a group has a space above it, with a line.
        let gap_h = if matches!(row, Row::Setting { gap: true, .. }) { GAP } else { 0.0 };
        let top = row_top + gap_h;
        let mid_f = top + ROW_H / 2.0;
        let mid = px(mid_f);
        slot += 1;
        extra += gap_h;
        let rule = p(RULE).max(2.0);
        if gap_h > 0.0 {
            c.shade((p(LIST_LEFT), p(top - 2.0), p(LIST_RIGHT), p(top - 2.0) + rule), theme::DIVIDER, theme::DIVIDER, 1.0, 1.0);
        }
        if let Row::Warning { text } = row {
            // An amber frame over a faint amber ground.
            let (x0, y0, x1, y1) = (p(LIST_LEFT), p(top + 5.0), p(LIST_RIGHT), p(top + ROW_H - 5.0));
            c.shade((x0, y0, x1, y1), theme::AMBER, theme::AMBER, 0.12, 0.12);
            c.round_rect((x0, y0, x1, y1), 0.0, theme::AMBER, theme::AMBER, 1.0, Some(p(RULE).max(2.0)));
            let face = font(18.0, true);
            // Shown as written, so "PS5 Pro" keeps its capital.
            let said = format!("\u{26A0}  {text}");
            let said = c.fitted(&said, face, px(LIST_RIGHT - LIST_LEFT - 24.0)).to_owned();
            let tw = c.text_size(&said, face).0;
            c.text_mid(px((LIST_LEFT + LIST_RIGHT) / 2.0) - tw / 2, mid, &said, face, theme::AMBER, false);
            continue;
        }
        if picked {
            c.shade((p(LIST_LEFT), p(top + 1.0), p(LIST_RIGHT), p(top + ROW_H - 1.0)), theme::BORDER, theme::BORDER, 0.16, 0.04);
            c.shade((p(LIST_LEFT), p(top + 1.0), p(LIST_LEFT + 4.0), p(top + ROW_H - 1.0)), theme::BORDER, theme::BORDER, 1.0, 1.0);
        } else {
            c.shade((p(LIST_LEFT), p(top + ROW_H) - rule, p(LIST_RIGHT), p(top + ROW_H)), theme::DIVIDER, theme::DIVIDER, 1.0, 1.0);
        }
        let locked = matches!(row, Row::Setting { locked: true, .. });
        let ink = if locked { theme::MUTED } else if picked { theme::TEXT } else { theme::LABEL };
        let face = row_face(picked);
        let label_x = px(LIST_LEFT + 16.0);
        let right = LIST_RIGHT - 16.0;
        let mut back = None;
        // The value's control, in a column of its own 375 units (750 pixels at
        // 2160 lines) right of where the names start.
        let (cx0, cx1) = (LIST_LEFT + 16.0 + CONTROL_GAP, right);
        let (t0, t1) = (mid_f - 14.0, mid_f + 14.0);
        let outline = if picked { theme::BORDER } else { theme::DIVIDER };
        let value_left = match row {
            Row::Setting { colour: _, toggle: Some(on), marks, .. } => {
                // OFF and ON side by side, the one that holds filled.
                let mut small = font(if marks.is_some() { 13.0 } else { 17.0 }, true);
                let (off, on_said) = match marks {
                    Some((off, on)) => (format!("Off {}", nice(off)).trim_end().to_owned(), format!("On {}", nice(on)).trim_end().to_owned()),
                    None => ("Off".to_owned(), "On".to_owned()),
                };
                // Halves, unless a text is too long for its half: then each side as
                // wide as its text needs, in a smaller face if both do not fit.
                let wide = |c: &mut Canvas, face| (c.text_size(&off, face).0, c.text_size(&on_said, face).0);
                let room = px(cx1 - cx0 - 16.0);
                for size in [12.0, 11.0] {
                    let (a, b) = wide(&mut c, small);
                    if a + b <= room {
                        break;
                    }
                    small = font(size, true);
                }
                let (a, b) = wide(&mut c, small);
                let half = px((cx1 - cx0) / 2.0 - 8.0);
                let part = if a <= half && b <= half {
                    0.5
                } else {
                    let spare = (px(cx1 - cx0) - a - b) as f32 / 2.0;
                    ((a as f32 + spare) / px(cx1 - cx0).max(1) as f32).clamp(0.15, 0.85)
                };
                let xm = cx0 + (cx1 - cx0) * part;
                let (lit, dark) = if *on { ((xm, cx1), (cx0, xm)) } else { ((cx0, xm), (xm, cx1)) };
                c.shade((p(dark.0), p(t0), p(dark.1), p(t1)), theme::BG, theme::BG, 0.5, 0.5);
                c.shade((p(lit.0), p(t0), p(lit.1), p(t1)), theme::PINK, theme::CYAN, 1.0, 1.0);
                c.round_rect((p(cx0), p(t0), p(cx1), p(t1)), 0.0, outline, outline, 1.0, Some(p(1.5)));
                for (name, (a, b), is_lit) in [(off, if *on { dark } else { lit }, !*on), (on_said, if *on { lit } else { dark }, *on)] {
                    let name = c.fitted(&name, small, px(b - a - 4.0)).to_owned();
                    let tw = c.text_size(&name, small).0;
                    let col = if is_lit { theme::BG } else { theme::MUTED };
                    c.text_mid(px((a + b) / 2.0) - tw / 2, mid, &name, small, col, false);
                }
                px(cx0)
            }
            Row::Setting { value, colour, place, .. } => {
                c.round_rect((p(cx0), p(t0), p(cx1), p(t1)), 0.0, outline, outline, 1.0, Some(p(1.5)));
                c.text_mid(px(cx0 + 10.0), mid, "<", face, *colour, false);
                c.text_mid(px(cx1 - 10.0), mid, ">", face, *colour, true);
                back = Some((p(cx0) as u32, p(cx0 + 40.0) as u32));
                let shown = nice(value);
                // A smaller face for a value too long for the control.
                let room = px(cx1 - cx0 - 52.0);
                let mut face = face;
                for size in [17.0, 16.0, 15.0, 14.0, 13.0] {
                    if c.text_size(&shown, face).0 <= room {
                        break;
                    }
                    face = font(size, picked);
                }
                let shown = c.fitted(&shown, face, room).to_owned();
                let tw = c.text_size(&shown, face).0;
                c.text_mid(px((cx0 + cx1) / 2.0) - tw / 2, mid - px(2.0), &shown, face, *colour, false);
                // Where the value stands among the values: a tick each.
                if let Some((at, of)) = place.filter(|(_, of)| (2..=10).contains(of)) {
                    let (tick, space) = (10.0, 4.0);
                    let span = of as f32 * tick + (of as f32 - 1.0) * space;
                    let mut x = (cx0 + cx1) / 2.0 - span / 2.0;
                    for n in 1..=of {
                        let col = if n == at { theme::TEXT } else { theme::DIVIDER };
                        c.shade((p(x), p(t1 - 6.0), p(x + tick), p(t1 - 4.0)), col, col, 1.0, 1.0);
                        x += tick + space;
                    }
                }
                px(cx0)
            }
            Row::Line { .. } | Row::Warning { .. } => px(right),
        };
        let apply = view.apply.filter(|&(at, _)| at == i);
        let value_left = match apply {
            Some((_, lit)) => {
                let (x1, x0) = (cx0 - APPLY_GAP, cx0 - APPLY_GAP - APPLY_W);
                if lit {
                    // The glow around it: rings that fade outward.
                    for (out, strength) in [(7.0, 0.07), (5.0, 0.12), (3.0, 0.22), (1.5, 0.45)] {
                        c.round_rect((p(x0 - out), p(t0 - out), p(x1 + out), p(t1 + out)), p(5.0 + out), APPLY_LIT, APPLY_LIT, strength, None);
                    }
                }
                let fill = if lit { APPLY_LIT } else { APPLY_GREY };
                c.round_rect((p(x0), p(t0), p(x1), p(t1)), p(5.0), fill, fill, 1.0, None);
                let small = font(16.0, true);
                let tw = c.text_size("Apply", small).0;
                c.text_mid(px((x0 + x1) / 2.0) - tw / 2, mid, "Apply", small, theme::BG, false);
                if t0 >= LIST_TOP && t1 <= LIST_TOP + ROWS as f32 * ROW_H {
                    hits.apply = Some(rect(x0, t0, x1, t1));
                }
                px(x0)
            }
            None => value_left,
        };
        let room = value_left - px(16.0) - label_x;
        match row {
            Row::Setting { label, changed, .. } => {
                let name = if *changed { format!("{} *", nice(label)) } else { nice(label) };
                let name = c.fitted(&name, face, room).to_owned();
                c.text_mid(label_x, mid, &name, face, ink, false);
            }
            Row::Line { text, colour, strong, .. } => {
                let face = font(19.0, *strong || picked);
                let shown = c.fitted(text, face, room).to_owned();
                c.text_mid(label_x, mid, &shown, face, *colour, false);
            }
            Row::Warning { .. } => {}
        }
        let (hit_top, hit_bottom) = (top.max(LIST_TOP), (top + ROW_H).min(LIST_TOP + ROWS as f32 * ROW_H));
        if hit_bottom > hit_top {
            hits.rows.push((i, rect(LIST_LEFT, hit_top, LIST_RIGHT, hit_bottom), back));
        }
    }
    c.set_clip(None);
    // A scroll bar when not every row fits.
    let (first, total, last) = view.scroll;
    let first = first + view.shift;
    if last > 0 {
        let (top, tall) = (LIST_TOP, ROWS as f32 * ROW_H);
        c.round_rect((p(LIST_RIGHT + 6.0), p(top), p(LIST_RIGHT + 9.0), p(top + tall)), p(1.5), theme::DIVIDER, theme::DIVIDER, 1.0, None);
        // The thumb stays on the track: at its foot when the last row shows.
        let part = tall * thumb(total, last);
        let at = top + (tall - part) * (first / last as f32).clamp(0.0, 1.0);
        hits.bar = Some(rect(LIST_RIGHT + 2.0, top, LIST_RIGHT + 22.0, top + tall));
        c.round_rect((p(LIST_RIGHT + 5.0), p(at), p(LIST_RIGHT + 10.0), p(at + part)), p(2.5), theme::PINK, theme::CYAN, 1.0, None);
    }

    // The actions, as buttons under the list (a second line if they do not fit in one).
    let face = font(15.0, true);
    let (mut x, mut y) = (LIST_LEFT + 8.0, BUTTONS_TOP);
    for &i in &buttons {
        let Row::Line { text, colour, .. } = &view.rows[i] else { continue };
        let shown = nice(button_name(text));
        let bw = c.text_size(&shown, face).0 as f32 / k + 32.0;
        if x + bw > w - LIST_LEFT && x > LIST_LEFT + 8.0 {
            (x, y) = (LIST_LEFT + 8.0, y + BUTTON_H + 10.0);
        }
        let (x0, x1, y0, y1) = (x, x + bw, y, y + BUTTON_H);
        let mid = px(y + BUTTON_H / 2.0);
        if view.picked == Some(i) {
            c.round_rect((p(x0), p(y0), p(x1), p(y1)), p(BUTTON_H / 2.0), theme::PINK, theme::CYAN, 1.0, None);
            c.text_mid(px(x0 + 16.0), mid, &shown, face, theme::BG, false);
        } else {
            c.round_rect((p(x0), p(y0), p(x1), p(y1)), p(BUTTON_H / 2.0), theme::BORDER, theme::BORDER, 1.0, Some(p(1.5)));
            c.text_mid(px(x0 + 16.0), mid, &shown, face, *colour, false);
        }
        hits.rows.push((i, rect(x0, y0, x1, y1), None));
        x = x1 + 10.0;
    }

    // Beside the list: what the row picked is and does.
    let picked = view.picked.and_then(|i| view.rows.get(i));
    let (heading, now, live) = match picked {
        None if view.tabs.as_ref().is_some_and(|t| t.2) => (sentence("PAGES: Q AND E, OR LEFT AND RIGHT"), None, None),
        Some(Row::Setting { label, value, live, .. }) => (nice(label), Some(value.clone()), Some(*live)),
        Some(Row::Line { text, .. } | Row::Warning { text }) => (sentence(text), None, None),
        None => (nice(&view.title), None, None),
    };
    let right = px(w - 36.0);
    let left = px(ABOUT_LEFT);
    let head = font(23.0, true);
    let mut top = px(140.0);
    for line in wrapped(&mut c, &heading, head, right - left) {
        let lh = c.text_size(&line, head).1;
        c.text_mid(left, top + lh / 2, &line, head, theme::TEXT, false);
        top += lh + px(6.0);
    }
    top += px(8.0);
    c.shade((left as f32, top as f32, right as f32, top as f32 + hair), theme::BORDER, theme::BORDER, 0.9, 0.9);
    top += px(14.0);
    // The largest face in which the description and what is said under it end
    // above the foot of the box.
    let about = sentence(&view.about);
    let under: Vec<String> = match (picked, &now) {
        (Some(Row::Setting { detail: Some(detail), .. }), _) => vec![sentence(detail)],
        (_, Some(now)) => vec![format!("{} {}", sentence("NOW:"), nice(now))],
        _ => Vec::new(),
    };
    let mut size = 17.0;
    let (body, gap) = loop {
        let (body, gap) = (font(size, false), px(size * 9.0 / 17.0));
        let lh = c.text_size("Ag", body).1;
        let lines = wrapped(&mut c, &about, body, right - left).len() as i32
            + under.iter().map(|said| wrapped(&mut c, said, body, right - left).len() as i32).sum::<i32>()
            + i32::from(live.is_some());
        let notice = if view.notice.is_empty() { 0 } else { px(110.0) };
        if size <= 12.0 || top + lines * (lh + gap) + px(12.0) + notice <= px(632.0) {
            break (body, gap);
        }
        size -= 1.0;
    };
    let mut words = marked(&about).into_iter();
    for line in wrapped(&mut c, &about, body, right - left) {
        let lh = c.text_size(&line, body).1;
        // The line in runs of one colour.
        let mut runs: Vec<(String, bool)> = Vec::new();
        for (word, conflict) in words.by_ref().take(line.split_whitespace().count()) {
            match runs.last_mut() {
                Some((run, same)) if *same == conflict => {
                    run.push(' ');
                    run.push_str(word);
                }
                _ => runs.push((word.to_owned(), conflict)),
            }
        }
        let mut before = String::new();
        for (run, conflict) in runs {
            let x = left + if before.is_empty() { 0 } else { c.text_width(&before, body) };
            c.text_mid(x, top + lh / 2, &run, body, if conflict { theme::ORANGE } else { theme::LABEL }, false);
            before.push_str(&run);
            before.push(' ');
        }
        top += lh + gap;
    }
    top += px(12.0);
    if let Some(live) = live {
        let (said, colour) = if live {
            (sentence("APPLIES AT ONCE"), theme::MINT)
        } else {
            (sentence("APPLIES AT THE NEXT START"), theme::AMBER)
        };
        let lh = c.text_size(&said, body).1;
        c.text_mid(left, top + lh / 2, &said, body, colour, false);
        top += lh + px(4.0);
    }
    if let Some(Row::Setting { detail: Some(detail), .. }) = picked {
        for line in wrapped(&mut c, &sentence(detail), body, right - left) {
            let lh = c.text_size(&line, body).1;
            c.text_mid(left, top + lh / 2, &line, body, theme::CYAN, false);
            top += lh + gap;
        }
    } else if let Some(now) = now {
        let said = format!("{} {}", sentence("NOW:"), nice(&now));
        for line in wrapped(&mut c, &said, body, right - left) {
            let lh = c.text_size(&line, body).1;
            c.text_mid(left, top + lh / 2, &line, body, theme::CYAN, false);
            top += lh + gap;
        }
    }

    if !view.notice.is_empty() {
        // The amber of the graphics page's warning.
        let small = font(16.0, true);
        let lines = wrapped(&mut c, &format!("\u{26A0}  {}", view.notice), small, right - left - px(24.0));
        let height: i32 = lines.iter().map(|l| c.text_size(l, small).1 + px(5.0)).sum::<i32>() + px(15.0);
        let y = (top + px(10.0)).min(px(644.0) - height);
        let area = (left as f32, y as f32, right as f32, (y + height) as f32);
        c.shade(area, theme::AMBER, theme::AMBER, 0.12, 0.12);
        c.round_rect(area, 0.0, theme::AMBER, theme::AMBER, 1.0, Some(p(RULE).max(2.0)));
        let mut top = y + px(10.0);
        for line in lines {
            let lh = c.text_size(&line, small).1;
            c.text_mid(left + px(12.0), top + lh / 2, &line, small, theme::AMBER, false);
            top += lh + px(5.0);
        }
    }

    // The note, and the build and where it comes from.
    let foot = font(14.0, false);
    c.shade((p(LIST_LEFT), p(652.0), p(w - LIST_LEFT), p(652.0) + hair), theme::DIVIDER, theme::DIVIDER, 1.0, 1.0);
    let mut used = 0;
    if !view.link.is_empty() {
        used = c.text_mid(px(w - 36.0), px(674.0), &view.link.to_ascii_lowercase(), foot, theme::MUTED, true);
    }
    if !view.build.is_empty() {
        let gap = if used > 0 { px(18.0) } else { 0 };
        used += gap + c.text_mid(px(w - 36.0) - used - gap, px(674.0), &view.build, edge(18.0), theme::LABEL, true);
    }
    let note = sentence(&view.note);
    let note = c.fitted(&note, foot, px(w - 72.0) - used - px(24.0)).to_owned();
    c.text_mid(px(36.0), px(674.0), &note, foot, theme::AMBER, false);
    Some((c, hits))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_conflict_sentence_is_marked() {
        let marks: Vec<bool> = marked("One. Conflicts with a mod. Two with it.").iter().map(|m| m.1).collect();
        assert_eq!(marks, [false, true, true, true, true, false, false, false]);
    }

    #[test]
    fn capitals_read_as_ordinary_letters() {
        assert_eq!(nice("FRAME GENERATION"), "Frame Generation");
        assert_eq!(nice("2X"), "2x");
        assert_eq!(nice("3840X2160"), "3840x2160");
        assert_eq!(sentence("NVIDIA DLSS ON. OFF IS NONE"), "NVIDIA DLSS on. Off is none");
        assert_eq!(button_name("CLEAR SHADER CACHE (RESTARTS THE GAME)"), "CLEAR SHADER CACHE");
        assert_eq!(sentence("FIXED BY LARP_HDR=1 IN THE ENVIRONMENT"), "Fixed by LARP_HDR=1 in the environment");
    }
}
