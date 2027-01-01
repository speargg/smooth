//! The encrypted store on disk.
//!
//! One file, two sealed parts: the codes, which may stay unlocked on this PC, and the passwords, which always
//! need the master password. Argon2id turns that password into one key, and a key for each part is made from it.
//! Neither key says anything about the other, and the one they came from isn't kept.
//!
//! Layout: magic (8), salt (16), Argon2id memory, passes and lanes (4 each), length of the codes part (4), codes
//! part, passwords part. A part is a nonce (24) and XChaCha20-Poly1305 ciphertext, authenticated along with
//! everything before the length and the part's own name. Inside, both are JSON. The codes start with the SHA-256
//! of the sealed passwords part, so the two can't be mixed up or cut short unnoticed even while the passwords are locked.
//! The JSON ends in spaces up to a round size, so how big the file is says little about what's in it.
//!
//! Beside it, in `backups`: the last save once more, the first state of each day something changed, and whatever was
//! in the file's place that this program didn't put there.

use crate::{groups::Group, logins::Passwords, otp::Account};
use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::{KeyInit, XChaCha20Poly1305, XNonce, aead::AeadInOut};
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    io::{Read, Write},
    path::{Path, PathBuf},
    time::Duration,
};
use zeroize::Zeroizing;

const MAGIC: &[u8; 8] = b"VAULT\0\0\x02";
/// Before passwords were kept here: one part, sealed with the Argon2id key itself.
const OLD_MAGIC: &[u8; 8] = b"SIXER\0\0\x01";
const SALT: usize = 16;
const NONCE: usize = 24;
const TAG: usize = 16;
const HEADER: usize = 8 + SALT + 12;
const HASH: usize = 32;
const CODES: &[u8] = b"vault codes";
const PASSWORDS: &[u8] = b"vault passwords";
const LOCKED: &str = "The passwords are locked, so nothing was saved. Unlock them first.";

pub type Key = Zeroizing<[u8; 32]>;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Cost {
    memory_kib: u32,
    passes: u32,
    lanes: u32,
}

const COST: Cost = Cost { memory_kib: 64 * 1024, passes: 3, lanes: 1 };

#[derive(Debug, PartialEq)]
pub enum OpenError {
    WrongPassword,
    /// Not a vault, damaged, or from a newer version.
    Unreadable,
    Io(String),
}

impl std::fmt::Display for OpenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::WrongPassword => f.write_str("That password isn't right."),
            Self::Unreadable => f.write_str("This file is damaged, or it isn't one this version can open."),
            Self::Io(why) => write!(f, "The file couldn't be opened: {why}"),
        }
    }
}

/// The part that may stay unlocked on this PC, so nothing in it may say which sites the passwords are for.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Contents {
    pub accounts: Vec<Account>,
    /// How often each row was used, so the usual ones come first.
    #[serde(default)]
    pub uses: BTreeMap<String, u32>,
    #[serde(default)]
    pub groups: Vec<Group>,
    /// Codes that were removed, newest first, in case it was a mistake.
    #[serde(default)]
    pub removed: Vec<Account>,
    /// Which login a code goes with, where someone has chosen.
    #[serde(default)]
    pub links: crate::rows::Links,
    /// Logos of someone's own that the codes are shown with, and none that say more than the codes do. See `own::sort`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub logos: Vec<crate::own::Logo>,
    /// How many passwords there are, for when they're locked. Counted again whenever they're saved.
    #[serde(default)]
    pub logins: usize,
    /// When this was saved, or a second after the save before it if the clock has gone back since. So a later save
    /// always has a higher one, and an older file in the place of a newer one is noticed.
    #[serde(default)]
    pub saved: u64,
}

/// The keys and what they were made from, so saving doesn't need the password again.
#[derive(Clone)]
pub struct Lock {
    codes: Key,
    passwords: Option<Key>,
    salt: [u8; SALT],
    cost: Cost,
    kept: Kept,
    /// The file as it was last read or written, to notice when something else has changed it.
    seen: Option<[u8; HASH]>,
}

/// What the file holds of the passwords, for saving the codes without them.
#[derive(Clone)]
enum Kept {
    /// Nobody knows, so saving without the passwords is refused.
    Unknown,
    /// An old file, which has none. It stays an old one until the password is typed.
    Old,
    Sealed(Vec<u8>),
}

pub struct Sealed {
    pub bytes: Vec<u8>,
    /// Where the passwords part starts, if there is one.
    passwords: Option<usize>,
}

impl Lock {
    pub fn new(password: &str) -> Result<Self, String> {
        let mut salt = [0; SALT];
        getrandom::fill(&mut salt).map_err(|e| e.to_string())?;
        let master = derive(password, &salt, COST).ok_or("The password couldn't be processed.")?;
        Ok(Self::from_master(&master, salt, COST))
    }

    fn from_master(master: &Key, salt: [u8; SALT], cost: Cost) -> Self {
        Self { codes: part_key(master, CODES), passwords: Some(part_key(master, PASSWORDS)), salt, cost, kept: Kept::Unknown, seen: None }
    }

    /// Opens the codes and nothing else.
    pub fn codes_key(&self) -> &Key {
        &self.codes
    }

    pub fn has_passwords_key(&self) -> bool {
        self.passwords.is_some()
    }

    /// Both keys, for a phone to have its own hardware lock them away. Nothing else may keep them.
    pub fn keys(&self) -> Option<(Key, Key)> {
        Some((self.codes.clone(), self.passwords.clone()?))
    }

    /// A key for something beside the store that also needs the master password. It says nothing about the others.
    pub fn key_for(&self, what: &[u8]) -> Option<Key> {
        self.passwords.as_ref().map(|key| part_key(key, what))
    }

    /// For locking the passwords while the codes stay open.
    pub fn forget_passwords_key(&mut self) {
        self.passwords = None;
    }

    /// For a new master password: the file there now is still the one the old lock knows.
    pub fn replacing(self, old: &Self) -> Self {
        Self { seen: old.seen, ..self }
    }

    /// Call once `sealed` is safely on disk: from then on its passwords are the ones to carry over.
    pub fn keep(&mut self, sealed: &Sealed) {
        self.seen = Some(digest(&sealed.bytes));
        if let Some(at) = sealed.passwords {
            let ours = sealed.bytes.starts_with(&self.header(MAGIC));
            self.kept = if ours { Kept::Sealed(sealed.bytes[at..].to_vec()) } else { Kept::Unknown };
        }
    }

    fn header(&self, magic: &[u8; 8]) -> Vec<u8> {
        let mut out = [&magic[..], &self.salt].concat();
        for n in [self.cost.memory_kib, self.cost.passes, self.cost.lanes] {
            out.extend_from_slice(&n.to_le_bytes());
        }
        out
    }
}

fn digest(bytes: &[u8]) -> [u8; HASH] {
    Sha256::digest(bytes).into()
}

fn derive(password: &str, salt: &[u8], cost: Cost) -> Option<Key> {
    let params = Params::new(cost.memory_kib, cost.passes, cost.lanes, Some(32)).ok()?;
    let mut key = Zeroizing::new([0; 32]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params).hash_password_into(password.as_bytes(), salt, &mut *key).ok()?;
    Some(key)
}

/// A key that takes both a master password and a secret to make. As slow to guess for as the store itself, for whoever has the secret.
pub fn key_from_both(password: &str, secret: &[u8; 32]) -> Option<Key> {
    let salt = Sha256::digest(secret);
    derive(password, &salt[..SALT], COST).map(|key| part_key(&key, secret))
}

fn part_key(master: &Key, part: &[u8]) -> Key {
    let mut mac = <Hmac<Sha256> as KeyInit>::new_from_slice(&master[..]).expect("HMAC takes any key length");
    mac.update(part);
    Zeroizing::new(mac.finalize().into_bytes().into())
}

fn read_header(bytes: &[u8], magic: &[u8; 8]) -> Option<([u8; SALT], Cost)> {
    let header = bytes.get(..HEADER)?;
    if &header[..8] != magic {
        return None;
    }
    let number = |at: usize| u32::from_le_bytes(header[at..at + 4].try_into().unwrap());
    let cost = Cost { memory_kib: number(24), passes: number(28), lanes: number(32) };
    // A tampered file mustn't be able to demand all of the machine's memory or hours of work.
    if cost.memory_kib > 1024 * 1024 || cost.passes > 32 || cost.lanes > 16 {
        return None;
    }
    Some((header[8..24].try_into().unwrap(), cost))
}

/// The two sealed parts.
fn split(bytes: &[u8]) -> Option<(&[u8], &[u8])> {
    let rest = bytes.get(HEADER + 4..)?;
    rest.split_at_checked(u32::from_le_bytes(bytes[HEADER..HEADER + 4].try_into().unwrap()) as usize)
}

/// Sealed parts grow in steps of this many bytes.
const ROUND: usize = 1024;

/// JSON after `start`, in a buffer that never has to grow and so leaves no copies behind. Spaces fill it up, so that
/// two saves side by side don't tell how long a new password is.
fn pack(start: &[u8], value: &impl Serialize) -> Result<Zeroizing<Vec<u8>>, String> {
    struct Count(usize);
    impl Write for Count {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0 += bytes.len();
            Ok(bytes.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let mut size = Count(start.len());
    serde_json::to_writer(&mut size, value).map_err(|e| e.to_string())?;
    let full = size.0.next_multiple_of(ROUND);
    let mut out = Zeroizing::new(Vec::with_capacity(full + TAG));
    out.extend_from_slice(start);
    serde_json::to_writer(&mut *out, value).map_err(|e| e.to_string())?;
    out.resize(full, b' ');
    Ok(out)
}

/// Encrypts in place, so the plain bytes are overwritten, and puts the nonce in front.
fn encrypt(key: &Key, about: &[u8], mut plain: Zeroizing<Vec<u8>>) -> Result<Vec<u8>, String> {
    let mut nonce = [0; NONCE];
    getrandom::fill(&mut nonce).map_err(|e| e.to_string())?;
    XChaCha20Poly1305::new((&**key).into()).encrypt_in_place(&XNonce::from(nonce), about, &mut *plain).map_err(|_| "Encryption failed.")?;
    Ok([&nonce[..], &plain].concat())
}

fn decrypt(key: &Key, about: &[u8], part: &[u8]) -> Option<Zeroizing<Vec<u8>>> {
    let (nonce, sealed) = part.split_first_chunk::<NONCE>()?;
    let mut plain = Zeroizing::new(sealed.to_vec());
    XChaCha20Poly1305::new((&**key).into()).decrypt_in_place(&XNonce::from(*nonce), about, &mut *plain).ok()?;
    Some(plain)
}

/// What goes into the codes part, with the passwords counted if they're here to be counted.
fn counted(contents: &Contents, passwords: Option<&Passwords>) -> Contents {
    Contents { logins: passwords.map_or(contents.logins, |p| p.logins.len()), ..contents.clone() }
}

/// Without `passwords`, the ones already in the file are carried over as they are.
pub fn seal(contents: &Contents, passwords: Option<&Passwords>, lock: &Lock) -> Result<Sealed, String> {
    let contents = counted(contents, passwords);
    if let Kept::Old = lock.kept {
        if passwords.is_some() {
            return Err(LOCKED.into());
        }
        let header = lock.header(OLD_MAGIC);
        // The old format authenticates the nonce as well.
        let mut nonce = [0; NONCE];
        getrandom::fill(&mut nonce).map_err(|e| e.to_string())?;
        let about = [&header[..], &nonce].concat();
        let mut plain = pack(b"", &contents)?;
        XChaCha20Poly1305::new((&*lock.codes).into()).encrypt_in_place(&XNonce::from(nonce), &about, &mut *plain).map_err(|_| "Encryption failed.")?;
        let bytes = [&about[..], &plain].concat();
        return match open_old(&bytes, &lock.codes) {
            Ok(again) if again == contents => Ok(Sealed { bytes, passwords: None }),
            _ => Err(BROKEN.into()),
        };
    }

    let header = lock.header(MAGIC);
    let about = |part: &[u8]| [&header[..], part].concat();
    let hidden = match (passwords, &lock.passwords, &lock.kept) {
        (Some(open), Some(key), _) => encrypt(key, &about(PASSWORDS), pack(b"", open)?)?,
        (None, _, Kept::Sealed(kept)) => kept.clone(),
        // Writing "no passwords" here could be the end of the ones there are.
        _ => return Err(LOCKED.into()),
    };
    let shown = encrypt(&lock.codes, &about(CODES), pack(&Sha256::digest(&hidden), &contents)?)?;
    let length = u32::try_from(shown.len()).map_err(|_| "That's too much to save.")?;
    let bytes = [&header[..], &length.to_le_bytes(), &shown, &hidden].concat();

    // Opened again before anyone relies on it.
    let same_codes = open_part(&bytes, &lock.codes).is_ok_and(|again| again == contents);
    let same_passwords = match &lock.passwords {
        Some(key) => open_passwords(&bytes, key).is_ok_and(|again| passwords.is_none_or(|p| *p == again)),
        None => bytes.ends_with(&hidden),
    };
    if !same_codes || !same_passwords {
        return Err(BROKEN.into());
    }
    let at = bytes.len() - hidden.len();
    Ok(Sealed { bytes, passwords: Some(at) })
}

const BROKEN: &str = "Something went wrong while encrypting, so nothing was saved.";

/// The codes part, which also has to belong with the passwords part beside it.
fn open_part(bytes: &[u8], key: &Key) -> Result<Contents, OpenError> {
    let (shown, hidden) = split(bytes).ok_or(OpenError::Unreadable)?;
    let plain = decrypt(key, &[&bytes[..HEADER], CODES].concat(), shown).ok_or(OpenError::WrongPassword)?;
    let (hash, json) = plain.split_at_checked(HASH).ok_or(OpenError::Unreadable)?;
    if hash != &Sha256::digest(hidden)[..] {
        return Err(OpenError::Unreadable);
    }
    serde_json::from_slice(json).map_err(|_| OpenError::Unreadable)
}

fn open_passwords(bytes: &[u8], key: &Key) -> Result<Passwords, OpenError> {
    let (_, hidden) = split(bytes).ok_or(OpenError::Unreadable)?;
    let plain = decrypt(key, &[&bytes[..HEADER], PASSWORDS].concat(), hidden).ok_or(OpenError::WrongPassword)?;
    serde_json::from_slice(&plain).map_err(|_| OpenError::Unreadable)
}

fn open_old(bytes: &[u8], key: &Key) -> Result<Contents, OpenError> {
    let (about, sealed) = bytes.split_at_checked(HEADER + NONCE).ok_or(OpenError::Unreadable)?;
    let nonce: [u8; NONCE] = about[HEADER..].try_into().unwrap();
    let mut plain = Zeroizing::new(sealed.to_vec());
    XChaCha20Poly1305::new((&**key).into()).decrypt_in_place(&XNonce::from(nonce), about, &mut *plain).map_err(|_| OpenError::WrongPassword)?;
    serde_json::from_slice(&plain).map_err(|_| OpenError::Unreadable)
}

/// Old files counted uses under the name of the site and person. Rows go by their ids now.
fn without_names(mut contents: Contents) -> Contents {
    contents.uses.retain(|row, _| !row.contains('\n'));
    contents
}

/// An old file comes back with a new lock, so the next save turns it into a new one.
pub fn open(bytes: &[u8], password: &str) -> Result<(Contents, Passwords, Lock), OpenError> {
    if is_old(bytes) {
        let (salt, cost) = read_header(bytes, OLD_MAGIC).ok_or(OpenError::Unreadable)?;
        let contents = open_old(bytes, &derive(password, &salt, cost).ok_or(OpenError::Unreadable)?)?;
        let lock = Lock { seen: Some(digest(bytes)), ..Lock::new(password).map_err(OpenError::Io)? };
        return Ok((without_names(contents), Passwords::default(), lock));
    }
    let (salt, cost) = read_header(bytes, MAGIC).ok_or(OpenError::Unreadable)?;
    let (_, hidden) = split(bytes).ok_or(OpenError::Unreadable)?;
    let mut lock = Lock::from_master(&derive(password, &salt, cost).ok_or(OpenError::Unreadable)?, salt, cost);
    let key = lock.passwords.as_ref().ok_or(OpenError::Unreadable)?;
    match (open_part(bytes, &lock.codes), open_passwords(bytes, key)) {
        (Ok(contents), Ok(passwords)) => {
            (lock.kept, lock.seen) = (Kept::Sealed(hidden.to_vec()), Some(digest(bytes)));
            Ok((contents, passwords, lock))
        }
        (Err(OpenError::WrongPassword), Err(OpenError::WrongPassword)) => Err(OpenError::WrongPassword),
        // One part opened, so the password is right and the file isn't.
        _ => Err(OpenError::Unreadable),
    }
}

/// With the key kept on this PC. For an old file that's the only key there was, and its lock keeps saving in
/// the old format, because a new file needs the password itself.
pub fn open_codes(bytes: &[u8], key: Key) -> Result<(Contents, Lock), OpenError> {
    let old = is_old(bytes);
    let (salt, cost) = read_header(bytes, if old { OLD_MAGIC } else { MAGIC }).ok_or(OpenError::Unreadable)?;
    let (contents, kept) = if old {
        (without_names(open_old(bytes, &key)?), Kept::Old)
    } else {
        (open_part(bytes, &key)?, Kept::Sealed(split(bytes).ok_or(OpenError::Unreadable)?.1.to_vec()))
    };
    Ok((contents, Lock { codes: key, passwords: None, salt, cost, kept, seen: Some(digest(bytes)) }))
}

/// With what `Lock::keys` gave. They only fit the master password they were made from.
pub fn open_with(bytes: &[u8], codes: Key, passwords: Key) -> Result<(Contents, Passwords, Lock), OpenError> {
    let (contents, mut lock) = open_codes(bytes, codes)?;
    let open = open_passwords(bytes, &passwords)?;
    lock.passwords = Some(passwords);
    Ok((contents, open, lock))
}

/// From this app, whichever version. Whether it opens is another matter.
pub fn is_vault(bytes: &[u8]) -> bool {
    bytes.starts_with(&MAGIC[..7]) || is_old(bytes)
}

pub fn is_old(bytes: &[u8]) -> bool {
    bytes.starts_with(&OLD_MAGIC[..7])
}

/// Not even the start of a vault this version can open, which can be told without the password. Power cuts leave files
/// empty or full of zeros.
pub fn is_broken(bytes: &[u8]) -> bool {
    if is_old(bytes) { read_header(bytes, OLD_MAGIC).is_none() } else { read_header(bytes, MAGIC).is_none() || split(bytes).is_none() }
}

fn salt(bytes: &[u8]) -> Option<&[u8]> {
    bytes.get(8..8 + SALT).filter(|_| is_vault(bytes))
}

// ---------------------------------------------------------------- files

/// Virus scanners and sync programs hold on to a file for a moment, and Windows then refuses to touch it.
fn patiently<T>(mut action: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    for wait in [10, 30, 60, 120, 250, 500] {
        match action() {
            // 5 is access denied, 32 and 33 mean another program has it open.
            Err(e) if cfg!(any(windows, test)) && matches!(e.raw_os_error(), Some(5 | 32 | 33)) => std::thread::sleep(Duration::from_millis(wait)),
            done => return done,
        }
    }
    action()
}

pub fn read(path: &Path) -> Result<Vec<u8>, OpenError> {
    patiently(|| fs::read(path)).map_err(|e| OpenError::Io(e.to_string()))
}

/// The fewest copies that are kept in a folder of someone's own.
pub const SECOND_KEPT: usize = 5;

/// Which stores the file and its copies in here are from: this one, with every master password it has had.
pub fn stores(folder: &Path) -> BTreeSet<Vec<u8>> {
    let copies = spares(folder).into_iter().map(|spare| spare.path);
    copies.chain([file(folder)]).filter_map(|path| start(&path).ok()?).collect()
}

/// Which store a file is from, without reading all of it. `None` if it isn't one of these.
fn start(path: &Path) -> io::Result<Option<Vec<u8>>> {
    let mut bytes = Vec::new();
    fs::File::open(path)?.take(8 + SALT as u64).read_to_end(&mut bytes)?;
    Ok(salt(&bytes).map(<[u8]>::to_vec))
}

/// Writes a copy named after its day to a folder of someone's own, and leaves only the newest of those there. Nothing else in
/// it is touched, nor are copies from days still to come: the clock was wrong then, and they'd push out today's. Another PC may
/// keep its copies there too, and those stay. `stores` says which ones are from here.
pub fn keep_in(folder: &Path, day: &str, bytes: &[u8], kept: usize, stores: &BTreeSet<Vec<u8>>) -> Result<(), String> {
    if !folder.is_dir() {
        return Err("The folder isn't there.".into());
    }
    // One that can't be read, as a sync program has it or hasn't fetched it yet, may well be another PC's.
    let theirs = |path: &Path| match start(path) {
        Ok(it) => it.is_some_and(|it| Some(&it[..]) != salt(bytes) && !stores.contains(&it)),
        Err(e) => e.kind() != io::ErrorKind::NotFound,
    };
    let named = |n: usize| folder.join(if n == 1 { format!("Stash copy {day}.vault") } else { format!("Stash copy {day} ({n}).vault") });
    write(&(1..100).map(named).find(|path| !theirs(path)).ok_or("There's no room in that folder.")?, bytes)?;
    let when = |path: &Path| {
        let day = file_name(path).strip_prefix("Stash copy ")?.strip_suffix(".vault")?;
        let day = day.split_once(" (").and_then(|(day, n)| n.strip_suffix(')')?.parse::<usize>().ok().map(|_| day)).unwrap_or(day);
        (day.len() == 10 && day.bytes().enumerate().all(|(i, b)| if i == 4 || i == 7 { b == b'-' } else { b.is_ascii_digit() })).then(|| day.to_owned())
    };
    let mut all: Vec<(String, PathBuf)> = fs::read_dir(folder).into_iter().flatten().flatten().filter_map(|e| Some((when(&e.path())?, e.path()))).filter(|(then, path)| then.as_str() <= day && !theirs(path)).collect();
    all.sort();
    for (_, old) in all.iter().rev().skip(kept.max(SECOND_KEPT)) {
        let _ = fs::remove_file(old);
    }
    Ok(())
}

/// Writes beside the target, flushes, checks, then swaps it in: a crash leaves the old file or the new one,
/// never half of one. Once this returns the new one survives the power going off.
pub fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    swap_in(path, bytes, true)
}

fn swap_in(path: &Path, bytes: &[u8], flush: bool) -> Result<(), String> {
    let failed = |e: io::Error| format!("Couldn't save: {e}");
    let check = |path: &Path| match patiently(|| fs::read(path)) {
        Ok(back) if back == bytes => Ok(()),
        Ok(_) => Err(CHANGED.to_owned()),
        Err(e) => Err(failed(e)),
    };
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder).map_err(failed)?;
    }
    let mut name = path.file_name().ok_or("Couldn't save: that isn't a file name.")?.to_owned();
    name.push(".tmp");
    let temporary = path.with_file_name(name);
    let written = patiently(|| fs::File::create(&temporary))
        .and_then(|mut file| file.write_all(bytes).and_then(|()| if flush { flushed(&file) } else { Ok(()) }))
        .map_err(failed)
        .and_then(|()| check(&temporary))
        .and_then(|()| patiently(|| fs::rename(&temporary, path)).map_err(failed));
    if written.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    written?;
    if flush {
        settle(path);
    }
    // What was written has been read back already. If a virus scanner won't let go of it now, it's saved all the same.
    match patiently(|| fs::read(path)) {
        Ok(back) if back != bytes => Err(CHANGED.to_owned()),
        _ => Ok(()),
    }
}

/// Some network and cloud drives can't flush, and say so. What's on them is read back like anywhere else.
fn flushed(file: &fs::File) -> io::Result<()> {
    match file.sync_all() {
        // On Windows 1 is "incorrect function" and 50 "not supported".
        Err(e) if matches!(e.kind(), io::ErrorKind::Unsupported | io::ErrorKind::InvalidInput) || (cfg!(windows) && matches!(e.raw_os_error(), Some(1 | 50))) => Ok(()),
        done => done,
    }
}

/// Makes sure the new name is on the disk too, and not just the contents: otherwise a power cut right after could bring
/// the old file back, without the password a site was just given. The file is whole either way, so nothing hangs on this.
fn settle(path: &Path) {
    // Windows writes a file's name down along with the file. Elsewhere that's up to the folder.
    let _ = if cfg!(windows) { fs::OpenOptions::new().write(true).open(path) } else { fs::File::open(path.parent().unwrap_or(path)) }.and_then(|it| it.sync_all());
}

const CHANGED: &str = "Couldn't save: the disk didn't keep what was written.";

// ---------------------------------------------------------------- the file and its copies

/// The newest days and months with a copy, and the newest files set aside, that are kept.
const DAYS: usize = 10;
const MONTHS: usize = 12;
const ASIDE: usize = 10;

pub fn file(folder: &Path) -> PathBuf {
    folder.join("vault.dat")
}

pub fn backups(folder: &Path) -> PathBuf {
    folder.join("backups")
}

/// The last save once more, in case something happens to the file itself.
fn latest(folder: &Path) -> PathBuf {
    backups(folder).join("vault latest.dat")
}

/// A copy of the file from earlier.
#[derive(Clone, Debug, PartialEq)]
pub struct Spare {
    pub path: PathBuf,
    pub kind: Which,
    /// 2026-12-26 and 14-32-05, as in its name. The latest has neither, and one made by itself has no time.
    pub day: String,
    pub time: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Which {
    /// The same as the last save.
    Latest,
    /// How everything was before the first change that day.
    Daily,
    /// Something that was in the file's place and had to make room.
    Aside,
}

/// The copies there are, newest first.
pub fn spares(folder: &Path) -> Vec<Spare> {
    let like = |text: &str, shape: &str| text.len() == shape.len() && text.bytes().zip(shape.bytes()).all(|(t, s)| if s == b'0' { t.is_ascii_digit() } else { t == s });
    let ours = |entry: fs::DirEntry| {
        let name = entry.file_name();
        let middle = name.to_str()?.strip_prefix("vault ")?.strip_suffix(".dat")?;
        let (day, time) = middle.split_once(' ').unwrap_or((middle, ""));
        let kind = match (middle, time) {
            ("latest", _) => return Some(Spare { path: entry.path(), kind: Which::Latest, day: String::new(), time: String::new() }),
            (_, "") => Which::Daily,
            _ => Which::Aside,
        };
        (like(day, "0000-00-00") && (time.is_empty() || like(time, "00-00-00"))).then(|| Spare { path: entry.path(), kind, day: day.into(), time: time.into() })
    };
    let mut all: Vec<Spare> = fs::read_dir(backups(folder)).into_iter().flatten().flatten().filter_map(ours).collect();
    all.sort_by(|a, b| (b.kind == Which::Latest, &b.day, &b.time).cmp(&(a.kind == Which::Latest, &a.day, &a.time)));
    all
}

/// Throws out copies nobody will miss. Kept are those from the last days something changed, the first and last of each
/// month for a mistake that's noticed late, the last things set aside, and the last one with each master password there
/// has been: that's also what's left of an earlier vault once someone has started again. Dates only ever put them in
/// order, and one that's still to come is left alone. So however wrong the clock is for a while, the newest from before
/// that is the last one of its month, and stays.
fn thin_out(folder: &Path, today: &str) {
    let all: Vec<Spare> = spares(folder).into_iter().filter(|s| s.kind != Which::Latest && s.day.as_str() <= today).collect();
    let mut months: BTreeMap<&str, (&Spare, &Spare)> = BTreeMap::new();
    for spare in all.iter().filter(|s| s.kind == Which::Daily) {
        months.entry(&spare.day[..7]).or_insert((spare, spare)).1 = spare;
    }
    let mut keep: BTreeSet<&Path> = months.values().rev().take(MONTHS).flat_map(|(last, first)| [last.path.as_path(), first.path.as_path()]).collect();
    for (kind, most) in [(Which::Daily, DAYS), (Which::Aside, ASIDE)] {
        keep.extend(all.iter().filter(|s| s.kind == kind).take(most).map(|s| s.path.as_path()));
    }
    let mut salts = BTreeSet::new();
    for spare in &all {
        // One that can't be read now may well be fine, so it stays. What was set aside may be damaged beyond its salt, so
        // that doesn't count for a daily one, which was good when it was made.
        let new = fs::read(&spare.path).map_or(true, |bytes| salt(&bytes).is_some_and(|salt| salts.insert((spare.kind == Which::Daily, salt.to_vec()))));
        if new {
            keep.insert(&spare.path);
        }
    }
    // Along with what a crash in the middle of a copy left behind.
    let halves = fs::read_dir(backups(folder)).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| file_name(p).starts_with("vault ") && file_name(p).ends_with(".dat.tmp"));
    for path in all.iter().map(|s| s.path.clone()).filter(|p| !keep.contains(p.as_path())).chain(halves) {
        let _ = fs::remove_file(path);
    }
}

fn file_name(path: &Path) -> &str {
    path.file_name().and_then(|name| name.to_str()).unwrap_or_default()
}

/// A name for something that has to make room, which nothing has yet.
fn free_name(folder: &Path, now: u64) -> PathBuf {
    let name = |at: u64| backups(folder).join(format!("vault {} {:02}-{:02}-{:02}.dat", date(at), at / 3600 % 24, at / 60 % 60, at % 60));
    (now..).map(name).find(|path| !path.exists()).expect("there's always a later second")
}

/// What a save did besides saving.
#[derive(Debug, PartialEq)]
pub enum Saved {
    Fine,
    /// The file wasn't the one this program left there. Whatever it was is among the copies now.
    Replaced,
}

/// Saves everything. Before that, what's on disk is copied: once a day if it's what this program last read or saved
/// there, and always if it isn't, as then it may be the only one of its kind. `now` is in seconds, by the clock on the wall.
pub fn save(folder: &Path, contents: &mut Contents, passwords: Option<&Passwords>, lock: &mut Lock, now: u64) -> Result<Saved, String> {
    let mut next = counted(contents, passwords);
    next.saved = now.max(next.saved + 1);
    let sealed = seal(&next, passwords, lock)?;
    let (path, today) = (file(folder), date(now));
    let there = read(&path).ok();
    let known = |bytes: &[u8]| lock.seen == Some(digest(bytes));
    let (mut saved, mut unread) = (Saved::Fine, None);
    match &there {
        Some(bytes) if known(bytes) => {
            let daily = backups(folder).join(format!("vault {today}.dat"));
            // Failing to is no reason not to save.
            if !daily.exists() && write(&daily, bytes).is_ok() {
                thin_out(folder, &today);
            }
        }
        Some(bytes) => {
            // Unless that was done already and only the saving failed: one for every try would push out the others.
            let newest = spares(folder).into_iter().find(|s| s.kind == Which::Aside);
            let aside = if newest.is_some_and(|s| fs::read(s.path).is_ok_and(|kept| kept == *bytes)) { Ok(()) } else { write(&free_name(folder, now), bytes) };
            if is_vault(bytes) {
                aside.map_err(|_| "Something else changed the file, and that version couldn't be put aside, so nothing was saved.")?;
            }
            thin_out(folder, &today);
            saved = Saved::Replaced;
        }
        // There may be one that can't be read just now, and that nobody has a copy of. It can still be moved.
        None => {
            let aside = free_name(folder, now);
            let _ = fs::create_dir_all(backups(folder));
            match patiently(|| fs::rename(&path, &aside)) {
                Ok(()) => unread = Some(aside),
                Err(e) if e.kind() == io::ErrorKind::NotFound && !path.try_exists().unwrap_or(true) => {}
                Err(e) => return Err(format!("The file that's there now can't be read or put aside, so nothing was saved: {e}")),
            }
        }
    }
    if let Err(why) = write(&path, &sealed.bytes) {
        if let Some(aside) = unread {
            let _ = patiently(|| fs::rename(&aside, &path));
        }
        return Err(why);
    }
    // The copy of the last save makes way for this one, unless it isn't what this was made from or has another password.
    let latest = latest(folder);
    let spent = match fs::read(&latest) {
        Ok(bytes) => (known(&bytes) && salt(&bytes) == salt(&sealed.bytes)) || (saved == Saved::Replaced && there.as_ref() == Some(&bytes)),
        Err(e) => e.kind() == io::ErrorKind::NotFound,
    };
    if spent || fs::rename(&latest, free_name(folder, now)).is_ok() {
        // Not flushed: the file itself just was, and this one is only for when that's gone.
        let _ = swap_in(&latest, &sealed.bytes, false);
    }
    lock.keep(&sealed);
    *contents = next;
    Ok(saved)
}

/// Is the file from before the last save here? Then something put an older one in its place.
pub fn is_behind(folder: &Path, contents: &Contents, lock: &Lock) -> bool {
    fs::read(latest(folder)).ok().and_then(|bytes| open_codes(&bytes, lock.codes.clone()).ok()).is_some_and(|(newer, _)| newer.saved > contents.saved)
}

/// Puts a copy in the file's place. What's there now is set aside first, whatever state it's in, or nothing happens.
pub fn put_back(folder: &Path, copy: &[u8], now: u64) -> Result<(), String> {
    let (path, latest) = (file(folder), latest(folder));
    let make_room = |path: &Path| match fs::rename(path, free_name(folder, now)) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(format!("The file that's there now couldn't be put aside, so nothing was changed: {e}")),
        _ => Ok(()),
    };
    // Written beside the copies rather than moved there, so there's a file in its place at any moment.
    let there = read(&path).ok();
    fs::create_dir_all(backups(folder)).map_err(|e| format!("Couldn't save: {e}"))?;
    match &there {
        Some(bytes) if bytes == copy => {}
        Some(bytes) => write(&free_name(folder, now), bytes)?,
        // A disk can be too broken to read a file and still be able to rename it.
        None => make_room(&path)?,
    }
    if fs::read(&latest).map_or(true, |bytes| bytes != copy && there.as_ref() != Some(&bytes)) {
        make_room(&latest)?;
    }
    write(&path, copy)?;
    let _ = swap_in(&latest, copy, false);
    thin_out(folder, &date(now));
    Ok(())
}

/// 2026-12-26, so copies sort by name.
pub fn date(unix_seconds: u64) -> String {
    let (mut days, mut year) = (unix_seconds / 86_400, 1970);
    let leap = |y: u64| (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    while days >= 365 + u64::from(leap(year)) {
        days -= 365 + u64::from(leap(year));
        year += 1;
    }
    let lengths = [31, 28 + u64::from(leap(year)), 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    let mut month = 0;
    while days >= lengths[month] {
        days -= lengths[month];
        month += 1;
    }
    format!("{year}-{:02}-{:02}", month + 1, days + 1)
}

pub const MISSING: &str = "The file with your passwords is gone, but copies of it are still here.";

/// Copies over what the app kept under its earlier name, and says whether there was anything to. The old folder
/// isn't changed. The vault goes last: until it's there, the next start simply does all of this again.
pub fn adopt(old: &Path, new: &Path) -> Result<bool, String> {
    let (from, to) = (old.join("vault.sixer"), file(new));
    // If it can't be told whether there's a vault, there may well be one.
    if to.try_exists().unwrap_or(true) {
        return Ok(false);
    }
    // There has been one. What the old folder has is from before it, and would look like everything since is gone.
    if !spares(new).is_empty() {
        return Err(MISSING.into());
    }
    if !from.exists() {
        return Ok(false);
    }
    let bytes = read(&from).map_err(|e| e.to_string())?;
    if !is_vault(&bytes) {
        return Err(OpenError::Unreadable.to_string());
    }
    // Nice to have, and still in the old folder if they can't be copied.
    let bring = |from: &Path, to: &Path| {
        if let Ok(bytes) = read(from) {
            let _ = write(to, &bytes);
        }
    };
    for name in ["settings.json", "this-pc.key"] {
        bring(&old.join(name), &new.join(name));
    }
    for entry in fs::read_dir(old.join("backups")).into_iter().flatten().flatten().filter(|entry| entry.path().is_file()) {
        let copy = new.join("backups").join(entry.file_name());
        if !copy.exists() {
            bring(&entry.path(), &copy);
        }
    }
    write(&to, &bytes)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_for_a_file_someone_holds() {
        for code in [5, 32, 33] {
            let mut tries = 0;
            let mut held = || {
                tries += 1;
                if tries < 4 { Err(io::Error::from_raw_os_error(code)) } else { Ok(tries) }
            };
            assert_eq!(patiently(&mut held).unwrap(), 4);
        }
        // Anything else won't get better by waiting, and nobody waits for ever.
        let mut tries = 0;
        assert!(patiently(|| -> io::Result<()> { tries += 1; Err(io::ErrorKind::NotFound.into()) }).is_err());
        assert_eq!(tries, 1);
        assert!(patiently(|| -> io::Result<()> { tries += 1; Err(io::Error::from_raw_os_error(32)) }).is_err());
        assert_eq!(tries, 8);
    }

    #[test]
    fn the_codes_key_is_not_the_passwords_key() {
        let lock = Lock::new("x").unwrap();
        let other = lock.passwords.clone().unwrap();
        assert_ne!(*lock.codes, *other);
        // A part can't be opened as the other one, even with its own key.
        let part = encrypt(&other, PASSWORDS, pack(b"", &Passwords::default()).unwrap()).unwrap();
        assert!(decrypt(&other, PASSWORDS, &part).is_some());
        assert!(decrypt(&other, CODES, &part).is_none() && decrypt(&lock.codes, PASSWORDS, &part).is_none());
    }

    #[test]
    fn packing_never_grows() {
        let mut open = Passwords::default();
        open.logins.push(crate::logins::Login { password: Zeroizing::new("\"\\\n\u{1}é✓".repeat(500)), ..Default::default() });
        let packed = pack(b"start", &open).unwrap();
        assert_eq!(packed.capacity(), packed.len() + TAG);
    }
}
