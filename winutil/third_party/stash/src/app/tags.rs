//! Groups as coloured tags: shown on a login, and picked while changing one.

use super::{
    look::{Sign, sign},
    settings::{card, ring, tone},
    *,
};
use egui::{Id, Painter, Pos2};

const TALL: f32 = 30.0;
const GAP: f32 = 7.0;
/// With more groups than this, only so many are out at first.
const PLENTY: usize = 10;
const OUT: usize = 7;
/// How many groups are offered while one's being typed.
const OFFERED: usize = 4;

/// Which groups a login is in, while that's being changed.
pub struct Picker {
    /// The ones it's in first, then the ones with the most in them. Worked out once, so that nothing jumps when it's ticked.
    order: Vec<usize>,
    /// How many of them are there before asking for more.
    out: usize,
    more: bool,
    typing: Option<Typing>,
    /// Groups made here. They're only kept if the login is.
    pub made: Vec<Group>,
}

struct Typing {
    text: String,
    at: usize,
    fresh: bool,
}

enum Offer {
    Join(usize),
    Make(String),
}

impl Picker {
    pub fn new(groups: &[Group], on: &BTreeSet<usize>) -> Self {
        let mut order: Vec<usize> = (0..groups.len()).collect();
        order.sort_by_key(|i| (!on.contains(i), std::cmp::Reverse(groups[*i].members.len()), groups[*i].name.to_lowercase()));
        Self { order, out: on.len().max(OUT), more: false, typing: None, made: Vec::new() }
    }

    /// A group was put back at `at`, so the ones from there on moved along.
    pub fn shift(&mut self, at: usize) {
        for i in &mut self.order {
            *i += usize::from(*i >= at);
        }
        self.order.push(at);
    }

    /// Puts the box for typing away. False if it wasn't there.
    pub fn close(&mut self) -> bool {
        self.typing.take().is_some()
    }

    fn offers(&self, text: &str, all: &[(String, Color32)], on: &BTreeSet<usize>) -> Vec<Offer> {
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let small = text.to_lowercase();
        if small.is_empty() {
            return Vec::new();
        }
        let mut found: Vec<usize> = self.order.iter().copied().filter(|i| !on.contains(i) && all[*i].0.to_lowercase().contains(&small)).collect();
        found.sort_by_key(|i| !all[*i].0.to_lowercase().starts_with(&small));
        found.truncate(OFFERED);
        let new = !all.iter().any(|(name, _)| name.trim().to_lowercase() == small);
        found.into_iter().map(Offer::Join).chain(new.then_some(Offer::Make(text))).collect()
    }

    /// The card with all of it. Ticking changes `on`.
    pub fn show(&mut self, ui: &mut egui::Ui, groups: &[Group], on: &mut BTreeSet<usize>) {
        let mut all: Vec<(String, Color32)> = groups.iter().chain(&self.made).map(|g| (g.name.clone(), tone(g.rgb()))).collect();
        let (mut chosen, mut entered) = (None, false);
        let id = Id::unique("new tag");
        let mut offers = self.typing.as_ref().map_or_else(Vec::new, |typing| self.offers(&typing.text, &all, on));
        // Before the box sees them.
        if let Some(typing) = &mut self.typing
            && ui.ctx().memory(|m| m.has_focus(id))
        {
            let pressed = |key| ui.input_mut(|i| i.consume_key(Modifiers::NONE, key));
            let last = offers.len().saturating_sub(1);
            if pressed(Key::ArrowDown) {
                typing.at = (typing.at + 1).min(last);
            }
            if pressed(Key::ArrowUp) {
                typing.at = typing.at.saturating_sub(1);
            }
            typing.at = typing.at.min(last);
            entered = pressed(Key::Enter);
        }
        let before = self.typing.as_ref().map(|typing| typing.text.clone());
        card(ui, |ui| {
            let open = motion::turn(ui.ctx(), Id::unique("tag box"), self.typing.is_some(), motion::QUICK);
            self.chips(ui, &all, on, open);
            if let Some(typing) = &mut self.typing {
                let full = if offers.is_empty() { 0.0 } else { offers.len() as f32 * 34.0 + 10.0 };
                let tall = motion::follow(ui.ctx(), Id::unique("offers"), full, motion::QUICK);
                let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), tall), Sense::hover());
                if !offers.is_empty() {
                    let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(rect).id_salt("offers"));
                    inside.set_clip_rect(rect.intersect(ui.clip_rect()));
                    settings::hair(inside.painter(), rect.min.x + 14.0, rect.max.x, rect.min.y);
                    for (i, offer) in offers.iter().enumerate() {
                        let line = Rect::from_min_size(rect.min + vec2(5.0, 5.0 + 34.0 * i as f32), vec2(rect.width() - 10.0, 34.0));
                        let (text, colour) = match offer {
                            Offer::Join(at) => (all[*at].0.clone(), all[*at].1),
                            Offer::Make(name) => (format!("Make “{name}” a new group"), Color32::from_white_alpha(70)),
                        };
                        if offer_line(&inside, line, i, &text, colour, &mut typing.at) {
                            chosen = Some(i);
                        }
                    }
                }
            } else {
                motion::put(ui.ctx(), Id::unique("offers"), 0.0);
            }
        });
        if entered && let Some(typing) = &self.typing {
            // Letters may have come together with it, and then it's about those.
            if before.as_ref() != Some(&typing.text) {
                offers = self.offers(&typing.text, &all, on);
            }
            if offers.is_empty() {
                self.typing = None;
            } else {
                chosen = Some(typing.at);
            }
        }
        let Some(offer) = chosen.and_then(|at| offers.into_iter().nth(at)) else { return };
        match offer {
            Offer::Join(at) => drop(on.insert(at)),
            Offer::Make(name) => {
                // The first colour nobody has yet, or else the one that's been used least.
                let many = |c: usize| groups.iter().chain(&self.made).filter(|g| g.colour % groups::COLOURS.len() == c).count();
                let colour = (0..groups::COLOURS.len()).min_by_key(|c| many(*c)).unwrap_or(0);
                let at = all.len();
                self.made.push(Group { name: name.chars().take(24).collect(), colour, ..Default::default() });
                all.push((name, Color32::WHITE));
                self.order.push(at);
                on.insert(at);
            }
        }
        // Ready for another one.
        self.typing = Some(Typing { text: String::new(), at: 0, fresh: true });
    }

    /// Everything that can be ticked, and the way to the rest.
    fn chips(&mut self, ui: &mut egui::Ui, all: &[(String, Color32)], on: &mut BTreeSet<usize>, open: f32) {
        let few = all.len() <= PLENTY || self.more;
        let shown: Vec<usize> = self.order.iter().enumerate().filter(|(place, i)| few || *place < self.out || on.contains(i)).map(|(_, i)| *i).collect();
        let hidden = all.len() - shown.len();
        let texts: Vec<_> = shown.iter().map(|i| ui.painter().layout_no_wrap(all[*i].0.clone(), bold(12.5), Color32::PLACEHOLDER)).collect();
        let rest = if hidden > 0 { format!("{hidden} more") } else { "Fewer".to_owned() };
        let rest = (all.len() > PLENTY).then(|| ui.painter().layout_no_wrap(rest, medium(12.5), Color32::PLACEHOLDER));
        let mut wide: Vec<f32> = texts.iter().map(|text| (text.size().x + 43.0).round()).collect();
        wide.extend(rest.iter().map(|text| (text.size().x + 24.0).round()));
        let hint = self.order.is_empty();
        wide.push(TALL + (118.0 - TALL) * open);

        let room = ui.available_width() - 28.0;
        let (mut x, mut y) = (0.0, 0.0);
        let places: Vec<Rect> = wide.iter().map(|w| {
            if x > 0.0 && x + w > room {
                (x, y) = (0.0, y + TALL + GAP);
            }
            let spot = Rect::from_min_size(pos2(x, y), vec2(w.min(room), TALL));
            x += w + GAP;
            spot
        }).collect();
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0 + y + TALL + 13.0), Sense::hover());
        ui.painter().text(rect.min + vec2(14.0, 18.0), Align2::LEFT_CENTER, "Groups", medium(13.0), look().quiet);
        let start = rect.min + vec2(14.0, 34.0);
        for ((i, text), place) in shown.iter().zip(texts).zip(&places) {
            let spot = place.translate(start.to_vec2());
            let (name, colour) = &all[*i];
            let answer = ui.interact(spot, Id::unique(("tag", *i)), Sense::click());
            answer.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on.contains(i), name));
            paint(ui, spot, text, *colour, on.contains(i), &answer);
            if answer.clicked() && !on.remove(i) {
                on.insert(*i);
            }
        }
        if let Some(text) = rest {
            let spot = places[shown.len()].translate(start.to_vec2());
            let answer = ui.interact(spot, Id::unique("more tags"), Sense::click());
            answer.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, if hidden > 0 { "More groups" } else { "Fewer groups" }));
            let over = motion::turn(ui.ctx(), answer.id, answer.hovered() || answer.has_focus(), motion::QUICK);
            ring(ui, spot, 15, &answer, look().text);
            ui.painter().galley(spot.center() - text.size() / 2.0, text, look().quiet.lerp_to_gamma(look().text, over));
            if answer.clicked() {
                self.more = !self.more;
            }
        }
        let spot = places[places.len() - 1].translate(start.to_vec2());
        self.plus(ui, spot, open, hint);
        ui.advance_cursor_after_rect(rect);
    }

    /// The last tag: a plus, which becomes a box to type in.
    fn plus(&mut self, ui: &mut egui::Ui, spot: Rect, open: f32, first: bool) {
        let painter = ui.painter().clone();
        let Some(typing) = &mut self.typing else {
            let answer = ui.interact(spot, Id::unique("add tag"), Sense::click());
            answer.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Another group"));
            let over = motion::turn(ui.ctx(), answer.id, answer.hovered() || answer.has_focus(), motion::QUICK);
            painter.rect_filled(spot, 15.0, Color32::from_white_alpha(15 + (over * 14.0) as u8));
            ring(ui, spot, 15, &answer, look().text);
            let middle = pos2(spot.min.x + 15.0, spot.center().y);
            sign(&painter, Sign::Plus, Rect::from_center_size(middle, Vec2::splat(14.0)), look().quiet.lerp_to_gamma(look().text, over), 0.0);
            if first && open == 0.0 {
                painter.text(pos2(spot.max.x + 9.0, spot.center().y), Align2::LEFT_CENTER, "Make your first group", medium(13.0), look().quiet.gamma_multiply(0.8));
            }
            if answer.clicked() {
                self.typing = Some(Typing { text: String::new(), at: 0, fresh: true });
                ui.ctx().request_repaint();
            }
            return;
        };
        painter.rect(spot, 15.0, Color32::from_white_alpha(10), Stroke::new(1.0, Color32::from_white_alpha(46)), egui::StrokeKind::Inside);
        let before = typing.text.len();
        let answer = ui.put(
            Rect::from_min_max(spot.min + vec2(13.0, 1.0), spot.max - vec2(10.0, 1.0)),
            egui::TextEdit::singleline(&mut typing.text)
                .id(Id::unique("new tag"))
                .frame(egui::Frame::NONE)
                .font(medium(13.0))
                .char_limit(24)
                .hint_text(RichText::new("Name").font(medium(13.0)).color(look().quiet.gamma_multiply(0.7)))
                .align(Align2::LEFT_CENTER),
        );
        look::cursor_inside(ui.ctx(), answer.id, &typing.text);
        if typing.text.len() != before {
            typing.at = 0;
        }
        if std::mem::take(&mut typing.fresh) {
            answer.request_focus();
        } else if answer.lost_focus() && typing.text.trim().is_empty() {
            self.typing = None;
        }
    }
}

fn offer_line(ui: &egui::Ui, line: Rect, i: usize, text: &str, colour: Color32, at: &mut usize) -> bool {
    let answer = ui.interact(line, Id::unique(("offer", i)), Sense::click());
    answer.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, text));
    if answer.hovered() && ui.input(|i| i.pointer.delta() != Vec2::ZERO) {
        *at = i;
    }
    let lit = *at == i;
    if lit {
        ui.painter().rect_filled(line.shrink2(vec2(0.0, 1.0)), CornerRadius::same(8), Color32::from_white_alpha(20));
        ui.painter().text(pos2(line.max.x - 10.0, line.center().y), Align2::RIGHT_CENTER, "Enter", medium(12.0), look().quiet);
    }
    ui.painter().circle_filled(pos2(line.min.x + 14.0, line.center().y), 4.0, colour);
    super::line(ui.painter(), pos2(line.min.x + 27.0, line.center().y - 8.5), line.width() - 84.0, text, medium(13.5), look().text);
    answer.clicked()
}

/// One that can be ticked. Its dot makes way for a tick, and it fills with its colour.
fn paint(ui: &egui::Ui, spot: Rect, text: std::sync::Arc<egui::Galley>, colour: Color32, on: bool, answer: &egui::Response) {
    let on = motion::turn(ui.ctx(), answer.id.with("on"), on, 0.18);
    let over = motion::turn(ui.ctx(), answer.id.with("over"), answer.hovered() || answer.has_focus(), motion::QUICK);
    let down = motion::turn(ui.ctx(), answer.id.with("down"), answer.is_pointer_button_down_on(), 0.08);
    let painter = ui.painter();
    let spot = spot.shrink(down);
    let plain = settings::surface_color().lerp_to_gamma(Color32::WHITE, 0.055 + 0.05 * over);
    painter.rect_filled(spot, 15.0, plain.lerp_to_gamma(settings::surface_color().lerp_to_gamma(colour, 0.24 + 0.06 * over), on));
    if on > 0.0 {
        painter.rect_stroke(spot, 15.0, Stroke::new(1.0, colour.gamma_multiply(0.55 * on)), egui::StrokeKind::Inside);
    }
    ring(ui, spot, 15, answer, look().text);
    let left = pos2(spot.min.x + 18.0, spot.center().y);
    painter.circle_filled(left, 4.0 * (1.0 - on), colour);
    if on > 0.0 {
        let tick = Rect::from_center_size(left - vec2(7.0 * (1.0 - on), 0.0), Vec2::splat(12.0));
        settings::glyph(painter, Glyph::Tick, tick, Color32::WHITE.gamma_multiply(on));
    }
    painter.galley(pos2(spot.min.x + 30.0, spot.center().y - text.size().y / 2.0), text, look().quiet.lerp_to_gamma(look().text, on.max(over * 0.7)));
}

/// Every group, to put one login in or take it out. Gives the one that was pressed.
pub fn choose(ui: &mut egui::Ui, groups: &[(String, Color32, bool)]) -> Option<usize> {
    let texts: Vec<_> = groups.iter().map(|(name, ..)| ui.painter().layout_no_wrap(name.clone(), bold(12.5), Color32::PLACEHOLDER)).collect();
    let room = ui.available_width() - 16.0;
    let (mut x, mut y) = (0.0, 0.0);
    let places: Vec<Rect> = texts.iter().map(|text| {
        let wide = (text.size().x + 43.0).min(room);
        if x > 0.0 && x + wide > room {
            (x, y) = (0.0, y + 36.0);
        }
        let place = Rect::from_min_size(pos2(x, y), vec2(wide, 30.0));
        x += wide + 6.0;
        place
    }).collect();
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), y + 40.0), Sense::hover());
    let mut picked = None;
    for (i, ((text, (name, colour, on)), place)) in texts.into_iter().zip(groups).zip(places).enumerate() {
        let spot = place.translate(rect.min.to_vec2() + vec2(8.0, 4.0));
        let answer = ui.interact(spot, Id::unique(("group to choose", i)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        answer.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, *on, name));
        paint(ui, spot, text, *colour, *on, &answer);
        if answer.clicked() {
            picked = Some(i);
        }
    }
    picked
}

/// The groups a login is in, only to be seen.
pub fn shown(ui: &mut egui::Ui, groups: &[(String, Color32)]) {
    let texts: Vec<_> = groups.iter().map(|(name, _)| ui.painter().layout_no_wrap(name.clone(), bold(12.0), Color32::from_gray(245))).collect();
    let room = ui.available_width() - 28.0;
    let (mut x, mut y) = (0.0, 0.0);
    let places: Vec<Pos2> = texts.iter().map(|text| {
        let wide = text.size().x + 33.0;
        if x > 0.0 && x + wide > room {
            (x, y) = (0.0, y + 30.0);
        }
        let place = pos2(x, y);
        x += wide + 6.0;
        place
    }).collect();
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 70.0 + y), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(13), settings::surface_color());
    ui.painter().text(rect.min + vec2(14.0, 19.0), Align2::LEFT_CENTER, "Groups", medium(12.5), look().quiet);
    for ((text, (_, colour)), place) in texts.into_iter().zip(groups).zip(places) {
        let spot = Rect::from_min_size(rect.min + vec2(13.0, 34.0) + place.to_vec2(), vec2(text.size().x + 33.0, 24.0));
        still(ui.painter(), spot, text, *colour);
    }
}

fn still(painter: &Painter, spot: Rect, text: std::sync::Arc<egui::Galley>, colour: Color32) {
    painter.rect_filled(spot, 12.0, settings::surface_color().lerp_to_gamma(colour, 0.22));
    painter.circle_filled(pos2(spot.min.x + 13.0, spot.center().y), 3.5, colour);
    painter.galley(pos2(spot.min.x + 22.0, spot.center().y - text.size().y / 2.0), text, Color32::WHITE);
}
