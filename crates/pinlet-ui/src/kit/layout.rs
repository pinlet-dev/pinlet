use super::UiItem;
use crate::{Painter, PointF, RectF};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Axis {
    Horizontal,
    Vertical,
}

/// A stack with uniform padding and a gap between adjacent children.
#[derive(Copy, Clone, Debug)]
pub struct StackLayout {
    axis: Axis,
    gap: f32,
    padding: f32,
}

impl StackLayout {
    pub fn new(axis: Axis, gap: f32, padding: f32) -> Self {
        Self {
            axis,
            gap: gap.max(0.0),
            padding: padding.max(0.0),
        }
    }

    /// Arranges items and returns the used width and natural height. An enclosing
    /// scroll viewport can use this height to size its content.
    pub fn layout(
        &self,
        p: &mut dyn Painter,
        items: &mut [UiItem<'_>],
        origin: PointF,
        width: f32,
    ) -> (f32, f32) {
        let width = width.max(0.0);
        let horizontal_padding = self.padding.min(width / 2.0);
        let inner_width = width - 2.0 * horizontal_padding;
        let x = origin.x + horizontal_padding;
        let y = origin.y + self.padding;
        let gaps = items.len().saturating_sub(1) as f32;
        match self.axis {
            Axis::Vertical => {
                let mut top = y;
                for item in items {
                    let height = item.node.measure(p, inner_width).1.max(0.0);
                    item.node.layout(RectF::new(x, top, inner_width, height));
                    top += height + self.gap;
                }
                let height = (top - y - self.gap).max(0.0) + 2.0 * self.padding;
                (width, height)
            }
            Axis::Horizontal => {
                let gap = self.gap.min(inner_width / gaps.max(1.0));
                let available = (inner_width - gap * gaps).max(0.0);
                let mut widths: Vec<_> = items
                    .iter()
                    .map(|item| item.node.measure(p, available).0.clamp(0.0, available))
                    .collect();
                let total = widths.iter().sum::<f32>();
                let mut height: f32 = 0.0;
                for (item, width) in items.iter().zip(&mut widths) {
                    if total > available {
                        *width *= available / total;
                    }
                    height = height.max(item.node.measure(p, *width).1);
                }
                let mut left = x;
                for (item, width) in items.iter_mut().zip(widths) {
                    item.node.layout(RectF::new(left, y, width, height));
                    left += width + gap;
                }
                (
                    total.min(available) + gap * gaps + 2.0 * horizontal_padding,
                    height + 2.0 * self.padding,
                )
            }
        }
    }
}
