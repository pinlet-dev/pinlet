use super::Page;
use crate::{
    kit::{
        visual::{body_style, centered_line},
        Dropdown, UiItem, UiNode,
    },
    theme::spacing,
    Color, Painter, RectF, TextAlign,
};

pub(super) const CONTROL_HEIGHT: f32 = 32.0;

#[derive(Copy, Clone)]
pub(super) struct Form {
    bounds: RectF,
    row_height: f32,
}

impl Form {
    pub fn new(bounds: RectF) -> Self {
        Self {
            bounds,
            row_height: 44.0,
        }
    }

    pub fn with_row_height(mut self, height: f32) -> Self {
        self.row_height = height;
        self
    }

    pub fn row(self, index: usize, height: f32) -> RectF {
        let y = self.bounds.y + index as f32 * self.row_height + (self.row_height - height) / 2.0;
        RectF::new(self.bounds.x, y, self.bounds.w, height)
    }

    pub fn field(self, index: usize, height: f32) -> RectF {
        let row = self.row(index, height);
        let split = row.w * 0.45;
        RectF::new(row.x + split, row.y, row.w - split, height)
    }

    pub(super) fn label_box(self, index: usize) -> RectF {
        let row = self.row(index, CONTROL_HEIGHT);
        RectF::new(row.x, row.y, (row.w * 0.45 - spacing::MD).max(0.0), row.h)
    }

    pub fn label(self, p: &mut dyn Painter, index: usize, label: &str, color: Color) {
        wrapped_line(p, self.label_box(index), label, color);
    }

    pub fn value(
        self,
        p: &mut dyn Painter,
        index: usize,
        label: &str,
        value: &str,
        color: Color,
        secondary: Color,
    ) {
        let bounds = self.label_box(index);
        let width = bounds.w.min(54.0);
        let name = RectF::new(
            bounds.x,
            bounds.y,
            (bounds.w - width - spacing::XS).max(0.0),
            bounds.h,
        );
        let value_bounds = RectF::new(bounds.right() - width, bounds.y, width, bounds.h);
        wrapped_line(p, name, label, color);
        p.draw_text(
            value,
            centered_line(value_bounds),
            &body_style(secondary, TextAlign::Right),
        );
    }
}

pub(super) fn wrapped_line(p: &mut dyn Painter, bounds: RectF, text: &str, color: Color) {
    if bounds.w <= 0.0 || bounds.h <= 0.0 {
        return;
    }
    let style = crate::TextStyle {
        wrap: true,
        ..body_style(color, TextAlign::Left)
    };
    let (_, height) = p.measure_text(text, bounds.w, &style);
    let height = height.min(bounds.h);
    let y = bounds.y + (bounds.h - height) / 2.0;
    p.draw_text(text, RectF::new(bounds.x, y, bounds.w, height), &style);
}

pub(super) fn line(p: &mut dyn Painter, bounds: RectF, text: &str, color: Color) {
    p.draw_text(
        text,
        centered_line(bounds),
        &body_style(color, TextAlign::Left),
    );
}

pub(super) fn fields<'a, const N: usize>(
    items: &mut Vec<UiItem<'a>>,
    page: Page,
    nodes: [&'a mut dyn UiNode; N],
) {
    items.extend(
        nodes
            .into_iter()
            .enumerate()
            .map(|(index, node)| UiItem::new(page.field_id(index), node)),
    );
}

pub(super) fn dropdown<T: PartialEq>(choices: &[(T, &str)], current: T) -> Dropdown {
    let selected = choices.iter().position(|(value, _)| *value == current);
    Dropdown::new(
        choices.iter().map(|(_, label)| (*label).into()).collect(),
        selected,
    )
}

pub(super) fn take_choice<T: Copy>(control: &mut Dropdown, choices: &[(T, &str)]) -> Option<T> {
    control
        .take_change()
        .and_then(|index| choices.get(index).map(|(value, _)| *value))
}

pub(super) fn assign<T: PartialEq>(target: &mut T, input: Option<T>) -> bool {
    let Some(input) = input.filter(|input| *target != *input) else {
        return false;
    };
    *target = input;
    true
}
