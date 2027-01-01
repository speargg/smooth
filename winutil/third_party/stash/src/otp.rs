//! One-time codes (RFC 4226 / RFC 6238) and every format accounts arrive in.

use hmac::{Hmac, KeyInit, Mac};
use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, ZeroizeOnDrop};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Zeroize)]
pub enum Algorithm {
    Sha1,
    Sha256,
    Sha512,
}

impl Algorithm {
    fn name(self) -> &'static str {
        match self {
            Self::Sha1 => "SHA1",
            Self::Sha256 => "SHA256",
            Self::Sha512 => "SHA512",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Zeroize)]
pub enum Kind {
    /// Changes every `period` seconds.
    Time { period: u64 },
    /// Changes each time it is used.
    Counter { next: u64 },
    /// Steam's own five-character codes, every 30 seconds.
    Steam,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Zeroize, ZeroizeOnDrop)]
pub struct Account {
    pub issuer: String,
    pub name: String,
    /// Base32, upper case, no padding.
    pub secret: String,
    pub algorithm: Algorithm,
    pub digits: u32,
    pub kind: Kind,
    #[serde(default)]
    pub pinned: bool,
    /// Picked by hand. Without one, the logo goes by the name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

impl Account {
    /// The common case: a site name and the key it showed.
    pub fn from_key(issuer: &str, name: &str, key: &str) -> Result<Self, String> {
        let account = Self {
            issuer: issuer.trim().to_owned(),
            name: name.trim().to_owned(),
            secret: tidy_key(key),
            algorithm: Algorithm::Sha1,
            digits: 6,
            kind: Kind::Time { period: 30 },
            pinned: false, icon: None,
        };
        account.check()?;
        Ok(account)
    }

    /// What someone typed or pasted for a site. Steam's codes are its own, and its key is written another way.
    pub fn typed(issuer: &str, name: &str, key: &str) -> Result<Self, String> {
        let steam = is_steam(issuer);
        let link = starts_with_ignore_case(key.trim(), "steam://");
        let key = if link { &key.trim()["steam://".len()..] } else { key };
        let shared = shared_secret(key);
        let mut account = Self::from_key(issuer, name, shared.as_deref().map_or(key, |s| s)).map_err(|why| {
            if steam { "That isn't a Steam key. It's called shared_secret, and ends with an equals sign.".into() } else { why }
        })?;
        if steam || link || shared.is_some() {
            (account.digits, account.kind) = (5, Kind::Steam);
        }
        Ok(account)
    }

    pub fn check(&self) -> Result<(), String> {
        let bytes = base32_decode(&self.secret)
            .ok_or("That key has characters it shouldn't. Keys use only A–Z and 2–7.")?;
        if bytes.is_empty() {
            return Err("The key is empty.".into());
        }
        if self.kind != Kind::Steam && !(6..=8).contains(&self.digits) {
            return Err(format!("{}-digit codes aren't supported.", self.digits));
        }
        if matches!(self.kind, Kind::Time { period } if period == 0 || period > 86_400) {
            return Err("That code has an invalid refresh time.".into());
        }
        Ok(())
    }

    /// Something to recognise this account by that survives renaming and gives nothing away.
    pub fn id(&self) -> String {
        use sha2::Digest;
        let hash = sha2::Sha256::digest(format!("sixer account {}", self.secret));
        hash[..10].iter().map(|b| format!("{b:02x}")).collect()
    }

    /// What to call this account in the list.
    pub fn title(&self) -> &str {
        if !self.issuer.is_empty() {
            &self.issuer
        } else if !self.name.is_empty() {
            &self.name
        } else {
            "Unnamed"
        }
    }

    pub fn subtitle(&self) -> &str {
        if self.issuer.is_empty() { "" } else { &self.name }
    }

    pub fn code_at(&self, unix_seconds: u64) -> String {
        let moving = match self.kind {
            Kind::Time { period } => unix_seconds / period.max(1),
            Kind::Counter { next } => next,
            Kind::Steam => unix_seconds / 30,
        };
        let mut key = base32_decode(&self.secret).unwrap_or_default();
        let code = match self.kind {
            Kind::Steam => steam(&key, moving),
            _ => hotp(&key, moving, self.digits, self.algorithm),
        };
        key.zeroize();
        code
    }

    pub fn to_uri(&self) -> String {
        let label = if self.issuer.is_empty() {
            escape(&self.name)
        } else {
            format!("{}:{}", escape(&self.issuer), escape(&self.name))
        };
        let (kind, tail) = match self.kind {
            Kind::Time { period } => ("totp", format!("&period={period}")),
            Kind::Counter { next } => ("hotp", format!("&counter={next}")),
            Kind::Steam => ("steam", String::new()),
        };
        let issuer = if self.issuer.is_empty() {
            String::new()
        } else {
            format!("&issuer={}", escape(&self.issuer))
        };
        format!(
            "otpauth://{kind}/{label}?secret={}{issuer}&algorithm={}&digits={}{tail}",
            self.secret,
            self.algorithm.name(),
            self.digits
        )
    }
}

pub fn hotp(key: &[u8], counter: u64, digits: u32, algorithm: Algorithm) -> String {
    format!("{:0w$}", truncated(key, counter, algorithm) % 10u32.pow(digits), w = digits as usize)
}

fn steam(key: &[u8], counter: u64) -> String {
    const LETTERS: &[u8; 26] = b"23456789BCDFGHJKMNPQRTVWXY";
    let mut number = truncated(key, counter, Algorithm::Sha1) as usize;
    let mut code = String::new();
    for _ in 0..5 {
        code.push(LETTERS[number % 26] as char);
        number /= 26;
    }
    code
}

fn truncated(key: &[u8], counter: u64, algorithm: Algorithm) -> u32 {
    macro_rules! run {
        ($hash:ty) => {{
            let mut mac = <Hmac<$hash>>::new_from_slice(key).expect("HMAC takes any key length");
            mac.update(&counter.to_be_bytes());
            mac.finalize().into_bytes().to_vec()
        }};
    }
    let digest = match algorithm {
        Algorithm::Sha1 => run!(sha1::Sha1),
        Algorithm::Sha256 => run!(sha2::Sha256),
        Algorithm::Sha512 => run!(sha2::Sha512),
    };
    let at = (digest[digest.len() - 1] & 0x0f) as usize;
    u32::from_be_bytes(digest[at..at + 4].try_into().unwrap()) & 0x7fff_ffff
}

// ---------------------------------------------------------------- importing

/// What a scanned or pasted piece of text turned out to hold.
#[derive(Debug, Default)]
pub struct Import {
    pub accounts: Vec<Account>,
    /// Google Authenticator splits big exports: which ones these are, as (this one, how many), counted from 1.
    pub parts: Vec<(u32, u32)>,
    /// Entries that were recognised but can't be used, with the reason.
    pub skipped: Vec<String>,
}

/// Reads one link, or many links on separate lines.
pub fn import_text(text: &str) -> Result<Import, String> {
    let mut all = Import::default();
    let mut found = false;
    for line in text.lines().map(str::trim) {
        if starts_with_ignore_case(line, "otpauth-migration://") {
            found = true;
            let mut one = import_google(line)?;
            all.accounts.append(&mut one.accounts);
            all.skipped.append(&mut one.skipped);
            all.parts.append(&mut one.parts);
        } else if starts_with_ignore_case(line, "otpauth://") {
            found = true;
            if in_ente_bin(line) {
                continue;
            }
            match parse_uri(line) {
                Ok(account) => all.accounts.push(account),
                Err(why) => all.skipped.push(why),
            }
        }
    }
    if !found {
        return Err("That isn't a two-factor setup code.".into());
    }
    if all.accounts.is_empty() {
        return Err(all.skipped.pop().unwrap_or_else(|| "There were no accounts in that.".into()));
    }
    Ok(all)
}

/// Ente Auth's exports include codes that were moved to its bin, marked as such.
fn in_ente_bin(uri: &str) -> bool {
    let Some(json) = uri.split(['?', '&']).find_map(|pair| pair.strip_prefix("codeDisplay=")) else { return false };
    serde_json::from_str::<serde_json::Value>(&unescape(json, true)).is_ok_and(|v| v["trashed"] == true)
}

fn starts_with_ignore_case(text: &str, prefix: &str) -> bool {
    text.get(..prefix.len()).is_some_and(|start| start.eq_ignore_ascii_case(prefix))
}

pub fn parse_uri(uri: &str) -> Result<Account, String> {
    let rest = uri.get("otpauth://".len()..).ok_or("That isn't a setup link.")?;
    let (kind, rest) = rest.split_once('/').ok_or("That setup link is incomplete.")?;
    let (label, query) = rest.split_once('?').ok_or("That setup link has no key in it.")?;
    let label = unescape(label, false);

    let (mut issuer, name) = match label.split_once(':') {
        Some((issuer, name)) => (issuer.trim().to_owned(), name.trim().to_owned()),
        None => (String::new(), label.trim().to_owned()),
    };
    let mut secret = String::new();
    let (mut algorithm, mut digits, mut period, mut counter, mut steam) = (Algorithm::Sha1, None, 30, None, false);
    for (key, value) in query.split('&').filter_map(|pair| pair.split_once('=')) {
        let value = unescape(value, true);
        let bad = |what| format!("That setup link has an invalid {what}.");
        match key.to_ascii_lowercase().as_str() {
            "secret" => secret = tidy_key(&value),
            "issuer" if !value.trim().is_empty() => issuer = value.trim().to_owned(),
            "algorithm" => {
                algorithm = match value.to_ascii_uppercase().replace('-', "").as_str() {
                    "SHA1" | "HMACSHA1" => Algorithm::Sha1,
                    "SHA256" | "HMACSHA256" => Algorithm::Sha256,
                    "SHA512" | "HMACSHA512" => Algorithm::Sha512,
                    other => return Err(format!("{other} codes aren't supported.")),
                }
            }
            "digits" => digits = Some(value.parse().map_err(|_| bad("length"))?),
            "period" => period = value.parse().map_err(|_| bad("refresh time"))?,
            "counter" => counter = Some(value.parse().map_err(|_| bad("counter"))?),
            // How KeePassXC marks Steam: an ordinary link with five digits and this.
            "encoder" => steam = value.eq_ignore_ascii_case("steam"),
            _ => {}
        }
    }
    let kind = match kind.to_ascii_lowercase().as_str() {
        "steam" => Kind::Steam,
        // Steam's own link doesn't say that its codes are different.
        "totp" if steam || (is_steam(&issuer) && digits.is_none_or(|n| n == 5)) => Kind::Steam,
        "totp" => Kind::Time { period },
        "hotp" => Kind::Counter { next: counter.ok_or("That setup link has no counter in it.")? },
        other => return Err(format!("“{other}” codes aren't supported.")),
    };
    // A site's name can have a colon of its own: "192.168.1.1:5001".
    let name = label.strip_prefix(issuer.as_str()).and_then(|rest| rest.strip_prefix(':')).map_or(name, |rest| rest.trim().to_owned());
    let account = Account { issuer, name, secret, algorithm, digits: if kind == Kind::Steam { 5 } else { digits.unwrap_or(6) }, kind, pinned: false, icon: None };
    account.check()?;
    Ok(account)
}

/// Google Authenticator's "Transfer accounts" QR: base64 around a small protobuf message.
fn import_google(uri: &str) -> Result<Import, String> {
    const BROKEN: &str = "That Google Authenticator export couldn't be read.";
    let data = uri
        .split_once('?')
        .and_then(|(_, query)| query.split('&').find_map(|pair| pair.strip_prefix("data=")))
        .ok_or(BROKEN)?;
    // '+' is a base64 character here, not a space.
    let bytes = base64_decode(&unescape(data, false)).ok_or(BROKEN)?;

    let mut out = Import::default();
    let (mut size, mut index) = (1, 0);
    for field in Fields(&bytes) {
        match field.ok_or(BROKEN)? {
            (1, Value::Bytes(entry)) => match google_entry(entry).ok_or(BROKEN)? {
                Ok(account) => out.accounts.push(account),
                Err(why) => out.skipped.push(why),
            },
            (3, Value::Number(n)) => size = n as u32,
            (4, Value::Number(n)) => index = n as u32,
            _ => {}
        }
    }
    if size > 1 {
        out.parts.push((index.saturating_add(1), size));
    }
    Ok(out)
}

fn google_entry(bytes: &[u8]) -> Option<Result<Account, String>> {
    let (mut secret, mut name, mut issuer) = (String::new(), String::new(), String::new());
    let (mut algorithm, mut digits, mut kind, mut counter) = (1, 1, 2, 0);
    for field in Fields(bytes) {
        match field? {
            (1, Value::Bytes(b)) => secret = base32_encode(b),
            (2, Value::Bytes(b)) => name = String::from_utf8_lossy(b).trim().to_owned(),
            (3, Value::Bytes(b)) => issuer = String::from_utf8_lossy(b).trim().to_owned(),
            (4, Value::Number(n)) => algorithm = n,
            (5, Value::Number(n)) => digits = n,
            (6, Value::Number(n)) => kind = n,
            (7, Value::Number(n)) => counter = n,
            _ => {}
        }
    }
    // The name often repeats the issuer: "GitHub:sam".
    if let Some((before, after)) = name.clone().split_once(':')
        && (issuer.is_empty() || issuer.eq_ignore_ascii_case(before.trim()))
    {
        issuer = before.trim().to_owned();
        name = after.trim().to_owned();
    }
    let algorithm = match algorithm {
        0 | 1 => Algorithm::Sha1,
        2 => Algorithm::Sha256,
        3 => Algorithm::Sha512,
        _ => return Some(Err(format!("{issuer} {name} uses a code type that isn't supported."))),
    };
    let account = Account {
        issuer,
        name,
        secret,
        algorithm,
        digits: if digits == 2 { 8 } else { 6 },
        kind: if kind == 1 { Kind::Counter { next: counter } } else { Kind::Time { period: 30 } },
        pinned: false, icon: None,
    };
    Some(account.check().map(|()| account))
}

enum Value<'a> {
    Number(u64),
    Bytes(&'a [u8]),
}

/// Walks the fields of a protobuf message. Yields `None` once if the bytes are malformed.
struct Fields<'a>(&'a [u8]);

impl<'a> Fields<'a> {
    fn varint(&mut self) -> Option<u64> {
        let mut value = 0u64;
        for shift in (0..64).step_by(7) {
            let (&byte, rest) = self.0.split_first()?;
            self.0 = rest;
            value |= u64::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return Some(value);
            }
        }
        None
    }

    fn field(&mut self) -> Option<(u64, Value<'a>)> {
        let tag = self.varint()?;
        let value = match tag & 7 {
            0 => Value::Number(self.varint()?),
            2 => {
                let len = usize::try_from(self.varint()?).ok()?;
                let bytes = self.0.get(..len)?;
                self.0 = &self.0[len..];
                Value::Bytes(bytes)
            }
            _ => return None,
        };
        Some((tag >> 3, value))
    }
}

impl<'a> Iterator for Fields<'a> {
    type Item = Option<(u64, Value<'a>)>;
    fn next(&mut self) -> Option<Self::Item> {
        if self.0.is_empty() {
            return None;
        }
        let field = self.field();
        if field.is_none() {
            self.0 = &[];
        }
        Some(field)
    }
}

// ---------------------------------------------------------------- 2FAS backups

#[derive(Debug, PartialEq)]
pub enum BackupError {
    NeedsPassword,
    WrongPassword,
    Unreadable,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Backup {
    #[serde(default)]
    services: Vec<Service>,
    services_encrypted: Option<String>,
}

#[derive(Deserialize)]
struct Service {
    #[serde(default)]
    name: String,
    secret: String,
    #[serde(default)]
    otp: ServiceOtp,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct ServiceOtp {
    account: Option<String>,
    label: Option<String>,
    issuer: Option<String>,
    digits: Option<u32>,
    period: Option<u64>,
    algorithm: Option<String>,
    token_type: Option<String>,
    counter: Option<u64>,
}

/// Is this a backup from an app that may have locked it with a password?
pub fn is_backup(text: &str) -> bool {
    is_2fas(text) || crate::ente::is_export(text)
}

pub fn import_backup(text: &str, password: Option<&str>) -> Result<Import, BackupError> {
    if is_2fas(text) { import_2fas(text, password) } else { crate::ente::import(text, password) }
}

/// Is this a backup file from the 2FAS phone app?
pub fn is_2fas(text: &str) -> bool {
    text.trim_start().starts_with('{') && text.contains("\"services") && serde_json::from_str::<Backup>(text).is_ok()
}

/// Reads a 2FAS backup. A protected one is AES-256-GCM under a PBKDF2 key, stored as data:salt:iv.
pub fn import_2fas(text: &str, password: Option<&str>) -> Result<Import, BackupError> {
    let backup: Backup = serde_json::from_str(text).map_err(|_| BackupError::Unreadable)?;
    let services = match backup.services_encrypted.filter(|s| !s.is_empty()) {
        None => backup.services,
        Some(sealed) => {
            use aes_gcm::{Aes256Gcm, Nonce, aead::Aead};
            let password = password.ok_or(BackupError::NeedsPassword)?;
            let parts: Vec<Vec<u8>> = sealed.split(':').map(base64_decode).collect::<Option<_>>().ok_or(BackupError::Unreadable)?;
            let [data, salt, iv] = parts.as_slice() else { return Err(BackupError::Unreadable) };
            let iv = <[u8; 12]>::try_from(iv.as_slice()).map_err(|_| BackupError::Unreadable)?;
            let mut key = zeroize::Zeroizing::new([0u8; 32]);
            pbkdf2::pbkdf2_hmac::<sha2::Sha256>(password.as_bytes(), salt, 10_000, &mut *key);
            let plain = Aes256Gcm::new((&*key).into())
                .decrypt(&Nonce::from(iv), data.as_slice())
                .map_err(|_| BackupError::WrongPassword)?;
            let plain = zeroize::Zeroizing::new(plain);
            serde_json::from_slice(&plain).map_err(|_| BackupError::Unreadable)?
        }
    };
    let mut out = Import::default();
    for service in services {
        let title = if service.name.trim().is_empty() { service.otp.issuer.clone().unwrap_or_default() } else { service.name.clone() };
        match service_account(service, &title) {
            Ok(account) => out.accounts.push(account),
            Err(why) => out.skipped.push(format!("{title}: {why}")),
        }
    }
    Ok(out)
}

fn service_account(service: Service, title: &str) -> Result<Account, String> {
    let otp = service.otp;
    let kind = match otp.token_type.as_deref().unwrap_or("TOTP") {
        "TOTP" => Kind::Time { period: otp.period.unwrap_or(30) },
        "HOTP" => Kind::Counter { next: otp.counter.unwrap_or(0) },
        "STEAM" => Kind::Steam,
        other => return Err(format!("{other} codes aren't supported.")),
    };
    let algorithm = match otp.algorithm.as_deref().unwrap_or("SHA1") {
        "SHA1" => Algorithm::Sha1,
        "SHA256" => Algorithm::Sha256,
        "SHA512" => Algorithm::Sha512,
        other => return Err(format!("{other} codes aren't supported.")),
    };
    let account = Account {
        issuer: title.trim().to_owned(),
        name: otp.account.filter(|a| !a.trim().is_empty()).or(otp.label).unwrap_or_default().trim().to_owned(),
        secret: tidy_key(&service.secret),
        algorithm,
        digits: if kind == Kind::Steam { 5 } else { otp.digits.unwrap_or(6) },
        kind,
        pinned: false, icon: None,
    };
    account.check().map(|()| account)
}

// ---------------------------------------------------------------- encodings

/// "Steam" and "Steam (main)", but not "SteamDB", which has ordinary codes.
pub fn is_steam(site: &str) -> bool {
    let site = site.trim();
    starts_with_ignore_case(site, "steam") && !site[5..].starts_with(char::is_alphanumeric)
}

/// Steam's `shared_secret` as an ordinary key: always 20 bytes, in base64. Nothing else that's pasted here looks like that.
pub fn shared_secret(text: &str) -> Option<zeroize::Zeroizing<String>> {
    let text = text.trim().trim_matches('"');
    let bytes = zeroize::Zeroizing::new((text.len() == 28 && text.ends_with('=')).then(|| base64_decode(text))??);
    (bytes.len() == 20).then(|| base32_encode(&bytes).into())
}

/// Sites print keys in groups, in lower case, with dashes. None of that matters.
pub fn tidy_key(key: &str) -> String {
    key.chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '-' | '='))
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

const BASE32: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

pub fn base32_decode(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() * 5 / 8);
    let (mut buffer, mut bits) = (0u32, 0);
    for byte in text.bytes() {
        let value = BASE32.iter().position(|&b| b == byte)? as u32;
        buffer = (buffer << 5 | value) & 0xfff;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
        }
    }
    Some(out)
}

pub fn base32_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 8 / 5 + 1);
    let (mut buffer, mut bits) = (0u32, 0);
    for &byte in bytes {
        buffer = (buffer << 8 | u32::from(byte)) & 0xfff;
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(BASE32[(buffer >> bits & 31) as usize] as char);
        }
    }
    if bits > 0 {
        out.push(BASE32[(buffer << (5 - bits) & 31) as usize] as char);
    }
    out
}

pub fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let (mut buffer, mut bits) = (0u32, 0);
    for byte in text.bytes().filter(|b| *b != b'=' && !b.is_ascii_whitespace()) {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        };
        buffer = (buffer << 6 | u32::from(value)) & 0x3fff;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
        }
    }
    Some(out)
}

fn unescape(text: &str, plus_is_space: bool) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |at: usize| bytes.get(at).and_then(|b| (*b as char).to_digit(16));
        match (bytes[i], hex(i + 1), hex(i + 2)) {
            (b'%', Some(high), Some(low)) => {
                out.push((high << 4 | low) as u8);
                i += 3;
                continue;
            }
            (b'+', ..) if plus_is_space => out.push(b' '),
            (byte, ..) => out.push(byte),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn escape(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~@".contains(&byte) {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}
