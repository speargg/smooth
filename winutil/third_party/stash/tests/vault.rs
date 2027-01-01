//! The encrypted store: what's sealed comes back, what's damaged is noticed, and passwords can't be lost by saving.

use stash::{groups::Group, logins::*, otp::*, vault::*};
use std::{fs, path::PathBuf};
use zeroize::Zeroizing;

/// Made with the last version that had one part, from made-up data. The key is what it left on the PC.
const OLD: &[u8] = include_bytes!("data/from-sixer.vault");
const OLD_KEY: &str = "36bc34046fa20a13446aaed85143322a0c92881b0c6c0a67ce139cf018bb79be";
const HEADER: usize = 36;

fn old_key() -> Key {
    let bytes: Vec<u8> = (0..32).map(|i| u8::from_str_radix(&OLD_KEY[i * 2..i * 2 + 2], 16).unwrap()).collect();
    Zeroizing::new(bytes.try_into().unwrap())
}

fn contents() -> Contents {
    let account = Account::from_key("GitHub", "sam", "GEZDGNBVGY3TQOJQ").unwrap();
    let removed = vec![Account::from_key("Ünï & \"Co\"", "kate\n", "MFRGGZDFMZTWQ2LK").unwrap()];
    let groups = vec![Group { name: "Work".into(), colour: 2, members: [account.id()].into() }];
    let links = [(account.id(), Some("a login".into())), ("another code".into(), None)].into();
    Contents { uses: [(account.id(), 3)].into(), accounts: vec![account], groups, removed, links, logins: 0, saved: 0, logos: Vec::new() }
}

fn login(title: &str, password: &str) -> Login {
    let earlier = vec![Earlier { password: Zeroizing::new("before".into()), until: 5 }];
    let notes = Zeroizing::new("line one\r\nline \"two\"\t✓".into());
    Login { icon: None, id: Login::new_id().unwrap(), title: title.into(), username: "sam@example.com".into(), password: Zeroizing::new(password.into()), url: "https://example.com".into(), notes, changed: 9, earlier }
}

fn passwords() -> Passwords {
    let mut all = Passwords { logins: vec![login("Netflix", "pw é ✓ \\ \" \u{0} 🔑"), login("Example", "hunter2hunter2")], removed: vec![login("Gone", "x")], ..Default::default() };
    // The same every time, so two of these can be compared.
    for (i, login) in all.logins.iter_mut().chain(&mut all.removed).enumerate() {
        login.id = format!("id {i}");
    }
    all
}

/// A saved file, as the app makes one.
fn saved() -> (Vec<u8>, Lock) {
    let mut lock = Lock::new("correct horse").unwrap();
    let sealed = seal(&contents(), Some(&passwords()), &lock).unwrap();
    lock.keep(&sealed);
    (sealed.bytes, lock)
}

fn codes_length(bytes: &[u8]) -> usize {
    u32::from_le_bytes(bytes[HEADER..HEADER + 4].try_into().unwrap()) as usize
}

fn passwords_part(bytes: &[u8]) -> &[u8] {
    &bytes[HEADER + 4 + codes_length(bytes)..]
}

fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("store-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    folder
}

fn names(folder: &std::path::Path) -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir(folder).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    names.sort();
    names
}

fn wrong<T>(result: Result<T, OpenError>) -> OpenError {
    result.err().expect("this shouldn't have opened")
}

#[test]
fn round_trip() {
    let (bytes, lock) = saved();
    assert!(lock.has_passwords_key() && is_vault(&bytes) && !is_old(&bytes));
    for plain in ["GitHub", "GEZDGNBV", "Netflix", "hunter2", "accounts", "logins"] {
        assert!(!bytes.windows(plain.len()).any(|w| w == plain.as_bytes()), "{plain} can be read in the file");
    }
    let (codes, open_passwords, again) = open(&bytes, "correct horse").ok().unwrap();
    assert!(codes == Contents { logins: 2, ..contents() }, "the passwords are counted");
    assert!(open_passwords == passwords());
    assert!(again.has_passwords_key() && again.codes_key() == lock.codes_key());
    for password in ["wrong", "", "correct horse ", "Correct horse"] {
        assert_eq!(wrong(open(&bytes, password)), OpenError::WrongPassword);
    }
    // Neither part is ever sealed twice with the same nonce.
    let next = seal(&contents(), Some(&passwords()), &lock).unwrap().bytes;
    assert_eq!(next[..HEADER], bytes[..HEADER]);
    assert_ne!(next[HEADER + 4..HEADER + 28], bytes[HEADER + 4..HEADER + 28]);
    assert_ne!(passwords_part(&next)[..24], passwords_part(&bytes)[..24]);
    // The same password somewhere else gives other keys.
    assert_ne!(Lock::new("correct horse").unwrap().codes_key(), lock.codes_key());
}

#[test]
fn saving_codes_leaves_the_passwords_alone() {
    let (bytes, lock) = saved();
    let (mut codes, mut locked) = open_codes(&bytes, lock.codes_key().clone()).ok().unwrap();
    assert!(!locked.has_passwords_key() && codes.logins == 2);
    let mut file = bytes.clone();
    for round in 0..3 {
        codes.accounts.push(Account::from_key("New", &round.to_string(), "MFRGG").unwrap());
        let sealed = seal(&codes, None, &locked).unwrap();
        locked.keep(&sealed);
        file = sealed.bytes;
        assert_eq!(passwords_part(&file), passwords_part(&bytes));
    }
    let (after, kept, _) = open(&file, "correct horse").ok().unwrap();
    assert!(after == codes && kept == passwords());
    // The key for the codes can't write passwords, let alone read them.
    assert!(seal(&codes, Some(&passwords()), &locked).is_err());

    // The same with the passwords locked again after being open.
    let (codes, _, mut lock) = open(&file, "correct horse").ok().unwrap();
    assert_eq!(passwords_part(&seal(&codes, None, &lock).unwrap().bytes), passwords_part(&bytes));
    let sealed = seal(&codes, Some(&Passwords::default()), &lock).unwrap();
    // Not written yet, so the ones on disk still count.
    assert_eq!(passwords_part(&seal(&codes, None, &lock).unwrap().bytes), passwords_part(&bytes));
    lock.keep(&sealed);
    lock.forget_passwords_key();
    assert!(!lock.has_passwords_key() && seal(&codes, Some(&Passwords::default()), &lock).is_err());
    assert_eq!(passwords_part(&seal(&codes, None, &lock).unwrap().bytes), passwords_part(&sealed.bytes));
}

#[test]
fn passwords_cannot_be_lost_by_saving_too_early() {
    // A new password while the old passwords are locked: nobody can seal them again, so nothing is saved.
    let mut fresh = Lock::new("new password").unwrap();
    assert!(seal(&contents(), None, &fresh).is_err());
    assert!(seal(&Contents::default(), None, &fresh).is_err());
    // What another lock sealed is no use to this one.
    let (bytes, mut lock) = saved();
    let sealed = seal(&contents(), Some(&passwords()), &lock).unwrap();
    fresh.keep(&sealed);
    assert!(seal(&contents(), None, &fresh).is_err());
    // And an old lock won't write its earlier passwords over a file that has a new password.
    let renewed = seal(&contents(), Some(&passwords()), &fresh).unwrap();
    lock.keep(&renewed);
    assert!(seal(&contents(), None, &lock).is_err());
    fresh.keep(&renewed);
    let after = seal(&contents(), None, &fresh).unwrap().bytes;
    assert!(open(&after, "new password").ok().unwrap().1 == passwords());
    assert_eq!(wrong(open(&after, "correct horse")), OpenError::WrongPassword);
    assert!(open(&bytes, "correct horse").is_ok());
}

#[test]
fn damage_is_noticed_without_the_password() {
    let (bytes, lock) = saved();
    let key = lock.codes_key();
    for at in 0..bytes.len() {
        for bit in [1, 0x80] {
            let mut bad = bytes.clone();
            bad[at] ^= bit;
            assert!(open_codes(&bad, key.clone()).is_err(), "byte {at}");
        }
    }
    for length in 0..bytes.len() {
        assert!(open_codes(&bytes[..length], key.clone()).is_err(), "cut to {length}");
    }
    assert!(open_codes(&[&bytes[..], b"\0"].concat(), key.clone()).is_err());
    assert_eq!(wrong(open_codes(&bytes, Zeroizing::new([7; 32]))), OpenError::WrongPassword);
}

#[test]
fn damage_is_told_apart_from_a_wrong_password() {
    let (bytes, lock) = saved();
    for at in [HEADER + 40, bytes.len() - 20] {
        let mut bad = bytes.clone();
        bad[at] ^= 1;
        assert_eq!(wrong(open(&bad, "correct horse")), OpenError::Unreadable, "byte {at}");
    }
    for bad in [&bytes[..bytes.len() - 1], &bytes[..HEADER + 50], &bytes[..HEADER], &bytes[..10], b"hello", b""] {
        assert_eq!(wrong(open(bad, "correct horse")), OpenError::Unreadable);
    }

    // Parts moved around, or taken from another save of the same store.
    let other = seal(&contents(), Some(&Passwords::default()), &lock).unwrap().bytes;
    let (codes, hidden) = (&bytes[HEADER + 4..HEADER + 4 + codes_length(&bytes)], passwords_part(&bytes));
    let build = |a: &[u8], b: &[u8]| [&bytes[..HEADER], &(a.len() as u32).to_le_bytes(), a, b].concat();
    assert_eq!(build(codes, hidden), bytes);
    for mixed in [build(hidden, codes), build(codes, codes), build(hidden, hidden), build(codes, passwords_part(&other)), build(codes, b"")] {
        assert!(open(&mixed, "correct horse").is_err());
        assert!(open_codes(&mixed, lock.codes_key().clone()).is_err());
    }
    // A later version's file is from this app, but can't be opened by it.
    let mut later = bytes.clone();
    later[7] = 3;
    assert!(is_vault(&later) && !is_old(&later));
    assert_eq!(wrong(open(&later, "correct horse")), OpenError::Unreadable);
}

/// A tampered file mustn't tie up the machine, whichever format it's in.
#[test]
fn unreasonable_settings_are_refused() {
    let (bytes, lock) = saved();
    let start = std::time::Instant::now();
    for file in [&bytes[..], OLD] {
        for (at, value) in [(24, 1024 * 1024 + 1), (24, u32::MAX), (28, 33), (28, u32::MAX), (32, 17), (24, 0), (28, 0), (32, 0), (24, 7)] {
            let mut bad = file.to_vec();
            bad[at..at + 4].copy_from_slice(&u32::to_le_bytes(value));
            assert_eq!(wrong(open(&bad, "correct horse")), OpenError::Unreadable, "{value} at {at}");
            assert!(open_codes(&bad, lock.codes_key().clone()).is_err());
        }
    }
    assert!(start.elapsed().as_secs() < 2);
}

#[test]
fn mutated_files_never_crash_it() {
    let (bytes, lock) = saved();
    // A small generator, so a failure can be repeated.
    let mut state = 0x9e37_79b9_7f4a_7c15u64;
    let mut random = |below: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % below as u64) as usize
    };
    for round in 0..40_000 {
        let (source, password, key) = if round % 2 == 0 { (&bytes[..], "correct horse", lock.codes_key().clone()) } else { (OLD, "an old password", old_key()) };
        // The settings are left alone when the password is tried: working through them could take minutes.
        let full = round % 1000 < 2;
        let from = if full { HEADER } else { 0 };
        let mut bad = source.to_vec();
        for _ in 0..1 + random(4) {
            let at = from + random(bad.len() - from);
            match random(5) {
                0 => bad[at] = random(256) as u8,
                1 => bad.truncate(at.max(HEADER + 1)),
                2 => bad.insert(at, random(256) as u8),
                3 if bad.len() > HEADER + 1 => drop(bad.remove(at)),
                _ => bad[at] ^= 1 << random(8),
            }
        }
        if bad != source {
            assert!(!full || open(&bad, password).is_err(), "round {round}");
            assert!(open_codes(&bad, key).is_err(), "round {round}");
        }
    }
}

fn check_old(contents: &Contents) {
    let titles: Vec<_> = contents.accounts.iter().map(|a| (a.issuer.as_str(), a.name.as_str())).collect();
    assert_eq!(titles, [("GitHub", "sam@example.com"), ("Ünï & Co", "kate")]);
    assert_eq!(contents.accounts[0].code_at(59), "287082");
    assert_eq!((contents.accounts[1].kind, contents.accounts[1].pinned), (Kind::Counter { next: 7 }, true));
    assert_eq!((contents.removed.len(), contents.removed[0].issuer.as_str()), (1, "Old Shop"));
    assert_eq!((contents.groups[0].name.as_str(), contents.groups[0].colour, contents.groups[0].members.len()), ("Work", 3, 2));
    assert!(contents.uses.is_empty(), "these named sites");
    assert!(contents.links.is_empty());
}

#[test]
fn old_files_become_new_ones_with_the_password() {
    assert!(is_vault(OLD) && is_old(OLD));
    let (contents, none, mut lock) = open(OLD, "an old password").ok().unwrap();
    check_old(&contents);
    assert!(contents.logins == 0 && none == Passwords::default() && lock.has_passwords_key());
    assert_ne!(*lock.codes_key(), old_key());
    assert!(seal(&contents, None, &lock).is_err());
    let sealed = seal(&contents, Some(&passwords()), &lock).unwrap();
    lock.keep(&sealed);
    assert!(is_vault(&sealed.bytes) && !is_old(&sealed.bytes));
    assert_ne!(sealed.bytes[8..24], OLD[8..24], "a fresh salt");
    let (again, open_passwords, _) = open(&sealed.bytes, "an old password").ok().unwrap();
    check_old(&again);
    assert!(open_passwords == passwords());
    assert!(open_codes(&sealed.bytes, old_key()).is_err(), "the old key opens nothing new");
    assert_eq!(wrong(open(OLD, "wrong")), OpenError::WrongPassword);
}

#[test]
fn old_files_stay_old_without_the_password() {
    let (mut contents, mut lock) = open_codes(OLD, old_key()).ok().unwrap();
    check_old(&contents);
    assert!(!lock.has_passwords_key() && *lock.codes_key() == old_key());
    assert!(seal(&contents, Some(&Passwords::default()), &lock).is_err());
    contents.accounts.push(Account::from_key("Added", "", "MFRGG").unwrap());
    contents.uses.insert("some id".into(), 1);
    let mut bytes = Vec::new();
    for _ in 0..2 {
        let sealed = seal(&contents, None, &lock).unwrap();
        lock.keep(&sealed);
        bytes = sealed.bytes;
        assert!(is_old(&bytes) && bytes[..HEADER] == OLD[..HEADER]);
    }
    let (with_key, with_password) = (open_codes(&bytes, old_key()).ok().unwrap().0, open(&bytes, "an old password").ok().unwrap().0);
    assert!(with_key == contents && with_password == contents);
}

#[test]
fn saving_replaces_the_file() {
    let folder = folder("write");
    let path = folder.join("deep/vault.dat");
    write(&path, b"one").unwrap();
    fs::write(folder.join("deep/vault.tmp"), "someone else's").unwrap();
    write(&path, b"two").unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"two");
    assert_eq!(names(&folder.join("deep")), ["vault.dat", "vault.tmp"]);
    // It can't replace a folder, and leaves nothing behind when it fails.
    fs::create_dir_all(folder.join("deep/taken/x")).unwrap();
    assert!(write(&folder.join("deep/taken"), b"three").is_err());
    assert_eq!(names(&folder.join("deep")), ["taken", "vault.dat", "vault.tmp"]);
    assert!(matches!(read(&folder.join("missing")), Err(OpenError::Io(_))));
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn dates() {
    assert_eq!(date(0), "1970-01-01");
    assert_eq!(date(951_782_400), "2000-02-29");
    assert_eq!(date(1_798_250_000), "2026-12-26");
    assert_eq!(date(4_102_444_799), "2099-12-31");
}

/// How big the file is mustn't tell how long a password is, or that one was changed.
#[test]
fn sizes_say_little() {
    let lock = Lock::new("correct horse").unwrap();
    let size = |password: &str| seal(&contents(), Some(&Passwords { logins: vec![login("Example", password)], ..Default::default() }), &lock).unwrap().bytes.len();
    assert_eq!(size("a"), size("a much longer password than that"));
    assert_eq!((size("a") - HEADER - 4 - 2 * 40) % 1024, 0);
}

fn old_folder(folder: &std::path::Path) -> PathBuf {
    let old = folder.join("old");
    fs::create_dir_all(old.join("backups")).unwrap();
    for (name, bytes) in [("vault.sixer", OLD), ("this-pc.key", b"key"), ("settings.json", b"{}"), ("backups/codes 2026-12-24.sixer", OLD), ("backups/codes 2026-12-25.sixer", b"x")] {
        fs::write(old.join(name), bytes).unwrap();
    }
    old
}

#[test]
fn moving_in() {
    let folder = folder("adopt");
    let (old, new) = (old_folder(&folder), folder.join("a/new"));
    assert_eq!(adopt(&old, &new), Ok(true));
    assert_eq!(names(&new), ["backups", "settings.json", "this-pc.key", "vault.dat"]);
    assert_eq!(names(&new.join("backups")), ["codes 2026-12-24.sixer", "codes 2026-12-25.sixer"]);
    assert_eq!((fs::read(new.join("vault.dat")).unwrap(), fs::read(new.join("this-pc.key")).unwrap()), (OLD.to_vec(), b"key".to_vec()));
    assert_eq!(names(&old), ["backups", "settings.json", "this-pc.key", "vault.sixer"], "copied, not moved");
    // Once only: what's been saved since is never replaced.
    fs::write(new.join("vault.dat"), "newer").unwrap();
    fs::write(new.join("settings.json"), "newer").unwrap();
    assert_eq!(adopt(&old, &new), Ok(false));
    assert_eq!(fs::read(new.join("vault.dat")).unwrap(), b"newer");
    assert_eq!(fs::read(new.join("settings.json")).unwrap(), b"newer");

    // A vault that has gone missing since isn't replaced by the one from before it either.
    fs::remove_file(new.join("vault.dat")).unwrap();
    fs::write(new.join("backups/vault 2026-12-27.dat"), "newest").unwrap();
    assert_eq!(adopt(&old, &new), Err(MISSING.into()));
    assert!(!new.join("vault.dat").exists() && fs::read(new.join("settings.json")).unwrap() == b"newer");
    assert_eq!(adopt(&folder.join("nowhere"), &new), Err(MISSING.into()));

    assert_eq!(adopt(&folder.join("nowhere"), &folder.join("b")), Ok(false));
    assert!(!folder.join("b").exists());
    // Only the vault really matters.
    let bare = folder.join("bare");
    fs::create_dir_all(&bare).unwrap();
    fs::write(bare.join("vault.sixer"), OLD).unwrap();
    assert_eq!(adopt(&bare, &folder.join("c")), Ok(true));
    assert_eq!(names(&folder.join("c")), ["vault.dat"]);
    fs::write(bare.join("vault.sixer"), "damaged").unwrap();
    assert!(adopt(&bare, &folder.join("d")).is_err());
    assert!(!folder.join("d").exists());
    fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn moving_in_again_after_being_interrupted() {
    let folder = folder("interrupted");
    let old = old_folder(&folder);
    // However far the last attempt got, there's no vault yet, so everything is done again.
    let steps = ["settings.json", "this-pc.key", "backups/codes 2026-12-24.sixer", "backups/codes 2026-12-25.sixer.tmp", "vault.dat.tmp"];
    for reached in 0..=steps.len() {
        let new = folder.join(format!("new {reached}"));
        fs::create_dir_all(new.join("backups")).unwrap();
        for step in &steps[..reached] {
            let whole = fs::read(old.join(step)).unwrap_or(b"half a fi".to_vec());
            fs::write(new.join(step), whole).unwrap();
        }
        assert_eq!(adopt(&old, &new), Ok(true));
        assert_eq!(fs::read(new.join("vault.dat")).unwrap(), OLD);
        assert_eq!(names(&new), ["backups", "settings.json", "this-pc.key", "vault.dat"], "after {reached} steps");
        assert_eq!(names(&new.join("backups")), ["codes 2026-12-24.sixer", "codes 2026-12-25.sixer"], "after {reached} steps");
    }
    // If the vault itself can't be written, that's said, and the next try works.
    let new = folder.join("blocked");
    fs::create_dir_all(new.join("vault.dat.tmp/x")).unwrap();
    assert!(adopt(&old, &new).is_err());
    assert!(!new.join("vault.dat").exists());
    fs::remove_dir_all(new.join("vault.dat.tmp")).unwrap();
    assert_eq!(adopt(&old, &new), Ok(true));
    fs::remove_dir_all(&folder).unwrap();
}

/// Writes a file for tests/check_vault.py, which reads it with other people's code. `VAULT_SAMPLE=<path>` turns it on.
#[test]
fn sample_for_python() {
    let Some(path) = std::env::var_os("VAULT_SAMPLE") else { return };
    fs::write(path, saved().0).unwrap();
}
