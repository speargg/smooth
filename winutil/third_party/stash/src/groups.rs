//! Groups people make for themselves. They're kept with everything else, encrypted.

use crate::rows::Row;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// The colours a group can have.
pub const COLOURS: [[u8; 3]; 8] =
    [[255, 184, 77], [139, 123, 255], [62, 207, 142], [74, 168, 255], [255, 138, 92], [255, 96, 120], [94, 214, 220], [214, 140, 255]];

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Group {
    pub name: String,
    pub colour: usize,
    /// What `Row::ids` gives for each login in it. A login that's gone, or locked away, stays listed.
    pub members: BTreeSet<String>,
}

impl Group {
    pub fn has(&self, row: &Row) -> bool {
        row.ids.iter().any(|id| self.members.contains(id))
    }

    pub fn set(&mut self, row: &Row, on: bool) {
        for id in &row.ids {
            if on {
                self.members.insert(id.clone());
            } else {
                self.members.remove(id);
            }
        }
    }

    pub fn rgb(&self) -> [u8; 3] {
        COLOURS[self.colour % COLOURS.len()]
    }
}

fn plain(text: &str) -> String {
    text.trim().to_lowercase()
}

/// The group whose whole name has been typed. While a longer name could still be meant ("Game" on
/// the way to "Games"), it waits for a space.
pub fn typed(groups: &[Group], text: &str) -> Option<usize> {
    let name = plain(text);
    if name.is_empty() {
        return None;
    }
    let at = groups.iter().position(|g| plain(&g.name) == name)?;
    let longer = groups.iter().any(|g| plain(&g.name) != name && plain(&g.name).starts_with(&name));
    (!longer || text.ends_with(' ')).then_some(at)
}

/// Groups that what's typed so far could become.
pub fn hints(groups: &[Group], text: &str) -> Vec<usize> {
    let start = plain(text);
    if start.chars().count() < 2 {
        return Vec::new();
    }
    (0..groups.len()).filter(|&i| plain(&groups[i].name).starts_with(&start)).take(2).collect()
}

/// Is another group already called this?
pub fn taken(groups: &[Group], name: &str, except: Option<usize>) -> bool {
    groups.iter().enumerate().any(|(i, g)| Some(i) != except && plain(&g.name) == plain(name))
}

const KNOWN: [(&str, usize, &[&str]); 7] = [
    ("Games", 1, &[
        "steam", "epic", "epicgames", "discord", "roblox", "riot", "riotgames", "ubisoft", "ea", "origin", "activision", "battlenet", "blizzard",
        "playstation", "sony", "xbox", "nintendo", "rockstar", "rockstargames", "minecraft", "mojang", "gog", "faceit", "humblebundle",
        "razer", "nvidia", "curseforge", "nexusmods", "itch", "supercell", "wargaming", "valorant", "escapefromtarkov",
    ]),
    ("Money", 2, &[
        "paypal", "stripe", "coinbase", "binance", "kraken", "btcmarkets", "coinspot", "nowpayments", "wise", "revolut", "commbank", "netbank", "anz",
        "westpac", "nab", "ing", "up", "afterpay", "zip", "klarna", "xero", "myob", "zohobooks", "ledger", "bybit", "kucoin", "okx", "swyftx", "commsec",
        "stake", "americanexpress", "amex", "square", "banksa", "bankwest", "macquarie", "bendigobank",
    ]),
    ("Social", 3, &[
        "facebook", "instagram", "twitter", "x", "tiktok", "snapchat", "reddit", "linkedin", "pinterest", "telegram", "whatsapp", "signal", "twitch",
        "messenger", "threads", "bluesky", "mastodon", "tumblr", "kick", "buffer",
    ]),
    ("Work", 0, &[
        "github", "gitlab", "bitbucket", "slack", "notion", "jira", "atlassian", "trello", "asana", "figma", "canva", "zoho", "zoom", "cloudflare",
        "vercel", "netlify", "aws", "amazonwebservices", "azure", "digitalocean", "hetzner", "openai", "chatgpt", "claude", "anthropic", "grok", "brevo",
        "mailchimp", "hubspot", "shopify", "wordpress", "namecheap", "godaddy", "docker", "npm", "adobe", "convex", "clerk", "linear", "airtable",
        "teamviewer", "parsec", "rustdesk", "kaspersky",
    ]),
    ("Email", 6, &["google", "gmail", "microsoft", "outlook", "hotmail", "live", "yahoo", "proton", "protonmail", "icloud", "apple", "fastmail", "zohomail", "tutanota"]),
    ("Shopping", 4, &[
        "amazon", "ebay", "etsy", "aliexpress", "kmart", "bunnings", "target", "woolworths", "coles", "bigw", "jbhifi", "officeworks", "uber", "ubereats",
        "doordash", "menulog", "dominos", "kogan", "catch", "myer", "davidjones", "theiconic", "onepass", "temu", "shein", "costco", "ikea", "gumtree",
        "airbnb", "booking", "qantas", "jetstar", "virginaustralia",
    ]),
    ("Watching", 5, &[
        "netflix", "spotify", "youtube", "disney", "disneyplus", "stan", "binge", "kayo", "primevideo", "paramountplus", "paramount", "plex", "crunchyroll",
        "hbomax", "max", "appletv", "foxtel", "optussport", "audible", "soundcloud",
    ]),
];

/// Groups for the sites with a logo here. Anything else is left out rather than guessed at.
pub fn suggest(rows: &[Row], already: &[Group]) -> Vec<Group> {
    let mut out: Vec<Group> = KNOWN.iter().map(|(name, colour, _)| Group { name: (*name).into(), colour: *colour, ..Default::default() }).collect();
    for row in rows.iter().filter(|row| !already.iter().any(|g| g.has(row))) {
        if let Some(at) = KNOWN.iter().position(|(_, _, sites)| row.sites().iter().any(|site| sites.contains(&site.as_str()))) {
            out[at].set(row, true);
        }
    }
    out.retain(|g| !g.members.is_empty());
    // Each its own colour for as long as there are any left.
    for at in 0..out.len() {
        let used = |c: usize| already.iter().chain(&out[..at]).any(|g| g.colour % COLOURS.len() == c);
        let kept = |c: usize| out[at + 1..].iter().any(|g| g.colour == c);
        if used(out[at].colour)
            && let Some(free) = (0..COLOURS.len()).find(|&c| !used(c) && !kept(c))
        {
            out[at].colour = free;
        }
    }
    out
}
