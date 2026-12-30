//! Native flyout control list. Drawing, hit testing, keyboard navigation and
//! accessibility labels use the same positions, measured in 96-DPI units.
use super::*;
use crate::render::*;
use std::cell::Cell;
pub const REFRESH: u32 = WM_APP + 211;
pub const HIDE: u32 = WM_APP + 212;
pub const RESTART: u32 = WM_APP + 213;
thread_local! {pub static MODAL:Cell<bool>=const{Cell::new(false)};}
pub fn refresh(h: HWND, reset_scroll: bool) {
    unsafe {
        PostMessageW(h, REFRESH, reset_scroll as _, 0);
    }
}
pub fn hide(h: HWND) {
    unsafe {
        SendMessageW(h, HIDE, 0, 0);
    }
}
pub fn restart(h: HWND) {
    unsafe {
        PostMessageW(h, RESTART, 0, 0);
    }
}
pub fn modal(_: HWND, active: bool) {
    MODAL.set(active)
}
pub fn flush() {
    crate::flyout::flush()
}
pub fn notice(h: HWND, title: &str, text: &str, flags: u32) {
    crate::flyout::notice(h, title, text, flags)
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Style {
    Button,
    Primary,
    Icon,
    Text,
    Hint,
    Toggle,
    Heading,
    Value,
    Slider,
    Card,
    Detail,
    Well,
    Swatch,
    Field,
    Meter,
    Segment,
}
use Style::*;
#[derive(Default)]
pub struct Panel {
    pub y: i32,
    pub items: Vec<Item>,
}
pub struct Item {
    pub r: RECT,
    pub id: i32,
    pub style: Style,
    pub text: String,
    pub value: String,
    pub selected: bool,
    pub pos: i32,
    pub max: i32,
}
impl Panel {
    pub fn add(&mut self, r: RECT, id: i32, style: Style, text: impl ToString, selected: bool) {
        self.items.push(Item { r, id, style, text: text.to_string(), value: String::new(), selected, pos: 0, max: 0 })
    }
    pub fn gap(&mut self, h: i32) {
        self.y += h
    }
    fn row(&mut self, id: i32, style: Style, text: impl ToString, on: bool, h: i32) {
        self.add(rect(18, self.y, 342, self.y + h), id, style, text, on);
        self.y += h + 6
    }
    pub fn section(&mut self, s: impl ToString) {
        self.row(0, Heading, s, false, 30)
    }
    pub fn hint(&mut self, s: impl ToString) {
        self.row(0, Hint, s, false, 23)
    }
    pub fn button(&mut self, id: i32, s: impl ToString) {
        self.row(id, Button, s, false, 39)
    }
    pub fn primary(&mut self, id: i32, s: impl ToString) {
        self.row(id, Primary, s, false, 39)
    }
    pub fn toggle(&mut self, id: i32, s: impl ToString, on: bool) {
        self.row(id, Toggle, s, on, 44)
    }
    pub fn detailed_toggle(&mut self, id: i32, title: &str, detail: &str, on: bool) {
        self.row(id, Toggle, title, on, 56);
        self.items.last_mut().unwrap().value = detail.to_owned();
    }
    pub fn value(&mut self, id: i32, label: impl ToString, value: impl ToString) {
        self.row(id, Value, label, false, 44);
        self.items.last_mut().unwrap().value = value.to_string()
    }
    /// Half-width settings share the same logical grid for drawing and hit testing.
    pub fn pair(&mut self, fields: [(i32, &str, String, bool); 2]) {
        for ((id, label, value, active), x) in fields.into_iter().zip([18, 182]) {
            self.add(rect(x, self.y, x + 160, self.y + 44), id, Value, label, active);
            self.items.last_mut().unwrap().value = value;
        }
        self.gap(50);
    }
    pub fn slider(&mut self, id: i32, label: impl ToString, value: i32, max: i32) {
        self.row(id, Slider, label, false, 44);
        let item = self.items.last_mut().unwrap();
        item.pos = value;
        item.max = max.max(1);
        item.value = if max == 100 { format!("{value}%") } else { value.to_string() }
    }
}
pub fn inside(r: RECT, pt: POINT) -> bool {
    (r.left..r.right).contains(&pt.x) && (r.top..r.bottom).contains(&pt.y)
}
pub fn text(s: &str, r: RECT, font: usize, c: usize, align: u32) {
    let mut b = [0; 160];
    let mut len = 0;
    for v in s.encode_utf16() {
        if len == b.len() {
            let data: Vec<_> = s.encode_utf16().collect();
            unsafe { wu_text(data.as_ptr(), data.len(), &r, font, c, align, true) }
            return;
        }
        b[len] = v;
        len += 1
    }
    unsafe { wu_text(b.as_ptr(), len, &r, font, c, align, true) }
}
pub fn fill(r: RECT, radius: f32, c: usize) {
    wu_round(&r, radius, c, 0.)
}
fn inset(mut r: RECT, x: i32, y: i32) -> RECT {
    r.left += x;
    r.right -= x;
    r.top += y;
    r.bottom -= y;
    r
}
impl Item {
    pub fn point_value(&self, x: i32) -> i32 {
        let mut r = self.r;
        r.left = r.right - if self.value.is_empty() { 205 } else { 221 };
        r.right -= if self.value.is_empty() { 15 } else { 31 };
        let width = (r.right - r.left).max(1);
        ((x - r.left).clamp(0, width) * self.max + width / 2) / width
    }
    pub fn draw(&self, hover: bool, focus: bool) {
        let r = self.r;
        let radius = match self.style {
            Segment => 9.5,
            Swatch => 13.,
            Icon => 16.,
            _ => 14.,
        };
        let hover = hover && !matches!(self.style, Slider | Field) && !composition::record(composition::Draw::Hover(r, radius));
        let on = self.selected;
        let label = &self.text;
        let fg = if on { 9 } else { 6 };
        let bg = if hover {
            3
        } else if on {
            10
        } else {
            2
        };
        match self.style {
            Detail => text(label, r, 3, 8, 0),
            Well => fill(r, 12., 18),
            Field => {
                fill(r, 14., if on { 10 } else { 18 });
                text(label, inset(r, 14, 0), 5, if !on && label == "Segoe UI" { 8 } else { 6 }, 0);
            }
            Swatch => {
                if !composition::record(composition::Draw::Swatch(r, (self.id - 40) as usize, on)) {
                    text(&label[..1], r, 1, if on { 9 } else { 6 }, 1);
                    if on {
                        wu_round(&r, 13., 9, 1.);
                    }
                }
            }
            Card => fill(r, 14., if hover { 3 } else { 1 }),
            Meter => {
                fill(r, 1.5, 5);
                let end = r.left + (r.right - r.left) * self.pos.clamp(0, 100) / 100;
                if end > r.left {
                    fill(rect(r.left, r.top, end, r.bottom), 1.5, 9)
                }
            }

            Heading => text(label, inset(r, 3, 0), 4, 7, 0),
            Hint => text(label, r, 3, 7, 1),
            Text => text(label, r, 2, fg, 0),
            Button | Primary | Icon => {
                let primary = self.style == Primary;
                if primary {
                    fill(r, 14., 9);
                } else if self.style != Icon || hover || on {
                    fill(r, 14., if on || hover { 10 } else { 5 })
                }
                text(label, inset(r, 6, 0), if self.style == Icon { 6 } else { 1 }, if primary { 16 } else { fg }, 1)
            }
            Segment => {
                if on || hover {
                    fill(r, 9.5, if on { 10 } else { 3 })
                }
                text(label, inset(r, 4, 0), if on { 4 } else { 9 }, if on { 6 } else { 7 }, 1);
            }
            Toggle => {
                fill(r, 14., if hover { 3 } else { 2 });
                let y = (r.top + r.bottom) / 2;
                fill(rect(r.right - 58, y - 12, r.right - 16, y + 12), 12., if on { 9 } else { 5 });
                wu_circle((r.right - if on { 28 } else { 46 }) as f32, y as f32, 8.5, if on { 16 } else { 7 });
                if self.value.is_empty() {
                    text(label, rect(r.left + 16, r.top, r.right - 70, r.bottom), 2, 6, 0);
                } else {
                    text(label, rect(r.left + 16, r.top + 9, r.right - 70, r.top + 29), 2, 6, 0);
                    text(&self.value, rect(r.left + 16, r.top + 29, r.right - 70, r.top + 47), 3, 8, 0);
                }
            }
            Value => {
                fill(r, 14., bg);
                let available = r.right - r.left - 32;
                let width = ((self.value.chars().count() as i32 * 8) + 34).clamp(88, (available - 14 - (label.chars().count() as i32 * 7).max(64)).clamp(88, 320));
                let y = (r.bottom + r.top) / 2;
                let b = rect(r.right - 16 - width, y - 16, r.right - 16, y + 16);
                text(label, rect(r.left + 16, r.top, b.left - 12, r.bottom), 2, 6, 0);
                if self.id != 0 {
                    fill(b, 14., if on { 9 } else { 5 });
                }
                text(
                    &self.value,
                    inset(b, 9, 0),
                    4,
                    if self.id == 0 {
                        7
                    } else if on {
                        16
                    } else {
                        6
                    },
                    1,
                );
            }
            Slider if self.value.is_empty() => {
                fill(r, 15., 5);
                fill(rect(r.left, r.top, r.left + 30 + 190 * self.pos / self.max, r.bottom), 15., 9);
            }
            Slider => {
                fill(r, 14., if hover { 3 } else { 2 });
                let y = (r.bottom + r.top) / 2;
                let t = rect(r.right - 236, y - 15, r.right - 16, y + 15);
                text(label, rect(r.left + 16, r.top, t.left - 67, r.bottom), 2, 6, 0);
                text(&self.value, rect(t.left - 62, r.top, t.left - 14, r.bottom), 3, 7, 2);
                fill(t, 15., 5);
                let end = t.left + 30 + (190 * self.pos.clamp(0, self.max)) / self.max;
                fill(rect(t.left, t.top, end, t.bottom), 15., if self.id == 0 { 7 } else { 9 });
            }
        }
        if focus {
            wu_round(&r, 8., 5, 1.5)
        }
    }
}

/// Project the existing 324-unit module grid into the 612 DIP settings column.
pub fn content(mut r: RECT) -> RECT {
    let x = |v: i32| 242 + ((v - 18) * 612 + 162) / 324;
    r.left = x(r.left);
    r.right = x(r.right);
    r
}
