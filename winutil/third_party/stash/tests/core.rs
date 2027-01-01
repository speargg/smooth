use image::{DynamicImage, GrayImage, Luma};
use stash::{otp::*, qr};

/// RFC 6238 appendix B: every published vector.
#[test]
fn rfc6238_vectors() {
    let k1 = b"12345678901234567890".to_vec();
    let k256 = b"12345678901234567890123456789012".to_vec();
    let k512 = b"1234567890123456789012345678901234567890123456789012345678901234".to_vec();
    let rows: [(u64, &str, &str, &str); 6] = [
        (59, "94287082", "46119246", "90693936"),
        (1111111109, "07081804", "68084774", "25091201"),
        (1111111111, "14050471", "67062674", "99943326"),
        (1234567890, "89005924", "91819424", "93441116"),
        (2000000000, "69279037", "90698825", "38618901"),
        (20000000000, "65353130", "77737706", "47863826"),
    ];
    for (time, a, b, c) in rows {
        assert_eq!(hotp(&k1, time / 30, 8, Algorithm::Sha1), a);
        assert_eq!(hotp(&k256, time / 30, 8, Algorithm::Sha256), b);
        assert_eq!(hotp(&k512, time / 30, 8, Algorithm::Sha512), c);
    }
}

/// RFC 4226 appendix D.
#[test]
fn rfc4226_vectors() {
    let expected =
        ["755224", "287082", "359152", "969429", "338314", "254676", "287922", "162583", "399871", "520489"];
    for (counter, code) in expected.iter().enumerate() {
        assert_eq!(&hotp(b"12345678901234567890", counter as u64, 6, Algorithm::Sha1), code);
    }
}

#[test]
fn keys_are_forgiving() {
    let a = Account::from_key("X", "", "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ").unwrap();
    let b = Account::from_key("X", "", " gezd-gnbv gy3t qojq\ngezd gnbv gy3t qojq== ").unwrap();
    assert_eq!(a, b);
    assert_eq!(a.code_at(59), "287082");
    assert!(Account::from_key("X", "", "not a key!").is_err());
    assert!(Account::from_key("X", "", "  ").is_err());
    for n in 0..40u8 {
        let bytes: Vec<u8> = (0..n).map(|i| i.wrapping_mul(37) ^ n).collect();
        assert_eq!(base32_decode(&base32_encode(&bytes)).unwrap(), bytes);
    }
}

#[test]
fn links() {
    let a = parse_uri(
        "otpauth://totp/ACME%20Co:john@example.com?secret=HXDMVJECJJWSRB3HWIZR4IFUGFTMXBOZ&issuer=ACME+Co&algorithm=SHA256&digits=8&period=60",
    )
    .unwrap();
    assert_eq!((a.issuer.as_str(), a.name.as_str()), ("ACME Co", "john@example.com"));
    assert_eq!((a.algorithm, a.digits, a.kind), (Algorithm::Sha256, 8, Kind::Time { period: 60 }));
    assert_eq!(parse_uri(&a.to_uri()).unwrap(), a);
    let odd = Account::from_key("Ünï & Co?", "a+b=c/d%", "MFRGGZDFMZTWQ2LK").unwrap();
    assert_eq!(parse_uri(&odd.to_uri()).unwrap(), odd);
    // A name with a colon in it, as a server at home has.
    let router = Account::from_key("192.168.1.1:5001", "sam", "MFRGGZDFMZTWQ2LK").unwrap();
    assert_eq!(parse_uri(&router.to_uri()).unwrap(), router);
    let plain = parse_uri("otpauth://totp/ACME%3Ajohn%3Adoe?secret=MFRGG&issuer=ACME").unwrap();
    assert_eq!((plain.issuer.as_str(), plain.name.as_str()), ("ACME", "john:doe"));
    for bad in [
        "otpauth://", "otpauth://totp/", "otpauth://totp/x?", "otpauth://totp/x?secret=", "otpauth://hotp/x?secret=MFRGG",
        "otpauth://totp/x?secret=MFRGG&digits=40", "otpauth://totp/x?secret=MFRGG&period=0", "otpauth://totp/x?secret=MFRGG&algorithm=MD5",
        "https://example.com", "", "é",
    ] {
        assert!(import_text(bad).is_err(), "{bad}");
    }
    assert_eq!(import_text(&format!("{}\n\nnotes\n{}", a.to_uri(), odd.to_uri())).unwrap().accounts.len(), 2);
}

/// Made with Google's own protobuf runtime (tests/make_google_export.py), not with this app's code.
#[test]
fn google_authenticator_export() {
    let got = import_text(include_str!("google.txt").trim()).unwrap();
    assert_eq!(got.parts, [(2, 3)]);
    assert_eq!(got.skipped.len(), 1, "the MD5 entry");
    let a = &got.accounts;
    assert_eq!(a.len(), 3);
    assert_eq!((a[0].issuer.as_str(), a[0].name.as_str()), ("GitHub", "sam"));
    assert_eq!(a[0].code_at(59), "287082");
    assert_eq!((a[1].algorithm, a[1].digits), (Algorithm::Sha256, 8));
    assert_eq!(a[2].kind, Kind::Counter { next: 7 });
    assert_eq!(a[2].code_at(0), "162583");
    // Any damage must be an error or a shorter list, never a crash.
    let whole = include_str!("google.txt").trim();
    for cut in 30..whole.len() {
        let _ = import_text(&whole[..cut]);
    }
}

fn picture(text: &str, cell: u32, dark: u8, light: u8, margin: u32) -> GrayImage {
    let (size, cells) = qr::draw(text).unwrap();
    let side = size as u32 * cell + margin * 2;
    GrayImage::from_fn(side, side, |x, y| {
        let inside = x >= margin && y >= margin && x < side - margin && y < side - margin;
        let on = inside && cells[((y - margin) / cell) as usize * size + ((x - margin) / cell) as usize];
        Luma([if on { dark } else { light }])
    })
}

#[test]
fn qr_codes_on_a_screen() {
    let uri = Account::from_key("GitHub", "sam@example.com", "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ").unwrap().to_uri();
    for (cell, dark, light) in [(4, 0, 255), (3, 40, 230), (8, 0, 255), (4, 240, 20)] {
        let mut screen = GrayImage::from_pixel(1920, 1080, Luma([if light > dark { 245 } else { 20 }]));
        image::imageops::overlay(&mut screen, &picture(&uri, cell, dark, light, 4 * cell), 900, 300);
        assert_eq!(qr::read(&screen), vec![uri.clone()], "cell {cell} dark {dark}");
    }
    assert!(qr::read(&DynamicImage::new_luma8(300, 300).to_luma8()).is_empty());
    assert!(qr::read(&GrayImage::new(1, 1)).is_empty());
}

#[test]
fn made_passwords() {
    use stash::make;
    for symbols in [false, true] {
        let mut seen = std::collections::HashSet::new();
        for length in 8..=64 {
            let made = make::password(length, symbols).unwrap();
            assert_eq!(made.chars().count(), length);
            assert!(made.bytes().any(|b| b.is_ascii_lowercase()) && made.bytes().any(|b| b.is_ascii_uppercase()) && made.bytes().any(|b| b.is_ascii_digit()));
            assert_eq!(made.bytes().any(|b| !b.is_ascii_alphanumeric()), symbols);
            assert!(!made.contains(['I', 'l', '1', 'O', '0', 'o', '|']));
            assert!(seen.insert(made.to_string()));
        }
    }
    assert_eq!(make::password(1, true).unwrap().len(), 8);
    assert_eq!(make::password(999, true).unwrap().len(), 64);
}
