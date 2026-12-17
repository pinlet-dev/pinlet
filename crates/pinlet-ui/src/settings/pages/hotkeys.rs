use pinlet_core::{
    config::{AppConfig, HotkeyConfig},
    controller::HotkeyError,
    hotkey::HotkeySpec,
    i18n::I18nStrings,
};

use super::{form::Form, help_tooltip::HelpSlot, Changes, Page, PageContent};
use crate::{
    kit::{HotkeyCapture, HotkeyProbe, HotkeyStatus, NodeId, UiItem, UiNode},
    settings::SettingsChange,
    Painter, RectF, Theme,
};

const ROW_HEIGHT: f32 = 60.0;
const CAPTURE_HEIGHT: f32 = 48.0;

pub(in crate::settings) struct Hotkeys {
    fields: [HotkeyCapture; 3],
    help_slots: [HelpSlot; 3],
    pending: Vec<(usize, HotkeyProbe)>,
}

impl Hotkeys {
    pub fn new(config: &HotkeyConfig, s: &'static I18nStrings) -> Self {
        let current = bindings(config);
        let defaults = bindings(&HotkeyConfig::default());
        let fields = std::array::from_fn(|index| {
            let mut capture = HotkeyCapture::new(current[index], defaults[index]);
            capture.set_strings(s);
            capture
        });
        Self {
            fields,
            help_slots: [
                HelpSlot::new(s.hotkey_capture_region, s.tooltip_hotkey_capture),
                HelpSlot::new(s.hotkey_realtime_capture, s.tooltip_hotkey_widget),
                HelpSlot::new(s.hotkey_screen_annotate, s.tooltip_hotkey_annotate),
            ],
            pending: Vec::new(),
        }
    }

    pub fn set_strings(&mut self, s: &'static I18nStrings) {
        self.help_slots[0].set_copy(s.hotkey_capture_region, s.tooltip_hotkey_capture);
        self.help_slots[1].set_copy(s.hotkey_realtime_capture, s.tooltip_hotkey_widget);
        self.help_slots[2].set_copy(s.hotkey_screen_annotate, s.tooltip_hotkey_annotate);
        for field in &mut self.fields {
            field.set_strings(s);
        }
    }

    pub fn captures_escape(&self, focused: Option<NodeId>) -> bool {
        self.fields.iter().enumerate().any(|(index, field)| {
            focused == Some(Page::Hotkeys.field_id(index))
                && matches!(
                    field.status(),
                    HotkeyStatus::Recording | HotkeyStatus::Invalid | HotkeyStatus::Checking(_)
                )
        })
    }

    pub fn receive_probe(
        &mut self,
        spec: HotkeySpec,
        result: Result<(), HotkeyError>,
        config: &mut AppConfig,
        changes: &mut Changes,
    ) -> bool {
        let Some(slot) = self
            .pending
            .iter()
            .position(|(_, probe)| probe.spec == spec)
        else {
            return false;
        };
        let (index, probe) = self.pending.swap_remove(slot);
        let field = &mut self.fields[index];
        field.set_probe_result(probe, result);
        if let Some(value) = field.take_change() {
            let hotkeys = &mut config.hotkeys;
            let values = [
                &mut hotkeys.begin_selection,
                &mut hotkeys.begin_web_selection,
                &mut hotkeys.begin_screen_annotate,
            ];
            *values[index] = value;
            changes
                .settings
                .push(SettingsChange::Config(Box::new(config.clone())));
        }
        self.request_probes(&config.hotkeys, changes);
        true
    }

    fn request_probes(&mut self, config: &HotkeyConfig, changes: &mut Changes) {
        let active_bindings = bindings(config);
        for (index, field) in self.fields.iter_mut().enumerate() {
            let HotkeyStatus::Checking(candidate) = *field.status() else {
                continue;
            };
            if self
                .pending
                .iter()
                .any(|(_, probe)| probe.spec == candidate.spec)
            {
                continue;
            }
            let Some(probe) = field.take_probe() else {
                continue;
            };
            let duplicate = active_bindings
                .iter()
                .enumerate()
                .any(|(owner, binding)| owner != index && *binding == probe.spec);
            if duplicate {
                field.set_probe_result(probe, Err(HotkeyError::Conflict));
            } else {
                self.pending.push((index, probe));
                changes
                    .settings
                    .push(SettingsChange::ProbeHotkey(probe.spec));
            }
        }
    }
}

impl PageContent for Hotkeys {
    fn layout(&mut self, body: RectF) {
        let form = Form::new(body).with_row_height(ROW_HEIGHT);
        for (index, field) in self.fields.iter_mut().enumerate() {
            field.layout(form.field(index, CAPTURE_HEIGHT));
            self.help_slots[index].layout(form.label_box(index));
        }
    }

    fn items<'a>(&'a mut self, items: &mut Vec<UiItem<'a>>, _visible_only: bool) {
        items.extend(
            self.fields
                .iter_mut()
                .enumerate()
                .map(|(index, field)| UiItem::new(Page::Hotkeys.field_id(index), field)),
        );
    }

    fn help_slots(&self) -> &[HelpSlot] {
        &self.help_slots
    }

    fn paint(
        &mut self,
        p: &mut dyn Painter,
        theme: &Theme,
        _body: RectF,
        _config: &AppConfig,
        hovered_help: Option<usize>,
    ) {
        for (index, slot) in self.help_slots.iter_mut().enumerate() {
            slot.paint_label_and_icon(p, theme, hovered_help == Some(index));
        }
    }

    fn collect(&mut self, config: &mut AppConfig, changes: &mut Changes) -> bool {
        self.request_probes(&config.hotkeys, changes);
        false
    }
}

fn bindings(config: &HotkeyConfig) -> [HotkeySpec; 3] {
    [
        config.begin_selection,
        config.begin_web_selection,
        config.begin_screen_annotate,
    ]
}
