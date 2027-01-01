//! The one window of an app, from its start to its end. It does what eframe does for these apps, but draws with Direct3D 11, and lets go
//! of the graphics card while there's nothing to see. That's most of the memory a small app takes.
//!
//! Everything else is eframe's: the app is an `eframe::App` as before. While the window is hidden both `logic` and `ui` run now and then,
//! and only the drawing is left out: it's in `ui` that apps finish closing, or bring up a window of their own. Minimised, only `logic` runs.

use crate::d3d::{Album, Card, Drawer, SIDE};
use eframe::egui::{self, ViewportBuilder, ViewportCommand, ViewportEvent, ViewportId, ViewportInfo, epaint::textures::TexturesDelta};
use egui_winit::{
    ActionRequested, State,
    accesskit_winit,
    winit::{
        application::ApplicationHandler,
        dpi::PhysicalPosition,
        event::{StartCause, WindowEvent},
        event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy},
        raw_window_handle::{HasWindowHandle, RawWindowHandle},
        window::{Window, WindowId},
    },
};
use std::{
    cell::Cell,
    sync::{
        OnceLock,
        atomic::{AtomicBool, AtomicIsize, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};
use windows_sys::Win32::{Foundation::{HWND, POINT, RECT}, Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute}, Graphics::Gdi::{MONITOR_DEFAULTTONULL, MonitorFromWindow, ScreenToClient}, System::LibraryLoader::GetModuleHandleW, UI::WindowsAndMessaging::*};

/// How long the graphics card is kept after the window went away. Whoever comes back within that doesn't wait for it.
const KEEP: Duration = Duration::from_secs(20);
/// How long an app that asks for another frame by itself waits for it while the window is hidden.
const HIDDEN: Duration = Duration::from_millis(100);
/// The same for one that something else asks for, such as a key that was pressed. That one shouldn't wait, but there may be many. Also
/// for the app's own first `FEW`, with which it may be about to bring up a window.
const BUSY: Duration = Duration::from_millis(15);
const FEW: u32 = 8;
/// How wide the sheet with all letters is. Egui would make it as wide as a picture may be, and most of that stays empty.
const LETTERS: usize = 2048;
/// Windows may say nothing for a while about a window that should be drawn. Then it's drawn without being told to.
const MISSED: Duration = Duration::from_millis(250);
/// How soon to look again whether a picture that nobody could see may be shown now, and how far apart that gets.
const AGAIN: [Duration; 2] = [Duration::from_millis(15), Duration::from_secs(1)];

pub(crate) enum Event {
    /// Another frame at this time, asked for during the frame with that number, and whether the app did so by itself.
    Again(Instant, u64, bool),
    /// The window will most likely be opened in a moment.
    Soon,
    /// It was held back, and may go on.
    Go,
    Reader(accesskit_winit::Event),
}

impl From<accesskit_winit::Event> for Event {
    fn from(event: accesskit_winit::Event) -> Self {
        Self::Reader(event)
    }
}

static WINDOW: AtomicIsize = AtomicIsize::new(0);
static LOOP: OnceLock<EventLoopProxy<Event>> = OnceLock::new();
/// The graphics card has been let go.
static RESTS: AtomicBool = AtomicBool::new(true);

/// The window's handle, or nought while there's none.
pub(crate) fn window() -> isize {
    WINDOW.load(Relaxed)
}

/// Gets the graphics card ready, which takes a moment after a rest. For when the pointer comes to the icon, or a key was pressed. May be
/// called from anywhere, and as often as one likes.
pub fn soon() {
    if RESTS.load(Relaxed)
        && let Some(it) = LOOP.get()
    {
        let _ = it.send_event(Event::Soon);
    }
}

static HOLD: AtomicBool = AtomicBool::new(false);

/// The app doesn't run while this is on. Whoever brings the window to the front waits for the window's thread, and meanwhile keys still
/// go to the program before it.
pub fn hold(on: bool) {
    HOLD.store(on, Relaxed);
    if !on && let Some(it) = LOOP.get() {
        let _ = it.send_event(Event::Go);
    }
}

thread_local! {
    /// The app is running right now, on this thread.
    static INSIDE: Cell<bool> = const { Cell::new(false) };
}

type Make = Box<dyn FnOnce(&eframe::CreationContext<'_>) -> Box<dyn eframe::App>>;

struct App {
    ctx: egui::Context,
    app: Box<dyn eframe::App>,
    /// Apps are handed one, and none of them looks at it.
    frame: eframe::Frame,
    window: Window,
    input: State,
    info: ViewportInfo,
    asked: Vec<ActionRequested>,
    /// What came in while only `logic` ran, for the next whole frame.
    waiting: egui::RawInput,
    album: Album,
    drawer: Option<Drawer>,
    /// Being looked for on the side.
    card: Option<std::thread::JoinHandle<windows::core::Result<Card>>>,
    delta: TexturesDelta,
    /// Since when nobody has seen it.
    hidden: Option<Instant>,
    /// It wasn't to be seen when last looked at, so it's drawn once it is.
    away: bool,
    /// The last picture may never have reached the screen: when to look again, and how long that was put off.
    lost: Option<(Instant, Duration)>,
    /// Windows says that nobody can see it although it's there, as when the screen is locked. Then it needn't hurry.
    dark: bool,
    /// When it last ran without being seen.
    thought: Option<Instant>,
    /// How many times in a row that was, without a pause.
    often: u32,
    /// The card has fallen over this many times in a row.
    fell: u32,
    began: Instant,
    over: bool,
}

struct Runner {
    look: ViewportBuilder,
    make: Option<Make>,
    app: Option<App>,
    next: Option<Instant>,
    /// Windows was asked to have it drawn, and should have by then.
    missed: Option<Instant>,
    wrong: Option<String>,
}

/// Runs the app until it closes. `Err` if it can't have a window.
pub fn window_of(look: ViewportBuilder, make: impl FnOnce(&eframe::CreationContext<'_>) -> Box<dyn eframe::App> + 'static) -> Result<(), String> {
    let mut it = EventLoop::<Event>::with_user_event();
    #[cfg(test)]
    egui_winit::winit::platform::windows::EventLoopBuilderExtWindows::with_any_thread(&mut it, true);
    let it = it.build().map_err(|e| e.to_string())?;
    let _ = LOOP.set(it.create_proxy());
    let mut runner = Runner { look, make: Some(Box::new(make)), app: None, next: None, missed: None, wrong: None };
    it.run_app(&mut runner).map_err(|e| e.to_string())?;
    runner.wrong.map_or(Ok(()), Err)
}

/// Where the pointer is in the window, if it's over it.
fn pointer() -> Option<PhysicalPosition<f64>> {
    let window = window() as HWND;
    let (mut at, mut size) = (POINT { x: 0, y: 0 }, RECT { left: 0, top: 0, right: 0, bottom: 0 });
    let known = unsafe { GetCursorPos(&mut at) != 0 && ScreenToClient(window, &mut at) != 0 && GetClientRect(window, &mut size) != 0 };
    (known && (0..size.right).contains(&at.x) && (0..size.bottom).contains(&at.y)).then(|| PhysicalPosition::new(at.x.into(), at.y.into()))
}

/// The pictures in the program's own file, sharp in every size.
fn dress(window: HWND) {
    for (which, wide, high) in [(ICON_BIG, SM_CXICON, SM_CYICON), (ICON_SMALL, SM_CXSMICON, SM_CYSMICON)] {
        unsafe {
            let icon = LoadImageW(GetModuleHandleW(std::ptr::null()), 1 as *const u16, IMAGE_ICON, GetSystemMetrics(wide), GetSystemMetrics(high), LR_SHARED);
            if !icon.is_null() {
                SendMessageW(window, WM_SETICON, which as usize, icon as isize);
            }
        }
    }
}

/// Timers that are due go first. Windows puts them behind drawing, and the wheel of a touchpad runs out on one.
fn timers() {
    for _ in 0..16 {
        unsafe {
            let mut message: MSG = std::mem::zeroed();
            if PeekMessageW(&mut message, std::ptr::null_mut(), WM_TIMER, WM_TIMER, PM_REMOVE | PM_QS_POSTMESSAGE) == 0 {
                break;
            }
            DispatchMessageW(&message);
        }
    }
}

impl App {
    fn new(it: &ActiveEventLoop, look: &ViewportBuilder, make: Make) -> Result<Self, String> {
        let ctx = egui::Context::default();
        ctx.set_embed_viewports(false);
        ctx.options_mut(|o| o.max_passes = 2.try_into().unwrap());
        // Hidden until it has been drawn, or it would be white for a moment.
        let look = look.clone().with_visible(false);
        let about = egui_winit::apply_monitor_to_window_attributes(egui_winit::create_winit_window_attributes(&ctx, look.clone()), &look, it);
        let window = it.create_window(about).map_err(|e| e.to_string())?;
        egui_winit::apply_viewport_builder_to_window(&ctx, &window, &look);
        let Ok(RawWindowHandle::Win32(handle)) = window.window_handle().map(|h| h.as_raw()) else { return Err("Windows gave no window".into()) };
        WINDOW.store(handle.hwnd.get(), Relaxed);
        dress(handle.hwnd.get() as HWND);
        let mut info = ViewportInfo::default();
        egui_winit::update_viewport_info(&mut info, &ctx, &window, true);
        let scale = egui_winit::pixels_per_point(&ctx, &window);
        ctx.input_mut(|i| {
            i.raw.viewports.insert(ViewportId::ROOT, info.clone());
            i.pixels_per_point = scale;
        });
        let mut input = State::new(ctx.clone(), ViewportId::ROOT, it, Some(window.scale_factor() as f32), it.system_theme(), Some(SIDE));
        let proxy = LOOP.get().ok_or("There’s nothing to run on")?;
        input.init_accesskit(it, &window, proxy.clone());
        let again = std::sync::Mutex::new(proxy.clone());
        ctx.set_request_repaint_callback(move |ask| {
            let _ = again.lock().unwrap().send_event(Event::Again(Instant::now() + ask.delay, ask.current_cumulative_pass_nr, INSIDE.get()));
        });
        let app = make(&eframe::CreationContext::_new_kittest(ctx.clone()));
        Ok(Self {
            began: Instant::now().checked_sub(Duration::from_secs_f64(ctx.time())).unwrap_or_else(Instant::now),
            frame: eframe::Frame::_new_kittest(),
            ctx, app, window, input, info,
            asked: Vec::new(),
            waiting: Default::default(),
            album: Album::default(),
            drawer: None,
            card: None,
            delta: Default::default(),
            hidden: None,
            away: true,
            lost: None,
            dark: false,
            thought: None,
            often: 0,
            fell: 0,
            over: false,
        })
    }

    /// Whether anyone can see it. Off to the side, where it waits after a start, nobody does.
    fn seen(&self) -> bool {
        let window = window() as HWND;
        unsafe { IsWindowVisible(window) != 0 && IsIconic(window) == 0 && !MonitorFromWindow(window, MONITOR_DEFAULTTONULL).is_null() }
    }

    /// Windows draws it, but keeps it from being seen. The popup is opened like that until it has its size.
    fn cloaked(&self) -> bool {
        let mut on = 0u32;
        unsafe { DwmGetWindowAttribute(window() as HWND, DWMWA_CLOAKED as u32, (&raw mut on).cast(), 4) };
        on != 0
    }

    fn ran_unseen(&mut self) {
        let now = Instant::now();
        self.often = if self.thought.is_some_and(|last| now - last < 3 * HIDDEN) { self.often.saturating_add(1) } else { 1 };
        self.thought = Some(now);
    }

    fn ready(&mut self) -> Result<(), String> {
        if self.drawer.is_none() {
            let size = self.window.inner_size();
            let card = self.card.take().and_then(|card| card.join().ok()).unwrap_or_else(Card::find);
            self.drawer = Some(card.and_then(|card| Drawer::with(card, Some(window()), size.into())).map_err(|e| e.to_string())?);
            RESTS.store(false, Relaxed);
        }
        Ok(())
    }

    /// Lets go of the graphics card. The pictures are kept.
    fn rest(&mut self) {
        (self.drawer, self.card) = (None, None);
        self.hidden = None;
        (self.lost, self.dark) = (None, false);
        RESTS.store(true, Relaxed);
    }

    /// What's new since the last frame. What was asked for comes with it: the window's own size, whether it's in front.
    fn news(&mut self) -> egui::RawInput {
        egui_winit::update_viewport_info(&mut self.info, &self.ctx, &self.window, false);
        let mut new = self.input.take_egui_input(&self.window);
        new.viewports.insert(ViewportId::ROOT, self.info.clone());
        let mut all = std::mem::take(&mut self.waiting);
        all.append(new);
        all.time = Some(self.began.elapsed().as_secs_f64());
        self.app.raw_input_hook(&self.ctx, &mut all);
        all
    }

    /// `closing` is whether the window was asked to close, which the app may call off.
    fn obey(&mut self, commands: Vec<ViewportCommand>, closing: bool) {
        self.over |= closing && !commands.contains(&ViewportCommand::CancelClose);
        egui_winit::process_viewport_commands(&self.ctx, &mut self.info, commands, &self.window, &mut self.asked);
        for asked in std::mem::take(&mut self.asked) {
            let event = match asked {
                ActionRequested::Cut => egui::Event::Cut,
                ActionRequested::Copy => egui::Event::Copy,
                ActionRequested::Paste => match self.input.clipboard_text().map(|text| text.replace("\r\n", "\n")).filter(|text| !text.is_empty()) {
                    Some(text) => egui::Event::Paste(text),
                    None => continue,
                },
                // No app here asks for these.
                ActionRequested::Screenshot(_) | ActionRequested::PaintWhileHidden => continue,
            };
            self.input.egui_input_mut().events.push(event);
        }
    }

    /// Only `logic`, as there's nothing to see.
    fn think(&mut self, it: &ActiveEventLoop) {
        let news = self.news();
        let closing = news.viewport().close_requested();
        let Self { ctx, app, frame, .. } = self;
        INSIDE.set(true);
        let mut out = ctx.run_logic(&news, |ctx| app.logic(ctx, frame));
        INSIDE.set(false);
        self.ran_unseen();
        self.waiting = news;
        self.info.events.clear();
        self.input.handle_platform_output_with_event_loop(&self.window, it, out.platform_output);
        self.obey(out.viewport_commands.remove(&ViewportId::ROOT).unwrap_or_default(), closing);
    }

    /// Puts it on the screen. `false` if Windows threw it away.
    fn show(&mut self, scale: f32, shapes: &[egui::ClippedPrimitive]) -> Result<bool, String> {
        self.ready()?;
        let Some(drawer) = &mut self.drawer else { return Ok(false) };
        let page = self.app.clear_color(&self.ctx.global_style().visuals);
        let mut drawn = drawer.draw(self.window.inner_size().into(), scale, page, shapes, &mut self.album, &mut self.delta);
        if crate::shade::cuts() {
            drawn = drawn.and_then(|()| drawer.round(crate::shade::ROUND, scale));
        }
        drawn.and_then(|()| drawer.present()).map_err(|e| e.to_string())
    }

    /// A whole frame. If it can't be seen it isn't drawn, but the app has had its turn.
    fn draw(&mut self, it: &ActiveEventLoop, drawn: bool) -> Result<(), String> {
        let mut news = self.news();
        let closing = news.viewport().close_requested();
        let Self { ctx, app, frame, .. } = self;
        // Egui has one number for the letters, which it looks at between frames, and for how big the app's own pictures may be.
        let side = |ctx: &egui::Context, side| ctx.input_mut(|i| i.max_texture_side = side);
        news.max_texture_side = Some(LETTERS);
        INSIDE.set(true);
        let mut out = ctx.run_ui(news, |ui| {
            side(ui.ctx(), SIDE);
            app.logic(ui.ctx(), frame);
            app.ui(ui, frame);
            side(ui.ctx(), LETTERS);
        });
        INSIDE.set(false);
        side(ctx, SIDE);
        self.app.output_hook(&self.ctx, &mut out);
        self.delta.append(out.textures_delta);
        self.info.events.clear();
        self.input.handle_platform_output_with_event_loop(&self.window, it, out.platform_output);
        if !drawn {
            self.ran_unseen();
        } else {
            self.hidden = None;
            let shapes = self.ctx.tessellate(out.shapes, out.pixels_per_point);
            match self.show(out.pixels_per_point, &shapes) {
                Ok(shown) => {
                    self.fell = 0;
                    let cloaked = self.cloaked();
                    self.lost = (!shown || cloaked).then(|| (Instant::now() + AGAIN[0], AGAIN[0]));
                    self.dark = !shown && !cloaked;
                    if self.dark {
                        self.ran_unseen();
                    }
                }
                // Its driver was renewed, or fell over. Everything's still here, so it begins anew.
                Err(why) => {
                    self.rest();
                    self.fell += 1;
                    if self.fell > 60 {
                        return Err(why);
                    }
                    self.ctx.request_repaint_after(Duration::from_millis(100 * u64::from(self.fell.min(10))));
                }
            }
        }
        let commands = out.viewport_output.remove(&ViewportId::ROOT).map(|root| root.commands).unwrap_or_default();
        self.obey(commands, closing);
        Ok(())
    }
}

impl Runner {
    fn frame(&mut self, it: &ActiveEventLoop) {
        let Some(app) = &mut self.app else { return };
        if HOLD.load(Relaxed) {
            // It's told when it can go on.
            self.next = Some(Instant::now());
            return;
        }
        if app.window.is_minimized() == Some(true) {
            app.think(it);
        } else if let Err(why) = app.draw(it, app.seen()) {
            self.wrong = Some(why);
            return it.exit();
        }
        self.after(it);
    }

    /// Something has run, so the window may have gone, or the app be over.
    fn after(&mut self, it: &ActiveEventLoop) {
        let Some(app) = &mut self.app else { return };
        if app.over {
            app.ctx.on_exit();
            app.app.on_exit();
            app.drawer = None;
            return it.exit();
        }
        if !app.seen() {
            let new = app.ctx.tex_manager().write().take_delta();
            app.delta.append(new);
            app.album.tidy(&mut app.delta, app.drawer.as_mut());
        }
    }

    fn wait(&mut self, it: &ActiveEventLoop) {
        if self.app.as_ref().is_none_or(|app| app.over) || self.wrong.is_some() {
            return;
        }
        if HOLD.load(Relaxed) {
            return it.set_control_flow(ControlFlow::Wait);
        }
        let now = Instant::now();
        let mut ran = false;
        if self.next.is_some_and(|next| next <= now) {
            self.next = None;
            let Some(app) = &self.app else { return };
            if app.seen() {
                app.window.request_redraw();
                self.missed.get_or_insert(now + MISSED);
            } else {
                // Windows never has a hidden window drawn.
                self.frame(it);
                ran = true;
            }
        }
        if self.missed.is_some_and(|missed| missed <= now) {
            self.missed = None;
            self.frame(it);
            ran = true;
        }
        let mut rests = None;
        if let Some(app) = &mut self.app
            && (app.drawer.is_some() || app.card.is_some())
        {
            if app.seen() {
                app.hidden = None;
            } else {
                let end = *app.hidden.get_or_insert(now) + KEEP;
                if end <= now { app.rest() } else { rests = Some(end) }
            }
        }
        let mut again = None;
        if let Some(app) = &mut self.app {
            if !app.seen() {
                (app.away, app.lost) = (true, None);
            } else if std::mem::take(&mut app.away) {
                // Windows may have asked for it before it was in its place, and won't again.
                self.next = Some(now);
            }
            if let Some((at, last)) = app.lost
                && at <= now
            {
                app.lost = if app.cloaked() || app.drawer.as_ref().is_some_and(|it| !it.shows()) {
                    let wait = last.mul_f32(1.2).min(AGAIN[1]);
                    Some((now + wait, wait))
                } else {
                    self.next = Some(now);
                    None
                };
            }
            again = app.lost.map(|(at, _)| at);
        }
        match [self.next, self.missed, rests, again].into_iter().flatten().min() {
            // What came in during that frame is waiting, and so may be the end.
            _ if ran => it.set_control_flow(ControlFlow::WaitUntil(now)),
            Some(next) => it.set_control_flow(ControlFlow::WaitUntil(next)),
            None => it.set_control_flow(ControlFlow::Wait),
        }
    }

    fn sooner(&mut self, at: Instant) {
        self.next = Some(self.next.map_or(at, |next| next.min(at)));
    }
}

impl ApplicationHandler<Event> for Runner {
    fn resumed(&mut self, it: &ActiveEventLoop) {
        let Some(make) = self.make.take() else { return };
        match App::new(it, &self.look, make) {
            Ok(mut app) => {
                // Started by hand it's drawn first. Started with Windows it's off to the side, and there's nothing to draw yet. A new
                // version draws once either way: whoever put it there waits to hear that it can, and puts the old one back otherwise.
                let quiet = self.look.active == Some(false) && !std::env::args().any(|arg| arg == "--renewed");
                // Without any card to draw with it's over at once. Later on it's given time, as its driver may be being renewed.
                if !quiet && let Err(why) = app.ready().and_then(|()| app.draw(it, true)) {
                    self.wrong = Some(why);
                    return it.exit();
                }
                app.window.set_visible(true);
                self.app = Some(app);
                self.next = Some(Instant::now());
            }
            Err(why) => {
                self.wrong = Some(why);
                it.exit();
            }
        }
    }

    fn new_events(&mut self, _: &ActiveEventLoop, _: StartCause) {}

    fn user_event(&mut self, it: &ActiveEventLoop, event: Event) {
        self.heard(it, event);
        self.wait(it);
    }

    fn window_event(&mut self, it: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        self.told(it, id, event);
        self.wait(it);
    }

    fn about_to_wait(&mut self, it: &ActiveEventLoop) {
        self.wait(it);
    }
}

impl Runner {
    // After each of these comes a look at what's due. Windows doesn't get as far as `about_to_wait` while someone drags a window, and
    // the app goes on meanwhile.
    fn heard(&mut self, it: &ActiveEventLoop, event: Event) {
        let Some(app) = &mut self.app else { return };
        match event {
            Event::Again(at, pass, own) => {
                let now = app.ctx.cumulative_pass_nr_for(ViewportId::ROOT);
                // An older one has been answered already.
                if now == pass || now == pass + 1 {
                    let least = app.thought.filter(|_| app.dark || !app.seen()).map(|last| last + if own && app.often > FEW { HIDDEN } else { BUSY });
                    self.sooner(least.map_or(at, |least| at.max(least)));
                }
            }
            Event::Soon => {
                // On the side, as it takes a while and the window may be wanted meanwhile. If it can't, that's said when there's something
                // to draw.
                if app.drawer.is_none() && app.card.is_none() {
                    app.card = std::thread::Builder::new().spawn(Card::find).ok();
                    RESTS.store(app.card.is_none(), Relaxed);
                }
                app.hidden = Some(Instant::now());
            }
            Event::Go => {}
            Event::Reader(event) => match event.window_event {
                accesskit_winit::WindowEvent::InitialTreeRequested => {
                    app.ctx.enable_accesskit();
                    self.frame(it);
                }
                accesskit_winit::WindowEvent::ActionRequested(ask) => {
                    app.input.on_accesskit_action_request(ask);
                    self.sooner(Instant::now());
                }
                accesskit_winit::WindowEvent::AccessibilityDeactivated => app.ctx.disable_accesskit(),
            },
        }
    }

    fn told(&mut self, it: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some(app) = &mut self.app else { return };
        match &event {
            WindowEvent::RedrawRequested => {
                self.missed = None;
                timers();
                return self.frame(it);
            }
            WindowEvent::CloseRequested => {
                app.info.events.push(ViewportEvent::Close);
                app.ctx.request_repaint();
            }
            _ => {}
        }
        // Windows only says where the pointer is once it moves. Whoever has it resting where the window comes up can press as well.
        if let WindowEvent::MouseInput { device_id, .. } | WindowEvent::MouseWheel { device_id, .. } = event
            && app.ctx.input(|i| i.pointer.latest_pos().is_none())
            && let Some(position) = pointer()
        {
            let _ = app.input.on_window_event(&app.window, &WindowEvent::CursorMoved { device_id, position });
        }
        let answer = app.input.on_window_event(&app.window, &event);
        if !answer.repaint {
            return;
        }
        // A new size is drawn at once, or the old picture is seen in it for a moment.
        let sized = matches!(event, WindowEvent::Resized(_)) && app.window.inner_size().width > 0 && app.window.inner_size().height > 0;
        if sized {
            self.frame(it);
        } else {
            self.sooner(Instant::now());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{sync::atomic::AtomicU32, thread::sleep};
    use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};

    static CARD: AtomicBool = AtomicBool::new(false);
    static LAID: AtomicBool = AtomicBool::new(false);
    static SEEN: AtomicU32 = AtomicU32::new(0);
    static AFTER: AtomicU32 = AtomicU32::new(0);
    static HELD: AtomicBool = AtomicBool::new(false);
    static OLD: AtomicIsize = AtomicIsize::new(0);
    /// `WM_MOUSELEAVE`, which is kept with parts that nothing here needs.
    const LEAVES: u32 = 0x2A3;
    static PRESSED: AtomicU32 = AtomicU32::new(0);
    static TURNED: AtomicU32 = AtomicU32::new(0);

    /// What Windows does while a window is dragged by its title: it handles the messages itself, and doesn't come back until it's let go.
    unsafe extern "system" fn dragged(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        unsafe {
            if message != WM_APP + 77 {
                return CallWindowProcW(std::mem::transmute::<isize, WNDPROC>(OLD.load(Relaxed)), window, message, w, l);
            }
            HELD.store(true, Relaxed);
            let end = Instant::now() + Duration::from_millis(1500);
            let mut message: MSG = std::mem::zeroed();
            while Instant::now() < end {
                if PeekMessageW(&mut message, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                    DispatchMessageW(&message);
                }
            }
            HELD.store(false, Relaxed);
            0
        }
    }

    /// Like a shot's card: the app is hidden, and its window comes up from `ui`.
    struct Hidden;
    impl eframe::App for Hidden {
        fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
            let window = window() as HWND;
            if CARD.swap(false, Relaxed) {
                unsafe {
                    ShowWindow(window, SW_SHOWNOACTIVATE);
                    SetWindowPos(window, HWND_TOPMOST, 40, 40, 120, 80, SWP_NOACTIVATE);
                }
                LAID.store(true, Relaxed);
            } else if LAID.load(Relaxed) && unsafe { IsWindowVisible(window) } != 0 {
                SEEN.fetch_add(1, Relaxed);
                if HELD.load(Relaxed) {
                    ui.ctx().request_repaint();
                }
            } else if LAID.load(Relaxed) {
                AFTER.fetch_add(1, Relaxed);
            }
            ui.label("Saved");
            let all = ui.ctx().content_rect();
            ui.input(|i| {
                PRESSED.fetch_add(u32::from(i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|at| all.contains(at))), Relaxed);
                TURNED.fetch_add(u32::from(i.smooth_scroll_delta().y != 0.0 && i.pointer.latest_pos().is_some()), Relaxed);
            });
        }
    }

    #[test]
    fn a_hidden_app_brings_up_its_own_window_and_goes_on_while_its_dragged() {
        let _alone = crate::taskbar::SHOWING.lock();
        let until = |what: &dyn Fn() -> bool| (0..300).any(|_| what() || { sleep(Duration::from_millis(10)); false });
        let look = ViewportBuilder::default().with_active(false).with_decorations(false).with_taskbar(false).with_position([-10_000.0, -10_000.0]).with_inner_size([120.0, 80.0]);
        let said = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let to = said.clone();
        let over = window_of(look, move |cc| {
            let (ctx, said, mut went) = (cc.egui_ctx.clone(), to, Vec::new());
            std::thread::spawn(move || {
                let hidden = || until(&|| unsafe { ShowWindow(window() as HWND, SW_HIDE); IsWindowVisible(window() as HWND) == 0 });
                assert!(until(&|| unsafe { IsWindowVisible(window() as HWND) } != 0));
                for _ in 0..3 {
                    hidden();
                    sleep(Duration::from_millis(150));
                    (LAID.store(false, Relaxed), SEEN.store(0, Relaxed), AFTER.store(0, Relaxed));
                    CARD.store(true, Relaxed);
                    ctx.request_repaint();
                    went.push(("the card comes", until(&|| LAID.load(Relaxed)) && until(&|| SEEN.load(Relaxed) > 0)));
                    // What it still has to do once it's hidden is done as well.
                    hidden();
                    ctx.request_repaint();
                    went.push(("it goes on once it's hidden", until(&|| AFTER.load(Relaxed) > 0)));
                }
                // It puts itself in its place while it's drawn, so nothing goes on before that's done.
                (LAID.store(false, Relaxed), SEEN.store(0, Relaxed));
                CARD.store(true, Relaxed);
                ctx.request_repaint();
                went.push(("it comes to be dragged", until(&|| LAID.load(Relaxed)) && until(&|| SEEN.load(Relaxed) > 0)));
                // The pointer rests where the window comes up, and nobody has moved it since.
                unsafe {
                    // The window may still be going where the app put it.
                    went.push(("it's under the pointer", until(&|| {
                        let mut at = POINT { x: 0, y: 0 };
                        GetCursorPos(&mut at);
                        SetWindowPos(window() as HWND, HWND_TOPMOST, at.x - 60, at.y - 40, 120, 80, SWP_NOACTIVATE);
                        sleep(Duration::from_millis(300));
                        pointer().is_some()
                    })));
                    for (what, message, w) in [("a press counts", WM_LBUTTONDOWN, 1), ("the wheel counts", WM_MOUSEWHEEL, 120 << 16)] {
                        PostMessageW(window() as HWND, LEAVES, 0, 0);
                        sleep(Duration::from_millis(100));
                        PostMessageW(window() as HWND, message, w, 0);
                        let count = if w == 1 { &PRESSED } else { &TURNED };
                        went.push((what, until(&|| count.load(Relaxed) > 0)));
                        PostMessageW(window() as HWND, WM_LBUTTONUP, 0, 0);
                        sleep(Duration::from_millis(100));
                    }
                }
                // Held back, neither the app nor a new size has it run, and the window's thread answers at once.
                hold(true);
                sleep(Duration::from_millis(100));
                let before = SEEN.load(Relaxed);
                ctx.request_repaint();
                let asked = Instant::now();
                unsafe { SetWindowPos(window() as HWND, HWND_TOPMOST, 40, 40, 130, 90, SWP_NOACTIVATE) };
                let quick = asked.elapsed() < Duration::from_millis(100);
                sleep(Duration::from_millis(200));
                went.push(("it waits while it's held back", quick && SEEN.load(Relaxed) == before));
                hold(false);
                went.push(("and goes on after", until(&|| SEEN.load(Relaxed) > before)));
                // Under Wine a window that's just been shown or hidden may handle messages by itself for two seconds.
                sleep(Duration::from_millis(2500));
                unsafe {
                    OLD.store(SetWindowLongPtrW(window() as HWND, GWLP_WNDPROC, dragged as *const () as isize), Relaxed);
                    PostMessageW(window() as HWND, WM_APP + 77, 0, 0);
                }
                went.push(("it's held", until(&|| HELD.load(Relaxed))));
                let before = SEEN.load(Relaxed);
                ctx.request_repaint();
                went.push(("it goes on while it's dragged", until(&|| SEEN.load(Relaxed) > before + 5 || !HELD.load(Relaxed)) && HELD.load(Relaxed)));
                until(&|| !HELD.load(Relaxed));
                *said.lock().unwrap() = went;
                ctx.send_viewport_cmd(ViewportCommand::Close);
                ctx.request_repaint();
            });
            Box::new(Hidden)
        });
        assert_eq!(over, Ok(()));
        let went = said.lock().unwrap();
        assert!(went.len() == 14 && went.iter().all(|(_, well)| *well), "{went:?}");
    }
}
