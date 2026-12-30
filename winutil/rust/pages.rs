//! Page construction. All dimensions below are device-independent pixels.
use super::*;
use Style::{Button, Card, Hint, Icon, Text};
const GLYPHS: [&str; 6] = ["Auto", "\u{e962}", "\u{e7f6}", "\u{e765}", "\u{e7fc}", "\u{e83f}"];
fn name(id: i32) -> String {
    read(ModuleName(id))
}
fn glyph(id: i32) -> String {
    read(ModuleGlyph(id))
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
unsafe extern "C" fn mouse_item(ctx: *mut c_void, r: *const RECT, _: i32, label: *const u16) {
    let p = &mut *(ctx as *mut Panel);
    p.add(*r, MOUSE_CONTROL + p.items.len() as i32, Text, read(label), false)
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
            LOOK => "Appearance".into(),
            MODULES => "Modules".into(),
            RESET => "Reset WinUtil".into(),
            AUDIO_LIST => "Audio applications".into(),
            MEDIA_LIST => "Media players".into(),
            id => name(id),
        }
    }
    fn dashboard(&self, p: &mut Panel) {
        let top = p.y;
        p.add(rect(18, top, 245, top + 39), 0, Style::Heading, "Display brightness", false);
        p.add(rect(263, top + 2, 342, top + 39), 31, Button, self.primary(false).map_or_else(|| "Display".to_string(), |i| format!("{} / {}", i + 1, self.brightness.len())), false);
        p.gap(45);
        if let Some(i) = self.primary(false) {
            let b = &self.brightness[i];
            p.slider(32, &b.label, b.value, 100)
        } else {
            p.value(33, "Brightness", if self.fetching { "Reading…" } else { "Unavailable" })
        }
        let pinned: Vec<_> = self.devices.iter().enumerate().filter(|(_, d)| self.pins.contains(&d.id)).collect();
        for chunk in pinned.chunks(5) {
            for (j, &(i, d)) in chunk.iter().enumerate() {
                let width = 324 / chunk.len() as i32;
                let x = 18 + width * j as i32;
                p.add(rect(x, p.y, x + width - 2, p.y + 52), 100 + i as i32, Button, level(d), false);
                p.items.last_mut().unwrap().value = device_icon(d, self.icons[i]).into();
            }
            p.gap(60)
        }
        p.gap(9);
        self.settings_page(p)
    }
    fn battery_page(&self, p: &mut Panel) {
        if let Some(i) = self.device_menu.filter(|i| *i < self.devices.len()) {
            let d = &self.devices[i];
            p.section(&d.name);
            p.hint(format!("{}   ·   {}", d.transport, d.provider));
            p.toggle(10, "Pin to home", self.pins.contains(&d.id));
            p.button(11, "Move to top");
            p.gap(8);
            p.section("Device icon");
            for (n, icon) in GLYPHS.iter().enumerate() {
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
            p.add(rect(18, y, 342, y + 70), 100 + i as i32, Card, &d.name, self.pins.contains(&d.id));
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
        let capturing = shortcut::wu_capturing();
        if self.page == HOME {
            p.section("Shortcuts");
            p.detailed_toggle(3, "Menu shortcut", "Open WinUtil from anywhere with a keyboard shortcut", prefs.menu_hotkey_enabled);
            if prefs.menu_hotkey_enabled {
                p.button(4, if capturing { "Press keys, then release…".into() } else { menu.label() })
            }
            p.gap(10);
            p.section("Maintenance");
            split(p, 5, "Import settings", "Export settings", false);
            p.button(9, "Reset to defaults…");
            p.section("M27Q X power");
            p.value(7, "Shortcut", if capturing { "Press keys…".into() } else { sleep.label() });
            if prefs.sleep[0] != 0 {
                p.button(8, "Clear shortcut")
            }
        }
    }
    pub(super) unsafe fn layout(&mut self, limit: i32) {
        let top = 66;
        let mut p = Panel { y: top - self.scroll, ..Default::default() };
        self.mix.clear();
        match self.page {
            HOME => self.dashboard(&mut p),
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
            MOUSE => {
                wu_mouse_build(p.y, (&mut p as *mut Panel).cast(), mouse_item);
                p.gap(600)
            }
            APPS => cpu_ui::build(&mut p),
            SHOT => shot_ui::build(&mut p),
            VIDEO => video::build(&mut p),
            CLIP => self.clipboard.build(&mut p),
            LOOK => self.appearance(&mut p),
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
                        "Sleep button in footer".to_owned()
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
        let ideal = p.y + self.scroll + 28;
        self.height = limit.min(620);
        self.max_scroll = (ideal - self.height).max(0);
        if self.scroll > self.max_scroll {
            self.scroll = self.max_scroll;
            self.layout(limit);
            return;
        }
        self.clip = rect(232, top, 867, self.height - 16);
        for item in &mut p.items {
            if item.id < MIX && !matches!(self.page, MODULES | LOOK) {
                item.r = panel::content(item.r);
            }
        }
        self.body = p;
        let mut fixed = Panel::default();
        fixed.add(rect(12, 15, 106, 58), SMOOTH, Button, "Smooth", false);
        fixed.add(rect(110, 15, 204, 58), WINUTIL, Button, "WinUtil", true);
        let mut nav = vec![(HOME, "Home".to_owned(), "\u{e80f}".to_owned())];
        for m in self.modules.iter().filter(|m| m.mode == 1) {
            nav.push((m.id, name(m.id), glyph(m.id)));
        }
        for (page, label, icon) in [(LOOK, "Appearance", "\u{e771}"), (MODULES, "Modules", "\u{e71d}")] {
            nav.push((page, label.into(), icon.into()));
        }
        let pitch = ((self.height - 122) / nav.len() as i32).min(40);
        let current = match self.page {
            AUDIO_LIST | MEDIA_LIST => AUDIO,
            RESET => HOME,
            x => x,
        };
        for (i, (page, label, icon)) in nav.into_iter().enumerate() {
            let y = 66 + i as i32 * pitch;
            fixed.add(rect(12, y + 1, 204, y + pitch - 2), OVER + 100 + page, Button, label, page == current);
            fixed.items.last_mut().unwrap().value = icon;
        }
        if matches!(self.page, RESET | AUDIO_LIST | MEDIA_LIST | APPS | MOUSE) || (self.page == CLIP && self.clipboard.has_detail()) || self.device_menu.is_some() || self.menu != 0 {
            fixed.add(rect(774, 20, 808, 54), BACK, Icon, "\u{e72b}", false);
        }
        fixed.add(rect(820, 20, 854, 54), CLOSE, Icon, "\u{e711}", false);
        let footer: Vec<_> = self.modules.iter().filter(|v| v.mode == 2).collect();
        let n = footer.len() as i32;
        let pitch = (180 / n.max(1)).min(36);
        let y = self.height - 48;
        for (i, m) in footer.iter().enumerate() {
            let x = 16 + i as i32 * pitch;
            fixed.add(rect(x, y, x + pitch, y + 34), OVER + 100 + m.id, Icon, glyph(m.id), self.page == m.id);
        }
        if self.power {
            fixed.add(rect(166, 20, 200, 54), POWER, Icon, "\u{e7e8}", self.power_busy);
        }
        self.fixed = fixed;
    }
    pub(super) unsafe fn paint(&self, dc: HDC, path: Option<&str>) -> bool {
        if composition::present(self.h, path, &self.look, || self.draw()) {
            return true;
        }
        if !wu_begin(self.h, dc) {
            return false;
        }
        wu_clear(0);
        self.draw();
        let ok = path.is_none_or(|v| {
            let buf = wide(v);
            wu_preview(buf.as_ptr(), buf.len() - 1)
        });
        wu_end();
        ok
    }
    unsafe fn draw(&self) {
        let r = self.clip;
        let hover = if inside(r, self.hover) { self.hover } else { NIL };
        let focus = if self.keyboard { self.focus } else { 0 };
        // Long, virtualised lists still paint just their viewport.
        let strip = composition::active() && !self.preview && self.max_scroll > 0 && self.max_scroll + self.height < 3000 && !matches!(self.page, MOUSE | MODULES | MIXER | MEDIA_LIST);
        if !strip {
            wu_clip(&r);
        }
        if self.page == MOUSE {
            wu_mouse_draw(hover, r)
        }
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
            if !strip && (item.r.bottom <= r.top || item.r.top >= r.bottom) {
                continue;
            }
            let focused = focus != 0 && item.id == focus;
            if self.page == MODULES || item.id >= MIX {
                if focused {
                    wu_round(&item.r, 5., 9, 1.5)
                }
            } else if self.page == VIDEO && video::draw(item, inside(item.r, hover), focused) || self.page == CLIP && self.clipboard.picture(item) {
                continue;
            } else if self.page == HOME && (100..1000).contains(&item.id) {
                fill(item.r, 9., if inside(item.r, hover) { 3 } else { 2 });
                text(&item.value, rect(item.r.left, item.r.top + 2, item.r.right, item.r.top + 29), 7, 9, 1);
                text(&item.text, rect(item.r.left, item.r.top + 27, item.r.right, item.r.bottom), 3, 6, 1);
                if focused {
                    wu_round(&item.r, 9., 9, 1.)
                }
            } else {
                item.draw(item.id != 0 && inside(item.r, hover), focused)
            }
        }
        if strip {
            composition::record(composition::Draw::Scroll(r, self.page, self.scroll, self.max_scroll));
        }
        if self.max_scroll > 0 && !strip {
            let h = r.bottom - r.top - 6;
            let len = (h * h / (h + self.max_scroll)).max(18);
            let y = r.top + 3 + (h - len) * self.scroll / self.max_scroll;
            fill(rect(861, y, 864, y + len), 1.5, 5)
        }
        if !strip {
            wu_clip(null());
        }
        wu_line(216., 16., 216., (self.height - 16) as f32, 4, 1.);
        text(&self.title(), rect(242, 16, 766, 58), 0, 6, 0);
        for item in &self.fixed.items {
            let hover = inside(item.r, self.hover);
            if matches!(item.id, SMOOTH | WINUTIL) {
                let r = item.r;
                if hover || item.selected {
                    fill(r, 12., 2)
                }
                if focus == item.id {
                    wu_round(&r, 12., 9, 1.)
                }
                if item.id == WINUTIL {
                    wu_round(&rect(r.left + 8, 29, r.left + 26, 42), 3., 9, 1.8);
                    fill(rect(r.left + 12, 43, r.left + 22, 45), 1., 9);
                } else {
                    for i in 0..4 {
                        let (x, y) = (r.left + 8 + (i % 2) * 10, 27 + (i / 2) * 10);
                        fill(rect(x, y, x + 8, y + 8), if item.selected { 2. } else { 3.5 }, if i == 0 || i == 3 { 9 } else { 17 });
                    }
                }
                text(&item.text, rect(r.left + 30, r.top, r.right, r.bottom), 5, 6, 0);
            } else if item.style == Button {
                let r = item.r;
                if item.selected && !composition::record(composition::Draw::Ring(r)) {
                    wu_round(&r, 12., 9, 2.);
                }
                if hover && !composition::record(composition::Draw::Hover(r, 12.)) {
                    fill(r, 12., 2);
                }
                if focus == item.id {
                    wu_round(&r, 12., 9, 1.)
                }
                text(&item.value, rect(23, r.top, 41, r.bottom), 6, if item.selected { 9 } else { 7 }, 1);
                text(&item.text, rect(52, r.top, 199, r.bottom), if item.selected { 1 } else { 5 }, 6, 0);
            } else {
                item.draw(hover, focus == item.id);
                if hover && item.id >= OVER + 100 {
                    let x = (item.r.left - 43).clamp(4, 82);
                    let tip = rect(x, item.r.top - 32, x + 130, item.r.top - 4);
                    fill(tip, 10., 3);
                    text(&name(item.id - OVER - 100), tip, 3, 6, 1);
                }
            }
        }
    }
}
