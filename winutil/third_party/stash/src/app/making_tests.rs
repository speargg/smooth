use super::{
    super::{pictures::WALL, tests::{Screen, some}},
    *,
};
use crate::{
    fill::{Page as On, Places, Seen, Wanted, Why},
    platform::{BESIDE, FILLED, FRONT, REFUSES},
};

/// Somebody is making an account here. `typed` is what they've put in the box for their email already.
fn joining(host: &str, typed: &str) -> Seen {
    Seen {
        page: On::of(&format!("https://{host}/register")),
        program: "C:/Program Files/Browser/browser.exe".into(),
        named: "Browser".into(),
        user: true,
        password: true,
        at: (700, 400, 1000, 440),
        places: Places { window: 7, process: 8, user: vec![1], password: vec![2], ..Default::default() },
        fresh: Some(Wanted { sure: true, likely: true, at: (700, 480, 1000, 520), passwords: vec![vec![2]], name: vec![1], mail: true, typed: typed.into() }),
        ..Default::default()
    }
}

fn asks(s: &mut Screen, seen: Seen) {
    FILLED.take();
    REFUSES.set(None);
    s.app.query.clear();
    s.app.note = None;
    FRONT.set(Some(seen));
    s.event(Event::Opened);
    s.event(Event::Seen);
    s.wait(2);
}

fn newest(s: &Screen) -> Login {
    s.app.logins().iter().find(|login| login.url == "tumblr.com").cloned().expect("a login for it")
}

fn over(s: &mut Screen) -> bool {
    std::thread::sleep(Duration::from_millis(1000));
    s.wait(2);
    s.app.sheet.is_none()
}

#[test]
fn one_press_makes_saves_and_fills_in() {
    let mut s = some();
    let many = s.app.logins().len();
    asks(&mut s, joining("tumblr.com", "sam@example.com"));
    // Right under the box for the password.
    assert_eq!(BESIDE.get(), Some((700, 480, 1000, 520)));
    assert!(s.sees("Use") && !s.sees("Nothing saved for this yet"));
    assert_eq!(s.app.logins().len(), many);
    s.keys(&[Key::Enter]);
    let login = newest(&s);
    assert_eq!((login.title.as_str(), login.username.as_str(), login.password.chars().count()), ("Tumblr", "sam@example.com", 20));
    assert!(login.changed > 0);
    let order = FILLED.take();
    assert_eq!(order.len(), 1);
    assert_eq!((order[0].password.as_str(), order[0].user.as_str(), order[0].places.password.clone(), order[0].page.as_ref().unwrap().host.as_str()), (login.password.as_str(), "", vec![2], "tumblr.com"));
    assert!(s.sees("Saved"));
    // Once more does nothing.
    s.keys(&[Key::Enter]);
    assert!(FILLED.take().is_empty() && s.app.logins().len() == many + 1);
    assert!(over(&mut s));
}

#[test]
fn it_is_on_the_disk_before_the_page_has_it() {
    let mut s = some();
    asks(&mut s, joining("tumblr.com", "sam@example.com"));
    // If it can't be saved, the page doesn't get it.
    s.app.lent = true;
    s.keys(&[Key::Enter]);
    assert!(FILLED.take().is_empty() && s.app.logins().iter().all(|login| login.url != "tumblr.com"));
    assert!(s.app.note.is_some());
    s.app.lent = false;
    s.keys(&[Key::Enter]);
    assert_eq!(FILLED.take().len(), 1);
}

#[test]
fn asks_for_the_name_if_there_was_none() {
    let mut s = some();
    asks(&mut s, joining("tumblr.com", ""));
    s.keys(&[Key::Enter]);
    let password = FILLED.take()[0].password.clone();
    assert_eq!(newest(&s).username, "");
    // The one that's used most is there already, and goes to the page too.
    s.wait(2);
    let name = s.app.sheet.as_ref().unwrap().making.as_ref().unwrap().name.clone().unwrap();
    assert!(name.contains('@'), "{name}");
    s.keys(&[Key::Enter]);
    let order = FILLED.take();
    assert_eq!((order[0].user.as_str(), order[0].password.as_str(), order[0].places.user.clone()), (name.as_str(), "", vec![1]));
    let login = newest(&s);
    assert_eq!((login.username.as_str(), login.password.as_str()), (name.as_str(), password.as_str()));
    assert!(over(&mut s));
}

#[test]
fn another_name_can_be_typed_or_picked() {
    let mut s = some();
    asks(&mut s, joining("tumblr.com", ""));
    s.keys(&[Key::Enter]);
    s.wait(2);
    FILLED.take();
    // All of it is marked, so typing replaces it.
    s.write("new@example.org");
    assert_eq!(s.app.sheet.as_ref().unwrap().making.as_ref().unwrap().name.as_deref(), Some("new@example.org"));
    s.keys(&[Key::ArrowDown]);
    let picked = s.app.sheet.as_ref().unwrap().making.as_ref().unwrap().name.clone().unwrap();
    assert!(picked != "new@example.org" && picked.contains('@'), "{picked}");
    s.wait(2);
    s.write("new@example.org");
    s.click("Use");
    assert_eq!((FILLED.take()[0].user.as_str(), newest(&s).username.as_str()), ("new@example.org", "new@example.org"));
}

#[test]
fn without_a_box_for_the_name_its_only_saved() {
    let mut s = some();
    let mut seen = joining("tumblr.com", "");
    seen.fresh.as_mut().unwrap().name.clear();
    asks(&mut s, seen);
    s.keys(&[Key::Enter]);
    s.wait(2);
    FILLED.take();
    s.write("new@example.org");
    s.click("Save");
    assert!(FILLED.take().is_empty() && s.sees("Saved"));
    assert_eq!(newest(&s).username, "new@example.org");
}

#[test]
fn twice_if_the_page_wants_it_twice() {
    let mut s = some();
    let mut seen = joining("tumblr.com", "sam@example.com");
    seen.fresh.as_mut().unwrap().passwords.push(vec![9]);
    asks(&mut s, seen.clone());
    s.keys(&[Key::Enter]);
    assert_eq!(FILLED.take()[0].places.again, [vec![9]]);
    assert!(over(&mut s));
    // The page asks once more, so the one that was just made is offered, and not another.
    asks(&mut s, seen);
    assert!(s.sees("Fill in") && !s.sees("Use"));
    s.keys(&[Key::Enter]);
    let order = FILLED.take();
    assert_eq!((order[0].password.as_str(), order[0].places.again.clone()), (newest(&s).password.as_str(), vec![vec![9]]));
}

#[test]
fn another_password_until_its_used() {
    let mut s = some();
    asks(&mut s, joining("tumblr.com", "sam@example.com"));
    let now = |s: &Screen| s.app.sheet.as_ref().unwrap().making.as_ref().unwrap().password.clone();
    let first = now(&s);
    s.wait(3);
    assert!(now(&s) == first);
    s.click("Make another");
    let second = now(&s);
    assert!(second != first);
    s.click("Use");
    assert!(newest(&s).password == second);
}

#[test]
fn only_where_an_account_is_made() {
    let mut s = some();
    // For an address there's a login for, it has to be sure.
    let mut seen = joining("github.com", "");
    seen.fresh.as_mut().unwrap().sure = false;
    asks(&mut s, seen);
    assert!(s.sees("Fill in") && s.app.sheet.as_ref().unwrap().making.is_none());
    asks(&mut s, joining("github.com", ""));
    assert!(s.sees("Use") && !s.sees("Fill in"));
    // More likely a page to sign in on: then it's one of the ways.
    let mut seen = joining("tumblr.com", "sam@example.com");
    (seen.fresh.as_mut().unwrap().sure, seen.fresh.as_mut().unwrap().likely) = (false, false);
    asks(&mut s, seen);
    assert!(s.sees("Nothing saved for this yet") && !s.sees("Use"));
    s.click("New one");
    s.wait(2);
    s.click("Use");
    assert_eq!(newest(&s).username, "sam@example.com");
    // An address that only looks like another gets its warning, and a page others can read gets nothing.
    asks(&mut s, joining("disc0rd.com", ""));
    assert!(s.app.sheet.as_ref().unwrap().making.is_none() && s.sees("Don't fill in"));
    let mut seen = joining("shop.example", "");
    seen.page.as_mut().unwrap().sealed = false;
    asks(&mut s, seen);
    assert!(s.app.sheet.as_ref().unwrap().making.is_none() && !s.sees("Use"));
}

#[test]
fn when_the_page_doesnt_take_it() {
    let mut s = some();
    asks(&mut s, joining("tumblr.com", "sam@example.com"));
    REFUSES.set(Some(Why::Refused));
    s.keys(&[Key::Enter]);
    s.wait(2);
    // It's saved, and can be copied.
    assert!(s.sees("Copy") && s.sees("Tumblr"));
    assert_eq!(newest(&s).username, "sam@example.com");
}

#[test]
fn letters_look_for_a_login_and_escape_goes_back() {
    let mut s = some();
    asks(&mut s, joining("tumblr.com", ""));
    s.write("git");
    s.wait(2);
    assert!(s.sees("GitHub") && !s.sees("Use"));
    s.keys(&[Key::Escape]);
    s.wait(2);
    assert!(s.sees("Use"));
    s.keys(&[Key::Escape]);
    assert!(s.app.sheet.is_none() && s.app.logins().iter().all(|login| login.url != "tumblr.com"));
}

#[test]
fn locking_forgets_it() {
    let mut s = some();
    asks(&mut s, joining("tumblr.com", ""));
    s.app.lock_up(false);
    s.wait(2);
    assert!(s.app.sheet.as_ref().is_none_or(|sheet| sheet.making.is_none()) && !s.sees("Use"));
}

#[test]
#[ignore = "saves pictures"]
fn bar_pictures() {
    let folder = PathBuf::from(std::env::var_os("STASH_PICTURES").unwrap());
    let save = |name: &str, s: &Screen| s.paper.draw(&s.ctx, s.app.size, 2.0, WALL).save(folder.join(format!("{name}.png"))).unwrap();
    let mut s = some();
    asks(&mut s, joining("tumblr.com", ""));
    s.wait(12);
    save("bar 1 password", &s);
    s.keys(&[Key::Enter]);
    s.wait(12);
    save("bar 2 name", &s);
    s.keys(&[Key::Enter]);
    s.wait(12);
    save("bar 3 saved", &s);
    s.app.settings.make_length = 40;
    asks(&mut s, joining("pinterest.com", ""));
    s.wait(12);
    save("bar 4 long", &s);
    let mut seen = joining("shop.example", "");
    (seen.fresh.as_mut().unwrap().sure, seen.fresh.as_mut().unwrap().likely) = (false, false);
    asks(&mut s, seen);
    s.wait(12);
    save("bar 5 three ways", &s);
}
