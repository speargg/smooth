//! What someone with a copy of the file could try. Made-up data only.

use stash::{logins::*, otp::*, vault::*};
use std::{collections::HashSet, fs, path::PathBuf};
use zeroize::Zeroizing;

const MASTER: &str = "Purple-Kettle 47 über Mond";
/// Each of these is in the store once, and none of it may be seen from outside.
const WORDS: [&str; 6] = ["Lantern-Bank", "river.fox@example.com", "Zq7#mossy-Password-19", "https://lantern-bank.test/door", "the spare key is under the pot", "JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP"];
const HEADER: usize = 36;

fn store() -> (Contents, Passwords) {
    let login = Login {
        id: "a1".into(), title: WORDS[0].into(), username: WORDS[1].into(), password: Zeroizing::new(WORDS[2].into()), url: WORDS[3].into(),
        notes: Zeroizing::new(WORDS[4].into()), ..Default::default()
    };
    (Contents { accounts: vec![Account::from_key(WORDS[0], WORDS[1], WORDS[5]).unwrap()], ..Default::default() }, Passwords { logins: vec![login], ..Default::default() })
}

fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    bytes.chunks(3).map(|three| {
        let n = three.iter().fold(0u32, |all, b| all << 8 | u32::from(*b)) << (8 * (3 - three.len()));
        (0..=three.len()).map(|i| LETTERS[(n >> (18 - 6 * i)) as usize & 63] as char).collect::<String>()
    }).collect()
}

/// Whether any stretch of eight letters of it is there, plain, as Windows writes text, in hex or in base64.
fn shows(bytes: &[u8], word: &str) -> bool {
    let pieces: HashSet<Vec<u8>> = word.as_bytes().windows(8).map(<[u8]>::to_vec).collect();
    let wide: Vec<u8> = word.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let hex: String = word.bytes().map(|b| format!("{b:02x}")).collect();
    let has = |needle: &[u8]| bytes.windows(needle.len()).any(|w| w == needle);
    bytes.windows(8).any(|w| pieces.contains(w)) || has(&wide[..16]) || has(&hex.as_bytes()[..16]) || has(&base64(word.as_bytes()).as_bytes()[..10])
}

fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("attack-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);
    folder
}

fn every_file(folder: &std::path::Path) -> Vec<PathBuf> {
    fs::read_dir(folder).unwrap().map(|e| e.unwrap().path()).flat_map(|p| if p.is_dir() { every_file(&p) } else { vec![p] }).collect()
}

#[test]
fn nothing_readable_is_in_any_file() {
    let at = folder("plain");
    let (mut contents, passwords) = store();
    assert!(shows(&serde_json::to_vec(&passwords).unwrap(), WORDS[2]), "it does see it");
    let mut lock = Lock::new(MASTER).unwrap();
    for day in 0..3 {
        save(&at, &mut contents, Some(&passwords), &mut lock, 1_798_300_000 + day * 86_400).unwrap();
    }
    let files = every_file(&at);
    assert!(files.len() >= 4, "{files:?}");
    for file in files {
        let bytes = fs::read(&file).unwrap();
        for word in WORDS.iter().chain([&MASTER, &"password", &"accounts"]) {
            assert!(!shows(&bytes, word), "{word} in {}", file.display());
        }
    }
    let _ = fs::remove_dir_all(at);
}

#[test]
fn passwords_that_are_nearly_right() {
    let (contents, passwords) = store();
    let bytes = seal(&contents, Some(&passwords), &Lock::new(MASTER).unwrap()).unwrap().bytes;
    assert!(open(&bytes, MASTER).is_ok());
    let upper = MASTER.to_uppercase();
    let lower = MASTER.to_lowercase();
    let more = [format!("{MASTER} "), format!(" {MASTER}"), format!("{MASTER}\0"), format!("{MASTER}{MASTER}"), MASTER.replace('ü', "u\u{308}"), MASTER.replace('ü', "u"), MASTER.replace('-', " "), MASTER.chars().rev().collect()];
    let cut = &MASTER[..MASTER.len() - 1];
    let mut all: Vec<String> = [&upper, &lower, cut, &MASTER[1..], "", " ", "password", "vault codes"].map(str::to_owned).into();
    all.extend(more);
    // One letter different, at each place.
    for i in 0..MASTER.chars().count() {
        all.push(MASTER.chars().enumerate().map(|(n, c)| if n == i { if c == 'x' { 'y' } else { 'x' } } else { c }).collect());
    }
    for guess in all {
        assert!(matches!(open(&bytes, &guess), Err(OpenError::WrongPassword)), "{guess:?}");
    }
}

/// With the right password, so that nothing but the seal can say no. Every byte of the file, apart from the memory and time it asks for.
#[test]
#[ignore = "opening it thousands of times takes minutes"]
fn any_changed_byte_is_noticed_with_the_right_password() {
    let (contents, passwords) = store();
    let bytes = seal(&contents, Some(&passwords), &Lock::new(MASTER).unwrap()).unwrap().bytes;
    let places: Vec<usize> = (0..bytes.len()).filter(|at| !(24..36).contains(at)).collect();
    let each = places.len().div_ceil(4);
    std::thread::scope(|scope| {
        for part in places.chunks(each) {
            let bytes = &bytes;
            scope.spawn(move || {
                for &at in part {
                    let mut bad = bytes.clone();
                    bad[at] ^= 1 << (at % 8);
                    assert!(open(&bad, MASTER).is_err(), "byte {at}");
                }
            });
        }
    });
}

/// Two saves with the same random number would give both away.
#[test]
fn no_random_number_comes_twice() {
    let (contents, passwords) = store();
    let lock = Lock::new(MASTER).unwrap();
    let (mut nonces, mut starts, mut ones) = (HashSet::new(), HashSet::new(), [0u32; 192]);
    const SAVES: usize = 2_000;
    for _ in 0..SAVES {
        let bytes = seal(&contents, Some(&passwords), &lock).unwrap().bytes;
        let second = HEADER + 4 + u32::from_le_bytes(bytes[HEADER..HEADER + 4].try_into().unwrap()) as usize;
        for at in [HEADER + 4, second] {
            let nonce = &bytes[at..at + 24];
            for (bit, count) in ones.iter_mut().enumerate() {
                *count += u32::from(nonce[bit / 8] >> (bit % 8) & 1);
            }
            assert!(nonces.insert(nonce.to_vec()), "a nonce came twice");
            assert!(starts.insert(bytes[at + 24..at + 40].to_vec()), "the same text looks the same twice");
        }
    }
    // Half of 4,000, give or take six times the usual spread of 32.
    assert!(ones.iter().all(|n| n.abs_diff(SAVES as u32) < 190), "{ones:?}");
    let salts: HashSet<Vec<u8>> = (0..100).map(|_| seal(&contents, Some(&passwords), &Lock::new(MASTER).unwrap()).unwrap().bytes[8..24].to_vec()).collect();
    assert_eq!(salts.len(), 100);
}

/// The key that stays on the PC is for the codes. With it and the file, the passwords stay shut.
#[test]
fn the_key_on_this_pc_never_opens_passwords() {
    let (contents, passwords) = store();
    let bytes = seal(&contents, Some(&passwords), &Lock::new(MASTER).unwrap()).unwrap().bytes;
    let (_, _, lock) = open(&bytes, MASTER).unwrap();
    let key = lock.codes_key().clone();
    let (codes, half) = open_codes(&bytes, key.clone()).unwrap();
    assert!(!half.has_passwords_key() && codes.accounts.len() == 1);
    // Not in what comes out of it, either.
    let out = serde_json::to_vec(&codes).unwrap();
    assert!([WORDS[2], WORDS[3], WORDS[4]].iter().all(|word| !shows(&out, word)));
    // The passwords in the place of the codes, sealed under the same header.
    let at = HEADER + 4 + u32::from_le_bytes(bytes[HEADER..HEADER + 4].try_into().unwrap()) as usize;
    let swapped = [&bytes[..HEADER], &((bytes.len() - at) as u32).to_le_bytes(), &bytes[at..], &bytes[HEADER + 4..at]].concat();
    assert!(open_codes(&swapped, key).is_err());
}

#[test]
fn after_a_new_master_password() {
    let at = folder("new");
    let (mut contents, passwords) = store();
    let mut lock = Lock::new(MASTER).unwrap();
    save(&at, &mut contents, Some(&passwords), &mut lock, 1_798_300_000).unwrap();
    let mut new = Lock::new("another one entirely").unwrap().replacing(&lock);
    save(&at, &mut contents, Some(&passwords), &mut new, 1_798_300_100).unwrap();
    let main = fs::read(file(&at)).unwrap();
    assert!(open(&main, MASTER).is_err() && open(&main, "another one entirely").is_ok());
    // What's told in docs/notes.md, so that nobody counts on more: the copies from before still take the old one.
    let old: Vec<PathBuf> = every_file(&backups(&at)).into_iter().filter(|p| open(&fs::read(p).unwrap(), MASTER).is_ok()).collect();
    println!("copies that still take the old password: {}", old.len());
    let _ = fs::remove_dir_all(at);
}

/// For other people's code to read. `ATTACK_SAMPLE=<path>` turns it on.
#[test]
fn a_file_for_others() {
    let Some(path) = std::env::var_os("ATTACK_SAMPLE") else { return };
    let (contents, passwords) = store();
    fs::write(path, seal(&contents, Some(&passwords), &Lock::new(MASTER).unwrap()).unwrap().bytes).unwrap();
}
