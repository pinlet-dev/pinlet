use crate::{
    geometry::ScreenRect,
    hotkey::HotkeyAction,
    i18n::format_text,
    image::CpuImage,
    web::{
        input_mode::{next_mode, EnterVia, ExitReason, InputCtx, ModeRequest, WebInputMode},
        portal::{compute, frame_for_k, PortalInput},
        protocol::ErrCode,
        CssRect,
    },
    widget::{Interaction, LiveSource, SourceHealth, WidgetId, WidgetMode, WidgetState},
};

use super::{
    web_reducer_ingress::error_reply,
    web_state::{PendingPreview, WebNotice},
    AppCommand, AppController, EngineView, ExportSource, GeometryCommit, Interactive, NavAction,
    ToastKind, WebCommand, WebWidgetAction, WidgetAction, WidgetEvent,
};

impl AppController {
    pub(super) fn web_mode(&mut self, id: WidgetId, req: ModeRequest) -> Vec<AppCommand> {
        let Some(widget) = self
            .state
            .widgets
            .get(id)
            .filter(|w| w.web_clip().is_some())
        else {
            return Vec::new();
        };
        let Some(&cur) = self.state.web.modes.get(&id) else {
            return Vec::new();
        };
        let web = &mut self.state.web;
        if let ModeRequest::ImeComposing(composing) = req {
            if composing {
                web.ime_composing.insert(id);
            } else {
                web.ime_composing.remove(&id);
            }
            return Vec::new();
        }
        let ctx = InputCtx {
            interaction: widget.interaction,
            visible: widget.visible,
            health_ok: widget.health == SourceHealth::Ok
                && !web.awaiting_creation.contains(&id)
                && !matches!(web.engine, EngineView::Failed { .. }),
            ime_composing: web.ime_composing.contains(&id),
            other_interactive: web.interactive.filter(|other| *other != id),
        };
        if matches!(req, ModeRequest::Enter(_)) {
            if self.state.interactive != Interactive::Idle
                || self.web_picker_busy()
                || !self.state.config.web.enabled
            {
                return Vec::new();
            }
            if cur == WebInputMode::Pin && ctx.interaction == Interaction::ClickThrough {
                return vec![AppCommand::Toast(
                    ToastKind::Warn,
                    self.strings().turn_off_click_through.into(),
                )];
            }
        }
        let (mode, effects) = next_mode(cur, req, &ctx);
        if mode == cur {
            return Vec::new();
        }
        let mut commands = Vec::new();
        if mode == WebInputMode::Interactive {
            if let Some(other) = ctx.other_interactive {
                commands.extend(
                    self.web_mode(other, ModeRequest::Exit(ExitReason::OtherWidgetEntered)),
                );
            }
            self.state.web.ime_composing.remove(&id);
            self.state.web.interactive = Some(id);
        } else {
            self.state.web.interactive =
                self.state.web.interactive.filter(|current| *current != id);
            self.state.web.ime_composing.remove(&id);
        }
        self.state.web.modes.insert(id, mode);
        commands.push(AppCommand::Web(WebCommand::SetInputMode {
            id,
            mode,
            effects,
        }));
        if matches!(
            req,
            ModeRequest::ForegroundDenied | ModeRequest::Exit(ExitReason::ForegroundDenied)
        ) {
            commands.extend(self.web_notice_once(
                WebNotice::Focus,
                ToastKind::Warn,
                self.strings().focus_widget_failed,
            ));
        }
        commands
    }

    pub(super) fn web_exit_interactive(&mut self, reason: ExitReason) -> Vec<AppCommand> {
        self.state
            .web
            .interactive
            .map_or_else(Vec::new, |id| self.web_mode(id, ModeRequest::Exit(reason)))
    }

    pub(super) fn web_after_hotkey(
        &mut self,
        action: HotkeyAction,
        commands: &mut Vec<AppCommand>,
    ) {
        if action == HotkeyAction::BeginSelection
            && self.state.interactive == Interactive::Selecting
        {
            self.state.web.clipboard_pending = false;
        }
        let Some(id) = self.state.web.interactive else {
            return;
        };
        let Some(widget) = self.state.widgets.get(id) else {
            return;
        };
        let reason = match action {
            HotkeyAction::BeginSelection if self.state.interactive == Interactive::Selecting => {
                Some(ExitReason::OtherWidgetEntered)
            }
            HotkeyAction::ToggleClickThroughAll
                if widget.interaction == Interaction::ClickThrough =>
            {
                Some(ExitReason::ClickThroughEnabled)
            }
            HotkeyAction::ToggleVisibilityAll if !widget.visible => Some(ExitReason::Hidden),
            HotkeyAction::BeginSelection
            | HotkeyAction::ToggleClickThroughAll
            | HotkeyAction::ToggleVisibilityAll
            | HotkeyAction::ToggleWebInteractive
            | HotkeyAction::BeginWebSelection
            | HotkeyAction::BeginScreenAnnotate => None,
        };
        if let Some(reason) = reason {
            commands.splice(0..0, self.web_mode(id, ModeRequest::Exit(reason)));
        }
    }

    pub(super) fn web_after_visibility(&mut self, id: WidgetId, commands: &mut Vec<AppCommand>) {
        if self.state.web.interactive == Some(id)
            && self.state.widgets.get(id).is_some_and(|w| !w.visible)
        {
            commands.splice(
                0..0,
                self.web_mode(id, ModeRequest::Exit(ExitReason::Hidden)),
            );
        }
    }

    pub(super) fn web_frame(&self, id: WidgetId) -> Option<ScreenRect> {
        self.state
            .widgets
            .get(id)
            .filter(|w| w.web_clip().is_some())
            .map(|w| w.frame)
    }

    pub(super) fn web_reveal_region(
        &mut self,
        id: WidgetId,
        frame: ScreenRect,
        region: CssRect,
    ) -> Vec<AppCommand> {
        let Some(widget) = self.state.widgets.get_mut(id) else {
            return Vec::new();
        };
        let WidgetMode::Live(LiveSource::WebClip(clip)) = &mut widget.mode else {
            return Vec::new();
        };
        if frame.is_empty() {
            return Vec::new();
        }
        let mut revised = (**clip).clone();
        revised.region = region;
        let Ok(revised) = revised.validated() else {
            return Vec::new();
        };
        let original_k = crate::web::portal::k_for_frame(&clip.region, widget.source_size.w);
        widget.source_size = frame_for_k(&revised.region, original_k);
        **clip = revised;
        widget.frame = frame;
        widget.recompute_scale();
        vec![self.persist_widgets()]
    }

    pub(super) fn web_after_widget_event(
        &mut self,
        id: WidgetId,
        event: WidgetEvent,
        previous: Option<ScreenRect>,
        commands: &mut Vec<AppCommand>,
    ) {
        if previous.is_none() {
            return;
        }
        if event
            == WidgetEvent::ContextAction(WidgetAction::SetInteraction(Interaction::ClickThrough))
        {
            commands.splice(
                0..0,
                self.web_mode(id, ModeRequest::Exit(ExitReason::ClickThroughEnabled)),
            );
        }
        self.web_append_geometry(id, previous, commands);
    }

    pub(super) fn web_append_geometry(
        &self,
        id: WidgetId,
        previous: Option<ScreenRect>,
        commands: &mut Vec<AppCommand>,
    ) {
        if let Some(widget) = self.state.widgets.get(id).filter(|w| {
            previous.is_some_and(|frame| frame != w.frame) && self.state.web.modes.contains_key(&id)
        }) {
            if let Some(k) = widget.web_scale_k() {
                commands.push(AppCommand::Web(WebCommand::ApplyGeometry {
                    id,
                    k,
                    frame: widget.frame,
                    commit: GeometryCommit::Final,
                }));
            }
        }
    }

    pub(super) fn web_before_close(&mut self, id: WidgetId, commands: &mut Vec<AppCommand>) {
        if self.state.web.interactive == Some(id) {
            commands.extend(self.web_exit_interactive(ExitReason::WidgetClosing));
        }
        if let Some((conn, pending)) = self.web_take_pending_clip(id) {
            commands.push(error_reply(
                conn,
                pending.req_id,
                ErrCode::Declined,
                "Web widget closed during creation",
            ));
        }
        let web = &mut self.state.web;
        web.modes.remove(&id);
        web.ime_composing.remove(&id);
        web.awaiting_creation.remove(&id);
        web.restoring.remove(&id);
        web.enter_after_create.remove(&id);
        web.previews.retain(|_, preview| preview.id != id);
    }

    pub(super) fn web_widget_action(
        &mut self,
        id: WidgetId,
        action: WidgetAction,
    ) -> Option<Vec<AppCommand>> {
        if self.web_frame(id).is_none() {
            return matches!(action, WidgetAction::Web(_)).then(Vec::new);
        }
        match action {
            WidgetAction::Web(action) => Some(self.web_menu_action(id, action)),
            WidgetAction::RefreshNow => Some(vec![AppCommand::Web(WebCommand::Nav {
                id,
                action: NavAction::Reload,
            })]),
            WidgetAction::TogglePause
            | WidgetAction::ToggleMode
            | WidgetAction::ToggleSourceCloak => Some(Vec::new()),
            WidgetAction::CopyToClipboard => Some(self.web_capture_preview(id, false)),
            WidgetAction::SaveToFile => Some(self.web_capture_preview(id, true)),
            WidgetAction::ToggleAlwaysOnTop
            | WidgetAction::SetInteraction(_)
            | WidgetAction::ResetScale
            | WidgetAction::Close
            | WidgetAction::SetOpacityPercent(_) => None,
        }
    }

    fn web_menu_action(&mut self, id: WidgetId, action: WebWidgetAction) -> Vec<AppCommand> {
        let Some(clip) = self.state.widgets.get(id).and_then(WidgetState::web_clip) else {
            return Vec::new();
        };
        let command = match action {
            WebWidgetAction::ToggleInteractive => {
                let req = if self.state.web.interactive == Some(id) {
                    ModeRequest::Exit(ExitReason::MenuToggle)
                } else {
                    ModeRequest::Enter(EnterVia::ContextMenu)
                };
                return self.web_mode(id, req);
            }
            WebWidgetAction::Reload => WebCommand::Nav {
                id,
                action: NavAction::Reload,
            },
            WebWidgetAction::Back => WebCommand::Nav {
                id,
                action: NavAction::Back,
            },
            WebWidgetAction::Forward => WebCommand::Nav {
                id,
                action: NavAction::Forward,
            },
            WebWidgetAction::ToggleMute => return self.web_toggle_mute(id),
            WebWidgetAction::OpenInBrowser => WebCommand::OpenExternal {
                url: clip.url.clone(),
            },
            WebWidgetAction::CopyUrl => WebCommand::CopyUrl {
                url: clip.url.clone(),
            },
            WebWidgetAction::ResyncLogin => {
                return vec![AppCommand::Toast(
                    ToastKind::Info,
                    self.strings().refresh_login.into(),
                )]
            }
            WebWidgetAction::ResetViewport => {
                let evt = WidgetEvent::ContextAction(WidgetAction::ResetScale);
                return self.widget_event(id, evt);
            }
            WebWidgetAction::ClearSiteData => WebCommand::ClearWebData {
                scope: super::ClearScope::Site(clip.url.host().to_owned()),
            },
        };
        vec![AppCommand::Web(command)]
    }

    fn web_toggle_mute(&mut self, id: WidgetId) -> Vec<AppCommand> {
        let Some(widget) = self.state.widgets.get_mut(id) else {
            return Vec::new();
        };
        let WidgetMode::Live(LiveSource::WebClip(spec)) = &mut widget.mode else {
            return Vec::new();
        };
        let next_muted = !widget.is_muted;
        widget.is_muted = next_muted;
        spec.muted = next_muted;
        vec![
            AppCommand::Web(WebCommand::SetMuted {
                id,
                muted: next_muted,
            }),
            self.persist_widgets(),
        ]
    }

    fn web_capture_preview(&mut self, id: WidgetId, save: bool) -> Vec<AppCommand> {
        let Some(widget) = self.state.widgets.get(id) else {
            return Vec::new();
        };
        let Some(clip) = widget.web_clip() else {
            return Vec::new();
        };
        let Some(request_id) = self.state.web.next_preview_id.checked_add(1) else {
            return vec![AppCommand::Toast(
                ToastKind::Error,
                self.strings().no_preview_ids.into(),
            )];
        };
        let geometry = compute(&PortalInput {
            viewport: clip.viewport,
            region: clip.region,
            client: widget.frame.size(),
            strategy: clip.strategy,
            live: false,
            committed_k: None,
        });
        let size = frame_for_k(&clip.region, geometry.render_k);
        let crop = ScreenRect::new(-geometry.offset.x, -geometry.offset.y, size.w, size.h);
        self.state.web.next_preview_id = request_id;
        self.state
            .web
            .previews
            .insert(request_id, PendingPreview { id, save, crop });
        vec![AppCommand::Web(WebCommand::CapturePreview {
            id,
            request_id,
        })]
    }

    pub(super) fn web_preview(
        &mut self,
        request_id: u64,
        result: Result<Box<CpuImage>, String>,
    ) -> Vec<AppCommand> {
        let Some(preview) = self.state.web.previews.remove(&request_id) else {
            return Vec::new();
        };
        let image = match result {
            Ok(image) => image,
            Err(reason) => {
                return vec![AppCommand::Toast(
                    ToastKind::Error,
                    format_text(self.strings().preview_failed, reason),
                )];
            }
        };
        let bounds = ScreenRect::new(0, 0, image.size.w, image.size.h);
        if let Some(cropped) = preview
            .crop
            .intersect(&bounds)
            .and_then(|rect| image.crop(&rect).ok())
        {
            self.export_commands(
                ExportSource::Image(Box::new(cropped)),
                preview.save,
                !preview.save,
            )
        } else {
            vec![AppCommand::Toast(
                ToastKind::Error,
                self.strings().crop_preview_failed.into(),
            )]
        }
    }
}
