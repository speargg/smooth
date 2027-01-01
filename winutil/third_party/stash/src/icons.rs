//! Company logos, built in so nothing has to be fetched. See `assets/LOGO-CREDITS.txt` for where they come from.
//! `assets/logos.txt` has a line per logo: where its picture (lossless WebP) lies, its name, its other names and its sites (tests/make_icons.py).

use crate::{groups::COLOURS, own::{self, Shelf}, signs};
use std::{borrow::Cow, cell::RefCell};

pub const SIZE: usize = 52;

/// Words people add to a title that don't change whose login it is: "My Telstra", "NAB Internet Banking", "GitHub (work)".
const EXTRA: &[&str] = &[
    "my", "the", "account", "accounts", "login", "logins", "log", "in", "signin", "sign", "online", "app", "website", "web", "site", "portal", "com", "au",
    "www", "australia", "australian", "aus", "aust", "work", "personal", "private", "business", "home", "family", "shared", "old", "new", "main", "alt",
    "second", "admin", "password", "2fa", "mfa", "code", "internet", "netbank", "netbanking", "banking", "id", "email", "mobile", "user", "me", "and", "s", "credit", "card",
];

/// Sign-in pages many products share. A title that names one of those products says more than the address does.
const SHARED: &[&str] = &["google", "microsoft", "apple", "amazon", "facebook", "atlassian", "yahoo", "zoho", "sony", "adobe"];

static LOGOS: &[u8] = include_bytes!("../assets/logos.bin");

/// From here on come those of someone's own.
const OWN: u16 = 40_000;
const _: () = assert!(own::MOST * 2 < (PLAIN - OWN) as usize);
/// From here on come the plain ones from `signs`, each in every colour.
const PLAIN: u16 = 50_000;
/// What a chosen plain one is kept as starts with this, which no logo's name does.
const PLAIN_NAME: &str = "plain:";

thread_local! {
    /// Those of someone's own, for as long as they're open. Only what draws needs them, which is all on one thread.
    static SHELF: RefCell<Shelf> = RefCell::default();
}

/// A line per logo, as `tests/make_icons.py` writes it.
static TEXT: &str = include_str!("../assets/logos.txt");
const LOGOS_HERE: usize = lines();
const _: () = assert!(LOGOS_HERE < OWN as usize);

/// Where each logo's line starts in `TEXT`.
static LINES: [u32; LOGOS_HERE] = starts();
// Where to find what each logo is called, its names (a logo's own beats another one's nickname) and its sites. All worked out while this
// is compiled, so that starting takes no time for it and nothing of it has to be kept in memory. Each has room for half as many again.
#[allow(long_running_const_eval)]
static OWN_NAMES: Table<10_369> = Table::of(Words::Own);
#[allow(long_running_const_eval)]
static NAMES: Table<13_063> = Table::of(Words::Names);
#[allow(long_running_const_eval)]
static SITES: Table<4_093> = Table::of(Words::Sites);

#[derive(Clone, Copy, PartialEq)]
enum Words {
    Own,
    Names,
    Sites,
}

const fn lines() -> usize {
    let (text, mut at, mut many) = (TEXT.as_bytes(), 0, 0);
    while at < text.len() {
        if text[at] == b'\n' {
            many += 1;
        }
        at += 1;
    }
    many
}

const fn starts() -> [u32; LOGOS_HERE] {
    let (text, mut out) = (TEXT.as_bytes(), [0; LOGOS_HERE]);
    let (mut at, mut line) = (0, 1);
    while at < text.len() && line < LOGOS_HERE {
        if text[at] == b'\n' {
            out[line] = at as u32 + 1;
            line += 1;
        }
        at += 1;
    }
    out
}

const fn ends(byte: u8) -> bool {
    byte == b' ' || byte == b'\n'
}

/// Words of `TEXT`, by where they start. Each is in the first free place from the one that its letters add up to.
struct Table<const ROOM: usize>([u32; ROOM]);

impl<const ROOM: usize> Table<ROOM> {
    const FREE: u32 = u32::MAX;

    const fn of(what: Words) -> Self {
        let mut out = Self([Self::FREE; ROOM]);
        // A logo's own name goes before any nickname, so those take a second round.
        out.add(what, true);
        if !matches!(what, Words::Own) {
            out.add(what, false);
        }
        out
    }

    const fn add(&mut self, what: Words, own: bool) {
        let text = TEXT.as_bytes();
        let (mut at, mut word) = (0, 0);
        while at < text.len() {
            let (mut start, mut dot) = (at, false);
            while at < text.len() && !ends(text[at]) {
                dot |= text[at] == b'.';
                at += 1;
            }
            let hidden = text[start] == b'~';
            while start < at && (text[start] == b'=' || text[start] == b'~') {
                start += 1;
            }
            let wanted = match what {
                _ if word < 2 => false,
                Words::Own => word == 2,
                Words::Names if own => word == 2 && !hidden,
                Words::Names => word > 2 && !dot,
                Words::Sites => word > 2 && dot && !own,
            };
            if wanted {
                self.put(start, at, matches!(what, Words::Sites));
            }
            word = if at < text.len() && text[at] == b'\n' { 0 } else { word + 1 };
            at += 1;
        }
    }

    /// If it's there already, the first one stays, or it's the last that counts.
    const fn put(&mut self, start: usize, end: usize, last: bool) {
        let mut place = sum(TEXT.as_bytes(), start, end) as usize % ROOM;
        while self.0[place] != Self::FREE {
            if is(self.0[place], TEXT.as_bytes(), start, end) {
                if last {
                    self.0[place] = start as u32;
                }
                return;
            }
            place = (place + 1) % ROOM;
        }
        self.0[place] = start as u32;
    }

    /// Where in `TEXT` this word is.
    fn find(&self, word: &str) -> Option<u32> {
        let mut place = sum(word.as_bytes(), 0, word.len()) as usize % ROOM;
        while self.0[place] != Self::FREE {
            if is(self.0[place], word.as_bytes(), 0, word.len()) {
                return Some(self.0[place]);
            }
            place = (place + 1) % ROOM;
        }
        None
    }

    fn all(&self) -> impl Iterator<Item = u32> {
        self.0.iter().copied().filter(|at| *at != Self::FREE)
    }
}

const fn sum(letters: &[u8], mut at: usize, end: usize) -> u32 {
    let mut sum = 0x811C_9DC5_u32;
    while at < end {
        sum = (sum ^ letters[at] as u32).wrapping_mul(0x0100_0193);
        at += 1;
    }
    sum
}

/// Is the word of `TEXT` that starts there this one?
const fn is(there: u32, letters: &[u8], mut at: usize, end: usize) -> bool {
    let (text, mut there) = (TEXT.as_bytes(), there as usize);
    while at < end {
        if there >= text.len() || text[there] != letters[at] || ends(letters[at]) {
            return false;
        }
        (at, there) = (at + 1, there + 1);
    }
    there >= text.len() || ends(text[there])
}

fn word(at: u32) -> &'static str {
    TEXT[at as usize..].split([' ', '\n']).next().unwrap_or_default()
}

/// The logo with this word in its line.
fn of(at: u32) -> u16 {
    LINES.partition_point(|start| *start <= at) as u16 - 1
}

/// Each word of a logo's line: where its picture lies in `LOGOS` and how long it is, its name, its other names and its sites.
fn line(icon: u16) -> std::str::Split<'static, char> {
    LINES.get(usize::from(icon)).map_or("", |start| TEXT[*start as usize..].lines().next().unwrap_or_default()).split(' ')
}

/// What a logo is called.
fn called(icon: u16) -> Option<&'static str> {
    line(icon).nth(2).map(|own| own.trim_start_matches(['~', '=']))
}

/// The logo with this name, and whether a longer title may start with it. Everyday words and very short names have to be the whole title.
fn named(name: &str) -> Option<(u16, bool)> {
    NAMES.find(name).map(|at| (of(at), TEXT.as_bytes()[at as usize - 1] != b'='))
}

fn is_shared(icon: u16) -> bool {
    SHARED.iter().any(|name| named(name).is_some_and(|(at, _)| at == icon))
}

/// Puts these in the place of the ones of someone's own there were. True if they aren't the same: then nothing that was drawn counts.
pub fn put(logos: Vec<own::Logo>) -> bool {
    SHELF.with_borrow_mut(|shelf| {
        let new = shelf.logos != logos;
        if new {
            *shelf = Shelf::new(logos);
        }
        new
    })
}

pub fn is_own(icon: u16) -> bool {
    (OWN..PLAIN).contains(&icon)
}

/// Someone's own, in the order they're kept in.
pub fn all_own() -> Vec<u16> {
    (0..SHELF.with_borrow(|shelf| shelf.logos.len())).map(|at| OWN + at as u16).collect()
}

/// The one of someone's own that this is.
pub fn own(icon: u16) -> Option<own::Logo> {
    let at = usize::from(icon.checked_sub(OWN).filter(|_| is_own(icon))?);
    SHELF.with_borrow(|shelf| shelf.logos.get(at).cloned())
}

pub fn squash(text: &str) -> String {
    text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// The logo of a web address, or of whatever it's under: "ib.nab.com.au" is nab.com.au.
fn site(host: &str) -> Option<u16> {
    let host = host.trim_end_matches('.');
    std::iter::successors(Some(host), |rest| rest.split_once('.').map(|(_, rest)| rest)).filter(|rest| rest.contains('.')).find_map(|rest| SITES.find(rest)).map(of)
}

/// The name in an address that no logo lists: "netflix" in "www.netflix.de". Everyday words don't count, as anyone may own those.
fn site_name(host: &str) -> Option<u16> {
    let labels: Vec<&str> = host.split('.').filter(|l| !l.is_empty()).collect();
    let last = labels.len().checked_sub(1)?;
    let two_part = last > 1 && labels[last].len() == 2 && ["com", "co", "net", "org", "gov", "edu", "ac", "id", "asn"].contains(&labels[last - 1]);
    let label = labels[last.saturating_sub(if two_part { 2 } else { 1 })];
    named(&squash(label)).filter(|(_, starts)| *starts).map(|(at, _)| at)
}

/// The icon for a login, by its title and its site ("my.nab.com.au"; just "nab" also does). When in doubt there's none: a letter
/// is better than someone else's logo.
pub fn find(name: &str, host: &str) -> Option<u16> {
    let (title, bare, words) = parts(name);
    let own = |find: &dyn Fn(&Shelf) -> Option<usize>| SHELF.with_borrow(find).map(|at| OWN + at as u16);
    own(&|shelf| shelf.find(&title, &bare, host.trim().to_lowercase().trim_end_matches('.'))).or_else(|| built_in(name, host, (&title, &bare, &words))).or_else(|| own(&|shelf| shelf.begins(&words)))
}

/// A title in small letters, the same without the words that say nothing, and each word.
pub fn parts(name: &str) -> (String, String, Vec<String>) {
    let words: Vec<String> = name.split(|c: char| !c.is_alphanumeric() && c != '\'' && c != '’').map(squash).filter(|w| !w.is_empty()).collect();
    let bare = words.iter().filter(|w| !EXTRA.contains(&w.as_str()) && w.parse::<u32>().is_err()).map(String::as_str).collect();
    (squash(name), bare, words)
}

fn built_in(name: &str, host: &str, (title, bare, words): (&str, &str, &[String])) -> Option<u16> {
    let host = host.trim().to_lowercase();
    // Some exports use the address as the title, or an Android app's name, which is an address backwards.
    let first = name.trim().split_once("://").map_or(name.trim(), |(_, rest)| rest).split([' ', '/', '(']).next().unwrap_or_default().to_lowercase();
    // As it's written, and as it's read if it's one backwards. "au.indeed.com" looks like that too, so the first goes first.
    let address = |text: &str| -> Option<(String, String)> {
        let text = text.rsplit('@').next().unwrap_or_default();
        let labels: Vec<&str> = text.split('.').collect();
        if labels.len() < 2 || labels.iter().any(|l| l.is_empty()) {
            return None;
        }
        let backwards = labels.len() > 2 && ["com", "au", "org", "net", "io", "co", "tv", "me"].contains(&labels[0]);
        Some((text.to_owned(), if backwards { labels.into_iter().rev().collect::<Vec<_>>().join(".") } else { text.to_owned() }))
    };
    let listed = |(written, read): &(String, String)| site(written).or_else(|| site(read));
    let exact = named(title);
    let from_site = address(&host).as_ref().and_then(listed);
    // Without a title of its own a login is called after its address, which then says nothing more.
    let exact = exact.filter(|_| from_site.is_none() || !host.split('.').any(|label| squash(label) == title));
    match (exact, from_site) {
        // "Gmail" at accounts.google.com is Gmail, and "Origin" at originenergy.com.au isn't the other Origin.
        (Some((at, distinct)), Some(site)) => return Some(if distinct || is_shared(site) { at } else { site }),
        (Some((at, _)), None) => return Some(at),
        (None, Some(site)) if !is_shared(site) => return Some(site),
        _ => {}
    }
    named(bare).map(|(at, _)| at)
        .or_else(|| (1..words.len()).rev().map(|n| words[..n].concat()).filter(|start| start.len() >= 4).find_map(|start| named(&start).filter(|(_, starts)| *starts).map(|(at, _)| at)))
        .or(from_site)
        .or_else(|| address(&first).and_then(|address| listed(&address).or_else(|| site_name(&address.1))))
        .or_else(|| site_name(&host))
}

/// A plain icon in one of the group colours.
pub fn plain(which: usize, colour: usize) -> u16 {
    PLAIN + (which * COLOURS.len() + colour % COLOURS.len()) as u16
}

/// Which plain one that is, and in which colour.
pub fn is_plain(icon: u16) -> Option<(usize, usize)> {
    let at = usize::from(icon.checked_sub(PLAIN)?);
    Some((at / COLOURS.len(), at % COLOURS.len()))
}

/// How many logos there are.
pub fn many() -> usize {
    LINES.len()
}

/// What a chosen icon is kept as. Places among the logos change when there are more, but this doesn't.
pub fn kept_as(icon: u16) -> String {
    if let Some(own) = own(icon) {
        return format!("{}{}", own::KEPT, own.id);
    }
    match is_plain(icon) {
        Some((which, colour)) => format!("{PLAIN_NAME}{}:{colour}", signs::about(which).map_or("", |(name, _)| name)),
        None => called(icon).unwrap_or_default().to_owned(),
    }
}

/// The icon that was kept as this. None if this version doesn't have it.
pub fn chosen(kept: &str) -> Option<u16> {
    let own = |find: &dyn Fn(&Shelf) -> Option<usize>| SHELF.with_borrow(find).map(|at| OWN + at as u16);
    if let Some(id) = kept.strip_prefix(own::KEPT) {
        return own(&|shelf| shelf.by_id(id));
    }
    // A logo that isn't built in any more may be one of someone's own by now.
    let Some(rest) = kept.strip_prefix(PLAIN_NAME) else { return OWN_NAMES.find(kept).map(of).or_else(|| own(&|shelf| shelf.by_name(kept))) };
    let (name, colour) = rest.split_once(':')?;
    Some(plain(signs::called(name)?, colour.parse().ok()?))
}

/// What to call it.
pub fn label(icon: u16) -> Cow<'static, str> {
    if let Some(own) = own(icon) {
        return own.name.into();
    }
    match is_plain(icon) {
        Some((which, _)) => signs::about(which).map_or("", |(name, _)| name).into(),
        None => called(icon).unwrap_or_default().into(),
    }
}

/// The logos with this in one of their names, best first.
pub fn search(text: &str) -> Vec<u16> {
    let text = squash(text);
    if text.is_empty() {
        return Vec::new();
    }
    let mut found: Vec<(u8, usize, u16)> = Vec::new();
    for (at, own) in (0..LINES.len() as u16).filter_map(|at| Some((at, called(at)?))) {
        let rank = if own == text { 0 } else if own.starts_with(&text) { 2 } else if own.contains(&text) { 4 } else { continue };
        found.push((rank, own.len(), at));
    }
    for (name, at) in NAMES.all().map(|at| (word(at), at)) {
        if name == text {
            found.push((1, name.len(), of(at)));
        } else if name.starts_with(&text) {
            found.push((3, name.len(), of(at)));
        }
    }
    found.sort_unstable();
    let mut seen = std::collections::HashSet::new();
    found.into_iter().map(|(.., at)| at).filter(|at| seen.insert(*at)).collect()
}

/// Someone's own with this in one of their names, or all of them.
pub fn search_own(text: &str) -> Vec<u16> {
    let text = squash(text);
    let fits = |icon: &u16| own(*icon).is_some_and(|own| text.is_empty() || std::iter::once(&own.name).chain(&own.also).any(|name| squash(name).contains(&text)));
    all_own().into_iter().filter(fits).collect()
}

/// The address of the site a logo belongs to, if it's known.
pub fn home(icon: u16) -> Option<&'static str> {
    let own = called(icon)?;
    let sites = || line(icon).skip(3).filter(|word| word.contains('.'));
    let its = |ending: &str| sites().find(|site| site.strip_suffix(ending) == Some(own));
    its(".com").or_else(|| its(".com.au")).or_else(|| sites().next())
}

/// The logo's pixels as RGBA, `SIZE` by `SIZE`.
pub fn pixels(icon: u16) -> Option<Vec<u8>> {
    if let Some(own) = own(icon) {
        return own.pixels();
    }
    if let Some((which, colour)) = is_plain(icon) {
        return signs::pixels(which, colour);
    }
    let mut place = line(icon).map(|number| number.parse::<usize>().ok());
    let (start, length) = (place.next()??, place.next()??);
    let picture = image::load_from_memory(LOGOS.get(start..start + length)?).ok()?.into_rgba8();
    (picture.dimensions() == (SIZE as u32, SIZE as u32)).then(|| picture.into_raw())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// Every way to look something up, held against the list as it's written.
    #[test]
    fn everything_in_the_list_is_found() {
        let lines: Vec<Vec<&str>> = TEXT.lines().map(|line| line.split(' ').collect()).collect();
        assert_eq!(lines.len(), many());
        let (mut own, mut names, mut sites) = (HashMap::new(), HashMap::new(), HashMap::new());
        for (at, words) in lines.iter().enumerate() {
            let name = words[2].trim_start_matches(['~', '=']);
            assert_eq!(called(at as u16), Some(name));
            assert!(pixels(at as u16).is_some(), "{name}");
            own.entry(name).or_insert(at as u16);
            if !words[2].starts_with('~') {
                names.entry(name).or_insert((at as u16, !words[2].starts_with('=')));
            }
        }
        for (at, words) in lines.iter().enumerate() {
            for word in &words[3..] {
                if word.contains('.') {
                    sites.insert(*word, at as u16);
                } else {
                    names.entry(word.trim_start_matches('=')).or_insert((at as u16, !word.starts_with('=')));
                }
            }
        }
        assert_eq!((OWN_NAMES.all().count(), NAMES.all().count(), SITES.all().count()), (own.len(), names.len(), sites.len()));
        assert!(own.iter().all(|(name, at)| OWN_NAMES.find(name).map(of) == Some(*at)));
        assert!(names.iter().all(|(name, known)| super::named(name) == Some(*known)));
        assert!(sites.iter().all(|(site, at)| SITES.find(site).map(of) == Some(*at)));
        for nothing in ["", " ", "no such name", "goog", "googlee", "\n", "10play tenplay"] {
            assert!(super::named(nothing).is_none() && OWN_NAMES.find(nothing).is_none() && SITES.find(nothing).is_none(), "{nothing:?}");
        }
    }

    #[test]
    fn a_chosen_icon_is_found_again() {
        assert!(many() < usize::from(OWN));
        for icon in [find("Google", "").unwrap(), find("Discord", "").unwrap(), plain(9, 5), plain(signs::MANY - 1, 7)] {
            assert_eq!(chosen(&kept_as(icon)), Some(icon));
            assert!(pixels(icon).is_some());
        }
        assert_eq!(chosen("no such logo"), None);
        assert_eq!(chosen("plain:game:x"), None);
        assert_eq!(chosen("plain:nothing:1"), None);
        // No two logos are kept as the same.
        assert!((0..many() as u16).all(|icon| chosen(&kept_as(icon)) == Some(icon)));
    }

    #[test]
    fn logos_are_looked_up_by_name() {
        assert_eq!(search("goog")[0], find("Google", "").unwrap());
        assert_eq!(label(search("Discord")[0]), "discord");
        assert!(search("  ").is_empty() && search("qqqqzz").is_empty());
    }
}
