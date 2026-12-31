//! Valve's own kind of file: names and values in quotes, and braces around what belongs together. Values can be changed in place,
//! so that everything else in the file stays exactly as Steam wrote it.

use std::ops::Range;

#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    /// Where its value is in the text, without the quotes.
    Value(Range<usize>),
    /// What's in it, and where its closing brace is.
    Block(Vec<Pair>, usize),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pair {
    pub name: String,
    pub item: Item,
    /// Where it starts.
    pub start: usize,
}

#[derive(Clone, Copy)]
enum Token {
    Text(usize, usize),
    Open,
    Close,
}

struct Reader<'a> {
    text: &'a str,
    at: usize,
}

impl Reader<'_> {
    fn next(&mut self) -> Option<(usize, Token)> {
        let bytes = self.text.as_bytes();
        loop {
            match bytes.get(self.at)? {
                b'/' if bytes.get(self.at + 1) == Some(&b'/') => {
                    while bytes.get(self.at).is_some_and(|b| *b != b'\n') {
                        self.at += 1;
                    }
                }
                b'"' => {
                    let start = self.at + 1;
                    let mut end = start;
                    while *bytes.get(end)? != b'"' {
                        end += if bytes[end] == b'\\' { 2 } else { 1 };
                    }
                    self.at = end + 1;
                    return Some((start - 1, Token::Text(start, end)));
                }
                b'{' | b'}' => {
                    self.at += 1;
                    return Some((self.at - 1, if bytes[self.at - 1] == b'{' { Token::Open } else { Token::Close }));
                }
                _ => self.at += 1,
            }
        }
    }

    /// Up to its closing brace, whose place is given back too. The outermost has none.
    fn block(&mut self, depth: usize) -> Option<(Vec<Pair>, usize)> {
        let mut pairs = Vec::new();
        loop {
            let (start, name) = match self.next() {
                // Out of text, and not halfway through a name.
                None if depth == 0 && self.at >= self.text.len() => return Some((pairs, self.text.len())),
                None => return None,
                Some((at, Token::Close)) if depth > 0 => return Some((pairs, at)),
                Some((start, Token::Text(from, to))) => (start, self.text.get(from..to)?.to_owned()),
                Some(_) => return None,
            };
            let item = match self.next()?.1 {
                Token::Text(from, to) => Item::Value(from..to),
                Token::Open if depth < 64 => {
                    let (inside, end) = self.block(depth + 1)?;
                    Item::Block(inside, end)
                }
                _ => return None,
            };
            pairs.push(Pair { name, item, start });
        }
    }
}

/// None if it isn't whole, and then nobody should change it either.
pub fn read(text: &str) -> Option<Vec<Pair>> {
    Reader { text, at: 0 }.block(0).map(|(pairs, _)| pairs)
}

/// Names count as the same whichever way they're written, as they do for Steam.
pub fn find<'a>(pairs: &'a [Pair], path: &[&str]) -> Option<&'a Item> {
    let (first, rest) = path.split_first()?;
    let item = &pairs.iter().find(|pair| pair.name.eq_ignore_ascii_case(first))?.item;
    match (rest, item) {
        ([], _) => Some(item),
        (_, Item::Block(inside, _)) => find(inside, rest),
        _ => None,
    }
}

pub fn block<'a>(pairs: &'a [Pair], path: &[&str]) -> &'a [Pair] {
    match find(pairs, path) {
        Some(Item::Block(inside, _)) => inside,
        _ => &[],
    }
}

pub fn value(text: &str, pairs: &[Pair], path: &[&str]) -> Option<String> {
    match find(pairs, path)? {
        Item::Value(at) => Some(plain(&text[at.clone()])),
        Item::Block(..) => None,
    }
}

fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut letters = text.chars();
    while let Some(letter) = letters.next() {
        match letter {
            '\\' => match letters.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some(other) => out.push(other),
                None => {}
            },
            letter => out.push(letter),
        }
    }
    out
}

fn quoted(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"")
}

/// Changes one value, and adds it along with the blocks around it if it isn't there. None if the text isn't whole.
pub fn set(text: &str, path: &[&str], to: &str) -> Option<String> {
    let pairs = read(text)?;
    let to = quoted(to);
    if let Some(item) = find(&pairs, path) {
        let Item::Value(at) = item else { return None };
        return Some([&text[..at.start], &to, &text[at.end..]].concat());
    }
    // As much of the way as there is. What's missing goes right before the closing brace.
    let mut there = 0;
    let mut end = None;
    for depth in 1..path.len() {
        match find(&pairs, &path[..depth]) {
            Some(Item::Block(_, at)) => (there, end) = (depth, Some(*at)),
            Some(Item::Value(_)) => return None,
            None => break,
        }
    }
    let end = end.unwrap_or(text.len());
    let (names, last) = (&path[there..path.len() - 1], path[path.len() - 1]);
    let mut added = String::new();
    let tabs = |n: usize| "\t".repeat(n);
    for (i, name) in names.iter().enumerate() {
        added += &format!("{0}\"{1}\"\n{0}{{\n", tabs(there + i), quoted(name));
    }
    added += &format!("{}\"{}\"\t\t\"{to}\"\n", tabs(path.len() - 1), quoted(last));
    for i in (0..names.len()).rev() {
        added += &format!("{}}}\n", tabs(there + i));
    }
    // At the start of the brace's own line.
    let line = text[..end].rfind('\n').map_or(0, |at| at + 1);
    let (at, before) = if text[line..end].trim().is_empty() { (line, "") } else { (end, "\n") };
    let after = if at == end && there > 0 { tabs(there - 1) } else { String::new() };
    let changed = [&text[..at], before, &added, &after, &text[at..]].concat();
    // Never hand back something Steam couldn't read.
    (value(&changed, &read(&changed)?, path)? == plain(&to)).then_some(changed)
}
