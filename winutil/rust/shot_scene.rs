//! Retain one frozen desktop texture. The bright crop samples the same brush.
//! Mouse motion changes clips only, without queuing a full-window paint.
use super::*;
use smooth_compose::{Bitmap, Layer};
use windows::{
    core::{Interface, Result},
    Win32::System::WinRT::Composition::ICompositorDesktopInterop,
    UI::{
        Color,
        Composition::{Desktop::DesktopWindowTarget, InsetClip, SpriteVisual},
    },
};

pub(super) struct Scene {
    _target: DesktopWindowTarget,
    _desktop: Layer,
    edge: InsetClip,
    crop: InsetClip,
    ink: Layer,
    panels: [Layer; 2],
}

fn position(v: &SpriteVisual, x: i32, y: i32) -> Result<()> {
    let mut at = v.Offset()?;
    at.X = x as f32;
    at.Y = y as f32;
    v.SetOffset(at)
}

fn upload(layer: &Layer, image: &mut Surface) -> Result<()> {
    let (w, h) = (image.w, image.h);
    let mut result = Ok(());
    layer.paint(w as _, h as _, 1., |p| result = p.dib(w as _, h as _, image.pixels()))?;
    result
}

impl Scene {
    pub(super) unsafe fn new(s: &mut Selection) -> Result<Self> {
        let gfx = crate::render::composition::screenshot_gfx()?;
        let c = &gfx.compositor;
        let root = c.CreateContainerVisual()?;
        let children = root.Children()?;
        let desktop = gfx.layer()?;
        upload(&desktop, &mut s.image)?;
        children.InsertAtTop(&desktop.visual)?;
        let size = desktop.visual.Size()?;
        let sprite = |color: Color| -> Result<SpriteVisual> {
            let v = c.CreateSpriteVisual()?;
            v.SetSize(size)?;
            v.SetBrush(&c.CreateColorBrushWithColor(color)?)?;
            children.InsertAtTop(&v)?;
            Ok(v)
        };
        sprite(Color { A: DIM_ALPHA, R: 0, G: 0, B: 0 })?;
        let white = sprite(Color { A: 255, R: 255, G: 255, B: 255 })?;
        let edge = c.CreateInsetClip()?;
        white.SetClip(&edge)?;
        let bright = c.CreateSpriteVisual()?;
        bright.SetSize(size)?;
        bright.SetBrush(desktop.brush())?;
        let crop = c.CreateInsetClip()?;
        bright.SetClip(&crop)?;
        children.InsertAtTop(&bright)?;
        let ink = gfx.layer()?;
        let panels = [gfx.layer()?, gfx.layer()?];
        for layer in [&ink, &panels[0], &panels[1]] {
            children.InsertAtTop(&layer.visual)?;
        }
        let target = c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(windows::Win32::Foundation::HWND(s.hwnd), false)?;
        let scene = Self { _target: target, _desktop: desktop, edge, crop, ink, panels };
        scene.selection(s)?;
        scene._target.SetRoot(&root)?;
        Ok(scene)
    }
    pub(super) fn selection(&self, s: &Selection) -> Result<()> {
        let r = if s.ready() { shift(s.area, -s.origin.x, -s.origin.y) } else { RECT::default() };
        let margin = i32::from(s.ready());
        for (clip, d) in [(&self.edge, margin), (&self.crop, 0)] {
            clip.SetLeftInset((r.left - d).max(0) as _)?;
            clip.SetTopInset((r.top - d).max(0) as _)?;
            clip.SetRightInset((s.image.w - r.right - d).max(0) as _)?;
            clip.SetBottomInset((s.image.h - r.bottom - d).max(0) as _)?;
        }
        Ok(())
    }
    pub(super) unsafe fn update(&self, s: &mut Selection) -> Result<()> {
        // WS_EX_NOREDIRECTIONBITMAP can leave PAINTSTRUCT.rcPaint empty.
        // Track the two layers independently of the GDI update region.
        self.selection(s)?;
        let r = shift(s.area, -s.origin.x, -s.origin.y);
        let visible = s.ready() && !s.ink.empty();
        self.ink.visual.SetIsVisible(visible)?;
        if std::mem::take(&mut s.ink_dirty) && visible {
            let out = s.annotated().ok_or(windows::Win32::Foundation::E_OUTOFMEMORY)?;
            upload(&self.ink, out)?;
            position(&self.ink.visual, r.left, r.top)?;
        }
        if !std::mem::take(&mut s.panels_dirty) {
            return Ok(());
        }
        let panels = s.panels();
        for (i, layer) in self.panels.iter().enumerate() {
            let Some(&(r, d)) = panels.get(i) else {
                layer.visual.SetIsVisible(false)?;
                continue;
            };
            let mut pixels = vec![0x303038; (r.w * r.h) as usize];
            s.paint_panel(i, r, &mut pixels, r.w as _, r.h as _);
            let bytes = pixels.into_iter().flat_map(|p| (p | 0xff000000).to_le_bytes()).collect();
            let bitmap = Bitmap::new(r.w, r.h, bytes);
            layer.paint(r.w as _, r.h as _, 1., |p| p.image(&bitmap, smooth_shapes::rect(0., 0., r.w as _, r.h as _), d as f32 / 2., 1.))?;
            position(&layer.visual, r.x - s.origin.x, r.y - s.origin.y)?;
            layer.visual.SetIsVisible(true)?;
        }
        Ok(())
    }
}
