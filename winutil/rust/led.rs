//! One-shot lighting controller for the existing NVIDIA and ENE hardware.
//! Preserve the original register values on disk before switching LEDs off.
use crate::{
    nvidia::{Driver, Handle},
    *,
};
use std::{os::windows::ffi::OsStrExt, path::Path, time::Duration};
use windows::{
    core::{Interface, Result, BSTR},
    Win32::{
        Foundation::{VARIANT_FALSE, VARIANT_TRUE},
        System::{
            Com::{CoCreateInstance, CLSCTX_INPROC_SERVER},
            TaskScheduler::*,
            Variant::VARIANT,
        },
    },
};
use windows_sys::Win32::{
    Security::{Authorization::ConvertSidToStringSidW, *},
    Storage::FileSystem::*,
    System::{LibraryLoader::*, Threading::*, WindowsProgramming::*, IO::DeviceIoControl},
};
struct Owned(HANDLE);
impl Drop for Owned {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}
fn wide(s: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain([0]).collect()
}
const TASK: &str = "Smooth LED Control";
unsafe fn sid() -> Option<BSTR> {
    let mut token = null_mut();
    if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
        return None;
    }
    let token = Owned(token);
    let mut bytes = 0;
    GetTokenInformation(token.0, TokenUser, null_mut(), 0, &mut bytes);
    if bytes < size_of::<TOKEN_USER>() as u32 {
        return None;
    }
    let mut buf = vec![0u64; bytes.div_ceil(8) as usize];
    if GetTokenInformation(token.0, TokenUser, buf.as_mut_ptr().cast(), bytes, &mut bytes) == 0 {
        return None;
    }
    let user = &*buf.as_ptr().cast::<TOKEN_USER>();
    let mut raw = null_mut();
    if ConvertSidToStringSidW(user.User.Sid, &mut raw) == 0 || raw.is_null() {
        return None;
    }
    let sid = BSTR::from_wide(windows::core::PCWSTR(raw).as_wide());
    LocalFree(raw.cast());
    (!sid.is_empty()).then_some(sid)
}
unsafe fn scheduler() -> Result<(ITaskService, ITaskFolder)> {
    let s: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)?;
    let e = VARIANT::default();
    s.Connect(&e, &e, &e, &e)?;
    let folder = s.GetFolder(&BSTR::from("\\"))?;
    Ok((s, folder))
}
unsafe fn register(dir: &Path, user: BSTR) -> Result<()> {
    let (s, folder) = scheduler()?;
    let task = s.NewTask(0)?;
    if let Ok(reg) = task.RegistrationInfo() {
        let _ = reg.SetDescription(&BSTR::from("Applies the WinUtil LED state with elevated hardware access."));
    }
    let principal = task.Principal()?;
    principal.SetUserId(&user)?;
    principal.SetLogonType(TASK_LOGON_INTERACTIVE_TOKEN)?;
    principal.SetRunLevel(TASK_RUNLEVEL_HIGHEST)?;
    let settings = task.Settings()?;
    settings.SetAllowDemandStart(VARIANT_TRUE)?;
    settings.SetDisallowStartIfOnBatteries(VARIANT_FALSE)?;
    settings.SetStopIfGoingOnBatteries(VARIANT_FALSE)?;
    settings.SetHidden(VARIANT_TRUE)?;
    settings.SetMultipleInstances(TASK_INSTANCES_QUEUE)?;
    settings.SetExecutionTimeLimit(&BSTR::from("PT1M"))?;
    let exec: IExecAction = task.Actions()?.Create(TASK_ACTION_EXEC)?.cast()?;
    let path = |p: &Path| BSTR::from_wide(&p.as_os_str().encode_wide().collect::<Vec<_>>());
    exec.SetPath(&path(&dir.join("smooth-led.exe")))?;
    exec.SetArguments(&BSTR::from("/led-apply"))?;
    exec.SetWorkingDirectory(&path(dir))?;
    let e = VARIANT::default();
    folder.RegisterTaskDefinition(&BSTR::from(TASK), &task, TASK_CREATE_OR_UPDATE.0, &VARIANT::from(user), &e, TASK_LOGON_INTERACTIVE_TOKEN, &e)?;
    Ok(())
}
// Smooth normally lives in a user-writable directory. Only the copy installed
// under Program Files by explicit consent may be a highest-privilege task.
fn helper_dir() -> Option<std::path::PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::{
        System::Com::CoTaskMemFree,
        UI::Shell::{FOLDERID_ProgramFiles, SHGetKnownFolderPath},
    };
    unsafe {
        let mut p = null_mut();
        if SHGetKnownFolderPath(&FOLDERID_ProgramFiles, 0, null_mut(), &mut p) < 0 || p.is_null() {
            return None;
        }
        let path = std::ffi::OsString::from_wide(windows::core::PCWSTR(p).as_wide());
        CoTaskMemFree(p.cast());
        Some(std::path::PathBuf::from(path).join("Smooth LED"))
    }
}
pub(crate) fn installed() -> bool {
    helper_dir().is_some_and(|p| p.join("smooth-led.exe").is_file())
}
pub(crate) fn install() -> bool {
    let (Some(dir), Ok(exe)) = (helper_dir(), std::env::current_exe()) else { return false };
    if std::fs::create_dir_all(&dir).is_err() || std::fs::copy(exe, dir.join("smooth-led.exe")).is_err() {
        return false;
    }
    unsafe { sid().is_some_and(|user| register(&dir, user).is_ok()) }
}
static BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn configure(install: bool) {
    use std::sync::atomic::Ordering;
    if BUSY.swap(true, Ordering::AcqRel) {
        return;
    }
    if std::thread::Builder::new()
        .name("Lighting access".into())
        .spawn(move || {
            let _apartment = crate::support::Apartment::enter(false);
            request_access(install);
            BUSY.store(false, Ordering::Release);
        })
        .is_err()
    {
        BUSY.store(false, Ordering::Release);
        app::send(Event::Notice("Lighting".into(), "Could not start the access request.".into()));
    }
}
// ShellExecuteEx itself can wait for UAC. Never call it on the compositor thread
// or make the invisible module event window the owner of the consent dialog.
fn request_access(install: bool) {
    use windows_sys::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
    let Ok(exe) = std::env::current_exe() else { return };
    let file = wide(exe);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as _,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        hwnd: null_mut(),
        lpVerb: w!("runas"),
        lpFile: file.as_ptr(),
        lpParameters: if install { w!("/install-led-task") } else { w!("/remove-led-task") },
        nShow: SW_SHOWNORMAL,
        ..Default::default()
    };
    if unsafe { ShellExecuteExW(&mut info) } == 0 || info.hProcess.is_null() {
        app::send(Event::Notice("Lighting".into(), "LED access was not changed.".into()));
        return;
    }
    let process = info.hProcess as usize;
    unsafe {
        let handle = Owned(process as HANDLE);
        let mut code = 1;
        let ok = WaitForSingleObject(handle.0, 60000) == WAIT_OBJECT_0 && GetExitCodeProcess(handle.0, &mut code) != 0 && code == 0;
        let message = match (ok, install) {
            (false, _) => "Could not change LED access.",
            (true, true) => "LED access enabled.",
            _ => "LED access removed.",
        };
        app::send(Event::Notice("Lighting".into(), message.into()));
    }
}
pub(crate) fn remove() -> bool {
    unsafe {
        let Ok((_, f)) = scheduler() else {
            return false;
        };
        let removed = match f.DeleteTask(&BSTR::from(TASK), 0) {
            Ok(()) => true,
            Err(e) => matches!(e.code().0 as u32, 0x80070002 | 0x80070003),
        };
        if !removed {
            return false;
        }
        let Some(dir) = helper_dir() else { return false };
        if let Err(e) = std::fs::remove_file(dir.join("smooth-led.exe")) {
            if e.kind() != std::io::ErrorKind::NotFound {
                return false;
            }
        }
        let _ = std::fs::remove_dir(dir);
        true
    }
}
pub(crate) fn run() -> bool {
    unsafe { scheduler().and_then(|(_, f)| f.GetTask(&BSTR::from(TASK))).and_then(|t| t.Run(&VARIANT::default())).is_ok() }
}
struct Ini(Vec<u16>);
impl Ini {
    fn read(&self, k: &str) -> i32 {
        unsafe { GetPrivateProfileIntW(w!("WinUtil"), wide(k).as_ptr(), 0, self.0.as_ptr()) }
    }
    fn write(&self, k: &str, v: u8) -> bool {
        unsafe { WritePrivateProfileStringW(w!("WinUtil"), wide(k).as_ptr(), wide(v.to_string()).as_ptr(), self.0.as_ptr()) != 0 }
    }
    fn flush(&self) {
        unsafe {
            WritePrivateProfileStringW(null(), null(), null(), self.0.as_ptr());
        }
    }
    fn change(&self, enabled: bool, flag: &str, keys: [&str; 2], off: u8, read: impl FnOnce() -> Option<[u8; 2]>, apply: impl FnOnce([u8; 2]) -> bool) -> bool {
        let saved = self.read(flag) != 0;
        if enabled {
            if !saved {
                return true;
            }
            if !apply(keys.map(|k| self.read(k) as u8)) {
                return false;
            }
            let ok = self.write(flag, 0);
            self.flush();
            ok
        } else {
            if !saved {
                let Some(values) = read() else { return false };
                if !keys.into_iter().zip(values).all(|(k, v)| self.write(k, v)) || !self.write(flag, 1) {
                    return false;
                }
                self.flush();
            }
            apply([off; 2])
        }
    }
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
    speed: u32,
    khz: u32,
    port: u8,
    port_set: u32,
}
const _: () = assert!(size_of::<Packet>() == 64);
type Transfer = unsafe extern "C" fn(Handle, *mut Packet, *mut u32) -> i32;
fn delay(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms))
}
fn gpu(file: &Ini, enabled: bool) -> Option<bool> {
    unsafe {
        let driver = Driver::open().ok()?;
        let enumerate: unsafe extern "C" fn(*mut Handle, *mut i32) -> i32 = driver.function(0xe5ac921f).ok()?;
        let name: Option<unsafe extern "C" fn(Handle, *mut u8) -> i32> = driver.function(0xceee8e9f).ok();
        let read: Transfer = driver.function(0x4d7b0709).ok()?;
        let write: Transfer = driver.function(0x283ac65a).ok()?;
        let mut handles = [null_mut(); 64];
        let mut n = 0;
        if enumerate(handles.as_mut_ptr(), &mut n) != 0 || !(1..=64).contains(&n) {
            return None;
        }
        let target = handles[..n as usize]
            .iter()
            .copied()
            .find(|&h| {
                let mut buf = [0u8; 64];
                name.is_some_and(|f| f(h, buf.as_mut_ptr()) == 0 && crate::nvidia::ansi(&buf).contains("RTX 5080"))
            })
            .or_else(|| (n == 1).then_some(handles[0]))?;
        if target.is_null() {
            return None;
        }
        let transfer = |f: Transfer, mut reg: u8, mut value: u8| {
            let mut p = Packet { version: (3 << 16) | 64, address: 0xd0, reg: &mut reg, reg_size: 1, data: &mut value, len: 1, speed: 0xffff, khz: 6, port: 1, port_set: 1, ..Default::default() };
            let mut unknown = 0;
            (f(target, &mut p, &mut unknown) == 0).then_some(value)
        };
        let verify = |reg, expected| {
            for i in 0..3 {
                if transfer(write, reg, expected).is_some() {
                    delay(20);
                    if transfer(read, reg, 0) == Some(expected) {
                        return true;
                    }
                }
                if i < 2 {
                    delay(180 * (i + 1))
                }
            }
            false
        };
        Some(file.change(enabled, "LedGpuSnapshotValid", ["LedGpuReg06", "LedGpuReg22"], 1, || Some([transfer(read, 6, 0)?, transfer(read, 0x22, 0)?]), |[a, b]| verify(6, a) & verify(0x22, b)))
    }
}
const RAM: [u8; 2] = [0x71, 0x73];
const MODE: u16 = 0x8021;
const APPLY: u16 = 0x80a0;
struct MemoryBus(Owned);
impl MemoryBus {
    unsafe fn open() -> Option<Self> {
        let device = [w!(r"\\.\PawnIO"), w!(r"\\?\GLOBALROOT\Device\PawnIO")]
            .into_iter()
            .map(|path| CreateFileW(path, GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, null(), OPEN_EXISTING, 0, null_mut()))
            .find(|&h| h != INVALID_HANDLE_VALUE)?;
        let bus = Self(Owned(device));
        let module = GetModuleHandleW(null());
        let resource = FindResourceW(module, 201usize as *const u16, 10usize as *const u16);
        if resource.is_null() {
            return None;
        }
        let size = SizeofResource(module, resource);
        let loaded = LoadResource(module, resource);
        if loaded.is_null() || size == 0 {
            return None;
        }
        let data = LockResource(loaded);
        if data.is_null() {
            return None;
        }
        let mut n = 0;
        if DeviceIoControl(device, (41394 << 16) | (0x821 << 2), data, size, null_mut(), 0, &mut n, null_mut()) == 0 {
            return None;
        }
        Some(bus)
    }
    fn request(&self, port: bool, input: &[u64]) -> Option<Option<u64>> {
        // Only the two fixed entry points of the bundled SMBus controller are used.
        let mut data = [0u8; 104];
        let mut out = [0u64; 5];
        let (name, bytes): (&[u8], u32) = if port { (b"ioctl_piix4_port_sel", 8) } else { (b"ioctl_smbus_xfer", 40) };
        data[..name.len()].copy_from_slice(name);
        let slots = data[32..].as_chunks_mut::<8>().0;
        if input.len() > slots.len() {
            return None;
        }
        for (dst, v) in slots.iter_mut().zip(input) {
            *dst = v.to_le_bytes()
        }
        let mut n = 0;
        if unsafe { DeviceIoControl(self.0 .0, (41394 << 16) | (0x841 << 2), data.as_ptr().cast(), 32 + size_of_val(input) as u32, out.as_mut_ptr().cast(), bytes, &mut n, null_mut()) } == 0 {
            return None;
        }
        Some((n >= 8).then_some(out[0]))
    }
    fn port(&self, id: u64) -> Option<u64> {
        Some(self.request(true, &[id])?.unwrap_or(0))
    }
    fn select(&self, addr: u8, reg: u16) -> bool {
        self.request(false, &[addr.into(), 0, 0, 3, reg.swap_bytes().into(), 0, 0, 0, 0]).is_some()
    }
    fn read(&self, addr: u8) -> Option<u8> {
        if !self.select(addr, MODE) {
            return None;
        }
        Some(self.request(false, &[addr.into(), 1, 0x81, 2, 0, 0, 0, 0, 0])?? as u8)
    }
    fn write(&self, addr: u8, v: u8) -> bool {
        self.request(false, &[addr.into(), 0, 1, 2, v.into(), 0, 0, 0, 0]).is_some()
    }
    fn apply(&self, values: [u8; 2]) -> bool {
        let mut ok = true;
        for (a, v) in RAM.into_iter().zip(values) {
            ok &= self.select(a, MODE) && self.write(a, v);
            delay(10);
            ok &= self.select(a, APPLY) && self.write(a, 1);
            delay(10);
        }
        for a in RAM {
            ok &= self.write(a, 1)
        }
        ok
    }
}
fn ram(file: &Ini, enabled: bool) -> Option<bool> {
    unsafe {
        let bus = MemoryBus::open()?;
        let mutex = CreateMutexW(null(), 0, w!("Global\\Access_SMBUS.HTP.Method"));
        if mutex.is_null() {
            return None;
        }
        let mutex = Owned(mutex);
        if !matches!(WaitForSingleObject(mutex.0, 3000), WAIT_OBJECT_0 | WAIT_ABANDONED) {
            return None;
        }
        let mut ok = false;
        if let Some(port) = bus.port(0) {
            ok = file.change(enabled, "LedRamSnapshotValid", ["LedRamMode71", "LedRamMode73"], 0, || Some([bus.read(RAM[0])?, bus.read(RAM[1])?]), |v| bus.apply(v));
            if (1..=4).contains(&port) {
                let _ = bus.port(port);
            }
        }
        ReleaseMutex(mutex.0);
        Some(ok)
    }
}
pub(crate) fn apply_command(file: &Path) -> i32 {
    let file = Ini(wide(file));
    let enabled = file.read("LedEnabled") != 0;
    let mut gpu_ok = false;
    for attempt in 0..3 {
        if attempt != 0 {
            delay(350 * attempt)
        }
        if gpu(&file, enabled) == Some(true) {
            gpu_ok = true;
            break;
        }
    }
    match (gpu_ok, ram(&file, enabled) == Some(true)) {
        (true, true) => 0,
        (true, false) => 21,
        (false, true) => 22,
        _ => 23,
    }
}
#[test]
fn round_trip() {
    let path = std::env::temp_dir().join(format!("WinUtil-lighting-test-{}.ini", std::process::id()));
    let ini = Ini(wide(&path));
    let keys = ["OriginalA", "OriginalB"];
    assert!(ini.change(false, "Valid", keys, 0, || Some([24, 93]), |v| v == [0, 0]));
    assert!(ini.change(false, "Valid", keys, 0, || panic!(), |v| v == [0, 0]));
    assert!(!ini.change(true, "Valid", keys, 0, || panic!(), |_| false));
    assert!(ini.change(true, "Valid", keys, 0, || panic!(), |v| v == [24, 93]));
    assert_eq!(ini.read("Valid"), 0);
    std::fs::remove_file(path).unwrap()
}
