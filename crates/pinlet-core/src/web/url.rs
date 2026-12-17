use core::net::{Ipv4Addr, Ipv6Addr};
use std::fmt;

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct WebUrl(String);

#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum UrlError {
    #[error("empty")]
    Empty,
    #[error("too long")]
    TooLong,
    #[error("scheme not allowed")]
    Scheme,
    #[error("missing host")]
    Host,
    #[error("control characters")]
    Control,
}

impl WebUrl {
    pub fn parse(s: &str) -> Result<WebUrl, UrlError> {
        if s.is_empty() {
            return Err(UrlError::Empty);
        }
        if s.len() > 2048 {
            return Err(UrlError::TooLong);
        }
        if s.chars()
            .any(|c| c.is_ascii_control() || c.is_whitespace() || c == '\\')
        {
            return Err(UrlError::Control);
        }
        let (scheme, rest) = s.split_once("://").ok_or(UrlError::Scheme)?;
        let scheme = if scheme.eq_ignore_ascii_case("https") {
            "https"
        } else if scheme.eq_ignore_ascii_case("http") {
            "http"
        } else {
            return Err(UrlError::Scheme);
        };
        let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
        let (userinfo, host_port) = authority.rsplit_once('@').unwrap_or(("", authority));
        let (host, port) = split_host_port(host_port).ok_or(UrlError::Host)?;
        if !port.is_empty() && !port.strip_prefix(':').is_some_and(valid_port) {
            return Err(UrlError::Host);
        }
        let host = host.to_lowercase();
        let suffix = &rest[authority.len()..];
        let userinfo_separator = if host_port.len() == authority.len() {
            ""
        } else {
            "@"
        };
        let value = format!("{scheme}://{userinfo}{userinfo_separator}{host}{port}{suffix}");
        if value.len() > 2048 {
            return Err(UrlError::TooLong);
        }
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn host(&self) -> &str {
        let scheme_end = if self.is_secure() { 8 } else { 7 };
        let authority = self.0[scheme_end..]
            .split(['/', '?', '#'])
            .next()
            .unwrap_or("");
        let host_port = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
        if let Some(literal) = host_port.strip_prefix('[') {
            return literal.split(']').next().unwrap_or("");
        }
        host_port.split(':').next().unwrap_or("")
    }

    pub fn is_secure(&self) -> bool {
        self.0.starts_with("https://")
    }

    pub fn from_clipboard_text(text: &str) -> Option<WebUrl> {
        let token = text
            .split_whitespace()
            .next()?
            .trim_start_matches(['<', '"', '\'', '('])
            .trim_end_matches(['>', '"', '\'', ')', '.', ',', ';', '!', '?']);
        if token.contains("://") {
            return Self::parse(token).ok();
        }
        let authority = token.split(['/', '?', '#']).next()?;
        if authority.contains('@') {
            return None;
        }
        let url = Self::parse(&format!("https://{token}")).ok()?;
        let host = url.host();
        (host.contains(['.', ':']) || host == "localhost").then_some(url)
    }
}

/// Normalizes a raw browser address-bar string into an HTTP(S) `WebUrl`.
///
/// Automatically prepends `http://` for local development hosts (`localhost`,
/// `127.0.0.1`, `[::1]`, `*.local`, `*.localhost`) and `https://` for standard
/// domain hosts when the browser omits the scheme in its address bar.
/// Rejects internal browser schemes (`edge://`, `chrome://`, `file://`, `about:`, etc.).
pub fn normalize_browser_url(raw: &str) -> Option<WebUrl> {
    let trimmed = raw
        .trim()
        .trim_start_matches(['<', '"', '\'', '('])
        .trim_end_matches(['>', '"', '\'', ')', '.', ',', ';', '!', '?']);
    if trimmed.is_empty() || trimmed.chars().any(char::is_whitespace) {
        return None;
    }
    if let Some((scheme, _)) = trimmed.split_once("://") {
        return (scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"))
            .then(|| WebUrl::parse(trimmed).ok())
            .flatten();
    }
    let lower = trimmed.to_ascii_lowercase();
    for blocked in [
        "about:",
        "javascript:",
        "data:",
        "blob:",
        "view-source:",
        "mailto:",
        "tel:",
        "file:",
        "edge:",
        "chrome:",
    ] {
        if lower.starts_with(blocked) {
            return None;
        }
    }
    let authority = trimmed.split(['/', '?', '#']).next()?;
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    let host_only = if let Some(rest) = authority.strip_prefix('[') {
        rest.split(']').next()?
    } else {
        authority.split(':').next()?
    };
    let host_lower = host_only.to_ascii_lowercase();
    let is_local = host_lower == "localhost"
        || host_lower == "127.0.0.1"
        || host_lower == "::1"
        || host_lower.starts_with("127.")
        || host_lower.ends_with(".local")
        || host_lower.ends_with(".localhost");
    if !is_local && !host_lower.contains('.') {
        return None;
    }
    let scheme = if is_local { "http" } else { "https" };
    WebUrl::parse(&format!("{scheme}://{trimmed}")).ok()
}

/// Resolves raw launcher input (from the compact floating bar, start page, or address bar)
/// into a navigable HTTP(S) URL or a percent-encoded Google search URL.
///
/// - Trims whitespace and returns `None` when empty.
/// - Preserves inputs that already begin with `http://` or `https://`.
/// - Completes `http://` for local loopback hosts (`localhost`, `127.0.0.1`, `[::1]`) and
///   `https://` for IPv4 addresses or bare domains with a valid TLD (e.g. `google.com`,
///   `github.com/trending`, `x.com`).
/// - Percent-encodes everything else into `https://www.google.com/search?q=<encoded>`.
pub fn resolve_launcher_input(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let has_whitespace = trimmed.chars().any(char::is_whitespace);
    if !has_whitespace
        && (has_ascii_prefix(trimmed, "http://") || has_ascii_prefix(trimmed, "https://"))
        && WebUrl::parse(trimmed).is_ok()
    {
        return Some(trimmed.to_owned());
    }
    if !has_whitespace && !trimmed.contains("://") {
        if let Some(url) = resolve_bare_url(trimmed) {
            return Some(url);
        }
    }
    Some(format!(
        "https://www.google.com/search?q={}",
        percent_encode_query(trimmed)
    ))
}

fn has_ascii_prefix(s: &str, prefix: &str) -> bool {
    s.get(..prefix.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
}

fn resolve_bare_url(trimmed: &str) -> Option<String> {
    let authority = trimmed.split(['/', '?', '#']).next()?;
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    if let Some(rest) = authority.strip_prefix('[') {
        let (literal, port_part) = rest.split_once(']')?;
        let ipv6 = literal.parse::<Ipv6Addr>().ok()?;
        if !port_part.is_empty() && !port_part.strip_prefix(':').is_some_and(valid_port) {
            return None;
        }
        let scheme = if ipv6.is_loopback() { "http" } else { "https" };
        let candidate = format!("{scheme}://{trimmed}");
        return WebUrl::parse(&candidate).ok().map(|_| candidate);
    }
    let (host, port) = match authority.split_once(':') {
        Some((h, p)) => {
            if p.contains(':') || !valid_port(p) {
                return None;
            }
            (h, Some(p))
        }
        None => (authority, None),
    };
    let _ = port;
    if host.is_empty() {
        return None;
    }
    let host_lower = host.to_ascii_lowercase();
    let scheme = if host_lower == "localhost" || host_lower.ends_with(".localhost") {
        "http"
    } else if let Ok(ipv4) = host_lower.parse::<Ipv4Addr>() {
        if ipv4.is_loopback() {
            "http"
        } else {
            "https"
        }
    } else if is_valid_domain_with_tld(&host_lower) {
        if host_lower.ends_with(".local") {
            "http"
        } else {
            "https"
        }
    } else {
        return None;
    };
    let candidate = format!("{scheme}://{trimmed}");
    WebUrl::parse(&candidate).ok().map(|_| candidate)
}

fn is_valid_domain_with_tld(host: &str) -> bool {
    let domain = host.strip_suffix('.').unwrap_or(host);
    if !domain.contains('.') {
        return false;
    }
    let mut labels = domain.split('.');
    let mut count = 0usize;
    let mut last = "";
    for label in &mut labels {
        if label.is_empty()
            || label.len() > 63
            || label.starts_with('-')
            || label.ends_with('-')
            || !label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return false;
        }
        last = label;
        count += 1;
    }
    if count < 2 {
        return false;
    }
    let ascii_tld = (2..=24).contains(&last.len()) && last.bytes().all(|b| b.is_ascii_alphabetic());
    let punycode_tld = last.starts_with("xn--")
        && last.len() >= 6
        && last.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    ascii_tld || punycode_tld
}

fn percent_encode_query(input: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(input.len() * 2);
    for &byte in input.as_bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push('%');
            out.push(HEX[(byte >> 4) as usize] as char);
            out.push(HEX[(byte & 0x0f) as usize] as char);
        }
    }
    out
}

fn split_host_port(input: &str) -> Option<(&str, &str)> {
    if let Some(literal) = input.strip_prefix('[') {
        let (host, port) = literal.split_once(']')?;
        host.parse::<Ipv6Addr>().ok()?;
        return Some((&input[..host.len() + 2], port));
    }
    let colon = input.find(':').unwrap_or(input.len());
    let (host, port) = input.split_at(colon);
    let name = host.strip_suffix('.').unwrap_or(host);
    let valid = name.split('.').all(|label| {
        !label.is_empty()
            && label.chars().all(|c| {
                c.is_ascii_alphanumeric()
                    || matches!(c, '-' | '_')
                    || (!c.is_ascii() && c.is_alphanumeric())
            })
    });
    valid.then_some((host, port))
}

fn valid_port(port: &str) -> bool {
    !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) && port.parse::<u16>().is_ok()
}

impl TryFrom<String> for WebUrl {
    type Error = UrlError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl From<WebUrl> for String {
    fn from(value: WebUrl) -> Self {
        value.0
    }
}

impl fmt::Debug for WebUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WebUrl")
            .field("host", &self.host())
            .finish()
    }
}
