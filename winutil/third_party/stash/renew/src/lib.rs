//! New versions of the small apps: looking for one, getting it, checking it, and putting it in place. No window code, and nothing here
//! assumes that the program it's about is the one that's running.
//!
//! What's trusted is one small text beside each release, `update.txt`, signed with a key that is never on GitHub. It says which
//! version it is, how big the program is and what it adds up to. Whoever gets hold of the GitHub account, or of the line in between,
//! can't make that text, so nothing of theirs is ever run. A release without it is no update.
//!
//! With the feature `trial`, `RENEW_FROM` is asked instead of GitHub, and `RENEW_KEY` is the key that counts.

mod place;
mod release;
mod updates;
#[cfg(windows)]
mod win;

pub use place::{Place, Start, put};
pub use release::{Release, Version, newer, open, seal};
pub use updates::{Answer, Stage, Updates, sees_to_itself};
#[cfg(windows)]
pub use win::{Key, close, is_busy, started};

use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering::Relaxed},
};

/// The keys that a release may be signed with: 32 bytes across, then 32 up, on the curve P-256. The first is the one in use.
const KEYS: &[[u8; 64]] = &[[
    111, 118, 14, 192, 124, 9, 157, 226, 3, 56, 198, 194, 136, 106, 94, 168, 231, 248, 81, 147, 207, 119, 254, 130, 210, 163, 94, 210, 59, 110, 11, 220,
    20, 103, 96, 67, 102, 5, 245, 93, 236, 108, 198, 100, 146, 231, 86, 91, 103, 238, 115, 233, 191, 200, 230, 185, 174, 255, 6, 35, 228, 60, 233, 153,
]];

/// Whether the apps go by this key.
pub fn knows(key: &[u8; 64]) -> bool {
    KEYS.contains(key)
}

/// No text is longer than that, and no program.
const TEXT: u64 = 16 << 10;
const PROGRAM: u64 = 64 << 20;

/// One of the apps, whether or not it's this program.
#[derive(Clone, Debug)]
pub struct App {
    /// Such as Charge. The file on GitHub has this name too.
    pub name: String,
    /// Such as `matisseduffield/charge`.
    pub repo: String,
    /// Where the program is, or should come.
    pub exe: PathBuf,
    /// Its own folder for settings, and the files in there that a new version may write in its own way. They're copied before it
    /// starts, without being opened up.
    pub data: PathBuf,
    pub files: Vec<String>,
}

fn keys() -> Vec<[u8; 64]> {
    #[cfg(feature = "trial")]
    if let Some(key) = std::env::var("RENEW_KEY").ok().and_then(|key| release::unhex(&key)).and_then(|key| key.try_into().ok()) {
        return vec![key];
    }
    KEYS.to_vec()
}

fn from() -> String {
    #[cfg(feature = "trial")]
    if let Ok(from) = std::env::var("RENEW_FROM") {
        return from;
    }
    "https://github.com".into()
}

impl App {
    /// Where what's being got waits: never beside the program. A virus scanner may have been told to leave the program's own place
    /// alone, and this one it looks at.
    pub fn waiting_room(&self) -> PathBuf {
        std::env::var_os("LOCALAPPDATA").map_or_else(std::env::temp_dir, PathBuf::from).join(&self.name).join("update")
    }

    /// The page with every version, for a browser.
    pub fn page(&self) -> String {
        format!("https://github.com/{}/releases/latest", self.repo)
    }
}

/// Asks for the newest version. `None` if there's nothing that was signed for this app.
pub fn look(app: &App) -> Result<Option<(Release, String)>, String> {
    let mut text = Vec::new();
    let status = get(&app.name, &format!("{}/{}/releases/latest/download/update.txt", from(), app.repo), TEXT, &mut |part| {
        text.extend_from_slice(part);
        true
    })?;
    match status {
        200 => {}
        404 => return Ok(None),
        code => return Err(format!("GitHub said no ({code})")),
    }
    let text = String::from_utf8(text).map_err(|_| "That isn’t a release")?;
    let release = open(&text, &app.name, &keys())?;
    Ok(Some((release, text)))
}

/// Gets the program of a release into the waiting room, and says how far it is in percent. What's there afterwards is what was signed.
pub fn fetch(app: &App, release: &Release, stop: &AtomicBool, far: &dyn Fn(u8)) -> Result<PathBuf, String> {
    let folder = app.waiting_room();
    std::fs::create_dir_all(&folder).map_err(|e| format!("Couldn’t save it: {e}"))?;
    let file = folder.join(format!("{} {}.exe", app.name, release.version));
    if check(app, release, &file).is_ok() {
        // It was here already, from the last time.
        return Ok(file);
    }
    // Versions that never got further than here.
    for other in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
        if other.file_name().to_string_lossy().starts_with(&format!("{} ", app.name)) {
            let _ = std::fs::remove_file(other.path());
        }
    }
    let mut bytes = Vec::with_capacity(release.size.min(PROGRAM) as usize);
    let url = format!("{}/{}/releases/download/v{}/{}.exe", from(), app.repo, release.version, app.name);
    let status = get(&app.name, &url, release.size.min(PROGRAM), &mut |part| {
        bytes.extend_from_slice(part);
        far((bytes.len() as u64 * 100 / release.size.max(1)).min(100) as u8);
        !stop.load(Relaxed)
    })?;
    if stop.load(Relaxed) {
        return Err(STOPPED.into());
    }
    if status != 200 {
        return Err(format!("GitHub said no ({status})"));
    }
    release.fits(&bytes)?;
    let part = file.with_extension("part");
    let written = place::write(&part, &bytes).and_then(|()| place::patiently(|| std::fs::rename(&part, &file)).map_err(|e| format!("Couldn’t save it: {e}")));
    if written.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    written?;
    Ok(file)
}

pub(crate) const STOPPED: &str = "Stopped";

/// Reads the program again and gives it back if it's whole, is what was signed, and Windows' virus scanner has nothing against it.
pub fn check(app: &App, release: &Release, file: &Path) -> Result<Vec<u8>, String> {
    let bytes = place::patiently(|| std::fs::read(file)).map_err(|_| "It isn’t there any more")?;
    release.fits(&bytes)?;
    scan(&app.name, &bytes)?;
    Ok(bytes)
}

#[cfg(windows)]
use win::{get, scan, sum, verify};

#[cfg(not(windows))]
fn get(_: &str, _: &str, _: u64, _: &mut dyn FnMut(&[u8]) -> bool) -> Result<u16, String> {
    Err("Only on Windows".into())
}

#[cfg(not(windows))]
fn scan(_: &str, _: &[u8]) -> Result<(), String> {
    Ok(())
}

#[cfg(not(windows))]
fn sum(_: &[u8]) -> Result<[u8; 32], String> {
    Err("Only on Windows".into())
}

#[cfg(not(windows))]
fn verify(_: &[u8; 64], _: &[u8; 32], _: &[u8; 64]) -> bool {
    false
}

/// See the other one.
#[cfg(not(windows))]
pub fn started(_: &str) {}

/// See the other one.
#[cfg(not(windows))]
pub fn is_busy() -> bool {
    false
}
