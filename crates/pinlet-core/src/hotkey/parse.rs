use std::{fmt, str::FromStr};

use thiserror::Error;

use super::{HotkeySpec, Key, Modifiers, NamedKey};

#[derive(Debug, Error, PartialEq, Eq)]
pub enum HotkeyParseError {
    #[error("hotkey contains an empty component")]
    EmptyComponent,
    #[error("duplicate hotkey modifier {0:?}")]
    DuplicateModifier(String),
    #[error("unknown hotkey key {0:?}")]
    UnknownKey(String),
    #[error("hotkey has more than one key")]
    MultipleKeys,
    #[error("hotkey is missing a key")]
    MissingKey,
    #[error("a global hotkey requires Ctrl, Alt, Win or an F-key")]
    InvalidGlobal,
}

const MODIFIERS: [(Modifiers, &str); 4] = [
    (Modifiers::CTRL, "Ctrl"),
    (Modifiers::ALT, "Alt"),
    (Modifiers::SHIFT, "Shift"),
    (Modifiers::WIN, "Win"),
];

impl FromStr for HotkeySpec {
    type Err = HotkeyParseError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let mut modifiers = Modifiers::empty();
        let mut key = None;
        for token in value.split('+').map(str::trim) {
            if token.is_empty() {
                return Err(HotkeyParseError::EmptyComponent);
            }
            if let Some(modifier) = parse_modifier(token) {
                if modifiers.contains(modifier) {
                    return Err(HotkeyParseError::DuplicateModifier(token.to_owned()));
                }
                modifiers.insert(modifier);
            } else {
                let parsed = parse_key(token)
                    .ok_or_else(|| HotkeyParseError::UnknownKey(token.to_owned()))?;
                if key.replace(parsed).is_some() {
                    return Err(HotkeyParseError::MultipleKeys);
                }
            }
        }

        let spec = Self {
            modifiers,
            key: key.ok_or(HotkeyParseError::MissingKey)?,
        };
        if spec.is_valid_global() {
            Ok(spec)
        } else {
            Err(HotkeyParseError::InvalidGlobal)
        }
    }
}

impl fmt::Display for HotkeySpec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (modifier, name) in MODIFIERS {
            if self.modifiers.contains(modifier) {
                write!(f, "{name}+")?;
            }
        }
        match self.key {
            Key::Char(key) => write!(f, "{key}"),
            Key::F(number) => write!(f, "F{number}"),
            // NamedKey uses the canonical spelling for each unit variant.
            Key::Named(key) => write!(f, "{key:?}"),
        }
    }
}

fn parse_modifier(token: &str) -> Option<Modifiers> {
    if token.eq_ignore_ascii_case("Meta") {
        return Some(Modifiers::WIN);
    }
    MODIFIERS
        .into_iter()
        .find_map(|(modifier, name)| token.eq_ignore_ascii_case(name).then_some(modifier))
}

fn parse_key(token: &str) -> Option<Key> {
    let upper = token.to_ascii_uppercase();
    if let [key] = upper.as_bytes() {
        return key
            .is_ascii_alphanumeric()
            .then_some(Key::Char(char::from(*key)));
    }
    if let Some(number) = upper.strip_prefix('F') {
        return number
            .parse::<u8>()
            .ok()
            .filter(|number| (1..=24).contains(number))
            .map(Key::F);
    }
    let named = match upper.as_str() {
        "SPACE" => NamedKey::Space,
        "TAB" => NamedKey::Tab,
        "ENTER" => NamedKey::Enter,
        "ESCAPE" | "ESC" => NamedKey::Escape,
        "BACKSPACE" => NamedKey::Backspace,
        "INSERT" => NamedKey::Insert,
        "DELETE" => NamedKey::Delete,
        "HOME" => NamedKey::Home,
        "END" => NamedKey::End,
        "PAGEUP" => NamedKey::PageUp,
        "PAGEDOWN" => NamedKey::PageDown,
        "UP" => NamedKey::Up,
        "DOWN" => NamedKey::Down,
        "LEFT" => NamedKey::Left,
        "RIGHT" => NamedKey::Right,
        "PRINTSCREEN" => NamedKey::PrintScreen,
        _ => return None,
    };
    Some(Key::Named(named))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_string_and_serde_round_trip() {
        for (input, canonical) in [
            ("Ctrl+Alt+P", "Ctrl+Alt+P"),
            ("alt+ctrl+f12", "Ctrl+Alt+F12"),
            (" p + Meta + SHIFT + cTrL ", "Ctrl+Shift+Win+P"),
            ("esc+Win", "Win+Escape"),
            ("ctrl+pagedown", "Ctrl+PageDown"),
            ("alt+9", "Alt+9"),
        ] {
            let spec = input.parse::<HotkeySpec>().unwrap();
            assert_eq!(spec.to_string(), canonical);
            assert_eq!(spec.to_string().parse::<HotkeySpec>().unwrap(), spec);
            assert_eq!(
                serde_json::to_string(&spec).unwrap(),
                format!("\"{canonical}\"")
            );
            assert_eq!(
                serde_json::from_str::<HotkeySpec>(&format!("\"{input}\"")).unwrap(),
                spec
            );
        }
    }

    #[test]
    fn allows_bare_and_shift_only_f_keys_but_rejects_unqualified_keys() {
        for accepted in ["F1", "f24", "Shift+F12", "Win+Space"] {
            assert!(accepted.parse::<HotkeySpec>().unwrap().is_valid_global());
        }
        for rejected in ["P", "3", "Shift+P", "Shift+Tab", "Home"] {
            assert_eq!(
                rejected.parse::<HotkeySpec>(),
                Err(HotkeyParseError::InvalidGlobal)
            );
        }
    }

    #[test]
    fn rejects_ambiguous_and_malformed_combinations() {
        for rejected in [
            "",
            "Ctrl",
            "Ctrl++P",
            "Ctrl+P+",
            "+Ctrl+P",
            "Ctrl+p+p",
            "Ctrl+Ctrl+P",
            "Meta+Win+P",
            "Ctrl+F0",
            "Ctrl+F25",
            "Ctrl+F1000",
            "Alt+你",
            "Ctrl+Unknown",
        ] {
            assert!(rejected.parse::<HotkeySpec>().is_err(), "{rejected}");
        }
        let unknown_flags = HotkeySpec {
            modifiers: Modifiers::from_bits_retain(0x80) | Modifiers::CTRL,
            key: Key::Char('P'),
        };
        assert!(!unknown_flags.is_valid_global());
        assert!(!HotkeySpec {
            modifiers: Modifiers::CTRL,
            key: Key::Char('p')
        }
        .is_valid_global());
    }
}
