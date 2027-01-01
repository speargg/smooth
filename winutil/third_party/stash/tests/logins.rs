use stash::{logins::Login, otp::*, rows::{self, Links}};
use std::collections::BTreeMap;

const STEAM: [&str; 3] = ["PV9M4", "PY4YB", "9N776"];

fn login(title: &str, username: &str, password: &str, url: &str) -> Login {
    Login { id: format!("{title}/{username}"), title: title.into(), username: username.into(), password: password.to_owned().into(), url: url.into(), ..Default::default() }
}

fn logins() -> Vec<Login> {
    vec![
        login("Google", "matt@gmail.com", "pw-personal", "https://accounts.google.com/signin"),
        login("Google", "matt@work.example", "pw-work", "https://google.com"),
        login("GitHub", "sam", "pw-git", "https://github.com/login"),
        login("Netflix", "matt@gmail.com", "pw-netflix é ✓", "netflix.com"),
        login("Bank", "12345", "pw-bank", ""),
    ]
}

fn build(logins: &[Login], accounts: &[Account]) -> Vec<rows::Row> {
    rows::build(logins, accounts, &Links::new(), &BTreeMap::new())
}

#[test]
fn reads_2fas_backups() {
    let plain = include_str!("data/plain.2fas");
    let locked = include_str!("data/locked.2fas");
    assert!(is_2fas(plain) && is_2fas(locked) && !is_2fas("{}") && !is_2fas("otpauth://totp/x?secret=MFRGG"));
    let got = import_2fas(plain, None).unwrap();
    assert_eq!(got.accounts.len(), 4);
    assert_eq!(got.skipped, ["Old: MD5 codes aren't supported."]);
    assert_eq!(got.accounts[0].name, "matt@gmail.com");
    assert_eq!(got.accounts[2].code_at(59), Account::from_key("", "", "GEZDGNBVGY3TQOJQ").unwrap().code_at(59));
    assert_eq!(import_2fas(locked, None).err(), Some(BackupError::NeedsPassword));
    assert_eq!(import_2fas(locked, Some("nope")).err(), Some(BackupError::WrongPassword));
    assert_eq!(import_2fas(locked, Some("phone password")).unwrap().accounts, got.accounts);
}

/// Expected values from pyotp's Steam support.
#[test]
fn steam_codes() {
    let steam = import_2fas(include_str!("data/plain.2fas"), None).unwrap().accounts.pop().unwrap();
    assert_eq!([59, 1111111109, 2000000000].map(|t| steam.code_at(t)), STEAM);
    assert_eq!(parse_uri(&steam.to_uri()).unwrap().code_at(59), STEAM[0]);
}

#[test]
fn passwords_and_codes_find_each_other() {
    let logins = logins();
    let accounts = import_2fas(include_str!("data/plain.2fas"), None).unwrap().accounts;
    let rows = build(&logins, &accounts);
    let find = |name: &str, user: &str| rows.iter().find(|r| r.name == name && r.user == user).unwrap();
    // Two Google accounts: each password gets the code for the same address, and both show it.
    for (user, password, code) in [("matt@gmail.com", "pw-personal", 0), ("matt@work.example", "pw-work", 1)] {
        let row = find("Google", user);
        assert_eq!(*logins[row.login.unwrap()].password, password);
        assert_eq!(row.code, Some(code));
    }
    // One GitHub login and one nameless GitHub code can only belong together.
    assert_eq!(find("GitHub", "sam").code, Some(2));
    assert_eq!(find("Steam", "matt").login, None);
    assert_eq!(rows.len(), 6);

    // With two logins and one unnamed code there's no telling whose it is.
    let unnamed = [Account::from_key("Google", "", "MFRGG").unwrap()];
    let rows = build(&logins, &unnamed);
    assert_eq!(rows.iter().filter(|r| r.name == "Google" && r.login.is_some() && r.code.is_some()).count(), 0);
    // A code for a different person never lands on someone else's password.
    let stranger = [Account::from_key("Netflix", "kate@gmail.com", "MFRGG").unwrap()];
    let rows = build(&logins, &stranger);
    assert_eq!(rows.iter().filter(|r| r.name == "Netflix").count(), 2);
}

#[test]
fn a_chosen_match_beats_a_guess() {
    let logins = logins();
    let accounts = [Account::from_key("Google", "", "MFRGG").unwrap(), Account::from_key("GitHub", "sam", "GEZDG").unwrap()];
    let [google, github] = [accounts[0].id(), accounts[1].id()];
    let with = |links: &Links| rows::pair(&logins, &accounts, links);
    let said = |code: &str, login: Option<&str>| Links::from([(code.to_owned(), login.map(str::to_owned))]);
    assert_eq!(with(&Links::new()), [None, Some(2)]);
    assert_eq!(with(&said(&google, Some("Google/matt@work.example"))), [Some(1), Some(2)]);
    // Kept apart on purpose, even though they match.
    assert_eq!(with(&said(&github, None)), [None, None]);
    // Nobody else gets a login that was given away by hand.
    assert_eq!(with(&said(&google, Some("GitHub/sam"))), [Some(2), None]);
    // The login it was with is gone, so it may be guessed again.
    assert_eq!(with(&said(&github, Some("gone"))), [None, Some(2)]);
    let both = Links::from([(google, Some("Bank/12345".to_owned())), (github, Some("Bank/12345".to_owned()))]);
    assert_eq!(with(&both).iter().flatten().count(), 1, "one login, one code");
}

#[test]
fn likely_matches_come_in_order() {
    let logins = logins();
    let code = |site: &str, user: &str| rows::likely(&logins, &Account::from_key(site, user, "MFRGG").unwrap());
    assert_eq!(code("Google", "matt@work.example"), [1, 0]);
    assert_eq!(code("Google", "matt"), [0, 1]);
    assert_eq!(code("My Netflix", ""), [3]);
    assert!(code("Discord", "matt@gmail.com").is_empty(), "the same address on another site isn't enough");
}

#[test]
fn searching_and_order() {
    let logins = logins();
    let mut uses = BTreeMap::new();
    let rows = rows::build(&logins, &[], &Links::new(), &uses);
    assert_eq!(rows::search(&rows, "goo work").len(), 1);
    assert_eq!(rows::search(&rows, "").len(), rows.len());
    assert!(rows::search(&rows, "zzz").is_empty());
    uses.insert(rows.iter().find(|r| r.name == "Netflix").unwrap().ids[0].clone(), 3);
    assert_eq!(rows::build(&logins, &[], &Links::new(), &uses)[0].name, "Netflix");
}

/// A sample published with another 2FAS tool. Not shipped here because of its licence.
#[test]
fn someone_elses_2fas_backup() {
    let Ok(text) = std::fs::read_to_string("../ref/2fas-backup-decryptor/test/encrypted_test.2fas") else { return };
    let got = import_2fas(&text, Some("example.com")).unwrap();
    assert_eq!((got.accounts.len(), got.skipped.len()), (5, 0), "{:?}", got.skipped);
}

#[test]
fn ente_exports() {
    let locked = include_str!("data/ente-locked.json");
    assert!(is_backup(locked) && !is_2fas(locked));
    assert_eq!(import_backup(locked, None).err(), Some(BackupError::NeedsPassword));
    assert_eq!(import_backup(locked, Some("wrong")).err(), Some(BackupError::WrongPassword));
    let opened = import_backup(locked, Some("export password")).unwrap();
    let plain = import_text(include_str!("data/ente-plain.txt")).unwrap();
    for got in [&opened, &plain] {
        assert_eq!(got.accounts.len(), 3, "the bin is left out");
        assert!(got.skipped.is_empty());
        let names: Vec<_> = got.accounts.iter().map(|a| (a.issuer.as_str(), a.name.as_str())).collect();
        assert_eq!(names, [("Google", "matt@gmail.com"), ("AT&T", "sam#1"), ("Steam", "matt")]);
        assert_eq!(got.accounts[0].code_at(59), "287082");
        assert_eq!((got.accounts[1].digits, got.accounts[1].algorithm), (8, Algorithm::Sha256));
        assert_eq!(got.accounts[2].kind, Kind::Steam);
    }
    for extra in 0..17 {
        let text = std::fs::read_to_string(format!("tests/data/ente-pad-{extra}.json")).unwrap();
        assert_eq!(import_backup(&text, Some("export password")).unwrap().accounts.len(), 1, "{extra}");
        let damaged = text.replacen("\"encryptedData\": \"", "\"encryptedData\": \"AAAA", 1);
        assert!(import_backup(&damaged, Some("export password")).is_err());
    }
}

/// With the settings Ente really uses. Made by `make_ente.py <file>`; skipped when it isn't there.
#[test]
fn full_strength_ente_export() {
    let Ok(text) = std::fs::read_to_string("../ref/ente-full.json") else { return };
    assert_eq!(import_backup(&text, Some("export password")).unwrap().accounts.len(), 3);
}

#[test]
fn blanks_from_other_apps() {
    let code = |site: &str, user: &str| Account::from_key(site, user, "MFRGG").unwrap();
    let rows = build(&[], &[code("Unknown", "Shop (sam@work.example)"), code("Thing", "undefined"), code("unknown", ""), code("Unknown", "Just this")]);
    let names: Vec<_> = rows.iter().map(|r| (r.name.as_str(), r.user.as_str())).collect();
    assert_eq!(names, [("Just this", ""), ("Shop", "sam@work.example"), ("Thing", ""), ("unknown", "")]);
}

#[test]
fn gmail_goes_without_saying() {
    let code = |site: &str, user: &str| Account::from_key(site, user, "MFRGG").unwrap();
    let accounts = [
        code("Google", "sam@gmail.com"), code("Google", "Sam@GMAIL.com "), code("Google", "sam@work.example"), code("Zed", "@gmail.com"),
        code("Forum", "kit"), code("Forum", "kit@gmail.com"), code("Café", "é"),
    ];
    let rows = build(&[], &accounts);
    let shown = |user: &str| rows.iter().find(|r| r.user == user).unwrap().shown.as_str();
    assert_eq!(shown("sam@gmail.com"), "sam");
    assert_eq!(shown("Sam@GMAIL.com"), "Sam");
    assert_eq!(shown("sam@work.example"), "sam@work.example");
    assert_eq!(shown("@gmail.com"), "@gmail.com");
    // Two accounts that would look the same keep their full names.
    assert_eq!((shown("kit"), shown("kit@gmail.com")), ("kit", "kit@gmail.com"));
    assert_eq!(rows::search(&rows, "sam@gmail").len(), 2, "still found by the whole address");
}

#[test]
fn groups_are_found_by_name() {
    use stash::groups::{self, Group};
    let named = |names: &[&str]| names.iter().map(|n| Group { name: (*n).into(), ..Default::default() }).collect::<Vec<_>>();
    let groups = named(&["Work", "Game", "Games", "Dad's stuff"]);
    assert_eq!(groups::typed(&groups, "work"), Some(0));
    assert_eq!(groups::typed(&groups, " WORK "), Some(0));
    assert_eq!(groups::typed(&groups, "wor"), None);
    assert_eq!(groups::typed(&groups, "workk"), None);
    // "Game" might be on its way to "Games", so it waits for a space.
    assert_eq!(groups::typed(&groups, "game"), None);
    assert_eq!(groups::typed(&groups, "game "), Some(1));
    assert_eq!(groups::typed(&groups, "games"), Some(2));
    assert_eq!(groups::typed(&groups, "dad's stuff"), Some(3));
    assert_eq!(groups::typed(&groups, ""), None);
    assert_eq!(groups::typed(&named(&["", "A"]), " "), None);
    assert_eq!(groups::hints(&groups, "ga"), [1, 2]);
    assert!(groups::hints(&groups, "g").is_empty());
    assert!(groups::taken(&groups, "work", None) && !groups::taken(&groups, "work", Some(0)));
}

#[test]
fn groups_keep_their_logins() {
    use stash::groups::{self, Group};
    let logins = logins();
    let mut accounts = import_2fas(include_str!("data/plain.2fas"), None).unwrap().accounts;
    let rows = build(&logins, &accounts);
    let mut work = Group::default();
    let github = rows.iter().find(|r| r.name == "GitHub").unwrap();
    work.set(github, true);
    assert_eq!(rows.iter().filter(|r| work.has(r)).count(), 1);
    // Still there with passwords locked, and after the code is renamed.
    accounts.iter_mut().find(|a| a.issuer == "GitHub").unwrap().issuer = "Octocat".into();
    let locked = build(&[], &accounts);
    let in_it: Vec<_> = locked.iter().filter(|r| work.has(r)).map(|r| r.name.as_str()).collect();
    assert_eq!(in_it, ["Octocat"]);
    work.set(github, false);
    assert!(work.members.is_empty());

    let found = groups::suggest(&rows, &[]);
    let names: Vec<_> = found.iter().map(|g| g.name.as_str()).collect();
    assert_eq!(names, ["Games", "Work", "Email", "Watching"]);
    // What's already sorted is left alone.
    assert!(groups::suggest(&rows, &found).is_empty());
    // Colours that are taken already are left alone while there are others.
    let mine = [groups::Group { name: "Mine".into(), colour: found[0].colour, ..Default::default() }];
    let beside = groups::suggest(&rows, &mine);
    assert_eq!(beside.len(), found.len());
    assert!(beside.iter().all(|g| g.colour != mine[0].colour));
    assert!((0..beside.len()).all(|i| beside[..i].iter().all(|g| g.colour != beside[i].colour)));
}

/// KeePass files often have the same login twice. What's done to one row must never happen to the other.
#[test]
fn twins_are_told_apart() {
    let mut logins = vec![login("GitHub", "sam", "old", "https://github.com"), login("GitHub", "sam", "new", "https://github.com")];
    (logins[0].id, logins[1].id) = ("first".into(), "second".into());
    let accounts = [Account::from_key("GitHub", "sam", "MFRGG").unwrap(), Account::from_key("GitHub", "sam", "NBSWY3DP").unwrap()];
    let rows = build(&logins, &accounts);
    assert_eq!(rows.len(), 4);
    let keys: std::collections::BTreeSet<_> = rows.iter().map(|r| r.key()).collect();
    assert_eq!(keys.len(), 4);
    // The same row has the same name for itself once a code has joined it.
    let joined = rows::build(&logins, &accounts, &Links::from([(accounts[0].id(), Some("second".into()))]), &BTreeMap::new());
    assert!(joined.iter().any(|r| r.key() == "second" && r.login == Some(1) && r.code == Some(0)));
}

#[test]
fn a_code_stays_away_from_someone_elses_login() {
    let mine = |user: &str, code: &str| rows::pair(&[login("GitHub", user, "pw", "")], &[Account::from_key("GitHub", code, "MFRGG").unwrap()], &Links::new())[0].is_some();
    assert!(mine("sam", "Sam") && mine("sam", "") && mine("", "sam") && mine("sam@example.com", "sam"));
    assert!(!mine("sam", "kate") && !mine("sam@example.com", "kate@example.com"));
}

/// A KeePass file brought into a store that has codes from Ente already.
#[test]
fn codes_meet_logins_from_keepass() {
    use stash::{bring, logins};
    let found = bring::read("Database.kdbx", include_bytes!("data/keepass2.kdbx"), Some("correct horse"), None).unwrap();
    let logins: Vec<Login> = found.logins.iter().enumerate().map(|(i, l)| Login { id: i.to_string(), title: l.title.clone(), username: l.username.clone(), password: l.password.clone(), url: l.url.clone(), ..Default::default() }).collect();
    let names = [
        ("Google", "pat@gmail.com", Some("pw-google")), ("Google", "pat@work.example", Some("pw-google-work")), ("Google", "pat.old@gmail.com", None), ("Google", "", None),
        ("Microsoft", "pat@outlook.com", Some("pw-ms")), ("Microsoft", "pat@work.example", Some("pw-ms-work")), ("Microsoft", "", None),
        // The same account twice, one of them no longer working. Neither says which.
        ("Discord", "kit", None), ("Discord", "kit", None), ("Discord", "kitalt@gmail.com", None),
        // An address here and a name there, but there's only one of each.
        ("PayPal", "pat@gmail.com", Some("pw-paypal")), ("Meta", "pat@gmail.com", None), ("Steam", "kit", Some("pw-steam")), ("accounts.google.com", "", None), ("GitHub", "kit", None),
        ("Cloudflare", "pat@gmail.com", None), ("Unknown", "Shop (sam)", None),
    ];
    let mut codes: Vec<Account> = names.iter().enumerate().map(|(i, (site, user, _))| Account::from_key(site, user, &format!("MFRGG{}", base32_encode(&[i as u8, 9]))).unwrap()).collect();
    let partner = rows::pair(&logins, &codes, &Links::new());
    for ((site, user, wanted), partner) in names.iter().zip(partner) {
        let got = partner.map(|i| logins[i].password.as_str());
        assert_eq!(got.map(|p| if p.starts_with(' ') { "pw-google" } else { p }), *wanted, "{site} {user}");
    }
    // What can't be told apart is offered, likeliest first.
    let likely = |at: usize| rows::likely(&logins, &codes[at]).into_iter().map(|i| logins[i].username.as_str()).collect::<Vec<_>>();
    assert_eq!((likely(7), likely(9), likely(13).len()), (vec!["kit", "kitalt"], vec!["kitalt", "kit"], 3));
    // The file knows whose its own codes are, even when two logins look the same.
    let places: Vec<Option<String>> = logins.iter().map(|l| Some(l.id.clone())).collect();
    let from = codes.len();
    codes.extend(found.codes.iter().cloned());
    let partner = rows::pair(&logins, &codes, &logins::joined(&found, &places));
    let with = |at: usize| partner[from + at].map(|i| logins[i].password.as_str());
    assert_eq!([with(0), with(1), with(2), with(4)], [Some("pw-github"), Some("pw-github-old"), Some("pw-two"), Some("pw-steam")]);
}

#[test]
fn one_account_with_several_names() {
    let paired = |title: &str, user: &str, url: &str, site: &str, who: &str| rows::pair(&[login(title, user, "pw", url)], &[Account::from_key(site, who, "MFRGG").unwrap()], &Links::new())[0].is_some();
    for (title, site) in [("Gmail", "Google"), ("YouTube", "Google"), ("Google", "gmail"), ("Gmail (work)", "Google"), ("Hotmail", "Microsoft"), ("Office 365", "Microsoft"), ("Protonmail", "Proton"), ("Twitter", "X"), ("iCloud", "Apple ID"), ("Facebook", "Meta"), ("Origin", "EA"), ("EpicGames", "Epic Games")] {
        assert!(paired(title, "pat@example.com", "", site, "Pat@example.com"), "{title} {site}");
        // Without the very same address it's a guess, except where the names are the same.
        assert!(title == "EpicGames" || !(paired(title, "pat@example.com", "", site, "") || paired(title, "pat@example.com", "", site, "kim@example.com") || paired(title, "pat", "", site, "pat")), "{title} {site}");
    }
    assert!(paired("My mail", "pat@example.com", "https://mail.google.com/", "Gmail", "pat@example.com"));
    assert!(!paired("Metamask", "pat@example.com", "", "Meta", "pat@example.com") && !paired("Xero", "pat@example.com", "", "X", "pat@example.com"));
    // Two that would do: the closer name gets it, and with none closer nobody does.
    let code = [Account::from_key("Google", "pat@gmail.com", "MFRGG").unwrap()];
    let with = |titles: [&str; 2]| rows::pair(&titles.map(|t| login(t, "pat@gmail.com", "pw", "")), &code, &Links::new())[0];
    assert_eq!((with(["Gmail", "Google"]), with(["Gmail", "YouTube"])), (Some(1), None));
    // It's offered all the same.
    assert_eq!(rows::likely(&[login("Shop", "", "", ""), login("Gmail", "pat@gmail.com", "", "")], &code[0]), [1]);
}

#[test]
fn only_what_is_sure_is_ticked() {
    let code = |site: &str, user: &str, key: &str| Account::from_key(site, user, key).unwrap();
    let one = |title: &str, user: &str, password: &str, site: &str, who: &str| rows::sure(&[login(title, user, password, "")], &[code(site, who, "MFRGG")], 0, 0);
    assert!(one("Gmail", "pat@gmail.com", "pw", "Google", "pat") && one("Shop", "", "pw", "Shop", "pat") && one("Shop", "pat", "pw", "shop", "") && one("Gmail", "", "pw", "Google", ""));
    // Names that are only near, someone else, and an address next to a name.
    assert!(!one("Big Markets", "", "pw", "markets", "") && !one("Foobar", "pat", "pw", "foo", "pat") && !one("Shop", "pat", "pw", "Shop", "kim") && !one("Shop", "pat", "pw", "Shop", "kim@example.com"));
    // A long secret without a username is an API key, not a login. It isn't joined by itself either.
    let long = "k".repeat(64);
    assert!(!one("Shop", "", &long, "Shop", "") && one("Shop", "pat", &long, "Shop", "pat"));
    assert_eq!(rows::pair(&[login("Shop", "", &long, "")], &[code("Shop", "", "MFRGG")], &Links::new()), [None]);
    // Two codes for one login, or two logins for one code: no guessing, not even when one of the codes was kept apart.
    let (twice, once) = ([code("Shop", "", "MFRGG"), code("Shop", "", "NBSWY3DP")], [login("Shop", "", "pw", "")]);
    assert_eq!(rows::pair(&once, &twice, &Links::new()), [None, None]);
    assert_eq!(rows::pair(&once, &twice, &Links::from([(twice[0].id(), None)])), [None, None]);
    assert!(!rows::sure(&once, &twice, 0, 0) && !rows::sure(&once, &twice, 1, 0));
    assert!(!rows::sure(&[login("Shop", "", "pw", ""), login("Shop", "pat", "pw", "")], &twice[..1], 0, 0));
    let same = [code("Shop", "pat", "MFRGG"), code("Shop", "pat", "NBSWY3DP")];
    assert!(!rows::sure(&[login("Shop", "pat", "pw", "")], &same, 0, 0));
}

#[test]
fn what_matches_best_comes_first() {
    let logins = [
        login("Alpha", "pat@gmail.com", "", ""), login("Bravo", "foo@gmail.com", "", ""), login("Old Gmail", "kim", "", ""), login("Gmail", "foo@gmail.com", "", ""),
        login("Foo shop", "pat@gmail.com", "", ""), login("Gmail", "pat@gmail.com", "", ""), login("Zulu", "gmailer", "", ""),
    ];
    // The order they're in without a search is by name, and that's kept among equals.
    let rows = build(&logins, &[]);
    let found = |typed: &str| rows::search(&rows, typed).iter().map(|r| format!("{}/{}", r.name, r.shown)).collect::<Vec<_>>();
    assert_eq!(found("gmail"), ["Gmail/foo", "Gmail/pat", "Old Gmail/kim", "Zulu/gmailer", "Alpha/pat", "Bravo/foo", "Foo shop/pat"]);
    assert_eq!(found("gmail foo"), ["Gmail/foo", "Foo shop/pat", "Bravo/foo"]);
    assert_eq!(found("foo"), ["Foo shop/pat", "Bravo/foo", "Gmail/foo"]);
    assert_eq!(found("pat@gmail"), ["Alpha/pat", "Foo shop/pat", "Gmail/pat"]);
}

#[test]
fn steams_own_links() {
    let link = |site: &str, more: &str| parse_uri(&format!("otpauth://totp/{site}:sam?secret=GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ{more}")).unwrap();
    // They don't say that the codes are different.
    assert_eq!((link("Steam", "&issuer=Steam").kind, link("Steam", "").digits), (Kind::Steam, 5));
    assert_eq!((link("SteamDB", "").digits, link("Steam", "&digits=6").digits), (6, 6));
}

#[test]
fn steam_keys_however_they_come() {
    use stash::otp::Account;
    // The same made-up key as Steam writes it, as an ordinary key, and in Steam's own kind of link.
    let (plain, shared) = ("GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ", "MTIzNDU2Nzg5MDEyMzQ1Njc4OTA=");
    let one = Account::typed("Steam", "sam", shared).unwrap();
    for (site, key) in [("steam (main)", plain.to_owned()), ("My games", format!(" \"{shared}\" ")), ("Whatever", format!("steam://{plain}"))] {
        let other = Account::typed(site, "sam", &key).unwrap();
        assert_eq!((other.kind, other.digits, other.code_at(59)), (Kind::Steam, 5, one.code_at(59)));
    }
    assert_eq!(Account::typed("SteamDB", "sam", plain).unwrap().digits, 6);
    assert!(Account::typed("Steam", "sam", "not a key!").unwrap_err().contains("shared_secret"));
}

/// Someone with thousands of logins and hundreds of codes mustn't wait for the list each time something is saved.
#[test]
fn thousands_of_logins_are_quick() {
    let logins: Vec<Login> = (0..5_000).map(|i| login(&format!("Site {i}"), "sam@example.com", "pw", &format!("https://www.site{i}.example/login"))).collect();
    let codes: Vec<Account> = (0..600u16).map(|i| {
        let user = if i % 2 == 0 { "sam@example.com" } else { "sam@example.org" };
        Account::from_key(&format!("Site {}", i * 7), user, &format!("MFRGG{}", base32_encode(&i.to_be_bytes()))).unwrap()
    }).collect();
    let start = std::time::Instant::now();
    let rows = build(&logins, &codes);
    assert_eq!(rows.iter().filter(|r| r.login.is_some() && r.code.is_some()).count(), 300);
    assert_eq!(rows::search(&rows, "site 4999 sam@example.com").len(), 1);
    let known = rows::Known::of(&logins, &codes);
    for a in 0..codes.len() {
        assert!(known.likely(&codes[a]).contains(&(a * 7)));
        assert_eq!(known.sure(a, a * 7), a % 2 == 0);
    }
    assert!(start.elapsed().as_secs() < 15, "{:?}", start.elapsed());
}

#[test]
fn a_code_that_names_no_site_is_not_sure() {
    // Only an address: it could be for anything, and this one isn't even the same person's.
    let code = |name: &str| [Account::from_key("", name, "MFRGG").unwrap()];
    for (login, name) in [(login("Google", "kim@gmail.com", "pw", ""), "pat@gmail.com"), (login("Outlook", "kim@outlook.com", "pw", "https://outlook.live.com"), "pat@outlook.com"), (login("GitHub", "kim", "pw", "https://github.com"), "github@example.com")] {
        assert!(!rows::sure(std::slice::from_ref(&login), &code(name), 0, 0), "{} {name}", login.title);
        assert_eq!(rows::pair(std::slice::from_ref(&login), &code(name), &Links::new()), [None], "{} {name}", login.title);
    }
}

#[test]
fn addresses_and_their_endings() {
    let paired = |url: &str, site: &str| rows::pair(&[login("Something else", "pat@example.com", "pw", url)], &[Account::from_key(site, "pat@example.com", "MFRGG").unwrap()], &Links::new())[0].is_some();
    for (url, site) in [("https://www.example.co.uk/in", "Example"), ("https://login.example.com.au:8443", "Example"), ("https://api.id.me/en", "ID"), ("https://login.realme.govt.nz", "RealMe"), ("https://www.impots.gouv.fr", "Impots"), ("https://bank.example.or.jp", "Example"), ("https://sam.id.au", "Sam"), ("https://example.net.nz", "Example")] {
        assert!(paired(url, site), "{url} {site}");
    }
    for url in ["https://evil-example.com", "https://example.com.evil.net", "https://examples.com", "https://evil.net/example.com", "https://example.com@evil.net", "https://evil.net?x=example.com", "https://co.uk", ""] {
        assert!(!paired(url, "Example"), "{url}");
    }
    // A longer number is another one.
    let numbered = |title: &str, code: &str| rows::pair(&[login(title, "", "pw", "")], &[Account::from_key(code, "", "MFRGG").unwrap()], &Links::new())[0].is_some();
    assert!(!numbered("Server 10", "Server 1") && numbered("Server 1", "server1") && numbered("Server 1 (old)", "Server 1") && numbered("Steam 2", "Steam"));
    // What people put on someone else's servers isn't an account there.
    for (url, site) in [("https://sam.github.io/blog", "GitHub"), ("https://my-shop.vercel.app", "Vercel"), ("https://sam.netlify.app", "Netlify")] {
        assert!(!paired(url, site), "{url} {site}");
    }
    assert!(paired("https://gist.github.com", "GitHub") && paired("https://vercel.com/login", "Vercel"));
}
