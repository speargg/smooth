use anyhow::{ensure, Result};
use std::path::{Path, PathBuf};

pub fn reveal(file: &Path) -> Result<()> {
    #[cfg(windows)]
    let mut c = crate::setup::command(&PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into())).join("explorer.exe"));
    #[cfg(windows)]
    c.arg("/select,").arg(file);
    #[cfg(target_os = "macos")]
    let mut c = {
        let mut c = std::process::Command::new("/usr/bin/open");
        c.arg("-R").arg(file);
        c
    };
    #[cfg(target_os = "linux")]
    let mut c = {
        let mut c = std::process::Command::new("xdg-open");
        c.arg(file.parent().unwrap());
        c
    };
    let mut child = c.spawn()?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}
#[cfg(windows)]
fn drop_files(files: &[PathBuf]) -> Result<Vec<u16>> {
    use std::os::windows::ffi::OsStrExt;
    // DROPFILES with offset 20, zero point, fNC false and fWide true, then a double-NUL-terminated list.
    let mut data = vec![20, 0, 0, 0, 0, 0, 0, 0, 1, 0];
    for file in files {
        let wide: Vec<_> = file.as_os_str().encode_wide().collect();
        ensure!(file.is_absolute() && !wide.contains(&0), "Invalid clipboard path");
        data.extend(wide);
        data.push(0);
    }
    data.push(0);
    Ok(data)
}
#[cfg(windows)]
/// # Safety
/// The owner must be a live window on the calling thread.
pub unsafe fn copy(owner: windows_sys::Win32::Foundation::HWND, files: &[PathBuf]) -> Result<usize> {
    use windows_sys::Win32::{
        Foundation::GlobalFree,
        System::{DataExchange::*, Memory::*},
    };
    const CF_HDROP: u32 = 15;
    let data = drop_files(files)?;
    let bytes = std::mem::size_of_val(data.as_slice());
    // SAFETY: the movable allocation is exactly as large as data and stays locked during
    // the copy. Ownership transfers to Windows only on successful SetClipboardData.
    unsafe {
        let mem = GlobalAlloc(GMEM_MOVEABLE, bytes);
        ensure!(!mem.is_null(), "Clipboard allocation failed");
        let dst = GlobalLock(mem);
        if dst.is_null() {
            GlobalFree(mem);
            anyhow::bail!("Cannot lock clipboard memory")
        }
        std::ptr::copy_nonoverlapping(data.as_ptr(), dst.cast::<u16>(), data.len());
        GlobalUnlock(mem);
        let mut ok = false;
        for _ in 0..10 {
            if OpenClipboard(owner) != 0 {
                ok = EmptyClipboard() != 0 && !SetClipboardData(CF_HDROP, mem).is_null();
                CloseClipboard();
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        if !ok {
            GlobalFree(mem);
            anyhow::bail!("The clipboard is busy. Please try again.")
        }
    }
    Ok(files.len())
}
