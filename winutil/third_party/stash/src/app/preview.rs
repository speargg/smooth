//! A piece of the popup inside the settings, drawn by the same code, so that it shows what an option does right away.

use super::{
    popup::{BETWEEN_TILES, CODE_FOR, Pose, ROUND, TILE, draw_code, draw_row, draw_tile, due, raise},
    settings::{surface_color, SHADOW, white},
    *,
};
use std::sync::OnceLock;

/// Three made-up logins, the last of them the one used most, and the code that goes with one.
struct Sample {
    rows: Vec<Row>,
    code: Account,
}

const PADDING: f32 = 10.0;
const GAP: f32 = 8.0;

fn sample() -> Option<&'static Sample> {
    static SAMPLE: OnceLock<Option<Sample>> = OnceLock::new();
    let make = || {
        let login = |name: &str| Login { id: name.into(), title: name.into(), username: "sam@gmail.com".into(), ..Default::default() };
        let code = Account::from_key("GitHub", "sam@gmail.com", "GEZDGNBVGY3TQOJQ").ok()?;
        let rows = rows::build(&[login("Spotify"), login("GitHub"), login("Netflix")], std::slice::from_ref(&code), &Default::default(), &[("Spotify".to_owned(), 2), ("GitHub".to_owned(), 1)].into());
        Some(Sample { rows, code })
    };
    SAMPLE.get_or_init(make).as_ref()
}

impl App {
    /// The passwords as a list or as tiles, and a code under them.
    pub fn preview(&mut self, ui: &mut egui::Ui) {
        let Some(sample) = sample() else { return };
        let ctx = ui.ctx().clone();
        let mut order: Vec<&Row> = sample.rows.iter().collect();
        if self.settings.order == Order::Name {
            order.sort_by_key(|row| &row.name);
        }
        let tiles = motion::turn(&ctx, egui::Id::unique("sample tiles"), self.settings.tiles, motion::SMOOTH);
        let high = |as_tiles: bool| if as_tiles { TILE } else { order.len() as f32 * ROW };
        let list = motion::near(&ctx, high(false) + (high(true) - high(false)) * tiles);
        let tall = list + GAP + CODE_FOR + 2.0 * PADDING;
        // As high for either, or the options under it would move away from the pointer.
        let highest = tall - list + high(false).max(high(true));
        let (desk, _) = ui.allocate_exact_size(vec2(ui.available_width(), highest + 32.0), Sense::hover());
        backdrop(ui.painter(), desk);
        let panel = Rect::from_center_size(desk.center(), vec2(WIDTH, tall));
        let panel = panel.translate(vec2(motion::near(&ctx, panel.min.x) - panel.min.x, 0.0));
        ui.painter().add(SHADOW.as_shape(panel, CornerRadius::same(12)));
        ui.painter().rect(panel, CornerRadius::same(12), look().panel, Stroke::new(1.0, white(26.0)), egui::StrokeKind::Outside);

        let start = panel.min + Vec2::splat(PADDING);
        let wide = WIDTH - 2.0 * PADDING;
        let across = (wide - 2.0 * BETWEEN_TILES) / 3.0;
        let showing = self.settings.tiles;
        let spot = |place: f32| if showing {
            Rect::from_min_size(start + vec2(place * (across + BETWEEN_TILES), 0.0), vec2(across, TILE))
        } else {
            Rect::from_min_size(start + vec2(0.0, motion::near(&ctx, place * ROW)), vec2(wide, ROW))
        };
        // It answers to the pointer as the popup would, except that there's nothing to copy.
        let pointed = (0..order.len()).find(|at| ui.rect_contains_pointer(spot(*at as f32)));
        let mut painter = ui.painter().with_clip_rect(Rect::from_min_size(start, vec2(wide, list)).intersect(ui.clip_rect()));
        // One makes way before the other comes.
        painter.multiply_opacity((2.0 * tiles - 1.0).abs());
        let showing_yet = (tiles > 0.5) == showing;
        if !showing || !showing_yet {
            painter.rect_filled(Rect::from_min_size(start, vec2(wide, list)), CornerRadius::same(ROUND), surface_color());
        }
        for (at, row) in order.into_iter().enumerate().filter(|_| showing_yet) {
            let place = motion::follow(&ctx, egui::Id::unique(("sample", &row.name)), at as f32, motion::SMOOTH);
            let mut painter = painter.clone();
            // When they change places, the one going down lets the other pass.
            painter.multiply_opacity(if at > 0 { (1.0 - 1.6 * (place - place.round()).abs()).max(0.0) } else { 1.0 });
            let lit = motion::turn(&ctx, egui::Id::unique(("lit sample", &row.name)), pointed.unwrap_or(0) == at, motion::QUICK);
            let pose = Pose { rect: spot(place), lit, over: 0.0, copied: false };
            let picture = row.icon.and_then(|icon| self.picture(&ctx, icon));
            if showing {
                draw_tile(&painter, row, &pose, picture.as_ref(), "");
            } else {
                raise(&painter, pose.rect, (at == 0, at == 2), lit);
                draw_row(&painter, row, &pose, picture.as_ref(), if self.settings.few_names { "" } else { self.under(row) });
            }
        }

        let Some(row) = sample.rows.iter().find(|row| row.code.is_some()) else { return };
        let rect = Rect::from_min_size(start + vec2(0.0, list + GAP), vec2(wide, CODE_FOR));
        let over = ui.rect_contains_pointer(rect);
        let pose = Pose { rect, lit: motion::turn(&ctx, egui::Id::unique("lit sample code"), over, motion::QUICK), over: 0.0, copied: false };
        let (picture, colour) = (row.icon.and_then(|icon| self.picture(&ctx, icon)), self.logo_colour(row));
        draw_code(ui.painter(), row, &pose, picture.as_ref(), colour, &sample.code, self.settings.hide_codes && !over, if self.settings.few_names { "" } else { self.under(row) });
        if self.window.visible() && ui.is_rect_visible(panel) {
            ui.ctx().request_repaint_after(due(&sample.code));
        }
    }
}

/// Something like a desktop for it to stand on.
fn backdrop(painter: &egui::Painter, rect: Rect) {
    shaded(painter, rect, Color32::from_rgb(0x3A, 0x54, 0x50), Color32::from_rgb(0x1F, 0x2B, 0x32));
}

/// A card that goes from one colour in its top left corner to another.
pub fn shaded(painter: &egui::Painter, rect: Rect, light: Color32, dark: Color32) {
    let shade = |at: egui::Pos2| light.lerp_to_gamma(dark, ((at.x - rect.min.x) / rect.width() * 0.6 + (at.y - rect.min.y) / rect.height() * 0.4).clamp(0.0, 1.0));
    let mut edge = Vec::new();
    egui::epaint::tessellator::path::rounded_rectangle(&mut edge, egui::epaint::RoundedRect::new(rect, 14.0));
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.center(), shade(rect.center()));
    for (i, at) in edge.iter().enumerate() {
        mesh.colored_vertex(*at, shade(*at));
        mesh.add_triangle(0, i as u32 + 1, (i as u32 + 1) % edge.len() as u32 + 1);
    }
    painter.add(mesh);
    // A mesh has no soft edge of its own.
    painter.rect_stroke(rect, CornerRadius::same(14), Stroke::new(1.0, white(20.0)), egui::StrokeKind::Middle);
}
