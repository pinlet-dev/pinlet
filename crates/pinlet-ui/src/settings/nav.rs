use pinlet_core::i18n::I18nStrings;

use crate::{
    kit::{Button, NodeId, UiItem, UiNode},
    theme::{radius, spacing},
    Brush, Color, Painter, PointF, RectF, TextAlign, TextStyle, Theme,
};

/// Title region height in client-local DIPs.
pub const TITLE_BAR_HEIGHT: f32 = 44.0;
const SIDEBAR_WIDTH: f32 = 168.0;
const CLOSE: NodeId = NodeId(1);
const TAB_HEIGHT: f32 = 34.0;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum TitleBarHit {
    Drag,
    Close,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub(super) enum Page {
    #[default]
    General,
    Hotkeys,
    Export,
    About,
}

impl Page {
    const ALL: [Self; 4] = [Self::General, Self::Hotkeys, Self::Export, Self::About];

    pub fn label(self, s: &I18nStrings) -> &'static str {
        match self {
            Self::General => s.general,
            Self::Hotkeys => s.hotkeys,
            Self::Export => s.recording_export,
            Self::About => s.about,
        }
    }

    fn nav_id(self) -> NodeId {
        NodeId(10 + self as u64)
    }

    pub fn field_id(self, offset: usize) -> NodeId {
        NodeId(100 + self as u64 * 16 + offset as u64)
    }
}

#[derive(Copy, Clone, PartialEq)]
pub(super) struct WindowLayout {
    pub window: RectF,
    title: RectF,
    sidebar: RectF,
    pub heading: RectF,
    pub body: RectF,
}

impl WindowLayout {
    pub fn new((width, height): (f32, f32)) -> Self {
        let length = |value: f32| {
            if value.is_finite() {
                value.max(0.0)
            } else {
                0.0
            }
        };
        let (width, height) = (length(width), length(height));
        let title_h = height.min(TITLE_BAR_HEIGHT);
        let title = RectF::new(0.0, 0.0, width, title_h);
        let sidebar = RectF::new(
            0.0,
            title_h,
            SIDEBAR_WIDTH.min(width * 0.35),
            height - title_h,
        );
        let content =
            RectF::new(sidebar.w, title_h, width - sidebar.w, height - title_h).inset(spacing::XL);
        let heading_h = content.h.min(32.0);
        let heading = RectF::new(content.x, content.y, content.w, heading_h);
        let body = RectF::new(
            content.x,
            heading.bottom(),
            content.w,
            content.h - heading_h,
        );
        Self {
            window: RectF::new(0.0, 0.0, width, height),
            title,
            sidebar,
            heading,
            body,
        }
    }

    fn close(self) -> RectF {
        let title = self.title.inset(6.0);
        let width = 36.0_f32.min(title.w);
        RectF::new(title.right() - width, title.y, width, title.h)
    }

    pub fn title_bar_hit(self, point: PointF) -> Option<TitleBarHit> {
        if self.close().contains(point) {
            Some(TitleBarHit::Close)
        } else if self.title.contains(point) {
            Some(TitleBarHit::Drag)
        } else {
            None
        }
    }
}

pub(super) struct Nav {
    strings: &'static I18nStrings,
    tabs: [Button; Page::ALL.len()],
    close: Button,
}

impl Nav {
    pub fn new(s: &'static I18nStrings) -> Self {
        Self {
            strings: s,
            tabs: Page::ALL.map(|page| Button::new(page.label(s))),
            close: Button::new("×"),
        }
    }

    pub fn set_strings(&mut self, s: &'static I18nStrings) {
        self.strings = s;
        for (page, button) in Page::ALL.into_iter().zip(&mut self.tabs) {
            button.set_label(page.label(s));
        }
    }

    pub fn layout(&mut self, layout: WindowLayout) {
        let side = layout.sidebar.inset(spacing::MD);
        for (index, button) in self.tabs.iter_mut().enumerate() {
            let y = side.y + index as f32 * (TAB_HEIGHT + spacing::SM);
            button.layout(RectF::new(side.x, y, side.w, TAB_HEIGHT));
        }
        self.close.layout(layout.close());
    }

    pub fn items<'a>(&'a mut self, items: &mut Vec<UiItem<'a>>, window: RectF) {
        items.extend(
            Page::ALL
                .into_iter()
                .zip(&mut self.tabs)
                .map(|(page, tab)| UiItem::new(page.nav_id(), tab).clipped_to(window)),
        );
        items.push(UiItem::new(CLOSE, &mut self.close));
    }

    pub fn take_page(&mut self) -> Option<Page> {
        Page::ALL
            .into_iter()
            .zip(&mut self.tabs)
            .find_map(|(page, button)| button.take_clicked().then_some(page))
    }

    pub fn take_close(&mut self) -> bool {
        self.close.take_clicked()
    }

    pub fn paint(
        &self,
        p: &mut dyn Painter,
        layout: WindowLayout,
        page: Page,
        theme: &Theme,
        blur: bool,
    ) {
        p.clear(Color::TRANSPARENT);
        let alpha = if blur { 0.55 } else { 0.96 };
        p.fill_rounded_rect(
            layout.window,
            radius::SM,
            &Brush::Solid(theme.surface.with_opacity(alpha)),
        );
        if !blur {
            let stroke = 1.0 / p.dpi_scale().max(0.5);
            p.stroke_rounded_rect(
                layout.window.inset(stroke / 2.0),
                radius::SM,
                stroke,
                &Brush::Solid(theme.border),
            );
        }
        let title = TextStyle {
            size_dip: 16.0,
            weight: 600,
            color: theme.text,
            align: TextAlign::Left,
            wrap: false,
        };
        let title_h = 24.0_f32.min(layout.title.h);
        let title_bounds = RectF::new(
            spacing::LG.min(layout.close().x),
            (layout.title.h - title_h) / 2.0,
            (layout.close().x - 2.0 * spacing::LG).max(0.0),
            title_h,
        );
        p.draw_text(self.strings.settings_title, title_bounds, &title);
        p.draw_text(
            page.label(self.strings),
            layout.heading,
            &TextStyle {
                size_dip: 22.0,
                ..title
            },
        );
        let current = self.tabs[page as usize].bounds();
        p.fill_rounded_rect(
            RectF::new(
                spacing::XS,
                current.y + spacing::SM,
                3.0,
                current.h - 2.0 * spacing::SM,
            ),
            1.5,
            &Brush::Solid(theme.accent),
        );
    }
}
