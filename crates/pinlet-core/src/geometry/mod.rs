//! Physical-pixel geometry in the virtual desktop coordinate space.

pub mod monitor;
pub mod point_size;
pub mod rect;

pub use monitor::{MonitorId, MonitorInfo, VirtualDesktop};
pub use point_size::{PhysPoint, PhysSize};
pub use rect::ScreenRect;

pub(crate) use rect::saturating_position;
