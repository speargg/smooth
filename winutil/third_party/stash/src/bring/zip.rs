//! Exports that come as a zip: 1Password's .1pux, and what Proton Pass, Dashlane, Bitwarden and Raivo make.
//! Only as much of the format as those need.

use super::{BIGGEST_TEXT, DAMAGED, FILE, Found, MOST_LOGINS, Trouble, UNKNOWN, locks, unreadable};
use std::io::Read;
use zeroize::Zeroizing;

struct File<'a> {
    name: String,
    /// The bytes as stored.
    data: &'a [u8],
    packing: u16,
    check: u32,
    locked: bool,
    /// How strong the lock is, if it's the newer kind.
    strength: Option<u8>,
}

pub fn read(bytes: &[u8], password: Option<&str>, key_file: Option<&[u8]>) -> Result<Found, Trouble> {
    let files = list(bytes).ok_or_else(|| Trouble::Unreadable(DAMAGED.into()))?;
    if files.iter().any(|f| f.name == "[Content_Types].xml") {
        return unreadable("That's an Excel or Word file. Open it, choose Save As and pick CSV, then bring that.");
    }
    let base = |f: &File| f.name.rsplit('/').next().unwrap_or_default().to_ascii_lowercase();
    if files.iter().any(|f| base(f).ends_with(".pgp")) {
        return super::read_text("", "-----BEGIN PGP MESSAGE", None);
    }
    // Attachments can be text files too, but they're always in a folder of their own.
    let is_attachment = |f: &File| ["files", "attachments"].iter().any(|dir| f.name.split('/').rev().skip(1).any(|part| part == *dir));
    let is_export = |f: &File| {
        let name = base(f);
        !is_attachment(f)
            && (name == "export.data" || [".json", ".csv", ".xml", ".txt", ".kdbx", ".2fas"].iter().any(|end| name.ends_with(end)))
    };
    let (exports, others): (Vec<_>, Vec<_>) = files.iter().partition(|f| is_export(f));
    if exports.is_empty() {
        return unreadable(UNKNOWN);
    }
    let mut whole: Option<Found> = None;
    let mut trouble = None;
    let mut room = BIGGEST_TEXT;
    let mut strange = 0;
    for file in exports.iter().take(20) {
        let plain = file.open(password, room)?;
        room -= plain.len();
        if plain.is_empty() || plain.starts_with(b"PK\x03\x04") {
            strange += 1;
            continue;
        }
        if whole.as_ref().is_some_and(|all| all.logins.len() > MOST_LOGINS) {
            return unreadable(TOO_BIG);
        }
        match (super::read(&base(file), &plain, password, key_file), &mut whole) {
            (Ok(found), None) => whole = Some(found),
            (Ok(mut found), Some(all)) => {
                all.links.extend(found.links.iter().map(|(code, login)| (code + all.codes.len(), login + all.logins.len())));
                all.logins.append(&mut found.logins);
                all.codes.append(&mut found.codes);
                all.left.append(&mut found.left);
            }
            (Err(Trouble::Unreadable(why)), _) => {
                strange += 1;
                trouble.get_or_insert(Trouble::Unreadable(why));
            }
            (Err(locked), _) => return Err(locked),
        }
    }
    let Some(mut whole) = whole else { return Err(trouble.unwrap_or(Trouble::Unreadable(UNKNOWN.into()))) };
    strange += exports.len().saturating_sub(20);
    match strange {
        0 => {}
        1 => whole.left.push("1 file in the zip that didn't look like an export".into()),
        n => whole.left.push(format!("{n} files in the zip that didn't look like exports")),
    }
    // 1Password and Proton Pass say which entry an attachment belongs to, so those are counted by now.
    if !whole.left.iter().any(|line| line.ends_with(FILE.0) || line.ends_with(FILE.1)) {
        match others.iter().filter(|f| is_attachment(f) && !f.name.ends_with('/')).count() {
            0 => {}
            1 => whole.left.push(format!("1 {}", FILE.0)),
            n => whole.left.push(format!("{n} {}", FILE.1)),
        }
    }
    Ok(whole)
}

/// Reads the list at the end of the zip, which is the only one that's always right.
fn list(bytes: &[u8]) -> Option<Vec<File<'_>>> {
    let u16_at = |at: usize| Some(u16::from_le_bytes(bytes.get(at..at.checked_add(2)?)?.try_into().ok()?));
    let u32_at = |at: usize| Some(u32::from_le_bytes(bytes.get(at..at.checked_add(4)?)?.try_into().ok()?));
    // A comment of up to 64 KB can follow the last record.
    let last = bytes.len().checked_sub(22)?;
    let end = (last.saturating_sub(65_535)..=last).rev().find(|at| bytes[*at..].starts_with(b"PK\x05\x06"))?;
    let count = usize::from(u16_at(end + 10)?);
    let mut at = u32_at(end + 16)? as usize;
    let mut files = Vec::new();
    for _ in 0..count {
        if u32_at(at)? != 0x0201_4b50 {
            return None;
        }
        let (flags, mut packing, check) = (u16_at(at + 8)?, u16_at(at + 10)?, u32_at(at + 16)?);
        let size = u32_at(at + 20)? as usize;
        let (name, extra, comment) = (usize::from(u16_at(at + 28)?), usize::from(u16_at(at + 30)?), usize::from(u16_at(at + 32)?));
        let local = u32_at(at + 42)? as usize;
        let name_bytes = bytes.get(at + 46..at + 46 + name)?;
        let mut strength = None;
        let mut extras = bytes.get(at + 46 + name..at + 46 + name + extra)?;
        while let [a, b, c, d, rest @ ..] = extras {
            let (kind, len) = (u16::from_le_bytes([*a, *b]), usize::from(u16::from_le_bytes([*c, *d])));
            let Some((this, next)) = rest.split_at_checked(len) else { break };
            if let (0x9901, [_, _, _, _, strong, low, high, ..]) = (kind, this) {
                strength = Some(*strong);
                packing = u16::from_le_bytes([*low, *high]);
            }
            extras = next;
        }
        let start = local + 30 + usize::from(u16_at(local.checked_add(26)?)?) + usize::from(u16_at(local + 28)?);
        files.push(File {
            name: String::from_utf8_lossy(name_bytes).replace('\\', "/"),
            data: bytes.get(start..start.checked_add(size)?)?,
            packing,
            check,
            locked: flags & 1 != 0,
            strength,
        });
        at += 46 + name + extra + comment;
    }
    Some(files)
}

impl File<'_> {
    /// Unpacks no more than `room` bytes: a small zip can hold a file of any size.
    fn open(&self, password: Option<&str>, room: usize) -> Result<Zeroizing<Vec<u8>>, Trouble> {
        let damaged = || Trouble::Unreadable(DAMAGED.into());
        let opened = match (self.locked, self.strength) {
            (false, _) => None,
            (true, None) => {
                return unreadable("That zip has an old kind of lock this app can't open. Unzip it first, then bring the file inside.");
            }
            (true, Some(strength)) => {
                let password = password.ok_or(Trouble::NeedsPassword)?;
                if self.data.len() > room {
                    return unreadable(TOO_BIG);
                }
                Some(locks::open_zip(password, strength, self.data).ok_or_else(damaged)?.ok_or(Trouble::WrongPassword)?)
            }
        };
        let packed: &[u8] = opened.as_ref().map_or(self.data, |plain| plain);
        let mut plain = Zeroizing::new(Vec::new());
        let limit = room as u64 + 1;
        match self.packing {
            0 => packed.take(limit).read_to_end(&mut plain),
            8 => flate2::read::DeflateDecoder::new(packed).take(limit).read_to_end(&mut plain),
            _ => return Err(damaged()),
        }
        .map_err(|_| damaged())?;
        if plain.len() > room {
            return unreadable(TOO_BIG);
        }
        let mut check = flate2::Crc::new();
        check.update(&plain);
        // A locked file has its own, stronger check and may leave this one out.
        if opened.is_none() && check.sum() != self.check {
            return Err(damaged());
        }
        Ok(plain)
    }
}

const TOO_BIG: &str = "What's in that zip is too big to be a password export.";
