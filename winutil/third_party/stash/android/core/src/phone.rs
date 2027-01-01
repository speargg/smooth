//! What the Android app asks for. Everything that's secret lives here: the app gets what it shows, and nothing of it before
//! the store is open. Questions and answers are JSON, except for the master password and the keys, which are plain bytes
//! that the app wipes.

use crate::{
    icons, logins::{Login, Passwords, REMOVED}, make, otp::{self, Account, Kind}, own, qr, rows::{self, Row}, site,
    step::{self, Notebook}, strength,
    vault::{self, Contents, Key, Lock, OpenError},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{cell::Cell, collections::{BTreeMap, HashMap}, fs, path::{Path, PathBuf}, sync::Mutex};
use zeroize::Zeroizing;

mod daily;
mod extra;

/// What's kept with a key for something beside the store. See `Lock::key_for`.
const APPS: &[u8] = b"apps";
const DRAFT: &[u8] = b"draft";
/// In front of the address of a page. No app can have a name like that.
const PAGE: &str = "page ";

pub struct Phone {
    folder: PathBuf,
    open: Option<Open>,
    coming: Option<extra::Coming>,
    /// Counts up whenever the logos of someone's own may have changed.
    logos: u64,
    /// The store was found damaged since this started.
    damaged: bool,
    /// Logins whose password was changed on both sides at once, until someone has been told.
    both: Vec<String>,
}

struct Open {
    contents: Contents,
    passwords: Passwords,
    lock: Lock,
    book: Option<Notebook>,
    rows: Vec<Row>,
    /// Which login someone picked for an app: by its name and who signed it, so another app can't pass for it.
    apps: BTreeMap<String, String>,
}

type Answer = Result<Value, String>;

#[derive(Deserialize)]
struct Entry {
    #[serde(default)]
    key: String,
    title: String,
    #[serde(default)]
    username: String,
    password: Zeroizing<String>,
    #[serde(default)]
    url: String,
    #[serde(default)]
    notes: Zeroizing<String>,
    /// A key or a link for a code, if one was put in.
    #[serde(default)]
    code: Zeroizing<String>,
    /// The logo, if one was picked in the form: what `icons::kept_as` calls it, or nothing to go by the name.
    #[serde(default)]
    logo: Option<String>,
    /// What the form said when it was opened. Whatever is still the same was never touched, so what came in from the PC since stays.
    #[serde(default)]
    from: Option<Before>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Before {
    title: String,
    username: String,
    password: Zeroizing<String>,
    url: String,
    notes: Zeroizing<String>,
}

/// When something was last written down in the notebook, or heard from another device, in unix seconds.
fn last_told(book: &Notebook) -> Option<u64> {
    #[derive(Deserialize)]
    struct Board {
        marks: BTreeMap<String, Vec<String>>,
    }
    #[derive(Deserialize)]
    struct Told {
        me: String,
        heard: u64,
        board: Board,
    }
    let told: Told = serde_json::from_slice(&Zeroizing::new(serde_json::to_vec(book).ok()?)).ok()?;
    // A mark is the time in thousandths, and then something random.
    let mark = told.board.marks.get(&told.me).and_then(|marks| marks.iter().filter_map(|mark| mark.split('-').next()?.parse::<u64>().ok()).max());
    Some(told.heard.max(mark.unwrap_or(0) / 1000))
}

/// Where the next version of a file that's sealed with another key waits until the store has that key too.
fn waiting(file: &Path) -> PathBuf {
    let mut name = file.file_name().unwrap_or_default().to_owned();
    name.push(".new");
    file.with_file_name(name)
}

/// Reads a file beside the store. After a new master password that was cut off halfway, the one that fits is the one that waits.
fn beside<T>(file: &Path, read: impl Fn(&[u8]) -> Option<T>) -> Option<T> {
    let next = waiting(file);
    if let Some(found) = fs::read(file).ok().and_then(|bytes| read(&bytes)) {
        let _ = fs::remove_file(next);
        return Some(found);
    }
    let found = read(&fs::read(&next).ok()?)?;
    let _ = fs::rename(next, file);
    Some(found)
}

const CLOSED: &str = "Stash is locked.";

impl Phone {
    pub fn new(folder: &Path) -> Self {
        Self { folder: folder.to_owned(), open: None, coming: None, logos: 0, damaged: false, both: Vec::new() }
    }

    /// "new", "locked", "open", "missing" if there are only copies, or "damaged" once that was found out.
    pub fn state(&self) -> &'static str {
        match (&self.open, vault::file(&self.folder).try_exists().unwrap_or(true)) {
            (Some(_), _) => "open",
            (None, true) if self.damaged => "damaged",
            (None, true) => "locked",
            (None, false) if vault::spares(&self.folder).is_empty() => "new",
            (None, false) => "missing",
        }
    }

    fn book_file(&self) -> PathBuf {
        self.folder.join("step.dat")
    }

    fn apps_file(&self) -> PathBuf {
        self.folder.join("apps.dat")
    }

    fn draft_file(&self) -> PathBuf {
        self.folder.join("draft.dat")
    }

    fn opened(&mut self, contents: Contents, passwords: Passwords, lock: Lock) {
        let book = lock.key_for(step::FOR).and_then(|key| beside(&self.book_file(), |bytes| Notebook::open(&key, bytes).ok()));
        let apps = lock.key_for(APPS).and_then(|key| beside(&self.apps_file(), |bytes| step::open_beside(&key, bytes).ok())).unwrap_or_default();
        self.damaged = false;
        self.open = Some(Open { contents, passwords, lock, book, rows: Vec::new(), apps });
        self.logos += 1;
        self.arrange();
    }

    /// Puts someone's own logos where the thread that asks can find them.
    fn shelve(&self) {
        thread_local! { static SEEN: Cell<u64> = const { Cell::new(u64::MAX) } }
        if SEEN.replace(self.logos) != self.logos {
            icons::put(self.open.as_ref().map(|open| own::all(&open.contents, Some(&open.passwords))).unwrap_or_default());
        }
    }

    fn arrange(&mut self) {
        self.shelve();
        if let Some(open) = &mut self.open {
            open.rows = rows::build(&open.passwords.logins, &open.contents.accounts, &open.contents.links, &open.contents.uses);
        }
    }

    pub fn create(&mut self, password: &str, now: u64) -> Result<(), String> {
        if self.state() != "new" {
            return Err("There's a Stash here already.".into());
        }
        if password.is_empty() {
            return Err("Choose a master password first.".into());
        }
        let (mut contents, passwords, mut lock) = (Contents::default(), Passwords::default(), Lock::new(password)?);
        vault::save(&self.folder, &mut contents, Some(&passwords), &mut lock, now)?;
        self.opened(contents, passwords, lock);
        Ok(())
    }

    /// Starts with a copy of the store from the PC.
    pub fn take(&mut self, copy: &[u8], password: &str, now: u64) -> Result<(), String> {
        if self.state() == "locked" || self.state() == "open" {
            return Err("There's a Stash here already.".into());
        }
        if !vault::is_vault(copy) {
            return Err("That isn't a copy of Stash.".into());
        }
        let (mut contents, passwords, mut lock) = vault::open(copy, password).map_err(|e| e.to_string())?;
        // It's this phone's own from here on, so it gets a lock of its own.
        vault::put_back(&self.folder, copy, now)?;
        lock = Lock::new(password)?.replacing(&lock);
        vault::save(&self.folder, &mut contents, Some(&passwords), &mut lock, now)?;
        self.opened(contents, passwords, lock);
        Ok(())
    }

    /// False if the password isn't right.
    pub fn unlock(&mut self, password: &str) -> Result<bool, String> {
        if self.with_file(|bytes| vault::open(bytes, password))? {
            return Ok(true);
        }
        // The copy of the last save is the same, byte for byte. If it isn't, and this password opens it, then it's the file that's wrong.
        let latest = vault::spares(&self.folder).into_iter().find(|spare| spare.kind == vault::Which::Latest).and_then(|spare| fs::read(spare.path).ok());
        if let (Some(copy), Ok(there)) = (latest, fs::read(vault::file(&self.folder)))
            && copy != there
            && vault::open(&copy, password).is_ok()
        {
            self.damaged = true;
            return Err(OpenError::Unreadable.to_string());
        }
        Ok(false)
    }

    /// For a store that's damaged or gone: puts the newest copy this password opens in its place, and opens that. The damaged file is
    /// set aside, never deleted. Gives back when the copy was saved, or nothing if the password opens none.
    pub fn rescue(&mut self, password: &str, clock: u64) -> Result<Option<u64>, String> {
        if !matches!(self.state(), "missing" | "damaged") {
            return Err("There's nothing to bring back.".into());
        }
        if self.with_file(|bytes| vault::open(bytes, password)) == Ok(true) {
            return Ok(Some(self.open()?.contents.saved));
        }
        // Copies with the same start have the same password, so a wrong one is only tried once.
        let mut wrong: Vec<Vec<u8>> = Vec::new();
        for spare in vault::spares(&self.folder) {
            let Ok(copy) = fs::read(&spare.path) else { continue };
            let start = copy[..copy.len().min(36)].to_vec();
            if wrong.contains(&start) {
                continue;
            }
            match vault::open(&copy, password) {
                Ok((contents, passwords, lock)) => {
                    vault::put_back(&self.folder, &copy, clock / 1000)?;
                    let saved = contents.saved;
                    self.opened(contents, passwords, lock);
                    self.catch_up(clock);
                    return Ok(Some(saved));
                }
                Err(OpenError::WrongPassword) => wrong.push(start),
                Err(_) => {}
            }
        }
        Ok(None)
    }

    /// A phone that's linked has written down everything that was changed since a copy was made, so that comes back too.
    fn catch_up(&mut self, clock: u64) {
        let (folder, file) = (self.folder.clone(), self.book_file());
        let Some(open) = &mut self.open else { return };
        let Some(mut book) = open.book.clone() else { return };
        // If the store was saved and then nothing was written down any more, the copy is the newer of the two. What it has more is found
        // by the next look, as a change made here.
        let last = if book.saved > 0 { Some(book.saved) } else { last_told(&book) };
        if last.is_none_or(|last| last <= open.contents.saved) {
            return;
        }
        let (mut contents, mut passwords) = (open.contents.clone(), open.passwords.clone());
        if book.renew(&mut contents, &mut passwords, clock) == Ok(true) && vault::save(&folder, &mut contents, Some(&passwords), &mut open.lock, clock / 1000).is_ok() {
            (open.contents, open.passwords, open.book) = (contents, passwords, Some(book));
            let _ = open.write_book(&file);
            self.logos += 1;
            self.arrange();
        }
    }

    /// With the keys the phone's hardware kept.
    pub fn unlock_keys(&mut self, keys: &[u8]) -> Result<bool, String> {
        let (codes, rest) = keys.split_first_chunk::<32>().ok_or("Those aren't the keys.")?;
        let passwords: &[u8; 32] = rest.try_into().map_err(|_| "Those aren't the keys.")?;
        self.with_file(|bytes| vault::open_with(bytes, Key::new(*codes), Key::new(*passwords)))
    }

    fn with_file(&mut self, open: impl Fn(&[u8]) -> Result<(Contents, Passwords, Lock), OpenError>) -> Result<bool, String> {
        let bytes = vault::read(&vault::file(&self.folder)).map_err(|e| e.to_string())?;
        match open(&bytes) {
            Ok((contents, passwords, lock)) => self.opened(contents, passwords, lock),
            Err(OpenError::WrongPassword) => return Ok(false),
            Err(why) => {
                self.damaged |= why == OpenError::Unreadable;
                return Err(why.to_string());
            }
        }
        Ok(true)
    }

    pub fn keys(&self) -> Result<Zeroizing<Vec<u8>>, String> {
        let (codes, passwords) = self.open()?.lock.keys().ok_or(CLOSED)?;
        Ok(Zeroizing::new([&codes[..], &passwords[..]].concat()))
    }

    /// Everything that was open is dropped, and wiped with that.
    pub fn lock(&mut self) {
        self.open = None;
        self.coming = None;
        self.both.clear();
        self.logos += 1;
        self.shelve();
    }

    pub fn change_password(&mut self, old: &str, new: &str, now: u64) -> Result<bool, String> {
        if new.is_empty() {
            return Err("Choose a new master password first.".into());
        }
        let bytes = vault::read(&vault::file(&self.folder)).map_err(|e| e.to_string())?;
        match vault::open(&bytes, old) {
            Err(OpenError::WrongPassword) => return Ok(false),
            Err(why) => return Err(why.to_string()),
            Ok(_) => {}
        }
        let (folder, book, apps) = (self.folder.clone(), self.book_file(), self.apps_file());
        let open = self.open.as_mut().ok_or(CLOSED)?;
        let mut lock = Lock::new(new)?.replacing(&open.lock);
        // What's beside the store has to open with the new password too. It's put ready first, so if anything fails before the store
        // is saved, nothing has changed, and if it stops right after that, it's found the next time.
        let files = [(book, open.sealed_book(&lock)?), (apps, open.sealed_apps(&lock)?)];
        for (file, sealed) in &files {
            if let Some(sealed) = sealed {
                vault::write(&waiting(file), sealed)?;
            }
        }
        // The copy of the last save makes way first. If it stops between the two, nothing with the old password may pass for the latest.
        let latest = vault::backups(&folder).join("vault latest.dat");
        let name = |at: u64| vault::backups(&folder).join(format!("vault {} {:02}-{:02}-{:02}.dat", vault::date(at), at / 3600 % 24, at / 60 % 60, at % 60));
        let aside = (now..).map(name).find(|path| !path.exists()).expect("there's always a later second");
        let moved = fs::rename(&latest, &aside).is_ok();
        // Flushed, or after a power cut the file could be the new one and this still the old one. Where a folder can't be, nothing's lost.
        let _ = fs::File::open(vault::backups(&folder)).and_then(|folder| folder.sync_all());
        if let Err(why) = vault::save(&folder, &mut open.contents, Some(&open.passwords), &mut lock, now) {
            if moved {
                let _ = fs::rename(&aside, &latest);
            }
            return Err(why);
        }
        open.lock = lock;
        for (file, _) in files.iter().filter(|(_, sealed)| sealed.is_some()) {
            let _ = fs::rename(waiting(file), file);
        }
        let _ = fs::remove_file(self.draft_file());
        Ok(true)
    }

    fn open(&self) -> Result<&Open, String> {
        self.open.as_ref().ok_or_else(|| CLOSED.into())
    }

    /// Changes the store and saves it. If it can't be saved, nothing was changed.
    fn edit<T>(&mut self, now: u64, change: impl FnOnce(&mut Contents, &mut Passwords) -> Result<T, String>) -> Result<T, String> {
        let (folder, file) = (self.folder.clone(), self.book_file());
        let open = self.open.as_mut().ok_or(CLOSED)?;
        let (mut contents, mut passwords) = (open.contents.clone(), open.passwords.clone());
        let out = change(&mut contents, &mut passwords)?;
        own::sort(&mut contents, &mut passwords);
        // Codes go with logins by their names. What has a new one, or stands beside another of that name now, still has its own code.
        if contents.accounts != open.contents.accounts || passwords.logins != open.passwords.logins {
            let pairs = |rows: &[Row], logins: &[Login], accounts: &[Account]| rows.iter().filter_map(|row| Some((accounts[row.code?].id(), logins[row.login?].id.clone()))).collect::<HashMap<_, _>>();
            let before = pairs(&open.rows, &open.passwords.logins, &open.contents.accounts);
            let after = pairs(&rows::build(&passwords.logins, &contents.accounts, &contents.links, &contents.uses), &passwords.logins, &contents.accounts);
            for (code, login) in before {
                if after.get(&code) != Some(&login) && contents.accounts.iter().any(|a| a.id() == code) && passwords.logins.iter().any(|l| l.id == login) {
                    // One that says a login that's gone by now says nothing any more.
                    if contents.links.get(&code).is_none_or(|link| link.as_ref().is_some_and(|id| !passwords.logins.iter().any(|l| l.id == *id))) {
                        contents.links.insert(code, Some(login));
                    }
                }
            }
        }
        vault::save(&folder, &mut contents, Some(&passwords), &mut open.lock, now)?;
        (open.contents, open.passwords) = (contents, passwords);
        // Written down right away, as by the next look something may be thrown out too. If that fails it's found then.
        if let Some(book) = &mut open.book
            && book.note(&open.contents, &open.passwords, now * 1000)?
        {
            let _ = open.write_book(&file);
        }
        self.logos += 1;
        self.arrange();
        Ok(out)
    }

    /// Links this phone with the PC: what its code said, its master password, and the letter it left. False if the password isn't the PC's.
    pub fn link(&mut self, code: &str, password: &str, name: &str, letter: &[u8]) -> Result<bool, String> {
        let file = self.book_file();
        let open = self.open.as_mut().ok_or(CLOSED)?;
        // What it knows stays known if it was linked before, so what was removed on the PC meanwhile doesn't come back.
        let mut book = match &open.book {
            Some(before) => before.relinked(code, password)?,
            None => Notebook::linked(code, password)?,
        };
        if !book.reads(letter).map_err(|e| e.to_string())? {
            return Ok(false);
        }
        // A phone's own folder never goes anywhere else.
        book.settle("phone", name, "phone", 0)?;
        open.book = Some(book);
        open.write_book(&file)?;
        Ok(true)
    }

    /// Joins this phone with the letter its other device left, and gives back what's to be written over it.
    pub fn step(&mut self, letter: Option<&[u8]>, clock: u64) -> Result<step::Step, String> {
        let (folder, file) = (self.folder.clone(), self.book_file());
        let open = self.open.as_mut().ok_or(CLOSED)?;
        let mut book = open.book.clone().filter(|book| !book.apart).ok_or("This phone isn't linked to your PC.")?;
        let (mut contents, mut passwords) = (open.contents.clone(), open.passwords.clone());
        let step = book.step(letter, &mut contents, &mut passwords, clock).map_err(|e| e.to_string())?;
        if step.changed {
            vault::save(&folder, &mut contents, Some(&passwords), &mut open.lock, clock / 1000)?;
            (open.contents, open.passwords) = (contents, passwords);
        }
        open.book = Some(book);
        let written = open.write_book(&file);
        self.both.extend(step.both.iter().cloned());
        self.logos += 1;
        self.arrange();
        written.map(|()| step)
    }

    fn unique(&self, key: &str) -> Result<&Row, String> {
        self.open()?.rows.iter().find(|row| row.key() == key).ok_or_else(|| "That isn't here any more.".into())
    }

    pub fn password(&self, key: &str) -> Result<Zeroizing<String>, String> {
        let login = self.unique(key)?.login.ok_or("There's no password for this.")?;
        Ok(self.open()?.passwords.logins[login].password.clone())
    }

    pub fn call(&mut self, what: &str, ask: &Value, clock: u64) -> Answer {
        let now = clock / 1000;
        let text = |name: &str| ask[name].as_str().unwrap_or_default().to_owned();
        self.shelve();
        match what {
            "state" => Ok(json!(self.state())),
            // These say nothing of what's in the store, so they work while it's locked.
            "copies" | "whose" => self.daily(what, ask),
            "rows" => {
                let open = self.open()?;
                let only = text("only");
                let found = rows::search(&open.rows, &text("search"));
                let group = Some(text("group")).filter(|name| !name.is_empty()).and_then(|name| open.contents.groups.iter().find(|group| group.name == name));
                let fits = |row: &Row| match only.as_str() {
                    "codes" => row.code.is_some(),
                    "passwords" => row.login.is_some(),
                    _ => true,
                };
                // Among all of them, so one that's looked for says the same as it does in the whole list. It's counted once: holding
                // each against all others takes far too long where thousands have the same name.
                let called = |row: &Row| row.name.trim().to_lowercase();
                let (mut same, mut said): (HashMap<String, usize>, HashMap<(String, usize, String), usize>) = Default::default();
                for row in open.rows.iter().filter(|row| fits(row)) {
                    *same.entry(called(row)).or_default() += 1;
                }
                for row in open.rows.iter().filter(|row| fits(row) && same[&called(row)] > 1) {
                    for (which, says) in open.tells(row).into_iter().enumerate() {
                        *said.entry((called(row), which, says.to_ascii_lowercase())).or_default() += 1;
                    }
                }
                // The first that only this one says. Nothing if it's the only one with its name, or if nothing tells.
                let apart = |row: &Row| {
                    let only = |(which, says): &(usize, String)| !says.trim().is_empty() && said[&(called(row), *which, says.to_ascii_lowercase())] == 1;
                    if same[&called(row)] < 2 { None } else { open.tells(row).into_iter().enumerate().find(only) }
                };
                let shown = |row: &&Row| {
                    let mut out = open.shown(row, now);
                    // A login without a username may have a code that does say whose it is.
                    if row.shown.is_empty()
                        && let Some(at) = row.code
                        && row.login.is_some()
                    {
                        out["user"] = json!(open.contents.accounts[at].subtitle());
                    }
                    out["apart"] = json!(apart(row).map_or(String::new(), |(_, says)| says));
                    out
                };
                Ok(found.iter().filter(|row| fits(row) && group.is_none_or(|group| group.has(row))).map(shown).collect())
            }
            "entry" => {
                let row = self.unique(&text("key"))?;
                let open = self.open()?;
                let mut out = open.shown(row, now);
                if let Some(at) = row.login {
                    let login = &open.passwords.logins[at];
                    out["title"] = json!(login.title);
                    out["username"] = json!(login.username);
                    out["url"] = json!(login.url);
                    out["site"] = json!(site::short(&login.url));
                    out["page"] = json!(site::page(&login.url));
                    out["notes"] = json!(login.notes.as_str());
                    out["strength"] = json!(strength::of(&login.password, &[&login.title, &login.username]) as u8);
                    out["again"] = json!(open.passwords.logins.iter().filter(|other| other.password == login.password && !login.password.is_empty()).count() - usize::from(!login.password.is_empty()));
                    out["earlier"] = json!(login.earlier.len());
                    out["changed"] = json!(login.changed);
                }
                if let (None, Some(at)) = (row.login, row.code) {
                    let account = &open.contents.accounts[at];
                    out["title"] = json!(account.title());
                    out["username"] = json!(account.subtitle());
                }
                out["groups"] = open.contents.groups.iter().filter(|group| group.has(row)).map(|group| json!({"name": group.name, "colour": group.rgb()})).collect();
                Ok(out)
            }
            "used" => {
                let ids = self.unique(&text("key"))?.ids.clone();
                self.edit(now, |contents, _| {
                    for id in ids {
                        *contents.uses.entry(id).or_default() += 1;
                    }
                    Ok(Value::Null)
                })
            }
            // Only for codes that change with every use: this one is used up.
            "next" => {
                let at = self.unique(&text("key"))?.code.ok_or("There's no code for this.")?;
                self.edit(now, |contents, _| {
                    if let Kind::Counter { next } = &mut contents.accounts[at].kind {
                        *next += 1;
                    }
                    Ok(Value::Null)
                })
            }
            "save" => {
                let entry: Entry = serde_json::from_value(ask.clone()).map_err(|e| e.to_string())?;
                self.save(entry, now)
            }
            "remove" => {
                let row = self.unique(&text("key"))?;
                let (login, code) = (row.login, row.code.filter(|_| row.login.is_none()));
                self.edit(now, |contents, passwords| {
                    if let Some(at) = login {
                        let gone = passwords.logins.remove(at);
                        passwords.removed.insert(0, gone);
                        passwords.removed.truncate(REMOVED);
                    }
                    if let Some(at) = code {
                        let gone = contents.accounts.remove(at);
                        contents.removed.insert(0, gone);
                        contents.removed.truncate(REMOVED);
                    }
                    Ok(Value::Null)
                })
            }
            "bin" => {
                let open = self.open()?;
                let login = |(at, login): (usize, &Login)| json!({"at": at, "id": login.id, "code": false, "name": login.title, "user": login.username, "icon": rows::login_icon(login, &login.title)});
                let code = |(at, code): (usize, &Account)| json!({"at": at, "id": code.id(), "code": true, "name": code.title(), "user": code.subtitle(), "icon": rows::code_icon(code, code.title())});
                Ok(open.passwords.removed.iter().enumerate().map(login).chain(open.contents.removed.iter().enumerate().map(code)).collect())
            }
            "restore" => {
                let (at, code, id) = (ask["at"].as_u64().unwrap_or(u64::MAX) as usize, ask["code"] == true, text("id"));
                let open = self.open()?;
                let there = if code { open.contents.removed.get(at).map(Account::id) } else { open.passwords.removed.get(at).map(|login| login.id.clone()) };
                // With an `id` it's only that one, whatever moved up to its place since.
                let there = there.filter(|there| id.is_empty() || *there == id).ok_or("That isn't here any more.")?;
                // One key is one code. Beside the entry that has it now there would be two of it, or it would go from one to the other.
                if let Some(has) = open.rows.iter().find(|row| code && row.code.is_some_and(|at| open.contents.accounts[at].id() == there)) {
                    return Err(format!("{} has this code already.", has.name));
                }
                self.edit(now, |contents, passwords| {
                    if code {
                        contents.accounts.push(contents.removed.remove(at));
                    } else {
                        passwords.logins.push(passwords.removed.remove(at));
                    }
                    Ok(Value::Null)
                })
            }
            "make" => {
                let length = ask["length"].as_u64().unwrap_or(20) as usize;
                Ok(json!(make::password_of(length.clamp(make::SHORTEST, make::LONGEST), ask["symbols"] != false, false)?.as_str()))
            }
            // What a scanned or pasted text is: a code to add, or the PC to link with.
            "read" => {
                let found = text("text");
                if Notebook::is_code(&found) {
                    return Ok(json!({"kind": "link"}));
                }
                let import = otp::import_text(&found)?;
                Ok(json!({"kind": "codes", "names": import.accounts.iter().map(|a| json!({"name": a.title(), "user": a.subtitle(), "icon": rows::code_icon(a, a.title())})).collect::<Vec<_>>(), "parts": import.parts}))
            }
            "add codes" => {
                let import = otp::import_text(&text("text"))?;
                self.edit(now, |contents, _| {
                    let before = contents.accounts.len();
                    for account in import.accounts {
                        if !contents.accounts.iter().any(|have| have.id() == account.id()) {
                            contents.accounts.push(account);
                        }
                    }
                    Ok(json!(contents.accounts.len() - before))
                })
            }
            "linked" => Ok(json!(self.open()?.book.as_ref().filter(|book| !book.apart).map(|book| book.heard))),
            // The notebook stays, only for this phone: linked again without it, whatever was changed meanwhile would be undone.
            "unlink" => {
                let file = self.book_file();
                let open = self.open.as_mut().ok_or(CLOSED)?;
                let Some(book) = &mut open.book else { return Ok(Value::Null) };
                book.apart = true;
                if let Err(why) = open.write_book(&file) {
                    open.book.iter_mut().for_each(|book| book.apart = false);
                    return Err(format!("That couldn't be undone: {why}"));
                }
                Ok(Value::Null)
            }
            "fits" => {
                let open = self.open()?;
                let app = text("app");
                let one = |(row, sure): (&Row, bool)| {
                    let mut out = open.shown(row, now);
                    out["sure"] = json!(sure);
                    out
                };
                Ok(open.fits(&text("host"), &app).into_iter().map(one).collect())
            }
            // For an app, or for the page with that address. A page is only remembered for a login of the same owner: see `fits`.
            "remember app" => {
                let login = self.unique(&text("key"))?.ids[0].clone();
                let file = self.apps_file();
                let (app, host) = (text("app"), rows::whole_host(&text("host")));
                let name = if host.is_empty() { app } else { [PAGE, &host].concat() };
                if name.is_empty() {
                    return Ok(Value::Null);
                }
                let open = self.open.as_mut().ok_or(CLOSED)?;
                open.apps.insert(name, login);
                open.write_apps(&file)?;
                Ok(Value::Null)
            }
            // Something half typed, sealed like the rest, for when Stash locks in the middle of it.
            "keep draft" => {
                let key = self.open()?.lock.key_for(DRAFT).ok_or(CLOSED)?;
                vault::write(&self.draft_file(), &step::seal_beside(&key, &ask["draft"]).map_err(|e| e.to_string())?)?;
                Ok(Value::Null)
            }
            "draft" => {
                let key = self.open()?.lock.key_for(DRAFT).ok_or(CLOSED)?;
                Ok(fs::read(self.draft_file()).ok().and_then(|bytes| step::open_beside(&key, &bytes).ok()).unwrap_or_default())
            }
            "drop draft" => {
                let _ = fs::remove_file(self.draft_file());
                Ok(Value::Null)
            }
            // Told once.
            "both" => Ok(json!(std::mem::take(&mut self.both))),
            "counts" => {
                let open = self.open()?;
                Ok(json!({"passwords": open.passwords.logins.len(), "codes": open.contents.accounts.len(), "bin": open.passwords.removed.len() + open.contents.removed.len()}))
            }
            _ => self.more(what, ask, now),
        }
    }

    fn save(&mut self, mut entry: Entry, now: u64) -> Answer {
        let alone = entry.key.is_empty() && entry.password.is_empty() && entry.url.trim().is_empty() && entry.notes.trim().is_empty();
        let mut named = false;
        // A link says how the codes are made, and a key alone doesn't.
        let told = otp::import_text(&entry.code).is_ok();
        let code = if entry.code.trim().is_empty() {
            None
        } else if let Ok(mut import) = otp::import_text(&entry.code) {
            if import.accounts.len() > 1 {
                return Err(format!("That's {} codes. Put them in one at a time.", import.accounts.len()));
            }
            let mut code = import.accounts.remove(0);
            // What was typed counts, and the link says the rest.
            if entry.title.trim().is_empty() && entry.url.trim().is_empty() && !(code.issuer.is_empty() && code.name.is_empty()) {
                entry.title = code.title().to_owned();
                named = true;
            }
            if alone && !named && !entry.title.trim().is_empty() {
                let name = if entry.username.trim().is_empty() { code.name.clone() } else { entry.username.trim().to_owned() };
                (code.issuer, code.name) = (entry.title.trim().to_owned(), name);
            }
            Some(code)
        } else {
            Some(Account::typed(&entry.title, &entry.username, &entry.code)?)
        };
        if entry.title.trim().is_empty() && entry.url.trim().is_empty() {
            return Err("It needs a name.".into());
        }
        let known = if entry.key.is_empty() { None } else { Some(self.unique(&entry.key)?.clone()) };
        // One key is one code, so it can't quietly go from one entry to another. One by itself does get its login with this, but doesn't
        // make way for another one by itself.
        if let Some(code) = &code {
            let open = self.open()?;
            let other = |row: &&Row| (row.login.is_some() || known.as_ref().is_some_and(|known| known.login.is_none())) && known.as_ref().is_none_or(|known| known.key() != row.key()) && row.code.is_some_and(|at| open.contents.accounts[at].id() == code.id());
            if let Some(has) = open.rows.iter().find(other) {
                return Err(format!("{} has this code already.", has.name));
            }
        }
        let new = Login::new_id()?;
        let logo = entry.logo.take().map(|kept| Some(kept).filter(|kept| !kept.is_empty()));
        let id = self.edit(now, |contents, passwords| {
            // The same key again puts right what was wrong about it, but a counter never goes back.
            if let Some(code) = code.as_ref().filter(|code| told && contents.accounts.iter().any(|have| have.id() == code.id())) {
                extra::put(&mut contents.accounts, code.clone());
            }
            // A new code takes the place of the one there was, which can be put back.
            let mut known = known;
            if let (Some(row), Some(new)) = (&mut known, &code)
                && let Some(at) = row.code.filter(|&at| contents.accounts[at].id() != new.id())
            {
                let old = contents.accounts.remove(at);
                // One that was here by itself comes along as it is, or a counter would begin again.
                let mut new = contents.accounts.iter().position(|have| have.id() == new.id()).map_or_else(|| new.clone(), |at| contents.accounts.remove(at));
                // It goes on as the same entry: its name, its logo, its groups, its place in the list, and what was said about its login.
                if let Some(link) = contents.links.remove(&old.id()) {
                    contents.links.insert(new.id(), link);
                }
                if let Some(used) = contents.uses.remove(&old.id()) {
                    contents.uses.insert(new.id(), used);
                }
                (new.issuer, new.name, new.icon) = (old.issuer.clone(), old.name.clone(), old.icon.clone());
                for group in &mut contents.groups {
                    if group.members.remove(&old.id()) {
                        group.members.insert(new.id());
                    }
                }
                let at = at.min(contents.accounts.len());
                contents.accounts.insert(at, new);
                contents.removed.insert(0, old);
                contents.removed.truncate(REMOVED);
                row.code = Some(at);
            }
            // A new code by itself.
            if let (None, Some(code)) = (&known, &code) && entry.password.is_empty() && entry.url.trim().is_empty() && entry.notes.trim().is_empty() {
                if contents.accounts.iter().any(|have| have.id() == code.id()) {
                    return Err("That's in here already.".into());
                }
                contents.accounts.push(code.clone());
                if let (Some(kept), Some(new)) = (logo, contents.accounts.last_mut()) {
                    new.icon = kept;
                }
                return Ok(code.id());
            }
            let at = match known.as_ref().map(|row| (row.login, row.code)) {
                Some((Some(at), _)) => at,
                // A code by itself: its name can change, and it gets a login once there's a password for it.
                Some((None, Some(at))) if entry.password.is_empty() && entry.url.trim().is_empty() && entry.notes.trim().is_empty() => {
                    let account = &mut contents.accounts[at];
                    if entry.from.as_ref().is_none_or(|from| from.title != entry.title || from.username != entry.username) {
                        (account.issuer, account.name) = (entry.title.trim().to_owned(), entry.username.trim().to_owned());
                    }
                    if let Some(kept) = logo {
                        account.icon = kept;
                    }
                    return Ok(account.id());
                }
                other => {
                    if let Some((_, Some(at))) = other {
                        contents.links.insert(contents.accounts[at].id(), Some(new.clone()));
                    }
                    passwords.logins.push(Login { id: new.clone(), ..Default::default() });
                    passwords.logins.len() - 1
                }
            };
            let login = &mut passwords.logins[at];
            // Only what was changed in the form. The PC may have changed the rest while it was open.
            let from = entry.from.as_ref().filter(|_| login.id != new);
            if from.is_none_or(|from| from.title != entry.title) {
                login.title = entry.title.trim().to_owned();
            }
            if from.is_none_or(|from| from.username != entry.username) {
                login.username = entry.username.trim().to_owned();
            }
            if from.is_none_or(|from| from.url != entry.url) {
                login.url = entry.url.trim().to_owned();
            }
            if from.is_none_or(|from| *from.notes != *entry.notes) {
                login.notes = entry.notes.clone();
            }
            if from.is_none_or(|from| *from.password != *entry.password) {
                login.set_password(entry.password.clone(), now);
            }
            if let Some(kept) = logo {
                // Its code has the same one, or that would be seen where the login goes by its name.
                if let Some(at) = known.as_ref().and_then(|row| row.code) {
                    contents.accounts[at].icon.clone_from(&kept);
                }
                login.icon = kept;
            }
            if let Some(code) = code {
                contents.links.insert(code.id(), Some(login.id.clone()));
                if !contents.accounts.iter().any(|have| have.id() == code.id()) {
                    contents.accounts.push(code);
                }
            }
            Ok(login.id.clone())
        })?;
        Ok(json!(id))
    }
}

impl Open {
    fn sealed_book(&self, lock: &Lock) -> Result<Option<Vec<u8>>, String> {
        let (Some(book), Some(key)) = (&self.book, lock.key_for(step::FOR)) else { return Ok(None) };
        let mut book = book.clone();
        book.saved = self.contents.saved;
        book.seal(&key).map(Some).map_err(|e| e.to_string())
    }

    fn sealed_apps(&self, lock: &Lock) -> Result<Option<Vec<u8>>, String> {
        let Some(key) = lock.key_for(APPS).filter(|_| !self.apps.is_empty()) else { return Ok(None) };
        step::seal_beside(&key, &self.apps).map(Some).map_err(|e| e.to_string())
    }

    fn write_book(&self, file: &Path) -> Result<(), String> {
        self.sealed_book(&self.lock)?.map_or(Ok(()), |sealed| vault::write(file, &sealed))
    }

    fn write_apps(&self, file: &Path) -> Result<(), String> {
        self.sealed_apps(&self.lock)?.map_or(Ok(()), |sealed| vault::write(file, &sealed))
    }

    /// What can tell one from the others with the same name, the best first: whose it is, whose its code is, its site and its group.
    fn tells(&self, row: &Row) -> [String; 4] {
        [
            row.shown.clone(),
            row.code.map_or(String::new(), |at| self.contents.accounts[at].subtitle().to_owned()),
            row.login.map_or(String::new(), |at| site::short(&self.passwords.logins[at].url)),
            self.contents.groups.iter().find(|group| group.has(row)).map_or(String::new(), |group| group.name.clone()),
        ]
    }

    fn shown(&self, row: &Row, now: u64) -> Value {
        let mut out = json!({"key": row.key(), "name": row.name, "user": row.shown, "icon": row.icon, "login": row.login.is_some()});
        if let Some(account) = row.code.map(|at| &self.contents.accounts[at]) {
            out["code"] = json!(account.code_at(now));
            out["period"] = json!(match account.kind {
                Kind::Time { period } => period.max(1),
                Kind::Steam => 30,
                Kind::Counter { .. } => 0,
            });
        }
        out
    }

    /// What may be offered for a page or an app. For a page that's by its address alone, so a page that only looks like
    /// another gets nothing. An app can call itself anything, so it only gets what was picked for it before.
    ///
    /// With each comes whether it may go in without asking: only at the very address it was kept for, or where someone said yes to it
    /// before. A neighbour under the same ending can be a stranger, as nobody knows all endings under which anyone gets a name.
    fn fits(&self, host: &str, app: &str) -> Vec<(&Row, bool)> {
        let host = rows::whole_host(host);
        let mine = |row: &&Row| row.login.is_some_and(|at| same_owner(&rows::whole_host(&self.passwords.logins[at].url), &host));
        if !host.is_empty() {
            let mut found: Vec<&Row> = self.rows.iter().filter(mine).collect();
            let said = self.apps.get(&[PAGE, &host].concat());
            let sure = |row: &Row| said == Some(&row.ids[0]) || row.login.is_some_and(|at| rows::whole_host(&self.passwords.logins[at].url) == host);
            found.sort_by_key(|row| !sure(row));
            return found.into_iter().map(|row| (row, sure(row))).collect();
        }
        self.apps.get(app).into_iter().flat_map(|id| self.rows.iter().filter(move |row| row.ids[0] == *id)).map(|row| (row, true)).collect()
    }
}

/// Endings under which anyone can have a name of their own, besides those with one part. Not all there are: with one that's
/// missing here, more is offered than should be, so the ones with pages of strangers matter most.
const SHARED: &[&str] = &[
    "github.io", "gitlab.io", "vercel.app", "netlify.app", "pages.dev", "workers.dev", "web.app", "firebaseapp.com", "herokuapp.com", "azurewebsites.net", "cloudfront.net",
    "amazonaws.com", "blogspot.com", "wordpress.com", "weebly.com", "wixsite.com", "squarespace.com", "myshopify.com", "tumblr.com", "replit.app", "repl.co", "glitch.me",
    "notion.site", "ngrok.io", "ngrok.app", "ngrok-free.app", "duckdns.org", "ddns.net", "no-ip.org", "dyndns.org", "surge.sh", "render.com", "onrender.com", "fly.dev", "deno.dev",
    "r2.dev", "webflow.io", "framer.app", "carrd.co", "itch.io", "neocities.org", "altervista.org", "translate.goog", "appspot.com", "run.app", "azurestaticapps.net", "ts.net",
    "blogspot.com.au", "blogspot.co.uk", "blogspot.de", "blogspot.fr", "blogspot.ca", "blogspot.in", "streamlit.app", "supabase.co", "pythonanywhere.com", "hf.space", "ngrok.dev",
    "ngrok-free.dev", "square.site", "cloudapp.net", "cloudapp.azure.com", "azureedge.net", "eu.org", "uk.com", "us.com", "eu.com", "gb.net", "in.net", "eco.br", "blog.br", "firm.in",
    "substack.com", "medium.com", "gitbook.io", "readthedocs.io", "codeberg.page", "bitbucket.io", "webcontainer.io", "stackblitz.io", "csb.app", "codesandbox.io", "railway.app",
    "up.railway.app", "koyeb.app", "northflank.app", "wixstudio.io", "wpengine.com", "wpcomstaging.com", "myfritz.net", "synology.me", "hopto.org", "zapto.org", "sytes.net",
    "strikingly.com", "jimdofree.com", "webador.com", "godaddysites.com", "mystrikingly.com", "livejournal.com", "bubbleapps.io", "softr.app", "typeform.com",
    "trycloudflare.com", "sharepoint.com", "zendesk.com", "atlassian.net", "lovable.app", "bolt.host", "claude.site",
];

/// The part of an address that belongs to one owner: "login.nab.com.au" is nab.com.au's. None for a number or a bare name.
fn owner(host: &str) -> Option<&str> {
    let host = host.trim_end_matches('.');
    let labels: Vec<&str> = host.split('.').collect();
    if labels.len() < 2 || labels.iter().any(|label| label.is_empty()) || labels[labels.len() - 1].bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let shared = SHARED.iter().filter(|end| host == **end || host.strip_suffix(**end).is_some_and(|rest| rest.ends_with('.'))).max_by_key(|end| end.len());
    let ending = match shared {
        Some(end) => end.split('.').count(),
        // Under a country, a short second part is usually everyone's: com.au, co.uk, or.jp.
        None if labels.len() > 2 && labels[labels.len() - 1].len() == 2 && labels[labels.len() - 2].len() <= 4 && EVERYONE.contains(&labels[labels.len() - 2]) => 2,
        None => 1,
    };
    // Without a name before the ending it's nobody's.
    let at = labels.len().checked_sub(ending + 1)?;
    Some(&host[labels[..at].iter().map(|label| label.len() + 1).sum()..])
}

const EVERYONE: &[&str] = &["com", "co", "net", "org", "gov", "govt", "gob", "gouv", "edu", "ac", "or", "ne", "go", "id", "asn", "sch", "nhs", "ltd", "plc", "me", "info", "biz", "web", "gen", "nom", "mil"];

fn same_owner(saved: &str, there: &str) -> bool {
    saved == there && !saved.is_empty() || matches!((owner(saved), owner(there)), (Some(a), Some(b)) if a == b)
}

// ---------------------------------------------------------------- the way in from Java

static PHONE: Mutex<Option<Phone>> = Mutex::new(None);

mod java {
    use super::*;
    use jni::{JNIEnv, objects::{JByteArray, JClass, JString}, sys::{jboolean, jbyteArray, jint, jlong}};
    use std::panic::{AssertUnwindSafe, catch_unwind};

    /// Runs something, and turns whatever goes wrong into an exception on the other side.
    fn run<T>(env: &mut JNIEnv, nothing: T, work: impl FnOnce(&mut JNIEnv, &mut Phone) -> Result<T, String>) -> T {
        let done = catch_unwind(AssertUnwindSafe(|| {
            let mut phone = PHONE.lock().unwrap_or_else(|broken| broken.into_inner());
            work(env, phone.as_mut().ok_or("Stash hasn't started.")?)
        }));
        let why = match done {
            Ok(Ok(out)) => return out,
            Ok(Err(why)) => why,
            Err(_) => "Something went wrong in Stash.".into(),
        };
        let _ = env.throw_new("java/lang/IllegalStateException", why);
        nothing
    }

    fn bytes(env: &mut JNIEnv, from: &JByteArray) -> Result<Zeroizing<Vec<u8>>, String> {
        env.convert_byte_array(from).map(Zeroizing::new).map_err(|e| e.to_string())
    }

    fn words(env: &mut JNIEnv, from: &JByteArray) -> Result<Zeroizing<String>, String> {
        String::from_utf8(bytes(env, from)?.to_vec()).map(Zeroizing::new).map_err(|_| "That isn't text.".into())
    }

    fn give(env: &mut JNIEnv, bytes: &[u8]) -> Result<jbyteArray, String> {
        env.byte_array_from_slice(bytes).map(|out| out.into_raw()).map_err(|e| e.to_string())
    }

    const NONE: jbyteArray = std::ptr::null_mut();

    #[unsafe(no_mangle)]
    extern "system" fn Java_cc_taskbar_stash_Core_start(mut env: JNIEnv, _: JClass, folder: JString) {
        let Ok(folder) = env.get_string(&folder) else { return };
        let folder = PathBuf::from(String::from(folder));
        let mut phone = PHONE.lock().unwrap_or_else(|broken| broken.into_inner());
        if phone.as_ref().is_none_or(|phone| phone.folder != folder) {
            *phone = Some(Phone::new(&folder));
        }
    }

    #[unsafe(no_mangle)]
    extern "system" fn Java_cc_taskbar_stash_Core_call0(mut env: JNIEnv, _: JClass, what: JString, ask: JByteArray, clock: jlong) -> jbyteArray {
        run(&mut env, NONE, |env, phone| {
            let what: String = env.get_string(&what).map_err(|e| e.to_string())?.into();
            let ask = serde_json::from_slice(&bytes(env, &ask)?).map_err(|e| e.to_string())?;
            let answer = phone.call(&what, &ask, clock as u64)?;
            give(env, &Zeroizing::new(serde_json::to_vec(&answer).map_err(|e| e.to_string())?))
        })
    }

    #[unsafe(no_mangle)]
    extern "system" fn Java_cc_taskbar_stash_Core_create(mut env: JNIEnv, _: JClass, password: JByteArray, clock: jlong) {
        run(&mut env, (), |env, phone| phone.create(&words(env, &password)?, clock as u64 / 1000));
    }

    #[unsafe(no_mangle)]
    extern "system" fn Java_cc_taskbar_stash_Core_take(mut env: JNIEnv, _: JClass, copy: JByteArray, password: JByteArray, clock: jlong) {
        run(&mut env, (), |env, phone| {
            let copy = bytes(env, &copy)?;
            phone.take(&copy, &words(env, &password)?, clock as u64 / 1000)
        });
    }

    #[unsafe(no_mangle)]
    extern "system" fn Java_cc_taskbar_stash_Core_unlock(mut env: JNIEnv, _: JClass, password: JByteArray) -> jboolean {
        run(&mut env, 0, |env, phone| phone.unlock(&words(env, &password)?).map(jboolean::from))
    }

    /// When the copy that's in its place now was saved, in seconds, or 0 if the password opens none.
    #[unsafe(no_mangle)]
    extern "system" fn Java_cc_taskbar_stash_Core_rescue(mut env: JNIEnv, _: JClass, password: JByteArray, clock: jlong) -> jlong {
        run(&mut env, 0, |env, phone| Ok(phone.rescue(&words(env, &password)?, clock as u64)?.map_or(0, |saved| saved.max(1)) as jlong))
    }

    #[unsafe(no_mangle)]
    extern "system" fn Java_cc_taskbar_stash_Core_unlockKeys(mut env: JNIEnv, _: JClass, keys: JByteArray) -> jboolean {
        run(&mut env, 0, |env, phone| phone.unlock_keys(&bytes(env, &keys)?).map(jboolean::from))
    }

    #[unsafe(no_mangle)]
    extern "system" fn Java_cc_taskbar_stash_Core_keys(mut env: JNIEnv, _: JClass) -> jbyteArray {
        run(&mut env, NONE, |env, phone| give(env, &phone.keys()?))
    }

    #[unsafe(no_mangle)]
    extern "system" fn Java_cc_taskbar_stash_Core_change(mut env: JNIEnv, _: JClass, old: JByteArray, new: JByteArray, clock: jlong) -> jboolean {
        run(&mut env, 0, |env, phone| {
            let (old, new) = (words(env, &old)?, words(env, &new)?);
            phone.change_password(&old, &new, clock as u64 / 1000).map(jboolean::from)
        })
    }

    #[unsafe(no_mangle)]
    extern "system" fn Java_cc_taskbar_stash_Core_lock(mut env: JNIEnv, _: JClass) {
        run(&mut env, (), |_, phone| {
            phone.lock();
            Ok(())
        });
    }

    #[unsafe(no_mangle)]
    extern "system" fn Java_cc_taskbar_stash_Core_password(mut env: JNIEnv, _: JClass, key: JString) -> jbyteArray {
        run(&mut env, NONE, |env, phone| {
            let key: String = env.get_string(&key).map_err(|e| e.to_string())?.into();
            give(env, phone.password(&key)?.as_bytes())
        })
    }

    #[unsafe(no_mangle)]
    extern "system" fn Java_cc_taskbar_stash_Core_earlier(mut env: JNIEnv, _: JClass, key: JString, at: jint) -> jbyteArray {
        run(&mut env, NONE, |env, phone| {
            let key: String = env.get_string(&key).map_err(|e| e.to_string())?.into();
            give(env, phone.earlier(&key, at as usize)?.as_bytes())
        })
    }

    /// What's in a file, as JSON. See `Phone::read_file`.
    #[unsafe(no_mangle)]
    extern "system" fn Java_cc_taskbar_stash_Core_read0(mut env: JNIEnv, _: JClass, name: JString, file: JByteArray, password: JByteArray) -> jbyteArray {
        run(&mut env, NONE, |env, phone| {
            let name: String = env.get_string(&name).map_err(|e| e.to_string())?.into();
            let password = if password.as_raw().is_null() { None } else { Some(words(env, &password)?) };
            let answer = phone.read_file(&name, &bytes(env, &file)?, password.as_ref().map(|p| p.as_str()))?;
            give(env, &serde_json::to_vec(&answer).map_err(|e| e.to_string())?)
        })
    }

    #[unsafe(no_mangle)]
    extern "system" fn Java_cc_taskbar_stash_Core_backup(mut env: JNIEnv, _: JClass) -> jbyteArray {
        run(&mut env, NONE, |env, phone| give(env, &phone.backup()?))
    }

    /// The store as it lies there, also while it's locked. Nothing if that has to wait until it's open.
    #[unsafe(no_mangle)]
    extern "system" fn Java_cc_taskbar_stash_Core_sealed(mut env: JNIEnv, _: JClass) -> jbyteArray {
        run(&mut env, NONE, |env, phone| phone.sealed()?.map_or(Ok(NONE), |bytes| give(env, &bytes)))
    }

    #[unsafe(no_mangle)]
    extern "system" fn Java_cc_taskbar_stash_Core_logo(mut env: JNIEnv, _: JClass, key: JString, picture: JByteArray, clock: jlong) {
        run(&mut env, (), |env, phone| {
            let key: String = env.get_string(&key).map_err(|e| e.to_string())?.into();
            phone.add_logo(&key, &bytes(env, &picture)?, clock as u64 / 1000).map(|_| ())
        });
    }

    /// The same picture as it would look, `icons::SIZE` by `icons::SIZE`, as RGBA. Nothing is kept of it.
    #[unsafe(no_mangle)]
    extern "system" fn Java_cc_taskbar_stash_Core_drawn(mut env: JNIEnv, _: JClass, picture: JByteArray) -> jbyteArray {
        run(&mut env, NONE, |env, _| {
            let logo = own::Logo::make(&bytes(env, &picture)?, "")?;
            give(env, &logo.pixels().ok_or("That picture couldn't be opened.")?)
        })
    }

    #[unsafe(no_mangle)]
    extern "system" fn Java_cc_taskbar_stash_Core_link(mut env: JNIEnv, _: JClass, code: JString, password: JByteArray, name: JString, letter: JByteArray) -> jboolean {
        run(&mut env, 0, |env, phone| {
            let code = Zeroizing::new(String::from(env.get_string(&code).map_err(|e| e.to_string())?));
            let called = String::from(env.get_string(&name).map_err(|e| e.to_string())?);
            let (password, letter) = (words(env, &password)?, bytes(env, &letter)?);
            phone.link(&code, &password, &called, &letter).map(jboolean::from)
        })
    }

    /// The first byte says whether the store changed. After it comes the letter to write, if there is one.
    #[unsafe(no_mangle)]
    extern "system" fn Java_cc_taskbar_stash_Core_step(mut env: JNIEnv, _: JClass, letter: JByteArray, clock: jlong) -> jbyteArray {
        run(&mut env, NONE, |env, phone| {
            let there = if letter.as_raw().is_null() { None } else { Some(bytes(env, &letter)?) };
            let step = phone.step(there.as_deref().map(Vec::as_slice), clock as u64)?;
            give(env, &[&[u8::from(step.changed)], step.letter.as_deref().unwrap_or_default()].concat())
        })
    }

    /// An icon, `icons::SIZE` by `icons::SIZE`, as RGBA.
    #[unsafe(no_mangle)]
    extern "system" fn Java_cc_taskbar_stash_Core_icon(mut env: JNIEnv, _: JClass, icon: jint) -> jbyteArray {
        run(&mut env, NONE, |env, phone| {
            phone.shelve();
            match icons::pixels(icon as u16) {
                Some(pixels) => give(env, &pixels),
                None => Ok(NONE),
            }
        })
    }

    /// The texts of the QR codes in a picture from the camera, one on each line.
    #[unsafe(no_mangle)]
    extern "system" fn Java_cc_taskbar_stash_Core_qr(mut env: JNIEnv, _: JClass, grey: JByteArray, width: jint, height: jint) -> jbyteArray {
        run(&mut env, NONE, |env, _| {
            let grey = bytes(env, &grey)?.to_vec();
            let picture = image::GrayImage::from_raw(width as u32, height as u32, grey).ok_or("That isn't a picture.")?;
            give(env, Zeroizing::new(qr::read(&picture).join("\n")).as_bytes())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_same_owner_fits() {
        for (saved, there) in [("github.com", "github.com"), ("accounts.google.com", "mail.google.com"), ("nab.com.au", "ib.nab.com.au"), ("bbc.co.uk", "id.bbc.co.uk"), ("192.168.1.1", "192.168.1.1"), ("sam.github.io", "sam.github.io")] {
            assert!(same_owner(saved, there), "{saved} {there}");
        }
        for (saved, there) in [
            ("github.com", "github.com.evil.example"), ("github.com", "evilgithub.com"), ("nab.com.au", "anz.com.au"), ("com.au", "nab.com.au"), ("sam.github.io", "eve.github.io"),
            ("github.io", "eve.github.io"), ("github.com", "github.co"), ("192.168.1.1", "192.168.1.2"), ("10.0.1.1", "10.9.1.1"), ("", ""), ("localhost", "router"), ("bbc.co.uk", "evil.co.uk"), ("eve.pages.dev", "sam.pages.dev"),
            ("sam.streamlit.app", "eve.streamlit.app"), ("sam.blogspot.com.au", "eve.blogspot.com.au"), ("sam.up.railway.app", "eve.up.railway.app"),
        ] {
            assert!(!same_owner(saved, there), "{saved} {there}");
        }
    }
}
