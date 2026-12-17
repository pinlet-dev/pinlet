//! Pure state machine for read-only local desktop window monitors (`WindowMonitor`).
//!
//! Handles Path C (`Ctrl+Alt+W` on non-browser desktop software), automatic minimize-to-cloak
//! interception with debounce, manual `DWMWA_CLOAK` toggling, `EVENT_SYSTEM_FOREGROUND`
//! automatic restoration, and freeze-on-close when the target exits.

use std::collections::HashSet;

use crate::{
    geometry::ScreenRect,
    widget::{
        LiveSource, RefreshRate, SourceHealth, WidgetId, WidgetMode, WidgetState, WindowToken,
    },
};

use super::{
    web_event::WindowMonitorTarget, widgets::patch, AppCommand, AppController, ToastKind,
    WidgetPatch,
};

/// Debounce cooldown (ms) preventing minimize → `SW_SHOWNOACTIVATE` → minimize/foreground
/// re-entrancy loops while Windows settles the cloaked window state.
pub const MINIMIZE_INTERCEPT_DEBOUNCE_MS: u64 = 350;

/// Tracks runtime cloak, minimize-intercept & freeze state for a read-only `WindowMonitor` widget.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowMonitorState {
    pub source_window: WindowToken,
    pub always_on_top: bool,
    pub source_cloaked: bool,
    pub auto_cloaked_by_minimize: bool,
    pub manually_uncloaked: bool,
    pub last_minimize_intercept_ms: Option<u64>,
    pub source_minimized: bool,
    pub frozen_on_close: bool,
}

fn is_within_debounce(last_ms: Option<u64>, now_ms: u64) -> bool {
    last_ms.is_some_and(|last| now_ms.saturating_sub(last) < MINIMIZE_INTERCEPT_DEBOUNCE_MS)
}

impl AppController {
    /// Returns true if `id` is a v2.5 read-only local window monitor.
    pub(super) fn is_window_monitor(&self, id: WidgetId) -> bool {
        self.state.monitors.contains_key(&id)
    }

    /// Creates a read-only `WindowMonitor` pinned to a specific local window `HWND` via WGC
    /// `CreateForWindow`, cropping strictly within the target window's visible bounds.
    pub(super) fn pin_window_monitor_selection(
        &mut self,
        selected: ScreenRect,
        target: WindowMonitorTarget,
    ) -> Vec<AppCommand> {
        let Some(overlap) = selected.intersect(&target.frame) else {
            return vec![AppCommand::Toast(
                ToastKind::Warn,
                self.strings().monitor_capture_unavailable.into(),
            )];
        };
        if overlap.w < 16 || overlap.h < 16 {
            return vec![AppCommand::Toast(
                ToastKind::Warn,
                self.strings().monitor_capture_unavailable.into(),
            )];
        }
        let id = self.widget_ids.alloc();
        if id == WidgetId::EXHAUSTED {
            return vec![AppCommand::Toast(
                ToastKind::Error,
                self.strings().no_widget_ids.to_owned(),
            )];
        }
        let crop = overlap.to_local(target.frame.origin());
        let source = LiveSource::Window {
            window: target.window,
            crop,
            title_hint: target.title.clone(),
            fallback_region: overlap,
        };
        let mut widget = WidgetState::from_selection(
            id,
            overlap,
            WidgetMode::Live(source),
            &self.state.config.widget,
            self.now_unix_ms,
        );
        if !target.title.is_empty() {
            widget.title = target.title;
        }
        let always_on_top = self.state.config.general.default_always_on_top;
        widget.lock_aspect = true;
        widget.always_on_top = always_on_top;
        widget.refresh = RefreshRate::Fps(30);

        self.state.monitors.insert(
            id,
            WindowMonitorState {
                source_window: target.window,
                always_on_top,
                source_cloaked: false,
                auto_cloaked_by_minimize: false,
                manually_uncloaked: false,
                last_minimize_intercept_ms: None,
                source_minimized: false,
                frozen_on_close: false,
            },
        );
        let mut commands = vec![AppCommand::CreateWidget {
            state: widget.clone(),
            initial_frame_from_selection: false,
        }];
        commands.extend(self.start_stream_for(&widget));
        commands.push(AppCommand::Toast(
            ToastKind::Info,
            self.strings().monitor_minimize_tip.to_owned(),
        ));
        self.state.widgets.insert(widget);
        self.append_widget_list_changes(&mut commands);
        commands
    }

    /// Toggles `DWMWA_CLOAK` on the monitored source window without minimizing it.
    pub(super) fn toggle_monitor_source_cloak(&mut self, id: WidgetId) -> Vec<AppCommand> {
        let Some(entry) = self.state.monitors.get(&id) else {
            return Vec::new();
        };
        if entry.frozen_on_close {
            return Vec::new();
        }
        let window = entry.source_window;
        let next_cloaked = !entry.source_cloaked;
        // Keep cloak state synchronized across any monitor watching the same HWND.
        let mut affected: Vec<WidgetId> = self
            .state
            .monitors
            .iter_mut()
            .filter_map(|(&wid, state)| {
                if state.source_window == window && !state.frozen_on_close {
                    state.source_cloaked = next_cloaked;
                    state.auto_cloaked_by_minimize = false;
                    state.manually_uncloaked = !next_cloaked;
                    Some(wid)
                } else {
                    None
                }
            })
            .collect();
        affected.sort_by_key(|wid| wid.0);
        let mut commands = vec![AppCommand::SetWindowCloak {
            window,
            cloaked: next_cloaked,
        }];
        for wid in affected {
            commands.push(patch(
                wid,
                WidgetPatch {
                    source_cloaked: Some(next_cloaked),
                    ..WidgetPatch::default()
                },
            ));
        }
        commands
    }

    /// Intercepts `EVENT_SYSTEM_MINIMIZESTART` for any monitored target window and converts
    /// minimization into `DWMWA_CLOAK` invisibility so GPU rendering & WGC stay live.
    pub(super) fn handle_monitor_minimize_started(
        &mut self,
        window: WindowToken,
    ) -> Vec<AppCommand> {
        self.intercept_monitor_minimize(window, false)
    }

    /// Fallback monitor timer hook when `IsIconic(hwnd)` is observed true and the user has
    /// not manually uncloaked the source window.
    pub(super) fn handle_monitor_minimize_polled(
        &mut self,
        window: WindowToken,
    ) -> Vec<AppCommand> {
        self.intercept_monitor_minimize(window, true)
    }

    fn intercept_monitor_minimize(
        &mut self,
        window: WindowToken,
        from_timer: bool,
    ) -> Vec<AppCommand> {
        let now_ms = self.now_monotonic_ms;
        let mut matching_ids: Vec<WidgetId> = self
            .state
            .monitors
            .iter()
            .filter_map(|(&id, entry)| {
                (entry.source_window == window && !entry.frozen_on_close).then_some(id)
            })
            .collect();
        if matching_ids.is_empty() {
            return Vec::new();
        }
        matching_ids.sort_by_key(|id| id.0);

        let debounced = matching_ids.iter().any(|id| {
            self.state
                .monitors
                .get(id)
                .is_some_and(|entry| is_within_debounce(entry.last_minimize_intercept_ms, now_ms))
        });
        if debounced {
            return Vec::new();
        }

        if from_timer {
            let blocked = matching_ids.iter().any(|id| {
                self.state
                    .monitors
                    .get(id)
                    .is_some_and(|entry| entry.manually_uncloaked || entry.auto_cloaked_by_minimize)
            });
            if blocked {
                return Vec::new();
            }
        }

        let mut commands = vec![AppCommand::InterceptMinimizeToCloak { window }];
        for id in matching_ids {
            if let Some(entry) = self.state.monitors.get_mut(&id) {
                entry.source_cloaked = true;
                entry.auto_cloaked_by_minimize = true;
                entry.manually_uncloaked = false;
                entry.source_minimized = false;
                entry.last_minimize_intercept_ms = Some(now_ms);
            }
            let restored_health = self
                .state
                .widgets
                .get_mut(id)
                .filter(|widget| widget.health == SourceHealth::SourceMinimized)
                .map(|widget| {
                    widget.health = SourceHealth::Ok;
                    SourceHealth::Ok
                });
            commands.push(patch(
                id,
                WidgetPatch {
                    health: restored_health,
                    source_cloaked: Some(true),
                    ..WidgetPatch::default()
                },
            ));
        }
        commands
    }

    /// Automatically uncloaks a monitored window when the user brings it to the foreground
    /// (e.g. clicking its taskbar or tray icon) while keeping the monitor widget live.
    pub(super) fn handle_foreground_window_changed(
        &mut self,
        window: WindowToken,
    ) -> Vec<AppCommand> {
        let now_ms = self.now_monotonic_ms;
        let mut matching_ids: Vec<WidgetId> = self
            .state
            .monitors
            .iter()
            .filter_map(|(&id, entry)| {
                (entry.source_window == window && !entry.frozen_on_close).then_some(id)
            })
            .collect();
        if matching_ids.is_empty() {
            return Vec::new();
        }
        matching_ids.sort_by_key(|id| id.0);

        // Ignore transient foreground bounces emitted right after minimize interception.
        let in_minimize_debounce = matching_ids.iter().any(|id| {
            self.state.monitors.get(id).is_some_and(|entry| {
                entry.auto_cloaked_by_minimize
                    && is_within_debounce(entry.last_minimize_intercept_ms, now_ms)
            })
        });
        if in_minimize_debounce {
            return Vec::new();
        }

        let mut affected = Vec::new();
        for id in matching_ids {
            if let Some(entry) = self.state.monitors.get_mut(&id) {
                entry.manually_uncloaked = false;
                if entry.source_cloaked || entry.auto_cloaked_by_minimize {
                    entry.source_cloaked = false;
                    entry.auto_cloaked_by_minimize = false;
                    affected.push(id);
                }
            }
        }
        if affected.is_empty() {
            return Vec::new();
        }
        let mut commands = vec![AppCommand::SetWindowCloak {
            window,
            cloaked: false,
        }];
        for id in affected {
            commands.push(patch(
                id,
                WidgetPatch {
                    source_cloaked: Some(false),
                    ..WidgetPatch::default()
                },
            ));
        }
        commands
    }

    /// Synchronizes whether the monitored source window is currently minimized (`IsIconic`).
    pub(super) fn sync_monitor_minimized(&mut self, id: WidgetId, minimized: bool) {
        if let Some(entry) = self.state.monitors.get_mut(&id) {
            if !entry.frozen_on_close {
                entry.source_minimized = minimized;
                if !minimized {
                    entry.manually_uncloaked = false;
                }
            }
        }
    }

    /// Freezes a `WindowMonitor` onto its last captured frame when its source window closes,
    /// avoiding black screens or crashes and showing a localized toast notification.
    pub(super) fn handle_monitor_source_closed(&mut self, id: WidgetId) -> Option<Vec<AppCommand>> {
        let entry = self.state.monitors.get_mut(&id)?;
        if entry.frozen_on_close {
            return Some(Vec::new());
        }
        entry.frozen_on_close = true;
        entry.source_cloaked = false;
        entry.auto_cloaked_by_minimize = false;
        entry.manually_uncloaked = false;
        entry.last_minimize_intercept_ms = None;
        entry.source_minimized = false;
        let widget = self.state.widgets.get_mut(id)?;
        widget.mode = WidgetMode::Snapshot;
        widget.health = SourceHealth::Ok;
        Some(vec![
            AppCommand::StopStream(id),
            patch(
                id,
                WidgetPatch {
                    health: Some(SourceHealth::Ok),
                    mode_snapshot_freeze: true,
                    source_cloaked: Some(false),
                    monitor_frozen: Some(true),
                    ..WidgetPatch::default()
                },
            ),
            AppCommand::Toast(
                ToastKind::Info,
                self.strings().monitor_source_closed_frozen.to_owned(),
            ),
        ])
    }

    /// Restores cloak state if closing the last monitor holding a cloaked source window.
    pub(super) fn uncloak_before_monitor_close(
        &mut self,
        id: WidgetId,
        commands: &mut Vec<AppCommand>,
    ) {
        let Some(removed) = self.state.monitors.remove(&id) else {
            return;
        };
        if (removed.source_cloaked || removed.auto_cloaked_by_minimize) && !removed.frozen_on_close
        {
            let still_cloaked = self.state.monitors.values().any(|other| {
                other.source_window == removed.source_window
                    && (other.source_cloaked || other.auto_cloaked_by_minimize)
                    && !other.frozen_on_close
            });
            if !still_cloaked {
                commands.push(AppCommand::SetWindowCloak {
                    window: removed.source_window,
                    cloaked: false,
                });
            }
        }
    }

    /// Restores every cloaked source window when Pinlet exits so no app stays hidden.
    pub(super) fn uncloak_all_monitors_for_quit(&mut self, commands: &mut Vec<AppCommand>) {
        let mut uncloaked = HashSet::new();
        for entry in self.state.monitors.values() {
            if (entry.source_cloaked || entry.auto_cloaked_by_minimize)
                && !entry.frozen_on_close
                && uncloaked.insert(entry.source_window)
            {
                commands.push(AppCommand::SetWindowCloak {
                    window: entry.source_window,
                    cloaked: false,
                });
            }
        }
        self.state.monitors.clear();
    }
}
