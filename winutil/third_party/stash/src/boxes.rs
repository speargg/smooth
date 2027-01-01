//! Finds the boxes of a sign-in in whatever is in front, and puts a login in them. Windows has a way for screen readers to ask any program
//! what's on it (UI Automation), and to give a box its text. So nothing is typed blindly: the text goes to that one box and nowhere
//! else, wherever the focus is by then, and a browser says for each box which page it's really on.
//!
//! Looking happens in here and never sees what's in a box, except for the name someone has typed where they're making an account: that's
//! kept with the new password. Filling in is done by another copy of the program that does only that, as
//! what Windows makes of the text on its way isn't wiped, and must not stay behind in the one that goes on running.

use crate::fill::{Field, Form, Fresh, Order, Page, Places, Seen, Wanted, Why, joins};
use std::{
    cell::RefCell,
    collections::HashSet,
    io::{Read, Write},
    os::windows::process::CommandExt,
    path::Path,
    process::{Command, Stdio},
    sync::mpsc,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::HWND,
        System::{Com::*, Ole::*, Variant::VARIANT},
        UI::Accessibility::*,
    },
    core::{BSTR, Interface, Result},
};
use zeroize::{Zeroize, Zeroizing};

/// What another copy is started with to fill something in.
pub const FILL: &str = "--fill";

/// Only these are believed when they say which page they show, and only with a signature that Windows trusts. For any other program the
/// page counts for nothing.
const BROWSERS: &[&str] = &["chrome.exe", "msedge.exe", "brave.exe", "firefox.exe", "opera.exe", "vivaldi.exe", "arc.exe", "zen.exe", "librewolf.exe", "waterfox.exe", "floorp.exe", "chromium.exe", "thorium.exe", "comet.exe", "duckduckgo.exe"];

/// How long the box someone is in is waited for. The popup takes the focus after it, and until then keys go to the program behind.
const GRAB: Duration = Duration::from_millis(12);
/// A browser only works out what's on a page once somebody asks, which takes it a moment.
const PATIENCE: Duration = Duration::from_millis(900);
/// How long boxes may go on turning up, or getting their size, in a browser that was never asked before.
const WAKES: Duration = Duration::from_millis(400);
/// How long a page may take until it says what's in a box now.
const SETTLES: Duration = Duration::from_millis(700);
/// More than any page to sign in on has.
const MOST: i32 = 150;

/// A box, with Windows' own number for it.
type Found = (IUIAutomationElement, Vec<i32>, Field);
type Tell = Box<dyn FnOnce(Option<Seen>) + Send>;
type Stale = Box<dyn Fn() -> bool + Send>;

struct Ask {
    window: isize,
    grabbed: mpsc::Sender<()>,
    stale: Stale,
    tell: Tell,
}

/// Looks at windows on a thread of its own. It's ready all the time, as getting ready would take longer than whoever starts to type right
/// after the shortcut can be kept waiting. Between two looks it does nothing at all.
pub struct Looker(mpsc::Sender<Ask>);

impl Looker {
    pub fn new() -> Self {
        let (send, asks) = mpsc::channel::<Ask>();
        std::thread::spawn(move || {
            let mut eyes = Eyes::new().ok();
            for ask in asks {
                if eyes.is_none() {
                    eyes = Eyes::new().ok();
                }
                let focus = eyes.as_ref().and_then(|eyes| unsafe { eyes.auto.GetFocusedElement() }.ok());
                let _ = ask.grabbed.send(());
                // Its own windows have nothing for it, and if it took too long this is in front by now.
                let own = |process| process == std::process::id();
                let focus = focus.filter(|focus| !unsafe { focus.CurrentProcessId() }.is_ok_and(|id| own(id as u32)));
                let theirs = program_of(ask.window).is_some_and(|(process, _)| !own(process));
                (ask.tell)(eyes.as_ref().filter(|_| theirs).and_then(|eyes| eyes.look(ask.window, focus.as_ref(), &ask.stale)));
            }
        });
        Self(send)
    }

    /// Says what there is to fill in in this window, if anything. Comes back as soon as it's known which box has the focus, or after a
    /// moment without that. It gives up once `stale` says that nobody waits for it any more.
    pub fn look(&self, window: isize, stale: impl Fn() -> bool + Send + 'static, tell: impl FnOnce(Option<Seen>) + Send + 'static) {
        let (grabbed, wait) = mpsc::channel();
        if self.0.send(Ask { window, grabbed, stale: Box::new(stale), tell: Box::new(tell) }).is_ok() {
            let _ = wait.recv_timeout(GRAB);
        }
    }
}

/// Whether it's a browser whose word counts, by its file.
fn is_browser(program: &str) -> bool {
    let name = Path::new(program).file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    BROWSERS.contains(&name.as_str()) && is_signed(program)
}

/// Whether the file is as its maker signed it, going by what this PC knows. Nothing is looked up online.
fn is_signed(program: &str) -> bool {
    use windows_sys::Win32::Security::WinTrust::*;
    let path: Vec<u16> = program.encode_utf16().chain([0]).collect();
    unsafe {
        let mut file: WINTRUST_FILE_INFO = std::mem::zeroed();
        file.cbStruct = size_of::<WINTRUST_FILE_INFO>() as u32;
        file.pcwszFilePath = path.as_ptr();
        let mut asked: WINTRUST_DATA = std::mem::zeroed();
        asked.cbStruct = size_of::<WINTRUST_DATA>() as u32;
        asked.dwUIChoice = WTD_UI_NONE;
        asked.fdwRevocationChecks = WTD_REVOKE_NONE;
        asked.dwUnionChoice = WTD_CHOICE_FILE;
        asked.Anonymous.pFile = &mut file;
        asked.dwStateAction = WTD_STATEACTION_VERIFY;
        asked.dwProvFlags = WTD_CACHE_ONLY_URL_RETRIEVAL | WTD_REVOCATION_CHECK_NONE;
        let mut way = WINTRUST_ACTION_GENERIC_VERIFY_V2;
        let trusted = WinVerifyTrust(std::ptr::null_mut(), &mut way, (&raw mut asked).cast()) == 0;
        asked.dwStateAction = WTD_STATEACTION_CLOSE;
        WinVerifyTrust(std::ptr::null_mut(), &mut way, (&raw mut asked).cast());
        trusted
    }
}

/// The program a window belongs to: its number and its file.
fn program_of(window: isize) -> Option<(u32, String)> {
    use windows_sys::Win32::{Foundation::CloseHandle, System::Threading::*, UI::WindowsAndMessaging::GetWindowThreadProcessId};
    unsafe {
        let mut id = 0;
        GetWindowThreadProcessId(window as _, &mut id);
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, id);
        if process.is_null() {
            return None;
        }
        let (mut path, mut long) = ([0u16; 1024], 1024);
        let known = QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut long);
        CloseHandle(process);
        (known != 0).then(|| (id, String::from_utf16_lossy(&path[..long as usize])))
    }
}

/// Lets go of what Windows loaded for this when it's dropped, after everything that came from it.
struct Com;

impl Drop for Com {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

struct Eyes {
    auto: IUIAutomation,
    boxes: IUIAutomationCondition,
    documents: IUIAutomationCondition,
    /// Goes straight up to the page something is on.
    up: IUIAutomationTreeWalker,
    wanted: IUIAutomationCacheRequest,
    /// The browsers that have been asked already, by their process.
    awake: RefCell<HashSet<u32>>,
    _com: Com,
}

impl Eyes {
    fn new() -> Result<Self> {
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            let com = Com;
            let auto: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
            // The first question of all takes the longest.
            let _ = auto.GetRootElement();
            // A program that hangs isn't waited for, and nothing that's asked here moves the focus.
            if let Ok(more) = auto.cast::<IUIAutomation2>() {
                let _ = more.SetConnectionTimeout(400);
                let _ = more.SetTransactionTimeout(800);
                let _ = more.SetAutoSetFocus(false);
            }
            let kind = |kind: UIA_CONTROLTYPE_ID| auto.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(kind.0));
            // A box that offers what was typed before calls itself a combo box.
            let boxes = auto.CreateOrCondition(&kind(UIA_EditControlTypeId)?, &kind(UIA_ComboBoxControlTypeId)?)?;
            let documents = kind(UIA_DocumentControlTypeId)?;
            let up = auto.CreateTreeWalker(&documents)?;
            let wanted = auto.CreateCacheRequest()?;
            for property in [UIA_NamePropertyId, UIA_AutomationIdPropertyId, UIA_HelpTextPropertyId, UIA_IsPasswordPropertyId, UIA_IsEnabledPropertyId, UIA_BoundingRectanglePropertyId, UIA_ValueIsReadOnlyPropertyId, UIA_IsValuePatternAvailablePropertyId] {
                wanted.AddProperty(property)?;
            }
            Ok(Self { auto, boxes, documents, up, wanted, awake: RefCell::default(), _com: com })
        }
    }

    fn look(&self, window: isize, focus: Option<&IUIAutomationElement>, stale: &dyn Fn() -> bool) -> Option<Seen> {
        let (process, program) = program_of(window)?;
        let browser = is_browser(&program);
        let stem = Path::new(&program).file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let named = stem.chars().take(1).flat_map(char::to_uppercase).chain(stem.chars().skip(1)).collect();
        let mut seen = Seen { program, named, places: Places { window, process, ..Default::default() }, ..Default::default() };
        // Someone else's by now, if the window in front changed just then.
        let focus = focus.filter(|focus| unsafe { focus.CurrentProcessId() }.is_ok_and(|id| browser || id as u32 == process));
        let root = unsafe { self.auto.ElementFromHandle(HWND(window as _)) }.ok()?;
        if !browser {
            // Only where there's a password to be typed: any program can have a box with "account" on it. And only from a box, so that a
            // big program isn't searched through each time this is opened over it.
            if !focus.is_some_and(|focus| self.is_box(focus)) {
                return None;
            }
            let (all, form) = self.form(&root, None, focus)?;
            return (form.password.is_some() && all.iter().any(|(_, _, field)| field.focused)).then(|| self.describe(seen, &all, &form)).flatten();
        }
        let start = Instant::now();
        // Firefox has the page there before its boxes, and those at first without a size. So the first time they only count once nothing
        // about them changes any more. One that stays without a size is a page's own hidden one, and isn't waited for.
        let waking = !self.awake.borrow().contains(&process);
        let (mut before, mut same) = (None, 0);
        let mut without = 0;
        loop {
            if let Some((document, page)) = self.page(&root, focus) {
                seen.page = Some(page);
                if let Some((all, form)) = self.form(&document, Some(&document), focus) {
                    if waking && start.elapsed() < WAKES && !stale() {
                        let now = Some(all.iter().map(|(_, place, field)| (place.clone(), field.at)).collect::<Vec<_>>());
                        same = if before == now { same + 1 } else { 0 };
                        before = now;
                        if same == 0 || same < 4 && self.is_half_done(&document) {
                            std::thread::sleep(Duration::from_millis(30));
                            continue;
                        }
                    }
                    self.awake.borrow_mut().insert(process);
                    seen.fresh = self.fresh(&document, &all);
                    return self.describe(seen, &all, &form);
                }
                // If there's something on it already, it's a page without any of these. Looked at twice, as it may have been half done. The
                // popup is waiting for this, so not for longer.
                let any = unsafe { self.auto.CreateTrueCondition().and_then(|any| document.FindFirst(TreeScope_Children, &any)) };
                without += any.is_ok() as u8;
                if without > 1 && !waking {
                    return None;
                }
            } else if focus.is_some_and(|focus| self.is_box(focus)) {
                // The browser's own box for addresses, or one of something that isn't an ordinary page.
                return None;
            }
            if stale() {
                return None;
            }
            if start.elapsed() > PATIENCE {
                self.awake.borrow_mut().insert(process);
                return None;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Whether there's a box on it that has no size yet.
    fn is_half_done(&self, document: &IUIAutomationElement) -> bool {
        unsafe {
            let Ok(all) = document.FindAllBuildCache(TreeScope_Descendants, &self.boxes, &self.wanted) else { return false };
            (0..all.Length().unwrap_or(0).min(MOST)).filter_map(|i| all.GetElement(i).ok()?.CachedBoundingRectangle().ok()).any(|at| at.right == at.left && at.bottom == at.top)
        }
    }

    fn is_box(&self, element: &IUIAutomationElement) -> bool {
        unsafe { element.CurrentControlType() }.is_ok_and(|kind| kind == UIA_EditControlTypeId || kind == UIA_ComboBoxControlTypeId)
    }

    /// The page someone is on. If that isn't known, the one in the window. Not the outer one if theirs is a page inside another and it
    /// can't be told which: that would be somebody else's address.
    fn page(&self, root: &IUIAutomationElement, focus: Option<&IUIAutomationElement>) -> Option<(IUIAutomationElement, Page)> {
        if let Some(inner) = focus.and_then(|focus| self.document(focus)) {
            let page = address(&inner)?;
            return Some((inner, page));
        }
        if focus.is_some_and(|focus| self.is_box(focus)) {
            return None;
        }
        unsafe {
            let all = root.FindAll(TreeScope_Descendants, &self.documents).ok()?;
            (0..all.Length().ok()?.min(12)).filter_map(|i| all.GetElement(i).ok()).filter(|one| !one.CurrentIsOffscreen().is_ok_and(|off| off.as_bool())).find_map(|one| address(&one).map(|page| (one, page)))
        }
    }

    /// The nearest page a box is on, or nothing if it's on none.
    fn document(&self, element: &IUIAutomationElement) -> Option<IUIAutomationElement> {
        unsafe { self.up.NormalizeElement(element) }.ok()
    }

    /// All boxes under `root` that take text, and what they're for. With a `page`, only those that are right on it and not on another
    /// inside it, which may be anyone's.
    fn form(&self, root: &IUIAutomationElement, page: Option<&IUIAutomationElement>, focus: Option<&IUIAutomationElement>) -> Option<(Vec<Found>, Form)> {
        let focus = focus.and_then(|focus| Some((number(focus)?, self.is_box(focus))));
        let nested = page.is_some() && unsafe { root.FindFirst(TreeScope_Descendants, &self.documents) }.is_ok();
        let page = page.and_then(number);
        let all: Vec<Found> = self
            .fields(root)
            .into_iter()
            .filter(|(element, _)| !nested || self.document(element).as_ref().and_then(number) == page)
            .filter_map(|(element, mut field)| {
                let place = number(&element)?;
                field.focused = focus.as_ref().is_some_and(|(focus, _)| *focus == place);
                Some((element, place, field))
            })
            .collect();
        let fields: Vec<Field> = all.iter().map(|(_, _, field)| field.clone()).collect();
        // Someone in a box that isn't among them, as it can't be typed in, may be doing something else.
        if focus.is_some_and(|(place, is_box)| is_box && !all.iter().any(|(_, one, _)| *one == place)) {
            return None;
        }
        let form = Form::find(&fields);
        (!form.is_empty()).then_some((all, form))
    }

    fn fields(&self, root: &IUIAutomationElement) -> Vec<(IUIAutomationElement, Field)> {
        unsafe {
            let Ok(all) = root.FindAllBuildCache(TreeScope_Descendants, &self.boxes, &self.wanted) else { return Vec::new() };
            (0..all.Length().unwrap_or(0).min(MOST))
                .filter_map(|i| {
                    let one = all.GetElement(i).ok()?;
                    let is = |property| one.GetCachedPropertyValue(property).ok().and_then(|value| bool::try_from(&value).ok());
                    if !one.CachedIsEnabled().ok()?.as_bool() || is(UIA_IsValuePatternAvailablePropertyId) == Some(false) || is(UIA_ValueIsReadOnlyPropertyId) == Some(true) {
                        return None;
                    }
                    let at = one.CachedBoundingRectangle().ok()?;
                    if at.right - at.left < 8 || at.bottom - at.top < 8 {
                        return None;
                    }
                    let words = [one.CachedName(), one.CachedAutomationId(), one.CachedHelpText()].into_iter().flatten().map(|words| words.to_string()).collect::<Vec<_>>().join(" ");
                    let words = words.chars().take(400).collect();
                    let field = Field { words, secret: one.CachedIsPassword().ok()?.as_bool(), focused: false, at: (at.left, at.top, at.right, at.bottom) };
                    Some((one, field))
                })
                .collect()
        }
    }

    /// Whether a new password is wanted, and for whom.
    fn fresh(&self, document: &IUIAutomationElement, all: &[Found]) -> Option<Wanted> {
        let fields: Vec<Field> = all.iter().map(|(_, _, field)| field.clone()).collect();
        let title = unsafe { document.CurrentName() }.unwrap_or_default().to_string();
        let found = Fresh::find(&fields, joins(&words_of(document).unwrap_or_default(), &title))?;
        let name = found.name.map(|at| &all[at]);
        let typed = name.and_then(|(element, _, field)| words_of(element).filter(|typed| !field.secret && typed.len() < 200)).unwrap_or_default();
        Some(Wanted {
            sure: found.sure,
            likely: found.likely,
            at: fields[*found.passwords.first()?].at,
            passwords: found.passwords.iter().map(|at| all[*at].1.clone()).collect(),
            name: name.map(|(_, place, _)| place.clone()).unwrap_or_default(),
            mail: found.mail,
            typed: typed.trim().to_owned(),
        })
    }

    fn describe(&self, mut seen: Seen, all: &[Found], form: &Form) -> Option<Seen> {
        let fields: Vec<Field> = all.iter().map(|(_, _, field)| field.clone()).collect();
        let place = |at: Option<usize>| at.map(|at| all[at].1.clone()).unwrap_or_default();
        seen.at = fields[form.first(&fields)?].at;
        (seen.user, seen.password, seen.code) = (form.user.is_some(), form.password.is_some(), !form.code.is_empty());
        (seen.places.user, seen.places.password) = (place(form.user), place(form.password));
        seen.places.code = form.code.iter().map(|at| place(Some(*at))).collect();
        Some(seen)
    }

    /// Puts it in. Every box is looked at once more right before: that it's still there, on the page it was meant for, and hides what's
    /// in it if that's a password. A page that has gone takes its boxes along, so they can't be another page's by then.
    fn fill(&self, order: &Order) -> std::result::Result<(), Why> {
        let places = &order.places;
        // Never where others could read it on its way, whatever was asked for.
        if order.page.as_ref().is_some_and(|page| !page.sealed) {
            return Err(Why::Refused);
        }
        let root = unsafe { self.auto.ElementFromHandle(HWND(places.window as _)) }.map_err(|_| Why::Changed)?;
        if program_of(places.window).is_none_or(|(id, program)| id != places.process || order.page.is_some() && !is_browser(&program)) {
            return Err(Why::Changed);
        }
        let there: Vec<(Vec<i32>, IUIAutomationElement)> = self.fields(&root).into_iter().filter_map(|(element, _)| Some((number(&element)?, element))).collect();
        let put = |place: &[i32], text: &str, secret: bool| {
            let element = there.iter().find(|(one, _)| one == place).map(|(_, element)| element).ok_or(Why::Changed)?;
            if secret && !unsafe { element.CurrentIsPassword() }.is_ok_and(|hides| hides.as_bool()) {
                return Err(Why::Changed);
            }
            if order.page.is_some() && self.document(element).and_then(|on| address(&on)) != order.page {
                return Err(Why::Changed);
            }
            let value: IUIAutomationValuePattern = unsafe { element.GetCurrentPatternAs(UIA_ValuePatternId) }.map_err(|_| Why::Refused)?;
            let text = Text::new(text);
            let before = Text(unsafe { value.CurrentValue() }.unwrap_or_default());
            unsafe { value.SetValue(&text.0) }.map_err(|_| Why::Refused)?;
            if secret {
                return Ok(());
            }
            // A password box doesn't say what's in it, but any other has to: what it was given, or what the page made of that. A
            // browser hands it on to the page and only knows a moment later.
            let start = Instant::now();
            loop {
                let kept = unsafe { value.CurrentValue() }.map(Text).map_err(|_| Why::Changed)?;
                let slow = start.elapsed() > SETTLES;
                if kept.0 == text.0 || slow && kept.0 != before.0 {
                    return Ok(());
                }
                if slow {
                    return Err(Why::Refused);
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        if !order.user.is_empty() && !places.user.is_empty() {
            put(&places.user, &order.user, false)?;
        }
        if !order.password.is_empty() && !places.password.is_empty() {
            put(&places.password, &order.password, true)?;
            for place in &places.again {
                put(place, &order.password, true)?;
            }
        }
        match &places.code[..] {
            _ if order.code.is_empty() => {}
            [] => {}
            [one] => put(one, &order.code, false)?,
            several if several.len() == order.code.chars().count() => {
                for (place, letter) in several.iter().zip(order.code.chars()) {
                    put(place, letter.encode_utf8(&mut [0; 4]), false)?;
                }
            }
            _ => return Err(Why::Refused),
        }
        Ok(())
    }
}

/// As Windows wants it, and wiped afterwards.
struct Text(BSTR);

impl Text {
    fn new(text: &str) -> Self {
        let mut letters: Zeroizing<Vec<u16>> = Zeroizing::new(Vec::with_capacity(text.len()));
        letters.extend(text.encode_utf16());
        Self(BSTR::from_wide(&letters))
    }
}

impl Drop for Text {
    fn drop(&mut self) {
        // It's this one's own, and as long as it says.
        unsafe { std::slice::from_raw_parts_mut(self.0.as_ptr().cast_mut(), self.0.len()) }.zeroize();
    }
}

/// What a page says its address is.
fn address(document: &IUIAutomationElement) -> Option<Page> {
    Page::of(&words_of(document)?)
}

/// What's in a box, or the whole address of a page.
fn words_of(element: &IUIAutomationElement) -> Option<String> {
    let value: IUIAutomationValuePattern = unsafe { element.GetCurrentPatternAs(UIA_ValuePatternId) }.ok()?;
    Some(unsafe { value.CurrentValue() }.ok()?.to_string())
}

/// Windows' own number for something on the screen, the same for as long as it's there.
fn number(element: &IUIAutomationElement) -> Option<Vec<i32>> {
    unsafe {
        let parts = element.GetRuntimeId().ok()?;
        let (mut out, mut one) = (Vec::new(), 0i32);
        if let (Ok(first), Ok(last)) = (SafeArrayGetLBound(parts, 1), SafeArrayGetUBound(parts, 1)) {
            for at in first..=last {
                if SafeArrayGetElement(parts, &at, (&raw mut one).cast()).is_ok() {
                    out.push(one);
                }
            }
        }
        let _ = SafeArrayDestroy(parts);
        (!out.is_empty()).then_some(out)
    }
}

// ------------------------------------------------------------ the other copy

/// Has another copy of the program do it, and waits for that.
pub fn fill(order: &Order) -> std::result::Result<(), Why> {
    const NO_WINDOW: u32 = 0x0800_0000;
    let failed = |_| Why::Failed;
    let program = std::env::current_exe().map_err(failed)?;
    let words = Zeroizing::new(serde_json::to_vec(order).map_err(|_| Why::Failed)?);
    let mut copy = Command::new(program).arg(FILL).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(NO_WINDOW).spawn().map_err(failed)?;
    // Dropped right away, which is how the other knows that this is all.
    let sent = copy.stdin.take().is_some_and(|mut to| to.write_all(&words).is_ok());
    let start = Instant::now();
    loop {
        match copy.try_wait() {
            Ok(Some(done)) if done.success() && sent => return Ok(()),
            Ok(Some(done)) => return Err(Why::numbered(done.code().unwrap_or_default())),
            Ok(None) if start.elapsed() < Duration::from_secs(6) => std::thread::sleep(Duration::from_millis(5)),
            _ => {
                let _ = copy.kill();
                let _ = copy.wait();
                return Err(Why::Failed);
            }
        }
    }
}

/// What that copy does. Gives what it ends with.
pub fn obey() -> i32 {
    let mut words = Zeroizing::new(Vec::new());
    if std::io::stdin().lock().take(1 << 20).read_to_end(&mut words).is_err() {
        return Why::Failed as i32;
    }
    let Ok(order) = serde_json::from_slice::<Order>(&words) else { return Why::Failed as i32 };
    drop(words);
    match Eyes::new().map_err(|_| Why::Failed).and_then(|eyes| eyes.fill(&order)) {
        Ok(()) => 0,
        Err(why) => why as i32,
    }
}

#[cfg(test)]
#[path = "boxes_tests.rs"]
mod tests;
