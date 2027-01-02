//! The few things only the operating system can do. Outside Windows most of them politely decline.

use serde::{Deserialize, Serialize};
use stash::NAME;
use std::path::PathBuf;

/// The keys that open the popup from anywhere. These few, as most others mean something in one program or another.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Shortcut {
    #[default]
    CtrlAlt2,
    CtrlAltS,
    CtrlAltSpace,
    CtrlShiftSpace,
    AltBacktick,
    Off,
    /// Any others: what's held down, as one of the three below or more, and the key, by its number in Windows.
    Own(u8, u8),
}

pub const ALT: u8 = 1;
pub const CTRL: u8 = 2;
pub const SHIFT: u8 = 4;
const FUNCTION: [&str; 12] = ["F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12"];
const PLAIN: [&str; 36] = [
    "0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "M", "N", "O", "P", "Q", "R", "S", "T", "U", "V", "W", "X", "Y", "Z",
];

impl Shortcut {
    pub const ALL: [Self; 6] = [Self::CtrlAlt2, Self::CtrlAltS, Self::CtrlAltSpace, Self::CtrlShiftSpace, Self::AltBacktick, Self::Off];

    pub fn keys(self) -> Vec<&'static str> {
        match self {
            Self::CtrlAlt2 => vec!["Ctrl", "Alt", "2"],
            Self::CtrlAltS => vec!["Ctrl", "Alt", "S"],
            Self::CtrlAltSpace => vec!["Ctrl", "Alt", "Space"],
            Self::CtrlShiftSpace => vec!["Ctrl", "Shift", "Space"],
            Self::AltBacktick => vec!["Alt", "`"],
            Self::Off => Vec::new(),
            Self::Own(held, key) => {
                let held = [(CTRL, "Ctrl"), (ALT, "Alt"), (SHIFT, "Shift")].into_iter().filter(|(one, _)| held & one != 0).map(|(_, name)| name);
                held.chain(Self::name(key)).collect()
            }
        }
    }

    /// What a key is called, if it's a letter, a number or one of F1 to F12.
    fn name(key: u8) -> Option<&'static str> {
        match key {
            b'0'..=b'9' => Some(PLAIN[usize::from(key - b'0')]),
            b'A'..=b'Z' => Some(PLAIN[usize::from(key - b'A') + 10]),
            0x70..=0x7B => Some(FUNCTION[usize::from(key - 0x70)]),
            _ => None,
        }
    }

    /// The shortcut for these keys, going by the key's name. Every other program loses them, so not for keys that something
    /// else is likely to want, such as Ctrl and C, or Alt and F4.
    pub fn of(held: u8, name: &str) -> Option<Self> {
        let key = (0x30..=0x7B).find(|key| Self::name(*key) == Some(name))?;
        let own = Self::Own(held, key).allowed()?;
        // It may be one of the usual ones.
        Some(Self::ALL.into_iter().find(|usual| usual.keys() == own.keys()).unwrap_or(own))
    }

    /// Itself, unless the file it's from says something that can't be.
    pub fn allowed(self) -> Option<Self> {
        match self {
            Self::Own(held, key) => (held <= ALT | CTRL | SHIFT && held & (ALT | CTRL) != 0 && held.count_ones() >= 2 && Self::name(key).is_some()).then_some(self),
            _ => Some(self),
        }
    }

    /// What AltGr would need as well. Windows takes that for Ctrl and Alt, so where the key writes something with it, that would be gone:
    /// "@" is AltGr and 2 on Swedish and Spanish keyboards, among others.
    #[cfg_attr(not(windows), allow(dead_code))]
    fn with_altgr(self) -> Option<u8> {
        match self {
            Self::CtrlAlt2 => Some(b'2'),
            Self::CtrlAltS => Some(b'S'),
            Self::CtrlAltSpace => Some(b' '),
            Self::Own(held, key) => (held == CTRL | ALT).then_some(key),
            Self::CtrlShiftSpace | Self::AltBacktick | Self::Off => None,
        }
    }

    /// Itself, or one that takes nothing away on the keyboards that are set up here.
    pub fn spares_letters(self) -> Self {
        if writes(self).is_some() { Self::CtrlShiftSpace } else { self }
    }

    /// As a number of its own, to be told apart by.
    #[cfg_attr(any(not(windows), test), allow(dead_code))]
    fn number(self) -> usize {
        match self {
            Self::Own(held, key) => 0x100 + (usize::from(held) << 8) + usize::from(key),
            _ => Self::ALL.iter().position(|s| *s == self).unwrap_or(0),
        }
    }

    #[cfg_attr(any(not(windows), test), allow(dead_code))]
    fn numbered(number: usize) -> Option<Self> {
        match number.checked_sub(0x100) {
            None => Self::ALL.get(number).copied(),
            Some(own) => Self::Own(u8::try_from(own >> 8).ok()?, own as u8).allowed(),
        }
    }
}

/// `STORE_DIR` overrides the folder, for a portable copy or for testing.
pub fn data_folder() -> PathBuf {
    if (cfg!(test) || !crate::integrated()) && let Some(folder) = std::env::var_os("STORE_DIR") {
        return folder.into();
    }
    let home = |name, below: &str| std::env::var_os(name).map(|home| PathBuf::from(home).join(below));
    let base = if cfg!(windows) {
        home("APPDATA", "").or_else(|| home("USERPROFILE", "AppData\\Roaming"))
    } else {
        home("XDG_DATA_HOME", "").or_else(|| home("HOME", ".local/share"))
    };
    base.unwrap_or_else(|| ".".into()).join(NAME)
}

/// A square of red, green, blue and how solid, four bytes a dot, from the top.
#[derive(Clone)]
#[cfg_attr(not(windows), allow(dead_code))]
pub struct Picture {
    pub size: usize,
    pub dots: Vec<u8>,
}

/// Where a window of this size goes to be right under a box, or over it if there's no room there. All of it stays on the screen.
#[cfg_attr(any(not(windows), test), allow(dead_code))]
fn beside(at: crate::fill::Edges, (w, h): (i32, i32), work: crate::fill::Edges, gap: i32) -> (i32, i32) {
    let x = at.0.min(work.2 - w - gap).max(work.0 + gap);
    let y = if at.3 + gap + h <= work.3 || at.1 - gap - h < work.1 { at.3 + gap } else { at.1 - gap - h };
    (x, y.min(work.3 - h).max(work.1))
}

#[cfg(test)]
#[test]
fn it_goes_right_under_the_box() {
    let work = (0, 0, 1920, 1040);
    assert_eq!(beside((700, 300, 1000, 336), (304, 160), work, 8), (700, 344));
    // Near the lower end it goes over it, and at the right it stays in view.
    assert_eq!(beside((700, 900, 1000, 936), (304, 160), work, 8), (700, 732));
    assert_eq!(beside((1800, 300, 1900, 336), (304, 160), work, 8), (1608, 344));
    // On a screen to the left of the main one, and with a box as high as the screen.
    assert_eq!(beside((-1900, 300, -1700, 336), (304, 160), (-1920, 0, 0, 1040), 8), (-1900, 344));
    assert_eq!(beside((700, 10, 1000, 1030), (304, 160), work, 8), (700, 880));
}

/// Copies something that isn't secret, such as a username.
pub fn copy_text(text: &str) -> Result<(), String> {
    if cfg!(test) {
        return Ok(());
    }
    arboard::Clipboard::new().and_then(|mut c| c.set_text(text)).map_err(|e| e.to_string())
}

#[cfg(all(windows, not(test)))]
pub use windows::*;

/// Built for the tests as well, for those that try it with windows of their own. The app in them has `elsewhere`.
#[cfg(windows)]
#[cfg_attr(test, allow(dead_code))]
mod windows {
    use image::GrayImage;
    use std::{
        path::{Path, PathBuf},
        ptr,
        sync::{
            Mutex, OnceLock,
            atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicU64, AtomicUsize, Ordering::Relaxed},
        },
        time::Duration,
    };
    use super::{Picture, Shortcut, data_folder};
    use crate::{
        shade,
        boxes,
        fill::{Edges, Order, Seen, Why},
        taskbar::{self, Screen},
        watch::{Sight, Verdict, Watch},
    };
    use stash::NAME;
    use windows_sys::Win32::{
        Foundation::{CloseHandle, ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, FILETIME, GetLastError, GlobalFree, HWND, LPARAM, LRESULT, LocalFree, POINT, RECT, WAIT_OBJECT_0, WPARAM},
        Graphics::{Dwm::*, Gdi::*},
        Security::Cryptography::*,
        Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW},
        System::{
            DataExchange::*, Diagnostics::Debug::*, ErrorReporting::*, LibraryLoader::*, Memory::*, Ole::CF_UNICODETEXT, Registry::*, RemoteDesktop::*,
            SystemInformation::GetTickCount64, Threading::*, Time::*,
        },
        UI::{Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
    };
    use zeroize::{Zeroize, Zeroizing};

    pub const CAN_SCAN: bool = true;
    pub const CAN_REMEMBER: bool = true;

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain([0]).collect()
    }

    /// What happened outside the window.
    #[derive(Clone, Copy, PartialEq)]
    pub enum Event {
        Opened,
        /// The same, but with the other button, which shows what else there is to do.
        Menu,
        Section(u8, isize),
        Back,
        /// Right after that, if it's the settings that are wanted.
        Settings,
        /// The popup was put away with the icon or the shortcut.
        Closed,
        /// It never had the focus, and someone clicked beside it or another program came to the front.
        Beside,
        /// Another start of the program asked it to stop, to be replaced for example.
        Quit,
        /// Windows was locked, went to sleep, or was handed to someone else.
        Locked,
        /// Now and then, also while the popup is hidden: see `rest`.
        Tick,
        /// It's known what was in front when the shortcut was pressed: see `seen`.
        Seen,
    }

    // Messages to the icon's window.
    const TRAY: u32 = WM_APP + 1;
    const OPEN: u32 = WM_APP + 2;
    const LATER: u32 = WM_APP + 3;
    const GONE: u32 = WM_APP + 4;
    const SHORTCUT: u32 = WM_APP + 5;
    const QUIT: u32 = WM_APP + 6;
    const HAND_OVER: u32 = WM_APP + 7;
    const ICON: u32 = WM_APP + 8;
    // Its timers.
    const TICK: usize = 1;
    const UNCLOAK: usize = 2;
    const WIPE: usize = 3;
    /// The first of a few, one for each of `CHECKS`.
    const EARLY: usize = 10;
    /// How long after starting, or after a new bar says it's there, the icon is put there again.
    const CHECKS: [u32; 4] = [5_000, 15_000, 45_000, 120_000];
    const WATCH: usize = 4;
    const FADE: usize = 5;
    static STILL: AtomicBool = AtomicBool::new(false);
    static FADE_IN: AtomicU64 = AtomicU64::new(0);
    static FADE_OUT: AtomicU64 = AtomicU64::new(0);

    pub fn popup_motion(still: bool) {
        STILL.store(still, Relaxed);
    }

    fn opacity(elapsed: u64, closing: bool) -> u8 {
        let duration = if closing { 96.0 } else { 144.0 };
        let remaining = (1.0 - elapsed as f32 / duration).max(0.0);
        let level = if closing { remaining * remaining } else { 1.0 - remaining.powi(3) };
        (255.0 * level).round() as u8
    }

    #[test]
    fn smooth_popup_fades() {
        assert_eq!((opacity(0, false), opacity(144, false)), (0, 255));
        assert_eq!((opacity(0, true), opacity(96, true)), (255, 0));
        for at in 0..160 {
            assert!(opacity(at, false) <= opacity(at + 1, false));
            assert!(opacity(at, true) >= opacity(at + 1, true));
        }
    }
    /// How often it's looked at whether the popup should go, in milliseconds, while it's open and doesn't have the focus.
    const LOOK: isize = 30;
    /// How long clicks beside it don't count, in milliseconds.
    const PATIENCE: u64 = 0;
    /// Windows draws the popup's shadow, outside of it.
    const ROOM: f32 = 0.0;

    /// Where the popup belongs: the middle of its icon, and the y its nearest edge keeps.
    static FROM_SMOOTH: AtomicBool = AtomicBool::new(false);
    static ANCHOR: Mutex<Option<(i32, i32)>> = Mutex::new(None);
    static HIDDEN_AT: AtomicU64 = AtomicU64::new(0);
    /// Whether the shortcut looks at what's in front first.
    static EYES: Mutex<Option<boxes::Looker>> = Mutex::new(None);
    /// Goes up every time it opens, so what was seen for an earlier time is dropped.
    static LOOKS: AtomicU32 = AtomicU32::new(0);
    /// The popup isn't shown before this, unless it's known sooner what's in front. It may belong somewhere else.
    static SEEKING: Mutex<Option<u64>> = Mutex::new(None);
    static FOUND: Mutex<Option<Seen>> = Mutex::new(None);
    /// The box it goes under, instead of by its icon.
    static BESIDE: Mutex<Option<Edges>> = Mutex::new(None);
    /// How long that takes at most, in milliseconds.
    const SEEK: u64 = 250;
    /// The settings are open: an ordinary window rather than the popup.
    // Geometry only. Keep the vault an independent capture-protected tool window.
    static SLOT: AtomicIsize = AtomicIsize::new(0);

    pub fn smooth_settings() -> bool {
        unsafe {
            let host = FindWindowW(wide("SmoothShellHost").as_ptr(), std::ptr::null());
            if host.is_null() { return false; }
            let message = RegisterWindowMessageW(wide("SmoothShellCall").as_ptr());
            let mut pid = 0;
            GetWindowThreadProcessId(host, &mut pid);
            if pid == 0 || (crate::integrated() && pid != std::process::id()) || message == 0 { return false; }
            AllowSetForegroundWindow(pid);
            PostMessageW(host, message, 19, 0) != 0
        }
    }

    type Bounds = (i32,i32,i32,i32);
    static CONTENT: Mutex<Option<(isize, Bounds)>> = Mutex::new(None);

    pub fn set_slot(host: isize, area: Option<Bounds>) {
        let mut current = CONTENT.lock().unwrap();
        if let Some(bounds) = area {
            *current = Some((host, bounds));
        } else if current.is_some_and(|(id,_)| id == host) {
            *current = None;
        }
    }

    pub fn navigate_back() -> bool {
        if let Some(shell) = SHELL.get() && docked() {
            (shell.tell)(Event::Back);
            return true;
        }
        false
    }

    // Keep both the transparent picture and the input layer below the vault.
    // Smooth raises them repeatedly, including while a settings page is open.
    pub fn surface() -> Option<isize> {
        SHELL.get().filter(|shell| shell.window.visible()).map(|shell| shell.window.0)
    }

    pub fn request_slot() -> bool {
        if docked() || !crate::integrated() { return true; }
        if !smooth_settings() { return false; }
        for _ in 0..80 {
            if let Some((id,_)) = *CONTENT.lock().unwrap() {
                dock(id);
                return true;
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        false
    }

    pub fn smooth_host() -> isize {
        if let Some(&(_, _, host)) = crate::INITIAL.get() { return host; }
        std::env::args().nth(3).and_then(|v| v.parse().ok()).unwrap_or_default()
    }

    pub fn dock(host: isize) {
        SLOT.store(host, Relaxed);
    }

    pub fn docked() -> bool { SLOT.load(Relaxed) != 0 }

    fn slot() -> Option<Bounds> {
        let (id, (x,y,w,h)) = (*CONTENT.lock().unwrap())?;
        (id == SLOT.load(Relaxed) && w >= 200 && h >= 160 && w <= 16384 && h <= 16384).then_some((x,y,w,h))
    }

    static SPREAD: AtomicBool = AtomicBool::new(false);
    /// The settings have been put in the middle, and may be dragged from there.
    static CENTRED: AtomicBool = AtomicBool::new(false);
    /// Open, and not known to have had the focus yet.
    static WATCHED: Mutex<Option<Watch>> = Mutex::new(None);
    /// Started along with Windows.
    static QUIET: AtomicBool = AtomicBool::new(false);
    static TRAY_WINDOW: AtomicIsize = AtomicIsize::new(0);
    // What the icon's window has managed to get from Windows so far.
    static HAS_ICON: AtomicBool = AtomicBool::new(false);
    /// Whether the menu was what opened last.
    static MENU: AtomicBool = AtomicBool::new(false);
    static RIGHT_SETTINGS: AtomicBool = AtomicBool::new(false);
    static HAS_SHORTCUT: AtomicBool = AtomicBool::new(false);
    /// Which shortcut it should have, by its place among `Shortcut::ALL`.
    static SHORTCUT_WANTED: AtomicUsize = AtomicUsize::new(0);
    /// There's a new version, so the icon has a dot.
    static DOT: AtomicBool = AtomicBool::new(false);
    /// What says that this is the only copy, for as long as it's open.
    static ONLY: AtomicIsize = AtomicIsize::new(0);
    /// A new version is taking over.
    static ASIDE: AtomicBool = AtomicBool::new(false);
    static HEARS_LOCK: AtomicBool = AtomicBool::new(false);
    /// When the app next wants a tick. Until then it's left asleep.
    static NEXT_TICK: AtomicU64 = AtomicU64::new(0);

    struct Shell {
        window: Window,
        tell: Box<dyn Fn(Event) + Send + Sync>,
        taskbar_created: u32,
    }
    static SHELL: OnceLock<Shell> = OnceLock::new();

    fn tray_window() -> HWND {
        TRAY_WINDOW.load(Relaxed) as HWND
    }

    fn tray_class() -> Vec<u16> {
        wide(&format!("{NAME}Tray"))
    }

    /// Starts one of the timers, or starts it over. Only the thread that owns the icon's window may, so it's asked to.
    fn later(timer: usize, milliseconds: isize) -> bool {
        !tray_window().is_null() && unsafe { PostMessageW(tray_window(), LATER, timer, milliseconds) } != 0
    }

    // ------------------------------------------------------------ being careful

    /// Before anything else: nothing gets loaded from next to the program or by old-style hooks, and a crash leaves
    /// no picture of the memory behind.
    pub fn harden() {
        unsafe {
            SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32 | LOAD_LIBRARY_SEARCH_USER_DIRS);
            // Nothing from the network or from low-trust folders, and System32 first; no hook or AppInit libraries.
            // Graphics drivers don't mind these. They would mind stricter ones, such as no generated code.
            for (policy, flags) in [(ProcessImageLoadPolicy, 0b111u32), (ProcessExtensionPointDisablePolicy, 1)] {
                SetProcessMitigationPolicy(policy, (&raw const flags).cast(), 4);
            }
            WerSetFlags(WER_FAULT_REPORTING_FLAG_NOHEAP);
            SetUnhandledExceptionFilter(Some(crashed));
        }
        let usual = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            wipe_after_crash();
            usual(info);
        }));
    }

    /// Ends the program there and then, so there's no crash report either.
    unsafe extern "system" fn crashed(_: *const EXCEPTION_POINTERS) -> i32 {
        wipe_after_crash();
        1 // EXCEPTION_EXECUTE_HANDLER
    }

    /// For when there's no window to say it in.
    pub fn alert(text: &str) {
        unsafe { MessageBoxW(ptr::null_mut(), wide(text).as_ptr(), wide(NAME).as_ptr(), MB_ICONERROR | MB_SETFOREGROUND) };
    }

    // ------------------------------------------------------------ clipboard

    /// The secret on the clipboard, and when it has to go. Locked for as long as either is being changed.
    static COPIED: Mutex<Option<(Zeroizing<Vec<u16>>, u64)>> = Mutex::new(None);
    /// Windows counts every change of the clipboard; this is the count after ours.
    static COPY_NUMBER: AtomicU32 = AtomicU32::new(0);

    /// Opened by a window of its own, for as long as it's open, so that nothing else has it meanwhile.
    struct OpenClip(HWND);

    impl OpenClip {
        /// Another program may be using it for a moment.
        fn new() -> Option<Self> {
            let window = unsafe { CreateWindowExW(0, wide("STATIC").as_ptr(), ptr::null(), 0, 0, 0, 0, 0, HWND_MESSAGE, ptr::null_mut(), ptr::null_mut(), ptr::null()) };
            let open = (0..10).any(|attempt| {
                if attempt > 0 {
                    std::thread::sleep(Duration::from_millis(10));
                }
                unsafe { OpenClipboard(window) != 0 }
            });
            if !open {
                unsafe { DestroyWindow(window) };
            }
            open.then_some(Self(window))
        }

        fn put(&self, format: u32, data: &[u8]) -> bool {
            unsafe {
                let memory = GlobalAlloc(GMEM_MOVEABLE, data.len());
                let spot = GlobalLock(memory);
                if spot.is_null() {
                    return false;
                }
                ptr::copy_nonoverlapping(data.as_ptr(), spot.cast(), data.len());
                GlobalUnlock(memory);
                let taken = format != 0 && !SetClipboardData(format, memory).is_null();
                if !taken {
                    // It may hold a password.
                    let spot = GlobalLock(memory);
                    if !spot.is_null() {
                        std::slice::from_raw_parts_mut(spot.cast::<u8>(), data.len()).zeroize();
                        GlobalUnlock(memory);
                    }
                    GlobalFree(memory);
                }
                taken
            }
        }

        /// Compared where it is, so no copies are left lying around.
        fn holds(&self, text: &[u16]) -> bool {
            unsafe {
                let memory = GetClipboardData(CF_UNICODETEXT.into());
                let spot = GlobalLock(memory).cast::<u16>();
                if spot.is_null() {
                    return false;
                }
                let same = GlobalSize(memory) >= size_of_val(text) && std::slice::from_raw_parts(spot, text.len()) == text;
                GlobalUnlock(memory);
                same
            }
        }
    }

    impl Drop for OpenClip {
        fn drop(&mut self) {
            unsafe {
                CloseClipboard();
                DestroyWindow(self.0);
            }
        }
    }

    /// Copies a password or code and wipes it again after a while, unless something else was copied since.
    /// It is kept out of clipboard history, cloud sync and programs that watch the clipboard.
    pub fn copy_secret(secret: &str, seconds: u64) -> Result<(), String> {
        // Given its room up front: growing would leave pieces behind.
        let mut text = Zeroizing::new(Vec::with_capacity(secret.len() + 1));
        text.extend(secret.encode_utf16().chain([0]));
        let mut copied = COPIED.lock().unwrap();
        let clip = OpenClip::new().ok_or("another program is using the clipboard.")?;
        unsafe { EmptyClipboard() };
        // The requests to keep it private go first. Without them the secret doesn't go on at all.
        let private = ["ExcludeClipboardContentFromMonitorProcessing", "CanIncludeInClipboardHistory", "CanUploadToCloudClipboard", "Clipboard Viewer Ignore"]
            .iter()
            .all(|name| clip.put(unsafe { RegisterClipboardFormatW(wide(name).as_ptr()) }, &0u32.to_ne_bytes()));
        let bytes = unsafe { std::slice::from_raw_parts(text.as_ptr().cast(), size_of_val(&text[..])) };
        if !private || !clip.put(CF_UNICODETEXT.into(), bytes) {
            unsafe { EmptyClipboard() };
            return Err("Windows didn't take it.".into());
        }
        drop(clip);
        COPY_NUMBER.store(unsafe { GetClipboardSequenceNumber() }, Relaxed);
        *copied = Some((text, unsafe { GetTickCount64() } + seconds * 1000));
        if !later(WIPE, 500) {
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(seconds));
                forget_copied();
            });
        }
        Ok(())
    }

    /// Whether one of ours is still on the clipboard.
    pub fn holds_secret() -> bool {
        COPIED.lock().unwrap().is_some()
    }

    /// Clears the clipboard if the last secret is still on it. False if another program kept it busy.
    pub fn forget_copied() -> bool {
        // Whoever has the clipboard may hand its text over only when asked. Windows tells this thread of sleep while it waits for that.
        if CLEARING.replace(true) {
            return false;
        }
        let gone = clear_copied();
        CLEARING.set(false);
        gone
    }

    thread_local! {
        static CLEARING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }

    fn clear_copied() -> bool {
        let mut copied = COPIED.lock().unwrap();
        let Some((text, due)) = &mut *copied else { return true };
        // Whatever the time was, it's over: if it can't go right now, the timer goes on trying.
        *due = 0;
        let Some(clip) = OpenClip::new() else { return false };
        if clip.holds(text) && unsafe { EmptyClipboard() } == 0 {
            return false;
        }
        *copied = None;
        COPY_NUMBER.store(0, Relaxed);
        true
    }

    /// The same before the program ends, when nothing comes round to try again: whoever keeps it busy gets up to three seconds.
    pub fn forget_at_last() {
        for _ in 0..20 {
            if forget_copied() {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Takes no locks and no memory, as either may be what went wrong.
    fn wipe_after_crash() {
        unsafe {
            let number = COPY_NUMBER.swap(0, Relaxed);
            if number != 0 && number == GetClipboardSequenceNumber() && OpenClipboard(ptr::null_mut()) != 0 {
                EmptyClipboard();
                CloseClipboard();
            }
        }
    }

    // ------------------------------------------------------------ the window

    /// The monitor the popup is on, or goes to. If nothing is known, the main one: that's where the bar is.
    fn here() -> Screen {
        let (x, y) = anchor().unwrap_or((0, 0));
        Screen::at(x, y, ROOM)
    }

    /// How high the popup can be there without covering the bar.
    fn popup_aim(screen: &Screen) -> taskbar::Aim {
        let point = anchor();
        if FROM_SMOOTH.load(Relaxed) && let Some((x,y)) = point {
            return screen.smooth_aim(x,y);
        }
        screen.aim(None, point)
    }

    pub fn free() -> Option<i32> {
        let screen = here();
        Some(screen.free(&popup_aim(&screen))).filter(|free| *free > 0)
    }

    /// The popup is on its way: since when, and since when it has the size of what's on it now. The app gives it that as soon as it draws,
    /// which can take longer than usual on a busy PC. Seen before that, its lower end would be cut off.
    #[derive(Clone, Copy)]
    struct Coming { asked: u64, sized: Option<(u64, (i32, i32))> }

    static COMING: Mutex<Option<Coming>> = Mutex::new(None);

    impl Coming {
        /// Not yet to be seen. The picture comes a moment after the size, and an app that never says a size isn't waited for any longer.
        fn waits(self, now: u64) -> bool {
            match self.sized {
                Some((at, _)) => now.saturating_sub(at) < 20,
                None => now.saturating_sub(self.asked) < 1500,
            }
        }
    }

    /// The popup. The handle may cross threads.
    #[derive(Clone, Copy)]
    pub struct Window(isize);

    impl raw_window_handle::HasWindowHandle for Window {
        fn window_handle(&self) -> Result<raw_window_handle::WindowHandle<'_>, raw_window_handle::HandleError> {
            use raw_window_handle::*;
            let handle = Win32WindowHandle::new(std::num::NonZeroIsize::new(self.0).ok_or(HandleError::Unavailable)?);
            // It lives as long as the program.
            Ok(unsafe { WindowHandle::borrow_raw(handle.into()) })
        }
    }

    impl raw_window_handle::HasDisplayHandle for Window {
        fn display_handle(&self) -> Result<raw_window_handle::DisplayHandle<'_>, raw_window_handle::HandleError> {
            Ok(raw_window_handle::DisplayHandle::windows())
        }
    }

    /// What Windows sends itself to draw the old title bar and frame. They have no names of their own.
    const DRAW_CAPTION: u32 = 0xAE;
    const DRAW_FRAME: u32 = 0xAF;

    /// Hears everything that's sent to the window before the app does.
    unsafe extern "system" fn before_the_app(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
        // A bar can close the settings while they're minimised. The app isn't drawn then, so it couldn't say that only its window goes,
        // and all of it would stop.
        if message == WM_CLOSE {
            Window(hwnd as isize).unminimise();
        }
        // Without this, Windows 10 paints its old frame over the round window.
        let l = match message {
            // All of the window is the app's own, or a white line stays along the top.
            WM_NCCALCSIZE if w != 0 && shade::cuts() => return 0,
            WM_NCPAINT | DRAW_CAPTION | DRAW_FRAME if shade::cuts() => return 0,
            // Minus one: take note, but draw nothing.
            WM_NCACTIVATE if shade::cuts() => -1,
            _ => l,
        };
        let answer = unsafe { DefSubclassProc(hwnd, message, w, l) };
        if message == WM_WINDOWPOSCHANGED {
            shade::follow(hwnd);
        }
        answer
    }

    impl Window {
        pub fn of(cc: &eframe::CreationContext<'_>) -> Self {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            let window = match cc.window_handle().map(|h| h.as_raw()) {
                Ok(RawWindowHandle::Win32(h)) => Self(h.hwnd.get()),
                _ => Self(crate::run::window()),
            };
            unsafe { SetWindowSubclass(window.hwnd(), Some(before_the_app), 1, 0) };
            shade::round(window.hwnd(), true);
            window
        }

        fn hwnd(self) -> HWND {
            self.0 as HWND
        }

        /// Open and on a screen. Before it's first used it is "visible" as well, but far off to the side.
        pub fn visible(self) -> bool {
            unsafe { IsWindowVisible(self.hwnd()) != 0 && !MonitorFromWindow(self.hwnd(), MONITOR_DEFAULTTONULL).is_null() }
        }

        pub fn hide(self) {
            dock(0);
            self.conceal();
        }

        pub fn conceal(self) {
            self.stop_fade();
            *COMING.lock().unwrap() = None;
            if self.visible() {
                HIDDEN_AT.store(unsafe { GetTickCount64() }, Relaxed);
            }
            unsafe { ShowWindow(self.hwnd(), SW_HIDE) };
        }

        fn alpha(self, level: u8) -> bool {
            unsafe {
                let style = GetWindowLongPtrW(self.hwnd(), GWL_EXSTYLE);
                if style & WS_EX_LAYERED as isize == 0 {
                    if level == 255 { return true; }
                    SetWindowLongPtrW(self.hwnd(), GWL_EXSTYLE, style | WS_EX_LAYERED as isize);
                }
                SetLayeredWindowAttributes(self.hwnd(), 0, level, LWA_ALPHA) != 0
            }
        }

        fn stop_fade(self) {
            FADE_IN.store(0, Relaxed);
            FADE_OUT.store(0, Relaxed);
            if crate::integrated() { self.alpha(255); }
        }

        fn animates(self) -> bool {
            crate::integrated() && !SPREAD.load(Relaxed) && !docked() && !STILL.load(Relaxed) && self.visible()
        }

        pub fn dismiss(self) {
            if self.animates() && !wants_calm() && COMING.lock().unwrap().is_none() {
                let now = unsafe { GetTickCount64() };
                HIDDEN_AT.store(now, Relaxed);
                if FADE_OUT.compare_exchange(0, now, Relaxed, Relaxed).is_err() || later(FADE, 10) {
                    return;
                }
            }
            self.hide();
        }

        fn fade(self, tray: HWND) {
            let now = unsafe { GetTickCount64() };
            let start = FADE_OUT.load(Relaxed);
            let closing = start != 0;
            let opened = FADE_IN.load(Relaxed);
            let until = if closing { start } else { now };
            let level = if opened == 0 { 255 } else { opacity(until.saturating_sub(opened), false).max(1) };
            let level = if closing { (u16::from(level) * u16::from(opacity(now.saturating_sub(start), true)) / 255) as u8 } else { level };
            if self.animates() && level != 0 && (closing || level < 255) && self.alpha(level) {
                return;
            }
            unsafe { KillTimer(tray, FADE) };
            if closing && FADE_OUT.compare_exchange(start, 0, Relaxed, Relaxed).is_ok() {
                self.hide_itself();
            } else if !closing {
                FADE_IN.store(0, Relaxed);
                self.alpha(255);
            }
        }

        /// Hidden by its own thread. Windows only gives the focus back to the program before it when that thread does it,
        /// and clicks on the icon and the keys come in on another.
        fn hide_itself(self) {
            if self.visible() {
                HIDDEN_AT.store(unsafe { GetTickCount64() }, Relaxed);
            }
            unsafe { ShowWindowAsync(self.hwnd(), SW_HIDE) };
        }

        /// Started with Windows: it has to draw once, off to the side, before it can be put away.
        pub fn hide_once_drawn(self) {
            std::thread::spawn(move || {
                // A PC that's still starting up can take its time over the first picture.
                for _ in 0..600 {
                    std::thread::sleep(Duration::from_millis(100));
                    if unsafe { IsWindowVisible(self.hwnd()) } != 0 {
                        break;
                    }
                }
                // Someone may be opening it just now: it's shown a moment before it's put against the bar.
                if !self.visible() && WATCHED.lock().unwrap().is_none() {
                    self.hide();
                }
            });
        }

        /// Keeps it out of screenshots, recordings and screen sharing. False if Windows wouldn't.
        pub fn hide_from_capture(self, on: bool) -> bool {
            // Before the Windows of 2020 it can only be made black there.
            let ways = if on { &[WDA_EXCLUDEFROMCAPTURE, WDA_MONITOR][..] } else { &[WDA_NONE] };
            let done = ways.iter().any(|way| unsafe { SetWindowDisplayAffinity(self.hwnd(), *way) != 0 });
            shade::follow(self.hwnd());
            done
        }

        /// Puts a file window in front of this one, which waits for the answer.
        pub fn over(self, dialog: rfd::FileDialog) -> rfd::FileDialog {
            dialog.set_parent(&self)
        }

        /// The file window that's waiting for an answer.
        fn dialog(self) -> Option<HWND> {
            unsafe { (self.0 != 0 && IsWindowEnabled(self.hwnd()) == 0).then(|| GetLastActivePopup(self.hwnd())) }
        }

        /// Asks that one to go, as Escape would.
        pub fn close_dialog(self) {
            // For a moment there may be none yet.
            if let Some(dialog) = self.dialog().filter(|dialog| *dialog != self.hwnd()) {
                unsafe { PostMessageW(dialog, WM_CLOSE, 0, 0) };
            }
        }

        /// While cloaked the window draws but isn't seen, so an old picture never flashes up.
        fn cloak(self, on: bool) {
            let on = i32::from(on);
            unsafe { DwmSetWindowAttribute(self.hwnd(), DWMWA_CLOAK as u32, (&raw const on).cast(), 4) };
        }

        fn uncloak_in(self, milliseconds: isize) {
            if !later(UNCLOAK, milliseconds) {
                self.cloak(false);
            }
        }

        /// Ordinary windows are in the taskbar and Alt+Tab; tool windows, like the popup, stay out of both.
        fn ordinary(self, on: bool) {
            unsafe {
                // Windows 10 would draw its old frame and close button over a window that's round by our own doing.
                let now = GetWindowLongPtrW(self.hwnd(), GWL_STYLE);
                let wanted = (now | WS_POPUP as isize) & !((WS_CAPTION | WS_THICKFRAME | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX) as isize);
                if shade::cuts() && wanted != now {
                    SetWindowLongPtrW(self.hwnd(), GWL_STYLE, wanted);
                    SetWindowPos(self.hwnd(), ptr::null_mut(), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
                }
                let now = GetWindowLongPtrW(self.hwnd(), GWL_EXSTYLE);
                let (add, drop) = if on { (WS_EX_APPWINDOW, WS_EX_TOOLWINDOW) } else { (WS_EX_TOOLWINDOW, WS_EX_APPWINDOW) };
                let wanted = (now | add as isize) & !(drop as isize);
                if wanted != now {
                    SetWindowLongPtrW(self.hwnd(), GWL_EXSTYLE, wanted);
                }
            }
        }

        /// Asked for the way the taskbar does it, so that winit hears of it too.
        fn unminimise(self) {
            unsafe {
                if IsIconic(self.hwnd()) != 0 {
                    SendMessageW(self.hwnd(), WM_SYSCOMMAND, SC_RESTORE as usize, 0);
                }
            }
        }

        /// To the front, with the focus. Windows may refuse that to a program that wasn't itself clicked just now;
        /// an empty mouse event counts as being used, and moves nothing.
        fn front(self) {
            unsafe {
                if SetForegroundWindow(self.hwnd()) == 0 {
                    let nothing: INPUT = std::mem::zeroed();
                    SendInput(1, &nothing, size_of::<INPUT>() as i32);
                    SetForegroundWindow(self.hwnd());
                }
            }
        }

        pub fn follow_slot(self) -> Option<(i32,i32)> {
            let (x,y,w,h) = slot()?;
            unsafe {
                let mut now: RECT = std::mem::zeroed();
                GetWindowRect(self.hwnd(), &mut now);
                if (now.left,now.top,now.right-now.left,now.bottom-now.top) != (x,y,w,h) {
                    SetWindowPos(self.hwnd(), HWND_TOPMOST, x,y,w,h, SWP_NOACTIVATE);
                }
            }
            Some((w,h))
        }

        /// Turns the popup into an ordinary window in the middle of the screen, for the settings.
        pub fn spread(self) {
            self.stop_fade();
            unsafe {
                if crate::integrated() && slot().is_none() {
                    self.hide();
                    return;
                }
                SPREAD.store(true, Relaxed);
                *COMING.lock().unwrap() = None;
                CENTRED.store(false, Relaxed);
                if docked() {
                    self.ordinary(false);
                    self.cloak(true);
                    if self.follow_slot().is_none() { self.hide(); return; }
                    ShowWindow(self.hwnd(), SW_SHOW);
                    self.front();
                    self.uncloak_in(50);
                    return;
                }
                self.cloak(true);
                ShowWindow(self.hwnd(), SW_HIDE);
                self.ordinary(true);
                SetWindowPos(self.hwnd(), HWND_NOTOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED);
                ShowWindow(self.hwnd(), SW_SHOW);
                self.front();
                self.uncloak_in(120);
            }
        }

        /// Gives the settings their size, at first in the middle of the screen the popup is on. After that they stay
        /// where they were dragged, also when that is a screen with another scale.
        pub fn centre(self, size: (i32, i32)) {
            unsafe {
                let moved = CENTRED.swap(true, Relaxed);
                let work = Screen::of(MonitorFromWindow(self.hwnd(), MONITOR_DEFAULTTONEAREST), ROOM).work;
                let (w, h) = (size.0.min(work.right - work.left), size.1.min(work.bottom - work.top));
                let (x, y) = ((work.left + work.right - w) / 2, (work.top + work.bottom - h) / 2);
                SetWindowPos(self.hwnd(), ptr::null_mut(), x, y, w, h, SWP_NOACTIVATE | SWP_NOZORDER | if moved { SWP_NOMOVE } else { 0 });
            }
        }

        pub fn show(self) {
            unsafe {
                if SPREAD.load(Relaxed) {
                    self.unminimise();
                    ShowWindow(self.hwnd(), SW_SHOW);
                    self.front();
                    return;
                }
                self.cloak(true);
                self.stop_fade();
                self.unminimise();
                self.ordinary(false);
                // Before it's shown: the app's thread may draw right away, and if that was all there was to draw, it says the size only once.
                *COMING.lock().unwrap() = Some(Coming { asked: GetTickCount64(), sized: None });
                ShowWindow(self.hwnd(), SW_SHOW);
                self.front();
                self.place(None);
                self.uncloak_in(if crate::integrated() { 15 } else { 90 });
            }
        }

        /// Sizes the popup and keeps it against its icon. `None` keeps the current size.
        pub fn place(self, size: Option<(i32, i32)>) {
            unsafe {
                // Winit has its own idea of what kind of window this is, and gets its way when it first shows it.
                self.ordinary(false);
                let mut now: RECT = std::mem::zeroed();
                GetWindowRect(self.hwnd(), &mut now);
                let (w, h) = size.unwrap_or((now.right - now.left, now.bottom - now.top));
                let (x,y) = if let Some((x,y,width,height)) = slot() {
                    (x + (width-w)/2, y + (height-h)/2)
                } else { match *BESIDE.lock().unwrap() {
                    Some(at) => under(at, (w, h)),
                    None => {
                        let screen = here();
                        screen.put(&popup_aim(&screen), (w, h))
                    }
                }};
                if size.is_none() || (now.left, now.top, now.right - now.left, now.bottom - now.top) != (x, y, w, h) {
                    SetWindowPos(self.hwnd(), HWND_TOPMOST, x, y, w, h, SWP_NOACTIVATE);
                }
                if size.is_some()
                    && let Some(coming) = COMING.lock().unwrap().as_mut()
                {
                    let since = coming.sized.map_or_else(|| GetTickCount64(), |(since, _)| since);
                    coming.sized = Some((since, (w, h)));
                }
            }
        }

        /// Whether the popup can be seen from now on. If its old size came back in between, as both threads place it, it gets its own again.
        fn is_sized(self) -> bool {
            if SEEKING.lock().unwrap().is_some_and(|until| unsafe { GetTickCount64() } < until) {
                return false;
            }
            let Some(coming) = *COMING.lock().unwrap() else { return true };
            if coming.waits(unsafe { GetTickCount64() }) {
                return false;
            }
            *COMING.lock().unwrap() = None;
            if let Some((_, size)) = coming.sized
                && !SPREAD.load(Relaxed)
            {
                self.place(Some(size));
            }
            true
        }
    }

    /// Under a box, or over it if there's no room there.
    fn under(at: Edges, (w, h): (i32, i32)) -> (i32, i32) {
        let edges = RECT { left: at.0, top: at.1, right: at.2, bottom: at.3 };
        let screen = Screen::of(unsafe { MonitorFromRect(&edges, MONITOR_DEFAULTTONEAREST) }, ROOM);
        super::beside(at, (w, h), (screen.work.left, screen.work.top, screen.work.right, screen.work.bottom), screen.gap)
    }

    // ------------------------------------------------------------ filling in

    pub fn set_fills(on: bool) {
        let mut eyes = EYES.lock().unwrap();
        if on != eyes.is_some() {
            *eyes = on.then(boxes::Looker::new);
        }
    }

    /// Looks at what's in front, before the popup is.
    fn seek(shell: &'static Shell) {
        let front = unsafe { GetForegroundWindow() };
        let eyes = EYES.lock().unwrap();
        let Some(eyes) = eyes.as_ref().filter(|_| !front.is_null() && front != shell.window.hwnd()) else { return };
        let number = LOOKS.load(Relaxed);
        *SEEKING.lock().unwrap() = Some(unsafe { GetTickCount64() } + SEEK);
        let stale = move || LOOKS.load(Relaxed) != number;
        eyes.look(front as isize, stale, move |seen| {
            if LOOKS.load(Relaxed) == number {
                *FOUND.lock().unwrap() = seen;
                (shell.tell)(Event::Seen);
            }
        });
    }

    /// What was in front, once.
    pub fn seen() -> Option<Seen> {
        FOUND.lock().unwrap().take()
    }

    /// The popup may be shown now: under this box, or where it always is.
    pub fn settle_at(at: Option<Edges>) {
        let was = std::mem::replace(&mut *BESIDE.lock().unwrap(), at);
        *SEEKING.lock().unwrap() = None;
        let Some(shell) = SHELL.get().filter(|_| at != was) else { return };
        // It took too long and is in view already. It goes out of it until it's in its new place.
        shell.window.cloak(true);
        *COMING.lock().unwrap() = Some(Coming { asked: unsafe { GetTickCount64() }, sized: None });
        shell.window.uncloak_in(15);
    }

    /// Fills it in while everything else goes on, and then says how that went.
    pub fn fill(order: Order, done: impl FnOnce(Result<(), Why>) + Send + 'static) {
        std::thread::spawn(move || done(boxes::fill(&order)));
    }

    /// Whether the popup or the settings can be seen.
    pub fn is_open() -> bool {
        SHELL.get().is_some_and(|shell| shell.window.visible())
    }

    pub fn anchor() -> Option<(i32, i32)> {
        *ANCHOR.lock().unwrap()
    }

    pub fn set_anchor(at: Option<(i32, i32)>) {
        *ANCHOR.lock().unwrap() = at;
    }

    // ------------------------------------------------------------ the icon

    /// The icon was clicked: open above it (or below, for a bar along the top).
    fn clicked(shell: &'static Shell, menu: bool) {
        let window = shell.window;
        unsafe {
            // The click already took the focus, which closed the popup: that was the whole point of it.
            let just_closed = GetTickCount64().saturating_sub(HIDDEN_AT.load(Relaxed)) < 300;
            if window.dialog().is_none() && ((window.visible() && !SPREAD.load(Relaxed)) || just_closed) && MENU.load(Relaxed) == menu {
                window.hide_itself();
                (shell.tell)(Event::Closed);
                return;
            }
        }
        beside_pointer();
        open(shell, menu, false);
    }

    /// The menu makes way for the popup itself: the next click on the icon puts it away, as with any other.
    pub fn left_menu() {
        MENU.store(false, Relaxed);
    }

    /// The popup goes above the pointer, or below it for a bar along the top.
    pub fn smooth_section() -> u8 {
        if let Some(&(_, section, _)) = crate::INITIAL.get() { return section; }
        std::env::args().nth(2).and_then(|v| v.parse().ok()).filter(|v| (1..=9).contains(v)).unwrap_or(0)
    }

    pub fn smooth_click() -> Option<(i32, i32)> {
        if let Some(&(point, _, _)) = crate::INITIAL.get() { return Some(point); }
        let arg = std::env::args().nth(1)?;
        let (x, y) = arg.strip_prefix("--smooth=")?.split_once(',')?;
        Some((x.parse().ok()?, y.parse().ok()?))
    }

    pub fn smooth_anchor(x: i32, y: i32) {
        set_anchor(Some((x,y)));
        FROM_SMOOTH.store(true, Relaxed);
    }

    fn beside_pointer() {
        FROM_SMOOTH.store(false, Relaxed);
        unsafe {
            let mut at = POINT { x: 0, y: 0 };
            if GetCursorPos(&mut at) != 0 {
                let (x, y) = taskbar::middle(tray_window(), 1, (at.x, at.y));
                set_anchor(Some(Screen::at(x, y, ROOM).icon_at(x, y)));
            }
        }
    }

    /// Whether a right click on the icon goes straight to the settings.
    pub fn right_click_settings(on: bool) {
        RIGHT_SETTINGS.store(on, Relaxed);
    }

    /// `seeks` if it may have been opened to fill something in.
    fn open(shell: &'static Shell, menu: bool, seeks: bool) {
        let window = shell.window;
        if let Some(dialog) = window.dialog() {
            unsafe { SetForegroundWindow(dialog) };
            return;
        }
        dock(0);
        if SPREAD.swap(false, Relaxed) {
            window.cloak(true);
            window.unminimise();
            unsafe { ShowWindow(window.hwnd(), SW_HIDE) };
        }
        LOOKS.fetch_add(1, Relaxed);
        (*BESIDE.lock().unwrap(), *SEEKING.lock().unwrap(), *FOUND.lock().unwrap()) = (None, None, None);
        if seeks {
            seek(shell);
        }
        watch();
        MENU.store(menu, Relaxed);
        // First of all it has to be in front: what's typed until then goes to the program before it. So the app waits, and hears of it
        // before anything that was typed.
        crate::run::soon();
        crate::run::hold(true);
        window.show();
        (shell.tell)(if menu { Event::Menu } else { Event::Opened });
        crate::run::hold(false);
        (shell.tell)(Event::Tick);
    }

    fn locked(shell: &Shell) {
        (shell.tell)(Event::Locked);
        shell.window.close_dialog();
        forget_copied();
        shell.window.hide();
        // Once more now that it's out of sight, for `say_free`.
        (shell.tell)(Event::Tick);
    }

    // Ask only a previous Smooth-managed image to exit. Its normal Quit
    // handler refuses when doing so would lose unsaved work.
    pub fn older_smooth_copy(root: &Path) -> bool {
        if !root.ends_with("Tools/Stash") { return false; }
        unsafe {
            let other = FindWindowW(tray_class().as_ptr(), ptr::null());
            if other.is_null() { return false; }
            let mut pid = 0;
            GetWindowThreadProcessId(other, &mut pid);
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if process.is_null() { return false; }
            let mut buf = vec![0u16; 32768];
            let mut size = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(process, 0, buf.as_mut_ptr(), &mut size);
            CloseHandle(process);
            if ok == 0 { return false; }
            let old = PathBuf::from(String::from_utf16_lossy(&buf[..size as usize]));
            old.file_name().is_some_and(|s| s == "Stash.exe")
                && old.parent().and_then(Path::parent) == Some(root)
                && old.parent().and_then(Path::file_name).and_then(|s| s.to_str())
                    .is_some_and(|s| s.len() == 64 && s.bytes().all(|v| v.is_ascii_hexdigit()))
        }
    }

    pub fn show_integrated((x,y): (i32,i32), section: u8, host: isize) -> Result<(),String> {
        for _ in 0..100 {
            let hwnd = tray_window();
            if !hwnd.is_null() {
                if section != 0 {
                    let shell = SHELL.get().ok_or("Vault unavailable")?;
                    (shell.tell)(Event::Section(section, host));
                    return Ok(());
                }
                let place = (((x as u32 as u64) << 32) | y as u32 as u64) as isize;
                if unsafe { PostMessageW(hwnd, OPEN, 1, place) } != 0 {
                    return Ok(());
                }
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        Err("Vault renderer unavailable".into())
    }

    /// False if the app is already running, in which case its popup has been opened, unless this was a quiet start.
    pub fn first_instance(quietly: bool) -> bool {
        QUIET.store(quietly, Relaxed);
        unsafe {
            // The other copy may only just have been started and have no window yet, or be stopping and have none any more.
            for _ in 0..50 {
                // Held for the life of the process, if it's ours, or until a new version takes over.
                let ours = CreateMutexW(ptr::null(), 0, wide(&format!("Local\\{NAME}.single-instance")).as_ptr());
                let why = GetLastError();
                // Refused: it exists, and belongs to a copy that was started as administrator.
                if why != ERROR_ALREADY_EXISTS && !(ours.is_null() && why == ERROR_ACCESS_DENIED) {
                    ONLY.store(ours as isize, Relaxed);
                    return true;
                }
                // Otherwise it would go on existing after the other copy is gone.
                if !ours.is_null() {
                    CloseHandle(ours);
                }
                if crate::integrated() {
                    alert("Close the previous Stash after saving pending changes, then restart Smooth.");
                    return false;
                }
                if quietly {
                    break;
                }
                let other = FindWindowW(tray_class().as_ptr(), ptr::null());
                if !other.is_null() {
                    let mut process = 0;
                    GetWindowThreadProcessId(other, &mut process);
                    AllowSetForegroundWindow(process);
                    if let Some((x, y)) = smooth_click() {
                        let section = smooth_section();
                        let place = if section == 0 { (((x as u32 as u64) << 32) | y as u32 as u64) as isize } else { smooth_host() };
                        PostMessageW(other, OPEN, 1 + usize::from(section), place);
                    } else {
                        PostMessageW(other, OPEN, 0, 0);
                    }
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            false
        }
    }

    /// Asks the copy that's running to stop, and waits a moment until it has: only then can its file be replaced. False if it's
    /// still there, with something unsaved for example.
    pub fn quit_running() -> bool {
        let find = || unsafe { FindWindowW(tray_class().as_ptr(), ptr::null()) };
        let other = find();
        if other.is_null() {
            return true;
        }
        unsafe {
            let mut id = 0;
            GetWindowThreadProcessId(other, &mut id);
            let process = OpenProcess(PROCESS_SYNCHRONIZE, 0, id);
            PostMessageW(other, QUIT, 0, 0);
            if !process.is_null() {
                let gone = WaitForSingleObject(process, 5000) == WAIT_OBJECT_0;
                CloseHandle(process);
                return gone;
            }
        }
        // Windows won't say when it's gone, so it's when its window is.
        (0..50).any(|_| {
            std::thread::sleep(Duration::from_millis(100));
            find().is_null()
        })
    }

    /// The dots of one of Windows' own icons. None if it hasn't got that many colours.
    fn picture_of(icon: HICON) -> Option<Picture> {
        unsafe {
            let mut parts: ICONINFO = std::mem::zeroed();
            if GetIconInfo(icon, &mut parts) == 0 {
                return None;
            }
            let mut about: BITMAP = std::mem::zeroed();
            let known = GetObjectW(parts.hbmColor, size_of::<BITMAP>() as i32, (&raw mut about).cast()) != 0;
            let size = about.bmWidth;
            let mut dots = Vec::new();
            if known && size > 0 && size == about.bmHeight && about.bmBitsPixel == 32 {
                dots.resize((size * size * 4) as usize, 0u8);
                let mut info: BITMAPINFO = std::mem::zeroed();
                info.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: size, biHeight: -size, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB, ..std::mem::zeroed() };
                let screen = GetDC(ptr::null_mut());
                let rows = GetDIBits(screen, parts.hbmColor, 0, size as u32, dots.as_mut_ptr().cast(), &mut info, DIB_RGB_COLORS);
                ReleaseDC(ptr::null_mut(), screen);
                if rows != size {
                    dots.clear();
                }
            }
            DeleteObject(parts.hbmColor);
            DeleteObject(parts.hbmMask);
            // Windows has blue first.
            dots.as_chunks_mut::<4>().0.iter_mut().for_each(|dot| dot.swap(0, 2));
            (!dots.is_empty()).then_some(Picture { size: size as usize, dots })
        }
    }

    /// Windows' own kind of icon. Whoever asks for it has to give it back.
    fn handle(picture: &Picture) -> Option<HICON> {
        unsafe {
            let size = picture.size as i32;
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: size, biHeight: -size, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB, ..std::mem::zeroed() };
            let mut bits = ptr::null_mut();
            let colour = CreateDIBSection(ptr::null_mut(), &info, DIB_RGB_COLORS, &mut bits, ptr::null_mut(), 0);
            if colour.is_null() {
                return None;
            }
            let to = std::slice::from_raw_parts_mut(bits.cast::<u8>(), picture.size * picture.size * 4);
            for (to, from) in to.chunks_exact_mut(4).zip(picture.dots.chunks_exact(4)) {
                to.copy_from_slice(&[from[2], from[1], from[0], from[3]]);
            }
            let mask = CreateBitmap(size, size, 1, 1, ptr::null());
            let icon = CreateIconIndirect(&ICONINFO { fIcon: 1, xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: colour });
            DeleteObject(mask);
            DeleteObject(colour);
            (!icon.is_null()).then_some(icon)
        }
    }

    /// The same icon with a dot, for a new version.
    fn dotted(icon: HICON) -> Option<HICON> {
        let mut picture = picture_of(icon)?;
        crate::app::notice::dot(&mut picture);
        handle(&picture)
    }

    fn tray_icon(hwnd: HWND, message: NOTIFY_ICON_MESSAGE) -> bool {
        unsafe {
            let mut icon: NOTIFYICONDATAW = std::mem::zeroed();
            icon.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
            icon.hWnd = hwnd;
            icon.uID = 1;
            icon.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
            icon.uCallbackMessage = TRAY;
            let size = GetSystemMetrics(SM_CXSMICON) * 2;
            // The second is white, for a dark bar, and the third is dark.
            let picture = if taskbar::draw_light() { 3usize } else { 2 };
            icon.hIcon = LoadImageW(GetModuleHandleW(ptr::null()), picture as *const u16, IMAGE_ICON, size, size, LR_SHARED);
            // One of our own, that has to be given back.
            let dotted = if DOT.load(Relaxed) { dotted(icon.hIcon) } else { None };
            if let Some(dotted) = dotted {
                icon.hIcon = dotted;
            }
            for (to, from) in icon.szTip.iter_mut().zip(wide(NAME)) {
                *to = from;
            }
            let done = Shell_NotifyIconW(message, &icon) != 0;
            // The bar keeps a copy.
            if let Some(dotted) = dotted {
                DestroyIcon(dotted);
            }
            done
        }
    }

    /// Asks Windows for the icon, the shortcut and word of being locked. Any of them may be refused while Windows is
    /// still starting, or while another program has the shortcut, so what's missing is asked for again on every tick.
    fn settle(hwnd: HWND) {
        if ASIDE.load(Relaxed) {
            return;
        }
        let ask = |has: &AtomicBool, get: &dyn Fn() -> bool| {
            if !has.load(Relaxed) {
                has.store(get(), Relaxed);
            }
        };
        // A busy bar can say no and still add it. Then changing it works.
        if cfg!(test) {
            ask(&HAS_ICON, &|| tray_icon(hwnd, NIM_ADD) || tray_icon(hwnd, NIM_MODIFY));
        }
        ask(&HEARS_LOCK, &|| unsafe { WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION) != 0 });
        ask(&HAS_SHORTCUT, &|| claim(hwnd, SHORTCUT_WANTED.load(Relaxed)));
    }

    /// Only the thread that owns the icon's window can give up its keys.
    fn hand_over(hwnd: HWND, away: bool) {
        if !away {
            // The keys are asked for along with it.
            check(hwnd);
            return;
        }
        HAS_ICON.store(false, Relaxed);
        tray_icon(hwnd, NIM_DELETE);
        if HAS_SHORTCUT.swap(false, Relaxed) {
            unsafe { UnregisterHotKey(hwnd, SHORTCUT_WANTED.load(Relaxed) as i32 + 1) };
        }
    }

    /// Whether the icon has a dot, for a new version.
    pub fn set_dot(on: bool) {
        if DOT.swap(on, Relaxed) != on && !tray_window().is_null() {
            unsafe { PostMessageW(tray_window(), ICON, 0, 0) };
        }
    }

    /// Lets go of all that only one copy can have, for a new version that's about to start: being the only one, the icon, and the keys.
    /// Nothing should be written to the app's files from here on, see `is_aside`.
    pub fn step_aside() {
        ASIDE.store(true, Relaxed);
        if let Some(shell) = SHELL.get() {
            shell.window.hide_itself();
        }
        unsafe {
            if !tray_window().is_null() {
                SendMessageW(tray_window(), HAND_OVER, 1, 0);
            }
            let only = ONLY.swap(0, Relaxed);
            if only != 0 {
                CloseHandle(only as _);
            }
        }
    }

    /// The new version didn't start, so this one goes on. `open` brings the popup back for whoever had it open.
    pub fn come_back(open: bool) {
        unsafe {
            ONLY.store(CreateMutexW(ptr::null(), 0, wide(&format!("Local\\{NAME}.single-instance")).as_ptr()) as isize, Relaxed);
            ASIDE.store(false, Relaxed);
            if !tray_window().is_null() {
                SendMessageW(tray_window(), HAND_OVER, 0, 0);
                if open {
                    PostMessageW(tray_window(), OPEN, 0, 0);
                }
            }
        }
    }

    /// Whether a new version is taking over just now. The files are its own then.
    pub fn is_aside() -> bool {
        ASIDE.load(Relaxed)
    }

    /// The new version has taken over, so this one stops. Everything worth keeping has been saved by then.
    pub fn leave() -> ! {
        forget_at_last();
        remove_icon();
        std::process::exit(0)
    }

    /// Puts the icon there again, even if it was there already. A bar that replaces Windows' own may start later than this
    /// does, or say it's new before it listens. The icon then went to the other bar, which said yes, and nobody sees it.
    fn check(hwnd: HWND) {
        HAS_ICON.store(false, Relaxed);
        settle(hwnd);
    }

    /// A few checks while everything is still starting, then none.
    fn check_early(hwnd: HWND) {
        for (at, after) in CHECKS.into_iter().enumerate() {
            unsafe { SetTimer(hwnd, EARLY + at, after, None) };
        }
    }

    /// Someone who opens the popup without its icon may be doing that because it's gone. In a while, as a bar that's busy would hold the
    /// popup up.
    fn look_for_icon(hwnd: HWND) {
        unsafe { SetTimer(hwnd, EARLY, CHECKS[0], None) };
    }

    fn sight(window: Window) -> Sight {
        unsafe {
            let keys = [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON, VK_XBUTTON1, VK_XBUTTON2].map(|key| GetAsyncKeyState(i32::from(key)));
            let (mut at, mut rect) = (POINT { x: 0, y: 0 }, std::mem::zeroed::<RECT>());
            let known = GetCursorPos(&mut at) != 0 && GetWindowRect(window.hwnd(), &mut rect) != 0;
            let front = GetForegroundWindow();
            Sight {
                now: GetTickCount64(),
                open: window.visible() && !SPREAD.load(Relaxed),
                front: front as isize,
                ours: front == window.hwnd(),
                down: keys.iter().any(|key| *key < 0),
                tapped: keys.iter().any(|key| key & 1 != 0),
                beside: known && PtInRect(&rect, at) == 0,
            }
        }
    }

    /// The popup is about to open. `Event::Beside` comes if it should go before it has had the focus.
    pub fn watch() {
        *WATCHED.lock().unwrap() = Some(Watch::new(unsafe { GetTickCount64() }, PATIENCE));
        later(WATCH, LOOK);
    }

    /// The popup has the focus, so from now on it knows by itself when to go.
    pub fn has_focus() {
        *WATCHED.lock().unwrap() = None;
    }

    fn look(hwnd: HWND, shell: &Shell) {
        let sight = sight(shell.window);
        let verdict = WATCHED.lock().unwrap().as_mut().map_or(Verdict::Over, |watch| watch.look(sight));
        if verdict == Verdict::Stay {
            return;
        }
        unsafe { KillTimer(hwnd, WATCH) };
        *WATCHED.lock().unwrap() = None;
        if verdict == Verdict::Go {
            (shell.tell)(Event::Beside);
        }
    }

    /// Says once where Windows has put the icon, and how to get it out from there. After a quiet start only at the last check: a bar
    /// that replaces Windows' own may take that long to come.
    fn tip(hwnd: HWND, check: usize) {
        if !HAS_ICON.load(Relaxed) || QUIET.load(Relaxed) && check + 1 < CHECKS.len() {
            return;
        }
        let Some((title, text)) = taskbar::tip(NAME, &data_folder(), hwnd) else { return };
        let mut entry: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        entry.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        entry.hWnd = hwnd;
        entry.uID = 1;
        entry.uFlags = NIF_INFO;
        entry.dwInfoFlags = NIIF_USER | NIIF_LARGE_ICON | NIIF_NOSOUND | NIIF_RESPECT_QUIET_TIME;
        unsafe {
            // The app's own icon, which can be seen on any colour.
            let size = GetSystemMetrics(SM_CXICON);
            entry.hBalloonIcon = LoadImageW(GetModuleHandleW(ptr::null()), 1 as *const u16, IMAGE_ICON, size, size, LR_SHARED);
            // Both are short, so there's always a nought left at the end.
            entry.szInfoTitle.iter_mut().zip(wide(&title)).for_each(|(to, from)| *to = from);
            entry.szInfo.iter_mut().zip(wide(&text)).for_each(|(to, from)| *to = from);
            Shell_NotifyIconW(NIM_MODIFY, &entry);
        }
    }

    /// The bar has gone from dark to light or back, so the icon is drawn again.
    fn turn(hwnd: HWND) {
        if HAS_ICON.load(Relaxed) && taskbar::has_turned() {
            check(hwnd);
        }
    }

    /// Asks Windows for one of the shortcuts. Each has a number of its own, so a new one can be had before the old one goes.
    fn claim(hwnd: HWND, at: usize) -> bool {
        let Some(shortcut) = Shortcut::numbered(at) else { return false };
        let (with, key) = match shortcut {
            Shortcut::CtrlAlt2 => (MOD_CONTROL | MOD_ALT, u32::from(b'2')),
            Shortcut::CtrlAltS => (MOD_CONTROL | MOD_ALT, u32::from(b'S')),
            Shortcut::CtrlAltSpace => (MOD_CONTROL | MOD_ALT, u32::from(VK_SPACE)),
            Shortcut::CtrlShiftSpace => (MOD_CONTROL | MOD_SHIFT, u32::from(VK_SPACE)),
            // The key above Tab, whatever this keyboard calls it.
            Shortcut::AltBacktick => match unsafe { MapVirtualKeyW(0x29, MAPVK_VSC_TO_VK) } {
                0 => (MOD_ALT, u32::from(VK_OEM_3)),
                key => (MOD_ALT, key),
            },
            Shortcut::Own(held, key) => ([(super::ALT, MOD_ALT), (super::CTRL, MOD_CONTROL), (super::SHIFT, MOD_SHIFT)].into_iter().filter(|(one, _)| held & one != 0).fold(0, |all, (_, with)| all | with), u32::from(key)),
            Shortcut::Off => return true,
        };
        unsafe { RegisterHotKey(hwnd, at as i32 + 1, with | MOD_NOREPEAT, key) != 0 }
    }

    /// What someone would write with these keys on one of the keyboards that are set up here.
    pub fn writes(shortcut: Shortcut) -> Option<char> {
        let key = shortcut.with_altgr()?;
        let mut layouts = [ptr::null_mut(); 32];
        let many = unsafe { GetKeyboardLayoutList(layouts.len() as i32, layouts.as_mut_ptr()) }.clamp(0, layouts.len() as i32);
        layouts[..many as usize].iter().find_map(|layout| written(key, *layout))
    }

    /// The letter on a key with AltGr held, also if it waits for another one to go under.
    fn written(key: u8, layout: HKL) -> Option<char> {
        /// So that a letter somebody is in the middle of stays as it is.
        const LEAVE_ALONE: u32 = 4;
        let (mut held, mut letters) = ([0u8; 256], [0u16; 8]);
        for key in [VK_CONTROL, VK_LCONTROL, VK_MENU, VK_RMENU] {
            held[usize::from(key)] = 0x80;
        }
        let long = unsafe { ToUnicodeEx(key.into(), MapVirtualKeyExW(key.into(), MAPVK_VK_TO_VSC, layout), held.as_ptr(), letters.as_mut_ptr(), letters.len() as i32, LEAVE_ALONE, layout) };
        let letter = char::decode_utf16(letters).next()?.ok()?;
        (long != 0 && !letter.is_control() && !letter.is_whitespace()).then_some(letter)
    }

    /// Goes over to another shortcut. If another program has that one, the old one stays.
    fn change_shortcut(hwnd: HWND, to: usize) -> bool {
        let now = SHORTCUT_WANTED.load(Relaxed);
        if to == now && HAS_SHORTCUT.load(Relaxed) {
            return true;
        }
        if !claim(hwnd, to) {
            return false;
        }
        if to != now && HAS_SHORTCUT.load(Relaxed) && Shortcut::numbered(now) != Some(Shortcut::Off) {
            unsafe { UnregisterHotKey(hwnd, now as i32 + 1) };
        }
        SHORTCUT_WANTED.store(to, Relaxed);
        HAS_SHORTCUT.store(true, Relaxed);
        true
    }

    /// False if another program has it, in which case the one from before still works. Before the icon is there it's only
    /// remembered, to be asked for along with it.
    pub fn set_shortcut(to: Shortcut) -> bool {
        let at = to.number();
        if tray_window().is_null() {
            SHORTCUT_WANTED.store(at, Relaxed);
            return true;
        }
        // Only the thread that owns the icon's window can, and this waits for it.
        unsafe { SendMessageW(tray_window(), SHORTCUT, at, 0) != 0 }
    }

    /// Nothing will be due for this long, so ticks can wait. Every one of them wakes the whole window up.
    pub fn rest(time: Duration) {
        NEXT_TICK.store(unsafe { GetTickCount64() } + time.as_millis() as u64, Relaxed);
    }

    /// Says on the icon's window whether a new version may take over right now. False if it couldn't be said yet.
    pub fn say_free(free: bool) -> bool {
        let (tray, name) = (tray_window(), wide("Free"));
        if tray.is_null() {
            return false;
        }
        unsafe {
            if free {
                return SetPropW(tray, name.as_ptr(), 1 as _) != 0;
            }
            RemovePropW(tray, name.as_ptr());
        }
        true
    }

    /// Plays a whole WAV file while everything else goes on. Another one cuts it short. It's asked for on a thread of its own, as Windows
    /// can take its time with the first one.
    pub fn play(file: &'static [u8]) {
        use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};
        static PLAYER: OnceLock<std::sync::mpsc::Sender<&'static [u8]>> = OnceLock::new();
        let player = PLAYER.get_or_init(|| {
            let (send, receive) = std::sync::mpsc::channel::<&'static [u8]>();
            std::thread::spawn(move || {
                while let Ok(file) = receive.recv() {
                    unsafe { PlaySoundW(file.as_ptr().cast(), ptr::null_mut(), SND_MEMORY | SND_ASYNC | SND_NODEFAULT) };
                }
            });
            send
        });
        let _ = player.send(file);
    }

    /// Windows has a switch for animations, under Accessibility.
    pub fn wants_calm() -> bool {
        let mut on = 1i32;
        let asked = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut on).cast(), 0) };
        asked != 0 && on == 0
    }

    /// False while another program owns the shortcut.
    pub fn shortcut_works() -> bool {
        HAS_SHORTCUT.load(Relaxed)
    }

    unsafe extern "system" fn tray_proc(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        let Some(shell) = SHELL.get() else { return unsafe { DefWindowProcW(hwnd, message, w, l) } };
        match message {
            TRAY => {
                match l as u32 {
                    WM_RBUTTONUP if RIGHT_SETTINGS.load(Relaxed) => {
                        beside_pointer();
                        open(shell, false, false);
                        (shell.tell)(Event::Settings);
                    }
                    WM_LBUTTONUP => clicked(shell, false),
                    WM_RBUTTONUP => clicked(shell, true),
                    // Whoever points at the icon is about to press it.
                    WM_MOUSEMOVE => crate::run::soon(),
                    _ => {}
                }
            }
            QUIT => (shell.tell)(Event::Quit),
            HAND_OVER => hand_over(hwnd, w == 1),
            ICON => {
                if HAS_ICON.load(Relaxed) {
                    check(hwnd);
                }
            }
            OPEN if (2..=10).contains(&w) && !crate::integrated() => {
                (shell.tell)(Event::Section((w - 1) as u8, l));
            }
            OPEN if w > 1 => {}
            OPEN if w == 1 => {
                let x = ((l as u64) >> 32) as i32;
                let y = l as i32;
                let recent = unsafe { GetTickCount64() }.saturating_sub(HIDDEN_AT.load(Relaxed)) < 300;
                if !SPREAD.load(Relaxed) && (shell.window.visible() || recent) {
                    if !crate::integrated() { shell.window.hide_itself(); }
                    (shell.tell)(Event::Closed);
                } else {
                    smooth_anchor(x, y);
                    open(shell, false, false);
                }
            }
            OPEN => {
                open(shell, false, false);
                look_for_icon(hwnd);
            }
            WM_HOTKEY => {
                // Something else may have the focus while it waits, for a picture to be dropped on it for example.
                let in_use = shell.window.visible() && unsafe { GetForegroundWindow() } == shell.window.hwnd();
                if in_use && !SPREAD.load(Relaxed) {
                    shell.window.hide_itself();
                    (shell.tell)(Event::Closed);
                } else if shell.window.visible() && !SPREAD.load(Relaxed) && shell.window.dialog().is_none() {
                    // It's there already, waiting with a code for example.
                    shell.window.front();
                } else {
                    open(shell, false, true);
                    look_for_icon(hwnd);
                }
            }
            LATER => unsafe {
                if SetTimer(hwnd, w, l as u32, None) == 0 && w == FADE {
                    shell.window.stop_fade();
                    shell.window.hide_itself();
                }
            },
            WM_TIMER if w == WATCH => look(hwnd, shell),
            WM_TIMER if w == FADE => shell.window.fade(hwnd),
            WM_TIMER if w == UNCLOAK && !shell.window.is_sized() => unsafe {
                SetTimer(hwnd, UNCLOAK, 15, None);
            },
            WM_TIMER if w == UNCLOAK => {
                unsafe { KillTimer(hwnd, UNCLOAK) };
                if shell.window.animates() && !wants_calm() && unsafe { SetTimer(hwnd, FADE, 10, None) } != 0 {
                    FADE_IN.store(unsafe { GetTickCount64() }, Relaxed);
                    shell.window.alpha(1);
                }
                shell.window.cloak(false);
                // Becoming an ordinary window means going away for a moment, and the focus may have gone elsewhere.
                if SPREAD.load(Relaxed) && shell.window.visible() && unsafe { GetForegroundWindow() } != shell.window.hwnd() {
                    shell.window.front();
                }
            }
            WM_TIMER if w == WIPE => {
                // Not due yet, or busy: the timer comes round again.
                let due = COPIED.lock().unwrap().as_ref().is_none_or(|(_, at)| *at <= unsafe { GetTickCount64() });
                if due && forget_copied() {
                    unsafe { KillTimer(hwnd, WIPE) };
                    (shell.tell)(Event::Tick);
                }
            }
            WM_TIMER if (EARLY..EARLY + CHECKS.len()).contains(&w) => {
                unsafe { KillTimer(hwnd, w) };
                check(hwnd);
                tip(hwnd, w - EARLY);
            }
            WM_TIMER => {
                settle(hwnd);
                if unsafe { GetTickCount64() } >= NEXT_TICK.load(Relaxed) {
                    (shell.tell)(Event::Tick);
                }
            }
            WM_WTSSESSION_CHANGE if matches!(w as u32, WTS_SESSION_LOCK | WTS_CONSOLE_DISCONNECT | WTS_REMOTE_DISCONNECT) => locked(shell),
            WM_POWERBROADCAST => {
                if w as u32 == PBT_APMSUSPEND {
                    locked(shell);
                }
                return 1;
            }
            SHORTCUT => return LRESULT::from(change_shortcut(hwnd, w)),
            GONE => {
                for at in 0..CHECKS.len() {
                    unsafe { KillTimer(hwnd, EARLY + at) };
                }
                HAS_ICON.store(tray_icon(hwnd, NIM_DELETE), Relaxed);
            }
            // Colours may have changed, and those of the bar with them.
            WM_SETTINGCHANGE => turn(hwnd),
            // Only the app itself decides when the icon goes.
            WM_CLOSE => {}
            // The bar was restarted or replaced, and has forgotten every icon.
            _ if message == shell.taskbar_created => {
                check(hwnd);
                check_early(hwnd);
            }
            _ => return unsafe { DefWindowProcW(hwnd, message, w, l) },
        }
        0
    }

    /// Puts the icon on the bar and listens for it, for the shortcut, and for Windows locking or going to sleep.
    /// Says whether the shortcut works, which can still change: see `shortcut_works`.
    pub fn start_shell(window: Window, tell: impl Fn(Event) + Send + Sync + 'static) -> bool {
        let (send, receive) = std::sync::mpsc::channel();
        std::thread::spawn(move || unsafe {
            let class = tray_class();
            let module = GetModuleHandleW(ptr::null());
            let taskbar_created = RegisterWindowMessageW(wide("TaskbarCreated").as_ptr());
            let _ = SHELL.set(Shell { window, tell: Box::new(tell), taskbar_created });
            let mut kind: WNDCLASSW = std::mem::zeroed();
            kind.lpfnWndProc = Some(tray_proc);
            kind.hInstance = module;
            kind.lpszClassName = class.as_ptr();
            RegisterClassW(&kind);
            // Never shown, but a real top-level window: only those hear that the bar was restarted.
            let hwnd = CreateWindowExW(WS_EX_TOOLWINDOW, class.as_ptr(), ptr::null(), WS_POPUP, 0, 0, 0, 0, ptr::null_mut(), ptr::null_mut(), module, ptr::null());
            // When run as administrator, these would otherwise not get through from ordinary programs.
            for message in [taskbar_created, TRAY, OPEN, QUIT] {
                ChangeWindowMessageFilterEx(hwnd, message, MSGFLT_ALLOW, ptr::null_mut());
            }
            TRAY_WINDOW.store(hwnd as isize, Relaxed);
            settle(hwnd);
            check_early(hwnd);
            // Not to the millisecond, so Windows can let it go along with something else that wakes the PC up.
            SetCoalescableTimer(hwnd, TICK, 5000, None, 1000);
            let _ = send.send(());
            let mut message: MSG = std::mem::zeroed();
            while GetMessageW(&mut message, ptr::null_mut(), 0, 0) > 0 {
                DispatchMessageW(&message);
            }
        });
        let _ = receive.recv();
        shortcut_works()
    }

    pub fn remove_icon() {
        if !tray_window().is_null() {
            unsafe { SendMessageW(tray_window(), GONE, 0, 0) };
        }
    }

    // ------------------------------------------------------------ everything else

    /// Opens a folder in File Explorer.
    pub fn show_folder(folder: &Path) {
        let folder = wide(&stash::store::really(folder).to_string_lossy());
        unsafe { ShellExecuteW(ptr::null_mut(), wide("explore").as_ptr(), folder.as_ptr(), ptr::null(), ptr::null(), SW_SHOWNORMAL) };
    }

    /// Opens a web page in whatever browser this person uses. Only what `stash::site::page` made may come here, and it's
    /// checked once more: ShellExecute would start a program just as happily.
    pub fn open_page(page: &str) -> Result<(), String> {
        if stash::site::page(page).as_deref() != Some(page) {
            return Err("That isn't a web address that can be opened.".into());
        }
        let page = wide(page);
        let result = unsafe { ShellExecuteW(ptr::null_mut(), wide("open").as_ptr(), page.as_ptr(), ptr::null(), ptr::null(), SW_SHOWNORMAL) };
        // Anything up to 32 is an error.
        if result as usize > 32 { Ok(()) } else { Err("Windows couldn't open your browser.".into()) }
    }

    /// Mixed in, so that a program that simply tries everything it finds on Windows gets nothing. Never change it.
    const PURPOSE: &[u8] = b"codes key for this pc";

    /// How far the clock on the wall was, is or will be ahead of the one in London without summer time, in seconds.
    pub fn ahead_of_utc(unix_seconds: u64) -> i64 {
        // Tenths of a microsecond since 1601.
        const EPOCH: u64 = 11_644_473_600;
        let ticks = (unix_seconds + EPOCH) * 10_000_000;
        let there = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
        unsafe {
            let (mut utc, mut local, mut here) = (std::mem::zeroed(), std::mem::zeroed(), there);
            if FileTimeToSystemTime(&there, &mut utc) == 0 || SystemTimeToTzSpecificLocalTime(ptr::null(), &utc, &mut local) == 0 || SystemTimeToFileTime(&local, &mut here) == 0 {
                return 0;
            }
            let here = (u64::from(here.dwHighDateTime) << 32 | u64::from(here.dwLowDateTime)) / 10_000_000;
            here as i64 - (unix_seconds + EPOCH) as i64
        }
    }

    /// Which computer this is, as Windows itself knows it, and what it's called.
    pub fn this_pc() -> (String, String) {
        let (mut text, mut size) = ([0u16; 128], 256);
        let (key, name) = (wide("SOFTWARE\\Microsoft\\Cryptography"), wide("MachineGuid"));
        let result = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, key.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ, ptr::null_mut(), text.as_mut_ptr().cast(), &mut size) };
        let id = if result == 0 { String::from_utf16_lossy(&text[..(size as usize / 2).saturating_sub(1)]) } else { String::new() };
        (id, std::env::var("COMPUTERNAME").unwrap_or_default())
    }

    /// What Google's program shows of someone's files: a drive of its own with that folder in it, or a folder beside their others.
    pub fn google_drive() -> Option<PathBuf> {
        // A card reader without a card is no reason for Windows to put up a message.
        unsafe { SetThreadErrorMode(SEM_FAILCRITICALERRORS, ptr::null_mut()) };
        let there = unsafe { GetLogicalDrives() };
        let own = (0..26u8).filter(|at| there >> at & 1 == 1).map(|at| format!("{}:\\", (b'A' + at) as char)).find(|root| {
            let mut name = [0u16; 256];
            let root = wide(root);
            // Not over a network, where it may take long to find that nobody's there. 2 is a stick, 3 a disk.
            let near = matches!(unsafe { GetDriveTypeW(root.as_ptr()) }, 2 | 3);
            near && unsafe { GetVolumeInformationW(root.as_ptr(), name.as_mut_ptr(), 256, ptr::null_mut(), ptr::null_mut(), ptr::null_mut(), ptr::null_mut(), 0) } != 0 && String::from_utf16_lossy(&name).starts_with("Google Drive")
        });
        let inside = |root: String| {
            let usual = Path::new(&root).join("My Drive");
            if usual.is_dir() {
                return Some(usual);
            }
            // It has another name in another language. The other folders there are only for some.
            let hidden = |path: &Path| path.file_name().is_none_or(|name| name.to_string_lossy().starts_with(['.', '$']));
            let mut all: Vec<PathBuf> = std::fs::read_dir(&root).ok()?.flatten().map(|entry| entry.path()).filter(|path| path.is_dir() && !hidden(path)).collect();
            if all.len() == 1 { all.pop() } else { None }
        };
        own.and_then(inside).or_else(|| std::env::var_os("USERPROFILE").map(|home| Path::new(&home).join("My Drive")).filter(|path| path.is_dir()))
    }

    /// Encrypts with a key tied to this person's Windows sign-in.
    pub fn protect(secret: &[u8]) -> Option<Zeroizing<Vec<u8>>> {
        dpapi(secret, PURPOSE, true)
    }

    pub fn unprotect(sealed: &[u8]) -> Option<Zeroizing<Vec<u8>>> {
        // Early versions had no purpose.
        dpapi(sealed, PURPOSE, false).or_else(|| dpapi(sealed, &[], false))
    }

    fn dpapi(input: &[u8], purpose: &[u8], seal: bool) -> Option<Zeroizing<Vec<u8>>> {
        unsafe {
            let blob = |bytes: &[u8]| CRYPT_INTEGER_BLOB { cbData: bytes.len() as u32, pbData: bytes.as_ptr().cast_mut() };
            let (source, purpose, mut result) = (blob(input), blob(purpose), CRYPT_INTEGER_BLOB { cbData: 0, pbData: ptr::null_mut() });
            let ok = if seal {
                CryptProtectData(&source, ptr::null(), &purpose, ptr::null(), ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut result)
            } else {
                CryptUnprotectData(&source, ptr::null_mut(), &purpose, ptr::null(), ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut result)
            };
            if ok == 0 || result.pbData.is_null() {
                return None;
            }
            let bytes = std::slice::from_raw_parts_mut(result.pbData, result.cbData as usize);
            let copy = Zeroizing::new(bytes.to_vec());
            zeroize::Zeroize::zeroize(bytes);
            LocalFree(result.pbData.cast());
            Some(copy)
        }
    }

    /// Every monitor, as one picture held only in memory.
    pub fn capture_screen() -> Result<GrayImage, String> {
        unsafe {
            let (x, y) = (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN));
            let (w, h) = (GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN));
            if w <= 0 || h <= 0 {
                return Err("Windows reported no screen.".into());
            }
            let screen = GetDC(ptr::null_mut());
            let memory = CreateCompatibleDC(screen);
            let bitmap = CreateCompatibleBitmap(screen, w, h);
            let before = SelectObject(memory, bitmap);
            let copied = BitBlt(memory, 0, 0, w, h, screen, x, y, SRCCOPY) != 0;
            SelectObject(memory, before);

            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader = BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h, // top row first
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..std::mem::zeroed()
            };
            let mut pixels = vec![0u8; w as usize * h as usize * 4];
            let rows = GetDIBits(memory, bitmap, 0, h as u32, pixels.as_mut_ptr().cast(), &mut info, DIB_RGB_COLORS);
            DeleteObject(bitmap);
            DeleteDC(memory);
            ReleaseDC(ptr::null_mut(), screen);
            if !copied || rows != h {
                return Err("Windows didn't allow a look at the screen.".into());
            }
            let gray = pixels
                .chunks_exact(4)
                .map(|p| ((u32::from(p[0]) * 29 + u32::from(p[1]) * 150 + u32::from(p[2]) * 77) >> 8) as u8)
                .collect();
            GrayImage::from_raw(w as u32, h as u32, gray).ok_or_else(|| "The screen picture was incomplete.".into())
        }
    }

    const RUN: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
    /// Where Task Manager keeps what was switched off there. An odd first byte means off.
    const APPROVED: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run";
    /// Tells our entries from other people's.
    const QUIETLY: &str = " --minimized";

    /// What Windows starts under this name.
    fn run_entry(name: &str) -> Option<String> {
        let (mut text, mut size) = ([0u16; 2048], 4096);
        let (key, name) = (wide(RUN), wide(name));
        let result =
            unsafe { RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ, ptr::null_mut(), text.as_mut_ptr().cast(), &mut size) };
        (result == 0).then(|| String::from_utf16_lossy(&text[..(size as usize / 2).saturating_sub(1)]))
    }

    fn switched_off(name: &str) -> bool {
        let (mut state, mut size) = ([0u8; 64], 64);
        let (key, name) = (wide(APPROVED), wide(name));
        let result =
            unsafe { RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_REG_BINARY, ptr::null_mut(), state.as_mut_ptr().cast(), &mut size) };
        result == 0 && state[0] & 1 == 1
    }

    fn write_run_entry() -> Result<(), String> {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let command = wide(&format!("\"{}\"{QUIETLY}", exe.display()));
        let (key, name, size) = (wide(RUN), wide(NAME), (command.len() * 2) as u32);
        let result = unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), REG_SZ, command.as_ptr().cast(), size) };
        if result == 0 { Ok(()) } else { Err(format!("Windows refused the change (error {result}).")) }
    }

    fn remove_value(key: &str, name: &str) -> u32 {
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, wide(key).as_ptr(), wide(name).as_ptr()) }
    }

    /// True only if Windows really will start this copy of the program.
    pub fn starts_with_windows() -> bool {
        if stash::store::from_store() {
            return stash::store::starts_with_windows();
        }
        run_entry(NAME).is_some_and(|entry| std::env::current_exe().is_ok_and(|exe| starts(&entry, &exe))) && !switched_off(NAME)
    }

    /// Whether that's what the entry starts. Started by hand, a program is told its path as it was asked for: a short name, or a way
    /// round through a link, is still the same file.
    fn starts(entry: &str, exe: &Path) -> bool {
        let Some(theirs) = entry.strip_suffix(QUIETLY).map(|path| path.trim_matches('"')) else { return false };
        let real = |path: &Path| std::fs::canonicalize(path).ok();
        exe.to_str().is_some_and(|ours| ours.eq_ignore_ascii_case(theirs)) || real(exe).is_some_and(|ours| real(Path::new(theirs)) == Some(ours))
    }

    pub fn set_starts_with_windows(on: bool) -> Result<(), String> {
        if stash::store::from_store() {
            return stash::store::set_starts_with_windows(on);
        }
        if on {
            write_run_entry()?;
            remove_value(APPROVED, NAME);
            return Ok(());
        }
        match remove_value(RUN, NAME) {
            0 | 2 => Ok(()), // gone, or never there
            result => Err(format!("Windows refused the change (error {result}).")),
        }
    }

    /// The program was moved: Windows is told where it is now, unless the entry is for another copy that's still there.
    pub fn follow_move() {
        // One from the Store never moves, and what it reads there may be about the other copy.
        if stash::store::from_store() {
            return;
        }
        let moved = run_entry(NAME).is_some_and(|entry| entry.trim_start_matches('"').split('"').next().is_some_and(|exe| !Path::new(exe).exists()));
        if moved {
            let _ = write_run_entry();
        }
    }

    /// Stops Windows from starting the app under a name it used to have. True if it did until now.
    pub fn forget_old_name(name: &str) -> bool {
        if name == NAME || !run_entry(name).is_some_and(|entry| entry.ends_with(QUIETLY)) {
            return false;
        }
        let was_on = !switched_off(name);
        remove_value(APPROVED, name);
        remove_value(RUN, name) == 0 && was_on
    }

    /// With windows made for the purpose. None of them touch the clipboard, the registry or the bar, unless it says so.
    #[cfg(test)]
    mod tests {
        use super::*;

        /// One test at a time: there's one window in front, and one popup being watched.
        use crate::taskbar::SHOWING as TURN;

        /// Only on GitHub, as it adds keyboards to Windows for a moment. The American and the Australian ones write nothing with AltGr.
        #[test]
        fn altgr_writes_what_it_should() {
            if std::env::var_os("CI").is_none() {
                return;
            }
            for (keyboard, key, letter) in [("0000041D", b'2', Some('@')), ("0000040A", b'2', Some('@')), ("00000407", b'E', Some('€')), ("0000040C", b'2', Some('~')), ("00000415", b'S', Some('ś')), ("0000041D", b'S', None), ("00000409", b'2', None), ("00000C09", b'S', None)] {
                unsafe {
                    let layout = LoadKeyboardLayoutW(wide(keyboard).as_ptr(), KLF_NOTELLSHELL);
                    assert!(!layout.is_null(), "{keyboard} comes with every Windows");
                    assert_eq!(written(key, layout), letter, "{keyboard}, {}", key as char);
                    UnloadKeyboardLayout(layout);
                }
            }
        }

        /// Draws only once, the moment it's shown, and then has nothing more to draw.
        static ONCE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

        unsafe extern "system" fn app(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
            if message == WM_SHOWWINDOW && w != 0 && ONCE.swap(false, Relaxed) {
                Window(hwnd as isize).place(Some((304, 386)));
            }
            unsafe { DefWindowProcW(hwnd, message, w, l) }
        }

        /// Windows that belong to another thread, as the popup does. They wait off to the side, and aren't shown yet. None if there's no
        /// screen here.
        fn made_elsewhere(name: &str, many: usize) -> Vec<Window> {
            let class = wide(&format!("Popup test of {name} {}", std::process::id()));
            let (send, receive) = std::sync::mpsc::channel();
            std::thread::spawn(move || unsafe {
                let mut kind: WNDCLASSW = std::mem::zeroed();
                kind.lpfnWndProc = Some(app);
                kind.lpszClassName = class.as_ptr();
                RegisterClassW(&kind);
                for _ in 0..many {
                    let hwnd = CreateWindowExW(WS_EX_TOOLWINDOW, class.as_ptr(), ptr::null(), WS_POPUP, -10_000, -10_000, 50, 50, ptr::null_mut(), ptr::null_mut(), ptr::null_mut(), ptr::null());
                    if !hwnd.is_null() {
                        send.send(Window(hwnd as isize)).unwrap();
                    }
                }
                drop(send);
                let mut message: MSG = std::mem::zeroed();
                while GetMessageW(&mut message, ptr::null_mut(), 0, 0) > 0 {
                    DispatchMessageW(&message);
                }
            });
            receive.iter().collect()
        }

        fn soon(what: impl Fn() -> bool) -> bool {
            (0..250).any(|_| {
                std::thread::sleep(Duration::from_millis(20));
                what()
            })
        }

        #[test]
        fn it_starts_with_windows_however_it_was_started_by_hand() {
            let exe = std::env::current_exe().unwrap();
            let entry = |path: &Path| format!("\"{}\" --minimized", path.display());
            assert!(starts(&entry(&exe), &exe));
            assert!(starts(&entry(&exe).to_uppercase().replace("--MINIMIZED", "--minimized"), &exe));
            let folder = exe.parent().unwrap();
            let round = folder.join("..").join(folder.file_name().unwrap()).join(exe.file_name().unwrap());
            assert!(round.exists() && starts(&entry(&exe), &round), "it's the same file");
            // Another copy, one that's gone, and something that isn't ours.
            let copy = std::env::temp_dir().join(format!("stash copy {}.exe", std::process::id()));
            std::fs::write(&copy, "a copy").unwrap();
            assert!(!starts(&entry(&copy), &exe));
            std::fs::remove_file(&copy).unwrap();
            assert!(!starts(&entry(&copy), &exe) && !starts("", &exe) && !starts(&exe.display().to_string(), &exe));
        }

        #[test]
        fn opened_without_its_icon_it_looks_for_it_in_a_while() {
            let _turn = TURN.lock();
            let _ = SHELL.set(Shell { window: Window(0), tell: Box::new(|_| {}), taskbar_created: 0 });
            // Not a window that can be seen: it only gets messages.
            let hwnd = unsafe { CreateWindowExW(0, wide("STATIC").as_ptr(), ptr::null(), 0, 0, 0, 0, 0, HWND_MESSAGE, ptr::null_mut(), ptr::null_mut(), ptr::null()) };
            assert!(!hwnd.is_null());
            HAS_ICON.store(true, Relaxed);
            for way in [WM_HOTKEY, OPEN] {
                unsafe { tray_proc(hwnd, way, 0, 0) };
                // Stopping a timer says whether there was one.
                assert!(unsafe { KillTimer(hwnd, EARLY) } != 0, "nobody looks for the icon");
                assert!(HAS_ICON.load(Relaxed), "and not yet either");
            }
            HAS_ICON.store(false, Relaxed);
            has_focus();
            unsafe { DestroyWindow(hwnd) };
        }

        #[test]
        fn a_quiet_start_puts_the_popup_away_but_not_from_under_a_click() {
            let _turn = TURN.lock();
            let [popup] = made_elsewhere("starting", 1)[..] else { return };
            let shown = || unsafe { IsWindowVisible(popup.hwnd()) != 0 };
            unsafe { ShowWindow(popup.hwnd(), SW_SHOWNOACTIVATE) };
            popup.hide_once_drawn();
            assert!(soon(|| !shown()), "it has been drawn");
            // The icon was clicked, and the popup is on its way to the bar.
            watch();
            unsafe { ShowWindow(popup.hwnd(), SW_SHOWNOACTIVATE) };
            assert!(shown() && !popup.visible());
            popup.hide_once_drawn();
            std::thread::sleep(Duration::from_millis(400));
            assert!(shown(), "whoever clicked wants to see it");
            has_focus();
            popup.hide();
        }

        #[test]
        fn a_minimised_window_is_there_again_when_the_app_hears_it_should_close() {
            static MINIMISED: AtomicIsize = AtomicIsize::new(-1);
            unsafe extern "system" fn app(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
                if message == WM_CLOSE {
                    MINIMISED.store(unsafe { IsIconic(hwnd) } as isize, Relaxed);
                    return 0;
                }
                unsafe { DefWindowProcW(hwnd, message, w, l) }
            }
            let _turn = TURN.lock();
            unsafe {
                let class = wide(&format!("Popup test of closing {}", std::process::id()));
                let mut kind: WNDCLASSW = std::mem::zeroed();
                kind.lpfnWndProc = Some(app);
                kind.lpszClassName = class.as_ptr();
                RegisterClassW(&kind);
                let hwnd = CreateWindowExW(WS_EX_TOOLWINDOW, class.as_ptr(), ptr::null(), WS_POPUP, 10, 10, 50, 50, ptr::null_mut(), ptr::null_mut(), ptr::null_mut(), ptr::null());
                if hwnd.is_null() {
                    return;
                }
                SetWindowSubclass(hwnd, Some(before_the_app), 1, 0);
                ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                ShowWindow(hwnd, SW_MINIMIZE);
                assert_ne!(IsIconic(hwnd), 0);
                SendMessageW(hwnd, WM_CLOSE, 0, 0);
                DestroyWindow(hwnd);
            }
            assert_eq!(MINIMISED.load(Relaxed), 0);
        }

        #[test]
        fn a_popup_that_is_slow_to_draw_is_only_seen_once_it_has_its_size() {
            let start = Coming { asked: 1000, sized: None };
            assert!(start.waits(1090) && start.waits(2400) && !start.waits(2500), "for a while, but not for ever");
            let sized = Coming { sized: Some((1500, (304, 386))), ..start };
            assert!(sized.waits(1510) && !sized.waits(1520));

            let _turn = TURN.lock();
            let Some(popup) = made_elsewhere("a slow popup", 1).pop() else { return };
            let high = || unsafe {
                let mut rect: RECT = std::mem::zeroed();
                GetWindowRect(popup.hwnd(), &mut rect);
                rect.bottom - rect.top
            };
            *COMING.lock().unwrap() = Some(Coming { asked: unsafe { GetTickCount64() }, sized: None });
            popup.place(None);
            assert!(!popup.is_sized(), "the app hasn't drawn it yet");
            assert_eq!(high(), 50);
            popup.place(Some((304, 386)));
            // The other thread was still busy with the old size.
            unsafe { SetWindowPos(popup.hwnd(), ptr::null_mut(), 0, 0, 304, 50, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE) };
            assert!(soon(|| popup.is_sized()), "now it can be seen");
            assert_eq!(high(), 386, "all of it");
        }

        #[test]
        fn a_popup_that_draws_right_away_is_heard() {
            let _turn = TURN.lock();
            let Some(popup) = made_elsewhere("a quick popup", 1).pop() else { return };
            ONCE.store(true, Relaxed);
            popup.show();
            let coming = COMING.lock().unwrap().take();
            popup.hide();
            assert!(coming.is_some_and(|coming| coming.sized.is_some_and(|(_, size)| size == (304, 386))), "it only says its size once");
        }

        /// It has the real clipboard open for a moment, but leaves what's on it alone.
        #[test]
        fn a_password_goes_as_soon_as_it_can_once_windows_is_locked() {
            let _turn = TURN.lock();
            let (send, held) = std::sync::mpsc::channel();
            let (let_go, wait) = std::sync::mpsc::channel::<()>();
            let other = std::thread::spawn(move || unsafe {
                send.send(OpenClipboard(ptr::null_mut()) != 0).unwrap();
                let _ = wait.recv();
                CloseClipboard();
            });
            assert!(held.recv().unwrap());
            *COPIED.lock().unwrap() = Some((Zeroizing::new(wide("made up, and never copied")), unsafe { GetTickCount64() } + 60_000));
            locked(&Shell { window: Window(0), tell: Box::new(|_| {}), taskbar_created: 0 });
            let due = COPIED.lock().unwrap().as_ref().map(|(_, at)| *at);
            drop(let_go);
            other.join().unwrap();
            assert!(due.is_some_and(|at| at <= unsafe { GetTickCount64() }), "it would stay for as long as if nothing had happened");
            assert!(forget_copied() && COPIED.lock().unwrap().is_none());
        }

        #[test]
        fn clearing_the_clipboard_never_waits_for_itself() {
            let _turn = TURN.lock();
            CLEARING.set(true);
            let copied = COPIED.lock().unwrap();
            assert!(!forget_copied());
            drop(copied);
            CLEARING.set(false);
        }

        /// `cargo test --locked reads_along -- --ignored`
        #[test]
        #[ignore = "it uses the real clipboard"]
        fn a_program_that_reads_along_changes_nothing() {
            use std::sync::atomic::AtomicBool;
            static DONE: AtomicBool = AtomicBool::new(false);
            // It names no window, as many don't.
            let other = std::thread::spawn(|| {
                let mut got = 0;
                while !DONE.load(Relaxed) {
                    unsafe {
                        if OpenClipboard(ptr::null_mut()) != 0 {
                            got += 1;
                            GetClipboardData(CF_UNICODETEXT.into());
                            CloseClipboard();
                        }
                    }
                    std::thread::sleep(Duration::from_micros(300));
                }
                got
            });
            let (mut lost, mut stayed) = (0, 0);
            for _ in 0..300 {
                lost += usize::from(copy_secret("made up", 60).is_err());
                while !forget_copied() {}
                stayed += usize::from(unsafe { IsClipboardFormatAvailable(CF_UNICODETEXT.into()) } != 0);
            }
            DONE.store(true, Relaxed);
            assert!(other.join().unwrap() > 0, "the other one never had a turn");
            assert_eq!((lost, stayed), (0, 0), "none is left out, and none stays");
        }

        #[test]
        fn a_new_version_can_start_while_this_one_steps_aside() {
            let _turn = TURN.lock();
            // Another name than the one in use has.
            let name = format!("Popup test of starting {}", std::process::id());
            let only = |name: &str| unsafe { (CreateMutexW(ptr::null(), 0, wide(name).as_ptr()), GetLastError() != ERROR_ALREADY_EXISTS) };
            let (ours, first) = only(&name);
            assert!(first && !only(&name).1);
            ONLY.store(ours as isize, Relaxed);
            step_aside();
            assert!(is_aside() && ONLY.load(Relaxed) == 0);
            ASIDE.store(false, Relaxed);
        }

        #[test]
        fn the_dot_is_all_that_changes_about_an_icon() {
            let dots: Vec<u8> = (0..32 * 32).flat_map(|at: u32| [(at % 32 * 7) as u8, 90, (at / 32 * 7) as u8, 255]).collect();
            let plain = handle(&Picture { size: 32, dots: dots.clone() }).unwrap();
            assert!(picture_of(plain).unwrap().dots == dots, "the colours are as they were");
            let new = dotted(plain).unwrap();
            let now = picture_of(new).unwrap();
            let at = |x: usize, y: usize| (now.dots[(y * 32 + x) * 4..][..4].to_vec(), dots[(y * 32 + x) * 4..][..4].to_vec());
            for (x, y) in [(2, 2), (2, 29), (29, 29), (14, 16)] {
                assert_eq!(at(x, y).0, at(x, y).1);
            }
            assert_eq!(at(25, 6).0, [0x3F, 0x82, 0xEE, 255]);
            unsafe { (DestroyIcon(plain), DestroyIcon(new)) };
        }

        /// The window in front goes away. The one before it should get what's typed next.
        #[test]
        fn putting_it_away_by_its_icon_gives_the_focus_back() {
            let _turn = TURN.lock();
            let [before, popup] = made_elsewhere("focus", 2)[..] else { return };
            for window in [before, popup] {
                unsafe { SetWindowPos(window.hwnd(), ptr::null_mut(), 10, 10, 50, 50, SWP_SHOWWINDOW) };
                window.front();
            }
            assert!(soon(|| unsafe { GetForegroundWindow() } == popup.hwnd()));
            clicked(Box::leak(Box::new(Shell { window: popup, tell: Box::new(|_| {}), taskbar_created: 0 })), false);
            assert!(soon(|| !popup.visible()));
            assert!(soon(|| unsafe { GetForegroundWindow() } == before.hwnd()), "it stayed with a window that's gone");
        }

        /// A real one. It belongs to the window, which goes on hearing everything, and goes when it's told to. Not among the others,
        /// which would take it for the popup: `cargo test file_window -- --ignored`.
        #[test]
        #[ignore = "opens file windows"]
        fn a_file_window_goes_when_its_told_to() {
            let _turn = TURN.lock();
            let [owner] = made_elsewhere("files", 1)[..] else { return };
            unsafe { SetWindowPos(owner.hwnd(), ptr::null_mut(), 10, 10, 400, 300, SWP_SHOWWINDOW) };
            // Without one this does nothing, and above all doesn't close the window itself.
            owner.close_dialog();
            for folder in [false, true] {
                let dialog = owner.over(rfd::FileDialog::new());
                let picked = std::thread::spawn(move || if folder { dialog.pick_folder() } else { dialog.set_file_name("a.vault").save_file() });
                assert!(soon(|| owner.dialog().is_some_and(|dialog| dialog != owner.hwnd()) || picked.is_finished()));
                assert!(!picked.is_finished(), "it never opened");
                let mut answer = 0;
                assert!(unsafe { SendMessageTimeoutW(owner.hwnd(), WM_NULL, 0, 0, SMTO_ABORTIFHUNG, 1000, &mut answer) } != 0, "it holds up the window");
                assert!(soon(|| {
                    owner.close_dialog();
                    picked.is_finished()
                }));
                assert_eq!(picked.join().unwrap(), None);
                assert!(owner.dialog().is_none() && owner.visible());
            }
            owner.hide();
        }
    }
}

#[cfg(any(not(windows), test))]
pub use elsewhere::*;

/// Enough to work on the app and to test it. The tests use it on Windows too, so they never touch the clipboard, the registry or the
/// icon of the copy that is in use.
#[cfg(any(not(windows), test))]
mod elsewhere {
    use super::Shortcut;
    use crate::fill::{Edges, Order, Seen, Why};
    use std::{
        cell::Cell,
        path::{Path, PathBuf},
        sync::Mutex,
        time::{Duration, Instant},
    };
    use zeroize::Zeroizing;

    pub const CAN_SCAN: bool = false;
    pub const CAN_REMEMBER: bool = false;

    #[derive(Clone, Copy, PartialEq)]
    #[allow(dead_code)]
    pub enum Event {
        Opened,
        /// The same, but with the other button, which shows what else there is to do.
        Menu,
        Section(u8, isize),
        Settings,
        Closed,
        Beside,
        Quit,
        Locked,
        Tick,
        Seen,
    }
    #[derive(Clone, Copy)]
    pub struct Window;
    impl Window {
        pub fn of(_: &eframe::CreationContext<'_>) -> Self {
            Self
        }
        pub fn visible(self) -> bool {
            true
        }
        pub fn hide(self) {}
        pub fn dismiss(self) { self.hide(); }
        pub fn conceal(self) {}
        pub fn hide_once_drawn(self) {}
        pub fn hide_from_capture(self, _: bool) -> bool {
            false
        }
        pub fn over(self, dialog: rfd::FileDialog) -> rfd::FileDialog {
            dialog
        }
        pub fn close_dialog(self) {}
        pub fn show(self) {}
        pub fn spread(self) {}
        pub fn centre(self, _: (i32, i32)) {}
        pub fn place(self, _: Option<(i32, i32)>) {}
    }
    pub fn harden() {}
    pub fn alert(text: &str) {
        eprintln!("{text}");
    }
    pub fn docked() -> bool { false }
    pub fn dock(_: isize) {}
    pub fn anchor() -> Option<(i32, i32)> {
        None
    }
    thread_local! {
        /// For the tests: what's in front, where the popup goes, what was filled in, and how that went.
        pub static FRONT: std::cell::RefCell<Option<Seen>> = const { std::cell::RefCell::new(None) };
        pub static BESIDE: Cell<Option<Edges>> = const { Cell::new(None) };
        pub static FILLED: std::cell::RefCell<Vec<Order>> = const { std::cell::RefCell::new(Vec::new()) };
        pub static REFUSES: Cell<Option<Why>> = const { Cell::new(None) };
    }
    pub fn set_fills(_: bool) {}
    pub fn seen() -> Option<Seen> {
        FRONT.take()
    }
    pub fn settle_at(at: Option<Edges>) {
        BESIDE.set(at);
    }
    pub fn fill(order: Order, done: impl FnOnce(Result<(), Why>) + Send + 'static) {
        FILLED.with_borrow_mut(|all| all.push(order));
        done(REFUSES.get().map_or(Ok(()), Err));
    }
    pub fn is_open() -> bool {
        true
    }
    pub fn set_dot(_: bool) {}
    pub fn step_aside() {}
    pub fn come_back(_: bool) {}
    pub fn is_aside() -> bool {
        false
    }
    pub fn leave() -> ! {
        std::process::exit(0)
    }
    pub fn holds_secret() -> bool {
        COPIED.lock().unwrap().is_some()
    }
    pub fn watch() {}
    pub fn popup_motion(_: bool) {}
    pub fn has_focus() {}
    pub fn set_anchor(_: Option<(i32, i32)>) {}
    pub fn right_click_settings(_: bool) {}
    pub fn left_menu() {}
    pub fn quit_running() -> bool {
        false
    }
    pub fn first_instance(_: bool) -> bool {
        true
    }
    pub fn start_shell(_: Window, _: impl Fn(Event) + Send + Sync + 'static) -> bool {
        false
    }
    pub fn rest(_: Duration) {}
    pub fn say_free(_: bool) -> bool {
        true
    }
    pub fn play(_: &'static [u8]) {}
    pub fn wants_calm() -> bool {
        false
    }
    thread_local! {
        /// As if another program had this one.
        pub static TAKEN: Cell<Option<Shortcut>> = const { Cell::new(None) };
        /// As if the keyboard wrote something with this one.
        pub static WRITES: Cell<Option<(Shortcut, char)>> = const { Cell::new(None) };
        /// How high the popup can be.
        pub static FREE: Cell<Option<i32>> = const { Cell::new(None) };
    }
    pub fn free() -> Option<i32> {
        FREE.get()
    }
    pub fn shortcut_works() -> bool {
        true
    }
    pub fn set_shortcut(to: Shortcut) -> bool {
        TAKEN.get() != Some(to)
    }
    pub fn writes(shortcut: Shortcut) -> Option<char> {
        WRITES.get().filter(|(taken, _)| *taken == shortcut).map(|(_, letter)| letter)
    }
    pub fn remove_icon() {}
    pub fn show_folder(folder: &Path) {
        if cfg!(test) {
            return;
        }
        let _ = std::process::Command::new("xdg-open").arg(folder).spawn();
    }

    /// Nothing is opened here: there may be no browser, and tests shouldn't start one.
    pub fn open_page(page: &str) -> Result<(), String> {
        if stash::site::page(page).as_deref() == Some(page) { Ok(()) } else { Err("That isn't a web address that can be opened.".into()) }
    }

    /// The last secret copied, and which copy that was.
    static COPIED: Mutex<Option<(Zeroizing<String>, Instant)>> = Mutex::new(None);

    /// Of no use to anyone but whoever works on this, so it's not worth finding out.
    pub fn ahead_of_utc(_: u64) -> i64 {
        0
    }

    pub fn copy_secret(secret: &str, seconds: u64) -> Result<(), String> {
        if cfg!(test) {
            return Ok(());
        }
        let mut clipboard = arboard::Clipboard::new().map_err(|e| e.to_string())?;
        clipboard.set_text(secret).map_err(|e| e.to_string())?;
        let when = Instant::now();
        *COPIED.lock().unwrap() = Some((Zeroizing::new(secret.to_owned()), when));
        std::thread::spawn(move || {
            // Here the clipboard lives only as long as this handle.
            let _clipboard = clipboard;
            std::thread::sleep(Duration::from_secs(seconds));
            let latest = COPIED.lock().unwrap().as_ref().is_some_and(|(_, at)| *at == when);
            if latest {
                forget_copied();
            }
        });
        Ok(())
    }
    pub fn forget_copied() -> bool {
        if cfg!(test) {
            return true;
        }
        let copied = COPIED.lock().unwrap().take();
        if let Some((secret, _)) = copied
            && let Ok(mut clipboard) = arboard::Clipboard::new()
            && clipboard.get_text().is_ok_and(|text| text == *secret)
        {
            let _ = clipboard.clear();
        }
        true
    }
    pub fn forget_at_last() {
        forget_copied();
    }
    pub fn this_pc() -> (String, String) {
        ("here".into(), "This PC".into())
    }
    pub fn google_drive() -> Option<PathBuf> {
        None
    }
    /// The tests stand in for Windows here, without protecting anything.
    pub fn protect(secret: &[u8]) -> Option<Zeroizing<Vec<u8>>> {
        cfg!(test).then(|| Zeroizing::new(secret.to_vec()))
    }
    pub fn unprotect(sealed: &[u8]) -> Option<Zeroizing<Vec<u8>>> {
        cfg!(test).then(|| Zeroizing::new(sealed.to_vec()))
    }
    pub fn capture_screen() -> Result<image::GrayImage, String> {
        Err("Screen scanning works on Windows only.".into())
    }
    pub fn starts_with_windows() -> bool {
        false
    }
    pub fn set_starts_with_windows(_: bool) -> Result<(), String> {
        Err("This works on Windows only.".into())
    }
    pub fn follow_move() {}
    pub fn forget_old_name(_: &str) -> bool {
        false
    }
}
