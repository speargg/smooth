//! Putting a program in place of the one that's there, so that at any moment there's one that works.

use crate::{App, Release, check};
use std::{
    fs, io,
    io::Write,
    path::{Path, PathBuf},
    time::Duration,
};

/// Virus scanners hold on to a file for a moment, and Windows then refuses to touch it.
pub(crate) fn patiently<T>(mut action: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    for wait in [10, 30, 60, 120, 250, 500, 1000, 2000] {
        match action() {
            // 5 is access denied, 32 and 33 mean another program has it open.
            Err(e) if matches!(e.raw_os_error(), Some(5 | 32 | 33)) => std::thread::sleep(Duration::from_millis(wait)),
            done => return done,
        }
    }
    action()
}

/// Writes, flushes, and reads it back.
pub(crate) fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let failed = |e: io::Error| format!("Couldn’t save it: {e}");
    patiently(|| fs::File::create(path)).and_then(|mut file| file.write_all(bytes).and_then(|()| file.sync_all())).map_err(failed)?;
    if patiently(|| fs::read(path)).map_err(failed)? == bytes { Ok(()) } else { Err("The disk didn’t keep what was written".into()) }
}

/// How the new one is started. Without that nobody knows whether it works, so it's only for a program that wasn't running.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Start {
    Quietly,
    /// With its popup, for whoever had that open.
    Open,
    Not,
}

/// What has to happen around it. Which program it is makes no difference to `put`.
pub struct Place<'a> {
    pub start: Start,
    /// Makes room: whoever runs from there stops, or this program itself lets go of its icon and its keys. After an error nothing is changed.
    pub aside: &'a dyn Fn() -> Result<(), String>,
    /// It didn't work, and everything is as it was: whoever made room goes on.
    pub back: &'a dyn Fn(),
}

fn beside(exe: &Path, what: &str) -> Result<PathBuf, String> {
    let name = exe.file_stem().ok_or("That isn’t a program")?.to_string_lossy();
    Ok(exe.with_file_name(format!("{name}{what}")))
}

/// Puts the program that `fetch` got where the app is. The one that was there stays beside it, and comes back if the new one doesn't
/// say within a minute that it has started. So do the settings it had.
pub fn put(app: &App, release: &Release, file: &Path, place: &Place<'_>) -> Result<(), String> {
    let _only_one = lock(app)?;
    let bytes = check(app, release, file)?;
    let exe = &app.exe;
    if let Some(folder) = exe.parent() {
        fs::create_dir_all(folder).map_err(|e| format!("Couldn’t make its folder: {e}"))?;
    }
    let (fresh, old) = (beside(exe, ".new")?, beside(exe, " (previous).exe")?);
    // The one from before that is only let go once the new one has started.
    let older = beside(exe, ".older")?;
    // All that can go wrong while the old one still runs goes wrong now.
    write(&fresh, &bytes).inspect_err(|_| {
        let _ = fs::remove_file(&fresh);
    })?;
    let give_up = |why: String| {
        let _ = patiently(|| fs::remove_file(&fresh));
        why
    };
    (place.aside)().map_err(give_up)?;
    let there = exe.exists();
    let kept = Kept::copy(app).map_err(|why| {
        (place.back)();
        give_up(why)
    })?;
    // Windows lets a program that's running change its name, but not go.
    let had_older = there && old.exists();
    if had_older && let Err(e) = patiently(|| fs::rename(&old, &older)) {
        (place.back)();
        return Err(give_up(format!("Windows didn’t let it: {e}")));
    }
    let older_back = || {
        if had_older {
            let _ = patiently(|| fs::rename(&older, &old));
        }
    };
    if there && let Err(e) = patiently(|| fs::rename(exe, &old)) {
        older_back();
        (place.back)();
        return Err(give_up(format!("Windows didn’t let it: {e}")));
    }
    let went = patiently(|| fs::rename(&fresh, exe)).map_err(|e| format!("Windows didn’t let it: {e}")).and_then(|()| run(app, place.start));
    let Err(mut why) = went else {
        let _ = fs::remove_file(file);
        if had_older {
            let _ = patiently(|| fs::remove_file(&older));
        }
        return Ok(());
    };
    let _ = patiently(|| fs::remove_file(exe));
    if there {
        // The way back has to work: it's tried for as long as it takes something else to let go.
        let is_back = (0..5).any(|_| patiently(|| fs::rename(&old, exe)).is_ok());
        why += if is_back { ". The old one is back" } else { ". The old one is still beside it" };
        // Unless its name is still taken by the one that should have gone back.
        if !old.exists() {
            older_back();
        }
    }
    kept.put_back();
    let _ = fs::remove_file(&fresh);
    (place.back)();
    Err(why)
}

/// The app's own files as they were, in a folder beside them. Only of the last time: older copies of a locked file would still open with
/// an older password.
struct Kept(Vec<(PathBuf, Vec<u8>)>);

impl Kept {
    fn copy(app: &App) -> Result<Self, String> {
        let folder = app.data.join("previous");
        let mut all = Vec::new();
        for name in &app.files {
            let from = app.data.join(name);
            let bytes = match patiently(|| fs::read(&from)) {
                Ok(bytes) => bytes,
                Err(e) if e.kind() == io::ErrorKind::NotFound => {
                    // What isn't there now shouldn't seem to have been.
                    let _ = fs::remove_file(folder.join(name));
                    continue;
                }
                Err(e) => return Err(format!("Couldn’t copy its settings: {e}")),
            };
            let (to, part) = (folder.join(name), folder.join(format!("{name}.tmp")));
            // One may be in a folder of its own.
            fs::create_dir_all(to.parent().unwrap_or(&folder)).map_err(|e| format!("Couldn’t copy its settings: {e}"))?;
            write(&part, &bytes)?;
            patiently(|| fs::rename(&part, &to)).map_err(|e| format!("Couldn’t copy its settings: {e}"))?;
            all.push((from, bytes));
        }
        Ok(Self(all))
    }

    /// Only what the new one changed is written again.
    fn put_back(&self) {
        for (path, bytes) in &self.0 {
            if patiently(|| fs::read(path)).is_ok_and(|now| now == *bytes) {
                continue;
            }
            let part = path.with_extension("back");
            if write(&part, bytes).is_ok() {
                let _ = patiently(|| fs::rename(&part, path));
            }
        }
    }
}

#[cfg(windows)]
use crate::win::{lock, run};

#[cfg(not(windows))]
fn lock(_: &App) -> Result<(), String> {
    Ok(())
}

#[cfg(not(windows))]
fn run(_: &App, _: Start) -> Result<(), String> {
    Ok(())
}
