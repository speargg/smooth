use super::{
    super::{pictures::WALL, tests::{Screen, empty, some}},
    *,
};
use crate::{
    fill::{Page as On, Places},
    platform::{BESIDE, FILLED, FRONT, REFUSES},
};

/// Somebody is in a box on this page.
fn on(address: &str, user: bool, password: bool, code: usize) -> Seen {
    Seen {
        page: On::of(address),
        program: "C:/Program Files/Browser/browser.exe".into(),
        named: "Browser".into(),
        user,
        password,
        code: code > 0,
        at: (700, 400, 1000, 440),
        places: Places { window: 7, process: 8, user: vec![1; user as usize], password: vec![2; password as usize], again: Vec::new(), code: vec![vec![3]; code] },
        fresh: None,
    }
}

fn asks(s: &mut Screen, seen: Seen) {
    FILLED.take();
    REFUSES.set(None);
    // As closing it does.
    s.app.query.clear();
    s.app.note = None;
    FRONT.set(Some(seen));
    s.event(Event::Opened);
    s.event(Event::Seen);
}

/// The username, the password and the code of the only thing that was filled in.
fn filled() -> Option<(String, String, String)> {
    let all = FILLED.take();
    assert!(all.len() < 2);
    all.first().map(|order| (order.user.clone(), order.password.clone(), order.code.clone()))
}

fn sign_in(host: &str) -> Seen {
    on(&format!("https://{host}/login"), true, true, 0)
}

const PASSWORD: &str = "Quiet7-Harbor-Lamp";

#[test]
fn only_that_pages_own_and_enter_fills_it_in() {
    let mut s = some();
    asks(&mut s, sign_in("github.com"));
    assert_eq!(BESIDE.get(), Some((700, 400, 1000, 440)));
    assert!(s.sees("github.com") && s.sees("alex@example.com") && s.sees("Fill in"));
    assert!(!s.sees("Discord") && !s.sees("Codes"));
    assert!(filled().is_none());
    s.keys(&[Key::Enter]);
    let order = FILLED.take();
    assert_eq!((order.len(), order[0].page.as_ref().unwrap().host.as_str(), order[0].places.window), (1, "github.com", 7));
    assert_eq!((order[0].user.as_str(), order[0].password.as_str(), order[0].code.as_str()), ("alex@example.com", PASSWORD, ""));
    assert!(s.sees("Filled in"));
    // Once more does nothing while it says so, and then it goes.
    s.keys(&[Key::Enter]);
    assert!(filled().is_none());
    std::thread::sleep(SAYS);
    s.wait(2);
    assert!(s.app.sheet.is_none());
    // Its code is asked for next.
    asks(&mut s, on("https://github.com/sessions/two-factor", false, false, 1));
    assert!(s.sees("Fill in"));
    s.click("Fill in the GitHub code");
    let (user, password, code) = filled().unwrap();
    assert_eq!((user.as_str(), password.as_str(), code.len()), ("", "", 6));
}

#[test]
fn several_for_one_page() {
    let mut s = some();
    asks(&mut s, sign_in("discord.com"));
    assert!(s.sees("alexplays") && s.sees("studio.alex"));
    s.keys(&[Key::ArrowDown, Key::Enter]);
    assert_eq!(filled().unwrap().0, "studio.alex");
    std::thread::sleep(SAYS);
    s.wait(2);
    // The code of the one that was just used comes first.
    asks(&mut s, on("https://discord.com/login", false, false, 6));
    let first = s.app.offers_for(s.app.sheet.as_ref().unwrap())[0].0.user.clone();
    assert_eq!(first, "studio.alex");
    // And it stays where it is as its code goes in.
    s.keys(&[Key::Enter]);
    assert!(filled().is_some() && s.sees("Filled in"));
    let first = s.app.offers_for(s.app.sheet.as_ref().unwrap())[0].0.user.clone();
    assert_eq!(first, "studio.alex");
}

#[test]
fn only_the_boxes_that_are_there() {
    let mut s = some();
    asks(&mut s, on("https://github.com/login", true, false, 0));
    s.keys(&[Key::Enter]);
    assert_eq!(filled(), Some(("alex@example.com".into(), String::new(), String::new())));
    std::thread::sleep(SAYS);
    s.wait(2);
    asks(&mut s, on("https://github.com/login", false, true, 0));
    s.keys(&[Key::Enter]);
    assert_eq!(filled(), Some((String::new(), PASSWORD.into(), String::new())));
}

#[test]
fn a_neighbour_is_asked_about_once() {
    let mut s = some();
    asks(&mut s, sign_in("signin.ebay.com"));
    s.keys(&[Key::Enter]);
    assert!(s.sees("The first time here") && filled().is_none());
    s.click("Not now");
    assert!(filled().is_none());
    s.keys(&[Key::Enter]);
    s.click("Fill in");
    assert_eq!(filled().unwrap().0, "alex_sells");
    std::thread::sleep(SAYS);
    s.wait(2);
    asks(&mut s, sign_in("signin.ebay.com"));
    s.keys(&[Key::Enter]);
    assert_eq!(filled().unwrap().0, "alex_sells");
    // It's kept where only the master password opens it.
    let kept = std::fs::read(s.app.folder.join(SAID)).unwrap();
    assert!(!String::from_utf8_lossy(&kept).contains("ebay"));
    let before = std::mem::take(&mut s.app.said);
    assert_eq!(before.len(), 1);
    s.app.read_said();
    assert_eq!(s.app.said, before);
    // And another neighbour of the same is asked about again.
    asks(&mut s, sign_in("help.ebay.com"));
    s.keys(&[Key::Enter]);
    assert!(filled().is_none() && s.sees("The first time here"));
}

#[test]
fn a_look_alike_gets_a_warning() {
    let mut s = some();
    asks(&mut s, sign_in("disc0rd.com"));
    assert!(s.sees("This isn't discord.com") && s.sees("disc0rd.com"));
    // Enter is for not doing it.
    s.keys(&[Key::Enter]);
    assert!(filled().is_none() && s.app.sheet.is_none());
    asks(&mut s, sign_in("disc0rd.com"));
    s.click("Look for another");
    s.write("disc");
    s.keys(&[Key::Enter]);
    assert!(filled().is_none() && s.sees("This isn't discord.com"));
    s.keys(&[Key::Enter]);
    assert!(filled().is_none());
    // Only on purpose, and it's never remembered.
    s.click("Look for another");
    s.write("disc");
    s.keys(&[Key::Enter]);
    s.click("Fill in anyway");
    assert!(filled().is_some() && s.app.said.is_empty());
    std::thread::sleep(SAYS);
    s.wait(2);
    asks(&mut s, sign_in("disc0rd.com"));
    assert!(s.sees("This isn't discord.com") && filled().is_none());
}

#[test]
fn a_page_that_isnt_encrypted_gets_nothing() {
    let mut s = some();
    asks(&mut s, on("http://github.com/login", true, true, 0));
    assert!(s.sees("This page isn't encrypted") && !s.sees("alex@example.com"));
    // Not by typing either.
    s.write("git");
    assert!(!s.sees("alex@example.com"));
    s.keys(&[Key::Enter]);
    assert!(filled().is_none() && s.app.sheet.is_none() && BESIDE.get().is_none());
    assert!(s.sees("GitHub"));
}

#[test]
fn locked_it_asks_for_the_master_password_there() {
    let mut s = some();
    s.app.lock_up(false);
    asks(&mut s, sign_in("github.com"));
    assert!(s.sees("github.com") && !s.sees("alex@example.com") && BESIDE.get().is_some());
    s.click_box();
    s.write("wrong");
    s.keys(&[Key::Enter]);
    s.wait(200);
    assert!(s.app.passwords.is_none() && filled().is_none());
    s.app.first.clear();
    s.write("correct horse");
    s.keys(&[Key::Enter]);
    for _ in 0..400 {
        if s.app.passwords.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
        s.wait(1);
    }
    s.wait(3);
    assert!(s.sees("alex@example.com") && s.app.sheet.is_some() && filled().is_none());
    s.keys(&[Key::Enter]);
    assert_eq!(filled().unwrap().1, PASSWORD);
}

#[test]
fn locking_takes_everything_out_of_it() {
    let mut s = some();
    asks(&mut s, sign_in("signin.ebay.com"));
    s.keys(&[Key::Enter]);
    s.app.lock_up(false);
    s.wait(2);
    assert!(s.app.said.is_empty() && s.app.sheet.as_ref().is_none_or(|sheet| sheet.asks.is_none()));
    assert!(!s.sees("alex_sells") && !s.sees("The first time"));
}

#[test]
fn when_it_doesnt_go_in_it_can_be_copied() {
    let mut s = some();
    asks(&mut s, sign_in("github.com"));
    REFUSES.set(Some(Why::Refused));
    s.keys(&[Key::Enter]);
    assert!(filled().is_some() && !s.sees("Filled in"));
    assert!(s.sees("Copy it instead"));
    s.wait(2);
    assert!(s.sees("Copy"));
    asks(&mut s, sign_in("github.com"));
    REFUSES.set(Some(Why::Changed));
    s.keys(&[Key::Enter]);
    assert!(s.sees("The page changed") && !s.app.sheet.as_ref().unwrap().copies);
}

#[test]
fn nothing_saved_for_it() {
    let mut s = some();
    asks(&mut s, sign_in("example.org"));
    assert!(s.sees("Nothing saved for this yet"));
    s.click("Add it");
    s.wait(2);
    assert!(s.app.in_settings);
    assert!(matches!(s.app.page, Page::Entry(_)) && s.sees("example.org"));
    // A box that may be for anything else, on a page nothing is known of: the popup, as always.
    let mut s = some();
    asks(&mut s, on("https://example.org/", true, false, 0));
    assert!(s.app.sheet.is_none() && s.sees("Discord") && BESIDE.get().is_none());
    // With no passwords at all it isn't about this.
    let mut s = empty();
    asks(&mut s, sign_in("example.org"));
    assert!(s.app.sheet.is_none());
}

#[test]
fn one_without_an_address_keeps_it() {
    let mut s = some();
    let at = s.app.logins().iter().position(|login| login.title == "Twitch").unwrap();
    s.app.passwords.as_mut().unwrap().logins[at].url.clear();
    s.app.rebuild();
    asks(&mut s, sign_in("www.twitch.tv"));
    s.write("twi");
    s.keys(&[Key::Enter]);
    assert!(s.sees("Is this Twitch?") && filled().is_none());
    s.click("Fill in");
    assert_eq!(filled().unwrap().0, "alexplays");
    assert!(whole_host(&s.app.logins()[at].url).ends_with("twitch.tv"));
    std::thread::sleep(SAYS);
    s.wait(2);
    asks(&mut s, sign_in("www.twitch.tv"));
    s.keys(&[Key::Enter]);
    assert!(filled().is_some());
}

#[test]
fn a_program_only_gets_what_was_picked_for_it() {
    let mut s = some();
    let seen = || Seen { page: None, program: "C:/Games/Launcher.exe".into(), named: "Launcher".into(), ..sign_in("github.com") };
    asks(&mut s, seen());
    assert!(s.sees("Launcher") && s.sees("Nothing saved") && !s.sees("Add it"));
    s.click("Look for it");
    s.write("spot");
    s.keys(&[Key::Enter]);
    assert!(filled().is_some());
    std::thread::sleep(SAYS);
    s.wait(2);
    asks(&mut s, seen());
    assert!(s.sees("Spotify"));
    // Another program of the same name is another one.
    asks(&mut s, Seen { program: "C:/Temp/Launcher.exe".into(), ..seen() });
    assert!(s.sees("Nothing saved"));
}

#[test]
fn what_was_typed_meanwhile_stays() {
    let mut s = some();
    FILLED.take();
    FRONT.set(Some(sign_in("github.com")));
    s.event(Event::Opened);
    s.write("net");
    s.event(Event::Seen);
    assert!(s.sees("Netflix") && s.app.query == "net");
    s.keys(&[Key::Escape]);
    assert!(s.sees("GitHub") && !s.sees("Netflix"));
    s.keys(&[Key::Escape]);
    assert!(s.app.sheet.is_none() && filled().is_none());
}

/// Whenever it's known what was in front, before, between or along with the letters: none is lost.
#[test]
fn no_letter_is_lost_as_it_comes() {
    for locked in [false, true] {
        for frames in [1, 0] {
            for at in 0..=6 {
                let mut s = some();
                if locked {
                    s.app.lock_up(false);
                }
                s.app.leave();
                s.wait(2);
                FRONT.set(Some(sign_in("github.com")));
                s.at_once(Some(Event::Opened), "");
                for (i, letter) in "github".chars().enumerate() {
                    if i == at {
                        if frames == 1 {
                            s.at_once(Some(Event::Seen), "");
                        } else {
                            s.at_once(Some(Event::Seen), &letter.to_string());
                            continue;
                        }
                    }
                    s.at_once(None, &letter.to_string());
                }
                if at == 6 {
                    s.at_once(Some(Event::Seen), "");
                }
                s.wait(2);
                let typed = if locked { s.app.first.to_string() } else { s.app.query.clone() };
                assert_eq!(typed, "github", "locked {locked}, {frames} frames, at {at}");
                assert!(s.app.sheet.is_some());
            }
        }
    }
}

#[test]
fn off_means_off() {
    let mut s = some();
    s.app.settings.fills = false;
    asks(&mut s, sign_in("github.com"));
    assert!(s.app.sheet.is_none());
}

#[test]
fn a_held_enter_says_yes_to_nothing() {
    let mut s = some();
    asks(&mut s, sign_in("signin.ebay.com"));
    s.held(Key::Enter, 30);
    assert!(s.sees("The first time here") && filled().is_none());
}

#[test]
fn enter_counts_though_it_was_never_let_go() {
    let mut s = some();
    asks(&mut s, sign_in("github.com"));
    // Lost on its way, as it can be while the store is being opened.
    s.goes_down(Key::Enter);
    let _ = FILLED.take();
    asks(&mut s, sign_in("discord.com"));
    s.goes_down(Key::Enter);
    assert!(filled().is_none());
    s.time += 1.5;
    s.goes_down(Key::Enter);
    assert!(filled().is_some());
}

#[test]
fn a_long_address_keeps_its_end() {
    let mut s = some();
    asks(&mut s, sign_in("discord.com.account.verify.and.sign.in.here.please.example-evil.net"));
    assert!(s.sees("example-evil.net") && s.sees("…"));
}

/// The sheet in every state.
#[test]
#[ignore = "makes pictures to look at, where STASH_PICTURES says"]
fn sheet_pictures() {
    let folder = PathBuf::from(std::env::var_os("STASH_PICTURES").unwrap());
    let save = |name: &str, s: &Screen| s.paper.draw(&s.ctx, s.app.size, 2.0, WALL).save(folder.join(format!("{name}.png"))).unwrap();
    let mut s = some();
    asks(&mut s, sign_in("discord.com"));
    s.wait(3);
    save("1 two", &s);
    asks(&mut s, sign_in("github.com"));
    s.wait(3);
    save("2 one", &s);
    s.keys(&[Key::Enter]);
    save("3 filled in", &s);
    asks(&mut s, on("https://discord.com/login", false, false, 6));
    s.wait(3);
    save("4 codes", &s);
    asks(&mut s, sign_in("signin.ebay.com"));
    s.keys(&[Key::Enter]);
    s.wait(2);
    save("5 neighbour", &s);
    asks(&mut s, sign_in("disc0rd.com"));
    s.wait(3);
    save("6 look-alike", &s);
    asks(&mut s, sign_in("example.org"));
    s.wait(3);
    save("7 nothing", &s);
    s.click("Look for it");
    s.wait(2);
    save("8 looking", &s);
    s.write("zzz");
    s.wait(2);
    save("9 nothing matches", &s);
    asks(&mut s, on("http://github.com/login", true, true, 0));
    s.wait(3);
    save("10 not encrypted", &s);
    asks(&mut s, sign_in("github.com"));
    REFUSES.set(Some(Why::Refused));
    s.keys(&[Key::Enter]);
    s.wait(3);
    save("11 copies", &s);
    asks(&mut s, Seen { page: None, named: "Steam".into(), ..sign_in("github.com") });
    s.wait(3);
    save("12 program", &s);
    s.app.lock_up(false);
    asks(&mut s, sign_in("github.com"));
    s.wait(3);
    save("13 locked", &s);
    s.settings(Section::General);
    s.wait(3);
    s.paper.draw(&s.ctx, s.size(), 1.0, WALL).save(folder.join("14 settings.png")).unwrap();
}
