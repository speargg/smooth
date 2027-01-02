//! The whole app without a window: frames are run by hand, and what's drawn is read back.
//! Two widgets with the same id fail any of these.

use super::{pictures::Paper, popup::SIDE, *};
use eframe::egui::{Event as E, PointerButton, RawInput};
use std::sync::{Mutex, OnceLock};

pub struct Screen {
    pub ctx: egui::Context,
    pub app: App,
    pub paper: Paper,
    tell: mpsc::Sender<Event>,
    pub time: f64,
    /// Everything written in the last frame, and everything that can be pressed.
    texts: Vec<(String, Rect)>,
    parts: Vec<(String, Rect)>,
    focused: bool,
    /// Files that are dropped on the next frame.
    dropped: Vec<egui::DroppedFileHandle>,
    /// How long it could be left alone for.
    delay: Duration,
    /// How much of the screen the bar leaves for the settings.
    pub high: f32,
}

fn login(title: &str, user: &str, password: &str) -> Login {
    Login { id: format!("id {title} {user}"), title: title.into(), username: user.into(), password: Zeroizing::new(password.into()), ..Default::default() }
}

fn code(issuer: &str, name: &str, key: &str) -> Account {
    Account::from_key(issuer, name, key).unwrap()
}

fn group(name: &str, members: &[&str]) -> Group {
    Group { name: name.into(), colour: 0, members: members.iter().map(|m| (*m).to_owned()).collect() }
}

/// Made up, and about as much as someone has. Two of them are for the same site.
pub fn some() -> Screen {
    let logins = [("Discord", "alexplays"), ("Discord", "studio.alex"), ("GitHub", "alex@example.com"), ("Gmail", "alex.r@example.com"), ("Twitch", "alexplays"), ("Amazon", "alex@example.com"), ("Corner Bakery", "alex"), ("Dropbox", "alex@example.com"), ("eBay", "alex_sells"), ("Figma", "alex@example.com"), ("LinkedIn", "alex@example.com"), ("Netflix", "alex@example.com"), ("PayPal", "alex@example.com"), ("Reddit", "quietfox"), ("Slack", "alex@example.com"), ("Spotify", "alexplays")];
    let made = |(title, user): (&str, &str)| Login { url: format!("https://{}.com", title.to_lowercase().replace(' ', "")), ..login(title, user, "Quiet7-Harbor-Lamp") };
    let codes = vec![code("Discord", "alexplays", KEYS[0]), code("Discord", "studio.alex", KEYS[1]), code("GitHub", "alex@example.com", "JBSWY3DPEHPK3PXP"), code("Gmail", "alex.r@example.com", "NB2HI4DTHIXS653X"), code("Twitch", "alexplays", "KRSXG5CTMVRXEZLU")];
    let mut s = Screen::with(logins.into_iter().map(made).collect(), codes, Vec::new());
    for (at, (title, user)) in logins.into_iter().enumerate() {
        s.app.contents.uses.insert(format!("id {title} {user}"), 40 - at as u32);
    }
    s.app.rebuild();
    s.wait(2);
    s
}

pub fn empty() -> Screen {
    Screen::with(Vec::new(), Vec::new(), Vec::new())
}

impl Screen {
    /// Unlocked, with these in it.
    fn with(logins: Vec<Login>, accounts: Vec<Account>, groups: Vec<Group>) -> Self {
        static LOCK: OnceLock<Lock> = OnceLock::new();
        static ALONE: Mutex<u32> = Mutex::new(0);
        let lock = LOCK.get_or_init(|| Lock::new("correct horse").unwrap()).clone();
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        ctx.options_mut(|o| o.warn_on_id_clash = true);
        let mut count = ALONE.lock().unwrap_or_else(|e| e.into_inner());
        *count += 1;
        let folder = std::env::temp_dir().join(format!("stash-app-{}-{count}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        // One at a time, and nothing outside Rust's own library reads it here.
        unsafe { std::env::set_var("STORE_DIR", &folder) };
        let mut app = App::new(&eframe::CreationContext::_new_kittest(ctx.clone()), false);
        drop(count);
        let (tell, events) = mpsc::channel();
        app.events = events;
        // So that every frame shows how things end up. `moving` is for the rest.
        app.settings.still = true;
        motion::settle(true);
        app.unlocked(Contents { accounts, groups, ..Default::default() }, Some(Passwords { logins, ..Default::default() }), lock);
        app.go(Page::List);
        app.save().unwrap();
        let mut screen = Self { ctx, app, tell, paper: Paper::default(), time: 0.0, texts: Vec::new(), parts: Vec::new(), focused: true, dropped: Vec::new(), delay: Duration::MAX, high: f32::INFINITY };
        screen.wait(2);
        screen
    }

    /// Frames in which nothing happens.
    pub fn wait(&mut self, frames: usize) {
        for _ in 0..frames {
            self.frame(Vec::new());
        }
    }

    fn frame(&mut self, events: Vec<E>) {
        self.time += 1.0 / 60.0;
        let mut input = RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), self.size())), time: Some(self.time), events, focused: self.focused, dropped_files: std::mem::take(&mut self.dropped), ..Default::default() };
        input.viewports.entry(input.viewport_id).or_default().focused = Some(self.focused);
        self.app.hold_still(&mut input);
        self.app.take_events();
        let mut out = self.ctx.clone().run_ui(input, |ui| self.app.draw(ui));
        self.delay = out.viewport_output.values().map(|v| v.repaint_delay).min().unwrap_or(Duration::MAX);
        self.texts.clear();
        for shape in &out.shapes {
            written(&shape.shape, &mut self.texts);
        }
        self.parts.clear();
        for (_, node) in out.platform_output.accesskit_update.take().into_iter().flat_map(|all| all.nodes) {
            if let (Some(name), Some(b)) = (node.label(), node.bounds()) {
                self.parts.push((name.to_owned(), Rect::from_min_max(pos2(b.x0 as f32, b.y0 as f32), pos2(b.x1 as f32, b.y1 as f32))));
            }
        }
        self.paper.take(std::mem::take(&mut out.textures_delta), std::mem::take(&mut out.shapes));
        if let Some((clash, _)) = self.texts.iter().find(|(t, _)| t.contains('🔥')) {
            panic!("{clash}");
        }
    }

    pub fn size(&self) -> Vec2 {
        if self.app.in_settings || self.app.destination.is_some() {
            let width = if crate::integrated() { settings::SIZE.x - 192.0 } else { settings::SIZE.x };
            vec2(width, settings::SIZE.y.min(self.high))
        } else { vec2(WIDTH, 620.0) }
    }

    /// Turns the wheel over the middle of the page.
    pub fn scroll(&mut self, by: f32) {
        self.frame(vec![E::PointerMoved(pos2(560.0, 330.0))]);
        self.frame(vec![E::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: vec2(0.0, by), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Unknown, modifiers: Modifiers::NONE }]);
        for _ in 0..40 {
            self.wait(1);
        }
    }

    /// A frame after something else was clicked.
    fn unfocused(&mut self) {
        self.focused = false;
        self.wait(1);
        self.focused = true;
    }

    pub fn sees(&self, text: &str) -> bool {
        self.texts.iter().any(|(t, _)| t.contains(text))
    }

    fn right_click(&mut self, name: &str) {
        let at = self.parts.iter().find(|(n, _)| n == name).unwrap().1.center();
        let button = |pressed| E::PointerButton { pos: at, button: PointerButton::Secondary, pressed, modifiers: Modifiers::NONE };
        for event in [E::PointerMoved(at), button(true), button(false)] {
            self.frame(vec![event]);
        }
        self.wait(1);
    }

    fn click_at(&mut self, at: egui::Pos2) {
        let button = |pressed| E::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        self.frame(vec![E::PointerMoved(at)]);
        self.frame(vec![button(true)]);
        self.frame(vec![button(false)]);
        self.wait(1);
    }

    /// Presses the first thing whose name starts like this.
    pub fn click(&mut self, name: &str) {
        let Some((_, spot)) = self.parts.iter().find(|(n, _)| n == name).or_else(|| self.parts.iter().find(|(n, _)| n.starts_with(name))) else {
            panic!("no {name} in {:?}", self.parts.iter().map(|(n, _)| n).collect::<Vec<_>>());
        };
        self.click_at(spot.center());
    }

    /// Into the box for the master password.
    pub fn click_box(&mut self) {
        let there = self.ctx.read_response(egui::Id::unique("door box")).expect("a box for the password");
        self.click_at(there.rect.center());
    }

    /// Types into the box beside a label, after what's there.
    fn fill(&mut self, label: &str, text: &str) {
        if let Some(there) = self.ctx.read_response(egui::Id::unique(("box", label))) {
            self.click_at(there.rect.right_center() - vec2(4.0, 0.0));
            self.write(text);
            return;
        }
        let spot = self.texts.iter().filter(|(t, _)| t == label).last().unwrap().1;
        self.click_at(pos2(spot.min.x + 380.0, spot.center().y));
        self.write(text);
    }

    fn note(&self) -> &str {
        self.app.note.as_ref().map_or("", |n| &n.text)
    }

    /// Every group, and how many are in it.
    fn groups(&self) -> Vec<(&str, usize)> {
        self.app.contents.groups.iter().map(|g| (g.name.as_str(), g.members.len())).collect()
    }

    pub fn keys(&mut self, keys: &[Key]) {
        for key in keys {
            self.frame(vec![pressed(*key, true)]);
            self.frame(vec![pressed(*key, false)]);
        }
        self.wait(1);
    }

    pub fn goes_down(&mut self, key: Key) {
        self.frame(vec![pressed(key, true)]);
        self.wait(1);
    }

    /// A key that stays down.
    pub fn held(&mut self, key: Key, frames: usize) {
        for _ in 0..frames {
            self.frame(vec![pressed(key, true)]);
        }
        self.frame(vec![pressed(key, false)]);
        self.wait(1);
    }

    pub fn write(&mut self, text: &str) {
        for c in text.chars() {
            self.frame(vec![E::Text(c.into())]);
        }
        self.wait(1);
    }

    pub fn event(&mut self, event: Event) {
        self.tell.send(event).unwrap();
        self.wait(2);
    }

    /// One frame that brings all of this at once.
    pub fn at_once(&mut self, event: Option<Event>, text: &str) {
        if let Some(event) = event {
            self.tell.send(event).unwrap();
        }
        self.frame(text.chars().map(|c| E::Text(c.into())).collect());
    }

    pub fn settings(&mut self, section: Section) {
        self.app.open_settings(section);
        self.wait(2);
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.app.folder);
    }
}

fn pressed(key: Key, pressed: bool) -> E {
    E::Key { key, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE }
}

fn written(shape: &egui::Shape, out: &mut Vec<(String, Rect)>) {
    match shape {
        egui::Shape::Text(text) => out.push((text.galley.job.text.to_string(), text.visual_bounding_rect())),
        egui::Shape::Vec(all) => all.iter().for_each(|s| written(s, out)),
        _ => {}
    }
}


const KEYS: [&str; 2] = ["GEZDGNBVGY3TQOJQ", "MFRGGZDFMZTWQ2LK"];

fn counter(next: u64) -> Account {
    let mut code = code("Bank", "sam", KEYS[1]);
    code.kind = Kind::Counter { next };
    code
}

fn many(count: usize) -> Vec<Login> {
    (0..count).map(|i| login(&format!("Site {i:02}"), "sam", "pw")).collect()
}

fn github() -> Vec<Login> {
    vec![login("GitHub", "sam", "x")]
}

// ------------------------------------------------------------ the list

#[test]
fn opens_at_the_top() {
    let mut s = Screen::with(many(10), Vec::new(), Vec::new());
    s.frame(vec![E::PointerMoved(pos2(100.0, 100.0))]);
    s.frame(vec![E::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: vec2(0.0, -100.0), modifiers: Modifiers::NONE, phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel }]);
    s.wait(40);
    assert!(s.app.scrolled > 0);
    s.app.leave();
    s.event(Event::Opened);
    assert_eq!((s.app.scrolled, s.app.selected), (0, 0));
}

#[test]
fn enter_takes_what_was_typed_just_before_it() {
    // When the PC is busy, letters and Enter come in one go. The first login's password mustn't be what's copied.
    let mut s = Screen::with(vec![login("Aaa", "", "pw"), login("Zed", "", "")], Vec::new(), Vec::new());
    s.frame(vec![E::Text("zed".into()), pressed(Key::Enter, true)]);
    assert!(s.note().contains("no password saved"), "{}", s.note());
}

#[test]
fn letters_typed_while_it_opens_count() {
    let mut s = Screen::with(github(), Vec::new(), Vec::new());
    s.settings(Section::About);
    s.tell.send(Event::Opened).unwrap();
    s.frame(vec![E::Text("g".into())]);
    assert_eq!(s.app.query, "g");
}

#[test]
fn a_login_removed_after_copying() {
    let mut s = Screen::with([github(), many(1)].concat(), vec![code("GitHub", "sam", KEYS[0])], Vec::new());
    s.app.code_next = Some((s.app.rows[0].key(), Instant::now()));
    s.settings(Section::Passwords);
    s.click("Edit");
    s.click("Remove");
    s.event(Event::Opened);
    assert!(s.sees("Site 00"), "{:?}", s.texts);
}

#[test]
fn copied_shows_on_the_code_that_was() {
    let mut s = Screen::with([github(), many(8)].concat(), vec![code("GitHub", "sam", KEYS[0])], Vec::new());
    s.app.contents.uses = (0..8).map(|i| (format!("id Site {i:02} sam"), 5)).collect();
    s.app.rebuild();
    let key = s.app.rows.iter().find(|r| r.name == "GitHub").unwrap().key();
    s.app.code_next = Some((key, Instant::now()));
    s.wait(1);
    s.keys(&[Key::Enter]);
    // Without a clipboard there's nothing to see.
    if s.app.copied.is_some() {
        assert!(s.sees("Copied") && !s.sees("Site 00"), "{:?}", s.texts);
        s.app.leave();
        assert!(s.app.code_next.is_none());
    }
}

#[test]
fn counters_move_once() {
    let mut s = Screen::with(Vec::new(), vec![counter(7)], Vec::new());
    s.keys(&[Key::Enter, Key::Enter]);
    if s.app.copied.is_some() {
        assert_eq!(s.app.contents.accounts[0].kind, Kind::Counter { next: 8 });
    }
}

#[test]
fn never_shrinks_for_a_moment() {
    let mut s = Screen::with(github(), Vec::new(), vec![group("A", &[])]);
    s.app.group = Some(0);
    s.wait(1);
    for key in [Key::Backspace, Key::Tab] {
        s.frame(vec![pressed(key, true)]);
        assert!(s.app.size.y > 60.0 && s.sees("Search"), "{key:?}: {}", s.app.size.y);
    }
}

#[test]
fn long_and_many_groups_fit() {
    let mut groups = vec![group("Family and friends shared", &["id GitHub sam"])];
    groups.extend((0..40).map(|i| group(&format!("Folder {i}"), &[])));
    let mut s = Screen::with(github(), Vec::new(), groups);
    s.app.group = Some(0);
    s.wait(2);
    let spot = s.parts.iter().find(|(n, _)| n == "Settings").unwrap().1;
    assert!(spot.max.x <= WIDTH, "{spot:?}");
    s.app.go(Page::Groups(Box::new(s.app.rows[0].clone())));
    s.wait(2);
    assert!(s.app.size.y < 500.0, "{}", s.app.size.y);
}

#[test]
fn backspace_is_for_the_password() {
    let mut s = Screen::with(github(), Vec::new(), vec![group("A", &[])]);
    s.app.lock_up(false);
    s.wait(1);
    s.app.group = Some(0);
    s.wait(1);
    assert!(s.app.unlocking());
    s.write("abc");
    s.keys(&[Key::Backspace]);
    assert_eq!((&**s.app.first, s.app.group), ("ab", Some(0)));
}

// ------------------------------------------------------------ leaving a page

#[test]
fn a_renamed_code_isnt_dropped() {
    let mut s = Screen::with(Vec::new(), vec![code("GitHub", "sam", KEYS[0])], Vec::new());
    s.settings(Section::Codes);
    s.click("Edit");
    s.fill("Name", " two");
    s.keys(&[Key::Escape]);
    assert!(matches!(s.app.page, Page::Code { .. }) && s.sees("Not saved yet"));
    // Typing on starts that over.
    s.fill("Name", "!");
    s.click("Cancel");
    assert!(matches!(s.app.page, Page::Code { .. }) && s.sees("Not saved yet"));
    s.click("Cancel");
    assert!(matches!(s.app.page, Page::Settings));
}

#[test]
fn ticks_in_a_group_arent_dropped() {
    let mut s = Screen::with(github(), Vec::new(), vec![group("A", &[])]);
    s.settings(Section::Groups);
    s.click("A,");
    s.click("GitHub sam");
    // Going to another part keeps it.
    s.click("General");
    assert!(matches!(s.app.page, Page::Settings) && !s.sees("Not saved yet"));
    assert_eq!(s.groups(), [("A", 1)]);
    // So does opening the popup over it.
    s.settings(Section::Groups);
    s.click("A,");
    s.click("GitHub sam");
    s.event(Event::Opened);
    assert_eq!(s.groups(), [("A", 0)]);
    // And locking.
    s.settings(Section::Groups);
    s.click("A,");
    s.click("GitHub sam");
    s.app.remember = true;
    s.app.lock_and_say(String::new());
    assert_eq!(s.groups(), [("A", 1)]);
    // One without a name can't be kept, and that's said before it's lost.
    s.app.go(Page::Group { at: Some(0), group: Group { name: " ".into(), ..s.app.contents.groups[0].clone() } });
    s.app.in_settings = true;
    assert!(s.app.unsaved() && s.groups() == [("A", 1)]);
}

#[test]
fn an_unfinished_login_isnt_dropped() {
    let mut s = Screen::with(github(), Vec::new(), Vec::new());
    s.settings(Section::Passwords);
    s.click("New password");
    s.fill("Name", "Half");
    s.event(Event::Opened);
    s.click("Add a password");
    assert!(matches!(s.app.page, Page::Entry(_)) && s.sees("Half"));
}

#[test]
fn escape_goes_back_to_the_guesses() {
    let mut s = Screen::with(vec![login("Zebra", "sam", "x")], vec![code("GitHub", "sam", KEYS[0]), code("Zebra", "kim", KEYS[1])], Vec::new());
    s.settings(Section::Codes);
    s.click("Match codes");
    s.click("Choose: ");
    s.write("zeb");
    s.keys(&[Key::Escape]);
    assert!(matches!(s.app.page, Page::Merge { .. }) && s.app.query.is_empty());
}

#[test]
fn a_new_master_password_that_isnt_right_yet() {
    let mut s = Screen::with(github(), Vec::new(), Vec::new());
    s.settings(Section::Security);
    s.click("Master password");
    s.write("correct horse");
    s.keys(&[Key::Tab]);
    s.write("short");
    s.keys(&[Key::Enter]);
    s.write("er one");
    assert_eq!((&**s.app.first, &**s.app.third), ("shorter one", "correct horse"));
}

// ------------------------------------------------------------ putting things back

#[test]
fn a_group_put_back_over_another() {
    let mut s = Screen::with(github(), Vec::new(), vec![group("A", &[]), group("B", &[])]);
    s.settings(Section::Groups);
    s.click("A,");
    s.click("Delete group");
    s.click("B,");
    s.click("Undo");
    s.click("GitHub sam");
    s.keys(&[Key::Escape]);
    assert_eq!(s.groups()[0], ("A", 0));
    assert_eq!(s.groups()[1].1, 1);
}

#[test]
fn a_group_put_back_over_a_login() {
    let mut s = Screen::with(github(), Vec::new(), vec![group("A", &[]), group("B", &["id GitHub sam"])]);
    s.settings(Section::Groups);
    s.click("A,");
    s.click("Delete group");
    s.click("Passwords");
    s.click("Edit");
    s.click("Undo");
    s.fill("Name", " two");
    s.click("Save");
    assert_eq!(s.groups(), [("A", 0), ("B", 1)]);
}

#[test]
fn a_group_put_back_beside_its_namesake() {
    let mut s = Screen::with(Vec::new(), Vec::new(), vec![group("A", &["one"])]);
    s.settings(Section::Groups);
    s.click("A,");
    s.click("Delete group");
    s.click("New group");
    s.write("A");
    s.click("Done");
    s.click("Undo");
    // What was in it goes in with the new one.
    assert_eq!(s.groups(), [("A", 1)]);
}

#[test]
fn a_code_is_never_here_twice() {
    let mut s = Screen::with(Vec::new(), vec![counter(7)], Vec::new());
    s.app.add(vec![counter(0)], None, Vec::new());
    assert_eq!(s.app.contents.accounts, [counter(7)]);
    s.app.add(vec![counter(9)], None, Vec::new());
    assert_eq!(s.app.contents.accounts, [counter(9)]);
    s.app.remove_code(0);
    s.app.add(vec![counter(0)], None, Vec::new());
    s.app.bring_back(Gone::Code(0));
    assert_eq!(s.app.contents.accounts, [counter(9)]);
}

#[test]
fn undo_with_the_bin_open() {
    let mut s = Screen::with(github(), Vec::new(), Vec::new());
    s.settings(Section::Passwords);
    s.click("Edit");
    s.click("Remove");
    s.click("Recently removed");
    s.click("Undo");
    s.wait(1);
    assert!(matches!(s.app.page, Page::Settings) && s.app.rows.len() == 1);
}

// ------------------------------------------------------------ logins with their codes

#[test]
fn renaming_keeps_them_together() {
    let start = || Screen::with(vec![login("GitHub", "", "x")], vec![code("GitHub", "sam", KEYS[0])], Vec::new());
    for section in [Section::Passwords, Section::Codes] {
        let mut s = start();
        s.settings(section);
        s.click("Edit");
        s.fill("Name", "Work ");
        s.keys(&[Key::Home]);
        s.write("My ");
        s.click("Save");
        assert_eq!((s.app.rows.len(), s.note().contains("aved")), (1, true));
    }
}

#[test]
fn another_for_the_same_site_doesnt_part_them() {
    let together = |s: &Screen| s.app.rows.iter().any(|r| r.user == "sam" && r.login.is_some() && r.code.is_some());
    let start = || Screen::with(github(), vec![code("GitHub", "", KEYS[0])], Vec::new());
    let mut s = start();
    s.app.edit(|_, open| open.unwrap().logins.push(login("GitHub", "kim", "y")));
    assert!(together(&s) && s.app.rows.len() == 2);
    let mut s = start();
    s.app.add(vec![code("GitHub", "", KEYS[1])], None, Vec::new());
    assert!(together(&s) && s.app.rows.len() == 2);
    // Unless that's what was asked for.
    let mut s = start();
    s.app.link(s.app.contents.accounts[0].id(), None);
    assert!(!together(&s));
}

#[test]
fn a_link_pasted_for_a_login() {
    let mut s = Screen::with(vec![login("Work mail", "sam", "x")], Vec::new(), Vec::new());
    s.settings(Section::Passwords);
    // There's no other code here to choose from, so it goes straight to a new one.
    s.click("Add a code");
    assert!(matches!(s.app.page, Page::TypeKey { login: Some(_), .. }) && s.sees("New code"));
    s.frame(vec![E::Paste(format!("otpauth://totp/Google:sam@gmail.com?secret={}", KEYS[0]))]);
    assert!(s.app.rows.len() == 1 && s.app.rows[0].code.is_some());
}

#[test]
fn apart_and_back_together() {
    let mut s = Screen::with(vec![login("Mine", "sam", "x")], vec![code("GitHub", "sam", KEYS[0])], Vec::new());
    s.app.link(s.app.contents.accounts[0].id(), Some("id Mine sam".into()));
    let together = |s: &Screen| s.app.rows.len() == 1 && s.app.rows[0].login.is_some() && s.app.rows[0].code.is_some();
    assert!(together(&s));
    for (section, press) in [(Section::Passwords, ["Remove", "Undo"].as_slice()), (Section::Codes, &["Remove this", "Remove the code", "Undo"])] {
        s.settings(section);
        s.click("Edit");
        press.iter().for_each(|name| s.click(name));
        assert!(together(&s));
    }
}

/// GitHub with a code and a password, one with only a password and one with only a code.
fn mixed() -> Screen {
    Screen::with(vec![login("GitHub", "sam", "x"), login("Netflix", "sam", "y")], vec![code("GitHub", "sam", KEYS[0]), code("Zebra", "kim", KEYS[1])], Vec::new())
}

#[test]
fn each_title_shows_its_own() {
    let mut s = mixed();
    let shown = |s: &Screen| ["GitHub", "Netflix", "Zebra"].map(|name| s.app.shown().iter().any(|r| r.name == name));
    let title = |s: &Screen| s.parts.iter().find(|(name, _)| name == "2FA").unwrap().1;
    // The passwords come first, as they're open.
    assert_eq!(shown(&s), [true, true, false]);
    let (tall, there) = (s.app.size.y, title(&s));
    s.click("2FA");
    assert_eq!(shown(&s), [true, false, true]);
    // The titles are still under the mouse.
    assert_eq!((s.app.size.y, title(&s)), (tall, there));
    s.click("2FA");
    assert_eq!(shown(&s), [true, false, true]);
    s.click("Passwords");
    assert_eq!(shown(&s), [true, true, false]);
    s.keys(&[Key::Tab]);
    assert_eq!(shown(&s), [true, false, true]);
    s.event(Event::Opened);
    assert_eq!(shown(&s), [true, true, false]);
    // While they're locked it's the codes that can be used.
    s.app.lock_up(false);
    s.event(Event::Opened);
    assert_eq!(shown(&s), [true, false, true]);
}

#[test]
fn what_is_only_on_the_other_page_is_found_too() {
    let mut s = mixed();
    s.write("zeb");
    assert!(s.app.tab() == Tab::Passwords && s.app.seen() == Tab::Codes && s.sees("Zebra"));
    s.keys(&[Key::Escape]);
    assert!(s.app.seen() == Tab::Passwords && !s.sees("Zebra"));
    s.click("2FA");
    s.write("netf");
    assert!(s.app.seen() == Tab::Passwords && s.sees("Netflix"));
}

#[test]
fn one_that_is_found_is_never_under_the_bar() {
    let mut s = some();
    let tall = s.app.size.y;
    for (typed, many) in [("netf", 1), ("disc", 2), ("e", 5)] {
        s.write(typed);
        s.wait(1);
        let bar = s.parts.iter().find(|(name, _)| name == "Add a password").unwrap().1;
        let rows: Vec<Rect> = s.parts.iter().filter(|(name, _)| name.starts_with("Open ")).map(|(_, spot)| *spot).collect();
        assert!(rows.len() >= many && rows.iter().take(many).all(|spot| spot.max.y + 9.0 <= bar.min.y), "{typed}: {rows:?} and {bar:?}");
        assert!(s.app.size.y <= tall && (many > 4) == (s.app.size.y == tall));
        s.keys(&[Key::Escape]);
    }
}

#[test]
fn two_with_the_same_name_can_be_told_apart() {
    let mut s = some();
    s.app.settings.tiles = true;
    s.wait(1);
    assert!(s.sees("alexplays") && s.sees("studio.alex") && !s.sees("alex@example.com"), "on tiles the others say enough");
    s.app.settings.tiles = false;
    s.wait(1);
    assert!(s.sees("studio.alex") && s.sees("alex@example.com"), "in the list they all say it");
    s.click("2FA");
    s.wait(1);
    assert!(s.sees("studio.alex") && s.sees("alex@example.com"), "and so does every code");
    s.app.settings.few_names = true;
    s.wait(1);
    assert!(s.sees("alexplays") && s.sees("studio.alex") && !s.sees("alex@example.com"), "unless that's not wanted");
}

#[test]
fn codes_are_all_as_high() {
    let codes = |names: [&str; 2]| {
        let mut s = Screen::with(Vec::new(), vec![code("Discord", names[0], KEYS[0]), code("GitHub", names[1], KEYS[1])], Vec::new());
        s.wait(1);
        let high: Vec<f32> = s.parts.iter().filter(|(name, _)| name.starts_with("Copy the ")).map(|(_, spot)| spot.height()).collect();
        assert!(high.len() == 2 && high[0] == high[1], "{high:?}");
        high[0]
    };
    assert!(codes(["", ""]) < codes(["alexplays", ""]));
    assert_eq!(codes(["alexplays", ""]), codes(["alexplays", "alex"]));
}

#[test]
fn the_ring_counts_the_seconds() {
    let mut s = some();
    s.click("2FA");
    s.wait(1);
    let left = s.app.contents.accounts.iter().filter_map(popup::left).next().unwrap();
    assert!((1..=30).contains(&left) && s.texts.iter().any(|(t, _)| *t == left.to_string()), "{left}: {:?}", s.texts);
    // Whose it is stands under the name, and the code under that.
    let down = |text: &str| s.texts.iter().find(|(t, _)| t == text).unwrap().1.center().y;
    assert!(down("Discord") + 10.0 < down("alexplays"));
    // Nothing is counted while it can't be seen, or on a page without codes.
    s.click("Passwords");
    s.wait(2);
let why = s.ctx.repaint_causes();
    assert!(why.iter().all(|cause| cause.file.contains("text_selection")), "{why:?}");
}

#[test]
fn tiles_instead_of_a_list() {
    let mut s = some();
    s.click("Show as tiles");
    assert!(saved(&s).tiles && s.sees("Amazon"));
    // Side by side with one key, and down with another.
    s.keys(&[Key::ArrowRight, Key::ArrowDown]);
    assert_eq!(s.app.selected, 4);
    s.keys(&[Key::ArrowDown; 9]);
    assert_eq!(s.app.selected, 15, "the last line has only one");
    s.keys(&[Key::ArrowLeft, Key::ArrowUp]);
    assert_eq!(s.app.selected, 11);
    // While something's looked for it's a list, with who each is for.
    s.write("netf");
    assert!(s.sees("alex@example.com"));
    s.keys(&[Key::ArrowRight]);
    assert!(matches!(s.app.page, Page::Login(_)));
    s.keys(&[Key::Escape, Key::Escape]);
    s.click("Show as a list");
    assert!(!saved(&s).tiles);
}

#[test]
fn the_end_of_a_row_opens_it() {
    let mut s = some();
    s.click("Open GitHub");
    assert!(matches!(s.app.page, Page::Login(_)) && s.sees("Username") && s.sees("github.com") && s.app.copied.is_none());
    s.click("Back from GitHub");
    assert!(matches!(s.app.page, Page::List));
    s.click("2FA");
    s.right_click("Copy the GitHub code");
    assert!(matches!(s.app.page, Page::Login(_)) && s.sees("Password") && s.sees("Code"));
}

#[test]
fn plus_adds_what_the_page_is_about() {
    let mut s = some();
    s.click("Add a password");
    assert!(s.app.in_settings && matches!(s.app.page, Page::Entry(_)));
    let mut s = some();
    s.click("2FA");
    s.click("Add a code");
    assert!(s.app.in_settings && matches!(s.app.page, Page::TypeKey { .. }));
}

#[test]
fn a_filter_decides_what_a_click_copies() {
    for (filter, code_next) in [("2FA", false), ("Passwords", true)] {
        let mut s = mixed();
        s.click(filter);
        s.click(if code_next { "GitHub sam" } else { "Copy the GitHub code" });
        // Without a clipboard to copy to there's nothing to see.
        if s.app.copied.is_none() {
            return;
        }
        // After a password its code is what's wanted next, and not the other way round.
        assert_eq!(s.app.code_next.is_some(), code_next, "{filter}");
    }
}

#[test]
fn it_moves_and_then_rests() {
    let mut s = mixed();
    s.app.settings.still = false;
    s.event(Event::Opened);
    // A press counts at once, however far along things are.
    s.click("2FA");
    s.click("Passwords");
    assert!(s.app.tab() == Tab::Passwords && s.app.shown().len() == 2);
    std::thread::sleep(Duration::from_millis(400));
    s.time += 1.0;
    s.wait(3);
    s.time += 1.0;
    s.wait(2);
    // Only the cursor in the search box still blinks.
    let why = s.ctx.repaint_causes();
    assert!(why.iter().all(|cause| cause.file.contains("text_selection")), "{why:?}");
}

// ------------------------------------------------------------ the settings

#[test]
fn settings_from_an_earlier_version() {
    let old = r#"{"anchor": [12, 34], "shared": true, "tab": "Passwords", "lock_after": 30, "clear_after": 10, "first_look": 3, "hide_codes": true}"#;
    let old: Settings = serde_json::from_str(old).unwrap();
    assert_eq!((old.anchor, old.shared, old.lock_after, old.clear_after, old.hide_codes), (Some((12, 34)), true, 30, 10, true));
    assert_eq!((old.first_look, old.shortcut, old.order, old.after, old.count_down, old.with_windows), (5, Shortcut::CtrlAlt2, Order::Used, After::Close, true, true));
    // From a later one, with choices that aren't here. The rest still counts.
    let new: Settings = serde_json::from_str(r#"{"lock_after": 5, "shortcut": "CtrlF13", "order": 7, "after": {"Wait": 3}, "sounds": true}"#).unwrap();
    assert_eq!((new.lock_after, new.shortcut, new.order, new.after), (5, Shortcut::CtrlAlt2, Order::Used, After::Close));
}

/// What the file says now.
fn saved(s: &Screen) -> Settings {
    serde_json::from_slice(&std::fs::read(s.app.folder.join("settings.json")).unwrap()).unwrap()
}

#[test]
fn every_option_is_kept() {
    let mut s = mixed();
    s.settings(Section::General);
    s.click("After copying: Stay");
    s.click("Animations");
    s.click("Right-click the icon: Settings");
    s.click("Size: Large");
    s.wait(2);
    s.click("Size: Normal");
    s.wait(2);
    s.click("Popup");
    s.click("Opens with: Codes");
    s.click("Rows: 8");
    s.click("Usernames: Only");
    s.scroll(-900.0);
    s.click("After a password, offer");
    s.click("3 minutes");
    s.click("First: A to Z");
    s.click("Shorten Gmail");
    s.click("Hide codes");
    s.click("Show how long they");
    s.click("Security");
    s.click("With Windows");
    s.click("If unused for");
    s.click("45 minutes");
    s.click("Clear what was copied");
    s.click("5 seconds");
    s.scroll(-900.0);
    s.click("As soon as");
    s.click("Cover a shown");
    s.click("10 seconds");
    let now = saved(&s);
    assert_eq!((now.icon_settings, now.size, now.opens_on, now.few_names), (true, Size::Normal, Tab::Codes, true));
    assert_eq!((now.code_ready, now.lock_closed, now.cover_after), (180, true, 10));
    assert_eq!((now.after, now.still, now.first_look, now.order), (After::Stay, false, 8, Order::Name));
    assert_eq!((now.whole_addresses, now.hide_codes, now.count_down, now.with_windows), (true, true, false, false));
    assert_eq!((now.lock_after, now.clear_after), (45, 5));
}

/// Accounts of nobody, for the pictures.
pub fn made_up() -> Screen {
    let all = [
        ("GitHub", "alex@example.com", "K7m#vQ2x!Rw9TzLp4hNd"),
        ("Netflix", "alex@example.com", "Sunflower2019"),
        ("Spotify", "alexplays", "Sunflower2019"),
        ("Discord", "alexplays", "tR8$wLk3^mQz7Vbn!pXc"),
        ("Amazon", "alex@example.com", "password123456"),
        ("Dropbox", "alex@example.com", "kitten7"),
        ("Reddit", "quietfox", "yG5&hJn2*Kd9WqRt=sZm"),
        ("Twitch", "alexplays", "Fp4!xCv8@Bm3HjLw+eQa"),
    ];
    let logins = all.map(|(name, user, password)| login(name, user, password)).to_vec();
    let codes = vec![code("GitHub", "alex@example.com", KEYS[0]), code("Discord", "alexplays", KEYS[1])];
    Screen::with(logins, codes, vec![group("Games", &["id Discord alexplays", "id Twitch alexplays"]), group("Work", &["id GitHub alex@example.com"])])
}

#[test]
fn the_new_options_cant_make_it_weaker() {
    let file = r#"{"cover_after": 900, "make_length": 3, "second_kept": 0, "code_ready": 0, "shortcut": {"Own": [2, 67]}, "size": "Huge", "opens_on": 4}"#;
    let odd = serde_json::from_str::<Settings>(file).unwrap().sensible();
    assert_eq!((odd.cover_after, odd.make_length, odd.second_kept, odd.code_ready), (60, stash::make::SHORTEST, 5, 10));
    // Ctrl and C belongs to every other program.
    assert_eq!((odd.shortcut, odd.size, odd.opens_on), (Shortcut::CtrlAlt2, Size::Normal, Tab::All));
    // As it was before any of these were there.
    let plain = Settings::default();
    assert_eq!((plain.lock_after, plain.clear_after, plain.make_length, plain.make_symbols, plain.make_lookalikes), (15, 30, 20, true, false));
    assert!(!plain.sounds && plain.with_windows);
}

#[test]
fn keys_of_ones_own() {
    let mut s = mixed();
    s.settings(Section::General);
    let press = |s: &mut Screen, key: Key, modifiers: Modifiers| {
        s.frame(vec![E::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }]);
        s.wait(1);
    };
    s.click("Open from anywhere");
    s.click("Others");
    assert!(s.app.listening && s.sees("Press the keys"));
    // Holding them isn't pressing anything yet.
    press(&mut s, Key::ControlLeft, Modifiers::CTRL);
    press(&mut s, Key::ShiftLeft, Modifiers::CTRL | Modifiers::SHIFT);
    assert!(s.app.listening && s.app.note.is_none());
    // One held key isn't enough: that's what other programs use.
    press(&mut s, Key::C, Modifiers::CTRL);
    assert!(s.app.listening && s.note().starts_with("Hold two"));
    press(&mut s, Key::K, Modifiers::CTRL | Modifiers::SHIFT);
    assert!(!s.app.listening && saved(&s).shortcut == Shortcut::Own(platform::CTRL | platform::SHIFT, b'K'));
    s.click("Open from anywhere: Ctrl Shift K");
    s.click("Others");
    // One of the usual ones stays what it was.
    press(&mut s, Key::S, Modifiers::CTRL | Modifiers::ALT);
    assert_eq!(saved(&s).shortcut, Shortcut::CtrlAltS);
    s.click("Open from anywhere");
    s.click("Others");
    s.keys(&[Key::Escape]);
    assert!(!s.app.listening && s.app.in_settings && saved(&s).shortcut == Shortcut::CtrlAltS);
}

#[test]
fn everything_can_be_larger() {
    let mut s = mixed();
    s.settings(Section::General);
    let at = s.ctx.pixels_per_point();
    s.click("Size: Larger");
    s.wait(2);
    assert!((s.ctx.pixels_per_point() / at - 1.3).abs() < 0.001 && saved(&s).size == Size::Larger);
    s.click("Size: Normal");
    s.wait(1);
    assert!((s.ctx.pixels_per_point() - at).abs() < 0.001);
}

#[test]
fn locked_as_soon_as_its_closed() {
    let mut s = mixed();
    s.event(Event::Closed);
    assert!(s.app.passwords.is_some());
    s.app.settings.lock_closed = true;
    s.event(Event::Closed);
    assert!(s.app.passwords.is_none());
    // The settings too.
    let mut s = mixed();
    s.app.settings.lock_closed = true;
    s.settings(Section::General);
    s.click("Close settings");
    assert!(s.app.passwords.is_none());
}

#[test]
fn it_opens_with_what_was_chosen() {
    let mut s = mixed();
    s.app.settings.opens_on = Tab::Codes;
    s.event(Event::Opened);
    let names = |s: &Screen| s.app.shown().iter().map(|r| r.name.clone()).collect::<Vec<_>>();
    assert!(names(&s).contains(&"Zebra".to_owned()) && !names(&s).contains(&"Netflix".to_owned()));
    s.app.settings.opens_on = Tab::Passwords;
    s.event(Event::Opened);
    assert!(names(&s).contains(&"Netflix".to_owned()) && !names(&s).contains(&"Zebra".to_owned()));
    // The icon's right click goes on to the settings, but only once it's unlocked.
    s.event(Event::Settings);
    assert!(s.app.in_settings);
}

#[test]
fn a_shown_password_is_covered_again() {
    let mut s = viewing(vec![login("Aaa", "sam", "first-secret")], Vec::new(), Vec::new());
    s.app.settings.cover_after = 5;
    s.click("Show password");
    assert!(written_out(&s, "first-secret"));
    s.app.peeked = Some(Instant::now() - Duration::from_secs(6));
    s.wait(2);
    assert!(!s.app.peek && !written_out(&s, "first-secret"));
}

#[test]
fn new_passwords_are_made_as_chosen() {
    let mut s = mixed();
    s.settings(Section::Security);
    s.click("New passwords");
    s.wait(1);
    let Page::Making(sample) = &s.app.page else { panic!("somewhere else") };
    assert!(sample.chars().count() == 20 && !sample.contains(['l', 'I', 'O', '0', '1']));
    s.click("Symbols");
    s.click("Leave out letters");
    s.wait(1);
    let Page::Making(sample) = &s.app.page else { panic!("somewhere else") };
    assert!(sample.chars().all(|c| c.is_ascii_alphanumeric()));
    let now = saved(&s);
    assert_eq!((now.make_symbols, now.make_lookalikes, now.make_length), (false, true, 20));
    s.keys(&[Key::Escape]);
    assert!(matches!(s.app.page, Page::Settings));
}

#[test]
fn usernames_only_where_they_help() {
    let mut s = Screen::with(vec![login("Mail", "sam", "x"), login("Mail", "kim", "y"), login("Netflix", "robin", "z")], Vec::new(), Vec::new());
    assert!(s.sees("robin"));
    s.app.settings.few_names = true;
    s.wait(1);
    assert!(s.sees("sam") && s.sees("kim") && !s.sees("robin"));
}

#[test]
fn a_shortcut_someone_else_has() {
    let mut s = mixed();
    s.settings(Section::General);
    s.click("Open from anywhere: Ctrl Alt 2");
    s.click("Alt `");
    assert_eq!(saved(&s).shortcut, Shortcut::AltBacktick);
    platform::TAKEN.set(Some(Shortcut::CtrlAltS));
    s.click("Open from anywhere: Alt `");
    s.click("Ctrl Alt S");
    platform::TAKEN.set(None);
    assert_eq!(saved(&s).shortcut, Shortcut::AltBacktick);
    assert_eq!(s.note(), "Another program already uses Ctrl + Alt + S. It's still Alt + `.");
}

/// AltGr and 2 is "@" in Sweden, Spain and elsewhere, and Windows takes AltGr for Ctrl and Alt.
#[test]
fn a_shortcut_never_takes_a_letter_away() {
    platform::WRITES.set(Some((Shortcut::CtrlAlt2, '@')));
    let mut s = mixed();
    s.settings(Section::General);
    // The usual one, or one from before that was saved, isn't used, nor offered.
    s.click("Open from anywhere: Ctrl Shift Space");
    let offers = |s: &Screen, keys: &str| s.parts.iter().any(|(name, _)| name == keys);
    assert!(offers(&s, "Ctrl Alt S") && !offers(&s, "Ctrl Alt 2"));
    s.keys(&[Key::Escape]);
    // Nor any that's pressed.
    platform::WRITES.set(Some((Shortcut::Own(platform::CTRL | platform::ALT, b'E'), '€')));
    s.app.choose_shortcut(Shortcut::Own(platform::CTRL | platform::ALT, b'E'));
    assert_eq!(s.app.settings.shortcut, Shortcut::CtrlShiftSpace);
    assert_eq!(s.note(), "Your keyboard writes € with Ctrl + Alt + E. It's still Ctrl + Shift + Space.");
    s.app.choose_shortcut(Shortcut::CtrlAltS);
    assert_eq!(saved(&s).shortcut, Shortcut::CtrlAltS);
    platform::WRITES.set(None);
}

#[test]
fn escape_closes_a_menu_before_the_settings() {
    let mut s = mixed();
    s.settings(Section::Security);
    s.click("If unused for");
    assert!(s.sees("30 minutes"));
    s.keys(&[Key::Escape]);
    assert!(s.app.in_settings && !s.sees("30 minutes"));
    s.keys(&[Key::Escape]);
    assert!(!s.app.in_settings);
}

#[test]
fn the_list_by_name() {
    let mut s = Screen::with(many(4), Vec::new(), Vec::new());
    s.app.contents.uses = [("id Site 03 sam".to_owned(), 9)].into();
    s.app.rebuild();
    assert_eq!(s.app.shown()[0].name, "Site 03");
    s.app.settings.order = Order::Name;
    s.app.rebuild();
    assert_eq!(s.app.shown()[0].name, "Site 00");
}

/// As if a password was copied a while ago.
fn copied_password(s: &mut Screen, after: After) {
    s.app.settings.after = after;
    s.app.query = "git".into();
    let (key, then) = (s.app.rows.iter().find(|r| r.name == "GitHub").unwrap().key(), Instant::now() - Duration::from_secs(1));
    s.app.copied = Some((key.clone(), then));
    s.app.code_next = (after != After::Stay).then_some((key, then));
}

#[test]
fn after_copying() {
    let mut s = mixed();
    copied_password(&mut s, After::Close);
    s.wait(1);
    // It left, and the next time the code is what's first.
    assert!(s.app.copied.is_none() && s.app.query.is_empty() && s.app.wants_code().is_some());

    let mut s = mixed();
    copied_password(&mut s, After::Code);
    s.wait(2);
    assert!(s.app.waits_for_code() && s.sees("Enter copies its code") && s.app.shown().len() == 1);
    // Pasting the password somewhere else doesn't send it away.
    (s.app.had_focus, s.app.opened) = (true, Instant::now() - Duration::from_secs(1));
    s.app.query = "x".into();
    s.unfocused();
    assert_eq!(s.app.query, "x");
    // Once the code was copied too, there's nothing left to wait for.
    let key = s.app.code_next.clone().unwrap().0;
    s.app.copied = Some((key, Instant::now() - Duration::from_millis(500)));
    assert!(!s.app.waits_for_code());
    s.wait(1);
    assert!(s.app.query.is_empty() && s.app.code_next.is_none());

    let mut s = mixed();
    copied_password(&mut s, After::Stay);
    s.wait(2);
    assert!(s.app.copied.is_none() && s.app.query == "git");
    (s.app.had_focus, s.app.opened) = (true, Instant::now() - Duration::from_secs(1));
    s.unfocused();
    assert!(s.app.query.is_empty());
}

#[test]
fn windows_locking_only_counts_if_it_should() {
    let mut s = mixed();
    s.app.settings.with_windows = false;
    s.event(Event::Locked);
    assert!(s.app.passwords.is_some());
    s.app.settings.with_windows = true;
    s.event(Event::Locked);
    assert!(s.app.passwords.is_none());
}

#[test]
fn from_the_check_to_a_password_and_back() {
    let mut s = Screen::with([many(3), vec![login("Alone", "kim", "a long one of its own")]].concat(), Vec::new(), Vec::new());
    s.settings(Section::Security);
    s.click("Used more than once");
    assert!(s.sees("3 with the same password") && s.sees("Site 01") && !s.sees("Alone"));
    s.click("Site 01 sam");
    assert!(matches!(s.app.page, Page::Entry(_)));
    s.keys(&[Key::Escape]);
    assert!(matches!(s.app.page, Page::Checkup(checkup::Kind::Reused)));
    s.app.edit(|_, open| open.unwrap().logins.iter_mut().enumerate().for_each(|(i, l)| l.password = Zeroizing::new(format!("quite long {i}"))));
    s.wait(1);
    assert!(s.sees("All sorted"));
    s.keys(&[Key::Escape]);
    s.wait(1);
    assert!(s.sees("None") && matches!(s.app.page, Page::Settings));
    // Nothing about them can be seen while they're locked.
    s.app.go(Page::Checkup(checkup::Kind::Short));
    s.app.forget_passwords();
    s.wait(1);
    assert!(matches!(s.app.page, Page::Settings) && s.sees("Check your passwords"));
}

/// Sections, pages further in, switches, choices, menus and notes: all of it moves, a press counts right away, and then
/// nothing is drawn any more.
#[test]
fn the_settings_move_and_then_rest() {
    let mut s = mixed();
    s.app.contents.groups = vec![group("A", &[])];
    s.app.settings.still = false;
    s.app.settle();
    s.settings(Section::General);
    let rests = |s: &mut Screen, what: &str| {
        s.time += 1.0;
        s.wait(3);
        s.time += 1.0;
        s.wait(3);
        if s.delay.is_zero() {
            // A code may just be rolling over to the next one, which goes by the clock.
            std::thread::sleep(Duration::from_millis(400));
            s.wait(2);
        }
        assert!(!s.delay.is_zero(), "{what}: {:?}, {:?}", s.delay, s.ctx.repaint_causes());
    };
    let titles = |s: &Screen, title: &str| s.texts.iter().filter(|(t, _)| t == title).map(|(_, r)| r.min).max_by(|a, b| a.x.total_cmp(&b.x)).unwrap();
    s.click("Security");
    let on_its_way = titles(&s, "Security");
    // While that is still coming in.
    s.click("With Windows");
    assert!(!s.app.settings.with_windows);
    s.click("With Windows");
    rests(&mut s, "a switch");
    s.app.say("Something happened.");
    s.wait(1);
    rests(&mut s, "a section");
    assert!(on_its_way.y > titles(&s, "Security").y, "it comes up from below");
    assert!(s.sees("Something happened."));
    s.app.note = None;
    s.wait(1);
    assert!(s.sees("Something happened."), "it's still leaving");
    rests(&mut s, "a note");
    assert!(!s.sees("Something happened."));
    s.click("General");
    s.click("After copying: Stay");
    rests(&mut s, "a choice");
    s.click("Popup");
    s.click("First: A to Z");
    // The preview only draws again for its code.
    rests(&mut s, "the preview");
    s.click("Groups");
    s.click("A,");
    s.click("Colour 4");
    s.app.ctx.memory_mut(|m| m.stop_text_input());
    rests(&mut s, "a group");
    s.click("About");

    // Everything is where it belongs at once for those who want that.
    motion::settle(true);
    s.click("Security");
    let there = titles(&s, "Security");
    s.wait(1);
    assert_eq!(titles(&s, "Security"), there);
    motion::settle(false);
}

// ------------------------------------------------------------ looking at one and changing it

fn viewing(logins: Vec<Login>, accounts: Vec<Account>, groups: Vec<Group>) -> Screen {
    let mut s = Screen::with(logins, accounts, groups);
    s.settings(Section::Passwords);
    s
}

/// Is this password written out anywhere? It's drawn a letter at a time.
fn written_out(s: &Screen, password: &str) -> bool {
    let letters: String = s.texts.iter().filter(|(t, _)| t.chars().count() == 1).map(|(t, _)| t.as_str()).collect();
    letters.contains(password) || s.sees(password)
}

#[test]
fn a_shown_password_goes_away() {
    let start = || {
        let mut s = viewing(vec![login("Aaa", "sam", "first-secret"), login("Bbb", "kim", "second-secret")], Vec::new(), Vec::new());
        assert!(!written_out(&s, "first-secret"));
        s.click("Show password");
        assert!(written_out(&s, "first-secret"));
        s
    };
    let mut s = start();
    s.keys(&[Key::ArrowDown]);
    assert!(s.sees("kim") && !written_out(&s, "secret"));
    s.keys(&[Key::ArrowUp]);
    assert!(!written_out(&s, "secret"));
    let mut s = start();
    s.click("Bbb kim");
    assert!(!s.app.peek && !written_out(&s, "secret"));
    let mut s = start();
    s.click("2FA");
    s.click("Passwords");
    assert!(!written_out(&s, "secret"));
    let mut s = start();
    s.click("Close settings");
    assert!(!s.app.peek);
    let mut s = start();
    s.event(Event::Locked);
    assert!(!s.app.peek && !written_out(&s, "secret"));
    let mut s = start();
    s.app.leave();
    assert!(!s.app.peek);
}

#[test]
fn a_new_one_starts_with_a_strong_password() {
    let mut s = viewing(github(), Vec::new(), Vec::new());
    s.click("New password");
    let Page::Entry(draft) = &s.app.page else { panic!() };
    // Nothing's been done yet, so there's nothing to hold on to.
    assert!(!draft.changed());
    assert!(s.sees("Strong"));
    s.keys(&[Key::Escape]);
    assert!(matches!(s.app.page, Page::Settings));
    s.click("New password");
    s.write("Netflix");
    // Its site goes with the name.
    assert!(s.sees("netflix.com"));
    s.keys(&[Key::Enter]);
    assert_eq!(s.note(), "Netflix added.");
    let new = s.app.logins().last().unwrap().clone();
    assert_eq!((new.title.as_str(), new.url.as_str(), new.password.chars().count()), ("Netflix", "netflix.com", 20));
    // And it's the one that's picked.
    assert!(matches!(s.app.page, Page::Settings) && s.sees("Changed"));
    assert_eq!(s.texts.iter().filter(|(t, _)| t == "Netflix").count(), 2);
}

#[test]
fn a_website_someone_typed_stays() {
    let mut s = viewing(Vec::new(), Vec::new(), Vec::new());
    s.click("New password");
    s.fill("Website", "tv.example.com");
    s.fill("Name", "Netflix");
    s.keys(&[Key::Enter]);
    assert_eq!(s.app.logins()[0].url, "tv.example.com");
}

#[test]
fn usernames_are_picked_from_a_menu() {
    let mut s = viewing(vec![login("A", "kim", "x"), login("B", "sam", "x"), login("C", "sam", "x"), login("D", "sue", "x")], Vec::new(), Vec::new());
    s.click("New password");
    s.write("Zed");
    s.keys(&[Key::Tab, Key::Tab]);
    assert!(s.parts.iter().any(|(n, _)| n == "Use sam"), "{:?}", s.parts);
    s.write("s");
    s.keys(&[Key::ArrowDown, Key::ArrowDown, Key::Enter]);
    assert!(matches!(s.app.page, Page::Entry(_)) && !s.parts.iter().any(|(n, _)| n.starts_with("Use ")));
    s.keys(&[Key::Enter]);
    assert_eq!(s.app.logins().last().unwrap().username, "sue");
    // With the mouse, from everything there is.
    s.click("New password");
    s.write("Zee");
    s.click("Usernames you use");
    s.click("Use kim");
    s.click("Save");
    assert_eq!(s.app.logins().last().unwrap().username, "kim");
}

#[test]
fn groups_are_tapped_typed_or_made() {
    let mut s = viewing(github(), Vec::new(), vec![group("Gaming", &[]), group("Home", &[]), group("Work", &[])]);
    s.click("Edit");
    s.click("Work");
    s.click("Another group");
    s.write("ho");
    assert!(s.sees("Make “ho” a new group"));
    s.keys(&[Key::Enter]);
    s.write("Trips");
    s.keys(&[Key::Enter]);
    // The first Escape only puts the box away.
    s.keys(&[Key::Escape]);
    assert!(matches!(s.app.page, Page::Entry(_)) && !s.sees("Not saved yet"));
    assert_eq!(s.groups().len(), 3);
    s.click("Save");
    assert_eq!(s.groups(), [("Gaming", 0), ("Home", 1), ("Work", 1), ("Trips", 1)]);
    assert!(s.sees("Trips"));
    // One that's made and then not wanted isn't kept, nor is one from a page that's left.
    s.click("Edit");
    s.click("Another group");
    s.write("Nope");
    s.keys(&[Key::Enter]);
    s.click("Nope");
    s.fill("Notes", "n");
    s.click("Save");
    assert_eq!(s.groups().len(), 4);
}

#[test]
fn many_groups_stay_neat() {
    let groups: Vec<Group> = (0..24).map(|i| group(&format!("Folder {i:02}"), if i == 20 { &["id GitHub sam"] } else { &[] })).collect();
    let mut s = viewing(github(), Vec::new(), groups);
    s.click("Edit");
    let count = |s: &Screen| s.parts.iter().filter(|(n, _)| n.starts_with("Folder")).count();
    assert_eq!(count(&s), 7);
    assert!(s.parts.iter().any(|(n, _)| n == "Folder 20"));
    s.click("More groups");
    assert_eq!(count(&s), 24);
}

#[test]
fn a_code_comes_along_with_a_new_password() {
    let mut s = viewing(Vec::new(), Vec::new(), Vec::new());
    s.click("New password");
    s.write("GitHub");
    s.fill("Username", "sam");
    s.fill("Code", "");
    s.frame(vec![E::Paste(KEYS[0].into())]);
    s.wait(2);
    assert!(matches!(&s.app.page, Page::Entry(_)) && s.parts.iter().any(|(n, _)| n == "Leave the code out"));
    s.click("Save");
    let row = &s.app.rows[0];
    assert!(s.app.rows.len() == 1 && row.login.is_some() && row.code.is_some());
    assert_eq!((s.app.contents.accounts[0].issuer.as_str(), s.app.contents.accounts[0].name.as_str()), ("GitHub", "sam"));
    // A setup link pasted while one's being filled in is for that one, and fills in what it knows.
    s.click("New password");
    s.frame(vec![E::Paste(format!("otpauth://totp/Netflix:kim?secret={}&issuer=Netflix", KEYS[1]))]);
    s.wait(1);
    s.click("Save");
    let row = s.app.rows.iter().find(|r| r.name == "Netflix").unwrap();
    assert!(row.user == "kim" && row.code.is_some() && row.login.is_some());
    // A key that isn't one is said, not dropped.
    s.click("New password");
    s.write("Zed");
    s.fill("Code", "1");
    s.click("Save");
    assert!(matches!(s.app.page, Page::Entry(_)) && !s.app.problem.is_empty());
}

#[test]
fn locking_keeps_a_new_password_that_was_named() {
    let mut s = viewing(github(), Vec::new(), Vec::new());
    s.click("New password");
    s.app.lock_up(false);
    assert_eq!(s.app.contents.logins, 1);
    let mut s = viewing(github(), Vec::new(), Vec::new());
    s.click("New password");
    s.write("Zed");
    s.app.lock_up(false);
    assert_eq!(s.app.contents.logins, 2);
}

#[test]
fn the_popup_leads_to_the_form() {
    let mut s = mixed();
    let row = s.app.rows.iter().find(|r| r.name == "Netflix").unwrap().clone();
    s.app.go(Page::Login(Box::new(row)));
    s.wait(1);
    s.click("Edit");
    assert!(matches!(s.app.page, Page::Entry(_)) && s.sees("Edit password"));
    s.click("Cancel");
    assert!(matches!(s.app.page, Page::Settings) && s.sees("Netflix"));
    s.click("GitHub sam");
    s.click("Edit");
    s.click("Open");
    assert!(s.app.section == Section::Codes && s.sees("Goes with"));
    s.click("Show the QR code");
    assert!(matches!(s.app.page, Page::ShowQr { .. }));
    s.keys(&[Key::Escape]);
    assert!(matches!(s.app.page, Page::Settings) && s.sees("Goes with"));
}

#[test]
fn looking_something_up() {
    let mut s = viewing(vec![login("Aaa", "sam", "x"), login("Bbb", "kim", "x")], Vec::new(), Vec::new());
    s.write("bb");
    assert!(s.sees("kim") && !s.sees("Aaa"));
    s.keys(&[Key::Escape]);
    assert!(s.app.in_settings && s.app.query.is_empty() && s.sees("Aaa"), "{} {:?} {:?}", s.app.in_settings, s.app.query, s.texts);
    s.keys(&[Key::Escape]);
    assert!(!s.app.in_settings);
}

#[test]
fn the_settings_fit_on_a_low_screen() {
    // 1366 x 768 at 125%, and 1920 x 1080 at 200%.
    for high in [566.0, 492.0] {
        let mut s = made_up();
        s.high = high;
        for section in [Section::Passwords, Section::Codes, Section::Groups, Section::General, Section::Popup, Section::Security, Section::Import, Section::Phone, Section::About] {
            s.settings(section);
            s.wait(2);
            let room = Rect::from_min_size(pos2(0.0, 0.0), s.size());
            for name in ["About"] {
                assert!(s.texts.iter().any(|(text, rect)| text == name && room.shrink(8.0).contains_rect(*rect)), "{name}, {high} high");
            }
            // What a page has at its foot stays put. The rest scrolls.
            s.app.complain("A message");
            s.wait(2);
            assert!(s.texts.iter().any(|(text, rect)| text == "A message" && room.contains_rect(*rect)), "{high} high");
            if let Ok(folder) = std::env::var("LOW") {
                s.paper.draw(&s.ctx, s.size(), 1.0, Color32::BLACK).save(format!("{folder}/{high} {}.png", section as u8)).unwrap();
            }
            s.app.note = None;
        }
    }
}

#[test]
fn the_settings_rest_too() {
    let mut s = mixed();
    s.app.settings.still = false;
    motion::settle(false);
    for section in [Section::Passwords, Section::Codes] {
        s.settings(section);
        s.keys(&[Key::ArrowDown]);
        s.click("Edit");
        s.click("Cancel");
        s.time += 3.0;
        s.wait(3);
        s.time += 1.0;
        s.wait(2);
        // Besides the cursor only a code still moves, a few times a second.
        let why = s.ctx.repaint_causes();
        assert!(why.iter().all(|cause| cause.file.contains("text_selection") || cause.file.ends_with("browse.rs")), "{why:?}");
    }
    motion::settle(true);
}

// ------------------------------------------------------------ what a second look found

#[test]
fn a_new_code_isnt_lost_when_it_locks() {
    let mut s = Screen::with(github(), Vec::new(), Vec::new());
    s.app.open_settings(Section::Passwords);
    let row = s.app.rows[0].clone();
    s.app.edit_row(&row);
    s.frame(vec![E::Paste(format!("otpauth://totp/GitHub:sam?secret={}", KEYS[0]))]);
    s.wait(1);
    let kept = s.app.keep_drafts();
    assert_eq!(kept.as_deref(), Some("GitHub"));
    assert!(s.app.rows[0].code.is_some());
}

#[test]
fn the_same_key_again_puts_it_right() {
    let mut s = Screen::with(Vec::new(), vec![code("GitHub", "sam", KEYS[0])], Vec::new());
    let mut other = code("GitHub", "sam", KEYS[0]);
    (other.digits, other.kind) = (8, Kind::Time { period: 60 });
    s.app.add(vec![other.clone()], None, Vec::new());
    assert_eq!(s.note(), "GitHub updated.");
    assert_eq!((s.app.contents.accounts.len(), s.app.contents.accounts[0].digits, s.app.contents.accounts[0].kind), (1, 8, other.kind));
    s.app.add(vec![other], None, Vec::new());
    assert_eq!(s.note(), "GitHub is already here.");
}

#[test]
fn an_import_never_puts_a_code_here_twice() {
    let mut s = Screen::with(github(), vec![code("Bank", "sam", KEYS[0]), counter(7)], Vec::new());
    let path = s.app.folder.join("codes.txt");
    let link = |rest: &str| format!("otpauth://{rest}&issuer=Bank\n");
    std::fs::write(&path, [link(&format!("totp/Bank:sam?secret={}&digits=8", KEYS[0])), link(&format!("hotp/Bank:sam?secret={}&counter=9&digits=8", KEYS[1]))].concat()).unwrap();
    s.app.in_settings = true;
    s.app.import_now(&path, "").unwrap();
    let now: Vec<_> = s.app.contents.accounts.iter().map(|a| (a.digits, a.kind)).collect();
    assert_eq!(now, [(8, Kind::Time { period: 30 }), (8, Kind::Counter { next: 9 })]);
}

/// Google Authenticator, for one, doesn't write down that a code changes every minute.
#[test]
fn an_import_from_an_app_that_leaves_things_out_undoes_nothing() {
    let mut right = code("Bank", "sam", KEYS[0]);
    (right.digits, right.kind) = (8, Kind::Time { period: 60 });
    let mut s = Screen::with(github(), vec![right.clone()], Vec::new());
    let path = s.app.folder.join("codes.txt");
    std::fs::write(&path, format!("otpauth://totp/Bank:sam?secret={}&issuer=Bank\notpauth://totp/New:sam?secret={}&issuer=New", KEYS[0], KEYS[1])).unwrap();
    s.app.in_settings = true;
    s.app.import_now(&path, "").unwrap();
    assert_eq!(s.app.contents.accounts.len(), 2);
    assert!(s.app.contents.accounts[0] == right);
}

#[test]
fn another_qr_code_on_the_screen_doesnt_matter() {
    let ours = format!("otpauth://totp/GitHub:sam?secret={}&issuer=GitHub", KEYS[0]);
    let screen = ["https://example.com/get-the-app".to_owned(), ours.clone(), ours];
    let mut s = Screen::with(github(), Vec::new(), Vec::new());
    s.settings(Section::Passwords);
    s.click("Edit");
    s.app.import(&screen[..1]);
    assert_eq!(s.note(), "That isn't a two-factor setup code.");
    s.app.note = None;
    s.app.import(&screen);
    assert_eq!(s.note(), "");
    let Page::Entry(draft) = &s.app.page else { panic!() };
    assert!(draft.changed());

    // Nor on the page for a login's code, where it's still for that login.
    let mut s = Screen::with(vec![login("Work", "sam@work.com", "x")], Vec::new(), Vec::new());
    s.settings(Section::Codes);
    let id = s.app.logins()[0].id.clone();
    s.app.new_code(Some(id.clone()));
    s.app.import(&screen);
    assert_eq!(s.app.contents.links.values().collect::<Vec<_>>(), [&Some(id)]);
}

/// One that's only for reading can't be written to, but it can be removed.
#[cfg(target_os = "linux")]
#[test]
fn a_file_that_cant_be_written_over_stays() {
    let mut s = Screen::with(github(), Vec::new(), Vec::new());
    let path = s.app.folder.join("passwords.csv");
    std::fs::write(&path, "something else").unwrap();
    std::fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o444)).unwrap();
    // Whoever may do anything can write there all the same.
    if std::fs::File::options().write(true).open(&path).is_ok() {
        return;
    }
    s.app.save_table_as(&path);
    assert!(s.note().starts_with("Couldn't save") && path.exists(), "{}", s.note());
}

#[test]
fn a_mafile_is_never_offered_for_deletion() {
    let mut s = Screen::with(github(), Vec::new(), Vec::new());
    let (mafile, links) = (s.app.folder.join("7656119.maFile"), s.app.folder.join("codes.txt"));
    std::fs::write(&mafile, r#"{"shared_secret":"MTIzNDU2Nzg5MDEyMzQ1Njc4OTA=","account_name":"sam","revocation_code":"R12345"}"#).unwrap();
    std::fs::write(&links, format!("otpauth://totp/Bank:sam?secret={}&issuer=Bank", KEYS[0])).unwrap();
    for (path, offered) in [(mafile, false), (links, true)] {
        s.settings(Section::Import);
        s.app.import_file(&s.ctx.clone(), path);
        for _ in 0..300 {
            std::thread::sleep(Duration::from_millis(10));
            s.wait(1);
            if s.sees("Add 1 code") {
                break;
            }
        }
        s.click("Add 1 code");
        s.wait(3);
        assert_eq!(s.sees("Delete the file"), offered, "{:?}", s.texts);
    }
}

#[derive(Debug)]
struct Dropped(PathBuf);

impl egui::DroppedFile for Dropped {
    fn path(&self) -> &Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|e| e.to_string())
    }
}

#[test]
fn of_several_files_dropped_at_once_the_first_is_opened_and_that_is_said() {
    let mut s = Screen::with(github(), Vec::new(), Vec::new());
    s.settings(Section::Import);
    let files: Vec<egui::DroppedFileHandle> = ["ann", "bob", "cat"].iter().zip(KEYS.iter().chain(&["JBSWY3DPEHPK3PXP"])).map(|(name, key)| {
        let path = s.app.folder.join(format!("{name}.txt"));
        std::fs::write(&path, format!("otpauth://totp/{name}:sam?secret={key}&issuer={name}")).unwrap();
        std::sync::Arc::new(Dropped(path)) as _
    }).collect();
    for (many, said) in [(3, "Only the first of those files was opened. Drop the others one at a time."), (1, "")] {
        s.dropped = files[..many].to_vec();
        for _ in 0..200 {
            s.wait(1);
            if s.sees("Add 1 code") {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(s.note(), said);
        assert!(matches!(&s.app.page, Page::Import(step) if step.unfinished()));
    }
    s.click("Add 1 code");
    assert_eq!(s.app.contents.accounts[0].issuer, "ann");
}

#[test]
fn a_dropped_film_isnt_read() {
    #[derive(Debug)]
    struct Film(PathBuf);
    impl egui::DroppedFile for Film {
        fn path(&self) -> &Path {
            &self.0
        }
        fn bytes(&self) -> Result<Vec<u8>, String> {
            panic!("it was read")
        }
    }
    let mut s = Screen::with(github(), Vec::new(), Vec::new());
    s.settings(Section::Import);
    let path = s.app.folder.join("film.mkv");
    // As large as that on paper only.
    std::fs::File::create(&path).unwrap().set_len(8 << 30).unwrap();
    s.dropped = vec![std::sync::Arc::new(Film(path)) as _];
    s.wait(1);
    assert!(s.note().starts_with("That file is too big"), "{}", s.note());
}

#[test]
fn an_import_being_looked_through_isnt_dropped_in_silence() {
    let mut s = Screen::with(github(), Vec::new(), Vec::new());
    s.settings(Section::Import);
    let path = s.app.folder.join("chrome.csv");
    std::fs::write(&path, "name,url,username,password,note\nexample,https://example.com,sam,pw,\n").unwrap();
    s.app.import_file(&s.ctx.clone(), path);
    for _ in 0..200 {
        s.wait(1);
        if s.sees("Add 1 password") {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    // Asked to stop, for a new version for example, it stays.
    s.event(Event::Quit);
    assert!(!s.app.quitting && s.sees("Add 1 password"));
    s.event(Event::Opened);
    assert_eq!(s.note(), "The import wasn't finished, so nothing was added.");
    s.event(Event::Quit);
    assert!(s.app.quitting);
}

#[test]
fn a_login_being_changed_leaves_groups_alone_that_were_changed_in_the_popup() {
    let mut s = Screen::with(github(), Vec::new(), vec![group("A", &[]), group("B", &[]), group("C", &["id GitHub sam"])]);
    s.settings(Section::Passwords);
    s.click("Edit");
    s.fill("Username", "2");
    let Page::Entry(draft) = &mut s.app.page else { panic!() };
    draft.fill("GitHub", "sam2", "x", &[1]);
    s.event(Event::Opened);
    s.app.go(Page::Groups(Box::new(s.app.rows[0].clone())));
    s.wait(2);
    s.click("A");
    assert_eq!(s.groups(), [("A", 1), ("B", 0), ("C", 1)]);
    s.settings(Section::Passwords);
    s.click("Save");
    assert_eq!(s.app.logins()[0].username, "sam2");
    assert_eq!(s.groups(), [("A", 1), ("B", 1), ("C", 0)]);
}

#[test]
fn on_a_small_screen_there_are_fewer_rows_and_all_of_it_is_in_view() {
    let mut s = Screen::with(many(20), vec![code("GitHub", "sam", KEYS[0])], vec![group("Site one", &[]), group("Site two", &[])]);
    s.app.settings.first_look = 8;
    // What a bar leaves of 1080 dots at 175% and 150%, and of 768 at 125%, and more and less than any of them.
    for (free, size, rows) in [(None, Size::Larger, 8), (Some(1400), Size::Larger, 8), (Some(560), Size::Larger, 4), (Some(646), Size::Larger, 5), (Some(557), Size::Large, 5), (Some(300), Size::Normal, 2), (Some(100), Size::Normal, 1)] {
        platform::FREE.set(free);
        s.app.settings.size = size;
        s.app.settings.opens_on = Tab::Passwords;
        s.event(Event::Opened);
        assert_eq!(s.app.room(), rows, "{free:?}");
        let fits = |s: &Screen| free.is_none_or(|free| free < 200 || s.app.size.y <= free as f32);
        s.app.say("Something short.");
        s.wait(2);
        assert!(fits(&s), "{free:?}: {}", s.app.size.y);
        s.app.note = None;
        s.write("site");
        assert!(fits(&s), "{free:?}: {}", s.app.size.y);
        s.keys(&[Key::ArrowDown; 12]);
        assert!(s.app.selected == 12 && s.app.selected < s.app.scrolled + rows);
        s.app.leave();
    }
    platform::FREE.set(None);
}

#[test]
fn unlocked_where_it_opened_it_is_as_high_as_ever() {
    let mut s = Screen::with(many(8), Vec::new(), Vec::new());
    s.app.settings.opens_on = Tab::Passwords;
    s.event(Event::Opened);
    let open = s.app.size.y;
    s.app.remember = true;
    for _ in 0..2 {
        s.app.leave();
        s.app.lock_up(false);
        s.event(Event::Opened);
        assert!(s.app.unlocking());
        s.write("correct horse");
        s.keys(&[Key::Enter]);
        s.wait(5);
        assert!(!s.app.unlocking());
        assert_eq!(s.app.size.y, open);
    }
}

#[test]
fn saved_under_another_name_it_still_shows() {
    let mut s = Screen::with(vec![login("GitHub", "sam", "x"), login("GitLab", "kim", "y")], Vec::new(), Vec::new());
    s.settings(Section::Passwords);
    s.write("git");
    let row = s.app.rows.iter().find(|r| r.name == "GitHub").unwrap().clone();
    s.app.edit_row(&row);
    let Page::Entry(mut draft) = std::mem::replace(&mut s.app.page, Page::List) else { panic!() };
    draft.fill("Work", "sam", "x", &[]);
    s.app.save_entry(&mut draft);
    s.wait(2);
    assert!(s.app.query.is_empty() && s.sees("Work") && s.note() == "Work saved.");
    // The large one beside the list, and not only its line in there.
    assert!(s.texts.iter().any(|(text, spot)| text == "Work" && spot.min.x > 440.0));
}

#[test]
fn shift_enter_never_copies_a_password() {
    let mut s = Screen::with(github(), Vec::new(), Vec::new());
    s.app.take_row(&s.app.shown(), Take::Code);
    assert_eq!((s.note(), s.app.copied.is_none()), ("There's no code with this one.", true));
}

#[test]
fn a_group_put_back_keeps_its_login() {
    let mut s = Screen::with(github(), Vec::new(), vec![group("A", &["id GitHub sam"]), group("B", &[])]);
    s.settings(Section::Groups);
    s.click("A,");
    s.click("Delete group");
    let row = s.app.rows[0].clone();
    s.app.edit_row(&row);
    s.wait(1);
    s.click("Undo");
    let Page::Entry(mut draft) = std::mem::replace(&mut s.app.page, Page::List) else { panic!() };
    s.app.save_entry(&mut draft);
    assert_eq!(s.groups(), [("A", 1), ("B", 0)]);
}

/// The page for a new code, with these typed in.
fn typing(logins: Vec<Login>, site: &str, key: &str) -> Screen {
    let mut s = Screen::with(logins, Vec::new(), Vec::new());
    s.settings(Section::Codes);
    s.click("Add codes");
    s.fill("Name", site);
    s.fill("Key", key);
    s.wait(1);
    s
}

const TRY: &str = "Try it on the site";

#[test]
fn a_new_code_runs_before_its_saved() {
    let mut s = typing(github(), "Zebra", "JBSW Y3DP");
    // Even that much makes a code, but it isn't likely to be all of it.
    assert!(!s.sees(TRY));
    s.write(" EHPK 3PXP");
    s.wait(1);
    assert!(s.sees(TRY) && s.app.contents.accounts.is_empty());
    s.click("Copy the code");
    assert!(s.sees("Copied"));
    s.click("Save");
    assert!(matches!(s.app.page, Page::Settings) && s.app.contents.accounts.len() == 1);
    // And there it is, picked in the list.
    assert!(s.sees("Goes with") && s.app.browse.picked() == s.app.rows.iter().find(|r| r.name == "Zebra").map(Row::key).as_deref());
}

#[test]
fn a_key_that_isnt_saved_is_held_on_to() {
    let mut s = typing(github(), "Zebra", "");
    s.keys(&[Key::Escape]);
    assert!(matches!(s.app.page, Page::Settings));
    let mut s = typing(github(), "Zebra", KEYS[0]);
    s.keys(&[Key::Escape]);
    assert!(matches!(s.app.page, Page::TypeKey { .. }) && s.sees("Not saved yet"));
    // The popup over it changes nothing about that.
    s.event(Event::Opened);
    s.click("Settings");
    assert!(matches!(s.app.page, Page::TypeKey { .. }) && s.sees(TRY) && s.app.section == Section::Codes);
    s.keys(&[Key::Escape]);
    s.keys(&[Key::Escape]);
    assert!(matches!(s.app.page, Page::Settings) && s.app.contents.accounts.is_empty());
}

#[test]
fn a_code_the_site_may_ask_for_survives_locking() {
    let mut s = typing(github(), "Zebra", KEYS[0]);
    s.app.lock_up(false);
    s.wait(1);
    assert!(s.app.passwords.is_none() && s.app.contents.accounts.len() == 1 && s.note().contains("Zebra"));
    // Not what's clearly only half of one.
    let mut s = typing(github(), "Zebra", "JBSWY3DP");
    s.app.lock_up(false);
    assert!(s.app.contents.accounts.is_empty());
}

#[test]
fn googles_codes_come_in_parts() {
    let mut s = typing(github(), "", "");
    s.app.add(vec![code("Zebra", "kim", KEYS[0])], Some((1, 3)), Vec::new());
    s.wait(2);
    assert!(matches!(s.app.page, Page::TypeKey { .. }) && s.sees("2 more Google codes to scan."));
    s.app.add(vec![code("Netflix", "kim", KEYS[1])], Some((2, 3)), Vec::new());
    s.wait(2);
    assert!(s.sees("1 more Google code to scan."));
    s.app.add(vec![code("Netflix", "kim", KEYS[1])], Some((3, 3)), Vec::new());
    s.wait(2);
    assert!(matches!(s.app.page, Page::Settings) && s.app.contents.accounts.len() == 2);
    // In the popup there's only the message to say so.
    s.app.close_settings();
    s.app.add(vec![code("Uber", "kim", "KRSXG5CTMVRXEZLU")], Some((1, 2)), Vec::new());
    assert!(s.note().contains("1 more Google code to scan."));
}

/// An export of three that was never finished, and later another one of two.
#[test]
fn parts_of_an_earlier_export_dont_count() {
    let mut s = typing(github(), "", "");
    s.app.import(&[google("Zebra", 0, 3), google("Netflix", 1, 3)]);
    s.app.close_settings();
    s.app.import(&[google("Uber", 0, 2)]);
    assert!(s.note().contains("1 more Google code to scan."), "{}", s.note());
    s.app.import(&[google("Bank", 1, 2)]);
    assert!(!s.note().contains("more Google"), "{}", s.note());
}

#[test]
fn unusual_codes_are_under_more() {
    let mut s = typing(github(), "Zebra", KEYS[0]);
    s.wait(1);
    s.click("More");
    s.click("Kind: Counter");
    s.click("Length: 8");
    s.wait(1);
    // Each one works once, so what was tried on the site isn't handed out again.
    s.click("Copy the code");
    s.click("Save");
    let account = &s.app.contents.accounts[0];
    assert!(account.kind == Kind::Counter { next: 1 } && account.digits == 8 && account.issuer == "Zebra");
}

#[test]
fn steam_has_a_key_of_its_own() {
    let mut s = typing(github(), "", "");
    s.wait(1);
    s.click("More");
    s.click("Kind: Steam");
    s.wait(1);
    assert!(s.sees("Choose a maFile"));
    s.click("Kind: Usual");
    s.wait(1);
    assert!(s.sees("Choose a file"));
    s.click("Kind: Steam");
    s.fill("Key", "MDEyMzQ1Njc4OWFiY2RlZmdoaWo=");
    s.click("Save");
    let account = &s.app.contents.accounts[0];
    assert!(account.kind == Kind::Steam && account.issuer == "Steam" && account.digits == 5);
}

#[test]
fn a_link_without_names_takes_the_ones_typed() {
    let mut s = typing(github(), "Zebra", "");
    s.frame(vec![E::Paste(format!("otpauth://totp/kim?secret={}", KEYS[0]))]);
    let account = &s.app.contents.accounts[0];
    assert!(account.issuer == "Zebra" && account.name == "kim");
}

#[test]
fn a_login_gets_a_code_thats_here() {
    let mut s = Screen::with(vec![login("Netflix", "sam", "x")], vec![code("Zebra", "kim", KEYS[0])], Vec::new());
    s.settings(Section::Passwords);
    s.click("Add a code");
    assert!(matches!(s.app.page, Page::Pick { .. }) && s.sees("Or one you have"));
    s.click("New code");
    assert!(matches!(s.app.page, Page::TypeKey { login: Some(_), .. }) && s.sees("New code"));
    s.keys(&[Key::Escape]);
    // The same spot twice in a row is a double click, which isn't meant for whatever has come there.
    s.time += 1.0;
    s.click("Zebra kim");
    assert!(s.app.rows.len() == 1 && matches!(s.app.page, Page::Settings));
}

#[test]
fn looking_for_a_match_doesnt_lose_the_code() {
    let mut s = Screen::with(vec![login("Netflix", "sam@gmail.com", "x"), login("Uber", "", "y")], vec![code("Netflix", "kim@home.example", KEYS[0]), code("Zebra", "kim", KEYS[1])], Vec::new());
    s.settings(Section::Codes);
    s.click("Match codes");
    s.click("Choose: Zebra");
    s.keys(&[Key::Escape]);
    s.time += 1.0;
    s.click("Choose: Zebra");
    s.time += 1.0;
    s.click("Uber");
    let Page::Merge { found } = &s.app.page else { panic!() };
    assert_eq!(found.len(), 1);
    s.click("Netflix with");
    s.click("Join 1");
    assert!(s.app.rows.len() == 2 && s.app.rows.iter().all(|r| r.login.is_some() && r.code.is_some()));
}

// ------------------------------------------------------------ with as many as people really have

#[test]
fn typing_in_the_list_starts_at_the_best() {
    let mut logins = many(60);
    logins.push(login("Epic", "sam", "pw"));
    logins.push(login("Epic", "pip", "pw"));
    let mut s = Screen::with(logins, Vec::new(), Vec::new());
    s.settings(Section::Passwords);
    s.keys(&[Key::ArrowDown; 40]);
    s.wait(3);
    assert!(s.sees("Site 38") && !s.sees("Site 00"));
    // The one that was open fits too, but it isn't what was asked for.
    s.write("site");
    assert!(s.sees("Site 00"));
    s.keys(&[Key::Backspace; 4]);
    s.write("epic");
    // Once that's cleared, what it found is still the one that's open, and in view.
    s.keys(&[Key::Backspace; 4]);
    s.wait(3);
    assert_eq!(s.app.query, "");
    assert_eq!(s.texts.iter().filter(|(t, _)| t == "Epic").count(), 3, "two in the list, and the one beside it");
}

#[test]
fn removing_what_was_looked_up_clears_the_search() {
    let mut s = Screen::with(vec![login("GitHub", "sam", "x"), login("Zebra", "sam", "y")], Vec::new(), Vec::new());
    s.settings(Section::Passwords);
    s.write("zebra");
    s.click("Edit");
    s.click("Remove this password");
    assert_eq!(s.app.query, "");
    assert!(s.sees("Zebra removed.") && s.sees("GitHub") && !s.sees("Nothing matches"));
}

#[test]
fn a_group_opens_at_its_first_login() {
    let mut s = Screen::with(many(60), Vec::new(), vec![group("Work", &["id Site 05 sam"])]);
    s.settings(Section::Groups);
    s.click("New group");
    s.frame(vec![E::PointerMoved(pos2(500.0, 350.0))]);
    s.frame(vec![E::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: vec2(0.0, -600.0), modifiers: Modifiers::NONE, phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel }]);
    s.wait(40);
    assert!(!s.sees("Site 00"));
    s.keys(&[Key::Escape]);
    s.click("Work,");
    assert!(s.sees("Site 05"));
}

#[test]
fn gmail_goes_without_saying_everywhere() {
    let mut s = Screen::with(vec![login("GitHub", "sam@gmail.com", "same one"), login("Reddit", "pip@gmail.com", "same one")], Vec::new(), vec![group("Work", &["id GitHub sam@gmail.com"])]);
    let row = s.app.rows[0].clone();
    s.app.go(Page::Login(Box::new(row)));
    s.wait(2);
    assert!(s.sees("Username") && s.sees("sam") && !s.sees("@gmail.com"));
    s.settings(Section::Groups);
    s.click("Work,");
    assert!(s.sees("sam") && !s.sees("@gmail.com"));
    s.keys(&[Key::Escape]);
    s.app.go(Page::Checkup(checkup::Kind::Reused));
    s.wait(2);
    assert!(s.sees("pip") && !s.sees("@gmail.com"));
    s.app.settings.whole_addresses = true;
    s.wait(1);
    assert!(s.sees("pip@gmail.com"));
}

#[test]
fn a_click_beside_the_box_keeps_the_typing() {
    let mut s = Screen::with(github(), Vec::new(), Vec::new());
    s.app.lock_up(true);
    s.wait(2);
    s.click_at(pos2(2.0, 300.0));
    s.write("abc");
    assert_eq!(s.app.first.as_str(), "abc");
}

#[test]
fn a_long_group_name_leaves_room_to_type() {
    let mut s = Screen::with(github(), Vec::new(), vec![group("Streaming and television", &["id GitHub sam"]), group("Work", &["id GitHub sam"])]);
    s.write("work");
    assert!(s.sees("GitHub") && s.sees("Backspace leaves") && s.sees("Work"));
    s.keys(&[Key::Backspace]);
    s.write("streaming and television");
    // There's still room to type, and for the plus.
    let spot = |name: &str| s.parts.iter().find(|(n, _)| n == name).unwrap().1;
    assert!(spot("Leave Streaming and television").max.x < WIDTH - 110.0 && spot("Add a password").max.x < WIDTH - SIDE);
}

#[test]
fn undo_goes_back_to_where_it_was() {
    let mut s = Screen::with(many(60), Vec::new(), Vec::new());
    s.settings(Section::Passwords);
    s.write("site 40");
    s.click("Edit");
    s.click("Remove this password");
    s.click("Undo");
    s.wait(3);
    assert_eq!(s.texts.iter().filter(|(t, _)| t == "Site 40").count(), 2, "in the list, and beside it");
}

#[test]
fn a_damaged_file_leads_to_an_earlier_copy() {
    for gone in [false, true] {
        let mut s = Screen::with(github(), Vec::new(), Vec::new());
        // Changed once more, so that there's a copy.
        s.app.edit(|_, open| open.unwrap().logins.push(login("Zebra", "kim", "y")));
        s.app.lock_up(true);
        let path = s.app.vault_path();
        if gone {
            std::fs::remove_file(&path).unwrap();
        } else {
            std::fs::write(&path, b"no longer a vault").unwrap();
        }
        s.wait(2);
        s.write("correct horse");
        s.keys(&[Key::Enter]);
        s.wait(2);
        s.click("Use an earlier copy");
        s.wait(2);
        assert!(matches!(s.app.page, Page::Recover(_)) && s.sees("Last save"), "{:?}", s.texts);
        s.click("Last save");
        s.wait(2);
        s.write("correct horse");
        s.keys(&[Key::Enter]);
        s.wait(2);
        s.click("Use this copy");
        s.wait(2);
        assert!(matches!(s.app.page, Page::List) && s.sees("GitHub") && s.sees("Zebra"), "{:?}", s.texts);
    }
}

/// The passwords are the same, but what was thrown out of the bin since is only in the copy.
#[test]
fn a_copy_with_more_in_the_bin_isnt_the_same() {
    let mut s = Screen::with(github(), Vec::new(), Vec::new());
    s.app.edit(|_, open| open.unwrap().removed.push(login("Zebra", "kim", "y")));
    let bytes = vault::read(&s.app.vault_path()).unwrap();
    s.settings(Section::Import);
    for same in [true, false] {
        let opened = Box::new(vault::open(&bytes, "correct horse").ok().unwrap());
        s.app.go(Page::Recover(Box::new(recover::Step::Ready { what: "Start of today".into(), bytes: bytes.clone(), opened })));
        s.wait(2);
        assert_eq!((s.sees("It's the same as what you have now."), s.sees("Go back to this")), (same, !same));
        assert!(s.app.empty_bin());
    }
    s.click("Go back to this");
    assert_eq!(s.app.passwords.as_ref().unwrap().removed.len(), 1);
}

#[test]
fn what_tells_them_apart_stays_in_sight() {
    let mut s = Screen::with(vec![login("Epic Games Launcher (main)", "sam@gmail.com", "x"), login("Epic Games Launcher (older)", "", "y")], Vec::new(), Vec::new());
    s.wait(1);
    assert!(s.sees("main · sam") && s.texts.iter().any(|(t, _)| t == "older"), "{:?}", s.texts);
    s.settings(Section::Passwords);
    assert!(s.sees("Epic Games Launcher") && !s.sees("@gmail.com"));
}

/// The icon at the top of a form: a place for one, then the logo of what's typed, then whatever is picked.
#[test]
fn an_icon_can_be_picked_and_stays() {
    let mut s = mixed();
    s.app.open_settings(Section::Passwords);
    s.wait(1);
    s.click("New password");
    s.wait(1);
    s.write("google");
    s.wait(1);
    s.click("Change the icon");
    s.wait(1);
    assert!(s.app.picker.is_some() && s.sees("Simple") && s.sees("Logos"));
    // Escape only closes the menu.
    s.keys(&[Key::Escape]);
    s.wait(1);
    assert!(s.app.picker.is_none() && matches!(s.app.page, Page::Entry(_)));
    s.click("Change the icon");
    s.wait(1);
    s.click("Colour 3");
    s.click("Colour 3");
    s.write("controller");
    s.wait(2);
    s.click("game");
    s.wait(1);
    assert!(s.app.picker.is_none());
    s.click("Save");
    s.wait(1);
    let made = s.app.logins().iter().find(|l| l.title == "google").expect("it was saved").clone();
    assert_eq!(made.icon.as_deref(), Some("plain:game:1"));
    let icon = |app: &App| app.rows.iter().find(|r| r.name == "google").unwrap().icon;
    assert_eq!(icon(&s.app), icons::chosen("plain:game:1"));
    // It's in the file, and what goes by itself is only a click away.
    let bytes = vault::read(&s.app.vault_path()).unwrap();
    let (_, open, _) = vault::open(&bytes, "correct horse").unwrap();
    assert!(open.logins.contains(&made));
    let row = s.app.rows.iter().find(|r| r.name == "google").unwrap().clone();
    s.app.edit_row(&row);
    s.wait(1);
    s.click("Change the icon");
    s.wait(1);
    s.click("Automatic");
    s.wait(1);
    s.click("Save");
    s.wait(1);
    assert_eq!(icon(&s.app), icons::find("Google", ""));
}

/// A picture of one colour, as a file.
fn picture(shade: u8) -> Vec<u8> {
    let mut out = Vec::new();
    image::RgbaImage::from_pixel(80, 80, image::Rgba([shade, 120, 220, 255])).write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).unwrap();
    out
}

impl Screen {
    /// Until the pictures that were given to it are taken in.
    fn logos_in(&mut self) {
        for _ in 0..500 {
            self.wait(1);
            if self.app.coming.is_none() {
                return self.wait(2);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("it's still busy");
    }

    fn put_file(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.app.folder.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, bytes).unwrap();
        path
    }
}

#[test]
fn a_logo_of_ones_own() {
    let mut s = mixed();
    s.settings(Section::Passwords);
    s.click("New password");
    s.write("Pebble Bakery");
    s.click("Change the icon");
    assert!(s.sees("Add your own logo") && !s.sees("Yours"));
    // Something that isn't a picture is said right there.
    let path = s.put_file("picked/a.png", b"no picture");
    s.app.logo_from_file(path);
    s.logos_in();
    assert!(s.sees("That doesn't work") && s.app.picker.is_some() && s.app.passwords.as_ref().unwrap().logos.is_empty());
    // One that is becomes its icon, named after it, and the menu goes.
    let path = s.put_file("picked/x1.png", &picture(1));
    s.app.logo_from_file(path);
    s.logos_in();
    assert!(s.app.picker.is_none());
    s.click("Save");
    let open = s.app.passwords.clone().unwrap();
    assert_eq!(open.logos.len(), 1);
    assert_eq!(open.logos[0].name, "Pebble Bakery");
    let made = open.logins.iter().find(|l| l.title == "Pebble Bakery").unwrap();
    assert_eq!(made.icon, Some(format!("own:{}", open.logos[0].id)));
    assert!(icons::is_own(s.app.rows.iter().find(|r| r.name == "Pebble Bakery").unwrap().icon.unwrap()));
    // It's in the file, and not where it could be read without the master password.
    let (contents, kept, _) = vault::open(&vault::read(&s.app.vault_path()).unwrap(), "correct horse").unwrap();
    assert!(kept.logos == open.logos && contents.logos.is_empty());
    // Locked, there's nothing of it left in here.
    s.app.lock_up(false);
    assert!(icons::all_own().is_empty() && s.app.pictures.keys().all(|icon| !icons::is_own(*icon)));
}

/// On another PC, or after removing it, a backup is what still has the picture.
#[test]
fn a_backup_brings_ones_own_logos_along() {
    let mut s = Screen::with(vec![login("Till", "sam", "x"), login("Pebble", "sam", "y")], vec![code("Fern", "sam", KEYS[0])], Vec::new());
    let [till, pebble, fern, gone] = [3, 4, 5, 6].map(|shade| own::Logo::make(&picture(shade), ["", "Pebble", "Fern", "Gone"][usize::from(shade) - 3]).unwrap());
    let kept = format!("own:{}", till.id);
    let all = [till, pebble, fern, gone.clone()];
    s.app.edit(|contents, mut passwords| {
        for logo in all {
            assert!(own::add(contents, passwords.as_deref_mut(), logo));
        }
        passwords.unwrap().logins[0].icon = Some(kept);
    });
    let backup = s.app.folder.join("a.vault");
    s.app.write_backup(&backup).unwrap();
    let mut other = Screen::with(vec![login("Router", "admin", "z")], Vec::new(), Vec::new());
    // This one was removed here on purpose.
    other.app.edit(|contents, passwords| own::remove(contents, passwords, &gone.id));
    other.app.in_settings = true;
    other.app.import_now(&backup, "correct horse").unwrap();
    assert_eq!(other.app.rows.len(), 4);
    assert!(other.app.rows.iter().all(|row| row.name == "Router" || row.icon.is_some_and(icons::is_own)), "{:?}", other.app.rows);
    let logos = &other.app.passwords.as_ref().unwrap().logos;
    assert_eq!(logos.iter().map(|logo| logo.name.as_str()).collect::<Vec<_>>(), ["Fern", "Pebble", ""]);
}

#[test]
fn what_ones_own_logo_goes_with() {
    let mut s = Screen::with(vec![login("Till", "sam", "x"), login("Office", "sam", "y")], Vec::new(), Vec::new());
    let new = own::Logo::make(&picture(3), "Pebble").unwrap();
    s.app.edit(|contents, passwords| assert!(own::add(contents, passwords, new)));
    let icon = |s: &Screen, name: &str| s.app.rows.iter().find(|r| r.name == name).unwrap().icon.filter(|i| icons::is_own(*i));
    assert_eq!(icon(&s, "Till"), None);
    s.settings(Section::Passwords);
    s.click("New password");
    s.click("Change the icon");
    s.click("Change Pebble");
    assert!(s.sees("Your logo"));
    s.click("Also for");
    s.write("till, office");
    s.click("Done");
    assert!(s.sees("Yours") && s.app.picker.is_some());
    assert!(icon(&s, "Till").is_some() && icon(&s, "Office").is_some());
    // Escape first leaves this page, then the menu.
    s.click("Change Pebble");
    s.keys(&[Key::Escape]);
    assert!(s.app.picker.as_ref().is_some_and(|menu| menu.change.is_none()));
    s.click("Change Pebble");
    s.click("Remove");
    assert_eq!(icons::all_own().len(), 1);
    s.click("Yes, remove it");
    assert!(icons::all_own().is_empty() && icon(&s, "Till").is_none() && s.sees("Add your own logo"));
}

#[test]
fn logos_from_the_folder_come_once() {
    let mut s = Screen::with(vec![login("Acme", "sam", "x")], vec![code("Fern Garden", "sam", KEYS[0])], Vec::new());
    s.put_file("logos/Acme, acme.example.png", &picture(5));
    s.put_file("logos/Fern Garden.png", &picture(6));
    s.app.lock_up(false);
    let unlock = |s: &mut Screen| {
        s.app.first = Zeroizing::new("correct horse".into());
        assert!(s.app.unlock());
        s.logos_in();
    };
    unlock(&mut s);
    assert!(s.note().contains("2 logos from your folder"), "{}", s.note());
    assert!(s.app.rows.iter().all(|row| row.icon.is_some_and(icons::is_own)));
    let saved = s.app.contents.saved;
    // The code's is still there while the passwords are locked, and only that one.
    s.app.lock_up(false);
    assert_eq!((s.app.rows.len(), icons::all_own().len()), (1, 1));
    assert!(s.app.rows[0].icon.is_some_and(icons::is_own));
    // Nothing new, so nothing is saved.
    unlock(&mut s);
    assert_eq!(s.app.contents.saved, saved);
    // One that's removed stays away, although its file is still there.
    let id = s.app.passwords.as_ref().unwrap().logos.iter().find(|l| l.name == "Acme").unwrap().id.clone();
    s.app.edit(|contents, passwords| own::remove(contents, passwords, &id));
    s.app.lock_up(false);
    unlock(&mut s);
    assert_eq!(s.app.passwords.as_ref().unwrap().logos.len(), 1);
}

#[test]
fn it_locks_while_a_picture_is_on_its_way() {
    let mut s = mixed();
    s.settings(Section::Passwords);
    s.click("New password");
    s.click("Change the icon");
    let path = s.put_file("picked/a.png", &picture(7));
    s.app.logo_from_file(path);
    s.app.remember = false;
    s.app.lock_up(true);
    s.logos_in();
    assert!(s.app.lock.is_none() && s.app.picker.is_none() && icons::all_own().is_empty());
}

#[test]
fn the_arrows_go_through_ones_own_as_well() {
    let mut s = mixed();
    for i in 0..11 {
        let new = own::Logo::make(&picture(10 + i), &format!("Mine {i}")).unwrap();
        s.app.edit(|contents, passwords| assert!(own::add(contents, passwords, new)));
    }
    s.settings(Section::Passwords);
    s.click("New password");
    s.write("Something");
    s.click("Change the icon");
    // The place to add one, the first of them, the row under it, whose end is short, and then the plain ones.
    s.keys(&[Key::ArrowDown, Key::ArrowRight, Key::ArrowRight, Key::ArrowRight, Key::ArrowRight, Key::ArrowDown]);
    s.keys(&[Key::ArrowDown, Key::ArrowUp, Key::ArrowUp]);
    s.keys(&[Key::ArrowDown, Key::Enter]);
    assert!(s.app.picker.is_none());
    let Page::Entry(draft) = &s.app.page else { panic!() };
    // Eleven of them after the place to add one: the last is the third on its row.
    let kept = draft.icon().clone().unwrap();
    assert_eq!(icons::chosen(&kept).and_then(icons::own).unwrap().name, "Mine 0");
}

#[test]
fn a_code_keeps_its_own_icon() {
    let mut s = Screen::with(Vec::new(), vec![code("My router", "me", "JBSWY3DPEHPK3PXP")], Vec::new());
    s.app.open_settings(Section::Codes);
    s.app.edit_code(0);
    s.wait(1);
    s.click("Change the icon");
    s.wait(1);
    s.write("wifi");
    s.wait(2);
    s.click("wifi");
    s.wait(1);
    s.click("Save");
    s.wait(1);
    assert_eq!(s.app.contents.accounts[0].icon.as_deref(), Some("plain:wifi:6"));
    assert_eq!(s.app.rows[0].icon, icons::chosen("plain:wifi:6"));
}

#[test]
fn ready_made_groups_take_one_click() {
    let mut s = Screen::with(vec![login("Steam", "sam", "a b c d e"), login("PayPal", "sam", "f g h i j"), login("Epic Games", "sam", "k l m n o")], Vec::new(), Vec::new());
    s.app.open_settings(Section::Groups);
    s.wait(1);
    s.click("Add Games, 2 logins");
    s.wait(1);
    let games = &s.app.contents.groups[0];
    assert_eq!((games.name.as_str(), games.members.len()), ("Games", 2));
    s.click("Add Money, 1 logins");
    s.wait(1);
    assert_eq!(s.app.contents.groups.len(), 2);
    assert!(!s.sees("Ready made"));
    s.click("Games, 2 logins");
    s.wait(1);
    assert!(matches!(s.app.page, Page::Group { at: Some(0), .. }));
}

/// The chest: a wrong password is shaken off, the right one opens it, and neither makes a sound unless they're on.
#[test]
fn the_door_answers() {
    let mut s = mixed();
    sound::HEARD.set(None);
    s.app.open_settings(Section::Passwords);
    s.app.forget_passwords();
    s.wait(2);
    s.write("not this");
    s.keys(&[Key::Enter]);
    s.wait(1);
    assert!(s.sees("isn't right") && s.app.passwords.is_none() && s.app.first.is_empty());
    assert_eq!(sound::HEARD.get(), None);
    s.app.settings.sounds = true;
    s.app.settle();
    s.write("nor this");
    s.keys(&[Key::Enter]);
    s.wait(1);
    assert_eq!(sound::HEARD.get(), Some(Sound::Wrong));
    s.write("correct horse");
    s.click("Unlock");
    s.wait(2);
    assert!(s.app.passwords.is_some() && matches!(s.app.page, Page::Settings));
    assert_eq!(sound::HEARD.get(), Some(Sound::Open));
}

#[test]
fn asked_to_stop() {
    let mut s = mixed();
    s.settings(Section::Passwords);
    s.app.new_entry();
    if let Page::Entry(draft) = &mut s.app.page {
        draft.taken = true;
    }
    s.wait(1);
    s.event(Event::Quit);
    assert!(!s.app.quitting && s.app.passwords.is_some());
    s.app.go(Page::List);
    s.event(Event::Quit);
    assert!(s.app.quitting && s.app.passwords.is_none());
}

/// Locking never waits for anything that moves or sounds: it's done by the end of the frame it was asked for in.
#[test]
fn locking_is_at_once() {
    let mut s = mixed();
    (s.app.settings.still, s.app.settings.sounds) = (false, true);
    s.app.settle();
    s.settings(Section::Security);
    let spot = s.parts.iter().find(|(name, _)| name == "Lock now").unwrap().1.center();
    let button = |pressed| E::PointerButton { pos: spot, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    s.frame(vec![E::PointerMoved(spot)]);
    s.frame(vec![button(true)]);
    s.frame(vec![button(false)]);
    assert!(s.app.passwords.is_none() && s.app.lock.is_none());
    assert_eq!(sound::HEARD.get(), Some(Sound::Lock));
    let mut s = mixed();
    (s.app.settings.still, s.app.settings.sounds) = (false, true);
    s.app.settle();
    s.tell.send(Event::Locked).unwrap();
    s.app.take_events();
    assert!(s.app.passwords.is_none());
    motion::settle(true);
}

#[test]
fn sounds_are_a_choice() {
    let mut s = mixed();
    assert!(!s.app.settings.sounds);
    s.settings(Section::General);
    sound::HEARD.set(None);
    s.click("After copying: Stay open");
    assert!(sound::HEARD.get().is_none() && !s.sees("Volume"));
    s.click("Sounds");
    assert_eq!(sound::HEARD.get(), Some(Sound::Open));
    s.wait(2);
    s.click("Volume: Quiet");
    assert!(saved(&s).sounds && saved(&s).volume == Volume::Quiet);
    s.click("After copying: Close");
    assert_eq!(sound::HEARD.get(), Some(Sound::Switch));
}

/// Numbers count up when their page opens, and end on what's true.
#[test]
fn numbers_count_up() {
    let mut s = Screen::with(many(9), Vec::new(), Vec::new());
    s.app.settings.still = false;
    s.app.settle();
    s.settings(Section::About);
    let tile = |s: &Screen| s.texts.iter().filter(|(t, r)| r.min.x > 200.0 && r.min.y > 200.0 && t.parse::<usize>().is_ok()).map(|(t, _)| t.parse::<usize>().unwrap()).max().unwrap();
    assert!(tile(&s) < 9);
    s.time += 1.0;
    s.wait(2);
    assert_eq!(tile(&s), 9);
    motion::settle(true);
}

#[test]
fn a_rows_page_by_keys() {
    let mut s = Screen::with(github(), Vec::new(), vec![group("A", &[]), group("B", &[])]);
    s.write("git");
    s.keys(&[Key::ArrowRight]);
    // At the end of what's typed there's nowhere else for it to go.
    assert!(matches!(s.app.page, Page::Login(_)) && s.sees("Username") && s.sees("Password"));
    s.click("Groups");
    s.click("B");
    assert_eq!(s.groups(), [("A", 0), ("B", 1)]);
    s.click("B");
    assert_eq!(s.groups(), [("A", 0), ("B", 0)]);
    s.keys(&[Key::Escape]);
    assert!(matches!(s.app.page, Page::Login(_)));
    s.keys(&[Key::ArrowLeft]);
    assert!(matches!(s.app.page, Page::List));
}

#[test]
fn a_copy_in_another_folder_once_a_day() {
    let mut s = Screen::with(github(), Vec::new(), Vec::new());
    let folder = std::env::temp_dir().join(format!("stash-second-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let copied = |s: &mut Screen| {
        s.app.copy_aside();
        for _ in 0..200 {
            s.app.copied_aside();
            if s.app.aside.is_none() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    // Not there, as when it's on something that isn't plugged in. It's tried again later.
    s.app.settings.second = Some(folder.clone());
    copied(&mut s);
    assert!(s.app.second_problem && s.app.settings.second_done == 0);
    std::fs::create_dir_all(&folder).unwrap();
    for day in 10..17 {
        std::fs::write(folder.join(format!("Stash copy 2020-01-{day}.vault")), "old").unwrap();
    }
    std::fs::write(folder.join("Stash copy of mine.vault"), "mine").unwrap();
    copied(&mut s);
    assert!(!s.app.second_problem && s.app.settings.second_done > 0);
    let mut names: Vec<String> = std::fs::read_dir(&folder).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    names.sort();
    // The newest five of its own, and nothing else is touched.
    assert_eq!(names.len(), 6);
    assert!(names[0] == "Stash copy 2020-01-13.vault" && names[5] == "Stash copy of mine.vault");
    // It opens with the master password, and once is enough for a day.
    let newest = std::fs::read(folder.join(&names[4])).unwrap();
    assert!(!newest.windows(6).any(|w| w == b"GitHub") && vault::open(&newest, "correct horse").is_ok());
    std::fs::remove_dir_all(&folder).unwrap();
    copied(&mut s);
    assert!(!s.app.second_problem);
}

#[test]
fn an_answer_about_another_folder_doesnt_count() {
    let mut s = Screen::with(github(), Vec::new(), Vec::new());
    let (send, receive) = mpsc::channel();
    (s.app.settings.second, s.app.aside) = (Some(std::env::temp_dir().join("a slow one")), Some(receive));
    s.settings(Section::Import);
    s.click("Stop: Also kept in");
    assert!(s.app.settings.second.is_none());
    let _ = send.send(Ok(()));
    s.wait(2);
    assert_eq!(s.app.settings.second_done, 0);
}

#[test]
fn a_popup_without_the_focus_goes_when_someone_clicks_beside_it() {
    let mut s = Screen::with(vec![login("Harbour", "sam", "made-up-1")], Vec::new(), Vec::new());
    s.app.query = "har".into();
    s.tell.send(Event::Beside).unwrap();
    s.app.take_events();
    assert!(s.app.query.is_empty(), "it closed");
    // The settings are an ordinary window, and stay. What's typed there isn't lost.
    s.app.open_settings(Section::General);
    s.app.query = "har".into();
    s.tell.send(Event::Beside).unwrap();
    s.app.take_events();
    assert!(s.app.in_settings && s.app.query == "har");
}

// ------------------------------------------------------------ what a third look found

#[test]
fn closing_it_oneself_isnt_news() {
    let mut s = mixed();
    s.app.settings.lock_closed = true;
    s.settings(Section::General);
    s.click("Close settings");
    s.event(Event::Opened);
    assert_eq!(s.note(), "");
    // From the taskbar, or with Alt and F4.
    let mut s = mixed();
    s.app.settings.lock_closed = true;
    s.settings(Section::General);
    s.app.go(Page::Keys);
    s.app.leave();
    s.event(Event::Opened);
    assert_eq!(s.note(), "");
    // Closed by the lock it is, whatever page that was.
    let mut s = mixed();
    s.settings(Section::General);
    s.app.go(Page::Keys);
    s.app.lock_and_say("Locked.".into());
    s.event(Event::Opened);
    assert!(s.note().contains("settings were closed"), "{}", s.note());
}

#[test]
fn only_a_username_that_can_be_seen_is_picked() {
    let mut s = viewing((0..8).map(|i| login(&format!("Site {i}"), &format!("user{i}"), "x")).collect(), Vec::new(), Vec::new());
    s.click("New password");
    s.write("Zed");
    s.click("Usernames you use");
    s.keys(&[Key::ArrowDown; 7]);
    let seen: Vec<String> = s.parts.iter().filter_map(|(n, _)| n.strip_prefix("Use ").map(str::to_owned)).collect();
    s.keys(&[Key::Enter]);
    let Page::Entry(draft) = &s.app.page else { panic!() };
    assert!(seen.contains(&draft.username().to_owned()), "{} isn't in {seen:?}", draft.username());
}

#[test]
fn a_warning_isnt_made_into_an_undo() {
    const OLD: &str = "This file is older than your last save.";
    let over = |s: &mut Screen| {
        s.app.note.as_mut().unwrap().until = Instant::now();
        s.wait(1);
    };
    let remove: [(Section, &[&str], &str); 3] = [(Section::Passwords, &["Edit", "Remove this password"], "GitHub removed."), (Section::Codes, &["Edit", "Remove this code", "Remove the code"], "GitHub code removed."), (Section::Groups, &["A,", "Delete group"], "A deleted.")];
    for (section, press, said) in remove {
        for undo in [false, true] {
            let mut s = mixed();
            s.app.contents.groups = vec![group("A", &[])];
            s.settings(section);
            s.app.warn(OLD);
            press.iter().for_each(|name| s.click(name));
            assert!(s.note().starts_with(said) && s.app.note.as_ref().unwrap().undo.is_some(), "{}", s.note());
            if undo { s.click("Undo") } else { over(&mut s) }
            // It stays until it has been seen.
            assert!(s.note() == OLD && s.app.note.as_ref().unwrap().lasting(), "{}", s.note());
            assert_eq!((s.app.removed(), s.app.contents.groups.len()), (usize::from(!undo && section != Section::Groups), usize::from(undo || section != Section::Groups)));
        }
    }
    let mut s = mixed();
    s.app.warn(OLD);
    s.app.cut_short = Some("It locked before your changes were saved.");
    s.event(Event::Opened);
    assert!(s.note().starts_with("It locked"));
    over(&mut s);
    assert!(s.note() == OLD && s.app.note.as_ref().unwrap().lasting());
}

#[test]
fn the_seconds_go_on_without_the_boxes_emptying() {
    let mut s = mixed();
    s.app.settings.count_down = false;
    s.app.settle();
    for section in [Section::Codes, Section::Passwords] {
        s.settings(section);
        assert!(s.sees(" second"), "{:?}", s.texts);
        // The cursor makes it draw again as well, but only while this window is the one in use.
        s.focused = false;
        s.wait(3);
        assert!(s.delay <= Duration::from_secs(1), "{:?}", s.delay);
        s.focused = true;
    }
    popup::count_down(true);
}

#[test]
fn ctrl_enter_takes_what_was_typed_just_before_it() {
    let mut s = Screen::with(vec![login("Aaa", "kim", "pw"), login("Zed", "", "pw")], Vec::new(), Vec::new());
    s.frame(vec![E::Text("zed".into()), E::Key { key: Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::CTRL }]);
    assert!(s.note().contains("no username"), "{:?}", s.note());
}

#[test]
fn a_new_name_isnt_lost_by_looking_at_removing() {
    let mut s = Screen::with(Vec::new(), vec![code("GitHub", "sam", KEYS[0])], Vec::new());
    s.settings(Section::Codes);
    s.click("Edit");
    s.fill("Name", " two");
    s.click("Remove this code");
    assert!(matches!(s.app.page, Page::Code { .. }) && s.sees(entry::UNSAVED), "{:?}", s.texts);
    s.click("Remove this code");
    assert!(matches!(s.app.page, Page::Remove { .. }));
}

#[test]
fn no_taller_than_what_is_left() {
    let mut s = Screen::with(many(5), KEYS.iter().map(|key| code("Bank", "kim", key)).collect(), Vec::new());
    s.app.settings.opens_on = Tab::Passwords;
    s.event(Event::Opened);
    let before = s.app.size.y;
    s.settings(Section::Passwords);
    for _ in 0..4 {
        s.click("Edit");
        s.click("Remove this password");
    }
    s.event(Event::Opened);
    s.wait(2);
    assert_eq!(s.app.rows.len(), 3);
    // What's left are a password and two codes that share a name, which are the higher of the two pages.
    assert!(s.app.size.y <= before - ROW, "{} after {before}", s.app.size.y);
}

// ------------------------------------------------------------ what a fourth look found

#[test]
fn a_counter_code_is_saved_once() {
    let mut s = Screen::with(Vec::new(), vec![counter(7)], Vec::new());
    // Every save counts on from the last one, or goes by the clock if that's further.
    s.app.contents.saved = now().as_secs() * 2;
    let before = s.app.contents.saved;
    let row = s.app.rows[0].clone();
    s.app.copy_code(&row);
    assert_eq!((s.app.contents.accounts[0].kind, s.app.contents.saved - before), (Kind::Counter { next: 8 }, 1));
    let (there, _) = vault::open_codes(&vault::read(&s.app.vault_path()).unwrap(), s.app.lock.as_ref().unwrap().codes_key().clone()).ok().unwrap();
    assert_eq!(there.accounts[0].kind, Kind::Counter { next: 8 });
}

#[test]
fn a_wrong_password_is_forgotten_once_its_closed() {
    let mut s = mixed();
    s.app.lock_up(true);
    s.wait(2);
    s.write("not this");
    s.keys(&[Key::Enter]);
    assert!(s.sees("isn't right"));
    s.event(Event::Closed);
    s.event(Event::Opened);
    assert!(!s.sees("isn't right"), "{:?}", s.texts);
    // That the file is damaged is still so.
    std::fs::write(s.app.vault_path(), b"no longer a vault").unwrap();
    s.write("correct horse");
    s.keys(&[Key::Enter]);
    s.event(Event::Closed);
    s.event(Event::Opened);
    assert!(s.sees("damaged"), "{:?}", s.texts);
}

/// A link the way Google Authenticator makes them, with one account and which part it is. All of it is short enough for one byte each.
fn google(name: &str, part: u8, of: u8) -> String {
    let account = [&[0x0a, 20][..], &[name.as_bytes()[0]; 20], &[0x12, name.len() as u8], name.as_bytes(), &[0x20, 1, 0x28, 1, 0x30, 2]].concat();
    let whole = [&[0x0a, account.len() as u8][..], &account, &[0x10, 1, 0x18, of, 0x20, part]].concat();
    let letter = |bits: u32| char::from(b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"[bits as usize & 63]);
    let base64: String = whole.chunks(3).flat_map(|three| {
        let bits = three.iter().chain(&[0, 0]).take(3).fold(0, |all, byte| all << 8 | u32::from(*byte));
        (0..=three.len()).map(move |i| letter(bits >> (18 - 6 * i)))
    }).collect();
    format!("otpauth-migration://offline?data={}", base64.replace('+', "%2B"))
}

#[test]
fn every_part_in_one_paste_counts() {
    let mut s = typing(github(), "", "");
    s.app.import(&[[google("Zebra", 0, 3), google("Netflix", 1, 3)].join("\n")]);
    s.wait(2);
    assert!(s.sees("1 more Google code to scan."), "{:?}", s.texts);
    s.app.import(&[google("Uber", 2, 3)]);
    s.wait(2);
    assert!(matches!(s.app.page, Page::Settings) && s.app.contents.accounts.len() == 3);
    // All of them at once, as in one picture.
    s.app.close_settings();
    s.app.import(&[google("Bank", 3, 5), google("Shop", 4, 5), google("Mail", 0, 5), google("Post", 1, 5), google("Work", 2, 5)]);
    assert!(s.note().starts_with("5 codes added.") && !s.note().contains("more Google"), "{}", s.note());
}

#[test]
fn the_last_lines_on_the_two_tiles_are_level() {
    let mut s = mixed();
    s.settings(Section::Import);
    let top = |text: &str| s.texts.iter().find(|(t, _)| t == text).unwrap().1.min.y;
    assert_eq!(top("How to export from them ›"), top("Plain text, so not protected"));
}

/// A file window that's open until the answer is sent. Whoever has the other end can tell whether it was opened at all.
fn window(s: &mut Screen, what: For) -> mpsc::Sender<PathBuf> {
    let (send, receive) = mpsc::channel();
    s.app.ask(what, move |_| receive.recv().ok());
    send
}

/// Until its thread has said so.
fn answered(s: &mut Screen) {
    for _ in 0..500 {
        s.wait(1);
        if s.app.asking.is_none() {
            return;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    panic!("the answer never came");
}

#[test]
fn a_file_window_doesnt_hold_up_locking() {
    for idle in [false, true] {
        for what in [For::SaveBackup, For::SaveTable, For::Copies, For::Import] {
            let mut s = mixed();
            s.app.remember = false;
            s.settings(Section::Import);
            let picked = s.app.folder.join("picked");
            let window = window(&mut s, what);
            s.wait(2);
            assert!(s.app.passwords.is_some());
            if idle {
                s.app.last_touch = Instant::now().checked_sub(Duration::from_secs(16 * 60)).unwrap();
            }
            s.tell.send(if idle { Event::Tick } else { Event::Locked }).unwrap();
            s.app.take_events();
            assert!(s.app.passwords.is_none() && s.app.lock.is_none());
            // Opened again before anything was picked. It's no longer wanted, whatever comes.
            assert!(unlock(&mut s));
            window.send(picked.clone()).unwrap();
            answered(&mut s);
            assert!(!picked.exists() && !picked.with_extension("vault").exists() && s.app.settings.second.is_none());
            assert!(matches!(s.app.page, Page::List) && !s.app.in_settings);
        }
    }
}

fn unlock(s: &mut Screen) -> bool {
    *s.app.first = "correct horse".into();
    let open = s.app.unlock();
    s.app.go(Page::List);
    open
}

/// The answer itself may come after the time was up and before anything looked.
#[test]
fn an_answer_that_took_too_long_comes_to_nothing() {
    let mut s = mixed();
    s.settings(Section::Import);
    let picked = s.app.folder.join("picked.csv");
    let window = window(&mut s, For::SaveTable);
    s.app.last_touch = Instant::now().checked_sub(Duration::from_secs(16 * 60)).unwrap();
    window.send(picked.clone()).unwrap();
    answered(&mut s);
    assert!(!picked.exists() && s.app.passwords.is_none());
}

#[test]
fn one_file_window_at_a_time_and_nothing_behind_it() {
    let mut s = mixed();
    s.settings(Section::Import);
    let first = window(&mut s, For::SaveBackup);
    // Never opened, so the other end is gone at once.
    assert!(window(&mut s, For::SaveTable).send("a".into()).is_err());
    s.click("Export as plain text");
    s.keys(&[Key::Escape]);
    s.click("Close settings");
    assert!(s.app.in_settings && matches!(s.app.page, Page::Settings));
    let picked = s.app.folder.join("mine");
    first.send(picked.clone()).unwrap();
    answered(&mut s);
    assert!(s.note().starts_with("Saved.") && vault::is_vault(&std::fs::read(picked.with_extension("vault")).unwrap()));
    // And then everything can be pressed again, also when nothing was picked.
    drop(window(&mut s, For::Import));
    answered(&mut s);
    s.click("Export as plain text");
    assert!(matches!(&s.app.page, Page::Import(step) if matches!(**step, imports::Step::Table)));
}

/// Waiting for a file's password it stays when this locks, and so does the window for the key file that goes with it.
#[test]
fn a_key_file_is_picked_while_it_locks() {
    let mut s = mixed();
    s.app.remember = false;
    s.settings(Section::Import);
    let path = s.app.folder.join("theirs.kdbx");
    std::fs::write(&path, include_bytes!("../../tests/data/keepass2.kdbx")).unwrap();
    s.app.import_file(&s.ctx.clone(), path);
    for _ in 0..200 {
        s.wait(1);
        if s.sees("Key file") {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let window = window(&mut s, For::Key);
    s.app.last_touch = Instant::now().checked_sub(Duration::from_secs(16 * 60)).unwrap();
    s.event(Event::Tick);
    assert!(s.app.passwords.is_none() && s.app.lock.is_none());
    window.send("my.key".into()).unwrap();
    answered(&mut s);
    assert!(s.sees("my.key"), "{:?}", s.texts);
}

// ------------------------------------------------------------ a new version

/// A new version, as if it had been found.
pub fn found(s: &Screen, stage: renew::Stage) {
    s.app.updates.pretend("9.8.7", &["Finds logins quicker", "More logos"], stage);
}

fn words(s: &Screen) -> Vec<&str> {
    s.texts.iter().map(|(text, _)| text.as_str()).collect()
}

/// How tall the popup is.
fn tall(s: &Screen) -> f32 {
    s.app.size.y / s.ctx.pixels_per_point()
}

#[test]
fn a_new_version_is_told_about_in_the_corner() {
    let mut s = Screen::with(github(), Vec::new(), Vec::new());
    let before = (words(&s).len(), tall(&s));
    let cog = |s: &Screen| s.parts.iter().find(|(name, _)| name == "Settings").unwrap().1;
    let there = cog(&s);
    found(&s, renew::Stage::Found);
    s.wait(2);
    // Only the badge, where the settings' button was, which makes room.
    assert_eq!((words(&s).len(), tall(&s)), before);
    let badge = s.parts.iter().find(|(name, _)| name == "New version").unwrap().1;
    assert!(there.contains(badge.center()) && !cog(&s).intersects(badge) && s.app.updates.dot());
    assert!(!s.delay.is_zero(), "it rests");
    s.click("New version");
    s.wait(2);
    assert_eq!(words(&s), ["Smooth Stash 9.8.7", "Finds logins quicker", "More logos", "Later", "Update"]);
    assert_eq!(tall(&s), notice::PAGE);
    s.click("Update");
    assert_eq!(s.app.updates.stage(), renew::Stage::Getting(0));
    for (stage, said) in [
        (renew::Stage::Getting(62), &["Getting 9.8.7", "62%", "Stop"][..]),
        (renew::Stage::Ready, &["Got 9.8.7", "Waits until it’s free", "Stop"]),
        (renew::Stage::Starting, &["Starting 9.8.7", "One moment"]),
        (renew::Stage::Trouble("It didn’t start. The old one is back".into()), &["Didn’t update", "It didn’t start. The old one is back", "Later", "Again"]),
        (renew::Stage::Done, &["Smooth Stash is up to date", "This is the new version", "OK"]),
    ] {
        found(&s, stage.clone());
        s.wait(2);
        assert_eq!(words(&s), said);
        assert!(!s.delay.is_zero(), "{stage:?} wants another frame");
        let sheet = Rect::from_min_size(pos2(0.0, 0.0), vec2(WIDTH, notice::PAGE)).shrink(7.0);
        assert!(s.texts.iter().all(|(_, rect)| sheet.contains_rect(*rect)), "{stage:?} sticks out");
    }
    // Once it's been read that it's up to date, that goes.
    s.click("OK");
    s.wait(2);
    assert_ne!(s.app.updates.stage(), renew::Stage::Done);
    assert!(matches!(s.app.page, Page::List) && tall(&s) == before.1);
}

/// The badge goes, and it can still be had from the About page.
#[test]
fn later_leaves_it_on_the_about_page() {
    let mut s = Screen::with(github(), Vec::new(), Vec::new());
    found(&s, renew::Stage::Found);
    s.wait(2);
    s.click("New version");
    s.wait(2);
    s.click("Later");
    s.wait(2);
    assert!(s.app.updates.stage() == renew::Stage::Quiet && matches!(s.app.page, Page::List) && !s.app.updates.dot());
    assert!(!s.parts.iter().any(|(name, _)| name == "New version"));
    s.settings(Section::About);
    assert!(s.sees("Smooth Stash 9.8.7") && s.sees("More logos"));
    s.click("Update");
    assert_eq!(s.app.updates.stage(), renew::Stage::Getting(0));
    // While it's locked it can be had as well, and Escape goes back to where it was.
    s.app.lock_up(true);
    found(&s, renew::Stage::Found);
    s.event(Event::Opened);
    s.click("New version");
    s.wait(2);
    assert!(matches!(s.app.page, Page::News) && s.app.lock.is_none());
    s.keys(&[Key::Escape]);
    assert!(matches!(s.app.page, Page::Locked));
}

/// Every time it opens until there's an answer, and never after.
#[test]
fn it_asks_once_how_someone_wants_new_versions() {
    const ASKS: &str = "Keep Smooth Stash up to date?";
    for (answer, on, auto) in [("Automatically", true, true), ("Just tell me", true, false), ("No", false, false)] {
        let mut s = Screen::with(github(), Vec::new(), Vec::new());
        s.event(Event::Opened);
        s.wait(3);
        let small = tall(&s);
        assert!(!s.sees(ASKS));
        s.app.updates.pretend_new();
        for _ in 0..2 {
            s.app.leave();
            s.event(Event::Opened);
            s.wait(3);
            assert_eq!(tall(&s) - small, notice::ASK);
            assert!(s.sees(ASKS) && matches!(s.app.page, Page::List));
            assert!(!s.app.updates.on() && !s.app.folder.join("updates.json").exists(), "nothing goes online before that");
        }
        s.click(answer);
        s.wait(3);
        assert_eq!((s.app.updates.on(), s.app.updates.auto(), tall(&s)), (on, auto, small));
        assert!(!s.sees(ASKS) && matches!(s.app.page, Page::List));
        s.app.leave();
        s.event(Event::Opened);
        assert!(!s.sees(ASKS));
        s.settings(Section::About);
        if crate::NAME == "Smooth Stash" {
            assert!(!s.sees("Update automatically"), "Smooth owns updates");
            continue;
        }
        s.click("Update automatically");
        assert_eq!((s.app.updates.on(), s.app.updates.auto()), (on, !auto));
    }
}

#[test]
fn looking_for_versions_is_off_until_its_switched_on() {
    let mut s = Screen::with(github(), Vec::new(), Vec::new());
    s.settings(Section::About);
    let said = s.app.folder.join("updates.json");
    if crate::NAME == "Smooth Stash" {
        // Only Smooth may update the embedded helper.
        assert!(!s.app.updates.on() && !said.exists());
        assert!(!s.sees("Asks GitHub once a day") && !s.sees("Tell me about new versions"));
        return;
    }
    assert!(!s.app.updates.on() && !said.exists() && s.sees("Asks GitHub once a day"));
    s.click("Tell me about new versions");
    assert!(s.app.updates.on() && std::fs::read_to_string(&said).unwrap().contains("\"on\": true"));
    s.click("Tell me about new versions");
    assert!(!s.app.updates.on());
}

/// Not in the middle of anything, and it's locked before the new one starts.
#[test]
fn a_new_version_waits_and_finds_it_locked() {
    let mut s = Screen::with(github(), Vec::new(), Vec::new());
    assert!(s.app.is_free());
    s.write("git");
    assert!(!s.app.is_free());
    s.app.query.clear();
    s.settings(Section::Passwords);
    assert!(s.app.is_free());
    s.app.new_entry_for("Example".into());
    s.wait(2);
    assert!(!s.app.is_free(), "a login that's typed would be lost");
    s.app.go(Page::Settings);
    s.app.close_settings();
    s.app.remember = false;
    let read = |s: &Screen| ["vault.dat", SETTINGS].map(|name| std::fs::read(s.app.folder.join(name)).ok());
    s.app.save_settings();
    let before = read(&s);
    let lock = s.app.lock.clone();
    found(&s, renew::Stage::Starting);
    s.app.lend();
    assert!(s.app.lock.is_none() && s.app.passwords.is_none() && s.app.contents.accounts.is_empty());
    s.app.lock = lock;
    assert!(!s.app.edit(|contents, _| contents.logins = 7), "the files are the new one's");
    s.app.settings.lock_after = 3;
    s.app.save_settings();
    s.app.lock = None;
    assert!(read(&s) == before);
    found(&s, renew::Stage::Trouble("It didn’t start. The old one is back".into()));
    s.app.lend();
    assert!(!s.app.lent && s.app.lock.is_none(), "it stays locked");
}

#[cfg(windows)]
#[test]
fn smooth_empty_tabs() {
    crate::TEST_HOST.set(true);
    let mut s = empty();
    assert!(s.sees("No passwords yet") && s.sees("Import"));
    s.click("2FA");
    assert!(s.sees("No 2FA accounts yet") && !s.sees("Add a password"));
    s.click("Add a code");
    assert!(s.app.in_settings && s.app.section == Section::Codes);
    crate::TEST_HOST.set(false);
}

#[test]
fn smooth_quick_search() {
    crate::TEST_HOST.set(true);
    let mut s = some();
    let height = s.app.size.y;
    assert!(!s.app.searching && !s.sees("Search"));
    s.click("Search");
    s.wait(3);
    assert!(s.app.searching && s.sees("Search") && s.app.size.y > height);
    s.write("git");
    assert_eq!(s.app.query, "git");
    s.keys(&[Key::Escape]);
    assert!(!s.app.searching && s.app.query.is_empty());
    s.write("disc");
    assert!(s.app.searching && s.app.query == "disc");
    s.click("Close search");
    assert!(!s.app.searching && s.app.query.is_empty());
    s.click("2FA");
    s.click("Search");
    s.write("git");
    assert_eq!(s.app.query, "git");
    s.event(Event::Closed);
    s.event(Event::Opened);
    assert!(!s.app.searching && s.app.query.is_empty());
    crate::TEST_HOST.set(false);
}

#[test]
fn smooth_sections_return_to_quick_tabs() {
    crate::TEST_HOST.set(true);
    let mut s = some();
    for (id, section) in [(5, Section::Phone), (1, Section::Passwords), (2, Section::Codes),
        (3, Section::Groups), (4, Section::Security), (6, Section::Import),
        (7, Section::General), (8, Section::Popup), (9, Section::About)] {
        s.tell.send(Event::Section(id, 1)).unwrap();
        s.wait(4);
        assert!(s.app.in_settings && s.app.section == section && matches!(s.app.page, Page::Settings), "section {id}");
        if id == 5 { assert!(s.sees("Google Drive")); }
        s.app.detach_settings();
        s.app.leave();
        s.tell.send(Event::Opened).unwrap();
        s.wait(4);
        assert!(matches!(s.app.page, Page::List) && !s.app.in_settings);
        assert!(s.sees("2FA") && s.sees("Passwords") && !s.sees("Google Drive"));
    }
    s.click("2FA");
    assert!(s.app.seen() == Tab::Codes);
    s.click("Passwords");
    assert!(s.app.seen() == Tab::Passwords);
    s.app.lock_up(true);
    s.tell.send(Event::Section(5, 1)).unwrap();
    s.wait(4);
    assert!(s.app.destination == Some(Section::Phone) && matches!(s.app.page, Page::Locked));
    s.tell.send(Event::Opened).unwrap();
    s.wait(4);
    assert!(s.app.destination.is_none() && !s.sees("Google Drive"));
    crate::TEST_HOST.set(false);
}

#[test]
fn smooth_drive_shared_lists() {
    use stash::drive::{connect, merge};
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    let salt = URL_SAFE_NO_PAD.encode([7; 32]);
    let mut phone = connect(&salt, "fixture only", &[]).unwrap();
    let mut contents = Contents::default();
    contents.accounts.push(code("Example", "Mobile", "JBSWY3DPEHPK3PXP"));
    let mut passwords = Passwords::default();
    passwords.logins.push(login("Example", "Mobile", "fixture"));
    let t = 1_800_000_000_000;
    let remote = merge(&mut phone, &mut contents, &mut passwords, &[], false, t).unwrap().letter.unwrap();
    let mut desktop = connect(&salt, "fixture only", std::slice::from_ref(&remote)).unwrap();
    let mut s = empty();
    let app = &mut s.app;
    let reply = merge(&mut desktop, &mut app.contents, app.passwords.as_mut().unwrap(), std::slice::from_ref(&remote), false, t+1000).unwrap().letter.unwrap();
    app.rebuild();
    assert!(app.rows.iter().any(|row| row.code.is_some()));
    assert_eq!(app.logins()[0].password.as_str(), "fixture");
    app.passwords.as_mut().unwrap().logins[0].set_password(Zeroizing::new("edited".into()), t/1000+2);
    let sent = merge(&mut desktop, &mut app.contents, app.passwords.as_mut().unwrap(), &[remote.clone(), reply], true, t+2000).unwrap().letter.unwrap();
    merge(&mut phone, &mut contents, &mut passwords, &[sent, remote], true, t+3000).unwrap();
    assert_eq!(passwords.logins[0].password.as_str(), "edited");
    assert_eq!(contents.accounts.len(), 1);
}

#[test]
fn smooth_embedded_editor_and_google() {
    crate::TEST_HOST.set(true);
    let original = look();
    let mut s = empty();
    s.click("Add a password");
    s.wait(20);
    assert!(matches!(s.app.page, Page::Entry(_)) && !s.app.browses());
    assert!(s.sees("New password") && !s.sees("Backup") && !s.sees("General"));
    s.fill("Name", "Smooth fixture");
    s.click("Save");
    assert!(s.app.logins().iter().any(|entry| entry.title == "Smooth fixture"));
    set_theme(false, [[246;3], [252;3], [255;3], [22;3], [80;3], [0,80,150], [255;3], [210;3]]);
    s.settings(Section::Phone);
    s.wait(20);
    assert!(s.sees("Google Drive") && s.sees("Continue with Google"));
    assert!(!s.sees("Choose JSON"));
    assert_eq!(settings::surface_color(), Color32::from_rgb(252,252,252));
    *LOOK.write().unwrap() = original;
    crate::TEST_HOST.set(false);
}

#[test]
fn an_empty_one_says_how_to_begin() {
    let mut s = empty();
    s.click("Add a password");
    assert!(s.app.in_settings && matches!(s.app.page, Page::Entry(_)));
    s.fill("Name", "Tennis club");
    s.click("Save");
    s.event(Event::Opened);
    assert!(s.sees("Tennis club") && !s.sees("Two-step sign-in"));
    let mut s = empty();
    s.click("Import");
    assert!(s.app.in_settings && s.app.section == Section::Import);
    let mut s = empty();
    s.click("Add a code");
    assert!(s.app.in_settings && s.app.section == Section::Codes && !matches!(s.app.page, Page::Settings));
    // The settings have both ways too.
    let mut s = empty();
    s.settings(Section::Passwords);
    assert!(s.sees("Import passwords"));
    s.click("Add a password");
    assert!(matches!(s.app.page, Page::Entry(_)));
    // One page can be empty while the other isn't.
    let mut s = Screen::with(github(), Vec::new(), Vec::new());
    s.click("2FA");
    assert!(s.sees("Two-step sign-in") && s.sees("Search"));
}

#[test]
fn started_quietly_the_first_page_waits_for_the_icon() {
    let mut s = Screen::with(Vec::new(), Vec::new(), Vec::new());
    let begin = |s: &Screen, name: &str, quietly| App::start(&s.ctx, s.app.window, s.app.folder.join(name), quietly);
    assert!(!begin(&s, "a", false).waiting);
    s.app = begin(&s, "b", true);
    let (tell, events) = mpsc::channel();
    (s.app.events, s.tell) = (events, tell);
    s.wait(2);
    assert!(s.app.waiting && matches!(s.app.page, Page::Setup) && s.sees("Choose a master password"));
    s.event(Event::Opened);
    assert!(!s.app.waiting && matches!(s.app.page, Page::Setup) && s.sees("Choose a master password"));
}

#[test]
fn nothing_of_a_list_is_kept_once_it_is_closed_or_locked() {
    let mut s = some();
    s.write("dis");
    assert!(s.app.shown().len() == 2 && s.app.looked.borrow().query == "dis");
    s.app.leave();
    let empty = |s: &Screen| s.app.looked.borrow().query.is_empty() && s.app.looked.borrow().lists.iter().all(Option::is_none);
    assert!(empty(&s));
    s.settings(Section::Passwords);
    assert!(!empty(&s));
    s.app.lock_up(true);
    assert!(empty(&s) && s.app.shown().is_empty() && s.app.listed(false).is_empty());
}

#[test]
fn where_the_icon_was_is_saved_once_it_closes() {
    let mut s = some();
    s.app.settings.anchor = Some((-7, -7));
    let path = s.app.folder.join(SETTINGS);
    let _ = std::fs::remove_file(&path);
    s.event(Event::Opened);
    s.wait(1);
    assert!(!path.exists(), "the popup doesn't wait for that");
    s.event(Event::Closed);
    assert!(path.exists() && s.app.settings.anchor == platform::anchor() && s.app.note.is_none());
}

#[test]
fn the_icon_has_a_menu() {
    let mut s = mixed();
    s.event(Event::Menu);
    for name in ["Open Smooth Stash", "Lock now", "Settings", "Quit Smooth Stash"] {
        assert!(s.sees(name), "{name}");
    }
    assert!(!s.sees("Netflix") && s.app.goes_by_itself());
    // Enter copies nothing from the list that's under it.
    s.keys(&[Key::Enter]);
    assert!(s.app.copied.is_none() && s.app.menu);
    s.click("Open Smooth Stash");
    assert!(!s.app.menu && s.sees("Netflix"));
    s.event(Event::Menu);
    s.click("Settings");
    assert!(s.app.in_settings && !s.app.menu && !s.sees("Quit"));
    s.event(Event::Menu);
    s.click("Lock now");
    assert!(s.app.passwords.is_none() && s.app.lock.is_none() && !s.app.menu);
    // Locked, it shows nothing but the way in and the way out.
    s.event(Event::Menu);
    assert!(s.sees("Open Smooth Stash") && s.sees("Quit Smooth Stash") && !s.sees("Settings") && !s.sees("Lock now"));
    s.keys(&[Key::Escape]);
    assert!(!s.app.menu);
    s.event(Event::Opened);
    assert!(!s.sees("Quit Smooth Stash") && matches!(s.app.page, Page::Locked));
    s.event(Event::Menu);
    s.click("Quit Smooth Stash");
    assert!(s.app.quitting);
}

#[test]
fn quitting_from_the_menu_loses_nothing() {
    let mut s = mixed();
    s.settings(Section::Passwords);
    s.app.new_entry();
    if let Page::Entry(draft) = &mut s.app.page {
        draft.taken = true;
    }
    s.wait(1);
    s.event(Event::Menu);
    s.click("Quit Smooth Stash");
    assert!(!s.app.quitting && !s.app.menu && s.note().contains("isn't saved yet"), "{}", s.note());
}

#[test]
fn it_can_be_quit_without_the_menu_too() {
    let mut s = mixed();
    s.settings(Section::About);
    assert!(!s.sees("Quit Smooth Stash"));
    s.app.settings.icon_settings = true;
    s.wait(2);
    s.click("Quit Smooth Stash");
    assert!(s.app.quitting && s.app.passwords.is_none());
}

#[test]
fn a_very_long_username_doesnt_hold_it_up() {
    let mut s = Screen::with(vec![login("Aaa", &"word ".repeat(4000), "pw")], Vec::new(), Vec::new());
    s.ctx.set_zoom_factor(1.1);
    let start = Instant::now();
    s.wait(1);
    assert!(start.elapsed() < Duration::from_secs(1), "{:?}", start.elapsed());
}

#[test]
fn many_codes_that_name_nobody_dont_slow_it_down() {
    let codes = (0..800).map(|i| code(&format!("Site {i}"), "", &otp::base32_encode(format!("secret number {i:05}").as_bytes()))).collect();
    let mut s = Screen::with(Vec::new(), codes, Vec::new());
    let start = Instant::now();
    s.wait(10);
    assert!(start.elapsed() < Duration::from_secs(1), "{:?}", start.elapsed());
}

/// Someone is changing the notes of the first login, and has gone to the popup meanwhile.
fn half_changed() -> Screen {
    let mut s = viewing(github(), Vec::new(), Vec::new());
    s.click("Edit");
    s.fill("Notes", "n");
    s.event(Event::Opened);
    assert!(s.app.unfinished.is_some());
    s
}

#[test]
fn changes_lost_to_the_lock_are_told_about_from_the_popup_too() {
    let mut s = half_changed();
    s.app.leave();
    s.app.last_touch = Instant::now() - Duration::from_secs(3600);
    s.event(Event::Tick);
    assert!(s.app.passwords.is_none());
    s.event(Event::Opened);
    assert_eq!(s.note(), "It locked before your changes were saved.");
}

#[test]
fn locking_from_the_menu_says_what_became_of_a_change() {
    let mut s = half_changed();
    s.event(Event::Menu);
    s.click("Lock now");
    s.event(Event::Opened);
    assert_eq!(s.note(), "It locked before your changes were saved.");
    // One with a password in it was saved, and that's worth knowing.
    let mut s = viewing(github(), Vec::new(), Vec::new());
    s.click("New password");
    s.write("Zed");
    s.event(Event::Menu);
    s.click("Lock now");
    s.event(Event::Opened);
    assert!(s.note().starts_with("Zed wasn't saved yet"), "{:?}", s.note());
}

#[test]
fn what_locking_did_is_said_in_the_settings_too() {
    let mut s = viewing(github(), Vec::new(), Vec::new());
    s.click("Edit");
    s.fill("Notes", "n");
    s.app.remember = true;
    s.app.lock_and_say("Locked.".into());
    assert!(s.app.lock.is_some());
    // A right click on the icon that goes straight to the settings.
    s.tell.send(Event::Opened).unwrap();
    s.event(Event::Settings);
    assert!(s.app.in_settings && s.note() == "It locked before your changes were saved.", "{:?}", s.note());
}

#[test]
fn locking_keeps_the_name_that_was_being_typed_over() {
    let mut s = viewing(github(), Vec::new(), Vec::new());
    s.click("Edit");
    let Page::Entry(draft) = &mut s.app.page else { panic!() };
    draft.fill("", "sam", "a new one", &[]);
    s.app.lock_up(false);
    assert!(unlock(&mut s));
    assert_eq!((s.app.logins()[0].title.as_str(), s.app.logins()[0].password.as_str()), ("GitHub", "a new one"));
}

#[test]
fn locking_keeps_a_key_typed_for_a_login() {
    let mut s = viewing(github(), Vec::new(), Vec::new());
    s.click("Edit");
    s.fill("Code", KEYS[0]);
    s.app.remember = true;
    s.app.lock_and_say("Locked.".into());
    assert_eq!(s.app.contents.accounts.len(), 1);
    assert!(s.note().starts_with("GitHub wasn't saved yet"), "{:?}", s.note());
}

#[test]
fn copying_in_the_settings_is_over_after_a_while() {
    let mut s = viewing(github(), Vec::new(), Vec::new());
    s.click("Copy the password");
    assert!(s.app.copied.is_some());
    s.app.copied.as_mut().unwrap().1 = Instant::now() - Duration::from_secs(3);
    s.wait(1);
    // A new version and changes from the phone wait for as long as it's there.
    assert!(s.app.copied.is_none() && s.app.is_free());
    // The code is still next in the popup, if there is one.
}

#[test]
fn a_password_shown_while_its_changed_is_covered_again() {
    let mut s = viewing(vec![login("Aaa", "sam", "first-secret")], Vec::new(), Vec::new());
    s.app.settings.cover_after = 5;
    s.click("Edit");
    s.click("Show password");
    assert!(written_out(&s, "first-secret"));
    s.app.peeked = Some(Instant::now() - Duration::from_secs(6));
    s.wait(2);
    assert!(!written_out(&s, "first-secret"));
}

#[test]
fn enter_takes_the_group_typed_just_before_it() {
    let mut s = viewing(github(), Vec::new(), vec![group("Games", &[]), group("Garden", &[])]);
    s.click("Edit");
    s.click("Another group");
    s.write("ga");
    s.frame(vec![E::Text("rden".into()), pressed(Key::Enter, true)]);
    s.wait(1);
    s.click("Save");
    assert_eq!(s.groups(), [("Games", 0), ("Garden", 1)]);
}

#[test]
fn a_group_without_a_name_keeps_what_the_popup_put_in_it() {
    let mut s = Screen::with([github(), many(1)].concat(), Vec::new(), vec![group("A", &["id GitHub sam"])]);
    s.settings(Section::Groups);
    s.click("A,");
    let Page::Group { group, .. } = &mut s.app.page else { panic!() };
    group.name.clear();
    s.event(Event::Opened);
    let row = s.app.rows.iter().find(|r| r.name == "Site 00").unwrap().clone();
    s.app.go(Page::Groups(Box::new(row)));
    s.wait(2);
    s.click("A");
    assert_eq!(s.groups(), [("A", 2)]);
    s.settings(Section::Groups);
    s.fill("Name", "B");
    s.keys(&[Key::Escape]);
    assert_eq!(s.groups(), [("B", 2)]);
}

#[test]
fn hebrew_and_arabic_can_be_deleted_from_the_end() {
    let delete = |key| E::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::CTRL };
    let mut s = mixed();
    s.event(Event::Opened);
    for word in ["שלום", "مرحبا"] {
        s.app.query.clear();
        s.write(word);
        s.keys(&[Key::End]);
        // There's no word after it.
        s.frame(vec![delete(Key::Delete)]);
        assert_eq!(s.app.query, word);
        s.keys(&[Key::End, Key::Backspace]);
        assert_eq!(s.app.query.chars().count(), word.chars().count() - 1);
    }
    s.app.query.clear();
    s.settings(Section::Passwords);
    s.click("New password");
    s.write("שלום");
    s.keys(&[Key::End, Key::Backspace]);
    s.fill("Notes", "שלום");
    s.keys(&[Key::End, Key::Backspace]);
    s.click("Save");
    let new = s.app.logins().last().unwrap();
    assert_eq!((new.title.as_str(), new.notes.as_str()), ("שלו", "שלו"));
}

#[test]
fn a_double_click_uses_one_code() {
    let mut s = Screen::with(Vec::new(), vec![counter(7)], Vec::new());
    s.settings(Section::Codes);
    s.click("Copy the code");
    s.click("Copy the code");
    assert_eq!(s.app.contents.accounts, [counter(8)]);
    // Later it's for another one.
    s.app.browse.copied.as_mut().unwrap().1 = Instant::now() - Duration::from_secs(2);
    s.wait(1);
    s.click("Copy the code");
    assert_eq!(s.app.contents.accounts, [counter(9)]);
}

/// Nobody may open it again for hours, so it can't wait for that.
#[test]
fn out_of_sight_it_covers_and_locks_all_the_same() {
    let mut s = viewing(vec![login("Aaa", "sam", "first-secret")], Vec::new(), Vec::new());
    s.app.settings.lock_closed = false;
    s.click("Show password");
    assert!(written_out(&s, "first-secret"));
    s.app.leave();
    assert!(!s.app.peek && s.app.passwords.is_some());
    s.app.last_touch = Instant::now().checked_sub(Duration::from_secs(16 * 60)).unwrap();
    s.event(Event::Tick);
    assert!(s.app.passwords.is_none() && s.app.lock.is_none());
}

#[test]
fn a_password_pasted_with_the_end_of_its_line() {
    let mut s = mixed();
    s.app.save().unwrap();
    let open = |s: &mut Screen, typed: &str| {
        s.app.lock_up(true);
        s.app.go(Page::Locked);
        *s.app.first = typed.into();
        s.app.unlock()
    };
    assert!(open(&mut s, "correct horse ") && open(&mut s, "correct horse"));
    assert!(!open(&mut s, " correct horse") && !open(&mut s, "correct hors ") && !open(&mut s, " "));
    // One that really ends with a space still opens, and only with it.
    let (contents, passwords) = (Contents::default(), Passwords::default());
    let lock = Lock::new("with a space ").unwrap();
    std::fs::write(s.app.vault_path(), vault::seal(&contents, Some(&passwords), &lock).unwrap().bytes).unwrap();
    assert!(open(&mut s, "with a space ") && !open(&mut s, "with a space"));
}

#[test]
fn a_new_password_is_pasted_without_the_end_of_its_line() {
    let mut s = viewing(vec![login("Aaa", "sam", "first-secret")], Vec::new(), Vec::new());
    s.click("Edit");
    let paste = |text: &str| {
        let mut input = RawInput { events: vec![E::Paste(text.into())], ..Default::default() };
        s.app.hold_still(&mut input);
        input.events
    };
    assert_eq!(paste("new-secret\r\n"), [E::Paste("new-secret".into())]);
    assert_eq!(paste(" kept \n"), [E::Paste(" kept ".into())]);
    assert_eq!(paste("two\nlines\n"), [E::Paste("two\nlines\n".into())]);
}

/// After a rest the first picture takes a moment, and whoever knows their password has begun by then.
#[test]
fn the_first_letters_of_the_password_count() {
    for (page, early) in [(Page::Locked, true), (Page::Locked, false), (Page::Unlock, true)] {
        let mut s = mixed();
        s.app.save().unwrap();
        s.app.lock_up(true);
        s.app.go(page);
        s.app.leave();
        s.tell.send(Event::Opened).unwrap();
        let (first, rest) = if early { ("correct horse", "") } else { ("corr", "ect horse") };
        s.frame(vec![E::Text(first.into())]);
        s.frame(vec![E::Text(rest.into())]);
        assert_eq!(s.app.first.as_str(), "correct horse");
        s.keys(&[Key::Enter]);
        assert!(s.app.passwords.is_some());
    }
}

#[test]
fn a_new_version_only_takes_over_while_nothing_is_open() {
    let mut s = mixed();
    let free = |s: &mut Screen, seen: bool| {
        s.app.tell_free(seen);
        s.app.said_free
    };
    assert!(!free(&mut s, false), "the passwords are open");
    s.app.lock_up(true);
    s.app.go(Page::Locked);
    assert!(free(&mut s, false) && !free(&mut s, true) && free(&mut s, false));
    s.app.first.push('c');
    assert!(!free(&mut s, false), "something's typed");
}

/// A look at another page would lose the import, so that takes a second click.
#[test]
fn leaving_an_import_that_isnt_added_yet_is_said_first() {
    for name in ["General", "Close settings"] {
        let mut s = Screen::with(github(), Vec::new(), Vec::new());
        s.settings(Section::Import);
        let path = s.app.folder.join("chrome.csv");
        std::fs::write(&path, "name,url,username,password,note\nexample,https://example.com,sam,pw,\n").unwrap();
        s.app.import_file(&s.ctx.clone(), path);
        for _ in 0..200 {
            s.wait(1);
            if s.sees("Add 1 password") {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        s.click(name);
        assert!(s.sees("Add 1 password") && s.sees("Nothing is added yet."), "{name}: {:?}", s.texts);
        s.click(name);
        assert!(!s.sees("Add 1 password"));
    }
}

#[test]
fn the_first_letters_of_a_new_password_count_too() {
    let setup = || {
        let mut s = empty();
        s.app.lock_up(true);
        std::fs::remove_file(s.app.vault_path()).unwrap();
        s.app.go(Page::Setup);
        s
    };
    let mut backup = setup();
    backup.app.backup = Some(Vec::new());
    for mut s in [setup(), backup] {
        s.tell.send(Event::Opened).unwrap();
        s.frame(vec![E::Text("corr".into())]);
        s.frame(vec![E::Text("ect".into())]);
        assert_eq!(s.app.first.as_str(), "correct");
    }
}
