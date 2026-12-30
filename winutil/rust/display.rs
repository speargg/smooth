//! Windows CCD topology and DDC/CI transport. Enumerate on demand, never poll.
use super::*;
use std::collections::VecDeque;
use std::sync::{Condvar, Mutex};
use windows_sys::Win32::Devices::Display::*;
fn units(s: &[u16]) -> &[u16] {
    &s[..s.iter().position(|&v| v == 0).unwrap_or(s.len())]
}
pub(crate) fn string(s: &[u16]) -> String {
    String::from_utf16_lossy(units(s))
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn generic(s: &str) -> bool {
    let name = s.to_ascii_lowercase();
    matches!(name.as_str(), "" | "pnp monitor" | "monitor" | "general pnp monitor") || name.contains("generic pnp") || name.contains("generic non-pnp")
}
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Entry {
    device: [u16; 32],
    model: [u16; 64],
}
pub(crate) fn query() -> Vec<Entry> {
    let mut result: Vec<Entry> = Vec::new();
    for _ in 0..3 {
        let (mut n, mut m) = (0, 0);
        if unsafe { GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut n, &mut m) } != 0 || !(1..=128).contains(&n) || m > 256 {
            break;
        }
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); n as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); m as usize];
        match unsafe { QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut n, paths.as_mut_ptr(), &mut m, modes.as_mut_ptr(), null_mut()) } {
            ERROR_INSUFFICIENT_BUFFER => continue,
            0 => {}
            _ => break,
        }
        for p in paths.into_iter().take(n as usize) {
            let mut source = DISPLAYCONFIG_SOURCE_DEVICE_NAME::default();
            source.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME;
            source.header.size = size_of_val(&source) as _;
            source.header.adapterId = p.sourceInfo.adapterId;
            source.header.id = p.sourceInfo.id;
            let mut target = DISPLAYCONFIG_TARGET_DEVICE_NAME::default();
            target.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME;
            target.header.size = size_of_val(&target) as _;
            target.header.adapterId = p.targetInfo.adapterId;
            target.header.id = p.targetInfo.id;
            if unsafe { DisplayConfigGetDeviceInfo(&mut source.header) } != 0
                || source.viewGdiDeviceName[0] == 0
                || unsafe { DisplayConfigGetDeviceInfo(&mut target.header) } != 0
                || generic(&string(&target.monitorFriendlyDeviceName))
            {
                continue;
            }
            let device = source.viewGdiDeviceName;
            if !result.iter().any(|e| string(&e.device).eq_ignore_ascii_case(&string(&device))) {
                result.push(Entry { device, model: target.monitorFriendlyDeviceName })
            }
        }
        break;
    }
    result
}
pub(crate) fn resolve(entries: &[Entry], name: &str, fallback: &str) -> String {
    if let Some(e) = entries.iter().find(|e| string(&e.device).eq_ignore_ascii_case(name)) {
        let model = string(&e.model);
        if !generic(&model) {
            return model;
        }
    }
    if !generic(fallback) {
        return fallback.into();
    }
    let digits = &name[name.trim_end_matches(|c: char| c.is_ascii_digit()).len()..];
    format!("Display {}", if digits.is_empty() { "1" } else { digits })
}
#[no_mangle]
unsafe extern "C" fn wu_displays(out: *mut Entry, capacity: usize) -> usize {
    let entries = query();
    let n = entries.len().min(capacity);
    if n > 0 {
        std::ptr::copy_nonoverlapping(entries.as_ptr(), out, n)
    }
    n
}
unsafe fn read(ptr: *const u16, len: usize) -> String {
    if len == 0 {
        String::new()
    } else {
        String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len))
    }
}
#[no_mangle]
unsafe extern "C" fn wu_display_label(data: *const Entry, n: usize, device: *const u16, dl: usize, fallback: *const u16, fl: usize, out: *mut u16, capacity: usize) -> usize {
    let entries = if n == 0 { &[][..] } else { std::slice::from_raw_parts(data, n) };
    let label = wide(&resolve(entries, &read(device, dl), &read(fallback, fl)));
    let count = capacity.min(label.len() - 1);
    if count > 0 {
        std::ptr::copy_nonoverlapping(label.as_ptr(), out, count)
    }
    count
}
struct Physical(Vec<PHYSICAL_MONITOR>);
impl Drop for Physical {
    fn drop(&mut self) {
        unsafe {
            DestroyPhysicalMonitors(self.0.len() as _, self.0.as_ptr());
        }
    }
}
fn level(m: HMONITOR, code: u8, set: Option<i32>) -> Option<i32> {
    unsafe {
        let mut count = 0;
        if GetNumberOfPhysicalMonitorsFromHMONITOR(m, &mut count) == 0 || !(1..=256).contains(&count) {
            return None;
        }
        let mut monitors = vec![PHYSICAL_MONITOR::default(); count as usize];
        if GetPhysicalMonitorsFromHMONITOR(m, count, monitors.as_mut_ptr()) == 0 {
            return None;
        }
        let physical = Physical(monitors);
        for item in &physical.0 {
            let (mut value, mut max) = (0, 0);
            let handle = item.hPhysicalMonitor;
            if GetVCPFeatureAndVCPFeatureReply(handle, code, null_mut(), &mut value, &mut max) == 0 || max == 0 {
                continue;
            }
            if let Some(p) = set {
                let raw = (p.clamp(0, 100) as f64 * max as f64 / 100.).round() as u32;
                return (SetVCPFeature(handle, code, raw) != 0).then_some(p);
            }
            return Some((value as f64 * 100. / max as f64).round().min(100.) as i32);
        }
    }
    None
}
struct Monitor {
    handle: HMONITOR,
    device: String,
    primary: bool,
}
unsafe extern "system" fn collect(handle: HMONITOR, _dc: HDC, _rect: *mut RECT, data: LPARAM) -> i32 {
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of_val(&info) as _;
    if GetMonitorInfoW(handle, &mut info.monitorInfo) != 0 {
        (*(data as *mut Vec<Monitor>)).push(Monitor { handle, device: string(&info.szDevice), primary: info.monitorInfo.dwFlags & 1 != 0 })
    }
    1
}
fn monitors() -> Vec<Monitor> {
    let mut v = vec![];
    unsafe {
        EnumDisplayMonitors(null_mut(), null(), Some(collect), (&mut v as *mut Vec<Monitor>) as _);
    }
    v
}
pub(crate) struct Reading {
    pub device: String,
    pub label: String,
    pub value: i32,
    pub monitor: HMONITOR,
    pub primary: bool,
}
pub(crate) fn snapshot() -> Vec<Reading> {
    let names = query();
    monitors()
        .into_iter()
        .map(|m| {
            let mut d = DISPLAY_DEVICEW::default();
            d.cb = size_of_val(&d) as _;
            unsafe {
                EnumDisplayDevicesW(wide(&m.device).as_ptr(), 0, &mut d, 0);
            }
            let mut label = resolve(&names, &m.device, &string(&d.DeviceString));
            if m.primary {
                label.push_str(" (Primary)")
            }
            Reading { device: m.device, label, value: level(m.handle, 0x10, None).unwrap_or(-1), monitor: m.handle, primary: m.primary }
        })
        .collect()
}
type Add = extern "C" fn(usize, *const u16, *const u16, i32, bool);
static DDC: Mutex<()> = Mutex::new(());
#[no_mangle]
pub(crate) extern "C" fn wu_snapshot(ctx: usize, add: Add) {
    let _guard = DDC.lock().unwrap();
    for m in snapshot() {
        add(ctx, wide(&m.device).as_ptr(), wide(&m.label).as_ptr(), m.value, m.primary)
    }
}
#[repr(C)]
struct Backup {
    device: *const u16,
    dl: usize,
    label: *const u16,
    ll: usize,
    value: i32,
}
#[no_mangle]
unsafe extern "C" fn wu_restore_display(data: *const Backup, count: usize) -> bool {
    if count == 0 {
        return true;
    }
    let _guard = DDC.lock().unwrap();
    let current = snapshot();
    let mut ok = true;
    for b in std::slice::from_raw_parts(data, count) {
        let device = read(b.device, b.dl);
        let label = read(b.label, b.ll);
        let target = current.iter().find(|m| m.device == device && m.label == label && m.value >= 0);
        ok &= (0..=100).contains(&b.value) && target.is_some_and(|m| level(m.monitor, 0x10, Some(b.value)).is_some());
    }
    ok
}
enum Job {
    Refresh(usize, u32, extern "C" fn(usize, u32, bool)),
    Set(String, i32),
    Level(usize, u32, String, u8, i32),
    Power { ctx: usize, run: extern "C" fn(usize, bool) },
}
impl Job {
    fn obsolete(&self, newer: &Self) -> bool {
        match (self, newer) {
            (Self::Refresh(..), Self::Refresh(..)) => true,
            (Self::Set(a, _), Self::Set(b, _)) => a.eq_ignore_ascii_case(b),
            (Self::Level(_, _, _, _, p), Self::Level(..)) => *p < 0,
            _ => false,
        }
    }
    fn execute(self) {
        if let Self::Refresh(h, g, send) = self {
            send(h, g, true);
            return;
        }
        let _guard = DDC.lock().unwrap();
        let find = |name: &str| monitors().into_iter().find(|m| m.device.eq_ignore_ascii_case(name));
        match self {
            Self::Set(name, p) => {
                if let Some(m) = find(&name) {
                    level(m.handle, 0x10, Some(p));
                }
            }
            Self::Level(h, g, name, code, p) => {
                let value = find(&name)
                    .and_then(|m| {
                        if p >= 0 {
                            level(m.handle, code, Some(p))?;
                        }
                        level(m.handle, code, None)
                    })
                    .unwrap_or(-1);
                unsafe {
                    PostMessageW(h as _, WM_APP + 193, g as _, value as _);
                }
            }
            Self::Power { ctx, run } => run(ctx, true),
            Self::Refresh(..) => unreachable!(),
        }
    }
}
struct Queue {
    jobs: VecDeque<Job>,
    busy: bool,
    closed: bool,
}
static QUEUE: Mutex<Queue> = Mutex::new(Queue { jobs: VecDeque::new(), busy: false, closed: false });
static DONE: Condvar = Condvar::new();
fn schedule(job: Job) -> bool {
    let mut q = QUEUE.lock().unwrap();
    if q.closed {
        return false;
    }
    q.jobs.retain(|old| !old.obsolete(&job));
    q.jobs.push_back(job);
    if !q.busy {
        q.busy = true;
        if std::thread::Builder::new()
            .name("WinUtil DDC".into())
            .spawn(|| loop {
                let mut q = QUEUE.lock().unwrap();
                let Some(job) = q.jobs.pop_front() else {
                    q.busy = false;
                    DONE.notify_all();
                    break;
                };
                drop(q);
                job.execute()
            })
            .is_err()
        {
            q.busy = false;
            q.jobs.pop_back();
            return false;
        }
    }
    true
}
#[no_mangle]
pub(crate) extern "C" fn ShutdownDisplayBrightnessWorker() {
    let mut q = QUEUE.lock().unwrap();
    q.closed = true;
    for job in q.jobs.drain(..) {
        if let Job::Power { ctx, run } = job {
            run(ctx, false)
        }
    }
    while q.busy {
        q = DONE.wait(q).unwrap()
    }
}
#[no_mangle]
pub(crate) unsafe extern "C" fn wu_ddc_change(h: HWND, g: u32, device: *const u16, len: usize, channel: u32, p: i32) -> bool {
    let name = read(device, len);
    if channel == u32::MAX {
        return schedule(Job::Set(name, p.clamp(0, 100)));
    }
    let Some(&code) = [0x10, 0x12, 0x16, 0x18, 0x1a].get(channel as usize) else {
        return false;
    };
    (-1..=100).contains(&p) && schedule(Job::Level(h as _, g, name, code, p))
}
#[no_mangle]
pub(crate) extern "C" fn wu_ddc_refresh(h: usize, g: u32, send: extern "C" fn(usize, u32, bool)) {
    if !schedule(Job::Refresh(h, g, send)) {
        send(h, g, false)
    }
}
#[no_mangle]
pub(crate) extern "C" fn wu_ddc_power(ctx: usize, run: extern "C" fn(usize, bool)) -> bool {
    schedule(Job::Power { ctx, run })
}

#[test]
fn labels_and_coalescing() {
    assert_eq!(resolve(&[], "DISPLAY12", "Generic PnP Monitor"), "Display 12");
    assert_eq!(resolve(&[], "DISPLAY1", "LG OLED"), "LG OLED");
    assert!(Job::Set("DISPLAY1".into(), 10).obsolete(&Job::Set("display1".into(), 90)));
    assert!(!Job::Level(0, 1, "D".into(), 16, 20).obsolete(&Job::Level(0, 2, "D".into(), 16, -1)));
}

// Used exclusively by the opt-in /monitor-sleep-test command.
pub(crate) fn power_mode() -> i32 {
    let mut mode = -1;
    for m in monitors() {
        unsafe {
            let mut n = 0;
            if GetNumberOfPhysicalMonitorsFromHMONITOR(m.handle, &mut n) == 0 || !(1..=16).contains(&n) {
                continue;
            }
            let mut physical = vec![PHYSICAL_MONITOR::default(); n as usize];
            if GetPhysicalMonitorsFromHMONITOR(m.handle, n, physical.as_mut_ptr()) == 0 {
                continue;
            }
            let group = Physical(physical);
            for item in &group.0 {
                let desc = item.szPhysicalMonitorDescription;
                if !string(&desc).contains("M27Q X") {
                    continue;
                }
                let (mut value, mut max, mut ty) = (0, 0, 0);
                if GetVCPFeatureAndVCPFeatureReply(item.hPhysicalMonitor, 0xd6, &mut ty, &mut value, &mut max) != 0 {
                    mode = value as i32
                }
            }
        }
    }
    mode
}
pub fn capture() -> Vec<(String, String, i32)> {
    let _guard = DDC.lock().unwrap();
    snapshot().into_iter().map(|d| (d.device, d.label, d.value)).collect()
}
pub fn restore(values: &[(String, String, i32)]) -> bool {
    if values.is_empty() {
        return true;
    }
    let _guard = DDC.lock().unwrap();
    let current = snapshot();
    let mut ok = true;
    for (device, label, v) in values {
        ok &= (0..=100).contains(v) && current.iter().find(|m| m.device == *device && m.label == *label && m.value >= 0).is_some_and(|m| level(m.monitor, 0x10, Some(*v)).is_some());
    }
    ok
}
