//! Real programs that take each other's place. This test is the program as well: copies of it get a last line that says which version
//! they are and what they're like, and do that when they're started as an app would be.

use renew::{App, Place, Release, Start, Version, put, started};
use std::{cell::Cell, fs, path::Path, time::{Duration, Instant}};

/// One of its own for each run, so that two at once don't wait for each other. Those it starts hear it from the first.
fn name() -> String {
    std::env::var("RENEW_TEST").unwrap_or_else(|_| format!("RenewTestOfPutting{}", std::process::id()))
}

const MARK: &str = "\nmade up: ";

fn main() {
    let own = fs::read(std::env::current_exe().unwrap()).unwrap();
    if std::env::args().any(|arg| arg == "--minimized") {
        return act(&own);
    }
    // SAFETY: nothing else runs in here yet.
    unsafe { std::env::set_var("RENEW_TEST", name()) };
    let folder = std::env::temp_dir().join(format!("renew-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis()));
    for (what, test) in [("works", works as fn(&Path, &[u8])), ("falls back", falls_back), ("nothing there yet", nothing_there_yet), ("refuses", refuses)] {
        // A folder of its own: a program from the one before may still be on its way out, and Windows keeps its file until then.
        let own_folder = folder.join(what);
        fs::create_dir_all(&own_folder).unwrap();
        test(&own_folder, &own);
        println!("{what}: ok");
    }
    let _ = fs::remove_dir_all(&folder);
}

/// What a version does, by its last line.
fn act(own: &[u8]) {
    let last = String::from_utf8_lossy(&own[own.len() - 40..]).rsplit(MARK).next().unwrap().trim().to_owned();
    let exe = std::env::current_exe().unwrap();
    let settings = exe.with_file_name("data").join("settings.json");
    match last.as_str() {
        "stops" => std::process::exit(3),
        "spoils" => {
            fs::write(settings, "spoilt").unwrap();
            std::process::exit(0)
        }
        "hangs" => {
            fs::write(settings.with_file_name("awake.txt"), "").unwrap();
            std::thread::sleep(Duration::from_secs(300))
        }
        _ => {
            assert!(std::env::args().any(|arg| arg == "--renewed"));
            fs::write(exe.with_file_name("ran.txt"), &last).unwrap();
            started(&name());
        }
    }
}

fn made(own: &[u8], like: &str) -> Vec<u8> {
    [own, format!("{MARK}{like}").as_bytes(), &b" ".repeat(40 - MARK.len() - like.len())].concat()
}

fn app(folder: &Path) -> App {
    let data = folder.join("data");
    fs::create_dir_all(&data).unwrap();
    App { name: name(), repo: "nobody/nothing".into(), exe: folder.join("Made up.exe"), data, files: vec!["settings.json".into(), "missing.json".into(), "kept/latest.dat".into()] }
}

fn release(program: &[u8]) -> Release {
    Release::of(Version(0, 2, 0), program).unwrap()
}

/// Puts it there, and says what came of it and how often room was made and taken back.
fn go(app: &App, folder: &Path, program: &[u8], start: Start) -> (Result<(), String>, i32, i32) {
    let file = folder.join("waiting.exe");
    fs::write(&file, program).unwrap();
    let (aside, back) = (Cell::new(0), Cell::new(0));
    let place = Place { start, aside: &|| { aside.set(aside.get() + 1); Ok(()) }, back: &|| back.set(back.get() + 1) };
    let went = put(app, &release(program), &file, &place);
    (went, aside.get(), back.get())
}

fn names(folder: &Path) -> Vec<String> {
    let mut all: Vec<_> = fs::read_dir(folder).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    all.sort();
    all
}

fn works(folder: &Path, own: &[u8]) {
    let app = app(folder);
    let (old, new) = (made(own, "old"), made(own, "new"));
    fs::create_dir(app.data.join("kept")).unwrap();
    fs::write(app.data.join("kept/latest.dat"), "in a folder").unwrap();
    fs::write(&app.exe, &old).unwrap();
    fs::write(app.data.join("settings.json"), "mine").unwrap();
    // The old one runs all the while, as it does when it puts the new one there itself.
    let asleep = folder.join("asleep.exe");
    fs::write(&asleep, made(own, "hangs")).unwrap();
    fs::rename(&asleep, &app.exe).unwrap();
    let old = made(own, "hangs");
    let mut running = std::process::Command::new(&app.exe).arg("--minimized").spawn().unwrap();
    // It finds out what it's like from its own file, which is another one's as soon as it's replaced.
    let since = Instant::now();
    while !app.data.join("awake.txt").exists() {
        assert!(since.elapsed() < Duration::from_secs(60), "the old one never started");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(go(&app, folder, &new, Start::Quietly), (Ok(()), 1, 0));
    assert!(running.try_wait().unwrap().is_none(), "it's for the old one itself to go");
    assert!(fs::read(&app.exe).unwrap() == new);
    assert!(fs::read(folder.join("Made up (previous).exe")).unwrap() == old);
    assert_eq!(fs::read_to_string(app.data.join("previous").join("settings.json")).unwrap(), "mine");
    assert_eq!(fs::read_to_string(app.data.join("previous/kept/latest.dat")).unwrap(), "in a folder");
    assert_eq!(fs::read_to_string(folder.join("ran.txt")).unwrap(), "new");
    assert_eq!(names(folder), ["Made up (previous).exe", "Made up.exe", "data", "ran.txt"]);
    running.kill().unwrap();
    running.wait().unwrap();
    // And once more, over the copies from last time.
    fs::write(app.data.join("settings.json"), "mine, later").unwrap();
    assert_eq!(go(&app, folder, &made(own, "newer"), Start::Quietly).0, Ok(()));
    assert!(fs::read(folder.join("Made up (previous).exe")).unwrap() == new);
    assert_eq!(fs::read_to_string(app.data.join("previous").join("settings.json")).unwrap(), "mine, later");
}

fn falls_back(folder: &Path, own: &[u8]) {
    let app = app(folder);
    let old = made(own, "old");
    fs::write(&app.exe, &old).unwrap();
    fs::write(app.data.join("settings.json"), "mine").unwrap();
    // The one from before the last update is still there afterwards too.
    fs::write(folder.join("Made up (previous).exe"), "older").unwrap();
    for bad in ["stops", "spoils", "hangs"] {
        let since = Instant::now();
        let (went, aside, back) = go(&app, folder, &made(own, bad), Start::Quietly);
        assert_eq!(went.unwrap_err(), "It didn’t start. The old one is back", "{bad}");
        assert_eq!((aside, back), (1, 1));
        assert!(bad == "hangs" || since.elapsed() < Duration::from_secs(30), "it's not waited for once it's gone");
        assert!(fs::read(&app.exe).unwrap() == old);
        assert_eq!(fs::read_to_string(app.data.join("settings.json")).unwrap(), "mine");
        assert_eq!(names(folder), ["Made up (previous).exe", "Made up.exe", "data", "waiting.exe"]);
        assert_eq!(fs::read(folder.join("Made up (previous).exe")).unwrap(), b"older");
    }
    // Not even a program.
    let (went, ..) = go(&app, folder, b"MZ nothing", Start::Quietly);
    assert!(went.is_err() && fs::read(&app.exe).unwrap() == old);
}

fn nothing_there_yet(folder: &Path, own: &[u8]) {
    let mut app = app(folder);
    app.exe = folder.join("new folder").join("Made up.exe");
    let new = made(own, "new");
    assert_eq!(go(&app, folder, &new, Start::Not).0, Ok(()));
    assert!(fs::read(&app.exe).unwrap() == new);
    assert_eq!(names(&folder.join("new folder")), ["Made up.exe"]);
    // One that doesn't start leaves nothing behind.
    fs::remove_file(&app.exe).unwrap();
    assert_eq!(go(&app, folder, &made(own, "stops"), Start::Quietly).0, Err("It didn’t start".into()), "there's no old one");
    assert!(names(&folder.join("new folder")).is_empty());
}

fn refuses(folder: &Path, own: &[u8]) {
    let app = app(folder);
    let (old, new) = (made(own, "old"), made(own, "new"));
    fs::write(&app.exe, &old).unwrap();
    let file = folder.join("waiting.exe");
    let untouched = || {
        assert!(fs::read(&app.exe).unwrap() == old);
        assert_eq!(names(folder), ["Made up.exe", "data", "waiting.exe"]);
    };
    let never = Place { start: Start::Quietly, aside: &|| panic!("nobody has to make room for that"), back: &|| {} };
    // Changed after it was got.
    fs::write(&file, made(own, "nex")).unwrap();
    assert!(put(&app, &release(&new), &file, &never).is_err());
    untouched();
    // Whoever runs doesn't want to go.
    fs::write(&file, &new).unwrap();
    let busy = Place { start: Start::Quietly, aside: &|| Err("busy".into()), back: &|| panic!("it never left") };
    assert_eq!(put(&app, &release(&new), &file, &busy), Err("busy".into()));
    untouched();
    // Someone else is at it already.
    let both = Place { start: Start::Not, aside: &|| Err(put(&app, &release(&new), &file, &never).unwrap_err()), back: &|| {} };
    assert!(put(&app, &release(&new), &file, &both).unwrap_err().contains("already"));
    untouched();
}
