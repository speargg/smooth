//! CSV and its relatives. Which app wrote one is told from its headings; for the rest, headings anyone might use are understood.

use super::{
    BANK, BINNED, Bag, CARD, DAMAGED, Entry, Found, ID, IDENTITY, Kept, SCRAMBLED, TOO_BIG, Trouble, looks_like_address, looks_like_email, path,
    short, site, unreadable, when,
};
use serde_json::Value;
use zeroize::Zeroizing;

type Row = Vec<Zeroizing<String>>;

/// Every cell costs memory of its own, however empty it is.
const MOST_CELLS: usize = 4_000_000;
/// No table is this wide. Every cell of the first line is held against every heading there is.
const WIDEST: usize = 20_000;

struct Rows<'a> {
    text: &'a str,
    separator: u8,
    /// KeePass writes \" and \\ inside quotes. Everyone else doubles the quote and leaves backslashes alone.
    backslashes: bool,
}

/// The file ended inside quotes, so there's no telling where that cell was meant to stop. Or a line doesn't stop at all.
struct CutShort;

impl Iterator for Rows<'_> {
    type Item = Result<Row, CutShort>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.text.is_empty() {
            return None;
        }
        let mut row = Row::new();
        loop {
            let (cell, more) = match self.quoted() {
                Some(Ok(cell)) => cell,
                Some(Err(e)) => {
                    self.text = "";
                    return Some(Err(e));
                }
                None => {
                    let end = self.text.bytes().position(|b| b == self.separator || b == b'\n' || b == b'\r').unwrap_or(self.text.len());
                    (Zeroizing::new(self.text[..end].to_owned()), self.end_cell(end))
                }
            };
            row.push(cell);
            if row.len() > WIDEST {
                self.text = "";
                return Some(Err(CutShort));
            }
            if !more {
                return Some(Ok(row));
            }
        }
    }
}

impl Rows<'_> {
    /// Moves past the cell that ends at `end` and says whether the row goes on.
    fn end_cell(&mut self, end: usize) -> bool {
        let rest = &self.text[end..];
        let more = rest.as_bytes().first() == Some(&self.separator);
        let skip = if rest.starts_with("\r\n") { 2 } else { usize::from(!rest.is_empty()) };
        self.text = &rest[skip..];
        // A row that ends in a separator right at the end of the file still has that last, empty cell.
        more
    }

    fn quoted(&mut self) -> Option<Result<(Zeroizing<String>, bool), CutShort>> {
        // A space before the quote is only ever someone's tidy typing: apps put quotes around cells with quotes in them.
        let start = self.text.find(|c| c != ' ').filter(|at| self.text[*at..].starts_with('"'))?;
        let bytes = self.text.as_bytes();
        let mut cell = Zeroizing::new(String::new());
        let (mut from, mut at) = (start + 1, start + 1);
        loop {
            match bytes.get(at) {
                None => return Some(Err(CutShort)),
                Some(b'\\') if self.backslashes && at + 1 < bytes.len() => {
                    cell.push_str(&self.text[from..at]);
                    from = at + 1;
                    at += 2;
                    // The next character may be more than one byte.
                    while !self.text.is_char_boundary(at) {
                        at += 1;
                    }
                }
                Some(b'"') if !self.backslashes && bytes.get(at + 1) == Some(&b'"') => {
                    cell.push_str(&self.text[from..=at]);
                    at += 2;
                    from = at;
                }
                Some(b'"') => {
                    let after = at + 1 + bytes[at + 1..].iter().take_while(|b| **b == b' ').count();
                    if matches!(bytes.get(after), None | Some(b'\n' | b'\r')) || bytes.get(after) == Some(&self.separator) {
                        cell.push_str(&self.text[from..at]);
                        return Some(Ok((cell, self.end_cell(after))));
                    }
                    // A quote nobody doubled. LastPass has been known to.
                    at += 1;
                }
                Some(_) => at += 1,
            }
        }
    }
}

fn all_rows(text: &str, separator: u8, backslashes: bool) -> Result<Vec<Row>, Trouble> {
    let mut rows = Vec::new();
    let mut cells = 0;
    for row in (Rows { text, separator, backslashes }) {
        let Ok(row) = row else { return unreadable(DAMAGED) };
        cells += row.len();
        if cells > MOST_CELLS {
            return unreadable(TOO_BIG);
        }
        if row.iter().any(|cell| !cell.trim().is_empty()) {
            rows.push(row);
        }
    }
    Ok(rows)
}

// ---------------------------------------------------------------- headings

#[derive(Clone, Copy, PartialEq)]
enum Column {
    Title,
    Username,
    Email,
    Password,
    Url,
    Notes,
    Folder,
    Key,
    Changed,
    Kind,
    /// Nothing anyone would miss: ids, icons, whether it's a favourite.
    Unneeded,
    /// Goes in the notes under its own heading.
    Other,
}

/// In order of who gets first pick, and within each from the clearest name to the vaguest.
/// Compared without spaces, punctuation or capitals.
const HEADINGS: [(Column, &[&str]); 10] = [
    (
        Column::Password,
        &[
            "password",
            "loginpassword",
            "pwd",
            "pass",
            "passwd",
            "passphrase",
            "passcode",
            "secretvalue",
            "passwort",
            "kennwort",
            "motdepasse",
            "contraseña",
            "senha",
            "wachtwoord",
        ],
    ),
    (
        Column::Username,
        &[
            "username",
            "loginusername",
            "loginname",
            "user",
            "userid",
            "login",
            "loginid",
            "benutzername",
            "nomdutilisateur",
            "identifiant",
            "usuario",
            "nombredeusuario",
            "gebruikersnaam",
            "accountname",
        ],
    ),
    (
        Column::Url,
        &[
            "url",
            "loginuri",
            "uri",
            "loginurl",
            "website",
            "websiteurl",
            "websiteaddress",
            "webaddress",
            "weburl",
            "passwordurl",
            "secreturl",
            "urls",
            "link",
            "address",
            "webseite",
            "siteweb",
            "domain",
            "hostname",
            "host",
            "site",
        ],
    ),
    (
        Column::Title,
        &[
            "title",
            "name",
            "passwordname",
            "secretname",
            "titel",
            "titre",
            "account",
            "itemname",
            "entryname",
            "service",
            "app",
            "application",
            "item",
            "entry",
            "label",
            "nickname",
            "site",
        ],
    ),
    (Column::Email, &["email", "emailaddress", "mail"]),
    (
        Column::Notes,
        &["notes", "note", "extra", "comments", "comment", "notesplain", "description", "notizen", "bemerkung", "remarques", "notas"],
    ),
    (
        Column::Folder,
        &["folder", "group", "grouping", "foldername", "category", "collections", "vault", "groupname", "ordner", "gruppe", "tags"],
    ),
    (
        Column::Key,
        &[
            "totp",
            "otp",
            "otpauth",
            "otpurl",
            "otpsecret",
            "logintotp",
            "totpsecret",
            "totpkey",
            "twofasecret",
            "twofactorsecret",
            "2fa",
            "2fasecret",
            "2fakey",
            "onetimepassword",
            "onetimecode",
            "authenticatorkey",
        ],
    ),
    (
        Column::Changed,
        &[
            "timepasswordchanged",
            "modifytime",
            "lastmodified",
            "modified",
            "updatedat",
            "revisiondate",
            "modifieddate",
            "datemodified",
            "lastupdated",
            "passwordmodified",
        ],
    ),
    (Column::Kind, &["type"]),
];

/// These are looked for by name too, but there's nothing to do with what's in them.
const UNNEEDED: [&str; 27] = [
    "favorite",
    "favourite",
    "fav",
    "guid",
    "uuid",
    "timecreated",
    "timelastused",
    "created",
    "createtime",
    "createdat",
    "createddate",
    "datecreated",
    "icon",
    "reprompt",
    "autosubmit",
    "scope",
    "formactionorigin",
    "lastused",
    "archived",
    "archiveddate",
    "classification",
    "passwordstrength",
    "usagecount",
    "autofill",
    "mode",
    "autologin",
    "matchurl",
];

fn plain(heading: &str) -> String {
    heading.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

fn columns(names: &[String]) -> Vec<Column> {
    let mut columns = vec![Column::Other; names.len()];
    for (column, spellings) in HEADINGS {
        let mut taken = false;
        for spelling in spellings {
            for (at, _) in names.iter().enumerate().filter(|(_, name)| name == spelling) {
                // An entry can have several addresses, keys and notes, but only one of anything else. "Site" next to a
                // proper address is a name.
                let several = matches!(column, Column::Url | Column::Key | Column::Notes) && *spelling != "site";
                if columns[at] == Column::Other && (!taken || several) {
                    columns[at] = column;
                    taken = true;
                }
            }
        }
    }
    for (column, name) in columns.iter_mut().zip(names) {
        if *column == Column::Other && UNNEEDED.contains(&name.as_str()) {
            *column = Column::Unneeded;
        }
    }
    columns
}

/// Enough to be a password list: something to get in with, and something to say where.
fn is_heading(columns: &[Column]) -> bool {
    let has = |wanted: &[Column]| columns.iter().any(|c| wanted.contains(c));
    has(&[Column::Password, Column::Key]) && has(&[Column::Title, Column::Username, Column::Email, Column::Url])
}

// ---------------------------------------------------------------- whose file it is

#[derive(Clone, Copy, PartialEq)]
enum App {
    Apple,
    Bitwarden,
    Dashlane,
    /// The files that sit next to the passwords in Dashlane's zip.
    DashlaneNotes,
    DashlaneCards,
    DashlaneIds,
    DashlaneDetails,
    KeePass,
    KeePassXc,
    Keeper,
    LastPass,
    LastPassForms,
    NordPass,
    OnePassword,
    ProtonPass,
    RoboForm,
    Zoho,
    Firefox,
    Chrome,
    Anyone,
}

/// The headings no other app has together. The first that fits wins.
const APPS: [(App, &[&str]); 21] = [
    (App::Bitwarden, &["name", "loginuri", "logintotp"]),
    (App::LastPassForms, &["profilename", "profilelanguage"]),
    (App::LastPass, &["url", "username", "password", "extra", "name", "grouping"]),
    (App::Dashlane, &["username", "username2", "title", "password", "category"]),
    (App::DashlaneCards, &["type", "accountname", "ccnumber"]),
    (App::DashlaneIds, &["type", "number", "issuedate", "placeofissue"]),
    (App::DashlaneDetails, &["type", "firstname", "itemname"]),
    (App::NordPass, &["name", "cardholdername", "cardnumber", "password"]),
    (App::ProtonPass, &["type", "name", "totp", "createtime", "modifytime"]),
    (App::RoboForm, &["name", "matchurl", "login", "pwd"]),
    (App::Zoho, &["passwordname", "secretdata"]),
    (App::Zoho, &["secretname", "secretdata"]),
    (App::Keeper, &["title", "login", "password", "websiteaddress", "sharedfolder"]),
    (App::Firefox, &["url", "username", "password", "httprealm", "formactionorigin"]),
    (App::OnePassword, &["title", "username", "password", "otpauth", "favorite", "archived"]),
    (App::OnePassword, &["uuid", "title", "scope", "autosubmit"]),
    (App::OnePassword, &["title", "notesplain"]),
    (App::OnePassword, &["accountnumberaccountno"]),
    (App::Apple, &["title", "url", "username", "password", "notes", "otpauth"]),
    (App::KeePass, &["account", "loginname", "password", "website", "comments"]),
    (App::KeePassXc, &["group", "title", "username", "password", "url", "notes"]),
];

fn whose(names: &[String]) -> App {
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    match names.as_slice() {
        ["name", "url", "username", "password"] | ["name", "url", "username", "password", "note"] => App::Chrome,
        ["title", "url", "username", "password"] => App::Apple,
        ["title", "note"] => App::DashlaneNotes,
        _ => APPS.iter().find(|(_, wanted)| wanted.iter().all(|name| names.contains(name))).map_or(App::Anyone, |(app, _)| *app),
    }
}

fn source(app: App, file_name: &str) -> &'static str {
    match app {
        App::Apple => "Apple Passwords",
        App::Bitwarden => "Bitwarden",
        App::Dashlane | App::DashlaneNotes | App::DashlaneCards | App::DashlaneIds | App::DashlaneDetails => "Dashlane",
        App::KeePass => "KeePass",
        App::KeePassXc => "KeePassXC",
        App::Keeper => "Keeper",
        App::LastPass | App::LastPassForms => "LastPass",
        App::NordPass => "NordPass",
        App::OnePassword => "1Password",
        App::ProtonPass => "Proton Pass",
        App::RoboForm => "RoboForm",
        App::Zoho => "Zoho Vault",
        App::Firefox => "Firefox",
        // The browsers built on Chrome all write the same thing.
        App::Chrome => {
            let name = file_name.to_lowercase();
            [("edge", "Edge"), ("brave", "Brave"), ("opera", "Opera"), ("vivaldi", "Vivaldi")]
                .iter()
                .find(|(part, _)| name.contains(part))
                .map_or("Chrome", |(_, browser)| browser)
        }
        App::Anyone => "a text file",
    }
}

// ---------------------------------------------------------------- reading

/// `None` if it isn't a table of logins.
pub fn read(file_name: &str, text: &str) -> Result<Option<Found>, Trouble> {
    let mut text = text.trim_start_matches(['\r', '\n']);
    // Excel's own way of saying which separator a file uses.
    let mut separators = vec![b',', b';', b'\t', b'|'];
    if let Some(mark) = text.get(..5).filter(|t| t.to_ascii_lowercase().starts_with("sep=")) {
        separators = vec![mark.as_bytes()[4]];
        text = text[5..].trim_start_matches(['\r', '\n']);
    }
    for separator in &separators {
        let Some(Ok(first)) = (Rows { text, separator: *separator, backslashes: false }).next() else { continue };
        let names: Vec<String> = first.iter().map(|cell| plain(cell)).collect();
        let app = whose(&names);
        let columns = columns(&names);
        // Enpass puts headings like these in every row, with stars.
        let starred = first.iter().skip(1).any(|cell| cell.starts_with('*'));
        if first.len() < 2 || (app == App::Anyone && (starred || !is_heading(&columns))) {
            continue;
        }
        if app == App::LastPass
            && let Some(text) = unescape(text)
        {
            let rows = mend(all_rows(&text, *separator, false)?, first.len());
            return Ok(Some(with_headings(app, file_name, &first, &columns, &rows[1..], &text)));
        }
        // 1Password 7 on a Mac wrote its lists of tags with backslashes too.
        let backslashes = app == App::KeePass || (app == App::OnePassword && names.iter().any(|n| n == "accountnumberaccountno"));
        let mut rows = all_rows(text, *separator, backslashes)?;
        if app == App::LastPass {
            rows = mend(rows, first.len());
        }
        return Ok(Some(with_headings(app, file_name, &first, &columns, &rows[1..], text)));
    }
    without_headings(text, &separators)
}

/// LastPass sometimes forgets the quotes around a cell with line breaks in it, which leaves one row in several pieces.
fn mend(rows: Vec<Row>, width: usize) -> Vec<Row> {
    let mut whole: Vec<Row> = Vec::new();
    for mut row in rows {
        match whole.last_mut() {
            Some(before) if before.len() < width && before.len() + row.len() <= width + 1 => {
                if let Some(end) = before.last_mut() {
                    end.push('\n');
                    end.push_str(&row[0]);
                }
                before.extend(row.drain(1..));
            }
            _ => whole.push(row),
        }
    }
    whole
}

/// LastPass's web page writes &, < and > as &amp;, &lt; and &gt;, and its other exports don't. A file where every
/// one of those three is written the long way came from the web page. `None` if it didn't.
fn unescape(text: &str) -> Option<Zeroizing<String>> {
    if text.contains(['<', '>']) || !text.contains('&') {
        return None;
    }
    let entity = |at: usize| ["&amp;", "&lt;", "&gt;"].iter().any(|e| text[at..].starts_with(e));
    if !text.match_indices('&').all(|(at, _)| entity(at)) {
        return None;
    }
    let less = Zeroizing::new(text.replace("&lt;", "<"));
    let more = Zeroizing::new(less.replace("&gt;", ">"));
    Some(Zeroizing::new(more.replace("&amp;", "&")))
}

/// A list of plain objects in JSON is a table in all but name.
pub fn from_json(json: &Value) -> Option<Found> {
    let list = json
        .as_array()
        .or_else(|| json.as_object()?.values().find_map(|v| v.as_array().filter(|list| list.iter().any(Value::is_object))))?;
    let mut headings: Vec<String> = Vec::new();
    for name in list.iter().take(1000).filter_map(Value::as_object).flat_map(|o| o.keys()) {
        if headings.len() < 100 && !headings.contains(name) {
            headings.push(name.clone());
        }
    }
    let columns = columns(&headings.iter().map(|h| plain(h)).collect::<Vec<_>>());
    if !is_heading(&columns) || list.len().saturating_mul(headings.len()) > MOST_CELLS {
        return None;
    }
    let cell = |value: Option<&Value>| match value {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(text)) => text.clone(),
        Some(other) => other.to_string(),
    };
    let rows: Vec<Row> = list.iter().map(|item| headings.iter().map(|name| Zeroizing::new(cell(item.get(name)))).collect()).collect();
    let headings: Row = headings.into_iter().map(Zeroizing::new).collect();
    Some(with_headings(App::Anyone, "", &headings, &columns, &rows, "\n"))
}

fn with_headings(app: App, file_name: &str, headings: &Row, columns: &[Column], rows: &[Row], text: &str) -> Found {
    // What this app writes itself, in exactly this order.
    let own = headings.iter().map(|h| h.as_str()).eq(["name", "url", "username", "password", "notes", "totp"]);
    let mut bag = Bag::new(if own { crate::NAME } else { source(app, file_name) });
    let keepass_root = (app == App::KeePassXc).then(|| root(rows, columns)).flatten();
    // Some apps end every line with a separator. When only some lines have one more, it's from inside a cell.
    let exact = rows.iter().any(|row| row.len() == headings.len());
    for row in rows {
        // Extra or missing cells here mean a stray comma or line break, and then any cell could be the wrong one.
        if app == App::LastPass && row.len() != headings.len() {
            bag.keep(SCRAMBLED, 1);
            continue;
        }
        let mut entry = Entry::default();
        let mut kind = "";
        // The notes go in before anything gets added to them.
        let notes = columns.iter().zip(row).position(|(column, cell)| *column == Column::Notes && !cell.is_empty());
        entry.notes = notes.and_then(|at| row.get(at)).cloned().unwrap_or_default();
        for (at, cell) in row.iter().enumerate() {
            if cell.is_empty() || Some(at) == notes {
                continue;
            }
            let heading = headings.get(at).map(|h| h.as_str()).unwrap_or_default();
            if special(app, &plain(heading), cell, &mut entry) {
                continue;
            }
            match columns.get(at).copied().unwrap_or(Column::Other) {
                Column::Title => entry.title = cell.to_string(),
                Column::Username => entry.username = cell.to_string(),
                Column::Email => {}
                Column::Password => entry.password = cell.clone(),
                Column::Url => entry.web(cell),
                Column::Notes => entry.note(heading, cell),
                Column::Folder => {
                    entry.folder = path(cell, if app == App::LastPass || (app == App::Keeper && cell.contains('\\')) { '\\' } else { '/' })
                }
                Column::Key => entry.key(cell),
                Column::Changed => entry.changed = when(cell),
                Column::Kind => kind = cell,
                Column::Unneeded => {}
                Column::Other => entry.note(heading, cell),
            }
        }
        // Only now is it known whether there was a username to prefer over the email.
        for (cell, _) in row.iter().zip(columns).filter(|(_, column)| **column == Column::Email) {
            entry.email(cell);
        }
        if let Some(kept) = left_out(app, kind, headings, row, &entry) {
            if let Some(kept) = kept {
                bag.keep(kept, 1);
            }
            continue;
        }
        finish(app, kind, &mut entry);
        if let Some(root) = &keepass_root {
            entry.folder = entry.folder.strip_prefix(root.as_str()).unwrap_or(&entry.folder).trim_start_matches('/').to_owned();
            if entry.folder.split('/').next() == Some("Recycle Bin") {
                bag.keep(BINNED, 1);
                continue;
            }
        }
        if app != App::RoboForm && row.iter().skip(headings.len()).any(|cell| exact || !cell.trim().is_empty()) {
            bag.uneven.push(if entry.title.is_empty() { site(&entry.url).to_owned() } else { entry.title.clone() });
        }
        bag.add(entry);
    }
    // RoboForm never writes out the empty cells at the end.
    let last = rows.last().filter(|row| app != App::RoboForm && row.len() < headings.len() && !text.ends_with(['\n', '\r']));
    let mut found = bag.done();
    if last.is_some()
        && let Some(login) = found.logins.last()
    {
        found.left.push(format!("The file may be cut short. Check that {}, the last one in it, is complete", short(&login.title)));
    }
    found
}

/// KeePassXC starts every path with the name of the whole database. That isn't a folder.
fn root(rows: &[Row], columns: &[Column]) -> Option<String> {
    let at = columns.iter().position(|c| *c == Column::Folder)?;
    let first = |row: &Row| path(row.get(at)?, '/').split('/').next().map(str::to_owned);
    let root = first(rows.first()?)?;
    rows.iter().all(|row| first(row).as_ref() == Some(&root)).then_some(root)
}

/// Cells an app has its own way of writing. Says whether it dealt with this one.
fn special(app: App, heading: &str, cell: &Zeroizing<String>, entry: &mut Entry) -> bool {
    match (app, heading) {
        // The custom fields are written out as lines already.
        (App::Bitwarden, "fields") => entry.note("", cell),
        // Several addresses in one cell with commas between them, and an address can have a comma in it too.
        (App::Bitwarden, "loginuri") => {
            let mut urls: Vec<String> = Vec::new();
            for piece in cell.split(',') {
                match urls.last_mut() {
                    Some(url) if !looks_like_address(piece) => *url += &format!(",{piece}"),
                    _ => urls.push(piece.to_owned()),
                }
            }
            urls.iter().for_each(|url| entry.web(url));
        }
        // Several of them have commas between them, and a comma with a space after it is part of a name.
        (App::Bitwarden, "collections") => {
            let whole = cell.replace(", ", "\n");
            entry.places("Collections", whole.split(',').map(|name| path(&name.replace('\n', ", "), '/')));
        }
        (App::NordPass, "additionalurls") => match serde_json::from_str::<Vec<String>>(cell) {
            Ok(urls) => urls.iter().for_each(|url| entry.web(url)),
            Err(_) => entry.note("Websites", cell),
        },
        (App::NordPass, "customfields") => match serde_json::from_str::<Vec<Value>>(cell) {
            Ok(fields) => {
                fields.iter().for_each(|f| entry.note(f["label"].as_str().unwrap_or_default(), f["value"].as_str().unwrap_or_default()))
            }
            Err(_) => entry.note("Custom fields", cell),
        },
        (App::ProtonPass, "url") => cell.split(", ").for_each(|url| entry.web(url)),
        // The same addresses again, along with how strictly each is matched.
        (App::ProtonPass, "autofillurls") => {
            let urls = serde_json::from_str::<Vec<Value>>(cell).unwrap_or_default();
            urls.iter().for_each(|url| entry.web(url["url"].as_str().unwrap_or_default()));
        }
        // It puts a ' in front of anything that starts with @ or ', so that spreadsheets leave it alone.
        (App::RoboForm, "login") => entry.username = roboform(cell).to_owned(),
        (App::RoboForm, "pwd") => entry.password = Zeroizing::new(roboform(cell).to_owned()),
        // One field to a cell, running on past the last heading: name, two settings, the kind and the value.
        (App::RoboForm, "rffieldsv2" | "") => {
            let parts: Vec<&str> = cell.splitn(5, ',').collect();
            let [name, _, _, _, value] = parts.as_slice() else {
                entry.note("", cell);
                return true;
            };
            // A value with a quote in it is quoted all over again.
            let inner = value.strip_prefix('"').and_then(|v| v.strip_suffix('"')).map(|v| Zeroizing::new(v.replace("\"\"", "\"")));
            let value = roboform(inner.as_ref().map_or(*value, |v| v.as_str()));
            match *name {
                "TOTP KEY$" => entry.key(value),
                "User ID$" if value == entry.username => {}
                "Password$" if value == *entry.password => {}
                name => entry.note(name.trim_end_matches('$'), value),
            }
        }
        (App::Zoho, "secretdata" | "customdata") => {
            let mut fields: Vec<(&str, Zeroizing<String>)> = Vec::new();
            for line in cell.trim_end_matches(['\r', '\n']).split('\n').map(|line| line.trim_end_matches('\r')) {
                match (line.split_once(':'), fields.last_mut()) {
                    (Some((name, value)), _) => fields.push((name, Zeroizing::new(value.to_owned()))),
                    // Every field is "name:value", so a line without a name carries on from the one before.
                    (None, Some((_, value))) => {
                        value.push('\n');
                        value.push_str(line);
                    }
                    (None, None) => entry.note("", line),
                }
            }
            for (name, value) in fields {
                match plain(name).as_str() {
                    "secrettype" => {}
                    "username" | "user" | "loginname" if entry.username.is_empty() => entry.username = value.to_string(),
                    "password" if entry.password.is_empty() => entry.password = value,
                    _ => entry.note(name, &value),
                }
            }
        }
        (App::Dashlane, "username2" | "username3") if entry.username.is_empty() => entry.username = cell.to_string(),
        (App::Dashlane, "username2" | "username3") => entry.note("Other username", cell),
        // Version 7 on a Mac wrote its tags as {( "Work" )}.
        (App::OnePassword, "tags") => {
            let tags = cell.trim_matches(|c: char| c.is_whitespace() || "{()}".contains(c)).split([',', ';']);
            entry.places("Tags", tags.map(|tag| path(tag.trim_matches(|c: char| c.is_whitespace() || c == '"'), '/')));
        }
        // Tick boxes, and what the row is called inside 1Password.
        (App::OnePassword, "ainfo" | "ps") => {}
        _ => return false,
    }
    true
}

fn roboform(cell: &str) -> &str {
    cell.strip_prefix('\'').filter(|rest| rest.starts_with(['@', '\''])).unwrap_or(cell)
}

/// `Some` if the row isn't a login, with what to count it as if it's anything at all.
fn left_out(app: App, kind: &str, headings: &Row, row: &Row, entry: &Entry) -> Option<Option<Kept>> {
    let has = |name: &str| headings.iter().zip(row).any(|(heading, cell)| plain(heading).contains(name) && !cell.trim().is_empty());
    let kept = match (app, plain(kind).as_str()) {
        (App::DashlaneCards, "bank") => BANK,
        (App::DashlaneCards, _) => CARD,
        (App::DashlaneIds, _) => ID,
        (App::DashlaneDetails | App::LastPassForms, _) => IDENTITY,
        // NordPass lists its folders among everything else.
        (App::NordPass, "folder") => return Some(None),
        (App::NordPass, "") if has("cardnumber") => CARD,
        (App::NordPass | App::ProtonPass | App::OnePassword | App::Bitwarden, "creditcard" | "card") => CARD,
        (App::NordPass | App::ProtonPass | App::OnePassword | App::Bitwarden, "identity") => IDENTITY,
        (App::OnePassword, _) if has("verificationnumber") => CARD,
        (App::OnePassword, _) if entry.password.is_empty() && has("firstname") => IDENTITY,
        // Firefox's own key for syncing, which is no use anywhere else.
        (App::Firefox, _) if entry.url == "chrome://FirefoxAccounts" => return Some(None),
        (App::LastPass, _) if entry.url == "http://group" => return Some(None),
        (App::LastPass, _) if entry.url == "http://sn" => {
            match entry.notes.lines().next().and_then(|line| line.strip_prefix("NoteType:")).map(str::trim) {
                Some("Credit Card") => CARD,
                Some("Address") => IDENTITY,
                Some("Bank Account") => BANK,
                Some("Passport" | "Driver's License" | "Social Security") => ID,
                _ => return None,
            }
        }
        _ => return None,
    };
    Some(Some(kept))
}

fn finish(app: App, kind: &str, entry: &mut Entry) {
    match app {
        // LastPass's way of marking a note.
        App::LastPass if entry.url == "http://sn" => entry.url.clear(),
        // "github.com (sam)": Apple adds the username to the name.
        App::Apple => {
            if let Some(name) =
                entry.title.strip_suffix(&format!(" ({})", entry.username)).filter(|n| !n.is_empty() && !entry.username.is_empty())
            {
                entry.title = name.to_owned();
            }
        }
        App::OnePassword if !matches!(kind, "" | "Login" | "Password" | "Secure Note") => entry.note("Type", kind),
        App::Anyone => {
            if !matches!(plain(kind).as_str(), "" | "login" | "password" | "note" | "securenote") {
                entry.note("Type", kind);
            }
            // "site" can be a name as easily as an address.
            if entry.title.is_empty() && !entry.url.is_empty() && !looks_like_address(&entry.url) {
                entry.title = std::mem::take(&mut entry.url);
            }
        }
        _ => {}
    }
}

// ---------------------------------------------------------------- tables without headings

fn without_headings(text: &str, separators: &[u8]) -> Result<Option<Found>, Trouble> {
    for separator in separators {
        let Some(Ok(first)) = (Rows { text, separator: *separator, backslashes: false }).next() else { continue };
        if first.len() < 3 {
            continue;
        }
        let rows = match all_rows(text, *separator, false) {
            Ok(rows) => rows,
            // A stray quote in text that was never a table.
            Err(_) if !text.starts_with('"') => continue,
            Err(e) => return Err(e),
        };
        if let Some(found) = enpass(&rows).or_else(|| keeper(&rows)).or_else(|| guess(&rows)) {
            return Ok(Some(found));
        }
    }
    Ok(None)
}

/// Enpass writes a name and then label, value, label, value… with a star on the labels of anything secret.
fn enpass(rows: &[Row]) -> Option<Found> {
    let label = |cell: &str| plain(cell);
    let starred = |row: &Row| row.iter().skip(1).step_by(2).any(|cell| cell.starts_with('*'));
    let known = |row: &Row| {
        row.iter().skip(1).step_by(2).any(|cell| matches!(cell.as_str(), "*Password" | "*CVC" | "Username" | "E-mail" | "Website"))
    };
    if !rows.iter().any(starred) || rows.iter().filter(|row| known(row) || row.len() == 2).count() * 2 < rows.len() {
        return None;
    }
    let mut bag = Bag::new("Enpass");
    for row in rows {
        if row.iter().skip(1).step_by(2).any(|cell| *cell.as_str() == *"*CVC") {
            bag.keep(CARD, 1);
            continue;
        }
        let mut entry = Entry { title: row[0].to_string(), ..Entry::default() };
        let pairs = || row[1..].chunks_exact(2).filter(|pair| !pair[1].is_empty());
        for pair in pairs() {
            let (name, value) = (pair[0].trim_start_matches('*'), &pair[1]);
            match label(name).as_str() {
                "username" if entry.username.is_empty() => entry.username = value.to_string(),
                "password" if entry.password.is_empty() => entry.password = value.clone(),
                "website" | "url" => entry.web(value),
                "onetimecode" | "totp" => entry.key(value),
                "email" => {}
                _ => entry.note(name, value),
            }
        }
        pairs().filter(|pair| label(&pair[0]) == "email").for_each(|pair| entry.email(&pair[1]));
        // An odd one out at the end is the note.
        if row.len().is_multiple_of(2) {
            entry.note("", &row[row.len() - 1]);
        }
        bag.add(entry);
    }
    Some(bag.done())
}

/// Folder, title, login, password, address, notes, shared folder, and then the custom fields in pairs.
fn keeper(rows: &[Row]) -> Option<Found> {
    let fits = |row: &Row| (6..).contains(&row.len()) && (row[4].is_empty() || looks_like_address(&row[4]) || row[4].contains("://"));
    if !rows.iter().all(|row| fits(row)) || !rows.iter().any(|row| row.len() >= 7 && !row[4].is_empty()) {
        return None;
    }
    let mut bag = Bag::new("Keeper");
    for row in rows {
        let folder = if row[0].is_empty() { row.get(6).map_or("", |shared| shared.as_str()) } else { row[0].as_str() };
        let mut entry = Entry {
            title: row[1].to_string(),
            username: row[2].to_string(),
            password: row[3].clone(),
            url: row[4].to_string(),
            notes: row[5].clone(),
            folder: path(folder, '\\'),
            ..Entry::default()
        };
        for pair in row.get(7..).unwrap_or_default().chunks(2) {
            match pair {
                [name, value] if name.as_str() == "TFC:Keeper" => entry.key(value),
                [name, value] => entry.note(name, value),
                last => entry.note("", &last[0]),
            }
        }
        bag.add(entry);
    }
    Some(bag.done())
}

/// Works out the columns from what's in them, and only when every single row agrees.
fn guess(rows: &[Row]) -> Option<Found> {
    let width = rows.first()?.len();
    if !(3..=4).contains(&width) || rows.iter().any(|row| row.len() != width) {
        return None;
    }
    let every = |at: usize, test: fn(&str) -> bool| rows.iter().all(|row| test(&row[at]));
    let secret = |at: usize| every(at, |cell| !cell.is_empty() && !looks_like_email(cell) && !cell.contains("://"));
    let person = |at: usize| every(at, |cell| !cell.trim().is_empty() && !looks_like_address(cell));
    // Title, address, username, password.
    let order = if width == 4 {
        if every(1, looks_like_address) && person(2) && secret(3) {
            [Some(0), Some(1), 2.into(), 3.into()]
        } else if every(3, looks_like_address) && every(1, looks_like_email) && secret(2) {
            [Some(0), Some(3), 1.into(), 2.into()]
        } else {
            return None;
        }
    } else if every(0, looks_like_address) && person(1) && secret(2) {
        [None, Some(0), 1.into(), 2.into()]
    } else if every(1, looks_like_email) && secret(2) && every(0, |cell| !cell.trim().is_empty()) {
        [Some(0), None, 1.into(), 2.into()]
    } else if every(2, looks_like_address) && every(0, looks_like_email) && secret(1) {
        [None, Some(2), 0.into(), 1.into()]
    } else {
        return None;
    };
    let mut bag = Bag::new("a text file");
    for row in rows {
        let get = |at: Option<usize>| at.map(|at| row[at].to_string()).unwrap_or_default();
        let url = get(order[1]);
        let title = if order[0].is_some() { get(order[0]) } else { site(url.trim()).to_owned() };
        let password = order[3].map(|at: usize| row[at].clone()).unwrap_or_default();
        bag.add(Entry { title, url, username: get(order[2]), password, ..Entry::default() });
    }
    let mut found = bag.done();
    found.left.push("It has no headings, so check that usernames and passwords went where they should".into());
    Some(found)
}
