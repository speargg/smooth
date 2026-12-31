//! Discovery, ordering and publication of battery readings.
use crate::{display::string, *};
use std::{
    collections::{BTreeMap, HashMap},
    ffi::c_void,
    sync::{LazyLock, Mutex},
};
use windows_sys::{
    core::GUID,
    Win32::{
        Devices::{DeviceAndDriverInstallation::*, Properties::*},
        System::WindowsProgramming::*,
    },
};
#[path = "hid.rs"]
pub(crate) mod hid;
pub fn list() -> Vec<Device> {
    STATE.lock().unwrap().devices.clone()
}
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Reading {
    pub part: i32,
    pub percent: i32,
    pub charging: bool,
    pub known: bool,
}
impl Reading {
    fn new(part: i32, percent: u8, charging: Option<bool>) -> Option<Self> {
        (percent <= 100).then_some(Self { part, percent: percent.into(), charging: charging.unwrap_or(false), known: charging.is_some() })
    }
    fn main(percent: u8, charging: bool) -> Option<Self> {
        Self::new(0, percent, Some(charging))
    }
}
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Device {
    pub id: String,
    pub name: String,
    pub transport: &'static str,
    pub provider: &'static str,
    pub connected: bool,
    pub levels: Vec<Reading>,
}
impl Device {
    fn single(id: String, name: &str, transport: &'static str, provider: &'static str, level: Option<Reading>) -> Self {
        Self { id, name: name.into(), transport, provider, connected: level.is_some(), levels: level.into_iter().collect() }
    }
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
struct Set(HDEVINFO);
impl Drop for Set {
    fn drop(&mut self) {
        if self.0 != -1 {
            unsafe {
                SetupDiDestroyDeviceInfoList(self.0);
            }
        }
    }
}
unsafe fn byte(set: &Set, d: &SP_DEVINFO_DATA, key: DEVPROPKEY) -> Option<u8> {
    let (mut value, mut kind, mut len) = (0, 0, 0);
    (SetupDiGetDevicePropertyW(set.0, d, &key, &mut kind, &mut value, 1, &mut len, 0) != 0 && kind == DEVPROP_TYPE_BYTE && len == 1).then_some(value)
}
unsafe fn text(set: &Set, d: &SP_DEVINFO_DATA, key: DEVPROPKEY) -> Option<String> {
    let (mut kind, mut len) = (0, 0);
    SetupDiGetDevicePropertyW(set.0, d, &key, &mut kind, null_mut(), 0, &mut len, 0);
    if kind != DEVPROP_TYPE_STRING || !(2..=65536).contains(&len) {
        return None;
    }
    let mut buf = vec![0u16; len.div_ceil(2) as usize];
    if SetupDiGetDevicePropertyW(set.0, d, &key, &mut kind, buf.as_mut_ptr().cast(), len, null_mut(), 0) == 0 || buf[0] == 0 {
        return None;
    }
    Some(string(&buf))
}
fn bluetooth_level(percent: Option<u8>, combined: Option<u8>) -> Option<Reading> {
    let combined = combined.filter(|v| *v != 201);
    let percent = percent.or_else(|| combined.map(|v| if v > 100 { v - 100 } else { v }))?;
    Reading::new(0, percent, combined.map(|v| v > 100))
}
unsafe fn container(set: &Set, d: &SP_DEVINFO_DATA, id: &str) -> String {
    let mut value = [0u8; 16];
    let (mut kind, mut len) = (0, 0);
    if SetupDiGetDevicePropertyW(set.0, d, &DEVPKEY_Device_ContainerId, &mut kind, value.as_mut_ptr(), 16, &mut len, 0) != 0 && kind == DEVPROP_TYPE_GUID && len == 16 && value != [0; 16] {
        format!("bt:{:032x}", u128::from_le_bytes(value))
    } else {
        id.into()
    }
}
unsafe fn bluetooth() -> Vec<Device> {
    const PERCENT: DEVPROPKEY = DEVPROPKEY { fmtid: GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5), pid: 2 };
    const LIFE: DEVPROPKEY = DEVPROPKEY { fmtid: GUID::from_u128(0x49cd1f76_5626_4b17_a4e8_18b4aa1a2213), pid: 10 };
    let set = Set(SetupDiGetClassDevsW(null(), null(), null_mut(), DIGCF_ALLCLASSES | DIGCF_PRESENT));
    let mut found = BTreeMap::<String, Device>::new();
    if set.0 == -1 {
        return vec![];
    }
    for i in 0.. {
        let mut d = SP_DEVINFO_DATA { cbSize: size_of::<SP_DEVINFO_DATA>() as _, ..Default::default() };
        if SetupDiEnumDeviceInfo(set.0, i, &mut d) == 0 {
            if GetLastError() == ERROR_NO_MORE_ITEMS {
                break;
            }
            continue;
        }
        let mut buf = [0; 1024];
        if SetupDiGetDeviceInstanceIdW(set.0, &d, buf.as_mut_ptr(), 1024, null_mut()) == 0 {
            continue;
        }
        let id = string(&buf);
        let upper = id.to_ascii_uppercase();
        if !["BTHENUM\\", "BTHLEDEVICE\\", "BTHHFENUM\\"].iter().any(|s| upper.starts_with(s)) {
            continue;
        }
        let pct = byte(&set, &d, PERCENT).or_else(|| byte(&set, &d, LIFE));
        let Some(level) = bluetooth_level(pct, byte(&set, &d, DEVPROPKEY { pid: 22, ..LIFE })) else {
            continue;
        };
        let name = text(&set, &d, DEVPKEY_Device_FriendlyName).or_else(|| text(&set, &d, DEVPKEY_Device_DeviceDesc)).unwrap_or_else(|| "Bluetooth device".into());
        let key = container(&set, &d, &id);
        if found.get(&key).is_none_or(|old| !old.levels[0].known && level.known) {
            found.insert(key.clone(), Device::single(key, &name, "Bluetooth", "Windows", Some(level)));
        }
    }
    let mut devices: Vec<_> = found.into_values().collect();
    distinguish(&mut devices);
    devices
}
fn distinguish(devices: &mut [Device]) {
    let mut counts = HashMap::new();
    for d in devices.iter() {
        *counts.entry(d.name.to_lowercase()).or_insert(0) += 1;
    }
    for d in devices {
        if counts[&d.name.to_lowercase()] > 1 {
            let tag = d.id.bytes().fold(0u16, |v, b| v.wrapping_mul(31).wrapping_add(b as u16));
            d.name = format!("{tag:04X} · {}", d.name);
        }
    }
}
#[test]
fn same_name_distinct_devices() {
    let mut pair = ["bt:1", "bt:2"].map(|id| Device::single(id.into(), "GameBuds", "Bluetooth", "Windows", Reading::main(42, false)));
    distinguish(&mut pair);
    assert_ne!(pair[0].name, pair[1].name);
    assert_ne!(pair[0].id, pair[1].id);
}
#[derive(Default)]
struct State {
    owner: usize,
    file: Vec<u16>,
    priority: Vec<String>,
    devices: Vec<Device>,
}
static STATE: LazyLock<Mutex<State>> = LazyLock::new(Default::default);
impl State {
    fn sort(&mut self) {
        self.devices.sort_by_cached_key(|d| (self.priority.iter().position(|v| *v == d.id).unwrap_or(usize::MAX), d.name.to_lowercase()))
    }
    fn tray(&self) -> Option<&Device> {
        self.devices.iter().find(|d| d.connected && !d.levels.is_empty())
    }
    fn notify(&self, save: bool) {
        unsafe {
            if save && self.file.len() > 1 {
                let joined = wide(&self.priority.join("|"));
                let first = wide(self.priority.first().map_or("", String::as_str));
                for (k, v) in [(w!("BatteryPriority"), joined), (w!("TrayBatteryDevice"), first)] {
                    WritePrivateProfileStringW(w!("WinUtil"), k, if v.len() > 1 { v.as_ptr() } else { null() }, self.file.as_ptr());
                }
                WritePrivateProfileStringW(null(), null(), null(), self.file.as_ptr());
            }
            if self.owner != 0 {
                PostMessageW(self.owner as HWND, WM_APP + 2, 0, 0);
            }
        }
    }
    fn publish(&mut self, mut next: Vec<Device>) {
        let mut save = false;
        for d in &mut next {
            if d.connected || !d.id.starts_with("hid:") {
                continue;
            }
            if let Some(old) = self.devices.iter().find(|v| v.id == d.id) {
                for r in &old.levels {
                    if r.part != 3 && !d.levels.iter().any(|v| v.part == r.part) {
                        d.levels.push(*r)
                    }
                }
            }
        }
        for d in &next {
            if self.priority.contains(&d.id) {
                continue;
            }
            if d.id.starts_with("hid:steelseries:gamebuds:") && !d.id.ends_with(":case") {
                if let Some((legacy, _)) = d.id.rsplit_once(':') {
                    if let Some(entry) = self.priority.iter_mut().find(|v| v.as_str() == legacy) {
                        let prefix = format!("{legacy}:");
                        if next.iter().filter(|v| v.id.starts_with(&prefix)).count() == 1 {
                            *entry = d.id.clone();
                            save = true;
                            continue;
                        }
                    }
                }
            }
            self.priority.push(d.id.clone());
            save = true
        }
        let old = std::mem::replace(&mut self.devices, next);
        self.sort();
        if save || old != self.devices {
            self.notify(save)
        }
    }
}
extern "C" fn scan() {
    let mut next = unsafe { bluetooth() };
    hid::scan(&mut next);
    for d in next.iter().filter(|d| d.connected) {
        if let Some(v) = d.levels.iter().find(|r| r.part == 0).or_else(|| d.levels.iter().min_by_key(|r| r.percent)) {
            if (0..=100).contains(&v.percent) {
                crate::charge::record(&d.id, v.percent as u8, v.known && v.charging)
            }
        }
    }
    STATE.lock().unwrap().publish(next)
}
#[no_mangle]
pub(crate) unsafe extern "C" fn wu_devices_start(h: HWND, file: *const u16) {
    let mut state = STATE.lock().unwrap();
    state.owner = h as usize;
    state.file = windows::core::PCWSTR(file).as_wide().iter().copied().chain([0]).collect();
    state.priority.clear();
    for key in [w!("BatteryPriority"), w!("TrayBatteryDevice")] {
        let mut buf = vec![0; 8192];
        GetPrivateProfileStringW(w!("WinUtil"), key, w!(""), buf.as_mut_ptr(), 8192, file);
        for v in string(&buf).split('|').filter(|v| !v.is_empty()) {
            if !state.priority.iter().any(|old| old == v) {
                state.priority.push(v.into())
            }
        }
        if !state.priority.is_empty() {
            break;
        }
    }
    drop(state);
    super::winutil_monitor_start(scan)
}
#[no_mangle]
pub(crate) unsafe extern "C" fn wu_devices_priority(ptr: *const u16, dir: i32) -> bool {
    let mut s = STATE.lock().unwrap();
    if ptr.is_null() {
        s.priority.clear();
        s.sort();
        s.priority = s.devices.iter().map(|d| d.id.clone()).collect()
    } else {
        let id = windows::core::PCWSTR(ptr).to_string().unwrap_or_default();
        let p = &mut s.priority;
        match p.iter().position(|v| *v == id) {
            Some(i) if dir < 0 && i > 0 => p.swap(i, i - 1),
            Some(i) if dir > 0 && i + 1 < p.len() => p.swap(i, i + 1),
            Some(i) if dir == 0 && i != 0 => p[..=i].rotate_right(1),
            None if dir == 0 => p.insert(0, id),
            _ => return false,
        }
        s.sort()
    }
    s.notify(true);
    true
}
pub(crate) fn move_device(from: &str, to: &str) {
    let mut s = STATE.lock().unwrap();
    let pos = |id: &str| s.priority.iter().position(|v| v == id);
    if let (Some(i), Some(j)) = (pos(from), pos(to)) {
        let id = s.priority.remove(i);
        s.priority.insert(j, id);
        s.sort();
        s.notify(true);
    }
}
type Emit = unsafe extern "C" fn(*mut c_void, *const u16, *const u16, *const u16, *const u16, bool, *const Reading, usize);
#[no_mangle]
unsafe extern "C" fn wu_devices(ctx: *mut c_void, tray: bool, emit: Emit) {
    let s = STATE.lock().unwrap();
    let send = |d: &Device| emit(ctx, wide(&d.id).as_ptr(), wide(&d.name).as_ptr(), wide(d.transport).as_ptr(), wide(d.provider).as_ptr(), d.connected, d.levels.as_ptr(), d.levels.len());
    if tray {
        if let Some(d) = s.tray() {
            send(d)
        }
    } else {
        s.devices.iter().for_each(send)
    }
}
#[test]
fn bluetooth_and_order() {
    assert_eq!(bluetooth_level(None, Some(183)), Reading::main(83, true));
    assert_eq!(bluetooth_level(None, Some(201)), None);
    let mut s = State::default();
    let device = |id: &str, level| Device::single(id.into(), id, "HID", "test", level);
    s.publish(vec![device("hid:b", Reading::main(50, false)), device("hid:a", Reading::main(40, false))]);
    assert_eq!(s.tray().unwrap().id, "hid:b");
    s.publish(vec![device("hid:a", Reading::main(38, true)), device("hid:b", None)]);
    assert_eq!(s.tray().unwrap().id, "hid:a");
    assert_eq!(s.devices[0].levels[0].percent, 50);
}
