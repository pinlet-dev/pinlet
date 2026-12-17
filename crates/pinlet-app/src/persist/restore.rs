//! Loads initial widget state off the UI thread and resolves live sources at Boot.

use std::{
    fs, io,
    sync::{mpsc, Arc},
};

use pinlet_core::{
    geometry::{MonitorId, ScreenRect, VirtualDesktop},
    i18n::{format_text, I18nStrings},
    widget::{
        persist::{PersistedState, PersistedWidget, PersistedWidgetMode, StateFileError},
        LiveSource, WidgetId, WidgetState,
    },
};
use pinlet_platform_windows::capture::window_catalog;

use super::{Persistence, WidgetStore};
use crate::export_worker::ExportWorker;

#[derive(Default)]
pub(crate) struct StartupWidgets {
    pub(crate) id_seed: Option<WidgetId>,
    pub(crate) notice: Option<RestoreNotice>,
    entries: Vec<PersistedWidget>,
    preserve_state_file: bool,
}

pub(crate) enum RestoreNotice {
    NewerStateMoved,
    NewerStatePreserved,
    WidgetsNotRestored(usize),
}

impl RestoreNotice {
    pub(crate) fn message(self, s: &I18nStrings) -> String {
        match self {
            Self::NewerStateMoved => s.newer_widget_state_moved.to_owned(),
            Self::NewerStatePreserved => s.newer_widget_state_preserved.to_owned(),
            Self::WidgetsNotRestored(count) => format_text(s.widgets_not_restored, count),
        }
    }
}

impl WidgetStore {
    fn load_startup(&self, restore: bool) -> StartupWidgets {
        let mut startup = StartupWidgets {
            id_seed: self
                .next_id_seed()
                .inspect_err(|error| tracing::warn!(%error, "Could not inspect the snapshot cache"))
                .ok(),
            ..StartupWidgets::default()
        };
        if !restore {
            return startup;
        }
        let bytes = match fs::read(&self.state_path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return startup,
            Err(error) => {
                tracing::warn!(path = %self.state_path.display(), %error, "Could not read widget state");
                return startup;
            }
        };
        let (state, warnings) = match PersistedState::decode_json(&bytes) {
            Ok(decoded) => decoded,
            Err(StateFileError::UnsupportedSchema(version)) => {
                match self.quarantine_future(version) {
                    Ok(backup) => {
                        tracing::warn!(path = %backup.display(), "Moved newer widget state aside");
                        startup.notice = Some(RestoreNotice::NewerStateMoved);
                    }
                    Err(error) => {
                        startup.preserve_state_file = true;
                        tracing::warn!(%error, "Could not move newer widget state aside");
                        startup.notice = Some(RestoreNotice::NewerStatePreserved);
                    }
                }
                return startup;
            }
            Err(error) => {
                tracing::warn!(path = %self.state_path.display(), %error, "Could not restore widget state");
                return startup;
            }
        };
        let mut skipped = 0;
        for warning in warnings {
            skipped += usize::from(warning.starts_with("Skipping"));
            tracing::warn!(path = %self.state_path.display(), "{warning}");
        }
        for saved in state.widgets {
            startup.id_seed = startup.id_seed.max(Some(saved.id));
            let snapshot = saved.mode == PersistedWidgetMode::Snapshot;
            if snapshot
                || (!matches!(saved.mode, PersistedWidgetMode::WebClip { .. })
                    && state.snapshots.contains(saved.id))
            {
                match self.read_snapshot_file(saved.id, saved.source_size) {
                    Ok(cached) => {
                        self.remember_snapshot(saved.id, cached.size);
                        // The startup channel carries metadata. Cache pixels stay in the store.
                        self.initial_images
                            .lock()
                            .unwrap_or_else(|error| error.into_inner())
                            .insert(saved.id, cached);
                    }
                    Err(error) if snapshot => {
                        skipped += 1;
                        tracing::warn!(id = %saved.id, %error, "Skipping snapshot widget with an unreadable cache image");
                        continue;
                    }
                    Err(error) => {
                        tracing::warn!(id = %saved.id, %error, "Could not load the initial live widget image")
                    }
                }
            }
            startup.entries.push(saved);
        }
        if skipped != 0 {
            startup.notice = Some(RestoreNotice::WidgetsNotRestored(skipped));
        }
        startup
    }
}

impl Persistence {
    pub(crate) fn read_startup(
        &self,
        io: &Arc<ExportWorker>,
        restore: bool,
    ) -> mpsc::Receiver<StartupWidgets> {
        let (send, receive) = mpsc::channel();
        let store = Arc::clone(&self.widgets);
        let waker = Arc::clone(&self.waker);
        if let Err(error) = io.submit(move || {
            let _ = send.send(store.load_startup(restore));
            waker.wake();
        }) {
            tracing::warn!(%error, "Could not queue the initial widget state read");
            self.waker.wake();
        }
        receive
    }

    pub(crate) fn prepare_startup(
        &mut self,
        startup: StartupWidgets,
        desktop: &VirtualDesktop,
    ) -> Vec<WidgetState> {
        self.preserve_state_file = startup.preserve_state_file;
        let windows = if startup.entries.iter().any(|saved| {
            matches!(&saved.mode, PersistedWidgetMode::Window { title_hint, .. } if !title_hint.trim().is_empty())
        }) {
            window_catalog::snapshot().unwrap_or_else(|error| {
                tracing::warn!(%error, "Could not enumerate windows for widget restoration");
                Vec::new()
            })
        } else {
            Vec::new()
        };
        let screen_source = |rect: ScreenRect| {
            // A valid monitor ID is resolved again by the reducer against its current desktop.
            let monitor = desktop
                .monitor_for_rect(&rect)
                .map_or(MonitorId(0), |m| m.id);
            LiveSource::ScreenRegion { monitor, rect }
        };
        let mut widgets = Vec::with_capacity(startup.entries.len());
        for saved in startup.entries {
            let source = match &saved.mode {
                PersistedWidgetMode::Snapshot | PersistedWidgetMode::WebClip { .. } => None,
                PersistedWidgetMode::ScreenRegion { rect } => Some(screen_source(*rect)),
                PersistedWidgetMode::Window {
                    crop,
                    title_hint,
                    fallback_region,
                } => Some(
                    match window_catalog::rebind_by_title(&windows, title_hint) {
                        Some(window) => LiveSource::Window {
                            window,
                            crop: *crop,
                            title_hint: title_hint.clone(),
                            fallback_region: *fallback_region,
                        },
                        None => screen_source(*fallback_region),
                    },
                ),
            };
            if let Some(widget) = saved.into_widget_state(source) {
                widgets.push(widget);
            }
        }
        widgets
    }
}
