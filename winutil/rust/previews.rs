//! Off-screen smoke tests for the same layouts and renderer used by the tray.
//! Do not start the shell, install hooks, enumerate hardware or load user settings.
use super::*;

const PAGES: &[(i32, &str)] = &[
    (HOME, "home"),
    (CLIP, "clipboard"),
    (VIDEO, "video-shrink"),
    (VIDEO, "video-shrink-queue-dark"),
    (LOOK, "appearance"),
    (LOOK, "appearance-dark"),
    (MIXER, "mixer-dark"),
    (APPS, "apps"),
    (APPS, "profile"),
    (APPS, "processes"),
    (RESET, "reset-confirm"),
    (DISPLAY, "monitor"),
    (MOUSE, "mouse"),
    (MOUSE, "mouse-layout-dark"),
    (MOUSE, "mouse-edges"),
    (MOUSE, "mouse-display-dark"),
    (MOUSE, "mouse-apps"),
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
        s.brightness.push(Bright { device: key, label: label.into(), value, primary: i == 0 });
    }
    s.devices = vec![device("Wireless Mouse", "USB", &[(0, 86)]), device("Wireless GameBuds", "Bluetooth", &[(1, 74), (2, 68), (3, 92)]), device("Wireless Keyboard", "USB", &[(0, 52)])];
    s.icons = vec![0; s.devices.len()];
    s.pins = s.devices.iter().map(|d| d.id.clone()).collect();
    s
}

unsafe fn check_home(s: &mut Shell) -> bool {
    let original = s.modules;
    for mode in [0, 2] {
        for m in &mut s.modules {
            m.mode = mode
        }
        for power in [true, false] {
            s.power = power;
            s.layout(1600);
            let icons: Vec<_> = s.fixed.items.iter().filter(|v| v.id >= OVER + 100 && v.style == Style::Icon).collect();
            if icons.len() != if mode == 0 { 0 } else { s.modules.len() }
                || s.body.items.iter().any(|v| v.id >= 1000)
                || s.body.items.iter().any(|v| v.text == "Updates")
                || ![SMOOTH, WINUTIL].iter().all(|id| s.fixed.items.iter().any(|v| v.id == *id))
                || s.fixed.items.iter().any(|v| v.id == POWER) != power
                || s.fixed.items.iter().any(|v| v.id == POWER && v.r.left < 216)
                || icons.iter().any(|v| v.r.left < 12 || v.r.right > 204)
                || icons.windows(2).any(|p| p[0].r.right > p[1].r.left)
            {
                return false;
            }
        }
    }
    s.modules = original;
    s.power = true;
    let original = s.devices.clone();
    for count in 1..=6 {
        s.devices.resize(count, original[0].clone());
        s.icons.resize(count, 0);
        s.layout(1600);
        let pinned: Vec<_> = s.body.items.iter().filter(|v| (100..1000).contains(&v.id)).collect();
        if pinned.len() != count
            || pinned.iter().any(|v| v.r.left < 242 || v.r.right > 854 || v.r.bottom - v.r.top != 52)
            || pinned.windows(2).any(|p| p[0].r.bottom > p[1].r.top && p[0].r.right > p[1].r.left)
        {
            return false;
        }
    }
    s.devices = original;
    s.icons.truncate(s.devices.len());
    true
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
        MOUSE => items.iter().all(|v| !v.text.is_empty() && v.r.top >= s.clip.top && v.r.bottom <= s.clip.bottom + s.max_scroll),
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
        MOUSE => {
            let tab = match name {
                "mouse-layout-dark" => 1,
                "mouse-edges" => 2,
                "mouse-display-dark" => 3,
                "mouse-apps" => 4,
                _ => 0,
            };
            wu_mouse(s.h, null(), 6, tab);
        }
        _ => {}
    }
    s.look.theme = if name.ends_with("-dark") { 0 } else { 1 };
    wu_theme(s.h, name.ends_with("-dark"));
    s.layout(1600);
    if !valid_layout(s) {
        return false;
    }
    let (w, h) = (s.px(880), s.px(s.height));
    let mut client = RECT::default();
    if SetWindowPos(s.h, null_mut(), 0, 0, w, h, SWP_NOZORDER | SWP_NOACTIVATE) == 0 || GetClientRect(s.h, &mut client) == 0 || client.right != w || client.bottom != h {
        return false;
    }
    let dc = GetDC(s.h);
    if dc.is_null() {
        return false;
    }
    let ok = s.paint(dc, Some(&format!("ui-previews/{name}.bmp")));
    ReleaseDC(s.h, dc);
    ok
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
        wu_free(3);
        DestroyWindow(h);
    }
    fs::remove_dir(temp).is_ok() && ok
}

#[test]
#[ignore = "renders the complete UI preview gallery"]
fn render_gallery() {
    unsafe { assert!(preview()) }
}

#[test]
#[ignore = "uses Windows Composition and DirectWrite"]
fn live_appearance() {
    unsafe {
        let _apartment = support::Apartment::enter(false);
        let h =
            CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW, w!("STATIC"), w!("WinUtil Look Test"), WS_POPUP, 0, 0, 964, 704, null_mut(), null_mut(), GetModuleHandleW(null()), null());
        assert!(!h.is_null());
        let mut s = Shell { h, page: LOOK, scale: 96, hover: NIL, ..Default::default() };
        wu_theme(h, false);
        let pad = composition::set_padding(42);
        if pad > 0 {
            for id in [10, 20, 30, 44, 21, 11, 22, 12, 70, 61] {
                s.layout(620);
                s.scroll = if id >= 60 { s.max_scroll } else { 0 };
                s.layout(620);
                let r = s.body.items.iter().find(|i| i.id == id).unwrap().r;
                s.hover = POINT { x: (r.left + r.right) / 2, y: (r.top + r.bottom) / 2 };
                assert!(inside(s.clip, s.hover));
                s.set_look(id, 47);
                s.layout(620);
                assert!(s.paint(null_mut(), None));
            }
            KillTimer(h, 6);
        }
        composition::set_padding(0);
        wu_free(3);
        DestroyWindow(h);
    }
}
