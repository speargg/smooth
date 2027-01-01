//! Windows' own file windows. Each runs on a thread of its own, as it only comes back once it's closed, and locking can't wait for that.

use super::*;

/// What a file is being chosen for.
pub enum For {
    /// Starting from a backup, on the first start.
    Start,
    Import,
    /// The key file that goes with a KeePass file.
    Key,
    /// A folder for a copy a day.
    Copies,
    /// The folder that goes to the phone.
    Phone,
    SaveBackup,
    SaveTable,
    /// A picture for a logo of someone's own.
    Logo,
}

/// The file window that's open. There's never more than one.
pub struct Asking {
    what: For,
    answer: mpsc::Receiver<Option<PathBuf>>,
    /// This locked or was closed meanwhile, so whatever is picked, nothing comes of it.
    dropped: bool,
}

impl App {
    /// Opens a file window in front of this one. What's picked there comes to `chosen`.
    pub fn ask(&mut self, what: For, choose: impl FnOnce(rfd::FileDialog) -> Option<PathBuf> + Send + 'static) {
        if self.asking.is_some() {
            return;
        }
        let (send, answer) = mpsc::channel();
        let (dialog, ctx) = (self.window.over(rfd::FileDialog::new()), self.ctx.clone());
        std::thread::spawn(move || {
            let _ = send.send(choose(dialog));
            ctx.request_repaint();
        });
        self.asking = Some(Asking { what, answer, dropped: false });
    }

    /// The file window goes too, and it's as if nothing was picked.
    pub fn stop_asking(&mut self) {
        if let Some(asking) = &mut self.asking {
            asking.dropped = true;
            self.window.close_dialog();
        }
    }

    /// Windows keeps the mouse and the keys away from a window with a file window in front, but only once that's there. So until there's
    /// an answer nothing new gets through: only what was pressed before can be let go.
    pub fn hold_still(&self, input: &mut egui::RawInput) {
        use egui::Event as E;
        if self.asking.as_ref().is_some_and(|asking| !asking.dropped) {
            input.events.retain(|event| matches!(event, E::Key { pressed: false, .. } | E::PointerButton { pressed: false, .. } | E::PointerMoved(_) | E::PointerGone | E::WindowFocused(_)));
            input.dropped_files.clear();
        }
        // What's copied from a file or a table often ends with the line, and in a box for one line that would become a space. It
        // stays where a master password is asked for: one that was made that way has to go on opening.
        if matches!(self.page, Page::Locked | Page::Unlock | Page::Recover(_) | Page::Phone(_) | Page::Import(_) | Page::ChangePassword) {
            return;
        }
        for event in &mut input.events {
            if let E::Paste(text) = event {
                let end = text.trim_end_matches(['\r', '\n']).len();
                if !text[..end].contains('\n') {
                    text.truncate(end);
                }
            }
        }
    }

    /// Whether something was picked.
    pub fn hear_answer(&mut self) {
        let Some(asking) = &self.asking else { return };
        let answer = match asking.answer.try_recv() {
            Err(mpsc::TryRecvError::Empty) => {
                if asking.dropped {
                    // It may only just have been opening when it was told to go.
                    self.window.close_dialog();
                    self.ctx.request_repaint_after(Duration::from_millis(200));
                }
                return;
            }
            answer => answer.ok().flatten(),
        };
        // It may have been open for so long that this should have locked by now.
        self.last_touch = self.idle_check();
        let Some(Asking { what, dropped: false, .. }) = self.asking.take() else { return };
        if self.window.visible() {
            // The focus comes back from it.
            self.window.show();
            (self.opened, self.had_focus) = (Instant::now(), false);
        }
        self.fresh |= matches!(what, For::Key);
        if let Some(path) = answer {
            self.chosen(what, path);
        }
    }

    fn chosen(&mut self, what: For, path: PathBuf) {
        match what {
            For::Start => self.start_from(&path),
            For::Import => self.import_file(&self.ctx.clone(), path),
            For::Key => self.take_key(path),
            For::Copies => self.keep_copies_in(path),
            For::Phone => self.phone_folder(path),
            For::SaveBackup => self.save_backup_as(path),
            For::SaveTable => self.save_table_as(&path),
            For::Logo => self.logo_from_file(path),
        }
    }
}
