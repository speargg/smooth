//! What the pages for looking at a password or a code, and for changing one, are made of.

use super::{popup::tick, settings::ring, *};
use egui::{Id, Painter, Pos2, Response, Shape, text::LayoutJob};
use stash::strength::Strength;

pub const BLUE: Color32 = Color32::from_rgb(0x3F, 0x82, 0xEE);
const SKY: Color32 = Color32::from_rgb(0x7C, 0xC4, 0xFF);
const PEACH: Color32 = Color32::from_rgb(0xFF, 0xB2, 0x7A);
/// Text that only needs to be there for whoever looks for it.
pub const FAINT: Color32 = Color32::from_rgb(0x7F, 0x85, 0x8A);
/// Where the values of a card start, after what they're called.
pub const VALUE: f32 = 106.0;

/// Hebrew and Arabic are laid out with more letters than there are, so at the end of a line the cursor could be after some
/// that don't exist. Backspace did nothing there, and Ctrl+Delete ended the program.
pub fn cursor_inside(ctx: &egui::Context, id: Id, text: &str) {
    let last = egui::text::CCursor::new(text.chars().count());
    if let Some(mut state) = egui::TextEdit::load_state(ctx, id)
        && let Some(mut range) = state.cursor.char_range().filter(|r| r.primary.index.max(r.secondary.index) > last.index)
    {
        for end in [&mut range.primary, &mut range.secondary] {
            if end.index > last.index {
                *end = last;
            }
        }
        state.cursor.set_char_range(Some(range));
        egui::TextEdit::store_state(ctx, id, state);
    }
}

/// Small line drawings besides the ones in settings.rs, on the same 24 by 24 grid.
#[derive(Clone, Copy, PartialEq)]
pub enum Sign {
    Copy,
    Eye,
    Again,
    Plus,
    UpDown,
    Options,
    Scan,
    Pencil,
    Back,
}

/// `turn` is how far round it is, in whole turns, or how far open an eye is.
pub fn sign(painter: &Painter, which: Sign, spot: Rect, ink: Color32, turn: f32) {
    let k = spot.width() / 24.0;
    let at = |x: f32, y: f32| spot.min + vec2(x, y) * k;
    let pen = Stroke::new((1.9 * k).max(1.3), ink);
    let path = |points: &[(f32, f32)]| {
        painter.add(Shape::line(points.iter().map(|&(x, y)| at(x, y)).collect(), pen));
    };
    match which {
        Sign::Copy => {
            painter.rect_stroke(Rect::from_min_max(at(9.0, 9.0), at(20.6, 20.6)), 3.2 * k, pen, egui::StrokeKind::Middle);
            path(&[(5.8, 15.0), (4.6, 14.6), (3.6, 13.5), (3.4, 12.2), (3.4, 6.4), (3.9, 4.7), (5.1, 3.7), (6.4, 3.4), (12.2, 3.4), (13.6, 3.7), (14.6, 4.7), (15.0, 5.9)]);
        }
        Sign::Eye => {
            // One line for each lid. Closed, both lie where the lower one is, with lashes under it.
            let lid = |depth: f32| {
                let corner = 12.0 - 2.6 * (1.0 - turn);
                Shape::line((0..=24).map(|i| i as f32 / 12.0 - 1.0).map(|u| at(12.0 + 9.7 * u, corner + depth * (1.0 - u * u))).collect(), pen)
            };
            let low = 6.2 + 0.7 * turn;
            painter.add(lid(low));
            if turn > 0.0 {
                painter.add(lid(low - 13.8 * turn));
                let seen = ((turn - 0.35) / 0.65).clamp(0.0, 1.0);
                painter.circle_filled(at(12.0, 12.0), 3.3 * k * seen, ink);
            }
            let lash = (1.0 - turn * 2.0).max(0.0);
            if lash > 0.0 {
                for (x, y, along, down) in [(12.0, 15.6, 0.0, 4.6), (6.7, 13.8, -2.5, 3.9), (17.3, 13.8, 2.5, 3.9)] {
                    path(&[(x, y), (x + along * lash, y + down * lash)]);
                }
            }
        }
        Sign::Back => path(&[(14.6, 5.6), (8.4, 12.0), (14.6, 18.4)]),
        Sign::Pencil => {
            painter.add(Shape::closed_line(vec![at(4.4, 19.6), at(5.6, 14.6), at(15.4, 4.8), at(19.2, 8.6), at(9.4, 18.4)], pen));
            path(&[(13.0, 7.2), (16.8, 11.0)]);
        }
        Sign::Again => {
            let round = |a: f32, r: f32| {
                let a = (a + turn * 360.0).to_radians();
                at(12.0 + r * a.cos(), 12.0 + r * a.sin())
            };
            painter.add(Shape::line((0..=28).map(|i| round(-42.0 + 312.0 * i as f32 / 28.0 - 270.0, 8.2)).collect(), pen));
            // The arrow's head, at the end that leads.
            let tip = round(0.0, 8.2);
            painter.add(Shape::line(vec![round(-42.0, 10.4), tip, round(-22.0, 3.6)], pen));
        }
        Sign::Plus => {
            path(&[(12.0, 5.0), (12.0, 19.0)]);
            path(&[(5.0, 12.0), (19.0, 12.0)]);
        }
        Sign::UpDown => {
            path(&[(8.0, 9.6), (12.0, 5.4), (16.0, 9.6)]);
            path(&[(8.0, 14.4), (12.0, 18.6), (16.0, 14.4)]);
        }
        Sign::Options => {
            for (y, x) in [(7.6, 15.0), (16.4, 9.0)] {
                path(&[(3.6, y), (x - 2.8, y)]);
                path(&[(x + 2.8, y), (20.4, y)]);
                painter.circle_stroke(at(x, y), 2.8 * k, pen);
            }
        }
        Sign::Scan => {
            for (x, y) in [(4.0, 4.0), (20.0, 4.0), (20.0, 20.0), (4.0, 20.0)] {
                let inward = |v: f32| if v < 12.0 { v + 4.6 } else { v - 4.6 };
                path(&[(inward(x), y), (x, y), (x, inward(y))]);
            }
            path(&[(4.0, 12.0), (20.0, 12.0)]);
        }
    }
}

/// How far something new on a page has come in. It starts over whenever `what` is about something else.
pub fn arrive(ctx: &egui::Context, place: &'static str, what: impl std::hash::Hash + std::fmt::Debug) -> f32 {
    let (id, seen) = (Id::unique(("arrive", place)), Id::unique(("arrived", place)));
    let what = Id::unique((place, what));
    if ctx.data(|d| d.get_temp::<Id>(seen)) != Some(what) {
        ctx.data_mut(|d| d.insert_temp(seen, what));
        motion::put(ctx, id, 0.0);
    }
    motion::follow(ctx, id, 1.0, motion::QUICK)
}

/// A small button that's only a drawing, `size` across.
pub fn sign_button(ui: &egui::Ui, middle: Pos2, size: f32, id: &str, which: Sign, name: &str, lit: bool, turn: f32) -> bool {
    let spot = Rect::from_center_size(middle, Vec2::splat(size));
    let answer = ui.interact(spot, Id::unique(("sign", id)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    answer.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    let over = motion::turn(ui.ctx(), answer.id, answer.hovered() || answer.has_focus() || lit, motion::QUICK);
    ui.painter().rect_filled(spot, CornerRadius::same(7), Color32::from_white_alpha((over * 20.0) as u8));
    ring(ui, spot, 7, &answer, look().text);
    let across = if which == Sign::Eye { 20.0 } else { 16.0 };
    sign(ui.painter(), which, Rect::from_center_size(middle, Vec2::splat(across)), look().quiet.lerp_to_gamma(look().text, over), turn);
    answer.clicked()
}

/// Shows a password or covers it again. The eye is open for as long as the password can be seen.
pub fn eye(ui: &egui::Ui, middle: Pos2, id: &str, seen: bool) -> bool {
    let open = motion::turn(ui.ctx(), Id::unique(("eye", id)), seen, motion::SMOOTH);
    sign_button(ui, middle, 28.0, id, Sign::Eye, if seen { "Hide password" } else { "Show password" }, false, open)
}

/// A button whose right edge is at `end`. The main one is white. Gives its left edge too.
pub fn chip(ui: &egui::Ui, end: Pos2, text: &str, main: bool, ready: bool) -> (Response, f32) {
    let on = motion::turn(ui.ctx(), Id::unique(("chip ready", text)), ready, motion::SMOOTH);
    let ink = if main { look().panel } else { look().text };
    let galley = ui.painter().layout_no_wrap(text.to_owned(), bold(13.0), Color32::PLACEHOLDER);
    let rect = Rect::from_min_max(pos2((end.x - galley.size().x - 30.0).round(), end.y - 15.5), pos2(end.x, end.y + 15.5));
    let answer = ui.interact(rect, Id::unique(("chip", text)), Sense::click());
    answer.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, text));
    let over = motion::turn(ui.ctx(), answer.id.with("over"), answer.hovered() || answer.has_focus(), motion::QUICK);
    let down = motion::turn(ui.ctx(), answer.id.with("down"), answer.is_pointer_button_down_on(), 0.08);
    let painter = ui.painter().clone();
    // What can't be pressed yet is a faint shape with faint words, whichever kind it is.
    let off = Color32::from_rgb(0x8A, 0x8F, 0x94);
    let ink = off.lerp_to_gamma(ink, on);
    let main_fill = look().panel.lerp_to_gamma(Color32::WHITE, 0.08).lerp_to_gamma(look().text.lerp_to_gamma(Color32::from_rgb(0xD9, 0xDC, 0xDF), over), on);
    let fill = if main { main_fill } else { look().panel.lerp_to_gamma(Color32::WHITE, 0.09 + 0.06 * over) };
    painter.rect_filled(rect.shrink(down), CornerRadius::same(9), fill);
    ring(ui, rect.shrink(2.0), 7, &answer, ink);
    painter.galley(rect.center() - galley.size() / 2.0, galley, ink);
    (answer, rect.min.x - 8.0)
}

/// A button that's only words.
pub fn words(ui: &egui::Ui, start: Pos2, text: &str, ink: Color32, lit: Color32) -> Response {
    let galley = ui.painter().layout_no_wrap(text.to_owned(), medium(13.5), Color32::PLACEHOLDER);
    let rect = Rect::from_min_size(pos2(start.x, start.y - galley.size().y / 2.0), galley.size());
    let answer = ui.interact(rect.expand2(vec2(8.0, 7.0)), Id::unique(("words", text)), Sense::click());
    answer.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, text));
    let over = motion::turn(ui.ctx(), answer.id, answer.hovered() || answer.has_focus(), motion::QUICK);
    ring(ui, rect.expand2(vec2(8.0, 6.0)), 8, &answer, look().text);
    ui.painter().galley(rect.min, galley, ink.lerp_to_gamma(lit, over));
    answer
}

/// The top of a page that's opened beside the list: a way back and what it is. True when that's pressed.
pub fn top(ui: &egui::Ui, whole: Rect, title: &str) -> bool {
    let y = whole.min.y + 32.0;
    let back = words(ui, pos2(whole.min.x + 22.0, y), "Back", look().quiet, look().text).clicked();
    ui.painter().text(pos2(whole.center().x, y), Align2::CENTER_CENTER, title, bold(14.0), look().text);
    back
}

/// How far down the middle of the first line of text is, in a part of a card this tall.
pub fn first_line(tall: f32) -> f32 {
    if tall > 52.0 { 23.0 } else { tall / 2.0 }
}

/// What a line is called, at its left.
pub fn called(painter: &Painter, rect: Rect, label: &str) {
    painter.text(pos2(rect.min.x + 14.0, rect.min.y + first_line(rect.height())), Align2::LEFT_CENTER, label, medium(13.0), look().quiet);
}

/// The two sheets that say something can be copied, which turn into a tick once it was.
pub fn copy_mark(ctx: &egui::Context, painter: &Painter, middle: Pos2, id: &str, done: bool) {
    let on = motion::turn(ctx, Id::unique(("copied", id)), done, motion::SMOOTH);
    let spot = Rect::from_center_size(middle, Vec2::splat(16.0));
    if on < 1.0 {
        let ink = look().text.gamma_multiply(0.8 * (1.0 - 2.0 * on).max(0.0));
        sign(painter, Sign::Copy, Rect::from_center_size(middle, spot.size() * (1.0 - 0.2 * on)), ink, 0.0);
    }
    if on > 0.0 {
        let mut painter = painter.clone();
        painter.multiply_opacity(on);
        tick(&painter, spot.expand(1.5), on);
    }
}

/// A few quiet words under a code, which make way for "Copied" for a moment.
pub fn said_or_copied(painter: &Painter, middle: Pos2, said: &str, id: Id, copied: bool) {
    let done = motion::turn(painter.ctx(), id, copied, motion::SMOOTH);
    painter.text(middle, Align2::CENTER_CENTER, said, medium(12.0), FAINT.gamma_multiply((1.0 - 2.0 * done).max(0.0)));
    if done > 0.0 {
        let mut painter = painter.clone();
        painter.multiply_opacity(done);
        let text = painter.text(middle + vec2(9.0, 0.0), Align2::CENTER_CENTER, "Copied", bold(12.5), popup::COPIED);
        tick(&painter, Rect::from_center_size(pos2(text.min.x - 11.0, middle.y), Vec2::splat(15.0)), done);
    }
}

fn letter_ink(letter: char) -> Color32 {
    if letter.is_numeric() {
        SKY
    } else if letter.is_alphabetic() {
        look().text
    } else {
        PEACH
    }
}

const DOWN: f32 = 21.0;

/// Where each letter of a written out password goes, and how tall all of it is. They stand a little apart, so that it's
/// easy to copy by eye.
fn placed(painter: &Painter, width: f32, password: &str) -> (Vec<(char, egui::Vec2)>, f32) {
    let (mut x, mut y) = (0.0, 0.0);
    let places = password.chars().map(|letter| {
        let wide = painter.layout_no_wrap(letter.into(), bold(14.5), Color32::PLACEHOLDER).size().x;
        if x > 0.0 && x + wide > width {
            (x, y) = (0.0, y + DOWN);
        }
        let place = vec2(x, y);
        x += wide + 1.1;
        (letter, place)
    }).collect();
    (places, y + DOWN)
}

pub fn letters_tall(painter: &Painter, password: &str, width: f32) -> f32 {
    placed(painter, width, password).1
}

/// A password written out, with numbers and signs in colours of their own. One letter at a time, so the whole of it is
/// never laid out anywhere.
pub fn letters(painter: &Painter, start: Pos2, width: f32, password: &str) {
    for (letter, place) in placed(painter, width, password).0 {
        painter.text(start + place + vec2(0.0, DOWN / 2.0), Align2::LEFT_CENTER, letter, bold(14.5), letter_ink(letter));
    }
}

/// The same colours for a password that's being typed.
pub fn typed(password: &str) -> LayoutJob {
    typed_at(password, 14.0)
}

/// The same in another size.
pub fn typed_at(password: &str, size: f32) -> LayoutJob {
    let mut job = LayoutJob { keep_trailing_whitespace: true, ..Default::default() };
    job.wrap.max_width = f32::INFINITY;
    let (mut start, mut ink) = (0, password.chars().next().map_or(look().text, letter_ink));
    for (i, letter) in password.char_indices() {
        if letter_ink(letter) != ink {
            job.append(&password[start..i], 0.0, typed_format(ink, size));
            (start, ink) = (i, letter_ink(letter));
        }
    }
    job.append(&password[start..], 0.0, typed_format(ink, size));
    job
}

/// One to look at, large and around `middle`, on as many lines as it takes.
/// A new one is written out from left to right: `come` is how many seconds ago that began, while it lasts.
pub fn sample(painter: &Painter, middle: Pos2, width: f32, password: &str, come: Option<f32>) {
    let size = if password.chars().count() > 32 { 17.0 } else { 21.0 };
    let mut job = LayoutJob { halign: egui::Align::Center, ..Default::default() };
    (job.wrap.max_width, job.wrap.break_anywhere) = (width, true);
    let each = 0.38 / password.chars().count().max(1) as f32;
    for (at, letter) in password.chars().enumerate() {
        let here = come.map_or(1.0, |gone| motion::ease((gone - each * at as f32) / 0.2));
        let format = egui::TextFormat { font_id: bold(size), color: letter_ink(letter).gamma_multiply(here), extra_letter_spacing: 1.2, ..Default::default() };
        job.append(letter.encode_utf8(&mut [0; 4]), 0.0, format);
    }
    let text = painter.layout_job(job);
    painter.galley(middle - vec2(0.0, text.size().y / 2.0), text, look().text);
}

fn typed_format(colour: Color32, size: f32) -> egui::TextFormat {
    egui::TextFormat { font_id: bold(size), color: colour, extra_letter_spacing: if size < 14.0 { 0.1 } else { 0.5 }, valign: egui::Align::Center, ..Default::default() }
}

/// The colour a logo is remembered by: the one there's most of, leaving out white, greys and black.
pub fn main_colour(pixels: &[u8]) -> Option<Color32> {
    const HUES: usize = 24;
    let mut sums = [[0.0f32; 4]; HUES];
    let mut solid = 0.0;
    for p in pixels.chunks_exact(4).filter(|p| p[3] > 127) {
        solid += 1.0;
        let [r, g, b] = [p[0], p[1], p[2]].map(f32::from);
        let (most, least) = (r.max(g).max(b), r.min(g).min(b));
        let depth = most - least;
        if depth < 48.0 || most < 60.0 {
            continue;
        }
        let hue = if most == r { ((g - b) / depth).rem_euclid(6.0) } else if most == g { (b - r) / depth + 2.0 } else { (r - g) / depth + 4.0 };
        // Strong colours count for more than pale ones.
        let weight = depth / 255.0;
        let sum = &mut sums[(hue / 6.0 * HUES as f32) as usize % HUES];
        for (total, part) in sum.iter_mut().zip([r, g, b, 1.0]) {
            *total += part * weight;
        }
    }
    // Neighbours are the same colour in another light.
    let near = |at: usize| sums[at][3] + (sums[(at + 1) % HUES][3] + sums[(at + HUES - 1) % HUES][3]) / 2.0;
    let mut best = (0..HUES).max_by(|a, b| near(*a).total_cmp(&near(*b)))?;
    // Of a logo in many colours the calmest does: a red page looks like a warning.
    let all: f32 = sums.iter().map(|s| s[3]).sum();
    if near(best) < all * 0.45 {
        best = (0..HUES).filter(|at| near(*at) > all * 0.15).min_by_key(|at| at.abs_diff(HUES * 7 / 12)).unwrap_or(best);
    }
    let [r, g, b, weight] = sums[best];
    (weight > solid * 0.04 && weight > 0.0).then(|| Color32::from_rgb((r / weight) as u8, (g / weight) as u8, (b / weight) as u8))
}

/// A tint that fades out downwards.
pub fn glow(painter: &Painter, rect: Rect, colour: Color32, strength: f32) {
    let mut mesh = egui::Mesh::default();
    const STEPS: u32 = 12;
    for i in 0..=STEPS {
        let down = i as f32 / STEPS as f32;
        let ink = colour.gamma_multiply(strength * (1.0 - down).powf(1.4));
        let y = rect.min.y + rect.height() * down;
        mesh.colored_vertex(pos2(rect.min.x, y), ink);
        mesh.colored_vertex(pos2(rect.max.x, y), ink);
        if i < STEPS {
            let v = i * 2;
            mesh.add_triangle(v, v + 1, v + 2);
            mesh.add_triangle(v + 1, v + 2, v + 3);
        }
    }
    painter.add(mesh);
}

/// Lets whatever is under it run out into `ground` towards the right.
pub fn fade(painter: &Painter, rect: Rect, ground: Color32) {
    let mut mesh = egui::Mesh::default();
    for (x, ink) in [(rect.min.x, Color32::TRANSPARENT), (rect.max.x, ground)] {
        mesh.colored_vertex(pos2(x, rect.min.y), ink);
        mesh.colored_vertex(pos2(x, rect.max.y), ink);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 2, 3);
    painter.add(mesh);
}

/// A place for a picture that isn't there yet: a dashed frame with a hill and a sun in it.
pub fn no_picture(painter: &Painter, spot: Rect, ink: Color32) {
    let spot = spot.shrink(1.0);
    painter.rect_filled(spot, spot.width() * 0.26, look().panel.lerp_to_gamma(Color32::WHITE, 0.05));
    dashed(painter, spot, spot.width() * 0.26, ink.gamma_multiply(0.75));
    let k = spot.width() / 46.0;
    let at = |x: f32, y: f32| spot.min + vec2(x, y) * k;
    let pen = Stroke::new(1.9 * k, ink);
    painter.circle_stroke(at(17.6, 17.6), 2.9 * k, pen);
    painter.add(Shape::line(vec![at(11.5, 31.0), at(18.6, 24.4), at(22.6, 28.0), at(29.0, 20.6), at(34.8, 27.4)], pen));
}

/// The edge of something that isn't there yet.
pub fn dashed(painter: &Painter, spot: Rect, round: f32, ink: Color32) {
    let mut edge = Vec::new();
    for (corner, from) in [(pos2(spot.max.x - round, spot.min.y + round), 0.0f32), (pos2(spot.max.x - round, spot.max.y - round), 90.0), (pos2(spot.min.x + round, spot.max.y - round), 180.0), (pos2(spot.min.x + round, spot.min.y + round), 270.0)] {
        edge.extend((0..=8).map(|i| (from + i as f32 * 11.25).to_radians()).map(|turn| corner + vec2(turn.sin(), -turn.cos()) * round));
    }
    edge.push(edge[0]);
    painter.extend(Shape::dashed_line(&edge, Stroke::new(1.3, ink), 4.4, 3.4));
}

/// A pencil, small enough for a corner.
pub fn pencil(painter: &Painter, middle: Pos2, ink: Color32) {
    let at = |x: f32, y: f32| middle + vec2(x, y);
    painter.add(Shape::closed_line(vec![at(-3.7, 3.7), at(-3.1, 1.2), at(1.7, -3.6), at(3.6, -1.7), at(-1.2, 3.1)], Stroke::new(1.15, ink)));
}

/// A logo on its own, or the first letter of the name on a tile.
pub fn big_logo(painter: &Painter, spot: Rect, picture: Option<&egui::TextureHandle>, name: &str) {
    if let Some(texture) = picture {
        painter.image(texture.id(), spot, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        return;
    }
    let colour = settings::own_colour(name);
    painter.rect_filled(spot, spot.width() * 0.26, look().panel.lerp_to_gamma(colour, 0.44));
    if let Some(letter) = name.chars().find(|c| c.is_alphanumeric()) {
        painter.text(spot.center(), Align2::CENTER_CENTER, letter.to_uppercase(), bold(spot.width() * 0.46), colour.lerp_to_gamma(Color32::WHITE, 0.6));
    }
}

/// Four bars and a word for how good a password is.
pub fn strength_bar(ui: &mut egui::Ui, strength: Strength) {
    strength_from(ui, strength, VALUE);
}

/// The same, starting where the values of its card do.
pub fn strength_from(ui: &mut egui::Ui, strength: Strength, value: f32) {
    let colour = match strength {
        Strength::Weak => Color32::from_rgb(0xF8, 0x71, 0x71),
        Strength::Fair => Color32::from_rgb(0xFB, 0xBF, 0x24),
        Strength::Good => Color32::from_rgb(0xA6, 0xD9, 0x5B),
        Strength::Strong => Color32::from_rgb(0x4A, 0xDE, 0x80),
    };
    let (rect, answer) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
    answer.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, format!("Strength: {}", strength.word())));
    let y = rect.min.y + 4.0;
    let (start, end) = (rect.min.x + value, rect.max.x - 14.0 - 44.0);
    let each = (end - start - 12.0) / 4.0;
    for i in 0..4 {
        let on = motion::turn(ui.ctx(), Id::unique(("strength", i)), i < strength as usize, motion::SMOOTH);
        let bar = Rect::from_min_size(pos2(start + (each + 4.0) * i as f32, y - 1.5), vec2(each, 3.0));
        ui.painter().rect_filled(bar, 1.5, Color32::from_white_alpha(22));
        if on > 0.0 {
            ui.painter().rect_filled(bar.with_max_x(bar.min.x + each * on), 1.5, colour);
        }
    }
    ui.painter().text(pos2(rect.max.x - 14.0, y), Align2::RIGHT_CENTER, strength.word(), medium(12.0), colour.lerp_to_gamma(Color32::WHITE, 0.25));
}

/// When something happened, as people say it. The year goes without saying if it's this one.
pub fn day(seconds: u64) -> String {
    let date = vault::date(local(seconds));
    let same = date.get(..5) == vault::date(clock()).get(..5);
    written(&date, same)
}

/// "2026-12-26" as people write it.
pub fn written(date: &str, short: bool) -> String {
    const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    let parts: Vec<usize> = date.split('-').filter_map(|p| p.parse().ok()).collect();
    match parts[..] {
        [_, month @ 1..=12, day] if short => format!("{day} {}", MONTHS[month - 1]),
        [year, month @ 1..=12, day] => format!("{day} {} {year}", MONTHS[month - 1]),
        _ => date.to_owned(),
    }
}
