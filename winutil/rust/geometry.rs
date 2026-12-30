//! Physical monitor placement and seam crossing. Routing never allocates.
use windows_sys::Win32::Foundation::{POINT, RECT};

#[derive(Clone, Default)]
struct Screen {
    px: RECT,
    height: f64,
    top: f64,
}
fn contains(r: RECT, p: POINT) -> bool {
    (r.left..r.right).contains(&p.x) && (r.top..r.bottom).contains(&p.y)
}
fn height(p: RECT) -> i32 {
    p.bottom - p.top
}
fn diagonal_height(px: RECT, inches: i32) -> f64 {
    let y = height(px) as f64;
    inches as f64 * 25.4 * y / y.hypot((px.right - px.left) as f64)
}
// Project pixel centres through the physical height shared by adjacent panels.
// Windows can clamp a move at a pixel edge outside the neighbour's pixel span.
fn crossing(screens: &[Screen], start: POINT, end: POINT) -> Option<POINT> {
    let src = screens.iter().find(|s| contains(s.px, start))?;
    let p = src.px;
    let right = end.x >= p.right - 1 && end.x > start.x;
    let left = end.x <= p.left && end.x < start.x;
    if !(right || left) || !(p.top..p.bottom).contains(&end.y) {
        return None;
    }
    let mm = src.top + (f64::from(end.y - p.top) + 0.5) * src.height / f64::from(height(p));
    let mut edge = None;
    for dst in screens {
        let q = dst.px;
        if !(if right { q.left == p.right } else { q.right == p.left }) || p.bottom <= q.top || q.bottom <= p.top {
            continue;
        }
        if contains(p, end) && (q.top..q.bottom).contains(&end.y) {
            continue;
        }
        if mm < dst.top || mm >= dst.top + dst.height {
            // Keep the cursor on the taller panel where there is no glass opposite it.
            if contains(q, end) {
                edge = Some(POINT { x: end.x.clamp(p.left, p.right - 1), y: end.y });
            }
            continue;
        }
        let y = q.top + (((mm - dst.top) / dst.height * height(q) as f64).floor() as i32).clamp(0, height(q) - 1);
        let x = if right { end.x.max(q.left) } else { end.x.min(q.right - 1) };
        return Some(POINT { x: x.clamp(q.left, q.right - 1), y });
    }
    edge
}
#[path = "mouse.rs"]
pub(crate) mod mouse;
#[test]
fn same_physical_height_both_directions() {
    for a in [1080, 1440, 2160] {
        for b in [1080, 1440, 2160] {
            for d in [27, 32] {
                for e in [27, 32] {
                    let screen = |left, h, inches| {
                        let px = RECT { left, top: -120, right: left + h * 16 / 9, bottom: h - 120 };
                        let height = diagonal_height(px, inches);
                        Screen { px, top: -height / 2., height }
                    };
                    let pair = [screen(-a * 16 / 9, a, d), screen(0, b, e)];
                    for y in [a / 4, a / 2, 3 * a / 4] {
                        let start = POINT { x: -3, y: y - 120 };
                        let target = crossing(&pair, start, POINT { x: 1, y: start.y }).unwrap();
                        let back = crossing(&pair, target, POINT { x: -2, y: target.y }).unwrap();
                        assert!((back.y - start.y).abs() <= 1);
                        let mm = |s: &Screen, p: POINT| s.top + (f64::from(p.y - s.px.top) + 0.5) * s.height / f64::from(height(s.px));
                        assert!((mm(&pair[0], start) - mm(&pair[1], target)).abs() < 0.25);
                    }
                }
            }
        }
    }
}

#[test]
fn no_jump_across_a_physical_overhang() {
    let pair =
        [Screen { px: RECT { left: 0, right: 1920, top: 0, bottom: 1080 }, top: 0., height: 400. }, Screen { px: RECT { left: 1920, right: 4480, top: 0, bottom: 1440 }, top: 30., height: 340. }];
    let end = crossing(&pair, POINT { x: 1919, y: 10 }, POINT { x: 1922, y: 12 }).unwrap();
    assert_eq!((end.x, end.y), (1919, 12));
}
