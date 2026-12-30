//! Top-down BGRA surfaces and WIC. Rows are converted in small batches to
//! avoid making another full-frame BGR image for PNG and JPEG.
use super::*;
use std::io::Write;
use windows::core::{Error, Result as WicResult, PWSTR};
use windows::Win32::{
    Graphics::Imaging::*,
    System::{
        Com::{CoCreateInstance, StructuredStorage::*, CLSCTX_INPROC_SERVER, STATFLAG_NONAME, STATSTG},
        Variant::VARIANT,
    },
};
use windows_sys::Win32::System::{DataExchange::*, Memory::*};
#[derive(Default)]
pub(super) struct Surface {
    pub dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u32,
    pub w: i32,
    pub h: i32,
}
impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            if !self.old.is_null() {
                SelectObject(self.dc, self.old);
            }
            if !self.bitmap.is_null() {
                DeleteObject(self.bitmap);
            }
            if !self.dc.is_null() {
                DeleteDC(self.dc);
            }
        }
    }
}
fn header(w: i32, h: i32) -> BITMAPINFOHEADER {
    BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: w,
        biHeight: -h,
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB,
        biSizeImage: (w as u32) * (h as u32) * 4,
        ..Default::default()
    }
}
impl Surface {
    pub unsafe fn new(w: i32, h: i32) -> Option<Self> {
        if !(1..=32768).contains(&w) || !(1..=32768).contains(&h) || w * h > i32::MAX / 4 {
            return None;
        }
        let mut s = Self { dc: CreateCompatibleDC(null_mut()), w, h, ..Self::default() };
        if s.dc.is_null() {
            return None;
        }
        let info = BITMAPINFO { bmiHeader: header(w, h), ..Default::default() };
        let mut bits = null_mut();
        s.bitmap = CreateDIBSection(s.dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        s.bits = bits.cast();
        if s.bitmap.is_null() || s.bits.is_null() {
            return None;
        }
        s.old = SelectObject(s.dc, s.bitmap);
        (!s.old.is_null()).then_some(s)
    }
    pub unsafe fn freeze() -> Option<(POINT, Self)> {
        let left = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let top = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let s = Self::new(GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN))?;
        let dc = GetDC(null_mut());
        if dc.is_null() {
            return None;
        }
        let ok = BitBlt(s.dc, 0, 0, s.w, s.h, dc, left, top, SRCCOPY | CAPTUREBLT);
        ReleaseDC(null_mut(), dc);
        GdiFlush();
        (ok != 0).then_some((POINT { x: left, y: top }, s))
    }
    pub fn pixels(&mut self) -> &mut [u32] {
        if self.bits.is_null() {
            return &mut [];
        }
        unsafe {
            GdiFlush();
            std::slice::from_raw_parts_mut(self.bits, (self.w * self.h) as usize)
        }
    }
    fn view(&self) -> &[u32] {
        if self.bits.is_null() {
            return &[];
        }
        unsafe {
            GdiFlush();
            std::slice::from_raw_parts(self.bits, (self.w * self.h) as usize)
        }
    }
    pub fn opaque(&mut self) {
        for p in self.pixels() {
            *p |= 0xff000000
        }
    }
    unsafe fn detach(mut self) -> HBITMAP {
        SelectObject(self.dc, self.old);
        self.old = null_mut();
        self.bits = null_mut();
        std::mem::take(&mut self.bitmap)
    }
    pub fn encode(&self, jpeg: bool) -> Option<Vec<u8>> {
        let pixels = self.view();
        if pixels.is_empty() {
            return None;
        }
        unsafe {
            encode(jpeg, |_, frame| {
                frame.SetSize(self.w as _, self.h as _)?;
                set_format(frame)?;
                let stride = self.w as usize * 3;
                let rows = (65536 / stride).max(1);
                let mut bgr = vec![0; stride * rows];
                for block in pixels.chunks(rows * self.w as usize) {
                    for (color, out) in block.iter().zip(bgr.as_chunks_mut::<3>().0.iter_mut()) {
                        out.copy_from_slice(&color.to_le_bytes()[..3]);
                    }
                    let n = block.len() * 3;
                    frame.WritePixels((n / stride) as _, stride as _, &bgr[..n])?;
                }
                Ok(())
            })
            .ok()
        }
    }
    unsafe fn dib(&self) -> Option<Memory> {
        let pixels = self.view();
        let bytes = size_of_val(pixels);
        let info = header(self.w, self.h);
        let mem = Memory::new(size_of_val(&info) + bytes)?;
        let p = GlobalLock(mem.0).cast::<BITMAPINFOHEADER>();
        if p.is_null() {
            return None;
        }
        p.write(info);
        std::ptr::copy_nonoverlapping(pixels.as_ptr(), p.add(1).cast(), pixels.len());
        GlobalUnlock(mem.0);
        Some(mem)
    }
    // Windows assumes ownership of each format it accepts. Use the existing
    // bitmap for CF_BITMAP instead of keeping a second copy of the selection.
    pub unsafe fn copy(self, owner: HWND, png: Option<&[u8]>) -> bool {
        let dib = self.dib();
        let format = RegisterClipboardFormatW(w!("PNG"));
        let encoded = if format != 0 { png.and_then(|data| Memory::from(data)) } else { None };
        let mut open = false;
        for _ in 0..5 {
            if OpenClipboard(owner) != 0 {
                open = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(12))
        }
        if !open {
            return false;
        }
        let mut ok = false;
        if EmptyClipboard() != 0 {
            if let Some(data) = encoded {
                ok |= data.set(format)
            }
            if let Some(data) = dib {
                ok |= data.set(8)
            }
            let bitmap = self.detach();
            if SetClipboardData(2, bitmap).is_null() {
                DeleteObject(bitmap);
            } else {
                ok = true
            }
        }
        CloseClipboard();
        ok
    }
}
unsafe fn set_format(frame: &IWICBitmapFrameEncode) -> WicResult<()> {
    let mut format = GUID_WICPixelFormat24bppBGR;
    frame.SetPixelFormat(&mut format)?;
    if format != GUID_WICPixelFormat24bppBGR {
        return Err(Error::empty());
    }
    Ok(())
}
unsafe fn encode(jpeg: bool, write: impl FnOnce(&IWICImagingFactory, &IWICBitmapFrameEncode) -> WicResult<()>) -> WicResult<Vec<u8>> {
    let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
    let stream = CreateStreamOnHGlobal(Default::default(), true)?;
    let encoder = factory.CreateEncoder(if jpeg { &GUID_ContainerFormatJpeg } else { &GUID_ContainerFormatPng }, null())?;
    encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
    let (mut f, mut props) = (None, None);
    encoder.CreateNewFrame(&mut f, &mut props)?;
    let frame = f.ok_or_else(Error::empty)?;
    if jpeg {
        if let Some(options) = props.as_ref() {
            let mut name = wide("ImageQuality");
            let prop = PROPBAG2 { pstrName: PWSTR(name.as_mut_ptr()), ..Default::default() };
            let _ = options.Write(1, &prop, &VARIANT::from(0.98f32));
        }
    }
    frame.Initialize(props.as_ref())?;
    write(&factory, &frame)?;
    frame.Commit()?;
    encoder.Commit()?;
    let mut stat = STATSTG::default();
    stream.Stat(&mut stat, STATFLAG_NONAME)?;
    if stat.cbSize == 0 || stat.cbSize > u32::MAX as u64 {
        return Err(Error::empty());
    }
    let h = GetHGlobalFromStream(&stream)?.0;
    let ptr = GlobalLock(h);
    if ptr.is_null() {
        return Err(Error::empty());
    }
    let bytes = std::slice::from_raw_parts(ptr.cast::<u8>(), stat.cbSize as usize).to_vec();
    GlobalUnlock(h);
    Ok(bytes)
}
pub(super) fn jpeg_from_png(png: &[u8]) -> Option<Vec<u8>> {
    unsafe {
        encode(true, |factory, frame| {
            let stream = factory.CreateStream()?;
            stream.InitializeFromMemory(png)?;
            let decoder = factory.CreateDecoderFromStream(&stream, null(), WICDecodeMetadataCacheOnDemand)?;
            let source = decoder.GetFrame(0)?;
            let (mut w, mut h) = (0, 0);
            source.GetSize(&mut w, &mut h)?;
            frame.SetSize(w, h)?;
            set_format(frame)?;
            let converter = factory.CreateFormatConverter()?;
            converter.Initialize(&source, &GUID_WICPixelFormat24bppBGR, WICBitmapDitherTypeNone, None, 0., WICBitmapPaletteTypeCustom)?;
            frame.WriteSource(&converter, null())
        })
        .ok()
    }
}
struct Memory(HGLOBAL);
impl Drop for Memory {
    fn drop(&mut self) {
        unsafe {
            GlobalFree(self.0);
        }
    }
}
impl Memory {
    unsafe fn new(size: usize) -> Option<Self> {
        let h = GlobalAlloc(GMEM_MOVEABLE, size);
        if h.is_null() {
            None
        } else {
            Some(Self(h))
        }
    }
    unsafe fn from<T: Copy>(data: &[T]) -> Option<Self> {
        let mem = Self::new(size_of_val(data))?;
        let ptr = GlobalLock(mem.0);
        if ptr.is_null() {
            return None;
        }
        std::ptr::copy_nonoverlapping(data.as_ptr(), ptr.cast(), data.len());
        GlobalUnlock(mem.0);
        Some(mem)
    }
    unsafe fn set(self, fmt: u32) -> bool {
        if SetClipboardData(fmt, self.0).is_null() {
            false
        } else {
            std::mem::forget(self);
            true
        }
    }
}
pub(super) unsafe fn copy_text(owner: HWND, text: &str) -> bool {
    let Some(mem) = Memory::from(&wide(text)) else {
        return false;
    };
    if OpenClipboard(owner) == 0 {
        return false;
    }
    let ok = EmptyClipboard() != 0 && mem.set(13);
    CloseClipboard();
    ok
}
pub(super) fn next_name(folder: &Path, jpeg: bool) -> PathBuf {
    let mut largest = 0;
    if let Ok(files) = std::fs::read_dir(folder) {
        for f in files.flatten() {
            let path = f.path();
            let ext = path.extension().and_then(|v| v.to_str()).unwrap_or_default();
            if !["jpg", "jpeg", "png"].iter().any(|e| ext.eq_ignore_ascii_case(e)) {
                continue;
            }
            let Some(digits) = path.file_stem().and_then(|v| v.to_str()).and_then(|v| v.strip_prefix("Screenshot_")) else {
                continue;
            };
            if digits.bytes().all(|v| v.is_ascii_digit()) {
                if let Ok(number @ 1..=1_000_000_000) = digits.parse::<u32>() {
                    if number > largest && path.is_file() {
                        largest = number
                    }
                }
            }
        }
    }
    folder.join(format!("Screenshot_{}.{}", largest + 1, if jpeg { "jpg" } else { "png" }))
}
pub(super) fn save(folder: &Path, jpeg: bool, data: Option<&[u8]>) -> Result<PathBuf, &'static str> {
    let bytes = data.filter(|d| !d.is_empty()).ok_or("PNG/JPG encoding failed")?;
    std::fs::create_dir_all(folder).map_err(|_| "Cannot create screenshot folder")?;
    for _ in 0..64 {
        let path = next_name(folder, jpeg);
        match std::fs::File::create_new(&path) {
            Ok(mut f) => {
                if f.write_all(bytes).is_ok() {
                    return Ok(path);
                }
                drop(f);
                let _ = std::fs::remove_file(path);
                break;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            _ => break,
        }
    }
    Err("Cannot save screenshot to the selected folder")
}
pub(super) unsafe fn clipboard_test() -> i32 {
    let Some(mut img) = Surface::new(64, 64) else {
        return 41;
    };
    for (i, p) in img.pixels().iter_mut().enumerate() {
        *p = 0xff000000 | (i as u32 % 64) | ((i as u32 / 64) << 8)
    }
    let Some(dib) = img.dib() else { return 41 };
    let p = GlobalLock(dib.0).cast::<BITMAPINFOHEADER>();
    if p.is_null() {
        return 42;
    }
    let valid = (*p).biWidth == 64 && (*p).biHeight == -64 && (*p).biBitCount == 32;
    let bits = p.add(1).cast::<u32>();
    let content = *bits == img.view()[0] && *bits.add(4095) == img.view()[4095];
    GlobalUnlock(dib.0);
    if !valid {
        return 42;
    }
    if !content {
        return 43;
    }
    let bmp = img.detach();
    if bmp.is_null() {
        return 44;
    }
    let mut d = DIBSECTION::default();
    let n = size_of::<DIBSECTION>() as i32;
    let size = GetObjectW(bmp, n, (&mut d as *mut DIBSECTION).cast());
    let ptr = d.dsBm.bmBits.cast::<u32>();
    let result = if size != n {
        45
    } else if d.dsBmih.biWidth != 64 || d.dsBmih.biHeight.abs() != 64 {
        46
    } else if ptr.is_null() {
        47
    } else if *ptr != 0xff000000 {
        48
    } else if *ptr.add(4095) != 0xff003f3f {
        49
    } else {
        0
    };
    DeleteObject(bmp);
    result
}
