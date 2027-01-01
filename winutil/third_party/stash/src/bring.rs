//! Reads what other password managers, browsers and code apps export, and says what had to stay behind.
//! What a file is gets worked out from what's in it. Its name only settles which Chrome-like browser it came from.
//!
//! Nothing in here prints, logs or puts a password, key or note into an error or into `left`.

mod apps;
mod codes;
mod kdbx;
mod locks;
mod table;
mod text;
mod zip;

use crate::otp::Account;
use zeroize::Zeroizing;

#[derive(Default)]
pub struct Login {
    pub title: String,
    pub username: String,
    pub password: Zeroizing<String>,
    pub url: String,
    pub notes: Zeroizing<String>,
    /// The folder, collection or tag it was in, with "/" between levels. Empty if none.
    pub folder: String,
    /// Unix seconds, or 0 if the file didn't say.
    pub changed: u64,
}

#[derive(Default)]
pub struct Found {
    /// "Bitwarden", "KeePass", "Chrome"… or "a text file".
    pub source: String,
    pub logins: Vec<Login>,
    /// Two-factor keys. One that belonged to a login has that login's title as issuer and its username as name.
    pub codes: Vec<Account>,
    /// Which login each code came with, as positions in the two lists: code, then login.
    pub links: Vec<(usize, usize)>,
    /// Short sentences on what wasn't brought.
    pub left: Vec<String>,
}

#[derive(Debug, PartialEq)]
pub enum Trouble {
    NeedsPassword,
    /// For KeePass this can also mean a key file is missing or wrong. The file doesn't say which.
    WrongPassword,
    /// A sentence to show.
    Unreadable(String),
}

/// No real export of text comes near this, and everything read costs several times its size in memory.
const BIGGEST_TEXT: usize = 64 << 20;

/// Nobody has this many logins, and each takes a few hundred bytes however little is in it.
const MOST_LOGINS: usize = 300_000;
/// Nor this many codes, and each is compared with all the others.
const MOST_CODES: usize = 20_000;
/// The end of the year 9999. Nothing real was changed after that, and working out the day would take for ever.
const LAST_DAY: u64 = 253_402_300_799;
/// Longer than any folder's whole path. Every login in it gets a copy.
const LONGEST_PATH: usize = 1000;

/// Where a maFile's code is from.
pub const MAFILE: &str = "a Steam maFile";

const TOO_BIG: &str = "That file is too big to be a password export.";
const DAMAGED: &str = "That file is damaged or cut short. Try exporting it again.";
const UNKNOWN: &str = "That doesn't look like a password export. Export as CSV from the other app and try that file.";

fn unreadable<T>(why: &str) -> Result<T, Trouble> {
    Err(Trouble::Unreadable(why.to_owned()))
}

pub fn read(file_name: &str, bytes: &[u8], password: Option<&str>, key_file: Option<&[u8]>) -> Result<Found, Trouble> {
    let found = read_any(file_name, bytes, password, key_file)?;
    if found.codes.len() > MOST_CODES { unreadable(TOO_BIG) } else { Ok(found) }
}

fn read_any(file_name: &str, bytes: &[u8], password: Option<&str>, key_file: Option<&[u8]>) -> Result<Found, Trouble> {
    if bytes.is_empty() {
        return unreadable("That file is empty.");
    }
    if kdbx::is_database(bytes) {
        return kdbx::read(bytes, password, key_file);
    }
    if bytes.starts_with(b"PK\x03\x04") {
        return zip::read(bytes, password, key_file);
    }
    if bytes.starts_with(b"SQLite format 3") {
        return unreadable("That's an app's own database, not an export. Look for Export in the app's settings and use the file it makes.");
    }
    if bytes.len() > BIGGEST_TEXT {
        return unreadable("That file is too big to be a password export. If it has attachments in it, export again without them.");
    }
    let Some((text, guessed)) = decode(bytes) else { return unreadable(UNKNOWN) };
    let mut found = read_text(file_name, &text, password)?;
    if guessed {
        found.left.push("Accented letters may have come out wrong, because this file doesn't say how it writes them".into());
    }
    Ok(found)
}

fn read_text(file_name: &str, text: &str, password: Option<&str>) -> Result<Found, Trouble> {
    let start = text.trim_start();
    if start.is_empty() {
        return unreadable("That file is empty.");
    }
    if start.starts_with("-----BEGIN PGP MESSAGE") {
        return unreadable(
            "That Proton Pass export is locked with PGP, which this app can't open. In Proton Pass, export again and choose ZIP or CSV.",
        );
    }
    if start.starts_with('{') || start.trim_start_matches('[').trim_start().starts_with('{') {
        return apps::read(start, password);
    }
    if file_name.to_ascii_lowercase().ends_with(".mafile") {
        return unreadable("That maFile is locked. In Steam Desktop Authenticator, open Manage Encryption, remove the password, and choose the file again.");
    }
    if start.starts_with('<') {
        return kdbx::read_xml(start);
    }
    if start.lines().count() > 3 * MOST_LOGINS {
        return unreadable(TOO_BIG);
    }
    if codes::is_links(start) {
        return codes::links(start);
    }
    if text::is_kaspersky(start) {
        return Ok(text::kaspersky(start));
    }
    match table::read(file_name, text)? {
        Some(found) => Ok(found),
        None => text::read(start),
    }
}

/// The text in a file, and whether its encoding had to be guessed. `None` if it isn't text.
fn decode(bytes: &[u8]) -> Option<(Zeroizing<String>, bool)> {
    let wide = |bytes: &[u8], read: fn([u8; 2]) -> u16| {
        let units = Zeroizing::new(bytes.chunks_exact(2).map(|b| read([b[0], b[1]])).collect::<Vec<u16>>());
        String::from_utf16(&units).ok()
    };
    // Without a mark at the start, UTF-16 still gives itself away: every other byte of plain letters is zero.
    let zeros = |from: usize| bytes.len() >= 4 && bytes.iter().take(64).skip(from).step_by(2).all(|b| *b == 0);
    let (text, guessed) = if let Some(rest) = bytes.strip_prefix(b"\xff\xfe") {
        (wide(rest, u16::from_le_bytes)?, false)
    } else if let Some(rest) = bytes.strip_prefix(b"\xfe\xff") {
        (wide(rest, u16::from_be_bytes)?, false)
    } else if zeros(1) {
        (wide(bytes, u16::from_le_bytes)?, false)
    } else if zeros(0) {
        (wide(bytes, u16::from_be_bytes)?, false)
    } else {
        let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
        match std::str::from_utf8(bytes) {
            Ok(text) => (text.to_owned(), false),
            // Older Windows apps write in the code page of the day, nearly always this one.
            Err(_) => (bytes.iter().map(|b| windows_1252(*b)).collect::<Option<String>>()?, true),
        }
    };
    let text = Zeroizing::new(text);
    let binary = |c: char| c.is_control() && !matches!(c, '\t' | '\n' | '\r' | '\u{b}' | '\u{c}');
    // Passwords can hold the odd control character. A file full of them, or of zeros, isn't text.
    let odd = text.chars().filter(|c| binary(*c)).count();
    (!text.contains('\0') && odd * 200 <= text.len() && !(guessed && odd > 0)).then_some((text, guessed))
}

fn windows_1252(byte: u8) -> Option<char> {
    const HIGH: [char; 32] = [
        '€', '\0', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\0', 'Ž', '\0', '\0', '‘', '’', '“', '”', '•', '–', '—', '˜',
        '™', 'š', '›', 'œ', '\0', 'ž', 'Ÿ',
    ];
    let letter = if (0x80..0xa0).contains(&byte) { HIGH[usize::from(byte) - 0x80] } else { char::from(byte) };
    (letter != '\0').then_some(letter)
}

// ---------------------------------------------------------------- what the readers fill in

/// One entry on its way in.
#[derive(Default)]
struct Entry {
    title: String,
    username: String,
    password: Zeroizing<String>,
    url: String,
    notes: Zeroizing<String>,
    folder: String,
    changed: u64,
    /// Two-factor keys as the other app wrote them: a setup link, Steam's own kind of link or a bare key.
    keys: Vec<Zeroizing<String>>,
    codes: Vec<Account>,
}

impl Entry {
    /// Keeps something there's no box for as a line in the notes.
    fn note(&mut self, name: &str, value: &str) {
        if value.trim().is_empty() {
            return;
        }
        if !self.notes.is_empty() && !self.notes.ends_with('\n') {
            self.notes.push('\n');
        }
        if !name.trim().is_empty() {
            self.notes.push_str(name.trim());
            self.notes.push_str(": ");
        }
        self.notes.push_str(value);
    }

    /// A login comes with one folder. Any others it was in go in the notes.
    fn places(&mut self, name: &str, all: impl Iterator<Item = String>) {
        let mut all = all.filter(|place| !place.is_empty());
        self.folder = all.next().unwrap_or_default();
        self.note(name, &all.collect::<Vec<_>>().join(", "));
    }

    /// The first address is the address. Any others go in the notes.
    fn web(&mut self, url: &str) {
        let url = url.trim();
        if self.url.is_empty() {
            self.url = url.to_owned();
        } else if self.url != url {
            self.note("Website", url);
        }
    }

    /// Some apps have a box for an email and one for a username, and people use either.
    fn email(&mut self, email: &str) {
        if self.username.trim().is_empty() {
            self.username = email.to_owned();
        } else if self.username != email {
            self.note("Email", email);
        }
    }

    fn key(&mut self, key: &str) {
        if !key.trim().is_empty() {
            self.keys.push(Zeroizing::new(key.to_owned()));
        }
    }
}

/// Things that stay behind and get counted: one of them, and several.
#[derive(Clone, Copy, PartialEq)]
struct Kept(&'static str, &'static str);

const CARD: Kept = Kept("card", "cards");
const IDENTITY: Kept = Kept("identity", "identities");
const BANK: Kept = Kept("bank account", "bank accounts");
const ID: Kept = Kept("ID document", "ID documents");
const CODE: Kept = Kept("code of a kind this app can't make", "codes of a kind this app can't make");
const FILE: Kept = Kept("attachment", "attachments");
const BINNED: Kept = Kept("deleted item that was in the bin", "deleted items that were in the bin");
const SCRAMBLED: Kept = Kept("line the other app wrote wrongly, to add by hand", "lines the other app wrote wrongly, to add by hand");
const EMPTY: Kept = Kept("entry with nothing in it", "entries with nothing in them");
const OLDER: Kept = Kept("login's older passwords", "logins' older passwords");

/// Everything found so far, and a tally of what wasn't brought.
#[derive(Default)]
struct Bag {
    found: Found,
    kept: Vec<(Kept, usize)>,
    passkeys: Vec<String>,
    bad_keys: Vec<String>,
    /// Logins that borrow something from an entry that isn't there.
    lost: Vec<String>,
    /// Logins whose line had more in it than there were headings for.
    uneven: Vec<String>,
}

impl Bag {
    fn new(source: &str) -> Self {
        Self { found: Found { source: source.to_owned(), ..Found::default() }, ..Self::default() }
    }

    fn add(&mut self, mut entry: Entry) {
        let title = entry.title.trim().to_owned();
        let username = entry.username.trim().to_owned();
        // LastPass and others fill in a bare "http://" when there's no address.
        let url = Some(entry.url.trim()).filter(|url| !url.ends_with("://")).unwrap_or_default().to_owned();
        let mut codes = std::mem::take(&mut entry.codes);
        let mut bad_key = false;
        for key in std::mem::take(&mut entry.keys) {
            match codes::from_key(&key) {
                Some(code) => codes.push(code),
                None => {
                    entry.note("Two-factor key", &key);
                    bad_key = true;
                }
            }
        }
        let bare = entry.password.is_empty() && url.is_empty() && entry.notes.trim().is_empty();
        if bare && username.is_empty() && codes.is_empty() {
            return self.keep(EMPTY, 1);
        }
        let shown = match (title.is_empty(), site(&url)) {
            (false, _) => title.clone(),
            (true, "") if username.is_empty() => "Unnamed".to_owned(),
            (true, "") => username.clone(),
            (true, site) => site.to_owned(),
        };
        if bad_key {
            self.bad_keys.push(shown.clone());
        }
        // A code on its own isn't a login, only a code.
        let alone = bare && !codes.is_empty();
        for mut code in codes {
            code.issuer = if alone { title.clone() } else { shown.clone() };
            code.name = username.clone();
            if !alone {
                self.found.links.push((self.found.codes.len(), self.found.logins.len()));
            }
            self.found.codes.push(code);
        }
        if !alone {
            let Entry { password, notes, mut folder, changed, .. } = entry;
            folder.truncate(folder.floor_char_boundary(LONGEST_PATH));
            let changed = if changed > LAST_DAY { 0 } else { changed };
            self.found.logins.push(Login { title: shown, username, password, url, notes, folder, changed });
        }
    }

    fn keep(&mut self, what: Kept, how_many: usize) {
        match self.kept.iter_mut().find(|(kind, _)| *kind == what) {
            _ if how_many == 0 => {}
            Some((_, count)) => *count += how_many,
            None => self.kept.push((what, how_many)),
        }
    }

    fn passkey(&mut self, title: &str, url: &str) {
        self.passkeys.push(if title.trim().is_empty() { site(url).to_owned() } else { title.trim().to_owned() });
    }

    fn done(mut self) -> Found {
        // The items themselves read best as one sentence: "3 cards, 1 ID document and 1 identity".
        let count = |(kind, n): &(Kept, usize)| format!("{n} {}", if *n == 1 { kind.0 } else { kind.1 });
        let kept = |kinds: &[Kept]| -> Vec<String> {
            kinds.iter().filter_map(|kind| self.kept.iter().find(|(k, _)| k == kind)).map(count).collect()
        };
        let (items, others) = (kept(&[CARD, IDENTITY, BANK, ID]), kept(&[SCRAMBLED, FILE, BINNED, OLDER, CODE, EMPTY]));
        let left = &mut self.found.left;
        match items.as_slice() {
            [] => {}
            [one] => left.push(one.clone()),
            [most @ .., last] => left.push(format!("{} and {last}", most.join(", "))),
        }
        left.extend(others);
        name_each(left, &self.passkeys, "passkeys can't be moved");
        name_each(left, &self.bad_keys, "the two-factor key didn't make sense, so it's in the notes instead");
        name_each(left, &self.lost, "it points at another entry that couldn't be found, so check its password");
        name_each(left, &self.uneven, "its line had an extra comma or separator, so check its password");
        self.found
    }
}

/// Names the first few and counts the rest.
fn name_each(left: &mut Vec<String>, titles: &[String], what: &str) {
    left.extend(titles.iter().take(5).map(|title| format!("{}: {what}", short(title))));
    if titles.len() > 5 {
        left.push(format!("{} more like that: {what}", titles.len() - 5));
    }
}

fn short(title: &str) -> String {
    let title: String = title.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    match title.char_indices().nth(40) {
        Some((at, _)) => format!("{}…", title[..at].trim_end()),
        None => title,
    }
}

// ---------------------------------------------------------------- small things several readers need

/// "https://www.example.com:8443/login?x" is example.com. Something that isn't an address stays as it is.
fn site(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    // Android apps are saved as android://<signature>@com.example.app/.
    let host = host.rsplit('@').next().unwrap_or_default();
    let host = host
        .split_once(':')
        .filter(|(_, port)| !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()))
        .map_or(host, |(host, _)| host);
    let host = host.strip_prefix("www.").unwrap_or(host);
    if host.is_empty() || host.contains(char::is_whitespace) { url } else { host }
}

fn looks_like_address(text: &str) -> bool {
    let text = text.trim();
    if text.is_empty() || text.contains(char::is_whitespace) {
        return false;
    }
    if text.split_once("://").is_some_and(|(kind, rest)| !rest.is_empty() && kind.chars().all(|c| c.is_ascii_alphanumeric())) {
        return true;
    }
    let host = text.split(['/', '?', '#']).next().unwrap_or_default();
    let host = host.split(':').next().unwrap_or_default();
    let ending = host.rsplit('.').next().unwrap_or_default();
    host.contains('.')
        && !host.starts_with('.')
        && host.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '.')
        && ending.len() >= 2
        && ending.chars().all(char::is_alphabetic)
        && !host.contains("..")
}

fn looks_like_email(text: &str) -> bool {
    let text = text.trim();
    text.split_once('@').is_some_and(|(name, host)| !name.is_empty() && !text.contains([':', '/']) && looks_like_address(host))
}

/// Tidies a folder path. Apps disagree on the separator and on whether there's one at the start.
fn path(text: &str, separator: char) -> String {
    text.split(separator).map(str::trim).filter(|part| !part.is_empty()).collect::<Vec<_>>().join("/")
}

/// A time as unix seconds: a count of seconds or milliseconds, or "2024-01-31T09:30:00Z". 0 if it's anything else.
fn when(text: &str) -> u64 {
    let text = text.trim();
    if !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit()) {
        return match text.parse::<u64>() {
            Ok(n) if n >= 100_000_000_000_000 => n / 1_000_000,
            Ok(n) if n >= 100_000_000_000 => n / 1000,
            Ok(n) if n >= 100_000_000 => n,
            _ => 0,
        };
    }
    iso(text).and_then(|n| u64::try_from(n).ok()).unwrap_or(0)
}

fn iso(text: &str) -> Option<i64> {
    let number = |from: usize, to: usize| text.get(from..to).filter(|t| t.bytes().all(|b| b.is_ascii_digit()))?.parse::<i64>().ok();
    let (year, month, day) = (number(0, 4)?, number(5, 7)?, number(8, 10)?);
    if text.get(4..5) != Some("-") || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let time = match (number(11, 13), number(14, 16)) {
        (Some(hour), Some(minute)) => hour * 3600 + minute * 60 + number(17, 19).unwrap_or(0),
        _ => 0,
    };
    let zone = text.get(16..).and_then(|rest| rest.find(['+', '-']).map(|at| 16 + at)).and_then(|at| {
        let seconds = number(at + 1, at + 3)? * 3600 + number(at + 4, at + 6).or(number(at + 3, at + 5)).unwrap_or(0) * 60;
        Some(if text.as_bytes()[at] == b'-' { -seconds } else { seconds })
    });
    // Days since 1970, counting years from March so the leap day comes last.
    let (year, month) = if month > 2 { (year, month - 3) } else { (year - 1, month + 9) };
    let days = 365 * year + year / 4 - year / 100 + year / 400 + (153 * month + 2) / 5 + day - 1 - 719_468;
    Some(days * 86_400 + time - zone.unwrap_or(0))
}
