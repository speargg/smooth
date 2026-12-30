//! Smooth owns the UI thread and message loop. The hidden HWND receives native module events.
use super::*;
use std::sync::OnceLock;
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Battery {
    pub id: String,
    pub name: String,
    pub icon: char,
    pub percent: Option<u8>,
    pub charging: bool,
}
pub enum Event {
    Choices(i32, i32, Vec<String>, usize),
    Lighting(bool),
    Open(i32),
    Refresh,
    Closed,
    Restart,
    Devices(Vec<Battery>),
    Notice(String, String),
}
static NOTIFY: OnceLock<Box<dyn Fn(Event) + Send + Sync>> = OnceLock::new();
pub(crate) fn send(event: Event) {
    if let Some(f) = NOTIFY.get() {
        f(event)
    }
}

pub fn start(gfx: &std::rc::Rc<smooth_compose::Gfx>, notify: impl Fn(Event) + Send + Sync + 'static) {
    render::composition::HOST.set(std::rc::Rc::downgrade(gfx));
    let _ = NOTIFY.set(Box::new(notify));
    initialize();
}
fn initialize() {
    #[cfg(not(test))]
    let _ = store::DIRECTORY.set(startup::directory().join("Clipboard"));
    unsafe {
        let h = winutil_window(GetModuleHandleW(null()), Some(flyout::window::proc), null_mut(), 880);
        if h.is_null() {
            send(Event::Notice("WinUtil".into(), "Could not initialize modules".into()));
            return;
        }
        flyout::start();
    }
}
pub fn stop() {
    if flyout::shutdown() {
        unsafe {
            history::shutdown();
        }
        backup::apply_pending();
    }
}
pub fn restart() {
    stop();
    flyout::reset_panel();
    initialize();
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
