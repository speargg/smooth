//! The signed text beside a release, and what it says.

use serde::{Deserialize, Serialize};
use std::fmt;

/// The first line. It's signed along with the rest, so that a signature for something else never counts here.
const HEAD: &str = "renew 1";
const BAD: &str = "It isn’t signed by us";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(pub u32, pub u32, pub u32);

impl Version {
    /// Three numbers and nothing else, as it ends up in addresses and file names.
    pub fn read(text: &str) -> Option<Self> {
        let mut parts = text.split('.').map(|part| part.parse::<u32>().ok().filter(|_| part.bytes().all(|b| b.is_ascii_digit())));
        let all = Self(parts.next()??, parts.next()??, parts.next()??);
        parts.next().is_none().then_some(all)
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

/// What's known about a version once its signature has been checked.
#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: Version,
    pub size: u64,
    pub sum: [u8; 32],
    /// What's new, in a few words each.
    pub news: Vec<String>,
}

#[derive(Serialize, Deserialize)]
struct Said {
    app: String,
    version: String,
    size: u64,
    sha256: String,
    #[serde(default)]
    news: Vec<String>,
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub(crate) fn unhex(text: &str) -> Option<Vec<u8>> {
    let digits: Option<Vec<u8>> = text.chars().map(|c| c.to_digit(16).map(|d| d as u8)).collect();
    digits.filter(|digits| digits.len() % 2 == 0).map(|digits| digits.as_chunks::<2>().0.iter().map(|[high, low]| high << 4 | low).collect())
}

fn signed(body: &str) -> Vec<u8> {
    format!("{HEAD}\n{body}").into_bytes()
}

/// Reads such a text. Nothing in it is looked at before its signature turned out to be right.
pub fn open(text: &str, app: &str, keys: &[[u8; 64]]) -> Result<Release, String> {
    let rest = text.strip_prefix(HEAD).and_then(|rest| rest.strip_prefix('\n')).ok_or(BAD)?;
    let (signature, body) = rest.split_once('\n').ok_or(BAD)?;
    let signature: [u8; 64] = unhex(signature).and_then(|signature| signature.try_into().ok()).ok_or(BAD)?;
    let sum = crate::sum(&signed(body))?;
    if !keys.iter().any(|key| crate::verify(key, &sum, &signature)) {
        return Err(BAD.into());
    }
    let said: Said = serde_json::from_str(body).map_err(|_| BAD)?;
    if said.app != app {
        return Err(BAD.into());
    }
    let sum = unhex(&said.sha256).and_then(|sum| sum.try_into().ok()).ok_or(BAD)?;
    let news = said.news.into_iter().map(|line| line.chars().filter(|c| !c.is_control()).take(60).collect()).take(3).collect();
    Ok(Release { version: Version::read(&said.version).ok_or(BAD)?, size: said.size, sum, news })
}

/// Makes such a text for a program. `sign` turns 32 bytes into a signature.
pub fn seal(app: &str, version: Version, program: &[u8], news: &[String], sign: impl FnOnce(&[u8; 32]) -> Result<[u8; 64], String>) -> Result<String, String> {
    let Release { size, sum, .. } = Release::of(version, program)?;
    let said = Said { app: app.into(), version: version.to_string(), size, sha256: hex(&sum), news: news.to_vec() };
    let body = serde_json::to_string(&said).map_err(|e| e.to_string())?;
    let signature = sign(&crate::sum(&signed(&body))?)?;
    Ok(format!("{HEAD}\n{}\n{body}", hex(&signature)))
}

/// Whether a release is worth telling about for whoever has this version. An older one never is, however well it's signed.
pub fn newer(release: &Release, than: &str) -> bool {
    Version::read(than).is_some_and(|than| release.version > than)
}

impl Release {
    /// What a signed text about this program would say.
    pub fn of(version: Version, program: &[u8]) -> Result<Self, String> {
        Ok(Self { version, size: program.len() as u64, sum: crate::sum(program)?, news: Vec::new() })
    }

    pub(crate) fn fits(&self, bytes: &[u8]) -> Result<(), String> {
        if bytes.len() as u64 == self.size && crate::sum(bytes)? == self.sum { Ok(()) } else { Err("It came through damaged".into()) }
    }
}
