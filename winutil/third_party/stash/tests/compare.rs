//! What an import would add, and the table that can be exported.

use stash::{bring, logins::*, otp::*, rows::Links};
use zeroize::Zeroizing;

fn here(title: &str, url: &str, username: &str, password: &str) -> Login {
    Login { id: title.into(), title: title.into(), url: url.into(), username: username.into(), password: Zeroizing::new(password.into()), ..Default::default() }
}

fn coming(title: &str, url: &str, username: &str, password: &str) -> bring::Login {
    bring::Login { title: title.into(), url: url.into(), username: username.into(), password: Zeroizing::new(password.into()), ..Default::default() }
}

fn noted(mut login: bring::Login, notes: &str) -> bring::Login {
    login.notes = Zeroizing::new(notes.into());
    login
}

fn check(have: &[Login], logins: Vec<bring::Login>) -> Compared {
    let count = logins.len();
    let out = compare(have, &[], &bring::Found { logins, ..Default::default() });
    assert_eq!(out.new.len() + out.same + out.fuller.len() + out.different.len(), count, "every login is accounted for");
    out
}

/// What became of a single login: new, same, fuller or different.
fn fate(have: &Login, login: bring::Login) -> &'static str {
    let out = check(std::slice::from_ref(have), vec![login]);
    match (out.new.len(), out.same, out.fuller.len(), out.different.len()) {
        (1, 0, 0, 0) => "new",
        (0, 1, 0, 0) => "same",
        (0, 0, 1, 0) => "fuller",
        _ => "different",
    }
}

#[test]
fn one_login_against_one() {
    let github = here("GitHub", "https://github.com/login", "sam", "pw");
    for (at, (login, expected)) in [
        (coming("GitHub", "https://github.com/login", "sam", "pw"), "same"),
        (coming(" github ", "http://www.GitHub.com", "Sam ", "pw"), "same"),
        (coming("github.com", "https://github.com/", "sam", "pw"), "same"),
        (coming("", "https://github.com:443/", "sam", "pw"), "same"),
        (coming("GitHub", "", "sam", "pw"), "same"),
        (coming("GitHub", "https://github.com", "sam", ""), "same"),
        (coming("GitHub", "https://github.com", "sam", "PW"), "different"),
        (coming("github.com", "https://github.com", "sam", "pw "), "different"),
        (coming("GitHub", "", "sam", "other"), "different"),
        (coming("GitHub", "https://github.com", "kate", "pw"), "new"),
        (coming("GitHub", "https://github.com", "", "pw"), "new"),
        (coming("GitHub", "https://gist.github.com", "sam", "pw"), "new"),
        (coming("GitLab", "", "sam", "pw"), "new"),
        (noted(coming("GitHub", "https://github.com", "sam", "pw"), "recovery: 123"), "fuller"),
        (noted(coming("GitHub", "https://github.com", "sam", "pw"), " \n "), "same"),
    ].into_iter().enumerate() {
        assert_eq!(fate(&github, login), expected, "number {at}");
    }
}

#[test]
fn different_things_on_one_machine() {
    let router = here("Router", "http://192.168.1.1", "admin", "admin");
    assert_eq!(fate(&here("", "http://[fd00::1]", "admin", "admin"), coming("", "http://[fd00::2]/", "admin", "admin")), "new");
    assert_eq!(fate(&here("", "http://[fd00::1]:80", "admin", "admin"), coming("", "http://[FD00::1]/", "admin", "admin")), "same");
    assert_eq!(fate(&router, coming("Router", "http://192.168.1.1/", "admin", "admin")), "same");
    assert_eq!(fate(&router, coming("192.168.1.1", "http://192.168.1.1/", "admin", "admin")), "same");
    assert_eq!(fate(&router, coming("NAS", "http://192.168.1.1", "admin", "admin")), "new");
    assert_eq!(fate(&router, coming("192.168.1.1", "http://192.168.1.1:5000", "admin", "admin")), "new");
    assert_eq!(fate(&here("AWS live", "https://signin.aws.amazon.com", "ops", "a"), coming("AWS test", "https://signin.aws.amazon.com", "ops", "b")), "new");
}

#[test]
fn logins_without_a_name_or_site() {
    let bare = here("", "", "sam", "pw");
    assert_eq!(fate(&bare, coming("", "", "sam", "pw")), "same");
    assert_eq!(fate(&bare, coming("", "", "sam", "other")), "new");
    assert_eq!(fate(&bare, coming("", "", "sam", "")), "new");
    assert_eq!(fate(&bare, coming("", "https://example.com", "sam", "pw")), "fuller");
    assert_eq!(fate(&here("", "", "", "a"), coming("", "", "", "b")), "new");
}

#[test]
fn blanks_are_filled_and_nothing_is_replaced() {
    let mut mine = here("GitHub", "", "sam", "");
    mine.notes = Zeroizing::new("mine".into());
    let theirs = noted(coming("GitHub", "https://github.com", "sam", "pw"), "line one\r\nline two\r\n");
    assert_eq!(fate(&mine, coming("GitHub", "", "sam", "pw")), "fuller");
    assert_eq!(check(&[mine.clone()], vec![coming("GitHub", "https://github.com", "sam", "pw")]).fuller, [(0, 0)]);
    mine.fill(&theirs, 7);
    assert_eq!((mine.url.as_str(), mine.password.as_str(), mine.changed), ("https://github.com", "pw", 7));
    assert_eq!(mine.notes.as_str(), "mine\n\nline one\r\nline two");
    // Everything's here now, whatever line endings the next export has, and filling again changes nothing.
    assert_eq!(fate(&mine, noted(coming("GitHub", "https://github.com", "sam", "pw"), "line one\nline two")), "same");
    let before = mine.clone();
    mine.fill(&theirs, 8);
    mine.fill(&noted(coming("Other", "https://other.example", "sam", "other"), "mine"), 9);
    assert!(mine == before);
}

/// The import has the password that's here and an older one. Offering the older one would undo a change.
#[test]
fn a_login_that_is_already_right_is_left_alone() {
    let have = [here("GitHub", "https://github.com", "sam", "current")];
    let both = vec![coming("GitHub", "https://github.com", "sam", "older"), coming("GitHub", "https://github.com", "sam", "current")];
    assert_eq!(check(&have, both), Compared { new: vec![0], same: 1, ..Default::default() });
    // Two other passwords for one login: the second can't go in the same place.
    let out = check(&have, vec![coming("GitHub", "https://github.com", "sam", "a"), coming("GitHub", "https://github.com", "sam", "b")]);
    assert_eq!((out.different, out.new), (vec![(0, 0)], vec![1]));
}

#[test]
fn the_same_thing_twice_in_a_file() {
    let one = || coming("GitHub", "https://github.com", "sam", "pw");
    assert_eq!(check(&[], vec![one(), one(), one()]), Compared { new: vec![0], same: 2, ..Default::default() });
    // Also when it's here with another password, where the second used to be added as well.
    let have = [here("GitHub", "https://github.com", "sam", "other")];
    assert_eq!(check(&have, vec![one(), one()]), Compared { different: vec![(0, 0)], same: 1, ..Default::default() });
    // Not the same if there's more in one of them.
    assert_eq!(check(&[], vec![one(), noted(one(), "a note")]).new, [0, 1]);
}

#[test]
fn nothing_is_guessed() {
    let have = [here("Google", "https://accounts.google.com", "sam", "a"), here("Google", "https://accounts.google.com", "sam", "b")];
    assert_eq!(check(&have, vec![coming("Google", "https://accounts.google.com", "sam", "c")]).new, [0]);
    assert_eq!(check(&have, vec![coming("Google", "https://accounts.google.com", "sam", "b")]).same, 1);
    // The name settles it when only one has it.
    let have = [here("Example", "https://example.com", "sam", "a"), here("Second shop", "https://example.com", "sam", "b")];
    assert_eq!(check(&have, vec![coming("Second shop", "https://example.com", "sam", "c")]).different, [(0, 1)]);
}

/// Bringing in the same file again loses nothing, and by the third time there's nothing left to add.
#[test]
fn importing_again() {
    let file = || {
        vec![
            coming("GitHub", "https://github.com", "sam", "pw"), coming("github.com", "https://github.com", "sam", "pw2"), noted(coming("Bank", "", "", "1234"), "PIN"),
            coming("", "", "", "x"), coming("", "", "", "y"), coming("NAS", "http://10.0.0.2:5000", "admin", "admin"), coming("Router", "http://10.0.0.2", "admin", "admin"),
            noted(coming("GitHub", "https://github.com", "sam", "pw"), "codes"), coming("Empty", "https://empty.example", "sam", ""),
        ]
    };
    let mut have = vec![here("GitHub", "", "sam", "pw")];
    let mut bring_in = || {
        let (out, file) = (check(&have, file()), file());
        for &(i, at) in &out.fuller {
            have[at].fill(&file[i], 1);
        }
        for &(i, at) in &out.different {
            have[at].set_password(file[i].password.clone(), 1);
            have[at].fill(&file[i], 1);
        }
        for &i in &out.new {
            let mut login = Login { id: i.to_string(), username: file[i].username.clone(), ..Default::default() };
            login.fill(&file[i], 1);
            have.push(login);
        }
        for login in &file {
            let kept = |h: &Login| h.password == login.password || h.earlier.iter().any(|e| e.password == login.password);
            assert!(have.iter().any(|h| kept(h) && h.notes.contains(login.notes.as_str())), "{} went missing", login.title);
        }
        out
    };
    assert!(bring_in().same < file().len());
    bring_in();
    assert_eq!(bring_in(), Compared { same: file().len(), ..Default::default() });
}

#[test]
fn big_imports_are_quick() {
    let many: Vec<_> = (0..5_000).map(|i| here(&format!("Site {i}"), &format!("https://site{i}.example"), "sam@example.com", "pw")).collect();
    let start = std::time::Instant::now();
    let out = check(&many, (0..5_000).map(|i| coming(&many[i].title, &many[i].url, "sam@example.com", if i % 2 == 0 { "pw" } else { "new" })).collect());
    assert_eq!((out.same, out.different.len()), (2_500, 2_500));
    assert!(start.elapsed().as_secs() < 5, "{:?}", start.elapsed());
}

#[test]
fn codes() {
    let code = |secret: &str, kind: Kind, digits: u32| {
        let mut account = Account::from_key("Site", "sam", secret).unwrap();
        (account.kind, account.digits) = (kind, digits);
        account
    };
    let time = Kind::Time { period: 30 };
    let have = [code("MFRGG", time, 6), code("NBSWY3DP", Kind::Counter { next: 5 }, 6)];
    let renamed = Account::from_key("Other name", "", "MFRGG").unwrap();
    let codes = vec![
        renamed, code("MFRGG", time, 8), code("GEZDGNBV", time, 6), code("GEZDGNBV", time, 6),
        code("NBSWY3DP", Kind::Counter { next: 4 }, 6), code("NBSWY3DP", Kind::Counter { next: 9 }, 6),
    ];
    let out = compare(&[], &have, &bring::Found { codes, ..Default::default() });
    assert_eq!((out.new_codes, out.same_codes), (vec![1, 2, 5], 3));
}

#[test]
fn changing_a_password_keeps_the_last_few() {
    let mut login = here("a", "", "", "");
    login.set_password(Zeroizing::new("0".into()), 1);
    assert!(login.earlier.is_empty(), "there was nothing to keep");
    login.set_password(Zeroizing::new("0".into()), 2);
    assert_eq!(login.changed, 1);
    for i in 1..9 {
        login.set_password(Zeroizing::new(i.to_string()), 10 + i);
    }
    assert_eq!(login.earlier.iter().map(|e| (e.password.as_str(), e.until)).collect::<Vec<_>>(), [("7", 18), ("6", 17), ("5", 16), ("4", 15), ("3", 14)]);
    let ids: std::collections::HashSet<_> = (0..100).map(|_| Login::new_id().unwrap()).collect();
    assert!(ids.len() == 100 && ids.iter().all(|id| id.len() == 32));
}

/// A plain reading of RFC 4180, to see that every cell comes back as it was.
fn cells(csv: &str) -> Vec<Vec<String>> {
    let (mut rows, mut row, mut cell, mut quoted) = (Vec::new(), Vec::new(), String::new(), false);
    let mut chars = csv.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => cell.push(chars.next().unwrap()),
            '"' => quoted = !quoted,
            ',' if !quoted => row.push(std::mem::take(&mut cell)),
            '\r' if !quoted => {}
            '\n' if !quoted => {
                row.push(std::mem::take(&mut cell));
                rows.push(std::mem::take(&mut row));
            }
            c => cell.push(c),
        }
    }
    assert!(!quoted && cell.is_empty() && row.is_empty());
    rows
}

#[test]
fn exported_table() {
    let mut awkward = here("a,b", "https://example.com/?q=\"x\"", " spaced ", "\"\",\r\n=cmd|' /C calc'!A0\té✓\"");
    awkward.notes = Zeroizing::new("one\ntwo\r\n\"three\"".into());
    let logins = [here("GitHub", "https://github.com", "sam", "pw"), awkward.clone(), here("", "", "", "")];
    let accounts = [Account::from_key("GitHub", "sam", "MFRGG").unwrap(), Account::from_key("Lone, \"shop\"", "kate", "NBSWY3DP").unwrap()];
    let csv = to_csv(&logins, &accounts, &Links::new());
    // Coming back in, it's called what it is.
    assert_eq!(bring::read("some name.csv", csv.as_bytes(), None, None).unwrap().source, stash::NAME);
    let rows = cells(&csv);
    assert_eq!(rows[0], ["name", "url", "username", "password", "notes", "totp"]);
    assert_eq!(rows[1], ["GitHub", "https://github.com", "sam", "pw", "", &accounts[0].to_uri()]);
    assert_eq!(rows[2], [awkward.title.as_str(), &awkward.url, &awkward.username, &awkward.password, &awkward.notes, ""]);
    assert_eq!(rows[3], [""; 6]);
    assert_eq!(rows[4], ["Lone, \"shop\"", "", "kate", "", "", &accounts[1].to_uri()]);
    assert_eq!(rows.len(), 5);
    // Codes go where someone put them.
    let links = [(accounts[0].id(), None), (accounts[1].id(), Some("a,b".into()))].into();
    let rows = cells(&to_csv(&logins, &accounts, &links));
    assert_eq!((rows[1][5].as_str(), &rows[2][5], &rows[4][5], rows.len()), ("", &accounts[1].to_uri(), &accounts[0].to_uri(), 5));
    assert_eq!(cells(&to_csv(&[], &[], &Links::new())).len(), 1);
}

/// Every line of a note has to be there, not just its letters.
#[test]
fn notes_are_compared_by_the_line() {
    let mut mine = here("Bank", "", "sam", "pw");
    mine.notes = Zeroizing::new("PIN: 1234\nother".into());
    let theirs = |notes: &str| noted(coming("Bank", "", "sam", "pw"), notes);
    assert_eq!([fate(&mine, theirs("PIN: 12")), fate(&mine, theirs("PIN: 1234\r\n")), fate(&mine, theirs("other"))], ["fuller", "same", "same"]);
    mine.fill(&theirs("PIN: 12"), 1);
    assert_eq!(*mine.notes, "PIN: 1234\nother\n\nPIN: 12");
}

#[test]
fn codes_stay_with_the_login_they_came_with() {
    let code = |secret: &str| Account::from_key("GitHub", "sam", secret).unwrap();
    let found = bring::Found { codes: vec![code("MFRGG"), code("NBSWY3DP"), code("GEZDGNBV"), code("GEZDGNBV")], links: vec![(0, 1), (1, 0), (2, 0), (3, 1)], ..Default::default() };
    let places = [Some("first".to_owned()), Some("second".to_owned())];
    // The last key is in both logins, so it isn't anyone's in particular.
    assert_eq!(joined(&found, &places), Links::from([(found.codes[0].id(), places[1].clone()), (found.codes[1].id(), places[0].clone())]));
    assert!(joined(&found, &[None, None]).is_empty());
}

/// Out as a table and back in: nothing is new, and nothing is lost on the way to an empty store.
#[test]
fn there_and_back() {
    let odd = ["=1+1", " a ", "\"", "\\", "a\r\nb", "\n", "'x", "&amp;", "otpauth://totp/x?secret=MFRGG", "é😀", "\u{feff}x", "a,\"b\";c\t", "{REF:P@I:0}", "  "];
    let mut have: Vec<Login> = odd.iter().enumerate().map(|(i, password)| here(&format!("Site, {i}"), &format!("https://s{i}.example/?a=1,2"), &format!("sam{i}"), password)).collect();
    have[2].notes = Zeroizing::new("one\r\n\"two\"".into());
    let mut codes = vec![Account::from_key("Site, 1", "sam1", "MFRGG").unwrap(), Account::from_key("Lone", "kate", "NBSWY3DP").unwrap(), Account::from_key("Steam", "kit", "GEZDGNBV").unwrap()];
    (codes[1].algorithm, codes[1].digits, codes[1].kind) = (Algorithm::Sha256, 8, Kind::Time { period: 60 });
    (codes[2].digits, codes[2].kind) = (5, Kind::Steam);
    let found = bring::read("x.csv", to_csv(&have, &codes, &Links::new()).as_bytes(), None, None).unwrap();
    assert!(found.left.is_empty() && found.codes.len() == 3, "{:?}", found.left);
    for (mine, theirs) in have.iter().zip(&found.logins) {
        assert_eq!((&mine.title, &mine.username, &*mine.password, &mine.url, &*mine.notes), (&theirs.title, &theirs.username, &*theirs.password, &theirs.url, &*theirs.notes));
    }
    assert_eq!(compare(&have, &codes, &found), Compared { same: have.len(), same_codes: 3, ..Default::default() });
}

/// "Admin" on two sites with one password. A code in the file has to end up with its own, also when they were all here already.
#[test]
fn what_is_here_already_is_found_again() {
    let mut have = vec![here("Admin", "https://a.example", "sam", "pw"), here("Admin", "https://b.example", "sam", "pw"), here("Notes", "", "sam", "x")];
    for (i, login) in have.iter_mut().enumerate() {
        login.id = i.to_string();
    }
    have[2].notes = Zeroizing::new("mine".into());
    let logins = vec![coming("Admin", "https://b.example/in", "Sam", "pw"), coming("b.example", "https://b.example", "sam", "pw"), coming("Admin", "https://a.example", "sam", ""), coming("Admin", "https://c.example", "sam", "pw"), coming("", "", "sam", "")];
    let found = bring::Found { logins, ..Default::default() };
    let mut places = vec![None; found.logins.len()];
    place_rest(&found, &mut places, &have.iter().collect::<Vec<_>>());
    let places: Vec<_> = places.iter().map(|p| p.as_deref().unwrap_or("none")).collect();
    assert_eq!(places, ["1", "1", "0", "none", "none"]);
}
