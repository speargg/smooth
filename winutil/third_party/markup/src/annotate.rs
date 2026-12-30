//! Flameshot-style annotations: vector shapes kept in virtual logical coords.
//! Committed strokes rasterize once into an ARGB overlay layer (sized like the
//! virtual canvas); the output path re-rasterizes the same list onto the
//! stitched image — `stitch` normalizes to scale 1.0 so coords map 1:1.

use crate::sdf::{ellipse_sdf, rrect_sdf, seg_sdf, stroke_cov, Canvas};
use crate::{Point, Rect};
use ab_glyph::{point, Font, FontVec, ScaleFont};
use std::collections::HashMap;
use std::sync::OnceLock;

pub const SIZES: [f32; 3] = [2.0, 3.6, 6.0];
pub const MARKER_SIZES: [f32; 3] = [6.0, 9.5, 14.0];
pub const MARKER_ALPHA: f32 = 0.42;
pub const TEXT_SIZES: [f32; 6] = [12.0, 14.0, 18.0, 24.0, 32.0, 48.0];
pub const TEXT_LABELS: [&str; 6] = ["12", "14", "18", "24", "32", "48"];
pub const PIX_BLOCK: f32 = 8.0;
pub const STEP_R: f32 = 12.0;
pub const PALETTE: [u32; 8] = qs_theme::ANNOTATION;
const MARKER_A: f64 = MARKER_ALPHA as f64;
/// Index into `TEXT_SIZES` armed by default — 14 px.
pub const TEXT_SIZE_DEFAULT: usize = 1;
const STEP_PX: f64 = 13.0;
// pixelate drag-preview outline reads dynamic `qs_theme::accent()` at draw time

#[derive(Clone)]
pub enum Annotation {
    Pen {
        pts: Vec<Point>,
        w: f64,
        rgb: u32,
    },
    Marker {
        pts: Vec<Point>,
        w: f64,
        rgb: u32,
    },
    Arrow {
        a: Point,
        b: Point,
        w: f64,
        rgb: u32,
    },
    Rect {
        r: Rect,
        w: f64,
        rgb: u32,
    },
    Ellipse {
        r: Rect,
        w: f64,
        rgb: u32,
    },
    /// Destructive pixel edit — kept in the list so output ordering survives.
    Pixelate(Rect),
    /// Placed text — `pos` is the top-left of the line (logical coords).
    Text {
        pos: Point,
        text: String,
        /// font size, logical px
        px: f64,
        bold: bool,
        rgb: u32,
    },
    /// Numbered badge centred on `c`.
    Step {
        c: Point,
        n: u32,
        rgb: u32,
    },
}

impl Annotation {
    /// Whether the Select tool can grab it — pixelate is a destructive
    /// canvas edit, not a movable block (its undo lives on the pixel
    /// backup path).
    pub fn movable(&self) -> bool {
        !matches!(self, Self::Pixelate(_))
    }

    /// Pick test at logical point: strokes hit near their centreline
    /// (stroke width + a grab margin), text hits inside its bbox.
    pub fn hit(&self, p: Point) -> bool {
        if !self.movable() {
            return false;
        }
        match self {
            Self::Text { .. } | Self::Step { .. } => {
                let b = self.bbox();
                p.x >= b.x && p.x < b.right() && p.y >= b.y && p.y < b.bottom()
            }
            _ => {
                let w = self.params().map(|(w, ..)| w).unwrap_or(2.0);
                // shape SDFs are signed — hit only on the stroke ring,
                // not the hollow interior
                self.dist(p.x as f64, p.y as f64).abs() <= w / 2.0 + 5.0
            }
        }
    }

    /// Byte index of the text gap nearest logical `p` — used to place the
    /// editing caret on click. `None` for non-Text annotations.
    pub fn text_index_at(&self, p: Point) -> Option<usize> {
        let Self::Text { pos, text, px, bold, .. } = self else {
            return None;
        };
        let rel = (p.x - pos.x) as f64;
        let mut best = 0usize;
        let mut best_d = f64::INFINITY;
        for i in text.char_indices().map(|(i, _)| i).chain(std::iter::once(text.len())) {
            let (w, _) = text_extent(&text[..i], *px, *bold);
            let d = (w - rel).abs();
            if d < best_d {
                best = i;
                best_d = d;
            }
        }
        Some(best)
    }

    /// Shift all geometry by a logical delta.
    pub fn translate(&mut self, dx: i32, dy: i32) {
        match self {
            Self::Pen { pts, .. } | Self::Marker { pts, .. } => {
                for p in pts {
                    p.x += dx;
                    p.y += dy;
                }
            }
            Self::Arrow { a, b, .. } => {
                a.x += dx;
                a.y += dy;
                b.x += dx;
                b.y += dy;
            }
            Self::Rect { r, .. } | Self::Ellipse { r, .. } | Self::Pixelate(r) => {
                r.x += dx;
                r.y += dy;
            }
            Self::Text { pos, .. } | Self::Step { c: pos, .. } => {
                pos.x += dx;
                pos.y += dy;
            }
        }
    }

    /// Stroke params (width, rgb, alpha); `None` for pixel edits.
    fn params(&self) -> Option<(f64, u32, f64)> {
        Some(match self {
            Self::Pen { w, rgb, .. } => (*w, *rgb, 1.0),
            Self::Marker { w, rgb, .. } => (*w, *rgb, MARKER_A),
            Self::Arrow { w, rgb, .. } | Self::Rect { w, rgb, .. } | Self::Ellipse { w, rgb, .. } => (*w, *rgb, 1.0),
            Self::Pixelate(_) | Self::Text { .. } | Self::Step { .. } => return None,
        })
    }

    /// Distance to the stroke centreline at logical point (lx, ly).
    fn dist(&self, lx: f64, ly: f64) -> f64 {
        match self {
            Self::Pen { pts, .. } | Self::Marker { pts, .. } => poly_dist(pts, lx, ly),
            Self::Arrow { a, b, w, .. } => arrow_dist(*a, *b, *w, lx, ly),
            Self::Rect { r, .. } => rrect_sdf(lx, ly, r.x as f64 + r.w as f64 / 2.0, r.y as f64 + r.h as f64 / 2.0, r.w as f64 / 2.0, r.h as f64 / 2.0, 1.5),
            Self::Ellipse { r, .. } => ellipse_sdf(lx, ly, r.x as f64 + r.w as f64 / 2.0, r.y as f64 + r.h as f64 / 2.0, r.w as f64 / 2.0, r.h as f64 / 2.0),
            Self::Pixelate(_) | Self::Text { .. } | Self::Step { .. } => f64::INFINITY,
        }
    }

    /// Bounding rect (logical) inflated by the stroke pad.
    pub fn bbox(&self) -> Rect {
        let mut b = match self {
            Self::Pen { pts, .. } | Self::Marker { pts, .. } => {
                let Some(&p0) = pts.first() else {
                    return Rect::default();
                };
                pts.iter().fold(Rect::new(p0.x, p0.y, 0, 0), |b, p| {
                    let x = b.x.min(p.x);
                    let y = b.y.min(p.y);
                    Rect::new(x, y, (b.right().max(p.x) - x) as u32, (b.bottom().max(p.y) - y) as u32)
                })
            }
            Self::Arrow { a, b, .. } => Rect::from_drag(*a, *b),
            Self::Step { c, .. } => {
                let sr = STEP_R as i32;
                Rect::new(c.x - sr, c.y - sr, (sr * 2) as u32, (sr * 2) as u32)
            }
            Self::Rect { r, .. } | Self::Ellipse { r, .. } | Self::Pixelate(r) => *r,
            Self::Text { pos, text, px, bold, .. } => {
                let (w, h) = text_extent(text, *px, *bold);
                Rect::new(pos.x, pos.y, w.ceil() as u32 + 2, h.ceil() as u32 + 2)
            }
        };
        let pad = 4 + self.params().map(|(w, ..)| (w / 2.0).ceil() as i32).unwrap_or(0);
        b.x -= pad;
        b.y -= pad;
        b.w += (pad * 2) as u32;
        b.h += (pad * 2) as u32;
        b
    }

    /// Rasterize into the logical-res ARGB layer. Cell (i,j) of the layer
    /// corresponds to logical position `off + (i,j)`.
    pub fn render_into(&self, layer: &mut ArgbLayer, off: Point) {
        let Some((w, rgb, alpha)) = self.params() else {
            return;
        };
        let bb = self.bbox();
        let x0 = (bb.x - off.x).max(0);
        let y0 = (bb.y - off.y).max(0);
        let x1 = (bb.right() - off.x).min(layer.w as i32);
        let y1 = (bb.bottom() - off.y).min(layer.h as i32);
        for cy in y0..y1 {
            for cx in x0..x1 {
                let d = self.dist(off.x as f64 + cx as f64 + 0.5, off.y as f64 + cy as f64 + 0.5);
                let a = stroke_cov(d, w, 1.0) * alpha;
                if a > 0.0 {
                    layer.blend(cx, cy, rgb, a);
                }
            }
        }
    }

    /// Render at physical res into a blending target — used both for the
    /// in-progress preview and for committing strokes into a window's
    /// physical-size ARGB layer, so what you see while dragging is exactly
    /// what gets committed (no logical->physical upsample blur).
    pub fn render_phys(&self, t: &mut impl Blend, vrect: Rect, scale: f64) {
        if let Self::Pixelate(r) = self {
            // drag preview for pixelate: thin accent outline
            let x0 = ((r.x - vrect.x).max(0) as f64 * scale).round() as i32;
            let y0 = ((r.y - vrect.y).max(0) as f64 * scale).round() as i32;
            let x1 = ((r.right() - vrect.x) as f64 * scale).round() as i32;
            let y1 = ((r.bottom() - vrect.y) as f64 * scale).round() as i32;
            for x in x0..x1 {
                t.blend(x, y0, qs_theme::accent(), 0.9);
                t.blend(x, y1 - 1, qs_theme::accent(), 0.9);
            }
            for y in y0..y1 {
                t.blend(x0, y, qs_theme::accent(), 0.9);
                t.blend(x1 - 1, y, qs_theme::accent(), 0.9);
            }
            return;
        }
        if let Self::Step { c, n, rgb } = self {
            let (cx, cy) = ((c.x - vrect.x) as f64 * scale, (c.y - vrect.y) as f64 * scale);
            let r = STEP_R as f64 * scale;
            for py in (cy - r - 2.0) as i32..=(cy + r + 2.0) as i32 {
                for px in (cx - r - 2.0) as i32..=(cx + r + 2.0) as i32 {
                    let d = (px as f64 + 0.5 - cx).hypot(py as f64 + 0.5 - cy) / scale - STEP_R as f64;
                    let a = crate::sdf::fill_cov(d, scale);
                    if a > 0.0 {
                        t.blend(px, py, *rgb, a);
                    }
                }
            }
            let label = n.to_string();
            let (w, h) = text_extent(&label, STEP_PX, true);
            let pos = Point::new((c.x as f64 - w / 2.0).round() as i32, (c.y as f64 - h / 2.0).round() as i32);
            render_text(t, pos, &label, STEP_PX, true, qs_theme::best_text(*rgb), vrect, scale);
            return;
        }
        if let Self::Text { pos, text, px, bold, rgb } = self {
            render_text(t, *pos, text, *px, *bold, *rgb, vrect, scale);
            return;
        }
        let Some((w, rgb, alpha)) = self.params() else {
            return;
        };
        let Some(bb) = self.bbox().intersection(&vrect) else {
            return;
        };
        // Scan only the short segments that cross each row. Use maximum
        // coverage at joins so translucent marker strokes do not darken.
        if let Self::Pen { pts, .. } | Self::Marker { pts, .. } = self {
            if scale == 1.0 {
                let pad = (w / 2.).ceil() as i32 + 1;
                let mut rows = vec![Vec::new(); bb.h as usize];
                for pair in pts.windows(2) {
                    let (a, b) = (pair[0], pair[1]);
                    for y in (a.y.min(b.y) - pad).max(bb.y)..(a.y.max(b.y) + pad + 1).min(bb.bottom()) {
                        rows[(y - bb.y) as usize].push((a, b));
                    }
                }
                let mut line = vec![0.0f64; bb.w as usize];
                for (offset, segments) in rows.iter().enumerate() {
                    let y = bb.y + offset as i32;
                    let mut lo = bb.right();
                    let mut hi = bb.x;
                    for &(a, b) in segments {
                        let left = (a.x.min(b.x) - pad).max(bb.x);
                        let right = (a.x.max(b.x) + pad + 1).min(bb.right());
                        lo = lo.min(left);
                        hi = hi.max(right);
                        for x in left..right {
                            let d = seg_sdf(x as f64 + 0.5, y as f64 + 0.5, a.x as f64, a.y as f64, b.x as f64, b.y as f64);
                            let value = &mut line[(x - bb.x) as usize];
                            *value = value.max(stroke_cov(d, w, scale));
                        }
                    }
                    for x in lo..hi {
                        let coverage = std::mem::take(&mut line[(x - bb.x) as usize]);
                        if coverage > 0. {
                            t.blend(x - vrect.x, y - vrect.y, rgb, coverage * alpha)
                        }
                    }
                }
                return;
            }
        }
        let x0 = ((bb.x - vrect.x).max(0) as f64 * scale) as i32;
        let y0 = ((bb.y - vrect.y).max(0) as f64 * scale) as i32;
        let x1 = ((bb.right() - vrect.x) as f64 * scale) as i32;
        let y1 = ((bb.bottom() - vrect.y) as f64 * scale) as i32;
        for y in y0..y1 {
            for x in x0..x1 {
                let lx = vrect.x as f64 + (x as f64 + 0.5) / scale;
                let ly = vrect.y as f64 + (y as f64 + 0.5) / scale;
                let a = stroke_cov(self.dist(lx, ly), w, scale) * alpha;
                if a > 0.0 {
                    t.blend(x, y, rgb, a);
                }
            }
        }
    }
}

fn poly_dist(pts: &[Point], x: f64, y: f64) -> f64 {
    pts.windows(2).fold(f64::INFINITY, |d, s| d.min(seg_sdf(x, y, s[0].x as f64, s[0].y as f64, s[1].x as f64, s[1].y as f64)))
}

/// Shaft + two wings rotated ±28° off the backward direction; head length
/// grows with stroke width.
fn arrow_dist(a: Point, b: Point, w: f64, x: f64, y: f64) -> f64 {
    let (ax, ay, bx, by) = (a.x as f64, a.y as f64, b.x as f64, b.y as f64);
    let mut d = seg_sdf(x, y, ax, ay, bx, by);
    let (dx, dy) = (bx - ax, by - ay);
    let len = dx.hypot(dy);
    if len > 1e-3 {
        let (ux, uy) = (-dx / len, -dy / len); // backward
        let hl = (6.0 + w * 2.0).min(len * 0.35);
        let (c, s) = (28f64.to_radians().cos(), 28f64.to_radians().sin());
        for t in [1.0, -1.0] {
            let wx = ux * c - uy * s * t;
            let wy = ux * s * t + uy * c;
            d = d.min(seg_sdf(x, y, bx, by, bx + wx * hl, by + wy * hl));
        }
    }
    d
}

/// ARGB overlay layer (logical res) that alpha-composites strokes over each
/// other; composited onto the opaque surface afterwards.
pub struct ArgbLayer<'a> {
    pub buf: &'a mut [u32], // 0xAARRGGBB
    pub w: usize,
    pub h: usize,
}

impl ArgbLayer<'_> {
    #[inline]
    pub fn blend(&mut self, x: i32, y: i32, rgb: u32, sa: f64) {
        if x < 0 || y < 0 || x >= self.w as i32 || y >= self.h as i32 || sa <= 0.0 {
            return;
        }
        let i = y as usize * self.w + x as usize;
        let d = self.buf[i];
        let da = ((d >> 24) & 0xFF) as f64 / 255.0;
        let oa = sa + da * (1.0 - sa);
        if oa <= 0.0 {
            return;
        }
        let mix = |s: u32, d: u32| ((s as f64 * sa + d as f64 * da * (1.0 - sa)) / oa) as u32;
        self.buf[i] = ((oa * 255.0) as u32) << 24 | mix((rgb >> 16) & 0xFF, (d >> 16) & 0xFF) << 16 | mix((rgb >> 8) & 0xFF, (d >> 8) & 0xFF) << 8 | mix(rgb & 0xFF, d & 0xFF);
    }
}

/// src-over blending target — a softbuffer surface pixel or an ARGB layer
/// cell. Lets `Annotation::render_phys` serve both live preview and
/// physical-res layer commits with one code path.
pub trait Blend {
    fn blend(&mut self, x: i32, y: i32, rgb: u32, a: f64);
}

impl Blend for Canvas<'_> {
    fn blend(&mut self, x: i32, y: i32, rgb: u32, a: f64) {
        Canvas::blend(self, x, y, rgb, a);
    }
}

impl Blend for ArgbLayer<'_> {
    fn blend(&mut self, x: i32, y: i32, rgb: u32, a: f64) {
        ArgbLayer::blend(self, x, y, rgb, a);
    }
}

/// Union bbox of all annotations (logical coords).
pub fn annots_bbox(annots: &[Annotation]) -> Option<Rect> {
    let mut it = annots.iter().map(Annotation::bbox);
    let mut u = it.next()?;
    for b in it {
        let x = u.x.min(b.x);
        let y = u.y.min(b.y);
        u = Rect::new(x, y, (u.right().max(b.right()) - x) as u32, (u.bottom().max(b.bottom()) - y) as u32);
    }
    Some(u)
}

/// Box-average a clipped rectangle on a fresh copy of the captured pixels.
pub fn pixelate_canvas(canvas: &mut [u32], cw: usize, ch: usize, r: Rect, block: i32) {
    let Some(clip) = r.intersection(&Rect::new(0, 0, cw as u32, ch as u32)) else {
        return;
    };
    let (x0, y0) = (clip.x as usize, clip.y as usize);
    let (x1, y1) = (clip.right() as usize, clip.bottom() as usize);
    let b = block.max(1) as usize;
    for by in (y0..y1).step_by(b) {
        for bx in (x0..x1).step_by(b) {
            let (bw, bh) = (b.min(x1 - bx), b.min(y1 - by));
            let (mut sr, mut sg, mut sb, mut n) = (0u64, 0u64, 0u64, 0u64);
            for y in by..by + bh {
                for x in bx..bx + bw {
                    let p = canvas[y * cw + x];
                    sr += ((p >> 16) & 0xFF) as u64;
                    sg += ((p >> 8) & 0xFF) as u64;
                    sb += (p & 0xFF) as u64;
                    n += 1;
                }
            }
            let avg = (((sr / n) as u32) << 16) | (((sg / n) as u32) << 8) | (sb / n) as u32;
            for y in by..by + bh {
                canvas[y * cw + bx..y * cw + bx + bw].fill(avg);
            }
        }
    }
}

/// Bundled Be Vietnam Pro Regular/Bold (OFL — qs-render/fonts/OFL.txt).
fn with_font<T>(_px: f64, bold: bool, f: impl FnOnce(&FontVec) -> T) -> T {
    static REG: OnceLock<FontVec> = OnceLock::new();
    static BOLD: OnceLock<FontVec> = OnceLock::new();
    let font = if bold {
        BOLD.get_or_init(|| FontVec::try_from_vec(include_bytes!("../fonts/BeVietnamPro-Bold.ttf").to_vec()).expect("bundled BeVietnamPro-Bold.ttf must parse"))
    } else {
        REG.get_or_init(|| FontVec::try_from_vec(include_bytes!("../fonts/BeVietnamPro-Regular.ttf").to_vec()).expect("bundled BeVietnamPro-Regular.ttf must parse"))
    };
    f(font)
}

/// (advance width, line height) of `text` at `px` logical — used for the
/// caret position and the annotation bbox.
pub fn text_extent(text: &str, px: f64, bold: bool) -> (f64, f64) {
    with_font(px, bold, |f| {
        let s = f.as_scaled(px as f32);
        let mut w = 0.0f32;
        let mut prev = None;
        for c in text.chars() {
            let id = s.glyph_id(c);
            if let Some(p) = prev {
                w += s.kern(p, id);
            }
            w += s.h_advance(id);
            prev = Some(id);
        }
        (w as f64, s.height() as f64)
    })
}

/// Widest advance of the ASCII digits at `px` — Be Vietnam Pro digits are
/// proportional ('1' is barely half of '4'), so live numeric readouts
/// would jump width every tick without a fixed digit cell.
fn digit_cell(px: f64, bold: bool) -> f64 {
    with_font(px, bold, |f| {
        let s = f.as_scaled(px as f32);
        ('0'..='9').map(|d| s.h_advance(s.glyph_id(d))).fold(0.0f32, f32::max) as f64
    })
}

/// Tabular-digit variant of `text_extent` for live numeric readouts.
pub fn text_extent_tnum(text: &str, px: f64, bold: bool) -> (f64, f64) {
    with_font(px, bold, |f| {
        let s = f.as_scaled(px as f32);
        let cell = digit_cell(px, bold) as f32;
        let mut w = 0.0f32;
        for c in text.chars() {
            w += if c.is_ascii_digit() { cell } else { s.h_advance(s.glyph_id(c)) };
        }
        (w as f64, s.height() as f64)
    })
}

/// Tabular-digit variant of `render_text` — same rasterization, but ASCII
/// digits occupy a fixed cell (glyph centered) so the width of a numeric
/// readout never depends on which digits it currently shows.
#[allow(clippy::too_many_arguments)]
pub fn render_text_tnum(t: &mut impl Blend, pos: Point, text: &str, px: f64, bold: bool, rgb: u32, vrect: Rect, scale: f64) {
    if text.is_empty() {
        return;
    }
    with_font(px, bold, |f| {
        let s = f.as_scaled((px * scale) as f32);
        let cell = digit_cell(px * scale, bold) as f32;
        let mut pen = point((pos.x - vrect.x) as f32 * scale as f32, (pos.y - vrect.y) as f32 * scale as f32 + s.ascent());
        for c in text.chars() {
            let id = s.glyph_id(c);
            let adv = s.h_advance(id);
            let lead = if c.is_ascii_digit() { (cell - adv) * 0.5 } else { 0.0 };
            pen.x += lead;
            if let Some(og) = f.outline_glyph(id.with_scale_and_position((px * scale) as f32, pen)) {
                let bb = og.px_bounds();
                og.draw(|gx, gy, cov| {
                    t.blend(bb.min.x as i32 + gx as i32, bb.min.y as i32 + gy as i32, rgb, cov as f64);
                });
            }
            pen.x += if c.is_ascii_digit() { cell - lead } else { adv };
        }
    });
}

/// Rasterize text at physical res into the blend target. `pos` is the
/// top-left in logical coords; the baseline sits at `pos.y + ascent`.
#[allow(clippy::too_many_arguments)]
fn render_text(t: &mut impl Blend, pos: Point, text: &str, px: f64, bold: bool, rgb: u32, vrect: Rect, scale: f64) {
    if text.is_empty() {
        return;
    }
    with_font(px, bold, |f| {
        let s = f.as_scaled((px * scale) as f32);
        let mut pen = point((pos.x - vrect.x) as f32 * scale as f32, (pos.y - vrect.y) as f32 * scale as f32 + s.ascent());
        let mut prev = None;
        for c in text.chars() {
            let id = s.glyph_id(c);
            if let Some(p) = prev {
                pen.x += s.kern(p, id);
            }
            if let Some(og) = f.outline_glyph(id.with_scale_and_position((px * scale) as f32, pen)) {
                let bb = og.px_bounds();
                og.draw(|gx, gy, cov| {
                    t.blend(bb.min.x as i32 + gx as i32, bb.min.y as i32 + gy as i32, rgb, cov as f64);
                });
            }
            pen.x += s.h_advance(id);
            prev = Some(id);
        }
    });
}

/// Raster resolution of the letter icon masks (grid covers logical ±8).
pub(crate) const ICON_MASK_N: usize = 56;

/// Text-label coverage grid for the toolbar icons — the real font instead
/// of hand-drawn SDF glyphs, so "T", "B" and the size numbers stay legible.
pub(crate) fn label_mask(label: &'static str, bold: bool) -> &'static [f32] {
    static MASKS: OnceLock<HashMap<(&'static str, bool), Vec<f32>>> = OnceLock::new();
    &MASKS.get_or_init(|| {
        let mut m = HashMap::new();
        m.insert(("T", false), raster_label("T", false));
        m.insert(("B", true), raster_label("B", true));
        m.insert(("1", true), raster_label("1", true));
        for lbl in TEXT_LABELS {
            m.insert((lbl, false), raster_label(lbl, false));
        }
        m
    })[&(label, bold)]
}

fn raster_label(label: &str, bold: bool) -> Vec<f32> {
    let n = ICON_MASK_N;
    let mut m = vec![0f32; n * n];
    with_font(16.0, bold, |f| {
        let px = n as f32 * 0.72;
        let s = f.as_scaled(px);
        // lay the run out along a y=0 baseline and keep the outlines
        let mut pen = point(0.0, 0.0);
        let mut prev = None;
        let mut glyphs = Vec::new();
        for c in label.chars() {
            let id = s.glyph_id(c);
            if let Some(p) = prev {
                pen.x += s.kern(p, id);
            }
            if let Some(og) = f.outline_glyph(id.with_scale_and_position(px, pen)) {
                glyphs.push(og);
            }
            pen.x += s.h_advance(id);
            prev = Some(id);
        }
        if glyphs.is_empty() {
            return;
        }
        // union ink bounds -> center the whole run in the grid
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for g in &glyphs {
            let b = g.px_bounds();
            x0 = x0.min(b.min.x);
            y0 = y0.min(b.min.y);
            x1 = x1.max(b.max.x);
            y1 = y1.max(b.max.y);
        }
        let (w, h) = (x1 - x0, y1 - y0);
        for g in &glyphs {
            let bb = g.px_bounds();
            g.draw(|x, y, cov| {
                let gx = (bb.min.x - x0 + x as f32 + (n as f32 - w) / 2.0) as i32;
                let gy = (bb.min.y - y0 + y as f32 + (n as f32 - h) / 2.0) as i32;
                if (0..n as i32).contains(&gx) && (0..n as i32).contains(&gy) {
                    let i = gy as usize * n + gx as usize;
                    m[i] = m[i].max(cov);
                }
            });
        }
    });
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Text must rasterize, and bold must lay down more ink than regular.
    #[test]
    fn text_renders_and_bold_fattens() {
        fn ink(text: &str, bold: bool) -> usize {
            let mut buf = vec![0u32; 220 * 60];
            let an = Annotation::Text { pos: Point::new(6, 6), text: text.into(), px: 28.0, bold, rgb: 0xFF0000 };
            an.render_phys(&mut ArgbLayer { buf: &mut buf, w: 220, h: 60 }, Rect::new(0, 0, 220, 60), 1.0);
            buf.iter().filter(|&&p| (p >> 24) > 0).count()
        }
        let reg = ink("Quick", false);
        let bold = ink("Quick", true);
        assert!(reg > 200, "regular text left no ink: {reg}");
        assert!(bold > reg, "bold {bold} should exceed regular {reg}");
        let (w, h) = text_extent("Quick", 28.0, false);
        assert!(w > 40.0 && h > 20.0, "extent {w}x{h}");
        // toolbar label masks (digits + letters) must contain real ink
        for (lbl, b) in [("T", false), ("B", true), ("14", false), ("48", false)] {
            let m = label_mask(lbl, b);
            assert!(m.iter().any(|&v| v > 0.5), "label mask {lbl:?} has no ink");
        }
    }

    /// Picking + moving: outlines hit on the stroke (not the hollow
    /// interior), text hits its bbox, pixelate is not movable.
    #[test]
    fn translate_and_hit() {
        let mut r = Annotation::Rect { r: Rect::new(10, 10, 40, 20), w: 3.0, rgb: 0xFF0000 };
        assert!(!r.hit(Point::new(30, 20)), "hollow interior must not hit");
        assert!(r.hit(Point::new(10, 20)), "left edge should hit");
        r.translate(50, 0);
        assert!(r.hit(Point::new(60, 20)));
        assert!(!r.hit(Point::new(10, 20)), "old position must miss");

        let t = Annotation::Text { pos: Point::new(20, 20), text: "hi".into(), px: 14.0, bold: false, rgb: 0 };
        assert!(t.hit(Point::new(25, 25)));
        assert!(!t.hit(Point::new(5, 5)));

        assert!(!Annotation::Pixelate(Rect::new(0, 0, 10, 10)).movable());
    }

    /// Click-to-caret: byte indexes snap to glyph gaps, left/right edges
    /// land on the string ends.
    #[test]
    fn text_index_at_snaps_to_gaps() {
        let t = Annotation::Text { pos: Point::new(100, 50), text: "abcd".into(), px: 20.0, bold: false, rgb: 0 };
        assert_eq!(t.text_index_at(Point::new(90, 60)), Some(0));
        assert_eq!(t.text_index_at(Point::new(500, 60)), Some(4));
        // mid-string clicks never return a non-boundary index
        let i = t.text_index_at(Point::new(110, 60)).unwrap();
        assert!("abcd".is_char_boundary(i));
    }
}
