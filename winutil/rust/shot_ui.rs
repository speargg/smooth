//! Flyout controls for the screenshot capture.
use super::*;
use crate::{
    panel::{Panel, Style},
    render::rect,
};
use std::cell::Cell;
thread_local! {static CUSTOM:Cell<RECT>=Cell::new(RECT::default());}
pub fn title() -> String {
    "Screenshot".into()
}
pub fn open(_: HWND) {}
pub fn close(_: HWND) {
    shot::close_page()
}
pub fn back(_: HWND) -> bool {
    shot::back()
}
pub fn fixture(name: &str) {
    shot::fixture(match name {
        "screenshot-custom" => 3,
        "screenshot-3" => 2,
        "screenshot-2" => 1,
        _ => 0,
    });
}
pub fn build(p: &mut Panel) {
    let Some(s) = shot::view() else { return };
    p.add(rect(18, p.y, 177, p.y + 40), 13, Style::Primary, "Select region", false);
    p.add(rect(183, p.y, 342, p.y + 40), 14, Style::Button, "Capture full desktop", false);
    p.gap(46);
    p.hint("Drag to select. Use the toolbar to draw, or drag a corner to resize.");
    p.section("Shortcuts");
    for pair in [[(0, "Select region"), (1, "Full desktop")], [(2, "Copy"), (3, "Save image")]] {
        p.pair(pair.map(|(i, label)| (i as i32 + 1, label, s.keys[i].clone(), s.capturing == Some(i))));
    }
    p.value(5, "Upload to Imgur", &s.keys[4]);
    p.items.last_mut().unwrap().selected = s.capturing == Some(4);
    if !s.status.is_empty() {
        p.hint(&s.status)
    }
    p.gap(8);
    p.section("Output");
    p.value(6, "Format", if s.jpeg { "JPG (98%)" } else { "PNG" });
    p.value(7, "Save folder", &s.folder);
    p.add(rect(18, p.y, 342, p.y + 44), 0, Style::Card, "", false);
    p.add(rect(150, p.y + 5, 334, p.y + 39), 0, Style::Card, "", false);
    p.add(rect(26, p.y, 148, p.y + 44), 0, Style::Text, "Imgur Client-ID", false);
    for (i, label) in ["1", "2", "3", "ID"].into_iter().enumerate() {
        let left = 152 + 45 * i as i32;
        p.add(rect(left, p.y + 8, left + 44, p.y + 36), 8 + i as i32, Style::Segment, label, s.option == i);
    }
    p.gap(50);
    if s.option == 3 {
        CUSTOM.set(crate::panel::content(rect(18, p.y, 342, p.y + 40)));
        p.value(12, "Custom ID", if s.client.is_empty() { "Click to enter" } else { &s.client })
    }
}
pub fn click(h: HWND, id: i32, delta: i32) {
    if delta == 0 {
        shot::click(h, id, CUSTOM.get())
    }
}
pub fn input(h: HWND, msg: u32, key: usize, data: isize, active: bool) -> bool {
    shot::message(h, msg, key, data, active)
}
#[test]
fn settings_layout() {
    for name in ["screenshot-1", "screenshot-2", "screenshot-3", "screenshot-custom"] {
        fixture(name);
        let mut p = Panel::default();
        build(&mut p);
        let ids: Vec<_> = p.items.iter().filter(|v| v.id != 0).map(|v| v.id).collect();
        assert_eq!(ids.len(), if name == "screenshot-custom" { 14 } else { 13 });
        assert_eq!(ids.contains(&12), name == "screenshot-custom");
        assert_eq!(p.items.iter().filter(|v| v.selected).count(), 1);
        assert!(p.items.iter().all(|v| v.r.right <= 342 && v.r.left >= 18));
    }
}
