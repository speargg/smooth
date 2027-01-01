//! Reads the made-up exports that make_bring.py writes.

use stash::{
    bring::{self, Found, Login, Trouble},
    otp::{Algorithm, Kind},
};
use std::path::Path;

const LOCK: &str = "correct horse";
const KEY: &str = "JBSWY3DPEHPK3PXP";
const CHANGED: u64 = 1_700_000_000;

fn data(name: &str) -> Vec<u8> {
    std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/bring").join(name)).unwrap()
}

fn read(name: &str) -> Found {
    let password = if name.contains("locked") || name == "keepass.kdbx" || name == "raivo-otp-export.zip" { Some(LOCK) } else { None };
    bring::read(name, &data(name), password, None).unwrap_or_else(|e| panic!("{name}: {e:?}"))
}

fn from(text: &str) -> Result<Found, Trouble> {
    bring::read("x.txt", text.as_bytes(), None, None)
}

fn find<'a>(found: &'a Found, title: &str) -> &'a Login {
    found.logins.iter().find(|l| l.title == title).unwrap_or_else(|| panic!("no {title} from {}", found.source))
}

/// What a format can't say, so what isn't looked for.
#[derive(Default)]
struct Lacks {
    titles: bool,
    notes: bool,
    key: bool,
    lines: bool,
}

/// Every format holds the same eight logins, with passwords picked to be awkward.
fn check(name: &str, source: &str, folder: &str, changed: u64, lacks: Lacks) -> Found {
    let found = read(name);
    assert_eq!(found.source, source, "{name}");
    let expected: serde_json::Value = serde_json::from_slice(&data("expected.json")).unwrap();
    for (i, wanted) in expected.as_array().unwrap().iter().enumerate() {
        let get = |key: &str| wanted[key].as_str().unwrap();
        if lacks.lines && get("password").contains('\n') {
            continue;
        }
        let login = found.logins.iter().find(|l| l.username == get("user")).unwrap_or_else(|| panic!("{name}: no {}", get("user")));
        let title = if lacks.titles { format!("site{i}.example.com") } else { get("title").to_owned() };
        assert_eq!(login.title, title, "{name}");
        assert!(login.password.as_str() == get("password"), "{name}: {} came out as {}", get("password"), *login.password);
        assert_eq!(login.url, get("url"), "{name}");
        assert_eq!(login.changed, changed, "{name}");
        if i > 0 {
            assert_eq!(login.folder, folder, "{name}");
        }
        if i == 0 {
            if !lacks.notes {
                assert_eq!(*login.notes, get("notes"), "{name}");
            }
            if !lacks.key {
                let code = found
                    .codes
                    .iter()
                    .find(|c| c.issuer == login.title && c.name == login.username)
                    .unwrap_or_else(|| panic!("{name}: no code"));
                assert_eq!(code.secret, KEY, "{name}");
                // RoboForm has room for the key alone.
                let whole = (Algorithm::Sha256, 8, Kind::Time { period: 60 });
                assert_eq!(
                    (code.algorithm, code.digits, code.kind),
                    if source == "RoboForm" { (Algorithm::Sha1, 6, Kind::Time { period: 30 }) } else { whole },
                    "{name}"
                );
            }
        }
    }
    for line in &found.left {
        assert!(
            !expected.as_array().unwrap().iter().any(|l| line.contains(l["password"].as_str().unwrap()) && l["password"] != "\""),
            "{name}: {line}"
        );
        assert!(!line.contains(KEY), "{name}: {line}");
    }
    found
}

#[test]
fn browsers() {
    let no_key = || Lacks { key: true, ..Lacks::default() };
    check("chrome.csv", "Chrome", "", 0, no_key());
    let firefox = check("firefox.csv", "Firefox", "", CHANGED, Lacks { titles: true, notes: true, key: true, ..Lacks::default() });
    assert_eq!(firefox.logins.len(), 8, "its own sync key isn't a login");
    check("apple.csv", "Apple Passwords", "", 0, Lacks::default());
    let edge = bring::read("Microsoft Edge Passwords.csv", &data("chrome.csv"), None, None).unwrap();
    assert_eq!(edge.source, "Edge");
    let named = from("name,url,username,password\n,android://abc==@com.example.app/,sam,pw\n").unwrap();
    assert_eq!(named.logins[0].title, "com.example.app");
}

#[test]
fn bitwarden() {
    let csv = check("bitwarden.csv", "Bitwarden", "Work/Servers", 0, Lacks::default());
    assert_eq!(*find(&csv, "A note").notes, "Some text\nPIN: 1234");
    let two = find(&csv, "Two places");
    assert_eq!((two.url.as_str(), two.notes.as_str()), ("https://a.example.com", "Website: https://b.example.com/?x=1"));

    for name in ["bitwarden.json", "bitwarden-locked.json", "bitwarden-locked-argon2.json"] {
        let json = check(name, "Bitwarden", "Work/Servers", CHANGED, Lacks::default());
        assert_eq!(*find(&json, "Site 1").notes, "PIN: 1234");
        assert_eq!(json.left, ["2 cards and 1 identity", "1 deleted item that was in the bin", "Site 2: passkeys can't be moved"]);
        // A name and a key is a code, not a login.
        assert!(!json.logins.iter().any(|l| l.title == "GitHub"));
        assert!(json.codes.iter().any(|c| c.issuer == "GitHub" && c.name == "sam" && c.kind == Kind::Steam));
    }
    let Err(Trouble::Unreadable(why)) = bring::read("", &data("bitwarden-account.json"), None, None) else { panic!() };
    assert!(why.contains("export again"));
    let codes = read("bitwarden-authenticator.csv");
    assert_eq!((codes.source.as_str(), codes.logins.len(), codes.codes[0].issuer.as_str()), ("Bitwarden", 0, "GitHub"));
}

#[test]
fn other_managers_csv() {
    let last = check("lastpass.csv", "LastPass", "Work/Servers", 0, Lacks::default());
    assert_eq!((find(&last, "A note").notes.as_str(), find(&last, "A note").url.as_str()), ("Just a note", ""));
    assert_eq!(last.left, ["1 card and 1 identity"]);
    check("dashlane.csv", "Dashlane", "Work", 0, Lacks::default());
    let proton = check("protonpass.csv", "Proton Pass", "Personal", CHANGED, Lacks::default());
    assert_eq!(proton.left, ["1 card"]);
    let nord = check("nordpass.csv", "NordPass", "Work", 0, Lacks { key: true, ..Lacks::default() });
    assert_eq!(*find(&nord, "Site 1").notes, "Website: https://other.example.com\nPIN: 1234");
    assert_eq!((nord.left, nord.logins.len()), (vec!["1 card and 1 identity".to_owned()], 8));
    let robo = check("roboform.csv", "RoboForm", "Work/Servers", 0, Lacks::default());
    assert_eq!(*find(&robo, "Site 1").notes, "Branch: North, by the river");
    let keeper = check("keeper.csv", "Keeper", "Work/Servers", 0, Lacks::default());
    assert_eq!(*find(&keeper, "Site 1").notes, "PIN: 1234");
    check("onepassword.csv", "1Password", "Work", 0, Lacks::default());
    check("keepass1.csv", "KeePass", "", 0, Lacks { key: true, ..Lacks::default() });
    let xc = check("keepassxc.csv", "KeePassXC", "Work", CHANGED, Lacks::default());
    assert_eq!((xc.left, find_first_folder(&xc.logins)), (vec!["1 deleted item that was in the bin".to_owned()], ""));
    check("zoho.csv", "Zoho Vault", "Work", 0, Lacks::default());
    let enpass = check("enpass.csv", "Enpass", "", 0, Lacks::default());
    assert_eq!(enpass.left, ["1 card"]);
}

fn find_first_folder(logins: &[Login]) -> &str {
    &logins[0].folder
}

#[test]
fn lastpass_web_page() {
    // Its web page turns & into &amp; everywhere, and a password that really has &amp; in it into &amp;amp;.
    check("lastpass-web.csv", "LastPass", "Work/Servers", 0, Lacks::default());
    let kept = from("url,username,password,totp,extra,name,grouping,fav\nhttps://a.com/?x&y,sam,a&amp;b,,,A,,0\n").unwrap();
    assert_eq!(*kept.logins[0].password, "a&amp;b");
}

#[test]
fn lines_that_dont_add_up() {
    // LastPass is known for leaving out quotes.
    let head = "url,username,password,totp,extra,name,grouping,fav\n";
    let last =
        from(&format!("{head}https://a.com,sam,pw,,one\ntwo\nthree,A,,0\nhttps://b.com,sue,p,w,,,B,,0\nhttps://c.com,tom,x,,,C,,0\n"))
            .unwrap();
    assert_eq!(last.logins.iter().map(|l| (l.title.as_str(), l.notes.as_str())).collect::<Vec<_>>(), [("A", "one\ntwo\nthree"), ("C", "")]);
    assert_eq!(last.left, ["1 line the other app wrote wrongly, to add by hand"]);
    let hand = from("site,user,pass\na.com,sam,x,y\n").unwrap();
    assert_eq!(hand.left, ["a.com: its line had an extra comma or separator, so check its password"]);
}

#[test]
fn other_managers_json() {
    let one = check("onepassword.1pux", "1Password", "Work", CHANGED, Lacks::default());
    assert_eq!(*find(&one, "Site 1").notes, "PIN: 1234");
    let server = find(&one, "Server");
    assert_eq!((server.username.as_str(), server.password.as_str(), server.notes.as_str()), ("root", "toor", "Admin since: 2024-01-31"));
    assert_eq!(one.left, ["1 card and 1 ID document", "1 attachment", "1 login's older passwords"]);
    for name in ["protonpass.json", "protonpass.zip"] {
        let proton = check(name, "Proton Pass", "Personal/Work/Servers", CHANGED, Lacks::default());
        assert_eq!(find(&proton, "Alias").username, "me.x@passmail.net");
        assert_eq!(proton.left[..3], ["1 card and 1 identity", "1 deleted item that was in the bin", "Site 2: passkeys can't be moved"]);
        assert_eq!(proton.left.len(), if name.ends_with("zip") { 4 } else { 3 });
    }
    let Err(Trouble::Unreadable(why)) = bring::read("", &data("protonpass.pgp"), None, None) else { panic!() };
    assert!(why.contains("PGP"));
    let dash = check("dashlane.zip", "Dashlane", "Work", 0, Lacks::default());
    assert_eq!(*find(&dash, "A note").notes, "Some text");
    assert_eq!(dash.left, ["1 ID document", "1 card and 1 bank account"]);
    let enpass = check("enpass.json", "Enpass", "Work/Servers", CHANGED, Lacks::default());
    assert_eq!((find(&enpass, "Site 1").notes.as_str(), enpass.left.len()), ("Email: sam@example.com", 3));
    let keeper = check("keeper.json", "Keeper", "Work/Servers", CHANGED, Lacks::default());
    assert_eq!(*find(&keeper, "Site 1").notes, "Security question: Dog?\nPIN: 1234");
    assert_eq!(keeper.left, ["1 card", "1 attachment"]);
}

#[test]
fn keepass() {
    let base = check("keepass.kdbx", "KeePass", "Work/Servers", CHANGED, Lacks::default());
    assert_eq!(*find(&base, "Site 1").notes, "PIN: 1234");
    let same = find(&base, "Same as Site 0");
    assert_eq!((same.username.as_str(), &same.password), ("me, sam0", &find(&base, "Site 0").password));
    assert!(base.codes.iter().any(|c| c.issuer == "Counter" && c.kind == Kind::Counter { next: 7 }));
    assert_eq!(base.left, ["2 attachments", "1 deleted item that was in the bin", "1 login's older passwords"]);

    let xml = check("keepass.xml", "KeePass", "Work/Servers", CHANGED, Lacks::default());
    assert_eq!(*find(&xml, "Site 1").notes, "PIN: 1234");
    assert_eq!(xml.left, ["1 attachment", "1 deleted item that was in the bin", "1 login's older passwords"]);

    // The app's own samples: one with a key file, one without.
    let file = |name: &str| std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(name)).unwrap();
    assert!(matches!(bring::read("", &file("with-key-file.kdbx"), Some("wrong"), Some(&file("key.keyx"))), Err(Trouble::WrongPassword)));
}

#[test]
fn anyone_elses_tables() {
    let none = Lacks::default;
    check("anyone.csv", "a text file", "", 0, none());
    check("semicolons-utf16.csv", "a text file", "", 0, none());
    check("tabs.tsv", "a text file", "", 0, none());
    check("list.json", "a text file", "", 0, none());
    check("no-headings.csv", "a text file", "", 0, Lacks { notes: true, key: true, ..none() });

    let plain = from("site,user,pass\r\ngithub.com,sam,hunter2\r\nMy bank,sam, spaced \r\n").unwrap();
    assert_eq!((plain.logins[0].title.as_str(), plain.logins[0].url.as_str()), ("github.com", "github.com"));
    assert_eq!(
        (plain.logins[1].title.as_str(), plain.logins[1].url.as_str(), plain.logins[1].password.as_str()),
        ("My bank", "", " spaced ")
    );
    let excel = from("sep=;\nURL;E-Mail;Password;Colour\nhttps://a.com;s@a.com;x;blue\n").unwrap();
    assert_eq!((excel.logins[0].username.as_str(), excel.logins[0].notes.as_str()), ("s@a.com", "Colour: blue"));
    let ansi = bring::read("", b"title,username,password\nCaf\xe9,sam,na\xefve\n", None, None).unwrap();
    assert_eq!((ansi.logins[0].title.as_str(), ansi.logins[0].password.as_str(), ansi.left.len()), ("Café", "naïve", 1));
    let spaced = from("title, username, password\nA, sam, \"x, y\"\n").unwrap();
    assert_eq!((spaced.logins[0].username.as_str(), spaced.logins[0].password.as_str()), ("sam", "x, y"));
    let cut = from("title,username,password,notes\nA,sam,x,\nB,sam,hal").unwrap();
    assert_eq!(cut.left, ["The file may be cut short. Check that B, the last one in it, is complete"]);
    let bad = from("title,username,password,totp\nA,sam,x,not a key!\n").unwrap();
    assert_eq!((bad.logins[0].notes.as_str(), bad.codes.len(), bad.left.len()), ("Two-factor key: not a key!", 0, 1));

    let odd = from("github.com,sam,hunter2\nexample.org,sue,s3cret\n").unwrap();
    assert_eq!((odd.logins[1].title.as_str(), odd.logins[1].username.as_str()), ("example.org", "sue"));
}

#[test]
fn text_kept_by_hand() {
    let kaspersky = check("kaspersky.txt", "Kaspersky", "", 0, Lacks { key: true, lines: true, ..Lacks::default() });
    assert_eq!(*find(&kaspersky, "A note").notes, "line 1\nline 2");
    assert_eq!(find(&kaspersky, "An app").folder, "Applications");

    let blocks = from("GitHub\nuser: sam\npass: a:b c\nold phone number 123\n\nsite: https://a.com\nemail: s@a.com\nPassword = x\n\nsite: b.com\nuser: sue\npass: y\nsite: c.com\nuser: tom\npass: z\n").unwrap();
    let logins: Vec<_> = blocks.logins.iter().map(|l| (l.title.as_str(), l.username.as_str(), l.password.as_str())).collect();
    assert_eq!(logins, [("GitHub", "sam", "a:b c"), ("a.com", "s@a.com", "x"), ("b.com", "sue", "y"), ("c.com", "tom", "z")]);
    assert_eq!(*blocks.logins[0].notes, "old phone number 123");

    let colons = from("https://a.com/login:sam:p:w\nb.com:8080:sue:x\nGitHub:tom@c.com:y\nann@d.com:z:z\n").unwrap();
    let logins: Vec<_> = colons.logins.iter().map(|l| (l.title.as_str(), l.username.as_str(), l.password.as_str())).collect();
    assert_eq!(logins, [("a.com", "sam", "p:w"), ("b.com", "sue", "x"), ("GitHub", "tom@c.com", "y"), ("ann@d.com", "ann@d.com", "z:z")]);
}

#[test]
fn text_with_an_email_and_a_username() {
    let text = |user: &str| format!("GitHub\n{user}Password: pw1\n");
    for (user, username, notes) in [
        ("Email: a@b.c\nUsername: sam\n", "sam", "Email: a@b.c"),
        ("Username: sam\nE-mail = a@b.c\n", "sam", "Email: a@b.c"),
        ("Email: a@b.c\nUsername:\n", "a@b.c", ""),
        ("Username: sam\nLogin: joe\nid: sam\n", "sam", "Login: joe"),
    ] {
        let login = &from(&text(user)).unwrap().logins[0];
        assert_eq!((login.username.as_str(), login.notes.as_str()), (username, notes), "{user}");
    }
}

#[test]
fn unclear_text_is_left_alone() {
    for text in [
        "Dear Sam,\nthe password is on the fridge.\n",
        "milk\neggs\nbread\n",
        "10:30\n11:45\n",
        "one,two,three\nfour,five,six\n",
        "name,age,town\nsam,30,Adelaide\n",
        "2024-01-01,Coffee,4.50\n2024-01-02,Lunch,12.00\n",
        "PATH:/usr/bin\nHOME:/root\nSHELL:/bin/sh\n",
        "{\"name\":\"x\",\"version\":\"1.0.0\"}",
        "[1,2,3]",
        "<html><body>password</body></html>",
        "   \n\n",
        "\"title\",\"username\",\"password\"\n\"A\",\"sam\",\"never closed\n",
    ] {
        assert!(matches!(from(text), Err(Trouble::Unreadable(_))), "{text}");
    }
    for bytes in [&b""[..], b"SQLite format 3\0", b"%PDF-1.7\n\x01\x02\x03\xff\xfe", b"PK\x03\x04nothing"] {
        assert!(matches!(bring::read("", bytes, None, None), Err(Trouble::Unreadable(_))));
    }
}

#[test]
fn code_apps() {
    for (name, source) in [
        ("aegis.json", "Aegis"),
        ("aegis-locked.json", "Aegis"),
        ("proton-authenticator.json", "Proton Authenticator"),
        ("proton-authenticator-locked.json", "Proton Authenticator"),
        ("raivo.json", "Raivo"),
        ("raivo-otp-export.zip", "Raivo"),
        ("andotp.json", "andOTP"),
        ("freeotp.json", "FreeOTP+"),
        ("lastpass-authenticator.json", "LastPass Authenticator"),
        ("links.txt", "a list of setup links"),
    ] {
        let found = read(name);
        assert_eq!(found.source, source);
        let codes: Vec<_> = found
            .codes
            .iter()
            .take(2)
            .map(|c| (c.issuer.as_str(), c.name.as_str(), c.secret.as_str(), c.algorithm, c.digits, c.kind))
            .collect();
        let wanted = [
            ("GitHub", "sam", KEY, Algorithm::Sha1, 6, Kind::Time { period: 30 }),
            ("Example", "sam@example.com", KEY, Algorithm::Sha512, 8, Kind::Time { period: 60 }),
        ];
        assert_eq!(codes, wanted, "{name}");
        if source == "Aegis" {
            assert_eq!(*find(&found, "Steam").notes, "Main one");
            assert_eq!(found.left, ["1 code of a kind this app can't make"]);
        }
    }
    let file = |name: &str| std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(name)).unwrap();
    assert_eq!(bring::read("", &file("plain.2fas"), None, None).unwrap().source, "2FAS");
    assert!(matches!(bring::read("", &file("locked.2fas"), None, None), Err(Trouble::NeedsPassword)));
    assert!(matches!(bring::read("", &file("ente-pad-1.json"), None, None), Err(Trouble::NeedsPassword)));
    assert!(!bring::read("", &file("ente-plain.txt"), None, None).unwrap().codes.is_empty());
}

const LOCKED: [&str; 6] = [
    "keepass.kdbx",
    "bitwarden-locked.json",
    "bitwarden-locked-argon2.json",
    "aegis-locked.json",
    "proton-authenticator-locked.json",
    "raivo-otp-export.zip",
];

#[test]
fn passwords_wanted_and_wrong() {
    for name in LOCKED {
        assert!(matches!(bring::read(name, &data(name), None, None), Err(Trouble::NeedsPassword)), "{name}");
        assert!(matches!(bring::read(name, &data(name), Some("wrong"), None), Err(Trouble::WrongPassword)), "{name}");
        assert!(matches!(bring::read(name, &data(name), Some(""), None), Err(Trouble::WrongPassword)), "{name}");
    }
}

fn everything() -> Vec<(String, Vec<u8>)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/bring");
    let mut all: Vec<_> =
        std::fs::read_dir(dir).unwrap().map(|f| f.unwrap().file_name().into_string().unwrap()).filter(|n| n != "expected.json").collect();
    all.sort();
    all.into_iter().map(|name| (name.clone(), data(&name))).collect()
}

/// A file that stops early must say so, or at the very least never pass off half a password as a whole one.
#[test]
fn cut_short() {
    let expected: serde_json::Value = serde_json::from_slice(&data("expected.json")).unwrap();
    for (name, bytes) in everything() {
        let password = LOCKED.contains(&name.as_str()).then_some(LOCK);
        let steps = if password.is_some() { 5 } else { 60 };
        for i in 1..steps {
            let end = bytes.len() * i / steps;
            let Ok(found) = bring::read(&name, &bytes[..end], password, None) else { continue };
            assert!(name.ends_with("csv") || name.ends_with("tsv") || name.ends_with("txt") || name.ends_with("pgp"), "{name} at {end}");
            let whole = |l: &Login| {
                expected.as_array().unwrap().iter().any(|e| e["user"] == l.username.as_str() && e["password"] == l.password.as_str())
            };
            for login in found.logins.iter().filter(|l| l.username.starts_with("sam") && l.username.len() == 4) {
                assert!(
                    whole(login)
                        || found.left.iter().any(|l| l.contains("cut short"))
                        || Some(&login.username) == found.logins.last().map(|l| &l.username),
                    "{name} at {end}"
                );
            }
        }
    }
}

/// Small enough to repeat, and random enough for this.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, below: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % below.max(1) as u64) as usize
    }
}

#[test]
fn nonsense_never_panics() {
    // MORE=20 goes on for longer, from somewhere else.
    let more: u64 = std::env::var("MORE").ok().and_then(|n| n.parse().ok()).unwrap_or(1);
    let mut dice = Dice(0x5eed_1234_5678_9abc ^ more.rotate_left(40));
    let files = everything();
    let odd: [&[u8]; 14] = [b"\"", b",", b"\n", b"{", b"[", b"}", b"<Group>", b"\xff", b"\0", b":", b"\\", b"{REF:", b"=", "é".as_bytes()];
    for round in 0..6000 * more {
        let (name, whole) = &files[dice.roll(files.len())];
        let mut bytes = whole.clone();
        for _ in 0..=dice.roll(6) {
            let at = dice.roll(bytes.len());
            match dice.roll(5) {
                0 => bytes[at] = dice.roll(256) as u8,
                1 => bytes[at] ^= 1 << dice.roll(8),
                2 => bytes.truncate(at.max(1)),
                3 => {
                    let piece = odd[dice.roll(odd.len())];
                    bytes.splice(at..at, piece.iter().copied());
                }
                _ => {
                    let end = (at + dice.roll(40)).min(bytes.len());
                    let piece = bytes[at..end].to_vec();
                    let to = dice.roll(bytes.len());
                    bytes.splice(to..to, piece);
                }
            }
        }
        // Unlocking is slow on purpose, so only now and then.
        let password = (!LOCKED.contains(&name.as_str()) || round % 20 == 0).then_some(LOCK);
        let _ = bring::read(name, &bytes, password, None);
    }
    for _ in 0..3000 * more {
        let bytes: Vec<u8> = (0..dice.roll(200)).map(|_| dice.roll(256) as u8).collect();
        let _ = bring::read("", &bytes, Some("x"), None);
        let text: Vec<u8> = (0..dice.roll(200)).map(|_| b"ab1.:,;\"\n\t @/{}[]\\="[dice.roll(19)]).collect();
        let _ = bring::read("", &text, Some("x"), None);
    }
}

#[test]
fn greedy_files_are_refused() {
    let quick = std::time::Instant::now();
    let refused = |bytes: &[u8]| assert!(matches!(bring::read("", bytes, Some("x"), None), Err(Trouble::Unreadable(_))));
    let edit = |name: &str, from: &str, to: &str| {
        let text = String::from_utf8(data(name)).unwrap();
        assert!(text.contains(from), "{name}");
        text.replace(from, to).into_bytes()
    };
    refused(&edit("bitwarden-locked-argon2.json", "\"kdfMemory\": 16", "\"kdfMemory\": 999999999"));
    refused(&edit("bitwarden-locked-argon2.json", "\"kdfIterations\": 2", "\"kdfIterations\": 4000000000"));
    refused(&edit("bitwarden-locked.json", "\"kdfIterations\": 5000", "\"kdfIterations\": 4000000000"));
    refused(&edit("aegis-locked.json", "\"n\": 32768", "\"n\": 1073741824"));
    refused(&edit("aegis-locked.json", "\"p\": 1", "\"p\": 100000"));
    // KeePass: the memory it asks for is after its one-letter name.
    let mut base = data("keepass.kdbx");
    let at = base.windows(6).position(|w| w == b"\x01\0\0\0M\x08").unwrap() + 9;
    base[at..at + 8].copy_from_slice(&(1u64 << 45).to_le_bytes());
    refused(&base);

    refused(&"[".repeat(1 << 20).into_bytes());
    refused(&format!("[{{}}{}]", ",{\"a\":0}".repeat(2 << 20)).into_bytes());
    refused(&format!("{{\"a\":{}", "[".repeat(1 << 20)).into_bytes());
    refused(&format!("<KeePassFile>{}", "<Group>".repeat(1 << 18)).into_bytes());
    refused(&format!("title,username,password\n{}", ",".repeat(10 << 20)).into_bytes());
    refused("a@b.co:x\n".repeat(1 << 20).as_bytes());
    // One line and nothing in it but the ends of cells.
    for cell in [",", "a;", "\"a\"\t"] {
        refused(cell.repeat(4 << 20 >> cell.len().ilog2()).as_bytes());
    }
    // Each code gets compared with all the others.
    refused((0..200_000).map(|i| format!("otpauth://totp/a?secret={}\n", stash::otp::base32_encode(&[&[7; 10][..], &u32::to_be_bytes(i)].concat()))).collect::<String>().as_bytes());
    // A folder inside a folder, each with a name as long as a book, and one entry in the last.
    let deep = format!("<KeePassFile><Root>{}<Entry/>{}</Root></KeePassFile>", format!("<Group><Name>{}</Name>", "é".repeat(9999)).repeat(400), "</Group>".repeat(400));
    assert!(bring::read("", deep.as_bytes(), None, None).is_ok());
    // 200 MB of zeros packs down to a small zip.
    let mut packer = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::fast());
    for _ in 0..200 {
        std::io::Write::write_all(&mut packer, &[b'0'; 1 << 20]).unwrap();
    }
    let packed = packer.finish().unwrap();
    let middle = |out: &mut Vec<u8>| {
        out.extend([20, 0, 0, 0, 8, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        out.extend((packed.len() as u32).to_le_bytes());
        out.extend([0, 0, 0, 0, 5, 0, 0, 0]);
    };
    let mut zip = b"PK\x03\x04".to_vec();
    middle(&mut zip);
    zip.extend(b"a.csv");
    zip.extend(&packed);
    let list = zip.len() as u32;
    zip.extend(b"PK\x01\x02\x14\0");
    middle(&mut zip);
    zip.extend([0; 14]);
    zip.extend(b"a.csv");
    zip.extend(b"PK\x05\x06\0\0\0\0\x01\0\x01\0\0\0\0\0");
    zip.extend(list.to_le_bytes());
    zip.extend([0, 0]);
    refused(&zip);
    assert!(quick.elapsed().as_secs() < 30);
}

/// Written by KeePass 2's own code, with what a real file has in it: borrowed passwords, a bin, keys kept three ways.
#[test]
fn a_file_from_keepass_itself() {
    let bytes = std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/keepass2.kdbx")).unwrap();
    let found = bring::read("Database.kdbx", &bytes, Some(LOCK), None).unwrap();
    let awkward = " a\"b\\c,;\r\n<&amp;>é😀 ";
    assert_eq!((found.logins.len(), found.logins[0].title.as_str(), found.logins[0].password.as_str()), (18, "Google", awkward));
    let same = find(&found, "Same as Google");
    assert_eq!((same.username.as_str(), same.password.as_str()), ("pat@gmail.com", awkward));
    assert_eq!(*find(&found, "Same, lower").password, awkward);
    // A password that's still a pointer isn't a password, and has to be said.
    assert_eq!(*find(&found, "Gone").password, "{REF:P@I:00112233445566778899AABBCCDDEEFF}");
    let lost = |title: &str| format!("{title}: it points at another entry that couldn't be found, so check its password");
    assert_eq!(found.left, ["1 deleted item that was in the bin".into(), lost("Borrowed by name"), lost("Gone")]);
    let codes: Vec<_> = found.codes.iter().map(|c| (c.issuer.as_str(), c.secret.as_str(), c.algorithm, c.digits, c.kind)).collect();
    let half = Kind::Time { period: 30 };
    assert_eq!(
        codes,
        [
            ("GitHub", "GEZDGNBVGY3TQOJQ", Algorithm::Sha256, 8, Kind::Time { period: 60 }),
            ("GitHub", "MFRGGZDFMZTWQ2LK", Algorithm::Sha1, 6, half),
            ("Two keys", "NBSWY3DP", Algorithm::Sha1, 6, half),
            ("Two keys", "MFRGGZDF", Algorithm::Sha1, 6, half),
            // KeePassXC's own way of writing it.
            ("steam (main)", KEY, Algorithm::Sha1, 5, Kind::Steam),
        ]
    );
    // Two logins of the same name each keep their own code.
    let with: Vec<_> = found.links.iter().map(|&(code, login)| (code, found.logins[login].password.as_str())).collect();
    assert_eq!(with, [(0, "pw-github"), (1, "pw-github-old"), (2, "pw-two"), (3, "pw-two"), (4, "pw-steam")]);
}

#[test]
fn small_things_that_went_wrong_once() {
    // An address with a comma in it, next to another.
    let bitwarden = from("folder,favorite,type,name,notes,fields,reprompt,login_uri,login_username,login_password,login_totp\n,,login,A,,,0,\"https://a.com/?x=1,2,https://b.com/,androidapp://c.d\",sam,pw,otpauth://totp/Steam:s?secret=JBSWY3DPEHPK3PXP&digits=5&encoder=steam\n").unwrap();
    assert_eq!((bitwarden.logins[0].url.as_str(), bitwarden.logins[0].notes.as_str()), ("https://a.com/?x=1,2", "Website: https://b.com/\nWebsite: androidapp://c.d"));
    assert_eq!((bitwarden.codes[0].kind, bitwarden.codes[0].digits, bitwarden.left.len()), (Kind::Steam, 5, 0));
    // What was typed on the sign-in page is the password, whatever else 1Password has.
    let one = from(r#"{"accounts":[{"vaults":[{"items":[{"categoryUuid":"001","overview":{"title":"A"},"details":{"password":"old","loginFields":[{"designation":"password","value":"new"}]}},
        {"categoryUuid":"005","overview":{"title":"B"},"details":{"password":"only"}}]}]}]}"#).unwrap();
    assert_eq!((one.logins[0].password.as_str(), one.logins[0].notes.as_str(), one.logins[1].password.as_str()), ("new", "Other password: old", "only"));
    // KeePassXC writes its times into XML as numbers in base64.
    let xml = from("<KeePassFile><Root><Group><Name>Root</Name><Entry><String><Key>Password</Key><Value>x</Value></String><Times><LastModificationTime>AOjl3A4AAAA=</LastModificationTime></Times></Entry></Group></Root></KeePassFile>").unwrap();
    assert_eq!(xml.logins[0].changed, CHANGED);
    // The same name twice: KeePass goes by the last, and the first is kept.
    let entry = |fields: &str| from(&format!("<KeePassFile><Root><Group><Name>Root</Name><Entry>{fields}</Entry></Group></Root></KeePassFile>")).unwrap();
    let twice = entry("<String><Key>Password</Key><Value>old</Value></String><String><Key>Password</Key><Value> new </Value></String>");
    assert_eq!((twice.logins[0].password.as_str(), twice.logins[0].notes.as_str()), (" new ", "Password (before): old"));
    // Which column is which was worked out, so it's worth a look.
    assert_eq!(from("github.com,sam,hunter2\nexample.org,sue,s3cret\n").unwrap().left.len(), 1);
    let old = [b"\x03\xd9\xa2\x9a\x67\xfb\x4b\xb5\x04\0\x02\0".as_slice(), &[0; 200]].concat();
    let Err(Trouble::Unreadable(why)) = bring::read("", &old, Some("x"), None) else { panic!() };
    assert!(why.contains("very old KeePass"));
}

#[test]
fn steam_ma_files() {
    let file = r#"{"shared_secret":"MTIzNDU2Nzg5MDEyMzQ1Njc4OTA=","serial_number":"1","revocation_code":"R00000","uri":"otpauth://totp/Steam:sam?secret=X&issuer=Steam","account_name":"sam","identity_secret":"x","Session":{"SteamID":1}}"#;
    let found = stash::bring::read("1.maFile", file.as_bytes(), None, None).unwrap();
    assert_eq!((found.codes.len(), found.logins.len()), (1, 0));
    assert_eq!((found.codes[0].issuer.as_str(), found.codes[0].name.as_str(), found.codes[0].kind), ("Steam", "sam", Kind::Steam));
    // What else is in there stays there, and that's said without giving any of it away.
    assert!(found.left[0].contains("recovery code") && !found.left[0].contains("R00000"));
    let Err(Trouble::Unreadable(why)) = stash::bring::read("1.maFile", b"q83vEjRWeJCrze8SNFZ4kKvN7xI0VniQq83vEjRWeJA=", None, None) else { panic!() };
    assert!(why.contains("Manage Encryption"));
}

/// What a file adds the first time, it doesn't add again.
#[test]
fn every_kind_of_file_twice() {
    use stash::logins::{self, compare};
    for (name, bytes) in everything() {
        let password = LOCKED.contains(&name.as_str()).then_some(LOCK);
        let Ok(found) = bring::read(&name, &bytes, password, None) else { continue };
        let first = compare(&[], &[], &found);
        let have: Vec<_> = first.new.iter().map(|&i| {
            let l = &found.logins[i];
            logins::Login { id: i.to_string(), title: l.title.clone(), username: l.username.clone(), password: l.password.clone(), url: l.url.clone(), notes: l.notes.clone(), ..Default::default() }
        }).collect();
        let codes: Vec<_> = first.new_codes.iter().map(|&i| found.codes[i].clone()).collect();
        let again = compare(&have, &codes, &found);
        assert!(again.new.is_empty() && again.fuller.is_empty() && again.different.is_empty() && again.new_codes.is_empty(), "{name}: {again:?}");
    }
}

#[test]
fn rows_that_dont_line_up_are_named() {
    // The password was "p,w". With nothing in the last box, the extra comma leaves only an empty cell behind.
    let hand = from("site,user,pass,notes\na.com,sam,p,w,\nb.com,sue,x,\n").unwrap();
    assert_eq!(hand.left, ["a.com: its line had an extra comma or separator, so check its password"]);
    // One at the end of every line is only how some apps write them.
    assert!(from("site,user,pass\na.com,sam,x,\nb.com,sue,y,\n").unwrap().left.is_empty());
}

#[test]
fn times_that_make_no_sense() {
    let enpass = |at: &str| from(&format!(r#"{{"items":[{{"template_type":"login.default","title":"A","updated_at":{at},"fields":[{{"type":"password","value":"pw"}}]}}]}}"#)).unwrap().logins[0].changed;
    assert_eq!([enpass("1700000000"), enpass("18446744073709551615"), enpass("1700000000000")], [CHANGED, 0, 0]);
}

/// 1Password counts from 1970, so a birthday is often less than nothing.
#[test]
fn dates_before_1970() {
    let date = |at: i64| {
        let file = format!(r#"{{"accounts":[{{"vaults":[{{"items":[{{"categoryUuid":"001","overview":{{"title":"Clinic"}},"details":{{"password":"pw","sections":[{{"fields":[{{"id":"a","title":"Born","value":{{"date":{at}}}}}]}}]}}}}]}}]}}]}}"#);
        from(&file).unwrap().logins[0].notes.to_string()
    };
    assert_eq!([date(-150_206_400), date(-1), date(1_706_659_200)], ["Born: 1965-03-29", "Born: 1969-12-31", "Born: 2024-01-31"]);
    // Nonsense is no reason to stop.
    let _ = (date(i64::MIN), date(i64::MAX));
}

#[test]
fn both_halves_of_a_google_export() {
    // Two codes over two pictures, as Google Authenticator splits them.
    let part = |at: u8| {
        let key = [b'a' + at; 10];
        let entry = [&[0x0a, 10][..], &key, &[0x12, 1, b'x'], &[0x20, 1, 0x28, 1, 0x30, 2]].concat();
        let whole = [&[0x0a, entry.len() as u8][..], &entry, &[0x10, 1, 0x18, 2, 0x20, at]].concat();
        let letters = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
        let bits: String = whole.iter().map(|b| format!("{b:08b}")).collect();
        let text: String = bits.as_bytes().chunks(6).map(|c| letters[c.iter().fold(0, |n, b| n << 1 | usize::from(*b == b'1')) << (6 - c.len())] as char).collect();
        format!("otpauth-migration://offline?data={text}\n")
    };
    let one = from(&part(0)).unwrap();
    assert_eq!((one.codes.len(), one.left.len()), (1, 1));
    let both = from(&(part(0) + &part(1))).unwrap();
    assert_eq!((both.codes.len(), both.left), (2, vec![]));
}

/// Only the first makes a group, but none of the others is forgotten, and none has a name made of several.
#[test]
fn in_several_places_at_once() {
    let places = |text: &str| from(text).unwrap().logins.iter().map(|l| (l.folder.clone(), l.notes.to_string())).collect::<Vec<_>>();
    let tags = |cell: &str| places(&format!("Title,Url,Username,Password,OTPAuth,Favorite,Archived,Tags,Notes\nA,a.example.com,sam,pw,,false,false,{cell},\n")).remove(0);
    for cell in ["\"Work,Home/Shared\"", "Work;Home/Shared", "\"{(\n    \"\"Work\"\",\n    \"\"Home/Shared\"\"\n)}\""] {
        assert_eq!(tags(cell), ("Work".into(), "Tags: Home/Shared".into()), "{cell}");
    }
    let csv = "collections,type,name,notes,fields,reprompt,login_uri,login_username,login_password,login_totp\n";
    assert_eq!(places(&format!("{csv}\"Sales, EU,Work\",login,A,,,0,a.example.com,sam,pw,\n")), [("Sales, EU".into(), "Collections: Work".into())]);
    let json = r#"{"encrypted":false,"collections":[{"id":"1","name":"Sales, EU"},{"id":"2","name":"Work"}],"items":[{"type":1,"name":"A","collectionIds":["1","2"],"login":{"username":"sam","password":"pw"}}]}"#;
    assert_eq!(places(json), [("Sales, EU".into(), "Collections: Work".into())]);
}
