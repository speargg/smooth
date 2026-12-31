//! Module drawing commands submitted to the active Smooth settings painter.
use smooth_compose::{Bitmap, Gfx};

use std::{cell::RefCell, rc::Rc};
use windows::{
    core::Result,
    Win32::{Graphics::Imaging::*, System::Com::*},
};
use windows_sys::Win32::{Foundation::RECT, UI::WindowsAndMessaging::HICON};
pub(crate) unsafe fn screenshot_gfx() -> Result<Rc<Gfx>> {
    HOST.with_borrow(|gfx| gfx.upgrade().map_or_else(Gfx::new, Ok))
}
pub enum Draw {
    History(RECT, String),
    Program(RECT, String, String, bool, bool),
    Toggle(RECT, bool),
    Box(RECT, f32, usize, f32),
    Line(f32, f32, f32, f32, usize, f32),
    Dot(f32, f32, f32, usize),
    Text(String, RECT, usize, usize, u32),
    Icon(Rc<Bitmap>, RECT),
    Clip(Option<RECT>),
}
thread_local! {
    pub(crate) static HOST:RefCell<std::rc::Weak<Gfx>>=const{RefCell::new(std::rc::Weak::new())};
    static LIST:RefCell<Option<Vec<Draw>>>=const{RefCell::new(None)};
}
pub fn record(op: Draw) -> bool {
    LIST.with_borrow_mut(|slot| {
        if let Some(v) = slot {
            v.push(op);
            true
        } else {
            false
        }
    })
}
pub unsafe fn icon(h: HICON, r: RECT) -> bool {
    if h.is_null() {
        return false;
    }
    unsafe fn load(h: HICON) -> Result<Rc<Bitmap>> {
        let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let src = f.CreateBitmapFromHICON(windows::Win32::UI::WindowsAndMessaging::HICON(h))?;
        let (mut w, mut h) = (0, 0);
        src.GetSize(&mut w, &mut h)?;
        let converter = f.CreateFormatConverter()?;
        converter.Initialize(&src, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0., WICBitmapPaletteTypeCustom)?;
        let mut pixels = vec![0; (w * h * 4) as usize];
        converter.CopyPixels(std::ptr::null(), w * 4, &mut pixels)?;
        Ok(Bitmap::new(w, h, pixels))
    }
    load(h).is_ok_and(|b| record(Draw::Icon(b, r)))
}
pub fn collect(draw: impl FnOnce()) -> Vec<Draw> {
    LIST.set(Some(vec![]));
    draw();
    LIST.take().unwrap_or_default()
}
