//! What a click on the icon with the other button shows.

use super::{
    settings::{ICON, lit, ring, sign, white},
    *,
};

const OPTION: f32 = 42.0;
const BREAK: f32 = 13.0;

#[derive(Clone, Copy, PartialEq)]
enum Choice {
    Update,
    Open,
    Lock,
    Settings,
    Quit,
}

impl App {
    pub fn menu_page(&mut self, ui: &mut egui::Ui) {
        self.moved = false;
        if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            return self.leave();
        }
        let offer = notice::offer(&self.updates);
        // The settings are only for whoever has unlocked it.
        let unlocked = self.lock.is_some();
        let there = [(Choice::Update, offer.is_some()), (Choice::Open, true), (Choice::Lock, unlocked), (Choice::Settings, unlocked)];
        let above = there.into_iter().filter(|(_, there)| *there).map(|(choice, _)| choice);
        let (show, quit) = (format!("Open {NAME}"), format!("Quit {NAME}"));
        let mut pressed = None;
        ui.spacing_mut().item_spacing.y = 0.0;
        for choice in above.chain([Choice::Quit]) {
            if choice == Choice::Quit {
                let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), BREAK), Sense::hover());
                let dot = 1.0 / ui.ctx().pixels_per_point();
                let y = (rect.center().y / dot).floor() * dot + dot / 2.0;
                ui.painter().hline(rect.shrink2(vec2(10.0, 0.0)).x_range(), y, Stroke::new(dot, white(20.0)));
            }
            let (picture, words) = match choice {
                Choice::Update => (Glyph::Save, offer.as_deref().unwrap_or_default()),
                Choice::Open => (Glyph::Key, show.as_str()),
                Choice::Lock => (Glyph::Lock, "Lock now"),
                Choice::Settings => (Glyph::Sliders, "Settings"),
                Choice::Quit => (Glyph::Power, quit.as_str()),
            };
            let (rect, answer) = ui.allocate_exact_size(vec2(ui.available_width(), OPTION), Sense::click());
            answer.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, words));
            ui.painter().rect_filled(rect, CornerRadius::same(10), white(18.0 * lit(ui, &answer)));
            ring(ui, rect, 10, &answer, look().text);
            sign(ui.painter(), rect.left_center() + vec2(23.0, 0.0), 18.0, picture, ICON);
            ui.painter().text(rect.left_center() + vec2(48.0, 0.0), Align2::LEFT_CENTER, words, bold(14.5), look().text);
            if answer.clicked() {
                pressed = Some(choice);
            }
        }
        match pressed {
            None => {}
            Some(Choice::Update) => {
                self.updates.get();
                self.show_page(Page::News);
            }
            Some(Choice::Open) => self.leave_menu(),
            Some(Choice::Lock) => self.lock_now(),
            Some(Choice::Settings) => self.open_settings(settings::Section::General),
            Some(Choice::Quit) if self.would_lose() => {
                self.leave_menu();
                self.complain("Something in the settings isn't saved yet.");
            }
            Some(Choice::Quit) => self.quit(),
        }
    }

    /// On to the page that's under it.
    fn leave_menu(&mut self) {
        platform::left_menu();
        (self.menu, self.moved, self.fresh) = (false, true, true);
    }

    fn show_page(&mut self, page: Page) {
        platform::left_menu();
        self.go(page);
    }
}
