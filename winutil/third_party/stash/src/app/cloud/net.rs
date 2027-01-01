//! OAuth and Drive. Only run on a worker thread. Never pass tokens to the browser.
use super::*;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{io::{Read, Write}, net::TcpListener, ptr::{null, null_mut}, ffi::c_void};
use windows_sys::Win32::Networking::WinHttp::*;

const DESKTOP: &str = "247553837421-tc6elsfr67mr8d23eo93ka1tdhh6ub56.apps.googleusercontent.com";
const OFFLINE: &str = "Drive unavailable. Retrying while unlocked.";
const AUTH: &str = "Google sign-in required.";
const MAX: usize = 32 << 20;
const API: &str = "www.googleapis.com";
const BAD: &str = "Incomplete Drive response. No upload.";
const CONFLICT: &str = "Conflicting Drive vaults. No upload.";

struct Handle(*mut c_void);
impl Handle {
    fn new(raw: *mut c_void) -> Result<Self, String> {
        if raw.is_null() { Err(OFFLINE.into()) } else { Ok(Self(raw)) }
    }
}
impl Drop for Handle {
    fn drop(&mut self) { unsafe { WinHttpCloseHandle(self.0) }; }
}
fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain([0]).collect() }
fn http(host: &str, method: &str, path: &str, token: &str, content: &str, bytes: &[u8]) -> Result<Vec<u8>, String> {
    let ok = |v: i32| if v == 0 { Err(OFFLINE) } else { Ok(()) };
    let mut headers = format!("Content-Type: {content}\r\n");
    if !token.is_empty() {
        if token.contains(['\n','\r']) { return Err(AUTH.into()); }
        headers.push_str(&format!("Authorization: Bearer {token}\r\n"));
    }
    unsafe {
        let session = Handle::new(WinHttpOpen(wide("Smooth Stash").as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, null(), null(), 0))?;
        ok(WinHttpSetTimeouts(session.0, 10000, 12000, 20000, 30000))?;
        let site = Handle::new(WinHttpConnect(session.0, wide(host).as_ptr(), 443, 0))?;
        let req = Handle::new(WinHttpOpenRequest(site.0, wide(method).as_ptr(), wide(path).as_ptr(), null(), null(), null(), WINHTTP_FLAG_SECURE))?;
        let disable = WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_AUTHENTICATION | WINHTTP_DISABLE_REDIRECTS;
        ok(WinHttpSetOption(req.0, WINHTTP_OPTION_DISABLE_FEATURE, (&raw const disable).cast(), 4))?;
        let n = bytes.len() as u32;
        let payload: *mut c_void = if n == 0 { null_mut() } else { bytes.as_ptr().cast_mut().cast() };
        ok(WinHttpSendRequest(req.0, wide(&headers).as_ptr(), u32::MAX, payload, n, n, 0))?;
        ok(WinHttpReceiveResponse(req.0, null_mut()))?;
        let (mut code, mut size) = (0u32, 4);
        ok(WinHttpQueryHeaders(req.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, null(), (&raw mut code).cast(), &mut size, null_mut()))?;
        match code {
            200..=299 => (),
            400 | 401 => return Err(AUTH.into()),
            403 | 507 => return Err("Check Drive permissions and free space.".into()),
            _ => return Err(OFFLINE.into()),
        }
        let mut out = Vec::new();
        let mut buf = vec![0u8; 32768];
        loop {
            let mut n = 0;
            ok(WinHttpReadData(req.0, buf.as_mut_ptr().cast(), buf.len() as u32, &mut n))?;
            if n == 0 { return Ok(out); }
            if out.len() + n as usize > MAX { return Err(BAD.into()); }
            out.extend_from_slice(&buf[..n as usize]);
        }
    }
}

fn random() -> Result<String, String> {
    let mut a = [0; 32];
    getrandom::fill(&mut a).map_err(|e| e.to_string())?;
    Ok(B64.encode(a))
}
fn encode(v: &str) -> String {
    v.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}
fn json(bytes: &[u8]) -> Result<Value, String> { serde_json::from_slice(bytes).map_err(|_| BAD.into()) }
fn member<'a>(v: &'a Value, k: &str) -> Result<&'a str, String> { v[k].as_str().filter(|s| !s.is_empty()).ok_or_else(|| BAD.into()) }

fn login(client: &str) -> Result<String, String> {
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|_| OFFLINE)?;
    listener.set_nonblocking(true).map_err(|_| OFFLINE)?;
    let address = listener.local_addr().map_err(|_| OFFLINE)?;
    let redirect = encode(&format!("http://{address}/"));
    let verifier = random()?;
    let challenge = B64.encode(Sha256::digest(verifier.as_bytes()));
    let state = random()?;
    platform::open_page(&format!("https://accounts.google.com/o/oauth2/v2/auth?client_id={}&redirect_uri={redirect}&response_type=code&scope=https%3A%2F%2Fwww.googleapis.com%2Fauth%2Fdrive.appdata&state={state}&code_challenge={challenge}&code_challenge_method=S256&access_type=offline&prompt=consent%20select_account", encode(client)))?;
    let start = Instant::now();
    while start.elapsed().as_secs() < 180 {
        let Ok((mut socket, _)) = listener.accept() else { std::thread::sleep(Duration::from_millis(100)); continue };
        socket.set_read_timeout(Some(Duration::from_secs(3))).map_err(|_| OFFLINE)?;
        let mut raw = Vec::new();
        let mut reader = std::io::BufReader::new((&mut socket).take(8192));
        if std::io::BufRead::read_until(&mut reader, b'\n', &mut raw).is_err() { continue; }
        let Ok(line) = std::str::from_utf8(&raw) else { continue };
        let Some(query) = line.strip_prefix("GET /?").and_then(|s| s.split_once(' ')).map(|p| p.0) else { continue };
        let fields: std::collections::HashMap<_,_> = query.split('&').filter_map(|s| s.split_once('=')).collect();
        if fields.get("state").copied() != Some(state.as_str()) { continue; }
        let _ = socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nCache-Control: no-store\r\nConnection: close\r\n\r\nReturn to Smooth Stash.");
        let code = fields.get("code").ok_or(AUTH)?;
        return Ok(format!("grant_type=authorization_code&code={code}&redirect_uri={redirect}&code_verifier={verifier}"));
    }
    Err(AUTH.into())
}

pub struct Snapshot {
    pub link: Link,
    pub token: Zeroizing<String>,
    pub id: Option<String>,
    pub files: Vec<Vec<u8>>,
}

fn token_body(link: &Link, grant: &str) -> String {
    let mut body = format!("client_id={}&{grant}", encode(&link.client));
    if !link.secret.is_empty() {
        body.push_str("&client_secret=");
        body.push_str(&encode(&link.secret));
    }
    body
}

#[test]
fn smooth_google_token_forms() {
    let mut link = Link { client: DESKTOP.into(), ..Link::default() };
    let grant = "grant_type=authorization_code&code=fake&code_verifier=test";
    let body = token_body(&link, grant);
    assert_eq!(body, format!("client_id={DESKTOP}&{grant}"));
    link.secret = "a+b".into();
    assert!(token_body(&link, "grant_type=refresh_token").ends_with("&client_secret=a%2Bb"));
}

pub fn fetch(folder: PathBuf, old: Option<Link>, interactive: bool, choose: bool) -> Result<Snapshot, String> {
    let mut link = if let Some(link) = old { link } else {
        let mut file = folder.join("google-desktop.json");
        if choose {
            file = rfd::FileDialog::new()
                .set_title("Select the SpeaR Stash Desktop OAuth JSON from Google Cloud")
                .add_filter("Google Desktop client", &["json"])
                .pick_file().ok_or("Desktop configuration cancelled.")?;
        }
        if !choose && !file.is_file() {
            Link { client: DESKTOP.into(), ..Link::default() }
        } else {
            if std::fs::metadata(&file).map_err(|_| "Cannot read client JSON.")?.len() > 65536 {
                return Err("Select a Google Desktop client JSON.".into());
            }
            let raw = Zeroizing::new(std::fs::read(&file).map_err(|_| "Cannot read client JSON.")?);
            let config = json(&raw).map_err(|_| "Invalid Google client JSON.")?;
            let installed = &config["installed"];
            if installed["client_id"].as_str() != Some(DESKTOP) {
                return Err("Select the Smooth Desktop client from SpeaR (spear-c418c).".into());
            }
            Link { client: DESKTOP.into(), secret: member(installed, "client_secret").map_err(|_| "Missing Desktop client secret.")?.into(), ..Link::default() }
        }
    };
    if link.client != DESKTOP { return Err("Disconnect and select the SpeaR Stash Desktop client.".into()); }
    let grant = if interactive { login(&link.client)? } else { format!("grant_type=refresh_token&refresh_token={}", encode(&link.refresh)) };
    let body = Zeroizing::new(token_body(&link, &grant));
    let response = http("oauth2.googleapis.com", "POST", "/token", "", "application/x-www-form-urlencoded", body.as_bytes())
        .map_err(|why| if why == AUTH && link.secret.is_empty() {
            "Google rejected the token request. Retry or use Desktop JSON if the client requires it.".to_string()
        } else { why })?;
    let auth = json(&response)?;
    let token = Zeroizing::new(member(&auth, "access_token")?.to_owned());
    if let Some(refresh) = auth["refresh_token"].as_str() { link.refresh = refresh.to_owned(); }
    if link.refresh.is_empty() { return Err(AUTH.into()); }
    let get = |path: &str| http(API, "GET", path, &token, "application/json", &[]);
    let who = json(&get("/drive/v3/about?fields=user(emailAddress,permissionId)")?)?;
    let account = member(&who["user"], "permissionId")?;
    if !link.account.is_empty() && account != link.account { return Err("Select the linked Google account.".into()); }
    link.account = account.into();
    link.email = member(&who["user"], "emailAddress")?.into();
    let listing = json(&get("/drive/v3/files?spaces=appDataFolder&q=trashed%3Dfalse%20and%20name%20contains%20%27stash-v1.%27&pageSize=100&fields=nextPageToken,incompleteSearch,files(id,name)")?)?;
    if listing.get("nextPageToken").is_some() || listing["incompleteSearch"].as_bool() == Some(true) { return Err(BAD.into()); }
    let mut names = std::collections::HashSet::new();
    let (mut files, mut mine, mut id, mut total) = (Vec::new(), None, None, 0usize);
    for f in listing["files"].as_array().ok_or(BAD)? {
        let name = member(f,"name")?;
        let file = member(f,"id")?;
        let parts: Vec<_> = name.split('.').collect();
        if parts.len() != 3 || parts[0] != "stash-v1" || B64.decode(parts[1]).map_or(true, |s| s.len() != 32)
            || parts[2].len()!=32 || !parts[2].bytes().all(|b| b.is_ascii_hexdigit()) || !names.insert(name)
            || !file.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b)) { return Err(CONFLICT.into()); }
        if !link.salt.is_empty() && link.salt != parts[1] { return Err(CONFLICT.into()); }
        link.salt = parts[1].into();
        let data = get(&format!("/drive/v3/files/{file}?alt=media"))?;
        total += data.len();
        if data.is_empty() || total > MAX { return Err(BAD.into()); }
        if name == link.name { mine = Some(data); id = Some(file.to_owned()); } else { files.push(data); }
    }
    if let Some(data) = mine { files.push(data); } else if link.last > 0 { return Err("Linked file missing. No upload.".into()); }
    if link.salt.is_empty() { link.salt = random()?; }
    if link.name.is_empty() {
        let device: String = Sha256::digest(random()?.as_bytes())[..16].iter().map(|b| format!("{b:02x}")).collect();
        link.name = format!("stash-v1.{}.{device}", link.salt);
    }
    Ok(Snapshot { link, token, id, files })
}

pub fn upload(snapshot: Snapshot, bytes: Vec<u8>) -> Result<(), String> {
    if let Some(id) = snapshot.id {
        http(API, "PATCH", &format!("/upload/drive/v3/files/{id}?uploadType=media"), &snapshot.token, "application/octet-stream", &bytes)?;
    } else {
        let boundary = random()?;
        let meta = serde_json::json!({"name":snapshot.link.name,"parents":["appDataFolder"]});
        let mut data = format!("--{boundary}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n{meta}\r\n--{boundary}\r\nContent-Type: application/octet-stream\r\n\r\n").into_bytes();
        data.extend(bytes);
        data.extend(format!("\r\n--{boundary}--\r\n").as_bytes());
        http(API, "POST", "/upload/drive/v3/files?uploadType=multipart", &snapshot.token, &format!("multipart/related; boundary={boundary}"), &data)?;
    }
    Ok(())
}
