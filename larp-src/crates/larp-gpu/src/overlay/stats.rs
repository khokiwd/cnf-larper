//! The performance panel (F3): Darner's stats panel in the menu's black and
//! grey. A slim box of names and numbers in the top left corner of the
//! picture, in Consolas over a shadow, its parts between lines: the frame
//! rate, the build, the picture (render and output size, upscaler, frame
//! generation, Reflex, ray tracing), the card, memory, the processor and the
//! PC's parts; under them four graphs of the last two minutes (frame rate, the
//! game's CPU, its memory, the card's memory) and two bars, each with a line
//! for every part: where a frame's time goes against 30 FPS (the places
//! `crate::submitzones` times, and the title's own work), and what holds the
//! card's memory. Made again
//! twice a second from the layer's counters; a part each with
//! `LARP_PANEL_<PART>=0/1` (FPS, GAME, PICTURE, GPU, MEMORY, CPU, SPECS, COST,
//! GRAPHS), shown from the start with `LARP_PERF_OVERLAY=1`.
//!
//! The mouse, while its pointer shows, marks the part of a bar under it, and
//! a line under the bar names it in full with its GB or milliseconds.
//!
//! Ported from Darner's darner-gpu/src/overlay/stats.rs (its F2 advisor is
//! not); the phases and the lines under the bars after its `dstats.rs` and
//! `perf.rs`.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use super::canvas::{Canvas, Face, Rgb, border, layout_scale, s, shadow, text_px, theme, ui_scale};
use super::{Content, Picture, Place, Tone};
use crate::hostmem::Pool;
use crate::submitzones::{PLACES, Place as Stage, SLOTS};

/// How often the numbers change.
const EVERY: Duration = Duration::from_millis(500);
const FIRST: Duration = Duration::from_millis(50);

/// The longest line of the PC's parts, in characters.
const COLUMNS: usize = 40;

/// Graphs under the rows, the newest sample on the right: [`HISTORY`]
/// samples across each. The first is the time of each of the title's frames,
/// the others a sample every [`EVERY`] (two minutes).
const GRAPHS: usize = 4;
const HISTORY: usize = 240;
const GRAPH_NAMES: [&str; GRAPHS] = ["FRAMETIME", "CPU", "RAM/PC", "VRAM"];
const GRAPH_COLOURS: [Rgb; GRAPHS] = [theme::PINK, theme::CYAN, (150, 150, 156), (122, 122, 128)];

/// The frame time at the top of the frametime graph, in milliseconds; a line
/// across it marks 30 FPS.
const FRAMETIME_TOP: f32 = 50.0;

/// Where the panel was dragged to, as parts of the picture's size; none: its
/// first place ([`position`]).
static AT: Mutex<Option<(f32, f32)>> = Mutex::new(None);
/// Where the panel was last copied: the picture's size, and the box's left,
/// top, width and height on it.
static PLACED: Mutex<Option<((u32, u32), [u32; 4])>> = Mutex::new(None);
/// Where on the box it was taken hold of, in the picture's pixels.
static GRABBED: Mutex<(i32, i32)> = Mutex::new((0, 0));

/// The player's size of the panel as a multiple of the picture's own.
static SIZE: Mutex<f32> = Mutex::new(0.975);
/// The size changed: the panel is made again at the next present.
static REDRAW: AtomicBool = AtomicBool::new(false);

/// The panel can be sized between these, in percent.
const SMALLEST_PCT: u32 = 50;
const LARGEST_PCT: u32 = 400;
/// How far from a corner the mouse takes hold of it, for a picture 1080 lines high.
const REACH: u32 = 22;

/// A corner held: which it is, the opposite one's place on the picture (it
/// stays put), and the box's size and the player's when it was taken.
#[derive(Clone, Copy)]
struct Held {
    right: bool,
    bottom: bool,
    anchor: (u32, u32),
    size: (u32, u32),
    factor: f32,
}

static HELD: Mutex<Option<Held>> = Mutex::new(None);

/// The player's size for a corner held at `to` pixels from the opposite one,
/// for a box with `room` pixels to grow into.
fn sized(held: &Held, to: (u32, u32), room: (u32, u32)) -> f32 {
    let (w, h) = (held.size.0.max(1) as f32, held.size.1.max(1) as f32);
    let wanted = (to.0 as f32 / w).max(to.1 as f32 / h);
    let fits = (room.0 as f32 / w).min(room.1 as f32 / h);
    held.factor * wanted.min(fits)
}

/// Takes hold of a corner of the panel at `client`; true if there is one
/// there. [`resize`] then sizes it until [`release_corner`].
pub(super) fn grab_corner(client: (i32, i32, i32, i32)) -> bool {
    if !shown().load(Ordering::Acquire) {
        return false;
    }
    let Some((output, [left, top, w, h])) = *PLACED.lock().unwrap_or_else(|e| e.into_inner()) else { return false };
    let Some((x, y)) = super::client_to_output(client, output) else { return false };
    if x < left || y < top || x >= left + w || y >= top + h {
        return false;
    }
    let reach = (REACH * output.1 / 1080).max(12).min(w / 3).min(h / 3);
    let (x, y) = (x - left, y - top);
    if !((x < reach || x + reach >= w) && (y < reach || y + reach >= h)) {
        return false;
    }
    let (right, bottom) = (x >= w / 2, y >= h / 2);
    let anchor = (if right { left } else { left + w }, if bottom { top } else { top + h });
    // The size it is drawn at, which is under the player's where that did not fit.
    let factor = *SIZE.lock().unwrap_or_else(|e| e.into_inner());
    *HELD.lock().unwrap_or_else(|e| e.into_inner()) = Some(Held { right, bottom, anchor, size: (w, h), factor });
    true
}

/// Sizes the panel for the corner held being at `client`.
pub(super) fn resize(client: (i32, i32, i32, i32)) {
    let Some(held) = *HELD.lock().unwrap_or_else(|e| e.into_inner()) else { return };
    let Some((output, _)) = *PLACED.lock().unwrap_or_else(|e| e.into_inner()) else { return };
    let Some((x, y)) = super::client_to_output(client, output) else { return };
    let (ax, ay) = held.anchor;
    let to = (if held.right { x.saturating_sub(ax) } else { ax.saturating_sub(x) }, if held.bottom { y.saturating_sub(ay) } else { ay.saturating_sub(y) });
    let room = (if held.right { output.0.saturating_sub(ax) } else { ax }, if held.bottom { output.1.saturating_sub(ay) } else { ay });
    let own = ui_scale(output.1).max(1) as f32;
    let factor = sized(&held, to, room).clamp(SMALLEST_PCT as f32 / own, LARGEST_PCT as f32 / own);
    let mut size = SIZE.lock().unwrap_or_else(|e| e.into_inner());
    // Whole percents are what the panel is drawn at, where it is in the picture.
    if (own * *size).round() != (own * factor).round() {
        REDRAW.store(true, Ordering::Release);
    }
    *size = factor;
}

/// A corner of the panel is held.
pub(super) fn resizing() -> bool {
    HELD.lock().unwrap_or_else(|e| e.into_inner()).is_some()
}

/// The size the held panel is stretched to: its size when taken, times how
/// much the player's has grown since.
pub(super) fn held_size() -> Option<(u32, u32)> {
    let held = (*HELD.lock().unwrap_or_else(|e| e.into_inner()))?;
    let grown = *SIZE.lock().unwrap_or_else(|e| e.into_inner()) / held.factor.max(0.01);
    Some(((held.size.0 as f32 * grown).round() as u32, (held.size.1 as f32 * grown).round() as u32))
}

/// Lets go of the corner held, if one is: the panel stays where it is.
pub(super) fn release_corner() {
    if HELD.lock().unwrap_or_else(|e| e.into_inner()).take().is_none() {
        return;
    }
    if let Some((output, [x, y, ..])) = *PLACED.lock().unwrap_or_else(|e| e.into_inner()) {
        *AT.lock().unwrap_or_else(|e| e.into_inner()) = Some((x as f32 / output.0.max(1) as f32, y as f32 / output.1.max(1) as f32));
    }
}

/// The upper left corner of a box of `size` on a picture of `output`: near the
/// upper right while it was not dragged, 31 from the right and 27 from the top
/// of a 2160 line picture.
fn position(output: (u32, u32), size: (u32, u32)) -> (u32, u32) {
    // While a corner is held the opposite one stays where it is.
    if let Some(held) = *HELD.lock().unwrap_or_else(|e| e.into_inner()) {
        let from = |anchor: u32, before: bool, part: u32, whole: u32| {
            (if before { anchor } else { anchor.saturating_sub(part) }).min(whole.saturating_sub(part))
        };
        return (from(held.anchor.0, held.right, size.0, output.0), from(held.anchor.1, held.bottom, size.1, output.1));
    }
    match *AT.lock().unwrap_or_else(|e| e.into_inner()) {
        None => {
            let scaled = |at_2160: u32| (at_2160 * output.1 + 1080) / 2160;
            (output.0.saturating_sub(size.0 + scaled(31)), scaled(27).min(output.1.saturating_sub(size.1)))
        }
        Some((x, y)) => {
            let along = |whole: u32, part: f32, size: u32| ((whole as f32 * part).round() as u32).min(whole.saturating_sub(size));
            (along(output.0, x, size.0), along(output.1, y, size.1))
        }
    }
}

/// [`position`] for the copy into the picture, kept for the mouse.
pub(super) fn corner(output: (u32, u32), size: (u32, u32)) -> (u32, u32) {
    let (x, y) = position(output, size);
    *PLACED.lock().unwrap_or_else(|e| e.into_inner()) = Some((output, [x, y, size.0, size.1]));
    (x, y)
}

/// Takes hold of the panel at `client` (`super::cursor_client`) if it is
/// shown there; true if it did. [`drag`] then moves it.
pub(super) fn grab(client: (i32, i32, i32, i32)) -> bool {
    if !shown().load(Ordering::Acquire) {
        return false;
    }
    let Some((output, [left, top, w, h])) = *PLACED.lock().unwrap_or_else(|e| e.into_inner()) else { return false };
    let Some((x, y)) = super::client_to_output(client, output) else { return false };
    if x < left || y < top || x >= left + w || y >= top + h {
        return false;
    }
    *GRABBED.lock().unwrap_or_else(|e| e.into_inner()) = (x as i32 - left as i32, y as i32 - top as i32);
    true
}

/// Moves the panel held so that the place it is held at is under `client`,
/// kept whole on the picture.
pub(super) fn drag(client: (i32, i32, i32, i32)) {
    let Some((output, [_, _, w, h])) = *PLACED.lock().unwrap_or_else(|e| e.into_inner()) else { return };
    let Some((x, y)) = super::client_to_output(client, output) else { return };
    let (gx, gy) = *GRABBED.lock().unwrap_or_else(|e| e.into_inner());
    let part = |to: i32, whole: u32, size: u32| to.clamp(0, whole.saturating_sub(size) as i32) as f32 / whole.max(1) as f32;
    *AT.lock().unwrap_or_else(|e| e.into_inner()) = Some((part(x as i32 - gx, output.0, w), part(y as i32 - gy, output.1, h)));
}

/// The VRAM bar's parts under this many bytes are joined into [`OTHER`].
const PIECE_LEAST: u64 = 100 << 20;
/// The short names of the joined small parts, and of what DXGI says is used
/// past the layer's pools (the driver's own, what DLSS makes inside itself).
const OTHER: &str = "OTH";
const OTHER_FULL: &str = "SMALLER PARTS";
const DRIVER: &str = "DRV";
const DRIVER_FULL: &str = "NAMED BY NO POOL";
const DRIVER_COLOUR: Rgb = (112, 118, 136);
/// The free space of the layer's heaps on the card.
const FREE: (&str, &str, Rgb) = ("FRE", "HEAPS' FREE SPACE", (112, 132, 162));
/// A part of the card's memory under this many bytes has no line of its own.
const ROW_LEAST: u64 = 64 << 20;

/// The short name, full name and colour of a pool of the layer's
/// (`crate::hostmem`), for the VRAM bar and its lines.
fn look(pool: Pool) -> (&'static str, &'static str, Rgb) {
    match pool {
        Pool::Streamed => ("STR", "STREAMED TEXTURES", (86, 156, 255)),
        Pool::Textures => ("TEX", "TEXTURE OBJECTS", (255, 146, 72)),
        Pool::Copies => ("TIT", "TITLE MEMORY COPIES", (96, 206, 124)),
        Pool::FedHeap => ("FED", "FED GRAPHICS HEAP", (236, 206, 76)),
        Pool::Geometry => ("GEO", "GEOMETRY PIECES", (184, 124, 255)),
        Pool::RayTracing => ("RAY", "RAY TRACING", (255, 98, 124)),
        Pool::Bind => ("BIN", "BIND SCRATCH, TABLES", (80, 214, 214)),
        Pool::FrameGen => ("FG", "FRAME GENERATION", (244, 124, 206)),
        Pool::Sharpen => ("SHP", "SHARPENING", (140, 232, 176)),
        Pool::Upload => ("UPL", "UPLOAD, STAGING", (168, 196, 92)),
        Pool::ReadBack => ("RBK", "READ-BACKS", (204, 164, 126)),
        Pool::Diagnostics => ("DIA", "DIAGNOSTICS", (164, 164, 196)),
        Pool::AliasPool => ("ALI", "ALIAS POOL, SHARED", (226, 232, 120)),
    }
}

/// A part of a bar under the graphs: its short name, its full name (the
/// line under the bar while the mouse is on it), amount (bytes, or
/// microseconds) and colour.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Piece {
    name: &'static str,
    full: &'static str,
    amount: u64,
    color: Rgb,
}

/// What a bar's amounts are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Unit {
    Bytes,
    Micros,
}

/// The line under a bar for the part the mouse is on: its full name, and
/// its GB or its milliseconds.
fn detail(piece: &Piece, unit: Unit) -> StatRow {
    let value = match unit {
        Unit::Bytes => format!("{:.2} GB", piece.amount as f64 / (1u64 << 30) as f64),
        Unit::Micros => format!("{:.1} MS", piece.amount as f64 / 1e3),
    };
    StatRow::Metric { label: piece.full.to_owned(), value, color: piece.color, bold: false, small: true }
}

/// `all` largest first, those under `least` and those named [`OTHER`] joined
/// into one [`OTHER`] part at the end.
fn largest_first(all: Vec<Piece>, least: u64) -> Vec<Piece> {
    let (mut out, small): (Vec<Piece>, Vec<Piece>) = all.into_iter().partition(|p| p.name != OTHER && p.amount >= least);
    out.sort_by(|a, b| b.amount.cmp(&a.amount).then(a.name.cmp(b.name)));
    let amount: u64 = small.iter().map(|p| p.amount).sum();
    if amount > 0 {
        out.push(Piece { name: OTHER, full: OTHER_FULL, amount, color: theme::MUTED });
    }
    out
}

/// The card's memory: the VRAM bar's parts (the layer's pools and its heaps'
/// free space, largest first, those under [`PIECE_LEAST`] joined into
/// [`OTHER`], then what DXGI says is `used` past their sum), and every part
/// of [`ROW_LEAST`] or more, largest first, for the lines under the bar.
fn vram_pieces(used: u64) -> (Vec<Piece>, Vec<Piece>) {
    let a = crate::hostmem::now();
    let card = crate::hostmem::Place::Card;
    let mut all: Vec<Piece> = a
        .largest(card)
        .into_iter()
        .map(|(pool, amount)| {
            let (name, full, color) = look(pool);
            Piece { name, full, amount, color }
        })
        .collect();
    let free = a.free[card as usize];
    if free > 0 {
        all.push(Piece { name: FREE.0, full: FREE.1, amount: free, color: FREE.2 });
    }
    let sum: u64 = all.iter().map(|p| p.amount).sum();
    let mut bar = largest_first(all.clone(), PIECE_LEAST);
    if used > sum {
        let driver = Piece { name: DRIVER, full: DRIVER_FULL, amount: used - sum, color: DRIVER_COLOUR };
        bar.push(driver.clone());
        all.push(driver);
    }
    all.retain(|p| p.amount >= ROW_LEAST);
    all.sort_by(|a, b| b.amount.cmp(&a.amount));
    (bar, all)
}

/// Where each part of a bar lies across `x0..x1`, as its parts over `whole`:
/// at least a pixel each, none past `x1`.
fn spans(pieces: &[Piece], whole: u64, x0: u32, x1: u32) -> Vec<(u32, u32)> {
    let across = u64::from(x1.saturating_sub(x0));
    let whole = whole.max(1);
    let mut at = x0;
    let mut out = Vec::with_capacity(pieces.len());
    for piece in pieces {
        let wide = ((piece.amount * across + whole / 2) / whole).max(1) as u32;
        let end = (at + wide).min(x1);
        if at >= end {
            break;
        }
        out.push((at, end));
        at = end;
    }
    out
}

/// The frame time the time bar holds up to, in microseconds: 30 FPS. The bar
/// runs on past it to half as much again, on a red ground.
const TARGET_US: u64 = 33_333;
/// The time bar's parts under this many microseconds are joined into [`OTHER`].
const TIME_LEAST: u64 = 500;
/// How much of each new sample the phases take; the rest is what they
/// showed, so that one slow half second does not throw them about.
const SMOOTH: f32 = 0.25;
/// A phase under this many microseconds has no line of its own.
const LINE_LEAST: u64 = 50;

/// The parts of a frame's time, one for each place `crate::submitzones`
/// times, in its order: short name, full name and colour.
const PHASES: [(&str, &str, Rgb); PLACES] = [
    ("LCK", "LOCK WAIT", (255, 120, 110)),
    ("PLN", "PLANNING", (120, 230, 180)),
    ("SET", "SETTLES", (255, 160, 90)),
    ("SWP", "SWEEP", (150, 200, 120)),
    ("BEG", "BEGIN", (110, 200, 150)),
    ("WW", "WRITE WATCH", (255, 190, 70)),
    ("STP", "LIST STEPS", (80, 214, 230)),
    ("PRE", "PRELUDES", (100, 180, 230)),
    ("FLS", "FLUSHES", (120, 160, 240)),
    ("SNP", "SNAPSHOTS", (140, 210, 235)),
    ("PCS", "PIECES SENT", (190, 150, 255)),
    ("TXS", "TEXTURES SENT", (210, 130, 250)),
    ("SML", "SMALL COPIES SENT", (230, 160, 240)),
    ("CPY", "CARD COPIES", (244, 124, 206)),
    ("EXE", "EXECUTE", (170, 155, 255)),
    ("AFT", "AFTER SENDING", (160, 240, 205)),
    ("SYN", "WAITED-FOR LISTS", (255, 98, 124)),
    ("TQ", "TITLE QUEUE CALLS", (255, 140, 70)),
    ("JON", "JOINING FLIGHTS", (200, 120, 255)),
    ("FLT", "FLIGHT WAITS", (180, 100, 230)),
    ("LND", "LANDINGS", (255, 230, 100)),
    ("REL", "HELD RELEASES", (230, 210, 120)),
    ("PRS", "PRESENT", (86, 156, 255)),
    ("SIG", "QUEUE SIGNALS", (168, 196, 92)),
    ("QW", "QUEUE WAITS", (204, 164, 126)),
    ("FW", "FRAME WAIT", (136, 140, 150)),
];
/// The rest of the frame on its thread: the title's game and render code, and
/// our recording of its lists inside its calls.
const OUTSIDE: (&str, &str, Rgb) = ("TTL", "TITLE'S OWN WORK", (112, 118, 136));

/// Milliseconds a frame: the frame thread's places, and the submit work of
/// the other threads beside it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Phases {
    frame: [f32; PLACES],
    others: f32,
}

/// The phases of `frames` frames from the places' times `then` and `now`. The
/// frame's thread is the one with the most time in the title's present (else
/// the most of all).
fn phases(then: &[[u64; PLACES]; SLOTS], now: &[[u64; PLACES]; SLOTS], frames: f32) -> Phases {
    let delta: [[u64; PLACES]; SLOTS] = std::array::from_fn(|t| std::array::from_fn(|p| now[t][p].saturating_sub(then[t][p])));
    let total = |t: usize| delta[t].iter().sum::<u64>();
    let present = Stage::Present as usize;
    let thread = (0..SLOTS)
        .filter(|&t| delta[t][present] > 0)
        .max_by_key(|&t| delta[t][present])
        .or_else(|| (0..SLOTS).max_by_key(|&t| total(t)))
        .unwrap_or(0);
    let ms = |ns: u64| ns as f32 / 1e6 / frames.max(1.0);
    Phases {
        frame: std::array::from_fn(|p| ms(delta[thread][p])),
        others: ms((0..SLOTS).filter(|&t| t != thread).map(total).sum()),
    }
}

/// The rows of the phases `p` of a frame of `frame_ms`: the FRAME bar, the
/// total, a line for each part (the largest first) and the other threads.
fn phase_rows(p: &Phases, frame_ms: f32) -> Vec<StatRow> {
    let us = |ms: f32| (ms.max(0.0) * 1e3).round() as u64;
    let ours: f32 = p.frame.iter().sum();
    let outside = (frame_ms - ours).max(0.0);
    let mut all: Vec<Piece> = PHASES.iter().zip(p.frame).map(|(&(name, full, color), ms)| Piece { name, full, amount: us(ms), color }).collect();
    all.push(Piece { name: OUTSIDE.0, full: OUTSIDE.1, amount: us(outside), color: OUTSIDE.2 });
    let mut rows = vec![StatRow::Bar {
        name: "FRAME",
        unit: Unit::Micros,
        pieces: largest_first(all.clone(), TIME_LEAST),
        whole: (TARGET_US * 3 / 2).max(us(frame_ms.max(ours))),
        mark: TARGET_US,
        over: true,
        hover: None,
    }];
    rows.push(StatRow::Metric {
        label: "PHASES PER FRAME".to_owned(),
        value: format!("{ours:.1} + {outside:.1} = {frame_ms:.1} MS"),
        color: theme::TEXT,
        bold: true,
        small: true,
    });
    all.retain(|p| p.amount >= LINE_LEAST);
    all.sort_by(|a, b| b.amount.cmp(&a.amount));
    rows.extend(all.iter().map(|p| detail(p, Unit::Micros)));
    rows.push(small("OTHER THREADS", format!("{:.1} MS", p.others)));
    rows
}

/// The frame line's figures of its last second, as f32 bits (NaN before the
/// first): the card's busy share in percent, MB of title memory a frame
/// copied, draws and dropped draws a frame, and ms a frame preparing
/// submissions, of that copying title memory, copying back and waiting for
/// the card.
static SECOND: [AtomicU32; 8] = [const { AtomicU32::new(u32::MAX) }; 8];
const BUSY: usize = 0;
const COPIED: usize = 1;
const DRAWS: usize = 2;
const DROPPED: usize = 3;
const WAIT: usize = 7;

/// The frame line's figures of the second just counted (`crate::host`'s
/// meter), in [`SECOND`]'s order.
pub(crate) fn second(figures: [f64; 8]) {
    for (to, v) in SECOND.iter().zip(figures) {
        to.store((v as f32).to_bits(), Ordering::Relaxed);
    }
}

/// [`SECOND`]; none before the frame line's first second.
fn figures() -> Option<[f64; 8]> {
    let f = SECOND.each_ref().map(|a| f64::from(f32::from_bits(a.load(Ordering::Relaxed))));
    (!f[BUSY].is_nan()).then_some(f)
}

/// The output's size as the last present had it (width in the high half).
static OUTPUT: AtomicU64 = AtomicU64::new(0);

/// The picture presented is `width` x `height` (`super::record`).
pub(super) fn output(width: u32, height: u32) {
    OUTPUT.store((u64::from(width) << 32) | u64::from(height), Ordering::Relaxed);
}

fn output_size() -> (u32, u32) {
    let v = OUTPUT.load(Ordering::Relaxed);
    ((v >> 32) as u32, v as u32)
}

fn env_on(name: &str) -> bool {
    std::env::var(name).is_ok_and(|v| !matches!(v.trim(), "" | "0"))
}

/// Whether the panel is shown (`LARP_PERF_OVERLAY=1` at the start; F3).
fn shown() -> &'static AtomicBool {
    static SHOWN: OnceLock<AtomicBool> = OnceLock::new();
    SHOWN.get_or_init(|| AtomicBool::new(env_on("LARP_PERF_OVERLAY")))
}

/// What the panel is made from, made at the first present it shows.
static STATE: Mutex<Option<Panel>> = Mutex::new(None);

fn state() -> MutexGuard<'static, Option<Panel>> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// F3: shows the panel if it is hidden, hides it if it shows.
pub(super) fn toggle() {
    // Under the state's lock, so that a panel being made as it is hidden is
    // not shown after.
    let mut held = state();
    let on = !shown().fetch_xor(true, Ordering::AcqRel);
    *held = None;
    if !on {
        super::take_away(Place::Corner);
    }
}

/// One of the title's frames reached the host's present (on either path).
pub(super) fn frame() {
    if !shown().load(Ordering::Acquire) {
        return;
    }
    let mut held = state();
    if !shown().load(Ordering::Acquire) {
        return;
    }
    let p = held.get_or_insert_with(Panel::new);
    let fresh = p.frame();
    let new = fresh.is_some();
    if fresh.is_some() {
        p.base = fresh;
    }
    // The bar's part under the mouse, checked at every present.
    let hover = p.base.as_ref().and_then(|base| hover_now(base, p.hover));
    let resized = REDRAW.swap(false, Ordering::AcqRel);
    if let Some(base) = &p.base
        && (new || resized || hover != p.hover)
    {
        p.hover = hover;
        let view = View { below: hovered(&base.below, hover), ..base.clone() };
        super::put(Place::Corner, Content::Stats(Box::new(view)));
    }
}

/// Which parts the panel shows (`LARP_PANEL_<PART>`, read at each text).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Parts {
    fps: bool,
    game: bool,
    picture: bool,
    gpu: bool,
    memory: bool,
    cpu: bool,
    specs: bool,
    cost: bool,
    graphs: bool,
}

fn parts() -> Parts {
    let on = |var: &str, default: bool| match std::env::var(var).as_deref() {
        Ok("0") => false,
        Ok("1") => true,
        _ => default,
    };
    Parts {
        fps: on("LARP_PANEL_FPS", true),
        game: on("LARP_PANEL_GAME", true),
        picture: on("LARP_PANEL_PICTURE", true),
        gpu: on("LARP_PANEL_GPU", true),
        memory: on("LARP_PANEL_MEMORY", true),
        cpu: on("LARP_PANEL_CPU", true),
        specs: on("LARP_PANEL_SPECS", true),
        cost: on("LARP_PANEL_COST", false),
        graphs: on("LARP_PANEL_GRAPHS", true),
    }
}

/// What is left to commit before the system's limit (RAM plus page file),
/// in bytes.
fn commit_left() -> u64 {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    // SAFETY: plain data the call fills in.
    let mut m: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    m.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
    // SAFETY: a sized structure.
    unsafe { GlobalMemoryStatusEx(&mut m) };
    m.ullAvailPageFile
}

/// A row of the stats panel.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum StatRow {
    /// A name on the left and its number on the right, in `color`; `small`:
    /// in the smaller text of what matters less.
    Metric { label: String, value: String, color: Rgb, bold: bool, small: bool },
    /// A whole line of small text (the PC's parts).
    Line(String),
    /// A line between two parts.
    Divider,
    /// A bar under the graphs, named in its corner: its parts left to right
    /// across `whole`, where a line marks `mark` (the budget, the time a
    /// frame may take), and whether what lies past the mark is too much (on a
    /// red ground).
    /// `unit`: what its amounts are; `hover`: the part the mouse is on.
    Bar { name: &'static str, unit: Unit, pieces: Vec<Piece>, whole: u64, mark: u64, over: bool, hover: Option<usize> },
}

fn metric(label: &str, value: String, color: Rgb) -> StatRow {
    StatRow::Metric { label: label.to_owned(), value, color, bold: false, small: false }
}

fn small(label: &str, value: String) -> StatRow {
    StatRow::Metric { label: label.to_owned(), value, color: theme::MUTED, bold: false, small: true }
}

/// What the stats panel shows: its rows, the graphs' samples (none without
/// graphs) and the rows under them.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct View {
    rows: Vec<StatRow>,
    graphs: Option<Vec<Vec<f32>>>,
    below: Vec<StatRow>,
}

/// The upscaler's mode by its render scale (`crate::dlss::render_size` over
/// the output's height).
fn upscaler_mode(scale: f64) -> &'static str {
    const MODES: [(f64, &str); 5] =
        [(1.0, "DLAA"), (2.0 / 3.0, "QUALITY"), (0.58, "BALANCED"), (0.5, "PERFORMANCE"), (1.0 / 3.0, "ULTRA PERFORMANCE")];
    MODES.iter().min_by(|a, b| (a.0 - scale).abs().total_cmp(&(b.0 - scale).abs())).map_or("", |m| m.1)
}

/// The upscaler that answers now, and its render size and mode for the
/// output `(width, height)`; none while the title's own upscales.
fn upscaling((width, height): (u32, u32)) -> Option<(u32, [u32; 2], &'static str)> {
    let which = crate::dlss::upscaler();
    if which == crate::dlss::OWN || width == 0 || height == 0 {
        return None;
    }
    let (w, h) = crate::dlss::render_size(width as i32, height as i32);
    let scene = [w.max(0) as u32, h.max(0) as u32];
    Some((which, scene, upscaler_mode(f64::from(scene[1]) / f64::from(height))))
}

/// A tone of the layer's panels in the theme's colours.
fn colour(tone: Tone) -> Rgb {
    match tone {
        Tone::Fixed => theme::CORAL,
        Tone::Dim => theme::MUTED,
        Tone::Rgb([r, g, b]) => (r, g, b),
        _ => theme::TEXT,
    }
}

fn gb(bytes: u64) -> f64 {
    bytes as f64 / (1u64 << 30) as f64
}

/// The PC's parts, each at most [`COLUMNS`] long: the processor's name and
/// threads, the memory, and the card's name and memory. Read once.
fn specs(host: &crate::host::Host) -> Vec<String> {
    static LINES: OnceLock<Vec<String>> = OnceLock::new();
    LINES
        .get_or_init(|| {
            let cpu = registry_text(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0", "ProcessorNameString")
                .map_or_else(|| "UNKNOWN".to_owned(), |n| short_cpu(&n));
            let threads = std::thread::available_parallelism().map_or(0, |n| n.get());
            let (_, total) = super::limits::pc_memory();
            let gpu = match host.adapter_description() {
                Some((name, vram)) => {
                    let name = name.to_ascii_uppercase().replace("NVIDIA ", "").replace("AMD ", "");
                    format!("GPU {}  {:.0} GB", drawable(&name), gb(vram))
                }
                None => "GPU UNKNOWN".to_owned(),
            };
            let mut out = vec![format!("CPU {cpu}"), format!("CPU {threads} THREADS"), format!("RAM {:.0} GB", gb(total)), gpu];
            for line in &mut out {
                *line = line.chars().take(COLUMNS).collect();
            }
            out
        })
        .clone()
}

/// A processor's name, short: without the marks and the clock.
fn short_cpu(name: &str) -> String {
    let mut s = name.to_ascii_uppercase();
    for cut in ["(R)", "(TM)", " CPU", " PROCESSOR", " WITH RADEON GRAPHICS", " W/ RADEON GRAPHICS"] {
        s = s.replace(cut, "");
    }
    if let Some(at) = s.find(" @ ") {
        s.truncate(at);
    }
    drawable(&s)
}

/// `s` in capitals and plain characters, its runs of spaces made one.
fn drawable(s: &str) -> String {
    let kept: String = s
        .to_ascii_uppercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || ".-/()+,_:%".contains(c) { c } else { ' ' })
        .collect();
    kept.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A text value under `HKEY_LOCAL_MACHINE`.
fn registry_text(key: &str, value: &str) -> Option<String> {
    use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (key, value) = (wide(key), wide(value));
    let mut buffer = [0u16; 256];
    let mut bytes = (buffer.len() * 2) as u32;
    // SAFETY: terminated names and a buffer of `bytes` bytes.
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buffer.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    if status != 0 {
        return None;
    }
    let len = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
    Some(String::from_utf16_lossy(&buffer[..len]))
}

/// Nanoseconds spent drawing the panel's pictures since the last text.
static DRAWING_NS: AtomicU64 = AtomicU64::new(0);

/// The panel's sampling.
struct Panel {
    since: Instant,
    frames: u32,
    last: Instant,
    worst: f64,
    /// Swap chain presents at `since` (frame generation's with the title's).
    presents: u64,
    /// The graphs' samples, 0 to 1 of their scales ([`GRAPHS`]).
    history: Vec<Vec<f32>>,
    /// Whether the first frame was seen: from it on, intervals are counted.
    started: bool,
    /// The places' times at `since`, and the phases shown, smoothed.
    spent: [[u64; PLACES]; SLOTS],
    phases: Option<Phases>,
    /// What making the last text took.
    cost: Duration,
    /// The last view made, before the mouse's part is marked in it.
    base: Option<View>,
    /// The bar's part under the mouse in the view shown ([`bar_hover`]).
    hover: Option<(usize, usize)>,
}

impl Panel {
    fn new() -> Panel {
        let now = Instant::now();
        Panel {
            since: now,
            frames: 0,
            last: now,
            worst: 0.0,
            presents: 0,
            history: vec![Vec::new(); GRAPHS],
            started: false,
            spent: [[0; PLACES]; SLOTS],
            phases: None,
            cost: Duration::ZERO,
            base: None,
            hover: None,
        }
    }

    /// A frame was presented: the panel's view when it is due.
    fn frame(&mut self) -> Option<View> {
        let now = Instant::now();
        if !self.started {
            // Shown from here on, whatever the hidden gap was: it is not a
            // frame time. The frames after this one are counted, so that
            // each interval holds as many frame times as frames.
            self.started = true;
            (self.since, self.last, self.worst) = (now, now, 0.0);
            self.presents = super::perf::presents();
            self.spent = crate::submitzones::spent_now();
            return None;
        }
        let this = (now - self.last).as_secs_f64() * 1e3;
        let times = &mut self.history[0];
        if times.len() == HISTORY {
            times.remove(0);
        }
        times.push(this as f32 / FRAMETIME_TOP);
        self.frames += 1;
        self.worst = self.worst.max(this);
        self.last = now;
        let elapsed = now - self.since;
        // The first view is made at once, from a few frames, so that the panel
        // appears as it is asked for.
        if elapsed < if self.base.is_none() { FIRST } else { EVERY } {
            return None;
        }
        let frames = f64::from(self.frames);
        let ms = elapsed.as_secs_f64() * 1e3 / frames;
        let presents = super::perf::presents();
        let shown_fps = presents.saturating_sub(self.presents) as f64 / elapsed.as_secs_f64();
        let drawing = Duration::from_nanos(DRAWING_NS.swap(0, Ordering::Relaxed));
        let cost = (self.cost + drawing).as_secs_f64() * 1e6 / frames;
        let spent = crate::submitzones::spent_now();
        let fresh = phases(&self.spent, &spent, self.frames as f32);
        self.spent = spent;
        self.phases = Some(match self.phases {
            Some(old) => Phases {
                frame: std::array::from_fn(|p| old.frame[p] + SMOOTH * (fresh.frame[p] - old.frame[p])),
                others: old.others + SMOOTH * (fresh.others - old.others),
            },
            None => fresh,
        });
        let view = self.view(ms, shown_fps, cost);
        (self.since, self.frames, self.worst, self.presents) = (now, 0, 0.0, presents);
        self.cost = now.elapsed();
        Some(view)
    }

    /// The view now: `ms` a frame's time, `shown_fps` the rate the swap
    /// chain was given, `cost` what the panel takes of a frame in
    /// microseconds.
    fn view(&mut self, ms: f64, shown_fps: f64, cost: f64) -> View {
        let parts = parts();
        let host = crate::host::host();
        let fps = 1e3 / ms.max(0.001);
        let f = figures();
        let cpu = super::limits::cpu_use();
        let (free, total) = super::limits::pc_memory();
        let private = crate::host::private_resident();
        let groups = host.and_then(|h| h.video_memory_groups());
        let [own, shared] = groups.unwrap_or_default();
        let card = crate::cardmem::figures();
        let (used, budget, system) = card.map_or((own[1], own[0], own[0]), |c| (c.used, c.budget, c.system));
        let making = crate::pipeline::host_counts();

        // The graphs' samples (the frame times are taken as they happen).
        let ratio = |a: u64, b: u64| if b == 0 { 0.0 } else { a as f32 / b as f32 };
        let samples = [cpu.map_or(0.0, |c| (c.0 / 100.0) as f32), ratio(private, total), ratio(used, budget)];
        for (graph, sample) in self.history.iter_mut().skip(1).zip(samples) {
            if graph.len() == HISTORY {
                graph.remove(0);
            }
            graph.push(sample);
        }

        let size = |[w, h]: [u32; 2]| format!("{w}X{h}");
        let mut groups_out: Vec<Vec<StatRow>> = Vec::new();
        if parts.fps {
            // Frame generation's frames next to the title's own.
            let each = crate::dlssfg::generated_each();
            let value = if each > 0 {
                let generated = if shown_fps > 0.0 { (shown_fps - fps).max(0.0) } else { fps * f64::from(each) };
                format!("{fps:.1} REAL + {generated:.1} GEN")
            } else {
                format!("{fps:.1}")
            };
            groups_out.push(vec![
                StatRow::Metric { label: "FPS".to_owned(), value, color: theme::CYAN, bold: true, small: false },
                metric("FRAME", format!("{ms:.1} MS"), theme::TEXT),
                metric("LONGEST", format!("{:.0} MS", self.worst), theme::MUTED),
            ]);
        }
        if parts.game {
            let console = match crate::console::current() {
                crate::console::Console::SeriesS => "SERIES S",
                crate::console::Console::SeriesX => "SERIES X",
            };
            groups_out.push(vec![
                metric("CONSOLE", console.to_owned(), theme::TEXT),
                metric("BUILD", super::BUILD.to_ascii_uppercase(), theme::MUTED),
            ]);
        }
        if parts.picture {
            let output = output_size();
            let mut group = Vec::new();
            let upscaling = upscaling(output);
            if let Some((_, scene, _)) = upscaling {
                group.push(metric("SCENE", size(scene), theme::TEXT));
            }
            let hdr = crate::hdr::display_info().filter(|_| crate::hdr::hdr_active()).map(|[_, max, _]| max.round() as u32);
            let out = match hdr {
                Some(nits) => format!("{}  HDR {nits} NITS", size([output.0, output.1])),
                None => size([output.0, output.1]),
            };
            group.push(metric("OUTPUT", out, theme::TEXT));
            group.push(match upscaling {
                Some((which @ (crate::dlss::DLSS | crate::dlss::DLSS_RR), _, mode)) => {
                    let rr = which == crate::dlss::DLSS_RR;
                    let value = match crate::dlss::model(rr) {
                        Some(model) => format!("{mode}  {model}"),
                        None => mode.to_owned(),
                    };
                    metric(if rr { "DLSS RR" } else { "DLSS" }, value, theme::CYAN)
                }
                Some((which, _, mode)) => {
                    let ditto = which == crate::dlss::DITTO;
                    let library = if ditto { crate::ffx::Library::Ditto } else { crate::ffx::Library::Amd };
                    let version = crate::fsr::version(library).unwrap_or_default();
                    let mode = if mode == "DLAA" { "NATIVE" } else { mode };
                    metric(if ditto { "DITTOSR" } else { "FSR" }, format!("{version}  {mode}").trim().to_owned(), theme::MINT)
                }
                None => metric("UPSCALER", "OFF  THE TITLE UPSCALES".to_owned(), theme::MUTED),
            });
            let each = crate::dlssfg::generated_each();
            group.push(match crate::dlssfg::running().filter(|_| each > 0) {
                None => metric("FRAME GEN", "OFF".to_owned(), theme::MUTED),
                Some(generator) => {
                    let shown = if shown_fps > 0.0 { shown_fps } else { fps * f64::from(each + 1) };
                    let label = match generator {
                        crate::dlssfg::Generator::Dlss => format!("FRAME GEN {}X", each + 1),
                        crate::dlssfg::Generator::Skodar if crate::dlssfg::skodar_is_dlss() => format!("FRAME GEN {}X", each + 1),
                        crate::dlssfg::Generator::Fsr => format!("FSR FRAME GEN {}X", each + 1),
                        other => format!("{} FRAME GEN {}X", other.name().to_uppercase(), each + 1),
                    };
                    StatRow::Metric { label, value: format!("SHOWN {shown:.1} FPS"), color: theme::MINT, bold: true, small: false }
                }
            });
            group.push(match crate::reflex::reading() {
                None => metric("REFLEX", "OFF".to_owned(), theme::MUTED),
                Some(mode) => {
                    let value = if mode == crate::reflex::Mode::Boost { "ON + BOOST" } else { "ON" };
                    StatRow::Metric { label: "REFLEX".to_owned(), value: value.to_owned(), color: theme::MINT, bold: true, small: false }
                }
            });
            let rays = crate::rt::hardware();
            group.push(StatRow::Metric {
                label: "RAY TRACING".to_owned(),
                value: if rays { "HARDWARE (DXR)" } else { "OFF" }.to_owned(),
                color: if rays { theme::PINK } else { theme::MUTED },
                bold: rays,
                small: false,
            });
            groups_out.push(group);
        }
        if parts.gpu {
            let row = |label: &str, value: Option<String>| match value {
                Some(value) => metric(label, value, theme::TEXT),
                None => metric(label, "-".to_owned(), theme::MUTED),
            };
            // Draws skipped show in the warning colour.
            let dropped = f.map_or(0.0, |f| f[DROPPED]);
            groups_out.push(vec![
                row("GPU BUSY", f.map(|f| format!("{:.1} MS", ms * f[BUSY] / 100.0))),
                row("WAITS FOR GPU", f.map(|f| format!("{:.1} MS", f[WAIT]))),
                row("DRAWS", f.map(|f| format!("{:.0}", f[DRAWS]))),
                metric("DROPPED", format!("{dropped:.0}"), if dropped >= 1.0 { theme::CORAL } else { theme::MINT }),
                small("TITLE COPIES", f.map_or_else(|| "-".to_owned(), |f| format!("{:.0} MB", f[COPIED]))),
            ]);
        }
        if parts.memory {
            // Video memory near its budget shows in the warning colour.
            let vram = if budget > 0 && used as f64 > budget as f64 * 0.85 { theme::CORAL } else { theme::TEXT };
            let label = if budget < system { "VRAM LIMIT" } else { "VRAM" };
            let mut group = vec![
                metric("GAME RAM", format!("{:.1} GB", gb(private)), theme::TEXT),
                metric(label, format!("{:.1}/{:.1} GB", gb(used), gb(budget)), vram),
            ];
            if let Some(card) = card {
                group.push(small("KEPT UNDER", format!("{:.1} GB", gb(card.target()))));
            }
            group.push(metric("SHARED", format!("{:.1} GB", gb(shared[1])), theme::MUTED));
            groups_out.push(group);
        }
        if parts.cpu {
            let busy = f.map_or(f32::NAN, |f| f[BUSY] as f32);
            let (limit, tone) = super::limits::limit(Some(fps as f32), busy, making[2]);
            // Little free memory shows in the note's colour.
            let free_colour = if free < (3u64 << 30) { theme::AMBER } else { theme::TEXT };
            let percent = |v: Option<f64>| v.map_or_else(|| "-".to_owned(), |v| format!("{v:.0}%"));
            // Pipelines being made and queued: while there are any, stutter
            // and missing objects are the compiling, not the settings.
            let shaders = if making[3] > 0 {
                metric("SHADERS", format!("{} COMPILING", making[3]), theme::AMBER)
            } else {
                metric("SHADERS", "READY".to_owned(), theme::MUTED)
            };
            groups_out.push(vec![
                metric("LIMIT", limit.to_ascii_uppercase(), colour(tone)),
                metric("CPU GAME", percent(cpu.map(|c| c.0)), theme::TEXT),
                metric("CPU PC", percent(cpu.map(|c| c.1)), theme::TEXT),
                metric("FREE RAM", format!("{:.1}/{:.0} GB", gb(free), gb(total)), free_colour),
                small("RAM + PAGE FILE LEFT", format!("{:.1} GB", gb(commit_left()))),
                shaders,
                metric(
                    "PIPELINES",
                    format!("{} MADE  {} LEFT", making[0] + making[1], making[3]),
                    if making[3] > 0 { theme::AMBER } else { theme::MUTED },
                ),
            ]);
        }
        if parts.specs
            && let Some(host) = host
        {
            groups_out.push(specs(host).into_iter().map(StatRow::Line).collect());
        }
        if parts.cost {
            groups_out.push(vec![small("THIS PANEL", format!("{cost:.0} US A FRAME"))]);
        }
        let mut rows = Vec::new();
        for group in groups_out {
            if !rows.is_empty() {
                rows.push(StatRow::Divider);
            }
            rows.extend(group);
        }

        // The rows under the graphs: where a frame's time goes against 30 FPS
        // and what holds the card's memory, each a bar and a line a part.
        let mut below = Vec::new();
        if parts.graphs {
            if let Some(p) = &self.phases {
                below.extend(phase_rows(p, ms as f32));
            }
            if groups.is_some() {
                let (pieces, lines) = vram_pieces(used);
                let whole = pieces.iter().map(|p| p.amount).sum::<u64>().max(budget).max(used);
                below.push(StatRow::Bar { name: "VRAM", unit: Unit::Bytes, pieces, whole, mark: budget, over: false, hover: None });
                below.extend(lines.iter().map(|p| detail(p, Unit::Bytes)));
            }
        }
        View { rows, graphs: parts.graphs.then(|| self.history.clone()), below }
    }
}

/// The measures of the stats panel at a scale, in pixels.
#[derive(Clone, Copy)]
struct StatsMeasures {
    width: u32,
    pad: u32,
    /// The first row's top, and the room under the last.
    top: u32,
    bottom: u32,
    /// The rows' text and their step down, and the smaller rows'.
    face: u32,
    step: u32,
    small_face: u32,
    small_step: u32,
    /// A dividing line's room, and how far under the row above it lies.
    divider: u32,
    divider_at: u32,
    graph: u32,
    /// The frametime graph's height.
    frametime: u32,
    graph_gap: u32,
}

/// The stats panel's width at 100%.
const STATS_WIDTH: u32 = 264;

fn stats_measures(pct: u32) -> StatsMeasures {
    let lp = layout_scale(pct);
    StatsMeasures {
        width: s(STATS_WIDTH, lp),
        pad: s(10, lp),
        top: bar(pct) + s(7, lp),
        bottom: s(7, lp),
        face: text_px(12, pct),
        step: s(15, lp),
        small_face: text_px(10, pct),
        small_step: s(13, lp),
        divider: s(7, lp),
        divider_at: s(2, lp),
        graph: s(14, lp),
        frametime: s(34, lp),
        graph_gap: s(4, lp),
    }
}

/// The coloured bar along the top of a box.
fn bar(pct: u32) -> u32 {
    s(3, layout_scale(pct))
}

/// The space between a box and the picture's edges, for a picture `height`
/// lines high.
pub(super) fn margin(height: u32) -> u32 {
    s(10, layout_scale(ui_scale(height)))
}

/// Where the stats panel's rows lie: the top of each row, of each graph and
/// of each row under the graphs, and the height of the box that holds them.
struct StatsPlaces {
    rows: Vec<u32>,
    graphs: Vec<u32>,
    below: Vec<u32>,
    height: u32,
}

/// The ground of a time bar past the time a frame may take.
const OVER_BG: Rgb = (62, 62, 66);

/// How far down the next row lies after `row`.
fn row_step(m: &StatsMeasures, row: &StatRow) -> u32 {
    match row {
        StatRow::Metric { small: false, .. } => m.step,
        StatRow::Metric { small: true, .. } | StatRow::Line(_) => m.small_step,
        StatRow::Divider => m.divider,
        StatRow::Bar { .. } => m.graph + m.graph_gap,
    }
}

fn stats_places(rows: &[StatRow], graphs: bool, below: &[StatRow], pct: u32) -> StatsPlaces {
    let m = stats_measures(pct);
    let mut y = m.top;
    let mut tops = Vec::with_capacity(rows.len());
    for row in rows {
        tops.push(y);
        y += row_step(&m, row);
    }
    // A dividing line, unless the graphs and what is under them are all there is.
    if (graphs || !below.is_empty()) && !rows.is_empty() {
        y += m.divider;
    }
    let mut graph_tops = Vec::new();
    if graphs {
        for i in 0..GRAPHS {
            graph_tops.push(y);
            y += graph_height(&m, i) + m.graph_gap;
        }
        y -= m.graph_gap;
        if !below.is_empty() {
            y += m.graph_gap;
        }
    }
    let mut below_tops = Vec::with_capacity(below.len());
    for row in below {
        below_tops.push(y);
        y += row_step(&m, row);
    }
    StatsPlaces { rows: tops, graphs: graph_tops, below: below_tops, height: y + m.bottom }
}

/// The height of graph `i`.
fn graph_height(m: &StatsMeasures, i: usize) -> u32 {
    if i == 0 { m.frametime } else { m.graph }
}

/// Draws `row` at `y` in a stats box `w` wide at `pct` percent.
fn draw_row(c: &mut Canvas, row: &StatRow, y: u32, w: u32, pct: u32) {
    let m = stats_measures(pct);
    let line = border(pct);
    let shade = shadow(pct);
    let (left, right) = (m.pad as i32, (w - m.pad) as i32);
    match row {
        StatRow::Metric { label, value, color, bold, small } => {
            let px = if *small { m.small_face } else { m.face };
            let name = if *small { theme::MUTED } else { theme::LABEL };
            c.text_at(left, y as i32, label, Face::mono(px, false), name, shade, false);
            // (A number too long for its row is cut, not drawn over the name.)
            let room = right - left - c.text_width(label, Face::mono(px, false)) - c.text_width(" ", Face::mono(px, false));
            let value = c.fitted(value, Face::mono(px, *bold), room);
            c.text_at(right, y as i32, value, Face::mono(px, *bold), *color, shade, true);
        }
        StatRow::Line(text) => {
            let face = Face::mono(m.small_face, false);
            let text = c.fitted(text, face, right - left);
            c.text_at(left, y as i32, text, face, theme::MUTED, shade, false);
        }
        StatRow::Divider => c.fill_rect(m.pad, y + m.divider_at, w - m.pad, y + m.divider_at + line, theme::DIVIDER),
        StatRow::Bar { name, pieces, whole, mark, over, hover, .. } => {
            let (x0, x1) = (m.pad, w - m.pad);
            let whole = (*whole).max(1);
            let at_mark = x0 + ((*mark).min(whole) * u64::from(x1 - x0) / whole) as u32;
            c.fill_rect(x0, y, x1, y + m.graph, theme::GRAPH_BG);
            if *over {
                c.fill_rect(at_mark, y, x1, y + m.graph, OVER_BG);
            }
            let face = Face::mono(text_px(9, pct), true);
            for (i, (piece, &(at, end))) in pieces.iter().zip(&spans(pieces, whole, x0, x1)).enumerate() {
                // A line of the background between two parts.
                let right = if end - at > 2 { end - line.max(1) } else { end };
                c.fill_rect(at, y, right, y + m.graph, piece.color);
                if c.text_width(piece.name, face) + 2 <= (right - at) as i32 {
                    c.text_at(at as i32 + 2, y as i32, piece.name, face, theme::BG, 0, false);
                }
                // Under the mouse: a light line along its foot.
                if *hover == Some(i) {
                    c.fill_rect(at, y + m.graph - 2 * line, right, y + m.graph, theme::TEXT);
                }
            }
            if *mark > 0 && (*over || *mark < whole) {
                c.fill_rect(at_mark, y, (at_mark + line).min(x1), y + m.graph, theme::TEXT);
            }
            // Its name in the right corner, on a patch of the bar's
            // background; in the warning colour when the bar is too short for
            // its parts.
            let cut = pieces.iter().map(|p| p.amount).sum::<u64>() > whole;
            let patch = c.text_width(name, face).max(0) as u32 + 2 * line + 2;
            c.fill_rect(x1.saturating_sub(patch).max(x0), y, x1, y + (face.px() + 2 * line).min(m.graph), theme::GRAPH_BG);
            c.text_at(x1 as i32 - 2, y as i32, name, face, if cut { theme::CORAL } else { theme::TEXT }, 0, true);
        }
    }
}

/// The dark box with its border and the accents' gradient along its top.
fn ground(c: &mut Canvas, w: u32, height: u32, pct: u32) {
    c.shade((0.0, 0.0, w as f32, height as f32), theme::BG, theme::ROW_HI, 1.0, 1.0);
    c.stroke_border(border(pct), height, theme::BORDER);
    c.shade((0.0, 0.0, w as f32, bar(pct) as f32), theme::PINK, theme::CYAN, 1.0, 1.0);
}

/// The stats panel's picture at `pct` percent.
fn render_stats(view: &View, pct: u32) -> Option<Canvas> {
    let m = stats_measures(pct);
    let places = stats_places(&view.rows, view.graphs.is_some(), &view.below, pct);
    let (w, height) = (m.width, places.height);
    let mut c = Canvas::new(w, height)?;
    let line = border(pct);
    ground(&mut c, w, height, pct);

    for (row, &y) in view.rows.iter().zip(&places.rows) {
        draw_row(&mut c, row, y, w, pct);
    }
    if let (Some(&first), false) = (places.graphs.first().or(places.below.first()), view.rows.is_empty()) {
        let at = first - m.divider + m.divider_at;
        c.fill_rect(m.pad, at, w - m.pad, at + line, theme::DIVIDER);
    }
    if let Some(history) = &view.graphs {
        let (x0, x1) = (m.pad, w - m.pad);
        let across = x1 - x0;
        for (i, &top) in places.graphs.iter().enumerate() {
            let tall = graph_height(&m, i);
            c.fill_rect(x0, top, x1, top + tall, theme::GRAPH_BG);
            let samples = history.get(i).map_or(&[][..], Vec::as_slice);
            let mut before = None;
            for dx in 0..across {
                // The newest on the right; the whole history across the graph,
                // whatever its width.
                let back = ((across - 1 - dx) as usize * HISTORY) / across as usize;
                let Some(&value) = samples.len().checked_sub(1 + back).and_then(|k| samples.get(k)) else { continue };
                let high = (value.clamp(0.0, 1.0) * tall as f32).round() as u32;
                // A frame slower than 30 FPS stands out.
                let slow = i == 0 && value * FRAMETIME_TOP > TARGET_US as f32 / 1e3 * 1.1;
                let colour = if slow { theme::CORAL } else { GRAPH_COLOURS[i] };
                if i == 0 {
                    // A trace over a dim ground, joined to the frame before.
                    let at = (top + tall - high).min(top + tall - line);
                    let from = before.replace(at).unwrap_or(at);
                    c.fill_rect(x0 + dx, at, x0 + dx + 1, top + tall, theme::DIVIDER);
                    c.fill_rect(x0 + dx, at.min(from), x0 + dx + 1, at.max(from) + line, colour);
                } else {
                    c.fill_rect(x0 + dx, top + tall - high, x0 + dx + 1, top + tall, colour);
                }
            }
            if i == 0 {
                let at = top + tall - (TARGET_US as f32 / 1e3 / FRAMETIME_TOP * tall as f32).round() as u32;
                // Dashed, to be told from the trace.
                for dash in (x0..x1).step_by(6 * line as usize) {
                    c.fill_rect(dash, at, (dash + 3 * line).min(x1), at + line, theme::MUTED);
                }
            }
            // Its name in its corner, on a patch of the graph's background:
            // the bars under it are bright.
            let face = Face::mono(text_px(9, pct), true);
            let label = match samples.last() {
                Some(last) if i == 0 => format!("{} {:.1} MS", GRAPH_NAMES[i], last * FRAMETIME_TOP),
                _ => GRAPH_NAMES[i].to_owned(),
            };
            let label = label.as_str();
            let patch = c.text_width(label, face).max(0) as u32 + 2 * line + 2;
            c.fill_rect(x0, top, (x0 + patch).min(x1), top + (face.px() + 2 * line).min(tall), theme::GRAPH_BG);
            c.text_at(x0 as i32 + 2, top as i32, label, face, theme::TEXT, 0, false);
        }
    }
    for (row, &y) in view.below.iter().zip(&places.below) {
        draw_row(&mut c, row, y, w, pct);
    }
    Some(c)
}

/// The largest scale at most the player's (the picture's own times [`SIZE`]) whose box of `size(pct)`
/// fits an output `width` x `height` with its margin; none under half size.
fn fitting(width: u32, height: u32, size: impl Fn(u32) -> (u32, u32)) -> Option<u32> {
    let edge = 2 * margin(height);
    let factor = *SIZE.lock().unwrap_or_else(|e| e.into_inner());
    let mut pct = ((ui_scale(height) as f32 * factor).round() as u32).clamp(SMALLEST_PCT, LARGEST_PCT);
    loop {
        let (w, h) = size(pct);
        if w + edge <= width && h + edge <= height {
            return Some(pct);
        }
        if pct <= 50 {
            return None;
        }
        pct -= 5;
    }
}

/// The stats panel's picture for an output `width` x `height`.
pub(super) fn picture(view: &View, width: u32, height: u32) -> Option<Picture> {
    let began = Instant::now();
    let pct = fitting(width, height, |pct| {
        (stats_measures(pct).width, stats_places(&view.rows, view.graphs.is_some(), &view.below, pct).height)
    })?;
    let picture = render_stats(view, pct).map(|c| c.picture());
    DRAWING_NS.fetch_add(began.elapsed().as_nanos() as u64, Ordering::Relaxed);
    picture
}

/// The bar under the graphs and its part at `mouse`, given in the box's own
/// pixels: which bar of `below`, counting bars only, and which part. `rows`,
/// `graphs` and `below` as the box is laid out at `pct` percent.
fn bar_hover(rows: &[StatRow], graphs: bool, below: &[StatRow], pct: u32, mouse: (u32, u32)) -> Option<(usize, usize)> {
    let m = stats_measures(pct);
    let places = stats_places(rows, graphs, below, pct);
    let bars = below.iter().zip(&places.below).filter_map(|(row, &top)| match row {
        StatRow::Bar { pieces, whole, .. } => Some((pieces, *whole, top)),
        _ => None,
    });
    bars.enumerate().find_map(|(i, (pieces, whole, top))| {
        if !(top..top + m.graph).contains(&mouse.1) {
            return None;
        }
        let part = spans(pieces, whole, m.pad, m.width - m.pad).iter().position(|&(at, end)| (at..end).contains(&mouse.0))?;
        Some((i, part))
    })
}

/// `below` with the part `hover` (which bar, counting bars only, which
/// part) marked and its line under its bar.
fn hovered(below: &[StatRow], hover: Option<(usize, usize)>) -> Vec<StatRow> {
    let mut out = Vec::with_capacity(below.len() + 1);
    let mut bars = 0;
    for row in below {
        let mut row = row.clone();
        let mut told = None;
        if let StatRow::Bar { pieces, unit, hover: mark, .. } = &mut row {
            if let Some((bar, part)) = hover
                && bar == bars
                && let Some(piece) = pieces.get(part)
            {
                *mark = Some(part);
                told = Some(detail(piece, *unit));
            }
            bars += 1;
        }
        out.push(row);
        out.extend(told);
    }
    out
}

/// The bar's part under the mouse in the panel `base` as it is placed now
/// (`was`: the part marked in it, whose line under its bar makes the box
/// taller): none while the pointer is hidden or off the box.
fn hover_now(base: &View, was: Option<(usize, usize)>) -> Option<(usize, usize)> {
    if !base.below.iter().any(|r| matches!(r, StatRow::Bar { .. })) || !super::cursor_showing() {
        return None;
    }
    let (width, height) = output_size();
    let below = hovered(&base.below, was);
    let graphs = base.graphs.is_some();
    let pct = fitting(width, height, |pct| (stats_measures(pct).width, stats_places(&base.rows, graphs, &below, pct).height))?;
    let (w, h) = (stats_measures(pct).width, stats_places(&base.rows, graphs, &below, pct).height);
    // Where `super::record` copies it.
    let (x, y) = position((width, height), (w, h));
    let (mx, my) = super::client_to_output(super::cursor_client()?, (width, height))?;
    let at = (mx.checked_sub(x)?, my.checked_sub(y)?);
    if at.0 >= w || at.1 >= h {
        return None;
    }
    bar_hover(&base.rows, graphs, &below, pct, at)
}

#[cfg(test)]
mod phase_tests {
    use super::*;

    #[test]
    fn the_presenting_thread_is_the_frames_and_the_parts_add_up() {
        let then = [[0; PLACES]; SLOTS];
        let mut now = then;
        // Thread 2 presents: 2 ms in present and 1 ms executing a frame over 10 frames.
        now[2][Stage::Present as usize] = 20_000_000;
        now[2][Stage::Execute as usize] = 10_000_000;
        // Thread 5 does more submit work but does not present.
        now[5][Stage::Steps as usize] = 90_000_000;
        let p = phases(&then, &now, 10.0);
        assert_eq!(p.frame[Stage::Present as usize], 2.0);
        assert_eq!(p.frame[Stage::Steps as usize], 0.0);
        assert_eq!(p.others, 9.0);
        let rows = phase_rows(&p, 18.0);
        let text: Vec<(String, String)> = rows
            .iter()
            .filter_map(|r| match r {
                StatRow::Metric { label, value, .. } => Some((label.clone(), value.clone())),
                _ => None,
            })
            .collect();
        let expected = [
            ("PHASES PER FRAME", "3.0 + 15.0 = 18.0 MS"),
            ("TITLE'S OWN WORK", "15.0 MS"),
            ("PRESENT", "2.0 MS"),
            ("EXECUTE", "1.0 MS"),
            ("OTHER THREADS", "9.0 MS"),
        ];
        assert_eq!(text, expected.map(|(a, b)| (a.to_owned(), b.to_owned())));
    }
}
