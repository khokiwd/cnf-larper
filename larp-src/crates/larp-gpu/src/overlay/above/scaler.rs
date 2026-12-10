//! A box whose corner is held, scaled by Windows' compositor on the card:
//! its picture is handed over once, and each step of the mouse changes only
//! the scale and the place, so it keeps up with any refresh rate. It has a
//! window of its own over the whole picture; the box's window is moved off
//! the screen meanwhile and comes back when the box is drawn sharp again.

use windows::Win32::Foundation::{COLORREF, HINSTANCE, HMODULE, HWND, POINT};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BOX, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice, ID3D11DeviceContext, ID3D11Texture2D,
};
use windows::Win32::Graphics::DirectComposition::{
    DCOMPOSITION_BITMAP_INTERPOLATION_MODE_LINEAR, DCompositionCreateDevice, IDCompositionDevice, IDCompositionScaleTransform,
    IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::Dwm::{DWMWA_TRANSITIONS_FORCEDISABLED, DwmFlush, DwmSetWindowAttribute};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_ALPHA_MODE_IGNORE, DXGI_FORMAT_B8G8R8A8_UNORM};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Interface, w};

use super::{Picture, darkened};

type Area = (i32, i32, u32, u32);

pub(super) struct Scaler {
    window: HWND,
    context: ID3D11DeviceContext,
    device: IDCompositionDevice,
    /// Holds the visual to the window for as long as it lives.
    _target: IDCompositionTarget,
    visual: IDCompositionVisual,
    scale: IDCompositionScaleTransform,
    /// The box's window it stands in for, the picture's size it was given and
    /// the area it covers; None while no corner is held.
    held: Option<(HWND, (u32, u32), Area)>,
}

impl Scaler {
    pub(super) fn new() -> windows::core::Result<Scaler> {
        // SAFETY: a window, a device and a visual of our own, made and used on this thread.
        unsafe {
            let instance: HINSTANCE = GetModuleHandleW(None)?.into();
            // The class of the boxes' own windows, which `make` registered.
            let window = CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                w!("larp-menu-window"),
                w!("Larper Settings"),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                Some(instance),
                None,
            )?;
            SetLayeredWindowAttributes(window, COLORREF(0), 255, LWA_ALPHA)?;
            let off = 1i32;
            let _ = DwmSetWindowAttribute(window, DWMWA_TRANSITIONS_FORCEDISABLED, (&raw const off).cast(), 4);
            let (mut d3d, mut context) = (None, None);
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut d3d),
                None,
                Some(&mut context),
            )?;
            let (Some(d3d), Some(context)) = (d3d, context) else { return Err(windows::core::Error::from_thread()) };
            let device: IDCompositionDevice = DCompositionCreateDevice(&d3d.cast::<IDXGIDevice>()?)?;
            let target = device.CreateTargetForHwnd(window, true)?;
            let visual = device.CreateVisual()?;
            visual.SetBitmapInterpolationMode(DCOMPOSITION_BITMAP_INTERPOLATION_MODE_LINEAR)?;
            let scale = device.CreateScaleTransform()?;
            visual.SetTransform(&scale)?;
            target.SetRoot(&visual)?;
            Ok(Scaler { window, context, device, _target: target, visual, scale, held: None })
        }
    }

    /// A box is being scaled.
    pub(super) fn active(&self) -> bool {
        self.held.is_some()
    }

    /// Hands `picture` to the compositor, to be shown over `area` of the screen.
    fn take(&mut self, owner: HWND, picture: &Picture, area: Area) -> windows::core::Result<()> {
        let (width, height) = (picture.width, picture.height);
        if width == 0 || height == 0 || picture.pixels.len() < width as usize * height as usize {
            return Err(windows::core::Error::from_thread());
        }
        let level = darkened();
        let pixels: Vec<u8> = picture
            .pixels
            .iter()
            .take(width as usize * height as usize)
            .flat_map(|&[r, g, b]| [level[usize::from(b)], level[usize::from(g)], level[usize::from(r)], 0xFF])
            .collect();
        // SAFETY: our own objects; the box written lies in the part of the
        // texture `BeginDraw` gives, and `pixels` holds all of it.
        unsafe {
            let surface = self.device.CreateSurface(width, height, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_ALPHA_MODE_IGNORE)?;
            let mut offset = POINT::default();
            let texture: ID3D11Texture2D = surface.BeginDraw(None, &mut offset)?;
            let (left, top) = (offset.x as u32, offset.y as u32);
            let into = D3D11_BOX { left, top, front: 0, right: left + width, bottom: top + height, back: 1 };
            self.context.UpdateSubresource(&texture, 0, Some(&into), pixels.as_ptr().cast(), width * 4, 0);
            surface.EndDraw()?;
            self.visual.SetContent(&surface)?;
            SetWindowPos(self.window, Some(HWND_TOPMOST), area.0, area.1, area.2 as i32, area.3 as i32, SWP_NOACTIVATE)?;
        }
        self.held = Some((owner, (width, height), area));
        Ok(())
    }

    /// Shows the picture `size` large at `at` of the screen.
    fn put(&mut self, size: (u32, u32), at: (i32, i32)) -> windows::core::Result<()> {
        let Some((_, from, area)) = self.held else { return Ok(()) };
        // SAFETY: our own objects.
        unsafe {
            self.scale.SetScaleX2(size.0 as f32 / from.0 as f32)?;
            self.scale.SetScaleY2(size.1 as f32 / from.1 as f32)?;
            self.visual.SetOffsetX2((at.0 - area.0) as f32)?;
            self.visual.SetOffsetY2((at.1 - area.1) as f32)?;
            self.device.Commit()
        }
    }

    fn hide(&mut self) {
        self.held = None;
        // SAFETY: our own window and objects.
        unsafe {
            let _ = ShowWindow(self.window, SW_HIDE);
            let _ = self.visual.SetContent(None);
            let _ = self.device.Commit();
        }
    }
}

/// Waits for the compositor to take the next picture; false if it cannot be waited for.
pub(super) fn wait() -> bool {
    // SAFETY: a plain wait.
    unsafe { DwmFlush() }.is_ok()
}

/// Shows `owner`'s box, a corner of it held, `size` large at `at`: true if
/// the compositor does, false if the caller is to stretch it itself.
pub(super) fn follow(scaler: &mut Option<Scaler>, owner: HWND, picture: &Picture, area: Area, size: (u32, u32), at: (i32, i32)) -> bool {
    let Some(s) = scaler.as_mut() else { return false };
    let begins = !s.held.is_some_and(|h| h.0 == owner && h.2 == area);
    let done = (if begins { s.take(owner, picture, area) } else { Ok(()) }).and_then(|()| s.put(size, at));
    if let Err(e) = done {
        tracing::warn!("overlay: the compositor did not scale the box ({e}); it is stretched here instead");
        s.hide();
        *scaler = None;
        return false;
    }
    if begins {
        // SAFETY: our own windows, on this thread. The copy is on the screen
        // before the box's window leaves it.
        unsafe {
            let _ = ShowWindow(s.window, SW_SHOWNOACTIVATE);
            wait();
            let _ = SetWindowPos(owner, None, -32000, -32000, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        }
    }
    true
}

/// `owner`'s box is drawn sharp in its window again: the scaled one goes,
/// once the sharp one is on the screen.
pub(super) fn settle(scaler: &mut Option<Scaler>, owner: HWND) {
    if let Some(s) = scaler.as_mut().filter(|s| s.held.is_some_and(|h| h.0 == owner)) {
        wait();
        s.hide();
    }
}

/// `owner`'s box is no longer shown.
pub(super) fn drop_for(scaler: &mut Option<Scaler>, owner: HWND) {
    if let Some(s) = scaler.as_mut().filter(|s| s.held.is_some_and(|h| h.0 == owner)) {
        s.hide();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Needs a desktop and a graphics card. Shows nothing: the window stays hidden.
    #[test]
    #[ignore]
    fn the_compositor_takes_a_box() {
        super::super::make().unwrap();
        let mut scaler = Scaler::new().unwrap();
        let picture = Picture { width: 64, height: 32, pixels: vec![[40, 80, 120]; 64 * 32] };
        // SAFETY: a plain query for a window that stands in for a box's.
        let owner = unsafe { GetDesktopWindow() };
        scaler.take(owner, &picture, (0, 0, 640, 480)).unwrap();
        scaler.put((128, 64), (10, 10)).unwrap();
        assert!(scaler.active());
        scaler.hide();
        assert!(!scaler.active());
    }
}
