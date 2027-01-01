//! How hard a password would be to guess, roughly. People's own passwords are mostly words, dates and runs of keys,
//! so those count for little however long they are.

use zeroize::Zeroizing;

#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
pub enum Strength {
    Weak = 1,
    Fair,
    Good,
    Strong,
}

impl Strength {
    pub fn word(self) -> &'static str {
        match self {
            Self::Weak => "Weak",
            Self::Fair => "Fair",
            Self::Good => "Good",
            Self::Strong => "Strong",
        }
    }
}

/// What people reach for first, longest first where one starts another.
const WORDS: &[&str] = &[
    "password", "passwort", "passw", "pass", "qwertyuiop", "qwerty", "azerty", "letmein", "welcome", "admin", "administrator", "login", "master", "secret", "changeme",
    "default", "iloveyou", "love", "monkey", "dragon", "sunshine", "princess", "football", "baseball", "basketball", "soccer", "cricket", "hockey", "superman",
    "batman", "spiderman", "pokemon", "starwars", "shadow", "michael", "jennifer", "jordan", "jessica", "ashley", "daniel", "charlie", "thomas", "robert",
    "matthew", "andrew", "joshua", "hunter", "buster", "ginger", "pepper", "cheese", "computer", "internet", "google", "facebook", "samsung", "trustno",
    "whatever", "freedom", "killer", "summer", "winter", "spring", "autumn", "january", "february", "march", "april", "june", "july", "august", "september",
    "october", "november", "december", "monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday", "mustang", "porsche", "ferrari",
    "mercedes", "chelsea", "arsenal", "liverpool", "adelaide", "sydney", "melbourne", "australia", "london", "hello", "money", "family", "happy",
    "lucky", "angel", "flower", "orange", "purple", "yellow", "silver", "golden", "tiger", "eagle", "phoenix", "access", "user", "guest", "test", "root",
    "temp", "home", "work", "game", "star", "blue", "black", "green", "white", "queen", "king", "baby", "girl", "boy", "cookie", "chocolate", "banana",
];
/// Keys beside each other, and letters and numbers in order.
const RUNS: &[&str] = &["abcdefghijklmnopqrstuvwxyz", "01234567890", "qwertyuiop", "asdfghjkl", "zxcvbnm", "1qaz2wsx3edc4rfv", "!@#$%^&*()"];

/// `about` is what anyone would try first for this login: its name, its username.
pub fn of(password: &str, about: &[&str]) -> Strength {
    let bits = bits(password, about);
    let most = match password.chars().count() {
        0..8 => Strength::Weak,
        8..10 => Strength::Fair,
        10..12 => Strength::Good,
        _ => Strength::Strong,
    };
    let found = if bits < 30.0 {
        Strength::Weak
    } else if bits < 48.0 {
        Strength::Fair
    } else if bits < 66.0 {
        Strength::Good
    } else {
        Strength::Strong
    };
    if found < most { found } else { most }
}

fn bits(password: &str, about: &[&str]) -> f32 {
    let letters = Zeroizing::new(password.chars().collect::<Vec<char>>());
    // The same thing over and over is hardly more than that thing once.
    let unit = (1..=letters.len() / 2).find(|n| letters.len().is_multiple_of(*n) && letters.chunks(*n).all(|part| part == &letters[..*n]));
    if let Some(unit) = unit {
        return spell(&letters[..unit], about) + (letters.len() as f32 / unit as f32).log2();
    }
    spell(&letters, about)
}

/// Goes through it piece by piece: a known word or a run costs little, anything else as much as there are choices for it.
fn spell(letters: &[char], about: &[&str]) -> f32 {
    let plain = Zeroizing::new(letters.iter().map(|c| unleet(*c)).collect::<Vec<char>>());
    let small = Zeroizing::new(letters.iter().map(|c| c.to_ascii_lowercase()).collect::<Vec<char>>());
    let own: Vec<Vec<char>> = about.iter().flat_map(|text| text.split(|c: char| !c.is_alphanumeric())).filter(|w| w.chars().count() > 2).map(|w| w.to_lowercase().chars().collect()).collect();
    let has = |test: fn(&char) -> bool, many: f32| if letters.iter().any(test) { many } else { 0.0 };
    let choices = has(char::is_ascii_lowercase, 26.0) + has(char::is_ascii_uppercase, 26.0) + has(char::is_ascii_digit, 10.0)
        + has(|c| c.is_ascii() && !c.is_ascii_alphanumeric(), 30.0) + has(|c| !c.is_ascii(), 60.0);
    let each = choices.max(2.0).log2();
    let (mut at, mut total) = (0, 0.0);
    while at < letters.len() {
        let known = WORDS.iter().map(|w| w.chars().collect::<Vec<char>>()).chain(own.iter().cloned()).filter(|w| plain[at..].starts_with(w) || small[at..].starts_with(w)).map(|w| w.len()).max();
        let run = run(&small[at..]);
        let year = small[at..].len() >= 4 && small[at..at + 4].iter().all(char::is_ascii_digit) && matches!((small[at], small[at + 1]), ('1', '9') | ('2', '0'));
        let spoken = spoken(&plain[at..], &letters[at..]);
        let (long, cost) = match known {
            Some(long) if long >= run => (long, 8.0 + odd(&letters[at..at + long])),
            _ if run >= 3 => (run, 5.0 + (run as f32).log2()),
            _ if year => (4, 6.0),
            _ if spoken >= 4 => (spoken, spoken as f32 * 2.4 + odd(&letters[at..at + spoken])),
            _ => (1, each),
        };
        total += cost;
        at += long;
    }
    total
}

/// Capitals and numbers for letters make a word only a little harder.
fn odd(word: &[char]) -> f32 {
    let capitals = word.iter().filter(|c| c.is_uppercase()).count();
    let swapped = word.iter().any(|c| !c.is_alphabetic());
    (if capitals == 0 { 0.0 } else if capitals == word.len() || word[0].is_uppercase() && capitals == 1 { 1.0 } else { 3.0 }) + if swapped { 2.0 } else { 0.0 }
}

fn unleet(c: char) -> char {
    match c {
        '0' => 'o',
        '1' | '!' => 'i',
        '3' => 'e',
        '4' | '@' => 'a',
        '5' | '$' => 's',
        '7' => 't',
        c => c.to_ascii_lowercase(),
    }
}

/// How many from the start are one letter repeated, or lie beside each other in one of `RUNS`, either way round.
fn run(text: &[char]) -> usize {
    let same = text.iter().take_while(|c| **c == text[0]).count();
    let along = RUNS.iter().flat_map(|run| {
        let there: Vec<char> = run.chars().collect();
        let back: Vec<char> = run.chars().rev().collect();
        [there, back]
    }).filter_map(|run| {
        let start = run.iter().position(|c| *c == text[0])?;
        Some(run[start..].iter().zip(text).take_while(|(a, b)| a == b).count())
    });
    along.max().unwrap_or(0).max(same)
}

/// How many letters from the start read like a word: vowels among them, and no capitals but the first.
fn spoken(plain: &[char], letters: &[char]) -> usize {
    let long = plain.iter().zip(letters).enumerate().take_while(|(i, (p, c))| p.is_alphabetic() && (*i == 0 || !c.is_uppercase()) && (c.is_alphabetic() || *i > 0)).count();
    // The numbers after a word aren't letters of it.
    let long = long - letters[..long].iter().rev().take_while(|c| !c.is_alphabetic()).count();
    let vowels = plain[..long].iter().filter(|c| "aeiouy".contains(**c)).count();
    let numbers = letters[..long].iter().filter(|c| !c.is_alphabetic()).count();
    if long >= 4 && vowels * 5 >= long && vowels * 3 <= long * 2 && numbers * 3 <= long { long } else { 0 }
}
