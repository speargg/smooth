//! Two-factor keys: one at a time as password managers keep them, and whole exports from code apps.

use super::{BINNED, Bag, CODE, DAMAGED, Entry, Found, Trouble, apps::*, locks, unreadable};
use crate::otp::{self, Account, Algorithm, BackupError, Kind};
use serde_json::Value;
use zeroize::Zeroizing;

/// A setup link, Steam's "steam://KEY", or just the key.
pub fn from_key(key: &str) -> Option<Account> {
    let key = key.trim();
    let lower = Zeroizing::new(key.to_ascii_lowercase());
    if lower.starts_with("otpauth://") {
        // Zoho leaves out the slash before the question mark.
        let whole = Zeroizing::new(if lower.starts_with("otpauth://totp?") { key.replacen('?', "/?", 1) } else { key.to_owned() });
        return otp::parse_uri(&whole).ok();
    }
    let (key, steam) = if lower.starts_with("steam://") { (&key[8..], true) } else { (key, false) };
    let mut code = Account::from_key("", "", key).ok()?;
    if steam {
        (code.digits, code.kind) = (5, Kind::Steam);
    }
    Some(code)
}

/// Is every line a setup link?
pub fn is_links(text: &str) -> bool {
    let lower = |line: &str| line.trim_start().get(..15).unwrap_or_default().to_ascii_lowercase();
    let mut lines = text.lines().filter(|l| !l.trim().is_empty()).peekable();
    lines.peek().is_some() && lines.all(|l| lower(l).starts_with("otpauth://") || lower(l).starts_with("otpauth-migrati"))
}

pub fn links(text: &str) -> Result<Found, Trouble> {
    let mut bag = Bag::new("a list of setup links");
    let mut parts = Vec::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        match otp::import_text(line) {
            Ok(mut import) => {
                take(&mut bag, &mut import);
                parts.append(&mut import.parts);
            }
            // One in Ente's bin says there was nothing there.
            Err(_) if line.contains("codeDisplay=") && line.contains("trashed") => bag.keep(BINNED, 1),
            Err(_) => bag.keep(CODE, 1),
        }
    }
    // Nothing is missing if the others are in the same file.
    let whole = |of: u32| (1..=of).take(parts.len() + 1).all(|part| parts.contains(&(part, of)));
    if let Some((part, of)) = parts.iter().find(|(_, of)| !whole(*of)) {
        bag.found.left.push(format!("This is part {part} of {of} from Google Authenticator. Bring the other parts too"));
    }
    Ok(bag.done())
}

fn take(bag: &mut Bag, import: &mut otp::Import) {
    bag.found.codes.append(&mut import.accounts);
    bag.keep(CODE, import.skipped.len());
}

/// 2FAS and Ente, which the app could already read.
pub fn backup(text: &str, json: &Value, password: Option<&str>) -> Result<Found, Trouble> {
    let ente = &json["kdfParams"];
    if (number(&ente["memLimit"]) / 1024).saturating_mul(number(&ente["opsLimit"])) > locks::MOST_WORK {
        return unreadable(locks::TOO_MUCH_WORK);
    }
    let mut import = otp::import_backup(text, password).map_err(|e| match e {
        BackupError::NeedsPassword => Trouble::NeedsPassword,
        BackupError::WrongPassword => Trouble::WrongPassword,
        BackupError::Unreadable => Trouble::Unreadable(DAMAGED.into()),
    })?;
    let mut bag = Bag::new(if ente.is_object() { "Ente Auth" } else { "2FAS" });
    take(&mut bag, &mut import);
    Ok(bag.done())
}

/// A code as most apps' JSON describes one, whatever they call the parts.
struct Parts<'a> {
    issuer: &'a str,
    name: &'a str,
    secret: String,
    kind: &'a str,
    algorithm: &'a str,
    digits: u64,
    period: u64,
    counter: u64,
}

impl Parts<'_> {
    fn code(self) -> Option<Account> {
        let kind = match self.kind.to_ascii_lowercase().as_str() {
            "totp" | "" => Kind::Time { period: if self.period == 0 { 30 } else { self.period } },
            "hotp" => Kind::Counter { next: self.counter },
            "steam" => Kind::Steam,
            _ => return None,
        };
        let algorithm = match self.algorithm.to_ascii_uppercase().replace('-', "").as_str() {
            "SHA1" | "" => Algorithm::Sha1,
            "SHA256" => Algorithm::Sha256,
            "SHA512" => Algorithm::Sha512,
            _ => return None,
        };
        let digits = if kind == Kind::Steam {
            5
        } else if self.digits == 0 {
            6
        } else {
            u32::try_from(self.digits).ok()?
        };
        let (issuer, name) = (self.issuer.trim().to_owned(), self.name.trim().to_owned());
        let code = Account { issuer, name, secret: otp::tidy_key(&self.secret), algorithm, digits, kind, pinned: false, icon: None };
        code.check().ok().map(|()| code)
    }

    /// Adds it, with whatever note the app had on it.
    fn into(self, bag: &mut Bag, note: &str) {
        match self.code() {
            Some(code) if note.trim().is_empty() => bag.found.codes.push(code),
            Some(code) => {
                let mut entry = Entry { title: code.issuer.clone(), username: code.name.clone(), ..Entry::default() };
                entry.note("", note);
                entry.codes.push(code);
                bag.add(entry);
            }
            None => bag.keep(CODE, 1),
        }
    }
}

/// A maFile, in which Steam Desktop Authenticator and others keep one account.
pub fn steam(json: &Value) -> Result<Found, Trouble> {
    let mut bag = Bag::new(super::MAFILE);
    match Account::typed("Steam", text(&json["account_name"]), text(&json["shared_secret"])) {
        Ok(code) => bag.found.codes.push(code),
        Err(_) => return unreadable(DAMAGED),
    }
    bag.found.left.push("Keep that file somewhere safe: it also has your Steam recovery code, and approves trades".into());
    Ok(bag.done())
}

pub fn aegis(json: &Value, password: Option<&str>) -> Result<Found, Trouble> {
    let damaged = || Trouble::Unreadable(DAMAGED.into());
    let Value::String(sealed) = &json["db"] else { return Ok(aegis_entries(&json["db"])) };
    let password = password.ok_or(Trouble::NeedsPassword)?;
    let sealed_with = |params: &Value, mut sealed: Vec<u8>| {
        sealed.extend(hex(text(&params["tag"]))?);
        Some((hex(text(&params["nonce"]))?, sealed))
    };
    let (nonce, sealed) = sealed_with(&json["header"]["params"], otp::base64_decode(sealed).ok_or_else(damaged)?).ok_or_else(damaged)?;
    // Each way of unlocking has a slot with its own copy of the key. Type 1 is a password, the rest live in the phone.
    let slots: Vec<&Value> = list(&json["header"]["slots"]).iter().filter(|slot| slot["type"] == 1).take(4).collect();
    if slots.is_empty() {
        return unreadable(
            "That Aegis file can only be opened by the phone it came from. In Aegis, export again and set a password for the file.",
        );
    }
    for slot in slots {
        let salt = hex(text(&slot["salt"])).ok_or_else(damaged)?;
        let Some(key) = locks::scrypt(password, &salt, number(&slot["n"]), number(&slot["r"]), number(&slot["p"])) else {
            return unreadable(locks::TOO_MUCH_WORK);
        };
        let (key_nonce, key_sealed) = sealed_with(&slot["key_params"], hex(text(&slot["key"])).ok_or_else(damaged)?).ok_or_else(damaged)?;
        if let Some(master) = locks::open(&*key, &key_nonce, &key_sealed, b"") {
            let plain = locks::open(&master, &nonce, &sealed, b"").ok_or_else(damaged)?;
            return Ok(aegis_entries(&*parse(std::str::from_utf8(&plain).map_err(|_| damaged())?)?));
        }
    }
    Err(Trouble::WrongPassword)
}

fn aegis_entries(db: &Value) -> Found {
    let mut bag = Bag::new("Aegis");
    for entry in list(&db["entries"]) {
        let info = &entry["info"];
        Parts {
            issuer: text(&entry["issuer"]),
            name: text(&entry["name"]),
            secret: text(&info["secret"]).to_owned(),
            kind: text(&entry["type"]),
            algorithm: text(&info["algo"]),
            digits: number(&info["digits"]),
            period: number(&info["period"]),
            counter: number(&info["counter"]),
        }
        .into(&mut bag, text(&entry["note"]));
    }
    bag.done()
}

pub fn proton(json: &Value, password: Option<&str>) -> Result<Found, Trouble> {
    if let Value::String(sealed) = &json["content"] {
        let password = password.ok_or(Trouble::NeedsPassword)?;
        let (sealed, salt) = (otp::base64_decode(sealed), otp::base64_decode(text(&json["salt"])));
        let (Some(sealed), Some(salt)) = (sealed.filter(|s| s.len() > 28), salt) else { return unreadable(DAMAGED) };
        let Some(key) = locks::argon2id(password, &salt, 19 * 1024, 2, 1) else { return unreadable(DAMAGED) };
        let plain = locks::open(&*key, &sealed[..12], &sealed[12..], b"proton.authenticator.export.v1").ok_or(Trouble::WrongPassword)?;
        let inner = parse(std::str::from_utf8(&plain).unwrap_or_default())?;
        return if inner["entries"].is_array() { proton(&inner, None) } else { unreadable(DAMAGED) };
    }
    let mut bag = Bag::new("Proton Authenticator");
    for entry in list(&json["entries"]) {
        let content = &entry["content"];
        let Some(mut code) = from_key(text(&content["uri"])) else {
            bag.keep(CODE, 1);
            continue;
        };
        if !text(&content["name"]).trim().is_empty() {
            code.name = text(&content["name"]).trim().to_owned();
        }
        if code.kind == Kind::Steam && code.issuer.is_empty() {
            code.issuer = "Steam".into();
        }
        let mut whole = Entry { title: code.issuer.clone(), username: code.name.clone(), codes: vec![code], ..Entry::default() };
        whole.note("", text(&entry["note"]));
        bag.add(whole);
    }
    Ok(bag.done())
}

/// andOTP and Raivo both write a bare list, with different names for things.
pub fn plain_list(entries: &[Value]) -> Found {
    let raivo = entries.iter().any(|e| e["kind"].is_string());
    let mut bag = Bag::new(if raivo { "Raivo" } else { "andOTP" });
    for entry in entries {
        let get = |name: &str| text(&entry[name]);
        let (mut issuer, mut name) = (get("issuer"), get(if raivo { "account" } else { "label" }));
        // Early versions of andOTP put both in the label.
        if !raivo && entry.get("issuer").is_none() {
            (issuer, name) = name.split_once(" - ").unwrap_or(("", name));
        }
        Parts {
            issuer,
            name,
            secret: get("secret").to_owned(),
            kind: get(if raivo { "kind" } else { "type" }),
            algorithm: get("algorithm"),
            digits: number(&entry["digits"]),
            period: number(&entry[if raivo { "timer" } else { "period" }]),
            counter: number(&entry["counter"]),
        }
        .into(&mut bag, "");
    }
    bag.done()
}

pub fn free_otp(json: &Value) -> Found {
    let mut bag = Bag::new("FreeOTP+");
    for token in list(&json["tokens"]) {
        // The key is a list of Java bytes, which run from -128 to 127.
        let bytes: Vec<u8> = list(&token["secret"]).iter().filter_map(|b| b.as_i64().map(|b| b as u8)).collect();
        let issuer = if text(&token["issuerAlt"]).is_empty() { &token["issuerExt"] } else { &token["issuerAlt"] };
        let name = if text(&token["labelAlt"]).is_empty() { &token["label"] } else { &token["labelAlt"] };
        let hotp = text(&token["type"]).eq_ignore_ascii_case("hotp");
        Parts {
            issuer: text(issuer),
            name: text(name),
            secret: otp::base32_encode(&bytes),
            kind: if !hotp && text(issuer) == "Steam" { "steam" } else { text(&token["type"]) },
            algorithm: text(&token["algo"]),
            digits: number(&token["digits"]),
            period: number(&token["period"]),
            // It saves the counter it last used, and adds one before the next code.
            counter: number(&token["counter"]).saturating_add(u64::from(hotp)),
        }
        .into(&mut bag, "");
    }
    bag.done()
}

pub fn last_pass(json: &Value) -> Found {
    let mut bag = Bag::new("LastPass Authenticator");
    for account in list(&json["accounts"]) {
        let get = |name: &str, first: &str| if text(&account[name]).is_empty() { text(&account[first]) } else { text(&account[name]) };
        Parts {
            issuer: get("issuerName", "originalIssuerName"),
            name: get("userName", "originalUserName"),
            secret: text(&account["secret"]).to_owned(),
            kind: "totp",
            algorithm: text(&account["algorithm"]),
            digits: number(&account["digits"]),
            period: number(&account["timeStep"]),
            counter: 0,
        }
        .into(&mut bag, "");
    }
    bag.done()
}

fn hex(text: &str) -> Option<Vec<u8>> {
    let digit = |b: u8| char::from(b).to_digit(16);
    text.as_bytes().chunks(2).map(|pair| Some((digit(pair[0])? << 4 | digit(*pair.get(1)?)?) as u8)).collect()
}
