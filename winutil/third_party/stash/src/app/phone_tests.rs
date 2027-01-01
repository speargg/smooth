//! This PC and a made-up phone, with one file in a folder between them.

use super::{phone::{APART, BOOK, LETTER, Step}, tests::{Screen, made_up}, *};
use stash::step::{Notebook, Trouble};
use std::fs;

/// The master password every `Screen` has.
const MASTER: &str = "correct horse";

/// Stash on a phone, as far as this goes.
struct Pretend {
    contents: Contents,
    open: Passwords,
    book: Notebook,
}

impl Pretend {
    fn scan(code: &str, password: &str) -> Self {
        let mut book = Notebook::linked(code, password).unwrap();
        book.settle("phone", "Pixel 8", "phone", 0).unwrap();
        Self { contents: Contents::default(), open: Passwords::default(), book }
    }

    fn look(&mut self, file: &Path) -> Result<bool, Trouble> {
        let step = self.book.step(Some(&fs::read(file).unwrap()), &mut self.contents, &mut self.open, now().as_millis() as u64)?;
        if let Some(letter) = step.letter {
            fs::write(file, letter).unwrap();
        }
        Ok(step.changed)
    }

    fn login(&mut self, title: &str) -> &mut Login {
        self.open.logins.iter_mut().find(|login| login.title == title).unwrap()
    }
}

fn drive(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("stash-drive-{name}-{}", std::process::id())).join("My Drive");
    let _ = fs::remove_dir_all(folder.parent().unwrap());
    fs::create_dir_all(&folder).unwrap();
    folder
}

/// Until nothing's on its way any more.
fn rest(s: &mut Screen) {
    for _ in 0..200 {
        s.wait(2);
        if !s.app.phone_busy() {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("it goes on and on");
}

fn look(s: &mut Screen) {
    s.app.tell_phone();
    rest(s);
}

fn show_code(s: &mut Screen, password: &str) {
    s.settings(Section::Phone);
    if s.sees("Show the code again") || s.sees("Link another phone") {
        s.click(if s.sees("Link another phone") { "Link another phone" } else { "Show the code again" });
    }
    s.click_box();
    s.write(password);
    s.keys(&[Key::Enter]);
    rest(s);
}

fn linked(name: &str) -> (Screen, Pretend, PathBuf) {
    let folder = drive(name);
    let mut s = made_up();
    s.app.phone_folder(folder.clone());
    show_code(&mut s, MASTER);
    assert!(matches!(s.app.page, Page::Phone(Step::Code { .. })), "{}", s.app.problem);
    let file = folder.join(LETTER);
    let mut phone = Pretend::scan(&s.app.phone_code(), MASTER);
    assert!(phone.look(&file).unwrap());
    look(&mut s);
    (s, phone, file)
}

#[test]
fn nothing_happens_until_a_phone_is_linked() {
    let mut s = made_up();
    s.app.edit(|contents, _| {
        contents.uses.insert("x".into(), 1);
    });
    s.wait(5);
    assert!(!s.app.phone_busy() && !s.app.folder.join(BOOK).exists() && s.app.settings.phone.is_none());
    s.settings(Section::Phone);
    assert!(s.sees("Stash on your phone too"));
    // Without a folder there's nothing to type a password for.
    assert!(!s.sees("Show the code for your phone"));
}

#[test]
fn linked_and_both_ways() {
    let (mut s, mut phone, file) = linked("both");
    // Once the phone has said hello the code goes away by itself.
    assert!(matches!(s.app.page, Page::Settings) && s.sees("In step with your phone") && s.sees("Pixel 8"));
    assert_eq!(phone.open.logins.len(), s.app.logins().len());

    phone.login("Netflix").set_password(Zeroizing::new("from the phone".into()), now().as_secs());
    phone.open.logins.push(Login { id: "new".into(), title: "Added there".into(), username: "alex".into(), password: Zeroizing::new("x".into()), ..Default::default() });
    phone.look(&file).unwrap();
    look(&mut s);
    let here = |s: &Screen, title: &str| s.app.logins().iter().find(|login| login.title == title).cloned().unwrap();
    assert_eq!(here(&s, "Netflix").password.as_str(), "from the phone");
    assert!(here(&s, "Netflix").earlier.iter().any(|one| one.password.as_str() == "Sunflower2019"));
    assert!(s.app.rows.iter().any(|row| row.name == "Added there"));
    // It's in the store on the disk too.
    let (_, passwords, _) = vault::open(&fs::read(s.app.vault_path()).unwrap(), MASTER).unwrap();
    assert!(passwords.logins.iter().any(|login| login.title == "Added there"));

    // A change here goes along by itself, with the save.
    assert!(s.app.edit(|_, open| open.unwrap().logins.iter_mut().find(|login| login.title == "Spotify").unwrap().set_password(Zeroizing::new("from the PC".into()), now().as_secs())));
    rest(&mut s);
    assert!(phone.look(&file).unwrap());
    assert_eq!(phone.login("Spotify").password.as_str(), "from the PC");
    // And then it's quiet: the file isn't written again and again.
    look(&mut s);
    let before = fs::read(&file).unwrap();
    for _ in 0..3 {
        look(&mut s);
        phone.look(&file).unwrap();
    }
    assert_eq!(fs::read(&file).unwrap(), before);
}

#[test]
fn both_at_once_loses_nothing_and_says_so() {
    let (mut s, mut phone, file) = linked("clash");
    phone.login("Netflix").set_password(Zeroizing::new("there".into()), now().as_secs() + 60);
    // The PC writes first, and the phone hasn't looked yet.
    s.app.edit(|_, open| open.unwrap().logins.iter_mut().find(|login| login.title == "Netflix").unwrap().set_password(Zeroizing::new("here".into()), now().as_secs()));
    rest(&mut s);
    phone.look(&file).unwrap();
    look(&mut s);
    let netflix = s.app.logins().iter().find(|login| login.title == "Netflix").unwrap();
    let mut all: Vec<&str> = netflix.earlier.iter().map(|one| one.password.as_str()).chain([netflix.password.as_str()]).collect();
    all.sort_unstable();
    assert!(all.contains(&"here") && all.contains(&"there"), "{all:?}");
    assert_eq!(phone.login("Netflix").password, netflix.password);
    assert!(s.app.note.as_ref().is_some_and(|note| note.text.contains("Netflix")));
}

#[test]
fn a_wrong_password_shows_nothing() {
    let folder = drive("wrong");
    let mut s = made_up();
    s.app.phone_folder(folder.clone());
    show_code(&mut s, "correct hors");
    assert!(matches!(s.app.page, Page::Settings) && !s.app.problem.is_empty());
    assert!(!s.app.folder.join(BOOK).exists() && !folder.join(LETTER).exists() && s.app.first.is_empty());
}

#[test]
fn what_comes_in_waits_for_what_is_being_typed() {
    let (mut s, mut phone, file) = linked("typing");
    s.settings(Section::Passwords);
    s.click("Edit");
    assert!(matches!(s.app.page, Page::Entry(_)));
    phone.open.logins.clear();
    phone.open.logins.push(Login { id: "new".into(), title: "Added there".into(), ..Default::default() });
    phone.look(&file).unwrap();
    s.app.tell_phone();
    for _ in 0..20 {
        s.wait(2);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(matches!(s.app.page, Page::Entry(_)) && !s.app.logins().iter().any(|login| login.title == "Added there"));
    s.click("Cancel");
    rest(&mut s);
    assert!(s.app.logins().iter().any(|login| login.title == "Added there"));
}

#[test]
fn locked_it_does_nothing_and_goes_on_after() {
    let (mut s, mut phone, file) = linked("locked");
    s.app.lock_up(false);
    phone.login("Netflix").set_password(Zeroizing::new("meanwhile".into()), now().as_secs());
    phone.look(&file).unwrap();
    look(&mut s);
    assert!(s.app.passwords.is_none() && s.app.phone_code().is_empty());
    // The notebook says nothing without the master password: not to the key that keeps codes open either.
    let bytes = fs::read(s.app.folder.join(BOOK)).unwrap();
    assert!(!["Netflix", "Pixel", "alex"].iter().any(|word| bytes.windows(word.len()).any(|part| part == word.as_bytes())));
    assert!(s.app.lock.as_ref().unwrap().key_for(stash::step::FOR).is_none());
    s.settings(Section::Phone);
    assert!(s.sees("It goes on once your passwords are open"));
    *s.app.first = MASTER.into();
    assert!(s.app.unlock());
    s.app.go(Page::Settings);
    rest(&mut s);
    assert_eq!(s.app.logins().iter().find(|login| login.title == "Netflix").unwrap().password.as_str(), "meanwhile");
}

fn new_master_password(s: &mut Screen) {
    (*s.app.third, *s.app.first, *s.app.second) = (MASTER.into(), "another one".into(), "another one".into());
    s.app.page = Page::ChangePassword;
    s.app.change_password();
    assert!(s.app.problem.is_empty(), "{}", s.app.problem);
}

#[test]
fn without_a_new_code_a_new_master_password_cuts_the_phone_off_too() {
    let (mut s, mut phone, file) = linked("changedfull");
    let book = s.app.folder.join(BOOK);
    // It can't be written, as something else is in its place.
    fs::remove_file(&book).unwrap();
    fs::create_dir(&book).unwrap();
    fs::write(book.join("x"), b"x").unwrap();
    new_master_password(&mut s);
    assert!(s.app.note.as_ref().unwrap().text.contains("linked again"));
    fs::remove_dir_all(&book).unwrap();
    s.app.go(Page::Settings);
    s.app.edit(|_, open| open.unwrap().logins[0].set_password(Zeroizing::new("after the change".into()), now().as_secs()));
    rest(&mut s);
    let _ = phone.look(&file);
    assert!(!phone.open.logins.iter().any(|login| login.password.as_str() == "after the change"));
    assert!(!book.exists());
    s.settings(Section::Phone);
    assert!(s.sees("Your phone was linked before this master password, so it has to be linked again."));
    // And that works.
    show_code(&mut s, "another one");
    assert!(matches!(s.app.page, Page::Phone(Step::Code { .. })), "{}", s.app.problem);
    let mut again = Pretend::scan(&s.app.phone_code(), "another one");
    assert!(again.look(&file).unwrap());
    assert!(again.open.logins.iter().any(|login| login.password.as_str() == "after the change"));
}

#[test]
fn a_new_master_password_that_is_not_saved_leaves_the_phone_linked() {
    let (mut s, mut phone, file) = linked("changednot");
    let before = s.app.phone_code();
    s.app.lent = true;
    (*s.app.third, *s.app.first, *s.app.second) = (MASTER.into(), "another one".into(), "another one".into());
    s.app.page = Page::ChangePassword;
    s.app.change_password();
    assert!(!s.app.problem.is_empty());
    s.app.lent = false;
    s.app.forget_typed();
    assert_eq!(s.app.phone_code(), before);
    s.app.go(Page::Settings);
    s.app.edit(|_, open| open.unwrap().logins[0].set_password(Zeroizing::new("still linked".into()), now().as_secs()));
    rest(&mut s);
    phone.look(&file).unwrap();
    assert!(phone.open.logins.iter().any(|login| login.password.as_str() == "still linked"));
}

#[test]
fn a_new_master_password_cuts_the_phone_off_until_it_is_linked_again() {
    let (mut s, mut phone, file) = linked("changed");
    let gone = s.app.logins()[0].id.clone();
    new_master_password(&mut s);
    // The new code is there right away.
    assert!(matches!(s.app.page, Page::Phone(Step::Code { .. })));
    rest(&mut s);
    assert_eq!(phone.look(&file), Err(Trouble::NotOurs));
    assert!(s.app.edit(|_, open| {
        let open = open.unwrap();
        let at = open.logins.iter().position(|login| login.id == gone).unwrap();
        let login = open.logins.remove(at);
        open.removed.insert(0, login);
    }));
    rest(&mut s);
    // After locking too, so the notebook was sealed for the new one.
    s.app.lock_up(true);
    *s.app.first = "another one".into();
    assert!(s.app.unlock());
    s.app.go(Page::Settings);
    rest(&mut s);
    phone.login("Netflix").set_password(Zeroizing::new("changed meanwhile".into()), now().as_secs());
    phone.book = phone.book.relinked(&s.app.phone_code(), "another one").unwrap();
    assert!(phone.look(&file).unwrap());
    look(&mut s);
    assert!(s.app.logins().iter().any(|login| login.password.as_str() == "changed meanwhile") && !s.app.logins().iter().any(|login| login.id == gone));
    assert!(s.app.passwords.as_ref().unwrap().removed.iter().any(|login| login.id == gone));
    s.settings(Section::Phone);
    assert!(s.sees("Pixel 8") && s.sees("In step with your phone"));
}

#[test]
fn stopped_before_the_first_look() {
    let (mut s, _, file) = linked("stopped");
    let folder = file.parent().unwrap().to_owned();
    let away = folder.with_file_name("gone");
    fs::rename(&folder, &away).unwrap();
    new_master_password(&mut s);
    rest(&mut s);
    // It locks, or the PC is turned off, before the folder ever answered. The old file is still there.
    s.app.lock_up(true);
    fs::rename(&away, &folder).unwrap();
    *s.app.first = "another one".into();
    assert!(s.app.unlock());
    s.app.go(Page::Settings);
    rest(&mut s);
    assert!(!s.sees("Not in step just now"));
    let mut phone = Pretend::scan(&s.app.phone_code(), "another one");
    assert!(phone.look(&file).unwrap());
}

#[test]
fn the_chosen_row_stays_the_chosen_one() {
    let (mut s, mut phone, file) = linked("row");
    s.app.settings.order = Order::Name;
    s.app.rebuild();
    s.app.in_settings = false;
    s.app.go(Page::List);
    s.wait(3);
    s.keys(&[Key::ArrowDown]);
    s.keys(&[Key::ArrowDown]);
    let chosen = |s: &Screen| s.app.shown()[s.app.selected].key();
    let before = chosen(&s);
    phone.open.logins.push(Login { id: "new".into(), title: "Aardvark".into(), username: "alex".into(), password: Zeroizing::new("x".into()), ..Default::default() });
    phone.look(&file).unwrap();
    s.app.tell_phone();
    for _ in 0..20 {
        s.wait(2);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(chosen(&s) == before && !s.app.rows.iter().any(|row| row.name == "Aardvark"));
    s.app.go(Page::Settings);
    rest(&mut s);
    assert!(s.app.rows.iter().any(|row| row.name == "Aardvark"));
}

#[test]
fn settings_from_a_version_before_find_the_phone_again() {
    let (mut s, mut phone, file) = linked("settings");
    let folder = s.app.settings.phone.take();
    s.app.lock_up(true);
    *s.app.first = MASTER.into();
    assert!(s.app.unlock());
    assert_eq!(s.app.settings.phone, folder);
    s.app.go(Page::Settings);
    rest(&mut s);
    assert!(phone.look(&file).is_ok());
}

#[test]
fn removed_and_thrown_out_while_the_folder_is_away() {
    let (mut s, mut phone, file) = linked("thrown");
    let folder = file.parent().unwrap().to_owned();
    let away = folder.with_file_name("gone");
    fs::rename(&folder, &away).unwrap();
    let edit = |s: &mut Screen, change: fn(&mut Passwords)| assert!(s.app.edit(|_, open| change(open.unwrap())));
    edit(&mut s, |open| {
        let at = open.logins.iter().position(|login| login.title == "Netflix").unwrap();
        let login = open.logins.remove(at);
        open.removed.insert(0, login);
    });
    edit(&mut s, |open| open.removed.clear());
    fs::rename(&away, &folder).unwrap();
    look(&mut s);
    phone.look(&file).unwrap();
    assert!(!s.app.logins().iter().any(|login| login.title == "Netflix") && !phone.open.logins.iter().any(|login| login.title == "Netflix"));
}

#[test]
fn an_older_store_by_itself_takes_nothing_away() {
    let (mut s, mut phone, file) = linked("older");
    let old = fs::read(s.app.vault_path()).unwrap();
    std::thread::sleep(Duration::from_millis(1100));
    assert!(s.app.edit(|contents, open| {
        contents.groups.push(stash::groups::Group { name: "Later".into(), ..Default::default() });
        open.unwrap().logins.iter_mut().find(|login| login.title == "Netflix").unwrap().username = "later".into();
    }));
    rest(&mut s);
    s.app.lock_up(true);
    fs::write(s.app.vault_path(), old).unwrap();
    *s.app.first = MASTER.into();
    assert!(s.app.unlock());
    assert!(s.app.note.as_ref().is_some_and(|note| note.text.contains("is back")));
    s.app.go(Page::Settings);
    rest(&mut s);
    phone.look(&file).unwrap();
    for (contents, logins) in [(&s.app.contents, s.app.logins()), (&phone.contents, &phone.open.logins)] {
        assert!(contents.groups.iter().any(|group| group.name == "Later") && logins.iter().any(|login| login.username == "later"));
    }
}

#[test]
fn unlinked() {
    let (mut s, mut phone, file) = linked("gone");
    s.settings(Section::Phone);
    s.click("Unlink");
    assert!(s.sees("Unlink your phone") && file.exists());
    s.click("Unlink");
    for _ in 0..100 {
        s.wait(1);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(!file.exists() && !s.app.folder.join(BOOK).exists() && s.app.settings.phone.is_none());
    // Linked anew it's another code, and the one that was lost reads nothing.
    s.app.phone_folder(file.parent().unwrap().to_owned());
    show_code(&mut s, MASTER);
    assert_eq!(phone.look(&file), Err(Trouble::NotOurs));
}

#[test]
fn unlinked_and_linked_again_undoes_nothing() {
    let (mut s, mut phone, file) = linked("anew");
    let folder = file.parent().unwrap().to_owned();
    s.settings(Section::Phone);
    s.click("Unlink");
    s.click("Unlink");
    std::thread::sleep(Duration::from_millis(300));
    s.app.edit(|_, open| {
        let open = open.unwrap();
        open.logins[0].username = "sam".into();
        let gone = open.logins.remove(1);
        open.removed.insert(0, gone);
    });
    let (sam, gone) = (s.app.logins()[0].title.clone(), s.app.passwords.as_ref().unwrap().removed[0].title.clone());
    s.app.phone_folder(folder);
    show_code(&mut s, MASTER);
    assert!(!s.app.folder.join(APART).exists());
    look(&mut s);
    phone.book = phone.book.relinked(&s.app.phone_code(), MASTER).unwrap();
    phone.look(&file).unwrap();
    look(&mut s);
    for logins in [s.app.logins(), &phone.open.logins] {
        assert!(logins.iter().any(|login| login.title == sam && login.username == "sam"));
        assert!(!logins.iter().any(|login| login.title == gone));
    }
}

#[test]
fn a_file_that_is_not_ours_stays() {
    let (mut s, _, file) = linked("other");
    let other = Notebook::new("somebody").unwrap().step(None, &mut Contents::default(), &mut Passwords::default(), 1).unwrap().letter.unwrap();
    fs::write(&file, &other).unwrap();
    s.settings(Section::Phone);
    look(&mut s);
    assert!(s.sees("Not in step just now") && fs::read(&file).unwrap() == other);
    s.click("Unlink");
    s.click("Unlink");
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(fs::read(&file).unwrap(), other);
}

#[test]
fn cut_off_while_writing() {
    let (mut s, mut phone, file) = linked("cut");
    let whole = fs::read(&file).unwrap();
    fs::write(&file, &whole[..whole.len() / 2]).unwrap();
    s.app.settings.phone_half = true;
    look(&mut s);
    assert!(!s.app.settings.phone_half);
    phone.login("Netflix").set_password(Zeroizing::new("after".into()), now().as_secs());
    phone.look(&file).unwrap();
    look(&mut s);
    assert!(s.app.logins().iter().any(|login| login.password.as_str() == "after"));
}

#[test]
fn without_its_folder_everything_else_goes_on() {
    let (mut s, mut phone, file) = linked("away");
    let folder = file.parent().unwrap().to_owned();
    let away = folder.with_file_name("away");
    fs::rename(&folder, &away).unwrap();
    assert!(s.app.edit(|_, open| open.unwrap().logins.iter_mut().find(|login| login.title == "Netflix").unwrap().set_password(Zeroizing::new("meanwhile".into()), now().as_secs())));
    rest(&mut s);
    s.settings(Section::Phone);
    assert!(s.sees("Not in step just now") && !folder.exists());
    fs::rename(&away, &folder).unwrap();
    look(&mut s);
    assert!(s.sees("In step with your phone"));
    phone.look(&file).unwrap();
    assert_eq!(phone.login("Netflix").password.as_str(), "meanwhile");
    // A file that isn't there may only be on its way, so there isn't a second one right away.
    fs::remove_file(&file).unwrap();
    look(&mut s);
    assert!(!file.exists());
}

#[test]
fn a_second_file_from_google_drive_counts_too() {
    let (mut s, mut phone, file) = linked("twice");
    let before = fs::read(&file).unwrap();
    phone.login("Netflix").set_password(Zeroizing::new("in the other".into()), now().as_secs());
    phone.look(&file).unwrap();
    fs::rename(&file, file.with_file_name("Stash phone (1).step")).unwrap();
    fs::write(&file, before).unwrap();
    fs::write(file.with_file_name("Stash phone (2).step"), b"something else").unwrap();
    look(&mut s);
    assert!(s.app.logins().iter().any(|login| login.password.as_str() == "in the other"));
    phone.look(&file).unwrap();
    assert_eq!(phone.login("Netflix").password.as_str(), "in the other");
}

/// Seen on the real screen only on a real PC. Here it's about when it's asked for.
#[test]
fn the_code_stays_out_of_screenshots() {
    let folder = drive("unseen");
    let mut s = made_up();
    s.app.phone_folder(folder);
    s.settings(Section::Phone);
    assert_eq!(s.app.phone_unseen(), 0);
    show_code(&mut s, MASTER);
    assert_eq!(s.app.phone_unseen(), 3);
    s.keys(&[Key::Escape]);
    s.wait(4);
    assert!(matches!(s.app.page, Page::Settings));
    assert_eq!(s.app.phone_unseen(), 0);
}

/// `STASH_PICTURES=<folder> cargo test phone_pictures -- --ignored`
#[test]
#[ignore = "only when pictures are wanted"]
fn phone_pictures() {
    let folder = PathBuf::from(std::env::var_os("STASH_PICTURES").expect("STASH_PICTURES says where they go"));
    let save = |name: &str, s: &Screen| s.paper.draw(&s.ctx, s.size(), 2.0, Color32::BLACK).save(folder.join(format!("{name}.png"))).unwrap();
    let mut s = made_up();
    s.settings(Section::Phone);
    s.wait(5);
    save("1 no drive", &s);
    s.app.phone_folder(drive("pictures"));
    s.wait(5);
    save("2 not linked", &s);
    show_code(&mut s, "wrong one");
    save("3 wrong password", &s);
    show_code(&mut s, MASTER);
    s.wait(5);
    save("4 code", &s);
    s.keys(&[Key::Escape]);
    s.wait(5);
    save("5 waiting", &s);
    let (mut s, _, file) = linked("pictures2");
    s.app.note = None;
    s.wait(30);
    save("6 in step", &s);
    s.click("Unlink");
    s.wait(5);
    save("7 unlink", &s);
    s.click("Keep it");
    fs::write(&file, b"nonsense").unwrap();
    look(&mut s);
    save("8 trouble", &s);
    s.app.lock_up(false);
    s.settings(Section::Phone);
    s.wait(5);
    save("9 locked", &s);
}

#[test]
fn the_way_to_the_file_is_the_one_the_phone_shows() {
    let way = |folder: &str| super::phone::way(&folder.split('|').collect::<std::path::PathBuf>());
    assert_eq!(way("G:|My Drive"), "My Drive, Stash phone.step");
    assert_eq!(way("G:|My Drive|Apps|Mine"), "My Drive, Apps, Mine, Stash phone.step");
    assert_eq!(way("home|cloud"), "cloud, Stash phone.step");
}
