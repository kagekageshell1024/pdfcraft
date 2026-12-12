//! Keeps the custom (integrated) title bar's undecorated window truly borderless on Windows
//! (#8845, #8793, #9040), and its maximized window clear of the taskbar (#9586).
//!
//! winit 0.30 gives an undecorated window the `WS_CAPTION | WS_BORDER` styles and hides the
//! non-client area by spreading the client rect over it (`WM_NCCALCSIZE`). On some systems the
//! desktop compositor still reserves that frame for the window surface: the content is drawn
//! offset by the caption and border, leaving a black bar at the top, while the pointer keeps the
//! un-offset client coordinates, so a click lands above the control that is drawn under it.
//!
//! PhotoCraft (storytold/photocraft#2401, #2246), VectorCraft, FigCraft and DesignCraft fixed the
//! same symptom the same way: strip `WS_CAPTION`/`WS_BORDER` and have Windows recalculate the
//! frame. winit puts the styles back whenever it changes the window flags (maximize, restore,
//! ...), so the guard runs every frame; once they are gone it only reads the style.
//!
//! Without a caption, Windows maximizes the window over the whole monitor: it covers the taskbar,
//! and an auto-hidden taskbar never comes up, because a window covering the monitor reads as a
//! full-screen one. So a maximized window is put back on the monitor's work area, and where the
//! work area is the whole monitor (the taskbar hides itself) a few pixels are left free at the
//! bottom, where Windows 11 keeps the taskbar, for the pointer to bring it up.
//!
//! The app runs the guard only while it draws the frame itself (PdfCraft JA: not after a switch
//! to Use system title bar, whose OS caption the guard would take away).
//!
//! The Windows calls go through safe `winsafe` wrappers; the workspace forbids `unsafe`, and
//! winsafe cannot wrap a raw handle without it, so the window is found among the UI thread's
//! windows by its handle, as `window_placement` does.

use std::sync::Weak;

use winit::raw_window_handle::{HasWindowHandle as _, RawWindowHandle};
use winsafe::{HWND, HwndPlace, POINT, RECT, SIZE, co};

/// The rows a maximized window leaves free at the bottom of a monitor whose taskbar hides itself.
const AUTO_HIDE_GAP: i32 = 2;

/// A guard that keeps `window` borderless; the app calls it once per frame on the UI thread while
/// it draws the frame. `strip_now` takes the frame off at once (the window starts with the app's
/// title bar). `None` when the window's handle is not a Win32 one.
pub(super) fn guard(window: &std::sync::Arc<winit::window::Window>, strip_now: bool) -> Option<Box<dyn FnMut()>> {
    let RawWindowHandle::Win32(raw) = window.window_handle().ok()?.as_raw() else { return None };
    let target = raw.hwnd.get();
    let root: Weak<winit::window::Window> = std::sync::Arc::downgrade(window);
    let guard = move || {
        // The window is gone once the app is closing.
        if root.upgrade().is_none() {
            return;
        }
        let _ = winsafe::EnumThreadWindows(winsafe::GetCurrentThreadId(), |hwnd| {
            if hwnd.ptr() as isize == target {
                strip(&hwnd);
                keep_clear_of_the_taskbar(&hwnd);
            }
            true
        });
    };
    let mut guard: Box<dyn FnMut()> = Box::new(guard);
    if strip_now {
        guard();
    }
    Some(guard)
}

/// Removes `WS_CAPTION`/`WS_BORDER` and has Windows recalculate the frame. A no-op once they are
/// gone, so it is cheap to call every frame.
fn strip(hwnd: &HWND) {
    let style = hwnd.style();
    let without = borderless(style);
    if without.raw() == style.raw() {
        return;
    }
    hwnd.set_style(without);
    let _ = hwnd.SetWindowPos(
        HwndPlace::None,
        POINT::new(),
        SIZE::new(),
        co::SWP::FRAMECHANGED | co::SWP::NOMOVE | co::SWP::NOSIZE | co::SWP::NOZORDER | co::SWP::NOACTIVATE,
    );
}

/// Puts a maximized window back on [`maximized_rect`] of its monitor. A no-op while the window is
/// not maximized or is already there, so it is cheap to call every frame.
fn keep_clear_of_the_taskbar(hwnd: &HWND) {
    if !hwnd.IsZoomed() {
        return;
    }
    let Ok(monitor) = hwnd.MonitorFromWindow(co::MONITOR::DEFAULTTONEAREST).GetMonitorInfo() else { return };
    let Ok(now) = hwnd.GetWindowRect() else { return };
    let Some(rect) = maximized_rect(monitor.rcMonitor, monitor.rcWork) else { return };
    if now == rect {
        return;
    }
    let _ = hwnd.SetWindowPos(
        HwndPlace::None,
        POINT { x: rect.left, y: rect.top },
        SIZE { cx: rect.right - rect.left, cy: rect.bottom - rect.top },
        co::SWP::NOZORDER | co::SWP::NOOWNERZORDER | co::SWP::NOACTIVATE,
    );
}

/// Where a maximized window of the app's frame goes on a monitor: its work area, less
/// [`AUTO_HIDE_GAP`] rows at the bottom when the work area is the whole monitor, so the window
/// never covers the monitor and an auto-hidden taskbar can come up. `None` for an empty work area.
fn maximized_rect(monitor: RECT, work: RECT) -> Option<RECT> {
    if work.right <= work.left || work.bottom - work.top <= AUTO_HIDE_GAP {
        return None;
    }
    Some(if work == monitor { RECT { bottom: work.bottom - AUTO_HIDE_GAP, ..work } } else { work })
}

/// `style` without the OS title bar and frame (`WS_CAPTION`, which already includes `WS_BORDER`).
/// The sizing border (`WS_THICKFRAME`) stays, so edge resizing and Aero snap keep working.
fn borderless(style: co::WS) -> co::WS {
    style & !(co::WS::CAPTION | co::WS::BORDER)
}

#[cfg(test)]
mod tests {
    use super::{AUTO_HIDE_GAP, borderless, maximized_rect};
    use winsafe::{RECT, co};

    #[test]
    fn the_borderless_style_drops_the_caption_and_border_only() {
        // `WS_CAPTION` is 0x00c0_0000 and already contains `WS_BORDER` (0x0080_0000).
        let decorated = co::WS::CAPTION | co::WS::BORDER | co::WS::SYSMENU | co::WS::THICKFRAME | co::WS::MAXIMIZEBOX | co::WS::MINIMIZEBOX;
        let bare = borderless(decorated);
        assert!(!bare.has(co::WS::CAPTION), "caption gone");
        assert!(!bare.has(co::WS::BORDER), "border gone");
        assert!(bare.has(co::WS::THICKFRAME), "edge resizing kept");
        assert!(bare.has(co::WS::MAXIMIZEBOX) && bare.has(co::WS::SYSMENU), "window buttons kept");
        // Already borderless: unchanged, so the per-frame call does nothing.
        assert_eq!(bare.raw(), borderless(bare).raw());
    }

    #[test]
    fn a_maximized_window_leaves_the_taskbar_and_its_edge_free() {
        let monitor = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
        // A taskbar that stays: the window keeps to the work area above it.
        let work = RECT { bottom: 1032, ..monitor };
        assert!(maximized_rect(monitor, work) == Some(work));
        // A taskbar that hides itself: the work area is the whole monitor, and the window stops
        // short of its bottom edge, so it never covers the monitor.
        let rect = maximized_rect(monitor, monitor).expect("a rectangle");
        assert!(rect.bottom < monitor.bottom && rect.bottom >= monitor.bottom - AUTO_HIDE_GAP);
        assert!(rect.left == monitor.left && rect.top == monitor.top && rect.right == monitor.right);
        // A second monitor left of the first, without a taskbar of its own, keeps its origin.
        let left = RECT { left: -1280, top: 100, right: 0, bottom: 1124 };
        assert!(maximized_rect(left, left).is_some_and(|r| r.left == left.left && r.top == left.top && r.bottom < left.bottom));
        assert!(maximized_rect(monitor, RECT { left: 5, top: 0, right: 5, bottom: 1080 }).is_none());
    }
}
