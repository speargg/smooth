//! Core Audio sessions are enumerated on demand. Only the current target
//! survives a volume step, and only until the idle timer expires.
use super::*;
use std::{
    cell::RefCell,
    collections::{BTreeMap, HashMap},
    ffi::c_void,
    time::Instant,
};
use windows::{
    core::{Interface, Result, PCWSTR},
    Win32::{Media::Audio::*, System::Com::*},
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::*;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
pub(crate) fn label(id: &str) -> &str {
    let name = id.rsplit(['!', '\\', '/']).next().unwrap_or(id);
    if name.len() > 4 && name.as_bytes()[name.len() - 4..].eq_ignore_ascii_case(b".exe") {
        &name[..name.len() - 4]
    } else {
        name
    }
}
unsafe fn processes() -> HashMap<u32, String> {
    let mut names = HashMap::new();
    let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
    if snap != INVALID_HANDLE_VALUE {
        let mut p = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as _, ..Default::default() };
        let mut ok = Process32FirstW(snap, &mut p);
        while ok != 0 {
            let n = p.szExeFile.iter().position(|v| *v == 0).unwrap_or(p.szExeFile.len());
            names.insert(p.th32ProcessID, String::from_utf16_lossy(&p.szExeFile[..n]));
            ok = Process32NextW(snap, &mut p);
        }
        CloseHandle(snap);
    }
    names
}
unsafe fn enumerate(all: bool, mut visit: impl FnMut(&str, u32, IAudioSessionControl)) -> Result<()> {
    let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
    let names = processes();
    let mut scan = |device: IMMDevice| -> Result<()> {
        let manager: IAudioSessionManager2 = device.Activate(CLSCTX_ALL, None)?;
        let sessions = manager.GetSessionEnumerator()?;
        for i in 0..sessions.GetCount()? {
            let Ok(session) = sessions.GetSession(i) else {
                continue;
            };
            if all && !matches!(session.GetState(),Ok(state) if state!=AudioSessionStateExpired) {
                continue;
            }
            if let Ok(pid) = session.cast::<IAudioSessionControl2>().and_then(|v| v.GetProcessId()) {
                if let Some(name) = names.get(&pid).filter(|_| pid != 0) {
                    visit(name, pid, session);
                }
            }
        }
        Ok(())
    };
    if all {
        let endpoints = devices.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        for i in 0..endpoints.GetCount()? {
            if let Ok(d) = endpoints.Item(i) {
                let _ = scan(d);
            }
        }
        Ok(())
    } else {
        scan(devices.GetDefaultAudioEndpoint(eRender, eMultimedia)?)
    }
}

type Item = unsafe extern "C" fn(*mut c_void, *const u16, *const u16);
unsafe fn send_items(items: BTreeMap<String, String>, ctx: *mut c_void, send: Item) {
    let mut items: Vec<_> = items.into_values().collect();
    items.sort_by_cached_key(|s| label(s).to_lowercase());
    for item in items {
        send(ctx, wide(&item).as_ptr(), wide(label(&item)).as_ptr())
    }
}
#[no_mangle]
pub(crate) unsafe extern "C" fn wu_audio_apps(ctx: *mut c_void, send: Item) {
    let mut apps = BTreeMap::new();
    let _ = enumerate(false, |name, _, _| {
        apps.entry(name.to_lowercase()).or_insert_with(|| name.into());
    });
    send_items(apps, ctx, send);
}
#[derive(Default)]
struct Channel {
    name: String,
    pid: u32,
    level: i32,
    muted: bool,
    sessions: Vec<ISimpleAudioVolume>,
}
unsafe fn channels() -> Vec<Channel> {
    let mut channels = BTreeMap::<String, Channel>::new();
    let _ = enumerate(true, |name, pid, s| {
        let Ok(v) = s.cast::<ISimpleAudioVolume>() else {
            return;
        };
        let (Ok(level), Ok(mute)) = (v.GetMasterVolume(), v.GetMute()) else {
            return;
        };
        let ch = channels.entry(name.to_lowercase()).or_insert_with(|| Channel { name: name.into(), pid, muted: true, ..Default::default() });
        ch.level = ch.level.max((level * 100.).round() as i32);
        ch.muted &= mute.as_bool();
        ch.sessions.push(v);
    });
    channels.into_values().collect()
}
#[path = "mixer.rs"]
pub(crate) mod mixer;

struct Cache {
    target: String,
    at: Instant,
    controls: Vec<ISimpleAudioVolume>,
}
thread_local! {static CACHE:RefCell<Option<Cache>>=const{RefCell::new(None)};}
#[no_mangle]
pub(crate) unsafe extern "C" fn wu_audio_release(hwnd: HWND) {
    if !hwnd.is_null() {
        KillTimer(hwnd, 9);
    }
    CACHE.take();
}
fn stepped(value: f32, delta: i32) -> f32 {
    (value + delta as f32 / 100.).clamp(0., 1.)
}
pub(crate) unsafe fn adjust(hwnd: HWND, target: String, delta: i32) -> bool {
    if target.is_empty() || delta == 0 {
        return false;
    }
    let mut cache = CACHE.take().filter(|c| c.target == target && c.at.elapsed().as_millis() < 2000);
    for _ in 0..2 {
        let c = cache.get_or_insert_with(|| {
            let mut controls = vec![];
            let _ = enumerate(false, |name, _, s| {
                if name.to_lowercase() == target {
                    if let Ok(v) = s.cast() {
                        controls.push(v)
                    }
                }
            });
            Cache { target: target.clone(), controls, at: Instant::now() }
        });
        let mut changed = false;
        let mut usable = false;
        for v in &c.controls {
            if let Ok(level) = v.GetMasterVolume() {
                let next = stepped(level, delta);
                if (next - level).abs() < 0.0001 {
                    usable = true
                } else if v.SetMasterVolume(next, null()).is_ok() {
                    changed = true;
                    usable = true
                }
            }
        }
        if usable {
            if !hwnd.is_null() && SetTimer(hwnd, 9, 4000, None) != 0 {
                CACHE.set(cache)
            }
            return changed;
        }
        cache = None;
    }
    false
}
#[no_mangle]
unsafe extern "C" fn wu_audio_step(hwnd: HWND, p: *const u16, delta: i32) -> bool {
    adjust(hwnd, PCWSTR(p).to_string().unwrap_or_default().to_lowercase(), delta)
}

use windows::Media::Control::{GlobalSystemMediaTransportControlsSessionManager as Manager, GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
pub(crate) fn media(key: u16, target: &str, items: &mut BTreeMap<String, String>) -> Result<()> {
    let manager = Manager::RequestAsync()?.join()?;
    let sessions = manager.GetSessions()?;
    let mut chosen = None;
    for i in 0..sessions.Size()? {
        let s = sessions.GetAt(i)?;
        let id = s.SourceAppUserModelId()?.to_string_lossy();
        if key == 0 {
            if !id.is_empty() {
                items.entry(id.to_lowercase()).or_insert(id);
            }
        } else if id.to_lowercase() == target {
            if s.GetPlaybackInfo().and_then(|i| i.PlaybackStatus()) == Ok(Status::Playing) {
                chosen = Some(s);
                break;
            }
            chosen.get_or_insert(s);
        }
    }
    if let Some(s) = chosen {
        match key {
            VK_MEDIA_PREV_TRACK => s.TrySkipPreviousAsync()?,
            VK_MEDIA_PLAY_PAUSE => s.TryTogglePlayPauseAsync()?,
            VK_MEDIA_NEXT_TRACK => s.TrySkipNextAsync()?,
            _ => return Ok(()),
        }
        .join()?;
    }
    Ok(())
}
#[no_mangle]
unsafe extern "C" fn wu_media(
    hwnd: HWND,
    generation: u32,
    key: u32,
    target: *const u16,
    create: unsafe extern "C" fn(u32) -> *mut c_void,
    send: Item,
    finish: unsafe extern "C" fn(HWND, *mut c_void),
) {
    use windows::Win32::System::WinRT::*;
    let target = PCWSTR(target).to_string().unwrap_or_default().to_lowercase();
    if key != 0 && (target.is_empty() || !REDIRECT.contains(&(key as u16))) {
        return;
    }
    let owner = hwnd as usize;
    let _ = std::thread::Builder::new().spawn(move || {
        let mut items = BTreeMap::new();
        if RoInitialize(RO_INIT_MULTITHREADED).is_ok() {
            let _ = media(key as _, &target, &mut items);
            RoUninitialize();
        }
        if key == 0 {
            let result = create(generation);
            if !result.is_null() {
                send_items(items, result, send);
                finish(owner as HWND, result)
            }
        }
    });
}
const REDIRECT: [u16; 3] = [VK_MEDIA_PREV_TRACK, VK_MEDIA_PLAY_PAUSE, VK_MEDIA_NEXT_TRACK];
fn is_media(k: u32) -> bool {
    (173..=179).contains(&k)
}
const BASE: i32 = 0x6a10;
#[repr(C)]
#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Binding {
    pub mods: u32,
    pub key: u32,
}
#[derive(Default)]
struct Hooks {
    capture: HWND,
    capture_hook: HHOOK,
    owner: HWND,
    hook: HHOOK,
    registered: Vec<i32>,
    redirect: bool,
    held: [bool; 3],
    bindings: Vec<Binding>,
}
thread_local! {static HOOKS:RefCell<Hooks>=RefCell::new(Hooks::default());}
#[cfg(test)]
pub(crate) fn test_capture_owner(hwnd: HWND) {
    HOOKS.with_borrow_mut(|hooks| hooks.capture = hwnd);
}
pub(crate) unsafe fn mods() -> u32 {
    [(MOD_CONTROL, VK_CONTROL), (MOD_SHIFT, VK_SHIFT), (MOD_ALT, VK_MENU), (MOD_WIN, VK_LWIN), (MOD_WIN, VK_RWIN)].into_iter().fold(
        0,
        |mask, (m, k)| {
            if GetAsyncKeyState(k as _) < 0 {
                mask | m
            } else {
                mask
            }
        },
    )
}
// Volume commands may come from the keyboard hook, a headset's
// WM_APPCOMMAND or Smooth's own volume handling. All use the same editor.
pub fn capture_volume(key: u16) -> bool {
    matches!(key, VK_VOLUME_UP | VK_VOLUME_DOWN | VK_VOLUME_MUTE) && post_capture(key.into())
}

fn post_capture(key: u32) -> bool {
    let owner = HOOKS.with_borrow(|h| h.capture);
    !owner.is_null() && unsafe { PostMessageW(owner, WM_APP + 20, mods() as _, key as _) != 0 }
}

unsafe extern "system" fn capture(code: i32, msg: usize, data: isize) -> isize {
    if code == 0 && data != 0 && matches!(msg as u32, WM_KEYDOWN | WM_SYSKEYDOWN) {
        let k = (*(data as *const KBDLLHOOKSTRUCT)).vkCode;
        if !matches!(k,16..=18|91|92|160..=165) && post_capture(k) {
            return 1;
        }
    }
    CallNextHookEx(null_mut(), code, msg, data)
}
impl Hooks {
    fn action(&mut self, k: u32, down: bool, mods: u32) -> Option<(u32, usize, isize)> {
        if self.redirect {
            if let Some(i) = REDIRECT.iter().position(|v| u32::from(*v) == k) {
                let send = down && !self.held[i];
                self.held[i] = down;
                return Some((if send { WM_APP + 24 } else { 0 }, k as _, 0));
            }
        }
        if down {
            let i = self.bindings.iter().position(|b| b.key == k && b.mods & 15 == mods)?;
            return Some((WM_APP + 21, i / 2, if i % 2 == 0 { 1 } else { -1 }));
        }
        None
    }
}
unsafe extern "system" fn media_hook(code: i32, msg: usize, data: isize) -> isize {
    if code == 0 && data != 0 {
        let k = (*(data as *const KBDLLHOOKSTRUCT)).vkCode;
        if is_media(k) {
            let down = matches!(msg as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
            if down && post_capture(k) {
                return 1;
            }
            let (owner, event) = HOOKS.with_borrow_mut(|h| (h.owner, h.action(k, down, mods())));
            if let Some((m, w, l)) = event {
                if m != 0 {
                    PostMessageW(owner, m, w, l);
                }
                return 1;
            }
        }
    }
    CallNextHookEx(null_mut(), code, msg, data)
}
#[no_mangle]
pub(crate) unsafe extern "C" fn wu_audio_capture(hwnd: HWND) -> bool {
    HOOKS.with_borrow_mut(|h| {
        if !h.capture_hook.is_null() {
            UnhookWindowsHookEx(h.capture_hook);
        }
        h.capture = hwnd;
        h.capture_hook = if hwnd.is_null() { null_mut() } else { SetWindowsHookExW(WH_KEYBOARD_LL, Some(capture), GetModuleHandleW(null()), 0) };
        if h.capture_hook.is_null() {
            h.capture = null_mut();
        }
        !h.capture_hook.is_null()
    })
}
#[no_mangle]
pub(crate) unsafe extern "C" fn wu_audio_register(hwnd: HWND, bindings: *const Binding, n: usize, redirect: bool) -> bool {
    wu_audio_release(hwnd);
    HOOKS.with_borrow_mut(|h| {
        for id in h.registered.drain(..) {
            UnregisterHotKey(hwnd, id);
        }
        if !h.hook.is_null() {
            UnhookWindowsHookEx(h.hook);
            h.hook = null_mut();
        }
        h.owner = hwnd;
        h.redirect = redirect;
        h.held = [false; 3];
        h.bindings.clear();
        let mut ok = true;
        let mut hook = redirect;
        if n != 0 {
            h.bindings.extend_from_slice(std::slice::from_raw_parts(bindings, n));
        }
        for (i, b) in h.bindings.iter().enumerate() {
            if b.key == 0 {
                continue;
            }
            if is_media(b.key) {
                hook = true;
                continue;
            }
            let id = BASE + i as i32;
            if RegisterHotKey(hwnd, id, b.mods & 15 | MOD_NOREPEAT, b.key) != 0 {
                h.registered.push(id)
            } else {
                ok = false
            }
        }
        if hook {
            h.hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(media_hook), GetModuleHandleW(null()), 0);
            ok &= !h.hook.is_null()
        }
        ok
    })
}
#[no_mangle]
pub(crate) unsafe extern "C" fn wu_audio_probe(hwnd: HWND, m: u32, k: u32) -> bool {
    if hwnd.is_null() || k == 0 {
        return false;
    }
    if is_media(k) {
        return true;
    }
    if RegisterHotKey(hwnd, 0x69f0, m & 15 | MOD_NOREPEAT, k) == 0 {
        return false;
    }
    UnregisterHotKey(hwnd, 0x69f0);
    true
}
#[test]
fn media_repeat_and_profiles() {
    let mut h = Hooks { redirect: true, bindings: vec![Binding { key: 0, mods: 0 }, Binding { key: 174, mods: 2 }], ..Default::default() };
    assert_eq!(h.action(179, true, 0), Some((WM_APP + 24, 179, 0)));
    assert_eq!(h.action(179, true, 0).unwrap().0, 0);
    assert_eq!(h.action(179, false, 0).unwrap().0, 0);
    assert_eq!(h.action(179, true, 0).unwrap().0, WM_APP + 24);
    assert_eq!(h.action(174, true, 2), Some((WM_APP + 21, 0, -1)));
    assert_eq!(h.action(174, true, 0), None);
    assert_eq!(label("pkg!Music.EXE"), "Music");
    assert_eq!(stepped(0.98, 5), 1.);
    assert_eq!(stepped(0.01, -5), 0.);
}

pub(crate) fn format_key(m: u32, k: u32) -> String {
    if k == 0 {
        return "Not set".into();
    }
    let mut parts = vec![];
    for (flag, text) in [(MOD_CONTROL, "Ctrl"), (MOD_ALT, "Alt"), (MOD_SHIFT, "Shift"), (MOD_WIN, "Win")] {
        if m & flag != 0 {
            parts.push(text.to_string())
        }
    }
    let name = match k {
        48..=57 | 65..=90 => (k as u8 as char).to_string(),
        112..=135 => format!("F{}", k - 111),
        173..=179 => ["Volume Mute", "Volume Down", "Volume Up", "Media Next", "Media Previous", "Media Stop", "Play / Pause"][(k - 173) as usize].into(),
        32..=40 => ["Space", "Page Up", "Page Down", "End", "Home", "Left", "Up", "Right", "Down"][(k - 32) as usize].into(),
        8 => "Backspace".into(),
        9 => "Tab".into(),
        13 => "Enter".into(),
        45 => "Insert".into(),
        46 => "Delete".into(),
        _ => unsafe {
            let mut b = [0; 80];
            let n = GetKeyNameTextW((MapVirtualKeyW(k, MAPVK_VK_TO_VSC) << 16) as _, b.as_mut_ptr(), 80);
            if n > 0 {
                String::from_utf16_lossy(&b[..n as usize])
            } else {
                format!("Key {k}")
            }
        },
    };
    parts.push(name);
    parts.join(" + ")
}
#[no_mangle]
unsafe extern "C" fn wu_audio_name(p: *const u16, m: u32, k: u32, ctx: *mut c_void, set: unsafe extern "C" fn(*mut c_void, *const u16)) {
    let text = if p.is_null() { format_key(m, k) } else { label(&PCWSTR(p).to_string().unwrap_or_default()).to_string() };
    set(ctx, wide(&text).as_ptr())
}
#[no_mangle]
unsafe extern "C" fn wu_audio_hotkey(id: usize, direction: isize, regular: bool, n: usize, apply: unsafe extern "C" fn(usize, bool)) -> bool {
    let (i, up) = if regular {
        let Some(offset) = id.checked_sub(BASE as usize) else {
            return false;
        };
        (offset / 2, offset % 2 == 0)
    } else {
        (id, direction >= 0)
    };
    if i >= n {
        return false;
    }
    apply(i, up);
    true
}
