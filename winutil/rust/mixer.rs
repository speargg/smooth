//! Pinned dashboard rows and the full mixer share one short-lived model.
use super::*;
use crate::render::{rect, wu_circle, wu_icon, wu_line, wu_round, wu_text};
use windows_sys::Win32::{
    Storage::FileSystem::GetDriveTypeW,
    System::{Threading::*, WindowsProgramming::*},
    UI::Shell::ExtractIconExW,
};
const PITCH: i32 = 58;
const TIMER: usize = 0x7140;
#[derive(Default)]
struct Icon(HICON);
impl Drop for Icon {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                DestroyIcon(self.0);
            }
        }
    }
}
unsafe fn extract(path: &[u16]) -> Icon {
    let mut icon = Icon::default();
    ExtractIconExW(path.as_ptr(), 0, &mut icon.0, null_mut(), 1);
    icon
}
unsafe fn icon(pid: u32) -> Icon {
    let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
    if p.is_null() {
        return Icon::default();
    }
    let mut buf = vec![0; 32768];
    let mut len = 32768;
    let ok = QueryFullProcessImageNameW(p, 0, buf.as_mut_ptr(), &mut len);
    CloseHandle(p);
    if ok == 0 || len < 3 || buf[1] != 58 || GetDriveTypeW([buf[0], 58, 92, 0].as_ptr()) == 4 {
        return Icon::default();
    }
    extract(&buf)
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(crate) struct Row {
    pub band: RECT,
    pub slider: RECT,
    pub pin: RECT,
    pub mute: RECT,
}
fn row(y: i32, full: bool) -> Row {
    Row {
        band: rect(242, y, 854, y + 53),
        slider: rect(288, y + 30, 838, y + 53),
        pin: if full { rect(817, y, 851, y + 30) } else { RECT::default() },
        mute: if full { rect(781, y, 817, y + 30) } else { rect(815, y, 851, y + 30) },
    }
}
fn volume(track: RECT, x: i32) -> i32 {
    let width = track.right - track.left;
    if width <= 0 {
        return 0;
    }
    ((x.clamp(track.left, track.right) - track.left) * 100 + width / 2) / width
}
#[derive(Default)]
struct Mixer {
    enabled: bool,
    full: bool,
    file: Vec<u16>,
    pins: Vec<String>,
    apps: Vec<(Channel, Icon)>,
    drag: Option<(usize, RECT)>,
}
thread_local! {static MIX:RefCell<Mixer>=RefCell::new(Mixer::default());}
impl Mixer {
    fn pin(&self, name: &str) -> Option<usize> {
        self.pins.iter().position(|p| p.to_lowercase() == name.to_lowercase())
    }
    fn height(&self) -> i32 {
        PITCH * (self.apps.len() as i32).max(i32::from(self.full))
    }
    fn name(&self, i: usize) -> String {
        let Some((a, _)) = self.apps.get(i / 3) else {
            return String::new();
        };
        let action = match i % 3 {
            0 => "volume",
            1 if a.muted => "unmute",
            1 => "mute",
            _ if self.pin(&a.name).is_some() => "unpin",
            _ => "pin",
        };
        format!("{} {action}", label(&a.name))
    }
    unsafe fn refresh(&mut self, h: HWND) -> bool {
        let mut next = channels();
        if !self.full {
            next.retain(|a| self.pin(&a.name).is_some())
        }
        let resize = self.apps.len() != next.len();
        let changed = resize || self.apps.iter().zip(&next).any(|((a, _), b)| a.pid != b.pid || a.name != b.name || a.level != b.level || a.muted != b.muted);
        self.apps = next
            .into_iter()
            .map(|a| {
                let image = self.apps.iter_mut().find(|(b, _)| a.pid == b.pid && a.name == b.name).map(|(_, i)| std::mem::take(i)).unwrap_or_else(|| icon(a.pid));
                (a, image)
            })
            .collect();
        if changed {
            InvalidateRect(h, null(), 0);
        }
        resize
    }
    unsafe fn level(&mut self, h: HWND, i: usize, value: i32) {
        if let Some((a, _)) = self.apps.get_mut(i) {
            let value = value.clamp(0, 100);
            for s in &a.sessions {
                if s.SetMasterVolume(value as f32 / 100., null()).is_ok() {
                    a.level = value
                }
            }
            InvalidateRect(h, null(), 0);
        }
    }
    unsafe fn activate(&mut self, h: HWND, i: usize, delta: i32) -> i32 {
        let Some((a, _)) = self.apps.get_mut(i / 3) else {
            return 0;
        };
        match i % 3 {
            0 => {
                let v = a.level;
                if delta != 0 {
                    self.level(h, i / 3, v + delta)
                }
            }
            1 => {
                let mute = !a.muted;
                for s in &a.sessions {
                    if s.SetMute(mute, null()).is_ok() {
                        a.muted = mute
                    }
                }
                InvalidateRect(h, null(), 0);
            }
            _ if self.full => {
                let name = a.name.clone();
                if let Some(j) = self.pin(&name) {
                    self.pins.remove(j);
                } else {
                    self.pins.push(name)
                }
                let value = self.pins.iter().map(|s| format!("{s}|")).collect::<String>();
                WritePrivateProfileStringW(w!("Mixer"), w!("Pinned"), wide(&value).as_ptr(), self.file.as_ptr());
                InvalidateRect(h, null(), 0);
            }
            _ => return 0,
        }
        1
    }
}
#[no_mangle]
pub(crate) unsafe extern "C" fn wu_mix_open(h: HWND, file: *const u16, full: bool) {
    let mut m = Mixer { enabled: true, full, file: PCWSTR(file).as_wide().iter().copied().chain([0]).collect(), ..Default::default() };
    let mut buf = vec![0; 32768];
    let n = GetPrivateProfileStringW(w!("Mixer"), w!("Pinned"), w!(""), buf.as_mut_ptr(), 32768, file);
    m.pins = String::from_utf16_lossy(&buf[..n as usize]).split('|').filter(|v| !v.is_empty()).map(str::to_owned).collect();
    if full || !m.pins.is_empty() {
        m.refresh(h);
        SetTimer(h, TIMER, 1500, None);
    } else {
        KillTimer(h, TIMER);
    }
    MIX.set(m);
}
#[no_mangle]
pub(crate) unsafe extern "C" fn wu_mix_close(h: HWND) -> bool {
    let m = MIX.take();
    if m.enabled {
        KillTimer(h, TIMER);
        if m.drag.is_some() && GetCapture() == h {
            ReleaseCapture();
        }
    }
    m.enabled
}
#[no_mangle]
pub(crate) extern "C" fn wu_mix_height() -> i32 {
    MIX.with_borrow(Mixer::height)
}
#[no_mangle]
pub(crate) unsafe extern "C" fn wu_mix_rows(mut y: i32, ctx: *mut c_void, push: unsafe extern "C" fn(*mut c_void, *const Row)) {
    MIX.with_borrow(|m| {
        for _ in &m.apps {
            push(ctx, &row(y, m.full));
            y += PITCH
        }
    })
}
#[no_mangle]
pub(crate) unsafe extern "C" fn wu_mix_name(i: usize, ctx: *mut c_void, set: unsafe extern "C" fn(*mut c_void, *const u16)) {
    set(ctx, wide(&MIX.with_borrow(|m| m.name(i))).as_ptr())
}
#[no_mangle]
pub(crate) unsafe extern "C" fn wu_mix_activate(h: HWND, i: usize, delta: i32) -> bool {
    MIX.with_borrow_mut(|m| m.activate(h, i, delta) != 0)
}
fn contains(r: RECT, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}
#[no_mangle]
pub(crate) unsafe extern "C" fn wu_mix_input(h: HWND, msg: u32, key: usize, x: i32, y: i32, rows: *const Row, n: usize, top: i32, bottom: i32) -> i32 {
    let mut release = false;
    let mut capture_mouse = false;
    let code = MIX.with(|cell| {
        let Ok(mut m) = cell.try_borrow_mut() else {
            return 0;
        };
        if !m.enabled {
            return 0;
        }
        if msg == WM_TIMER && key == TIMER {
            return if m.drag.is_none() && GetCapture().is_null() && (m.full || !m.pins.is_empty()) && m.refresh(h) { 3 } else { 1 };
        }
        if let Some((i, r)) = m.drag {
            match msg {
                WM_CAPTURECHANGED | WM_CANCELMODE | WM_LBUTTONUP => {
                    m.drag = None;
                    release = true;
                    return i32::from(msg == WM_LBUTTONUP);
                }
                WM_MOUSEWHEEL => return 1,
                WM_MOUSEMOVE => {
                    m.level(h, i, volume(r, x));
                    return 1;
                }
                _ => {}
            }
        }
        if msg != WM_LBUTTONDOWN || y >= bottom || y < top {
            return 0;
        }
        for i in 0..n.min(m.apps.len()) {
            let r = *rows.add(i);
            if contains(r.pin, x, y) {
                return 4 | m.activate(h, i * 3 + 2, 0);
            }
            if contains(r.mute, x, y) {
                return 4 | m.activate(h, i * 3 + 1, 0);
            }
            if contains(r.slider, x, y) {
                m.drag = Some((i, r.slider));
                capture_mouse = true;
                m.level(h, i, volume(r.slider, x));
                return 5;
            }
        }
        4
    });
    if release && GetCapture() == h {
        ReleaseCapture();
    }
    if capture_mouse {
        SetCapture(h);
    }
    code
}

fn text(s: &str, r: RECT, font: usize, c: usize, align: u32) {
    let b = wide(s);
    unsafe { wu_text(b.as_ptr(), b.len() - 1, &r, font, c, align, true) }
}
#[no_mangle]
pub(crate) unsafe extern "C" fn wu_mix_draw(rows: *const Row, n: usize, top: i32, focus: i32) {
    MIX.with_borrow(|m| {
        if m.apps.is_empty() && m.full {
            text("Play audio in an app to see it here.", rect(242, top + 12, 854, top + 52), 2, 7, 1);
        }
        for (i, (a, image)) in m.apps.iter().take(n).enumerate() {
            let r = *rows.add(i);
            let y = r.band.top;
            wu_round(&r.band, 14., 2, 0.);
            let area = rect(252, y + 14, 276, y + 38);
            if !wu_icon(image.0, &area) {
                text("\u{e8d6}", area, 6, 7, 1)
            }
            text(label(&a.name), rect(286, y + 2, r.mute.left - 52, y + 30), 2, 6, 0);
            text(&format!("{}%", a.level), rect(r.mute.left - 50, y + 2, r.mute.left - 4, y + 30), 3, 7, 2);
            let c = if a.muted { 7 } else { 9 };
            let left = r.slider.left as f32;
            let right = r.slider.right as f32;
            let pos = left + (right - left) * a.level as f32 / 100.;
            let mid = y as f32 + 39.;
            wu_line(left, mid, right, mid, 5, 4.);
            wu_line(left, mid, pos, mid, c, 4.);
            wu_circle(pos, mid, 6., c);
            text(if a.muted { "\u{e74f}" } else { "\u{e767}" }, r.mute, 6, if a.muted { 14 } else { 6 }, 1);
            if m.full {
                let pinned = m.pin(&a.name).is_some();
                text(if pinned { "\u{e77a}" } else { "\u{e718}" }, r.pin, 7, if pinned { 9 } else { 7 }, 1);
            } else {
                match focus - 101 - i as i32 * 3 {
                    0 => wu_round(&r.slider, 4., 5, 1.),
                    1 => wu_round(&r.mute, 4., 5, 1.),
                    _ => {}
                }
            }
        }
    })
}
fn sample(full: bool) -> Mixer {
    let mut m = Mixer { enabled: true, full, pins: vec!["WinUtil.exe".into()], ..Default::default() };
    m.apps.push((Channel { name: "WinUtil.exe".into(), level: 75, ..Default::default() }, Icon::default()));
    if full {
        m.apps.push((Channel { name: "Explorer.exe".into(), muted: true, ..Default::default() }, Icon::default()));
    }
    m
}
fn validate(m: &Mixer) -> bool {
    let r = row(0, m.full);
    if m.full {
        m.height() >= row(PITCH, true).band.bottom && r.pin.right > 0 && volume(r.slider, 64) == 0 && volume(r.slider, 838) == 100 && m.name(2) == "WinUtil unpin" && m.name(4) == "Explorer unmute"
    } else {
        m.height() == PITCH && r.pin.right == 0 && Mixer::default().height() == 0
    }
}
#[no_mangle]
pub(crate) unsafe extern "C" fn wu_mix_preview(full: bool) -> bool {
    let mut m = sample(full);
    m.apps[0].1 = icon(GetCurrentProcessId());
    if full {
        let mut path = [0; 260];
        let len = windows_sys::Win32::System::SystemInformation::GetWindowsDirectoryW(path.as_mut_ptr(), 260) as usize;
        if len < 260 {
            m.apps[1].1 = extract(&wide(&(String::from_utf16_lossy(&path[..len]) + "\\explorer.exe")))
        }
    }
    let ok = validate(&m) && (!full || !m.apps[0].1 .0.is_null());
    MIX.set(m);
    ok
}
#[test]
fn mixer_layout() {
    assert!(validate(&sample(true)) && validate(&sample(false)));
    let r = row(100, true);
    assert_eq!(volume(r.slider, 563), 50);
    assert_eq!(volume(r.slider, -2), 0);
    assert_eq!(volume(r.slider, 999), 100);
}
