//! Putting codes and passwords that belong together on one line.

use super::settings::{surface_color, caption, card, gap, glyph, hair, hover, lit, logo, pill, ring, rule, scroller, small_button, sub_title, toggle};
use super::*;
use egui::Id;

impl App {
    /// How many codes aren't with a login but look like they belong with one. Those someone wanted separate don't count.
    pub fn alone(&self) -> usize {
        if self.alone.get().is_none() {
            let free = self.free();
            let known = rows::Known::of(self.logins(), &self.contents.accounts);
            let count = self.lonely().filter(|at| known.likely(&self.contents.accounts[*at]).iter().any(|i| free.contains(i))).count();
            self.alone.set(Some(count));
        }
        self.alone.get().unwrap_or(0)
    }

    fn lonely(&self) -> impl Iterator<Item = usize> {
        let apart = |at: &usize| self.contents.links.get(&self.contents.accounts[*at].id()) == Some(&None);
        self.rows.iter().filter(|r| r.login.is_none()).filter_map(|r| r.code).filter(move |at| !apart(at))
    }

    /// Logins that have no code yet.
    fn free(&self) -> Vec<usize> {
        self.rows.iter().filter(|r| r.code.is_none()).filter_map(|r| r.login).collect()
    }

    pub fn link(&mut self, code: String, login: Option<String>) -> bool {
        self.edit(|contents, _| {
            // A login has one code, so the one it had before goes back to being on its own.
            if login.is_some() {
                contents.links.retain(|_, l| *l != login);
            }
            contents.links.insert(code, login);
        })
    }

    pub fn open_merge(&mut self) {
        let mut free = self.free();
        let mut found: Vec<Guess> = Vec::new();
        // Ticked beforehand only if there's little doubt; the rest is for the owner to say. The sure ones choose first.
        let known = rows::Known::of(self.logins(), &self.contents.accounts);
        let mut codes: Vec<(usize, Vec<usize>, Option<usize>)> = self.lonely().map(|at| {
            let likely = known.likely(&self.contents.accounts[at]);
            let certain = likely.iter().copied().find(|&i| free.contains(&i) && known.sure(at, i));
            (at, likely, certain)
        }).collect();
        codes.sort_by_key(|(.., certain)| certain.is_none());
        for (at, likely, certain) in codes {
            let login = certain.or_else(|| likely.into_iter().find(|i| free.contains(i)));
            free.retain(|i| Some(*i) != login);
            found.push(Guess { code: self.contents.accounts[at].id(), login: login.map(|i| self.logins()[i].id.clone()), on: certain.is_some() });
        }
        found.sort_by_key(|g| (g.login.is_none(), !g.on));
        self.query.clear();
        self.go(Page::Merge { found });
    }

    pub fn merge_page(&mut self, ui: &mut egui::Ui, found: &mut [Guess]) {
        if sub_title(ui, "Match codes") {
            self.back();
            return;
        }
        let tall = ui.available_height() - 66.0;
        let mut choose = None;
        // Worked out from the keys, so once is enough.
        let ids: Vec<String> = self.contents.accounts.iter().map(Account::id).collect();
        // The ones with a guess come first.
        let split = found.iter().position(|g| g.login.is_none()).unwrap_or(found.len());
        scroller(ui, tall).show(ui, |ui| {
            for (title, part) in [("Code", 0..split), ("Nothing seems to fit these", split..found.len())] {
                if part.is_empty() {
                    continue;
                }
                if part.start > 0 && split > 0 {
                    gap(ui);
                }
                let heads = ui.cursor().min;
                caption(ui, title);
                if part.start == 0 && split > 0 {
                    let right = heads.x + 14.0 + half(ui.available_width()) + 14.0;
                    line(ui.painter(), pos2(right, heads.y), 300.0, "Seems to go with", bold(12.5), look().quiet);
                }
                card(ui, |ui| {
                    for i in part.clone() {
                        if i > part.start {
                            rule(ui);
                        }
                        let Some(at) = ids.iter().position(|id| *id == found[i].code) else { continue };
                        if self.guess_line(ui, i, at, &mut found[i]) {
                            choose = Some(at);
                        }
                    }
                });
            }
        });
        if let Some(at) = choose {
            self.go(Page::Match { at, then: found.to_vec() });
            return;
        }
        ui.add_space(12.0);
        let many = found.iter().filter(|g| g.on).count();
        if many > 0 && pill(ui, &format!("Join {many}"), true).clicked() {
            let joined: Vec<(String, Option<String>)> = found.iter().filter(|g| g.on).map(|g| (g.code.clone(), g.login.clone())).collect();
            if self.edit(|contents, _| contents.links.extend(joined)) {
                self.back();
                self.say(format!("{many} code{} joined.", if many == 1 { "" } else { "s" }));
            }
        }
    }

    /// A code on the left, the login it seems to go with on the right. True if that's still to be chosen.
    fn guess_line(&mut self, ui: &mut egui::Ui, i: usize, at: usize, guess: &mut Guess) -> bool {
        let login = guess.login.as_ref().and_then(|id| self.logins().iter().find(|l| l.id == *id));
        let (code, login) = (Half::code(&self.contents.accounts[at]), login.map(Half::login));
        let (rect, answer) = ui.allocate_exact_size(vec2(ui.available_width(), 54.0), if login.is_some() { Sense::click() } else { Sense::hover() });
        let y = rect.center().y;
        let half = half(rect.width());
        let left = Rect::from_min_size(rect.min + vec2(14.0, 0.0), vec2(half - 34.0, rect.height()));
        self.half_line(ui, left, &code, 1.0);
        let Some(login) = login else {
            let spot = pos2(rect.max.x - 14.0, y);
            return small_button(ui, Id::unique(("choose", i)), spot, "Choose", &format!("Choose: {}", code.name)).0;
        };
        answer.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, guess.on, format!("{} with {} {}", code.name, login.name, login.user)));
        if answer.has_focus() {
            hover(ui, rect, &answer);
        }
        let on = motion::turn(ui.ctx(), answer.id.with("joined"), guess.on, motion::SMOOTH);
        link(ui.painter(), pos2(left.max.x + 6.0, y), 26.0, on);
        self.half_line(ui, Rect::from_min_size(pos2(left.max.x + 48.0, rect.min.y), vec2(half - 24.0, rect.height())), &login, 0.6 + 0.4 * on);
        toggle(ui, answer.id, pos2(rect.max.x - 14.0, y), 24.0, guess.on);
        if answer.clicked() {
            guess.on = !guess.on;
        }
        false
    }

    /// A logo with a name and whose it is beside it.
    fn half_line(&mut self, ui: &egui::Ui, rect: Rect, half: &Half, seen: f32) {
        let mut painter = ui.painter().clone();
        painter.multiply_opacity(seen);
        let picture = half.icon.and_then(|icon| self.picture(ui.ctx(), icon));
        logo(&painter, Rect::from_center_size(pos2(rect.min.x + 14.0, rect.center().y), Vec2::splat(28.0)), picture.as_ref(), &half.name);
        let (x, room) = (rect.min.x + 40.0, rect.width() - 40.0);
        let top = if half.user.is_empty() { rect.center().y - 9.0 } else { rect.center().y - 17.5 };
        line(&painter, pos2(x, top), room, &half.name, bold(14.0), look().text);
        line(&painter, pos2(x, rect.center().y + 1.0), room, &half.user, medium(12.0), look().quiet);
    }

    /// Two logos with their names under them, and what ties them. Nothing on the right is a place still to be filled.
    fn pair_up(&mut self, ui: &egui::Ui, rect: Rect, left: &Half, right: Result<&Half, (Glyph, &str)>) {
        const APART: f32 = 86.0;
        let y = rect.min.y + 25.0;
        let middle = rect.center().x;
        let joined = motion::turn(ui.ctx(), Id::unique("pair joined"), right.is_ok(), motion::QUICK);
        link(ui.painter(), pos2(middle - 37.0, y), 74.0, joined);
        for (x, half) in [(middle - APART, Ok(left)), (middle + APART, right)] {
            let spot = Rect::from_center_size(pos2(x, y), Vec2::splat(46.0));
            let mut painter = ui.painter().clone();
            let (name, user) = match half {
                Ok(half) => {
                    painter.multiply_opacity(look::arrive(ui.ctx(), if x < middle { "left half" } else { "right half" }, (&half.name, &half.user)));
                    let picture = half.icon.and_then(|icon| self.picture(ui.ctx(), icon));
                    look::big_logo(&painter, spot, picture.as_ref(), &half.name);
                    (half.name.as_str(), half.user.as_str())
                }
                Err((which, name)) => {
                    dashes(&painter, spot);
                    glyph(&painter, which, spot.shrink(13.0), look::FAINT);
                    (name, "")
                }
            };
            let ink = if half.is_ok() { look().text } else { look::FAINT };
            for (text, font, ink, down) in [(name, bold(14.0), ink, 33.0), (user, medium(12.0), look().quiet, 52.0)] {
                let text = cut(&painter, 2.0 * APART - 14.0, text, font, ink);
                painter.galley(pos2(motion::near(ui.ctx(), x - text.size().x / 2.0), y + down), text, ink);
            }
        }
    }

    /// Rows to pick one from, in a card that scrolls. `tell` draws what's at the right and says where that starts. Gives the
    /// one that was pressed and the one under the mouse.
    fn choices(&mut self, ui: &mut egui::Ui, rows: &[Row], tell: impl Fn(&Self, &egui::Ui, Rect, &egui::Response, usize) -> f32) -> (Option<usize>, Option<usize>) {
        const LINE: f32 = 50.0;
        let (mut hit, mut over) = (None, None);
        // Half a row at the end says that there's more.
        let fits = (ui.available_height() - 18.0) / LINE;
        let height = LINE * if fits >= rows.len() as f32 { rows.len() as f32 } else { (fits - 0.5).floor().max(1.0) + 0.5 };
        let (outer, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        ui.painter().rect_filled(outer, CornerRadius::same(12), surface_color());
        ui.scope_builder(egui::UiBuilder::new().max_rect(outer), |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            scroller(ui, height).auto_shrink(false).id_salt("choices").show_rows(ui, LINE, rows.len(), |ui, range| {
                for i in range {
                    let row = &rows[i];
                    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), LINE), Sense::hover());
                    let answer = ui.interact(rect, Id::unique(("choice", row.key())), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                    answer.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{} {}", row.name, row.user)));
                    hover(ui, rect, &answer);
                    ring(ui, rect.shrink(4.0), 8, &answer, look().text);
                    if i > 0 {
                        hair(ui.painter(), rect.min.x + 54.0, rect.max.x, rect.min.y);
                    }
                    let end = tell(self, ui, rect, &answer, i);
                    self.half_line(ui, Rect::from_min_max(rect.min + vec2(14.0, 0.0), pos2(end - 12.0, rect.max.y)), &Half::row(row), 1.0);
                    if answer.hovered() || answer.has_focus() {
                        over = Some(i);
                    }
                    // The second of two quick clicks was meant for whatever was here before.
                    if answer.clicked() && !answer.double_clicked() {
                        hit = Some(i);
                    }
                }
            });
        });
        (hit, over)
    }

    /// `then` is the rest of the list this was opened from, to go back to.
    pub fn match_page(&mut self, ui: &mut egui::Ui, at: usize, then: &[Guess]) {
        let Some(account) = self.contents.accounts.get(at).cloned() else {
            self.back();
            return;
        };
        if sub_title(ui, "Which password does it go with?") || ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.rest(then);
            return;
        }
        let code = account.id();
        let (top, _) = ui.allocate_exact_size(vec2(ui.available_width(), 104.0), Sense::hover());
        self.finder(ui, "Find a password", None);
        let likely = rows::likely(self.logins(), &account);
        let mut rows: Vec<Row> = rows::search(&self.rows, &self.query).into_iter().filter(|r| r.login.is_some() && r.code.is_none_or(|other| other == at)).cloned().collect();
        let here = |r: &Row| r.code == Some(at);
        rows.sort_by_key(|r| (!here(r), likely.iter().position(|i| Some(*i) == r.login).unwrap_or(usize::MAX)));
        let (mut picked, mut over) = (None, None);
        if rows.is_empty() {
            ui.add_space(8.0);
            ui.label(RichText::new("No passwords match.").color(look().quiet).font(medium(13.5)));
            ui.add_space(8.0);
        } else {
            let space = ui.available_height() - 58.0;
            ui.allocate_ui(vec2(ui.available_width(), space), |ui| {
                (picked, over) = self.choices(ui, &rows, |_, ui, rect, answer, i| {
                    let end = pos2(rect.max.x - 18.0, rect.center().y);
                    if here(&rows[i]) {
                        glyph(ui.painter(), Glyph::Tick, Rect::from_center_size(end - vec2(7.0, 0.0), Vec2::splat(14.0)), look().text);
                        return end.x - 20.0;
                    }
                    let fits = rows[i].login.is_some_and(|i| likely.contains(&i));
                    let ink = look::FAINT.lerp_to_gamma(look().text, lit(ui, answer));
                    if fits { ui.painter().text(end, Align2::RIGHT_CENTER, "Likely", medium(12.5), ink).min.x } else { end.x }
                });
            });
        }
        // Whichever is under the mouse is shown beside the code, or else the one it's with.
        let with = over.or_else(|| self.rows.iter().any(|r| here(r) && r.login.is_some()).then(|| rows.iter().position(here)).flatten());
        let with = with.map(|i| Half::row(&rows[i]));
        self.pair_up(ui, top, &Half::code(&account), with.as_ref().ok_or((Glyph::Key, "Its password")));
        let login = picked.and_then(|i| rows[i].login).map(|i| self.logins()[i].id.clone());
        ui.add_space(8.0);
        let none = pill(ui, "Keep it on its own", false).clicked();
        if (login.is_some() || none) && self.link(code.clone(), login) {
            let then: Vec<Guess> = then.iter().filter(|g| g.code != code).cloned().collect();
            self.rest(&then);
            self.say(if none { "It's on its own." } else { "Joined." });
        }
    }

    fn rest(&mut self, then: &[Guess]) {
        self.query.clear();
        if then.is_empty() {
            self.back();
        } else {
            // A login given away meanwhile isn't there to be guessed any more.
            let free: Vec<&str> = self.free().into_iter().map(|i| self.logins()[i].id.as_str()).collect();
            let mut found = then.to_vec();
            for guess in &mut found {
                if guess.login.as_ref().is_some_and(|id| !free.contains(&id.as_str())) {
                    (guess.login, guess.on) = (None, false);
                }
            }
            found.sort_by_key(|g| g.login.is_none());
            self.go(Page::Merge { found });
        }
    }

    /// Finding a code for a login: a new one, or one that's here and isn't with any other.
    pub fn pick_page(&mut self, ui: &mut egui::Ui, id: &str, title: &str, user: &str) {
        let whole = ui.max_rect();
        if look::top(ui, whole, "Add a code") {
            self.back();
            return;
        }
        let Some(login) = self.logins().iter().find(|l| l.id == id).cloned() else { return };
        let fits = |app: &Self, row: &Row| row.code.is_some_and(|at| !rows::likely(std::slice::from_ref(&login), &app.contents.accounts[at]).is_empty());
        let mut rows: Vec<Row> = self.rows.iter().filter(|r| r.login.is_none()).cloned().collect();
        rows.sort_by_cached_key(|r| !fits(self, r));
        let inside = Rect::from_min_max(whole.min + vec2(20.0, entry::HEAD), whole.max - vec2(20.0, 0.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(inside), |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.set_opacity(look::arrive(ui.ctx(), "form", ("pick", id)));
            let (top, _) = ui.allocate_exact_size(vec2(ui.available_width(), 104.0), Sense::hover());
            let (new, _) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::hover());
            let answer = tiles::pressable(ui, ui.painter(), new, "Add", "New code", true);
            let ink = look().quiet.lerp_to_gamma(look().text, tiles::over(ui, &answer));
            ui.painter().text(new.left_center() + vec2(14.0, 0.0), Align2::LEFT_CENTER, "New code", medium(13.5), ink);
            look::sign(ui.painter(), look::Sign::Plus, Rect::from_center_size(new.right_center() - vec2(20.0, 0.0), Vec2::splat(16.0)), ink, 0.0);
            let (mut picked, mut over) = (None, None);
            if !rows.is_empty() {
                ui.add_space(14.0);
                caption(ui, "Or one you have");
                (picked, over) = self.choices(ui, &rows, |app, ui, rect, answer, i| {
                    let end = pos2(rect.max.x - 14.0, rect.center().y);
                    let Some(account) = rows[i].code.and_then(|at| app.account(at)) else { return end.x };
                    app.wait_for(ui, account);
                    popup::code_boxes(ui.painter(), end, account, app.settings.hide_codes && !answer.hovered())
                });
            }
            let with = over.map(|i| Half::row(&rows[i]));
            let login = Half { icon: rows::login_icon(&login, title), name: title.to_owned(), user: user.to_owned() };
            self.pair_up(ui, top, &login, with.as_ref().ok_or((Glyph::Clock, "Its code")));
            if answer.clicked() {
                self.new_code(Some(id.to_owned()));
                self.trail.push(Stop::Pick(id.to_owned()));
            } else if let Some(at) = picked.and_then(|i| rows[i].code)
                && self.link(self.contents.accounts[at].id(), Some(id.to_owned()))
            {
                self.back();
                self.say("Joined.");
            }
        });
    }
}

/// One of two that belong together.
struct Half {
    icon: Option<u16>,
    name: String,
    user: String,
}

impl Half {
    fn code(account: &Account) -> Self {
        Self { icon: rows::code_icon(account, &account.issuer), name: account.title().to_owned(), user: account.subtitle().to_owned() }
    }

    fn login(login: &Login) -> Self {
        Self { icon: rows::login_icon(login, &login.title), name: login.title.clone(), user: login.username.clone() }
    }

    fn row(row: &Row) -> Self {
        Self { icon: row.icon, name: row.name.clone(), user: row.user.clone() }
    }
}

/// How wide each side of a line with two halves is, beside its switch.
fn half(wide: f32) -> f32 {
    (wide - 14.0 - 62.0) / 2.0
}

/// Dots from one to the other, which turn blue once they're joined.
fn link(painter: &egui::Painter, start: egui::Pos2, long: f32, on: f32) {
    let ink = Color32::from_white_alpha(46).lerp_to_gamma(look::BLUE.lerp_to_gamma(Color32::WHITE, 0.2), on);
    let many = (long / 9.0).round().max(2.0) as usize;
    for i in 0..many {
        painter.circle_filled(start + vec2(long * i as f32 / (many - 1) as f32, 0.0), 1.6, ink);
    }
}

/// The edge of a place that's still empty.
fn dashes(painter: &egui::Painter, spot: Rect) {
    let round = spot.width() * 0.26;
    let spot = spot.shrink(0.75);
    let mut edge = Vec::new();
    for (corner, from) in [(vec2(1.0, -1.0), -90.0f32), (vec2(1.0, 1.0), 0.0), (vec2(-1.0, 1.0), 90.0), (vec2(-1.0, -1.0), 180.0)] {
        let middle = spot.center() + corner * (spot.width() / 2.0 - round);
        edge.extend((0..=8).map(|i| middle + Vec2::angled((from + i as f32 * 11.25).to_radians()) * round));
    }
    edge.push(edge[0]);
    painter.extend(egui::Shape::dashed_line(&edge, Stroke::new(1.5, Color32::from_white_alpha(52)), 4.5, 4.0));
}

