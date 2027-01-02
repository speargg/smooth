//! Authenticated Drive transport for the existing Stash board. Network
//! threads receive encrypted payloads only. The GUI thread owns the notebook.
use super::*;
use settings::{card, entry, remark, End};
use stash::step::{self, Notebook};
mod net;

#[derive(Default, Clone, Serialize, Deserialize)]
struct Link {
    client: String,
    secret: String,
    refresh: String,
    account: String,
    email: String,
    salt: String,
    name: String,
    last: u64,
}

#[derive(Serialize, Deserialize)]
struct Connected {
    link: Link,
    book: Notebook,
}

enum Message {
    Read(net::Snapshot),
    Written,
}

#[derive(Default)]
pub(super) struct Cloud {
    connected: Option<Connected>,
    pending: Option<net::Snapshot>,
    worker: Option<mpsc::Receiver<Result<Message, String>>>,
    attempt: Option<Instant>,
    status: String,
    pub(super) due: bool,
    blocked: bool,
}

const PURPOSE: &[u8] = b"Smooth Stash Drive v1";
const FILE: &str = "google-drive.dat";

impl App {
    fn cloud_key(&self) -> Result<vault::Key, String> {
        self.lock.as_ref().and_then(|l| l.key_for(PURPOSE)).ok_or_else(|| "Unlock to merge.".into())
    }

    fn keep_cloud(&self, value: &Connected) -> Result<(), String> {
        let sealed = step::seal_beside(&self.cloud_key()?, value).map_err(|e| e.to_string())?;
        let local = platform::protect(&sealed).ok_or("Windows could not protect Drive access.")?;
        vault::write(&self.folder.join(FILE), &local)
    }

    pub(super) fn load_cloud(&mut self) {
        self.cloud = Cloud::default();
        if self.passwords.is_none() { return; }
        let file = self.folder.join(FILE);
        if !file.try_exists().unwrap_or(true) { return; }
        self.cloud.connected = vault::read(&file).ok()
            .and_then(|b| platform::unprotect(&b))
            .and_then(|b| step::open_beside(&self.cloud_key().ok()?, &b).ok());
        if self.cloud.connected.is_none() || self.phone.book.is_some() {
            self.cloud.status = "Drive paused. Check the local link and disconnect old sync first.".into();
            self.cloud.blocked = true;
        }
    }

    fn cloud_work(&mut self, work: impl FnOnce() -> Result<Message, String> + Send + 'static) {
        let (send, receive) = mpsc::channel();
        self.cloud.worker = Some(receive);
        self.cloud.attempt = Some(Instant::now());
        self.cloud.status = "Connecting…".into();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let _ = send.send(work());
            ctx.request_repaint();
        });
    }

    fn read_cloud(&mut self, interactive: bool, choose: bool) {
        let folder = self.folder.clone();
        let link = self.cloud.connected.as_ref().map(|value| value.link.clone());
        self.cloud.due = false;
        self.cloud_work(move || net::fetch(folder, link, interactive, choose).map(Message::Read));
    }

    fn success(&mut self) -> Result<(), String> {
        if let Some(value) = self.cloud.connected.as_mut() { value.link.last = now().as_secs(); }
        if let Some(value) = &self.cloud.connected { self.keep_cloud(value)?; }
        self.cloud.status = "Synced".into();
        Ok(())
    }

    fn apply_cloud(&mut self, snapshot: net::Snapshot, mut book: Notebook) -> Result<(), String> {
        let mut contents = self.contents.clone();
        let mut passwords = self.passwords.clone().ok_or("Unlock to merge.")?;
        let result = stash::drive::merge(&mut book, &mut contents, &mut passwords, &snapshot.files, snapshot.id.is_some(), now().as_millis() as u64)?;
        if result.changed {
            let saved = vault::save(&self.folder, &mut contents, Some(&passwords), self.lock.as_mut().ok_or("Locked")?, clock())?;
            self.contents = contents;
            self.passwords = Some(passwords);
            self.noticed(&saved);
            self.group = None;
            self.forget_row();
            self.rebuild();
            self.copy_aside();
        }
        let value = Connected { link: snapshot.link.clone(), book };
        self.keep_cloud(&value)?;
        self.cloud.connected = Some(value);
        if !result.both.is_empty() {
            self.warn("Password conflict. The other version is in Earlier passwords.");
        }
        if let Some(bytes) = result.letter {
            self.cloud_work(move || net::upload(snapshot, bytes).map(|()| Message::Written));
        } else { self.success()?; }
        Ok(())
    }

    fn confirm_cloud(&mut self) -> Result<(), String> {
        let password = std::mem::take(&mut self.first);
        let snapshot = self.cloud.pending.as_ref().ok_or("Sign in first.")?;
        let bytes = vault::read(&self.vault_path()).map_err(|e| e.to_string())?;
        if snapshot.files.is_empty() && vault::open(&bytes, &password).is_err() {
            return Err("Use the local master password to create the Drive vault.".into());
        }
        let mut book = stash::drive::connect(&snapshot.link.salt, &password, &snapshot.files)?;
        phone::settle(&mut book, &self.folder)?;
        vault::write(&self.folder.join(format!("before-drive-{}.vault", now().as_millis())), &bytes)?;
        let snapshot = self.cloud.pending.take().ok_or("Sign in first.")?;
        self.apply_cloud(snapshot, book)
    }

    pub(super) fn tend_cloud(&mut self) {
        if self.passwords.is_none() || self.cloud.blocked || self.phone.book.is_some() { return; }
        if let Some(worker) = &self.cloud.worker {
            let message = match worker.try_recv() {
                Ok(msg) => msg,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(_) => Err("Connection interrupted.".into()),
            };
            self.cloud.worker = None;
            match message {
                Ok(Message::Read(snapshot)) => {
                    self.cloud.pending = Some(snapshot);
                    self.cloud.status = "Ready to merge".into();
                }
                Ok(Message::Written) => if let Err(e) = self.success() { self.cloud.status = e; },
                Err(e) => { self.cloud.status = e; self.cloud.attempt = Some(Instant::now()); return; }
            }
        }
        let Some(value) = &self.cloud.connected else { return };
        if self.cloud.pending.is_some() {
            if self.calm() {
                let book = value.book.clone();
                if let Some(snapshot) = self.cloud.pending.take()
                    && let Err(e) = self.apply_cloud(snapshot, book) { self.cloud.status = e; }
            }
        } else if self.cloud.due || self.cloud.attempt.is_none_or(|t| t.elapsed() >= Duration::from_secs(60)) {
            self.read_cloud(false, false);
        }
    }

    pub(super) fn cloud_section(&mut self, ui: &mut egui::Ui) {
        if self.passwords.is_none() {
            if self.unlock_card(ui, "Unlock to synchronize") { self.load_cloud(); }
            return;
        }
        let busy = self.cloud.worker.is_some();
        let linked = self.cloud.connected.is_some();
        if let Some(value) = &self.cloud.connected {
            let last = local(value.link.last);
            let when = if value.link.last == 0 { "Waiting for first sync".to_string() } else {
                format!("Last sync {} {:02}:{:02}", vault::date(last), last / 3600 % 24, last / 60 % 60)
            };
            card(ui, |ui| {
                entry(ui, &value.link.email, &when, End::Nothing);
                settings::rule(ui);
                let counts = format!("{} passwords   ·   {} 2FA accounts", self.logins().len(), self.contents.accounts.len());
                entry(ui, "On this device", &counts, End::Nothing);
            });
            ui.add_space(12.0);
        }
        if !self.cloud.blocked && !busy {
            if linked && self.cloud.pending.is_none() && card(ui, |ui| entry(ui, "Automatic sync", "Check every minute while unlocked", End::Button("Sync now")).clicked) {
                self.cloud.due = true;
                ui.ctx().request_repaint();
            }
            let retry = linked && !self.cloud.status.is_empty() && self.cloud.status != "Synced";
            if retry { ui.add_space(8.0); }
            let title = if linked { "Reconnect Google account" } else { "Continue with Google" };
            if (!linked || retry) && self.cloud.pending.is_none() && card(ui, |ui| entry(ui, title, "Use the same account as in SpeaR", End::Button("Sign in")).clicked) {
                self.read_cloud(true, false);
            }
            if !linked && self.cloud.pending.is_none() && !self.cloud.status.is_empty()
                && card(ui, |ui| entry(ui, "Desktop OAuth configuration", "For clients that require it", End::Button("Choose JSON")).clicked) {
                self.read_cloud(true, true);
            }
            if !linked && let Some(s) = &self.cloud.pending {
                let summary = format!("{} · {} encrypted snapshots", s.link.email, s.files.len());
                let action = if s.files.is_empty() { "Create Drive vault" } else { "Back up and merge" };
                remark(ui, &summary);
                let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), door::BOX + 14.0), egui::Sense::hover());
                let spot = Rect::from_min_size(rect.min + vec2(14.0, 0.0), vec2(rect.width() - 28.0, door::BOX));
                if self.password_box(ui, spot, if s.files.is_empty() { "Local master password" } else { "Drive vault master password" }, action, 0.0) && !self.moved && !self.first.is_empty()
                    && let Err(e) = self.confirm_cloud() { self.cloud.status = e; }
            }
        }
        if busy { ui.ctx().request_repaint_after(Duration::from_millis(250)); }
        if !self.cloud.status.is_empty() { remark(ui, &self.cloud.status); }
        ui.add_space(16.0);
        if !busy && (linked || self.cloud.blocked) && card(ui, |ui| entry(ui, "Google account", "Keep both vaults and lock this device", End::Button("Disconnect")).clicked) {
            match std::fs::remove_file(self.folder.join(FILE)) {
                Ok(()) => { self.cloud = Cloud::default(); self.lock_now(); }
                Err(_) => self.cloud.status = "Unable to remove the local link.".into(),
            }
        }
    }
}
