//! Which taskbar there is, where the popup goes, and how the icon shows up on it. The same file in every app.
//!
//! Windows has its own taskbar, but another one, such as Smooth, may have taken its place. That one is left entirely alone: no other
//! gap, no other colours, no tip.

use std::{
    path::Path,
    ptr,
    sync::atomic::{AtomicBool, Ordering::Relaxed},
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, POINT, RECT},
    Graphics::{Dwm::*, Gdi::*},
    System::Registry::*,
    UI::{HiDpi::*, Shell::*, WindowsAndMessaging::*},
};

/// Space between the popup and the bar, before scaling.
pub const GAP: f32 = 8.0;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

// ------------------------------------------------------------ Windows' own bar

/// Windows' own taskbar, if that's the one in use. A bar that replaces it keeps it hidden, and has a window of the same kind itself.
fn own() -> Option<HWND> {
    unsafe {
        let program = |window: HWND| {
            let mut id = 0;
            GetWindowThreadProcessId(window, &mut id);
            id
        };
        let windows = program(GetShellWindow());
        let (kind, mut bar) = (wide("Shell_TrayWnd"), ptr::null_mut());
        loop {
            bar = FindWindowExW(ptr::null_mut(), bar, kind.as_ptr(), ptr::null());
            if bar.is_null() || windows == 0 {
                return None;
            }
            let mut cloaked = 0u32;
            DwmGetWindowAttribute(bar, DWMWA_CLOAKED as u32, (&raw mut cloaked).cast(), 4);
            if program(bar) == windows && IsWindowVisible(bar) != 0 && cloaked == 0 {
                return Some(bar);
            }
        }
    }
}

pub fn is_windows_own() -> bool {
    own().is_some()
}

/// Where Windows' own bar is if it hides itself. Then the screen doesn't say that any of it is taken.
fn hiding(bar: HWND) -> Option<RECT> {
    unsafe {
        let mut about: APPBARDATA = std::mem::zeroed();
        about.cbSize = size_of::<APPBARDATA>() as u32;
        let mut rect: RECT = std::mem::zeroed();
        (SHAppBarMessage(ABM_GETSTATE, &mut about) as u32 & ABS_AUTOHIDE != 0 && GetWindowRect(bar, &mut rect) != 0).then_some(rect)
    }
}

/// What's left of a screen once a bar that hides itself has come out. While it's away it's nearly all past the edge.
fn without(work: RECT, whole: RECT, bar: RECT) -> RECT {
    let (wide, high) = (bar.right - bar.left, bar.bottom - bar.top);
    let first = |from: i32, to: i32, low: i32, high: i32| from + to < low + high;
    let mut left = work;
    if wide >= high {
        if first(bar.top, bar.bottom, whole.top, whole.bottom) {
            left.top = work.top.max(whole.top + high);
        } else {
            left.bottom = work.bottom.min(whole.bottom - high);
        }
    } else if first(bar.left, bar.right, whole.left, whole.right) {
        left.left = work.left.max(whole.left + wide);
    } else {
        left.right = work.right.min(whole.right - wide);
    }
    left
}

// ------------------------------------------------------------ where the popup goes

/// A monitor: the part that the bar leaves free, all of it, and the gap and the shadow's room in its own dots.
pub struct Screen {
    pub work: RECT,
    pub whole: RECT,
    pub gap: i32,
    pub room: i32,
    /// Its bar is Windows' own.
    pub own: bool,
}

/// Where a click on the icon counts as: right in the icon's middle, if the bar says where that is, so that the popup opens in the same
/// place whichever side of it was clicked. Other bars may not say, or say it of a bar that isn't in sight. Then it's the click itself.
/// `window` is the one that `Shell_NotifyIconW` was given, and `number` the icon's.
pub fn middle(window: HWND, number: u32, click: (i32, i32)) -> (i32, i32) {
    unsafe {
        let mut icon: NOTIFYICONIDENTIFIER = std::mem::zeroed();
        icon.cbSize = size_of::<NOTIFYICONIDENTIFIER>() as u32;
        icon.hWnd = window;
        icon.uID = number;
        let mut rect: RECT = std::mem::zeroed();
        middle_of((Shell_NotifyIconGetRect(&icon, &mut rect) == 0).then_some(rect), click)
    }
}

fn middle_of(icon: Option<RECT>, (x, y): (i32, i32)) -> (i32, i32) {
    let clicked = |icon: &RECT| (icon.left..icon.right).contains(&x) && (icon.top..icon.bottom).contains(&y);
    (icon.filter(clicked).map_or(x, |icon| (icon.left + icon.right) / 2), y)
}

/// Where the popup goes: its left side, or its middle, the edge it keeps when its size changes, and whether it hangs down from that or
/// stands on it.
#[derive(Debug, PartialEq)]
pub struct Aim {
    pub x: i32,
    /// `x` is the popup's middle, not its left side.
    pub middle: bool,
    pub edge: i32,
    pub hangs: bool,
}

impl Screen {
    /// `room` is what the popup's shadow takes on every side, before scaling.
    pub fn at(x: i32, y: i32, room: f32) -> Self {
        Self::of(unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST) }, room)
    }

    pub fn of(monitor: HMONITOR, room: f32) -> Self {
        unsafe {
            let mut info: MONITORINFO = std::mem::zeroed();
            info.cbSize = size_of::<MONITORINFO>() as u32;
            GetMonitorInfoW(monitor, &mut info);
            let (mut dpi, mut same) = (96, 96);
            GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut same);
            let scaled = |size: f32| (size * dpi as f32 / 96.0).round() as i32;
            let (whole, own) = (info.rcMonitor, own());
            // The bar with the icons is on the main screen.
            let main = info.dwFlags & MONITORINFOF_PRIMARY != 0;
            let work = own.filter(|_| main).and_then(hiding).map_or(info.rcWork, |bar| without(info.rcWork, whole, bar));
            Self { work, whole, gap: scaled(GAP), room: scaled(room), own: own.is_some() }
        }
    }

    /// The edge that the popup keeps to, and whether the bar is along the top. The screen says where its bar is. `y`, where the icon
    /// was clicked, only counts for other bars that hide themselves: icons can be in a window of their own, anywhere.
    pub fn bar(&self, y: i32) -> (i32, bool) {
        let Self { work, whole, gap, own, .. } = *self;
        let (over, under) = (work.top > whole.top, work.bottom < whole.bottom);
        if own {
            let hangs = over && (!under || y < (whole.top + whole.bottom) / 2);
            return (if hangs { work.top + gap } else { work.bottom - gap }, hangs);
        }
        let near = gap * 12;
        let (high, low) = (y < whole.top + near, y > whole.bottom - near);
        let hangs = if high { over || !under } else { !low && over && !under };
        let edge = match hangs {
            true if over => work.top,
            true => y.max(work.top),
            false if under => work.bottom,
            false if low => y.min(work.bottom),
            false => work.bottom - gap,
        };
        (edge, hangs)
    }

    /// What's kept of a click on the icon: the popup's middle, and the edge it keeps to.
    pub fn icon_at(&self, x: i32, y: i32) -> (i32, i32) {
        let half_bar = self.gap * 3;
        let y = if y < (self.whole.top + self.whole.bottom) / 2 { y + half_bar } else { y - half_bar };
        (x, self.bar(y).0)
    }

    // Smooth supplies the inner edge of its own floating bar in desktop pixels.
    pub fn smooth_aim(&self, x: i32, y: i32) -> Aim {
        let hangs = y < (self.whole.top + self.whole.bottom) / 2;
        Aim { x, middle: true, edge: if hangs { y.saturating_add(self.gap) } else { y.saturating_sub(self.gap) }, hangs }
    }

    /// At the mouse, if that's where it opens this time. Otherwise at the bar, right over the middle of its icon.
    pub fn aim(&self, mouse: Option<(i32, i32)>, icon: Option<(i32, i32)>) -> Aim {
        if let Some((x, y)) = mouse {
            return Aim { x, middle: false, edge: y, hangs: y < (self.whole.top + self.whole.bottom) / 2 };
        }
        // If nothing is known, at the end where bars have their icons.
        let (x, y) = icon.unwrap_or((self.work.right, (self.whole.top + self.whole.bottom) / 2));
        let (edge, hangs) = self.bar(y);
        Aim { x, middle: true, edge, hangs }
    }

    /// The corner of a window of this size, shadow included. Whatever happens, all of the popup has to be in view.
    pub fn put(&self, aim: &Aim, (w, h): (i32, i32)) -> (i32, i32) {
        let Self { work, gap, room, .. } = *self;
        // What's seen is smaller than the window by the shadow's room.
        let (seen_w, seen_h) = (w - 2 * room, h - 2 * room);
        let left = if aim.middle { aim.x - seen_w / 2 } else { aim.x };
        let x = left.min(work.right - seen_w - gap).max(work.left + gap);
        let y = if aim.hangs { aim.edge } else { aim.edge - seen_h };
        (x - room, y.min(work.bottom - seen_h).max(work.top) - room)
    }

    /// How high the popup can be there without covering the bar.
    pub fn free(&self, aim: &Aim) -> i32 {
        let Self { work, gap, .. } = *self;
        let most = work.bottom - work.top - 2 * gap;
        if aim.hangs { most.min(work.bottom - gap - aim.edge) } else { most.min(aim.edge - work.top - gap) }
    }
}

// ------------------------------------------------------------ the icon's colours

/// Whether the icon was last drawn for a light bar.
static LIGHT: AtomicBool = AtomicBool::new(false);

fn light() -> bool {
    let (mut on, mut size) = (0u32, 4u32);
    let key = wide("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
    let asked = unsafe { RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), wide("SystemUsesLightTheme").as_ptr(), RRF_RT_REG_DWORD, ptr::null_mut(), (&raw mut on).cast(), &mut size) };
    asked == 0 && on == 1 && is_windows_own()
}

/// Asked right before the icon is drawn: whether its white should be dark.
pub fn draw_light() -> bool {
    let light = light();
    LIGHT.store(light, Relaxed);
    light
}

/// Whether the bar has gone from dark to light or back since the icon was drawn.
pub fn has_turned() -> bool {
    LIGHT.load(Relaxed) != light()
}

/// White becomes nearly black, for a light bar. Colours and greys stay as they are.
pub fn ink(dots: &mut [u8]) {
    const INK: f32 = 26.0;
    const FROM: f32 = 180.0;
    for dot in dots.chunks_exact_mut(4) {
        let white = ((f32::from(dot[0].min(dot[1]).min(dot[2])) - FROM) / (255.0 - FROM)).max(0.0);
        dot[..3].iter_mut().for_each(|c| *c = (f32::from(*c) - white * (255.0 - INK)).round().max(0.0) as u8);
    }
}

// ------------------------------------------------------------ the tip

/// Windows puts every new icon under its ^ arrow, and only the person can take it out. Says whether that's where this one is. `window` is
/// the one that `Shell_NotifyIconW` was given.
fn tucked_away(program: &Path, window: HWND) -> bool {
    let program = program.to_string_lossy().to_lowercase();
    let (mut found, mut out) = (false, false);
    unsafe {
        let mut all = ptr::null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, wide("Control Panel\\NotifyIconSettings").as_ptr(), 0, KEY_READ, &mut all) != 0 {
            // Windows 10 has no such list, but says where an icon is.
            return under_the_arrow(window);
        }
        for at in 0.. {
            let (mut name, mut long) = ([0u16; 256], 256u32);
            if RegEnumKeyExW(all, at, name.as_mut_ptr(), &mut long, ptr::null(), ptr::null_mut(), ptr::null_mut(), ptr::null_mut()) != 0 {
                break;
            }
            let (mut path, mut size) = ([0u16; 1024], 2048u32);
            if RegGetValueW(all, name.as_ptr(), wide("ExecutablePath").as_ptr(), RRF_RT_REG_SZ, ptr::null_mut(), path.as_mut_ptr().cast(), &mut size) != 0 {
                continue;
            }
            if !same(&String::from_utf16_lossy(&path[..(size as usize / 2).saturating_sub(1)]), &program) {
                continue;
            }
            let (mut on, mut size) = (0u32, 4u32);
            let asked = RegGetValueW(all, name.as_ptr(), wide("IsPromoted").as_ptr(), RRF_RT_REG_DWORD, ptr::null_mut(), (&raw mut on).cast(), &mut size);
            found = true;
            out |= asked == 0 && on == 1;
        }
        RegCloseKey(all);
    }
    found && !out
}

/// Asked where an icon under the arrow is, Windows 10 says where the arrow is, and that this isn't quite the answer.
fn under_the_arrow(window: HWND) -> bool {
    unsafe {
        let mut icon: NOTIFYICONIDENTIFIER = std::mem::zeroed();
        icon.cbSize = size_of::<NOTIFYICONIDENTIFIER>() as u32;
        icon.hWnd = window;
        icon.uID = 1;
        let mut rect: RECT = std::mem::zeroed();
        Shell_NotifyIconGetRect(&icon, &mut rect) == 1 && rect.right > rect.left
    }
}

/// Windows writes some folders, such as Program Files, as a name in braces.
fn same(written: &str, program: &str) -> bool {
    let written = written.to_lowercase();
    match written.strip_prefix('{').and_then(|rest| rest.split_once('}')) {
        Some((_, rest)) => rest.len() > 1 && program.ends_with(rest),
        None => written == program,
    }
}

/// Whether the app's popup or settings are in sight. Closed, they're hidden or cloaked.
fn is_open() -> bool {
    unsafe extern "system" fn look(window: HWND, open: LPARAM) -> windows_sys::core::BOOL {
        unsafe {
            let (mut id, mut cloaked, mut rect) = (0, 0u32, std::mem::zeroed::<RECT>());
            GetWindowThreadProcessId(window, &mut id);
            if id != std::process::id() || IsWindowVisible(window) == 0 || GetWindowRect(window, &mut rect) == 0 {
                return 1;
            }
            // Winit keeps a window for itself that counts as visible. Nobody sees it, and clicks go through it.
            if GetWindowLongPtrW(window, GWL_EXSTYLE) & WS_EX_TRANSPARENT as isize != 0 {
                return 1;
            }
            DwmGetWindowAttribute(window, DWMWA_CLOAKED as u32, (&raw mut cloaked).cast(), 4);
            if cloaked == 0 && counts(&rect) {
                *(open as *mut bool) = true;
            }
        }
        1
    }
    let mut open = false;
    unsafe { EnumWindows(Some(look), &raw mut open as LPARAM) };
    open
}

/// The icon has a window too, with no size, and before it's first shown the popup waits far off to the side.
fn counts(rect: &RECT) -> bool {
    rect.right - rect.left > 100 && rect.right > -5_000
}

/// Said once, and written down in the app's own folder: where the icon is, and how to get it out. Nothing on a bar that isn't
/// Windows' own, and nothing while the popup is open, as Windows would show it right on top of that. Then the next check says it.
pub fn tip(name: &str, folder: &Path, window: HWND) -> Option<(String, String)> {
    let said = folder.join("tip-shown");
    if said.exists() || !is_windows_own() || is_open() || !std::env::current_exe().is_ok_and(|program| tucked_away(&program, window)) {
        return None;
    }
    // If it can't be written down it would come back every time, so then it's not said at all.
    std::fs::create_dir_all(folder).ok()?;
    std::fs::write(said, "").ok()?;
    Some(words(name))
}

fn words(name: &str) -> (String, String) {
    (format!("{name} is under the ^ arrow"), "Drag its icon onto the taskbar to keep it in sight.".into())
}

/// Held by a test that shows a window. Another one that looks for windows in the same program would see it.
#[cfg(test)]
pub static SHOWING: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;

    const WHOLE: RECT = RECT { left: 0, top: 0, right: 2560, bottom: 1440 };
    /// With its shadow, which takes 28 on every side.
    const SIZE: (i32, i32) = (360, 310);

    /// A screen of 2560 x 1440 at 100%, with a bar that takes this much from each side.
    fn screen(own: bool, [left, top, right, bottom]: [i32; 4]) -> Screen {
        Screen { work: RECT { left, top, right: 2560 - right, bottom: 1440 - bottom }, whole: WHOLE, gap: 8, room: 28, own }
    }

    /// The popup itself, without its shadow: left, top, right, bottom.
    #[test]
    fn smooth_pin_follows_floating_bar() {
        let s = screen(true, [0, 0, 0, 0]);
        for (y, expected) in [(1320, 1320-8-300+28), (120, 120+8-28)] {
            assert_eq!(s.put(&s.smooth_aim(820, y), (400, 300)), (620, expected));
        }
    }

    fn seen(screen: &Screen, icon: Option<(i32, i32)>) -> [i32; 4] {
        let (x, y) = screen.put(&screen.aim(None, icon), SIZE);
        [x + 28, y + 28, x + SIZE.0 - 28, y + SIZE.1 - 28]
    }

    fn clicked(screen: &Screen, x: i32, y: i32) -> [i32; 4] {
        seen(screen, Some(screen.icon_at(x, y)))
    }

    #[test]
    fn on_windows_own_bar_the_gap_is_always_the_same() {
        // As high as it usually is, and the smaller one.
        for high in [48, 32] {
            let screen = screen(true, [0, 0, 0, high]);
            let top = 1440 - high;
            // Every spot on the bar, and icons in the box over the arrow.
            for y in (top..1440).chain([top - 30, top - 70, top - 200]) {
                assert_eq!(clicked(&screen, 2000, y), [1848, top - 8 - 254, 2152, top - 8], "clicked at {y}");
            }
            // By keys, before anything was clicked.
            assert_eq!(seen(&screen, None)[3], top - 8);
            assert_eq!(screen.free(&screen.aim(None, None)), top - 16);
        }
    }

    #[test]
    fn a_popup_as_high_as_it_may_be_keeps_the_gap_at_both_ends() {
        for sides in [[0, 0, 0, 48], [0, 48, 0, 0], [48, 0, 0, 0]] {
            let screen = screen(true, sides);
            let aim = screen.aim(None, None);
            let y = screen.put(&aim, (360, screen.free(&aim) + 56)).1 + 28;
            assert_eq!((y - screen.work.top, screen.work.bottom - y - screen.free(&aim)), (8, 8), "{sides:?}");
        }
    }

    #[test]
    fn windows_own_bar_can_be_on_any_side() {
        // Along the top it hangs down.
        let top = screen(true, [0, 48, 0, 0]);
        for y in [2, 24, 47, 90] {
            assert_eq!(clicked(&top, 2000, y), [1848, 56, 2152, 56 + 254]);
        }
        assert!(top.aim(None, Some((2000, 56))).hangs);
        // At the left and the right the icons are at the lower end.
        for y in [1200, 1330, 1430] {
            assert_eq!(clicked(&screen(true, [48, 0, 0, 0]), 24, y), [56, 1432 - 254, 360, 1432]);
            assert_eq!(clicked(&screen(true, [0, 0, 48, 0]), 2536, y), [2512 - 8 - 304, 1432 - 254, 2504, 1432]);
        }
        // Near the right end it stays on the screen.
        assert_eq!(clicked(&screen(true, [0, 0, 0, 48]), 2540, 1416)[2], 2552);
    }

    /// With 150% too, and on a second screen on either side, with either kind of bar.
    #[test]
    fn it_opens_right_above_the_icon_and_near_a_side_as_close_as_it_fits() {
        for (scale, start, wide, high) in [(2, 0, 2560, 1440), (3, 0, 2560, 1440), (2, -1920, 1920, 1080), (3, 2560, 2560, 1440)] {
            for (own, along_the_top) in [(true, false), (false, false), (true, true), (false, true)] {
                let whole = RECT { left: start, top: 0, right: start + wide, bottom: high };
                let (gap, room, bar) = (4 * scale, 14 * scale, 24 * scale);
                let work = if along_the_top { RECT { top: bar, ..whole } } else { RECT { bottom: high - bar, ..whole } };
                let screen = Screen { work, whole, gap, room, own };
                let (seen_w, y) = (152 * scale, if along_the_top { bar / 2 } else { high - bar / 2 });
                // Also with another height, as pages differ.
                for (x, seen_h) in (start..start + wide).flat_map(|x| [(x, 100 * scale), (x, 220 * scale)]) {
                    let (left, top) = screen.put(&screen.aim(None, Some(screen.icon_at(x, y))), (seen_w + 2 * room, seen_h + 2 * room));
                    let (left, top) = (left + room, top + room);
                    let (first, last) = (start + gap, start + wide - gap - seen_w);
                    assert_eq!(left, (x - seen_w / 2).clamp(first, last), "clicked at {x}");
                    let space = if own { gap } else { 0 };
                    assert_eq!(if along_the_top { top - bar } else { high - bar - top - seen_h }, space, "clicked at {x}");
                }
            }
        }
    }

    #[test]
    fn wherever_on_the_icon_it_is_clicked_it_counts_as_its_middle() {
        let icon = RECT { left: 1660, top: 1392, right: 1700, bottom: 1440 };
        for x in [1660, 1671, 1680, 1699] {
            assert_eq!(middle_of(Some(icon), (x, 1410)), (1680, 1410));
        }
        // A bar that doesn't say, or means another one.
        assert_eq!(middle_of(None, (1671, 1410)), (1671, 1410));
        for click in [(1659, 1410), (1700, 1410), (1671, 1391), (1671, 1440)] {
            assert_eq!(middle_of(Some(icon), click), click);
        }
        // An icon that isn't there.
        assert_eq!(middle(ptr::null_mut(), 1, (1671, 1410)), (1671, 1410));
    }

    #[test]
    fn a_bar_that_hides_itself_is_never_covered() {
        // Out, and away with a line of two dots left.
        let rect = |left, top, right, bottom| RECT { left, top, right, bottom };
        let left = |bar| {
            let RECT { left, top, right, bottom } = without(WHOLE, WHOLE, bar);
            [left, top, right, bottom]
        };
        assert_eq!([left(rect(0, 1392, 2560, 1440)), left(rect(0, 1438, 2560, 1486))], [[0, 0, 2560, 1392]; 2]);
        assert_eq!([left(rect(0, 0, 2560, 48)), left(rect(0, -46, 2560, 2))], [[0, 48, 2560, 1440]; 2]);
        assert_eq!([left(rect(0, 0, 48, 1440)), left(rect(-46, 0, 2, 1440))], [[48, 0, 2560, 1440]; 2]);
        assert_eq!([left(rect(2512, 0, 2560, 1440)), left(rect(2558, 0, 2606, 1440))], [[0, 0, 2512, 1440]; 2]);
    }

    /// What Clips 0.2.4 was checked with on the real screen: it stands right on such a bar.
    #[test]
    fn on_another_bar_nothing_is_different() {
        let other = screen(false, [0, 0, 0, 58]);
        for (x, y) in [(1682, 1411), (1682, 1437), (1682, 1384), (1700, 1290), (1682, 300), (1682, 5)] {
            assert_eq!(clicked(&other, x, y), [x - 152, 1382 - 254, x + 152, 1382], "clicked at {x}, {y}");
        }
        // What an earlier version has written down is put right. It kept the left side, 24 from the click: near enough until the next one.
        assert_eq!(seen(&other, Some((1658, 324))), [1506, 1128, 1810, 1382]);
        assert_eq!(seen(&other, None), [2560 - 8 - 304, 1382 - 254, 2560 - 8, 1382]);
        assert_eq!(clicked(&screen(false, [0, 48, 0, 0]), 1682, 24), [1530, 48, 1834, 48 + 254]);
    }

    #[test]
    fn white_turns_dark_and_colours_stay() {
        let mut dots = [255, 255, 255, 200, 0x9A, 0x8C, 0xFF, 255, 0x9C, 0xA1, 0xA6, 255, 0x3E, 0xCF, 0x8E, 255, 0xFF, 0xC7, 0x5C, 255, 0, 0, 0, 0];
        let before = dots;
        ink(&mut dots);
        assert_eq!(dots[..4], [26, 26, 26, 200]);
        assert_eq!(dots[4..], before[4..]);
    }

    #[test]
    fn a_program_is_known_by_where_it_is() {
        let program = "c:\\program files\\clips\\clips.exe";
        assert!(same("C:\\Program Files\\Clips\\Clips.exe", program));
        assert!(same("{6D809377-6AF0-444B-8957-A3773F02200E}\\Clips\\Clips.exe", program));
        assert!(!same("C:\\Other\\Clips.exe", program) && !same("{6D809377}", program) && !same("", program));
        assert!(!tucked_away(Path::new("C:\\nobody\\has\\this.exe"), ptr::null_mut()));
    }

    #[test]
    fn the_tip_fits_and_is_said_once() {
        let (title, text) = words("Charge");
        assert!(title.encode_utf16().count() < 64 && text.encode_utf16().count() < 256);
        let folder = std::env::temp_dir().join(format!("tip test {}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("tip-shown"), "").unwrap();
        assert_eq!(tip("Charge", &folder, ptr::null_mut()), None);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn the_tip_only_waits_for_what_is_in_sight() {
        let _alone = SHOWING.lock();
        let rect = |left, top, wide, high| RECT { left, top, right: left + wide, bottom: top + high };
        assert!(counts(&rect(2220, 1040, 360, 372)) && counts(&rect(-1800, 200, 860, 580)));
        assert!(!counts(&rect(-10_000, -10_000, 360, 372)) && !counts(&rect(0, 0, 0, 0)));
        // One that another test put away may take a moment to go.
        assert!((0..500).any(|_| !is_open() || { std::thread::sleep(std::time::Duration::from_millis(10)); false }));
        // Made the way winit makes its own, and then like a popup. Both are beside the screen.
        for (more, open) in [(WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_LAYERED, false), (0, true)] {
            unsafe {
                let window = CreateWindowExW(WS_EX_TOOLWINDOW | more, wide("Static").as_ptr(), ptr::null(), WS_POPUP, -4_000, 0, 136, 39, ptr::null_mut(), ptr::null_mut(), ptr::null_mut(), ptr::null());
                ShowWindow(window, SW_SHOWNOACTIVATE);
                assert_eq!((IsWindowVisible(window) != 0, is_open()), (true, open));
                DestroyWindow(window);
            }
        }
    }

    /// `cargo test which_bar -- --ignored --nocapture` says what's in use here. Changes nothing.
    #[test]
    #[ignore = "depends on the PC"]
    fn which_bar_is_there() {
        let screen = Screen::at(0, 0, 28.0);
        let RECT { left, top, right, bottom } = screen.work;
        println!("Windows' own: {}, light icons: {}, free: {:?}", is_windows_own(), light(), [left, top, right, bottom]);
    }
}
