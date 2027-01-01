//! The settings themselves, a section at a time: how it opens, how the popup looks, and how it's kept safe.

use super::{settings::*, *};

/// Where the app's own picture is kept among the logos.
const OWN_PICTURE: u16 = u16::MAX;

impl App {
    /// What the rest of the drawing goes by. Asked for whenever something is opened, as Windows may have changed its mind.
    pub fn settle(&self) {
        motion::settle(self.settings.still);
        sound::settle(self.settings.sounds, self.settings.volume);
        popup::count_down(self.settings.count_down);
        platform::right_click_settings(self.settings.icon_settings);
        platform::set_fills(self.settings.fills);
        self.ctx.set_zoom_factor(self.settings.size.times());
        // There is a setting for that, and only its sizes were tried.
        self.ctx.options_mut(|o| o.zoom_with_keyboard = false);
    }

    /// A section with its title, which scrolls if it's ever too tall.
    fn section(&mut self, ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut Self, &mut egui::Ui)) {
        pane_title(ui, title, "");
        ui.spacing_mut().item_spacing.y = 0.0;
        self.scrolling(ui, title, add);
    }

    /// The rest of a page, scrolling if it has to. Its bar is in the margin beside it, so it's never on top of a switch.
    pub fn scrolling(&mut self, ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut Self, &mut egui::Ui)) {
        const MARGIN: f32 = 14.0;
        let mut room = ui.available_rect_before_wrap();
        room.max.x += MARGIN;
        let wide = room.width() - MARGIN;
        ui.scope_builder(egui::UiBuilder::new().max_rect(room), |ui| {
            let bar = room.with_max_y(room.max.y - 12.0);
            egui::ScrollArea::vertical().id_salt(title).auto_shrink(false).max_height(room.height()).scroll_bar_rect(bar).show(ui, |ui| {
                ui.set_max_width(wide);
                add(self, ui);
                ui.add_space(18.0);
            });
        });
    }

    pub fn general(&mut self, ui: &mut egui::Ui) {
        self.section(ui, "General", |app, ui| {
            group(ui, "After copying", |ui| {
                const AFTERS: [(After, &str); 3] = [(After::Close, "Close"), (After::Code, "Show the code"), (After::Stay, "Stay open")];
                let whole = ui.available_rect_before_wrap();
                let inside = Rect::from_min_size(whole.min + vec2(12.0, 0.0), vec2(whole.width() - 24.0, 104.0));
                ui.scope_builder(egui::UiBuilder::new().max_rect(inside), |ui| {
                    for ((after, name), rect) in AFTERS.into_iter().zip(beside::<3>(ui, 104.0)) {
                        let (pressed, on) = pick_tile(ui, rect, "After copying", name, app.settings.after == after);
                        let acts = egui::Id::unique(("acts", name));
                        let acted = motion::run(ui.ctx(), acts, ACTS).unwrap_or(ACTS);
                        after_drawing(ui.painter(), pos2(rect.center().x, rect.min.y + 41.0), after, on, acted);
                        if pressed && app.settings.after != after {
                            motion::begin(ui.ctx(), acts);
                            app.settings.after = after;
                            app.save_settings();
                        }
                    }
                });
                ui.add_space(7.0);
            });
            gap(ui);
            app.columns(ui, Self::opening, Self::senses);
        });
    }

    /// The left half of General: how it's opened.
    fn opening(&mut self, ui: &mut egui::Ui) {
        group(ui, "Opening", |ui| {
            if !crate::integrated() && platform::CAN_REMEMBER {
                let on = platform::starts_with_windows();
                if setting(ui, Glyph::Windows, "Start with Windows", End::Switch(on)).clicked
                    && let Err(why) = platform::set_starts_with_windows(!on)
                {
                    self.complain(why);
                }
                rule(ui);
            }
            self.shortcut_line(ui);
            rule(ui);
            let on = self.settings.fills;
            if lined(ui, Some(Glyph::Person), "Fill in logins", "With the same keys, to sign in", End::Switch(on)).clicked {
                self.settings.fills = !on;
                self.settle();
                self.save_settings();
            }
            rule(ui);
            if crate::integrated() { return; }
            let on = usize::from(self.settings.icon_settings);
            if let Some(to) = setting(ui, Glyph::Mouse, "Right-click the icon", End::Choice(&["Menu", "Settings"], on)).chosen {
                self.settings.icon_settings = to == 1;
                self.settle();
                self.save_settings();
            }
        });
        self.come_and_go(ui, "taken", !platform::shortcut_works(), |_, ui| {
            remark(ui, &format!("Another program is using these keys, so they won't open {NAME}. Choose others, or close that program."));
        });
    }

    /// The right half: how it looks and sounds.
    fn senses(&mut self, ui: &mut egui::Ui) {
        group(ui, "Look and sound", |ui| {
            let at = Size::ALL.iter().position(|s| *s == self.settings.size).unwrap_or(0);
            if let Some(to) = setting(ui, Glyph::Larger, "Size", End::Choice(&["Normal", "Large", "Larger"], at)).chosen {
                self.settings.size = Size::ALL[to];
                self.settle();
                self.save_settings();
            }
            rule(ui);
            let on = !self.settings.still;
            if setting(ui, Glyph::Spark, "Animations", End::Switch(on)).clicked {
                self.settings.still = on;
                self.settle();
                self.save_settings();
            }
            rule(ui);
            let on = self.settings.sounds;
            if setting(ui, Glyph::Speaker, "Sounds", End::Switch(on)).clicked {
                self.settings.sounds = !on;
                self.settle();
                self.save_settings();
                // So it's clear at once what they're like.
                sound::play(Sound::Open);
            }
            self.come_and_go(ui, "volume", on, |app, ui| {
                rule(ui);
                let at = Volume::ALL.iter().position(|v| *v == app.settings.volume).unwrap_or(1);
                if let Some(to) = setting(ui, Glyph::Sliders, "Volume", End::Choice(&["Quiet", "Normal", "Loud"], at)).chosen {
                    app.settings.volume = Volume::ALL[to];
                    app.settle();
                    app.save_settings();
                    sound::play(Sound::Open);
                }
            });
        });
        self.come_and_go(ui, "calm", !self.settings.still && platform::wants_calm(), |_, ui| {
            remark(ui, "Windows has its animations turned off, so there are none here either.");
        });
    }

    /// The keys that open the popup: a few to choose from, or any others by pressing them.
    fn shortcut_line(&mut self, ui: &mut egui::Ui) {
        const TEXT: &str = "Open from anywhere";
        if self.listening {
            if setting(ui, Glyph::Keyboard, TEXT, End::Button("Press the keys")).clicked {
                self.listening = false;
            }
            let heard = ui.input(|i| {
                i.events.iter().find_map(|event| {
                    let (key, modifiers) = match event {
                        // The ones that are held come as keys too, before the one that counts.
                        egui::Event::Key { key: Key::ShiftLeft | Key::ShiftRight | Key::ControlLeft | Key::ControlRight | Key::AltLeft | Key::AltRight, .. } => return None,
                        egui::Event::Key { key, pressed: true, modifiers, .. } => (*key, *modifiers),
                        // With Ctrl held these never come as keys.
                        egui::Event::Copy => (Key::C, i.modifiers),
                        egui::Event::Cut => (Key::X, i.modifiers),
                        egui::Event::Paste(_) | egui::Event::PasteImage(_) => (Key::V, i.modifiers),
                        _ => return None,
                    };
                    let held = [(platform::CTRL, modifiers.ctrl), (platform::ALT, modifiers.alt), (platform::SHIFT, modifiers.shift)];
                    Some((held.into_iter().filter(|(_, on)| *on).map(|(key, _)| key).sum::<u8>(), key.name()))
                })
            });
            match heard.map(|(held, name)| Shortcut::of(held, name)) {
                Some(Some(to)) => {
                    self.listening = false;
                    self.choose_shortcut(to);
                }
                Some(None) => self.complain("Hold two of Ctrl, Alt and Shift, and press a letter, a number or an F key."),
                None => {}
            }
            return;
        }
        let mut offered: Vec<Shortcut> = Shortcut::ALL.into_iter().filter(|s| platform::writes(*s).is_none()).collect();
        if !offered.contains(&self.settings.shortcut) {
            offered.insert(0, self.settings.shortcut);
        }
        let mut keys: Vec<Vec<&str>> = offered.iter().map(|s| s.keys()).collect();
        keys.push(vec!["Others…"]);
        let at = offered.iter().position(|s| *s == self.settings.shortcut).unwrap_or(0);
        match setting(ui, Glyph::Keyboard, TEXT, End::KeyMenu(&keys, at)).chosen {
            Some(to) if to == offered.len() => {
                self.listening = true;
                ui.ctx().memory_mut(|m| m.stop_text_input());
            }
            Some(to) => self.choose_shortcut(offered[to]),
            None => {}
        }
    }

    /// Something in a section that's only there some of the time. It's there at once when the section opens.
    pub fn come_and_go(&mut self, ui: &mut egui::Ui, name: &str, on: bool, add: impl FnOnce(&mut Self, &mut egui::Ui)) {
        let id = egui::Id::unique((name, self.stage.visit));
        motion::appear(ui, id, on, |ui| add(self, ui));
    }

    pub(super) fn choose_shortcut(&mut self, to: Shortcut) {
        let writes = platform::writes(to);
        if writes.is_none() && platform::set_shortcut(to) {
            self.settings.shortcut = to;
            self.save_settings();
            return;
        }
        let still = if self.settings.shortcut == Shortcut::Off { "It's still off.".into() } else { format!("It's still {}.", spoken(self.settings.shortcut)) };
        if let Some(letter) = writes {
            return self.complain(format!("Your keyboard writes {letter} with {}. {still}", spoken(to)));
        }
        self.complain(format!("Another program already uses {}. {still}", spoken(to)));
    }

    pub fn popup_section(&mut self, ui: &mut egui::Ui) {
        self.section(ui, "Popup", |app, ui| {
            app.preview(ui);
            gap(ui);

            app.columns(ui, Self::list_options, Self::name_options);
        });
    }

    fn list_options(&mut self, ui: &mut egui::Ui) {
        group(ui, "The list", |ui| {
            const TABS: [Tab; 3] = [Tab::All, Tab::Codes, Tab::Passwords];
            let at = TABS.iter().position(|t| *t == self.settings.opens_on).unwrap_or(0);
            if let Some(to) = setting(ui, Glyph::Window, "Opens with", End::Choice(&["Automatic", "Codes", "Passwords"], at)).chosen {
                self.settings.opens_on = TABS[to];
                self.save_settings();
            }
            rule(ui);
            let at = usize::from(self.settings.tiles);
            if let Some(to) = setting(ui, Glyph::Windows, "Passwords as", End::Choice(&["A list", "Tiles"], at)).chosen {
                self.settings.tiles = to == 1;
                self.save_settings();
            }
            rule(ui);
            const ORDERS: [Order; 2] = [Order::Used, Order::Name];
            let at = ORDERS.iter().position(|o| *o == self.settings.order).unwrap_or(0);
            if let Some(to) = setting(ui, Glyph::Letters, "First", End::Choice(&["Most used", "A to Z"], at)).chosen {
                self.settings.order = ORDERS[to];
                self.save_settings();
                self.rebuild();
            }
            rule(ui);
            const COUNTS: [usize; 5] = [3, 4, 5, 6, 8];
            // One from before that isn't offered any more shows as the nearest that is.
            let at = (0..COUNTS.len()).min_by_key(|i| COUNTS[*i].abs_diff(self.settings.first_look)).unwrap_or(0);
            if let Some(to) = setting(ui, Glyph::Rows, "Rows", End::Choice(&["3", "4", "5", "6", "8"], at)).chosen {
                self.settings.first_look = COUNTS[to];
                self.save_settings();
            }
        });
    }

    fn name_options(&mut self, ui: &mut egui::Ui) {
        group(ui, "Names", |ui| {
            let at = usize::from(self.settings.few_names);
            if let Some(to) = setting(ui, Glyph::Person, "Usernames", End::Choice(&["Always", "Only to tell two apart"], at)).chosen {
                self.settings.few_names = to == 1;
                self.save_settings();
            }
            rule(ui);
            let on = !self.settings.whole_addresses;
            if setting(ui, Glyph::Mail, "Shorten Gmail addresses", End::Switch(on)).clicked {
                self.settings.whole_addresses = on;
                self.save_settings();
            }
        });
        gap(ui);
        group(ui, "Codes", |ui| {
            let on = self.settings.hide_codes;
            if setting(ui, Glyph::Covered, "Hide codes until pointed at", End::Switch(on)).clicked {
                self.settings.hide_codes = !on;
                self.save_settings();
            }
            rule(ui);
            let on = self.settings.count_down;
            if setting(ui, Glyph::Timer, "Show how long they last", End::Switch(on)).clicked {
                self.settings.count_down = !on;
                self.settle();
                self.save_settings();
            }
            rule(ui);
            if let Some(to) = time(ui, Glyph::Clock, "After a password, offer its code for", &[10, 30, 60, 90, 180, 300], self.settings.code_ready, long) {
                self.settings.code_ready = to;
                self.save_settings();
            }
        });
    }

    pub fn security(&mut self, ui: &mut egui::Ui) {
        self.section(ui, "Security", |app, ui| {
            // So high that the whole page is in view.
            let (hero, _) = ui.allocate_exact_size(vec2(ui.available_width(), 80.0), Sense::hover());
            preview::shaded(ui.painter(), hero, Color32::from_rgb(0x2C, 0x83, 0x45), Color32::from_rgb(0x1D, 0x35, 0x26));
            let tile = Rect::from_min_size(hero.min + Vec2::splat(15.0), Vec2::splat(50.0));
            ui.painter().rect_filled(tile, CornerRadius::same(14), Color32::from_rgb(0x0F, 0x2D, 0x1A));
            glyph(ui.painter(), Glyph::Lock, tile.shrink(12.5), Color32::from_rgb(0x7F, 0xE0, 0xA5));
            line(ui.painter(), pos2(tile.max.x + 15.0, hero.center().y - 21.0), 240.0, "Encrypted", bold(17.0), look().text);
            line(ui.painter(), pos2(tile.max.x + 15.0, hero.center().y + 3.0), 240.0, "Only on this PC", medium(13.0), white(180.0));
            if look::chip(ui, pos2(hero.max.x - 18.0, hero.center().y), "Lock now", true, true).0.clicked() {
                app.lock_now();
            }
            if app.moved {
                return;
            }
            gap(ui);
            app.checkup(ui);
            gap(ui);

            app.columns(ui, Self::locking, Self::covering);
        });
    }

    fn locking(&mut self, ui: &mut egui::Ui) {
        group(ui, "Locking", |ui| {
            if let Some(session) = self.session.as_ref() {
                if let Some(hours) = time(ui, Glyph::Clock, "Remember unlock", &[0, 4, 12, 24, 168], session.hours, |h| match h {
                    0 => "Use idle timer".into(),
                    168 => "7 days".into(),
                    _ => format!("{h} hours"),
                }) {
                    self.duration_choice(hours);
                }
                if let Some(session) = self.session.as_ref().filter(|s| s.hours != 0) {
                    let end = local(session.end());
                    quiet(ui, &format!("Until {} {:02}:{:02} local time. Anyone using this profile can read the vault.", vault::date(end), end / 3600 % 24, end / 60 % 60));
                }
                quiet(ui, "From password entry, including restarts. Overrides idle and close timers. Lock now cancels it. Use only on a private Windows profile.");
                rule(ui);
            } else {
                quiet(ui, "Enter your master password to choose Remember unlock.");
            }
            if let Some(to) = time(ui, Glyph::Timer, "If unused for", &[1, 2, 5, 10, 15, 20, 30, 45, 60], self.settings.lock_after.max(1), minutes) {
                self.settings.lock_after = to;
                self.save_settings();
            }
            rule(ui);
            let on = self.settings.with_windows;
            if lined(ui, Some(Glyph::Lock), "With Windows", "When it locks or sleeps", End::Switch(on)).clicked {
                self.settings.with_windows = !on;
                self.save_settings();
            }
            rule(ui);
            let on = self.settings.lock_closed;
            if setting(ui, Glyph::Door, "As soon as it's closed", End::Switch(on)).clicked {
                self.settings.lock_closed = !on;
                self.save_settings();
            }
            if platform::CAN_REMEMBER {
                rule(ui);
                if lined(ui, Some(Glyph::Clock), "Keep codes unlocked", "Saved passwords stay locked", End::Switch(self.remember)).clicked {
                    self.remember = !self.remember;
                    if let Err(why) = self.set_remembered(self.remember) {
                        self.remember = !self.remember;
                        self.complain(why);
                    }
                }
            }
            rule(ui);
            if setting(ui, Glyph::Key, "Master password", End::Into("Change")).clicked {
                self.go(Page::ChangePassword);
            }
        });
    }

    fn covering(&mut self, ui: &mut egui::Ui) {
        group(ui, "Passwords", |ui| {
            if setting(ui, Glyph::Again, "New passwords", End::Into(&count(self.settings.make_length as u64, "character"))).clicked {
                self.go(Page::Making(Zeroizing::default()));
            }
            rule(ui);
            if let Some(to) = time(ui, Glyph::Sheets, "Clear what was copied after", &[5, 10, 15, 20, 30, 45, 60], self.settings.clear_after, seconds) {
                self.settings.clear_after = to;
                self.save_settings();
            }
            rule(ui);
            if let Some(to) = time(ui, Glyph::Covered, "Cover a shown password after", &[0, 5, 10, 20, 30, 60], self.settings.cover_after, |many| if many == 0 { "Never".into() } else { seconds(many) }) {
                self.settings.cover_after = to;
                self.save_settings();
            }
            if platform::CAN_REMEMBER {
                rule(ui);
                let on = self.settings.unseen;
                if lined(ui, Some(Glyph::Screen), "Hide from screenshots", "And from screen sharing", End::Switch(on)).clicked {
                    if self.window.hide_from_capture(!on) {
                        self.settings.unseen = !on;
                        self.save_settings();
                    } else {
                        self.complain("Windows refused that.");
                    }
                }
            }
        });
    }

    /// What new passwords are made of, with one to look at. It isn't kept anywhere.
    pub fn making_page(&mut self, ui: &mut egui::Ui, sample: &mut Zeroizing<String>) {
        if sub_title(ui, "New passwords") {
            self.back();
            return;
        }
        ui.spacing_mut().item_spacing.y = 0.0;
        let turns = egui::Id::unique("sample turns");
        let mut again = sample.is_empty();
        let (tile, _) = ui.allocate_exact_size(vec2(ui.available_width(), 148.0), Sense::hover());
        ui.painter().rect_filled(tile, CornerRadius::same(14), surface_color());
        let round = ui.data(|d| d.get_temp::<u32>(turns)).unwrap_or(0);
        let turn = motion::follow(ui.ctx(), turns.with("turn"), round as f32, 0.45);
        if look::sign_button(ui, pos2(tile.max.x - 27.0, tile.min.y + 27.0), 30.0, "sample", look::Sign::Again, "Make another", false, turn) {
            ui.data_mut(|d| d.insert_temp(turns, round + 1));
            motion::begin(ui.ctx(), turns.with("comes"));
            sound::play(Sound::Switch);
            again = true;
        }
        let comes = turns.with("comes");
        let come = motion::run(ui.ctx(), comes, 0.6);
        look::sample(ui.painter(), tile.center() - vec2(0.0, 14.0), tile.width() - 110.0, sample, come);
        // On its own, so that it doesn't move what comes after the tile.
        let mut under = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(pos2(tile.center().x - 165.0, tile.max.y - 30.0), pos2(tile.center().x + 179.0, tile.max.y))));
        look::strength_from(&mut under, stash::strength::of(sample, &[]), 0.0);
        gap(ui);

        card(ui, |ui| {
            let now = self.settings.make_length;
            let number = now.to_string();
            setting(ui, Glyph::Rows, "Length", End::Text(&number));
            let y = ui.cursor().min.y - LINE / 2.0;
            let end = ui.max_rect().max.x - 54.0;
            let to = entry::length_slider(ui, Rect::from_min_max(pos2(end - 260.0, y - 11.0), pos2(end, y + 11.0)), now);
            if to != now {
                (self.settings.make_length, again) = (to, true);
            }
            rule(ui);
            let on = self.settings.make_symbols;
            if setting(ui, Glyph::Signs, "Symbols", End::Switch(on)).clicked {
                (self.settings.make_symbols, again) = (!on, true);
            }
            rule(ui);
            let on = !self.settings.make_lookalikes;
            if setting(ui, Glyph::Larger, "Leave out letters that look alike", End::Switch(on)).clicked {
                (self.settings.make_lookalikes, again) = (on, true);
            }
        });
        if again {
            let first = sample.is_empty();
            match stash::make::password_of(self.settings.make_length, self.settings.make_symbols, self.settings.make_lookalikes) {
                Ok(made) => *sample = made,
                Err(why) => self.complain(why),
            }
            if !first {
                self.save_settings();
            }
            ui.ctx().request_repaint();
        }
    }

    pub fn keys_page(&mut self, ui: &mut egui::Ui) {
        if sub_title(ui, "Keys in the popup") {
            self.back();
            return;
        }
        ui.spacing_mut().item_spacing.y = 0.0;
        card(ui, |ui| {
            let all: [(Glyph, &str, &[&str]); 6] = [
                (Glyph::Key, "Copy the password", &["Enter"]),
                (Glyph::Clock, "Copy the code", &["Shift", "Enter"]),
                (Glyph::Person, "Copy the username", &["Ctrl", "Enter"]),
                (Glyph::Sliders, "Open it, or right-click", &["Ctrl", "→"]),
                (Glyph::Rows, "Codes or passwords", &["Tab"]),
                (Glyph::Door, "Close", &["Esc"]),
            ];
            for (at, (picture, text, keys)) in all.into_iter().enumerate() {
                if at > 0 {
                    rule(ui);
                }
                setting(ui, picture, text, End::Keys(keys));
            }
        });
    }

    pub fn lock_now(&mut self) {
        // Otherwise closing and reopening it would be enough to get back in.
        self.revoke_session();
        let forgotten = self.set_remembered(false);
        platform::forget_copied();
        self.note = None;
        self.lock_up(true);
        sound::play(Sound::Lock);
        // What became of something that wasn't saved is for the next time this opens.
        let said = self.note.take();
        self.leave();
        self.note = said;
        // Where it's still seen the next time this opens.
        if let Err(why) = forgotten {
            self.problem = format!("The key to your codes is still on this PC, so they may open by themselves after a restart: {why}");
        }
    }

    pub fn about(&mut self, ui: &mut egui::Ui) {
        self.section(ui, "About", |app, ui| {
            let (spot, _) = ui.allocate_exact_size(vec2(ui.available_width(), 128.0), Sense::hover());
            if let Some(picture) = app.own_picture(ui.ctx()) {
                let icon = Rect::from_center_size(pos2(spot.center().x, spot.min.y + 32.0), Vec2::splat(72.0));
                ui.painter().image(picture.id(), icon, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
            ui.painter().text(pos2(spot.center().x, spot.min.y + 86.0), Align2::CENTER_CENTER, NAME, bold(20.0), look().text);
            ui.painter().text(pos2(spot.center().x, spot.min.y + 109.0), Align2::CENTER_CENTER, format!("Version {VERSION}"), medium(13.0), look().quiet);

            let counts = [
                (Glyph::Key, app.contents.logins.max(app.logins().len()), "Passwords"),
                (Glyph::Clock, app.contents.accounts.len(), "Codes"),
                (Glyph::Folder, app.contents.groups.len(), "Groups"),
            ];
            if notice::has_card(&app.updates) {
                let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 104.0), Sense::hover());
                notice::card(ui, rect, &app.updates, NAME);
            } else {
                for ((picture, many, words), rect) in counts.into_iter().zip(beside::<3>(ui, 104.0)) {
                    ui.painter().rect_filled(rect, CornerRadius::same(14), surface_color());
                    number_tile(ui.painter(), rect, picture, ICON, &counted(ui, words, app.stage.visit, many).to_string(), words);
                }
            }
            gap(ui);
            // The Store brings new versions itself.
            if crate::NAME != "Smooth Stash" && !stash::store::from_store() {
                let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), notice::SWITCHES), Sense::hover());
                if notice::switches(ui, rect, &app.updates, "While it’s locked") {
                    sound::play(Sound::Switch);
                }
                gap(ui);
            }
            card(ui, |ui| {
                if setting(ui, Glyph::Keyboard, "Keys in the popup", End::Into("")).clicked {
                    app.go(Page::Keys);
                }
                rule(ui);
                if setting(ui, Glyph::Folder, "Files", End::Into("")).clicked {
                    platform::show_folder(&app.folder);
                }
                // The icon has no menu then, which is where this is otherwise.
                if !crate::integrated() && app.settings.icon_settings {
                    rule(ui);
                    if setting(ui, Glyph::Power, &format!("Quit {NAME}"), End::Into("")).clicked {
                        app.quit();
                    }
                }
            });
            remark(ui, "Stash never sends what you keep here. The logos come from Dashboard Icons, SVG Logos and Simple Icons, and belong to their companies.");
        });
    }

    pub fn own_picture(&mut self, ctx: &egui::Context) -> Option<egui::TextureHandle> {
        if !self.pictures.contains_key(&OWN_PICTURE) {
            let picture = image::load_from_memory(include_bytes!("../../assets/icon.png")).ok()?.to_rgba8();
            let size = [picture.width() as usize, picture.height() as usize];
            let options = egui::TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear));
            self.pictures.insert(OWN_PICTURE, ctx.load_texture("own picture", egui::ColorImage::from_rgba_unmultiplied(size, &picture), options));
        }
        self.pictures.get(&OWN_PICTURE).cloned()
    }
}

/// How long the drawing of a choice shows what it does once it's chosen.
const ACTS: f32 = 0.45;

/// The popup as it is once something was copied, in the small. `on` is how far that's what was chosen, and `acted` for how
/// long it has been showing what it does.
fn after_drawing(painter: &egui::Painter, middle: egui::Pos2, after: After, on: f32, acted: f32) {
    // Each part comes a moment after the one before.
    let come = |after: f32| motion::ease((acted - after) / 0.2);
    let window = Rect::from_center_size(middle, vec2(92.0, 58.0));
    let quiet = white(46.0).lerp_to_gamma(Color32::from_rgb(0x9C, 0xC2, 0xFF), on);
    let bar = |x: f32, y: f32, wide: f32, ink: Color32| {
        painter.rect_filled(Rect::from_min_size(window.min + vec2(x, y - 2.5), vec2(wide, 5.0)), 2.5, ink);
    };
    if after == After::Close {
        // Gone, and what was copied is ready.
        look::dashed(painter, window, 9.0, white(52.0).lerp_to_gamma(Color32::from_rgb(0x9C, 0xC2, 0xFF), on * 0.7));
        painter.circle_filled(middle, 12.0 * come(0.06), GRASS);
        glyph(painter, Glyph::Tick, Rect::from_center_size(middle, Vec2::splat(12.0 * come(0.12))), Color32::WHITE);
        return;
    }
    painter.rect(window, CornerRadius::same(9), Color32::from_black_alpha(70), Stroke::new(1.0, white(26.0)), egui::StrokeKind::Inside);
    if after == After::Code {
        painter.rect_filled(Rect::from_min_size(window.min + vec2(9.0, 9.0), Vec2::splat(13.0)), 4.0, look().panel.lerp_to_gamma(SUN, 0.8));
        bar(28.0, 15.5, 38.0, quiet);
        for at in 0..6 {
            let x = 9.0 + at as f32 * 12.2 + if at > 2 { 2.0 } else { 0.0 };
            let come = come(0.04 * at as f32);
            painter.rect_filled(Rect::from_min_size(window.min + vec2(x, 31.0 + 5.0 * (1.0 - come)), vec2(10.4, 17.0)), 3.0, look().panel.lerp_to_gamma(AMBER, 0.75).gamma_multiply(come));
        }
        return;
    }
    for (at, colour) in [GRAPE, ROSE, SKY].into_iter().enumerate() {
        let y = 13.0 + at as f32 * 16.0;
        painter.rect_filled(Rect::from_center_size(window.min + vec2(15.0, y), Vec2::splat(11.0)), 3.5, look().panel.lerp_to_gamma(colour, 0.8));
        bar(26.0, y, [36.0, 28.0, 40.0][at], quiet);
    }
    glyph(painter, Glyph::Tick, Rect::from_center_size(window.min + vec2(79.0, 13.0), Vec2::splat(10.0 * come(0.08))), popup::COPIED);
}

/// A setting that's a length of time. One that was set by hand in the file is offered as well.
fn time(ui: &mut egui::Ui, picture: Glyph, text: &str, offered: &[u64], now: u64, say: fn(u64) -> String) -> Option<u64> {
    let mut times = offered.to_vec();
    if let Err(place) = times.binary_search(&now) {
        times.insert(place, now);
    }
    let names: Vec<String> = times.iter().map(|t| say(*t)).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let at = times.iter().position(|t| *t == now)?;
    setting(ui, picture, text, End::Menu(&names, at)).chosen.map(|to| times[to])
}

fn count(many: u64, what: &str) -> String {
    format!("{many} {what}{}", if many == 1 { "" } else { "s" })
}

pub fn minutes(many: u64) -> String {
    if many >= 60 && many.is_multiple_of(60) { count(many / 60, "hour") } else { count(many, "minute") }
}

/// Longer ones, in minutes where that comes out even.
fn long(many: u64) -> String {
    if many > 60 && many.is_multiple_of(60) { minutes(many / 60) } else { count(many, "second") }
}

fn seconds(many: u64) -> String {
    if many >= 60 && many.is_multiple_of(60) { minutes(many / 60) } else { count(many, "second") }
}

/// "Ctrl + Alt + 2"
fn spoken(shortcut: Shortcut) -> String {
    shortcut.keys().join(" + ")
}
