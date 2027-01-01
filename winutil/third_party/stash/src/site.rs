//! Web addresses as people save them, and which of them can safely be opened.

/// Where "Open site" goes. Only ordinary web pages: nothing that would start a program, run a script, or carry a name and
/// password along. What comes out is put together from checked pieces, so it has no spaces, quotes or odd characters.
pub fn page(saved: &str) -> Option<String> {
    let saved = saved.trim();
    let (scheme, rest) = match saved.split_once("://") {
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case("https") => ("https", rest),
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case("http") => ("http", rest),
        Some(_) => return None,
        None => ("https", saved),
    };
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (place, tail) = rest.split_at(end);
    let (host, port) = match place.split_once(':') {
        Some((host, port)) => (host, Some(port.parse::<u16>().ok().filter(|p| *p > 0)?)),
        None => (place, None),
    };
    let label = |l: &str| !l.is_empty() && l.len() < 64 && !l.starts_with('-') && !l.ends_with('-') && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    let host = host.strip_suffix('.').unwrap_or(host).to_ascii_lowercase();
    let known = host == "localhost" || host.contains('.');
    if !known || host.len() > 253 || !host.split('.').all(label) {
        return None;
    }
    let mut out = format!("{scheme}://{host}");
    if let Some(port) = port {
        out.push_str(&format!(":{port}"));
    }
    if !tail.starts_with('/') {
        out.push('/');
    }
    for b in tail.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~/?#=&%+,;:@!*()$[]".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    (out.len() <= 2000).then_some(out)
}

/// An address as short as it can be said: "discord.com" for "https://www.discord.com/login".
pub fn short(saved: &str) -> String {
    let host = crate::rows::whole_host(saved);
    if host.is_empty() { saved.trim().to_owned() } else { host }
}
