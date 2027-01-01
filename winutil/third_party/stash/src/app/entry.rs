//! Adding, changing and removing passwords and codes.

use super::look::{self, FAINT, Sign, VALUE};
use super::settings::{card, glyph, rule};
use super::*;
use egui::{Id, Response};
use stash::{logins::REMOVED, make, strength};

/// A login while it's being filled in.
pub struct Draft {
    /// Nothing for a new one.
    id: Option<String>,
    /// Its row in the list as it was.
    row: Option<Row>,
    old: Fields,
    now: Fields,
    groups: BTreeSet<usize>,
    old_groups: BTreeSet<usize>,
    tags: tags::Picker,
    seen: bool,
    /// The password was made here, so how it's made can be changed.
    made: bool,
    /// How it's made is showing.
    options: bool,
    /// How often another one was made, which is how far round its arrow has gone.
    turns: u32,
    length: usize,
    symbols: bool,
    /// The website is only the one that goes with the name, until someone types another.
    guessed: bool,
    /// The usernames used most, and on how many logins. This one doesn't count.
    people: Vec<(String, usize)>,
    menu: Option<Menu>,
    /// A code for it: its key while it's being typed, and then what that makes.
    key: Zeroizing<String>,
    code: Option<Account>,
    /// The password was copied from its box, so a site may have it already.
    pub taken: bool,
    /// Said once that leaving loses the changes.
    warned: bool,
}

/// The usernames to choose from.
struct Menu {
    at: Option<usize>,
    /// Asked for with its button, so what's been typed doesn't matter.
    all: bool,
}

impl Draft {
    #[cfg(test)]
    pub fn icon(&self) -> &Option<String> {
        &self.now.icon
    }

    fn new(app: &App, row: Option<Row>, id: Option<String>, fields: Fields) -> Self {
        let groups: BTreeSet<usize> = (0..app.contents.groups.len()).filter(|&i| row.as_ref().is_some_and(|row| app.contents.groups[i].has(row))).collect();
        Self {
            people: people(app.logins(), id.as_deref()),
            id,
            row,
            old: fields.clone(),
            now: fields,
            old_groups: groups.clone(),
            tags: tags::Picker::new(&app.contents.groups, &groups),
            groups,
            seen: false,
            made: false,
            options: false,
            turns: 0,
            length: app.settings.make_length,
            symbols: app.settings.make_symbols,
            guessed: false,
            menu: None,
            key: Zeroizing::default(),
            code: None,
            taken: false,
            warned: false,
        }
    }

    #[cfg(test)]
    pub fn fill(&mut self, title: &str, username: &str, password: &str, groups: &[usize]) {
        (self.now.title, self.now.username, self.now.password) = (title.into(), username.into(), Zeroizing::new(password.into()));
        self.groups = groups.iter().copied().collect();
    }

    #[cfg(test)]
    pub fn username(&self) -> &str {
        &self.now.username
    }

    /// Whether a site may already have what's here and nowhere else.
    fn precious(&self) -> bool {
        self.code.is_some() || !self.now.password.is_empty() && if self.id.is_none() { self.changed() } else { self.now.password != self.old.password }
    }

    pub fn is_new(&self) -> bool {
        self.id.is_none()
    }

    pub fn changed(&self) -> bool {
        self.now != self.old || self.groups != self.old_groups || self.code.is_some() || !self.key.trim().is_empty() || self.taken
    }

    /// A group was put back at `at`, so the ones from there on moved along.
    pub fn shift_groups(&mut self, at: usize, group: &Group) {
        let within = self.row.as_ref().is_some_and(|row| group.has(row));
        for groups in [&mut self.groups, &mut self.old_groups] {
            *groups = groups.iter().map(|&g| if g < at { g } else { g + 1 }).chain(within.then_some(at)).collect();
        }
        self.tags.shift(at);
    }

    /// For later: nothing is written out when it's opened again, and leaving it still takes two clicks.
    pub fn put_aside(&mut self) {
        (self.seen, self.made, self.warned) = (false, false, false);
    }

    /// The password is written out because someone asked for that. One that was made here has to be seen.
    pub fn shown(&self) -> bool {
        self.seen && !self.made
    }

    pub fn cover(&mut self) {
        self.seen &= self.made;
    }

    /// Changes that would be lost. Says so the first time, and lets them go the second.
    fn holds_on(&mut self) -> bool {
        self.changed() && !std::mem::replace(&mut self.warned, true)
    }

    /// The code for the key that was typed or pasted. Its names come from the login once that's saved.
    fn typed_key(&self) -> Result<Account, String> {
        let mut account = Account::typed(&self.now.title, "", &self.key)?;
        account.issuer.clear();
        Ok(account)
    }

    fn ready(&self) -> bool {
        !self.now.title.trim().is_empty() && (!self.now.password.is_empty() || self.id.is_some() && self.old.password.is_empty()) && self.changed()
    }

    /// The website that goes with the name, for as long as nobody has typed another.
    fn guess_site(&mut self) {
        if self.id.is_none() && (self.guessed || self.now.url.trim().is_empty()) {
            self.now.url = icons::find(&self.now.title, "").and_then(icons::home).unwrap_or_default().to_owned();
            self.guessed = true;
        }
    }

    /// The names from the menu that fit what's been typed.
    fn offered(&self) -> Vec<(String, usize)> {
        let Some(menu) = &self.menu else { return Vec::new() };
        let typed = self.now.username.trim().to_lowercase();
        self.people.iter().filter(|(name, _)| menu.all || (name.to_lowercase().starts_with(&typed) && name.to_lowercase() != typed)).take(OFFERED).cloned().collect()
    }
}

/// How many of them are offered at a time: no more than there's room for, or the arrow keys would go on out of sight.
const OFFERED: usize = 5;

/// The usernames used most.
pub(super) fn people(logins: &[Login], except: Option<&str>) -> Vec<(String, usize)> {
    let mut found: Vec<(String, usize)> = Vec::new();
    let mut places: HashMap<String, usize> = HashMap::new();
    for login in logins.iter().filter(|l| Some(l.id.as_str()) != except && !l.username.trim().is_empty()) {
        let name = login.username.trim();
        let at = *places.entry(name.to_lowercase()).or_insert_with(|| {
            found.push((name.to_owned(), 0));
            found.len() - 1
        });
        found[at].1 += 1;
    }
    found.sort_by_key(|(_, many)| std::cmp::Reverse(*many));
    found
}

/// What a login for this address is called.
pub(super) fn site_name(host: &str) -> String {
    /// The logos' own names are all in small letters.
    const OWN: &[&str] = &["GitHub", "GitLab", "PayPal", "YouTube", "LinkedIn", "eBay", "TikTok", "WhatsApp", "OpenAI", "ChatGPT", "PlayStation", "DeviantArt", "SoundCloud", "DoorDash", "WordPress", "BitLocker", "AliExpress", "IKEA", "IMDb", "NVIDIA", "AMD", "ASUS", "BBC", "CNN", "ESPN", "GOG", "HBO", "IBM", "LG", "NBA", "UPS", "DHL", "FedEx", "X"];
    let Some(name) = icons::find("", host).map(|icon| icons::label(icon).into_owned()).filter(|name| !name.is_empty()) else { return host.to_owned() };
    if let Some(own) = OWN.iter().find(|own| own.eq_ignore_ascii_case(&name)) {
        return (*own).to_owned();
    }
    let mut letters = name.chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

pub const UNSAVED: &str = "Not saved yet. Do that again to leave without saving.";
const UNADDED: &str = "Nothing is added yet. Do that again to leave without adding it.";
const SAVE_FIRST: &str = "Save your changes first.";

#[derive(Clone, Default, PartialEq)]
struct Fields {
    title: String,
    username: String,
    password: Zeroizing<String>,
    url: String,
    notes: Zeroizing<String>,
    /// Picked by hand.
    icon: Option<String>,
}

impl App {
    /// Is there something on this page that isn't saved?
    pub(super) fn changed(&self, page: &Page) -> bool {
        match page {
            Page::Entry(draft) => draft.changed(),
            Page::Code { at, issuer, name, icon } => self.renamed(*at, issuer, name, icon),
            Page::TypeKey { new, .. } => new.changed(),
            Page::Group { at: Some(at), group } => self.contents.groups.get(*at).is_some_and(|g| g != group),
            Page::Group { at: None, group } => !group.name.trim().is_empty() || !group.members.is_empty(),
            _ => false,
        }
    }

    fn renamed(&self, at: usize, issuer: &str, name: &str, icon: &Option<String>) -> bool {
        self.contents.accounts.get(at).is_some_and(|a| a.issuer != issuer || a.name != name || a.icon != *icon)
    }

    /// Before leaving whatever page this is: true if something on it isn't saved, which it then says.
    pub fn unsaved(&mut self) -> bool {
        // A group that's changed is kept, whichever way its page is left.
        if self.keep_group() {
            return false;
        }
        if self.problem != UNADDED && matches!(&self.page, Page::Import(step) if step.offers(&self.contents.groups)) {
            self.problem = UNADDED.into();
            return true;
        }
        let stay = if let Page::Entry(draft) = &mut self.page { draft.holds_on() } else { self.problem != UNSAVED && self.changed(&self.page) };
        if stay {
            self.problem = UNSAVED.into();
        }
        stay
    }

    /// Before everything locks: a new password that a site may already have, but that nobody has pressed Save for. One too
    /// many can be removed again, and one that's typed over stays as an earlier one.
    pub fn keep_drafts(&mut self) -> Option<String> {
        self.keep_group();
        let page = match std::mem::replace(&mut self.page, Page::List) {
            page @ (Page::Entry(_) | Page::TypeKey { .. }) => Some(page),
            page => {
                self.page = page;
                self.unfinished.take()
            }
        };
        let open = match page {
            Some(Page::Entry(draft)) => Some(draft),
            Some(Page::TypeKey { login, new }) => return self.keep_new_code(login, &new),
            _ => None,
        };
        let mut draft = open?;
        if draft.code.is_none() && adding::is_whole(&draft.key) {
            draft.code = draft.typed_key().ok();
        }
        if self.passwords.is_none() || !draft.precious() {
            return None;
        }
        if draft.now.title.trim().is_empty() {
            // One that had a name keeps it: it was only being typed over.
            draft.now.title = if draft.old.title.trim().is_empty() { "Not saved yet".into() } else { draft.old.title.clone() };
        }
        let title = draft.now.title.trim().to_owned();
        self.store_entry(&draft).then_some(title)
    }

    /// A new one, which starts with a strong password of its own.
    pub fn new_entry(&mut self) {
        self.query.clear();
        let mut draft = Draft::new(self, None, None, Fields::default());
        self.make_password(&mut draft);
        // Nobody has done anything yet, so there's nothing to lose.
        draft.old.password = draft.now.password.clone();
        self.go(Page::Entry(Box::new(draft)));
    }

    /// The same with its name filled in, from looking for something that isn't here.
    pub fn new_entry_for(&mut self, name: String) {
        self.new_entry();
        if let Page::Entry(draft) = &mut self.page {
            draft.now.title = name;
            draft.guess_site();
            (draft.old.title, draft.old.url) = (draft.now.title.clone(), draft.now.url.clone());
        }
    }

    /// One for the page that's in front.
    pub fn new_entry_at(&mut self, host: &str) {
        self.new_entry();
        if let Page::Entry(draft) = &mut self.page {
            let name = site_name(host);
            (draft.now.title, draft.now.url, draft.guessed) = (name, host.to_owned(), true);
            (draft.old.title, draft.old.url) = (draft.now.title.clone(), draft.now.url.clone());
        }
    }

    /// Opens whatever a row is about to change it, in the settings.
    pub fn edit_row(&mut self, row: &Row) {
        // The popup may have been showing only half of it.
        let row = self.rows.iter().find(|r| r.key() == row.key() && r.ids == row.ids).unwrap_or(row).clone();
        self.pick(row.key());
        let Some(login) = row.login.and_then(|at| self.logins().get(at)) else {
            if let Some(at) = row.code.filter(|at| *at < self.contents.accounts.len()) {
                self.edit_code(at);
            }
            return;
        };
        let fields = Fields { title: login.title.clone(), username: login.username.clone(), password: login.password.clone(), url: login.url.clone(), notes: login.notes.clone(), icon: login.icon.clone() };
        let id = login.id.clone();
        let draft = Draft::new(self, Some(row), Some(id), fields);
        self.go(Page::Entry(Box::new(draft)));
    }

    pub fn edit_code(&mut self, at: usize) {
        let account = &self.contents.accounts[at];
        self.go(Page::Code { at, issuer: account.issuer.clone(), name: account.name.clone(), icon: account.icon.clone() });
    }

    pub fn entry_page(&mut self, ui: &mut egui::Ui, draft: &mut Draft) {
        let whole = ui.max_rect();
        // A menu or a box that's open goes first.
        let escape = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        let shut = escape && (self.shut_picker() || draft.menu.take().is_some() || draft.tags.close());
        let (cancel, mut save) = head(ui, whole, if draft.id.is_some() { "Edit password" } else { "New password" }, draft.ready());
        if cancel || escape && !shut {
            if draft.holds_on() {
                self.problem = UNSAVED.into();
            } else {
                self.back();
                return;
            }
        }
        let before = (draft.now.clone(), draft.groups.clone(), draft.key.clone(), draft.code.is_some());
        let inside = Rect::from_min_max(whole.min + vec2(20.0, HEAD), whole.max);
        ui.scope_builder(egui::UiBuilder::new().max_rect(inside), |ui| {
            ui.set_opacity(look::arrive(ui.ctx(), "form", (&draft.id, "password")));
            egui::ScrollArea::vertical().max_height(inside.height()).auto_shrink(false).show(ui, |ui| {
                // The bar has the margin beside it.
                ui.set_max_width(whole.width() - 40.0);
                ui.spacing_mut().item_spacing.y = 0.0;
                save |= self.naming(ui, draft);
                card(ui, |ui| {
                    save |= self.who(ui, draft);
                    rule(ui);
                    save |= self.secret(ui, draft);
                });
                ui.add_space(12.0);
                draft.tags.show(ui, &self.contents.groups, &mut draft.groups);
                ui.add_space(12.0);
                card(ui, |ui| self.its_code(ui, draft));
                ui.add_space(12.0);
                card(ui, |ui| notes(ui, &mut draft.now.notes, "Anything else worth keeping"));
                if let Some(id) = &draft.id {
                    ui.add_space(12.0);
                    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
                    if look::words(ui, pos2(rect.min.x + 14.0, rect.center().y), "Remove this password", ERROR.gamma_multiply(0.8), ERROR).clicked() {
                        self.remove_login(id);
                    }
                }
                ui.add_space(18.0);
            });
        });
        if self.moved {
            return;
        }
        if (&draft.now, &draft.groups, &draft.key, draft.code.is_some()) != (&before.0, &before.1, &before.2, before.3) {
            draft.warned = false;
            self.problem.clear();
        }
        if draft.now.title != before.0.title {
            draft.guess_site();
        }
        if save {
            self.save_entry(draft);
        }
        if !self.moved {
            self.trouble(ui, whole);
        }
    }

    /// The name in large letters beside its logo, with the website under it. True if Enter was pressed.
    fn naming(&mut self, ui: &mut egui::Ui, draft: &mut Draft) -> bool {
        let icon = icons::find(&draft.now.title, &rows::whole_host(&draft.now.url));
        let (first, site) = self.named(ui, icon, &mut draft.now.icon, &mut draft.now.title, "Name", Some(&mut draft.now.url));
        if site.as_ref().is_some_and(|site| site.changed()) {
            draft.guessed = false;
        }
        if std::mem::take(&mut self.fresh) && draft.id.is_none() {
            if draft.now.title.is_empty() {
                first.request_focus();
            } else {
                ui.memory_mut(|m| m.request_focus(Id::unique(("box", "Username"))));
            }
        }
        entered(ui, &first) || site.is_some_and(|site| entered(ui, &site))
    }

    /// The top of a form: a logo that comes by itself unless another was picked, a large box for the name and a small one under it.
    pub fn named(&mut self, ui: &mut egui::Ui, auto: Option<u16>, chosen: &mut Option<String>, name: &mut String, hint: &str, below: Option<&mut String>) -> (Response, Option<Response>) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 66.0), Sense::hover());
        let spot = Rect::from_min_size(rect.min + vec2(2.0, 2.0), Vec2::splat(46.0));
        self.icon_button(ui, spot, auto, chosen, name);
        let bare = |ui: &mut egui::Ui, spot: Rect, text: &mut String, id: &'static str, hint: &str, font: FontId, ink: Color32| {
            let edit = egui::TextEdit::singleline(text)
                .id(Id::unique(("box", id)))
                .frame(egui::Frame::NONE)
                .hint_text(RichText::new(hint).font(font.clone()).color(look().quiet.gamma_multiply(0.78)))
                .font(font)
                .text_color(ink)
                .align(Align2::LEFT_CENTER);
            let answer = ui.put(spot, edit);
            look::cursor_inside(ui.ctx(), answer.id, text);
            answer
        };
        let x = spot.max.x + 15.0;
        let top = if below.is_some() { rect.min.y } else { rect.min.y + 10.0 };
        let first = bare(ui, Rect::from_min_max(pos2(x, top), pos2(rect.max.x - 4.0, top + 29.0)), name, "Name", hint, bold(20.0), look().text);
        let second = below.map(|text| {
            let spot = Rect::from_min_max(pos2(x, rect.min.y + 29.0), pos2(rect.max.x - 4.0, rect.min.y + 49.0));
            bare(ui, spot, text, "Website", "Website", medium(13.0), look().quiet)
        });
        ui.advance_cursor_after_rect(rect);
        (first, second)
    }

    /// The username, with a menu of the ones used most. True if Enter was pressed to save.
    fn who(&mut self, ui: &mut egui::Ui, draft: &mut Draft) -> bool {
        let id = Id::unique(("box", "Username"));
        let has = ui.ctx().memory(|m| m.has_focus(id));
        let offered = draft.offered();
        let mut chosen = None;
        if has && !offered.is_empty() {
            let pressed = |key| ui.input_mut(|i| i.consume_key(Modifiers::NONE, key));
            if let Some(menu) = &mut draft.menu {
                if pressed(Key::ArrowDown) {
                    menu.at = Some(menu.at.map_or(0, |at| (at + 1).min(offered.len() - 1)));
                }
                if pressed(Key::ArrowUp) {
                    menu.at = menu.at.and_then(|at| at.checked_sub(1));
                }
                if menu.at.is_some() && pressed(Key::Enter) {
                    chosen = menu.at;
                }
            }
        } else if has && !draft.people.is_empty() && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowDown)) {
            draft.menu = Some(Menu { at: Some(0), all: true });
        }
        let room = if draft.people.is_empty() { 0.0 } else { 26.0 };
        let hint = if draft.id.is_none() { "Name or email" } else { "None" };
        let (rect, answer) = boxed(ui, "Username", hint, &mut draft.now.username, room, None);
        let long = ui.painter().layout_no_wrap(draft.now.username.clone(), medium(14.0), look().text).size().x;
        let end = rect.max.x - 12.0 - room;
        if !answer.has_focus() && long > end - rect.min.x - VALUE {
            look::fade(ui.painter(), Rect::from_min_max(pos2(end - 24.0, rect.min.y + 8.0), pos2(end + 1.0, rect.max.y - 8.0)), settings::surface_color());
        }
        if room > 0.0 {
            let open = draft.menu.is_some();
            if look::sign_button(ui, pos2(rect.max.x - 22.0, rect.center().y), 26.0, "people", Sign::UpDown, "Usernames you use", open, 0.0) {
                draft.menu = (!open).then_some(Menu { at: None, all: true });
                answer.request_focus();
            }
            // How common this one is, which also catches a slip of the finger.
            let many = draft.people.iter().find(|(name, _)| name.eq_ignore_ascii_case(draft.now.username.trim())).map_or(0, |(_, many)| *many);
            if many > 0 {
                let said = ui.painter().layout_no_wrap(format!("used on {many} other{}", if many == 1 { "" } else { "s" }), medium(12.5), FAINT);
                let start = rect.min.x + VALUE + long + 10.0;
                if start + said.size().x < rect.max.x - 40.0 {
                    ui.painter().galley(pos2(start, rect.center().y - said.size().y / 2.0), said, FAINT);
                }
            }
        }
        if answer.gained_focus() && draft.now.username.is_empty() || answer.changed() {
            draft.menu = Some(Menu { at: None, all: false });
        }
        let offered = draft.offered();
        let mut over = false;
        if let Some(menu) = &mut draft.menu
            && !offered.is_empty()
        {
            let spot = pos2(rect.min.x + VALUE - 12.0, rect.max.y - 4.0);
            (over, chosen) = drop_down(ui, spot, rect.max.x - 8.0 - spot.x, &offered, &mut menu.at, chosen);
        } else {
            motion::put(ui.ctx(), Id::unique("people come"), 0.0);
        }
        if let Some((name, _)) = chosen.and_then(|at| offered.into_iter().nth(at)) {
            draft.now.username = name;
            draft.menu = None;
            cursor_last(ui.ctx(), id, &draft.now.username);
            answer.request_focus();
        } else if !answer.has_focus() && !answer.gained_focus() && !over && !ui.memory(|m| m.has_focus(id)) {
            draft.menu = None;
        }
        entered(ui, &answer)
    }

    /// The password and what can be done about it. True if Enter was pressed.
    fn secret(&mut self, ui: &mut egui::Ui, draft: &mut Draft) -> bool {
        let shown = draft.seen;
        let mut colours = |ui: &egui::Ui, text: &dyn egui::TextBuffer, _: f32| ui.ctx().fonts_mut(|f| f.layout_job(look::typed(text.as_str())));
        let (rect, answer) = boxed(ui, "Password", "None", &mut draft.now.password, 56.0, Some((shown, &mut colours)));
        if answer.has_focus() && ui.ctx().output(|out| out.commands.iter().any(|c| matches!(c, egui::OutputCommand::CopyText(_)))) {
            draft.taken = true;
        }
        if answer.changed() && draft.made {
            // It's someone's own now.
            (draft.made, draft.options) = (false, false);
        }
        let (middle, id) = (rect.center().y, Id::unique("another"));
        let turn = motion::follow(ui.ctx(), id, draft.turns as f32, 0.45);
        if look::sign_button(ui, pos2(rect.max.x - 22.0, middle), 26.0, "another", Sign::Again, if draft.made { "Make another" } else { "Make a password" }, false, turn) {
            draft.turns += 1;
            self.make_password(draft);
        }
        let beside = pos2(rect.max.x - 50.0, middle);
        if draft.made {
            if look::sign_button(ui, beside, 26.0, "options", Sign::Options, "Length and symbols", draft.options, 0.0) {
                draft.options = !draft.options;
            }
        } else {
            if look::eye(ui, beside, "eye", draft.seen) {
                draft.seen = !draft.seen;
            }
        }
        if !draft.now.password.is_empty() {
            look::strength_bar(ui, strength::of(&draft.now.password, &[&draft.now.title, &draft.now.username]));
        }
        let open = motion::turn(ui.ctx(), Id::unique("maker"), draft.options, motion::QUICK);
        if open > 0.0 {
            self.maker(ui, draft, open);
        }
        entered(ui, &answer)
    }

    /// Its code: the one it has, or a place to put the key for one.
    fn its_code(&mut self, ui: &mut egui::Ui, draft: &mut Draft) {
        let have = draft.row.as_ref().and_then(|row| row.code);
        if let Some(account) = draft.code.as_ref().or_else(|| have.and_then(|at| self.account(at))) {
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::hover());
            look::called(ui.painter(), rect, "Code");
            let start = pos2(rect.min.x + VALUE, rect.center().y);
            popup::code_boxes(ui.painter(), start + vec2(popup::WIDE, 0.0), account, self.settings.hide_codes && !ui.rect_contains_pointer(rect));
            ui.ctx().request_repaint_after(popup::due(account).min(Duration::from_secs(3600)));
            let end = pos2(rect.max.x - 22.0, rect.center().y);
            if draft.code.is_some() {
                if cross(ui, end, "Leave the code out") {
                    draft.code = None;
                }
            } else if let Some(at) = have
                && look::chip(ui, pos2(rect.max.x - 10.0, end.y), "Open", false, true).0.clicked()
            {
                if draft.changed() {
                    self.problem = SAVE_FIRST.into();
                } else {
                    self.show_code(at);
                }
            }
            return;
        }
        let before = draft.key.len();
        let room = if platform::CAN_SCAN { 26.0 } else { 0.0 };
        let hint = if platform::CAN_SCAN { "Paste a key or scan it" } else { "Paste a key" };
        let (rect, answer) = boxed(ui, "Code", hint, &mut draft.key, room, None);
        if room > 0.0 && look::sign_button(ui, pos2(rect.max.x - 22.0, rect.center().y), 26.0, "scan", Sign::Scan, "Scan a QR code on your screen", false, 0.0) {
            self.scan_screen(ui.ctx());
        }
        // Pasted all at once, or done with: not while it's being typed, when half a key can look like a whole one.
        if draft.key.len() > before + 11 || answer.lost_focus() && !draft.key.trim().is_empty() {
            match draft.typed_key() {
                Ok(account) => {
                    draft.code = Some(account);
                    draft.key.zeroize();
                    answer.surrender_focus();
                }
                Err(why) if answer.lost_focus() => self.problem = why,
                Err(_) => {}
            }
        }
    }

    /// A setup link or a QR code that turned up while a login is being filled in is for that login.
    pub fn code_for_draft(&mut self, texts: &[String]) {
        let (otp::Import { accounts: mut found, .. }, problem) = gather(texts);
        let Page::Entry(draft) = &mut self.page else { return };
        if draft.row.as_ref().is_some_and(|row| row.code.is_some()) {
            self.complain("This login already has a code. Remove that one first, under Codes.");
        } else if found.len() == 1 {
            let account = found.remove(0);
            for (mine, theirs) in [(&mut draft.now.title, &account.issuer), (&mut draft.now.username, &account.name)] {
                if mine.trim().is_empty() {
                    mine.clone_from(theirs);
                }
            }
            draft.guess_site();
            draft.key.zeroize();
            (draft.code, draft.warned) = (Some(account), false);
        } else {
            let none = || problem.unwrap_or_else(|| "There's no code in that.".into());
            self.complain(if found.is_empty() { none() } else { "There's more than one code in that. Add them under Codes.".into() });
        }
    }

    /// What's wrong, floating at the foot so that nothing has to move for it.
    pub fn trouble(&self, ui: &egui::Ui, whole: Rect) {
        let here = motion::turn(ui.ctx(), Id::unique("trouble"), !self.problem.is_empty(), motion::QUICK);
        if self.problem.is_empty() {
            return;
        }
        let text = ui.painter().layout(self.problem.clone(), medium(13.0), ERROR, whole.width() - 80.0);
        // Above a message, if there is one.
        let up = if self.note.is_some() { 48.0 } else { 0.0 };
        let middle = pos2(whole.center().x, whole.max.y - 20.0 - up - text.size().y / 2.0 - 9.0 + 6.0 * (1.0 - here));
        let spot = Rect::from_center_size(middle, text.size() + vec2(32.0, 18.0));
        let mut painter = ui.painter().clone();
        painter.multiply_opacity(here);
        painter.add(egui::Shadow { offset: [0, 6], blur: 18, spread: 0, color: Color32::from_black_alpha(110) }.as_shape(spot, CornerRadius::same(12)));
        painter.rect(spot, CornerRadius::same(12), Color32::from_rgb(0x34, 0x38, 0x3B), Stroke::new(1.0, crate::app::overlay_ink(24)), egui::StrokeKind::Inside);
        painter.galley(spot.min + vec2(16.0, 9.0), text, ERROR);
    }

    pub fn remove_login(&mut self, id: &str) {
        let next = self.neighbour(id);
        let mut title = String::new();
        let done = self.edit(|_, passwords| {
            let Some(open) = passwords else { return };
            if let Some(at) = open.logins.iter().position(|l| l.id == id) {
                let gone = open.logins.remove(at);
                title = gone.title.clone();
                open.removed.insert(0, gone);
                open.removed.truncate(REMOVED);
            }
        });
        if done && !title.is_empty() {
            // Looked up just to be removed, so the search has nothing left to show.
            if rows::search(&self.rows, &self.query).iter().all(|row| row.login.is_none()) {
                self.query.clear();
            }
            if let Some(next) = next {
                self.pick(next);
            }
            self.back();
            self.say_gone(format!("{title} removed."), Gone::Login(0));
            sound::play(Sound::Gone);
        }
    }

    fn make_password(&mut self, draft: &mut Draft) {
        match make::password_of(draft.length, draft.symbols, self.settings.make_lookalikes) {
            Ok(new) => {
                draft.now.password = new;
                (draft.seen, draft.made) = (true, true);
            }
            Err(why) => self.complain(why),
        }
    }

    /// How long, and whether to use symbols. `open` is how much of it is there.
    fn maker(&mut self, ui: &mut egui::Ui, draft: &mut Draft, open: f32) {
        let (whole, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0 * open), Sense::hover());
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(whole).id_salt("maker"));
        ui.set_clip_rect(whole.intersect(ui.clip_rect()));
        ui.multiply_opacity(open);
        let y = whole.min.y + 14.0;
        ui.painter().text(pos2(whole.min.x + 14.0, y), Align2::LEFT_CENTER, "Length", medium(13.0), look().quiet);
        let track = Rect::from_center_size(pos2(whole.min.x + VALUE + 55.0, y), vec2(110.0, 22.0));
        let length = length_slider(&ui, track, draft.length);
        ui.painter().text(pos2(track.max.x + 14.0, y), Align2::LEFT_CENTER, draft.length, bold(13.0), look().text);
        let mut again = length != draft.length;
        draft.length = length;
        let flip = Rect::from_min_max(pos2(track.max.x + 40.0, y - 14.0), pos2(whole.max.x - 8.0, y + 14.0));
        let answer = ui.interact(flip, Id::unique("symbols"), Sense::click());
        answer.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, draft.symbols, "Symbols"));
        settings::ring(&ui, flip, 8, &answer, look().text);
        let switch = settings::toggle(&ui, answer.id.with("switch"), pos2(whole.max.x - 14.0, y), 17.0, draft.symbols);
        ui.painter().text(pos2(switch.min.x - 8.0, y), Align2::RIGHT_CENTER, "Symbols", medium(13.0), look().quiet);
        if answer.clicked() {
            draft.symbols = !draft.symbols;
            again = true;
        }
        if again {
            self.make_password(draft);
        }
    }

    pub fn save_entry(&mut self, draft: &mut Draft) {
        let now = &mut draft.now;
        for text in [&mut now.title, &mut now.username, &mut now.url] {
            *text = text.trim().to_owned();
        }
        if now.title.is_empty() {
            self.problem = "Give it a name, such as the site's.".into();
            return;
        }
        if draft.id.is_none() && now.password.is_empty() {
            self.problem = "Type a password, or have one made.".into();
            return;
        }
        if now.password.is_empty() && !draft.old.password.is_empty() {
            self.problem = "The password is empty. Type one, or go back to keep the old one.".into();
            return;
        }
        if draft.id.is_some() && !draft.changed() {
            self.back();
            return;
        }
        if draft.code.is_none() && !draft.key.trim().is_empty() {
            match draft.typed_key() {
                Ok(account) => draft.code = Some(account),
                Err(why) => {
                    self.problem = why;
                    return;
                }
            }
        }
        let (new, title) = (draft.id.is_none(), draft.now.title.clone());
        if !self.store_entry(draft) {
            return;
        }
        self.back();
        self.say(if new { format!("{title} added.") } else { format!("{title} saved.") });
        sound::play(Sound::Done);
    }

    /// Saves what's been filled in, whatever that is.
    fn store_entry(&mut self, draft: &Draft) -> bool {
        let id = match draft.id.clone().map_or_else(Login::new_id, Ok) {
            Ok(id) => id,
            Err(why) => {
                self.problem = why;
                return false;
            }
        };
        let (new, time) = (draft.id.is_none(), draft.now.password != draft.old.password || draft.id.is_none());
        let time = if time { super::now().as_secs() } else { 0 };
        let (fields, groups, row, made) = (draft.now.clone(), &draft.groups, &draft.row, &draft.tags.made);
        let code = draft.code.clone().map(|mut code| {
            if code.issuer.is_empty() {
                code.issuer.clone_from(&fields.title);
            }
            if code.name.is_empty() {
                code.name.clone_from(&fields.username);
            }
            code
        });
        let (mut kept, chosen) = (false, id.clone());
        let done = self.edit(|contents, passwords| {
            let Some(open) = passwords else { return };
            if new {
                open.logins.push(Login { id: id.clone(), ..Default::default() });
            }
            let Some(login) = open.logins.iter_mut().find(|l| l.id == id) else { return };
            (login.title, login.username, login.url, login.notes, login.icon) = (fields.title, fields.username, fields.url, fields.notes, fields.icon);
            login.set_password(fields.password, time);
            let had = contents.groups.len();
            contents.groups.extend(made.iter().cloned());
            for (i, group) in contents.groups.iter_mut().enumerate() {
                match row {
                    // One that was left alone here may have been changed in the popup meanwhile.
                    Some(row) => group.set(row, if groups.contains(&i) == draft.old_groups.contains(&i) { group.has(row) } else { groups.contains(&i) }),
                    None if groups.contains(&i) => drop(group.members.insert(id.clone())),
                    None => {}
                }
            }
            // The ones made here and then not wanted after all.
            let mut at = 0;
            contents.groups.retain(|_| {
                at += 1;
                at <= had || groups.contains(&(at - 1))
            });
            if let Some(code) = code {
                contents.links.retain(|_, login| login.as_ref() != Some(&id));
                contents.links.insert(code.id(), Some(id.clone()));
                put(&mut contents.accounts, code);
            }
            kept = true;
        });
        if done && kept {
            self.pick(chosen);
        } else if done {
            self.back();
            self.complain("Your passwords were locked in the meantime, so that wasn't saved.");
        }
        kept && done
    }

    // ------------------------------------------------------------ codes

    pub fn code_page(&mut self, ui: &mut egui::Ui, at: usize, issuer: &mut String, name: &mut String, icon: &mut Option<String>) {
        let whole = ui.max_rect();
        let changed = self.renamed(at, issuer, name, icon);
        let (cancel, mut save) = head(ui, whole, "Edit code", changed && !issuer.trim().is_empty());
        let escape = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        if cancel || escape && !self.shut_picker() {
            if !changed || self.problem == UNSAVED {
                self.back();
                return;
            }
            self.problem = UNSAVED.into();
        }
        if at >= self.contents.accounts.len() {
            self.back();
            return;
        }
        let before = (issuer.clone(), name.clone(), icon.clone());
        let inside = Rect::from_min_max(whole.min + vec2(20.0, HEAD), pos2(whole.max.x - 20.0, whole.max.y));
        ui.scope_builder(egui::UiBuilder::new().max_rect(inside), |ui| {
            ui.set_opacity(look::arrive(ui.ctx(), "form", (at, "code")));
            ui.spacing_mut().item_spacing.y = 0.0;
            self.fresh = false;
            let (first, _) = self.named(ui, icons::find(issuer, ""), icon, issuer, "Site or app", None);
            save |= entered(ui, &first);
            card(ui, |ui| {
                let (_, account) = boxed(ui, "Account", "None", name, 0.0, None);
                save |= entered(ui, &account);
            });
            ui.add_space(12.0);
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
            if look::words(ui, pos2(rect.min.x + 14.0, rect.center().y), "Remove this code", ERROR.gamma_multiply(0.8), ERROR).clicked() {
                if self.renamed(at, issuer, name, icon) && self.problem != UNSAVED {
                    self.problem = UNSAVED.into();
                } else {
                    let id = self.contents.accounts[at].id();
                    self.deeper(Stop::Code(id), Page::Remove { at });
                }
            }
        });
        if self.moved {
            return;
        }
        if (&*issuer, &*name, &*icon) != (&before.0, &before.1, &before.2) {
            self.problem.clear();
        }
        if save {
            let (issuer, name) = (issuer.trim().to_owned(), name.trim().to_owned());
            if issuer.is_empty() {
                self.problem = "Which site or app is it for?".into();
            } else if !self.renamed(at, &issuer, &name, icon) {
                self.back();
            } else if self.edit(|contents, _| (contents.accounts[at].issuer, contents.accounts[at].name, contents.accounts[at].icon) = (issuer, name, icon.clone())) {
                self.back();
                self.say("Saved.");
            }
        }
        if !self.moved {
            self.trouble(ui, whole);
        }
    }
}

/// How long a password should be, by dragging or with the arrow keys. Gives what it is now.
pub fn length_slider(ui: &egui::Ui, track: Rect, now: usize) -> usize {
    let y = track.center().y;
    let slide = ui.interact(track.expand2(vec2(7.0, 0.0)), Id::unique("length"), Sense::click_and_drag());
    slide.widget_info(|| egui::WidgetInfo::slider(true, now as f64, "Password length"));
    let span = (make::LONGEST - make::SHORTEST) as f32;
    let mut length = now;
    if let Some(at) = slide.interact_pointer_pos().filter(|_| slide.dragged() || slide.clicked()) {
        length = make::SHORTEST + (((at.x - track.min.x) / track.width()).clamp(0.0, 1.0) * span).round() as usize;
    }
    if slide.has_focus() {
        ui.memory_mut(|m| m.set_focus_lock_filter(slide.id, egui::EventFilter { horizontal_arrows: true, ..Default::default() }));
        let pressed = |key| ui.input(|i| i.key_pressed(key));
        length = (length + usize::from(pressed(Key::ArrowRight))).min(make::LONGEST).saturating_sub(usize::from(pressed(Key::ArrowLeft))).max(make::SHORTEST);
    }
    let x = track.min.x + (length - make::SHORTEST) as f32 / span * track.width();
    let painter = ui.painter();
    painter.rect_filled(Rect::from_min_max(pos2(track.min.x, y - 1.5), pos2(track.max.x, y + 1.5)), 1.5, crate::app::overlay_ink(32));
    painter.rect_filled(Rect::from_min_max(pos2(track.min.x, y - 1.5), pos2(x, y + 1.5)), 1.5, look::BLUE);
    painter.circle_filled(pos2(x, y), 6.5, Color32::WHITE);
    settings::ring(ui, Rect::from_center_size(pos2(x, y), Vec2::splat(20.0)), 10, &slide, look().text);
    length
}

/// How tall the top of a form is.
pub const HEAD: f32 = 62.0;

/// The top of a form: what it is, a way out and a way to keep it. Whether each was pressed.
pub fn head(ui: &egui::Ui, whole: Rect, title: &str, ready: bool) -> (bool, bool) {
    let y = whole.min.y + 32.0;
    let cancel = look::words(ui, pos2(whole.min.x + 22.0, y), "Cancel", look().quiet, look().text).clicked();
    ui.painter().text(pos2(whole.center().x, y), Align2::CENTER_CENTER, title, bold(14.0), look().text);
    let inset = if crate::integrated() { 16.0 } else { 50.0 };
    let save = look::chip(ui, pos2(whole.max.x - inset, y), "Save", true, ready).0.clicked();
    (cancel, save)
}

pub fn entered(ui: &egui::Ui, answer: &Response) -> bool {
    answer.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
}

pub type Colours<'a> = (bool, &'a mut dyn FnMut(&egui::Ui, &dyn egui::TextBuffer, f32) -> std::sync::Arc<egui::Galley>);

/// A line of a card to type in. `keep` leaves room at the right for buttons, and `secret` is for a password: whether it
/// shows, and its colours if so.
pub fn boxed(ui: &mut egui::Ui, label: &str, hint: &str, text: &mut String, keep: f32, secret: Option<Colours<'_>>) -> (Rect, Response) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::hover());
    let inside = Rect::from_min_max(pos2(rect.min.x + VALUE, rect.min.y + 6.0), pos2(rect.max.x - 12.0 - keep, rect.max.y - 6.0));
    let mut edit = egui::TextEdit::singleline(text)
        .id(Id::unique(("box", label)))
        .frame(egui::Frame::NONE)
        .hint_text(RichText::new(hint).color(look().quiet.gamma_multiply(0.7)))
        .align(Align2::LEFT_CENTER);
    match secret {
        Some((true, colours)) => edit = edit.layouter(colours),
        Some((false, _)) => edit = edit.password(true),
        None => {}
    }
    let answer = ui.put(inside, edit);
    look::cursor_inside(ui.ctx(), answer.id, text);
    let lit = motion::turn(ui.ctx(), answer.id.with("lit"), answer.has_focus(), motion::QUICK);
    // The one being typed in has its label lit.
    ui.painter().text(pos2(rect.min.x + 14.0, rect.center().y), Align2::LEFT_CENTER, label, medium(13.0), look().quiet.lerp_to_gamma(look().text, lit));
    ui.advance_cursor_after_rect(rect);
    (rect, answer)
}

/// The usernames under their box. Says whether the mouse is over them, and which one was picked.
fn drop_down(ui: &egui::Ui, spot: egui::Pos2, wide: f32, offered: &[(String, usize)], at: &mut Option<usize>, chosen: Option<usize>) -> (bool, Option<usize>) {
    const LINE: f32 = 32.0;
    let tall = LINE * offered.len() as f32 + 10.0;
    let mut chosen = chosen;
    let shown = egui::Area::new(Id::unique("people menu")).order(egui::Order::Foreground).fixed_pos(spot).constrain(false).fade_in(false).show(ui.ctx(), |ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(wide, tall), Sense::click());
        ui.set_opacity(motion::follow(ui.ctx(), Id::unique("people come"), 1.0, motion::QUICK));
        let painter = ui.painter().clone();
        painter.add(egui::Shadow { offset: [0, 8], blur: 22, spread: 0, color: Color32::from_black_alpha(120) }.as_shape(rect, CornerRadius::same(11)));
        painter.rect(rect, CornerRadius::same(11), Color32::from_rgb(0x2C, 0x30, 0x33), Stroke::new(1.0, crate::app::overlay_ink(26)), egui::StrokeKind::Inside);
        for (i, (name, many)) in offered.iter().enumerate() {
            let line = Rect::from_min_size(rect.min + vec2(5.0, 5.0 + LINE * i as f32), vec2(wide - 10.0, LINE));
            let answer = ui.interact(line, Id::unique(("person", i)), Sense::click());
            answer.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Use {name}")));
            if answer.hovered() && ui.input(|i| i.pointer.delta() != Vec2::ZERO) {
                *at = Some(i);
            }
            if *at == Some(i) {
                painter.rect_filled(line.shrink2(vec2(0.0, 1.0)), CornerRadius::same(7), look::BLUE);
            }
            let ink = if *at == Some(i) { crate::app::overlay_ink(200) } else { look().quiet };
            let count = painter.text(pos2(line.max.x - 9.0, line.center().y), Align2::RIGHT_CENTER, many, medium(12.0), ink);
            super::line(&painter, pos2(line.min.x + 8.0, line.center().y - 8.5), count.min.x - line.min.x - 18.0, name, medium(13.5), look().text);
            if answer.clicked() {
                chosen = Some(i);
            }
        }
    });
    (shown.response.contains_pointer() || ui.ctx().pointer_latest_pos().is_some_and(|p| shown.response.rect.contains(p)), chosen)
}

/// A small cross.
fn cross(ui: &egui::Ui, middle: egui::Pos2, name: &str) -> bool {
    let spot = Rect::from_center_size(middle, Vec2::splat(26.0));
    let answer = ui.interact(spot, Id::unique(("cross", name)), Sense::click());
    answer.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    let over = motion::turn(ui.ctx(), answer.id, answer.hovered() || answer.has_focus(), motion::QUICK);
    ui.painter().rect_filled(spot, CornerRadius::same(7), crate::app::overlay_ink((over * 20.0) as u8));
    settings::ring(ui, spot, 7, &answer, look().text);
    glyph(ui.painter(), Glyph::Cross, spot.shrink(7.0), look().quiet.lerp_to_gamma(look().text, over));
    answer.clicked()
}

/// Puts the cursor after the last letter, where someone who goes on typing expects it.
fn cursor_last(ctx: &egui::Context, id: Id, text: &str) {
    let mut state = egui::TextEdit::load_state(ctx, id).unwrap_or_default();
    let last = egui::text::CCursor::new(text.chars().count());
    state.cursor.set_char_range(Some(egui::text::CCursorRange::one(last)));
    egui::TextEdit::store_state(ctx, id, state);
}

/// A box to type in, with what it's for on its left. `keep` leaves room at the right for buttons.
pub fn labelled(ui: &mut egui::Ui, label: &str, hint: &str, text: &mut String, hidden: bool, keep: f32) -> egui::Response {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::hover());
    let inside = Rect::from_min_max(pos2(rect.min.x + 160.0, rect.min.y + 6.0), pos2(rect.max.x - 14.0 - keep, rect.max.y - 6.0));
    let answer = ui.put(
        inside,
        egui::TextEdit::singleline(text)
            .password(hidden)
            .frame(egui::Frame::NONE)
            .hint_text(RichText::new(hint).color(look().quiet.gamma_multiply(0.78)))
            .align(Align2::LEFT_CENTER),
    );
    look::cursor_inside(ui.ctx(), answer.id, text);
    // The one being typed in has its label lit.
    let ink = if answer.has_focus() { look().text } else { look().quiet };
    line(ui.painter(), pos2(rect.min.x + 14.0, rect.center().y - 8.0), 140.0, label, medium(14.0), ink);
    ui.advance_cursor_after_rect(rect);
    answer
}

/// Notes, with as many lines as they take.
fn notes(ui: &mut egui::Ui, text: &mut String, hint: &str) {
    let rows = text.lines().count().clamp(1, 6);
    let label = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), 46.0));
    ui.add_space(14.0);
    let answer = ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.add_space(VALUE);
        ui.add(
            egui::TextEdit::multiline(text)
                .id(Id::unique(("box", "Notes")))
                .frame(egui::Frame::NONE)
                .hint_text(RichText::new(hint).color(look().quiet.gamma_multiply(0.7)))
                .desired_rows(rows)
                .desired_width(ui.available_width() - 14.0),
        )
    });
    look::cursor_inside(ui.ctx(), answer.inner.id, text);
    ui.add_space(14.0);
    let lit = motion::turn(ui.ctx(), Id::unique("notes lit"), answer.inner.has_focus(), motion::QUICK);
    ui.painter().text(label.left_center() + vec2(14.0, 0.0), Align2::LEFT_CENTER, "Notes", medium(13.0), look().quiet.lerp_to_gamma(look().text, lit));
}

/// "2026-12-26" as people write it.
pub fn day(date: &str) -> String {
    look::written(date, false)
}
