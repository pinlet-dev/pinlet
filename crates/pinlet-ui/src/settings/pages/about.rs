use pinlet_core::{config::AppConfig, i18n::I18nStrings};

use super::{
    form::{fields, line, Form, CONTROL_HEIGHT},
    Changes, Page, PageContent,
};
use crate::{
    kit::{
        visual::{body_style, centered_line},
        Button, InputResult, UiItem, UiNode, VisualState,
    },
    Brush, Color, Painter, PointF, RectF, TextAlign, Theme, UiCursor, UiInput,
};

const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");

pub(super) struct About {
    url: Option<LinkText>,
    link: Option<Button>,
    strings: &'static I18nStrings,
}

impl About {
    pub fn new(s: &'static I18nStrings) -> Self {
        let has_repo = REPOSITORY.starts_with("https://") || REPOSITORY.starts_with("http://");
        Self {
            url: has_repo.then(|| LinkText::new(REPOSITORY)),
            link: has_repo.then(|| Button::new(s.open_repository)),
            strings: s,
        }
    }
    pub fn set_strings(&mut self, s: &'static I18nStrings) {
        self.strings = s;
        if let Some(link) = &mut self.link {
            link.set_label(s.open_repository);
        }
    }
}

impl PageContent for About {
    fn layout(&mut self, body: RectF) {
        let form = Form::new(body);
        if let Some(url) = &mut self.url {
            url.layout(form.row(3, CONTROL_HEIGHT));
        }
        if let Some(link) = &mut self.link {
            link.layout(form.field(4, CONTROL_HEIGHT));
        }
    }

    fn items<'a>(&'a mut self, items: &mut Vec<UiItem<'a>>, _visible_only: bool) {
        if let (Some(url), Some(link)) = (&mut self.url, &mut self.link) {
            fields(items, Page::About, [url, link]);
        }
    }

    fn paint(
        &mut self,
        p: &mut dyn Painter,
        theme: &Theme,
        body: RectF,
        _config: &AppConfig,
        _hovered_help: Option<usize>,
    ) {
        let s = self.strings;
        let form = Form::new(body);
        line(
            p,
            form.row(0, CONTROL_HEIGHT),
            concat!("Pinlet ", env!("CARGO_PKG_VERSION")),
            theme.text,
        );
        line(
            p,
            form.row(1, CONTROL_HEIGHT),
            env!("CARGO_PKG_LICENSE"),
            theme.text,
        );
        line(
            p,
            form.row(2, CONTROL_HEIGHT),
            s.source_repository,
            theme.text,
        );
        if self.url.is_none() {
            line(
                p,
                form.row(3, CONTROL_HEIGHT),
                s.repository_unavailable,
                theme.secondary_text,
            );
        }
        line(p, form.row(5, CONTROL_HEIGHT), s.privacy, theme.text);
    }

    fn collect(&mut self, _config: &mut AppConfig, changes: &mut Changes) -> bool {
        let url_clicked = self.url.as_mut().is_some_and(LinkText::take_clicked);
        let button_clicked = self.link.as_mut().is_some_and(Button::take_clicked);
        if url_clicked || button_clicked {
            changes.repository = Some(REPOSITORY);
        }
        false
    }
}

struct LinkText {
    text: &'static str,
    bounds: RectF,
    clicked: bool,
}

impl LinkText {
    fn new(text: &'static str) -> Self {
        Self {
            text,
            bounds: RectF::default(),
            clicked: false,
        }
    }

    fn take_clicked(&mut self) -> bool {
        std::mem::take(&mut self.clicked)
    }
}

impl UiNode for LinkText {
    fn measure(&self, p: &mut dyn Painter, max_width: f32) -> (f32, f32) {
        let style = body_style(Color::TRANSPARENT, TextAlign::Left);
        let (width, _) = p.measure_text(self.text, max_width, &style);
        (width.min(max_width), CONTROL_HEIGHT)
    }

    fn layout(&mut self, bounds: RectF) {
        self.bounds = bounds;
    }

    fn bounds(&self) -> RectF {
        self.bounds
    }

    fn paint(&self, p: &mut dyn Painter, theme: &Theme, visual: VisualState) {
        let style = body_style(theme.accent, TextAlign::Left);
        let text_rect = centered_line(self.bounds);
        p.draw_text(self.text, text_rect, &style);
        let emphasis = visual.hover.max(visual.focus);
        if emphasis > 0.0 {
            let (width, _) = p.measure_text(self.text, self.bounds.w, &style);
            let underline_w = width.min(self.bounds.w);
            if underline_w > 0.0 {
                let y = text_rect.bottom() - 1.0;
                p.stroke_line(
                    PointF::new(text_rect.x, y),
                    PointF::new(text_rect.x + underline_w, y),
                    1.0,
                    &Brush::Solid(theme.accent.with_opacity(emphasis)),
                );
            }
        }
        if visual.focus > 0.0 {
            p.stroke_rounded_rect(
                self.bounds.inset(1.0),
                theme.corner_radius,
                2.0,
                &Brush::Solid(theme.accent.with_opacity(visual.focus)),
            );
        }
    }

    fn focusable(&self) -> bool {
        true
    }

    fn cursor(&self) -> UiCursor {
        UiCursor::Hand
    }

    fn handle_input(&mut self, input: UiInput) -> InputResult {
        if matches!(input, UiInput::PointerDown(_)) {
            return InputResult::Handled;
        }
        if matches!(input, UiInput::PointerUp(_)) || input.activation() {
            self.clicked = true;
            return InputResult::Redraw;
        }
        InputResult::Ignored
    }
}
