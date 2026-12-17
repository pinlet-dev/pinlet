use serde::{de, Deserialize, Deserializer, Serialize, Serializer};

bitflags::bitflags! {
    #[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
    pub struct Modifiers: u8 {
        const CTRL = 1;
        const ALT = 2;
        const SHIFT = 4;
        const WIN = 8;
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum NamedKey {
    Space,
    Tab,
    Enter,
    Escape,
    Backspace,
    Insert,
    Delete,
    Home,
    End,
    PageUp,
    PageDown,
    Up,
    Down,
    Left,
    Right,
    PrintScreen,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    /// An uppercase ASCII letter or decimal digit.
    Char(char),
    /// An F-key numbered 1 through 24.
    F(u8),
    Named(NamedKey),
}

/// Serialized in canonical form, such as `Ctrl+Alt+P`.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct HotkeySpec {
    pub modifiers: Modifiers,
    pub key: Key,
}

impl HotkeySpec {
    /// Global character and named hotkeys require Ctrl, Alt or Win. F-keys can stand alone.
    pub fn is_valid_global(&self) -> bool {
        if !Modifiers::all().contains(self.modifiers) {
            return false;
        }
        let qualified = self
            .modifiers
            .intersects(Modifiers::CTRL | Modifiers::ALT | Modifiers::WIN);
        match self.key {
            Key::Char(key) => qualified && (key.is_ascii_uppercase() || key.is_ascii_digit()),
            Key::F(number) => (1..=24).contains(&number),
            Key::Named(_) => qualified,
        }
    }
}

impl Serialize for HotkeySpec {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for HotkeySpec {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer)?
            .parse()
            .map_err(de::Error::custom)
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum HotkeyAction {
    BeginSelection,
    ToggleClickThroughAll,
    ToggleVisibilityAll,
    ToggleWebInteractive,
    BeginWebSelection,
    BeginScreenAnnotate,
}

impl HotkeyAction {
    pub const fn id(self) -> i32 {
        match self {
            Self::BeginSelection => 1,
            Self::ToggleClickThroughAll => 2,
            Self::ToggleVisibilityAll => 3,
            Self::ToggleWebInteractive => 4,
            Self::BeginWebSelection => 5,
            Self::BeginScreenAnnotate => 6,
        }
    }
}
