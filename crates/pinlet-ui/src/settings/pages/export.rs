use std::borrow::Cow;

use pinlet_core::{
    config::{AppConfig, ImageFormat},
    i18n::I18nStrings,
    recording::RecordingFps,
};

use super::{
    form::{assign, fields, line, Form, CONTROL_HEIGHT},
    segmented::Segmented,
    Changes, Page, PageContent,
};
use crate::{
    kit::{Button, Slider, UiItem, UiNode},
    settings::SettingsChange,
    theme::spacing,
    Brush, Painter, RectF, Theme,
};

const ROW_HEIGHT: f32 = 42.0;

pub(super) struct Export {
    strings: &'static I18nStrings,
    pick_screenshot_dir: Button,
    open_screenshot_dir: Button,
    pick_recording_dir: Button,
    open_recording_dir: Button,
    fps: Segmented,
    format: Segmented,
    quality: Slider,
}

impl Export {
    pub fn new(config: &AppConfig, s: &'static I18nStrings) -> Self {
        Self {
            strings: s,
            pick_screenshot_dir: Button::new(s.change_folder),
            open_screenshot_dir: Button::new(s.open_folder),
            pick_recording_dir: Button::new(s.change_folder),
            open_recording_dir: Button::new(s.open_folder),
            fps: Segmented::new(
                [RecordingFps::Fps30.label(), RecordingFps::Fps60.label()],
                config.recording.fps == RecordingFps::Fps60,
            ),
            format: Segmented::new(["PNG", "JPEG"], config.export.format == ImageFormat::Jpeg),
            quality: Slider::new(50.0..=100.0, 1.0, f32::from(config.export.jpeg_quality)),
        }
    }

    pub fn set_strings(&mut self, s: &'static I18nStrings) {
        self.strings = s;
        self.pick_screenshot_dir.set_label(s.change_folder);
        self.open_screenshot_dir.set_label(s.open_folder);
        self.pick_recording_dir.set_label(s.change_folder);
        self.open_recording_dir.set_label(s.open_folder);
    }
}

fn directory_row(form: Form, row_index: usize) -> (RectF, RectF, RectF) {
    let row = form.row(row_index, CONTROL_HEIGHT);
    let btn_w = ((row.w * 0.22).clamp(72.0, 96.0)).min(row.w * 0.3);
    let open_x = row.right() - btn_w;
    let pick_x = open_x - spacing::XS - btn_w;
    let path_w = (pick_x - spacing::SM - row.x).max(0.0);
    (
        RectF::new(row.x, row.y, path_w, row.h),
        RectF::new(pick_x, row.y, btn_w, row.h),
        RectF::new(open_x, row.y, btn_w, row.h),
    )
}

impl PageContent for Export {
    fn layout(&mut self, body: RectF) {
        let form = Form::new(body).with_row_height(ROW_HEIGHT);
        let (_, pick_shot, open_shot) = directory_row(form, 1);
        self.pick_screenshot_dir.layout(pick_shot);
        self.open_screenshot_dir.layout(open_shot);
        let (_, pick_rec, open_rec) = directory_row(form, 3);
        self.pick_recording_dir.layout(pick_rec);
        self.open_recording_dir.layout(open_rec);
        self.fps.layout(form.field(4, CONTROL_HEIGHT));
        self.format.layout(form.field(5, CONTROL_HEIGHT));
        self.quality.layout(form.field(6, CONTROL_HEIGHT));
    }

    fn items<'a>(&'a mut self, items: &mut Vec<UiItem<'a>>, _visible_only: bool) {
        fields(
            items,
            Page::Export,
            [
                &mut self.pick_screenshot_dir,
                &mut self.open_screenshot_dir,
                &mut self.pick_recording_dir,
                &mut self.open_recording_dir,
                &mut self.fps,
                &mut self.format,
                &mut self.quality,
            ],
        );
    }

    fn paint(
        &mut self,
        p: &mut dyn Painter,
        theme: &Theme,
        body: RectF,
        config: &AppConfig,
        _hovered_help: Option<usize>,
    ) {
        let form = Form::new(body).with_row_height(ROW_HEIGHT);
        let s = self.strings;

        form.label(p, 0, s.screenshot_folder, theme.text);
        let shot_box = directory_row(form, 1).0;
        let shot_path = config
            .export
            .save_dir
            .as_deref()
            .map(|path| path.to_string_lossy())
            .unwrap_or(Cow::Borrowed(s.default_save_folder));
        paint_path_box(p, theme, shot_box, &shot_path);

        form.label(p, 2, s.recording_folder, theme.text);
        let rec_box = directory_row(form, 3).0;
        let rec_path = config
            .recording
            .save_dir
            .as_deref()
            .map(|path| path.to_string_lossy())
            .unwrap_or(Cow::Borrowed(s.default_recording_folder));
        paint_path_box(p, theme, rec_box, &rec_path);

        form.label(p, 4, s.recording_fps, theme.text);
        form.label(p, 5, s.export_format, theme.text);
        form.value(
            p,
            6,
            s.jpeg_quality,
            &config.export.jpeg_quality.to_string(),
            theme.text,
            theme.secondary_text,
        );
    }

    fn collect(&mut self, config: &mut AppConfig, changes: &mut Changes) -> bool {
        if self.pick_screenshot_dir.take_clicked() {
            changes.settings.push(SettingsChange::PickSaveDir);
        }
        if self.open_screenshot_dir.take_clicked() {
            changes.settings.push(SettingsChange::OpenSaveDir);
        }
        if self.pick_recording_dir.take_clicked() {
            changes.settings.push(SettingsChange::PickRecordingDir);
        }
        if self.open_recording_dir.take_clicked() {
            changes.settings.push(SettingsChange::OpenRecordingDir);
        }
        assign(
            &mut config.recording.fps,
            self.fps.take_change().map(|right| {
                if right {
                    RecordingFps::Fps60
                } else {
                    RecordingFps::Fps30
                }
            }),
        ) | assign(
            &mut config.export.format,
            self.format.take_change().map(|right| {
                if right {
                    ImageFormat::Jpeg
                } else {
                    ImageFormat::Png
                }
            }),
        ) | assign(
            &mut config.export.jpeg_quality,
            self.quality.take_change().map(|value| value.round() as u8),
        )
    }
}

fn paint_path_box(p: &mut dyn Painter, theme: &Theme, rect: RectF, text: &str) {
    p.fill_rounded_rect(rect, theme.corner_radius, &Brush::Solid(theme.control));
    p.stroke_rounded_rect(
        rect.inset(0.5),
        theme.corner_radius,
        1.0,
        &Brush::Solid(theme.border),
    );
    line(p, rect.inset(spacing::SM), text, theme.text);
}
