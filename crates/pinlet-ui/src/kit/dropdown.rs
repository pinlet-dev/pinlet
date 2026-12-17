use pinlet_core::i18n::ResolvedLanguage;

use super::{
    visual::{body_style, centered_line, control_width, paint_frame, CONTROL_HEIGHT},
    InputResult, List, UiNode, VisualState,
};
use crate::{
    input::{Key, NamedKey},
    theme::spacing,
    Brush, Painter, PointF, RectF, TextAlign, Theme, UiCursor, UiInput,
};

pub struct Dropdown {
    bounds: RectF,
    viewport: Option<RectF>,
    options: List,
    selected: Option<usize>,
    changed: Option<usize>,
    open: bool,
    header_pressed: bool,
    placeholder: &'static str,
}

impl Dropdown {
    pub fn new(labels: Vec<String>, selected: Option<usize>) -> Self {
        let options = List::new(labels);
        let selected = selected.filter(|&index| index < options.len());
        Self {
            bounds: RectF::default(),
            viewport: None,
            options,
            selected,
            changed: None,
            open: false,
            header_pressed: false,
            placeholder: ResolvedLanguage::EnUs.strings().select_option,
        }
    }

    #[allow(dead_code)]
    pub(crate) fn relabel(&mut self, labels: impl IntoIterator<Item = impl AsRef<str>>) {
        self.options.relabel(labels);
    }

    pub(crate) fn set_placeholder(&mut self, text: &'static str) {
        self.placeholder = text;
    }

    pub(crate) fn sync_selected(&mut self, index: usize) {
        self.selected = Some(index).filter(|&index| index < self.options.len());
        self.changed = None;
    }

    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    pub fn take_change(&mut self) -> Option<usize> {
        self.changed.take()
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Constrains the popup to the surface, allowing it to open upward when needed.
    pub fn set_viewport(&mut self, viewport: RectF) {
        self.viewport = Some(viewport);
        self.layout_popup();
    }

    fn layout_popup(&mut self) {
        let mut height = self.options.preferred_height();
        let mut width = self.bounds.w;
        let mut x = self.bounds.x;
        let mut y = self.bounds.bottom() + spacing::XS;
        if let Some(viewport) = self.viewport {
            let above = (self.bounds.y - spacing::XS - viewport.y).max(0.0);
            let below = (viewport.bottom() - y).max(0.0);
            width = width.min(viewport.w);
            x = x.clamp(viewport.x, viewport.right() - width);
            if below < height && above > below {
                height = height.min(above);
                y = self.bounds.y - spacing::XS - height;
            } else {
                height = height.min(below);
            }
            y = y.clamp(viewport.y, viewport.bottom() - height);
        }
        self.options.layout(RectF::new(x, y, width, height));
    }

    fn open(&mut self, backwards: bool) -> InputResult {
        if !self.focusable() {
            return InputResult::Ignored;
        }
        self.open = true;
        self.layout_popup();
        let initial = if backwards { self.options.len() - 1 } else { 0 };
        self.options.set_selected(self.selected.or(Some(initial)));
        InputResult::Redraw
    }

    fn close(&mut self) -> InputResult {
        self.header_pressed = false;
        self.options.handle_input(UiInput::PointerCancel);
        self.options.handle_input(UiInput::PointerLeave);
        if std::mem::take(&mut self.open) {
            InputResult::Redraw
        } else {
            InputResult::Ignored
        }
    }

    fn option_input(&mut self, input: UiInput) -> InputResult {
        let result = self.options.handle_input(input);
        if let Some(index) = self.options.take_activated() {
            if self.selected != Some(index) {
                self.selected = Some(index);
                self.changed = Some(index);
            }
            return self.close();
        }
        result
    }
}

impl UiNode for Dropdown {
    fn measure(&self, p: &mut dyn Painter, max_width: f32) -> (f32, f32) {
        let chevron = spacing::XL;
        let available = (max_width - chevron).max(0.0);
        let hint = control_width(p, self.placeholder, available);
        let (option, _) = self.options.measure(p, available);
        ((hint.max(option) + chevron).min(max_width), CONTROL_HEIGHT)
    }

    fn layout(&mut self, bounds: RectF) {
        self.bounds = bounds;
        self.layout_popup();
    }

    fn bounds(&self) -> RectF {
        self.bounds
    }

    fn paint(&self, p: &mut dyn Painter, theme: &Theme, visual: VisualState) {
        paint_frame(p, self.bounds, theme, visual);
        let inner = self.bounds.inset(spacing::SM);
        let chevron = spacing::MD.min(inner.w);
        let label = centered_line(RectF::new(
            inner.x,
            self.bounds.y,
            (inner.w - chevron - spacing::XS).max(0.0),
            self.bounds.h,
        ));
        let text = self
            .selected
            .and_then(|index| self.options.label(index))
            .unwrap_or(self.placeholder);
        p.draw_text(text, label, &body_style(theme.text, TextAlign::Left));
        let x = inner.right() - chevron / 2.0;
        let y = inner.y + inner.h / 2.0;
        let half = (chevron / 2.0).min(spacing::XS);
        let dy = if self.open { -half / 2.0 } else { half / 2.0 };
        let tip = PointF::new(x, y + dy);
        let color = Brush::Solid(theme.secondary_text);
        p.stroke_line(PointF::new(x - half, y - dy), tip, 1.5, &color);
        p.stroke_line(tip, PointF::new(x + half, y - dy), 1.5, &color);
    }

    fn focusable(&self) -> bool {
        self.options.len() > 0
    }

    fn cursor(&self) -> UiCursor {
        UiCursor::Hand
    }

    fn overlay_bounds(&self) -> Option<RectF> {
        self.open.then(|| self.options.bounds())
    }

    fn paint_overlay(&self, p: &mut dyn Painter, theme: &Theme) {
        if self.open {
            self.options.paint(p, theme, VisualState::default());
        }
    }

    fn handle_input(&mut self, input: UiInput) -> InputResult {
        match input {
            UiInput::FocusLost => self.close(),
            UiInput::PointerCancel => {
                self.header_pressed = false;
                self.option_input(input)
            }
            UiInput::PointerDown(point) if self.bounds.contains(point) => {
                self.header_pressed = true;
                InputResult::Handled
            }
            UiInput::PointerUp(point) if std::mem::take(&mut self.header_pressed) => {
                if !self.bounds.contains(point) {
                    InputResult::Handled
                } else if self.open {
                    self.close()
                } else {
                    self.open(false)
                }
            }
            UiInput::Wheel { position, .. } => {
                if self
                    .overlay_bounds()
                    .is_some_and(|bounds| bounds.contains(position))
                {
                    self.option_input(input)
                } else {
                    InputResult::Ignored
                }
            }
            UiInput::KeyDown {
                key: Key::Named(NamedKey::Escape),
                modifiers,
                ..
            } if self.open && modifiers.is_empty() => self.close(),
            UiInput::KeyDown {
                key: Key::Named(key @ (NamedKey::Down | NamedKey::Up)),
                modifiers,
                ..
            } if !self.open && modifiers.is_empty() => self.open(key == NamedKey::Up),
            _ if !self.open && input.activation() => self.open(false),
            _ if self.open => self.option_input(input),
            _ => InputResult::Ignored,
        }
    }
}
