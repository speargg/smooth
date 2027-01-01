//! Stash owns its UI, encryption, key lifetime and clipboard. No IPC with secrets.
use std::fs::{self, OpenOptions};
use std::io::{self, Read};
use std::os::windows::fs::OpenOptionsExt;
use std::process::Command;

static PROGRAM: &[u8] = include_bytes!(env!("SMOOTH_STASH_EXE"));
// Publish only the WinUtil content rectangle. Stash owns rendering, focus, clipboard
// and capture protection. The host never receives a vault key or rendered pixels.
pub fn set_slot(input: isize, bounds: Option<(i32, i32, i32, i32)>) {
    use windows::core::w;
    use windows::Win32::Foundation::{HANDLE, HWND};
    use windows::Win32::UI::WindowsAndMessaging::{RemovePropW, SetPropW};
    let hwnd = HWND(input as _);
    unsafe {
        if let Some((x, y, w, h)) = bounds {
            let pair = |a: i32, b: i32| HANDLE(((((a as u32 as u64) << 32) | b as u32 as u64).wrapping_add(1)) as _);
            let _ = SetPropW(hwnd, w!("Smooth.Stash.Origin"), Some(pair(x, y)));
            let _ = SetPropW(hwnd, w!("Smooth.Stash.Size"), Some(pair(w, h)));
        } else {
            let _ = RemovePropW(hwnd, w!("Smooth.Stash.Size"));
            let _ = RemovePropW(hwnd, w!("Smooth.Stash.Origin"));
        }
    }
}

use std::path::{Path, PathBuf};

fn image() -> io::Result<PathBuf> {
    let digest = smooth_platform::util::sha256(PROGRAM);
    if digest.len() != 64 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(smooth_platform::util::data_dir().join("Tools").join("Stash").join(digest).join("Stash.exe"))
}

fn managed(entry: &str, root: &Path) -> bool {
    let Some(old) = entry.strip_prefix('"').and_then(|v| v.strip_suffix("\" --minimized")) else { return false };
    let old = Path::new(old);
    old.file_name().is_some_and(|name| name == "Stash.exe")
        && old.parent().is_some_and(|dir| dir.parent() == Some(root) && dir.file_name().and_then(|v| v.to_str()).is_some_and(|hash| hash.len() == 64 && hash.bytes().all(|v| v.is_ascii_hexdigit())))
}

pub fn updated_startup(entry: &str) -> Option<String> {
    let path = image().ok()?;
    let new = format!("\"{}\" --minimized", path.display());
    if entry == new || !managed(entry, path.parent()?.parent()?) {
        return None;
    }
    let _verified = prepare(&path).ok()?;
    Some(new)
}

fn prepare(path: &Path) -> io::Result<fs::File> {
    let dir = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    fs::create_dir_all(dir)?;
    if !path.try_exists()? {
        smooth_core::store::write_atomic(path, PROGRAM)?;
    }
    // Deny writes and replacement until CreateProcess has opened this exact image.
    let mut file = OpenOptions::new().read(true).share_mode(1).open(path)?;
    if file.metadata()?.len() != PROGRAM.len() as u64 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut chunk = [0; 65536];
    for expected in PROGRAM.chunks(chunk.len()) {
        file.read_exact(&mut chunk[..expected.len()])?;
        if expected != &chunk[..expected.len()] {
            return Err(io::ErrorKind::InvalidData.into());
        }
    }
    Ok(file)
}

pub fn open((x, y): (i32, i32), section: u8, host: isize) -> io::Result<()> {
    let path = image()?;
    let _verified = prepare(&path)?;
    let dir = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    Command::new(&path).arg(format!("--smooth={x},{y}")).arg(section.to_string()).arg(host.to_string()).current_dir(dir).env_remove("STORE_DIR").spawn()?;
    Ok(())
}
#[test]
fn startup_only_migrates_embedded_stash() {
    let root = Path::new("Tools").join("Stash");
    let path = root.join("a".repeat(64)).join("Stash.exe");
    let entry = format!("\"{}\" --minimized", path.display());
    assert!(managed(&entry, &root));
    assert!(!managed(&entry, Path::new("Other")));
    assert!(!managed(&entry.replace("--minimized", "--custom"), &root));
    assert!(!managed(&entry.replace("Stash.exe", "Other.exe"), &root));
}
#[test]
fn vault_is_embedded() {
    assert!(PROGRAM.starts_with(b"MZ") && PROGRAM.len() > 1_000_000);
}
