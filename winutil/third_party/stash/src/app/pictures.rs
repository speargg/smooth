//! Pictures of the popup without a window: the triangles a frame is made of, filled in by hand the way the graphics card does it.
//!
//! `STASH_PICTURES=<folder> cargo test pictures -- --ignored` puts one of each scene in that folder. Everything in them is made up.

use super::tests::{Screen, made_up};
use super::*;
use eframe::{
    egui::{Pos2, ClippedPrimitive, ImageData, Mesh, TextureId, epaint::Primitive, epaint::textures::TexturesDelta},
    epaint::ClippedShape,
};

/// What the last frame drew, and the pictures and letters it was drawn with.
#[derive(Default)]
pub struct Paper {
    textures: HashMap<TextureId, ([usize; 2], Vec<Color32>)>,
    pub shapes: Vec<ClippedShape>,
}

impl Paper {
    pub fn take(&mut self, mut delta: TexturesDelta, shapes: Vec<ClippedShape>) {
        for (id, changes) in delta.set.drain() {
            for change in changes {
                let ImageData::Color(image) = change.image;
                let Some([left, top]) = change.pos else {
                    self.textures.insert(id, (image.resolution(), image.pixels().to_vec()));
                    continue;
                };
                let (size, dots) = self.textures.get_mut(&id).expect("a part of a texture that isn't there");
                for (y, line) in image.pixels().chunks_exact(image.resolution()[0]).enumerate() {
                    let start = (top + y) * size[0] + left;
                    dots[start..start + line.len()].copy_from_slice(line);
                }
            }
        }
        for id in delta.free.drain() {
            self.textures.remove(&id);
        }
        self.shapes = shapes;
    }

    /// This many points of the frame from the top left, `scale` dots to a point, on a plain colour.
    pub fn draw(&self, ctx: &egui::Context, size: Vec2, scale: f32, back: Color32) -> image::RgbaImage {
        let wide = (size * scale).round();
        let mut out = Sheet { wide: wide.x as usize, high: wide.y as usize, dots: vec![floats(back); wide.x as usize * wide.y as usize] };
        for ClippedPrimitive { clip_rect, primitive } in ctx.tessellate(self.shapes.clone(), scale) {
            let Primitive::Mesh(mesh) = primitive else { continue };
            let clip = Rect::from_min_max((clip_rect.min.to_vec2() * scale).round().to_pos2(), (clip_rect.max.to_vec2() * scale).round().to_pos2());
            out.fill(&mesh, clip, scale, &self.textures[&mesh.texture_id]);
        }
        image::RgbaImage::from_fn(out.wide as u32, out.high as u32, |x, y| image::Rgba(out.dots[y as usize * out.wide + x as usize].map(|c| (c * 255.0).round().clamp(0.0, 255.0) as u8)))
    }
}

fn floats(colour: Color32) -> [f32; 4] {
    colour.to_array().map(|c| f32::from(c) / 255.0)
}

struct Sheet {
    wide: usize,
    high: usize,
    dots: Vec<[f32; 4]>,
}

impl Sheet {
    fn fill(&mut self, mesh: &Mesh, clip: Rect, scale: f32, texture: &([usize; 2], Vec<Color32>)) {
        let clip = clip.intersect(Rect::from_min_size(Pos2::ZERO, vec2(self.wide as f32, self.high as f32)));
        for three in mesh.indices.chunks_exact(3) {
            let mut corners = [0, 1, 2].map(|i| &mesh.vertices[three[i] as usize]);
            let mut at = corners.map(|corner| corner.pos * scale);
            let cross = |a: Pos2, b: Pos2, p: Pos2| (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x);
            let mut area = cross(at[0], at[1], at[2]);
            if area == 0.0 {
                continue;
            }
            if area < 0.0 {
                corners.swap(1, 2);
                at.swap(1, 2);
                area = -area;
            }
            let colours = corners.map(|corner| floats(corner.color));
            let around = Rect::from_points(&at).intersect(clip);
            if !around.is_positive() {
                continue;
            }
            for y in around.top().floor() as usize..(around.bottom().ceil() as usize).min(self.high) {
                for x in around.left().floor() as usize..(around.right().ceil() as usize).min(self.wide) {
                    let middle = pos2(x as f32 + 0.5, y as f32 + 0.5);
                    if !clip.contains(middle) {
                        continue;
                    }
                    // How much each corner counts. A dot right on the edge of two triangles belongs to only one of them.
                    let part = [(1, 2), (2, 0), (0, 1)].map(|(a, b)| {
                        let (way, much) = (at[b] - at[a], cross(at[a], at[b], middle));
                        let mine = way.y < 0.0 || (way.y == 0.0 && way.x > 0.0);
                        if much > 0.0 || (much == 0.0 && mine) { much / area } else { -1.0 }
                    });
                    if part.iter().any(|part| *part < 0.0) {
                        continue;
                    }
                    let mix = |of: [f32; 3]| of[0] * part[0] + of[1] * part[1] + of[2] * part[2];
                    let dot = looked_up(texture, mix(corners.map(|c| c.uv.x)), mix(corners.map(|c| c.uv.y)));
                    let ink: [f32; 4] = std::array::from_fn(|i| dot[i] * mix([colours[0][i], colours[1][i], colours[2][i]]));
                    let under = &mut self.dots[y * self.wide + x];
                    *under = std::array::from_fn(|i| ink[i] + under[i] * (1.0 - ink[3]));
                }
            }
        }
    }
}

/// Between the four nearest dots of a texture.
fn looked_up((size, dots): &([usize; 2], Vec<Color32>), u: f32, v: f32) -> [f32; 4] {
    let (x, y) = (u * size[0] as f32 - 0.5, v * size[1] as f32 - 0.5);
    let dot = |x: f32, y: f32| floats(dots[(y.max(0.0) as usize).min(size[1] - 1) * size[0] + (x.max(0.0) as usize).min(size[0] - 1)]);
    let (left, top) = (x.floor(), y.floor());
    let (right, down) = (x - left, y - top);
    let four = [(dot(left, top), (1.0 - right) * (1.0 - down)), (dot(left + 1.0, top), right * (1.0 - down)), (dot(left, top + 1.0), (1.0 - right) * down), (dot(left + 1.0, top + 1.0), right * down)];
    std::array::from_fn(|i| four.iter().map(|(dot, part)| dot[i] * part).sum())
}

pub const WALL: Color32 = Color32::from_rgb(0x4A, 0x45, 0x66);

/// `STASH_PICTURES=<folder> cargo test pictures -- --ignored`
#[test]
#[ignore = "only when pictures are wanted"]
fn pictures() {
    let folder = PathBuf::from(std::env::var_os("STASH_PICTURES").expect("STASH_PICTURES says where they go"));
    let save = |name: &str, s: &Screen| s.paper.draw(&s.ctx, s.size(), 2.0, WALL).save(folder.join(format!("{name}.png"))).unwrap();
    std::thread::scope(|all| {
        for (section, name) in [(Section::General, "1 general"), (Section::Popup, "2 popup"), (Section::Security, "3 security"), (Section::About, "5 about")] {
            let save = &save;
            all.spawn(move || {
                let mut s = made_up();
                s.settings(section);
                save(name, &s);
                if section != Section::About {
                    s.scroll(-900.0);
                    save(&format!("{name} below"), &s);
                }
            });
        }
        all.spawn(|| {
            let mut s = made_up();
            for (name, stage) in [("found", renew::Stage::Found), ("getting", renew::Stage::Getting(62)), ("trouble", renew::Stage::Trouble("No internet".into())), ("done", renew::Stage::Done)] {
                tests::found(&s, stage);
                for (page, title) in [(Page::List, "list"), (Page::News, "page")] {
                    s.app.go(page);
                    s.wait(3);
                    save(&format!("update {name} {title}"), &s);
                }
            }
            s.settings(Section::About);
            save("update about", &s);
            s.app.lock_up(true);
            tests::found(&s, renew::Stage::Found);
            s.app.go(Page::Locked);
            s.wait(3);
            save("update locked", &s);
        });
        all.spawn(|| {
            let mut s = made_up();
            save("0 popup", &s);
            s.event(Event::Menu);
            save("0 menu", &s);
            tests::found(&s, renew::Stage::Found);
            s.wait(3);
            save("0 menu update", &s);
            s.app.lock_up(true);
            s.event(Event::Menu);
            save("0 menu locked", &s);
            let mut s = made_up();
            s.app.settings.icon_settings = true;
            s.settings(Section::About);
            save("5 about with quit", &s);
            let mut s = made_up();
            s.settings(Section::Import);
            save("4 backup", &s);
        });
        all.spawn(|| {
            let mut s = made_up();
            s.app.settings.second = Some(std::env::temp_dir().join("Backups"));
            s.settings(Section::Import);
            save("4 backup elsewhere", &s);
            s.settings(Section::Security);
            s.click("New passwords");
            s.wait(2);
            save("6 new passwords", &s);
            s.settings(Section::Security);
            s.click("Easy to guess");
            save("7 easy", &s);
            s.settings(Section::About);
            s.click("Keys in the popup");
            save("8 keys", &s);
            s.settings(Section::General);
            s.click("Open from anywhere");
            save("9 shortcuts", &s);
            s.click("Others");
            save("9 listening", &s);
            s.keys(&[Key::Escape]);
            s.app.settings.sounds = true;
            s.app.settings.still = false;
            s.app.settle();
            s.click("After copying: Show");
            s.wait(4);
            save("m1 choice", &s);
            s.settings(Section::Security);
            s.wait(8);
            save("m2 numbers", &s);
            s.time += 1.0;
            s.wait(2);
            s.click("New passwords");
            s.time += 1.0;
            s.wait(2);
            s.click("Make another");
            s.wait(8);
            save("m3 letters", &s);
        });
    });
}

/// Every way the popup can look.
#[test]
#[ignore = "makes pictures to look at, where STASH_PICTURES says"]
fn popup_pictures() {
    let folder = PathBuf::from(std::env::var_os("STASH_PICTURES").unwrap());
    let save = |name: &str, s: &Screen| s.paper.draw(&s.ctx, s.app.size, 2.0, WALL).save(folder.join(format!("{name}.png"))).unwrap();
    let mut s = tests::some();
    s.wait(3);
    save("a list", &s);
    s.keys(&[Key::ArrowDown, Key::ArrowDown, Key::ArrowDown]);
    s.wait(2);
    save("a list, further", &s);
    s.scroll(-900.0);
    save("a list, at the end", &s);
    s.click("2FA");
    s.wait(2);
    save("b codes", &s);
    s.click("Passwords");
    s.click("Show as tiles");
    s.wait(2);
    save("c tiles", &s);
    s.write("netf");
    s.wait(2);
    save("d one found", &s);
    s.keys(&[Key::ArrowRight]);
    s.wait(3);
    save("e opened", &s);
    s.click("Show password");
    s.wait(3);
    save("e opened, shown", &s);
    s.keys(&[Key::ArrowLeft]);
    s.keys(&[Key::Escape]);
    s.write("disc");
    s.wait(2);
    save("d two found", &s);
    s.keys(&[Key::ArrowRight]);
    s.wait(3);
    save("e opened with code", &s);
    s.keys(&[Key::ArrowLeft]);
    s.keys(&[Key::Escape]);
    s.write("zzz");
    s.wait(2);
    save("d nothing found", &s);
    s.keys(&[Key::Escape]);
    s.app.settings.after = After::Stay;
    s.click("GitHub");
    save("f copied tile", &s);
    let mut s = tests::some();
    s.app.settings.after = After::Code;
    s.keys(&[Key::ArrowDown, Key::Enter]);
    save("f copied", &s);
    std::thread::sleep(Duration::from_millis(800));
    s.wait(3);
    save("g its code", &s);
    let mut s = tests::some();
    s.app.settings.hide_codes = true;
    s.click("2FA");
    s.click("Copy the GitHub code");
    save("f copied code", &s);
    let mut s = tests::some();
    s.app.lock_up(false);
    s.app.go(Page::List);
    s.wait(3);
    save("h locked, codes", &s);
    s.click("Passwords");
    s.wait(3);
    save("h locked, passwords", &s);
    let mut s = tests::empty();
    s.wait(3);
    save("i nothing yet", &s);
    let mut s = tests::some();
    s.app.contents.accounts.clear();
    s.app.rebuild();
    s.click("2FA");
    s.wait(3);
    save("i no codes yet", &s);
    let mut s = tests::some();
    tests::found(&s, renew::Stage::Found);
    s.app.contents.groups = vec![Group { name: "Work".into(), colour: 1, members: ["id Slack alex@example.com", "id Figma alex@example.com"].map(String::from).into() }];
    s.write("wor");
    s.wait(3);
    save("j group hint", &s);
    s.write("k");
    s.wait(3);
    save("j group", &s);
    s.settings(Section::Popup);
    s.wait(3);
    s.paper.draw(&s.ctx, s.size(), 2.0, WALL).save(folder.join("k settings.png")).unwrap();
    s.app.settings.tiles = true;
    s.wait(3);
    s.paper.draw(&s.ctx, s.size(), 2.0, WALL).save(folder.join("k settings, tiles.png")).unwrap();
}

/// A made-up store for trying the program itself, in the folder STASH_STORE. Its password is "correct horse".
#[test]
#[ignore = "makes a store to try, where STASH_STORE says"]
fn store_to_try() {
    let folder = PathBuf::from(std::env::var_os("STASH_STORE").unwrap());
    std::fs::create_dir_all(&folder).unwrap();
    let mut s = tests::some();
    s.app.save().unwrap();
    std::fs::copy(s.app.vault_path(), folder.join("vault.dat")).unwrap();
}

/// The card that asks about new versions: `STASH_PICTURES=<folder> cargo test only_the_question -- --ignored`
#[test]
#[ignore = "makes pictures to look at, where STASH_PICTURES says"]
fn only_the_question() {
    let folder = PathBuf::from(std::env::var_os("STASH_PICTURES").unwrap());
    std::fs::create_dir_all(&folder).unwrap();
    let mut s = made_up();
    s.app.updates.pretend_new();
    s.event(Event::Opened);
    s.wait(3);
    s.paper.draw(&s.ctx, s.app.size, 2.0, WALL).save(folder.join("asks.png")).unwrap();
    s.app.updates.answer(renew::Answer::Itself);
    s.settings(Section::About);
    s.paper.draw(&s.ctx, s.size(), 2.0, WALL).save(folder.join("asks about.png")).unwrap();
}

/// Synthetic fixtures only, using the same egui draw functions as the app.
#[cfg(windows)]
#[test]
#[ignore = "CI visual comparison"]
fn stash_gallery() {
    crate::TEST_HOST.set(true);
    set_theme(true, [[20,20,23], [38,38,42], [67,67,72], [246,246,248], [177,177,183], [125,163,246], [12,22,44], [57,57,62]]);
    let dir = PathBuf::from(std::env::var_os("STASH_PICTURES").unwrap());
    std::fs::create_dir_all(&dir).unwrap();
    let save = |name: &str, s: &Screen| {
        let size = if s.app.in_settings { s.size() } else { s.app.size };
        s.paper.draw(&s.ctx, size, 2.0, WALL).save(dir.join(format!("{name}.png"))).unwrap();
    };
    let mut list = tests::some();
    save("passwords", &list);
    list.click("2FA");
    list.wait(4);
    save("codes", &list);
    list.click("Search");
    list.wait(4);
    save("search", &list);
    list.click("Close search");
    let mut blank = tests::empty();
    blank.wait(4);
    save("empty", &blank);
    blank.click("2FA");
    blank.wait(4);
    save("empty-codes", &blank);
    list.settings(Section::Passwords);
    list.app.new_entry_for("Example".to_string());
    list.wait(4);
    save("edit", &list);
    let mut sync = tests::some();
    sync.settings(Section::Phone);
    sync.wait(4);
    save("sync", &sync);
    blank.app.lock_up(true);
    blank.app.go(Page::Locked);
    blank.wait(4);
    save("locked", &blank);
    crate::TEST_HOST.set(false);
}
