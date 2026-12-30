//! NVAPI is loaded for one operation at a time, never at tray startup.
use super::*;
use std::ffi::c_void;
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
pub type Handle = *mut c_void;
type Status = unsafe extern "C" fn() -> i32;
type Query = unsafe extern "C" fn(u32) -> Handle;
static API_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
pub struct Driver {
    _guard: std::sync::MutexGuard<'static, ()>,
    library: HMODULE,
    query: Query,
    shutdown: Option<Status>,
}
impl Drop for Driver {
    fn drop(&mut self) {
        unsafe {
            if let Some(close) = self.shutdown {
                close();
            }
            FreeLibrary(self.library);
        }
    }
}
pub fn ansi(b: &[u8]) -> String {
    b.iter().take_while(|v| **v != 0).map(|v| char::from(*v)).collect()
}
impl Driver {
    pub fn open() -> Result<Self, String> {
        unsafe {
            let guard = API_LOCK.lock().unwrap();
            let library = LoadLibraryExW(w!("nvapi64.dll"), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
            if library.is_null() {
                return Err("NVIDIA NVAPI (nvapi64.dll) is unavailable.".into());
            }
            let Some(query) = GetProcAddress(library, c"nvapi_QueryInterface".as_ptr().cast()) else {
                FreeLibrary(library);
                return Err("NVIDIA driver does not expose nvapi_QueryInterface.".into());
            };
            let mut api = Self { _guard: guard, library, query: std::mem::transmute::<unsafe extern "system" fn() -> isize, Query>(query), shutdown: None };
            let init: Status = api.function(0x0150e828)?;
            let close: Status = api.function(0xd22bdd7e)?;
            api.check(init(), "NvAPI_Initialize")?;
            api.shutdown = Some(close);
            Ok(api)
        }
    }
    // Each id has a fixed signature in NVIDIA's nvapi_interface.h.
    pub unsafe fn function<T: Copy>(&self, id: u32) -> Result<T, String> {
        let p = (self.query)(id);
        if p.is_null() {
            return Err(format!("Missing NVAPI function {id:08X}"));
        }
        assert_eq!(size_of::<T>(), size_of::<Handle>());
        Ok(std::mem::transmute_copy(&p))
    }
    pub fn check(&self, status: i32, name: &str) -> Result<(), String> {
        if status == 0 {
            return Ok(());
        }
        let mut b = [0; 64];
        unsafe {
            if let Ok(error) = self.function::<unsafe extern "C" fn(i32, *mut u8) -> i32>(0x6C2D048C) {
                error(status, b.as_mut_ptr());
            }
        }
        Err(format!("{name}: {} ({status})", ansi(&b)))
    }
}
#[repr(C)]
struct Edid {
    version: u32,
    data: [u8; 256],
    size: u32,
    id: u32,
    offset: u32,
}
#[repr(C)]
#[derive(Default)]
struct Packet {
    version: u32,
    mask: u32,
    ddc: u8,
    address: u8,
    reg: *mut u8,
    reg_size: u32,
    data: *mut u8,
    len: u32,
    legacy: u32,
    speed: i32,
    port: u8,
    has_port: u32,
}
const _: () = assert!(size_of::<Edid>() == 272 && size_of::<Packet>() == 64);
const HEADER: [u8; 8] = [0, 255, 255, 255, 255, 255, 255, 0];
fn fingerprint(data: &[u8; 256]) -> Option<String> {
    use std::fmt::Write;
    if data[..8] != HEADER || data[8..12] != [0x1c, 0x54, 0x14, 0x27] {
        return None;
    }
    let mut s = String::with_capacity(256);
    for v in &data[..128] {
        write!(s, "{v:02X}").ok()?;
    }
    Some(s)
}
fn command(next: u8) -> [u8; 7] {
    let mut data = [0x51, 0x84, 0x03, 0xD6, 0, next, 0];
    data[6] = data[..6].iter().fold(0x6e, |a, b| a ^ b);
    data
}
#[derive(Default, Clone)]
pub(crate) struct Route {
    pub mask: u32,
    pub name: String,
    pub edid: String,
}
impl Route {
    fn valid(&self) -> bool {
        self.mask.is_power_of_two() && !self.name.is_empty() && self.edid.len() == 256 && self.edid.bytes().all(|c| c.is_ascii_digit() || matches!(c, b'A'..=b'F'))
    }
}
fn choose(previous: &Route, off: bool, name: &str, all: u32, connected: u32, read: impl Fn(u32) -> Option<[u8; 256]>) -> Result<Route, String> {
    let paired = previous.valid();
    if paired && previous.name != name {
        return Err("NVIDIA GPU changed. Pair M27Q X again while powered on.".into());
    }
    let mut found = None;
    for mask in (0..24).map(|i| 1 << i).filter(|m| connected & m != 0) {
        let Some(edid) = read(mask).as_ref().and_then(fingerprint) else {
            continue;
        };
        if paired && previous.edid != edid {
            continue;
        }
        if found.is_some() {
            return Err("Multiple M27Q X monitors matched. No command was sent.".into());
        }
        found = Some(Route { mask, name: name.into(), edid });
    }
    if let Some(r) = found {
        return Ok(r);
    }
    if !paired {
        return Err("M27Q X (GBT2714) was not found. Power it on once to register its NVIDIA output.".into());
    }
    if all & previous.mask == 0 {
        return Err("Saved NVIDIA output no longer exists. Re-pair M27Q X.".into());
    }
    match read(previous.mask) {
        Some(e) if fingerprint(&e).as_ref() != Some(&previous.edid) => Err("Saved output is occupied by another display. No command was sent.".into()),
        None if connected & previous.mask != 0 || !off => Err("Cannot verify the saved M27Q X output. Reconnect and pair it while powered on.".into()),
        _ => Ok(previous.clone()),
    }
}
pub(crate) fn power(off: bool, saved: &Route) -> Result<Route, String> {
    let api = Driver::open()?;
    unsafe {
        let enumerate: unsafe extern "C" fn(*mut Handle, *mut i32) -> i32 = api.function(0xE5AC921F)?;
        let gpu_name: unsafe extern "C" fn(Handle, *mut u8) -> i32 = api.function(0xCEEE8E9F)?;
        let edid: unsafe extern "C" fn(Handle, u32, *mut Edid) -> i32 = api.function(0x37D32E69)?;
        let write: unsafe extern "C" fn(Handle, *mut Packet) -> i32 = api.function(0xE812EB07)?;
        let mut handles = [null_mut(); 64];
        let mut count = 0;
        api.check(enumerate(handles.as_mut_ptr(), &mut count), "NvAPI_EnumPhysicalGPUs")?;
        let gpu = handles[0];
        if count != 1 || gpu.is_null() {
            return Err("M27Q X control requires exactly one NVIDIA physical GPU.".into());
        }
        let mut name = [0; 64];
        api.check(gpu_name(gpu, name.as_mut_ptr()), "NvAPI_GPU_GetFullName")?;
        let name = ansi(&name);
        if name.is_empty() {
            return Err("NVIDIA GPU name is empty.".into());
        }
        let outputs = |id, label| -> Result<u32, String> {
            let get: unsafe extern "C" fn(Handle, *mut u32) -> i32 = api.function(id)?;
            let mut mask = 0;
            api.check(get(gpu, &mut mask), label)?;
            Ok(mask)
        };
        let route = choose(saved, off, &name, outputs(0x7D554F8E, "NvAPI_GPU_GetAllOutputs")?, outputs(0x1730BFC9, "NvAPI_GPU_GetConnectedOutputs")?, |mask| {
            let mut e: Edid = std::mem::zeroed();
            e.version = 272 | (3 << 16);
            (edid(gpu, mask, &mut e) == 0 && e.data[..8] == HEADER).then_some(e.data)
        })?;
        let next = if off { 1 } else { 4 };
        let mut data = command(next);
        let mut packet = Packet { version: 64 | (3 << 16), mask: route.mask, ddc: 1, address: 0x6e, data: data.as_mut_ptr(), len: 7, legacy: 0xffff, ..Default::default() };
        api.check(write(gpu, &mut packet), &format!("NVAPI I2C DDC/CI (D6={next}) failed"))?;
        Ok(route)
    }
}
#[no_mangle]
unsafe extern "C" fn wu_power(off: bool, mask: u32, gpu: *const u16, edid: *const u16, ctx: usize, complete: extern "C" fn(usize, u32, *const u16, *const u16, *const u16)) {
    let text = |s| windows::core::PCWSTR(s).to_string().unwrap_or_default();
    let result = power(off, &Route { mask, name: text(gpu), edid: text(edid) });
    let (r, msg) = match result {
        Ok(r) => (r, String::new()),
        Err(e) => (Route::default(), e),
    };
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<_>>();
    complete(ctx, r.mask, wide(&r.name).as_ptr(), wide(&r.edid).as_ptr(), wide(&msg).as_ptr())
}
#[no_mangle]
pub(crate) extern "C" fn M27QXPowerProtocolSelfTest() -> bool {
    let mut data = [0; 256];
    data[..8].copy_from_slice(&HEADER);
    data[8..12].copy_from_slice(&[0x1c, 0x54, 0x14, 0x27]);
    let Ok(r) = choose(&Route::default(), false, "RTX", 0x800, 0x800, |_| Some(data)) else {
        return false;
    };
    let mut invalid = r.clone();
    invalid.mask = 0x2800;
    let unique = choose(&r, false, "RTX", 3, 3, |_| Some(data)).is_err();
    data[11] = 0x28;
    r.valid()
        && !invalid.valid()
        && unique
        && fingerprint(&data).is_none()
        && command(1)[6] == 0x6f
        && command(4)[6] == 0x6a
        && choose(&r, true, "RTX", 0x800, 0, |_| None).is_ok()
        && choose(&r, false, "RTX", 0x800, 0, |_| None).is_err()
        && choose(&r, true, "RTX", 0x800, 0, |_| Some(data)).is_err()
}
#[test]
fn pairing() {
    assert!(M27QXPowerProtocolSelfTest())
}

#[no_mangle]
pub(crate) extern "C" fn M27QXHardwareSleepTest() -> bool {
    use crate::display::power_mode;
    let wait = |ms| std::thread::sleep(std::time::Duration::from_millis(ms));
    let awake = || {
        let mut v = -1;
        for _ in 0..24 {
            v = power_mode();
            if v == 1 {
                break;
            }
            wait(250)
        }
        v
    };
    let Ok(route) = power(true, &Route::default()) else {
        return false;
    };
    let before = awake();
    let sleep = power(false, &route).is_ok();
    wait(1000);
    let during = power_mode();
    let mut wake = power(true, &route).is_ok();
    for _ in 0..2 {
        if wake {
            break;
        }
        wait(500);
        wake = power(true, &route).is_ok()
    }
    wait(1500);
    let after = awake();
    let ok = sleep && wake && before == 1 && matches!(during, 2 | 4) && after == 1;
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::fs::write(
            exe.with_file_name("monitor-sleep-test.json"),
            format!(r#"{{"ok":{ok},"sleepCommandAccepted":{sleep},"wakeCommandAccepted":{wake},"before":{before},"during":{during},"after":{after}}}"#),
        );
    }
    ok
}
