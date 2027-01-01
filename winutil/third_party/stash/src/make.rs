//! New passwords, from the operating system's own randomness.

use zeroize::Zeroizing;

// Without the ones that are easily mistaken for each other: I l 1 | O 0 o.
const LOWER: &[u8] = b"abcdefghijkmnpqrstuvwxyz";
const UPPER: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ";
const DIGITS: &[u8] = b"23456789";
const SYMBOLS: &[u8] = b"!@#$%^&*-_=+?.";
/// Those too, for whoever never has to type one over.
const ALL_LOWER: &[u8] = b"abcdefghijklmnopqrstuvwxyz";
const ALL_UPPER: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const ALL_DIGITS: &[u8] = b"0123456789";

pub const SHORTEST: usize = 8;
pub const LONGEST: usize = 64;

/// A whole number below `end`, every one equally likely.
fn below(end: usize) -> Result<usize, String> {
    let end = u32::try_from(end).map_err(|_| "Too many choices.")?;
    // The last, incomplete run of numbers would favour the low ones, so it's thrown away.
    let fair = u32::MAX - u32::MAX % end;
    loop {
        let mut bytes = [0; 4];
        getrandom::fill(&mut bytes).map_err(|e| e.to_string())?;
        let number = u32::from_le_bytes(bytes);
        if number < fair {
            return Ok((number % end) as usize);
        }
    }
}

/// Letters and numbers, with symbols if wanted, and at least one of each kind.
pub fn password(length: usize, symbols: bool) -> Result<Zeroizing<String>, String> {
    password_of(length, symbols, false)
}

/// The same, with the letters that look alike if they're wanted.
pub fn password_of(length: usize, symbols: bool, lookalikes: bool) -> Result<Zeroizing<String>, String> {
    let length = length.clamp(SHORTEST, LONGEST);
    let letters = if lookalikes { [ALL_LOWER, ALL_UPPER, ALL_DIGITS, SYMBOLS] } else { [LOWER, UPPER, DIGITS, SYMBOLS] };
    let kinds = if symbols { &letters[..] } else { &letters[..3] };
    let all: Vec<u8> = kinds.concat();
    // Tried again until every kind is in it, which keeps each allowed password equally likely.
    loop {
        let mut made = Zeroizing::new(String::with_capacity(length));
        for _ in 0..length {
            made.push(all[below(all.len())?] as char);
        }
        if kinds.iter().all(|kind| made.bytes().any(|b| kind.contains(&b))) {
            return Ok(made);
        }
    }
}
