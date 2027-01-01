//! Finds the files setup would otherwise have to ask for. Only names and dates are looked at.

use std::{
    path::{Path, PathBuf},
    time::SystemTime,
};

/// A file another app left behind that could be imported.
#[derive(Clone, Debug, PartialEq)]
pub struct Export {
    pub app: &'static str,
    pub path: PathBuf,
    pub when: SystemTime,
}

/// How many are worth offering at once.
const MOST: usize = 3;

/// Files that look like they came from another password or code app, newest first and one from each app.
pub fn exports() -> Vec<Export> {
    let mut out: Vec<Export> = Vec::new();
    for entry in usual_folders().iter().filter_map(|f| std::fs::read_dir(f).ok()).flatten().flatten() {
        let Some(app) = app_of(&entry.file_name().to_string_lossy()) else { continue };
        let Ok(about) = entry.metadata() else { continue };
        if !about.is_file() {
            continue;
        }
        let new = Export { app, path: entry.path(), when: about.modified().unwrap_or(SystemTime::UNIX_EPOCH) };
        match out.iter_mut().find(|e| e.app == app) {
            Some(old) if old.when < new.when => *old = new,
            Some(_) => {}
            None => out.push(new),
        }
    }
    out.sort_by_key(|e| std::cmp::Reverse(e.when));
    // The KeePass file is in use rather than left behind, so it stays on the list however old it is.
    let keepass = keepass().map(|path| Export { app: "KeePass", when: std::fs::metadata(&path).and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH), path });
    out.truncate(MOST - usize::from(keepass.is_some()));
    out.extend(keepass);
    out.sort_by_key(|e| std::cmp::Reverse(e.when));
    out
}

/// What each app calls its exports: how the name starts, and the endings that can be read.
/// Longer starts come before shorter ones they include.
const NAMES: [(&str, &[&str], &str); 28] = [
    ("bitwarden_authenticator_export", &["json", "csv"], "Bitwarden Authenticator"),
    ("bitwarden", &["json", "csv", "zip"], "Bitwarden"),
    ("1password", &["1pux", "csv"], "1Password"),
    ("lastpass", &["csv", "json"], "LastPass"),
    ("dashlane", &["zip", "csv"], "Dashlane"),
    ("proton pass", &["zip", "csv", "json"], "Proton Pass"),
    ("protonpass", &["zip", "csv", "json"], "Proton Pass"),
    ("proton authenticator", &["json"], "Proton Authenticator"),
    ("proton_authenticator", &["json"], "Proton Authenticator"),
    ("nordpass", &["csv"], "NordPass"),
    ("roboform", &["csv"], "RoboForm"),
    ("enpass", &["json", "csv"], "Enpass"),
    ("keeper", &["csv", "json"], "Keeper"),
    ("google passwords", &["csv"], "Chrome"),
    ("chrome passwords", &["csv"], "Chrome"),
    ("microsoft edge passwords", &["csv"], "Edge"),
    ("edge passwords", &["csv"], "Edge"),
    ("brave passwords", &["csv"], "Brave"),
    ("opera passwords", &["csv"], "Opera"),
    ("vivaldi passwords", &["csv"], "Vivaldi"),
    ("chromium passwords", &["csv"], "Chromium"),
    ("keepassxc", &["csv", "xml"], "KeePassXC"),
    ("ente-auth-codes", &["json", "txt"], "Ente Auth"),
    ("aegis-export-html", &[], "Aegis"),
    ("aegis", &["json", "txt"], "Aegis"),
    ("raivo-otp-export", &["json", "zip"], "Raivo"),
    ("andotp", &["json"], "andOTP"),
    ("2fas", &["2fas", "json"], "2FAS"),
];

fn app_of(name: &str) -> Option<&'static str> {
    let name = name.to_lowercase();
    let (stem, ending) = name.rsplit_once('.')?;
    match ending {
        "1pux" => return Some("1Password"),
        "2fas" => return Some("2FAS"),
        _ => {}
    }
    if ending == "csv" {
        // A second download of the same name becomes "passwords (1)".
        let plain = stem.strip_suffix(')').and_then(|s| s.rsplit_once(" (")).filter(|(_, n)| n.bytes().all(|b| b.is_ascii_digit())).map_or(stem, |(s, _)| s);
        match plain {
            // Apple's app and Firefox both call it this.
            "passwords" => return Some("browser"),
            "logins" => return Some("Firefox"),
            _ => {}
        }
    }
    let (_, endings, app) = NAMES.iter().find(|(start, ..)| stem.starts_with(start))?;
    endings.contains(&ending).then_some(app)
}

/// The file KeePass itself opened last, or else the newest one in the usual folders.
fn keepass() -> Option<PathBuf> {
    keepass_recent().or_else(|| newest(usual_folders(), 2, |name| name.ends_with(".kdbx")))
}

fn home() -> Option<PathBuf> {
    std::env::var_os("STORE_HOME").or_else(|| std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })).map(PathBuf::from)
}

fn usual_folders() -> Vec<PathBuf> {
    let Some(home) = home() else { return Vec::new() };
    #[cfg_attr(not(windows), expect(unused_mut))]
    let mut out: Vec<PathBuf> = ["Downloads", "Documents", "Desktop", "OneDrive/Documents", "OneDrive/Desktop"].iter().map(|name| home.join(name)).collect();
    #[cfg(windows)]
    if std::env::var_os("STORE_HOME").is_none() {
        for folder in moved() {
            if !out.contains(&folder) {
                out.push(folder);
            }
        }
    }
    out
}

/// Documents and the desktop as Windows has them: OneDrive, or the person, may have put them somewhere else.
#[cfg(windows)]
fn moved() -> Vec<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::UI::Shell::{CSIDL_DESKTOPDIRECTORY, CSIDL_FLAG_DONT_VERIFY, CSIDL_PERSONAL, SHGFP_TYPE_CURRENT, SHGetFolderPathW};
    [CSIDL_PERSONAL, CSIDL_DESKTOPDIRECTORY].into_iter().filter_map(|which| {
        let mut path = [0u16; 260];
        let found = unsafe { SHGetFolderPathW(std::ptr::null_mut(), (which | CSIDL_FLAG_DONT_VERIFY) as i32, std::ptr::null_mut(), SHGFP_TYPE_CURRENT as u32, path.as_mut_ptr()) } >= 0;
        let long = path.iter().position(|letter| *letter == 0)?;
        (found && long > 0).then(|| std::ffi::OsString::from_wide(&path[..long]).into())
    }).collect()
}

fn newest(mut folders: Vec<PathBuf>, depth: usize, wanted: impl Fn(&str) -> bool) -> Option<PathBuf> {
    let mut best: Option<(SystemTime, PathBuf)> = None;
    for level in 0..=depth {
        let mut deeper = Vec::new();
        for entry in folders.iter().filter_map(|f| std::fs::read_dir(f).ok()).flatten().flatten() {
            let Ok(kind) = entry.file_type() else { continue };
            let name = entry.file_name().to_string_lossy().to_lowercase();
            if kind.is_dir() {
                // Enough to be thorough without holding up the first start on a crowded disk.
                if level < depth && !name.starts_with('.') && deeper.len() < 2000 {
                    deeper.push(entry.path());
                }
            } else if wanted(&name) {
                let when = entry.metadata().and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH);
                if best.as_ref().is_none_or(|(newest, _)| when > *newest) {
                    best = Some((when, entry.path()));
                }
            }
        }
        folders = deeper;
    }
    best.map(|(_, path)| path)
}

fn keepass_recent() -> Option<PathBuf> {
    if std::env::var_os("STORE_HOME").is_some() {
        return None;
    }
    let config = PathBuf::from(std::env::var_os("APPDATA")?).join("KeePass/KeePass.config.xml");
    let written = last_used(&std::fs::read_to_string(config).ok()?)?;
    // KeePass writes the path relative to its own folder.
    let programs = ["ProgramFiles", "ProgramFiles(x86)"].into_iter().filter_map(std::env::var_os).map(PathBuf::from);
    let folders = programs.flat_map(|p| [p.join("KeePass Password Safe 2"), p.join("KeePass")]);
    std::iter::once(PathBuf::new()).chain(folders).map(|f| f.join(&written)).find(|p| p.is_absolute() && p.is_file()).map(|p| tidy(&p))
}

fn last_used(config: &str) -> Option<String> {
    let (_, rest) = config.split_once("<LastUsedFile>")?;
    let (inside, _) = rest.split_once("</LastUsedFile>")?;
    let path = inside.split_once("<Path>")?.1.split_once("</Path>")?.0.trim();
    (!path.is_empty()).then(|| path.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&"))
}

/// Resolves the `..` parts, so what's saved is an ordinary path.
fn tidy(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        if part == std::path::Component::ParentDir {
            out.pop();
        } else {
            out.push(part);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_keepass_wrote() {
        let config = "<Configuration><LastUsedFile>\n<Path>..\\..\\Users\\me\\R&amp;D.kdbx</Path></LastUsedFile></Configuration>";
        assert_eq!(last_used(config).as_deref(), Some("..\\..\\Users\\me\\R&D.kdbx"));
        assert_eq!(last_used("<LastUsedFile><Path /></LastUsedFile>"), None);
    }

    /// It's only somewhere else where someone has moved it.
    #[cfg(windows)]
    #[test]
    fn looks_where_windows_has_documents_and_the_desktop() {
        use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
        let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let there: Vec<PathBuf> = ["Personal", "Desktop"].iter().map(|name| {
            let (mut text, mut size) = ([0u16; 1024], 2048);
            let key = wide("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\User Shell Folders");
            // As it's written with names in it, such as %USERPROFILE%, those are filled in.
            let asked = unsafe { RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), wide(name).as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), text.as_mut_ptr().cast(), &mut size) };
            assert_eq!(asked, 0, "{name}");
            String::from_utf16_lossy(&text[..size as usize / 2 - 1]).into()
        }).collect();
        assert_eq!(moved(), there);
        assert!(there.iter().all(|folder| usual_folders().contains(folder)));
    }

    #[test]
    fn knows_whose_export_it_is() {
        for (name, app) in [
            ("bitwarden_export_20261226103000.json", "Bitwarden"),
            ("bitwarden_encrypted_org_export_20261226103000.json", "Bitwarden"),
            ("1PasswordExport-ABCDEFGHIJKLMNOPQRSTUVWXYZ-20261226-103000.1pux", "1Password"),
            ("lastpass_vault_export.csv", "LastPass"),
            ("Proton Pass_export_2026-12-26_1798281000.zip", "Proton Pass"),
            ("Proton Authenticator_export_2026-12-26.json_1798281000.json", "Proton Authenticator"),
            ("Google Passwords.csv", "Chrome"),
            ("Microsoft Edge Passwords (2).csv", "Edge"),
            ("passwords.csv", "browser"),
            ("Passwords (1).csv", "browser"),
            ("ente-auth-codes-encrypted-20261226-103000.json", "Ente Auth"),
            ("2fas-backup-20261226103000.2fas", "2FAS"),
            ("aegis-export-plain-20261226-103000.json", "Aegis"),
        ] {
            assert_eq!(app_of(name), Some(app), "{name}");
        }
        for name in ["passwords to change.csv", "logins.xlsx", "Bitwarden-Installer.exe", "dashlane.pdf", "aegis-export-html-1.html", "notes", "report (1).csv"] {
            assert_eq!(app_of(name), None, "{name}");
        }
    }

    #[test]
    fn finds_the_newest_and_no_deeper_than_asked() {
        let root = std::env::temp_dir().join(format!("stash-find-{}", std::process::id()));
        std::fs::create_dir_all(root.join("a/b/c")).unwrap();
        std::fs::write(root.join("a/b/c/deep.kdbx"), "").unwrap();
        let find = |depth| newest(vec![root.clone()], depth, |n| n.ends_with(".kdbx"));
        assert_eq!(find(2), None);
        std::fs::write(root.join("a/One.KDBX"), "").unwrap();
        assert_eq!(find(0), None);
        assert_eq!(find(1), Some(root.join("a/One.KDBX")));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
