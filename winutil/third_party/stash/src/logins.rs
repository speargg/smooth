//! Saved passwords, and working out what an import would add to them.

use crate::{
    bring,
    otp::{Account, Algorithm, Kind},
    own,
    rows,
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use zeroize::Zeroizing;

/// How many earlier passwords a login keeps, and how many removed logins can be brought back.
const EARLIER: usize = 5;
pub const REMOVED: usize = 50;

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Login {
    /// Stays the same whatever else changes. Groups remember logins by it.
    pub id: String,
    pub title: String,
    pub username: String,
    pub password: Zeroizing<String>,
    pub url: String,
    /// Picked by hand. Without one, the logo goes by the name and the address.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default)]
    pub notes: Zeroizing<String>,
    /// Unix seconds, or 0 if nobody knows.
    #[serde(default)]
    pub changed: u64,
    /// Newest first, for when a site didn't take the new one after all.
    #[serde(default)]
    pub earlier: Vec<Earlier>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Earlier {
    pub password: Zeroizing<String>,
    pub until: u64,
}

/// The part of the store that always needs the master password.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Passwords {
    pub logins: Vec<Login>,
    /// Newest first.
    #[serde(default)]
    pub removed: Vec<Login>,
    /// Logos of someone's own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub logos: Vec<own::Logo>,
    /// Those that were removed, so that the folder doesn't bring them back.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub logos_gone: Vec<String>,
}

impl Login {
    pub fn new_id() -> Result<String, String> {
        let mut bytes = [0u8; 16];
        getrandom::fill(&mut bytes).map_err(|e| e.to_string())?;
        Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
    }

    pub fn set_password(&mut self, new: Zeroizing<String>, now: u64) {
        if self.password == new {
            return;
        }
        let old = std::mem::replace(&mut self.password, new);
        if !old.is_empty() {
            self.earlier.insert(0, Earlier { password: old, until: now });
            self.earlier.truncate(EARLIER);
        }
        self.changed = now;
    }
    /// Adds what the import knows and this doesn't. Nothing that's here is replaced, not even the password.
    pub fn fill(&mut self, from: &bring::Login, now: u64) {
        for (mine, theirs) in [(&mut self.title, &from.title), (&mut self.url, &from.url)] {
            if mine.trim().is_empty() {
                mine.clone_from(theirs);
            }
        }
        if self.password.is_empty() {
            self.set_password(from.password.clone(), now);
        }
        if self.notes.trim().is_empty() {
            self.notes.clone_from(&from.notes);
        } else if !holds(&tidy(&self.notes), &tidy(&from.notes)) {
            self.notes = Zeroizing::new([self.notes.as_str(), "\n\n", from.notes.trim()].concat());
        }
    }
}

/// What an import has that isn't here yet. Every login in it is in exactly one of these.
#[derive(Debug, Default, PartialEq)]
pub struct Compared {
    /// Positions in the import.
    pub new: Vec<usize>,
    pub same: usize,
    /// Here already, but the import knows more: an address, notes, or a password where there was none.
    /// Position in the import, then here. `Login::fill` adds it without replacing anything.
    pub fuller: Vec<(usize, usize)>,
    /// Here with another password: position in the import, then here.
    pub different: Vec<(usize, usize)>,
    pub new_codes: Vec<usize>,
    pub same_codes: usize,
}

fn plain(text: &str) -> String {
    text.trim().to_lowercase()
}

/// Notes without the differences that saving a file on another system makes.
fn tidy(notes: &str) -> Zeroizing<String> {
    Zeroizing::new(notes.trim().replace('\r', ""))
}

/// Is every line of the one in the other? "PIN: 1" isn't in "PIN: 12".
fn holds(notes: &str, wanted: &str) -> bool {
    let whole = |text: &str| Zeroizing::new(["\n", text, "\n"].concat());
    wanted.is_empty() || whole(notes).contains(whole(wanted).as_str())
}

/// The host, with the port if it's an unusual one: a router and a server at home often share the rest.
fn site(url: &str) -> String {
    let host = rows::whole_host(url);
    let start = url.split_once("://").map_or(url, |(_, rest)| rest).split(['/', '?', '#']).next().unwrap_or_default();
    match start.rsplit('@').next().and_then(|place| place.rsplit_once(':')) {
        Some((_, port)) if !host.is_empty() && port.parse::<u16>().is_ok_and(|p| p != 80 && p != 443) => format!("{host}:{port}"),
        _ => host,
    }
}

/// What two logins are told apart by.
struct Place {
    title: String,
    user: String,
    site: String,
    /// The title only says what the address does: "GitHub" for github.com.
    ordinary: bool,
    notes: Zeroizing<String>,
}

impl Place {
    fn of(title: &str, user: &str, url: &str, notes: &str) -> Self {
        let letters = |text: &str| text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
        let site = site(url);
        let ordinary = letters(&site).contains(&letters(title.trim().trim_start_matches("www.")));
        Self { title: plain(title), user: plain(user), site, ordinary, notes: tidy(notes) }
    }

    /// The same site and person. Two titles that both mean something and differ are two logins: "AWS live" and "AWS test".
    fn matches(&self, other: &Self) -> bool {
        self.user == other.user
            && if self.site == other.site && !self.site.is_empty() {
                self.title == other.title || self.ordinary || other.ordinary
            } else {
                (self.site.is_empty() || other.site.is_empty()) && self.title == other.title
            }
    }

    fn nameless(&self) -> bool {
        self.title.is_empty() && self.site.is_empty()
    }
}

/// Finds the logins like another by its person and its site or title. Many people use one address everywhere.
struct Places<'a> {
    all: &'a [Place],
    sites: HashMap<(&'a str, &'a str), Vec<usize>>,
    titles: HashMap<(&'a str, &'a str), Vec<usize>>,
}

impl<'a> Places<'a> {
    fn of(all: &'a [Place]) -> Self {
        let mut out = Self { all, sites: HashMap::new(), titles: HashMap::new() };
        for (at, place) in all.iter().enumerate() {
            out.sites.entry((&place.user, &place.site)).or_default().push(at);
            out.titles.entry((&place.user, &place.title)).or_default().push(at);
        }
        out
    }

    /// Every one that matches, in the order they're in.
    fn near(&self, place: &Place) -> Vec<usize> {
        let by = |map: &HashMap<(&str, &str), Vec<usize>>, what: &str| map.get(&(place.user.as_str(), what)).cloned().unwrap_or_default();
        let mut found = if place.site.is_empty() { Vec::new() } else { by(&self.sites, &place.site) };
        found.extend(by(&self.titles, &place.title));
        found.retain(|at| place.matches(&self.all[*at]));
        found.sort_unstable();
        found.dedup();
        found
    }
}

/// Finds what the import has that was here already, or that it has twice: which of `all` each login without a place is.
pub fn place_rest(found: &bring::Found, places: &mut [Option<String>], all: &[&Login]) {
    let here: Vec<Place> = all.iter().map(|l| Place::of(&l.title, &l.username, &l.url, &l.notes)).collect();
    let known = Places::of(&here);
    for (place, login) in places.iter_mut().zip(&found.logins).filter(|(place, _)| place.is_none()) {
        let coming = Place::of(&login.title, &login.username, &login.url, &login.notes);
        let same = |at: &usize| all[*at].password == login.password || (login.password.is_empty() && !coming.nameless());
        // Several can share a name or a password, and then it's the one that differs least.
        let apart = |at: &usize| {
            (all[*at].password != login.password, here[*at].site != coming.site, here[*at].title != coming.title, !holds(&here[*at].notes, &coming.notes))
        };
        *place = known.near(&coming).into_iter().filter(same).min_by_key(apart).map(|at| all[at].id.clone());
    }
}

/// Sorts an import into what's new and what isn't. When in doubt a login counts as new: one too many can be removed
/// again, one that quietly went missing can't be found.
pub fn compare(have: &[Login], codes: &[Account], found: &bring::Found) -> Compared {
    let mut out = Compared::default();
    let here: Vec<Place> = have.iter().map(|l| Place::of(&l.title, &l.username, &l.url, &l.notes)).collect();
    let coming: Vec<Place> = found.logins.iter().map(|l| Place::of(&l.title, &l.username, &l.url, &l.notes)).collect();
    let known = Places::of(&here);
    let near = |i: usize| known.near(&coming[i]);

    let (mut seen, mut taken, mut left) = (HashSet::new(), HashSet::new(), Vec::new());
    for (i, login) in found.logins.iter().enumerate() {
        let place = &coming[i];
        // The same thing twice in one file.
        if !seen.insert((&place.title, &place.user, plain(&login.url), &*place.notes, &*login.password)) {
            out.same += 1;
            continue;
        }
        let fits = |at: &usize| have[*at].password == login.password || (!place.nameless() && (login.password.is_empty() || have[*at].password.is_empty()));
        let knows_more = |at: usize| {
            let mine = &have[at];
            (mine.password.is_empty() && !login.password.is_empty())
                || (mine.url.trim().is_empty() && !login.url.trim().is_empty())
                || (mine.title.trim().is_empty() && !login.title.trim().is_empty())
                || !holds(&here[at].notes, &place.notes)
        };
        let fitting: Vec<usize> = near(i).into_iter().filter(fits).collect();
        if let Some(at) = fitting.iter().find(|at| !knows_more(**at)) {
            taken.insert(*at);
            out.same += 1;
        } else if let [at] = fitting[..]
            && !out.fuller.iter().any(|(_, b)| *b == at)
        {
            taken.insert(at);
            out.fuller.push((i, at));
        } else {
            left.push(i);
        }
    }
    // Only now, so a login that some entry already agrees with isn't offered another password by the next one.
    for i in left {
        let close = near(i);
        let named: Vec<usize> = close.iter().copied().filter(|&at| here[at].title == coming[i].title).collect();
        // Several that fit equally well can't be told apart, so nothing is guessed.
        let one = match (&named[..], &close[..]) {
            ([at], _) | ([], [at]) => Some(*at),
            _ => None,
        };
        match one {
            Some(at) if !coming[i].nameless() && !found.logins[i].password.is_empty() && taken.insert(at) => out.different.push((i, at)),
            _ => out.new.push(i),
        }
    }

    for (i, code) in found.codes.iter().enumerate() {
        // A counter that's further along than the one here is worth having: the site only takes later codes.
        // Many apps leave out that a code has 8 numbers or changes every minute. That's no reason to undo it here.
        let plain = matches!(code.kind, Kind::Time { period: 30 }) && code.digits == 6 && code.algorithm == Algorithm::Sha1;
        let same = |a: &Account| {
            a.secret == code.secret && (plain || a.algorithm == code.algorithm && a.digits == code.digits && match (a.kind, code.kind) {
                (Kind::Counter { next: here }, Kind::Counter { next }) => next <= here,
                (a, b) => a == b,
            })
        };
        if codes.iter().any(same) || out.new_codes.iter().any(|&j| same(&found.codes[j])) {
            out.same_codes += 1;
        } else {
            out.new_codes.push(i);
        }
    }
    out
}

/// Which login each code goes with, where the file says so. `places` are the ids its logins have here.
pub fn joined(found: &bring::Found, places: &[Option<String>]) -> rows::Links {
    let mut out = rows::Links::new();
    let mut unsure = HashSet::new();
    for &(code, login) in &found.links {
        let (Some(account), Some(Some(place))) = (found.codes.get(code), places.get(login)) else { continue };
        // The same key in two logins says nothing about which one it's for.
        if out.insert(account.id(), Some(place.clone())).is_some_and(|before| before.as_ref() != Some(place)) {
            unsure.insert(account.id());
        }
    }
    out.retain(|id, _| !unsure.contains(id));
    out
}

/// Everything as a table other password managers can read. Nothing in it is protected.
pub fn to_csv(logins: &[Login], accounts: &[Account], links: &rows::Links) -> Zeroizing<String> {
    let uris: Vec<Zeroizing<String>> = accounts.iter().map(|a| Zeroizing::new(a.to_uri())).collect();
    let partner = rows::pair(logins, accounts, links);
    let mut table: Vec<[&str; 6]> = vec![["name", "url", "username", "password", "notes", "totp"]];
    for (i, login) in logins.iter().enumerate() {
        let code = partner.iter().position(|p| *p == Some(i)).map_or("", |a| uris[a].as_str());
        table.push([&login.title, &login.url, &login.username, &login.password, &login.notes, code]);
    }
    for (a, account) in accounts.iter().enumerate().filter(|(a, _)| partner[*a].is_none()) {
        table.push([account.title(), "", account.subtitle(), "", "", &uris[a]]);
    }
    // Room for every character being a quote, so it never grows and leaves copies behind.
    let mut out = Zeroizing::new(String::with_capacity(table.iter().flatten().map(|cell| cell.len() * 2 + 4).sum()));
    for (at, cells) in table.iter().enumerate() {
        for (i, cell) in cells.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            if at == 0 {
                out.push_str(cell);
                continue;
            }
            out.push('"');
            for c in cell.chars() {
                if c == '"' {
                    out.push('"');
                }
                out.push(c);
            }
            out.push('"');
        }
        out.push_str("\r\n");
    }
    out
}
