use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write},
    os::windows::{ffi::OsStrExt, fs::OpenOptionsExt},
    path::{Path, PathBuf},
};
use windows::Win32::System::WinRT::*;
use windows_sys::Win32::{Storage::FileSystem::*, System::SystemInformation::GetTickCount64};
fn path_wide(p: &Path) -> Vec<u16> {
    p.as_os_str().encode_wide().chain([0]).collect()
}
pub(crate) struct Apartment;
impl Apartment {
    pub(crate) fn enter(worker: bool) -> Option<Self> {
        unsafe {
            // The test harness has no GUI apartment. Keep COM alive across test
            // threads for windows-rs process-wide agile activation factories.
            #[cfg(test)]
            {
                static START: std::sync::Once = std::sync::Once::new();
                START.call_once(|| {
                    windows::Win32::System::Com::CoIncrementMTAUsage().unwrap();
                });
            }
            RoInitialize(if worker { RO_INIT_MULTITHREADED } else { RO_INIT_SINGLETHREADED }).ok().map(|_| Self)
        }
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { RoUninitialize() }
    }
}

struct PendingFile(PathBuf);
impl Drop for PendingFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}
// Use a fresh, exclusively opened file beside the destination. Replacing with
// MoveFileEx keeps the old settings intact if writing or syncing fails.
fn temporary(path: &Path) -> io::Result<(PendingFile, File)> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?
    }
    let mut name = path.as_os_str().to_os_string();
    name.push(format!(".{}-{}.tmp", std::process::id(), unsafe { GetTickCount64() }));
    let tmp = PathBuf::from(name);
    let file = OpenOptions::new().create_new(true).read(true).write(true).share_mode(0).open(&tmp)?;
    Ok((PendingFile(tmp), file))
}
fn commit(tmp: PendingFile, file: File, path: &Path) -> io::Result<()> {
    file.sync_all()?;
    drop(file);
    if unsafe { MoveFileExW(path_wide(&tmp.0).as_ptr(), path_wide(path).as_ptr(), MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
pub(crate) fn atomic_write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let (tmp, mut file) = temporary(path)?;
    file.write_all(bytes)?;
    commit(tmp, file, path)
}
