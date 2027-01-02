//! Page construction. All dimensions below are device-independent pixels.
use super::*;
use Style::{Button, Card, Hint, Icon, Text};
const GLYPHS: [&str; 12] = ["Auto", "\u{e962}", "\u{e7f6}", "\u{e765}", "\u{e7fc}", "\u{e83f}", "\u{e720}", "\u{e8ea}", "\u{e7f4}", "\u{e770}", "\u{e995}", "\u{e722}"];
fn name(id: i32) -> String {
    read(ModuleName(id))
}
pub(super) fn device_icon(d: &Device, choice: usize) -> &'static str {
    let lower = d.name.to_lowercase();
    GLYPHS[if choice > 0 {
        choice
    } else if ["mouse", "keychron", "atk ", "vxe ", "vgn "].iter().any(|v| lower.contains(v)) {
        1
    } else if ["head", "buds", "ear", "airpods"].iter().any(|v| lower.contains(v)) {
        2
    } else if lower.contains("keyboard") {
        3
    } else if lower.contains("controller") {
        4
    } else {
        5
    }]
}
fn level(d: &Device) -> String {
    d.levels.iter().find(|r| r.part == 0).or_else(|| d.levels.iter().min_by_key(|v| v.percent)).map_or_else(|| "—".into(), |r| format!("{}%{}", r.percent, if r.charging { " +" } else { "" }))
}
fn split(p: &mut Panel, id: i32, a: &str, b: &str, second: bool) {
    let y = p.y;
    p.add(rect(18, y, 178, y + 37), id, Button, a, !second && matches!(id, 1 | 3));
    p.add(rect(182, y, 342, y + 37), id + 1, Button, b, second);
    p.gap(44)
}
fn key(b: Binding) -> String {
    audio::format_key(b.mods, b.key)
}
unsafe extern "C" fn mixer_row(ctx: *mut c_void, r: *const Row) {
    (*(ctx as *mut Vec<Row>)).push(*r)
}
impl Shell {
    pub(super) fn title(&self) -> String {
        match self.page {
            HOME => "Home".into(),
            APPS => cpu_ui::title(),
            SHOT => shot_ui::title(),
            MODULES => "Modules".into(),
            RESET => "Reset WinUtil".into(),
            AUDIO_LIST => "Audio applications".into(),
            MEDIA_LIST => "Media players".into(),
            id => name(id),
        }
    }
    fn battery_page(&self, p: &mut Panel) {
        if let Some(i) = self.device_menu.filter(|i| *i < self.devices.len()) {
            let d = &self.devices[i];
            p.section(&d.name);
            p.hint(format!("{}   ·   {}", d.transport, d.provider));
            p.add(rect(18, p.y, 342, p.y + 128), 0, Style::History, &d.id, false);
            p.gap(138);
            p.button(11, "Move to top");
            p.gap(8);
            p.section("Device icon");
            for (n, icon) in GLYPHS.iter().take(6).enumerate() {
                let x = 18 + n as i32 * 54;
                p.add(rect(x, p.y, x + 51, p.y + 40), 20 + n as i32, if n == 0 { Button } else { Icon }, icon, n == self.icons[i]);
            }
            p.gap(50);
            split(p, 12, "↑  Earlier", "↓  Later", false);
            p.button(14, "Refresh");
            p.primary(15, "Done");
            return;
        }
        p.section("Battery devices");
        if self.devices.is_empty() {
            p.hint("No battery devices detected")
        }
        for (i, d) in self.devices.iter().enumerate() {
            let y = p.y;
            p.add(rect(18, y, 342, y + 70), 100 + i as i32, Card, &d.name, false);
            p.add(rect(25, y + 9, 65, y + 57), 0, Icon, device_icon(d, self.icons[i]), false);
            p.add(rect(73, y + 4, 272, y + 33), 0, Text, &d.name, false);
            p.add(rect(269, y + 4, 340, y + 33), 0, Hint, level(d), false);
            let parts = d.levels.iter().filter(|v| v.part > 0).map(|v| format!("{} {}%", ["", "L", "R", "Case"][v.part as usize], v.percent)).collect::<Vec<_>>().join("   ");
            let sub = if !d.connected {
                "Disconnected".into()
            } else if parts.is_empty() {
                format!("{}   ·   {}", d.transport, d.provider)
            } else {
                parts
            };
            p.add(rect(65, y + 32, 336, y + 60), 0, Hint, sub, false);
            if d.connected {
                let r = rect(32, y + 61, 328, y + 64);
                p.add(r, 0, Style::Meter, "", false);
                p.items.last_mut().unwrap().pos = d.levels.iter().map(|l| l.percent).min().unwrap_or(0);
            }
            p.gap(78);
        }
        p.add(rect(18, p.y, 178, p.y + 39), 1, Button, "Refresh devices", false);
        p.add(rect(182, p.y, 342, p.y + 39), 4, Button, "Reset priority", false);
        p.gap(45);
        p.gap(10);
        p.section("Notifications");
        p.toggle(2, "Battery fully charged", self.prefs.notify_battery_full);
        p.toggle(3, "Low battery (15%)", self.prefs.notify_battery_low)
    }
    fn display_page(&self, p: &mut Panel) {
        p.section("Brightness");
        if self.brightness.is_empty() {
            p.button(5, if self.fetching { "Reading displays…" } else { "Refresh displays" })
        }
        for (i, b) in self.brightness.iter().enumerate() {
            if b.value < 0 {
                p.value(0, &b.label, "DDC/CI unavailable")
            } else {
                p.slider(100 + i as i32, &b.label, b.value, 100)
            }
        }
        p.gap(10);
        p.section("NVIDIA settings");
        let (busy, confirm, changes, status) = monitor::ui_status();
        let field = |i: i32, label: &'static str| {
            let (options, index) = monitor::options(i);
            let id = if options.is_empty() || busy || confirm { 0 } else { 10 + i };
            (id, label, options.get(index).cloned().unwrap_or_else(|| "—".into()), false)
        };
        let (id, label, value, _) = field(0, "Display");
        p.value(id, label, value);
        p.pair([field(1, "Resolution"), field(2, "Refresh rate")]);
        p.pair([field(3, "Scaling"), field(4, "Scale on")]);
        let (id, label, value, _) = field(5, "Color depth");
        p.value(id, label, value);
        if confirm {
            p.primary(1, "Keep settings");
            p.button(2, "Revert")
        } else {
            p.primary(if changes && !busy { 1 } else { 0 }, "Apply changes")
        }
        p.hint(status);
    }
    fn audio_page(&self, p: &mut Panel) {
        if self.page != AUDIO {
            p.button(1, "None");
            if self.media_loading {
                p.hint("Looking for media players…")
            }
            for (i, (_, label)) in self.apps.iter().enumerate() {
                p.button(100 + i as i32, label)
            }
            if self.page == MEDIA_LIST {
                p.button(2, "Refresh players")
            }
            return;
        }
        p.section("Volume shortcuts");
        let v = &self.volume;
        p.value(1, "Application", if v.name.is_empty() { "Choose an app" } else { audio::label(&v.name) });
        p.pair([(2, "Increase", v.up), (3, "Decrease", v.down)].map(|(i, label, b)| {
            let editing = self.edit == i;
            (i, label, if editing { "Press a key…".into() } else { key(b) }, editing)
        }));
        p.button(10, "Use Volume Up / Down");
        let y = p.y;
        p.add(rect(22, y, 142, y + 38), 0, Text, "Step", false);
        for (id, x, r, label) in [(4, 151, 198, "−".into()), (5, 203, 286, if self.edit == 5 { format!("{}|", self.input) } else { format!("{}%", v.step) }), (6, 291, 342, "+".into())] {
            p.add(rect(x, y, r, y + 38), id, Button, label, self.edit == id)
        }
        p.gap(45);
        p.primary(7, "Add profile");
        if !self.audio_status.is_empty() {
            p.hint(&self.audio_status)
        }
        if !self.extra.profiles.is_empty() {
            p.section("Saved profiles")
        }
        for (i, v) in self.extra.profiles.iter().enumerate() {
            let y = p.y;
            p.add(rect(18, y, 342, y + 54), 0, Card, "", false);
            p.add(rect(30, y + 1, 293, y + 28), 0, Text, format!("{}   ·   {}%", audio::label(&v.name), v.step), false);
            p.add(rect(25, y + 27, 300, y + 51), 0, Hint, format!("{}   /   {}", key(v.up), key(v.down)), false);
            p.add(rect(300, y + 6, 339, y + 47), 100 + i as i32, Icon, "\u{e74d}", false);
            p.gap(59);
        }
        p.gap(12);
        p.section("Media keys");
        p.toggle(8, "Control one player", self.prefs.media_keys_enabled);
        let id = &self.extra.strings[4];
        p.value(9, "Player", if id.is_empty() { "Choose a player" } else { audio::label(id) });
        p.hint("Previous   ·   Play / pause   ·   Next")
    }
}

impl Shell {
    fn settings_page(&self, p: &mut Panel) {
        let prefs = &self.prefs;
        let (menu, sleep) = self.chords();
        p.section("Navigation");
        p.value(10, "Modules", "Manage  ›");
        p.gap(8);
        p.section("Shortcuts");
        p.detailed_toggle(3, "Menu shortcut", "Open WinUtil from anywhere", prefs.menu_hotkey_enabled);
        if prefs.menu_hotkey_enabled {
            p.value(4, "Open WinUtil", if shortcut::capturing(false) { "Press keys…".into() } else { menu.label() })
        }
        let y = p.y;
        let assigned = prefs.sleep[0] != 0;
        p.add(rect(18, y, 342, y + 50), 0, Card, "", false);
        p.add(rect(26, y, 195, y + 50), 0, Text, "M27Q X power", false);
        p.add(rect(196, y + 8, if assigned { 313 } else { 333 }, y + 42), 7, Button, if shortcut::capturing(true) { "Press keys…".into() } else { sleep.label() }, false);
        if assigned {
            p.add(rect(314, y + 7, 339, y + 43), 8, Icon, "\u{e711}", false)
        }
        p.gap(66);
        p.section("Maintenance");
        p.value(9, "Reset WinUtil settings", "Reset…");
    }
    pub(super) unsafe fn layout(&mut self, limit: i32) {
        let top = 66;
        let mut p = Panel { y: top, ..Default::default() };
        self.mix.clear();
        match self.page {
            HOME => self.settings_page(&mut p),
            DEVICES => self.battery_page(&mut p),
            DISPLAY => self.display_page(&mut p),
            AUDIO | AUDIO_LIST | MEDIA_LIST => self.audio_page(&mut p),
            LIGHT => {
                p.section("Lighting");
                p.toggle(1, "Turn off LEDs", !self.prefs.led_enabled);
                p.toggle(2, "Apply when Smooth starts", self.prefs.led_apply_at_startup);
                p.hint("Allow access once to control LEDs without running Smooth as administrator.");
                p.button(3, "Set up or refresh LED access…");
                p.button(4, "Remove LED access…");
            }
            MOUSE => mouse_build(&mut p),
            APPS => cpu_ui::build(&mut p),
            SHOT => shot_ui::build(&mut p),
            VIDEO => video::build(&mut p),
            CLIP => self.clipboard.build(&mut p),
            RESET => {
                p.gap(12);
                p.section("Restore default settings?");
                p.hint("This clears saved profiles and shortcuts.");
                p.hint("Clipboard history is kept.");
                p.gap(16);
                p.primary(1, "Reset settings");
                p.button(2, "Cancel")
            }
            MODULES => {
                let mut hits = [Hit::default(); HIT_COUNT];
                wu_hits(p.y, false, &mut hits);
                for (i, hit) in hits.iter().enumerate() {
                    let label = if i == FOOTER_INDEX {
                        "M27Q X power button in header".to_owned()
                    } else {
                        format!("{} {}", name(self.modules[hit.index].id), ["Off", "On", "Footer", "Reorder"][hit.action as usize])
                    };
                    p.add(hit.area, 100 + i as i32, Text, label, false)
                }
                self.mod_hits = hits.to_vec();
                p.gap(MODULE_COUNT as i32 * 48 + 55);
            }
            _ => {}
        }
        if self.page == MIXER {
            wu_mix_rows(p.y, (&mut self.mix as *mut Vec<Row>).cast(), mixer_row);
            for (i, row) in self.mix.iter().enumerate() {
                for (j, r) in [row.slider, row.mute, row.pin].into_iter().enumerate() {
                    if r.right <= r.left {
                        continue;
                    }
                    let k = i * 3 + j;
                    let mut desc = String::new();
                    unsafe extern "C" fn set(ctx: *mut c_void, label: *const u16) {
                        *(ctx as *mut String) = read(label)
                    }
                    wu_mix_name(k, (&mut desc as *mut String).cast(), set);
                    p.add(r, MIX + k as i32, Text, desc, false)
                }
            }
            p.gap(wu_mix_height());
        }
        let ideal = p.y + 28;
        self.height = limit.min(620);
        self.max_scroll = (ideal - self.height).max(0);
        self.scroll = self.scroll.min(self.max_scroll);
        self.clip = rect(232, top, 867, self.height + self.max_scroll - 16);
        for item in &mut p.items {
            if item.id < MIX && self.page != MODULES {
                item.r = panel::content(item.r);
            }
        }
        self.body = p;
    }
    pub(super) fn can_back(&self) -> bool {
        matches!(self.page, RESET | AUDIO_LIST | MEDIA_LIST | APPS | MODULES) || (self.page == CLIP && self.clipboard.has_detail()) || self.device_menu.is_some()
    }
    pub(super) unsafe fn draw(&self, visible: (i32, i32)) {
        let r = self.clip;
        let hover = if inside(r, self.hover) { self.hover } else { NIL };
        let focus = if self.keyboard { self.focus } else { 0 };
        wu_clip(&r);
        if self.page == MIXER {
            wu_mix_draw(self.mix.as_ptr(), self.mix.len(), r.top, -1)
        }
        if self.page == MODULES && self.mod_hits.len() == HIT_COUNT {
            wu_module_rows(&self.modules, self.mod_hits.as_slice().try_into().unwrap(), hover, self.move_mod.as_ref().map_or(null(), |v| v));
            let pill = self.mod_hits[FOOTER_INDEX].area;
            fill(rect(796, pill.top + 10, 836, pill.top + 30), 10., if self.power { 9 } else { 5 });
            wu_circle(if self.power { 826. } else { 806. }, (pill.top + 20) as f32, 6., 16);
        }
        for item in &self.body.items {
            if item.r.bottom <= visible.0 || item.r.top >= visible.1 {
                continue;
            }
            let focused = focus != 0 && item.id == focus;
            if self.page == MODULES || item.id >= MIX {
                if focused {
                    wu_round(&item.r, 5., 9, 1.5)
                }
            } else if self.page == VIDEO && video::draw(item, inside(item.r, hover), focused) || self.page == CLIP && self.clipboard.picture(item) {
                continue;
            } else {
                item.draw(item.id != 0 && inside(item.r, hover), focused)
            }
        }
        wu_clip(null());
    }
}
