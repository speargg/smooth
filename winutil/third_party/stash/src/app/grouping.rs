//! Groups: the list of them, making one, and sorting everything into some.

use super::{entry::UNSAVED, settings::*, *};
use stash::groups::COLOURS;

/// As long as a name still fits everywhere it's shown.
const LONGEST_NAME: usize = 24;

impl App {
    /// A tile for each group, and under them ready-made ones for whatever isn't in any yet.
    pub fn group_section(&mut self, ui: &mut egui::Ui) {
        pane_title(ui, "Groups", "");
        ui.spacing_mut().item_spacing.y = 0.0;
        let (mut open, mut edit, mut take) = (None, None, Vec::new());
        self.scrolling(ui, "Groups", |app, ui| {
            let locked = app.has_passwords() && app.passwords.is_none();
            let own = app.contents.groups.clone();
            let ready = groups::suggest(&app.rows, &own);
            let more = !ready.is_empty() || locked;
            let mut new = |ui: &egui::Ui, spot| {
                if plain_tile(ui, spot, "New group", |painter, spot, ink| look::sign(painter, look::Sign::Plus, spot, ink, 0.0)) {
                    open = Some(None);
                }
            };
            // The first ones are most likely picked from what's ready, so an empty place for one's own comes after those.
            let bare = own.is_empty() && more;
            if !bare {
                let mut tiles = Tiles::new(ui, own.len() + 1);
                let spots: Vec<Rect> = own.iter().map(|_| tiles.next()).collect();
                new(ui, tiles.next());
                for (at, (group, spot)) in own.iter().zip(spots).enumerate() {
                    if app.group_tile(ui, spot, group, false) {
                        edit = Some(at);
                    }
                }
                if !more {
                    return;
                }
                ui.add_space(20.0);
            }
            let (head, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
            line(ui.painter(), head.min + vec2(2.0, 3.0), 200.0, "Ready made", bold(14.0), look().text);
            if ready.len() > 1 {
                let wide = ui.painter().layout_no_wrap("Add all".into(), medium(13.5), look().text).size().x;
                if look::words(ui, pos2(head.max.x - wide - 4.0, head.center().y - 1.0), "Add all", look().quiet, look().text).clicked() {
                    take.clone_from(&ready);
                }
            }
            ui.add_space(6.0);
            let mut tiles = Tiles::new(ui, ready.len() + usize::from(locked) + usize::from(bare));
            for group in &ready {
                if app.group_tile(ui, tiles.next(), group, true) {
                    take = vec![group.clone()];
                }
            }
            if locked && plain_tile(ui, tiles.next(), "Unlock for more", |painter, spot, ink| glyph(painter, Glyph::Lock, spot, ink)) {
                app.go(Page::Unlock);
            }
            if bare {
                new(ui, tiles.next());
            }
        });
        if self.moved {
            return;
        }
        if let Some(at) = edit.map(Some).or(open) {
            self.edit_group(at);
        } else if !take.is_empty() {
            for group in &take {
                motion::begin(ui.ctx(), egui::Id::unique(("new tile", &group.name)));
            }
            let added = self.change_groups(|groups| {
                for group in take {
                    // A group of that name gets the logins instead of a twin.
                    match groups.iter_mut().find(|g| g.name.eq_ignore_ascii_case(&group.name)) {
                        Some(old) => old.members.extend(group.members),
                        None => groups.push(group),
                    }
                }
            });
            if added {
                sound::play(Sound::Switch);
            }
        }
    }

    /// One group: its colour, how many are in it and the logos of the first few. One that's only offered has a plus instead.
    fn group_tile(&mut self, ui: &egui::Ui, spot: Rect, group: &Group, offered: bool) -> bool {
        let mut many = 0;
        // Four accounts on one site are still one logo.
        let mut logos: Vec<u16> = Vec::new();
        for row in self.rows.iter().filter(|r| group.has(r)) {
            many += 1;
            if let Some(icon) = row.icon.filter(|icon| !logos.contains(icon)) {
                logos.push(icon);
            }
        }
        let said = if offered { format!("Add {}, {many} logins", group.name) } else { format!("{}, {many} logins", group.name) };
        let answer = ui.interact(spot, egui::Id::unique(("group tile", offered, &group.name)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        answer.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &said));
        let (over, down) = (lit(ui, &answer), pushed(ui, &answer));
        let come = motion::run(ui.ctx(), egui::Id::unique(("new tile", &group.name)), 0.28).filter(|_| !offered).map_or(1.0, |at| motion::ease(at / 0.28));
        let spot = spot.shrink(1.5 * down + 7.0 * (1.0 - come));
        let mut painter = ui.painter().clone();
        painter.multiply_opacity(come);
        let colour = tone(group.rgb());
        if offered {
            painter.rect_filled(spot, CornerRadius::same(15), surface_color().gamma_multiply(0.55).lerp_to_gamma(colour, 0.05 + 0.07 * over));
            look::dashed(&painter, spot, 15.0, look().quiet.gamma_multiply(0.40).lerp_to_gamma(colour, 0.25 + 0.5 * over));
        } else {
            painter.rect_filled(spot, CornerRadius::same(15), surface_color().lerp_to_gamma(colour, 0.15 + 0.06 * over));
        }
        ring(ui, spot, 15, &answer, look().text);
        let badge = spot.min + vec2(28.0, 27.0);
        painter.circle_filled(badge, 14.5, shade(group.rgb()).gamma_multiply(if offered { 0.75 + 0.25 * over } else { 1.0 }));
        glyph(&painter, Glyph::Folder, Rect::from_center_size(badge, Vec2::splat(16.0)), Color32::WHITE);
        let end = pos2(spot.max.x - 16.0, badge.y);
        if offered {
            look::sign(&painter, look::Sign::Plus, Rect::from_center_size(end - vec2(5.0, 0.0), Vec2::splat(17.0)), look().quiet.lerp_to_gamma(look().text, over), 0.0);
        } else {
            painter.text(end, Align2::RIGHT_CENTER, many, bold(22.0), look().text);
        }
        line(&painter, pos2(spot.min.x + 15.0, spot.min.y + 50.0), spot.width() - 30.0, &group.name, bold(15.0), look().text);
        let y = spot.max.y - 21.0;
        let mut x = spot.min.x + 24.0;
        const SHOWN: usize = 6;
        // The last place says how many more there are.
        let shown = if logos.len() > SHOWN { SHOWN - 1 } else { logos.len() };
        for &icon in &logos[..shown] {
            if let Some(texture) = self.picture(ui.ctx(), icon) {
                painter.image(texture.id(), Rect::from_center_size(pos2(x, y), Vec2::splat(19.0)), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE.gamma_multiply(if offered { 0.8 + 0.2 * over } else { 1.0 }));
                x += 27.0;
            }
        }
        if logos.len() > shown {
            painter.text(pos2(x - 8.0, y), Align2::LEFT_CENTER, format!("+{}", logos.len() - shown), medium(12.5), look().quiet);
        }
        answer.clicked()
    }

    /// Opens a group to change, or an empty one to fill in.
    pub fn edit_group(&mut self, at: Option<usize>) {
        let group = match at {
            Some(at) => self.contents.groups[at].clone(),
            None => {
                // The first colour nobody has yet.
                let used = |c: &usize| self.contents.groups.iter().any(|g| g.colour == *c);
                Group { colour: (0..COLOURS.len()).find(|c| !used(c)).unwrap_or(0), ..Default::default() }
            }
        };
        self.query.clear();
        self.go(Page::Group { at, group });
    }

    pub fn group_page(&mut self, ui: &mut egui::Ui, at: Option<usize>, group: &mut Group) {
        let title = if at.is_some() { "Group" } else { "New group" };
        let back = sub_title(ui, title);
        let back = back || ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        if back && !self.problem.is_empty() && self.problem != UNSAVED {
            // It couldn't be saved like this, and that has been said.
            self.query.clear();
            self.back();
            return;
        }
        let (mut done, named) = (back, group.name.clone());
        ui.spacing_mut().item_spacing.y = 0.0;
        let many = self.rows.iter().filter(|r| group.has(r)).count();
        if self.group_head(ui, at.is_none(), group, many) {
            self.problem.clear();
        }
        if group.name != named {
            self.problem.clear();
        }
        ui.add_space(12.0);
        self.finder(ui, "Find a login to add", None);
        let mut rows: Vec<Row> = rows::search(&self.rows, &self.query).into_iter().cloned().collect();
        if self.query.trim().is_empty() {
            rows.sort_by_cached_key(|r| (r.name.to_lowercase(), r.user.to_lowercase()));
        }
        // What's in it comes first. The order is only worked out when the page opens, so ticking doesn't make them jump.
        let starting = at.map(|at| self.contents.groups[at].clone()).unwrap_or_default();
        rows.sort_by_key(|r| !starting.has(r));
        let mut buttons = false;
        ui.add_space(4.0);
        let space = ui.available_height() - 52.0;
        let mut flipped = None;
        ui.allocate_ui(vec2(ui.available_width(), space), |ui| {
            ui.set_min_height(space);
            if rows.is_empty() {
                let locked = self.has_passwords() && self.passwords.is_none();
                let none = if locked { "Your passwords are locked" } else { "Nothing matches" };
                ui.painter().text(ui.max_rect().center_top() + vec2(0.0, 40.0), Align2::CENTER_CENTER, none, medium(13.5), look().quiet);
            }
            self.scrolling(ui, &format!("in the group {}", self.visit), |app, ui| flipped = app.group_grid(ui, &rows, group));
        });
        if let Some(i) = flipped {
            let on = group.has(&rows[i]);
            group.set(&rows[i], !on);
            self.problem.clear();
        }
        let (foot, _) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::hover());
        let y = foot.center().y - 1.0;
        if !self.problem.is_empty() {
            ui.painter().text(pos2(foot.center().x, y), Align2::CENTER_CENTER, &self.problem, medium(13.0), ERROR);
        }
        match at {
            None => {
                let ready = !group.name.trim().is_empty();
                // At the left, as a message may be at the right.
                let wide = ui.painter().layout_no_wrap("Done".to_owned(), bold(13.0), look().text).size().x + 30.0;
                buttons = look::chip(ui, pos2(foot.min.x + wide, y), "Done", true, ready).0.clicked();
            }
            Some(at) => {
                if look::words(ui, pos2(foot.min.x + 2.0, y), "Delete group", ERROR.gamma_multiply(0.8), ERROR).clicked() {
                    let gone = self.contents.groups[at].clone();
                    if self.change_groups(|groups| drop(groups.remove(at))) {
                        self.query.clear();
                        self.back();
                        self.say_gone(format!("{} deleted. The logins in it are still here.", gone.name), Gone::Group);
                        sound::play(Sound::Gone);
                        self.lost_group = Some((at, gone));
                    }
                    return;
                }
            }
        }
        done |= buttons;
        if self.moved || !done {
            return;
        }
        group.name = group.name.split_whitespace().collect::<Vec<_>>().join(" ");
        if group.name.is_empty() {
            if at.is_none() && (back || group.members.is_empty()) {
                self.query.clear();
                self.back();
            } else {
                self.problem = "Give the group a name.".into();
            }
        } else if groups::taken(&self.contents.groups, &group.name, at) {
            self.problem = format!("There's already a group called {}.", group.name);
        } else {
            let group = group.clone();
            let same = at.is_some_and(|at| self.contents.groups[at] == group);
            if same
                || self.change_groups(|groups| match at {
                    Some(at) => groups[at] = group,
                    None => groups.push(group),
                })
            {
                self.query.clear();
                self.back();
            }
        }
    }

    /// The top of a group's page, in its colour: its name to type over, how many are in it, and the colours. True if that was changed.
    fn group_head(&mut self, ui: &mut egui::Ui, new: bool, group: &mut Group, many: usize) -> bool {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 84.0), Sense::hover());
        let shown = |i: usize| {
            motion::follow(ui.ctx(), egui::Id::unique(("group shade", i)), if group.colour % COLOURS.len() == i { 1.0 } else { 0.0 }, motion::SMOOTH)
        };
        // One colour flows into the next.
        let mut colour = tone(group.rgb());
        for (i, other) in COLOURS.iter().enumerate() {
            let part = shown(i);
            if i != group.colour % COLOURS.len() && part > 0.0 {
                colour = colour.lerp_to_gamma(tone(*other), part);
            }
        }
        ui.painter().rect_filled(rect, CornerRadius::same(16), surface_color().lerp_to_gamma(colour, 0.17));
        let badge = pos2(rect.min.x + 42.0, rect.center().y);
        ui.painter().circle_filled(badge, 23.0, colour.lerp_to_gamma(Color32::BLACK, 0.12));
        glyph(ui.painter(), Glyph::Folder, Rect::from_center_size(badge, Vec2::splat(24.0)), Color32::WHITE);
        let dots = COLOURS.len() as f32 * 27.0;
        let start = rect.min.x + 80.0;
        let room = Rect::from_min_max(pos2(start, rect.center().y - 27.0), pos2(rect.max.x - dots - 24.0, rect.center().y + 3.0));
        let hint = RichText::new("Name").font(bold(20.0)).color(look().quiet.gamma_multiply(0.7));
        let name = ui.put(room, egui::TextEdit::singleline(&mut group.name).id(egui::Id::unique(("box", "Name"))).frame(egui::Frame::NONE).font(bold(20.0)).text_color(look().text).hint_text(hint).align(Align2::LEFT_CENTER));
        name.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Name"));
        if let Some((end, _)) = group.name.char_indices().nth(LONGEST_NAME) {
            group.name.truncate(end);
        }
        look::cursor_inside(ui.ctx(), name.id, &group.name);
        if std::mem::take(&mut self.fresh) && new {
            name.request_focus();
        }
        let said = format!("{many} login{}", if many == 1 { "" } else { "s" });
        line(ui.painter(), pos2(start + 2.0, rect.center().y + 6.0), 200.0, &said, medium(13.0), look().quiet.lerp_to_gamma(Color32::WHITE, 0.15));
        let mut changed = false;
        for (i, own) in COLOURS.iter().enumerate() {
            let middle = pos2(rect.max.x - dots + 27.0 * i as f32 + 2.0, rect.center().y);
            let answer = ui.interact(Rect::from_center_size(middle, vec2(27.0, 32.0)), egui::Id::unique(("colour", i)), Sense::click());
            let on = group.colour % COLOURS.len() == i;
            answer.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, format!("Colour {}", i + 1)));
            let there = motion::turn(ui.ctx(), answer.id.with("on"), on, motion::QUICK);
            ui.painter().circle_filled(middle, 7.5 + 1.0 * lit(ui, &answer) * (1.0 - there) - pushed(ui, &answer), tone(*own));
            if there > 0.0 || answer.has_focus() {
                ui.painter().circle_stroke(middle, 7.5 + 3.6 * there.max(0.6), Stroke::new(1.6, Color32::WHITE.gamma_multiply(there.max(0.5))));
            }
            if answer.clicked() && !on {
                (group.colour, changed) = (i, true);
            }
        }
        ui.advance_cursor_after_rect(rect);
        changed
    }

    /// Two logins to a line. Those in the group are lit in its colour. Gives the one that was pressed.
    fn group_grid(&mut self, ui: &mut egui::Ui, rows: &[Row], group: &Group) -> Option<usize> {
        const TALL: f32 = 50.0;
        const APART: f32 = 8.0;
        let wide = (ui.available_width() - APART) / 2.0;
        let (all, _) = ui.allocate_exact_size(vec2(ui.available_width(), rows.len().div_ceil(2) as f32 * (TALL + APART)), Sense::hover());
        let colour = tone(group.rgb());
        let mut hit = None;
        for (i, row) in rows.iter().enumerate() {
            let spot = Rect::from_min_size(all.min + vec2((i % 2) as f32 * (wide + APART), (i / 2) as f32 * (TALL + APART)), vec2(wide, TALL));
            if !ui.is_rect_visible(spot) {
                continue;
            }
            let on = group.has(row);
            let answer = ui.interact(spot, egui::Id::unique(("in group", row.key())), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            answer.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, format!("{} {}", row.name, row.user)));
            let there = motion::turn(ui.ctx(), answer.id.with("on"), on, motion::QUICK);
            let over = lit(ui, &answer);
            let spot = spot.shrink(pushed(ui, &answer));
            ui.painter().rect_filled(spot, CornerRadius::same(12), surface_color().lerp_to_gamma(Color32::WHITE, 0.045 * over).lerp_to_gamma(colour, 0.13 * there));
            ring(ui, spot, 12, &answer, look().text);
            let picture = row.icon.and_then(|icon| self.picture(ui.ctx(), icon));
            logo(ui.painter(), Rect::from_center_size(pos2(spot.min.x + 27.0, spot.center().y), Vec2::splat(26.0)), picture.as_ref(), &row.name);
            let (start, room) = (spot.min.x + 51.0, spot.width() - 51.0 - 40.0);
            if row.user.is_empty() {
                line(ui.painter(), pos2(start, spot.center().y - 9.0), room, &row.name, bold(13.5), look().text);
            } else {
                line(ui.painter(), pos2(start, spot.min.y + 8.0), room, &row.name, bold(13.5), look().text);
                line(ui.painter(), pos2(start, spot.min.y + 26.0), room, self.under(row), medium(12.0), look().quiet);
            }
            let mark = pos2(spot.max.x - 22.0, spot.center().y);
            if there < 1.0 {
                look::sign(ui.painter(), look::Sign::Plus, Rect::from_center_size(mark, Vec2::splat(15.0)), look().quiet.gamma_multiply((0.55 + 0.45 * over) * (1.0 - there)), 0.0);
            }
            if there > 0.0 {
                ui.painter().circle_filled(mark, 9.5 * there, colour.lerp_to_gamma(Color32::BLACK, 0.08));
                glyph(ui.painter(), Glyph::Tick, Rect::from_center_size(mark, Vec2::splat(10.5)), Color32::WHITE.gamma_multiply(there));
            }
            if answer.clicked() {
                hit = Some(i);
            }
        }
        hit
    }

    /// Saves the group whose page this is, if it was there already and can be kept as it is now.
    pub fn keep_group(&mut self) -> bool {
        let Page::Group { at: Some(at), group } = &self.page else { return false };
        let (at, mut group) = (*at, group.clone());
        group.name = group.name.split_whitespace().collect::<Vec<_>>().join(" ");
        if group.name.is_empty() || groups::taken(&self.contents.groups, &group.name, Some(at)) || at >= self.contents.groups.len() {
            return false;
        }
        self.contents.groups[at] == group || self.change_groups(|groups| groups[at] = group)
    }

    /// Saves what's in a group that can't be called what it is now. The popup may change it before that's put right.
    pub fn keep_members(&mut self, at: usize, group: &Group) {
        if self.contents.groups.get(at).is_some_and(|g| g.members != group.members) {
            self.change_groups(|groups| groups[at].members.clone_from(&group.members));
        }
    }

    pub fn change_groups(&mut self, change: impl FnOnce(&mut Vec<Group>)) -> bool {
        self.edit(|contents, _| change(&mut contents.groups))
    }
}

/// Places for tiles, three in a line. All the room they need is taken at once.
struct Tiles {
    start: egui::Pos2,
    size: Vec2,
    at: usize,
}

impl Tiles {
    fn new(ui: &mut egui::Ui, many: usize) -> Self {
        const TALL: f32 = 116.0;
        let wide = (ui.available_width() - 2.0 * BETWEEN) / 3.0;
        let lines = many.div_ceil(3) as f32;
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), lines * (TALL + BETWEEN) - BETWEEN), Sense::hover());
        Self { start: rect.min, size: vec2(wide, TALL), at: 0 }
    }

    fn next(&mut self) -> Rect {
        let (across, down) = ((self.at % 3) as f32, (self.at / 3) as f32);
        self.at += 1;
        Rect::from_min_size(self.start + vec2(across * (self.size.x + BETWEEN), down * (self.size.y + BETWEEN)), self.size)
    }
}

const BETWEEN: f32 = 12.0;

/// A tile that isn't a group but leads to something, with a drawing in the middle.
fn plain_tile(ui: &egui::Ui, spot: Rect, text: &str, draw: impl Fn(&egui::Painter, Rect, Color32)) -> bool {
    let answer = ui.interact(spot, egui::Id::unique(("plain tile", text)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    answer.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, text));
    let over = lit(ui, &answer);
    let spot = spot.shrink(1.5 * pushed(ui, &answer));
    ui.painter().rect_filled(spot, CornerRadius::same(15), white(4.0 + 8.0 * over));
    look::dashed(ui.painter(), spot, 15.0, look().quiet.gamma_multiply(0.45 + 0.35 * over));
    ring(ui, spot, 15, &answer, look().text);
    let ink = look().quiet.lerp_to_gamma(look().text, over);
    let middle = spot.center();
    draw(ui.painter(), Rect::from_center_size(middle - vec2(0.0, 13.0), Vec2::splat(20.0)), ink);
    ui.painter().text(middle + vec2(0.0, 17.0), Align2::CENTER_CENTER, text, medium(13.5), ink);
    answer.clicked()
}

/// A group's colour, a little deeper so that white shows up on it.
fn shade(colour: [u8; 3]) -> Color32 {
    tone(colour).lerp_to_gamma(Color32::BLACK, 0.12)
}
