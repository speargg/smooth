//! A small cached sample of the desktop picture for Smooth's automatic accent and wallpaper glass.
use super::*;
use windows::core::PCWSTR;
use windows::Win32::UI::Shell::{DesktopWallpaper, IDesktopWallpaper};
use windows_sys::Win32::Graphics::Gdi::*;

pub(super) struct Wall {
    pub monitor: usize,
    pub screen: RECT,
    pub accent: Option<Color>,
    pub bitmap: Option<Rc<Bitmap>>,
}

unsafe fn picture(monitor: RECT) -> Result<super::super::Image> {
    let d: IDesktopWallpaper = CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL)?;
    for n in 0..d.GetMonitorDevicePathCount()? {
        let id = d.GetMonitorDevicePathAt(n)?;
        let name = PCWSTR(id.0);
        let matches = d.GetMonitorRECT(name).is_ok_and(|r| r.left == monitor.left && r.top == monitor.top);
        let path = matches.then(|| d.GetWallpaper(name));
        CoTaskMemFree(Some(id.0.cast()));
        if let Some(Ok(path)) = path {
            if path.0.is_null() {
                continue;
            }
            let wide = PCWSTR(path.0).as_wide().to_vec();
            CoTaskMemFree(Some(path.0.cast()));
            if !wide.is_empty() {
                let side = (monitor.right - monitor.left).max(monitor.bottom - monitor.top);
                return super::super::load_image(&wide, (side / 4).clamp(320, 2048) as u32);
            }
        }
    }
    Err(windows::Win32::Foundation::E_FAIL.into())
}

impl Wall {
    pub unsafe fn read(id: HMONITOR) -> Self {
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as _, ..Default::default() };
        GetMonitorInfoW(id, &mut info);
        let mut out = Self { monitor: id as _, screen: info.rcMonitor, accent: None, bitmap: None };
        let Ok(mut img) = picture(info.rcMonitor) else {
            return out;
        };
        let w = ((info.rcMonitor.right - info.rcMonitor.left) / 8).clamp(1, 1024) as usize;
        let h = ((info.rcMonitor.bottom - info.rcMonitor.top) / 8).clamp(1, 1024) as usize;
        let factor = (img.w as f64 / w as f64).min(img.h as f64 / h as f64);
        let x0 = (img.w as f64 - w as f64 * factor) / 2.;
        let y0 = (img.h as f64 - h as f64 * factor) / 2.;
        let mut pixels = vec![0; 4 * w * h];
        for (i, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let x = (x0 + (i % w) as f64 * factor) as usize;
            let y = (y0 + (i / w) as f64 * factor) as usize;
            let start = 4 * (y * img.w + x);
            pixel.copy_from_slice(&img.pixels[start..start + 4]);
        }
        img.pixels = pixels;
        let mut rgba = img.pixels.clone();
        for p in rgba.as_chunks_mut::<4>().0 {
            p.swap(0, 2);
            p[3] = 255;
        }
        out.accent = smooth_shapes::color::accent(&rgba);
        for p in img.pixels.as_chunks_mut::<4>().0 {
            p[3] = 255;
        }
        // Separable box passes on a thumbnail, never on a full-size desktop.
        let radius = 9;
        let mut temp = vec![0; img.pixels.len()];
        for _ in 0..3 {
            blur(&img.pixels, &mut temp, w, h, 1, w, radius);
            blur(&temp, &mut img.pixels, h, w, w, 1, radius);
        }
        out.bitmap = Some(Bitmap::new(w as _, h as _, img.pixels));
        out
    }
}
fn blur(src: &[u8], dst: &mut [u8], len: usize, lines: usize, step: usize, stride: usize, r: usize) {
    for line in 0..lines {
        for channel in 0..4 {
            let at = |x: usize| 4 * (line * stride + x * step) + channel;
            let mut sum = 0usize;
            for x in 0..len + r {
                if x < len {
                    sum += src[at(x)] as usize;
                }
                if x > 2 * r {
                    sum -= src[at(x - 2 * r - 1)] as usize;
                }
                if x >= r {
                    dst[at(x - r)] = (sum / ((x + 1).min(len) - x.saturating_sub(2 * r))) as u8;
                }
            }
        }
    }
}
