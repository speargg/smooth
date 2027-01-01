//! What's different when an app came from the Microsoft Store. It's the same program there: Windows says how it was installed.
//! The Store brings new versions itself, and an entry in the registry wouldn't start anything, as a Store app only writes to a copy.
//! Nearly the same file as in the other small apps.

use std::{os::windows::process::CommandExt, path::{Path, PathBuf}, process::Command, sync::OnceLock};
use windows::{
    ApplicationModel::{Activation::ActivationKind, AppInstance, StartupTask, StartupTaskState},
    core::HSTRING,
};
use windows_sys::Win32::{Foundation::APPMODEL_ERROR_NO_PACKAGE, Storage::Packaging::Appx::{GetCurrentPackageFamilyName, GetCurrentPackageFullName}, System::Threading::CREATE_NO_WINDOW, UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL}};

/// Whether this copy was installed by the Store.
pub fn from_store() -> bool {
    static ANSWER: OnceLock<bool> = OnceLock::new();
    *ANSWER.get_or_init(|| unsafe { GetCurrentPackageFullName(&mut 0, std::ptr::null_mut()) } != APPMODEL_ERROR_NO_PACKAGE)
}

/// Where other programs find a folder of the app's own. What a Store app writes to AppData ends up in a place that belongs to the package,
/// and only the app itself sees it at the usual one.
pub fn really(folder: &Path) -> PathBuf {
    let own = || {
        let mut name = [0u16; 256];
        let mut long = name.len() as u32;
        let known = unsafe { GetCurrentPackageFamilyName(&mut long, name.as_mut_ptr()) } == 0;
        let name = String::from_utf16_lossy(&name[..(long as usize).checked_sub(1).filter(|_| known)?]);
        Some(inside(&name, folder, Path::new(&std::env::var_os("APPDATA")?), Path::new(&std::env::var_os("LOCALAPPDATA")?))).filter(|own| own.as_ref().is_some_and(|own| own.exists()))
    };
    own().flatten().unwrap_or_else(|| folder.into())
}

fn inside(name: &str, folder: &Path, roaming: &Path, local: &Path) -> Option<PathBuf> {
    Some(local.join("Packages").join(name).join(r"LocalCache\Roaming").join(folder.strip_prefix(roaming).ok()?))
}

/// One of Windows' own small programs, without a window. What a Store app starts isn't in the package any more, so what that writes
/// ends up where everything else sees it.
fn small(program: &str) -> Command {
    let mut command = Command::new(PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into())).join("System32").join(program));
    command.creation_flags(CREATE_NO_WINDOW);
    command
}

/// What to write in the registry: a number, words or bytes.
pub enum Value<'a> { Number(u32), Words(&'a str), Bytes(&'a [u8]) }

/// Writes something down in this person's real registry. The app itself only writes to a copy of it.
pub fn write_outside(key: &str, name: &str, value: &Value) -> bool {
    let (kind, value) = match value {
        Value::Number(number) => ("REG_DWORD", number.to_string()),
        Value::Words(words) => ("REG_SZ", words.to_string()),
        Value::Bytes(bytes) => ("REG_BINARY", bytes.iter().map(|byte| format!("{byte:02x}")).collect()),
    };
    small("reg.exe").args(["add", &format!(r"HKCU\{key}"), "/v", name, "/t", kind, "/d", &value, "/f"]).status().is_ok_and(|done| done.success())
}

/// Takes it out of there. None if it wasn't in it.
pub fn forget_outside(key: &str, name: &str) -> Option<bool> {
    let order = |what: &[&str]| small("reg.exe").arg(what[0]).arg(format!(r"HKCU\{key}")).args(["/v", name]).args(&what[1..]).status().is_ok_and(|done| done.success());
    order(&["query"]).then(|| order(&["delete", "/f"]))
}

/// Makes the app's folder where every program finds it. Once it's there Windows leaves it alone: what the app keeps goes into it, and
/// stays when the app is removed. Without that all of it would go along. For apps with something in it that can't be had again.
pub fn keep_folder(folder: &Path) {
    if from_store() && !folder.is_dir() {
        // Named aside, as a path may have signs in it that mean something in an order.
        let _ = small("cmd.exe").env("MAKE", folder).raw_arg(r#"/d /v:on /c mkdir "!MAKE!""#).status();
    }
}

/// On a thread of its own: these calls wait for Windows, and the one with the windows may not.
fn aside<T: Send>(what: impl FnOnce() -> windows::core::Result<T> + Send) -> Option<T> {
    std::thread::scope(|scope| scope.spawn(what).join().ok()?.ok())
}

/// Whether Windows started it, along with itself. There's no `--minimized` then.
pub fn came_along() -> bool {
    from_store() && aside(|| AppInstance::GetActivatedEventArgs()?.Kind()) == Some(ActivationKind::StartupTask)
}

/// The entry in the package. It has the app's name.
fn task() -> windows::core::Result<StartupTask> {
    StartupTask::GetAsync(&HSTRING::from(crate::NAME))?.join()
}

fn is_on(state: StartupTaskState) -> bool {
    state == StartupTaskState::Enabled || state == StartupTaskState::EnabledByPolicy
}

pub fn starts_with_windows() -> bool {
    aside(|| task()?.State()).is_some_and(is_on)
}

pub fn set_starts_with_windows(on: bool) -> Result<(), String> {
    let done = aside(move || {
        let task = task()?;
        if on { task.RequestEnableAsync()?.join() } else { task.Disable().and_then(|()| task.State()) }
    });
    match done {
        Some(state) if is_on(state) == on => Ok(()),
        // Whoever switched it off in Windows has to switch it on there: no program may. So that page opens.
        Some(StartupTaskState::DisabledByUser) => {
            let page = "ms-settings:startupapps\0".encode_utf16().collect::<Vec<_>>();
            unsafe { ShellExecuteW(std::ptr::null_mut(), std::ptr::null(), page.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL) };
            Err("Switch it on in Windows’ settings".into())
        }
        _ => Err("Windows refused that".into()),
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    #[test]
    fn its_folder_is_shown_where_others_find_it() {
        let there = |folder| super::inside("TeloOne.App_1x", Path::new(folder), Path::new(r"C:\Users\Robin\AppData\Roaming"), Path::new(r"C:\Users\Robin\AppData\Local"));
        let own = r"C:\Users\Robin\AppData\Local\Packages\TeloOne.App_1x\LocalCache\Roaming\App\Copies";
        assert_eq!(there(r"C:\Users\Robin\AppData\Roaming\App\Copies").as_deref(), Some(Path::new(own)));
        assert_eq!(there(r"C:\Users\Robin\Pictures"), None);
        assert_eq!(super::really(Path::new(r"C:\Users")), Path::new(r"C:\Users"));
    }

    #[test]
    fn a_program_that_is_just_a_file_is_not_from_the_store() {
        assert!(!super::from_store());
        assert!(!super::came_along());
    }
}
