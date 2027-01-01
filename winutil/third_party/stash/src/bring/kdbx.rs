//! KeePass databases, and the XML that KeePass 2 exports.

use super::{BIGGEST_TEXT, BINNED, Bag, DAMAGED, Entry, FILE, Found, LONGEST_PATH, MOST_LOGINS, OLDER, TOO_BIG, Trouble, UNKNOWN, locks, unreadable, when};
use crate::keepass::{self, OpenError};
use ::keepass::Database;
use quick_xml::{Reader, events::Event};
use std::{cell::Cell, collections::HashMap};
use zeroize::Zeroizing;

/// An entry as KeePass has it: named fields, of which only five have names everyone agrees on.
#[derive(Default)]
struct Item {
    id: String,
    fields: Vec<(String, Zeroizing<String>)>,
    tags: String,
    folder: String,
    changed: u64,
    files: usize,
    /// It has had another password.
    older: bool,
    binned: bool,
}

impl Item {
    fn get(&self, key: &str) -> Option<&str> {
        self.fields.iter().find(|(name, _)| name == key).map(|(_, value)| value.as_str())
    }
}

pub fn is_database(bytes: &[u8]) -> bool {
    bytes.starts_with(b"\x03\xd9\xa2\x9a")
}

pub fn read(bytes: &[u8], password: Option<&str>, key_file: Option<&[u8]>) -> Result<Found, Trouble> {
    let new = bytes.get(4..8) == Some(b"\x67\xfb\x4b\xb5");
    match bytes.get(10).filter(|_| new) {
        Some(0..=2) => return unreadable("That file is from a very old KeePass. Open it in KeePass, save it there and bring it again."),
        Some(5..) => return unreadable("That file is from a newer KeePass than this app knows. In KeePass, use File, Export, KeePass XML (2.x)."),
        _ => {}
    }
    if password.is_none() && key_file.is_none() {
        return Err(Trouble::NeedsPassword);
    }
    match work(bytes) {
        None => return unreadable(DAMAGED),
        Some(false) => return unreadable(locks::TOO_MUCH_WORK),
        Some(true) => {}
    }
    // The keepass crate wasn't written with made-up files in mind. On a thread of its own it has plenty of stack for
    // deep nesting, and if it panics that's an error here and nothing more.
    let opened = std::thread::scope(|scope| {
        let open = || keepass::unlock(bytes, password.unwrap_or_default(), key_file).map(|database| items(&database));
        std::thread::Builder::new().stack_size(64 << 20).spawn_scoped(scope, open).ok()?.join().ok()
    });
    match opened {
        Some(Ok(mut items)) => {
            // KeePass 1 files say when, but the crate gives today for all of them.
            items.iter_mut().filter(|_| !new).for_each(|item| item.changed = 0);
            Ok(bring(items))
        }
        Some(Err(OpenError::WrongKey)) if password.is_none() => Err(Trouble::NeedsPassword),
        Some(Err(OpenError::WrongKey)) => Err(Trouble::WrongPassword),
        _ => unreadable("That KeePass file couldn't be read. It's damaged, or locked in a way only KeePass itself can open."),
    }
}

/// Whether opening it is a reasonable amount of work. `None` if the start of the file makes no sense.
fn work(bytes: &[u8]) -> Option<bool> {
    let part = |at: usize, len: usize| bytes.get(at..at.checked_add(len)?);
    let number = |at: usize, len: usize| part(at, len).map(|b| b.iter().rev().fold(0u64, |n, b| n << 8 | u64::from(*b)));
    const MOST_ROUNDS: u64 = 1_000_000_000;
    if number(4, 4)? == 0xb54b_fb65 {
        return Some(number(120, 4)? <= MOST_ROUNDS);
    }
    let major = number(10, 2)?;
    // Version 4 has longer lengths and keeps its settings in a list inside one field.
    let wide = if major >= 4 { 4 } else { 2 };
    let mut at = 12;
    let mut fine = true;
    loop {
        let (kind, len) = (number(at, 1)?, usize::try_from(number(at + 1, wide)?).ok()?);
        let start = at + 1 + wide;
        part(start, len)?;
        match (kind, major) {
            (0, _) => return Some(fine),
            // Short ones would trip up the crate.
            (3 | 10, _) if len < 4 => return None,
            (6, 3) => fine &= number(start, len.min(8))? <= MOST_ROUNDS,
            (11, 4..) => {
                let (mut at, end) = (start + 2, start + len);
                let (mut memory, mut passes) = (0, 1);
                while at < end && number(at, 1)? != 0 {
                    let name = usize::try_from(number(at + 1, 4)?).ok()?;
                    let key = part(at + 5, name)?;
                    let size = usize::try_from(number(at + 5 + name, 4)?).ok()?;
                    let value = at + 9 + name;
                    part(value, size)?;
                    match key {
                        b"M" => memory = number(value, size.min(8))? / 1024,
                        b"I" => passes = number(value, size.min(8))?,
                        b"P" => fine &= number(value, size.min(8))? <= 64,
                        b"R" => fine &= number(value, size.min(8))? <= MOST_ROUNDS,
                        _ => {}
                    }
                    at = value + size;
                }
                fine &= memory <= locks::MOST_MEMORY && memory.saturating_mul(passes) <= locks::MOST_WORK;
            }
            _ => {}
        }
        at = start + len;
    }
}

fn items(database: &Database) -> Vec<Item> {
    let bin = database.meta.recyclebin_uuid;
    let mut items = Vec::new();
    let mut groups = vec![(database.root().id(), String::new(), false)];
    while let Some((id, folder, binned)) = groups.pop() {
        let Some(group) = database.group(id) else { continue };
        for entry in group.entries() {
            let mut fields: Vec<_> =
                entry.fields.iter().map(|(name, value)| (name.clone(), Zeroizing::new(value.as_str().to_owned()))).collect();
            fields.sort_by(|a, b| a.0.cmp(&b.0));
            let past = entry.history.iter().flat_map(|h| h.get_entries());
            items.push(Item {
                id: entry.id().uuid().simple().to_string(),
                fields,
                tags: entry.tags.join(", "),
                folder: folder.clone(),
                changed: entry.times.last_modification.map_or(0, |t| t.and_utc().timestamp().try_into().unwrap_or(0)),
                files: entry.attachments().count(),
                older: past.into_iter().any(|old| old.get("Password").is_some_and(|p| !p.is_empty() && Some(p) != entry.get("Password"))),
                binned,
            });
        }
        // The last one added is the first one read.
        for child in group.groups().collect::<Vec<_>>().into_iter().rev() {
            let binned = binned || bin == Some(child.id().uuid());
            let folder = if folder.is_empty() { child.name.clone() } else { format!("{folder}/{}", child.name) };
            groups.push((child.id(), folder, binned));
        }
    }
    items
}

fn bring(items: Vec<Item>) -> Found {
    let mut bag = Bag::new("KeePass");
    let by_id: HashMap<&str, &Item> = items.iter().map(|item| (item.id.as_str(), item)).collect();
    // One long note that every entry points at could otherwise fill the memory.
    let room = Cell::new(BIGGEST_TEXT);
    for item in &items {
        if item.binned {
            bag.keep(BINNED, 1);
            continue;
        }
        // KeePass 1 hides its own settings among the entries.
        if item.get("Title") == Some("Meta-Info") && item.get("UserName") == Some("SYSTEM") && item.get("URL") == Some("$") {
            continue;
        }
        let field = |key: &str| follow(&by_id, item.get(key).unwrap_or_default(), &room);
        let mut entry = Entry {
            title: field("Title").to_string(),
            username: field("UserName").to_string(),
            password: field("Password"),
            url: field("URL").to_string(),
            notes: field("Notes"),
            folder: item.folder.trim_matches('/').to_owned(),
            changed: item.changed,
            ..Entry::default()
        };
        if [&*entry.password, &entry.username, &entry.url].iter().any(|text| reference(text).is_some_and(|(_, inside)| inside.contains('@'))) {
            bag.lost.push(entry.title.trim().to_owned());
        }
        // Each plugin and app has fields of its own for a key, and an entry can have more than one set.
        let mut broken = false;
        for family in ["otp", "TOTP", "TimeOtp", "HmacOtp"] {
            let own = || item.fields.iter().filter(|(name, _)| keepass::is_code_field(name) && name.starts_with(family));
            match keepass::code_of(|key| own().find(|(name, _)| name == key).map(|(_, value)| value.as_str()), &entry.title, &entry.username) {
                Some(code) if entry.codes.iter().any(|c| c.secret == code.secret) => {}
                Some(code) => entry.codes.push(code),
                None => {
                    own().for_each(|(name, value)| entry.note(name, value));
                    broken |= own().any(|(name, value)| name != "TOTP Settings" && !value.trim().is_empty());
                }
            }
        }
        let mut passkey = false;
        for (name, value) in &item.fields {
            match name.as_str() {
                "Title" | "UserName" | "Password" | "URL" | "Notes" => {}
                name if keepass::is_code_field(name) => {}
                // KeePassXC's names for the second key and on, when a login came from 1Password with several.
                name if name.starts_with("otp_") && value.starts_with("otpauth://") => entry.key(value),
                name if name.starts_with("KPEX_PASSKEY") => passkey = true,
                name if name.starts_with("KP2A_URL") => entry.web(value),
                name => entry.note(name, &follow(&by_id, value, &room)),
            }
        }
        entry.note("Tags", &item.tags);
        if broken {
            bag.bad_keys.push(entry.title.trim().to_owned());
        }
        if passkey {
            bag.passkey(&entry.title, &entry.url);
        }
        bag.keep(FILE, item.files);
        bag.keep(OLDER, usize::from(item.older));
        bag.add(entry);
    }
    bag.done()
}

/// The first {REF:…} in there: where it starts, and what's between the colon and the bracket.
fn reference(text: &str) -> Option<(usize, &str)> {
    let at = text.as_bytes().windows(5).position(|w| w.eq_ignore_ascii_case(b"{REF:"))?;
    let end = text[at..].find('}')?;
    Some((at, &text[at + 5..at + end]))
}

/// KeePass lets a field point at another entry's: {REF:P@I:46C9B1FFBD4ABC4BBB260C6190BAD20C}, alone or among other text.
fn follow(items: &HashMap<&str, &Item>, text: &str, room: &Cell<usize>) -> Zeroizing<String> {
    let look_up = |inside: &str| {
        let inside = inside.to_ascii_uppercase();
        let (field, id) = inside.split_once("@I:")?;
        let key = match field {
            "T" => "Title",
            "U" => "UserName",
            "P" => "Password",
            "A" => "URL",
            "N" => "Notes",
            _ => return None,
        };
        items.get(id.to_ascii_lowercase().as_str())?.get(key)
    };
    let mut text = Zeroizing::new(text.to_owned());
    // What it points at can point somewhere else. A few steps are plenty, and there's no going round in circles for ever.
    for _ in 0..5 {
        let mut out = Zeroizing::new(String::new());
        let mut rest = text.as_str();
        while let Some((at, inside)) = reference(rest) {
            let end = at + 5 + inside.len() + 1;
            match look_up(inside) {
                Some(value) => {
                    out.push_str(&rest[..at]);
                    out.push_str(value);
                }
                None => out.push_str(&rest[..end]),
            }
            rest = &rest[end..];
            if out.len() > room.get().min(1 << 20) {
                return text;
            }
        }
        out.push_str(rest);
        if out == text {
            break;
        }
        room.set(room.get().saturating_sub(out.len()));
        text = out;
    }
    text
}

// ---------------------------------------------------------------- XML

/// Walks the file from start to end, keeping only what's needed of where it is.
pub fn read_xml(source: &str) -> Result<Found, Trouble> {
    let mut reader = Reader::from_str(source);
    // So that <Value/> gets a start and an end like everything else.
    reader.config_mut().expand_empty_elements = true;
    let mut inside: Vec<String> = Vec::new();
    // The folders it's in: the path so far, and whether that's in the bin.
    let mut groups: Vec<(String, bool)> = Vec::new();
    let mut items = Vec::new();
    let mut item: Option<Item> = None;
    let (mut key, mut text, mut bin) = (String::new(), Zeroizing::new(String::new()), String::new());
    let mut value = Zeroizing::new(String::new());
    let mut past = 0;
    let mut old_passwords: Vec<Zeroizing<String>> = Vec::new();
    loop {
        match reader.read_event().map_err(|_| Trouble::Unreadable(DAMAGED.into()))? {
            Event::Start(tag) => {
                let name = tag.name().as_ref().to_owned();
                if inside.is_empty() && name != "KeePassFile" {
                    return unreadable(UNKNOWN);
                }
                if inside.len() > 500 {
                    return unreadable(DAMAGED);
                }
                match name.as_str() {
                    // This is the inside of a database that someone took out, and the values can't be read without the rest.
                    "Value"
                        if tag.attributes().flatten().any(|a| a.key.as_ref() == "Protected" && a.value.eq_ignore_ascii_case("true")) =>
                    {
                        return unreadable(
                            "The passwords in that file are still scrambled. In KeePass, use File, Export, KeePass XML (2.x) and bring that.",
                        );
                    }
                    "Group" => groups.push(groups.last().cloned().unwrap_or_default()),
                    "Entry" if past == 0 => {
                        if items.len() >= MOST_LOGINS {
                            return unreadable(TOO_BIG);
                        }
                        let (folder, binned) = groups.last().cloned().unwrap_or_default();
                        item = Some(Item { folder, binned, ..Item::default() });
                        old_passwords.clear();
                    }
                    "History" => past += 1,
                    "String" => {
                        key.clear();
                        value = Zeroizing::default();
                    }
                    _ => {}
                }
                text = Zeroizing::default();
                inside.push(name);
            }
            Event::Text(part) => text.push_str(&part.xml10_content()),
            Event::CData(part) => text.push_str(&part.xml10_content()),
            Event::GeneralRef(part) => match (part.resolve_char_ref(), &*part) {
                (Ok(Some(c)), _) => text.push(c),
                (_, "amp") => text.push('&'),
                (_, "lt") => text.push('<'),
                (_, "gt") => text.push('>'),
                (_, "quot") => text.push('"'),
                (_, "apos") => text.push('\''),
                _ => return unreadable(DAMAGED),
            },
            Event::End(_) => {
                let name = inside.pop().unwrap_or_default();
                let parent = inside.last().map(String::as_str).unwrap_or_default();
                match (parent, name.as_str(), &mut item) {
                    ("Meta", "RecycleBinUUID", _) => bin = text.trim().to_owned(),
                    ("Group", "UUID", _) => {
                        // An id of nothing but zeros means there's no bin.
                        if let Some(group) =
                            groups.last_mut().filter(|_| !bin.starts_with("AAAAAAAA") && !bin.is_empty() && bin == text.trim())
                        {
                            group.1 = true;
                        }
                    }
                    // The outermost group is the database itself, not a folder.
                    ("Group", "Name", _) if groups.len() > 1 => {
                        if let Some((path, _)) = groups.last_mut() {
                            if !path.is_empty() {
                                path.push('/');
                            }
                            path.push_str(&text);
                            path.truncate(path.floor_char_boundary(LONGEST_PATH));
                        }
                    }
                    ("Root" | "Group", "Group", _) => {
                        groups.pop();
                    }
                    (_, "History", _) => past -= 1,
                    ("String", "Key", _) => key = text.to_string(),
                    ("String", "Value", _) => value = std::mem::take(&mut text),
                    ("Entry", "String", Some(_)) if past > 0 && key == "Password" => old_passwords.push(std::mem::take(&mut value)),
                    ("Entry", "String", Some(item)) if past == 0 => {
                        if item.fields.len() > 10_000 {
                            return unreadable(TOO_BIG);
                        }
                        // Some other apps write a name twice. KeePass goes by the last one.
                        if let Some((name, _)) = item.fields.iter_mut().find(|(name, _)| *name == key) {
                            name.push_str(" (before)");
                        }
                        item.fields.push((std::mem::take(&mut key), std::mem::take(&mut value)))
                    }
                    ("Entry", "UUID", Some(item)) if past == 0 => item.id = id(&text),
                    ("Entry", "Tags", Some(item)) if past == 0 => item.tags = text.replace(';', ", "),
                    ("Entry", "Binary", Some(item)) if past == 0 => item.files += 1,
                    ("Times", "LastModificationTime", Some(item)) if past == 0 => item.changed = time(&text),
                    (_, "Entry", _) if past == 0 => {
                        if let Some(mut item) = item.take() {
                            item.older = old_passwords.iter().any(|old| !old.is_empty() && Some(old.as_str()) != item.get("Password"));
                            items.push(item);
                        }
                    }
                    _ => {}
                }
                text = Zeroizing::default();
            }
            Event::Eof => break,
            _ => {}
        }
    }
    // Stopping halfway isn't an error to the reader.
    if !inside.is_empty() || (items.is_empty() && !source.contains("<KeePassFile")) {
        return unreadable(DAMAGED);
    }
    Ok(bring(items))
}

/// KeePassXC writes times into XML the way they are inside a database: seconds since the year 1, in base64.
fn time(text: &str) -> u64 {
    match crate::otp::base64_decode(text).map(<[u8; 8]>::try_from) {
        Some(Ok(bytes)) => u64::from_le_bytes(bytes).saturating_sub(62_135_596_800),
        _ => when(text),
    }
}

/// Ids are base64 in XML, and plain hex in the places that refer to them.
fn id(text: &str) -> String {
    crate::otp::base64_decode(text).unwrap_or_default().iter().map(|b| format!("{b:02x}")).collect()
}
