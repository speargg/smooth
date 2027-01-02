//! The popup: a short list of logins or codes, and one search box under it.

mod adding;
mod asking;
mod checkup;
#[cfg(windows)]
mod cloud;
mod door;
mod browse;
mod entry;
mod grouping;
mod imports;
mod look;
mod menu;
mod mine;
mod motion;
mod opened;
pub(crate) mod notice;
mod paint;
mod pair;
mod phone;
mod pairs;
mod picker;
mod popup;
mod prefs;
mod preview;
mod recover;
mod session;
mod settings;
mod making;
mod sheet;
mod sound;
mod tags;
mod tiles;
mod welcome;
#[cfg(test)]
mod pictures;
#[cfg(test)]
mod phone_tests;
#[cfg(test)]
mod safety;
#[cfg(test)]
mod tests;

use crate::{
    fill::Said,
    platform::{self, Event, Shortcut, Window},
};
use eframe::egui::{self, Align2, Color32, CornerRadius, FontFamily, FontId, Key, Modifiers, Rect, RichText, Sense, Stroke, Vec2, pos2, vec2};
use serde::{Deserialize, Serialize};
use stash::{
    NAME,
    groups::{self, Group},
    icons,
    sounds::{Sound, Volume},
    logins::{Login, Passwords},
    otp::{self, Account, Kind},
    own,
    qr,
    rows::{self, Row},
    vault::{self, Contents, Lock},
};
use asking::{Asking, For};
use entry::Draft;
use settings::{Glyph, Section};
use std::{
    cell::{Cell, RefCell},
    collections::{BTreeSet, HashMap},
    path::{Path, PathBuf},
    rc::Rc,
    sync::mpsc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use zeroize::{Zeroize, Zeroizing};

pub const WIDTH: f32 = 304.0;
const VERSION: &str = env!("CARGO_PKG_VERSION");
const MARGIN: f32 = 8.0;
const ROW: f32 = 52.0;
/// How tall the popup's list is at most without its rows: the search box, the filters, two groups, and a line about something else.
const BESIDE_ROWS: f32 = 190.0;
/// How far the wheel has to turn to move the list by a row.
const PER_ROW: f32 = 20.0;
/// How many logos stay loaded while the popup is away. They're drawn again in no time.
const KEPT_LOGOS: usize = 32;
const AMBER: Color32 = Color32::from_rgb(0xFF, 0xC7, 0x5C);
const ERROR: Color32 = Color32::from_rgb(0xFF, 0xB0, 0xA4);

const SHORTEST_PASSWORD: usize = 8;

/// Kept beside the vault, unencrypted: nothing here says what accounts there are.
#[derive(Serialize, Deserialize)]
#[serde(default)]
struct Settings {
    anchor: Option<(i32, i32)>,
    /// The master password is the one KeePass has, from when this app read its file. Only used to say so.
    shared: bool,
    /// Minutes without use before locking, and seconds before a copied secret is wiped.
    lock_after: u64,
    clear_after: u64,
    /// How many logins to show before anything is typed.
    #[serde(rename = "rows")]
    first_look: usize,
    whole_addresses: bool,
    hide_codes: bool,
    /// Leaves its windows out of screenshots and screen sharing.
    unseen: bool,
    /// Nothing moves, for those who'd rather it didn't.
    still: bool,
    sounds: bool,
    /// When KeePass's own file was last brought in, in Unix seconds.
    brought: u64,
    /// A folder that gets a copy once a day, and when the last one was made.
    second: Option<PathBuf>,
    second_done: u64,
    #[serde(deserialize_with = "known")]
    shortcut: Shortcut,
    #[serde(deserialize_with = "known")]
    order: Order,
    #[serde(deserialize_with = "known")]
    after: After,
    /// The boxes of a code empty as its time runs out.
    count_down: bool,
    /// Locks whenever Windows does.
    with_windows: bool,
    #[serde(deserialize_with = "known")]
    volume: Volume,
    /// What a right click on the icon opens: the settings rather than the menu.
    icon_settings: bool,
    /// What the popup shows first.
    #[serde(deserialize_with = "known")]
    opens_on: Tab,
    /// Usernames are only in the popup where two logins have the same name.
    few_names: bool,
    /// The passwords are tiles in the popup, without usernames, and not a list.
    tiles: bool,
    #[serde(deserialize_with = "known")]
    size: Size,
    /// Seconds. After a password is copied, the same login's code is what's needed next.
    code_ready: u64,
    /// Locks as soon as the popup or the settings are closed.
    lock_closed: bool,
    /// Seconds until a password that's shown is covered again, or 0 for never.
    cover_after: u64,
    /// What a new password is made of.
    make_length: usize,
    make_symbols: bool,
    make_lookalikes: bool,
    /// How many copies stay in the folder picked for them.
    second_kept: usize,
    /// The folder that goes to the phone, when there's one linked. And whether writing the file in it was begun but never finished.
    phone: Option<PathBuf>,
    phone_half: bool,
    /// The shortcut looks for something to sign in to first.
    fills: bool,
}

/// How large everything is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
enum Size {
    #[default]
    Normal,
    Large,
    Larger,
}

impl Size {
    const ALL: [Self; 3] = [Self::Normal, Self::Large, Self::Larger];

    fn times(self) -> f32 {
        match self {
            Self::Normal => 1.0,
            Self::Large => 1.15,
            Self::Larger => 1.3,
        }
    }
}

/// What the list starts with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
enum Order {
    #[default]
    Used,
    Name,
}

/// What the popup does once something was copied.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
enum After {
    #[default]
    Close,
    /// Waits with the code if that was a password that has one.
    Code,
    Stay,
}

/// Something a later version chose means nothing here, which is no reason to forget all the rest.
fn known<'de, D: serde::Deserializer<'de>, T: serde::de::DeserializeOwned + Default>(from: D) -> Result<T, D::Error> {
    Ok(serde_json::from_value(serde_json::Value::deserialize(from)?).unwrap_or_default())
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            anchor: None,
            shared: false,
            lock_after: 15,
            clear_after: 30,
            first_look: 5,
            whole_addresses: false,
            hide_codes: false,
            unseen: false,
            still: false,
            sounds: false,
            brought: 0,
            second: None,
            second_done: 0,
            shortcut: Shortcut::default(),
            order: Order::default(),
            after: After::default(),
            count_down: true,
            with_windows: true,
            volume: Volume::Normal,
            icon_settings: false,
            opens_on: Tab::All,
            few_names: false,
            tiles: false,
            size: Size::Normal,
            code_ready: 90,
            lock_closed: false,
            cover_after: 0,
            make_length: 20,
            make_symbols: true,
            make_lookalikes: false,
            second_kept: vault::SECOND_KEPT,
            phone: None,
            phone_half: false,
            fills: true,
        }
    }
}

const SETTINGS: &str = "settings.json";
const DAMAGED: &str = "The file with your settings was damaged, so they're back to how they were at first.";

impl Settings {
    /// Nothing if the file is there but can't be read just now. One that can be and makes no sense is put aside, not written over, and
    /// then this says so.
    fn read(folder: &Path) -> Option<(Self, bool)> {
        let path = folder.join(SETTINGS);
        let bytes = match vault::read(&path) {
            Ok(bytes) => bytes,
            Err(_) if path.try_exists().is_ok_and(|there| !there) => return Some((Self::default(), false)),
            Err(_) => return None,
        };
        if let Ok(settings) = serde_json::from_slice::<Self>(&bytes) {
            return Some((settings.sensible(), false));
        }
        std::fs::rename(&path, folder.join("settings damaged.json")).ok()?;
        Some((Self::default(), true))
    }

    /// Nothing protects this file, so whatever it says, things still lock and copied secrets still get wiped.
    fn sensible(self) -> Self {
        Self {
            lock_after: self.lock_after.clamp(1, 60),
            clear_after: self.clear_after.clamp(5, 60),
            code_ready: self.code_ready.clamp(10, 300),
            // Anything else would be hard to tell from never.
            cover_after: self.cover_after.min(60),
            make_length: self.make_length.clamp(stash::make::SHORTEST, stash::make::LONGEST),
            second_kept: self.second_kept.clamp(vault::SECOND_KEPT, 60),
            shortcut: self.shortcut.allowed().unwrap_or_default(),
            ..self
        }
    }
}

/// Which page of the popup is showing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
enum Tab {
    /// The passwords, unless they're locked and there are codes to show meanwhile.
    #[default]
    All,
    Codes,
    Passwords,
}

enum Page {
    /// First start.
    Setup,
    Locked,
    /// Codes are showing, passwords still need the master password.
    Unlock,
    List,
    Login(Box<Row>),
    /// Which groups a login is in.
    Groups(Box<Row>),
    /// The section picked in the settings window.
    Settings,
    Group { at: Option<usize>, group: Group },
    Bin { sure: bool },
    /// Passwords that would be better changed.
    Checkup(checkup::Kind),
    /// A password being added or changed.
    Entry(Box<Draft>),
    /// A code being renamed, in the settings.
    Code { at: usize, issuer: String, name: String, icon: Option<String> },
    /// Which login a code goes with.
    Match { at: usize, then: Vec<Guess> },
    /// Codes that aren't with a login yet, each with the likeliest one and whether to join them.
    Merge { found: Vec<Guess> },
    /// A code for a login that has none.
    Pick { id: String, title: String, user: String },
    /// A code being added, perhaps for a login that has none.
    TypeKey { login: Option<String>, new: Box<adding::NewCode> },
    Remove { at: usize },
    Import(Box<imports::Step>),
    Recover(Box<recover::Step>),
    ShowQr { at: usize, size: usize, cells: Vec<bool> },
    ChangePassword,
    /// Linking a phone, or letting go of it.
    Phone(phone::Step),
    /// What new passwords are like, with one of them to look at.
    Making(Zeroizing<String>),
    /// The keys that work in the popup.
    Keys,
    /// What the new version brings.
    News,
}

/// A page to come back to from one further in, by what it's about: places in the lists shift when something's removed.
enum Stop {
    Login(String),
    Code(String),
    /// Finding a code for the login with this id.
    Pick(String),
    Menu(Box<Row>),
    Checkup(checkup::Kind),
}

/// What Enter asks for: by itself the password, or the code if that's what is next.
#[derive(Clone, Copy, PartialEq)]
enum Take {
    Next,
    Code,
    User,
}

struct Note {
    text: String,
    bad: bool,
    /// Something was just removed and is first in the bin, so it can still be put back.
    undo: Option<Gone>,
    until: Instant,
    /// What `warn` said before this came in front of it. It's there again after this.
    warning: Option<String>,
}

const CLOSED: &str = "It locked, so the settings were closed.";
const LOST: &str = "It locked before your changes were saved.";
const LASTING: Duration = Duration::from_secs(7 * 86_400);

impl Note {
    fn lasting(&self) -> bool {
        self.until > Instant::now() + LASTING / 2
    }
}

/// A code, the login it probably goes with, and whether that's what's wanted.
#[derive(Clone)]
pub struct Guess {
    code: String,
    login: Option<String>,
    on: bool,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Gone {
    Login(usize),
    Code(usize),
    /// The one in `App::lost_group`.
    Group,
}

/// The lists there are of what's looked for. They're made again when that or anything in them changes.
#[derive(Default)]
struct Looked {
    query: String,
    group: Option<usize>,
    /// The passwords and the codes in the popup, and both in the settings.
    lists: [Option<Rc<[Row]>>; 4],
}

pub struct App {
    folder: PathBuf,
    settings: Settings,
    /// Another program had the file with them when this started. Nothing is saved over it until it has been read.
    unread: bool,
    window: Window,
    ctx: egui::Context,
    events: mpsc::Receiver<Event>,
    updates: renew::Updates,
    /// It has let go of everything for a new version that's starting.
    lent: bool,
    /// What the icon's window says about that, see `tell_free`.
    said_free: bool,

    /// The file couldn't be opened, and there are copies of it.
    spares: bool,
    lock: Option<Lock>,
    contents: Contents,
    /// Nothing while they're locked.
    passwords: Option<Passwords>,
    exports: imports::Exports,
    rows: Vec<Row>,
    looked: RefCell<Looked>,
    /// What `alone` found, until the rows change: every code is held against every login for it.
    alone: Cell<Option<usize>>,
    /// The logins with a password that's easy to guess, kept for as long.
    easy: Option<Vec<usize>>,
    /// What the settings say when the popup opens.
    tab: Tab,
    /// Which side the list comes in from.
    side: f32,
    /// The page has had room for the note, so it isn't needed under it.
    noted: bool,
    /// How high the popup can be on its screen, in the screen's own dots, as it was when it opened. Nothing if that isn't known.
    free: Option<i32>,

    page: Page,
    trail: Vec<Stop>,
    /// The page changed while it was being drawn.
    moved: bool,
    /// First frame of a page: put the cursor in its first box.
    fresh: bool,
    /// Goes up with every page that's opened, for what mustn't be remembered from the last one.
    visit: u32,
    searching: bool,
    query: String,
    selected: usize,
    /// How far the list has been scrolled, in rows.
    scrolled: usize,
    /// The group being looked through, and the text that should stay text because it was just left.
    group: Option<usize>,
    declined: String,
    in_settings: bool,
    section: Section,
    stage: settings::Stage,
    browse: browse::Browse,
    /// A page that wasn't saved yet when the popup was opened over the settings. It's there again when they are.
    unfinished: Option<Page>,
    /// The same for an import that only needs its file's password.
    waiting_import: Option<Box<imports::Step>>,
    /// The group deleted last and where it was.
    lost_group: Option<(usize, Group)>,
    /// What was just copied, so the row can say so before the popup leaves.
    copied: Option<(String, Instant)>,
    code_next: Option<(String, Instant)>,
    /// The login that was made last, for which address and when. If its page asks again, that one is meant.
    made_for: Option<(String, String, Instant)>,
    /// The right-click menu was opened with a key.
    by_key: bool,
    /// The icon was clicked with the other button: what else there is to do is over the page.
    menu: bool,
    /// The password is written out in the right-click menu.
    peek: bool,
    /// Since when it is.
    peeked: Option<Instant>,
    /// The settings are waiting for the keys that should open the popup.
    listening: bool,
    /// Said where the master password is asked for.
    why_locked: String,
    /// The menu of icons, while it's open.
    picker: Option<picker::Picker>,
    /// Pictures on their way to being logos.
    coming: Option<mine::Coming>,
    /// A copy that's being written to the folder picked for them, and whether the last one failed.
    aside: Option<mpsc::Receiver<Result<(), String>>>,
    second_problem: bool,
    #[cfg(windows)]
    cloud: cloud::Cloud,
    phone: phone::Phone,
    /// Something in front wants to be filled in.
    sheet: Option<sheet::Sheet>,
    /// What someone said yes to before. Only while the passwords are open.
    said: Said,
    /// Where the chest was, and how big: it opens there.
    door_at: Option<(egui::Pos2, f32)>,
    /// What locking closed, to be said once this is opened again.
    cut_short: Option<&'static str>,
    /// A backup picked on the first start, still waiting for its password.
    backup: Option<Vec<u8>>,

    first: Zeroizing<String>,
    second: Zeroizing<String>,
    third: Zeroizing<String>,
    remember: bool,
    start_along: bool,
    problem: String,
    google_parts: BTreeSet<(u32, u32)>,
    /// Scrolling that hasn't added up to a whole row yet.
    wheel: f32,
    scan: Option<mpsc::Receiver<Result<Vec<String>, String>>>,
    asking: Option<Asking>,
    note: Option<Note>,
    pictures: HashMap<u16, egui::TextureHandle>,

    opened: Instant,
    destination: Option<Section>,
    session: Option<session::Session>,
    last_touch: Instant,
    had_focus: bool,
    quitting: bool,
    /// Started with Windows or by Kit and not opened yet, so it stays off to the side.
    waiting: bool,
    size: Vec2,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, quietly: bool) -> Self {
        style(&cc.egui_ctx);
        let mut app = Self::start(&cc.egui_ctx, Window::of(cc), platform::data_folder(), quietly);
        // Not the key for this PC: that never gets a second place.
        if !cfg!(test) {
            app.updates = notice::begin(&cc.egui_ctx, NAME, VERSION, &[SETTINGS, "vault.dat", "backups/vault latest.dat", phone::BOOK]);
        }
        if !quietly {
            app.asks_again();
        }
        app
    }

    /// Whether the card that asks about new versions is there this time. The list has that much less room then.
    fn asks_again(&mut self) {
        notice::opened(&self.ctx, &self.updates);
        if notice::asks(&self.ctx) {
            let high = (notice::ASK * self.ctx.pixels_per_point()).ceil() as i32;
            self.free = self.free.map(|free| free - high);
        }
    }

    /// Whether a new version can take over: not while something's typed, chosen or on its way that would be lost, nor while a password
    /// that was copied still has to be wiped.
    fn is_free(&self) -> bool {
        let typed = [&self.first, &self.second, &self.third].iter().any(|typed| !typed.is_empty()) || !self.query.is_empty();
        let kept = self.unfinished.is_some() || self.waiting_import.is_some() || self.backup.is_some() || self.note.as_ref().is_some_and(|note| note.undo.is_some());
        let busy = self.asking.is_some() || self.scan.is_some() || self.aside.is_some() || self.picker.is_some() || self.coming.is_some() || self.listening || self.copied.is_some() || self.sheet.is_some();
        matches!(self.page, Page::List | Page::Locked | Page::News | Page::Settings | Page::Keys) && !typed && !kept && !busy && !platform::holds_secret()
    }

    /// Kit may put a new version in place by itself, but only while nothing's open here. It only hears that, not whether it's locked.
    fn tell_free(&mut self, seen: bool) {
        let free = self.passwords.is_none() && !seen && self.is_free();
        if free != self.said_free && platform::say_free(free) {
            self.said_free = free;
        }
    }

    /// The new version starts locked, and so this one locks before it: nothing's open in two places, and nothing's saved over what the
    /// new one has. If it didn't start, this one goes on, still locked.
    fn lend(&mut self) {
        let starts = self.updates.stage() == renew::Stage::Starting;
        if starts != self.lent {
            self.lent = starts;
            if starts {
                self.lock_up(!self.remember);
            }
        }
    }

    fn start(ctx: &egui::Context, window: Window, folder: PathBuf, quietly: bool) -> Self {
        // It was called Sixer once. What that saved is copied over, and its own files stay as they are.
        let earlier = folder.with_file_name("Sixer");
        let moved = vault::adopt(&earlier, &folder);
        let read = Settings::read(&folder);
        let unread = read.is_none();
        // Until it's known whether this stays out of screenshots, it does.
        let (settings, damaged) = read.unwrap_or((Settings { unseen: true, ..Default::default() }, false));
        let settings = Settings { shortcut: settings.shortcut.spares_letters(), ..settings };
        platform::set_anchor(settings.anchor);
        #[cfg(all(windows, not(test)))]
        if let Some((x, y)) = platform::smooth_click() {
            platform::smooth_anchor(x, y);
        }
        platform::set_shortcut(settings.shortcut);
        let (tell, events) = mpsc::channel();
        let waker = ctx.clone();
        platform::start_shell(window, move |event| {
            let _ = tell.send(event);
            waker.request_repaint();
        });
        let now = Instant::now();
        let mut app = Self {
            updates: notice::asleep(NAME, VERSION, &folder),
            lent: false,
            said_free: false,
            folder,
            settings,
            unread,
            window,
            ctx: ctx.clone(),
            events,
            spares: false,
            lock: None,
            contents: Contents::default(),
            passwords: None,
            exports: Default::default(),
            rows: Vec::new(),
            looked: RefCell::default(),
            alone: Cell::default(),
            easy: None,
            tab: Tab::All,
            side: 0.0,
            noted: false,
            free: platform::free(),
            page: Page::Setup,
            trail: Vec::new(),
            moved: false,
            fresh: true,
            visit: 0,
            searching: false,
            query: String::new(),
            selected: 0,
            scrolled: 0,
            group: None,
            declined: String::new(),
            in_settings: false,
            section: Section::General,
            stage: settings::Stage::default(),
            browse: Default::default(),
            unfinished: None,
            waiting_import: None,
            lost_group: None,
            copied: None,
            code_next: None,
            made_for: None,
            menu: false,
            peek: false,
            peeked: None,
            listening: false,
            by_key: false,
            why_locked: String::new(),
            picker: None,
            coming: None,
            aside: None,
            second_problem: false,
            #[cfg(windows)]
            cloud: Default::default(),
            phone: Default::default(),
            sheet: None,
            said: Said::new(),
            door_at: None,
            cut_short: None,
            backup: None,
            first: Zeroizing::default(),
            second: Zeroizing::default(),
            third: Zeroizing::default(),
            remember: platform::CAN_REMEMBER,
            start_along: true,
            problem: String::new(),
            google_parts: BTreeSet::new(),
            wheel: 0.0,
            scan: None,
            asking: None,
            note: None,
            pictures: HashMap::new(),
            opened: now,
            destination: None,
            session: None,
            last_touch: now,
            had_focus: false,
            quitting: false,
            waiting: false,
            size: Vec2::ZERO,
        };
        app.settle();
        if app.settings.unseen {
            app.window.hide_from_capture(true);
        }
        if damaged {
            app.warn(DAMAGED);
        }
        match moved {
            Ok(false) => {}
            Ok(true) => {
                app.start_along = platform::forget_old_name("Sixer");
                app.start_with_windows();
            }
            // Under the boxes for a new password, where it stays: a note would be gone before anyone saw it.
            Err(why) if why == vault::MISSING => app.spares = true,
            Err(why) => app.problem = format!("What {} has couldn't be brought over: {why} It's still there: restart your PC to try again, or choose a password to start without it.", earlier.display()),
        }
        // If that can't be told, there may well be one, and starting afresh would write over it.
        if app.vault_path().try_exists().unwrap_or(true) {
            app.page = Page::Locked;
            app.remember = app.remembered_path().exists();
            if !quietly { app.resume_session(); }
            if app.lock.is_none() { app.unlock_remembered(); }
            if app.lock.is_some() {
                app.page = Page::List;
            } else if vault::read(&app.vault_path()).is_ok_and(|bytes| vault::is_broken(&bytes)) {
                // No password will open it, so there's no use in asking for one first.
                app.damaged();
            }
        } else if app.spares || !app.problem.is_empty() {
            // Someone's passwords aren't where they were. That can't wait until the icon is pressed.
            return app;
        }
        #[cfg(all(windows, not(test)))]
        if !quietly && platform::smooth_click().is_some() {
            platform::dock(platform::smooth_host());
            app.route_stash(platform::smooth_section());
        }
        if quietly {
            app.waiting = true;
            app.window.hide_once_drawn();
        }
        app
    }

    // ------------------------------------------------------------ storage

    fn vault_path(&self) -> PathBuf {
        vault::file(&self.folder)
    }

    fn damaged(&mut self) {
        self.spares = self.has_spares();
        self.problem = if self.spares { "The file with your passwords is damaged." } else { "The file with your passwords is damaged, and there are no copies of it on this PC. If you saved a backup somewhere, put it in its place." }.into();
    }

    fn remembered_path(&self) -> PathBuf {
        self.folder.join("this-pc.key")
    }

    /// They couldn't be read when this started. By now they may.
    fn read_settings(&mut self) {
        let Some((settings, damaged)) = Settings::read(&self.folder) else { return };
        (self.settings, self.unread) = (Settings { shortcut: settings.shortcut.spares_letters(), ..settings }, false);
        if platform::anchor().is_none() {
            platform::set_anchor(self.settings.anchor);
        }
        platform::set_shortcut(self.settings.shortcut);
        self.window.hide_from_capture(self.settings.unseen);
        self.settle();
        self.rebuild();
        if damaged {
            self.warn(DAMAGED);
        }
    }

    fn save_settings(&mut self) {
        // A new version that's starting has the files to itself.
        if self.lent {
            return;
        }
        if self.unread {
            if self.in_settings {
                self.complain("The file with your settings can't be read just now, so that isn't saved.");
            }
            return;
        }
        self.settings.anchor = platform::anchor();
        let saved = serde_json::to_vec_pretty(&self.settings).map_err(|e| e.to_string());
        if let Err(why) = saved.and_then(|bytes| vault::write(&self.folder.join(SETTINGS), &bytes)) {
            self.complain(why);
        }
    }

    fn unlock_remembered(&mut self) {
        let Some(key) = vault::read(&self.remembered_path())
            .ok()
            .and_then(|sealed| platform::unprotect(&sealed))
            .and_then(|key| <[u8; 32]>::try_from(key.as_slice()).ok())
        else {
            return;
        };
        if let Ok((contents, lock)) = vault::read(&self.vault_path()).and_then(|b| vault::open_codes(&b, Zeroizing::new(key))) {
            self.unlocked(contents, None, lock);
        }
    }

    fn unlocked(&mut self, contents: Contents, passwords: Option<Passwords>, lock: Lock) {
        (self.contents, self.passwords, self.lock) = (contents, passwords, Some(lock));
        self.rebuild();
        self.last_touch = Instant::now();
        self.why_locked.clear();
        self.logos_from_folder();
        self.open_book();
        #[cfg(windows)]
        self.load_cloud();
        self.read_said();
        if self.lock.as_ref().is_some_and(|lock| vault::is_behind(&self.folder, &self.contents, lock)) {
            let renewed = self.renew_from_book();
            self.warn(if renewed {
                "An older file was in the place of your last save. What you saved since is back. To go back on purpose: Settings, Backup, Earlier copies."
            } else {
                "This file is older than your last save. The newer one is under Settings, Backup, Earlier copies."
            });
        }
    }

    /// Opens everything with the master password in the first box. If it's wrong, the page says so.
    fn unlock(&mut self) -> bool {
        let opened = vault::read(&self.vault_path()).and_then(|bytes| {
            let open = match vault::open(&bytes, &self.first) {
                // Pasted with the end of its line, which has become a space.
                Err(vault::OpenError::WrongPassword) if self.first.ends_with(' ') => vault::open(&bytes, self.first.trim_end())?,
                open => open?,
            };
            Ok((open, vault::is_old(&bytes)))
        });
        let ((contents, passwords, lock), old) = match opened {
            Ok(open) => open,
            Err(why) => {
                self.reject(why.to_string());
                // Also after a wrong password: the one before it opens the copies from before it was changed.
                self.spares = self.has_spares();
                if why == vault::OpenError::Unreadable {
                    self.damaged();
                } else if self.spares && !self.vault_path().try_exists().unwrap_or(true) {
                    self.problem = vault::MISSING.into();
                }
                return false;
            }
        };
        self.spares = false;
        self.unlocked(contents, Some(passwords), lock);
        self.session = Some(session::Session::new(now().as_secs()));
        self.forget_typed();
        self.problem.clear();
        // The key for this PC only fits the file it was saved with, so a file from before is renewed first.
        let saved = if old { self.save() } else { Ok(()) };
        if let Err(why) = saved.and_then(|()| self.set_remembered(self.remember)) {
            self.complain(why);
        }
        true
    }

    fn forget_passwords(&mut self) {
        self.session = None;
        #[cfg(windows)]
        { self.cloud = Default::default(); }
        self.phone.forget();
        (self.passwords, self.unfinished, self.lost_group, self.code_next) = (None, None, None, None);
        self.said.clear();
        if let Some(lock) = &mut self.lock {
            lock.forget_passwords_key();
        }
        self.rebuild();
    }

    fn forget_codes(&mut self) {
        self.contents = Contents::default();
        self.lock = None;
    }

    /// Locks by itself. Whatever its owner was in the middle of is remembered, to be told about later.
    fn lock_and_say(&mut self, why: String) {
        self.keep_group();
        let cut = match &self.page {
            _ if !self.in_settings => None,
            Page::Entry(_) | Page::TypeKey { .. } | Page::Code { .. } | Page::Group { .. } if self.changed(&self.page) => Some(LOST),
            Page::Import(step) if step.unfinished() => Some("It locked before the import was finished. Nothing was added."),
            Page::Settings => None,
            _ => Some(CLOSED),
        };
        self.cut_short = cut.or(self.cut_short);
        self.lock_up(!self.remember);
        self.why_locked = why;
    }

    /// Forgets the passwords, and the codes too unless this PC may stay unlocked.
    fn lock_up(&mut self, everything: bool) {
        self.stop_asking();
        // It was waiting for the settings to be opened again.
        if self.unfinished.is_some() {
            self.cut_short = Some(LOST);
        }
        let kept = self.keep_drafts();
        self.copied = None;
        self.sheet = self.sheet.take().and_then(sheet::Sheet::locked);
        self.forget_passwords();
        self.query.clear();
        self.group = None;
        let settings = std::mem::take(&mut self.in_settings);
        if everything {
            self.forget_codes();
        }
        self.rebuild();
        if self.lock.is_some() || !matches!(self.page, Page::Setup) {
            self.go(self.front());
            // The file may be gone, but that's no reason not to say that there are copies.
            self.spares = matches!(self.page, Page::Setup) && self.has_spares();
        }
        if let Some(title) = kept {
            self.cut_short = None;
            self.warn(format!("{title} wasn't saved yet when this locked, so that was done for you."));
        }
        // Last, as a file window that's slow to go holds this up.
        if settings {
            self.window.hide();
        }
    }

    /// Where this opens: the list, or whatever has to come before it.
    fn front(&self) -> Page {
        if self.lock.is_some() {
            Page::List
        } else if self.vault_path().try_exists().unwrap_or(true) {
            Page::Locked
        } else {
            Page::Setup
        }
    }

    fn set_remembered(&self, on: bool) -> Result<(), String> {
        if self.lent {
            return Ok(());
        }
        let path = self.remembered_path();
        if !on {
            return match std::fs::remove_file(&path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
                _ => Ok(()),
            };
        }
        let lock = self.lock.as_ref().ok_or("It's locked.")?;
        let sealed = platform::protect(&lock.codes_key()[..]).ok_or("Windows couldn't store the key.")?;
        vault::write(&path, &sealed)
    }

    /// Makes a change and saves it. If saving fails the change is undone, so what's on screen is
    /// always what's on disk.
    fn edit(&mut self, change: impl FnOnce(&mut Contents, Option<&mut Passwords>)) -> bool {
        let before = (self.contents.clone(), self.passwords.clone());
        change(&mut self.contents, self.passwords.as_mut());
        self.keep_together();
        if let Some(open) = &mut self.passwords {
            own::sort(&mut self.contents, open);
        }
        let saved = self.save();
        if let Err(why) = &saved {
            (self.contents, self.passwords) = before;
            self.complain(why.clone());
        }
        self.rebuild();
        saved.is_ok()
    }

    /// Most codes are with a login because of its name. Renaming either of them, or a second login or code for that
    /// site, would part them, so those that were together (the rows are still from before) are now said to be.
    fn keep_together(&mut self) {
        let (mut partner, mut parted) = (None, Vec::new());
        for (login, code) in self.rows.iter().filter_map(|row| Some((row.login.and(row.ids.first())?, row.code.and(row.ids.get(1))?))) {
            let accounts = &self.contents.accounts;
            let partner = partner.get_or_insert_with(|| rows::pair(self.logins(), accounts, &self.contents.links));
            let at = self.logins().iter().position(|l| l.id == *login).filter(|at| !partner.contains(&Some(*at)));
            let alone = || accounts.iter().zip(&*partner).any(|(a, with)| with.is_none() && a.id() == *code);
            if at.is_some() && self.contents.links.get(code) != Some(&None) && alone() {
                parted.push((code.clone(), Some(login.clone())));
            }
        }
        self.contents.links.extend(parted);
    }

    fn save(&mut self) -> Result<(), String> {
        if self.lent {
            return Err("A new version is starting.".into());
        }
        let lock = self.lock.as_mut().ok_or("It's locked.")?;
        let saved = vault::save(&self.folder, &mut self.contents, self.passwords.as_ref(), lock, clock())?;
        self.noticed(&saved);
        self.copy_aside();
        self.tell_phone();
        Ok(())
    }

    fn logins(&self) -> &[Login] {
        self.passwords.as_ref().map_or(&[], |open| &open.logins)
    }

    fn rebuild(&mut self) {
        if icons::put(own::all(&self.contents, self.passwords.as_ref())) {
            self.pictures.retain(|icon, _| !icons::is_own(*icon));
            self.browse.colours.retain(|icon, _| !icons::is_own(*icon));
        }
        self.rows = rows::build(self.logins(), &self.contents.accounts, &self.contents.links, &self.contents.uses);
        if self.settings.order == Order::Name {
            self.rows.sort_by_cached_key(|row| (row.name.to_lowercase(), row.user.to_lowercase()));
        }
        // It may have been removed since its password was copied, or its code may have gone elsewhere.
        self.code_next.take_if(|(key, _)| !self.rows.iter().any(|row| row.code.is_some() && row.key() == *key));
        self.looked.take();
        self.alone.take();
        self.easy = None;
    }

    /// Are there any, locked or not?
    fn has_passwords(&self) -> bool {
        self.contents.logins > 0 || !self.logins().is_empty()
    }

    fn start_with_windows(&mut self) {
        if !crate::integrated() && platform::CAN_REMEMBER
            && self.start_along
            && let Err(why) = platform::set_starts_with_windows(true)
        {
            self.complain(why);
        }
    }

    // ------------------------------------------------------------ moving around

    fn go(&mut self, page: Page) {
        let mut page = page;
        if self.lock.is_none() && !matches!(page, Page::Setup | Page::Locked | Page::News | Page::Import(_) | Page::Recover(_)) {
            // An import can still be waiting when everything has locked. There's nothing to go back to from it but this.
            // And the way to an earlier copy is for whoever can't unlock.
            page = Page::Locked;
            self.in_settings = false;
            self.ctx.request_repaint();
        }
        if matches!(page, Page::Settings | Page::List | Page::Locked | Page::Entry(_)) {
            self.trail.clear();
        }
        self.menu = false;
        self.peek = false;
        self.listening = false;
        self.shut_picker();
        self.picker = None;
        self.page = page;
        self.moved = true;
        self.visit = self.visit.wrapping_add(1);
        self.forget_typed();
        self.problem.clear();
        self.fresh = true;
        self.selected = 0;
        self.scrolled = 0;
    }

    /// Goes to a page that "back" leads out of to `from`.
    fn deeper(&mut self, from: Stop, page: Page) {
        self.trail.push(from);
        self.go(page);
    }

    /// Empties the boxes, and what Ctrl+Z would bring back into them: every box remembers what was in it, also when
    /// it's for a password, and hands that to the next box in its place.
    fn forget_typed(&mut self) {
        self.first.zeroize();
        self.second.zeroize();
        self.third.zeroize();
        self.ctx.data_mut(|data| data.remove_by_type::<egui::text_edit::TextEditState>());
    }

    fn say(&mut self, text: impl Into<String>) {
        // A warning isn't wiped away by the news that it was saved.
        if self.note.as_ref().is_some_and(|note| note.lasting()) {
            return;
        }
        self.tell(text.into(), false, None, Duration::from_secs(5));
    }

    fn complain(&mut self, text: impl Into<String>) {
        self.tell(text.into(), true, None, Duration::from_secs(9));
    }

    /// Something is gone, and can be put back for as long as this is there.
    fn say_gone(&mut self, text: String, gone: Gone) {
        self.tell(text, false, Some(gone), Duration::from_secs(12));
    }

    fn tell(&mut self, text: String, bad: bool, undo: Option<Gone>, long: Duration) {
        let warning = self.note.take().and_then(|note| if note.lasting() { Some(note.text) } else { note.warning });
        self.note = Some(Note { text, bad, undo, until: Instant::now() + long, warning });
    }

    /// The note has been there for long enough.
    fn end_note(&mut self) {
        if let Some(warning) = self.note.take().and_then(|note| note.warning) {
            self.warn(warning);
        }
    }

    /// For what has to be seen, whenever that is: it stays until this is closed.
    fn warn(&mut self, text: impl Into<String>) {
        self.note = Some(Note { text: text.into(), bad: true, undo: None, until: Instant::now() + LASTING, warning: None });
    }

    fn leave(&mut self) {
        self.searching = false;
        self.destination = None;
        self.stop_asking();
        self.forget_typed();
        // What was typed is gone, so nobody needs to hear about it next time.
        if self.problem == recover::WRONG || self.problem == vault::OpenError::WrongPassword.to_string() {
            self.problem.clear();
        }
        self.menu = false;
        self.sheet = None;
        self.peek = false;
        self.query.clear();
        self.group = None;
        self.declined.clear();
        (self.selected, self.scrolled) = (0, 0);
        self.forget_row();
        self.looked.take();
        self.note = None;
        // A look through the settings can load a logo for every login there is.
        if self.pictures.len() > KEPT_LOGOS {
            self.pictures.clear();
        }
        if crate::integrated() && !self.settings.lock_closed && !self.in_settings {
            self.window.dismiss();
        } else {
            self.window.hide();
        }
        // Something from the phone may have waited for this.
        self.ctx.request_repaint();
        // The codes stay if they may on this PC, as they always do.
        if !self.extended() && self.settings.lock_closed && (self.passwords.is_some() || matches!(self.page, Page::Recover(_)) || (!self.remember && self.lock.is_some())) {
            self.lock_and_say("Locked when it was closed.".into());
            // Whoever closed the settings from the taskbar needn't be told that they were.
            self.cut_short.take_if(|cut| *cut == CLOSED);
        }
        self.keep_place();
    }

    /// Where the icon was pressed. Only once it's closed: saving takes a moment, and the popup would come that much later.
    fn keep_place(&mut self) {
        if platform::anchor() != self.settings.anchor {
            self.save_settings();
        }
    }

    /// "Copied" has been seen. If that was the code, the login has had all it needs.
    fn forget_row(&mut self) {
        if let Some((_, when)) = self.copied.take() {
            self.code_next.take_if(|(_, since)| when > *since);
        }
    }

    // ------------------------------------------------------------ bringing codes in

    fn import(&mut self, texts: &[String]) {
        if matches!(self.page, Page::Entry(_)) {
            self.code_for_draft(texts);
            return;
        }
        let (otp::Import { accounts: mut found, parts, skipped }, problem) = gather(texts);
        if found.is_empty() {
            self.complain(problem.unwrap_or_else(|| "No accounts were found there.".into()));
            return;
        }
        // Pasted while adding a code for one login, so that's the login it's for.
        let login = if let Page::TypeKey { login: Some(id), .. } | Page::Pick { id, .. } = &self.page { Some(id.clone()) } else { None };
        if let [one] = found.as_mut_slice() {
            self.name_after_page(one);
        }
        let code = found[0].id();
        if found.len() > 1 || login.is_none() {
            self.add(found, parts, skipped);
        } else if self.add(found, parts, skipped) {
            self.link(code, login);
        }
    }

    fn add(&mut self, found: Vec<Account>, parts: impl IntoIterator<Item = (u32, u32)>, skipped: Vec<String>) -> bool {
        let mut new: Vec<Account> = Vec::new();
        for account in &found {
            let same = |a: &Account| {
                a.secret == account.secret && a.digits == account.digits && a.algorithm == account.algorithm && match (a.kind, account.kind) {
                    (Kind::Counter { next: here }, Kind::Counter { next }) => next <= here,
                    (a, b) => a == b,
                }
            };
            if !self.contents.accounts.iter().any(same) && !new.iter().any(same) {
                new.push(account.clone());
            }
        }
        let title = new.first().unwrap_or(&found[0]).title().to_owned();
        let only = if let [one] = found.as_slice() { Some(one.id()) } else { None };
        let count = new.len();
        // It may be here already but have been given an icon only now.
        let dressed: Vec<Account> = found.iter().filter(|f| f.icon.is_some() && self.contents.accounts.iter().any(|a| a.secret == f.secret && a.icon.is_none())).cloned().collect();
        if !dressed.is_empty() {
            self.edit(|contents, _| {
                for code in dressed {
                    for old in contents.accounts.iter_mut().filter(|a| a.secret == code.secret && a.icon.is_none()) {
                        old.icon.clone_from(&code.icon);
                    }
                }
            });
        }
        let known = new.iter().any(|code| self.contents.accounts.iter().any(|a| a.secret == code.secret));
        if count > 0 && !self.edit(|contents, _| new.into_iter().for_each(|code| put(&mut contents.accounts, code))) {
            return false;
        }
        let mut message = match (count, found.len()) {
            (0, 1) => format!("{title} is already here."),
            (0, _) => "Those codes are all here already.".into(),
            (1, _) if known => format!("{title} updated."),
            (1, _) => format!("{title} added."),
            (n, _) => format!("{n} codes added."),
        };
        let (mut more, mut last) = (0, None::<u32>);
        for (this, total) in parts {
            self.google_parts.insert((total, this));
            last = Some(total);
        }
        if let Some(total) = last {
            let left = total as usize - self.google_parts.range((total, 1)..=(total, total)).count();
            if left == 0 {
                self.google_parts.clear();
            } else {
                more = left;
                // The page for adding one says so for as long as it takes.
                if !self.in_settings {
                    message = format!("{message} {left} more Google code{} to scan.", if left == 1 { "" } else { "s" });
                }
            }
        }
        self.query.clear();
        let skipped = match skipped.as_slice() {
            [] => String::new(),
            [one] => format!("Not added: {one}"),
            [one, rest @ ..] => format!("Not added: {one} And {} more.", rest.len()),
        };
        if more > 0 {
            self.more_to_scan(more);
        } else {
            // It's done, so back past the pages that were only about adding it.
            self.trail.retain(|stop| matches!(stop, Stop::Login(_)));
            self.back();
            if let Some(id) = only {
                self.point_at(&id);
            }
        }
        if skipped.is_empty() {
            self.say(message);
        } else {
            self.complain(format!("{message} {skipped}"));
        }
        true
    }

    fn import_picture(&mut self, picture: &image::DynamicImage) {
        let texts = qr::read(&picture.to_luma8());
        if texts.is_empty() {
            self.complain("No QR code was found in that picture.");
        } else {
            self.import(&texts);
        }
    }

    fn scan_screen(&mut self, ctx: &egui::Context) {
        let (send, receive) = mpsc::channel();
        let (window, ctx) = (self.window, ctx.clone());
        window.conceal();
        std::thread::spawn(move || {
            // Long enough for whatever was underneath to be drawn again.
            std::thread::sleep(Duration::from_millis(300));
            let picture = platform::capture_screen();
            window.show();
            let _ = send.send(picture.map(|p| qr::read(&p)));
            ctx.request_repaint();
        });
        self.scan = Some(receive);
    }

    // ------------------------------------------------------------ using logins

    fn account(&self, at: usize) -> Option<&Account> {
        self.contents.accounts.get(at)
    }

    /// A username as short as the settings say.
    fn shortened<'a>(&self, user: &'a str) -> &'a str {
        if self.settings.whole_addresses { user } else { rows::without_gmail(user) }
    }

    /// What stands under a login's name, wherever it's in a list.
    fn under<'a>(&self, row: &'a Row) -> &'a str {
        if self.settings.whole_addresses { &row.user } else { &row.shown }
    }

    /// The same in the popup, where it can be left out if the name says enough.
    fn under_popup<'a>(&self, row: &'a Row) -> &'a str {
        let twin = || self.rows.iter().any(|other| other.name == row.name && other.key() != row.key());
        if self.settings.few_names && !twin() { "" } else { self.under(row) }
    }

    fn password(&self, row: &Row) -> Option<&Zeroizing<String>> {
        Some(&self.logins().get(row.login?)?.password).filter(|p| !p.is_empty())
    }

    /// Copies it. `spent` is the counter code this was, which is single use, so it moves on as soon as it's handed out.
    fn hand_over(&mut self, row: &Row, secret: Zeroizing<String>, spent: Option<usize>) -> bool {
        if let Err(why) = platform::copy_secret(&secret, self.settings.clear_after) {
            self.complain(format!("Couldn't copy: {why}"));
            return false;
        }
        sound::play(Sound::Copy);
        self.copied = Some((row.key(), Instant::now()));
        self.was_used(row, spent);
        true
    }

    /// Notes that it was, and moves a counter on. It's saved either way.
    fn was_used(&mut self, row: &Row, spent: Option<usize>) {
        for id in &row.ids {
            *self.contents.uses.entry(id.clone()).or_default() += 1;
        }
        if let Some(at) = spent
            && let Kind::Counter { next } = &mut self.contents.accounts[at].kind
        {
            *next += 1;
        }
        // Otherwise only the order of the list depends on this, and then a failure isn't worth a message.
        if let Err(why) = self.save()
            && spent.is_some()
        {
            self.complain(why);
        }
    }

    fn copy_password(&mut self, row: &Row) {
        if let Some(password) = self.password(row).cloned() {
            let has_code = self.hand_over(row, password, None) && self.rows.iter().any(|r| r.key() == row.key() && r.code.is_some());
            // If the popup stays, so does everything in it. Copied in the settings, no popup is waiting for anything.
            let next = match self.settings.after {
                After::Close => true,
                After::Code => !self.in_settings,
                After::Stay => false,
            };
            self.code_next = (has_code && next).then(|| (row.key(), Instant::now()));
        } else if row.login.is_some() {
            self.complain("There's no password saved for this one.");
        }
    }

    fn copy_code(&mut self, row: &Row) {
        let Some(code) = row.code else { return };
        let Some(account) = self.account(code) else { return };
        let (secret, single) = (Zeroizing::new(account.code_at(now().as_secs())), matches!(account.kind, Kind::Counter { .. }));
        if self.hand_over(row, secret, single.then_some(code)) {
            // Until "Copied" has been seen the list stays as it is: see `forget_row`.
            self.code_next.take_if(|(key, _)| *key != row.key());
        }
    }

    /// The login whose password was just used, while its code is still likely to be wanted.
    fn wants_code(&self) -> Option<&str> {
        self.code_next.as_ref().filter(|(_, when)| when.elapsed() < Duration::from_secs(self.settings.code_ready)).map(|(key, _)| key.as_str())
    }

    /// Asked to wait with the code, now that the password was copied. Not any more once the code was.
    fn waits_for_code(&self) -> bool {
        let copied_since = || self.copied.as_ref().zip(self.code_next.as_ref()).is_some_and(|((_, copied), (_, since))| copied > since);
        self.settings.after == After::Code && !self.peek && self.wants_code().is_some() && !copied_since()
    }

    /// "Copied" has been seen, and the popup stays.
    fn carry_on(&mut self) {
        self.forget_row();
        if self.waits_for_code() {
            if matches!(self.page, Page::Login(_)) {
                self.go(Page::List);
            }
            self.query.clear();
            self.group = None;
            (self.selected, self.scrolled) = (0, 0);
        }
        self.fresh = true;
    }

    fn shown(&self) -> Rc<[Row]> {
        let group = self.group.and_then(|at| self.contents.groups.get(at));
        if self.query.trim().is_empty() && group.is_none() {
            // Not while it still says "Copied": the list only makes way once the popup has gone.
            if let Some(key) = self.wants_code().filter(|_| !self.just_copied()) {
                return self.rows.iter().filter(|row| row.key() == key).take(1).cloned().collect();
            }
        }
        self.hits(self.seen() == Tab::Codes)
    }

    /// What there is on one page of what's looked for. Each page is only about its own half of a login.
    fn hits(&self, codes: bool) -> Rc<[Row]> {
        self.kept(codes, false, || {
            let group = self.group.and_then(|at| self.contents.groups.get(at));
            let half = |row: &Row| {
                let mut row = row.clone();
                if codes { row.login = None } else { row.code = None }
                row
            };
            self.found(codes).filter(|row| group.is_none_or(|g| g.has(row))).map(half).collect()
        })
    }

    /// The same for the settings, where they're by name unless something is typed, and whole.
    fn listed(&self, codes: bool) -> Rc<[Row]> {
        self.kept(codes, true, || {
            let mut rows: Vec<&Row> = self.found(codes).collect();
            if self.query.trim().is_empty() {
                rows.sort_by_cached_key(|row| (row.name.to_lowercase(), row.user.to_lowercase()));
            }
            rows.into_iter().cloned().collect()
        })
    }

    fn found(&self, codes: bool) -> impl Iterator<Item = &Row> {
        rows::search(&self.rows, &self.query).into_iter().filter(move |row| if codes { row.code.is_some() } else { row.login.is_some() })
    }

    /// Makes one of those lists only if it isn't there from the last frame.
    fn kept(&self, codes: bool, settings: bool, make: impl FnOnce() -> Rc<[Row]>) -> Rc<[Row]> {
        let mut looked = self.looked.borrow_mut();
        if looked.query != self.query || looked.group != self.group {
            *looked = Looked { query: self.query.clone(), group: self.group, ..Default::default() };
        }
        looked.lists[usize::from(codes) + 2 * usize::from(settings)].get_or_insert_with(make).clone()
    }

    /// The page that was chosen: the codes or the passwords.
    fn tab(&self) -> Tab {
        match self.tab {
            Tab::All if self.passwords.is_none() || self.logins().is_empty() => {
                if self.contents.accounts.is_empty() { Tab::Passwords } else { Tab::Codes }
            }
            Tab::All => Tab::Passwords,
            chosen => chosen,
        }
    }

    /// The page that's there. If what's looked for is only on the other one, it's that one.
    fn seen(&self) -> Tab {
        let tab = self.tab();
        if self.group.is_none() && self.query.trim().is_empty() {
            return if self.wants_code().is_some() && !self.just_copied() { Tab::Codes } else { tab };
        }
        let other = if tab == Tab::Codes { Tab::Passwords } else { Tab::Codes };
        if self.hits(tab == Tab::Codes).is_empty() && !self.hits(other == Tab::Codes).is_empty() { other } else { tab }
    }

    /// The row still says "Copied" about the password whose code is next.
    fn just_copied(&self) -> bool {
        self.copied.as_ref().zip(self.code_next.as_ref()).is_some_and(|((_, when), (_, since))| since >= when)
    }

    /// The passwords section while they're locked: it asks for the password right there.
    fn unlocking(&self) -> bool {
        matches!(self.page, Page::List) && self.tab() == Tab::Passwords && self.passwords.is_none() && self.has_passwords() && self.wants_code().is_none()
    }

    /// How many rows are in view.
    fn room(&self) -> usize {
        let wanted = self.settings.first_look.clamp(1, 12);
        // The same while something is typed, or the popup would jump with the first letter.
        let Some(free) = self.free else { return wanted };
        let fit = (free as f32 / self.ctx.pixels_per_point() - BESIDE_ROWS) / ROW;
        wanted.min(fit.max(1.0) as usize)
    }

    // ------------------------------------------------------------ what happens around the popup

    fn route_stash(&mut self, id: u8) {
        let section = match id {
            1 => Section::Passwords,
            2 => Section::Codes,
            3 => Section::Groups,
            4 => Section::Security,
            5 => Section::Phone,
            6 => Section::Import,
            7 => Section::General,
            8 => Section::Popup,
            9 => Section::About,
            _ => return,
        };
        if self.lock.is_some() { self.open_settings(section); }
        else {
            self.destination = Some(section);
            self.window.spread();
        }
    }

    fn take_events(&mut self) {
        self.check_session();
        self.copied_aside();
        self.tend_phone();
        #[cfg(windows)]
        self.tend_cloud();
        self.hear_logos();
        while let Ok(event) = self.events.try_recv() {
            match event {
                Event::Opened | Event::Menu | Event::Section(_, _) => {
                    self.searching = false;
                    self.destination = None;
                    self.resume_session();
                    self.tell_phone();
                    self.stop_asking();
                    self.sheet = None;
                    self.waiting = false;
                    if matches!(self.page, Page::Setup) && self.lock.is_none() && self.vault_path().exists() {
                        // It was only gone for a while.
                        (self.backup, self.spares) = (None, false);
                        self.go(Page::Locked);
                    }
                    if !matches!(self.page, Page::Setup) {
                        self.forget_typed();
                    }
                    self.detach_settings();
                    if crate::integrated() && self.lock.is_some() {
                        self.go(Page::List);
                    }
                    (self.opened, self.had_focus) = (Instant::now(), false);
                    self.free = platform::free();
                    self.asks_again();
                    self.settle();
                    self.tab = self.settings.opens_on;
                    self.last_touch = self.idle_check();
                    self.forget_row();
                    self.rebuild();
                    if matches!(self.page, Page::Login(_) | Page::Groups(_)) {
                        self.go(Page::List);
                    } else if matches!(self.page, Page::News) {
                        self.go(self.front());
                    }
                    self.fresh = true;
                    self.menu = event == Event::Menu;
                    if let Event::Section(id, host) = event {
                        platform::dock(host);
                        self.route_stash(id);
                    }
                    if let Some(cut) = self.cut_short.take() {
                        self.tell(cut.into(), false, None, Duration::from_secs(12));
                    }
                }
                #[cfg(all(windows, not(test)))]
                Event::Back => {
                    if !self.in_settings {
                        self.leave();
                    } else if !self.unsaved() {
                        if matches!(self.page, Page::Settings) { self.close_settings(); }
                        else { self.back(); }
                    }
                }
                Event::Settings => {
                    // Only what's open has any to show. Otherwise the popup asks for the password first.
                    if self.lock.is_some() && !self.in_settings {
                        // The popup would have said it, but it came and went at once. An import that was waiting is there again.
                        let said = self.note.take().filter(|_| self.waiting_import.is_none());
                        self.open_settings(Section::General);
                        self.note = said;
                    }
                }
                Event::Closed => {
                    if !self.in_settings {
                        self.leave();
                    }
                }
                // As when it loses the focus.
                Event::Beside if !self.goes_by_itself() => {}
                Event::Beside if self.waits_for_code() => platform::watch(),
                Event::Beside => self.leave(),
                // Nothing that isn't saved is lost to it.
                Event::Quit => {
                    if crate::integrated() { self.lock_now(); }
                    else if !self.would_lose() {
                        self.quit();
                    }
                }
                Event::Locked if self.extended() => {
                    self.lock_up(true);
                    self.leave();
                }
                Event::Locked if self.settings.with_windows => {
                    self.lock_and_say("Locked when Windows was.".into());
                }
                // It's out of sight either way.
                Event::Locked => {
                    if !self.in_settings {
                        self.leave();
                    }
                }
                Event::Tick => {
                    if self.unread {
                        self.read_settings();
                    }
                    self.idle_check();
                }
                Event::Seen => self.see(platform::seen()),
            }
        }
        self.hear_filled();
        self.hear_answer();
    }

    /// Whether something isn't saved that would be gone.
    fn would_lose(&self) -> bool {
        self.unfinished.is_some() || self.waiting_import.is_some() || self.changed(&self.page) || matches!(&self.page, Page::Import(step) if step.unfinished())
    }

    fn quit(&mut self) {
        self.lock_up(!self.remember);
        self.keep_place();
        self.quitting = true;
        self.ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        self.ctx.request_repaint();
    }

    fn extended(&self) -> bool {
        self.session.as_ref().is_some_and(|s| s.hours != 0)
    }

    fn check_session(&mut self) {
        if let Some(session) = self.session.as_mut().filter(|s| s.hours != 0) {
            let left = session.remaining(now().as_secs());
            if left.is_zero() {
                self.revoke_session();
                self.lock_up(true);
                self.why_locked = "The remembered session ended.".into();
            } else {
                platform::rest(left.min(Duration::from_secs(60)));
            }
        }
    }

    fn idle_check(&mut self) -> Instant {
        self.check_session();
        if self.extended() {
            return Instant::now();
        }
        if self.last_touch.elapsed() > Duration::from_secs(60 * self.settings.lock_after.max(1)) {
            self.last_touch = Instant::now();
            if self.passwords.is_some() || matches!(self.page, Page::Import(_) | Page::Recover(_)) || (!self.remember && self.lock.is_some()) {
                let why = format!("Locked after {} without use.", prefs::minutes(self.settings.lock_after.max(1)));
                if self.in_settings && matches!(&self.page, Page::Import(step) if step.waiting()) {
                    // It's only waiting for a file's password, so the page can stay. What's saved here can't.
                    if !self.remember {
                        self.forget_codes();
                    }
                    self.forget_passwords();
                    self.forget_typed();
                    self.fresh = true;
                    self.why_locked = why;
                } else {
                    self.lock_and_say(why);
                }
            }
        }
        // Never for long, as what's open and how long it may stay so can change meanwhile.
        let left = Duration::from_secs(60 * self.settings.lock_after.max(1)).saturating_sub(self.last_touch.elapsed());
        platform::rest(left.min(Duration::from_secs(60)));
        Instant::now()
    }

    /// Whether a click beside it closes it, which it doesn't while something is being filled in.
    fn goes_by_itself(&self) -> bool {
        !self.in_settings && (self.menu || matches!(self.page, Page::List | Page::Login(_) | Page::Groups(_) | Page::Locked | Page::Unlock | Page::News))
    }

    fn take_input(&mut self, ctx: &egui::Context) {
        let (touched, dropped, focused, closing) = ctx.input(|i| {
            (!i.events.is_empty(), i.raw.dropped_files.clone(), i.viewport().focused == Some(true), i.viewport().close_requested())
        });
        if closing && !self.quitting {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.leave();
        }
        if touched {
            // It may have been asleep for hours, and then this comes too late.
            self.last_touch = self.idle_check();
        }
        if focused {
            if !self.had_focus {
                platform::has_focus();
            }
            self.had_focus = true;
        } else if self.had_focus && self.opened.elapsed() > Duration::from_millis(250) && !self.waits_for_code() {
            // Clicking anywhere else closes it, except while it's waiting for something from there.
            self.had_focus = false;
            if self.goes_by_itself() {
                self.leave();
            }
        }
        if self.lock.is_none() {
            return;
        }
        self.take_dropped(ctx, &dropped);
        // A setup link or picture can be pasted from anywhere; other text goes to the focused box.
        let pasted = ctx.input_mut(|i| {
            let is_ours = |e: &egui::Event| match e {
                egui::Event::PasteImage(_) => true,
                egui::Event::Paste(text) => text.trim_start().to_lowercase().starts_with("otpauth"),
                _ => false,
            };
            let ours: Vec<_> = i.events.iter().filter(|e| is_ours(e)).cloned().collect();
            i.events.retain(|e| !is_ours(e));
            ours
        });
        for event in pasted {
            if matches!(&event, egui::Event::PasteImage(picture) if self.logo_pasted(picture)) {
                continue;
            }
            if !matches!(self.page, Page::Entry(_)) && self.unsaved() {
                break;
            }
            match event {
                egui::Event::Paste(text) => self.import(&[text]),
                egui::Event::PasteImage(picture) => {
                    let [w, h] = picture.resolution();
                    let gray = picture.pixels().iter().map(|c| ((u32::from(c.r()) * 77 + u32::from(c.g()) * 150 + u32::from(c.b()) * 29) >> 8) as u8);
                    if let Some(gray) = image::GrayImage::from_raw(w as u32, h as u32, gray.collect()) {
                        self.import_picture(&gray.into());
                    }
                }
                _ => {}
            }
        }
        if let Some(result) = self.scan.as_ref().and_then(|r| r.try_recv().ok()) {
            self.scan = None;
            match result {
                Ok(texts) if texts.is_empty() => self.complain("No QR code was found on your screen. Make sure all of it is showing."),
                Ok(texts) => self.import(&texts),
                Err(why) => self.complain(why),
            }
        }
    }
}

impl App {
    /// Each file has pages of its own to go through, so of several only the first is opened, and that's said.
    fn take_dropped(&mut self, ctx: &egui::Context, files: &[egui::DroppedFileHandle]) {
        if self.logos_dropped(files) {
            return;
        }
        let Some(file) = files.first() else { return };
        // One in place of an import that's open is what's wanted then.
        if !matches!(self.page, Page::Import(_)) && self.unsaved() {
            return;
        }
        // Before any of it is read, as a film would take up all the memory.
        if std::fs::metadata(file.path()).is_ok_and(|about| about.len() > imports::BIGGEST) {
            return self.complain(imports::too_big());
        }
        match file.bytes() {
            Ok(bytes) => self.import_bytes(ctx, file_name(file.path()), bytes.to_vec(), Some(file.path().to_owned()).filter(|p| p.is_file())),
            Err(why) => return self.complain(format!("That file couldn't be opened: {why}")),
        }
        if files.len() > 1 && matches!(self.page, Page::Import(_)) {
            self.complain("Only the first of those files was opened. Drop the others one at a time.");
        }
    }
}

impl eframe::App for App {
    /// Also runs while the popup is hidden, so locking doesn't wait for it to be opened.
    fn logic(&mut self, _: &egui::Context, _: &mut eframe::Frame) {
        // A new version is taking over, and whatever comes in is for that one.
        if platform::is_aside() {
            return;
        }
        self.take_events();
        let unnoticed = self.passwords.is_none() && !self.window.visible() && self.is_free();
        notice::tend(&self.updates, NAME, self.is_free(), unnoticed);
        self.lend();
        self.tell_free(self.window.visible());
    }

    fn raw_input_hook(&mut self, _: &egui::Context, input: &mut egui::RawInput) {
        self.hold_still(input);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        self.check_session();
        self.draw(ui);
        // Ctrl+C in a box may well be a password, so it's kept out of the history and wiped like any other.
        let mut copied = None;
        ui.ctx().output_mut(|out| {
            out.commands.retain_mut(|command| {
                let egui::OutputCommand::CopyText(text) = command else { return true };
                copied = Some(Zeroizing::new(std::mem::take(text)));
                false
            });
        });
        if let Some(Err(why)) = copied.map(|text| platform::copy_secret(&text, self.settings.clear_after)) {
            self.complain(format!("Couldn't copy: {why}"));
        }
    }

    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        look().panel.to_normalized_gamma_f32()
    }
}

impl App {
    // Both closing WinUtil and opening the quick panel must retire the detail
    // page. Dropping only in_settings used to draw Page::Settings at popup width.
    fn detach_settings(&mut self) {
        if !std::mem::take(&mut self.in_settings) { return; }
        self.keep_group();
        self.query.clear();
        match std::mem::replace(&mut self.page, Page::List) {
            Page::Import(step) if step.waiting() => {
                self.waiting_import = Some(step);
                self.cut_short = Some("Your import is still waiting in the settings.");
            }
            Page::Import(step) if step.unfinished() => self.cut_short = Some("The import wasn't finished, so nothing was added."),
            mut page => {
                if let Page::Entry(draft) = &mut page { draft.put_aside(); }
                if let Page::Group { at: Some(at), group } = &page { self.keep_members(*at, group); }
                self.unfinished = self.changed(&page).then_some(page);
            }
        }
        self.go(self.front());
    }

    fn draw(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        #[cfg(all(windows, not(test)))]
        if crate::integrated() && (self.in_settings || self.destination.is_some()) && !platform::docked() {
            self.detach_settings();
            self.leave();
            return;
        }
        #[cfg(all(windows, not(test)))]
        if platform::docked() {
            let Some((w, h)) = self.window.follow_slot() else {
                self.detach_settings();
                self.leave();
                return;
            };
            if self.in_settings || self.destination.is_some() {
                let native = ctx.native_pixels_per_point().unwrap_or(1.0);
                let zoom = (w as f32 / (settings::SIZE.x - 192.0)).min(h as f32 / settings::SIZE.y) / native;
                if (ctx.zoom_factor() - zoom).abs() > 0.005 {
                    ctx.set_zoom_factor(zoom);
                }
            }
            ctx.request_repaint_after(Duration::from_millis(40));
        } else if (ctx.zoom_factor() - self.settings.size.times()).abs() > 0.005 {
            ctx.set_zoom_factor(self.settings.size.times());
        }
        let palette = look();
        let key = egui::Id::unique("Smooth palette");
        if ctx.data(|d| d.get_temp::<Look>(key)) != Some(palette) {
            apply_theme(&ctx);
            ctx.data_mut(|d| d.insert_temp(key, palette));
        }
        notice::drawn(&ctx);
        self.take_input(&ctx);
        self.cover_again(&ctx);
        self.unseen_code(&ctx);
        let look = look();
        if self.destination.is_some() {
            // Unlock and setup occupy the same WinUtil surface as the requested
            // page. Leave no clickable tiles behind a floating password box.
            egui::CentralPanel::default().frame(egui::Frame::new().fill(look.panel)).show(ui, |ui| {
                let area = ui.max_rect();
                let width = WIDTH.min(area.width());
                let top = if matches!(self.page, Page::Locked) { area.height() * 0.20 } else { 20.0 };
                let form = Rect::from_min_size(egui::pos2(area.center().x - width / 2.0, area.top() + top), vec2(width, area.height() - top));
                ui.scope_builder(egui::UiBuilder::new().max_rect(form), |ui| {
                    if self.sheet.is_some() { self.sheet_page(ui); } else { self.page(ui); }
                    self.draw_note(ui);
                });
            });
            self.draw_again(&ctx);
            return;
        }
        if self.in_settings {
            egui::CentralPanel::default().frame(egui::Frame::new().fill(look.panel)).show(ui, |ui| self.settings_window(ui));
            // It may just have been closed.
            if self.in_settings {
                let size = (settings::SIZE * ctx.pixels_per_point()).round();
                if size != self.size {
                    self.size = size;
                    if !platform::docked() { self.window.centre((size.x as i32, size.y as i32)); }
                    #[cfg(not(windows))]
                    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(settings::SIZE));
                    ctx.request_repaint();
                }
                self.draw_again(&ctx);
                // Changes from the phone and a new version wait for as long as it's there.
                match self.copied.as_ref().map(|(_, when)| browse::SAID.checked_sub(when.elapsed())) {
                    Some(Some(left)) => ctx.request_repaint_after(left),
                    Some(None) => self.forget_row(),
                    None => {}
                }
            } else {
                self.size = Vec2::ZERO;
            }
            return;
        }
        let mut height = 0.0;
        egui::CentralPanel::default().frame(egui::Frame::new().fill(look.panel).inner_margin(MARGIN)).show(ui, |ui| {
            let mut above = 0.0;
            if !self.menu && self.sheet.is_none() && matches!(self.page, Page::List | Page::Locked) && notice::asks(&ctx) {
                above = notice::ASK;
                let picture = self.own_picture(&ctx);
                let logo = |painter: &egui::Painter, middle: egui::Pos2, size: f32| {
                    if let Some(picture) = &picture {
                        painter.image(picture.id(), Rect::from_center_size(middle, Vec2::splat(size)), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                    }
                };
                if let Some(answer) = notice::ask(ui, NAME, logo) {
                    self.updates.answer(answer);
                }
            }
            let body = ui.scope(|ui| {
                ui.set_width(WIDTH - 2.0 * MARGIN);
                self.noted = false;
                if self.menu {
                    self.menu_page(ui);
                } else if self.sheet.is_some() {
                    self.sheet_page(ui);
                } else {
                    self.page(ui);
                }
                if !self.noted {
                    self.draw_note(ui);
                }
            });
            height = above + body.response.rect.height() + 2.0 * MARGIN;
            if let Some(group) = self.group.and_then(|at| self.contents.groups.get(at)) {
                // A thin edge in the group's colour, so it's plain that not everything is here.
                let edge = Rect::from_min_size(pos2(0.0, 0.0), vec2(WIDTH, height));
                ui.painter().rect_stroke(edge, CornerRadius::same(8), Stroke::new(2.0, settings::tone(group.rgb()).gamma_multiply(0.75)), egui::StrokeKind::Inside);
            }
            if !self.in_settings && !self.menu && self.sheet.is_none() && matches!(self.page, Page::List | Page::Locked) && notice::badge(ui, Rect::from_min_size(pos2(0.0, 0.0), vec2(WIDTH, height)), &self.updates) {
                self.go(Page::News);
            }
        });
        if self.in_settings || self.draw_again(&ctx) {
            return;
        }
        let size = (vec2(WIDTH, height) * ctx.pixels_per_point()).round();
        if size != self.size {
            self.size = size;
            #[cfg(not(windows))]
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(vec2(WIDTH, height)));
            ctx.request_repaint();
        }
        if !self.waiting {
            self.window.place(Some((size.x as i32, size.y as i32)));
        }
        if let Some((_, when)) = &self.copied {
            let stays = self.settings.after == After::Stay || self.waits_for_code();
            match Duration::from_millis(if stays { 700 } else { 380 }).checked_sub(when.elapsed()) {
                Some(left) => ctx.request_repaint_after(left),
                None if stays => {
                    self.carry_on();
                    ctx.request_repaint();
                }
                None => self.leave(),
            }
        } else if self.waits_for_code()
            && let Some((_, since)) = &self.code_next
        {
            // It doesn't wait for ever.
            ctx.request_repaint_after(Duration::from_secs(self.settings.code_ready).saturating_sub(since.elapsed()));
        }
    }
}

// -------------------------------------------------------------------- pages

impl App {
    /// If the page changed halfway, what's drawn is part of the old one, and the wrong height. The new one takes its place
    /// before anyone sees that.
    fn draw_again(&self, ctx: &egui::Context) -> bool {
        if self.moved {
            ctx.request_discard("the page changed");
            ctx.request_repaint();
        }
        self.moved
    }

    /// A password that's shown doesn't stay so for ever, if that's what the settings say.
    fn cover_again(&mut self, ctx: &egui::Context) {
        let typed = matches!(&self.page, Page::Entry(draft) if draft.shown());
        if !self.peek && !typed {
            self.peeked = None;
            return;
        }
        let since = *self.peeked.get_or_insert_with(Instant::now);
        if self.settings.cover_after == 0 {
            return;
        }
        match Duration::from_secs(self.settings.cover_after).checked_sub(since.elapsed()).filter(|left| !left.is_zero()) {
            Some(left) => ctx.request_repaint_after(left),
            None => {
                (self.peek, self.peeked) = (false, None);
                if let Page::Entry(draft) = &mut self.page {
                    draft.cover();
                }
            }
        }
    }

    fn page(&mut self, ui: &mut egui::Ui) {
        let home = matches!(self.page, Page::Setup | Page::Locked | Page::List | Page::Settings | Page::Group { .. } | Page::Entry(_) | Page::Code { .. } | Page::TypeKey { .. } | Page::Match { .. });
        if !home && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            if !self.recover_back() {
                self.back();
            }
        }
        self.moved = false;
        let mut page = std::mem::replace(&mut self.page, Page::List);
        match &mut page {
            Page::Setup => self.setup_page(ui),
            Page::Locked => self.locked_page(ui),
            Page::Unlock => {
                self.title(ui, "Unlock passwords");
                let open = if self.in_settings { self.unlock_middle(ui) } else { self.unlock_box(ui) };
                if open {
                    self.back();
                }
            }
            Page::List => self.list_page(ui),
            Page::Login(row) => self.login_page(ui, row),
            Page::Groups(row) => self.groups_page(ui, row),
            Page::Settings => self.settings_page(ui),
            Page::Group { at, group } => self.group_page(ui, *at, group),
            Page::Bin { sure } => self.bin_page(ui, sure),
            Page::Checkup(kind) => self.checkup_page(ui, *kind),
            Page::Entry(draft) => self.entry_page(ui, draft),
            Page::Code { at, issuer, name, icon } => self.code_page(ui, *at, issuer, name, icon),
            Page::Match { at, then } => self.match_page(ui, *at, then),
            Page::Merge { found } => self.merge_page(ui, found),
            Page::Pick { id, title, user } => self.pick_page(ui, id, title, user),
            Page::TypeKey { login, new } => self.type_key_page(ui, login.as_deref(), new),
            Page::Remove { at } => self.remove_page(ui, *at),
            Page::Import(step) => self.import_page(ui, step),
            Page::Recover(step) => self.recover_page(ui, step),
            Page::ShowQr { at, size, cells } => self.qr_page(ui, *at, *size, cells),
            Page::ChangePassword => self.change_page(ui),
            Page::Phone(step) => self.phone_page(ui, step),
            Page::Making(sample) => self.making_page(ui, sample),
            Page::Keys => self.keys_page(ui),
            Page::News => self.news_page(ui),
        }
        if !self.moved {
            self.page = page;
        }
    }

    /// The new version, over the whole popup.
    fn news_page(&mut self, ui: &mut egui::Ui) {
        ui.allocate_exact_size(vec2(ui.available_width(), notice::PAGE - 2.0 * MARGIN), Sense::hover());
        let picture = self.own_picture(ui.ctx());
        let sheet = Rect::from_min_size(pos2(0.0, 0.0), vec2(WIDTH, notice::PAGE));
        let stays = notice::page(ui, sheet, &self.updates, NAME, |painter, middle, size| {
            if let Some(picture) = picture {
                painter.image(picture.id(), Rect::from_center_size(middle, Vec2::splat(size)), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
        });
        if !stays {
            self.back();
        }
    }

    /// The code as a picture for a phone to scan, on white, as some phones can't read it on anything else.
    fn qr_page(&mut self, ui: &mut egui::Ui, at: usize, size: usize, cells: &[bool]) {
        let whole = ui.max_rect();
        if look::top(ui, whole, "QR code") {
            self.back();
            return;
        }
        let Some(account) = self.account(at).cloned() else { return };
        let y = self.portrait(ui, whole, &account, 46.0);
        let sheet = draw_qr(ui.painter(), pos2(whole.center().x, y + 16.0), size, cells);
        let foot = pos2(whole.center().x, sheet.max.y + 26.0);
        ui.painter().text(foot, Align2::CENTER_CENTER, "Scan it with your phone", medium(13.5), look().text);
        ui.painter().text(foot + vec2(0.0, 21.0), Align2::CENTER_CENTER, "Anyone else who scans it gets your codes too", medium(12.5), look().quiet);
    }

    fn remove_page(&mut self, ui: &mut egui::Ui, at: usize) {
        let whole = ui.max_rect();
        if look::top(ui, whole, "Remove code") {
            self.back();
            return;
        }
        let Some(account) = self.account(at).cloned() else { return };
        let y = self.portrait(ui, whole.translate(vec2(0.0, 56.0)), &account, 56.0);
        let about = "Turn off two-factor on the site first, or you could be locked out.";
        let text = ui.painter().layout_job(egui::text::LayoutJob { halign: egui::Align::Center, ..egui::text::LayoutJob::simple(about.into(), medium(13.5), look().quiet, 250.0) });
        let tall = text.size().y;
        ui.painter().galley(pos2(whole.center().x, y + 14.0), text, look().quiet);
        let wide = settings::pill_width(ui, "Keep it") + settings::pill_width(ui, "Remove the code") + 8.0;
        let row = Rect::from_min_size(pos2(whole.center().x - wide / 2.0, y + tall + 34.0), vec2(wide + 2.0, 36.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(row).layout(egui::Layout::left_to_right(egui::Align::Min)), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if settings::pill(ui, "Keep it", true).clicked() {
                self.back();
            } else if settings::red_pill(ui, "Remove the code").clicked() {
                self.remove_code(at);
            }
        });
    }

    /// A code's logo and names in the middle of the top. Gives where they end.
    fn portrait(&mut self, ui: &egui::Ui, whole: Rect, account: &Account, size: f32) -> f32 {
        let spot = Rect::from_center_size(pos2(whole.center().x, whole.min.y + 66.0 + size / 2.0), Vec2::splat(size));
        let picture = rows::code_icon(&account, &account.issuer).and_then(|icon| self.picture(ui.ctx(), icon));
        look::big_logo(ui.painter(), spot, picture.as_ref(), account.title());
        let mut y = spot.max.y + 10.0;
        for (text, font, ink) in [(account.title(), bold(17.0), look().text), (account.subtitle(), medium(13.0), look().quiet)] {
            if !text.is_empty() {
                let text = cut(ui.painter(), whole.width() - 60.0, text, font, ink);
                let tall = text.size().y;
                ui.painter().galley(pos2(motion::near(ui.ctx(), whole.center().x - text.size().x / 2.0), y), text, ink);
                y += tall + 2.0;
            }
        }
        y
    }

    fn change_page(&mut self, ui: &mut egui::Ui) {
        self.title(ui, "Change master password");
        if self.moved {
            return;
        }
        const VALUE: f32 = 160.0;
        let now = settings::card(ui, |ui| entry::labelled(ui, "Current password", "", &mut self.third, true, 0.0));
        ui.add_space(8.0);
        let [first, second] = settings::card(ui, |ui| {
            let first = entry::labelled(ui, "New password", "", &mut self.first, true, 0.0);
            if !self.first.is_empty() {
                look::strength_from(ui, stash::strength::of(&self.first, &[]), VALUE);
            }
            settings::rule(ui);
            let line = ui.cursor().min.y + 22.0;
            let second = entry::labelled(ui, "Same again", "", &mut self.second, true, 26.0);
            // Said as soon as it is, and only then: it's never the same while it's being typed.
            let same = motion::turn(ui.ctx(), egui::Id::unique("same again"), !self.first.is_empty() && *self.first == *self.second, motion::SMOOTH);
            if same > 0.0 {
                popup::tick(ui.painter(), Rect::from_center_size(pos2(ui.min_rect().max.x - 23.0, line), Vec2::splat(18.0)), same);
            }
            [first, second]
        });
        settings::remark(ui, "Nobody can reset it for you, so keep a note of the new one somewhere safe. Copies from before today keep opening with the old one.");
        if self.fresh && !self.third.is_empty() {
            // That one was right. It's the new one that needs another look.
            self.fresh = false;
            first.request_focus();
        }
        if self.submit(ui, "Change", &[&now, &first, &second]) {
            self.change_password();
        }
    }

    fn start_toggle(&mut self, ui: &mut egui::Ui) {
        if !crate::integrated() && platform::CAN_REMEMBER && item(ui, "Start with Windows", Some(self.start_along)) {
            self.start_along = !self.start_along;
            self.fresh = true;
        }
    }

    fn password_name(&self) -> &'static str {
        if self.settings.shared { "Master password (same as KeePass)" } else { "Master password" }
    }

    fn setup_page(&mut self, ui: &mut egui::Ui) {
        if self.backup.is_some() {
            self.backup_page(ui);
            return;
        }
        if self.spares {
            heading(ui, "Your passwords' file is gone");
            quiet(ui, "Copies of it are still here, so you can most likely carry on where you were.");
            if button(ui, "Use a copy").clicked() {
                self.open_spares();
                return;
            }
            ui.add_space(10.0);
            quiet(ui, "Or start again with nothing in it. The copies stay.");
        }
        heading(ui, "Choose a master password");
        quiet(ui, "It opens everything you save here. Nobody can reset it for you, so keep a note of it somewhere safe.");
        self.begin_in(ui, "Password");
        let first = field(ui, "Password", &mut self.first, true);
        let second = field(ui, "Same again", &mut self.second, true);
        self.stay_unlocked(ui);
        self.start_toggle(ui);
        if self.second.is_empty() && first.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            second.request_focus();
        } else if self.submit(ui, "Start", &[&first, &second])
            && let Some(lock) = self.new_lock()
        {
            self.unlocked(Contents::default(), Some(Passwords::default()), lock);
            if let Err(why) = self.save() {
                // Better to hear it now than after putting everything in.
                (self.lock, self.passwords, self.problem) = (None, None, why);
                return;
            }
            self.session = Some(session::Session::new(now().as_secs()));
            self.spares = false;
            self.go(Page::List);
            if let Err(why) = self.set_remembered(self.remember) {
                self.complain(why);
            }
            self.start_with_windows();
            if let Some(section) = self.destination.take() { self.open_settings(section); }
        }
        if !self.moved && item(ui, "I have a backup", None) {
            self.choose_backup();
        }
    }

    /// Moving to a new PC: a backup is opened as it is, with the password it already has.
    fn choose_backup(&mut self) {
        self.ask(For::Start, |dialog| dialog.set_title("Choose your backup").add_filter(format!("{NAME} backup"), &["vault", "dat"]).pick_file());
    }

    fn start_from(&mut self, path: &Path) {
        self.forget_typed();
        self.problem.clear();
        self.fresh = true;
        match vault::read(path) {
            Ok(bytes) if vault::is_vault(&bytes) => self.backup = Some(bytes),
            Ok(_) => self.problem = format!("That isn't a {NAME} backup. To bring in other files, start first and then import them."),
            Err(why) => self.problem = why.to_string(),
        }
    }

    fn backup_page(&mut self, ui: &mut egui::Ui) {
        heading(ui, "Open your backup");
        quiet(ui, "Type the master password from when it was saved. It stays the same here.");
        self.begin_in(ui, "Master password");
        let password = field(ui, "Master password", &mut self.first, true);
        self.stay_unlocked(ui);
        self.start_toggle(ui);
        let wanted = self.submit(ui, "Open", &[&password]);
        if item(ui, "Start without it", None) || ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.backup = None;
            self.forget_typed();
            self.problem.clear();
            self.fresh = true;
        } else if wanted {
            // Only kept here once it's known to open.
            let Some(bytes) = &self.backup else { return };
            let kept = match vault::open(bytes, &self.first) {
                Ok(_) => vault::write(&self.vault_path(), bytes),
                Err(why) => Err(why.to_string()),
            };
            if let Err(why) = kept {
                self.reject(why);
            } else if self.unlock() {
                self.backup = None;
                self.go(Page::List);
                self.start_with_windows();
                if let Some(section) = self.destination.take() { self.open_settings(section); }
            }
        }
    }

    fn locked_page(&mut self, ui: &mut egui::Ui) {
        if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.leave();
        }
        if self.unlock_box(ui) {
            self.go(Page::List);
            if let Some(section) = self.destination.take() { self.open_settings(section); }
        } else if !self.moved {
            self.stay_unlocked(ui);
        }
    }

    /// A box for the master password. True once it has opened everything.
    fn unlock_box(&mut self, ui: &mut egui::Ui) -> bool {
        ui.add_space(14.0);
        let spot = Rect::from_min_size(ui.cursor().min + vec2(8.0, 0.0), vec2(ui.available_width() - 16.0, 0.0));
        let open = self.door(ui, spot, 64.0);
        ui.add_space(8.0);
        self.way_back(ui);
        open
    }

    /// A click beside the only box in the popup takes the cursor out of it, and what's typed next would go nowhere.
    fn keep_typing(&mut self, ui: &egui::Ui) {
        self.fresh |= ui.ctx().memory(|m| m.focused().is_none());
    }

    /// After a save, and at most once a day: a copy in the folder that was picked for them, off to the side as that may be slow.
    fn copy_aside(&mut self) {
        let Some(folder) = self.settings.second.clone() else { return };
        let now = now().as_secs();
        if self.aside.is_some() || now.abs_diff(self.settings.second_done) < 20 * 3600 {
            return;
        }
        let Some(sealed) = self.lock.as_ref().and_then(|lock| vault::seal(&self.contents, self.passwords.as_ref(), lock).ok()) else { return };
        let (send, receive) = mpsc::channel();
        let ctx = self.ctx.clone();
        let (day, kept) = (vault::date(local(now)), self.settings.second_kept);
        let home = self.folder.clone();
        std::thread::spawn(move || {
            let _ = send.send(vault::keep_in(&folder, &day, &sealed.bytes, kept, &vault::stores(&home)));
            ctx.request_repaint();
        });
        self.aside = Some(receive);
    }

    /// Whether that worked.
    fn copied_aside(&mut self) {
        let Some(answer) = self.aside.as_ref().and_then(|work| work.try_recv().ok()) else { return };
        self.aside = None;
        match answer {
            Ok(()) => {
                self.settings.second_done = now().as_secs();
                self.second_problem = false;
                self.save_settings();
            }
            Err(_) => self.second_problem = true,
        }
    }

    /// One box for a password, which ends up in `first`. In the settings its button is in it. True when it's to be tried.
    fn ask_password(&mut self, ui: &mut egui::Ui, hint: &str, label: &str) -> bool {
        if !self.in_settings {
            self.keep_typing(ui);
            self.begin_in(ui, hint);
            let password = field(ui, hint, &mut self.first, true);
            return self.submit(ui, label, &[&password]);
        }
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width().min(380.0), door::BOX), Sense::hover());
        let wanted = self.password_box(ui, rect, hint, label, 0.0);
        if !self.problem.is_empty() {
            ui.label(RichText::new(&self.problem).color(ERROR).font(medium(12.5)));
        }
        wanted && !self.moved
    }

    fn change_password(&mut self) {
        // Asked for again, so someone who finds this open can't lock its owner out.
        let (passwords, was) = match vault::read(&self.vault_path()).and_then(|bytes| vault::open(&bytes, &self.third)) {
            Ok((_, passwords, lock)) => (passwords, lock),
            Err(why) => {
                self.problem = if why == vault::OpenError::WrongPassword { "The current password isn't right.".into() } else { why.to_string() };
                self.third.zeroize();
                self.fresh = true;
                return;
            }
        };
        let Some(lock) = self.new_lock() else { return };
        let new = self.first.clone();
        let lock = match &self.lock {
            Some(old) => lock.replacing(old),
            None => lock,
        };
        let book = self.book_with(&was);
        // Nothing may go to the phone, or into the notebook, with the old key and under the new password.
        let kept = self.phone.put_away();
        // The passwords have to be sealed again too, so if they were locked they're open from here on.
        let before = (self.lock.replace(lock), self.passwords.clone());
        self.passwords.get_or_insert(passwords);
        if let Err(why) = self.save() {
            (self.lock, self.passwords) = before;
            self.phone.take_back(kept);
            self.problem = why;
            return;
        }
        let revoke = self.extended() || self.folder.join("google-drive.dat").exists();
        self.revoke_session();
        if std::mem::take(&mut self.settings.shared) {
            self.save_settings();
        }
        self.write_said();
        let linked = book.is_some();
        let code = self.cut_off_phone(book, &new);
        self.rebuild();
        self.back();
        if let Some(code) = code {
            self.go(Page::Settings);
            self.go(code);
            self.say("Password changed. Scan this new code with your phone.");
        } else if linked {
            self.warn("Password changed. Your phone has to be linked again, under Settings, Phone.");
        } else {
            self.say("Password changed. Older backups keep the old one.");
        }
        if self.remember && let Err(why) = self.set_remembered(true) {
            self.complain(why);
        }
        if revoke { self.lock_up(true); }
    }

    fn stay_unlocked(&mut self, ui: &mut egui::Ui) {
        if platform::CAN_REMEMBER && item(ui, "Keep codes unlocked on this PC", Some(self.remember)) {
            self.remember = !self.remember;
            // Back to the box, which the click took the typing away from.
            self.fresh = true;
        }
    }

    fn new_lock(&mut self) -> Option<Lock> {
        if self.first.chars().count() < SHORTEST_PASSWORD {
            self.problem = format!("Use at least {SHORTEST_PASSWORD} characters.");
        } else if self.first.trim() != self.first.as_str() {
            // Pasted along unnoticed, and then it's not the password on the note.
            self.problem = "It starts or ends with a space. Leave that out.".into();
        } else if *self.first != *self.second {
            self.problem = "The two passwords don't match.".into();
        } else {
            match Lock::new(&self.first) {
                Ok(lock) => return Some(lock),
                Err(why) => self.problem = why,
            }
        }
        self.fresh = true;
        None
    }

    fn leave_group(&mut self) {
        if let Some(group) = self.group.take().and_then(|at| self.contents.groups.get(at)) {
            // Otherwise its name would be taken straight back in.
            self.declined = group.name.clone();
        }
        (self.selected, self.scrolled, self.fresh) = (0, 0, true);
    }

    /// Something if Enter was pressed.
    fn keys(&mut self, ui: &egui::Ui, shown: &[Row]) -> Option<Take> {
        let pressed = |modifiers, key| ui.input_mut(|i| i.consume_key(modifiers, key));
        let last = shown.len().saturating_sub(1);
        self.selected = self.selected.min(last);
        let before = self.selected;
        let plan = self.plan(self.seen(), shown);
        let line = plan.across();
        if pressed(Modifiers::NONE, Key::ArrowDown) && self.selected / line < last / line {
            self.selected = (self.selected + line).min(last);
        }
        if pressed(Modifiers::NONE, Key::ArrowUp) && self.selected >= line {
            self.selected -= line;
        }
        // Among tiles there are some beside it too.
        if line > 1 && pressed(Modifiers::NONE, Key::ArrowRight) {
            self.selected = (self.selected + 1).min(last);
        }
        if line > 1 && pressed(Modifiers::NONE, Key::ArrowLeft) {
            self.selected = self.selected.saturating_sub(1);
        }
        if self.selected != before {
            self.scrolled = plan.reach(self.scrolled, self.selected);
        }
        if (self.has_passwords() || !self.contents.accounts.is_empty()) && pressed(Modifiers::NONE, Key::Tab) {
            self.next_tab();
            self.moved = true;
            return None;
        }
        // In the box for the master password, Backspace is for what's typed there.
        if self.query.is_empty() && self.group.is_some() && ((!self.unlocking() && pressed(Modifiers::NONE, Key::Backspace)) || pressed(Modifiers::NONE, Key::Escape)) {
            self.leave_group();
            self.moved = true;
            return None;
        }
        if pressed(Modifiers::NONE, Key::Escape) {
            if crate::integrated() && self.searching && !self.unlocking() {
                self.close_search();
                return None;
            }
            if self.query.is_empty() {
                self.leave();
            }
            self.query.clear();
            self.code_next = None;
        }
        if self.unlocking() {
            return None;
        }
        if let Some(row) = shown.get(self.selected).filter(|_| self.copied.is_none()).cloned() {
            // In the middle of what's typed, it still moves the cursor.
            let id = egui::Id::unique("search");
            let last = self.query.is_empty() || egui::TextEdit::load_state(ui.ctx(), id).and_then(|state| state.cursor.char_range()).is_some_and(|range| range.primary == range.secondary && range.primary.index.0 >= self.query.chars().count());
            if pressed(Modifiers::CTRL, Key::ArrowRight) || (last && pressed(Modifiers::NONE, Key::ArrowRight)) {
                self.by_key = true;
                self.open_row(&row);
                return None;
            }
        }
        let take = [(Modifiers::CTRL, Take::User), (Modifiers::SHIFT, Take::Code), (Modifiers::NONE, Take::Next)].into_iter().find(|(held, _)| pressed(*held, Key::Enter));
        take.filter(|_| self.copied.is_none()).map(|(_, take)| take)
    }

    fn take_row(&mut self, shown: &[Row], take: Take) {
        match shown.get(self.selected) {
            Some(row) if take == Take::User => {
                if row.user.is_empty() { self.complain("There's no username with this one.") } else { self.copy_user(row) }
            }
            Some(row) if take == Take::Code => {
                // The list may only be showing its other half.
                let whole = self.rows.iter().find(|r| r.key() == row.key() && r.code.is_some()).cloned();
                match whole {
                    Some(whole) => self.copy_code(&whole),
                    None => self.complain("There's no code with this one."),
                }
            }
            Some(row) if row.code.is_some() && (row.login.is_none() || self.wants_code() == Some(&row.key())) => self.copy_code(row),
            Some(row) => self.copy_password(row),
            None if self.has_passwords() && self.passwords.is_none() => self.go(Page::Unlock),
            None => {}
        }
    }

    fn picture(&mut self, ctx: &egui::Context, icon: u16) -> Option<egui::TextureHandle> {
        if !self.pictures.contains_key(&icon) {
            let picture = egui::ColorImage::from_rgba_unmultiplied([icons::SIZE; 2], &icons::pixels(icon)?);
            let options = egui::TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear));
            self.pictures.insert(icon, ctx.load_texture(format!("logo {icon}"), picture, options));
        }
        self.pictures.get(&icon).cloned()
    }

    /// Whose page this is, with a way back. True when that's pressed.
    fn menu_head(&mut self, ui: &mut egui::Ui, row: &Row) -> bool {
        let (rect, back) = ui.allocate_exact_size(vec2(ui.available_width(), 50.0), Sense::click());
        back.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Back from {}", row.name)));
        let lit = settings::lit(ui, &back);
        let ink = look().quiet.lerp_to_gamma(look().text, lit);
        settings::glyph(ui.painter(), Glyph::Left, Rect::from_center_size(pos2(rect.min.x + 13.0 - lit, rect.center().y), Vec2::splat(13.0)), ink);
        let picture = row.icon.and_then(|icon| self.picture(ui.ctx(), icon));
        settings::logo(ui.painter(), Rect::from_center_size(pos2(rect.min.x + 42.0, rect.center().y), Vec2::splat(28.0)), picture.as_ref(), &row.name);
        let (start, room) = (rect.min.x + 67.0, rect.width() - 75.0);
        if row.user.is_empty() {
            line(ui.painter(), pos2(start, rect.center().y - 9.0), room, &row.name, bold(14.5), look().text);
        } else {
            line(ui.painter(), pos2(start, rect.min.y + 7.0), room, &row.name, bold(14.5), look().text);
            line(ui.painter(), pos2(start, rect.min.y + 27.0), room, self.under(row), medium(12.0), look().quiet);
        }
        let y = rect.max.y + 2.0;
        settings::hair(ui.painter(), rect.min.x + 8.0, rect.max.x - 8.0, y);
        ui.add_space(7.0);
        back.clicked()
    }

    fn copy_user(&mut self, row: &Row) {
        match platform::copy_text(&row.user) {
            Ok(()) => {
                sound::play(Sound::Copy);
                if self.settings.after == After::Stay {
                    self.say("Username copied.");
                } else {
                    self.leave();
                }
            }
            Err(why) => self.complain(why),
        }
    }

    /// The groups one login is in, and those it could be in.
    fn groups_page(&mut self, ui: &mut egui::Ui, row: &Row) {
        if self.menu_head(ui, row) || ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowLeft)) {
            self.back();
            return;
        }
        let groups: Vec<_> = self.contents.groups.iter().map(|g| (g.name.clone(), settings::tone(g.rgb()), g.has(row))).collect();
        // Folders from another app can make a lot of them.
        let picked = egui::ScrollArea::vertical().max_height(5.0 * ROW).show(ui, |ui| tags::choose(ui, &groups)).inner;
        if let Some(at) = picked {
            let on = groups[at].2;
            self.change_groups(|groups| groups[at].set(row, !on));
        }
    }

    // ------------------------------------------------------------ parts of pages

    fn title(&mut self, ui: &mut egui::Ui, text: &str) {
        if self.in_settings {
            if settings::sub_title(ui, text) {
                self.back();
            }
            return;
        }
        let look = look();
        let (rect, back) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
        back.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Back from {text}")));
        let ink = if back.hovered() || back.has_focus() { look.text } else { look.quiet };
        let tip = pos2(rect.min.x + 11.0, rect.center().y);
        ui.painter().line(vec![tip + vec2(4.5, -4.5), tip, tip + vec2(4.5, 4.5)], Stroke::new(1.6, ink));
        line(ui.painter(), pos2(rect.min.x + 26.0, rect.center().y - 9.0), rect.width() - 30.0, text, bold(14.5), look.text);
        if back.clicked() {
            self.back();
        }
    }

    /// Puts the cursor in a field before it looks at what's typed: the first letters can come along with the first picture.
    fn begin_in(&mut self, ui: &egui::Ui, hint: &str) {
        if std::mem::take(&mut self.fresh) {
            ui.memory_mut(|m| m.request_focus(egui::Id::unique(("field", hint))));
        }
    }

    /// The problem line and button under some boxes. Also puts the cursor in the first box.
    fn submit(&mut self, ui: &mut egui::Ui, label: &str, boxes: &[&egui::Response]) -> bool {
        if std::mem::take(&mut self.fresh) {
            boxes[0].request_focus();
        }
        let enter = ui.input(|i| i.key_pressed(Key::Enter)) && boxes.iter().any(|b| b.lost_focus());
        if self.in_settings {
            ui.add_space(12.0);
            let clicked = ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 14.0;
                // It's only bright once there's something in every box.
                let ready = [&self.first, &self.second, &self.third].iter().all(|typed| !typed.is_empty());
                let clicked = settings::pill(ui, label, ready).clicked();
                if !self.problem.is_empty() {
                    ui.add(egui::Label::new(RichText::new(&self.problem).color(ERROR).font(medium(13.0))).wrap());
                }
                clicked
            });
            return (clicked.inner || enter) && !self.moved;
        }
        if !self.problem.is_empty() {
            indented(ui, RichText::new(&self.problem).color(ERROR).font(medium(12.5)));
        }
        (button(ui, label).clicked() || enter) && !self.moved
    }

    fn reject(&mut self, why: String) {
        self.problem = why;
        self.forget_typed();
        self.fresh = true;
    }

    fn draw_note(&mut self, ui: &mut egui::Ui) {
        let Some(note) = &self.note else { return };
        let Some(left) = note.until.checked_duration_since(Instant::now()) else {
            self.end_note();
            ui.ctx().request_repaint();
            return;
        };
        ui.ctx().request_repaint_after(left);
        indented(ui, RichText::new(&note.text).font(medium(12.5)).color(if note.bad { ERROR } else { AMBER }));
    }
}

// -------------------------------------------------------------------- pieces

#[derive(Clone, Copy, PartialEq)]
struct Look {
    dark: bool,
    card: Color32,
    on_accent: Color32,
    track: Color32,
    panel: Color32,
    raised: Color32,
    text: Color32,
    quiet: Color32,
    accent: Color32,
}

static LOOK: std::sync::RwLock<Look> = std::sync::RwLock::new(Look {
    dark: true,
    card: Color32::from_rgb(0x20, 0x23, 0x25),
    on_accent: Color32::from_rgb(0x16, 0x18, 0x1A),
    track: Color32::from_rgb(0x46, 0x4B, 0x4F),
    panel: Color32::from_rgb(0x16, 0x18, 0x1A),
    raised: Color32::from_rgb(0x27, 0x2A, 0x2C),
    text: Color32::from_rgb(0xF5, 0xF6, 0xF7),
    quiet: Color32::from_rgb(0x9C, 0xA1, 0xA6),
    accent: Color32::from_rgb(0xF5, 0xF6, 0xF7),
});

pub fn set_theme(dark: bool, colors: [[u8; 3]; 8]) {
    let [panel, card, raised, text, quiet, accent, on_accent, track] = colors.map(|[r,g,b]| Color32::from_rgb(r,g,b));
    *LOOK.write().unwrap() = Look { dark, panel, card, raised, text, quiet, accent, on_accent, track };
}

fn look() -> Look {
    *LOOK.read().unwrap()
}

fn overlay_ink(alpha: u8) -> Color32 {
    if look().dark { Color32::from_white_alpha(alpha) } else { Color32::from_black_alpha(alpha) }
}

#[cfg(not(test))]
fn now() -> Duration {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default()
}

/// What these texts hold together, and what was wrong with one that holds nothing. A screen can show other QR codes beside the one
/// that's meant, or the same one twice.
fn gather(texts: &[String]) -> (otp::Import, Option<String>) {
    let (mut all, mut problem) = (otp::Import::default(), None);
    for text in texts {
        match otp::import_text(text) {
            Ok(import) => {
                for account in import.accounts {
                    if !all.accounts.contains(&account) {
                        all.accounts.push(account);
                    }
                }
                all.skipped.extend(import.skipped);
                all.parts.extend(import.parts);
            }
            Err(why) => problem = Some(why),
        }
    }
    (all, problem)
}

/// Adds a code, unless it's here. A counter that has moved on since is still the same code.
fn put(accounts: &mut Vec<Account>, code: Account) {
    let counter = |a: &Account| if let Kind::Counter { next } = a.kind { Some(next) } else { None };
    // One key is one account. If the rest is different, one of the two was wrong, and the newer one is meant to put that right.
    match accounts.iter_mut().find(|a| a.secret == code.secret) {
        Some(old) => {
            let next = counter(old).max(counter(&code));
            if old.icon.is_none() {
                old.icon.clone_from(&code.icon);
            }
            (old.algorithm, old.digits, old.kind) = (code.algorithm, code.digits, code.kind);
            if let (Kind::Counter { next: now }, Some(next)) = (&mut old.kind, next) {
                *now = next;
            }
        }
        None => accounts.push(code),
    }
}

#[cfg(test)]
use safety::now;

/// Seconds by the clock on the wall, for dates people see: in Adelaide it's still yesterday in London until 10:30.
fn local(unix_seconds: u64) -> u64 {
    unix_seconds.saturating_add_signed(platform::ahead_of_utc(unix_seconds))
}

fn clock() -> u64 {
    local(now().as_secs())
}

fn file_name(path: &Path) -> String {
    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
}

fn medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

fn style(ctx: &egui::Context) {
    // Only these: the fonts egui brings know hardly a letter that Inter doesn't, and no emoji.
    let mut fonts = egui::FontDefinitions::empty();
    for (name, bytes, families) in [
        ("inter", include_bytes!("../assets/Inter-Medium.otf").as_slice(), &[FontFamily::Proportional, FontFamily::Monospace][..]),
        ("inter-bold", include_bytes!("../assets/Inter-SemiBold.otf").as_slice(), &[FontFamily::Name("bold".into())]),
    ] {
        fonts.font_data.insert(name.into(), egui::FontData::from_static(bytes).into());
        for family in families {
            fonts.families.insert(family.clone(), vec![name.to_owned()]);
        }
    }
    ctx.set_fonts(fonts);
    // Other scripts and emoji come from Windows. Listing its fonts takes a while, so that waits for the first letter that needs one.
    #[cfg(windows)]
    {
        let system = std::sync::OnceLock::new();
        ctx.add_font_provider(std::sync::Arc::new(move |request: &egui::FallbackRequest<'_>| {
            egui::FontProvider::font_for(system.get_or_init(egui_system_font_provider::SystemFontProvider::new), request)
        }));
    }
    apply_theme(ctx);
}

fn apply_theme(ctx: &egui::Context) {
    ctx.set_theme(if look().dark { egui::Theme::Dark } else { egui::Theme::Light });
    ctx.all_styles_mut(|style| {
        use egui::TextStyle::{Body, Button, Small};
        let look = look();
        style.text_styles.insert(Body, medium(14.0));
        style.text_styles.insert(Button, medium(14.0));
        style.text_styles.insert(Small, medium(12.0));
        style.spacing.item_spacing = vec2(6.0, 4.0);
        let v = &mut style.visuals;
        v.override_text_color = Some(look.text);
        v.panel_fill = look.panel;
        v.text_edit_bg_color = Some(look.raised);
        v.selection.bg_fill = look.accent.gamma_multiply(0.25);
        v.selection.stroke = Stroke::new(1.0, look.quiet);
        // Thin, always there when there's more to see, and clear of the edges of what it scrolls.
        style.spacing.scroll = egui::style::ScrollStyle { floating_width: 3.0, bar_width: 6.0, bar_outer_margin: 4.0, dormant_handle_opacity: 0.22, active_handle_opacity: 0.3, interact_handle_opacity: 0.5, active_background_opacity: 0.0, interact_background_opacity: 0.0, fade: egui::style::ScrollFadeStyle { strength: 0.35, size: 16.0 }, ..egui::style::ScrollStyle::floating() };
        for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open, &mut v.widgets.noninteractive] {
            w.corner_radius = CornerRadius::same(7);
            w.expansion = 0.0;
            w.bg_stroke = Stroke::NONE;
        }
    });
}

fn heading(ui: &mut egui::Ui, text: &str) {
    indented(ui, RichText::new(text).font(bold(15.5)));
}

fn quiet(ui: &mut egui::Ui, text: &str) {
    indented(ui, RichText::new(text).color(look().quiet).font(medium(12.5)));
}

/// Text that starts where the lines of a menu do.
fn indented(ui: &mut egui::Ui, text: RichText) {
    egui::Frame::new().inner_margin(egui::Margin { left: 10, right: 6, top: 2, bottom: 4 }).show(ui, |ui| ui.label(text));
}

fn field(ui: &mut egui::Ui, hint: &str, text: &mut String, hidden: bool) -> egui::Response {
    let answer = ui.add(
        egui::TextEdit::singleline(text)
            .id(egui::Id::unique(("field", hint)))
            .password(hidden)
            .hint_text(RichText::new(hint).color(look().quiet))
            .desired_width(f32::INFINITY)
            .margin(egui::Margin::symmetric(10, 8)),
    );
    look::cursor_inside(ui.ctx(), answer.id, text);
    answer
}

fn button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let look = look();
    let label = RichText::new(text).font(bold(14.0)).color(look.on_accent);
    let answer = ui.add_sized([ui.available_width(), 34.0], egui::Button::new(label).fill(look.accent));
    settings::ring(ui, answer.rect.shrink(2.0), 5, &answer, look.panel);
    answer
}

/// One line of a menu, with a switch if it's something that can be on or off.
fn item(ui: &mut egui::Ui, text: &str, on: Option<bool>) -> bool {
    let look = look();
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
    response.widget_info(|| match on {
        Some(on) => egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, text),
        None => egui::WidgetInfo::labeled(egui::Role::Button, true, text),
    });
    if response.hovered() || response.has_focus() {
        ui.painter().rect_filled(rect, CornerRadius::same(7), look.raised);
    }
    line(ui.painter(), pos2(rect.min.x + 10.0, rect.center().y - 9.0), rect.width() - if on.is_some() { 54.0 } else { 20.0 }, text, medium(14.0), look.text);
    if let Some(on) = on {
        settings::toggle(ui, response.id, pos2(rect.max.x - 10.0, rect.center().y), 18.0, on);
    }
    response.clicked()
}

/// The same, but it's the middle that goes when there's no room: the end is often what tells two of someone's accounts apart.
fn cut_middle(painter: &egui::Painter, width: f32, text: &str, font: FontId) -> String {
    let fits = |text: &str| painter.layout_no_wrap(text.to_owned(), font.clone(), Color32::PLACEHOLDER).size().x <= width;
    let letters: Vec<char> = text.chars().collect();
    if fits(text) || letters.len() < 9 {
        return text.to_owned();
    }
    let end: String = letters[letters.len() - 5..].iter().collect();
    let short = |n: usize| format!("{}…{end}", letters[..n].iter().collect::<String>());
    let (mut fit, mut over) = (3, letters.len() - 5);
    if !fits(&short(fit)) {
        return text.to_owned();
    }
    // Halving what's left each time. One letter less at a time takes all the memory there is for a whole page of text.
    while over - fit > 1 {
        let n = (fit + over) / 2;
        if fits(&short(n)) { fit = n } else { over = n }
    }
    short(fit)
}

/// One line of text, shortened with an ellipsis if it doesn't fit.
fn line(painter: &egui::Painter, at: egui::Pos2, width: f32, text: &str, font: FontId, colour: Color32) {
    painter.galley(at, cut(painter, width, text, font, colour), colour);
}

fn cut(painter: &egui::Painter, width: f32, text: &str, font: FontId, colour: Color32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, colour);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width);
    painter.layout_job(job)
}

/// Under `top`, on a white sheet that's just large enough. Gives where that is.
fn draw_qr(painter: &egui::Painter, top: egui::Pos2, size: usize, cells: &[bool]) -> Rect {
    // Whole pixels per square, with the four-square margin the standard asks for.
    let scale = painter.ctx().pixels_per_point();
    let cell = (256.0 * scale / (size + 8) as f32).floor().max(1.0) / scale;
    let side = cell * (size + 8) as f32;
    let corner = pos2(((top.x - side / 2.0) * scale).round() / scale, (top.y * scale).round() / scale);
    let sheet = Rect::from_min_size(corner, Vec2::splat(side));
    painter.rect_filled(sheet, CornerRadius::same(16), Color32::WHITE);
    for (i, _) in cells.iter().enumerate().filter(|(_, on)| **on) {
        let at = corner + cell * vec2((i % size + 4) as f32, (i / size + 4) as f32);
        painter.rect_filled(Rect::from_min_size(at, Vec2::splat(cell)), 0, Color32::BLACK);
    }
    sheet
}
