//! Only master-password entry starts a session. Restoring it never moves the deadline.
use std::time::{Duration, Instant};

pub(super) struct Session {
    since: u64,
    high: u64,
    timer: Instant,
    pub hours: u64,
}

impl Session {
    pub fn new(now: u64) -> Self {
        Self { since: now, high: now, timer: Instant::now(), hours: 0 }
    }

    pub fn end(&self) -> u64 {
        self.since.saturating_add(self.hours * 3600)
    }

    pub fn remaining(&mut self, now: u64) -> Duration {
        self.check(now, self.timer.elapsed())
    }

    fn check(&mut self, now: u64, elapsed: Duration) -> Duration {
        if now < self.high || !matches!(self.hours, 4 | 12 | 24 | 168) {
            return Duration::ZERO;
        }
        self.high = now;
        Duration::from_secs(self.hours * 3600).saturating_sub(elapsed.max(Duration::from_secs(now - self.since)))
    }
}

use super::{App, Zeroizing, now, platform, vault};
use std::path::Path;

const FILE: &str = "unlock-session.dat";
const MAGIC: &[u8; 8] = b"SMSESS01";

// The entire record, including both timestamps, is protected with current-user DPAPI.
// The actual keys must authenticate both parts of the current vault before use.
impl Session {
    fn store(&self, path: &Path, lock: &vault::Lock, hours: u64) -> Result<(), String> {
        if hours == 0 {
            return discard(path);
        }
        let current = now().as_secs();
        if !matches!(hours, 4 | 12 | 24 | 168) || current < self.high || current.saturating_sub(self.since) >= hours * 3600 || self.timer.elapsed().as_secs() >= hours * 3600 {
            return Err("Unlock again before selecting this duration.".into());
        }
        let (codes, passwords) = lock.keys().ok_or("Unlock passwords first.")?;
        let mut bytes = Zeroizing::new(Vec::with_capacity(96));
        bytes.extend_from_slice(MAGIC);
        for n in [self.since, current, hours] {
            bytes.extend_from_slice(&n.to_le_bytes());
        }
        bytes.extend_from_slice(&codes[..]);
        bytes.extend_from_slice(&passwords[..]);
        let sealed = platform::protect(&bytes).ok_or("Windows could not protect this session.")?;
        vault::write(path, &sealed)
    }

    fn decode(bytes: &[u8], current: u64) -> Option<(Self, vault::Key, vault::Key)> {
        if bytes.len() != 96 || &bytes[..8] != MAGIC {
            return None;
        }
        let n = |i| u64::from_le_bytes(bytes[i..i + 8].try_into().unwrap());
        let mut session = Self::new(n(8));
        session.high = n(16);
        session.hours = n(24);
        if session.high < session.since || session.remaining(current).is_zero() {
            return None;
        }
        let mut codes = Zeroizing::new([0; 32]);
        let mut passwords = Zeroizing::new([0; 32]);
        codes.copy_from_slice(&bytes[32..64]);
        passwords.copy_from_slice(&bytes[64..]);
        Some((session, codes, passwords))
    }
}

fn discard(path: &Path) -> Result<(), String> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => vault::write(path, b"revoked"),
    }
}

#[cfg(all(windows, not(test)))]
fn desktop_unlocked() -> bool {
    use windows_sys::Win32::System::RemoteDesktop::*;
    let mut buffer = std::ptr::null_mut();
    let mut size = 0;
    unsafe {
        if WTSQuerySessionInformationW(std::ptr::null_mut(), WTS_CURRENT_SESSION, WTSSessionInfoEx, &mut buffer, &mut size) == 0 || buffer.is_null() {
            return false;
        }
        let valid = if (size as usize) >= std::mem::size_of::<WTSINFOEXW>() {
            let info = &*buffer.cast::<WTSINFOEXW>();
            info.Level == 1 && info.Data.WTSInfoExLevel1.SessionState == WTSActive && info.Data.WTSInfoExLevel1.SessionFlags == WTS_SESSIONSTATE_UNLOCK as i32
        } else {
            false
        };
        WTSFreeMemory(buffer.cast());
        valid
    }
}

#[cfg(any(not(windows), test))]
fn desktop_unlocked() -> bool {
    cfg!(test)
}

impl App {
    pub(super) fn revoke_session(&mut self) {
        self.session = None;
        if let Err(why) = discard(&self.folder.join(FILE)) {
            self.complain(format!("Could not revoke the saved unlock. {why}"));
        }
    }

    pub(super) fn duration_choice(&mut self, hours: u64) {
        let (Some(session), Some(lock)) = (&mut self.session, &self.lock) else { return };
        match session.store(&self.folder.join(FILE), lock, hours) {
            Ok(()) => session.hours = hours,
            Err(e) => self.complain(e),
        }
    }

    pub(super) fn resume_session(&mut self) {
        let path = self.folder.join(FILE);
        if self.passwords.is_some() || self.lent || !path.is_file() || !desktop_unlocked() {
            return;
        }
        let restored = std::fs::read(&path).ok().and_then(|bytes| platform::unprotect(&bytes)).and_then(|data| Session::decode(&data, now().as_secs())).and_then(|(session, codes, passwords)| {
            let bytes = vault::read(&self.vault_path()).ok()?;
            let open = vault::open_with(&bytes, codes, passwords).ok()?;
            Some((session, open))
        });
        if let Some((session, (contents, passwords, lock))) = restored {
            self.unlocked(contents, Some(passwords), lock);
            self.session = Some(session);
            self.go(super::Page::List);
        } else {
            self.revoke_session();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn saved_unlock_round_trip_and_manual_lock() {
        let mut fixture = super::super::tests::empty();
        let app = &mut fixture.app;
        app.session = Some(Session::new(now().as_secs()));
        app.duration_choice(168);
        let deadline = app.session.as_ref().unwrap().end();
        assert!(app.folder.join(FILE).exists());
        app.lock_up(true);
        assert!(app.passwords.is_none());
        app.resume_session();
        assert!(app.passwords.is_some());
        assert_eq!(app.session.as_ref().unwrap().end(), deadline);
        app.lock_now();
        app.resume_session();
        assert!(app.passwords.is_none());
        assert!(!app.folder.join(FILE).exists());
    }

    #[test]
    fn unrelated_keys_cannot_restore_another_vault() {
        let mut fixture = super::super::tests::empty();
        let app = &mut fixture.app;
        let mut session = Session::new(now().as_secs());
        session.hours = 4;
        session.store(&app.folder.join(FILE), &vault::Lock::new("other synthetic password").unwrap(), 4).unwrap();
        app.lock_up(true);
        app.resume_session();
        assert!(app.passwords.is_none());
        assert!(!app.folder.join(FILE).exists());
    }

    #[test]
    fn restore_keeps_original_deadline() {
        let mut bytes = Vec::from(*MAGIC);
        for n in [100u64, 200, 168] {
            bytes.extend_from_slice(&n.to_le_bytes());
        }
        bytes.resize(96, 42);
        assert!(Session::decode(&bytes, 199).is_none());
        let (session, _, _) = Session::decode(&bytes, 300).unwrap();
        assert_eq!(session.end(), 604900);
        assert!(Session::decode(&bytes, 604900).is_none());
        assert!(Session::decode(&bytes[..95], 300).is_none());
        bytes[24] = 9;
        assert!(Session::decode(&bytes, 300).is_none());
    }

    #[test]
    fn fixed_deadlines() {
        for hours in [4, 12, 24, 168] {
            let mut session = Session::new(700);
            session.hours = hours;
            let end = 700 + hours * 3600;
            assert_eq!(session.check(end - 1, Duration::ZERO), Duration::from_secs(1));
            assert!(session.check(end, Duration::ZERO).is_zero());
            assert!(session.check(end + 1, Duration::ZERO).is_zero());
        }
    }

    #[test]
    fn clock_changes_and_invalid_choices() {
        let mut session = Session::new(700);
        session.hours = 168;
        assert!(session.check(900, Duration::from_secs(604800)).is_zero());
        assert!(session.check(899, Duration::ZERO).is_zero());
        session.hours = 169;
        assert!(session.check(950, Duration::ZERO).is_zero());
    }
}
