mod choices;
mod hotkey;
mod layout;
mod routing;
mod slider;

use super::{FocusManager, UiItem};
use crate::{
    input::{Key, Modifiers, NamedKey},
    PointF, UiInput,
};

fn key(key: NamedKey) -> UiInput {
    chord(Key::Named(key), Modifiers::empty())
}

fn chord(key: Key, modifiers: Modifiers) -> UiInput {
    UiInput::KeyDown {
        key,
        modifiers,
        repeat: false,
    }
}

fn click(router: &mut FocusManager, items: &mut [UiItem<'_>], point: PointF, time: u64) {
    router.handle_input(items, UiInput::PointerDown(point), time);
    router.handle_input(items, UiInput::PointerUp(point), time + 1);
}

fn near(actual: f32, expected: f32) {
    assert!(
        (actual - expected).abs() < 0.000_1,
        "{actual} != {expected}"
    );
}
