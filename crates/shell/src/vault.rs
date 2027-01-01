//! Smooth's in-process vault. Only screen geometry crosses the UI boundary.
use std::fs;
use std::io;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};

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

fn legacy_dir() -> PathBuf {
    smooth_platform::util::data_dir().join("Tools").join("Stash")
}

pub fn old_startup(entry: &str) -> bool {
    managed(entry, &legacy_dir())
}

fn managed(entry: &str, root: &Path) -> bool {
    let Some(old) = entry.strip_prefix('"').and_then(|v| v.strip_suffix("\" --minimized")) else { return false };
    let old = Path::new(old);
    old.file_name().is_some_and(|name| name == "Stash.exe")
        && old.parent().is_some_and(|dir| dir.parent() == Some(root) && dir.file_name().and_then(|v| v.to_str()).is_some_and(|hash| hash.len() == 64 && hash.bytes().all(|v| v.is_ascii_hexdigit())))
}

fn regular(path: &Path, directory: bool) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.file_attributes() & 0x400 == 0 && if directory { m.is_dir() } else { m.is_file() && m.len() <= 128 * 1024 * 1024 })
}

fn cleanup(root: &Path) {
    if !root.parent().is_some_and(|p| regular(p, true)) || !regular(root, true) {
        return;
    }
    let Ok(entries) = fs::read_dir(root) else { return };
    for entry in entries.flatten() {
        let dir = entry.path();
        let image = dir.join("Stash.exe");
        let Some(hash) = dir.file_name().and_then(|v| v.to_str()) else { continue };
        if hash.len() != 64 || !hash.bytes().all(|v| v.is_ascii_hexdigit()) || !regular(&dir, true) || !regular(&image, false) {
            continue;
        }
        let Ok(bytes) = fs::read(&image) else { continue };
        if bytes.starts_with(b"MZ") && smooth_platform::util::sha256(&bytes).eq_ignore_ascii_case(hash) && fs::remove_file(image).is_ok() {
            let _ = fs::remove_dir(dir);
        }
    }
    let _ = fs::remove_dir(root);
}

pub fn migrate() -> bool {
    let root = legacy_dir();
    if !smooth_vault::retire(&root) {
        return false;
    }
    cleanup(&root);
    true
}

pub fn open(point: (i32, i32), section: u8, host: isize) -> io::Result<()> {
    if !smooth_vault::integrated() && !migrate() {
        return Err(io::Error::other("Save pending changes in the old vault first"));
    }
    smooth_vault::open(point, section, host).map_err(io::Error::other)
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
fn removes_only_verified_legacy_images() {
    let root = std::env::temp_dir().join(format!("smooth-retire-{}", std::process::id()));
    let bytes = b"MZfixture";
    let dir = root.join(smooth_platform::util::sha256(bytes));
    fs::create_dir_all(&dir).unwrap();
    let exe = dir.join("Stash.exe");
    let other = dir.join("keep.txt");
    fs::write(&other, b"keep").unwrap();
    fs::write(&exe, b"MZother").unwrap();
    cleanup(&root);
    assert!(exe.exists());
    fs::write(&exe, bytes).unwrap();
    cleanup(&root);
    assert!(!exe.exists() && other.exists());
    fs::remove_file(other).unwrap();
    fs::remove_dir(dir).unwrap();
    fs::remove_dir(root).unwrap();
}
