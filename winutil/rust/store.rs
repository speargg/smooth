use super::*;
use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::Security::Cryptography::*;
use windows_sys::Win32::System::SystemInformation::GetLocalTime;

pub const MAX: usize = 40 * 1024 * 1024;
const PART: usize = 256 * 1024;
const LIMIT: u64 = 128 * 1024 * 1024;
#[derive(Clone, Debug)]
pub struct Item {
    pub path: PathBuf,
    pub kind: u32,
    pub date: String,
    pub bytes: u64,
}
#[cfg(test)]
pub fn dir() -> PathBuf {
    std::env::temp_dir().join(format!("WinUtil-history-test-{}", std::process::id()))
}
#[cfg(not(test))]
pub static DIRECTORY: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
#[cfg(not(test))]
pub fn dir() -> PathBuf {
    DIRECTORY.get().expect("WinUtil initialized the profile").clone()
}
fn crypt(data: &[u8], seal: bool) -> io::Result<Vec<u8>> {
    unsafe {
        let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as _ };
        let mut out = CRYPT_INTEGER_BLOB::default();
        let ok = if seal {
            CryptProtectData(&input, null(), null(), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
        } else {
            CryptUnprotectData(&input, null_mut(), null(), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        let bytes = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(out.pbData as _);
        Ok(bytes)
    }
}
fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}
pub fn entries(root: &Path) -> Vec<Item> {
    let mut items = vec![];
    for file in fs::read_dir(root).into_iter().flatten().flatten() {
        let path = file.path();
        if path.extension().is_none_or(|s| s != "clip") {
            continue;
        }
        let Some(name) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let fields: Vec<_> = name.split('_').collect();
        if fields.len() != 3 || fields[0].parse::<u128>().is_err() || fields[1].len() != 14 || !fields[1].bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let Ok(kind @ (1..=4)) = fields[2].parse() else {
            continue;
        };
        let Ok(meta) = file.metadata() else { continue };
        if !meta.is_file() || meta.is_symlink() {
            continue;
        }
        let d = fields[1];
        let date = format!("{}-{}-{}  {}:{}:{}", &d[..4], &d[4..6], &d[6..8], &d[8..10], &d[10..12], &d[12..]);
        items.push(Item { path, kind, date, bytes: meta.len() });
    }
    items.sort_by(|a, b| b.path.cmp(&a.path));
    items
}
pub fn prune(items: &[Item]) -> io::Result<()> {
    let mut total = 0u64;
    for (index, item) in items.iter().enumerate() {
        total = total.saturating_add(item.bytes);
        if index >= 300 || total > LIMIT {
            fs::remove_file(&item.path)?
        }
    }
    Ok(())
}
pub fn save(root: &Path, kind: u32, data: &[u8]) -> io::Result<()> {
    if data.is_empty() || data.len() > MAX {
        return Err(invalid());
    }
    fs::create_dir_all(root)?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_err(|_| invalid())?.as_nanos();
    let mut t = SYSTEMTIME::default();
    unsafe { GetLocalTime(&mut t) };
    let path = root.join(format!("{now:020}_{:04}{:02}{:02}{:02}{:02}{:02}_{kind}.clip", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond));
    let tmp = root.join("writing.tmp");
    let mut f = fs::File::create(&tmp)?;
    f.write_all(&(data.len() as u32).to_le_bytes())?;
    for chunk in data.chunks(PART) {
        let blob = crypt(chunk, true)?;
        f.write_all(&(blob.len() as u32).to_le_bytes())?;
        f.write_all(&blob)?;
    }
    drop(f);
    fs::rename(tmp, path)?;
    prune(&entries(root))
}
fn number(f: &mut fs::File) -> io::Result<usize> {
    let mut n = [0; 4];
    f.read_exact(&mut n)?;
    Ok(u32::from_le_bytes(n) as usize)
}
impl Item {
    pub fn read(&self, limit: usize) -> io::Result<Vec<u8>> {
        let mut data = Vec::new();
        self.stream(limit, |_, part| data.extend_from_slice(part))?;
        Ok(data)
    }
    pub fn size(&self) -> io::Result<usize> {
        let size = number(&mut fs::File::open(&self.path)?)?;
        if !(1..=MAX).contains(&size) {
            return Err(invalid());
        }
        Ok(size)
    }
    pub fn stream(&self, limit: usize, mut visit: impl FnMut(usize, &[u8])) -> io::Result<()> {
        let mut f = fs::File::open(&self.path)?;
        let size = number(&mut f)?;
        if !(1..=MAX).contains(&size) {
            return Err(invalid());
        }
        let mut pos = 0;
        while pos < size.min(limit) {
            let n = number(&mut f)?;
            if n > PART + 4096 || n == 0 {
                return Err(invalid());
            }
            let mut buf = vec![0; n];
            f.read_exact(&mut buf)?;
            let part = crypt(&buf, false)?;
            if part.len() != (size - pos).min(PART) {
                return Err(invalid());
            }
            visit(pos, &part[..part.len().min(limit - pos)]);
            pos += part.len();
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roundtrip() {
        let root = std::env::temp_dir().join(format!("WinUtil-test-{}", std::process::id()));
        let data = vec![42; PART + 19];
        save(&root, 2, &data).unwrap();
        let item = entries(&root).remove(0);
        assert_eq!(item.read(MAX).unwrap(), data);
        assert_eq!(item.read(15).unwrap(), vec![42; 15]);
        let mut damaged = fs::read(&item.path).unwrap();
        *damaged.last_mut().unwrap() ^= 1;
        fs::write(&item.path, damaged).unwrap();
        assert!(item.read(MAX).is_err());
        fs::remove_file(item.path).unwrap();
        fs::remove_dir(root).unwrap();
    }
}

#[test]
fn retention_and_order() {
    let root = std::env::temp_dir().join(format!("WinUtil-cap-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    for n in 0..301 {
        fs::write(root.join(format!("{n:020}_20261223010000_1.clip")), []).unwrap();
    }
    let items = entries(&root);
    assert_eq!(items.len(), 301);
    assert!(items[0].path.file_name().unwrap().to_string_lossy().starts_with("00000000000000000300_"));
    prune(&items).unwrap();
    let mut remaining = entries(&root);
    assert_eq!(remaining.len(), 300);
    remaining[0].bytes = LIMIT;
    remaining[1].bytes = 1;
    prune(&remaining).unwrap();
    assert_eq!(entries(&root).len(), 1);
    fs::remove_file(&remaining[0].path).unwrap();
    fs::remove_dir(root).unwrap()
}

#[test]
fn streamed_rgb_preview() {
    let root = std::env::temp_dir().join(format!("WinUtil-preview-test-{}", std::process::id()));
    let mut data = vec![0; 40 + 600 * 300 * 3];
    data[0] = 40;
    data[4..8].copy_from_slice(&600i32.to_le_bytes());
    data[8..12].copy_from_slice(&(-300i32).to_le_bytes());
    data[12] = 1;
    data[14] = 24;
    for (n, v) in data[40..].iter_mut().enumerate() {
        *v = n as u8
    }
    save(&root, clip::IMAGE, &data).unwrap();
    let i = entries(&root).remove(0);
    let scaled = clip::preview(&i).unwrap();
    assert_eq!(clip::dib(&scaled), Some((600, 300, 40)));
    for (src, dst) in data[40..].as_chunks::<3>().0.iter().zip(scaled[40..].as_chunks::<4>().0.iter()) {
        assert_eq!(src, &dst[..3])
    }
    fs::remove_file(i.path).unwrap();
    fs::remove_dir(root).unwrap()
}
