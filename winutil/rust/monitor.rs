//! NVIDIA display configuration. Read all paths and preserve fields outside
//! the selected non-cloned output. Validate changes before persisting them.
use super::*;
use crate::{
    display::{query, resolve, string},
    nvidia::Driver,
};
use std::{
    cell::RefCell,
    ffi::{c_void, CString},
    thread::JoinHandle,
};
#[cfg(not(test))]
use windows_sys::Win32::UI::Controls::*;
#[repr(C)]
#[derive(Default, Copy, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Mode {
    width: u32,
    height: u32,
    refresh: u32,
}
impl Mode {
    fn resolution(self) -> String {
        format!("{} × {}", self.width, self.height)
    }
    fn hz(self) -> String {
        let hz = (self.refresh + 500) / 1000;
        if self.refresh.abs_diff(hz * 1000) < 50 {
            return format!("{hz} Hz");
        }
        let v = (self.refresh + 5) / 10;
        format!("{}.{:02} Hz", v / 100, v % 100)
    }
    fn valid(self) -> bool {
        self.width >= 640 && self.height >= 480 && (23000..=1000000).contains(&self.refresh)
    }
}
#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Snapshot {
    id: u32,
    mode: Mode,
    scaling: i32,
    depth: i32,
}
struct Display {
    name: String,
    device: String,
    modes: Vec<Mode>,
    original: Snapshot,
    chosen: Snapshot,
}
#[derive(Clone, Debug)]
pub struct Backup {
    pub name: String,
    pub device: String,
    pub width: u32,
    pub height: u32,
    pub refresh: u32,
    pub scaling: i32,
    pub depth: i32,
}
const SCALING: [u32; 6] = [1, 2, 6, 5, 7, 3];
// NV_DISPLAYCONFIG_PATH_INFO_V2, target and advanced V1. Retain the opaque
// timing data and driver flags exactly as returned by the third query.
#[repr(C)]
#[derive(Default, Clone)]
struct Path {
    version: u32,
    source_id: u32,
    count: u32,
    targets: *mut Target,
    source: *mut Source,
    flags: u32,
    luid: *mut c_void,
}
#[repr(C)]
#[derive(Default, Clone)]
struct Target {
    id: u32,
    detail: *mut Detail,
    index: u32,
}
#[repr(C)]
#[derive(Default, Clone)]
struct Source {
    width: u32,
    height: u32,
    other: [u32; 6],
}
#[repr(C)]
#[derive(Default, Clone)]
struct Detail {
    version: u32,
    rotation: u32,
    scaling: u32,
    refresh: u32,
    other: [u32; 28],
}
#[repr(C)]
#[derive(Default)]
struct Color {
    version: u32,
    size: u16,
    cmd: u8,
    other: [u8; 5],
    bpc: u32,
    policy: u32,
    depth: u32,
}
const _: () =
    assert!(size_of::<Path>() == 48 && size_of::<Target>() == 24 && size_of::<Source>() == 32 && size_of::<Detail>() == 128 && size_of::<Color>() == 24 && std::mem::offset_of!(Color, bpc) == 12);
struct Api {
    _driver: Driver,
    get: unsafe extern "C" fn(*mut u32, *mut Path) -> i32,
    set: unsafe extern "C" fn(u32, *mut Path, u32) -> i32,
    id: unsafe extern "C" fn(*const i8, *mut u32) -> i32,
    color: unsafe extern "C" fn(u32, *mut Color) -> i32,
}
struct Config {
    paths: Vec<Path>,
    sources: Vec<Source>,
    targets: Vec<Vec<Target>>,
    details: Vec<Vec<Detail>>,
}
impl Config {
    fn index(&self, id: u32) -> Option<usize> {
        self.targets.iter().position(|v| v.len() == 1 && v[0].id == id)
    }
}
impl Api {
    fn open() -> Option<Self> {
        let api = Driver::open().ok()?;
        unsafe { Some(Self { get: api.function(0x11abccf8).ok()?, set: api.function(0x5d8cf8de).ok()?, id: api.function(0xae457190).ok()?, color: api.function(0x92f9d80d).ok()?, _driver: api }) }
    }
    fn config(&self) -> Option<Config> {
        unsafe {
            let mut count = 0;
            if (self.get)(&mut count, null_mut()) != 0 || !(1..=32).contains(&count) {
                return None;
            }
            let n = count as usize;
            let mut paths = vec![Path { version: 0x20030, ..Default::default() }; n];
            if (self.get)(&mut count, paths.as_mut_ptr()) != 0 || count as usize != n {
                return None;
            }
            let mut sources = vec![Source::default(); n];
            let mut targets = vec![];
            let mut details = vec![];
            for (i, p) in paths.iter_mut().enumerate() {
                if !(1..=32).contains(&p.count) {
                    return None;
                }
                let mut d = vec![Detail { version: 0x10080, ..Default::default() }; p.count as usize];
                let mut t: Vec<_> = d.iter_mut().map(|detail| Target { detail, ..Default::default() }).collect();
                p.source = &mut sources[i];
                p.targets = t.as_mut_ptr();
                details.push(d);
                targets.push(t)
            }
            if (self.get)(&mut count, paths.as_mut_ptr()) != 0 || count as usize != n {
                return None;
            }
            for (i, p) in paths.iter().enumerate() {
                if p.count as usize != targets[i].len() || p.source != &raw mut sources[i] || p.targets != targets[i].as_mut_ptr() {
                    return None;
                }
                if targets[i].iter().zip(details[i].iter()).any(|(t, d)| !std::ptr::eq(t.detail, d)) {
                    return None;
                }
            }
            Some(Config { paths, sources, targets, details })
        }
    }
    fn color(&self, id: u32) -> Option<Color> {
        let mut c = Color { version: 0x50018, size: 24, cmd: 1, ..Default::default() };
        (unsafe { (self.color)(id, &mut c) } == 0).then_some(c)
    }
    fn set_depth(&self, id: u32, depth: i32) -> bool {
        let Some(mut c) = self.color(id) else {
            return false;
        };
        c.cmd = 3;
        c.bpc = match depth {
            8 => 2,
            10 => 3,
            _ => return false,
        };
        if unsafe { (self.color)(id, &mut c) } != 0 {
            return false;
        }
        c.cmd = 2;
        c.policy = 0;
        c.depth = 0;
        unsafe { (self.color)(id, &mut c) == 0 }
    }
    fn current(&self, c: &Config, id: u32) -> Option<Snapshot> {
        let i = c.index(id)?;
        let s = &c.sources[i];
        let d = &c.details[i][0];
        let depth = match self.color(id).map(|v| v.bpc) {
            Some(2) => 8,
            Some(3) => 10,
            _ => 0,
        };
        Some(Snapshot { id, mode: Mode { width: s.width, height: s.height, refresh: d.refresh }, scaling: SCALING.iter().position(|v| *v == d.scaling).unwrap_or(0) as i32, depth })
    }
    fn set_mode(&self, c: &mut Config, s: Snapshot) -> bool {
        let Some(i) = c.index(s.id) else { return false };
        if !s.mode.valid() || !(0..6).contains(&s.scaling) {
            return false;
        }
        c.sources[i].width = s.mode.width;
        c.sources[i].height = s.mode.height;
        let d = &mut c.details[i][0];
        d.refresh = s.mode.refresh;
        d.scaling = SCALING[s.scaling as usize];
        let n = c.paths.len() as u32;
        unsafe { (self.set)(n, c.paths.as_mut_ptr(), 1) == 0 && (self.set)(n, c.paths.as_mut_ptr(), 2) == 0 }
    }
    fn apply(&self, want: Snapshot) -> bool {
        let Some(mut c) = self.config() else {
            return false;
        };
        let Some(old) = self.current(&c, want.id) else {
            return false;
        };
        if (old.mode != want.mode || old.scaling != want.scaling) && !self.set_mode(&mut c, want) {
            return false;
        }
        !matches!(want.depth, 8 | 10) || want.depth == old.depth || self.set_depth(want.id, want.depth)
    }
    fn read(&self) -> Vec<Display> {
        let Some(c) = self.config() else {
            return vec![];
        };
        let names = query();
        let mut list = vec![];
        for index in 0..32 {
            let mut dev = DISPLAY_DEVICEW { cb: size_of::<DISPLAY_DEVICEW>() as _, ..Default::default() };
            if unsafe { EnumDisplayDevicesW(null(), index, &mut dev, 0) } == 0 {
                break;
            }
            if dev.StateFlags & DISPLAY_DEVICE_ATTACHED_TO_DESKTOP == 0 || dev.StateFlags & DISPLAY_DEVICE_MIRRORING_DRIVER != 0 {
                continue;
            }
            let device = string(&dev.DeviceName);
            let mut id = 0;
            let Ok(key) = CString::new(device.as_str()) else {
                continue;
            };
            if unsafe { (self.id)(key.as_ptr(), &mut id) } != 0 {
                continue;
            }
            let Some(original) = self.current(&c, id) else {
                continue;
            };
            let mut attached = DISPLAY_DEVICEW { cb: size_of::<DISPLAY_DEVICEW>() as _, ..Default::default() };
            unsafe {
                EnumDisplayDevicesW(dev.DeviceName.as_ptr(), 0, &mut attached, 0);
            }
            let name = resolve(&names, &device, &string(&attached.DeviceString));
            let mut modes = Vec::new();
            let mut m = DEVMODEW { dmSize: size_of::<DEVMODEW>() as _, ..Default::default() };
            for j in 0..2048 {
                if unsafe { EnumDisplaySettingsExW(dev.DeviceName.as_ptr(), j, &mut m, 0) } == 0 {
                    break;
                }
                let mode = Mode { width: m.dmPelsWidth, height: m.dmPelsHeight, refresh: m.dmDisplayFrequency.saturating_mul(1000) };
                if unsafe { m.Anonymous2.dmDisplayFlags } & DM_INTERLACED == 0 && m.dmBitsPerPel >= 32 && mode.valid() {
                    modes.push(mode)
                }
            }
            modes.sort_unstable_by(|a, b| b.cmp(a));
            modes.dedup();
            if !modes.contains(&original.mode) {
                modes.push(original.mode)
            }
            list.push(Display { name, device, modes, original, chosen: original });
        }
        list
    }
}
pub fn capture() -> Vec<Backup> {
    let Some(api) = Api::open() else {
        return vec![];
    };
    api.read()
        .into_iter()
        .map(|d| {
            let s = d.original;
            Backup { name: d.name, device: d.device, width: s.mode.width, height: s.mode.height, refresh: s.mode.refresh, scaling: s.scaling, depth: s.depth }
        })
        .collect()
}
const LIMIT: u32 = 15000;
#[cfg(not(test))]
unsafe extern "system" fn confirm_timer(h: HWND, msg: u32, time: usize, _: isize, _: isize) -> i32 {
    if msg == TDN_TIMER as u32 && time >= LIMIT as usize {
        SendMessageW(h, TDM_CLICK_BUTTON as u32, IDNO as _, 0);
    }
    0
}
#[cfg(test)]
fn confirm() -> bool {
    false
}
#[cfg(not(test))]
fn confirm() -> bool {
    let dialog = TASKDIALOGCONFIG {
        cbSize: size_of::<TASKDIALOGCONFIG>() as _,
        dwFlags: TDF_CALLBACK_TIMER | TDF_ALLOW_DIALOG_CANCELLATION,
        pszWindowTitle: w!("WinUtil — imported monitor settings"),
        pszMainInstruction: w!("Keep these display settings?"),
        pszContent: w!("The previous display settings will be restored after 15 seconds unless you choose Yes."),
        dwCommonButtons: TDCBF_YES_BUTTON | TDCBF_NO_BUTTON,
        nDefaultButton: IDNO,
        pfCallback: Some(confirm_timer),
        ..Default::default()
    };
    let mut choice = 0;
    unsafe { TaskDialogIndirect(&dialog, &mut choice, null_mut(), null_mut()) >= 0 && choice == IDYES }
}
pub fn restore(values: &[Backup]) -> bool {
    if values.is_empty() {
        return true;
    }
    let Some(api) = Api::open() else { return false };
    let current = api.read();
    let mut plan = vec![];
    for b in values {
        let Some(d) = current.iter().find(|d| d.device == b.device && d.name == b.name) else {
            return false;
        };
        let mode = Mode { width: b.width, height: b.height, refresh: b.refresh };
        if !d.modes.contains(&mode) {
            return false;
        }
        let want = Snapshot { id: d.original.id, mode, scaling: b.scaling, depth: b.depth };
        if want != d.original {
            plan.push((d.original, want))
        }
    }
    if plan.is_empty() {
        return true;
    }
    let ok = plan.iter().all(|(_, want)| api.apply(*want));
    drop(api);
    if ok && confirm() {
        return true;
    }
    if let Some(api) = Api::open() {
        for (old, _) in plan {
            api.apply(old);
        }
    }
    false
}

const TIMER: usize = 0x5d31;
const RESULT: u32 = WM_APP + 131;
#[derive(Clone, Copy)]
enum Job {
    Refresh,
    Apply(Snapshot),
    Revert(Snapshot),
}
struct Done {
    job: Job,
    displays: Vec<Display>,
    rollback: Option<Snapshot>,
    status: &'static str,
}
fn run(job: Job) -> Done {
    let mut result = Done { job, displays: vec![], rollback: if let Job::Revert(s) = job { Some(s) } else { None }, status: "NVIDIA driver / NVAPI unavailable" };
    let Some(api) = Api::open() else {
        return result;
    };
    match job {
        Job::Refresh => {
            result.displays = api.read();
            result.status = if result.displays.is_empty() { "No configurable NVIDIA display found" } else { "Ready" };
            return result;
        }
        Job::Revert(old) => {
            if api.apply(old) {
                result.rollback = None;
                result.status = "Previous display settings restored"
            } else {
                result.status = "Restore failed. Check NVIDIA display settings"
            }
        }
        Job::Apply(want) => {
            result.status = "Could not read the previous NVIDIA display mode";
            if let Some(mut config) = api.config() {
                if let Some(old) = api.current(&config, want.id) {
                    let changed = want.mode != old.mode || want.scaling != old.scaling;
                    if changed && !api.set_mode(&mut config, want) {
                        result.status = "NVIDIA rejected this resolution / refresh / scaling"
                    } else if matches!(want.depth, 8 | 10) && want.depth != old.depth && !api.set_depth(want.id, want.depth) {
                        if !changed || api.apply(old) {
                            result.status = "NVIDIA rejected color depth. Previous mode restored"
                        } else {
                            result.rollback = Some(old);
                            result.status = "NVIDIA rejected color depth and automatic restore failed"
                        }
                    } else {
                        result.rollback = Some(old);
                        result.status = "Keep changes? Reverts automatically after 15 s";
                    }
                }
            }
        }
    }
    result.displays = api.read();
    result
}
#[derive(Default)]
struct State {
    list: Vec<Display>,
    selected: usize,
    worker: Option<JoinHandle<Done>>,
    rollback: Option<Snapshot>,
    status: &'static str,
}
thread_local! {static STATE:RefCell<State>=RefCell::new(State::default());}
pub fn pending() -> bool {
    STATE.with_borrow(State::pending)
}
impl State {
    fn pending(&self) -> bool {
        self.worker.is_some() || self.rollback.is_some()
    }
    fn selected(&self) -> Option<&Display> {
        self.list.get(self.selected)
    }
    fn changes(&self) -> bool {
        self.selected().is_some_and(|d| d.original != d.chosen)
    }
    fn options(&self, field: i32) -> Vec<String> {
        if field == 0 {
            return self.list.iter().map(|d| d.name.clone()).collect();
        }
        let Some(d) = self.selected() else {
            return vec![];
        };
        let labels: &[&str] = match field {
            1 | 2 => {
                let mut values = vec![];
                for m in &d.modes {
                    let v = if field == 1 {
                        m.resolution()
                    } else if m.width == d.chosen.mode.width && m.height == d.chosen.mode.height {
                        m.hz()
                    } else {
                        continue;
                    };
                    if !values.contains(&v) {
                        values.push(v)
                    }
                }
                return values;
            }
            3 => &["Full screen", "Aspect ratio", "No scaling"],
            4 => &["Balanced (driver)", "GPU"],
            5 if matches!(d.original.depth, 8 | 10) => &["8-bit", "10-bit"],
            _ => &[],
        };
        labels.iter().map(|v| v.to_string()).collect()
    }
    fn option(&self, field: i32) -> usize {
        let Some(d) = self.selected() else { return 0 };
        let s = d.chosen;
        match field {
            0 => self.selected,
            1 | 2 => {
                let label = if field == 1 { s.mode.resolution() } else { s.mode.hz() };
                self.options(field).iter().position(|v| *v == label).unwrap_or_default()
            }
            3 => s.scaling as usize / 2,
            4 => s.scaling as usize & 1,
            5 => usize::from(s.depth == 10 && d.original.depth != 0),
            _ => 0,
        }
    }
    fn select(&mut self, field: i32, i: usize) {
        if self.pending() {
            return;
        }
        let choices = self.options(field);
        let Some(label) = choices.get(i) else { return };
        if field == 0 {
            self.selected = i;
            return;
        }
        let Some(d) = self.list.get_mut(self.selected) else {
            return;
        };
        let s = &mut d.chosen;
        match field {
            1 | 2 => {
                if let Some(m) = d.modes.iter().find(|m| if field == 1 { m.resolution() == *label } else { m.width == s.mode.width && m.height == s.mode.height && m.hz() == *label }) {
                    s.mode = *m
                }
            }
            3 => s.scaling = i as i32 * 2 + (s.scaling & 1),
            4 => s.scaling = s.scaling & !1 | i as i32,
            5 => s.depth = if i == 0 { 8 } else { 10 },
            _ => {}
        }
    }
    fn submit(&mut self, h: HWND, job: Job) {
        if self.worker.is_some() {
            return;
        }
        let hwnd = h as usize;
        let worker = std::thread::Builder::new().spawn(move || {
            let mut result = run(job);
            if unsafe { PostMessageW(hwnd as HWND, RESULT, 0, 0) } == 0 {
                if let Some(old) = result.rollback {
                    if Api::open().is_some_and(|a| a.apply(old)) {
                        result.rollback = None
                    }
                }
            }
            result
        });
        self.status = match worker {
            Ok(w) => {
                self.worker = Some(w);
                match job {
                    Job::Refresh => "Reading NVIDIA display settings...",
                    Job::Apply(_) => "Applying NVIDIA display settings...",
                    Job::Revert(_) => "Restoring previous display settings...",
                }
            }
            Err(_) => "Unable to start NVIDIA request",
        }
    }
    unsafe fn revert(&mut self, h: HWND) {
        if let Some(old) = self.rollback {
            KillTimer(h, TIMER);
            self.submit(h, Job::Revert(old));
            if self.worker.is_none() {
                self.status = "Restore request failed. Use Revert again"
            }
        }
    }
    unsafe fn finish(&mut self, h: HWND) {
        let Some(w) = self.worker.take() else { return };
        let Ok(result) = w.join() else {
            self.status = "NVIDIA request failed";
            return;
        };
        self.status = result.status;
        self.rollback = result.rollback;
        if !result.displays.is_empty() || matches!(result.job, Job::Refresh) {
            let id = self.selected().map(|d| d.original.id);
            self.list = result.displays;
            self.selected = self.list.iter().position(|d| Some(d.original.id) == id).unwrap_or(0);
        }
        if matches!(result.job, Job::Apply(_)) && self.rollback.is_some() && SetTimer(h, TIMER, LIMIT, None) == 0 {
            self.revert(h)
        }
        InvalidateRect(h, null(), 0);
    }
    unsafe fn shutdown(&mut self, h: HWND) {
        KillTimer(h, TIMER);
        if let Some(w) = self.worker.take() {
            if let Ok(r) = w.join() {
                self.rollback = r.rollback
            }
        }
        if let Some(old) = self.rollback {
            if let Some(api) = Api::open() {
                api.apply(old);
            }
        }
        let mut msg = MSG::default();
        while PeekMessageW(&mut msg, h, RESULT, RESULT, PM_REMOVE) != 0 {}
        *self = Self::default()
    }
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
#[no_mangle]
pub(crate) unsafe extern "C" fn wu_monitor(h: HWND, op: u32, field: i32, index: usize, update: unsafe extern "C" fn(bool, bool, bool, bool, bool, *const u16, *const u16, *const u16)) {
    STATE.with_borrow_mut(|s| {
        match op {
            0 if !s.pending() => s.submit(h, Job::Refresh),
            1 if !s.pending() => {
                s.list = vec![];
                s.selected = 0
            }
            2 => s.select(field, index),
            3 if !s.pending() && s.changes() => s.submit(h, Job::Apply(s.selected().unwrap().chosen)),
            4 if s.worker.is_none() && s.rollback.is_some() => {
                KillTimer(h, TIMER);
                s.rollback = None;
                s.status = "Display configuration saved"
            }
            5 if s.worker.is_none() => s.revert(h),
            6 => s.finish(h),
            7 => s.shutdown(h),
            _ => {}
        }
        let chosen = s.selected().map(|d| d.chosen);
        let mode = chosen.map(|v| v.mode);
        update(
            s.worker.is_some(),
            s.rollback.is_some() && s.worker.is_none(),
            s.changes(),
            chosen.is_some(),
            chosen.is_some_and(|v| matches!(v.depth, 8 | 10)),
            wide(s.status).as_ptr(),
            wide(&mode.map_or_else(|| "-".into(), Mode::resolution)).as_ptr(),
            wide(&mode.map_or_else(|| "-".into(), Mode::hz)).as_ptr(),
        )
    })
}
#[no_mangle]
unsafe extern "C" fn wu_monitor_options(field: i32, ctx: *mut c_void, push: Option<unsafe extern "C" fn(*mut c_void, *const u16)>) -> usize {
    STATE.with_borrow(|s| {
        if let Some(f) = push {
            for v in s.options(field) {
                f(ctx, wide(&v).as_ptr())
            }
        }
        s.option(field)
    })
}
#[no_mangle]
pub(crate) extern "C" fn wu_monitor_choices_test() -> bool {
    let mode = Mode { width: 2560, height: 1440, refresh: 240000 };
    let low = Mode { width: 1920, height: 1080, refresh: 240000 };
    let slower = Mode { refresh: 144000, ..low };
    let original = Snapshot { id: 42, mode, scaling: 1, depth: 8 };
    let mut s = State { list: vec![Display { device: String::new(), name: String::new(), original, chosen: original, modes: vec![mode, low, slower] }], ..Default::default() };
    if (Mode { refresh: 239760, ..mode }).hz() != "239.76 Hz" || mode.hz() != "240 Hz" {
        return false;
    }
    for (field, index) in [(1, 1), (2, 1), (3, 1), (4, 0), (5, 1)] {
        s.select(field, index);
        if s.option(field) != index {
            return false;
        }
    }
    let chosen = s.list[0].chosen;
    if chosen.mode != slower || chosen.scaling != 2 || chosen.depth != 10 || !s.changes() {
        return false;
    }
    s.list[0].original.depth = 0;
    s.select(5, 0);
    if s.list[0].chosen.depth != 10 {
        return false;
    }
    s.list[0].original.depth = 8;
    s.select(3, 2);
    s.select(4, 1);
    s.select(5, 0);
    s.list[0].chosen.scaling == 5 && s.list[0].chosen.depth == 8
}
#[test]
fn choices() {
    assert!(wu_monitor_choices_test());
    assert!(!Mode::default().valid());
    assert_eq!(SCALING, [1, 2, 6, 5, 7, 3]);
}

pub fn options(field: i32) -> (Vec<String>, usize) {
    STATE.with_borrow(|s| (s.options(field), s.option(field)))
}
pub fn ui_status() -> (bool, bool, bool, &'static str) {
    STATE.with_borrow(|s| (s.worker.is_some(), s.rollback.is_some(), s.changes(), s.status))
}
pub fn command(h: HWND, op: u32, field: i32, index: usize) {
    unsafe extern "C" fn ignore(_: bool, _: bool, _: bool, _: bool, _: bool, _: *const u16, _: *const u16, _: *const u16) {}
    unsafe { wu_monitor(h, op, field, index, ignore) }
}
