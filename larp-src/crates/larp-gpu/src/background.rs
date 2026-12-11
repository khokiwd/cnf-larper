//! The D3D12 runtime's background processing (the driver compiling shaders
//! again on its "D3D Background Thread"s, for minutes after pipelines were
//! made or loaded) is switched off for the run;
//! `LARP_D3D12_BACKGROUND=1` leaves it on. From larp-dilih 1.3
//! (RicerBoy/DropItLikeItsHot, GPL-3.0-or-later), from dsvk/bandaid, after
//! Darner's `DARNER_D3D12_BACKGROUND`.

use windows::Win32::Graphics::Direct3D12::{
    D3D12_BACKGROUND_PROCESSING_MODE_DISABLE_BACKGROUND_WORK, D3D12_MEASUREMENTS_ACTION_KEEP_ALL, ID3D12Device,
    ID3D12Device6,
};
use windows::core::Interface;

/// Called once the host device is made.
pub(crate) fn at_device(device: &ID3D12Device) {
    if std::env::var("LARP_D3D12_BACKGROUND").is_ok_and(|v| v.trim() == "1") {
        tracing::info!("the runtime's background shader work is left on (LARP_D3D12_BACKGROUND=1)");
        return;
    }
    let Ok(device6) = device.cast::<ID3D12Device6>() else { return };
    // SAFETY: a plain device setting; no event or out value.
    let set = unsafe {
        device6.SetBackgroundProcessingMode(
            D3D12_BACKGROUND_PROCESSING_MODE_DISABLE_BACKGROUND_WORK,
            D3D12_MEASUREMENTS_ACTION_KEEP_ALL,
            None,
            None,
        )
    };
    tracing::info!(ok = set.is_ok(), "the runtime's background shader work is switched off (LARP_D3D12_BACKGROUND=1 leaves it on)");
}
