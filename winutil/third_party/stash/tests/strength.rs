use stash::{
    icons, make, site,
    strength::{self, Strength::*},
};

#[test]
fn what_people_choose_isnt_strong() {
    for weak in ["", "abc", "password", "Password1234", "P@ssw0rd123", "qwerty12345", "aaaaaaaaaaaaaaaa", "abcabcabcabc", "Summer2024!", "iloveyou2", "1234567890123", "asdfghjkl123", "Welcome2025"] {
        assert_eq!(strength::of(weak, &[]), Weak, "{weak}");
    }
    for own in ["Tr0ub4dor&3", "Adelaide2019!!", "Bluegiraffe72", "Samantha1987xy"] {
        assert!(strength::of(own, &[]) <= Good, "{own}: {:?}", strength::of(own, &[]));
    }
    // Long, but it's all there on the page.
    assert_eq!(strength::of("Netflixsamplays12", &["Netflix", "samplays"]), Weak);
}

#[test]
fn what_chance_chooses_is() {
    for (length, symbols, least, never) in [(20, true, Strong, Fair), (20, false, Strong, Fair), (16, true, Good, Weak), (12, true, Fair, Weak)] {
        // Now and then something like a word turns up by chance, and that rightly counts for a little less.
        let mut less = 0;
        for _ in 0..200 {
            let made = make::password(length, symbols).unwrap();
            let strength = strength::of(&made, &["Netflix"]);
            assert!(strength > never, "{}: {strength:?}", *made);
            less += usize::from(strength < least);
        }
        assert!(less <= 10, "{less} of 200 with {length}");
    }
    assert!(strength::of("plover staircase ribbon anvil copper", &[]) >= Strong);
    assert!(strength::of(&make::password(8, true).unwrap(), &[]) <= Fair);
}

#[test]
fn only_web_pages_open() {
    for (saved, opened) in [
        ("discord.com", "https://discord.com/"),
        (" https://www.Discord.com/login?next=/a b ", "https://www.discord.com/login?next=/a%20b"),
        ("http://192.168.1.1:8080", "http://192.168.1.1:8080/"),
        ("HTTPS://example.com?q=1", "https://example.com/?q=1"),
        ("https://example.com/\"&calc\"", "https://example.com/%22&calc%22"),
        ("https://example.com/caf\u{e9}", "https://example.com/caf%C3%A9"),
    ] {
        assert_eq!(site::page(saved).as_deref(), Some(opened), "{saved}");
    }
    for no in ["", "Netflix", "javascript:alert(1)", "file:///C:/Windows/System32/calc.exe", "C:\\Windows\\calc.exe", "\\\\server\\share.name\\x.exe", "ftp://example.com", "ms-settings:x.y",
        "androidapp://com.example", "https://you@example.com", "https://example.com:99999", "https://", "https://exa mple.com", "https://-a.com", "https://example.com\u{202e}/", "calc.exe\r\n", "mailto:sam@example.com"] {
        // A bare name with a dot is taken for a site, never for a program.
        if no.trim() == "calc.exe" {
            assert_eq!(site::page(no).as_deref(), Some("https://calc.exe/"));
        } else {
            assert_eq!(site::page(no), None, "{no}");
        }
    }
    assert_eq!(site::short("https://www.discord.com/login"), "discord.com");
}

#[test]
fn a_known_name_has_a_site() {
    for (name, home) in [("Netflix", "netflix.com"), ("Discord", "discord.com"), ("CommBank", "commbank.com.au"), ("Google", "google.com")] {
        assert_eq!(icons::find(name, "").and_then(icons::home), Some(home));
    }
}
