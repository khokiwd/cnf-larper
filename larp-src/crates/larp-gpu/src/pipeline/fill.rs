//! `LARP_DRIVER_FILL` (from larp-winner; on here unless `0`): the graphics driver's own shader cache filled at the
//! warm with the pipelines the warm would pass over (`super::blobs::pipeline`).
//!
//! Why: on Windows with NVIDIA a pipeline created from its cached blob
//! (`D3D12_CACHED_PIPELINE_STATE`) is quick only when the driver's own cache
//! of compiled shaders holds it, and that cache is one per exe path
//! (`%LOCALAPPDATA%\D3DSCache\<id>\...dxcache`, an SQLite file whose
//! `app_id` table names the exe). The blobs on disk are shared by every exe
//! path that runs the port; the driver's cache is not. Measured (8 Dec):
//!
//! - the warm's 19,544 creations from blobs at the first start of a copy of
//!   the port in a new folder: 2,175 s of the makers' time (111 ms each);
//!   second start 930 s, third 540 s (28 ms): the driver's cache filling;
//! - the port's own note on the warm before passing over: 102,687 creations
//!   from blobs in 43 to 47 s of the menu's hold (a full driver cache);
//! - a player's sessions: 43 and 48 first draws in play created from blobs
//!   in 50 to 730 ms each (the same range as compiles without a blob, 160 to
//!   1,400 ms): pipelines the warm passed over, whose blobs another exe path
//!   wrote, so this exe path's driver cache never had them; 80 % of the
//!   frames of 120 ms and more had a title thread waiting for a pipeline.
//!
//! What it does: a graphics pipeline the warm would pass over because its
//! blob is on disk is created from the blob instead (and released as the
//! warm releases one it made), unless the ledger says this exe path has
//! created it with this driver before. The driver keeps what it compiled
//! for it; at its first draw it is then created in a few ms.
//!
//! - unset / `0` / `off`: as before (passed over).
//! - `1` / `on` / `auto`: the ledger: `driver-filled/<id>.txt` in the
//!   pipeline cache's folder, `<id>` a hash of the exe's path and the
//!   driver's version, one name a line, appended to at each creation of a
//!   graphics pipeline (at the warm or later, from a blob or compiled). The
//!   first start fills (minutes of the menu's hold with a cold driver cache,
//!   once), later ones only what is new.
//! - `all`: none passed over, every start (the ledger is still written).
//!
//! If the driver drops entries (its cache has a size limit; a driver
//! update empties it, and the ledger's id changes with the version), the
//! ledger would wrongly skip them: creations from a blob of a name on the
//! ledger that took 30 ms or more are counted (`ledger_slow`), and `all`
//! fills again.

use std::collections::HashSet;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Mode {
    Off,
    Auto,
    All,
}

pub(crate) fn mode() -> Mode {
    static MODE: OnceLock<Mode> = OnceLock::new();
    *MODE.get_or_init(|| {
        let mode = match std::env::var("LARP_DRIVER_FILL").map(|v| v.trim().to_ascii_lowercase()).as_deref() {
            Ok("0") | Ok("off") => Mode::Off,
            // On unless switched off (larp-winner has it off unless set).
            Err(_) | Ok("") | Ok("1") | Ok("on") | Ok("auto") => Mode::Auto,
            Ok("all") => Mode::All,
            Ok(other) => {
                tracing::warn!("LARP_DRIVER_FILL={other} is none of 0, 1 (auto) and all; on (auto)");
                Mode::Auto
            }
        };
        if mode != Mode::Off {
            tracing::info!(
                mode = ?mode,
                "LARP_DRIVER_FILL: graphics pipelines the warm would pass over for their blob on disk are created \
                 from it (and released), so the driver's own cache for this exe holds them at their first draw"
            );
        }
        mode
    })
}

/// A creation from a blob this long or longer was the driver compiling.
const SLOW: Duration = Duration::from_millis(30);
/// Lines appended between flushes of the ledger.
const FLUSH_EVERY: u32 = 256;
/// Creations from blobs of ledger names timed at a start before the
/// ledger is trusted ([`created`]): their median at [`SLOW`] or more says the
/// driver's cache was emptied (Disk Cleanup's or Storage Sense's "DirectX
/// Shader Cache") and the ledger is cleared, so this start fills again.
const PROBE: usize = 48;

struct Ledger {
    names: HashSet<String>,
    out: Option<std::io::BufWriter<std::fs::File>>,
    unflushed: u32,
    path: PathBuf,
    read: usize,
    /// The first line of a new ledger.
    header: String,
    /// [`PROBE`]'s times in ms, until it has judged.
    probe: Vec<u32>,
    probed: bool,
    /// Probes that came out slow so far ([`verdict`]).
    slow_probes: u32,
}

static LEDGER: OnceLock<Mutex<Option<Ledger>>> = OnceLock::new();

/// The ledger, read at the first call (at the warm: the device, so the
/// driver's version, is there by then).
fn ledger() -> &'static Mutex<Option<Ledger>> {
    LEDGER.get_or_init(|| Mutex::new(open()))
}

/// The ledger of this exe path and driver, read whole, its file opened to
/// append; `None` with no pipeline cache folder.
fn open() -> Option<Ledger> {
    let dir = super::blobs::dir()?.join("driver-filled");
    let exe = std::env::current_exe().map(|p| p.to_string_lossy().to_lowercase()).unwrap_or_default();
    let driver = super::make::driver_version() as u64;
    let mut hash = blake3::Hasher::new();
    hash.update(exe.as_bytes());
    hash.update(&[0]);
    hash.update(&driver.to_le_bytes());
    let path = dir.join(format!("{}.txt", &hash.finalize().to_hex()[..16]));
    let names: HashSet<String> = std::fs::read_to_string(&path)
        .unwrap_or_default()
        .lines()
        .map(str::trim)
        .filter(|l| l.len() == 32 && l.bytes().all(|b| b.is_ascii_hexdigit()))
        .map(str::to_owned)
        .collect();
    let fresh = !path.exists();
    let out = std::fs::create_dir_all(&dir)
        .and_then(|()| std::fs::OpenOptions::new().create(true).append(true).open(&path))
        .map_err(|e| tracing::warn!(error = %e, path = %path.display(), "LARP_DRIVER_FILL: the ledger cannot be written"))
        .ok()
        .map(std::io::BufWriter::new);
    let header = format!("# exe {exe}, driver {driver:#x}");
    let probed = names.is_empty();
    let mut ledger =
        Ledger { read: names.len(), names, out, unflushed: 0, path, header, probe: Vec::with_capacity(PROBE), probed, slow_probes: 0 };
    if fresh {
        if let Some(out) = ledger.out.as_mut() {
            let _ = writeln!(out, "{}", ledger.header);
        }
    }
    tracing::info!(
        ledger = %ledger.path.display(),
        names = ledger.read,
        driver = format_args!("{driver:#x}"),
        "LARP_DRIVER_FILL: ledger of what this exe has created with this driver"
    );
    Some(ledger)
}

/// Whether the pipeline named `name`, whose blob is on disk, is to be
/// created now (at the warm) rather than passed over.
pub(crate) fn wants(name: &str) -> bool {
    match mode() {
        Mode::Off => false,
        Mode::All => true,
        Mode::Auto => ledger().lock().unwrap_or_else(|e| e.into_inner()).as_ref().map_or(false, |l| !l.names.contains(name)),
    }
}

/// Creations the fill asked for, their time in µs, those of them that took
/// [`SLOW`] or more; creations from a blob of a ledger name later (not at
/// the fill) that took [`SLOW`] or more, and all of them.
static FILLED: AtomicU64 = AtomicU64::new(0);
static FILL_US: AtomicU64 = AtomicU64::new(0);
static FILL_SLOW: AtomicU64 = AtomicU64::new(0);
static LEDGER_SLOW: AtomicU64 = AtomicU64::new(0);
static LEDGER_LOADS: AtomicU64 = AtomicU64::new(0);

/// A graphics pipeline named `name` was created (from its blob in
/// `from_blob`, else compiled), `filling`: at the fill's asking.
pub(crate) fn created(name: &str, filling: bool, from_blob: Option<Duration>) {
    if mode() == Mode::Off || name.is_empty() {
        return;
    }
    if filling {
        FILLED.fetch_add(1, Relaxed);
        if let Some(took) = from_blob {
            FILL_US.fetch_add(took.as_micros() as u64, Relaxed);
            FILL_SLOW.fetch_add(u64::from(took >= SLOW), Relaxed);
        }
    }
    let mut guard = ledger().lock().unwrap_or_else(|e| e.into_inner());
    let Some(l) = guard.as_mut() else { return };
    if l.names.contains(name) {
        if let Some(took) = from_blob.filter(|_| !filling) {
            LEDGER_LOADS.fetch_add(1, Relaxed);
            LEDGER_SLOW.fetch_add(u64::from(took >= SLOW), Relaxed);
            if mode() == Mode::Auto && !l.probed {
                l.probe.push(took.as_millis() as u32);
                if l.probe.len() >= PROBE {
                    judge(l);
                }
            }
        }
        return;
    }
    l.names.insert(name.to_owned());
    if let Some(out) = l.out.as_mut() {
        let _ = writeln!(out, "{name}");
        l.unflushed += 1;
        if l.unflushed >= FLUSH_EVERY {
            let _ = out.flush();
            l.unflushed = 0;
        }
    }
}

/// [`PROBE`] creations from blobs of ledger names timed: if their median
/// is [`SLOW`] or more the driver no longer has what the ledger says, and
/// the ledger is emptied (in memory and on disk) for this start to fill.
fn judge(l: &mut Ledger) {
    l.probe.sort_unstable();
    let median = l.probe[l.probe.len() / 2];
    let of = l.probe.len();
    l.probe.clear();
    match verdict(median, l.slow_probes) {
        Verdict::Has => {
            l.probed = true;
            tracing::info!(median_ms = median, of, slow_probes_before = l.slow_probes, "LARP_DRIVER_FILL: the driver's cache has the ledger's pipelines");
            return;
        }
        Verdict::Again => {
            // larp-winner: one slow probe is not proof. The first creations of a start also pay
            // for the driver opening its cache (13 GB here on 8 Dec 2026, when a probe of 66 ms
            // cleared a ledger of 107,494 names though the cache still held every entry, and
            // 79,912 pipelines were created again during play).
            l.slow_probes += 1;
            tracing::info!(median_ms = median, of, slow_probes = l.slow_probes, "LARP_DRIVER_FILL: a probe of creations from blobs of ledger names was slow; probing again before judging");
            return;
        }
        Verdict::Emptied => l.probed = true,
    }
    tracing::warn!(
        median_ms = median,
        of,
        names = l.names.len(),
        "LARP_DRIVER_FILL: creations from blobs of ledger names are slow, the driver's cache was emptied; the ledger          is cleared and this start fills again"
    );
    l.names.clear();
    l.out = std::fs::File::create(&l.path).ok().map(std::io::BufWriter::new);
    if let Some(out) = l.out.as_mut() {
        let _ = writeln!(out, "{}", l.header);
    }
    l.unflushed = 0;
}

/// What a probe says ([`judge`]).
#[derive(Debug, PartialEq, Clone, Copy)]
enum Verdict {
    /// The driver's cache has the ledger's pipelines.
    Has,
    /// Slow, but not for the [`SLOW_PROBES`]th time running: probe again.
    Again,
    /// Slow [`SLOW_PROBES`] times running: the ledger is cleared.
    Emptied,
}

/// Slow probes in a row before the driver's cache counts as emptied.
const SLOW_PROBES: u32 = 3;

/// The verdict of a probe with `median_ms` after `slow_before` slow ones.
fn verdict(median_ms: u32, slow_before: u32) -> Verdict {
    if u128::from(median_ms) < SLOW.as_millis() {
        Verdict::Has
    } else if slow_before + 1 < SLOW_PROBES {
        Verdict::Again
    } else {
        Verdict::Emptied
    }
}

#[cfg(test)]
mod verdict_tests {
    use super::*;

    #[test]
    fn one_slow_probe_does_not_clear_the_ledger() {
        let slow = SLOW.as_millis() as u32;
        assert_eq!(verdict(0, 0), Verdict::Has);
        assert_eq!(verdict(slow - 1, 2), Verdict::Has);
        assert_eq!(verdict(slow, 0), Verdict::Again);
        assert_eq!(verdict(66, 1), Verdict::Again);
        assert_eq!(verdict(66, SLOW_PROBES - 1), Verdict::Emptied);
    }
}

/// Writes what the ledger holds unwritten (the sweep's save and the end).
pub(crate) fn flush() {
    let Some(ledger) = LEDGER.get() else { return };
    if let Some(l) = ledger.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        if let Some(out) = l.out.as_mut() {
            let _ = out.flush();
        }
        l.unflushed = 0;
    }
}

/// For the "all made" line: off, or the fill's counts.
pub(crate) fn summary() -> String {
    if mode() == Mode::Off {
        return "off".to_owned();
    }
    let (read, now) = ledger()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .map_or((0, 0), |l| (l.read, l.names.len()));
    let filled = FILLED.load(Relaxed);
    format!(
        "{filled} created from blobs in {:.0} s of the makers' time ({:.1} ms each), {} of them {} ms or more; \
         ledger {read} at the start, {now} now; later creations of ledger names from blobs {} with {} slow",
        FILL_US.load(Relaxed) as f64 / 1e6,
        FILL_US.load(Relaxed) as f64 / 1e3 / filled.max(1) as f64,
        FILL_SLOW.load(Relaxed),
        SLOW.as_millis(),
        LEDGER_LOADS.load(Relaxed),
        LEDGER_SLOW.load(Relaxed),
    )
}
