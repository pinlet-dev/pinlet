//! Global hotkey types and their text representation.

mod parse;
pub mod spec;

pub use parse::HotkeyParseError;
pub use spec::{HotkeyAction, HotkeySpec, Key, Modifiers, NamedKey};
