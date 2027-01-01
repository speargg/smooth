//! Draws what egui made with Direct3D 11. OpenGL's driver takes some 50 MB in every program and never gives them back; this one takes a
//! third of that, and all of it can be let go while nothing is on the screen.

use eframe::egui::{
    self, Color32, ColorImage, ImageData, Rect, TextureId, TextureOptions,
    epaint::{ClippedPrimitive, Primitive, Vertex, textures::{TextureFilter, TextureWrapMode, TexturesDelta}},
};
use std::{collections::HashMap, sync::Arc};
use windows::{
    Win32::{
        Foundation::{HMODULE, HWND},
        Graphics::{
            Direct3D::*,
            Direct3D11::*,
            Dxgi::{Common::*, *},
        },
    },
    core::{Interface, Result, s},
};

const CORNER: &[u8] = include_bytes!("../shaders/corner.bin");
const FILL: &[u8] = include_bytes!("../shaders/fill.bin");

/// How wide or high a picture can be, on every card that's asked for here.
pub const SIDE: usize = 16384;

/// A picture as egui gave it. The card's own copy is gone after a rest, and after its driver was renewed or fell over.
struct Picture {
    image: Arc<ColorImage>,
    how: TextureOptions,
}

/// All of them, by what egui calls them.
#[derive(Default)]
pub struct Album(HashMap<TextureId, Picture>);

impl Album {
    /// Takes in what's new and what changed, and says which. What was dropped is still in `delta`, as this frame may show it.
    fn take(&mut self, delta: &mut TexturesDelta) -> Vec<TextureId> {
        let mut changed = Vec::new();
        for (id, parts) in delta.set.drain() {
            for part in parts {
                let ImageData::Color(image) = part.image;
                match (part.pos, self.0.get_mut(&id)) {
                    (Some([x, y]), Some(whole)) => {
                        let [wide, high] = image.resolution();
                        let all = whole.image.width();
                        let dots = Arc::make_mut(&mut whole.image).pixels_mut();
                        for row in 0..high {
                            let to = (y + row) * all + x;
                            dots[to..to + wide].copy_from_slice(&image.pixels()[row * wide..][..wide]);
                        }
                        whole.how = part.options;
                    }
                    // A part of something that isn't there. Egui never does that.
                    (Some(_), None) => continue,
                    (None, _) => _ = self.0.insert(id, Picture { image, how: part.options }),
                }
            }
            changed.push(id);
        }
        changed
    }

    /// While nothing is drawn: what was dropped goes right away, rather than with the next frame that's seen. What changed goes from the
    /// card as well, so that it's given to it anew.
    pub fn tidy(&mut self, delta: &mut TexturesDelta, drawer: Option<&mut Drawer>) {
        let mut old = self.take(delta);
        for id in delta.free.drain() {
            self.0.remove(&id);
            old.push(id);
        }
        if let Some(drawer) = drawer {
            for id in old {
                drawer.shown.remove(&id);
            }
        }
    }
}

struct Shown {
    view: ID3D11ShaderResourceView,
    texture: ID3D11Texture2D,
    size: [usize; 2],
    layers: bool,
    how: TextureOptions,
}

/// Room on the card for corners or for the order they're in, which grows when it has to.
struct Room {
    buffer: Option<ID3D11Buffer>,
    many: usize,
    kind: D3D11_BIND_FLAG,
}

impl Room {
    fn fill<T: Copy>(&mut self, card: &Card, parts: &[&[T]]) -> Result<Option<ID3D11Buffer>> {
        let many = parts.iter().map(|part| part.len()).sum::<usize>();
        if many == 0 {
            return Ok(None);
        }
        unsafe {
            if self.buffer.is_none() || self.many < many {
                self.many = many.next_power_of_two().max(1024);
                self.buffer = None;
                let about = D3D11_BUFFER_DESC { ByteWidth: (self.many * size_of::<T>()) as u32, Usage: D3D11_USAGE_DYNAMIC, BindFlags: self.kind.0 as u32, CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32, ..Default::default() };
                card.device.CreateBuffer(&about, None, Some(&mut self.buffer))?;
            }
            let Some(buffer) = &self.buffer else { return Ok(None) };
            let mut there = D3D11_MAPPED_SUBRESOURCE::default();
            card.does.Map(buffer, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut there))?;
            let mut to = there.pData.cast::<T>();
            for part in parts {
                std::ptr::copy_nonoverlapping(part.as_ptr(), to, part.len());
                to = to.add(part.len());
            }
            card.does.Unmap(buffer, 0);
        }
        Ok(self.buffer.clone())
    }
}

#[derive(Clone)]
pub struct Card {
    device: ID3D11Device,
    does: ID3D11DeviceContext,
}

/// Everything on the graphics card.
pub struct Drawer {
    card: Card,
    chain: Option<IDXGISwapChain>,
    target: Option<ID3D11RenderTargetView>,
    paper: Option<ID3D11Texture2D>,
    size: [u32; 2],
    corner: ID3D11VertexShader,
    fill: ID3D11PixelShader,
    layout: ID3D11InputLayout,
    blend: ID3D11BlendState,
    /// Takes away what's there, for corners that Windows doesn't make round.
    cut: Option<ID3D11BlendState>,
    raster: ID3D11RasterizerState,
    screen: ID3D11Buffer,
    corners: Room,
    order: Room,
    shown: HashMap<TextureId, Shown>,
    ways: Vec<(TextureOptions, ID3D11SamplerState)>,
}

fn made<T>(what: Option<T>) -> Result<T> {
    what.ok_or_else(|| windows::Win32::Foundation::E_FAIL.into())
}

impl Card {
    /// The one Windows prefers. If there's none, or its driver is broken, Windows draws by itself.
    pub fn find() -> Result<Self> {
        let mut last = windows::Win32::Foundation::E_FAIL.into();
        for kind in [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP] {
            // The driver would otherwise have threads of its own, to be quicker with far more than there is here.
            for how in [D3D11_CREATE_DEVICE_PREVENT_INTERNAL_THREADING_OPTIMIZATIONS, D3D11_CREATE_DEVICE_FLAG(0)] {
                let (mut device, mut does) = (None, None);
                let levels = [D3D_FEATURE_LEVEL_11_0];
                match unsafe { D3D11CreateDevice(None, kind, HMODULE::default(), how, Some(&levels), D3D11_SDK_VERSION, Some(&mut device), None, Some(&mut does)) } {
                    Ok(()) => return Ok(Self { device: made(device)?, does: made(does)? }),
                    Err(why) => last = why,
                }
            }
        }
        Err(last)
    }
}

/// What's outside the round corners of a picture of that size: clear at the corner, and over the width of a dot nothing's taken away.
fn outside([wide, high]: [f32; 2], round: f32, half: f32) -> (Vec<Vertex>, Vec<u32>) {
    const STEPS: u32 = 16;
    let (mut dots, mut order) = (Vec::new(), Vec::new());
    for (x, y, right, down) in [(0.0, 0.0, 1.0, 1.0), (wide, 0.0, -1.0, 1.0), (0.0, high, 1.0, -1.0), (wide, high, -1.0, -1.0)] {
        let first = dots.len() as u32;
        let mut dot = |across: f32, along: f32, color| dots.push(Vertex { pos: egui::pos2(x + right * across, y + down * along), uv: egui::Pos2::ZERO, color });
        // A little past the corner, so that the ends of the curve are covered too.
        dot(-1.0, -1.0, Color32::TRANSPARENT);
        for step in 0..=STEPS {
            let (sin, cos) = (std::f32::consts::FRAC_PI_2 * step as f32 / STEPS as f32).sin_cos();
            for (far, color) in [(round + half, Color32::TRANSPARENT), (round - half, Color32::WHITE)] {
                dot(round - far * cos, round - far * sin, color);
            }
        }
        for step in 0..STEPS {
            let at = first + 1 + 2 * step;
            order.extend([first, at, at + 2, at, at + 1, at + 2, at + 1, at + 3, at + 2]);
        }
    }
    (dots, order)
}

impl Drawer {
    /// Without a window it draws on paper that only `read` sees.
    pub fn with(card: Card, window: Option<isize>, size: [u32; 2]) -> Result<Self> {
        unsafe {
            let (mut corner, mut fill, mut layout, mut blend, mut raster, mut screen) = (None, None, None, None, None, None);
            card.device.CreateVertexShader(CORNER, None, Some(&mut corner))?;
            card.device.CreatePixelShader(FILL, None, Some(&mut fill))?;
            let part = |name, format, at| D3D11_INPUT_ELEMENT_DESC { SemanticName: name, SemanticIndex: 0, Format: format, InputSlot: 0, AlignedByteOffset: at, InputSlotClass: D3D11_INPUT_PER_VERTEX_DATA, InstanceDataStepRate: 0 };
            let parts = [part(s!("POSITION"), DXGI_FORMAT_R32G32_FLOAT, 0), part(s!("TEXCOORD"), DXGI_FORMAT_R32G32_FLOAT, 8), part(s!("COLOR"), DXGI_FORMAT_R8G8B8A8_UNORM, 16)];
            card.device.CreateInputLayout(&parts, CORNER, Some(&mut layout))?;
            // Colours come already dimmed by how solid they are.
            let mut how = D3D11_BLEND_DESC::default();
            how.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
                BlendEnable: true.into(),
                SrcBlend: D3D11_BLEND_ONE, DestBlend: D3D11_BLEND_INV_SRC_ALPHA, BlendOp: D3D11_BLEND_OP_ADD,
                SrcBlendAlpha: D3D11_BLEND_INV_DEST_ALPHA, DestBlendAlpha: D3D11_BLEND_ONE, BlendOpAlpha: D3D11_BLEND_OP_ADD,
                RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
            };
            card.device.CreateBlendState(&how, Some(&mut blend))?;
            card.device.CreateRasterizerState(&D3D11_RASTERIZER_DESC { FillMode: D3D11_FILL_SOLID, CullMode: D3D11_CULL_NONE, ScissorEnable: true.into(), DepthClipEnable: true.into(), ..Default::default() }, Some(&mut raster))?;
            card.device.CreateBuffer(&D3D11_BUFFER_DESC { ByteWidth: 16, Usage: D3D11_USAGE_DEFAULT, BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32, ..Default::default() }, None, Some(&mut screen))?;
            let chain = window.map(|window| -> Result<IDXGISwapChain> {
                let from: IDXGIFactory = card.device.cast::<IDXGIDevice>()?.GetAdapter()?.GetParent()?;
                let window = HWND(window as *mut _);
                // The old way of getting a picture to the screen. It's the one where what isn't drawn on stays clear.
                let about = DXGI_SWAP_CHAIN_DESC {
                    BufferDesc: DXGI_MODE_DESC { Width: size[0], Height: size[1], Format: DXGI_FORMAT_R8G8B8A8_UNORM, ..Default::default() },
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                    BufferCount: 1,
                    OutputWindow: window,
                    Windowed: true.into(),
                    SwapEffect: DXGI_SWAP_EFFECT_DISCARD,
                    Flags: 0,
                };
                let mut chain = None;
                from.CreateSwapChain(&card.device, &about, &mut chain).ok()?;
                // Alt and Enter are the app's own.
                from.MakeWindowAssociation(window, DXGI_MWA_NO_ALT_ENTER | DXGI_MWA_NO_WINDOW_CHANGES)?;
                made(chain)
            });
            let mut this = Self {
                chain: chain.transpose()?,
                target: None,
                paper: None,
                size: [0, 0],
                corner: made(corner)?, fill: made(fill)?, layout: made(layout)?, blend: made(blend)?, cut: None, raster: made(raster)?, screen: made(screen)?,
                corners: Room { buffer: None, many: 0, kind: D3D11_BIND_VERTEX_BUFFER },
                order: Room { buffer: None, many: 0, kind: D3D11_BIND_INDEX_BUFFER },
                shown: HashMap::default(),
                ways: Vec::new(),
                card,
            };
            this.fit(size)?;
            Ok(this)
        }
    }

    /// Makes the picture as big as the window.
    fn fit(&mut self, size: [u32; 2]) -> Result<()> {
        let size = size.map(|side| side.max(1));
        if self.size == size && self.target.is_some() {
            return Ok(());
        }
        unsafe {
            self.card.does.OMSetRenderTargets(None, None);
            (self.target, self.paper) = (None, None);
            let paper: ID3D11Texture2D = match &self.chain {
                Some(chain) => {
                    if self.size != [0, 0] {
                        chain.ResizeBuffers(0, size[0], size[1], DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG(0))?;
                    }
                    chain.GetBuffer(0)?
                }
                None => {
                    let about = D3D11_TEXTURE2D_DESC { Width: size[0], Height: size[1], MipLevels: 1, ArraySize: 1, Format: DXGI_FORMAT_R8G8B8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, Usage: D3D11_USAGE_DEFAULT, BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32, ..Default::default() };
                    let mut paper = None;
                    self.card.device.CreateTexture2D(&about, None, Some(&mut paper))?;
                    made(paper)?
                }
            };
            self.card.device.CreateRenderTargetView(&paper, None, Some(&mut self.target))?;
            (self.size, self.paper) = (size, Some(paper));
        }
        Ok(())
    }

    fn show(&mut self, id: TextureId, picture: &Picture) -> Result<()> {
        let layers = picture.how.mipmap_mode.is_some();
        let (size, dots) = (picture.image.resolution(), picture.image.pixels());
        let line = (size[0] * 4) as u32;
        if let Some(there) = self.shown.get_mut(&id).filter(|there| there.size == size && there.layers == layers) {
            there.how = picture.how;
            unsafe {
                self.card.does.UpdateSubresource(&there.texture, 0, None, dots.as_ptr().cast(), line, 0);
                if layers {
                    self.card.does.GenerateMips(&there.view);
                }
            }
            return Ok(());
        }
        let bind = if layers { D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0 } else { D3D11_BIND_SHADER_RESOURCE.0 };
        let about = D3D11_TEXTURE2D_DESC {
            Width: size[0] as u32, Height: size[1] as u32,
            // Nought is all of them, down to a single dot.
            MipLevels: if layers { 0 } else { 1 },
            ArraySize: 1, Format: DXGI_FORMAT_R8G8B8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, Usage: D3D11_USAGE_DEFAULT, BindFlags: bind as u32,
            MiscFlags: if layers { D3D11_RESOURCE_MISC_GENERATE_MIPS.0 as u32 } else { 0 },
            ..Default::default()
        };
        unsafe {
            let (mut texture, mut view) = (None, None);
            self.card.device.CreateTexture2D(&about, None, Some(&mut texture))?;
            let texture = made(texture)?;
            self.card.does.UpdateSubresource(&texture, 0, None, dots.as_ptr().cast(), line, 0);
            self.card.device.CreateShaderResourceView(&texture, None, Some(&mut view))?;
            let view = made(view)?;
            if layers {
                self.card.does.GenerateMips(&view);
            }
            self.shown.insert(id, Shown { view, texture, size, layers, how: picture.how });
        }
        Ok(())
    }

    fn way(&mut self, how: TextureOptions) -> Result<ID3D11SamplerState> {
        if let Some((_, way)) = self.ways.iter().find(|(one, _)| *one == how) {
            return Ok(way.clone());
        }
        // Three choices in one number: between the layers, close by, and from afar.
        let smooth = |filter: TextureFilter| i32::from(filter == TextureFilter::Linear);
        let filter = D3D11_FILTER(how.mipmap_mode.map_or(0, smooth) | smooth(how.magnification) << 2 | smooth(how.minification) << 4);
        let edge = match how.wrap_mode {
            TextureWrapMode::ClampToEdge => D3D11_TEXTURE_ADDRESS_CLAMP,
            TextureWrapMode::Repeat => D3D11_TEXTURE_ADDRESS_WRAP,
            TextureWrapMode::MirroredRepeat => D3D11_TEXTURE_ADDRESS_MIRROR,
        };
        let about = D3D11_SAMPLER_DESC { Filter: filter, AddressU: edge, AddressV: edge, AddressW: edge, MaxAnisotropy: 1, ComparisonFunc: D3D11_COMPARISON_NEVER, MaxLOD: f32::MAX, ..Default::default() };
        let mut way = None;
        unsafe { self.card.device.CreateSamplerState(&about, Some(&mut way))? };
        let way = made(way)?;
        self.ways.push((how, way.clone()));
        Ok(way)
    }

    /// One frame, on a page of that one colour. It's only seen after `present`.
    pub fn draw(&mut self, size: [u32; 2], scale: f32, page: [f32; 4], shapes: &[ClippedPrimitive], album: &mut Album, delta: &mut TexturesDelta) -> Result<()> {
        self.fit(size)?;
        for id in album.take(delta) {
            self.show(id, &album.0[&id])?;
        }
        // Right after a rest there's nothing here yet.
        for shape in shapes {
            if let Primitive::Mesh(mesh) = &shape.primitive
                && !self.shown.contains_key(&mesh.texture_id)
                && let Some(picture) = album.0.get(&mesh.texture_id)
            {
                self.show(mesh.texture_id, picture)?;
            }
        }
        let meshes = || shapes.iter().filter_map(|shape| if let Primitive::Mesh(mesh) = &shape.primitive { Some(mesh) } else { None });
        let corners = self.corners.fill::<Vertex>(&self.card, &meshes().map(|mesh| mesh.vertices.as_slice()).collect::<Vec<_>>())?;
        let order = self.order.fill::<u32>(&self.card, &meshes().map(|mesh| mesh.indices.as_slice()).collect::<Vec<_>>())?;
        let does = self.card.does.clone();
        let [wide, high] = self.size.map(|side| side as f32);
        unsafe {
            does.ClearRenderTargetView(self.target.as_ref().ok_or(windows::Win32::Foundation::E_FAIL)?, &page);
            does.UpdateSubresource(&self.screen, 0, None, [wide / scale, high / scale, high, 0.0].as_ptr().cast(), 0, 0);
            does.OMSetRenderTargets(Some(&[self.target.clone()]), None);
            does.OMSetBlendState(&self.blend, None, u32::MAX);
            does.RSSetState(&self.raster);
            does.RSSetViewports(Some(&[D3D11_VIEWPORT { TopLeftX: 0.0, TopLeftY: 0.0, Width: wide, Height: high, MinDepth: 0.0, MaxDepth: 1.0 }]));
            does.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            does.IASetInputLayout(&self.layout);
            does.IASetVertexBuffers(0, 1, Some(&corners), Some(&(size_of::<Vertex>() as u32)), Some(&0));
            does.IASetIndexBuffer(order.as_ref(), DXGI_FORMAT_R32_UINT, 0);
            does.VSSetShader(&self.corner, None);
            does.VSSetConstantBuffers(0, Some(&[Some(self.screen.clone())]));
            does.PSSetShader(&self.fill, None);
            does.PSSetConstantBuffers(0, Some(&[Some(self.screen.clone())]));
        }
        let (mut from, mut base, mut before) = (0, 0, None);
        for ClippedPrimitive { clip_rect, primitive } in shapes {
            let Primitive::Mesh(mesh) = primitive else { continue };
            let part = cut(*clip_rect, scale, self.size);
            if let Some(shown) = self.shown.get(&mesh.texture_id)
                && part.right > part.left && part.bottom > part.top
            {
                let (view, how) = (shown.view.clone(), shown.how);
                if before != Some(mesh.texture_id) {
                    let way = self.way(how)?;
                    unsafe {
                        does.PSSetShaderResources(0, Some(&[Some(view)]));
                        does.PSSetSamplers(0, Some(&[Some(way)]));
                    }
                    before = Some(mesh.texture_id);
                }
                unsafe {
                    does.RSSetScissorRects(Some(&[part]));
                    does.DrawIndexed(mesh.indices.len() as u32, from, base);
                }
            }
            from += mesh.indices.len() as u32;
            base += mesh.vertices.len() as i32;
        }
        for id in delta.free.drain() {
            self.shown.remove(&id);
            album.0.remove(&id);
        }
        Ok(())
    }

    /// Makes the corners of the whole picture round, that far in points. What's outside becomes clear, and the edge is smooth.
    pub fn round(&mut self, far: f32, scale: f32) -> Result<()> {
        if self.cut.is_none() {
            let mut how = D3D11_BLEND_DESC::default();
            how.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
                BlendEnable: true.into(),
                SrcBlend: D3D11_BLEND_ZERO, DestBlend: D3D11_BLEND_SRC_ALPHA, BlendOp: D3D11_BLEND_OP_ADD,
                SrcBlendAlpha: D3D11_BLEND_ZERO, DestBlendAlpha: D3D11_BLEND_SRC_ALPHA, BlendOpAlpha: D3D11_BLEND_OP_ADD,
                RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
            };
            unsafe { self.card.device.CreateBlendState(&how, Some(&mut self.cut))? };
        }
        // Egui's own picture of the letters. Its first dot is white, so only the colour of the corners counts.
        let Some(shown) = self.shown.get(&TextureId::default()) else { return Ok(()) };
        let view = shown.view.clone();
        let size = self.size.map(|side| side as f32 / scale);
        let (dots, order) = outside(size, far, 0.5 / scale);
        let corners = self.corners.fill::<Vertex>(&self.card, &[&dots])?;
        let many = order.len() as u32;
        let order = self.order.fill::<u32>(&self.card, &[&order])?;
        let does = &self.card.does;
        unsafe {
            does.OMSetBlendState(self.cut.as_ref(), None, u32::MAX);
            does.IASetVertexBuffers(0, 1, Some(&corners), Some(&(size_of::<Vertex>() as u32)), Some(&0));
            does.IASetIndexBuffer(order.as_ref(), DXGI_FORMAT_R32_UINT, 0);
            does.PSSetShaderResources(0, Some(&[Some(view)]));
            does.RSSetScissorRects(Some(&[cut(Rect::EVERYTHING, scale, self.size)]));
            does.DrawIndexed(many, 0, 0);
        }
        Ok(())
    }

    /// Shows it, in step with the screen. `false` if Windows threw it away, as nobody could have seen it.
    pub fn present(&self) -> Result<bool> {
        self.send(1, DXGI_PRESENT(0))
    }

    /// Whether Windows would show the next one.
    pub fn shows(&self) -> bool {
        self.send(0, DXGI_PRESENT_TEST).unwrap_or(true)
    }

    fn send(&self, beat: u32, how: DXGI_PRESENT) -> Result<bool> {
        let Some(chain) = &self.chain else { return Ok(true) };
        let said = unsafe { chain.Present(beat, how) };
        said.ok()?;
        Ok(said != windows::Win32::Foundation::DXGI_STATUS_OCCLUDED)
    }

    /// What was drawn, for tests.
    #[allow(dead_code)]
    pub fn read(&self) -> Result<egui::ColorImage> {
        let [wide, high] = self.size.map(|side| side as usize);
        let about = D3D11_TEXTURE2D_DESC { Width: wide as u32, Height: high as u32, MipLevels: 1, ArraySize: 1, Format: DXGI_FORMAT_R8G8B8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, Usage: D3D11_USAGE_STAGING, CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32, ..Default::default() };
        let mut dots = Vec::with_capacity(wide * high);
        unsafe {
            let mut copy = None;
            self.card.device.CreateTexture2D(&about, None, Some(&mut copy))?;
            let copy = made(copy)?;
            self.card.does.CopyResource(&copy, self.paper.as_ref().ok_or(windows::Win32::Foundation::E_FAIL)?);
            let mut there = D3D11_MAPPED_SUBRESOURCE::default();
            self.card.does.Map(&copy, 0, D3D11_MAP_READ, 0, Some(&mut there))?;
            for row in 0..high {
                let row = std::slice::from_raw_parts(there.pData.cast::<u8>().add(row * there.RowPitch as usize), wide * 4);
                dots.extend(row.chunks_exact(4).map(|dot| Color32::from_rgba_premultiplied(dot[0], dot[1], dot[2], dot[3])));
            }
            self.card.does.Unmap(&copy, 0);
        }
        Ok(egui::ColorImage::new([wide, high], dots))
    }
}

impl Drop for Drawer {
    /// The driver keeps what was let go until it's told to do what it still has to.
    fn drop(&mut self) {
        (self.target, self.paper) = (None, None);
        self.shown.clear();
        unsafe {
            self.card.does.ClearState();
            self.card.does.Flush();
        }
    }
}

/// The part of the window that may be drawn on, in whole dots.
fn cut(clip: Rect, scale: f32, [wide, high]: [u32; 2]) -> windows::Win32::Foundation::RECT {
    let dots = |at: f32, from: i32, most: u32| ((at * scale).round() as i32).clamp(from, (most as i32).max(from));
    let (left, top) = (dots(clip.min.x, 0, wide), dots(clip.min.y, 0, high));
    windows::Win32::Foundation::RECT { left, top, right: dots(clip.max.x, left, wide), bottom: dots(clip.max.y, top, high) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Context, RawInput, pos2, vec2};

    fn dot(image: &egui::ColorImage, x: usize, y: usize) -> [u8; 4] {
        image.pixels()[y * image.width() + x].to_array()
    }

    /// Letters, a picture, half clear colours and an edge to stay within, on a card that's let go of and taken up again.
    #[test]
    fn a_rest_changes_nothing_in_the_picture() {
        let ctx = Context::default();
        let two = egui::ColorImage::new([2, 1], vec![Color32::RED, Color32::BLUE]);
        let picture = ctx.load_texture("two", two, TextureOptions::NEAREST);
        let (mut album, mut delta) = (Album::default(), TexturesDelta::default());
        let frame = |album: &mut Album, delta: &mut TexturesDelta, drawer: &mut Drawer| {
            let input = RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(200.0, 100.0))), ..Default::default() };
            let out = ctx.run_ui(input, |ui| {
                let paint = ui.painter();
                paint.rect_filled(Rect::from_min_size(pos2(10.0, 10.0), vec2(50.0, 50.0)), 0.0, Color32::from_rgb(63, 130, 238));
                paint.rect_filled(Rect::from_min_size(pos2(70.0, 10.0), vec2(20.0, 20.0)), 0.0, Color32::from_rgba_premultiplied(100, 0, 0, 100));
                paint.image(picture.id(), Rect::from_min_size(pos2(100.0, 10.0), vec2(40.0, 20.0)), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                paint.with_clip_rect(Rect::from_min_size(pos2(150.0, 0.0), vec2(20.0, 100.0))).rect_filled(Rect::from_min_size(pos2(140.0, 10.0), vec2(50.0, 20.0)), 0.0, Color32::GREEN);
                paint.text(pos2(10.0, 80.0), egui::Align2::LEFT_CENTER, "Letters", egui::FontId::proportional(18.0), Color32::WHITE);
            });
            delta.append(out.textures_delta);
            drawer.draw([200, 100], 1.0, [0.0; 4], &ctx.tessellate(out.shapes, 1.0), album, delta).unwrap();
            drawer.read().unwrap()
        };
        let mut drawer = Drawer::with(Card::find().unwrap(), None, [200, 100]).unwrap();
        frame(&mut album, &mut delta, &mut drawer);
        let before = frame(&mut album, &mut delta, &mut drawer);
        assert_eq!(dot(&before, 0, 0), [0; 4], "what isn't drawn on stays clear");
        assert_eq!(dot(&before, 30, 30), [63, 130, 238, 255]);
        assert_eq!(dot(&before, 80, 20), [100, 0, 0, 100]);
        assert_eq!([dot(&before, 105, 20), dot(&before, 135, 20)], [[255, 0, 0, 255], [0, 0, 255, 255]]);
        assert_eq!([145, 160, 175].map(|x| dot(&before, x, 20)[1]), [0, 255, 0]);
        assert!((10..70).any(|x| dot(&before, x, 80)[3] > 200), "letters are there");

        drop(drawer);
        let mut drawer = Drawer::with(Card::find().unwrap(), None, [200, 100]).unwrap();
        assert!(frame(&mut album, &mut delta, &mut drawer) == before);
        // A picture that's dropped while nothing is drawn goes at once.
        let many = album.0.len();
        drop(picture);
        delta.append(ctx.tex_manager().write().take_delta());
        album.tidy(&mut delta, Some(&mut drawer));
        assert_eq!((album.0.len(), drawer.shown.len()), (many - 1, many - 1));
    }

    #[test]
    fn its_corners_can_be_cut_round() {
        for scale in [1.0, 1.5] {
            let size = [150, 90];
            let ctx = Context::default();
            let all = Rect::from_min_size(pos2(0.0, 0.0), vec2(size[0] as f32, size[1] as f32) / scale);
            let grey = Color32::from_rgb(27, 29, 31);
            let out = ctx.run_ui(RawInput { screen_rect: Some(all), ..Default::default() }, |ui| {
                ui.painter().rect_filled(all, 0.0, grey);
                ui.painter().text(all.center(), egui::Align2::CENTER_CENTER, "Letters", egui::FontId::proportional(18.0), Color32::WHITE);
            });
            let (mut album, mut delta) = (Album::default(), TexturesDelta::default());
            delta.append(out.textures_delta);
            let mut drawer = Drawer::with(Card::find().unwrap(), None, size).unwrap();
            drawer.draw(size, scale, [0.0; 4], &ctx.tessellate(out.shapes, scale), &mut album, &mut delta).unwrap();
            let before = drawer.read().unwrap();
            drawer.round(8.0, scale).unwrap();
            let after = drawer.read().unwrap();
            let far = 8.0 * scale;
            let (wide, high) = (size[0] as f32, size[1] as f32);
            for y in 0..size[1] as usize {
                for x in 0..size[0] as usize {
                    let (was, is) = (dot(&before, x, y), dot(&after, x, y));
                    let (at, down) = (x as f32 + 0.5, y as f32 + 0.5);
                    let edge = (far - at.min(wide - at)).max(0.0).hypot((far - down.min(high - down)).max(0.0)) - far;
                    if edge < -0.8 {
                        assert_eq!(is, was, "{x}, {y} at {scale}");
                    } else if edge > 0.8 {
                        assert_eq!(is, [0; 4], "{x}, {y} at {scale}");
                    } else {
                        assert!(is[3] <= was[3] && is[0] <= is[3], "{x}, {y} at {scale}: {is:?}");
                    }
                }
            }
        }
    }

    /// Also one whose dots are meant to be seen when it's made bigger, such as a shot.
    #[test]
    fn a_picture_that_is_made_smaller_stays_smooth() {
        for magnification in [TextureFilter::Linear, TextureFilter::Nearest] {
            let ctx = Context::default();
            let dots = (0..64 * 64).map(|i| if (i % 64 + i / 64) % 2 == 0 { Color32::WHITE } else { Color32::BLACK }).collect();
            let board = ctx.load_texture("board", egui::ColorImage::new([64, 64], dots), TextureOptions { magnification, ..TextureOptions::LINEAR });
            let all = Rect::from_min_size(pos2(0.0, 0.0), vec2(16.0, 16.0));
            let out = ctx.run_ui(RawInput { screen_rect: Some(all), ..Default::default() }, |ui| {
                ui.painter().image(board.id(), all, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            });
            let (mut album, mut delta) = (Album::default(), TexturesDelta::default());
            delta.append(out.textures_delta);
            let mut drawer = Drawer::with(Card::find().unwrap(), None, [16, 16]).unwrap();
            drawer.draw([16, 16], 1.0, [0.0; 4], &ctx.tessellate(out.shapes, 1.0), &mut album, &mut delta).unwrap();
            let there = dot(&drawer.read().unwrap(), 5, 5);
            assert!((120..136).contains(&there[0]), "{magnification:?}: {there:?}");
        }
    }
}
