use core::net::IpAddr;
use std::fmt;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::{CookiePolicy, WebUrl};

pub const MAX_COOKIES: usize = 200;
const MAX_COOKIE_FIELD_BYTES: usize = 4096;

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SameSite {
    #[default]
    #[serde(alias = "Unspecified")]
    Unspecified,
    #[serde(alias = "none", alias = "NoRestriction")]
    NoRestriction,
    #[serde(alias = "Lax")]
    Lax,
    #[serde(alias = "Strict")]
    Strict,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct CookieRecord {
    pub name: String,
    pub value: String,
    pub domain: String,
    pub path: String,
    pub secure: bool,
    pub http_only: bool,
    #[serde(default)]
    pub same_site: SameSite,
    #[serde(default, rename = "expires", alias = "expires_unix_s")]
    pub expires_unix_s: Option<f64>,
}

impl Drop for CookieRecord {
    fn drop(&mut self) {
        let mut bytes = std::mem::take(&mut self.value).into_bytes();
        std::hint::black_box(&mut bytes).fill(0);
        std::hint::black_box(&bytes);
    }
}

impl fmt::Debug for CookieRecord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CookieRecord")
            .field("value", &"***")
            .field("secure", &self.secure)
            .field("http_only", &self.http_only)
            .field("same_site", &self.same_site)
            .finish_non_exhaustive()
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Error)]
pub enum CookieReject {
    #[error("cookie domain does not match")]
    DomainMismatch,
    #[error("cookie policy denied the record")]
    HttpOnlyNotAllowed,
    #[error("invalid cookie name")]
    BadName,
    #[error("invalid cookie value, path or expiry")]
    BadValue,
    #[error("secure cookie requires HTTPS")]
    SecureOnInsecureUrl,
    #[error("cookie prefix requirements not met")]
    PrefixViolation,
    #[error("cookie field too large")]
    TooLarge,
}

pub fn validate_cookie_for_url(
    c: &CookieRecord,
    url: &WebUrl,
    policy: CookiePolicy,
) -> Result<(), CookieReject> {
    if policy == CookiePolicy::Off || (c.http_only && policy != CookiePolicy::All) {
        return Err(CookieReject::HttpOnlyNotAllowed);
    }
    if [&c.name, &c.value, &c.domain, &c.path]
        .iter()
        .any(|s| s.len() > MAX_COOKIE_FIELD_BYTES)
    {
        return Err(CookieReject::TooLarge);
    }
    if c.name.is_empty()
        || c.name
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace() || matches!(ch, ';' | '='))
    {
        return Err(CookieReject::BadName);
    }
    let invalid_value = |ch: char| ch.is_control() || ch == ';';
    if c.value.chars().any(invalid_value)
        || !c.path.starts_with('/')
        || c.path.chars().any(invalid_value)
        || c.expires_unix_s.is_some_and(|value| !value.is_finite())
    {
        return Err(CookieReject::BadValue);
    }
    let domain = c.domain.to_lowercase();
    if !domain_matches(url.host(), &domain) {
        return Err(CookieReject::DomainMismatch);
    }
    if c.secure && !url.is_secure() {
        return Err(CookieReject::SecureOnInsecureUrl);
    }
    if (c.name.starts_with("__Host-") && (!c.secure || domain.starts_with('.') || c.path != "/"))
        || (c.name.starts_with("__Secure-") && !c.secure)
    {
        return Err(CookieReject::PrefixViolation);
    }
    Ok(())
}

fn domain_matches(host: &str, domain: &str) -> bool {
    let base = domain.strip_prefix('.').unwrap_or(domain);
    if !base.contains('.') || base.split('.').any(str::is_empty) {
        return false;
    }
    if domain == base {
        return host == base;
    }
    host.parse::<IpAddr>().is_err()
        && (host == base
            || host
                .strip_suffix(base)
                .is_some_and(|prefix| prefix.ends_with('.')))
}

pub fn filter_cookies(
    list: Vec<CookieRecord>,
    url: &WebUrl,
    policy: CookiePolicy,
    max: usize,
) -> (Vec<CookieRecord>, u32) {
    let total = list.len();
    let accepted = list
        .into_iter()
        .filter(|c| validate_cookie_for_url(c, url, policy).is_ok())
        .take(max.min(MAX_COOKIES))
        .collect::<Vec<_>>();
    let rejected = u32::try_from(total - accepted.len()).unwrap_or(u32::MAX);
    (accepted, rejected)
}
