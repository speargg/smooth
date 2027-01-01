//! Adding a code: its key is typed, pasted, scanned or in a file, and the code runs before anything is saved.

use super::{
    entry::{HEAD, UNSAVED, boxed, entered, head},
    look::{self, Sign},
    settings::{End, card, glyph, remark, rule},
    *,
};
use egui::{Id, Pos2};

/// Shorter ones are most likely still being typed, though even a few letters make a code.
const WHOLE: usize = 16;
/// How long it says that the code was copied.
const SAID: Duration = Duration::from_millis(1300);
const WAYS: f32 = 46.0;
const CODE: f32 = 104.0;

pub fn is_whole(key: &str) -> bool {
    otp::tidy_key(key).len() >= WHOLE
}

/// Which of the choices was taken for each part of a code. The first is what nearly every site has.
#[derive(Clone, Copy, Default)]
struct Shape {
    kind: usize,
    digits: usize,
    period: usize,
    algorithm: usize,
}

const STEAM: usize = 2;

impl Shape {
    fn apply(self, account: &mut Account) {
        if account.kind == Kind::Steam {
            return;
        }
        account.kind = if self.kind == 0 { Kind::Time { period: [30, 60][self.period] } } else { Kind::Counter { next: 0 } };
        account.digits = [6, 7, 8][self.digits];
        account.algorithm = [otp::Algorithm::Sha1, otp::Algorithm::Sha256, otp::Algorithm::Sha512][self.algorithm];
    }
}

/// A code while it's being added.
#[derive(Default)]
pub struct NewCode {
    site: String,
    name: String,
    icon: Option<String>,
    key: Zeroizing<String>,
    /// What kind of code the key makes, if it isn't the usual one, and whether the choices are showing.
    shape: Shape,
    more: bool,
    /// How many were copied from one that counts. Each works once, so it's saved from there on.
    used: u64,
    copied: Option<Instant>,
    /// How many of Google's QR codes are still to come.
    left: usize,
}

impl NewCode {
    /// Names alone are typed again in no time. A key may be gone from the site by then.
    pub fn changed(&self) -> bool {
        !self.key.trim().is_empty()
    }

    fn is_steam(&self) -> bool {
        self.shape.kind == STEAM || otp::is_steam(&self.site)
    }

    fn is_whole(&self) -> bool {
        is_whole(&self.key)
    }

    /// What has been filled in makes this.
    fn made(&self) -> Result<Account, String> {
        let mut account = Account::typed(if self.is_steam() { "Steam" } else { &self.site }, &self.name, &self.key)?;
        account.issuer = self.site.trim().to_owned();
        account.icon.clone_from(&self.icon);
        self.shape.apply(&mut account);
        if let Kind::Counter { next } = &mut account.kind {
            *next = self.used;
        }
        Ok(account)
    }
}

impl App {
    /// A page for a new code, for one login if that's what it's for.
    pub fn new_code(&mut self, login: Option<String>) {
        let known = login.as_ref().and_then(|id| self.logins().iter().find(|l| l.id == *id));
        let new = known.map_or_else(NewCode::default, |l| NewCode { site: l.title.clone(), name: l.username.clone(), icon: l.icon.clone(), ..Default::default() });
        self.go(Page::TypeKey { login, new: Box::new(new) });
    }

    /// One of Google's QR codes is in, and this many more go with it.
    pub fn more_to_scan(&mut self, left: usize) {
        if !self.in_settings {
            self.go(Page::List);
            return;
        }
        if self.section != Section::Passwords {
            self.section = Section::Codes;
        }
        self.trail.clear();
        self.go(Page::TypeKey { login: None, new: Box::new(NewCode { left, ..Default::default() }) });
    }

    /// A link or a QR code doesn't always say whose it is, but what's been typed on this page may.
    pub fn name_after_page(&self, found: &mut Account) {
        let Page::TypeKey { new, .. } = &self.page else { return };
        for (theirs, typed) in [(&mut found.issuer, &new.site), (&mut found.name, &new.name)] {
            if theirs.trim().is_empty() {
                typed.trim().clone_into(theirs);
            }
        }
        if found.icon.is_none() {
            found.icon.clone_from(&new.icon);
        }
    }

    pub fn type_key_page(&mut self, ui: &mut egui::Ui, login: Option<&str>, new: &mut NewCode) {
        let whole = ui.max_rect();
        let typing = ui.memory(|m| m.has_focus(Id::unique(("box", "Key"))));
        let made = new.made().ok().filter(|_| new.is_whole() || !typing);
        let (cancel, mut save) = head(ui, whole, "New code", made.is_some() && !new.site.trim().is_empty());
        let escape = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        if cancel || escape && !self.shut_picker() {
            if !new.changed() || self.problem == UNSAVED {
                self.back();
                return;
            }
            self.problem = UNSAVED.into();
        }
        let before = (new.site.clone(), new.name.clone(), new.key.clone(), new.shape.kind);
        let inside = Rect::from_min_max(whole.min + vec2(20.0, HEAD), whole.max);
        ui.scope_builder(egui::UiBuilder::new().max_rect(inside), |ui| {
            ui.set_opacity(look::arrive(ui.ctx(), "form", (login, "new code")));
            egui::ScrollArea::vertical().max_height(inside.height()).auto_shrink(false).show(ui, |ui| {
                ui.set_max_width(whole.width() - 40.0);
                ui.spacing_mut().item_spacing.y = 0.0;
                save |= self.new_names(ui, login, new);
                ui.add_space(12.0);
                self.code_or_ways(ui, new, made.as_ref());
                if !self.moved {
                    more(ui, new);
                }
                ui.add_space(18.0);
            });
        });
        if self.moved {
            return;
        }
        if (&new.site, &new.name, &new.key, new.shape.kind) != (&before.0, &before.1, &before.2, before.3) {
            self.problem.clear();
        }
        if new.key != before.2 {
            new.used = 0;
        }
        if save {
            self.save_new_code(ui.ctx(), login, new);
        }
        if !self.moved {
            self.trouble(ui, whole);
        }
    }

    /// The site with its logo, whose it is, and the key. True if Enter was pressed.
    fn new_names(&mut self, ui: &mut egui::Ui, login: Option<&str>, new: &mut NewCode) -> bool {
        let site = login.and_then(|id| self.logins().iter().find(|l| l.id == id)).map(|l| rows::whole_host(&l.url)).unwrap_or_default();
        let (first, _) = self.named(ui, icons::find(&new.site, &site), &mut new.icon, &mut new.site, "Site or app", None);
        let hint = if new.is_steam() { "Its shared_secret" } else { "Under the site's QR code" };
        let (account, key) = card(ui, |ui| {
            let (_, account) = boxed(ui, "Account", "Name or email", &mut new.name, 0.0, None);
            rule(ui);
            (account, boxed(ui, "Key", hint, &mut new.key, 0.0, None).1)
        });
        if std::mem::take(&mut self.fresh) {
            if new.site.is_empty() && new.left == 0 { first.request_focus() } else if new.left == 0 { key.request_focus() }
        }
        let enter = entered(ui, &first) || entered(ui, &account) || entered(ui, &key);
        if key.lost_focus() && !enter && new.changed() && let Err(why) = new.made() {
            self.problem = why;
        }
        enter
    }

    /// The other ways to get a key in here, which make way for the code once there is one.
    fn code_or_ways(&mut self, ui: &mut egui::Ui, new: &mut NewCode, made: Option<&Account>) {
        let there = motion::turn(ui.ctx(), Id::unique("new code there"), made.is_some(), motion::SMOOTH);
        let tall = motion::near(ui.ctx(), WAYS + (CODE - WAYS) * there);
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), tall), Sense::hover());
        if let Some(account) = made {
            self.trial(ui, rect, new, account, there);
            return;
        }
        let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(rect).id_salt("ways"));
        inside.multiply_opacity(1.0 - there);
        let half = (rect.width() - 9.0) / 2.0;
        let first = if platform::CAN_SCAN { rect.with_max_x(rect.min.x + half) } else { rect };
        if platform::CAN_SCAN && way_in(&inside, first, "Scan the screen", |painter, spot, ink| look::sign(painter, Sign::Scan, spot, ink, 0.0)) {
            self.scan_screen(ui.ctx());
        }
        let second = if platform::CAN_SCAN { rect.with_min_x(rect.max.x - half) } else { rect };
        let file = if new.is_steam() { "Choose a maFile" } else { "Choose a file" };
        if way_in(&inside, second, file, |painter, spot, ink| glyph(painter, Glyph::Folder, spot, ink)) {
            self.choose_import();
        }
        if new.left > 0 && !self.moved {
            let left = format!("{} more Google code{} to scan.", new.left, if new.left == 1 { "" } else { "s" });
            remark(ui, &left);
        }
    }

    /// The code as it runs, to try on the site before it's saved. Pressing it copies it.
    fn trial(&mut self, ui: &egui::Ui, rect: Rect, new: &mut NewCode, account: &Account, there: f32) {
        let answer = tiles::pressable(ui, ui.painter(), rect, "New code", "Copy the code", true);
        let mut painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
        painter.multiply_opacity(there);
        let middle = pos2(rect.center().x, rect.min.y + 44.0);
        if popup::left(account).is_some() {
            popup::large_boxes(&painter, middle, account, self.settings.hide_codes && !answer.hovered());
            self.wait_for(ui, account);
        } else {
            painter.text(middle, Align2::CENTER_CENTER, "Copy the next code", bold(17.0), look().text);
        }
        if let Some(when) = new.copied {
            match SAID.checked_sub(when.elapsed()) {
                Some(left) => ui.ctx().request_repaint_after(left),
                None => new.copied = None,
            }
        }
        look::said_or_copied(&painter, pos2(middle.x, rect.min.y + 84.0), "Try it on the site, then save", Id::unique("new code copied"), new.copied.is_some());
        if answer.clicked() {
            match platform::copy_secret(&Zeroizing::new(account.code_at(now().as_secs())), self.settings.clear_after) {
                Ok(()) => {
                    new.copied = Some(Instant::now());
                    if let Kind::Counter { next } = account.kind {
                        new.used = next + 1;
                    }
                    ui.ctx().request_repaint();
                }
                Err(why) => self.complain(format!("Couldn't copy: {why}")),
            }
        }
    }

    fn save_new_code(&mut self, ctx: &egui::Context, login: Option<&str>, new: &NewCode) {
        let wants = |name| ctx.memory_mut(|m| m.request_focus(Id::unique(("box", name))));
        if new.site.trim().is_empty() {
            self.problem = "Which site or app is it for?".into();
            wants("Name");
            return;
        }
        let account = match new.made() {
            Ok(account) => account,
            Err(why) => {
                self.problem = if new.changed() { why } else { "Type or paste its key.".into() };
                wants("Key");
                return;
            }
        };
        let code = account.id();
        if self.add(vec![account], None, Vec::new())
            && let Some(id) = login
        {
            self.link(code, Some(id.to_owned()));
            // Opened again, so that it shows the code it has now.
            self.trail.push(Stop::Login(id.to_owned()));
            self.back();
        }
    }

    /// Everything locks, and the site may already ask for this code. One too many can be removed again.
    pub fn keep_new_code(&mut self, login: Option<String>, new: &NewCode) -> Option<String> {
        let mut code = new.made().ok().filter(|_| new.is_whole() && self.lock.is_some())?;
        if code.issuer.is_empty() {
            code.issuer = "Not saved yet".into();
        }
        let title = code.issuer.clone();
        self.edit(|contents, _| {
            if login.is_some() {
                contents.links.retain(|_, l| *l != login);
                contents.links.insert(code.id(), login);
            }
            put(&mut contents.accounts, code);
        })
        .then_some(title)
    }
}

/// One of two ways to bring a key in: a drawing and a few words on a tile.
fn way_in(ui: &egui::Ui, rect: Rect, text: &str, draw: impl FnOnce(&egui::Painter, Rect, Color32)) -> bool {
    let answer = tiles::pressable(ui, ui.painter(), rect, text, text, true);
    let ink = look().quiet.lerp_to_gamma(look().text, tiles::over(ui, &answer));
    let words = ui.painter().layout_no_wrap(text.to_owned(), medium(13.5), ink);
    let start = rect.center().x - (words.size().x + 26.0) / 2.0;
    draw(ui.painter(), Rect::from_center_size(pos2(start + 8.0, rect.center().y), Vec2::splat(16.0)), ink);
    ui.painter().galley(pos2(start + 26.0, rect.center().y - words.size().y / 2.0), words, ink);
    answer.clicked()
}

/// What hardly any site needs, in place under a small line.
fn more(ui: &mut egui::Ui, new: &mut NewCode) {
    ui.add_space(6.0);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
    let start: Pos2 = rect.left_center() + vec2(14.0, 0.0);
    let answer = look::words(ui, start, "More", look().quiet, look().text);
    let open = motion::turn(ui.ctx(), Id::unique("more turns"), new.more, motion::SMOOTH);
    arrow(ui.painter(), pos2(answer.rect.max.x + 1.0, start.y), open, look().quiet.lerp_to_gamma(look().text, if answer.hovered() { 1.0 } else { 0.0 }));
    if answer.clicked() {
        new.more = !new.more;
    }
    let (steam, kind) = (new.is_steam(), new.shape.kind);
    motion::appear(ui, Id::unique("more of a code"), new.more, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        if !otp::is_steam(&new.site) || new.shape.kind == STEAM {
            card(ui, |ui| {
                let pick = |ui: &mut egui::Ui, text: &str, options: &[&str], at: &mut usize| {
                    if let Some(to) = settings::entry(ui, text, "", End::Choice(options, *at)).chosen {
                        *at = to;
                    }
                };
                let shape = &mut new.shape;
                pick(ui, "Kind", &["Usual", "Counter", "Steam"], &mut shape.kind);
                if shape.kind == STEAM {
                    return;
                }
                rule(ui);
                pick(ui, "Length", &["6", "7", "8"], &mut shape.digits);
                if shape.kind == 0 {
                    rule(ui);
                    pick(ui, "Seconds each", &["30", "60"], &mut shape.period);
                }
                rule(ui);
                pick(ui, "SHA", &["1", "256", "512"], &mut shape.algorithm);
            });
        }
        // Its name goes with it, as that alone makes it Steam's.
        match (kind, new.shape.kind) {
            (_, STEAM) if new.site.trim().is_empty() => new.site = "Steam".into(),
            (STEAM, 0 | 1) if new.site == "Steam" => new.site.clear(),
            _ => {}
        }
        if steam {
            remark(ui, "Steam's key is called shared_secret. A maFile has it too.");
        }
    });
}

/// Points to the right while something is closed and down once it's open.
fn arrow(painter: &egui::Painter, middle: Pos2, open: f32, ink: Color32) {
    let turn = egui::emath::Rot2::from_angle(open * std::f32::consts::FRAC_PI_2);
    let points = [vec2(-1.8, -3.8), vec2(2.0, 0.0), vec2(-1.8, 3.8)].map(|to| middle + turn * to);
    painter.add(egui::Shape::line(points.to_vec(), Stroke::new(1.5, ink)));
}
