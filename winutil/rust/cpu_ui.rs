//! Apps, process picker and profile editor. Driver work runs only while reading
//! or writing a selected app. A stale completion cannot replace a newer target.
use crate::{
    cpu::{Cpu, Rule},
    panel::{Panel, Style},
    render::rect,
    *,
};
use std::{cell::RefCell, thread::JoinHandle};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;

const DRIVER_RESULT: u32 = WM_APP + 164;
const BROWSE: i32 = 1;
const RUNNING: i32 = 2;
const SEARCH: i32 = 3;
const LIMIT: i32 = 4;
const RATE: i32 = 5;
const CUSTOM: i32 = 6;
const CPU0: i32 = 7;
const SMT: i32 = 8;
const EXPAND: i32 = 9;
const CPU_PRIORITY: i32 = 10;
const GPU_PRIORITY: i32 = 12;
const AUTO: i32 = 14;
const APPLY: i32 = 15;
const SAVE: i32 = 16;
const REMOVE: i32 = 17;
const CORE: i32 = 100;
const PROFILE: i32 = 200;
const PROCESS: i32 = 500;

#[derive(Default, PartialEq, Eq)]
enum Page {
    #[default]
    List,
    Running,
    Detail,
}
struct Completion {
    rev: usize,
    write: bool,
    result: Result<(u32, u32), i32>,
}
#[derive(Default)]
struct Ui {
    page: Page,
    apps: Vec<(String, String)>,
    search: String,
    typing: bool,
    expanded: bool,
    limit: u32,
    enabled: bool,
    available: bool,
    input: Option<String>,
    message: String,
    revision: usize,
    worker: Option<JoinHandle<Completion>>,
}
thread_local! {static STATE:RefCell<Ui>=RefCell::new(Ui::default());}
fn with<T>(f: impl FnOnce(&mut Ui, &mut Cpu) -> T) -> T {
    STATE.with_borrow_mut(|u| cpu::with(|c| f(u, c)))
}
impl Ui {
    fn results(&self) -> impl Iterator<Item = (usize, &(String, String))> {
        let q = self.search.to_lowercase();
        self.apps.iter().enumerate().filter(move |(_, a)| q.is_empty() || a.0.to_lowercase().contains(&q))
    }
    fn select(&mut self, c: &mut Cpu, h: HWND, name: &str, path: &str) {
        if !c.select(name, path) {
            return;
        }
        self.revision = self.revision.wrapping_add(1);
        self.page = Page::Detail;
        self.typing = false;
        self.limit = 144;
        self.enabled = false;
        self.available = false;
        self.expanded = false;
        self.apps = vec![];
        self.input = None;
        self.message.clear();
        self.start(h, c, None);
        panel::refresh(h, true)
    }
    fn start(&mut self, h: HWND, c: &mut Cpu, cap: Option<u32>) {
        if self.worker.is_some() {
            return;
        }
        let hwnd = h as usize;
        let name = c.selected.name.clone();
        let path = c.selected.path.clone();
        let rev = self.revision;
        self.worker = std::thread::Builder::new()
            .name("NVIDIA profile".into())
            .spawn(move || {
                let result = fps::request(&name, &path, cap);
                unsafe {
                    PostMessageW(hwnd as HWND, DRIVER_RESULT, 0, 0);
                }
                Completion { rev, result, write: cap.is_some() }
            })
            .ok();
        c.pending_bookmark = (self.worker.is_some() && cap.is_some()).then(|| c.selected.clone());
        self.message = if self.worker.is_none() {
            "Cannot start driver request."
        } else if cap.is_some() {
            "Saving NVIDIA profile…"
        } else {
            "Reading NVIDIA profile…"
        }
        .into();
    }
    fn apply(&mut self, c: &mut Cpu, h: HWND) {
        if self.available {
            self.start(h, c, Some(if self.enabled { self.limit } else { 0 }))
        }
    }
    fn finish(&mut self, c: &mut Cpu, h: HWND, exit: bool) {
        let Some(w) = self.worker.take() else { return };
        let pending = c.pending_bookmark.take();
        let Ok(done) = w.join() else {
            self.available = false;
            self.message = "Driver request failed.".into();
            return;
        };
        let bookmark = done.result.is_err() || pending.is_none_or(|r| c.remember(&r.name, &r.path));
        if exit {
            return;
        }
        if done.rev != self.revision {
            if self.page == Page::Detail {
                self.start(h, c, None)
            }
            return;
        }
        self.available = done.result.is_ok();
        match done.result {
            Ok((v, count)) => {
                self.enabled = v > 0;
                if v > 0 {
                    self.limit = v
                }
                self.message = if !bookmark {
                    "Driver saved. Could not save Apps shortcut.".into()
                } else if done.write {
                    "Saved in NVIDIA driver. Restart the app.".into()
                } else if count > 1 {
                    format!("Shared NVIDIA profile · {count} apps")
                } else {
                    String::new()
                }
            }
            Err(1) => self.message = "Executable path is too long for NVAPI.".into(),
            Err(2) => self.message = "Profile name is too long for NVAPI.".into(),
            Err(3) => self.message = "NVIDIA driver / NVAPI unavailable.".into(),
            Err(code) => self.message = format!("NVAPI error {code}. Profile not verified."),
        }
    }
    fn commit(&mut self, c: &mut Cpu, h: HWND, apply: bool) {
        let Some(v) = self.input.take().and_then(|s| s.parse::<u32>().ok()) else {
            return;
        };
        let old = self.limit;
        self.limit = v.clamp(1, 1023);
        if apply && old != self.limit && self.enabled {
            self.apply(c, h)
        }
    }
    fn leave(&mut self, c: &mut Cpu, h: HWND) {
        self.commit(c, h, true);
        self.page = Page::List;
        self.typing = false;
        self.apps = vec![];
        self.search.clear();
        self.revision = self.revision.wrapping_add(1)
    }
}
pub fn open(h: HWND) {
    with(|u, c| u.leave(c, h))
}
pub fn close(h: HWND) {
    with(|u, c| u.leave(c, h))
}
pub fn shutdown() {
    with(|u, c| u.finish(c, null_mut(), true))
}
pub fn back(h: HWND) -> bool {
    with(|u, c| {
        if u.page == Page::List {
            return false;
        }
        u.leave(c, h);
        true
    })
}
pub fn title() -> String {
    with(|u, _| {
        match u.page {
            Page::List => "Apps",
            Page::Running => "Running apps",
            Page::Detail => "App profile",
        }
        .to_string()
    })
}
fn row(p: &mut Panel, id: i32, title: &str, path: &str) {
    let title = cpu::label(title);
    let name = title.rsplit_once('.').filter(|(_, ext)| ext.eq_ignore_ascii_case("exe")).map_or(title, |(stem, _)| stem);
    p.add(rect(18, p.y, 342, p.y + 62), id, Style::Program, name, false);
    p.items.last_mut().unwrap().value = path.into();
    p.gap(68)
}
fn priority(p: &mut Panel, name: &str, level: i32, id: i32) {
    p.value(id, name, format!("{}  ⌄", cpu::priority(level)));
}
pub(crate) fn select_priority(id: i32, index: usize) {
    if index > 5 {
        return;
    }
    with(|u, c| {
        if u.page != Page::Detail {
            return;
        }
        let value = index as i32 - 1;
        match id {
            CPU_PRIORITY => c.selected.cpu = value,
            GPU_PRIORITY => c.selected.gpu = value,
            _ => return,
        }
        c.status.clear();
    });
}
fn detail(p: &mut Panel, c: &Cpu, u: &Ui) {
    let r = &c.selected;
    row(p, 0, &r.name, &r.path);
    let ready = u.available && u.worker.is_none();
    let y = p.y;
    let limit = if u.worker.is_some() {
        "…".to_string()
    } else if let Some(v) = &u.input {
        format!("{v}|")
    } else if !u.available {
        "—".to_string()
    } else {
        format!("{}", u.limit)
    };
    p.add(rect(18, y, 234, y + 40), if ready { LIMIT } else { 0 }, Style::Toggle, "FPS lock", u.enabled);
    p.add(rect(238, y, 342, y + 40), if ready { RATE } else { 0 }, Style::Button, limit, u.input.is_some());
    p.gap(45);
    if !u.message.is_empty() {
        p.hint(&u.message)
    }
    p.section("CPU cores");
    p.toggle(CUSTOM, "Use custom CPU cores", r.affinity);
    p.toggle(CPU0, "Exclude CPU 0", r.mask & 1 == 0);
    p.toggle(SMT, "Exclude SMT siblings", c.smt_excluded());
    p.value(EXPAND, "Choose cores", format!("{} selected  {}", r.mask.count_ones(), if u.expanded { "⌃" } else { "⌄" }));
    if u.expanded {
        let n = c.all.count_ones() as i32;
        for i in 0..n {
            let x = 18 + i % 8 * 41;
            let y = p.y + i / 8 * 37;
            p.add(rect(x, y, x + 37, y + 33), CORE + i, Style::Core, i, r.mask & (1 << i) != 0)
        }
        p.gap(((n + 7) / 8) * 37 + 5)
    }
    p.gap(6);
    p.section("Process priority");
    priority(p, "CPU priority", r.cpu, CPU_PRIORITY);
    priority(p, "GPU priority", r.gpu, GPU_PRIORITY);
    p.toggle(AUTO, "Apply when app starts", r.auto);
    if !c.status.is_empty() {
        p.hint(&c.status)
    }
    if c.event_status() == -1 {
        p.hint(if c.fallback() { "Process events unavailable. Using foreground apps." } else { "Automatic profile application is unavailable." })
    }
    let y = p.y;
    p.add(rect(18, y, 176, y + 39), APPLY, Style::Button, "Apply now", false);
    p.add(rect(182, y, 342, y + 39), SAVE, Style::Primary, "Save profile", false);
    p.gap(44);
    p.button(REMOVE, "Remove saved profile")
}
pub fn build(p: &mut Panel) {
    with(|u, c| match u.page {
        Page::List => {
            p.section("Applications");
            p.button(BROWSE, "Choose program (.exe)");
            p.button(RUNNING, "Choose running program (.exe)");
            p.gap(10);
            p.section("Saved profiles");
            if c.rules.is_empty() {
                p.hint("Choose a program to create its profile")
            }
            for (i, r) in c.rules.iter().enumerate() {
                row(p, PROFILE + i as i32, cpu::label(&r.name), if r.path.is_empty() { &r.name } else { &r.path })
            }
            if !c.status.is_empty() {
                p.hint(&c.status)
            }
        }
        Page::Running => {
            let search = if u.search.is_empty() { "Search by program name…".to_string() } else { format!("{}{}", u.search, if u.typing { "|" } else { "" }) };
            p.add(rect(18, p.y, 342, p.y + 40), SEARCH, Style::Button, search, u.typing);
            p.gap(48);
            let mut count = 0;
            for (i, (name, path)) in u.results() {
                row(p, PROCESS + i as i32, name, path);
                count += 1
            }
            if count == 0 {
                p.hint("No matching programs")
            } else {
                p.hint(format!("{count} programs"))
            }
        }
        Page::Detail => detail(p, c, u),
    })
}
pub fn adjustable(id: i32) -> bool {
    matches!(id, RATE | CPU_PRIORITY | GPU_PRIORITY)
}
pub fn click(h: HWND, id: i32, delta: i32) {
    if delta != 0 && !adjustable(id) {
        return;
    }
    if id == BROWSE {
        panel::modal(h, true);
        let chosen = cpu::browse(h);
        panel::modal(h, false);
        {
            if let Some((name, path)) = chosen {
                with(|u, c| u.select(c, h, &name, &path))
            }
        }
        return;
    }
    with(|u, c| {
        if id != RATE {
            u.commit(c, h, !matches!(id, LIMIT | APPLY | SAVE | REMOVE))
        }
        match id {
            RUNNING => {
                u.apps = cpu::running();
                u.search.clear();
                u.page = Page::Running;
                u.typing = true;
                panel::refresh(h, true)
            }
            SEARCH => u.typing = true,
            LIMIT if u.available && u.worker.is_none() => {
                u.enabled = !u.enabled;
                u.apply(c, h)
            }
            RATE if u.available && u.worker.is_none() => {
                if delta == 0 {
                    u.input = Some(String::new())
                } else {
                    u.limit = (u.limit as i32 + delta).clamp(1, 1023) as u32;
                    if u.enabled {
                        u.apply(c, h)
                    }
                }
            }
            CUSTOM => {
                c.selected.affinity = !c.selected.affinity;
                c.status.clear()
            }
            CPU0 => c.toggle(0),
            SMT => c.toggle_smt(),
            EXPAND => u.expanded = !u.expanded,
            CPU_PRIORITY | GPU_PRIORITY => {
                let v = if id < GPU_PRIORITY { &mut c.selected.cpu } else { &mut c.selected.gpu };
                if delta == 0 {
                    let options = (-1..=4).map(|i| cpu::priority(i).to_owned()).collect();
                    app::send(Event::Choices(crate::flyout::APPS, id, options, (*v + 1) as usize));
                    return;
                }
                *v = (*v + delta).clamp(-1, 4);
                c.status.clear();
            }
            AUTO => c.selected.auto = !c.selected.auto,
            APPLY => {
                u.apply(c, h);
                c.apply_now()
            }
            SAVE => {
                u.apply(c, h);
                c.save(h)
            }
            REMOVE => {
                if c.remove(h) {
                    u.leave(c, h);
                    panel::refresh(h, true)
                }
            }
            id if id >= PROCESS => {
                if let Some((name, path)) = u.apps.get((id - PROCESS) as usize).cloned() {
                    u.select(c, h, &name, &path)
                }
            }
            id if id >= PROFILE => {
                if let Some(r) = c.rules.get((id - PROFILE) as usize).cloned() {
                    u.select(c, h, &r.name, &r.path)
                }
            }
            id if id >= CORE => c.toggle((id - CORE) as u32),
            _ => {}
        }
    })
}
pub fn editing() -> bool {
    STATE.with_borrow(|u| u.input.is_some() || u.page == Page::Running && u.typing)
}
pub fn input(h: HWND, msg: u32, key: usize, _data: isize, active: bool) -> bool {
    if msg == DRIVER_RESULT {
        with(|u, c| u.finish(c, h, false));
        if active {
            panel::refresh(h, false);
        }
        return true;
    }
    if !active || !matches!(msg, WM_KEYDOWN | WM_CHAR) {
        return false;
    }
    with(|u, c| {
        let k = key as u16;
        if u.page == Page::Running && u.typing {
            if msg == WM_CHAR {
                if k == VK_BACK {
                    u.search.pop();
                } else if let Some(ch) = char::from_u32(key as u32).filter(|ch| !ch.is_control() && u.search.len() < 260) {
                    u.search.push(ch)
                }
                panel::refresh(h, true)
            } else {
                match k {
                    VK_ESCAPE if u.search.is_empty() => {
                        u.leave(c, h);
                        panel::refresh(h, true)
                    }
                    VK_ESCAPE => {
                        u.search.clear();
                        panel::refresh(h, true)
                    }
                    VK_TAB | VK_DOWN => {
                        u.typing = false;
                        return false;
                    }
                    65 if unsafe { GetKeyState(VK_CONTROL as i32) } < 0 => {
                        u.search.clear();
                        panel::refresh(h, true)
                    }
                    VK_RETURN => {
                        let first = u.results().next().map(|(_, a)| a.clone());
                        if let Some((name, path)) = first {
                            u.select(c, h, &name, &path)
                        }
                    }
                    _ => {}
                }
            }
            return true;
        }
        if let Some(v) = &mut u.input {
            if msg == WM_CHAR {
                if k == VK_BACK {
                    v.pop();
                } else if (48..=57).contains(&k) && v.len() < 4 {
                    v.push(k as u8 as char)
                }
            } else {
                match k {
                    VK_RETURN | VK_TAB => u.commit(c, h, true),
                    VK_ESCAPE => u.input = None,
                    _ => {}
                }
            }
            panel::refresh(h, false);
            return true;
        }
        false
    })
}
pub fn fixture(name: &str) {
    with(|u, c| {
        let game = Rule { name: "ExampleGame.exe".into(), path: "C:\\Games\\ExampleGame.exe".into(), mask: 0xfffe, ..Default::default() };
        c.rules = vec![game.clone(), Rule { name: "Browser.exe".into(), path: "C:\\Apps\\Browser.exe".into(), mask: 0xffff, auto: false, ..Default::default() }];
        c.selected = game;
        c.all = 65535;
        c.cores = (0..8).map(|i| 3 << (2 * i)).collect();
        c.status.clear();
        u.page = match name {
            "profile" => Page::Detail,
            "processes" => Page::Running,
            _ => Page::List,
        };
        u.available = true;
        u.enabled = true;
        u.limit = 141;
        u.expanded = name == "profile";
        u.message.clear();
        u.apps = ["Browser", "Discord", "ExampleGame", "Music", "Notes", "Terminal"].iter().map(|s| (format!("{s}.exe"), format!("C:\\Apps\\{s}.exe"))).collect()
    })
}
#[test]
fn editor() {
    assert!(adjustable(RATE) && adjustable(GPU_PRIORITY));
    assert!(!adjustable(REMOVE) && !adjustable(SAVE));
    fixture("profile");
    select_priority(CPU_PRIORITY, 5);
    select_priority(GPU_PRIORITY, 2);
    with(|_, c| assert_eq!((c.selected.cpu, c.selected.gpu), (4, 1)));
    select_priority(CPU_PRIORITY, 0);
    with(|_, c| assert_eq!(c.selected.cpu, -1));
    click(null_mut(), AUTO, -1);
    with(|_, c| assert!(c.selected.auto));
    for name in ["apps", "profile", "processes"] {
        fixture(name);
        let mut p = Panel::default();
        build(&mut p);
        let ids: Vec<_> = p.items.iter().filter(|v| v.id != 0).map(|v| v.id).collect();
        assert!(!ids.is_empty());
        assert_eq!(ids.len(), ids.iter().collect::<std::collections::HashSet<_>>().len());
    }
    with(|u, _| {
        u.search = "GAME".into();
        assert_eq!(u.results().map(|(i, _)| i).collect::<Vec<_>>(), [2]);
    })
}
