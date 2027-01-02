//! What the popup's list looks like and how it moves: the two titles, the passwords, the codes, and the glass bar over them. What
//! pressing something does is next door, in app.rs.

use super::{
    look::{Sign, sign},
    settings::{surface_color, glyph},
    *,
};
use egui::{Id, Painter, Pos2, Response};

pub const COPIED: Color32 = Color32::from_rgb(0x7F, 0xDC, 0xA0);
/// How long the rows take to come in after the popup opens, and when that can first be seen.
const ARRIVE: f32 = 0.18;
const UNSEEN: Duration = Duration::from_millis(if cfg!(all(windows, not(test))) { 90 } else { 0 });

/// Between the popup's edges and everything in it.
pub const SIDE: f32 = 10.0;
/// How high the titles are, and the bar.
pub const HEAD: f32 = 48.0;
fn header_height() -> f32 { if crate::integrated() { 90.0 } else { HEAD } }
const BAR: f32 = 36.0;
/// The bar with as much room over it as under it.
const FOOT: f32 = BAR + 2.0 * SIDE;
pub const ROUND: u8 = 13;
const ACROSS: usize = 3;
pub const TILE: f32 = 80.0;
pub const BETWEEN_TILES: f32 = 8.0;
pub const CODE: f32 = 58.0;
/// The same with whose it is under the name.
pub const CODE_FOR: f32 = 70.0;
const BETWEEN_CODES: f32 = 7.0;
/// The end of a row, which opens it.
const OPENS: f32 = 38.0;
const RED: Color32 = Color32::from_rgb(0xF8, 0x71, 0x71);
/// Where a coloured card ends up, whatever colour it starts with.
/// For a logo in no colour at all.
const GREY: Color32 = Color32::from_rgb(0x9A, 0xA0, 0xA6);

#[derive(Clone, Copy, PartialEq)]
enum Form {
    List,
    Tiles,
    Codes,
}


/// Where everything in the list goes.
pub struct Plan {
    kind: Form,
    count: usize,
    /// How far down each line is, and how high.
    lines: Vec<(f32, f32)>,
    /// How much of it can be seen at once.
    view: f32,
}

impl Plan {
    /// `high` is how high each of them is.
    fn new(kind: Form, high: impl ExactSizeIterator<Item = f32>, view: f32) -> Self {
        let (across, between) = match kind {
            Form::List => (1, 0.0),
            Form::Tiles => (ACROSS, BETWEEN_TILES),
            Form::Codes => (1, BETWEEN_CODES),
        };
        let (count, mut down) = (high.len(), 0.0);
        let mut lines = Vec::new();
        for high in high.step_by(across) {
            lines.push((down, high));
            down += high + between;
        }
        // The compact list ends at its last complete row. No partial code or
        // tile peeks out where the floating search bar used to cover it.
        let view = if crate::integrated() {
            lines.iter().map(|(top, high)| top + high).take_while(|bottom| *bottom <= view).last().unwrap_or(view)
        } else { view };
        Self { kind, count, lines, view }
    }

    pub fn across(&self) -> usize {
        if self.kind == Form::Tiles { ACROSS } else { 1 }
    }

    fn tall(&self) -> f32 {
        self.lines.last().map_or(0.0, |(top, high)| top + high)
    }

    /// The first line that's no further up than this once it's at the top.
    fn from(&self, up: f32) -> usize {
        self.lines.iter().position(|(top, _)| *top >= up).unwrap_or(self.lines.len().saturating_sub(1))
    }

    /// The most lines that can be scrolled away.
    fn furthest(&self) -> usize {
        self.from(self.tall() - self.view)
    }

    /// How far up it all is once that many are.
    fn up(&self, scrolled: usize) -> f32 {
        self.lines.get(scrolled).map_or(0.0, |(top, _)| *top).min((self.tall() - self.view).max(0.0))
    }

    /// The nearest there is to `scrolled` with the whole of `selected` in view.
    pub fn reach(&self, scrolled: usize, selected: usize) -> usize {
        let line = selected / self.across();
        let Some((top, high)) = self.lines.get(line) else { return 0 };
        scrolled.clamp(self.from(top + high - self.view).min(line), line).min(self.furthest())
    }

    /// The nearest to `selected` that's wholly in view.
    fn within(&self, scrolled: usize, selected: usize) -> usize {
        let up = self.up(scrolled);
        let first = self.from(up);
        let last = self.lines.iter().rposition(|(top, high)| top + high <= up + self.view).unwrap_or(0).max(first);
        let line = (selected / self.across()).clamp(first, last);
        (line * self.across() + selected % self.across()).min(self.count.saturating_sub(1))
    }

    /// Where one is, from the top left corner of them all.
    fn spot(&self, at: usize) -> Rect {
        let across = self.across();
        let (top, high) = self.lines[at / across];
        let whole = WIDTH - 2.0 * SIDE;
        let wide = (whole - (across - 1) as f32 * BETWEEN_TILES) / across as f32;
        Rect::from_min_size(pos2((at % across) as f32 * (wide + BETWEEN_TILES), top), vec2(wide, high))
    }
}

/// How something in the list looks right now.
pub struct Pose {
    pub rect: Rect,
    /// How much of the highlight is there, and the same for what opens it.
    pub lit: f32,
    pub over: f32,
    pub copied: bool,
}

/// What's seen through the glass: a shape without its edges.
struct Blur {
    rect: Rect,
    /// How far its edges run out, across and down.
    soft: Vec2,
    colour: Color32,
    strength: f32,
}

impl Blur {
    fn at(&self, at: Pos2) -> f32 {
        let step = |far: f32, soft: f32| {
            let t = (far / soft + 0.5).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };
        self.strength * step(at.x - self.rect.min.x, self.soft.x) * step(self.rect.max.x - at.x, self.soft.x) * step(at.y - self.rect.min.y, self.soft.y) * step(self.rect.max.y - at.y, self.soft.y)
    }
}

impl App {
    /// A small button in the top right corner, that's only a drawing.
    pub(super) fn corner_button(ui: &egui::Ui, middle: Pos2, name: &str, draw: impl FnOnce(&Painter, Rect, Color32, f32)) -> bool {
        let rect = Rect::from_center_size(middle, Vec2::splat(30.0));
        let answer = ui.interact(rect, Id::unique(("corner", name)), Sense::click());
        answer.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
        let lit = tiles::over(ui, &answer);
        ui.painter().rect_filled(rect.shrink(1.0), CornerRadius::same(8), crate::app::overlay_ink((lit * 20.0) as u8));
        settings::ring(ui, rect.shrink(1.0), 8, &answer, look().text);
        // It has six teeth, so a sixth of a turn brings it back to where it was.
        let turn = motion::turn(ui.ctx(), answer.id.with("turn"), answer.hovered(), 0.4) / 6.0;
        draw(ui.painter(), Rect::from_center_size(middle, Vec2::splat(18.0)), look().quiet.lerp_to_gamma(look().text, 0.25 + 0.75 * lit), turn);
        answer.on_hover_text(name).clicked()
    }

    /// The two titles, and the buttons beside them.
    fn head(&mut self, ui: &egui::Ui, sheet: Rect, seen: Tab) {
        let middle = sheet.min.y + HEAD / 2.0;
        let mut x = sheet.min.x + SIDE;
        let mut pressed = None;
        let smooth = crate::integrated();
        let palette = look();
        let strip = Rect::from_min_size(sheet.min + vec2(SIDE, HEAD), vec2(sheet.width() - 2.0 * SIDE, 32.0));
        if smooth {
            glyph(ui.painter(), Glyph::Shield, Rect::from_center_size(pos2(x + 13.0, middle), Vec2::splat(18.0)), palette.accent);
            ui.painter().text(pos2(x + 29.0, middle), Align2::LEFT_CENTER, "Stash", bold(16.0), palette.text);
            ui.painter().rect_filled(strip, 12.0, palette.card);
        }
        for (tab, name) in [(Tab::Codes, "2FA"), (Tab::Passwords, "Passwords")] {
            let on = motion::turn(ui.ctx(), Id::unique(("title", name)), seen == tab, motion::SMOOTH);
            let text = ui.painter().layout_no_wrap(name.to_owned(), bold(if smooth { 12.5 } else { 15.0 }), Color32::PLACEHOLDER);
            let rect = if smooth {
                let width = (strip.width() - 9.0) / 2.0;
                let left = if tab == Tab::Codes { 3.0 } else { width + 6.0 };
                Rect::from_min_size(strip.min + vec2(left, 3.0), vec2(width, 26.0))
            } else { Rect::from_min_size(pos2(x, middle - 16.0), vec2(text.size().x + 20.0, 32.0)) };
            let answer = ui.interact(rect, Id::unique(("press title", name)), Sense::click());
            answer.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, seen == tab, name));
            let hover = tiles::over(ui, &answer);
            let ink = palette.quiet.lerp_to_gamma(palette.text, hover).lerp_to_gamma(if smooth { palette.text } else { palette.on_accent }, on);
            let fill = if smooth { palette.card.lerp_to_gamma(palette.raised, on.max(hover * 0.45)) }
                else { palette.panel.lerp_to_gamma(palette.raised, hover).lerp_to_gamma(palette.accent, on) };
            ui.painter().rect_filled(rect, 10.0, fill);
            settings::ring(ui, rect, 10, &answer, look().text);
            x = rect.max.x + 4.0;
            let mut start = rect.center() - text.size() * 0.5;
            if smooth {
                start.x += 10.0;
                let icon = if tab == Tab::Codes { Glyph::Clock } else { Glyph::Key };
                glyph(ui.painter(), icon, Rect::from_center_size(pos2(start.x - 13.0, rect.center().y), Vec2::splat(14.0)), ink);
            }
            ui.painter().galley(start, text, ink);
            if answer.clicked() && seen != tab {
                pressed = Some(tab);
            }
        }
        // The badge of a new version goes where the cog was.
        let right = sheet.max.x - 24.0 - notice::room(ui.ctx(), &self.updates);
        if smooth && Self::corner_button(ui, pos2(right - 31.0, middle), "Lock now", |p, r, ink, _| glyph(p, Glyph::Lock, r.shrink(1.0), ink)) {
            self.lock_now();
            return;
        }
        if Self::corner_button(ui, pos2(right, middle), "Settings", settings::cog) {
            #[cfg(all(windows, not(test)))]
            if platform::smooth_settings() {
                self.leave();
                return;
            }
            self.open_settings(Section::General);
            return;
        }
        if crate::integrated() && !self.unlocking() && (self.has_passwords() || !self.contents.accounts.is_empty()) {
            let open = self.searching;
            let label = if open { "Close search" } else { "Search" };
            let tools = if seen == Tab::Passwords && !self.logins().is_empty() { 93.0 } else { 62.0 };
            if Self::corner_button(ui, pos2(right - tools, middle), label, |p, r, ink, _| {
                glyph(p, if open { Glyph::Cross } else { Glyph::Find }, r, ink);
            }) {
                if open { self.close_search(); } else {
                    self.searching = true;
                    self.fresh = true;
                    ui.ctx().request_repaint();
                }
                return;
            }
            let codes = seen == Tab::Codes;
            if !open && Self::corner_button(ui, pos2(right - tools - 31.0, middle), if codes { "Add a code" } else { "Add a password" },
                |p, r, _, _| sign(p, Sign::Plus, r, look().accent, 0.0)) {
                self.add_one(codes);
                return;
            }
        }
        let there = motion::turn(ui.ctx(), Id::unique("changes look"), seen == Tab::Passwords && !self.logins().is_empty(), motion::QUICK);
        if there > 0.0 && seen == Tab::Passwords && !self.logins().is_empty() {
            let tiles = self.settings.tiles;
            let draw = |painter: &Painter, spot: Rect, ink: Color32, _| if tiles { glyph(painter, Glyph::Rows, spot, ink.gamma_multiply(there)) } else { four(painter, spot, ink.gamma_multiply(there)) };
            if Self::corner_button(ui, pos2(right - if smooth { 62.0 } else { 31.0 }, middle), if tiles { "Show as a list" } else { "Show as tiles" }, draw) && there == 1.0 {
                self.settings.tiles = !tiles;
                self.save_settings();
                (self.selected, self.scrolled) = (0, 0);
                self.come_in(0.0);
                self.moved = true;
            }
        }
        if let Some(tab) = pressed {
            self.turn_to(tab);
            self.moved = true;
        }
    }

    /// The other title, for the Tab key.
    pub fn next_tab(&mut self) {
        self.turn_to(if self.seen() == Tab::Codes { Tab::Passwords } else { Tab::Codes });
    }

    pub(super) fn turn_to(&mut self, tab: Tab) {
        self.come_in(if tab == Tab::Codes { -1.0 } else { 1.0 });
        self.tab = tab;
        (self.selected, self.scrolled, self.code_next) = (0, 0, None);
        self.problem.clear();
        self.forget_typed();
        self.fresh = true;
    }

    /// Another list takes the place of the one before: from the side that its title is on, or where it is.
    fn come_in(&mut self, side: f32) {
        self.side = side;
        motion::put(&self.ctx, Id::unique("list comes in"), if motion::calm() { 1.0 } else { 0.0 });
        motion::put(&self.ctx, Id::unique("list is up"), 0.0);
    }

    fn view(&self) -> f32 {
        // Enough for one of anything.
        (self.room() as f32 * ROW).max(TILE)
    }

    fn codes_plan<'a>(&self, rows: impl Iterator<Item = &'a Row>) -> Plan {
        let (mut count, mut high) = (0, CODE);
        for row in rows {
            count += 1;
            if high < CODE_FOR && !self.whose(row).is_empty() {
                // All of them are as high as the highest.
                high = CODE_FOR;
            }
        }
        Plan::new(Form::Codes, std::iter::repeat_n(high, count), self.view())
    }

    fn logins_plan(&self, count: usize) -> Plan {
        // While searching it's about telling them apart, so there it's always the list.
        let tiles = self.settings.tiles && self.query.trim().is_empty();
        let (kind, high) = if tiles { (Form::Tiles, TILE) } else { (Form::List, ROW) };
        Plan::new(kind, std::iter::repeat_n(high, count), self.view())
    }

    pub(super) fn plan(&self, tab: Tab, shown: &[Row]) -> Plan {
        if tab == Tab::Codes { self.codes_plan(shown.iter()) } else { self.logins_plan(shown.len()) }
    }

    /// What's there with nothing typed, by which the popup is as high on either page. Otherwise the titles would move from under
    /// the pointer.
    fn at_rest(&self) -> f32 {
        let codes = self.codes_plan(self.rows.iter().filter(|row| row.code.is_some()));
        let logins = self.logins_plan(self.contents.logins.max(self.logins().len()));
        codes.tall().max(logins.tall()).min(self.view())
    }

    pub(super) fn close_search(&mut self) {
        self.searching = false;
        self.query.clear();
        self.group = None;
        self.declined.clear();
        self.code_next = None;
        self.ctx.memory_mut(|m| m.surrender_focus(Id::unique("search")));
        (self.selected, self.scrolled, self.moved) = (0, 0, true);
    }

    pub fn list_page(&mut self, ui: &mut egui::Ui) {
        let sheet = Rect::from_min_size(ui.cursor().min - Vec2::splat(MARGIN), vec2(WIDTH, 0.0));
        let within = self.group;
        let shown = self.shown();
        let seen = self.seen();
        let unlocking = self.unlocking();
        if crate::integrated() && !unlocking && !self.searching && (self.has_passwords() || !self.contents.accounts.is_empty()) {
            let typed = ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Text(t) | egui::Event::Paste(t) if !t.is_empty())));
            if typed || self.group.is_some() || !self.query.is_empty() || ui.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::F)) {
                self.searching = true;
                self.fresh = true;
            }
        }
        let enter = self.keys(ui, &shown);
        if self.moved || self.in_settings {
            return;
        }
        self.head(ui, sheet, seen);
        if self.moved || self.in_settings {
            return;
        }
        let compact = crate::integrated();
        let expanded = self.searching && !unlocking && (self.has_passwords() || !self.contents.accounts.is_empty());
        let reveal = motion::turn(ui.ctx(), Id::unique("quick search"), expanded, motion::QUICK);
        let offset = if compact { motion::near(ui.ctx(), reveal * (BAR + SIDE)) } else { 0.0 };
        let top = sheet.min.y + header_height() + offset;
        let inside = Rect::from_min_max(pos2(sheet.min.x + SIDE, top), pos2(sheet.max.x - SIDE, f32::INFINITY));
        let resting = self.query.trim().is_empty() && self.group.is_none() && self.wants_code().is_none();
        let nothing = !self.has_passwords() && self.contents.accounts.is_empty();

        if unlocking {
            // As high as the codes are, with the chest in the middle of it.
            let whole = self.at_rest().max(DOOR) + FOOT - SIDE;
            let mut room = ui.new_child(egui::UiBuilder::new().max_rect(inside.with_min_y(top + ((whole - DOOR) * 0.42).max(0.0) - 10.0)));
            self.unlock_box(&mut room);
            let down = room.min_rect().max.y.max(top + whole);
            self.took(ui, sheet, down + SIDE);
            return;
        }

        let plan = self.plan(seen, &shown);
        let turned = ui.input(|i| i.smooth_scroll_delta().y + self.wheel);
        self.wheel = turned % PER_ROW;
        let rows = (turned / PER_ROW) as isize;
        self.scrolled = self.scrolled.saturating_add_signed(-rows).min(plan.furthest());
        if rows != 0 {
            // Enter only ever takes something that can be seen.
            self.selected = plan.within(self.scrolled, self.selected);
        }
        self.selected = self.selected.min(shown.len().saturating_sub(1));

        let mut body = if resting && (!compact || shown.is_empty()) { self.at_rest() } else { plan.tall().min(plan.view) };
        // What there is besides the list goes under it.
        let start = top + if shown.is_empty() { 0.0 } else { body + 4.0 };
        let mut under = ui.new_child(egui::UiBuilder::new().max_rect(inside.with_min_y(start)));
        self.extras(&mut under, &shown, seen, resting);
        if self.moved || self.in_settings {
            return;
        }
        let extra = under.min_rect().max.y - start;
        if shown.is_empty() {
            body = body.max(extra);
        } else if extra > 0.0 {
            body += 4.0 + extra;
        }
        let bottom = top + body + if nothing || compact { SIDE } else { FOOT };
        let under_glass = !compact && extra <= 0.0;
        self.took(ui, sheet, bottom);
        let sheet = sheet.with_max_y(bottom);

        let blurs = self.rows(ui, sheet.with_min_y(sheet.min.y + offset), &shown, &plan, under_glass);
        if self.moved || self.in_settings {
            return;
        }
        if nothing {
            return;
        }
        let y = if compact { sheet.min.y + header_height() } else { bottom - SIDE - BAR };
        let bar = Rect::from_min_size(pos2(sheet.min.x + SIDE, y), vec2(sheet.width() - 2.0 * SIDE, BAR));
        let before = self.query.clone();
        if !compact {
            self.bar(ui, bar, &blurs, seen);
        } else if expanded {
            let mut field = ui.new_child(egui::UiBuilder::new().max_rect(bar));
            field.set_clip_rect(ui.clip_rect().intersect(bar.with_max_y(y + offset)));
            self.bar(&mut field, bar, &[], seen);
        }
        if self.in_settings {
            return;
        }
        if self.query != before && self.group.is_none() && self.query.trim() != self.declined {
            self.declined.clear();
            // A whole group name is all it takes.
            if let Some(at) = groups::typed(&self.contents.groups, &self.query) {
                self.group = Some(at);
                self.query.clear();
                self.fresh = true;
            }
        }
        if self.query != before || self.group != within {
            (self.selected, self.scrolled, self.code_next) = (0, 0, None);
            motion::put(ui.ctx(), Id::unique("list is up"), 0.0);
            // What's above the bar is from before that, and maybe of another height. It's drawn once more, before anyone sees it.
            self.moved = true;
        }
        // Only now, as what was typed may have come together with the Enter after it.
        if let Some(take) = enter {
            let shown = self.shown();
            self.take_row(&shown, take);
        }
    }

    /// Tells egui, and so the window, how far down the popup goes.
    pub(super) fn took(&self, ui: &mut egui::Ui, sheet: Rect, bottom: f32) {
        ui.allocate_rect(Rect::from_min_max(sheet.min + Vec2::splat(MARGIN), pos2(sheet.max.x - MARGIN, bottom - MARGIN)), Sense::hover());
    }

    /// Everything in view, on its way to where it belongs. What's pressed is always where they're going. Gives what can be seen of
    /// it through the glass.
    fn rows(&mut self, ui: &mut egui::Ui, sheet: Rect, shown: &[Row], plan: &Plan, under_glass: bool) -> Vec<Blur> {
        let ctx = ui.ctx().clone();
        let mut blurs = Vec::new();
        if shown.is_empty() {
            return blurs;
        }
        let (left, top) = (sheet.min.x + SIDE, sheet.min.y + header_height());
        let come = motion::follow(&ctx, Id::unique("list comes in"), 1.0, motion::SMOOTH);
        let up = plan.up(self.scrolled);
        let here = motion::near(&ctx, motion::follow(&ctx, Id::unique("list is up"), up, 0.12));
        let aside = vec2(motion::near(&ctx, self.side * 14.0 * (1.0 - come)), 0.0);
        let view = Rect::from_min_max(pos2(sheet.min.x, top), pos2(sheet.max.x, top + plan.view.min(plan.tall())));
        // As far as it's drawn: down to the edge of the popup, if the glass is all that's in the way.
        let drawn = if under_glass { view.with_max_y(sheet.max.y) } else { view };
        let mut painter = ui.painter().with_clip_rect(drawn.intersect(ui.clip_rect()));
        painter.multiply_opacity(come);
        let mut touch = ui.new_child(egui::UiBuilder::new().max_rect(view));
        touch.set_clip_rect(view.intersect(ui.clip_rect()));

        if plan.kind == Form::List {
            let sheet = Rect::from_min_size(pos2(left, top - here) + aside, vec2(WIDTH - 2.0 * SIDE, plan.tall()));
            let mut painter = painter.clone();
            painter.multiply_opacity(self.arriving(0));
            painter.rect_filled(sheet, CornerRadius::same(ROUND), surface_color());
            blurs.push(Blur { rect: sheet, soft: Vec2::splat(18.0), colour: surface_color(), strength: 1.0 });
        }
        let mut soonest = Duration::MAX;
        let mut lit_before = 0.0;
        for (at, row) in shown.iter().enumerate() {
            let home = plan.spot(at).translate(vec2(left, top));
            let (goes, rect) = (home.translate(vec2(0.0, -up)), home.translate(vec2(0.0, -here) + aside));
            let near = |rect: Rect| rect.max.y > drawn.min.y && rect.min.y < drawn.max.y;
            if !near(goes) && !near(rect) {
                continue;
            }
            let key = row.key();
            let id = Id::unique(("row", &key, plan.kind as u8));
            // A sliver of one can't be pressed.
            let can = goes.intersect(view).height() > 14.0;
            let (mut press, mut opens) = (None, None);
            if can {
                let spot = match plan.kind {
                    Form::List => goes.with_min_x(goes.max.x - OPENS),
                    Form::Tiles => Rect::from_min_max(pos2(goes.max.x - 26.0, goes.min.y), pos2(goes.max.x, goes.min.y + 26.0)),
                    Form::Codes => Rect::NOTHING,
                };
                let answer = touch.interact(goes, id, Sense::click());
                let said = if plan.kind == Form::Codes { format!("Copy the {} code", row.name) } else { format!("{} {}", row.name, row.user) };
                answer.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &said));
                if spot.is_positive() {
                    let answer = touch.interact(spot, id.with("opens"), Sense::click());
                    answer.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Open {}", row.name)));
                    opens = Some(answer);
                }
                press = Some(answer);
            }
            let over = opens.as_ref().is_some_and(Response::hovered);
            let pointed = over || press.as_ref().is_some_and(Response::hovered);
            if pointed && ui.input(|i| i.pointer.delta() != Vec2::ZERO) {
                self.selected = at;
            }

            let line = at / plan.across() - self.scrolled.min(at / plan.across());
            let arrived = self.arriving(line);
            if arrived < 1.0 {
                ctx.request_repaint();
            }
            let mut painter = painter.clone();
            painter.multiply_opacity(arrived);
            let rect = rect.translate(vec2(0.0, motion::near(&ctx, 7.0 * (1.0 - arrived))));
            let copied = self.copied.as_ref().is_some_and(|(what, _)| *what == key);
            let pose = Pose {
                rect,
                lit: motion::turn(&ctx, id.with("lit"), self.selected == at, motion::QUICK),
                over: motion::turn(&ctx, id.with("over"), over || (plan.kind == Form::Tiles && pointed), motion::QUICK),
                copied,
            };
            let lit = pose.lit;
            let picture = row.icon.and_then(|icon| self.picture(&ctx, icon));
            let colour = self.logo_colour(row);
            match plan.kind {
                Form::List => {
                    let ends = (at == 0, at + 1 == shown.len());
                    raise(&painter, rect, ends, lit);
                    if at > 0 {
                        let ink = crate::app::look().track.gamma_multiply(1.0 - lit.max(lit_before));
                        painter.rect_filled(Rect::from_min_size(rect.min + vec2(52.0, 0.0), vec2(rect.width() - 52.0, 1.0)), CornerRadius::ZERO, ink);
                    }
                    draw_row(&painter, row, &pose, picture.as_ref(), self.under_popup(row));
                    blurs.push(Blur { rect: Rect::from_center_size(rect.left_center() + vec2(26.0, 0.0), Vec2::splat(26.0)), soft: Vec2::splat(22.0), colour, strength: 0.75 });
                    blurs.push(Blur { rect: Rect::from_center_size(rect.left_center() + vec2(100.0, -8.0), vec2(90.0, 8.0)), soft: Vec2::splat(18.0), colour: Color32::WHITE, strength: 0.22 });
                }
                Form::Tiles => {
                    draw_tile(&painter, row, &pose, picture.as_ref(), &if self.has_twin(row) { self.whose(row) } else { String::new() });
                    blurs.push(Blur { rect, soft: Vec2::splat(18.0), colour: surface_color().lerp_to_gamma(crate::app::look().raised, lit), strength: 1.0 });
                    blurs.push(Blur { rect: Rect::from_center_size(rect.center() - vec2(0.0, 11.0), Vec2::splat(28.0)), soft: Vec2::splat(22.0), colour, strength: 0.75 });
                }
                Form::Codes => {
                    let Some(account) = row.code.and_then(|at| self.account(at)) else { continue };
                    let wanted = self.copied.is_none() && self.wants_code() == Some(&key);
                    let covered = self.settings.hide_codes && !wanted && !pointed;
                    if self.window.visible() && near(goes) {
                        soonest = soonest.min(due(account));
                    }
                    draw_code(&painter, row, &pose, picture.as_ref(), colour, account, covered, &self.whose(row));
                    blurs.push(Blur { rect, soft: Vec2::splat(18.0), colour: crate::app::look().track, strength: 1.0 });
                    blurs.push(Blur { rect: Rect::from_min_max(rect.min - vec2(150.0, 0.0), pos2(rect.center().x - 20.0, rect.max.y)), soft: vec2(240.0, 18.0), colour: surface_color().lerp_to_gamma(colour, 0.40), strength: 1.0 });
                }
            }
            lit_before = lit;

            let (Some(press), true) = (press, self.copied.is_none()) else { continue };
            // While they're still coming from far, another one is under the mouse.
            let still = (here - up).abs() < ROW / 2.0;
            if press.secondary_clicked() || opens.as_ref().is_some_and(|o| o.clicked() || o.secondary_clicked()) {
                self.open_row(row);
                return blurs;
            } else if press.clicked() && still {
                if plan.kind == Form::Codes { self.copy_code(row) } else { self.copy_password(row) }
            }
        }
        if soonest < Duration::MAX {
            ctx.request_repaint_after(soonest);
        }

        if under_glass && plan.tall() > plan.view {
            // It gets darker towards the edge.
            veil(ui.painter(), Rect::from_min_max(pos2(sheet.min.x, sheet.max.y - FOOT + 4.0), sheet.max), 0.0, 0.88);
        }
        let above = motion::turn(&ctx, Id::unique("some are above"), up > 0.0, motion::QUICK);
        if above > 0.0 {
            veil(ui.painter(), Rect::from_min_size(pos2(sheet.min.x, top), vec2(WIDTH, 7.0)), above, 0.0);
        }
        blurs
    }

    /// Everything about one of them, on a page of its own.
    pub(super) fn open_row(&mut self, row: &Row) {
        // The list may only be showing its other half.
        let whole = self.rows.iter().find(|r| r.key() == row.key()).unwrap_or(row).clone();
        self.go(Page::Login(Box::new(whole)));
    }

    /// Who a code or a password is for: its username, or else what else is known to tell it by.
    pub(super) fn whose(&self, row: &Row) -> String {
        if self.settings.few_names && !self.has_twin(row) {
            return String::new();
        }
        let own = self.under(row);
        if !own.is_empty() {
            return own.to_owned();
        }
        // Found by its place: what a code is known by is worked out from its key, which is too much to do for every one of them.
        let code = row.code.or_else(|| self.rows.iter().find(|other| other.ids == row.ids)?.code);
        let named = code.and_then(|at| self.account(at)).map(|a| self.shortened(&a.name).to_owned());
        let site = || self.logins().iter().find(|l| row.ids.contains(&l.id)).filter(|_| self.has_twin(row)).map(|l| stash::site::short(&l.url));
        named.filter(|name| !name.is_empty()).or_else(site).unwrap_or_default()
    }

    /// Another one has the same name.
    pub(super) fn has_twin(&self, row: &Row) -> bool {
        self.rows.iter().any(|other| other.name == row.name && other.key() != row.key())
    }

    /// The colour its logo is remembered by.
    pub(super) fn logo_colour(&mut self, row: &Row) -> Color32 {
        row.icon.map_or_else(|| Some(settings::own_colour(&row.name)), |icon| self.colour(icon)).unwrap_or(GREY)
    }

    /// How far a row has come in since the popup opened. Each starts a moment after the one above it.
    fn arriving(&self, at: usize) -> f32 {
        if motion::calm() {
            return 1.0;
        }
        let since = self.opened.elapsed().saturating_sub(UNSEEN).as_secs_f32() - at as f32 * 0.022;
        motion::ease(since / ARRIVE)
    }

    /// Searching and adding, on glass.
    fn bar(&mut self, ui: &mut egui::Ui, bar: Rect, blurs: &[Blur], seen: Tab) {
        let search = Id::unique("search");
        if crate::integrated() { ui.painter().rect_filled(bar, 12.0, look().card); }
        else { glass(ui.painter(), bar, blurs); }
        // Nothing under it gets what's meant for it.
        ui.interact(bar, Id::unique("bar"), Sense::click());
        let middle = bar.center().y;
        let mut from = bar.min.x + 38.0;
        let group = self.group.and_then(|at| self.contents.groups.get(at)).map(|g| (g.name.clone(), settings::tone(g.rgb())));
        if let Some((name, tone)) = &group {
            let ink = tone.lerp_to_gamma(Color32::WHITE, 0.55);
            // However long it is, there has to be room to type.
            let text = cut(ui.painter(), 120.0, name, bold(12.5), ink);
            let tag = Rect::from_min_size(pos2(bar.min.x + 6.0, middle - 12.0), vec2(text.size().x + 35.0, 24.0));
            let answer = ui.interact(tag, Id::unique("leave group"), Sense::click());
            answer.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Leave {name}")));
            let over = tiles::over(ui, &answer);
            ui.painter().rect_filled(tag, CornerRadius::same(12), look().panel.lerp_to_gamma(*tone, 0.36 + 0.10 * over));
            glyph(ui.painter(), Glyph::Folder, Rect::from_center_size(pos2(tag.min.x + 14.0, middle), Vec2::splat(13.0)), ink);
            ui.painter().galley(pos2(tag.min.x + 25.0, middle - text.size().y / 2.0), text, ink);
            settings::ring(ui, tag, 12, &answer, look().text);
            if answer.clicked() {
                self.leave_group();
                self.moved = true;
                return;
            }
            from = tag.max.x + 8.0;
        } else {
            glyph(ui.painter(), Glyph::Find, Rect::from_center_size(pos2(bar.min.x + 21.0, middle), Vec2::splat(14.0)), look().quiet.lerp_to_gamma(look().text, 0.3));
        }
        let end = bar.max.x - 41.0;
        ui.painter().rect_filled(Rect::from_center_size(pos2(motion::near(ui.ctx(), end) + 0.5, middle), vec2(1.0, 17.0)), CornerRadius::ZERO, crate::app::overlay_ink(42));

        // Before the box, so that it gets even what was typed while this was opening.
        if std::mem::take(&mut self.fresh) || ui.ctx().memory(|m| m.focused().is_none()) {
            ui.ctx().memory_mut(|m| m.request_focus(search));
        }
        let hint = if group.is_some() {
            ("Backspace leaves", look().quiet)
        } else if self.copied.is_none() && self.wants_code().is_some() {
            ("Enter copies its code", AMBER)
        } else {
            ("Search", look().quiet)
        };
        let spot = Rect::from_min_max(pos2(from, bar.min.y + 3.0), pos2(end - 6.0, bar.max.y - 3.0));
        if self.query.is_empty() {
            // Beside the cursor and not under it.
            ui.painter().text(pos2(from + 4.0, middle), Align2::LEFT_CENTER, hint.0, medium(13.5), hint.1);
        }
        ui.put(spot, egui::TextEdit::singleline(&mut self.query).id(search).font(medium(14.0)).frame(egui::Frame::NONE).desired_width(spot.width()).align(Align2::LEFT_CENTER));
        look::cursor_inside(ui.ctx(), search, &self.query);

        let codes = seen == Tab::Codes;
        let plus = Rect::from_min_max(pos2(end + 3.0, bar.min.y + 3.0), bar.max - vec2(3.0, 3.0));
        let answer = ui.interact(plus, Id::unique("plus"), Sense::click());
        let name = if codes { "Add a code" } else { "Add a password" };
        answer.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
        let over = tiles::over(ui, &answer);
        let round = CornerRadius { nw: 6, sw: 6, ne: 15, se: 15 };
        ui.painter().rect_filled(plus, round, crate::app::overlay_ink((22.0 * over) as u8));
        settings::ring(ui, plus, 13, &answer, look().text);
        ui.painter().rect_filled(plus.shrink(3.0), 9, look().accent);
        sign(ui.painter(), Sign::Plus, Rect::from_center_size(pos2(bar.max.x - 21.0, middle), Vec2::splat(18.0)), look().on_accent, 0.0);
        if answer.on_hover_text(name).clicked() {
            self.add_one(codes);
        }
    }

    /// The form for a new password or a new code, in the settings.
    pub fn add_one(&mut self, code: bool) {
        self.open_settings(if code { Section::Codes } else { Section::Passwords });
        // Something there may not be saved yet, and that comes first.
        if matches!(self.page, Page::Settings) {
            if code { self.new_code(None) } else { self.new_entry() }
        }
    }

    /// What there is to say or to press besides the list.
    fn extras(&mut self, ui: &mut egui::Ui, shown: &[Row], seen: Tab, resting: bool) {
        let typed = self.query.trim().to_owned();
        let locked = self.has_passwords() && self.passwords.is_none();
        if let Some(name) = self.group.and_then(|at| self.contents.groups.get(at)).map(|g| g.name.clone()) {
            if shown.is_empty() {
                let text = if !typed.is_empty() {
                    "Nothing matches".to_owned()
                } else if locked {
                    "Unlock passwords to see what's in it".to_owned()
                } else {
                    format!("Nothing in {name} yet")
                };
                nothing(ui, &text);
            }
        } else if !typed.is_empty() {
            let hints = groups::hints(&self.contents.groups, &self.query);
            if shown.is_empty() && hints.is_empty() {
                let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), if locked || (self.passwords.is_some() && self.tab() != Tab::Codes) { welcome::WIDE } else { 0.0 }), Sense::hover());
                if locked {
                    if welcome::wide(ui, rect, Glyph::Lock, "Unlock passwords", "To look through them too") {
                        self.note = None;
                        self.go(Page::Unlock);
                        return;
                    }
                } else if rect.height() > 0.0 {
                    if welcome::wide(ui, rect, Glyph::Key, &format!("Save a password for {typed}"), "Nothing matches") {
                        self.open_settings(Section::Passwords);
                        // Something there may not be saved yet, and that comes first.
                        if matches!(self.page, Page::Settings) {
                            self.new_entry_for(typed);
                        }
                        return;
                    }
                } else {
                    nothing(ui, "Nothing matches");
                }
            }
            // Groups this could become. Clicking works too, but typing on is enough.
            for at in hints {
                let (name, tone) = (self.contents.groups[at].name.clone(), settings::tone(self.contents.groups[at].rgb()));
                let (rect, answer) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::click());
                answer.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Open the group {name}")));
                ui.painter().rect_filled(rect, CornerRadius::same(ROUND), surface_color().lerp_to_gamma(crate::app::look().raised, tiles::over(ui, &answer)));
                glyph(ui.painter(), Glyph::Folder, Rect::from_center_size(pos2(rect.min.x + 26.0, rect.center().y), Vec2::splat(15.0)), tone);
                line(ui.painter(), pos2(rect.min.x + 52.0, rect.center().y - 8.5), 210.0, &format!("{name} group"), medium(13.5), look().text);
                if answer.clicked() {
                    self.group = Some(at);
                    self.query.clear();
                    (self.selected, self.scrolled, self.fresh, self.moved) = (0, 0, true, true);
                    return;
                }
            }
        } else if resting && shown.is_empty() {
            self.offers(ui, seen == Tab::Codes);
            if self.moved || self.in_settings {
                return;
            }
        }
        self.draw_note(ui);
        self.noted = true;
    }
}

/// A few words where the list would be.
fn nothing(ui: &mut egui::Ui, text: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(ROUND), surface_color());
    let text = cut(ui.painter(), rect.width() - 24.0, text, medium(13.0), look().quiet);
    ui.painter().galley(rect.center() - text.size() / 2.0, text, look().quiet);
}

/// How high the chest and the box under it are.
const DOOR: f32 = 124.0;

/// The highlight of a row, growing from its middle.
pub fn raise(painter: &Painter, rect: Rect, (first, last): (bool, bool), lit: f32) {
    if lit <= 0.0 {
        return;
    }
    let off = 1.0 - lit;
    let corner = |end: bool| if end { ROUND } else { (off * 10.0) as u8 };
    let (top, bottom) = (corner(first), corner(last));
    painter.rect_filled(rect.shrink2(vec2(rect.width() * 0.04, rect.height() * 0.16) * off), CornerRadius { nw: top, ne: top, sw: bottom, se: bottom }, crate::app::look().raised.gamma_multiply(lit));
}

/// "Copied" with its tick, ending at `end`. Comes and goes by itself. Gives how much of it is there.
fn say_copied(painter: &Painter, end: Pos2, key: &str, copied: bool) -> f32 {
    let on = motion::turn(painter.ctx(), Id::unique(("said copied", key)), copied, motion::SMOOTH);
    if on > 0.0 {
        let mut painter = painter.clone();
        painter.multiply_opacity(on);
        let start = painter.text(end + vec2(8.0 * (1.0 - on), 0.0), Align2::RIGHT_CENTER, "Copied", bold(13.0), COPIED).min.x;
        tick(&painter, Rect::from_center_size(pos2(start - 12.0, end.y), Vec2::splat(15.0)), on);
    }
    on
}

/// One password in the list. The settings show what it looks like with it, which goes for the tile and the code as well.
pub fn draw_row(painter: &Painter, row: &Row, pose: &Pose, picture: Option<&egui::TextureHandle>, below: &str) {
    let (rect, look) = (pose.rect, look());
    let middle = rect.center().y;
    settings::logo(painter, Rect::from_center_size(pos2(rect.min.x + 26.0, middle), Vec2::splat(28.0)), picture, &row.name);
    let said = say_copied(painter, pos2(rect.max.x - 14.0, middle), &row.key(), pose.copied);
    let way = pos2(rect.max.x - 19.0, middle);
    if said < 1.0 {
        painter.rect_filled(Rect::from_center_size(way, Vec2::splat(28.0)), CornerRadius::same(8), crate::app::overlay_ink((pose.over * 22.0) as u8));
        glyph(painter, Glyph::Right, Rect::from_center_size(way + vec2(pose.over, 0.0), Vec2::splat(12.0)), crate::app::look().quiet.lerp_to_gamma(look.text, pose.lit).gamma_multiply(1.0 - said));
    }
    let start = rect.min.x + 52.0;
    let room = rect.max.x - start - if pose.copied { 92.0 } else { 40.0 };
    // "Epic Games (main)": what's in the brackets tells it from the others, so if there's no room it goes below.
    let (mut name, mut below) = (row.name.as_str(), std::borrow::Cow::from(below));
    if let Some((first, inside)) = name.strip_suffix(')').and_then(|rest| rest.rsplit_once(" ("))
        && painter.layout_no_wrap(name.to_owned(), bold(14.0), look.text).size().x > room
    {
        name = first;
        below = if below.is_empty() { inside.to_owned().into() } else { format!("{inside} · {below}").into() };
    }
    let top = if below.is_empty() { middle - 8.5 } else { rect.min.y + 8.5 };
    line(painter, pos2(start, top), room, name, bold(14.0), look.text);
    let below = cut_middle(painter, room, &below, medium(12.0));
    line(painter, pos2(start, rect.min.y + 28.0), room, &below, medium(12.0), look.quiet);
}

/// One password as a tile: its logo and its name, and who it's for if that's all there is to tell it by.
pub fn draw_tile(painter: &Painter, row: &Row, pose: &Pose, picture: Option<&egui::TextureHandle>, twin: &str) {
    let (rect, look) = (pose.rect, look());
    painter.rect_filled(rect, CornerRadius::same(ROUND), surface_color());
    raise(painter, rect, (true, true), pose.lit);
    let on = motion::turn(painter.ctx(), Id::unique(("tile copied", row.key())), pose.copied, motion::SMOOTH);
    let up = if twin.is_empty() { 0.0 } else { 6.0 };
    let middle = pos2(rect.center().x, rect.min.y + 30.0 - up * 0.7);
    let name = pos2(rect.center().x, rect.min.y + 59.0 - up);
    let write = |painter: &Painter, at: Pos2, text: &str, font: FontId, ink: Color32| {
        // A little smaller rather than cut off.
        let room = rect.width() - 8.0;
        let small = FontId::new(font.size * 0.92, font.family.clone());
        let font = if painter.layout_no_wrap(text.to_owned(), font.clone(), ink).size().x > room { small } else { font };
        let text = cut(painter, room, text, font, ink);
        painter.galley(at - text.size() / 2.0, text, ink);
    };
    if on < 1.0 {
        let mut painter = painter.clone();
        painter.multiply_opacity((1.0 - 2.0 * on).max(0.0));
        let logo = Rect::from_center_size(middle, Vec2::splat(30.0 - up * 0.5));
        look::big_logo(&painter, logo, picture, &row.name);
        write(&painter, name, &row.name, bold(11.5), look.text.lerp_to_gamma(look.quiet, 0.12));
        if !twin.is_empty() {
            let below = cut_middle(&painter, rect.width() - 12.0, twin, medium(10.5));
            write(&painter, name + vec2(0.0, 14.0), &below, medium(10.5), look.quiet);
        }
        glyph(&painter, Glyph::Right, Rect::from_center_size(pos2(rect.max.x - 12.0, rect.min.y + 13.0), Vec2::splat(10.0)), look.text.gamma_multiply(0.75 * pose.over));
    }
    if on > 0.0 {
        let mut painter = painter.clone();
        painter.multiply_opacity(on);
        tick(&painter, Rect::from_center_size(middle, Vec2::splat(30.0)), on);
        write(&painter, name, "Copied", bold(11.5), COPIED);
    }
}

/// One code, on a card in the colour of its logo, with whose it is under the name.
#[allow(clippy::too_many_arguments)]
pub fn draw_code(painter: &Painter, row: &Row, pose: &Pose, picture: Option<&egui::TextureHandle>, colour: Color32, account: &Account, covered: bool, whose: &str) {
    let (rect, look) = (pose.rect, look());
    if crate::integrated() {
        painter.rect_filled(rect, 14.0, look.card.lerp_to_gamma(look.raised, pose.lit));
    } else {
        coloured(painter, rect, colour, 0.34 + 0.08 * pose.lit, look.track.lerp_to_gamma(look.raised, pose.lit));
    }
    let middle = rect.center().y;
    settings::logo(painter, Rect::from_center_size(pos2(rect.min.x + 28.0, middle), Vec2::splat(30.0)), picture, &row.name);
    let said = say_copied(painter, pos2(rect.max.x - 14.0, middle), &row.key(), pose.copied);
    if said < 1.0 {
        ring(painter, pos2(rect.max.x - 26.0, middle), account, 1.0 - said);
    }
    let start = rect.min.x + 55.0;
    let room = rect.max.x - start - if pose.copied { 92.0 } else { 50.0 };
    if whose.is_empty() {
        line(painter, pos2(start, middle - 20.0), room, &row.name, bold(11.5), look.text);
        digits(painter, pos2(start, middle + 7.5), account, covered, 20.0);
    } else {
        line(painter, pos2(start, middle - 26.0), room, &row.name, bold(11.5), look.text);
        line(painter, pos2(start, middle - 11.5), room, &cut_middle(painter, room, whose, medium(11.5)), medium(11.5), look.quiet.lerp_to_gamma(look.text, 0.45));
        digits(painter, pos2(start, middle + 15.0), account, covered, 20.0);
    }
}

/// The card of a code without its numbers, up to `end`: its colour, its logo and whose it is.
#[allow(clippy::too_many_arguments)]
pub fn code_for(painter: &Painter, rect: Rect, lit: f32, picture: Option<&egui::TextureHandle>, colour: Color32, row: &Row, whose: &str, end: f32) {
    coloured(painter, rect, colour, 0.34 + 0.08 * lit, crate::app::look().track.lerp_to_gamma(crate::app::look().raised, lit));
    settings::logo(painter, Rect::from_center_size(rect.left_center() + vec2(28.0, 0.0), Vec2::splat(30.0)), picture, &row.name);
    let start = rect.min.x + 55.0;
    let whose = if whose.is_empty() { row.name.clone() } else { cut_middle(painter, end - start, whose, medium(12.0)) };
    line(painter, pos2(start, rect.center().y - 21.0), end - start, &whose, medium(12.0), look().quiet.lerp_to_gamma(look().text, 0.45));
}

/// A card that goes from one colour at its left to a plain one, with everything in it as it is.
pub fn coloured(painter: &Painter, rect: Rect, colour: Color32, strength: f32, plain: Color32) {
    let from = surface_color().lerp_to_gamma(colour, strength);
    // A little downhill, as if lit from the top left.
    let shade = |at: Pos2| from.lerp_to_gamma(plain, (((at.x - rect.min.x) + (at.y - rect.min.y) * 0.18) / (rect.width() * 0.9)).clamp(0.0, 1.0));
    let mut edge = Vec::new();
    egui::epaint::tessellator::path::rounded_rectangle(&mut edge, egui::epaint::RoundedRect::new(rect.shrink(0.5), f32::from(ROUND)));
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.center(), shade(rect.center()));
    for (i, at) in edge.iter().enumerate() {
        mesh.colored_vertex(*at, shade(*at));
        mesh.add_triangle(0, i as u32 + 1, (i as u32 + 1) % edge.len() as u32 + 1);
    }
    painter.add(mesh);
    // A mesh has no soft edge of its own.
    painter.rect_stroke(rect, CornerRadius::same(ROUND), Stroke::new(1.0, from.lerp_to_gamma(plain, 0.6).gamma_multiply(0.7)), egui::StrokeKind::Inside);
}

/// The popup's own colour, coming or going from top to bottom.
fn veil(painter: &Painter, rect: Rect, over: f32, under: f32) {
    let mut mesh = egui::Mesh::default();
    for (y, much) in [(rect.min.y, over), (rect.max.y, under)] {
        mesh.colored_vertex(pos2(rect.min.x, y), look().panel.gamma_multiply(much));
        mesh.colored_vertex(pos2(rect.max.x, y), look().panel.gamma_multiply(much));
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 2, 3);
    painter.add(mesh);
}

/// A bar of glass with round ends. What's under it shines through without its edges, brightest at the top.
fn glass(painter: &Painter, bar: Rect, blurs: &[Blur]) {
    const ENDS: usize = 9;
    const DOWN: usize = 10;
    let round = bar.height() / 2.0;
    let mut across: Vec<(f32, f32)> = (0..=ENDS).map(|i| (i as f32 / ENDS as f32 * std::f32::consts::FRAC_PI_2).sin_cos()).map(|(sin, cos)| (bar.min.x + round * (1.0 - cos), sin * round)).collect();
    let steps = ((bar.width() - 2.0 * round) / 6.0) as usize;
    let far = |i: usize| bar.min.x + round + (bar.width() - 2.0 * round) * i as f32 / steps as f32;
    across.extend((1..steps).map(|i| (far(i), round)));
    let ends: Vec<_> = across[..=ENDS].iter().rev().map(|(x, high)| (bar.max.x - (x - bar.min.x), *high)).collect();
    across.extend(ends);
    let close: Vec<&Blur> = blurs.iter().filter(|blur| blur.rect.expand2(blur.soft).intersects(bar)).collect();
    let mut mesh = egui::Mesh::default();
    for (i, (x, high)) in across.iter().enumerate() {
        for j in 0..=DOWN {
            let down = j as f32 / DOWN as f32;
            let at = pos2(*x, bar.center().y + high * (2.0 * down - 1.0) * 0.98);
            let mut ink = look().panel;
            for blur in &close {
                let much = blur.at(at);
                if much > 0.0 {
                    ink = ink.lerp_to_gamma(blur.colour, much);
                }
            }
            let light = 0.125 - 0.055 * (at.y - bar.min.y) / bar.height();
            mesh.colored_vertex(at, ink.lerp_to_gamma(Color32::from_rgb(0x1C, 0x1F, 0x21), 0.40).lerp_to_gamma(Color32::WHITE, light));
            if i > 0 && j > 0 {
                let here = (i * (DOWN + 1) + j) as u32;
                let before = here - (DOWN as u32 + 1);
                mesh.add_triangle(here, here - 1, before);
                mesh.add_triangle(here - 1, before, before - 1);
            }
        }
    }
    // It stands a little off what's under it.
    painter.add(egui::epaint::Shadow { offset: [0, 2], blur: 10, spread: 0, color: Color32::from_black_alpha(70) }.as_shape(bar, CornerRadius::same(round as u8)));
    painter.add(mesh);
    painter.rect_stroke(bar, CornerRadius::same(round as u8), Stroke::new(1.0, crate::app::overlay_ink(34)), egui::StrokeKind::Inside);
    let mut light = egui::Mesh::default();
    for (i, (x, strong)) in [(bar.min.x + round * 0.7, 0), (bar.min.x + round * 2.2, 40), (bar.max.x - round * 2.2, 40), (bar.max.x - round * 0.7, 0)].into_iter().enumerate() {
        light.colored_vertex(pos2(x, bar.min.y), crate::app::overlay_ink(strong));
        light.colored_vertex(pos2(x, bar.min.y + 1.0), crate::app::overlay_ink(strong));
        if i > 0 {
            let v = i as u32 * 2;
            light.add_triangle(v - 2, v - 1, v);
            light.add_triangle(v - 1, v, v + 1);
        }
    }
    painter.add(light);
}

/// Four tiles.
fn four(painter: &Painter, spot: Rect, ink: Color32) {
    let k = spot.width() / 24.0;
    for (x, y) in [(4.0, 4.0), (13.2, 4.0), (4.0, 13.2), (13.2, 13.2)] {
        painter.rect_stroke(Rect::from_min_size(spot.min + vec2(x, y) * k, Vec2::splat(6.8 * k)), 1.8 * k, Stroke::new(1.35, ink), egui::StrokeKind::Middle);
    }
}

/// The seconds a code has left, in a ring that empties with them.
pub fn ring(painter: &Painter, middle: Pos2, account: &Account, seen: f32) {
    const FAR: f32 = 11.0;
    const THICK: f32 = 2.3;
    let Some(period) = period(account).filter(|_| COUNTS_DOWN.get()) else { return };
    let time = now();
    let left = period as f32 - (time.as_secs() % period) as f32 - time.subsec_millis() as f32 / 1000.0;
    painter.circle_stroke(middle, FAR, Stroke::new(THICK, crate::app::overlay_ink(28).gamma_multiply(seen)));
    // It turns red when it had better be left alone.
    let hurry = left <= HURRY;
    paint::line(painter, &paint::arc(middle, FAR, 0.0, left / period as f32), false, THICK, if hurry { RED } else { AMBER }.gamma_multiply(seen));
    let ink = if hurry { RED } else { look().text };
    painter.text(middle, Align2::CENTER_CENTER, period - time.as_secs() % period, bold(10.0), ink.gamma_multiply(seen));
}

/// How long each code lasts, unless it's one that only works once.
fn period(account: &Account) -> Option<u64> {
    match account.kind {
        Kind::Counter { .. } => None,
        Kind::Steam => Some(30),
        Kind::Time { period } => Some(period),
    }
}

/// An account's code as it is now, from `start` on, rolling over to the next by itself. Whoever draws it asks for the next frame, going
/// by `due`.
pub fn digits(painter: &Painter, start: Pos2, account: &Account, covered: bool, size: f32) {
    let font = bold(size);
    let Some(period) = period(account) else {
        painter.text(start, Align2::LEFT_CENTER, "Get code", bold(size * 0.8), look().text);
        return;
    };
    let time = now();
    let into = (time.as_secs() % period) as f32 + time.subsec_millis() as f32 / 1000.0;
    let code = account.code_at(time.as_secs());
    let count = code.chars().count();
    let come = if into < ROLL && !motion::calm() { motion::ease(into / ROLL) } else { 1.0 };
    let before = if come < 1.0 { account.code_at(time.as_secs() - period) } else { code.clone() };
    let ink = look().text;
    let wide = |letter: char| painter.layout_no_wrap(letter.into(), font.clone(), ink).size().x;
    // Numbers are all as wide as a nought, so that they stand under one another.
    let nought = wide('0');
    let mut x = start.x;
    for (i, (letter, old)) in code.chars().zip(before.chars()).enumerate() {
        let room = if covered || letter.is_ascii_digit() { nought } else { wide(letter) + 0.5 };
        let middle = pos2(x + room / 2.0, start.y);
        if covered {
            painter.circle_filled(middle, size * 0.15, look().quiet.lerp_to_gamma(look().text, 0.3));
        } else if come < 1.0 && letter != old {
            let inside = painter.with_clip_rect(Rect::from_center_size(middle, vec2(room + 2.0, size * 1.25)).intersect(painter.clip_rect()));
            inside.text(middle - vec2(0.0, size * 1.1 * come), Align2::CENTER_CENTER, old, font.clone(), ink.gamma_multiply(1.0 - come));
            inside.text(middle + vec2(0.0, size * 1.1 * (1.0 - come)), Align2::CENTER_CENTER, letter, font.clone(), ink);
        } else {
            painter.text(middle, Align2::CENTER_CENTER, letter, font.clone(), ink);
        }
        x += room + if count.is_multiple_of(2) && i + 1 == count / 2 { size * 0.28 } else { 0.0 };
    }
}

/// A tick that's drawn as if by hand, `on` being how much of it is there.
pub fn tick(painter: &egui::Painter, spot: Rect, on: f32) {
    let at = |x: f32, y: f32| spot.min + vec2(x, y) * (spot.width() / 24.0);
    let (a, b, c) = (at(5.0, 12.8), at(10.0, 17.6), at(19.4, 7.2));
    let (down, up) = ((on / 0.35).min(1.0), ((on - 0.35) / 0.65).clamp(0.0, 1.0));
    let mut points = vec![a, a + (b - a) * down];
    if up > 0.0 {
        points.push(b + (c - b) * up);
    }
    painter.add(egui::Shape::line(points, Stroke::new(1.8, COPIED)));
}

thread_local! {
    /// Whether the boxes empty as the time runs out: a setting, kept here for everything that draws a code.
    static COUNTS_DOWN: Cell<bool> = const { Cell::new(true) };
}

pub fn count_down(on: bool) {
    COUNTS_DOWN.set(on);
}

/// The last seconds of a code, when it had better be left alone.
const HURRY: f32 = 5.0;
/// How long the numbers take to roll over to the next code.
const ROLL: f32 = 0.30;

/// When an account's code should be drawn again.
pub fn due(account: &Account) -> Duration {
    let period = match account.kind {
        Kind::Counter { .. } => return Duration::MAX,
        Kind::Steam => 30,
        Kind::Time { period } => period,
    };
    let time = now();
    let into = Duration::new(time.as_secs() % period, time.subsec_nanos());
    let left = Duration::from_secs(period) - into;
    if into.as_secs_f32() < ROLL && !motion::calm() {
        Duration::ZERO
    } else if COUNTS_DOWN.get() {
        left.min(Duration::from_millis(250))
    } else {
        // Only when it changes colour, and then when it changes.
        left.checked_sub(Duration::from_secs_f32(HURRY)).filter(|d| !d.is_zero()).unwrap_or(left)
    }
}

/// An account's code as it is now, ending at `end`, counting down and rolling over by itself. Gives where it starts.
/// Whoever draws it asks for the next frame, going by `due`.
pub fn code_boxes(painter: &egui::Painter, end: egui::Pos2, account: &Account, covered: bool) -> f32 {
    code_boxes_at(painter, end, account, covered, 1.0)
}

/// `grown` is how many times as large as in the list.
fn code_boxes_at(painter: &egui::Painter, end: egui::Pos2, account: &Account, covered: bool, grown: f32) -> f32 {
    let period = match account.kind {
        Kind::Counter { .. } => return painter.text(end, Align2::RIGHT_CENTER, "Get code", bold(13.5), look().accent).min.x,
        Kind::Steam => 30,
        Kind::Time { period } => period,
    };
    let time = now();
    let into = (time.as_secs() % period) as f32 + time.subsec_millis() as f32 / 1000.0;
    let left = period as f32 - into;
    let hurry = left <= HURRY;
    let full = if COUNTS_DOWN.get() { left / period as f32 } else { 1.0 };
    let code = account.code_at(time.as_secs());
    if covered {
        boxes(painter, end, &"•".repeat(code.len()), full, hurry, grown);
    } else if into < ROLL && !motion::calm() {
        let before = account.code_at(time.as_secs() - period);
        roll(painter, end, &code, &before, motion::ease(into / ROLL), full, false, grown);
    } else {
        boxes(painter, end, &code, full, hurry, grown);
    }
    end.x - WIDE * grown
}

/// The same as `code_boxes`, `grown` times as large.
pub fn sized_boxes(painter: &egui::Painter, end: egui::Pos2, account: &Account, covered: bool, grown: f32) {
    code_boxes_at(painter, end, account, covered, grown);
}

/// How many seconds a code still has, if it runs out at all.
pub fn left(account: &Account) -> Option<u64> {
    let period = match account.kind {
        Kind::Counter { .. } => return None,
        Kind::Steam => 30,
        Kind::Time { period } => period,
    };
    Some(period - now().as_secs() % period)
}

/// The same as `code_boxes`, large and around `middle`.
pub fn large_boxes(painter: &egui::Painter, middle: egui::Pos2, account: &Account, covered: bool) {
    code_boxes_at(painter, middle + vec2(WIDE * LARGE / 2.0, 0.0), account, covered, LARGE);
}

const LARGE: f32 = 1.75;

/// Every code is as wide as one of six numbers, so that they line up.
pub const WIDE: f32 = 116.0;

/// How wide one number's box is, and the gap that splits a code into halves. Steam has five letters, others up to eight numbers.
fn box_size(count: usize) -> (f32, f32) {
    let gap = if count.is_multiple_of(2) { 7.0 } else { 0.0 };
    let between = count.saturating_sub(1) as f32 * BETWEEN + if gap > 0.0 { gap - BETWEEN } else { 0.0 };
    ((WIDE - between) / count.max(1) as f32, gap)
}

const BETWEEN: f32 = 2.5;

/// A code ending at `end` with every number in a box of its own. The boxes empty from the right as time runs out.
fn boxes(painter: &egui::Painter, end: egui::Pos2, code: &str, left: f32, hurry: bool, grown: f32) {
    roll(painter, end, code, code, 1.0, left, hurry, grown);
}

/// The same, with the numbers that changed on their way in from below.
#[allow(clippy::too_many_arguments)]
fn roll(painter: &egui::Painter, end: egui::Pos2, code: &str, before: &str, come: f32, left: f32, hurry: bool, grown: f32) {
    let count = code.chars().count();
    let (width, gap) = box_size(count);
    let (width, gap, between) = (width * grown, gap * grown, BETWEEN * grown);
    let round = CornerRadius::same((5.0 * grown) as u8);
    let (full, empty) = if hurry { (AMBER.gamma_multiply(0.42), AMBER.gamma_multiply(0.10)) } else { (crate::app::overlay_ink(52), crate::app::overlay_ink(14)) };
    let font = bold(grown * if count > 6 { 13.0 } else { 15.0 });
    let scale = painter.ctx().pixels_per_point();
    let mut x = end.x - WIDE * grown;
    for (i, (letter, old)) in code.chars().zip(before.chars()).enumerate() {
        // On whole pixels, so every box has equally crisp edges.
        let near = |v: f32| (v * scale).round() / scale;
        let spot = Rect::from_min_max(pos2(near(x), near(end.y - 12.5 * grown)), pos2(near(x + width), near(end.y + 12.5 * grown)));
        let filled = (left * count as f32 - i as f32).clamp(0.0, 1.0);
        painter.rect_filled(spot, round, empty);
        if filled > 0.0 {
            let part = Rect::from_min_max(spot.min, pos2(spot.min.x + spot.width() * filled, spot.max.y));
            painter.with_clip_rect(part.intersect(painter.clip_rect())).rect_filled(spot, round, full);
        }
        let ink = if letter == '•' { look().quiet } else { look().text };
        if come < 1.0 && letter != old {
            let inside = painter.with_clip_rect(spot.intersect(painter.clip_rect()));
            inside.text(spot.center() - vec2(0.0, 22.0 * grown * come), Align2::CENTER_CENTER, old, font.clone(), ink.gamma_multiply(1.0 - come));
            inside.text(spot.center() + vec2(0.0, 22.0 * grown * (1.0 - come)), Align2::CENTER_CENTER, letter, font.clone(), ink);
        } else {
            painter.text(spot.center(), Align2::CENTER_CENTER, letter, font.clone(), ink);
        }
        x += width + if gap > 0.0 && i + 1 == count / 2 { gap } else { between };
    }
}
