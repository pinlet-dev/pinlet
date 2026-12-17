use std::collections::BTreeMap;

use super::{visual::Tweens, InputResult, NodeId, UiItem};
use crate::{
    input::{Key, Modifiers, NamedKey},
    Painter, PointF, Theme, UiInput, UiResponse,
};

/// Routes input and samples interaction animations on the caller's monotonic clock.
#[derive(Default)]
pub struct FocusManager {
    focused: Option<NodeId>,
    hovered: Option<NodeId>,
    captured: Option<NodeId>,
    pointer: Option<PointF>,
    pressed_key: Option<Key>,
    tweens: BTreeMap<NodeId, Tweens>,
    now_ms: u64,
}

impl FocusManager {
    pub fn focused(&self) -> Option<NodeId> {
        self.focused
    }

    pub fn hovered(&self) -> Option<NodeId> {
        self.hovered
    }

    /// The host can mirror this state with its native pointer grab.
    pub fn pointer_capture(&self) -> Option<NodeId> {
        self.captured
    }

    pub fn is_animating(&self) -> bool {
        self.tweens
            .values()
            .any(|tween| tween.is_running(self.now_ms))
    }

    pub(crate) fn finish_animations(&mut self) -> bool {
        let redraw = self.is_animating();
        for tween in self.tweens.values_mut() {
            tween.finish();
        }
        self.tweens
            .retain(|_, tween| !tween.is_inactive(self.now_ms));
        redraw
    }

    /// Returns whether the next frame is dirty, including the final frame of a tween.
    pub fn tick(&mut self, now_ms: u64) -> bool {
        if now_ms <= self.now_ms {
            return false;
        }
        let redraw = self.is_animating();
        self.now_ms = now_ms;
        self.tweens.retain(|_, tween| !tween.is_inactive(now_ms));
        redraw
    }

    pub fn handle_input(
        &mut self,
        items: &mut [UiItem<'_>],
        input: UiInput,
        now_ms: u64,
    ) -> UiResponse {
        let mut redraw = self.tick(now_ms);
        if self.captured.is_some_and(|id| !focusable(items, id)) {
            redraw |= send(items, self.captured.take(), UiInput::PointerCancel).redraw();
        }
        if self.focused.is_some_and(|id| !focusable(items, id)) {
            redraw |= self.set_focus(items, None);
        }
        if let Some(point) = input.position() {
            self.pointer = Some(point);
        } else if matches!(input, UiInput::PointerLeave | UiInput::FocusLost) {
            self.pointer = None;
        }

        redraw |= self.update_hover(items);
        redraw |= self.route(items, input);
        redraw |= self.update_hover(items);
        redraw |= self.update_tweens();
        self.response(items, redraw)
    }

    /// Refreshes pointer targeting after a layout or scroll offset change.
    pub(crate) fn refresh_hover(&mut self, items: &mut [UiItem<'_>]) -> UiResponse {
        let redraw = self.update_hover(items) | self.update_tweens();
        self.response(items, redraw)
    }

    fn response(&self, items: &[UiItem<'_>], redraw: bool) -> UiResponse {
        UiResponse {
            redraw,
            cursor: items
                .iter()
                .find(|item| Some(item.id) == self.captured.or(self.hovered))
                .map(|item| item.node.cursor())
                .unwrap_or_default(),
        }
    }

    pub fn paint(&self, items: &[UiItem<'_>], p: &mut dyn Painter, theme: &Theme) {
        for item in items {
            let visual = self
                .tweens
                .get(&item.id)
                .map(|tween| tween.sample(self.now_ms))
                .unwrap_or_default();
            if let Some(clip) = item.clip {
                p.push_clip_rounded(clip, 0.0);
            }
            item.node.paint(p, theme, visual);
            if item.clip.is_some() {
                p.pop_clip();
            }
        }
        if let Some(item) = items.iter().find(|item| Some(item.id) == self.focused) {
            item.node.paint_overlay(p, theme);
        }
    }

    fn route(&mut self, items: &mut [UiItem<'_>], input: UiInput) -> bool {
        match input {
            UiInput::PointerMove(_) => send(items, self.captured.or(self.hovered), input).redraw(),
            UiInput::PointerDown(_) if self.captured.is_none() => {
                let focus_changed = self.set_focus(items, self.hovered);
                let result = send(items, self.hovered, input);
                if result.handled() {
                    self.captured = self.hovered;
                }
                focus_changed | result.redraw()
            }
            UiInput::PointerUp(_) => {
                let captured = self.captured.take();
                let release = captured == self.hovered
                    || items
                        .iter()
                        .any(|item| Some(item.id) == captured && item.node.drag_outside());
                let event = if release {
                    input
                } else {
                    UiInput::PointerCancel
                };
                send(items, captured, event).redraw()
            }
            UiInput::PointerCancel => send(items, self.captured.take(), input).redraw(),
            UiInput::Wheel { position, .. } => self.route_wheel(items, position, input).redraw(),
            UiInput::FocusLost => {
                let canceled = send(items, self.captured.take(), UiInput::PointerCancel).redraw();
                self.set_focus(items, None) | canceled
            }
            UiInput::KeyDown {
                key: Key::Named(NamedKey::Tab),
                modifiers,
                ..
            } if modifiers.difference(Modifiers::SHIFT).is_empty() => {
                self.move_focus(items, modifiers.contains(Modifiers::SHIFT))
            }
            UiInput::KeyDown { key, modifiers, .. } => {
                let result = send(items, self.focused, input);
                if result.handled() && input.activation() {
                    self.pressed_key = Some(key);
                }
                if !result.handled() && modifiers.is_empty() {
                    match key {
                        Key::Named(NamedKey::Up | NamedKey::Left) => {
                            return self.move_focus(items, true);
                        }
                        Key::Named(NamedKey::Down | NamedKey::Right) => {
                            return self.move_focus(items, false);
                        }
                        _ => {}
                    }
                }
                result.redraw()
            }
            UiInput::KeyUp { key, .. } => {
                if self.pressed_key == Some(key) {
                    self.pressed_key = None;
                }
                send(items, self.focused, input).redraw()
            }
            _ => false,
        }
    }

    fn route_wheel(&self, items: &mut [UiItem<'_>], point: PointF, input: UiInput) -> InputResult {
        if let Some(id) = self.overlay_at(items, point) {
            return send(items, Some(id), input);
        }
        for item in items.iter_mut().rev().filter(|item| item.hits(point)) {
            let result = item.node.handle_input(input);
            if result.handled() {
                return result;
            }
        }
        InputResult::Ignored
    }

    fn overlay_at(&self, items: &[UiItem<'_>], point: PointF) -> Option<NodeId> {
        items
            .iter()
            .find(|item| Some(item.id) == self.focused)
            .filter(|item| {
                item.node
                    .overlay_bounds()
                    .is_some_and(|rect| rect.contains(point))
            })
            .map(|item| item.id)
    }

    fn update_hover(&mut self, items: &mut [UiItem<'_>]) -> bool {
        let next = self.pointer.and_then(|point| {
            self.overlay_at(items, point).or_else(|| {
                items
                    .iter()
                    .rev()
                    .find(|item| item.hits(point))
                    .map(|item| item.id)
            })
        });
        if next == self.hovered {
            return false;
        }
        let previous = self.hovered;
        self.hovered = next;
        send(items, previous, UiInput::PointerLeave).redraw()
    }

    fn set_focus(&mut self, items: &mut [UiItem<'_>], next: Option<NodeId>) -> bool {
        if next == self.focused {
            return false;
        }
        if self.captured.is_some() && self.captured == self.focused {
            send(items, self.captured.take(), UiInput::PointerCancel);
        }
        send(items, self.focused, UiInput::FocusLost);
        self.focused = next;
        self.pressed_key = None;
        true
    }

    fn move_focus(&mut self, items: &mut [UiItem<'_>], backwards: bool) -> bool {
        let count = items.len();
        if count == 0 {
            return false;
        }
        let current = items.iter().position(|item| Some(item.id) == self.focused);
        let start = if backwards {
            current.unwrap_or(0) + count - 1
        } else {
            current.map_or(0, |index| index + 1)
        };
        let target = (0..count)
            .map(|offset| {
                (if backwards {
                    start - offset
                } else {
                    start + offset
                }) % count
            })
            .find(|&index| items[index].node.focusable())
            .map(|index| items[index].id);
        self.set_focus(items, target)
    }

    fn update_tweens(&mut self) -> bool {
        let pointer_pressed = self.captured.filter(|id| Some(*id) == self.hovered);
        let key_pressed = self.focused.filter(|_| self.pressed_key.is_some());
        for id in [self.hovered, self.focused, pointer_pressed, key_pressed]
            .into_iter()
            .flatten()
        {
            self.tweens.entry(id).or_default();
        }
        let mut redraw = false;
        for (&id, tween) in &mut self.tweens {
            redraw |= tween.retarget(
                self.now_ms,
                self.hovered == Some(id),
                pointer_pressed == Some(id) || key_pressed == Some(id),
                self.focused == Some(id),
            );
        }
        redraw
    }
}

fn focusable(items: &[UiItem<'_>], id: NodeId) -> bool {
    items
        .iter()
        .any(|item| item.id == id && item.node.focusable())
}

fn send(items: &mut [UiItem<'_>], to: Option<NodeId>, input: UiInput) -> InputResult {
    items
        .iter_mut()
        .find(|item| Some(item.id) == to)
        .map_or(InputResult::Ignored, |item| item.node.handle_input(input))
}
