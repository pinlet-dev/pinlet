//! State and operations for pinned widgets.

pub mod geometry;
pub mod hit_test;
pub mod hit_test_web;
pub mod id;
pub mod opacity;
pub mod persist;
pub mod registry;
pub mod state;

pub use geometry::{constrain_aspect, scaled_frame, ResizeEdge, MIN_WIDGET_SIDE};
pub use hit_test::{hit_test, HitMetrics, HitZone};
pub use hit_test_web::hit_test_web;
pub use id::{IdAllocator, WidgetId};
pub use opacity::Opacity;
pub use registry::WidgetRegistry;
pub use state::{
    DefaultWidgetMode, DesktopWidgetKind, Interaction, LiveSource, RefreshRate, SourceClosedPolicy,
    SourceHealth, WidgetDefaults, WidgetMode, WidgetState, WindowToken,
};
