//! The submit path's places, timed in every build for the F3 panel's
//! phases ([`SPENT`], after Darner's `submitzones`), and its zones in the
//! profiler (builds that are its client, `larp_tracy::ON`): the title's queue calls and
//! present, the frame event wait, the layer's places around a submission
//! ([`enter`]), the stages of a submission one after another inside it
//! ([`submission`], [`to`]), and the waits and host calls inside those
//! ([`within`], [`host`]).
//!
//! A place entered is a zone until its guard goes; a stage is a zone from
//! its [`to`] until the next one or the end of the place it is in. A place
//! entered inside a stage is a zone inside the stage's, its own stages end
//! with it, and the stage goes on after it: zones end in the order they
//! began.
//! A reader of the trace finds the frames by "the title's present".

use std::cell::RefCell;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;
use larp_tracy::Zone;

/// A place or stage that has a zone, and its time in [`SPENT`].
#[derive(Clone, Copy)]
pub(crate) enum Place {
    // `Host::submit`, stage by stage.
    /// Waiting for the submission lock.
    Lock,
    /// `plan_card_order`.
    Plan,
    /// `late_blocked` and the settle or wait it asks for.
    Blocked,
    /// The sweep, with the settle made for it.
    Sweep,
    /// `make_waiting`, `shadow::preparing`.
    Begin,
    /// The one write-watch asking, its rechecks and the settles they ask for.
    AskOnce,
    /// `run_deferred` of each list (with its planned fills' wait).
    Steps,
    /// `prelude` of each list.
    Preludes,
    /// `Batch::flush`.
    Flush,
    /// `ask_once_end`, `take_snapshots`, the settle for card results.
    Snapshots,
    PiecesSend,
    TextureSend,
    SmallSend,
    CardBefore,
    /// The host's `ExecuteCommandLists` of the lists, its `Signal`, the
    /// card clock's signal.
    Execute,
    /// After the send: the ranges the flight declares, until the return.
    After,
    /// A submission that is waited for: from its execute to the return.
    Sync,
    // Outside `Host::submit`.
    /// The title's `ExecuteCommandLists`, outside what is below.
    Queue,
    /// `execute_late` around its submission: joining the line of flights.
    Join,
    /// `execute_late` after the join: the settle or wait it asks for
    /// (fewer than 256 lists in the air; bottom-of-pipe writes).
    Most,
    /// `land`: landed flights' lists reset and kept.
    Land,
    /// `queue::release_held`, outside the submissions it makes.
    Release,
    /// The title's present, outside the above.
    Present,
    /// The title's queue `Signal`.
    Signal,
    /// The title's queue `Wait`.
    Wait,
    /// The frame event wait (`frame::wait`, sleeping to the tick).
    FrameWait,
}

/// How many places there are.
pub(crate) const PLACES: usize = Place::FrameWait as usize + 1;
/// Threads timed apart; the last slot holds every thread past the others.
pub(crate) const SLOTS: usize = 32;

/// Nanoseconds spent in each place and stage since the start, per thread
/// ([`slot`]): a place entered inside a stage pauses the stage until it ends.
static SPENT: [[AtomicU64; PLACES]; SLOTS] = [const { [const { AtomicU64::new(0) }; PLACES] }; SLOTS];

/// This thread's slot of [`SPENT`].
fn slot() -> usize {
    static TAKEN: AtomicU64 = AtomicU64::new(0);
    thread_local! {
        static SLOT: usize = (TAKEN.fetch_add(1, Ordering::Relaxed) as usize).min(SLOTS - 1);
    }
    SLOT.with(|s| *s)
}

/// [`SPENT`] now, by slot and place.
pub(crate) fn spent_now() -> [[u64; PLACES]; SLOTS] {
    std::array::from_fn(|t| std::array::from_fn(|p| SPENT[t][p].load(Ordering::Relaxed)))
}

thread_local! {
    /// The places this thread is in, innermost last, each with when its time
    /// last began.
    static TIMED: RefCell<Vec<(Place, Instant)>> = const { RefCell::new(Vec::new()) };
}

/// Adds the innermost place's time up to `now`.
fn count_top(stack: &mut [(Place, Instant)], now: Instant) {
    if let Some((place, since)) = stack.last_mut() {
        SPENT[slot()][*place as usize].fetch_add(now.duration_since(*since).as_nanos() as u64, Ordering::Relaxed);
        *since = now;
    }
}

/// Times `place` from now, inside what the thread is in.
fn time_enter(place: Place) {
    let now = Instant::now();
    TIMED.with(|t| {
        let mut t = t.borrow_mut();
        count_top(&mut t, now);
        t.push((place, now));
    });
}

/// Ends the innermost place's time; the one it was inside goes on.
fn time_leave() {
    let now = Instant::now();
    TIMED.with(|t| {
        let mut t = t.borrow_mut();
        count_top(&mut t, now);
        t.pop();
        if let Some((_, since)) = t.last_mut() {
            *since = now;
        }
    });
}

/// The innermost place becomes `place` (the next stage).
fn time_to(place: Place) {
    TIMED.with(|t| {
        let mut t = t.borrow_mut();
        count_top(&mut t, Instant::now());
        if let Some(top) = t.last_mut() {
            top.0 = place;
        }
    });
}

/// A wait or host call inside a place ([`within`]).
#[derive(Clone, Copy)]
pub(crate) enum Kind {
    /// Waiting for flights to land, or for the card.
    Landings,
    /// Waiting for the submission lock outside a submission.
    Lock,
    /// A host call of the layer's own: list resets and closes,
    /// `ExecuteCommandLists`, `UpdateTileMappings`, signals.
    Host,
}

thread_local! {
    /// The zone of the stage this thread is in.
    static STAGE: RefCell<Option<Zone>> = const { RefCell::new(None) };
}

fn of(place: Place) -> Zone {
    use larp_tracy::location as at;
    if !larp_tracy::connected() {
        return Zone::off();
    }
    Zone::at(match place {
        Place::Lock => at!("submit: the submission lock"),
        Place::Plan => at!("submit: plan_card_order"),
        Place::Blocked => at!("submit: late_blocked"),
        Place::Sweep => at!("submit: sweep"),
        Place::Begin => at!("submit: make_waiting"),
        Place::AskOnce => at!("submit: the write-watch asking"),
        Place::Steps => at!("submit: steps (copies, refreshes, fills)"),
        Place::Preludes => at!("submit: preludes"),
        Place::Flush => at!("submit: flushes"),
        Place::Snapshots => at!("submit: snapshots"),
        Place::PiecesSend => at!("submit: pieces_send"),
        Place::TextureSend => at!("submit: texture_send"),
        Place::SmallSend => at!("submit: small_send"),
        Place::CardBefore => at!("submit: card_before"),
        Place::Execute => at!("submit: execute and signal"),
        Place::After => at!("submit: after the send"),
        Place::Sync => at!("submit: waited-for submission"),
        Place::Queue => at!("the title's ExecuteCommandLists"),
        Place::Join => at!("execute_late: join the line"),
        Place::Most => at!("execute_late: the wait under 256 lists"),
        Place::Land => at!("land: lists reset"),
        Place::Release => at!("release_held"),
        Place::Present => at!("the title's present"),
        Place::Signal => at!("the title's queue Signal"),
        Place::Wait => at!("the title's queue Wait"),
        Place::FrameWait => at!("frame event wait"),
    })
}

/// A place's zone and the stage it interrupts, until the guard goes.
#[must_use]
pub(crate) struct Opened {
    zone: Option<Zone>,
    outer: Option<Zone>,
}

/// In `place` until the guard goes.
pub(crate) fn enter(place: Place) -> Opened {
    time_enter(place);
    if !larp_tracy::ON {
        return Opened { zone: None, outer: None };
    }
    let zone = of(place);
    let outer = STAGE.with(|s| s.take());
    Opened { zone: Some(zone), outer }
}

/// `Host::submit` until the guard goes: its first stage is the lock.
pub(crate) fn submission() -> Opened {
    time_enter(Place::Lock);
    if !larp_tracy::ON {
        return Opened { zone: None, outer: None };
    }
    let zone = larp_tracy::zone!("submission");
    let outer = STAGE.with(|s| s.replace(Some(of(Place::Lock))));
    Opened { zone: Some(zone), outer }
}

impl Drop for Opened {
    fn drop(&mut self) {
        time_leave();
        if !larp_tracy::ON {
            return;
        }
        // Its last stage, then itself, then the stage it interrupted
        // goes on: zones end in the order they began.
        drop(STAGE.with(|s| s.take()));
        drop(self.zone.take());
        let outer = self.outer.take();
        STAGE.with(|s| *s.borrow_mut() = outer);
    }
}

/// The next stage of a submission (or the next part of a place).
pub(crate) fn to(place: Place) {
    time_to(place);
    if !larp_tracy::ON {
        return;
    }
    drop(STAGE.with(|s| s.take()));
    let next = of(place);
    STAGE.with(|s| *s.borrow_mut() = Some(next));
}

/// A wait or host call, a zone until it goes.
pub(crate) fn within(kind: Kind) -> Zone {
    use larp_tracy::location as at;
    if !larp_tracy::connected() {
        return Zone::off();
    }
    Zone::at(match kind {
        Kind::Landings => at!("wait: landings or the card"),
        Kind::Lock => at!("wait: the submission lock"),
        Kind::Host => at!("host call"),
    })
}

/// `f`, a host call of the layer's own ([`Kind::Host`]).
pub(crate) fn host<R>(f: impl FnOnce() -> R) -> R {
    let _host = within(Kind::Host);
    f()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stage's time goes to it until the next stage; a place entered
    /// inside it pauses it and counts on its own.
    #[test]
    fn stages_and_places_inside_them_are_timed_apart() {
        let spent = |place: Place| SPENT[slot()][place as usize].load(Ordering::Relaxed);
        let wait = || std::thread::sleep(std::time::Duration::from_millis(20));
        let before = [Place::Lock, Place::Steps, Place::Land].map(spent);
        {
            let _submission = submission();
            wait();
            to(Place::Steps);
            wait();
            {
                let _inside = enter(Place::Land);
                wait();
            }
            wait();
        }
        let after = [Place::Lock, Place::Steps, Place::Land].map(spent);
        let ms = |i: usize| (after[i] - before[i]) / 1_000_000;
        assert!(ms(0) >= 19 && ms(0) < 200, "lock {}", ms(0));
        assert!(ms(1) >= 38 && ms(1) < 300, "steps {}", ms(1));
        assert!(ms(2) >= 19 && ms(2) < 200, "land {}", ms(2));
        assert!(TIMED.with(|t| t.borrow().is_empty()));
    }
}
