use std::{
    cell::Cell,
    rc::{Rc, Weak},
};

#[derive(Default)]
pub(super) struct Leases(Rc<Cell<usize>>);

impl Leases {
    pub fn count(&self) -> usize {
        self.0.get()
    }

    pub fn acquire(&self) -> Lease {
        self.0.set(self.count().saturating_add(1));
        Lease(Rc::downgrade(&self.0))
    }
}

pub(super) struct Lease(Weak<Cell<usize>>);

impl Drop for Lease {
    fn drop(&mut self) {
        if let Some(count) = self.0.upgrade() {
            let current = count.get();
            if current == 0 {
                tracing::warn!("Web engine received a lease release at zero");
            }
            count.set(released_count(current));
        }
    }
}

pub(super) fn released_count(current: usize) -> usize {
    current.saturating_sub(1)
}
