//! Which boxes of a page or a program are for the username, the password and the code, and which logins may go in there. Nothing of
//! Windows' is in here, so all of it can be tested anywhere. The rules are the ones Stash on the phone has.

use serde::{Deserialize, Serialize};
use stash::{logins::Login, rows::{Row, whole_host}};
use std::collections::BTreeMap;
use zeroize::{Zeroize, ZeroizeOnDrop};

/// Left, top, right and bottom, in the screen's own dots.
pub type Edges = (i32, i32, i32, i32);

/// One box somebody could type in.
#[derive(Clone, Debug, Default)]
pub struct Field {
    /// What it's called: its label, its name in the page, the words in it while it's empty.
    pub words: String,
    /// What's typed in it isn't shown.
    pub secret: bool,
    pub focused: bool,
    pub at: Edges,
}

/// Where in a list of them the boxes are that matter.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Form {
    pub user: Option<usize>,
    pub password: Option<usize>,
    /// Several, if every number has a box of its own.
    pub code: Vec<usize>,
}

const CODES: &[&str] = &["one-time-code", "onetimecode", "one_time", "one-time", "smsotp", "2faapp", "otp", "totp", "2fa", "mfa", "twofactor", "two-factor", "two_factor", "authenticator", "verification", "verify_code", "securitycode", "passcode"];
const USERS: &[&str] = &["username", "user_name", "user-name", "userid", "user_id", "user-id", "login", "email", "e-mail", "emailaddress", "identifier", "account", "signin", "sign_in", "loginfmt"];
const OTHERS: &[&str] = &["search", "newsletter", "subscribe", "coupon", "promo", "postcode", "zip", "cc-", "card", "cvc", "cvv", "first", "last-name", "given-name", "family-name", "address-line", "birthday", "comment", "query", "message"];
const BARE: &[&str] = &["user", "id", "mail", "member"];
/// Codes that no app makes.
const NO_CODE: &[&str] = &["password", "zip", "post", "area", "country", "gift", "discount", "referral", "invite", "invitation", "source", "code-editor", "language"];

impl Field {
    fn has(&self, any: &[&str]) -> bool {
        let words = self.words.to_lowercase();
        any.iter().any(|one| words.contains(one))
    }

    fn says(&self, any: &[&str]) -> bool {
        self.words.to_lowercase().split(|c: char| !c.is_ascii_alphanumeric()).any(|word| any.contains(&word))
    }

    fn is_code(&self) -> bool {
        !self.has(NO_CODE) && !self.has(&["search", "coupon", "promo", "card"]) && (self.has(CODES) || self.says(&["code"]))
    }

    fn is_plain(&self) -> bool {
        !self.secret && !self.is_code() && !self.has(OTHERS)
    }

    fn is_user(&self) -> bool {
        self.is_plain() && (self.has(USERS) || self.says(BARE))
    }

    /// Room for one number and no more.
    fn is_narrow(&self) -> bool {
        let (wide, high) = (self.at.2 - self.at.0, self.at.3 - self.at.1);
        wide > 8 && high > 8 && wide * 2 <= high * 3
    }
}

impl Form {
    /// What there is to fill in. `focus` is in the box someone was in when they asked, or nothing if that wasn't one. A box that's none of
    /// these is left in peace: a search, say, on a page with a sign-in somewhere else.
    pub fn find(fields: &[Field]) -> Self {
        let focus = fields.iter().position(|field| field.focused);
        let own = |found: Option<usize>| focus.filter(|at| found == Some(*at));
        let split = split_code(fields, focus);
        if !split.is_empty() {
            return Self { code: split, ..Self::default() };
        }
        let (mut password, mut code) = (None, None);
        for (at, field) in fields.iter().enumerate() {
            let slot = if field.is_code() { &mut code } else if field.secret { &mut password } else { continue };
            if slot.is_none() || focus == Some(at) {
                *slot = Some(at);
            }
        }
        // With a password there, the name is what's typed just before it.
        let before = |is: fn(&Field) -> bool| password.and_then(|end| fields[..end].iter().rposition(is));
        let mut user = before(Field::is_user).or_else(|| before(Field::is_plain));
        if let Some(at) = focus.filter(|at| Some(*at) != password && Some(*at) != code && fields[*at].is_user()) {
            user = Some(at);
        }
        if user.is_none() && password.is_none() {
            user = fields.iter().position(Field::is_user);
        }
        if focus.is_some() && own(user).or(own(password)).or(own(code)).is_none() {
            return Self::default();
        }
        // Without a password, and with nobody in it, one box called "email" may be for anything.
        if password.is_none() && code.is_none() && focus.is_none() {
            return Self::default();
        }
        Self { user, password, code: code.into_iter().collect() }
    }

    pub fn is_empty(&self) -> bool {
        self.user.is_none() && self.password.is_none() && self.code.is_empty()
    }

    /// Under which box the sheet goes.
    pub fn first(&self, fields: &[Field]) -> Option<usize> {
        let all = || self.user.into_iter().chain(self.password).chain(self.code.first().copied());
        // Halfway through a code it still goes under the first of its boxes.
        all().find(|at| fields[*at].focused).or_else(|| all().next())
    }
}

/// The boxes for a password nobody has yet, by where they are in the list.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fresh {
    /// The page is for making an account, and not maybe for something else, such as another password for one there is.
    pub sure: bool,
    /// Its boxes say so, or it's sure anyway. Otherwise it's more likely a page to sign in on, but it could be.
    pub likely: bool,
    /// Once, or as often as it wants to have it.
    pub passwords: Vec<usize>,
    /// The email address, or else the username.
    pub name: Option<usize>,
    pub mail: bool,
}

const NEW: &[&str] = &["new-password", "new_password", "newpassword", "new password", "create password", "create a password", "create your password", "choose a password", "choose password", "set a password"];
const AGAIN: &[&str] = &["confirm", "repeat", "retype", "re-type", "re-enter", "reenter", "again", "verify", "password2", "passwd2", "pass2", "wiederhol", "bestätig", "confirmer", "confirmar", "conferma", "répét", "repet", "ripet", "herhaal", "bevestig", "gjenta", "bekräfta", "powtórz", "potwierdź", "повтор", "подтверд", "确认", "確認"];
const OLD: &[&str] = &["current", "old password", "old-password", "old_password", "oldpassword", "existing"];
const MAIL: &[&str] = &["email", "e-mail"];
const JOINS: &[&str] = &["signup", "sign-up", "sign_up", "sign up", "register", "registration", "join", "create-account", "create_account", "createaccount", "create account", "create an account", "create your", "new-account", "newaccount", "enroll"];
const ENTERS: &[&str] = &["login", "log-in", "log_in", "log in", "signin", "sign-in", "sign_in", "sign in", "logon", "reset", "forgot", "recover"];

/// Whether a page is for making an account, by its address and its title.
pub fn joins(address: &str, title: &str) -> bool {
    // What comes after a question mark is often where someone came from.
    let place = address.split_once("://").map_or(address, |(_, rest)| rest).split_once('/').map_or("", |(_, rest)| rest);
    let place = match place.split_once('?') {
        Some((before, after)) => format!("{before} {}", after.split_once('#').map_or("", |(_, last)| last)),
        None => place.to_owned(),
    };
    let says = |text: &str, any: &[&str]| any.iter().any(|one| text.contains(one));
    let (place, title) = (place.to_lowercase(), title.to_lowercase());
    // Many have both in their title.
    says(&place, JOINS) && !says(&place, ENTERS) || !says(&place, ENTERS) && says(&title, JOINS) && !says(&title, ENTERS)
}

impl Fresh {
    /// Nothing if a new password can't be what's wanted here.
    pub fn find(fields: &[Field], joins: bool) -> Option<Self> {
        let secret = |at: usize| fields[at].secret && !fields[at].is_code();
        // Those of one form are right after each other. A page can have one to sign in as well.
        let mut groups: Vec<Vec<usize>> = Vec::new();
        for at in 0..fields.len() {
            match groups.last_mut() {
                _ if !secret(at) => {}
                Some(group) if group.last() == Some(&(at - 1)) => group.push(at),
                _ => groups.push(vec![at]),
            }
        }
        let focus = fields.iter().position(|field| field.focused);
        let is_new = |group: &Vec<usize>| group.iter().any(|at| fields[*at].has(NEW));
        let mut passwords = match focus {
            Some(focus) => groups.into_iter().find(|group| group.last() >= Some(&focus))?,
            None => groups.iter().find(|group| group.len() > 1 || is_new(group)).or(groups.first())?.clone(),
        };
        if passwords.iter().any(|at| fields[*at].has(OLD)) {
            return None;
        }
        // One box that wants it "again" is where someone proves who they are.
        if passwords.len() > 2 || fields[passwords[0]].has(AGAIN) && !is_new(&passwords) {
            return None;
        }
        // Something else that's hidden, such as a number to go with it.
        passwords.truncate(1 + passwords.get(1).is_some_and(|at| fields[*at].has(AGAIN) || fields[*at].has(NEW)) as usize);
        let likely = joins || passwords.len() == 2 || is_new(&passwords);
        // Its name is above it, but not above what belongs to a form before it.
        let from = (0..passwords[0]).rev().find(|at| secret(*at)).map_or(0, |at| at + 1);
        let last = |is: &dyn Fn(&Field) -> bool| (from..passwords[0]).rev().find(|at| is(&fields[*at]));
        let mail = last(&|field| field.is_plain() && field.has(MAIL));
        let name = mail.or_else(|| last(&Field::is_user));
        if focus.is_some_and(|at| !passwords.contains(&at) && !(from..passwords[0]).contains(&at)) {
            return None;
        }
        Some(Self { sure: joins, likely, passwords, name, mail: mail.is_some() })
    }
}

/// Four to eight narrow boxes beside each other are for one code.
fn split_code(fields: &[Field], focus: Option<usize>) -> Vec<usize> {
    let beside = |a: &Field, b: &Field| b.at.0 >= a.at.2 && b.at.0 - a.at.2 < 3 * (a.at.2 - a.at.0) && (b.at.1 - a.at.1).abs() <= 4 && ((b.at.2 - b.at.0) - (a.at.2 - a.at.0)).abs() <= 6;
    let mut start = 0;
    while start < fields.len() {
        let mut end = start + 1;
        while end < fields.len() && fields[start].is_narrow() && fields[end].is_narrow() && beside(&fields[end - 1], &fields[end]) {
            end += 1;
        }
        if (4..=8).contains(&(end - start)) && focus.is_none_or(|at| (start..end).contains(&at)) {
            return (start..end).collect();
        }
        start = end;
    }
    Vec::new()
}

/// The page something's on.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Page {
    /// As it's saved with a login: small letters, without "www." or a port.
    pub host: String,
    /// It came encrypted, so it's from who it says, and what goes in there is read by nobody on the way.
    pub sealed: bool,
}

impl Page {
    /// From the address a browser gives. Nothing if it isn't an ordinary page.
    pub fn of(address: &str) -> Option<Self> {
        let (scheme, rest) = address.split_once("://")?;
        let sealed = match scheme {
            "https" => true,
            "http" => false,
            _ => return None,
        };
        let place = rest.split(['/', '?', '#']).next()?;
        // Browsers leave out the name and password some addresses have, and write out every other letter. Anything else isn't from one.
        let usual = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '-' | '_' | ':' | '[' | ']');
        if place.is_empty() || !place.chars().all(usual) {
            return None;
        }
        let host = whole_host(address);
        (!host.is_empty()).then_some(Self { host, sealed })
    }
}

/// What was in front when the keys were pressed.
#[derive(Clone, Debug, Default)]
pub struct Seen {
    /// Nothing if it's a program of its own.
    pub page: Option<Page>,
    /// The program's file, and what it calls itself.
    pub program: String,
    pub named: String,
    pub user: bool,
    pub password: bool,
    pub code: bool,
    /// The box the sheet goes under.
    pub at: Edges,
    pub places: Places,
    pub fresh: Option<Wanted>,
}

/// A page that wants a new password.
#[derive(Clone, Debug, Default)]
pub struct Wanted {
    /// As in `Fresh`.
    pub sure: bool,
    pub likely: bool,
    /// The box for it.
    pub at: Edges,
    pub passwords: Vec<Vec<i32>>,
    /// The box for the email address or the username, if there's one, and what someone has typed there already.
    pub name: Vec<i32>,
    pub mail: bool,
    pub typed: String,
}

impl Seen {
    /// What a yes is remembered under.
    pub fn name(&self) -> String {
        match &self.page {
            Some(page) => format!("page {}", page.host),
            None => format!("program {}", self.program.to_lowercase()),
        }
    }

    /// As the sheet says it.
    pub fn place(&self) -> &str {
        self.page.as_ref().map_or(self.named.as_str(), |page| &page.host)
    }
}

/// Windows' own numbers for the boxes, by which they're found again. Nothing about what's in them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Places {
    pub window: isize,
    pub process: u32,
    pub user: Vec<i32>,
    pub password: Vec<i32>,
    /// Where a new password goes once more.
    #[serde(default)]
    pub again: Vec<Vec<i32>>,
    pub code: Vec<Vec<i32>>,
}

/// What goes where. It's handed to another copy of the program, which does only this and stops, so that nothing of it stays behind in this one.
#[derive(Default, Serialize, Deserialize, Zeroize, ZeroizeOnDrop)]
pub struct Order {
    #[zeroize(skip)]
    pub places: Places,
    /// The page it's meant for. If the boxes are on another by then, nothing goes in.
    #[zeroize(skip)]
    pub page: Option<Page>,
    pub user: String,
    pub password: String,
    pub code: String,
}

/// Why nothing was filled in, or not all of it.
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(u8)]
pub enum Why {
    /// The page is another one by now, or the box is gone.
    Changed = 3,
    /// The box doesn't take it.
    Refused = 4,
    Failed = 5,
}

impl Why {
    pub fn numbered(number: i32) -> Self {
        [Self::Changed, Self::Refused].into_iter().find(|why| *why as i32 == number).unwrap_or(Self::Failed)
    }

    pub fn text(self) -> &'static str {
        match self {
            Self::Changed => "The page changed, so nothing was filled in.",
            Self::Refused => "This box doesn't take it. Copy it instead.",
            Self::Failed => "It couldn't be filled in. Copy it instead.",
        }
    }
}

/// Which login someone said yes to for a page or a program, by `Seen::name`.
pub type Said = BTreeMap<String, String>;

/// Which of the rows may be offered there, by where they are in `rows`. For a page that's by its address alone, so one that only looks like
/// another gets nothing. A program can call itself anything, so it only gets what was picked for it before.
///
/// With each comes whether it may go in without asking: only at the very address it was kept for, or where someone said yes to it before. A
/// neighbour under the same ending can be a stranger, as nobody knows all endings under which anyone gets a name.
pub fn fits(seen: &Seen, rows: &[Row], logins: &[Login], said: &Said) -> Vec<(usize, bool)> {
    let chosen = said.get(&seen.name());
    let host = |row: &Row| row.login.and_then(|at| logins.get(at)).map(|login| whole_host(&login.url));
    let mut found: Vec<(usize, bool)> = rows
        .iter()
        .enumerate()
        .filter_map(|(at, row)| {
            let yes = row.login.is_some() && chosen == row.ids.first();
            let Some(page) = &seen.page else { return yes.then_some((at, true)) };
            let saved = host(row)?;
            same_owner(&saved, &page.host).then_some((at, yes || saved == page.host))
        })
        .collect();
    found.sort_by_key(|(_, sure)| !sure);
    found
}

/// The address this one is easily taken for, if it's one of the saved ones.
pub fn mistaken<'a>(host: &str, saved: impl Iterator<Item = &'a str>) -> Option<String> {
    let here = owner(host)?;
    let bare = |owner: &str| owner.split('.').next().unwrap_or_default().to_owned();
    // Letters that look alike, as one.
    let alike = |text: &str| text.replace("rn", "m").replace("vv", "w").chars().map(|c| match c { '0' => 'o', '1' | 'i' | 'j' => 'l', '5' => 's', '3' => 'e', c => c }).filter(|c| *c != '-').collect::<String>();
    saved.map(whole_host).find(|there| {
        let Some(theirs) = owner(there).filter(|theirs| *theirs != here) else { return false };
        let (name, own) = (bare(theirs), bare(here));
        if name.len() < 4 {
            return false;
        }
        // "paypal.com.signin.example" and "paypal-help.com" have the whole name in them.
        alike(&name) == alike(&own) || (name.len() > 5 && one_off(&name, &own)) || host.split(['.', '-']).any(|part| alike(part) == alike(&name))
    })
}

/// One letter was left out, put in, changed, or has changed places with the next.
fn one_off(a: &str, b: &str) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let (short, long) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    let same = short.iter().zip(&long).take_while(|(a, b)| a == b).count();
    match long.len() - short.len() {
        0 if same == long.len() => false,
        0 => short[same + 1..] == long[same + 1..] || (same + 1 < long.len() && short[same] == long[same + 1] && short[same + 1] == long[same] && short[same + 2..] == long[same + 2..]),
        1 => short[same..] == long[same + 1..],
        _ => false,
    }
}

/// Endings under which anyone can have a name of their own, besides those with one part. Not all there are: with one that's
/// missing here, more is offered than should be, so the ones with pages of strangers matter most. The same as the phone's.
const SHARED: &[&str] = &[
    "github.io", "gitlab.io", "vercel.app", "netlify.app", "pages.dev", "workers.dev", "web.app", "firebaseapp.com", "herokuapp.com", "azurewebsites.net", "cloudfront.net",
    "amazonaws.com", "blogspot.com", "wordpress.com", "weebly.com", "wixsite.com", "squarespace.com", "myshopify.com", "tumblr.com", "replit.app", "repl.co", "glitch.me",
    "notion.site", "ngrok.io", "ngrok.app", "ngrok-free.app", "duckdns.org", "ddns.net", "no-ip.org", "dyndns.org", "surge.sh", "render.com", "onrender.com", "fly.dev", "deno.dev",
    "r2.dev", "webflow.io", "framer.app", "carrd.co", "itch.io", "neocities.org", "altervista.org", "translate.goog", "appspot.com", "run.app", "azurestaticapps.net", "ts.net",
    "blogspot.com.au", "blogspot.co.uk", "blogspot.de", "blogspot.fr", "blogspot.ca", "blogspot.in", "streamlit.app", "supabase.co", "pythonanywhere.com", "hf.space", "ngrok.dev",
    "ngrok-free.dev", "square.site", "cloudapp.net", "cloudapp.azure.com", "azureedge.net", "eu.org", "uk.com", "us.com", "eu.com", "gb.net", "in.net", "eco.br", "blog.br", "firm.in",
    "substack.com", "medium.com", "gitbook.io", "readthedocs.io", "codeberg.page", "bitbucket.io", "webcontainer.io", "stackblitz.io", "csb.app", "codesandbox.io", "railway.app",
    "up.railway.app", "koyeb.app", "northflank.app", "wixstudio.io", "wpengine.com", "wpcomstaging.com", "myfritz.net", "synology.me", "hopto.org", "zapto.org", "sytes.net",
    "strikingly.com", "jimdofree.com", "webador.com", "godaddysites.com", "mystrikingly.com", "livejournal.com", "bubbleapps.io", "softr.app", "typeform.com",
    "trycloudflare.com", "sharepoint.com", "zendesk.com", "atlassian.net", "lovable.app", "bolt.host", "claude.site",
];

/// The part of an address that belongs to one owner: "login.nab.com.au" is nab.com.au's. None for a number or a bare name.
fn owner(host: &str) -> Option<&str> {
    let host = host.trim_end_matches('.');
    let labels: Vec<&str> = host.split('.').collect();
    if labels.len() < 2 || labels.iter().any(|label| label.is_empty()) || labels[labels.len() - 1].bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let shared = SHARED.iter().filter(|end| host == **end || host.strip_suffix(**end).is_some_and(|rest| rest.ends_with('.'))).max_by_key(|end| end.len());
    let ending = match shared {
        Some(end) => end.split('.').count(),
        // Under a country, a short second part is usually everyone's: com.au, co.uk, or.jp.
        None if labels.len() > 2 && labels[labels.len() - 1].len() == 2 && labels[labels.len() - 2].len() <= 4 && EVERYONE.contains(&labels[labels.len() - 2]) => 2,
        None => 1,
    };
    // Without a name before the ending it's nobody's.
    let at = labels.len().checked_sub(ending + 1)?;
    Some(&host[labels[..at].iter().map(|label| label.len() + 1).sum()..])
}

const EVERYONE: &[&str] = &["com", "co", "net", "org", "gov", "govt", "gob", "gouv", "edu", "ac", "or", "ne", "go", "id", "asn", "sch", "nhs", "ltd", "plc", "me", "info", "biz", "web", "gen", "nom", "mil"];

pub fn same_owner(saved: &str, there: &str) -> bool {
    saved == there && !saved.is_empty() || matches!((owner(saved), owner(there)), (Some(a), Some(b)) if a == b)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn boxes(all: &[&str]) -> Vec<Field> {
        // "*" is a password box, ">" the one someone is in.
        all.iter().enumerate().map(|(i, words)| Field { words: words.trim_start_matches(['*', '>']).into(), secret: words.contains('*'), focused: words.contains('>'), at: (10, 40 * i as i32, 310, 40 * i as i32 + 36) }).collect()
    }

    fn found(all: &[&str]) -> (Option<usize>, Option<usize>, Vec<usize>) {
        let form = Form::find(&boxes(all));
        (form.user, form.password, form.code)
    }

    #[test]
    fn finds_the_boxes_of_a_sign_in() {
        assert_eq!(found(&["Search", ">Email", "*Password"]), (Some(1), Some(2), vec![]));
        // Whichever of them someone is in, and also in none, as on a page that has just been opened.
        assert_eq!(found(&["Search", "Email", ">*Password"]), (Some(1), Some(2), vec![]));
        assert_eq!(found(&["Search", "Email", "*Password"]), (Some(1), Some(2), vec![]));
        // In another language the name is what's before the password.
        assert_eq!(found(&["Suche", "Benutzername oder Nummer", ">*Passwort"]), (Some(1), Some(2), vec![]));
        // One after the other.
        assert_eq!(found(&[">Email or phone identifierId"]), (Some(0), None, vec![]));
        assert_eq!(found(&[">*Enter your password"]), (None, Some(0), vec![]));
        // With a new password and once more, the one someone is in.
        assert_eq!(found(&["*Current password", ">*New password", "*Confirm"]).1, Some(1));
    }

    #[test]
    fn finds_where_a_new_password_goes() {
        let fresh = |all: &[&str], joins| Fresh::find(&boxes(all), joins).filter(|fresh| fresh.likely).map(|fresh| (fresh.passwords, fresh.name, fresh.mail));
        // On a page that's for that, one box will do.
        assert_eq!(fresh(&["Search", ">Email", "Username", "*Password"], true), Some((vec![3], Some(1), true)));
        assert_eq!(fresh(&["Username", ">*Password"], true), Some((vec![1], Some(0), false)));
        assert_eq!(fresh(&["Username", ">*Password"], false), None);
        // Otherwise it's what the boxes say.
        assert_eq!(fresh(&["Email", ">*Password", "*Confirm password"], false), Some((vec![1, 2], Some(0), true)));
        assert_eq!(fresh(&["Email", ">*Passwort", "*Passwort wiederholen"], false), Some((vec![1, 2], Some(0), true)));
        assert_eq!(fresh(&["*Create a password"], false), Some((vec![0], None, false)));
        // One to sign in at the top of the page, and one to join under it.
        let both = ["Email", "*Password", ">First name", "Email address", "*New password"];
        assert_eq!(fresh(&both, false), Some((vec![4], Some(3), true)));
        assert_eq!(fresh(&[">Email", "*Password", "First name", "Email address", "*New password"], false), None);
        assert_eq!(fresh(&["Email", "*Password", "First name", "Email address", "*New password"], false), Some((vec![4], Some(3), true)));
        // Another password for an account there is, or the one there is asked for once more.
        for other in [&[">*Current password", "*New password", "*Confirm"][..], &["*Current password", ">*New password", "*Confirm"], &[">*Confirm your password"], &["*Security code"], &[">Email"], &[">*Password", "*Security code"]] {
            assert_eq!(fresh(other, false), None, "{other:?}");
        }
        assert!(Fresh::find(&boxes(&[">Username", "*Password"]), false).is_some_and(|fresh| !fresh.sure && !fresh.likely));
        assert_eq!(fresh(&["Name", ">*Password", "*Number on your card"], true), Some((vec![1], None, false)));
        // A search under it is something else.
        assert_eq!(fresh(&["Email", "*Password", ">Search"], true), None);
    }

    #[test]
    fn pages_that_are_for_joining() {
        for (address, title) in [("https://example.com/signup", ""), ("https://example.com/accounts/emailsignup/", "Shop"), ("https://example.com/#/register", ""), ("https://example.com/?a=b#/register", ""), ("https://example.com/en/join?from=/login", "Example"), ("https://example.com/a/b", "Create your account")] {
            assert!(joins(address, title), "{address} {title}");
        }
        for (address, title) in [("https://example.com/login", "Example"), ("https://signup.example.com/", ""), ("https://example.com/login?next=/signup", ""), ("https://example.com/a", "Log in or sign up"), ("https://example.com/login", "Sign up or not"), ("https://example.com/password/reset", "Create your new password"), ("", "")] {
            assert!(!joins(address, title), "{address} {title}");
        }
    }

    #[test]
    fn leaves_other_boxes_alone() {
        for other in [">Search", ">Message #general", ">Comment", ">First name", ">Gift code", ">Postcode", ">Card number", ">Promo code"] {
            assert_eq!(found(&[other]), (None, None, vec![]), "{other}");
            assert_eq!(found(&["Email", "*Password", other]), (None, None, vec![]), "{other}, beside a sign-in");
        }
        // Nobody asked for the newsletter.
        assert_eq!(found(&["Your email"]), (None, None, vec![]));
        assert_eq!(found(&[]), (None, None, vec![]));
    }

    #[test]
    fn finds_where_a_code_goes() {
        for code in [">Enter the 6-digit code", ">Verification code", "app_totp", ">otp", ">Authentication code", "*>Security code"] {
            assert_eq!(found(&[code]), (None, None, vec![0]), "{code}");
        }
        let six = |focused: Option<usize>| -> Vec<Field> { (0..6).map(|i| Field { words: format!("Digit {}", i + 1), focused: focused == Some(i), at: (100 + 50 * i as i32, 200, 140 + 50 * i as i32, 248), ..Default::default() }).collect() };
        for focused in [Some(0), Some(3), None] {
            let form = Form::find(&six(focused));
            assert_eq!((form.code.clone(), form.user, form.password), ((0..6).collect(), None, None));
            assert_eq!(form.first(&six(focused)), Some(0));
        }
        // Someone is in another box on that page.
        let mut more = six(None);
        more.push(Field { words: "Search".into(), focused: true, at: (0, 0, 300, 30), ..Default::default() });
        assert!(Form::find(&more).is_empty());
        // Three are a date.
        assert!(Form::find(&six(Some(0))[..3]).is_empty());
    }

    #[test]
    fn a_password_never_goes_where_it_can_be_read() {
        // Whatever they're called, only a box that hides what's in it is one for the password.
        for words in ["Password", "password", "pass", "Passwort", "pwd"] {
            let form = Form::find(&boxes(&["Email", &format!(">{words}")]));
            assert_eq!(form.password, None, "{words}");
        }
    }

    #[test]
    fn pages_go_by_their_real_address() {
        let page = |address| Page::of(address).map(|page| (page.host, page.sealed));
        assert_eq!(page("https://www.discord.com/login?to=github.com"), Some(("discord.com".into(), true)));
        assert_eq!(page("http://192.168.1.1/"), Some(("192.168.1.1".into(), false)));
        assert_eq!(page("https://example.com:8443/#discord.com"), Some(("example.com".into(), true)));
        assert_eq!(page("https://xn--dscord-q9a.com/"), Some(("xn--dscord-q9a.com".into(), true)));
        for odd in ["", "discord.com", "about:blank", "file:///C:/discord.com", "chrome://settings", "data:text/html,https://discord.com", "blob:https://discord.com/1", "javascript://discord.com/%0a", "https://discord.com@evil.example/", "https://discord.com\\@evil.example/", "https://dіscord.com/", "https:///discord.com", "https://DISCORD.com/", " https://discord.com/"] {
            assert_eq!(page(odd), None, "{odd}");
        }
    }

    fn seen(host: &str) -> Seen {
        Seen { page: Some(Page { host: host.into(), sealed: true }), ..Default::default() }
    }

    #[test]
    fn a_login_only_goes_where_it_belongs() {
        let logins: Vec<Login> = [("a", "https://www.example.com/login"), ("b", "sam.github.io"), ("c", "https://nab.com.au"), ("d", "")]
            .map(|(id, url)| Login { id: id.into(), title: id.into(), url: url.into(), password: zeroize::Zeroizing::new("x".into()), ..Default::default() })
            .into();
        let rows = stash::rows::build(&logins, &[], &Default::default(), &Default::default());
        let offered = |seen: &Seen, said: &Said| -> Vec<(String, bool)> { fits(seen, &rows, &logins, said).into_iter().map(|(at, sure)| (rows[at].ids[0].clone(), sure)).collect() };
        let none = Said::new();
        assert_eq!(offered(&seen("example.com"), &none), [("a".to_owned(), true)]);
        // A neighbour is asked about, until someone said yes.
        assert_eq!(offered(&seen("accounts.example.com"), &none), [("a".to_owned(), false)]);
        let yes = Said::from([(seen("accounts.example.com").name(), "a".to_owned())]);
        assert_eq!(offered(&seen("accounts.example.com"), &yes), [("a".to_owned(), true)]);
        assert_eq!(offered(&seen("other.example.com"), &yes), [("a".to_owned(), false)]);
        for stranger in ["example.co", "example.com.evil.net", "evilexample.com", "eve.github.io", "github.io", "other.com.au", "com.au", "192.168.1.1"] {
            assert_eq!(offered(&seen(stranger), &none), [], "{stranger}");
        }
        // Not even with a yes: that's asked every time.
        let yes = Said::from([(seen("example.co").name(), "a".to_owned())]);
        assert_eq!(offered(&seen("example.co"), &yes), []);
        // A program gets what was picked for it, whatever it calls itself.
        let program = |program: &str| Seen { program: program.into(), named: "example.com".into(), ..Default::default() };
        assert_eq!(offered(&program("C:\\A.exe"), &none), []);
        let yes = Said::from([(program("C:\\A.exe").name(), "d".to_owned())]);
        assert_eq!(offered(&program("c:\\a.EXE"), &yes), [("d".to_owned(), true)]);
        assert_eq!(offered(&program("C:\\B.exe"), &yes), []);
    }

    #[test]
    fn addresses_that_look_like_a_saved_one() {
        let saved = ["https://discord.com", "github.com/login", "https://www.paypal.com", "x.com", "steampowered.com"];
        let like = |host| mistaken(host, saved.into_iter());
        for (host, of) in [("dlscord.com", "discord.com"), ("d1scord.com", "discord.com"), ("discord.co", "discord.com"), ("discrod.com", "discord.com"), ("discord-login.net", "discord.com"), ("githulb.com", "github.com"), ("paypal.com.signin.example", "paypal.com"), ("paypa1.com", "paypal.com"), ("stearnpowered.com", "steampowered.com")] {
            assert_eq!(like(host).as_deref(), Some(of), "{host}");
        }
        for host in ["discord.com", "gist.github.com", "example.com", "y.com", "record.com", "192.168.1.1", ""] {
            assert_eq!(like(host), None, "{host}");
        }
    }

    /// The phone has the same rules, in a file of its own. If one of them learns of another ending, so should the other.
    #[test]
    fn the_same_owners_as_on_the_phone() {
        let (phone, here) = (include_str!("../android/core/src/phone.rs"), include_str!("fill.rs"));
        for (from, to) in [("const SHARED", "];"), ("fn owner(", "\n}\n"), ("const EVERYONE", "];"), ("fn same_owner(", "\n}\n")] {
            let part = |all: &str| {
                let all = all.replace('\r', "");
                let start = all.find(from).unwrap();
                all[start..start + all[start..].find(to).unwrap()].to_owned()
            };
            assert_eq!(part(phone), part(here), "{from}");
        }
    }
}
