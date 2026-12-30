//! Off-screen smoke tests for the same layouts and renderer used by the tray.
//! Do not start the shell, install hooks, enumerate hardware or load user settings.
use super::*;

const PAGES: &[(i32, &str)] = &[
    (HOME, "home"),
    (CLIP, "clipboard"),
    (VIDEO, "video-shrink"),
    (VIDEO, "video-shrink-queue-dark"),
    (MIXER, "mixer-dark"),
    (APPS, "apps"),
    (APPS, "profile"),
    (APPS, "processes"),
    (RESET, "reset-confirm"),
    (DISPLAY, "monitor"),
    (MOUSE, "mouse"),
    (SHOT, "screenshot-1"),
    (SHOT, "screenshot-2"),
    (SHOT, "screenshot-3"),
    (SHOT, "screenshot-custom"),
    (MODULES, "modules"),
    (MODULES, "modules-dark"),
    (HOME, "settings-dark"),
    (DEVICES, "devices"),
    (DEVICES, "device-menu"),
    (DEVICES, "device-menu-dark"),
    (HOME, "settings"),
    (HOME, "settings-shortcut"),
    (LIGHT, "lighting"),
    (AUDIO, "audio"),
    (AUDIO_LIST, "audio-apps"),
    (MEDIA_LIST, "media-apps"),
];

fn device(name: &str, transport: &'static str, levels: &[(i32, i32)]) -> Device {
    Device {
        id: format!("preview-{name}"),
        name: name.into(),
        transport,
        provider: "WinUtil",
        connected: true,
        levels: levels.iter().map(|&(part, percent)| battery::Reading { part, percent, charging: false, known: true }).collect(),
    }
}

unsafe fn fixtures(h: HWND, ini: Vec<u16>) -> Shell {
    let mut s = Shell { h, ini, preview: true, hover: NIL, scale: GetDpiForWindow(h).max(96), ..Default::default() };
    settings::wu_load(s.ini.as_ptr(), &mut s.prefs, receive);
    s.extra = LOAD.take();
    s.volume.step = s.prefs.volume_step;
    s.volume.name = "Music.exe".into();
    s.apps = vec![("Music.exe".into(), "Music".into()), ("Browser.exe".into(), "Browser".into())];
    wu_modules(&mut s.modules, s.ini.as_ptr(), &mut s.power, false);
    s.modules[3].mode = 2;
    for (i, (label, value)) in [("Main display", 72), ("Second display", 45)].into_iter().enumerate() {
        let key = format!("Preview{i}");
        s.brightness.push(Bright { device: key, label: label.into(), value });
    }
    s.devices = vec![device("Wireless Mouse", "USB", &[(0, 86)]), device("Wireless GameBuds", "Bluetooth", &[(1, 74), (2, 68), (3, 92)]), device("Wireless Keyboard", "USB", &[(0, 52)])];
    s.icons = vec![0; s.devices.len()];
    s
}

unsafe fn check_home(s: &mut Shell) -> bool {
    s.layout(620);
    s.body.items.iter().any(|i| i.id == 10) && s.body.items.iter().all(|i| !matches!(i.id,31..=33|100..))
}

fn valid_layout(s: &mut Shell) -> bool {
    let items = &s.body.items;
    if items.is_empty() || items.iter().any(|v| v.r.left < 232 || v.r.right > 867 || v.r.bottom <= v.r.top || v.r.left >= v.r.right) {
        return false;
    }
    match s.page {
        VIDEO => items.iter().any(|i| i.id == 1 && i.r.bottom <= s.clip.bottom + s.max_scroll),
        MODULES => {
            let last = s.modules.len() as i32 - 1;
            let first = s.modules[0].id;
            items.len() == s.modules.len() * 4 + 1
                && items.last().unwrap().r.bottom <= s.clip.bottom + s.max_scroll
                && items.as_chunks::<4>().0.iter().all(|row| row[0].r.right <= row[1].r.left && row[1].r.right == row[2].r.left && row[2].r.right == row[3].r.left)
                && wu_reorder(&mut s.modules, 0, last)
                && s.modules[last as usize].id == first
                && wu_reorder(&mut s.modules, last, 0)
                && s.modules[0].id == first
        }
        MOUSE => items.iter().filter(|v| v.id != 0).all(|v| !v.text.is_empty() && v.r.top >= s.clip.top && v.r.bottom <= s.clip.bottom + s.max_scroll),
        DEVICES if s.device_menu.is_some() => items.iter().any(|v| v.id == 15 && v.r.bottom <= s.clip.bottom + s.max_scroll),
        _ => true,
    }
}

unsafe fn render_page(s: &mut Shell, page: i32, name: &str) -> bool {
    s.page = page;
    s.scroll = 0;
    s.device_menu = name.starts_with("device-menu").then_some(1);
    s.prefs.menu_hotkey_enabled = name == "settings-shortcut";
    wu_mix_close(s.h);
    match page {
        MIXER => {
            if !wu_mix_preview(true) {
                return false;
            }
        }
        VIDEO => video::fixture(name.ends_with("-dark")),
        CLIP => s.clipboard.fixture(),
        APPS => cpu_ui::fixture(name),
        SHOT => shot_ui::fixture(name),
        MOUSE => mouse_fixture(),
        _ => {}
    }
    s.layout(1600);
    valid_layout(s)
}
pub fn preview_page(page: i32) {
    let mut s = unsafe { fixtures(null_mut(), wide(&std::env::temp_dir().join(format!("smooth-preview-{}.ini", std::process::id())).to_string_lossy())) };
    s.page = page;
    match page {
        MOUSE => mouse_fixture(),
        APPS => cpu_ui::fixture("profile"),
        HOME => s.prefs.sleep = [77, 0, 0],
        _ => {}
    }
    unsafe { s.layout(620) }
    UI.set(s);
}
pub unsafe fn preview() -> bool {
    use std::fs;
    let temp = std::env::temp_dir().join(format!("WinUtil-preview-{}", std::process::id()));
    let _apartment = support::Apartment::enter(false);
    if fs::create_dir_all("ui-previews").is_err() || !shot::render_selection_preview() || fs::create_dir(&temp).is_err() {
        return false;
    }
    let h = CreateWindowExW(0, w!("STATIC"), w!("WinUtil preview"), WS_POPUP, 0, 0, 360, 600, null_mut(), null_mut(), GetModuleHandleW(null()), null());
    let mut ok = !h.is_null();
    if ok {
        let mut s = fixtures(h, wide(&temp.join("settings.ini").to_string_lossy()));
        ok = check_home(&mut s);
        for &(page, name) in PAGES {
            if !render_page(&mut s, page, name) {
                eprintln!("UI preview failed for {name}");
                ok = false;
            }
        }
        wu_mix_close(h);
        DestroyWindow(h);
    }
    fs::remove_dir(temp).is_ok() && ok
}

#[test]
#[ignore = "renders the complete UI preview gallery"]
fn render_gallery() {
    unsafe { assert!(preview()) }
}
