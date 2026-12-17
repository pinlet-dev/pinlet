use std::collections::HashMap;

use super::{WidgetId, WidgetState};

/// Widget storage with deterministic back-to-front iteration.
#[derive(Debug, Default)]
pub struct WidgetRegistry {
    widgets: HashMap<WidgetId, WidgetState>,
    z_order: Vec<WidgetId>,
}

impl WidgetRegistry {
    /// Places a new widget at the front of the z-order. Replacement keeps its slot.
    pub fn insert(&mut self, w: WidgetState) {
        let id = w.id;
        if self.widgets.insert(id, w).is_none() {
            self.z_order.push(id);
        }
    }

    pub fn get(&self, id: WidgetId) -> Option<&WidgetState> {
        self.widgets.get(&id)
    }

    /// Preserve the widget's ID while it is registered.
    pub fn get_mut(&mut self, id: WidgetId) -> Option<&mut WidgetState> {
        self.widgets.get_mut(&id)
    }

    pub fn remove(&mut self, id: WidgetId) -> Option<WidgetState> {
        let widget = self.widgets.remove(&id)?;
        self.z_order.retain(|&entry| entry != id);
        Some(widget)
    }

    pub fn iter(&self) -> impl Iterator<Item = &WidgetState> {
        self.z_order.iter().filter_map(|id| self.widgets.get(id))
    }

    pub fn len(&self) -> usize {
        self.widgets.len()
    }

    pub fn is_empty(&self) -> bool {
        self.widgets.is_empty()
    }

    pub fn live_count(&self) -> usize {
        self.widgets
            .values()
            .filter(|widget| widget.is_live())
            .count()
    }
}

#[cfg(test)]
mod tests {
    use crate::geometry::{MonitorId, ScreenRect};
    use crate::widget::{LiveSource, WidgetDefaults, WidgetMode};

    use super::*;

    fn widget(id: u64, mode: WidgetMode) -> WidgetState {
        WidgetState::from_selection(
            WidgetId(id),
            ScreenRect::new(-50, 0, 40, 40),
            mode,
            &WidgetDefaults::default(),
            0,
        )
    }

    #[test]
    fn replacement_and_removal_keep_order_and_live_count_consistent() {
        let mut registry = WidgetRegistry::default();
        let live_mode = WidgetMode::Live(LiveSource::ScreenRegion {
            monitor: MonitorId(1),
            rect: ScreenRect::new(-50, 0, 40, 40),
        });
        assert!(registry.is_empty());
        registry.insert(widget(2, WidgetMode::Snapshot));
        registry.insert(widget(1, live_mode.clone()));
        assert_eq!(registry.live_count(), 1);

        registry.insert(widget(2, live_mode));
        assert_eq!(registry.len(), 2);
        assert_eq!(registry.live_count(), 2);
        assert_eq!(
            registry.iter().map(|w| w.id).collect::<Vec<_>>(),
            [WidgetId(2), WidgetId(1)]
        );
        registry.get_mut(WidgetId(2)).unwrap().visible = false;
        assert!(!registry.get(WidgetId(2)).unwrap().visible);
        assert!(registry.remove(WidgetId(2)).unwrap().is_live());
        assert!(registry.remove(WidgetId(2)).is_none());
        assert_eq!(registry.live_count(), 1);

        registry.insert(widget(2, WidgetMode::Snapshot));
        assert_eq!(
            registry.iter().map(|w| w.id).collect::<Vec<_>>(),
            [WidgetId(1), WidgetId(2)]
        );
        assert_eq!(registry.len(), 2);
        assert_eq!(registry.live_count(), 1);
    }
}
