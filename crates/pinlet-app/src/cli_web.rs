use std::ffi::OsString;

use pinlet_core::{
    geometry::{ScreenRect, VirtualDesktop},
    web::{
        portal::frame_for_k, ClipOrigin, ClipStrategy, CookiePolicy, CssPoint, CssRect,
        ScrollbarPolicy, SourceViewport, UserAgentKind, WebClipSpec, WebUrl,
    },
};

#[derive(Default)]
pub(crate) struct WebArguments {
    url: Option<WebUrl>,
    viewport: Option<(u32, u32)>,
    region: Option<[f32; 4]>,
    scroll: Option<[f32; 2]>,
}

impl WebArguments {
    pub fn parse(
        &mut self,
        flag: &str,
        arguments: &mut impl Iterator<Item = OsString>,
    ) -> Result<bool, String> {
        let mut value = || {
            arguments
                .next()
                .and_then(|value| value.into_string().ok())
                .ok_or_else(|| format!("{flag} requires a value"))
        };
        match flag {
            "--debug-web-clip" => {
                self.url =
                    Some(WebUrl::parse(&value()?).map_err(|_| "Invalid HTTP(S) web address")?);
            }
            "--viewport" => {
                let text = value()?;
                let (width, height) = text
                    .split_once(['x', 'X'])
                    .ok_or("--viewport expects WxH")?;
                self.viewport = Some((
                    width.parse().map_err(|_| "--viewport expects WxH")?,
                    height.parse().map_err(|_| "--viewport expects WxH")?,
                ));
            }
            "--region" => self.region = Some(parse_coords(&value()?, "--region expects x,y,w,h")?),
            "--scroll" => self.scroll = Some(parse_coords(&value()?, "--scroll expects x,y")?),
            _ => return Ok(false),
        }
        Ok(true)
    }

    pub fn finish(self) -> Result<Option<DebugWebClip>, String> {
        let Some(url) = self.url else {
            if self.viewport.is_some() || self.region.is_some() || self.scroll.is_some() {
                return Err("Web debug options require --debug-web-clip".into());
            }
            return Ok(None);
        };
        let (width_css, height_css) = self.viewport.unwrap_or((1536, 730));
        let [x, y, w, h] = self
            .region
            .unwrap_or([0.0, 0.0, width_css as f32, height_css as f32]);
        let [sx, sy] = self.scroll.unwrap_or_default();
        let title_hint = url.host().to_owned();
        let clip = WebClipSpec {
            url,
            viewport: SourceViewport {
                width_css,
                height_css,
                dpr: 1.0,
                scrollbar_w_css: 0,
            },
            region: CssRect { x, y, w, h },
            scroll: CssPoint { x: sx, y: sy },
            strategy: ClipStrategy::VisualOffset,
            scrollbar: ScrollbarPolicy::TransparentGutter,
            cookie_policy: CookiePolicy::Off,
            origin: ClipOrigin::Debug,
            muted: true,
            reload_every_s: None,
            user_agent: UserAgentKind::Desktop,
            title_hint,
            hide_selectors: Vec::new(),
        }
        .validated()
        .map_err(|error| format!("Invalid web geometry: {error}"))?;
        Ok(Some(DebugWebClip { clip }))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct DebugWebClip {
    pub clip: WebClipSpec,
}

impl DebugWebClip {
    pub fn frame(&self, desktop: &VirtualDesktop, index: u32) -> ScreenRect {
        let size = frame_for_k(&self.clip.region, 1.0);
        let origin = desktop
            .primary()
            .map(|monitor| monitor.work_area.origin())
            .unwrap_or_default();
        let offset = 48 + 40 * index.min(12) as i32;
        desktop.clamp_rect_visible(&ScreenRect::new(
            origin.x.saturating_add(offset),
            origin.y.saturating_add(offset),
            size.w,
            size.h,
        ))
    }
}

fn parse_coords<const N: usize>(value: &str, error: &'static str) -> Result<[f32; N], String> {
    let mut parts = value.split(',');
    let mut coordinates = [0.0; N];
    for point in &mut coordinates {
        *point = parts
            .next()
            .and_then(|value| value.trim().parse().ok())
            .ok_or(error)?;
    }
    if parts.next().is_some() {
        return Err(error.into());
    }
    Ok(coordinates)
}
