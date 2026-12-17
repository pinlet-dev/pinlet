mod about;
mod export;
mod form;
mod general;
pub(super) mod help_tooltip;
mod hotkeys;
mod launcher_cards;
mod segmented;

use pinlet_core::{config::AppConfig, i18n::I18nStrings};

use super::{model::Changes, nav::Page};
use crate::{
    kit::{NodeId, UiItem},
    Painter, RectF, Theme,
};

use about::About;
use export::Export;
use general::General;
use help_tooltip::HelpSlot;
use hotkeys::Hotkeys;

pub(super) struct Pages {
    pub general: General,
    pub hotkeys: Hotkeys,
    export: Export,
    about: About,
}

impl Pages {
    pub fn set_strings(&mut self, s: &'static I18nStrings) {
        self.general.set_strings(s);
        self.hotkeys.set_strings(s);
        self.export.set_strings(s);
        self.about.set_strings(s);
    }

    pub fn new(config: &AppConfig, s: &'static I18nStrings) -> Self {
        Self {
            general: General::new(config, s),
            hotkeys: Hotkeys::new(&config.hotkeys, s),
            export: Export::new(config, s),
            about: About::new(s),
        }
    }

    pub fn content(&mut self, page: Page) -> &mut dyn PageContent {
        match page {
            Page::General => &mut self.general,
            Page::Hotkeys => &mut self.hotkeys,
            Page::Export => &mut self.export,
            Page::About => &mut self.about,
        }
    }
}

pub(super) trait PageContent {
    fn layout(&mut self, _body: RectF) {}

    fn items<'a>(&'a mut self, _items: &mut Vec<UiItem<'a>>, _visible_only: bool) {}

    fn help_slots(&self) -> &[HelpSlot] {
        &[]
    }

    fn paint(
        &mut self,
        p: &mut dyn Painter,
        theme: &Theme,
        body: RectF,
        config: &AppConfig,
        hovered_help: Option<usize>,
    );

    /// Drains control actions and reports edits to the shared configuration.
    fn collect(&mut self, _config: &mut AppConfig, _changes: &mut Changes) -> bool {
        false
    }

    fn reveal_focus(&mut self, _focused: Option<NodeId>) -> bool {
        false
    }
}
