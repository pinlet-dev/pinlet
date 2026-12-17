use std::sync::Arc;

use pinlet_core::hotkey::{HotkeyAction, HotkeySpec, Key, Modifiers, NamedKey};
use pinlet_platform::{AppEvent, EventSink, GlobalHotkeyManager, HotkeyError};
use windows::Win32::{
    Foundation::{ERROR_HOTKEY_ALREADY_REGISTERED, ERROR_HOTKEY_NOT_REGISTERED, HWND},
    UI::Input::KeyboardAndMouse::{
        RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT,
        MOD_SHIFT, MOD_WIN, VK_BACK, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_F1, VK_HOME,
        VK_INSERT, VK_LEFT, VK_NEXT, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_SNAPSHOT, VK_SPACE, VK_TAB,
        VK_UP,
    },
};

const ACTIONS: [(i32, HotkeyAction); 6] = [
    (
        HotkeyAction::BeginSelection.id(),
        HotkeyAction::BeginSelection,
    ),
    (
        HotkeyAction::ToggleClickThroughAll.id(),
        HotkeyAction::ToggleClickThroughAll,
    ),
    (
        HotkeyAction::ToggleVisibilityAll.id(),
        HotkeyAction::ToggleVisibilityAll,
    ),
    (
        HotkeyAction::ToggleWebInteractive.id(),
        HotkeyAction::ToggleWebInteractive,
    ),
    (
        HotkeyAction::BeginWebSelection.id(),
        HotkeyAction::BeginWebSelection,
    ),
    (
        HotkeyAction::BeginScreenAnnotate.id(),
        HotkeyAction::BeginScreenAnnotate,
    ),
];
const ESCAPE_ID: i32 = 100;
const PROBE_ID: i32 = 101;

/// Owns the hotkey IDs assigned to the hidden window. Drop on the UI thread before the window.
pub(crate) struct WindowsHotkeys {
    window: HWND,
    sink: Arc<dyn EventSink>,
    bindings: [Option<(Binding, HotkeySpec)>; ACTIONS.len()],
    escape: bool,
    probe_pending: bool,
}

impl WindowsHotkeys {
    pub(crate) fn new(window: HWND, sink: Arc<dyn EventSink>) -> Self {
        Self {
            window,
            sink,
            bindings: [None; ACTIONS.len()],
            escape: false,
            probe_pending: false,
        }
    }

    /// Returns true for the temporary Escape so the shell can close the selection first.
    pub(crate) fn dispatch(&self, id: i32) -> bool {
        if id == ESCAPE_ID {
            return self.escape;
        }
        if let Some((index, &(_, action))) = ACTIONS
            .iter()
            .enumerate()
            .find(|&(_, &(native_id, _))| native_id == id)
        {
            if self.bindings[index].is_some() {
                self.sink.send(AppEvent::Hotkey(action));
            }
        }
        false
    }

    pub(crate) fn widget_shortcuts(&self) -> WidgetShortcuts {
        let spec = |action| self.bindings[action_index(action)].map(|(_, spec)| spec);
        WidgetShortcuts {
            visibility: spec(HotkeyAction::ToggleVisibilityAll),
            click_through: spec(HotkeyAction::ToggleClickThroughAll),
        }
    }

    pub(crate) fn registered_spec(&self, id: i32) -> Option<HotkeySpec> {
        let index = ACTIONS.iter().position(|&(native, _)| native == id)?;
        self.bindings[index].map(|(_, spec)| spec)
    }

    fn register_native(&self, id: i32, binding: Binding) -> Result<(), HotkeyError> {
        // SAFETY: The manager uses its own window on its creating thread. Win32 copies these values.
        unsafe { RegisterHotKey(Some(self.window), id, binding.modifiers, binding.key) }.map_err(
            |error| {
                if error.code() == ERROR_HOTKEY_ALREADY_REGISTERED.to_hresult() {
                    HotkeyError::Conflict
                } else {
                    HotkeyError::Platform(format!("RegisterHotKey({id}): {error}"))
                }
            },
        )
    }

    fn unregister_native(&self, id: i32) -> Result<(), HotkeyError> {
        // SAFETY: This is an ID owned by this manager on the window's creating thread.
        match unsafe { UnregisterHotKey(Some(self.window), id) } {
            Ok(()) => Ok(()),
            Err(error) if error.code() == ERROR_HOTKEY_NOT_REGISTERED.to_hresult() => Ok(()),
            Err(error) => Err(HotkeyError::Platform(format!(
                "UnregisterHotKey({id}): {error}"
            ))),
        }
    }

    fn release_probe(&mut self) -> Result<(), HotkeyError> {
        if self.probe_pending {
            self.unregister_native(PROBE_ID)?;
            self.probe_pending = false;
        }
        Ok(())
    }
}

impl GlobalHotkeyManager for WindowsHotkeys {
    fn register(&mut self, action: HotkeyAction, spec: HotkeySpec) -> Result<(), HotkeyError> {
        let binding = Binding::from_spec(spec)?;
        let index = action_index(action);
        let id = ACTIONS[index].0;
        let previous = self.bindings[index];
        if previous == Some((binding, spec)) {
            return Ok(());
        }

        // Modern Win32 keeps multiple registrations for the same ID unless the old one is freed.
        if previous.is_some() {
            self.unregister_native(id)?;
            self.bindings[index] = None;
        }
        if let Err(error) = self.register_native(id, binding) {
            if let Some(previous) = previous {
                match self.register_native(id, previous.0) {
                    Ok(()) => self.bindings[index] = Some(previous),
                    Err(restore_error) => {
                        eprintln!("Pinlet could not restore {action:?}: {restore_error}")
                    }
                }
            }
            return Err(error);
        }
        self.bindings[index] = Some((binding, spec));
        Ok(())
    }

    fn unregister(&mut self, action: HotkeyAction) {
        let index = action_index(action);
        if self.bindings[index].is_some() {
            match self.unregister_native(ACTIONS[index].0) {
                Ok(()) => self.bindings[index] = None,
                Err(error) => eprintln!("Pinlet could not unregister {action:?}: {error}"),
            }
        }
    }

    fn unregister_all(&mut self) {
        for (_, action) in ACTIONS {
            self.unregister(action);
        }
        self.unregister_temporary_escape();
        if let Err(error) = self.release_probe() {
            eprintln!("Pinlet could not release its hotkey probe: {error}");
        }
    }

    fn probe(&mut self, spec: HotkeySpec) -> Result<(), HotkeyError> {
        let binding = Binding::from_spec(spec)?;
        self.release_probe()?;
        // The settings model rejects another row's binding. An existing registration
        // owned by Pinlet is already proof that this chord is available to the app.
        if self
            .bindings
            .iter()
            .flatten()
            .any(|&(_, registered)| registered == spec)
        {
            return Ok(());
        }
        self.register_native(PROBE_ID, binding)?;
        self.probe_pending = true;
        self.release_probe()
    }

    fn register_temporary_escape(&mut self) -> Result<(), HotkeyError> {
        if !self.escape {
            self.register_native(
                ESCAPE_ID,
                Binding {
                    modifiers: MOD_NOREPEAT,
                    key: u32::from(VK_ESCAPE.0),
                },
            )?;
            self.escape = true;
        }
        Ok(())
    }

    fn unregister_temporary_escape(&mut self) {
        if self.escape {
            match self.unregister_native(ESCAPE_ID) {
                Ok(()) => self.escape = false,
                Err(error) => {
                    eprintln!("Pinlet could not release its temporary Escape hotkey: {error}")
                }
            }
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct WidgetShortcuts {
    #[allow(dead_code)]
    pub(crate) visibility: Option<HotkeySpec>,
    pub(crate) click_through: Option<HotkeySpec>,
}

impl Drop for WindowsHotkeys {
    fn drop(&mut self) {
        self.unregister_all();
    }
}

fn action_index(action: HotkeyAction) -> usize {
    match action {
        HotkeyAction::BeginSelection => 0,
        HotkeyAction::ToggleClickThroughAll => 1,
        HotkeyAction::ToggleVisibilityAll => 2,
        HotkeyAction::ToggleWebInteractive => 3,
        HotkeyAction::BeginWebSelection => 4,
        HotkeyAction::BeginScreenAnnotate => 5,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Binding {
    modifiers: HOT_KEY_MODIFIERS,
    key: u32,
}

impl Binding {
    fn from_spec(spec: HotkeySpec) -> Result<Self, HotkeyError> {
        if !spec.is_valid_global() {
            return Err(HotkeyError::Invalid(spec.to_string()));
        }

        let mut modifiers = MOD_NOREPEAT;
        for (modifier, native) in [
            (Modifiers::CTRL, MOD_CONTROL),
            (Modifiers::ALT, MOD_ALT),
            (Modifiers::SHIFT, MOD_SHIFT),
            (Modifiers::WIN, MOD_WIN),
        ] {
            if spec.modifiers.contains(modifier) {
                modifiers |= native;
            }
        }

        let key = match spec.key {
            Key::Char(key) => u32::from(key),
            Key::F(number) => u32::from(VK_F1.0) + u32::from(number) - 1,
            Key::Named(key) => u32::from(
                match key {
                    NamedKey::Space => VK_SPACE,
                    NamedKey::Tab => VK_TAB,
                    NamedKey::Enter => VK_RETURN,
                    NamedKey::Escape => VK_ESCAPE,
                    NamedKey::Backspace => VK_BACK,
                    NamedKey::Insert => VK_INSERT,
                    NamedKey::Delete => VK_DELETE,
                    NamedKey::Home => VK_HOME,
                    NamedKey::End => VK_END,
                    NamedKey::PageUp => VK_PRIOR,
                    NamedKey::PageDown => VK_NEXT,
                    NamedKey::Up => VK_UP,
                    NamedKey::Down => VK_DOWN,
                    NamedKey::Left => VK_LEFT,
                    NamedKey::Right => VK_RIGHT,
                    NamedKey::PrintScreen => VK_SNAPSHOT,
                }
                .0,
            ),
        };

        Ok(Self { modifiers, key })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn binding(text: &str) -> Binding {
        Binding::from_spec(text.parse().unwrap()).unwrap()
    }

    #[test]
    fn maps_default_and_mixed_modifiers_using_win32_flags() {
        assert_eq!(
            binding("Ctrl+Alt+P"),
            Binding {
                modifiers: MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
                key: 0x50
            },
        );
        assert_eq!(binding("Ctrl+0").modifiers, MOD_CONTROL | MOD_NOREPEAT);
        assert_eq!(binding("Alt+9").modifiers, MOD_ALT | MOD_NOREPEAT);
        assert_eq!(
            binding("Win+Shift+Z").modifiers,
            MOD_WIN | MOD_SHIFT | MOD_NOREPEAT
        );
    }

    #[test]
    fn maps_digits_function_keys_and_named_keys() {
        assert_eq!(binding("Ctrl+0").key, 0x30);
        assert_eq!(binding("Alt+9").key, 0x39);
        assert_eq!(binding("F1").key, 0x70);
        assert_eq!(binding("F24").key, 0x87);

        for (key, expected) in [
            (NamedKey::Space, 0x20),
            (NamedKey::Tab, 0x09),
            (NamedKey::Enter, 0x0d),
            (NamedKey::Escape, 0x1b),
            (NamedKey::Backspace, 0x08),
            (NamedKey::Insert, 0x2d),
            (NamedKey::Delete, 0x2e),
            (NamedKey::Home, 0x24),
            (NamedKey::End, 0x23),
            (NamedKey::PageUp, 0x21),
            (NamedKey::PageDown, 0x22),
            (NamedKey::Up, 0x26),
            (NamedKey::Down, 0x28),
            (NamedKey::Left, 0x25),
            (NamedKey::Right, 0x27),
            (NamedKey::PrintScreen, 0x2c),
        ] {
            let spec = HotkeySpec {
                modifiers: Modifiers::CTRL,
                key: Key::Named(key),
            };
            assert_eq!(Binding::from_spec(spec).unwrap().key, expected);
        }
    }

    #[test]
    fn rejects_invalid_specs_before_native_registration() {
        for spec in [
            HotkeySpec {
                modifiers: Modifiers::SHIFT,
                key: Key::Char('A'),
            },
            HotkeySpec {
                modifiers: Modifiers::CTRL,
                key: Key::Char('中'),
            },
            HotkeySpec {
                modifiers: Modifiers::CTRL,
                key: Key::Char('a'),
            },
            HotkeySpec {
                modifiers: Modifiers::empty(),
                key: Key::F(0),
            },
            HotkeySpec {
                modifiers: Modifiers::empty(),
                key: Key::F(25),
            },
        ] {
            assert!(matches!(
                Binding::from_spec(spec),
                Err(HotkeyError::Invalid(_))
            ));
        }
    }

    #[test]
    fn registration_and_dispatch_use_the_same_fixed_ids() {
        for (id, action) in [
            (1, HotkeyAction::BeginSelection),
            (2, HotkeyAction::ToggleClickThroughAll),
            (3, HotkeyAction::ToggleVisibilityAll),
            (4, HotkeyAction::ToggleWebInteractive),
            (5, HotkeyAction::BeginWebSelection),
            (6, HotkeyAction::BeginScreenAnnotate),
        ] {
            assert_eq!(ACTIONS[action_index(action)], (id, action));
        }
        assert_eq!(ESCAPE_ID, 100);
    }
}
