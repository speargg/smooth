//! NVAPI DRS frame-rate transactions. Global settings are read-only.
use crate::nvidia::{Driver, Handle};
use std::ptr::null_mut;
const FRL: u32 = 0x10835002;
const MISSING: i32 = -166;
const IN_USE: i32 = -164;
const UNSET: i32 = -160;
type Name = [u16; 2048];
// Mirrors NVDRS_APPLICATION_V4, NVDRS_PROFILE_V1 and the pack(4) NVDRS_SETTING_V1.
#[repr(C)]
struct App {
    version: u32,
    predefined: u32,
    path: Name,
    friendly: Name,
    launcher: Name,
    folder: Name,
    flags: u32,
    command: Name,
}
#[repr(C)]
struct Profile {
    version: u32,
    name: Name,
    gpu: u32,
    predefined: u32,
    apps: u32,
    settings: u32,
}
#[repr(C)]
struct Setting {
    version: u32,
    name: Name,
    id: u32,
    kind: u32,
    location: u32,
    predefined: u32,
    valid: u32,
    default_data: [u32; 1025],
    current: [u32; 1025],
}
const _: () = assert!(size_of::<Setting>() == 12320 && size_of::<App>() == 20492 && size_of::<Profile>() == 4116 && std::mem::offset_of!(Setting, current) == 8220);
fn version<T>(rev: u32) -> u32 {
    size_of::<T>() as u32 | (rev << 16)
}
fn copy(out: &mut Name, text: &[u16]) -> bool {
    if text.is_empty() || text.len() >= out.len() {
        return false;
    }
    out[..text.len()].copy_from_slice(text);
    out[text.len()] = 0;
    true
}
type Result<T> = std::result::Result<T, i32>;
trait Profiles {
    fn lookup(&self, name: &mut Name, app: &mut App) -> Result<Handle>;
    fn create(&self, name: &[u16], path: &[u16], app: &mut App) -> Result<Handle>;
    fn global(&self) -> Result<Handle>;
    fn count(&self, profile: Handle) -> Result<u32>;
    fn write(&self, profile: Handle, value: u32) -> Result<()>;
    fn read(&self, profile: Handle) -> Result<u32>;
}
fn transaction(api: &impl Profiles, name: &[u16], path: &[u16], write: Option<u32>) -> Result<(u32, u32)> {
    let path = if path.is_empty() { name } else { path };
    let mut key = [0; 2048];
    if !copy(&mut key, path) {
        return Err(1);
    }
    let mut app: Box<App> = unsafe { Box::new_zeroed().assume_init() };
    app.version = version::<App>(4);
    let mut p = match api.lookup(&mut key, &mut app) {
        Err(MISSING) if write.is_some() => api.create(name, path, &mut app)?,
        Err(MISSING) => api.global()?,
        other => other?,
    };
    let count = api.count(p)?;
    if let Some(cap) = write {
        if cap > 1023 {
            return Err(-1);
        }
        api.write(p, cap)?;
        p = api.lookup(&mut key, &mut app)?
    }
    let value = api.read(p)?;
    if value > 1023 || write.is_some_and(|cap| cap != value) {
        return Err(-1);
    }
    Ok((value, count))
}
type SessionOp = unsafe extern "C" fn(Handle) -> i32;
struct Session {
    _api: Driver,
    s: Handle,
    destroy: SessionOp,
    load: SessionOp,
    save: SessionOp,
    find: unsafe extern "C" fn(Handle, *mut u16, *mut Handle, *mut App) -> i32,
    profile: unsafe extern "C" fn(Handle, *mut Profile, *mut Handle) -> i32,
    app: unsafe extern "C" fn(Handle, Handle, *mut App) -> i32,
    set: unsafe extern "C" fn(Handle, Handle, *mut Setting) -> i32,
    get: unsafe extern "C" fn(Handle, Handle, u32, *mut Setting) -> i32,
    base: unsafe extern "C" fn(Handle, *mut Handle) -> i32,
    existing: unsafe extern "C" fn(Handle, *mut u16, *mut Handle) -> i32,
    info: unsafe extern "C" fn(Handle, Handle, *mut Profile) -> i32,
}
impl Drop for Session {
    fn drop(&mut self) {
        if !self.s.is_null() {
            unsafe {
                (self.destroy)(self.s);
            }
        }
    }
}
fn check(status: i32) -> Result<()> {
    if status == 0 {
        Ok(())
    } else {
        Err(status)
    }
}
impl Session {
    fn open() -> std::result::Result<Self, String> {
        let api = Driver::open()?;
        unsafe {
            let create: unsafe extern "C" fn(*mut Handle) -> i32 = api.function(0x0694d52e)?;
            let mut session = Self {
                s: null_mut(),
                destroy: api.function(0xdad9cff8)?,
                load: api.function(0x375dbd6b)?,
                save: api.function(0xfcbc7e14)?,
                find: api.function(0xeee566b2)?,
                profile: api.function(0xcc176068)?,
                app: api.function(0x4347a9de)?,
                set: api.function(0x577dd202)?,
                get: api.function(0x73bf8338)?,
                base: api.function(0xda8466a0)?,
                existing: api.function(0x7e4a9a0b)?,
                info: api.function(0x61cd6fd6)?,
                _api: api,
            };
            if create(&mut session.s) != 0 || session.s.is_null() || (session.load)(session.s) != 0 {
                return Err("Cannot load driver profiles".into());
            }
            Ok(session)
        }
    }
}
impl Profiles for Session {
    fn lookup(&self, key: &mut Name, app: &mut App) -> Result<Handle> {
        let mut p = null_mut();
        check(unsafe { (self.find)(self.s, key.as_mut_ptr(), &mut p, app) })?;
        Ok(p)
    }
    fn create(&self, name: &[u16], path: &[u16], app: &mut App) -> Result<Handle> {
        unsafe {
            let mut info: Box<Profile> = Box::new_zeroed().assume_init();
            info.version = version::<Profile>(1);
            let mut label: Vec<_> = "WinUtil - ".encode_utf16().collect();
            label.extend_from_slice(path);
            if !copy(&mut info.name, &label) {
                return Err(2);
            }
            let mut p = null_mut();
            let status = (self.profile)(self.s, &mut *info, &mut p);
            if status == IN_USE {
                check((self.existing)(self.s, info.name.as_mut_ptr(), &mut p))?
            } else {
                check(status)?
            }
            copy(&mut app.path, path);
            copy(&mut app.friendly, name);
            check((self.app)(self.s, p, app))?;
            Ok(p)
        }
    }
    fn global(&self) -> Result<Handle> {
        let mut p = null_mut();
        check(unsafe { (self.base)(self.s, &mut p) })?;
        Ok(p)
    }
    fn count(&self, p: Handle) -> Result<u32> {
        let mut info: Box<Profile> = unsafe { Box::new_zeroed().assume_init() };
        info.version = version::<Profile>(1);
        check(unsafe { (self.info)(self.s, p, &mut *info) })?;
        Ok(info.apps)
    }
    fn write(&self, p: Handle, value: u32) -> Result<()> {
        unsafe {
            let mut setting: Box<Setting> = Box::new_zeroed().assume_init();
            setting.version = version::<Setting>(1);
            setting.id = FRL;
            setting.current[0] = value;
            check((self.set)(self.s, p, &mut *setting))?;
            check((self.save)(self.s))?;
            check((self.load)(self.s))
        }
    }
    fn read(&self, p: Handle) -> Result<u32> {
        let mut setting: Box<Setting> = unsafe { Box::new_zeroed().assume_init() };
        setting.version = version::<Setting>(1);
        match unsafe { (self.get)(self.s, p, FRL, &mut *setting) } {
            UNSET => Ok(0),
            0 if setting.kind == 0 => Ok(setting.current[0]),
            0 => Err(-1),
            s => Err(s),
        }
    }
}
pub(crate) extern "C" fn wu_fps_test() -> bool {
    use std::cell::Cell;
    #[derive(Default)]
    struct Mock {
        exists: Cell<bool>,
        cap: Cell<u32>,
        wrong: bool,
        fail: bool,
        created: Cell<u32>,
    }
    impl Profiles for Mock {
        fn lookup(&self, _: &mut Name, _: &mut App) -> Result<Handle> {
            if self.exists.get() {
                Ok(1 as Handle)
            } else {
                Err(MISSING)
            }
        }
        fn create(&self, _: &[u16], _: &[u16], _: &mut App) -> Result<Handle> {
            self.created.set(self.created.get() + 1);
            self.exists.set(true);
            Ok(1 as Handle)
        }
        fn global(&self) -> Result<Handle> {
            Ok(2 as Handle)
        }
        fn count(&self, _: Handle) -> Result<u32> {
            Ok(1)
        }
        fn write(&self, p: Handle, v: u32) -> Result<()> {
            if p as usize != 1 || self.fail {
                return Err(-1);
            }
            self.cap.set(v);
            Ok(())
        }
        fn read(&self, _: Handle) -> Result<u32> {
            Ok(self.cap.get() + u32::from(self.wrong))
        }
    }
    let mut m = Mock::default();
    m.cap.set(120);
    let name: Vec<_> = "test.exe".encode_utf16().collect();
    let run = |m: &Mock, v| transaction(m, &name, &[], v);
    if run(&m, None) != Ok((120, 1)) || m.created.get() != 0 || run(&m, Some(1023)) != Ok((1023, 1)) || run(&m, Some(0)) != Ok((0, 1)) || m.created.get() != 1 {
        return false;
    }
    m.fail = true;
    if run(&m, Some(100)).is_ok() {
        return false;
    }
    m.fail = false;
    m.wrong = true;
    run(&m, Some(70)).is_err() && transaction(&m, &[1; 2048], &[], None) == Err(1)
}
#[test]
fn profiles() {
    assert!(wu_fps_test())
}
pub fn capture(targets: &[(String, String, i32)]) -> Vec<(String, String, i32)> {
    let Ok(api) = Session::open() else {
        return vec![];
    };
    targets
        .iter()
        .filter_map(|(name, path, _)| {
            let (cap, _) = transaction(&api, &name.encode_utf16().collect::<Vec<_>>(), &path.encode_utf16().collect::<Vec<_>>(), None).ok()?;
            Some((name.clone(), path.clone(), cap as i32))
        })
        .collect()
}
pub fn restore(profiles: &[(String, String, i32)]) -> bool {
    if profiles.is_empty() {
        return true;
    }
    let Ok(api) = Session::open() else {
        return false;
    };
    let mut ok = true;
    for (name, path, cap) in profiles {
        ok &= transaction(&api, &name.encode_utf16().collect::<Vec<_>>(), &path.encode_utf16().collect::<Vec<_>>(), Some((*cap).clamp(0, 1023) as u32)).is_ok();
    }
    ok
}

/// A session is scoped to one request and drops before returning to the UI.
pub(crate) fn request(name: &str, path: &str, cap: Option<u32>) -> Result<(u32, u32)> {
    let s = Session::open().map_err(|_| 3)?;
    transaction(&s, &name.encode_utf16().collect::<Vec<_>>(), &path.encode_utf16().collect::<Vec<_>>(), cap)
}
