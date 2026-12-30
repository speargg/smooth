//! WinUtil module content is painted inside the Smooth settings sheet.
use crate::ui::Ui;
use smooth_compose::{Align, TextStyle};
use smooth_core::rect;
use winutil::{Bounds as RECT, Draw};
const LEFT: f32 = 216.;
pub(crate) fn fit(width: f32) -> f32 {
    ((width - LEFT) / (super::settings::W - LEFT)).clamp(0.1, 1.)
}
pub(crate) fn logical_x(width: f32, x: f32) -> f32 {
    LEFT + (x - LEFT) / fit(width)
}
pub(super) fn draw(ui: &mut Ui) {
    let k = fit(ui.p.area().w);
    let at = |x: f32| LEFT + (x - LEFT) * k;
    let area = |r: RECT| rect(at(r.left as f32), r.top as f32, (r.right - r.left) as f32 * k, (r.bottom - r.top) as f32);
    let pal = &ui.c;
    let ops = winutil::commands(ui.p.area().h.round() as i32);
    let c = [
        pal.solid,
        pal.card,
        pal.card,
        pal.track,
        pal.line,
        pal.track,
        pal.text,
        pal.dim,
        pal.faint,
        pal.accent,
        pal.raised,
        pal.good,
        pal.good.alpha(0.15),
        pal.warn,
        pal.bad,
        pal.bad.alpha(0.15),
        pal.on_accent,
        pal.accent.mix(pal.text, 0.55),
        pal.well,
    ];
    for op in &ops {
        match *op {
            Draw::Toggle(r, on) => ui.draw_toggle(area(r), 16., on),
            Draw::Box(r, q, i, w) => {
                if w > 0. {
                    ui.p.stroke(area(r).inset(w / 2., w / 2.), q, w, c[i])
                } else if matches!(i, 1..=3 | 5 | 10 | 18) {
                    ui.plate(area(r), q, c[i])
                } else {
                    ui.p.fill(area(r), q, c[i])
                }
            }
            Draw::Dot(x, y, r, i) => ui.p.circle(at(x), y, r * k, c[i]),
            Draw::Line(x, y, u, v, i, w) => {
                let a = if x == u { rect(at(x), y, w, v - y) } else { rect(at(x), y - w / 2., (u - x) * k, w) };
                ui.p.fill(a, w / 2., c[i]);
            }
            Draw::Clip(Some(r)) => ui.p.clip(area(r)),
            Draw::Clip(None) => ui.p.unclip(),
            Draw::Icon(ref b, r) => ui.p.image_fit(b, area(r), 1.),
            Draw::Text(ref s, r, font, i, align) => {
                let a = area(r);
                if matches!(font, 6 | 7) {
                    if let Some(ch) = s.chars().next() {
                        ui.p.icon(ch, a, if font == 6 { 15. } else { 13. }, c[i])
                    }
                } else {
                    let (size, weight) = match font {
                        0 => (20., 600),
                        1 if r.top == 14 => (15., 600),
                        1 => (13., 600),
                        2 => (13.5, 400),
                        3 => (12., 400),
                        4 | 8 => (12.5, 600),
                        9 => (12.5, 400),
                        _ => (13., 400),
                    };
                    ui.p.text(
                        s,
                        a,
                        TextStyle {
                            size,
                            weight,
                            align: match align {
                                1 => Align::Center,
                                2 => Align::Right,
                                _ => Align::Left,
                            },
                            color: c[i],
                            wrap: false,
                        },
                    );
                }
            }
        }
    }
}

#[test]
fn narrow_sheet_maps_controls_to_their_original_positions() {
    for width in [600., 768., 880.] {
        assert_eq!(logical_x(width, LEFT), LEFT);
        assert!((logical_x(width, width) - super::settings::W).abs() < 0.01);
    }
}
