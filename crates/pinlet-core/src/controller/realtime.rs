//! Decoupled screenshot capture, WebView2 live widget creation, and native screen recording logic.

use std::path::PathBuf;

use crate::{
    geometry::{MonitorId, ScreenRect},
    i18n::format_text,
    recording::RecordingControlAction,
    selection::DEFAULT_MIN_SELECTION_PX,
    web::{
        clip::{
            ClipOrigin, ClipStrategy, CookiePolicy, CssPoint, CssRect, ScrollbarPolicy,
            SourceViewport, UserAgentKind, WebClipSpec,
        },
        input_mode::ExitReason,
    },
};

use super::{
    command::{NotificationCard, RecordingTarget, SelectionPurpose},
    web_event::{ActiveBrowserTarget, ForegroundTarget},
    web_state::PickerView,
    AppCommand, AppController, ExportSource, ExportTarget, Interactive, SelectionRequest,
    ToastKind, WebCommand,
};

impl AppController {
    pub(super) fn selection_accent(&self) -> [u8; 3] {
        let accent = u32::from_str_radix(
            self.state
                .config
                .appearance
                .accent_hex
                .trim_start_matches('#'),
            16,
        )
        .unwrap_or(0x4c8dff);
        let [_, red, green, blue] = accent.to_be_bytes();
        [red, green, blue]
    }

    pub(super) fn begin_selection_with(&mut self, purpose: SelectionPurpose) -> Vec<AppCommand> {
        let mut commands = self.web_exit_interactive(ExitReason::OtherWidgetEntered);
        self.state.interactive = Interactive::Selecting;
        self.selection_purpose = purpose.clone();
        commands.push(AppCommand::BeginSelection(SelectionRequest {
            desktop: self.state.desktop.clone(),
            frozen: Vec::new(),
            windows: Vec::new(),
            accent: self.selection_accent(),
            min_selection_px: DEFAULT_MIN_SELECTION_PX,
            purpose,
        }));
        commands
    }

    pub(super) fn handle_foreground_probed(&mut self, target: ForegroundTarget) -> Vec<AppCommand> {
        if !std::mem::take(&mut self.state.web.browser_probe_pending) {
            return Vec::new();
        }
        if self.state.interactive != Interactive::Idle || self.web_picker_busy() {
            return Vec::new();
        }
        match target {
            // Path A: Mainstream browser with valid external http(s) URL -> in-place blind-box
            // selection creating an independent WebView2 widget (never degrades to WGC).
            ForegroundTarget::BrowserWeb(browser) => {
                if !self.web_runtime_available() {
                    return self.web_runtime_notice();
                }
                if !browser.viewport.is_empty() {
                    self.begin_selection_with(SelectionPurpose::RealtimeWeb(Box::new(browser)))
                } else {
                    self.open_builtin_web_picker(Some(browser.url))
                }
            }
            // Path B: Desktop blank space, Pinlet itself, or browser internal page ->
            // minimal built-in interactive web window with address bar & "Select region" button.
            ForegroundTarget::BuiltInBrowser { initial_url } => {
                if !self.web_runtime_available() {
                    return self.web_runtime_notice();
                }
                self.open_builtin_web_picker(initial_url)
            }
            // Path C: Local non-browser desktop app -> lock target HWND for read-only WGC monitor.
            ForegroundTarget::LocalWindow(window_target) => {
                if window_target.frame.is_empty() {
                    return vec![AppCommand::Toast(
                        ToastKind::Warn,
                        self.strings().monitor_capture_unavailable.into(),
                    )];
                }
                self.begin_selection_with(SelectionPurpose::WindowMonitor(Box::new(window_target)))
            }
        }
    }

    fn open_builtin_web_picker(
        &mut self,
        initial_url: Option<crate::web::WebUrl>,
    ) -> Vec<AppCommand> {
        let mut commands = self.web_exit_interactive(ExitReason::OtherWidgetEntered);
        self.state.web.picker = PickerView::Active;
        self.state.web.picker_is_muted = false;
        self.state.web.picker_always_on_top = self.state.config.general.default_always_on_top;
        commands.push(AppCommand::Web(WebCommand::BeginBuiltInPicker {
            initial_url,
        }));
        commands
    }

    pub(super) fn handle_browser_probed(
        &mut self,
        target: Option<ActiveBrowserTarget>,
    ) -> Vec<AppCommand> {
        if !std::mem::take(&mut self.state.web.browser_probe_pending) {
            return Vec::new();
        }
        if self.state.interactive != Interactive::Idle || self.web_picker_busy() {
            return Vec::new();
        }
        if !self.web_runtime_available() {
            return self.web_runtime_notice();
        }
        // Independent WebView2 pipeline only — NEVER degrade to WGC screen capture.
        if let Some(browser) = target.filter(|browser| !browser.viewport.is_empty()) {
            return self.begin_selection_with(SelectionPurpose::RealtimeWeb(Box::new(browser)));
        }
        // Not in a browser or on an internal page (`edge://`/`chrome://`/`about:`):
        // check clipboard for a valid http(s) URL first, then fall back to native URL prompt.
        self.state.web.clipboard_pending = true;
        vec![AppCommand::Web(WebCommand::ReadClipboardForPicker)]
    }

    /// Regular screenshot (Ctrl+Alt+P): NEVER creates a floating screenshot window.
    /// Copies immediately to system clipboard (CF_DIBV5) AND saves to user screenshot folder.
    pub(super) fn capture_screenshot_selection(
        &mut self,
        monitor: MonitorId,
        rect: ScreenRect,
    ) -> Vec<AppCommand> {
        if rect.is_empty() {
            return Vec::new();
        }
        let source = ExportSource::Selection(rect, monitor);
        let export = &self.state.config.export;
        let file_target = ExportTarget::File {
            dir: export.save_dir.clone(),
            format: export.format,
            jpeg_quality: export.jpeg_quality,
        };
        let copy_cmd = self.export_command(source.clone(), ExportTarget::Clipboard);
        let file_cmd = self.export_command(source, file_target);
        if let AppCommand::Export(req) = &file_cmd {
            self.screenshot_export_ids.insert(req.request_id);
        }
        vec![copy_cmd, file_cmd]
    }

    /// Creates either an independent WebView2 widget (Path A) or a read-only local
    /// `WindowMonitor` widget (Path C) depending on the locked `SelectionPurpose`.
    /// Browser selections NEVER fall back to WGC screen capture.
    pub(super) fn pin_realtime_web_selection(
        &mut self,
        rect: ScreenRect,
        purpose: SelectionPurpose,
    ) -> Vec<AppCommand> {
        if rect.is_empty() {
            return Vec::new();
        }
        let browser = match purpose {
            SelectionPurpose::RealtimeWeb(browser) => browser,
            SelectionPurpose::WindowMonitor(target) => {
                return self.pin_window_monitor_selection(rect, *target);
            }
            _ => return Vec::new(),
        };
        if !self.web_runtime_available() {
            return self.web_runtime_notice();
        }
        if self.web_widget_limit_reached() {
            return vec![AppCommand::Toast(
                ToastKind::Warn,
                self.strings().web_widget_limit.into(),
            )];
        }
        let Some((clip, frame, k0)) = build_inplace_web_clip(&browser, rect) else {
            return vec![AppCommand::Toast(
                ToastKind::Warn,
                self.strings().invalid_web_selection.into(),
            )];
        };
        let frame = self.state.desktop.clamp_rect_visible(&frame);
        let Some((id, create)) = self.web_create_clip(clip, frame, k0, Vec::new(), None, true)
        else {
            return vec![AppCommand::Toast(
                ToastKind::Error,
                self.strings().no_widget_ids.into(),
            )];
        };
        if self.state.config.web.interactive_after_pick {
            self.state.web.enter_after_create.insert(id);
        }
        let mut commands = vec![create];
        self.append_widget_list_changes(&mut commands);
        commands
    }

    pub(super) fn begin_region_recording_selection(&mut self) -> Vec<AppCommand> {
        if self.recording_active {
            return vec![AppCommand::ControlRecording(
                RecordingControlAction::StopAndSave,
            )];
        }
        if self.state.interactive != Interactive::Idle {
            return Vec::new();
        }
        self.begin_selection_with(SelectionPurpose::RecordRegion)
    }

    pub(super) fn start_recording(&mut self, target: RecordingTarget) -> Vec<AppCommand> {
        if self.recording_active {
            return vec![AppCommand::ControlRecording(
                RecordingControlAction::StopAndSave,
            )];
        }
        self.recording_active = true;
        vec![AppCommand::StartRecording {
            target,
            fps: self.state.config.recording.fps,
            dir: self.state.config.recording.save_dir.clone(),
        }]
    }

    pub(super) fn handle_recording_control(
        &mut self,
        action: RecordingControlAction,
    ) -> Vec<AppCommand> {
        if !self.recording_active {
            return Vec::new();
        }
        vec![AppCommand::ControlRecording(action)]
    }

    pub(super) fn handle_recording_finished(
        &mut self,
        result: Result<PathBuf, String>,
    ) -> Vec<AppCommand> {
        self.recording_active = false;
        match result {
            Ok(path) => vec![AppCommand::ShowNotificationCard(
                NotificationCard::RecordingSaved { path },
            )],
            Err(reason) => vec![AppCommand::Toast(
                ToastKind::Error,
                format_text(self.strings().rec_failed, reason),
            )],
        }
    }

    pub(super) fn handle_recording_cancelled(&mut self) -> Vec<AppCommand> {
        self.recording_active = false;
        vec![AppCommand::Toast(
            ToastKind::Info,
            self.strings().rec_cancelled.to_owned(),
        )]
    }
}

/// Converts a screen-space drag rectangle overlapping a probed browser viewport into an
/// in-place `WebClipSpec` + screen `frame` + initial scale `k0`.
pub fn build_inplace_web_clip(
    browser: &ActiveBrowserTarget,
    selected: ScreenRect,
) -> Option<(WebClipSpec, ScreenRect, f32)> {
    let overlap = selected.intersect(&browser.viewport)?;
    if overlap.w < 16 || overlap.h < 16 {
        return None;
    }
    let dpr = if browser.dpr.is_finite() && browser.dpr >= 0.5 && browser.dpr <= 4.0 {
        browser.dpr
    } else {
        1.0
    };
    let vw = (browser.viewport.w as f32 / dpr).round().max(200.0) as u32;
    let vh = (browser.viewport.h as f32 / dpr).round().max(120.0) as u32;
    let rx = ((overlap.x - browser.viewport.x) as f32 / dpr).max(0.0);
    let ry = ((overlap.y - browser.viewport.y) as f32 / dpr).max(0.0);
    let rw = (overlap.w as f32 / dpr)
        .max(16.0)
        .min((vw as f32 - rx).max(8.0));
    let rh = (overlap.h as f32 / dpr)
        .max(16.0)
        .min((vh as f32 - ry).max(8.0));
    let clip = WebClipSpec {
        url: browser.url.clone(),
        viewport: SourceViewport {
            width_css: vw,
            height_css: vh,
            dpr,
            scrollbar_w_css: 0,
        },
        region: CssRect {
            x: rx,
            y: ry,
            w: rw,
            h: rh,
        },
        scroll: CssPoint::default(),
        strategy: ClipStrategy::VisualOffset,
        scrollbar: ScrollbarPolicy::Hide,
        cookie_policy: CookiePolicy::Off,
        origin: ClipOrigin::Picker,
        muted: true,
        reload_every_s: None,
        user_agent: UserAgentKind::Desktop,
        title_hint: browser.title.clone(),
        hide_selectors: Vec::new(),
    }
    .validated()
    .ok()?;
    let k0 = crate::web::portal::k_for_frame(&clip.region, overlap.w);
    Some((clip, overlap, k0))
}
