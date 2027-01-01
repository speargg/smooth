//! The logo lookup. In place of `company_icons` in logins.rs.
use stash::icons::{SIZE, find, pixels};

#[track_caller]
fn same(name: &str, host: &str, other: &str) {
    let found = find(name, host);
    assert!(found.is_some() && found == find(other, ""), "{name} {host} isn't {other}");
}

#[test]
fn logos_can_be_seen() {
    for name in ["Google", "Amazon", "Microsoft", "OpenAI", "Steam", "GitHub", "Discord", "Parsec", "Coinbase", "Battle.net", "X", "PayPal", "myGov", "ABC", "Kaspersky"] {
        let all = pixels(find(name, "").unwrap_or_else(|| panic!("no logo for {name}"))).unwrap();
        assert_eq!(all.len(), SIZE * SIZE * 4);
        assert!(all.chunks(4).any(|p| p[3] > 200 && p[..3].iter().any(|c| *c > 100)), "{name} can't be seen");
    }
    let google = pixels(find("Google", "").unwrap()).unwrap();
    for (what, wanted) in [("red", [234, 67, 53]), ("green", [52, 168, 83]), ("blue", [66, 133, 244])] {
        assert!(google.chunks(4).any(|p| (0..3).all(|i| p[i].abs_diff(wanted[i]) < 20)), "Google has no {what}");
    }
}

/// How much of a logo is as dark as the cards it's drawn on.
fn hidden(name: &str) -> f32 {
    let bright = |c: [f32; 3]| 0.05 + c.iter().zip([0.2126, 0.7152, 0.0722]).map(|(c, much)| (c / 255.0).powf(2.2) * much).sum::<f32>();
    let card = bright([32.0, 35.0, 37.0]);
    let all = pixels(find(name, "").unwrap_or_else(|| panic!("no logo for {name}"))).unwrap();
    let solid: Vec<f32> = all.chunks(4).filter(|p| p[3] > 200).map(|p| bright([p[0].into(), p[1].into(), p[2].into()])).collect();
    solid.iter().filter(|b| b.max(card) / b.min(card) < 1.3).count() as f32 / solid.len() as f32
}

#[test]
fn no_black_letters_on_a_black_card() {
    for name in ["AWS", "The Witcher 3", "PTV", "myki", "Huawei", "Mastercard", "Portainer", "Proxmox", "TikTok", "CAT", "Sixt", "Hostplus", "Netwealth", "Logitech Legacy", "MediaWiki"] {
        assert!(hidden(name) < 0.05, "{:.0}% of {name} can't be seen", hidden(name) * 100.0);
    }
}

#[test]
fn titles_and_sites() {
    for (name, host, other) in [
        ("GitHub (work)", "", "github"), ("My login", "github", "github"), ("discord.com", "", "discord"), ("Hotmail", "", "outlook"),
        ("CBA NetBank", "", "commbank"), ("Savings", "www.my.commbank.com.au", "commbank"), ("NAB Internet Banking", "", "nab"), ("My Telstra", "", "telstra"),
        ("accounts.google.com", "", "google"), ("netflix.com (sam)", "", "netflix"), ("", "com.netflix.mediaclient", "netflix"), ("https://github.com/login", "", "github"),
        ("Netflix", "netflix.de", "netflix"), ("Gmail", "accounts.google.com", "gmail"), ("Jira", "id.atlassian.com", "jira"),
        ("Origin", "originenergy.com.au", "Origin Energy"), ("Rest", "rest.com.au", "Rest Super"), ("ABC", "abc.net.au", "ABC iview"),
    ] {
        same(name, host, other);
    }
}

/// An Android app's name is an address backwards. One that only begins like that isn't.
#[test]
fn addresses_that_look_backwards() {
    for (host, other) in [("tv.apple.com", "Apple TV"), ("au.indeed.com", "Indeed"), ("au.target.com.au", "Target"), ("com.netflix.mediaclient", "Netflix"), ("com.google.android.gm", "Google")] {
        same("Savings", host, other);
    }
}

#[test]
fn a_letter_when_in_doubt() {
    for name in ["", "accplanet", "Router", "Home", "Work", "Bank", "Server", "Express Post", "Shell Cove", "Boost Juice", "Slack Alice", "Orange Council", "Unity Housing", "Sky News", "Flow", "Red Cross"] {
        assert_eq!(find(name, ""), None, "{name}");
    }
    assert_eq!(find("", "orange.example.com"), None);
    assert_eq!(find("", ""), None);
}

#[test]
fn every_logo_opens() {
    let many = include_str!("../assets/logos.txt").lines().count() as u16;
    assert!(many > 6000);
    for icon in 0..many {
        assert!(pixels(icon).is_some_and(|all| all.chunks(4).any(|p| p[3] > 0)), "logo {icon} doesn't open");
    }
}
