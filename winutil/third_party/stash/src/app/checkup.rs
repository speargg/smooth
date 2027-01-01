//! Passwords that would be better changed: used in more than one place, or short. All of it is worked out here.

use super::{settings::*, *};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Reused,
    Short,
    /// Long enough, but made of words, names or runs of keys.
    Easy,
}

/// Fewer letters than this can be guessed by trying.
const SHORT: usize = 10;

/// The logins that share a password, those with the most first, and the short ones, by where they are.
fn reused(logins: &[Login]) -> Vec<Vec<usize>> {
    let mut same: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (at, login) in logins.iter().enumerate().filter(|(_, l)| !l.password.is_empty()) {
        same.entry(&login.password).or_default().push(at);
    }
    let mut same: Vec<Vec<usize>> = same.into_values().filter(|all| all.len() > 1).collect();
    same.sort_by_key(|all| (std::cmp::Reverse(all.len()), all[0]));
    same
}

fn short(logins: &[Login]) -> Vec<usize> {
    let few = |login: &Login| !login.password.is_empty() && login.password.chars().take(SHORT).count() < SHORT;
    (0..logins.len()).filter(|at| few(&logins[*at])).collect()
}

fn easy(logins: &[Login]) -> Vec<usize> {
    let weak = |login: &Login| login.password.chars().count() >= SHORT && stash::strength::of(&login.password, &[&login.title, &login.username]) == stash::strength::Strength::Weak;
    (0..logins.len()).filter(|at| weak(&logins[*at])).collect()
}

impl App {
    /// How many could be better, a tile for each reason.
    pub fn checkup(&mut self, ui: &mut egui::Ui) {
        if !self.has_passwords() {
            return;
        }
        if self.passwords.is_none() {
            card(ui, |ui| {
                if setting(ui, Glyph::Shield, "Check your passwords", End::Button("Unlock")).clicked {
                    self.go(Page::Unlock);
                }
            });
            return;
        }
        let all = [
            (Kind::Reused, Glyph::Sheets, "Used more than once", reused(self.logins()).iter().map(Vec::len).sum()),
            (Kind::Short, Glyph::Key, "Short", short(self.logins()).len()),
            (Kind::Easy, Glyph::Find, "Easy to guess", self.easy().len()),
        ];
        for ((kind, picture, words, many), rect) in all.into_iter().zip(beside::<3>(ui, 96.0)) {
            let answer = tiles::pressable(ui, ui.painter(), rect, words, &format!("{words}: {many}"), many > 0);
            number_tile(ui.painter(), rect, if many == 0 { Glyph::Tick } else { picture }, settings::ICON, &if many == 0 { "None".to_owned() } else { counted(ui, words, self.stage.visit, many).to_string() }, words);
            if many > 0 {
                let ink = look().quiet.lerp_to_gamma(look().text, tiles::over(ui, &answer));
                glyph(ui.painter(), Glyph::Right, Rect::from_center_size(pos2(rect.max.x - 19.0, rect.min.y + 27.0), Vec2::splat(13.0)), ink);
            }
            if answer.clicked() && many > 0 {
                self.go(Page::Checkup(kind));
            }
        }
    }

    /// The ones that are easy to guess though they aren't short. Finding them takes a moment, so that's only done when
    /// something has changed.
    fn easy(&mut self) -> &[usize] {
        if self.easy.is_none() {
            self.easy = Some(easy(self.logins()));
        }
        self.easy.as_deref().unwrap_or_default()
    }

    pub fn checkup_page(&mut self, ui: &mut egui::Ui, kind: Kind) {
        let title = match kind {
            Kind::Reused => "Used more than once",
            Kind::Short => "Short passwords",
            Kind::Easy => "Easy to guess",
        };
        if sub_title(ui, title) || self.passwords.is_none() {
            self.back();
            return;
        }
        let sets = match kind {
            Kind::Reused => reused(self.logins()),
            Kind::Short => vec![short(self.logins())],
            Kind::Easy => vec![self.easy().to_vec()],
        };
        ui.spacing_mut().item_spacing.y = 0.0;
        if sets.iter().all(Vec::is_empty) {
            card(ui, |ui| entry(ui, "All sorted", "", End::Nothing));
            return;
        }
        let why = match kind {
            Kind::Reused => "If one of these sites leaks it, the others are open too.",
            Kind::Short => "Quick to guess. The round arrow makes a long one.",
            Kind::Easy => "Made of words, names or keys in a row. The round arrow makes a better one.",
        };
        settings::about(ui, why);
        // Where each login is in the list, which knows its logo and the rest of it.
        let places: HashMap<usize, usize> = self.rows.iter().enumerate().filter_map(|(at, row)| Some((row.login?, at))).collect();
        let mut picked = None;
        self.scrolling(ui, title, |app, ui| {
            for (i, set) in sets.iter().enumerate() {
                if i > 0 {
                    gap(ui);
                }
                if kind == Kind::Reused {
                    caption(ui, &format!("{} with the same password", set.len()));
                }
                let mut set: Vec<usize> = set.iter().filter_map(|login| places.get(login)).copied().collect();
                set.sort_by_cached_key(|at| (app.rows[*at].name.to_lowercase(), app.rows[*at].user.to_lowercase()));
                card(ui, |ui| {
                    for (i, at) in set.into_iter().enumerate() {
                        if app.login_line(ui, at, i > 0) {
                            picked = Some(at);
                        }
                    }
                });
            }
        });
        if let Some(at) = picked {
            let row = self.rows[at].clone();
            self.edit_row(&row);
            // Changed or not, it's this list that's next.
            self.trail.push(Stop::Checkup(kind));
        }
    }

    /// One login to click on. True when it is.
    fn login_line(&mut self, ui: &mut egui::Ui, at: usize, ruled: bool) -> bool {
        let (rect, answer) = ui.allocate_exact_size(vec2(ui.available_width(), LINE), Sense::click());
        let row = self.rows[at].clone();
        answer.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{} {}", row.name, row.user)));
        if !ui.is_rect_visible(rect) {
            return answer.clicked();
        }
        hover(ui, rect, &answer);
        if ruled {
            hair(ui.painter(), rect.min.x + 52.0, rect.max.x, rect.min.y);
        }
        let picture = row.icon.and_then(|icon| self.picture(ui.ctx(), icon));
        logo(ui.painter(), Rect::from_center_size(pos2(rect.min.x + 27.0, rect.center().y), Vec2::splat(24.0)), picture.as_ref(), &row.name);
        let (start, wide) = (rect.min.x + 52.0, rect.width() - 98.0);
        if row.user.is_empty() {
            line(ui.painter(), pos2(start, rect.center().y - 9.0), wide, &row.name, bold(14.0), look().text);
        } else {
            line(ui.painter(), pos2(start, rect.min.y + 6.0), wide, &row.name, bold(14.0), look().text);
            line(ui.painter(), pos2(start, rect.min.y + 24.0), wide, self.under(&row), medium(12.0), look().quiet);
        }
        glyph(ui.painter(), Glyph::Right, Rect::from_center_size(pos2(rect.max.x - 19.0, rect.center().y), Vec2::splat(13.0)), look().quiet);
        answer.clicked()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_what_to_change() {
        let logins: Vec<Login> = ["same password", "", "short", "same password", "", "nine char", "ten chars!", "short"].iter().map(|p| Login { password: Zeroizing::new((*p).into()), ..Default::default() }).collect();
        assert_eq!(reused(&logins), [vec![0, 3], vec![2, 7]]);
        assert!(easy(&logins).is_empty() || easy(&logins).iter().all(|at| !short(&logins).contains(at)));
        let words = ["password123456", "qwertyuiop12", "k7#Vm!qz2@Lw9x"].map(|p| Login { password: Zeroizing::new(p.into()), ..Default::default() });
        assert_eq!(easy(&words), [0, 1]);
        // Counted in letters, not bytes.
        assert_eq!(short(&logins), [2, 5, 7]);
        assert_eq!(short(&[Login { password: Zeroizing::new("ééééééééé".into()), ..Default::default() }]), [0]);
    }
}
