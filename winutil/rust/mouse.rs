//! Physical monitor profiles and low-level mouse routing. The worker owns an
//! immutable profile between edits and processes changes via its message queue.
use super::*;
use crate::{
    display::{query, resolve, string, Entry},
    *,
};
use std::{cell::RefCell, sync::mpsc, thread};
use windows_sys::Win32::{
    System::{Registry::*, Threading::*, WindowsProgramming::*},
    UI::{Accessibility::*, HiDpi::*, Input::KeyboardAndMouse::*},
};
const SECTION: *const u16 = w!("Mouse");
const RESCUE: i32 = 0x712e;
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
#[derive(Default)]
struct Display {
    px: RECT,
    w: i32,
    h: i32,
    device: String,
    model: String,
    adapter: String,
    id: String,
    measured: bool,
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
    let mut adapter = String::new();
    for i in 0.. {
        if EnumDisplayDevicesW(null(), i, &mut d, 0) == 0 {
            break;
        }
        if device == string(&d.DeviceName) {
            adapter = string(&d.DeviceString);
            break;
        }
    }
    let size = measure(&id, info.szDevice.as_ptr());
    let (w, h) = size.unwrap_or_else(|| {
        let (mut x, mut y) = (96, 96);
        if GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut x, &mut y) < 0 || x == 0 || y == 0 {
            x = 96;
            y = 96
        }
        let mm = |pixels: i32, dpi: u32| ((pixels as f64 * 25.4 / dpi as f64).round() as i32).clamp(40, 5000);
        (mm(px.right - px.left, x), mm(px.bottom - px.top, y))
    });
    c.list.push(Display { px, w, h, device, model, adapter, id, measured: size.is_some() });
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
fn layout_key(displays: &[Display]) -> Vec<u16> {
    let mut hash = 14695981039346656037u64;
    for d in displays {
        let r = d.px;
        for c in format!("{}|{},{},{},{}", d.id, r.left, r.top, r.right, r.bottom).encode_utf16() {
            hash = (hash ^ c as u64).wrapping_mul(1099511628211)
        }
    }
    wide(&format!("Layout1_{hash}"))
}
#[derive(Clone)]
struct Profile {
    loop_x: bool,
    loop_y: bool,
    corners: bool,
    pause: bool,
    reach: i32,
    mods: u32,
    key: u32,
    screens: Vec<Screen>,
    excluded: Vec<String>,
}
impl Default for Profile {
    fn default() -> Self {
        Self { loop_x: false, loop_y: false, corners: false, pause: true, reach: 100, mods: 7, key: 77, screens: vec![], excluded: vec![] }
    }
}
fn automatic(displays: &[Display]) -> Profile {
    let mut screens: Vec<_> =
        displays.iter().map(|d| Screen { px: d.px, w: d.w, h: d.h, edges: std::array::from_fn(|_| vec![Section { to: 100, ..Default::default() }]), levels: [-1; 5], ..Default::default() }).collect();
    place(&mut screens);
    Profile { screens, ..Default::default() }
}
impl Profile {
    fn encode(&self) -> String {
        let mut v = vec![self.loop_x as i32, self.loop_y as i32, self.corners as i32, self.pause as i32, self.reach, self.mods as i32, self.key as i32];
        for s in &self.screens {
            v.extend([s.x, s.y, s.w, s.h]);
            for edge in &s.edges {
                v.push(edge.len() as i32);
                for e in edge {
                    v.extend([e.from, e.to, e.movement, e.drag])
                }
            }
            v.extend(s.levels)
        }
        v.push(self.excluded.len() as i32);
        for app in &self.excluded {
            v.push(app.encode_utf16().count() as i32);
            v.extend(app.encode_utf16().map(i32::from))
        }
        v.iter().map(i32::to_string).collect::<Vec<_>>().join(" ")
    }
    fn decode(&self, text: &str) -> Option<Self> {
        let mut fields = text.split(' ').filter(|s| !s.is_empty());
        let mut read = |lo: i32, hi: i32| fields.next()?.parse::<i32>().ok().filter(|v| (lo..=hi).contains(v));
        let mut p = self.clone();
        p.loop_x = read(0, 1)? != 0;
        p.loop_y = read(0, 1)? != 0;
        p.corners = read(0, 1)? != 0;
        p.pause = read(0, 1)? != 0;
        p.reach = read(0, 5000)?;
        p.mods = read(1, 15)? as u32;
        if p.mods & (MOD_CONTROL | MOD_ALT | MOD_WIN) == 0 {
            return None;
        }
        p.key = read(65, 90)? as u32;
        for s in &mut p.screens {
            s.x = read(-50000, 50000)?;
            s.y = read(-50000, 50000)?;
            s.w = read(40, 5000)?;
            s.h = read(40, 5000)?;
            for edge in &mut s.edges {
                edge.clear();
                for _ in 0..read(1, 12)? {
                    let from = read(0, 99)?;
                    edge.push(Section { from, to: read(from + 1, 100)?, movement: read(0, 100)?, drag: read(0, 100)? })
                }
            }
            for v in &mut s.levels {
                *v = read(-1, 100)?
            }
        }
        p.excluded.clear();
        for _ in 0..read(0, 32)? {
            let mut path = vec![];
            for _ in 0..read(1, 1023)? {
                path.push(read(32, 65535)? as u16)
            }
            p.excluded.push(String::from_utf16(&path).ok()?)
        }
        fields.next().is_none().then_some(p)
    }
}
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
    pressure: Pressure,
    excluded: bool,
}
thread_local! {static ROUTER:RefCell<Router>=RefCell::new(Router::default());}
unsafe extern "system" fn foreground(_: HWINEVENTHOOK, _: u32, h: HWND, _: i32, _: i32, _: u32, _: u32) {
    let mut id = 0;
    GetWindowThreadProcessId(h, &mut id);
    let mut skip = false;
    if id != 0 && id != GetCurrentProcessId() {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, id);
        if !p.is_null() {
            let mut buf = [0; 1024];
            let mut len = 1024;
            if QueryFullProcessImageNameW(p, 0, buf.as_mut_ptr(), &mut len) != 0 {
                let path = string(&buf).to_lowercase();
                skip = ROUTER.with_borrow(|r| r.profile.excluded.iter().any(|a| a.to_lowercase() == path));
            }
            CloseHandle(p);
        }
    }
    ROUTER.with_borrow_mut(|r| r.excluded = skip)
}
impl Router {
    unsafe fn target(&mut self, e: &MSLLHOOKSTRUCT) -> Option<(POINT, POINT)> {
        let pt = e.pt;
        if e.flags & LLMHF_INJECTED != 0 || self.excluded {
            self.current = RECT::default();
            self.pressure.clear();
            return None;
        }
        let r = self.current;
        if contains(r, pt) {
            if self.pressure.screen >= 0 && pt.x > r.left && pt.x < r.right - 1 && pt.y > r.top && pt.y < r.bottom - 1 {
                self.pressure.clear()
            }
            return None;
        }
        let mut start = POINT::default();
        if GetCursorPos(&mut start) == 0 {
            return None;
        }
        let p = &self.profile;
        self.current = p.screens.iter().find(|s| contains(s.px, start)).map(|s| s.px).unwrap_or_default();
        if contains(self.current, pt) {
            self.pressure.clear();
            return None;
        }
        let drag = [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON].into_iter().any(|v| GetAsyncKeyState(v as i32) < 0);
        let motion = Motion { start, end: pt, tick: e.time, reach: p.reach, drag, loop_x: p.loop_x, loop_y: p.loop_y, corners: p.corners };
        let Some(to) = route(&p.screens, &motion, &mut self.pressure).filter(|to| to.x != pt.x || to.y != pt.y) else {
            self.current = RECT::default();
            return None;
        };
        if p.pause && captured() {
            self.current = RECT::default();
            self.pressure.clear();
            return None;
        }
        if !contains(self.current, to) {
            self.current = RECT::default()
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
    let mut watch: HWINEVENTHOOK = null_mut();
    if start.send(GetCurrentThreadId()).is_ok() {
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if msg.message != UPDATE {
                DispatchMessageW(&msg);
                continue;
            }
            let Ok((profile, ready)) = rx.try_recv() else {
                continue;
            };
            let excluded = !profile.excluded.is_empty();
            ROUTER.set(Router { profile, ..Default::default() });
            if !excluded && !watch.is_null() {
                UnhookWinEvent(watch);
                watch = null_mut()
            }
            if excluded {
                if watch.is_null() {
                    watch = SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, null_mut(), Some(foreground), 0, 0, WINEVENT_OUTOFCONTEXT)
                }
                if watch.is_null() {
                    let _ = ready.send(Err("Could not watch excluded applications."));
                    break;
                }
                foreground(watch, 0, GetForegroundWindow(), 0, 0, 0, 0);
            }
            let _ = ready.send(Ok(()));
        }
    }
    if !watch.is_null() {
        UnhookWinEvent(watch);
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
#[derive(Default)]
struct Mouse {
    owner: HWND,
    file: Vec<u16>,
    layout: Vec<u16>,
    displays: Vec<Display>,
    saved: Profile,
    draft: Profile,
    enabled: bool,
    live: bool,
    status: String,
    worker: Option<Worker>,
    hotkey: Option<(u32, u32)>,
}
impl Mouse {
    fn stop(&mut self) {
        if self.hotkey.take().is_some() {
            unsafe {
                UnregisterHotKey(self.owner, RESCUE);
            }
        }
        if let Some(mut w) = self.worker.take() {
            unsafe {
                PostThreadMessageW(w.id, WM_QUIT, 0, 0);
            }
            if let Some(t) = w.thread.take() {
                let _ = t.join();
            }
        }
    }
    fn start(&mut self, draft: bool) -> Outcome {
        if !self.enabled || self.displays.is_empty() {
            return Ok(());
        }
        let p = if draft { &self.draft } else { &self.saved };
        if self.displays.len() == 1 && !p.loop_x && !p.loop_y {
            self.stop();
            return Ok(());
        }
        if self.hotkey != Some((p.mods, p.key)) {
            unsafe {
                if self.hotkey.take().is_some() {
                    UnregisterHotKey(self.owner, RESCUE);
                }
                if RegisterHotKey(self.owner, RESCUE, p.mods | MOD_NOREPEAT, p.key) == 0 {
                    return Err("Rescue shortcut unavailable. Choose another.");
                }
            }
            self.hotkey = Some((p.mods, p.key))
        }
        if self.worker.is_none() {
            self.worker = Some(Worker::start()?)
        }
        self.worker.as_ref().unwrap().update(p)
    }
    fn enable(&mut self, on: bool) {
        self.enabled = on;
        if unsafe { WritePrivateProfileStringW(SECTION, w!("Enabled"), if on { w!("1") } else { w!("0") }, self.file.as_ptr()) } == 0 {
            self.status = "Could not save the on/off setting.".into()
        }
    }
    fn sync(&mut self, draft: bool) -> bool {
        if let Err(e) = self.start(draft) {
            self.status = e.into();
            self.stop();
            self.live = false;
            self.enable(false);
            return false;
        }
        true
    }
    fn refresh(&mut self, open: bool) {
        self.stop();
        self.live = false;
        self.status.clear();
        self.displays.clear();
        self.enabled = unsafe { GetPrivateProfileIntW(SECTION, w!("Enabled"), 0, self.file.as_ptr()) } == 1;
        if !self.enabled && !open {
            self.saved = Profile::default();
            self.draft = Profile::default();
            return;
        }
        self.displays = displays();
        self.layout = layout_key(&self.displays);
        self.saved = automatic(&self.displays);
        let mut data = vec![0; 32768];
        let n = unsafe { GetPrivateProfileStringW(SECTION, self.layout.as_ptr(), w!(""), data.as_mut_ptr(), 32768, self.file.as_ptr()) };
        if n != 0 {
            if let Some(p) = self.saved.decode(&string(&data)) {
                self.saved = p
            } else {
                self.status = "Invalid profile. Using Windows layout.".into()
            }
        }
        self.draft = self.saved.clone();
        self.sync(false);
    }
    fn reset(&mut self) {
        self.stop();
        unsafe {
            WritePrivateProfileStringW(SECTION, null(), null(), self.file.as_ptr());
        }
        self.enabled = false;
        self.live = false;
        self.saved = automatic(&self.displays);
        self.draft = self.saved.clone();
        self.status.clear();
    }
    fn preview(&mut self) {
        self.status.clear();
        if self.live {
            self.sync(true);
        }
    }
    fn toggle_live(&mut self) {
        if !self.enabled {
            self.status = "Turn on routing first.".into();
            return;
        }
        self.live = !self.live;
        self.status.clear();
        self.sync(self.live);
    }
    fn undo(&mut self) {
        self.draft = self.saved.clone();
        self.status.clear();
        self.sync(self.live);
    }
    fn apply(&mut self) {
        self.status.clear();
        if !self.sync(true) {
            return;
        }
        let data = wide(&self.draft.encode());
        if data.len() > 32767 || unsafe { WritePrivateProfileStringW(SECTION, self.layout.as_ptr(), data.as_ptr(), self.file.as_ptr()) } == 0 {
            self.live = false;
            self.sync(false);
            self.status = "Could not save this layout.".into();
            return;
        }
        self.saved = self.draft.clone();
        self.status = "Layout saved for these displays.".into();
    }
    fn toggle(&mut self) {
        self.status.clear();
        if self.enabled {
            self.stop();
            self.live = false
        }
        self.enable(!self.enabled);
        self.sync(self.live);
    }
    fn rescue(&mut self) {
        if self.live && self.draft.encode() != self.saved.encode() {
            self.live = false;
            self.undo();
            self.status = "Preview cancelled.".into()
        } else if self.enabled {
            self.toggle();
            self.status = "Mouse routing stopped.".into()
        }
    }
    fn fixture(&mut self) {
        self.displays = vec![
            Display {
                px: crate::render::rect(0, 0, 3840, 2160),
                w: 600,
                h: 340,
                device: "DISPLAY1".into(),
                model: "4K display".into(),
                adapter: "Graphics adapter".into(),
                id: "A".into(),
                measured: true,
            },
            Display {
                px: crate::render::rect(3840, 0, 5760, 1080),
                w: 480,
                h: 270,
                device: "DISPLAY2".into(),
                model: "HD display".into(),
                adapter: "Graphics adapter".into(),
                id: "B".into(),
                measured: true,
            },
        ];
        self.saved = automatic(&self.displays);
        self.draft = self.saved.clone()
    }
}
#[path = "mouse_ui.rs"]
pub(crate) mod ui;

#[no_mangle]
pub(crate) extern "C" fn wu_mouse_test() -> bool {
    let mut m = Mouse::default();
    m.fixture();
    let mut p = m.saved.clone();
    let mut pressure = Pressure::default();
    pressure.clear();
    macro_rules! check {
        ($x:expr,$y:expr,$to:expr,$ty:expr,$tx:expr,$out:expr) => {
            check!($x, $y, $to, $ty, $tx, $out, false, 0)
        };
        ($x:expr,$y:expr,$to:expr,$ty:expr,$tx:expr,$out:expr,$drag:expr,$tick:expr) => {{
            let motion = Motion { start: POINT { x: $x, y: $y }, end: POINT { x: $to, y: $ty }, tick: $tick, reach: p.reach, drag: $drag, loop_x: p.loop_x, loop_y: p.loop_y, corners: p.corners };
            if route(&p.screens, &motion, &mut pressure).map(|v| (v.x, v.y)) != Some(($tx, $out)) {
                return false;
            }
        }};
    }
    if route(&p.screens, &Motion { start: POINT { x: 3, y: 5 }, end: POINT { x: 5, y: 6 }, tick: 1, reach: 100, drag: false, loop_x: false, loop_y: false, corners: false }, &mut pressure).is_some()
        || p.screens[1].y != 0
    {
        return false;
    }
    check!(3839, 540, 3840, 540, 3840, 340);
    check!(3840, 340, 3839, 340, 3839, 540);
    check!(3839, 2000, 3840, 2000, 3839, 2000);
    p.loop_x = true;
    p.loop_y = true;
    check!(0, 540, -1, 540, 5759, 340);
    check!(250, 0, 250, -1, 250, 2159);
    p.corners = true;
    check!(3839, 1800, 3840, 1800, 3840, 1079);
    p.screens[1].x += 50;
    p.reach = 30;
    check!(3839, 540, 3840, 540, 3839, 540);
    p.reach = 50;
    p.screens[0].edges[1].push(Section { from: 20, to: 40, movement: 1, drag: 0 });
    check!(3839, 540, 3840, 540, 3839, 540);
    check!(3839, 540, 3840, 540, 3840, 340, true, 0);
    check!(3839, 810, 3840, 810, 3839, 810, false, 500);
    for i in 0..2 {
        check!(3839, 540, 3842, 540, 3839, 540, false, 510 + i);
    }
    check!(3839, 540, 3842, 540, 3841, 340, false, 520);
    p.excluded.push("C:\\Games\\Próba.exe".into());
    p.screens[0].levels[3] = 45;
    let text = p.encode();
    if m.saved.decode(&text).map(|v| v.encode()).as_ref() != Some(&text) || m.saved.decode("1 0 0").is_some() || m.saved.decode(&(text + " junk")).is_some() {
        return false;
    }
    p.screens[0].w = 0;
    if m.saved.decode(&p.encode()).is_some() {
        return false;
    }
    m.displays[1].px = crate::render::rect(-1920, -1080, 0, 0);
    p = automatic(&m.displays);
    if p.screens[1].x != -480 || p.screens[1].y != -270 {
        return false;
    }
    m.displays[1].px = crate::render::rect(0, -1080, 1920, 0);
    p = automatic(&m.displays);
    check!(960, 0, 960, -1, 600, -1);
    m.displays[1].px = crate::render::rect(3840, -216, 7680, 1944);
    m.displays[1].w = 600;
    m.displays[1].h = 340;
    p = automatic(&m.displays);
    if p.screens[1].y != -34 {
        return false;
    }
    check!(3830, 100, 3850, 120, 3850, 120);
    m.displays.truncate(1);
    p = automatic(&m.displays);
    p.loop_x = true;
    check!(0, 500, -1, 500, 3839, 500);
    true
}
#[test]
fn legacy_profiles_and_seams() {
    assert!(wu_mouse_test());
    let mut e = [0; 128];
    e[21] = 60;
    e[22] = 34;
    e[127] = 162;
    assert_eq!(physical(&e), Some((600, 340)));
    e[0] = 1;
    assert_eq!(physical(&e), None);
}
