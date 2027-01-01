//! Reads a KeePass file. Nothing in this app ever writes to one.

use crate::otp::{self, Account, Algorithm, Kind};
use ::keepass::{
    Database, DatabaseKey,
    db::{DatabaseOpenError, GroupRef},
};
use zeroize::Zeroizing;

pub struct Login {
    /// Stays the same when the entry is renamed or changed.
    pub id: String,
    pub title: String,
    pub username: String,
    pub password: Zeroizing<String>,
    pub url: String,
    /// KeePass and KeePassXC can keep the two-factor key in the entry itself.
    pub code: Option<Account>,
}

#[derive(Debug, PartialEq)]
pub enum OpenError {
    WrongKey,
    Other(String),
}

impl std::fmt::Display for OpenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::WrongKey => f.write_str("KeePass didn't accept that password."),
            Self::Other(why) => write!(f, "The KeePass file couldn't be read: {why}."),
        }
    }
}

pub fn open(file: &[u8], password: &str, key_file: Option<&[u8]>) -> Result<Vec<Login>, OpenError> {
    let database = unlock(file, password, key_file)?;
    let mut logins = Vec::new();
    collect(&database, database.root(), &mut logins);
    Ok(logins)
}

pub fn unlock(file: &[u8], password: &str, key_file: Option<&[u8]>) -> Result<Database, OpenError> {
    let mut key = DatabaseKey::new();
    if !password.is_empty() || key_file.is_none() {
        key = key.with_password(password);
    }
    if let Some(mut bytes) = key_file {
        key = key.with_keyfile(&mut bytes).map_err(|e| OpenError::Other(format!("key file: {e}")))?;
    }
    Database::open(&mut &*file, key).map_err(|e| match e {
        DatabaseOpenError::Key(_) => OpenError::WrongKey,
        // Before version 4 there's no check on the key itself, and a wrong one shows up as nonsense inside.
        DatabaseOpenError::Cryptography(_) if file.get(10).is_some_and(|version| *version < 4) => OpenError::WrongKey,
        other => OpenError::Other(other.to_string()),
    })
}

fn collect(database: &Database, group: GroupRef<'_>, out: &mut Vec<Login>) {
    if database.meta.recyclebin_uuid == Some(group.id().uuid()) {
        return;
    }
    for entry in group.entries() {
        let field = |key| resolve(database, entry.get(key).unwrap_or_default());
        let (title, username) = (field("Title").trim().to_owned(), field("UserName").trim().to_owned());
        let password = Zeroizing::new(field("Password"));
        let code = code_of(|key| entry.get(key), &title, &username);
        if !password.is_empty() || code.is_some() {
            out.push(Login { id: entry.id().uuid().to_string(), title, username, password, url: field("URL").trim().to_owned(), code });
        }
    }
    for child in group.groups() {
        collect(database, child, out);
    }
}

/// KeePass lets a field point at another entry: {REF:P@I:46C9B1FFBD4ABC4BBB260C6190BAD20C}
fn resolve(database: &Database, text: &str) -> String {
    let target = || {
        let inner = text.strip_prefix("{REF:")?.strip_suffix('}')?;
        let (field, id) = inner.split_once("@I:")?;
        let key = match field {
            "T" => "Title",
            "U" => "UserName",
            "P" => "Password",
            "A" => "URL",
            _ => return None,
        };
        let entry = database.iter_all_entries().find(|e| e.id().uuid().simple().to_string().eq_ignore_ascii_case(id))?;
        entry.get(key).map(str::to_owned)
    };
    target().unwrap_or_else(|| text.to_owned())
}

/// Is this one of the fields the two-factor key is kept in?
pub fn is_code_field(key: &str) -> bool {
    matches!(key, "otp" | "TOTP Seed" | "TOTP Settings") || key.starts_with("TimeOtp-") || key.starts_with("HmacOtp-")
}

pub fn code_of<'a>(field: impl Fn(&str) -> Option<&'a str>, title: &str, username: &str) -> Option<Account> {
    let mut account = Account {
        issuer: title.to_owned(),
        name: username.to_owned(),
        secret: String::new(),
        algorithm: Algorithm::Sha1,
        digits: 6,
        kind: Kind::Time { period: 30 },
        pinned: false, icon: None,
    };
    let get = |key: &str| field(key).map(str::trim).filter(|v| !v.is_empty());

    if let Some(link) = get("otp").filter(|v| v.to_ascii_lowercase().starts_with("otpauth://")) {
        // KeePassXC.
        let parsed = otp::parse_uri(link).ok()?;
        account.secret = parsed.secret.clone();
        (account.algorithm, account.digits, account.kind) = (parsed.algorithm, parsed.digits, parsed.kind);
    } else if let Some(settings) = get("otp").filter(|v| v.contains("key=")) {
        // The KeeOtp plugin: "key=ABC&step=60&size=8".
        for (key, value) in settings.split('&').filter_map(|pair| pair.split_once('=')) {
            match key {
                "key" => account.secret = otp::tidy_key(&value.replace("%3d", "").replace("%3D", "")),
                "size" => account.digits = value.parse().ok()?,
                "step" => account.kind = Kind::Time { period: value.parse().ok()? },
                "otpHashMode" => account.algorithm = algorithm(value)?,
                "type" if !value.eq_ignore_ascii_case("totp") => return None,
                // Read as Base32 anyway, a key in hex can come out as another key altogether.
                "encoding" if !value.eq_ignore_ascii_case("base32") => return None,
                _ => {}
            }
        }
    } else if let Some(seed) = get("TOTP Seed") {
        // Older KeePassXC and the KeeTrayTOTP plugin: "30;6", or "30;S" for Steam.
        account.secret = otp::tidy_key(seed);
        if let Some((period, digits)) = get("TOTP Settings").and_then(|s| s.split_once(';')) {
            let period = period.parse().ok()?;
            let digits = digits.split(';').next().unwrap_or_default();
            (account.digits, account.kind) =
                if digits == "S" { (5, Kind::Steam) } else { (digits.parse().ok()?, Kind::Time { period }) };
        }
    } else if let Some(key) = secret(&get, "TimeOtp") {
        // KeePass 2 itself.
        account.secret = key?;
        if let Some(digits) = get("TimeOtp-Length") {
            account.digits = digits.parse().ok()?;
        }
        if let Some(period) = get("TimeOtp-Period") {
            account.kind = Kind::Time { period: period.parse().ok()? };
        }
        if let Some(name) = get("TimeOtp-Algorithm") {
            account.algorithm = algorithm(name)?;
        }
    } else {
        account.secret = secret(&get, "HmacOtp")??;
        account.kind = Kind::Counter { next: get("HmacOtp-Counter").unwrap_or("0").parse().ok()? };
    }
    account.check().ok().map(|()| account)
}

/// KeePass 2 can keep a key in any of four spellings, and looks for them in this order. The inner `None` is one that makes no sense.
fn secret<'a>(get: impl Fn(&str) -> Option<&'a str>, kind: &str) -> Option<Option<String>> {
    if let Some(key) = get(&format!("{kind}-Secret")) {
        Some(Some(otp::base32_encode(key.as_bytes())))
    } else if let Some(key) = get(&format!("{kind}-Secret-Hex")) {
        let hex: Vec<u8> = key.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
        let bytes: Option<Vec<u8>> = hex.chunks(2).map(|pair| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()).collect();
        Some(bytes.map(|b| otp::base32_encode(&b)))
    } else if let Some(key) = get(&format!("{kind}-Secret-Base32")) {
        Some(Some(otp::tidy_key(key)))
    } else {
        Some(otp::base64_decode(get(&format!("{kind}-Secret-Base64"))?).map(|b| otp::base32_encode(&b)))
    }
}

fn algorithm(name: &str) -> Option<Algorithm> {
    match name.to_ascii_uppercase().replace("HMAC", "").replace('-', "").as_str() {
        "SHA1" => Some(Algorithm::Sha1),
        "SHA256" => Some(Algorithm::Sha256),
        "SHA512" => Some(Algorithm::Sha512),
        _ => None,
    }
}
