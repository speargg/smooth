//! Read a single app's Jump List on a COM worker. Keep only data, never COM objects, in the UI.
use crate::util::{take, text};
use windows::core::*;
use windows::Win32::Storage::EnhancedStorage::PKEY_Title;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::{Common::IObjectArray, PropertiesSystem::IPropertyStore, *};

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub title: String,
    pub target: String,
    pub args: String,
}

#[derive(Default)]
pub struct List {
    pub recent: Vec<Entry>,
    pub tasks: Vec<Entry>,
}

// The public IApplicationDocumentLists only supplies documents. Explorer exposes app-defined
// categories and tasks on this Windows 10/11 interface. Query only this exact IID and tolerate
// its absence. Unused slots are never called.
#[interface("507101cd-f6ad-46c8-8e20-eeb9e6bac47f")]
unsafe trait IDestinationList: IUnknown {
    fn min_items(&self) -> HRESULT;
    fn set_app(&self, id: PCWSTR) -> HRESULT;
    fn slots(&self) -> HRESULT;
    fn count(&self, n: *mut u32) -> HRESULT;
    fn category(&self, index: u32, flags: i32, info: *mut Category) -> HRESULT;
    fn delete_category(&self) -> HRESULT;
    fn entries(&self, index: u32, iid: *const GUID, result: *mut *mut std::ffi::c_void) -> HRESULT;
}

#[repr(C)]
#[derive(Default)]
struct Category {
    kind: i32,
    // CoTaskMem string for custom categories, integer subtype for known categories.
    name_or_type: usize,
    count: u32,
    reserved: [u32; 16],
}

fn entry(item: IUnknown) -> Result<Entry> {
    unsafe {
        if let Ok(link) = item.cast::<IShellLinkW>() {
            let props: IPropertyStore = link.cast()?;
            let title = props.GetValue(&PKEY_Title)?.to_string();
            let mut buf = vec![0; 32768];
            link.GetPath(&mut buf, std::ptr::null_mut(), 0)?;
            let target = text(&buf);
            buf.fill(0);
            link.GetArguments(&mut buf)?;
            Ok(Entry { title, target, args: text(&buf) })
        } else {
            let file: IShellItem = item.cast()?;
            Ok(Entry { title: take(file.GetDisplayName(SIGDN_NORMALDISPLAY)?), target: take(file.GetDisplayName(SIGDN_FILESYSPATH)?), args: String::new() })
        }
    }
}

fn append(items: IObjectArray, out: &mut Vec<Entry>) {
    unsafe {
        for i in 0..items.GetCount().unwrap_or(0).min(32) {
            let Ok(e) = items.GetAt(i).and_then(entry) else { continue };
            if !e.title.trim().is_empty() && !e.target.is_empty() && !out.contains(&e) {
                out.push(e);
            }
        }
    }
}

fn custom(id: &HSTRING, list: &mut List) -> Result<()> {
    unsafe {
        let custom: IDestinationList = CoCreateInstance(&DestinationList, None, CLSCTX_INPROC_SERVER)?;
        custom.set_app(PCWSTR(id.as_ptr())).ok()?;
        let mut count = 0;
        custom.count(&mut count).ok()?;
        for i in 0..count.min(16) {
            let mut category = Category::default();
            if custom.category(i, 1, &mut category).is_err() {
                continue;
            }
            let out = match category.kind {
                0 => {
                    CoTaskMemFree(Some(category.name_or_type as _));
                    &mut list.recent
                }
                2 => &mut list.tasks,
                _ => continue,
            };
            let mut raw = std::ptr::null_mut();
            if custom.entries(i, &IObjectArray::IID, &mut raw).is_ok() && !raw.is_null() {
                append(IObjectArray::from_raw(raw), out);
            }
        }
        Ok(())
    }
}

pub fn read(app: &str) -> List {
    let mut list = List::default();
    // Steam's Start shortcut has a path-based ID, but the client publishes games
    // and tasks under the same explicit ID regardless of its installation folder.
    let id = if crate::util::file_stem(app).eq_ignore_ascii_case("steam") { HSTRING::from("Valve.Steam.Client") } else { HSTRING::from(app) };
    let _ = custom(&id, &mut list);
    let recent = || -> Result<IObjectArray> {
        unsafe {
            let docs: IApplicationDocumentLists = CoCreateInstance(&ApplicationDocumentLists, None, CLSCTX_INPROC_SERVER)?;
            docs.SetAppID(&id)?;
            docs.GetList(ADLT_RECENT, 8)
        }
    };
    if list.recent.is_empty() {
        if let Ok(items) = recent() {
            append(items, &mut list.recent);
        }
    }
    list
}
