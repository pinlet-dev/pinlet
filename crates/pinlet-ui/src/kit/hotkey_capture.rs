use std::borrow::Cow;

use pinlet_core::{
    controller::HotkeyError,
    hotkey::HotkeySpec,
    i18n::{format_text, I18nStrings, ResolvedLanguage},
};

use super::{
    visual::{body_style, control_width, paint_frame, LINE_HEIGHT},
    InputResult, UiNode, VisualState,
};
use crate::{
    input::{Key, NamedKey},
    theme::spacing,
    Painter, RectF, TextAlign, Theme, UiCursor, UiInput,
};

/// A probe request scoped to the control that issued it.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct HotkeyProbe {
    pub spec: HotkeySpec,
    sequence: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HotkeyStatus {
    Idle,
    Recording,
    Invalid,
    Checking(HotkeyProbe),
    Available,
    Conflict(HotkeySpec),
    ProbeFailed {
        spec: HotkeySpec,
        error: HotkeyError,
    },
}

pub struct HotkeyCapture {
    strings: &'static I18nStrings,
    bounds: RectF,
    value: HotkeySpec,
    default: HotkeySpec,
    status: HotkeyStatus,
    probe: Option<HotkeyProbe>,
    next_probe: u64,
    changed: Option<HotkeySpec>,
}

impl HotkeyCapture {
    pub fn new(value: HotkeySpec, default: HotkeySpec) -> Self {
        Self {
            strings: ResolvedLanguage::EnUs.strings(),
            bounds: RectF::default(),
            value,
            default,
            status: HotkeyStatus::Idle,
            probe: None,
            next_probe: 0,
            changed: None,
        }
    }

    pub(crate) fn set_strings(&mut self, strings: &'static I18nStrings) {
        self.strings = strings;
    }

    pub fn value(&self) -> HotkeySpec {
        self.value
    }

    pub fn status(&self) -> &HotkeyStatus {
        &self.status
    }

    /// The host checks app-local and system registrations and returns the result.
    pub fn take_probe(&mut self) -> Option<HotkeyProbe> {
        self.probe.take()
    }

    /// Returns whether the result matched the pending request and changed the UI.
    pub fn set_probe_result(
        &mut self,
        probe: HotkeyProbe,
        result: Result<(), HotkeyError>,
    ) -> bool {
        if self.status != HotkeyStatus::Checking(probe) {
            return false;
        }
        self.probe = None;
        let spec = probe.spec;
        self.status = match result {
            Ok(()) => {
                if self.value != spec {
                    self.value = spec;
                    self.changed = Some(spec);
                }
                HotkeyStatus::Available
            }
            Err(HotkeyError::Conflict) => HotkeyStatus::Conflict(spec),
            Err(error) => HotkeyStatus::ProbeFailed { spec, error },
        };
        true
    }

    pub fn take_change(&mut self) -> Option<HotkeySpec> {
        self.changed.take()
    }

    fn recording(&self) -> bool {
        matches!(self.status, HotkeyStatus::Recording | HotkeyStatus::Invalid)
    }

    fn request_probe(&mut self, spec: HotkeySpec) -> InputResult {
        if spec.is_valid_global() {
            let probe = HotkeyProbe {
                spec,
                sequence: self.next_probe,
            };
            self.next_probe = self.next_probe.wrapping_add(1);
            self.probe = Some(probe);
            self.status = HotkeyStatus::Checking(probe);
        } else {
            self.status = HotkeyStatus::Invalid;
        }
        InputResult::Redraw
    }

    fn cancel(&mut self) -> InputResult {
        self.probe = None;
        self.status = HotkeyStatus::Idle;
        InputResult::Redraw
    }
}

impl UiNode for HotkeyCapture {
    fn measure(&self, p: &mut dyn Painter, max_width: f32) -> (f32, f32) {
        let probe_label = control_width(p, &self.value.to_string(), max_width);
        (
            224.0_f32.max(probe_label).min(max_width),
            2.0 * (LINE_HEIGHT + spacing::SM),
        )
    }

    fn layout(&mut self, bounds: RectF) {
        self.bounds = bounds;
    }

    fn bounds(&self) -> RectF {
        self.bounds
    }

    fn paint(&self, p: &mut dyn Painter, theme: &Theme, visual: VisualState) {
        paint_frame(p, self.bounds, theme, visual);
        let padding_y = ((self.bounds.h - 2.0 * LINE_HEIGHT) / 2.0).clamp(0.0, spacing::SM);
        let horizontal = self.bounds.inset(spacing::SM);
        let content = RectF::new(
            horizontal.x,
            self.bounds.y + padding_y,
            horizontal.w,
            self.bounds.h - 2.0 * padding_y,
        );
        let line_height = LINE_HEIGHT.min(content.h / 2.0);
        let binding = if self.recording() {
            Cow::Borrowed(self.strings.press_keys)
        } else {
            Cow::Owned(self.value.to_string())
        };
        p.draw_text(
            &binding,
            RectF::new(content.x, content.y, content.w, line_height),
            &body_style(theme.text, TextAlign::Left),
        );
        let (hint, color) = match &self.status {
            HotkeyStatus::Idle | HotkeyStatus::Recording => return,
            HotkeyStatus::Invalid => (Cow::Borrowed(self.strings.invalid_hotkey), theme.danger),
            HotkeyStatus::Checking(probe) => (
                Cow::Owned(format_text(self.strings.checking_hotkey, probe.spec)),
                theme.secondary_text,
            ),
            HotkeyStatus::Available => {
                (Cow::Borrowed(self.strings.hotkey_available), theme.success)
            }
            HotkeyStatus::Conflict(spec) => (
                Cow::Owned(format_text(self.strings.hotkey_in_use, spec)),
                theme.danger,
            ),
            HotkeyStatus::ProbeFailed { spec, .. } => (
                Cow::Owned(format_text(self.strings.hotkey_check_failed, spec)),
                theme.danger,
            ),
        };
        p.draw_text(
            &hint,
            RectF::new(content.x, content.y + line_height, content.w, line_height),
            &body_style(color, TextAlign::Left),
        );
    }

    fn focusable(&self) -> bool {
        true
    }

    fn cursor(&self) -> UiCursor {
        UiCursor::Hand
    }

    fn handle_input(&mut self, input: UiInput) -> InputResult {
        let checking = matches!(self.status, HotkeyStatus::Checking(_));
        match input {
            UiInput::FocusLost if self.recording() => return self.cancel(),
            UiInput::PointerDown(_) => return InputResult::Handled,
            UiInput::KeyDown {
                key,
                modifiers,
                repeat,
            } => {
                let plain = modifiers.is_empty();
                if repeat
                    && (self.recording()
                        || checking
                        || (plain && key == Key::Named(NamedKey::Backspace)))
                {
                    return InputResult::Handled;
                }
                if plain && key == Key::Named(NamedKey::Escape) && (self.recording() || checking) {
                    return self.cancel();
                }
                if plain && key == Key::Named(NamedKey::Backspace) && !checking {
                    return self.request_probe(self.default);
                }
                if self.recording() {
                    let key = match key {
                        Key::Char(ch) => Key::Char(ch.to_ascii_uppercase()),
                        other => other,
                    };
                    return self.request_probe(HotkeySpec { modifiers, key });
                }
            }
            _ => {}
        }

        if matches!(input, UiInput::PointerUp(_)) || input.activation() {
            if checking || self.recording() {
                return InputResult::Handled;
            }
            self.status = HotkeyStatus::Recording;
            return InputResult::Redraw;
        }
        InputResult::Ignored
    }
}
