//! Bringing passwords and codes over from other apps, and saving them elsewhere. A file is only read
//! here: what's in it is shown first, and nothing is kept until "Add" is pressed.

use super::settings::{surface_color, End, caption, card, entry, lit, pane_title, pill, pill_width, pushed, ring, rule, scroller, sub_title, white};
use super::*;
use crate::find::{self, Export};
use std::{collections::HashMap, io::Write};
use stash::{
    bring::{self, Trouble},
    groups::COLOURS,
    logins::{self, Compared},
    own,
};

pub const BIGGEST: u64 = 50 * 1024 * 1024;
/// As long as a group's name can be typed.
const LONGEST_NAME: usize = 24;

/// Where an import has got to. All of it is forgotten as soon as the page is left.
pub enum Step {
    Open(Opening),
    Review(Box<Review>),
    /// `file` could open the accounts and would be better gone. Never set for a password app's own file.
    /// `partly` if something in it isn't here now.
    Done { message: String, name: String, partly: bool, file: Option<(PathBuf, Stamp)> },
    HowTo,
    /// Saving everything as a plain table.
    Table,
}

impl Step {
    /// Waiting for a file's password. Nothing has been opened yet, so there's nothing in it to lock away.
    pub fn waiting(&self) -> bool {
        matches!(self, Step::Open(opening) if opening.work.is_none())
    }

    /// It has been opened, and there's something in it to add.
    pub fn offers(&self, here: &[Group]) -> bool {
        matches!(self, Step::Review(review) if review.counts() != (0, 0, 0) || review.compared.is_some() && review.new_groups(here) > 0)
    }

    pub fn unfinished(&self) -> bool {
        matches!(self, Step::Open(_) | Step::Review(_))
    }
}

/// A file being read, or waiting for its password.
pub struct Opening {
    source: Source,
    /// Only kept while the file's password is being asked for.
    bytes: Zeroizing<Vec<u8>>,
    locked: Option<Locked>,
    key: Option<PathBuf>,
    work: Option<mpsc::Receiver<Answer>>,
}

#[derive(Clone)]
struct Source {
    name: String,
    path: Option<PathBuf>,
    stamp: Option<Stamp>,
}

/// When a file was saved and how big it was, to be sure it's still the same one.
type Stamp = (SystemTime, u64);

#[derive(Clone, Copy, PartialEq)]
enum Locked {
    KeePass,
    Backup,
    Other,
}

enum Answer {
    Found(Haul, Source),
    /// What a picture's QR codes say.
    Picture(Vec<String>),
    Locked { source: Source, bytes: Zeroizing<Vec<u8>>, which: Locked, wrong: bool },
    Failed(String),
}

/// What was in the file.
struct Haul {
    found: bring::Found,
    /// The same logins with everything a backup remembers about them. Empty for other apps' files.
    whole: Vec<Login>,
    groups: Vec<Group>,
    /// Which login each code goes with, where a backup says.
    links: rows::Links,
    /// Someone's own pictures in a backup.
    logos: Vec<own::Logo>,
    /// It's a password app's own file rather than an export, so it's never offered for deletion.
    original: bool,
}

pub struct Review {
    haul: Haul,
    source: Source,
    /// Nothing until the passwords here can be compared with.
    compared: Option<Compared>,
    /// The logos of what's new.
    icons: Vec<u16>,
    /// Groups the file could become, with the positions of the logins in each.
    folders: Vec<(String, Vec<usize>)>,
    replace: bool,
    group: bool,
}

/// The files lying around that could be imported. Looked for off to the side, as disks can be slow.
#[derive(Default)]
pub struct Exports {
    /// The day of the newest copy that made itself, and when that was looked up.
    kept: Option<(Instant, Option<String>)>,
    files: Vec<Export>,
    looked: Option<Instant>,
    work: Option<mpsc::Receiver<Vec<Export>>>,
}

impl Exports {
    fn look(&mut self, ctx: &egui::Context) {
        match self.work.as_ref().map(|work| work.try_recv()) {
            Some(Ok(files)) => (self.files, self.looked, self.work) = (files, Some(Instant::now()), None),
            Some(Err(mpsc::TryRecvError::Empty)) => return,
            Some(Err(_)) => (self.looked, self.work) = (Some(Instant::now()), None),
            None => {}
        }
        // Looked for again now and then, because one may be on its way while this is open.
        if self.looked.is_none_or(|when| when.elapsed() > Duration::from_secs(8)) {
            self.work = Some(aside(ctx, find::exports));
        }
    }
}

/// Does something slow without holding up the window.
fn aside<T: Send + 'static>(ctx: &egui::Context, work: impl FnOnce() -> T + Send + 'static) -> mpsc::Receiver<T> {
    let (send, receive) = mpsc::channel();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let _ = send.send(work());
        ctx.request_repaint();
    });
    receive
}

// -------------------------------------------------------------------- reading a file

fn stamp(path: &Path) -> Option<Stamp> {
    let about = std::fs::metadata(path).ok()?;
    Some((about.modified().ok()?, about.len()))
}

pub fn too_big() -> String {
    "That file is too big to be a password export. If it has attachments in it, export it again without them.".into()
}

/// Reads a file and works out what's in it. `bytes` is empty the first time, unless the file was dropped here.
fn read(mut source: Source, mut bytes: Zeroizing<Vec<u8>>, password: Option<Zeroizing<String>>, key: Option<PathBuf>) -> Answer {
    if bytes.is_empty()
        && let Some(path) = &source.path
    {
        source.stamp = stamp(path);
        if source.stamp.is_some_and(|(_, size)| size > BIGGEST) {
            return Answer::Failed(too_big());
        }
        match std::fs::read(path) {
            Ok(read) => bytes = Zeroizing::new(read),
            Err(why) => return Answer::Failed(format!("That file couldn't be opened: {why}")),
        }
    }
    if bytes.len() as u64 > BIGGEST {
        return Answer::Failed(too_big());
    }
    let tried = password.is_some();
    if vault::is_vault(&bytes) {
        let opened = match &password {
            Some(password) => vault::open(&bytes, password),
            None => Err(vault::OpenError::WrongPassword),
        };
        return match opened {
            Ok((contents, passwords, _)) => Answer::Found(Haul::from_backup(contents, passwords), source),
            Err(vault::OpenError::WrongPassword) => Answer::Locked { source, bytes, which: Locked::Backup, wrong: tried },
            Err(why) => Answer::Failed(why.to_string()),
        };
    }
    if image::guess_format(&bytes).is_ok()
        && let Ok(picture) = image::load_from_memory(&bytes)
    {
        return Answer::Picture(qr::read(&picture.to_luma8()));
    }
    let key = match key.map(std::fs::read).transpose() {
        Ok(key) => key.map(Zeroizing::new),
        Err(why) => return Answer::Failed(format!("The key file couldn't be opened: {why}")),
    };
    // KeePass files, old and new, start this way.
    let database = bytes.starts_with(&[0x03, 0xd9, 0xa2, 0x9a]);
    match bring::read(&source.name, &bytes, password.as_ref().map(|p| p.as_str()), key.as_ref().map(|k| k.as_slice())) {
        Ok(found) => {
            // Someone may keep their KeePass file itself in a zip. And a maFile holds the only recovery code there is.
            let original = database || (found.source == "KeePass" && bytes.starts_with(b"PK")) || found.source == bring::MAFILE;
            Answer::Found(Haul { found, whole: Vec::new(), groups: Vec::new(), links: Default::default(), logos: Vec::new(), original }, source)
        }
        Err(Trouble::NeedsPassword) | Err(Trouble::WrongPassword) => {
            Answer::Locked { source, bytes, which: if database { Locked::KeePass } else { Locked::Other }, wrong: tried }
        }
        Err(Trouble::Unreadable(why)) => Answer::Failed(why),
    }
}

impl Haul {
    fn from_backup(contents: Contents, passwords: Passwords) -> Self {
        let logins = passwords.logins.iter().map(|l| bring::Login {
            title: l.title.clone(),
            username: l.username.clone(),
            password: l.password.clone(),
            url: l.url.clone(),
            notes: l.notes.clone(),
            folder: String::new(),
            changed: l.changed,
        });
        let found = bring::Found { source: "Backup".into(), logins: logins.collect(), codes: contents.accounts.clone(), ..Default::default() };
        let logos = own::all(&contents, Some(&passwords));
        Self { found, whole: passwords.logins, groups: contents.groups, links: contents.links, logos, original: true }
    }
}

/// Folders as groups. A folder everything is in says nothing, so then it's the ones inside that count.
fn folders(logins: &[bring::Login]) -> Vec<(String, Vec<usize>)> {
    let paths: Vec<Vec<&str>> = logins.iter().map(|l| l.folder.split('/').map(str::trim).filter(|p| !p.is_empty()).collect()).collect();
    let mut level = 0;
    loop {
        let mut here = paths.iter().filter(|p| !p.is_empty()).map(|p| p.get(level));
        let Some(Some(first)) = here.next() else { break };
        if !here.all(|p| p == Some(first)) || !paths.iter().any(|p| p.len() > level + 1) {
            break;
        }
        level += 1;
    }
    let mut out: Vec<(String, Vec<usize>)> = Vec::new();
    let mut known: HashMap<String, usize> = HashMap::new();
    for (i, path) in paths.iter().enumerate() {
        let Some(name) = path.get(level) else { continue };
        let name = name.chars().take(LONGEST_NAME).collect::<String>().trim_end().to_owned();
        let at = *known.entry(name.to_lowercase()).or_insert(out.len());
        match out.get_mut(at) {
            Some((_, inside)) => inside.push(i),
            None => out.push((name, vec![i])),
        }
    }
    out
}

impl Review {
    /// How many passwords and codes would be added, and how many passwords changed.
    fn counts(&self) -> (usize, usize, usize) {
        let Some(all) = &self.compared else { return (0, 0, 0) };
        (all.new.len(), all.new_codes.len(), all.fuller.len() + if self.replace { all.different.len() } else { 0 })
    }

    /// Is there anything in the file that isn't here once this is done?
    fn partly(&self) -> bool {
        !self.haul.found.left.is_empty() || (!self.replace && self.compared.as_ref().is_some_and(|all| !all.different.is_empty()))
    }

    /// Groups to add that aren't here yet.
    fn new_groups(&self, here: &[Group]) -> usize {
        self.group_names().iter().filter(|name| self.group && !groups::taken(here, name, None)).count()
    }

    fn group_names(&self) -> Vec<&str> {
        self.folders.iter().map(|(name, _)| name.as_str()).chain(self.haul.groups.iter().map(|g| g.name.as_str())).collect()
    }
}

// -------------------------------------------------------------------- pages

impl App {
    pub fn import_section(&mut self, ui: &mut egui::Ui) {
        pane_title(ui, "Backup", "");
        self.exports.look(ui.ctx());
        ui.spacing_mut().item_spacing.y = 0.0;
        self.scrolling(ui, "Backup", |app, ui| {
            app.kept_safe(ui);
            ui.add_space(12.0);
            app.second_place(ui);
            ui.add_space(12.0);
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 146.0), Sense::hover());
            let half = (rect.width() - 12.0) / 2.0;
            app.way_in(ui, rect.with_max_x(rect.min.x + half));
            if way_out(ui, rect.with_min_x(rect.max.x - half)) {
                app.go(Page::Import(Box::new(Step::Table)));
            }
            app.lying_around(ui);
        });
    }

    /// The copies that make themselves, and one to keep somewhere else.
    fn kept_safe(&mut self, ui: &mut egui::Ui) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 128.0), Sense::hover());
        ui.painter().rect_filled(rect, CornerRadius::same(16), surface_color());
        door::chest(ui.painter(), pos2(rect.min.x + 74.0, rect.center().y), 104.0, 1.0, 0.0);
        let x = rect.min.x + 134.0;
        if self.exports.kept.as_ref().is_none_or(|(when, _)| when.elapsed() > Duration::from_secs(5)) {
            let newest = vault::spares(&self.folder).into_iter().find(|s| !s.day.is_empty()).map(|s| s.day);
            self.exports.kept = Some((Instant::now(), newest));
        }
        let last = self.exports.kept.as_ref().and_then(|(_, day)| day.as_deref());
        let today = local(now().as_secs());
        let said = match last {
            None => "The first copy comes with your next change".to_owned(),
            Some(day) if day == vault::date(today) => "Last copy today".into(),
            Some(day) if day == vault::date(today.saturating_sub(86_400)) => "Last copy yesterday".into(),
            Some(day) => format!("Last copy {}", entry::day(day)),
        };
        line(ui.painter(), pos2(x, rect.center().y - 24.0), 250.0, "Keeps its own copies", bold(17.0), look().text);
        line(ui.painter(), pos2(x, rect.center().y + 3.0), 280.0, &said, medium(13.0), look().quiet);
        let wide = pill_width(ui, "Save a backup");
        let spot = Rect::from_min_size(pos2(rect.max.x - wide - 18.0, rect.center().y - 37.0), vec2(wide + 1.0, 36.0));
        // On its own, so that it doesn't move what comes after the card.
        let mut place = ui.new_child(egui::UiBuilder::new().max_rect(spot));
        if pill(&mut place, "Save a backup", true).on_hover_text("One locked file with everything in it, to keep somewhere else").clicked() {
            self.save_backup();
        }
        let text = ui.painter().layout_no_wrap("See the copies".into(), medium(13.5), look().text).size().x;
        if look::words(ui, pos2(spot.center().x - text / 2.0, rect.center().y + 21.0), "See the copies", look().quiet, look().text).clicked() {
            self.open_spares();
        }
    }

    /// The copies above are on the same disk as everything else, so there can be one in a folder somewhere else too.
    fn second_place(&mut self, ui: &mut egui::Ui) {
        let picked = self.settings.second.clone();
        let day = |at: u64| {
            let (then, today) = (vault::date(local(at)), local(now().as_secs()));
            if then == vault::date(today) { "today".into() } else if then == vault::date(today.saturating_sub(86_400)) { "yesterday".into() } else { entry::day(&then) }
        };
        let (title, sub, button) = match &picked {
            None => ("Also keep a copy somewhere else".to_owned(), "Once a day, in a folder you choose".to_owned(), "Choose"),
            Some(folder) => {
                let said = if self.second_problem { "It couldn't be written there".into() } else if self.settings.second_done == 0 { "The first one comes with your next change".into() } else { format!("Last one {}", day(self.settings.second_done)) };
                (format!("Also kept in {}", short(&file_name(folder), 30)), said, "Stop")
            }
        };
        let pressed = card(ui, |ui| {
            let pressed = settings::lined(ui, Some(Glyph::Folder), &title, &sub, End::Button(button)).clicked;
            self.come_and_go(ui, "second kept", picked.is_some(), |app, ui| {
                rule(ui);
                const KEPT: [usize; 4] = [5, 10, 30, 60];
                let at = (0..KEPT.len()).min_by_key(|i| KEPT[*i].abs_diff(app.settings.second_kept)).unwrap_or(0);
                if let Some(to) = settings::setting(ui, Glyph::Copies, "Copies to keep there", End::Choice(&["5", "10", "30", "60"], at)).chosen {
                    app.settings.second_kept = KEPT[to];
                    app.save_settings();
                }
            });
            pressed
        });
        if !pressed {
            return;
        }
        // One that's still being written says nothing about the next folder.
        self.aside = None;
        if picked.is_some() {
            (self.settings.second, self.settings.second_done, self.second_problem) = (None, 0, false);
            self.save_settings();
        } else {
            self.ask(For::Copies, |dialog| dialog.set_title("Choose a folder for the copies").pick_folder());
        }
    }

    pub fn keep_copies_in(&mut self, folder: PathBuf) {
        (self.settings.second, self.settings.second_done, self.second_problem) = (Some(folder), 0, false);
        self.save_settings();
        self.copy_aside();
    }

    /// The tile that takes a file from another app.
    fn way_in(&mut self, ui: &egui::Ui, rect: Rect) {
        const FROM: [&str; 6] = ["keepassxc", "bitwarden", "1password", "lastpass", "googlechrome", "firefox"];
        let answer = big_tile(ui, rect, "Import", "Import from a file", false);
        for (i, icon) in FROM.iter().filter_map(|name| icons::chosen(name)).enumerate() {
            if let Some(texture) = self.picture(ui.ctx(), icon) {
                let spot = Rect::from_center_size(pos2(rect.min.x + 30.0 + 36.0 * i as f32, rect.min.y + 74.0), Vec2::splat(25.0));
                ui.painter().image(texture.id(), spot, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
        }
        ui.painter().text(pos2(rect.min.x + 30.0 + 36.0 * 5.0 + 22.0, rect.min.y + 74.0), Align2::LEFT_CENTER, format!("+{}", HOW.len() - FROM.len()), medium(12.5), look().quiet);
        if look::words(ui, pos2(rect.min.x + 18.0, rect.max.y - 26.0), "How to export from them ›", look().text.gamma_multiply(0.86), look().text).clicked() {
            self.go(Page::Import(Box::new(Step::HowTo)));
        } else if answer {
            self.choose_import();
        }
    }

    /// Files on this PC that could be imported. Looking for them takes a moment, so they may only turn up once this is open.
    fn lying_around(&mut self, ui: &mut egui::Ui) {
        // Once its passwords are here there's no need to offer KeePass's own file again, unless something in it is new.
        // Before 0.9 nobody wrote down when that was, so then an old one counts as brought in.
        let done = if self.settings.brought > 0 { self.settings.brought } else { now().as_secs().saturating_sub(7 * 86_400) };
        let old = |when: SystemTime| when.duration_since(UNIX_EPOCH).is_ok_and(|when| when.as_secs() < done);
        let here = self.has_passwords();
        self.exports.files.retain(|file| !(here && file.app == "KeePass" && old(file.when)));
        let mut open = None;
        self.come_and_go(ui, "exports", !self.exports.files.is_empty(), |app, ui| {
            ui.add_space(18.0);
            caption(ui, "Found on this PC");
            card(ui, |ui| {
                for (i, file) in app.exports.files.iter().enumerate() {
                    if i > 0 {
                        rule(ui);
                    }
                    let title = match file.app {
                        "KeePass" => "Your KeePass file".into(),
                        "browser" => "Your browser's passwords".into(),
                        app => format!("Your {app} export"),
                    };
                    let sub = format!("{}, saved {}", short(&file_name(&file.path), 40), ago(file.when));
                    if ui.push_id(i, |ui| entry(ui, &title, &sub, End::Button("Import")).clicked).inner {
                        open = Some(file.path.clone());
                    }
                }
            });
        });
        if let Some(path) = open {
            self.import_file(ui.ctx(), path);
        }
    }

    pub fn choose_import(&mut self) {
        self.ask(For::Import, |dialog| dialog.set_title("Choose a file to import").pick_file());
    }

    pub fn import_file(&mut self, ctx: &egui::Context, path: PathBuf) {
        self.start_import(ctx, Source { name: file_name(&path), path: Some(path), stamp: None }, Zeroizing::default());
    }

    /// Something dropped here. `path` is where it's from, if that's known.
    pub fn import_bytes(&mut self, ctx: &egui::Context, name: String, bytes: Vec<u8>, path: Option<PathBuf>) {
        let bytes = Zeroizing::new(bytes);
        if bytes.is_empty() {
            self.complain("That file is empty.");
            return;
        }
        let stamp = path.as_deref().and_then(stamp);
        self.start_import(ctx, Source { name, path, stamp }, bytes);
    }

    fn start_import(&mut self, ctx: &egui::Context, source: Source, bytes: Zeroizing<Vec<u8>>) {
        // There's only room to look through it in the settings.
        if !self.in_settings {
            self.open_settings(Section::Import);
            // Something there isn't saved yet, and that comes first.
            if !matches!(self.page, Page::Settings) {
                return;
            }
        }
        self.note = None;
        let again = source.clone();
        let work = aside(ctx, move || read(source, bytes, None, None));
        self.go(Page::Import(Box::new(Step::Open(Opening { source: again, bytes: Zeroizing::default(), locked: None, key: None, work: Some(work) }))));
    }

    pub fn import_page(&mut self, ui: &mut egui::Ui, step: &mut Step) {
        match step {
            Step::Open(opening) => self.opening_page(ui, opening),
            Step::Review(review) => self.review_page(ui, review),
            Step::Done { message, name, partly, file } => self.done_page(ui, message, name, *partly, file),
            Step::HowTo => self.how_to_page(ui),
            Step::Table => self.table_page(ui),
        }
    }

    fn opening_page(&mut self, ui: &mut egui::Ui, opening: &mut Opening) {
        if sub_title(ui, "Import") {
            self.back();
            return;
        }
        let answer = opening.work.as_ref().map(|work| work.try_recv());
        match answer {
            Some(Ok(answer)) => {
                opening.work = None;
                self.answered(opening, answer);
                if self.moved {
                    return;
                }
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.back();
                self.complain("That file couldn't be read.");
                return;
            }
            _ => {}
        }
        let busy = opening.work.is_some();
        let name = short(&opening.source.name, 52);
        let Some(which) = opening.locked else {
            card(ui, |ui| entry(ui, &name, "Reading it…", End::Nothing));
            return;
        };
        let (sub, hint) = match which {
            Locked::KeePass => ("Type the password you use for it in KeePass. The file won't be changed", "KeePass password"),
            Locked::Backup => ("Type the master password from when it was saved", "Its password"),
            Locked::Other => ("It's locked. Type the password you chose when you exported it", "Its password"),
        };
        let mut wanted = false;
        card(ui, |ui| {
            entry(ui, &name, sub, End::Nothing);
            inside(ui, |ui| {
                if busy {
                    ui.add_space(2.0);
                    ui.label(RichText::new("Opening it. This can take a few seconds.").color(look().quiet).font(medium(13.5)));
                    return;
                }
                wanted = self.ask_password(ui, hint, "Open");
            });
            if which == Locked::KeePass && !busy {
                rule(ui);
                let key = opening.key.as_deref().map(|path| short(&file_name(path), 52));
                let sub = key.as_deref().unwrap_or("Only needed if you made one in KeePass");
                if entry(ui, "Key file", sub, End::Button(if key.is_some() { "Remove" } else { "Add" })).clicked {
                    if key.is_some() {
                        opening.key = None;
                    } else {
                        self.ask(For::Key, |dialog| dialog.set_title("Choose your key file").pick_file());
                    }
                    self.fresh = true;
                }
            }
        });
        if !wanted {
            return;
        }
        if self.first.is_empty() && opening.key.is_none() {
            self.problem = "Type its password.".into();
            self.fresh = true;
            return;
        }
        self.problem.clear();
        let password = Zeroizing::new(std::mem::take(&mut *self.first));
        let (source, bytes, key) = (opening.source.clone(), std::mem::take(&mut opening.bytes), opening.key.clone());
        opening.work = Some(aside(ui.ctx(), move || read(source, bytes, Some(password), key)));
    }

    pub fn take_key(&mut self, path: PathBuf) {
        if let Page::Import(step) = &mut self.page
            && let Step::Open(opening) = &mut **step
        {
            opening.key = Some(path);
        }
    }

    fn answered(&mut self, opening: &mut Opening, answer: Answer) {
        match answer {
            Answer::Found(haul, _) if haul.found.logins.is_empty() && haul.found.codes.is_empty() => {
                self.back();
                self.complain(match haul.found.left.first() {
                    None => "There are no passwords or codes in that file.".into(),
                    Some(what) => format!("There's nothing in that file this app can bring. It has {what}."),
                });
            }
            Answer::Found(haul, source) => self.review(haul, source),
            Answer::Picture(texts) => {
                self.back();
                if texts.is_empty() {
                    self.complain("No QR code was found in that picture.");
                } else {
                    self.import(&texts);
                }
            }
            Answer::Locked { source, bytes, which, wrong } => {
                (opening.source, opening.bytes, opening.locked) = (source, bytes, Some(which));
                self.fresh = true;
                if wrong {
                    self.reject(match which {
                        Locked::KeePass if opening.key.is_some() => "That password and key file don't open it.".into(),
                        Locked::KeePass => "That isn't right. If you use a key file as well, add it below.".into(),
                        _ => "That password isn't right.".into(),
                    });
                }
            }
            Answer::Failed(why) => {
                self.back();
                self.complain(why);
            }
        }
    }

    fn review(&mut self, haul: Haul, source: Source) {
        let folders = folders(&haul.found.logins);
        // A backup's own groups come along unless they're turned off. Another app's folders wait to be asked for.
        let group = !haul.groups.is_empty();
        let mut review = Review { haul, source, compared: None, icons: Vec::new(), folders, replace: false, group };
        self.compare_import(&mut review);
        self.go(Page::Import(Box::new(Step::Review(Box::new(review)))));
    }

    /// An earlier copy that's been opened already, looked through like any other import.
    pub fn review_copy(&mut self, name: &str, contents: Contents, passwords: Passwords) {
        self.review(Haul::from_backup(contents, passwords), Source { name: name.into(), path: None, stamp: None });
    }

    /// Works out what's new, once the passwords here can be seen.
    fn compare_import(&self, review: &mut Review) {
        let found = &review.haul.found;
        // The codes here may be locked as well, and then everything would look new.
        if self.lock.is_some() && (found.logins.is_empty() || self.passwords.is_some()) {
            let all = logins::compare(self.logins(), &self.contents.accounts, found);
            let mut seen = BTreeSet::new();
            let logins = all.new.iter().filter_map(|&i| icons::find(&found.logins[i].title, &rows::whole_host(&found.logins[i].url)));
            review.icons = logins.chain(all.new_codes.iter().filter_map(|&i| icons::find(&found.codes[i].issuer, ""))).filter(|icon| seen.insert(*icon)).collect();
            review.compared = Some(all);
        }
    }

    fn review_page(&mut self, ui: &mut egui::Ui, review: &mut Review) {
        let found = &review.haul.found;
        let mut source = found.source.chars();
        let source: String = source.next().into_iter().flat_map(char::to_uppercase).chain(source).collect();
        if sub_title(ui, &format!("{source}: {}", both(found.logins.len(), found.codes.len()))) {
            self.back();
            return;
        }
        let Some(all) = &review.compared else {
            if self.unlock_card(ui, "Type your master password to see which of these are new") {
                self.compare_import(review);
                ui.ctx().request_repaint();
            }
            return;
        };
        let (passwords, codes, updated) = review.counts();
        let already = all.same + all.same_codes;
        ui.spacing_mut().item_spacing.y = 0.0;
        let (mut replace, mut group) = (review.replace, review.group);
        let plain = passwords + codes == 0;
        if !plain {
            self.what_is_new(ui, passwords, codes, &review.icons);
            if already > 0 || !all.fuller.is_empty() || !all.different.is_empty() {
                ui.add_space(12.0);
            }
        }
        if plain || already > 0 || !all.fuller.is_empty() || !all.different.is_empty() {
        card(ui, |ui| {
            if plain {
                entry(ui, "Nothing new in it", "", End::Nothing);
            }
            if already > 0 {
                if plain {
                    rule(ui);
                }
                entry(ui, "Already here, or in it twice", "", End::Text(&already.to_string()));
            }
            if !all.fuller.is_empty() {
                rule(ui);
                entry(ui, "Here, with something missing", "Gets the website, notes or password it lacks. Nothing is replaced", End::Text(&all.fuller.len().to_string()));
            }
            if !all.different.is_empty() {
                rule(ui);
                let many = all.different.len();
                let names: Vec<&str> = all.different.iter().take(12).map(|&(_, at)| self.logins()[at].title.as_str()).collect();
                let title = if many == 1 { "1 has a different password here".into() } else { format!("{many} have different passwords here") };
                entry(ui, &title, &names.join(", "), End::Nothing);
                rule(ui);
                let title = if many == 1 { "Use the imported password for it" } else { "Use the imported passwords for those" };
                let sub = if many == 1 { "The one here now is kept as an earlier password" } else { "The ones here now are kept as earlier passwords" };
                if entry(ui, title, sub, End::Switch(replace)).clicked {
                    replace = !replace;
                }
            }
        });
        }
        let names = review.group_names();
        if !names.is_empty() {
            ui.add_space(14.0);
            let title = if review.haul.groups.is_empty() { "Make groups from its folders" } else { "Bring its groups" };
            card(ui, |ui| {
                if entry(ui, title, &names.join(", "), End::Switch(group)).clicked {
                    group = !group;
                }
            });
        }
        if !found.left.is_empty() {
            ui.add_space(14.0);
            left_behind(ui, &found.left);
        }
        ui.add_space(14.0);
        // With nothing else to add, only groups that aren't here yet are worth a button.
        let fresh = review.new_groups(&self.contents.groups);
        let label = match (passwords + codes, updated, fresh) {
            (0, 0, 0) => None,
            (0, 0, n) => Some(format!("Add {}", many(n, "group"))),
            (0, n, _) => Some(format!("Update {}", many(n, "password"))),
            (_, 0, _) => Some(format!("Add {}", both(passwords, codes))),
            (_, n, _) => Some(format!("Add {} and update {n}", both(passwords, codes))),
        };
        let mut add = false;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            match &label {
                Some(label) => {
                    add = pill(ui, label, true).clicked();
                    if pill(ui, "Cancel", false).clicked() {
                        self.back();
                    }
                }
                None => {
                    if pill(ui, "Done", true).clicked() {
                        let message = if review.partly() { "Nothing was added." } else { "Everything in it is already here." };
                        self.finish(message.into(), review);
                    }
                }
            }
        });
        (review.replace, review.group) = (replace, group);
        if add && !self.moved {
            self.bring_in(review);
        }
        if !self.moved {
            self.trouble(ui, ui.max_rect());
        }
    }

    /// How much there is to add, with the logos of what it's for.
    fn what_is_new(&mut self, ui: &mut egui::Ui, passwords: usize, codes: usize, icons: &[u16]) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 132.0), Sense::hover());
        ui.painter().rect_filled(rect, CornerRadius::same(16), surface_color());
        let mut y = rect.center().y - if passwords > 0 && codes > 0 { 27.0 } else { 0.0 };
        for (many, one) in [(passwords, "password"), (codes, "code")].into_iter().filter(|(many, _)| *many > 0) {
            let number = ui.painter().text(pos2(rect.min.x + 24.0, y), Align2::LEFT_CENTER, many, bold(34.0), look().text);
            ui.painter().text(pos2(number.max.x + 9.0, y + 5.0), Align2::LEFT_CENTER, format!("new {one}{}", if many == 1 { "" } else { "s" }), medium(13.5), look().quiet);
            y += 50.0;
        }
        const ACROSS: usize = 8;
        const STEP: f32 = 40.0;
        let shown = if icons.len() > 2 * ACROSS { 2 * ACROSS - 1 } else { icons.len() };
        let lines = icons.len().min(2 * ACROSS).div_ceil(ACROSS) as f32;
        let start = pos2(rect.max.x - 24.0 - STEP * icons.len().min(ACROSS) as f32 + (STEP - 28.0), rect.center().y - (lines * STEP - 12.0) / 2.0);
        let place = |i: usize| Rect::from_min_size(start + vec2((i % ACROSS) as f32, (i / ACROSS) as f32) * STEP, Vec2::splat(28.0));
        for (i, &icon) in icons.iter().take(shown).enumerate() {
            if let Some(texture) = self.picture(ui.ctx(), icon) {
                ui.painter().image(texture.id(), place(i), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
        }
        if icons.len() > shown {
            ui.painter().text(place(shown).center(), Align2::CENTER_CENTER, format!("+{}", icons.len() - shown), medium(13.0), look().quiet);
        }
    }

    /// Adds what was agreed to, in one save. If that fails, everything stays as it was.
    fn bring_in(&mut self, review: &Review) {
        let (Some(all), found) = (&review.compared, &review.haul.found) else { return };
        let when = now().as_secs();
        let open = self.passwords.as_ref();
        let mut taken: BTreeSet<String> = open.iter().flat_map(|p| p.logins.iter().chain(&p.removed)).map(|l| l.id.clone()).collect();
        let mut new: Vec<Login> = Vec::with_capacity(all.new.len());
        // Where each login in the file ended up, for the groups.
        let mut places: Vec<Option<String>> = vec![None; found.logins.len()];
        for &i in &all.new {
            let login = &found.logins[i];
            let mut login = review.haul.whole.get(i).cloned().unwrap_or_else(|| Login {
                icon: None,
                id: String::new(),
                title: login.title.clone(),
                username: login.username.clone(),
                password: login.password.clone(),
                url: login.url.clone(),
                notes: login.notes.clone(),
                changed: login.changed,
                earlier: Vec::new(),
            });
            if login.id.is_empty() || taken.contains(&login.id) {
                match Login::new_id() {
                    Ok(id) => login.id = id,
                    Err(why) => return self.complain(why),
                }
            }
            taken.insert(login.id.clone());
            places[i] = Some(login.id.clone());
            new.push(login);
        }
        for &(i, at) in all.different.iter().chain(&all.fuller) {
            places[i] = Some(self.logins()[at].id.clone());
        }
        logins::place_rest(found, &mut places, &self.logins().iter().chain(&new).collect::<Vec<_>>());
        let groups = if review.group { self.groups_from(review, &places) } else { Vec::new() };
        // A backup's logins may have new ids here. What a code was matched with goes by those.
        let own = &review.haul.links;
        let links: Vec<_> = own.iter().filter_map(|(code, login)| Some((code.clone(), match login {
            Some(id) => Some(places[review.haul.whole.iter().position(|l| l.id == *id)?].clone()?),
            None => None,
        }))).collect();
        let joined = logins::joined(found, &places);
        let codes: Vec<Account> = all.new_codes.iter().map(|&i| found.codes[i].clone()).collect();
        let (passwords, many_codes, updated) = review.counts();
        let more = groups.iter().filter(|g| !groups::taken(&self.contents.groups, &g.name, None)).count();
        let icons: Vec<(usize, Option<String>)> = places.iter().zip(&review.haul.whole).filter_map(|(place, login)| {
            let at = self.logins().iter().position(|l| Some(&l.id) == place.as_ref())?;
            login.icon.is_some().then(|| (at, login.icon.clone()))
        }).collect();
        let saved = self.edit(|contents, mut open| {
            for code in codes {
                put(&mut contents.accounts, code);
            }
            for (code, login) in links.into_iter().chain(joined) {
                contents.links.entry(code).or_insert(login);
            }
            if let Some(open) = open.as_deref_mut() {
                for &(i, at) in &all.fuller {
                    open.logins[at].fill(&found.logins[i], when);
                }
                for &(i, at) in all.different.iter().filter(|_| review.replace) {
                    open.logins[at].set_password(found.logins[i].password.clone(), when);
                    open.logins[at].fill(&found.logins[i], when);
                }
                // What a backup says about icons, for those that have none here.
                for (at, icon) in icons {
                    let login = &mut open.logins[at];
                    login.icon = login.icon.take().or(icon);
                }
                open.logins.extend(new);
            }
            for code in &found.codes {
                for old in contents.accounts.iter_mut().filter(|a| a.icon.is_none() && a.secret == code.secret) {
                    old.icon.clone_from(&code.icon);
                }
            }
            if let Some(open) = open {
                own::bring(contents, open, &review.haul.logos);
            }
            for group in groups {
                match contents.groups.iter_mut().find(|g| g.name.trim().to_lowercase() == group.name.trim().to_lowercase()) {
                    Some(old) => old.members.extend(group.members),
                    None => contents.groups.push(group),
                }
            }
        });
        if !saved {
            return;
        }
        let message = match (passwords + many_codes, updated) {
            (0, 0) => format!("{} added.", many(more, "group")),
            (0, n) => format!("{} updated.", many(n, "password")),
            (_, 0) => format!("{} added.", both(passwords, many_codes)),
            (_, n) => format!("{} added, {n} updated.", both(passwords, many_codes)),
        };
        self.finish(message, review);
    }

    fn groups_from(&self, review: &Review, places: &[Option<String>]) -> Vec<Group> {
        // The first colours nobody has yet.
        let used: BTreeSet<usize> = self.contents.groups.iter().map(|g| g.colour).collect();
        let mut colours = (0..COLOURS.len()).filter(|c| !used.contains(c)).chain((0..COLOURS.len()).cycle());
        let mut out: Vec<Group> = Vec::new();
        for (name, inside) in &review.folders {
            let members: BTreeSet<String> = inside.iter().filter_map(|&i| places[i].clone()).collect();
            if members.is_empty() {
                continue;
            }
            let known = groups::taken(&self.contents.groups, name, None);
            out.push(Group { name: name.clone(), colour: if known { 0 } else { colours.next().unwrap_or(0) }, members });
        }
        for group in &review.haul.groups {
            let moved = |id: &String| review.haul.whole.iter().position(|l| l.id == *id).map_or_else(|| Some(id.clone()), |i| places[i].clone());
            out.push(Group { members: group.members.iter().filter_map(moved).collect(), ..group.clone() });
        }
        out
    }

    fn finish(&mut self, message: String, review: &Review) {
        let (source, file) = (&review.source, deletable(&review.haul, &review.source));
        self.exports.looked = None;
        let database = source.name.to_lowercase().ends_with(".kdbx") || source.name.to_lowercase().ends_with(".kdb");
        if database {
            self.settings.brought = now().as_secs();
            self.save_settings();
        }
        if file.is_none() && self.alone() == 0 {
            self.back();
            self.say(message);
            sound::play(Sound::Done);
            return;
        }
        self.go(Page::Import(Box::new(Step::Done { message, name: source.name.clone(), partly: review.partly(), file })));
    }

    fn done_page(&mut self, ui: &mut egui::Ui, message: &str, name: &str, partly: bool, file: &mut Option<(PathBuf, Stamp)>) {
        if sub_title(ui, message.trim_end_matches('.')) {
            self.back();
            return;
        }
        let name = short(name, 60);
        let alone = self.alone();
        // Afterwards, so that going there doesn't skip the question about the file.
        if alone > 0 && file.is_none() {
            card(ui, |ui| {
                let title = if alone == 1 { "1 code looks like it goes with a password here".into() } else { format!("{alone} codes look like they go with passwords here") };
                if entry(ui, &title, "Joined ones share a line", End::Button("Match codes")).clicked {
                    self.open_merge();
                }
            });
            ui.add_space(14.0);
            if self.moved {
                return;
            }
        }
        let Some((path, was)) = file else {
            if pill(ui, "Done", true).clicked() {
                self.back();
            }
            return;
        };
        let mut settled = false;
        let why = if partly { "Not everything in it came over. Delete it once you have the rest" } else { "The file can open your accounts, so it's safer gone" };
        card(ui, |ui| entry(ui, why, &name, End::Nothing));
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if pill(ui, "Delete the file", !partly).clicked() {
                if stamp(path).is_some_and(|is| is != *was) {
                    self.complain("That file has changed since it was imported, so it was left alone.");
                } else {
                    match std::fs::remove_file(&*path) {
                        Err(why) if why.kind() != std::io::ErrorKind::NotFound => self.complain(format!("It couldn't be deleted: {why}")),
                        _ => {
                            self.exports.files.retain(|e| e.path != *path);
                            settled = true;
                            self.say("The file is gone.");
                        }
                    }
                }
            }
            settled |= pill(ui, "Keep it", partly).clicked();
        });
        if settled && alone > 0 {
            *file = None;
        } else if settled {
            self.back();
        }
    }

    fn how_to_page(&mut self, ui: &mut egui::Ui) {
        if sub_title(ui, "How to export") {
            self.back();
            return;
        }
        settings::about(ui, "Save the file to Downloads, then come back here.");
        let id = egui::Id::unique("how to export from");
        let open = ui.data(|d| d.get_temp::<usize>(id));
        self.scrolling(ui, "How to export", |app, ui| {
            card(ui, |ui| {
                for (i, (name, steps)) in HOW.iter().enumerate() {
                    if i > 0 {
                        settings::hair(ui.painter(), ui.cursor().min.x + 52.0, ui.max_rect().max.x, ui.cursor().min.y);
                    }
                    let (rect, answer) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::click());
                    answer.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, *name));
                    settings::hover(ui, rect, &answer);
                    let icon = icons::find(name.split(" and ").next().unwrap_or(name), "");
                    let picture = icon.and_then(|icon| app.picture(ui.ctx(), icon));
                    settings::logo(ui.painter(), Rect::from_center_size(pos2(rect.min.x + 27.0, rect.center().y), Vec2::splat(24.0)), picture.as_ref(), name);
                    line(ui.painter(), pos2(rect.min.x + 52.0, rect.center().y - 9.0), 400.0, name, medium(14.0), look().text);
                    let on = open == Some(i);
                    let turn = motion::turn(ui.ctx(), answer.id.with("open"), on, motion::QUICK);
                    let middle = pos2(rect.max.x - 20.0, rect.center().y);
                    let round = egui::emath::Rot2::from_angle(turn * std::f32::consts::FRAC_PI_2);
                    ui.painter().add(egui::Shape::line([vec2(-2.0, -4.2), vec2(2.2, 0.0), vec2(-2.0, 4.2)].map(|to| middle + round * to).to_vec(), Stroke::new(1.6, look().quiet)));
                    if answer.clicked() {
                        ui.data_mut(|d| {
                            if on {
                                d.remove::<usize>(id);
                            } else {
                                d.insert_temp(id, i);
                            }
                        });
                    }
                    motion::appear(ui, id.with(i), on, |ui| {
                        let text = ui.painter().layout((*steps).to_owned(), medium(13.0), look().quiet, ui.available_width() - 80.0);
                        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), text.size().y + 14.0), Sense::hover());
                        ui.painter().galley(rect.min + vec2(52.0, 0.0), text, look().quiet);
                    });
                }
            });
        });
    }

    fn save_backup(&mut self) {
        self.ask(For::SaveBackup, |dialog| {
            dialog
                .set_title("Save a backup")
                .set_file_name(format!("{NAME} backup {}.vault", vault::date(clock())))
                .add_filter(format!("{NAME} backup"), &["vault"])
                .save_file()
        });
    }

    pub fn save_backup_as(&mut self, mut path: PathBuf) {
        if path.extension().is_none_or(|e| !e.eq_ignore_ascii_case("vault")) {
            path.as_mut_os_string().push(".vault");
        }
        match self.write_backup(&path) {
            Ok(()) => self.say("Saved. It opens with your master password as it is now."),
            Err(why) => self.complain(why),
        }
    }

    /// Sealed anew rather than copied, in case something has happened to the file since it was opened.
    pub fn write_backup(&self, path: &Path) -> Result<(), String> {
        let lock = self.lock.as_ref().ok_or("It's locked.")?;
        vault::write(path, &vault::seal(&self.contents, self.passwords.as_ref(), lock)?.bytes)
    }

    /// What pressing the buttons does, without the buttons.
    #[cfg(test)]
    pub fn import_now(&mut self, path: &Path, password: &str) -> Result<(), String> {
        let source = Source { name: file_name(path), path: Some(path.to_owned()), stamp: None };
        let Answer::Found(haul, source) = read(source, Zeroizing::default(), Some(Zeroizing::new(password.into())), None) else { return Err("not opened".into()) };
        self.review(haul, source);
        let Page::Import(step) = std::mem::replace(&mut self.page, Page::List) else { return Err("no review".into()) };
        let Step::Review(review) = *step else { return Err("no review".into()) };
        let (new, codes, changed) = review.counts();
        if new + codes + changed > 0 {
            self.bring_in(&review);
        }
        Ok(())
    }

    /// Everything as a table anyone can read, so the master password is asked for even if it's all unlocked.
    fn table_page(&mut self, ui: &mut egui::Ui) {
        if sub_title(ui, "Export as plain text") {
            self.back();
            return;
        }
        let mut sure = false;
        card(ui, |ui| {
            entry(ui, "Anyone who opens this file can read every password and code in it", "Only save it to move to another app, and delete it straight after", End::Nothing);
            inside(ui, |ui| {
                sure = self.ask_password(ui, self.password_name(), "Export");
            });
        });
        if !sure || !self.unlock() {
            return;
        }
        self.ask(For::SaveTable, |dialog| {
            dialog
                .set_title("Export as plain text")
                .set_file_name(format!("{NAME} passwords {}.csv", vault::date(clock())))
                .add_filter("Table", &["csv"])
                .save_file()
        });
    }

    pub fn save_table_as(&mut self, path: &Path) {
        // Not written beside itself first, as that could leave a second readable copy behind.
        let mut file = match std::fs::File::create(path) {
            Ok(file) => file,
            // Whatever is there has nothing of this in it, so it stays.
            Err(why) => return self.complain(format!("Couldn't save: {why}")),
        };
        match file.write_all(logins::to_csv(self.logins(), &self.contents.accounts, &self.contents.links).as_bytes()) {
            Ok(()) => {
                self.back();
                self.say("Saved. Delete it once you've used it.");
            }
            Err(why) => {
                // Half of it would be just as readable. Windows doesn't remove a file that's still open.
                drop(file);
                let _ = std::fs::remove_file(path);
                self.complain(format!("Couldn't save: {why}"));
            }
        }
    }
}

// -------------------------------------------------------------------- pieces

/// The file, if it's one that was only made to be imported.
fn deletable(haul: &Haul, source: &Source) -> Option<(PathBuf, Stamp)> {
    (!haul.original).then(|| source.path.clone().zip(source.stamp)).flatten()
}

/// The padding a box needs inside a card.
fn inside(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new().inner_margin(egui::Margin { left: 14, right: 14, top: 0, bottom: 14 }).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 8.0;
        add(ui);
    });
}

/// What can't be brought over. Takes the room that's left above the buttons, and scrolls beyond that.
fn left_behind(ui: &mut egui::Ui, left: &[String]) {
    let tall = (ui.available_height() - 14.0 - 36.0 - 18.0 - 46.0 - 12.0).max(40.0);
    card(ui, |ui| {
        entry(ui, "Staying behind", "", End::Nothing);
        scroller(ui, tall).show(ui, |ui| {
            egui::Frame::new().inner_margin(egui::Margin { left: 14, right: 14, top: 0, bottom: 0 }).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 5.0;
                for what in left {
                    ui.label(RichText::new(what).color(look().quiet).font(medium(12.5)));
                }
            });
        });
        ui.add_space(12.0);
    });
}

fn many(count: usize, what: &str) -> String {
    format!("{count} {what}{}", if count == 1 { "" } else { "s" })
}

/// "38 passwords and 6 codes", leaving out whichever there are none of.
pub fn both(passwords: usize, codes: usize) -> String {
    match (passwords, codes) {
        (n, 0) => many(n, "password"),
        (0, n) => many(n, "code"),
        (p, c) => format!("{} and {}", many(p, "password"), many(c, "code")),
    }
}

/// Takes the middle out of a long file name, as both ends say something.
fn short(name: &str, most: usize) -> String {
    let letters: Vec<char> = name.chars().collect();
    if letters.len() <= most {
        return name.to_owned();
    }
    let end = most / 2;
    let start = most - end - 1;
    letters[..start].iter().chain(&['…']).chain(&letters[letters.len() - end..]).collect()
}

/// Half the width, with what it does at its top. True when it's pressed.
fn big_tile(ui: &egui::Ui, rect: Rect, text: &str, said: &str, out: bool) -> bool {
    let answer = ui.interact(rect, egui::Id::unique(("big tile", text)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    answer.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, said));
    let over = lit(ui, &answer);
    let spot = rect.shrink(1.5 * pushed(ui, &answer));
    ui.painter().rect_filled(spot, CornerRadius::same(16), surface_color().lerp_to_gamma(Color32::WHITE, 0.035 * over));
    ring(ui, spot, 16, &answer, look().text);
    line(ui.painter(), rect.min + vec2(18.0, 17.0), rect.width() - 80.0, text, bold(16.0), look().text);
    // An arrow into a tray or out of it. It moves a little the way it points.
    let ink = look().quiet.lerp_to_gamma(look().text, over);
    let pen = Stroke::new(1.8, ink);
    let middle = pos2(rect.max.x - 28.0, rect.min.y + 27.0);
    let (way, go) = if out { (-1.0, -1.5 * over) } else { (1.0, 1.5 * over) };
    let (start, tip) = (middle + vec2(0.0, -5.5 * way - 1.5 + go), middle + vec2(0.0, 4.0 * way - 1.5 + go));
    ui.painter().line_segment([start, tip], pen);
    ui.painter().line(vec![tip + vec2(-4.2, -4.2 * way), tip, tip + vec2(4.2, -4.2 * way)], pen);
    ui.painter().line(vec![middle + vec2(-8.0, 4.0), middle + vec2(-8.0, 8.0), middle + vec2(8.0, 8.0), middle + vec2(8.0, 4.0)], pen);
    answer.clicked()
}

/// The tile that writes everything out for another app.
fn way_out(ui: &egui::Ui, rect: Rect) -> bool {
    let answer = big_tile(ui, rect, "Export", "Export as plain text", true);
    // A sheet of names and passwords that anyone can read.
    let start = rect.min + vec2(18.0, 60.0);
    for (i, (name, word)) in [(64.0, 92.0), (46.0, 70.0)].into_iter().enumerate() {
        let y = start.y + 16.0 * i as f32 + 2.0;
        ui.painter().rect_filled(Rect::from_min_size(pos2(start.x, y), vec2(name, 7.0)), CornerRadius::same(4), white(46.0));
        ui.painter().rect_filled(Rect::from_min_size(pos2(start.x + 78.0, y), vec2(word, 7.0)), CornerRadius::same(4), white(26.0));
    }
    line(ui.painter(), pos2(rect.min.x + 18.0, rect.max.y - 34.0), rect.width() - 36.0, "Plain text, so not protected", medium(13.5), look().quiet);
    answer
}

fn ago(when: SystemTime) -> String {
    let hours = SystemTime::now().duration_since(when).unwrap_or_default().as_secs() / 3600;
    match (hours, hours / 24) {
        (0, _) => "just now".into(),
        (h, 0) => format!("{} ago", many(h as usize, "hour")),
        (_, d @ 1..=59) => format!("{} ago", many(d as usize, "day")),
        (_, d @ 60..=364) => format!("{} months ago", d / 30),
        _ => "over a year ago".into(),
    }
}

/// The few clicks it takes in each app, looked up in December 2026.
const HOW: [(&str, &str); 17] = [
    ("KeePass and KeePassXC", "Nothing to export. Choose the .kdbx file itself"),
    ("Chrome", "Menu, Passwords and autofill, Google Password Manager, Settings, Download file"),
    ("Edge", "Menu, Passwords, then the dots there, Export passwords"),
    ("Firefox", "Menu, Passwords, then the dots there, Export passwords"),
    ("Brave", "Menu, Passwords and autofill, Password Manager, Settings, Download file"),
    ("Bitwarden", "In its browser extension: Settings, Vault options, Export vault. Pick .json"),
    ("1Password", "The dots at the top of the sidebar, Export, your account. Pick 1PUX"),
    ("LastPass", "On its website: Advanced Options, Export. Say yes in the email, then Export again"),
    ("Dashlane", "On the web: Vault menu, Settings, Export data, Export to CSV"),
    ("Proton Pass", "Settings, Export. Pick ZIP. The CSV leaves out custom fields"),
    ("NordPass", "Settings, Import and Export, Export"),
    ("RoboForm", "RoboForm menu, Options, Account & Data, Export. Pick CSV"),
    ("Enpass", "File, Export. Pick .json"),
    ("Keeper", "Settings, Export. Pick CSV"),
    ("Ente Auth", "Settings, Data, Export codes"),
    ("2FAS and Aegis", "In 2FAS: Settings, 2FAS Backup, Export. In Aegis: Settings, Import & Export, Export"),
    ("Google Authenticator", "Menu, Transfer codes, Export codes. Import a picture of the QR code it shows"),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn at(folder: &str) -> bring::Login {
        bring::Login { title: String::new(), username: String::new(), password: Zeroizing::default(), url: String::new(), notes: Zeroizing::default(), folder: folder.into(), changed: 0 }
    }

    #[test]
    fn folders_become_groups() {
        let names = |all: &[&str]| folders(&all.iter().map(|f| at(f)).collect::<Vec<_>>());
        assert_eq!(names(&["", ""]), []);
        assert_eq!(names(&["Work/Servers", "work", "", "Home"]), [("Work".into(), vec![0, 1]), ("Home".into(), vec![3])]);
        // One folder around everything is looked into, and a single one is still a group.
        assert_eq!(names(&["All/Work", "All/Home/Bills"]), [("Work".into(), vec![0]), ("Home".into(), vec![1])]);
        assert_eq!(names(&["All", "All/Home"]), [("Home".into(), vec![1])]);
        assert_eq!(names(&["Bank", "Bank"]), [("Bank".into(), vec![0, 1])]);
    }

    #[test]
    fn a_keepass_file_in_a_zip_is_never_offered_for_deletion() {
        let zipped = |name: &str, bytes: &[u8]| {
            let mut check = flate2::Crc::new();
            check.update(bytes);
            let size = (bytes.len() as u32).to_le_bytes();
            let about = [&[20, 0, 0, 0, 0, 0, 0, 0, 0, 0][..], &check.sum().to_le_bytes(), &size, &size, &(name.len() as u32).to_le_bytes()].concat();
            let file = [b"PK\x03\x04", &about[..], name.as_bytes(), bytes].concat();
            let list = [b"PK\x01\x02\x14\0", &about[..], &[0; 14], name.as_bytes()].concat();
            [&file[..], &list, b"PK\x05\x06\0\0\0\0\x01\0\x01\0", &(list.len() as u32).to_le_bytes(), &(file.len() as u32).to_le_bytes(), &[0, 0]].concat()
        };
        let offered = |name: &str, bytes: &[u8]| {
            let source = Source { name: "a.zip".into(), path: Some("a.zip".into()), stamp: Some((UNIX_EPOCH, 1)) };
            let Answer::Found(haul, source) = read(source, Zeroizing::new(zipped(name, bytes)), Some(Zeroizing::new("correct horse".into())), None) else { panic!("{name}") };
            deletable(&haul, &source).is_some()
        };
        assert!(!offered("Database.kdbx", include_bytes!("../../tests/data/keepass2.kdbx")));
        assert!(offered("chrome.csv", include_bytes!("../../tests/data/bring/chrome.csv")));
    }

    #[test]
    fn long_names_keep_both_ends() {
        assert_eq!(short("a.csv", 10), "a.csv");
        assert_eq!(short("bitwarden_export_20261226.json", 15), "bitward…26.json");
        assert_eq!(short("bitwarden_export_20261226.json", 15).chars().count(), 15);
    }
}
