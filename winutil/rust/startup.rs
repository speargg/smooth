use std::{ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf};
use windows::Win32::UI::Shell::{SHGetFolderPathW, CSIDL_FLAG_CREATE};
pub fn directory() -> PathBuf {
    use windows::Win32::UI::Shell::CSIDL_LOCAL_APPDATA;
    let mut dir = [0u16; 260];
    if unsafe { SHGetFolderPathW(None, (CSIDL_LOCAL_APPDATA | CSIDL_FLAG_CREATE) as _, None, 0, &mut dir) }.is_ok() {
        let n = dir.iter().position(|v| *v == 0).unwrap_or(dir.len());
        let base = PathBuf::from(OsString::from_wide(&dir[..n])).join("WinUtil");
        let _ = std::fs::create_dir_all(&base);
        return base;
    }
    std::env::current_exe().ok().and_then(|p| p.parent().map(PathBuf::from)).unwrap_or_default()
}
