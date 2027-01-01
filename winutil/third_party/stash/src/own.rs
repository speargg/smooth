//! Logos of someone's own: a picture made as small as the others, and the names and sites it goes with.
//!
//! They're kept in the store itself, so they're in every backup and nobody can tell from the files beside it what someone has. All of them
//! are in the part with the passwords. The part with the codes, which may stay open on this PC, has only those a code is shown with.
//!
//! The pictures come from anywhere, so they're read with limits, and what's kept is drawn anew: nothing of the file itself is.

use crate::{icons::{self, SIZE}, logins::Passwords, rows, vault::Contents};
use base64::{Engine, engine::general_purpose::STANDARD};
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits, Rgba32FImage, RgbaImage, imageops};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use sha2::{Digest, Sha256};
use std::{collections::{HashMap, HashSet}, io::Cursor, path::Path};

/// What a chosen one is kept as starts with this.
pub const KEPT: &str = "own:";
/// More than this are too many to look through, and make every save slow.
pub const MOST: usize = 300;
/// The kinds of picture there's something here to read with.
pub const KINDS: [&str; 6] = ["png", "jpg", "jpeg", "webp", "bmp", "ico"];
const LARGEST_FILE: u64 = 20 << 20;
const LARGEST_SIDE: u32 = 8192;
/// A name this long may also begin a title: "Acme Tools" goes with "Acme Tools staff". Shorter ones are often words like "Bank".
const BEGINS: usize = 6;

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Logo {
    /// Goes by the picture, so the same one twice is one.
    pub id: String,
    pub name: String,
    /// Other names and sites it goes with.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub also: Vec<String>,
    /// A lossless WebP, `SIZE` by `SIZE`.
    #[serde(serialize_with = "to_text", deserialize_with = "from_text")]
    picture: Vec<u8>,
}

fn to_text<S: Serializer>(bytes: &[u8], to: S) -> Result<S::Ok, S::Error> {
    to.serialize_str(&STANDARD.encode(bytes))
}

/// One that can't be read is a logo less, and no reason not to open the rest.
fn from_text<'de, D: Deserializer<'de>>(from: D) -> Result<Vec<u8>, D::Error> {
    Ok(STANDARD.decode(String::deserialize(from)?).unwrap_or_default())
}

impl Logo {
    /// From a file with any picture. `name` may have more names and sites after commas.
    pub fn make(bytes: &[u8], name: &str) -> Result<Self, String> {
        Self::drawn(&read(bytes)?, name)
    }

    pub fn drawn(picture: &RgbaImage, name: &str) -> Result<Self, String> {
        let drawn = draw(picture).ok_or("That picture is empty.")?;
        let mut picture = Vec::new();
        drawn.write_to(&mut Cursor::new(&mut picture), ImageFormat::WebP).map_err(|_| DAMAGED)?;
        let id = Sha256::digest(drawn.as_raw()).iter().take(8).map(|b| format!("{b:02x}")).collect();
        let mut logo = Self { id, picture, ..Default::default() };
        logo.call(name);
        Ok(logo)
    }

    /// From a file, named after it.
    pub fn from_file(path: &Path) -> Result<Self, String> {
        let failed = |_| "That picture couldn't be opened.";
        if std::fs::metadata(path).map_err(failed)?.len() > LARGEST_FILE {
            return Err(TOO_LARGE.into());
        }
        let name = path.file_stem().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        Self::make(&std::fs::read(path).map_err(failed)?, &name)
    }

    /// Takes the names from "Acme, Acme Shop, acme.example".
    pub fn call(&mut self, names: &str) {
        let mut all = names.split([',', ';', '\n']).map(|name| name.trim().chars().take(80).collect::<String>()).filter(|name| !name.is_empty());
        self.name = all.next().unwrap_or_default();
        self.also = all.take(20).collect();
    }

    /// All of them the way `call` takes them, without the first.
    pub fn others(&self) -> String {
        self.also.join(", ")
    }

    pub fn names(&self) -> impl Iterator<Item = &String> {
        std::iter::once(&self.name).chain(&self.also).filter(|name| !name.is_empty())
    }

    pub fn pixels(&self) -> Option<Vec<u8>> {
        let picture = open(&self.picture, SIZE as u32).ok()?.into_rgba8();
        (picture.dimensions() == (SIZE as u32, SIZE as u32)).then(|| picture.into_raw())
    }
}

/// The pictures in a folder, by name. A folder that isn't there has none.
pub fn in_folder(folder: &Path) -> Vec<Logo> {
    let mut paths: Vec<_> = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|file| file.path()).filter(|path| is_picture(path)).collect();
    paths.sort();
    paths.truncate(MOST);
    paths.iter().filter_map(|path| Logo::from_file(path).ok()).collect()
}

/// Is it a file with a picture, going by its name?
pub fn is_picture(path: &Path) -> bool {
    path.extension().and_then(|kind| kind.to_str()).is_some_and(|kind| KINDS.iter().any(|known| kind.eq_ignore_ascii_case(known)))
}

// ---------------------------------------------------------------- reading and drawing

const TOO_LARGE: &str = "That picture is too large.";
const UNKNOWN: &str = "That doesn't work. PNG, JPG, WebP and ICO do.";
const DAMAGED: &str = "That picture is damaged.";

fn open(bytes: &[u8], side: u32) -> Result<DynamicImage, String> {
    let mut reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format().map_err(|_| UNKNOWN)?;
    if !matches!(reader.format(), Some(ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP | ImageFormat::Bmp | ImageFormat::Ico)) {
        return Err(UNKNOWN.into());
    }
    let mut limits = Limits::default();
    (limits.max_image_width, limits.max_image_height, limits.max_alloc) = (Some(side), Some(side), Some(320 << 20));
    reader.limits(limits);
    let failed = |e: image::ImageError| if matches!(e, image::ImageError::Limits(_)) { TOO_LARGE } else { DAMAGED };
    let mut decoder = reader.into_decoder().map_err(failed)?;
    // Not every kind keeps to the limits by itself.
    let (wide, high) = decoder.dimensions();
    if wide > side || high > side {
        return Err(TOO_LARGE.into());
    }
    let way = decoder.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut picture = DynamicImage::from_decoder(decoder).map_err(failed)?;
    picture.apply_orientation(way);
    Ok(picture)
}

fn read(bytes: &[u8]) -> Result<RgbaImage, String> {
    if bytes.len() as u64 > LARGEST_FILE {
        return Err(TOO_LARGE.into());
    }
    // What reads them has never been seen to panic, but a picture is no reason for all of this to stop.
    std::panic::catch_unwind(|| open(bytes, LARGEST_SIDE).map(DynamicImage::into_rgba8)).unwrap_or_else(|_| Err(DAMAGED.into()))
}

/// How bright a colour looks, from 0 to 1.
fn light(p: [f32; 4]) -> f32 {
    0.2126 * p[0].powf(2.2) + 0.7152 * p[1].powf(2.2) + 0.0722 * p[2].powf(2.2)
}

/// Fits it in the square the other logos have, so that it can be seen on near-black: what's see-through around it goes, a picture without
/// any gets round corners, and a dark drawing gets a white tile.
fn draw(picture: &RgbaImage) -> Option<RgbaImage> {
    let (wide, high) = picture.dimensions();
    let (mut left, mut top, mut right, mut bottom) = (wide, high, 0, 0);
    let mut solid = true;
    for (x, y, dot) in picture.enumerate_pixels() {
        if dot.0[3] > 20 {
            (left, top, right, bottom) = (left.min(x), top.min(y), right.max(x + 1), bottom.max(y + 1));
        }
        solid &= dot.0[3] > 250;
    }
    if left >= right {
        return None;
    }
    if solid {
        // The middle of a photo. A wide logo on one colour keeps all of itself instead.
        let edge = *picture.get_pixel(0, 0);
        let alike = |dot: &image::Rgba<u8>| dot.0.iter().zip(edge.0).all(|(a, b)| a.abs_diff(b) < 12);
        let plain = (0..wide).all(|x| alike(picture.get_pixel(x, 0)) && alike(picture.get_pixel(x, high - 1))) && (0..high).all(|y| alike(picture.get_pixel(0, y)) && alike(picture.get_pixel(wide - 1, y)));
        let whole = SIZE as f32;
        let out = if plain {
            let mut tile = Rgba32FImage::from_pixel(SIZE as u32, SIZE as u32, image::Rgba(edge.0.map(|c| f32::from(c) / 255.0)));
            place(&mut tile, &scaled(picture, (0, 0, wide, high), whole));
            tile
        } else {
            let side = wide.min(high);
            scaled(picture, ((wide - side) / 2, (high - side) / 2, side, side), whole)
        };
        return Some(finished(&rounded(out)));
    }
    let around = (left, top, right - left, bottom - top);
    let mut small = scaled(picture, around, SIZE as f32);
    let seen: Vec<[f32; 4]> = small.pixels().filter(|p| p.0[3] > 0.5).map(|p| p.0.map(|c| c / p.0[3])).collect();
    let bright = seen.iter().map(|p| light(*p)).sum::<f32>() / seen.len().max(1) as f32;
    let brightest = seen.iter().map(|p| light(*p)).fold(0.0, f32::max);
    let mut out = Rgba32FImage::new(SIZE as u32, SIZE as u32);
    if bright < 0.055 && brightest < 0.3 {
        out.pixels_mut().for_each(|p| p.0 = [0.96, 0.96, 0.96, 1.0]);
        out = rounded(out);
        small = scaled(picture, around, SIZE as f32 * 0.72);
    }
    place(&mut out, &small);
    Some(finished(&out))
}

/// A part of it with its longer side this long. Colours are multiplied by how solid they are, so what's see-through doesn't bleed in.
fn scaled(picture: &RgbaImage, (left, top, wide, high): (u32, u32, u32, u32), side: f32) -> Rgba32FImage {
    // Large ones are averaged down first, a dot at a time, so that there's never a second large one.
    let step = (wide.max(high) as f32 / (side * 4.0)).floor().max(1.0) as u32;
    let mut first = Rgba32FImage::new(wide.div_ceil(step), high.div_ceil(step));
    for (x, y, out) in first.enumerate_pixels_mut() {
        let (xs, ys) = (x * step..((x + 1) * step).min(wide), y * step..((y + 1) * step).min(high));
        let many = (xs.len() * ys.len()) as f32;
        for (x, y) in ys.flat_map(|y| xs.clone().map(move |x| (x, y))) {
            let [r, g, b, a] = picture.get_pixel(left + x, top + y).0.map(|c| f32::from(c) / 255.0);
            for (sum, c) in out.0.iter_mut().zip([r * a, g * a, b * a, a]) {
                *sum += c / many;
            }
        }
    }
    let k = side / first.width().max(first.height()) as f32;
    let size = |length: u32| ((length as f32 * k).round() as u32).max(1);
    let mut out = imageops::resize(&first, size(first.width()), size(first.height()), imageops::FilterType::Lanczos3);
    for p in out.pixels_mut() {
        let a = p.0[3].clamp(0.0, 1.0);
        p.0 = [p.0[0].clamp(0.0, a), p.0[1].clamp(0.0, a), p.0[2].clamp(0.0, a), a];
    }
    out
}

/// In the middle, over what's there.
fn place(on: &mut Rgba32FImage, what: &Rgba32FImage) {
    let (left, top) = ((on.width() - what.width()) / 2, (on.height() - what.height()) / 2);
    for (x, y, p) in what.enumerate_pixels() {
        let under = on.get_pixel_mut(left + x, top + y);
        let rest = 1.0 - p.0[3];
        under.0 = std::array::from_fn(|i| p.0[i] + under.0[i] * rest);
    }
}

fn rounded(mut tile: Rgba32FImage) -> Rgba32FImage {
    let (half, round) = (SIZE as f32 / 2.0, SIZE as f32 * 0.23);
    for (x, y, p) in tile.enumerate_pixels_mut() {
        let out = |at: u32| ((at as f32 + 0.5 - half).abs() - (half - round)).max(0.0);
        let inside = (round + 0.5 - out(x).hypot(out(y))).clamp(0.0, 1.0);
        p.0 = p.0.map(|c| c * inside);
    }
    tile
}

fn finished(picture: &Rgba32FImage) -> RgbaImage {
    RgbaImage::from_fn(picture.width(), picture.height(), |x, y| {
        let [r, g, b, a] = picture.get_pixel(x, y).0;
        let whole = |c: f32| (c.clamp(0.0, 1.0) * 255.0).round() as u8;
        image::Rgba(if a <= 0.0 { [0; 4] } else { [whole(r / a), whole(g / a), whole(b / a), whole(a)] })
    })
}

// ---------------------------------------------------------------- which one goes with what

/// Some logos, and where to find each.
#[derive(Default)]
pub struct Shelf {
    pub logos: Vec<Logo>,
    names: HashMap<String, usize>,
    sites: HashMap<String, usize>,
}

impl Shelf {
    pub fn new(logos: Vec<Logo>) -> Self {
        let (mut names, mut sites) = (HashMap::new(), HashMap::new());
        for (at, logo) in logos.iter().enumerate() {
            for name in logo.names() {
                if name.contains('.') && !name.contains(' ') {
                    sites.entry(rows::whole_host(name)).or_insert(at);
                }
                let name = icons::squash(name);
                if !name.is_empty() {
                    names.entry(name).or_insert(at);
                }
            }
        }
        Self { logos, names, sites }
    }

    /// The one that's exactly for this title or site.
    pub fn find(&self, title: &str, bare: &str, host: &str) -> Option<usize> {
        if self.logos.is_empty() {
            return None;
        }
        let under = |host: &str| std::iter::successors(Some(host), |rest| rest.split_once('.').map(|(_, rest)| rest)).find_map(|rest| self.sites.get(rest));
        self.names.get(title).or_else(|| self.names.get(bare)).or_else(|| under(host)).copied()
    }

    /// The one whose name the title begins with, the longest first. `words` are squashed already.
    pub fn begins(&self, words: &[String]) -> Option<usize> {
        if self.logos.is_empty() {
            return None;
        }
        (1..words.len()).rev().map(|n| words[..n].concat()).filter(|start| start.chars().count() >= BEGINS).find_map(|start| self.names.get(&start)).copied()
    }

    pub fn by_id(&self, id: &str) -> Option<usize> {
        self.logos.iter().position(|logo| logo.id == id)
    }

    pub fn by_name(&self, name: &str) -> Option<usize> {
        self.names.get(&icons::squash(name)).copied()
    }
}

/// Every logo there is, whether the passwords are open or not.
pub fn all(contents: &Contents, passwords: Option<&Passwords>) -> Vec<Logo> {
    let first = passwords.map_or(&[][..], |open| &open.logos);
    let more = contents.logos.iter().filter(|logo| !first.iter().any(|known| known.id == logo.id));
    first.iter().chain(more).cloned().collect()
}

/// Adds one, or its names to the one that's there already. False if there's no room.
pub fn add(contents: &mut Contents, passwords: Option<&mut Passwords>, new: Logo) -> bool {
    let logos = match passwords {
        Some(open) => {
            open.logos_gone.retain(|gone| *gone != new.id);
            &mut open.logos
        }
        None => &mut contents.logos,
    };
    if let Some(known) = logos.iter_mut().find(|logo| logo.id == new.id) {
        for name in new.names() {
            if !known.names().any(|n| icons::squash(n) == icons::squash(name)) {
                known.also.push(name.clone());
            }
        }
        return true;
    }
    let room = logos.len() < MOST;
    if room {
        logos.insert(0, new);
    }
    room
}

/// Takes in the ones from a copy. One that was removed here only comes back if something's shown with it.
pub fn bring(contents: &mut Contents, passwords: &mut Passwords, logos: &[Logo]) {
    let logins = passwords.logins.iter().map(|login| &login.icon);
    let picked: HashSet<String> = logins.chain(contents.accounts.iter().map(|account| &account.icon)).filter_map(|icon| Some(icon.as_deref()?.strip_prefix(KEPT)?.to_owned())).collect();
    let gone = passwords.logos_gone.clone();
    // The last one added comes first.
    for logo in logos.iter().rev().filter(|logo| picked.contains(&logo.id) || !gone.contains(&logo.id)) {
        add(contents, Some(passwords), logo.clone());
    }
}

pub fn remove(contents: &mut Contents, passwords: Option<&mut Passwords>, id: &str) {
    contents.logos.retain(|logo| logo.id != id);
    if let Some(open) = passwords {
        open.logos.retain(|logo| logo.id != id);
        // It may still be in the folder they're taken from.
        if !open.logos_gone.iter().any(|gone| gone == id) {
            open.logos_gone.push(id.to_owned());
        }
    }
}

/// Puts each where it belongs, now that the passwords are open: all of them there, and with the codes only what a code is shown with. The
/// names that aren't a code's say what the passwords are for, so those don't go along.
pub fn sort(contents: &mut Contents, passwords: &mut Passwords) {
    for logo in std::mem::take(&mut contents.logos) {
        if !passwords.logos.iter().any(|known| known.id == logo.id) && passwords.logos.len() < MOST {
            passwords.logos.push(logo);
        }
    }
    if passwords.logos.is_empty() {
        return;
    }
    let codes = || contents.accounts.iter().chain(&contents.removed);
    let mut titles = HashSet::new();
    for (title, bare, words) in codes().map(|account| icons::parts(account.title())) {
        titles.extend((1..words.len()).map(|n| words[..n].concat()).filter(|start| start.chars().count() >= BEGINS));
        titles.extend([title, bare]);
    }
    let goes = |name: &String| titles.contains(&icons::squash(name));
    contents.logos = passwords.logos.iter().filter_map(|logo| {
        let mut names = logo.names().filter(|name| goes(name)).cloned();
        let name = names.next();
        let picked = codes().any(|account| account.icon.as_deref().and_then(|kept| kept.strip_prefix(KEPT)) == Some(&logo.id));
        (picked || name.is_some()).then(|| Logo { name: name.unwrap_or_default(), also: names.collect(), ..logo.clone() })
    }).collect();
}
