use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use thiserror::Error;

use crate::{
    geometry::ScreenRect,
    widget::{persist::PersistedWidget, Opacity, RefreshRate, WidgetId},
};

use super::{portal::frame_for_k, WebClipSpec};

pub const STATE_SCHEMA_CURRENT: u32 = 2;
pub(crate) const STATE_WRITER_VERSION: &str = "2.0.0";

#[derive(Clone, Debug, PartialEq)]
pub enum LoadOutcome {
    Loaded {
        state: Value,
        report: MigrationReport,
    },
    Future {
        found: u32,
    },
    Corrupt {
        error: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MigrationReport {
    pub from: u32,
    pub to: u32,
    pub dropped: Vec<DroppedEntry>,
    pub repaired: Vec<String>,
    pub needs_backup: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DroppedEntry {
    /// Zero-based position in the source widget array.
    pub index: usize,
    pub id: Option<WidgetId>,
    pub reason: &'static str,
}

#[derive(Debug, Error)]
pub enum StateError {
    #[error("invalid widget state envelope")]
    Envelope,
    #[error("widget state schema {found} is newer than supported schema {STATE_SCHEMA_CURRENT}")]
    Future { found: u64 },
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PersistedWebState {
    pub profile_epoch: u32,
}

impl Default for PersistedWebState {
    fn default() -> Self {
        Self { profile_epoch: 1 }
    }
}

pub fn load_state(bytes: &[u8]) -> LoadOutcome {
    let value = match serde_json::from_slice(bytes) {
        Ok(value) => value,
        Err(error) => {
            return LoadOutcome::Corrupt {
                error: error.to_string(),
            }
        }
    };
    match migrate_state(value) {
        Ok((state, report)) => LoadOutcome::Loaded { state, report },
        Err(StateError::Future { found }) => LoadOutcome::Future {
            found: u32::try_from(found).unwrap_or(u32::MAX),
        },
        Err(error @ StateError::Envelope) => LoadOutcome::Corrupt {
            error: error.to_string(),
        },
    }
}

pub fn migrate_state(v: Value) -> Result<(Value, MigrationReport), StateError> {
    let mut root = match v {
        Value::Array(widgets) => json!({"widgets": widgets}),
        value => value,
    };
    let object = root.as_object_mut().ok_or(StateError::Envelope)?;
    let found = object
        .get("schema_version")
        .map_or(Some(0), Value::as_u64)
        .ok_or(StateError::Envelope)?;
    if found > u64::from(STATE_SCHEMA_CURRENT) {
        return Err(StateError::Future { found });
    }
    let mut report = MigrationReport {
        from: found as u32,
        to: STATE_SCHEMA_CURRENT,
        dropped: Vec::new(),
        repaired: Vec::new(),
        needs_backup: found < u64::from(STATE_SCHEMA_CURRENT),
    };
    let widgets = object
        .get_mut("widgets")
        .and_then(Value::as_array_mut)
        .ok_or(StateError::Envelope)?;
    let mut index = 0;
    widgets.retain_mut(|entry| {
        let keep = migrate_entry(entry, index, &mut report);
        index += 1;
        keep
    });
    object.insert("schema_version".to_owned(), json!(STATE_SCHEMA_CURRENT));
    if report.needs_backup || !object.get("saved_by").is_some_and(Value::is_string) {
        object.insert("saved_by".to_owned(), json!(STATE_WRITER_VERSION));
    }
    let web = object
        .remove("web")
        .and_then(|web| serde_json::from_value::<PersistedWebState>(web).ok())
        .unwrap_or_default();
    object.insert("web".to_owned(), json!(web));
    Ok((root, report))
}

fn migrate_entry(entry: &mut Value, index: usize, report: &mut MigrationReport) -> bool {
    if entry["mode"]["kind"] != "web_clip" {
        return true;
    }
    let id = entry["id"].as_u64().map(WidgetId);
    let normalized = normalize_web_widget(entry);
    match normalized {
        Ok(widget) => {
            if *entry != widget {
                report
                    .repaired
                    .push(format!("Repaired web widget entry {}", index + 1));
                *entry = widget;
            }
            true
        }
        Err(reason) => {
            report.dropped.push(DroppedEntry { index, id, reason });
            false
        }
    }
}

fn normalize_web_widget(entry: &Value) -> Result<Value, &'static str> {
    let spec: WebClipSpec = serde_json::from_value(entry["mode"]["spec"].clone())
        .map_err(|_| "invalid web clip fields")?;
    let spec = spec.validated().map_err(|_| "invalid web clip values")?;
    let frame: ScreenRect =
        serde_json::from_value(entry["frame"].clone()).map_err(|_| "invalid web widget frame")?;
    let mut fixed = entry.clone();
    if fixed.get("opacity").is_none() {
        fixed["opacity"] = json!(Opacity::default());
    }
    if fixed.get("source_size").is_none() {
        fixed["source_size"] = json!(frame_for_k(&spec.region, spec.viewport.dpr));
    }
    if fixed.get("lock_aspect").is_none() {
        fixed["lock_aspect"] = json!(true);
    }
    fixed["mode"] = json!({"kind": "web_clip", "spec": spec});
    fixed["refresh"] = json!(RefreshRate::Manual);
    // Encoding the typed fields strips transient or unknown web widget data.
    let mut widget: PersistedWidget =
        serde_json::from_value(fixed).map_err(|_| "invalid web widget fields")?;
    if !widget.valid_for_restore() {
        return Err("invalid web widget ID or geometry");
    }
    widget.scale = frame.w as f32 / widget.source_size.w as f32;
    serde_json::to_value(widget).map_err(|_| "invalid web widget")
}
