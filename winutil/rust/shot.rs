//! Native screenshot capture. All UI state is confined to the flyout thread.
//! The only persistent resources are the two global hotkeys and preferences.
use super::*;
use std::{
    cell::RefCell,
    ffi::{c_void, OsString},
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
};
use windows_sys::Win32::{
    Graphics::Dwm::DwmFlush,
    System::{Com::CoTaskMemFree, Registry::*, WindowsProgramming::*},
    UI::{Input::KeyboardAndMouse::*, Shell::*},
};
#[path = "shot_image.rs"]
mod image;
#[path = "shot_region.rs"]
mod region;
#[path = "shot_share.rs"]
mod share;
use image::Surface;
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn path_wide(p: &Path) -> Vec<u16> {
    p.as_os_str().encode_wide().chain([0]).collect()
}
fn path_from(buf: &[u16]) -> PathBuf {
    OsString::from_wide(&buf[..buf.iter().position(|v| *v == 0).unwrap_or(buf.len())]).into()
}
fn width(r: RECT) -> i32 {
    r.right - r.left
}
const APP_ID: &str = "speargg.WinUtil";
pub(crate) const REGION: usize = 0x7200;
pub(crate) const FULL: usize = REGION + 1;
pub(crate) const COPY: usize = REGION + 2;
pub(crate) const SAVE: usize = REGION + 3;
pub(crate) const UPLOAD: usize = REGION + 4;
pub(crate) const UPLOAD_RESULT: u32 = WM_APP + 82;
pub(crate) const HOTKEY_CAPTURED: u32 = WM_APP + 83;
pub(crate) const COPY_ACTION: u32 = WM_APP + 184;
pub(crate) const COPY_EXPIRY: usize = 0x712b;
pub(crate) const COPY_BANNER: usize = 0x712d;
// The bundled public upload clients and their availability are documented in README.
const CLIENTS: [&str; 3] = ["546c25a59c58ad7", "34b90e75ab1c04b", "9f3460e67f308f6"];
const SECTION: *const u16 = w!("Screenshot");
#[derive(Clone, Copy, PartialEq, Eq)]
struct Key {
    mods: u32,
    key: u32,
}
struct Config {
    file: PathBuf,
    folder: PathBuf,
    jpeg: bool,
    client: String,
    option: usize,
    bindings: [Key; 5],
}
impl Default for Config {
    fn default() -> Self {
        let bindings = [(MOD_CONTROL, b'K'), (MOD_CONTROL | MOD_SHIFT, b'K'), (MOD_CONTROL, b'C'), (MOD_CONTROL, b'S'), (MOD_CONTROL, b'U')].map(|(mods, key)| Key { mods, key: key.into() });
        Self { file: PathBuf::new(), folder: PathBuf::new(), jpeg: false, client: String::new(), option: 0, bindings }
    }
}
impl Config {
    unsafe fn defaults(file: PathBuf) -> Self {
        let mut path = null_mut();
        let folder = if SHGetKnownFolderPath(&FOLDERID_Pictures, 0, null_mut(), &mut path) >= 0 && !path.is_null() {
            let value = path_from(windows::core::PCWSTR(path).as_wide());
            CoTaskMemFree(path.cast());
            value
        } else {
            file.parent().unwrap_or_else(|| Path::new(".")).to_path_buf()
        };
        Self { file, folder: folder.join("Screenshots"), ..Default::default() }
    }
    fn active_client(&self) -> &str {
        CLIENTS.get(self.option).copied().unwrap_or(&self.client)
    }
    unsafe fn load(file: PathBuf) -> Self {
        let mut s = Self::defaults(file);
        let path = path_wide(&s.file);
        let read = |k: &str| {
            let mut data = [0; 256];
            let n = GetPrivateProfileStringW(SECTION, wide(k).as_ptr(), w!(""), data.as_mut_ptr(), 256, path.as_ptr());
            String::from_utf16_lossy(&data[..n as usize])
        };
        let number = |k: &str, d: u32| GetPrivateProfileIntW(SECTION, wide(k).as_ptr(), d as i32, path.as_ptr()) as u32;
        s.jpeg = read("Format").eq_ignore_ascii_case("JPG");
        s.client = read("ImgurClientId");
        let fallback = if s.client.is_empty() { 0 } else { 3 };
        s.option = match number("ImgurClientOption", fallback) {
            x @ 0..=3 => x,
            _ => fallback,
        } as usize;
        let mut folder = vec![0; 32768];
        if GetPrivateProfileStringW(SECTION, w!("SaveFolder"), w!(""), folder.as_mut_ptr(), folder.len() as _, path.as_ptr()) > 0 {
            s.folder = path_from(&folder)
        }
        for (i, binding) in s.bindings.iter_mut().enumerate() {
            let mods = number(&format!("Hotkey{i}Mods"), binding.mods);
            let key = number(&format!("Hotkey{i}Key"), binding.key);
            if (1..=255).contains(&key) && mods <= 15 {
                *binding = Key { mods, key }
            }
        }
        s
    }
    unsafe fn save(&self) {
        if self.file.as_os_str().is_empty() {
            return;
        }
        let path = path_wide(&self.file);
        let put = |k: &str, v: &str| {
            WritePrivateProfileStringW(SECTION, wide(k).as_ptr(), wide(v).as_ptr(), path.as_ptr());
        };
        put("Format", if self.jpeg { "JPG" } else { "PNG" });
        put("ImgurClientId", &self.client);
        put("ImgurClientOption", &self.option.to_string());
        WritePrivateProfileStringW(SECTION, w!("SaveFolder"), path_wide(&self.folder).as_ptr(), path.as_ptr());
        for (i, v) in self.bindings.iter().enumerate() {
            put(&format!("Hotkey{i}Mods"), &v.mods.to_string());
            put(&format!("Hotkey{i}Key"), &v.key.to_string())
        }
        WritePrivateProfileStringW(null(), null(), null(), path.as_ptr());
    }
}

use crate::panel::notice;
use std::sync::mpsc::{channel, Receiver, Sender};
type UploadResult = Result<String, String>;
struct State {
    hwnd: HWND,
    cfg: Config,
    region: Option<region::Selection>,
    edit: HWND,
    edit_row: RECT,
    capturing: Option<usize>,
    registered: [bool; 5],
    hook: HHOOK,
    status: String,
    copy: share::CopyToast,
    uploads: (Sender<UploadResult>, Receiver<UploadResult>),
}
impl Default for State {
    fn default() -> Self {
        Self {
            hwnd: null_mut(),
            cfg: Config::default(),
            region: None,
            edit: null_mut(),
            edit_row: RECT::default(),
            capturing: None,
            registered: [false; 5],
            hook: null_mut(),
            status: String::new(),
            copy: share::CopyToast::default(),
            uploads: channel(),
        }
    }
}
thread_local! {static STATE:RefCell<State>=RefCell::new(State::default());}
fn with_state<T>(f: impl FnOnce(&mut State) -> T) -> Option<T> {
    STATE.with(|cell| cell.try_borrow_mut().ok().map(|mut s| f(&mut s)))
}
fn modifier(k: u32) -> bool {
    matches!(k,16..=18|91|92|160..=165)
}
unsafe extern "system" fn capture_hook(code: i32, msg: usize, data: isize) -> isize {
    if code == 0 && data != 0 && matches!(msg as u32, WM_KEYDOWN | WM_SYSKEYDOWN) {
        let key = (*(data as *const KBDLLHOOKSTRUCT)).vkCode;
        if !modifier(key) && capture_media_hotkey(key) {
            return 1;
        }
    }
    CallNextHookEx(null_mut(), code, msg, data)
}
pub fn capture_media_hotkey(key: u32) -> bool {
    with_state(|s| s.capturing.is_some() && unsafe { PostMessageW(s.hwnd, HOTKEY_CAPTURED, crate::audio::mods() as _, key as _) != 0 }).unwrap_or(false)
}
impl State {
    unsafe fn unregister(&mut self, range: std::ops::Range<usize>) {
        for i in range {
            if self.registered[i] {
                UnregisterHotKey(self.hwnd, (REGION + i) as _);
                self.registered[i] = false
            }
        }
    }
    unsafe fn register(&mut self, range: std::ops::Range<usize>) -> bool {
        let mut ok = true;
        for i in range {
            let b = self.cfg.bindings[i];
            if !self.registered[i] {
                self.registered[i] = RegisterHotKey(self.hwnd, (REGION + i) as _, b.mods | MOD_NOREPEAT, b.key) != 0
            }
            ok &= self.registered[i];
        }
        ok
    }
    unsafe fn global(&mut self) -> bool {
        if self.hwnd.is_null() {
            return false;
        }
        if !self.register(0..2) {
            self.unregister(0..2);
            return false;
        }
        true
    }
    unsafe fn stop_hook(&mut self) {
        if !self.hook.is_null() {
            UnhookWindowsHookEx(std::mem::take(&mut self.hook));
        }
        self.capturing = None
    }
    unsafe fn cancel(&mut self) {
        if self.capturing.is_some() {
            self.stop_hook();
            if !self.global() {
                self.status = "Cannot restore one of the global shortcuts".into()
            }
        }
    }
    unsafe fn begin_binding(&mut self, i: usize) {
        self.finish_edit(true);
        self.stop_hook();
        self.unregister(0..2);
        self.capturing = Some(i);
        self.status.clear();
        self.hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(capture_hook), GetModuleHandleW(null()), 0);
        if self.hook.is_null() {
            self.cancel();
            self.status = "Cannot capture keyboard input".into()
        }
    }
    unsafe fn bind(&mut self, mods: u32, key: u32) {
        let Some(i) = self.capturing else { return };
        self.stop_hook();
        if key == VK_ESCAPE as u32 || !(1..255).contains(&key) || modifier(key) {
            self.status = if key == VK_ESCAPE as u32 { "Shortcut unchanged" } else { "Key not recognized by Windows" }.into();
            self.global();
            return;
        }
        let next = Key { mods: mods & 15, key };
        let duplicate = self.cfg.bindings.iter().enumerate().any(|(index, b)| index != i && *b == next);
        let old = std::mem::replace(&mut self.cfg.bindings[i], next);
        let mut available = !duplicate;
        if available && i >= 2 {
            available = RegisterHotKey(self.hwnd, 0x72f0, next.mods | MOD_NOREPEAT, key) != 0;
            if available {
                UnregisterHotKey(self.hwnd, 0x72f0);
            }
        }
        if available && self.global() {
            self.cfg.save();
            self.status = "Shortcut saved".into();
        } else {
            self.cfg.bindings[i] = old;
            self.global();
            self.status = if duplicate { "Already assigned to another Screenshot action" } else { "Shortcut unavailable. Choose another key." }.into()
        }
    }
    unsafe fn finish_edit(&mut self, commit: bool) {
        let edit = std::mem::take(&mut self.edit);
        if edit.is_null() {
            return;
        }
        if commit {
            let mut value = [0; 256];
            let n = GetWindowTextW(edit, value.as_mut_ptr(), 256);
            let next = String::from_utf16_lossy(&value[..n as usize]);
            if next.bytes().all(|v| v.is_ascii_alphanumeric()) {
                self.cfg.client = next;
                self.cfg.save();
                self.status = "Imgur Client-ID saved".into()
            } else {
                self.status = "Client-ID accepts only letters and digits".into()
            }
        }
        DestroyWindow(edit);
    }
    unsafe fn start_edit(&mut self) {
        if self.cfg.option != 3 {
            return;
        }
        self.cancel();
        if !self.edit.is_null() {
            return;
        }
        let dpi = crate::render::settings_dpi(self.hwnd) as i32;
        let px = |v: i32| (v * dpi + 48) / 96;
        let r = self.edit_row;
        self.edit = CreateWindowExW(
            WS_EX_CLIENTEDGE,
            w!("EDIT"),
            wide(&self.cfg.client).as_ptr(),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | ES_AUTOHSCROLL as u32,
            px(r.left + 116),
            px(r.top + 5),
            px(width(r) - 120),
            px(30),
            self.hwnd,
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        if !self.edit.is_null() {
            SendMessageW(self.edit, 0xc5, 200, 0);
            SendMessageW(self.edit, WM_SETFONT, GetStockObject(DEFAULT_GUI_FONT) as _, 1);
            SendMessageW(self.edit, 0xb1, 0, -1);
        }
    }
    unsafe fn close_region(&mut self) {
        if let Some(region) = self.region.take() {
            self.unregister(2..5);
            DestroyWindow(region.hwnd);
        }
    }
    unsafe fn finish(&mut self, action: usize) {
        let Some(region) = self.region.as_ref() else {
            return;
        };
        if !region.ready() {
            if action == COPY {
                if let Some(color) = region.color() {
                    self.close_region();
                    if !image::copy_text(self.hwnd, &color) {
                        notice(self.hwnd, "Screenshot", "Clipboard is busy", NIIF_ERROR)
                    }
                }
            }
            return;
        }
        let Some(surface) = region.crop() else {
            return notice(self.hwnd, "Screenshot", "Cannot copy this region", NIIF_ERROR);
        };
        self.close_region();
        if action == SAVE {
            let file = image::save(&self.cfg.folder, self.cfg.jpeg, surface.encode(self.cfg.jpeg).as_deref());
            match file {
                Ok(path) => notice(self.hwnd, "Screenshot saved", &path.to_string_lossy(), NIIF_INFO),
                Err(e) => notice(self.hwnd, "Screenshot", e, NIIF_ERROR),
            }
            return;
        }
        if action == UPLOAD {
            if self.cfg.active_client().is_empty() {
                return notice(self.hwnd, "Screenshot", "Add an Imgur Client-ID in Screenshot settings.", NIIF_ERROR);
            }
            let data = surface.encode(self.cfg.jpeg).unwrap_or_default();
            share::start(self, data, false)
        } else {
            let png = surface.encode(false);
            if surface.copy(self.hwnd, png.as_deref()) {
                self.copy.show(self.hwnd, png.unwrap_or_default())
            } else {
                notice(self.hwnd, "Screenshot", "Clipboard is busy", NIIF_ERROR)
            }
        }
    }
    unsafe fn start(&mut self, region: bool) {
        if self.region.is_some() {
            return;
        }
        self.finish_edit(true);
        self.cancel();
        crate::panel::hide(self.hwnd);
        DwmFlush();
        let Some((origin, mut image)) = Surface::freeze() else {
            notice(self.hwnd, "Screenshot", "Cannot capture desktop", NIIF_ERROR);
            return;
        };
        if !region {
            image.opaque();
            let png = image.encode(false);
            let saved = if self.cfg.jpeg { image::save(&self.cfg.folder, true, image.encode(true).as_deref()) } else { image::save(&self.cfg.folder, false, png.as_deref()) };
            let copied = image.copy(self.hwnd, png.as_deref());
            match (saved, copied) {
                (Ok(_), true) => notice(self.hwnd, "Screenshot saved", "Copied to clipboard", NIIF_INFO),
                (Ok(_), false) => notice(self.hwnd, "Screenshot", "Saved to disk, but clipboard is busy", NIIF_ERROR),
                (Err(_), true) => notice(self.hwnd, "Screenshot", "Copied, but could not save to disk", NIIF_ERROR),
                (Err(e), false) => notice(self.hwnd, "Screenshot", e, NIIF_ERROR),
            }
            return;
        }
        self.region = region::Selection::start(self.hwnd, origin, image);
        if let Some(s) = &self.region {
            if !s.waiting {
                self.register(2..5);
            }
        } else {
            notice(self.hwnd, "Screenshot", "Cannot start region selection", NIIF_ERROR);
        }
    }
}
pub(crate) fn editing() -> bool {
    with_state(|s| !s.edit.is_null()).unwrap_or_default()
}
pub fn initialize(h: HWND, settings_ini: &Path) {
    unsafe {
        SetCurrentProcessExplicitAppUserModelID(w!("speargg.WinUtil"));
        RegSetKeyValueW(HKEY_CURRENT_USER, w!(r"Software\Classes\AppUserModelId\speargg.WinUtil"), w!("DisplayName"), REG_SZ, w!("WinUtil").cast(), 16);
        with_state(|s| {
            s.hwnd = h;
            s.cfg = Config::load(settings_ini.with_file_name("screenshot.ini"));
            if !s.global() {
                notice(h, "Screenshot", "Screenshot hotkey is already assigned elsewhere", NIIF_WARNING)
            }
        });
    }
}
pub fn shutdown() {
    with_state(|s| unsafe {
        s.close_region();
        s.copy.clear(s.hwnd);
        s.stop_hook();
        s.finish_edit(true);
        s.unregister(0..2);
        *s = State::default();
    });
}
pub fn reset_preferences() {
    with_state(|s| unsafe {
        s.stop_hook();
        s.finish_edit(false);
        s.unregister(0..2);
        s.cfg = Config::defaults(s.cfg.file.clone());
        s.cfg.save();
        s.global();
        s.status.clear();
    });
}
pub fn clipboard_test() -> i32 {
    unsafe { image::clipboard_test() }
}
pub fn render_selection_preview() -> bool {
    unsafe { region::preview().is_some() }
}

unsafe fn check(dir: &Path) -> Option<()> {
    let path = dir.join("settings.ini");
    let edit = |name: &str, value: &str| WritePrivateProfileStringW(SECTION, wide(name).as_ptr(), wide(value).as_ptr(), path_wide(&path).as_ptr());
    let mut cfg = Config::load(path.clone());
    if cfg.option != 0 || cfg.active_client() != CLIENTS[0] {
        return None;
    }
    edit("ImgurClientId", "legacy123");
    cfg = Config::load(path.clone());
    if cfg.option != 3 || cfg.active_client() != "legacy123" {
        return None;
    }
    for (i, key) in CLIENTS.iter().copied().chain(["legacy123"]).enumerate() {
        cfg.option = i;
        cfg.save();
        let loaded = Config::load(path.clone());
        if loaded.option != i || loaded.active_client() != key || loaded.client != "legacy123" || cfg.bindings != loaded.bindings {
            return None;
        }
    }
    edit("ImgurClientOption", "99");
    if Config::load(path.clone()).option != 3 {
        return None;
    }
    edit("ImgurClientId", "");
    if Config::load(path).option != 0 {
        return None;
    }
    let mut img = Surface::new(64, 64)?;
    for (i, p) in img.pixels().iter_mut().enumerate() {
        let x = (i % 64) as u32;
        let y = (i / 64) as u32;
        *p = 0xff000000 | (x << 18) | (y << 10) | (x ^ y)
    }
    let png = img.encode(false)?;
    let jpg = img.encode(true)?;
    if png.len() < 32 || jpg.len() < 32 || !png.starts_with(b"\x89PNG") || !jpg.starts_with(&[255, 216]) || !jpg.ends_with(&[255, 217]) || !image::jpeg_from_png(&png)?.starts_with(&[255, 216]) {
        return None;
    }
    if image::next_name(dir, false) != dir.join("Screenshot_1.png") {
        return None;
    }
    image::save(dir, false, Some(&png)).ok()?;
    if image::next_name(dir, false) != dir.join("Screenshot_2.png") || image::next_name(dir, true) != dir.join("Screenshot_2.jpg") {
        return None;
    }
    if image::save(dir, true, Some(&jpg)).ok()? != dir.join("Screenshot_2.jpg") || image::next_name(dir, true) != dir.join("Screenshot_3.jpg") {
        return None;
    }
    region::self_test()
}
pub fn self_test() -> bool {
    use windows_sys::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
    let dir = std::env::temp_dir().join(format!("WinUtil-shot-{}-{nonce}", std::process::id()));
    if std::fs::create_dir(&dir).is_err() {
        return false;
    }
    let ok = unsafe {
        let com = CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
        let ok = check(&dir).is_some();
        if com >= 0 {
            CoUninitialize()
        }
        ok
    };
    for f in ["settings.ini", "Screenshot_1.png", "Screenshot_2.jpg"] {
        let _ = std::fs::remove_file(dir.join(f));
    }
    let _ = std::fs::remove_dir(dir);
    ok
}
#[test]
fn screenshot_protocol() {
    assert!(self_test());
    assert_eq!(clipboard_test(), 0);
}

pub(crate) struct View {
    pub keys: [String; 5],
    pub capturing: Option<usize>,
    pub jpeg: bool,
    pub folder: String,
    pub client: String,
    pub option: usize,
    pub status: String,
}
pub(crate) fn view() -> Option<View> {
    with_state(|s| View {
        keys: std::array::from_fn(|i| {
            if s.capturing == Some(i) {
                "Press a key…".into()
            } else {
                let b = s.cfg.bindings[i];
                crate::audio::format_key(b.mods, b.key)
            }
        }),
        capturing: s.capturing,
        jpeg: s.cfg.jpeg,
        folder: s.cfg.folder.file_name().unwrap_or_else(|| s.cfg.folder.as_os_str()).to_string_lossy().into_owned(),
        client: if s.edit.is_null() {
            s.cfg.client.clone()
        } else {
            let mut value = [0; 256];
            let n = unsafe { GetWindowTextW(s.edit, value.as_mut_ptr(), 256) };
            format!("{}▏", String::from_utf16_lossy(&value[..n as usize]))
        },
        option: s.cfg.option,
        status: s.status.clone(),
    })
}
pub(crate) fn fixture(index: usize) {
    with_state(|s| {
        s.cfg = Config { option: index, folder: "Screenshots".into(), ..Default::default() };
        s.status.clear()
    });
}
pub(crate) fn close_page() {
    with_state(|s| unsafe {
        s.cancel();
        s.finish_edit(true)
    });
}
pub(crate) fn back() -> bool {
    with_state(|s| unsafe {
        let active = s.capturing.is_some() || !s.edit.is_null();
        s.cancel();
        s.finish_edit(false);
        active
    })
    .unwrap_or(false)
}
unsafe extern "system" fn folder_callback(h: HWND, event: u32, _: isize, initial: isize) -> i32 {
    if event == BFFM_INITIALIZED && initial != 0 {
        SendMessageW(h, BFFM_SETSELECTIONW, 1, initial);
    }
    0
}
unsafe fn choose(h: HWND) {
    let Some(name) = with_state(|s| path_wide(&s.cfg.folder)) else {
        return;
    };
    let info = BROWSEINFOW {
        hwndOwner: h,
        lpszTitle: w!("Choose a folder for screenshots"),
        ulFlags: BIF_NEWDIALOGSTYLE | BIF_RETURNONLYFSDIRS,
        lpfn: Some(folder_callback),
        lParam: name.as_ptr() as isize,
        ..Default::default()
    };
    crate::panel::modal(h, true);
    let folder = SHBrowseForFolderW(&info);
    crate::panel::modal(h, false);
    if !folder.is_null() {
        let mut buf = [0; 260];
        if SHGetPathFromIDListW(folder, buf.as_mut_ptr()) != 0 && buf[0] != 0 {
            with_state(|s| {
                s.cfg.folder = path_from(&buf);
                s.cfg.save()
            });
        }
        CoTaskMemFree(folder.cast());
    }
}
pub(crate) fn click(h: HWND, id: i32, row: RECT) {
    close_page();
    if id == 7 {
        unsafe { choose(h) }
        return;
    }
    if id == 13 || id == 14 {
        crate::panel::hide(h);
    }
    with_state(|s| unsafe {
        match id {
            1..=5 => s.begin_binding((id - 1) as _),
            6 => {
                s.cfg.jpeg ^= true;
                s.cfg.save()
            }
            8..=11 => {
                s.cfg.option = (id - 8) as usize;
                s.cfg.save()
            }
            12 => {
                s.edit_row = row;
                s.start_edit()
            }
            13 | 14 => s.start(id == 13),
            _ => {}
        }
    });
}
pub(crate) fn message(h: HWND, msg: u32, key: usize, data: isize, active: bool) -> bool {
    if msg == WM_APPCOMMAND {
        let command = (data >> 16) & 0xfff;
        return (8..=14).contains(&command) && capture_media_hotkey(command as u32 + 165);
    }
    if msg == WM_HOTKEY && (REGION..=UPLOAD).contains(&key) {
        if key == REGION || key == FULL {
            with_state(|s| unsafe { s.start(key == REGION) });
        } else {
            with_state(|s| unsafe { s.finish(key) });
        }
        return true;
    }
    if !matches!(msg, COPY_ACTION | UPLOAD_RESULT | HOTKEY_CAPTURED | WM_TIMER | WM_CHAR | WM_MOUSEWHEEL | WM_LBUTTONDOWN | WM_KEYDOWN) {
        return false;
    }
    with_state(|s| unsafe {
        match msg {
            COPY_ACTION => share::CopyToast::action(s, key, data),
            UPLOAD_RESULT => {
                while let Ok(result) = s.uploads.1.try_recv() {
                    match result {
                        Ok(link) if image::copy_text(h, &link) => notice(h, "Imgur upload complete", "Image link copied to clipboard", NIIF_INFO),
                        Ok(_) => notice(h, "Imgur upload complete", "Cannot copy link while clipboard is busy", NIIF_ERROR),
                        Err(e) => notice(h, "Imgur upload failed", &e, NIIF_ERROR),
                    }
                }
            }
            HOTKEY_CAPTURED => {
                s.bind(key as u32, data as u32);
                crate::panel::refresh(h, false)
            }
            WM_TIMER if matches!(key, COPY_EXPIRY | COPY_BANNER) => s.copy.timer(h, key),
            WM_CHAR | WM_KEYDOWN if active && !s.edit.is_null() => {
                match (msg, key as u16) {
                    (WM_KEYDOWN, VK_ESCAPE | VK_RETURN | VK_TAB) => s.finish_edit(key as u16 != VK_ESCAPE),
                    (WM_KEYDOWN, VK_V) if GetKeyState(VK_CONTROL as _) < 0 => {
                        SendMessageW(s.edit, WM_PASTE, 0, 0);
                    }
                    (WM_KEYDOWN, VK_A) if GetKeyState(VK_CONTROL as _) < 0 => {
                        SendMessageW(s.edit, 0xb1, 0, -1);
                    }
                    (WM_KEYDOWN, VK_DELETE) | (WM_CHAR, _) => {
                        SendMessageW(s.edit, msg, key, data);
                    }
                    _ => {}
                }
                crate::panel::refresh(h, false)
            }
            WM_KEYDOWN if active && s.capturing.is_some() => {
                if key as u16 == VK_ESCAPE {
                    s.cancel();
                    crate::panel::refresh(h, false)
                }
            }
            WM_MOUSEWHEEL | WM_LBUTTONDOWN if active && !s.edit.is_null() => {
                s.finish_edit(true);
                crate::panel::refresh(h, false);
                return false;
            }
            _ => return false,
        }
        true
    })
    .unwrap_or(false)
}
