//! Settings › Modules and dashboard tiles.
use super::*;
use windows_sys::Win32::System::WindowsProgramming::{GetPrivateProfileIntW, WritePrivateProfileStringW};
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(crate) struct Module {
    pub id: i32,
    pub mode: i32,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(crate) struct Tile {
    pub id: i32,
    pub button: RECT,
    pub label: RECT,
    pub secondary: RECT,
    pub split: bool,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(crate) struct Hit {
    pub area: RECT,
    pub action: i32,
    pub index: usize,
}
#[repr(C)]
pub(crate) struct Drag {
    pub original: i32,
    pub current: i32,
    pub offset: i32,
    pub pointer: i32,
}
const _: () = assert!(size_of::<Tile>() == 56 && size_of::<Hit>() == 32);
pub(crate) const MODULE_COUNT: usize = 12;
pub(crate) const FOOTER_INDEX: usize = MODULE_COUNT * 4;
pub(crate) const HIT_COUNT: usize = FOOTER_INDEX + 1;
pub(crate) const IDS: [i32; MODULE_COUNT] = [1, 2, 3, 4, 5, 6, 12, 14, 13, 15, 16, 19];
const PITCH: i32 = 48;
#[no_mangle]
pub(crate) extern "C" fn ModuleName(id: i32) -> *const u16 {
    match id {
        1 => w!("Devices"),
        2 => w!("Monitor"),
        3 => w!("Audio"),
        4 => w!("Lighting"),
        5 => w!("Apps"),
        6 => w!("Screenshot"),
        12 => w!("Mouse"),
        13 => w!("Mixer"),
        14 => w!("Clipboard"),
        15 => w!("Video Shrink"),
        16 => w!("Swap"),
        19 => w!("Stash"),
        _ => w!(""),
    }
}
#[no_mangle]
pub(crate) extern "C" fn ModuleGlyph(id: i32) -> *const u16 {
    match id {
        1 => w!("\u{E702}"),
        2 => w!("\u{E7F4}"),
        3 => w!("\u{E767}"),
        4 => w!("\u{E706}"),
        5 => w!("\u{E950}"),
        6 => w!("\u{E722}"),
        12 => w!("\u{E962}"),
        13 => w!("\u{E9E9}"),
        14 => w!("\u{E77F}"),
        15 => w!("\u{E714}"),
        16 => w!("\u{E8AB}"),
        19 => w!("\u{E72E}"),
        _ => w!(""),
    }
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn ordered(get: impl Fn(&str, i32) -> i32) -> [Module; MODULE_COUNT] {
    let mut list = [Module::default(); MODULE_COUNT];
    let mut len = 0;
    for id in (0..=IDS.len()).map(|i| get(&format!("Order{i}"), 0)).chain(IDS) {
        if IDS.contains(&id) && !list[..len].iter().any(|m| m.id == id) {
            list[len] = Module { id, mode: get(&format!("Mode{id}"), if id == 13 { 2 } else { 1 }).clamp(0, 2) };
            len += 1;
        }
    }
    list
}
#[no_mangle]
pub(crate) unsafe extern "C" fn wu_modules(out: &mut [Module; MODULE_COUNT], file: *const u16, power: &mut bool, save: bool) {
    if save {
        let put = |k: &str, v: i32| {
            WritePrivateProfileStringW(w!("Modules"), wide(k).as_ptr(), wide(&v.to_string()).as_ptr(), file);
        };
        put("FooterPower", i32::from(*power));
        for (i, m) in out.iter().enumerate() {
            put(&format!("Order{i}"), m.id);
            put(&format!("Mode{}", m.id), m.mode)
        }
    } else {
        let get = |k: &str, d: i32| GetPrivateProfileIntW(w!("Modules"), wide(k).as_ptr(), d, file);
        *out = ordered(get);
        *power = get("FooterPower", 1) != 0;
    }
}
#[no_mangle]
pub(crate) extern "C" fn wu_reorder(items: &mut [Module; MODULE_COUNT], a: i32, b: i32) -> bool {
    let (a, b) = (a as usize, b as usize);
    if a == b || a >= items.len() || b >= items.len() {
        return false;
    }
    if a < b {
        items[a..=b].rotate_left(1)
    } else {
        items[b..=a].rotate_right(1)
    }
    true
}
#[no_mangle]
pub(crate) extern "C" fn wu_grid(items: &[Module; MODULE_COUNT], top: i32, out: &mut [Tile; MODULE_COUNT]) -> usize {
    let mut count = 0;
    for item in items.iter().filter(|m| m.mode == 1) {
        let x = 18 + count as i32 % 3 * 112;
        let y = top + count as i32 / 3 * 82;
        out[count] = Tile { id: item.id, button: rect(x, y, x + 100, y + 48), label: rect(x, y + 54, x + 100, y + 74), secondary: RECT::default(), split: false };
        count += 1
    }
    count
}
#[no_mangle]
pub(crate) extern "C" fn wu_hits(top: i32, tray: bool, out: &mut [Hit; HIT_COUNT]) -> usize {
    if tray {
        out[0] = Hit { area: rect(166, top + 4, 338, top + 40), action: 5, index: 0 };
        return 1;
    }
    for i in 0..MODULE_COUNT {
        let y = top + i as i32 * PITCH;
        for (k, (area, action)) in [(rect(242, y, 550, y + 48), 3), (rect(550, y + 7, 642, y + 41), 0), (rect(642, y + 7, 734, y + 41), 1), (rect(734, y + 7, 846, y + 41), 2)].into_iter().enumerate()
        {
            out[4 * i + k] = Hit { area, action, index: i }
        }
    }
    let y = top + MODULE_COUNT as i32 * PITCH;
    out[FOOTER_INDEX] = Hit { area: rect(242, y + 12, 854, y + 52), action: 4, index: 0 };
    HIT_COUNT
}
fn label(text: *const u16, r: RECT, font: usize, color: usize, center: bool) {
    unsafe { wu_text(text, windows::core::PCWSTR(text).as_wide().len(), &r, font, color, u32::from(center), true) }
}
#[no_mangle]
pub(crate) extern "C" fn wu_tile(t: &Tile, hover: bool, mouse: bool, focus: bool) {
    let active = t.id == 12 && mouse;
    wu_round(
        &t.button,
        8.,
        if active {
            9
        } else if hover {
            3
        } else {
            2
        },
        0.,
    );
    wu_round(&t.button, 8., if active { 9 } else { 4 }, 1.);
    label(
        ModuleGlyph(t.id),
        t.button,
        6,
        if active {
            16
        } else if hover {
            9
        } else {
            6
        },
        true,
    );
    label(ModuleName(t.id), t.label, 3, 6, true);
    if focus {
        wu_round(&t.button, 8., 5, 2.)
    }
}
#[no_mangle]
pub(crate) unsafe extern "C" fn wu_module_rows(items: &[Module; MODULE_COUNT], hits: &[Hit; HIT_COUNT], hover: POINT, drag: *const Drag) {
    let drag = drag.as_ref();
    let inside = |r: RECT| (r.left..r.right).contains(&hover.x) && (r.top..r.bottom).contains(&hover.y);
    let draw = |i: usize, moving: Option<&Drag>| {
        let item = items[i];
        let row = &hits[4 * i..];
        let orig = row[0].area.top;
        let y = moving.map_or(orig, |d| d.pointer - d.offset);
        let card = rect(242, y + 2, 854, y + 46);
        wu_round(&card, 14., 2, 0.);
        if moving.is_some() {
            wu_round(&card, 14., 9, 1.5)
        }
        for x in [254., 259.] {
            for dy in [19, 24, 29] {
                wu_circle(x, (y + dy) as f32, 1.35, if inside(row[0].area) || moving.is_some() { 9 } else { 8 })
            }
        }
        label(ModuleGlyph(item.id), rect(268, y, 292, y + 48), 6, if item.mode == 0 { 7 } else { 9 }, true);
        label(ModuleName(item.id), rect(297, y, 550, y + 48), 2, if item.mode == 0 { 7 } else { 6 }, false);
        wu_round(&rect(550, y + 7, 846, y + 41), 8., 0, 0.);
        for (k, title) in [w!("OFF"), w!("ON"), w!("Footer")].into_iter().enumerate() {
            let area = row[k + 1].area;
            let r = rect(area.left + 2, area.top + y - orig + 2, area.right - 2, area.bottom + y - orig - 2);
            let active = k == item.mode as usize;
            if active {
                wu_round(&r, 7., if k == 0 { 4 } else { 10 }, 0.)
            } else if drag.is_none() && inside(r) {
                wu_round(&r, 7., 3, 0.)
            }
            label(
                title,
                r,
                if active { 4 } else { 3 },
                if !active {
                    7
                } else if k == 0 {
                    6
                } else {
                    9
                },
                true,
            )
        }
    };
    for i in 0..MODULE_COUNT {
        if drag.is_none_or(|d| d.current != i as i32) {
            draw(i, None)
        }
    }
    let r = hits[FOOTER_INDEX].area;
    label(w!("\u{E7E8}"), rect(247, r.top, 276, r.bottom), 6, 7, true);
    label(w!("M27Q X power button in header"), rect(284, r.top, 770, r.bottom), 2, 6, false);
    if let Some(d) = drag {
        if (0..MODULE_COUNT as i32).contains(&d.current) {
            draw(d.current as usize, Some(d))
        }
    }
}
#[test]
fn upgrade() {
    let mut list = ordered(|k, d| match k {
        "Order0" | "Order1" => 6,
        "Order2" => 7,
        "Mode6" => 0,
        _ => d,
    });
    assert_eq!(list[0].id, 6);
    assert_eq!(list[0].mode, 0);
    assert_eq!(list.iter().filter(|m| m.id == 14).count(), 1);
    assert_eq!(list.iter().filter(|m| m.id == 15 && m.mode == 1).count(), 1);
    assert!(wu_reorder(&mut list, 0, 9));
    assert_eq!(list[9].id, 6);
    assert!(wu_reorder(&mut list, 9, 0));
    assert_eq!(list[0].id, 6);
}
