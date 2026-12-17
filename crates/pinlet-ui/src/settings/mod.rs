//! Platform-neutral settings surface and its immediately applied changes.

pub mod model;
mod nav;
mod pages;

use std::path::PathBuf;

use pinlet_core::{
    config::{AppConfig, ThemePref},
    controller::{CompanionState, HotkeyError, PlatformCapabilities, TrayCommand},
    hotkey::HotkeySpec,
    i18n::{AppLanguage, ResolvedLanguage},
    widget::WidgetState,
};

pub use model::{SettingsChange, WebRuntimeStatus, WidgetRow};
pub use nav::{TitleBarHit, TITLE_BAR_HEIGHT};

use model::Changes;
use nav::{Nav, Page, WindowLayout};
use pages::{
    help_tooltip::{hit_test_help_icon, paint_tooltip_card},
    PageContent, Pages,
};

use crate::{
    input::{Key, NamedKey},
    kit::{FocusManager, UiItem},
    Painter, PointF, Theme, UiInput, UiResponse,
};

pub struct SettingsUi {
    config: AppConfig,
    language: ResolvedLanguage,
    system_theme: Theme,
    translucent: bool,
    page: Page,
    nav: Nav,
    pages: Pages,
    focus: FocusManager,
    changes: Changes,
    now_ms: u64,
    last_layout: Option<WindowLayout>,
    hovered_help: Option<usize>,
    dirty: bool,
    close_requested: bool,
}

impl SettingsUi {
    /// `theme` is the system palette used whenever the preference is System.
    pub fn new(
        config: AppConfig,
        widgets: Vec<WidgetState>,
        theme: Theme,
        caps: &PlatformCapabilities,
    ) -> Self {
        let language = config.general.language.resolve(None);
        Self::new_localized(config, widgets, theme, caps, language)
    }

    pub fn new_localized(
        config: AppConfig,
        _widgets: Vec<WidgetState>,
        theme: Theme,
        caps: &PlatformCapabilities,
        language: ResolvedLanguage,
    ) -> Self {
        let config = config.validated();
        let strings = language.strings();
        let pages = Pages::new(&config, strings);
        Self {
            config,
            language,
            system_theme: theme,
            translucent: caps.system_backdrop_blur,
            page: Page::default(),
            nav: Nav::new(strings),
            pages,
            focus: FocusManager::default(),
            changes: Changes::default(),
            now_ms: 0,
            last_layout: None,
            hovered_help: None,
            dirty: false,
            close_requested: false,
        }
    }

    pub fn set_language(&mut self, preference: AppLanguage, language: ResolvedLanguage) -> bool {
        if self.config.general.language != preference {
            self.config.general.language = preference;
            self.pages.general.sync_language(preference);
            self.dirty = true;
        }
        if self.language == language {
            return false;
        }
        self.language = language;
        let strings = language.strings();
        self.nav.set_strings(strings);
        self.pages.set_strings(strings);
        self.hovered_help = None;
        self.dirty = true;
        true
    }

    pub fn set_widgets(&mut self, _widgets: Vec<WidgetState>) {}

    /// Updates the capture preferences page when the system authorization probe finishes.
    pub fn set_window_capture_available(&mut self, _available: bool) {}

    pub fn set_web_runtime(&mut self, _runtime: WebRuntimeStatus) {}

    pub fn set_companion_state(&mut self, _state: CompanionState) {}

    pub fn set_hotkey_probe_result(&mut self, spec: HotkeySpec, ok: Result<(), HotkeyError>) {
        let applied =
            self.pages
                .hotkeys
                .receive_probe(spec, ok, &mut self.config, &mut self.changes);
        self.dirty |= applied && self.page == Page::Hotkeys;
    }

    pub fn set_save_dir(&mut self, dir: PathBuf) {
        if self.config.export.save_dir.as_ref() != Some(&dir) {
            self.config.export.save_dir = Some(dir);
            self.changes
                .settings
                .push(SettingsChange::Config(Box::new(self.config.clone())));
            self.dirty |= self.page == Page::Export;
        }
    }

    pub fn set_recording_dir(&mut self, dir: PathBuf) {
        if self.config.recording.save_dir.as_ref() != Some(&dir) {
            self.config.recording.save_dir = Some(dir);
            self.changes
                .settings
                .push(SettingsChange::Config(Box::new(self.config.clone())));
            self.dirty |= self.page == Page::Export;
        }
    }

    pub fn config(&self) -> &AppConfig {
        &self.config
    }

    pub fn handle_input(&mut self, input: UiInput, size_dip: (f32, f32)) -> UiResponse {
        let layout = WindowLayout::new(size_dip);
        let mut redraw =
            (self.last_layout.replace(layout) != Some(layout)) | std::mem::take(&mut self.dirty);
        self.nav.layout(layout);
        let focused = self.focus.focused();
        let escape = matches!(input, UiInput::KeyDown {
            key: Key::Named(NamedKey::Escape), modifiers, repeat: false,
        } if modifiers.is_empty());
        let capture_escape =
            escape && self.page == Page::Hotkeys && self.pages.hotkeys.captures_escape(focused);
        let content = self.pages.content(self.page);
        content.layout(layout.body);
        let (mut response, popup_escape, has_open_overlay) = {
            let mut items = collect_items(&mut self.nav, content, layout, false);
            let popup_escape = escape
                && items
                    .iter()
                    .any(|item| Some(item.id) == focused && item.node.overlay_bounds().is_some());
            let response = self.focus.handle_input(&mut items, input, self.now_ms);
            let after_focused = self.focus.focused();
            let has_open_overlay = items
                .iter()
                .any(|item| Some(item.id) == after_focused && item.node.overlay_bounds().is_some());
            (response, popup_escape, has_open_overlay)
        };
        let next_help = if has_open_overlay || self.focus.pointer_capture().is_some() {
            None
        } else {
            match input {
                UiInput::PointerMove(point)
                | UiInput::Wheel {
                    position: point, ..
                } => content
                    .help_slots()
                    .iter()
                    .position(|slot| hit_test_help_icon(slot.icon_rect(), point)),
                UiInput::PointerLeave | UiInput::PointerCancel | UiInput::FocusLost => None,
                _ => self.hovered_help,
            }
        };
        if self.hovered_help != next_help {
            self.hovered_help = next_help;
            redraw = true;
        }
        if content.collect(&mut self.config, &mut self.changes) {
            self.changes
                .settings
                .push(SettingsChange::Config(Box::new(self.config.clone())));
            redraw = true;
        }
        let revealed =
            matches!(input, UiInput::KeyDown { .. }) && content.reveal_focus(self.focus.focused());
        if revealed {
            content.layout(layout.body);
            let mut items = collect_items(&mut self.nav, content, layout, false);
            let hover = self.focus.refresh_hover(&mut items);
            response.cursor = hover.cursor;
            redraw |= revealed | hover.redraw;
        }
        self.close_requested |=
            self.nav.take_close() || (escape && !capture_escape && !popup_escape);
        if self.close_requested && self.hovered_help.take().is_some() {
            redraw = true;
        }
        if let Some(page) = self.nav.take_page().filter(|page| *page != self.page) {
            self.page = page;
            self.hovered_help = None;
            redraw = true;
        }
        response.redraw |= redraw;
        response
    }

    pub fn paint(&mut self, p: &mut dyn Painter, size_dip: (f32, f32)) {
        let layout = WindowLayout::new(size_dip);
        self.last_layout = Some(layout);
        self.dirty = false;
        let theme = self.theme();
        self.nav.layout(layout);
        self.nav
            .paint(p, layout, self.page, &theme, self.translucent);
        let content = self.pages.content(self.page);
        content.layout(layout.body);
        content.paint(p, &theme, layout.body, &self.config, self.hovered_help);
        let active_tooltip = self
            .hovered_help
            .and_then(|index| content.help_slots().get(index))
            .map(|slot| slot.target());
        let items = collect_items(&mut self.nav, content, layout, true);
        self.focus.paint(&items, p, &theme);
        if let Some(target) = active_tooltip {
            paint_tooltip_card(p, target, layout.window, &theme);
        }
    }

    pub fn take_changes(&mut self) -> Vec<SettingsChange> {
        std::mem::take(&mut self.changes.settings)
    }

    /// Drains single-widget visibility commands using the controller's existing tray action.
    pub fn take_visibility_actions(&mut self) -> Vec<TrayCommand> {
        std::mem::take(&mut self.changes.visibility)
    }

    pub fn title_bar_hit_test(&self, point: PointF, size_dip: (f32, f32)) -> Option<TitleBarHit> {
        WindowLayout::new(size_dip).title_bar_hit(point)
    }

    pub fn take_close_requested(&mut self) -> bool {
        std::mem::take(&mut self.close_requested)
    }

    pub fn show_about(&mut self) {
        if let Some(layout) = self.last_layout {
            self.handle_input(UiInput::FocusLost, (layout.window.w, layout.window.h));
        }
        self.hovered_help = None;
        self.page = Page::About;
        self.dirty = true;
    }

    pub fn take_repository_link(&mut self) -> Option<&'static str> {
        self.changes.repository.take()
    }

    pub fn sync_autostart(&mut self, enabled: bool) {
        if enabled != self.config.general.autostart {
            self.config.general.autostart = enabled;
            self.pages.general.sync_autostart(enabled);
            self.dirty |= self.page == Page::General;
        }
    }

    pub fn has_pointer_capture(&self) -> bool {
        self.focus.pointer_capture().is_some()
    }

    pub fn is_animating(&self) -> bool {
        self.focus.is_animating()
    }

    pub fn set_system_theme(&mut self, theme: Theme) {
        if self.system_theme != theme {
            self.system_theme = theme;
            self.dirty |= self.config.appearance.theme == ThemePref::System;
        }
    }

    pub fn theme(&self) -> Theme {
        match self.config.appearance.theme {
            ThemePref::System => self.system_theme,
            ThemePref::Light => Theme::light(),
            ThemePref::Dark => Theme::dark(),
        }
    }

    pub fn is_editing_hotkey(&self) -> bool {
        self.page == Page::Hotkeys && self.pages.hotkeys.captures_escape(self.focus.focused())
    }

    pub fn finish_animations(&mut self) -> bool {
        self.focus.finish_animations()
    }

    /// Used when the native material probe falls back to the solid surface.
    pub fn set_backdrop_blur(&mut self, enabled: bool) {
        self.dirty |= self.translucent != enabled;
        self.translucent = enabled;
    }

    /// Supplies elapsed time from the host and reports whether a paint is due.
    pub fn tick(&mut self, now_ms: u64) -> bool {
        self.now_ms = self.now_ms.max(now_ms);
        self.focus.tick(self.now_ms) | std::mem::take(&mut self.dirty)
    }
}

fn collect_items<'a>(
    nav: &'a mut Nav,
    content: &'a mut dyn PageContent,
    layout: WindowLayout,
    visible_only: bool,
) -> Vec<UiItem<'a>> {
    let mut items = Vec::new();
    nav.items(&mut items, layout.window);
    content.items(&mut items, visible_only);
    items
}

#[cfg(test)]
mod tests;
