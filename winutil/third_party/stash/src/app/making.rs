//! A login for a new account, made right where someone signs up: one slim bar under the box, with a password in it that nobody has yet.
//! It's saved before it goes in, so that a page never has a password that isn't in here too.

use super::{
    entry::{people, site_name},
    look::{BLUE, Sign},
    popup::{self, tick},
    settings::{glyph, lit, pushed, ring},
    sheet::{Sheet, enter},
    *,
};
use crate::fill::Order;
use egui::{Id, Painter};
use stash::make;

const HIGH: f32 = 46.0;
/// Where the words start, after the drawing.
const START: f32 = 42.0;

pub struct Making {
    password: Zeroizing<String>,
    turns: u32,
    /// The login, once it's saved.
    id: String,
    /// Its name, if the page had none yet. That's asked for after the password.
    name: Option<String>,
}

impl App {
    pub(super) fn start_making(&mut self, sheet: &mut Sheet) {
        let Some(password) = self.another() else { return };
        sheet.making = Some(Making { password, turns: 0, id: String::new(), name: None });
        platform::settle_at(sheet.seen.fresh.as_ref().map(|fresh| fresh.at));
        self.moved = true;
        self.ctx.request_repaint();
    }

    fn another(&mut self) -> Option<Zeroizing<String>> {
        let set = &self.settings;
        make::password_of(set.make_length, set.make_symbols, set.make_lookalikes).map_err(|why| self.complain(why)).ok()
    }

    /// Whether letters are for looking for a login there is, rather than for this one's name.
    pub(super) fn looks_instead(sheet: &Sheet) -> bool {
        sheet.making.as_ref().is_some_and(|making| making.id.is_empty())
    }

    /// The password is on the page. If nobody had typed a name yet, that's next.
    pub(super) fn made(&mut self, sheet: &mut Sheet, making: Option<Making>) {
        let Some(mut making) = making else { return };
        let nameless = self.logins().iter().any(|login| login.id == making.id && login.username.is_empty());
        if nameless && making.name.is_none() {
            making.name = Some(self.usual_name(sheet.seen.fresh.as_ref().is_none_or(|fresh| fresh.mail || fresh.name.is_empty())));
            self.fresh = true;
        } else {
            sheet.done = Some((making.id.clone(), Instant::now()));
        }
        sheet.making = Some(making);
    }

    /// The one that's used most, where an email address is wanted or where it isn't.
    fn usual_name(&self, mail: bool) -> String {
        self.names(mail).into_iter().next().unwrap_or_default()
    }

    fn names(&self, mail: bool) -> Vec<String> {
        people(self.logins(), None).into_iter().map(|(name, _)| name).filter(|name| !mail || name.contains('@')).collect()
    }

    /// Saves it and puts it in.
    fn use_new(&mut self, sheet: &mut Sheet, making: &mut Making) {
        let (Some(fresh), Some(page)) = (&sheet.seen.fresh, &sheet.seen.page) else { return };
        let Some((first, more)) = fresh.passwords.split_first().filter(|_| page.sealed) else { return };
        let id = match Login::new_id() {
            Ok(id) => id,
            Err(why) => return self.complain(why),
        };
        let mut login = Login { id: id.clone(), title: site_name(&page.host), username: fresh.typed.clone(), url: page.host.clone(), ..Default::default() };
        login.set_password(making.password.clone(), now().as_secs());
        let mut order = Order::default();
        (order.places.window, order.places.process) = (sheet.seen.places.window, sheet.seen.places.process);
        (order.places.password, order.places.again, order.page) = (first.clone(), more.to_vec(), Some(page.clone()));
        order.password.push_str(&making.password);
        let host = page.host.clone();
        let mut kept = false;
        let saved = self.edit(|_, open| {
            if let Some(open) = open {
                open.logins.push(login);
                kept = true;
            }
        });
        if !saved || !kept {
            // It has said why.
            return;
        }
        self.made_for = Some((id.clone(), host, Instant::now()));
        making.id = id;
        self.send(sheet, making, order);
    }

    /// Its name too, on the page as well if there's a box for it.
    fn use_name(&mut self, sheet: &mut Sheet, making: &mut Making) {
        let name = making.name.as_deref().unwrap_or_default().trim().to_owned();
        if name.is_empty() {
            sheet.done = Some((making.id.clone(), Instant::now()));
            return;
        }
        let saved = self.edit(|_, open| {
            if let Some(login) = open.and_then(|open| open.logins.iter_mut().find(|login| login.id == making.id)) {
                login.username.clone_from(&name);
            }
        });
        if !saved {
            return;
        }
        let mut order = Order::default();
        (order.places.window, order.places.process, order.page) = (sheet.seen.places.window, sheet.seen.places.process, sheet.seen.page.clone());
        order.places.user = sheet.seen.fresh.as_ref().map(|fresh| fresh.name.clone()).unwrap_or_default();
        order.user = name;
        if order.places.user.is_empty() {
            sheet.done = Some((making.id.clone(), Instant::now()));
        } else {
            self.send(sheet, making, order);
        }
    }

    fn send(&mut self, sheet: &mut Sheet, making: &Making, order: Order) {
        self.note = None;
        let (send, receive) = mpsc::channel();
        let ctx = self.ctx.clone();
        platform::fill(order, move |how| {
            let _ = send.send(how);
            ctx.request_repaint();
        });
        (sheet.work, sheet.asks) = (Some(receive), Some(making.id.clone()));
    }

    /// Gives where it ends.
    pub(super) fn new_bar(&mut self, ui: &mut egui::Ui, whole: Rect, sheet: &mut Sheet) -> f32 {
        let rect = Rect::from_min_size(whole.min, vec2(whole.width(), HIGH));
        let Some(mut making) = sheet.making.take() else { return rect.max.y };
        let step = (making.name.is_some(), sheet.done.is_some());
        ui.set_opacity(look::arrive(ui.ctx(), "bar", step));
        if sheet.done.is_some() {
            self.bar_saved(ui, rect, sheet);
        } else if making.name.is_some() {
            self.bar_name(ui, rect, sheet, &mut making);
        } else {
            self.bar_password(ui, rect, sheet, &mut making);
        }
        ui.set_opacity(1.0);
        sheet.making = Some(making);
        rect.max.y
    }

    fn bar_password(&mut self, ui: &mut egui::Ui, rect: Rect, sheet: &mut Sheet, making: &mut Making) {
        let busy = sheet.work.is_some();
        star(ui.painter(), Rect::from_center_size(rect.left_center() + vec2(23.0, 0.0), Vec2::splat(17.0)));
        let (pressed, end) = use_button(ui, rect, "Use", busy);
        let turn = motion::follow(ui.ctx(), Id::unique("another here"), making.turns as f32, 0.45);
        if look::sign_button(ui, pos2(end - 18.0, rect.center().y), 26.0, "another here", Sign::Again, "Make another", false, turn)
            && !busy
            && let Some(password) = self.another()
        {
            making.password = password;
            making.turns += 1;
        }
        let words = Rect::from_min_max(pos2(rect.min.x + START, rect.min.y), pos2(end - 36.0, rect.max.y));
        // All of it, if that can still be read.
        let text = [13.5, 13.0, 12.5, 12.0, 11.5].map(|size| look::typed_at(&making.password, size)).into_iter().map(|job| ui.painter().layout_job(job));
        let mut text = text.peekable();
        let galley = loop {
            let Some(one) = text.next() else { return };
            if one.size().x <= words.width() || text.peek().is_none() {
                break one;
            }
        };
        let long = galley.size().x > words.width();
        ui.painter().with_clip_rect(words.intersect(ui.clip_rect())).galley(pos2(words.min.x, words.center().y - galley.size().y / 2.0), galley, look().text);
        if long {
            look::fade(ui.painter(), words.with_min_x(words.max.x - 24.0), look().panel);
        }
        if (pressed || enter(ui)) && !busy {
            self.use_new(sheet, making);
        }
    }

    fn bar_name(&mut self, ui: &mut egui::Ui, rect: Rect, sheet: &mut Sheet, making: &mut Making) {
        let busy = sheet.work.is_some();
        let (mail, on_page) = sheet.seen.fresh.as_ref().map_or((true, false), |fresh| (fresh.mail || fresh.name.is_empty(), !fresh.name.is_empty()));
        glyph(ui.painter(), if mail { Glyph::Mail } else { Glyph::Person }, Rect::from_center_size(rect.left_center() + vec2(23.0, 0.0), Vec2::splat(16.0)), AMBER);
        let (pressed, end) = use_button(ui, rect, if on_page { "Use" } else { "Save" }, busy);
        let Some(name) = &mut making.name else { return };
        let names = self.names(mail);
        let id = Id::unique("name for the new one");
        let mut end = end - 8.0;
        if names.len() > 1 {
            let at = names.iter().position(|one| one == name);
            let key = |key| ui.input_mut(|i| i.consume_key(Modifiers::NONE, key));
            let down = look::sign_button(ui, pos2(end - 10.0, rect.center().y), 26.0, "another name", Sign::UpDown, "Another one", false, 0.0) || key(Key::ArrowDown);
            let next = if down { Some(at.map_or(0, |at| (at + 1) % names.len())) } else { key(Key::ArrowUp).then(|| at.map_or(0, |at| (at + names.len() - 1) % names.len())) };
            if let Some(next) = next.filter(|_| !busy) {
                name.clone_from(&names[next]);
                self.fresh = true;
            }
            end -= 28.0;
        }
        let spot = Rect::from_min_max(pos2(rect.min.x + START, rect.min.y + 8.0), pos2(end, rect.max.y - 8.0));
        let hint = if mail { "Your email" } else { "Your username" };
        let edit = egui::TextEdit::singleline(name).id(id).font(bold(13.5)).frame(egui::Frame::NONE).desired_width(spot.width()).interactive(!busy).hint_text(RichText::new(hint).font(medium(13.5)).color(look().quiet)).align(Align2::LEFT_CENTER);
        // Marked text is as bright as any, as here it's all there is.
        let was = std::mem::replace(&mut ui.visuals_mut().selection, egui::style::Selection { bg_fill: BLUE.gamma_multiply(0.45), stroke: Stroke::new(1.0, look().text) });
        ui.put(spot, edit);
        ui.visuals_mut().selection = was;
        if std::mem::take(&mut self.fresh) || ui.memory(|m| m.focused().is_none()) && !busy {
            ui.memory_mut(|m| m.request_focus(id));
            // All of it is marked, so that typing puts another in its place.
            let mut state = egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
            let last = egui::text::CCursor::new(name.chars().count());
            state.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), last)));
            egui::TextEdit::store_state(ui.ctx(), id, state);
            ui.ctx().request_repaint();
        }
        look::cursor_inside(ui.ctx(), id, name);
        if (pressed || enter(ui)) && !busy {
            self.use_name(sheet, making);
        }
    }

    fn bar_saved(&mut self, ui: &mut egui::Ui, rect: Rect, sheet: &Sheet) {
        let host = sheet.page().unwrap_or_default();
        let name = site_name(host);
        let picture = icons::find("", host).and_then(|icon| self.picture(ui.ctx(), icon));
        look::big_logo(ui.painter(), Rect::from_center_size(rect.left_center() + vec2(23.0, 0.0), Vec2::splat(20.0)), picture.as_ref(), &name);
        let on = motion::follow(ui.ctx(), Id::unique("saved here"), 1.0, motion::SMOOTH);
        let start = ui.painter().text(rect.right_center() - vec2(16.0, 0.0), Align2::RIGHT_CENTER, "Saved", bold(13.0), popup::COPIED).min.x;
        tick(ui.painter(), Rect::from_center_size(pos2(start - 12.0, rect.center().y), Vec2::splat(15.0)), on);
        line(ui.painter(), pos2(rect.min.x + START, rect.center().y - 8.5), start - 32.0 - rect.min.x - START, &name, bold(14.0), look().text);
    }
}

/// The blue button at the end of the bar. Whether it was pressed, and where it starts.
fn use_button(ui: &egui::Ui, rect: Rect, name: &str, busy: bool) -> (bool, f32) {
    let text = ui.painter().layout_no_wrap(name.to_owned(), bold(12.5), Color32::WHITE);
    let spot = Rect::from_min_max(pos2(rect.max.x - 9.0 - text.size().x - 24.0, rect.center().y - 14.0), pos2(rect.max.x - 9.0, rect.center().y + 14.0));
    let answer = ui.interact(spot, Id::unique("use it here"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    answer.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    let (near, down) = (lit(ui, &answer), pushed(ui, &answer));
    let fill = if busy { BLUE.lerp_to_gamma(look().panel, 0.35) } else { BLUE.lerp_to_gamma(Color32::WHITE, 0.10 * near) };
    ui.painter().rect_filled(spot.shrink(1.2 * down), CornerRadius::same(9), fill);
    ring(ui, spot.shrink(2.0), 7, &answer, Color32::WHITE);
    ui.painter().galley(spot.center() - text.size() / 2.0, text, Color32::WHITE);
    (answer.clicked(), spot.min.x)
}

/// A star with four points, for something new.
fn star(painter: &Painter, spot: Rect) {
    let (middle, far) = (spot.center(), spot.width() / 2.0);
    // From each tip in to the waist and out to the next, with the tips and the waist rounded.
    let quarter = [(1.0, 0.0), (0.96, 0.07), (0.62, 0.19), (0.44, 0.27), (0.33, 0.33), (0.27, 0.44), (0.19, 0.62), (0.07, 0.96)];
    let points = (0..4)
        .flat_map(|turn| {
            quarter.map(|(x, y): (f32, f32)| {
                let (x, y) = [(x, y), (-y, x), (-x, -y), (y, -x)][turn];
                middle + vec2(x, y) * far
            })
        })
        .collect::<Vec<_>>();
    painter.add(egui::Shape::closed_line(points, Stroke::new(1.5, AMBER)));
}

#[cfg(test)]
#[path = "making_tests.rs"]
mod tests;
