//! Versioned widget state and snapshot index used by the state.json schema.

use std::collections::BTreeSet;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::geometry::{PhysSize, ScreenRect};
use crate::web::{
    persist_v2::{
        migrate_state, PersistedWebState, StateError, STATE_SCHEMA_CURRENT, STATE_WRITER_VERSION,
    },
    WebClipSpec,
};

use super::state::frame_scale;
use super::{
    Interaction, LiveSource, Opacity, RefreshRate, SourceHealth, WidgetId, WidgetMode, WidgetState,
};

pub const WIDGET_STATE_SCHEMA_VERSION: u32 = STATE_SCHEMA_CURRENT;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PersistedState {
    pub schema_version: u32,
    /// The saved widget ordering is back to front.
    pub widgets: Vec<PersistedWidget>,
    #[serde(default)]
    pub snapshots: SnapshotCacheIndex,
    #[serde(default = "writer_version")]
    pub saved_by: String,
    #[serde(default)]
    pub web: PersistedWebState,
}

impl Default for PersistedState {
    fn default() -> Self {
        Self {
            schema_version: WIDGET_STATE_SCHEMA_VERSION,
            widgets: Vec::new(),
            snapshots: SnapshotCacheIndex::default(),
            saved_by: writer_version(),
            web: PersistedWebState::default(),
        }
    }
}

impl PersistedState {
    pub fn encode_json(&self) -> Result<Vec<u8>, serde_json::Error> {
        serde_json::to_vec_pretty(self)
    }

    /// Loads supported schemas and reports entries that could not be restored.
    pub fn decode_json(input: &[u8]) -> Result<(Self, Vec<String>), StateFileError> {
        let (value, report) =
            migrate_state(serde_json::from_slice(input)?).map_err(|error| match error {
                StateError::Future { found } => StateFileError::UnsupportedSchema(found),
                StateError::Envelope => StateFileError::Json(serde::de::Error::custom(error)),
            })?;
        let raw: RawState = serde_json::from_value(value)?;
        let mut warnings: Vec<_> = report
            .dropped
            .into_iter()
            .map(|entry| {
                format!(
                    "Skipping web widget entry {}: {}",
                    entry.index + 1,
                    entry.reason
                )
            })
            .collect();
        warnings.extend(report.repaired);
        let mut state = Self {
            saved_by: raw.saved_by,
            web: raw.web,
            ..Self::default()
        };
        if let Some(snapshots) = raw.snapshots {
            match serde_json::from_value(snapshots) {
                Ok(index) => state.snapshots = index,
                Err(error) => warnings.push(format!("Invalid snapshot index: {error}")),
            }
        }
        let entries: Vec<Value> = serde_json::from_value(raw.widgets)?;
        let mut seen = BTreeSet::new();
        for (index, entry) in entries.into_iter().enumerate() {
            let widget: PersistedWidget = match serde_json::from_value(entry) {
                Ok(widget) => widget,
                Err(error) => {
                    warnings.push(format!("Skipping widget entry {}: {error}", index + 1));
                    continue;
                }
            };
            if !widget.valid_for_restore() || !seen.insert(widget.id) {
                warnings.push(format!(
                    "Skipping invalid or duplicate widget {}",
                    widget.id
                ));
                continue;
            }
            state.widgets.push(widget);
        }
        Ok((state, warnings))
    }
}

#[derive(Deserialize)]
struct RawState {
    #[serde(default)]
    widgets: Value,
    snapshots: Option<Value>,
    saved_by: String,
    web: PersistedWebState,
}

fn writer_version() -> String {
    STATE_WRITER_VERSION.to_owned()
}

#[derive(Debug, thiserror::Error)]
pub enum StateFileError {
    #[error("invalid widget state: {0}")]
    Json(#[from] serde_json::Error),
    #[error(
        "widget state schema {0} is newer than supported schema {WIDGET_STATE_SCHEMA_VERSION}"
    )]
    UnsupportedSchema(u64),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PersistedWidgetMode {
    Snapshot,
    ScreenRegion {
        rect: ScreenRect,
    },
    Window {
        crop: ScreenRect,
        title_hint: String,
        fallback_region: ScreenRect,
    },
    WebClip {
        spec: Box<WebClipSpec>,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PersistedWidget {
    pub id: WidgetId,
    pub title: String,
    pub mode: PersistedWidgetMode,
    pub frame: ScreenRect,
    pub source_size: PhysSize,
    /// Saved for readability. Reconstruction derives the scale from the widths.
    #[serde(default)]
    pub scale: f32,
    pub opacity: Opacity,
    pub always_on_top: bool,
    pub interaction: Interaction,
    pub lock_aspect: bool,
    pub refresh: RefreshRate,
    pub visible: bool,
    pub created_at_unix_ms: u64,
}

impl From<&WidgetState> for PersistedWidget {
    fn from(widget: &WidgetState) -> Self {
        let mode = match &widget.mode {
            WidgetMode::Snapshot => PersistedWidgetMode::Snapshot,
            WidgetMode::Live(LiveSource::ScreenRegion { rect, .. }) => {
                PersistedWidgetMode::ScreenRegion { rect: *rect }
            }
            WidgetMode::Live(LiveSource::Window {
                crop,
                title_hint,
                fallback_region,
                ..
            }) => PersistedWidgetMode::Window {
                crop: *crop,
                title_hint: title_hint.clone(),
                fallback_region: *fallback_region,
            },
            WidgetMode::Live(LiveSource::WebClip(spec)) => {
                let mut spec = spec.clone();
                spec.muted = widget.is_muted;
                PersistedWidgetMode::WebClip { spec }
            }
        };
        Self {
            id: widget.id,
            title: widget.title.clone(),
            mode,
            frame: widget.frame,
            source_size: widget.source_size,
            scale: frame_scale(widget.frame.w, widget.source_size.w),
            opacity: widget.opacity,
            always_on_top: widget.always_on_top,
            interaction: widget.interaction,
            lock_aspect: widget.lock_aspect,
            refresh: widget.refresh.clamped(),
            visible: widget.visible,
            created_at_unix_ms: widget.created_at_unix_ms,
        }
    }
}

impl PersistedWidget {
    pub(crate) fn valid_for_restore(&self) -> bool {
        if self.id == WidgetId::EXHAUSTED || self.frame.is_empty() || self.source_size.is_empty() {
            return false;
        }
        match self.mode {
            PersistedWidgetMode::Snapshot => true,
            PersistedWidgetMode::WebClip { .. } => true,
            PersistedWidgetMode::ScreenRegion { rect } => rect.size() == self.source_size,
            PersistedWidgetMode::Window {
                crop,
                fallback_region,
                ..
            } => {
                crop.x >= 0
                    && crop.y >= 0
                    && crop.size() == self.source_size
                    && !fallback_region.is_empty()
            }
        }
    }

    /// Reconstructs a snapshot or a live widget with a source resolved by the caller.
    /// A live entry without a resolved source returns `None`.
    pub fn into_widget_state(self, live_source: Option<LiveSource>) -> Option<WidgetState> {
        let mode = match self.mode {
            PersistedWidgetMode::Snapshot => WidgetMode::Snapshot,
            PersistedWidgetMode::WebClip { spec } => WidgetMode::Live(LiveSource::WebClip(spec)),
            PersistedWidgetMode::ScreenRegion { .. } | PersistedWidgetMode::Window { .. } => {
                WidgetMode::Live(live_source?)
            }
        };
        let is_muted = match &mode {
            WidgetMode::Live(LiveSource::WebClip(spec)) => spec.muted,
            WidgetMode::Snapshot
            | WidgetMode::Live(LiveSource::ScreenRegion { .. } | LiveSource::Window { .. }) => {
                false
            }
        };
        Some(WidgetState {
            id: self.id,
            title: self.title,
            mode,
            frame: self.frame,
            source_size: self.source_size,
            scale: frame_scale(self.frame.w, self.source_size.w),
            opacity: self.opacity,
            always_on_top: self.always_on_top,
            interaction: self.interaction,
            lock_aspect: self.lock_aspect,
            refresh: self.refresh.clamped(),
            visible: self.visible,
            health: SourceHealth::Ok,
            is_muted,
            created_at_unix_ms: self.created_at_unix_ms,
        })
    }
}

/// The widget IDs with a cached PNG. The serialized order is stable.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SnapshotCacheIndex(BTreeSet<WidgetId>);

impl SnapshotCacheIndex {
    pub fn insert(&mut self, id: WidgetId) -> bool {
        self.0.insert(id)
    }

    pub fn remove(&mut self, id: WidgetId) -> bool {
        self.0.remove(&id)
    }

    pub fn contains(&self, id: WidgetId) -> bool {
        self.0.contains(&id)
    }

    /// Returns an indexed PNG path relative to the cache directory.
    pub fn relative_path(&self, id: WidgetId) -> Option<PathBuf> {
        self.contains(id).then(|| Self::path_for(id))
    }

    /// Returns the PNG path for a widget ID relative to the cache directory.
    pub fn path_for(id: WidgetId) -> PathBuf {
        PathBuf::from("snapshots").join(format!("{id}.png"))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use crate::geometry::MonitorId;
    use crate::widget::{WidgetDefaults, WindowToken};

    use super::*;

    #[test]
    fn snapshot_round_trip_keeps_saved_properties_and_recomputes_scale() {
        let mut widget = WidgetState::from_selection(
            WidgetId(1),
            ScreenRect::new(-2560, -80, 40, 20),
            WidgetMode::Snapshot,
            &WidgetDefaults::default(),
            123,
        );
        widget.frame.w = 80;
        widget.frame.h = 40;
        widget.recompute_scale();
        widget.opacity = Opacity::new(0.55);
        widget.interaction = Interaction::Locked;
        widget.visible = false;

        let mut state = PersistedState::default();
        state.widgets.push(PersistedWidget::from(&widget));
        assert!(state.snapshots.insert(widget.id));
        let bytes = state.encode_json().unwrap();
        assert_eq!(
            PersistedState::decode_json(&bytes).unwrap(),
            (state.clone(), Vec::new())
        );
        let mut encoded = serde_json::to_value(&state).unwrap();
        assert_eq!(encoded["schema_version"], WIDGET_STATE_SCHEMA_VERSION);
        assert_eq!(encoded["widgets"][0]["scale"], 2.0);
        assert_eq!(
            serde_json::from_value::<PersistedState>(encoded.clone()).unwrap(),
            state
        );
        encoded["widgets"][0]["scale"] = json!(0.1);
        let mut decoded: PersistedState = serde_json::from_value(encoded).unwrap();
        assert_eq!(
            decoded.snapshots.relative_path(widget.id),
            Some(PathBuf::from("snapshots").join("w-0001.png"))
        );
        assert_eq!(
            decoded.widgets.remove(0).into_widget_state(None),
            Some(widget)
        );
    }

    #[test]
    fn live_entries_preserve_geometry_and_discard_platform_tokens() {
        let rect = ScreenRect::new(-30, -50, 60, 40);
        let crop = ScreenRect::new(3, 4, 60, 40);
        let mut widget = WidgetState::from_selection(
            WidgetId(2),
            rect,
            WidgetMode::Live(LiveSource::Window {
                window: WindowToken(98765),
                crop,
                title_hint: "Reference".to_owned(),
                fallback_region: rect,
            }),
            &WidgetDefaults::default(),
            0,
        );
        widget.health = SourceHealth::SourceMinimized;
        let saved = PersistedWidget::from(&widget);
        let encoded = serde_json::to_value(&saved).unwrap();
        assert_eq!(
            encoded["mode"],
            json!({ "kind": "window", "crop": crop, "title_hint": "Reference", "fallback_region": rect })
        );
        assert!(encoded.get("health").is_none());
        assert!(saved.clone().into_widget_state(None).is_none());

        let rebound = LiveSource::ScreenRegion {
            monitor: MonitorId(3),
            rect,
        };
        let restored = saved.into_widget_state(Some(rebound.clone())).unwrap();
        assert_eq!(restored.mode, WidgetMode::Live(rebound));
        assert_eq!(restored.health, SourceHealth::Ok);
        let screen_region = serde_json::to_value(PersistedWidget::from(&restored)).unwrap();
        assert_eq!(
            screen_region["mode"],
            json!({ "kind": "screen_region", "rect": rect })
        );

        let state = PersistedState {
            widgets: vec![
                PersistedWidget::from(&widget),
                PersistedWidget::from(&WidgetState {
                    id: WidgetId(3),
                    ..restored
                }),
            ],
            ..PersistedState::default()
        };
        let bytes = state.encode_json().unwrap();
        assert_eq!(
            PersistedState::decode_json(&bytes).unwrap(),
            (state, Vec::new())
        );
    }

    #[test]
    fn snapshot_index_is_unique_ordered_and_optional_on_read() {
        let mut index = SnapshotCacheIndex::default();
        assert!(index.insert(WidgetId(3)));
        assert!(index.insert(WidgetId(1)));
        assert!(!index.insert(WidgetId(3)));
        assert_eq!(serde_json::to_value(&index).unwrap(), json!([1, 3]));
        assert!(index.remove(WidgetId(1)));
        assert!(index.relative_path(WidgetId(1)).is_none());
        let decoded: PersistedState = serde_json::from_value(json!({
            "schema_version": WIDGET_STATE_SCHEMA_VERSION,
            "widgets": [],
        }))
        .unwrap();
        assert_eq!(decoded, PersistedState::default());
    }

    fn saved_snapshot(id: u64) -> Value {
        serde_json::to_value(PersistedWidget::from(&WidgetState::from_selection(
            WidgetId(id),
            ScreenRect::new(-150, -250, 48, 30),
            WidgetMode::Snapshot,
            &WidgetDefaults::default(),
            42,
        )))
        .unwrap()
    }

    #[test]
    fn zero_and_unversioned_state_migrate_to_current_schema() {
        let mut entry = saved_snapshot(17);
        entry.as_object_mut().unwrap().remove("scale");
        let versions = [
            json!({ "schema_version": 0, "widgets": [entry] }),
            json!({ "widgets": [entry] }),
        ];
        for value in versions {
            let (state, warnings) =
                PersistedState::decode_json(&serde_json::to_vec(&value).unwrap()).unwrap();
            assert!(warnings.is_empty());
            assert_eq!(state.schema_version, WIDGET_STATE_SCHEMA_VERSION);
            assert_eq!(state.snapshots, SnapshotCacheIndex::default());
            let restored = state
                .widgets
                .into_iter()
                .next()
                .unwrap()
                .into_widget_state(None)
                .unwrap();
            assert_eq!(restored.id, WidgetId(17));
            assert_eq!(restored.scale, 1.0);
        }
    }

    #[test]
    fn bad_entries_and_cache_index_do_not_discard_the_rest() {
        let valid = saved_snapshot(9);
        let mut invalid_frame = saved_snapshot(10);
        invalid_frame["frame"]["w"] = json!(0);
        let input = json!({
            "schema_version": WIDGET_STATE_SCHEMA_VERSION,
            "widgets": [valid, { "id": 2, "mode": "unknown" }, invalid_frame, valid, saved_snapshot(4)],
            "snapshots": "corrupt index"
        });
        let (state, warnings) =
            PersistedState::decode_json(&serde_json::to_vec(&input).unwrap()).unwrap();
        assert_eq!(state.snapshots, SnapshotCacheIndex::default());
        assert_eq!(warnings.len(), 4);
        assert_eq!(
            state
                .widgets
                .into_iter()
                .map(|entry| entry.id)
                .collect::<Vec<_>>(),
            [WidgetId(9), WidgetId(4)]
        );
    }

    #[test]
    fn broken_documents_and_future_versions_return_distinct_errors() {
        for input in [br#"{"schema_version":"#.as_slice(), br#"{"widgets": {}}"#] {
            assert!(matches!(
                PersistedState::decode_json(input),
                Err(StateFileError::Json(_))
            ));
        }
        assert!(matches!(
            PersistedState::decode_json(br#"{"schema_version": 99, "new_layout": []}"#),
            Err(StateFileError::UnsupportedSchema(99))
        ));
    }
}
