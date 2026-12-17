use std::time::Instant;

use pinlet_core::{
    controller::WebEvent,
    geometry::{PhysPoint, ScreenRect},
    web::input_mode::{EnterVia, ExitReason, InputEffect, ModeRequest, WebInputMode},
    widget::WidgetId,
};
use windows::Win32::{Foundation::POINT, UI::WindowsAndMessaging::GetCursorPos};

use super::EngineCore;

/// Pure geometry/priority candidate used to resolve `Ctrl+Alt+I` without `WindowFromPoint`
/// (which can mis-hit internal WebView2 child windows such as `Chrome_WidgetWin_0`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct WebHitCandidate {
    pub id: WidgetId,
    pub frame: ScreenRect,
    pub visible: bool,
    pub interactive: bool,
    pub last_activated_seq: u64,
    pub last_hover_ms: u64,
}

/// Resolves which `WebWidget` should toggle Interactive mode on `Ctrl+Alt+I`:
/// 1. Any visible `WebWidget` whose physical host screen rect contains `cursor`
///    (preferring interactive, then most recently activated, then most recently hovered).
/// 2. If the cursor is not over any `WebWidget`, falls back to the currently interactive
///    widget, or otherwise the most recently activated / hovered visible `WebWidget`.
pub(crate) fn pick_interactive_target(
    cursor: Option<PhysPoint>,
    candidates: &[WebHitCandidate],
) -> Option<WidgetId> {
    if let Some(point) = cursor {
        let hovered = candidates
            .iter()
            .filter(|c| c.visible && c.frame.contains_point(point))
            .max_by_key(|c| (c.interactive, c.last_activated_seq, c.last_hover_ms, c.id.0));
        if let Some(hit) = hovered {
            return Some(hit.id);
        }
    }
    candidates
        .iter()
        .filter(|c| c.visible)
        .max_by_key(|c| (c.interactive, c.last_activated_seq, c.last_hover_ms, c.id.0))
        .map(|c| c.id)
}

impl EngineCore {
    pub(super) fn next_activation_seq(&mut self) -> u64 {
        self.activation_seq = self.activation_seq.saturating_add(1);
        self.activation_seq
    }

    pub fn set_input_mode(&mut self, id: WidgetId, mode: WebInputMode, effects: &[InputEffect]) {
        if mode == WebInputMode::Interactive {
            let seq = self.next_activation_seq();
            if let Some(host) = self.hosts.get(&id) {
                host.window.view.borrow_mut().last_activated_seq = seq;
            }
        }
        if let Some(host) = self.hosts.get_mut(&id) {
            if let Err(error) = host.apply_mode(mode, effects) {
                host.log(Err(error));
                if mode != WebInputMode::Interactive {
                    return;
                }
            } else {
                return;
            }
        }
        if mode == WebInputMode::Interactive {
            self.send(WebEvent::Mode {
                id,
                req: ModeRequest::ForegroundDenied,
            });
        }
    }

    pub fn toggle_interactive_at_cursor(&self) {
        let mut point = POINT::default();
        // SAFETY: `point` is writable for this read-only Win32 cursor query on the UI thread.
        let cursor = unsafe { GetCursorPos(&mut point) }
            .ok()
            .map(|()| PhysPoint {
                x: point.x,
                y: point.y,
            });
        let now = Instant::now();
        let candidates: Vec<WebHitCandidate> = self
            .hosts
            .iter()
            .map(|(&id, host)| {
                let view = host.window.view.borrow();
                let visible = view.state.visible;
                let last_activated_seq = view.last_activated_seq;
                let last_hover_ms = view.last_hover_at.map_or(0, |at| {
                    u64::MAX.saturating_sub(now.saturating_duration_since(at).as_millis() as u64)
                });
                drop(view);
                WebHitCandidate {
                    id,
                    frame: host.window.frame(),
                    visible,
                    interactive: host.mode() == WebInputMode::Interactive,
                    last_activated_seq,
                    last_hover_ms,
                }
            })
            .collect();
        if let Some(id) = pick_interactive_target(cursor, &candidates) {
            if let Some(host) = self.hosts.get(&id) {
                let req = if host.mode() == WebInputMode::Interactive {
                    ModeRequest::Exit(ExitReason::HotkeyToggle)
                } else {
                    ModeRequest::Enter(EnterVia::Hotkey)
                };
                self.send(WebEvent::Mode { id, req });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate(
        id: u64,
        frame: ScreenRect,
        visible: bool,
        interactive: bool,
        last_activated_seq: u64,
    ) -> WebHitCandidate {
        WebHitCandidate {
            id: WidgetId(id),
            frame,
            visible,
            interactive,
            last_activated_seq,
            last_hover_ms: 0,
        }
    }

    #[test]
    fn cursor_hits_web_widget_by_screen_rect_regardless_of_child_hwnd() {
        let a = candidate(1, ScreenRect::new(100, 100, 300, 200), true, false, 10);
        let b = candidate(2, ScreenRect::new(500, 100, 300, 200), true, false, 20);
        // Cursor inside widget 1 hits widget 1 even though widget 2 was activated more recently.
        assert_eq!(
            pick_interactive_target(Some(PhysPoint { x: 250, y: 180 }), &[a, b]),
            Some(WidgetId(1))
        );
        // Cursor inside widget 2 hits widget 2.
        assert_eq!(
            pick_interactive_target(Some(PhysPoint { x: 600, y: 150 }), &[a, b]),
            Some(WidgetId(2))
        );
    }

    #[test]
    fn cursor_outside_all_widgets_falls_back_to_most_recently_activated_visible() {
        let older = candidate(1, ScreenRect::new(100, 100, 300, 200), true, false, 5);
        let newest = candidate(2, ScreenRect::new(500, 100, 300, 200), true, false, 12);
        let hidden = candidate(3, ScreenRect::new(900, 100, 300, 200), false, false, 99);
        assert_eq!(
            pick_interactive_target(Some(PhysPoint { x: 10, y: 10 }), &[older, newest, hidden]),
            Some(WidgetId(2))
        );
        assert_eq!(
            pick_interactive_target(None, &[older, newest, hidden]),
            Some(WidgetId(2))
        );
    }

    #[test]
    fn cursor_outside_prefers_currently_interactive_widget_for_clean_exit() {
        let active = candidate(1, ScreenRect::new(100, 100, 300, 200), true, true, 5);
        let other = candidate(2, ScreenRect::new(500, 100, 300, 200), true, false, 20);
        assert_eq!(
            pick_interactive_target(Some(PhysPoint { x: 10, y: 10 }), &[active, other]),
            Some(WidgetId(1))
        );
    }

    #[test]
    fn empty_or_all_hidden_returns_none() {
        let hidden = candidate(1, ScreenRect::new(0, 0, 500, 500), false, false, 10);
        assert_eq!(
            pick_interactive_target(Some(PhysPoint { x: 100, y: 100 }), &[hidden]),
            None
        );
        assert_eq!(pick_interactive_target(None, &[]), None);
    }
}
