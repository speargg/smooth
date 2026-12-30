//! Smooth commands, with a software fallback for high contrast and unavailable composition.
#[path = "composition.rs"]
pub(crate) mod composition;
use super::*;
use crate::theme::{blend, rgb, Theme};
use std::{cell::RefCell, collections::HashMap, os::windows::ffi::OsStringExt};
pub(crate) unsafe fn settings_dpi(window: HWND) -> u32 {
    let mut r = RECT::default();
    GetClientRect(window, &mut r);
    r.right -= 2 * composition::padding();
    ((r.right * 96 + 440) / 880).max(1) as u32
}
thread_local! {static UI:RefCell<Canvas>=RefCell::new(Canvas::default())}
#[derive(Default)]
struct Canvas {
    window: HWND,
    paint: HDC,
    dc: HDC,
    dib: HBITMAP,
    previous: HGDIOBJ,
    data: *mut u32,
    width: i32,
    height: i32,
    dpi: u32,
    clip: RECT,
    dirty: RECT,
    clips: Vec<RECT>,
    theme: Theme,
    fonts: [HFONT; 10],
    images: HashMap<Vec<u16>, Option<Image>>,
}
struct Image {
    w: usize,
    h: usize,
    pixels: Vec<u8>,
}
unsafe fn load_image(path: &[u16], limit: u32) -> windows::core::Result<Image> {
    use windows::{
        core::HSTRING,
        Win32::{Foundation::GENERIC_READ, Graphics::Imaging::*, System::Com::*},
    };
    let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
    let decoder = factory.CreateDecoderFromFilename(&HSTRING::from_wide(path), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?;
    decode_image(&factory, &decoder, limit)
}
unsafe fn decode_image(factory: &windows::Win32::Graphics::Imaging::IWICImagingFactory, decoder: &windows::Win32::Graphics::Imaging::IWICBitmapDecoder, limit: u32) -> windows::core::Result<Image> {
    use windows::Win32::Graphics::Imaging::*;
    let frame = decoder.GetFrame(0)?;
    let (mut width, mut height) = (0, 0);
    frame.GetSize(&mut width, &mut height)?;
    if !(1..=16384).contains(&width) || !(1..=16384).contains(&height) {
        return Err(windows::core::Error::from_hresult(windows::Win32::Foundation::E_INVALIDARG));
    }
    let max = width.max(height);
    let scale = |v: u32| ((v * limit + max / 2) / max).max(1);
    let (w, h) = (scale(width), scale(height));
    let scaler = factory.CreateBitmapScaler()?;
    scaler.Initialize(&frame, w, h, WICBitmapInterpolationModeFant)?;
    let convert = factory.CreateFormatConverter()?;
    convert.Initialize(&scaler, &GUID_WICPixelFormat32bppBGR, WICBitmapDitherTypeNone, None, 0., WICBitmapPaletteTypeCustom)?;
    let mut pixels = vec![0; (w * h * 4) as usize];
    convert.CopyPixels(null(), w * 4, &mut pixels)?;
    Ok(Image { w: w as _, h: h as _, pixels })
}
pub(crate) fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
    RECT { left, top, right, bottom }
}
fn intersect(a: RECT, b: RECT) -> RECT {
    rect(a.left.max(b.left), a.top.max(b.top), a.right.min(b.right), a.bottom.min(b.bottom))
}
fn empty(a: RECT) -> bool {
    a.right <= a.left || a.bottom <= a.top
}
fn corner(y: f32, height: f32, radius: f32) -> f32 {
    let dy = radius - y.min(height - y);
    if dy <= 0. {
        0.
    } else {
        radius - (radius * radius - dy * dy).max(0.).sqrt()
    }
}
impl Canvas {
    unsafe fn release(&mut self) {
        if !self.dc.is_null() {
            SelectObject(self.dc, self.previous);
            DeleteDC(self.dc);
        }
        if !self.dib.is_null() {
            DeleteObject(self.dib);
        }
        self.dc = null_mut();
        self.dib = null_mut();
        self.data = null_mut();
        self.clip = RECT::default();
        self.paint = null_mut();
    }
    unsafe fn fonts(&mut self, dpi: u32) {
        if !self.fonts[0].is_null() && self.dpi == dpi {
            return;
        }
        self.dpi = dpi;
        let display = w!("Segoe UI Variable Display");
        let text = w!("Segoe UI Variable Text");
        let small = w!("Segoe UI Variable Small");
        let icons = w!("Segoe Fluent Icons");
        for (f, (face, sz, wt)) in self.fonts.iter_mut().zip([
            (display, 20, 600),
            (text, 14, 600),
            (text, 14, 400),
            (small, 12, 400),
            (small, 12, 600),
            (small, 11, 400),
            (icons, 17, 400),
            (icons, 12, 400),
            (small, 12, 600),
            (small, 12, 400),
        ]) {
            if !f.is_null() {
                DeleteObject(*f);
            }
            *f = CreateFontW(-((sz * dpi as i32 + 48) / 96), 0, 0, 0, wt, 0, 0, 0, 1, 0, 0, 6, 0, face);
        }
    }
    unsafe fn free(&mut self) {
        self.release();
        for f in &mut self.fonts {
            if !f.is_null() {
                DeleteObject(*f);
                *f = null_mut()
            }
        }
        self.images = HashMap::new();
        self.clips = Vec::new();
    }
    unsafe fn buffer(&mut self, dc: HDC, width: i32, height: i32) -> bool {
        if width <= 0 || height <= 0 || (width as i64 * height as i64) > 64 * 1024 * 1024 {
            return false;
        }
        if !self.dib.is_null() && width == self.width && height == self.height {
            return true;
        }
        self.release();
        let info = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: 40, biWidth: width, biHeight: -height, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
        self.dc = CreateCompatibleDC(dc);
        if self.dc.is_null() {
            return false;
        }
        let mut data = null_mut();
        self.dib = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut data, null_mut(), 0);
        if self.dib.is_null() || data.is_null() {
            self.release();
            return false;
        }
        self.previous = SelectObject(self.dc, self.dib);
        if self.previous.is_null() {
            self.release();
            return false;
        }
        self.data = data.cast();
        self.width = width;
        self.height = height;
        true
    }
    fn scale(&self) -> f32 {
        self.dpi as f32 / 96.
    }
    fn pixels(&self, r: RECT) -> RECT {
        let px = |v: i32| (v as f32 * self.scale()).round() as i32;
        rect(px(r.left), px(r.top), px(r.right), px(r.bottom))
    }
    // Clip all pixel writes to the dirty region before deriving row pointers.
    fn span(&mut self, y: i32, l: f32, r: f32, c: u32) {
        let a = l.max(self.clip.left as f32);
        let b = r.min(self.clip.right as f32);
        if b <= a || y < self.clip.top || y >= self.clip.bottom {
            return;
        }
        let start = a.floor() as usize;
        let end = b.ceil() as usize;
        let row = unsafe { std::slice::from_raw_parts_mut(self.data.add(y as usize * self.width as usize), self.width as usize) };
        if start + 1 == end {
            row[start] = blend(c, row[start], ((b - a) * 256.) as u32);
            return;
        }
        let mut left = start;
        let mut right = end;
        if a.fract() > 0. {
            row[start] = blend(c, row[start], ((1. - a.fract()) * 256.) as u32);
            left += 1;
        }
        if b.fract() > 0. {
            right -= 1;
            row[right] = blend(c, row[right], (b.fract() * 256.) as u32);
        }
        row[left..right].fill(c)
    }
    fn rounded(&mut self, r: RECT, radius: f32, c: u32, stroke: f32, segment: Option<(i32, i32, f32)>) {
        let p = self.pixels(r);
        let v = intersect(self.clip, p);
        if empty(v) {
            return;
        }
        let width = (p.right - p.left) as f32;
        let height = (p.bottom - p.top) as f32;
        let radius = (radius * self.scale()).clamp(0., width.min(height) * 0.5);
        let pen = if stroke > 0. { (stroke * self.scale()).max(1.) } else { 0. };
        for y in v.top..v.bottom {
            let t = (y - p.top) as f32 + 0.5;
            let inset = corner(t, height, radius);
            let (mut a, mut b) = (p.left as f32 + inset, p.right as f32 - inset);
            if let Some((i, n, slant)) = segment {
                let div = |k: i32| p.left as f32 + width * k as f32 / n as f32 + slant * self.scale() * (1. - 2. * t / height);
                if i > 0 {
                    a = a.max(div(i))
                }
                if i + 1 < n {
                    b = b.min(div(i + 1))
                }
            }
            if pen == 0. || t < pen || t >= height - pen || width <= 2. * pen {
                self.span(y, a, b, c)
            } else {
                let inner = pen + corner(t - pen, height - 2. * pen, (radius - pen).max(0.));
                self.span(y, a, p.left as f32 + inner, c);
                self.span(y, p.right as f32 - inner, b, c)
            }
        }
    }
    fn circle(&mut self, x: f32, y: f32, r: f32, c: u32) {
        let scale = self.scale();
        let (x, y, r) = (x * scale, y * scale, r * scale);
        for j in self.clip.top.max((y - r).floor() as i32)..self.clip.bottom.min((y + r).ceil() as i32) {
            let h = (r * r - (j as f32 + 0.5 - y).powi(2)).max(0.).sqrt();
            self.span(j, x - h, x + h, c)
        }
    }
    fn line(&mut self, points: [f32; 4], width: f32, c: u32) {
        let [a, b, x, y] = points.map(|v| v * self.scale());
        let (dx, dy) = (x - a, y - b);
        let size = (width * self.scale()).max(1.) / 2.;
        let pad = size + 0.5;
        let len = (dx * dx + dy * dy).max(f32::EPSILON);
        let area = intersect(self.clip, rect((a.min(x) - pad).floor() as _, (b.min(y) - pad).floor() as _, (a.max(x) + pad).ceil() as _, (b.max(y) + pad).ceil() as _));
        for j in area.top..area.bottom {
            for i in area.left..area.right {
                let (u, v) = (i as f32 + 0.5 - a, j as f32 + 0.5 - b);
                let t = ((u * dx + v * dy) / len).clamp(0., 1.);
                let alpha = (pad - ((u - t * dx).powi(2) + (v - t * dy).powi(2)).sqrt()).clamp(0., 1.);
                let dest = unsafe { &mut *self.data.add((j * self.width + i) as usize) };
                *dest = blend(c, *dest, (alpha * 256.) as u32);
            }
        }
    }
    unsafe fn save(&self, path: &[u16]) -> std::io::Result<()> {
        use std::{ffi::OsString, fs::File, io::Write};
        if self.data.is_null() {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        GdiFlush();
        let bytes = (self.width * self.height * 4) as u32;
        let mut file = File::create(OsString::from_wide(path))?;
        file.write_all(b"BM")?;
        for word in [bytes + 54, 0, 54, 40, self.width as _, (-self.height) as _, 0x00200001, 0, bytes, 0, 0, 0, 0] {
            file.write_all(&word.to_le_bytes())?
        }
        file.write_all(std::slice::from_raw_parts(self.data.cast(), bytes as usize))
    }
}

#[no_mangle]
pub(crate) unsafe extern "C" fn wu_theme(window: HWND, dark: bool) {
    let h = if window.is_null() { UI.with_borrow(|s| s.window) } else { window };
    let theme = Theme::load(h, dark);
    UI.with_borrow_mut(|s| {
        s.window = h;
        s.theme = theme
    });
}
#[no_mangle]
pub(crate) unsafe extern "C" fn wu_begin(window: HWND, paint: HDC) -> bool {
    if window.is_null() || paint.is_null() {
        return false;
    }
    let mut r = RECT::default();
    if GetClientRect(window, &mut r) == 0 {
        return false;
    }
    UI.with_borrow_mut(|s| {
        s.window = window;
        s.fonts(settings_dpi(window));
        if !s.buffer(paint, r.right, r.bottom) {
            return false;
        }
        s.paint = paint;
        if GetClipBox(paint, &mut s.dirty) == 0 || empty(s.dirty) {
            s.dirty = r
        }
        s.dirty = intersect(r, s.dirty);
        s.clip = s.dirty;
        s.clips.clear();
        !empty(s.clip)
    })
}
#[no_mangle]
pub(crate) unsafe extern "C" fn wu_end() {
    UI.with_borrow_mut(|s| {
        let p = s.dirty;
        if !s.paint.is_null() && !empty(p) {
            BitBlt(s.paint, p.left, p.top, p.right - p.left, p.bottom - p.top, s.dc, p.left, p.top, SRCCOPY);
        }
        s.paint = null_mut()
    })
}
#[no_mangle]
pub(crate) unsafe extern "C" fn wu_free(mode: i32) {
    if mode != 0 {
        composition::release(mode);
    }
    UI.with_borrow_mut(|s| match mode {
        0 => s.images = HashMap::new(),
        1 => s.release(),
        2 => s.free(),
        _ => {
            s.free();
            *s = Canvas::default()
        }
    })
}
#[no_mangle]
pub(crate) extern "C" fn wu_clip(r: *const RECT) {
    if composition::record(composition::Draw::Clip(unsafe { r.as_ref().copied() })) {
        return;
    }
    UI.with_borrow_mut(|s| {
        if let Some(r) = unsafe { r.as_ref() } {
            s.clips.push(s.clip);
            s.clip = intersect(s.clip, s.pixels(*r))
        } else if let Some(c) = s.clips.pop() {
            s.clip = c
        }
    })
}
#[no_mangle]
pub(crate) unsafe extern "C" fn wu_clear(c: i32) {
    UI.with_borrow_mut(|s| {
        if empty(s.clip) {
            return;
        }
        if c < 0 {
            GdiFlush();
        }
        let r = s.clip;
        for y in r.top..r.bottom {
            let row = std::slice::from_raw_parts_mut(s.data.add((y * s.width + r.left) as usize), (r.right - r.left) as usize);
            if c < 0 {
                for x in row {
                    *x = (*x & 0xfefefe) >> 1
                }
            } else {
                row.fill(s.theme.colors[c as usize])
            }
        }
    })
}
#[no_mangle]
pub(crate) extern "C" fn wu_round(r: &RECT, radius: f32, c: usize, width: f32) {
    if !composition::record(composition::Draw::Box(*r, radius, c, width)) {
        UI.with_borrow_mut(|s| s.rounded(*r, radius, s.theme.colors[if c > 16 { 5 } else { c }], width, None))
    }
}
#[no_mangle]
pub(crate) extern "C" fn wu_segment(r: &RECT, i: i32, n: i32, slant: f32, radius: f32, c: usize) {
    if (0..n).contains(&i) {
        UI.with_borrow_mut(|s| s.rounded(*r, radius, s.theme.colors[c], 0., Some((i, n, slant))))
    }
}
#[no_mangle]
pub(crate) extern "C" fn wu_line(a: f32, b: f32, x: f32, y: f32, c: usize, width: f32) {
    if !composition::record(composition::Draw::Line(a, b, x, y, c, width)) {
        UI.with_borrow_mut(|s| s.line([a, b, x, y], width, s.theme.colors[c]))
    }
}
#[no_mangle]
pub(crate) extern "C" fn wu_circle(x: f32, y: f32, r: f32, c: usize) {
    if !composition::record(composition::Draw::Dot(x, y, r, c)) {
        UI.with_borrow_mut(|s| s.circle(x, y, r, s.theme.colors[c]))
    }
}
#[no_mangle]
pub(crate) unsafe extern "C" fn wu_text(value: *const u16, n: usize, r: &RECT, font: usize, c: usize, align: u32, center: bool) {
    if n == 0 {
        return;
    }
    if composition::active() {
        composition::record(composition::Draw::Text(String::from_utf16_lossy(std::slice::from_raw_parts(value, n)), *r, font, c, align));
        return;
    }
    UI.with_borrow(|s| {
        let mut p = s.pixels(*r);
        let v = intersect(p, s.clip);
        if empty(v) {
            return;
        }
        let saved = SaveDC(s.dc);
        if saved == 0 {
            return;
        }
        IntersectClipRect(s.dc, v.left, v.top, v.right, v.bottom);
        SelectObject(s.dc, s.fonts[font]);
        SetTextColor(s.dc, rgb(s.theme.colors[c]));
        SetBkMode(s.dc, TRANSPARENT as _);
        let flags = DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS | align | if center { DT_VCENTER } else { 0 };
        DrawTextW(s.dc, value as _, n as _, &mut p, flags);
        RestoreDC(s.dc, saved);
    })
}
#[no_mangle]
pub(crate) unsafe extern "C" fn wu_icon(icon: HICON, r: &RECT) -> bool {
    if composition::active() {
        return composition::icon(icon, *r);
    }
    UI.with_borrow(|s| {
        if icon.is_null() || s.dc.is_null() {
            return false;
        }
        let p = s.pixels(*r);
        let v = intersect(p, s.clip);
        if empty(v) {
            return true;
        }
        let saved = SaveDC(s.dc);
        if saved == 0 {
            return false;
        }
        IntersectClipRect(s.dc, v.left, v.top, v.right, v.bottom);
        let ok = DrawIconEx(s.dc, p.left, p.top, icon, p.right - p.left, p.bottom - p.top, 0, null_mut(), DI_NORMAL);
        RestoreDC(s.dc, saved);
        ok != 0
    })
}
#[no_mangle]
pub(crate) unsafe extern "C" fn wu_image(path: *const u16, len: usize, r: &RECT) {
    if len == 0 {
        return;
    }
    let key = std::slice::from_raw_parts(path, len);
    if UI.with_borrow(|s| empty(intersect(s.pixels(*r), s.clip))) {
        return;
    }
    if !UI.with_borrow(|s| s.images.contains_key(key)) {
        let image = load_image(key, 192).ok();
        UI.with_borrow_mut(|s| {
            if s.images.len() >= 8 {
                s.images.clear()
            }
            s.images.insert(key.to_vec(), image);
        })
    }
    UI.with_borrow(|s| {
        let p = s.pixels(*r);
        let v = intersect(p, s.clip);
        let Some(Some(image)) = s.images.get(key) else {
            return;
        };
        for y in v.top..v.bottom {
            let sy = (y - p.top) as usize * image.h / (p.bottom - p.top) as usize;
            for x in v.left..v.right {
                let sx = (x - p.left) as usize * image.w / (p.right - p.left) as usize;
                let start = (sy * image.w + sx) * 4;
                *s.data.add((y * s.width + x) as usize) = u32::from_le_bytes(image.pixels[start..start + 4].try_into().unwrap());
            }
        }
    })
}
#[no_mangle]
pub(crate) unsafe extern "C" fn wu_preview(path: *const u16, len: usize) -> bool {
    UI.with_borrow(|s| s.save(std::slice::from_raw_parts(path, len)).is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn scene(pixels: &mut [u32]) -> Canvas {
        Canvas { width: 360, height: 520, dpi: 96, data: pixels.as_mut_ptr(), clip: rect(0, 0, 360, 520), theme: unsafe { Theme::load(null_mut(), false) }, ..Default::default() }
    }
    fn paint(s: &mut Canvas, hover: bool) {
        let c = s.theme.colors;
        s.clip = if hover { rect(16, 130, 120, 182) } else { rect(0, 0, 360, 520) };
        s.rounded(s.clip, 0., c[0], 0., None);
        if !hover {
            s.rounded(rect(18, 70, 342, 110), 6., c[2], 0., None);
            s.rounded(rect(18, 70, 196, 110), 6., c[9], 0., None);
            s.rounded(rect(0, 472, 360, 520), 0., c[1], 0., None);
        }
        for i in 0..if hover { 1 } else { 12 } {
            let x = 18 + i % 3 * 112;
            let y = 132 + i / 3 * 82;
            let tile = rect(x, y, x + 100, y + 48);
            s.rounded(
                tile,
                8.,
                c[if hover {
                    3
                } else if i % 2 == 0 {
                    10
                } else {
                    2
                }],
                0.,
                None,
            );
            s.rounded(tile, 8., c[4], 1., None);
            s.circle((x + 50) as f32, (y + 24) as f32, 7., c[9]);
        }
    }
    #[test]
    fn redraw_is_clipped() {
        let mut pixels = vec![u32::MAX; 360 * 520];
        let mut s = scene(&mut pixels);
        paint(&mut s, true);
        assert_eq!(pixels[156 * 360 + 68], s.theme.colors[9]);
        for (i, p) in pixels.iter().enumerate() {
            if !(130..182).contains(&(i / 360)) || !(16..120).contains(&(i % 360)) {
                assert_eq!(*p, u32::MAX)
            }
        }
        paint(&mut s, false);
        assert!(pixels.iter().all(|&p| p != u32::MAX));
    }
    #[test]
    #[ignore = "run with --release --ignored --nocapture"]
    fn raster_benchmark() {
        let mut pixels = vec![0; 360 * 520];
        let mut s = scene(&mut pixels);
        for (name, hover, n) in [("full", false, 1000), ("hover", true, 5000)] {
            for _ in 0..50 {
                paint(&mut s, hover)
            }
            let t = std::time::Instant::now();
            for _ in 0..n {
                paint(std::hint::black_box(&mut s), hover)
            }
            println!("renderer_{name}_us={:.3}", t.elapsed().as_secs_f64() * 1e6 / n as f64)
        }
    }
}
#[path = "modules.rs"]
pub(crate) mod modules;
