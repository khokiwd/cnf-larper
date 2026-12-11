//! Diagnostics: the render targets of a frame in the log (`LARP_LOG_TARGETS=1`).
//!
//! Every 300th title frame the targets the title draws to are noted as they are bound: each
//! texture once, with its size, format and flags, the place it was first
//! bound at, how many target sets it was in, and whether the upscaler's
//! dispatch took it as its colour, depth, motion vectors, exposure or
//! output. The list is written to the log when the next frame begins, only
//! if the frame set its targets [`SCENE_SETS`] times or more (a menu or a
//! loading screen sets a few; a world, dozens), and at most [`MAX_DUMPS`]
//! times. `LARP_LOG_TARGETS_EVERY=<n>` changes the 300. Nothing is noted
//! without the variable.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D12::{D3D12_RESOURCE_DESC, ID3D12Resource};

use crate::object::This;

/// Whether the variable is set.
pub(crate) fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("LARP_LOG_TARGETS").is_some_and(|v| !v.is_empty() && v != "0"))
}

fn every() -> u64 {
    static N: OnceLock<u64> = OnceLock::new();
    *N.get_or_init(|| std::env::var("LARP_LOG_TARGETS_EVERY").ok().and_then(|n| n.parse().ok()).filter(|&n| n > 0).unwrap_or(300))
}

#[derive(Default)]
struct Entry {
    texture: usize,
    first_set: u32,
    first_slot: String,
    sets: u32,
    roles: Vec<&'static str>,
}

#[derive(Default)]
struct Frame {
    number: u64,
    active: bool,
    sets: u32,
    entries: Vec<Entry>,
    index: HashMap<usize, usize>,
}

/// Target sets a frame needs to be written (a frame with a world in it).
const SCENE_SETS: u32 = 20;
/// The most frames written.
const MAX_DUMPS: u64 = 8;

static STATE: Mutex<Option<Frame>> = Mutex::new(None);
static DUMPS: AtomicU64 = AtomicU64::new(0);
static ANNOUNCED: AtomicBool = AtomicBool::new(false);

/// Moves on to the frame now begun, writing the last one's list if it was one noted.
fn tick(st: &mut Frame) {
    let now = crate::frame::current();
    if now == st.number {
        return;
    }
    if st.active && st.sets >= SCENE_SETS && DUMPS.load(Relaxed) < MAX_DUMPS {
        write(st);
    }
    *st = Frame { number: now, active: now % every() == 0, ..Frame::default() };
    if !ANNOUNCED.swap(true, Relaxed) {
        tracing::info!(every = every(), "render targets (LARP_LOG_TARGETS): listed every this many title frames");
    }
}

fn entry<'a>(st: &'a mut Frame, texture: usize) -> &'a mut Entry {
    let at = match st.index.get(&texture) {
        Some(&at) => at,
        None => {
            st.entries.push(Entry { texture, first_set: st.sets, ..Entry::default() });
            st.index.insert(texture, st.entries.len() - 1);
            st.entries.len() - 1
        }
    };
    &mut st.entries[at]
}

/// The title set its targets: the colour targets in slot order, and the depth target (0: none).
pub(crate) fn note_targets(targets: &[usize], depth: usize) {
    if !enabled() {
        return;
    }
    let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let st = guard.get_or_insert_with(Frame::default);
    tick(st);
    if !st.active {
        return;
    }
    st.sets += 1;
    for (slot, &t) in targets.iter().enumerate() {
        let e = entry(st, t);
        if e.sets == 0 {
            e.first_slot = format!("colour {slot} of {}", targets.len());
        }
        e.sets += 1;
    }
    if depth != 0 {
        let e = entry(st, depth);
        if e.sets == 0 {
            e.first_slot = "depth".to_owned();
        }
        e.sets += 1;
    }
}

/// The upscaler's dispatch named these: colour, depth, motion vectors, exposure, output.
pub(crate) fn note_upscale(resources: [usize; 5]) {
    if !enabled() {
        return;
    }
    let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let st = guard.get_or_insert_with(Frame::default);
    tick(st);
    if !st.active {
        return;
    }
    for (t, role) in resources.into_iter().zip(["UPSCALER COLOUR", "UPSCALER DEPTH", "UPSCALER MOTION VECTORS", "UPSCALER EXPOSURE", "UPSCALER OUTPUT"]) {
        if t != 0 {
            let e = entry(st, t);
            if e.first_slot.is_empty() {
                e.first_slot = "not bound as a target".to_owned();
            }
            e.roles.push(role);
        }
    }
}

fn format_name(f: i32) -> String {
    let n = match f {
        0 => "UNKNOWN",
        2 => "R32G32B32A32_FLOAT",
        10 => "R16G16B16A16_FLOAT",
        11 => "R16G16B16A16_UNORM",
        13 => "R16G16B16A16_SNORM",
        16 => "R32G32_FLOAT",
        24 => "R10G10B10A2_UNORM",
        26 => "R11G11B10_FLOAT",
        28 => "R8G8B8A8_UNORM",
        29 => "R8G8B8A8_UNORM_SRGB",
        31 => "R8G8B8A8_SNORM",
        34 => "R16G16_FLOAT",
        35 => "R16G16_UNORM",
        37 => "R16G16_SNORM",
        40 => "D32_FLOAT",
        41 => "R32_FLOAT",
        44 => "D24_UNORM_S8_UINT",
        45 => "R24_UNORM_X8_TYPELESS",
        49 => "R8G8_UNORM",
        54 => "R16_FLOAT",
        55 => "D16_UNORM",
        56 => "R16_UNORM",
        61 => "R8_UNORM",
        87 => "B8G8R8A8_UNORM",
        r if (1..=116).contains(&r) => return format!("DXGI_FORMAT {r}"),
        r => return format!("{r}"),
    };
    n.to_owned()
}

fn describe(texture: usize) -> String {
    let Some(res) = crate::resource::host_resource(texture as This) else {
        return "no host copy".to_owned();
    };
    let res: &ID3D12Resource = res;
    // SAFETY: a live host texture.
    let d: D3D12_RESOURCE_DESC = unsafe { res.GetDesc() };
    format!(
        "{}x{} x{} mips {} {} samples {} flags {:#x}",
        d.Width,
        d.Height,
        d.DepthOrArraySize,
        d.MipLevels,
        format_name(d.Format.0),
        d.SampleDesc.Count,
        d.Flags.0
    )
}

fn write(st: &Frame) {
    let n = DUMPS.fetch_add(1, Relaxed) + 1;
    tracing::info!(
        frame = st.number,
        textures = st.entries.len(),
        target_sets = st.sets,
        dump = n,
        "render targets: frame {} (flags: 0x1 render target, 0x2 depth-stencil, 0x4 unordered access, 0x8 shader reads denied)",
        st.number
    );
    for (i, e) in st.entries.iter().enumerate() {
        let roles = if e.roles.is_empty() { String::new() } else { format!(" <= {}", e.roles.join(", ")) };
        tracing::info!(
            "render target {i:3}: {:#x} {} | first at set {} as {} | in {} sets{roles}",
            e.texture,
            describe(e.texture),
            e.first_set,
            e.first_slot,
            e.sets
        );
    }
}
