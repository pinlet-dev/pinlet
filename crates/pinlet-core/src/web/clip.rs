use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::WebUrl;

pub(super) const MIN_REGION: f32 = 8.0;
pub(super) const MAX_VIEWPORT: u32 = 16_384;
pub(super) const MAX_SCROLL: f32 = 10_000_000.0;

#[derive(Copy, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CssPoint {
    pub x: f32,
    pub y: f32,
}

#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CssRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl CssRect {
    pub fn clamp_inside(&self, vp: &SourceViewport) -> CssRect {
        let width = (vp.width_css as f32).max(MIN_REGION);
        let height = (vp.height_css as f32).max(MIN_REGION);
        let w = finite_or(self.w, MIN_REGION).clamp(MIN_REGION, width);
        let h = finite_or(self.h, MIN_REGION).clamp(MIN_REGION, height);
        CssRect {
            x: finite_or(self.x, 0.0).clamp(0.0, width - w),
            y: finite_or(self.y, 0.0).clamp(0.0, height - h),
            w,
            h,
        }
    }

    pub fn right(&self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SourceViewport {
    pub width_css: u32,
    pub height_css: u32,
    pub dpr: f32,
    #[serde(default)]
    pub scrollbar_w_css: u16,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ClipStrategy {
    CssTransform,
    #[default]
    #[serde(other)]
    VisualOffset,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ScrollbarPolicy {
    Hide,
    Native,
    #[default]
    #[serde(other)]
    TransparentGutter,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum CookiePolicy {
    #[default]
    #[serde(alias = "non_http_only")]
    NonHttpOnly,
    #[serde(alias = "all")]
    All,
    #[serde(alias = "off", other)]
    Off,
}

impl CookiePolicy {
    /// Apply the stricter of the requested policy and a local policy.
    pub fn restricted_by(self, local: Self) -> Self {
        match (self, local) {
            (Self::Off, _) | (_, Self::Off) => Self::Off,
            (Self::NonHttpOnly, _) | (_, Self::NonHttpOnly) => Self::NonHttpOnly,
            (Self::All, Self::All) => Self::All,
        }
    }
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClipOrigin {
    Picker,
    Chrome,
    Edge,
    #[default]
    #[serde(other)]
    Debug,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum UserAgentKind {
    Default,
    #[default]
    #[serde(other)]
    Desktop,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WebClipSpec {
    pub url: WebUrl,
    pub viewport: SourceViewport,
    pub region: CssRect,
    #[serde(default)]
    pub scroll: CssPoint,
    #[serde(default)]
    pub strategy: ClipStrategy,
    #[serde(default)]
    pub scrollbar: ScrollbarPolicy,
    #[serde(default)]
    pub cookie_policy: CookiePolicy,
    #[serde(default)]
    pub origin: ClipOrigin,
    #[serde(default = "yes")]
    pub muted: bool,
    #[serde(default)]
    pub reload_every_s: Option<u32>,
    #[serde(default)]
    pub user_agent: UserAgentKind,
    #[serde(default)]
    pub title_hint: String,
    #[serde(default)]
    pub hide_selectors: Vec<String>,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Error)]
pub enum ClipError {
    #[error("viewport dimensions out of range")]
    Viewport,
    #[error("non-finite or negative clip coordinates")]
    Coordinates,
    #[error("visible region is smaller than 8 by 8 CSS pixels")]
    RegionTooSmall,
    #[error("invalid hide selectors")]
    Selectors,
}

impl WebClipSpec {
    pub fn validated(mut self) -> Result<Self, ClipError> {
        let vp = &mut self.viewport;
        if !(200..=MAX_VIEWPORT).contains(&vp.width_css)
            || !(120..=MAX_VIEWPORT).contains(&vp.height_css)
        {
            return Err(ClipError::Viewport);
        }
        let r = &mut self.region;
        if !vp.dpr.is_finite()
            || [r.x, r.y, r.w, r.h, self.scroll.x, self.scroll.y]
                .into_iter()
                .any(|value| !value.is_finite() || value < 0.0)
        {
            return Err(ClipError::Coordinates);
        }
        r.w = r.w.min(vp.width_css as f32 - r.x);
        r.h = r.h.min(vp.height_css as f32 - r.y);
        if r.w < MIN_REGION || r.h < MIN_REGION {
            return Err(ClipError::RegionTooSmall);
        }
        if self.hide_selectors.len() > 16 || !self.hide_selectors.iter().all(|s| valid_selector(s))
        {
            return Err(ClipError::Selectors);
        }
        vp.dpr = vp.dpr.clamp(0.5, 8.0);
        vp.scrollbar_w_css = vp.scrollbar_w_css.min(40);
        self.scroll.x = self.scroll.x.min(MAX_SCROLL);
        self.scroll.y = self.scroll.y.min(MAX_SCROLL);
        self.reload_every_s = self.reload_every_s.map(|seconds| seconds.clamp(5, 86_400));
        if let Some((end, _)) = self.title_hint.char_indices().nth(128) {
            self.title_hint.truncate(end);
        }
        Ok(self)
    }
}

pub(super) fn valid_selector(value: &str) -> bool {
    let selector = value.trim();
    !selector.is_empty()
        && value.chars().count() <= 200
        && !value.chars().any(char::is_control)
        && !selector.contains(['{', '}', ';'])
        && !selector.contains("</")
        && !selector.contains("/*")
        && !selector.starts_with('@')
        && !selector.ends_with('\\')
}

pub(super) fn finite_or(value: f32, fallback: f32) -> f32 {
    if value.is_finite() {
        value
    } else {
        fallback
    }
}

fn yes() -> bool {
    true
}
