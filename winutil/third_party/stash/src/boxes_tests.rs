//! With a real window of Windows' own, as any program could have one, and made-up words.

use super::*;
use windows_sys::Win32::{Foundation::HWND as Handle, UI::WindowsAndMessaging::*};

const PASSWORD: &str = "Quiet7-Harbor-Lämp €";

/// One at a time, as in the program itself: Windows sometimes refuses the second of two that ask about their own windows at once.
static ALONE: std::sync::Mutex<()> = std::sync::Mutex::new(());

struct Sample {
    window: isize,
    user: isize,
    password: isize,
    thread: u32,
}

impl Sample {
    /// Two boxes on a thread of their own, which nobody sees or can be in the way of.
    fn new(hides: bool) -> Self {
        let (tell, told) = mpsc::channel();
        std::thread::spawn(move || unsafe {
            let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
            let part = |class: &str, text: &str, style: u32, y: i32, of: isize| CreateWindowExW(WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, wide(class).as_ptr(), wide(text).as_ptr(), style, 20, y, 220, 26, of as Handle, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null()) as isize;
            let window = CreateWindowExW(WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, wide("STATIC").as_ptr(), wide("Sign in").as_ptr(), WS_POPUP | WS_VISIBLE, 60, 60, 300, 200, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null()) as isize;
            let inside = WS_CHILD | WS_VISIBLE;
            part("STATIC", "Username", inside, 10, window);
            let user = part("EDIT", "", inside, 40, window);
            part("STATIC", "Password", inside, 80, window);
            let password = part("EDIT", "", inside | if hides { ES_PASSWORD as u32 } else { 0 }, 110, window);
            tell.send(Self { window, user, password, thread: windows_sys::Win32::System::Threading::GetCurrentThreadId() }).unwrap();
            let mut message = std::mem::zeroed();
            while GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) > 0 {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        });
        told.recv().unwrap()
    }

    fn holds(&self, one: isize) -> String {
        let mut text = [0u16; 200];
        let long = unsafe { SendMessageW(one as Handle, WM_GETTEXT, text.len(), text.as_mut_ptr() as isize) };
        String::from_utf16_lossy(&text[..long as usize])
    }

    fn seen(&self, eyes: &Eyes, from: isize) -> Option<Seen> {
        let focus = unsafe { eyes.auto.ElementFromHandle(HWND(from as _)) }.unwrap();
        eyes.look(self.window, Some(&focus), &|| false)
    }
}

impl Drop for Sample {
    fn drop(&mut self) {
        unsafe { PostThreadMessageW(self.thread, WM_QUIT, 0, 0) };
    }
}

/// Wine only has a part of this, so there it isn't tried.
fn is_wine() -> bool {
    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
    unsafe { GetProcAddress(GetModuleHandleA(c"ntdll.dll".as_ptr().cast()), c"wine_get_version".as_ptr().cast()) }.is_some()
}

#[test]
fn a_real_sign_in() {
    if is_wine() && std::env::var_os("STASH_ANYWAY").is_none() {
        return;
    }
    let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
    let (sample, eyes) = (Sample::new(true), Eyes::new().unwrap());
    let seen = sample.seen(&eyes, sample.password).expect("two boxes to sign in with");
    assert!(seen.user && seen.password && !seen.code && seen.page.is_none());
    assert_ne!(seen.places.user, seen.places.password);
    assert_eq!(seen.places.process, std::process::id());
    assert!(seen.at.2 > seen.at.0 && seen.at.3 > seen.at.1);
    let order = |places: &Places| {
        let mut order = Order::default();
        order.places = places.clone();
        order.user.push_str("alex@example.com");
        order.password.push_str(PASSWORD);
        order
    };
    assert_eq!(eyes.fill(&order(&seen.places)), Ok(()));
    assert_eq!((sample.holds(sample.user), sample.holds(sample.password)), ("alex@example.com".into(), PASSWORD.into()));
    // Twice, if it's wanted once more, but only where it's hidden.
    let mut twice = order(&seen.places);
    twice.places.again = vec![seen.places.password.clone()];
    assert_eq!(eyes.fill(&twice), Ok(()));
    twice.places.again = vec![seen.places.user.clone()];
    assert_eq!(eyes.fill(&twice), Err(Why::Changed));
    assert_eq!(sample.holds(sample.user), "alex@example.com");
    // It isn't a browser, so no page is believed, and nothing goes in for one.
    let mut paged = order(&seen.places);
    paged.page = Page::of("https://github.com/login");
    assert_eq!(eyes.fill(&paged), Err(Why::Changed));
    paged.page = Page::of("http://github.com/login");
    assert_eq!(eyes.fill(&paged), Err(Why::Refused));
    // Nor into another program's window that has the same number by then.
    let mut other = order(&seen.places);
    other.places.process += 1;
    assert_eq!(eyes.fill(&other), Err(Why::Changed));
}

#[test]
fn a_password_only_goes_where_its_hidden() {
    if is_wine() && std::env::var_os("STASH_ANYWAY").is_none() {
        return;
    }
    let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
    let (sample, eyes) = (Sample::new(false), Eyes::new().unwrap());
    // Two ordinary boxes are nothing to sign in with.
    assert!(sample.seen(&eyes, sample.password).is_none());
    let mut order = Order::default();
    order.places = Places { window: sample.window, process: std::process::id(), password: number(&unsafe { eyes.auto.ElementFromHandle(HWND(sample.password as _)) }.unwrap()).unwrap(), ..Default::default() };
    order.password.push_str(PASSWORD);
    assert_eq!(eyes.fill(&order), Err(Why::Changed));
    assert_eq!(sample.holds(sample.password), "");
}

#[test]
fn only_real_browsers_are_believed() {
    // This is a program with a browser's name, but nobody's signature.
    let folder = std::env::temp_dir().join(format!("stash-browser-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let fake = folder.join("chrome.exe");
    std::fs::write(&fake, b"MZ, but not much of a program").unwrap();
    assert!(!is_browser(&fake.to_string_lossy()));
    std::fs::remove_dir_all(&folder).unwrap();
    assert!(!is_browser("C:/Windows/System32/notepad.exe") && !is_browser(""));
}
