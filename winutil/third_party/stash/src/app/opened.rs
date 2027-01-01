//! One login or code opened in the popup: whose it is on a card in its colour, and under it all there is to copy.

use super::{
    browse::{Part, SAID},
    look::{BLUE, Sign, sign_button},
    popup::{ROUND, SIDE, coloured, digits, due, ring},
    settings::surface_color,
    tiles::over,
    *,
};
use egui::{Id, Pos2, Response};

const TOP: f32 = 40.0;
const HERO: f32 = 124.0;
/// The same when there isn't much room on the screen.
const LOW: f32 = 60.0;
const FIELD: f32 = 58.0;
const LINE: f32 = 50.0;
const GAP: f32 = 8.0;
const PAD: f32 = 14.0;
/// What the button at the end of a field takes up, and the eye beside it.
const BUTTON: f32 = 32.0;
const ENDS: f32 = 54.0;
const EYE: f32 = 34.0;

/// One part of a card that can be pressed as a whole.
fn part(ui: &egui::Ui, rect: Rect, said: &str, corners: CornerRadius) -> (Response, f32) {
    let answer = ui.interact(rect, Id::unique(("opened", said)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    answer.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, said));
    let lit = over(ui, &answer);
    ui.painter().rect_filled(rect, corners, Color32::from_white_alpha((lit * 9.0) as u8));
    (answer, lit)
}

/// Which corners of a card belong to one of its parts.
fn corners(at: usize, many: usize) -> CornerRadius {
    let (top, bottom) = (if at == 0 { ROUND } else { 0 }, if at + 1 == many { ROUND } else { 0 });
    CornerRadius { nw: top, ne: top, sw: bottom, se: bottom }
}

fn rule(ui: &egui::Ui, rect: Rect) {
    ui.painter().rect_filled(Rect::from_min_size(rect.min + vec2(PAD, 0.0), vec2(rect.width() - PAD, 1.0)), CornerRadius::ZERO, Color32::from_rgb(0x2D, 0x31, 0x34));
}

impl App {
    /// The button that copies a field. It's blue on the one that's wanted most, and turns into a tick.
    fn copy_button(&self, ui: &egui::Ui, rect: Rect, id: &str, main: bool, lit: f32, answer: &Response, done: bool) {
        let spot = Rect::from_center_size(pos2(rect.max.x - 10.0 - BUTTON / 2.0, rect.min.y + FIELD / 2.0), Vec2::splat(BUTTON));
        let on = motion::turn(ui.ctx(), Id::unique(("opened copied", id)), done, motion::SMOOTH);
        let plain = surface_color().lerp_to_gamma(Color32::WHITE, 0.07 + 0.05 * lit);
        let fill = if main { BLUE.lerp_to_gamma(Color32::WHITE, 0.10 * lit).lerp_to_gamma(plain, on) } else { plain };
        let down = motion::turn(ui.ctx(), answer.id.with("down"), answer.is_pointer_button_down_on(), 0.08);
        ui.painter().rect_filled(spot.shrink(down * 1.2), CornerRadius::same(9), fill);
        settings::ring(ui, spot, 9, answer, look().text);
        look::copy_mark(ui.ctx(), ui.painter(), spot.center(), id, done);
    }

    pub fn login_page(&mut self, ui: &mut egui::Ui, row: &Row) {
        let ctx = ui.ctx().clone();
        let sheet = ui.cursor().min - Vec2::splat(MARGIN);
        let (left, wide) = (sheet.x + SIDE, WIDTH - 2.0 * SIDE);
        // Opened with a key, so the keys go on from its first line.
        let first = std::mem::take(&mut self.fresh) && self.by_key;
        self.by_key = false;
        if first || ctx.data(|d| d.get_temp::<u32>(Id::unique("opened visit"))) != Some(self.visit) {
            ctx.data_mut(|d| d.insert_temp(Id::unique("opened visit"), self.visit));
            self.browse.copied = None;
        }
        if let Some((_, when)) = self.browse.copied {
            match SAID.checked_sub(when.elapsed()) {
                Some(left) => ctx.request_repaint_after(left),
                None => self.browse.copied = None,
            }
        }

        let back = sign_button(ui, pos2(left + 11.0, sheet.y + 21.0), 28.0, "back", Sign::Back, &format!("Back from {}", row.name), false, 0.0);
        if back || ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowLeft)) {
            self.back();
            return;
        }
        if sign_button(ui, pos2(left + wide - 13.0, sheet.y + 21.0), 28.0, "edit", Sign::Pencil, "Edit", false, 0.0) {
            self.open_settings(if row.login.is_some() { Section::Passwords } else { Section::Codes });
            if matches!(self.page, Page::Settings) {
                self.edit_row(row);
            }
            return;
        }

        let password = self.password(row).cloned();
        let account = row.code.and_then(|at| self.account(at)).cloned();
        let site = self.its_login(row).and_then(|login| stash::site::page(&login.url));
        let groups: Option<Vec<(String, Color32)>> = (!self.contents.groups.is_empty()).then(|| self.contents.groups.iter().filter(|g| g.has(row)).map(|g| (g.name.clone(), settings::tone(g.rgb()))).collect());
        let room = wide - PAD - ENDS - EYE;
        // Written out it can take more than one line.
        let open = motion::turn(&ctx, Id::unique("opened password"), self.peek && password.is_some(), motion::SMOOTH);
        let more = password.as_ref().map_or(0.0, |p| (look::letters_tall(ui.painter(), p, room) - 21.0).max(0.0) * open);
        let more = motion::near(&ctx, more);
        let fields = usize::from(!row.user.is_empty()) + usize::from(password.is_some()) + usize::from(account.is_some());
        let lines = usize::from(site.is_some()) + usize::from(groups.is_some());
        let beside = |hero: f32| TOP + hero + if fields > 0 { GAP + fields as f32 * FIELD + more } else { 0.0 } + if lines > 0 { GAP + lines as f32 * LINE } else { 0.0 } + SIDE;
        let free = self.free.map_or(f32::INFINITY, |free| free as f32 / ctx.pixels_per_point() - 40.0);
        let hero = if beside(HERO) > free { LOW } else { HERO };
        let bottom = sheet.y + beside(hero);
        ui.allocate_rect(Rect::from_min_max(sheet + Vec2::splat(MARGIN), pos2(sheet.x + WIDTH - MARGIN, bottom - MARGIN)), Sense::hover());

        // It comes up a little.
        let here = look::arrive(&ctx, "opened", self.visit);
        let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(pos2(left, sheet.y + TOP), pos2(left + wide, bottom))));
        inside.set_opacity(here);
        let ui = &mut inside;
        let mut y = sheet.y + TOP + motion::near(&ctx, 6.0 * (1.0 - here));
        let mut take = |tall: f32| {
            let rect = Rect::from_min_size(pos2(left, y), vec2(wide, tall));
            y += tall;
            rect
        };

        let card = take(hero);
        let colour = self.logo_colour(row);
        coloured(ui.painter(), card, colour, 0.40, Color32::from_rgb(0x25, 0x28, 0x2B));
        let picture = row.icon.and_then(|icon| self.picture(&ctx, icon));
        if hero == HERO {
            look::big_logo(ui.painter(), Rect::from_center_size(pos2(card.center().x, card.min.y + 48.0), Vec2::splat(46.0)), picture.as_ref(), &row.name);
            let name = cut(ui.painter(), wide - 2.0 * PAD, &row.name, bold(17.0), look().text);
            ui.painter().galley(pos2(card.center().x - name.size().x / 2.0, card.min.y + 90.0 - name.size().y / 2.0), name, look().text);
        } else {
            look::big_logo(ui.painter(), Rect::from_center_size(card.left_center() + vec2(31.0, 0.0), Vec2::splat(32.0)), picture.as_ref(), &row.name);
            line(ui.painter(), card.left_center() + vec2(60.0, -10.0), wide - 74.0, &row.name, bold(16.0), look().text);
        }

        if fields > 0 {
            take(GAP);
        }
        let whole = Rect::from_min_size(pos2(left, card.max.y + GAP), vec2(wide, fields as f32 * FIELD + more));
        if fields > 0 {
            ui.painter().rect_filled(whole, CornerRadius::same(ROUND), surface_color());
        }
        let label = |ui: &egui::Ui, rect: Rect, text: &str| {
            ui.painter().text(rect.min + vec2(PAD, 19.0), Align2::LEFT_CENTER, text, medium(12.0), look().quiet);
        };
        let value = |rect: Rect| -> Pos2 { rect.min + vec2(PAD, 38.0) };
        let mut focus = None;
        let mut copy = None;
        let mut at = 0;
        if !row.user.is_empty() {
            let rect = take(FIELD);
            let (answer, lit) = part(ui, rect, "Copy username", corners(at, fields));
            label(ui, rect, "Username");
            let room = wide - PAD - ENDS;
            let shown = self.shortened(&row.user);
            // A little smaller rather than cut off.
            let font = [14.0, 13.0, 12.0].map(bold).into_iter().find(|font| ui.painter().layout_no_wrap(shown.to_owned(), font.clone(), look().text).size().x <= room).unwrap_or(bold(12.0));
            let shown = cut_middle(ui.painter(), room, shown, font.clone());
            ui.painter().text(value(rect), Align2::LEFT_CENTER, shown, font, look().text);
            self.copy_button(ui, rect, "username", false, lit, &answer, self.was_copied(Part::User));
            if answer.clicked() {
                copy = Some(Part::User);
            }
            focus.get_or_insert(answer.id);
            at += 1;
        }
        if let Some(password) = &password {
            let rect = take(FIELD + more);
            if at > 0 {
                rule(ui, rect);
            }
            let (answer, lit) = part(ui, rect, "Copy password", corners(at, fields));
            label(ui, rect, "Password");
            if open < 1.0 {
                tiles::dots(ui.painter(), value(rect), (1.0 - 2.0 * open).max(0.0));
            }
            if open > 0.5 && self.peek {
                let mut painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
                painter.multiply_opacity(2.0 * open - 1.0);
                look::letters(&painter, value(rect) - vec2(0.0, 10.5), room, password);
            }
            if look::eye(ui, pos2(rect.max.x - ENDS - 13.0, rect.min.y + FIELD / 2.0), "opened peek", self.peek) {
                self.peek = !self.peek;
            } else if answer.clicked() {
                copy = Some(Part::Password);
            }
            self.copy_button(ui, rect, "password", true, lit, &answer, self.was_copied(Part::Password));
            focus.get_or_insert(answer.id);
            at += 1;
        }
        if let Some(account) = &account {
            let rect = take(FIELD);
            if at > 0 {
                rule(ui, rect);
            }
            let (answer, lit) = part(ui, rect, "Copy code", corners(at, fields));
            label(ui, rect, "Code");
            digits(ui.painter(), value(rect), account, self.settings.hide_codes && !answer.hovered(), 17.0);
            ring(ui.painter(), pos2(rect.max.x - ENDS - 13.0, rect.center().y), account, 1.0);
            self.copy_button(ui, rect, "code", password.is_none(), lit, &answer, self.was_copied(Part::Code));
            if answer.clicked() {
                copy = Some(Part::Code);
            }
            focus.get_or_insert(answer.id);
            if self.window.visible() && due(account) < Duration::MAX {
                ctx.request_repaint_after(due(account));
            }
        }

        if lines > 0 {
            take(GAP);
        }
        let mut at = 0;
        if let Some(page) = site {
            let rect = take(LINE);
            ui.painter().rect_filled(rect, corners(at, lines), surface_color());
            let (answer, lit) = part(ui, rect, "Open site", corners(at, lines));
            let middle = rect.center().y;
            ui.painter().text(pos2(left + PAD, middle), Align2::LEFT_CENTER, "Website", medium(13.0), look().quiet);
            let host = stash::site::short(&page);
            let host = host.strip_prefix("www.").unwrap_or(&host);
            line(ui.painter(), pos2(left + 78.0, middle - 8.5), wide - 78.0 - 46.0, host, bold(13.5), look().text);
            leads_out(ui.painter(), Rect::from_center_size(pos2(rect.max.x - 10.0 - BUTTON / 2.0, middle), Vec2::splat(16.0)), look().quiet.lerp_to_gamma(look().text, 0.3 + 0.7 * lit));
            settings::ring(ui, rect.shrink(2.0), ROUND, &answer, look().text);
            if answer.clicked() {
                match platform::open_page(&page) {
                    Ok(()) => self.leave(),
                    Err(why) => self.complain(why),
                }
                self.back();
                return;
            }
            at += 1;
        }
        if let Some(groups) = groups {
            let rect = take(LINE);
            ui.painter().rect_filled(rect, corners(at, lines), surface_color());
            if at > 0 {
                rule(ui, rect);
            }
            let (answer, lit) = part(ui, rect, "Groups", corners(at, lines));
            let middle = rect.center().y;
            ui.painter().text(pos2(left + PAD, middle), Align2::LEFT_CENTER, "Groups", medium(13.0), look().quiet);
            let names = groups.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>().join(", ");
            let (names, ink) = if groups.is_empty() { ("None", look().quiet) } else { (names.as_str(), look().text) };
            line(ui.painter(), pos2(left + 78.0, middle - 8.5), wide - 78.0 - 46.0, names, bold(13.5), ink);
            settings::glyph(ui.painter(), Glyph::Right, Rect::from_center_size(pos2(rect.max.x - 10.0 - BUTTON / 2.0 + lit, middle), Vec2::splat(12.0)), look().quiet.lerp_to_gamma(look().text, 0.3 + 0.7 * lit));
            settings::ring(ui, rect.shrink(2.0), ROUND, &answer, look().text);
            if answer.clicked() {
                self.deeper(Stop::Menu(Box::new(row.clone())), Page::Groups(Box::new(row.clone())));
                return;
            }
        }
        if let Some(id) = focus.filter(|_| first) {
            ctx.memory_mut(|m| m.request_focus(id));
        }

        let Some(part) = copy.filter(|_| self.copied.is_none()) else { return };
        match part {
            Part::User if self.settings.after == After::Stay => match platform::copy_text(&row.user) {
                Ok(()) => sound::play(Sound::Copy),
                Err(why) => return self.complain(why),
            },
            Part::User => self.copy_user(row),
            Part::Password => self.copy_password(row),
            _ => self.copy_code(row),
        }
        // It stays open to say so, for as long as the list would have.
        if part == Part::User || self.copied.is_some() {
            self.browse.copied = Some((part, Instant::now()));
            ctx.request_repaint();
        }
    }
}

/// An arrow out of a box: it opens somewhere else.
fn leads_out(painter: &egui::Painter, spot: Rect, ink: Color32) {
    let k = spot.width() / 24.0;
    let at = |x: f32, y: f32| spot.min + vec2(x, y) * k;
    let pen = Stroke::new((2.0 * k).max(1.35), ink);
    let path = |points: &[(f32, f32)]| painter.add(egui::Shape::line(points.iter().map(|&(x, y)| at(x, y)).collect(), pen));
    path(&[(18.4, 13.6), (18.4, 17.8), (17.7, 19.5), (16.0, 20.2), (6.2, 20.2), (4.5, 19.5), (3.8, 17.8), (3.8, 8.0), (4.5, 6.3), (6.2, 5.6), (10.4, 5.6)]);
    path(&[(14.0, 3.8), (20.4, 3.8), (20.4, 10.2)]);
    path(&[(20.0, 4.2), (11.0, 13.2)]);
}
