//! Only alignment and physical size affect side-by-side crossings.
use super::*;
use crate::{
    panel::{Panel, Style},
    render::rect,
};
#[derive(Default)]
struct Settings {
    file: Vec<u16>,
    enabled: bool,
    align: usize,
    displays: Vec<Display>,
    worker: Option<Worker>,
    error: Option<&'static str>,
}
thread_local! {static STATE:RefCell<Settings>=RefCell::new(Settings::default());}
fn size_key(d: &Display) -> String {
    let hash = d.id.bytes().fold(14695981039346656037u64, |h, v| (h ^ u64::from(v)).wrapping_mul(1099511628211));
    format!("Inches_{hash}")
}
impl Settings {
    fn read(&self, key: &str) -> i32 {
        unsafe { GetPrivateProfileIntW(SECTION, wide(key).as_ptr(), 0, self.file.as_ptr()) }
    }
    fn write(&mut self, key: &str, value: i32) {
        if unsafe { WritePrivateProfileStringW(SECTION, wide(key).as_ptr(), wide(&value.to_string()).as_ptr(), self.file.as_ptr()) } == 0 {
            self.error = Some("Could not save mouse settings.")
        }
    }
    fn reload(&mut self) {
        self.enabled = self.read("Enabled") == 1;
        self.align = self.read("Alignment").clamp(0, 2) as usize;
        self.displays = displays()
            .into_iter()
            .map(|mut d| {
                d.diagonal = match self.read(&size_key(&d)) {
                    v @ (27 | 32) => v,
                    _ => 0,
                };
                d
            })
            .collect();
        self.sync()
    }
    fn sync(&mut self) {
        if !self.enabled || self.displays.len() < 2 {
            self.worker = None;
            return;
        }
        let profile = self
            .displays
            .iter()
            .map(|d| {
                let height = if d.diagonal == 0 { d.h as f64 } else { diagonal_height(d.px, d.diagonal) };
                let top = -height * [0.5, 0., 1.][self.align];
                Screen { px: d.px, top, height }
            })
            .collect();
        if self.worker.is_none() {
            self.worker = Worker::start().ok();
        }
        if let Err(e) = self.worker.as_ref().ok_or(FAILED).and_then(|w| w.update(&profile)) {
            self.worker = None;
            self.error = Some(e)
        }
    }
}
pub(crate) unsafe fn wu_mouse(_: HWND, file: *const u16, mode: u32, _: usize) {
    STATE.with_borrow_mut(|s| {
        if mode == 2 {
            *s = Settings::default();
            return;
        }
        s.file = windows::core::PCWSTR(file).as_wide().iter().copied().chain([0]).collect();
        if mode == 3 {
            WritePrivateProfileStringW(SECTION, null(), null(), file);
        }
        s.reload()
    });
}
pub(crate) fn mouse_refresh() {
    STATE.with_borrow_mut(Settings::reload)
}
pub(crate) fn mouse_click(id: i32) {
    STATE.with_borrow_mut(|s| {
        s.error = None;
        match id {
            1 => {
                s.enabled ^= true;
                s.write("Enabled", i32::from(s.enabled))
            }
            10..=12 => {
                s.align = (id - 10) as usize;
                s.write("Alignment", id - 10)
            }
            100.. => {
                let Some(d) = s.displays.get_mut(((id - 100) / 3) as usize) else { return };
                d.diagonal = [0, 27, 32][((id - 100) % 3) as usize];
                let key = size_key(d);
                let n = d.diagonal;
                s.write(&key, n)
            }
            _ => return,
        }
        s.sync()
    })
}
fn choice(p: &mut Panel, id: i32, title: &str, labels: [&str; 3], current: usize) {
    let y = p.y;
    p.add(rect(18, y, 342, y + 50), 0, Style::Card, "", false);
    p.add(rect(26, y, 176, y + 50), 0, Style::Text, title, false);
    for (n, label) in labels.iter().enumerate() {
        let x = 181 + 51 * n as i32;
        p.add(rect(x, y + 8, x + 50, y + 42), id + n as i32, Style::Segment, label, n == current);
    }
    p.gap(56)
}
pub(crate) fn mouse_build(p: &mut Panel) {
    STATE.with_borrow(|s| {
        p.section("Side-by-side displays");
        p.detailed_toggle(1, "Keep cursor at the same height", "Match the physical height across screens with different resolutions.", s.enabled);
        if let Some(e) = s.error {
            p.hint(e)
        }
        if s.displays.len() < 2 {
            p.hint("Connect two displays side by side to use this option.");
            return;
        }
        choice(p, 10, "Align screens by", ["Centre", "Top", "Bottom"], s.align);
        p.gap(8);
        p.section("Screen size");
        for (i, d) in s.displays.iter().enumerate() {
            let px = d.px;
            let name = format!("{} · {}  {} × {}", i + 1, d.model, px.right - px.left, height(px));
            choice(
                p,
                100 + 3 * i as i32,
                &name,
                ["Auto", "27″", "32″"],
                match d.diagonal {
                    27 => 1,
                    32 => 2,
                    _ => 0,
                },
            );
            if d.diagonal == 0 {
                p.hint(if d.measured { format!("Detected screen height: {} mm", d.h) } else { "Size unknown. Assuming 27″. Choose the size above if needed.".into() })
            }
        }
    })
}
pub(crate) fn mouse_fixture() {
    let displays = [(3840, 2160, 398), (2560, 1440, 336), (1920, 1080, 336)]
        .into_iter()
        .enumerate()
        .map(|(i, (w, h, mm))| Display { model: format!("Display {}", i + 1), px: rect(0, 0, w, h), h: mm, measured: true, diagonal: [32, 27, 0][i], ..Default::default() })
        .collect();
    STATE.set(Settings { enabled: true, displays, ..Default::default() })
}
