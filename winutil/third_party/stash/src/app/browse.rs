//! Looking through passwords and codes in the settings: a list on the left, and the picked one on the right.

use super::{
    look::{self, FAINT, Sign},
    popup::due,
    tiles::{CodePress, Press},
    settings::{surface_color, glyph, hair, pill, pill_width, ring, tone},
    *,
};
use egui::Id;
use stash::site;

const LIST: f32 = 250.0;
const LINE: f32 = 48.0;
/// How long a line says it was copied.
pub const SAID: Duration = Duration::from_millis(1300);

/// What can be copied from the page about one login.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    User,
    Password,
    Code,
    Notes,
    Earlier,
}

#[derive(Default)]
pub struct Browse {
    /// The key of the row that was picked last.
    picked: Option<String>,
    /// The one that's showing: the picked one, or the first if that's not in the list.
    showing: Option<Row>,
    /// It was picked other than by clicking it, so the list may have to scroll.
    pub(super) follow: bool,
    /// Something else was typed, so what fits best is wanted, and that's at the top.
    afresh: bool,
    pub copied: Option<(Part, Instant)>,
    /// The colour of each logo that has been looked at.
    pub colours: HashMap<u16, Option<Color32>>,
}

#[cfg(test)]
impl Browse {
    pub fn picked(&self) -> Option<&str> {
        self.picked.as_deref()
    }
}

/// Something pressed on the page about one, done once it's drawn.
enum Act {
    Copy(Part),
    AddCode,
    Match,
    Qr,
    Edit,
    Open(String),
}

impl App {
    /// Is the list there? Pages that go with it leave it where it is.
    pub fn browses(&self) -> bool {
        if crate::integrated() && matches!(self.page, Page::Entry(_)) { return false; }
        let open = match self.section {
            Section::Passwords => self.passwords.is_some(),
            Section::Codes => true,
            _ => false,
        };
        open && matches!(self.page, Page::Settings | Page::Entry(_) | Page::Code { .. } | Page::Pick { .. } | Page::TypeKey { .. } | Page::Remove { .. } | Page::ShowQr { .. } | Page::Unlock)
    }

    /// Pages that reach the edges of what's beside the list.
    pub fn fills(&self) -> bool {
        matches!(self.page, Page::Entry(_)) || self.browses() && matches!(self.page, Page::Settings | Page::Code { .. } | Page::TypeKey { .. } | Page::Pick { .. } | Page::Remove { .. } | Page::ShowQr { .. })
    }

    pub fn pick(&mut self, key: String) {
        // With another name it may not be what was searched for any more, and then something else would be showing.
        if !rows::search(&self.rows, &self.query).iter().any(|row| row.key() == key) {
            self.query.clear();
        }
        self.browse.picked = Some(key);
        self.browse.follow = true;
    }

    /// Shows the password with this id. False if there's none.
    pub fn show_login(&mut self, id: &str) -> bool {
        if !self.logins().iter().any(|l| l.id == id) {
            return false;
        }
        self.section = Section::Passwords;
        self.pick(id.to_owned());
        self.go(Page::Settings);
        true
    }

    /// Shows this code in the list, now that it's in there.
    pub fn point_at(&mut self, id: &str) {
        if self.section == Section::Codes
            && let Some(row) = self.rows.iter().find(|r| r.code.is_some_and(|at| self.contents.accounts[at].id() == id))
        {
            self.pick(row.key());
        }
    }

    /// The one after it in the list, or before it if it's the last: what to look at once it's gone.
    pub fn neighbour(&self, id: &str) -> Option<String> {
        let rows = self.listed(self.section == Section::Codes);
        let at = rows.iter().position(|r| r.ids.iter().any(|own| own == id))?;
        rows.get(at + 1).or_else(|| rows.get(at.checked_sub(1)?)).map(|r| r.key())
    }

    pub fn show_code(&mut self, at: usize) {
        self.section = Section::Codes;
        if let Some(key) = self.rows.iter().find(|r| r.code == Some(at)).map(Row::key) {
            self.pick(key);
        }
        self.query.clear();
        self.go(Page::Settings);
    }

    // ------------------------------------------------------------ the list

    /// The list down the left of `pane`. Gives what's left beside it.
    pub fn list_column(&mut self, ui: &mut egui::Ui, pane: Rect) -> Rect {
        self.moved = false;
        let (column, beside) = pane.split_left_right_at_x(pane.min.x + LIST);
        let looking = matches!(self.page, Page::Settings);
        ui.painter().vline(column.max.x, column.y_range(), Stroke::new(1.0, crate::app::overlay_ink(14)));
        let before = self.query.clone();
        self.search_line(ui, column, looking);
        if self.moved {
            return beside;
        }
        if self.query != before {
            if self.query.trim().is_empty() {
                self.browse.follow = true;
            } else {
                self.browse.afresh = true;
                if looking {
                    self.browse.picked = None;
                }
            }
        }
        let mut top = column.min.y + 56.0;
        let codes = self.section == Section::Codes;
        let rows = self.listed(codes);
        let alone = if codes && self.query.is_empty() { self.alone() } else { 0 };
        if alone > 0 {
            let spot = Rect::from_min_size(pos2(column.min.x + 8.0, top), vec2(LIST - 16.0, 34.0));
            let text = if alone == 1 { "1 code may fit a password".to_owned() } else { format!("{alone} codes may fit passwords") };
            if self.strip(ui, spot, "Match codes", &text, "Match") && !self.unsaved() {
                self.open_merge();
                return beside;
            }
            top += 42.0;
        }
        let many = self.removed();
        let foot = if many == 0 { column.max.y } else { column.max.y - 46.0 };
        let at = self.browse.picked.as_ref().and_then(|key| rows.iter().position(|r| r.key() == *key));
        let mut picked = at.unwrap_or(0);
        if looking && !rows.is_empty() {
            let pressed = |key| ui.input_mut(|i| i.count_and_consume_key(Modifiers::NONE, key));
            let to = (picked + pressed(Key::ArrowDown)).saturating_sub(pressed(Key::ArrowUp)).min(rows.len() - 1);
            if to != picked {
                picked = to;
                self.pick(rows[to].key());
            }
        }
        // A new one isn't in the list yet, so nothing is lit for it.
        let lit = if let Page::Entry(draft) = &self.page { !draft.is_new() } else { !matches!(self.page, Page::TypeKey { login: None, .. }) };
        // Beside a page that's about one that isn't in the list, no other may look as if it were.
        let lit = lit && (looking || at.is_some());
        let space = Rect::from_min_max(pos2(column.min.x, top), pos2(column.max.x, foot));
        if let Some(row) = self.list(ui, space, &rows, lit.then_some(picked))
            && (looking || !self.unsaved())
        {
            self.browse.picked = Some(rows[row].key());
            if looking {
                picked = row;
            } else {
                self.go(Page::Settings);
            }
        }
        if rows.is_empty() && !self.query.trim().is_empty() {
            ui.painter().text(pos2(column.center().x, top + 34.0), Align2::CENTER_CENTER, "Nothing matches", medium(13.0), look().quiet);
        }
        if many > 0 {
            hair(ui.painter(), column.min.x, column.max.x, foot);
            let spot = Rect::from_min_max(pos2(column.min.x + 8.0, foot + 6.0), pos2(column.max.x - 8.0, column.max.y - 6.0));
            if self.quiet_line(ui, spot, "Recently removed", many) && !self.unsaved() {
                self.go(Page::Bin { sure: false });
            }
        }
        self.browse.showing = rows.get(picked).cloned();
        // What was looked up is still the one showing once the search is cleared.
        if looking && !self.query.trim().is_empty() && let Some(row) = &self.browse.showing {
            self.browse.picked = Some(row.key());
        }
        beside
    }

    fn search_line(&mut self, ui: &mut egui::Ui, column: Rect, looking: bool) {
        let rect = Rect::from_min_size(column.min + vec2(10.0, 14.0), vec2(LIST - 20.0 - 40.0, 32.0));
        ui.painter().rect_filled(rect, CornerRadius::same(9), look().panel.lerp_to_gamma(look().text, 0.07));
        glyph(ui.painter(), Glyph::Find, Rect::from_center_size(pos2(rect.min.x + 17.0, rect.center().y), Vec2::splat(14.0)), look().quiet);
        let id = Id::unique("find");
        let room = if self.query.is_empty() { 8.0 } else { 28.0 };
        // Letters typed at any time are for looking something up.
        if looking && (std::mem::take(&mut self.fresh) || ui.ctx().memory(|m| m.focused().is_none())) {
            ui.memory_mut(|m| m.request_focus(id));
        }
        ui.put(
            Rect::from_min_max(pos2(rect.min.x + 31.0, rect.min.y), pos2(rect.max.x - room, rect.max.y)),
            egui::TextEdit::singleline(&mut self.query).id(id).frame(egui::Frame::NONE).font(medium(13.5)).hint_text(RichText::new("Search").font(medium(13.5)).color(look().quiet)).align(Align2::LEFT_CENTER),
        );
        look::cursor_inside(ui.ctx(), id, &self.query);
        if !self.query.is_empty() {
            let spot = Rect::from_center_size(pos2(rect.max.x - 16.0, rect.center().y), Vec2::splat(22.0));
            let answer = ui.interact(spot, Id::unique("clear search"), Sense::click());
            answer.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Clear the search"));
            let over = motion::turn(ui.ctx(), answer.id, answer.hovered() || answer.has_focus(), motion::QUICK);
            glyph(ui.painter(), Glyph::Cross, spot.shrink(5.5), look().quiet.lerp_to_gamma(look().text, over));
            if answer.clicked() {
                self.query.clear();
            }
        }
        let codes = self.section == Section::Codes;
        let spot = Rect::from_min_size(pos2(column.max.x - 42.0, rect.min.y), Vec2::splat(32.0));
        let answer = ui.interact(spot, Id::unique("new one"), Sense::click());
        answer.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, if codes { "Add codes" } else { "New password" }));
        let over = motion::turn(ui.ctx(), answer.id, answer.hovered() || answer.has_focus(), motion::QUICK);
        let down = motion::turn(ui.ctx(), answer.id.with("down"), answer.is_pointer_button_down_on(), 0.08);
        ui.painter().rect_filled(spot.shrink(down), CornerRadius::same(9), look().panel.lerp_to_gamma(look().text, 0.10 + 0.07 * over));
        ring(ui, spot, 9, &answer, look().text);
        look::sign(ui.painter(), Sign::Plus, Rect::from_center_size(spot.center(), Vec2::splat(16.0)), look().text, 0.0);
        if answer.on_hover_text(if codes { "Add codes" } else { "New password" }).clicked() && !self.unsaved() {
            if codes {
                self.new_code(None);
            } else {
                self.new_entry();
            }
        }
    }

    /// The rows, the picked one with a highlight. Gives the one clicked.
    fn list(&mut self, ui: &mut egui::Ui, space: Rect, rows: &[Row], picked: Option<usize>) -> Option<usize> {
        let mut hit = None;
        let follow = std::mem::take(&mut self.browse.follow);
        let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(space).id_salt(("list", self.section as u8)));
        inside.set_clip_rect(space);
        inside.spacing_mut().item_spacing.y = 0.0;
        let mut area = egui::ScrollArea::vertical().auto_shrink(false).max_height(space.height()).scroll_bar_rect(space.shrink2(vec2(-2.0, 6.0)));
        if std::mem::take(&mut self.browse.afresh) {
            area = area.vertical_scroll_offset(0.0);
        }
        area.show_viewport(&mut inside, |ui, view| {
            let top = ui.max_rect().min;
            ui.set_height(rows.len() as f32 * LINE + 8.0);
            let spot = |i: usize| Rect::from_min_size(pos2(space.min.x + 8.0, top.y + i as f32 * LINE), vec2(LIST - 16.0, LINE));
            if let Some(picked) = picked
                && follow
            {
                let moves = if motion::calm() { egui::style::ScrollAnimation::none() } else { egui::style::ScrollAnimation::duration(motion::QUICK) };
                ui.scroll_to_rect_animation(spot(picked).expand2(vec2(0.0, 4.0)), None, moves);
            }
            // When the list comes up, its rows do too, one just after the other.
            let come = Id::unique("rows come");
            let frame = ui.ctx().cumulative_frame_nr();
            let last = ui.ctx().data_mut(|d| d.get_temp_mut_or(come.with("last"), (0, u8::MAX)).to_owned());
            if last.1 != self.section as u8 || frame > last.0 + 1 {
                motion::begin(ui.ctx(), come);
            }
            ui.ctx().data_mut(|d| d.insert_temp(come.with("last"), (frame, self.section as u8)));
            let come = motion::run(ui.ctx(), come, 0.5);
            let first = (view.min.y / LINE).max(0.0) as usize;
            for i in first..rows.len().min((view.max.y / LINE) as usize + 1) {
                // The highlight grows from the middle of its row, so it's as even on the way as when it's there.
                let under = motion::turn(ui.ctx(), Id::unique(("picked", rows[i].key())), picked == Some(i), motion::QUICK);
                let here = come.map_or(1.0, |at| motion::ease((at - 0.022 * (i - first) as f32) / 0.2));
                let mut row = ui.new_child(egui::UiBuilder::new().max_rect(spot(i)).id_salt(("row", i)));
                row.multiply_opacity(here);
                if self.list_row(&row, spot(i).translate(vec2(0.0, motion::near(ui.ctx(), 8.0 * (1.0 - here)))), &rows[i], under, picked == Some(i)) {
                    hit = Some(i);
                }
            }
        });
        hit
    }

    fn list_row(&mut self, ui: &egui::Ui, rect: Rect, row: &Row, under: f32, on: bool) -> bool {
        let answer = ui.interact(rect, Id::unique(("listed", row.key())), Sense::click());
        answer.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, format!("{} {}", row.name, row.user)));
        if answer.hovered() && under == 0.0 {
            ui.painter().rect_filled(rect, CornerRadius::same(10), crate::app::overlay_ink(10));
        } else if under > 0.0 {
            ui.painter().rect_filled(rect.shrink2(vec2(5.0, 2.5) * (1.0 - under)), CornerRadius::same(10), look::BLUE.gamma_multiply(under));
        }
        ring(ui, rect, 10, &answer, look().text);
        let picture = row.icon.and_then(|icon| self.picture(ui.ctx(), icon));
        let spot = Rect::from_center_size(pos2(rect.min.x + 23.0, rect.center().y), Vec2::splat(26.0));
        if under > 0.0 {
            // Logos are drawn for a dark ground, and some are as blue as the highlight.
            ui.painter().rect_filled(spot.expand(2.0), CornerRadius::same(8), look().panel.gamma_multiply(under));
        }
        settings::logo(ui.painter(), spot.shrink(1.0 + 1.5 * under), picture.as_ref(), &row.name);
        let start = rect.min.x + 47.0;
        let room = rect.max.x - 10.0 - start;
        let below = self.under(row);
        let top = if below.is_empty() { rect.center().y - 9.0 } else { rect.min.y + 6.5 };
        line(ui.painter(), pos2(start, top), room, &row.name, bold(13.5), look().text);
        line(ui.painter(), pos2(start, rect.min.y + 25.0), room, below, medium(12.0), look().quiet.lerp_to_gamma(Color32::from_rgb(0xDF, 0xEA, 0xFF), under));
        answer.clicked()
    }

    /// A line above the list with one thing to do about it.
    fn strip(&self, ui: &egui::Ui, spot: Rect, name: &str, text: &str, action: &str) -> bool {
        let answer = ui.interact(spot, Id::unique(("strip", name)), Sense::click());
        answer.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
        let over = motion::turn(ui.ctx(), answer.id, answer.hovered() || answer.has_focus(), motion::QUICK);
        ui.painter().rect_filled(spot, CornerRadius::same(9), look().panel.lerp_to_gamma(look::BLUE, 0.13 + 0.08 * over));
        ring(ui, spot, 9, &answer, look().text);
        let blue = look::BLUE.lerp_to_gamma(Color32::WHITE, 0.42);
        let act = ui.painter().text(pos2(spot.max.x - 11.0, spot.center().y), Align2::RIGHT_CENTER, action, bold(12.5), blue);
        line(ui.painter(), pos2(spot.min.x + 11.0, spot.center().y - 8.0), act.min.x - spot.min.x - 20.0, text, medium(12.5), look().text.gamma_multiply(0.85));
        answer.clicked()
    }

    fn quiet_line(&self, ui: &egui::Ui, spot: Rect, name: &str, many: usize) -> bool {
        let answer = ui.interact(spot, Id::unique(("quiet", name)), Sense::click());
        answer.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
        let over = motion::turn(ui.ctx(), answer.id, answer.hovered() || answer.has_focus(), motion::QUICK);
        ui.painter().rect_filled(spot, CornerRadius::same(9), crate::app::overlay_ink((over * 12.0) as u8));
        ring(ui, spot, 9, &answer, look().text);
        let ink = look().quiet.lerp_to_gamma(look().text, over);
        ui.painter().text(pos2(spot.min.x + 11.0, spot.center().y), Align2::LEFT_CENTER, name, medium(12.5), ink);
        glyph(ui.painter(), Glyph::Right, Rect::from_center_size(pos2(spot.max.x - 14.0, spot.center().y), Vec2::splat(11.0)), ink);
        ui.painter().text(pos2(spot.max.x - 25.0, spot.center().y), Align2::RIGHT_CENTER, many, medium(12.5), FAINT);
        answer.clicked()
    }

    // ------------------------------------------------------------ the picked one

    /// What's beside the list: everything about one login or one code.
    pub fn look_page(&mut self, ui: &mut egui::Ui) {
        let whole = ui.max_rect();
        let Some(row) = self.browse.showing.take() else {
            self.peek = false;
            self.nothing(ui, whole);
            return;
        };
        // Whatever was written out or just copied was about another one.
        let last = Id::unique("looked at");
        let key = (row.key(), self.section as u8);
        if ui.ctx().data(|d| d.get_temp::<(String, u8)>(last)) != Some(key.clone()) {
            ui.ctx().data_mut(|d| d.insert_temp(last, key.clone()));
            self.peek = false;
            self.browse.copied = None;
        }
        if let Some((_, when)) = self.browse.copied {
            match SAID.checked_sub(when.elapsed()) {
                Some(left) => ui.ctx().request_repaint_after(left),
                None => self.browse.copied = None,
            }
        }
        let here = look::arrive(ui.ctx(), "one", &key);
        ui.set_opacity(0.25 + 0.75 * here);
        let picture = row.icon.and_then(|icon| self.picture(ui.ctx(), icon));
        // One in no particular colour has none, and one without a logo has that of its letter.
        if let Some(colour) = row.icon.map_or_else(|| Some(settings::own_colour(&row.name)), |icon| self.colour(icon)) {
            look::glow(ui.painter(), whole.with_max_y(whole.min.y + 190.0), colour, 0.21);
        }
        let mut act = None;
        let codes = self.section == Section::Codes;
        egui::ScrollArea::vertical().id_salt(("one", &key)).auto_shrink(false).max_height(whole.height()).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let middle = whole.center().x;
            let (top, _) = ui.allocate_exact_size(vec2(whole.width(), 164.0), Sense::hover());
            look::big_logo(ui.painter(), Rect::from_center_size(pos2(middle, top.min.y + 60.0), Vec2::splat(56.0)), picture.as_ref(), &row.name);
            let account = row.code.and_then(|at| self.account(at));
            let below = if codes { account.map(|a| self.shortened(a.subtitle()).to_owned()).filter(|who| *who != row.name).unwrap_or_default() } else { self.its_login(&row).map(|l| site::short(&l.url)).unwrap_or_default() };
            for (text, y, font, ink) in [(&row.name, if below.is_empty() { 120.0 } else { 112.0 }, bold(19.0), look().text), (&below, 134.0, medium(13.0), look().quiet)] {
                // A long name gets smaller letters before it's cut off.
                let fits = |font: &FontId| ui.painter().layout_no_wrap(text.clone(), font.clone(), ink).size().x <= whole.width() - 60.0;
                let font = if fits(&font) { font } else { FontId::new(font.size * 0.8, font.family) };
                let text = cut(ui.painter(), whole.width() - 60.0, text, font, ink);
                ui.painter().galley(pos2(middle, top.min.y + y) - text.size() / 2.0, text, ink);
            }
            egui::Frame::new().inner_margin(egui::Margin::symmetric(20, 0)).show(ui, |ui| {
                ui.set_width(whole.width() - 40.0);
                act = if codes { self.about_code(ui, &row) } else { self.about_login(ui, &row) };
            });
            ui.add_space(18.0);
        });
        if let Some(act) = act {
            self.act(act, &row);
        }
    }

    pub fn its_login(&self, row: &Row) -> Option<&Login> {
        self.logins().get(row.login?)
    }

    pub fn colour(&mut self, icon: u16) -> Option<Color32> {
        *self.browse.colours.entry(icon).or_insert_with(|| icons::pixels(icon).and_then(|pixels| look::main_colour(&pixels)))
    }

    pub fn was_copied(&self, part: Part) -> bool {
        self.browse.copied.is_some_and(|(what, _)| what == part)
    }

    fn about_login(&mut self, ui: &mut egui::Ui, row: &Row) -> Option<Act> {
        let login = self.its_login(row)?.clone();
        let mut act = None;
        let account = row.code.and_then(|at| self.account(at)).cloned();
        match self.tiles(ui, &login, account.as_ref()) {
            Some(Press::Copy(part)) => act = Some(Act::Copy(part)),
            Some(Press::AddCode) => act = Some(Act::AddCode),
            Some(Press::Peek) => self.peek = !self.peek,
            None => {}
        }
        let groups: Vec<(String, Color32)> = self.contents.groups.iter().filter(|g| g.has(row)).map(|g| (g.name.clone(), tone(g.rgb()))).collect();
        if !groups.is_empty() {
            ui.add_space(9.0);
            tags::shown(ui, &groups);
        }
        if !login.notes.trim().is_empty() && self.text_tile(ui, "Notes", Part::Notes, login.notes.trim(), look().text) {
            act = Some(Act::Copy(Part::Notes));
        }
        if let Some(earlier) = login.earlier.first()
            && self.text_tile(ui, "Earlier password", Part::Earlier, &format!("Used until {}", look::day(earlier.until)), look().quiet)
        {
            act = Some(Act::Copy(Part::Earlier));
        }
        let page = site::page(&login.url);
        let said = if login.changed == 0 { String::new() } else { format!("Changed {}", look::day(login.changed)) };
        self.foot(ui, &said, page.is_some()).map(|edit| if edit { Act::Edit } else { Act::Open(page.unwrap_or_default()) }).or(act)
    }

    /// When it was changed, and what else can be done. True for Edit, false for the site.
    fn foot(&self, ui: &mut egui::Ui, said: &str, site: bool) -> Option<bool> {
        ui.add_space(14.0);
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 31.0), Sense::hover());
        let y = rect.center().y;
        let (edit, next) = look::chip(ui, pos2(rect.max.x, y), "Edit", false, true);
        let opened = site && look::chip(ui, pos2(next, y), "Open site", false, true).0.clicked();
        ui.painter().text(pos2(rect.min.x + 2.0, y), Align2::LEFT_CENTER, said, medium(12.0), FAINT);
        if edit.clicked() { Some(true) } else { opened.then_some(false) }
    }

    /// Asks for the next frame a code needs, as long as someone can see it.
    pub fn wait_for(&self, ui: &egui::Ui, account: &Account) {
        let due = due(account);
        if due < Duration::MAX && self.window.visible() {
            ui.ctx().request_repaint_after(due);
        }
    }

    /// The same where it says how many seconds a code has left.
    pub fn wait_for_seconds(&self, ui: &egui::Ui, account: &Account) {
        self.wait_for(ui, account);
        if popup::left(account).is_some() && self.window.visible() {
            ui.ctx().request_repaint_after(Duration::from_nanos(1_000_000_000 - u64::from(now().subsec_nanos())));
        }
    }

    fn about_code(&mut self, ui: &mut egui::Ui, row: &Row) -> Option<Act> {
        let account = self.account(row.code?)?.clone();
        let mut act = self.whole_code(ui, &account).then_some(Act::Copy(Part::Code));
        match self.code_tiles(ui, row) {
            Some(CodePress::Copy) => act = Some(Act::Copy(Part::User)),
            Some(CodePress::Match) => act = Some(Act::Match),
            Some(CodePress::Qr) => act = Some(Act::Qr),
            None => {}
        }
        self.foot(ui, "", false).map(|_| Act::Edit).or(act)
    }

    fn act(&mut self, act: Act, row: &Row) {
        let login = row.login.and_then(|at| self.logins().get(at)).map(|l| (l.id.clone(), l.title.clone(), l.username.clone()));
        // It stays lit in the list beside whatever this opens.
        self.browse.picked = Some(row.key());
        match act {
            Act::Copy(part) => self.copy_part(part, row),
            Act::Edit if self.section == Section::Codes => {
                if let Some(at) = row.code {
                    self.edit_code(at);
                }
            }
            Act::Edit => self.edit_row(row),
            Act::Open(page) => {
                if let Err(why) = platform::open_page(&page) {
                    self.complain(why);
                }
            }
            Act::AddCode => {
                let Some((id, title, user)) = login else { return };
                if self.rows.iter().any(|r| r.login.is_none()) {
                    self.deeper(Stop::Login(id.clone()), Page::Pick { id, title, user });
                } else {
                    // There's none here to choose from.
                    self.new_code(Some(id.clone()));
                    self.trail.push(Stop::Login(id));
                }
            }
            Act::Match => {
                let Some(at) = row.code else { return };
                let id = self.contents.accounts[at].id();
                self.query.clear();
                self.deeper(Stop::Code(id), Page::Match { at, then: Vec::new() });
            }
            Act::Qr => {
                let Some(at) = row.code else { return };
                let account = &self.contents.accounts[at];
                let here = Stop::Code(account.id());
                // It's the key itself, not just a code, so being unlocked for codes isn't enough.
                if self.passwords.is_none() {
                    self.deeper(here, Page::Unlock);
                } else if let Some((size, cells)) = qr::draw(&account.to_uri()) {
                    self.deeper(here, Page::ShowQr { at, size, cells });
                } else {
                    self.complain("This account is too long to fit in a QR code.");
                }
            }
        }
    }

    fn copy_part(&mut self, part: Part, row: &Row) {
        // A double click is for one code, and one that counts would go on to the next.
        if part == Part::Code && self.was_copied(part) {
            return;
        }
        let before = Instant::now();
        let secret = |login: &Login| match part {
            Part::Notes => Some(login.notes.clone()),
            Part::Earlier => login.earlier.first().map(|e| e.password.clone()),
            _ => None,
        };
        let done = match part {
            Part::User => {
                let user = if self.section == Section::Codes { row.user.clone() } else { self.its_login(row).map(|l| l.username.clone()).unwrap_or_default() };
                platform::copy_text(&user).map_err(|why| self.complain(format!("Couldn't copy: {why}"))).is_ok()
            }
            Part::Password | Part::Code => {
                if part == Part::Code { self.copy_code(row) } else { self.copy_password(row) }
                self.copied.as_ref().is_some_and(|(_, when)| *when >= before)
            }
            Part::Notes | Part::Earlier => {
                let Some(text) = self.its_login(row).and_then(secret) else { return };
                platform::copy_secret(&text, self.settings.clear_after).map_err(|why| self.complain(format!("Couldn't copy: {why}"))).is_ok()
            }
        };
        if done {
            if !matches!(part, Part::Password | Part::Code) {
                sound::play(Sound::Copy);
            }
            self.browse.copied = Some((part, Instant::now()));
            self.ctx.request_repaint();
        }
    }

    // ------------------------------------------------------------ when there's nothing to show

    /// Beside an empty list.
    fn nothing(&mut self, ui: &mut egui::Ui, whole: Rect) {
        if !self.query.trim().is_empty() {
            return;
        }
        let codes = self.section == Section::Codes;
        let (title, about) = if codes { ("No codes yet", "The six numbers a site asks for after your password") } else { ("No passwords yet", "Bring them over from another app, or save your first one") };
        let y = emblem(ui, whole, if codes { Glyph::Clock } else { Glyph::Key }, title, about);
        let wide = if codes { pill_width(ui, "Add a code") } else { pill_width(ui, "Import passwords") + 8.0 + pill_width(ui, "Add a password") };
        let spot = Rect::from_min_size(pos2((whole.center().x - wide / 2.0).round(), y), vec2(wide + 1.0, 40.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(spot).layout(egui::Layout::left_to_right(egui::Align::Min)), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if codes {
                if pill(ui, "Add a code", true).clicked() {
                    self.new_code(None);
                }
            } else if pill(ui, "Import passwords", true).clicked() {
                self.section = Section::Import;
                self.go(Page::Settings);
            } else if pill(ui, "Add a password", false).clicked() {
                self.new_entry();
            }
        });
    }

    /// Where the passwords would be, while they're locked.
    pub fn locked_section(&mut self, ui: &mut egui::Ui) {
        if self.unlock_middle(ui) {
            self.fresh = true;
        }
    }

    /// The chest and its box in the middle of a page.
    pub fn unlock_middle(&mut self, ui: &mut egui::Ui) -> bool {
        let middle = ui.max_rect().center();
        let spot = Rect::from_min_size(pos2(middle.x - 130.0, middle.y - 104.0), vec2(260.0, 190.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(spot), |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let open = self.door(ui, spot, 112.0);
            ui.add_space(6.0);
            self.way_back(ui);
            open
        })
        .inner
    }
}

/// A picture with a few words, in the middle. Gives where whatever goes under it starts.
fn emblem(ui: &egui::Ui, whole: Rect, which: Glyph, title: &str, about: &str) -> f32 {
    let middle = pos2(whole.center().x, whole.center().y - 96.0);
    let badge = Rect::from_center_size(middle, Vec2::splat(60.0));
    ui.painter().rect_filled(badge, CornerRadius::same(17), surface_color().lerp_to_gamma(Color32::WHITE, 0.05));
    glyph(ui.painter(), which, badge.shrink(16.0), look().text);
    ui.painter().text(middle + vec2(0.0, 58.0), Align2::CENTER_CENTER, title, bold(18.0), look().text);
    ui.painter().text(middle + vec2(0.0, 82.0), Align2::CENTER_CENTER, about, medium(13.0), look().quiet);
    middle.y + 108.0
}
