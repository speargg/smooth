//! The native picker keeps immutable strokes in desktop coordinates.
//! Drawing and exporting use the same rasterizer, without a document editor.
use std::rc::Rc;
use winutil_markup::{
    annotate::*,
    sdf::Canvas,
    toolbar::{Action, Item, Tool, Toolbar},
    Point, Rect,
};
type Strokes = Vec<Rc<Annotation>>;
#[derive(Default)]
pub(super) struct Ink {
    strokes: Strokes,
    undo: Vec<Strokes>,
    redo: Vec<Strokes>,
    draft: Option<(Point, Annotation)>,
    moving: Option<(usize, Point)>,
    selected: Option<usize>,
    caret: usize,
    high: Option<u16>,
}
impl Ink {
    fn changed(&mut self) {
        self.undo.push(self.strokes.clone());
        self.redo.clear();
        self.selected = None;
    }
    pub fn hit(&self, p: Point) -> Option<usize> {
        self.strokes.iter().rposition(|a| a.hit(p))
    }
    pub fn typing(&self) -> bool {
        matches!(self.draft, Some((_, Annotation::Text { .. })))
    }
    pub fn busy(&self) -> bool {
        self.draft.is_some() || self.moving.is_some()
    }
    pub fn update(&self, t: &mut Toolbar) {
        t.can_undo = !self.undo.is_empty() || self.draft.is_some();
        t.has_redo = !self.redo.is_empty();
    }
    pub fn commit(&mut self) {
        self.moving = None;
        self.high = None;
        let Some((_, a)) = self.draft.take() else {
            return;
        };
        let valid = match &a {
            Annotation::Text { text, .. } => !text.trim().is_empty(),
            Annotation::Pen { pts, .. } | Annotation::Marker { pts, .. } => pts.len() > 1,
            Annotation::Arrow { a, b, .. } => a != b,
            Annotation::Rect { r, .. } | Annotation::Ellipse { r, .. } | Annotation::Pixelate(r) => !r.is_empty(),
            Annotation::Step { .. } => true,
        };
        if valid {
            self.changed();
            self.strokes.push(Rc::new(a));
        }
    }
    pub fn activate(&mut self, t: &mut Toolbar, item: Item) {
        self.commit();
        let more = t.more;
        t.more = false;
        match item {
            Item::Tool(tool) => t.tool = if t.tool == Some(tool) { None } else { Some(tool) },
            Item::Act(Action::Edit) => t.tool = Some(Tool::Pen),
            Item::More => t.more = !more,
            Item::Undo => {
                if let Some(prev) = self.undo.pop() {
                    self.redo.push(std::mem::replace(&mut self.strokes, prev));
                }
            }
            Item::Redo => {
                if let Some(next) = self.redo.pop() {
                    self.undo.push(std::mem::replace(&mut self.strokes, next));
                }
            }
            Item::Size(n) => t.size = n,
            Item::Color(n) => t.color = n,
            Item::FontSize(n) => t.font_size = n,
            Item::Bold => t.bold = !t.bold,
            _ => {}
        }
        self.selected = None;
        self.update(t)
    }
    pub fn remove(&mut self) {
        if let Some(i) = self.selected.take() {
            self.changed();
            self.strokes.remove(i);
        }
    }
    pub fn start(&mut self, t: &Toolbar, p: Point) -> bool {
        self.commit();
        self.selected = None;
        let rgb = PALETTE[t.color];
        let w = SIZES[t.size as usize] as f64;
        let r = Rect::from_drag(p, p);
        let a = match t.tool {
            Some(Tool::Pen) => Annotation::Pen { pts: vec![p], w, rgb },
            Some(Tool::Highlighter) => Annotation::Marker { pts: vec![p], w: MARKER_SIZES[t.size as usize] as f64, rgb },
            Some(Tool::Arrow) => Annotation::Arrow { a: p, b: p, w, rgb },
            Some(Tool::Rect) => Annotation::Rect { r, w, rgb },
            Some(Tool::Ellipse) => Annotation::Ellipse { r, w, rgb },
            Some(Tool::Blur) => Annotation::Pixelate(r),
            Some(Tool::Text) => {
                self.caret = 0;
                Annotation::Text { pos: p, text: String::new(), px: TEXT_SIZES[t.font_size as usize] as f64, bold: t.bold, rgb }
            }
            Some(Tool::Step) => Annotation::Step { c: p, n: 1 + self.strokes.iter().filter(|a| matches!(a.as_ref(), Annotation::Step { .. })).count() as u32, rgb },
            _ => {
                self.selected = self.hit(p);
                self.moving = self.selected.map(|i| (i, p));
                return self.moving.is_some();
            }
        };
        self.draft = Some((p, a));
        true
    }
    pub fn motion(&mut self, p: Point) {
        if let Some((i, prev)) = self.moving {
            if prev != p {
                if self.selected.is_some() {
                    self.changed();
                }
                Rc::make_mut(&mut self.strokes[i]).translate(p.x - prev.x, p.y - prev.y);
                self.moving = Some((i, p));
            }
        }
        if let Some((a, stroke)) = &mut self.draft {
            match stroke {
                Annotation::Pen { pts, .. } | Annotation::Marker { pts, .. } => {
                    if pts.last() != Some(&p) {
                        pts.push(p)
                    }
                }
                Annotation::Arrow { b, .. } => *b = p,
                Annotation::Rect { r, .. } | Annotation::Ellipse { r, .. } | Annotation::Pixelate(r) => *r = Rect::from_drag(*a, p),
                Annotation::Step { c, .. } => *c = p,
                _ => {}
            }
        }
    }
    pub fn character(&mut self, key: u16) {
        if let Some((_, Annotation::Text { text, .. })) = &mut self.draft {
            if (0xd800..=0xdbff).contains(&key) {
                self.high = Some(key);
                return;
            }
            for c in char::decode_utf16(self.high.take().into_iter().chain([key])).flatten() {
                if c == '\u{8}' {
                    if let Some((i, _)) = text[..self.caret].char_indices().next_back() {
                        text.remove(i);
                        self.caret = i;
                    }
                } else if !c.is_control() {
                    text.insert(self.caret, c);
                    self.caret += c.len_utf8();
                }
            }
        }
    }
    pub fn text_key(&mut self, key: u16) {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
        if let Some((_, Annotation::Text { text, .. })) = &mut self.draft {
            match key {
                VK_LEFT => self.caret = text[..self.caret].char_indices().next_back().map_or(0, |(i, _)| i),
                VK_RIGHT => self.caret += text[self.caret..].chars().next().map_or(0, char::len_utf8),
                VK_DELETE if self.caret < text.len() => {
                    text.remove(self.caret);
                }
                VK_HOME => self.caret = 0,
                VK_END => self.caret = text.len(),
                _ => {}
            }
        }
    }
    pub fn render(&self, buf: &mut [u32], r: Rect, preview: bool) {
        let (w, h) = (r.w as usize, r.h as usize);
        for a in self.strokes.iter().map(Rc::as_ref).chain(self.draft.iter().map(|(_, a)| a)) {
            if let Annotation::Pixelate(b) = a {
                if let Some(b) = b.intersection(&r) {
                    pixelate_canvas(buf, w, h, b.translated(-r.x, -r.y), PIX_BLOCK as i32);
                }
            } else {
                a.render_phys(&mut Canvas::new(buf, w, h, 1.), r, 1.);
            }
        }
        if preview {
            if let Some((_, Annotation::Text { pos, text, px, bold, rgb })) = &self.draft {
                let x = pos.x - r.x + text_extent(&text[..self.caret], *px, *bold).0.round() as i32;
                let mut cv = Canvas::new(buf, w, h, 1.);
                for y in 0..*px as i32 {
                    cv.blend(x, pos.y - r.y + y, *rgb, 1.)
                }
            }
        }
    }
    pub fn empty(&self) -> bool {
        self.strokes.is_empty() && self.draft.is_none()
    }
}
