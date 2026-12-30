//! Read and update the existing WinUtil INI without touching other sections.
use super::*;
use windows_sys::Win32::System::WindowsProgramming::*;
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
struct Ini(*const u16);
impl Ini {
    fn text(&self, key: &str) -> String {
        let mut data = [0; 2048];
        let count = unsafe { GetPrivateProfileStringW(w!("WinUtil"), wide(key).as_ptr(), w!(""), data.as_mut_ptr(), 2048, self.0) };
        String::from_utf16_lossy(&data[..count as usize])
    }
    fn number(&self, k: &str, d: i32) -> i32 {
        unsafe { GetPrivateProfileIntW(w!("WinUtil"), wide(k).as_ptr(), d, self.0) }
    }
    fn flag(&self, k: &str, default: bool) -> bool {
        match self.text(k).to_ascii_lowercase().as_str() {
            "" => default,
            "1" | "yes" | "true" => true,
            _ => false,
        }
    }
    fn write(&self, key: &str, value: impl ToString) {
        unsafe {
            WritePrivateProfileStringW(w!("WinUtil"), wide(key).as_ptr(), wide(&value.to_string()).as_ptr(), self.0);
        }
    }
    fn erase(&self, key: &str) {
        unsafe {
            WritePrivateProfileStringW(w!("WinUtil"), wide(key).as_ptr(), null(), self.0);
        }
    }
    fn profile_count(&self) -> usize {
        self.number("VolumeProfileCount", 0).clamp(0, 64) as usize
    }
    fn read_profile(&self, prefix: &str, emit: Emit, legacy: bool) -> bool {
        let name = self.text(&format!("{prefix}{}Process", if legacy { "Target" } else { "" }));
        let get = |key| self.number(&format!("{prefix}{key}"), 0) as u32;
        let (up, down) = (get("UpKey"), get("DownKey"));
        if name.is_empty() || up == 0 || down == 0 {
            return false;
        }
        let step = self.number(&format!("{prefix}Step"), 2).clamp(1, 100);
        emit(0, wide(&name).as_ptr(), get("UpModifiers") & 15, up, get("DownModifiers") & 15, down, step);
        true
    }
}
#[repr(C)]
#[derive(Default)]
pub(crate) struct Settings {
    pub opacity: i32,
    pub clear_enabled: bool,
    pub btmonitor_collapsed: bool,
    pub system_collapsed: bool,
    pub menu_hotkey_modifiers: u32,
    pub sleep_hotkey_modifiers: u32,
    pub menu_hotkey_enabled: bool,
    pub notify_battery_full: bool,
    pub notify_battery_low: bool,
    pub m27_qxpower_off: bool,
    pub m27_qxoutput_mask: u32,
    pub volume_upcollapsed: bool,
    pub ledcollapsed: bool,
    pub led_enabled: bool,
    pub led_apply_at_startup: bool,
    pub media_keys_enabled: bool,
    pub volume_step: i32,
    pub monitor_mode: bool,
    pub menu: [u32; 3],
    pub sleep: [u32; 3],
}
fn keys(s: &str) -> [u32; 3] {
    let mut keys = [0; 3];
    let mut n = 0;
    for k in s.split(',').filter_map(|s| s.trim().parse::<u32>().ok()) {
        if (1..255).contains(&k) && k != 27 && !keys.contains(&k) {
            keys[n] = k;
            n += 1;
            if n == 3 {
                break;
            }
        }
    }
    keys
}
fn serialize(keys: &[u32; 3]) -> String {
    keys.iter().filter(|v| **v != 0).map(u32::to_string).collect::<Vec<_>>().join(",")
}
impl Settings {
    fn load(ini: &Ini) -> Self {
        let mut s = Self {
            opacity: ini.number("Opacity", 100).clamp(0, 100),
            clear_enabled: ini.flag("ClearEnabled", ini.number("Transparency", 0) > 0),
            btmonitor_collapsed: ini.flag("BTMonitorCollapsed", false),
            system_collapsed: ini.flag("SystemCollapsed", false),
            menu_hotkey_modifiers: ini.number("MenuHotkeyModifiers", 3) as u32 & 15,
            sleep_hotkey_modifiers: ini.number("SleepHotkeyModifiers", 0) as u32 & 15,
            menu_hotkey_enabled: ini.flag("MenuHotkeyEnabled", false),
            notify_battery_full: ini.flag("NotifyBatteryFull", false),
            notify_battery_low: ini.flag("NotifyBatteryLow", false),
            m27_qxpower_off: ini.flag("M27QXPowerOff", false),
            m27_qxoutput_mask: ini.number("M27QXOutputMask", 0) as u32,
            volume_upcollapsed: ini.flag("VolumeUPCollapsed", false),
            ledcollapsed: ini.flag("LEDCollapsed", false),
            led_enabled: ini.flag("LedEnabled", false),
            led_apply_at_startup: ini.flag("LedApplyAtStartup", true),
            media_keys_enabled: ini.flag("MediaKeysEnabled", false),
            volume_step: ini.number("VolumeStep", 2).clamp(1, 100),
            monitor_mode: ini.text("MonitorMode").eq_ignore_ascii_case("custom"),
            menu: keys(&ini.text("MenuHotkeyKeys")),
            sleep: keys(&ini.text("SleepHotkeyKeys")),
        };
        if s.menu[0] == 0 {
            s.menu[0] = b'D' as u32
        }
        if s.sleep.iter().filter(|k| **k != 0).count() + s.sleep_hotkey_modifiers.count_ones() as usize > 3 {
            s.sleep = [0; 3]
        }
        s
    }
    fn save(&self, ini: &Ini) {
        ini.write("SchemaVersion", 1);
        ini.write("Opacity", self.opacity);
        ini.write("ClearEnabled", self.clear_enabled as u8);
        ini.write("BTMonitorCollapsed", self.btmonitor_collapsed as u8);
        ini.write("SystemCollapsed", self.system_collapsed as u8);
        ini.write("MenuHotkeyModifiers", self.menu_hotkey_modifiers);
        ini.write("SleepHotkeyModifiers", self.sleep_hotkey_modifiers);
        ini.write("MenuHotkeyEnabled", self.menu_hotkey_enabled as u8);
        ini.write("NotifyBatteryFull", self.notify_battery_full as u8);
        ini.write("NotifyBatteryLow", self.notify_battery_low as u8);
        ini.write("M27QXPowerOff", self.m27_qxpower_off as u8);
        ini.write("M27QXOutputMask", self.m27_qxoutput_mask);
        ini.write("VolumeUPCollapsed", self.volume_upcollapsed as u8);
        ini.write("LEDCollapsed", self.ledcollapsed as u8);
        ini.write("LedEnabled", self.led_enabled as u8);
        ini.write("LedApplyAtStartup", self.led_apply_at_startup as u8);
        ini.write("MediaKeysEnabled", self.media_keys_enabled as u8);
        ini.write("VolumeStep", self.volume_step);
        ini.write("MonitorMode", if self.monitor_mode { "custom" } else { "all" });
        ini.write("MenuHotkeyKeys", serialize(&self.menu));
        ini.write("SleepHotkeyKeys", serialize(&self.sleep));
    }
}
type Emit = extern "C" fn(u32, *const u16, u32, u32, u32, u32, i32);
const STRINGS: [&str; 5] = ["TrayWheelProcess", "TrayWheelMonitor", "M27QXGpuName", "M27QXEdidFingerprint", "MediaTargetAppId"];
#[no_mangle]
pub(crate) unsafe extern "C" fn wu_load(file: *const u16, out: &mut Settings, emit: Emit) {
    let ini = Ini(file);
    *out = Settings::load(&ini);
    let monitors = if ini.text("MonitorMode").is_empty() {
        let old = ini.text("OpacityMonitor");
        out.monitor_mode = !old.is_empty();
        old
    } else {
        ini.text("SelectedMonitors")
    };
    for monitor in monitors.split('|').filter(|v| !v.is_empty()) {
        emit(1, wide(monitor).as_ptr(), 0, 0, 0, 0, 0)
    }
    for (i, key) in STRINGS.iter().enumerate() {
        emit(2 + i as u32, wide(&ini.text(key)).as_ptr(), 0, 0, 0, 0, 0)
    }
    let mut any = false;
    for i in 0..ini.profile_count() {
        any |= ini.read_profile(&format!("VolumeProfile{i}"), emit, false)
    }
    if !any {
        ini.read_profile("Volume", emit, true);
    }
}
#[repr(C)]
pub(crate) struct Volume {
    pub name: *const u16,
    pub up_mod: u32,
    pub up: u32,
    pub down_mod: u32,
    pub down: u32,
    pub step: i32,
}
#[no_mangle]
pub(crate) unsafe extern "C" fn wu_save(file: *const u16, s: &Settings, strings: &[*const u16; 5], names: *const *const u16, n: usize, profiles: *const Volume, count: usize) {
    let ini = Ini(file);
    s.save(&ini);
    let text = |ptr| windows::core::PCWSTR(ptr).to_string().unwrap_or_default();
    for (&key, &ptr) in STRINGS.iter().zip(strings) {
        ini.write(key, text(ptr))
    }
    ini.write("SelectedMonitors", (0..n).map(|i| text(*names.add(i))).collect::<Vec<_>>().join("|"));
    let previous = ini.profile_count();
    ini.write("VolumeProfileCount", count);
    for i in 0..count.max(previous) {
        let prefix = format!("VolumeProfile{i}");
        let keys = ["Process", "UpModifiers", "UpKey", "DownModifiers", "DownKey", "Step"];
        if i >= count {
            for key in keys {
                ini.erase(&format!("{prefix}{key}"))
            }
            continue;
        }
        let v = &*profiles.add(i);
        for (k, val) in keys.into_iter().zip([text(v.name), v.up_mod.to_string(), v.up.to_string(), v.down_mod.to_string(), v.down.to_string(), v.step.to_string()]) {
            ini.write(&format!("{prefix}{k}"), val);
        }
    }
    for k in [
        "Transparency",
        "OpacityMonitor",
        "OledHideCursor",
        "OledCursorIdleSeconds",
        "OledDimBrowser",
        "OledBrowserAlwaysDim",
        "OledBrowserRevealSeconds",
        "OledBrowserDimSeconds",
        "OledBrowserDimPercent",
        "OledInstantBrowser",
        "VolumeTargetProcess",
        "VolumeUpModifiers",
        "VolumeUpKey",
        "VolumeDownModifiers",
        "VolumeDownKey",
    ] {
        ini.erase(k)
    }
    WritePrivateProfileStringW(null(), null(), null(), file);
}
#[test]
fn upgrade() {
    let path = std::env::temp_dir().join(format!("WinUtil-prefs-{}.ini", std::process::id()));
    let name = wide(&path.to_string_lossy());
    let ini = Ini(name.as_ptr());
    ini.write("Transparency", 10);
    ini.write("SleepHotkeyModifiers", 7);
    ini.write("SleepHotkeyKeys", "65,65");
    ini.write("MenuHotkeyKeys", "27,68,68,69,255");
    ini.write("VolumeStep", 130);
    ini.write("M27QXOutputMask", "2147483648");
    let s = Settings::load(&ini);
    assert!(s.clear_enabled && s.led_apply_at_startup);
    assert_eq!(s.volume_step, 100);
    assert_eq!(s.menu, [68, 69, 0]);
    assert_eq!(s.sleep, [0; 3]);
    assert_eq!(s.m27_qxoutput_mask, 1 << 31);
    s.save(&ini);
    assert_eq!(ini.text("MenuHotkeyKeys"), "68,69");
    std::fs::remove_file(path).unwrap()
}

// Smooth Appearance, stored separately from the legacy settings ABI.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Look {
    pub theme: i32,
    pub glass: i32,
    pub tint: i32,
    pub accent: i32,
    pub font: String,
    pub calm: bool,
    pub speed: i32,
}
impl Default for Look {
    fn default() -> Self {
        Self { theme: 2, glass: 0, tint: 62, accent: 0, font: String::new(), calm: false, speed: 1 }
    }
}
impl Look {
    pub fn load(file: *const u16) -> Self {
        let i = Ini(file);
        let d = Self::default();
        Self {
            theme: i.number("LookTheme", d.theme).clamp(0, 2),
            glass: i.number("LookGlass", d.glass).clamp(0, 2),
            tint: i.number("LookTint", d.tint).clamp(30, 95),
            accent: i.number("LookAccent", d.accent).clamp(0, 9),
            font: i.text("LookFont").chars().filter(|c| !c.is_control()).take(64).collect(),
            calm: i.flag("LookCalm", d.calm),
            speed: i.number("LookSpeed", d.speed).clamp(0, 2),
        }
    }
    pub fn save(&self, file: *const u16) {
        let i = Ini(file);
        i.write("LookTheme", self.theme);
        i.write("LookGlass", self.glass);
        i.write("LookTint", self.tint);
        i.write("LookAccent", self.accent);
        i.write("LookFont", &self.font);
        i.write("LookCalm", self.calm);
        i.write("LookSpeed", self.speed);
    }
}

#[test]
fn appearance_roundtrip() {
    let path = std::env::temp_dir().join(format!("WinUtil-look-{}.ini", std::process::id()));
    let file = wide(&path.to_string_lossy());
    let f = file.as_ptr();
    let settings = Look { theme: 1, glass: 2, tint: 76, accent: 7, font: "Arial".into(), calm: true, speed: 0 };
    settings.save(f);
    assert_eq!(settings, Look::load(f));
    Ini(f).write("LookAccent", 999);
    Ini(f).write("LookTint", 0);
    assert_eq!(Look::load(f).accent, 9);
    assert_eq!(Look::load(f).tint, 30);
    std::fs::remove_file(path).unwrap();
}
