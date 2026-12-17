use pinlet_core::{
    config::{AppConfig, OcrHoldModifier, WidgetLauncherStyle},
    i18n::{AppLanguage, I18nStrings},
};

use super::{
    form::{assign, dropdown, fields, take_choice, wrapped_line, Form, CONTROL_HEIGHT},
    help_tooltip::HelpSlot,
    launcher_cards::LauncherStyleCard,
    segmented::Segmented,
    Changes, Page, PageContent,
};
use crate::{
    kit::{Dropdown, Toggle, UiItem, UiNode},
    settings::SettingsChange,
    theme::spacing,
    Painter, RectF, TextAlign, TextStyle, Theme,
};

const ROW_HEIGHT: f32 = 34.0;
const OCR_MODIFIER_ROW: usize = 1;
const AUTOSTART_ROW: usize = 2;
const DEFAULT_TOPMOST_ROW: usize = 3;
const CAPTURE_ROW: usize = 4;
const CAPTURE_HINT_HEIGHT: f32 = 24.0;
const LAUNCHER_HEADING_HEIGHT: f32 = 18.0;

fn languages() -> [(AppLanguage, &'static str); 9] {
    AppLanguage::ALL.map(|language| (language, language.display_name()))
}

pub(in crate::settings) struct General {
    language: Dropdown,
    ocr_hold_modifier: Segmented,
    autostart: Toggle,
    default_always_on_top: Toggle,
    capture_exclusion: Toggle,
    compact_card: LauncherStyleCard,
    workspace_card: LauncherStyleCard,
    help_slots: [HelpSlot; 1],
    strings: &'static I18nStrings,
}

impl General {
    pub fn sync_autostart(&mut self, enabled: bool) {
        self.autostart.sync_value(enabled);
    }

    pub fn new(config: &AppConfig, s: &'static I18nStrings) -> Self {
        let style = config.general.widget_launcher_style;
        let mut page = Self {
            language: dropdown(&languages(), config.general.language),
            ocr_hold_modifier: Segmented::new(
                ["Alt", "Shift"],
                config.general.ocr_hold_modifier == OcrHoldModifier::Shift,
            ),
            autostart: Toggle::new(s.launch_at_login, config.general.autostart),
            default_always_on_top: Toggle::new(
                s.default_always_on_top,
                config.general.default_always_on_top,
            ),
            capture_exclusion: Toggle::new(
                s.exclude_from_capture,
                config.general.exclude_from_capture,
            ),
            compact_card: LauncherStyleCard::new(
                WidgetLauncherStyle::CompactBar,
                style == WidgetLauncherStyle::CompactBar,
                s.launcher_style_compact_title,
                s.launcher_style_compact_desc,
            ),
            workspace_card: LauncherStyleCard::new(
                WidgetLauncherStyle::FullWorkspace,
                style == WidgetLauncherStyle::FullWorkspace,
                s.launcher_style_workspace_title,
                s.launcher_style_workspace_desc,
            ),
            help_slots: [HelpSlot::new(s.ocr_hold_modifier, s.tooltip_ocr_hold_key)],
            strings: s,
        };
        page.set_strings(s);
        page
    }

    pub fn set_strings(&mut self, s: &'static I18nStrings) {
        self.strings = s;
        self.autostart.set_label(s.launch_at_login);
        self.default_always_on_top
            .set_label(s.default_always_on_top);
        self.capture_exclusion.set_label(s.exclude_from_capture);
        self.language.set_placeholder(s.select_option);
        self.compact_card.set_copy(
            s.launcher_style_compact_title,
            s.launcher_style_compact_desc,
        );
        self.workspace_card.set_copy(
            s.launcher_style_workspace_title,
            s.launcher_style_workspace_desc,
        );
        self.help_slots[0].set_copy(s.ocr_hold_modifier, s.tooltip_ocr_hold_key);
    }

    pub fn sync_language(&mut self, language: AppLanguage) {
        if let Some(index) = AppLanguage::ALL
            .iter()
            .position(|choice| *choice == language)
        {
            self.language.sync_selected(index);
        }
    }

    fn launcher_section_rects(body: RectF) -> (RectF, RectF, RectF, RectF) {
        let form = Form::new(body).with_row_height(ROW_HEIGHT);
        let hint_top = form.row(CAPTURE_ROW, CONTROL_HEIGHT).bottom() + 2.0;
        let hint_h = (body.bottom() - hint_top).clamp(0.0, CAPTURE_HINT_HEIGHT);
        let hint = RectF::new(body.x, hint_top, body.w, hint_h);

        let heading_top = hint.bottom() + 4.0;
        let heading = RectF::new(
            body.x,
            heading_top,
            body.w,
            (body.bottom() - heading_top).clamp(0.0, LAUNCHER_HEADING_HEIGHT),
        );

        let cards_top = heading.bottom() + spacing::XS;
        let card_h = (body.bottom() - cards_top).clamp(0.0, 178.0);
        let gap = spacing::MD;
        let card_w = ((body.w - gap) * 0.5).max(0.0);
        let left = RectF::new(body.x, cards_top, card_w, card_h);
        let right = RectF::new(body.x + card_w + gap, cards_top, card_w, card_h);
        (hint, heading, left, right)
    }
}

impl PageContent for General {
    fn layout(&mut self, body: RectF) {
        let form = Form::new(body).with_row_height(ROW_HEIGHT);
        self.language.layout(form.field(0, CONTROL_HEIGHT));
        self.language.set_viewport(body);
        self.ocr_hold_modifier
            .layout(form.field(OCR_MODIFIER_ROW, CONTROL_HEIGHT));
        self.help_slots[0].layout(form.label_box(OCR_MODIFIER_ROW));
        self.autostart
            .layout(form.row(AUTOSTART_ROW, CONTROL_HEIGHT));
        self.default_always_on_top
            .layout(form.row(DEFAULT_TOPMOST_ROW, CONTROL_HEIGHT));
        self.capture_exclusion
            .layout(form.row(CAPTURE_ROW, CONTROL_HEIGHT));
        let (_, _, left, right) = Self::launcher_section_rects(body);
        self.compact_card.layout(left);
        self.workspace_card.layout(right);
    }

    fn items<'a>(&'a mut self, items: &mut Vec<UiItem<'a>>, _visible_only: bool) {
        fields(
            items,
            Page::General,
            [
                &mut self.language,
                &mut self.ocr_hold_modifier,
                &mut self.autostart,
                &mut self.default_always_on_top,
                &mut self.capture_exclusion,
                &mut self.compact_card,
                &mut self.workspace_card,
            ],
        );
    }

    fn help_slots(&self) -> &[HelpSlot] {
        &self.help_slots
    }

    fn paint(
        &mut self,
        p: &mut dyn Painter,
        theme: &Theme,
        body: RectF,
        _config: &AppConfig,
        hovered_help: Option<usize>,
    ) {
        let form = Form::new(body).with_row_height(ROW_HEIGHT);
        let s = self.strings;
        form.label(p, 0, s.language, theme.text);
        self.help_slots[0].paint_label_and_icon(p, theme, hovered_help == Some(0));
        let (hint, heading, _, _) = Self::launcher_section_rects(body);
        wrapped_line(p, hint, s.exclude_from_capture_hint, theme.secondary_text);
        if heading.h >= 12.0 {
            p.draw_text(
                s.widget_launcher_style,
                heading,
                &TextStyle {
                    size_dip: 14.0,
                    weight: 600,
                    color: theme.text,
                    align: TextAlign::Left,
                    wrap: false,
                },
            );
        }
    }

    fn collect(&mut self, config: &mut AppConfig, changes: &mut Changes) -> bool {
        if let Some(language) = take_choice(&mut self.language, &languages()) {
            config.general.language = language;
            changes.settings.push(SettingsChange::SetLanguage(language));
        }
        if let Some(excluded) = self.capture_exclusion.take_change() {
            config.general.exclude_from_capture = excluded;
            changes
                .settings
                .push(SettingsChange::SetExcludeFromCapture(excluded));
        }
        let mut changed = assign(&mut config.general.autostart, self.autostart.take_change());
        changed |= assign(
            &mut config.general.ocr_hold_modifier,
            self.ocr_hold_modifier.take_change().map(|is_shift| {
                if is_shift {
                    OcrHoldModifier::Shift
                } else {
                    OcrHoldModifier::Alt
                }
            }),
        );
        changed |= assign(
            &mut config.general.default_always_on_top,
            self.default_always_on_top.take_change(),
        );
        let picked = if self.compact_card.take_clicked() {
            Some(self.compact_card.style())
        } else if self.workspace_card.take_clicked() {
            Some(self.workspace_card.style())
        } else {
            None
        };
        if let Some(style) = picked {
            self.compact_card
                .set_selected(style == WidgetLauncherStyle::CompactBar);
            self.workspace_card
                .set_selected(style == WidgetLauncherStyle::FullWorkspace);
            if config.general.widget_launcher_style != style {
                config.general.widget_launcher_style = style;
                changed = true;
            }
        }
        changed
    }
}
