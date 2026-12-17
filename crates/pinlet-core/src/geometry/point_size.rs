use serde::{Deserialize, Serialize};

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PhysPoint {
    pub x: i32,
    pub y: i32,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PhysSize {
    pub w: u32,
    pub h: u32,
}

impl PhysSize {
    pub const fn new(w: u32, h: u32) -> Self {
        Self { w, h }
    }

    pub fn is_empty(&self) -> bool {
        self.w == 0 || self.h == 0
    }

    pub fn area(&self) -> u64 {
        u64::from(self.w) * u64::from(self.h)
    }

    pub fn aspect(&self) -> Option<f32> {
        (self.h != 0).then(|| self.w as f32 / self.h as f32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn area_fits_at_maximum_size() {
        let size = PhysSize::new(u32::MAX, u32::MAX);
        assert_eq!(size.area(), u64::from(u32::MAX).pow(2));
        assert_eq!(size.aspect(), Some(1.0));
    }

    #[test]
    fn zero_dimensions_have_zero_area() {
        assert!(PhysSize::new(10, 0).is_empty());
        assert!(PhysSize::new(0, 10).is_empty());
        assert_eq!(PhysSize::new(0, 10).area(), 0);
        assert_eq!(PhysSize::new(0, 10).aspect(), Some(0.0));
        assert_eq!(PhysSize::new(10, 0).aspect(), None);
    }
}
