use std::fmt;

use serde::{Deserialize, Serialize};

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct WidgetId(pub u64);

impl WidgetId {
    /// Reserved allocation result after the numeric ID space is exhausted.
    pub const EXHAUSTED: Self = Self(0);
}

impl fmt::Display for WidgetId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "w-{:04}", self.0)
    }
}

#[derive(Debug, Default)]
pub struct IdAllocator {
    // The highest observed ID. Allocation increments before issuing the next one.
    next: u64,
}

impl IdAllocator {
    /// Allocates an ID starting at one, or returns `WidgetId::EXHAUSTED` without wrapping.
    pub fn alloc(&mut self) -> WidgetId {
        let Some(id) = self.next.checked_add(1) else {
            return WidgetId::EXHAUSTED;
        };
        self.next = id;
        WidgetId(id)
    }

    pub fn seed_after(&mut self, max_seen: WidgetId) {
        self.next = self.next.max(max_seen.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_and_allocates_ids_monotonically() {
        let mut ids = IdAllocator::default();
        assert_eq!(ids.alloc().to_string(), "w-0001");
        ids.seed_after(WidgetId(42));
        assert_eq!(ids.alloc(), WidgetId(43));
        ids.seed_after(WidgetId(1));
        assert_eq!(ids.alloc(), WidgetId(44));
        assert_eq!(WidgetId(10000).to_string(), "w-10000");
    }

    #[test]
    fn exhausted_allocator_never_reuses_a_valid_id() {
        let mut ids = IdAllocator::default();
        ids.seed_after(WidgetId(u64::MAX - 1));
        assert_eq!(ids.alloc(), WidgetId(u64::MAX));
        assert_eq!(ids.alloc(), WidgetId::EXHAUSTED);
        ids.seed_after(WidgetId(1));
        assert_eq!(ids.alloc(), WidgetId::EXHAUSTED);
    }
}
