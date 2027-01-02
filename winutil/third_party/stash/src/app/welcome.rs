//! What the popup shows while there's nothing in it yet: the ways to begin.

use super::{
    settings::{ICON, sign},
    tiles::{over, pressable},
    *,
};
use egui::Response;

/// Between the tiles.
const GAP: f32 = 8.0;
pub const WIDE: f32 = 64.0;
const SMALL: f32 = 92.0;

fn arrow(ui: &egui::Ui, rect: Rect, answer: &Response) {
    let over = over(ui, answer);
    settings::glyph(ui.painter(), Glyph::Right, Rect::from_center_size(pos2(rect.max.x - 18.0 + over, rect.center().y), Vec2::splat(12.0)), look().quiet.lerp_to_gamma(look().text, over));
}

/// Its icon beside its two lines.
pub fn wide(ui: &egui::Ui, rect: Rect, icon: Glyph, title: &str, about: &str) -> bool {
    let answer = pressable(ui, ui.painter(), rect, title, title, true);
    sign(ui.painter(), pos2(rect.min.x + 31.0, rect.center().y), 22.0, icon, ICON);
    let left = rect.min.x + 60.0;
    line(ui.painter(), pos2(left, rect.center().y - 19.0), rect.max.x - left - 30.0, title, bold(14.5), look().text);
    line(ui.painter(), pos2(left, rect.center().y + 2.0), rect.max.x - left - 30.0, about, medium(12.5), look().quiet);
    arrow(ui, rect, &answer);
    answer.clicked()
}

/// Its icon above them.
fn small(ui: &egui::Ui, rect: Rect, icon: Glyph, title: &str, about: &str) -> bool {
    let answer = pressable(ui, ui.painter(), rect, title, title, true);
    let at = rect.min + vec2(14.0, 14.0);
    sign(ui.painter(), at + vec2(13.0, 13.0), 18.0, icon, ICON);
    line(ui.painter(), at + vec2(0.0, 35.0), rect.width() - 20.0, title, bold(13.5), look().text);
    line(ui.painter(), at + vec2(0.0, 54.0), rect.width() - 20.0, about, medium(12.0), look().quiet);
    answer.clicked()
}

impl App {
    fn smooth_empty(&mut self, ui: &mut egui::Ui, codes: bool) {
        let palette = look();
        let (icon, title, action) = if codes {
            (Glyph::Clock, "No 2FA accounts yet", "Add a code")
        } else {
            (Glyph::Key, "No passwords yet", "Add a password")
        };
        let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), 144.0), Sense::hover());
        let center = area.center().x;
        let badge = pos2(center, area.top() + 26.0);
        ui.painter().circle_filled(badge, 21.0, palette.panel.lerp_to_gamma(palette.accent, 0.14));
        settings::glyph(ui.painter(), icon, Rect::from_center_size(badge, Vec2::splat(22.0)), palette.accent);
        ui.painter().text(pos2(center, area.top() + 65.0), Align2::CENTER_CENTER, title, bold(14.0), palette.text);
        let actions = |name: &str, primary: bool| {
            let width = if primary { area.width() * 0.61 } else { area.width() * 0.39 - GAP };
            let left = if primary { area.left() } else { area.right() - width };
            let rect = Rect::from_min_size(pos2(left, area.bottom() - 40.0), vec2(width, 38.0));
            let response = ui.interact(rect, egui::Id::unique(("vault empty", name)), Sense::click());
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
            let (fill, ink) = if primary { (palette.accent, palette.on_accent) } else { (palette.card, palette.text) };
            let hover = over(ui, &response);
            ui.painter().rect_filled(rect, 14.0, fill.lerp_to_gamma(ink, hover * 0.09));
            settings::ring(ui, rect, 14, &response, palette.accent);
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, name, bold(13.0), ink);
            response.clicked()
        };
        if actions(action, true) { self.add_one(codes); }
        else if actions("Import", false) { self.open_settings(Section::Import); }
    }

    pub fn welcome(&mut self, ui: &mut egui::Ui) {
        let half = (ui.available_width() - GAP) / 2.0;
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), WIDE + GAP + SMALL), Sense::hover());
        let below = |n: f32| Rect::from_min_size(rect.min + vec2(n * (half + GAP), WIDE + GAP), vec2(half, SMALL));
        let password = wide(ui, rect.with_max_y(rect.min.y + WIDE), Glyph::Key, "Add a password", "Type one, or have one made");
        let import = small(ui, below(0.0), Glyph::Save, "Import", "From another app");
        let code = small(ui, below(1.0), Glyph::Clock, "Add a code", "Two-step sign-in");
        if password || code {
            self.add_one(code);
        } else if import {
            self.open_settings(Section::Import);
        }
    }

    /// What there is to press on a page of the popup with nothing in it.
    pub fn offers(&mut self, ui: &mut egui::Ui, codes: bool) {
        if crate::integrated() {
            return self.smooth_empty(ui, codes);
        }
        if !self.has_passwords() && self.contents.accounts.is_empty() {
            return self.welcome(ui);
        }
        let tall = if codes { WIDE } else { 2.0 * WIDE + GAP };
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), tall), Sense::hover());
        let one = rect.with_max_y(rect.min.y + WIDE);
        if codes {
            if wide(ui, one, Glyph::Clock, "Add a code", "Two-step sign-in") {
                self.add_one(true);
            }
            return;
        }
        let password = wide(ui, one, Glyph::Key, "Add a password", "Type one, or have one made");
        let import = wide(ui, one.translate(vec2(0.0, WIDE + GAP)), Glyph::Save, "Import passwords", "From another app");
        if password {
            self.add_one(false);
        } else if import {
            self.open_settings(Section::Import);
        }
    }
}
