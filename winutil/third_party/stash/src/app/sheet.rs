//! The small sheet right under a box in some other window: the logins for the page it's on, and nothing else. Which ones those are is
//! worked out in fill.rs, and boxes.rs puts them in.

use super::{
    look::BLUE,
    making::Making,
    popup::{ROUND, SIDE, code_for, digits, due, raise, tick},
    settings::{surface_color, GRASS, glyph, lit, pushed, ring},
    *,
};
use crate::fill::{Order, Seen, Why, fits, mistaken};
use egui::{Id, Painter, Pos2};
use stash::{rows::whole_host, step};

/// What someone said yes to before is kept in here, sealed with a key that needs the master password.
const SAID: &str = "filled.dat";
const FOR: &[u8] = b"filled in";

const TOP: f32 = 44.0;
/// How many are in view at once.
const MANY: usize = 4;
const CODE_CARD: f32 = 70.0;
const FIND: f32 = 38.0;
/// How long "Filled in" is there before it goes.
const SAYS: Duration = Duration::from_millis(480);
/// How long a login counts as the one that's being made: some sites ask for things one after another, or once more.
const JUST_MADE: Duration = Duration::from_secs(15 * 60);
/// Behind a warning.
const WARM: Color32 = Color32::from_rgb(0x2B, 0x27, 0x1D);

pub struct Sheet {
    pub(super) seen: Seen,
    /// Looking through all of them, not just the ones that are for this page.
    looking: bool,
    /// The one that was picked although it isn't surely for this page.
    pub(super) asks: Option<String>,
    pub(super) work: Option<mpsc::Receiver<Result<(), Why>>>,
    /// Which one went in, and when.
    pub(super) done: Option<(String, Instant)>,
    /// A new one for this page, with a bar of its own instead of all this.
    pub(super) making: Option<Making>,
    /// Asked for with a button.
    wants_new: bool,
    /// The boxes don't take it, so from here on it's copied.
    copies: bool,
    /// Whoever has just signed in wants that one's code, so it stays the first one until this closes.
    first: Option<String>,
}

/// How surely a login is for what's in front.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Fit {
    Sure,
    /// The same owner's, but another address.
    Near,
    /// It has no address yet.
    Unknown,
    Other,
}

impl Sheet {
    fn new(seen: Seen) -> Self {
        Self { seen, looking: false, asks: None, work: None, done: None, making: None, wants_new: false, copies: false, first: None }
    }

    /// What's left of it once the passwords are locked: where it is, and that it asks for the master password.
    pub fn locked(self) -> Option<Self> {
        self.done.is_none().then(|| Self::new(self.seen))
    }

    /// The page only asks for a code.
    fn code_only(&self) -> bool {
        self.seen.code && !self.seen.user && !self.seen.password
    }

    pub(super) fn page(&self) -> Option<&str> {
        self.seen.page.as_ref().map(|page| page.host.as_str())
    }
}

impl App {
    /// It's known by now what was in front when this was opened.
    pub(super) fn see(&mut self, seen: Option<Seen>) {
        let ready = !self.in_settings && !self.menu && self.window.visible() && matches!(self.page, Page::List | Page::Locked | Page::Unlock);
        // Without any password there's nothing to fill in, but one can be made. While everything's locked nobody knows.
        let any = self.has_passwords() || self.lock.is_none();
        let first = |seen: &Seen| self.passwords.is_some() && seen.fresh.as_ref().is_some_and(|fresh| fresh.likely);
        let Some(seen) = seen.filter(|seen| ready && (any || first(seen)) && self.settings.fills) else {
            platform::settle_at(None);
            return;
        };
        let at = seen.at;
        let (user_only, sheet) = (!seen.password && !seen.code, Sheet::new(seen));
        // A box for a name can be for many things, so then it has to be a page there's something for.
        if user_only && sheet.seen.fresh.is_none() && self.passwords.is_some() && self.offers_for(&sheet).is_empty() && self.mistaken_for(&sheet).is_none() {
            platform::settle_at(None);
            return;
        }
        // What was typed meanwhile was for the popup, and stays: the master password, or what to look for.
        let first = self.wants_code().map(str::to_owned);
        self.sheet = Some(Sheet { looking: !self.query.trim().is_empty() && self.passwords.is_some(), first, ..sheet });
        (self.selected, self.scrolled, self.opened) = (0, 0, Instant::now());
        if self.passwords.is_none() && matches!(self.page, Page::List) {
            // Typed while the codes were showing, by someone who knows what the sheet asks for.
            let typed = Zeroizing::new(std::mem::take(&mut self.query));
            self.first.insert_str(0, &typed);
            self.fresh = true;
        }
        self.moved = true;
        platform::settle_at(Some(at));
        self.ctx.request_repaint();
    }

    // ------------------------------------------------------------ what's remembered

    pub(super) fn read_said(&mut self) {
        let key = self.passwords.as_ref().and(self.lock.as_ref()).and_then(|lock| lock.key_for(FOR));
        self.said = key.and_then(|key| step::open_beside(&key, &vault::read(&self.folder.join(SAID)).ok()?).ok()).unwrap_or_default();
    }

    /// If it can't be written, it's only asked once more the next time.
    pub(super) fn write_said(&mut self) {
        let path = self.folder.join(SAID);
        if self.lent || (self.said.is_empty() && !path.exists()) {
            return;
        }
        if let Some(sealed) = self.lock.as_ref().and_then(|lock| lock.key_for(FOR)).and_then(|key| step::seal_beside(&key, &self.said).ok()) {
            let _ = vault::write(&path, &sealed);
        }
    }

    // ------------------------------------------------------------ which ones

    /// The ones for what's in front, best first, and whether each may go in without asking.
    pub(super) fn offers_for(&self, sheet: &Sheet) -> Vec<(Row, bool)> {
        let all = fits(&sheet.seen, &self.rows, self.logins(), &self.said);
        let mut out: Vec<(Row, bool)> = all.into_iter().map(|(at, sure)| (self.rows[at].clone(), sure)).filter(|(row, _)| !sheet.code_only() || row.code.is_some()).collect();
        if let Some(at) = sheet.first.as_ref().filter(|_| sheet.code_only()).and_then(|key| out.iter().position(|(row, _)| row.key() == *key)) {
            out[..=at].rotate_right(1);
        }
        if let Some(at) = self.just_made(sheet).and_then(|id| out.iter().position(|(row, _)| row.ids.iter().any(|one| one == id))) {
            out[..=at].rotate_right(1);
        }
        out
    }

    fn found_for(&self, sheet: &Sheet) -> Vec<Row> {
        let whole = |row: &&Row| if sheet.code_only() { row.code.is_some() } else { row.login.is_some() };
        let typed = self.query.trim();
        if typed.is_empty() {
            return self.rows.iter().filter(whole).cloned().collect();
        }
        rows::search(&self.rows, typed).into_iter().filter(whole).cloned().collect()
    }

    pub(super) fn mistaken_for(&self, sheet: &Sheet) -> Option<String> {
        mistaken(sheet.page()?, self.logins().iter().map(|login| login.url.as_str()))
    }

    fn fit_of(&self, sheet: &Sheet, row: &Row) -> Fit {
        if let Some((_, sure)) = self.offers_for(sheet).into_iter().find(|(one, _)| one.key() == row.key()) {
            return if sure { Fit::Sure } else { Fit::Near };
        }
        let bare = row.login.and_then(|at| self.logins().get(at)).is_none_or(|login| whole_host(&login.url).is_empty());
        match sheet.page() {
            // It was picked by hand for the program that's in front, which its name at the top says.
            None => Fit::Sure,
            // On a page that only looks like one of the others, nothing is kept.
            Some(_) if bare && self.mistaken_for(sheet).is_none() => Fit::Unknown,
            Some(_) => Fit::Other,
        }
    }

    // ------------------------------------------------------------ filling in

    fn take_for(&mut self, sheet: &mut Sheet, row: &Row) {
        if sheet.copies {
            if sheet.code_only() { self.copy_code(row) } else { self.copy_password(row) }
        } else if self.fit_of(sheet, row) == Fit::Sure {
            self.fill_in(sheet, row);
        } else {
            (sheet.asks, sheet.looking) = (Some(row.key()), false);
            self.query.clear();
            self.moved = true;
        }
    }

    /// Someone said yes.
    fn allow(&mut self, sheet: &mut Sheet, row: &Row) {
        match self.fit_of(sheet, row) {
            Fit::Unknown if row.login.is_some() => {
                let (host, at) = (sheet.page().unwrap_or_default().to_owned(), row.login);
                self.edit(|_, open| {
                    if let Some(login) = open.zip(at).and_then(|(open, at)| open.logins.get_mut(at)) {
                        login.url = host;
                    }
                });
            }
            Fit::Near => {
                self.said.insert(sheet.seen.name(), row.key());
                self.write_said();
            }
            // Asked every time: the address decides, and this isn't it.
            _ => {}
        }
        // Its place may be another one since.
        let row = self.rows.iter().find(|one| one.key() == row.key()).unwrap_or(row).clone();
        self.fill_in(sheet, &row);
    }

    fn fill_in(&mut self, sheet: &mut Sheet, row: &Row) {
        if sheet.work.is_some() || sheet.done.is_some() || sheet.seen.page.as_ref().is_some_and(|page| !page.sealed) {
            return;
        }
        let seen = &sheet.seen;
        let mut order = Order::default();
        (order.places, order.page) = (seen.places.clone(), seen.page.clone());
        // The one that was just made, where it's asked for again: maybe twice.
        if let Some(fresh) = seen.fresh.as_ref().filter(|_| self.just_made(sheet).is_some_and(|id| row.ids.iter().any(|one| one == id))) {
            order.places.again = fresh.passwords.iter().filter(|place| **place != seen.places.password).cloned().collect();
        }
        if let Some(login) = row.login.and_then(|at| self.logins().get(at)) {
            if seen.user {
                order.user.clone_from(&login.username);
            }
            if seen.password {
                order.password.push_str(&login.password);
            }
        }
        let code = self.rows.iter().find(|one| one.key() == row.key()).and_then(|one| one.code);
        let mut spent = None;
        if let Some((at, account)) = code.filter(|_| seen.code).and_then(|at| Some((at, self.account(at)?))) {
            order.code = account.code_at(now().as_secs());
            spent = matches!(account.kind, Kind::Counter { .. }).then_some(at);
        }
        if order.user.is_empty() && order.password.is_empty() && order.code.is_empty() {
            self.complain("There's nothing in it for this.");
            return;
        }
        if seen.page.is_none() && self.said.get(&seen.name()) != Some(&row.key()) {
            self.said.insert(seen.name(), row.key());
            self.write_said();
        }
        self.note = None;
        // Its code is what's asked for next.
        self.code_next = (code.is_some() && order.code.is_empty()).then(|| (row.key(), Instant::now()));
        self.was_used(row, spent);
        let (send, receive) = mpsc::channel();
        let ctx = self.ctx.clone();
        platform::fill(order, move |how| {
            let _ = send.send(how);
            ctx.request_repaint();
        });
        (sheet.work, sheet.asks) = (Some(receive), Some(row.key()));
    }

    /// Whether it went in.
    pub(super) fn hear_filled(&mut self) {
        let Some(mut sheet) = self.sheet.take() else { return };
        if let Some(how) = sheet.work.as_ref().and_then(|work| work.try_recv().ok()) {
            sheet.work = None;
            let key = sheet.asks.take().unwrap_or_default();
            let making = sheet.making.take();
            match how {
                Ok(()) if making.is_some() => {
                    sound::play(Sound::Copy);
                    self.made(&mut sheet, making);
                }
                Ok(()) => {
                    sound::play(Sound::Copy);
                    sheet.done = Some((key, Instant::now()));
                }
                Err(why) => {
                    self.code_next = None;
                    // On another page it isn't known whose it is, so there's nothing more to be done here.
                    sheet.copies = why != Why::Changed;
                    self.complain(why.text());
                }
            }
            self.ctx.request_repaint();
        }
        self.sheet = Some(sheet);
    }

    // ------------------------------------------------------------ the page

    pub(super) fn sheet_page(&mut self, ui: &mut egui::Ui) {
        self.moved = false;
        let Some(mut sheet) = self.sheet.take() else { return };
        if self.draw_sheet(ui, &mut sheet) && self.window.visible() && !self.in_settings {
            self.sheet = Some(sheet);
        }
    }

    /// False once it's over, or something else takes its place.
    fn draw_sheet(&mut self, ui: &mut egui::Ui, sheet: &mut Sheet) -> bool {
        drop_held(ui);
        let ctx = ui.ctx().clone();
        let whole = Rect::from_min_size(ui.cursor().min - Vec2::splat(MARGIN), vec2(WIDTH, 0.0));
        let inside = Rect::from_min_max(pos2(whole.min.x + SIDE, whole.min.y + TOP), pos2(whole.max.x - SIDE, f32::INFINITY));
        if let Some((_, when)) = &sheet.done {
            let says = if sheet.making.is_some() { SAYS * 2 } else { SAYS };
            match says.checked_sub(when.elapsed()) {
                Some(left) => ctx.request_repaint_after(left),
                None => {
                    self.leave();
                    return false;
                }
            }
        }
        if self.copied.is_none() && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            if sheet.work.is_none() && (sheet.looking || sheet.asks.is_some()) {
                (sheet.looking, sheet.asks) = (false, None);
                self.query.clear();
                (self.selected, self.scrolled, self.moved) = (0, 0, true);
                return true;
            }
            self.leave();
            return false;
        }

        let open = self.passwords.is_some();
        let sealed = sheet.seen.page.as_ref().is_none_or(|page| page.sealed);
        let odd = !sealed || (open && self.mistaken_for(sheet).is_some());
        let can_look = open && sealed && sheet.work.is_none() && sheet.done.is_none();
        if can_look && !odd && !sheet.looking && sheet.asks.is_none() && sheet.making.is_none() && self.makes_here(sheet) {
            self.start_making(sheet);
        }
        if sheet.making.is_some() && !sheet.looking {
            if !typed(ui) || !can_look || !Self::looks_instead(sheet) {
                let bottom = self.new_bar(ui, whole, sheet);
                if !self.moved {
                    self.note_under(ui, whole, bottom);
                }
                return true;
            }
            self.look_through(sheet);
        }
        if self.sheet_head(ui, whole, sheet, odd, can_look) {
            (sheet.looking, sheet.asks, sheet.copies) = (!sheet.looking, None, sheet.copies);
            self.query.clear();
            (self.selected, self.scrolled, self.fresh, self.moved) = (0, 0, true, true);
            return true;
        }

        let mut room = ui.new_child(egui::UiBuilder::new().max_rect(inside));
        room.spacing_mut().item_spacing.y = 0.0;
        let stays = if !sealed {
            self.not_sealed(&mut room)
        } else if !open {
            self.locked_sheet(&mut room);
            true
        } else {
            self.open_sheet(&mut room, sheet)
        };
        if !stays || self.moved || self.in_settings {
            return stays;
        }
        if !self.noted {
            if self.note.is_some() {
                room.add_space(7.0);
            }
            self.draw_note(&mut room);
            self.noted = true;
        }
        self.took(ui, whole, room.min_rect().max.y.max(inside.min.y) + SIDE);
        true
    }

    /// The bar is all there is, unless there's something to say.
    fn note_under(&mut self, ui: &mut egui::Ui, whole: Rect, bottom: f32) {
        let mut end = bottom;
        if !std::mem::replace(&mut self.noted, true) && self.note.is_some() {
            let mut room = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(pos2(whole.min.x + SIDE, bottom), pos2(whole.max.x - SIDE, f32::INFINITY))));
            self.draw_note(&mut room);
            end = room.min_rect().max.y + SIDE;
        }
        self.took(ui, whole, end);
    }

    /// Whether a login was made for this page a moment ago.
    fn just_made(&self, sheet: &Sheet) -> Option<&str> {
        self.made_for.as_ref().filter(|(_, there, when)| Some(there.as_str()) == sheet.page() && when.elapsed() < JUST_MADE).map(|(id, ..)| id.as_str())
    }

    /// Whether there's a page here that a login is to be made for.
    fn makes_here(&self, sheet: &Sheet) -> bool {
        let Some(fresh) = sheet.seen.fresh.as_ref().filter(|_| sheet.page().is_some()) else { return false };
        if sheet.wants_new {
            return true;
        }
        let offers = self.offers_for(sheet);
        fresh.likely && (offers.is_empty() || fresh.sure && !self.just_made(sheet).is_some_and(|id| offers.iter().any(|(row, _)| row.ids.iter().any(|one| one == id))))
    }

    /// Where it is, in a word. True if the magnifying glass was pressed.
    fn sheet_head(&mut self, ui: &egui::Ui, whole: Rect, sheet: &Sheet, odd: bool, can_look: bool) -> bool {
        let middle = whole.min.y + TOP / 2.0;
        let spot = Rect::from_center_size(pos2(whole.min.x + 24.0, middle), Vec2::splat(16.0));
        let place = sheet.seen.place();
        if sheet.page().is_none() {
            let picture = icons::find(place, "").and_then(|icon| self.picture(ui.ctx(), icon));
            match picture {
                Some(picture) => look::big_logo(ui.painter(), spot.expand(1.0), Some(&picture), place),
                None => glyph(ui.painter(), Glyph::Window, spot, look().quiet),
            }
        } else if odd {
            careful(ui.painter(), spot);
        } else {
            glyph(ui.painter(), Glyph::Lock, spot, GRASS);
        }
        let end = whole.max.x - if can_look { 48.0 } else { 16.0 };
        let start = whole.min.x + 40.0;
        let text = cut_start(ui.painter(), end - start, place, bold(14.0));
        ui.painter().text(pos2(start, middle), Align2::LEFT_CENTER, text, bold(14.0), look().text);
        let name = if sheet.looking { "Back" } else { "Look through all of them" };
        can_look && Self::corner_button(ui, pos2(whole.max.x - 24.0, middle), name, |painter, spot, ink, _| glyph(painter, if sheet.looking { Glyph::Cross } else { Glyph::Find }, spot.shrink(1.5), ink))
    }

    fn locked_sheet(&mut self, ui: &mut egui::Ui) {
        ui.add_space(2.0);
        let spot = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), 0.0));
        if self.door(ui, spot, 64.0) {
            self.page = Page::List;
            (self.selected, self.scrolled, self.fresh, self.moved) = (0, 0, true, true);
            self.opened = Instant::now();
        }
    }

    fn not_sealed(&mut self, ui: &mut egui::Ui) -> bool {
        if self.card(ui, true, None, "This page isn't encrypted", "Others could read what goes in, so Stash won't fill it in.", &["Open Stash"]) == Some(0) {
            self.leave_sheet();
            return false;
        }
        true
    }

    /// On to the popup itself, where it always is.
    fn leave_sheet(&mut self) {
        platform::settle_at(None);
        (self.selected, self.scrolled, self.fresh, self.moved) = (0, 0, true, true);
        self.ctx.request_repaint();
    }

    fn open_sheet(&mut self, ui: &mut egui::Ui, sheet: &mut Sheet) -> bool {
        // Typing on looks for another.
        if !sheet.looking && sheet.work.is_none() && sheet.done.is_none() && self.copied.is_none() && typed(ui) {
            // The box takes the letters itself, right below.
            self.look_through(sheet);
        }
        let asked = sheet.asks.as_ref().filter(|_| sheet.work.is_none()).and_then(|key| self.rows.iter().find(|row| row.key() == *key)).cloned();
        if let Some(row) = asked {
            self.ask_first(ui, sheet, &row);
            return true;
        }
        let shown = if sheet.looking { self.found_for(sheet) } else { self.offers_for(sheet).into_iter().map(|(row, _)| row).collect() };
        if sheet.looking {
            self.find_box(ui);
        }
        if shown.is_empty() {
            return if sheet.looking {
                let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
                ui.painter().rect_filled(rect, CornerRadius::same(ROUND), surface_color());
                ui.painter().text(rect.center(), Align2::CENTER_CENTER, "Nothing matches", medium(13.0), look().quiet);
                true
            } else {
                self.none_here(ui, sheet)
            };
        }
        if let Some(row) = if sheet.code_only() { self.code_cards(ui, sheet, &shown) } else { self.login_rows(ui, sheet, &shown) } {
            self.take_for(sheet, &row);
        }
        true
    }

    fn find_box(&mut self, ui: &mut egui::Ui) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), FIND), Sense::hover());
        ui.painter().rect_filled(rect, CornerRadius::same(12), look().panel.lerp_to_gamma(Color32::WHITE, 0.08));
        glyph(ui.painter(), Glyph::Find, Rect::from_center_size(rect.left_center() + vec2(20.0, 0.0), Vec2::splat(14.0)), look().quiet);
        // The same as the popup's, so that whoever is typing already just goes on.
        let id = Id::unique("search");
        if std::mem::take(&mut self.fresh) || ui.ctx().memory(|m| m.focused().is_none()) {
            ui.memory_mut(|m| m.request_focus(id));
        }
        let spot = Rect::from_min_max(rect.min + vec2(36.0, 3.0), rect.max - vec2(10.0, 3.0));
        let before = self.query.clone();
        ui.put(spot, egui::TextEdit::singleline(&mut self.query).id(id).font(medium(14.0)).frame(egui::Frame::NONE).desired_width(spot.width()).hint_text(RichText::new("Search").font(medium(14.0)).color(look().quiet)).align(Align2::LEFT_CENTER));
        look::cursor_inside(ui.ctx(), id, &self.query);
        if self.query != before {
            (self.selected, self.scrolled) = (0, 0);
            self.moved = true;
        }
        ui.add_space(8.0);
    }

    /// The keys that work in a list. True if Enter was pressed.
    fn walk(&mut self, ui: &egui::Ui, many: usize) -> bool {
        let pressed = |key| ui.input_mut(|i| i.consume_key(Modifiers::NONE, key));
        self.selected = self.selected.min(many - 1);
        if pressed(Key::ArrowDown) {
            self.selected = (self.selected + 1).min(many - 1);
            self.scrolled = self.scrolled.max((self.selected + 1).saturating_sub(MANY));
        }
        if pressed(Key::ArrowUp) {
            self.selected = self.selected.saturating_sub(1);
            self.scrolled = self.scrolled.min(self.selected);
        }
        let turned = ui.input(|i| i.smooth_scroll_delta().y) + self.wheel;
        self.wheel = turned % PER_ROW;
        let rows = (turned / PER_ROW) as isize;
        self.scrolled = self.scrolled.saturating_add_signed(-rows).min(many.saturating_sub(MANY));
        if rows != 0 {
            self.selected = self.selected.clamp(self.scrolled, (self.scrolled + MANY - 1).min(many - 1));
        }
        enter(ui)
    }

    /// Gives the one that was pressed, or that Enter took.
    fn login_rows(&mut self, ui: &mut egui::Ui, sheet: &Sheet, shown: &[Row]) -> Option<Row> {
        let mut taken = self.walk(ui, shown.len()).then(|| self.selected);
        let seen = shown.len().min(MANY);
        let (whole, _) = ui.allocate_exact_size(vec2(ui.available_width(), seen as f32 * ROW), Sense::hover());
        ui.painter().rect_filled(whole, CornerRadius::same(ROUND), surface_color());
        for (line_at, at) in (self.scrolled..(self.scrolled + seen).min(shown.len())).enumerate() {
            let row = &shown[at];
            let rect = Rect::from_min_size(whole.min + vec2(0.0, line_at as f32 * ROW), vec2(whole.width(), ROW));
            let (over, taking) = self.pressable(ui, rect, at, &format!("Fill in {} {}", row.name, row.user));
            if taking {
                taken = Some(at);
            }
            raise(ui.painter(), rect, (line_at == 0, line_at + 1 == seen), over);
            let picture = row.icon.and_then(|icon| self.picture(ui.ctx(), icon));
            settings::logo(ui.painter(), Rect::from_center_size(rect.left_center() + vec2(26.0, 0.0), Vec2::splat(28.0)), picture.as_ref(), &row.name);
            let start = rect.min.x + 52.0;
            let end = self.button_of(ui.painter(), sheet, row, rect.right_center() - vec2(10.0, 0.0), over);
            let wide = end - start - 8.0;
            // When they're all for this page, it's the username that tells them apart.
            let same = !sheet.looking && !row.user.is_empty() && shown.len() > 1;
            let whose = self.whose_for(row);
            line(ui.painter(), pos2(start, rect.min.y + if whose.is_empty() && !same { 17.5 } else { 8.5 }), wide, &if same { cut_middle(ui.painter(), wide, self.shortened(&row.user), bold(14.0)) } else { row.name.clone() }, bold(14.0), look().text);
            if same {
                for dot in 0..8 {
                    ui.painter().circle_filled(pos2(start + 3.0 + dot as f32 * 8.5, rect.min.y + 36.0), 2.3, look().quiet);
                }
            } else {
                line(ui.painter(), pos2(start, rect.min.y + 28.0), wide, &cut_middle(ui.painter(), wide, &whose, medium(12.0)), medium(12.0), look().quiet);
            }
        }
        self.may_take(sheet, taken).map(|at| shown[at].clone())
    }

    fn whose_for(&self, row: &Row) -> String {
        self.shortened(&row.user).to_owned()
    }

    fn code_cards(&mut self, ui: &mut egui::Ui, sheet: &Sheet, shown: &[Row]) -> Option<Row> {
        let mut taken = self.walk(ui, shown.len()).then(|| self.selected);
        for at in self.scrolled..(self.scrolled + MANY).min(shown.len()) {
            let row = &shown[at];
            if at > self.scrolled {
                ui.add_space(7.0);
            }
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), CODE_CARD), Sense::hover());
            let (over, taking) = self.pressable(ui, rect, at, &format!("Fill in the {} code", row.name));
            if taking {
                taken = Some(at);
            }
            let colour = self.logo_colour(row);
            let picture = row.icon.and_then(|icon| self.picture(ui.ctx(), icon));
            let Some(account) = row.code.and_then(|at| self.account(at)) else { continue };
            let end = self.button_of(ui.painter(), sheet, row, rect.right_center() - vec2(12.0, 0.0), over);
            code_for(ui.painter(), rect, over, picture.as_ref(), colour, row, &self.whose_for(row), end - 8.0);
            digits(ui.painter(), pos2(rect.min.x + 55.0, rect.center().y + 12.0), account, self.settings.hide_codes && over < 0.5, 20.0);
            self.button_of(ui.painter(), sheet, row, rect.right_center() - vec2(12.0, 0.0), over);
            ui.ctx().request_repaint_after(due(account));
        }
        self.may_take(sheet, taken).map(|at| shown[at].clone())
    }

    /// Nothing more is taken once something is on its way.
    fn may_take(&self, sheet: &Sheet, taken: Option<usize>) -> Option<usize> {
        taken.filter(|_| sheet.work.is_none() && sheet.done.is_none() && self.copied.is_none())
    }

    /// How lit one of them is, and whether it was clicked.
    fn pressable(&mut self, ui: &egui::Ui, rect: Rect, at: usize, said: &str) -> (f32, bool) {
        let answer = ui.interact(rect, Id::unique(("sheet row", at)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        answer.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, said));
        if answer.hovered() && ui.input(|i| i.pointer.delta() != Vec2::ZERO) {
            self.selected = at;
        }
        (motion::turn(ui.ctx(), Id::unique(("sheet lit", at)), self.selected == at, motion::QUICK), answer.clicked())
    }

    /// What pressing it does, at its right end, or that it did. Gives where that starts.
    fn button_of(&self, painter: &Painter, sheet: &Sheet, row: &Row, end: Pos2, over: f32) -> f32 {
        let copied = self.copied.as_ref().is_some_and(|(key, _)| *key == row.key());
        let done = copied || sheet.done.as_ref().is_some_and(|(key, _)| *key == row.key());
        let on = motion::turn(painter.ctx(), Id::unique(("sheet done", row.key())), done, motion::SMOOTH);
        if on > 0.0 {
            let mut painter = painter.clone();
            painter.multiply_opacity(on);
            let start = painter.text(end - vec2(3.0, 0.0), Align2::RIGHT_CENTER, if copied { "Copied" } else { "Filled in" }, bold(13.0), popup::COPIED).min.x;
            tick(&painter, Rect::from_center_size(pos2(start - 12.0, end.y), Vec2::splat(15.0)), on);
            return start - 22.0;
        }
        if over <= 0.0 {
            return end.x;
        }
        let text = painter.layout_no_wrap(if sheet.copies { "Copy" } else { "Fill in" }.to_owned(), bold(12.5), Color32::WHITE);
        let rect = Rect::from_min_max(pos2(end.x - text.size().x - 24.0, end.y - 14.0), pos2(end.x, end.y + 14.0));
        let mut painter = painter.clone();
        painter.multiply_opacity(over);
        // Grows from its middle, like every highlight.
        let small = 1.0 - 0.12 * (1.0 - over);
        let shape = Rect::from_center_size(rect.center(), rect.size() * small);
        painter.rect_filled(shape, CornerRadius::same(9), if sheet.work.is_some() { BLUE.lerp_to_gamma(look().panel, 0.35) } else { BLUE });
        painter.galley(rect.center() - text.size() / 2.0, text, Color32::WHITE);
        rect.min.x
    }

    /// There's nothing for this page, or it only looks like one there's something for.
    fn none_here(&mut self, ui: &mut egui::Ui, sheet: &mut Sheet) -> bool {
        let place = sheet.seen.place().to_owned();
        if let Some(there) = self.mistaken_for(sheet) {
            match self.card(ui, true, None, &format!("This isn't {there}"), "Your login there is for another address.", &["Don't fill in", "Look for another"]) {
                Some(0) => {
                    self.leave();
                    return false;
                }
                Some(_) => self.look_through(sheet),
                None => {}
            }
            return true;
        }
        let code = sheet.code_only();
        let logo = sheet.page().map_or_else(|| icons::find(&place, ""), |host| icons::find("", host));
        let picture = logo.and_then(|icon| self.picture(ui.ctx(), icon));
        let words = if code { ("No code for this yet", "Maybe under another name.") } else { ("Nothing saved for this yet", "Maybe under another name.") };
        // For a program there's no address to put in, and a code comes with a key.
        let ways: &[&str] = match () {
            _ if code || sheet.page().is_none() => &["Look for it"],
            _ if sheet.seen.fresh.is_some() => &["Look for it", "Add it", "New one"],
            _ => &["Look for it", "Add it"],
        };
        match self.card(ui, false, Some((picture.as_ref(), &place)), words.0, words.1, ways) {
            Some(0) => self.look_through(sheet),
            Some(2) => (sheet.wants_new, self.moved) = (true, true),
            Some(_) => {
                self.open_settings(Section::Passwords);
                // Something there may not be saved yet, and that comes first.
                if matches!(self.page, Page::Settings) {
                    self.new_entry_at(&place);
                }
                return false;
            }
            None => {}
        }
        true
    }

    fn look_through(&mut self, sheet: &mut Sheet) {
        (sheet.looking, sheet.asks) = (true, None);
        self.query.clear();
        (self.selected, self.scrolled, self.fresh, self.moved) = (0, 0, true, true);
    }

    fn ask_first(&mut self, ui: &mut egui::Ui, sheet: &mut Sheet, row: &Row) {
        let saved = row.login.and_then(|at| self.logins().get(at)).map(|login| whole_host(&login.url)).filter(|host| !host.is_empty());
        let saved = saved.or_else(|| self.mistaken_for(sheet)).unwrap_or_else(|| row.name.clone());
        let here = sheet.seen.place().to_owned();
        let (yes, pressed) = match self.fit_of(sheet, row) {
            Fit::Other => (1, self.card(ui, true, None, &format!("This isn't {saved}"), &format!("Your {} login is for another address.", row.name), &["Don't fill in", "Fill in anyway"])),
            Fit::Unknown => (0, self.card(ui, false, None, &format!("Is this {}?", row.name), &format!("It has no address yet. {here} will be kept with it."), &["Fill in", "Not now"])),
            _ => (0, self.card(ui, false, None, "The first time here", &format!("This login is for {saved}. Use it here?"), &["Fill in", "Not now"])),
        };
        match pressed {
            Some(at) if at == yes => {
                sheet.asks = None;
                self.allow(sheet, row);
            }
            Some(_) => (sheet.asks, self.moved) = (None, true),
            None => {}
        }
    }

    /// Something to say, and what can be done about it. The first of them is what Enter does.
    fn card(&mut self, ui: &mut egui::Ui, warns: bool, logo: Option<(Option<&egui::TextureHandle>, &str)>, title: &str, text: &str, ways: &[&str]) -> Option<usize> {
        const PAD: f32 = 14.0;
        const HIGH: f32 = 32.0;
        let wide = ui.available_width();
        let left = if logo.is_some() { 46.0 } else { 0.0 };
        let galley = |text: &str, font: FontId, ink: Color32| ui.painter().layout(text.to_owned(), font, ink, wide - 2.0 * PAD - left);
        let (title, text) = (galley(title, bold(14.0), look().text), galley(text, medium(12.5), if warns { look().quiet.lerp_to_gamma(AMBER, 0.25) } else { look().quiet }));
        let words = title.size().y + 3.0 + text.size().y;
        let (rect, _) = ui.allocate_exact_size(vec2(wide, PAD + words.max(if logo.is_some() { 34.0 } else { 0.0 }) + 12.0 + HIGH + PAD), Sense::hover());
        ui.painter().rect_filled(rect, CornerRadius::same(ROUND), if warns { surface_color().lerp_to_gamma(WARM, 0.15) } else { surface_color() });
        if let Some((picture, name)) = logo {
            look::big_logo(ui.painter(), Rect::from_min_size(rect.min + vec2(PAD, PAD), Vec2::splat(34.0)), picture, name);
        }
        let at = rect.min + vec2(PAD + left, PAD);
        let down = title.size().y + 3.0;
        ui.painter().galley(at, title, look().text);
        ui.painter().galley(at + vec2(0.0, down), text, look().quiet);
        let each = (wide - 2.0 * PAD - 8.0 * (ways.len() - 1) as f32) / ways.len() as f32;
        let mut pressed = enter(ui).then_some(0);
        for (i, way) in ways.iter().enumerate() {
            let spot = Rect::from_min_size(pos2(rect.min.x + PAD + i as f32 * (each + 8.0), rect.max.y - PAD - HIGH), vec2(each, HIGH));
            let answer = ui.interact(spot, Id::unique(("sheet way", *way)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            answer.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, *way));
            let (near, down) = (lit(ui, &answer), pushed(ui, &answer));
            let fill = if i == 0 { BLUE.lerp_to_gamma(Color32::WHITE, 0.10 * near) } else { settings::white(20.0 + 14.0 * near) };
            ui.painter().rect_filled(spot.shrink(1.2 * down), CornerRadius::same(9), fill);
            ring(ui, spot.shrink(2.0), 7, &answer, Color32::WHITE);
            ui.painter().text(spot.center(), Align2::CENTER_CENTER, *way, bold(12.5), Color32::WHITE);
            if answer.clicked() {
                pressed = Some(i);
            }
        }
        pressed
    }
}

/// Whether any letter was.
fn typed(ui: &egui::Ui) -> bool {
    ui.input(|i| i.events.iter().any(|event| matches!(event, egui::Event::Text(text) if !text.trim().is_empty())))
}

pub(super) fn enter(ui: &egui::Ui) -> bool {
    ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter))
}

/// An Enter that's still held from the master password, or from picking a login, doesn't count: that would say yes to something nobody has
/// read. Windows repeats a held key within a second. After more than that it was pressed anew, even if nobody heard it being let go.
fn drop_held(ui: &egui::Ui) {
    let id = Id::unique("last enter");
    let now = ui.input(|i| i.time);
    let soon = ui.data(|d| d.get_temp::<f64>(id)).is_some_and(|last| now - last < 1.1);
    let mut any = false;
    ui.input_mut(|i| {
        i.events.retain(|event| {
            let egui::Event::Key { key: Key::Enter, pressed: true, repeat, .. } = event else { return true };
            any = true;
            !(*repeat && soon)
        });
    });
    if any {
        ui.data_mut(|d| d.insert_temp(id, now));
    }
}

/// A triangle with a mark in it.
fn careful(painter: &Painter, spot: Rect) {
    let k = spot.width() / 24.0;
    let at = |x: f32, y: f32| spot.min + vec2(x, y) * k;
    let pen = Stroke::new((2.1 * k).max(1.4), AMBER);
    painter.add(egui::Shape::closed_line(vec![at(12.0, 3.6), at(22.0, 20.4), at(2.0, 20.4)], pen));
    painter.line_segment([at(12.0, 10.0), at(12.0, 14.4)], pen);
    painter.circle_filled(at(12.0, 17.3), 1.3 * k, AMBER);
}

/// The front goes when there's no room: whose an address is stands at its end, and a long one may be made to hide that.
fn cut_start(painter: &Painter, width: f32, text: &str, font: FontId) -> String {
    let fits = |text: &str| painter.layout_no_wrap(text.to_owned(), font.clone(), Color32::PLACEHOLDER).size().x <= width;
    if fits(text) {
        return text.to_owned();
    }
    // An address has 253 letters at most, and a program's name is cut off long before.
    let letters: Vec<char> = text.chars().collect();
    (1..letters.len()).map(|from| format!("…{}", letters[from..].iter().collect::<String>())).find(|short| fits(short)).unwrap_or_default()
}

#[cfg(test)]
#[path = "sheet_tests.rs"]
mod tests;
