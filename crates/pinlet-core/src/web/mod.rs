//! Platform-independent web clip data and decisions.

pub mod browser_profile;
pub mod clip;
pub mod cookie;
pub mod frame;
pub mod input_mode;
pub mod persist_v2;
pub mod picker;
pub mod placement;
pub mod portal;
pub mod portal_css;
pub mod protocol;
pub mod url;

pub use browser_profile::{
    classify_address_bar, select_address_bar_url, AddressBarCandidate, AddressBarMatch,
    BrowserKind, BrowserProfile,
};
pub use clip::{
    ClipError, ClipOrigin, ClipStrategy, CookiePolicy, CssPoint, CssRect, ScrollbarPolicy,
    SourceViewport, UserAgentKind, WebClipSpec,
};
pub use url::{normalize_browser_url, resolve_launcher_input, UrlError, WebUrl};
