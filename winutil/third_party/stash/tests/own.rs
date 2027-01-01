//! Logos of someone's own: what any file at all can do to it, what goes with what, and which part of the store they're in.

use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};
use stash::{
    icons::{self, SIZE},
    logins::{Login, Passwords},
    otp::Account,
    own::{self, Logo},
    vault::{self, Contents, Lock},
};
use std::io::Cursor;

fn file(picture: &RgbaImage, kind: ImageFormat) -> Vec<u8> {
    let mut out = Vec::new();
    let picture = DynamicImage::ImageRgba8(picture.clone());
    let picture = if kind == ImageFormat::Jpeg { picture.to_rgb8().into() } else { picture };
    picture.write_to(&mut Cursor::new(&mut out), kind).unwrap();
    out
}

fn plain(wide: u32, high: u32, colour: [u8; 4]) -> RgbaImage {
    RgbaImage::from_pixel(wide, high, Rgba(colour))
}

/// A dot in the middle on nothing.
fn dot(side: u32, colour: [u8; 4]) -> RgbaImage {
    RgbaImage::from_fn(side, side, |x, y| {
        let far = |v: u32| (v as f32 - side as f32 / 2.0).abs();
        Rgba(if far(x).hypot(far(y)) < side as f32 / 4.0 { colour } else { [0; 4] })
    })
}

fn logo(shade: u8, name: &str) -> Logo {
    Logo::make(&file(&plain(60, 60, [shade, 90, 200, 255]), ImageFormat::Png), name).unwrap()
}

fn at(logo: &Logo, x: usize, y: usize) -> [u8; 4] {
    logo.pixels().unwrap()[(y * SIZE + x) * 4..][..4].try_into().unwrap()
}

const KINDS: [ImageFormat; 5] = [ImageFormat::Png, ImageFormat::Jpeg, ImageFormat::WebP, ImageFormat::Bmp, ImageFormat::Ico];

#[test]
fn every_kind_of_picture() {
    for kind in KINDS {
        let logo = Logo::make(&file(&plain(200, 200, [230, 60, 60, 255]), kind), "Acme").unwrap_or_else(|why| panic!("{kind:?}: {why}"));
        assert_eq!(logo.pixels().unwrap().len(), SIZE * SIZE * 4);
        let middle = at(&logo, 26, 26);
        assert!(middle[0] > 200 && middle[1] < 90 && middle[3] == 255, "{kind:?} {middle:?}");
        assert_eq!(at(&logo, 0, 0)[3], 0, "round corners");
    }
}

#[test]
fn how_it_is_drawn() {
    // What's see-through around it goes.
    let small = Logo::make(&file(&dot(400, [250, 200, 40, 255]), ImageFormat::Png), "a").unwrap();
    assert!(at(&small, 26, 1)[3] > 100 && at(&small, 1, 1)[3] == 0);
    assert_eq!(&at(&small, 26, 26)[..3], [250, 200, 40]);
    // A black drawing can't be seen on black, so it gets a white tile.
    let dark = Logo::make(&file(&dot(400, [0, 0, 0, 255]), ImageFormat::Png), "a").unwrap();
    assert!(at(&dark, 26, 3)[0] > 230 && at(&dark, 26, 26)[0] < 10);
    // A wide logo on one colour keeps its ends, and of a wide photo the middle counts.
    let mut wide = plain(400, 100, [255; 4]);
    (0..100).for_each(|i| (30..70).for_each(|y| wide.put_pixel(10 + i % 20, y, Rgba([200, 0, 0, 255]))));
    let wide = Logo::make(&file(&wide, ImageFormat::Png), "a").unwrap();
    assert!(at(&wide, 2, 26)[1] < 120, "{:?}", at(&wide, 2, 26));
    let photo = RgbaImage::from_fn(300, 100, |x, _| Rgba(if (100..200).contains(&x) { [0, 200, 0, 255] } else { [200, 0, 0, 255] }));
    let photo = Logo::make(&file(&photo, ImageFormat::Png), "a").unwrap();
    assert!(at(&photo, 2, 26)[1] > 150 && at(&photo, 49, 26)[1] > 150);
    // Tiny, thin and large ones.
    for (w, h) in [(1, 1), (16, 16), (1, 900), (900, 1), (3000, 2000)] {
        assert!(Logo::make(&file(&plain(w, h, [40, 120, 240, 255]), ImageFormat::Png), "a").unwrap().pixels().is_some(), "{w} {h}");
    }
}

#[test]
fn files_that_are_no_picture() {
    for bytes in [&b""[..], b"hello", b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>", b"GIF89a\x01\0\x01\0\0\0\0;", &[0; 4000], b"\x89PNG\r\n\x1a\n", b"MZ\x90\0"] {
        assert!(Logo::make(bytes, "a").is_err());
    }
    assert!(Logo::make(&file(&plain(50, 50, [9, 9, 9, 0]), ImageFormat::Png), "a").is_err_and(|why| why.contains("empty")));
    assert!(Logo::make(&vec![1; (20 << 20) + 1], "a").is_err_and(|why| why.contains("too large")));
    // One that says it's enormous is turned away by that alone.
    let mut huge = file(&plain(4, 4, [9, 9, 9, 255]), ImageFormat::Bmp);
    huge[18..26].copy_from_slice(&[0, 0, 1, 0, 0, 0, 1, 0]);
    let start = std::time::Instant::now();
    assert!(Logo::make(&huge, "a").is_err());
    assert!(start.elapsed().as_secs() < 2);
}

/// Cut short anywhere or with a few bytes changed, it's read or refused, and nothing worse.
#[test]
fn damaged_pictures() {
    let picture = RgbaImage::from_fn(40, 40, |x, y| Rgba([(x * 6) as u8, (y * 6) as u8, (x * y) as u8, 255 - (x % 7) as u8 * 30]));
    std::thread::scope(|all| {
        for kind in KINDS {
            let bytes = file(&picture, kind);
            all.spawn(move || {
                for cut in (0..bytes.len()).step_by((bytes.len() / 60).max(1)) {
                    let _ = Logo::make(&bytes[..cut], "a");
                }
                let mut seed = 7u32;
                let mut next = |most: usize| {
                    seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    (seed >> 8) as usize % most
                };
                for _ in 0..400 {
                    let mut bad = bytes.clone();
                    for _ in 0..3 {
                        // Mostly near the start, which says how large everything is.
                        let spot = if next(2) == 0 { next(80.min(bad.len())) } else { next(bad.len()) };
                        bad[spot] = next(256) as u8;
                    }
                    if let Ok(logo) = Logo::make(&bad, "a") {
                        assert!(logo.pixels().is_some());
                    }
                }
            });
        }
    });
}

#[test]
fn an_address_with_a_port_goes_with_its_site() {
    icons::put(vec![logo(1, "Box, https://nas.home.example:5000/")]);
    assert!(icons::find("Files", "nas.home.example").is_some_and(icons::is_own));
}

#[test]
fn what_goes_with_what() {
    assert!(icons::put(vec![logo(1, "Pebble Bakery, pebble, shop.pebble.example"), logo(2, "Bank"), logo(3, "Google, https://www.Harbour.example/login")]));
    let name = |title: &str, host: &str| icons::find(title, host).and_then(icons::own).map(|own| own.name);
    for title in ["Pebble Bakery", "pebble bakery", "PEBBLE", "My Pebble Bakery login", "Pebble Bakery staff room"] {
        assert_eq!(name(title, "").as_deref(), Some("Pebble Bakery"), "{title}");
    }
    assert_eq!(name("Till", "shop.pebble.example").as_deref(), Some("Pebble Bakery"));
    assert_eq!(name("Till", "a.shop.pebble.example").as_deref(), Some("Pebble Bakery"));
    assert_eq!(name("Till", "pebble.example"), None);
    assert_eq!(name("Till", "notshop.pebble.example.evil.example"), None);
    assert_eq!(name("Till", "harbour.example").as_deref(), Some("Google"));
    // Someone's own wins, but a short everyday word has to be all of it.
    assert_eq!(name("Google", "").as_deref(), Some("Google"));
    assert_eq!(name("Bank", "").as_deref(), Some("Bank"));
    assert_eq!(name("Bank of the moon", ""), None);
    // Anything else finds what it always did.
    assert_eq!(icons::label(icons::find("Netflix", "").unwrap()), "netflix");
    // Chosen, it's found again wherever it is among them, and by its name if that's what was kept.
    let icon = icons::find("Bank", "").unwrap();
    let kept = icons::kept_as(icon);
    assert!(kept.starts_with(own::KEPT) && icons::chosen(&kept) == Some(icon));
    assert_eq!(icons::chosen("pebblebakery").and_then(icons::own).unwrap().name, "Pebble Bakery");
    assert!(icons::put(vec![logo(2, "Bank")]));
    assert!(!icons::put(vec![logo(2, "Bank")]));
    assert_eq!(icons::chosen(&kept).and_then(icons::own).unwrap().name, "Bank");
    assert!(icons::put(Vec::new()));
    assert_eq!((icons::chosen(&kept), icons::pixels(icon)), (None, None));
}

#[test]
fn added_changed_and_removed() {
    let (mut contents, mut passwords) = (Contents::default(), Passwords::default());
    assert!(own::add(&mut contents, Some(&mut passwords), logo(1, "One")));
    // The same picture again is the same logo with another name.
    assert!(own::add(&mut contents, Some(&mut passwords), logo(1, "Uno, one")));
    assert_eq!(passwords.logos.iter().map(|l| (l.name.as_str(), l.also.clone())).collect::<Vec<_>>(), [("One", vec!["Uno".to_owned()])]);
    let id = passwords.logos[0].id.clone();
    own::remove(&mut contents, Some(&mut passwords), &id);
    assert!(passwords.logos.is_empty() && passwords.logos_gone == [id]);
    assert!(own::add(&mut contents, Some(&mut passwords), logo(1, "One")) && passwords.logos_gone.is_empty());
    passwords.logos = (0..own::MOST).map(|i| { let mut logo = logo(1, "x"); logo.id = format!("{i}"); logo }).collect();
    assert!(!own::add(&mut contents, Some(&mut passwords), logo(9, "Too many")));
}

/// The codes may stay open on this PC, so what's with them mustn't say what the passwords are for.
#[test]
fn the_open_part_says_nothing_more() {
    let account = Account::from_key("Fern Garden", "sam", "GEZDGNBVGY3TQOJQ").unwrap();
    let login = Login { id: "1".into(), title: "Secret Club".into(), ..Default::default() };
    let mut contents = Contents { accounts: vec![account], ..Default::default() };
    let mut passwords = Passwords { logins: vec![login], logos: vec![logo(1, "Secret Club"), logo(2, "Hidden Place, Fern Garden, hidden.example"), logo(3, "Unseen")], ..Default::default() };
    // Added while the passwords were locked.
    assert!(own::add(&mut contents, None, logo(4, "Later")));
    own::sort(&mut contents, &mut passwords);
    assert_eq!(passwords.logos.len(), 4);
    assert_eq!(contents.logos.iter().map(|l| (l.name.as_str(), l.also.len())).collect::<Vec<_>>(), [("Fern Garden", 0)]);
    let text = serde_json::to_string(&contents).unwrap();
    assert!(["Secret", "Hidden", "hidden", "Unseen", "Later"].iter().all(|word| !text.contains(word)), "{text}");
    // Picked by hand it goes along, without its name.
    contents.accounts[0].icon = Some(format!("{}{}", own::KEPT, passwords.logos[0].id));
    own::sort(&mut contents, &mut passwords);
    assert_eq!(contents.logos.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(), ["", "Fern Garden"]);
    // And all of it is there again from the file, with every name.
    contents.logins = 1;
    let lock = Lock::new("correct horse").unwrap();
    let sealed = vault::seal(&contents, Some(&passwords), &lock).unwrap();
    let (c, p, _) = vault::open(&sealed.bytes, "correct horse").unwrap();
    assert!(c == contents && p == passwords);
    assert_eq!(own::all(&c, Some(&p)).iter().map(|l| l.name.as_str()).collect::<Vec<_>>(), ["Secret Club", "Hidden Place", "Unseen", "Later"]);
    assert_eq!(own::all(&c, None).len(), 2);
}

#[test]
fn from_a_folder() {
    let folder = std::env::temp_dir().join(format!("stash-own-{}", std::process::id()));
    std::fs::create_dir_all(folder.join("inside.png")).unwrap();
    std::fs::write(folder.join("Acme, acme shop, acme.example.png"), file(&plain(60, 60, [5, 90, 200, 255]), ImageFormat::Png)).unwrap();
    std::fs::write(folder.join("broken.png"), b"nothing").unwrap();
    std::fs::write(folder.join("notes.txt"), b"nothing").unwrap();
    let found = own::in_folder(&folder);
    std::fs::remove_dir_all(&folder).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!((found[0].name.as_str(), found[0].others().as_str()), ("Acme", "acme shop, acme.example"));
    assert!(own::in_folder(&folder).is_empty());
}
