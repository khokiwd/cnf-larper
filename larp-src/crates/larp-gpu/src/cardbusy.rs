//! `LARP_CARD_BUSY` (from larp-winner, on unless `0`): how busy the card really is,
//! by the system's own count, said every [`EVERY`].
//!
//! The layer's own figure ("the card about N% busy" of the frame lines) counts
//! the time something of ours is queued, which also holds while the driver
//! takes a submission in, so it cannot tell a card at its limit from one kept
//! waiting. The system counts the running time of every engine of the card
//! for every process (the "GPU Engine" counters Task Manager shows), so a
//! line here says: this process's share by engine kind (3D, compute, copy and
//! the rest), and what the other programs take beside it. One thread, one
//! look every [`EVERY`]; nothing on a frame's path.
//!
//! The same look says which threads of this process used most of a core
//! ([`busiest`]): a frame rate held by one thread at about 100 % with the
//! card well under it is the processor's limit, not the card's.

use std::collections::BTreeMap;
use std::sync::Once;
use std::time::Duration;

const EVERY: Duration = Duration::from_secs(5);

/// Starts the thread once, only with `LARP_CARD_BUSY=1`: a look walks the
/// system's counters of every program and every thread (some 20 ms of a core),
/// for log lines alone.
pub(crate) fn start() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        if !std::env::var("LARP_CARD_BUSY").is_ok_and(|v| v.trim() == "1") {
            return;
        }
        let _ = std::thread::Builder::new().name("larp-card-busy".into()).spawn(|| {
            watch(EVERY, u64::MAX);
        });
    });
}

/// `pid_1234_luid_0x0_0x1_phys_0_eng_3_engtype_3D` -> `(1234, "3D")`.
fn instance(name: &str) -> Option<(u32, &str)> {
    let rest = name.strip_prefix("pid_")?;
    let (pid, _) = rest.split_once('_')?;
    let (_, kind) = name.rsplit_once("_engtype_")?;
    Some((pid.parse().ok()?, kind))
}

/// The sums of one look: this process's percent by engine kind, the other
/// processes' percent in all, and the one that took most with its percent.
#[derive(Default, Debug, PartialEq)]
struct Sums {
    ours: BTreeMap<String, f64>,
    others: f64,
    most: Option<(u32, f64)>,
}

/// Threads shown in a line, and the least share of a core worth showing.
const THREADS_SHOWN: usize = 6;
const THREAD_LEAST: f64 = 10.0;

/// The threads that used most of a core between two looks `seconds` apart:
/// (id, base priority, percent of one core), most first; and the percent
/// of all threads together. `before` maps a thread to its CPU time then,
/// `now` lists (id, CPU time, base priority), times in 100 ns units.
fn busiest(before: &BTreeMap<u32, u64>, now: &[(u32, u64, i32)], seconds: f64) -> (Vec<(u32, i32, f64)>, f64) {
    if !(seconds > 0.0) {
        return (Vec::new(), 0.0);
    }
    let mut all = 0.0;
    let mut list: Vec<(u32, i32, f64)> = Vec::new();
    for &(id, time, priority) in now {
        // A thread not seen before started in between: all its time counts.
        let used = time.saturating_sub(before.get(&id).copied().unwrap_or(0));
        let percent = used as f64 / 1e5 / seconds;
        all += percent;
        if percent >= THREAD_LEAST {
            list.push((id, priority, percent));
        }
    }
    list.sort_by(|a, b| b.2.total_cmp(&a.2));
    list.truncate(THREADS_SHOWN);
    (list, all)
}

fn sums<'a>(own: u32, items: impl Iterator<Item = (&'a str, f64)>) -> Sums {
    let mut s = Sums::default();
    let mut by_pid: BTreeMap<u32, f64> = BTreeMap::new();
    for (name, percent) in items {
        let Some((pid, kind)) = instance(name) else { continue };
        if !(percent > 0.0) {
            continue;
        }
        if pid == own {
            *s.ours.entry(kind.to_string()).or_default() += percent;
        } else {
            s.others += percent;
            *by_pid.entry(pid).or_default() += percent;
        }
    }
    s.most = by_pid.into_iter().max_by(|a, b| a.1.total_cmp(&b.1));
    s
}

/// This process's threads as (id, CPU time in 100 ns units, base priority).
fn thread_times() -> Option<Vec<(u32, u64, i32)>> {
    use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
    };
    use windows_sys::Win32::System::Threading::{GetThreadTimes, OpenThread, THREAD_QUERY_LIMITED_INFORMATION};
    let own = std::process::id();
    let mut out = Vec::new();
    // SAFETY: a snapshot of the system's threads, read through a correctly
    // sized entry and closed below; thread handles are query-only, closed.
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
        if snap == INVALID_HANDLE_VALUE {
            return None;
        }
        let mut e: THREADENTRY32 = std::mem::zeroed();
        e.dwSize = std::mem::size_of::<THREADENTRY32>() as u32;
        let mut ok = Thread32First(snap, &mut e) != 0;
        while ok {
            if e.th32OwnerProcessID == own {
                let h = OpenThread(THREAD_QUERY_LIMITED_INFORMATION, 0, e.th32ThreadID);
                if !h.is_null() {
                    let (mut c, mut x, mut k, mut u): (FILETIME, FILETIME, FILETIME, FILETIME) = std::mem::zeroed();
                    if GetThreadTimes(h, &mut c, &mut x, &mut k, &mut u) != 0 {
                        let t = |f: FILETIME| (u64::from(f.dwHighDateTime) << 32) | u64::from(f.dwLowDateTime);
                        out.push((e.th32ThreadID, t(k) + t(u), e.tpBasePri));
                    }
                    CloseHandle(h);
                }
            }
            ok = Thread32Next(snap, &mut e) != 0;
        }
        CloseHandle(snap);
    }
    Some(out)
}

/// Looks every `every`, `most` times at most; the looks that gave figures.
fn watch(every: Duration, most: u64) -> u64 {
    use windows_sys::Win32::System::Performance::{
        PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PdhAddEnglishCounterW, PdhCollectQueryData,
        PdhGetFormattedCounterArrayW, PdhOpenQueryW,
    };
    const MORE_DATA: u32 = 0x8000_07D2;
    let path: Vec<u16> = "\\GPU Engine(*)\\Utilization Percentage".encode_utf16().chain([0]).collect();
    // SAFETY: plain calls of the performance counters' interface with
    // pointers to locals that outlive them; the handles live as long as
    // the thread, which is the process's life.
    let (query, counter) = unsafe {
        let mut query = std::mem::zeroed();
        if PdhOpenQueryW(std::ptr::null(), 0, &mut query) as u32 != 0 {
            tracing::debug!("card busy: the system's counters could not be opened");
            return 0;
        }
        let mut counter = std::mem::zeroed();
        if PdhAddEnglishCounterW(query, path.as_ptr(), 0, &mut counter) as u32 != 0 {
            tracing::debug!("card busy: the system has no GPU Engine counters");
            return 0;
        }
        let _ = PdhCollectQueryData(query);
        (query, counter)
    };
    tracing::info!("card busy: the card's use by the system's count is said every 5 s (LARP_CARD_BUSY)");
    let own = std::process::id();
    let mut buffer: Vec<u64> = Vec::new();
    let mut threads_before: BTreeMap<u32, u64> = BTreeMap::new();
    let mut threads_at = std::time::Instant::now();
    if let Some(list) = thread_times() {
        threads_before = list.iter().map(|&(id, time, _)| (id, time)).collect();
    }
    let mut looks = 0;
    for _ in 0..most {
        std::thread::sleep(every);
        // SAFETY: as above; the buffer is as large as the first call asked
        // for, eight-byte aligned, and read only up to the count returned.
        let s = unsafe {
            if PdhCollectQueryData(query) as u32 != 0 {
                continue;
            }
            let (mut bytes, mut count) = (0u32, 0u32);
            let r = PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut bytes, &mut count, std::ptr::null_mut());
            if r as u32 != MORE_DATA || bytes == 0 {
                continue;
            }
            buffer.clear();
            buffer.resize(bytes as usize / 8 + 1, 0);
            let items = buffer.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
            if PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut bytes, &mut count, items) as u32 != 0 {
                continue;
            }
            let mut named: Vec<(String, f64)> = Vec::with_capacity(count as usize);
            for i in 0..count as usize {
                let item = &*items.add(i);
                if item.szName.is_null() || item.FmtValue.CStatus != 0 {
                    continue;
                }
                let mut len = 0;
                while *item.szName.add(len) != 0 {
                    len += 1;
                }
                let name = String::from_utf16_lossy(std::slice::from_raw_parts(item.szName, len));
                named.push((name, item.FmtValue.Anonymous.doubleValue));
            }
            sums(own, named.iter().map(|(n, v)| (n.as_str(), *v)))
        };
        let ours = s.ours.iter().map(|(k, v)| format!("{k} {v:.0} %")).collect::<Vec<_>>().join(", ");
        let most = s.most.map_or(String::new(), |(pid, v)| format!(" (most: process {pid}, {v:.0} %)"));
        tracing::info!(
            "card busy, the system's count over the last 5 s: this process {}; other programs {:.0} %{}",
            if ours.is_empty() { "nothing".to_string() } else { ours },
            s.others,
            most
        );
        if let Some(list) = thread_times() {
            let seconds = threads_at.elapsed().as_secs_f64();
            let (top, all) = busiest(&threads_before, &list, seconds);
            threads_at = std::time::Instant::now();
            threads_before = list.iter().map(|&(id, time, _)| (id, time)).collect();
            let text = top
                .iter()
                .map(|&(id, priority, percent)| {
                    format!("{percent:.0} % thread {id} (priority {priority})")
                })
                .collect::<Vec<_>>()
                .join("; ");
            tracing::info!(
                "processor busy, the system's count over the last 5 s, in percent of one core: all threads {all:.0} %; most: {}",
                if text.is_empty() { "none over 10 %".to_string() } else { text }
            );
        }
        looks += 1;
    }
    looks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instances_are_read_and_summed_by_process_and_kind() {
        assert_eq!(instance("pid_1234_luid_0x00000000_0x0001_phys_0_eng_0_engtype_3D"), Some((1234, "3D")));
        assert_eq!(instance("pid_7_luid_0x0_0x1_phys_0_eng_5_engtype_Compute_0"), Some((7, "Compute_0")));
        assert_eq!(instance("_Total"), None);
        assert_eq!(instance("pid_x_luid_engtype_3D"), None);
        let items = [
            ("pid_10_luid_0x0_0x1_phys_0_eng_0_engtype_3D", 60.0),
            ("pid_10_luid_0x0_0x1_phys_0_eng_1_engtype_3D", 5.0),
            ("pid_10_luid_0x0_0x1_phys_0_eng_3_engtype_Copy", 2.5),
            ("pid_10_luid_0x0_0x1_phys_0_eng_4_engtype_Compute_0", 0.0),
            ("pid_20_luid_0x0_0x1_phys_0_eng_0_engtype_3D", 30.0),
            ("pid_30_luid_0x0_0x1_phys_0_eng_0_engtype_3D", 1.0),
            ("pid_30_luid_0x0_0x1_phys_0_eng_9_engtype_VideoDecode", f64::NAN),
            ("garbage", 99.0),
        ];
        let s = sums(10, items.iter().map(|(n, v)| (*n, *v)));
        assert_eq!(s.ours.get("3D"), Some(&65.0));
        assert_eq!(s.ours.get("Copy"), Some(&2.5));
        assert_eq!(s.ours.len(), 2);
        assert_eq!(s.others, 31.0);
        assert_eq!(s.most, Some((20, 30.0)));
    }

    #[test]
    fn busiest_threads_are_found_from_two_looks() {
        let before: BTreeMap<u32, u64> = [(1, 1_000_000), (2, 0), (3, 50_000_000)].into_iter().collect();
        // 5 s apart; 100 ns units: 50,000,000 is one core for 5 s.
        let now = [(1, 46_000_000, 15), (2, 25_000_000, 10), (3, 52_000_000, 8), (4, 10_000_000, 10)];
        let (top, all) = busiest(&before, &now, 5.0);
        assert_eq!(top.iter().map(|t| t.0).collect::<Vec<_>>(), vec![1, 2, 4]);
        assert!((top[0].2 - 90.0).abs() < 1e-9 && top[0].1 == 15);
        assert!((top[1].2 - 50.0).abs() < 1e-9);
        assert!((top[2].2 - 20.0).abs() < 1e-9);
        assert!((all - 164.0).abs() < 1e-9);
        // A count that went back (a reused id) is nothing, not a wrap.
        assert_eq!(busiest(&before, &[(3, 1, 8)], 5.0), (Vec::new(), 0.0));
        assert_eq!(busiest(&before, &now, 0.0), (Vec::new(), 0.0));
    }

    /// One real look at this PC's counters (no game needed).
    #[test]
    #[ignore = "asks this PC's performance counters"]
    fn one_look_on_this_pc() {
        assert_eq!(watch(Duration::from_secs(1), 1), 1);
    }
}
