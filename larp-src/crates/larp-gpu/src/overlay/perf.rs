//! The performance panel's key and counters: F3 (`larp_hle`'s gameinput)
//! shows and hides the panel ([`super::stats`]), and the swap chain's
//! presents are counted here for it.

use std::sync::atomic::{AtomicU64, Ordering};

/// Shows the panel if it is hidden, hides it if it shows.
pub fn toggle() {
    super::stats::toggle();
}

/// Takes hold of the panel at `client` (`super::cursor_client`) if it is
/// shown there, to be moved with [`drag`]; true if it did.
pub fn grab(client: (i32, i32, i32, i32)) -> bool {
    super::stats::grab(client)
}

/// Moves the panel held to follow the mouse.
pub fn drag(client: (i32, i32, i32, i32)) {
    super::stats::drag(client);
}

/// Takes hold of a corner of the panel at `client`, to size it with
/// [`resize`]; true if there is one there.
pub fn grab_corner(client: (i32, i32, i32, i32)) -> bool {
    super::stats::grab_corner(client)
}

/// Sizes the panel held to follow the mouse.
pub fn resize(client: (i32, i32, i32, i32)) {
    super::stats::resize(client);
}

/// Lets go of the panel's corner, if it is held.
pub fn release_corner() {
    super::stats::release_corner();
}

/// Swap chain presents so far, on either path (the title's frames, and
/// frame generation's own with them).
static PRESENTS: AtomicU64 = AtomicU64::new(0);

/// A swap chain present was made.
pub(crate) fn presented() {
    PRESENTS.fetch_add(1, Ordering::Relaxed);
}

/// Frames shown by a present beyond the one it was given: those Streamline's
/// frame generation adds to it.
pub(crate) fn presented_more(n: u64) {
    PRESENTS.fetch_add(n, Ordering::Relaxed);
}

pub(super) fn presents() -> u64 {
    PRESENTS.load(Ordering::Relaxed)
}

/// One of the title's frames reached the host's present (on either path).
pub(crate) fn frame() {
    super::stats::frame();
}

/// The frame line's figures of the second just counted (`host`'s meter): the
/// card's busy share in percent, MB of title memory a frame copied, draws and
/// dropped draws a frame, and ms a frame preparing submissions, of that
/// copying title memory, copying back and waiting for the card.
pub(crate) fn second(figures: [f64; 8]) {
    super::stats::second(figures);
}
