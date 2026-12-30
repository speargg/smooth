//! Physical monitor placement and seam crossing. Routing never allocates.
use windows_sys::Win32::Foundation::{POINT, RECT};

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Section {
    from: i32,
    to: i32,
    movement: i32,
    drag: i32,
}
#[derive(Clone, Default)]
struct Screen {
    px: RECT,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    edges: [Vec<Section>; 4],
    levels: [i32; 5],
}
#[repr(C)]
#[derive(Default)]
struct Pressure {
    screen: i32,
    edge: i32,
    section: i32,
    drag: bool,
    tick: u32,
    mm: f64,
}
impl Pressure {
    fn clear(&mut self) {
        *self = Self { screen: -1, edge: -1, section: -1, ..Self::default() }
    }
}
fn gaps(a: RECT, b: RECT) -> (i32, i32) {
    ((b.left - a.right).max(a.left - b.right), (b.top - a.bottom).max(a.top - b.bottom))
}
// Match Windows' top, centre or bottom anchor, even when pixel density changes.
fn align(origin: i32, extent: i32, next: i32, delta: i32, pixels: i32, other: i32) -> i32 {
    if delta <= -other {
        return origin - next;
    }
    if delta >= pixels {
        return origin + extent;
    }
    let diff = pixels - other;
    let anchor = if diff == 0 { 0. } else { (delta as f64 / diff as f64).clamp(0., 1.) };
    origin + (anchor * (extent - next) as f64 + (delta as f64 - anchor * diff as f64) * extent as f64 / pixels as f64).round() as i32
}
fn place(screens: &mut [Screen]) {
    if screens.is_empty() {
        return;
    }
    let mut placed = vec![false; screens.len()];
    placed[0] = true;
    for _ in 1..screens.len() {
        let mut best = (i64::MAX, 0, 0);
        for (i, p) in screens.iter().enumerate().filter(|(i, _)| placed[*i]) {
            for (j, q) in screens.iter().enumerate().filter(|(j, _)| !placed[*j]) {
                let (dx, dy) = gaps(p.px, q.px);
                best = best.min((i64::from(dx.max(dy).max(0)) * 1000 + i64::from(dx.min(dy)), i, j));
            }
        }
        let (_, i, j) = best;
        placed[j] = true;
        let src = screens[i].clone();
        let dst = &mut screens[j];
        let (p, q) = (src.px, dst.px);
        let (dx, dy) = gaps(p, q);
        if dx >= dy {
            dst.x = if q.left >= p.right { src.x + src.w } else { src.x - dst.w };
            dst.y = align(src.y, src.h, dst.h, q.top - p.top, p.bottom - p.top, q.bottom - q.top);
        } else {
            dst.y = if q.top >= p.bottom { src.y + src.h } else { src.y - dst.h };
            dst.x = align(src.x, src.w, dst.w, q.left - p.left, p.right - p.left, q.right - q.left);
        }
    }
}

fn contains(r: RECT, p: POINT) -> bool {
    (r.left..r.right).contains(&p.x) && (r.top..r.bottom).contains(&p.y)
}
fn pixel(mm: f64, origin: i32, size: i32, pixels: i32) -> i32 {
    (((mm - origin as f64) * pixels as f64 / size as f64).floor() as i32).clamp(0, pixels - 1)
}
#[repr(C)]
struct Motion {
    start: POINT,
    end: POINT,
    tick: u32,
    reach: i32,
    drag: bool,
    loop_x: bool,
    loop_y: bool,
    corners: bool,
}
impl Screen {
    fn axes(&self, horizontal: bool) -> (i32, i32, i32, i32) {
        if horizontal {
            (self.x, self.w, self.y, self.h)
        } else {
            (self.y, self.h, self.x, self.w)
        }
    }
}
// The caller borrows immutable section arrays for the duration of this call.
fn route(screens: &[Screen], motion: &Motion, state: &mut Pressure) -> Option<POINT> {
    let Motion { start, end, drag, tick, reach, loop_x, loop_y, corners } = *motion;
    let Some(i) = screens.iter().position(|s| contains(s.px, start)) else {
        state.clear();
        return None;
    };
    let src = &screens[i];
    let p = src.px;
    if contains(p, end) {
        if end.x > p.left && end.x < p.right - 1 && end.y > p.top && end.y < p.bottom - 1 {
            state.clear()
        }
        return None;
    }
    let stopped = Some(POINT { x: end.x.clamp(p.left, p.right - 1), y: end.y.clamp(p.top, p.bottom - 1) });
    let dx = end.x as f64 - start.x as f64;
    let dy = end.y as f64 - start.y as f64;
    let cross = |v: f64, a: i32, b: i32, start: i32| {
        if v == 0. {
            2.
        } else {
            ((if v < 0. { a } else { b }) as f64 - start as f64 - 0.5) / v
        }
    };
    let tx = cross(dx, p.left, p.right, start.x);
    let ty = cross(dy, p.top, p.bottom, start.y);
    let horiz = tx <= ty;
    let t = tx.min(ty);
    let (normal, tangent, initial, last, origin, span, across, wrap) =
        if horiz { (dx, dy, start.y, end.y, p.top, p.bottom - p.top, p.right - p.left, loop_x) } else { (dy, dx, start.x, end.x, p.left, p.right - p.left, p.bottom - p.top, loop_y) };
    let edge = usize::from(!horiz) * 2 + usize::from(normal >= 0.);
    let sign = if normal < 0. { -1 } else { 1 };
    let (base, size, near, len) = src.axes(horiz);
    let frac = (initial as f64 + 0.5 + t * tangent - origin as f64) / span as f64;
    let along = near as f64 + frac * len as f64;
    let finish = near as f64 + (last as f64 + 0.5 - origin as f64) * len as f64 / span as f64;
    let boundary = base + if sign > 0 { size } else { 0 };
    let through = (1. - t) * normal.abs() * size as f64 / across as f64;
    let sections = &src.edges[edge];
    let percent = ((frac * 100.) as i32).clamp(0, 99);
    for (n, s) in sections.iter().enumerate().rev() {
        if !(s.from..s.to).contains(&percent) {
            continue;
        }
        if (state.screen, state.edge, state.section, state.drag) != (i as i32, edge as i32, n as i32, drag) || tick.wrapping_sub(state.tick) > 300 {
            state.mm = 0.
        }
        *state = Pressure { screen: i as i32, edge: edge as i32, section: n as i32, drag, tick, mm: state.mm + through };
        if state.mm < (if drag { s.drag } else { s.movement }) as f64 {
            return stopped;
        }
        break;
    }
    state.clear();
    let mut lo = boundary;
    let mut hi = boundary;
    if wrap {
        for s in screens {
            let (a, b, _, _) = s.axes(horiz);
            lo = lo.min(a);
            hi = hi.max(a + b)
        }
    }
    for pass in 0..=i32::from(wrap) {
        let mut best = f64::INFINITY;
        let mut target = None;
        for (j, dst) in screens.iter().enumerate() {
            if pass == 0 && i == j {
                continue;
            }
            let (a, b, begin, length) = dst.axes(horiz);
            let entry = if sign > 0 { a } else { a + b };
            let gap = (entry - boundary) * sign + pass * (hi - lo);
            if gap + b <= 0 || gap > reach {
                continue;
            }
            let until = (begin + length) as f64;
            if !corners && (along < begin as f64 || along >= until) {
                continue;
            }
            let off = (begin as f64 - along).max(along - until).max(0.);
            let distance = (gap.max(0) as f64).powi(2) + off * off;
            if distance > (reach as f64).powi(2) || distance >= best {
                continue;
            }
            best = distance;
            let mm = entry as f64 + sign as f64 * (through + (-gap).max(0) as f64);
            let (x, y) = if horiz { (mm, finish) } else { (finish, mm) };
            let q = dst.px;
            target = Some(POINT { x: q.left + pixel(x, dst.x, dst.w, q.right - q.left), y: q.top + pixel(y, dst.y, dst.h, q.bottom - q.top) });
        }
        if target.is_some() {
            return target;
        }
    }
    stopped
}
#[path = "mouse.rs"]
pub(crate) mod mouse;

#[test]
fn mixed_density() {
    let mut screens = [
        Screen { px: RECT { left: 0, top: 0, right: 3840, bottom: 2160 }, w: 600, h: 340, ..Default::default() },
        Screen { px: RECT { left: 3840, top: 0, right: 5760, bottom: 1080 }, w: 480, h: 270, ..Default::default() },
    ];
    place(&mut screens);
    let mut state = Pressure::default();
    let mut motion = Motion { start: POINT { x: 3839, y: 540 }, end: POINT { x: 3840, y: 540 }, tick: 0, reach: 100, drag: false, loop_x: true, loop_y: false, corners: false };
    let p = route(&screens, &motion, &mut state).unwrap();
    assert_eq!((p.x, p.y), (3840, 340));
    motion.start.x = 0;
    motion.end.x = -1;
    let p = route(&screens, &motion, &mut state).unwrap();
    assert_eq!((p.x, p.y), (5759, 340));
}
