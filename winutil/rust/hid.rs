//! HID battery probes. Only open supported vendor interfaces for reports.
//! A timed out operation must finish cancellation before dropping the buffer.
use super::*;
use std::{cell::RefCell, time::Duration};
use windows_sys::Win32::{
    Devices::HumanInterfaceDevice::*,
    Storage::FileSystem::*,
    System::{Threading::*, IO::*},
};
struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}
impl Handle {
    fn open(path: &[u16], access: u32, async_io: bool) -> Option<Self> {
        let h = unsafe { CreateFileW(path.as_ptr(), access, FILE_SHARE_READ | FILE_SHARE_WRITE, null(), OPEN_EXISTING, if async_io { FILE_FLAG_OVERLAPPED } else { 0 }, null_mut()) };
        if h == INVALID_HANDLE_VALUE {
            None
        } else {
            Some(Self(h))
        }
    }
    fn io(&self, data: &mut [u8], write: bool) -> Option<usize> {
        unsafe {
            let event = Handle(CreateEventW(null(), 1, 0, null()));
            if event.0.is_null() {
                std::mem::forget(event);
                return None;
            }
            let mut ov = OVERLAPPED { hEvent: event.0, ..Default::default() };
            let mut count = 0;
            let ok = if write { WriteFile(self.0, data.as_ptr(), data.len() as _, &mut count, &mut ov) } else { ReadFile(self.0, data.as_mut_ptr(), data.len() as _, &mut count, &mut ov) };
            if ok == 0 {
                if GetLastError() != ERROR_IO_PENDING {
                    return None;
                }
                if WaitForSingleObject(event.0, 900) != WAIT_OBJECT_0 {
                    CancelIoEx(self.0, &ov);
                    GetOverlappedResult(self.0, &ov, &mut count, 1);
                    return None;
                }
                if GetOverlappedResult(self.0, &ov, &mut count, 0) == 0 {
                    return None;
                }
            }
            (count > 0 && (!write || count as usize == data.len())).then_some(count as usize)
        }
    }
}
#[derive(Default)]
struct Hid {
    serial: Option<String>,
    path: Vec<u16>,
    product: String,
    vid: u16,
    pid: u16,
    page: u16,
    usage: u16,
    input: usize,
    output: usize,
    feature: usize,
    index: Option<u8>,
}
unsafe fn inspect(set: &Set, iface: &SP_DEVICE_INTERFACE_DATA) -> Option<Hid> {
    let mut len = 0;
    SetupDiGetDeviceInterfaceDetailW(set.0, iface, null_mut(), 0, &mut len, null_mut());
    if !(8..=65536).contains(&len) {
        return None;
    }
    let mut buf = vec![0u32; len.div_ceil(4) as usize];
    let p = buf.as_mut_ptr().cast::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>();
    (*p).cbSize = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as _;
    if SetupDiGetDeviceInterfaceDetailW(set.0, iface, p, len, null_mut(), null_mut()) == 0 {
        return None;
    }
    let path = std::slice::from_raw_parts(buf.as_ptr().add(1).cast::<u16>(), (len as usize - 4) / 2);
    let lower = string(path).to_ascii_lowercase();
    if lower.is_empty() || lower.contains("vid_") && !["vid_1038", "vid_36a7", "vid_3434", "vid_373b", "vid_3554"].iter().any(|v| lower.contains(v)) {
        return None;
    }
    let path = wide(&string(path));
    let handle = Handle::open(&path, 0, false)?;
    let mut a = HIDD_ATTRIBUTES { Size: size_of::<HIDD_ATTRIBUTES>() as _, ..Default::default() };
    if !HidD_GetAttributes(handle.0, &mut a) || !matches!(a.VendorID, 0x1038 | 0x36a7 | 0x3434 | 0x373b | 0x3554) {
        return None;
    }
    let mut pre = Default::default();
    if !HidD_GetPreparsedData(handle.0, &mut pre) {
        return None;
    }
    let mut caps = HIDP_CAPS::default();
    let ok = HidP_GetCaps(pre, &mut caps) == HIDP_STATUS_SUCCESS;
    HidD_FreePreparsedData(pre);
    if !ok {
        return None;
    }
    let mut product = [0u16; 256];
    if matches!(a.VendorID, 0x36a7 | 0x3434) && !HidD_GetProductString(handle.0, product.as_mut_ptr().cast(), 512) {
        product[0] = 0
    }
    let index = lower.split_once("mi_").and_then(|(_, v)| u8::from_str_radix(v.get(..2)?, 16).ok());
    let mut serial = [0u16; 128];
    let serial = if a.VendorID == 0x1038 && HidD_GetSerialNumberString(handle.0, serial.as_mut_ptr().cast(), 256) {
        let s = string(&serial).trim().to_ascii_lowercase();
        (s.len() >= 6 && !s.bytes().all(|c| c == s.as_bytes()[0]) && !s.starts_with("012345") && !s.starts_with("123456")).then_some(s)
    } else {
        None
    };
    Some(Hid {
        serial,
        path,
        product: string(&product),
        vid: a.VendorID,
        pid: a.ProductID,
        page: caps.UsagePage,
        usage: caps.Usage,
        input: caps.InputReportByteLength.into(),
        output: caps.OutputReportByteLength.into(),
        feature: caps.FeatureReportByteLength.into(),
        index,
    })
}
unsafe fn interfaces() -> Vec<Hid> {
    let set = Set(SetupDiGetClassDevsW(&GUID_DEVINTERFACE_HID, null(), null_mut(), DIGCF_PRESENT | DIGCF_DEVICEINTERFACE));
    let mut list = vec![];
    if set.0 == -1 {
        return list;
    }
    for i in 0.. {
        let mut iface = SP_DEVICE_INTERFACE_DATA { cbSize: size_of::<SP_DEVICE_INTERFACE_DATA>() as _, ..Default::default() };
        if SetupDiEnumDeviceInterfaces(set.0, null(), &GUID_DEVINTERFACE_HID, i, &mut iface) == 0 {
            if GetLastError() == ERROR_NO_MORE_ITEMS {
                break;
            }
            continue;
        }
        if let Some(h) = inspect(&set, &iface) {
            list.push(h)
        }
    }
    list
}
fn command(data: &[u8], id: u8) -> Option<&[u8]> {
    Some(&data[data.iter().take(4).position(|v| *v == id)?..])
}
impl Hid {
    fn request(&self, data: &[u8], min: usize, expected: &[u8]) -> Option<Vec<u8>> {
        let h = Handle::open(&self.path, GENERIC_READ | GENERIC_WRITE, true)?;
        let buds = expected.len() == 1;
        let len = if buds && self.output < 2 { 64 } else { self.output.max(min) };
        let mut buf = vec![0; len];
        buf[..data.len()].copy_from_slice(data);
        h.io(&mut buf, true)?;
        let len = if buds && self.input >= 2 { self.input } else { self.input.max(64) };
        buf.resize(len, 0);
        for _ in 0..3 {
            let n = h.io(&mut buf, false)?;
            if buds {
                if command(&buf[..n], expected[0]).is_some() {
                    buf.truncate(n);
                    return Some(buf);
                }
            } else if let Some(i) = buf[..n].windows(2).take(2).position(|v| v == expected) {
                buf.truncate(n);
                buf.drain(..i);
                return Some(buf);
            }
        }
        None
    }
    fn buds(&self, id: u8) -> Option<Vec<u8>> {
        self.request(&[0, id], 2, &[id])
    }
    fn m5(&self) -> Option<Reading> {
        m5(&self.request(&[0xb3, 6], 64, &[0xb4, 6])?)
    }
    fn name<'a>(&'a self, fallback: &'a str) -> &'a str {
        if self.product.is_empty() {
            fallback
        } else {
            &self.product
        }
    }
    fn wl(&self) -> Option<Reading> {
        let h = Handle::open(&self.path, GENERIC_READ | GENERIC_WRITE, false)?;
        let mut buf = vec![0u8; self.feature.max(65)];
        buf[3..7].copy_from_slice(&[2, 2, 0, 0x83]);
        if !unsafe { HidD_SetFeature(h.0, buf.as_ptr().cast(), buf.len() as _) } {
            return None;
        }
        for _ in 0..5 {
            std::thread::sleep(Duration::from_millis(45));
            buf.fill(0);
            if unsafe { HidD_GetFeature(h.0, buf.as_mut_ptr().cast(), buf.len() as _) } {
                if let Some(v) = wl(&buf) {
                    return Some(v);
                }
            }
        }
        None
    }
}
fn wl(d: &[u8]) -> Option<Reading> {
    d.windows(8).find_map(|s| match s {
        [0xa1 | 0xa2, _, _, 2, 0, 0x83, c, p] => Reading::main(*p, *c != 0),
        _ => None,
    })
}
fn identity(d: &[u8]) -> Option<(bool, u16, u16)> {
    match d {
        [0xb6, 3, on, a, b, c, d, ..] => Some((*on != 0, u16::from_le_bytes([*a, *b]), u16::from_le_bytes([*c, *d]))),
        _ => None,
    }
}
fn m5(d: &[u8]) -> Option<Reading> {
    if !d.starts_with(&[0xb4, 6]) {
        return None;
    }
    let raw = *d.get(20)?;
    Reading::main(raw & 127, raw & 128 != 0)
}
fn nape(d: &[u8]) -> Option<Reading> {
    match d {
        [0xa7, 0x31, p, c, ..] if *c <= 2 => Reading::main(*p, *c == 1),
        _ => None,
    }
}
fn nordic52(d: &[u8]) -> Option<Reading> {
    match d {
        [8, 4, _, _, _, _, p, c, ..] => Reading::main(*p, *c != 0 && *p < 100),
        _ => None,
    }
}
fn nordic54(d: &[u8], wired: bool) -> Option<Reading> {
    match d {
        [8, 0x72, 0, _, _, 7, _, p, _, _, ..] => Reading::new(0, *p, wired.then_some(*p < 100)),
        _ => None,
    }
}
fn case(d: &[u8]) -> Option<u8> {
    command(d, 0xb7)?.get(3).copied().filter(|v| *v <= 100)
}
fn buds(d: &[u8], case: Option<u8>) -> Vec<Reading> {
    let mut result = vec![];
    if let Some([_, _, _, l, r, pl, pr, ..]) = command(d, 0xb0) {
        for (i, c, p) in [(1, l, pl), (2, r, pr)] {
            if *c == 3 {
                result.extend(Reading::new(i, *p, None))
            }
        }
        if let Some(percent) = result.iter().map(|r| r.percent).min() {
            result.insert(0, Reading { part: 0, percent, charging: false, known: false })
        }
    }
    if let Some(p) = case {
        result.extend(Reading::new(3, p, Some(p < 100)))
    }
    result
}
fn buds_id(path: &str, pid: u16) -> String {
    let hash = path.to_lowercase().encode_utf16().flat_map(u16::to_le_bytes).fold(1469598103934665603u64, |h, v| (h ^ v as u64).wrapping_mul(1099511628211));
    format!("hid:steelseries:gamebuds:{pid}:{hash:016x}")
}
// Bind a unique hardware serial to the previous path key, preserving existing
// pins and history. Shared or unavailable serials must stay path-specific.
fn receiver_id(v: &Hid, list: &[Hid]) -> String {
    serial_id(v, list, &crate::startup::directory().join("Charge").join("Receivers"))
}
fn serial_id(v: &Hid, list: &[Hid], dir: &std::path::Path) -> String {
    let fallback = buds_id(&string(&v.path), v.pid);
    let Some(serial) = &v.serial else { return fallback };
    if list.iter().filter(|h| h.pid == v.pid && h.serial == v.serial && (h.page == 0xffc0 || h.index == v.index)).count() != 1 {
        return fallback;
    }
    let key = buds_id(serial, v.pid);
    let file = dir.join(key.rsplit(':').next().unwrap_or_default());
    if let Ok(saved) = std::fs::read_to_string(&file) {
        if let Some((prefix, hash)) = saved.rsplit_once(':') {
            if prefix == format!("hid:steelseries:gamebuds:{}", v.pid) && hash.len() == 16 && hash.bytes().all(|c| c.is_ascii_hexdigit()) {
                return saved;
            }
        }
    }
    let claimed = std::fs::read_dir(dir).into_iter().flatten().flatten().any(|e| std::fs::read_to_string(e.path()).is_ok_and(|s| s == fallback));
    let id = if claimed { key } else { fallback };
    let _ = crate::support::atomic_write(&file, id.as_bytes());
    id
}
#[test]
fn receiver_identity_survives_port_change() {
    let dir = std::env::temp_dir().join(format!("smooth-buds-{}-{}", std::process::id(), crate::charge::now()));
    let make = |path: &str, s: &str| Hid { path: wide(path), serial: Some(s.into()), pid: 0x230a, ..Default::default() };
    let devices = [make("port1", "receiver_a"), make("port2", "receiver_b")];
    let first = serial_id(&devices[0], &devices, &dir);
    let second = serial_id(&devices[1], &devices, &dir);
    assert_ne!(first, second);
    let swapped = [make("port2", "receiver_a"), make("port1", "receiver_b")];
    assert_eq!(serial_id(&swapped[0], &swapped, &dir), first);
    assert_eq!(serial_id(&swapped[1], &swapped, &dir), second);
    let duplicates = [make("port1", "duplicate"), make("port2", "duplicate")];
    assert_ne!(serial_id(&duplicates[0], &duplicates, &dir), serial_id(&duplicates[1], &duplicates, &dir));
    let _ = std::fs::remove_dir_all(dir);
}
fn steelseries(list: &[Hid], out: &mut Vec<Device>) {
    let dongles: Vec<_> = list.iter().filter(|v| v.vid == 0x1038 && matches!(v.pid, 0x230a | 0x2317) && (v.page == 0xffc0 || v.index == Some(3))).collect();
    // A USB case is independent of the receiver. Its presence does not identify a pair.
    let cases = list.iter().filter(|v| v.vid == 0x1038 && matches!(v.pid, 0x230c | 0x231a) && (v.page == 0xffc0 || v.index == Some(0)));
    for v in &dongles {
        let levels = buds(&v.buds(0xb0).unwrap_or_default(), None);
        let id = receiver_id(v, list);
        out.push(Device {
            name: format!("GameBuds{} · {}", if v.pid == 0x2317 { " X" } else { "" }, &id[id.len() - 4..]),
            id,
            transport: "2.4 GHz",
            provider: "SteelSeries HID",
            connected: levels.iter().any(|r| r.part == 0),
            levels,
        })
    }
    for v in cases {
        let Some(battery) = v.buds(0xb7).and_then(|b| case(&b)) else { continue };
        let id = receiver_id(v, list);
        out.push(Device { name: format!("Buds Case · {}", &id[id.len() - 4..]), id, transport: "USB", provider: "SteelSeries HID", connected: true, levels: buds(&[], Some(battery)) })
    }
}

#[derive(Default)]
struct Known {
    m5: bool,
    generic: HashMap<u16, String>,
}
thread_local! {static KNOWN:RefCell<Known>=RefCell::new(Known::default());}
fn keychron(list: &[Hid], known: &mut Known) -> Option<Device> {
    let find = |pid| list.iter().find(|h| h.vid == 0x3434 && (h.index == Some(4) || h.page == 0xffc1) && h.pid == pid);
    let (h, transport, connected) = if let Some(h) = find(0xd048) {
        (h, "USB", true)
    } else {
        let h = find(0xd028)?;
        let identity = h.request(&[0xb5, 3], 21, &[0xb6, 3]).and_then(|v| identity(&v));
        let connected = match identity {
            Some((true, 0x3434, 0xd048)) => {
                known.m5 = true;
                true
            }
            Some((true, _, _)) => {
                known.m5 = false;
                return None;
            }
            Some((false, 0x3434, 0xd048)) => false,
            _ if known.m5 => false,
            _ => return None,
        };
        (h, "2.4 GHz", connected)
    };
    let mut d = Device::single("hid:keychron:m5-8k".into(), "Keychron M5 8K", transport, "Keychron HID", h.m5());
    d.connected |= connected;
    Some(d)
}
fn atk(list: &[Hid], out: &mut Vec<Device>) {
    let models = [
        ("atk-f1-ultimate", "ATK F1 Ultimate", 0x373B, 0x1031, 0x102E, 0xFF02, 0x0002, false),
        ("atk-a9-ultimate", "ATK A9 Ultimate", 0x373B, 0x11D9, 0x11B6, 0xFF02, 0x0002, false),
        ("atk-zero", "ATK Zero", 0x373B, 0x1155, 0x1154, 0xFF05, 0x0001, true),
        ("atk-zero", "ATK Zero", 0x373B, 0x124F, 0x1154, 0xFF05, 0x0001, true),
        ("vxe-mad-r", "VXE MAD R", 0x373B, 0x104D, 0x103F, 0xFF02, 0x0002, false),
        ("vxe-mad-r-major-plus", "VXE MAD R Major Plus", 0x373B, 0x1040, 0x104C, 0xFF02, 0x0002, false),
        ("vxe-r1-pro-max", "VXE R1 Pro Max", 0x3554, 0xF58A, 0xF58C, 0xFF02, 0x0002, false),
        ("vxe-r1-se-plus", "VXE R1 SE+", 0x3554, 0xF58E, 0xF58F, 0xFF02, 0x0002, false),
        ("vgn-f1-pro", "VGN F1 Pro", 0x3554, 0xF503, 0xF502, 0xFF02, 0x0002, false),
        ("vgn-f2-pro-max", "VGN F2 Pro Max", 0x3554, 0xFB3E, 0xFB3D, 0xFF02, 0x0002, false),
    ];
    for (id, name, vid, wireless, usb, page, usage, newer) in models {
        let id = format!("hid:atk:{id}");
        if out.iter().any(|d| d.id == id) {
            continue;
        }
        let find = |pid| list.iter().find(|v| v.vid == vid && v.pid == pid && v.page == page && v.usage == usage);
        let Some(h) = find(usb).or_else(|| find(wireless)) else {
            continue;
        };
        let wired = h.pid == usb;
        let level = if newer {
            h.request(&[8, 0x7d, 0x72, 2, 0, (!wired) as u8, 7, 1], 64, &[8, 0x72]).and_then(|v| nordic54(&v, wired))
        } else {
            let mut req = [0; 17];
            req[0] = 8;
            req[1] = 4;
            req[16] = 0x49;
            h.request(&req, 17, &[8, 4]).and_then(|v| nordic52(&v))
        };
        out.push(Device::single(id, name, if wired { "USB" } else { "2.4 GHz" }, if newer { "ATK Nordic 54 HID" } else { "ATK Nordic 52 HID" }, level))
    }
}
pub(super) fn scan(out: &mut Vec<Device>) {
    let list = unsafe { interfaces() };
    steelseries(&list, out);
    let mut fallback = None;
    for v in list.iter().filter(|v| v.vid == 0x36a7 && v.page == 0xffff) {
        let level = v.wl();
        let d = Device::single(format!("hid:wlmouse:{}", v.pid), v.name("WLMouse"), "2.4 GHz", "WLMouse HID", level);
        if level.is_some() {
            fallback = Some(d);
            break;
        }
        fallback.get_or_insert(d);
    }
    out.extend(fallback);
    KNOWN.with_borrow_mut(|known| {
        out.extend(keychron(&list, known));
        let mut seen = vec![];
        for h in list.iter().filter(|h| h.vid == 0x3434 && matches!(h.page, 0xffc1 | 0xff0a) && !matches!(h.pid, 0xd048 | 0xd028)) {
            if seen.contains(&h.pid) {
                continue;
            }
            let level = h.request(&[0, 0xa7, 0x31], 33, &[0xa7, 0x31]).and_then(|v| nape(&v)).or_else(|| h.m5());
            if level.is_some() {
                known.generic.insert(h.pid, h.name("Keychron Mouse").into());
            }
            let Some(name) = known.generic.get(&h.pid) else {
                continue;
            };
            seen.push(h.pid);
            out.push(Device::single(format!("hid:keychron:auto:{}", h.pid), name, "HID", "Keychron HID", level))
        }
    });
    atk(&list, out)
}
#[no_mangle]
pub(crate) extern "C" fn wu_devices_test() -> bool {
    let mut battery = [0; 21];
    battery[0] = 0xb4;
    battery[1] = 6;
    battery[20] = 0x91;
    let levels = buds(&[0, 0xb0, 0, 0, 3, 3, 88, 76], Some(55));
    let path = "hid#vid_1038&pid_230a&mi_03#receiver_A";
    wl(&[0xa1, 0, 0, 2, 0, 0x83, 1, 73]) == Reading::main(73, true)
        && identity(&[0xb6, 3, 1, 0x34, 0x34, 0x48, 0xd0]) == Some((true, 0x3434, 0xd048))
        && m5(&battery) == Reading::main(17, true)
        && nape(&[0xa7, 0x31, 72, 1]) == Reading::main(72, true)
        && nordic52(&[8, 4, 0, 0, 0, 0, 64, 0]) == Reading::main(64, false)
        && nordic54(&[8, 0x72, 0, 0, 0, 7, 0, 81, 0, 0], false) == Reading::new(0, 81, None)
        && levels.iter().map(|r| (r.part, r.percent)).eq([(0, 76), (1, 88), (2, 76), (3, 55)])
        && levels[3].charging
        && levels[3].known
        && case(&[0, 0xb7, 0, 0, 91]) == Some(91)
        && buds_id(path, 0x230a) == buds_id(&path.to_lowercase(), 0x230a)
        && buds_id(path, 0x230a) != buds_id(&path.replace("receiver_A", "receiver_B"), 0x230a)
        && buds_id(path, 0x230a) != buds_id(path, 0x2317)
}
#[test]
fn protocols() {
    assert!(wu_devices_test());
    assert_eq!(m5(&[0xb4, 6]), None);
    assert_eq!(nape(&[0xa7, 0x31, 101, 0]), None);
    assert_eq!(case(&[0xb7, 0, 0, 255]), None);
    assert!(buds(&[0xb0, 0], None).is_empty());
}
