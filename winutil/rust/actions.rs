use super::*;
pub(super) unsafe fn choose(h: HWND, options: &[String], index: usize, point: POINT) -> Option<usize> {
    let menu = CreatePopupMenu();
    if menu.is_null() {
        return None;
    }
    for (i, s) in options.iter().enumerate() {
        AppendMenuW(menu, if i == index { MF_CHECKED } else { 0 }, i + 1, wide(&s.replace('&', "&&")).as_ptr());
    }
    panel::modal(h, true);
    let n = TrackPopupMenu(menu, TPM_NONOTIFY | TPM_RETURNCMD, point.x, point.y, 0, h, null());
    DestroyMenu(menu);
    panel::modal(h, false);
    (n as usize).checked_sub(1)
}
impl Shell {
    pub(super) unsafe fn finish_chord(&mut self, accept: bool) {
        let (mut menu, mut sleep) = self.chords();
        if shortcut::wu_finish_capture(accept, &mut menu, &mut sleep, self.prefs.menu_hotkey_enabled) {
            self.prefs.menu = menu.keys;
            self.prefs.menu_hotkey_modifiers = menu.mods;
            self.prefs.sleep = sleep.keys;
            self.prefs.sleep_hotkey_modifiers = sleep.mods;
            self.changed()
        }
    }
    pub(super) fn commit_step(&mut self) {
        if self.edit == 5 {
            if let Ok(step) = self.input.parse::<i32>() {
                self.volume.step = step.clamp(1, 100);
                self.prefs.volume_step = self.volume.step;
                self.changed()
            }
            self.edit = 0;
            self.input.clear()
        }
    }
    unsafe fn add_profile(&mut self) -> &'static str {
        let v = &self.volume;
        if v.name.is_empty() || v.up.key == 0 || v.down.key == 0 {
            return "Choose an app and both hotkeys.";
        }
        if v.up == v.down {
            return "Choose two different hotkeys.";
        }
        for p in &self.extra.profiles {
            if p.name.eq_ignore_ascii_case(&v.name) {
                return "This application is already configured.";
            }
            if [p.up, p.down].iter().any(|b| *b == v.up || *b == v.down) {
                return "Shortcut already assigned.";
            }
        }
        self.extra.profiles.push(v.clone());
        if !self.register() {
            self.extra.profiles.pop();
            self.register();
            return "Shortcut is already in use.";
        }
        self.volume = Volume { step: self.prefs.volume_step, ..Default::default() };
        self.changed();
        "Profile saved."
    }
    unsafe fn audio_action(&mut self, id: i32) {
        self.commit_step();
        match id {
            1 => self.navigate(AUDIO_LIST),
            2 | 3 => {
                if audio::wu_audio_capture(self.h) {
                    self.edit = id
                }
            }
            4 | 6 => {
                self.volume.step = (self.volume.step + id - 5).clamp(1, 100);
                self.prefs.volume_step = self.volume.step;
                self.changed()
            }
            5 => {
                self.edit = 5;
                self.input.clear()
            }
            7 => self.audio_status = self.add_profile().into(),
            8 => {
                self.prefs.media_keys_enabled ^= true;
                if !self.register() {
                    self.prefs.media_keys_enabled ^= true;
                    self.register();
                }
                self.changed()
            }
            9 => self.navigate(MEDIA_LIST),
            100.. => {
                let i = (id - 100) as usize;
                if i < self.extra.profiles.len() {
                    self.extra.profiles.remove(i);
                    self.register();
                    self.changed()
                }
            }
            _ => {}
        }
    }
    unsafe fn choose_device(&mut self, id: i32) {
        if id >= 100 {
            self.device_menu = Some((id - 100) as usize);
            self.scroll = 0;
            self.focus = 0;
            return;
        }
        match id {
            1 | 14 => devices::winutil_monitor_refresh(),
            2 => self.prefs.notify_battery_full ^= true,
            3 => self.prefs.notify_battery_low ^= true,
            4 => {
                battery::wu_devices_priority(null(), 0);
            }
            15 => self.device_menu = None,
            _ => {
                let Some(i) = self.device_menu else { return };
                let Some(d) = self.devices.get(i) else { return };
                match id {
                    10 => {
                        if let Some(n) = self.pins.iter().position(|v| *v == d.id) {
                            self.pins.remove(n);
                        } else {
                            self.pins.push(d.id.clone());
                        }
                    }
                    11..=13 => {
                        battery::wu_devices_priority(wide(&d.id).as_ptr(), [0, -1, 1][(id - 11) as usize]);
                    }
                    20..=25 => {
                        self.icons[i] = (id - 20) as usize;
                        self.publish_devices();
                        WritePrivateProfileStringW(w!("DeviceIcons"), icon_key(&d.id).as_ptr(), wide(&(id - 20).to_string()).as_ptr(), self.ini.as_ptr());
                    }
                    _ => {}
                }
            }
        }
        self.changed()
    }
    unsafe fn reset(&mut self) {
        let h = self.h;
        for section in [w!("DeviceIcons"), w!("Mixer"), w!("Modules")] {
            WritePrivateProfileStringW(section, null(), null(), self.ini.as_ptr());
        }
        self.prefs = Settings { led_apply_at_startup: true, opacity: 100, menu_hotkey_modifiers: 3, menu: [68, 0, 0], volume_step: 2, ..Default::default() };
        self.extra = Extra::default();
        self.volume = Volume { step: 2, ..Default::default() };
        self.pins.clear();
        self.main_display.clear();
        self.icons.fill(0);
        wu_modules(&mut self.modules, self.ini.as_ptr(), &mut self.power, false);
        self.bind();
        self.register();
        wu_mouse(h, self.ini.as_ptr(), 3, 0);
        battery::wu_devices_priority(null(), 0);
        cpu::reset(h);
        shot::reset_preferences();
        self.save();
        self.navigate(HOME)
    }
    unsafe fn general(&mut self, id: i32) {
        match id {
            3 => {
                self.prefs.menu_hotkey_enabled ^= true;
                if !self.bind() {
                    self.prefs.menu_hotkey_enabled ^= true;
                    self.bind();
                    notice(self.h, "Shortcut", "Choose another shortcut.", NIIF_WARNING)
                }
            }
            4 => {
                shortcut::wu_capture(self.h, false);
            }
            5 | 6 => {
                self.save();
                PostMessageW(self.h, WM_APP + 218, id as _, 0);
            }
            7 => {
                shortcut::wu_capture(self.h, true);
            }
            8 => {
                self.prefs.sleep = [0; 3];
                self.prefs.sleep_hotkey_modifiers = 0;
                self.bind();
            }
            9 => self.navigate(RESET),
            _ => {}
        }
        self.changed()
    }
    pub(super) unsafe fn activate(&mut self, id: i32, value: i32, pt: POINT) {
        if id <= 0 || self.preview {
            return;
        }
        let h = self.h;
        if self.page == LOOK && id != 50 {
            self.finish_font();
        }
        if id >= MOUSE_CONTROL {
            let result = wu_mouse_click(h, pt, self.clip, self.keyboard);
            if result == 2 {
                self.focus = 0;
                self.scroll = 0
            }
            if result == 4 {
                PostMessageW(h, WM_APP + 219, 0, 0);
            }
        } else if id >= MIX {
            wu_mix_activate(h, (id - MIX) as usize, value * 2);
        } else if id >= OVER {
            match id {
                SMOOTH => {
                    self.hide();
                    app::send(Event::Smooth);
                    return;
                }
                WINUTIL => self.navigate(HOME),
                BACK => self.back(),
                POWER => self.sleep(),
                CLOSE => {
                    self.hide();
                    return;
                }
                _ if id >= OVER + 100 => self.navigate(id - OVER - 100),
                _ => self.navigate(id - OVER),
            }
        } else {
            let mut pos = POINT { x: self.px(pt.x) + composition::padding(), y: self.px(pt.y) + composition::padding() };
            ClientToScreen(h, &mut pos);
            match self.page {
                HOME => match id {
                    31 => {
                        let indices: Vec<_> = self.brightness.iter().enumerate().filter(|(_, b)| b.value >= 0).map(|(i, _)| i).collect();
                        if let Some(j) = indices.iter().position(|i| Some(*i) == self.primary(false)) {
                            self.main_display = self.brightness[indices[(j + 1) % indices.len()]].device.clone();
                            self.changed()
                        } else {
                            self.fetch()
                        }
                    }
                    32 => {
                        if let Some(i) = self.primary(false) {
                            self.set_level(i, value)
                        }
                    }
                    33 => self.fetch(),
                    1..=9 => self.general(id),
                    100.. => {
                        self.navigate(DEVICES);
                        self.choose_device(id)
                    }
                    _ => {}
                },
                DEVICES => self.choose_device(id),
                DISPLAY => match id {
                    1 => monitor::command(h, if monitor::ui_status().1 { 4 } else { 3 }, 0, 0),
                    2 => monitor::command(h, 5, 0, 0),
                    5 => self.fetch(),
                    10..=15 => {
                        let field = id - 10;
                        let (opts, i) = monitor::options(field);
                        let selected = if value == 0 { choose(h, &opts, i, pos) } else { i.checked_add_signed(value as isize) };
                        if let Some(index) = selected {
                            monitor::command(h, 2, field, index)
                        }
                    }
                    100.. => self.set_level((id - 100) as usize, value),
                    _ => {}
                },
                LIGHT => {
                    if id == 1 {
                        self.prefs.led_enabled ^= true;
                        self.save();
                        if !led::run() {
                            self.prefs.led_enabled ^= true;
                            notice(h, "Lighting", "Set up LED access in Lighting and try again.", NIIF_WARNING)
                        }
                    } else if id == 2 {
                        self.prefs.led_apply_at_startup ^= true;
                    } else if matches!(id, 3 | 4) {
                        led::configure(h, id == 3);
                    }
                    self.changed()
                }
                AUDIO => self.audio_action(id),
                AUDIO_LIST | MEDIA_LIST => {
                    if id == 2 {
                        self.media(0)
                    } else {
                        let selected = self.apps.get((id - 100) as usize).map(|a| a.0.clone()).unwrap_or_default();
                        if self.page == MEDIA_LIST {
                            let old = std::mem::replace(&mut self.extra.strings[4], selected);
                            if !self.register() {
                                self.extra.strings[4] = old;
                                self.register();
                            }
                            self.changed()
                        } else {
                            self.volume.name = selected
                        }
                        self.audio_status.clear();
                        self.navigate(AUDIO)
                    }
                }
                CLIP => self.clipboard_action(id, pos),
                LOOK => self.set_look(id, value),
                RESET if id == 1 => self.reset(),
                RESET => self.navigate(HOME),
                MODULES => {
                    if let Some(hit) = self.mod_hits.get((id - 100) as usize).copied() {
                        let i = hit.index;
                        match hit.action {
                            4 => self.power ^= true,
                            3 if self.keyboard => {
                                wu_reorder(&mut self.modules, i as i32, i as i32 + value);
                            }
                            3 => {
                                self.move_mod = Some(Drag { original: i as i32, current: i as i32, offset: pt.y - hit.area.top, pointer: pt.y });
                                SetCapture(h);
                                SetTimer(h, 0x712a, 50, None);
                            }
                            mode => {
                                self.modules[i].mode = mode;
                            }
                        }
                        self.changed()
                    }
                }
                VIDEO | APPS | SHOT => {
                    PostMessageW(h, WM_APP + 220, id as _, value as _);
                    return;
                }
                _ => {}
            }
        }
        if IsWindowVisible(h) != 0 {
            self.rebuild()
        }
    }
}
