//! Plain icons for whatever has no logo: white line drawings on a coloured tile, worked out here rather than kept as pictures.

use crate::{groups::COLOURS, icons::SIZE};

/// Parts of a drawing on a 24 by 24 grid. Lines are 2 wide.
enum Part {
    /// Through these points, and back to the first if it's closed.
    Line(&'static [(f32, f32)]),
    Shape(&'static [(f32, f32)]),
    /// Around a middle, `r` from it.
    Ring(f32, f32, f32),
    Oval(f32, f32, f32, f32),
    Dot(f32, f32, f32),
    /// Part of a ring, in degrees clockwise from the top.
    Arc(f32, f32, f32, f32, f32),
    /// A box with round corners: left, top, how wide and tall, and how round.
    Boxed(f32, f32, f32, f32, f32),
    Heart,
}

use Part::*;

struct Drawing {
    /// Kept with whatever has it, so it never changes.
    name: &'static str,
    /// Also found by these.
    also: &'static str,
    /// Which of the group colours it has to begin with.
    colour: usize,
    parts: &'static [Part],
}

const fn d(name: &'static str, also: &'static str, colour: usize, parts: &'static [Part]) -> Drawing {
    Drawing { name, also, colour, parts }
}

const ALL: [Drawing; 36] = [
    d("website", "globe internet web world", 3, &[Ring(12.0, 12.0, 8.6), Oval(12.0, 12.0, 3.9, 8.6), Line(&[(3.6, 12.0), (20.4, 12.0)])]),
    d("person", "user account profile me", 1, &[Ring(12.0, 8.0, 3.9), Arc(12.0, 20.4, 7.2, -90.0, 90.0)]),
    d("home", "house rent property family", 4, &[Line(&[(3.6, 11.4), (12.0, 4.2), (20.4, 11.4)]), Line(&[(6.0, 9.6), (6.0, 19.6), (18.0, 19.6), (18.0, 9.6)]), Line(&[(10.0, 19.6), (10.0, 14.6), (14.0, 14.6), (14.0, 19.6)])]),
    d("work", "job business office briefcase", 0, &[Boxed(3.6, 8.0, 16.8, 11.6, 2.4), Line(&[(8.6, 8.0), (8.6, 4.8), (15.4, 4.8), (15.4, 8.0)]), Line(&[(3.6, 13.0), (20.4, 13.0)])]),
    d("card", "credit debit payment bank visa", 2, &[Boxed(3.2, 5.6, 17.6, 12.8, 2.6), Line(&[(3.2, 10.2), (20.8, 10.2)]), Line(&[(6.8, 14.6), (10.4, 14.6)])]),
    d("bank", "government council money", 3, &[Shape(&[(12.0, 3.8), (20.0, 8.6), (4.0, 8.6)]), Line(&[(6.6, 12.0), (6.6, 16.0)]), Line(&[(12.0, 12.0), (12.0, 16.0)]), Line(&[(17.4, 12.0), (17.4, 16.0)]), Line(&[(4.0, 19.8), (20.0, 19.8)])]),
    d("money", "coin dollar crypto finance tax", 2, &[Ring(12.0, 12.0, 8.8), Line(&[(14.8, 9.4), (13.4, 8.4), (10.7, 8.4), (9.4, 9.7), (10.2, 11.3), (13.8, 12.6), (14.7, 14.2), (13.4, 15.6), (10.6, 15.6), (9.2, 14.6)]), Line(&[(12.0, 6.8), (12.0, 17.2)])]),
    d("shopping", "cart shop store trolley", 4, &[Line(&[(3.0, 4.4), (5.8, 4.4), (8.2, 14.8), (17.8, 14.8), (20.2, 7.8), (6.6, 7.8)]), Dot(9.6, 19.0, 1.7), Dot(16.6, 19.0, 1.7)]),
    d("bag", "shop store fashion clothes", 7, &[Shape(&[(5.6, 8.4), (18.4, 8.4), (19.6, 20.0), (4.4, 20.0)]), Arc(12.0, 8.2, 3.6, -90.0, 90.0)]),
    d("game", "gaming controller play", 1, &[Boxed(2.8, 6.8, 18.4, 11.0, 5.4), Line(&[(8.2, 10.2), (8.2, 14.4)]), Line(&[(6.1, 12.3), (10.3, 12.3)]), Dot(14.8, 13.8, 1.35), Dot(17.4, 10.8, 1.35)]),
    d("mail", "email letter post", 3, &[Boxed(3.2, 5.2, 17.6, 13.6, 2.4), Line(&[(4.2, 7.2), (12.0, 13.2), (19.8, 7.2)])]),
    d("chat", "message forum social talk", 2, &[Line(&[(8.0, 16.6), (8.0, 20.6), (12.2, 16.6), (17.6, 16.6), (19.7, 15.7), (20.6, 13.6), (20.6, 7.4), (19.7, 5.3), (17.6, 4.4), (6.4, 4.4), (4.3, 5.3), (3.4, 7.4), (3.4, 13.6), (4.3, 15.7), (6.4, 16.6), (8.0, 16.6)])]),
    d("phone", "mobile sim device", 6, &[Boxed(6.8, 2.8, 10.4, 18.4, 2.6), Line(&[(11.2, 17.6), (12.8, 17.6)])]),
    d("computer", "pc desktop laptop screen", 3, &[Boxed(3.2, 4.2, 17.6, 11.8, 2.2), Line(&[(12.0, 16.0), (12.0, 19.8)]), Line(&[(8.2, 19.8), (15.8, 19.8)])]),
    d("wifi", "internet network router", 6, &[Arc(12.0, 18.6, 4.6, -45.0, 45.0), Arc(12.0, 18.6, 9.0, -45.0, 45.0), Arc(12.0, 18.6, 13.4, -45.0, 45.0), Dot(12.0, 18.4, 1.5)]),
    d("server", "hosting database nas vps", 1, &[Boxed(3.8, 4.2, 16.4, 6.6, 1.9), Boxed(3.8, 13.2, 16.4, 6.6, 1.9), Dot(7.6, 7.5, 1.25), Dot(7.6, 16.5, 1.25)]),
    d("code", "developer api programming git", 6, &[Line(&[(8.0, 7.0), (3.2, 12.0), (8.0, 17.0)]), Line(&[(16.0, 7.0), (20.8, 12.0), (16.0, 17.0)]), Line(&[(13.5, 5.2), (10.5, 18.8)])]),
    d("cloud", "storage drive backup", 3, &[Arc(7.7, 14.7, 4.1, 180.0, 368.0), Arc(12.6, 10.8, 5.4, -72.0, 78.0), Arc(16.9, 14.9, 3.9, 18.0, 180.0), Line(&[(7.7, 18.8), (16.9, 18.8)])]),
    d("star", "favourite favorite", 0, &[Shape(&[(12.0, 3.4), (14.6, 9.0), (20.8, 9.7), (16.2, 13.8), (17.4, 19.9), (12.0, 16.9), (6.6, 19.9), (7.8, 13.8), (3.2, 9.7), (9.4, 9.0)])]),
    d("heart", "love dating charity", 5, &[Heart]),
    d("car", "vehicle parking rego driving fuel", 5, &[Shape(&[(3.8, 12.0), (6.4, 6.4), (17.6, 6.4), (20.2, 12.0), (20.2, 16.8), (3.8, 16.8)]), Line(&[(4.0, 12.0), (20.0, 12.0)]), Line(&[(6.4, 17.0), (6.4, 19.4)]), Line(&[(17.6, 17.0), (17.6, 19.4)])]),
    d("travel", "plane flight holiday trip airline", 6, &[Shape(&[(20.4, 3.6), (3.4, 10.4), (10.4, 13.6), (13.6, 20.6)]), Line(&[(20.0, 4.0), (10.4, 13.6)])]),
    d("food", "restaurant delivery eat recipe", 4, &[Line(&[(7.4, 3.8), (7.4, 20.4)]), Line(&[(4.0, 3.8), (4.0, 8.2), (7.4, 11.0), (10.8, 8.2), (10.8, 3.8)]), Line(&[(17.4, 20.4), (17.4, 3.8), (14.6, 8.0), (14.6, 13.2), (17.4, 13.2)])]),
    d("camera", "photo picture photos", 7, &[Boxed(3.2, 7.0, 17.6, 12.4, 2.6), Ring(12.0, 13.2, 3.5), Line(&[(8.4, 7.0), (9.8, 4.4), (14.2, 4.4), (15.6, 7.0)])]),
    d("music", "audio song sound", 5, &[Ring(7.0, 17.4, 2.8), Ring(17.0, 15.4, 2.8), Line(&[(9.8, 17.4), (9.8, 6.0), (19.8, 4.0), (19.8, 15.4)])]),
    d("video", "film movie tv stream watch", 5, &[Boxed(3.2, 5.0, 17.6, 14.0, 3.4), Shape(&[(10.2, 9.2), (15.0, 12.0), (10.2, 14.8)])]),
    d("book", "read library study", 0, &[Line(&[(12.0, 6.8), (12.0, 19.8)]), Shape(&[(12.0, 6.8), (9.4, 4.8), (3.2, 4.8), (3.2, 17.8), (9.4, 17.8), (12.0, 19.8), (14.6, 17.8), (20.8, 17.8), (20.8, 4.8), (14.6, 4.8)])]),
    d("health", "medical doctor hospital cross", 2, &[Shape(&[(9.0, 3.8), (15.0, 3.8), (15.0, 9.0), (20.2, 9.0), (20.2, 15.0), (15.0, 15.0), (15.0, 20.2), (9.0, 20.2), (9.0, 15.0), (3.8, 15.0), (3.8, 9.0), (9.0, 9.0)])]),
    d("school", "university study education uni", 3, &[Shape(&[(12.0, 5.0), (21.0, 9.6), (12.0, 14.2), (3.0, 9.6)]), Line(&[(6.6, 11.8), (6.6, 16.6), (12.0, 19.2), (17.4, 16.6), (17.4, 11.8)])]),
    d("gym", "fitness sport exercise dumbbell", 4, &[Line(&[(8.0, 12.0), (16.0, 12.0)]), Line(&[(7.6, 6.4), (7.6, 17.6)]), Line(&[(16.4, 6.4), (16.4, 17.6)]), Line(&[(3.6, 9.2), (3.6, 14.8)]), Line(&[(20.4, 9.2), (20.4, 14.8)])]),
    d("gift", "present reward voucher", 7, &[Boxed(3.6, 8.2, 16.8, 4.2, 1.0), Line(&[(5.4, 12.4), (5.4, 20.0), (18.6, 20.0), (18.6, 12.4)]), Line(&[(12.0, 8.2), (12.0, 20.0)]), Line(&[(12.0, 8.0), (8.6, 3.8), (6.6, 6.0), (12.0, 8.0), (17.4, 6.0), (15.4, 3.8), (12.0, 8.0)])]),
    d("pet", "dog cat paw vet animal", 0, &[Oval(12.0, 15.6, 3.2, 2.6), Dot(12.0, 15.6, 3.0), Dot(5.6, 11.6, 2.1), Dot(9.4, 6.8, 2.2), Dot(14.6, 6.8, 2.2), Dot(18.4, 11.6, 2.1)]),
    d("power", "electricity energy bolt utility bill", 0, &[Shape(&[(13.4, 3.2), (5.0, 13.4), (11.2, 13.4), (10.4, 20.8), (19.0, 10.2), (12.6, 10.2)])]),
    d("document", "file paper form note", 1, &[Shape(&[(5.8, 3.4), (14.0, 3.4), (18.4, 8.0), (18.4, 20.6), (5.8, 20.6)]), Line(&[(13.6, 3.6), (13.6, 8.4), (18.2, 8.4)]), Line(&[(9.2, 13.0), (15.0, 13.0)]), Line(&[(9.2, 16.6), (13.0, 16.6)])]),
    d("lock", "secure safe private vault", 6, &[Boxed(4.8, 10.6, 14.4, 9.8, 2.8), Arc(12.0, 7.8, 4.0, -90.0, 90.0), Line(&[(8.0, 7.8), (8.0, 10.6)]), Line(&[(16.0, 7.8), (16.0, 10.6)])]),
    d("key", "login access password", 1, &[Ring(8.0, 16.0, 4.6), Line(&[(11.4, 12.6), (20.0, 4.0)]), Line(&[(16.0, 8.0), (19.4, 11.4)])]),
];

/// How many there are, not counting that each comes in every colour.
pub const MANY: usize = ALL.len();

/// Its name and its own colour.
pub fn about(which: usize) -> Option<(&'static str, usize)> {
    ALL.get(which).map(|d| (d.name, d.colour))
}

pub fn called(name: &str) -> Option<usize> {
    ALL.iter().position(|d| d.name == name)
}

/// Those that could be meant by `text`, which is in small letters.
pub fn search(text: &str) -> Vec<usize> {
    (0..MANY).filter(|&i| ALL[i].name.starts_with(text) || ALL[i].also.split(' ').any(|word| word.starts_with(text))).collect()
}

fn to_line(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let along = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
    (p.0 - a.0 - along * dx).hypot(p.1 - a.1 - along * dy)
}

fn to_points(p: (f32, f32), points: impl Iterator<Item = (f32, f32)>) -> f32 {
    let mut last = None;
    let mut near = f32::MAX;
    for point in points {
        if let Some(last) = last.replace(point) {
            near = near.min(to_line(p, last, point));
        }
    }
    near
}

/// How far a round box's edge is, less than nothing inside it. It's `half` as large from its middle.
fn to_box(x: f32, y: f32, half: (f32, f32), round: f32) -> f32 {
    let (dx, dy) = (x.abs() - half.0 + round, y.abs() - half.1 + round);
    dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - round
}

/// How far from the ink a place on the grid is.
fn away(parts: &[Part], p: (f32, f32)) -> f32 {
    const HALF: f32 = 1.0;
    let turned = |x: f32, y: f32, rx: f32, ry: f32, from: f32, to: f32| {
        const STEPS: u8 = 40;
        let at = move |i: u8| {
            let turn = (from + (to - from) * f32::from(i) / f32::from(STEPS)).to_radians();
            (x + rx * turn.sin(), y - ry * turn.cos())
        };
        to_points(p, (0..=STEPS).map(at))
    };
    parts
        .iter()
        .map(|part| match *part {
            Line(points) => to_points(p, points.iter().copied()) - HALF,
            Shape(points) => to_points(p, points.iter().chain(points.first()).copied()) - HALF,
            Ring(x, y, r) => ((p.0 - x).hypot(p.1 - y) - r).abs() - HALF,
            Oval(x, y, rx, ry) => turned(x, y, rx, ry, 0.0, 360.0) - HALF,
            Dot(x, y, r) => (p.0 - x).hypot(p.1 - y) - r,
            Arc(x, y, r, from, to) => turned(x, y, r, r, from, to) - HALF,
            Boxed(x, y, w, h, r) => to_box(p.0 - x - w / 2.0, p.1 - y - h / 2.0, (w / 2.0, h / 2.0), r).abs() - HALF,
            Heart => to_points(p, (0..=48u8).map(|i| {
                let t = f32::from(i) / 48.0 * std::f32::consts::TAU;
                (12.0 + 8.6 * t.sin().powi(3), 11.6 - 0.54 * (13.0 * t.cos() - 5.0 * (2.0 * t).cos() - 2.0 * (3.0 * t).cos() - (4.0 * t).cos()))
            })) - HALF,
        })
        .fold(f32::MAX, f32::min)
}

/// One of them in one of the group colours, as RGBA, `SIZE` by `SIZE`.
pub fn pixels(which: usize, colour: usize) -> Option<Vec<u8>> {
    let drawing = ALL.get(which)?;
    let size = SIZE as f32;
    let tone = COLOURS[colour % COLOURS.len()].map(f32::from);
    // The drawing takes up this much of its tile.
    let k = size * 0.62 / 24.0;
    let edge = (size - 24.0 * k) / 2.0;
    let mut out = Vec::with_capacity(SIZE * SIZE * 4);
    for i in 0..SIZE * SIZE {
        let (x, y) = ((i % SIZE) as f32 + 0.5, (i / SIZE) as f32 + 0.5);
        let half = size / 2.0;
        let tile = (0.5 - to_box(x - half, y - half, (half, half), size * 0.26)).clamp(0.0, 1.0);
        let ink = (0.5 - away(drawing.parts, ((x - edge) / k, (y - edge) / k)) * k).clamp(0.0, 1.0);
        // A little lighter at the top, and deep enough for white to show up on it.
        let deep = 0.90 - 0.20 * y / size;
        out.extend(tone.map(|c| (c * deep * (1.0 - ink) + 255.0 * ink) as u8));
        out.push((tile * 255.0) as u8);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_one_can_be_drawn_and_found() {
        for (i, drawing) in ALL.iter().enumerate() {
            let picture = pixels(i, drawing.colour).unwrap();
            assert_eq!(picture.len(), SIZE * SIZE * 4);
            let white = picture.chunks(4).filter(|p| p[0] > 240 && p[1] > 240 && p[2] > 240).count();
            assert!((60..900).contains(&white), "{}: {white}", drawing.name);
            assert!(search(drawing.name).contains(&i));
            assert_eq!(called(drawing.name), Some(i));
        }
    }
}
