//! Native Video Shrink page. All UI state stays on the flyout thread.
//! Workers only send owned data, so switching pages never loses a running job.
use super::*;
use serde::{Deserialize, Serialize};
use smooth_compose::Bitmap;
use std::{
    collections::VecDeque,
    os::windows::ffi::OsStringExt,
    rc::Rc,
    sync::{mpsc, Arc},
    time::Instant,
};
use video_shrink::{
    encode::{NeedsTools, Output, Progress},
    plan::{plan, Info, Options, Plan},
    process::Job,
    Engine,
};
use windows_sys::Win32::UI::Controls::Dialogs::*;

#[path = "video_view.rs"]
mod view;
pub(super) use view::{build, draw};

const TIMER: usize = 0x5649;
const ROW: i32 = 100;
const MODES: [&str; 3] = ["size", "quality", "gif"];
const QUALITIES: [&str; 3] = ["high", "medium", "low"];
const CODECS: [&str; 4] = ["h264", "h265", "av1", "vp9"];
const SIZES: [u32; 6] = [20, 50, 64, 16, 25, 18];
const GIF: [u32; 3] = [8, 4, 2];

thread_local! {
    static PAGE: RefCell<Page> = RefCell::new(Page::default());
    static PIN: Cell<bool> = const { Cell::new(false) };
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
struct Choices {
    mode: usize,
    size: usize,
    gif: usize,
    quality: usize,
    custom: [String; 2],
    gpu: bool,
    auto_copy: bool,
}
impl Default for Choices {
    fn default() -> Self {
        Self { mode: 0, size: 0, gif: 0, quality: 1, custom: ["8".into(), "6".into()], gpu: true, auto_copy: false }
    }
}
impl Choices {
    fn file() -> PathBuf {
        startup::directory().join("video-shrink.json")
    }

    fn load() -> Self {
        let mut c: Self = std::fs::read(Self::file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        c.mode = c.mode.min(2);
        c.size = c.size.min(SIZES.len());
        c.gif = c.gif.min(GIF.len());
        c.quality = c.quality.min(2);
        c
    }

    fn save(&self) {
        if let Ok(b) = serde_json::to_vec(self) {
            let _ = std::fs::write(Self::file(), b);
        }
    }

    fn target(&self) -> f64 {
        let gif = self.mode == 2;
        let preset = if gif { GIF.get(self.gif) } else { SIZES.get(self.size) };
        let mb = preset.map(|n| *n as f64).unwrap_or_else(|| self.custom[gif as usize].replace(',', ".").parse().unwrap_or_default());
        if mb.is_finite() && mb >= 0.5 {
            mb * 1e6
        } else {
            0.
        }
    }
}

fn seconds(value: &str) -> Option<f64> {
    let parts: Vec<_> = value.split(':').collect();
    if parts.len() > 3 {
        return None;
    }
    let mut time = 0.;
    for (i, part) in parts.iter().enumerate() {
        if part.is_empty() || (i + 1 < parts.len() && part.contains(['.', ','])) {
            return None;
        }
        let n = part.replace(',', ".").parse::<f64>().ok()?;
        if !n.is_finite() || n < 0. {
            return None;
        }
        time = 60. * time + n;
    }
    Some(time)
}

struct Clip {
    info: Info,
    thumb: Option<Rc<Bitmap>>,
    output: Option<Output>,
    status: String,
    fraction: f64,
    queued: bool,
}

type ProbeResult = Result<(Info, Option<Vec<u8>>), (String, bool)>;
enum Event {
    Read(PathBuf, ProbeResult),
    Progress(Progress),
    Finished(Result<Output, (String, bool)>, f64),
    Installed(Result<(), String>),
    Hardware(String, String),
}

#[derive(Default)]
struct Page {
    loaded: bool,
    choices: Choices,
    codec: usize,
    res: String,
    fps: String,
    container: String,
    mute: bool,
    options: bool,
    trim: [String; 2],
    edit: Option<(i32, String)>,
    clips: Vec<Clip>,
    pending: VecDeque<PathBuf>,
    retry: Vec<PathBuf>,
    engine: Arc<Engine>,
    events: Option<(mpsc::Sender<Event>, mpsc::Receiver<Event>)>,
    reading: Option<Arc<Job>>,
    running: Option<(usize, Arc<Job>)>,
    worker: Option<std::thread::JoinHandle<()>>,
    batch: Option<Options>,
    downloading: bool,
    needs_tools: bool,
    hardware: String,
    detecting: Option<Arc<Job>>,
    message: String,
}

impl Page {
    fn sender(&mut self, h: HWND) -> mpsc::Sender<Event> {
        unsafe {
            SetTimer(h, TIMER, 100, None);
        }
        self.events.get_or_insert_with(mpsc::channel).0.clone()
    }

    fn opts(&self) -> Options {
        let c = &self.choices;
        let gif = c.mode == 2;
        let trim = |i: usize| if self.clips.len() == 1 { seconds(&self.trim[i]) } else { None };
        Options {
            mode: MODES[c.mode].into(),
            target_bytes: Some(c.target()),
            quality: QUALITIES[c.quality].into(),
            res: self.res.clone(),
            fps: self.fps.clone(),
            codec: if gif { "gif" } else { CODECS[self.codec] }.into(),
            container: if gif { "gif".into() } else { self.container.clone() },
            audio: if gif || self.mute { "none" } else { "auto" }.into(),
            gpu: !gif && c.gpu,
            start: trim(0),
            end: trim(1),
            copy: true,
        }
    }

    fn ladder(&self, fps: bool) -> Vec<String> {
        let gif = self.choices.mode == 2;
        let mut items = Vec::new();
        if self.choices.mode != 1 {
            items.push("auto".into());
        }
        if !gif {
            items.push("source".into());
        }
        let max = self.clips.iter().map(|c| if fps { c.info.fps } else { c.info.width.min(c.info.height) as f64 }).fold(0., f64::max);
        let levels: &[u32] = match (fps, gif) {
            (true, true) => &[24, 15, 12, 10, 8],
            (true, false) => &[60, 30, 24, 15],
            (false, true) => &video_shrink::plan::GIF_LADDER,
            _ => &[2160, 1440, 1080, 720, 540, 480, 360, 240],
        };
        for &n in levels {
            if n as f64 <= max + if gif { 0.1 } else { -0.1 } {
                items.push(n.to_string());
            }
        }
        items
    }

    fn normalize(&mut self) {
        let resolutions = self.ladder(false);
        let rates = self.ladder(true);
        if !resolutions.contains(&self.res) {
            self.res = resolutions[0].clone()
        }
        if !rates.contains(&self.fps) {
            self.fps = rates[0].clone()
        }
        if self.choices.mode != 2 {
            self.container = plan(&Info { width: 640, height: 360, duration: 1., fps: 30., ..Info::default() }, &self.opts()).container.into();
        }
    }

    fn detect(&mut self, h: HWND) {
        if self.clips.is_empty() || self.detecting.is_some() || !self.hardware.is_empty() || self.choices.mode == 2 {
            return;
        }
        let tx = self.sender(h);
        let engine = self.engine.clone();
        let codec = CODECS[self.codec];
        let job = Arc::new(Job::default());
        self.detecting = Some(job.clone());
        std::thread::spawn(move || {
            let label = match engine.resolve() {
                Some(t) => engine.hardware(&t, codec, &job).map(|v| v.label).unwrap_or("CPU"),
                None if codec == "h264" => "Windows",
                None => "CPU",
            };
            let _ = tx.send(Event::Hardware(codec.into(), label.into()));
        });
    }

    fn add(&mut self, h: HWND, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        self.message.clear();
        self.pending.extend(paths);
        self.pump(h);
    }

    fn pump(&mut self, h: HWND) {
        if self.reading.is_none() && !self.downloading {
            if let Some(path) = self.pending.pop_front() {
                let job = Arc::new(Job::default());
                self.reading = Some(job.clone());
                let tx = self.sender(h);
                let engine = self.engine.clone();
                std::thread::spawn(move || {
                    let result = engine
                        .read(&path, &job)
                        .map(|info| {
                            let thumb = engine.resolve().and_then(|t| t.thumbnail(&info, &job).ok());
                            (info, thumb)
                        })
                        .map_err(|e| (e.to_string(), e.is::<NeedsTools>()));
                    let _ = tx.send(Event::Read(path, result));
                });
            }
        }
        if self.running.is_some() {
            return;
        }
        let Some(opts) = self.batch.clone() else { return };
        if let Some(i) = self.clips.iter().position(|c| c.queued) {
            let tx = self.sender(h);
            let clip = &mut self.clips[i];
            clip.queued = false;
            clip.status = "Starting…".into();
            let info = clip.info.clone();
            let job = Arc::new(Job::default());
            self.running = Some((i, job.clone()));
            let engine = self.engine.clone();
            self.worker = Some(std::thread::spawn(move || {
                let start = Instant::now();
                let result = engine
                    .shrink(&info, &opts, &job, |p| {
                        let _ = tx.send(Event::Progress(p));
                    })
                    .map_err(|e| (e.to_string(), e.is::<NeedsTools>()));
                let _ = tx.send(Event::Finished(result, start.elapsed().as_secs_f64()));
            }));
        } else if self.reading.is_none() {
            self.batch = None;
            let made = self.outputs();
            if !made.is_empty() && (self.choices.auto_copy || self.clips.iter().all(|c| c.output.as_ref().is_some_and(|o| o.plan.copy))) {
                self.copy(h, made);
            }
        }
    }

    fn outputs(&self) -> Vec<PathBuf> {
        self.clips.iter().filter_map(|c| c.output.as_ref().map(|o| o.file.clone())).collect()
    }

    fn copy(&mut self, h: HWND, files: Vec<PathBuf>) {
        if files.is_empty() || files.iter().any(|p| !p.is_file()) {
            self.message = "The file is no longer available.".into();
            return;
        }
        self.message = match unsafe { video_shrink::platform::copy(h, &files) } {
            Ok(n) => format!("Copied {n} file(s). Press Ctrl+V to paste."),
            Err(e) => e.to_string(),
        };
    }

    fn reset(&mut self) {
        self.message.clear();
        for c in &mut self.clips {
            c.output = None;
            c.fraction = 0.;
            c.status.clear();
            c.queued = false;
        }
    }

    fn begin(&mut self, h: HWND) {
        if self.choices.mode != 1 && self.choices.target() < 500_000. {
            self.message = "Enter a limit of at least 0.5 MB.".into();
            return;
        }
        if self.clips.len() == 1 && self.trim.iter().any(|t| !t.is_empty() && seconds(t).is_none()) {
            self.message = "Enter times as 1:23 or 83.5 seconds.".into();
            return;
        }
        let opts = self.opts();
        self.reset();
        for c in &mut self.clips {
            let p = plan(&c.info, &opts);
            c.queued = p.error.is_empty();
            c.status = if c.queued { "Waiting" } else { p.error }.into();
        }
        self.batch = Some(opts);
        self.pump(h);
    }

    fn cancel(&mut self) {
        self.batch = None;
        if let Some((_, job)) = &self.running {
            job.cancel();
        }
        for c in &mut self.clips {
            if c.queued {
                c.queued = false;
                c.status.clear();
            }
        }
        self.message = "Cancelled. Completed files are still available.".into();
    }

    fn install(&mut self, h: HWND) {
        self.downloading = true;
        self.message = "Downloading and verifying FFmpeg…".into();
        let tx = self.sender(h);
        let engine = self.engine.clone();
        std::thread::spawn(move || {
            let _ = tx.send(Event::Installed(engine.install().map_err(|e| e.to_string())));
        });
    }

    fn tick(&mut self, h: HWND) -> bool {
        let mut changed = false;
        while let Some(event) = self.events.as_ref().and_then(|(_, rx)| rx.try_recv().ok()) {
            changed = true;
            match event {
                Event::Read(path, result) => {
                    let cancelled = self.reading.take().is_some_and(|j| j.cancelled());
                    if cancelled {
                        continue;
                    }
                    match result {
                        Ok((info, thumb)) => {
                            let queued = self.batch.is_some();
                            self.clips.push(Clip {
                                info,
                                thumb: thumb.map(|b| Bitmap::new(144, 80, b)),
                                output: None,
                                status: if queued { "Waiting".into() } else { String::new() },
                                fraction: 0.,
                                queued,
                            });
                            self.normalize();
                            self.detect(h);
                        }
                        Err((error, setup)) => {
                            self.needs_tools |= setup;
                            if setup {
                                self.retry.push(path);
                            }
                            self.message = error;
                        }
                    }
                }
                Event::Hardware(codec, label) => {
                    self.detecting = None;
                    if codec == CODECS[self.codec] {
                        self.hardware = label;
                    }
                    self.detect(h);
                }
                Event::Progress(p) => {
                    if let Some((i, _)) = &self.running {
                        let clip = &mut self.clips[*i];
                        clip.fraction = p.fraction.clamp(0., 1.);
                        clip.status = format!(
                            "{:.0}%  ·  Pass {}{}{}",
                            clip.fraction * 100.,
                            p.attempt,
                            p.speed.map(|x| format!("  ·  {x:.1}×")).unwrap_or_default(),
                            p.left.map(|x| format!("  ·  {x:.0} s left")).unwrap_or_default()
                        );
                    }
                }
                Event::Finished(result, elapsed) => {
                    if let Some((i, job)) = self.running.take() {
                        let c = &mut self.clips[i];
                        match result {
                            Ok(out) => {
                                c.fraction = 1.;
                                let p = &out.plan;
                                let method = if p.copy { "Clean copy" } else { p.gpu.or(p.native_backend).unwrap_or(p.codec) };
                                c.status = format!("{:.2} MB → {:.2} MB · {}p · {:.1} fps · {} · {:.1}s", c.info.bytes as f64 / 1e6, out.bytes as f64 / 1e6, p.dim.short(), p.fps, method, elapsed);
                                c.output = Some(out);
                            }
                            Err(_) if job.cancelled() => c.status = "Cancelled".into(),
                            Err((e, setup)) => {
                                self.needs_tools |= setup;
                                c.status.clone_from(&e);
                                self.message = e;
                            }
                        }
                    }
                }
                Event::Installed(result) => {
                    self.downloading = false;
                    match result {
                        Ok(()) => {
                            self.needs_tools = false;
                            self.hardware.clear();
                            self.detect(h);
                            self.message = "FFmpeg and ffprobe are ready.".into();
                            self.pending.extend(self.retry.drain(..));
                        }
                        Err(e) => self.message = e,
                    }
                }
            }
        }
        self.pump(h);
        if self.reading.is_none() && self.running.is_none() && !self.downloading && self.detecting.is_none() {
            unsafe {
                KillTimer(h, TIMER);
            }
        }
        changed
    }
}

// Remove only the cache files extracted by the old launcher. Leave user files alone.
fn retire_launcher() {
    let root = startup::directory().join("VideoShrinkRuntime");
    let Ok(entries) = std::fs::read_dir(&root) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.len() != 64 || !name.bytes().all(|b| b.is_ascii_hexdigit()) || !entry.file_type().is_ok_and(|t| t.is_dir() && !t.is_symlink()) {
            continue;
        }
        let dir = entry.path();
        for file in ["VideoShrink.exe", "LICENSE", "THIRD_PARTY_NOTICES.txt"] {
            let _ = std::fs::remove_file(dir.join(file));
        }
        let licenses = dir.join("licenses");
        if std::fs::symlink_metadata(&licenses).is_ok_and(|m| m.is_dir() && !m.is_symlink()) {
            let _ = std::fs::remove_file(licenses.join("GPL-3.0.txt"));
            let _ = std::fs::remove_dir(licenses);
        }
        let _ = std::fs::remove_dir(dir);
    }
    let _ = std::fs::remove_dir(root);
}

pub(super) fn pinned() -> bool {
    PIN.get()
}

pub(super) unsafe fn open(h: HWND) {
    PAGE.with_borrow_mut(|p| {
        if !p.loaded {
            std::thread::spawn(retire_launcher);
            p.choices = Choices::load();
            p.normalize();
            p.loaded = true;
        }
    });
    PIN.set(true);
    DragAcceptFiles(h, 1);
}

pub(super) unsafe fn leave(h: HWND) {
    PIN.set(false);
    DragAcceptFiles(h, 0);
    PAGE.with_borrow_mut(|p| p.finish_edit());
}

pub(super) fn shutdown() {
    PAGE.with_borrow_mut(|p| {
        p.cancel();
        if let Some(worker) = p.worker.take() {
            let _ = worker.join();
        }
        for job in [&p.reading, &p.detecting].into_iter().flatten() {
            job.cancel();
        }
    });
}

fn path(wide: &[u16]) -> PathBuf {
    std::ffi::OsString::from_wide(wide).into()
}

unsafe fn pick(h: HWND) -> Vec<PathBuf> {
    let mut buf = vec![0u16; 65536];
    let filter = wide("Videos\0*.mp4;*.mov;*.mkv;*.webm;*.avi;*.m4v;*.wmv;*.flv;*.mpg;*.mpeg;*.ts;*.mts;*.m2ts;*.3gp;*.ogv;*.gif\0All files\0*.*\0");
    let mut dlg = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as _,
        hwndOwner: h,
        lpstrFilter: filter.as_ptr(),
        lpstrFile: buf.as_mut_ptr(),
        nMaxFile: buf.len() as _,
        Flags: OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST | OFN_FILEMUSTEXIST | OFN_ALLOWMULTISELECT | OFN_EXPLORER,
        ..Default::default()
    };
    panel::modal(h, true);
    let ok = GetOpenFileNameW(&mut dlg);
    panel::modal(h, false);
    if ok == 0 {
        return vec![];
    }
    let mut parts = buf.split(|x| *x == 0).take_while(|s| !s.is_empty()).map(path);
    let Some(first) = parts.next() else { return vec![] };
    let files: Vec<_> = parts.map(|p| first.join(p)).collect();
    if files.is_empty() {
        vec![first]
    } else {
        files
    }
}

pub(super) unsafe fn input(h: HWND, msg: u32, w: usize, active: bool) -> bool {
    if msg == WM_TIMER && w == TIMER {
        if PAGE.with_borrow_mut(|p| p.tick(h)) && active {
            panel::refresh(h, false);
        }
        return true;
    }
    if msg != WM_DROPFILES {
        return false;
    }
    let drop = w as HDROP;
    let mut paths = Vec::new();
    if active {
        for i in 0..DragQueryFileW(drop, u32::MAX, null_mut(), 0) {
            let n = DragQueryFileW(drop, i, null_mut(), 0);
            let mut buf = vec![0; n as usize + 1];
            if n > 0 && DragQueryFileW(drop, i, buf.as_mut_ptr(), n + 1) == n {
                paths.push(path(&buf[..n as usize]));
            }
        }
    }
    DragFinish(drop);
    if !paths.is_empty() {
        PAGE.with_borrow_mut(|p| p.add(h, paths));
        panel::refresh(h, true);
    }
    true
}

// Obtain a shell data object for the real file. SHDoDragDrop supplies the
// default drop source and permits copying only, never moving the result.
unsafe fn drag_out(h: HWND, file: &std::path::Path) -> windows::core::Result<()> {
    use windows::core::{Interface, HSTRING};
    use windows::Win32::{
        System::Com::IDataObject,
        UI::Shell::{BHID_DataObject, IShellItem, SHCreateItemFromParsingName},
    };
    #[link(name = "shell32")]
    extern "system" {
        fn SHDoDragDrop(owner: HWND, data: *mut c_void, source: *mut c_void, effects: u32, effect: *mut u32) -> i32;
    }
    let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(file.as_os_str()), None)?;
    let data: IDataObject = item.BindToHandler(None, &BHID_DataObject)?;
    let mut effect = 0;
    windows::core::HRESULT(SHDoDragDrop(h, data.as_raw(), null_mut(), 1, &mut effect)).ok()
}

unsafe fn drag(h: HWND, file: &std::path::Path) {
    use windows_sys::Win32::System::Ole::{OleInitialize, OleUninitialize};
    let mut pt = POINT::default();
    GetCursorPos(&mut pt);
    if GetAsyncKeyState(VK_LBUTTON as _) >= 0 || DragDetect(h, pt) == 0 {
        return;
    }
    if OleInitialize(null()) < 0 {
        return;
    }
    DragAcceptFiles(h, 0);
    let result = drag_out(h, file);
    OleUninitialize();
    if pinned() {
        DragAcceptFiles(h, 1);
    }
    if result.is_err() {
        PAGE.with_borrow_mut(|p| p.message = "Cannot drag this file. Use Copy instead.".into());
    }
}

impl Page {
    fn finish_edit(&mut self) {
        let Some((id, value)) = self.edit.take() else { return };
        match id {
            7 => {
                self.choices.custom[(self.choices.mode == 2) as usize] = value;
                self.choices.save();
            }
            8 | 9 => self.trim[(id - 8) as usize] = value,
            _ => {}
        }
    }

    fn menu(&self, id: i32) -> Option<(Vec<String>, usize)> {
        let (items, current) = match id {
            6 => {
                return Some(
                    match self.choices.mode {
                        2 => (vec!["Discord GIF · 8 MB", "Small · 4 MB", "Tiny · 2 MB", "Custom…"], self.choices.gif),
                        1 => (vec!["High", "Medium", "Low"], self.choices.quality),
                        _ => (vec!["Discord · 20 MB", "Discord Nitro Basic · 50 MB", "WhatsApp · 64 MB", "WhatsApp Light · 16 MB", "Messenger · 25 MB", "Email · 18 MB", "Custom…"], self.choices.size),
                    }
                    .map_labels(),
                )
            }
            10 => (self.ladder(false), &self.res),
            11 => (self.ladder(true), &self.fps),
            12 => return Some((vec!["H.264", "H.265", "AV1 (SVT-AV1)", "VP9"], self.codec).map_labels()),
            13 => {
                let p = plan(&self.clips.first()?.info, &self.opts());
                (p.containers.iter().map(|s| s.to_string()).collect(), &self.container)
            }
            _ => return None,
        };
        let idx = items.iter().position(|v| v == current).unwrap_or_default();
        Some((items, idx))
    }

    fn select(&mut self, h: HWND, id: i32, index: usize, item: String) {
        match id {
            6 => {
                match self.choices.mode {
                    2 => self.choices.gif = index,
                    1 => self.choices.quality = index,
                    _ => self.choices.size = index,
                }
                if item.starts_with("Custom") {
                    self.edit = Some((7, String::new()));
                }
            }
            10 => self.res = item,
            11 => self.fps = item,
            12 => {
                self.codec = index;
                self.hardware.clear();
                self.normalize();
                self.detect(h);
            }
            13 => self.container = item,
            _ => return,
        }
        self.choices.save();
    }

    fn action(&mut self, h: HWND, id: i32) {
        self.message.clear();
        match id {
            2 if !self.downloading => self.install(h),
            3..=5 => {
                self.choices.mode = (id - 3) as usize;
                if id == 3 || id == 5 {
                    if self.res == "source" {
                        self.res.clear()
                    }
                    if self.fps == "source" {
                        self.fps.clear()
                    }
                }
                self.normalize();
                self.detect(h);
            }
            7..=9 => self.edit = Some((id, String::new())),
            14 => self.mute ^= true,
            15 => self.choices.gpu ^= true,
            16 => self.choices.auto_copy ^= true,
            17 => self.options ^= true,
            18 if !self.clips.is_empty() && self.running.is_none() => self.begin(h),
            19 => self.cancel(),
            20 => self.copy(h, self.outputs()),
            21 => self.reset(),
            22 if self.running.is_none() => {
                if let Some(job) = &self.reading {
                    job.cancel();
                }
                self.pending.clear();
                self.retry.clear();
                self.batch = None;
                self.clips.clear();
                self.trim = Default::default();
            }
            n if n >= ROW => {
                let i = ((n - ROW) / 4) as usize;
                let Some(c) = self.clips.get(i) else { return };
                match (n - ROW) % 4 {
                    1 => {
                        if let Some(out) = &c.output {
                            self.copy(h, vec![out.file.clone()]);
                        }
                    }
                    2 => {
                        if let Some(out) = &c.output {
                            if let Err(e) = video_shrink::platform::reveal(&out.file) {
                                self.message = e.to_string();
                            }
                        }
                    }
                    3 if self.running.is_none() && self.batch.is_none() => {
                        self.clips.remove(i);
                        if self.clips.is_empty() {
                            self.trim = Default::default();
                        }
                        self.normalize();
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        if matches!(id, 3..=5 | 15 | 16) {
            self.choices.save();
        }
    }
}

trait Labels {
    fn map_labels(self) -> (Vec<String>, usize);
}
impl Labels for (Vec<&str>, usize) {
    fn map_labels(self) -> (Vec<String>, usize) {
        (self.0.into_iter().map(String::from).collect(), self.1)
    }
}

pub(super) unsafe fn click(h: HWND, id: i32) {
    PAGE.with_borrow_mut(Page::finish_edit);
    if id == 1 {
        let files = pick(h);
        PAGE.with_borrow_mut(|p| p.add(h, files));
    } else if id >= ROW && (id - ROW) % 4 == 0 {
        let file = PAGE.with_borrow(|p| p.clips.get(((id - ROW) / 4) as usize).and_then(|c| c.output.as_ref()).map(|o| o.file.clone()));
        if let Some(file) = file {
            drag(h, &file);
        }
    } else if let Some((items, index)) = PAGE.with_borrow(|p| p.menu(id)) {
        actions::choose(super::VIDEO, id, items, index);
    } else {
        PAGE.with_borrow_mut(|p| p.action(h, id));
    }
}

pub(super) fn key(k: u16) -> bool {
    PAGE.with_borrow_mut(|p| {
        let Some((_, input)) = &mut p.edit else { return false };
        match k {
            VK_BACK => {
                input.pop();
            }
            VK_DELETE => input.clear(),
            VK_ESCAPE => p.edit = None,
            VK_TAB | VK_RETURN => p.finish_edit(),
            _ => {}
        }
        true
    })
}

pub(super) fn character(code: u32) -> bool {
    PAGE.with_borrow_mut(|p| {
        let Some((id, text)) = &mut p.edit else { return false };
        let Some(c) = char::from_u32(code) else { return false };
        if text.len() < 15 && (c.is_ascii_digit() || matches!(c, ',' | '.') || (*id != 7 && c == ':')) {
            text.push(c);
            return true;
        }
        false
    })
}

pub(crate) fn smoke() -> bool {
    video_shrink::smoke::run(&[]).is_ok()
}

pub(super) fn fixture(populated: bool) {
    PAGE.with_borrow_mut(|page| {
        *page = Page::default();
        if populated {
            page.clips.push(Clip {
                info: Info { name: "Desktop recording.mp4".into(), bytes: 101_656_553, width: 1920, height: 1080, fps: 60., duration: 20., codec: "h264".into(), video_bps: 40e6, ..Info::default() },
                status: String::new(),
                output: None,
                queued: false,
                thumb: None,
                fraction: 0.,
            });
            page.normalize();
        }
    })
}

#[test]
fn native_controls_feed_upstream_planner() {
    fixture(true);
    PAGE.with_borrow_mut(|page| {
        assert_eq!(page.opts().target_bytes, Some(20_000_000.));
        assert_eq!(page.opts().fps, "auto");
        for (i, mb) in SIZES.into_iter().enumerate() {
            page.choices.size = i;
            assert_eq!(page.opts().target_bytes, Some(mb as f64 * 1e6));
        }
        page.choices.mode = 1;
        page.normalize();
        assert_eq!(page.opts().res, "source");
        for (codec, &expected) in CODECS.iter().enumerate().take(4) {
            page.codec = codec;
            page.normalize();
            let opts = page.opts();
            let p = plan(&page.clips[0].info, &opts);
            assert_eq!(p.codec, expected);
            assert!(p.containers.contains(&opts.container.as_str()));
        }
        page.choices.mode = 2;
        page.choices.gif = GIF.len();
        page.choices.custom[1] = "2,5".into();
        page.trim = ["0:01.5".into(), "0:05".into()];
        page.normalize();
        let opts = page.opts();
        assert_eq!(opts.target_bytes, Some(2_500_000.));
        assert!(!opts.gpu);
        let p = plan(&page.clips[0].info, &opts);
        assert_eq!(p.codec, "gif");
        assert_eq!(p.duration, 3.5);
        assert_eq!(seconds("1:02:03.5"), Some(3723.5));
        assert_eq!(seconds("2::5"), None);
    });
    fixture(false);
}

#[test]
fn changing_page_does_not_cancel_video() {
    fixture(true);
    let job = Arc::new(Job::default());
    PAGE.with_borrow_mut(|p| {
        p.loaded = true;
        p.running = Some((0, job.clone()));
    });
    unsafe {
        open(null_mut());
        assert!(pinned());
        leave(null_mut());
        assert!(!pinned());
    }
    assert!(!job.cancelled());
    shutdown();
    assert!(job.cancelled());
    fixture(false);
}

#[test]
fn explorer_drop_preserves_unicode_paths_and_order() {
    use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
    let names = [r"C:\Filmy\Żółć 1.mp4", r"D:\Videos\🐱.mov"];
    // DROPFILES with fWide set, followed by a double-NUL-terminated list.
    let mut data = vec![20u16, 0, 0, 0, 0, 0, 0, 0, 1, 0];
    for name in names {
        data.extend(wide(name));
    }
    data.push(0);
    fixture(false);
    // Pause the reader so this test never opens any paths.
    PAGE.with_borrow_mut(|page| page.downloading = true);
    unsafe {
        let handle = GlobalAlloc(GMEM_MOVEABLE, data.len() * 2);
        let ptr = GlobalLock(handle);
        assert!(!ptr.is_null());
        std::ptr::copy_nonoverlapping(data.as_ptr(), ptr.cast(), data.len());
        GlobalUnlock(handle);
        assert!(input(null_mut(), WM_DROPFILES, handle as usize, true));
    }
    PAGE.with_borrow(|p| {
        assert_eq!(p.pending.len(), 2);
        assert_eq!(p.pending[0], PathBuf::from(names[0]));
        assert_eq!(p.pending[1], PathBuf::from(names[1]));
    });
    fixture(false);
}
pub(super) fn editing() -> bool {
    PAGE.with_borrow(|p| p.edit.is_some())
}
pub(super) fn add_files(h: HWND, files: Vec<String>) {
    PAGE.with_borrow_mut(|p| p.add(h, files.into_iter().map(PathBuf::from).collect()));
    panel::refresh(h, true);
}

pub(super) fn select(h: HWND, id: i32, index: usize, item: &str) {
    PAGE.with_borrow_mut(|p| {
        if p.menu(id).and_then(|(v, _)| v.get(index).cloned()).is_some_and(|x| x == item) {
            p.select(h, id, index, item.to_owned());
        }
    })
}
