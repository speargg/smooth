//! Keeps Stash on more than one device in step, with no server and without losing anything.
//!
//! Each device has a store of its own, and beside it a board: every login, code, group and logo, field by field, with who
//! last said what about it and what they had seen when they did. Two boards can be joined in any order and any number of
//! times, and it always comes to the same. So nobody has to take turns, an old file that comes back changes nothing, and
//! when both sides change the same thing at once, both are kept: the later password is the one that's used and the other
//! stays among the earlier ones, notes are put together, and what was changed on one side and removed on the other stays.
//!
//! What goes between the devices is a letter: the whole board, sealed with a key that takes two things to make: a random
//! secret, which the first device shows as a QR code, and that device's master password. A picture of the code isn't enough,
//! nor is the password, and whoever only has the letter has neither. It's one file that anything may carry. The store itself
//! never leaves a device, and its format has nothing to do with this.

use crate::{groups::Group, logins::{Earlier, Login, Passwords}, otp::Account, own, vault::{self, Contents, Key}};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chacha20poly1305::{KeyInit, XChaCha20Poly1305, XNonce, aead::AeadInOut};
use flate2::{Compression, read::DeflateDecoder, write::DeflateEncoder};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Map, Value, json};
use std::{collections::{BTreeMap, BTreeSet, HashSet}, io::{Read, Write}};
use zeroize::Zeroizing;

const LETTER: &[u8; 8] = b"STEP\0\0\0\x01";
const NOTEBOOK: &[u8; 8] = b"STPN\0\0\0\x01";
const BESIDE: &[u8; 8] = b"STBS\0\0\0\x01";
/// What the key for the notebook is made for. See `vault::Lock::key_for`.
pub const FOR: &[u8] = b"in step";
const NONCE: usize = 24;
/// Letters grow in steps of this many bytes, so they don't tell what a change was.
const ROUND: usize = 4096;
/// Far more than anyone has, and little enough that a made-up letter can't fill the memory.
const MOST: u64 = 64 << 20;
/// How many earlier passwords go along.
const EARLIER: usize = 12;
/// For this long it's remembered what was in a group that's gone.
const REMEMBER: u64 = 90 * 86_400;
/// How many marks are kept for each device. See `Board::marks`.
const MARKS: usize = 400;
/// What this version writes on a board. A later one that writes more about something can tell from this that a field isn't
/// missing because it was taken away, but because nobody here knew of it.
const SPEAKS: u32 = 1;

type Device = String;

/// One thing someone said about a field.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Said {
    by: Device,
    n: u64,
    /// Unix seconds. Only settles what's shown when two were said without knowing of each other.
    at: u64,
    what: Value,
}

/// Whatever was said about a field that nobody has said anything newer about. That's one thing, unless two devices spoke at once.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Field {
    seen: BTreeMap<Device, u64>,
    now: Vec<Said>,
}

impl Field {
    fn say(&mut self, by: &str, clock: u64, at: u64, what: Value) {
        let n = self.seen.get(by).map_or(clock, |last| clock.max(last + 1));
        let at = self.now.iter().map(|said| said.at + 1).fold(at, u64::max);
        self.seen.insert(by.to_owned(), n);
        self.now = vec![Said { by: by.to_owned(), n, at, what }];
    }

    fn join(&mut self, other: &Self) {
        let knows = |field: &Self, said: &Said| field.seen.get(&said.by).is_some_and(|n| said.n <= *n);
        let has = |field: &Self, said: &Said| field.now.iter().any(|s| s.by == said.by && s.n == said.n);
        let new: Vec<Said> = other.now.iter().filter(|said| !knows(self, said)).cloned().collect();
        self.now.retain(|said| has(other, said) || !knows(other, said));
        self.now.extend(new);
        self.now.sort_by(|a, b| (a.at, &a.by, a.n).cmp(&(b.at, &b.by, b.n)));
        for (by, n) in &other.seen {
            let mine = self.seen.entry(by.clone()).or_default();
            *mine = (*mine).max(*n);
        }
    }

    /// What it comes to. The same on every device that has heard the same.
    fn value(&self, name: &str) -> Value {
        let all = || self.now.iter().map(|said| &said.what);
        let last = || all().next_back().cloned().unwrap_or_default();
        match name {
            PLACE => ["here", "removed"].iter().find(|place| all().any(|what| what == *place)).map_or_else(|| json!("gone"), |place| json!(place)),
            "notes" => {
                let mut texts: Vec<&str> = Vec::new();
                for text in all().filter_map(Value::as_str).filter(|text| !text.trim().is_empty()) {
                    if !texts.iter().any(|have| have.contains(text)) {
                        texts.retain(|have| !text.contains(have));
                        texts.push(text);
                    }
                }
                texts.join("\n\n").into()
            }
            "changed" => all().filter_map(Value::as_u64).max().unwrap_or(0).into(),
            // A counter that's further along is the one the site will take.
            "kind" => all().max_by_key(|kind| kind.pointer("/Counter/next").and_then(Value::as_u64)).cloned().unwrap_or_default(),
            _ if name.starts_with(MEMBER) || name == "pinned" => all().any(|what| *what == Value::Bool(true)).into(),
            _ => last(),
        }
    }
}

const PLACE: &str = "place";
const MEMBER: &str = "has ";
const DEVICE: &str = "device";

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
struct Item {
    fields: BTreeMap<String, Field>,
    /// Passwords there have been, newest first. Only ever added to.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    earlier: Vec<Earlier>,
}

impl Item {
    fn value(&self, name: &str) -> Value {
        self.fields.get(name).map(|field| field.value(name)).unwrap_or_default()
    }

    fn place(&self) -> Value {
        self.value(PLACE)
    }

    fn is(&self, place: &str) -> bool {
        self.place() == place
    }

    /// The earlier passwords, with the ones that lost to another device's.
    fn all_earlier(&self) -> Vec<Earlier> {
        let current = self.value("password");
        let said = self.fields.get("password").map_or(&[][..], |field| &field.now);
        // They made way when the one that's used came.
        let until = said.iter().map(|said| said.at).max().unwrap_or(0);
        let lost = said.iter().rev().filter_map(|said| Some(Earlier { password: Zeroizing::new(said.what.as_str()?.to_owned()), until }));
        let mut seen = HashSet::from([String::new(), current.as_str().unwrap_or_default().to_owned()]);
        let mut all: Vec<Earlier> = lost.chain(newest(self.earlier.clone())).filter(|one| seen.insert(one.password.to_string())).collect();
        all.truncate(EARLIER);
        all
    }
}

fn newest(mut all: Vec<Earlier>) -> Vec<Earlier> {
    all.sort_by(|a, b| b.until.cmp(&a.until).then_with(|| a.password.cmp(&b.password)));
    let mut seen = HashSet::new();
    all.retain(|one| seen.insert(one.password.to_string()));
    all.truncate(EARLIER);
    all
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Board {
    items: BTreeMap<String, Item>,
    /// Each time a device writes something down it leaves a mark with it, the time and something random. So one that finds marks
    /// of its own that it never made knows that it isn't the only one with its name, or that it's an older copy of itself.
    #[serde(default)]
    marks: BTreeMap<Device, BTreeSet<String>>,
}

/// How something is in the store now.
struct Here {
    place: &'static str,
    fields: Map<String, Value>,
    earlier: Vec<Earlier>,
    /// When it was last changed, if that's known.
    changed: u64,
}

fn fields(thing: &impl Serialize) -> Map<String, Value> {
    match serde_json::to_value(thing) {
        Ok(Value::Object(fields)) => fields,
        _ => Map::new(),
    }
}

/// Everything in the store by its name on the board.
fn look(contents: &Contents, passwords: &Passwords) -> BTreeMap<String, Here> {
    let mut all: BTreeMap<String, Here> = BTreeMap::new();
    let mut put = |kind: &str, id: &str, place, fields, earlier, changed| {
        // The same key twice is two entries, and stays that.
        let name = |n: usize| if n == 1 { format!("{kind}:{id}") } else { format!("{kind}:{id}#{n}") };
        let free = (1..).map(name).find(|name| !all.contains_key(name)).expect("there's always a next number");
        all.insert(free, Here { place, fields, earlier, changed });
    };
    for (logins, place) in [(&passwords.logins, "here"), (&passwords.removed, "removed")] {
        for login in logins {
            let mut fields = fields(login);
            fields.remove("id");
            fields.remove("earlier");
            fields.entry("icon").or_insert(Value::Null);
            put("login", &login.id, place, fields, login.earlier.clone(), login.changed);
        }
    }
    for (accounts, place) in [(&contents.accounts, "here"), (&contents.removed, "removed")] {
        for account in accounts {
            let mut fields = fields(account);
            fields.entry("icon").or_insert(Value::Null);
            put("code", &account.id(), place, fields, Vec::new(), 0);
        }
    }
    for group in &contents.groups {
        let mut fields = fields(group);
        fields.remove("members");
        fields.extend(group.members.iter().map(|id| (format!("{MEMBER}{id}"), true.into())));
        put("group", &group.name.trim().to_lowercase(), "here", fields, Vec::new(), 0);
    }
    for (code, login) in &contents.links {
        put("link", code, "here", Map::from_iter([("login".into(), json!(login))]), Vec::new(), 0);
    }
    for logo in &passwords.logos {
        put("logo", &logo.id, "here", fields(logo), Vec::new(), 0);
    }
    for id in &passwords.logos_gone {
        put("nologo", id, "here", Map::new(), Vec::new(), 0);
    }
    all
}

impl Board {
    /// Writes down what was changed in the store since the last time. `clock` is in milliseconds. If the store is known to be
    /// an `older` one than what's written here, only what was never heard of counts.
    fn note(&mut self, contents: &Contents, passwords: &Passwords, me: &str, clock: u64, older: bool) {
        let now = clock / 1000;
        let first = self.items.is_empty();
        let all = look(contents, passwords);
        let mut picked = BTreeSet::new();
        for (name, here) in all.iter().filter(|(name, _)| !older || !self.items.contains_key(*name)).collect::<Vec<_>>() {
            let item = self.items.entry(name.clone()).or_default();
            // On the first time everything is new to the board but not to its owner, so how old it is counts, not the day it was linked.
            let at = if first { here.changed } else { now };
            let mut touched = !item.is(here.place) || item.fields.is_empty();
            // Any other field that isn't here is one from a later version, and stays as it is.
            let gone = item.fields.keys().filter(|field| (field.starts_with(MEMBER) || *field == "also") && !here.fields.contains_key(*field)).map(|field| (field.clone(), if field.starts_with(MEMBER) { false.into() } else { Value::Null })).collect::<Vec<_>>();
            for (field, what) in here.fields.clone().into_iter().chain(gone) {
                let known = item.fields.get(&field).map(|known| known.value(&field));
                if known.as_ref() == Some(&what) {
                    continue;
                }
                touched = true;
                if field == "icon" {
                    picked.extend(what.as_str().and_then(|icon| icon.strip_prefix(own::KEPT)).map(|id| format!("logo:{id}")));
                }
                if field == "password" {
                    let replaced = item.fields.get(&field).into_iter().flat_map(|field| &field.now).filter_map(|said| said.what.as_str());
                    let replaced: Vec<Earlier> = replaced.map(|password| Earlier { password: Zeroizing::new(password.to_owned()), until: now }).collect();
                    item.earlier.extend(replaced);
                }
                item.fields.entry(field).or_default().say(me, clock, at, what);
            }
            item.earlier.extend(here.earlier.iter().cloned());
            item.earlier = newest(std::mem::take(&mut item.earlier));
            // Said again with any change, so that it stays even if another device is removing it right now.
            if touched {
                item.fields.entry(PLACE.into()).or_default().say(me, clock, at, here.place.into());
            }
        }
        // One that was just picked stays too, even if another device is removing it right now.
        for name in picked.iter().filter(|name| !older && all.contains_key(*name)) {
            if let Some(item) = self.items.get_mut(name) {
                item.fields.entry(PLACE.into()).or_default().say(me, clock, now, "here".into());
            }
        }
        for (name, item) in self.items.iter_mut().filter(|(name, _)| !older && !all.contains_key(*name)) {
            let kind = name.split(':').next().unwrap_or_default();
            let gone = match kind {
                // Only what was in the bin can be thrown out. Anything else that's missing went missing, as when an old copy
                // of the store is put back, and it comes back.
                "login" | "code" => item.is("removed"),
                "logo" => item.is("here") && name.split_once(':').is_some_and(|(_, id)| passwords.logos_gone.iter().any(|gone| gone == id)),
                "group" | "link" => item.is("here"),
                _ => false,
            };
            if gone {
                item.fields.entry(PLACE.into()).or_default().say(me, clock, now, "gone".into());
            }
        }
        self.forget(now);
    }

    /// What's thrown out for good is only remembered by its name. A device that changed it meanwhile still has all of it.
    fn forget(&mut self, now: u64) {
        for (name, item) in self.items.iter_mut().filter(|(_, item)| item.is("gone")) {
            let secret = ["login:", "code:", "logo:"].iter().any(|kind| name.starts_with(kind));
            if secret || item.fields[PLACE].now.iter().all(|said| said.at + REMEMBER < now) {
                item.fields.retain(|field, _| field == PLACE);
                item.earlier.clear();
            }
        }
    }

    /// Says who this is, and once a day that it's still around, so the others can show it.
    fn hello(&mut self, me: &str, who: &str, kind: &str, clock: u64) {
        let now = clock / 1000;
        let item = self.items.entry(format!("{DEVICE}:{me}")).or_default();
        let known = item.is("here") && item.value("name") == *who && item.value("kind") == *kind;
        if known && item.value("seen").as_u64().is_some_and(|seen| now.abs_diff(seen) < 20 * 3600) {
            return;
        }
        for (field, what) in [(PLACE, json!("here")), ("name", json!(who)), ("kind", json!(kind)), ("seen", json!(now))] {
            if item.value(field) != what || !item.fields.contains_key(field) {
                item.fields.entry(field.into()).or_default().say(me, clock, now, what);
            }
        }
    }

    /// Leaves a mark for what was just written down.
    fn mark(&mut self, me: &str, clock: u64) -> Result<(), String> {
        let marks = self.marks.entry(me.to_owned()).or_default();
        // The clock may have been put back, and the last one has to be the last.
        let last = marks.last().and_then(|last| last.split('-').next()?.parse().ok()).unwrap_or(0);
        marks.insert(format!("{:015}-{}", clock.max(last + 1), &Login::new_id()?[..8]));
        self.fewer();
        Ok(())
    }

    fn fewer(&mut self) {
        for marks in self.marks.values_mut() {
            while marks.len() > MARKS {
                marks.pop_first();
            }
        }
    }

    /// Did someone else write in the name of `me`, going by another board? If so, whether everything `me` said here is known there.
    fn doubled(&self, other: &Self, me: &str) -> Option<bool> {
        let none = BTreeSet::new();
        let (mine, theirs) = (self.marks.get(me).unwrap_or(&none), other.marks.get(me)?);
        // The oldest ones may have been dropped on either side.
        let dropped = |marks: &BTreeSet<String>, mark: &String| marks.len() >= MARKS && marks.first().is_some_and(|first| mark < first);
        theirs.iter().any(|mark| !mine.contains(mark) && !dropped(mine, mark)).then(|| mine.last().is_none_or(|last| theirs.contains(last) || dropped(theirs, last)))
    }

    /// Says under a new name whatever `me` said last and `other` has, as far as it could tell, already heard and moved on from.
    fn say_again(&mut self, other: &Self, me: &str, new: &str) {
        for (name, item) in &mut self.items {
            for (field, here) in &mut item.fields {
                let there = other.items.get(name).and_then(|item| item.fields.get(field));
                let lost = |said: &Said| said.by == me && there.is_some_and(|there| there.seen.get(me).is_some_and(|n| said.n <= *n) && !there.now.contains(said));
                for said in here.now.iter_mut().filter(|said| lost(said)) {
                    said.by = new.to_owned();
                    here.seen.insert(new.to_owned(), said.n);
                }
            }
        }
    }

    pub fn join(&mut self, other: &Self) {
        for (name, theirs) in &other.marks {
            self.marks.entry(name.clone()).or_default().extend(theirs.iter().cloned());
        }
        self.fewer();
        for (name, theirs) in &other.items {
            let mine = self.items.entry(name.clone()).or_default();
            for (field, said) in &theirs.fields {
                mine.fields.entry(field.clone()).or_default().join(said);
            }
            mine.earlier.extend(theirs.earlier.iter().cloned());
            mine.earlier = newest(std::mem::take(&mut mine.earlier));
        }
    }

    /// Those of a kind that are somewhere, with what's to be made of them.
    fn all<T: DeserializeOwned>(&self, kind: &str, place: &str) -> Result<Vec<(String, T)>, Trouble> {
        let of_kind = self.items.iter().filter(|(name, item)| name.split_once(':').is_some_and(|(k, _)| k == kind) && item.is(place));
        let make = |(name, item): (&String, &Item)| {
            let mut out = Map::new();
            for field in item.fields.keys().filter(|field| *field != PLACE && !field.starts_with(MEMBER)) {
                let value = item.value(field);
                if !value.is_null() || kind == "link" {
                    out.insert(field.clone(), value);
                }
            }
            match kind {
                "login" => {
                    for field in ["title", "username", "password", "url"] {
                        out.entry(field).or_insert_with(|| "".into());
                    }
                    let id = name.split_once(':').map_or("", |(_, id)| id);
                    out.insert("id".into(), id.split('#').next().unwrap_or(id).into());
                    out.insert("earlier".into(), serde_json::to_value(item.all_earlier()).map_err(|why| Trouble::Other(why.to_string()))?);
                }
                "group" => {
                    let members: Vec<&str> = item.fields.keys().filter_map(|field| field.strip_prefix(MEMBER).filter(|_| item.value(field) == Value::Bool(true))).collect();
                    out.insert("members".into(), json!(members));
                }
                _ => {}
            }
            // Left out, it would be gone from the store.
            Ok((name.clone(), serde_json::from_value(Value::Object(out)).map_err(|_| Trouble::Newer)?))
        };
        of_kind.map(make).collect()
    }

    /// Puts the store in step with the board. What was there keeps its place in the lists, and what's new goes last.
    fn put(&self, contents: &mut Contents, passwords: &mut Passwords) -> Result<(), Trouble> {
        /// Names in the same way as `look`, so a second one with the same key is found again.
        fn names<T>(lists: [&[T]; 2], kind: &str, id: impl Fn(&T) -> String) -> [Vec<String>; 2] {
            let mut seen: BTreeMap<String, usize> = BTreeMap::new();
            lists.map(|list| {
                let name = |one: &T| {
                    let id = id(one);
                    let n = seen.entry(id.clone()).or_default();
                    *n += 1;
                    if *n == 1 { format!("{kind}:{id}") } else { format!("{kind}:{id}#{n}") }
                };
                list.iter().map(name).collect()
            })
        }
        fn arrange<T>(order: &[String], other: &[String], all: Vec<(String, T)>, new_first: bool) -> Vec<T> {
            let mut all: BTreeMap<String, T> = all.into_iter().collect();
            let mut out: Vec<T> = order.iter().filter_map(|name| all.remove(name)).collect();
            // Moved over from the other list, then those never seen here.
            let mut moved: Vec<T> = other.iter().filter_map(|name| all.remove(name)).collect();
            moved.extend(all.into_values());
            if new_first {
                moved.append(&mut out);
                return moved;
            }
            out.append(&mut moved);
            out
        }
        let [here, bin] = names([&passwords.logins, &passwords.removed], "login", |login: &Login| login.id.clone());
        passwords.logins = arrange(&here, &bin, self.all("login", "here")?, false);
        passwords.removed = arrange(&bin, &here, self.all("login", "removed")?, true);
        let [here, bin] = names([&contents.accounts, &contents.removed], "code", Account::id);
        contents.accounts = arrange(&here, &bin, self.all("code", "here")?, false);
        contents.removed = arrange(&bin, &here, self.all("code", "removed")?, true);
        let [here, _] = names([&contents.groups, &[]], "group", |group: &Group| group.name.trim().to_lowercase());
        contents.groups = arrange(&here, &[], self.all("group", "here")?, false);
        #[derive(Deserialize)]
        struct Link {
            login: Option<String>,
        }
        contents.links = self.all::<Link>("link", "here")?.into_iter().map(|(name, link)| (name["link:".len()..].to_owned(), link.login)).collect();

        let gone: BTreeSet<&str> = self.items.keys().filter_map(|name| name.strip_prefix("nologo:")).collect();
        for id in &gone {
            if !passwords.logos_gone.iter().any(|known| known == id) {
                passwords.logos_gone.push((*id).to_owned());
            }
        }
        let [here, _] = names([&passwords.logos, &[]], "logo", |logo: &own::Logo| logo.id.clone());
        passwords.logos = arrange(&here, &[], self.all("logo", "here")?, false);
        passwords.logos.truncate(own::MOST);
        // These are only copies of the ones above.
        contents.logos.retain(|logo| passwords.logos.iter().any(|kept| kept.id == logo.id));
        own::sort(contents, passwords);
        Ok(())
    }

    /// Titles of the logins whose password was changed on two devices at once.
    fn both(&self) -> Vec<String> {
        let different = |item: &Item| item.fields.get("password").is_some_and(|field| field.now.iter().any(|said| said.what != field.now[0].what));
        self.items.values().filter(|item| item.is("here") && different(item)).map(|item| item.value("title").as_str().unwrap_or_default().to_owned()).collect()
    }
}

// ---------------------------------------------------------------- what's kept, and what's sent

/// What a device keeps beside its store, sealed with a key that needs the master password.
#[derive(Clone, Serialize, Deserialize)]
pub struct Notebook {
    /// What the code shows. Worth nothing without the master password the first device had when it was made.
    secret: Zeroizing<String>,
    /// What the letters are sealed with, made from those two. The same on every device.
    key: Zeroizing<String>,
    me: Device,
    /// Which computer or phone this is on. See `settle`.
    #[serde(default)]
    home: String,
    /// What it's called and what it is, for the others to show.
    #[serde(default)]
    name: String,
    #[serde(default)]
    kind: String,
    board: Board,
    /// See `SPEAKS`.
    #[serde(default)]
    speaks: u32,
    /// The folder the letter is in, for a device that finds nothing about it in its settings.
    #[serde(default)]
    pub folder: Option<std::path::PathBuf>,
    /// When a letter from another device was last read, in unix seconds.
    #[serde(default)]
    pub heard: u64,
    /// `Contents::saved` of the store this goes with.
    #[serde(default)]
    pub saved: u64,
    /// Unlinked. It only goes on writing down what's changed here, so that nothing's undone if it's ever linked again.
    #[serde(default)]
    pub apart: bool,
}

#[derive(Debug, PartialEq)]
pub enum Trouble {
    /// It isn't for these devices, or it's damaged. Which of the two can't be told.
    NotOurs,
    /// From a later version.
    Newer,
    Other(String),
}

impl std::fmt::Display for Trouble {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotOurs => f.write_str("Your PC has a new code. Scan it again."),
            Self::Newer => f.write_str("Your other device has a newer Stash. Update this one first."),
            Self::Other(why) => f.write_str(why),
        }
    }
}

/// Another device this one is in step with, and when it was last around: right to about a day.
#[derive(Clone, Debug, PartialEq)]
pub struct Other {
    pub name: String,
    pub kind: String,
    pub seen: u64,
}

/// How a store came out of being put in step.
#[derive(Debug, Default, PartialEq)]
pub struct Step {
    /// The store isn't how it was, and has to be saved.
    pub changed: bool,
    /// The notebook isn't how it was either.
    pub noted: bool,
    /// What the others have to hear, if there's anything.
    pub letter: Option<Vec<u8>>,
    /// Logins of which it now turns out that the password was changed on both sides. The later one counts, and the other is among the earlier ones.
    pub both: Vec<String>,
}

const LINK: &str = "stash:step?";

fn random() -> Result<Zeroizing<[u8; 32]>, String> {
    let mut out = Zeroizing::new([0; 32]);
    getrandom::fill(&mut *out).map_err(|e| e.to_string())?;
    Ok(out)
}

fn secret_in(code: &str) -> Option<Zeroizing<[u8; 32]>> {
    let bytes = Zeroizing::new(URL_SAFE_NO_PAD.decode(code.trim().strip_prefix(LINK)?).ok()?);
    Some(Zeroizing::new(bytes.as_slice().try_into().ok()?))
}

impl Notebook {
    /// For the first device. `password` is its master password, which has to be right: check it first. Everything about it is
    /// new, so a device that was linked before can't read anything written from here on.
    pub fn new(password: &str) -> Result<Self, String> {
        Self::with(&*random()?, password)
    }

    fn with(secret: &[u8; 32], password: &str) -> Result<Self, String> {
        let key = vault::key_from_both(password, secret).ok_or("The password couldn't be processed.")?;
        let me = Login::new_id()?[..12].to_owned();
        Ok(Self { secret: Zeroizing::new(URL_SAFE_NO_PAD.encode(secret)), key: Zeroizing::new(URL_SAFE_NO_PAD.encode(*key)), me, home: String::new(), name: String::new(), kind: String::new(), board: Board::default(), speaks: SPEAKS, folder: None, heard: 0, saved: 0, apart: false })
    }

    /// For another device, with what the first one showed and the first one's master password. Whether that was right only
    /// shows with a letter: see `reads`.
    pub fn linked(code: &str, password: &str) -> Result<Self, String> {
        Self::with(&*secret_in(code).ok_or("That isn't the code from Stash on your PC.")?, password)
    }

    /// Links it again, with a new code from the first device. What's known already stays known, so nothing that was removed or
    /// changed meanwhile comes back.
    pub fn relinked(&self, code: &str, password: &str) -> Result<Self, String> {
        let new = Self::linked(code, password)?;
        let mut book = Self { secret: new.secret, key: new.key, heard: 0, apart: false, ..self.clone() };
        if self.apart {
            book.alone();
        }
        Ok(book)
    }

    pub fn is_code(text: &str) -> bool {
        secret_in(text).is_some()
    }

    /// What the other device has to see. It can't open anything by itself.
    pub fn code(&self) -> Zeroizing<String> {
        Zeroizing::new([LINK, &self.secret].concat())
    }

    /// Would another device get in with this password? Not if the master password was changed since it was made.
    pub fn takes(&self, password: &str) -> bool {
        secret_in(&self.code()).and_then(|secret| vault::key_from_both(password, &secret)).is_some_and(|key| *self.key == URL_SAFE_NO_PAD.encode(*key))
    }

    /// Changes the locks: a new code, that takes this password. What was linked before reads nothing written from here on.
    pub fn again(&mut self, password: &str) -> Result<(), String> {
        let new = Self::new(password)?;
        (self.secret, self.key, self.heard, self.apart) = (new.secret, new.key, 0, false);
        self.alone();
        Ok(())
    }

    /// Forgets who the others were. Whoever's still there says so.
    fn alone(&mut self) {
        let mine = format!("{DEVICE}:{}", self.me);
        self.board.items.retain(|name, _| !name.starts_with("device:") || *name == mine);
    }

    /// Can this letter be read?
    pub fn reads(&self, letter: &[u8]) -> Result<bool, Trouble> {
        match unpack(&self.letter_key()?, LETTER, letter) {
            Ok(_) => Ok(true),
            Err(Trouble::NotOurs) => Ok(false),
            Err(why) => Err(why),
        }
    }

    /// Two devices may never go by the same name, or one's changes would pass for the other's. So a notebook that finds itself
    /// on another computer, as after moving to a new one, takes a new name there.
    pub fn settle(&mut self, home: &str, name: &str, kind: &str, now: u64) -> Result<(), String> {
        (self.name, self.kind) = (name.to_owned(), kind.to_owned());
        if self.home != home {
            if !self.home.is_empty() {
                self.rename(now)?;
            }
            self.home = home.to_owned();
        }
        Ok(())
    }

    fn rename(&mut self, now: u64) -> Result<String, String> {
        let old = std::mem::replace(&mut self.me, Login::new_id()?[..12].to_owned());
        // If someone still goes by it, they'll say so.
        if let Some(device) = self.board.items.get_mut(&format!("{DEVICE}:{old}")) {
            device.fields.entry(PLACE.into()).or_default().say(&self.me, now * 1000, now, "gone".into());
        }
        Ok(old)
    }

    /// The others, whoever was around last first.
    pub fn others(&self) -> Vec<Other> {
        let mine = format!("{DEVICE}:{}", self.me);
        let devices = self.board.items.iter().filter(|(name, item)| name.starts_with("device:") && **name != mine && item.is("here"));
        let text = |item: &Item, field: &str| item.value(field).as_str().unwrap_or_default().to_owned();
        let mut all: Vec<Other> = devices.map(|(_, item)| Other { name: text(item, "name"), kind: text(item, "kind"), seen: item.value("seen").as_u64().unwrap_or(0) }).collect();
        all.sort_by(|a, b| b.seen.cmp(&a.seen).then_with(|| a.name.cmp(&b.name)));
        all
    }

    fn letter_key(&self) -> Result<Key, Trouble> {
        let key = Zeroizing::new(URL_SAFE_NO_PAD.decode(self.key.as_bytes()).unwrap_or_default());
        Ok(Zeroizing::new(key.as_slice().try_into().map_err(|_| Trouble::Other("The key for your other device is damaged.".into()))?))
    }

    /// Writes down what was just changed and saved here, whether the others can be reached or not. True if there was anything.
    pub fn note(&mut self, contents: &Contents, passwords: &Passwords, clock: u64) -> Result<bool, String> {
        let before = self.board.clone();
        self.board.note(contents, passwords, &self.me, clock, false);
        let noted = self.board != before;
        if noted {
            self.board.mark(&self.me, clock)?;
        }
        Ok(noted)
    }

    /// For when an older store got in the place of the last one by itself: brings back what was changed since. True if that was anything.
    pub fn renew(&mut self, contents: &mut Contents, passwords: &mut Passwords, clock: u64) -> Result<bool, Trouble> {
        let mut book = self.clone();
        book.board.note(contents, passwords, &book.me, clock, true);
        let (mut next, mut open) = (contents.clone(), passwords.clone());
        book.board.put(&mut next, &mut open)?;
        let changed = next != *contents || open != *passwords;
        (*contents, *passwords, *self) = (next, open, book);
        Ok(changed)
    }

    /// Joins the store with whatever the others last wrote. If this fails, nothing has been changed. Save the store first and then
    /// this, and only then send the letter: if it stops halfway, the next time comes to the same.
    pub fn step(&mut self, letter: Option<&[u8]>, contents: &mut Contents, passwords: &mut Passwords, clock: u64) -> Result<Step, Trouble> {
        let mut book = self.clone();
        let step = book.try_step(letter, contents, passwords, clock)?;
        *self = book;
        Ok(step)
    }

    fn try_step(&mut self, letter: Option<&[u8]>, contents: &mut Contents, passwords: &mut Passwords, clock: u64) -> Result<Step, Trouble> {
        let key = self.letter_key()?;
        let theirs: Option<Board> = letter.map(|letter| open(&key, LETTER, letter)).transpose()?;
        let (before, had) = (self.board.clone(), self.board.both());
        if let Some(theirs) = &theirs
            && let Some(known) = self.board.doubled(theirs, &self.me)
        {
            let old = self.rename(clock / 1000).map_err(Trouble::Other)?;
            if !known {
                self.board.say_again(theirs, &old, &self.me);
            }
        }
        self.board.note(contents, passwords, &self.me, clock, false);
        self.board.hello(&self.me, &self.name, &self.kind, clock);
        if self.board != before {
            self.board.mark(&self.me, clock).map_err(Trouble::Other)?;
        }
        if let Some(theirs) = &theirs {
            self.board.join(theirs);
            self.board.forget(clock / 1000);
            self.heard = clock / 1000;
        }
        self.speaks = SPEAKS;
        let (mut next, mut open) = (contents.clone(), passwords.clone());
        self.board.put(&mut next, &mut open)?;
        let changed = next != *contents || open != *passwords;
        let letter = if theirs.as_ref() == Some(&self.board) { None } else { Some(seal(&key, LETTER, &self.board)?) };
        (*contents, *passwords) = (next, open);
        Ok(Step { changed, noted: self.board != before, letter, both: self.board.both().into_iter().filter(|title| !had.contains(title)).collect() })
    }

    /// Only for trying out what others could write.
    #[doc(hidden)]
    pub fn letter_of(&self, board: &Board) -> Result<Vec<u8>, Trouble> {
        seal(&self.letter_key()?, LETTER, board)
    }

    pub fn seal(&self, key: &Key) -> Result<Vec<u8>, Trouble> {
        seal(key, NOTEBOOK, self)
    }

    pub fn open(key: &Key, bytes: &[u8]) -> Result<Self, Trouble> {
        open(key, NOTEBOOK, bytes)
    }
}

/// For something small that's kept beside the store. The key for it has to be one of its own.
pub fn seal_beside(key: &Key, what: &impl Serialize) -> Result<Vec<u8>, Trouble> {
    seal(key, BESIDE, what)
}

pub fn open_beside<T: DeserializeOwned>(key: &Key, bytes: &[u8]) -> Result<T, Trouble> {
    open(key, BESIDE, bytes)
}

fn seal(key: &Key, magic: &[u8; 8], what: &impl Serialize) -> Result<Vec<u8>, Trouble> {
    let failed = |why: &str| Trouble::Other(why.to_owned());
    let json = Zeroizing::new(serde_json::to_vec(what).map_err(|e| failed(&e.to_string()))?);
    let mut packed = DeflateEncoder::new(vec![0; 8], Compression::fast());
    packed.write_all(&json).map_err(|e| failed(&e.to_string()))?;
    let mut plain = Zeroizing::new(packed.finish().map_err(|e| failed(&e.to_string()))?);
    let length = plain.len() as u64 - 8;
    plain[..8].copy_from_slice(&length.to_le_bytes());
    let full = plain.len().next_multiple_of(ROUND);
    plain.resize(full, 0);
    let mut nonce = [0; NONCE];
    getrandom::fill(&mut nonce).map_err(|e| failed(&e.to_string()))?;
    XChaCha20Poly1305::new((&**key).into()).encrypt_in_place(&XNonce::from(nonce), magic, &mut *plain).map_err(|_| failed("Encryption failed."))?;
    let bytes = [&magic[..], &nonce, &plain].concat();
    // Opened again before anyone relies on it.
    if *unpack(key, magic, &bytes)? != *json {
        return Err(failed("Something went wrong while encrypting."));
    }
    Ok(bytes)
}

fn open<T: DeserializeOwned>(key: &Key, magic: &[u8; 8], bytes: &[u8]) -> Result<T, Trouble> {
    // It's sealed with our key, so if it makes no sense it's from a version that knows more.
    serde_json::from_slice(&unpack(key, magic, bytes)?).map_err(|_| Trouble::Newer)
}

fn unpack(key: &Key, magic: &[u8; 8], bytes: &[u8]) -> Result<Zeroizing<Vec<u8>>, Trouble> {
    let (start, rest) = bytes.split_first_chunk::<8>().ok_or(Trouble::NotOurs)?;
    if start != magic {
        return Err(if start[..7] == magic[..7] { Trouble::Newer } else { Trouble::NotOurs });
    }
    let (nonce, sealed) = rest.split_first_chunk::<NONCE>().ok_or(Trouble::NotOurs)?;
    let mut plain = Zeroizing::new(sealed.to_vec());
    XChaCha20Poly1305::new((&**key).into()).decrypt_in_place(&XNonce::from(*nonce), magic, &mut *plain).map_err(|_| Trouble::NotOurs)?;
    let (length, packed) = plain.split_first_chunk::<8>().ok_or(Trouble::NotOurs)?;
    let packed = packed.get(..u64::from_le_bytes(*length) as usize).ok_or(Trouble::NotOurs)?;
    let mut json = Zeroizing::new(Vec::new());
    DeflateDecoder::new(packed).take(MOST).read_to_end(&mut json).map_err(|_| Trouble::NotOurs)?;
    Ok(json)
}
