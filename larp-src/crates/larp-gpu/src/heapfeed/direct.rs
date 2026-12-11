//! The fed heap written in place: its card buffer in card memory the CPU maps
//! (GPU upload heaps), and an announcement written straight into it where that
//! is as safe as the queued copy it replaces. On by default;
//! `LARP_HEAP_DIRECT=0` turns it off. Needs the shards (`LARP_FEED_SHARDS`).
//!
//! After Nipeno (larp-dilih PR #289), as larp-dilih 1.3 carries it
//! (RicerBoy/DropItLikeItsHot, GPL-3.0-or-later, `heapfeed/direct.rs`), fitted
//! to this tree's shards: the cut is made where `take_shards` holds every
//! shard's lock, and a write in place counts among that generation's writers,
//! so the submission waits for its bytes as it does for a queued copy's.
//!
//! Per [`SPAN`]-byte stripe of the heap, two marks, each a host submission
//! number:
//! - `copy`: the submission that took the newest queued copy into the stripe,
//!   or [`PENDING`] while that copy waits to be taken. Until that submission
//!   has finished, a write in place could be overwritten by the older copy, so
//!   the stripe is queued.
//! - `direct`: the first submission that can see the stripe's newest write in
//!   place. While that submission has taken its copies and not finished, a
//!   write in place could change bytes it reads, so the stripe is queued.
//!
//! The marks are read and set under a shard's lock, and a submission's take
//! holds all of them. Two threads announcing the very same bytes at once are
//! not ordered against each other, as their two copies would not be either.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};

/// The bytes of a stripe.
const SPAN: usize = 64 << 10;

/// A stripe's `copy` mark while its newest queued copy waits to be taken.
const PENDING: u64 = u64::MAX;

/// Whether the fed heap is asked for in card memory the CPU maps. Read once.
pub(super) fn wanted() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| !std::env::var("LARP_HEAP_DIRECT").is_ok_and(|v| matches!(v.trim(), "0" | "off")))
}

/// Whether a write in place is safe for a stripe whose marks are `copy` and
/// `direct`, with submissions up to `cut` taken and up to `finished` done.
fn may_write(copy: u64, direct: u64, finished: u64, cut: u64) -> bool {
    let copy_landed = copy <= finished;
    let seen_in_flight = direct > finished && direct <= cut;
    copy_landed && !seen_in_flight
}

/// The two marks of every stripe of the heap.
struct Marks {
    copy: Box<[AtomicU64]>,
    direct: Box<[AtomicU64]>,
}

fn stripes_of(from: usize, to: usize) -> std::ops::RangeInclusive<usize> {
    from / SPAN..=(to - 1) / SPAN
}

impl Marks {
    /// For a heap of `len` bytes whose first fill is queued: every stripe
    /// waits to be taken.
    fn new(len: usize) -> Marks {
        let stripes = len.div_ceil(SPAN);
        Marks {
            copy: (0..stripes).map(|_| AtomicU64::new(PENDING)).collect(),
            direct: (0..stripes).map(|_| AtomicU64::new(0)).collect(),
        }
    }

    /// Whether heap offsets `[from, to)` (`from < to`) may be written in place.
    fn may(&self, from: usize, to: usize, finished: u64, cut: u64) -> bool {
        stripes_of(from, to).all(|s| match (self.copy.get(s), self.direct.get(s)) {
            (Some(c), Some(d)) => may_write(c.load(Relaxed), d.load(Relaxed), finished, cut),
            _ => false,
        })
    }

    /// `[from, to)` written in place with submissions up to `cut` taken: the
    /// next one is the first to see it.
    fn wrote(&self, from: usize, to: usize, cut: u64) {
        for s in stripes_of(from, to) {
            if let Some(d) = self.direct.get(s) {
                d.fetch_max(cut + 1, Relaxed);
            }
        }
    }

    /// Every stripe `[from, to)` touches gets `copy` mark `mark`.
    fn copy_mark(&self, from: usize, to: usize, mark: u64) {
        for s in stripes_of(from, to) {
            if let Some(c) = self.copy.get(s) {
                c.store(mark, Relaxed);
            }
        }
    }
}

static MARKS: OnceLock<Marks> = OnceLock::new();

/// The card buffer as the CPU maps it (0: not in such memory).
static CARD: AtomicUsize = AtomicUsize::new(0);

/// The newest submission that has taken the feed's copies.
static CUT: AtomicU64 = AtomicU64::new(0);

/// Writes in place and their bytes; announcements queued instead and their
/// bytes; since the last line.
static COUNTS: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

/// Whether writes in place are in use: one load.
pub(super) fn in_use() -> bool {
    CARD.load(Relaxed) != 0
}

/// The heap's `len` bytes, mapped at `card`, are going up whole by a queued
/// copy (the first fill). Called once, before the heap's range is known to the
/// announcing threads.
pub(super) fn start(card: *mut u8, len: usize) {
    if MARKS.set(Marks::new(len)).is_ok() {
        CARD.store(card as usize, Relaxed);
        tracing::info!(
            "the title's graphics heap: in card memory the CPU maps, announcements written in place where safe \
             (LARP_HEAP_DIRECT=0 turns it off)"
        );
    }
}

/// Under a shard's lock: where heap offsets `[from, to)` (`from < to`) are to
/// be written in place, marked as written; `None`: queue them.
pub(super) fn claim(from: usize, to: usize) -> Option<*mut u8> {
    let marks = MARKS.get()?;
    let card = CARD.load(Relaxed);
    let cut = CUT.load(Relaxed);
    let bytes = (to - from) as u64;
    if card == 0 || !marks.may(from, to, crate::host::finished(), cut) {
        COUNTS[2].fetch_add(1, Relaxed);
        COUNTS[3].fetch_add(bytes, Relaxed);
        return None;
    }
    marks.wrote(from, to, cut);
    COUNTS[0].fetch_add(1, Relaxed);
    COUNTS[1].fetch_add(bytes, Relaxed);
    Some((card + from) as *mut u8)
}

/// Under a shard's lock: heap offsets `[from, to)` were queued for a copy.
pub(super) fn queued(from: usize, to: usize) {
    if let Some(marks) = MARKS.get() {
        marks.copy_mark(from, to, PENDING);
    }
}

/// With every shard's lock held: submission `number` takes the copies into
/// `ranges` (offset, length), which are all that are queued. A write in place
/// from here on is first seen by the next submission.
pub(super) fn take(number: u64, ranges: impl Iterator<Item = (u64, u64)>) {
    let Some(marks) = MARKS.get() else { return };
    for (at, len) in ranges.filter(|&(_, len)| len > 0) {
        marks.copy_mark(at as usize, (at + len) as usize, number);
    }
    CUT.fetch_max(number, Relaxed);
}

/// The meter's line, when in use.
pub(super) fn line(frames: f64) {
    let c: [u64; 4] = std::array::from_fn(|i| COUNTS[i].swap(0, Relaxed));
    if !in_use() {
        return;
    }
    tracing::info!(
        "the fed graphics heap written in place per frame: {:.0} ranges ({:.2} MB); queued instead {:.1} ({:.3} MB)",
        c[0] as f64 / frames,
        c[1] as f64 / 1e6 / frames,
        c[2] as f64 / frames,
        c[3] as f64 / 1e6 / frames,
    );
}

#[cfg(test)]
mod tests {
    use super::{Marks, PENDING, SPAN, may_write};

    #[test]
    fn a_pending_copy_keeps_the_stripe_queued() {
        // Copy taken by submission 10; 9 finished: not yet run.
        assert!(!may_write(10, 0, 9, 9));
        assert!(!may_write(10, 0, 9, 12));
        assert!(may_write(10, 0, 10, 12));
        // Not taken yet: never landed, whatever has finished.
        assert!(!may_write(PENDING, 0, u64::MAX - 1, u64::MAX - 1));
    }

    #[test]
    fn a_submission_in_flight_that_sees_the_stripe_keeps_it_queued() {
        assert!(!may_write(0, 7, 6, 7));
        assert!(may_write(0, 7, 6, 6));
        assert!(may_write(0, 7, 7, 9));
    }

    #[test]
    fn the_first_fill_holds_every_stripe_until_it_has_run() {
        let m = Marks::new(3 * SPAN + 1);
        assert!(!m.may(0, 1, 50, 50));
        assert!(!m.may(3 * SPAN, 3 * SPAN + 1, 50, 50));
        m.copy_mark(0, 3 * SPAN + 1, 51);
        assert!(!m.may(0, 3 * SPAN + 1, 50, 51));
        assert!(m.may(0, 3 * SPAN + 1, 51, 51));
        // Past the heap: not in place.
        assert!(!m.may(4 * SPAN, 4 * SPAN + 1, 51, 51));
    }

    #[test]
    fn a_write_in_place_holds_its_stripe_while_its_first_viewer_runs() {
        let m = Marks::new(2 * SPAN);
        m.copy_mark(0, 2 * SPAN, 1);
        m.wrote(10, 20, 7);
        assert!(m.may(0, 30, 7, 7));
        assert!(!m.may(0, 30, 7, 8));
        assert!(m.may(SPAN, SPAN + 30, 7, 8));
        assert!(m.may(0, 30, 8, 9));
        // A copy queued holds a range over two stripes by either.
        m.copy_mark(SPAN, SPAN + 4, PENDING);
        assert!(!m.may(SPAN - 4, SPAN + 4, 8, 9));
    }
}

#[cfg(test)]
mod device_tests {
    /// A mapped heap in the card's memory can be made and written here.
    #[test]
    #[ignore = "requires a D3D12 device with GPU upload heaps"]
    fn a_mapped_heap_is_made_and_written() {
        let host = crate::host::host().expect("a D3D12 device");
        let size = 32 << 20;
        let (_buffer, _heap, data) =
            host.uav_buffer_in_mapped_heap(crate::hostmem::Pool::FedHeap, size).expect("GPU upload heaps");
        // SAFETY: the buffer's first and last bytes, mapped.
        unsafe {
            data.write(0x5a);
            data.add(size as usize - 1).write(0xa5);
            assert_eq!(data.read_volatile(), 0x5a);
            assert_eq!(data.add(size as usize - 1).read_volatile(), 0xa5);
        }
    }
}
