//! Direct2D display list and live Smooth composition tree, owned by the UI thread.
use super::{settings_dpi, UI};
use crate::settings::Look;
use smooth_shapes::color::{readable, Color};
use windows_sys::Win32::Graphics::Gdi::{MonitorFromWindow, MONITOR_DEFAULTTONEAREST};
#[path = "wallpaper.rs"]
mod wallpaper;
thread_local! {
    static PAD:std::cell::Cell<i32>=const{std::cell::Cell::new(0)};
    static FAILED:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};
}
pub fn padding() -> i32 {
    PAD.get()
}
pub fn set_padding(px: i32) -> i32 {
    PAD.set(if FAILED.get() || UI.with_borrow(|u| u.theme.hc) { 0 } else { px });
    padding()
}
pub fn reset_style() {
    FAILED.set(false);
    DESKTOP.with_borrow_mut(|d| {
        if let Some(d) = d {
            d.wall = None;
            d.scene = None;
        }
    });
}
pub fn choice_width(labels: &[&str], fallback: i32) -> i32 {
    DESKTOP.with_borrow(|slot| {
        let Some(d) = slot else { return fallback };
        let widest = labels.iter().map(|s| d.gfx.shared.measure(s, 12.5, 600, None).0).fold(0., f32::max);
        ((widest + 26.).ceil() as i32).min(360 / labels.len() as i32)
    })
}
pub fn animations() -> bool {
    let mut enabled = 1i32;
    unsafe {
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&mut enabled as *mut i32).cast(), 0);
    }
    enabled != 0
}

use smooth_compose::{parts::Frame, Align, Backdrop, Bitmap, Gfx, Glass, GlassStyle, Layer, Painter, Shape, TextStyle};
use smooth_motion::{Motion, Spring};

use smooth_shapes::{
    color::{rgb, Palette},
    rect, Rect,
};
use std::{cell::RefCell, rc::Rc, time::Duration};
use windows::{
    core::{Interface, Result},
    System::DispatcherQueueController,
    Win32::{
        Graphics::Imaging::*,
        System::{
            Com::*,
            WinRT::{Composition::ICompositorDesktopInterop, *},
        },
    },
    UI::Composition::Desktop::DesktopWindowTarget,
};
use windows_sys::Win32::{
    Foundation::{HWND, RECT},
    Graphics::Dwm::*,
    UI::WindowsAndMessaging::*,
};

// Smooth uses the large surface radius for Home and Settings.
const PANEL_RADIUS: f32 = 28.;

pub enum Draw {
    Box(RECT, f32, usize, f32),
    Line(f32, f32, f32, f32, usize, f32),
    Dot(f32, f32, f32, usize),
    Text(String, RECT, usize, usize, u32),
    Icon(Rc<Bitmap>, RECT),
    Clip(Option<RECT>),
    Ring(RECT),
    Swatch(RECT, usize, bool),
    Scroll(RECT, i32, i32, i32),
    Hover(RECT, f32),
}
thread_local! {
    static LIST:RefCell<Option<Vec<Draw>>>=const{RefCell::new(None)};
    static DESKTOP:RefCell<Option<Desktop>>=const{RefCell::new(None)};
}
pub fn active() -> bool {
    LIST.with_borrow(Option::is_some)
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
fn area(r: RECT, k: f32) -> Rect {
    rect(r.left as f32 * k, r.top as f32 * k, (r.right - r.left) as f32 * k, (r.bottom - r.top) as f32 * k)
}
fn paint(p: &mut Painter, ops: &[Draw], pal: &Palette, accents: &[Color; 10], preview: bool) {
    let c = [
        pal.solid,
        pal.card,
        pal.card,
        pal.track,
        pal.line,
        pal.track,
        pal.text,
        pal.dim,
        pal.faint,
        pal.accent,
        pal.raised,
        pal.good,
        pal.good.alpha(0.15),
        pal.warn,
        pal.bad,
        pal.bad.alpha(0.15),
        pal.on_accent,
        pal.accent.mix(pal.text, 0.55),
        pal.well,
    ];
    if preview {
        let a = p.area();
        let base = if pal.dark { rgb(0x48435c) } else { rgb(0xc8d7e5) };
        p.fill_gradient(a, PANEL_RADIUS, &[(0., base), (1., base.mix(pal.accent, 0.42))], false);
        p.fill_gradient(a, PANEL_RADIUS, &[(0., pal.tint.0), (1., pal.tint.1)], false);
        p.stroke(a.inset(0.5, 0.5), PANEL_RADIUS, 1., pal.rim.0);
    }
    for op in ops {
        match *op {
            Draw::Box(r, q, i, w) => {
                if w > 0. {
                    p.stroke(area(r, 1.).inset(w / 2., w / 2.), q, w, c[i])
                } else {
                    p.fill(area(r, 1.), q, c[i])
                }
            }
            Draw::Swatch(r, index, on) => {
                let r = area(r, 1.);
                p.circle(r.cx(), r.cy(), 10., accents[index]);
                if index < 2 {
                    p.text(if index == 0 { "A" } else { "W" }, r, TextStyle { size: 11., weight: 600, align: Align::Center, color: rgb(0x101014), wrap: false });
                }
                if on {
                    p.ring(r.cx(), r.cy(), 12.6, 1.8, 1., pal.text, pal.text);
                }
            }
            Draw::Hover(..) | Draw::Scroll(..) => {}
            Draw::Ring(r) => {
                if preview {
                    p.stroke(area(r, 1.).inset(1., 1.), 11., 2., pal.accent)
                }
            }
            Draw::Dot(x, y, r, i) => p.circle(x, y, r, c[i]),
            Draw::Line(x, y, u, v, i, w) => {
                let a = if x == u { rect(x, y, w, v - y) } else { rect(x, y - w / 2., u - x, w) };
                p.fill(a, w / 2., c[i]);
            }
            Draw::Clip(Some(r)) => p.clip(area(r, 1.)),
            Draw::Clip(None) => p.unclip(),
            Draw::Icon(ref b, r) => p.image_fit(b, area(r, 1.), 1.),
            Draw::Text(ref s, r, font, i, align) => {
                let a = area(r, 1.);
                if matches!(font, 6 | 7) {
                    if let Some(ch) = s.chars().next() {
                        p.icon(ch, a, if font == 6 { 15. } else { 13. }, c[i])
                    }
                } else {
                    let (size, weight) = match font {
                        0 => (20., 600),
                        1 if r.top == 14 => (15., 600),
                        1 => (13., 600),
                        2 => (13.5, 400),
                        3 => (12., 400),
                        4 | 8 => (12.5, 600),
                        9 => (12.5, 400),
                        _ => (13., 400),
                    };
                    p.text(
                        s,
                        a,
                        TextStyle {
                            size,
                            weight,
                            align: match align {
                                1 => Align::Center,
                                2 => Align::Right,
                                _ => Align::Left,
                            },
                            color: c[i],
                            wrap: false,
                        },
                    );
                }
            }
        }
    }
}
// Keep a separate scrollable layer under the fixed title and navigation.
struct Body {
    key: (Rect, i32, i32),
    at: i32,
    clip: windows::UI::Composition::ContainerVisual,
    scroll: windows::UI::Composition::ContainerVisual,
    thumb: windows::UI::Composition::SpriteVisual,
    layer: Layer,
}
impl Body {
    fn new(gfx: &Rc<Gfx>, r: Rect, page: i32, max: i32, k: f32) -> Result<Self> {
        let clip = gfx.compositor.CreateContainerVisual()?;
        let mut size = clip.Size()?;
        size.X = r.w * k;
        size.Y = r.h * k;
        clip.SetSize(size)?;
        smooth_compose::parts::glide(&clip, r.x * k, r.y * k, None)?;
        clip.SetClip(&gfx.compositor.CreateInsetClip()?)?;
        let scroll = gfx.compositor.CreateContainerVisual()?;
        let layer = gfx.layer()?;
        scroll.Children()?.InsertAtTop(&layer.visual)?;
        clip.Children()?.InsertAtTop(&scroll)?;
        let thumb = gfx.compositor.CreateSpriteVisual()?;
        size.X = (3. * k).round();
        size.Y = (r.h * r.h / (r.h + max as f32)).max(24.) * k;
        thumb.SetSize(size)?;
        thumb.SetOpacity(0.)?;
        clip.Children()?.InsertAtTop(&thumb)?;
        Ok(Self { key: (r, page, max), at: 0, clip, scroll, thumb, layer })
    }
}
struct Scene {
    body: Option<Body>,
    content: windows::UI::Composition::ContainerVisual,
    key: (usize, i32, i32, u32, bool, u32, i32),
    layer: Layer,
    _wall: Option<Layer>,
    style: GlassStyle,
    tint: i32,
    glass: Glass,
    ring: Frame,
    hover: Frame,
    _target: DesktopWindowTarget,
}
struct Desktop {
    scene: Option<Scene>,
    wall: Option<wallpaper::Wall>,
    font: Option<String>,
    gfx: Rc<Gfx>,
    _queue: Option<DispatcherQueueController>,
}
pub(crate) unsafe fn screenshot_gfx() -> Result<Rc<Gfx>> {
    DESKTOP.with_borrow_mut(|slot| {
        if slot.is_none() {
            *slot = Some(Desktop::new()?);
        }
        Ok(slot.as_ref().unwrap().gfx.clone())
    })
}

impl Desktop {
    unsafe fn new() -> Result<Self> {
        let queue = if windows::System::DispatcherQueue::GetForCurrentThread().is_ok() {
            None
        } else {
            Some(CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as _, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?)
        };
        let gfx = Gfx::new()?;
        Ok(Self { scene: None, wall: None, font: None, gfx, _queue: queue })
    }
    unsafe fn present(&mut self, hwnd: HWND, path: Option<&str>, ops: &[Draw], dark: bool, accent: u32, look: &Look) -> Result<()> {
        let mut r = RECT::default();
        GetClientRect(hwnd, &mut r);
        let dpi = settings_dpi(hwnd);
        let k = dpi as f32 / 96.;
        let pad = padding() as f32;
        let (w, h) = (r.right as f32 - 2. * pad, r.bottom as f32 - 2. * pad);
        let dark = match look.theme {
            0 => true,
            1 => false,
            _ => dark,
        };
        if self.font.as_ref() != Some(&look.font) {
            self.gfx.shared.set_family(&look.font);
            self.font = Some(look.font.clone());
        }
        if path.is_none() {
            let id = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
            if self.wall.as_ref().is_none_or(|v| v.monitor != id as usize) {
                self.wall = Some(wallpaper::Wall::read(id));
                self.scene = None;
            }
        }
        let win = readable(rgb(accent));
        let auto = self.wall.as_ref().and_then(|v| v.accent).unwrap_or(rgb(0x7aa2f7));
        let accents = [auto, win, rgb(0x7aa2f7), rgb(0xa78bfa), rgb(0xf472b6), rgb(0xfb7185), rgb(0xfb923c), rgb(0xfacc15), rgb(0x4ade80), rgb(0x2dd4bf)];
        let pal = Palette::new(dark, accents[look.accent as usize], look.tint as f32 / 100.);
        if let Some(path) = path {
            let bytes = self.gfx.offscreen(r.right as _, r.bottom as _, k, |p| paint(p, ops, &pal, &accents, true))?;
            let canvas = super::Canvas { width: r.right, height: r.bottom, data: bytes.as_ptr() as *mut u32, ..Default::default() };
            canvas.save(&path.encode_utf16().collect::<Vec<_>>()).map_err(|_| windows::core::Error::from_thread())?;

            return Ok(());
        }
        let background = look.glass;
        let key = (hwnd as usize, r.right, r.bottom, dpi, dark, look.accent as u32, background);
        let motion = Motion {
            style: if look.calm { smooth_motion::Style::Calm } else { smooth_motion::Style::Springy },
            speed: match look.speed {
                0 => smooth_motion::Speed::Relaxed,
                2 => smooth_motion::Speed::Snappy,
                _ => smooth_motion::Speed::Normal,
            },
            reduced: !animations(),
        };
        if self.scene.as_ref().is_none_or(|s| s.key != key) {
            let was_visible = self.scene.as_ref().is_some_and(|s| s.glass.visible());
            self.scene = None;
            let gfx = &self.gfx;
            let glass = Glass::new(gfx, (r.right as f32, r.bottom as f32))?;
            let live = DwmSetWindowAttribute(hwnd, DWMWA_USE_HOSTBACKDROPBRUSH as _, (&1u32 as *const u32).cast(), 4) >= 0;
            let mut wall = None;
            let backdrop = match (background, self.wall.as_ref().and_then(|v| v.bitmap.as_ref())) {
                (0, _) if live => Backdrop::Live,
                (0 | 1, Some(b)) => {
                    let layer = gfx.layer()?;
                    // Align the sample with the desktop behind this window.
                    let screen = self.wall.as_ref().unwrap().screen;
                    let mut window = RECT::default();
                    GetWindowRect(hwnd, &mut window);
                    let source =
                        rect((screen.left - window.left) as f32 / 8., (screen.top - window.top) as f32 / 8., (screen.right - screen.left) as f32 / 8., (screen.bottom - screen.top) as f32 / 8.);
                    layer.paint(r.right as f32 / 8., r.bottom as f32 / 8., 1., |p| p.image(b, source, 0., 1.))?;
                    layer.stretch()?;
                    let brush = layer.brush().cast()?;
                    wall = Some(layer);
                    Backdrop::Wallpaper(brush)
                }
                _ => Backdrop::Solid,
            };
            let style = GlassStyle::new(gfx, backdrop, k, (if dark { 1.0 } else { 0.55 }, 1.0), (0.0, 1.0))?;
            glass.style(&style, &pal)?;
            glass.move_to(Shape { rect: rect(pad, pad, w, h), radius: PANEL_RADIUS * k }, None)?;
            let layer = gfx.layer()?;
            let hover = Frame::new(gfx, (w, h), 0., pal.glow)?;
            let ring = Frame::new(gfx, (w, h), (2. * k).round(), pal.accent)?;
            let content = gfx.compositor.CreateContainerVisual()?;
            glass.pin(&content, w, h)?;
            content.Children()?.InsertAtTop(&layer.visual)?;
            content.Children()?.InsertAtTop(&hover.visual)?;
            content.Children()?.InsertAtTop(&ring.visual)?;
            glass.content.Children()?.InsertAtTop(&content)?;
            let target = gfx.compositor.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(windows::Win32::Foundation::HWND(hwnd), false)?;
            if was_visible {
                glass.show()?;
            }
            target.SetRoot(&glass.root)?;
            self.scene = Some(Scene { key, body: None, content, _wall: wall, style, tint: look.tint, glass, layer, ring, hover, _target: target });
        }
        let s = self.scene.as_mut().unwrap();
        if s.tint != look.tint {
            s.glass.style(&s.style, &pal)?;
            s.tint = look.tint;
        }
        let mut fixed = ops;
        let scroll = ops.iter().enumerate().find_map(|(i, op)| match *op {
            Draw::Scroll(r, page, at, max) => Some((i, area(r, 1.), page, at, max)),
            _ => None,
        });
        if s.body.as_ref().map(|b| b.key) != scroll.map(|(_, r, page, _, max)| (r, page, max)) {
            if let Some(old) = s.body.take() {
                s.content.Children()?.Remove(&old.clip)?;
            }
        }
        if let Some((i, r, page, at, max)) = scroll {
            let total = r.h + max as f32;
            let fresh = s.body.is_none();
            if fresh {
                let b = Body::new(&self.gfx, r, page, max, k)?;
                s.content.Children()?.InsertAtBottom(&b.clip)?;
                s.body = Some(b);
            }
            let b = s.body.as_mut().unwrap();
            b.layer.paint(r.w, total, k, |p| p.inner(rect(-r.x, at as f32 - r.y, w / k, total), |p| paint(p, &ops[..i], &pal, &accents, false)))?;
            if fresh {
                smooth_compose::parts::soft_edges(&self.gfx, &b.layer, &b.scroll.cast()?, 0., r.h * k, total * k, 26. * k)?;
            }
            if fresh || at != b.at {
                let spring = motion.follow().filter(|_| !fresh).map(|s| Spring::new(s.omega, 1.));
                smooth_compose::parts::glide(&b.scroll, 0., -(at as f32 * k).round(), spring)?;
                let height = b.thumb.Size()?.Y;
                let top = (r.h * k - height) * at as f32 / max as f32;
                smooth_compose::parts::glide(&b.thumb, ((r.w - 4.) * k).round(), top, spring)?;
                if !fresh {
                    let brush = self.gfx.compositor.CreateColorBrushWithColor(smooth_compose::glass::ui_color(pal.faint))?;
                    b.thumb.SetBrush(&brush)?;
                    smooth_compose::glass::fade(&b.thumb, Some(1.), 0., Duration::from_millis(300), Duration::from_millis(600))?;
                }
                b.at = at;
            }
            fixed = &ops[i + 1..];
        }
        s.layer.paint(w / k, h / k, k, |p| paint(p, fixed, &pal, &accents, false))?;
        if let Some(r) = ops.iter().find_map(|op| if let Draw::Ring(r) = op { Some(*r) } else { None }) {
            s.ring.go(area(r, k), 12. * k, motion.follow(), Duration::ZERO)?;
        } else {
            s.ring.hide(Duration::ZERO)?;
        }
        // Smooth glides the highlight within a row or column, never across the page.
        if let Some((r, radius)) = ops.iter().find_map(|op| match *op {
            Draw::Hover(r, q) => Some((area(r, k), q * k)),
            _ => None,
        }) {
            let spring = motion
                .follow()
                .filter(|_| {
                    s.hover.at().is_some_and(|a| {
                        let (dx, dy) = ((a.cx() - r.cx()).abs(), (a.cy() - r.cy()).abs());
                        (a.w - r.w).abs() < 1. && dx.min(dy) < 1. && dx.hypot(dy) < r.w.max(r.h) * 1.6
                    })
                })
                .map(|s| Spring::new(s.omega, 1.));
            s.hover.go(r, radius, spring, motion.content_in())?;
        } else {
            s.hover.hide(motion.content_out())?;
        }
        if !s.glass.visible() {
            s.glass.pop_in((pad + w * 0.5, pad + h * 0.5), motion.popover())?;
        }
        Ok(())
    }
}
pub fn release(mode: i32) {
    DESKTOP.with_borrow_mut(|slot| {
        if mode == 1 {
            if let Some(d) = slot {
                if let Some(s) = &d.scene {
                    let _ = s.glass.hide();
                }
                d.gfx.trim();
            }
        } else {
            *slot = None
        }
    });
}
unsafe fn redirect(hwnd: HWND, software: bool) {
    let before = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
    let bit = WS_EX_NOREDIRECTIONBITMAP as isize;
    let after = if software { before & !bit } else { before | bit };
    if before != after {
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, after);
    }
}
pub unsafe fn present(hwnd: HWND, path: Option<&str>, look: &Look, draw: impl FnOnce()) -> bool {
    let t = UI.with_borrow(|s| s.theme);
    let solid;
    let look = if !t.transparency && path.is_none() {
        solid = Look { glass: 2, ..look.clone() };
        &solid
    } else {
        look
    };
    if t.hc || FAILED.get() {
        DESKTOP.with_borrow_mut(|slot| {
            if let Some(d) = slot {
                d.scene = None;
            }
        });
        redirect(hwnd, true);
        return false;
    }
    if path.is_none() {
        redirect(hwnd, false);
    }
    LIST.set(Some(vec![]));
    draw();
    let ops = LIST.take().unwrap();
    let result = DESKTOP.with_borrow_mut(|slot| -> Result<()> {
        if slot.is_none() {
            *slot = Some(Desktop::new()?);
        }
        slot.as_mut().unwrap().present(hwnd, path, &ops, t.colors[0] < 0x808080, t.colors[9], look)
    });
    if let Err(e) = result {
        if path.is_none() {
            redirect(hwnd, true);
            FAILED.set(true);
            crate::panel::refresh(hwnd, false);
        }
        eprintln!("Smooth composition failed: {e}");
        DESKTOP.with_borrow_mut(|slot| {
            if let Some(d) = slot {
                d.scene = None;
                d.gfx.recover();
            }
        });
        return false;
    }
    true
}

#[test]
#[ignore = "uses the local Windows compositor"]
fn desktop_composition() {
    unsafe {
        let _apartment = crate::support::Apartment::enter(false);
        let hwnd = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW,
            windows_sys::core::w!("STATIC"),
            windows_sys::core::w!("Test"),
            WS_POPUP,
            0,
            0,
            880,
            620,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        );
        assert!(!hwnd.is_null());
        let mut d = Desktop::new().unwrap();
        set_padding(42);
        SetWindowPos(hwnd, std::ptr::null_mut(), 0, 0, 964, 704, SWP_NOZORDER | SWP_NOACTIVATE);
        assert_eq!(settings_dpi(hwnd), 96);
        d.wall = Some(wallpaper::Wall {
            screen: super::rect(0, 0, 1920, 1080),
            monitor: MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) as usize,
            bitmap: Some(Bitmap::new(8, 8, vec![255; 8 * 8 * 4])),
            accent: Some(rgb(0x84a4ff)),
        });
        for glass in 0..=2 {
            for theme in 0..=2 {
                for at in [0, 20, 48] {
                    let look = Look { glass, theme, accent: glass + theme, tint: 40 + at, calm: theme == 1, speed: glass, font: "Arial".into() };
                    d.present(
                        hwnd,
                        None,
                        &[
                            Draw::Box(super::rect(242, 100 - at, 854, 156 - at), 14., 2, 0.),
                            Draw::Swatch(super::rect(750, 106 - at, 776, 132 - at), 2, true),
                            Draw::Scroll(super::rect(232, 66, 867, 604), 27, at, 48),
                            Draw::Ring(super::rect(12, 66, 204, 103)),
                        ],
                        true,
                        0x55bcff,
                        &look,
                    )
                    .unwrap();
                    let scene = d.scene.as_ref().unwrap();
                    assert_eq!(scene.body.as_ref().unwrap().at, at);
                    assert_eq!(scene.tint, look.tint);
                    assert_eq!(scene.glass.target().rect, rect(42., 42., 880., 620.));
                }
            }
        }
        let scene = d.scene.as_ref().unwrap();
        scene.glass.hide().unwrap();
        set_padding(0);
        drop(d);
        DestroyWindow(hwnd);
    }
}
