//! Per-application CPU affinity and scheduling profiles. Idle when no
//! automatic rules exist. WMI and foreground events share a single worker.
use crate::*;
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    fs::{self, File},
    io::Write,
    os::windows::{ffi::OsStrExt, io::AsRawHandle, process::CommandExt},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicI32, Ordering},
        mpsc::{self, Receiver, SyncSender},
        Arc,
    },
    thread,
    time::Duration,
};
use windows_sys::Win32::{
    Storage::FileSystem::{MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH},
    System::{Diagnostics::ToolHelp::*, LibraryLoader::GetProcAddress, SystemInformation::*, Threading::*, WindowsProgramming::*},
    UI::{Accessibility::*, Controls::Dialogs::*},
};
fn wide(s: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain([0]).collect()
}
fn string(s: &[u16]) -> String {
    String::from_utf16_lossy(&s[..s.iter().position(|v| *v == 0).unwrap_or(s.len())])
}
fn valid(name: &str) -> bool {
    if name.len() <= 4 || name.encode_utf16().count() > 260 || name.chars().any(|c| c < ' ' || "\\/:*?\"<>|".contains(c)) {
        return false;
    }
    let lower = name.to_lowercase();
    lower.ends_with(".exe")
        && !matches!(
            lower.as_str(),
            "csrss.exe"
                | "smss.exe"
                | "wininit.exe"
                | "winlogon.exe"
                | "lsass.exe"
                | "services.exe"
                | "svchost.exe"
                | "fontdrvhost.exe"
                | "vgc.exe"
                | "vgtray.exe"
                | "vgk.exe"
                | "faceitclient.exe"
                | "faceitservice.exe"
                | "faceitac.exe"
                | "eac_launcher.exe"
                | "start_protected_game.exe"
                | "easyanticheat.exe"
                | "easyanticheat_eos.exe"
                | "beservice.exe"
                | "bedaisy.exe"
                | "anticheatlauncher.exe"
        )
}
pub(crate) fn label(name: &str) -> &str {
    match name.to_ascii_lowercase().as_str() {
        "cs2.exe" => "Counter-Strike 2",
        "project8.exe" => "Deadlock",
        "valorant-win64-shipping.exe" => "VALORANT",
        _ => name,
    }
}
pub(crate) fn priority(v: i32) -> &'static str {
    ["Idle", "Below Normal", "Normal", "Above Normal", "High"].get(v as usize).copied().unwrap_or("Unchanged")
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Rule {
    pub name: String,
    pub path: String,
    pub mask: u64,
    pub auto: bool,
    pub affinity: bool,
    pub cpu: i32,
    pub gpu: i32,
}
impl Default for Rule {
    fn default() -> Self {
        Self { name: String::new(), path: String::new(), mask: 0, auto: true, affinity: true, cpu: -1, gpu: -1 }
    }
}
impl Rule {
    fn matches(&self, name: &str, path: &str) -> bool {
        self.name.to_lowercase() == name.to_lowercase() && self.path.to_lowercase() == path.to_lowercase()
    }
    fn valid(&self, all: u64) -> bool {
        valid(&self.name) && !self.path.contains(['\n', '\r', '\0']) && (!self.affinity || (self.mask != 0 && self.mask & !all == 0)) && (-1..=4).contains(&self.cpu) && (-1..=4).contains(&self.gpu)
    }
}
#[derive(Default)]
pub(crate) struct Cpu {
    pub rules: Vec<Rule>,
    pub selected: Rule,
    // At most one asynchronous FPS write can be active. Removing or resetting
    // a profile must cancel its pending shortcut even if the driver succeeds.
    pub pending_bookmark: Option<Rule>,
    pub status: String,
    pub cores: Vec<u64>,
    pub all: u64,
    file: PathBuf,
    watch: Option<Watch>,
    hook: HWINEVENTHOOK,
}
thread_local! {static STATE:RefCell<Cpu>=RefCell::new(Cpu::default());}
pub(crate) fn with<T>(f: impl FnOnce(&mut Cpu) -> T) -> T {
    STATE.with_borrow_mut(f)
}
pub(crate) fn targets() -> Vec<(String, String)> {
    with(|s| s.rules.iter().map(|r| (r.name.clone(), r.path.clone())).collect())
}

fn topology() -> Result<Vec<u64>, &'static str> {
    unsafe {
        if GetActiveProcessorGroupCount() != 1 {
            return Err("Multiple CPU groups are unsupported by this Affinity mode.");
        }
        let count = GetActiveProcessorCount(0);
        if !(1..=64).contains(&count) {
            return Err("Unsupported logical processor count.");
        }
        let mut bytes = 0;
        GetLogicalProcessorInformationEx(RelationProcessorCore, null_mut(), &mut bytes);
        if bytes == 0 || GetLastError() != ERROR_INSUFFICIENT_BUFFER {
            return Err("Cannot read physical core topology.");
        }
        let mut data = vec![0u64; bytes.div_ceil(8) as usize];
        if GetLogicalProcessorInformationEx(RelationProcessorCore, data.as_mut_ptr().cast(), &mut bytes) == 0 {
            return Err("CPU topology query failed.");
        }
        let mut offset = 0;
        let mut cores = vec![];
        let mut seen = 0;
        while offset + 8 <= bytes as usize {
            let ptr = data.as_ptr().cast::<u8>().add(offset);
            let size = ptr.add(4).cast::<u32>().read_unaligned() as usize;
            if size < 8 || offset + size > bytes as usize {
                break;
            }
            if size >= 8 + size_of::<PROCESSOR_RELATIONSHIP>() && ptr.cast::<i32>().read_unaligned() == RelationProcessorCore {
                let cpu = ptr.add(8).cast::<PROCESSOR_RELATIONSHIP>().read_unaligned();
                if cpu.GroupCount > 0 {
                    let group = cpu.GroupMask[0];
                    if group.Group != 0 {
                        return Err("Unsupported CPU group.");
                    }
                    let mask = group.Mask as u64;
                    if mask != 0 && seen & mask == 0 {
                        cores.push(mask);
                        seen |= mask
                    }
                }
            }
            offset += size
        }
        if seen != u64::MAX >> (64 - count) || cores.is_empty() {
            return Err("CPU physical/SMT topology could not be validated.");
        }
        Ok(cores)
    }
}
fn value(file: &Path, section: &str, key: &str) -> String {
    let mut buf = vec![0; 32768];
    unsafe {
        GetPrivateProfileStringW(wide(section).as_ptr(), wide(key).as_ptr(), w!(""), buf.as_mut_ptr(), 32768, wide(file).as_ptr());
    }
    string(&buf)
}
fn count(file: &Path) -> usize {
    value(file, "Rules", "Count").parse::<usize>().unwrap_or(0).min(128)
}
fn move_profile(from: &Path, to: &Path, replace: bool) -> bool {
    let flags = MOVEFILE_WRITE_THROUGH | if replace { MOVEFILE_REPLACE_EXISTING } else { 0 };
    unsafe { MoveFileExW(wide(from).as_ptr(), wide(to).as_ptr(), flags) != 0 }
}
impl Cpu {
    fn load(&mut self, path: &Path) {
        self.status.clear();
        self.file = path.with_file_name("cpu_affinity.ini");
        self.cores = topology().unwrap_or_else(|e| {
            self.status = e.into();
            vec![]
        });
        self.all = self.cores.iter().fold(0, |mask, c| mask | c);
        let temp = self.file.with_extension("ini.tmp");
        if !self.file.exists() && temp.exists() && count(&temp) > 0 && move_profile(&temp, &self.file, false) {
            self.status = "Recovered CPU profiles from the previous version.".into()
        }
        self.rules.clear();
        for i in 0..count(&self.file) {
            let section = format!("Rule{i}");
            let read = |k| value(&self.file, &section, k);
            let rule = Rule {
                name: read("Name"),
                path: read("Path"),
                mask: read("Mask").parse().unwrap_or(0),
                auto: read("Auto") != "0",
                affinity: read("AffinityEnabled") != "0",
                cpu: read("CPUPriority").parse::<i32>().unwrap_or(-1).clamp(-1, 4),
                gpu: read("GPUPriority").parse::<i32>().unwrap_or(-1).clamp(-1, 4),
            };
            if rule.valid(self.all) {
                self.rules.push(rule)
            }
        }
        self.selected = Rule { mask: self.all, ..Default::default() }
    }
    fn persist(&self, rules: &[Rule]) -> Result<(), &'static str> {
        if rules.len() > 128 {
            return Err("Up to 128 profiles are supported.");
        }
        let mut data = format!("\u{feff}[Rules]\r\nCount={}\r\n", rules.len());
        for (i, r) in rules.iter().enumerate() {
            data.push_str(&format!(
                "\r\n[Rule{i}]\r\nName={}\r\nPath={}\r\nMask={}\r\nAuto={}\r\nAffinityEnabled={}\r\nCPUPriority={}\r\nGPUPriority={}\r\n",
                r.name, r.path, r.mask, r.auto as u8, r.affinity as u8, r.cpu, r.gpu
            ));
        }
        let temp = self.file.with_extension("ini.tmp");
        if let Some(dir) = self.file.parent() {
            fs::create_dir_all(dir).map_err(|_| "CPU profiles: settings directory is not writable.")?
        }
        let mut file = File::create(&temp).map_err(|_| "CPU profiles: cannot create settings file (access denied?).")?;
        let bytes = data.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>();
        let ok = file.write_all(&bytes).and_then(|_| file.sync_all()).is_ok();
        drop(file);
        if !ok || !move_profile(&temp, &self.file, true) {
            return Err("CPU profiles: save failed. Existing profiles were kept.");
        }
        if value(&self.file, "Rules", "Count") != rules.len().to_string() {
            return Err("CPU profiles: failed to verify saved configuration.");
        }
        Ok(())
    }
    fn update(&mut self, rules: Vec<Rule>) -> bool {
        match self.persist(&rules) {
            Ok(()) => {
                self.rules = rules;
                true
            }
            Err(e) => {
                self.status = e.into();
                false
            }
        }
    }
    pub fn select(&mut self, name: &str, path: &str) -> bool {
        if !valid(name) {
            self.status = "Protected/system executables cannot be managed.".into();
            return false;
        }
        self.selected = self.rules.iter().find(|r| r.matches(name, path)).cloned().unwrap_or_else(|| Rule { name: name.into(), path: path.into(), mask: self.all, ..Default::default() });
        self.status.clear();
        true
    }
    pub fn remember(&mut self, name: &str, path: &str) -> bool {
        if self.rules.iter().any(|r| r.matches(name, path)) {
            return true;
        }
        if !valid(name) {
            return false;
        }
        let mut rules = self.rules.clone();
        rules.push(Rule { name: name.into(), path: path.into(), mask: self.all, auto: false, affinity: false, ..Default::default() });
        self.update(rules)
    }
    pub fn save(&mut self, h: HWND) {
        let rule = &self.selected;
        if !rule.valid(self.all) {
            self.status = "Invalid CPU mask or unsupported processor topology.".into();
            return;
        }
        let mut rules = self.rules.clone();
        if let Some(v) = rules.iter_mut().find(|v| v.matches(&rule.name, &rule.path)) {
            *v = rule.clone()
        } else {
            rules.push(rule.clone())
        }
        if self.update(rules) {
            self.refresh(h);
            self.status = format!("Profile saved to disk. Auto-apply {}.", if self.selected.auto { "enabled" } else { "disabled" });
        }
    }
    pub fn remove(&mut self, h: HWND) -> bool {
        let mut rules = self.rules.clone();
        rules.retain(|v| !v.matches(&self.selected.name, &self.selected.path));
        if rules.len() == self.rules.len() {
            self.status = "No saved profile for this application.".into();
            return false;
        }
        if !self.update(rules) {
            return false;
        }
        if self.pending_bookmark.as_ref().is_some_and(|r| r.matches(&self.selected.name, &self.selected.path)) {
            self.pending_bookmark = None;
        }
        self.refresh(h);
        self.selected = Rule { name: self.selected.name.clone(), path: self.selected.path.clone(), mask: self.all, ..Default::default() };
        self.status = "Profile removed (running processes retain current affinity).".into();
        true
    }
    fn first(&self) -> u64 {
        self.cores.iter().fold(0, |v, &c| v | c.isolate_lowest_one())
    }
    pub fn smt_excluded(&self) -> bool {
        self.all != 0 && self.selected.mask & !self.first() == 0
    }
    pub fn toggle_smt(&mut self) {
        let first = self.first();
        if self.smt_excluded() {
            for &c in &self.cores {
                if c & self.selected.mask != 0 {
                    self.selected.mask |= c
                }
            }
        } else {
            self.selected.mask &= first
        }
        if self.selected.mask == 0 {
            self.selected.mask = first
        }
        self.status.clear()
    }
    pub fn toggle(&mut self, i: u32) {
        if i >= self.all.count_ones() {
            return;
        }
        let next = self.selected.mask ^ (1u64 << i);
        if next != 0 {
            self.selected.mask = next
        }
        self.status.clear()
    }
}
struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}
fn processes(mut visit: impl FnMut(u32, &str)) -> bool {
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return false;
        }
        let snap = Handle(snap);
        let mut p = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as _, ..Default::default() };
        let mut ok = Process32FirstW(snap.0, &mut p);
        while ok != 0 {
            let pid = p.th32ProcessID;
            if pid > 4 && pid != GetCurrentProcessId() {
                visit(pid, &string(&p.szExeFile))
            }
            ok = Process32NextW(snap.0, &mut p)
        }
        true
    }
}
fn image(h: HANDLE) -> Option<String> {
    let mut buf = vec![0; 32768];
    let mut len = 32768;
    (unsafe { QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len) } != 0).then(|| string(&buf[..len as usize]))
}
fn process_image(pid: u32) -> Option<String> {
    let p = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if p.is_null() {
        return None;
    }
    image(Handle(p).0)
}
pub(crate) fn running() -> Vec<(String, String)> {
    let mut out = vec![];
    processes(|pid, name| {
        if valid(name) {
            if let Some(path) = process_image(pid) {
                out.push((name.into(), path))
            }
        }
    });
    out.sort_by_cached_key(|(name, path): &(String, String)| (name.to_lowercase(), path.to_lowercase()));
    out.dedup_by(|a, b| a.1.to_lowercase() == b.1.to_lowercase());
    out
}
pub(crate) fn browse(owner: HWND) -> Option<(String, String)> {
    unsafe {
        let mut buf = vec![0; 32768];
        let filter = wide("Executables (*.exe)\0*.exe\0All files\0*.*\0");
        let mut ofn = OPENFILENAMEW {
            lStructSize: size_of::<OPENFILENAMEW>() as _,
            hwndOwner: owner,
            lpstrFile: buf.as_mut_ptr(),
            nMaxFile: 32768,
            lpstrFilter: filter.as_ptr(),
            nFilterIndex: 1,
            Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
            ..Default::default()
        };
        if GetOpenFileNameW(&mut ofn) == 0 {
            return None;
        }
        let path = string(&buf);
        let name = Path::new(&path).file_name()?.to_str()?.to_owned();
        Some((name, path))
    }
}
unsafe fn gpu_priority(h: HANDLE, v: i32) -> bool {
    let gdi = GetModuleHandleW(w!("gdi32.dll"));
    if gdi.is_null() {
        return false;
    }
    let Some(set) = GetProcAddress(gdi, c"D3DKMTSetProcessSchedulingPriorityClass".as_ptr().cast()) else {
        return false;
    };
    let Some(get) = GetProcAddress(gdi, c"D3DKMTGetProcessSchedulingPriorityClass".as_ptr().cast()) else {
        return false;
    };
    type Raw = unsafe extern "system" fn() -> isize;
    let set = std::mem::transmute::<Raw, unsafe extern "system" fn(HANDLE, i32) -> i32>(set);
    let get = std::mem::transmute::<Raw, unsafe extern "system" fn(HANDLE, *mut i32) -> i32>(get);
    let mut actual = -1;
    (get(h, &mut actual) >= 0 && actual == v) || (set(h, v) >= 0 && get(h, &mut actual) >= 0 && actual == v)
}
fn verified(h: HANDLE, mask: usize) -> bool {
    let mut current = 0;
    let mut available = 0;
    unsafe { GetProcessAffinityMask(h, &mut current, &mut available) != 0 && mask & !available == 0 && current == mask }
}
fn apply_pid(pid: u32, rule: &Rule, all: u64, attempts: Option<&mut HashMap<(u32, usize), u64>>, index: usize) -> Result<String, String> {
    unsafe {
        if pid <= 4 || pid == GetCurrentProcessId() || !rule.valid(all) {
            return Err("Invalid CPU mask or unsupported processor topology.".into());
        }
        let h = OpenProcess(PROCESS_SET_INFORMATION | PROCESS_QUERY_INFORMATION | PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return Err("Cannot open process (protected / access denied).".into());
        }
        let _guard = Handle(h);
        let mut times = [FILETIME::default(); 4];
        if GetProcessTimes(h, &mut times[0], &mut times[1], &mut times[2], &mut times[3]) == 0 {
            return Err("Process unavailable.".into());
        }
        let created = (times[0].dwHighDateTime as u64) << 32 | times[0].dwLowDateTime as u64;
        let Some(path) = image(h) else {
            return Err("Process unavailable or path mismatch.".into());
        };
        if created == 0
            || Path::new(&path).file_name().is_none_or(|v| v.to_string_lossy().to_lowercase() != rule.name.to_lowercase())
            || (!rule.path.is_empty() && path.to_lowercase() != rule.path.to_lowercase())
        {
            return Err("Process unavailable or path mismatch.".into());
        }
        if let Some(cache) = attempts {
            if cache.insert((pid, index), created) == Some(created) {
                return Ok(String::new());
            }
        }
        let mut failed = vec![];
        let mut total = 0;
        if rule.affinity {
            total += 1;
            let mask = rule.mask as usize;
            let (mut before, mut available) = (0, 0);
            if GetProcessAffinityMask(h, &mut before, &mut available) == 0 || mask & !available != 0 || (before != mask && (SetProcessAffinityMask(h, mask) == 0 || !verified(h, mask))) {
                failed.push("Affinity")
            }
        }
        if rule.cpu >= 0 {
            total += 1;
            let class = [IDLE_PRIORITY_CLASS, BELOW_NORMAL_PRIORITY_CLASS, NORMAL_PRIORITY_CLASS, ABOVE_NORMAL_PRIORITY_CLASS, HIGH_PRIORITY_CLASS][rule.cpu as usize];
            if GetPriorityClass(h) != class && (SetPriorityClass(h, class) == 0 || GetPriorityClass(h) != class) {
                failed.push("CPU priority")
            }
        }
        if rule.gpu >= 0 {
            total += 1;
            if !gpu_priority(h, rule.gpu) {
                failed.push("GPU priority")
            }
        }
        if total == 0 {
            return Err("No process settings selected.".into());
        }
        if failed.is_empty() {
            Ok(format!("Verified {total}/{total} settings."))
        } else {
            Err(format!("Applied {}/{total} settings. Blocked {}", total - failed.len(), failed.join(", ")))
        }
    }
}
impl Cpu {
    pub fn apply_now(&mut self) {
        let mut status = "No matching process is currently running.".to_string();
        if !processes(|pid, name| {
            if self.selected.name.to_lowercase() == name.to_lowercase() {
                status = apply_pid(pid, &self.selected, self.all, None, 0).unwrap_or_else(|e| e)
            }
        }) {
            status = "Cannot enumerate running processes.".into()
        }
        self.status = status
    }
}

use windows::{
    core::{BSTR, PCWSTR},
    Win32::System::{
        Com::*,
        Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE},
        Variant::VARIANT,
        Wmi::*,
    },
};
struct Watch {
    stop: Arc<AtomicBool>,
    ready: Arc<AtomicI32>,
    error: Arc<AtomicI32>,
    tx: SyncSender<u32>,
    handle: Option<thread::JoinHandle<()>>,
}
impl Drop for Watch {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        let _ = self.tx.try_send(0);
        if let Some(t) = self.handle.take() {
            let _ = t.join();
        }
    }
}
unsafe fn subscribe() -> windows::core::Result<IEnumWbemClassObject> {
    let locator: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER)?;
    let empty = BSTR::new();
    let services = locator.ConnectServer(&BSTR::from("ROOT\\CIMV2"), &empty, &empty, &empty, 0, &empty, None)?;
    CoSetProxyBlanket(&services, RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE, PCWSTR::null(), RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE, None, EOAC_NONE)?;
    services.ExecNotificationQuery(&BSTR::from("WQL"), &BSTR::from("SELECT * FROM Win32_ProcessStartTrace"), WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY, None)
}
unsafe fn process_event(obj: &IWbemClassObject) -> Option<(u32, String)> {
    let mut pid = VARIANT::default();
    let mut name = VARIANT::default();
    obj.Get(windows::core::w!("ProcessID"), 0, &mut pid, None, None).ok()?;
    obj.Get(windows::core::w!("ProcessName"), 0, &mut name, None, None).ok()?;
    Some((u32::try_from(&pid).ok()?, BSTR::try_from(&name).ok()?.to_string()))
}
struct Worker {
    rules: Vec<Rule>,
    all: u64,
    attempts: HashMap<(u32, usize), u64>,
    prune_at: usize,
    stop: Arc<AtomicBool>,
}
impl Worker {
    fn apply(&mut self, pid: u32, name: &str, mut delay: bool) {
        for (i, r) in self.rules.iter().enumerate() {
            if !name.eq_ignore_ascii_case(&r.name) && ((name.is_ascii() && r.name.is_ascii()) || name.to_lowercase() != r.name.to_lowercase()) {
                continue;
            }
            if delay {
                thread::sleep(Duration::from_millis(150));
                delay = false;
            }
            if self.stop.load(Ordering::Acquire) {
                return;
            }
            let _ = apply_pid(pid, r, self.all, Some(&mut self.attempts), i);
        }
        // WMI supplies start events only. Discard exited processes after a
        // batch of new matches without keeping a periodic process scanner.
        if self.attempts.len() >= self.prune_at {
            let mut live = HashSet::new();
            if processes(|pid, _| {
                live.insert(pid);
            }) {
                self.attempts.retain(|(pid, _), _| live.contains(pid));
            }
            self.prune_at = self.attempts.len() + 512;
        }
    }
    fn queued(&mut self, pid: u32) {
        if pid == 0 {
            let mut live = HashSet::new();
            processes(|pid, name| {
                live.insert(pid);
                self.apply(pid, name, false);
            });
            self.attempts.retain(|(pid, _), _| live.contains(pid))
        } else if let Some(path) = process_image(pid) {
            if let Some(name) = Path::new(&path).file_name().and_then(|v| v.to_str()) {
                self.apply(pid, name, false)
            }
        }
    }
    unsafe fn run(&mut self, ready: Arc<AtomicI32>, error: Arc<AtomicI32>, rx: Receiver<u32>) {
        let com = CoInitializeEx(None, COINIT_MULTITHREADED);
        let mut events = match com.ok().and_then(|_| subscribe()) {
            Ok(events) => {
                ready.store(1, Ordering::Release);
                Some(events)
            }
            Err(e) => {
                error.store(e.code().0, Ordering::Relaxed);
                ready.store(-1, Ordering::Release);
                None
            }
        };
        // Close the race between the initial process snapshot and WMI subscription.
        self.queued(0);
        while !self.stop.load(Ordering::Acquire) {
            if let Some(ref stream) = events {
                while let Ok(pid) = rx.try_recv() {
                    self.queued(pid)
                }
                let mut item = [None];
                let mut n = 0;
                let hr = stream.Next(500, &mut item, &mut n);
                if hr.is_err() {
                    error.store(hr.0, Ordering::Relaxed);
                    ready.store(-1, Ordering::Release);
                    events = None;
                    continue;
                }
                if let Some((pid, name)) = item[0].as_ref().and_then(|obj| process_event(obj)) {
                    self.apply(pid, &name, true)
                }
            } else if let Ok(pid) = rx.recv() {
                self.queued(pid)
            } else {
                break;
            }
        }
        drop(events);
        if com.is_ok() {
            CoUninitialize()
        }
    }
}
unsafe extern "system" fn foreground(_: HWINEVENTHOOK, _: u32, h: HWND, _: i32, _: i32, _: u32, _: u32) {
    let mut pid = 0;
    GetWindowThreadProcessId(h, &mut pid);
    if pid <= 4 || pid == GetCurrentProcessId() {
        return;
    }
    STATE.with(|s| {
        if let Ok(c) = s.try_borrow() {
            if let Some(w) = &c.watch {
                let _ = w.tx.try_send(pid);
            }
        }
    })
}
impl Cpu {
    fn stop(&mut self) {
        if !self.hook.is_null() {
            unsafe {
                UnhookWinEvent(self.hook);
            }
            self.hook = null_mut()
        }
        self.watch.take();
    }
    fn refresh(&mut self, h: HWND) {
        self.stop();
        if !h.is_null() {
            unsafe {
                KillTimer(h, 18);
            }
        }
        let rules: Vec<_> = self.rules.iter().filter(|r| r.auto).cloned().collect();
        if self.all == 0 || rules.is_empty() {
            return;
        }
        let (tx, rx) = mpsc::sync_channel(32);
        let mut w = Watch { stop: Arc::default(), ready: Arc::new(AtomicI32::new(2)), error: Arc::default(), tx, handle: None };
        let mut worker = Worker { rules, all: self.all, stop: w.stop.clone(), attempts: HashMap::new(), prune_at: 512 };
        let ready = w.ready.clone();
        let err = w.error.clone();
        let Ok(t) = thread::Builder::new().name("Profile events".into()).spawn(move || unsafe { worker.run(ready, err, rx) }) else {
            self.status = "Cannot start automatic profiles.".into();
            return;
        };
        w.handle = Some(t);
        self.watch = Some(w);
        if !h.is_null() {
            self.hook = unsafe { SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, null_mut(), Some(foreground), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS) }
        }
    }
    pub fn event_status(&self) -> i32 {
        self.watch.as_ref().map_or(0, |w| w.ready.load(Ordering::Acquire))
    }
    pub fn fallback(&self) -> bool {
        !self.hook.is_null()
    }
}
pub(crate) fn initialize(h: HWND, file: &Path) {
    with(|s| {
        s.stop();
        s.load(file);
        s.refresh(h)
    })
}
pub(crate) fn poll() {
    with(|s| {
        if let Some(w) = &s.watch {
            let _ = w.tx.try_send(0);
        }
    })
}
pub(crate) fn shutdown() {
    with(|s| s.stop())
}
pub(crate) fn reset(h: HWND) {
    with(|s| {
        if s.update(vec![]) {
            s.pending_bookmark = None;
            s.selected = Rule::default();
            s.refresh(h)
        }
    })
}

fn disposable(exe: &Path, test: impl FnOnce(&std::process::Child) -> bool) -> bool {
    let Ok(mut child) = std::process::Command::new(exe).arg("/cpu-affinity-test-target").creation_flags(CREATE_NO_WINDOW).spawn() else {
        return false;
    };
    let ok = test(&child);
    let _ = child.kill();
    let _ = child.wait();
    ok
}
pub(crate) fn self_test() -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let Some(name) = exe.file_name().and_then(|v| v.to_str()) else {
        return false;
    };
    let path = exe.to_string_lossy();
    let dir = std::env::temp_dir().join(format!("WinUtilCpuAffinityTest-{}", std::process::id()));
    if fs::create_dir(&dir).is_err() {
        return false;
    }
    let file = dir.join("settings.ini");
    let mut s = Cpu::default();
    let mut skipped = false;
    let ok = (|| {
        s.load(&file);
        if s.all.count_ones() < 2 || !s.select(name, &path) {
            return false;
        }
        s.toggle(0);
        s.selected.cpu = 3;
        s.selected.gpu = 3;
        let expected = s.selected.clone();
        if !s.update(vec![expected.clone()]) || count(&s.file) != 1 {
            return false;
        }
        for recover in [false, true] {
            if recover && !move_profile(&s.file, &s.file.with_extension("ini.tmp"), true) {
                return false;
            }
            s.load(&file);
            if s.rules.len() != 1 || !s.select(name, &path) || s.selected != expected || !s.file.exists() {
                return false;
            }
        }
        // No auto-rule may affect another instance, even if a real copy is running.
        // Use a disposable executable under a unique temporary name.
        let target = dir.join("AffinityProbe.exe");
        if fs::copy(&exe, &target).is_err() {
            return false;
        }
        let mut rule = expected.clone();
        rule.name = "AffinityProbe.exe".into();
        rule.path = target.to_string_lossy().into();
        rule.gpu = -1;
        s.rules = vec![rule.clone()];
        s.refresh(null_mut());
        for _ in 0..50 {
            if s.event_status() != 2 {
                break;
            }
            thread::sleep(Duration::from_millis(100));
        }
        if s.event_status() != 1 {
            skipped = s.watch.as_ref().is_some_and(|w| w.error.load(Ordering::Relaxed) as u32 == 0x80041003) && std::env::var_os("GITHUB_ACTIONS").is_some();
            if !skipped {
                return false;
            }
        } else if !disposable(&target, |child| {
            (0..45).any(|_| {
                thread::sleep(Duration::from_millis(100));
                verified(child.as_raw_handle(), rule.mask as usize)
            })
        }) {
            return false;
        }
        s.stop();
        if !disposable(&target, |child| {
            apply_pid(child.id(), &rule, s.all, None, 0).is_ok()
                && verified(child.as_raw_handle(), rule.mask as usize)
                && unsafe { GetPriorityClass(child.as_raw_handle()) == ABOVE_NORMAL_PRIORITY_CLASS }
        }) {
            return false;
        }
        s.rules = vec![expected];
        let bookmark = "BookmarkTest.exe";
        let location = "C:\\Apps\\BookmarkTest.exe";
        if !s.remember(bookmark, location) || !s.remember(bookmark, location) {
            return false;
        }
        s.load(&file);
        s.rules.len() == 2 && s.select(bookmark, location) && !s.selected.auto && !s.selected.affinity
    })();
    if !ok || skipped {
        let msg = if skipped { "WMI event test skipped (CI service permission denied)." } else { "CPU affinity self test failed." };
        let diagnostic = format!("{} WMI status={} HRESULT={} Last status={}\r\n", msg, s.event_status(), s.watch.as_ref().map_or(0, |w| w.error.load(Ordering::Relaxed)), s.status);
        let _ = fs::write(std::env::temp_dir().join("WinUtilAffinityTestResult.txt"), diagnostic.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>());
    }
    s.stop();
    for f in ["AffinityProbe.exe", "cpu_affinity.ini", "cpu_affinity.ini.tmp"] {
        let _ = fs::remove_file(dir.join(f));
    }
    let _ = fs::remove_dir(&dir);
    ok
}
#[test]
fn profiles() {
    let mut c = Cpu { all: 15, cores: vec![3, 12], ..Default::default() };
    assert!(!c.select("svchost.exe", ""));
    assert!(c.select("Пример.exe", ""));
    c.toggle_smt();
    assert_eq!(c.selected.mask, 5);
    c.toggle(0);
    c.toggle(2);
    assert_eq!(c.selected.mask, 4);
    c.toggle_smt();
    assert_eq!(c.selected.mask, 12);
    let dir = std::env::temp_dir().join(format!("winutil-cpu-unit-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    c.file = dir.join("cpu_affinity.ini");
    c.persist(&[c.selected.clone()]).unwrap();
    assert_eq!(count(&c.file), 1);
    assert_eq!(value(&c.file, "Rule0", "Name"), "Пример.exe");
    // A delayed NVIDIA completion must not recreate a removed profile.
    c.rules.push(c.selected.clone());
    c.pending_bookmark = Some(c.selected.clone());
    assert!(c.remove(null_mut()));
    assert!(c.pending_bookmark.is_none());
    assert_eq!(count(&c.file), 0);
    fs::remove_file(c.file).unwrap();
    fs::remove_dir(dir).unwrap()
}
