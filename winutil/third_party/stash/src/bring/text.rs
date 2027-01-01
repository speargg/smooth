//! Lists people keep by hand, and Kaspersky's export, which looks like one.

use super::{Bag, Entry, Found, Trouble, looks_like_address, looks_like_email, unreadable};
use zeroize::Zeroizing;

const UNCLEAR: &str = "It isn't clear which parts of that file are the sites, usernames and passwords. Put them on one line each, like this: site,username,password. Start the file with those three words.";

// ---------------------------------------------------------------- Kaspersky

const PARTS: [&str; 4] = ["Websites", "Applications", "Other Accounts", "Notes"];

pub fn is_kaspersky(text: &str) -> bool {
    let mut lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
    lines.next().is_some_and(|line| PARTS.contains(&line))
        && lines
            .next()
            .is_some_and(|line| ["Website name:", "Application:", "Account name:", "Name:"].iter().any(|name| line.starts_with(name)))
}

pub fn kaspersky(text: &str) -> Found {
    let mut bag = Bag::new("Kaspersky");
    let mut entry = Entry::default();
    // Whatever comes after the comment belongs to it, up to the line of dashes.
    let mut comment: Option<Zeroizing<String>> = None;
    let mut part = "";
    let mut finish = |entry: &mut Entry, comment: &mut Option<Zeroizing<String>>, part: &str| {
        let mut entry = std::mem::take(entry);
        if let Some(comment) = comment.take() {
            entry.note("", comment.trim_end_matches('\n'));
        }
        if !(entry.title.is_empty() && entry.username.is_empty() && entry.password.is_empty() && entry.notes.is_empty()) {
            if part == "Applications" || part == "Notes" {
                entry.folder = part.to_owned();
            }
            bag.add(entry);
        }
    };
    for line in text.lines() {
        if line.trim_end() == "---" {
            finish(&mut entry, &mut comment, part);
        } else if let Some(comment) = &mut comment {
            comment.push('\n');
            comment.push_str(line);
        } else if let Some(heading) = PARTS.iter().find(|p| **p == line.trim()) {
            part = heading;
        } else if let Some((name, value)) = line.split_once(':') {
            let value = value.strip_prefix(' ').unwrap_or(value);
            match name.trim() {
                "Website name" | "Application" | "Account name" | "Name" => entry.title = value.to_owned(),
                "Website URL" => entry.web(value),
                "Login" => entry.username = value.to_owned(),
                "Password" => entry.password = Zeroizing::new(value.to_owned()),
                "Comment" | "Text" => comment = Some(Zeroizing::new(value.to_owned())),
                name => entry.note(name, value),
            }
        }
    }
    finish(&mut entry, &mut comment, part);
    bag.done()
}

// ---------------------------------------------------------------- lists kept by hand

pub fn read(text: &str) -> Result<Found, Trouble> {
    match labelled(text).or_else(|| with_colons(text)) {
        Some(found) => Ok(found),
        None => unreadable(UNCLEAR),
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Label {
    Title,
    Url,
    Username,
    Password,
    Key,
    Notes,
}

/// What a line calls what's in it, and the rest of the line.
fn parted(line: &str) -> Option<(String, &str)> {
    let at = line.find([':', '='])?;
    Some((line[..at].trim().trim_start_matches(['-', '*', '•']).trim().to_lowercase(), &line[at + 1..]))
}

fn label(line: &str) -> Option<(Label, &str)> {
    let (name, value) = parted(line)?;
    let label = match name.as_str() {
        "title" | "name" | "account" | "service" | "app" => Label::Title,
        "site" | "website" | "url" | "web site" | "web" | "link" | "address" | "domain" => Label::Url,
        "user" | "username" | "user name" | "login" | "email" | "e-mail" | "user id" | "userid" | "id" | "mail" => Label::Username,
        "pass" | "password" | "pw" | "pwd" | "passwd" | "passcode" | "passphrase" => Label::Password,
        "totp" | "otp" | "2fa" | "2fa key" | "2fa secret" => Label::Key,
        "note" | "notes" | "comment" | "comments" => Label::Notes,
        _ => return None,
    };
    // A space either side was typed to make it readable, so it isn't part of a password.
    Some((label, value.trim()))
}

/// "site: … / user: … / pass: …", one login after another.
fn labelled(text: &str) -> Option<Found> {
    let mut blocks: Vec<Vec<&str>> = Vec::new();
    for paragraph in text.split('\n').map(|line| line.trim_end_matches('\r')).collect::<Vec<_>>().split(|line| line.trim().is_empty()) {
        let mut seen: Vec<Label> = Vec::new();
        let mut from = 0;
        for (at, line) in paragraph.iter().enumerate() {
            let Some((kind, _)) = label(line) else { continue };
            // The same label again, once there's been a password, means the next login has started.
            if seen.contains(&kind) && seen.contains(&Label::Password) && kind != Label::Notes {
                blocks.push(paragraph[from..at].to_vec());
                (from, seen) = (at, Vec::new());
            }
            seen.push(kind);
        }
        if from < paragraph.len() {
            blocks.push(paragraph[from..].to_vec());
        }
    }
    let mut bag = Bag::new("a text file");
    let (mut good, mut bad) = (0, 0);
    for block in blocks {
        let has = |wanted: Label| block.iter().filter_map(|line| label(line)).any(|(kind, value)| kind == wanted && !value.is_empty());
        let named = has(Label::Title) || has(Label::Url) || has(Label::Username) || label(block[0]).is_none();
        if !(has(Label::Password) && named) {
            bad += 1;
            continue;
        }
        good += 1;
        let mut entry = Entry::default();
        let mut emails = Vec::new();
        for (at, line) in block.iter().enumerate() {
            match label(line) {
                Some((Label::Title, value)) if entry.title.is_empty() => entry.title = value.to_owned(),
                Some((Label::Url, value)) if looks_like_address(value) => entry.web(value),
                Some((Label::Url, value)) if entry.title.is_empty() => entry.title = value.to_owned(),
                Some((Label::Username, value)) if parted(line).is_some_and(|(name, _)| ["email", "e-mail", "mail"].contains(&name.as_str())) => emails.push(value),
                Some((Label::Username, value)) if entry.username.is_empty() => entry.username = value.to_owned(),
                Some((Label::Username, value)) if value.is_empty() || value == entry.username => {}
                Some((Label::Password, value)) if entry.password.is_empty() => entry.password = Zeroizing::new(value.to_owned()),
                Some((Label::Key, value)) => entry.key(value),
                Some((Label::Notes, value)) => entry.note("", value),
                None if at == 0 && entry.title.is_empty() => {
                    entry.title = line.trim().trim_end_matches(':').trim_matches(['[', ']', '#']).trim().to_owned()
                }
                _ => entry.note("", line),
            }
        }
        // Only now is it known whether there was a username to prefer over the email.
        emails.into_iter().for_each(|email| entry.email(email));
        bag.add(entry);
    }
    // Most of it has to make sense, or it's a page of writing that happens to mention a password.
    if good == 0 || bad > good {
        return None;
    }
    let mut found = bag.done();
    match bad {
        0 => {}
        1 => found.left.push("1 piece of text that didn't look like a login".into()),
        n => found.left.push(format!("{n} pieces of text that didn't look like logins")),
    }
    Some(found)
}

/// "site:user:pass" or "user:pass", one to a line. A password can have colons in it, so only the first ones count.
fn with_colons(text: &str) -> Option<Found> {
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|line| !line.is_empty()).collect();
    if lines.iter().any(|line| line.contains(char::is_whitespace)) {
        return None;
    }
    let split = |line| address_first(line).or_else(|| name_first(line)).or_else(|| email_first(line));
    let logins = lines.iter().map(|line| split(line)).collect::<Option<Vec<_>>>().or_else(|| {
        // Usernames that aren't emails are only believed when there are several and what follows looks like passwords.
        let mixed = |text: &str| {
            text.len() >= 6 && !text.starts_with('/') && text.chars().any(char::is_alphabetic) && text.chars().any(|c| !c.is_alphabetic())
        };
        let pairs = lines
            .iter()
            .map(|line| line.split_once(':').filter(|(user, pass)| user.len() > 1 && !user.contains(['/', '"', '{']) && mixed(pass)));
        let pairs = pairs.map(|pair| pair.map(|(user, pass)| ("", user, pass))).collect::<Option<Vec<_>>>()?;
        (pairs.len() >= 3).then_some(pairs)
    })?;
    let mut bag = Bag::new("a text file");
    for (place, user, password) in logins {
        let mut entry = Entry { username: user.to_owned(), password: Zeroizing::new(password.to_owned()), ..Entry::default() };
        if looks_like_address(place) {
            entry.url = place.to_owned()
        } else {
            entry.title = place.to_owned()
        }
        bag.add(entry);
    }
    Some(bag.done())
}

type Parts<'a> = Option<(&'a str, &'a str, &'a str)>;

fn address_first(line: &str) -> Parts<'_> {
    let mut end = line.find("://").map_or(0, |at| at + 3);
    end += line[end..].find(':')?;
    // A port is part of the address, as long as there's still a username and a password after it.
    let digits = line[end + 1..].bytes().take_while(u8::is_ascii_digit).count();
    let after = &line[end + 1 + digits..];
    if (2..=5).contains(&digits) && (after.starts_with('/') || (after.starts_with(':') && after[1..].contains(':'))) {
        end += 1 + digits + after.find(':')?;
    }
    let (user, password) = line[end + 1..].split_once(':')?;
    (looks_like_address(&line[..end]) && !user.is_empty() && !password.is_empty()).then_some((&line[..end], user, password))
}

fn name_first(line: &str) -> Parts<'_> {
    let (name, rest) = line.split_once(':')?;
    let (user, password) = rest.split_once(':')?;
    (!name.is_empty() && !name.contains('@') && looks_like_email(user) && !password.is_empty()).then_some((name, user, password))
}

fn email_first(line: &str) -> Parts<'_> {
    let (user, password) = line.split_once(':')?;
    (looks_like_email(user) && !password.is_empty()).then_some(("", user, password))
}
