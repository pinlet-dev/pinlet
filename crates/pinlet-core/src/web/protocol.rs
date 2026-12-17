use std::fmt;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::{
    clip::MAX_VIEWPORT,
    cookie::{filter_cookies, CookieRecord, MAX_COOKIES},
    ClipOrigin, CookiePolicy, CssPoint, CssRect, SourceViewport, WebClipSpec, WebUrl,
};

pub const PROTOCOL_VERSION: u32 = 1;
pub const MAX_JSON_BYTES: usize = 256 * 1024;

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "type")]
pub enum ClientMsg {
    #[serde(rename = "hello")]
    Hello {
        v: u32,
        browser: BrowserKind,
        ext_version: String,
    },
    #[serde(rename = "clip.create")]
    ClipCreate(Box<ClipCreateRequest>),
    #[serde(rename = "clip.refresh_cookies")]
    RefreshCookies(Box<RefreshCookiesRequest>),
    #[serde(rename = "ping")]
    Ping { v: u32, req_id: String },
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BrowserKind {
    Chrome,
    Edge,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ClipCreateRequest {
    pub v: u32,
    pub req_id: String,
    pub browser: BrowserKind,
    pub ext_version: String,
    pub page: PageInfo,
    pub region: CssRect,
    pub window: BrowserWindowInfo,
    #[serde(default)]
    pub cookies: Vec<CookieRecord>,
    #[serde(default)]
    pub cookie_policy: CookiePolicy,
}

#[derive(Clone, PartialEq, Deserialize)]
pub struct PageInfo {
    pub url: String,
    #[serde(default)]
    pub title: String,
    pub inner_w: u32,
    pub inner_h: u32,
    pub client_w: u32,
    pub dpr: f32,
    pub zoom: f32,
    #[serde(default)]
    pub scroll_x: f32,
    #[serde(default)]
    pub scroll_y: f32,
}

impl fmt::Debug for PageInfo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PageInfo")
            .field("inner_w", &self.inner_w)
            .field("inner_h", &self.inner_h)
            .finish_non_exhaustive()
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct BrowserWindowInfo {
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
    #[serde(default)]
    pub maximized: bool,
}

#[derive(Clone, PartialEq, Deserialize)]
pub struct RefreshCookiesRequest {
    pub v: u32,
    pub req_id: String,
    pub url: String,
    #[serde(default)]
    pub cookie_policy: CookiePolicy,
    #[serde(default)]
    pub cookies: Vec<CookieRecord>,
}

impl fmt::Debug for RefreshCookiesRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RefreshCookiesRequest")
            .field("v", &self.v)
            .field("cookie_count", &self.cookies.len())
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "type")]
pub enum ClipReply {
    #[serde(rename = "clip.ack")]
    Ack {
        v: u32,
        req_id: String,
        widget_id: String,
    },
    #[serde(rename = "clip.error")]
    Error {
        v: u32,
        req_id: String,
        code: ErrCode,
        message: String,
    },
    #[serde(rename = "hello.ack")]
    HelloAck {
        v: u32,
        app_version: String,
        web_runtime: Option<String>,
    },
    #[serde(rename = "pong")]
    Pong { v: u32 },
    #[serde(rename = "clip.refresh_cookies.ack")]
    RefreshAck { v: u32, req_id: String, count: u32 },
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrCode {
    Invalid,
    Declined,
    RuntimeMissing,
    Busy,
    EngineFailed,
    VersionMismatch,
    TooLarge,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Error)]
pub enum ProtocolError {
    #[error("{0}")]
    Invalid(&'static str),
    #[error("unsupported protocol version {0}")]
    VersionMismatch(u32),
    #[error("request exceeds the size limit")]
    TooLarge,
}

impl ProtocolError {
    pub fn code(self) -> ErrCode {
        match self {
            Self::Invalid(_) => ErrCode::Invalid,
            Self::VersionMismatch(_) => ErrCode::VersionMismatch,
            Self::TooLarge => ErrCode::TooLarge,
        }
    }
}

#[derive(Copy, Clone, Debug)]
pub struct ProtocolLimits {
    pub max_json_bytes: usize,
    pub max_cookies: usize,
}

impl Default for ProtocolLimits {
    fn default() -> Self {
        Self {
            max_json_bytes: MAX_JSON_BYTES,
            max_cookies: MAX_COOKIES,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ValidatedClip {
    pub spec: WebClipSpec,
    pub browser_window: BrowserWindowInfo,
    pub cookies: Vec<CookieRecord>,
    pub rejected_cookies: u32,
    pub req_id: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ValidatedRefresh {
    pub url: WebUrl,
    pub cookies: Vec<CookieRecord>,
    pub rejected_cookies: u32,
    pub req_id: String,
}

impl ClipCreateRequest {
    pub fn validate(self, caps: &ProtocolLimits) -> Result<ValidatedClip, ProtocolError> {
        check_header(self.v, &self.req_id, self.cookies.len(), caps)?;
        let page = self.page;
        let url =
            WebUrl::parse(&page.url).map_err(|_| ProtocolError::Invalid("invalid page URL"))?;
        if page.client_w > page.inner_w {
            return Err(ProtocolError::Invalid(
                "client width exceeds viewport width",
            ));
        }
        if !(200..=MAX_VIEWPORT).contains(&page.inner_w)
            || !(120..=MAX_VIEWPORT).contains(&page.inner_h)
            || !(0.5..=8.0).contains(&page.dpr)
            || !(0.25..=5.0).contains(&page.zoom)
        {
            return Err(ProtocolError::Invalid("invalid viewport metrics"));
        }
        let spec = WebClipSpec {
            url,
            viewport: SourceViewport {
                width_css: page.inner_w,
                height_css: page.inner_h,
                dpr: page.dpr,
                scrollbar_w_css: (page.inner_w - page.client_w) as u16,
            },
            region: self.region,
            scroll: CssPoint {
                x: page.scroll_x,
                y: page.scroll_y,
            },
            strategy: Default::default(),
            scrollbar: Default::default(),
            cookie_policy: self.cookie_policy,
            origin: match self.browser {
                BrowserKind::Chrome => ClipOrigin::Chrome,
                BrowserKind::Edge => ClipOrigin::Edge,
            },
            muted: true,
            reload_every_s: None,
            user_agent: Default::default(),
            title_hint: page.title,
            hide_selectors: Vec::new(),
        }
        .validated()
        .map_err(|_| ProtocolError::Invalid("invalid clip region or scroll"))?;
        let (cookies, rejected_cookies) = filter_cookies(
            self.cookies,
            &spec.url,
            self.cookie_policy,
            caps.max_cookies,
        );
        Ok(ValidatedClip {
            spec,
            browser_window: self.window,
            cookies,
            rejected_cookies,
            req_id: self.req_id,
        })
    }
}

impl RefreshCookiesRequest {
    pub fn validate(self, caps: &ProtocolLimits) -> Result<ValidatedRefresh, ProtocolError> {
        check_header(self.v, &self.req_id, self.cookies.len(), caps)?;
        let url =
            WebUrl::parse(&self.url).map_err(|_| ProtocolError::Invalid("invalid page URL"))?;
        let (cookies, rejected_cookies) =
            filter_cookies(self.cookies, &url, self.cookie_policy, caps.max_cookies);
        Ok(ValidatedRefresh {
            url,
            cookies,
            rejected_cookies,
            req_id: self.req_id,
        })
    }
}

pub fn decode_client_msg(bytes: &[u8], caps: &ProtocolLimits) -> Result<ClientMsg, ProtocolError> {
    #[derive(Deserialize)]
    struct Envelope {
        v: u32,
    }
    if bytes.len() > caps.max_json_bytes.min(MAX_JSON_BYTES) {
        return Err(ProtocolError::TooLarge);
    }
    let invalid_json = |_| ProtocolError::Invalid("invalid request JSON");
    let envelope: Envelope = serde_json::from_slice(bytes).map_err(invalid_json)?;
    check_version(envelope.v)?;
    let message = serde_json::from_slice(bytes).map_err(invalid_json)?;
    match &message {
        ClientMsg::Hello { .. } => {}
        ClientMsg::Ping { v, req_id } => check_header(*v, req_id, 0, caps)?,
        ClientMsg::ClipCreate(req) => check_header(req.v, &req.req_id, req.cookies.len(), caps)?,
        ClientMsg::RefreshCookies(req) => {
            check_header(req.v, &req.req_id, req.cookies.len(), caps)?
        }
    }
    Ok(message)
}

fn check_version(version: u32) -> Result<(), ProtocolError> {
    if version == PROTOCOL_VERSION {
        Ok(())
    } else {
        Err(ProtocolError::VersionMismatch(version))
    }
}

pub(crate) fn valid_request_id(req_id: &str) -> bool {
    (1..=64).contains(&req_id.len())
        && req_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

fn check_header(
    v: u32,
    req_id: &str,
    cookies: usize,
    limits: &ProtocolLimits,
) -> Result<(), ProtocolError> {
    check_version(v)?;
    if !valid_request_id(req_id) {
        return Err(ProtocolError::Invalid("invalid request ID"));
    }
    if cookies > limits.max_cookies.min(MAX_COOKIES) {
        return Err(ProtocolError::TooLarge);
    }
    Ok(())
}
