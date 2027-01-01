//! Password managers that export JSON.

use super::{
    BANK, BINNED, Bag, CARD, DAMAGED, Entry, FILE, Found, ID, IDENTITY, OLDER, TOO_BIG, Trouble, UNKNOWN, codes, locks, path, table, unreadable,
    when,
};
use crate::otp;
use serde_json::Value;
use std::collections::HashMap;
use zeroize::{Zeroize, Zeroizing};

/// JSON that's wiped when it's done with.
pub struct Json(Value);

impl std::ops::Deref for Json {
    type Target = Value;
    fn deref(&self) -> &Value {
        &self.0
    }
}

impl Drop for Json {
    fn drop(&mut self) {
        fn wipe(value: &mut Value) {
            match value {
                Value::String(text) => text.zeroize(),
                Value::Array(list) => list.iter_mut().for_each(wipe),
                Value::Object(map) => map.values_mut().for_each(wipe),
                _ => {}
            }
        }
        wipe(&mut self.0);
    }
}

/// serde_json gives up on anything nested deeper than 128 levels, so walking the result is safe.
pub fn parse(text: &str) -> Result<Json, Trouble> {
    // Eight bytes of text can take 600 in memory. Ten thousand logins come nowhere near these.
    let count = |wanted: u8| text.bytes().filter(|b| *b == wanted).count();
    if count(b'{') > 1_000_000 || count(b',') + count(b'[') > 8_000_000 {
        return unreadable(TOO_BIG);
    }
    serde_json::from_str(text).map(Json).map_err(|_| Trouble::Unreadable(DAMAGED.into()))
}

pub fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

pub fn list(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

/// Some apps write numbers as text.
pub fn number(value: &Value) -> u64 {
    value.as_u64().or_else(|| value.as_str()?.trim().parse().ok()).or_else(|| value.as_f64().map(|n| n as u64)).unwrap_or(0)
}

/// Whatever is in there as one line of text.
fn flat(value: &Value) -> Zeroizing<String> {
    let join = |parts: Vec<Zeroizing<String>>| {
        let mut all = Zeroizing::new(String::new());
        for part in parts.iter().filter(|p| !p.trim().is_empty()) {
            if !all.is_empty() {
                all.push_str(", ");
            }
            all.push_str(part);
        }
        all
    };
    match value {
        Value::Null => Zeroizing::default(),
        Value::String(text) => Zeroizing::new(text.clone()),
        Value::Array(list) => join(list.iter().map(flat).collect()),
        Value::Object(map) => join(map.values().map(flat).collect()),
        other => Zeroizing::new(other.to_string()),
    }
}

pub fn read(source: &str, password: Option<&str>) -> Result<Found, Trouble> {
    let json = parse(source)?;
    let first = |name: &str| list(&json[name]).first().unwrap_or(&Value::Null);
    if let Value::Array(entries) = &*json {
        let is_code = |e: &Value| e["secret"].is_string() && e["algorithm"].is_string() && (e["type"].is_string() || e["kind"].is_string());
        if !entries.is_empty() && entries.iter().all(is_code) {
            return Ok(codes::plain_list(entries));
        }
    } else if json["encrypted"] == true && json["passwordProtected"] == true {
        return unlock_bitwarden(&json, password);
    } else if json["encrypted"] == true && (json.get("vaults").is_some() || json.get("userId").is_some()) {
        return super::read_text("", "-----BEGIN PGP MESSAGE", None);
    } else if json["encrypted"] == true {
        return unreadable(
            "Only the Bitwarden account that made that file can open it. In Bitwarden, export again as .json, or as .json (Encrypted) with Password protected chosen.",
        );
    } else if json["items"].is_array()
        && !json["encrypted"].is_boolean()
        && (first("items")["template_type"].is_string() || first("items")["category"].is_string())
    {
        return Ok(enpass(&json));
    } else if json["items"].is_array() && (json["encrypted"].is_boolean() || first("items")["type"].is_u64()) {
        return Ok(bitwarden(&json));
    } else if json["vaults"].is_object() {
        return Ok(proton_pass(&json));
    } else if first("accounts")["vaults"].is_array() {
        return Ok(one_password(&json));
    } else if first("accounts")["secret"].is_string() && first("accounts")["issuerName"].is_string() {
        return Ok(codes::last_pass(&json));
    } else if json["records"].is_array() {
        return Ok(keeper(&json));
    } else if json["header"].is_object() && json.get("db").is_some() {
        return codes::aegis(&json, password);
    } else if (json["salt"].is_string() && json["content"].is_string() && json["version"].is_u64())
        || first("entries")["content"]["uri"].is_string()
    {
        return codes::proton(&json, password);
    } else if json["shared_secret"].is_string() {
        return codes::steam(&json);
    } else if json["tokens"].is_array() && json["tokenOrder"].is_array() {
        return Ok(codes::free_otp(&json));
    } else if otp::is_backup(source) {
        return codes::backup(source, &json, password);
    }
    match table::from_json(&json) {
        Some(found) => Ok(found),
        None => unreadable(UNKNOWN),
    }
}

// ---------------------------------------------------------------- Bitwarden

fn unlock_bitwarden(json: &Value, password: Option<&str>) -> Result<Found, Trouble> {
    let password = password.ok_or(Trouble::NeedsPassword)?;
    let salt = text(&json["salt"]).as_bytes();
    let rounds = number(&json["kdfIterations"]);
    let key = if json["kdfType"] == 0 {
        locks::pbkdf2(password, salt, rounds)
    } else {
        use sha2::Digest;
        locks::argon2id(
            password,
            &sha2::Sha256::digest(salt),
            number(&json["kdfMemory"]).saturating_mul(1024),
            rounds,
            number(&json["kdfParallelism"]),
        )
    };
    let Some(key) = key else { return unreadable(locks::TOO_MUCH_WORK) };
    // "2.<iv>|<data>|<mac>", each in base64.
    let open = |sealed: &Value| {
        let parts: Vec<Vec<u8>> = text(sealed).strip_prefix("2.")?.split('|').map(otp::base64_decode).collect::<Option<_>>()?;
        let [iv, data, mac] = parts.as_slice() else { return None };
        Some(locks::open_cbc(&key, iv, data, mac))
    };
    let damaged = || Trouble::Unreadable(DAMAGED.into());
    open(&json["encKeyValidation_DO_NOT_EDIT"]).ok_or_else(damaged)?.ok_or(Trouble::WrongPassword)?;
    let plain = open(&json["data"]).ok_or_else(damaged)?.ok_or_else(damaged)?;
    let inner = parse(std::str::from_utf8(&plain).map_err(|_| damaged())?)?;
    if inner["items"].is_array() { Ok(bitwarden(&inner)) } else { Err(damaged()) }
}

fn bitwarden(json: &Value) -> Found {
    let mut bag = Bag::new("Bitwarden");
    let folders: HashMap<&str, String> = ["folders", "collections"]
        .iter()
        .flat_map(|name| list(&json[*name]))
        .map(|f| (text(&f["id"]), path(text(&f["name"]), '/')))
        .collect();
    for item in list(&json["items"]) {
        if !item["deletedDate"].is_null() {
            bag.keep(BINNED, 1);
            continue;
        }
        bag.keep(FILE, list(&item["attachments"]).len());
        match number(&item["type"]) {
            3 => {
                bag.keep(CARD, 1);
                continue;
            }
            4 => {
                bag.keep(IDENTITY, 1);
                continue;
            }
            6 => {
                bag.keep(BANK, 1);
                continue;
            }
            7 | 8 => {
                bag.keep(ID, 1);
                continue;
            }
            _ => {}
        }
        let login = &item["login"];
        let places = item["folderId"].as_str().into_iter().chain(list(&item["collectionIds"]).iter().map(text));
        let mut entry = Entry {
            title: text(&item["name"]).to_owned(),
            username: text(&login["username"]).to_owned(),
            password: Zeroizing::new(text(&login["password"]).to_owned()),
            notes: Zeroizing::new(text(&item["notes"]).to_owned()),
            changed: when(text(&item["revisionDate"])),
            ..Entry::default()
        };
        entry.places("Collections", places.filter_map(|id| folders.get(id).cloned()));
        entry.key(text(&login["totp"]));
        list(&login["uris"]).iter().for_each(|uri| entry.web(text(&uri["uri"])));
        for field in list(&item["fields"]) {
            entry.note(text(&field["name"]), &flat(&field["value"]));
        }
        for (name, label) in [("privateKey", "Private key"), ("publicKey", "Public key"), ("keyFingerprint", "Fingerprint")] {
            entry.note(label, text(&item["sshKey"][name]));
        }
        if !list(&login["fido2Credentials"]).is_empty() {
            bag.passkey(&entry.title, &entry.url);
        }
        bag.keep(OLDER, usize::from(!list(&item["passwordHistory"]).is_empty()));
        bag.add(entry);
    }
    bag.done()
}

// ---------------------------------------------------------------- 1Password

fn one_password(json: &Value) -> Found {
    let mut bag = Bag::new("1Password");
    let vaults: Vec<&Value> = list(&json["accounts"]).iter().flat_map(|account| list(&account["vaults"])).collect();
    for vault in &vaults {
        // Someone with a single vault doesn't think of it as a folder.
        let folder = if vaults.len() > 1 { path(text(&vault["attrs"]["name"]), '/') } else { String::new() };
        for item in list(&vault["items"]) {
            one_password_item(&mut bag, item.get("item").unwrap_or(item), &folder);
        }
    }
    bag.done()
}

fn one_password_item(bag: &mut Bag, item: &Value, folder: &str) {
    let (overview, details) = (&item["overview"], &item["details"]);
    if item["trashed"] == true || matches!(text(&item["state"]), "trashed" | "deleted") {
        return bag.keep(BINNED, 1);
    }
    let kept = match text(&item["categoryUuid"]) {
        "002" => Some(CARD),
        "004" => Some(IDENTITY),
        "101" => Some(BANK),
        // Driving and outdoor licences, passports, social security numbers.
        "103" | "104" | "106" | "108" => Some(ID),
        _ => None,
    };
    let fields =
        || list(&details["sections"]).iter().flat_map(|section| list(&section["fields"]).iter().map(move |field| (section, field)));
    let files = fields().filter(|(_, field)| field["value"]["file"].is_object()).count();
    bag.keep(FILE, files + usize::from(details["documentAttributes"].is_object()));
    if let Some(kept) = kept {
        return bag.keep(kept, 1);
    }
    let mut tags = list(&overview["tags"]).iter().map(text).filter(|tag| !tag.trim().is_empty());
    let mut entry = Entry {
        title: text(&overview["title"]).to_owned(),
        notes: Zeroizing::new(text(&details["notesPlain"]).to_owned()),
        folder: if folder.is_empty() { path(tags.next().unwrap_or_default(), '/') } else { folder.to_owned() },
        changed: number(&item["updatedAt"]),
        ..Entry::default()
    };
    entry.note("Tags", &tags.collect::<Vec<_>>().join(", "));
    entry.web(text(&overview["url"]));
    list(&overview["urls"]).iter().for_each(|url| entry.web(text(&url["url"])));
    for field in list(&details["loginFields"]) {
        let value = flat(&field["value"]);
        match text(&field["designation"]) {
            "username" if entry.username.is_empty() => entry.username = value.to_string(),
            "password" if entry.password.is_empty() => entry.password = value,
            // The rest of what was on the sign-in page: ticked boxes, hidden fields.
            _ if text(&field["fieldType"]) == "C" => {}
            _ => entry.note(text(&field["name"]), &value),
        }
    }
    // Where a password on its own is kept. A login can have one left from before it became a login.
    match text(&details["password"]) {
        password if entry.password.is_empty() => entry.password = Zeroizing::new(password.to_owned()),
        password if password == *entry.password => {}
        password => entry.note("Other password", password),
    }
    for (section, field) in fields() {
        let Some((kind, value)) = field["value"].as_object().and_then(|value| value.iter().next()) else { continue };
        let (id, plain) = (text(&field["id"]), flat(value));
        match kind.as_str() {
            "totp" => entry.key(&plain),
            // Links to other items mean nothing outside 1Password, and files are counted above.
            "reference" | "file" => {}
            _ if plain.is_empty() => {}
            // Servers, databases, routers and email accounts keep theirs here.
            "concealed" if entry.password.is_empty() && matches!(id, "password" | "pop_password" | "credential") => entry.password = plain,
            "string" if entry.username.is_empty() && matches!(id, "username" | "pop_username") => entry.username = plain.to_string(),
            _ => {
                let plain = match kind.as_str() {
                    "email" if value.is_object() => Zeroizing::new(text(&value["email_address"]).to_owned()),
                    "sshKey" => Zeroizing::new(text(&value["privateKey"]).to_owned()),
                    "date" => Zeroizing::new(day(value.as_i64().unwrap_or(0))),
                    _ => plain,
                };
                let name =
                    [text(&section["title"]), text(&field["title"])].iter().map(|t| t.trim()).filter(|t| !t.is_empty()).collect::<Vec<_>>();
                entry.note(&name.join(" "), &plain);
            }
        }
    }
    if ["passkey", "passkeys"].iter().any(|name| details.get(*name).is_some_and(|p| !p.is_null())) {
        bag.passkey(&entry.title, &entry.url);
    }
    bag.keep(OLDER, usize::from(!list(&details["passwordHistory"]).is_empty()));
    // A stored document has a name and nothing else. The file itself was counted already.
    if !(details["documentAttributes"].is_object() && entry.notes.trim().is_empty()) {
        bag.add(entry);
    }
}

/// Unix seconds as "2024-01-31". Before 1970 they're less than nothing.
fn day(seconds: i64) -> String {
    if seconds == 0 {
        return String::new();
    }
    // Counting from March 0000, so that leap days come last in their year.
    let days = seconds.div_euclid(86_400) + 719_468;
    let (era, day_of_era) = (days.div_euclid(146_097), days.rem_euclid(146_097));
    let year = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let rest = day_of_era - (365 * year + year / 4 - year / 100);
    let month = (5 * rest + 2) / 153;
    let (day, month) = (rest - (153 * month + 2) / 5 + 1, if month < 10 { month + 3 } else { month - 9 });
    format!("{:04}-{month:02}-{day:02}", era * 400 + year + i64::from(month <= 2))
}

// ---------------------------------------------------------------- Proton Pass

fn proton_pass(json: &Value) -> Found {
    let mut bag = Bag::new("Proton Pass");
    let vaults = json["vaults"].as_object();
    let several = vaults.is_some_and(|v| v.len() > 1);
    for vault in vaults.into_iter().flat_map(|v| v.values()) {
        let folders: HashMap<&str, (&str, &str)> =
            list(&vault["folders"]).iter().map(|f| (text(&f["folderId"]), (text(&f["parentFolderId"]), text(&f["name"])))).collect();
        for item in list(&vault["items"]) {
            let data = &item["data"];
            let (content, about) = (&data["content"], &data["metadata"]);
            if item["state"] == 2 {
                bag.keep(BINNED, 1);
                continue;
            }
            bag.keep(FILE, list(&item["files"]).len());
            match text(&data["type"]) {
                "creditCard" => {
                    bag.keep(CARD, 1);
                    continue;
                }
                "identity" => {
                    bag.keep(IDENTITY, 1);
                    continue;
                }
                _ => {}
            }
            let place = folder_path(&folders, text(&item["folderId"]));
            let mut entry = Entry {
                title: text(&about["name"]).to_owned(),
                password: Zeroizing::new(text(&content["password"]).to_owned()),
                notes: Zeroizing::new(text(&about["note"]).to_owned()),
                folder: if several { path(&format!("{}/{place}", text(&vault["name"])), '/') } else { place },
                changed: number(&item["modifyTime"]),
                ..Entry::default()
            };
            // Older versions had one box, called username.
            entry.username = [&content["itemUsername"], &content["username"]]
                .iter()
                .map(|v| text(v))
                .find(|v| !v.is_empty())
                .unwrap_or_default()
                .to_owned();
            entry.email(text(&content["itemEmail"]));
            entry.email(text(&item["aliasEmail"]));
            list(&content["urls"]).iter().for_each(|url| entry.web(text(url)));
            list(&content["autofillUrls"]).iter().for_each(|url| entry.web(text(&url["url"])));
            entry.key(text(&content["totpUri"]));
            for (name, label) in [("ssid", "Network"), ("privateKey", "Private key"), ("publicKey", "Public key")] {
                entry.note(label, text(&content[name]));
            }
            let sections = list(&content["sections"]).iter().flat_map(|section| list(&section["sectionFields"]));
            for field in list(&data["extraFields"]).iter().chain(sections) {
                match &field["data"] {
                    value if value["totpUri"].is_string() => entry.key(text(&value["totpUri"])),
                    value => entry.note(text(&field["fieldName"]), &flat(value)),
                }
            }
            if !list(&content["passkeys"]).is_empty() {
                bag.passkey(&entry.title, &entry.url);
            }
            bag.add(entry);
        }
    }
    bag.done()
}

/// "Clients/Nested" for a folder that knows its parent. A made-up file could go round in circles, so there's a limit.
fn folder_path<'a>(folders: &HashMap<&str, (&'a str, &'a str)>, mut id: &'a str) -> String {
    let mut names = Vec::new();
    while let Some((parent, name)) = folders.get(id).filter(|_| names.len() < 20) {
        names.push(*name);
        id = parent;
    }
    names.reverse();
    path(&names.join("/"), '/')
}

// ---------------------------------------------------------------- Enpass

fn enpass(json: &Value) -> Found {
    let mut bag = Bag::new("Enpass");
    let folders: HashMap<&str, (&str, &str)> =
        list(&json["folders"]).iter().map(|f| (text(&f["uuid"]), (text(&f["parent_uuid"]), text(&f["title"])))).collect();
    for item in list(&json["items"]) {
        if number(&item["trashed"]) == 1 || number(&item["deleted"]) == 1 {
            bag.keep(BINNED, 1);
            continue;
        }
        bag.keep(FILE, list(&item["attachments"]).len());
        let template = text(&item["template_type"]);
        let kept = match template.split('.').next().unwrap_or_default() {
            "creditcard" => Some(CARD),
            "identity" => Some(IDENTITY),
            "license" if !template.contains("software") => Some(ID),
            _ if template.starts_with("finance.bankaccount") => Some(BANK),
            _ if template.starts_with("travel.passport") => Some(ID),
            _ => None,
        };
        if let Some(kept) = kept {
            bag.keep(kept, 1);
            continue;
        }
        let mut entry = Entry {
            title: text(&item["title"]).to_owned(),
            notes: Zeroizing::new(text(&item["note"]).to_owned()),
            folder: list(&item["folders"]).first().map(|id| folder_path(&folders, text(id))).unwrap_or_default(),
            changed: number(&item["updated_at"]),
            ..Entry::default()
        };
        let fields = || list(&item["fields"]).iter().filter(|f| number(&f["deleted"]) != 1 && !text(&f["value"]).is_empty());
        // The username comes first whatever order they're in, or an email would take its place.
        if let Some(name) = fields().find(|f| f["type"] == "username") {
            entry.username = text(&name["value"]).to_owned();
        }
        let mut older = false;
        for field in fields() {
            let value = text(&field["value"]);
            match text(&field["type"]) {
                "username" if value == entry.username => {}
                "email" => entry.email(value),
                "password" if entry.password.is_empty() => {
                    entry.password = Zeroizing::new(value.to_owned());
                    older = !list(&field["history"]).is_empty();
                }
                "totp" => entry.key(value),
                "url" => entry.web(value),
                "section" => {}
                "passkey" => bag.passkey(&entry.title, &entry.url),
                _ => entry.note(text(&field["label"]), value),
            }
        }
        bag.keep(OLDER, usize::from(older));
        bag.add(entry);
    }
    bag.done()
}

// ---------------------------------------------------------------- Keeper

fn keeper(json: &Value) -> Found {
    let mut bag = Bag::new("Keeper");
    for record in list(&json["records"]) {
        let kept = match text(&record["$type"]) {
            "bankCard" => Some(CARD),
            "address" | "contact" => Some(IDENTITY),
            "bankAccount" if text(&record["password"]).is_empty() => Some(BANK),
            "ssnCard" | "passport" | "driverLicense" | "birthCertificate" => Some(ID),
            "file" | "photo" => Some(FILE),
            _ => None,
        };
        if let Some(kept) = kept {
            bag.keep(kept, 1);
            continue;
        }
        let place = list(&record["folders"]).first().unwrap_or(&Value::Null);
        let mut entry = Entry {
            title: text(&record["title"]).to_owned(),
            username: text(&record["login"]).to_owned(),
            password: Zeroizing::new(text(&record["password"]).to_owned()),
            notes: Zeroizing::new(text(&record["notes"]).to_owned()),
            folder: path(&format!("{}\\{}", text(&place["shared_folder"]), text(&place["folder"])), '\\'),
            changed: number(&record["last_modified"]),
            ..Entry::default()
        };
        entry.web(text(&record["login_url"]));
        for (name, value) in record["custom_fields"].as_object().into_iter().flatten() {
            // "$text:Security question:1" is a kind, a name and a count. Fields people add themselves are only a name.
            let (kind, label) = match name.strip_prefix('$') {
                Some(rest) => rest.split_once(':').unwrap_or((rest, "")),
                None => ("", name.as_str()),
            };
            let label = label.rsplit_once(':').filter(|(_, n)| n.bytes().all(|b| b.is_ascii_digit())).map_or(label, |(label, _)| label);
            // There can be several under one name.
            for value in value.as_array().map_or(std::slice::from_ref(value), Vec::as_slice) {
                match kind {
                    "oneTimeCode" => entry.key(text(value)),
                    _ if name == "TFC:Keeper" => entry.key(text(value)),
                    "url" => entry.web(text(value)),
                    "passkey" => bag.passkey(&entry.title, &entry.url),
                    "fileRef" | "cardRef" | "addressRef" => {}
                    _ => entry.note(if label.is_empty() { kind } else { label }, &flat(value)),
                }
            }
        }
        bag.add(entry);
    }
    bag.done()
}
