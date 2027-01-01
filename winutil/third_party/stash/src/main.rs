#![windows_subsystem = "windows"]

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

#[global_allocator]
static MEMORY: wiping::Wiping = wiping::Wiping(std::alloc::System);

fn main() -> Result<(), String> {
    platform::harden();
    #[cfg(windows)]
    if std::env::args().any(|arg| arg == boxes::FILL) {
        std::process::exit(boxes::obey());
    }
    if std::env::args().any(|arg| arg == "--quit") {
        std::process::exit(i32::from(!platform::quit_running()));
    }
    let quietly = std::env::args().any(|arg| arg == "--minimized") || stash::store::came_along();
    if !platform::first_instance(quietly) {
        return Ok(());
    }
    platform::follow_move();
    // The only copy of someone's passwords doesn't go along when a Store app is removed.
    stash::store::keep_folder(&platform::data_folder());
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
