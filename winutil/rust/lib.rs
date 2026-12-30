use std::ptr::{null, null_mut};
use windows_sys::{
    core::w,
    Win32::{Foundation::*, Graphics::Gdi::*, System::LibraryLoader::GetModuleHandleW, UI::WindowsAndMessaging::*},
};
mod audio;
mod clip;
mod devices;
pub fn watch_batteries(on: bool) {
    devices::demand(4, on)
}
mod history;
mod startup;
mod store;

mod app;

#[no_mangle]
/// # Safety
/// The instance, icon and callback must remain valid until window destruction.
pub unsafe extern "C" fn winutil_window(instance: HINSTANCE, proc: WNDPROC, icon: HICON, width: i32) -> HWND {
    let class = WNDCLASSW { lpfnWndProc: proc, hInstance: instance, hCursor: LoadCursorW(null_mut(), IDC_ARROW), hIcon: icon, lpszClassName: w!("WinUtil.Popup"), ..Default::default() };
    if RegisterClassW(&class) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
        return null_mut();
    }
    CreateWindowExW(
        WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOREDIRECTIONBITMAP,
        class.lpszClassName,
        w!("WinUtil"),
        WS_POPUP,
        CW_USEDEFAULT,
        CW_USEDEFAULT,
        width,
        480,
        null_mut(),
        null_mut(),
        instance,
        null(),
    )
}

unsafe fn dispatch() -> i32 {
    let mut msg = MSG::default();
    let result = loop {
        match GetMessageW(&mut msg, null_mut(), 0, 0) {
            -1 => break 1,
            0 => break msg.wParam as i32,
            _ => {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    };
    history::shutdown();
    result
}

#[no_mangle]
/// # Safety
/// Only call on the flyout thread during message dispatch.
pub unsafe extern "C" fn winutil_clipboard() {
    flyout::open_clipboard()
}
mod backup;
mod cpu;
mod cpu_ui;
mod display;
mod flyout;
mod fps;
mod geometry;
mod led;
mod monitor;
mod nvidia;
mod panel;
mod render;
mod settings;
mod shortcut;
mod shot;
mod shot_ui;
mod theme;

mod support;
pub struct ModuleInfo {
    pub id: i32,
    pub name: String,
    pub glyph: char,
}
pub fn modules() -> &'static [ModuleInfo] {
    use render::modules::*;
    static ALL: std::sync::LazyLock<Vec<ModuleInfo>> = std::sync::LazyLock::new(|| {
        IDS.into_iter()
            .map(|id| unsafe {
                let name = windows::core::PCWSTR(ModuleName(id)).to_string().unwrap_or_default();
                let glyph = windows::core::PCWSTR(ModuleGlyph(id)).to_string().unwrap_or_default().chars().next().unwrap_or('•');
                ModuleInfo { id, name, glyph }
            })
            .collect()
    });
    &ALL
}
#[test]
fn pin_targets_are_unique() {
    assert_eq!(modules().len(), 10);
    for m in modules() {
        assert!(!m.name.is_empty() && m.glyph != '•' && m.id != 11);
        assert_eq!(modules().iter().filter(|n| n.id == m.id).count(), 1);
    }
}
pub use app::{command, open, start, stop, Battery, Event};
