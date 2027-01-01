//! Two or three devices with one letter between them.
use stash::{groups::Group, own, logins::{Login, Passwords}, otp::Account, step::{self, Notebook, Step, Trouble}, vault::{self, Contents, Lock}};
use std::collections::{BTreeMap, BTreeSet};
use zeroize::Zeroizing;

#[derive(Clone)]
struct Device {
    contents: Contents,
    open: Passwords,
    book: Notebook,
}

const T: u64 = 1_800_000_000_000;

impl Device {
    fn first() -> Self {
        Self { contents: Contents::default(), open: Passwords::default(), book: Notebook::new("the PC's").unwrap() }
    }
    fn beside(&self) -> Self {
        Self { contents: Contents::default(), open: Passwords::default(), book: Notebook::linked(&self.book.code(), "the PC's").unwrap() }
    }
    fn step(&mut self, file: &mut Option<Vec<u8>>, clock: u64) -> Step {
        let step = self.book.step(file.as_deref(), &mut self.contents, &mut self.open, clock).unwrap();
        if let Some(letter) = &step.letter {
            *file = Some(letter.clone());
        }
        step
    }
    fn add(&mut self, id: &str, password: &str) {
        self.open.logins.push(Login { id: id.into(), title: id.into(), username: "alex@example.com".into(), password: Zeroizing::new(password.into()), url: format!("{id}.example"), ..Default::default() });
    }
    fn login(&mut self, id: &str) -> &mut Login {
        self.open.logins.iter_mut().find(|l| l.id == id).unwrap()
    }
    fn remove(&mut self, id: &str) {
        let at = self.open.logins.iter().position(|l| l.id == id).unwrap();
        let gone = self.open.logins.remove(at);
        self.open.removed.insert(0, gone);
    }
    fn ids(&self) -> BTreeSet<String> {
        self.open.logins.iter().map(|l| l.id.clone()).collect()
    }
}

fn set(login: &mut Login, password: &str, now: u64) {
    login.set_password(Zeroizing::new(password.into()), now);
}

/// Without the order of the lists, which is each device's own.
fn sorted(d: &Device) -> (Contents, Passwords) {
    let (mut c, mut p) = (d.contents.clone(), d.open.clone());
    c.accounts.sort_by_key(Account::id);
    c.removed.sort_by_key(Account::id);
    c.groups.sort_by(|a, b| a.name.cmp(&b.name));
    p.logins.sort_by(|a, b| a.id.cmp(&b.id));
    p.removed.sort_by(|a, b| a.id.cmp(&b.id));
    p.logos_gone.sort();
    (c, p)
}

fn same(a: &Device, b: &Device) {
    let (a, b) = (sorted(a), sorted(b));
    assert!(a.0 == b.0, "codes, groups or links differ");
    assert!(a.1 == b.1, "logins differ");
}

fn pair() -> (Device, Device, Option<Vec<u8>>) {
    let mut pc = Device::first();
    pc.add("github", "one");
    pc.add("netflix", "two");
    pc.contents.accounts.push(Account::from_key("GitHub", "alex", "JBSWY3DPEHPK3PXP").unwrap());
    let mut phone = pc.beside();
    let mut file = None;
    pc.step(&mut file, T);
    assert!(phone.step(&mut file, T + 1000).changed);
    same(&pc, &phone);
    (pc, phone, file)
}

#[test]
fn a_new_phone_gets_everything_and_then_it_is_quiet() {
    let (mut pc, mut phone, mut file) = pair();
    // It only hears that the phone is there.
    assert_eq!(pc.step(&mut file, T + 4000), Step { noted: true, ..Step::default() });
    for n in 0..3 {
        let clock = T + 5000 + n * 1000;
        assert_eq!(phone.step(&mut file, clock), Step::default());
        assert_eq!(pc.step(&mut file, clock), Step::default());
    }
}

#[test]
fn changes_go_both_ways() {
    let (mut pc, mut phone, mut file) = pair();
    phone.add("spotify", "three");
    set(pc.login("netflix"), "new", T / 1000 + 5);
    phone.step(&mut file, T + 5000);
    pc.step(&mut file, T + 6000);
    phone.step(&mut file, T + 7000);
    same(&pc, &phone);
    assert_eq!(phone.login("netflix").password.as_str(), "new");
    assert_eq!(phone.login("netflix").earlier[0].password.as_str(), "two");
    assert_eq!(pc.login("spotify").password.as_str(), "three");
}

#[test]
fn both_change_one_password_at_once() {
    let (mut pc, mut phone, mut file) = pair();
    set(pc.login("github"), "from the pc", T / 1000 + 5);
    set(phone.login("github"), "from the phone", T / 1000 + 9);
    // Neither had heard of the other when it was changed.
    pc.step(&mut None, T + 5000);
    phone.step(&mut file, T + 9000);
    assert_eq!(pc.step(&mut file, T + 10_000).both, ["github"]);
    phone.step(&mut file, T + 11_000);
    same(&pc, &phone);
    let login = pc.login("github");
    assert_eq!(login.password.as_str(), "from the phone");
    let earlier: Vec<&str> = login.earlier.iter().map(|e| e.password.as_str()).collect();
    assert_eq!(earlier, ["from the pc", "one"]);
    // The next change settles it, and still nothing's lost.
    set(pc.login("github"), "third", T / 1000 + 20);
    pc.step(&mut file, T + 20_000);
    assert!(phone.step(&mut file, T + 21_000).both.is_empty());
    same(&pc, &phone);
    let all: BTreeSet<&str> = phone.login("github").earlier.iter().map(|e| e.password.as_str()).collect();
    assert_eq!(all, BTreeSet::from(["one", "from the pc", "from the phone"]));
}

#[test]
fn notes_from_both_are_kept_and_other_fields_do_not_mix() {
    let (mut pc, mut phone, mut file) = pair();
    pc.login("github").notes = Zeroizing::new("codes: 1 2 3".into());
    phone.login("github").notes = Zeroizing::new("PIN 99".into());
    phone.login("github").title = "GitHub work".into();
    pc.step(&mut None, T + 5000);
    phone.step(&mut file, T + 6000);
    pc.step(&mut file, T + 7000);
    phone.step(&mut file, T + 8000);
    same(&pc, &phone);
    assert_eq!(pc.login("github").notes.as_str(), "codes: 1 2 3\n\nPIN 99");
    assert_eq!(pc.login("github").title, "GitHub work");
    // Taking notes away isn't undone by that.
    pc.login("github").notes = Zeroizing::default();
    pc.step(&mut file, T + 9000);
    phone.step(&mut file, T + 9500);
    assert!(phone.login("github").notes.is_empty());
}

#[test]
fn removed_here_and_changed_there_stays() {
    let (mut pc, mut phone, mut file) = pair();
    pc.remove("github");
    pc.step(&mut None, T + 5000);
    phone.login("github").username = "sam".into();
    phone.step(&mut file, T + 4000);
    pc.step(&mut file, T + 6000);
    phone.step(&mut file, T + 7000);
    same(&pc, &phone);
    assert_eq!(pc.login("github").username, "sam");
    // Without a change there, it goes to the bin on both.
    pc.remove("netflix");
    pc.step(&mut file, T + 8000);
    phone.step(&mut file, T + 9000);
    assert_eq!(phone.open.removed.len(), 1);
    same(&pc, &phone);
    // And once the bin is emptied it's gone, and doesn't come back.
    phone.open.removed.clear();
    phone.step(&mut file, T + 10_000);
    pc.step(&mut file, T + 11_000);
    assert!(pc.open.removed.is_empty());
    same(&pc, &phone);
}

#[test]
fn an_old_copy_put_back_does_not_take_the_rest_away() {
    let (mut pc, mut phone, mut file) = pair();
    let old = pc.clone();
    phone.add("spotify", "three");
    phone.step(&mut file, T + 5000);
    pc.step(&mut file, T + 6000);
    // Only the store is put back, then the board beside it as well.
    pc.contents = old.contents.clone();
    pc.open = old.open.clone();
    assert!(pc.step(&mut file, T + 7000).changed);
    assert!(pc.ids().contains("spotify"));
    pc = old;
    set(pc.login("netflix"), "after", T / 1000 + 8);
    pc.step(&mut file, T + 8000);
    phone.step(&mut file, T + 9000);
    same(&pc, &phone);
    assert!(phone.ids().contains("spotify"));
    assert_eq!(phone.login("netflix").password.as_str(), "after");
}

#[test]
fn an_old_letter_changes_nothing() {
    let (mut pc, mut phone, mut file) = pair();
    let old = file.clone();
    set(pc.login("github"), "new", T / 1000 + 5);
    pc.step(&mut file, T + 5000);
    phone.step(&mut file, T + 6000);
    let step = phone.step(&mut old.clone(), T + 7000);
    assert!(!step.changed && step.letter.is_some());
    assert_eq!(phone.login("github").password.as_str(), "new");
}

#[test]
fn a_phone_that_began_with_a_copy_of_the_store() {
    let mut pc = Device::first();
    pc.add("github", "old");
    pc.login("github").changed = 100;
    let mut phone = pc.beside();
    (phone.contents, phone.open) = (pc.contents.clone(), pc.open.clone());
    // Changed on the PC after the copy was made. The phone is linked later, but that doesn't make its password newer.
    set(pc.login("github"), "new", 200);
    let mut file = None;
    pc.step(&mut file, T);
    phone.step(&mut file, T + 1000);
    pc.step(&mut file, T + 2000);
    same(&pc, &phone);
    assert_eq!(phone.login("github").password.as_str(), "new");
    assert_eq!(phone.open.logins.len(), 1);
}

#[test]
fn groups_and_links() {
    let (mut pc, mut phone, mut file) = pair();
    let code = pc.contents.accounts[0].id();
    pc.contents.groups.push(Group { name: "Work".into(), colour: 3, members: BTreeSet::from(["github".into()]) });
    pc.contents.links = BTreeMap::from([(code.clone(), Some("github".into()))]);
    pc.step(&mut file, T + 5000);
    phone.step(&mut file, T + 6000);
    same(&pc, &phone);
    // Each puts another one in at the same time.
    pc.contents.groups[0].members.insert("netflix".into());
    phone.contents.groups[0].members.insert(code.clone());
    phone.contents.links.insert(code, None);
    pc.step(&mut None, T + 7000);
    phone.step(&mut file, T + 8000);
    pc.step(&mut file, T + 9000);
    phone.step(&mut file, T + 10_000);
    same(&pc, &phone);
    assert_eq!(pc.contents.groups[0].members.len(), 3);
    pc.contents.groups[0].members.remove("github");
    pc.step(&mut file, T + 11_000);
    phone.step(&mut file, T + 12_000);
    same(&pc, &phone);
    assert_eq!(phone.contents.groups[0].members.len(), 2);
    phone.contents.groups.clear();
    phone.step(&mut file, T + 13_000);
    pc.step(&mut file, T + 14_000);
    assert!(pc.contents.groups.is_empty());
}

#[test]
fn a_letter_gives_nothing_away_and_cannot_be_changed() {
    let (pc, phone, file) = pair();
    let letter = file.unwrap();
    for word in ["github", "netflix", "alex", "JBSWY3DP", "one"] {
        assert!(!letter.windows(word.len()).any(|w| w == word.as_bytes()));
    }
    assert_eq!((letter.len() - 32 - 16) % 4096, 0);
    let refused = |bytes: &[u8]| {
        let mut d = phone.clone();
        let out = d.book.step(Some(bytes), &mut d.contents, &mut d.open, T + 5000);
        same(&d, &phone);
        out.err()
    };
    for at in (0..letter.len()).step_by(97).chain(0..60) {
        let mut bent = letter.clone();
        bent[at] ^= 1;
        assert!(refused(&bent).is_some());
    }
    for length in [0, 5, 8, 31, 40, letter.len() - 1] {
        assert_eq!(refused(&letter[..length]), Some(Trouble::NotOurs));
    }
    let mut later = letter.clone();
    later[7] = 2;
    assert_eq!(refused(&later), Some(Trouble::Newer));
    // Someone else's.
    let mut stranger = Device::first();
    assert!(stranger.book.step(Some(&letter), &mut stranger.contents, &mut stranger.open, T).is_err());
    assert_ne!(*pc.book.code(), *stranger.book.code());
    assert!(Notebook::linked("https://example.com", "x").is_err() && Notebook::linked("stash:step?abc", "x").is_err());
}

#[test]
fn the_notebook_needs_the_master_password() {
    let (pc, ..) = pair();
    let lock = Lock::new("made up").unwrap();
    let key = lock.key_for(step::FOR).unwrap();
    let bytes = pc.book.seal(&key).unwrap();
    assert!(Notebook::open(&key, &bytes).is_ok());
    assert!(Notebook::open(&Lock::new("made up").unwrap().key_for(step::FOR).unwrap(), &bytes).is_err());
    let mut locked = lock.clone();
    locked.forget_passwords_key();
    assert!(locked.key_for(step::FOR).is_none() && locked.keys().is_none());
}

#[test]
fn a_finger_opens_the_same_store() {
    let (pc, ..) = pair();
    let mut lock = Lock::new("made up").unwrap();
    let sealed = vault::seal(&pc.contents, Some(&pc.open), &lock).unwrap();
    lock.keep(&sealed);
    let (codes, passwords) = lock.keys().unwrap();
    let (contents, open, again) = vault::open_with(&sealed.bytes, codes.clone(), passwords.clone()).unwrap();
    assert!(open == pc.open && contents.accounts == pc.contents.accounts && again.has_passwords_key());
    assert!(vault::open_with(&sealed.bytes, passwords.clone(), codes.clone()).is_err());
    assert!(vault::open_with(&sealed.bytes, codes, Zeroizing::new([7; 32])).is_err());
}

/// Three devices do anything they like in any order, with a file that's sometimes old, sometimes written over by another
/// and sometimes not there at all.
#[test]
fn whatever_happens_they_agree_and_nothing_is_lost() {
    for seed in 0..60u64 {
        let mut dice = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        let mut roll = |n: u64| {
            dice ^= dice << 13;
            dice ^= dice >> 7;
            dice ^= dice << 17;
            (dice >> 11) % n
        };
        let mut all = vec![Device::first()];
        all[0].add("first", "p");
        all.push(all[0].beside());
        all.push(all[0].beside());
        let mut file: Option<Vec<u8>> = None;
        let mut old: Vec<Option<Vec<u8>>> = vec![None];
        let (mut binned, mut added, mut thrown) = (BTreeSet::new(), BTreeSet::from(["first".to_owned()]), BTreeSet::new());
        let mut last: Vec<(String, String)> = Vec::new();
        for n in 0..70u64 {
            // Their clocks don't agree either.
            let who = roll(3) as usize;
            let clock = T + n * 1000 + who as u64 * 40_000;
            let d = &mut all[who];
            let some = |d: &Device, x: u64| d.open.logins.get(x as usize % d.open.logins.len().max(1)).map(|l| l.id.clone());
            match roll(10) {
                0 | 1 => {
                    let id = format!("l{n}");
                    d.add(&id, &format!("p{n}"));
                    added.insert(id);
                }
                2 | 3 => if let Some(id) = some(d, roll(99)) {
                    let new = format!("p{n}");
                    set(d.login(&id), &new, clock / 1000);
                    last.push((id, new));
                },
                4 => if let Some(id) = some(d, roll(99)) {
                    d.remove(&id);
                    binned.insert(id);
                },
                5 => if !d.open.removed.is_empty() {
                    let back = d.open.removed.remove(0);
                    d.open.logins.push(back);
                },
                9 => if let Some(gone) = d.open.removed.pop() {
                    thrown.insert(gone.id);
                },
                6 => d.contents.accounts.push(Account::from_key(&format!("site{n}"), "alex", &stash::otp::base32_encode(&n.to_le_bytes())).unwrap()),
                _ => {}
            }
            let mut read = match roll(6) {
                0 => None,
                1 => old[roll(old.len() as u64) as usize].clone(),
                _ => file.clone(),
            };
            let step = d.step(&mut read, clock);
            if step.letter.is_some() && roll(5) > 0 {
                file = read;
                old.push(file.clone());
            }
        }
        for round in 0..3 {
            for d in &mut all {
                d.step(&mut file, T + 500_000 + round * 1000);
            }
        }
        same(&all[0], &all[1]);
        same(&all[1], &all[2]);
        let d = &all[0];
        let there: BTreeSet<String> = d.open.logins.iter().chain(&d.open.removed).map(|l| l.id.clone()).collect();
        assert!(there.is_subset(&added) && added.difference(&there).all(|id| thrown.contains(id)), "seed {seed}");
        assert!(added.difference(&binned).all(|id| d.ids().contains(id)), "seed {seed}");
        for (id, password) in last {
            // Whoever threw it out for good meant what they knew of it.
            if thrown.contains(&id) {
                continue;
            }
            let Some(login) = d.open.logins.iter().chain(&d.open.removed).find(|l| l.id == id) else { continue };
            assert!(login.password.as_str() == password || login.earlier.iter().any(|e| e.password.as_str() == password) || login.earlier.len() >= 12, "seed {seed}: {id} lost {password}");
        }
        for d in &mut all {
            assert_eq!(d.step(&mut file, T + 900_000).letter, None);
        }
    }
}

#[test]
fn a_picture_of_the_code_opens_nothing() {
    let mut pc = Notebook::new("the PC's").unwrap();
    pc.settle("this pc", "this pc", "pc", T / 1000).unwrap();
    let (mut contents, mut open) = (Contents::default(), Passwords::default());
    let letter = pc.step(None, &mut contents, &mut open, 1_000).unwrap().letter.unwrap();
    // The code and the file, without the password. Then the password and the file, with another code.
    assert!(!Notebook::linked(&pc.code(), "The PC's").unwrap().reads(&letter).unwrap());
    assert!(!Notebook::linked(&pc.code(), "").unwrap().reads(&letter).unwrap());
    let again = Notebook::new("the PC's").unwrap();
    assert!(!Notebook::linked(&again.code(), "the PC's").unwrap().reads(&letter).unwrap());
    assert!(Notebook::linked(&pc.code(), "the PC's").unwrap().reads(&letter).unwrap());
    assert!(pc.takes("the PC's") && !pc.takes("newer"));
    // Not even in the code itself. Two letters alone can be there by chance.
    assert!(!pc.code().to_uppercase().contains("THEPC") && pc.code().len() < 60);
}

#[test]
fn a_lost_phone_reads_nothing_new() {
    let (mut pc, mut file) = (Device::first(), None);
    pc.add("a", "one");
    pc.step(&mut file, T);
    let first = file.clone().unwrap();
    let mut lost = pc.beside();
    lost.step(&mut file, T);
    // The PC lets go of it and links a new one.
    pc.book = Notebook::new("the PC's").unwrap();
    let mut file = None;
    set(pc.login("a"), "two", T / 1000 + 5);
    pc.step(&mut file, T + 5_000);
    assert!(!lost.book.reads(file.as_ref().unwrap()).unwrap());
    let mut new = pc.beside();
    new.step(&mut file, T + 6_000);
    assert_eq!(new.login("a").password.as_str(), "two");
    assert!(!new.book.reads(&first).unwrap());
}

#[test]
fn moved_to_a_new_computer() {
    let (mut old, mut file) = (Device::first(), None);
    old.book.settle("old pc", "old pc", "pc", T / 1000).unwrap();
    old.add("a", "one");
    old.step(&mut file, T);
    // Everything is copied over, and then both are used, each without having heard of the other. The new one's clock is ahead.
    let mut new = old.clone();
    new.book.settle("new pc", "new pc", "pc", T / 1000).unwrap();
    set(old.login("a"), "from the old", T / 1000 + 5);
    old.step(&mut None, T + 5_000);
    set(new.login("a"), "from the new", T / 1000 + 9);
    new.step(&mut file, T + 9_000);
    old.step(&mut file, T + 10_000);
    new.step(&mut file, T + 11_000);
    for one in [&mut old, &mut new] {
        assert_eq!(one.login("a").password.as_str(), "from the new");
        assert!(one.login("a").earlier.iter().any(|earlier| earlier.password.as_str() == "from the old"), "a change was lost");
    }
}

// ---------------------------------------------------------------- what a second look at all this found

fn passwords_of(login: &Login) -> BTreeSet<String> {
    login.earlier.iter().map(|one| one.password.to_string()).chain([login.password.to_string()]).collect()
}

#[test]
fn a_new_master_password_cuts_off_the_old_one_and_linking_again_undoes_nothing() {
    let (mut pc, mut phone, mut file) = pair();
    for id in ["a", "b", "c"] {
        pc.add(id, "x");
    }
    pc.step(&mut file, T + 2_000);
    phone.step(&mut file, T + 3_000);
    pc.remove("a");
    pc.step(&mut file, T + 4_000);
    phone.step(&mut file, T + 5_000);
    // Someone has the notebook from before and the old password.
    let lock = Lock::new("the PC's").unwrap();
    let stolen = pc.book.seal(&lock.key_for(step::FOR).unwrap()).unwrap();
    pc.book.again("the newer").unwrap();
    let mut file = None;
    pc.remove("b");
    pc.remove("c");
    pc.step(&mut file, T + 6_000);
    pc.open.removed.retain(|one| one.id != "c");
    pc.login("github").username = "newer on the PC".into();
    pc.step(&mut file, T + 7_000);
    let thief = Notebook::open(&lock.key_for(step::FOR).unwrap(), &stolen).unwrap();
    assert!(!thief.reads(file.as_ref().unwrap()).unwrap() && !phone.book.reads(file.as_ref().unwrap()).unwrap());
    // The phone changed something too before it's linked again.
    set(phone.login("netflix"), "on the phone", T / 1000 + 8);
    phone.book = phone.book.relinked(&pc.book.code(), "the newer").unwrap();
    phone.step(&mut file, T + 9_000);
    pc.step(&mut file, T + 10_000);
    same(&pc, &phone);
    assert_eq!(pc.ids(), BTreeSet::from(["github".into(), "netflix".into()]));
    assert_eq!(pc.open.removed.iter().map(|one| one.id.as_str()).collect::<BTreeSet<_>>(), BTreeSet::from(["a", "b"]));
    assert_eq!(pc.login("github").username, "newer on the PC");
    assert_eq!(pc.login("netflix").password.as_str(), "on the phone");
    assert_eq!(pc.step(&mut file, T + 11_000).letter, None);
}

#[test]
fn two_with_one_name_lose_nothing() {
    let (mut pc, mut phone, mut file) = pair();
    pc.book.settle("home", "PC", "pc", T / 1000).unwrap();
    pc.step(&mut file, T + 2_000);
    // The disk was cloned, so nothing tells them apart. Both change something before either looks.
    let mut clone = pc.clone();
    clone.book.settle("home", "PC", "pc", T / 1000).unwrap();
    set(pc.login("github"), "from one", T / 1000 + 5);
    pc.login("netflix").username = "one".into();
    pc.step(&mut None, T + 5_000);
    set(clone.login("github"), "from the other", T / 1000 + 9);
    clone.add("new", "x");
    clone.step(&mut file, T + 9_000);
    for round in 0..3 {
        for d in [&mut pc, &mut clone, &mut phone] {
            d.step(&mut file, T + 10_000 + round * 1000);
        }
    }
    same(&pc, &clone);
    same(&pc, &phone);
    let all = passwords_of(pc.login("github"));
    assert!(all.contains("from one") && all.contains("from the other") && pc.ids().contains("new"), "{all:?}");
    assert_eq!(pc.login("netflix").username, "one");
    assert_eq!(pc.step(&mut file, T + 20_000).letter, None);
}

#[test]
fn an_old_notebook_comes_back_and_the_clock_was_ahead() {
    let (mut pc, mut phone, mut file) = pair();
    pc.add("bye", "x");
    pc.step(&mut file, T + 2_000);
    let old = pc.clone();
    pc.remove("bye");
    set(pc.login("github"), "ahead", T / 1000 + 86_400);
    pc.step(&mut file, T + 86_400_000);
    phone.step(&mut file, T + 20_000);
    // Everything here goes back to how it was, and the clock is right again.
    pc = old;
    set(pc.login("github"), "after", T / 1000 + 30);
    pc.step(&mut file, T + 30_000);
    phone.step(&mut file, T + 31_000);
    same(&pc, &phone);
    let all = passwords_of(phone.login("github"));
    assert!(all.contains("after") && all.contains("ahead"), "{all:?}");
    // It's an older copy of itself, not another one, so what was removed stays removed.
    assert!(!pc.ids().contains("bye"));
}

#[test]
fn what_a_later_version_adds_is_left_alone() {
    let (mut pc, mut phone, mut file) = pair();
    // A later Stash in the phone's place: a new field for a login, and then a new kind of code.
    let change = |phone: &mut Device, item: &str, field: &str, what: serde_json::Value, n: u64| {
        let mut json = serde_json::to_value(&phone.book).unwrap();
        let me = json["me"].as_str().unwrap().to_owned();
        let field = &mut json["board"]["items"][item]["fields"][field];
        let mut seen = field["seen"].as_object().cloned().unwrap_or_default();
        seen.insert(me.clone(), n.into());
        *field = serde_json::json!({"seen": seen, "now": [{"by": me, "n": n, "at": T / 1000 + 5, "what": what}]});
        phone.book = serde_json::from_value(json).unwrap();
    };
    change(&mut phone, "login:github", "passkey", "precious".into(), T + 5_000);
    phone.step(&mut file, T + 6_000);
    pc.login("github").username = "changed here".into();
    pc.step(&mut file, T + 7_000);
    pc.step(&mut file, T + 8_000);
    let there = serde_json::to_value(&pc.book).unwrap();
    assert_eq!(there["board"]["items"]["login:github"]["fields"]["passkey"]["now"][0]["what"], "precious");

    let code = format!("code:{}", pc.contents.accounts[0].id());
    // The phone's own store has no such code, as this version couldn't hold it.
    let mut later = phone.clone();
    change(&mut later, &code, "kind", serde_json::json!({"Motp": {"pin": 1}}), T + 9_000);
    let mut json = serde_json::to_value(&later.book).unwrap();
    json["me"] = "a later one".into();
    let board: step::Board = serde_json::from_value(json["board"].take()).unwrap();
    let letter = later.book.letter_of(&board).unwrap();
    let before = pc.clone();
    assert_eq!(pc.book.step(Some(&letter), &mut pc.contents, &mut pc.open, T + 10_000), Err(Trouble::Newer));
    assert!(pc.contents == before.contents && pc.open == before.open);
    assert_eq!(serde_json::to_value(&pc.book).unwrap(), serde_json::to_value(&before.book).unwrap());
}

#[test]
fn thrown_out_before_the_next_look_and_right_away_gone_from_the_file() {
    let (mut pc, mut phone, mut file) = pair();
    pc.remove("github");
    assert!(pc.book.note(&pc.contents, &pc.open, T + 5_000).unwrap());
    pc.open.removed.clear();
    assert!(pc.book.note(&pc.contents, &pc.open, T + 6_000).unwrap());
    assert!(!pc.book.note(&pc.contents, &pc.open, T + 7_000).unwrap());
    assert!(!serde_json::to_string(&pc.book).unwrap().contains("\"one\""));
    pc.step(&mut file, T + 8_000);
    phone.step(&mut file, T + 9_000);
    for d in [&mut pc, &mut phone] {
        d.step(&mut file, T + 10_000);
        assert!(!d.ids().contains("github") && d.open.removed.is_empty() && !serde_json::to_string(&d.book).unwrap().contains("\"one\""));
    }
    // One that was changed on the phone meanwhile is kept, whole.
    pc.remove("netflix");
    pc.book.note(&pc.contents, &pc.open, T + 11_000).unwrap();
    pc.open.removed.clear();
    set(phone.login("netflix"), "changed meanwhile", T / 1000 + 12);
    pc.step(&mut file, T + 12_000);
    phone.step(&mut file, T + 13_000);
    pc.step(&mut file, T + 14_000);
    same(&pc, &phone);
    let netflix = pc.login("netflix");
    assert_eq!((netflix.password.as_str(), netflix.username.as_str()), ("changed meanwhile", "alex@example.com"));
}

#[test]
fn an_older_store_that_got_there_by_itself() {
    let (mut pc, mut phone, mut file) = pair();
    let old = pc.clone();
    phone.contents.groups.push(Group { name: "Work".into(), colour: 1, members: BTreeSet::from(["github".into()]) });
    phone.login("github").notes = Zeroizing::new("written on the phone".into());
    phone.login("netflix").username = "newer".into();
    phone.step(&mut file, T + 5_000);
    pc.step(&mut file, T + 6_000);
    pc.add("on the pc", "x");
    pc.book.note(&pc.contents, &pc.open, T + 7_000).unwrap();
    (pc.contents, pc.open) = (old.contents, old.open);
    assert!(pc.book.renew(&mut pc.contents, &mut pc.open, T + 8_000).unwrap());
    pc.step(&mut file, T + 9_000);
    phone.step(&mut file, T + 10_000);
    same(&pc, &phone);
    assert!(pc.ids().contains("on the pc") && pc.contents.groups.len() == 1 && pc.login("github").notes.as_str() == "written on the phone" && pc.login("netflix").username == "newer");
}

fn drawn(shade: u8, name: &str) -> own::Logo {
    own::Logo::drawn(&image::RgbaImage::from_fn(80, 80, |x, _| image::Rgba([x as u8, shade, 90, 255])), name).unwrap()
}

#[test]
fn quiet_after_a_logo_was_removed() {
    let (mut pc, mut phone, mut file) = pair();
    let logo = drawn(10, "github");
    assert!(own::add(&mut pc.contents, Some(&mut pc.open), logo.clone()));
    pc.step(&mut file, T + 100_000);
    phone.step(&mut file, T + 101_000);
    own::remove(&mut phone.contents, Some(&mut phone.open), &logo.id);
    for n in 0..3 {
        phone.step(&mut file, T + 200_000 + n * 2000);
        pc.step(&mut file, T + 201_000 + n * 2000);
    }
    assert!(pc.open.logos.is_empty());
    let kept = file.clone();
    for n in 0..6 {
        let time = T + 300_000 + n * 60_000;
        assert!(phone.step(&mut file, time).letter.is_none() && pc.step(&mut file, time + 1).letter.is_none());
    }
    assert!(file == kept);
}

#[test]
fn a_logo_picked_here_while_it_is_removed_there_stays() {
    let (mut pc, mut phone, mut file) = pair();
    let logo = drawn(20, "somewhere");
    assert!(own::add(&mut pc.contents, Some(&mut pc.open), logo.clone()));
    pc.step(&mut file, T + 100_000);
    phone.step(&mut file, T + 101_000);
    own::remove(&mut pc.contents, Some(&mut pc.open), &logo.id);
    phone.login("netflix").icon = Some(format!("{}{}", own::KEPT, logo.id));
    pc.step(&mut file, T + 200_000);
    phone.step(&mut file, T + 201_000);
    pc.step(&mut file, T + 202_000);
    for device in [&pc, &phone] {
        assert!(device.open.logos.iter().any(|kept| kept.id == logo.id));
    }
}

#[test]
fn logos_come_along_with_a_copy() {
    let (mut contents, mut open) = (Contents::default(), Passwords::default());
    let (used, not) = (drawn(30, "a"), drawn(40, "b"));
    open.logos_gone = vec![used.id.clone(), not.id.clone()];
    open.logins.push(Login { id: "x".into(), icon: Some(format!("{}{}", own::KEPT, used.id)), ..Default::default() });
    own::bring(&mut contents, &mut open, &[drawn(50, "c"), used.clone(), not]);
    assert_eq!(open.logos.iter().map(|logo| logo.name.as_str()).collect::<Vec<_>>(), ["c", "a"]);
}
