//! Smooth owns the process. The WinUtil flyout has its own STA and message loop.
use super::*;
use std::sync::{Mutex, OnceLock};
use std::thread::JoinHandle;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Battery {
    pub id: String,
    pub name: String,
    pub icon: char,
    pub percent: Option<u8>,
}
pub enum Event {
    Smooth,
    Devices(Vec<Battery>),
    Notice(String, String),
}
static NOTIFY: OnceLock<Box<dyn Fn(Event) + Send + Sync>> = OnceLock::new();
pub(crate) fn send(event: Event) {
    if let Some(f) = NOTIFY.get() {
        f(event)
    }
}

#[derive(Default)]
struct Panel {
    window: usize,
    pending: Option<i32>,
    stopping: bool,
    thread: Option<JoinHandle<()>>,
}
static PANEL: std::sync::LazyLock<Mutex<Panel>> = std::sync::LazyLock::new(Default::default);

impl Panel {
    fn deliver(&mut self) {
        if self.window == 0 {
            return;
        }
        unsafe {
            if self.stopping {
                PostMessageW(self.window as HWND, WM_CLOSE, 0, 0);
            } else if let Some(page) = self.pending.take() {
                PostMessageW(self.window as HWND, WM_APP + 221, page as _, 0);
            }
        }
    }
}
pub fn start(notify: impl Fn(Event) + Send + Sync + 'static) {
    let _ = NOTIFY.set(Box::new(notify));
    let mut panel = PANEL.lock().unwrap();
    if panel.thread.as_ref().is_some_and(|t| !t.is_finished()) {
        return;
    }
    panel.thread = std::thread::Builder::new()
        .name("WinUtil".into())
        .spawn(|| unsafe {
            loop {
                let _apartment = support::Apartment::enter(false);
                #[cfg(not(test))]
                let _ = store::DIRECTORY.set(startup::directory().join("Clipboard"));
                let instance = GetModuleHandleW(null());
                let icon = LoadIconW(null_mut(), IDI_APPLICATION);
                let h = winutil_window(instance, Some(flyout::window::proc), icon, 880);
                if h.is_null() {
                    send(Event::Notice("WinUtil".into(), "Could not open WinUtil".into()));
                    break;
                }
                flyout::start();
                {
                    let mut p = PANEL.lock().unwrap();
                    p.window = h as usize;
                    p.deliver();
                }
                dispatch();
                PANEL.lock().unwrap().window = 0;
                backup::apply_pending();
                if !flyout::restart() || PANEL.lock().unwrap().stopping {
                    break;
                }
                flyout::reset_panel();
            }
        })
        .ok();
}
pub fn open(page: i32) {
    let mut p = PANEL.lock().unwrap();
    p.pending = Some(page);
    p.deliver()
}
pub fn stop() {
    let thread = {
        let mut p = PANEL.lock().unwrap();
        p.stopping = true;
        p.deliver();
        p.thread.take()
    };
    if let Some(t) = thread {
        let _ = t.join();
    }
}

pub fn command(arg: &str) -> Option<i32> {
    if !arg.starts_with('/') {
        return None;
    }
    let _apartment = support::Apartment::enter(false);
    unsafe { diagnostic(arg) }
}
unsafe fn diagnostic(arg: &str) -> Option<i32> {
    let test = |ok: bool, code| if ok { 0 } else { code };
    Some(match arg {
        "/video-shrink-self-test" => test(flyout::video::smoke(), 79),
        "/settings-backup-self-test" => test(backup::self_test(), 72),
        "/monitor-sleep-test" => test(nvidia::M27QXHardwareSleepTest(), 72),
        "/led-apply" => led::apply_command(&flyout::file()),
        "/install-led-task" => test(led::install(), 24),
        "/remove-led-task" => test(led::remove(), 25),
        "/cpu-affinity-test-target" => {
            std::thread::sleep(std::time::Duration::from_secs(7));
            0
        }
        "/monitor-self-test" => test(monitor::wu_monitor_choices_test() && nvidia::M27QXPowerProtocolSelfTest(), 29),
        "/cpu-affinity-self-test" => test(cpu::self_test() && fps::wu_fps_test(), 28),
        "/screenshot-self-test" => match shot::clipboard_test() {
            0 => test(shot::self_test(), 27),
            s => s,
        },
        "/self-test" => test(devices::battery::hid::wu_devices_test() && shortcut::wu_shortcut_test() && geometry::mouse::wu_mouse_test() && backup::self_test(), 10),
        "/ui-preview" => test(flyout::preview(), 31),
        _ => return None,
    })
}
