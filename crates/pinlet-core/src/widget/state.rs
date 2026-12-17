use serde::{Deserialize, Serialize};

use crate::geometry::{MonitorId, PhysSize, ScreenRect};
use crate::web::{portal, WebClipSpec};

use super::{Opacity, WidgetId};

pub use crate::config::{DefaultWidgetMode, SourceClosedPolicy, WidgetDefaults};

/// Opaque, platform-defined window token. It is never stored as a durable live reference.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct WindowToken(pub u64);

/// Mutually exclusive v2.5 desktop widget classification.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DesktopWidgetKind {
    /// Independent WebView2 + DirectComposition web widget.
    WebWidget,
    /// Read-only local desktop application monitor (WGC CreateForWindow, no input forwarding).
    WindowMonitor,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum LiveSource {
    /// Mirrors visible desktop pixels, including windows that occlude the source.
    ScreenRegion {
        monitor: MonitorId,
        rect: ScreenRect,
    },
    /// Mirrors a window. The crop is local to the visible window frame.
    Window {
        window: WindowToken,
        crop: ScreenRect,
        title_hint: String,
        fallback_region: ScreenRect,
    },
    /// Rendered by the platform web engine independently of capture streams.
    WebClip(Box<WebClipSpec>),
}

impl LiveSource {
    pub fn is_web(&self) -> bool {
        matches!(self, Self::WebClip(_))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum WidgetMode {
    Snapshot,
    Live(LiveSource),
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Interaction {
    /// Allows drag, resize, wheel and context-menu actions.
    Normal,
    /// Keeps the position and size fixed while retaining wheel and menu actions.
    Locked,
    /// Passes input through to the underlying window.
    ClickThrough,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum SourceHealth {
    Ok,
    PausedByUser,
    SourceMinimized,
    SourceClosed,
    CaptureLost { reason: String },
    Unsupported { reason: String },
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RefreshRate {
    Manual,
    /// A continuous refresh rate in `1..=60` frames per second.
    Fps(u8),
}

impl RefreshRate {
    pub(crate) fn clamped(self) -> Self {
        match self {
            Self::Manual => Self::Manual,
            Self::Fps(fps) => Self::Fps(fps.clamp(1, 60)),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WidgetState {
    pub id: WidgetId,
    pub title: String,
    pub mode: WidgetMode,
    /// Source of truth for the window position and size in physical pixels.
    pub frame: ScreenRect,
    /// Size of the captured source region, independent of the displayed zoom.
    pub source_size: PhysSize,
    /// Derived from the frame and source widths.
    pub scale: f32,
    pub opacity: Opacity,
    pub always_on_top: bool,
    pub interaction: Interaction,
    pub lock_aspect: bool,
    pub refresh: RefreshRate,
    pub visible: bool,
    pub health: SourceHealth,
    #[serde(default)]
    pub is_muted: bool,
    pub created_at_unix_ms: u64,
}

impl WidgetState {
    /// Places a new widget over exactly the selected physical pixels.
    pub fn from_selection(
        id: WidgetId,
        rect: ScreenRect,
        mode: WidgetMode,
        defaults: &crate::config::WidgetDefaults,
        now_ms: u64,
    ) -> Self {
        let is_muted = match &mode {
            WidgetMode::Live(LiveSource::WebClip(spec)) => spec.muted,
            WidgetMode::Snapshot
            | WidgetMode::Live(LiveSource::ScreenRegion { .. } | LiveSource::Window { .. }) => {
                false
            }
        };
        Self {
            id,
            title: format!("Widget {}", id.0),
            mode,
            frame: rect,
            source_size: rect.size(),
            scale: 1.0,
            opacity: defaults.default_opacity,
            always_on_top: defaults.always_on_top,
            interaction: Interaction::Normal,
            lock_aspect: defaults.lock_aspect,
            refresh: defaults.live_refresh.clamped(),
            visible: true,
            health: SourceHealth::Ok,
            is_muted,
            created_at_unix_ms: now_ms,
        }
    }

    pub fn recompute_scale(&mut self) {
        self.scale = frame_scale(self.frame.w, self.source_size.w);
    }

    pub fn is_live(&self) -> bool {
        matches!(self.mode, WidgetMode::Live(_))
    }

    pub fn web_clip(&self) -> Option<&WebClipSpec> {
        match &self.mode {
            WidgetMode::Live(LiveSource::WebClip(spec)) => Some(spec),
            WidgetMode::Snapshot
            | WidgetMode::Live(LiveSource::ScreenRegion { .. } | LiveSource::Window { .. }) => None,
        }
    }

    /// Classifies this widget into one of the two mutually exclusive v2.5 desktop widget types
    /// when applicable.
    pub fn desktop_kind(&self) -> Option<DesktopWidgetKind> {
        match &self.mode {
            WidgetMode::Live(LiveSource::WebClip(_)) => Some(DesktopWidgetKind::WebWidget),
            WidgetMode::Live(LiveSource::Window { .. }) => Some(DesktopWidgetKind::WindowMonitor),
            WidgetMode::Snapshot | WidgetMode::Live(LiveSource::ScreenRegion { .. }) => None,
        }
    }

    pub fn from_web_clip(
        id: WidgetId,
        spec: WebClipSpec,
        frame: ScreenRect,
        k0: f32,
        defaults: &WidgetDefaults,
        now_ms: u64,
    ) -> Self {
        let source_size = portal::frame_for_k(&spec.region, k0);
        let title = spec.title_hint.clone();
        let mode = WidgetMode::Live(LiveSource::WebClip(Box::new(spec)));
        let mut widget = Self::from_selection(id, frame, mode, defaults, now_ms);
        if !title.is_empty() {
            widget.title = title;
        }
        widget.source_size = source_size;
        widget.lock_aspect = true;
        widget.refresh = RefreshRate::Manual;
        widget.recompute_scale();
        widget
    }

    pub fn web_scale_k(&self) -> Option<f32> {
        self.web_clip()
            .map(|spec| portal::k_for_frame(&spec.region, self.frame.w))
    }
}

pub(super) fn frame_scale(frame_width: u32, source_width: u32) -> f32 {
    if source_width == 0 {
        1.0
    } else {
        frame_width as f32 / source_width as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pinning_keeps_the_selection_and_applies_widget_defaults() {
        let rect = ScreenRect::new(-2560, -10, 480, 360);
        let source = LiveSource::ScreenRegion {
            monitor: MonitorId(2),
            rect,
        };
        let defaults = WidgetDefaults {
            default_opacity: Opacity::new(0.55),
            always_on_top: false,
            lock_aspect: false,
            live_refresh: RefreshRate::Fps(200),
            ..WidgetDefaults::default()
        };
        let widget = WidgetState::from_selection(
            WidgetId(3),
            rect,
            WidgetMode::Live(source.clone()),
            &defaults,
            123,
        );
        assert_eq!(widget.title, "Widget 3");
        assert_eq!(widget.mode, WidgetMode::Live(source));
        assert_eq!(widget.frame, rect);
        assert_eq!(widget.source_size, rect.size());
        assert_eq!(widget.scale, 1.0);
        assert_eq!(widget.opacity, defaults.default_opacity);
        assert!(!widget.always_on_top);
        assert!(!widget.lock_aspect);
        assert_eq!(widget.refresh, RefreshRate::Fps(60));
        assert_eq!(widget.interaction, Interaction::Normal);
        assert_eq!(widget.health, SourceHealth::Ok);
        assert!(widget.is_live() && widget.visible);
        assert_eq!(widget.created_at_unix_ms, 123);
    }

    #[test]
    fn recomputes_scale_and_has_a_finite_zero_width_fallback() {
        let mut widget = WidgetState::from_selection(
            WidgetId(1),
            ScreenRect::new(-100, 0, 40, 20),
            WidgetMode::Snapshot,
            &WidgetDefaults::default(),
            0,
        );
        widget.frame.w = 80;
        widget.recompute_scale();
        assert_eq!(widget.scale, 2.0);
        assert_eq!(widget.source_size, PhysSize::new(40, 20));
        widget.source_size.w = 0;
        widget.recompute_scale();
        assert_eq!(widget.scale, 1.0);
        assert!(!widget.is_live());
    }
}
