//! The settings window: sections down the left, one tidy page at a time on the right.

use super::*;
use stash::logins::REMOVED;
use std::mem::{Discriminant, discriminant};

pub const SIZE: Vec2 = vec2(860.0, 580.0);
const SIDE: f32 = 192.0;
pub const LINE: f32 = 40.0;
/// The same with a second line under its words, or with its choices there because they don't fit beside them.
const DEEP: f32 = 54.0;
const LOW: f32 = 72.0;
const EDGE: f32 = 16.0;
/// The lines of the sidebar, and what one takes up along with the space under it.
const SPOT: f32 = 34.0;
const STEP: f32 = 36.0;

#[derive(Clone, Copy, PartialEq)]
pub enum Section {
    Passwords,
    Codes,
    Groups,
    General,
    Popup,
    Security,
    Import,
    Phone,
    About,
}

/// In the order they're listed: what's kept here, how it all behaves, and About at the very bottom.
const SECTIONS: [(Section, &str, Glyph); 9] = [
    (Section::Passwords, "Passwords", Glyph::Key),
    (Section::Codes, "2FA", Glyph::Clock),
    (Section::Groups, "Groups", Glyph::Folder),
    (Section::General, "General", Glyph::Sliders),
    (Section::Popup, "Popup", Glyph::Window),
    (Section::Security, "Security", Glyph::Lock),
    (Section::Import, "Backup", Glyph::Save),
    (Section::Phone, "Sync", Glyph::Phone),
    (Section::About, "About", Glyph::Info),
];

/// What sits at the right of a line.
pub enum End<'a> {
    Nothing,
    Switch(bool),
    Text(&'a str),
    /// More, and a word about what's there.
    Into(&'a str),
    /// All the choices beside each other, or in a menu when they're longer.
    Choice(&'a [&'a str], usize),
    Menu(&'a [&'a str], usize),
    Keys(&'a [&'a str]),
    /// A menu of keys to press, where no keys at all means it's off.
    KeyMenu(&'a [Vec<&'a str>], usize),
    Button(&'a str),
}

#[derive(Default)]
pub struct Hit {
    pub clicked: bool,
    pub chosen: Option<usize>,
}

/// What the settings window was showing a moment ago, so that what comes next can come from the right side.
#[derive(Default)]
pub struct Stage {
    at: Option<At>,
    /// How many pages have been opened since the window was. Things that come and go start afresh on each.
    pub visit: u32,
    /// Where the page that's open came from.
    way: Vec2,
    /// The note at the foot, also while it's leaving.
    said: Option<Said>,
}

#[derive(Clone, Copy, PartialEq)]
struct At {
    section: Section,
    page: Discriminant<Page>,
    step: Option<Discriminant<imports::Step>>,
    phone: Option<Discriminant<phone::Step>>,
    deep: usize,
}

struct Said {
    text: String,
    bad: bool,
    undo: bool,
}

impl Stage {
    /// How far the page still is from where it belongs, and how much of it can be seen.
    fn step(&mut self, ctx: &egui::Context, here: At) -> (Vec2, f32) {
        let id = egui::Id::unique("page");
        let was = self.at.replace(here);
        if was != Some(here) {
            self.visit += 1;
            let place = |section| SECTIONS.iter().position(|(s, ..)| *s == section);
            self.way = match was {
                Some(was) if was.section != here.section => vec2(0.0, if place(here.section) > place(was.section) { 12.0 } else { -12.0 }),
                Some(was) => vec2(if here.deep < was.deep { -20.0 } else { 20.0 }, 0.0),
                None => Vec2::ZERO,
            };
            motion::put(ctx, id, 1.0);
        }
        let left = motion::follow(ctx, id, 0.0, motion::SMOOTH);
        let far = self.way * left;
        (vec2(motion::near(ctx, far.x), motion::near(ctx, far.y)), 1.0 - 0.9 * left)
    }
}

impl App {
    pub fn open_settings(&mut self, section: Section) {
        #[cfg(all(windows, not(test)))]
        if !platform::request_slot() {
            self.warn("Open WinUtil → Stash and try again.");
            return;
        }
        self.section = section;
        self.in_settings = true;
        self.sheet = None;
        self.query.clear();
        self.group = None;
        self.forget_row();
        self.note = None;
        self.go(Page::Settings);
        if let Some(mut page) = self.unfinished.take() {
            if let Page::Group { at: Some(at), group } = &mut page
                && let Some(now) = self.contents.groups.get(*at)
            {
                // The popup may have put something in it, or taken something out.
                group.members.clone_from(&now.members);
            }
            let (section, problem) = match page {
                // Going back saves a group, unless there's a problem.
                Page::Group { .. } => (Section::Groups, ""),
                Page::Code { .. } | Page::TypeKey { login: None, .. } => (Section::Codes, "This isn't saved yet."),
                _ => (Section::Passwords, "This isn't saved yet."),
            };
            self.section = section;
            self.go(page);
            self.problem = problem.into();
        } else if let Some(step) = self.waiting_import.take() {
            self.section = Section::Import;
            self.go(Page::Import(step));
        }
        self.stage = Stage::default();
        // There may be more or fewer rows after this, or room for them.
        motion::put(&self.ctx, egui::Id::unique("note"), 0.0);
        self.window.spread();
        self.size = Vec2::ZERO;
    }

    pub fn close_settings(&mut self) {
        self.go(Page::List);
        // Before it locks, if it does: whoever closed this needn't be told that it was.
        self.in_settings = false;
        self.leave();
    }

    /// Where "back" goes: the page this came from if what it was about is still here, or else the section or the list.
    pub fn back(&mut self) {
        while let Some(stop) = self.trail.pop() {
            let trail = std::mem::take(&mut self.trail);
            let there = match stop {
                Stop::Login(id) => self.show_login(&id),
                Stop::Code(id) => self.contents.accounts.iter().position(|a| a.id() == id).map(|at| self.show_code(at)).is_some(),
                Stop::Pick(id) => self.logins().iter().find(|l| l.id == id).map(|l| (l.title.clone(), l.username.clone())).map(|(title, user)| self.go(Page::Pick { id, title, user })).is_some(),
                Stop::Checkup(kind) => {
                    self.go(Page::Checkup(kind));
                    self.passwords.is_some()
                }
                Stop::Menu(row) => {
                    self.go(Page::Login(row));
                    true
                }
            };
            self.trail = trail;
            if there {
                return;
            }
        }
        let home = if self.in_settings { Page::Settings } else { self.front() };
        self.go(home);
    }

    pub fn settings_window(&mut self, ui: &mut egui::Ui) {
        let look = look();
        let whole = ui.max_rect();
        // What egui moves by itself: menus that fade in, and lists that scroll to something.
        let time = if motion::calm() { 0.0 } else { motion::QUICK };
        if ui.style().animation_time != time {
            ui.ctx().all_styles_mut(|style| style.animation_time = time);
        }
        let pane = if crate::integrated() || platform::docked() { whole } else {
        let (side, pane) = whole.split_left_right_at_x(whole.min.x + SIDE);
        ui.painter().rect_filled(side, CornerRadius::ZERO, SIDEBAR);
        ui.painter().vline(side.max.x, whole.y_range(), Stroke::new(1.0, overlay_ink(14)));

        // The empty strip along the top moves the window, as a title bar would.
        let strip = Rect::from_min_size(whole.min, vec2(whole.width() - 52.0, 44.0));
        if ui.interact(strip, egui::Id::unique("move"), Sense::drag()).drag_started() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        self.sidebar(ui, side);
        pane
        };

        let close_requested = if crate::integrated() {
            false // WinUtil owns Back and Close.
        } else {
            let close = Rect::from_center_size(pos2(whole.max.x - 28.0, whole.min.y + 33.0), Vec2::splat(26.0));
            let answer = ui.interact(close, egui::Id::unique("close"), Sense::click());
            answer.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Close settings"));
            let near = lit(ui, &answer);
            ui.painter().circle_filled(close.center(), 13.0 - pushed(ui, &answer), white(22.0 * near));
            ring(ui, close, 13, &answer, look.text);
            glyph(ui.painter(), Glyph::Cross, close.shrink(5.0), look.quiet.lerp_to_gamma(look.text, near));
            answer.clicked()
        };

        // Passwords and codes have their list beside whatever's open. Only the rest of it slides.
        let listed = self.browses();
        let room = if listed { self.list_column(ui, pane) } else { pane };
        // Something in the list was pressed, so all of it is drawn again right away.
        if !listed || !self.moved {
            let inside = if self.fills() { room } else { Rect::from_min_max(room.min + vec2(EDGE, 20.0), room.max - vec2(EDGE, 0.0)) };
            let deep = match &self.page {
                Page::Settings => 0,
                Page::Match { then, .. } if !then.is_empty() => 2,
                _ => 1 + self.trail.len(),
            };
            let step = if let Page::Import(step) = &self.page { Some(discriminant(&**step)) } else { None };
            let phone = if let Page::Phone(step) = &self.page { Some(discriminant(step)) } else { None };
            let (shift, seen) = self.stage.step(ui.ctx(), At { section: self.section, page: discriminant(&self.page), step, phone, deep });
            ui.scope_builder(egui::UiBuilder::new().max_rect(inside.translate(shift)), |ui| {
                ui.set_width(inside.width());
                ui.set_clip_rect(room);
                ui.multiply_opacity(seen);
                self.page(ui);
            });
        }
        self.door_opens(ui, if listed { room } else { pane });
        self.toast(ui, room);
        if close_requested && !self.unsaved() {
            self.close_settings();
        }
    }

    fn sidebar(&mut self, ui: &mut egui::Ui, side: Rect) {
        let look = look();
        if let Some(picture) = self.own_picture(ui.ctx()) {
            let spot = Rect::from_center_size(side.min + vec2(33.0, 33.0), Vec2::splat(28.0));
            ui.painter().image(picture.id(), spot, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        line(ui.painter(), side.min + vec2(56.0, 23.0), 110.0, NAME, bold(16.0), look.text);
        let foot = side.max.y - 10.0 - SPOT;
        let top = |section: Section| {
            let at = SECTIONS.iter().position(|(s, ..)| *s == section).unwrap_or(0) as f32;
            match section {
                Section::About => foot,
                Section::Passwords | Section::Codes | Section::Groups => side.min.y + 61.0 + STEP * at,
                _ => side.min.y + 61.0 + STEP * at + 18.0,
            }
        };
        let spot = |y: f32| Rect::from_min_size(pos2(side.min.x + 10.0, y), vec2(SIDE - 20.0, SPOT));
        let counts = [self.contents.logins.max(self.logins().len()), self.contents.accounts.len(), self.contents.groups.len()];
        for (i, (section, name, picture)) in SECTIONS.into_iter().enumerate() {
            let spot = spot(top(section));
            let answer = ui.interact(spot, egui::Id::unique(("section", name)), Sense::click());
            let on = self.section == section;
            answer.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, name));
            // It grows from the middle, so it's as even around the words on the way as when it's there.
            let full = motion::turn(ui.ctx(), answer.id.with("open"), on, motion::QUICK);
            ui.painter().rect_filled(spot, CornerRadius::same(9), white(11.0 * lit(ui, &answer) * (1.0 - full)));
            ui.painter().rect_filled(spot.shrink2(vec2(6.0, 2.5) * (1.0 - full)), CornerRadius::same(9), white(26.0 * full));
            ring(ui, spot, 9, &answer, look.text);
            let hop = if on { (full * std::f32::consts::PI).sin() } else { 0.0 };
            sign(ui.painter(), pos2(spot.min.x + 20.0, spot.center().y), 18.0 + 2.0 * hop, picture, ICON.lerp_to_gamma(look.text, full));
            let mut end = spot.max.x - 10.0;
            if let Some(count) = counts.get(i).filter(|n| **n > 0) {
                end = ui.painter().text(pos2(end, spot.center().y), Align2::RIGHT_CENTER, count, medium(12.5), look.quiet.gamma_multiply(0.85)).min.x - 6.0;
            }
            if section == Section::About {
                notice::spot(ui.painter(), pos2(end - 4.0, spot.center().y), motion::turn(ui.ctx(), answer.id.with("spot"), self.updates.dot(), motion::QUICK));
            }
            line(ui.painter(), pos2(spot.min.x + 41.0, spot.center().y - 9.0), end - spot.min.x - 41.0, name, medium(14.0), look.text);
            if answer.clicked() && !self.unsaved() {
                self.section = section;
                self.query.clear();
                self.browse.follow = true;
                self.go(Page::Settings);
            }
        }
    }

    /// Messages float at the foot of the window, so nothing moves when one comes or goes.
    fn toast(&mut self, ui: &mut egui::Ui, pane: Rect) {
        let seen = egui::Id::unique("note");
        if let Some(note) = &self.note {
            if let Some(left) = note.until.checked_duration_since(Instant::now()) {
                ui.ctx().request_repaint_after(left);
                if self.stage.said.as_ref().is_some_and(|said| said.text != note.text) {
                    // Another one in its place comes up a little too, or it could be missed.
                    motion::put(ui.ctx(), seen, 0.4);
                }
                self.stage.said = Some(Said { text: note.text.clone(), bad: note.bad, undo: note.undo.is_some() });
            } else {
                self.end_note();
                ui.ctx().request_repaint();
            }
        }
        let seen = motion::follow(ui.ctx(), seen, if self.note.is_some() { 1.0 } else { 0.0 }, motion::SMOOTH);
        let Some(said) = &self.stage.said else { return };
        if seen <= 0.0 && self.note.is_none() {
            self.stage.said = None;
            return;
        }
        let mut painter = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("toast")));
        painter.multiply_opacity(seen);
        let text = painter.layout(said.text.clone(), medium(13.0), if said.bad { ERROR } else { look().text }, pane.width() - 110.0);
        let low = motion::near(ui.ctx(), 16.0 * (1.0 - seen));
        // At the right, clear of the buttons that some pages have at their foot.
        let size = text.size() + vec2(if said.undo { 92.0 } else { 32.0 }, 18.0);
        let spot = Rect::from_min_size(pane.max - vec2(EDGE, 20.0 - low) - size, size);
        let button = Rect::from_center_size(pos2(spot.max.x - 34.0, spot.center().y), vec2(40.0, 20.0));
        painter.add(SHADOW.as_shape(spot, CornerRadius::same(12)));
        painter.rect(spot, CornerRadius::same(12), raised_color(), Stroke::new(1.0, white(24.0)), egui::StrokeKind::Inside);
        painter.galley(spot.min + vec2(16.0, 9.0), text, look().text);
        if !said.undo {
            return;
        }
        let Some(gone) = self.note.as_ref().and_then(|note| note.undo) else {
            painter.text(button.center(), Align2::CENTER_CENTER, "Undo", bold(13.0), AMBER);
            return;
        };
        let press = ui.interact(button.expand(6.0), egui::Id::unique("undo"), Sense::click());
        press.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Undo"));
        painter.text(button.center(), Align2::CENTER_CENTER, "Undo", bold(13.0), AMBER.lerp_to_gamma(Color32::WHITE, lit(ui, &press)));
        if press.clicked() {
            self.end_note();
            self.bring_back(gone);
        }
    }

    pub fn settings_page(&mut self, ui: &mut egui::Ui) {
        // Listening for keys takes Escape for itself, and so does an open menu.
        if self.listening && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.listening = false;
        }
        if !egui::Popup::is_any_open(ui.ctx()) && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            if matches!(self.section, Section::Passwords | Section::Codes) && !self.query.is_empty() {
                self.query.clear();
            } else {
                self.close_settings();
                return;
            }
        }
        match self.section {
            Section::General => self.general(ui),
            Section::Passwords if self.passwords.is_none() => self.locked_section(ui),
            Section::Passwords | Section::Codes => self.look_page(ui),
            Section::Groups => self.group_section(ui),
            Section::Import => self.import_section(ui),
            Section::Phone => self.phone_section(ui),
            Section::Popup => self.popup_section(ui),
            Section::Security => self.security(ui),
            Section::About => self.about(ui),
        }
    }

    // ------------------------------------------------------------ sections

    /// A card that asks for the master password. True once it's right.
    pub fn unlock_card(&mut self, ui: &mut egui::Ui, why: &str) -> bool {
        card(ui, |ui| {
            entry(ui, "Passwords are locked", why, End::Nothing);
            egui::Frame::new()
                .inner_margin(egui::Margin { left: 14, right: 14, top: 0, bottom: 14 })
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 8.0;
                    self.unlock_box(ui)
                })
                .inner
        })
    }

    /// Cards in two columns, each as long as it gets.
    pub fn columns(&mut self, ui: &mut egui::Ui, left: impl FnOnce(&mut Self, &mut egui::Ui), right: impl FnOnce(&mut Self, &mut egui::Ui)) {
        const BETWEEN: f32 = 12.0;
        let room = ui.available_rect_before_wrap();
        let wide = ((room.width() - BETWEEN) / 2.0).floor();
        let column = |ui: &mut egui::Ui, name: &str, from: f32| {
            let mut column = ui.new_child(egui::UiBuilder::new().id_salt(name).max_rect(Rect::from_min_size(pos2(from, room.min.y), vec2(wide, room.height()))));
            column.spacing_mut().item_spacing.y = 0.0;
            column
        };
        let mut first = column(ui, "left", room.min.x);
        left(self, &mut first);
        let mut low = first.min_rect().max.y;
        // Something in it may have led somewhere else.
        if !self.moved {
            let mut second = column(ui, "right", room.max.x - wide);
            right(self, &mut second);
            low = low.max(second.min_rect().max.y);
        }
        ui.allocate_rect(Rect::from_min_max(room.min, pos2(room.max.x, low)), Sense::hover());
    }

    pub fn removed(&self) -> usize {
        self.contents.removed.len() + self.passwords.as_ref().map_or(0, |open| open.removed.len())
    }

    // ------------------------------------------------------------ pages inside sections

    /// What was removed by mistake can come back.
    pub fn bin_page(&mut self, ui: &mut egui::Ui, sure: &mut bool) {
        // The last one may just have been brought back with Undo.
        if sub_title(ui, "Recently removed") || self.removed() == 0 {
            self.back();
            return;
        }
        let mut wanted = None;
        let tall = ui.available_height() - 70.0;
        let logins = self.passwords.iter().flat_map(|open| &open.removed).enumerate().map(|(i, l)| (Gone::Login(i), rows::login_icon(l, &l.title), l.title.clone(), "Password", l.username.clone()));
        let codes = self.contents.removed.iter().enumerate().map(|(i, a)| (Gone::Code(i), rows::code_icon(a, &a.issuer), a.title().to_owned(), "Code", a.subtitle().to_owned()));
        let gone: Vec<_> = logins.chain(codes).collect();
        scroller(ui, tall).show(ui, |ui| {
            card(ui, |ui| {
                for (place, (gone, icon, title, kind, who)) in gone.into_iter().enumerate() {
                    if place > 0 {
                        rule(ui);
                    }
                    let sub = if who.is_empty() { kind.to_owned() } else { format!("{kind} for {who}") };
                    if self.pictured(ui, place, icon, &title, &sub, "Bring back") {
                        wanted = Some(gone);
                    }
                }
            });
        });
        gap(ui);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if !*sure {
                *sure = pill(ui, "Delete all", false).clicked();
            } else {
                // Where the first click was, so a double click can't delete anything.
                if pill(ui, "Keep them", true).clicked() {
                    *sure = false;
                }
                if red_pill(ui, "Delete for good").clicked() && self.empty_bin() {
                    // An Undo that's still showing has nothing left to bring back.
                    self.end_note();
                    wanted = None;
                    self.back();
                }
            }
            if *sure && !self.moved {
                ui.add_space(4.0);
                ui.label(RichText::new("This can't be undone.").color(look().quiet).font(medium(13.0)));
            }
        });
        if let Some(gone) = wanted {
            self.bring_back(gone);
            if self.removed() == 0 {
                self.back();
            }
        }
    }

    /// A line with a logo, two lines of text and a button.
    fn pictured(&mut self, ui: &mut egui::Ui, place: usize, icon: Option<u16>, title: &str, sub: &str, action: &str) -> bool {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 54.0), Sense::hover());
        let picture = icon.and_then(|icon| self.picture(ui.ctx(), icon));
        logo(ui.painter(), Rect::from_center_size(pos2(rect.min.x + 28.0, rect.center().y), Vec2::splat(28.0)), picture.as_ref(), title);
        let (pressed, edge) = small_button(ui, egui::Id::unique(("pictured", place)), pos2(rect.max.x - 14.0, rect.center().y), action, &format!("{action}: {title}"));
        let (x, room) = (rect.min.x + 54.0, edge - rect.min.x - 68.0);
        line(ui.painter(), pos2(x, rect.center().y - 17.5), room, title, bold(14.0), look().text);
        line(ui.painter(), pos2(x, rect.center().y + 1.0), room, sub, medium(12.0), look().quiet);
        pressed
    }

    pub fn empty_bin(&mut self) -> bool {
        self.edit(|contents, passwords| {
            contents.removed.clear();
            passwords.into_iter().for_each(|open| open.removed.clear());
        })
    }

    pub fn bring_back(&mut self, gone: Gone) {
        let mut title = String::new();
        let mut group = self.lost_group.take_if(|_| gone == Gone::Group);
        if let Some((at, _)) = &mut group {
            *at = (*at).min(self.contents.groups.len());
        }
        // One of that name may have been made since. Then what was in it goes in there.
        let again = |groups: &[Group], name: &str| groups.iter().position(|g| g.name.trim().eq_ignore_ascii_case(name.trim()));
        let place = group.as_ref().filter(|(_, group)| again(&self.contents.groups, &group.name).is_none()).map(|(at, _)| *at);
        let done = self.edit(|contents, passwords| match (gone, passwords) {
            (Gone::Group, _) => {
                if let Some((at, group)) = group {
                    title = group.name.clone();
                    match again(&contents.groups, &group.name) {
                        Some(at) => contents.groups[at].members.extend(group.members),
                        None => contents.groups.insert(at, group),
                    }
                }
            }
            (Gone::Code(at), _) if at < contents.removed.len() => {
                let account = contents.removed.remove(at);
                title = account.title().to_owned();
                put(&mut contents.accounts, account);
            }
            (Gone::Login(at), Some(open)) if at < open.removed.len() => {
                let login = open.removed.remove(at);
                title = login.title.clone();
                open.logins.push(login);
            }
            _ => {}
        });
        if done && let Some(place) = place {
            // The page that's open may be about a group after it.
            match &mut self.page {
                Page::Group { at: Some(at), .. } if *at >= place => *at += 1,
                Page::Entry(draft) => draft.shift_groups(place, &self.contents.groups[place]),
                _ => {}
            }
        }
        if done && !title.is_empty() {
            // It's the one that's open again, so the list goes back to it as well.
            self.browse.follow = true;
            self.say(format!("{title} is back."));
        }
    }

    pub fn remove_code(&mut self, at: usize) {
        let title = self.contents.accounts[at].title().to_owned();
        if self.edit(|contents, _| {
            let gone = contents.accounts.remove(at);
            contents.removed.insert(0, gone);
            contents.removed.truncate(REMOVED);
        }) {
            self.back();
            self.say_gone(format!("{title} code removed."), Gone::Code(0));
            sound::play(Sound::Gone);
        }
    }

    // ------------------------------------------------------------ parts

    /// A search box, with a button beside it if there's something to add. True when that's pressed.
    pub fn finder(&mut self, ui: &mut egui::Ui, hint: &str, add: Option<&str>) -> bool {
        let mut pressed = false;
        ui.horizontal(|ui| {
            let button = add.map_or(0.0, |text| ui.painter().layout_no_wrap(text.to_owned(), bold(13.5), Color32::WHITE).size().x + 32.0);
            let (whole, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover());
            let rect = Rect::from_min_max(whole.min, pos2(whole.max.x - if button > 0.0 { button + 10.0 } else { 0.0 }, whole.max.y));
            ui.painter().rect_filled(rect, CornerRadius::same(9), surface_color());
            glyph(ui.painter(), Glyph::Find, Rect::from_center_size(pos2(rect.min.x + 20.0, rect.center().y), Vec2::splat(15.0)), look().quiet);
            let inside = Rect::from_min_max(pos2(rect.min.x + 36.0, rect.min.y), pos2(rect.max.x - 10.0, rect.max.y));
            let search = ui.put(
                inside,
                egui::TextEdit::singleline(&mut self.query)
                    .frame(egui::Frame::NONE)
                    .hint_text(RichText::new(hint).color(look().quiet))
                    .align(Align2::LEFT_CENTER),
            );
            look::cursor_inside(ui.ctx(), search.id, &self.query);
            if std::mem::take(&mut self.fresh) {
                search.request_focus();
            }
            if let Some(text) = add {
                let spot = Rect::from_min_max(pos2(whole.max.x - button, whole.min.y), whole.max);
                ui.scope_builder(egui::UiBuilder::new().max_rect(spot), |ui| pressed = pill(ui, text, true).clicked());
            }
        });
        ui.add_space(8.0);
        pressed
    }
}

// -------------------------------------------------------------------- pieces

pub fn surface_color() -> Color32 { look().card }
const SIDEBAR: Color32 = Color32::from_rgb(0x1B, 0x1D, 0x1F);
/// What floats over the rest: menus and notes.
fn raised_color() -> Color32 { look().raised }
pub const SHADOW: egui::Shadow = egui::Shadow { offset: [0, 6], blur: 20, spread: 0, color: Color32::from_black_alpha(110) };
const LEAF: Color32 = Color32::from_rgb(0x34, 0xA8, 0x53);

/// What the drawings of the settings stand on. The same few in every section.
pub const SKY: Color32 = look::BLUE;
pub const GRASS: Color32 = LEAF;
pub const SUN: Color32 = Color32::from_rgb(0xF0, 0x9A, 0x24);
pub const GRAPE: Color32 = Color32::from_rgb(0x8B, 0x7B, 0xFF);
pub const ROSE: Color32 = Color32::from_rgb(0xE8, 0x57, 0x8E);

pub fn tone(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

/// White that's hardly there, from 0 to 255.
pub fn white(alpha: f32) -> Color32 {
    overlay_ink(alpha.round() as u8)
}

/// How lit something is: up to 1 while the pointer is on it or the Tab key has got to it.
pub fn lit(ui: &egui::Ui, answer: &egui::Response) -> f32 {
    motion::turn(ui.ctx(), answer.id.with("lit"), answer.hovered() || answer.has_focus(), motion::QUICK)
}

/// How far something is pushed in, up to 1 point.
pub fn pushed(ui: &egui::Ui, answer: &egui::Response) -> f32 {
    motion::turn(ui.ctx(), answer.id.with("pushed"), answer.is_pointer_button_down_on(), 0.08)
}

/// The one colour of every icon. Only logos have their own, and what says how something is.
pub const ICON: Color32 = Color32::from_rgb(0x9C, 0xA1, 0xA6);

/// A small picture around its middle.
pub fn sign(painter: &egui::Painter, centre: egui::Pos2, size: f32, picture: Glyph, ink: Color32) {
    glyph(painter, picture, Rect::from_center_size(centre, Vec2::splat(size)), ink);
}

pub fn pane_title(ui: &mut egui::Ui, text: &str, sub: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width() - 40.0, 26.0), Sense::hover());
    line(ui.painter(), rect.min, rect.width(), text, bold(20.0), look().text);
    if !sub.is_empty() {
        ui.add(egui::Label::new(RichText::new(sub).color(look().quiet).font(medium(13.0))));
    }
    ui.add_space(20.0);
}

/// The title of a page further in. True when its arrow is clicked.
pub fn sub_title(ui: &mut egui::Ui, text: &str) -> bool {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width() - 40.0, 30.0), Sense::hover());
    let button = Rect::from_min_size(rect.min - vec2(0.0, 2.0), Vec2::splat(30.0));
    let answer = ui.interact(button, egui::Id::unique(("back", text)), Sense::click());
    answer.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Back from {text}")));
    ui.painter().circle_filled(button.center(), 14.0 - pushed(ui, &answer), white(14.0 + 16.0 * lit(ui, &answer)));
    ring(ui, button.shrink(1.0), 14, &answer, look().text);
    glyph(ui.painter(), Glyph::Left, button.shrink(7.5).translate(vec2(-1.0, 0.0)), look().text);
    line(ui.painter(), pos2(button.max.x + 10.0, rect.center().y - 14.0), rect.width() - 50.0, text, bold(18.0), look().text);
    ui.add_space(10.0);
    answer.clicked()
}

/// What a page further in is about, under its title.
pub fn about(ui: &mut egui::Ui, text: &str) {
    ui.spacing_mut().item_spacing.y = 0.0;
    let galley = ui.painter().layout(text.to_owned(), medium(13.0), look().quiet, ui.available_width() - 20.0);
    let (rect, answer) = ui.allocate_exact_size(vec2(ui.available_width(), galley.size().y + 14.0), Sense::hover());
    answer.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, text));
    ui.painter().galley(rect.min + vec2(2.0, 0.0), galley, look().quiet);
}

pub fn gap(ui: &mut egui::Ui) {
    ui.add_space(12.0 - ui.spacing().item_spacing.y);
}

/// A few quiet words over a card, about what's in it.
pub fn caption(ui: &mut egui::Ui, text: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover());
    line(ui.painter(), rect.min + vec2(14.0, 0.0), rect.width() - 28.0, text, bold(12.5), look().quiet);
    ui.add_space(-ui.spacing().item_spacing.y);
}

/// A line under a card, for the one thing in it that needs saying. It comes in softly when what it says changes.
pub fn remark(ui: &mut egui::Ui, text: &str) {
    let id = ui.next_auto_id().with("remark");
    if ui.ctx().data(|d| d.get_temp::<String>(id)).is_none_or(|before| before != text) {
        let first = ui.ctx().data(|d| d.get_temp::<String>(id)).is_none();
        ui.ctx().data_mut(|d| d.insert_temp(id, text.to_owned()));
        motion::put(ui.ctx(), id.with("seen"), if first { 1.0 } else { 0.0 });
    }
    let seen = motion::follow(ui.ctx(), id.with("seen"), 1.0, motion::SMOOTH);
    ui.add_space(7.0 - ui.spacing().item_spacing.y);
    let galley = ui.painter().layout(text.to_owned(), medium(12.0), look().quiet.gamma_multiply(seen), ui.available_width() - 28.0);
    let (rect, answer) = ui.allocate_exact_size(vec2(ui.available_width(), galley.size().y), Sense::hover());
    answer.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, text));
    ui.painter().galley(rect.min + vec2(14.0, 0.0), galley, look().quiet);
}

pub fn card<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::new()
        .fill(surface_color())
        .corner_radius(CornerRadius::same(14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;
            add(ui)
        })
        .inner
}

/// A card with a name.
pub fn group<R>(ui: &mut egui::Ui, name: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    card(ui, |ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
        line(ui.painter(), rect.min + vec2(14.0, 10.0), rect.width() - 28.0, name, bold(13.0), look().quiet);
        let inside = add(ui);
        ui.add_space(5.0);
        inside
    })
}

pub fn rule(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    hair(ui.painter(), rect.min.x + 14.0, rect.max.x, rect.min.y);
}

/// A thin line that's equally sharp at every scale.
pub fn hair(painter: &egui::Painter, from: f32, to: f32, y: f32) {
    let scale = painter.ctx().pixels_per_point();
    let top = (y * scale).round() / scale;
    painter.rect_filled(Rect::from_min_max(pos2(from, top), pos2(to, top + scale.round().max(1.0) / scale)), CornerRadius::ZERO, overlay_ink(14));
}

/// An outline for whatever the Tab key has got to.
pub fn ring(ui: &egui::Ui, rect: Rect, radius: u8, answer: &egui::Response, ink: Color32) {
    if answer.has_focus() {
        ui.painter().rect_stroke(rect, CornerRadius::same(radius), Stroke::new(1.5, ink.gamma_multiply(0.75)), egui::StrokeKind::Inside);
    }
}

/// Something that scrolls once it's taller than `tall`. Its bar stays off the rounded corners.
pub fn scroller(ui: &egui::Ui, tall: f32) -> egui::ScrollArea {
    let area = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), tall));
    egui::ScrollArea::vertical().max_height(tall).scroll_bar_rect(area.shrink2(vec2(0.0, 8.0)))
}

/// A switch whose right edge is in the middle of `end`. Its knob stretches on the way, and a little while it's held.
pub fn toggle(ui: &egui::Ui, id: egui::Id, end: egui::Pos2, tall: f32, on: bool) -> Rect {
    let slide = motion::turn(ui.ctx(), id, on, motion::SMOOTH);
    let held = ui.ctx().read_response(id).is_some_and(|answer| answer.is_pointer_button_down_on());
    let held = motion::turn(ui.ctx(), id.with("held"), held, motion::QUICK);
    let track = Rect::from_min_size(pos2(end.x - tall / 0.6, end.y - tall / 2.0), vec2(tall / 0.6, tall));
    ui.painter().rect_filled(track, track.height() / 2.0, look().track.lerp_to_gamma(look().accent, slide));
    let round = tall * 0.8;
    let wide = round + tall * (0.22 * (slide * (1.0 - slide) * 4.0)).max(0.16 * held);
    let room = track.width() - tall * 0.2 - wide;
    let knob = Rect::from_min_size(pos2(track.min.x + tall * 0.1 + room * slide, end.y - round / 2.0), vec2(wide, round));
    ui.painter().rect_filled(knob, round / 2.0, look().text.lerp_to_gamma(look().on_accent, slide));
    track
}

pub fn hover(ui: &egui::Ui, rect: Rect, answer: &egui::Response) {
    let near = lit(ui, answer);
    if near > 0.0 {
        ui.painter().rect_filled(rect.shrink2(vec2(4.0, 3.0)), CornerRadius::same(8), white(12.0 * near));
    }
}

/// Keys drawn as caps, ending at `end`. Gives where they start.
fn caps(painter: &egui::Painter, end: egui::Pos2, keys: &[&str]) -> f32 {
    let mut edge = end.x;
    for key in keys.iter().rev() {
        let galley = painter.layout_no_wrap((*key).to_owned(), bold(12.0), look().text);
        let wide = (galley.size().x + 14.0).max(23.0);
        let cap = Rect::from_min_max(pos2(edge - wide, end.y - 11.5), pos2(edge, end.y + 11.5));
        painter.rect(cap, CornerRadius::same(6), white(20.0), Stroke::new(1.0, white(22.0)), egui::StrokeKind::Inside);
        painter.galley(cap.center() - galley.size() / 2.0, galley, look().text);
        edge = cap.min.x - 4.0;
    }
    edge + 4.0
}

fn caps_width(painter: &egui::Painter, keys: &[&str]) -> f32 {
    keys.iter().map(|key| (painter.layout_no_wrap((*key).to_owned(), bold(12.0), Color32::WHITE).size().x + 14.0).max(23.0) + 4.0).sum::<f32>() - 4.0
}

/// The list that opens under `answer`, `wide` without its edges. Each line draws what's in it. Gives the one picked.
fn menu(ui: &egui::Ui, answer: &egui::Response, names: &[String], at: usize, wide: f32, draw: impl Fn(&egui::Painter, Rect, usize)) -> Option<usize> {
    let mut picked = None;
    let frame = egui::Frame::new().fill(raised_color()).stroke(Stroke::new(1.0, white(26.0))).corner_radius(CornerRadius::same(10)).inner_margin(5).shadow(SHADOW);
    egui::Popup::menu(answer).align(egui::RectAlign::BOTTOM_END).gap(5.0).width(wide).frame(frame).show(|ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        for (i, name) in names.iter().enumerate() {
            let (rect, line) = ui.allocate_exact_size(vec2(wide, 29.0), Sense::click());
            line.widget_info(|| egui::WidgetInfo::selected(egui::Role::MenuItemRadio, true, i == at, name));
            if line.hovered() || line.has_focus() {
                ui.painter().rect_filled(rect, CornerRadius::same(6), white(26.0));
            }
            if i == at {
                glyph(ui.painter(), Glyph::Tick, Rect::from_center_size(pos2(rect.min.x + 15.0, rect.center().y), Vec2::splat(12.0)), look().text);
            }
            draw(ui.painter(), rect, i);
            if line.clicked() {
                picked = Some(i);
            }
        }
    });
    if ui.is_visible() { picked.filter(|i| *i != at) } else { None }
}

/// The two small arrows that say there's a menu.
fn arrows(ui: &egui::Ui, spot: Rect, near: f32) {
    let small = Rect::from_center_size(pos2(spot.max.x - 13.0, spot.center().y), vec2(17.0, 19.0));
    ui.painter().rect_filled(small, CornerRadius::same(5), white(24.0 + 14.0 * near));
    glyph(ui.painter(), Glyph::UpDown, Rect::from_center_size(small.center(), Vec2::splat(15.0)), look().text);
}

/// One setting: what it is, perhaps a few words about it, and its control.
pub fn entry(ui: &mut egui::Ui, text: &str, sub: &str, end: End<'_>) -> Hit {
    lined(ui, None, text, sub, end)
}

/// The same with a drawing of what it's about.
pub fn setting(ui: &mut egui::Ui, picture: Glyph, text: &str, end: End<'_>) -> Hit {
    lined(ui, Some(picture), text, "", end)
}

pub fn lined(ui: &mut egui::Ui, picture: Option<Glyph>, text: &str, sub: &str, end: End<'_>) -> Hit {
    let look = look();
    let start = if picture.is_some() { 41.0 } else { 14.0 };
    let low = picture.is_some() && end.widest(ui) + start + 26.0 + ui.painter().layout_no_wrap(text.to_owned(), medium(14.0), look.text).size().x > ui.available_width();
    let height = match picture {
        _ if low => LOW,
        Some(_) if sub.is_empty() => LINE,
        Some(_) => DEEP,
        None => if sub.is_empty() { 43.0 } else { 56.0 },
    };
    let whole = matches!(end, End::Switch(_) | End::Into(_));
    let (rect, answer) = ui.allocate_exact_size(vec2(ui.available_width(), height), if whole { Sense::click() } else { Sense::hover() });
    let mut hit = Hit { clicked: whole && answer.clicked(), chosen: None };
    if whole {
        hover(ui, rect, &answer);
        let on = if let End::Switch(on) = end { Some(on) } else { None };
        answer.widget_info(|| match on {
            Some(on) => egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, text),
            None => egui::WidgetInfo::labeled(egui::Role::Button, true, text),
        });
    }
    // What's chosen from goes from edge to edge if it's below the words.
    let under = low.then(|| Rect::from_min_max(pos2(rect.min.x + 13.0, rect.max.y - 36.0), pos2(rect.max.x - 13.0, rect.max.y - 8.0)));
    let words = if low { rect.min.y + 19.0 } else { rect.center().y };
    let mid = under.map_or(words, |under| under.center().y);
    let right = rect.max.x - 13.0;
    let mut edge = right;
    match end {
        End::Nothing => {}
        End::Into(value) => {
            let near = lit(ui, &answer);
            glyph(ui.painter(), Glyph::Right, Rect::from_center_size(pos2(right - 5.0, mid), Vec2::splat(13.0)), look.quiet.lerp_to_gamma(look.text, near));
            edge -= 20.0;
            edge = ui.painter().text(pos2(edge, mid), Align2::RIGHT_CENTER, value, medium(13.5), look.quiet).min.x;
        }
        End::Switch(on) => {
            edge = toggle(ui, answer.id, pos2(right, mid), 20.0, on).min.x;
            if hit.clicked {
                sound::play(Sound::Switch);
            }
        }
        End::Text(value) => {
            edge = ui.painter().text(pos2(right, mid), Align2::RIGHT_CENTER, value, medium(13.5), look.quiet).min.x;
        }
        End::Keys(keys) => edge = caps(ui.painter(), pos2(right, mid), keys),
        End::Choice(options, at) => {
            let sizes: Vec<f32> = options.iter().map(|text| word(ui, text, bold(12.5))).collect();
            let least = sizes.iter().sum::<f32>();
            let track = under.unwrap_or_else(|| {
                let own = word(ui, text, medium(14.0));
                let around = ((rect.width() - start - own - 25.0 - least - 6.0) / options.len() as f32).clamp(AROUND.0, AROUND.1).floor();
                Rect::from_min_max(pos2(right - least - around * options.len() as f32 - 6.0, mid - 14.0), pos2(right, mid + 14.0))
            });
            let around = (track.width() - 6.0 - least) / options.len() as f32;
            ui.painter().rect_filled(track, CornerRadius::same(9), Color32::from_black_alpha(90));
            let mut from = track.min.x + 3.0;
            for (i, (option, size)) in options.iter().zip(sizes).enumerate() {
                let spot = Rect::from_min_size(pos2(from, track.min.y + 3.0), vec2(size + around, track.height() - 6.0));
                from = spot.max.x;
                // It grows from the middle of whatever is chosen.
                let on = motion::turn(ui.ctx(), answer.id.with(("chosen", i)), i == at, motion::QUICK);
                ui.painter().rect_filled(spot.shrink2(vec2(9.0, 5.0) * (1.0 - on)), CornerRadius::same(7), Color32::from_rgb(0x4A, 0x50, 0x54).gamma_multiply(on));
                let choice = ui.interact(spot, answer.id.with(i), Sense::click());
                choice.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, i == at, format!("{text}: {option}")));
                if choice.has_focus() {
                    ui.painter().rect_stroke(spot, CornerRadius::same(7), Stroke::new(1.0, white(120.0)), egui::StrokeKind::Inside);
                }
                let ink = look.quiet.lerp_to_gamma(look.text, if i == at { 1.0 } else { lit(ui, &choice) });
                ui.painter().text(spot.center(), Align2::CENTER_CENTER, option, bold(12.5), ink);
                if choice.clicked() && i != at {
                    hit.chosen = Some(i);
                }
            }
            edge = track.min.x;
        }
        End::Menu(options, at) => {
            let width = |text: &&str| ui.painter().layout_no_wrap((*text).to_owned(), medium(13.5), look.text).size().x;
            let shown = options.get(at).copied().unwrap_or_default();
            let spot = under.unwrap_or_else(|| Rect::from_min_max(pos2(right - width(&shown) - 33.0, mid - 14.0), pos2(right + 4.0, mid + 14.0)));
            let press = ui.interact(spot, answer.id.with("menu"), Sense::click());
            press.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, format!("{text}: {shown}")));
            let near = lit(ui, &press);
            behind(ui, spot, low, near);
            ring(ui, spot, 8, &press, look.text);
            if low {
                ui.painter().text(pos2(spot.min.x + 12.0, mid), Align2::LEFT_CENTER, shown, medium(13.5), look.text);
            } else {
                ui.painter().text(pos2(spot.max.x - 28.0, mid), Align2::RIGHT_CENTER, shown, medium(13.5), look.text);
            }
            arrows(ui, spot, near);
            let names: Vec<String> = options.iter().map(|o| (*o).to_owned()).collect();
            let wide = (options.iter().map(width).fold(0.0, f32::max) + 48.0).max(spot.width());
            hit.chosen = menu(ui, &press, &names, at, wide, |painter, rect, i| {
                painter.text(pos2(rect.min.x + 30.0, rect.center().y), Align2::LEFT_CENTER, options[i], medium(13.5), look.text);
            });
            edge = spot.min.x;
        }
        End::KeyMenu(options, at) => {
            let name = |i: usize| if options[i].is_empty() { "Off".to_owned() } else { options[i].join(" ") };
            // Off, and the way to keys that aren't in the list, are only words.
            let words = |i: usize| options[i].is_empty() || options[i].len() == 1;
            let wide = |i: usize| if words(i) { ui.painter().layout_no_wrap(name(i), medium(13.5), look.text).size().x } else { caps_width(ui.painter(), &options[i]) };
            let spot = under.unwrap_or_else(|| Rect::from_min_max(pos2(right - wide(at) - 32.0, mid - 15.0), pos2(right + 4.0, mid + 15.0)));
            let press = ui.interact(spot, answer.id.with("menu"), Sense::click());
            press.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, format!("{text}: {}", name(at))));
            let near = lit(ui, &press);
            behind(ui, spot, low, near);
            ring(ui, spot, 8, &press, look.text);
            let draw = |painter: &egui::Painter, end: egui::Pos2, i: usize| {
                if words(i) {
                    painter.text(end, Align2::RIGHT_CENTER, name(i), medium(13.5), look.text);
                } else {
                    caps(painter, end, &options[i]);
                }
            };
            draw(ui.painter(), pos2(if low { spot.min.x + 9.0 + wide(at) } else { spot.max.x - 28.0 }, mid), at);
            arrows(ui, spot, near);
            let names: Vec<String> = (0..options.len()).map(name).collect();
            let most = (0..options.len()).map(wide).fold(0.0, f32::max) + 44.0;
            hit.chosen = menu(ui, &press, &names, at, most, |painter, rect, i| draw(painter, pos2(rect.min.x + 30.0 + wide(i), rect.center().y), i));
            edge = spot.min.x;
        }
        End::Button(label) => {
            (hit.clicked, edge) = small_button(ui, answer.id.with("button"), pos2(right, mid), label, &format!("{label}: {text}"));
        }
    }
    if hit.chosen.is_some() {
        sound::play(Sound::Switch);
    }
    if low {
        edge = rect.max.x;
    }
    if let Some(picture) = picture {
        glyph(ui.painter(), picture, Rect::from_center_size(pos2(rect.min.x + 23.0, words), Vec2::splat(18.0)), ICON);
    }
    let room = edge - rect.min.x - start - if low { 14.0 } else { 6.0 };
    if sub.is_empty() {
        line(ui.painter(), pos2(rect.min.x + start, words - 9.0), room, text, medium(14.0), look.text);
    } else {
        let top = words - if picture.is_some() { 17.0 } else { 19.0 };
        line(ui.painter(), pos2(rect.min.x + start, top), room, text, medium(14.0), look.text);
        line(ui.painter(), pos2(rect.min.x + start, top + if picture.is_some() { 18.5 } else { 21.0 }), room, sub, medium(12.0), look.quiet);
    }
    hit
}

/// How wide some words are.
fn word(ui: &egui::Ui, text: &str, font: egui::FontId) -> f32 {
    ui.painter().layout_no_wrap(text.to_owned(), font, Color32::WHITE).size().x.ceil()
}

/// Around each word of a few to choose from: this much at least, and at most.
const AROUND: (f32, f32) = (15.0, 22.0);

impl End<'_> {
    /// How much room it takes at the end of a line whatever is chosen, so that a line never changes its height.
    fn widest(&self, ui: &egui::Ui) -> f32 {
        match self {
            End::Choice(options, _) => options.iter().map(|option| word(ui, option, bold(12.5)) + AROUND.0).sum::<f32>() + 6.0,
            End::Menu(options, _) => options.iter().map(|option| word(ui, option, medium(13.5))).fold(0.0, f32::max) + 33.0,
            End::KeyMenu(options, _) => options.iter().map(|keys| caps_width(ui.painter(), keys)).fold(0.0, f32::max) + 32.0,
            _ => 0.0,
        }
    }
}

/// What a menu opens from. Below the words it can be seen even if nobody points at it.
fn behind(ui: &egui::Ui, spot: Rect, low: bool, near: f32) {
    if low {
        ui.painter().rect_filled(spot, CornerRadius::same(9), Color32::from_black_alpha(90));
    }
    ui.painter().rect_filled(spot, CornerRadius::same(if low { 9 } else { 8 }), white(if low { 9.0 } else { 16.0 } * near));
}

/// A button at the end of a line. Whether it was pressed, and where it starts.
pub fn small_button(ui: &egui::Ui, id: egui::Id, end: egui::Pos2, label: &str, said: &str) -> (bool, f32) {
    let primary = label == "Sign in";
    let ink = if primary { look().on_accent } else { look().text };
    let galley = ui.painter().layout_no_wrap(label.to_owned(), bold(13.0), ink);
    let spot = Rect::from_min_max(pos2(end.x - galley.size().x - 26.0, end.y - 14.5), pos2(end.x, end.y + 14.5));
    let press = ui.interact(spot, id, Sense::click());
    press.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, said));
    let down = pushed(ui, &press);
    let near = lit(ui, &press);
    let fill = if primary { look().accent.lerp_to_gamma(look().text, 0.08 * near) } else { white(26.0 + 18.0 * near - 14.0 * down) };
    ui.painter().rect_filled(spot.shrink(down), CornerRadius::same(8), fill);
    ring(ui, spot, 8, &press, look().text);
    ui.painter().galley(spot.center() - galley.size() / 2.0, galley, look().text);
    (press.clicked(), spot.min.x)
}

/// A button as wide as its words. The main one on a page is white.
pub fn pill(ui: &mut egui::Ui, text: &str, main: bool) -> egui::Response {
    let ink = if main { look().on_accent } else { look().text };
    pill_in(ui, text, ink, |near, down| {
        if main {
            look().accent.lerp_to_gamma(look().text, 0.08 * near).lerp_to_gamma(look().panel, 0.14 * down)
        } else {
            white(22.0 + 16.0 * near - 12.0 * down)
        }
    })
}

/// One that takes something away.
pub fn red_pill(ui: &mut egui::Ui, text: &str) -> egui::Response {
    pill_in(ui, text, ERROR, |near, down| ERROR.gamma_multiply(0.13 + 0.08 * near - 0.05 * down))
}

pub fn pill_width(ui: &egui::Ui, text: &str) -> f32 {
    ui.painter().layout_no_wrap(text.to_owned(), bold(13.5), Color32::PLACEHOLDER).size().x + 32.0
}

/// `fill` goes by how lit and how far pushed in it is.
fn pill_in(ui: &mut egui::Ui, text: &str, ink: Color32, fill: impl Fn(f32, f32) -> Color32) -> egui::Response {
    let galley = ui.painter().layout_no_wrap(text.to_owned(), bold(13.5), ink);
    let (rect, answer) = ui.allocate_exact_size(vec2(galley.size().x + 32.0, 36.0), Sense::click());
    answer.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, text));
    let (near, down) = (lit(ui, &answer), pushed(ui, &answer));
    ui.painter().rect_filled(rect.shrink(1.2 * down), CornerRadius::same(9), fill(near, down));
    ring(ui, rect.shrink(2.0), 7, &answer, ink);
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, ink);
    answer
}

/// One of a few big choices, `rect` large, with room for a drawing above its name. Whether it was pressed, and how far it's
/// the one that counts.
pub fn pick_tile(ui: &egui::Ui, rect: Rect, about: &str, words: &str, on: bool) -> (bool, f32) {
    let answer = ui.interact(rect, egui::Id::unique(("choice", about, words)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    answer.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, format!("{about}: {words}")));
    let on = motion::turn(ui.ctx(), answer.id.with("on"), on, motion::QUICK);
    let painter = ui.painter();
    let spot = rect.shrink(1.5 * pushed(ui, &answer));
    // On a card, so a little lighter than it.
    let ground = Color32::from_rgb(0x2A, 0x2E, 0x31).lerp_to_gamma(Color32::WHITE, 0.045 * lit(ui, &answer) * (1.0 - on)).lerp_to_gamma(Color32::from_rgb(0x1F, 0x2B, 0x40), on);
    painter.rect(spot, CornerRadius::same(14), ground, Stroke::new(1.5, look::BLUE.gamma_multiply(on)), egui::StrokeKind::Inside);
    ring(ui, spot, 14, &answer, look().text);
    painter.text(pos2(rect.center().x, rect.max.y - 17.0), Align2::CENTER_CENTER, words, bold(12.5), look().text);
    if answer.clicked() {
        sound::play(Sound::Switch);
    }
    (answer.clicked(), on)
}

/// A few tiles beside each other, `tall` high. Gives where they go.
pub fn beside<const N: usize>(ui: &mut egui::Ui, tall: f32) -> [Rect; N] {
    const BETWEEN: f32 = 10.0;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), tall), Sense::hover());
    let wide = (rect.width() - BETWEEN * (N - 1) as f32) / N as f32;
    std::array::from_fn(|at| Rect::from_min_size(pos2(rect.min.x + (wide + BETWEEN) * at as f32, rect.min.y), vec2(wide, tall)))
}

/// A number that counts up to what it is, each time its page is opened anew: `visit` says which time this is.
pub fn counted(ui: &egui::Ui, about: &str, visit: u32, many: usize) -> usize {
    let id = egui::Id::unique(("counted", about));
    if ui.data(|d| d.get_temp::<u32>(id)) != Some(visit) {
        ui.data_mut(|d| d.insert_temp(id, visit));
        motion::put(ui.ctx(), id.with("so far"), 0.0);
    }
    motion::follow(ui.ctx(), id.with("so far"), many as f32, 0.4).round() as usize
}

/// A tile with a number on it, and what there are that many of.
pub fn number_tile(painter: &egui::Painter, rect: Rect, picture: Glyph, ink: Color32, number: &str, words: &str) {
    sign(painter, rect.min + vec2(27.0, 27.0), 18.0, picture, ink);
    line(painter, pos2(rect.min.x + 14.0, rect.max.y - 53.0), rect.width() - 28.0, number, bold(17.0), look().text);
    line(painter, pos2(rect.min.x + 14.0, rect.max.y - 30.0), rect.width() - 28.0, words, medium(12.5), look().quiet);
}

pub fn logo(painter: &egui::Painter, spot: Rect, picture: Option<&egui::TextureHandle>, name: &str) {
    if let Some(texture) = picture {
        painter.image(texture.id(), spot, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    } else {
        let colour = own_colour(name);
        painter.rect_filled(spot, CornerRadius::same(7), look().panel.lerp_to_gamma(colour, 0.44));
        let letter: String = name.chars().find(|c| c.is_alphanumeric()).into_iter().flat_map(char::to_uppercase).collect();
        painter.text(spot.center(), Align2::CENTER_CENTER, letter, bold(13.0), colour.lerp_to_gamma(Color32::WHITE, 0.6));
    }
}

/// For a site without a logo: always the same one for the same name, so it can be told by it.
pub fn own_colour(name: &str) -> Color32 {
    let sum = name.to_lowercase().bytes().fold(7u32, |sum, byte| sum.wrapping_mul(31).wrapping_add(u32::from(byte)));
    tone(groups::COLOURS[(sum ^ sum >> 9) as usize % groups::COLOURS.len()])
}

#[derive(Clone, Copy, PartialEq)]
pub enum Glyph {
    Sliders,
    Key,
    Clock,
    Folder,
    Window,
    Lock,
    Save,
    Info,
    Power,
    Find,
    Left,
    Right,
    UpDown,
    Cross,
    Tick,
    Windows,
    Keyboard,
    Spark,
    Speaker,
    Mouse,
    Rows,
    Letters,
    Mail,
    Covered,
    Timer,
    Screen,
    Sheets,
    Person,
    Shield,
    Door,
    Larger,
    Again,
    Signs,
    Copies,
    Phone,
}

/// The cog, any part of a turn round.
pub fn cog(painter: &egui::Painter, spot: Rect, ink: Color32, round: f32) {
    let k = spot.width() / 24.0;
    let pen = Stroke::new((1.75 * k).max(1.3), ink);
    let teeth = 6;
    let points = (0..teeth).flat_map(|tooth| {
        let turn = (tooth as f32 / teeth as f32 + round) * std::f32::consts::TAU;
        [(-0.34, 7.6), (-0.20, 10.3), (0.20, 10.3), (0.34, 7.6)].map(|(more, far): (f32, f32)| spot.min + vec2(12.0 + far * (turn + more).sin(), 12.0 - far * (turn + more).cos()) * k)
    });
    painter.add(egui::Shape::closed_line(points.collect(), pen));
    painter.circle_stroke(spot.min + vec2(12.0, 12.0) * k, 3.4 * k, pen);
}

/// Small line drawings, laid out on a 24 by 24 grid and scaled to fit.
pub fn glyph(painter: &egui::Painter, which: Glyph, spot: Rect, ink: Color32) {
    let k = spot.width() / 24.0;
    let at = |x: f32, y: f32| spot.min + vec2(x, y) * k;
    let pen = Stroke::new((2.1 * k).max(1.35), ink);
    let path = |points: &[(f32, f32)]| {
        painter.add(egui::Shape::line(points.iter().map(|&(x, y)| at(x, y)).collect(), pen));
    };
    let ring = |x: f32, y: f32, r: f32| {
        painter.circle_stroke(at(x, y), r * k, pen);
    };
    let blob = |x: f32, y: f32, r: f32| {
        painter.circle_filled(at(x, y), r * k, ink);
    };
    let square = |x: f32, y: f32, w: f32, h: f32, r: f32| {
        painter.rect_stroke(Rect::from_min_size(at(x, y), vec2(w, h) * k), r * k, pen, egui::StrokeKind::Middle);
    };
    // Part of a circle, in degrees clockwise from the top.
    let arc = |x: f32, y: f32, r: f32, from: f32, to: f32| -> Vec<(f32, f32)> {
        (0..=20).map(|i| (from + (to - from) * i as f32 / 20.0).to_radians()).map(|turn| (x + r * turn.sin(), y - r * turn.cos())).collect()
    };
    match which {
        Glyph::Sliders => {
            path(&[(3.0, 8.0), (11.0, 8.0)]);
            path(&[(18.5, 8.0), (21.0, 8.0)]);
            ring(14.8, 8.0, 3.2);
            path(&[(3.0, 16.5), (5.5, 16.5)]);
            path(&[(13.0, 16.5), (21.0, 16.5)]);
            ring(9.2, 16.5, 3.2);
        }
        Glyph::Key => {
            ring(8.0, 16.0, 4.6);
            path(&[(11.4, 12.6), (20.0, 4.0)]);
            path(&[(16.2, 7.8), (19.4, 11.0)]);
        }
        Glyph::Clock => {
            ring(12.0, 12.0, 8.8);
            path(&[(12.0, 7.0), (12.0, 12.2), (15.4, 14.2)]);
        }
        Glyph::Folder => path(&[(3.2, 7.0), (4.4, 5.4), (9.6, 5.4), (11.8, 8.0), (19.6, 8.0), (20.8, 9.4), (20.8, 17.6), (19.6, 19.0), (4.4, 19.0), (3.2, 17.6), (3.2, 7.0)]),
        // The popup: a search box, and a row under it.
        Glyph::Window => {
            square(3.6, 3.6, 16.8, 16.8, 4.0);
            path(&[(3.6, 9.4), (20.4, 9.4)]);
            path(&[(8.0, 15.0), (16.0, 15.0)]);
        }
        Glyph::Lock => {
            square(4.8, 10.6, 14.4, 10.0, 3.0);
            let mut shackle = vec![(8.0, 10.6)];
            shackle.extend(arc(12.0, 7.6, 4.0, -90.0, 90.0));
            shackle.push((16.0, 10.6));
            path(&shackle);
        }
        // Down into a safe place.
        Glyph::Save => {
            path(&[(12.0, 3.4), (12.0, 14.4)]);
            path(&[(7.2, 10.0), (12.0, 14.8), (16.8, 10.0)]);
            path(&[(4.4, 20.0), (19.6, 20.0)]);
        }
        Glyph::Info => {
            ring(12.0, 12.0, 8.8);
            blob(12.0, 8.2, 1.3);
            path(&[(12.0, 11.6), (12.0, 16.0)]);
        }
        Glyph::Power => {
            path(&arc(12.0, 12.8, 8.0, 38.0, 322.0));
            path(&[(12.0, 3.2), (12.0, 11.6)]);
        }
        Glyph::Find => {
            ring(10.5, 10.5, 7.0);
            path(&[(15.6, 15.6), (20.8, 20.8)]);
        }
        Glyph::Left => path(&[(15.2, 4.6), (7.8, 12.0), (15.2, 19.4)]),
        Glyph::Right => path(&[(8.8, 4.6), (16.2, 12.0), (8.8, 19.4)]),
        Glyph::UpDown => {
            path(&[(7.6, 9.6), (12.0, 5.2), (16.4, 9.6)]);
            path(&[(7.6, 14.4), (12.0, 18.8), (16.4, 14.4)]);
        }
        Glyph::Cross => {
            path(&[(5.0, 5.0), (19.0, 19.0)]);
            path(&[(19.0, 5.0), (5.0, 19.0)]);
        }
        Glyph::Tick => path(&[(3.6, 12.6), (9.4, 18.4), (20.4, 6.2)]),
        Glyph::Windows => {
            for (x, y) in [(3.4, 3.4), (12.8, 3.4), (3.4, 12.8), (12.8, 12.8)] {
                painter.rect_filled(Rect::from_min_size(at(x, y), Vec2::splat(7.8 * k)), 1.4 * k, ink);
            }
        }
        Glyph::Keyboard => {
            square(2.4, 5.6, 19.2, 12.8, 3.2);
            for x in [7.0, 12.0, 17.0] {
                blob(x, 10.0, 1.25);
            }
            path(&[(8.2, 14.4), (15.8, 14.4)]);
        }
        // Something on its way, with where it was behind it.
        Glyph::Spark => {
            painter.circle_filled(at(16.0, 12.0), 4.6 * k, ink);
            for (y, x) in [(7.0, 5.4), (12.0, 2.8), (17.0, 5.4)] {
                path(&[(x, y), (9.0, y)]);
            }
        }
        Glyph::Speaker => {
            painter.add(egui::Shape::closed_line(vec![at(3.2, 9.4), at(6.8, 9.4), at(11.6, 5.0), at(11.6, 19.0), at(6.8, 14.6), at(3.2, 14.6)], pen));
            path(&arc(11.6, 12.0, 4.6, 48.0, 132.0));
            path(&arc(11.6, 12.0, 8.8, 48.0, 132.0));
        }
        Glyph::Mouse => {
            square(6.0, 2.8, 12.0, 18.4, 6.0);
            path(&[(12.0, 7.0), (12.0, 10.6)]);
        }
        Glyph::Rows => {
            for y in [5.6, 12.0, 18.4] {
                blob(4.6, y, 1.6);
                path(&[(9.4, y), (20.6, y)]);
            }
        }
        // First to last, from the top down.
        Glyph::Letters => {
            path(&[(3.4, 6.0), (13.6, 6.0)]);
            path(&[(3.4, 12.0), (10.6, 12.0)]);
            path(&[(3.4, 18.0), (7.6, 18.0)]);
            path(&[(17.4, 5.0), (17.4, 19.0)]);
            path(&[(13.8, 15.4), (17.4, 19.2), (21.0, 15.4)]);
        }
        Glyph::Mail => {
            square(2.8, 5.0, 18.4, 14.0, 3.0);
            path(&[(4.6, 7.8), (12.0, 13.4), (19.4, 7.8)]);
        }
        Glyph::Covered => {
            let lid = |up: f32| (0..=20).map(|i| i as f32 / 10.0 - 1.0).map(|u| (12.0 + 9.4 * u, 12.0 - up * (1.0 - u * u))).collect::<Vec<_>>();
            path(&lid(6.6));
            path(&lid(-6.6));
            blob(12.0, 12.0, 2.9);
            path(&[(4.6, 20.0), (19.4, 4.0)]);
        }
        Glyph::Timer => {
            ring(12.0, 13.4, 7.8);
            path(&[(12.0, 9.4), (12.0, 13.6)]);
            path(&[(9.2, 2.6), (14.8, 2.6)]);
        }
        Glyph::Screen => {
            square(2.8, 4.0, 18.4, 12.6, 2.6);
            path(&[(8.0, 20.4), (16.0, 20.4)]);
        }
        Glyph::Sheets => {
            square(8.6, 8.6, 12.0, 12.0, 3.0);
            path(&[(5.6, 15.2), (4.4, 14.8), (3.4, 13.6), (3.4, 6.2), (4.0, 4.4), (5.4, 3.5), (12.6, 3.4), (14.2, 4.0), (15.0, 5.4)]);
        }
        Glyph::Person => {
            ring(12.0, 7.8, 4.1);
            path(&(0..=20).map(|i| (i as f32 * 9.0 - 90.0).to_radians()).map(|turn| (12.0 + 7.8 * turn.sin(), 20.6 - 6.6 * turn.cos())).collect::<Vec<_>>());
        }
        Glyph::Shield => {
            let side = [(12.0, 2.8), (19.6, 5.8), (19.6, 11.4), (18.4, 15.4), (15.8, 18.8), (12.0, 21.2)];
            let other = side.iter().rev().skip(1).take(4).map(|(x, y)| (24.0 - x, *y));
            painter.add(egui::Shape::closed_line(side.iter().copied().chain(other).map(|(x, y)| at(x, y)).collect(), pen));
            path(&[(8.4, 11.8), (11.2, 14.6), (15.8, 9.4)]);
        }
        Glyph::Door => {
            path(&[(10.0, 3.6), (5.4, 3.6), (4.2, 4.8), (4.2, 19.2), (5.4, 20.4), (10.0, 20.4)]);
            path(&[(9.6, 12.0), (20.4, 12.0)]);
            path(&[(16.0, 7.4), (20.6, 12.0), (16.0, 16.6)]);
        }
        // A small letter and a large one.
        Glyph::Larger => {
            path(&[(2.6, 18.6), (6.0, 10.4), (9.4, 18.6)]);
            path(&[(3.9, 15.8), (8.1, 15.8)]);
            path(&[(10.6, 18.6), (16.0, 4.6), (21.4, 18.6)]);
            path(&[(12.6, 13.8), (19.4, 13.8)]);
        }
        Glyph::Again => {
            path(&arc(12.0, 12.0, 8.2, -30.0, 248.0));
            path(&[(4.4, 3.8), (7.6, 5.0), (6.6, 8.6)]);
        }
        Glyph::Signs => {
            path(&[(9.6, 3.6), (7.4, 20.4)]);
            path(&[(16.6, 3.6), (14.4, 20.4)]);
            path(&[(4.2, 8.8), (20.4, 8.8)]);
            path(&[(3.6, 15.2), (19.8, 15.2)]);
        }
        Glyph::Phone => {
            square(6.2, 2.8, 11.6, 18.4, 3.0);
            path(&[(10.6, 17.6), (13.4, 17.6)]);
        }
        Glyph::Copies => {
            square(3.6, 9.4, 16.8, 11.0, 3.0);
            path(&[(6.0, 6.0), (18.0, 6.0)]);
            path(&[(8.4, 2.8), (15.6, 2.8)]);
        }
    }
}
