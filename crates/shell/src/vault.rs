//! Stash owns its UI, encryption, key lifetime and clipboard. No IPC with secrets.
use std::fs::{self, OpenOptions};
use std::io::{self, Read};
use std::os::windows::fs::OpenOptionsExt;
use std::process::Command;

static PROGRAM: &[u8] = include_bytes!(env!("SMOOTH_STASH_EXE"));
pub fn open((x, y): (i32, i32), section: u8) -> io::Result<()> {
    let dir = smooth_platform::util::data_dir().join("Tools").join("Stash").join(smooth_platform::util::sha256(PROGRAM));
    fs::create_dir_all(&dir)?;
    let path = dir.join("Stash.exe");
    if !path.try_exists()? {
        smooth_core::store::write_atomic(&path, PROGRAM)?;
    }
    // Deny writes and replacement until CreateProcess has opened this exact image.
    let mut file = OpenOptions::new().read(true).share_mode(1).open(&path)?;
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
    Command::new(&path).arg(format!("--smooth={x},{y}")).arg(section.to_string()).current_dir(&dir).env_remove("STORE_DIR").spawn()?;
    Ok(())
}
#[test]
fn vault_is_embedded() {
    assert!(PROGRAM.starts_with(b"MZ") && PROGRAM.len() > 1_000_000);
}
