//! Finding QR codes in pictures, and drawing them.

use image::{GrayImage, imageops};

/// The text of every QR code in the picture. Tries harder only when the easy pass finds nothing.
pub fn read(picture: &GrayImage) -> Vec<String> {
    let found = scan(picture);
    if !found.is_empty() {
        return found;
    }
    let mut inverted = picture.clone();
    image::imageops::invert(&mut inverted);
    let found = scan(&inverted);
    if !found.is_empty() {
        return found;
    }
    // Small codes on a sharp screen read better enlarged, big photos read better reduced.
    let (w, h) = picture.dimensions();
    let factors: &[f32] = if w.max(h) > 2000 { &[0.5, 0.25] } else { &[2.0, 0.5] };
    for factor in factors {
        let (w, h) = ((w as f32 * factor) as u32, (h as f32 * factor) as u32);
        if w < 21 || h < 21 {
            continue;
        }
        for source in [picture, &inverted] {
            let found = scan(&imageops::resize(source, w, h, imageops::FilterType::Triangle));
            if !found.is_empty() {
                return found;
            }
        }
    }
    Vec::new()
}

fn scan(picture: &GrayImage) -> Vec<String> {
    let (w, h) = picture.dimensions();
    if w == 0 || h == 0 {
        return Vec::new();
    }
    let mut prepared = rqrr::PreparedImage::prepare_from_greyscale(w as usize, h as usize, |x, y| {
        picture.get_pixel(x as u32, y as u32).0[0]
    });
    let mut found: Vec<String> =
        prepared.detect_grids().iter().filter_map(|grid| grid.decode().ok()).map(|(_, text)| text).collect();
    found.dedup();
    found
}

/// Dark squares of a QR code: side length and a row-by-row grid.
pub fn draw(text: &str) -> Option<(usize, Vec<bool>)> {
    let code = qrcodegen::QrCode::encode_text(text, qrcodegen::QrCodeEcc::Medium).ok()?;
    let size = code.size();
    let cells = (0..size).flat_map(|y| (0..size).map(move |x| (x, y))).map(|(x, y)| code.get_module(x, y)).collect();
    Some((size as usize, cells))
}
