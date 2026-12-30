//! User-initiated uploads and short-lived Windows notification actions.
use super::*;
use windows::{
    core::{h, IInspectable, Interface, Result as WinResult},
    Data::{Json::JsonObject, Xml::Dom::XmlDocument},
    Foundation::{DateTime, IReference, PropertyValue, TypedEventHandler},
    UI::Notifications::*,
};
use windows_sys::Win32::{
    Networking::WinHttp::*,
    System::{
        Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED},
        SystemInformation::GetTickCount64,
    },
};
struct Internet(*mut c_void);
impl Internet {
    fn new(h: *mut c_void, error: &str) -> Result<Self, String> {
        if h.is_null() {
            Err(error.to_owned())
        } else {
            Ok(Self(h))
        }
    }
}
impl Drop for Internet {
    fn drop(&mut self) {
        unsafe {
            WinHttpCloseHandle(self.0);
        }
    }
}
fn parse_link(data: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(data).ok()?;
    let json = JsonObject::Parse(&text.into()).ok()?;
    let url = json.GetNamedObject(h!("data")).ok()?.GetNamedString(h!("link")).ok()?.to_string_lossy();
    (url.starts_with("https://") && !url.contains(['\r', '\n', '\0'])).then_some(url)
}
unsafe fn upload(bytes: &[u8], jpeg: bool, id: &str) -> Result<String, String> {
    if bytes.is_empty() {
        return Err("Cannot encode image".into());
    }
    if bytes.len() > 10 * 1024 * 1024 {
        return Err("Imgur image exceeds 10 MB. Try JPG or a smaller selection.".into());
    }
    if id.is_empty() || !id.bytes().all(|v| v.is_ascii_alphanumeric()) {
        return Err("Check your Imgur Client-ID in Screenshot settings.".into());
    }
    let session = Internet::new(WinHttpOpen(w!("WinUtil Screenshot/1.0"), WINHTTP_ACCESS_TYPE_DEFAULT_PROXY, null(), null(), 0), "WinHTTP initialization failed")?;
    let conn = Internet::new(WinHttpConnect(session.0, w!("api.imgur.com"), 443, 0), "Cannot connect to Imgur")?;
    let req = Internet::new(WinHttpOpenRequest(conn.0, w!("POST"), w!("/3/image"), null(), null(), null(), WINHTTP_FLAG_SECURE), "Cannot create upload request")?;
    WinHttpSetTimeouts(req.0, 5000, 5000, 15000, 20000);
    let redirects = WINHTTP_OPTION_REDIRECT_POLICY_NEVER;
    WinHttpSetOption(req.0, WINHTTP_OPTION_REDIRECT_POLICY, (&redirects as *const u32).cast(), 4);
    let boundary = "----WinUtilScreenshotBoundary4b12c";
    let (extension, mime) = if jpeg { ("jpg", "jpeg") } else { ("png", "png") };
    let begin = format!("--{boundary}\r\nContent-Disposition: form-data; name=\"image\"; filename=\"capture.{extension}\"\r\nContent-Type: image/{mime}\r\n\r\n");
    let end = format!("\r\n--{boundary}--\r\n");
    let headers = wide(&format!("Authorization: Client-ID {id}\r\nContent-Type: multipart/form-data; boundary={boundary}\r\n"));
    let total = (begin.len() + bytes.len() + end.len()) as u32;
    if WinHttpSendRequest(req.0, headers.as_ptr(), u32::MAX, null(), 0, total, 0) == 0 {
        return Err("Imgur connection failed".into());
    }
    for mut piece in [begin.as_bytes(), bytes, end.as_bytes()] {
        while !piece.is_empty() {
            let mut n = 0;
            if WinHttpWriteData(req.0, piece.as_ptr().cast(), piece.len() as _, &mut n) == 0 || n == 0 {
                return Err("Imgur connection failed".into());
            }
            piece = &piece[n as usize..]
        }
    }
    if WinHttpReceiveResponse(req.0, null_mut()) == 0 {
        return Err("Imgur connection failed".into());
    }
    let mut status = 0u32;
    let mut len = 4;
    WinHttpQueryHeaders(req.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, null(), (&mut status as *mut u32).cast(), &mut len, null_mut());
    if status == 200 {
        let mut response = Vec::new();
        let mut buf = [0u8; 8192];
        while response.len() < 1024 * 1024 {
            let mut n = 0;
            if WinHttpReadData(req.0, buf.as_mut_ptr().cast(), buf.len() as _, &mut n) == 0 {
                break;
            }
            if n == 0 {
                if let Some(link) = parse_link(&response) {
                    return Ok(link);
                }
                break;
            }
            response.extend_from_slice(&buf[..n as usize])
        }
    }
    Err(match status {
        429 => "Imgur rate limit exceeded. Try another Client-ID in Screenshot settings.".into(),
        401 | 403 => "Imgur rejected the Client-ID. Choose another in Screenshot settings.".into(),
        _ => format!("Imgur upload failed (HTTP {status})"),
    })
}
// Avoid trusting pointers carried in custom window messages. The worker
// transfers only a result and never touches window state or the clipboard.
pub(super) fn start(s: &mut State, data: Vec<u8>, convert: bool) {
    let id = s.cfg.active_client().to_string();
    if id.is_empty() {
        notice(s.hwnd, "Screenshot", "Add your Imgur Client-ID in Screenshot settings.", NIIF_WARNING);
        return;
    }
    let owner = s.hwnd as usize;
    let jpeg = s.cfg.jpeg;
    let send = s.uploads.0.clone();
    let job = std::thread::Builder::new().name("Imgur".into()).spawn(move || unsafe {
        let com = CoInitializeEx(null(), COINIT_MULTITHREADED as u32);
        let bytes = if convert && jpeg { image::jpeg_from_png(&data).unwrap_or_default() } else { data };
        let result = upload(&bytes, jpeg, &id);
        if com >= 0 {
            CoUninitialize()
        }
        if send.send(result).is_ok() {
            PostMessageW(owner as HWND, UPLOAD_RESULT, 0, 0);
        }
    });
    if job.is_ok() {
        notice(s.hwnd, "Screenshot", "Uploading to Imgur…", NIIF_INFO)
    } else {
        notice(s.hwnd, "Screenshot", "Could not start upload", NIIF_ERROR)
    }
}
fn notifier() -> WinResult<ToastNotifier> {
    ToastNotificationManager::CreateToastNotifierWithId(&APP_ID.into())
}
fn make(owner: usize, serial: usize, silent: bool, expiry: &IReference<DateTime>) -> WinResult<ToastNotification> {
    let xml = XmlDocument::new()?;
    xml.LoadXml(h!(r#"<toast duration="short"><visual><binding template="ToastGeneric"><text>Screenshot copied</text><text>Copied to clipboard</text></binding></visual><actions><action content="Upload to Imgur" arguments="imgur" activationType="foreground"/></actions></toast>"#))?;
    let toast = ToastNotification::CreateToastNotification(&xml)?;
    toast.SetTag(h!("WinUtilCopy"))?;
    toast.SetExpirationTime(expiry)?;
    if silent {
        toast.SetSuppressPopup(true)?;
    }
    let post = move |action| unsafe {
        PostMessageW(owner as HWND, COPY_ACTION, serial, action);
    };
    toast.Activated(&TypedEventHandler::<ToastNotification, IInspectable>::new(move |_, args| {
        if let Some(args) = args.as_ref() {
            if args.cast::<ToastActivatedEventArgs>().and_then(|v| v.Arguments()).is_ok_and(|arg| arg == "imgur") {
                post(0)
            }
        }
        Ok(())
    }))?;
    if !silent {
        toast.Dismissed(&TypedEventHandler::<ToastNotification, ToastDismissedEventArgs>::new(move |_, args| {
            if args.as_ref().is_some_and(|a| a.Reason() == Ok(ToastDismissalReason::UserCanceled)) {
                post(2)
            }
            Ok(())
        }))?;
        toast.Failed(&TypedEventHandler::<ToastNotification, ToastFailedEventArgs>::new(move |_, _| {
            post(1);
            Ok(())
        }))?;
    }
    Ok(toast)
}
#[derive(Default)]
pub(super) struct CopyToast {
    toast: Option<ToastNotification>,
    serial: usize,
    data: Vec<u8>,
    expires: u64,
    banner: u64,
}
impl CopyToast {
    pub unsafe fn clear(&mut self, h: HWND) {
        self.serial = self.serial.wrapping_add(1);
        self.data = vec![];
        self.banner = 0;
        if !h.is_null() {
            KillTimer(h, COPY_EXPIRY);
            KillTimer(h, COPY_BANNER);
        }
        if let Some(toast) = self.toast.take() {
            let _ = notifier().and_then(|n| n.Hide(&toast));
        }
    }
    pub unsafe fn show(&mut self, h: HWND, png: Vec<u8>) {
        self.clear(h);
        let result = (|| -> WinResult<()> {
            if png.is_empty() {
                return Err(windows::core::Error::empty());
            }
            let notifier = notifier()?;
            if notifier.Setting()? != NotificationSetting::Enabled {
                return Err(windows::core::Error::empty());
            }
            let now = GetTickCount64();
            self.expires = now + 120000;
            self.banner = now + 3000;
            let expiry = PropertyValue::CreateDateTime(DateTime {
                UniversalTime: (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos() / 100) as i64 + 116444736000000000 + 1200000000,
            })?
            .cast::<IReference<DateTime>>()?;
            let toast = make(h as _, self.serial, false, &expiry)?;
            if SetTimer(h, COPY_BANNER, 3000, None) == 0 || SetTimer(h, COPY_EXPIRY, 120000, None) == 0 {
                return Err(windows::core::Error::empty());
            }
            notifier.Show(&toast)?;
            self.toast = Some(toast);
            self.data = png;
            Ok(())
        })();
        if result.is_err() {
            self.clear(h);
            notice(h, "Screenshot", "Copied to clipboard", NIIF_INFO)
        }
    }
    pub unsafe fn timer(&mut self, h: HWND, timer: usize) {
        KillTimer(h, timer);
        let Some(t) = self.toast.as_ref() else { return };
        let now = GetTickCount64();
        if now >= self.expires {
            self.clear(h);
            return;
        }
        let limit = if timer == COPY_EXPIRY { self.expires } else { self.banner };
        if now < limit {
            SetTimer(h, timer, (limit - now) as u32, None);
            return;
        }
        if self.banner == 0 {
            return;
        }
        self.banner = 0;
        let replaced = (|| -> WinResult<_> {
            let n = notifier()?;
            let expiry = t.ExpirationTime()?;
            n.Hide(t)?;
            let next = make(h as _, self.serial, true, &expiry)?;
            n.Show(&next)?;
            Ok(next)
        })();
        match replaced {
            Ok(next) => self.toast = Some(next),
            Err(_) => self.clear(h),
        }
    }
    pub unsafe fn action(s: &mut State, serial: usize, action: isize) {
        if s.copy.toast.is_none() || serial != s.copy.serial {
            return;
        }
        if action == 2 {
            s.copy.banner = 0;
            KillTimer(s.hwnd, COPY_BANNER);
            return;
        }
        let png = std::mem::take(&mut s.copy.data);
        s.copy.clear(s.hwnd);
        if action == 1 {
            notice(s.hwnd, "Screenshot", "Copied to clipboard", NIIF_INFO)
        } else if action == 0 && !png.is_empty() {
            start(s, png, true)
        }
    }
}
