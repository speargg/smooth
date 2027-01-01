//! What only Windows can do: the way there, its own arithmetic for signatures, its virus scanner, and other programs.

use crate::{App, Start};
use std::{
    ffi::c_void,
    process::{Child, Command},
    ptr::{null, null_mut},
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow},
    Networking::WinHttp::*,
    Security::Cryptography::*,
    System::{Antimalware::*, LibraryLoader::*, Threading::*},
    UI::{Shell::{QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState}, WindowsAndMessaging::*},
};

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// Given back when it's done with.
struct Held(HANDLE);

impl Drop for Held {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

// ------------------------------------------------------------ the way there

struct Line(*mut c_void);

impl Line {
    fn of(line: *mut c_void) -> Result<Self, String> {
        if line.is_null() { Err(why()) } else { Ok(Self(line)) }
    }
}

impl Drop for Line {
    fn drop(&mut self) {
        unsafe { WinHttpCloseHandle(self.0) };
    }
}

fn why() -> String {
    match unsafe { GetLastError() } {
        ERROR_WINHTTP_NAME_NOT_RESOLVED | ERROR_WINHTTP_CANNOT_CONNECT => "No internet".into(),
        ERROR_WINHTTP_TIMEOUT | ERROR_WINHTTP_CONNECTION_ERROR => "The connection broke".into(),
        ERROR_WINHTTP_SECURE_FAILURE => "The connection isn’t safe".into(),
        code => format!("Windows couldn’t get it ({code})"),
    }
}

/// Reads an address and hands it on piece by piece, up to `most` bytes, until `take` says no. It says nothing but the app's name: no
/// cookies, no version, and nothing about who's signed in to Windows.
pub fn get(name: &str, url: &str, most: u64, take: &mut dyn FnMut(&[u8]) -> bool) -> Result<u16, String> {
    let went = |yes: i32| if yes == 0 { Err(why()) } else { Ok(()) };
    let (safe, rest) = match url.split_once("://") {
        Some(("https", rest)) => (true, rest),
        // Only to this PC itself, for trying it.
        Some(("http", rest)) if cfg!(any(test, feature = "trial")) && rest.starts_with("127.0.0.1:") => (false, rest),
        _ => return Err("The connection isn’t safe".into()),
    };
    let (host, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    let (host, port) = match host.split_once(':') {
        Some((host, port)) => (host, port.parse().map_err(|_| "That isn’t an address")?),
        None => (host, if safe { 443 } else { 80 }),
    };
    unsafe {
        let all = Line::of(WinHttpOpen(wide(name).as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, null(), null(), 0))?;
        went(WinHttpSetTimeouts(all.0, 10_000, 10_000, 20_000, 30_000))?;
        let there = Line::of(WinHttpConnect(all.0, wide(host).as_ptr(), port, 0))?;
        let ask = Line::of(WinHttpOpenRequest(there.0, wide("GET").as_ptr(), wide(path).as_ptr(), null(), null(), null(), if safe { WINHTTP_FLAG_SECURE } else { 0 }))?;
        let never = WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_AUTHENTICATION;
        went(WinHttpSetOption(ask.0, WINHTTP_OPTION_DISABLE_FEATURE, (&raw const never).cast(), 4))?;
        // GitHub keeps files at another address and sends whoever asks on to it, but never to one that isn't safe.
        let policy = WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP;
        went(WinHttpSetOption(ask.0, WINHTTP_OPTION_REDIRECT_POLICY, (&raw const policy).cast(), 4))?;
        went(WinHttpSendRequest(ask.0, null(), 0, null(), 0, 0, 0))?;
        went(WinHttpReceiveResponse(ask.0, null_mut()))?;
        let (mut status, mut size) = (0_u32, 4);
        went(WinHttpQueryHeaders(ask.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, null(), (&raw mut status).cast(), &mut size, null_mut()))?;
        if status != 200 {
            return Ok(status as u16);
        }
        let (mut part, mut whole) = (vec![0_u8; 64 << 10], 0);
        loop {
            let mut many = 0;
            went(WinHttpReadData(ask.0, part.as_mut_ptr().cast(), part.len() as u32, &mut many))?;
            if many == 0 {
                return Ok(200);
            }
            whole += u64::from(many);
            if whole > most {
                return Err("More came than was said".into());
            }
            if !take(&part[..many as usize]) {
                return Ok(200);
            }
        }
    }
}

// ------------------------------------------------------------ signatures

pub fn sum(bytes: &[u8]) -> Result<[u8; 32], String> {
    let mut out = [0; 32];
    let long = u32::try_from(bytes.len()).map_err(|_| "Too big")?;
    let went = unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, null(), 0, bytes.as_ptr(), long, out.as_mut_ptr(), 32) };
    if went == 0 { Ok(out) } else { Err(format!("Windows couldn’t add it up ({went:x})")) }
}

/// Whether this key made this signature for this sum. Anything out of the ordinary is a no.
pub fn verify(key: &[u8; 64], sum: &[u8; 32], signature: &[u8; 64]) -> bool {
    unsafe {
        let mut known = null_mut();
        let blob = public_blob(key);
        if BCryptImportKeyPair(BCRYPT_ECDSA_P256_ALG_HANDLE, null_mut(), BCRYPT_ECCPUBLIC_BLOB, &mut known, blob.as_ptr(), blob.len() as u32, 0) != 0 {
            return false;
        }
        let right = BCryptVerifySignature(known, null(), sum.as_ptr(), 32, signature.as_ptr(), 64, 0) == 0;
        BCryptDestroyKey(known);
        right
    }
}

/// The way Windows wants to have it: what it is, how long each number is, and the two numbers.
fn public_blob(key: &[u8; 64]) -> Vec<u8> {
    [&BCRYPT_ECDSA_PUBLIC_P256_MAGIC.to_le_bytes()[..], &32_u32.to_le_bytes(), key].concat()
}

/// The key that signs. Windows keeps it for whoever is signed in, and doesn't hand it out again: it can't be copied off this PC.
pub struct Key(NCRYPT_KEY_HANDLE);

impl Drop for Key {
    fn drop(&mut self) {
        unsafe { NCryptFreeObject(self.0) };
    }
}

impl Key {
    /// The key of this name, or a new one if that's what's wanted. A key that's there is never replaced.
    pub fn named(name: &str, make: bool) -> Result<Self, String> {
        let went = |code: i32| if code == 0 { Ok(()) } else { Err(format!("Windows said no to the key ({code:x})")) };
        unsafe {
            let (mut store, mut key) = (0, 0);
            went(NCryptOpenStorageProvider(&mut store, MS_KEY_STORAGE_PROVIDER, 0))?;
            let code = if make { NCryptCreatePersistedKey(store, &mut key, NCRYPT_ECDSA_P256_ALGORITHM, wide(name).as_ptr(), 0, 0) } else { NCryptOpenKey(store, &mut key, wide(name).as_ptr(), 0, NCRYPT_SILENT_FLAG) };
            NCryptFreeObject(store);
            went(code)?;
            let key = Self(key);
            if make {
                went(NCryptFinalizeKey(key.0, NCRYPT_SILENT_FLAG))?;
            }
            Ok(key)
        }
    }

    /// The half of it that everyone may know.
    pub fn public(&self) -> Result<[u8; 64], String> {
        let (mut blob, mut size) = ([0_u8; 72], 0);
        let code = unsafe { NCryptExportKey(self.0, 0, BCRYPT_ECCPUBLIC_BLOB, null(), blob.as_mut_ptr(), 72, &mut size, 0) };
        if code == 0 && size == 72 { Ok(blob[8..].try_into().expect("64 are left")) } else { Err(format!("Windows didn’t show the key ({code:x})")) }
    }

    pub fn sign(&self, sum: &[u8; 32]) -> Result<[u8; 64], String> {
        let (mut signature, mut size) = ([0_u8; 64], 0);
        let code = unsafe { NCryptSignHash(self.0, null(), sum.as_ptr(), 32, signature.as_mut_ptr(), 64, &mut size, NCRYPT_SILENT_FLAG) };
        if code == 0 && size == 64 { Ok(signature) } else { Err(format!("Windows didn’t sign it ({code:x})")) }
    }
}

// ------------------------------------------------------------ the virus scanner

/// Asks whichever virus scanner Windows uses about a program before it's put anywhere. Without one, or if it doesn't answer, it's a yes:
/// the signature is what counts, and this comes on top.
pub fn scan(name: &str, bytes: &[u8]) -> Result<(), String> {
    type Begin = unsafe extern "system" fn(*const u16, *mut HAMSICONTEXT) -> i32;
    type Buffer = unsafe extern "system" fn(HAMSICONTEXT, *const c_void, u32, *const u16, HAMSISESSION, *mut AMSI_RESULT) -> i32;
    type End = unsafe extern "system" fn(HAMSICONTEXT);
    type Any = unsafe extern "system" fn() -> isize;
    unsafe {
        // Found when it's needed, so that an app also starts where it's missing.
        let library = LoadLibraryExW(wide("amsi.dll").as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
        if library.is_null() {
            return Ok(());
        }
        let (Some(begin), Some(buffer), Some(end)) = (GetProcAddress(library, c"AmsiInitialize".as_ptr().cast()), GetProcAddress(library, c"AmsiScanBuffer".as_ptr().cast()), GetProcAddress(library, c"AmsiUninitialize".as_ptr().cast())) else { return Ok(()) };
        let (begin, buffer, end): (Begin, Buffer, End) = (std::mem::transmute::<Any, Begin>(begin), std::mem::transmute::<Any, Buffer>(buffer), std::mem::transmute::<Any, End>(end));
        let mut context = null_mut();
        if begin(wide(name).as_ptr(), &mut context) != 0 {
            return Ok(());
        }
        let mut verdict = 0;
        let asked = buffer(context, bytes.as_ptr().cast(), bytes.len() as u32, wide(&format!("{name}.exe")).as_ptr(), null_mut(), &mut verdict);
        end(context);
        if asked == 0 && verdict >= AMSI_RESULT_DETECTED { Err("The virus scanner says no".into()) } else { Ok(()) }
    }
}

// ------------------------------------------------------------ other programs

/// One at a time for each app, whichever program is at it.
pub fn lock(app: &App) -> Result<impl Drop + use<>, String> {
    unsafe {
        let held = CreateMutexW(null(), 0, wide(&format!("Local\\{}.being-renewed", app.name)).as_ptr());
        let there = GetLastError() == ERROR_ALREADY_EXISTS;
        if held.is_null() {
            return Err("Windows didn’t let it".into());
        }
        let held = Held(held);
        if there { Err(format!("{} is being updated already", app.name)) } else { Ok(held) }
    }
}

fn signal(name: &str) -> Vec<u16> {
    wide(&format!("Local\\{name}.has-started"))
}

/// For the app itself, once it has drawn: it says so to whoever put it there, and otherwise nothing happens.
pub fn started(name: &str) {
    unsafe {
        let event = OpenEventW(EVENT_MODIFY_STATE, 0, signal(name).as_ptr());
        if !event.is_null() {
            SetEvent(Held(event).0);
        }
    }
}

/// How long a new version may take, in milliseconds. A virus scanner can hold it up for a while the first time.
const PATIENCE: u32 = if cfg!(any(feature = "trial", debug_assertions)) { 8_000 } else { 60_000 };

/// Starts it, and waits until it says that it has.
pub fn run(app: &App, start: Start) -> Result<(), String> {
    use std::os::windows::io::AsRawHandle;
    if start == Start::Not {
        return Ok(());
    }
    let event = unsafe { CreateEventW(null(), 1, 0, signal(&app.name).as_ptr()) };
    if event.is_null() {
        return Err("Windows didn’t let it".into());
    }
    let event = Held(event);
    unsafe { ResetEvent(event.0) };
    let mut child = begin(app, start, true)?;
    let both = [event.0, child.as_raw_handle()];
    if unsafe { WaitForMultipleObjects(2, both.as_ptr(), 0, PATIENCE) } == WAIT_OBJECT_0 {
        return Ok(());
    }
    // It's ours and hasn't got anywhere, so there's nothing it could lose. Its file can only be taken away once it's gone.
    let _ = child.kill();
    let _ = child.wait();
    Err("It didn’t start".into())
}

fn begin(app: &App, start: Start, renewed: bool) -> Result<Child, String> {
    let mut command = Command::new(&app.exe);
    if start == Start::Quietly {
        command.arg("--minimized");
    }
    if renewed {
        command.arg("--renewed");
    }
    command.current_dir(app.exe.parent().unwrap_or(&app.exe)).spawn().map_err(|e| format!("The new version didn’t start: {e}"))
}

/// Whether what's in front fills its whole screen, such as a game or a film. Windows' own answer to that also counts what lies behind
/// everything, such as a moving wallpaper or another taskbar, and would say so for ever.
pub fn is_busy() -> bool {
    unsafe {
        let mut state = 0;
        if SHQueryUserNotificationState(&mut state) >= 0 && matches!(state, QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE) {
            return true;
        }
        fills(GetForegroundWindow())
    }
}

/// A window with a title that's only as big as it gets doesn't count, nor does the desktop.
fn fills(window: HWND) -> bool {
    unsafe {
        if window.is_null() || window == GetShellWindow() || IsWindowVisible(window) == 0 || GetWindowLongW(window, GWL_STYLE) as u32 & WS_CAPTION == WS_CAPTION {
            return false;
        }
        let mut name = [0; 32];
        let long = GetClassNameW(window, name.as_mut_ptr(), 32) as usize;
        if matches!(String::from_utf16_lossy(&name[..long]).as_str(), "Progman" | "WorkerW" | "SmoothShell") {
            return false;
        }
        let (mut at, mut screen) = (std::mem::zeroed::<RECT>(), MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..std::mem::zeroed() });
        let whole = GetMonitorInfoW(MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST), &mut screen) != 0 && GetWindowRect(window, &mut at) != 0;
        let all = screen.rcMonitor;
        whole && at.left <= all.left && at.top <= all.top && at.right >= all.right && at.bottom >= all.bottom
    }
}

/// Asks an app that isn't this one to stop, the way its own menu does, and waits. It's never made to: after a while it's an error, and
/// it goes on. True if it was running.
pub fn close(app: &App, wait: Duration) -> Result<bool, String> {
    /// What the icon's window of each app takes for "stop": `LEAVE` in popup/src/platform.rs, and `QUIT` in Stash, which is older. There
    /// the other one only takes the icon away.
    const LEAVE: u32 = WM_APP + 4;
    const QUIT: u32 = WM_APP + 6;
    let stop = if app.name == "Stash" { QUIT } else { LEAVE };
    unsafe {
        let window = FindWindowW(wide(&format!("{}Tray", app.name)).as_ptr(), null());
        if window.is_null() {
            return Ok(false);
        }
        let mut id = 0;
        GetWindowThreadProcessId(window, &mut id);
        let process = OpenProcess(PROCESS_SYNCHRONIZE, 0, id);
        if process.is_null() {
            return Err(format!("{} didn’t close", app.name));
        }
        let process = Held(process);
        PostMessageW(window, stop, 0, 0);
        if WaitForSingleObject(process.0, wait.as_millis() as u32) == WAIT_OBJECT_0 { Ok(true) } else { Err(format!("{} didn’t close", app.name)) }
    }
}

impl App {
    /// Starts it the way Windows does when signing in: only its icon.
    pub fn start_quietly(&self) -> Result<(), String> {
        begin(self, Start::Quietly, false).map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Release, Version, newer, open, release::hex, seal};

    /// A key that's nowhere but in here.
    struct Passing(BCRYPT_KEY_HANDLE);

    impl Passing {
        fn new() -> Self {
            let mut key = null_mut();
            unsafe {
                assert_eq!(BCryptGenerateKeyPair(BCRYPT_ECDSA_P256_ALG_HANDLE, &mut key, 256, 0), 0);
                assert_eq!(BCryptFinalizeKeyPair(key, 0), 0);
            }
            Self(key)
        }

        fn public(&self) -> [u8; 64] {
            let (mut blob, mut size) = ([0_u8; 72], 0);
            assert_eq!(unsafe { BCryptExportKey(self.0, null_mut(), BCRYPT_ECCPUBLIC_BLOB, blob.as_mut_ptr(), 72, &mut size, 0) }, 0);
            blob[8..].try_into().unwrap()
        }

        fn sign(&self, sum: &[u8; 32]) -> Result<[u8; 64], String> {
            let (mut out, mut size) = ([0; 64], 0);
            assert_eq!(unsafe { BCryptSignHash(self.0, null(), sum.as_ptr(), 32, out.as_mut_ptr(), 64, &mut size, 0) }, 0);
            Ok(out)
        }
    }

    #[test]
    fn only_what_fills_the_screen_is_a_game() {
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        let class: Vec<u16> = "Static\0".encode_utf16().collect();
        let (wide, high) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
        for (style, wide, high, is) in [(WS_POPUP, wide, high, true), (WS_POPUP, wide, high - 48, false), (WS_OVERLAPPEDWINDOW, wide + 16, high + 16, false)] {
            let none = std::ptr::null_mut();
            let window = unsafe { CreateWindowExW(WS_EX_NOACTIVATE, class.as_ptr(), class.as_ptr(), style | WS_VISIBLE, 0, 0, wide, high, none, none, none, std::ptr::null()) };
            assert!(!window.is_null());
            let seen = fills(window);
            unsafe { ShowWindow(window, SW_HIDE) };
            let hidden = fills(window);
            unsafe { DestroyWindow(window) };
            assert_eq!((seen, hidden), (is, false), "{style:x}");
        }
    }

    #[test]
    fn a_sum_is_the_usual_one() {
        assert_eq!(hex(&sum(b"abc").unwrap()), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    /// Made with OpenSSL, so it isn't only that both halves of this agree with each other.
    #[test]
    fn a_signature_from_somewhere_else_is_understood() {
        let known = |text: &str| -> [u8; 64] { crate::release::unhex(text).unwrap().try_into().unwrap() };
        let (key, signature) = (known(include_str!("../tests/key.txt").trim()), known(include_str!("../tests/signature.txt").trim()));
        let right = sum(b"made up").unwrap();
        assert!(verify(&key, &right, &signature));
        assert!(!verify(&key, &sum(b"made up.").unwrap(), &signature));
        assert!(!verify(&key, &right, &[0; 64]) && !verify(&[0; 64], &right, &signature) && !verify(&[255; 64], &right, &signature));
    }

    #[test]
    fn only_what_was_signed_for_this_app_counts() {
        let (ours, theirs) = (Passing::new(), Passing::new());
        let program = b"MZ made up";
        let news = ["Smoother\nsliders".to_owned(), "b".repeat(200), "c".into(), "d".into()];
        let text = seal("Mixer", Version(0, 4, 0), program, &news, |sum| ours.sign(sum)).unwrap();
        let release = open(&text, "Mixer", &[theirs.public(), ours.public()]).unwrap();
        assert_eq!((release.version, release.size, release.news[0].as_str(), release.news[1].len(), release.news.len()), (Version(0, 4, 0), 10, "Smoothersliders", 60, 3));
        assert!(release.fits(program).is_ok() && release.fits(b"MZ made uP").is_err() && release.fits(b"MZ made up ").is_err());
        assert!(open(&text, "Mixer", &[]).is_err(), "without a key nothing is trusted");
        assert!(open(&text, "Mixer", &[theirs.public()]).is_err());
        assert!(open(&text, "Stash", &[ours.public()]).is_err(), "one app's program can't be passed off as another's");
        // Any one letter that's changed, wherever it is.
        for at in 0..text.len() {
            let mut bytes = text.clone().into_bytes();
            bytes[at] ^= 1;
            let changed = String::from_utf8(bytes).unwrap();
            // A letter of the signature in capitals would be the same number; one bit further never is.
            assert!(open(&changed, "Mixer", &[ours.public()]).is_err(), "{at}: {changed}");
        }
        assert!(open(&format!("{text} "), "Mixer", &[ours.public()]).is_err());
        for odd in ["", "renew 1", "renew 1\n", "renew 1\n\n", "renew 2\n00\n{}"] {
            assert!(open(odd, "Mixer", &[ours.public()]).is_err());
        }
    }

    #[test]
    fn versions_go_up_by_number_and_never_down() {
        let release = |version| Release { version: Version::read(version).unwrap(), size: 0, sum: [0; 32], news: vec![] };
        assert!(newer(&release("0.10.0"), "0.9.9") && newer(&release("1.0.0"), "0.10.4"));
        assert!(!newer(&release("0.3.2"), "0.3.2") && !newer(&release("0.3.1"), "0.3.2") && !newer(&release("9.0.0"), "odd"));
        for odd in ["", "1", "1.2", "1.2.3.4", "1.2.x", "1.2.+3", "1.2.-3", "1. 2.3", "../1.2.3", "1.2.99999999999"] {
            assert_eq!(Version::read(odd), None, "{odd}");
        }
    }

    /// A server on this PC that answers once.
    fn once(answer: Vec<u8>) -> (String, std::thread::JoinHandle<String>) {
        use std::io::{Read, Write};
        let door = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/a/b?c", door.local_addr().unwrap());
        let heard = std::thread::spawn(move || {
            let (mut line, _) = door.accept().unwrap();
            let (mut all, mut part) = (Vec::new(), [0; 4096]);
            while !all.windows(4).any(|four| four == b"\r\n\r\n") {
                let many = line.read(&mut part).unwrap();
                all.extend_from_slice(&part[..many]);
            }
            let _ = line.write_all(&answer);
            String::from_utf8(all).unwrap()
        });
        (url, heard)
    }

    #[test]
    fn what_comes_is_whole_and_no_more_than_was_said() {
        let body: Vec<u8> = (0..300_000_u32).map(|n| (n * 7) as u8).collect();
        let answer = |body: &[u8]| [format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).as_bytes(), body].concat();
        let (url, heard) = once(answer(&body));
        let mut came = Vec::new();
        assert_eq!(get("Mixer", &url, 300_000, &mut |part| { came.extend_from_slice(part); true }), Ok(200));
        assert!(came == body);
        let heard = heard.join().unwrap();
        assert!(heard.starts_with("GET /a/b?c HTTP/1.1\r\n") && heard.contains("User-Agent: Mixer\r\n") && !heard.contains("Cookie"), "{heard}");
        let (url, _) = once(answer(&body));
        assert!(get("Mixer", &url, 299_999, &mut |_| true).is_err());
        let (url, _) = once(answer(&body));
        let mut times = 0;
        assert_eq!(get("Mixer", &url, 300_000, &mut |_| { times += 1; false }), Ok(200));
        assert_eq!(times, 1, "it stops when it's told to");
    }

    #[test]
    fn a_no_is_a_number_and_an_unsafe_address_is_never_asked() {
        let (url, _) = once(b"HTTP/1.1 404 Not Found\r\nContent-Length: 3\r\nConnection: close\r\n\r\nno.".to_vec());
        assert_eq!(get("Mixer", &url, 9, &mut |_| panic!("that isn't it")), Ok(404));
        for url in ["http://example.com/", "ftp://example.com/", "example.com", "http://127.0.0.1.example.com/"] {
            assert_eq!(get("Mixer", url, 9, &mut |_| true), Err("The connection isn’t safe".into()));
        }
        assert!(get("Mixer", "http://127.0.0.1:9/", 9, &mut |_| true).is_err());
    }
}
