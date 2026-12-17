pub use pinlet_core::hotkey::{Key, Modifiers, NamedKey};

use crate::PointF;

/// Input from a single UI surface. Pointer positions are client-local DIPs.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum UiInput {
    PointerMove(PointF),
    /// Primary button down.
    PointerDown(PointF),
    /// Primary button up, including during a drag outside the client area.
    PointerUp(PointF),
    PointerLeave,
    /// The host lost the pointer grab before button up.
    PointerCancel,
    /// Positive notches scroll up. Fractional notches preserve smooth wheel input.
    Wheel {
        position: PointF,
        notches: f32,
    },
    KeyDown {
        key: Key,
        modifiers: Modifiers,
        repeat: bool,
    },
    KeyUp {
        key: Key,
        modifiers: Modifiers,
    },
    FocusLost,
}

impl UiInput {
    pub(crate) fn position(self) -> Option<PointF> {
        match self {
            Self::PointerMove(position)
            | Self::PointerDown(position)
            | Self::PointerUp(position)
            | Self::Wheel { position, .. } => Some(position),
            _ => None,
        }
    }

    pub(crate) fn activation(self) -> bool {
        matches!(
            self,
            Self::KeyDown {
                key: Key::Named(NamedKey::Enter | NamedKey::Space),
                modifiers,
                repeat: false,
            } if modifiers.is_empty()
        )
    }
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum UiCursor {
    #[default]
    Arrow,
    Hand,
    ResizeHorizontal,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct UiResponse {
    pub redraw: bool,
    pub cursor: UiCursor,
}
