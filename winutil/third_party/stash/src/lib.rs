//! Everything that has nothing to do with windows on screen, so it can be tested on its own.
/// Shown everywhere the app names itself. File formats don't depend on it.
pub const NAME: &str = "Smooth Stash";

pub mod bring;
pub mod ente;
pub mod groups;
pub mod icons;
pub mod keepass;
pub mod logins;
pub mod make;
pub mod otp;
pub mod own;
pub mod qr;
pub mod rows;
pub mod signs;
pub mod site;
pub mod sounds;
pub mod step;
pub mod drive;
#[cfg(windows)]
pub mod store;
pub mod strength;
pub mod vault;

/// The Microsoft Store is only on Windows.
#[cfg(not(windows))]
pub mod store {
    pub fn from_store() -> bool { false }
    pub fn came_along() -> bool { false }
    pub fn keep_folder(_: &std::path::Path) {}
}
