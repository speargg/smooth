//! Version 1 settings backups. Import accepts only known file slots, validates
//! all hardware targets, and applies after the normal settings writers exit.
use super::*;
use std::{
    cell::RefCell,
    ffi::OsString,
    fs::{self, File},
    io::Read,
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
};
use windows::{
    core::HSTRING,
    Data::Json::{JsonArray, JsonObject, JsonValue, JsonValueType},
};
use windows_sys::Win32::{
    Security::Cryptography::*,
    System::{SystemInformation::GetTickCount64, WindowsProgramming::WritePrivateProfileStringW},
    UI::Controls::Dialogs::*,
};
pub const NAMES: [&str; 5] = ["settings.ini", "cpu_affinity.ini", "screenshot.ini", "settings.servers.ini", "hardware-settings.json"];
const HARDWARE: usize = NAMES.len() - 1;
const FORMAT: &str = "WinUtil settings backup";
const MAX_FILE: usize = 8 * 1024 * 1024;
const MAX_BACKUP: usize = 40 * 1024 * 1024;
#[derive(Default, PartialEq, Eq)]
struct Backup {
    files: [Option<Vec<u8>>; NAMES.len()],
    startup: bool,
}
thread_local! {static PENDING:RefCell<Option<Backup>>=const{RefCell::new(None)};}
#[derive(Default)]
struct Hardware {
    fps: Vec<(String, String, i32)>,
    displays: Vec<monitor::Backup>,
    brightness: Vec<(String, String, i32)>,
}
#[derive(Debug)]
struct Invalid;
impl From<windows::core::Error> for Invalid {
    fn from(_: windows::core::Error) -> Self {
        Self
    }
}
impl From<std::io::Error> for Invalid {
    fn from(_: std::io::Error) -> Self {
        Self
    }
}
type Result<T> = std::result::Result<T, Invalid>;
fn require(ok: bool) -> Result<()> {
    ok.then_some(()).ok_or(Invalid)
}
fn json(bytes: &[u8]) -> Result<JsonObject> {
    let s = std::str::from_utf8(bytes).map_err(|_| Invalid)?;
    Ok(JsonObject::Parse(&s.into())?)
}
fn stringify(obj: &JsonObject) -> Result<Vec<u8>> {
    Ok(obj.Stringify()?.to_string_lossy().into_bytes())
}
fn number(item: &JsonObject, key: &str, min: i32, max: i32) -> Result<i32> {
    let n = item.GetNamedNumber(&key.into())?;
    require((min as f64..=max as f64).contains(&n) && n.fract() == 0.)?;
    Ok(n as i32)
}
fn text(item: &JsonObject, key: &str, optional: bool) -> Result<String> {
    let s = item.GetNamedString(&key.into())?;
    require((optional || !s.is_empty()) && s.len() <= if optional { 32767 } else { 2047 } && !s.contains(&0))?;
    String::from_utf16(&s).map_err(|_| Invalid)
}
fn set_text(item: &JsonObject, key: &str, value: &str) -> Result<()> {
    item.SetNamedValue(&key.into(), &JsonValue::CreateStringValue(&value.into())?)?;
    Ok(())
}
fn set_number(item: &JsonObject, key: &str, value: impl Into<f64>) -> Result<()> {
    item.SetNamedValue(&key.into(), &JsonValue::CreateNumberValue(value.into())?)?;
    Ok(())
}
impl Hardware {
    fn parse(bytes: &[u8]) -> Result<Self> {
        let root = json(bytes)?;
        require(root.GetNamedNumber(&"version".into())? == 1.)?;
        let apps = root.GetNamedArray(&"fps".into())?;
        let displays = root.GetNamedArray(&"displays".into())?;
        let levels = root.GetNamedArray(&"brightness".into())?;
        require(apps.Size()? <= 1024 && displays.Size()? <= 32 && levels.Size()? <= 32)?;
        let mut hw = Self::default();
        for i in 0..apps.Size()? {
            let obj = apps.GetAt(i)?.GetObject()?;
            hw.fps.push((text(&obj, "name", false)?, text(&obj, "path", true)?, number(&obj, "cap", 0, 1023)?));
        }
        for i in 0..displays.Size()? {
            let obj = displays.GetAt(i)?.GetObject()?;
            let depth = number(&obj, "depth", 0, 10)?;
            require(matches!(depth, 0 | 8 | 10))?;
            hw.displays.push(monitor::Backup {
                name: text(&obj, "name", false)?,
                device: text(&obj, "device", false)?,
                width: number(&obj, "width", 128, 16384)? as u32,
                height: number(&obj, "height", 128, 16384)? as u32,
                refresh: number(&obj, "refreshMilli", 1000, 1000000)? as u32,
                scaling: number(&obj, "scaling", 0, 5)?,
                depth,
            });
        }
        for i in 0..levels.Size()? {
            let obj = levels.GetAt(i)?.GetObject()?;
            hw.brightness.push((text(&obj, "device", false)?, text(&obj, "label", false)?, number(&obj, "value", 0, 100)?));
        }
        Ok(hw)
    }
    fn capture() -> Self {
        let targets: Vec<_> = cpu::targets().into_iter().map(|(exe, path)| (exe, path, 0)).collect();
        Self { fps: fps::capture(&targets), displays: monitor::capture(), brightness: display::capture().into_iter().filter(|(_, _, v)| (0..=100).contains(v)).collect() }
    }
    fn serialize(&self) -> Result<Vec<u8>> {
        let root = JsonObject::new()?;
        set_number(&root, "version", 1)?;
        let apps = JsonArray::new()?;
        for (name, path, cap) in &self.fps {
            let item = JsonObject::new()?;
            set_text(&item, "name", name)?;
            set_text(&item, "path", path)?;
            set_number(&item, "cap", *cap)?;
            apps.Append(&item)?;
        }
        let screens = JsonArray::new()?;
        for d in &self.displays {
            let item = JsonObject::new()?;
            set_text(&item, "name", &d.name)?;
            set_text(&item, "device", &d.device)?;
            set_number(&item, "width", d.width)?;
            set_number(&item, "height", d.height)?;
            set_number(&item, "refreshMilli", d.refresh)?;
            set_number(&item, "scaling", d.scaling)?;
            set_number(&item, "depth", d.depth)?;
            screens.Append(&item)?;
        }
        let levels = JsonArray::new()?;
        for (device, label, v) in &self.brightness {
            let item = JsonObject::new()?;
            set_text(&item, "device", device)?;
            set_text(&item, "label", label)?;
            set_number(&item, "value", *v)?;
            levels.Append(&item)?;
        }
        root.SetNamedValue(&"fps".into(), &apps)?;
        root.SetNamedValue(&"displays".into(), &screens)?;
        root.SetNamedValue(&"brightness".into(), &levels)?;
        let bytes = stringify(&root)?;
        Self::parse(&bytes)?;
        Ok(bytes)
    }
    fn apply(&self) -> bool {
        let displays = monitor::restore(&self.displays);
        let fps = fps::restore(&self.fps);
        let brightness = display::restore(&self.brightness);
        displays && fps && brightness
    }
}
fn encode(data: &[u8]) -> Result<HSTRING> {
    require(data.len() <= MAX_FILE)?;
    if data.is_empty() {
        return Ok(HSTRING::new());
    }
    let mut len = 0;
    let convert = |p: *mut u16, n: &mut u32| unsafe { CryptBinaryToStringW(data.as_ptr(), data.len() as _, CRYPT_STRING_BASE64 | CRYPT_STRING_NOCRLF, p, n) != 0 };
    require(convert(null_mut(), &mut len))?;
    let mut out = vec![0; len as usize];
    require(convert(out.as_mut_ptr(), &mut len))?;
    Ok(HSTRING::from_wide(&out[..len as usize]))
}
fn decode(s: &HSTRING) -> Result<Vec<u8>> {
    if s.is_empty() {
        return Ok(vec![]);
    }
    require(!s.contains(&0))?;
    let mut len = 0;
    let convert = |p: *mut u8, n: &mut u32| unsafe { CryptStringToBinaryW(s.as_ptr(), s.len() as _, CRYPT_STRING_BASE64 | CRYPT_STRING_STRICT, p, n, null_mut(), null_mut()) != 0 };
    require(convert(null_mut(), &mut len) && len as usize <= MAX_FILE)?;
    let mut out = vec![0; len as usize];
    require(convert(out.as_mut_ptr(), &mut len))?;
    out.truncate(len as usize);
    Ok(out)
}
fn read(path: &Path, limit: usize) -> Result<Vec<u8>> {
    let f = File::open(path)?;
    let size = f.metadata()?.len();
    require(size <= limit as u64)?;
    let mut v = Vec::with_capacity(size as usize);
    f.take(limit as u64 + 1).read_to_end(&mut v)?;
    require(v.len() as u64 == size)?;
    Ok(v)
}
impl Backup {
    fn capture(dir: &Path, startup: bool) -> Result<Self> {
        let mut b = Self { startup, ..Default::default() };
        for (i, name) in NAMES.iter().enumerate() {
            let path = dir.join(name);
            if path.try_exists()? {
                b.files[i] = Some(read(&path, MAX_FILE)?)
            }
        }
        Ok(b)
    }
    fn serialize(&self) -> Result<Vec<u8>> {
        let root = JsonObject::new()?;
        let files = JsonObject::new()?;
        set_text(&root, "format", FORMAT)?;
        set_number(&root, "version", 1)?;
        root.SetNamedValue(&"startup".into(), &JsonValue::CreateBooleanValue(self.startup)?)?;
        for (name, data) in NAMES.iter().zip(&self.files) {
            let value = if let Some(data) = data { JsonValue::CreateStringValue(&encode(data)?)? } else { JsonValue::CreateNullValue()? };
            files.SetNamedValue(&(*name).into(), &value)?;
        }
        root.SetNamedValue(&"files".into(), &files)?;
        let bytes = stringify(&root)?;
        require(bytes.len() <= MAX_BACKUP)?;
        Ok(bytes)
    }
    fn parse(bytes: &[u8]) -> Result<Self> {
        require(bytes.len() <= MAX_BACKUP)?;
        let root = json(bytes)?;
        require(root.GetNamedString(&"format".into())? == FORMAT && root.GetNamedNumber(&"version".into())? == 1.)?;
        let files = root.GetNamedObject(&"files".into())?;
        // Accept older exports but never import or export updater credentials.
        let size = files.Size()? as usize - usize::from(files.HasKey(&"updates.ini".into())?);
        require(size == NAMES.len() || (size == NAMES.len() + 2 && files.HasKey(&"Recording/settings.json".into())? && files.HasKey(&"Recording/seen.json".into())?))?;
        let mut b = Self { startup: root.GetNamedBoolean(&"startup".into())?, ..Default::default() };
        let mut total = 0;
        for (i, name) in NAMES.iter().enumerate() {
            let value = files.GetNamedValue(&(*name).into())?;
            if value.ValueType()? == JsonValueType::Null {
                continue;
            }
            let data = decode(&value.GetString()?)?;
            total += data.len();
            require(total <= MAX_BACKUP)?;
            if i == HARDWARE {
                Hardware::parse(&data)?;
            }
            b.files[i] = Some(data)
        }
        require(b.files[0].as_ref().is_some_and(|v| !v.is_empty()))?;
        Ok(b)
    }
    fn restore(&self, dir: &Path) -> Result<()> {
        let path: Vec<u16> = dir.join(NAMES[0]).as_os_str().encode_wide().chain([0]).collect();
        unsafe {
            WritePrivateProfileStringW(null(), null(), null(), path.as_ptr());
        }
        for (name, data) in NAMES.iter().zip(&self.files) {
            let p = dir.join(name);
            if let Some(data) = data {
                support::atomic_write(&p, data)?
            } else if let Err(e) = fs::remove_file(p) {
                if e.kind() != std::io::ErrorKind::NotFound {
                    return Err(e.into());
                }
            }
        }
        Ok(())
    }
}

fn choose(h: HWND, save: bool) -> Option<PathBuf> {
    let mut file = vec![0u16; 32768];
    for (a, b) in file.iter_mut().zip("WinUtil-settings.json".encode_utf16()) {
        *a = b
    }
    let filter: Vec<_> = "WinUtil settings (*.json)\0*.json\0\0".encode_utf16().collect();
    let mut dlg = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as _,
        hwndOwner: h,
        lpstrFilter: filter.as_ptr(),
        lpstrFile: file.as_mut_ptr(),
        nMaxFile: file.len() as _,
        lpstrDefExt: w!("json"),
        Flags: OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST | if save { OFN_OVERWRITEPROMPT } else { OFN_FILEMUSTEXIST },
        ..Default::default()
    };
    let selected = unsafe {
        if save {
            GetSaveFileNameW(&mut dlg)
        } else {
            GetOpenFileNameW(&mut dlg)
        }
    };
    if selected == 0 {
        return None;
    }
    let end = file.iter().position(|v| *v == 0)?;
    Some(PathBuf::from(OsString::from_wide(&file[..end])))
}
fn notify(h: HWND, s: &str, flags: u32) -> i32 {
    let msg: Vec<_> = s.encode_utf16().chain([0]).collect();
    unsafe { MessageBoxW(h, msg.as_ptr(), w!("WinUtil"), flags) }
}
fn snapshot(dir: &Path) -> Result<Backup> {
    let mut old = Backup::capture(dir, false)?;
    old.files[HARDWARE] = Some(Hardware::capture().serialize()?);
    Ok(old)
}
pub fn export(h: HWND) {
    let _apartment = support::Apartment::enter(false);
    panel::modal(h, true);
    if let Some(path) = choose(h, true) {
        panel::flush();
        if monitor::pending() {
            notify(h, "Finish the pending monitor change before exporting settings.", MB_OK | MB_ICONINFORMATION);
        } else {
            let exported = snapshot(&startup::directory()).and_then(|b| b.serialize()).and_then(|data| Ok(support::atomic_write(&path, &data)?));
            if exported.is_ok() {
                notify(
                    h,
                    "Application settings exported. Screenshots and clipboard history are excluded. Your saved GitHub token stays encrypted for this Windows account.",
                    MB_OK | MB_ICONINFORMATION,
                );
            } else {
                notify(h, "Could not export settings. Check the destination.", MB_OK | MB_ICONERROR);
            }
        }
    }
    panel::modal(h, false);
}
pub fn import(h: HWND) {
    let _apartment = support::Apartment::enter(false);
    panel::modal(h, true);
    if let Some(path) = choose(h, false) {
        match read(&path, MAX_BACKUP).and_then(|v| Backup::parse(&v)) {
            Ok(b) => {
                if notify(h, "Restore all settings from this backup and restart WinUtil? Current settings will be backed up first.", MB_OKCANCEL | MB_ICONQUESTION) == IDOK {
                    PENDING.set(Some(b));
                    panel::restart(h);
                }
            }
            Err(_) => {
                notify(h, "This file is not a complete, supported WinUtil settings backup. No settings were changed.", MB_OK | MB_ICONERROR);
            }
        }
    }
    panel::modal(h, false)
}
fn apply(dir: &Path, next: Backup) -> Result<()> {
    let old = snapshot(dir)?;
    let backup_path = dir.join(format!("settings-before-import-{}.json", unsafe { GetTickCount64() }));
    let backup = old.serialize()?;
    // Only replace the user's preferences after verifying they can be recovered.
    Backup::parse(&backup)?;
    support::atomic_write(&backup_path, &backup)?;
    let hardware = next.files[HARDWARE].as_deref().map(Hardware::parse).transpose()?;
    if next.restore(dir).is_err() {
        let _ = old.restore(dir);
        return Err(Invalid);
    }
    if hardware.is_some_and(|hw| !hw.apply()) {
        notify(
            null_mut(),
            "Application settings were restored. Some hardware settings were unavailable, rejected or reverted. Their saved values remain in hardware-settings.json.",
            MB_OK | MB_ICONINFORMATION,
        );
    }
    Ok(())
}
pub fn apply_pending() -> bool {
    let Some(next) = PENDING.take() else {
        return true;
    };
    let _apartment = support::Apartment::enter(false);
    if apply(&startup::directory(), next).is_ok() {
        return true;
    }
    notify(null_mut(), "Settings import failed. WinUtil keeps backups made before replacing settings in your WinUtil settings folder.", MB_OK | MB_ICONERROR);
    false
}
fn validate(dir: &Path) -> Result<()> {
    let mut b = Backup { startup: true, ..Default::default() };
    for (i, file) in b.files.iter_mut().enumerate() {
        *file = Some(format!("[fixture]\r\nvalue={i}\r\n").into_bytes())
    }
    b.files[HARDWARE] = Some(br#"{"version":1,"fps":[{"name":"test.exe","path":"C:\\Games\\test.exe","cap":144}],"displays":[],"brightness":[]}"#.to_vec());
    b.files[1] = Some(b"\xff\xfeA\0B\0".to_vec());
    let saved = b.serialize()?;
    let mut restored = Backup::parse(&saved)?;
    require(restored == b)?;
    let legacy = json(&saved)?;
    let files = legacy.GetNamedObject(&"files".into())?;
    for key in ["Recording/settings.json", "Recording/seen.json"] {
        files.SetNamedValue(&key.into(), &JsonValue::CreateNullValue()?)?;
    }
    require(Backup::parse(&stringify(&legacy)?)? == b)?;
    restored.restore(dir)?;
    require(Backup::capture(dir, true)? == b)?;
    let invalid = json(&saved)?;
    set_text(&invalid.GetNamedObject(&"files".into())?, "../escape.ini", "YQ==")?;
    require(Backup::parse(&stringify(&invalid)?).is_err())?;
    let bad = json(b.files[HARDWARE].as_deref().ok_or(Invalid)?)?;
    set_number(&bad.GetNamedArray(&"fps".into())?.GetAt(0)?.GetObject()?, "cap", 1024)?;
    require(Hardware::parse(&stringify(&bad)?).is_err())?;
    restored.files[2] = None;
    restored.restore(dir)?;
    require(!dir.join(NAMES[2]).exists())
}
pub fn self_test() -> bool {
    let _apartment = support::Apartment::enter(false);
    let dir = std::env::temp_dir().join(format!("WinUtil-backup-test-{}-{}", std::process::id(), unsafe { GetTickCount64() }));
    if fs::create_dir(&dir).is_err() {
        return false;
    }
    let ok = validate(&dir).is_ok();
    for name in NAMES {
        let _ = fs::remove_file(dir.join(name));
    }
    let _ = fs::remove_dir(dir);
    ok
}
#[test]
fn legacy_backup_round_trip() {
    assert!(self_test())
}
