//! WinUtil module content is painted inside the Smooth settings sheet.
use crate::ui::Ui;
use smooth_compose::{Align, TextStyle};
use smooth_core::rect;
use winutil::{Bounds as RECT, Draw};
const LEFT: f32 = 242.;
pub(crate) fn fit(width: f32) -> f32 {
    ((width - LEFT - 26.) / (super::settings::W - LEFT - 26.)).clamp(0.1, 1.)
}
pub(crate) fn logical_x(width: f32, x: f32) -> f32 {
    LEFT + (x - LEFT) / fit(width)
}
pub(super) fn draw(ui: &mut Ui) {
    let k = fit(ui.p.area().w + LEFT + 26.);
    let at = |x: f32| (x - LEFT) * k;
    let area = |r: RECT| rect(at(r.left as f32), r.top as f32 - 66., (r.right - r.left) as f32 * k, (r.bottom - r.top) as f32);
    let pal = ui.c;
    let (top, bottom) = ui.p.visible_rows();
    let ops = winutil::commands((top.floor() as i32 + 66, bottom.ceil() as i32 + 66));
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
            Draw::Program(r, ref name, ref path, arrow, hover) => {
                let r = area(r);
                if ui.p.sees(r) {
                    ui.plate(r, 14., if hover { pal.track } else { pal.card });
                    let mut q = r.inset(14., 0.);
                    let icon = q.cut_left(42.).center(34., 34.);
                    let app = ui.st.apps.iter().find(|a| !path.is_empty() && (a.id.eq_ignore_ascii_case(path) || a.target.eq_ignore_ascii_case(path)));
                    let name = app.filter(|a| !a.name.is_empty()).map_or(name.as_str(), |a| a.name.as_str());
                    let bitmap = app.and_then(|a| ui.st.app_icon(&a.id)).or_else(|| if path.is_empty() { None } else { ui.st.icon(path) });
                    if let Some(bitmap) = bitmap {
                        ui.p.image_fit(&bitmap, icon, 1.);
                    } else {
                        ui.p.icon(crate::ui::g::GAMEPAD, icon, 24., pal.accent);
                    }
                    q.cut_left(10.);
                    if arrow {
                        ui.p.icon(crate::ui::g::RIGHT, q.cut_right(24.), 12., pal.dim);
                    }
                    ui.text(name, rect(q.x, q.y + 8., q.w, 24.), 15., 600, pal.text);
                    ui.text(path, rect(q.x, q.y + 32., q.w, 20.), 12., 400, pal.dim);
                }
            }
            Draw::History(r, ref id) => super::quick::history(ui, area(r), id, true),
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
            Draw::Dot(x, y, r, i) => ui.p.circle(at(x), y - 66., r * k, c[i]),
            Draw::Line(x, y, u, v, i, w) => {
                let a = if x == u { rect(at(x), y - 66., w, v - y) } else { rect(at(x), y - 66. - w / 2., (u - x) * k, w) };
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
        assert!((logical_x(width, width - 26.) - (super::settings::W - 26.)).abs() < 0.01);
    }
}
