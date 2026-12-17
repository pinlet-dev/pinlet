//! Small, retained controls in client-local DIPs.

mod button;
mod dropdown;
mod focus;
mod hotkey_capture;
mod label;
pub mod layout;
mod list;
mod scroll;
mod slider;
mod toggle;
pub(crate) mod visual;

pub use button::Button;
pub use dropdown::Dropdown;
pub use focus::FocusManager;
pub use hotkey_capture::{HotkeyCapture, HotkeyProbe, HotkeyStatus};
pub use label::Label;
pub use layout::{Axis, StackLayout};
pub use list::List;
pub use scroll::Scroll;
pub use slider::Slider;
pub use toggle::Toggle;
pub use visual::VisualState;

use crate::{Painter, PointF, RectF, Theme, UiCursor, UiInput};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum InputResult {
    Ignored,
    Handled,
    Redraw,
}

impl InputResult {
    fn handled(self) -> bool {
        self != Self::Ignored
    }

    fn redraw(self) -> bool {
        self == Self::Redraw
    }
}

pub trait UiNode {
    /// Preferred width and height in DIPs given a finite, nonnegative width limit.
    fn measure(&self, p: &mut dyn Painter, max_width: f32) -> (f32, f32);
    fn layout(&mut self, bounds: RectF);
    fn bounds(&self) -> RectF;
    fn paint(&self, p: &mut dyn Painter, theme: &Theme, visual: VisualState);

    /// Interactive nodes participate in pointer hit testing and keyboard focus order.
    fn focusable(&self) -> bool {
        false
    }

    fn cursor(&self) -> UiCursor {
        UiCursor::Arrow
    }

    /// Dragging controls can use a final button-up position beyond their bounds.
    fn drag_outside(&self) -> bool {
        false
    }

    /// Pointer releases and focus-loss notifications are paired by the focus manager.
    fn handle_input(&mut self, _input: UiInput) -> InputResult {
        InputResult::Ignored
    }

    /// A focused node can paint a popup above the other nodes.
    fn overlay_bounds(&self) -> Option<RectF> {
        None
    }

    fn paint_overlay(&self, _p: &mut dyn Painter, _theme: &Theme) {}
}

/// Unique within a surface and stable across relayouts and changes to paint order.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NodeId(pub u64);

/// A borrowed node. Entries are arranged from back to front and in Tab order.
pub struct UiItem<'a> {
    pub id: NodeId,
    pub node: &'a mut dyn UiNode,
    clip: Option<RectF>,
}

impl<'a> UiItem<'a> {
    pub fn new(id: NodeId, node: &'a mut dyn UiNode) -> Self {
        Self {
            id,
            node,
            clip: None,
        }
    }

    /// Limits both painting and pointer hit testing to the given viewport.
    pub fn clipped_to(mut self, viewport: RectF) -> Self {
        self.clip = Some(viewport);
        self
    }

    fn hits(&self, point: PointF) -> bool {
        self.node.focusable()
            && self.node.bounds().contains(point)
            && self.clip.is_none_or(|clip| clip.contains(point))
    }
}

#[cfg(test)]
mod tests;
