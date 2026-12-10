//! Whether photo mode is open, for the effects wanted there alone (an
//! effect's `= photo` in the settings; `larp_gpu`'s `strips`).
//!
//! The title keeps a pointer at +0xA02D000 to a number that is 2 while photo
//! mode is open (its code at +0x73D330 compares it so, and picks the context
//! named `PhotoMode` by it). It is read twenty times a second; nothing of the
//! title is written. Seen to go to 2 with photo mode and back with it, and
//! not with the pause menu.

use std::time::Duration;

/// The build these places were read in: the first bytes of the code at
/// +0x73D330.
const CHECK: (usize, [u8; 5]) = (0x73_D330, [0x48, 0x8B, 0x05, 0xC9, 0xFC]);
const MODE: usize = 0xA02_D000;
const OPEN: u32 = 2;

/// `N` bytes at `at`, none where they cannot be read.
fn read<const N: usize>(at: usize) -> Option<[u8; N]> {
    use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let mut out = [0u8; N];
    let mut done = 0;
    // SAFETY: the system checks the source; the destination holds `N` bytes.
    let ok = unsafe { ReadProcessMemory(GetCurrentProcess(), at as *const _, out.as_mut_ptr().cast(), N, &mut done) };
    (ok != 0 && done == N).then_some(out)
}

/// Watches the image at `base` for photo mode, if it is the build read, for
/// effects wanted there alone (which may be asked at any time).
pub fn start(base: usize) {
    if read::<5>(base + CHECK.0) != Some(CHECK.1) {
        tracing::warn!("effects in photo mode only: not for this build of the title; there it is off in play and in photo mode");
        return;
    }
    let watch = move || {
        let mut was = false;
        loop {
            std::thread::sleep(Duration::from_millis(50));
            let open = read::<8>(base + MODE)
                .map(u64::from_le_bytes)
                .filter(|&p| p != 0)
                .and_then(|p| read::<4>(p as usize))
                .is_some_and(|v| u32::from_le_bytes(v) == OPEN);
            if open != was {
                was = open;
                larp_hle::settings::set_photo_open(open);
                tracing::info!(open, "photo mode: the effects of photo mode only follow it");
            }
        }
    };
    match std::thread::Builder::new().name("larp: photo mode".to_owned()).spawn(watch) {
        Ok(_) => tracing::info!("photo mode: watched, for effects wanted there only"),
        Err(e) => tracing::warn!("effects in photo mode only: no thread ({e}); it stays off"),
    }
}
