//! The F1 menu's box in a window of its own above the game's, laid over the
//! picture by Windows' own compositor after every frame, generated or not.
//! Frame generation does not move or smear it, and it looks the same with
//! frame generation on and off. Its colours are darkened ([`DARKENED`]) to
//! those of the box copied into an HDR picture.
//!
//! The window takes no input and no focus: clicks go through it to the
//! game's, where the menu reads them as before, and the box is placed as the
//! copy into the picture is. It is drawn in the screen's own pixels: a window
//! drawn smaller and stretched by Windows' scaling has blurred text. While it cannot be shown the box
//! is copied into the picture. `LARP_MENU_WINDOW=0` turns it off.

use std::sync::Once;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

use super::{Content, Picture, Place, SLOTS, f1, stats};

mod scaler;
use scaler::Scaler;

/// Whether the window shows the box now (it is then not copied into the picture).
static SHOWING: AtomicBool = AtomicBool::new(false);

pub(super) fn showing() -> bool {
    SHOWING.load(Ordering::Acquire)
}

/// The window cannot be had or filled: the box is copied into the picture.
static FAILED: AtomicBool = AtomicBool::new(false);

fn wanted() -> bool {
    static WANTED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *WANTED.get_or_init(|| !std::env::var("LARP_MENU_WINDOW").is_ok_and(|v| v.trim() == "0"))
}

/// Whether the menu is the window's to show: it is then not drawn for the
/// picture, from the first present on, so that it does not change its look
/// as the window comes up.
pub(super) fn takes() -> bool {
    let menu = matches!(
        *SLOTS[Place::Middle as usize].panel.lock().unwrap_or_else(|e| e.into_inner()),
        Some((_, Content::Menu(_)))
    );
    menu && wanted()
        && !FAILED.load(Ordering::Acquire)
        && crate::host::shown_window().and_then(picture_area).is_some()
}

/// Whether the performance panel's window shows it now.
static SHOWING_STATS: AtomicBool = AtomicBool::new(false);

/// Whether the performance panel is a window's to show, as the menu is
/// ([`takes`]): frame generation does not touch it then, and it moves and
/// sizes at the mouse's pace.
pub(super) fn takes_stats() -> bool {
    let panel = matches!(*SLOTS[Place::Corner as usize].panel.lock().unwrap_or_else(|e| e.into_inner()), Some((_, Content::Stats(_))));
    panel && wanted() && !FAILED.load(Ordering::Acquire) && crate::host::shown_window().and_then(picture_area).is_some()
}

/// The performance panel's window.
#[derive(Default)]
struct Corner {
    window: Option<HWND>,
    surface: Option<Surface>,
    drawn: Option<(u64, (i32, i32, u32, u32))>,
    put: (i32, i32),
    source: Option<Picture>,
    stretched: Option<((u32, u32), (i32, i32))>,
}

impl Corner {
    /// Draws, places or hides the panel as it now is.
    fn step(&mut self, scaler: &mut Option<Scaler>) {
        let slot = &SLOTS[Place::Corner as usize];
        let target = slot.shown.load(Ordering::Acquire).then(crate::host::shown_window).flatten().and_then(picture_area);
        let mut shows = false;
        if let Some(area) = target {
            if self.window.is_none() {
                match make() {
                    Ok(made) => self.window = Some(made),
                    Err(e) => {
                        tracing::warn!("overlay: no window for the performance panel ({e}); it is drawn in the picture");
                        FAILED.store(true, Ordering::Release);
                        return;
                    }
                }
            }
            let panel = slot.panel.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|(n, c)| (*n, c.clone()));
            if let (Some(window), Some((number, Content::Stats(view)))) = (self.window, panel) {
                shows = self.show(window, number, &view, area, scaler);
            }
        }
        let Some(window) = self.window else { return };
        let was = SHOWING_STATS.load(Ordering::Acquire);
        if shows && !was {
            // SAFETY: our window, on its own thread.
            unsafe {
                let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
                let _ = SetWindowPos(window, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
            SHOWING_STATS.store(true, Ordering::Release);
        } else if !shows && was {
            SHOWING_STATS.store(false, Ordering::Release);
            (self.drawn, self.source, self.stretched) = (None, None, None);
            scaler::drop_for(scaler, window);
            // SAFETY: as above.
            unsafe {
                let _ = ShowWindow(window, SW_HIDE);
            }
        }
    }

    fn show(&mut self, window: HWND, number: u64, view: &stats::View, area: (i32, i32, u32, u32), scaler: &mut Option<Scaler>) -> bool {
        let output = (area.2, area.3);
        stats::output(output.0, output.1);
        let inset = stats::margin(output.1);
        // Where on the screen a box of `size` goes, kept for the mouse.
        let place = |size: (u32, u32)| {
            let (x, y) = stats::corner(output, size, inset);
            (area.0 + x as i32, area.1 + y as i32)
        };
        // A corner held: stretched to follow the mouse, drawn again when let go.
        if stats::resizing() && self.drawn.is_some_and(|d| d.1 == area) {
            let Some(source) = self.source.as_ref() else { return true };
            let mut at = POINT::default();
            // SAFETY: a point to fill.
            if unsafe { GetCursorPos(&mut at) }.is_ok() {
                let within = |v: i32, size: u32| v.clamp(0, size as i32 - 1);
                stats::resize((within(at.x - area.0, area.2), within(at.y - area.1, area.3), area.2 as i32, area.3 as i32));
            }
            let Some(held) = stats::held_size() else { return true };
            let size = (held.0.clamp(1, area.2), held.1.clamp(1, area.3));
            let to = (size, place(size));
            if scaler::follow(scaler, window, source, area, size, to.1) {
                (self.stretched, self.put) = (Some(to), to.1);
                return true;
            }
            if self.stretched != Some(to) {
                if self.surface.as_ref().is_none_or(|s| s.size.0 < size.0 || s.size.1 < size.1 || (self.stretched.is_none() && s.size != output)) {
                    self.surface = Surface::new(output);
                }
                if let Some(s) = self.surface.as_mut()
                    && s.give_stretched(window, source, size, to.1).is_ok()
                {
                    (self.stretched, self.put) = (Some(to), to.1);
                }
            }
            return true;
        }
        if self.drawn == Some((number, area)) && self.stretched.is_none() {
            let at = self.surface.as_ref().map_or(self.put, |s| place(s.size));
            if at != self.put {
                // SAFETY: our window, on its own thread.
                let _ = unsafe { SetWindowPos(window, None, at.0, at.1, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE) };
                self.put = at;
            }
            return true;
        }
        let Some(picture) = stats::picture(view, output.0, output.1) else { return false };
        let size = (picture.width, picture.height);
        if self.surface.as_ref().is_none_or(|s| s.size != size) {
            self.surface = Surface::new(size);
        }
        let at = place(size);
        match self.surface.as_mut().map(|s| s.give(window, &picture, at)) {
            Some(Ok(())) => {
                (self.drawn, self.put, self.stretched, self.source) = (Some((number, area)), at, None, Some(picture));
                scaler::settle(scaler, window);
                true
            }
            Some(Err(e)) => {
                FAILED.store(true, Ordering::Release);
                tracing::warn!("overlay: the performance panel's window not updated ({e})");
                false
            }
            None => false,
        }
    }
}

/// Starts the windows' thread, once; called when the menu or the performance panel is first shown.
pub(super) fn start() {
    static START: Once = Once::new();
    START.call_once(|| {
        if !wanted() {
            return;
        }
        if let Err(e) = std::thread::Builder::new().name("larp: menu window".to_owned()).spawn(run) {
            FAILED.store(true, Ordering::Release);
            tracing::warn!("overlay: no thread for the menu's window ({e}); the menu is drawn in the picture");
        }
    });
}

unsafe extern "system" fn procedure(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: the system's own handling of a message of our window.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

/// The window: layered, over the others, no input, no focus, not in the taskbar.
fn make() -> windows::core::Result<HWND> {
    let class = w!("larp-menu-window");
    // SAFETY: a class and a window of our own, made and used on this thread.
    unsafe {
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        let described = WNDCLASSW { lpfnWndProc: Some(procedure), hInstance: instance, lpszClassName: class, ..Default::default() };
        RegisterClassW(&described);
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class,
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
        )
    }
}

/// Where the picture is on the screen (the game window's client area), with
/// one of this process's windows in front and not minimised.
fn picture_area(game: HWND) -> Option<(i32, i32, u32, u32)> {
    // SAFETY: plain queries of the foreground window and the game's.
    unsafe {
        let mut process = 0;
        GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut process));
        if process != std::process::id() || IsIconic(game).as_bool() {
            return None;
        }
        let mut rect = RECT::default();
        GetClientRect(game, &mut rect).ok()?;
        let mut corner = POINT::default();
        if !ClientToScreen(game, &mut corner).as_bool() {
            return None;
        }
        let (w, h) = (rect.right - rect.left, rect.bottom - rect.top);
        (w > 0 && h > 0).then_some((corner.x, corner.y, w as u32, h as u32))
    }
}

/// A colour's level as the window is given it, at points between which it
/// runs straight: what the box's level came out as when it was copied into
/// the HDR picture, measured from screenshots of both, the same for red,
/// green and blue.
const DARKENED: &[(u8, u8)] =
    &[(0, 0), (7, 1), (12, 2), (20, 5), (27, 12), (35, 19), (44, 27), (57, 36), (191, 140), (203, 150), (212, 162), (220, 173), (233, 185), (255, 206)];

/// [`DARKENED`] for every level.
fn darkened() -> [u8; 256] {
    std::array::from_fn(|v| {
        let after = DARKENED.iter().position(|&(from, _)| usize::from(from) >= v).unwrap_or(DARKENED.len() - 1).max(1);
        let ((x0, y0), (x1, y1)) = (DARKENED[after - 1], DARKENED[after]);
        let t = (v as f32 - f32::from(x0)) / f32::from(x1 - x0);
        (f32::from(y0) + (f32::from(y1) - f32::from(y0)) * t).round() as u8
    })
}

/// The bitmap the window is given its pixels from, kept while the size holds.
struct Surface {
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
    size: (u32, u32),
}

impl Surface {
    fn new((width, height): (u32, u32)) -> Option<Surface> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width as i32,
                // Negative: the top row first.
                biHeight: -(height as i32),
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        // SAFETY: a device context and a bitmap of our own, freed in `drop`.
        unsafe {
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                return None;
            }
            let mut bits = std::ptr::null_mut();
            let Ok(bitmap) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) else {
                let _ = DeleteDC(dc);
                return None;
            };
            let old = SelectObject(dc, bitmap.into());
            Some(Surface { dc, bitmap, old, bits: bits.cast(), size: (width, height) })
        }
    }

    /// `picture`, of this size, at `(x, y)` of the screen in `window`.
    fn give(&mut self, window: HWND, picture: &Picture, (x, y): (i32, i32)) -> windows::core::Result<()> {
        let (width, height) = self.size;
        // SAFETY: the bitmap holds `width * height * 4` bytes, ours alone.
        let to = unsafe { std::slice::from_raw_parts_mut(self.bits, width as usize * height as usize * 4) };
        let level = darkened();
        for (to, &[r, g, b]) in to.chunks_exact_mut(4).zip(&picture.pixels) {
            to.copy_from_slice(&[level[usize::from(b)], level[usize::from(g)], level[usize::from(r)], 0xFF]);
        }
        self.update(window, (x, y), (width, height))
    }

    /// `picture` stretched to `size` (no larger than this bitmap), at `at` of
    /// the screen: the box while a corner is held, without drawing it again.
    fn give_stretched(&mut self, window: HWND, picture: &Picture, size: (u32, u32), at: (i32, i32)) -> windows::core::Result<()> {
        let (width, height) = self.size;
        // SAFETY: as in `give`.
        let to = unsafe { std::slice::from_raw_parts_mut(self.bits, width as usize * height as usize * 4) };
        stretch(picture, size, &darkened(), to, width as usize * 4);
        self.update(window, at, size)
    }

    /// Shows the bitmap's upper left `size` in `window` at `(x, y)`.
    fn update(&mut self, window: HWND, (x, y): (i32, i32), (width, height): (u32, u32)) -> windows::core::Result<()> {
        let at = POINT { x, y };
        let size = SIZE { cx: width as i32, cy: height as i32 };
        let from = POINT::default();
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: 0 };
        // SAFETY: our window and bitmap; every pointer is to a local.
        unsafe {
            UpdateLayeredWindow(window, None, Some(&at), Some(&size), Some(self.dc), Some(&from), COLORREF(0), Some(&blend), ULW_OPAQUE)
        }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        // SAFETY: the objects `new` made.
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

/// How many threads share the rows of a box being stretched.
const BANDS: usize = 4;

/// `picture` into `to` (rows `pitch` bytes apart, blue first) at `size`,
/// each pixel between the four nearest of the picture's, its levels through
/// `level`.
fn stretch(picture: &Picture, (width, height): (u32, u32), level: &[u8; 256], to: &mut [u8], pitch: usize) {
    let (sw, sh) = (picture.width as usize, picture.height as usize);
    if sw == 0 || sh == 0 || width == 0 || height == 0 || picture.pixels.len() < sw * sh {
        return;
    }
    // Where on the source a pixel of the stretched box lies: the one before,
    // the one after and how far from the first to the second, of 256.
    let along = |i: u32, from: usize, into: u32| {
        let at = ((i as f32 + 0.5) * from as f32 / into as f32 - 0.5).clamp(0.0, (from - 1) as f32);
        let before = at as usize;
        (before, (before + 1).min(from - 1), ((at - before as f32) * 256.0) as u32)
    };
    let across: Vec<_> = (0..width).map(|x| along(x, sw, width)).collect();
    let band = (height as usize).div_ceil(BANDS).max(1);
    let (across, along) = (&across, &along);
    std::thread::scope(|scope| {
        for (n, rows) in to[..pitch * height as usize].chunks_mut(pitch * band).enumerate() {
            scope.spawn(move || {
                for (r, row) in rows.chunks_exact_mut(pitch).enumerate() {
                    let (y0, y1, fy) = along((n * band + r) as u32, sh, height);
                    let (above, below) = (&picture.pixels[y0 * sw..][..sw], &picture.pixels[y1 * sw..][..sw]);
                    for (out, &(x0, x1, fx)) in row.chunks_exact_mut(4).zip(across) {
                        let mix = |c: usize| {
                            let top = u32::from(above[x0][c]) * (256 - fx) + u32::from(above[x1][c]) * fx;
                            let bottom = u32::from(below[x0][c]) * (256 - fx) + u32::from(below[x1][c]) * fx;
                            level[((top * (256 - fy) + bottom * fy) >> 16) as usize]
                        };
                        out.copy_from_slice(&[mix(2), mix(1), mix(0), 0xFF]);
                    }
                }
            });
        }
    });
}

fn run() {
    let mut window: Option<HWND> = None;
    let mut surface: Option<Surface> = None;
    // The panel's number and the area it is drawn for, and where it was put.
    let mut drawn: Option<(u64, (i32, i32, u32, u32))> = None;
    let mut put = (0, 0);
    // The box last drawn, and the size and place it is stretched to while a
    // corner is held.
    let mut source: Option<Picture> = None;
    let mut stretched: Option<((u32, u32), (i32, i32))> = None;
    let mut corner = Corner::default();
    // What scales a box while its corner is held; made when a box is first
    // shown, so that the first corner taken does not wait for it.
    let mut scaler: Option<Scaler> = None;
    let mut scaler_tried = false;
    // This thread measures and draws in the screen's pixels, whatever the
    // process declared of itself.
    // SAFETY: this thread's own setting.
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    loop {
        let slot = &SLOTS[Place::Middle as usize];
        let open = slot.shown.load(Ordering::Acquire);
        let target = open
            .then(crate::host::shown_window)
            .flatten()
            .and_then(picture_area);
        let mut shows = false;
        if let Some(area) = target {
            if window.is_none() {
                match make() {
                    Ok(made) => window = Some(made),
                    Err(e) => {
                        tracing::warn!("overlay: no window for the menu ({e}); it is drawn in the picture");
                        FAILED.store(true, Ordering::Release);
                        return;
                    }
                }
            }
            let panel = slot.panel.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|(n, c)| (*n, c.clone()));
            if let (Some(window), Some((number, Content::Menu(view)))) = (window, panel) {
                // Where on the screen a box of `size` goes: as the copy puts it.
                let place = |size| {
                    let (x, y) = f1::corner((area.2, area.3), size);
                    (area.0 + x as i32, area.1 + y as i32)
                };
                // A corner held: the box as it was drawn is stretched to
                // follow the mouse, as often as it moves; it is drawn again,
                // sharp, when the corner is let go.
                if f1::resizing() && source.is_some() && drawn.is_some_and(|d| d.1 == area) {
                    let mut at = POINT::default();
                    // SAFETY: a point to fill.
                    if unsafe { GetCursorPos(&mut at) }.is_ok() {
                        let within = |v: i32, size: u32| v.clamp(0, size as i32 - 1);
                        f1::resize_to((within(at.x - area.0, area.2), within(at.y - area.1, area.3), area.2 as i32, area.3 as i32));
                    }
                    let held = f1::held_size(area.3);
                    let size = (held.0.min(area.2), held.1.min(area.3));
                    let to = (size, place(size));
                    shows = true;
                    if source.as_ref().is_some_and(|picture| scaler::follow(&mut scaler, window, picture, area, size, to.1)) {
                        (stretched, put) = (Some(to), to.1);
                    } else if stretched != Some(to) {
                        // One bitmap of the whole area for as long as the corner is held.
                        if surface.as_ref().is_none_or(|s| s.size.0 < size.0 || s.size.1 < size.1 || (stretched.is_none() && s.size != (area.2, area.3))) {
                            surface = Surface::new((area.2, area.3));
                        }
                        if let (Some(s), Some(picture)) = (surface.as_mut(), source.as_ref()) {
                            if s.give_stretched(window, picture, size, to.1).is_ok() {
                                stretched = Some(to);
                                put = to.1;
                            }
                        }
                    }
                } else if drawn == Some((number, area)) && stretched.is_none() {
                    shows = true;
                    let at = surface.as_ref().map_or(put, |s| place(s.size));
                    if at != put {
                        // Held and moved: the same picture, elsewhere.
                        // SAFETY: our window, on its own thread.
                        let _ = unsafe { SetWindowPos(window, None, at.0, at.1, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE) };
                        put = at;
                    }
                } else if let Some(picture) = f1::picture(&view, area.2, area.3) {
                    let size = (picture.width, picture.height);
                    if surface.as_ref().is_none_or(|s| s.size != size) {
                        surface = Surface::new(size);
                    }
                    let at = place(size);
                    match surface.as_mut().map(|s| s.give(window, &picture, at)) {
                        Some(Ok(())) => {
                            drawn = Some((number, area));
                            put = at;
                            shows = true;
                            stretched = None;
                            source = Some(picture);
                            scaler::settle(&mut scaler, window);
                        }
                        Some(Err(e)) => {
                            FAILED.store(true, Ordering::Release);
                            static SAID: Once = Once::new();
                            SAID.call_once(|| tracing::warn!("overlay: the menu's window not updated ({e})"));
                        }
                        None => {}
                    }
                }
            }
        }
        if let Some(window) = window {
            if shows && !showing() {
                // SAFETY: our window, on its own thread.
                unsafe {
                    let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
                    let _ = SetWindowPos(window, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                }
                SHOWING.store(true, Ordering::Release);
            } else if !shows && showing() {
                SHOWING.store(false, Ordering::Release);
                drawn = None;
                stretched = None;
                source = None;
                scaler::drop_for(&mut scaler, window);
                // SAFETY: as above.
                unsafe {
                    let _ = ShowWindow(window, SW_HIDE);
                }
            }
            // SAFETY: this thread's own messages.
            unsafe {
                let mut message = MSG::default();
                while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&message);
                }
            }
        }
        let had = SHOWING_STATS.load(Ordering::Acquire);
        corner.step(&mut scaler);
        if !scaler_tried && (showing() || SHOWING_STATS.load(Ordering::Acquire)) {
            scaler_tried = true;
            scaler = Scaler::new()
                .inspect_err(|e| tracing::warn!("overlay: the compositor cannot scale the boxes ({e}); they are stretched here while resized"))
                .ok();
        }
        // The menu stays above the panel.
        if !had && SHOWING_STATS.load(Ordering::Acquire) && showing() {
            if let Some(window) = window {
                // SAFETY: our window, on its own thread.
                let _ = unsafe { SetWindowPos(window, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
            }
        }
        // SAFETY: this thread's own messages.
        unsafe {
            let mut message = MSG::default();
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&message);
            }
        }
        // A box being scaled steps with the compositor, once a refresh of the screen.
        if scaler.as_ref().is_some_and(Scaler::active) && scaler::wait() {
            continue;
        }
        std::thread::sleep(Duration::from_millis(if f1::resizing() || stats::resizing() {
            1
        } else if open || SHOWING_STATS.load(Ordering::Acquire) {
            4
        } else {
            15
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_box_stretched_to_its_own_size_is_itself_and_larger_runs_between() {
        let picture = Picture { width: 2, height: 1, pixels: vec![[0, 10, 20], [100, 110, 120]] };
        let same: [u8; 256] = std::array::from_fn(|v| v as u8);
        let mut to = vec![0u8; 8];
        stretch(&picture, (2, 1), &same, &mut to, 8);
        assert_eq!(to, [20, 10, 0, 255, 120, 110, 100, 255]);
        let mut to = vec![0u8; 16 * 2];
        stretch(&picture, (4, 2), &same, &mut to, 16);
        assert_eq!(to[..4], [20, 10, 0, 255]);
        assert_eq!(to[12..16], [120, 110, 100, 255]);
        assert!(to[4] > 20 && to[4] < to[8] && to[8] < 120);
        assert_eq!(to[..16], to[16..]);
    }

    #[test]
    fn darkened_runs_through_its_points() {
        let level = darkened();
        for &(from, to) in DARKENED {
            assert_eq!(level[usize::from(from)], to);
        }
        assert!(level.windows(2).all(|pair| pair[0] <= pair[1]));
    }
}
