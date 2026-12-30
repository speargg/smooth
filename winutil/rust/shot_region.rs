//! Single frozen desktop for the whole interaction. Only the crop is exported.
use super::*;
#[path = "shot_scene.rs"]
mod scene;

const CLASS: *const u16 = w!("WinUtil.Region");
const MIN: i32 = 3;
const DIM_ALPHA: u8 = ((255u16 * 45 + 50) / 100) as u8;
const CANCEL: usize = 1;

fn rect(x: i32, y: i32, w: i32, h: i32) -> RECT {
    RECT { left: x, top: y, right: x + w, bottom: y + h }
}
fn height(r: RECT) -> i32 {
    r.bottom - r.top
}
fn contains(r: RECT, p: POINT) -> bool {
    (r.left..r.right).contains(&p.x) && (r.top..r.bottom).contains(&p.y)
}
fn shift(r: RECT, x: i32, y: i32) -> RECT {
    rect(r.left + x, r.top + y, width(r), height(r))
}
fn corner(r: RECT, i: usize) -> POINT {
    POINT { x: if i & 1 == 0 { r.left } else { r.right }, y: if i < 2 { r.top } else { r.bottom } }
}

#[derive(Clone, Copy)]
enum Drag {
    New,
    Move,
    Corner(usize),
}
impl Drag {
    fn apply(self, r: RECT, a: POINT, p: POINT, b: RECT) -> RECT {
        let (dx, dy) = (p.x - a.x, p.y - a.y);
        match self {
            Self::New => rect(a.x.min(p.x), a.y.min(p.y), dx.abs(), dy.abs()),
            Self::Move => shift(r, dx.clamp(b.left - r.left, b.right - r.right), dy.clamp(b.top - r.top, b.bottom - r.bottom)),
            Self::Corner(i) => {
                let mut out = r;
                if i & 1 == 0 {
                    out.left = (r.left + dx).clamp(b.left, r.right - MIN)
                } else {
                    out.right = (r.right + dx).clamp(r.left + MIN, b.right)
                }
                if i < 2 {
                    out.top = (r.top + dy).clamp(b.top, r.bottom - MIN)
                } else {
                    out.bottom = (r.bottom + dy).clamp(r.top + MIN, b.bottom)
                }
                out
            }
        }
    }
}

use winutil_markup::{
    toolbar::{self, Action, Item, Tool, Toolbar},
    Point, Rect,
};
#[path = "shot_ink.rs"]
mod drawing;
use drawing::Ink;
fn point(p: POINT) -> Point {
    Point::new(p.x, p.y)
}
fn bounds(r: RECT) -> Rect {
    Rect::new(r.left, r.top, width(r) as _, height(r) as _)
}
fn native(r: Rect) -> RECT {
    rect(r.x, r.y, r.w as _, r.h as _)
}
pub(super) struct Selection {
    pub hwnd: HWND,
    image: Surface,
    scratch: Option<Surface>,
    origin: POINT,
    bounds: RECT,
    area: RECT,
    drag: Option<(Drag, POINT, RECT)>,
    pub waiting: bool,
    ink: Ink,
    tools: Toolbar,
    scene: Option<scene::Scene>,
    frame: Option<Surface>,
    monitor: Rect,
    grip: i32,
    dimmed: Option<Surface>,
    tools_hidden: bool,
    panels_dirty: bool,
    ink_dirty: bool,
}
impl Selection {
    fn new(hwnd: HWND, origin: POINT, image: Surface) -> Self {
        let b = rect(origin.x, origin.y, image.w, image.h);
        let m = bounds(b);
        Self {
            hwnd,
            image,
            scratch: None,
            origin,
            bounds: b,
            area: RECT::default(),
            drag: None,
            waiting: false,
            ink: Ink::default(),
            tools: Toolbar::new(m, m, false),
            scene: None,
            frame: None,
            monitor: m,
            grip: 6,
            dimmed: None,
            tools_hidden: false,
            panels_dirty: true,
            ink_dirty: true,
        }
    }
    pub fn ready(&self) -> bool {
        width(self.area) >= MIN && height(self.area) >= MIN
    }
    fn mouse_position(&self, lparam: isize) -> POINT {
        // Button coordinates refer to the event, even if the pointer has
        // moved again while drawing a large capture.
        POINT {
            x: (self.bounds.left + lparam as i16 as i32).clamp(self.bounds.left, self.bounds.right),
            y: (self.bounds.top + (lparam >> 16) as i16 as i32).clamp(self.bounds.top, self.bounds.bottom),
        }
    }
    unsafe fn pointer(&self) -> POINT {
        let mut p = POINT::default();
        GetCursorPos(&mut p);
        p.x = p.x.clamp(self.bounds.left, self.bounds.right);
        p.y = p.y.clamp(self.bounds.top, self.bounds.bottom);
        p
    }
    unsafe fn monitor(&self) -> RECT {
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as _, ..Default::default() };
        let p = self.pointer();
        if GetMonitorInfoW(MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST), &mut info) != 0 {
            info.rcMonitor
        } else {
            self.bounds
        }
    }
    pub unsafe fn start(owner: HWND, origin: POINT, image: Surface) -> Option<Self> {
        let instance = GetModuleHandleW(null());
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: instance, lpszClassName: CLASS, ..Default::default() });
        let hwnd = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP, CLASS, w!(""), WS_POPUP, origin.x, origin.y, image.w, image.h, owner, null_mut(), instance, null());
        if hwnd.is_null() {
            return None;
        }
        let mut s = Self::new(hwnd, origin, image);
        s.scene = scene::Scene::new(&mut s).ok();
        if s.scene.is_none() {
            s.software();
        }
        s.monitor = bounds(s.monitor());
        s.place();
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
        s.waiting = GetForegroundWindow() != hwnd;
        SetCursor(LoadCursorW(null_mut(), IDC_CROSS));
        // The global selection is not installed yet. Paint synchronously so
        // the first visible frame already contains the frozen desktop.
        InvalidateRect(hwnd, null(), 0);
        s.paint();
        Some(s)
    }
    unsafe fn software(&mut self) {
        self.scene = None;
        self.layout(self.monitor);
        SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, (WS_EX_TOPMOST | WS_EX_TOOLWINDOW) as isize);
        SetWindowPos(self.hwnd, null_mut(), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
        self.prepare_background();
        self.frame = Surface::new(self.image.w, self.image.h);
        InvalidateRect(self.hwnd, null(), 0);
    }
    unsafe fn prepare_background(&mut self) {
        // Darken a copy once. Exports and the colour picker always use the original.
        self.dimmed = Surface::new(self.image.w, self.image.h);
        if let Some(bg) = &mut self.dimmed {
            for (dst, &src) in bg.pixels().iter_mut().zip(self.image.pixels().iter()) {
                // Scale red and blue in parallel, rounding each channel separately.
                const KEEP: u32 = 256 - DIM_ALPHA as u32;
                let rb = ((src & 0xff00ff) * KEEP + 0x800080) >> 8;
                let g = ((src & 0xff00) * KEEP + 0x8000) >> 8;
                *dst = 0xff000000 | (rb & 0xff00ff) | (g & 0xff00);
            }
        }
    }
    fn layout(&mut self, m: Rect) {
        self.monitor = m;
        self.grip = match m.w.min(m.h) {
            2000.. => 10,
            1440.. => 8,
            _ => 6,
        };
        self.ink.update(&mut self.tools);
        // Keep both rows and their click targets anchored to the starting monitor.
        let opts = !matches!(self.tools.tool, None | Some(Tool::Select));
        self.tools.layout(Rect::new(m.x, m.y, m.w, 0), m, opts);
        let r = self.tools.rect;
        let dx = m.x + (m.w as i32 - r.w as i32) / 2 - r.x;
        let dy = m.y + (16. * toolbar::ui_scale(m)) as i32 - r.y;
        self.tools.rect = r.translated(dx, dy);
        for (_, cell) in &mut self.tools.buttons {
            *cell = cell.translated(dx, dy);
        }
    }
    fn panels(&self) -> Vec<(Rect, i32)> {
        if self.tools_hidden {
            return Vec::new();
        }
        let mut bars = vec![(self.tools.rect, 40 * self.grip / 6)];
        if let Some((_, r)) = self.tooltip() {
            bars.push((r, 20))
        }
        bars
    }
    fn tooltip(&self) -> Option<(String, Rect)> {
        let (item, r) = self.tools.buttons.get(self.tools.hover?)?;
        let text = toolbar::item_tooltip(*item)?;
        let w = winutil_markup::annotate::text_extent_tnum(&text, 12. * toolbar::ui_scale(self.monitor), false).0.ceil() as i32 + 30;
        let x = r.x.clamp(self.monitor.x, (self.monitor.right() - w).max(self.monitor.x));
        let y = if self.tools.rect.y - self.monitor.y > 46 { self.tools.rect.y - 44 } else { self.tools.rect.bottom() + 4 };
        Some((text, Rect::new(x, y, w as _, 40)))
    }
    unsafe fn dirty(&self, r: RECT) {
        if !self.hwnd.is_null() {
            InvalidateRect(self.hwnd, &shift(r, -self.origin.x, -self.origin.y), 0);
        }
    }
    unsafe fn dirty_tools(&mut self) {
        self.panels_dirty = true;
        for (r, _) in self.panels() {
            self.dirty(native(r));
        }
    }
    unsafe fn place(&mut self) {
        self.dirty_tools();
        self.layout(self.monitor);
        self.dirty_tools();
        if self.ready() {
            self.ink_dirty = true;
            self.dirty(self.area);
        }
    }
    fn gesture(&self, p: POINT) -> Drag {
        if self.ready() {
            let reach = self.grip + 4;
            for i in 0..4 {
                let c = corner(self.area, i);
                if (p.x - c.x).abs() <= reach.min((width(self.area) - 1) / 3) && (p.y - c.y).abs() <= reach.min((height(self.area) - 1) / 3) {
                    return Drag::Corner(i);
                }
            }
            if contains(self.area, p) {
                return Drag::Move;
            }
        }
        Drag::New
    }
    // Redraw the strips exposed or covered by the moving edges, leaving
    // the common interior untouched unless annotations need to be rendered.
    unsafe fn invalidate_drag(&self, other: RECT) {
        let dirty = |r: RECT| {
            InvalidateRect(self.hwnd, &shift(r, -self.origin.x, -self.origin.y), 0);
        };
        if !self.ready() {
            return;
        }

        let r = self.area;
        let outer = rect(r.left - 2, r.top - 2, width(r) + 4, height(r) + 4);
        let mut common = RECT::default();
        if !self.ink.empty() || IntersectRect(&mut common, &r, &other) == 0 {
            dirty(outer);
            return;
        }
        dirty(rect(outer.left, outer.top, width(outer), common.top - outer.top));
        dirty(rect(outer.left, common.bottom, width(outer), outer.bottom - common.bottom));
        dirty(rect(outer.left, common.top, common.left - outer.left, height(common)));
        dirty(rect(common.right, common.top, outer.right - common.right, height(common)));
    }
    unsafe fn motion(&mut self, p: POINT) {
        if let Some((drag, start, initial)) = self.drag {
            let next = drag.apply(initial, start, p, self.bounds);
            if bounds(next) != bounds(self.area) {
                if self.hwnd.is_null() {
                    self.area = next;
                    self.place();
                } else if self.scene.is_some() && self.ink.empty() {
                    self.area = next;
                    if self.scene.as_ref().unwrap().selection(self).is_err() {
                        self.software();
                    }
                } else {
                    self.ink_dirty = true;
                    let old = self.area;
                    self.invalidate_drag(next);
                    self.area = next;
                    self.invalidate_drag(old);
                }
            }
            return;
        }
        if self.ink.busy() && !self.ink.typing() {
            self.ink.motion(self.clamp(p));
            self.ink_dirty = true;
            if !self.hwnd.is_null() {
                let r = shift(self.area, -self.origin.x, -self.origin.y);
                InvalidateRect(self.hwnd, &r, 0);
            }
            return;
        }
        let t = if self.tools_hidden { None } else { self.tools.hit(point(p)) };
        if self.tools.hover != t {
            self.dirty_tools();
            self.tools.hover = t;
            self.dirty_tools();
        }
        let cursor = if t.is_some() {
            IDC_HAND
        } else {
            match self.gesture(p) {
                Drag::Move if matches!(self.tools.tool, None | Some(Tool::Select)) => IDC_SIZEALL,
                Drag::Move if self.tools.tool == Some(Tool::Text) => IDC_IBEAM,
                Drag::Corner(0 | 3) => IDC_SIZENWSE,
                Drag::Corner(_) => IDC_SIZENESW,
                _ => IDC_CROSS,
            }
        };
        SetCursor(LoadCursorW(null_mut(), cursor));
    }
    fn clamp(&self, p: POINT) -> Point {
        let r = self.area;
        Point::new(p.x.clamp(r.left, r.right - 1), p.y.clamp(r.top, r.bottom - 1))
    }
    unsafe fn activate(&mut self, item: Item) {
        self.dirty_tools();
        self.tools.hover = None;
        self.ink.activate(&mut self.tools, item);
        self.place()
    }
    unsafe fn press(&mut self, p: POINT) -> Option<usize> {
        self.dirty_tools();
        self.ink.commit();
        if !self.tools_hidden && self.tools.contains(point(p)) {
            if let Some(i) = self.tools.hit(point(p)) {
                match self.tools.buttons[i].0 {
                    Item::Act(Action::Save | Action::Copy | Action::Share) if !self.ready() => return None,
                    Item::Act(Action::Save) => return Some(SAVE),
                    Item::Act(Action::Copy) => return Some(COPY),
                    Item::Act(Action::Share) => return Some(UPLOAD),
                    item => self.activate(item),
                }
            }
            return None;
        }
        let drag = self.gesture(p);
        if matches!(drag, Drag::Move) && self.ink.start(&self.tools, point(p)) {
            self.tools.hover = None;
            self.place();
            return None;
        }
        if matches!(drag, Drag::New) {
            if self.ready() {
                self.invalidate_drag(RECT::default());
                self.area = RECT::default();
                self.tools.tool = None;
            }
            self.tools.more = false;
            self.ink = Ink::default();
            self.layout(self.monitor);
            self.scratch = None;
        }
        self.tools.hover = None;
        self.drag = Some((drag, p, self.area));
        SetCursor(LoadCursorW(
            null_mut(),
            match drag {
                Drag::New => IDC_CROSS,
                Drag::Move => IDC_SIZEALL,
                Drag::Corner(0 | 3) => IDC_SIZENWSE,
                _ => IDC_SIZENESW,
            },
        ));
        if self.scene.is_some() {
            self.paint();
        }
        None
    }
    unsafe fn release(&mut self, p: POINT) {
        if self.drag.is_some() {
            self.motion(p);
            self.drag = None;
            self.place();
            if self.scene.is_some() {
                self.paint();
            }
        } else if self.ink.busy() && !self.ink.typing() {
            self.ink.motion(self.clamp(p));
            self.ink.commit();
            self.place();
        }
    }
    pub unsafe fn color(&self) -> Option<String> {
        let p = self.pointer();
        let c = GetPixel(self.image.dc, p.x - self.origin.x, p.y - self.origin.y);
        (c != CLR_INVALID).then(|| format!("#{:02X}{:02X}{:02X}", c & 255, (c >> 8) & 255, (c >> 16) & 255))
    }
    pub unsafe fn crop(&self) -> Option<Surface> {
        self.render(false)
    }
    unsafe fn render(&self, preview: bool) -> Option<Surface> {
        let r = self.area;
        let mut out = Surface::new(width(r), height(r))?;
        self.render_into(&mut out, preview)?;
        Some(out)
    }
    unsafe fn render_into(&self, out: &mut Surface, preview: bool) -> Option<()> {
        let r = self.area;
        if BitBlt(out.dc, 0, 0, out.w, out.h, self.image.dc, r.left - self.origin.x, r.top - self.origin.y, SRCCOPY) == 0 {
            return None;
        }
        self.ink.render(out.pixels(), bounds(r), preview);
        if !preview {
            out.opaque();
        }
        Some(())
    }
    unsafe fn annotated(&mut self) -> Option<&mut Surface> {
        let r = self.area;
        let mut out = self.scratch.take().filter(|s| (s.w, s.h) == (width(r), height(r))).or_else(|| Surface::new(width(r), height(r)))?;
        self.render_into(&mut out, true)?;
        Some(self.scratch.insert(out))
    }
    unsafe fn panel(&self, dc: HDC, r: Rect, diameter: i32, draw: impl FnOnce(&mut [u32], usize, usize)) {
        let Some(mut surface) = Surface::new(r.w as _, r.h as _) else {
            return;
        };
        let (w, h) = (r.w as usize, r.h as usize);
        let buf = surface.pixels();
        buf.fill(0x303038);
        draw(buf, w, h);
        let saved = SaveDC(dc);
        let v = r.translated(-self.bounds.left, -self.bounds.top);
        let region = CreateRoundRectRgn(v.x, v.y, v.right() + 1, v.bottom() + 1, diameter, diameter);
        ExtSelectClipRgn(dc, region, RGN_AND);
        DeleteObject(region);
        BitBlt(dc, r.x, r.y, w as _, h as _, surface.dc, 0, 0, SRCCOPY);
        RestoreDC(dc, saved);
    }
    fn paint_panel(&self, i: usize, r: Rect, buf: &mut [u32], w: usize, h: usize) {
        if i == 0 {
            self.tools.paint(buf, w, h, r, 1., 1.)
        } else if let Some((text, _)) = self.tooltip() {
            toolbar::paint_badge(buf, w, h, r, toolbar::ui_scale(self.monitor), Point::new(r.x, r.y), &text, 1.)
        }
    }
    unsafe fn draw(&mut self, dc: HDC) {
        let saved = SaveDC(dc);
        let r = self.area;
        let background = self.dimmed.as_ref().unwrap_or(&self.image);
        let clip = SaveDC(dc);
        if self.ready() {
            ExcludeClipRect(dc, r.left, r.top, r.right, r.bottom);
        }
        BitBlt(dc, self.origin.x, self.origin.y, background.w, background.h, background.dc, 0, 0, SRCCOPY);
        RestoreDC(dc, clip);
        if self.ready() {
            let brush = GetStockObject(DC_BRUSH);
            SetDCBrushColor(dc, 0xffffff);
            FrameRect(dc, &rect(r.left - 1, r.top - 1, width(r) + 2, height(r) + 2), brush);
            if self.ink.empty() {
                BitBlt(dc, r.left, r.top, width(r), height(r), self.image.dc, r.left - self.origin.x, r.top - self.origin.y, SRCCOPY);
            } else if RectVisible(dc, &r) != 0 {
                // A long pen stroke should not allocate a new DIB for every point.
                if let Some(out) = self.annotated() {
                    BitBlt(dc, r.left, r.top, out.w, out.h, out.dc, 0, 0, SRCCOPY);
                }
            }
        }
        for (i, (r, d)) in self.panels().into_iter().enumerate() {
            if RectVisible(dc, &native(r)) == 0 {
                continue;
            }
            self.panel(dc, r, d, |buf, w, h| {
                self.paint_panel(i, r, buf, w, h);
            });
        }
        RestoreDC(dc, saved);
    }
    unsafe fn paint(&mut self) {
        let mut ps = PAINTSTRUCT::default();
        if let Some(scene) = self.scene.take() {
            BeginPaint(self.hwnd, &mut ps);
            EndPaint(self.hwnd, &ps);
            if scene.update(self).is_ok() {
                self.scene = Some(scene);
                return;
            }
            drop(scene);
            self.software();
        }
        // Preserve the disjoint dirty strips across BeginPaint. Compose the
        // background, ink and dock off-screen, then publish in one blit.
        let update = CreateRectRgn(0, 0, 0, 0);
        let clipped = !update.is_null() && GetUpdateRgn(self.hwnd, update, 0) > 1;
        let dc = BeginPaint(self.hwnd, &mut ps);
        if !dc.is_null() {
            let target = self.frame.as_ref().map_or(dc, |f| f.dc);
            let saved = SaveDC(target);
            if target != dc && clipped {
                SelectClipRgn(target, update);
            }
            SetViewportOrgEx(target, -self.origin.x, -self.origin.y, null_mut());
            self.draw(target);
            RestoreDC(target, saved);
            if target != dc {
                let r = ps.rcPaint;
                BitBlt(dc, r.left, r.top, width(r), height(r), target, r.left, r.top, SRCCOPY);
            }
        }
        if !update.is_null() {
            DeleteObject(update);
        }
        EndPaint(self.hwnd, &ps);
    }
    unsafe fn key(&mut self, k: u16) -> Option<usize> {
        let ctrl = GetKeyState(VK_CONTROL as i32) < 0;
        let shift = GetKeyState(VK_SHIFT as i32) < 0;
        if self.ink.typing() {
            match k {
                VK_ESCAPE | VK_RETURN => self.ink.commit(),
                _ => self.ink.text_key(k),
            }
            self.place();
            return None;
        }
        if k == VK_ESCAPE {
            return Some(CANCEL);
        }
        if k == VK_TAB && self.drag.is_none() {
            self.dirty_tools();
            self.tools_hidden = !self.tools_hidden;
            self.tools.hover = None;
            self.dirty_tools();
            return None;
        }
        if !self.ready() {
            if ctrl && k == 65 && self.drag.is_none() {
                self.area = self.bounds;
                self.place();
            }
            return None;
        }
        match k {
            VK_RETURN => return Some(COPY),
            VK_DELETE => {
                self.ink.remove();
                self.place()
            }
            90 if ctrl && !shift => self.activate(Item::Undo),
            89 | 90 if ctrl => self.activate(Item::Redo),
            69 if ctrl => self.activate(Item::Act(Action::Edit)),
            VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN => {
                let step = if shift { 10 } else { 1 };
                let p = match k {
                    VK_LEFT => POINT { x: -step, y: 0 },
                    VK_RIGHT => POINT { x: step, y: 0 },
                    VK_UP => POINT { x: 0, y: -step },
                    _ => POINT { x: 0, y: step },
                };
                let drag = if GetKeyState(VK_MENU as i32) < 0 { Drag::Corner(3) } else { Drag::Move };
                let next = drag.apply(self.area, POINT::default(), p, self.bounds);
                let old = self.area;
                self.invalidate_drag(next);
                self.area = next;
                self.invalidate_drag(old);
                self.place()
            }
            65..=90 if !ctrl => {
                if let Some(tool) = toolbar::tool_from_key((k as u8 as char).to_ascii_lowercase()) {
                    self.activate(Item::Tool(tool));
                }
            }
            _ => {}
        }
        None
    }
}
unsafe extern "system" fn proc(h: HWND, msg: u32, key: usize, data: isize) -> isize {
    if msg == WM_ERASEBKGND {
        return 1;
    }
    let handled = with_state(|state| {
        let s = state.region.as_mut().filter(|s| s.hwnd == h)?;
        let action = match msg {
            WM_PAINT => {
                s.paint();
                None
            }
            WM_SETCURSOR => return Some(1),
            WM_ACTIVATE if key & 0xffff != WA_INACTIVE as usize && s.waiting => {
                s.waiting = false;
                state.register(2..5);
                return None;
            }
            WM_MOUSEMOVE => {
                s.motion(s.mouse_position(data));
                None
            }
            WM_LBUTTONDOWN => {
                SetCapture(h);
                s.press(s.mouse_position(data))
            }
            WM_LBUTTONUP => {
                s.release(s.mouse_position(data));
                if GetCapture() == h {
                    ReleaseCapture();
                }
                None
            }
            WM_KEYDOWN => s.key(key as u16),
            WM_SYSKEYDOWN if matches!(key as u16, VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN) => s.key(key as u16),
            WM_CHAR if s.ink.typing() => {
                s.ink.character(key as u16);
                s.ink_dirty = true;
                s.dirty(s.area);
                None
            }
            WM_ACTIVATE if key & 0xffff == WA_INACTIVE as usize => Some(CANCEL),
            WM_CAPTURECHANGED if data != h as isize => Some(CANCEL),
            WM_CLOSE | WM_CANCELMODE | WM_RBUTTONUP | WM_DISPLAYCHANGE => Some(CANCEL),
            _ => return None,
        };
        match action {
            Some(CANCEL) => state.close_region(),
            Some(id) => state.finish(id),
            None => {}
        }
        Some(0)
    });
    handled.flatten().unwrap_or_else(|| DefWindowProcW(h, msg, key, data))
}

pub(super) unsafe fn preview() -> Option<()> {
    let mut out = Surface::new(880, 380)?;
    out.pixels().fill(0xff242536);
    let area = rect(154, 98, 572, 210);
    let mut image = Surface::new(880, 380)?;
    for (i, c) in image.pixels().iter_mut().enumerate() {
        *c = 0xff253b68 + ((i % 880) as u32 / 8) * 0x10000 + ((i / 880) as u32 / 4) * 0x100;
    }
    let mut s = Selection::new(null_mut(), POINT::default(), image);
    s.prepare_background();
    s.layout(s.monitor);
    s.draw(out.dc);
    out.opaque();
    std::fs::write("ui-previews/selection-start.png", out.encode(false)?).ok()?;
    s.area = area;
    s.layout(s.monitor);
    s.activate(Item::Tool(Tool::Text));
    s.activate(Item::Color(6));
    s.activate(Item::FontSize(4));
    s.press(POINT { x: 247, y: 117 });
    for c in "WinUtil Screenshot".encode_utf16() {
        s.ink.character(c)
    }
    s.ink.commit();
    s.activate(Item::Color(2));
    s.activate(Item::Tool(Tool::Step));
    s.press(POINT { x: 214, y: 136 });
    s.release(POINT { x: 214, y: 136 });
    s.activate(Item::Tool(Tool::Arrow));
    s.press(POINT { x: 634, y: 189 });
    s.release(POINT { x: 514, y: 153 });
    s.activate(Item::Tool(Tool::Arrow));
    s.draw(out.dc);
    out.opaque();
    std::fs::write("ui-previews/selection.png", out.encode(false)?).ok()
}
pub(super) fn self_test() -> Option<()> {
    let b = rect(-1920, 0, 3840, 1080);
    let r = rect(-500, 100, 700, 400);
    let m = Drag::Move.apply(r, POINT::default(), POINT { x: -2000, y: 800 }, b);
    (m.left == b.left && m.bottom == b.bottom && width(m) == 700).then_some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    unsafe fn click(s: &mut Selection, item: Item) {
        let cell = s.tools.buttons.iter().find(|x| x.0 == item).unwrap().1;
        let p = POINT { x: cell.x + cell.w as i32 / 2, y: cell.y + cell.h as i32 / 2 };
        assert_eq!(s.press(p), None);
        s.release(p);
    }
    unsafe fn fixture() -> Selection {
        let mut image = Surface::new(880, 460).unwrap();
        for (i, p) in image.pixels().iter_mut().enumerate() {
            *p = 0xff000000 | i as u32;
        }
        let mut s = Selection::new(null_mut(), POINT::default(), image);
        s.press(POINT { x: 130, y: 60 });
        s.release(POINT { x: 650, y: 315 });
        s
    }
    #[test]
    fn pinned_toolbar_before_during_and_after_selection() {
        unsafe {
            let mut s = Selection::new(null_mut(), POINT::default(), Surface::new(1200, 800).unwrap());
            s.layout(s.monitor);
            let dock = s.tools.rect;
            assert_eq!(dock.x * 2 + dock.w as i32, 1200);
            assert_eq!(dock.y, 16);
            click(&mut s, Item::Act(Action::Copy));
            click(&mut s, Item::Tool(Tool::Arrow));
            assert!(!s.ready());
            let expanded = s.tools.rect;
            assert_eq!(expanded.y, dock.y);
            s.press(POINT { x: 100, y: 150 });
            s.motion(POINT { x: 680, y: 430 });
            assert_eq!(s.panels()[0].0, expanded);
            s.release(POINT { x: 680, y: 430 });
            assert_eq!(s.tools.tool, Some(Tool::Arrow));
            assert_eq!(s.tools.rect, expanded);
            s.press(POINT { x: 150, y: 240 });
            s.release(POINT { x: 330, y: 290 });
            assert!(!s.ink.empty());
            s.key(VK_TAB);
            assert!(s.panels().is_empty());
            s.key(VK_TAB);
            assert_eq!(s.panels()[0].0, expanded);
            s.layout(Rect::new(-3840, -400, 3840, 2160));
            assert_eq!(s.tools.rect.y, -376);
            assert!((s.tools.rect.x * 2 + s.tools.rect.w as i32 + 3840).abs() <= 1);
        }
    }

    #[test]
    fn inline_tools_render_export_undo_and_redo() {
        unsafe {
            for tool in [Tool::Arrow, Tool::Rect, Tool::Text, Tool::Step, Tool::Blur, Tool::Pen, Tool::Highlighter, Tool::Ellipse] {
                let mut s = fixture();
                let mut before = s.crop().unwrap();
                if matches!(tool, Tool::Pen | Tool::Highlighter | Tool::Ellipse) {
                    click(&mut s, Item::More);
                }
                click(&mut s, Item::Tool(tool));
                assert_eq!(s.tools.tool, Some(tool));
                click(&mut s, Item::Color(1));
                if tool == Tool::Text {
                    click(&mut s, Item::Bold);
                    click(&mut s, Item::FontSize(3));
                } else {
                    click(&mut s, Item::Size(2));
                }
                s.press(POINT { x: 220, y: 121 });
                if tool == Tool::Text {
                    for c in "Zażółć".encode_utf16() {
                        s.ink.character(c)
                    }
                    s.ink.commit();
                }
                s.release(POINT { x: 365, y: 180 });
                let mut after = s.crop().unwrap();
                assert_ne!(before.pixels(), after.pixels(), "{tool:?}");
                let mut preview = s.render(true).unwrap();
                preview.opaque();
                assert!(after.pixels() == preview.pixels());
                click(&mut s, Item::Undo);
                assert!(before.pixels() == s.crop().unwrap().pixels());
                click(&mut s, Item::Redo);
                assert!(after.pixels() == s.crop().unwrap().pixels());
            }
        }
    }

    #[test]
    fn edit_stays_inline_and_select_moves_the_stroke() {
        unsafe {
            let mut s = fixture();
            click(&mut s, Item::Act(Action::Edit));
            assert_eq!(s.tools.tool, Some(Tool::Pen));
            s.press(POINT { x: 240, y: 160 });
            s.release(POINT { x: 320, y: 160 });
            click(&mut s, Item::Tool(Tool::Select));
            s.press(POINT { x: 250, y: 160 });
            s.release(POINT { x: 250, y: 190 });
            assert!(s.ink.hit(Point::new(250, 190)).is_some());
            assert_eq!(s.area.left, 130);
            s.press(POINT { x: 300, y: 250 });
            s.release(POINT { x: 340, y: 260 });
            assert_eq!(s.area.left, 170);
        }
    }
    #[test]
    fn crop_uses_original_pixels_on_negative_origin_display() {
        unsafe {
            let bounds = rect(-900, -80, 880, 380);
            let area = rect(-810, -40, 400, 240);
            let mut image = Surface::new(880, 380).unwrap();
            for (i, pixel) in image.pixels().iter_mut().enumerate() {
                *pixel = 0xff000000 | i as u32;
            }
            let mut s = Selection::new(null_mut(), POINT { x: bounds.left, y: bounds.top }, image);
            s.area = area;
            let mut out = s.crop().unwrap();
            assert_eq!((out.w, out.h), (400, 240));
            for (i, pixel) in out.pixels().iter().enumerate() {
                let source = (40 + i / 400) * 880 + 90 + i % 400;
                assert_eq!(*pixel, 0xff000000 | source as u32);
            }
        }
    }

    #[test]
    #[ignore = "requires a Windows desktop with foreground activation"]
    fn native_picker_lifetime() {
        unsafe {
            let owner = CreateWindowExW(WS_EX_TOOLWINDOW, w!("STATIC"), null(), WS_POPUP, 0, 0, 1, 1, null_mut(), null_mut(), GetModuleHandleW(null()), null());
            assert!(!owner.is_null());
            let image = Surface::new(880, 380).unwrap();
            let h = with_state(|state| {
                let s = Selection::start(owner, POINT { x: 0, y: 0 }, image).unwrap();
                let h = s.hwnd;
                state.region = Some(s);
                h
            })
            .unwrap();
            UpdateWindow(h);
            assert!(GetCapture().is_null());
            let start = POINT { x: 150, y: 120 };
            assert_eq!(WindowFromPoint(start), h);
            SendMessageW(h, WM_LBUTTONDOWN, 1, (120 << 16) | 150);
            assert_eq!(GetCapture(), h);
            SendMessageW(h, WM_MOUSEMOVE, 1, (150 << 16) | 420);
            UpdateWindow(h);
            assert_eq!(WindowFromPoint(POINT { x: 510, y: 170 }), h);
            SendMessageW(h, WM_LBUTTONUP, 0, (160 << 16) | 500);
            assert!(GetCapture().is_null());
            with_state(|state| {
                let s = state.region.as_ref().unwrap();
                assert_eq!(bounds(s.area), Rect::new(150, 120, 350, 40));
                assert_eq!(WindowFromPoint(POINT { x: 10, y: 180 }), h);
                assert_eq!(s.panels().len(), 1);
            })
            .unwrap();
            UpdateWindow(h);
            SendMessageW(h, WM_KEYDOWN, VK_ESCAPE as _, 0);
            assert!(GetCapture().is_null());
            assert_eq!(IsWindow(h), 0);
            DestroyWindow(owner);
        }
    }

    #[test]
    #[ignore = "requires an interactive Windows desktop"]
    fn native_drag_4k_and_save() {
        use windows_sys::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
        unsafe {
            let com = CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
            let dir = std::env::temp_dir().join(format!("WinUtil-picker-{}", std::process::id()));
            std::fs::create_dir(&dir).unwrap();
            let mut image = Surface::new(3840, 2160).unwrap();
            image.pixels().fill(0xff253b68);
            let h = with_state(|state| {
                state.cfg.folder = dir.clone();
                state.cfg.jpeg = false;
                let s = Selection::start(null_mut(), POINT::default(), image).unwrap();
                let h = s.hwnd;
                state.region = Some(s);
                h
            })
            .unwrap();
            let mouse = |msg, x: i32, y: i32| {
                SendMessageW(h, msg, usize::from(msg != WM_LBUTTONUP), ((y << 16) | x) as isize);
                UpdateWindow(h);
            };
            let drag = |x, y, u, v| {
                mouse(WM_LBUTTONDOWN, x, y);
                mouse(WM_MOUSEMOVE, u, v);
                mouse(WM_LBUTTONUP, u, v);
            };
            let button = |item| {
                let r = with_state(|state| state.region.as_ref().unwrap().tools.buttons.iter().find(|b| b.0 == item).unwrap().1).unwrap();
                let (x, y) = (r.x + r.w as i32 / 2, r.y + r.h as i32 / 2);
                mouse(WM_LBUTTONDOWN, x, y);
                mouse(WM_LBUTTONUP, x, y);
            };
            UpdateWindow(h);
            let (dock, copy) = with_state(|state| {
                let s = state.region.as_ref().unwrap();
                (s.tools.rect, s.tools.buttons.iter().find(|b| b.0 == Item::Act(Action::Copy)).unwrap().1)
            })
            .unwrap();
            let pump = || {
                let mut msg = MSG::default();
                // Dispatch composition events without mixing physical and simulated drags.
                while PeekMessageW(&mut msg, null_mut(), 0, WM_MOUSEFIRST - 1, PM_REMOVE) != 0 || PeekMessageW(&mut msg, null_mut(), WM_MOUSELAST + 1, 0xffff, PM_REMOVE) != 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                DwmFlush();
            };
            let presented = |inside: (i32, i32), outside: (i32, i32), edge: i32| {
                let start = std::time::Instant::now();
                loop {
                    pump();
                    let screen = GetDC(null_mut());
                    let bright = GetPixel(screen, inside.0, inside.1);
                    let dim = GetPixel(screen, outside.0, outside.1);
                    let border = GetPixel(screen, edge, 200);
                    let chip = GetPixel(screen, copy.x + copy.w as i32 / 4, copy.y + copy.h as i32 / 4);
                    ReleaseDC(null_mut(), screen);
                    if border == 0xffffff && bright == 0x683b25 && (dim & 255).abs_diff(20) <= 2 && ((dim >> 16) & 255).abs_diff(57) <= 2 {
                        if copy.x >= 0 && copy.right() < 3840 && copy.y >= 0 && copy.bottom() < 2160 {
                            assert_ne!(chip, dim, "missing Copy button");
                            assert_ne!(chip, bright, "missing Copy button");
                        }
                        break;
                    }
                    assert!(start.elapsed().as_secs() < 2, "unexpected pixels {bright:x} {dim:x}");
                }
            };

            let check_pixel = |x: i32, y: i32, expected: u32| {
                let start = std::time::Instant::now();
                loop {
                    pump();
                    let screen = GetDC(null_mut());
                    let pixel = GetPixel(screen, x, y);
                    ReleaseDC(null_mut(), screen);
                    if pixel == expected {
                        break;
                    }
                    assert!(start.elapsed().as_secs() < 2, "at {x},{y}: {pixel:x} expected {expected:x}");
                }
            };
            if copy.x >= 0 && copy.right() < 3840 && copy.y >= 0 && copy.bottom() < 2160 {
                let x = copy.x + copy.w as i32 / 4;
                let y = copy.y + copy.h as i32 / 4;
                let color = with_state(|state| {
                    let s = state.region.as_ref().unwrap();
                    let mut out = Surface::new(dock.w as _, dock.h as _).unwrap();
                    s.paint_panel(0, dock, out.pixels(), dock.w as _, dock.h as _);
                    GetPixel(out.dc, x - dock.x, y - dock.y)
                })
                .unwrap();
                check_pixel(x, y, color);
            }
            mouse(WM_LBUTTONDOWN, 100, 100);
            let mut timings = Vec::new();
            for i in 0..16 {
                let x = 380 + 20 * i;
                let start = std::time::Instant::now();
                mouse(WM_MOUSEMOVE, x, 320);
                presented((x - 2, 200), (x + 2, 200), x);
                timings.push(start.elapsed());
            }
            timings.sort();
            println!("Move to desktop pixel check (incl. DwmFlush + readback): median {:?}, max {:?}", timings[8], timings[15]);
            mouse(WM_MOUSEMOVE, 2900, 1600);
            with_state(|state| {
                let s = state.region.as_mut().unwrap();
                assert_eq!(s.panels()[0].0, dock);
                assert!(s.scene.is_some());
                assert!(s.frame.is_none() && s.dimmed.is_none());
                s.prepare_background();
                let frame = Surface::new(3840, 2160).unwrap();
                s.draw(frame.dc);
                assert_eq!(GetPixel(frame.dc, 100, 100), 0x683b25);
                assert_eq!(GetPixel(frame.dc, 99, 99), 0xffffff);
                assert_eq!(GetPixel(frame.dc, 96, 96), 0x392014);
                s.dimmed = None;
            })
            .unwrap();
            let start = std::time::Instant::now();
            for i in 1..=100 {
                mouse(WM_MOUSEMOVE, 2900 + i * 5, 1600 + i * 3);
            }
            GdiFlush();
            println!("4K drag CPU mean {:.4} ms", start.elapsed().as_secs_f64() * 10.);
            mouse(WM_LBUTTONUP, 800, 550);
            presented((130, 130), (96, 96), 99);
            drag(350, 250, 400, 300);
            presented((830, 500), (130, 130), 149);
            assert_eq!(WindowFromPoint(POINT { x: 852, y: 602 }), h);
            drag(852, 602, 902, 652);
            with_state(|state| {
                assert_eq!(bounds(state.region.as_ref().unwrap().area), Rect::new(150, 150, 750, 500));
            })
            .unwrap();
            button(Item::Tool(Tool::Arrow));
            drag(250, 250, 500, 350);
            let (expected, arrow) = with_state(|state| {
                assert!(state.region.as_ref().unwrap().scene.is_some());
                let mut out = state.region.as_ref().unwrap().crop().unwrap();
                // Midpoint of the arrow, relative to the moved crop.
                assert_ne!(out.pixels()[150 * 750 + 225], 0xff253b68);
                assert_eq!(out.pixels()[0], 0xff253b68);
                (out.encode(false).unwrap(), GetPixel(out.dc, 225, 150))
            })
            .unwrap();
            check_pixel(375, 300, arrow);
            button(Item::Act(Action::Save));
            assert_eq!(IsWindow(h), 0);
            let file = dir.join("Screenshot_1.png");
            let png = std::fs::read(&file).unwrap();
            assert!(png == expected);
            assert_eq!(&png[16..20], &750u32.to_be_bytes());
            assert_eq!(&png[20..24], &500u32.to_be_bytes());
            std::fs::remove_file(file).unwrap();
            std::fs::remove_dir(dir).unwrap();
            if com >= 0 {
                CoUninitialize();
            }
        }
    }

    #[test]
    fn corners_keep_opposite_edge_and_clamp() {
        let b = rect(-1920, -50, 3840, 1130);
        let r = rect(-300, 10, 700, 450);
        for i in 0..4 {
            let a = corner(r, i);
            let opposite = corner(r, 3 - i);
            let moved = Drag::Corner(i).apply(r, a, opposite, b);
            assert_eq!((width(moved), height(moved)), (MIN, MIN));
            let fixed = corner(moved, 3 - i);
            assert_eq!((fixed.x, fixed.y), (opposite.x, opposite.y));
        }
    }
}
