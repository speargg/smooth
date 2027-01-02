

#[cfg_attr(not(windows), allow(dead_code))]
mod fill;
mod find;
mod app;
mod platform;
#[cfg(windows)]
#[cfg_attr(test, allow(dead_code))]
mod boxes;
#[cfg(windows)]
mod d3d;
#[cfg(windows)]
mod run;
#[cfg(not(windows))]
#[path = "nowhere.rs"]
mod run;
#[cfg(windows)]
mod shade;
#[cfg(windows)]
// Not everything in it is for an app with an icon file.
#[allow(dead_code)]
mod taskbar;
#[cfg(windows)]
#[cfg_attr(test, allow(dead_code))]
mod watch;
mod wiping;

use eframe::egui;
use stash::NAME;
pub use app::set_theme;
#[cfg(all(windows, not(test)))]
pub use platform::{set_slot, navigate_back, surface};

#[global_allocator]
static MEMORY: wiping::Wiping = wiping::Wiping(std::alloc::System);

#[cfg(windows)]
static INITIAL: std::sync::OnceLock<((i32, i32), u8, isize)> = std::sync::OnceLock::new();

#[cfg(test)]
thread_local! { static TEST_HOST: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }

pub fn integrated() -> bool {
    #[cfg(test)]
    if TEST_HOST.get() { return true; }
    #[cfg(windows)]
    { INITIAL.get().is_some() }
    #[cfg(not(windows))]
    { false }
}

#[cfg(all(windows, not(test)))]
pub fn retire(root: &std::path::Path) -> bool {
    !platform::older_smooth_copy(root) || platform::quit_running()
}

#[cfg(windows)]
pub fn shutdown() {
    if integrated() {
        platform::forget_at_last();
    }
}

#[cfg(windows)]
pub fn fill_helper() -> ! {
    platform::harden();
    std::process::exit(boxes::obey())
}

// Called on a Smooth worker thread. Start one renderer for the shell lifetime.
// Later requests only carry screen coordinates or a WinUtil content handle.
#[cfg(all(windows, not(test)))]
pub fn open(point: (i32, i32), section: u8, host: isize) -> Result<(), String> {
    if section > 9 || (section != 0 && host == 0) {
        return Err("Missing WinUtil page".into());
    }
    if INITIAL.set((point, section, host)).is_err() {
        return platform::show_integrated(point, section, host);
    }
    run_vault(false)
}

pub fn main() -> Result<(), String> {
    platform::harden();
    #[cfg(windows)]
    if std::env::args().any(|arg| arg == boxes::FILL) {
        std::process::exit(boxes::obey());
    }
    if std::env::args().any(|arg| arg == "--quit") {
        std::process::exit(i32::from(!platform::quit_running()));
    }
    let quietly = std::env::args().any(|arg| arg == "--minimized") || stash::store::came_along();
    run_vault(quietly)
}

fn run_vault(quietly: bool) -> Result<(), String> {
    if integrated() { platform::harden(); } // Apply the same vault protections inside Smooth.
    if !platform::first_instance(quietly) {
        return Ok(());
    }
    if !integrated() { platform::follow_move(); }
    // The only copy of someone's passwords doesn't go along when a Store app is removed.
    if !integrated() { stash::store::keep_folder(&platform::data_folder()); }
    let look = egui::ViewportBuilder::default()
        .with_title(NAME)
        .with_app_id(NAME.to_lowercase())
        .with_decorations(false)
        .with_resizable(false)
        .with_taskbar(false)
        .with_always_on_top()
        // Starting with Windows shouldn't take the focus from anything.
        .with_active(!quietly)
        // Off to the side until it knows where it belongs.
        .with_position([-10_000.0, -10_000.0])
        .with_inner_size([app::WIDTH, 60.0]);
    let result = run::window_of(look, move |cc| Box::new(app::App::new(cc, quietly)));
    platform::forget_at_last();
    platform::remove_icon();
    if let Err(why) = &result {
        platform::alert(&format!("{NAME} couldn't open its window. Updating or reinstalling the graphics driver usually fixes this. Your passwords are safe.\n\n{why}"));
    }
    result
}
