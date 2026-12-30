//! The clipboard listener has no visible UI. Capture and encryption stay
//! on a dedicated thread, even while the settings menu is closed.
use super::*;
use std::{
    cell::{Cell, RefCell},
    thread::JoinHandle,
};
use windows_sys::Win32::System::DataExchange::*;

pub const CHANGED: u32 = WM_APP + 221;
pub const OPEN: u32 = WM_APP + 222;
thread_local! {
    static WORKER:RefCell<Option<(HWND,JoinHandle<()>)>>=const{RefCell::new(None)};
    static MENU:Cell<HWND>=const{Cell::new(null_mut())};
    static RETRY:Cell<u8>=const{Cell::new(0)};
}

pub fn active() -> bool {
    WORKER.with_borrow(Option::is_some)
}

pub unsafe fn init(menu: HWND) {
    if store::dir().join("enabled").is_file() {
        start(menu);
    }
}

unsafe fn start(menu: HWND) -> bool {
    if active() {
        return true;
    }
    let owner = menu as usize;
    let (tx, rx) = std::sync::mpsc::channel();
    let Ok(thread) = std::thread::Builder::new().name("Clipboard listener".into()).spawn(move || {
        MENU.set(owner as HWND);
        let class = WNDCLASSW { lpfnWndProc: Some(listener), hInstance: GetModuleHandleW(null()), lpszClassName: w!("WinUtil.ClipboardListener"), ..Default::default() };
        RegisterClassW(&class);
        let h = CreateWindowExW(0, class.lpszClassName, null(), 0, 0, 0, 0, 0, HWND_MESSAGE, null_mut(), class.hInstance, null());
        if h.is_null() || AddClipboardFormatListener(h) == 0 {
            if !h.is_null() {
                DestroyWindow(h);
            }
            return;
        }
        if tx.send(h as usize).is_err() {
            DestroyWindow(h);
            return;
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            DispatchMessageW(&msg);
        }
    }) else {
        return false;
    };
    if let Ok(h) = rx.recv() {
        WORKER.set(Some((h as HWND, thread)));
        true
    } else {
        let _ = thread.join();
        false
    }
}

pub unsafe fn shutdown() {
    if let Some((h, worker)) = WORKER.take() {
        PostMessageW(h, WM_CLOSE, 0, 0);
        let _ = worker.join();
    }
}

pub unsafe fn toggle(menu: HWND) -> bool {
    let on = !active();
    if on && !start(menu) {
        return false;
    }
    if remember(&store::dir(), on).is_err() {
        if on {
            shutdown();
        }
        return false;
    }
    if !on {
        shutdown();
    }
    true
}

pub unsafe fn copy(menu: HWND, item: &store::Item) -> bool {
    // capture ignores formats restored by its own window.
    let owner = WORKER.with_borrow(|slot| slot.as_ref().map_or(menu, |v| v.0));
    clip::restore(owner, item).is_ok()
}

unsafe extern "system" fn listener(h: HWND, m: u32, w: usize, l: isize) -> isize {
    match m {
        WM_CLIPBOARDUPDATE | WM_TIMER if m != WM_TIMER || w == 1 => {
            if m == WM_CLIPBOARDUPDATE {
                RETRY.set(0)
            }
            KillTimer(h, 1);
            let failure = match clip::capture(h) {
                Ok(false) => return 0,
                Ok(true) => false,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock && RETRY.get() < 6 => {
                    RETRY.set(RETRY.get() + 1);
                    SetTimer(h, 1, 45, None);
                    return 0;
                }
                Err(_) => true,
            };
            PostMessageW(MENU.get(), CHANGED, failure as _, 0);
        }
        WM_CLOSE => {
            RemoveClipboardFormatListener(h);
            DestroyWindow(h);
        }
        WM_DESTROY => PostQuitMessage(0),
        _ => return DefWindowProcW(h, m, w, l),
    }
    0
}
fn remember(path: &std::path::Path, on: bool) -> std::io::Result<()> {
    let flag = path.join("enabled");
    if on {
        if flag.is_file() {
            return Ok(());
        }
        std::fs::create_dir_all(path)?;
        std::fs::write(flag, [])
    } else {
        match std::fs::remove_file(flag) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            other => other,
        }
    }
}

#[test]
fn preference_is_opt_in() {
    let root = std::env::temp_dir().join(format!("WinUtil-clip-pref-{}", std::process::id()));
    remember(&root, true).unwrap();
    assert!(root.join("enabled").is_file());
    remember(&root, false).unwrap();
    std::fs::remove_dir(root).unwrap();
}
