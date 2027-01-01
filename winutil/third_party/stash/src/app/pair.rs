//! This PC and the phone with Stash open on both, drawn, for the page that links them. The phone has the same drawing.

use super::{door, settings::{tone, white}, *};

#[derive(Clone, Copy, PartialEq)]
pub enum Mood {
    New,
    Well,
    Trouble,
}

const LOGOS: [[u8; 3]; 4] = [[0x58, 0x65, 0xF2], [0x8E, 0x94, 0x9B], [0xE0, 0x53, 0x3D], [0x7B, 0x4F, 0xC9]];
const INK: [u8; 3] = [0x16, 0x18, 0x1A];

/// A card with the two of them at its left. What's right of 236 is free for words.
pub fn draw(painter: &egui::Painter, rect: Rect, mood: Mood) {
    let (back, glow, wall) = match mood {
        Mood::New => ([0x1A, 0x20, 0x30], [0x3F, 0x82, 0xEE], [[0x5B, 0x7C, 0xFF], [0x7A, 0x4F, 0xE0], [0xD9, 0x56, 0x8F]]),
        Mood::Well => ([0x17, 0x24, 0x1C], [0x34, 0xC1, 0x6B], [[0x3F, 0xCB, 0x9C], [0x2C, 0x9A, 0x6A], [0x1F, 0x6E, 0x86]]),
        Mood::Trouble => ([0x2A, 0x23, 0x18], [0xE8, 0x93, 0x2E], [[0xFF, 0xC0, 0x5C], [0xE0, 0x85, 0x3A], [0xB4, 0x50, 0x3C]]),
    };
    painter.rect_filled(rect, 14.0, tone(back));
    halo(&painter.with_clip_rect(rect.intersect(painter.clip_rect())), rect.min + vec2(130.0, 68.0), vec2(200.0, 82.0), tone(glow).gamma_multiply(0.5));
    painter.rect_stroke(rect, 14.0, Stroke::new(1.0, white(16.0)), egui::StrokeKind::Inside);
    computer(painter, rect.min + vec2(28.0, 14.0), wall.map(tone));
    phone(painter, rect.min + vec2(150.0, 25.0), mood);
    mark(painter, rect.min + vec2(196.0, 29.0), mood);
}

/// Light that fades to nothing at its edge.
fn halo(painter: &egui::Painter, middle: egui::Pos2, reach: Vec2, colour: Color32) {
    const ROUND: u32 = 48;
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(middle, colour);
    for i in 0..ROUND {
        let to = Vec2::angled(i as f32 / ROUND as f32 * std::f32::consts::TAU);
        mesh.colored_vertex(middle + to * reach, Color32::TRANSPARENT);
        mesh.add_triangle(0, i + 1, (i + 1) % ROUND + 1);
    }
    painter.add(mesh);
}

fn shadow(painter: &egui::Painter, rect: Rect, round: u8) {
    painter.add(egui::Shadow { offset: [0, 5], blur: 14, spread: 0, color: Color32::from_black_alpha(120) }.as_shape(rect, CornerRadius::same(round)));
}

fn at(x: f32, y: f32, wide: f32, high: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(wide, high))
}

fn computer(painter: &egui::Painter, from: egui::Pos2, wall: [Color32; 3]) {
    let (x, y, wide, high) = (from.x, from.y, 138.0, 84.0);
    painter.rect_filled(at(x + 55.0, y + high - 1.0, 28.0, 15.0), 1.0, tone([0x3C, 0x41, 0x46]));
    painter.rect_filled(at(x + 40.0, y + high + 13.0, 58.0, 5.0), 2.5, tone([0x4C, 0x51, 0x58]));
    let whole = at(x, y, wide, high);
    shadow(painter, whole, 6);
    painter.rect(whole, 6.0, tone([0x0B, 0x0C, 0x0D]), Stroke::new(1.0, tone([0x66, 0x6C, 0x73])), egui::StrokeKind::Inside);
    let glass = whole.shrink(4.0);
    // Its background goes over three colours, from the top left to the bottom right.
    let shade = |t: f32| if t < 0.55 { wall[0].lerp_to_gamma(wall[1], t / 0.55) } else { wall[1].lerp_to_gamma(wall[2], (t - 0.55) / 0.45) };
    let mut mesh = egui::Mesh::default();
    const STEPS: u32 = 12;
    for i in 0..=STEPS {
        for j in 0..=STEPS {
            let (across, down) = (i as f32 / STEPS as f32, j as f32 / STEPS as f32);
            mesh.colored_vertex(glass.min + vec2(across, down) * glass.size(), shade((across + down) / 2.0));
            if i < STEPS && j < STEPS {
                let n = i * (STEPS + 1) + j;
                mesh.add_triangle(n, n + 1, n + STEPS + 1);
                mesh.add_triangle(n + 1, n + STEPS + 1, n + STEPS + 2);
            }
        }
    }
    painter.add(mesh);
    painter.rect_filled(Rect::from_min_max(pos2(glass.min.x, glass.max.y - 8.0), glass.max), 0.0, Color32::from_black_alpha(130));
    for i in 0..4 {
        let ink = if i == 2 { tone([0xFF, 0xC2, 0x4B]) } else { white(180.0) };
        painter.rect_filled(at(glass.min.x + 48.0 + i as f32 * 8.5, glass.max.y - 6.2, 4.5, 4.5), 1.3, ink);
    }
    let popup = at(glass.max.x - 55.0, glass.max.y - 67.0, 51.0, 56.0);
    painter.rect_filled(popup, 3.0, tone(INK));
    stash(painter, popup.min, popup.width(), 3);
}

fn phone(painter: &egui::Painter, from: egui::Pos2, mood: Mood) {
    let whole = Rect::from_min_size(from, vec2(46.0, 92.0));
    shadow(painter, whole, 8);
    painter.rect(whole, 8.0, tone(INK), Stroke::new(1.3, tone([0x76, 0x7C, 0x83])), egui::StrokeKind::Inside);
    if mood == Mood::New {
        door::chest(painter, whole.center(), 28.0, 1.0, 0.0);
    } else {
        stash(painter, whole.min + vec2(2.0, 4.0), 42.0, 4);
    }
}

/// Stash's page with codes, too small to read.
fn stash(painter: &egui::Painter, from: egui::Pos2, wide: f32, many: usize) {
    let (x, y, side, high, bar) = (from.x, from.y, wide * 0.07, wide * 0.215, wide * 0.06);
    painter.rect_filled(at(x + side, y + side * 1.1, wide * 0.27, bar), bar / 2.0, Color32::WHITE);
    painter.rect_filled(at(x + side + wide * 0.33, y + side * 1.1, wide * 0.3, bar), bar / 2.0, tone([0x6A, 0x70, 0x75]));
    for (i, colour) in LOGOS.iter().take(many).enumerate() {
        let card = at(x + side * 0.8, y + wide * 0.2 + i as f32 * wide * 0.26, wide - side * 1.6, high);
        let (l, t) = (card.min.x, card.min.y);
        painter.rect_filled(card, high * 0.27, tone(INK).lerp_to_gamma(tone(*colour), 0.5));
        painter.rect_filled(at(l + high * 0.22, t + high * 0.22, high * 0.56, high * 0.56), high * 0.17, tone(*colour));
        painter.rect_filled(at(l + high * 1.05, t + high * 0.22, card.width() * 0.26, high * 0.19), high * 0.08, white(140.0));
        painter.rect_filled(at(l + high * 1.05, t + high * 0.54, card.width() * 0.4, high * 0.25), high * 0.1, Color32::WHITE);
        let middle = pos2(card.max.x - high * 0.52, card.center().y);
        let ring = (0..=18).map(|n| middle + Vec2::angled(n as f32 / 18.0 * 4.7 - 1.57) * high * 0.23).collect();
        painter.add(egui::Shape::line(ring, Stroke::new((high * 0.1).max(0.9), AMBER)));
    }
}

/// A plus, a tick or an exclamation mark on the phone's corner.
fn mark(painter: &egui::Painter, middle: egui::Pos2, mood: Mood) {
    let dark = tone(INK);
    let (fill, ink) = match mood {
        Mood::New => (tone([0xF3, 0xF4, 0xF5]), dark),
        Mood::Well => (tone([0x34, 0xC1, 0x6B]), Color32::WHITE),
        Mood::Trouble => (AMBER, dark),
    };
    painter.circle_filled(middle, 11.0, fill);
    let pen = Stroke::new(2.3, ink);
    match mood {
        Mood::New => {
            painter.line_segment([middle - vec2(0.0, 4.6), middle + vec2(0.0, 4.6)], pen);
            painter.line_segment([middle - vec2(4.6, 0.0), middle + vec2(4.6, 0.0)], pen);
        }
        Mood::Well => {
            painter.add(egui::Shape::line(vec![middle + vec2(-4.6, 0.4), middle + vec2(-1.1, 3.9), middle + vec2(4.9, -3.5)], pen));
        }
        Mood::Trouble => {
            painter.line_segment([middle - vec2(0.0, 5.0), middle + vec2(0.0, 1.2)], pen);
            painter.circle_filled(middle + vec2(0.0, 4.8), 1.5, ink);
        }
    }
}
