use super::{
    visual::{body_style, centered_line, control_width, focus_ring, paint_frame, CONTROL_HEIGHT},
    InputResult, Scroll, UiNode, VisualState,
};
use crate::{
    input::{Key, NamedKey},
    theme::{radius, spacing},
    Brush, Painter, PointF, RectF, TextAlign, Theme, UiCursor, UiInput,
};

const PREFERRED_ROWS: usize = 6;

/// A single-selection list. Arrow keys select and reveal rows. Click, Space or Enter
/// activate a row, which can be consumed with `take_activated`.
pub struct List {
    labels: Vec<String>,
    selected: Option<usize>,
    activated: Option<usize>,
    pressed_row: Option<usize>,
    hovered_row: Option<usize>,
    scroll: Scroll,
}

impl List {
    pub fn new(labels: Vec<String>) -> Self {
        let scroll = Scroll::new(labels.len() as f32 * CONTROL_HEIGHT);
        Self {
            labels,
            selected: None,
            activated: None,
            pressed_row: None,
            hovered_row: None,
            scroll,
        }
    }

    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    pub fn set_selected(&mut self, selection: Option<usize>) {
        self.selected = selection.filter(|&index| index < self.labels.len());
        if let Some(index) = self.selected {
            self.scroll
                .reveal(index as f32 * CONTROL_HEIGHT, CONTROL_HEIGHT);
        }
    }

    pub fn take_activated(&mut self) -> Option<usize> {
        self.activated.take()
    }

    #[allow(dead_code)]
    pub(super) fn relabel(&mut self, labels: impl IntoIterator<Item = impl AsRef<str>>) {
        for (current, label) in self.labels.iter_mut().zip(labels) {
            label.as_ref().clone_into(current);
        }
    }

    pub(super) fn label(&self, index: usize) -> Option<&str> {
        self.labels.get(index).map(String::as_str)
    }

    pub(super) fn len(&self) -> usize {
        self.labels.len()
    }

    pub(super) fn preferred_height(&self) -> f32 {
        self.len().min(PREFERRED_ROWS) as f32 * CONTROL_HEIGHT
    }

    fn row_at(&self, point: PointF) -> Option<usize> {
        let bounds = self.scroll.bounds();
        if !bounds.contains(point) {
            return None;
        }
        let index = ((point.y - bounds.y + self.scroll.offset()) / CONTROL_HEIGHT) as usize;
        (index < self.len()).then_some(index)
    }

    fn hover_row(&mut self, row: Option<usize>) -> InputResult {
        if self.hovered_row == row {
            return InputResult::Ignored;
        }
        self.hovered_row = row;
        InputResult::Redraw
    }

    fn activate(&mut self, row: usize) -> InputResult {
        self.set_selected(Some(row));
        self.activated = Some(row);
        InputResult::Redraw
    }

    fn navigate(&mut self, key: NamedKey) -> InputResult {
        let Some(last) = self.len().checked_sub(1) else {
            return InputResult::Ignored;
        };
        let page = ((self.bounds().h / CONTROL_HEIGHT) as usize).max(1);
        let index = match key {
            NamedKey::Up => self.selected.map_or(last, |index| index.saturating_sub(1)),
            NamedKey::Down => self.selected.map_or(0, |index| (index + 1).min(last)),
            NamedKey::PageUp => self.selected.unwrap_or(last).saturating_sub(page),
            NamedKey::PageDown => self.selected.unwrap_or(0).saturating_add(page).min(last),
            NamedKey::Home => 0,
            NamedKey::End => last,
            _ => return InputResult::Ignored,
        };
        let previous = (self.selected, self.scroll.offset());
        self.set_selected(Some(index));
        if self.scroll.offset() != previous.1 {
            self.hovered_row = None;
        }
        if (self.selected, self.scroll.offset()) == previous {
            InputResult::Handled
        } else {
            InputResult::Redraw
        }
    }
}

impl UiNode for List {
    fn measure(&self, p: &mut dyn Painter, max_width: f32) -> (f32, f32) {
        let width = self.labels.iter().fold(0.0_f32, |width, label| {
            width.max(control_width(p, label, max_width))
        });
        (width, self.preferred_height())
    }

    fn layout(&mut self, bounds: RectF) {
        let resized = self.bounds().h != bounds.h;
        self.scroll.layout(bounds);
        if resized {
            self.set_selected(self.selected);
        }
    }

    fn bounds(&self) -> RectF {
        self.scroll.bounds()
    }

    fn paint(&self, p: &mut dyn Painter, theme: &Theme, visual: VisualState) {
        paint_frame(
            p,
            self.bounds(),
            theme,
            VisualState {
                focus: 0.0,
                ..visual
            },
        );
        self.scroll.paint_content(p, |p, content| {
            let offset = self.scroll.offset();
            let start = (offset / CONTROL_HEIGHT) as usize;
            let end = ((offset + self.bounds().h) / CONTROL_HEIGHT).ceil() as usize;
            let scrollbar = if self.scroll.max_offset() > 0.0 {
                spacing::SM
            } else {
                0.0
            };
            let style = body_style(theme.text, TextAlign::Left);
            for (index, label) in self.labels.iter().enumerate().take(end).skip(start) {
                let row = RectF::new(
                    content.x,
                    content.y + index as f32 * CONTROL_HEIGHT,
                    (content.w - scrollbar).max(0.0),
                    CONTROL_HEIGHT,
                )
                .inset(spacing::XS);
                let fill = if self.selected == Some(index) || self.pressed_row == Some(index) {
                    Some(theme.pressed)
                } else if self.hovered_row == Some(index) {
                    Some(theme.hover)
                } else {
                    None
                };
                if let Some(color) = fill {
                    p.fill_rounded_rect(row, radius::XS, &Brush::Solid(color));
                }
                p.draw_text(label, centered_line(row.inset(spacing::XS)), &style);
            }
        });
        self.scroll.paint(
            p,
            theme,
            VisualState {
                focus: 0.0,
                ..visual
            },
        );
        focus_ring(p, self.bounds(), theme, visual.focus);
    }

    fn focusable(&self) -> bool {
        !self.labels.is_empty()
    }

    fn cursor(&self) -> UiCursor {
        UiCursor::Hand
    }

    fn handle_input(&mut self, input: UiInput) -> InputResult {
        match input {
            UiInput::PointerMove(point) => self.hover_row(self.row_at(point)),
            UiInput::PointerLeave => self.hover_row(None),
            UiInput::PointerDown(point) => {
                self.pressed_row = self.row_at(point);
                InputResult::Redraw
            }
            UiInput::PointerUp(point) => {
                let pressed = self.pressed_row.take();
                if let Some(index) = pressed.filter(|_| pressed == self.row_at(point)) {
                    return self.activate(index);
                }
                if pressed.is_some() {
                    InputResult::Redraw
                } else {
                    InputResult::Ignored
                }
            }
            UiInput::PointerCancel | UiInput::FocusLost => {
                if self.pressed_row.take().is_some() {
                    InputResult::Redraw
                } else {
                    InputResult::Ignored
                }
            }
            UiInput::Wheel { position, .. } => {
                let changed = self.scroll.handle_input(input);
                if changed.redraw() {
                    self.hover_row(self.row_at(position));
                }
                changed
            }
            _ if input.activation() && self.focusable() => {
                self.activate(self.selected.unwrap_or(0))
            }
            UiInput::KeyDown {
                key: Key::Named(key),
                modifiers,
                ..
            } if modifiers.is_empty() => self.navigate(key),
            _ => InputResult::Ignored,
        }
    }
}
