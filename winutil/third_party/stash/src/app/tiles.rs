//! Someone's username, password and code, each on a tile of its own. Pressing one copies it.

use super::{
    browse::Part,
    look::{self, FAINT, Sign},
    popup::{WIDE, sized_boxes},
    settings::{surface_color, ring},
    *,
};
use egui::{Id, Painter, Pos2, Response};

const TALL: f32 = 66.0;
const BETWEEN: f32 = 9.0;
const PAD: f32 = 14.0;
/// How much larger the code is than in the popup.
const GROWN: f32 = 1.55;

/// What was pressed on them.
pub enum Press {
    Copy(Part),
    /// Show the password, or cover it again.
    Peek,
    AddCode,
}

/// The same for the page about a code.
pub enum CodePress {
    /// Whose it is.
    Copy,
    Match,
    Qr,
}

/// It leads somewhere.
fn arrow(ui: &egui::Ui, spot: Rect, over: f32) {
    settings::glyph(ui.painter(), Glyph::Right, Rect::from_center_size(pos2(spot.max.x - 18.0 + over, spot.min.y + 19.0), Vec2::splat(12.0)), look().quiet.lerp_to_gamma(look().text, over));
}

/// What a QR code looks like from afar.
fn qr(painter: &Painter, spot: Rect, ink: Color32) {
    let k = spot.width() / 11.0;
    let cell = |x: f32, y: f32, w: f32, h: f32| Rect::from_min_size(spot.min + vec2(x, y) * k, vec2(w, h) * k);
    for (x, y) in [(0.0, 0.0), (7.0, 0.0), (0.0, 7.0)] {
        painter.rect_stroke(cell(x, y, 4.0, 4.0).shrink(0.5 * k), 0.9 * k, Stroke::new(0.95 * k, ink), egui::StrokeKind::Middle);
        painter.rect_filled(cell(x + 1.55, y + 1.55, 0.9, 0.9), 0.2 * k, ink);
    }
    for (x, y) in [(5.0, 0.0), (5.0, 2.0), (5.0, 4.0), (0.0, 5.0), (2.0, 5.0), (7.0, 5.0), (9.0, 5.0), (5.0, 7.0), (7.0, 7.0), (10.0, 7.0), (8.5, 8.5), (5.0, 9.0), (7.0, 10.0), (10.0, 10.0)] {
        painter.rect_filled(cell(x, y, 1.0, 1.0), 0.2 * k, ink);
    }
}

impl App {
    pub fn tiles(&mut self, ui: &mut egui::Ui, login: &Login, code: Option<&Account>) -> Option<Press> {
        let wide = ui.available_width();
        let half = (wide - BETWEEN) / 2.0;
        let (who, secret) = (!login.username.is_empty(), !login.password.is_empty());
        // As short as in the lists. Copying still gives all of it.
        let shown = self.shortened(&login.username);
        let font = [15.0, 13.5].map(bold).into_iter().find(|font| ui.painter().layout_no_wrap(shown.to_owned(), font.clone(), FAINT).size().x <= half - 2.0 * PAD);
        // A long address needs the whole width, and the password goes under it.
        let stacked = !(who && secret) || font.is_none();
        let open = motion::turn(ui.ctx(), Id::unique("password open"), self.peek && secret, motion::SMOOTH);
        let written = look::letters_tall(ui.painter(), &login.password, wide - 2.0 * PAD);
        let grown = (written - 21.0) * open;
        let mut pressed = None;

        // When it's shown, the password first makes way for the username and then takes the whole width under it.
        let beside = who && secret && !stacked;
        let (down, out) = ((open * 2.0).min(1.0), (open * 2.0 - 1.0).max(0.0));
        let below = if beside { (TALL + BETWEEN) * down } else if stacked && who && secret { TALL + BETWEEN } else { 0.0 };
        let tall = if who || secret { TALL + grown + below } else { 0.0 };
        let (rect, _) = ui.allocate_exact_size(vec2(wide, tall), Sense::hover());
        if who {
            let right = if stacked { rect.max.x } else { rect.min.x + half + (half + BETWEEN) * out };
            let spot = Rect::from_min_max(rect.min, pos2(right, rect.min.y + TALL));
            let answer = self.tile(ui, ui.painter(), spot, "Username", Part::User, 0.0, true);
            line(ui.painter(), spot.min + vec2(PAD, 34.0), spot.width() - 2.0 * PAD, shown, font.unwrap_or(bold(15.0)), look().text);
            if answer.clicked() {
                pressed = Some(Press::Copy(Part::User));
            }
        }
        if secret {
            let left = if beside { rect.min.x + (half + BETWEEN) * (1.0 - out) } else { rect.min.x };
            let spot = Rect::from_min_max(pos2(left, rect.max.y - TALL - grown), rect.max);
            let painter = ui.painter().clone();
            let answer = self.tile(ui, &painter, spot, "Password", Part::Password, 25.0, true);
            let at = spot.min + vec2(PAD, 32.0);
            if open < 1.0 {
                dots(&painter, at + vec2(0.0, 11.0), (1.0 - 2.0 * open).max(0.0));
            }
            if open > 0.5 && self.peek {
                let mut painter = painter.with_clip_rect(spot.intersect(painter.clip_rect()));
                painter.multiply_opacity(2.0 * open - 1.0);
                look::letters(&painter, at, wide - 2.0 * PAD, &login.password);
            }
            if look::eye(ui, pos2(spot.max.x - 22.0, spot.min.y + 19.0), "peek", self.peek) {
                pressed = Some(Press::Peek);
            } else if answer.clicked() {
                pressed = Some(Press::Copy(Part::Password));
            }
        }
        if tall > 0.0 {
            ui.add_space(BETWEEN);
        }
        let (rect, _) = ui.allocate_exact_size(vec2(wide, if code.is_some() { TALL } else { 46.0 }), Sense::hover());
        match code {
            Some(account) => {
                if self.code_tile(ui, rect, account) {
                    pressed = Some(Press::Copy(Part::Code));
                }
            }
            None => {
                let answer = pressable(ui, ui.painter(), rect, "Code", "Add a code", true);
                let ink = look().quiet.lerp_to_gamma(look().text, over(ui, &answer));
                ui.painter().text(rect.left_center() + vec2(PAD, 0.0), Align2::LEFT_CENTER, "Add a code", medium(13.5), ink);
                look::sign(ui.painter(), Sign::Plus, Rect::from_center_size(rect.right_center() - vec2(20.0, 0.0), Vec2::splat(16.0)), ink, 0.0);
                if answer.clicked() {
                    pressed = Some(Press::AddCode);
                }
            }
        }
        pressed
    }

    /// The code on its own page: large, with how long it lasts under it. True when it's pressed.
    pub fn whole_code(&self, ui: &mut egui::Ui, account: &Account) -> bool {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 104.0), Sense::hover());
        let answer = pressable(ui, ui.painter(), rect, "Code", "Copy the code", true);
        let middle = pos2(rect.center().x, rect.min.y + 44.0);
        let said = if let Some(left) = popup::left(account) {
            popup::large_boxes(ui.painter(), middle, account, self.settings.hide_codes && !answer.hovered());
            self.wait_for_seconds(ui, account);
            format!("{left} second{}", if left == 1 { "" } else { "s" })
        } else {
            ui.painter().text(middle, Align2::CENTER_CENTER, "Copy the next code", bold(17.0), look().text);
            "Each one works once".to_owned()
        };
        look::said_or_copied(ui.painter(), pos2(middle.x, rect.max.y - 20.0), &said, Id::unique("code copied"), self.was_copied(Part::Code));
        answer.clicked()
    }

    /// Whose code it is, what it goes with and its QR code, as tiles under it.
    pub fn code_tiles(&mut self, ui: &mut egui::Ui, row: &Row) -> Option<CodePress> {
        let mut pressed = None;
        let (who, unlocked) = (!row.user.is_empty(), self.passwords.is_some());
        let login = self.its_login(row).cloned();
        if who || unlocked {
            ui.add_space(BETWEEN);
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), TALL), Sense::hover());
            let half = (rect.width() - BETWEEN) / 2.0;
            if who {
                let spot = if unlocked { rect.with_max_x(rect.min.x + half) } else { rect };
                let answer = self.tile(ui, ui.painter(), spot, "Account", Part::User, 0.0, true);
                line(ui.painter(), spot.min + vec2(PAD, 34.0), spot.width() - 2.0 * PAD, self.shortened(&row.user), bold(if unlocked { 14.0 } else { 15.0 }), look().text);
                if answer.clicked() {
                    pressed = Some(CodePress::Copy);
                }
            }
            if unlocked {
                let spot = if who { rect.with_min_x(rect.max.x - half) } else { rect };
                let answer = pressable(ui, ui.painter(), spot, "Goes with", "Change what it goes with", true);
                ui.painter().text(spot.min + vec2(PAD, 19.0), Align2::LEFT_CENTER, "Goes with", medium(12.5), look().quiet);
                arrow(ui, spot, over(ui, &answer));
                let mut x = spot.min.x + PAD;
                if let Some(login) = &login {
                    let picture = rows::login_icon(login, &login.title).and_then(|icon| self.picture(ui.ctx(), icon));
                    settings::logo(ui.painter(), Rect::from_center_size(pos2(x + 9.0, spot.min.y + 43.0), Vec2::splat(18.0)), picture.as_ref(), &login.title);
                    x += 26.0;
                }
                let (text, ink) = login.as_ref().map_or(("Nothing yet", look().quiet), |login| (login.title.as_str(), look().text));
                line(ui.painter(), pos2(x, spot.min.y + 34.0), spot.max.x - x - PAD, text, bold(14.0), ink);
                if answer.clicked() {
                    pressed = Some(CodePress::Match);
                }
            }
        }
        ui.add_space(BETWEEN);
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), TALL), Sense::hover());
        let answer = pressable(ui, ui.painter(), rect, "QR code", "Show the QR code", true);
        let over = over(ui, &answer);
        qr(ui.painter(), Rect::from_center_size(pos2(rect.min.x + 33.0, rect.center().y), Vec2::splat(34.0)), look().quiet.lerp_to_gamma(look().text, 0.35 + 0.65 * over));
        line(ui.painter(), rect.min + vec2(64.0, 14.0), 260.0, "QR code", bold(14.0), look().text);
        line(ui.painter(), rect.min + vec2(64.0, 34.0), 260.0, "Add it to your phone", medium(13.0), look().quiet);
        arrow(ui, Rect::from_center_size(rect.center(), vec2(rect.width(), 38.0)), over);
        if answer.clicked() {
            pressed = Some(CodePress::Qr);
        }
        pressed
    }

    fn code_tile(&self, ui: &egui::Ui, rect: Rect, account: &Account) -> bool {
        let answer = self.tile(ui, ui.painter(), rect, "Code", Part::Code, rect.width() - 80.0, true);
        let covered = self.settings.hide_codes && !answer.hovered();
        self.wait_for_seconds(ui, account);
        let said = match popup::left(account) {
            Some(1) => "1 second".to_owned(),
            Some(left) => format!("{left} seconds"),
            None => "Works once".to_owned(),
        };
        ui.painter().text(rect.min + vec2(PAD, 43.0), Align2::LEFT_CENTER, said, medium(13.0), FAINT);
        let end = rect.right_center() - vec2(PAD, 0.0);
        if matches!(account.kind, Kind::Counter { .. }) {
            ui.painter().text(end, Align2::RIGHT_CENTER, "Copy the next one", bold(14.5), look().text);
        } else {
            sized_boxes(ui.painter(), end, account, covered, GROWN);
        }
        answer.clicked()
    }

    /// The tile itself and what it's called. The sign for copying is only there under the mouse, `keep` from the right.
    #[allow(clippy::too_many_arguments)]
    fn tile(&self, ui: &egui::Ui, painter: &Painter, rect: Rect, label: &str, part: Part, keep: f32, ready: bool) -> Response {
        let answer = pressable(ui, painter, rect, label, &format!("Copy the {}", label.to_lowercase()), ready);
        painter.text(rect.min + vec2(PAD, 19.0), Align2::LEFT_CENTER, label, medium(12.5), look().quiet);
        let done = self.was_copied(part);
        let near = motion::turn(ui.ctx(), Id::unique(("near", label)), done || (ready && (answer.hovered() || answer.has_focus())), motion::QUICK);
        if near > 0.0 {
            let mut painter = painter.clone();
            painter.multiply_opacity(near);
            look::copy_mark(ui.ctx(), &painter, pos2(rect.max.x - 20.0 - keep, rect.min.y + 19.0), label, done);
        }
        answer
    }
}

impl App {
    /// A tile with words to copy, as tall as they need.
    pub fn text_tile(&self, ui: &mut egui::Ui, label: &str, part: Part, text: &str, ink: Color32) -> bool {
        ui.add_space(BETWEEN);
        let text = ui.painter().layout(text.to_owned(), medium(13.5), ink, ui.available_width() - 2.0 * PAD);
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), text.size().y + 46.0), Sense::hover());
        let answer = self.tile(ui, ui.painter(), rect, label, part, 0.0, true);
        ui.painter().galley(rect.min + vec2(PAD, 33.0), text, ink);
        answer.clicked()
    }
}

pub fn over(ui: &egui::Ui, answer: &Response) -> f32 {
    motion::turn(ui.ctx(), answer.id.with("over"), answer.hovered() || answer.has_focus(), motion::QUICK)
}

pub fn pressable(ui: &egui::Ui, painter: &Painter, rect: Rect, id: &str, said: &str, ready: bool) -> Response {
    let answer = ui.interact(rect, Id::unique(("tile", id)), if ready { Sense::click() } else { Sense::hover() });
    if ready {
        answer.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, said));
    }
    let down = motion::turn(ui.ctx(), answer.id.with("down"), answer.is_pointer_button_down_on(), 0.08);
    let spot = rect.shrink(down * 1.5);
    painter.rect_filled(spot, CornerRadius::same(13), surface_color().lerp_to_gamma(Color32::WHITE, 0.055 * over(ui, &answer)));
    ring(ui, spot, 13, &answer, look().text);
    if ready { answer.on_hover_cursor(egui::CursorIcon::PointingHand) } else { answer }
}

/// A password that isn't shown. Always as many, so its length isn't given away.
pub fn dots(painter: &Painter, at: Pos2, seen: f32) {
    for i in 0..8 {
        painter.circle_filled(at + vec2(3.0 + 11.5 * i as f32, 0.0), 2.7, look().text.gamma_multiply(seen));
    }
}

const _: () = assert!(WIDE * GROWN < 200.0);
