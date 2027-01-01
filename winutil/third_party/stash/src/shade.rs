//! Round corners and a shadow for the settings on Windows 10. Windows 11 gives them to any window that asks. Before that it doesn't know
//! the question, and that answer is how this tells the two apart: on Windows 11 nothing in here is ever made. The same file in every app.

use std::{
    cell::Cell,
    ptr,
    sync::atomic::{AtomicBool, Ordering::Relaxed},
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM},
    Graphics::{Dwm::*, Gdi::*},
    System::{LibraryLoader::GetModuleHandleW, Threading::GetCurrentThreadId},
    UI::{Accessibility::*, HiDpi::*, WindowsAndMessaging::*},
};

/// How round the corners are, before scaling. As Windows 11 has them.
pub const ROUND: f32 = 8.0;
/// How far the shadow goes, and how much lower than the window it lies.
const SOFT: f32 = 26.0;
const LOWER: f32 = 7.0;

/// Whether the window should be round now, and Windows won't see to it.
static OURS: AtomicBool = AtomicBool::new(false);

/// Asks Windows to make this window round or leave it square, and remembers if that's up to us.
pub fn round(window: HWND, on: bool) {
    let corner = if on { DWMWCP_ROUND } else { DWMWCP_DONOTROUND };
    let said = unsafe { DwmSetWindowAttribute(window, DWMWA_WINDOW_CORNER_PREFERENCE as u32, (&raw const corner).cast(), 4) };
    OURS.store(on && said < 0, Relaxed);
    if cuts() {
        clear(window);
    }
}

/// What isn't drawn on is seen through from now on, and there's no shadow of Windows' own, which would be square.
fn clear(window: HWND) {
    unsafe {
        let none = CreateRectRgn(0, 0, -1, -1);
        DwmEnableBlurBehindWindow(window, &DWM_BLURBEHIND { dwFlags: DWM_BB_ENABLE | DWM_BB_BLURREGION, fEnable: 1, hRgnBlur: none, fTransitionOnMaximized: 0 });
        DeleteObject(none);
        let never = DWMNCRP_DISABLED;
        DwmSetWindowAttribute(window, DWMWA_NCRENDERING_POLICY as u32, (&raw const never).cast(), 4);
    }
}

/// Whether the corners have to be cut out of the picture.
pub fn cuts() -> bool {
    OURS.load(Relaxed)
}

#[derive(Clone, Copy)]
struct Shade { window: HWND, hook: HWINEVENTHOOK, size: (i32, i32), dpi: u32 }

thread_local! {
    /// The one window it lies under is this thread's.
    static UNDER: Cell<HWND> = const { Cell::new(ptr::null_mut()) };
    static SHADE: Cell<Option<Shade>> = const { Cell::new(None) };
}

/// Whether it's really on the screen. A visible window can be minimised, or cloaked: drawn, but not shown.
fn seen(window: HWND) -> bool {
    let mut cloaked = 0u32;
    unsafe {
        DwmGetWindowAttribute(window, DWMWA_CLOAKED as u32, (&raw mut cloaked).cast(), 4);
        IsIconic(window) == 0 && cloaked == 0
    }
}

/// Puts the shadow where the window is, right below it. For the window's own thread, whenever something about the window has changed.
pub fn follow(window: HWND) {
    if !cuts() || unsafe { IsWindowVisible(window) } == 0 {
        if let Some(shade) = SHADE.take() {
            unsafe {
                UnhookWinEvent(shade.hook);
                DestroyWindow(shade.window);
            }
        }
        return;
    }
    unsafe {
        let mut shade = match SHADE.get() {
            Some(shade) => shade,
            None => {
                UNDER.set(window);
                let Some(shade) = make() else { return };
                SHADE.set(Some(shade));
                shade
            }
        };
        // Windows 10 can't leave a see-through window like this one out of screenshots, and the shadow of nothing would be on them.
        let mut unseen = WDA_NONE;
        GetWindowDisplayAffinity(window, &mut unseen);
        if !seen(window) || unseen != WDA_NONE {
            ShowWindow(shade.window, SW_HIDE);
            return;
        }
        let mut at: RECT = std::mem::zeroed();
        GetWindowRect(window, &mut at);
        let (size, dpi) = ((at.right - at.left, at.bottom - at.top), GetDpiForWindow(window));
        let room = room(dpi);
        if shade.size != size || shade.dpi != dpi {
            paint(shade.window, size, dpi);
            (shade.size, shade.dpi) = (size, dpi);
            SHADE.set(Some(shade));
        }
        let above = |window| GetWindowLongPtrW(window, GWL_EXSTYLE) & WS_EX_TOPMOST as isize;
        let still = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        if above(window) != above(shade.window) {
            SetWindowPos(shade.window, if above(window) != 0 { HWND_TOPMOST } else { HWND_NOTOPMOST }, 0, 0, 0, 0, still);
        }
        SetWindowPos(shade.window, window, at.left - room, at.top - room, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOOWNERZORDER);
    }
}

fn room(dpi: u32) -> i32 {
    ((SOFT + LOWER) * dpi as f32 / 96.0).ceil() as i32
}

unsafe fn make() -> Option<Shade> {
    unsafe extern "system" fn hear(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        unsafe { DefWindowProcW(window, message, w, l) }
    }
    /// The window was cloaked or uncloaked: by us, or because another desktop was chosen.
    unsafe extern "system" fn turned(_: HWINEVENTHOOK, _: u32, window: HWND, object: i32, _: i32, _: u32, _: u32) {
        if object == OBJID_WINDOW && window == UNDER.get() {
            follow(window);
        }
    }
    unsafe {
        let (class, own) = ("Shade\0".encode_utf16().collect::<Vec<_>>(), GetModuleHandleW(ptr::null()));
        // The second time it's there already.
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(hear), hInstance: own, lpszClassName: class.as_ptr(), ..std::mem::zeroed() });
        let how = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        let window = CreateWindowExW(how, class.as_ptr(), ptr::null(), WS_POPUP, 0, 0, 0, 0, ptr::null_mut(), ptr::null_mut(), own, ptr::null());
        if window.is_null() {
            return None;
        }
        let hook = SetWinEventHook(EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED, ptr::null_mut(), Some(turned), std::process::id(), GetCurrentThreadId(), WINEVENT_OUTOFCONTEXT);
        Some(Shade { window, hook, size: (0, 0), dpi: 0 })
    }
}

/// How dark it is that far from the window's edge, from 0 to 1. Inside it's as dark as at the edge.
fn dark(far: f32, soft: f32) -> f32 {
    let left = (1.0 - far.max(0.0) / soft).max(0.0);
    0.42 * left * left * left
}

/// How far this spot is from a window of that size with round corners. Less than nothing inside.
fn far((x, y): (f32, f32), (w, h): (f32, f32), round: f32) -> f32 {
    let (x, y) = ((x - w / 2.0).abs() - (w / 2.0 - round), (y - h / 2.0).abs() - (h / 2.0 - round));
    x.max(0.0).hypot(y.max(0.0)) + x.max(y).min(0.0) - round
}

/// The shadow, and the fine light line that Windows 11 has around its windows, as dots of blue, green, red and how solid they are.
fn dots(size: (i32, i32), dpi: u32) -> (Vec<u8>, i32, i32) {
    let scale = dpi as f32 / 96.0;
    let (room, both) = (room(dpi), 2 * room(dpi));
    let (wide, high) = (size.0 + both, size.1 + both);
    let window = (size.0 as f32, size.1 as f32);
    let mut dots = Vec::with_capacity((wide * high * 4) as usize);
    for y in 0..high {
        for x in 0..wide {
            let at = ((x - room) as f32 + 0.5, (y - room) as f32 + 0.5);
            let edge = far(at, window, ROUND * scale);
            // Behind the window there's nothing to see.
            if edge < -2.0 {
                dots.extend([0; 4]);
                continue;
            }
            let black = dark(far((at.0, at.1 - LOWER * scale), window, ROUND * scale), SOFT * scale);
            let line = 0.13 * (1.0 - (edge - 0.5).abs()).clamp(0.0, 1.0);
            let light = (line * 255.0).round() as u8;
            let solid = ((line + black * (1.0 - line)) * 255.0).round() as u8;
            dots.extend([light, light, light, solid.max(light)]);
        }
    }
    (dots, wide, high)
}

fn paint(shade: HWND, size: (i32, i32), dpi: u32) {
    let (dots, wide, high) = dots(size, dpi);
    unsafe {
        let screen = GetDC(ptr::null_mut());
        let memory = CreateCompatibleDC(screen);
        let mut about: BITMAPINFO = std::mem::zeroed();
        about.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: wide, biHeight: -high, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB, ..std::mem::zeroed() };
        let mut bits = ptr::null_mut();
        let bitmap = CreateDIBSection(screen, &about, DIB_RGB_COLORS, &mut bits, ptr::null_mut(), 0);
        if !bitmap.is_null() && !bits.is_null() {
            ptr::copy_nonoverlapping(dots.as_ptr(), bits.cast(), dots.len());
            let before = SelectObject(memory, bitmap);
            let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
            UpdateLayeredWindow(shade, screen, ptr::null(), &SIZE { cx: wide, cy: high }, memory, &POINT { x: 0, y: 0 }, 0, &blend, ULW_ALPHA);
            SelectObject(memory, before);
        }
        DeleteObject(bitmap);
        DeleteDC(memory);
        ReleaseDC(ptr::null_mut(), screen);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_lies_around_the_window_and_fades_to_nothing() {
        for dpi in [96, 144, 192] {
            let (dots, wide, high) = dots((400, 300), dpi);
            let room = room(dpi);
            assert_eq!((wide, high, dots.len()), (400 + 2 * room, 300 + 2 * room, (wide * high * 4) as usize));
            let solid = |x: i32, y: i32| dots[((y * wide + x) * 4 + 3) as usize];
            // Nothing at the outermost dots, so that no edge of its own is seen.
            for x in 0..wide {
                assert!(solid(x, 0) <= 1 && solid(x, high - 1) <= 1, "{x} at {dpi}");
            }
            for y in 0..high {
                assert!(solid(0, y) <= 1 && solid(wide - 1, y) <= 1, "{y} at {dpi}");
            }
            // Darker below than above, and at the window than further out.
            let middle = wide / 2;
            assert!(solid(middle, high - room + 2) > solid(middle, room - 3));
            assert!(solid(middle, high - room + 2) > solid(middle, high - room + 12 * dpi as i32 / 96));
            // Seen through the cut corner, and not made for what's behind the window.
            assert!(solid(room, high - room - 1) > 20);
            assert_eq!(solid(middle, high / 2), 0);
            // Colours come already dimmed, or Windows would draw nonsense.
            assert!(dots.chunks_exact(4).all(|dot| dot[..3].iter().all(|c| *c <= dot[3])));
        }
    }
}
