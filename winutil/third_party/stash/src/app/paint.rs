//! Lines with round ends. Egui's own have square ones, and adding dots there shows as soon as they're see-through.

use eframe::egui::{Color32, Mesh, Painter, Pos2, Vec2, epaint::Vertex, epaint::WHITE_UV};
use std::f32::consts::{FRAC_PI_2, TAU};

/// A line through these points, which should be close together where it bends. A closed one ends where it starts.
pub fn line(painter: &Painter, points: &[Pos2], closed: bool, width: f32, colour: Color32) {
    if points.is_empty() || colour.a() == 0 {
        return;
    }
    // How much softer than a hard edge it is, on either side: one of the screen's own dots in all.
    let soft = 0.5 / painter.ctx().pixels_per_point();
    let (half, last) = (width / 2.0, points.len() - 1);
    let heading = |at: usize| {
        let (before, after) = if closed { ((at + last) % points.len(), (at + 1) % points.len()) } else { (at.saturating_sub(1), (at + 1).min(last)) };
        let way = (points[after] - points[before]).normalized();
        if way == Vec2::ZERO { Vec2::X } else { way }
    };
    // Each step across the line: its middle, and which way its two edges are.
    let mut steps: Vec<(Pos2, Vec2, Vec2)> = Vec::new();
    const CAP: usize = 8;
    let cap = |steps: &mut Vec<_>, at: Pos2, way: Vec2, start: bool| {
        for i in 0..CAP {
            let turn = if start { i } else { CAP - 1 - i } as f32 / CAP as f32 * FRAC_PI_2;
            let (out, side) = (way * turn.cos() * if start { -1.0 } else { 1.0 }, way.rot90() * turn.sin());
            steps.push((at, out + side, out - side));
        }
    };
    if !closed {
        cap(&mut steps, points[0], heading(0), true);
    }
    for (at, point) in points.iter().enumerate() {
        let side = heading(at).rot90();
        steps.push((*point, side, -side));
    }
    if closed {
        steps.push(steps[0]);
    } else {
        cap(&mut steps, points[last], heading(last), false);
    }
    let mut mesh = Mesh::default();
    for (n, (at, left, right)) in steps.iter().enumerate() {
        for (pos, color) in [
            (*at + *left * (half + soft), Color32::TRANSPARENT),
            (*at + *left * (half - soft), colour),
            (*at + *right * (half - soft), colour),
            (*at + *right * (half + soft), Color32::TRANSPARENT),
        ] {
            mesh.vertices.push(Vertex { pos, uv: WHITE_UV, color });
        }
        if n > 0 {
            let (a, b) = (4 * (n as u32 - 1), 4 * n as u32);
            for i in 0..3 {
                mesh.add_triangle(a + i, a + i + 1, b + i);
                mesh.add_triangle(a + i + 1, b + i + 1, b + i);
            }
        }
    }
    painter.add(mesh);
}

/// Points along part of a circle. Turns are counted clockwise from the top, a whole one being 1.
pub fn arc(centre: Pos2, radius: f32, from: f32, to: f32) -> Vec<Pos2> {
    let steps = (((to - from).abs() * 120.0).ceil() as usize).max(1);
    (0..=steps)
        .map(|i| {
            let turn = (from + (to - from) * i as f32 / steps as f32) * TAU;
            centre + radius * Vec2::new(turn.sin(), -turn.cos())
        })
        .collect()
}
