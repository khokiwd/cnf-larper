//! The PostFX effects a player leaves out (the settings' `no_vignette`,
//! `no_screen_gradient`, `no_screen_overlay` and `no_dof`): which are asked,
//! what each shader container then has taken out
//! (`larp_shader::emit::postfx_strips_for`), and how many programs each
//! was found in, which the menu shows.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{LazyLock, Mutex};

use larp_shader::emit::Strips;

/// One of the effects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    Vignette,
    ScreenOverlay,
    ScreenGradient,
    DepthOfField,
    HeatHaze,
    HazeScatter,
    Bloom,
    ChromaticAberration,
}

/// Every effect, in the order of their bits.
const EFFECTS: [Effect; 8] = [
    Effect::Vignette,
    Effect::ScreenOverlay,
    Effect::ScreenGradient,
    Effect::DepthOfField,
    Effect::HeatHaze,
    Effect::HazeScatter,
    Effect::Bloom,
    Effect::ChromaticAberration,
];

static ASKED: [AtomicBool; 8] = [const { AtomicBool::new(false) }; 8];
/// The programs each effect was taken out of, by their containers' hashes.
static FOUND: LazyLock<Mutex<[HashSet<[u8; 32]>; 8]>> = LazyLock::new(Default::default);

/// Leaves `effect` out, or not, from any thread at any time: pipelines with
/// it get a copy made the way now wanted (`crate::pipeline`).
pub fn ask(effect: Effect, leave_out: bool) {
    ASKED[effect as usize].store(leave_out, Ordering::Relaxed);
}

/// The effects wanted in photo mode alone, a bit each: each is asked left
/// out, and is kept while photo mode is open.
static PHOTO_ONLY: AtomicU8 = AtomicU8::new(0);
static PHOTO_OPEN: AtomicBool = AtomicBool::new(false);

/// `effect` in photo mode alone, or not.
pub fn ask_photo_only(effect: Effect, on: bool) {
    let bit = 1 << effect as u8;
    if on {
        PHOTO_ONLY.fetch_or(bit, Ordering::Relaxed);
    } else {
        PHOTO_ONLY.fetch_and(!bit, Ordering::Relaxed);
    }
}

/// The effects wanted in photo mode alone.
pub(crate) fn photo_only() -> Mask {
    PHOTO_ONLY.load(Ordering::Relaxed)
}

/// Photo mode was opened or closed.
pub fn set_photo_open(open: bool) {
    PHOTO_OPEN.store(open, Ordering::Relaxed);
}

fn photo_open() -> bool {
    PHOTO_OPEN.load(Ordering::Relaxed)
}

/// A set of effects left out, a bit each (`1 << Effect`).
pub(crate) type Mask = u8;
pub(crate) const MASKS: usize = 1 << 8;
pub(crate) const ALL: Mask = (MASKS - 1) as Mask;

/// What is to be left out now.
pub(crate) fn wanted() -> Mask {
    let mut mask = (0..ASKED.len()).filter(|&i| ASKED[i].load(Ordering::Relaxed)).fold(0, |m, i| m | 1 << i);
    if photo_open() {
        mask &= !photo_only();
    }
    mask
}

/// What the title's own pipelines are translated without: what was asked for
/// when the first of them was made. Later changes are copies of those.
pub(crate) fn base() -> Mask {
    static BASE: std::sync::OnceLock<Mask> = std::sync::OnceLock::new();
    *BASE.get_or_init(wanted)
}

thread_local! {
    /// What this thread's translations leave out, in place of [`base`].
    static TARGET: std::cell::Cell<Option<Mask>> = const { std::cell::Cell::new(None) };
}

/// Runs `f` with `mask` left out of what it translates.
pub(crate) fn leaving_out<R>(mask: Mask, f: impl FnOnce() -> R) -> R {
    let before = TARGET.replace(Some(mask));
    let out = f();
    TARGET.set(before);
    out
}

fn of_mask(mask: Mask) -> Strips {
    let on = |e: Effect| mask & (1 << e as u8) != 0;
    Strips {
        vignette: on(Effect::Vignette),
        overlay: on(Effect::ScreenOverlay),
        gradient: on(Effect::ScreenGradient),
        dof: on(Effect::DepthOfField),
        haze: on(Effect::HeatHaze),
        scatter: on(Effect::HazeScatter),
        bloom: on(Effect::Bloom),
        fringe: on(Effect::ChromaticAberration),
    }
}

/// `s`'s switches in the order of [`EFFECTS`].
fn flags(s: Strips) -> [bool; 8] {
    [s.vignette, s.overlay, s.gradient, s.dof, s.haze, s.scatter, s.bloom, s.fringe]
}

/// What is taken out of the program of `container` as it is translated now:
/// nothing for most.
pub(crate) fn strips(container: &[u8]) -> Strips {
    larp_shader::emit::postfx_strips_for(container, of_mask(TARGET.get().unwrap_or_else(base)))
}

/// The effects the program of `container` has, whatever is asked.
pub(crate) fn effects(container: &[u8]) -> Mask {
    let s = larp_shader::emit::postfx_strips_for(container, of_mask(ALL));
    flags(s)
        .into_iter()
        .zip(EFFECTS)
        .filter(|(has, _)| *has)
        .fold(0, |m, (_, e)| m | 1 << e as u8)
}

/// Counts the program of `container` as one `strips` were taken out of,
/// and says so in the log the first time.
pub(crate) fn note(container: &[u8], strips: Strips) {
    if !strips.any() {
        return;
    }
    let hash = *blake3::hash(container).as_bytes();
    let mut found = FOUND.lock().unwrap_or_else(|e| e.into_inner());
    let mut new = false;
    for (set, has) in found.iter_mut().zip(flags(strips)) {
        new |= has && set.insert(hash);
    }
    if new {
        let name = blake3::Hash::from_bytes(hash).to_hex();
        tracing::info!(hash = %&name[..16], ?strips, "PostFX effects left out of a program");
    }
}

/// How `effect` stands, for the menu; empty when it is not asked.
pub fn status(effect: Effect) -> String {
    if !ASKED[effect as usize].load(Ordering::Relaxed) {
        return String::new();
    }
    if photo_only() & (1 << effect as u8) != 0 {
        let open = if photo_open() { "photo mode is open" } else { "photo mode is closed" };
        return format!("in photo mode only; {open}");
    }
    match FOUND.lock().unwrap_or_else(|e| e.into_inner())[effect as usize].len() {
        0 => "no shader with it seen yet".to_owned(),
        n => format!("left out of {n} shader(s)"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mask_names_each_effect_by_its_bit() {
        for e in EFFECTS {
            let set = flags(of_mask(1 << e as u8));
            assert_eq!(set.iter().filter(|&&on| on).count(), 1);
            assert!(set[e as usize], "{e:?}");
        }
        assert_eq!(of_mask(ALL), of_mask(0xff));
    }
}
