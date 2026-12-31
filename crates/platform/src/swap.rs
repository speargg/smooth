//! Local Steam account selection. VDF reader and account selection adapted from
//! matisseduffield/swap (MIT). See winutil/THIRD_PARTY_NOTICES.md.
mod vdf;
use crate::util::{reg_delete, reg_set_text, reg_text, reg_u32};
use std::{
    fs,
    path::PathBuf,
    process::Command,
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::Duration,
};
use windows::Win32::System::Registry::HKEY_CURRENT_USER as HKCU;
const BASE: u64 = 76_561_197_960_265_728;

pub fn short(id: u64) -> Option<u32> {
    u32::try_from(id.checked_sub(BASE)?).ok().filter(|id| *id != 0)
}

/// A user Steam has seen on this PC.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct User {
    pub id: u64,
    pub login: String,
    pub persona: String,
    /// Whether Steam can sign it in without the password.
    pub remembered: bool,
    /// When it last signed in, in seconds.
    pub time: u64,
}

pub fn users(text: &str) -> Vec<User> {
    let pairs = vdf::read(text).unwrap_or_default();
    vdf::block(&pairs, &["users"])
        .iter()
        .filter_map(|pair| {
            let id = pair.name.parse().ok().filter(|id| short(*id).is_some())?;
            let vdf::Item::Block(inside, _) = &pair.item else { return None };
            let value = |name: &str| vdf::value(text, inside, &[name]).unwrap_or_default();
            let login = value("AccountName");
            (!login.is_empty()).then(|| User { id, login, persona: value("PersonaName"), remembered: value("RememberPassword") == "1", time: value("Timestamp").parse().unwrap_or(0) })
        })
        .collect()
}

pub fn choose(text: &str, who: Option<u64>) -> Option<String> {
    let ids: Vec<String> = vdf::block(&vdf::read(text)?, &["users"]).iter().map(|pair| pair.name.clone()).collect();
    let mut text = text.to_owned();
    for id in ids {
        let on = if who.is_some_and(|who| id == who.to_string()) { "1" } else { "0" };
        for name in ["MostRecent", "AllowAutoLogin"] {
            text = vdf::set(&text, &["users", &id, name], on)?;
        }
    }
    Some(text)
}

const KEY: &str = r"Software\Valve\Steam";
const ACTIVE: &str = r"Software\Valve\Steam\ActiveProcess";
static BUSY: AtomicBool = AtomicBool::new(false);
fn root() -> Option<PathBuf> {
    reg_text(HKCU, KEY, "SteamPath").map(PathBuf::from).filter(|p| p.is_absolute() && p.join("steam.exe").is_file())
}
#[derive(Default)]
pub struct Accounts {
    pub list: Vec<User>,
    pub active: Option<u64>,
    pub folder: PathBuf,
}
impl Accounts {
    pub fn ordered(&self, saved: &[u64]) -> Vec<u64> {
        let mut ids = self.list.iter().map(|u| u.id).collect::<Vec<_>>();
        ids.sort_by_key(|id| saved.iter().position(|v| v == id).unwrap_or(usize::MAX));
        ids
    }
    pub fn avatar(&self, id: u64) -> String {
        self.folder.join("config").join("avatarcache").join(format!("{id}.png")).to_string_lossy().into_owned()
    }
}
pub fn accounts() -> Accounts {
    let Some(folder) = root() else { return Accounts::default() };
    let mut list = fs::read_to_string(folder.join("config/loginusers.vdf")).map(|s| users(&s)).unwrap_or_default();
    let active = reg_u32(HKCU, ACTIVE, "ActiveUser").filter(|&v| v != 0 && running() == Some(true)).map(|v| BASE + v as u64);
    list.sort_by_key(|u| (Some(u.id) != active, std::cmp::Reverse(u.time)));
    Accounts { list, active, folder }
}
fn avatar_url(xml: &str) -> Option<&str> {
    let value = xml.split_once("<avatarFull>")?.1.split_once("</avatarFull>")?.0.trim();
    let url = value.strip_prefix("<![CDATA[").and_then(|v| v.strip_suffix("]]>")).unwrap_or(value);
    let (host, path) = url.strip_prefix("https://")?.split_once('/')?;
    if !matches!(host, "avatars.steamstatic.com" | "avatars.cloudflare.steamstatic.com" | "avatars.akamai.steamstatic.com" | "avatars.fastly.steamstatic.com") {
        return None;
    }
    let hash = path.strip_suffix("_full.jpg")?;
    (hash.len() == 40 && hash.bytes().all(|v| v.is_ascii_hexdigit())).then_some(url)
}
/// Fetch only the public avatar, without requesting any client session data.
pub fn missing_avatar(id: u64) -> Option<crate::image::Pixels> {
    short(id)?;
    let dir = crate::util::data_dir().join("SteamAvatars");
    let file = dir.join(format!("{id}.jpg"));
    if let Ok(p) = crate::image::load(file.to_str()?, 128) {
        return Some(p);
    }
    static ATTEMPTS: std::sync::Mutex<Vec<(u64, std::time::Instant)>> = std::sync::Mutex::new(Vec::new());
    {
        let mut recent = ATTEMPTS.lock().ok()?;
        recent.retain(|(_, t)| t.elapsed() < Duration::from_secs(900));
        if recent.iter().any(|(n, _)| *n == id) {
            return None;
        }
        recent.push((id, std::time::Instant::now()));
    }
    let xml = crate::web::get_up_to(&format!("https://steamcommunity.com/profiles/{id}?xml=1"), 512 * 1024).ok()?;
    let bytes = crate::web::fetch(avatar_url(&xml)?, 1024 * 1024, |_| {}).ok()?;
    let image = crate::image::decode(&bytes, 128).ok()?;
    if fs::create_dir_all(dir).is_ok() {
        let _ = fs::write(file, bytes);
    }
    Some(image)
}
#[test]
fn steam_avatar_source() {
    let url = "https://avatars.steamstatic.com/0123456789abcdef0123456789abcdef01234567_full.jpg";
    let xml = format!("<avatarFull><![CDATA[{url}]]></avatarFull>");
    assert_eq!(avatar_url(&xml), Some(url));
    assert_eq!(avatar_url(&xml.replace("steamstatic.com", "example.org")), None);
    assert_eq!(avatar_url(&xml.replace("01234", "../")), None);
}
fn guard_game(app: Option<u32>) -> Result<(), &'static str> {
    if app.unwrap_or_default() != 0 {
        Err("Close the game before switching accounts")
    } else {
        Ok(())
    }
}
#[test]
fn blocks_running_game() {
    assert!(guard_game(Some(1)).is_err());
    assert!(guard_game(Some(0)).is_ok());
    assert!(guard_game(None).is_ok());
}
fn running() -> Option<bool> {
    use windows::Win32::{Foundation::CloseHandle, System::Diagnostics::ToolHelp::*};
    unsafe {
        let s = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(s, &mut e).is_ok();
        let mut found = more.then_some(false);
        while more {
            if crate::util::text(&e.szExeFile).eq_ignore_ascii_case("steam.exe") {
                found = Some(true);
                break;
            }
            more = Process32NextW(s, &mut e).is_ok();
        }
        let _ = CloseHandle(s);
        found
    }
}
pub fn switch(id: u64) -> Result<(), &'static str> {
    if BUSY.swap(true, Ordering::AcqRel) {
        return Err("Steam is already switching accounts");
    }
    let result = change(id);
    BUSY.store(false, Ordering::Release);
    result
}
fn change(id: u64) -> Result<(), &'static str> {
    let error = "Could not switch Steam accounts";
    let dir = root().ok_or(error)?;
    let file = dir.join("config/loginusers.vdf");
    let read = || fs::read_to_string(&file).map_err(|_| error);
    let target = |s: &str| users(s).into_iter().find(|u| u.id == id && u.remembered).ok_or("Sign in and remember this account in Steam first");
    target(&read()?)?;
    let launch = || {
        let mut cmd = Command::new(dir.join("steam.exe"));
        cmd.current_dir(&dir);
        cmd
    };
    if running().ok_or(error)? {
        guard_game(reg_u32(HKCU, KEY, "RunningAppID"))?;
        let mut child = launch().arg("-shutdown").spawn().map_err(|_| error)?;
        for _ in 0..120 {
            thread::sleep(Duration::from_millis(250));
            if child.try_wait().ok().flatten().is_some() && running() == Some(false) {
                break;
            }
        }
        if running() != Some(false) {
            return Err("Steam is still running");
        }
    }
    let old = read()?;
    let user = target(&old)?;
    let next = choose(&old, Some(id)).ok_or(error)?;
    if users(&next) != users(&old) || running() != Some(false) || read()? != old {
        return Err(error);
    }
    let previous = reg_text(HKCU, KEY, "AutoLoginUser");
    let write = |s: &str| smooth_core::store::write_atomic(&file, s.as_bytes()).map_err(|_| error);
    write(&next)?;
    if reg_set_text(HKCU, KEY, "AutoLoginUser", &user.login).is_err() || launch().spawn().is_err() {
        if let Some(v) = previous {
            let _ = reg_set_text(HKCU, KEY, "AutoLoginUser", &v);
        } else {
            reg_delete(HKCU, KEY, "AutoLoginUser")
        }
        if read()? == next {
            write(&old)?
        }
        return Err(error);
    }
    Ok(())
}
#[test]
fn selects_only_the_requested_account() {
    let text = r#""users"
{
 "76561197960265729"
 {
 "AccountName" "first"
 "RememberPassword" "1"
 "MostRecent" "1"
 }
 "76561197960265730"
 {
 "AccountName" "second"
 "RememberPassword" "1"
 "Other" "keep"
 }
}"#;
    let next = choose(text, Some(BASE + 2)).unwrap();
    assert_eq!(users(&next), users(text));
    let pairs = vdf::read(&next).unwrap();
    for (i, u) in users(&next).iter().enumerate() {
        for k in ["MostRecent", "AllowAutoLogin"] {
            assert_eq!(vdf::value(&next, &pairs, &["users", &u.id.to_string(), k]), Some(i.to_string()));
        }
    }
    assert!(next.contains("\"Other\" \"keep\""));
}

#[test]
fn remembered_order_survives_discovery_changes() {
    let a = Accounts { list: [3, 2, 1].map(|id| User { id, ..Default::default() }).to_vec(), ..Default::default() };
    assert_eq!(a.ordered(&[1, 4, 2]), [1, 2, 3]);
}
