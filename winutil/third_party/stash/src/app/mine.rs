//! Logos of someone's own: taking a picture in, and the page for what one goes with. `own` in the library has the rest.

use super::{look::{self, Sign}, picker::Picker, settings, *};
use egui::Id;

/// Pictures that are being made smaller, on a thread of its own as a large one takes a moment.
pub struct Coming {
    made: mpsc::Receiver<Vec<Result<own::Logo, String>>>,
    /// They're from the folder beside the store, which nobody asked for just now.
    folder: bool,
}

/// One that's being changed.
pub struct Change {
    logo: own::Logo,
    name: String,
    also: String,
    sure: bool,
    fresh: bool,
}

impl Change {
    pub fn new(logo: own::Logo) -> Self {
        Self { name: logo.name.clone(), also: logo.others(), sure: false, fresh: true, logo }
    }
}

const FULL: &str = "There's no room for more of them.";

impl App {
    fn take_logos(&mut self, folder: bool, make: impl FnOnce() -> Vec<Result<own::Logo, String>> + Send + 'static) {
        let (send, made) = mpsc::channel();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let _ = send.send(make());
            ctx.request_repaint();
        });
        self.coming = Some(Coming { made, folder });
    }

    /// The pictures someone has put in the folder `logos` beside the store, each named after its file: "Acme, acme.example.png".
    pub fn logos_from_folder(&mut self) {
        let folder = self.folder.join("logos");
        if self.passwords.is_some() && self.coming.is_none() && folder.is_dir() {
            self.take_logos(true, move || own::in_folder(&folder).into_iter().map(Ok).collect());
        }
    }

    pub fn logo_from_file(&mut self, path: PathBuf) {
        self.take_logos(false, move || vec![own::Logo::from_file(&path)]);
    }

    /// Dropped on the menu of icons. True if that's open.
    pub fn logos_dropped(&mut self, files: &[egui::DroppedFileHandle]) -> bool {
        if self.picker.is_none() || files.is_empty() {
            return false;
        }
        let files = files.to_vec();
        self.take_logos(false, move || {
            files.iter().take(own::MOST).map(|file| {
                if file.path().is_file() {
                    return own::Logo::from_file(file.path());
                }
                let name = file.path().file_stem().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
                own::Logo::make(&file.bytes().map_err(|_| "That picture couldn't be opened.")?, &name)
            }).collect()
        });
        true
    }

    /// The same for one that's pasted.
    pub fn logo_pasted(&mut self, picture: &egui::ColorImage) -> bool {
        if self.picker.is_none() {
            return false;
        }
        let [wide, high] = picture.resolution();
        let dots = picture.pixels().iter().flat_map(|dot| dot.to_srgba_unmultiplied()).collect();
        let picture = image::RgbaImage::from_raw(wide as u32, high as u32, dots);
        self.take_logos(false, move || picture.map(|picture| own::Logo::drawn(&picture, "Logo")).into_iter().collect());
        true
    }

    /// Whether any are ready, and then keeps them.
    pub fn hear_logos(&mut self) {
        let Some(coming) = &self.coming else { return };
        let made = match coming.made.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return,
            made => made.unwrap_or_default(),
        };
        let folder = coming.folder;
        self.coming = None;
        // It may have locked meanwhile.
        if self.lock.is_none() || (folder && self.passwords.is_none()) {
            return;
        }
        let mut trouble = made.iter().find_map(|made| made.as_ref().err().cloned()).unwrap_or_default();
        let mut logos: Vec<own::Logo> = made.into_iter().flatten().collect();
        if let (true, Some(open)) = (folder, &self.passwords) {
            logos.retain(|new| !open.logos_gone.contains(&new.id) && !open.logos.iter().any(|known| known.id == new.id));
        }
        // By itself it's for what's being filled in. Several have their own names, and nothing says which it would be.
        let one = !folder && logos.len() == 1;
        if let (true, Some(menu)) = (one, &self.picker)
            && !menu.name.is_empty()
        {
            logos[0].call(&menu.name.replace([',', ';'], " "));
        }
        let many = logos.len();
        let id = logos.first().map(|logo| format!("{}{}", own::KEPT, logo.id)).filter(|_| one);
        if many > 0 {
            let mut room = true;
            let saved = self.edit(|contents, mut passwords| {
                for logo in logos.into_iter().rev() {
                    room &= own::add(contents, passwords.as_deref_mut(), logo);
                }
            });
            if !room {
                trouble = FULL.into();
            }
            if folder && saved {
                self.say(if many == 1 { "A logo from your folder was added.".to_owned() } else { format!("{many} logos from your folder were added.") });
            }
        }
        if let Some(menu) = &mut self.picker {
            menu.renew();
            (menu.added, menu.trouble) = (id, trouble);
        } else if !folder && !trouble.is_empty() {
            self.complain(trouble);
        }
    }

    /// What one of someone's own is called and goes with, in the place of the menu.
    pub fn change_own(&mut self, ui: &mut egui::Ui, rect: Rect, menu: &mut Picker) {
        const PAD: f32 = 14.0;
        let Some(change) = &mut menu.change else { return };
        menu.tall = 235.0;
        let icon = icons::chosen(&format!("{}{}", own::KEPT, change.logo.id));
        let y = rect.min.y + 27.0;
        let back = look::sign_button(ui, pos2(rect.min.x + 26.0, y), 28.0, "back to the icons", Sign::Back, "Back", false, 0.0);
        ui.painter().text(pos2(rect.center().x, y), Align2::CENTER_CENTER, "Your logo", bold(14.0), look().text);
        let (done, _) = look::chip(ui, pos2(rect.max.x - PAD, y), "Done", true, true);

        let spot = Rect::from_min_size(pos2(rect.min.x + PAD + 4.0, y + 34.0), Vec2::splat(52.0));
        let picture = icon.and_then(|icon| self.picture(ui.ctx(), icon));
        look::big_logo(ui.painter(), spot, picture.as_ref(), &change.name);
        let boxes = [("Name", &mut change.name, "Name", spot.min.y - 6.0), ("Also for", &mut change.also, "Other names or sites, with commas", spot.min.y + 36.0)];
        let mut entered = false;
        for (label, text, hint, top) in boxes {
            let field = Rect::from_min_max(pos2(spot.max.x + 16.0, top), pos2(rect.max.x - PAD, top + 34.0));
            ui.painter().rect_filled(field, CornerRadius::same(9), Color32::from_white_alpha(18));
            let id = Id::unique(("own logo", label));
            let hint = RichText::new(hint).font(medium(13.0)).color(look().quiet);
            let typed = ui.put(field.shrink2(vec2(11.0, 0.0)), egui::TextEdit::singleline(text).id(id).char_limit(400).frame(egui::Frame::NONE).font(medium(13.5)).hint_text(hint).align(Align2::LEFT_CENTER));
            look::cursor_inside(ui.ctx(), id, text);
            typed.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, label));
            if label == "Name" && std::mem::take(&mut change.fresh) {
                typed.request_focus();
            }
            entered |= typed.lost_focus() && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
        }
        let under = spot.min.y + 88.0;
        ui.painter().text(pos2(spot.max.x + 17.0, under), Align2::LEFT_CENTER, "It comes by itself for all of these.", medium(12.5), look().quiet);
        settings::hair(ui.painter(), rect.min.x + PAD, rect.max.x - PAD, under + 24.0);
        let foot = Rect::from_min_size(pos2(rect.min.x + PAD, under + 36.0), vec2(rect.width() - 2.0 * PAD, 36.0));
        let mut remove = false;
        ui.scope_builder(egui::UiBuilder::new().max_rect(foot).layout(egui::Layout::right_to_left(egui::Align::Min)), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if !change.sure {
                change.sure = settings::red_pill(ui, "Remove").clicked();
            } else {
                remove = settings::red_pill(ui, "Yes, remove it").clicked();
                if settings::pill(ui, "Keep it", false).clicked() {
                    change.sure = false;
                }
            }
        });

        let id = change.logo.id.clone();
        if remove {
            self.edit(|contents, passwords| own::remove(contents, passwords, &id));
        } else if back || done.clicked() || entered {
            let mut new = change.logo.clone();
            new.call(&format!("{},{}", change.name.replace([',', ';'], " "), change.also));
            if new != change.logo {
                self.edit(|contents, passwords| {
                    let logos = passwords.map_or(&mut contents.logos, |open| &mut open.logos);
                    if let Some(there) = logos.iter_mut().find(|logo| logo.id == id) {
                        *there = new;
                    }
                });
            }
        } else {
            return;
        }
        menu.change = None;
        menu.renew();
    }
}
