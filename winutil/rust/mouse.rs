//! Physical monitor profiles and low-level mouse routing. The worker owns an
//! immutable profile between edits and processes changes via its message queue.
use super::*;
use crate::{
    display::{query, resolve, string, Entry},
    *,
};
use std::{cell::RefCell, sync::mpsc, thread};
use windows_sys::Win32::System::{Registry::*, Threading::*, WindowsProgramming::*};
const SECTION: *const u16 = w!("Mouse");
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
#[derive(Default)]
struct Display {
    px: RECT,
    h: i32,
    model: String,
    id: String,
    measured: bool,
    diagonal: i32,
}
fn physical(e: &[u8]) -> Option<(i32, i32)> {
    if e.len() < 128 || e[..128].iter().copied().fold(0u8, u8::wrapping_add) != 0 {
        return None;
    }
    let mut w = e[66] as i32 + ((e[68] as i32 & 240) << 4);
    let mut h = e[67] as i32 + ((e[68] as i32 & 15) << 8);
    if (e[54] == 0 && e[55] == 0) || w < 40 || h < 40 {
        w = e[21] as i32 * 10;
        h = e[22] as i32 * 10
    }
    (w >= 40 && h >= 40).then_some((w, h))
}
unsafe fn measure(id: &str, device: *const u16) -> Option<(i32, i32)> {
    if !id.starts_with("\\\\?\\DISPLAY#") {
        return None;
    }
    let path = id[4..id.rfind("#{")?].replace('#', "\\");
    let path = wide(&format!("SYSTEM\\CurrentControlSet\\Enum\\{path}\\Device Parameters"));
    let mut e = [0; 4096];
    let mut len = 4096;
    if RegGetValueW(HKEY_LOCAL_MACHINE, path.as_ptr(), w!("EDID"), RRF_RT_REG_BINARY, null_mut(), e.as_mut_ptr().cast(), &mut len) != 0 {
        return None;
    }
    let (w, h) = physical(&e[..len as usize])?;
    let mut m = DEVMODEW { dmSize: size_of::<DEVMODEW>() as _, ..Default::default() };
    if EnumDisplaySettingsW(device, ENUM_CURRENT_SETTINGS, &mut m) != 0 && matches!(m.Anonymous1.Anonymous2.dmDisplayOrientation, DMDO_90 | DMDO_270) {
        Some((h, w))
    } else {
        Some((w, h))
    }
}
struct Collect {
    names: Vec<Entry>,
    list: Vec<Display>,
}
unsafe extern "system" fn collect(mon: HMONITOR, _: HDC, _: *mut RECT, p: isize) -> i32 {
    let c = &mut *(p as *mut Collect);
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of_val(&info) as _;
    if GetMonitorInfoW(mon, &mut info.monitorInfo) == 0 || IsRectEmpty(&info.monitorInfo.rcMonitor) != 0 {
        return 1;
    }
    let px = info.monitorInfo.rcMonitor;
    let device = string(&info.szDevice);
    let mut d = DISPLAY_DEVICEW { cb: size_of::<DISPLAY_DEVICEW>() as _, ..Default::default() };
    EnumDisplayDevicesW(info.szDevice.as_ptr(), 0, &mut d, EDD_GET_DEVICE_INTERFACE_NAME);
    let mut id = string(&d.DeviceID);
    if id.is_empty() {
        id = device.clone()
    }
    let model = resolve(&c.names, &device, &string(&d.DeviceString));
    let size = measure(&id, info.szDevice.as_ptr());
    let h = size.map_or_else(|| diagonal_height(px, 27).round() as i32, |(_, h)| h);
    c.list.push(Display { px, h, model, id, measured: size.is_some(), diagonal: 0 });
    1
}
fn displays() -> Vec<Display> {
    let mut c = Collect { names: query(), list: vec![] };
    unsafe {
        EnumDisplayMonitors(null_mut(), null(), Some(collect), (&mut c as *mut Collect) as isize);
    }
    c.list.sort_by_key(|d| (d.px.left != 0 || d.px.top != 0, d.id.clone()));
    c.list
}
type Profile = Vec<Screen>;
unsafe fn captured() -> bool {
    let mut cursor = CURSORINFO { cbSize: size_of::<CURSORINFO>() as _, ..Default::default() };
    if GetCursorInfo(&mut cursor) != 0 && cursor.flags & CURSOR_SHOWING == 0 {
        return true;
    }
    let mut r = RECT::default();
    if GetClipCursor(&mut r) == 0 {
        return true;
    }
    let x = GetSystemMetrics(SM_XVIRTUALSCREEN);
    let y = GetSystemMetrics(SM_YVIRTUALSCREEN);
    r.left > x || r.top > y || r.right < x + GetSystemMetrics(SM_CXVIRTUALSCREEN) || r.bottom < y + GetSystemMetrics(SM_CYVIRTUALSCREEN)
}
#[derive(Default)]
struct Router {
    profile: Profile,
    current: RECT,
}
thread_local! {static ROUTER:RefCell<Router>=RefCell::new(Router::default());}
impl Router {
    unsafe fn target(&mut self, e: &MSLLHOOKSTRUCT) -> Option<(POINT, POINT)> {
        let pt = e.pt;
        if e.flags & LLMHF_INJECTED != 0 {
            self.current = RECT::default();
            return None;
        }
        if contains(self.current, pt) && pt.x > self.current.left && pt.x < self.current.right - 1 {
            return None;
        }
        let mut start = POINT::default();
        if GetCursorPos(&mut start) == 0 {
            return None;
        }
        self.current = self.profile.iter().find(|s| contains(s.px, start)).map(|s| s.px).unwrap_or_default();
        let to = crossing(&self.profile, start, pt)?;
        self.current = RECT::default();
        if (to.x == pt.x && to.y == pt.y) || captured() {
            return None;
        }
        Some((start, to))
    }
}
unsafe extern "system" fn hook(code: i32, msg: usize, data: isize) -> isize {
    if code == 0 && msg as u32 == WM_MOUSEMOVE && data != 0 {
        if let Some((start, to)) = ROUTER.with_borrow_mut(|r| r.target(&*(data as *const MSLLHOOKSTRUCT))) {
            if (start.x == to.x && start.y == to.y) || SetCursorPos(to.x, to.y) != 0 {
                return 1;
            }
        }
    }
    CallNextHookEx(null_mut(), code, msg, data)
}

const UPDATE: u32 = WM_APP + 10;
type Outcome = Result<(), &'static str>;
type Change = (Profile, mpsc::Sender<Outcome>);
struct Worker {
    id: u32,
    thread: Option<thread::JoinHandle<()>>,
    send: mpsc::Sender<Change>,
}
impl Drop for Worker {
    fn drop(&mut self) {
        if self.thread.is_some() {
            unsafe {
                PostThreadMessageW(self.id, WM_QUIT, 0, 0);
            }
        }
    }
}
unsafe fn worker(rx: mpsc::Receiver<Change>, start: mpsc::Sender<u32>) {
    let mut msg = MSG::default();
    PeekMessageW(&mut msg, null_mut(), 0, 0, PM_NOREMOVE);
    let mouse = SetWindowsHookExW(WH_MOUSE_LL, Some(hook), GetModuleHandleW(null()), 0);
    if mouse.is_null() {
        return;
    }
    if start.send(GetCurrentThreadId()).is_ok() {
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if msg.message != UPDATE {
                DispatchMessageW(&msg);
                continue;
            }
            let Ok((profile, ready)) = rx.try_recv() else {
                continue;
            };
            ROUTER.set(Router { profile, ..Default::default() });
            let _ = ready.send(Ok(()));
        }
    }
    UnhookWindowsHookEx(mouse);
}
const FAILED: &str = "Windows could not start mouse routing.";
impl Worker {
    fn start() -> Result<Self, &'static str> {
        let (tx, rx) = mpsc::channel();
        let (send, changes) = mpsc::channel();
        let thread = thread::Builder::new().spawn(move || unsafe { worker(changes, tx) }).map_err(|_| "Could not start mouse thread.")?;
        let id = rx.recv().map_err(|_| FAILED)?;
        Ok(Self { id, thread: Some(thread), send })
    }
    fn update(&self, p: &Profile) -> Outcome {
        let (tx, rx) = mpsc::channel();
        self.send.send((p.clone(), tx)).map_err(|_| FAILED)?;
        if unsafe { PostThreadMessageW(self.id, UPDATE, 0, 0) } == 0 {
            return Err(FAILED);
        }
        rx.recv_timeout(std::time::Duration::from_secs(2)).map_err(|_| FAILED)?
    }
}
#[path = "mouse_ui.rs"]
pub(crate) mod ui;

pub(crate) fn wu_mouse_test() -> bool {
    let screens =
        [Screen { px: RECT { left: 0, top: 0, right: 3840, bottom: 2160 }, height: 336., top: 0. }, Screen { px: RECT { left: 3840, top: 0, right: 5760, bottom: 1080 }, height: 336., top: 0. }];
    crossing(&screens, POINT { x: 3838, y: 1600 }, POINT { x: 3839, y: 1600 }).is_some_and(|p| p.x == 3840 && p.y == 800)
}
#[test]
fn clamped_at_shorter_screen() {
    assert!(wu_mouse_test())
}
