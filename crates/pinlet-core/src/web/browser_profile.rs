//! Per-browser UI Automation matching profiles for zero-extension URL and viewport extraction.

use crate::web::{normalize_browser_url, WebUrl};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum BrowserKind {
    Chrome,
    Edge,
    Brave,
    Vivaldi,
    Arc,
    Firefox,
    ChromiumOther,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct BrowserProfile {
    pub kind: BrowserKind,
    pub exe_names: &'static [&'static str],
    pub window_classes: &'static [&'static str],
    pub address_bar_automation_ids: &'static [&'static str],
    pub address_bar_class_names: &'static [&'static str],
    pub address_bar_names: &'static [&'static str],
    pub renderer_child_class: Option<&'static str>,
}

const CHROMIUM_NAMES: &[&str] = &[
    "address and search bar",
    "地址和搜索栏",
    "地址和搜尋列",
    "アドレスと検索バー",
    "주소창 및 검색창",
    "barra de direcciones y de búsqueda",
    "barre d'adresse et de recherche",
    "adress- und suchleiste",
    "omnibox",
];

const FIREFOX_NAMES: &[&str] = &[
    "search with",
    "enter address",
    "url",
    "地址",
    "検索または",
    "주소",
    "dirección",
    "adresse",
];

pub const PROFILE_CHROME: BrowserProfile = BrowserProfile {
    kind: BrowserKind::Chrome,
    exe_names: &["chrome.exe"],
    window_classes: &["Chrome_WidgetWin_1"],
    address_bar_automation_ids: &["view_1012"],
    address_bar_class_names: &["OmniboxViewViews"],
    address_bar_names: CHROMIUM_NAMES,
    renderer_child_class: Some("Chrome_RenderWidgetHostHWND"),
};

pub const PROFILE_EDGE: BrowserProfile = BrowserProfile {
    kind: BrowserKind::Edge,
    exe_names: &["msedge.exe"],
    window_classes: &["Chrome_WidgetWin_1"],
    address_bar_automation_ids: &["view_1022", "addressEditBox"],
    address_bar_class_names: &["OmniboxViewViews"],
    address_bar_names: CHROMIUM_NAMES,
    renderer_child_class: Some("Chrome_RenderWidgetHostHWND"),
};

pub const PROFILE_BRAVE: BrowserProfile = BrowserProfile {
    kind: BrowserKind::Brave,
    exe_names: &["brave.exe"],
    window_classes: &["Chrome_WidgetWin_1"],
    address_bar_automation_ids: &["view_1012", "view_1022"],
    address_bar_class_names: &["OmniboxViewViews"],
    address_bar_names: CHROMIUM_NAMES,
    renderer_child_class: Some("Chrome_RenderWidgetHostHWND"),
};

pub const PROFILE_FIREFOX: BrowserProfile = BrowserProfile {
    kind: BrowserKind::Firefox,
    exe_names: &["firefox.exe", "zen.exe", "waterfox.exe", "floorp.exe"],
    window_classes: &["MozillaWindowClass"],
    address_bar_automation_ids: &["urlbar-input"],
    address_bar_class_names: &[],
    address_bar_names: FIREFOX_NAMES,
    renderer_child_class: None,
};

pub const PROFILE_VIVALDI: BrowserProfile = BrowserProfile {
    kind: BrowserKind::Vivaldi,
    exe_names: &["vivaldi.exe"],
    window_classes: &["Chrome_WidgetWin_1"],
    address_bar_automation_ids: &["view_1012", "view_1022", "addressEditBox"],
    address_bar_class_names: &["OmniboxViewViews"],
    address_bar_names: CHROMIUM_NAMES,
    renderer_child_class: Some("Chrome_RenderWidgetHostHWND"),
};

pub const PROFILE_ARC: BrowserProfile = BrowserProfile {
    kind: BrowserKind::Arc,
    exe_names: &["arc.exe"],
    window_classes: &["Chrome_WidgetWin_1"],
    address_bar_automation_ids: &["view_1012", "view_1022", "addressEditBox"],
    address_bar_class_names: &["OmniboxViewViews"],
    address_bar_names: CHROMIUM_NAMES,
    renderer_child_class: Some("Chrome_RenderWidgetHostHWND"),
};

pub const PROFILE_CHROMIUM_OTHER: BrowserProfile = BrowserProfile {
    kind: BrowserKind::ChromiumOther,
    exe_names: &["opera.exe", "chromium.exe", "thorium.exe", "browser.exe"],
    window_classes: &["Chrome_WidgetWin_1"],
    address_bar_automation_ids: &["view_1012", "view_1022", "addressEditBox"],
    address_bar_class_names: &["OmniboxViewViews"],
    address_bar_names: CHROMIUM_NAMES,
    renderer_child_class: Some("Chrome_RenderWidgetHostHWND"),
};

const ALL_PROFILES: &[BrowserProfile] = &[
    PROFILE_CHROME,
    PROFILE_EDGE,
    PROFILE_BRAVE,
    PROFILE_VIVALDI,
    PROFILE_ARC,
    PROFILE_FIREFOX,
    PROFILE_CHROMIUM_OTHER,
];

impl BrowserProfile {
    /// Detects the matching browser profile from a top-level Win32 window class and process exe.
    ///
    /// When the executable name is known, only mainstream browser binaries match so Electron /
    /// Chromium-based desktop apps (VS Code, Discord, WeChat, etc.) are routed as local windows
    /// instead of web browsers.
    pub fn detect(window_class: &str, exe_name: Option<&str>) -> Option<Self> {
        if let Some(exe) = exe_name {
            let lower = exe.to_ascii_lowercase();
            for profile in ALL_PROFILES {
                if profile.exe_names.iter().any(|known| *known == lower) {
                    return Some(*profile);
                }
            }
            return None;
        }
        if window_class == "MozillaWindowClass" {
            return Some(PROFILE_FIREFOX);
        }
        if window_class
            .strip_prefix("Chrome_WidgetWin_")
            .is_some_and(|suffix| !suffix.is_empty())
        {
            return Some(PROFILE_CHROMIUM_OTHER);
        }
        None
    }
}

/// Metadata read from a single UIA `Edit` control candidate inside a browser window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddressBarCandidate {
    pub automation_id: String,
    pub class_name: String,
    pub name: String,
    pub value: String,
}

/// Outcome of inspecting UIA address-bar candidates inside a detected browser window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AddressBarMatch {
    External(WebUrl),
    InternalPage,
    NotFound,
}

/// Selects the best address-bar candidate for the detected browser profile and normalizes its URL.
///
/// If a strong address-bar match (by AutomationId, ClassName, or localized Name) contains an
/// internal browser URL (`edge://`, `chrome://`, `about:`, `file://`, etc.), returns `None`
/// immediately rather than falling back to unrelated page `<input>` fields.
pub fn select_address_bar_url(
    profile: &BrowserProfile,
    candidates: &[AddressBarCandidate],
) -> Option<WebUrl> {
    match classify_address_bar(profile, candidates) {
        AddressBarMatch::External(url) => Some(url),
        AddressBarMatch::InternalPage | AddressBarMatch::NotFound => None,
    }
}

/// Distinguishes an explicit internal browser page from an unavailable UIA address bar.
pub fn classify_address_bar(
    profile: &BrowserProfile,
    candidates: &[AddressBarCandidate],
) -> AddressBarMatch {
    let mut strong_candidates: Vec<(u8, &AddressBarCandidate)> = Vec::new();
    let mut generic_candidates: Vec<&AddressBarCandidate> = Vec::new();

    for candidate in candidates {
        if candidate.value.trim().is_empty() {
            continue;
        }
        let score = match_score(profile, candidate);
        if score > 0 {
            strong_candidates.push((score, candidate));
        } else {
            generic_candidates.push(candidate);
        }
    }

    if !strong_candidates.is_empty() {
        strong_candidates.sort_by_key(|a| std::cmp::Reverse(a.0));
        for (_, candidate) in strong_candidates {
            if let Some(url) = normalize_browser_url(&candidate.value) {
                return AddressBarMatch::External(url);
            }
            if is_explicit_internal_or_non_web(&candidate.value) {
                return AddressBarMatch::InternalPage;
            }
        }
        return AddressBarMatch::NotFound;
    }

    for candidate in generic_candidates {
        if let Some(url) = normalize_browser_url(&candidate.value) {
            return AddressBarMatch::External(url);
        }
    }
    AddressBarMatch::NotFound
}

fn match_score(profile: &BrowserProfile, candidate: &AddressBarCandidate) -> u8 {
    let auto_id = candidate.automation_id.trim();
    if !auto_id.is_empty()
        && profile
            .address_bar_automation_ids
            .iter()
            .any(|id| id.eq_ignore_ascii_case(auto_id))
    {
        return 3;
    }
    let class = candidate.class_name.trim();
    if !class.is_empty()
        && profile
            .address_bar_class_names
            .iter()
            .any(|cls| cls.eq_ignore_ascii_case(class))
    {
        return 2;
    }
    let name_lower = candidate.name.trim().to_ascii_lowercase();
    if !name_lower.is_empty()
        && profile
            .address_bar_names
            .iter()
            .any(|needle| name_lower.contains(needle))
    {
        return 1;
    }
    0
}

fn is_explicit_internal_or_non_web(raw: &str) -> bool {
    let lower = raw.trim().to_ascii_lowercase();
    [
        "edge://",
        "chrome://",
        "brave://",
        "vivaldi://",
        "opera://",
        "about:",
        "file://",
        "chrome-extension://",
        "moz-extension://",
        "view-source:",
        "javascript:",
        "data:",
    ]
    .iter()
    .any(|prefix| lower.starts_with(prefix))
}
