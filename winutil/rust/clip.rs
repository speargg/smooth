use super::*;
use std::io;
use windows_sys::Win32::System::{DataExchange::*, Memory::*};

pub const TEXT: u32 = 1;
pub const IMAGE: u32 = 2;
pub const FILES: u32 = 3;
pub const PNG: u32 = 4;
unsafe fn format(kind: u32) -> u32 {
    match kind {
        TEXT => 13,
        IMAGE => 8,
        FILES => 15,
        _ => RegisterClipboardFormatW(w!("PNG")),
    }
}
struct Clipboard;
impl Drop for Clipboard {
    fn drop(&mut self) {
        unsafe {
            CloseClipboard();
        }
    }
}
struct Lock(HGLOBAL);
impl Drop for Lock {
    fn drop(&mut self) {
        unsafe {
            GlobalUnlock(self.0);
        }
    }
}
unsafe fn protected() -> bool {
    for name in [w!("ExcludeClipboardContentFromMonitorProcessing"), w!("CanIncludeInClipboardHistory"), w!("Clipboard Viewer Ignore"), w!("application/x-keepassxc-clipboard")] {
        let id = RegisterClipboardFormatW(name);
        if id != 0 && IsClipboardFormatAvailable(id) != 0 {
            return true;
        }
    }
    false
}
pub unsafe fn capture(hwnd: HWND) -> io::Result<bool> {
    if GetClipboardOwner() == hwnd {
        return Ok(false);
    }
    if OpenClipboard(hwnd) == 0 {
        return Err(io::ErrorKind::WouldBlock.into());
    }
    let _close = Clipboard;
    if protected() {
        return Ok(false);
    }
    for kind in [FILES, IMAGE, PNG, TEXT] {
        let fmt = format(kind);
        if fmt == 0 || IsClipboardFormatAvailable(fmt) == 0 {
            continue;
        }
        let handle = GetClipboardData(fmt);
        if handle.is_null() {
            continue;
        }
        let len = GlobalSize(handle);
        if len == 0 || len > store::MAX {
            continue;
        }
        let ptr = GlobalLock(handle);
        if ptr.is_null() {
            continue;
        }
        let _unlock = Lock(handle);
        let bytes = std::slice::from_raw_parts(ptr as *const u8, len);
        let bytes = if kind == TEXT {
            let Some(end) = bytes.as_chunks::<2>().0.iter().position(|v| *v == [0, 0]) else {
                continue;
            };
            if end == 0 {
                continue;
            }
            &bytes[..end * 2 + 2]
        } else {
            bytes
        };
        store::save(&store::dir(), kind, bytes)?;
        return Ok(true);
    }
    Ok(false)
}
pub unsafe fn restore(hwnd: HWND, item: &store::Item) -> io::Result<()> {
    let size = item.size()?;
    let fmt = format(item.kind);
    let h = GlobalAlloc(GMEM_MOVEABLE, size);
    let p = GlobalLock(h);
    if p.is_null() {
        GlobalFree(h);
        return Err(io::Error::last_os_error());
    }
    let mut filled = 0;
    let result = item.stream(size, |pos, part| {
        std::ptr::copy_nonoverlapping(part.as_ptr(), (p as *mut u8).add(pos), part.len());
        filled += part.len();
    });
    GlobalUnlock(h);
    if result.is_err() || filled != size || fmt == 0 || OpenClipboard(hwnd) == 0 {
        GlobalFree(h);
        return Err(io::Error::other("Could not restore clipboard"));
    }
    let _close = Clipboard;
    if EmptyClipboard() == 0 || SetClipboardData(fmt, h).is_null() {
        GlobalFree(h);
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
pub fn description(item: &store::Item, full: bool) -> String {
    match item.kind {
        TEXT => item
            .read(if full { 128 * 1024 } else { 192 })
            .map(|buf| {
                let s: Vec<_> = buf.as_chunks::<2>().0.iter().map(|p| u16::from_le_bytes([p[0], p[1]])).take_while(|&v| v != 0).collect();
                String::from_utf16_lossy(&s)
            })
            .unwrap_or_else(|_| "Unavailable".into()),
        FILES => item.read(if full { 128 * 1024 } else { 2048 }).ok().and_then(|b| file_names(&b, full)).unwrap_or_else(|| "Files".into()),
        _ => format!("{}  ·  {:.1} MB", if item.kind == PNG { "PNG image" } else { "Image" }, item.bytes as f64 / 1048576.),
    }
}
// Only pass validated, uncompressed true-colour DIBs to the preview renderer.
pub fn dib(b: &[u8]) -> Option<(i32, i32, usize)> {
    dib_header(b, b.len())
}
fn dib_header(b: &[u8], len: usize) -> Option<(i32, i32, usize)> {
    let int = |i: usize| i32::from_le_bytes(b[i..i + 4].try_into().unwrap());
    if b.len() < 40 {
        return None;
    }
    let (header, width, height) = (int(0), int(4), int(8).checked_abs()?);
    let bits = u16::from_le_bytes([b[14], b[15]]);
    if !matches!(header, 40 | 108 | 124) || !matches!(bits, 24 | 32) || b[12..14] != [1, 0] || int(16) != 0 || int(32) != 0 || !(1..=32768).contains(&width) || !(1..=32768).contains(&height) {
        return None;
    }
    let stride = (width as usize * bits as usize).div_ceil(32) * 4;
    (header as usize + stride * height as usize <= len).then_some((width, height, header as usize))
}
#[test]
fn dib_bounds() {
    let mut b = [0u8; 44];
    b[0] = 40;
    b[4] = 1;
    b[8] = 1;
    b[12] = 1;
    b[14] = 32;
    assert_eq!(dib(&b), Some((1, 1, 40)));
    assert!(dib(&b[..43]).is_none());
    b[16] = 1;
    assert!(dib(&b).is_none());
}

// Sample in storage order and retain the original orientation. Even a 4K
// screenshot needs only the thumbnail and one decrypted chunk at a time.
pub fn preview(item: &store::Item) -> Option<Vec<u8>> {
    let header = item.read(124).ok()?;
    let (width, height, offset) = dib_header(&header, store::MAX)?;
    let (w, h) = (width as usize, height as usize);
    let bytes = header[14] as usize / 8;
    let stride = (w * bytes).div_ceil(4) * 4;
    let ratio = (720. / w as f64).min(540. / h as f64).min(1.);
    let x = ((w as f64 * ratio) as usize).max(1);
    let y = ((h as f64 * ratio) as usize).max(1);
    let mut out = vec![0u8; 40 + x * y * 4];
    out[0] = 40;
    out[4..8].copy_from_slice(&(x as i32).to_le_bytes());
    let sign = if header[11] & 128 == 0 { 1 } else { -1 };
    out[8..12].copy_from_slice(&(sign * y as i32).to_le_bytes());
    out[12] = 1;
    out[14] = 32;
    let mut pixel = 0;
    let mut end = 0;
    item.stream(store::MAX, |pos, part| {
        end = pos + part.len();
        while pixel < x * y {
            let at = offset + (pixel / x * h / y) * stride + (pixel % x * w / x) * bytes;
            if at >= end {
                break;
            }
            let start = at.max(pos);
            let stop = (at + 3).min(end);
            let dest = 40 + pixel * 4 + start - at;
            out[dest..dest + stop - start].copy_from_slice(&part[start - pos..stop - pos]);
            if stop < at + 3 {
                break;
            }
            pixel += 1;
        }
    })
    .ok()?;
    (end >= offset + stride * h && pixel == x * y).then_some(out)
}

// CF_HDROP starts with a DROPFILES header followed by a double-NUL path list.
// Do not pass an untrusted offset to a shell API or open any of the paths.
fn file_names(data: &[u8], full: bool) -> Option<String> {
    let offset = u32::from_le_bytes(data.get(..4)?.try_into().ok()?) as usize;
    if offset < 20 {
        return None;
    }
    let paths = data.get(offset..)?;
    let names = if data[16..20] != [0; 4] {
        let units: Vec<_> = paths.as_chunks::<2>().0.iter().map(|p| u16::from_le_bytes([p[0], p[1]])).collect();
        String::from_utf16_lossy(&units)
    } else {
        String::from_utf8_lossy(paths).into_owned()
    };
    let list = names.split('\0').take_while(|s| !s.is_empty()).take(if full { 100 } else { 1 }).collect::<Vec<_>>();
    (!list.is_empty()).then(|| list.join("\r\n"))
}
#[test]
fn files() {
    let mut buf = vec![0; 20];
    buf[0] = 20;
    buf[16] = 1;
    buf.extend("A\0B\0\0".encode_utf16().flat_map(u16::to_le_bytes));
    assert_eq!(file_names(&buf, true).unwrap(), "A\r\nB");
    buf[0] = 254;
    assert_eq!(file_names(&buf, true), None);
}
