use super::*;
use windows_sys::Win32::{Devices::HumanInterfaceDevice::GUID_DEVINTERFACE_HID, Graphics::Dwm::*, System::SystemInformation::GetTickCount64};
unsafe extern "system" fn outside(code: i32, w: usize, l: isize) -> isize {
    if code >= 0 && matches!(w as u32, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN) && !video::pinned() && !panel::MODAL.get() && !shot::selection_active() {
        let h = OWNER.get();
        let mut r = RECT::default();
        if GetWindowRect(h, &mut r) != 0 {
            let pad = composition::padding();
            InflateRect(&mut r, -pad, -pad);
            if !inside(r, (*(l as *const MSLLHOOKSTRUCT)).pt) {
                PostMessageW(h, panel::HIDE, 0, 0);
            }
        }
    }
    CallNextHookEx(null_mut(), code, w, l)
}
thread_local! {static LEVEL:RefCell<Option<(String,i32)>>=const{RefCell::new(None)};}
unsafe extern "C" fn level(name: *const u16, value: i32) {
    LEVEL.replace(Some((read(name), value)));
}
unsafe extern "C" fn active() -> bool {
    with(|s| s.page == MOUSE && IsWindowVisible(s.h) != 0).unwrap_or(false)
}
impl Shell {
    unsafe fn create(&mut self, h: HWND) {
        self.h = h;
        OWNER.set(h);
        history::init(h);
        wu_theme(h, false);
        // The compositor owns the 28 DIP clip and rim.
        let rounded = DWMWCP_DONOTROUND;
        DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE as _, (&rounded as *const i32).cast(), 4);
        self.load();
        if !self.bind() {
            let menu = self.prefs.menu_hotkey_enabled;
            self.prefs.menu_hotkey_enabled = false;
            if !self.bind() {
                self.prefs.sleep = [0; 3];
                self.prefs.menu_hotkey_enabled = menu;
                if !self.bind() {
                    self.prefs.menu_hotkey_enabled = false
                }
            }
        }
        let filter = DEV_BROADCAST_DEVICEINTERFACE_W {
            dbcc_size: size_of::<DEV_BROADCAST_DEVICEINTERFACE_W>() as _,
            dbcc_devicetype: DBT_DEVTYP_DEVICEINTERFACE,
            dbcc_classguid: GUID_DEVINTERFACE_HID,
            ..Default::default()
        };
        self.hid = RegisterDeviceNotificationW(h, (&filter as *const DEV_BROADCAST_DEVICEINTERFACE_W).cast(), DEVICE_NOTIFY_WINDOW_HANDLE);
        cpu::initialize(h, &file());
        self.register();
        shot::initialize(h, &file());
        wu_mouse(h, self.ini.as_ptr(), 0, 0);
        if self.prefs.led_apply_at_startup && led::installed() {
            SetTimer(h, 5, 2500, None);
        }
    }
    unsafe fn destroy(&mut self) {
        let h = self.h;
        self.closing = true;
        self.hide();
        self.save();
        if !self.hid.is_null() {
            UnregisterDeviceNotification(self.hid);
        }
        shortcut::wu_unbind();
        audio::wu_audio_register(h, null(), 0, false);
        audio::wu_audio_release(h);
        wu_mouse(h, self.ini.as_ptr(), 2, 0);
        video::shutdown();
        cpu_ui::shutdown();
        cpu::shutdown();
        shot::shutdown();
        display::ShutdownDisplayBrightnessWorker();
        monitor::command(h, 7, 0, 0);
        devices::winutil_monitor_stop();
        wu_free(3);
        OWNER.set(null_mut());
        PostQuitMessage(0);
    }
    pub(super) fn px(&self, n: i32) -> i32 {
        (n * self.scale as i32 + 48) / 96
    }
    fn dip(&self, n: i32) -> i32 {
        n * 96 / self.scale.max(1) as i32
    }
    unsafe fn redraw(&self) {
        InvalidateRect(self.h, null(), 0);
    }
    pub(super) unsafe fn rebuild(&mut self) {
        let h = self.h;
        let mut pt = POINT::default();
        GetCursorPos(&mut pt);
        let monitor = if IsWindowVisible(h) != 0 { MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) } else { MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST) };
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as _, ..Default::default() };
        GetMonitorInfoW(monitor, &mut info);
        let r = info.rcWork;
        for _ in 0..2 {
            let dpi = GetDpiForWindow(h).max(96);
            let fit = ((r.right - r.left) * 96 / 904).max(1) as u32;
            self.scale = dpi.min(fit);
            self.layout(self.dip(r.bottom - r.top) - 24);
            let pad = composition::set_padding(self.px(42));
            let width = self.px(880) + 2 * pad;
            let height = self.px(self.height) + 2 * pad;
            SetWindowPos(h, HWND_TOPMOST, r.left + (r.right - r.left - width) / 2, r.top + (r.bottom - r.top - height) / 2, width, height, SWP_NOACTIVATE);
            if dpi == GetDpiForWindow(h) {
                break;
            }
        }
        self.redraw()
    }
    pub(super) unsafe fn hide(&mut self) {
        if !self.hook.is_null() {
            UnhookWindowsHookEx(self.hook);
            self.hook = null_mut()
        }
        self.commit_step();
        self.end_drag(false);
        self.leave();
        devices::demand(1, false);
        ShowWindow(self.h, SW_HIDE);
        self.body = Panel::default();
        self.fixed = Panel::default();
        self.page = HOME;
        self.focus = 0;
        wu_free(1);
    }
    unsafe fn show(&mut self, page: i32, keyboard: bool) {
        if IsWindowVisible(self.h) != 0 && self.page == page {
            self.hide();
            return;
        }
        self.keyboard = keyboard;
        self.devices();
        devices::demand(1, true);
        self.navigate(page);
        self.opened = GetTickCount64();
        ShowWindow(self.h, SW_SHOW);
        SetForegroundWindow(self.h);
        SetFocus(self.h);
        if self.hook.is_null() {
            self.hook = SetWindowsHookExW(WH_MOUSE_LL, Some(outside), GetModuleHandleW(null()), 0)
        }
        if keyboard {
            self.next(false)
        }
    }
    unsafe fn update(&mut self) {
        if IsWindowVisible(self.h) != 0 {
            self.rebuild()
        }
    }
    unsafe fn next(&mut self, reverse: bool) {
        let controls: Vec<_> = self.body.items.iter().chain(&self.fixed.items).filter(|i| i.id > 0).collect();
        let n = controls.len();
        if n == 0 {
            return;
        }
        let pos = controls.iter().position(|v| v.id == self.focus);
        let item = controls[if reverse { (pos.unwrap_or(0) + n - 1) % n } else { pos.map_or(0, |v| (v + 1) % n) }];
        self.focus = item.id;
        self.keyboard = true;
        let r = item.r;
        // A window title is visible to other applications. Keep clipboard
        // payloads and search text out of it.
        let label = if self.page == CLIP && (item.id == 2 || item.id >= 100 && item.id < OVER) {
            format!("WinUtil - Clipboard {}", item.value)
        } else {
            format!("WinUtil - {} {} {}", self.title(), item.text, item.value)
        };
        if item.id < OVER || item.id >= MIX {
            self.scroll = (self.scroll + (r.top - self.clip.top).min(0) + (r.bottom - self.clip.bottom).max(0)).clamp(0, self.max_scroll)
        }
        SetWindowTextW(self.h, wide(&label).as_ptr());
        self.rebuild()
    }
    unsafe fn key(&mut self, k: u16) {
        self.keyboard = true;
        if self.page == VIDEO && video::key(k) {
            self.rebuild();
            return;
        }
        if self.page == CLIP && self.clipboard.has_detail() && (k == VK_DELETE || k == VK_C && GetKeyState(VK_CONTROL as _) < 0) {
            self.clipboard_action(if k == VK_DELETE { 7 } else { 6 }, NIL);
            self.rebuild();
            return;
        }
        if self.page == CLIP && self.clipboard.searching {
            match k {
                VK_ESCAPE | VK_RETURN => self.clipboard.searching = false,
                VK_TAB => {
                    self.clipboard.searching = false;
                    self.next(GetKeyState(VK_SHIFT as _) < 0);
                    return;
                }
                VK_BACK => {
                    self.clipboard.query.pop();
                }
                VK_DELETE => self.clipboard.query.clear(),
                _ => return,
            }
            self.scroll = 0;
            self.rebuild();
            return;
        }
        if let Some(input) = &mut self.font_edit {
            match k {
                VK_ESCAPE => self.font_edit = None,
                VK_RETURN => self.finish_font(),
                VK_TAB => {
                    self.finish_font();
                    self.next(GetKeyState(VK_SHIFT as _) < 0);
                    return;
                }
                VK_BACK => {
                    input.pop();
                }
                VK_DELETE => input.clear(),
                _ => return,
            }
            self.rebuild();
            return;
        }
        if self.edit == 5 {
            match k {
                VK_ESCAPE => self.edit = 0,
                VK_RETURN => self.commit_step(),
                VK_BACK => {
                    self.input.pop();
                }
                VK_0..=VK_9 | VK_NUMPAD0..=VK_NUMPAD9 if self.input.len() < 3 => self.input.push((b'0' + (k & 15) as u8) as char),
                _ => {}
            }
            self.rebuild();
            return;
        }
        match k {
            VK_ESCAPE if self.move_mod.is_some() || self.drag != 0 => self.end_drag(false),
            VK_ESCAPE | VK_BACK => self.back(),
            VK_TAB | VK_UP | VK_DOWN => self.next(k == VK_UP || (k == VK_TAB && GetKeyState(VK_SHIFT as _) < 0)),
            VK_SPACE | VK_RETURN | VK_LEFT | VK_RIGHT => {
                let delta = match k {
                    VK_LEFT => -1,
                    VK_RIGHT => 1,
                    _ => 0,
                };
                let Some(i) = self.body.items.iter().chain(&self.fixed.items).find(|v| v.id == self.focus && v.id > 0) else {
                    self.next(false);
                    return;
                };
                let r = i.r;
                let pt = POINT { x: (r.left + r.right) / 2, y: (r.top + r.bottom) / 2 };
                let value = if i.style == Style::Slider {
                    (i.pos + delta).clamp(0, i.max)
                } else if delta != 0 && i.id < MIX && !(self.page == DISPLAY && (10..=15).contains(&i.id) || self.page == MODULES && i.id < OVER || (self.page == APPS && cpu_ui::adjustable(i.id))) {
                    self.next(delta < 0);
                    return;
                } else {
                    delta
                };
                self.activate(i.id, value, pt)
            }
            _ => {}
        }
    }
    unsafe fn end_drag(&mut self, commit: bool) {
        if let Some(d) = self.move_mod.take() {
            KillTimer(self.h, 0x712a);
            if !commit {
                wu_reorder(&mut self.modules, d.current, d.original);
            }
            self.changed()
        }
        self.drag = 0;
        if GetCapture() == self.h {
            ReleaseCapture();
        }
    }
    unsafe fn reorder(&mut self, y: i32) {
        if let Some(d) = &mut self.move_mod {
            d.pointer = y;
            let pitch = self.mod_hits[4].area.top - self.mod_hits[0].area.top;
            let index = ((y - d.offset - self.mod_hits[0].area.top + pitch / 2) / pitch).clamp(0, MODULE_COUNT as i32 - 1);
            if wu_reorder(&mut self.modules, d.current, index) {
                d.current = index
            }
            self.rebuild()
        }
    }
    unsafe fn pointer(&mut self, msg: u32, pt: POINT) {
        self.keyboard = false;
        self.hover = pt;
        if msg == WM_MOUSEMOVE {
            let mut track = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as _, dwFlags: TME_LEAVE, hwndTrack: self.h, dwHoverTime: 0 };
            TrackMouseEvent(&mut track);
            if self.move_mod.is_some() {
                self.reorder(pt.y);
                return;
            }
            if self.drag == 0 {
                self.redraw();
                return;
            }
        }
        let hit = self.fixed.items.iter().chain(self.body.items.iter().filter(|_| inside(self.clip, pt))).find(|v| v.id > 0 && inside(v.r, pt));
        let item = if self.drag != 0 { self.body.items.iter().find(|i| i.id == self.drag) } else { hit };
        if let Some(i) = item {
            self.focus = i.id;
            let value = if i.style == Style::Slider {
                if self.drag == 0 && pt.x < i.r.right - 236 {
                    return;
                }
                self.drag = i.id;
                SetCapture(self.h);
                i.point_value(pt.x)
            } else {
                0
            };
            self.activate(i.id, value, pt)
        }
    }
}

impl Shell {
    unsafe fn timer(&mut self, id: usize) {
        let h = self.h;
        match id {
            5 | 8 => {
                KillTimer(h, id);
                if id == 5 || !self.prefs.led_enabled {
                    led::run();
                }
            }
            6 => self.save(),
            9 => audio::wu_audio_release(h),
            18 => cpu::poll(),
            0x5d31 => {
                monitor::command(h, 5, 0, 0);
                self.update()
            }
            0x712a => {
                if let Some(d) = &self.move_mod {
                    let y = d.pointer;
                    let delta = if y < self.clip.top + 22 {
                        -12
                    } else if y > self.clip.bottom - 22 {
                        12
                    } else {
                        0
                    };
                    let new = (self.scroll + delta).clamp(0, self.max_scroll);
                    if new != self.scroll {
                        self.scroll = new;
                        self.rebuild();
                        self.reorder(y)
                    }
                }
            }
            _ => {}
        }
    }
    unsafe fn result(&mut self, m: u32, w: usize, l: isize) {
        let h = self.h;
        match m {
            BRIGHT_READY if self.generation == w as u32 => {
                self.fetching = false;
                self.brightness = BRIGHT.lock().unwrap().take().unwrap_or_default();
            }
            POWER_READY => {
                self.power_busy = false;
                match POWER_RESULT.lock().unwrap().take() {
                    Some(Ok(route)) => {
                        self.prefs.m27_qxpower_off ^= true;
                        self.prefs.m27_qxoutput_mask = route.mask;
                        self.extra.strings[2] = route.name;
                        self.extra.strings[3] = route.edid;
                        self.changed()
                    }
                    Some(Err(e)) => notice(h, "Monitor power", &e, NIIF_WARNING),
                    None => {}
                }
            }
            history::OPEN => {
                if self.page != CLIP || IsWindowVisible(h) == 0 {
                    self.show(CLIP, false)
                }
            }
            history::CHANGED if self.page == CLIP => {
                if w == 0 {
                    self.clipboard.reload()
                } else {
                    self.clipboard.status = "Could not save this entry";
                }
            }
            MEDIA_READY => {
                if let Some((g, apps)) = MEDIA.lock().unwrap().take() {
                    if self.media_request == g {
                        self.media_loading = false;
                        if self.page == MEDIA_LIST {
                            self.apps = apps
                        }
                    }
                }
            }
            _ => match m - WM_APP {
                221 => {
                    self.show(w as i32, false);
                    return;
                }
                2 => self.devices(),
                20 if matches!(self.edit, 2 | 3) => {
                    audio::wu_audio_capture(null_mut());
                    let b = Binding { mods: w as _, key: l as _ };
                    if b.key != VK_ESCAPE as u32 {
                        if audio::wu_audio_probe(h, b.mods, b.key) {
                            if self.edit == 2 {
                                self.volume.up = b
                            } else {
                                self.volume.down = b
                            }
                        } else {
                            self.audio_status = "Shortcut unavailable.".into()
                        }
                    }
                    self.edit = 0
                }
                21 => {
                    if let Some(p) = self.extra.profiles.get(w) {
                        audio::adjust(h, p.name.to_lowercase(), if l < 0 { -p.step } else { p.step });
                    }
                }
                24 => {
                    if !shot::capture_media_hotkey(w as _) {
                        self.media(w as _)
                    }
                }
                131 => {
                    monitor::command(h, 6, 0, 0);
                    if self.page != DISPLAY {
                        monitor::command(h, 1, 0, 0)
                    }
                }
                165 => self.finish_chord(w != 0),
                166 => self.show(HOME, true),
                168 => self.sleep(),
                211 => {
                    if w != 0 {
                        self.scroll = 0;
                        self.focus = 0
                    }
                }
                212 => {
                    self.hide();
                    return;
                }
                213 => {
                    RESTART.set(true);
                    PostMessageW(h, WM_CLOSE, 0, 0);
                    return;
                }
                _ => return,
            },
        }
        self.update()
    }
    unsafe fn dispatch(&mut self, h: HWND, msg: u32, w: usize, l: isize) -> Option<isize> {
        if self.closing {
            return None;
        }

        let pt = POINT { x: self.dip(l as i16 as i32 - composition::padding()), y: self.dip((l >> 16) as i16 as i32 - composition::padding()) };
        let mouse = wu_mouse_input(msg, w, l, pt, self.page == MOUSE, level);
        if let Some((name, v)) = LEVEL.take() {
            if let Some(b) = self.brightness.iter_mut().find(|b| b.device == name) {
                b.value = v
            }
        }
        if mouse & 4 != 0 && GetCapture() == h {
            ReleaseCapture();
        }
        if mouse & 2 != 0 {
            self.update()
        }
        if mouse & 1 != 0 {
            return Some(0);
        }
        if self.page == MIXER {
            let mix = wu_mix_input(h, msg, w, pt.x, pt.y, self.mix.as_ptr(), self.mix.len(), self.clip.top, self.clip.bottom);
            if mix & 4 != 0 {
                self.keyboard = false
            }
            if mix & 2 != 0 {
                self.update()
            }
            if mix & 1 != 0 {
                self.redraw();
                return Some(0);
            }
        }
        match msg {
            WM_NCHITTEST if composition::padding() > 0 => {
                let mut p = POINT { x: l as i16 as i32, y: (l >> 16) as i16 as i32 };
                ScreenToClient(h, &mut p);
                let pad = composition::padding();
                let mut bounds = RECT::default();
                GetClientRect(h, &mut bounds);
                InflateRect(&mut bounds, -pad, -pad);
                return Some(if inside(bounds, p) { HTCLIENT as isize } else { HTTRANSPARENT as isize });
            }
            WM_CREATE => self.create(h),
            WM_DESTROY => self.destroy(),
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(h, &mut ps);
                self.paint(dc, None);
                EndPaint(h, &ps);
            }
            WM_ERASEBKGND => return Some(1),
            WM_ACTIVATEAPP | WM_ACTIVATE if self.page != VIDEO && w as u16 == 0 && IsWindowVisible(h) != 0 && !panel::MODAL.get() && !shot::selection_active() => self.hide(),
            WM_TIMER => self.timer(w),
            WM_LBUTTONDOWN | WM_MOUSEMOVE => self.pointer(msg, pt),
            WM_LBUTTONUP | WM_CAPTURECHANGED | WM_CANCELMODE => {
                self.end_drag(msg == WM_LBUTTONUP);
                self.update()
            }
            0x2a3 => {
                self.hover = NIL;
                self.redraw()
            }
            WM_MOUSEWHEEL if self.drag == 0 && self.move_mod.is_none() => {
                self.scroll = (self.scroll - 56 * (w >> 16) as i16 as i32 / 120).clamp(0, self.max_scroll);
                self.rebuild()
            }
            WM_CHAR if self.page == VIDEO => {
                if video::character(w as u32) {
                    self.rebuild()
                }
            }
            WM_CHAR if self.page == CLIP && self.clipboard.searching => {
                if let Some(c) = char::from_u32(w as u32).filter(|c| !c.is_control()) {
                    if self.clipboard.query.chars().count() < 256 {
                        self.clipboard.query.push(c);
                        self.scroll = 0;
                        self.rebuild();
                    }
                }
            }
            WM_CHAR if self.font_edit.is_some() => {
                if let Some(c) = char::from_u32(w as u32).filter(|c| !c.is_control()) {
                    let s = self.font_edit.as_mut().unwrap();
                    if s.chars().count() < 64 {
                        s.push(c);
                        self.rebuild();
                    }
                }
            }
            WM_KEYDOWN => self.key(w as _),
            WM_APPCOMMAND => {
                let cmd = (l >> 16) & 0xfff;
                if (8..=14).contains(&cmd) {
                    let key = VK_VOLUME_MUTE as u32 + (cmd - 8) as u32;
                    if shot::capture_media_hotkey(key) {
                        return Some(1);
                    }
                    if cmd <= 10 && matches!(self.edit, 2 | 3) {
                        PostMessageW(h, WM_APP + 20, audio::mods() as _, key as _);
                        return Some(1);
                    }
                }
                return None;
            }
            WM_HOTKEY => match w {
                0x5d01 => self.show(HOME, true),
                0x5d02 => self.sleep(),
                0x6a10.. => self.result(WM_APP + 21, (w - 0x6a10) / 2, if w.is_multiple_of(2) { 1 } else { -1 }),
                _ => {}
            },
            WM_DEVICECHANGE => devices::winutil_monitor_refresh(),
            WM_POWERBROADCAST => {
                match w as u32 {
                    PBT_APMSUSPEND => {
                        KillTimer(h, 8);
                    }
                    PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND | PBT_APMRESUMECRITICAL => {
                        devices::winutil_monitor_refresh();
                        if !self.prefs.led_enabled {
                            SetTimer(h, 8, 3500, None);
                        }
                    }
                    _ => {}
                }
                return Some(1);
            }
            WM_DISPLAYCHANGE | WM_SETTINGCHANGE | WM_THEMECHANGED | WM_SYSCOLORCHANGE | WM_DPICHANGED => {
                composition::reset_style();
                wu_theme(h, false);
                if msg == WM_DISPLAYCHANGE {
                    wu_mouse(h, self.ini.as_ptr(), (self.page == MOUSE) as _, 0);
                    self.brightness.clear();
                    if self.page == DISPLAY {
                        monitor::command(h, 0, 0, 0)
                    }
                    if IsWindowVisible(h) != 0 {
                        self.fetch()
                    }
                }
                self.update()
            }
            WM_ENDSESSION if w != 0 => self.destroy(),
            WM_APP..=0xbfff => self.result(msg, w, l),
            _ => return None,
        }
        Some(0)
    }
}
pub unsafe extern "system" fn proc(h: HWND, msg: u32, w: usize, l: isize) -> isize {
    if msg == WM_CLOSE {
        DestroyWindow(h);
        return 0;
    }
    let Some(page) = with(|s| s.page) else {
        return DefWindowProcW(h, msg, w, l);
    };
    if video::input(h, msg, w, page == VIDEO) {
        return 0;
    }
    if shot_ui::input(h, msg, w, l, page == SHOT) || cpu_ui::input(h, msg, w, l, page == APPS) {
        return 0;
    }
    match msg.wrapping_sub(WM_APP) {
        218 => {
            if w == 5 {
                backup::import(h)
            } else {
                backup::export(h)
            }
        }
        219 => {
            wu_mouse_choose(h, active);
            panel::refresh(h, false)
        }
        220 => {
            match page {
                APPS => cpu_ui::click(h, w as _, l as _),
                VIDEO => video::click(h, w as i32),
                SHOT => shot_ui::click(h, w as _, l as _),
                _ => {}
            }
            panel::refresh(h, false)
        }
        _ => return with(|s| s.dispatch(h, msg, w, l)).flatten().unwrap_or_else(|| DefWindowProcW(h, msg, w, l)),
    }
    0
}
