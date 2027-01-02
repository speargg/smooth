//! Stays in step with Stash on a phone, through one sealed file in a folder that gets to the phone by itself, such as Google
//! Drive's. This app never goes online for it, and it does nothing at all until a phone is linked.
//!
//! Beside the store there's a notebook with what both know, sealed with a key that needs the master password. So all of this
//! only happens while the passwords are open: whatever changed meanwhile, here or there, is found the next time.
//! What's saved comes in this order: the store, the notebook, and then the file for the phone. If it stops halfway, the
//! next time comes to the same.

use super::{pair::{self, Mood}, settings::{End, Glyph, about, card, entry, gap, lined, pane_title, pill, pill_width, red_pill, remark, rule, sub_title, white}, *};
use sha2::{Digest, Sha256};
use std::{fs, io::{ErrorKind, Write}};
use stash::step::{FOR, Notebook, Other, Trouble};

/// The notebook, beside the store.
pub const BOOK: &str = "step.dat";
/// The notebook of a phone that was unlinked. If one's linked again it goes on from there, or whatever was changed meanwhile
/// would be undone.
pub const APART: &str = "unlinked.dat";
/// The file for the phone. In someone's own folder, so it has to say what it is.
pub const LETTER: &str = "Stash phone.step";
/// How often it looks for something new while it's open.
const BETWEEN: Duration = Duration::from_secs(60);
/// Far more than there ever is in one.
const MOST: u64 = 48 << 20;
const AWAY: &str = "Its folder can't be reached just now.";

/// The page that's open, further in than the section.
pub enum Step {
    /// The master password, before the code can be seen again.
    Ask,
    Code { size: usize, cells: Vec<bool> },
    Unlink,
}

/// What was in the folder.
pub struct Found {
    letter: Option<Vec<u8>>,
    /// What Google Drive makes of it when both wrote at the same time: "Stash phone (1).step".
    beside: Vec<Vec<u8>>,
}

enum Done {
    Read(Result<Found, String>),
    /// False if the phone wrote something meanwhile, which has to be read first.
    Wrote(Result<bool, String>),
}

#[derive(Default)]
pub struct Phone {
    /// Only while the passwords are open.
    pub(super) book: Option<Notebook>,
    /// There's a notebook, but it's from before another master password, so the phone has to be linked again.
    shut: bool,
    /// Just linked, so whatever file is there is from before that.
    fresh: bool,
    /// There's something to tell, or to look for.
    due: bool,
    looked: Option<Instant>,
    work: Option<mpsc::Receiver<Done>>,
    /// Read, and kept until nothing's being done that it could get in the way of.
    found: Option<Found>,
    /// Since when the file isn't there. It may only be on its way.
    missing: Option<Instant>,
    trouble: Option<String>,
    looking: Option<mpsc::Receiver<Option<PathBuf>>>,
    drive: Option<PathBuf>,
    kept: Option<(Instant, bool)>,
    /// For how many more frames the windows stay out of screenshots.
    unseen: u8,
}

impl Phone {
    pub fn forget(&mut self) {
        (self.book, self.found, self.shut, self.fresh, self.due) = (None, None, false, false, false);
    }

    /// Without the notebook nothing is noted or sent.
    pub fn put_away(&mut self) -> Option<Notebook> {
        self.found = None;
        self.book.take()
    }

    pub fn take_back(&mut self, book: Option<Notebook>) {
        self.due |= book.is_some();
        self.book = book;
    }

    /// Whether there's a notebook at all, for while it can't be opened. Looked up now and then.
    fn there(&mut self, path: &Path) -> bool {
        if self.kept.is_none_or(|(when, _)| when.elapsed() > Duration::from_secs(5)) {
            self.kept = Some((Instant::now(), path.exists()));
        }
        self.kept.is_some_and(|(_, there)| there)
    }
}

fn read_letters(folder: &Path) -> Result<Found, String> {
    let small = |path: &Path| fs::metadata(path).is_ok_and(|about| about.len() <= MOST);
    let mut beside = Vec::new();
    for path in fs::read_dir(folder).map_err(|_| AWAY)?.flatten().map(|entry| entry.path()) {
        let name = file_name(&path);
        if name != LETTER && name.starts_with("Stash phone (") && name.ends_with(").step") && beside.len() < 5 && small(&path) {
            beside.extend(fs::read(&path));
        }
    }
    let path = folder.join(LETTER);
    let letter = match fs::read(&path) {
        Ok(letter) if letter.len() as u64 <= MOST => Some(letter),
        Ok(_) => return Err(Trouble::NotOurs.to_string()),
        Err(why) if why.kind() == ErrorKind::NotFound => None,
        Err(_) => return Err("The file for your phone can't be read just now.".into()),
    };
    Ok(Found { letter, beside })
}

/// Written over what's there, not beside it and then swapped: to Google Drive that would be another file, and the phone only
/// knows this one. `was` is what was read before.
fn write_letter(folder: &Path, letter: &[u8], was: Option<&[u8]>) -> Result<bool, String> {
    let path = folder.join(LETTER);
    let now = match fs::read(&path) {
        Ok(now) => Some(now),
        Err(why) if why.kind() == ErrorKind::NotFound => None,
        Err(_) => return Err(AWAY.into()),
    };
    if now.as_deref() != was {
        return Ok(false);
    }
    let write = || {
        let mut file = fs::OpenOptions::new().write(true).create(true).truncate(true).open(&path)?;
        file.write_all(letter)?;
        file.sync_all()?;
        drop(file);
        fs::read(&path)
    };
    match write() {
        Ok(back) if back == letter => Ok(true),
        _ => Err("The file for your phone couldn't be written.".into()),
    }
}

impl App {
    fn book_path(&self) -> PathBuf {
        self.folder.join(BOOK)
    }

    /// The notebook as it is on the disk. Nothing if there's none, or if it's not for this password.
    pub fn book_with(&self, lock: &Lock) -> Option<Notebook> {
        if self.phone.book.is_some() {
            return self.phone.book.clone();
        }
        Notebook::open(&lock.key_for(FOR)?, &vault::read(&self.book_path()).ok()?).ok()
    }

    /// Once the passwords are open.
    pub fn open_book(&mut self) {
        self.phone.forget();
        if self.passwords.is_none() || !self.book_path().try_exists().unwrap_or(false) {
            return;
        }
        let Some(lock) = &self.lock else { return };
        let mut book = self.book_with(lock);
        // The settings may have been damaged, or saved by a version that knew nothing of a phone.
        if self.settings.phone.is_none()
            && let Some(folder) = book.as_ref().and_then(|book| book.folder.clone())
        {
            self.phone_folder(folder);
        }
        if let Some(open) = &mut book
            && let Err(why) = settle(open, &self.folder)
        {
            self.phone.trouble = Some(why);
            book = None;
        }
        self.phone.shut = book.is_none();
        self.phone.due = book.is_some();
        self.phone.book = book;
    }

    /// The store was older than the last save here, and got there by itself. The notebook knows what was in the last one.
    pub fn renew_from_book(&mut self) -> bool {
        let (Some(mut book), Some(mut open), Some(lock)) = (self.phone.book.clone(), self.passwords.clone(), self.lock.as_mut()) else { return false };
        let mut contents = self.contents.clone();
        if !book.renew(&mut contents, &mut open, now().as_millis() as u64).unwrap_or(false) || vault::save(&self.folder, &mut contents, Some(&open), lock, clock()).is_err() {
            return false;
        }
        (self.contents, self.passwords) = (contents, Some(open));
        if let Err(why) = self.write_book(&book) {
            self.phone.trouble = Some(why);
        }
        self.phone.book = Some(book);
        self.rebuild();
        true
    }

    /// After the master password was changed. Whoever has the old one could go on reading with an old copy of the notebook, or
    /// with a picture of the code, so there's a new code. The phone reads nothing more until it's linked with that.
    pub(super) fn cut_off_phone(&mut self, book: Option<Notebook>, password: &str) -> Option<Page> {
        // It only opens with the old password.
        let _ = fs::remove_file(self.apart_path());
        let mut book = book?;
        let picture = book.again(password).and_then(|()| self.begin_book(book));
        match picture {
            Ok((size, cells)) => Some(Page::Phone(Step::Code { size, cells })),
            // What's on the disk only opens with the old password, and what's in memory is gone. So it stops here.
            Err(_) => {
                (self.phone.book, self.phone.shut, self.phone.due, self.phone.trouble) = (None, true, false, None);
                None
            }
        }
    }

    fn apart_path(&self) -> PathBuf {
        self.folder.join(APART)
    }

    /// What a phone that was unlinked and this PC both knew. Nothing if the master password was changed since.
    fn apart(&self) -> Option<Notebook> {
        Notebook::open(&self.lock.as_ref()?.key_for(FOR)?, &vault::read(&self.apart_path()).ok()?).ok()
    }

    /// Goes on with this notebook, which has a new code. Gives back the code to show.
    fn begin_book(&mut self, mut book: Notebook) -> Result<(usize, Vec<bool>), String> {
        settle(&mut book, &self.folder)?;
        book.folder.clone_from(&self.settings.phone);
        let picture = stash::qr::draw(&book.code()).ok_or("The code couldn't be drawn.")?;
        self.write_book(&book)?;
        // Whatever file is there can't be read any more, and it has to be known after a restart too that that's all right.
        self.settings.phone_half = true;
        self.save_settings();
        // What was read before is from before.
        (self.phone.fresh, self.phone.shut, self.phone.found, self.phone.trouble) = (true, false, None, None);
        (self.phone.book, self.phone.due) = (Some(book), true);
        Ok(picture)
    }

    fn write_book(&self, book: &Notebook) -> Result<(), String> {
        if self.lent {
            return Err("A new version is starting.".into());
        }
        let key = self.lock.as_ref().and_then(|lock| lock.key_for(FOR)).ok_or("It's locked.")?;
        vault::write(&self.book_path(), &book.seal(&key).map_err(|why| why.to_string())?)
    }

    /// Something was saved. Whether it's anything for the phone turns out later.
    pub fn tell_phone(&mut self) {
        #[cfg(windows)]
        { self.cloud.due = true; }
        if let (Some(book), Some(open)) = (&mut self.phone.book, &self.passwords) {
            // Written down right away: by the next look something may have been removed and thrown out too, and nobody could tell
            // that from something that got lost.
            match book.note(&self.contents, open, now().as_millis() as u64) {
                Ok(false) => {}
                noted => {
                    let book = book.clone();
                    if let Err(why) = noted.and_then(|_| self.write_book(&book)) {
                        self.phone.trouble = Some(why);
                    }
                }
            }
            self.phone.due = true;
            self.ctx.request_repaint();
        }
    }

    /// Whether everything may change places now: not while something's typed, open or being undone that goes by where things are.
    pub(super) fn calm(&self) -> bool {
        let typed = [&self.first, &self.second, &self.third].iter().any(|typed| !typed.is_empty()) || !self.query.is_empty();
        let kept = self.unfinished.is_some() || self.waiting_import.is_some() || self.note.as_ref().is_some_and(|note| note.undo.is_some());
        let busy = self.lent || self.asking.is_some() || self.scan.is_some() || self.picker.is_some() || self.coming.is_some() || self.listening || self.copied.is_some() || self.sheet.is_some();
        // In the popup something would move under the pointer, or another one would be the chosen one.
        let used = matches!(self.page, Page::List) && self.window.visible() && (self.selected > 0 || self.scrolled > 0 || self.ctx.input(|i| i.pointer.has_pointer()));
        matches!(self.page, Page::List | Page::Settings | Page::Keys | Page::Phone(_)) && !typed && !kept && !busy && !used
    }

    /// Looks for something new, takes it in, and says what's new here. One thing at a time, and whatever the folder is asked is
    /// asked off to the side, as it may be slow.
    pub fn tend_phone(&mut self) {
        if let Some(place) = self.phone.looking.as_ref().and_then(|work| work.try_recv().ok()) {
            (self.phone.looking, self.phone.drive) = (None, place);
        }
        if let Some(done) = self.phone.work.as_ref().and_then(|work| work.try_recv().ok()) {
            self.phone.work = None;
            // It may have locked meanwhile, or the phone may be gone. Then it's found again the next time.
            match done {
                Done::Read(Ok(found)) if self.phone.book.is_some() => self.phone.found = Some(found),
                Done::Read(Ok(_)) => {}
                Done::Wrote(Ok(true)) => {
                    if std::mem::take(&mut self.settings.phone_half) {
                        self.save_settings();
                    }
                    self.phone.trouble = None;
                }
                Done::Wrote(Ok(false)) => self.phone.due = true,
                Done::Read(Err(why)) | Done::Wrote(Err(why)) => self.phone.trouble = Some(why),
            }
        }
        if self.passwords.is_none() || self.phone.book.is_none() {
            return;
        }
        if self.phone.found.is_some() {
            if self.calm()
                && let Some(found) = self.phone.found.take()
            {
                self.join(found);
            }
            return;
        }
        let visible = self.window.visible();
        let since = self.phone.looked.map(|when| when.elapsed());
        if self.phone.work.is_none() && (self.phone.due || since.is_none_or(|since| since >= BETWEEN)) {
            let Some(folder) = self.settings.phone.clone() else { return };
            (self.phone.due, self.phone.looked) = (false, Some(Instant::now()));
            self.aside_for_phone(move || Done::Read(read_letters(&folder)));
        }
        if visible {
            self.ctx.request_repaint_after(BETWEEN);
        }
    }

    fn aside_for_phone(&mut self, work: impl FnOnce() -> Done + Send + 'static) {
        let (send, receive) = mpsc::channel();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let _ = send.send(work());
            ctx.request_repaint();
        });
        self.phone.work = Some(receive);
    }

    fn join(&mut self, found: Found) {
        if let Err(why) = self.try_join(found) {
            self.phone.trouble = Some(why);
        }
    }

    fn try_join(&mut self, found: Found) -> Result<(), String> {
        let (Some(mut book), Some(mut open)) = (self.phone.book.clone(), self.passwords.clone()) else { return Ok(()) };
        let mut contents = self.contents.clone();
        let time = now().as_millis() as u64;
        // Google Drive has only just started, perhaps, and a second file of that name would be one the phone doesn't know.
        if found.letter.is_none() && !self.phone.fresh && self.phone.missing.get_or_insert_with(Instant::now).elapsed() < BETWEEN {
            return Ok(());
        }
        self.phone.missing = None;
        let knew = book.others().len();
        let (mut changed, mut noted) = (false, false);
        for letter in &found.beside {
            // One that isn't ours is somebody else's business.
            if let Ok(step) = book.step(Some(letter), &mut contents, &mut open, time) {
                (changed, noted) = (changed | step.changed, noted | step.noted);
            }
        }
        // An empty one says nothing.
        let letter = found.letter.as_deref().filter(|letter| !letter.is_empty());
        let step = match book.step(letter, &mut contents, &mut open, time) {
            // From before it was linked, or this PC was cut off while it wrote it. Everything is here too.
            Err(Trouble::NotOurs) if self.phone.fresh || self.settings.phone_half => book.step(None, &mut contents, &mut open, time),
            step => step,
        }
        .map_err(|why| match why {
            Trouble::NotOurs => "Another file is in its place. Unlink, then link again.".to_owned(),
            Trouble::Newer => "Your phone has a newer Stash. Update this one first.".to_owned(),
            Trouble::Other(why) => why,
        })?;
        (changed, noted) = (changed | step.changed, noted | step.noted);

        if changed {
            let groups = contents.groups != self.contents.groups;
            let lock = self.lock.as_mut().ok_or("It's locked.")?;
            let saved = vault::save(&self.folder, &mut contents, Some(&open), lock, clock())?;
            (self.contents, self.passwords) = (contents, Some(open));
            self.noticed(&saved);
            if groups {
                self.group = None;
            }
            let chosen = self.shown().get(self.selected).map(Row::key);
            self.rebuild();
            if let Some(at) = chosen.and_then(|chosen| self.shown().iter().position(|row| row.key() == chosen)) {
                self.selected = at;
            }
            self.copy_aside();
        }
        if noted || changed || self.phone.fresh {
            self.write_book(&book)?;
        }
        let new = book.others();
        self.phone.book = Some(book);
        self.phone.fresh = false;
        if let (Some(letter), Some(folder)) = (step.letter, self.settings.phone.clone()) {
            if !std::mem::replace(&mut self.settings.phone_half, true) {
                self.save_settings();
            }
            self.aside_for_phone(move || Done::Wrote(write_letter(&folder, &letter, found.letter.as_deref())));
        } else {
            self.phone.trouble = None;
        }
        if new.len() > knew
            && let Some(phone) = new.first()
        {
            if matches!(self.page, Page::Phone(Step::Code { .. })) {
                self.go(Page::Settings);
            }
            self.say(format!("{} is linked.", called(phone)));
        }
        if let Some(title) = step.both.first() {
            self.warn(format!("The password for {title} was changed here and on your phone. The later one counts, and the other is under its earlier passwords."));
        }
        Ok(())
    }

    /// The code for the phone, once the master password in the first box turns out right. The first time this is what links it.
    fn check_and_show(&mut self) {
        let password = std::mem::take(&mut self.first);
        self.fresh = true;
        if self.settings.phone.is_none() {
            self.problem = "Choose the folder first.".into();
            return;
        }
        let (contents, passwords, lock) = match vault::read(&self.vault_path()).and_then(|bytes| vault::open(&bytes, &password)) {
            Ok(open) => open,
            Err(why) => {
                self.problem = why.to_string();
                sound::play(Sound::Wrong);
                return;
            }
        };
        if self.passwords.is_none() {
            self.unlocked(contents, Some(passwords), lock);
        }
        match self.link_phone(&password) {
            Ok((size, cells)) => self.go(Page::Phone(Step::Code { size, cells })),
            Err(why) => self.problem = why,
        }
    }

    fn link_phone(&mut self, password: &str) -> Result<(usize, Vec<bool>), String> {
        let book = match self.phone.book.clone() {
            Some(book) if book.takes(password) => {
                self.phone.due = true;
                return stash::qr::draw(&book.code()).ok_or_else(|| "The code couldn't be drawn.".into());
            }
            // The master password was changed since. A code that takes the old one is no use to anyone.
            Some(mut book) => {
                book.again(password)?;
                book
            }
            None => match self.apart() {
                Some(mut book) => {
                    book.again(password)?;
                    book
                }
                None => Notebook::new(password)?,
            },
        };
        let picture = self.begin_book(book)?;
        let _ = fs::remove_file(self.apart_path());
        Ok(picture)
    }

    /// Nothing goes to the phone from here on. What it has, it keeps.
    fn unlink(&mut self) {
        // Without it linking again still works, so it's no reason to stay linked.
        if let (Some(book), Some(key)) = (&self.phone.book, self.lock.as_ref().and_then(|lock| lock.key_for(FOR)))
            && let Ok(sealed) = book.seal(&key)
        {
            let _ = vault::write(&self.apart_path(), &sealed);
        }
        if let Err(why) = fs::remove_file(self.book_path())
            && why.kind() != ErrorKind::NotFound
        {
            self.complain(format!("It couldn't be unlinked: {why}"));
            return;
        }
        if let (Some(folder), Some(book)) = (self.settings.phone.take(), self.phone.book.take()) {
            // Only if it's the one from here. Whoever still has it can't read it without the phone or this PC.
            std::thread::spawn(move || {
                let path = folder.join(LETTER);
                if fs::read(&path).is_ok_and(|letter| book.reads(&letter) == Ok(true)) {
                    let _ = fs::remove_file(path);
                }
            });
        }
        self.phone = Phone { unseen: self.phone.unseen, ..Default::default() };
        self.settings.phone_half = false;
        self.save_settings();
        self.go(Page::Settings);
        self.say("Unlinked. Your phone keeps what it has.");
    }

    #[cfg(test)]
    pub fn phone_busy(&self) -> bool {
        self.phone.work.is_some() || self.phone.due && self.phone.book.is_some() || self.phone.found.is_some()
    }

    #[cfg(test)]
    pub fn phone_code(&self) -> String {
        self.phone.book.as_ref().map(|book| book.code().to_string()).unwrap_or_default()
    }

    #[cfg(test)]
    pub fn phone_unseen(&self) -> u8 {
        self.phone.unseen
    }

    fn ask_for_folder(&mut self) {
        self.ask(asking::For::Phone, |dialog| dialog.set_title("The folder that goes to your phone").pick_folder());
    }

    pub fn phone_folder(&mut self, folder: PathBuf) {
        self.settings.phone = Some(folder.clone());
        self.save_settings();
        if let Some(mut book) = self.phone.book.clone() {
            book.folder = Some(folder);
            if let Err(why) = self.write_book(&book) {
                self.phone.trouble = Some(why);
            }
            (self.phone.book, self.phone.due) = (Some(book), true);
        }
    }

    /// While the code is showing, both windows stay out of screenshots, recordings and screen sharing. And a moment longer: what
    /// was drawn last is still there when the page has already gone.
    pub fn unseen_code(&mut self, ctx: &egui::Context) {
        if matches!(self.page, Page::Phone(Step::Code { .. })) {
            if self.phone.unseen == 0 && !self.settings.unseen {
                self.window.hide_from_capture(true);
            }
            self.phone.unseen = 3;
        } else if self.phone.unseen > 0 {
            self.phone.unseen -= 1;
            if self.phone.unseen == 0 {
                self.window.hide_from_capture(self.settings.unseen);
            }
            ctx.request_repaint();
        }
    }

    // ------------------------------------------------------------ pages

    pub fn phone_section(&mut self, ui: &mut egui::Ui) {
        pane_title(ui, "Google Drive", "Sync encrypted passwords and 2FA codes with SpeaR");
        ui.spacing_mut().item_spacing.y = 0.0;
        self.scrolling(ui, "Phone", |app, ui| {
            // While they're locked it can't be told whether that phone is still in step, but there is one.
            let linked = app.phone.book.is_some() || app.passwords.is_none() && app.settings.phone.is_some() && app.phone.there(&app.folder.join(BOOK));
            #[cfg(windows)]
            if !linked && !app.phone.shut && (!cfg!(test) || crate::integrated() || std::env::var_os("STASH_PICTURES").is_some()) {
                app.cloud_section(ui);
                return;
            }
            #[cfg(windows)]
            remark(ui, "Google Drive is paused while folder sync is configured. Back up both devices before unlinking the folder.");
            if linked { app.linked(ui) } else { app.unlinked(ui) }
        });
    }

    fn linked(&mut self, ui: &mut egui::Ui) {
        let open = self.phone.book.is_some();
        let phones: Vec<Other> = self.phone.book.iter().flat_map(Notebook::others).filter(|other| other.kind == "phone").collect();
        let well = open && !phones.is_empty() && self.phone.trouble.is_none();
        let (title, sub) = match &self.phone.trouble {
            _ if !open => ("Linked", "It goes on once your passwords are open"),
            Some(why) => ("Not in step just now", why.as_str()),
            None if phones.is_empty() => ("Waiting for your phone", "Scan the code with Stash on your phone"),
            None => ("In step with your phone", "A change on one is on the other too"),
        };
        let mood = if well { Mood::Well } else if open && self.phone.trouble.is_some() { Mood::Trouble } else { Mood::New };
        poster(ui, mood, title, sub);
        ui.add_space(12.0);
        let (mut show, mut elsewhere) = (false, false);
        card(ui, |ui| {
            for phone in &phones {
                lined(ui, Some(Glyph::Phone), &called(phone), &around(phone.seen), End::Nothing);
                rule(ui);
            }
            let place = self.settings.phone.as_deref().map(shown).unwrap_or_default();
            let away = self.phone.trouble.as_deref() == Some(AWAY);
            elsewhere = lined(ui, Some(Glyph::Folder), &place, "One encrypted file", if away { End::Button("Change") } else { End::Nothing }).clicked;
            rule(ui);
            show = lined(ui, Some(Glyph::Signs), if phones.is_empty() { "Show the code again" } else { "Link another phone" }, "Asks for your master password first", End::Into("")).clicked;
        });
        ui.add_space(14.0);
        let unlink = red_pill(ui, "Unlink").clicked();
        if elsewhere {
            self.ask_for_folder();
        } else if show {
            self.go(Page::Phone(Step::Ask));
        } else if unlink {
            self.go(Page::Phone(Step::Unlink));
        }
    }

    fn unlinked(&mut self, ui: &mut egui::Ui) {
        poster(ui, Mood::New, "Stash on your phone too", "Choose a folder synced with your phone");
        ui.add_space(12.0);
        if self.settings.phone.is_none() {
            if let Some(drive) = self.phone.drive.take() {
                self.phone_folder(drive);
            } else if self.phone.looking.is_none() && self.phone.looked.is_none() {
                self.phone.looked = Some(Instant::now());
                let (send, receive) = mpsc::channel();
                let ctx = self.ctx.clone();
                std::thread::spawn(move || {
                    let _ = send.send(platform::google_drive());
                    ctx.request_repaint();
                });
                self.phone.looking = Some(receive);
            }
        }
        let picked = self.settings.phone.clone();
        let pressed = card(ui, |ui| {
            let (title, sub) = match &picked {
                Some(folder) => (shown(folder), "One encrypted file goes here"),
                None => ("Your shared folder".to_owned(), "It wasn't found, so choose it yourself"),
            };
            lined(ui, Some(Glyph::Folder), &title, sub, End::Button(if picked.is_some() { "Change" } else { "Choose" })).clicked
        });
        if pressed {
            self.ask_for_folder();
        }
        if picked.is_some() {
            gap(ui);
            self.password_for_code(ui);
        }
        if self.phone.shut {
            remark(ui, "Your phone was linked before this master password, so it has to be linked again.");
        } else if let Some(why) = &self.phone.trouble {
            remark(ui, why);
        }
    }

    fn password_for_code(&mut self, ui: &mut egui::Ui) {
        card(ui, |ui| {
            entry(ui, "Show the code for your phone", "With your master password", End::Nothing);
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), door::BOX + 14.0), Sense::hover());
            let spot = Rect::from_min_size(rect.min + vec2(14.0, 0.0), vec2(rect.width() - 28.0, door::BOX));
            if self.password_box(ui, spot, "Master password", "Show the code", 0.0) && !self.moved && !self.first.is_empty() {
                self.check_and_show();
            }
        });
        if !self.problem.is_empty() && !self.moved {
            ui.add_space(8.0);
            line(ui.painter(), ui.cursor().min + vec2(14.0, 0.0), ui.available_width() - 28.0, &self.problem, medium(12.5), ERROR);
            ui.add_space(16.0);
        }
    }

    pub fn phone_page(&mut self, ui: &mut egui::Ui, step: &Step) {
        let title = match step {
            Step::Ask => "Show the code",
            Step::Code { .. } => "Scan it with your phone",
            Step::Unlink => "Unlink your phone",
        };
        if sub_title(ui, title) {
            self.back();
            return;
        }
        match step {
            Step::Ask => self.password_for_code(ui),
            Step::Code { size, cells } => {
                let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 300.0), Sense::hover());
                let file = self.settings.phone.as_deref().map_or(LETTER.to_owned(), way);
                let sheet = draw_qr(ui.painter(), pos2(rect.max.x - 150.0, rect.min.y + 12.0), *size, cells);
                let steps = [("Open Stash in SpeaR", "Settings, Your PC"), ("Scan this code", "It opens nothing by itself"), ("Choose the file", &file), ("Type your master password", "The one from this PC")];
                for (at, (text, sub)) in steps.into_iter().enumerate() {
                    let top = sheet.min.y + 6.0 + 64.0 * at as f32;
                    let spot = pos2(rect.min.x + 20.0, top + 19.0);
                    ui.painter().circle_filled(spot, 15.0, look::BLUE);
                    ui.painter().text(spot, Align2::CENTER_CENTER, at + 1, bold(14.0), Color32::WHITE);
                    let room = sheet.min.x - rect.min.x - 76.0;
                    line(ui.painter(), pos2(rect.min.x + 50.0, top), room, text, bold(15.0), look().text);
                    line(ui.painter(), pos2(rect.min.x + 50.0, top + 21.0), room, sub, medium(13.0), look().quiet);
                }
                ui.add_space(6.0);
                if pill(ui, "Done", true).clicked() {
                    self.go(Page::Settings);
                }
            }
            Step::Unlink => {
                about(ui, "Your phone keeps what it has and gets nothing new from here. If you lost it, change your most important passwords too.");
                ui.add_space(6.0);
                let wide = pill_width(ui, "Keep it") + pill_width(ui, "Unlink") + 10.0;
                let (row, _) = ui.allocate_exact_size(vec2(wide, 36.0), Sense::hover());
                ui.scope_builder(egui::UiBuilder::new().max_rect(row).layout(egui::Layout::left_to_right(egui::Align::Min)), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if pill(ui, "Keep it", true).clicked() {
                        self.back();
                    } else if red_pill(ui, "Unlink").clicked() {
                        self.unlink();
                    }
                });
            }
        }
    }
}

/// Which computer this is, so that a copy of this folder on another one knows that it's not the same any more.
pub(super) fn settle(book: &mut Notebook, folder: &Path) -> Result<(), String> {
    let (id, name) = platform::this_pc();
    let sum = Sha256::digest(format!("{id}\n{}", folder.display()));
    let home: String = sum[..16].iter().map(|byte| format!("{byte:02x}")).collect();
    book.settle(&home, &name, "pc", now().as_secs())
}

fn called(other: &Other) -> String {
    if other.name.is_empty() { "Your phone".into() } else { other.name.chars().take(40).collect() }
}

/// Every device says once a day that it's there, so this is right to about a day.
fn around(seen: u64) -> String {
    let day = |at: u64| vault::date(local(at));
    let today = now().as_secs();
    match day(seen) {
        then if then >= day(today) => "Last in step today".into(),
        then if then == day(today.saturating_sub(86_400)) => "Last in step yesterday".into(),
        then => format!("Last in step {}", entry::day(&then)),
    }
}

/// Where the phone finds the file: "My Drive, Stash phone.step", with the folders in between if there are any.
pub fn way(folder: &Path) -> String {
    let names: Vec<_> = folder.iter().map(|name| name.to_string_lossy()).collect();
    let from = names.iter().rposition(|name| name == "My Drive").unwrap_or(names.len().saturating_sub(1));
    names[from..].iter().map(|name| name.as_ref()).chain([LETTER]).collect::<Vec<_>>().join(", ")
}

/// A folder by its last name, or as Google Drive if it's that.
fn shown(folder: &Path) -> String {
    let name = file_name(folder);
    if name == "My Drive" { "Google Drive".into() } else { name }
}

/// This PC and the phone, and what it comes to.
fn poster(ui: &mut egui::Ui, mood: Mood, title: &str, sub: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 128.0), Sense::hover());
    pair::draw(ui.painter(), rect, mood);
    let (painter, middle) = (ui.painter(), rect.center());
    let x = rect.min.x + 240.0;
    line(painter, pos2(x, middle.y - 24.0), rect.max.x - x - 16.0, title, bold(18.0), Color32::WHITE);
    line(painter, pos2(x, middle.y + 4.0), rect.max.x - x - 16.0, sub, medium(13.5), white(200.0));
}
