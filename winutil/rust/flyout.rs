//! Embedded WinUtil panel. Keep window resources and input state on the UI thread.
use super::*;
use crate::{
    audio::{mixer::*, Binding},
    devices::battery::{self, Device},
    geometry::mouse::ui::*,
    panel::{self, fill, inside, text, Panel, Style},
    render::{modules::*, *},
    settings::Settings,
    shortcut::Chord,
};
use std::{
    cell::{Cell, RefCell},
    ffi::c_void,
    path::PathBuf,
    sync::Mutex,
};
use windows_sys::Win32::{
    System::WindowsProgramming::*,
    UI::{HiDpi::*, Input::KeyboardAndMouse::*, Shell::*},
};
#[path = "actions.rs"]
mod actions;
#[path = "clipboard.rs"]
mod clipboard;
#[path = "pages.rs"]
mod pages;
#[path = "video.rs"]
pub(crate) mod video;
const HOME: i32 = 0;
const DEVICES: i32 = 1;
const DISPLAY: i32 = 2;
const AUDIO: i32 = 3;
const LIGHT: i32 = 4;
pub(crate) const APPS: i32 = 5;
const SHOT: i32 = 6;
const MOUSE: i32 = 12;
const MIXER: i32 = 13;
const VIDEO: i32 = 15;
const CLIP: i32 = 14;
pub const MODULES: i32 = 22;
const RESET: i32 = 24;
const AUDIO_LIST: i32 = 25;
const MEDIA_LIST: i32 = 26;
const BRIGHT_READY: u32 = WM_APP + 215;
const POWER_READY: u32 = WM_APP + 216;
const MEDIA_READY: u32 = WM_APP + 217;
const OVER: i32 = 10000;
pub const BACK: i32 = OVER + 1;
pub const POWER: i32 = OVER + 2;
const MIX: i32 = 20000;
const NIL: POINT = POINT { x: -999, y: -999 };
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn read(p: *const u16) -> String {
    unsafe { windows::core::PCWSTR(p).to_string().unwrap_or_default() }
}
pub fn file() -> PathBuf {
    startup::directory().join("settings.ini")
}
#[derive(Default, Clone)]
struct Volume {
    name: String,
    up: Binding,
    down: Binding,
    step: i32,
}
#[derive(Default)]
struct Extra {
    monitors: Vec<String>,
    strings: [String; 5],
    profiles: Vec<Volume>,
}
#[derive(Default)]
struct Bright {
    device: String,
    label: String,
    value: i32,
}
#[derive(Default)]
struct Shell {
    h: HWND,
    hid: *mut c_void,
    visible: bool,
    prefs: Settings,
    clipboard: clipboard::Page,
    ini: Vec<u16>,
    extra: Extra,
    modules: [Module; MODULE_COUNT],
    power: bool,
    page: i32,
    body: Panel,
    clip: RECT,
    scroll: i32,
    requested: Option<i32>,
    max_scroll: i32,
    focus: i32,
    hover: POINT,
    drag: i32,
    move_mod: Option<Drag>,
    height: i32,
    scale: u32,
    mix: Vec<Row>,
    mod_hits: Vec<Hit>,
    devices: Vec<Device>,
    levels: RefCell<HashMap<String, i32>>,
    device_menu: Option<usize>,
    icons: Vec<usize>,
    brightness: Vec<Bright>,
    fetching: bool,
    generation: u32,
    power_busy: bool,
    volume: Volume,
    edit: i32,
    input: String,
    audio_status: String,
    apps: Vec<(String, String)>,
    media_request: u32,
    media_loading: bool,
    preview: bool,
    closing: bool,
    keyboard: bool,
    dirty: bool,
}
thread_local! {
 static UI:RefCell<Shell>=RefCell::new(Shell::default());
 static LOAD:RefCell<Extra>=RefCell::new(Extra::default());
 static OWNER:Cell<HWND>=const{Cell::new(null_mut())};
}
fn with<R>(f: impl FnOnce(&mut Shell) -> R) -> Option<R> {
    UI.with(|v| v.try_borrow_mut().ok().map(|mut s| f(&mut s)))
}
pub fn notice(h: HWND, title: &str, text: &str, flags: u32) {
    let _ = (h, flags);
    app::send(Event::Notice(title.into(), text.into()))
}
pub unsafe fn open_clipboard() {
    if !OWNER.get().is_null() {
        PostMessageW(OWNER.get(), history::OPEN, 0, 0);
    }
}
pub fn start() {
    with(|s| unsafe {
        devices::demand(2, s.prefs.notify_battery_low || s.prefs.notify_battery_full);
        battery::wu_devices_start(s.h, s.ini.as_ptr())
    });
}
extern "C" fn receive(id: u32, v: *const u16, um: u32, uk: u32, dm: u32, dk: u32, step: i32) {
    LOAD.with_borrow_mut(|extra| match id {
        0 => extra.profiles.push(Volume { name: read(v), up: Binding { mods: um, key: uk }, down: Binding { mods: dm, key: dk }, step }),
        1 => extra.monitors.push(read(v)),
        2..=6 => extra.strings[id as usize - 2] = read(v),
        _ => {}
    })
}
fn icon_key(id: &str) -> Vec<u16> {
    wide(&id.encode_utf16().fold(14695981039346656037u64, |h, v| (h ^ v as u64).wrapping_mul(1099511628211)).to_string())
}
impl Shell {
    fn changed(&mut self) {
        devices::demand(2, self.prefs.notify_battery_low || self.prefs.notify_battery_full);
        if !self.preview {
            self.dirty = true;
            unsafe {
                SetTimer(self.h, 6, 350, None);
            }
        }
    }
    unsafe fn save(&mut self) {
        if self.ini.is_empty() || self.preview {
            return;
        }
        KillTimer(self.h, 6);
        self.dirty = false;
        let file = self.ini.as_ptr();
        wu_modules(&mut self.modules, file, &mut self.power, true);
        let strings = self.extra.strings.each_ref().map(|s| wide(s));
        let monitors: Vec<_> = self.extra.monitors.iter().map(|s| wide(s)).collect();
        let ptrs: Vec<_> = monitors.iter().map(|v| v.as_ptr()).collect();
        let names: Vec<_> = self.extra.profiles.iter().map(|p| wide(&p.name)).collect();
        let profiles: Vec<_> = self
            .extra
            .profiles
            .iter()
            .zip(&names)
            .map(|(p, name)| settings::Volume { name: name.as_ptr(), up_mod: p.up.mods, up: p.up.key, down_mod: p.down.mods, down: p.down.key, step: p.step })
            .collect();
        settings::wu_save(file, &self.prefs, &strings.each_ref().map(|s| s.as_ptr()), ptrs.as_ptr(), ptrs.len(), profiles.as_ptr(), profiles.len())
    }
    unsafe fn load(&mut self) {
        self.ini = wide(&file().to_string_lossy());
        settings::wu_load(self.ini.as_ptr(), &mut self.prefs, receive);
        self.extra = LOAD.take();
        self.volume.step = self.prefs.volume_step;
        wu_modules(&mut self.modules, self.ini.as_ptr(), &mut self.power, false);
    }
    fn chords(&self) -> (Chord, Chord) {
        let p = &self.prefs;
        (Chord { mods: p.menu_hotkey_modifiers, keys: p.menu }, Chord { mods: p.sleep_hotkey_modifiers, keys: p.sleep })
    }
    unsafe fn bind(&self) -> bool {
        let (menu, sleep) = self.chords();
        shortcut::wu_bind(self.h, &if self.prefs.menu_hotkey_enabled { menu } else { Chord::default() }, &sleep)
    }
    unsafe fn register(&self) -> bool {
        let keys: Vec<_> = self.extra.profiles.iter().flat_map(|p| [p.up, p.down]).collect();
        audio::wu_audio_register(self.h, keys.as_ptr(), keys.len(), self.prefs.media_keys_enabled && !self.extra.strings[4].is_empty())
    }
    fn devices(&mut self) {
        let selected = self.device_menu.and_then(|i| self.devices.get(i)).map(|d| d.id.clone());
        self.devices = battery::list();
        self.device_menu = selected.and_then(|id| self.devices.iter().position(|d| d.id == id));
        self.icons = self.devices.iter().map(|d| unsafe { GetPrivateProfileIntW(w!("DeviceIcons"), icon_key(&d.id).as_ptr(), 0, self.ini.as_ptr()).clamp(0, 11) as usize }).collect();
        self.publish_devices();
    }
}

static BRIGHT: Mutex<Option<Vec<Bright>>> = Mutex::new(None);
static POWER_RESULT: Mutex<Option<Result<nvidia::Route, String>>> = Mutex::new(None);
type Apps = Vec<(String, String)>;
static MEDIA: Mutex<Option<(u32, Apps)>> = Mutex::new(None);
extern "C" fn refresh_brightness(h: usize, g: u32, ok: bool) {
    extern "C" fn push(ctx: usize, device: *const u16, label: *const u16, value: i32, _primary: bool) {
        unsafe { (*(ctx as *mut Vec<Bright>)).push(Bright { device: read(device), label: read(label), value }) }
    }
    let mut list = vec![];
    if ok {
        display::wu_snapshot((&mut list as *mut Vec<Bright>) as usize, push)
    }
    *BRIGHT.lock().unwrap() = Some(list);
    unsafe {
        PostMessageW(h as _, BRIGHT_READY, g as usize, 0);
    }
}
struct PowerRequest {
    h: usize,
    off: bool,
    route: nvidia::Route,
}
extern "C" fn toggle_power(ctx: usize, ok: bool) {
    let req = unsafe { Box::from_raw(ctx as *mut PowerRequest) };
    let result = if ok { nvidia::power(req.off, &req.route) } else { Err("Monitor operation cancelled".into()) };
    *POWER_RESULT.lock().unwrap() = Some(result);
    unsafe {
        PostMessageW(req.h as _, POWER_READY, 0, 0);
    }
}
impl Shell {
    fn fetch(&mut self) {
        if self.fetching || self.preview {
            return;
        }
        self.generation = self.generation.wrapping_add(1);
        self.fetching = true;
        display::wu_ddc_refresh(self.h as _, self.generation, refresh_brightness)
    }
    fn set_level(&mut self, i: usize, value: i32) {
        if self.preview {
            return;
        }
        if let Some(b) = self.brightness.get_mut(i).filter(|b| b.value >= 0) {
            let value = value.clamp(0, 100);
            if b.value != value {
                let d = wide(&b.device);
                if unsafe { display::wu_ddc_change(self.h, 0, d.as_ptr(), d.len() - 1, u32::MAX, value) } {
                    b.value = value
                }
            }
        }
    }
    fn sleep(&mut self) {
        if self.power_busy || self.preview {
            return;
        }
        let route = nvidia::Route { mask: self.prefs.m27_qxoutput_mask, name: self.extra.strings[2].clone(), edid: self.extra.strings[3].clone() };
        let p = Box::into_raw(Box::new(PowerRequest { h: self.h as _, off: self.prefs.m27_qxpower_off, route }));
        self.power_busy = display::wu_ddc_power(p as _, toggle_power);
        if !self.power_busy {
            unsafe { drop(Box::from_raw(p)) }
        }
    }
    fn media(&mut self, key: u16) {
        use windows::Win32::System::WinRT::*;
        let target = self.extra.strings[4].to_lowercase();
        if key != 0 && (!self.prefs.media_keys_enabled || target.is_empty()) {
            return;
        }
        if key == 0 {
            self.media_request = self.media_request.wrapping_add(1);
            self.media_loading = true
        }
        let generation = self.media_request;
        let h = self.h as usize;
        if std::thread::Builder::new()
            .spawn(move || unsafe {
                let mut items = std::collections::BTreeMap::new();
                if RoInitialize(RO_INIT_MULTITHREADED).is_ok() {
                    let _ = audio::media(key, &target, &mut items);
                    RoUninitialize();
                }
                if key == 0 {
                    let mut apps: Apps = items
                        .into_values()
                        .map(|name| {
                            let label = audio::label(&name).to_string();
                            (name, label)
                        })
                        .collect();
                    apps.sort_by_cached_key(|v| v.1.to_lowercase());
                    let mut result = MEDIA.lock().unwrap();
                    if result.as_ref().is_none_or(|(g, _)| *g <= generation) {
                        *result = Some((generation, apps));
                        PostMessageW(h as _, MEDIA_READY, 0, 0);
                    }
                }
            })
            .is_err()
        {
            self.media_loading = false
        }
    }
    unsafe fn leave(&mut self) {
        self.clipboard = Default::default();
        wu_mix_close(self.h);
        if shortcut::wu_capturing() {
            self.finish_chord(false)
        }
        audio::wu_audio_capture(null_mut());
        match self.page {
            APPS => cpu_ui::close(self.h),
            VIDEO => video::leave(self.h),
            SHOT => shot_ui::close(self.h),
            DISPLAY => monitor::command(self.h, 1, 0, 0),
            _ => {}
        }
        self.apps = vec![];
        self.mix = vec![];
        self.edit = 0;
        self.input.clear();
        self.move_mod = None;
        self.drag = 0;
        self.device_menu = None;
        if GetCapture() == self.h {
            ReleaseCapture();
        }
    }
    unsafe fn navigate(&mut self, page: i32) {
        if page == 19 {
            app::send(Event::Open(page));
            return;
        }
        self.leave();

        self.page = page;
        devices::demand(1, page == DEVICES);
        if page == DEVICES {
            self.devices()
        }
        self.request_scroll(0);
        self.focus = 0;
        self.hover = NIL;
        if page == DISPLAY {
            self.fetch()
        }
        match page {
            VIDEO => video::open(self.h),
            CLIP => self.clipboard.reload(),
            APPS => cpu_ui::open(self.h),
            SHOT => shot_ui::open(self.h),
            MOUSE => mouse_refresh(),
            DISPLAY => monitor::command(self.h, 0, 0, 0),
            AUDIO_LIST => {
                unsafe extern "C" fn push(ctx: *mut c_void, name: *const u16, label: *const u16) {
                    (*(ctx as *mut Apps)).push((read(name), read(label)))
                }
                audio::wu_audio_apps((&mut self.apps as *mut Apps).cast(), push);
            }
            MEDIA_LIST => self.media(0),
            _ => {}
        }
        self.rebuild()
    }
    unsafe fn back(&mut self) {
        if self.page == CLIP && self.clipboard.close_detail() {
            self.request_scroll(self.clipboard.previous);
            self.rebuild();
            return;
        }
        if self.device_menu.take().is_some() {
            self.rebuild();
            return;
        }
        let page = match self.page {
            APPS if cpu_ui::back(self.h) => APPS,
            SHOT if shot_ui::back(self.h) => SHOT,
            RESET | MODULES => HOME,
            AUDIO_LIST | MEDIA_LIST => AUDIO,
            HOME => {
                self.hide();
                return;
            }
            _ => HOME,
        };
        if page == self.page {
            self.request_scroll(0);
            self.focus = 0;
            self.rebuild()
        } else {
            self.navigate(page)
        }
    }
}

#[path = "previews.rs"]
mod previews;
#[path = "window.rs"]
pub mod window;
pub use previews::{preview, preview_page};

impl Shell {
    fn publish_devices(&self) {
        for (id, name, percent) in thresholds(&mut self.levels.borrow_mut(), &self.devices, self.prefs.notify_battery_full, self.prefs.notify_battery_low) {
            app::send(Event::BatteryAlert(id, name, percent));
        }
        let list = self
            .devices
            .iter()
            .zip(&self.icons)
            .map(|(d, i)| Battery {
                id: d.id.clone(),
                name: d.name.clone(),
                icon: pages::device_icon(d, *i).chars().next().unwrap_or('•'),
                charging: d.connected && primary(d).is_some_and(|r| r.known && r.charging),
                percent: d.connected.then(|| primary(d)).flatten().map(|r| r.percent as u8),
            })
            .collect();
        app::send(Event::Devices(list))
    }
}
use battery::Reading;
use std::collections::HashMap;
fn primary(device: &Device) -> Option<Reading> {
    device.levels.iter().copied().filter(|v| (0..=100).contains(&v.percent)).min_by_key(|r| {
        (
            match r.part {
                0 => 0,
                3 => 2,
                _ => 1,
            },
            r.percent,
        )
    })
}
thread_local! {static LIMITS:std::cell::RefCell<std::collections::BTreeMap<String,u8>> = const { std::cell::RefCell::new(std::collections::BTreeMap::new()) };}
pub fn battery_limits(map: &std::collections::BTreeMap<String, u8>) {
    LIMITS.with_borrow_mut(|v| {
        if v != map {
            v.clone_from(map)
        }
    });
}
pub fn parts(id: &str) -> Vec<(i32, i32)> {
    with(|s| s.devices.iter().find(|d| d.id == id && d.connected).map(|d| d.levels.iter().filter(|v| v.part > 0).map(|v| (v.part, v.percent)).collect()).unwrap_or_default()).unwrap_or_default()
}
pub fn move_device(from: &str, to: &str) {
    battery::move_device(from, to)
}
fn thresholds(previous: &mut HashMap<String, i32>, list: &[Device], full: bool, low: bool) -> Vec<(String, String, i32)> {
    let mut events = vec![];
    let mut next = HashMap::with_capacity(list.len());
    for d in list.iter().filter(|d| d.connected) {
        let Some(level) = primary(d) else { continue };
        next.insert(d.id.clone(), level.percent);
        let Some(&old) = previous.get(&d.id) else {
            continue;
        };
        let charged = full && level.percent == 100 && old < 100;
        let limit = LIMITS.with_borrow(|v| i32::from(v.get(&d.id).copied().unwrap_or(15)));
        let drained = low && !(level.known && level.charging) && level.percent <= limit && old > limit;
        if charged || drained {
            events.push((d.id.clone(), d.name.clone(), level.percent));
        }
    }
    *previous = next;
    events
}
pub fn shutdown() -> bool {
    let h = OWNER.get();
    if h.is_null() {
        return false;
    }
    unsafe { DestroyWindow(h) != 0 }
}

pub fn hide() {
    with(|s| unsafe {
        if s.visible {
            s.visible = false;
            s.hide()
        }
    });
}
pub fn open(page: i32) {
    with(|s| unsafe {
        if s.h.is_null() {
            return;
        }
        if matches!(page, BACK | POWER) {
            s.activate(page, 0, NIL);
            return;
        }
        if !s.visible {
            s.visible = true;
        }
        s.navigate(page);
    });
}
#[derive(Default)]
pub struct View {
    pub title: String,
    pub current: i32,
    pub nav: Vec<i32>,
    pub footer: Vec<i32>,
    pub back: bool,
    pub power: bool,
}
pub fn device_control(id: &str, action: i32) {
    with(|s| unsafe {
        if s.page != DEVICES || s.preview {
            return;
        }
        s.device_menu = s.devices.iter().position(|d| d.id == id);
        s.activate(action, 0, NIL);
        s.device_menu = None;
    });
}
pub fn battery_alerts() -> (bool, bool) {
    with(|s| (s.prefs.notify_battery_low, s.prefs.notify_battery_full)).unwrap_or_default()
}
pub fn view() -> View {
    with(|s| View {
        title: s.title(),
        current: match s.page {
            AUDIO_LIST | MEDIA_LIST => AUDIO,
            RESET | MODULES => HOME,
            x => x,
        },
        nav: s.modules.iter().filter(|m| m.mode == 1).map(|m| m.id).collect(),
        footer: s.modules.iter().filter(|m| m.mode == 2).map(|m| m.id).collect(),
        back: s.can_back(),
        power: s.power,
    })
    .unwrap_or_default()
}
// Smooth owns scrolling and paints the same strips as its other settings pages.
pub fn content_height(height: i32) -> i32 {
    with(|s| unsafe {
        if s.height != height {
            s.layout(height)
        }
        s.height + s.max_scroll - 82
    })
    .unwrap_or(0)
}
pub fn commands(visible: (i32, i32)) -> Vec<composition::Draw> {
    with(|s| unsafe { composition::collect(|| s.draw(visible)) }).unwrap_or_default()
}
impl Shell {
    fn request_scroll(&mut self, y: i32) {
        self.scroll = y.clamp(0, self.max_scroll);
        self.requested = Some(self.scroll);
    }
}
pub fn take_scroll() -> Option<i32> {
    with(|s| s.requested.take()).flatten()
}
pub fn scrolled(y: f32) {
    with(|s| s.scroll = y.round() as i32);
}
pub fn video_active() -> bool {
    video::pinned()
}
pub fn video_drop(files: Vec<String>) {
    if video_active() {
        video::add_files(OWNER.get(), files)
    }
}
pub fn editing() -> bool {
    with(|s| s.edit != 0 || s.page == APPS && cpu_ui::editing() || s.page == SHOT && shot::editing() || s.page == CLIP && s.clipboard.searching || s.page == VIDEO && video::editing())
        .unwrap_or_default()
}
pub enum Input {
    Move,
    Down(i32, i32, f32),
    Up,
    Key(u16),
    Character(char),
}
pub fn input(action: Input, x: i32, y: i32) {
    let h = OWNER.get();
    if h.is_null() {
        return;
    }
    let Some((msg, w, l)) = with(|s| unsafe {
        if !s.visible {
            return None;
        }
        let (msg, w) = match action {
            Input::Move if s.hover.x == x && s.hover.y == y => return None,
            Input::Move => (WM_MOUSEMOVE, 0),
            Input::Down(left, top, scale) => {
                s.scale = (scale * 96.).round() as u32;
                SetWindowPos(h, null_mut(), left, top, s.px(880), s.px(s.height), SWP_NOZORDER | SWP_NOACTIVATE);
                (WM_LBUTTONDOWN, 1)
            }
            Input::Up => (WM_LBUTTONUP, 0),
            Input::Key(VK_BACK) if s.page == APPS && cpu_ui::editing() || s.page == SHOT && shot::editing() => (WM_CHAR, VK_BACK as usize),
            Input::Key(k) => (WM_KEYDOWN, k as usize),
            Input::Character(c) => (WM_CHAR, c as usize),
        };
        let px = |v: i32| (v * s.scale.max(1) as i32 + 95).div_euclid(96) as u16 as isize;
        Some((msg, w, px(x) | (px(y) << 16)))
    })
    .flatten() else {
        return;
    };
    unsafe {
        SendMessageW(h, msg, w, l);
    }
}

pub fn select(page: i32, id: i32, index: usize, item: &str) {
    with(|s| unsafe {
        if !s.visible || s.page != page {
            return;
        }
        match page {
            DISPLAY if (10..=15).contains(&id) => {
                let field = id - 10;
                if monitor::options(field).0.get(index).is_some_and(|x| x == item) {
                    monitor::command(s.h, 2, field, index);
                }
            }
            APPS => cpu_ui::select_priority(id, index),
            VIDEO => video::select(s.h, id, index, item),
            CLIP => s.clipboard.select(id, index, item),
            _ => return,
        }
        s.rebuild();
    });
}

fn chord(text: &str) -> Option<(u32, u32)> {
    let mut mods = 0;
    let mut parts = text.split('+').map(str::trim).peekable();
    while let Some(s) = parts.next() {
        let s = s.to_ascii_uppercase();
        if parts.peek().is_none() {
            return (mods != 0 && s.len() == 1 && s.as_bytes()[0].is_ascii_alphanumeric()).then(|| (mods, s.as_bytes()[0] as u32));
        }
        mods |= match s.as_str() {
            "CTRL" => 2,
            "ALT" => 1,
            "SHIFT" => 4,
            "WIN" => 8,
            _ => return None,
        };
    }
    None
}
pub fn mixer_keys(keys: &[String; 3]) {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
    let h = OWNER.get();
    if h.is_null() {
        return;
    }
    unsafe {
        for i in 0..3 {
            UnregisterHotKey(h, 0x5d10 + i);
        }
        for (i, key) in keys.iter().enumerate() {
            if !key.is_empty() && !chord(key).is_some_and(|(m, k)| RegisterHotKey(h, 0x5d10 + i as i32, m | MOD_NOREPEAT, k) != 0) {
                app::send(Event::Notice("Mixer".into(), format!("Shortcut unavailable · {key}")));
            }
        }
    }
}
#[test]
fn separate_alert_limits() {
    let device = |id: &str| Device { id: id.into(), name: "Buds".into(), connected: true, transport: "", provider: "", levels: vec![Reading { part: 0, percent: 18, charging: false, known: true }] };
    let pair = [device("a"), device("b")];
    battery_limits(&[("a".into(), 20)].into());
    let mut previous = HashMap::from([("a".into(), 21), ("b".into(), 21)]);
    assert_eq!(thresholds(&mut previous, &pair, false, true), [("a".into(), "Buds".into(), 18)]);
    assert!(thresholds(&mut previous, &pair, false, true).is_empty());
    battery_limits(&Default::default());
}
#[test]
fn shortcuts() {
    assert_eq!(chord("Ctrl + Alt + M"), Some((3, 77)));
    assert_eq!(chord("M"), None);
    assert_eq!(chord("Ctrl+"), None);
}
