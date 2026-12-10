//! The title's first-person view and field of view.
//!
//! Both come from **worldsmith by worldsmithh** and the worldsmith
//! contributors (GPL-3.0-or-later, <https://github.com/worldsmithh/WorldSmithTrainerVI>),
//! ported here with credit as its NOTICE.md asks:
//!
//! - First person: on every tick of the title's game thread the title's own
//!   view request is called with the first-person view (2), as worldsmith
//!   does, instead of rewriting the view mode inside the camera selector.
//!   Switched off, the view the title had is asked for again. The hooks:
//!   `apps/larp` `hooks.rs` `first_person` (`larp_game::hooks::FirstPerson`).
//! - Field of view: the camera's field of view (a float of the title's camera
//!   object) is multiplied by a percent, held between a floor and a cap, in
//!   a stub on the instruction that reads the object (worldsmith `fov.rs`).
//!
//! The options are the settings' `first_person` (opting in to the View
//! button's cycle, which reaches first person) and `field_of_view`, their
//! rows of the menu.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

const FIRST_PERSON: u32 = 2;
/// The view the title was in when the option went on.
const THIRD_PERSON: u32 = 1;

static ON: AtomicBool = AtomicBool::new(false);
/// A view request is ours, and the title's view before it.
static HELD: AtomicBool = AtomicBool::new(false);
static SAVED: AtomicU32 = AtomicU32::new(THIRD_PERSON);

/// The camera's field of view is multiplied by this (`f32` bits), then held
/// between [`FOV_FLOOR`] and [`FOV_CAP`] (degrees, `f32` bits). Read by the
/// stub of `apps/larp` `hooks.rs`.
pub static FOV_FACTOR: AtomicU32 = AtomicU32::new(0x3F80_0000);
pub static FOV_FLOOR: AtomicU32 = AtomicU32::new(0);
pub static FOV_CAP: AtomicU32 = AtomicU32::new(0x7F7F_FFFF);

/// Worldsmith's cap and floor, in degrees, while the factor is not 1.
const CAP: f32 = 130.0;
const FLOOR: f32 = 1.0;

/// The option `first_person` (`crate::settings`): opted in, the View button
/// (the touchpad's click) is a fourth step of the title's camera cycle
/// ([`view_button`]). Off by default.
static CYCLE: AtomicBool = AtomicBool::new(false);

pub fn set(enabled: bool) {
    CYCLE.store(enabled, Ordering::Release);
    if !enabled {
        engage(false);
    }
}

/// First person on or off (the view request of [`ticking`]).
fn engage(on: bool) {
    ON.store(on, Ordering::Release);
    // First person off is where the cycle's count starts.
    if !on {
        VIEW_STEPS.store(0, Ordering::Relaxed);
    }
}

pub fn on() -> bool {
    ON.load(Ordering::Acquire)
}

/// The field of view as a percent of the title's (100: the title's own).
pub fn set_fov(percent: u32) {
    PERCENT.store(percent.clamp(2, 300), Ordering::Relaxed);
    field_of_view_now();
}

/// The magnification of the zoom (`crate::zoom`; 1: none), over the percent.
pub fn set_zoom(magnification: f32) {
    ZOOMED.store(magnification.max(1.0).to_bits(), Ordering::Relaxed);
    field_of_view_now();
}

static PERCENT: AtomicU32 = AtomicU32::new(100);
static ZOOMED: AtomicU32 = AtomicU32::new(0x3F80_0000);

fn field_of_view_now() {
    let percent = PERCENT.load(Ordering::Relaxed);
    let zoom = f32::from_bits(ZOOMED.load(Ordering::Relaxed));
    let factor = percent as f32 / 100.0 / zoom;
    // At 100% and not zoomed the value passes through untouched.
    let (floor, cap) = if percent == 100 && zoom == 1.0 { (0.0, f32::MAX) } else { (FLOOR, CAP) };
    FOV_FLOOR.store(floor.to_bits(), Ordering::Relaxed);
    FOV_CAP.store(cap.to_bits(), Ordering::Relaxed);
    FOV_FACTOR.store(factor.to_bits(), Ordering::Release);
}

/// Whether the touchpad's click (the View button) is a fourth step of the
/// title's own camera cycle (its three views, then first person): the
/// option `first_person`.
fn cycling() -> bool {
    CYCLE.load(Ordering::Acquire)
}

const UNKNOWN: u32 = u32::MAX;
/// The title's camera cycle has three third-person views (its view mode
/// stays 0 through them: a log of 2026-12-09 shows only 0 and 2, first
/// person, so the layer cannot see which one it is in). The third click
/// would bring the first again, and goes to first person instead.
const CYCLE_LENGTH: u32 = 3;

static VIEW_DOWN: AtomicBool = AtomicBool::new(false);
/// A click the layer took (it went to or left first person) is held back from
/// the title until it is let go.
static VIEW_HELD_BACK: AtomicBool = AtomicBool::new(false);
/// The title's view as the last tick saw it (for the log).
static LAST_VIEW: AtomicU32 = AtomicU32::new(UNKNOWN);
/// Clicks that went to the title since first person was last left (or since
/// the start).
static VIEW_STEPS: AtomicU32 = AtomicU32::new(0);

/// Once a poll of the pads: whether the View button is down. Returns true to
/// hide it from the title.
///
/// The first clicks outside first person go to the title, which cycles its
/// three views; the click that would complete its cycle is held back and
/// first person is asked for, the title staying on its last view. A click in
/// first person leaves it and goes to the title, which comes round to its
/// first view: then three clicks to the next first person.
pub fn view_button(down: bool) -> ViewButton {
    if !cycling() {
        return ViewButton::Pass;
    }
    if due_press() {
        return ViewButton::Press;
    }
    let was = VIEW_DOWN.swap(down, Ordering::Relaxed);
    if !down {
        VIEW_HELD_BACK.store(false, Ordering::Relaxed);
        return ViewButton::Pass;
    }
    if !was {
        let steps = VIEW_STEPS.load(Ordering::Relaxed);
        if on() {
            // The title's own click does nothing in first person: it is held
            // back, and sent once the view is the third person's again
            // ([`ticking`]), so the title comes round from its last view to
            // its first.
            engage(false);
            VIEW_STEPS.store(0, Ordering::Relaxed);
            VIEW_HELD_BACK.store(true, Ordering::Relaxed);
        } else if steps + 1 >= CYCLE_LENGTH {
            engage(true);
            VIEW_STEPS.store(0, Ordering::Relaxed);
            VIEW_HELD_BACK.store(true, Ordering::Relaxed);
        } else {
            VIEW_STEPS.store(steps + 1, Ordering::Relaxed);
        }
        tracing::info!(first_person = on(), clicks_since_first_person = VIEW_STEPS.load(Ordering::Relaxed), "first person cycle: a click");
    }
    if VIEW_HELD_BACK.load(Ordering::Relaxed) { ViewButton::Hide } else { ViewButton::Pass }
}

/// What the layer does with the View button of a poll.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewButton {
    /// As the pad has it.
    Pass,
    /// Not down for the title.
    Hide,
    /// Down for the title, whatever the pad has: the click the layer sends.
    Press,
}

/// The click the layer sends the title after leaving first person: when it
/// starts and ends, in ms of [`now_ms`] (0: none).
static PRESS_FROM: AtomicU64 = AtomicU64::new(0);
static PRESS_UNTIL: AtomicU64 = AtomicU64::new(0);
/// How long after the third-person view is asked for the click is sent, and held.
const PRESS_AFTER_MS: u64 = 150;
const PRESS_FOR_MS: u64 = 120;

fn now_ms() -> u64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed().as_millis() as u64 + 1
}

fn due_press() -> bool {
    let (from, until) = (PRESS_FROM.load(Ordering::Relaxed), PRESS_UNTIL.load(Ordering::Relaxed));
    if from == 0 {
        return false;
    }
    let now = now_ms();
    if now >= until {
        PRESS_FROM.store(0, Ordering::Relaxed);
        return false;
    }
    now >= from
}

/// On a tick of the title's game thread: while the option is on, the title's
/// view request is asked for the first-person view; once off, for the view
/// there was. `mode` is the title's view mode (read; the view the title is
/// in is logged when it changes); `request(view)` is the title's own request.
///
/// # Safety
/// `mode` is the title's view mode, readable, on the game thread.
pub unsafe fn ticking(mode: *const u32, request: impl Fn(u32)) {
    crate::zoom::tick();
    // SAFETY: the caller's view mode.
    let now = unsafe { mode.read_unaligned() };
    let before = LAST_VIEW.swap(now, Ordering::Relaxed);
    if before != now {
        tracing::info!(from = before as i64, to = now, ours = on(), "first person cycle: the title's view changed from {before} to {now}");
    }
    if on() {
        if !HELD.swap(true, Ordering::Relaxed) {
            SAVED.store(if now == FIRST_PERSON { THIRD_PERSON } else { now }, Ordering::Relaxed);
        }
        request(FIRST_PERSON);
    } else if HELD.swap(false, Ordering::Relaxed) {
        request(SAVED.load(Ordering::Relaxed));
        if cycling() && VIEW_HELD_BACK.load(Ordering::Relaxed) {
            let now = now_ms();
            PRESS_UNTIL.store(now + PRESS_AFTER_MS + PRESS_FOR_MS, Ordering::Relaxed);
            PRESS_FROM.store(now + PRESS_AFTER_MS, Ordering::Relaxed);
        }
    }
}

/// The option `full_ads`: in first person, aiming presses the right stick's
/// click once, which is the title's full aim down the sights.
static ADS_ON: AtomicBool = AtomicBool::new(false);

pub fn set_ads(on: bool) {
    ADS_ON.store(on, Ordering::Relaxed);
}

/// The left trigger is held from here, and let go under [`ADS_LET_GO`].
const ADS_HELD: f32 = 0.3;
const ADS_LET_GO: f32 = 0.15;
/// The click comes this long after the trigger, once the title aims, and
/// is held this long.
const ADS_AFTER_MS: u64 = 120;
const ADS_FOR_MS: u64 = 90;

/// When this aim began (ms), while the trigger is held.
#[derive(Default)]
struct Ads(Option<u64>);

impl Ads {
    /// Whether the right stick's click is to be pressed at `ms`.
    fn press(&mut self, trigger: f32, first_person: bool, ms: u64) -> bool {
        if trigger < ADS_LET_GO || !first_person {
            self.0 = None;
            return false;
        }
        if self.0.is_none() && trigger >= ADS_HELD {
            self.0 = Some(ms);
        }
        self.0.is_some_and(|from| (from + ADS_AFTER_MS..from + ADS_AFTER_MS + ADS_FOR_MS).contains(&ms))
    }
}

/// [`Ads::press`] of the pad's poll, by the view the title is in now.
pub fn ads(trigger: f32) -> bool {
    static ADS: std::sync::Mutex<Ads> = std::sync::Mutex::new(Ads(None));
    let first_person = ADS_ON.load(Ordering::Relaxed) && LAST_VIEW.load(Ordering::Relaxed) == FIRST_PERSON;
    ADS.lock().unwrap_or_else(|e| e.into_inner()).press(trigger, first_person, now_ms())
}

#[cfg(test)]
mod ads_tests {
    use super::*;

    #[test]
    fn each_aim_in_first_person_clicks_once() {
        let mut ads = Ads::default();
        assert!(!ads.press(1.0, true, 1000));
        assert!(ads.press(1.0, true, 1000 + ADS_AFTER_MS));
        assert!(!ads.press(1.0, true, 1000 + ADS_AFTER_MS + ADS_FOR_MS));
        assert!(!ads.press(0.2, true, 5000), "a trigger eased is the same aim");
        assert!(!ads.press(0.0, true, 6000));
        assert!(!ads.press(1.0, true, 7000));
        assert!(ads.press(1.0, true, 7000 + ADS_AFTER_MS));
        assert!(!Ads::default().press(1.0, false, 0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::sync::Mutex;

    /// The statics are shared: one test at a time.
    static ONE: Mutex<()> = Mutex::new(());

    fn reset() {
        set(true);
        engage(false);
        HELD.store(false, Ordering::Relaxed);
        LAST_VIEW.store(UNKNOWN, Ordering::Relaxed);
        VIEW_STEPS.store(0, Ordering::Relaxed);
        VIEW_DOWN.store(false, Ordering::Relaxed);
        VIEW_HELD_BACK.store(false, Ordering::Relaxed);
    }

    #[test]
    fn asks_for_first_person_and_gives_the_titles_view_back() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        reset();
        let mode = 0u32;
        let asked = RefCell::new(Vec::new());
        // SAFETY: a u32 of the test's own.
        let tick = || unsafe { ticking(&mode, |v| asked.borrow_mut().push(v)) };
        tick();
        assert!(asked.borrow().is_empty());
        engage(true);
        tick();
        tick();
        assert_eq!(*asked.borrow(), vec![FIRST_PERSON, FIRST_PERSON]);
        engage(false);
        tick();
        tick();
        assert_eq!(*asked.borrow(), vec![FIRST_PERSON, FIRST_PERSON, 0]);
    }

    #[test]
    fn first_person_is_the_fourth_step_of_the_cycle() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        reset();
        // A click: down for a poll, up for one; whether it was held back.
        let click = || {
            let hidden = view_button(true) == ViewButton::Hide;
            view_button(false);
            hidden
        };
        assert!(!click());
        assert!(!click());
        assert!(!on());
        // The third click would bring the title round: first person instead.
        assert!(click());
        assert!(on());
        // The next one leaves it and is held back; the title gets its own click
        // once the third-person view is asked for.
        assert!(click());
        assert!(!on());
        // SAFETY: a u32 of the test's own.
        unsafe { ticking(&0, |_| {}) };
        PRESS_FROM.store(1, Ordering::Relaxed);
        PRESS_UNTIL.store(u64::MAX, Ordering::Relaxed);
        assert_eq!(view_button(false), ViewButton::Press);
        PRESS_FROM.store(0, Ordering::Relaxed);
        // The title's three views, then first person again.
        assert!(!click());
        assert!(!click());
        assert!(click());
        assert!(on());
        // A game that starts in first person (the option on): the first click leaves it.
        reset();
        engage(true);
        assert!(click());
        assert!(!on());
        assert!(!click());
        assert!(!click());
        assert!(click());
        assert!(on());
        reset();
        set(false);
    }

    #[test]
    fn the_field_of_view_is_a_percent_held_between_a_floor_and_a_cap() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        set_fov(125);
        assert_eq!(f32::from_bits(FOV_FACTOR.load(Ordering::Relaxed)), 1.25);
        assert_eq!(f32::from_bits(FOV_CAP.load(Ordering::Relaxed)), 130.0);
        set_fov(100);
        assert_eq!(f32::from_bits(FOV_FACTOR.load(Ordering::Relaxed)), 1.0);
        assert_eq!(f32::from_bits(FOV_CAP.load(Ordering::Relaxed)), f32::MAX);
        set_fov(9999);
        assert_eq!(f32::from_bits(FOV_FACTOR.load(Ordering::Relaxed)), 3.0);
        set_fov(100);
    }
}
