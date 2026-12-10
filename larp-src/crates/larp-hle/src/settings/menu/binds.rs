//! The KEY BINDINGS page of the settings menu: `bindings.ini`'s actions as
//! rows, in the menu's own box. A row is set by pressing the key or mouse
//! button, or turning the wheel; each change is written to the file at once.

use larp_gpu::overlay::f1::{self, Row, View, theme};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;

use super::{BACK, CLICKS, CONFIRM, DOWN, LEFT, RIGHT, State, UP, wheel_lines, wheel_notches};
use crate::modules::gameinput::mnk;

/// The actions in `bindings.ini`'s names, as the page lists them.
#[rustfmt::skip]
const ENTRIES: &[(&str, &str)] = &[
    ("MoveUp", "MOVE FORWARD"), ("MoveDown", "MOVE BACK"), ("MoveLeft", "MOVE LEFT"), ("MoveRight", "MOVE RIGHT"),
    ("Sprint", "SPRINT"),
    ("RT", "RIGHT TRIGGER (RT / R2)"), ("LT", "LEFT TRIGGER (LT / L2)"),
    ("A", "A / CROSS"), ("B", "B / CIRCLE"), ("X", "X / SQUARE"), ("Y", "Y / TRIANGLE"),
    ("LB", "LEFT BUMPER (LB / L1)"), ("RB", "RIGHT BUMPER (RB / R1)"),
    ("LS", "LEFT STICK CLICK (L3)"), ("RS", "RIGHT STICK CLICK (R3)"),
    ("Menu", "MENU / OPTIONS"), ("View", "VIEW / TOUCHPAD"),
    ("DpadUp", "D-PAD UP"), ("DpadDown", "D-PAD DOWN"), ("DpadLeft", "D-PAD LEFT"), ("DpadRight", "D-PAD RIGHT"),
    ("LookUp", "LOOK UP"), ("LookDown", "LOOK DOWN"), ("LookLeft", "LOOK LEFT"), ("LookRight", "LOOK RIGHT"),
];

/// The buttons under the list.
const ACTIONS: [(&str, &str); 3] = [
    ("BACK", "BACK TO THE CONTROLS PAGE."),
    ("RESET BINDINGS", "EVERY KEY BACK TO ITS DEFAULT. ASKS FOR A SECOND ENTER."),
    ("OPEN IN NOTEPAD", "THE FILE ITSELF, FOR WHAT THIS PAGE DOES NOT SHOW (SENSITIVITY, SPRINT MODE). SAVE IT AND START THE GAME AGAIN."),
];

const ABOUT: &str = "ENTER OR CLICK, THEN PRESS A KEY OR MOUSE BUTTON OR TURN THE WHEEL. RIGHT ADDS ANOTHER KEY, LEFT CLEARS. ESC CANCELS.";

#[derive(Default)]
pub(super) struct Page {
    /// The line picked: an entry, then a button.
    at: usize,
    top: usize,
    /// Waiting for a key: whether it is added to those bound, and what was
    /// already down and so does not count.
    capture: Option<(bool, [bool; 256])>,
    /// Set: nothing is the menu's until every key is let go.
    settle: bool,
    reset_armed: bool,
    /// Each entry's keys, as the file has them.
    keys: Vec<Vec<u8>>,
}

fn held() -> [bool; 256] {
    // SAFETY: a plain query of each key.
    std::array::from_fn(|vk| vk != 0 && unsafe { GetAsyncKeyState(vk as i32) } < 0)
}

/// Keys that are not bound from the page: the menu's and panel's own, the
/// system's, the sided copies of Shift, Ctrl and Alt, and a pad's.
fn bindable(vk: u8) -> bool {
    !matches!(vk, 0x07 | 0x0E | 0x0F | 0x5B | 0x5C | 0x70 | 0x72 | 0xA0..=0xA5 | 0xC3..=0xDA | 0xFF)
}

fn read(page: &mut Page) {
    let text = mnk::bindings_text();
    page.keys = ENTRIES.iter().map(|(name, _)| mnk::bound(&text, name)).collect();
}

/// Opens the page, writing the file with the defaults if there is none.
pub(super) fn open(s: &mut State) {
    if let Err(e) = mnk::bindings_written() {
        tracing::warn!("settings: bindings.ini not written ({e})");
        s.menu.note = "COULD NOT WRITE BINDINGS.INI".to_owned();
        return;
    }
    let mut page = Page { settle: true, ..Default::default() };
    read(&mut page);
    s.menu.note = if mnk::enabled() {
        String::new()
    } else {
        "MOUSE AND KEYBOARD STARTS WITH THE NEXT START OF THE GAME".to_owned()
    };
    s.menu.bind = Some(page);
}

fn leave(s: &mut State) {
    s.menu.bind = None;
    s.menu.note.clear();
}

fn count() -> usize {
    ENTRIES.len() + ACTIONS.len()
}

fn max_top() -> usize {
    ENTRIES.len().saturating_sub(f1::ROWS)
}

fn follow(page: &mut Page) {
    if page.at < ENTRIES.len() {
        page.top = page.top.min(page.at).max((page.at + 1).saturating_sub(f1::ROWS));
    }
}

/// Writes the keys of entry `i` and says how that went.
fn set(s: &mut State, i: usize, keys: Vec<u8>) {
    let said = match mnk::write_binding(ENTRIES[i].0, &keys) {
        Ok(true) => "SAVED",
        Ok(false) => "SAVED. APPLIES AT THE NEXT START",
        Err(e) => {
            tracing::warn!("settings: bindings.ini not written ({e})");
            "COULD NOT WRITE BINDINGS.INI"
        }
    };
    s.menu.note = said.to_owned();
    if let Some(page) = s.menu.bind.as_mut() {
        read(page);
    }
}

fn start(s: &mut State, add: bool) {
    if let Some(page) = s.menu.bind.as_mut() {
        page.capture = Some((add, held()));
        s.menu.note = format!("PRESS A KEY FOR {} (ESC CANCELS)", ENTRIES[page.at].1);
    }
}

/// Enter or a click on line `at`.
fn choose(s: &mut State) {
    let Some(page) = s.menu.bind.as_mut() else { return };
    let armed = std::mem::take(&mut page.reset_armed);
    if page.at < ENTRIES.len() {
        start(s, false);
        return;
    }
    match page.at - ENTRIES.len() {
        0 => leave(s),
        1 if !armed => {
            page.reset_armed = true;
            s.menu.note = "ENTER AGAIN: EVERY KEY BACK TO ITS DEFAULT".to_owned();
        }
        1 => {
            s.menu.note = match mnk::reset_bindings() {
                Ok(true) => "RESET".to_owned(),
                Ok(false) => "RESET. APPLIES AT THE NEXT START".to_owned(),
                Err(_) => "COULD NOT WRITE BINDINGS.INI".to_owned(),
            };
            read(page);
        }
        _ => s.menu.note = super::open_bindings(),
    }
}

/// While a key is waited for, or the last one is still held: true if the
/// poll is the page's and the menu is to do nothing else with it; the second
/// is whether to draw again.
pub(super) fn capture(s: &mut State, act: u32) -> Option<bool> {
    let page = s.menu.bind.as_mut()?;
    if page.capture.is_none() && !page.settle {
        return None;
    }
    CLICKS.lock().unwrap_or_else(|e| e.into_inner()).clear();
    let now = held();
    let wheel = wheel_notches();
    if page.settle {
        page.settle = now.iter().enumerate().any(|(vk, &down)| down && bindable(vk as u8));
        return Some(false);
    }
    let (add, mut before) = page.capture?;
    let pressed = (1..=254u8).find(|&vk| bindable(vk) && now[usize::from(vk)] && !before[usize::from(vk)]);
    let vk = match wheel {
        0 => pressed,
        n => Some(mnk::wheel_key(n > 0)),
    };
    // A key held since before counts once it has been let go.
    for (was, &is) in before.iter_mut().zip(&now) {
        *was &= is;
    }
    page.capture = Some((add, before));
    // A pad has no key to give: its Back cancels, as Esc does.
    let cancel = vk == Some(0x1B) || (vk.is_none() && s.menu.pad && act & BACK != 0);
    if !cancel && vk.is_none() {
        return Some(false);
    }
    page.capture = None;
    page.settle = true;
    s.menu.note.clear();
    if let Some(vk) = vk.filter(|_| !cancel) {
        let i = page.at;
        let mut keys = if add { page.keys[i].clone() } else { Vec::new() };
        let vk = mnk::by_place(vk);
        if !keys.contains(&vk) {
            keys.push(vk);
        }
        set(s, i, keys);
    }
    Some(true)
}

/// The menu's actions on this page.
pub(super) fn act(s: &mut State, act: u32) {
    let Some(page) = s.menu.bind.as_mut() else { return };
    let n = count();
    if act & (UP | DOWN) != 0 {
        page.at = if act & UP != 0 { (page.at + n - 1) % n } else { (page.at + 1) % n };
        page.reset_armed = false;
        follow(page);
        s.menu.note.clear();
    } else if act & (LEFT | RIGHT) != 0 {
        let at = page.at;
        if at >= ENTRIES.len() {
            let step = if act & LEFT != 0 { ACTIONS.len() - 1 } else { 1 };
            page.at = ENTRIES.len() + (at - ENTRIES.len() + step) % ACTIONS.len();
        } else if act & LEFT != 0 {
            set(s, at, Vec::new());
        } else {
            start(s, true);
        }
    } else if act & CONFIRM != 0 {
        choose(s);
    } else if act & BACK != 0 {
        leave(s);
    }
}

/// The line of the view's row `row`.
fn line_of(page: &Page, row: usize) -> usize {
    let shown = ENTRIES.len().min(f1::ROWS);
    if row < shown { page.top + row } else { ENTRIES.len() + row - shown }
}

pub(super) fn pick(s: &mut State, hit: f1::Hit) -> bool {
    let (Some(page), f1::Hit::Row { row, .. }) = (s.menu.bind.as_mut(), hit) else { return false };
    let line = line_of(page, row).min(count() - 1);
    std::mem::replace(&mut page.at, line) != line
}

pub(super) fn click(s: &mut State, hit: f1::Hit) {
    let (Some(page), f1::Hit::Row { row, back }) = (s.menu.bind.as_mut(), hit) else { return };
    page.at = line_of(page, row).min(count() - 1);
    if back && page.at < ENTRIES.len() {
        let at = page.at;
        set(s, at, Vec::new());
    } else {
        choose(s);
    }
}

/// The scroll bar held `at` of the way down.
pub(super) fn drag_to(s: &mut State, at: f32) -> bool {
    let Some(page) = s.menu.bind.as_mut() else { return false };
    let part = f1::thumb(ENTRIES.len(), max_top());
    let first = ((at - part / 2.0) / (1.0 - part).max(0.01) * max_top() as f32).round().clamp(0.0, max_top() as f32) as usize;
    let moved = std::mem::replace(&mut page.top, first) != first;
    if moved && page.at < ENTRIES.len() {
        page.at = page.at.clamp(first, first + f1::ROWS - 1);
    }
    moved
}

pub(super) fn scroll(s: &mut State, notches: i32) -> bool {
    let Some(page) = s.menu.bind.as_mut() else { return false };
    let step = wheel_lines(f1::ROWS).saturating_mul(notches.unsigned_abs() as usize);
    let to = if notches > 0 { page.top.saturating_sub(step) } else { (page.top + step).min(max_top()) };
    let top = page.top;
    page.top = to;
    if to != top && page.at < ENTRIES.len() {
        page.at = page.at.clamp(to, to + f1::ROWS - 1);
    }
    to != top
}

/// The page as the box shows it.
pub(super) fn view(s: &State, page: &Page) -> View {
    let rows: Vec<Row> = (page.top..(page.top + f1::ROWS).min(ENTRIES.len()))
        .map(|i| {
            let waiting = page.capture.is_some() && page.at == i;
            let value = if waiting {
                "PRESS A KEY".to_owned()
            } else if page.keys[i].is_empty() {
                "NONE".to_owned()
            } else {
                page.keys[i].iter().map(|&vk| mnk::key_name(vk).to_ascii_uppercase()).collect::<Vec<_>>().join(", ")
            };
            Row::Setting {
                label: ENTRIES[i].1.to_owned(),
                value,
                detail: None,
                colour: if waiting { theme::AMBER } else { theme::TEXT },
                changed: false,
                live: mnk::enabled(),
                toggle: None,
                place: None,
                gap: false,
                marks: None,
                locked: false,
            }
        })
        .chain(ACTIONS.iter().map(|(text, _)| Row::Line { text: (*text).to_owned(), colour: theme::CYAN, strong: true, action: true }))
        .collect();
    let shown = ENTRIES.len().min(f1::ROWS);
    let picked = if page.at >= ENTRIES.len() {
        Some(shown + page.at - ENTRIES.len())
    } else {
        page.at.checked_sub(page.top).filter(|&r| r < shown)
    };
    View {
        title: "KEY BINDINGS".to_owned(),
        hint: "F1 CLOSES, ESC GOES BACK".to_owned(),
        help: "ENTER SETS   RIGHT ADDS A KEY   LEFT CLEARS".to_owned(),
        lead: None,
        rows,
        picked,
        about: ACTIONS.get(page.at.wrapping_sub(ENTRIES.len())).map_or(ABOUT, |a| a.1).to_owned(),
        notice: String::new(),
        note: s.menu.note.clone(),
        tabs: None,
        scroll: (page.top as f32, ENTRIES.len(), max_top()),
        shift: 0.0,
        build: larp_gpu::overlay::BUILD.to_owned(),
        link: String::new(),
        hover_tab: None,
        pressed: s.menu.press.map(|held| held.hit),
        apply: None,
    }
}
