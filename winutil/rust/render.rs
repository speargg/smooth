//! Module primitives use Smooth exclusively.
#[path = "composition.rs"]
pub(crate) mod composition;
use super::*;
pub(crate) unsafe fn settings_dpi(window: HWND) -> u32 {
    let mut r = RECT::default();
    GetClientRect(window, &mut r);
    ((r.right * 96 + 440) / 880).max(1) as u32
}
pub(crate) fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
    RECT { left, top, right, bottom }
}

use composition::{record, Draw};
pub(crate) fn wu_clip(r: *const RECT) {
    record(Draw::Clip(unsafe { r.as_ref().copied() }));
}
pub(crate) fn wu_round(r: &RECT, radius: f32, c: usize, width: f32) {
    record(Draw::Box(*r, radius, c, width));
}
pub(crate) fn wu_line(a: f32, b: f32, x: f32, y: f32, c: usize, width: f32) {
    record(Draw::Line(a, b, x, y, c, width));
}
pub(crate) fn wu_circle(x: f32, y: f32, r: f32, c: usize) {
    record(Draw::Dot(x, y, r, c));
}
pub(crate) unsafe fn wu_text(value: *const u16, n: usize, r: &RECT, font: usize, c: usize, align: u32, _center: bool) {
    if !value.is_null() && n > 0 {
        record(Draw::Text(String::from_utf16_lossy(std::slice::from_raw_parts(value, n)), *r, font, c, align));
    }
}
pub(crate) unsafe fn wu_icon(icon: HICON, r: &RECT) -> bool {
    composition::icon(icon, *r)
}
#[path = "modules.rs"]
pub(crate) mod modules;
