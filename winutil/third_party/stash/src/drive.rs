//! Drive has one ciphertext per installation. A public random vault salt is
//! independent of all legacy pairing secrets. The existing Argon2 KDF and
//! authenticated Stash letters are the only key and payload formats used.
use crate::{step::{Notebook, Step}, vault::Contents, logins::Passwords};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};

pub fn connect(salt: &str, password: &str, remote: &[Vec<u8>]) -> Result<Notebook, String> {
    if password.is_empty() || URL_SAFE_NO_PAD.decode(salt).map_or(true, |s| s.len() != 32) {
        return Err("Invalid Drive vault or empty password.".into());
    }
    let book = Notebook::linked(&format!("stash:step?{salt}"), password)?;
    verify(&book, remote)?;
    Ok(book)
}

fn verify(book: &Notebook, remote: &[Vec<u8>]) -> Result<(), String> {
    for data in remote {
        if book.reads(data) != Ok(true) {
            return Err("Wrong master password or damaged Drive data. No upload.".into());
        }
    }
    Ok(())
}

/// The installation's own snapshot, if any, must come last. Stage the
/// complete merge before the caller writes anything to the local vault.
pub fn merge(book: &mut Notebook, contents: &mut Contents, passwords: &mut Passwords,
             remote: &[Vec<u8>], own: bool, clock: u64) -> Result<Step, String> {
    verify(book, remote)?;
    let mut result = Step::default();
    for data in remote.iter().map(|d| Some(d.as_slice())).chain((!own).then_some(None)) {
        let next = book.step(data, contents, passwords, clock).map_err(|e| e.to_string())?;
        result.changed |= next.changed;
        result.noted |= next.noted;
        result.both.extend(next.both);
        result.letter = next.letter;
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn offline_rejoin_and_invalid_snapshot() {
        let salt = URL_SAFE_NO_PAD.encode([7u8; 32]);
        let mut a = connect(&salt, "fixture only", &[]).unwrap();
        let (mut c, mut p) = (Contents::default(), Passwords::default());
        let letter = merge(&mut a, &mut c, &mut p, &[], false, 1_800_000_000_000).unwrap().letter.unwrap();
        let mut files = vec![letter];
        assert!(connect(&salt, "wrong", &files).is_err());
        let mut b = connect(&salt, "fixture only", &files).unwrap();
        let reply = merge(&mut b, &mut c, &mut p, &files, false, 1_800_000_001_000).unwrap().letter.unwrap();
        files.push(reply);
        assert!(merge(&mut b, &mut c, &mut p, &files, true, 1_800_000_001_000).unwrap().letter.is_none());
        files[1][10] ^= 1;
        assert!(merge(&mut a, &mut c, &mut p, &files, false, 1_800_000_002_000).is_err());
    }
}
