//! The file, its copies, and everything that can happen to them: crashes, damage, wrong clocks and other programs.

use stash::{logins::*, vault::*};
use std::{
    collections::BTreeSet,
    fs,
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};
use zeroize::Zeroizing;

const DAY: u64 = 86_400;
/// 2026-12-26, a little after midnight.
const NOW: u64 = 20_813 * DAY + 100;

fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("files-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    folder
}

fn some(many: usize) -> Passwords {
    let login = |i: usize| Login { id: i.to_string(), title: format!("Site {i}"), password: Zeroizing::new(format!("password {i}")), ..Default::default() };
    Passwords { logins: (0..many).map(login).collect(), ..Default::default() }
}

/// A store as the app has it, with as many passwords as it's told to have.
struct Store {
    folder: PathBuf,
    contents: Contents,
    passwords: Passwords,
    lock: Lock,
}

impl Store {
    fn new(folder: &Path, password: &str) -> Self {
        Self { folder: folder.into(), contents: Contents::default(), passwords: some(0), lock: Lock::new(password).unwrap() }
    }

    fn open(folder: &Path, password: &str) -> Self {
        let (contents, passwords, lock) = open(&fs::read(file(folder)).unwrap(), password).ok().unwrap();
        Self { folder: folder.into(), contents, passwords, lock }
    }

    fn save(&mut self, many: usize, now: u64) -> Result<Saved, String> {
        self.passwords = some(many);
        save(&self.folder, &mut self.contents, Some(&self.passwords), &mut self.lock, now)
    }

    /// How many passwords a file has, by the count beside the codes. Nothing if it doesn't open.
    fn count(&self, path: &Path) -> Option<usize> {
        open_codes(&fs::read(path).ok()?, self.lock.codes_key().clone()).ok().map(|(contents, _)| contents.logins)
    }

    fn copies(&self) -> Vec<(Which, String, Option<usize>)> {
        spares(&self.folder).into_iter().map(|s| (s.kind, s.day, self.count(&s.path))).collect()
    }
}

#[test]
fn the_last_save_is_there_twice() {
    let folder = folder("twice");
    let mut store = Store::new(&folder, "a password");
    // On the first day the only daily copy is of nothing, so the last save is what counts.
    for many in [0, 200, 201] {
        assert_eq!(store.save(many, NOW), Ok(Saved::Fine));
    }
    assert_eq!(store.copies(), [(Which::Latest, String::new(), Some(201)), (Which::Daily, "2026-12-26".into(), Some(0))]);
    fs::write(file(&folder), "").unwrap();
    let copy = fs::read(&spares(&folder)[0].path).unwrap();
    put_back(&folder, &copy, NOW).unwrap();
    assert!(Store::open(&folder, "a password").passwords == some(201));
    // The empty file was kept, though nobody will want it.
    assert_eq!(store.copies()[1].0, Which::Aside);
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn copies_by_day_and_month() {
    let folder = folder("days");
    let mut store = Store::new(&folder, "a password");
    let theirs = ["codes 2026-01-01.sixer", "something else.txt", "vault before the move.dat", "vault 2026-1-1.dat"];
    fs::create_dir_all(backups(&folder)).unwrap();
    for name in theirs {
        fs::write(backups(&folder).join(name), name).unwrap();
    }
    fs::write(backups(&folder).join("vault 2026-01-01.dat.tmp"), "half").unwrap();
    let start = NOW - 400 * DAY;
    for day in (0..=400).filter(|day| day % 5 == 0 || *day > 330) {
        store.save(day, start + day as u64 * DAY).unwrap();
        // Only the first save of a day is kept, so a bad evening can't push out the good morning.
        store.save(day + 1000, start + day as u64 * DAY + 60).unwrap();
    }
    let days: Vec<String> = store.copies().into_iter().filter(|c| c.0 == Which::Daily).map(|c| c.1).collect();
    assert_eq!(days[..10], (17..=26).rev().map(|d| format!("2026-12-{d}")).collect::<Vec<_>>()[..]);
    assert_eq!(days[10..14], ["2026-12-01", "2026-11-30", "2026-11-01", "2026-10-31"]);
    // Ten days, then the first and last of twelve months, this one included.
    assert_eq!(days.len(), 10 + 1 + 11 * 2);
    assert!(days.last().unwrap().starts_with("2026-01-0"));
    assert_eq!(store.copies()[1].2, Some(1399), "how it was before the first change that day");
    for name in theirs {
        assert_eq!(fs::read_to_string(backups(&folder).join(name)).unwrap(), name);
    }
    assert!(!backups(&folder).join("vault 2026-01-01.dat.tmp").exists());
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn a_wrong_clock_costs_nothing() {
    let folder = folder("clock");
    let mut store = Store::new(&folder, "a password");
    for day in 0..30 {
        store.save(day, NOW + day as u64 * DAY).unwrap();
    }
    let has = |store: &Store, day: &str| store.copies().iter().any(|c| c.1 == day && c.2.is_some());
    // Months ahead, years ahead, and back to when the battery ran out, each for twelve days.
    for wrong in [NOW + 90 * DAY, NOW + 9000 * DAY, 0] {
        for day in 0..12 {
            store.save(500, wrong + day * DAY).unwrap();
        }
        assert!(has(&store, "2027-01-24"), "the newest from before is gone");
    }
    // Once it's right again, new copies are made and stay.
    for day in 30..45 {
        store.save(day, NOW + day as u64 * DAY).unwrap();
        assert!(has(&store, &date(NOW + day as u64 * DAY)));
    }
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn damage_never_becomes_a_daily_copy() {
    let folder = folder("damage");
    let mut store = Store::new(&folder, "a password");
    for day in 0..40 {
        store.save(day + 1, NOW + day as u64 * DAY).unwrap();
        fs::write(file(&folder), format!("junk {day}")).unwrap();
    }
    assert_eq!(store.save(50, NOW + 40 * DAY), Ok(Saved::Replaced));
    let copies = store.copies();
    assert!(copies.iter().filter(|c| c.0 == Which::Daily).all(|c| c.2.is_some()));
    assert_eq!(copies.iter().filter(|c| c.0 == Which::Aside).count(), 10);
    assert_eq!(store.count(&file(&folder)), Some(50));
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn starting_again_keeps_what_there_was() {
    let folder = folder("again");
    let mut store = Store::new(&folder, "a password");
    for day in 0..5 {
        store.save(200 + day as usize, NOW + day * DAY).unwrap();
    }
    fs::remove_file(file(&folder)).unwrap();
    // Changing the password a few times on the way is the same thing.
    let mut last = store;
    for (round, password) in ["second password", "third password"].iter().enumerate() {
        let mut new = Store::new(&folder, password);
        for week in 0..60 {
            new.save(1, NOW + (10 + 420 * round as u64 + 7 * week) * DAY).unwrap();
        }
        assert!(spares(&folder).iter().any(|s| last.count(&s.path) == Some([204, 1][round])), "the newest from before is gone");
        last = new;
    }
    assert!(spares(&folder).iter().any(|s| open(&fs::read(&s.path).unwrap(), "a password").is_ok_and(|o| o.1 == some(204))));
    fs::remove_dir_all(folder).unwrap();
}

/// In a folder of someone's own, copies from days that are still to come don't push out today's.
#[test]
fn a_wrong_clock_doesnt_stop_the_other_copies() {
    let folder = folder("elsewhere");
    let there = |day: &str| folder.join(format!("Stash copy {day}.vault")).exists();
    for day in 1..=9 {
        keep_in(&folder, &format!("2035-01-0{day}"), b"early", 5, &BTreeSet::new()).unwrap();
    }
    for day in 1..=9 {
        keep_in(&folder, &format!("2026-12-0{day}"), b"right", 5, &BTreeSet::new()).unwrap();
        assert!(there(&format!("2026-12-0{day}")), "gone as soon as it was made");
    }
    assert_eq!((1..=9).filter(|day| there(&format!("2026-12-0{day}"))).count(), 5);
    // Back to when the battery ran out.
    keep_in(&folder, "1970-01-01", b"late", 5, &BTreeSet::new()).unwrap();
    assert!(there("1970-01-01") && there("2026-12-09"));
    fs::remove_dir_all(folder).unwrap();
}

/// Two PCs with the same folder for their copies, or one that was started afresh: the other's are all there may be of it.
#[test]
fn copies_of_another_store_in_the_same_folder_stay() {
    let folder = folder("shared-elsewhere");
    let sealed = |password: &str| seal(&Contents::default(), Some(&some(3)), &Lock::new(password).unwrap()).unwrap().bytes;
    let (theirs, ours) = (sealed("theirs"), sealed("ours"));
    let still = || fs::read_dir(&folder).unwrap().flatten().any(|f| fs::read(f.path()).unwrap() == theirs);
    keep_in(&folder, "2026-12-01", &theirs, 5, &BTreeSet::new()).unwrap();
    keep_in(&folder, "2026-12-01", &ours, 5, &BTreeSet::new()).unwrap();
    let same_day = still();
    fs::write(folder.join("Stash copy 2026-12-01.vault"), &theirs).unwrap();
    (2..=9).for_each(|day| keep_in(&folder, &format!("2026-12-0{day}"), &ours, 5, &BTreeSet::new()).unwrap());
    assert_eq!((same_day, still()), (true, true), "on the same day, and after more than a week");
    // Only the five newest of its own are kept, and one from before the master password was changed is its own too.
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 6);
    let known = BTreeSet::from([theirs[8..24].to_vec()]);
    keep_in(&folder, "2026-12-10", &ours, 5, &known).unwrap();
    assert!(!still() && fs::read_dir(&folder).unwrap().count() == 5);
    fs::remove_dir_all(folder).unwrap();
}

/// A sync program has one, or hasn't fetched it yet: nobody can say whose it is, so it stays.
#[cfg(unix)]
#[test]
fn a_copy_that_cant_be_read_stays() {
    let folder = folder("unread-elsewhere");
    let names = ["Stash copy 2026-12-01.vault", "Stash copy 2026-11-01.vault"].map(|name| folder.join(name));
    // These lead to themselves, so opening them never works.
    names.iter().for_each(|name| std::os::unix::fs::symlink(name, name).unwrap());
    (1..=9).for_each(|day| keep_in(&folder, &format!("2026-12-0{day}"), b"ours", 5, &BTreeSet::new()).unwrap());
    assert!(names.iter().all(|name| fs::read_link(name).is_ok()));
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 7);
    fs::remove_dir_all(folder).unwrap();
}

/// Someone else's file is there and can't be replaced, however often that's tried.
#[test]
fn trying_again_doesnt_push_out_other_copies() {
    let folder = folder("again-and-again");
    let mut store = Store::new(&folder, "a password");
    store.save(5, NOW).unwrap();
    fs::write(file(&folder), "the first of theirs").unwrap();
    assert_eq!(store.save(6, NOW + 1), Ok(Saved::Replaced));
    fs::write(file(&folder), "the second of theirs").unwrap();
    let block = folder.join("vault.dat.tmp");
    fs::create_dir_all(block.join("x")).unwrap();
    for i in 0..15 {
        assert!(store.save(7, NOW + 2 + i).is_err());
    }
    fs::remove_dir_all(block).unwrap();
    assert_eq!(store.save(7, NOW + 60), Ok(Saved::Replaced));
    let aside: Vec<Vec<u8>> = spares(&folder).iter().filter(|s| s.kind == Which::Aside).map(|s| fs::read(&s.path).unwrap()).collect();
    assert_eq!(aside, [&b"the second of theirs"[..], b"the first of theirs"]);
    fs::remove_dir_all(folder).unwrap();
}

/// What was started again after damage: the damaged file still says which password it had, but it's no copy.
#[test]
fn a_damaged_copy_doesnt_stand_in_for_a_good_one() {
    let folder = folder("stand-in");
    let mut store = Store::new(&folder, "a password");
    for day in 0..5 {
        store.save(200 + day as usize, NOW + day * DAY).unwrap();
    }
    let mut bad = fs::read(file(&folder)).unwrap();
    bad[50] ^= 4;
    fs::write(file(&folder), &bad).unwrap();
    fs::remove_file(&spares(&folder)[0].path).unwrap();
    let mut new = Store::new(&folder, "second password");
    for week in 0..70 {
        new.save(1, NOW + (10 + 7 * week) * DAY).unwrap();
    }
    assert!(spares(&folder).iter().any(|s| store.count(&s.path).is_some()), "nothing opens with the first password any more");
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn two_programs_at_once() {
    let folder = folder("two");
    let mut one = Store::new(&folder, "a password");
    one.save(5, NOW).unwrap();
    let mut two = Store::open(&folder, "a password");
    assert_eq!(two.save(50, NOW + 1), Ok(Saved::Fine));
    // The first doesn't know about that. It says so, and what the other had saved is kept once.
    assert_eq!(one.save(6, NOW + 2), Ok(Saved::Replaced));
    assert_eq!(one.save(7, NOW + 3), Ok(Saved::Fine));
    let copies = one.copies();
    assert_eq!(copies.iter().filter(|c| c.2 == Some(50)).map(|c| c.0).collect::<Vec<_>>(), [Which::Aside]);
    assert_eq!((copies[0].0, copies[0].2), (Which::Latest, Some(7)));
    // If their version can't be kept, it isn't written over.
    two.save(60, NOW + 4).unwrap();
    fs::rename(backups(&folder), folder.join("elsewhere")).unwrap();
    fs::write(backups(&folder), "in the way").unwrap();
    assert!(one.save(8, NOW + 5).is_err());
    assert_eq!(one.count(&file(&folder)), Some(60));
    // Without anyone else's changes, not being able to make copies is no reason not to save.
    assert_eq!(two.save(61, NOW + 9 * DAY), Ok(Saved::Fine));
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn an_older_file_is_noticed() {
    let folder = folder("older");
    let mut store = Store::new(&folder, "a password");
    store.save(5, NOW).unwrap();
    let old = fs::read(file(&folder)).unwrap();
    // Also when the clock went backwards in between.
    store.save(6, NOW - 5000 * DAY).unwrap();
    assert!(!is_behind(&folder, &store.contents, &store.lock));
    fs::write(file(&folder), old).unwrap();
    let mut back = Store::open(&folder, "a password");
    assert!(is_behind(&folder, &back.contents, &back.lock));
    // Carrying on with the older one doesn't lose the newer.
    back.save(7, NOW + 60).unwrap();
    assert!(!is_behind(&folder, &back.contents, &back.lock));
    assert!(back.copies().contains(&(Which::Aside, "2026-12-26".into(), Some(6))));
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn going_back_keeps_what_was_there() {
    let folder = folder("back");
    let mut store = Store::new(&folder, "a password");
    for day in 0..3 {
        store.save(day as usize + 1, NOW + day * DAY).unwrap();
    }
    let copy = fs::read(&spares(&folder).last().unwrap().path).unwrap();
    // If what's there can't be kept, nothing happens.
    let before = fs::read(file(&folder)).unwrap();
    fs::rename(backups(&folder), folder.join("elsewhere")).unwrap();
    fs::write(backups(&folder), "in the way").unwrap();
    assert!(put_back(&folder, &copy, NOW).is_err());
    assert_eq!(fs::read(file(&folder)).unwrap(), before);
    fs::remove_file(backups(&folder)).unwrap();
    fs::rename(folder.join("elsewhere"), backups(&folder)).unwrap();

    put_back(&folder, &copy, NOW + 3 * DAY).unwrap();
    assert_eq!((fs::read(file(&folder)).unwrap() == copy, store.copies()[0].2), (true, Some(1)));
    assert_eq!(store.copies().iter().filter(|c| c.0 == Which::Aside).map(|c| c.2).collect::<Vec<_>>(), [Some(3)]);
    // Twice is the same as once, and doing it again from there gets the other one back.
    put_back(&folder, &copy, NOW + 3 * DAY).unwrap();
    assert_eq!(store.copies().iter().filter(|c| c.0 == Which::Aside).count(), 1);
    let other = spares(&folder).into_iter().find(|s| s.kind == Which::Aside).unwrap();
    put_back(&folder, &fs::read(other.path).unwrap(), NOW + 3 * DAY).unwrap();
    assert_eq!(store.count(&file(&folder)), Some(3));
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn a_file_that_no_password_opens() {
    let folder = folder("broken");
    Store::new(&folder, "a password").save(3, NOW).unwrap();
    let good = fs::read(file(&folder)).unwrap();
    assert!(!is_broken(&good) && !is_broken(include_bytes!("data/from-sixer.vault")));
    for bad in [&b""[..], &vec![0; good.len()], b"hello", &good[..30], &good[..100], &[&b"VAULT\0\0\x07"[..], &good[8..]].concat()] {
        assert!(is_broken(bad), "{} bytes", bad.len());
    }
    fs::remove_dir_all(folder).unwrap();
}

/// Only does something when it's started by the test below: saves without end, and says how far it is.
#[test]
fn child_that_saves() {
    let Some(folder) = std::env::var_os("SAVE_IN") else { return };
    let mut store = Store::open(folder.as_ref(), "a password");
    for many in store.passwords.logins.len() + 1.. {
        // A day each time, so that copies are made and thrown out as well.
        store.save(many, NOW + many as u64 * DAY).unwrap();
        println!("\nsaved {many}");
    }
}

/// The program is stopped dead at any moment, over and over. What it had said was saved is there.
#[test]
fn killed_while_saving() {
    let folder = folder("killed");
    let mut store = Store::new(&folder, "a password");
    store.save(1, NOW).unwrap();
    let mut last = 1;
    for round in 0..12u64 {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["child_that_saves", "--exact", "--nocapture"])
            .env("SAVE_IN", &folder)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let lines = BufReader::new(child.stdout.take().unwrap()).lines();
        let mut said = lines.map_while(Result::ok).filter_map(|line| line.strip_prefix("saved ")?.parse::<usize>().ok());
        last = said.next().unwrap_or(last);
        std::thread::sleep(Duration::from_micros(round * 3_700 + round * round * 131 % 1000));
        child.kill().unwrap();
        last = said.last().unwrap_or(last);
        child.wait().unwrap();
        let there = store.count(&file(&folder)).expect("half a file");
        assert!(there == last || there == last + 1, "{last} were saved and {there} are there");
        assert!(store.copies().iter().filter(|c| c.0 != Which::Latest).all(|c| c.2.is_some()), "{:?}", store.copies());
    }
    // Whatever the last one left lying about is no trouble.
    let mut store = Store::open(&folder, "a password");
    store.save(3, NOW + 5000 * DAY).unwrap();
    assert!(fs::read_dir(backups(&folder)).unwrap().chain(fs::read_dir(&folder).unwrap()).all(|e| !e.unwrap().file_name().to_string_lossy().ends_with(".tmp")));
    fs::remove_dir_all(folder).unwrap();
}

/// What only Windows does: another program can keep everyone else out of a file.
#[cfg(windows)]
#[test]
fn held_by_another_program() {
    use std::os::windows::fs::OpenOptionsExt;
    let folder = folder("held");
    let mut store = Store::new(&folder, "a password");
    store.save(1, NOW).unwrap();
    let hold = |path: &Path| fs::OpenOptions::new().read(true).share_mode(0).open(path).unwrap();
    // For a moment, as virus scanners do: nobody notices.
    for (round, path) in [file(&folder), spares(&folder)[0].path.clone()].iter().enumerate() {
        let held = hold(path);
        let later = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            drop(held);
        });
        assert_eq!(store.save(2 + round, NOW + round as u64), Ok(Saved::Fine));
        later.join().unwrap();
    }
    // For good: it's said, and nothing has changed.
    let held = hold(&file(&folder));
    assert!(store.save(9, NOW + DAY).is_err());
    drop(held);
    assert_eq!((store.count(&file(&folder)), store.contents.logins), (Some(3), 3));
    // The copy of the last save is only an extra, so it's no reason to stop.
    let held = hold(&spares(&folder)[0].path);
    assert_eq!(store.save(4, NOW + DAY), Ok(Saved::Fine));
    drop(held);
    assert_eq!(store.save(5, NOW + DAY), Ok(Saved::Fine));
    assert_eq!(store.copies()[0].2, Some(5));
    // Marked as read-only.
    let mut rights = fs::metadata(file(&folder)).unwrap().permissions();
    rights.set_readonly(true);
    fs::set_permissions(file(&folder), rights).unwrap();
    let saved = store.save(6, NOW + DAY);
    assert_eq!(store.count(&file(&folder)), Some(if saved.is_ok() { 6 } else { 5 }));
    println!("read-only: {saved:?}");
    // Or it couldn't be removed, and would be in the way of another run with the same number.
    let mut rights = fs::metadata(file(&folder)).unwrap().permissions();
    #[allow(clippy::permissions_set_readonly_false)]
    rights.set_readonly(false);
    fs::set_permissions(file(&folder), rights).unwrap();
    fs::remove_dir_all(folder).unwrap();
}

/// Something else changed the file and still has it open in a way that nobody else can read it, only move it.
#[cfg(windows)]
#[test]
fn a_file_that_cant_be_read_is_put_aside() {
    use std::os::windows::fs::OpenOptionsExt;
    let folder = folder("unread");
    let mut store = Store::new(&folder, "a password");
    store.save(1, NOW).unwrap();
    let mut other = Store::open(&folder, "a password");
    other.save(2, NOW + 1).unwrap();
    let theirs = fs::read(file(&folder)).unwrap();
    let held = fs::OpenOptions::new().read(true).share_mode(4).open(file(&folder)).unwrap();
    // When saving fails it's still where it was.
    let blocked = folder.join("vault.dat.tmp");
    fs::create_dir(&blocked).unwrap();
    assert!(store.save(3, NOW + 60).is_err());
    assert!(file(&folder).exists() && !spares(&folder).iter().any(|s| s.kind == Which::Aside));
    fs::remove_dir(&blocked).unwrap();
    store.save(3, NOW + 120).unwrap();
    drop(held);
    assert!(Store::open(&folder, "a password").passwords == some(3));
    let kept = spares(&folder).into_iter().filter(|s| s.kind == Which::Aside).any(|s| fs::read(s.path).unwrap() == theirs);
    assert!(kept, "{:?}", store.copies());
    fs::remove_dir_all(folder).unwrap();
}
