//! Where the master password goes: a closed chest and one box. The right one opens it, a wrong one shakes it.

use super::{motion, settings::ring, sound, *};
use egui::{Id, Pos2, TextureHandle};

/// How long the chest takes to open and be gone, and a wrong password to be shaken off.
const OPENS: f32 = 0.62;
const SHAKES: f32 = 0.42;
pub const BOX: f32 = 42.0;

impl App {
    /// Asks for the master password, from the top of `rect` down. True once it has opened everything.
    pub fn door(&mut self, ui: &mut egui::Ui, rect: Rect, size: f32) -> bool {
        let ctx = ui.ctx().clone();
        self.keep_typing(ui);
        // It comes up a little, and shakes its head at a wrong one.
        let came = look::arrive(&ctx, "door", self.in_settings);
        let shaken = motion::run(&ctx, Id::unique("refused"), SHAKES);
        let aside = shaken.map_or(0.0, |at| (at * 44.0).sin() * 8.0 * (1.0 - at / SHAKES));
        let middle = pos2(rect.center().x, rect.min.y + size * 0.3);
        let picture = Rect::from_center_size(middle, vec2(size * 0.7, size * 0.6));
        let mut painter = ui.painter().clone();
        painter.multiply_opacity(came);
        chest(&painter, middle + vec2(aside * 0.4, 6.0 * (1.0 - came)), size, 1.0, 0.0);
        self.door_at = Some((middle, size));
        if !self.why_locked.is_empty() {
            ui.interact(picture, Id::unique("why locked"), Sense::hover()).on_hover_text(&self.why_locked);
        }

        let spot = Rect::from_min_size(pos2(rect.min.x, rect.min.y + size * 0.6 + 20.0), vec2(rect.width(), BOX)).translate(vec2(aside, 0.0));
        let red = shaken.map_or(0.0, |at| 1.0 - at / SHAKES);
        let wanted = self.password_box(ui, spot, "Master password", "Unlock", red);

        ui.advance_cursor_after_rect(Rect::from_min_max(rect.min, pos2(rect.max.x, spot.max.y)));
        if !self.problem.is_empty() {
            let text = egui::text::LayoutJob { halign: egui::Align::Center, ..egui::text::LayoutJob::simple(self.problem.clone(), medium(12.5), ERROR, rect.width()) };
            let text = ui.painter().layout_job(text);
            let (under, _) = ui.allocate_exact_size(vec2(rect.width(), text.size().y + 14.0), Sense::hover());
            ui.painter().galley(pos2(rect.center().x, under.min.y + 9.0), text, ERROR);
        }
        if self.moved || !wanted {
            return false;
        }
        if self.unlock() {
            sound::play(Sound::Open);
            if self.in_settings {
                motion::begin(&ctx, Id::unique("opened"));
            }
            return true;
        }
        sound::play(Sound::Wrong);
        motion::begin(&ctx, Id::unique("refused"));
        false
    }

    /// A box for a password, with the button that sends it off inside. True when it's to be tried.
    pub fn password_box(&mut self, ui: &mut egui::Ui, spot: Rect, hint: &str, said: &str, red: f32) -> bool {
        let ctx = ui.ctx().clone();
        let ready = motion::turn(&ctx, Id::unique("door ready"), !self.first.is_empty(), motion::QUICK);
        ui.painter().rect_filled(spot, CornerRadius::same(12), look().panel.lerp_to_gamma(Color32::WHITE, 0.08));
        ui.painter().rect_stroke(spot, CornerRadius::same(12), Stroke::new(1.0, Color32::from_white_alpha(18).lerp_to_gamma(ERROR, red)), egui::StrokeKind::Inside);
        let hint = RichText::new(hint).font(medium(14.0)).color(look().quiet);
        let room = Rect::from_min_max(spot.min + vec2(15.0, 0.0), spot.max - vec2(46.0, 0.0));
        let id = Id::unique("door box");
        // Before the box looks at what's typed: after a rest, the first letters come along with the first picture.
        if std::mem::take(&mut self.fresh) {
            ui.memory_mut(|m| m.request_focus(id));
        }
        let password = ui.put(room, egui::TextEdit::singleline(&mut *self.first).id(id).password(true).frame(egui::Frame::NONE).font(medium(14.0)).hint_text(hint).align(Align2::LEFT_CENTER));
        let enter = ui.input(|i| i.key_pressed(Key::Enter)) && password.lost_focus();

        let round = Rect::from_center_size(pos2(spot.max.x - 22.0, spot.center().y), Vec2::splat(28.0));
        let go = ui.interact(round, Id::unique("door button"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        go.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, said));
        let down = motion::turn(&ctx, go.id.with("down"), go.is_pointer_button_down_on(), 0.08);
        ui.painter().circle_filled(round.center(), 14.0 - down, look().panel.lerp_to_gamma(Color32::WHITE, 0.14).lerp_to_gamma(look().text, ready));
        ring(ui, round, 14, &go, look().text);
        // The arrow moves up to the edge once there's something to send off.
        let ink = look().quiet.lerp_to_gamma(look().panel, ready);
        let tip = round.center() + vec2(4.0 + ready, 0.0);
        let pen = Stroke::new(1.9, ink);
        ui.painter().line_segment([tip - vec2(9.5 + ready, 0.0), tip], pen);
        ui.painter().line(vec![tip + vec2(-4.4, -4.4), tip, tip + vec2(-4.4, 4.4)], pen);
        go.clicked() || enter
    }

    /// The chest opens over what was locked, which is already there and can be used.
    pub fn door_opens(&self, ui: &egui::Ui, pane: Rect) {
        let (Some(at), Some((middle, size))) = (motion::run(ui.ctx(), Id::unique("opened"), OPENS), self.door_at) else { return };
        let gone = motion::ease((at - 0.26) / (OPENS - 0.26));
        // The second half of a double click is still for the chest, not for what's under it.
        if at < 0.4 {
            ui.interact(pane, Id::unique("still opening"), Sense::click());
        }
        let mut painter = ui.painter().with_clip_rect(pane);
        painter.multiply_opacity(1.0 - gone);
        painter.rect_filled(pane, CornerRadius::ZERO, look().panel);
        // The chest is gone before what comes out of it is all there.
        painter.multiply_opacity((1.0 - gone).powi(2));
        chest(&painter, middle, size, 1.0 + 0.10 * gone, motion::ease(at / 0.34));
    }
}

/// The chest of the app's own picture, on a grid of 64 by 64. `open` is how far its lid is up. While it grows it's the same
/// picture made larger, as drawing it afresh for every frame takes too long.
pub fn chest(painter: &egui::Painter, middle: Pos2, size: f32, grown: f32, open: f32) {
    let pixels = (size * painter.ctx().pixels_per_point()).round().max(16.0);
    let size = size * grown;
    let [lid, body, latch] = parts(painter.ctx(), pixels as usize);
    let k = size / 64.0;
    if open > 0.0 {
        // What's in it shines.
        let heart = middle + vec2(0.0, -2.0) * k;
        for i in 0..14 {
            let far = 1.0 - i as f32 / 14.0;
            painter.add(egui::epaint::EllipseShape::filled(heart, vec2(27.0, 13.0) * k * far, AMBER.gamma_multiply(0.055 * open)));
        }
    }
    let piece = |picture: &TextureHandle, turn: f32, up: f32, ink: Color32| {
        // The lid is hinged at its left end.
        let hinge = middle + vec2(-21.0, -2.5) * k;
        let turn = egui::emath::Rot2::from_angle(turn);
        let half = size / 2.0;
        let mut mesh = egui::Mesh::with_texture(picture.id());
        for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            let pos = hinge + turn * (middle + vec2(x, y) * half - hinge) - vec2(0.0, up * k);
            mesh.vertices.push(egui::epaint::Vertex { pos, uv: pos2((x + 1.0) / 2.0, (y + 1.0) / 2.0), color: ink });
        }
        mesh.indices = vec![0, 1, 2, 0, 2, 3];
        painter.add(egui::Shape::mesh(mesh));
    };
    let (turn, up) = (-0.20 * open, 3.0 * open);
    piece(&body, 0.0, 0.0, look().text);
    piece(&lid, turn, up, look().text);
    piece(&latch, turn, up, AMBER);
}

/// The lid, what's under it and the latch, drawn once for each size.
fn parts(ctx: &egui::Context, across: usize) -> [TextureHandle; 3] {
    let id = Id::unique(("chest", across));
    if let Some(kept) = ctx.data(|d| d.get_temp::<[TextureHandle; 3]>(id)) {
        return kept;
    }
    let near = |x: f32, y: f32, to: (f32, f32), far: f32| (x - to.0).hypot(y - to.1) <= far;
    let lid = move |x: f32, y: f32| {
        let corner = if x < 23.0 { near(x, y, (23.0, 25.0), 12.0) } else { x <= 41.0 || near(x, y, (41.0, 25.0), 12.0) };
        (11.0..=53.0).contains(&x) && (13.0..=29.5).contains(&y) && (y >= 25.0 || corner) && !near(x, y, (32.0, 29.5), 7.0)
    };
    let body = move |x: f32, y: f32| {
        let corner = if x < 15.5 { near(x, y, (15.5, 46.5), 4.5) } else { x <= 48.5 || near(x, y, (48.5, 46.5), 4.5) };
        let hole = (x - 32.0).abs() <= 7.0 && y <= 36.5 || near(x, y, (32.0, 36.5), 7.0);
        (11.0..=53.0).contains(&x) && (33.5..=51.0).contains(&y) && (y <= 46.5 || corner) && !hole
    };
    let latch = move |x: f32, y: f32| near(x, y, (32.0, y.clamp(29.8, 36.2)), 3.8);
    let shapes: [&dyn Fn(f32, f32) -> bool; 3] = [&lid, &body, &latch];
    const FINE: usize = 5;
    let made = shapes.map(|within| {
        let k = 64.0 / (across * FINE) as f32;
        let alpha = (0..across * across).map(|i| {
            let (x, y) = (i % across * FINE, i / across * FINE);
            let hits = (0..FINE * FINE).filter(|j| within(((x + j % FINE) as f32 + 0.5) * k, ((y + j / FINE) as f32 + 0.5) * k)).count();
            Color32::from_white_alpha((hits * 255 / (FINE * FINE)) as u8)
        });
        let picture = egui::ColorImage::new([across; 2], alpha.collect());
        ctx.load_texture("chest", picture, egui::TextureOptions::LINEAR)
    });
    ctx.data_mut(|d| d.insert_temp(id, made.clone()));
    made
}
