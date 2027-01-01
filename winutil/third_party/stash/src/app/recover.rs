//! Going back to an earlier copy: when the file is damaged or gone, or after a mistake.

use super::settings::{surface_color, ICON, card, glyph, hover, lit, pill, ring, rule, sign};
use super::*;
use stash::vault::{Saved, Spare, Which};

pub const WRONG: &str = "That isn't the password it was saved with.";

/// Where that has got to. A copy's contents are forgotten as soon as the page is left.
pub enum Step {
    Choose(Vec<Spare>),
    /// Waiting for the password it was saved with.
    Open(Spare),
    Ready { what: String, bytes: Vec<u8>, opened: Box<(Contents, Passwords, Lock)> },
}

impl App {
    pub fn has_spares(&self) -> bool {
        !vault::spares(&self.folder).is_empty()
    }

    /// From one copy, back is to the list of them. True if that's where it went.
    pub fn recover_back(&mut self) -> bool {
        let inside = matches!(&self.page, Page::Recover(step) if !matches!(**step, Step::Choose(_)));
        if inside {
            self.open_spares();
        }
        inside
    }

    pub fn open_spares(&mut self) {
        self.go(Page::Recover(Box::new(Step::Choose(vault::spares(&self.folder)))));
    }

    /// Under a box for the master password: the other way in, once that has failed.
    pub fn way_back(&mut self, ui: &mut egui::Ui) {
        const TEXT: &str = "Use an earlier copy…";
        if self.problem.is_empty() || !self.spares {
            return;
        }
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
        let wide = ui.painter().layout_no_wrap(TEXT.into(), medium(13.5), look().text).size().x;
        if look::words(ui, pos2(rect.center().x - wide / 2.0, rect.center().y), TEXT, look().quiet, look().text).clicked() {
            self.open_spares();
        }
    }

    pub fn recover_page(&mut self, ui: &mut egui::Ui, step: &mut Step) {
        self.title(ui, "Earlier copies");
        if self.moved {
            if !matches!(step, Step::Choose(_)) {
                self.open_spares();
            }
            return;
        }
        let mut next = None;
        match step {
            Step::Choose(all) => {
                let about = if self.lock.is_some() { "Pick one to see what's in it. Nothing changes yet." } else { "Try the newest first. Nothing changes until you've seen what's in it." };
                if self.in_settings {
                    settings::about(ui, about);
                } else {
                    quiet(ui, about);
                }
                let tall = if self.in_settings { ui.available_height() - 66.0 } else { 240.0 };
                let mut picked = None;
                // The popup is as tall as what's in it, so the list has to say how much it wants.
                let wanted = if self.in_settings { 64.0 } else { (all.len() as f32 * 34.0).min(tall) };
                egui::ScrollArea::vertical().max_height(tall).min_scrolled_height(wanted).show(ui, |ui| {
                    if self.in_settings {
                        ui.set_max_width(ui.available_width());
                        card(ui, |ui| {
                            for (i, spare) in all.iter().enumerate() {
                                if i > 0 {
                                    rule(ui);
                                }
                                if copy_line(ui, Some(i), spare) {
                                    picked = Some(i);
                                }
                            }
                        });
                    } else {
                        for (i, spare) in all.iter().enumerate() {
                            if ui.push_id(i, |ui| item(ui, &named(spare).0, None)).inner {
                                picked = Some(i);
                            }
                        }
                    }
                });
                if all.is_empty() {
                    quiet(ui, "There are none yet. The first one is made as soon as something is saved.");
                }
                if self.in_settings {
                    ui.add_space(12.0);
                    if pill(ui, "Show the files", false).clicked() {
                        let backups = vault::backups(&self.folder);
                        let _ = std::fs::create_dir_all(&backups);
                        platform::show_folder(&backups);
                    }
                }
                next = picked.map(|i| Step::Open(all[i].clone()));
            }
            Step::Open(spare) => {
                let (name, _) = named(spare);
                let wanted = if self.in_settings {
                    card(ui, |ui| {
                        copy_line(ui, None, spare);
                        let edge = egui::Margin { left: 14, right: 14, top: 2, bottom: 14 };
                        egui::Frame::new().inner_margin(edge).show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 8.0;
                            self.ask_password(ui, "The master password you had then", "Open")
                        }).inner
                    })
                } else {
                    quiet(ui, &format!("{name}. It opens with the master password you had then."));
                    self.ask_password(ui, "Master password", "Open")
                };
                if wanted {
                    match vault::read(&spare.path).and_then(|bytes| vault::open(&bytes, &self.first).map(|opened| (bytes, opened))) {
                        Ok((bytes, opened)) => next = Some(Step::Ready { what: name, bytes, opened: Box::new(opened) }),
                        Err(vault::OpenError::WrongPassword) => self.reject(WRONG.into()),
                        Err(vault::OpenError::Unreadable) => self.reject("This copy is damaged too. Go back and try another.".into()),
                        Err(why) => self.reject(why.to_string()),
                    }
                }
            }
            Step::Ready { what, bytes, opened } => {
                let (contents, passwords, _) = &**opened;
                let then = (passwords.logins.len(), contents.accounts.len());
                // The bin counts too, and so do logos and which code goes with what: someone may be here for just that.
                let here = &self.contents;
                let same = self.passwords.as_ref() == Some(passwords) && (&contents.accounts, &contents.removed, &contents.groups, &contents.links) == (&here.accounts, &here.removed, &here.groups, &here.links);
                if self.in_settings {
                    let half = (ui.available_width() - 9.0) / 2.0;
                    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 82.0), Sense::hover());
                    holds(ui, rect.with_max_x(rect.min.x + half), what, then);
                    holds(ui, rect.with_min_x(rect.max.x - half), "Here now", (self.contents.logins, self.contents.accounts.len()));
                    if same {
                        settings::remark(ui, "It's the same as what you have now.");
                        return;
                    }
                    settings::remark(ui, "Going back replaces what's here now, and keeps that as a copy.");
                } else {
                    quiet(ui, &format!("{what}: {}.", imports::both(then.0, then.1)));
                    if self.lock.is_some() {
                        quiet(ui, &format!("Here now: {}. Going back replaces that, and keeps it as a copy.", imports::both(self.contents.logins, self.contents.accounts.len())));
                    }
                }
                ui.add_space(if self.in_settings { 12.0 } else { 4.0 });
                let (mut back, mut add) = (false, false);
                if self.in_settings {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        // The one that can't take anything away comes first.
                        add = pill(ui, "Only add what's missing", true).clicked();
                        back = pill(ui, "Go back to this", false).clicked();
                    });
                } else {
                    back = button(ui, "Use this copy").clicked();
                }
                if add {
                    self.review_copy(what, contents.clone(), passwords.clone());
                } else if back {
                    let (contents, passwords, lock) = (contents.clone(), passwords.clone(), opened.2.clone());
                    self.go_back_to(bytes, contents, passwords, lock);
                }
            }
        }
        if let Some(next) = next
            && !self.moved
        {
            self.go(Page::Recover(Box::new(next)));
        }
    }

    pub fn go_back_to(&mut self, bytes: &[u8], mut contents: Contents, passwords: Passwords, lock: Lock) {
        if let Err(why) = vault::put_back(&self.folder, bytes, clock()) {
            self.complain(why);
            return;
        }
        // Counted on from what's here now, or a save from here on could pass for one from before: the clock may have been ahead.
        contents.saved = contents.saved.max(self.contents.saved);
        self.revoke_session();
        self.unlocked(contents, Some(passwords), lock);
        (self.lost_group, self.unfinished, self.spares) = (None, None, false);
        self.back();
        self.say("That copy is in use now. What was there before is kept as a copy too.");
        // The key for the codes only fits the password it came from.
        let saved = if vault::is_old(bytes) { self.save() } else { Ok(()) };
        if let Err(why) = saved.and_then(|()| self.set_remembered(self.remember)) {
            self.complain(why);
        }
    }

    /// Something else wrote to the file, which the owner should hear about once.
    pub fn noticed(&mut self, saved: &Saved) {
        if *saved == Saved::Replaced {
            self.warn("Something else had changed the file. That version is under Settings, Backup, Earlier copies.");
        }
    }
}

/// A copy with a picture of what kind it is. With `place` it leads somewhere, and this is true when it's pressed.
fn copy_line(ui: &mut egui::Ui, place: Option<usize>, spare: &Spare) -> bool {
    let (name, sub) = named(spare);
    let (rect, answer) = ui.allocate_exact_size(vec2(ui.available_width(), 54.0), if place.is_some() { Sense::click() } else { Sense::hover() });
    let y = rect.center().y;
    let picture = match spare.kind {
        Which::Latest => Glyph::Save,
        Which::Daily => Glyph::Clock,
        Which::Aside => Glyph::Folder,
    };
    if place.is_some() {
        answer.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
        hover(ui, rect, &answer);
        ring(ui, rect.shrink(4.0), 8, &answer, look().text);
        let ink = look().quiet.lerp_to_gamma(look().text, lit(ui, &answer));
        glyph(ui.painter(), Glyph::Right, Rect::from_center_size(pos2(rect.max.x - 19.0, y), Vec2::splat(13.0)), ink);
    }
    sign(ui.painter(), pos2(rect.min.x + 26.0, y), 18.0, picture, ICON);
    line(ui.painter(), pos2(rect.min.x + 50.0, y - 17.5), rect.width() - 90.0, &name, medium(14.0), look().text);
    line(ui.painter(), pos2(rect.min.x + 50.0, y + 1.0), rect.width() - 90.0, sub, medium(12.0), look().quiet);
    answer.clicked()
}

/// How much there is in a copy, or here, on a tile.
fn holds(ui: &egui::Ui, rect: Rect, what: &str, (passwords, codes): (usize, usize)) {
    ui.painter().rect_filled(rect, CornerRadius::same(13), surface_color());
    line(ui.painter(), rect.min + vec2(14.0, 11.0), rect.width() - 28.0, what, medium(12.5), look().quiet);
    let half = (rect.width() - 28.0) / 2.0;
    for (i, (many, one)) in [(passwords, "password"), (codes, "code")].into_iter().enumerate() {
        let start = pos2(rect.min.x + 14.0 + half * i as f32, rect.min.y + 53.0);
        let number = ui.painter().text(start, Align2::LEFT_CENTER, many, bold(24.0), look().text);
        ui.painter().text(pos2(number.max.x + 7.0, start.y + 3.0), Align2::LEFT_CENTER, format!("{one}{}", if many == 1 { "" } else { "s" }), medium(13.0), look().quiet);
    }
}

/// What a copy is called, and a few words about it.
fn named(spare: &Spare) -> (String, &'static str) {
    // Short enough for the popup.
    let moment = |day: &str, time: String| {
        let day = entry::day(day);
        match day.split(' ').collect::<Vec<_>>()[..] {
            [day, month, year] => format!("{day} {} {year}, {time}", &month[..3]),
            _ => format!("{day}, {time}"),
        }
    };
    match spare.kind {
        Which::Latest => {
            let saved = std::fs::metadata(&spare.path).and_then(|about| about.modified()).ok().and_then(|when| when.duration_since(UNIX_EPOCH).ok());
            let when = saved.map(|since| local(since.as_secs())).map(|at| format!(", {}", moment(&vault::date(at), format!("{:02}:{:02}", at / 3600 % 24, at / 60 % 60))));
            (format!("Last save{}", when.unwrap_or_default()), "Everything as it was then")
        }
        Which::Daily => (format!("Start of {}", entry::day(&spare.day)), "Everything as it was before the first change that day"),
        Which::Aside => (format!("Put aside {}", moment(&spare.day, spare.time[..5].replace('-', ":"))), "What was in use before something took its place"),
    }
}
