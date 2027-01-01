//! The menu to pick an icon from: a few plain ones in any colour, and every logo there is.

use super::{look::{self, BLUE}, mine::Change, motion, settings::{glyph, tone}, *};
use egui::{Id, Pos2, Response};
use stash::{groups::COLOURS, signs};

const WIDE: f32 = 386.0;
const PAD: f32 = 12.0;
const ACROSS: usize = 9;
const CELL: f32 = (WIDE - 2.0 * PAD) / ACROSS as f32;
const TITLE: f32 = 32.0;
/// Pictures are unpacked as they come into view, but no more than this many at a time, so scrolling stays smooth.
const AT_ONCE: usize = 28;

/// The logos most people have something for. They come first, after the ones in use here.
const COMMON: [&str; 44] = [
    "google", "gmail", "youtube", "apple", "microsoft", "outlook", "amazon", "facebook", "instagram", "whatsapp", "tiktok", "x", "reddit", "discord", "telegram", "snapchat",
    "linkedin", "pinterest", "twitch", "steam", "epicgames", "playstation", "xbox", "nintendo", "roblox", "netflix", "spotify", "disneyplus", "paypal", "ebay", "uber", "airbnb",
    "github", "gitlab", "cloudflare", "dropbox", "notion", "slack", "zoom", "adobe", "canva", "openai", "claude", "proton",
];

/// How tall the place to add the first one is.
const STRIP: f32 = 66.0;
/// Stands for the place to add one, among the icons.
const ADD: u16 = u16::MAX - 1;

#[derive(Clone, Copy, PartialEq)]
enum Part {
    Own,
    Plain,
    Logos,
}

/// What was done to an icon.
enum Hit {
    Not,
    Take,
    /// One of someone's own: what it goes with, or that it goes.
    Change,
}

pub struct Picker {
    /// Someone's own.
    own: Vec<u16>,
    /// The one of them that's being changed.
    pub change: Option<Change>,
    /// What went wrong with the last picture.
    pub trouble: String,
    /// What the icon is for, which a new one is named after.
    pub name: String,
    /// One that was just added is taken right away.
    pub added: Option<String>,
    query: String,
    /// What was looked for last, and what that gave.
    asked: Option<String>,
    plain: Vec<usize>,
    logos: Vec<u16>,
    /// Which colour the plain ones are shown in, or each in its own.
    colour: Option<usize>,
    /// Which one the arrow keys have got to, counted through the plain ones and then the logos.
    at: Option<usize>,
    /// When it was opened. Each time starts at the top.
    opened: u64,
    /// How much room everything in it wants.
    pub tall: f32,
    /// Just opened, so the cursor goes to its box and what's behind it isn't pressed.
    fresh: bool,
}

impl Picker {
    /// There are others now, so what was found before doesn't count.
    pub fn renew(&mut self) {
        (self.asked, self.at, self.fresh) = (None, None, true);
    }
}

impl App {
    /// The icon at the top of a form. Pressing it opens the menu, which hangs under it.
    pub fn icon_button(&mut self, ui: &mut egui::Ui, spot: Rect, auto: Option<u16>, chosen: &mut Option<String>, name: &str) {
        let icon = chosen.as_deref().and_then(icons::chosen).or(auto);
        let picture = icon.and_then(|icon| self.picture(ui.ctx(), icon));
        let answer = ui.interact(spot.expand(3.0), Id::unique("icon"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        answer.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Change the icon"));
        let over = motion::turn(ui.ctx(), answer.id.with("over"), answer.hovered() || answer.has_focus() || self.picker.is_some(), motion::QUICK);
        let down = motion::turn(ui.ctx(), answer.id.with("down"), answer.is_pointer_button_down_on(), 0.08);
        let here = look::arrive(ui.ctx(), "logo", icon);
        let mut painter = ui.painter().clone();
        painter.multiply_opacity(here);
        let shown = Rect::from_center_size(spot.center(), spot.size() * (0.86 + 0.14 * here) - Vec2::splat(2.0 * down));
        if picture.is_none() && name.trim().is_empty() {
            look::no_picture(&painter, shown, look().quiet.lerp_to_gamma(look().text, over));
        } else {
            look::big_logo(&painter, shown, picture.as_ref(), name);
        }
        // A small pencil says it can be changed.
        let mark = spot.max - Vec2::splat(3.0);
        ui.painter().circle_filled(mark, 10.5, look().panel);
        ui.painter().circle_filled(mark, 8.5, look().panel.lerp_to_gamma(Color32::WHITE, 0.17).lerp_to_gamma(BLUE, over));
        look::pencil(ui.painter(), mark, look().text);
        ring(ui, spot.expand(4.0), &answer);

        if answer.clicked() {
            self.picker = if self.picker.is_some() { None } else { Some(Picker { own: Vec::new(), change: None, trouble: String::new(), name: String::new(), added: None, query: String::new(), asked: None, plain: Vec::new(), logos: Vec::new(), colour: None, at: None, opened: ui.ctx().cumulative_frame_nr(), tall: f32::MAX, fresh: true }) };
            motion::put(ui.ctx(), Id::unique("picker comes"), 0.0);
        }
        if let Some(menu) = &mut self.picker {
            menu.name = name.trim().to_owned();
        }
        self.pick_icon(ui, spot, icon, chosen);
    }

    fn pick_icon(&mut self, ui: &egui::Ui, under: Rect, now: Option<u16>, chosen: &mut Option<String>) {
        let Some(mut menu) = self.picker.take() else { return };
        let window = ui.ctx().content_rect();
        let top = under.max.y + 14.0;
        // Only as tall as it has to be, when there's little left to pick from.
        let most = (window.max.y - top - 14.0).clamp(140.0, 430.0);
        let id = Id::unique("picker tall");
        if menu.fresh {
            motion::put(ui.ctx(), id, most);
        }
        let size = vec2(WIDE, motion::near(ui.ctx(), motion::follow(ui.ctx(), id, menu.tall.clamp(140.0, most), motion::QUICK)));
        let left = (under.min.x - 6.0).min(window.max.x - WIDE - 14.0);
        let come = motion::follow(ui.ctx(), Id::unique("picker comes"), 1.0, motion::QUICK);
        let at = pos2(left, motion::near(ui.ctx(), top - 8.0 * (1.0 - come)));
        let mut taken = menu.added.take().and_then(|kept| icons::chosen(&kept)).map(Some);
        // Whatever is behind the menu isn't pressed by the click that closes it.
        let behind = egui::Area::new(Id::unique("behind the picker")).order(egui::Order::Middle).fixed_pos(window.min).constrain(false).fade_in(false).show(ui.ctx(), |ui| ui.allocate_exact_size(window.size(), Sense::click()).1).inner;
        egui::Area::new(Id::unique("picker")).order(egui::Order::Foreground).fixed_pos(at).constrain(false).fade_in(false).show(ui.ctx(), |ui| {
            let (rect, _) = ui.allocate_exact_size(size, Sense::click());
            ui.set_opacity(come);
            // A small tip points at what it's about.
            let tip = pos2(under.center().x, rect.min.y);
            let fill = Color32::from_rgb(0x26, 0x29, 0x2C);
            let edge = Stroke::new(1.0, Color32::from_white_alpha(26));
            ui.painter().add(egui::Shadow { offset: [0, 10], blur: 30, spread: 0, color: Color32::from_black_alpha(140) }.as_shape(rect, CornerRadius::same(14)));
            ui.painter().rect(rect, CornerRadius::same(14), fill, edge, egui::StrokeKind::Inside);
            ui.painter().add(egui::Shape::convex_polygon(vec![tip + vec2(-8.0, 1.0), tip + vec2(0.0, -7.0), tip + vec2(8.0, 1.0)], fill, Stroke::NONE));
            ui.painter().line(vec![tip + vec2(-8.0, 0.5), tip + vec2(0.0, -7.0), tip + vec2(8.0, 0.5)], edge);
            if menu.change.is_some() {
                self.change_own(ui, rect, &mut menu);
            } else {
                taken = taken.or(self.pages_of_icons(ui, rect, &mut menu, now, chosen.is_some()));
            }
        });
        let away = behind.clicked();
        match taken {
            Some(to) => *chosen = to.map(icons::kept_as),
            None if !away => {
                self.picker = Some(menu);
                return;
            }
            None => {}
        }
        self.shut_picker();
    }

    /// Closes the menu, or goes back to it from one of someone's own. True if it was open.
    pub fn shut_picker(&mut self) -> bool {
        if let Some(menu) = self.picker.as_mut().filter(|menu| menu.change.is_some()) {
            menu.change = None;
            return true;
        }
        // Thousands may have been looked at. Those in use are unpacked again as they're needed.
        if self.pictures.len() > 600 {
            self.pictures.clear();
        }
        self.picker.take().is_some()
    }

    /// The box to look with and everything under it. Gives what was picked: an icon, or nothing for the one that comes by itself.
    fn pages_of_icons(&mut self, ui: &mut egui::Ui, rect: Rect, menu: &mut Picker, now: Option<u16>, picked: bool) -> Option<Option<u16>> {
        let mut taken = None;
        let y = rect.min.y + PAD + 16.0;
        let (answer, edge) = look::chip(ui, pos2(rect.max.x - PAD, y), "Automatic", false, picked);
        if answer.on_hover_text("The logo that goes with the name").clicked() {
            taken = Some(None);
        }
        let find = Rect::from_min_max(pos2(rect.min.x + PAD, y - 16.0), pos2(edge - 8.0, y + 16.0));
        ui.painter().rect_filled(find, CornerRadius::same(9), Color32::from_white_alpha(18));
        glyph(ui.painter(), Glyph::Find, Rect::from_center_size(pos2(find.min.x + 16.0, y), Vec2::splat(13.0)), look().quiet);
        let hint = RichText::new("Search icons").font(medium(13.5)).color(look().quiet);
        let id = Id::unique("find an icon");
        let inside = Rect::from_min_max(pos2(find.min.x + 29.0, find.min.y), find.max - vec2(8.0, 0.0));
        let typed = ui.put(inside, egui::TextEdit::singleline(&mut menu.query).id(id).frame(egui::Frame::NONE).font(medium(13.5)).hint_text(hint).align(Align2::LEFT_CENTER));
        look::cursor_inside(ui.ctx(), id, &menu.query);
        // Asked before the cursor goes back into it, as after that it never left.
        let entered = typed.lost_focus() && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
        // Pressing a colour takes the cursor out of it, and whatever is typed is always for looking something up.
        if std::mem::take(&mut menu.fresh) || ui.memory(|m| m.focused().is_none()) {
            ui.memory_mut(|m| m.request_focus(id));
        }
        let text = menu.query.trim().to_lowercase();
        if menu.asked.as_ref() != Some(&text) {
            (menu.plain, menu.logos) = if text.is_empty() { ((0..signs::MANY).collect(), self.every_logo()) } else { (signs::search(&text), icons::search(&text)) };
            menu.own = icons::search_own(&text);
            menu.asked = Some(text.clone());
            menu.at = None;
        }
        // The keys stay in here: the arrows go through what's under the box, and Tab doesn't lead out of it.
        ui.memory_mut(|m| m.set_focus_lock_filter(id, egui::EventFilter { tab: true, vertical_arrows: true, horizontal_arrows: true, escape: false }));

        // Someone's own come first, after the place to add one. While something's being looked for there's no place for that.
        let adds = text.is_empty();
        let shade = menu.colour;
        let own: Vec<u16> = adds.then_some(ADD).into_iter().chain(menu.own.iter().copied()).collect();
        let plain: Vec<u16> = menu.plain.iter().map(|&which| icons::plain(which, shade.unwrap_or_else(|| signs::about(which).map_or(0, |(_, own)| own)))).collect();
        let logos = std::mem::take(&mut menu.logos);
        let parts: [(Part, &[u16]); 3] = [(Part::Own, &own), (Part::Plain, &plain), (Part::Logos, &logos)];
        let first = adds && menu.own.is_empty();
        let tall = |(part, all): &(Part, &[u16])| match part {
            Part::Own if first => STRIP,
            Part::Logos => TITLE + all.len().div_ceil(ACROSS) as f32 * CELL + 6.0,
            _ if all.is_empty() => 0.0,
            _ => TITLE + all.len().div_ceil(ACROSS) as f32 * CELL + 6.0,
        };
        let to = arrows(ui, menu.at, parts.map(|(_, all)| all.len()));
        let follow = to.is_some() && to != menu.at;
        menu.at = to;

        let space = Rect::from_min_max(pos2(rect.min.x + PAD, y + 24.0), rect.max - vec2(PAD, 1.0));
        // The bar has the margin beside them.
        let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(space.with_max_x(space.max.x + PAD - 3.0)).id_salt(("icons", &text, menu.opened)));
        inner.set_clip_rect(space.expand2(vec2(PAD - 1.0, 0.0)));
        let bar = space.with_max_x(space.max.x + PAD - 3.0).shrink2(vec2(0.0, 8.0));
        let mut add = false;
        egui::ScrollArea::vertical().auto_shrink(false).max_height(space.height()).scroll_bar_rect(bar).show_viewport(&mut inner, |ui, view| {
            let start = ui.max_rect().min;
            let whole = parts.iter().map(tall).sum::<f32>() + 4.0;
            ui.set_height(whole);
            menu.tall = whole + space.min.y - rect.min.y + 4.0;
            let (mut left, mut from, mut before) = (AT_ONCE, 0.0, 0);
            for part in &parts {
                let (above, high) = (start + vec2(0.0, from), tall(part));
                let (which, all) = part;
                from += high;
                let on = menu.at.and_then(|at| at.checked_sub(before)).filter(|at| *at < all.len());
                before += all.len();
                if let Some(at) = on.filter(|_| follow) {
                    let spot = Rect::from_min_size(above + vec2((at % ACROSS) as f32 * CELL, TITLE + (at / ACROSS) as f32 * CELL), Vec2::splat(CELL));
                    ui.scroll_to_rect(spot.expand2(vec2(0.0, if at < ACROSS { TITLE } else { 6.0 })), None);
                }
                if high == 0.0 {
                    continue;
                }
                match which {
                    Part::Own if first => {
                        add |= add_strip(ui, Rect::from_min_size(above + vec2(1.0, 5.0), vec2(space.width() - 2.0, STRIP - 12.0)), &menu.trouble, on.is_some());
                        continue;
                    }
                    Part::Own => {
                        title(ui, above, "Yours");
                        if !menu.trouble.is_empty() {
                            ui.painter().text(pos2(space.max.x - 3.0, above.y + TITLE / 2.0), Align2::RIGHT_CENTER, &menu.trouble, medium(12.0), ERROR);
                        }
                    }
                    Part::Plain => {
                        title(ui, above, "Simple");
                        for i in 0..COLOURS.len() {
                            if dot(ui, pos2(space.max.x - 9.0 - 21.0 * (COLOURS.len() - 1 - i) as f32, above.y + TITLE / 2.0), i, menu.colour == Some(i)) {
                                // Pressed again, each has its own once more.
                                menu.colour = (menu.colour != Some(i)).then_some(i);
                            }
                        }
                    }
                    Part::Logos if all.is_empty() => title(ui, above, "No logo by that name"),
                    Part::Logos => {
                        title(ui, above, "Logos");
                        ui.painter().text(pos2(space.max.x - 3.0, above.y + TITLE / 2.0), Align2::RIGHT_CENTER, all.len(), medium(12.0), look::FAINT);
                    }
                }
                let row = |y: f32| ((y - (above.y - start.y) - TITLE) / CELL).max(0.0) as usize * ACROSS;
                for i in row(view.min.y)..(row(view.max.y) + ACROSS).min(all.len()) {
                    let icon = all[i];
                    let cell = Rect::from_min_size(above + vec2((i % ACROSS) as f32 * CELL, TITLE + (i / ACROSS) as f32 * CELL), Vec2::splat(CELL));
                    if icon == ADD {
                        add |= add_cell(ui, cell, on == Some(i));
                        continue;
                    }
                    let ready = self.pictures.contains_key(&icon);
                    if !ready && left == 0 {
                        ui.painter().rect_filled(cell.shrink(8.0), CornerRadius::same(7), Color32::from_white_alpha(10));
                        ui.ctx().request_repaint();
                        continue;
                    }
                    left -= usize::from(!ready);
                    match self.icon_cell(ui, cell, icon, now == Some(icon), on == Some(i)) {
                        Hit::Not => {}
                        Hit::Take => taken = Some(Some(icon)),
                        Hit::Change => menu.change = icons::own(icon).map(Change::new),
                    }
                }
            }
        });
        // Enter takes the one the arrows got to, or else what fits best.
        if entered {
            let best = || if text.is_empty() { None } else { own.first().or(logos.first()).or(plain.first()).copied() };
            match menu.at.and_then(|at| parts.iter().flat_map(|(_, all)| all.iter()).nth(at).copied()).or_else(best) {
                Some(ADD) => add = true,
                Some(icon) => taken = Some(Some(icon)),
                None => {}
            }
        }
        menu.logos = logos;
        if add {
            menu.trouble.clear();
            self.ask(For::Logo, |dialog| dialog.set_title("Choose a picture").add_filter("Pictures", &own::KINDS).pick_file());
        }
        taken
    }

    /// All of them: those in use here, then the ones most people know, then the rest by name.
    fn every_logo(&self) -> Vec<u16> {
        let used = self.rows.iter().filter_map(|r| r.icon).filter(|&icon| usize::from(icon) < icons::many());
        let common = COMMON.iter().filter_map(|name| icons::chosen(name));
        let mut seen = std::collections::HashSet::new();
        used.chain(common).chain(0..icons::many() as u16).filter(|icon| seen.insert(*icon)).collect()
    }

    fn icon_cell(&mut self, ui: &egui::Ui, cell: Rect, icon: u16, now: bool, on: bool) -> Hit {
        let answer = ui.interact(cell, Id::unique(("icon to pick", icon)), Sense::click());
        answer.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, now, icons::label(icon)));
        let over = motion::turn(ui.ctx(), answer.id, answer.hovered() || answer.has_focus() || on, motion::QUICK);
        let back = cell.shrink(2.0);
        if now {
            ui.painter().rect(back, CornerRadius::same(10), BLUE.gamma_multiply(0.25), Stroke::new(1.6, BLUE), egui::StrokeKind::Inside);
        } else {
            ui.painter().rect_filled(back, CornerRadius::same(10), Color32::from_white_alpha((over * 24.0) as u8));
        }
        if on {
            ui.painter().rect_stroke(back, CornerRadius::same(10), Stroke::new(1.5, look().text), egui::StrokeKind::Inside);
        }
        if let Some(texture) = self.picture(ui.ctx(), icon) {
            let spot = Rect::from_center_size(cell.center(), Vec2::splat(25.0 + 2.0 * over));
            ui.painter().image(texture.id(), spot, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        let mut hit = Hit::Not;
        if icons::is_own(icon) {
            // A small pencil in its corner, while the mouse is there.
            let corner = pos2(cell.max.x - 8.0, cell.min.y + 8.0);
            let pencil = ui.interact(Rect::from_center_size(corner, Vec2::splat(18.0)), answer.id.with("change"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            pencil.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Change {}", icons::label(icon))));
            let near = motion::turn(ui.ctx(), pencil.id, answer.hovered() || pencil.hovered() || on, motion::QUICK);
            if near > 0.0 {
                let mut painter = ui.painter().clone();
                painter.multiply_opacity(near);
                let lit = motion::turn(ui.ctx(), pencil.id.with("lit"), pencil.hovered(), motion::QUICK);
                painter.circle_filled(corner, 8.5 * (0.6 + 0.4 * near), Color32::from_rgb(0x4A, 0x4F, 0x54).lerp_to_gamma(BLUE, lit));
                look::pencil(&painter, corner, look().text);
            }
            if pencil.clicked() || answer.secondary_clicked() {
                hit = Hit::Change;
            }
        }
        if answer.on_hover_text(icons::label(icon)).clicked() { Hit::Take } else { hit }
    }
}

/// Where the arrow keys lead from here, through parts that each start a new row.
fn arrows(ui: &egui::Ui, at: Option<usize>, parts: [usize; 3]) -> Option<usize> {
    let pressed = |key| ui.input_mut(|i| i.count_and_consume_key(Modifiers::NONE, key));
    let (down, up, right, left) = (pressed(Key::ArrowDown), pressed(Key::ArrowUp), pressed(Key::ArrowRight), pressed(Key::ArrowLeft));
    let total: usize = parts.iter().sum();
    let last = total.checked_sub(1)?;
    // Which part something is in, the row it's on counted through all of them, and how far along it.
    let place = |at: usize| {
        let (mut before, mut rows) = (0, 0);
        for many in parts {
            if at < before + many {
                return (rows + (at - before) / ACROSS, (at - before) % ACROSS);
            }
            (before, rows) = (before + many, rows + many.div_ceil(ACROSS));
        }
        (rows, 0)
    };
    let find = |row: usize, along: usize| {
        let (mut before, mut rows) = (0, 0);
        for many in parts {
            let high = many.div_ceil(ACROSS);
            if row < rows + high {
                return before + ((row - rows) * ACROSS + along).min(many - 1);
            }
            (before, rows) = (before + many, rows + high);
        }
        last
    };
    let mut to = at;
    for _ in 0..down {
        to = Some(to.map_or(0, |at| { let (row, along) = place(at); find(row + 1, along) }));
    }
    for _ in 0..up {
        to = to.and_then(|at| { let (row, along) = place(at); row.checked_sub(1).map(|row| find(row, along)) });
    }
    to.map(|at| (at + right).saturating_sub(left).min(last))
}

/// The place to add the first one, with what it's for or what went wrong. True if it's pressed.
fn add_strip(ui: &egui::Ui, spot: Rect, trouble: &str, on: bool) -> bool {
    let answer = ui.interact(spot, Id::unique("add a logo"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    answer.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Add your own logo"));
    let over = motion::turn(ui.ctx(), answer.id, answer.hovered() || answer.has_focus() || on || dragging(ui), motion::QUICK);
    let down = motion::turn(ui.ctx(), answer.id.with("down"), answer.is_pointer_button_down_on(), 0.08);
    let spot = spot.shrink(1.5 * down);
    ui.painter().rect_filled(spot, CornerRadius::same(12), Color32::from_white_alpha((over * 14.0) as u8));
    look::dashed(ui.painter(), spot, 12.0, look().quiet.gamma_multiply(0.8).lerp_to_gamma(BLUE, over));
    let mark = Rect::from_center_size(pos2(spot.min.x + 27.0, spot.center().y), Vec2::splat(30.0));
    ui.painter().rect_filled(mark, CornerRadius::same(8), BLUE.gamma_multiply(0.22 + 0.78 * over));
    look::sign(ui.painter(), look::Sign::Plus, mark.shrink(7.5), Color32::from_rgb(0x7D, 0xAE, 0xFA).lerp_to_gamma(Color32::WHITE, over), 0.0);
    ui.painter().text(pos2(mark.max.x + 12.0, spot.center().y - 8.5), Align2::LEFT_CENTER, "Add your own logo", bold(13.5), look().text);
    let (said, ink) = if trouble.is_empty() { ("Choose a picture, or drop one here", look().quiet) } else { (trouble, ERROR) };
    ui.painter().text(pos2(mark.max.x + 12.0, spot.center().y + 9.0), Align2::LEFT_CENTER, said, medium(12.5), ink);
    answer.clicked()
}

/// The same once there are some, as small as they are.
fn add_cell(ui: &egui::Ui, cell: Rect, on: bool) -> bool {
    let answer = ui.interact(cell, Id::unique("add a logo"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    answer.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Add your own logo"));
    let over = motion::turn(ui.ctx(), answer.id, answer.hovered() || answer.has_focus() || on || dragging(ui), motion::QUICK);
    let spot = cell.shrink(6.0 - over);
    ui.painter().rect_filled(spot, CornerRadius::same(8), Color32::from_white_alpha((over * 20.0) as u8));
    look::dashed(ui.painter(), spot, 8.0, look().quiet.gamma_multiply(0.9).lerp_to_gamma(BLUE, over));
    look::sign(ui.painter(), look::Sign::Plus, Rect::from_center_size(cell.center(), Vec2::splat(14.0)), look().text, 0.0);
    answer.on_hover_text("Add a picture, or drop one here").clicked()
}

/// A file is being held over the window.
fn dragging(ui: &egui::Ui) -> bool {
    ui.input(|i| !i.raw.hovered_files.is_empty())
}

fn ring(ui: &egui::Ui, spot: Rect, answer: &Response) {
    settings::ring(ui, spot, 15, answer, look().text);
}

fn title(ui: &egui::Ui, start: Pos2, text: &str) {
    ui.painter().text(start + vec2(3.0, TITLE / 2.0), Align2::LEFT_CENTER, text, bold(12.5), look().quiet);
}

/// One of the colours.
fn dot(ui: &egui::Ui, middle: Pos2, at: usize, on: bool) -> bool {
    let answer = ui.interact(Rect::from_center_size(middle, vec2(21.0, 24.0)), Id::unique(("icon colour", at)), Sense::click());
    answer.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, format!("Colour {}", at + 1)));
    let on = motion::turn(ui.ctx(), answer.id.with("on"), on, motion::QUICK);
    let over = motion::turn(ui.ctx(), answer.id.with("over"), answer.hovered() || answer.has_focus(), motion::QUICK);
    ui.painter().circle_filled(middle, 5.6 + 0.9 * over * (1.0 - on), tone(COLOURS[at]));
    if on > 0.0 {
        ui.painter().circle_stroke(middle, 5.6 + 2.8 * on, Stroke::new(1.5, Color32::WHITE.gamma_multiply(on)));
    }
    answer.clicked()
}
