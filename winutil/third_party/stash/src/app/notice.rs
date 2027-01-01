//! That there's a new version: the badge in the popup's corner, the page it opens, the card and the switches in the settings, and the dot
//! on the icon. Also the card that asks once how someone wants to have them.
//! Nearly the same file as in the other small apps. What it shows, and what a press does, is `renew`'s.

use super::{AMBER, bold, look::BLUE, medium, motion, paint};
use crate::platform::{self, Picture};
use eframe::egui::{self, Color32, CornerRadius, Id, Painter, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Vec2, epaint::RectShape, pos2, vec2};
use renew::{Answer, Stage, Start, Updates};
use std::sync::atomic::{AtomicU8, Ordering::Relaxed};

const PANEL: Color32 = Color32::from_rgb(0x16, 0x18, 0x1A);
const TEXT: Color32 = Color32::from_rgb(0xF5, 0xF6, 0xF7);
const QUIET: Color32 = Color32::from_rgb(0x9C, 0xA1, 0xA6);
const CARD: Color32 = Color32::from_rgb(0x20, 0x23, 0x25);
const LEAF: Color32 = Color32::from_rgb(0x34, 0xC1, 0x6B);
/// Half as wide as the badge.
const BADGE: f32 = 11.0;
/// How high the popup's sheet is while it shows the page.
pub const PAGE: f32 = 236.0;

fn white(alpha: u8) -> Color32 {
    Color32::from_white_alpha(alpha)
}

/// What this app, which is running, knows about new versions of itself. `files` are those of its own that a new version may change.
pub fn begin(ctx: &egui::Context, name: &str, version: &str, files: &[&str]) -> Updates {
    // The Store sees to that.
    if name == "Smooth Stash" || stash::store::from_store() {
        return asleep(name, version, std::path::Path::new("NUL\\nowhere"));
    }
    let waker = ctx.clone();
    Updates::new(about(name, platform::data_folder(), files), version, std::env::args().any(|arg| arg == "--renewed"), move || waker.request_repaint())
}

/// The same without looking for any, until `begin` takes its place, and for tests.
pub fn asleep(name: &str, version: &str, folder: &std::path::Path) -> Updates {
    Updates::asleep(about(name, folder.into(), &[]), version)
}

fn about(name: &str, data: std::path::PathBuf, files: &[&str]) -> renew::App {
    let exe = std::env::current_exe().unwrap_or_default();
    renew::App { name: name.into(), repo: format!("matisseduffield/{}", name.to_lowercase()), exe, data, files: files.iter().map(|file| (*file).to_owned()).collect() }
}

/// 0 before anything was drawn, 1 once something was, and 2 when that has been said.
static DRAWN: AtomicU8 = AtomicU8::new(0);

/// With every frame.
pub fn drawn(ctx: &egui::Context) {
    if DRAWN.compare_exchange(0, 1, Relaxed, Relaxed).is_ok() {
        ctx.request_repaint();
    }
}

/// Between frames, also while nothing can be seen. Whoever put this version here hears that it works, the icon gets its dot, and a new
/// version that's ready is put in place as soon as the app isn't in the middle of something. `quiet` is whether that may also happen
/// without anyone having pressed anything: never while something of the app can be seen, nor over a game or a film.
pub fn tend(updates: &Updates, name: &str, free: bool, quiet: bool) {
    if DRAWN.compare_exchange(1, 2, Relaxed, Relaxed).is_ok() {
        renew::started(name);
    }
    platform::set_dot(updates.dot());
    let unnoticed = || free && quiet && !platform::is_open() && !renew::is_busy();
    updates.renew(unnoticed);
    if updates.is_unasked() && updates.stage() == Stage::Ready && !unnoticed() {
        updates.hold();
    }
    if free && updates.stage() == Stage::Ready {
        let open = platform::is_open();
        let aside = || {
            platform::step_aside();
            Ok(())
        };
        updates.put(if open { Start::Open } else { Start::Quietly }, aside, move || platform::come_back(open), || platform::leave());
    }
}

/// What the menu says, if there's something to get: also when someone said Later.
pub fn offer(updates: &Updates) -> Option<String> {
    let (version, stage) = (updates.release()?.version, updates.stage());
    Some(match stage {
        Stage::Getting(_) | Stage::Ready | Stage::Starting => format!("Getting {version}"),
        _ => format!("Update to {version}"),
    })
}

/// A new version's name and what it says about itself. Made up ones are for pictures.
fn words(updates: &Updates) -> (String, Vec<String>) {
    updates.release().map_or_else(Default::default, |release| (release.version.to_string(), release.news))
}

#[derive(Clone, Copy, PartialEq)]
enum Mark {
    Down,
    Tick,
    Again,
    Bell,
}

fn mark(painter: &Painter, at: Pos2, what: Mark, size: f32, ink: Color32) {
    let (unit, width) = (size / 16.0, size * 0.115);
    let line = |points: &[(f32, f32)]| paint::line(painter, &points.iter().map(|(x, y)| at + unit * vec2(x - 8.0, y - 8.0)).collect::<Vec<_>>(), false, width, ink);
    match what {
        Mark::Down => [&[(8.0, 2.6), (8.0, 9.6)][..], &[(4.9, 6.9), (8.0, 10.0)], &[(8.0, 10.0), (11.1, 6.9)], &[(3.2, 13.2), (12.8, 13.2)]].into_iter().for_each(line),
        Mark::Tick => [&[(3.6, 8.4), (6.8, 11.5)][..], &[(6.8, 11.5), (12.6, 5.0)]].into_iter().for_each(line),
        Mark::Bell => {
            let mut bell = paint::arc(at + unit * vec2(0.0, -1.0), 3.8 * unit, -0.25, 0.25);
            bell.extend([(11.8, 10.9), (12.9, 12.1), (3.1, 12.1), (4.2, 10.9)].map(|(x, y)| at + unit * vec2(x - 8.0, y - 8.0)));
            paint::line(painter, &bell, true, width, ink);
            line(&[(6.9, 14.3), (9.1, 14.3)]);
        }
        Mark::Again => {
            paint::line(painter, &paint::arc(at, 5.0 * unit, 0.3, 1.155), false, width, ink);
            [&[(12.5, 2.7), (12.5, 5.5)][..], &[(12.5, 5.5), (9.7, 5.5)]].into_iter().for_each(line);
        }
    }
}

fn write(painter: &Painter, at: Pos2, words: &str, font: egui::FontId, wide: f32, ink: Color32) {
    let mut job = egui::text::LayoutJob::simple_singleline(words.to_owned(), font, ink);
    job.wrap = egui::text::TextWrapping::truncate_at_width(wide.max(1.0));
    let galley = painter.layout_job(job);
    painter.galley(pos2(at.x, motion::near(painter.ctx(), at.y - galley.size().y / 2.0)), galley, ink);
}

fn press(ui: &egui::Ui, rect: Rect, id: &'static str, says: &str) -> Response {
    let answer = ui.interact(rect, Id::unique(("notice", id)), Sense::click());
    answer.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, says));
    answer
}

fn near(ui: &egui::Ui, answer: &Response) -> f32 {
    motion::turn(ui.ctx(), answer.id.with("near"), answer.hovered() || answer.has_focus(), motion::QUICK)
}

/// A round button, white or quiet.
fn pill(ui: &egui::Ui, rect: Rect, says: &'static str, white_one: bool) -> bool {
    let answer = press(ui, rect, says, says);
    let down = motion::turn(ui.ctx(), answer.id.with("down"), answer.is_pointer_button_down_on(), 0.08);
    let (painter, lit) = (ui.painter(), near(ui, &answer));
    let round = CornerRadius::same((rect.height() / 2.0) as u8);
    let (back, ink) = if white_one { (TEXT.lerp_to_gamma(Color32::from_rgb(0xD8, 0xDB, 0xDE), lit), PANEL) } else { (white(24).lerp_to_gamma(white(40), lit), TEXT) };
    painter.rect_filled(rect.shrink(down), round, back);
    if answer.has_focus() {
        painter.rect_stroke(rect.expand(2.0), CornerRadius::same((rect.height() / 2.0) as u8 + 2), Stroke::new(1.5, BLUE), StrokeKind::Inside);
    }
    let galley = painter.layout_no_wrap(says.to_owned(), bold(13.0), ink);
    painter.galley(rect.center() - vec2(galley.size().x / 2.0, motion::near(ui.ctx(), galley.size().y / 2.0)), galley, ink);
    answer.clicked()
}

/// Windows cuts the popup off at its edge, so it's whole inside the corner rather than half outside, where the settings' button is
/// otherwise.
fn corner(sheet: Rect) -> Pos2 {
    sheet.right_top() + vec2(-22.0, 23.0)
}

fn there(ctx: &egui::Context, updates: &Updates) -> f32 {
    motion::turn(ctx, Id::unique(("notice", "there")), updates.stage() != Stage::Quiet, motion::QUICK)
}

/// How far that button moves over for it.
pub fn room(ctx: &egui::Context, updates: &Updates) -> f32 {
    motion::near(ctx, 28.0 * there(ctx, updates))
}

/// In the popup's corner, over everything else there. True if it was pressed: then the page comes.
pub fn badge(ui: &egui::Ui, sheet: Rect, updates: &Updates) -> bool {
    let (ctx, stage) = (ui.ctx(), updates.stage());
    let there = there(ctx, updates);
    if there == 0.0 {
        return false;
    }
    let (at, painter) = (corner(sheet), ui.painter());
    let answer = press(ui, Rect::from_center_size(at, Vec2::splat(2.0 * BADGE)), "badge", if stage == Stage::Done { "Up to date" } else { "New version" });
    let lit = near(ui, &answer);
    let radius = (BADGE + lit) * there;
    let (colour, what) = match stage {
        Stage::Done => (LEAF, Mark::Tick),
        Stage::Trouble(_) => (AMBER.lerp_to_gamma(Color32::BLACK, 0.12), Mark::Again),
        _ => (BLUE, Mark::Down),
    };
    for (more, dark) in [(3.0, 14), (2.0, 22), (1.0, 32)] {
        painter.circle_filled(at + vec2(0.0, 1.5), radius + more, Color32::from_black_alpha(dark).gamma_multiply(there));
    }
    painter.circle_filled(at, radius, colour.lerp_to_gamma(Color32::WHITE, 0.12 * lit));
    if let Some(far) = far(ui, &stage) {
        painter.circle_stroke(at, 8.3 * there, Stroke::new(1.8, white(60)));
        if far > 0.0 {
            paint::line(painter, &paint::arc(at, 8.3 * there, 0.0, far), false, 1.8, Color32::WHITE);
        }
        mark(painter, at, what, 8.5 * there, Color32::WHITE);
    } else {
        mark(painter, at, what, 13.0 * there, Color32::WHITE);
    }
    if answer.has_focus() {
        painter.circle_stroke(at, radius + 2.0, Stroke::new(1.5, TEXT));
    }
    if answer.clicked() {
        motion::begin(ctx, coming());
    }
    answer.clicked()
}

/// The page comes in.
fn coming() -> Id {
    Id::unique(("notice", "coming"))
}

/// The popup's page about the new version. `logo` draws the app's own, this big. False once it's over, and the popup shows what it
/// always does.
pub fn page(ui: &egui::Ui, sheet: Rect, updates: &Updates, name: &str, logo: impl FnOnce(&Painter, Pos2, f32)) -> bool {
    let come = motion::run(ui.ctx(), coming(), motion::SMOOTH).map_or(1.0, |gone| motion::ease(gone / motion::SMOOTH));
    let (mut painter, stage) = (ui.painter().clone(), updates.stage());
    painter.multiply_opacity(come);
    let painter = &painter;
    let (version, news) = words(updates);
    if version.is_empty() && stage != Stage::Done {
        // It was switched off, or the newest is this one after all.
        return false;
    }
    let (over, under) = match &stage {
        // Someone who said Later can still have a look.
        Stage::Found | Stage::Quiet => (format!("{name} {version}"), if news.is_empty() { vec!["A new version".into()] } else { news }),
        Stage::Getting(percent) => (format!("Getting {version}"), vec![format!("{percent}%")]),
        Stage::Ready => (format!("Got {version}"), vec!["Waits until it’s free".into()]),
        Stage::Starting => (format!("Starting {version}"), vec!["One moment".into()]),
        Stage::Trouble(why) => ("Didn’t update".into(), vec![why.clone()]),
        Stage::Done => (format!("{name} is up to date"), vec!["This is the new version".into()]),
    };
    let at = pos2(sheet.center().x, sheet.top());
    let place = Rect::from_center_size(at + vec2(0.0, 50.0), Vec2::splat(56.0 * (0.8 + 0.2 * come)));
    logo(painter, place.center(), place.width());
    // The lower half of a logo is as dark as the popup.
    painter.rect_stroke(place, CornerRadius::same(13), Stroke::new(1.0, white(24)), StrokeKind::Inside);
    let middle = |down: f32, words: &str, font: egui::FontId, ink: Color32| {
        let mut job = egui::text::LayoutJob::simple_singleline(words.to_owned(), font, ink);
        job.wrap = egui::text::TextWrapping::truncate_at_width(sheet.width() - 32.0);
        let galley = painter.layout_job(job);
        painter.galley(pos2(at.x - galley.size().x / 2.0, motion::near(ui.ctx(), at.y + down - galley.size().y / 2.0)), galley, ink);
    };
    middle(98.0, &over, bold(16.0), TEXT);
    for (line, words) in under.iter().take(2).enumerate() {
        middle(124.0 + 20.0 * line as f32, words, medium(13.0), QUIET);
    }
    if let Some(far) = far(ui, &stage) {
        let track = Rect::from_center_size(at + vec2(0.0, 150.0), vec2(168.0, 5.0));
        painter.rect_filled(track, CornerRadius::same(2), white(26));
        painter.rect_filled(track.with_max_x(track.left() + track.width() * far.max(0.03)), CornerRadius::same(2), BLUE);
    }
    let row = Rect::from_min_max(sheet.left_bottom() + vec2(11.0, -47.0), sheet.right_bottom() - vec2(11.0, 11.0));
    let (left, right) = (row.with_max_x(row.center().x - 4.0), row.with_min_x(row.center().x + 4.0));
    match stage {
        Stage::Found | Stage::Quiet | Stage::Trouble(_) => {
            if pill(ui, left, "Later", false) {
                updates.not_now();
                return false;
            }
            if pill(ui, right, if matches!(stage, Stage::Trouble(_)) { "Again" } else { "Update" }, true) {
                updates.get();
            }
        }
        Stage::Getting(_) | Stage::Ready => {
            if pill(ui, row, "Stop", false) {
                updates.stop();
            }
        }
        Stage::Starting => {}
        Stage::Done => {
            if pill(ui, row, "OK", true) {
                updates.seen();
                return false;
            }
        }
    }
    true
}

/// How far the blue has come, while something is on its way.
fn far(ui: &egui::Ui, stage: &Stage) -> Option<f32> {
    let id = Id::unique(("notice", "far"));
    let to = match stage {
        Stage::Getting(percent) => f32::from(*percent) / 100.0,
        Stage::Ready | Stage::Starting => 1.0,
        _ => {
            motion::put(ui.ctx(), id, 0.0);
            return None;
        }
    };
    Some(motion::follow(ui.ctx(), id, to, motion::QUICK))
}

/// On the About page, where the numbers are otherwise. Only for when there's something to say.
pub fn card(ui: &egui::Ui, rect: Rect, updates: &Updates, name: &str) {
    let (version, news) = words(updates);
    let (painter, stage) = (ui.painter(), updates.stage());
    painter.add(RectShape::filled(rect, CornerRadius::same(14), Color32::WHITE).with_texture(tint(ui.ctx()).id(), Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0))));
    if let Some(far) = far(ui, &stage) {
        let part = painter.with_clip_rect(Rect::from_min_size(rect.min, vec2(rect.width() * far, rect.height())).intersect(ui.clip_rect()));
        part.rect_filled(rect, CornerRadius::same(14), BLUE.gamma_multiply(0.26));
    }
    painter.rect_stroke(rect, CornerRadius::same(14), Stroke::new(1.0, white(23)), StrokeKind::Inside);
    let (over, under, says) = match &stage {
        Stage::Getting(percent) => (format!("Getting {version}"), vec![format!("{percent}%")], Some("Stop")),
        Stage::Ready => (format!("Got {version}"), vec!["Waits until it’s free".into()], None),
        Stage::Starting => (format!("Starting {version}"), vec!["One moment".into()], None),
        Stage::Trouble(why) => ("Didn’t update".into(), vec![why.clone()], Some("Again")),
        _ => (format!("{name} {version}"), if news.is_empty() { vec!["A new version".into()] } else { news }, Some("Update")),
    };
    let mut right = rect.right() - 20.0;
    if let Some(says) = says {
        let wide = painter.layout_no_wrap(says.to_owned(), bold(13.0), TEXT).size().x.ceil() + 32.0;
        let place = Rect::from_center_size(pos2(right - wide / 2.0, rect.center().y), vec2(wide, 34.0));
        let pressed = pill(ui, place, says, true);
        right = place.left() - 14.0;
        if pressed && says == "Stop" {
            updates.stop();
        } else if pressed {
            updates.get();
        }
    }
    let lines = under.len().min(3);
    let top = rect.center().y - (22.0 + 18.0 * lines as f32) / 2.0 + 10.0;
    write(painter, pos2(rect.left() + 20.0, top), &over, bold(17.0), right - rect.left() - 20.0, TEXT);
    for (at, line) in under.iter().take(lines).enumerate() {
        write(painter, pos2(rect.left() + 20.0, top + 22.0 + 18.0 * at as f32), line, medium(13.0), right - rect.left() - 20.0, white(176));
    }
}

/// Blue at its top left, running out towards the other corner.
fn tint(ctx: &egui::Context) -> egui::TextureHandle {
    let id = Id::unique(("notice", "tint"));
    if let Some(made) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return made;
    }
    const WIDE: usize = 96;
    const HIGH: usize = 48;
    let dots = (0..WIDE * HIGH).map(|i| {
        let far = ((i % WIDE) as f32 / WIDE as f32).hypot((i / WIDE) as f32 / HIGH as f32 * 0.6);
        PANEL.lerp_to_gamma(BLUE, egui::lerp(0.46..=0.14, motion::ease(far / 1.1)))
    });
    let made = ctx.load_texture("notice", egui::ColorImage::new([WIDE, HIGH], dots.collect()), egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, made.clone()));
    made
}

/// Whether the card has anything to say.
pub fn has_card(updates: &Updates) -> bool {
    updates.release().is_some()
}

/// How it stands with looking for new versions.
fn standing(updates: &Updates) -> String {
    match updates.looked() {
        None if updates.failed() => "Couldn’t reach GitHub. Tries again every hour".into(),
        None => "Looking".into(),
        Some(_) if updates.release().is_some() => "There’s a new one".into(),
        Some(ago) if ago < 3600 => "You have the newest. Checked just now".into(),
        Some(ago) if ago < 48 * 3600 => format!("You have the newest. Checked {} h ago", ago / 3600),
        Some(_) => "Couldn’t reach GitHub for days".into(),
    }
}

/// Both of them on one card: being told about new versions, and having them put in place. `when` says when that happens. True if one was
/// pressed; it has been turned by then.
pub fn switches(ui: &egui::Ui, rect: Rect, updates: &Updates, when: &str) -> bool {
    ui.painter().rect_filled(rect, CornerRadius::same(13), CARD);
    let (above, below) = rect.split_top_bottom_at_y(rect.center().y);
    let told = tell(ui, above.with_min_y(rect.top()), updates);
    let auto = updates.auto();
    let under = match auto {
        true if updates.on() => when.to_owned(),
        true => standing(updates),
        false => "Puts new versions in place for you".into(),
    };
    let pressed = flip(ui, below, "auto", Mark::Again, "Update automatically", &under, auto);
    if pressed {
        updates.turn_auto(!auto);
    }
    told || pressed
}

fn tell(ui: &egui::Ui, rect: Rect, updates: &Updates) -> bool {
    let on = updates.on();
    let under = match on {
        true => standing(updates),
        false if updates.auto() => "Shows a badge when there’s one".into(),
        false => "Asks GitHub once a day when it’s on".into(),
    };
    let pressed = flip(ui, rect, "switch", Mark::Bell, "Tell me about new versions", &under, on);
    if pressed {
        updates.turn(!on);
    }
    pressed
}

/// A row with a switch.
fn flip(ui: &egui::Ui, rect: Rect, id: &'static str, what: Mark, says: &str, under: &str, on: bool) -> bool {
    let answer = ui.interact(rect, Id::unique(("notice", id)), Sense::click());
    answer.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, says));
    let (ctx, painter) = (ui.ctx(), ui.painter());
    let (lit, inner) = (near(ui, &answer), rect.shrink(4.0));
    if lit > 0.0 {
        painter.rect_filled(Rect::from_center_size(inner.center(), inner.size() * vec2(0.94 + 0.06 * lit, 0.84 + 0.16 * lit)), CornerRadius::same(9), white(12).gamma_multiply(lit));
    }
    if answer.has_focus() {
        painter.rect_stroke(inner, CornerRadius::same(9), Stroke::new(1.5, BLUE), StrokeKind::Inside);
    }
    // Where it is on every other row, and in the same colour.
    mark(painter, rect.left_center() + vec2(23.0, 0.0), what, 16.0, QUIET);
    let left = rect.left_center() + vec2(41.0, 0.0);
    write(painter, left - vec2(0.0, 9.5), says, medium(14.0), rect.width() - 100.0, TEXT);
    write(painter, left + vec2(0.0, 9.5), under, medium(12.0), rect.width() - 100.0, QUIET);
    let at = motion::turn(ctx, answer.id.with("on"), on, motion::QUICK);
    let track = Rect::from_center_size(rect.right_center() - vec2(30.0, 0.0), vec2(34.0, 20.0));
    painter.rect_filled(track, CornerRadius::same(10), white(38).lerp_to_gamma(BLUE, at));
    painter.circle_filled(pos2(egui::lerp(track.min.x + 10.0..=track.max.x - 10.0, at), track.center().y), 8.0, Color32::WHITE);
    answer.clicked()
}

/// How high the switches' card is.
pub const SWITCHES: f32 = 104.0;

/// The card that asks how someone wants new versions: how much higher the popup is for it, and how much of that is only apart.
pub const ASK: f32 = 114.0;
const APART: f32 = 8.0;

fn asked() -> Id {
    Id::unique(("notice", "asks"))
}

/// Whenever the popup opens. The card is there until someone has said how they want it, and doesn't come or go in between.
pub fn opened(ctx: &egui::Context, updates: &Updates) {
    ctx.data_mut(|data| data.insert_temp(asked(), updates.asks()));
}

/// Whether it's there.
pub fn asks(ctx: &egui::Context) -> bool {
    ctx.data(|data| data.get_temp(asked())).unwrap_or(false)
}

/// Draws it at the top of the popup, and says what was pressed. `what` is to be kept up to date, `logo` draws the app's own. Windows cuts
/// the popup off at its edge, so it's a card in there, and not one of its own above it as in the other apps.
pub fn ask(ui: &mut egui::Ui, what: &str, logo: impl FnOnce(&Painter, Pos2, f32)) -> Option<Answer> {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ASK), Sense::hover());
    ui.add_space(-ui.spacing().item_spacing.y);
    let rect = rect.with_max_y(rect.bottom() - APART);
    ui.painter().rect_filled(rect, CornerRadius::same(13), CARD);
    let said = asking(ui, rect, what, logo);
    if said.is_some() {
        ui.ctx().data_mut(|data| data.insert_temp(asked(), false));
    }
    said
}

/// Draws the card in here, and says what was pressed.
fn asking(ui: &egui::Ui, rect: Rect, what: &str, logo: impl FnOnce(&Painter, Pos2, f32)) -> Option<Answer> {
    let painter = ui.painter();
    let place = Rect::from_min_size(rect.min + vec2(14.0, 14.0), Vec2::splat(36.0));
    logo(painter, place.center(), place.width());
    painter.rect_stroke(place, CornerRadius::same(9), Stroke::new(1.0, white(24)), StrokeKind::Inside);
    let (left, wide) = (place.right() + 12.0, rect.right() - place.right() - 24.0);
    write(painter, pos2(left, place.center().y - 9.0), &format!("Keep {what} up to date?"), bold(14.0), wide, TEXT);
    write(painter, pos2(left, place.center().y + 10.0), "Asks GitHub once a day", medium(12.0), wide, QUIET);
    let row = Rect::from_min_max(rect.left_bottom() + vec2(11.0, -43.0), rect.right_bottom() - vec2(11.0, 11.0));
    let (mut from, mut said) = (row.left(), None);
    for (share, says, answer) in [(0.43, "Automatically", Answer::Itself), (0.375, "Just tell me", Answer::Tell), (0.195, "No", Answer::No)] {
        let to = from + (row.width() - 14.0) * share;
        if pill(ui, Rect::from_x_y_ranges(from..=to, row.y_range()), says, answer == Answer::Itself) {
            said = Some(answer);
        }
        from = to + 7.0;
    }
    said
}

/// A small blue one, for the end of a row in the sidebar.
pub fn spot(painter: &Painter, at: Pos2, there: f32) {
    if there > 0.0 {
        painter.circle_filled(at, 4.0 * there, BLUE);
    }
}

/// The dot on the icon, at its top right, with a gap around it so that it stands out from whatever is under it.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn dot(picture: &mut Picture) {
    let size = picture.size as f32;
    let (radius, gap) = (size * 0.19, size * 0.065);
    let middle = (size - radius - 0.5, radius + 0.5);
    for (at, dot) in picture.dots.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = ((at % picture.size) as f32 + 0.5, (at / picture.size) as f32 + 0.5);
        let far = (x - middle.0).hypot(y - middle.1);
        // What's left of the icon, and how much of the dot there is, softened over one dot of the screen.
        let (rest, blue) = ((far - radius - gap + 0.5).clamp(0.0, 1.0), (radius - far + 0.5).clamp(0.0, 1.0));
        dot[3] = (f32::from(dot[3]) * rest) as u8;
        if blue > 0.0 {
            dot.copy_from_slice(&[BLUE.r(), BLUE.g(), BLUE.b(), (255.0 * blue) as u8]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dot_is_in_its_corner_with_nothing_right_beside_it() {
        for size in [16, 20, 32, 48] {
            let mut picture = Picture { size, dots: vec![255; size * size * 4] };
            dot(&mut picture);
            let at = |x: f32, y: f32| { let i = ((y * size as f32) as usize * size + (x * size as f32) as usize) * 4; picture.dots[i..i + 4].to_vec() };
            assert_eq!(at(0.8, 0.2), [BLUE.r(), BLUE.g(), BLUE.b(), 255]);
            assert_eq!(at(0.2, 0.8), [255; 4]);
            assert_eq!(at(0.1, 0.1), [255; 4]);
            let edge = (size as f32 * (1.0 - 0.19 * 2.0 - 0.03) - 0.5) / size as f32;
            assert!(at(edge, 0.2)[3] < 200, "{size}: {:?}", at(edge, 0.2));
        }
    }
}
