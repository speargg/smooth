use super::*;
use crate::render::{rect, wu_circle, wu_round, wu_text};
use std::fmt::Write as _;
use windows_sys::Win32::{
    System::{DataExchange::*, Memory::*},
    UI::Controls::Dialogs::*,
};
const SIDES: [&str; 4] = ["Left", "Right", "Top", "Bottom"];
#[derive(Clone, Copy, PartialEq, Eq)]
enum Style {
    Button,
    Hint,
    Switch,
    Label,
    Canvas,
    Panel,
    Value,
    Primary,
    Band,
}
use Style::*;
#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Action {
    #[default]
    Idle,
    Tab,
    Monitor,
    Cycle,
    Power,
    LoopX,
    LoopY,
    Corners,
    Capture,
    Shortcut,
    Reach,
    X,
    Y,
    Width,
    Height,
    AutoPlace,
    CopyLayout,
    Side,
    Region,
    Add,
    Remove,
    From,
    To,
    MoveMm,
    DragMm,
    Channel,
    Level,
    Read,
    Write,
    Remember,
    Recall,
    AddApp,
    CycleApp,
    RemoveApp,
    Live,
    Save,
    Revert,
}
use Action::*;
struct Item {
    r: RECT,
    text: String,
    name: String,
    style: Style,
    action: Action,
    on: bool,
    value: i32,
}
struct Drag {
    x: i32,
    y: i32,
    ox: i32,
    oy: i32,
    scale: f64,
}
#[derive(Default)]
struct Editor {
    page: usize,
    side: usize,
    selected: usize,
    region: usize,
    app: usize,
    channel: usize,
    level: i32,
    generation: u32,
    reading: bool,
    edit: Action,
    input: String,
    drag: Option<Drag>,
    scale: f64,
    items: Vec<Item>,
}
#[derive(Default)]
struct State {
    mouse: Mouse,
    ui: Editor,
}
thread_local! {static STATE:RefCell<State>=RefCell::new(State{mouse:Mouse::default(),ui:Editor{side:1,level:-1,..Default::default()}});}
fn shortcut(p: &Profile) -> String {
    let mut s = String::from("Rescue ");
    for (flag, name) in [(MOD_CONTROL, "Ctrl+"), (MOD_ALT, "Alt+"), (MOD_SHIFT, "Shift+"), (MOD_WIN, "Win+")] {
        if p.mods & flag != 0 {
            s.push_str(name)
        }
    }
    s.push(p.key as u8 as char);
    s
}
fn field(p: &mut Profile, ui: &mut Editor, a: Action) -> (&'static str, i32, i32, i32) {
    let g = &mut p.screens[ui.selected];
    let s = &mut g.edges[ui.side][ui.region];
    match a {
        X => ("Left (mm)", g.x, -50000, 50000),
        Y => ("Top (mm)", g.y, -50000, 50000),
        Width => ("Width (mm)", g.w, 40, 5000),
        Height => ("Height (mm)", g.h, 40, 5000),
        From => ("Start (%)", s.from, 0, s.to - 1),
        To => ("End (%)", s.to, s.from + 1, 100),
        MoveMm => ("Move (mm)", s.movement, 0, 100),
        DragMm => ("Drag (mm)", s.drag, 0, 100),
        Level => ("Level (%)", ui.level, 0, 100),
        _ => ("Max gap (mm)", p.reach, 0, 5000),
    }
}
impl State {
    fn change(&mut self, a: Action, n: i32) {
        let (p, u) = (&mut self.mouse.draft, &mut self.ui);
        let (_, _, lo, hi) = field(p, u, a);
        let v = n.clamp(lo, hi);
        let g = &mut p.screens[u.selected];
        let s = &mut g.edges[u.side][u.region];
        match a {
            X => g.x = v,
            Y => g.y = v,
            Width => g.w = v,
            Height => g.h = v,
            From => s.from = v,
            To => s.to = v,
            MoveMm => s.movement = v,
            DragMm => s.drag = v,
            Level => {
                u.level = v;
                return;
            }
            _ => p.reach = v,
        }
        self.mouse.preview()
    }
    fn finish(&mut self, commit: bool) {
        let action = std::mem::take(&mut self.ui.edit);
        if commit && !matches!(action, Idle | Shortcut) && !self.mouse.displays.is_empty() {
            if let Ok(n) = self.ui.input.parse() {
                self.change(action, n)
            }
        }
        self.ui.input.clear()
    }
    fn build(&mut self, y: i32) {
        let (m, u) = (&mut self.mouse, &mut self.ui);
        let mut items = Vec::new();
        macro_rules! item {
            ($x:expr,$top:expr,$r:expr,$h:expr,$text:expr,$style:expr,$act:expr,$on:expr,$v:expr,$name:expr) => {{
                let text = ($text).to_string();
                let name = ($name).to_string();
                items.push(Item { r: rect($x, y + $top, $r, y + $top + $h), name: if name.is_empty() { text.clone() } else { name }, text, style: $style, action: $act, on: $on, value: $v })
            }};
            ($x:expr,$top:expr,$r:expr,$h:expr,$text:expr,$style:expr,$act:expr) => {
                item!($x, $top, $r, $h, $text, $style, $act, false, 0, "")
            };
        }
        macro_rules! hint {
            ($t:expr,$s:expr) => {
                item!(18, $t, 342, 26, $s, Hint, Idle)
            };
        }
        macro_rules! toggle {
            ($t:expr,$s:expr,$a:expr,$v:expr) => {
                item!(18, $t, 342, 40, $s, Switch, $a, $v, 0, "")
            };
        }
        macro_rules! number {
            ($t:expr,$a:expr) => {{
                let (name, n, _, _) = field(&mut m.draft, u, $a);
                let v = if u.edit == $a { format!("{}|", u.input) } else { n.to_string() };
                item!(22, $t, 182, 38, name, Label, Idle);
                item!(184, $t, 222, 38, "−", Button, $a, false, -1, format!("Decrease {name}"));
                item!(226, $t, 300, 38, v, Value, $a, u.edit == $a, 0, format!("{name} {v}"));
                item!(304, $t, 342, 38, "+", Button, $a, false, 1, format!("Increase {name}"));
            }};
        }
        if m.displays.is_empty() {
            hint!(60, "No active displays detected.");
            u.items = items;
            return;
        }
        for (i, t) in ["Routing", "Layout", "Edges", "Display", "Apps"].iter().enumerate() {
            let x = i as i32 * 65;
            item!(18 + x, 0, 80 + x, 34, t, Button, Tab, u.page == i, i as i32, "");
        }
        item!(18, 44, 342, 104, "", Canvas, Idle);
        let screens = &m.draft.screens;
        let l = screens.iter().map(|s| s.x).min().unwrap();
        let r = screens.iter().map(|s| s.x + s.w).max().unwrap();
        let t = screens.iter().map(|s| s.y).min().unwrap();
        let b = screens.iter().map(|s| s.y + s.h).max().unwrap();
        u.scale = (300. / (r - l) as f64).min(82. / (b - t) as f64);
        let mx = |x: i32| 180 + ((x as f64 - (r + l) as f64 * 0.5) * u.scale).round() as i32;
        let my = |v: i32| 96 + ((v as f64 - (t + b) as f64 * 0.5) * u.scale).round() as i32;
        for (i, s) in screens.iter().enumerate() {
            let x = mx(s.x);
            let top = my(s.y);
            item!(x, top, (x + 2).max(mx(s.x + s.w)), 2.max(my(s.y + s.h) - top), i + 1, Panel, Monitor, u.selected == i, i as i32, m.displays[i].model);
        }
        let d = &m.displays[u.selected];
        let g = &screens[u.selected];
        item!(18, 154, 342, 34, format!("{}   {}   ›", u.selected + 1, d.model), Button, Cycle);
        match u.page {
            0 => {
                toggle!(196, "Mouse routing", Power, m.enabled);
                toggle!(238, "Loop horizontally", LoopX, m.draft.loop_x);
                toggle!(280, "Loop vertically", LoopY, m.draft.loop_y);
                toggle!(322, "Cross near corners", Corners, m.draft.corners);
                toggle!(364, "Pause for hidden or locked cursor", Capture, m.draft.pause);
                number!(408, Reach);
                item!(18, 452, 342, 32, if u.edit == Shortcut { "Press modifiers + A–Z".into() } else { shortcut(&m.draft) }, Button, Shortcut, u.edit == Shortcut, 0, "");
            }
            1 => {
                hint!(194, "Drag a screen or enter its position in mm.");
                number!(226, X);
                number!(270, Y);
                number!(314, Width);
                number!(358, Height);
                item!(18, 410, 188, 38, "Windows layout", Button, AutoPlace);
                item!(194, 410, 342, 38, "Copy layout", Button, CopyLayout);
                hint!(454, if d.measured { "Detected size from EDID. Adjust if needed." } else { "Estimated size. Check the dimensions." });
            }
            2 => {
                let sections = &g.edges[u.side];
                let s = sections[u.region];
                for (i, name) in SIDES.iter().enumerate() {
                    let x = i as i32 * 82;
                    item!(18 + x, 198, 96 + x, 34, name, Button, Side, u.side == i, i as i32, "");
                }
                item!(18, 240, 178, 34, format!("Section {} / {}   ›", u.region + 1, sections.len()), Button, Region);
                item!(184, 240, 252, 34, "Add", Button, Add);
                item!(258, 240, 342, 34, "Remove", Button, Remove);
                item!(20, 282, 340, 5, "", Band, Idle);
                item!(20 + 320 * s.from / 100, 282, 20 + 320 * s.to / 100, 5, "", Band, Idle, true, 0, "");
                number!(296, From);
                number!(338, To);
                number!(380, MoveMm);
                number!(422, DragMm);
                hint!(460, "Later sections override earlier ones.");
            }
            3 => {
                let r = d.px;
                let px = r.right - r.left;
                let ppi = (px as f64 * 25.4 / g.w as f64).round() as i32;
                let keep = g.levels[u.channel];
                hint!(194, d.adapter);
                hint!(220, format!("{}   •   {px} × {}   •   {ppi} PPI", d.device, r.bottom - r.top));
                hint!(246, format!("Windows origin {}, {} px", r.left, r.top));
                item!(18, 284, 218, 38, format!("{}   ›", ["Brightness", "Contrast", "Red gain", "Green gain", "Blue gain"][u.channel]), Button, Channel);
                item!(224, 284, 342, 38, if u.reading { "Reading…" } else { "Read" }, Button, Read);
                if u.level >= 0 {
                    number!(332, Level);
                    item!(18, 380, 158, 38, "Keep in profile", Button, Remember);
                    item!(164, 380, 342, 38, "Set on display", Button, Write);
                } else {
                    hint!(340, "Read a supported DDC/CI control first.");
                }
                if keep >= 0 {
                    item!(18, 424, 342, 32, format!("Load profile value    {keep}%"), Button, Recall);
                }
                hint!(458, "Undo cannot reverse a display write.");
            }
            _ => {
                hint!(210, "Pause routing while the selected app is active.");
                item!(18, 254, 342, 38, "Choose application…", Button, AddApp);
                if let Some(app) = m.draft.excluded.get(u.app) {
                    let path = std::path::Path::new(app);
                    hint!(310, format!("Excluded   {} / {}", u.app + 1, m.draft.excluded.len()));
                    item!(18, 342, 342, 38, format!("{}   ›", path.file_name().unwrap_or_default().to_string_lossy()), Button, CycleApp);
                    hint!(386, path.parent().unwrap_or(path).display());
                    item!(18, 428, 342, 38, "Remove from exclusions", Button, RemoveApp);
                } else {
                    hint!(334, "No excluded applications");
                }
            }
        }
        toggle!(490, "Live preview", Live, m.live);
        item!(18, 534, 142, 36, "Undo", Button, Revert);
        item!(148, 534, 342, 36, "Apply and save", Primary, Save);
        hint!(
            570,
            if !m.status.is_empty() {
                m.status.clone()
            } else if m.draft.encode() != m.saved.encode() {
                "Unsaved changes".into()
            } else if m.enabled {
                shortcut(&m.saved)
            } else {
                "Routing is off".into()
            }
        );
        u.items = items
    }
}

fn draw_text(s: &str, r: RECT, font: usize, c: usize, center: bool) {
    let b = wide(s);
    unsafe { wu_text(b.as_ptr(), b.len() - 1, &r, font, c, center as u32, true) }
}
impl Item {
    fn draw(&self, point: POINT, clip: RECT) {
        let mut r = self.r;
        let hover = contains(r, point) && contains(clip, point);
        match self.style {
            Band => wu_round(&r, 0., if self.on { 9 } else { 5 }, 0.),
            Canvas => wu_round(&r, 10., 1, 0.),
            Switch => {
                if hover {
                    wu_round(&r, 8., 3, 0.)
                }
                let pill = rect(r.right - 50, r.top + 10, r.right - 10, r.top + 30);
                wu_round(&pill, 10., if self.on { 9 } else { 5 }, 0.);
                wu_circle((if self.on { pill.right - 10 } else { pill.left + 10 }) as f32, (pill.top + 10) as f32, 6., 16);
                r.left += 6;
                r.right -= 54;
                draw_text(&self.text, r, 2, 6, false)
            }
            Hint => draw_text(&self.text, r, 3, 7, true),
            Label => draw_text(&self.text, r, 2, 6, false),
            _ => {
                let panel = self.style == Panel;
                if panel {
                    unsafe {
                        InflateRect(&mut r, -1, -1);
                    }
                }
                let accent = self.on || self.style == Primary;
                let radius = if panel { 4. } else { 8. };
                wu_round(
                    &r,
                    radius,
                    if hover {
                        3
                    } else if accent {
                        10
                    } else {
                        2
                    },
                    0.,
                );
                if accent || panel {
                    wu_round(&r, radius, if accent { 9 } else { 5 }, 1.)
                }
                r.left += 4;
                r.right -= 4;
                if r.right > r.left && r.bottom > r.top {
                    draw_text(&self.text, r, if panel { 1 } else { 2 }, if accent { 9 } else { 6 }, true)
                }
            }
        }
    }
}
unsafe fn copy_layout(h: HWND, m: &Mouse) -> bool {
    let mut out = "WinUtil Mouse\r\n".to_string();
    for (i, (d, g)) in m.displays.iter().zip(&m.draft.screens).enumerate() {
        let r = d.px;
        let _ = write!(out, "{}. {}   {}   {}\r\n{}x{} px @ {},{}   {}x{} mm @ {},{}\r\n", i + 1, d.model, d.device, d.adapter, r.right - r.left, r.bottom - r.top, r.left, r.top, g.w, g.h, g.x, g.y);
        for (name, edge) in SIDES.iter().zip(&g.edges) {
            for s in edge {
                let _ = write!(out, "{name} {}-{}%   move {} mm   drag {} mm\r\n", s.from, s.to, s.movement, s.drag);
            }
        }
    }
    let data = wide(&out);
    let mem = GlobalAlloc(GMEM_MOVEABLE, data.len() * 2);
    if mem.is_null() {
        return false;
    }
    let ptr = GlobalLock(mem);
    if !ptr.is_null() {
        std::ptr::copy_nonoverlapping(data.as_ptr(), ptr.cast(), data.len());
        GlobalUnlock(mem);
        if OpenClipboard(h) != 0 {
            let ok = EmptyClipboard() != 0 && !SetClipboardData(13, mem).is_null();
            CloseClipboard();
            if ok {
                return true;
            }
        }
    }
    GlobalFree(mem);
    false
}
impl Editor {
    fn clear(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.reading = false;
        self.level = -1;
    }
    fn select(&mut self, i: usize) {
        self.selected = i;
        self.region = 0;
        self.clear()
    }
}
impl State {
    unsafe fn click(&mut self, h: HWND, pt: POINT, clip: RECT, keyboard: bool) -> i32 {
        self.finish(true);
        let (m, u) = (&mut self.mouse, &mut self.ui);
        if !contains(clip, pt) || m.displays.is_empty() {
            return 0;
        }
        let Some(item) = u.items.iter().find(|it| it.action != Idle && contains(it.r, pt)) else {
            return 0;
        };
        let a = item.action;
        let n = item.value;
        let s = &mut m.draft.screens[u.selected];
        let sections = &mut s.edges[u.side];
        match a {
            Tab => {
                u.page = n as usize;
                return 2;
            }
            Monitor => {
                u.select(n as usize);
                if u.page == 1 && !keyboard {
                    let g = &m.draft.screens[u.selected];
                    u.drag = Some(Drag { x: pt.x, y: pt.y, ox: g.x, oy: g.y, scale: u.scale });
                    return 3;
                }
                return 1;
            }
            Cycle => {
                u.select((u.selected + 1) % m.displays.len());
                return 1;
            }
            Power => {
                m.toggle();
                return 1;
            }
            LoopX => m.draft.loop_x ^= true,
            LoopY => m.draft.loop_y ^= true,
            Corners => m.draft.corners ^= true,
            Capture => m.draft.pause ^= true,
            Shortcut => {
                u.edit = Shortcut;
                return 1;
            }
            AutoPlace => {
                let mut p = automatic(&m.displays);
                for (to, from) in p.screens.iter_mut().zip(&m.draft.screens) {
                    to.edges = from.edges.clone();
                    to.levels = from.levels
                }
                m.draft.screens = p.screens;
            }
            CopyLayout => {
                m.status = if copy_layout(h, m) { "Layout copied." } else { "Clipboard unavailable." }.into();
                return 1;
            }
            Side => {
                u.side = n as usize;
                u.region = 0;
                return 1;
            }
            Region => {
                u.region = (u.region + 1) % sections.len();
                return 1;
            }
            Add => {
                if sections.len() >= 12 {
                    m.status = "Up to 12 sections per edge.".into();
                    return 1;
                }
                u.region = sections.len();
                sections.push(Section { from: 25, to: 75, movement: 4, drag: 0 });
            }
            Remove => {
                if sections.len() == 1 {
                    sections[0] = Section { to: 100, ..Default::default() }
                } else {
                    sections.remove(u.region);
                }
                u.region = 0
            }
            Channel => {
                u.channel = (u.channel + 1) % 5;
                u.clear();
                m.status.clear();
                return 1;
            }
            Remember => s.levels[u.channel] = u.level,
            Recall => {
                if !u.reading {
                    u.level = s.levels[u.channel]
                }
                return 1;
            }
            AddApp => return 4,
            CycleApp => {
                u.app = (u.app + 1) % m.draft.excluded.len();
                return 1;
            }
            RemoveApp => {
                m.draft.excluded.remove(u.app);
                u.app = 0
            }
            Read | Write => {
                if u.reading || (a == Write && u.level < 0) {
                    return 1;
                }
                let device = wide(&m.displays[u.selected].device);
                u.generation = u.generation.wrapping_add(1);
                u.reading = crate::display::wu_ddc_change(h, u.generation, device.as_ptr(), device.len() - 1, u.channel as u32, if a == Write { u.level } else { -1 });
                m.status = if u.reading { "Waiting for display…" } else { "Could not contact display." }.into();
                u.level = -1;
                return 1;
            }
            Live => {
                m.toggle_live();
                return 1;
            }
            Save => {
                m.apply();
                return 1;
            }
            Revert => {
                u.app = 0;
                u.region = 0;
                m.undo();
                return 1;
            }
            _ => {
                if n == 0 {
                    u.edit = a;
                    return 1;
                }
                let v = field(&mut m.draft, u, a).1 + n * if GetKeyState(VK_SHIFT as i32) < 0 { 10 } else { 1 };
                self.change(a, v);
                return 1;
            }
        }
        m.preview();
        1
    }
    unsafe fn input(&mut self, msg: u32, key: usize, data: isize, pt: POINT, active: bool, level: unsafe extern "C" fn(*const u16, i32)) -> i32 {
        let (m, u) = (&mut self.mouse, &mut self.ui);
        if msg == WM_HOTKEY && key == RESCUE as usize {
            let release = u.drag.take().is_some();
            u.edit = Idle;
            u.input.clear();
            u.app = 0;
            u.region = 0;
            m.rescue();
            return 3 | ((release as i32) << 2);
        }
        if msg == WM_APP + 193 {
            if key == u.generation as usize && u.reading {
                u.reading = false;
                u.level = data as i32;
                m.status = if u.level < 0 { "Unsupported or unavailable on this display." } else { "Read back from display." }.into();
                if u.channel == 0 && u.level >= 0 {
                    level(wide(&m.displays[u.selected].device).as_ptr(), u.level)
                }
                return 3;
            }
            return 1;
        }
        if !active {
            return 0;
        }
        let k = key as u16;
        if let Some(d) = &u.drag {
            let g = &mut m.draft.screens[u.selected];
            if msg == WM_MOUSEMOVE {
                g.x = (d.ox + ((pt.x - d.x) as f64 / d.scale).round() as i32).clamp(-50000, 50000);
                g.y = (d.oy + ((pt.y - d.y) as f64 / d.scale).round() as i32).clamp(-50000, 50000);
                m.preview();
                return 3;
            }
            if matches!(msg, WM_LBUTTONUP | WM_CANCELMODE | WM_CAPTURECHANGED) || (msg == WM_KEYDOWN && k == VK_ESCAPE) {
                if msg != WM_LBUTTONUP {
                    g.x = d.ox;
                    g.y = d.oy;
                    m.preview()
                }
                u.drag = None;
                return 7;
            }
            return matches!(msg, WM_KEYDOWN | WM_MOUSEWHEEL) as i32;
        }
        if u.edit == Idle {
            return 0;
        }
        if matches!(msg, WM_CHAR | WM_SYSCHAR) {
            return 1;
        }
        if !matches!(msg, WM_KEYDOWN | WM_SYSKEYDOWN) {
            return 0;
        }
        if matches!(k, VK_ESCAPE | VK_RETURN | VK_TAB) {
            self.finish(k != VK_ESCAPE)
        } else if u.edit == Shortcut {
            let mods = crate::audio::mods();
            if (65..=90).contains(&k) && mods & (MOD_CONTROL | MOD_ALT | MOD_WIN) != 0 {
                m.draft.key = k as u32;
                m.draft.mods = mods;
                u.edit = Idle;
                u.input.clear();
                m.preview()
            }
        } else if k == VK_BACK {
            u.input.pop();
        } else if matches!(k, VK_OEM_MINUS | VK_SUBTRACT) && u.input.is_empty() && field(&mut m.draft, u, u.edit).2 < 0 {
            u.input.push('-')
        } else if u.input.len() < 6 {
            if (48..=57).contains(&k) {
                u.input.push(k as u8 as char)
            }
            if (VK_NUMPAD0..=VK_NUMPAD9).contains(&k) {
                u.input.push((48 + (k - VK_NUMPAD0) as u8) as char)
            }
        }
        2 | i32::from(k != VK_TAB)
    }
}

#[no_mangle]
pub(crate) unsafe extern "C" fn wu_mouse(h: HWND, file: *const u16, mode: u32, page: usize) -> bool {
    STATE.with_borrow_mut(|s| {
        let (m, u) = (&mut s.mouse, &mut s.ui);
        if mode <= 3 {
            m.owner = h;
            m.file = windows::core::PCWSTR(file).as_wide().iter().copied().chain([0]).collect();
        }
        match mode {
            0 | 1 => {
                u.select(0);
                u.app = 0;
                u.drag = None;
                u.edit = Idle;
                m.refresh(mode == 1)
            }
            2 => m.stop(),
            3 => {
                u.select(0);
                u.app = 0;
                u.drag = None;
                u.edit = Idle;
                m.reset()
            }
            4 => return m.displays.is_empty(),
            5 => {
                u.drag = None;
                u.edit = Idle;
                u.input.clear();
                u.select(0);
                u.page = 0;
                u.app = 0;
                u.side = 1;
                u.items = vec![];
                if m.live || m.draft.encode() != m.saved.encode() {
                    m.live = false;
                    m.undo()
                }
            }
            6 => {
                m.fixture();
                u.select(0);
                u.page = page;
                u.app = 0;
                match page {
                    2 => {
                        m.draft.screens[0].edges[u.side].push(Section { from: 20, to: 75, movement: 6, drag: 2 });
                        u.region = 1
                    }
                    3 => u.level = 70,
                    4 => m.draft.excluded.push("C:\\Games\\Example.exe".into()),
                    _ => {}
                }
            }
            _ => {}
        }
        m.enabled
    })
}
#[no_mangle]
pub(crate) unsafe extern "C" fn wu_mouse_build(y: i32, ctx: *mut std::ffi::c_void, add: unsafe extern "C" fn(*mut std::ffi::c_void, *const RECT, i32, *const u16)) {
    STATE.with_borrow_mut(|s| {
        s.build(y);
        for it in &mut s.ui.items {
            if matches!(it.style, Panel) {
                it.r.left += 368;
                it.r.right += 368;
            } else {
                it.r = crate::panel::content(it.r);
            }
            if it.action != Idle {
                add(ctx, &it.r, it.action as i32, wide(&it.name).as_ptr())
            }
        }
    })
}
#[no_mangle]
pub(crate) unsafe extern "C" fn wu_mouse_draw(pt: POINT, clip: RECT) {
    STATE.with(|c| {
        if let Ok(s) = c.try_borrow() {
            for it in &s.ui.items {
                it.draw(pt, clip)
            }
        }
    })
}
#[no_mangle]
pub(crate) unsafe extern "C" fn wu_mouse_click(h: HWND, pt: POINT, clip: RECT, keyboard: bool) -> i32 {
    let result = STATE.with_borrow_mut(|s| s.click(h, pt, clip, keyboard));
    if result == 3 {
        SetCapture(h);
        if GetCapture() != h {
            STATE.with_borrow_mut(|s| s.ui.drag = None);
        }
    }
    result
}
#[no_mangle]
pub(crate) unsafe extern "C" fn wu_mouse_choose(h: HWND, active: unsafe extern "C" fn() -> bool) {
    let mut file = [0; 1024];
    let filter = wide("Applications\0*.exe\0");
    let mut dialog = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as _,
        hwndOwner: h,
        lpstrFilter: filter.as_ptr(),
        lpstrFile: file.as_mut_ptr(),
        nMaxFile: 1024,
        Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    if GetOpenFileNameW(&mut dialog) == 0 || !active() {
        return;
    }
    let path = string(&file);
    STATE.with_borrow_mut(|s| {
        let apps = &mut s.mouse.draft.excluded;
        if let Some(i) = apps.iter().position(|a| a.to_lowercase() == path.to_lowercase()) {
            s.ui.app = i
        } else if apps.len() >= 32 {
            s.mouse.status = "Up to 32 excluded applications.".into()
        } else {
            s.ui.app = apps.len();
            apps.push(path);
            s.mouse.preview()
        }
    })
}
pub(crate) fn mouse_editing() -> bool {
    STATE.with_borrow(|s| s.ui.edit != Idle)
}
#[no_mangle]
pub(crate) unsafe extern "C" fn wu_mouse_input(msg: u32, key: usize, data: isize, pt: POINT, active: bool, level: unsafe extern "C" fn(*const u16, i32)) -> i32 {
    STATE.with(|c| c.try_borrow_mut().map_or(0, |mut s| s.input(msg, key, data, pt, active, level)))
}
#[test]
fn five_pages() {
    let mut s = State::default();
    s.mouse.fixture();
    for page in 0..5 {
        s.ui.page = page;
        s.build(12);
        assert!(s.ui.items.iter().filter(|i| i.action != Idle).all(|i| !i.name.is_empty()));
        assert!(s.ui.items.iter().any(|i| i.action == Save));
    }
}
