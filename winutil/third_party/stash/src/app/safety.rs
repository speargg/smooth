//! The app itself without its window: random use, checked against a plain copy of what should be there after every step.
//! `STASH_STEPS=5000 STASH_SEED=7 cargo test --release --bin stash` for a longer run; the steps are printed if one goes wrong.

use super::*;
use sha2::{Digest, Sha256};
use std::{cell::Cell, collections::BTreeMap, fs};
use vault::{Spare, Which};

thread_local!(static CLOCK: Cell<u64> = const { Cell::new(1_798_250_000) });

/// The tests have a clock of their own.
pub fn now() -> Duration {
    Duration::from_secs(CLOCK.get())
}

const DAY: u64 = 86_400;

fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("stash-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    folder
}

fn start(folder: &Path) -> App {
    App::start(&egui::Context::default(), Window, folder.join("Stash"), false)
}

fn set_up(folder: &Path, password: &str) -> App {
    let mut app = start(folder);
    assert!(matches!(app.page, Page::Setup) && !app.spares);
    (*app.first, *app.second) = (password.into(), password.into());
    let lock = app.new_lock().unwrap();
    app.unlocked(Contents::default(), Some(Passwords::default()), lock);
    app.save().unwrap();
    app.go(Page::List);
    app
}

fn unlock(app: &mut App, password: &str) -> bool {
    *app.first = password.into();
    app.unlock()
}

fn change(app: &mut App, from: &str, to: &str) -> bool {
    (*app.third, *app.first, *app.second) = (from.into(), to.into(), to.into());
    app.go_on_changing()
}

impl App {
    fn go_on_changing(&mut self) -> bool {
        self.page = Page::ChangePassword;
        self.change_password();
        !matches!(self.page, Page::ChangePassword)
    }

    fn add_login(&mut self, title: &str, user: &str, password: &str, groups: &[usize]) {
        self.new_entry();
        let Page::Entry(mut draft) = std::mem::replace(&mut self.page, Page::List) else { panic!() };
        draft.fill(title, user, password, groups);
        self.save_entry(&mut draft);
    }

    fn use_copy(&mut self, spare: &Spare, password: &str) {
        let bytes = fs::read(&spare.path).unwrap();
        let (contents, passwords, lock) = vault::open(&bytes, password).unwrap_or_else(|why| panic!("{spare:?}: {why}"));
        self.go_back_to(&bytes, contents, passwords, lock);
    }

    /// Any change at all.
    fn touch(&mut self, what: &str) -> bool {
        self.edit(|contents, _| {
            contents.uses.insert(what.into(), 1);
        })
    }

    fn warned(&self) -> bool {
        self.note.as_ref().is_some_and(Note::lasting)
    }
}

/// What someone would write down on paper.
#[derive(Clone, Default, Debug, PartialEq)]
struct Paper {
    /// Id, title, user, password, earlier passwords.
    logins: Vec<(String, String, String, String, Vec<String>)>,
    gone: Vec<(String, String, String, String, Vec<String>)>,
    /// Name and key.
    codes: Vec<(String, String)>,
    gone_codes: Vec<(String, String)>,
    groups: Vec<(String, BTreeSet<String>)>,
    links: BTreeMap<String, Option<String>>,
    uses: BTreeMap<String, u32>,
}

fn paper(contents: &Contents, passwords: &Passwords) -> Paper {
    let login = |l: &Login| (l.id.clone(), l.title.clone(), l.username.clone(), l.password.to_string(), l.earlier.iter().map(|e| e.password.to_string()).collect());
    let code = |a: &Account| (a.title().to_owned(), a.to_uri().to_string());
    Paper {
        logins: passwords.logins.iter().map(login).collect(),
        gone: passwords.removed.iter().map(login).collect(),
        codes: contents.accounts.iter().map(code).collect(),
        gone_codes: contents.removed.iter().map(code).collect(),
        groups: contents.groups.iter().map(|g| (g.name.clone(), g.members.clone())).collect(),
        links: contents.links.clone(),
        uses: contents.uses.clone(),
    }
}

/// The run so far, printed when something is wrong.
struct Diary(Vec<String>);

impl Drop for Diary {
    fn drop(&mut self) {
        if std::thread::panicking() {
            let from = self.0.len().saturating_sub(40);
            eprintln!("The last steps:\n{}", self.0[from..].join("\n"));
        }
    }
}

struct Run {
    folder: PathBuf,
    app: App,
    paper: Paper,
    password: String,
    random: u64,
    /// Every file that was ever good, by its hash: what's in it and how it opens.
    good: HashMap<Vec<u8>, (Paper, String)>,
    /// Days by which there was a daily copy.
    days: BTreeSet<String>,
    /// Files of someone else's that were in the way, which must still be somewhere.
    strange: Vec<Vec<u8>>,
}

impl Run {
    fn random(&mut self, below: usize) -> usize {
        self.random ^= self.random << 13;
        self.random ^= self.random >> 7;
        self.random ^= self.random << 17;
        (self.random % below.max(1) as u64) as usize
    }

    fn word(&mut self) -> String {
        const WORDS: [&str; 12] = ["GitHub", "Netflix", "Bank", "été", "日本", "a \"b\", c", "x\ny", "🔑", "Work mail", "Router", "'); --", "ñandú"];
        format!("{} {}", WORDS[self.random(WORDS.len())], self.random(40))
    }

    fn file(&self) -> PathBuf {
        self.app.vault_path()
    }

    fn spares(&self) -> Vec<Spare> {
        vault::spares(&self.app.folder)
    }

    fn restart(&mut self) {
        self.app = start(&self.folder);
        assert_eq!(self.app.lock.is_some(), self.app.remember, "after starting");
    }

    /// Whatever state it's in, opens everything.
    fn open(&mut self) {
        if self.app.passwords.is_none() {
            assert!(unlock(&mut self.app, &self.password.clone()), "{}", self.app.problem);
            self.app.go(Page::List);
        }
    }

    fn check(&mut self) {
        let app = &self.app;
        let Some(lock) = &app.lock else { return };
        let empty = Passwords::default();
        let mut here = paper(&app.contents, app.passwords.as_ref().unwrap_or(&empty));
        if app.passwords.is_none() {
            (here.logins, here.gone) = (self.paper.logins.clone(), self.paper.gone.clone());
        }
        assert_eq!(here, self.paper);
        assert_eq!(app.contents.logins, self.paper.logins.len());
        // And the same on disk, where only the codes can be looked at without the wait for a password.
        let bytes = fs::read(self.file()).unwrap();
        let (disk, _) = vault::open_codes(&bytes, lock.codes_key().clone()).unwrap_or_else(|why| panic!("on disk: {why}"));
        assert_eq!(paper(&disk, &empty), Paper { logins: vec![], gone: vec![], ..self.paper.clone() });
        assert!(!self.file().with_file_name("vault.dat.tmp").is_file());
        self.good.insert(Sha256::digest(&bytes).to_vec(), (self.paper.clone(), self.password.clone()));

        let spares = self.spares();
        let today = vault::date(clock());
        for spare in &spares {
            let bytes = fs::read(&spare.path).unwrap();
            match spare.kind {
                Which::Daily => {
                    assert!(self.good.contains_key(&Sha256::digest(&bytes).to_vec()), "{spare:?} was never good");
                    self.days.insert(spare.day.clone());
                }
                Which::Latest => assert_eq!(bytes, fs::read(self.file()).unwrap(), "the copy of the last save"),
                Which::Aside => {}
            }
        }
        for day in self.days.iter().rev().filter(|day| **day <= today).take(10) {
            assert!(spares.iter().any(|s| s.day == *day && s.kind == Which::Daily), "the copy from {day} is gone, and it's {today}");
        }
        // Older ones may go, or stay for being the first or last of a month.
        if let Some(oldest) = self.days.iter().rev().filter(|day| **day <= today).nth(9).cloned() {
            self.days.retain(|day| *day >= oldest);
        }
        // One with every password there has been, and not without end.
        let still: Vec<Vec<u8>> = spares.iter().map(|s| Sha256::digest(fs::read(&s.path).unwrap()).to_vec()).collect();
        for password in self.good.values().map(|(_, password)| password).collect::<BTreeSet<_>>() {
            assert!(still.iter().any(|hash| self.good.get(hash).is_some_and(|(_, p)| p == password)), "nothing opens with {password} any more");
        }
        assert!(self.strange.iter().rev().take(1).all(|hash| still.contains(hash)), "something that was in the way is gone");
    }

    fn step(&mut self) -> String {
        let open = self.app.passwords.is_some();
        let unlocked = self.app.lock.is_some();
        let pick = self.random(100);
        match pick {
            0..=13 if open => {
                let (title, user, password) = (self.word(), self.word(), self.word());
                let groups: Vec<usize> = (0..self.paper.groups.len()).filter(|_| self.random(3) == 0).collect();
                // Boxes for one line don't take a second one, and trim what's around it.
                let (title, user) = (title.replace('\n', " "), user.replace('\n', " "));
                self.app.add_login(&title, &user, &password, &groups);
                let id = self.app.logins().last().unwrap().id.clone();
                for g in groups {
                    self.paper.groups[g].1.insert(id.clone());
                }
                self.paper.logins.push((id, title.clone(), user, password, Vec::new()));
                format!("add {title}")
            }
            14..=20 if open && !self.paper.logins.is_empty() => {
                let (at, new) = (self.random(self.paper.logins.len()), self.word());
                let row = self.app.rows.iter().find(|r| r.login == Some(at)).unwrap().clone();
                self.app.edit_row(&row);
                let Page::Entry(mut draft) = std::mem::replace(&mut self.app.page, Page::List) else { panic!() };
                let (title, user) = (self.paper.logins[at].1.clone(), self.paper.logins[at].2.clone());
                let groups: Vec<usize> = (0..self.paper.groups.len()).filter(|g| self.app.contents.groups[*g].has(&row)).collect();
                draft.fill(&title, &user, &new, &groups);
                self.app.save_entry(&mut draft);
                for g in groups {
                    self.paper.groups[g].1.extend(row.ids.iter().cloned());
                }
                let login = &mut self.paper.logins[at];
                if login.3 != new {
                    login.4.insert(0, std::mem::replace(&mut login.3, new));
                    login.4.truncate(5);
                }
                format!("change {title}")
            }
            21..=25 if open && !self.paper.logins.is_empty() => {
                let at = self.random(self.paper.logins.len());
                let gone = self.paper.logins.remove(at);
                self.app.remove_login(&gone.0);
                let title = gone.1.clone();
                self.paper.gone.insert(0, gone);
                self.paper.gone.truncate(50);
                format!("remove {title}")
            }
            26..=28 if open && !self.paper.gone.is_empty() => {
                let at = self.random(self.paper.gone.len());
                self.app.bring_back(Gone::Login(at));
                let back = self.paper.gone.remove(at);
                self.paper.logins.push(back);
                "bring a password back".into()
            }
            29 if unlocked => {
                assert!(self.app.empty_bin());
                self.paper.gone_codes.clear();
                if open {
                    self.paper.gone.clear();
                }
                "empty the bin".into()
            }
            30..=35 if unlocked => {
                let name = self.word();
                let key: String = (0..16 + self.random(16)).map(|_| b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567"[self.random(32)] as char).collect();
                let mut account = Account::from_key(&name.replace('\n', " "), "sam", &key).unwrap();
                if self.random(3) == 0 {
                    account.kind = Kind::Counter { next: 4 };
                }
                self.paper.codes.push((account.title().into(), account.to_uri().to_string()));
                assert!(self.app.add(vec![account], None, Vec::new()));
                format!("add the code {name}")
            }
            36..=38 if unlocked && !self.paper.codes.is_empty() => {
                let at = self.random(self.paper.codes.len());
                self.app.remove_code(at);
                let gone = self.paper.codes.remove(at);
                self.paper.gone_codes.insert(0, gone);
                self.paper.gone_codes.truncate(50);
                "remove a code".into()
            }
            39..=40 if unlocked && !self.paper.gone_codes.is_empty() => {
                let at = self.random(self.paper.gone_codes.len());
                self.app.bring_back(Gone::Code(at));
                let back = self.paper.gone_codes.remove(at);
                // An import may have brought the same key in since, and one key is only ever here once.
                let key = |uri: &str| uri.split(['?', '&']).find(|part| part.starts_with("secret=")).map(str::to_owned);
                match self.paper.codes.iter().position(|code| key(&code.1) == key(&back.1)) {
                    Some(at) => self.paper.codes[at].1 = self.app.contents.accounts[at].to_uri().to_string(),
                    None => self.paper.codes.push(back),
                }
                "bring a code back".into()
            }
            41..=43 if unlocked => {
                if self.paper.groups.len() < 6 {
                    let name = format!("Group {}", self.random(1000));
                    let ids: Vec<String> = self.app.rows.iter().flat_map(|r| r.ids.clone()).collect();
                    let members: BTreeSet<String> = ids.into_iter().filter(|_| self.random(4) == 0).collect();
                    let group = Group { name: name.clone(), colour: 1, members: members.clone() };
                    assert!(self.app.change_groups(|groups| groups.push(group)));
                    self.paper.groups.push((name, members));
                } else {
                    let at = self.random(6);
                    assert!(self.app.change_groups(|groups| drop(groups.remove(at))));
                    self.paper.groups.remove(at);
                }
                "groups".into()
            }
            44..=46 if open && !self.paper.codes.is_empty() && !self.paper.logins.is_empty() => {
                let (a, l) = (self.random(self.paper.codes.len()), self.random(self.paper.logins.len()));
                let code = self.app.contents.accounts[a].id();
                let login = (self.random(4) > 0).then(|| self.paper.logins[l].0.clone());
                assert!(self.app.link(code.clone(), login.clone()));
                if login.is_some() {
                    self.paper.links.retain(|_, l| *l != login);
                }
                self.paper.links.insert(code, login);
                "join a code".into()
            }
            47..=58 if unlocked && !self.app.rows.is_empty() => {
                let at = self.random(self.app.rows.len());
                let row = self.app.rows[at].clone();
                let code = row.login.is_none() || (row.code.is_some() && self.random(2) == 0);
                if code {
                    self.app.copy_code(&row);
                    let at = row.code.unwrap();
                    self.paper.codes[at].1 = self.app.contents.accounts[at].to_uri().to_string();
                } else {
                    self.app.copy_password(&row);
                }
                row.ids.iter().for_each(|id| *self.paper.uses.entry(id.clone()).or_default() += 1);
                self.app.rebuild();
                format!("copy {}", row.name)
            }
            59..=62 if unlocked => {
                self.app.lock_up(!self.app.remember);
                "lock".into()
            }
            63..=65 => {
                self.restart();
                "restart".into()
            }
            66..=69 if !open => {
                assert!(!unlock(&mut self.app, "not the password") && self.app.passwords.is_none());
                "a wrong password".into()
            }
            70..=74 => {
                self.open();
                "unlock".into()
            }
            75 | 76 if unlocked => {
                let (old, new) = (self.password.clone(), format!("password {}", self.random(1_000_000)));
                assert!(!change(&mut self.app, "not the password", &new));
                assert!(change(&mut self.app, &old, &new), "{}", self.app.problem);
                self.password = new.clone();
                format!("change the master password to {new}")
            }
            77 | 78 if unlocked => {
                self.app.remember = !self.app.remember;
                self.app.set_remembered(self.app.remember).unwrap();
                format!("remember: {}", self.app.remember)
            }
            79 | 80 if open => {
                let path = self.folder.join("a.vault");
                self.app.write_backup(&path).unwrap();
                let password = self.password.clone();
                // Bringing back what's already here changes nothing, however often.
                for _ in 0..2 {
                    self.app.import_now(&path, &password).unwrap();
                }
                self.good.insert(Sha256::digest(fs::read(&path).unwrap()).to_vec(), (self.paper.clone(), password.clone()));
                fs::write(self.folder.join("password"), password).unwrap();
                "save a backup and import it twice".into()
            }
            81 if open && self.folder.join("a.vault").exists() => {
                // An older one: everything in it is here afterwards, and nothing that was here has gone.
                let (path, password) = (self.folder.join("a.vault"), fs::read_to_string(self.folder.join("password")).unwrap());
                let (then, _) = self.good[&Sha256::digest(fs::read(&path).unwrap()).to_vec()].clone();
                self.app.import_now(&path, &password).unwrap();
                let after = paper(&self.app.contents, self.app.passwords.as_ref().unwrap());
                assert!(self.paper.logins.iter().all(|l| after.logins.contains(l)), "an import changed something");
                assert!(self.paper.codes.iter().all(|c| after.codes.iter().any(|d| d.0 == c.0)) && self.paper.gone == after.gone);
                assert!(then.logins.iter().all(|l| after.logins.iter().any(|m| (&m.2, &m.3) == (&l.2, &l.3) || m.0 == l.0 || (&m.1, &m.2) == (&l.1, &l.2))), "an import left something out");
                self.app.import_now(&path, &password).unwrap();
                assert!(after == paper(&self.app.contents, self.app.passwords.as_ref().unwrap()), "importing twice isn't the same as once");
                self.paper = after;
                "import an older backup".into()
            }
            82..=87 => {
                CLOCK.set(CLOCK.get() + DAY * (1 + self.random(3) as u64) + self.random(5000) as u64);
                "a day or more later".into()
            }
            88 => {
                // The clock is wrong for a while, by up to thirty years either way.
                let right = CLOCK.get();
                let off = self.random(11_000) as u64 * DAY;
                CLOCK.set(if self.random(2) == 0 { right + off } else { right.saturating_sub(off) });
                for _ in 0..1 + self.random(8) {
                    if self.app.lock.is_some() {
                        assert!(self.app.touch("x"));
                        self.paper.uses.insert("x".into(), 1);
                        self.check();
                    }
                    CLOCK.set(CLOCK.get() + DAY);
                }
                CLOCK.set(right + DAY);
                // Copies made on days that hadn't come yet can push out some of the last ten, but never the newest.
                let today = vault::date(clock());
                let newest = self.days.iter().rev().find(|day| **day <= today).cloned();
                self.days.retain(|day| *day > today || Some(day) == newest.as_ref());
                "a wrong clock".into()
            }
            89 if unlocked => {
                // Nothing can be written, so nothing changes, on screen either.
                let block = self.file().with_file_name("vault.dat.tmp");
                fs::create_dir_all(block.join("x")).unwrap();
                let word = self.word();
                assert!(!self.app.edit(|contents, open| {
                    contents.accounts.clear();
                    contents.uses.insert(word, 9);
                    open.into_iter().for_each(|open| open.logins.clear());
                }));
                let password = self.password.clone();
                assert!(!change(&mut self.app, &password, "never saved"));
                self.app.go(Page::List);
                fs::remove_dir_all(block).unwrap();
                self.app.rebuild();
                "a full disk".into()
            }
            90..=92 if !self.spares().is_empty() => {
                // Something happens to the file while this isn't running.
                self.app.lock_up(true);
                self.app.set_remembered(false).unwrap();
                let bytes = fs::read(self.file()).unwrap();
                let what = match self.random(4) {
                    0 => Vec::new(),
                    1 => vec![0; bytes.len()],
                    2 => bytes[..bytes.len() / 2].to_vec(),
                    _ => {
                        let mut bad = bytes.clone();
                        bad[50] ^= 4;
                        bad
                    }
                };
                let missing = self.random(4) == 0;
                if missing { fs::remove_file(self.file()).unwrap() } else { fs::write(self.file(), &what).unwrap() }
                self.app = start(&self.folder);
                assert!(self.app.lock.is_none() && matches!(self.app.page, Page::Setup) == missing);
                let password = self.password.clone();
                assert!(missing || !unlock(&mut self.app, &password));
                assert!(self.app.spares, "no way back is offered");
                let latest = self.spares()[0].clone();
                assert_eq!(latest.kind, Which::Latest);
                self.app.use_copy(&latest, &password);
                assert!(!self.app.spares && !self.app.warned());
                if !missing {
                    self.strange.push(Sha256::digest(&what).to_vec());
                }
                format!("the file is {}", if missing { "gone" } else { "damaged" })
            }
            93 | 94 if unlocked => {
                // Something else writes over it, or deletes it, while this is open.
                let theirs = self.word().into_bytes();
                if self.random(2) == 0 { fs::write(self.file(), &theirs).unwrap() } else { fs::remove_file(self.file()).unwrap() }
                let there = self.file().exists();
                self.app.note = None;
                assert!(self.app.touch("y"));
                assert_eq!(self.app.warned(), there);
                self.paper.uses.insert("y".into(), 1);
                self.app.note = None;
                if there {
                    self.strange.push(Sha256::digest(&theirs).to_vec());
                }
                "something else wrote to the file".into()
            }
            95 | 96 if open => {
                // An older file takes its place. That's said, and the newer one can be had back.
                let old: Vec<Spare> = self.spares().into_iter().filter(|s| s.kind == Which::Daily).collect();
                let Some(old) = old.get(self.random(old.len())) else { return "nothing".into() };
                let bytes = fs::read(&old.path).unwrap();
                let (then, password) = self.good[&Sha256::digest(&bytes).to_vec()].clone();
                if password != self.password {
                    return "nothing".into();
                }
                self.app.set_remembered(false).unwrap();
                fs::write(self.file(), &bytes).unwrap();
                self.app = start(&self.folder);
                self.open();
                assert!(self.app.warned(), "an older file wasn't noticed");
                assert_eq!(paper(&self.app.contents, self.app.passwords.as_ref().unwrap()), then);
                self.app.note = None;
                let newest = if self.random(2) == 0 {
                    // Also after carrying on with the older one.
                    assert!(self.app.touch("z"));
                    self.spares().into_iter().filter(|s| s.kind == Which::Aside).find(|s| self.good.get(&Sha256::digest(fs::read(&s.path).unwrap()).to_vec()).is_some_and(|(p, _)| *p == self.paper)).expect("the newer one is gone")
                } else {
                    self.spares()[0].clone()
                };
                self.app.use_copy(&newest, &password);
                "an older file".into()
            }
            97 if open => {
                // Going back on purpose, to whatever day.
                let all = self.spares();
                let spare = all[self.random(all.len())].clone();
                let hash = Sha256::digest(fs::read(&spare.path).unwrap()).to_vec();
                let Some((then, password)) = self.good.get(&hash).cloned() else { return "nothing".into() };
                self.app.use_copy(&spare, &password);
                (self.paper, self.password) = (then, password);
                format!("back to {spare:?}")
            }
            _ => "nothing".into(),
        }
    }
}

/// The last copy was made while the clock was years ahead.
#[test]
fn a_wrong_clock_doesnt_stop_the_copies_elsewhere() {
    let folder = folder("ahead");
    let mut app = set_up(&folder, "a password");
    let other = folder.join("other");
    fs::create_dir_all(&other).unwrap();
    (app.settings.second, app.settings.second_done) = (Some(other.clone()), now().as_secs() + 3000 * DAY);
    app.copy_aside();
    assert!(app.aside.is_some());
    app.aside.as_ref().unwrap().recv().unwrap().unwrap();
    assert_eq!(fs::read_dir(&other).unwrap().count(), 1);
    // One from a moment ago still counts.
    (app.aside, app.settings.second_done) = (None, now().as_secs() - 60);
    app.copy_aside();
    assert!(app.aside.is_none());
    fs::remove_dir_all(&folder).unwrap();
}

/// The file is gone at the moment this locks, as with a stick that's pulled out or a program that swaps it.
#[test]
fn locking_without_the_file() {
    let folder = folder("pulled-out");
    let mut app = set_up(&folder, "a password");
    app.set_remembered(false).unwrap();
    app.remember = false;
    let away = folder.join("away");
    fs::rename(app.vault_path(), &away).unwrap();
    app.lock_up(true);
    assert!(matches!(app.page, Page::Setup) && app.spares, "it doesn't say that there are copies");
    // It's back, so it's the password that's asked for and not a new one.
    fs::rename(&away, app.vault_path()).unwrap();
    let (tell, events) = mpsc::channel();
    app.events = events;
    tell.send(Event::Opened).unwrap();
    app.take_events();
    assert!(matches!(app.page, Page::Locked));
    assert!(unlock(&mut app, "a password"));
    fs::remove_dir_all(&folder).unwrap();
}

/// A copy that was only looked at is open too.
#[test]
fn closing_locks_a_copy_as_well() {
    let folder = folder("looked-at");
    let mut app = set_up(&folder, "a password");
    app.settings.lock_closed = true;
    app.lock_up(true);
    let spare = vault::spares(&folder.join("Stash")).remove(0);
    let bytes = fs::read(&spare.path).unwrap();
    let opened = Box::new(vault::open(&bytes, "a password").ok().unwrap());
    app.go(Page::Recover(Box::new(recover::Step::Ready { what: "a copy".into(), bytes, opened })));
    app.leave();
    assert!(matches!(app.page, Page::Locked));
    fs::remove_dir_all(&folder).unwrap();
}

/// The clock was years ahead for a while, and what was saved then is let go of for a copy from before.
#[test]
fn an_older_file_is_noticed_after_going_back() {
    let folder = folder("counted");
    let mut app = set_up(&folder, "a password");
    app.set_remembered(false).unwrap();
    assert!(app.touch("before"));
    let before = vault::spares(&app.folder).remove(0);
    let copy = folder.join("before.dat");
    fs::copy(&before.path, &copy).unwrap();
    CLOCK.set(CLOCK.get() + 3000 * DAY);
    assert!(app.touch("ahead"));
    let ahead = fs::read(app.vault_path()).unwrap();
    CLOCK.set(CLOCK.get() - 2999 * DAY);
    app.use_copy(&Spare { path: copy, ..before }, "a password");
    assert!(app.touch("after"));
    fs::write(app.vault_path(), ahead).unwrap();
    app = start(&folder);
    assert!(unlock(&mut app, "a password") && app.warned());
    fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn random_use() {
    let number = |name: &str| std::env::var(name).ok().and_then(|v| v.parse::<u64>().ok());
    let (steps, seed) = (number("STASH_STEPS").unwrap_or(250), number("STASH_SEED").unwrap_or(1));
    let folder = folder(&format!("random-{seed}"));
    let app = set_up(&folder, "the first password");
    let mut run = Run {
        folder: folder.clone(),
        app,
        paper: Paper::default(),
        password: "the first password".into(),
        random: seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1,
        good: HashMap::new(),
        days: BTreeSet::new(),
        strange: Vec::new(),
    };
    let mut diary = Diary(vec![format!("seed {seed}")]);
    run.check();
    for at in 0..steps {
        diary.0.push(format!("{at} begins, locked: {}, passwords open: {}", run.app.lock.is_none(), run.app.passwords.is_some()));
        let what = run.step();
        diary.0.push(format!("{at} {what}"));
        // The lists that are kept from one frame to the next are the ones that would be made now.
        let lists = |app: &App| [app.hits(false), app.hits(true), app.listed(false), app.listed(true)];
        let kept = lists(&run.app);
        run.app.looked.take();
        assert!(kept == lists(&run.app), "an old list is still there");
        CLOCK.set(CLOCK.get() + 1);
        run.check();
    }
    if number("STASH_STEPS").is_some() {
        let mut tally: BTreeMap<String, usize> = BTreeMap::new();
        for line in diary.0.iter().filter(|line| !line.contains(" begins, ")) {
            *tally.entry(line.split(' ').skip(1).take(3).collect::<Vec<_>>().join(" ").chars().take(14).collect()).or_default() += 1;
        }
        println!("{tally:?}\n{} passwords, {} codes, {} copies", run.paper.logins.len(), run.paper.codes.len(), run.spares().len());
    }
    // Everything, as someone finds it the next morning.
    let password = run.password.clone();
    run.app = start(&folder);
    assert!(unlock(&mut run.app, &password));
    run.check();
    assert!(run.spares().len() < 80, "{} copies", run.spares().len());
    fs::remove_dir_all(&folder).unwrap();
}

/// Another program has the settings open while this starts: they aren't taken for none, and nothing is saved over them.
#[cfg(windows)]
#[test]
fn settings_that_cant_be_read_for_now() {
    use std::os::windows::fs::OpenOptionsExt;
    let folder = folder("settings-held");
    let mut app = set_up(&folder, "a password");
    (app.settings.lock_after, app.settings.unseen) = (3, false);
    app.save_settings();
    let path = app.folder.join(SETTINGS);
    let before = fs::read(&path).unwrap();
    // Nobody else can read it, but it can be replaced.
    let held = fs::OpenOptions::new().read(true).share_mode(4).open(&path).unwrap();
    let mut app = start(&folder);
    assert!(app.unread && app.settings.unseen);
    app.settings.lock_after = 30;
    app.save_settings();
    drop(held);
    app.save_settings();
    assert!(fs::read(&path).unwrap() == before);
    let (tell, events) = mpsc::channel();
    app.events = events;
    tell.send(Event::Tick).unwrap();
    app.take_events();
    assert_eq!((app.unread, app.settings.lock_after, app.settings.unseen), (false, 3, false));
    app.settings.lock_after = 4;
    app.save_settings();
    assert_eq!(start(&folder).settings.lock_after, 4);
    // One that makes no sense is kept, and it's said.
    fs::write(&path, b"{\"lock_after\": 5").unwrap();
    let mut app = start(&folder);
    assert!(app.settings.lock_after == 15 && app.warned());
    app.save_settings();
    assert_eq!(fs::read(app.folder.join("settings damaged.json")).unwrap(), b"{\"lock_after\": 5");
    fs::remove_dir_all(&folder).unwrap();
}
