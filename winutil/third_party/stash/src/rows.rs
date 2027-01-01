//! Turns saved passwords and two-factor accounts into one list, joining the two halves of a login.

use crate::{icons, logins::Login, otp::Account};
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub name: String,
    pub user: String,
    /// The account as the list shows it: Gmail goes without saying.
    pub shown: String,
    /// Positions among the logins and the two-factor accounts.
    pub login: Option<usize>,
    pub code: Option<usize>,
    pub icon: Option<u16>,
    /// What a group remembers it by: its password, its code, or both.
    pub ids: Vec<String>,
    host: String,
    search: String,
}

impl Row {
    /// Names this login's site might be known by.
    pub fn sites(&self) -> Vec<String> {
        let first = self.name.split(|c: char| !c.is_alphanumeric()).find(|w| !w.is_empty()).unwrap_or_default();
        [squash(&self.name), squash(&self.host), squash(first)].into_iter().filter(|s| !s.is_empty()).collect()
    }

    /// Tells this row from every other. Two logins can have the same name and person, so those won't do.
    pub fn key(&self) -> String {
        self.ids[0].clone()
    }
}

/// The icon of a login: the one picked for it, or else its site's logo.
pub fn login_icon(login: &Login, name: &str) -> Option<u16> {
    login.icon.as_deref().and_then(icons::chosen).or_else(|| icons::find(name, &whole_host(&login.url)))
}

/// The same for a code.
pub fn code_icon(account: &Account, name: &str) -> Option<u16> {
    account.icon.as_deref().and_then(icons::chosen).or_else(|| icons::find(name, ""))
}

/// Which login a code goes with, by their ids, where someone has said so. Nothing means none at all.
pub type Links = BTreeMap<String, Option<String>>;

pub fn build(logins: &[Login], accounts: &[Account], links: &Links, uses: &BTreeMap<String, u32>) -> Vec<Row> {
    let partner = pair(logins, accounts, links);
    let mut codes = vec![None; logins.len()];
    for (a, login) in partner.iter().enumerate() {
        if let Some(i) = login {
            codes[*i] = Some(a);
        }
    }
    let mut rows: Vec<Row> = logins
        .iter()
        .enumerate()
        .map(|(i, login)| {
            let host = host_name(&login.url);
            let name = [login.title.as_str(), host.as_str(), login.username.as_str()].into_iter().find(|n| !n.is_empty()).unwrap_or("Unnamed");
            let own = codes[i];
            Row {
                name: name.to_owned(),
                user: login.username.clone(),
                login: Some(i),
                code: own,
                shown: String::new(),
                // Whichever was picked by hand, the login's first. A code's own would otherwise never be seen.
                icon: own.filter(|_| login.icon.is_none()).and_then(|a| accounts[a].icon.as_deref()).and_then(icons::chosen).or_else(|| login_icon(login, name)),
                ids: std::iter::once(login.id.clone()).chain(own.map(|a| accounts[a].id())).collect(),
                host: host.clone(),
                search: format!("{name} {} {host}", login.username).to_lowercase(),
            }
        })
        .collect();
    rows.extend(accounts.iter().enumerate().filter(|(i, _)| partner[*i].is_none()).map(|(i, account)| (i, account, known_name(account))).map(|(i, account, (name, user))| Row {
        name: name.to_owned(),
        user: user.to_owned(),
        login: None,
        code: Some(i),
        shown: String::new(),
        icon: code_icon(account, name),
        ids: vec![account.id()],
        host: String::new(),
        search: format!("{} {}", account.title(), account.subtitle()).to_lowercase(),
    }));

    let people: HashSet<(String, String)> = rows.iter().map(|row| (squash(&row.name), row.user.to_ascii_lowercase())).collect();
    for row in &mut rows {
        let short = without_gmail(&row.user);
        // Unless another account on the same site really is called that.
        let taken = short != row.user && people.contains(&(squash(&row.name), short.to_ascii_lowercase()));
        row.shown = if taken { row.user.clone() } else { short.to_owned() };
    }
    rows.sort_by_cached_key(|row| {
        let used = row.ids.iter().filter_map(|id| uses.get(id)).max().copied().unwrap_or(0);
        (std::cmp::Reverse(used), row.code.is_none(), row.name.to_lowercase(), row.user.to_lowercase())
    });
    rows
}

/// Every word typed has to appear. The name counts for most, then the account as the list shows it, then what's
/// hidden: the site, and the ending of a Gmail address. Rows that match equally well stay in the order they were in.
pub fn search<'a>(rows: &'a [Row], typed: &str) -> Vec<&'a Row> {
    let typed = typed.trim().to_lowercase();
    let mut found: Vec<&Row> = rows.iter().filter(|row| typed.split_whitespace().all(|w| row.search.contains(w))).collect();
    found.sort_by_cached_key(|row| {
        let (name, user) = (row.name.to_lowercase(), without_gmail(&row.user).to_lowercase());
        let place = |word: &str| match name.find(word) {
            Some(0) => 0,
            Some(_) => 1,
            None if user.contains(word) => 2,
            None => 3,
        };
        (!name.starts_with(&typed), typed.split_whitespace().map(place).sum::<usize>())
    });
    found
}

/// Some apps export "Unknown" or "undefined" where they had nothing to say.
fn known_name(account: &Account) -> (&str, &str) {
    let blank = |text: &str| ["unknown", "undefined", "null"].iter().any(|w| text.trim().eq_ignore_ascii_case(w));
    let user = if blank(account.subtitle()) { "" } else { account.subtitle() };
    if !blank(account.title()) || user.is_empty() {
        return (account.title(), user);
    }
    match user.strip_suffix(')').and_then(|rest| rest.split_once(" (")) {
        Some((name, inside)) => (name, inside),
        None => (user, ""),
    }
}

/// For each two-factor account, the login it belongs to. A wrong pairing would hand out the wrong
/// code, so anything ambiguous stays separate.
pub fn pair(logins: &[Login], accounts: &[Account], links: &Links) -> Vec<Option<usize>> {
    let mut partner: Vec<Option<usize>> = vec![None; accounts.len()];
    // What someone chose comes before any guess. A code whose login is gone is free again.
    let chosen: Vec<Option<Option<usize>>> = accounts
        .iter()
        .map(|account| match links.get(&account.id()) {
            Some(Some(id)) => logins.iter().position(|l| l.id == *id).map(Some),
            Some(None) => Some(None),
            None => None,
        })
        .collect();
    for (a, choice) in chosen.iter().enumerate() {
        if let Some(Some(i)) = choice
            && !partner.contains(&Some(*i))
        {
            partner[a] = Some(*i);
        }
    }
    let mut taken = vec![false; logins.len()];
    partner.iter().flatten().for_each(|i| taken[*i] = true);
    let free = |a: usize| chosen[a].is_none();
    // First the ones where both the site and the person agree, and only one code and one login do. How well the names
    // fit settles it if there are more: "Google" goes with "Google" when there's a "Google Cloud" or a "Gmail" as well.
    let Known { own, sites, .. } = Known::of(logins, accounts);
    let mut people: HashMap<String, Vec<usize>> = HashMap::new();
    for i in (0..logins.len()).filter(|i| !taken[*i]) {
        people.entry(logins[i].username.trim().to_ascii_lowercase()).or_default().push(i);
    }
    let same_name = |a: usize| people.get(&accounts[a].subtitle().trim().to_ascii_lowercase()).into_iter().flatten().copied();
    let fit = |a: usize, i: usize| {
        if !same_user(&logins[i].username, accounts[a].subtitle()) {
            0
        } else if sites[a].name == own[i].name {
            3
        } else if own[i].same(&sites[a]) {
            2
        } else {
            // Another name for the same company is only enough along with the same address.
            usize::from(own[i].same_family(&sites[a]) && logins[i].username.contains('@'))
        }
    };
    let best = |all: Vec<(usize, usize)>| {
        let most = all.iter().map(|(_, fit)| *fit).max().filter(|fit| *fit > 0)?;
        let mut all = all.into_iter().filter(|(_, fit)| *fit == most);
        all.next().filter(|_| all.next().is_none()).map(|(at, _)| at)
    };
    let exact: Vec<Option<usize>> = (0..accounts.len())
        .map(|a| best(same_name(a).filter(|_| free(a)).map(|i| (i, fit(a, i))).collect()))
        .collect();
    let mut wanted: BTreeMap<usize, Vec<(usize, usize)>> = BTreeMap::new();
    for (a, i) in exact.iter().enumerate().filter_map(|(a, i)| Some((a, (*i)?))) {
        wanted.entry(i).or_default().push((a, fit(a, i)));
    }
    for (i, codes) in wanted {
        if let Some(a) = best(codes) {
            partner[a] = Some(i);
        }
    }
    // Then sites with a single login and a single code, unless they name different people.
    for a in (0..accounts.len()).filter(|&a| free(a)) {
        if partner[a].is_none()
            && let Some(i) = single(&own, &sites, a, |login, code| login.same(code))
            && !partner.contains(&Some(i))
            && !different_people(&logins[i], &accounts[a])
            && !is_key(&logins[i])
        {
            partner[a] = Some(i);
        }
    }
    partner
}

/// The login for a code's site, if there's only one, and no other code for that login.
fn single(logins: &[Site], codes: &[Site], a: usize, same: impl Fn(&Site, &Site) -> bool) -> Option<usize> {
    let mut there = (0..logins.len()).filter(|&i| same(&logins[i], &codes[a]));
    let i = there.next().filter(|_| there.next().is_none())?;
    // A code that only has someone's address doesn't say what it's for. "pat@gmail.com" may be anywhere.
    if codes[a].title.contains('@') && !codes[a].title.contains(char::is_whitespace) && codes[a].name != logins[i].name {
        return None;
    }
    (codes.iter().filter(|other| same(&logins[i], other)).count() == 1).then_some(i)
}

/// Logins and codes with what their sites and people are called, worked out once however many get compared.
pub struct Known<'a> {
    logins: &'a [Login],
    accounts: &'a [Account],
    own: Vec<Site<'a>>,
    sites: Vec<Site<'a>>,
}

impl<'a> Known<'a> {
    pub fn of(logins: &'a [Login], accounts: &'a [Account]) -> Self {
        let code = |account: &'a Account| Site::called(account.title(), known_name(account).1);
        Self { logins, accounts, own: logins.iter().map(Site::of).collect(), sites: accounts.iter().map(code).collect() }
    }

    /// Is there little enough doubt that a code goes with a login to say so beforehand? The site has to be the same and so
    /// does the person, with nothing else like either. If one of them names nobody, they have to be the only two there.
    pub fn sure(&self, a: usize, i: usize) -> bool {
        let (login, account) = (&self.logins[i], &self.accounts[a]);
        let same = |login: &Site, code: &Site| login.same(code) || login.same_family(code);
        let both = |i: usize, a: usize| !self.own[i].who.is_empty() && self.own[i].who == self.sites[a].who && same(&self.own[i], &self.sites[a]);
        if both(i, a) {
            return (0..self.logins.len()).filter(|&i| both(i, a)).count() == 1 && (0..self.accounts.len()).filter(|&a| both(i, a)).count() == 1;
        }
        let nobody = login.username.trim().is_empty() || known_name(account).1.trim().is_empty();
        nobody && !is_key(login) && single(&self.own, &self.sites, a, same) == Some(i)
    }

    /// Logins a code could belong to, likeliest first. For someone to choose from, so it's freer than `pair`.
    pub fn likely(&self, account: &Account) -> Vec<usize> {
        let (site, user) = known_name(account);
        let site = Site::called(site, user);
        let score = |here: &Site| {
            let near = |a: &str, b: &str| a.len() >= 3 && b.len() >= 3 && (a.contains(b) || b.contains(a));
            let place = if here.same(&site) { 4 } else if here.same_family(&site) { 3 } else if near(&site.name, &here.name) || near(&site.name, &here.host) { 2 } else { return 0 };
            place + if site.who.is_empty() || here.who.is_empty() { 1 } else if site.who == here.who { 3 } else if near(&site.who, &here.who) { 2 } else { 0 }
        };
        let mut found: Vec<(u32, usize)> = self.own.iter().enumerate().map(|(i, l)| (score(l), i)).filter(|(s, _)| *s > 0).collect();
        found.sort_by_key(|(s, i)| (std::cmp::Reverse(*s), *i));
        found.into_iter().map(|(_, i)| i).collect()
    }
}

/// `Known::sure` for when there's only one to ask about.
pub fn sure(logins: &[Login], accounts: &[Account], a: usize, i: usize) -> bool {
    Known::of(logins, accounts).sure(a, i)
}

/// `Known::likely` for when there's only one to ask about.
pub fn likely(logins: &[Login], account: &Account) -> Vec<usize> {
    Known::of(logins, &[]).likely(account)
}

/// Far longer than a password and with no username: an API key someone keeps among the logins.
fn is_key(login: &Login) -> bool {
    login.username.trim().is_empty() && login.password.chars().count() >= 50
}

pub fn without_gmail(user: &str) -> &str {
    let user = user.trim();
    match user.len().checked_sub("@gmail.com".len()).and_then(|at| user.split_at_checked(at)) {
        Some((name, end)) if !name.is_empty() && end.eq_ignore_ascii_case("@gmail.com") => name,
        _ => user,
    }
}

fn same_user(a: &str, b: &str) -> bool {
    !a.is_empty() && !b.is_empty() && a.trim().eq_ignore_ascii_case(b.trim())
}

/// Two addresses or two plain names that differ. An address and a name may well be one person.
pub fn different_people(login: &Login, account: &Account) -> bool {
    let (a, b) = (login.username.trim(), known_name(account).1.trim());
    !a.is_empty() && !b.is_empty() && a.contains('@') == b.contains('@') && !same_user(a, b)
}

/// What a login's site or a code's is called, worked out once: every code is held against every login.
struct Site<'a> {
    title: &'a str,
    name: String,
    /// Only for a login.
    host: String,
    /// The person, without spaces, signs and a Gmail ending.
    who: String,
    family: Option<usize>,
}

impl<'a> Site<'a> {
    fn of(login: &'a Login) -> Self {
        let host = if on_loan(&login.url) { String::new() } else { host_name(&login.url) };
        Self { title: &login.title, name: squash(&login.title), family: family(&login.title).or_else(|| family(&host)), host: squash(&host), who: squash(without_gmail(&login.username)) }
    }

    fn called(title: &'a str, user: &str) -> Self {
        Self { title, name: squash(title), host: String::new(), who: squash(without_gmail(user)), family: family(title).or_else(|| family(&host_name(title))) }
    }

    /// Whether a code is for this login's site.
    fn same(&self, code: &Site) -> bool {
        let name = &code.name;
        !name.is_empty() && (*name == self.name || *name == self.host || self.name.starts_with(name) && begins(self.title, name) || name.starts_with(&self.host) && begins(code.title, &self.host))
    }

    /// Two names for one company's account, like Gmail and Google.
    fn same_family(&self, code: &Site) -> bool {
        self.family.is_some() && self.family == code.family
    }
}

/// Names that one account goes by, without spaces or signs.
const FAMILIES: [&[&str]; 12] = [
    &["google", "gmail", "googlemail", "youtube", "googleworkspace", "gsuite", "googleaccount"],
    &["microsoft", "outlook", "hotmail", "live", "msn", "office", "office365", "microsoft365", "microsoftonline", "xbox", "skype", "onedrive"],
    &["apple", "appleid", "appleaccount", "icloud"],
    &["proton", "protonmail", "protonvpn", "protonpass", "protondrive"],
    &["twitter", "x", "xtwitter"],
    &["facebook", "meta", "messenger"],
    &["epicgames", "epic", "epicgamesstore", "fortnite"],
    &["ea", "origin", "eagames", "electronicarts"],
    &["battlenet", "blizzard"],
    &["playstation", "playstationnetwork", "psn", "sonyentertainmentnetwork"],
    &["steam", "steampowered", "steamcommunity"],
    &["discord", "discordapp"],
];

fn family(name: &str) -> Option<usize> {
    // "Gmail (work)" is still Gmail.
    let name = squash(name.split(['(', '[']).next().unwrap_or_default());
    FAMILIES.iter().position(|names| names.contains(&name.as_str()))
}

/// "steam (main)" and "GitHub.com" begin with a name that's a word of its own. "Metamask" doesn't begin with "meta",
/// nor "Server 10" with "Server 1".
fn begins(text: &str, name: &str) -> bool {
    if name.len() < 4 {
        return false;
    }
    let mut left = name;
    let mut letters = text.chars();
    while !left.is_empty() {
        let Some(c) = letters.next() else { return false };
        for c in c.to_lowercase().filter(|_| c.is_alphanumeric()) {
            let Some(rest) = left.strip_prefix(c) else { return false };
            left = rest;
        }
    }
    let number = name.ends_with(char::is_numeric);
    !letters.next().is_some_and(|c| c.is_alphabetic() || number && c.is_numeric())
}

fn squash(text: &str) -> String {
    text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// "https://accounts.google.com/signin" is google, "https://www.nab.com.au" is nab.
fn host_name(url: &str) -> String {
    let host = &whole_host(url);
    let labels: Vec<&str> = host.split('.').filter(|l| !l.is_empty()).collect();
    if labels.len() < 2 || labels.iter().all(|l| l.bytes().all(|b| b.is_ascii_digit())) {
        return host.to_owned();
    }
    let last = labels.len() - 1;
    let two_part = labels[last].len() == 2 && ["com", "co", "net", "org", "gov", "govt", "gouv", "gob", "edu", "ac", "or", "asn"].contains(&labels[last - 1])
        // "sam.id.au" is Sam's, but "api.id.me" belongs to ID.me.
        || labels[last - 1..] == ["id", "au"];
    labels[last.saturating_sub(if two_part { 2 } else { 1 })].to_owned()
}

/// "sam.github.io" is Sam's own page on GitHub's servers. The account there isn't the one at GitHub.
fn on_loan(url: &str) -> bool {
    const LENDERS: [&str; 6] = ["github.io", "gitlab.io", "vercel.app", "netlify.app", "replit.app", "notion.site"];
    let host = whole_host(url);
    LENDERS.iter().any(|end| host.strip_suffix(end).is_some_and(|rest| rest.ends_with('.')))
}

/// "https://www.Accounts.example.com:8080/in" is accounts.example.com.
pub fn whole_host(url: &str) -> String {
    let rest = url.trim().split_once("://").map_or(url.trim(), |(_, rest)| rest);
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = host.rsplit('@').next().unwrap_or_default();
    // "[fd00::1]:8080" has colons of its own.
    let end = if host.starts_with('[') { host.find(']').map(|at| at + 1) } else { host.find(':') };
    let host = host[..end.unwrap_or(host.len())].to_lowercase();
    host.strip_prefix("www.").map(str::to_owned).unwrap_or(host)
}
