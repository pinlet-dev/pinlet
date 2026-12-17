use crate::{
    web::{
        cookie::{filter_cookies, MAX_COOKIES},
        placement::{estimate_placement, HeuristicInput, PlacementInput, ProbeResult},
        protocol::{
            valid_request_id, ClipCreateRequest, ClipReply, ErrCode, ProtocolLimits,
            RefreshCookiesRequest, PROTOCOL_VERSION,
        },
    },
    widget::{SourceHealth, WidgetId},
};

use super::{
    web_state::PendingClip, AppCommand, AppController, IngressConnId, ToastKind, WebCommand,
    WebErrorInfo,
};

impl AppController {
    pub(super) fn web_companion_change(
        &self,
        next: &crate::config::AppConfig,
    ) -> Option<AppCommand> {
        let enabled = next.web.companion.enabled;
        (enabled != self.state.config.web.companion.enabled)
            .then_some(AppCommand::Web(WebCommand::SetCompanion { enabled }))
    }

    /// UI-thread measurement for the next companion create event.
    pub fn set_ingress_viewport(&mut self, viewport: Option<ProbeResult>) {
        self.state.web.ingress_viewport = viewport;
    }

    pub(super) fn web_clip_requested(
        &mut self,
        conn: IngressConnId,
        mut request: ClipCreateRequest,
    ) -> Vec<AppCommand> {
        let probe = self.state.web.ingress_viewport.take();
        let req_id = safe_req_id(&request.req_id);
        let rate_limited = self
            .state
            .web
            .last_ingress_ms
            .and_then(|previous| self.now_unix_ms.checked_sub(previous))
            .is_some_and(|elapsed| elapsed < 1000);
        if !self.state.config.web.companion.enabled
            || rate_limited
            || !self.state.web.pending_clips.is_empty()
        {
            return vec![error_reply(
                conn,
                req_id,
                ErrCode::Declined,
                "Companion request declined",
            )];
        }
        let zoom = request.page.zoom;
        request.cookie_policy = request
            .cookie_policy
            .restricted_by(self.state.config.web.companion.cookie_policy);
        let clip = match request.validate(&ProtocolLimits::default()) {
            Ok(clip) => clip,
            Err(error) => return vec![error_reply(conn, req_id, error.code(), &error.to_string())],
        };
        if !self.web_runtime_available() {
            let mut commands = vec![error_reply(
                conn,
                req_id,
                ErrCode::RuntimeMissing,
                "Web runtime is unavailable",
            )];
            commands.extend(self.web_runtime_notice());
            return commands;
        }
        if self.web_widget_limit_reached() {
            return vec![error_reply(
                conn,
                req_id,
                ErrCode::Busy,
                "Web widget limit reached",
            )];
        }
        let placement = estimate_placement(
            probe.map_or_else(
                || {
                    PlacementInput::Heuristic(HeuristicInput {
                        window: clip.browser_window,
                        viewport: clip.spec.viewport,
                        zoom,
                    })
                },
                |viewport| PlacementInput::Probe {
                    viewport,
                    inner_w: clip.spec.viewport.width_css,
                },
            ),
            clip.spec.region,
            &self.state.desktop,
        );
        let is_muted = self.state.config.web.mute_by_default;
        let Some((id, create)) = self.web_create_clip(
            clip.spec,
            placement.frame,
            placement.k0,
            clip.cookies,
            None,
            is_muted,
        ) else {
            return vec![error_reply(
                conn,
                req_id,
                ErrCode::Busy,
                "No widget IDs available",
            )];
        };
        self.state.web.last_ingress_ms = Some(self.now_unix_ms);
        self.state.web.pending_clips.insert(
            conn,
            PendingClip {
                id,
                req_id: clip.req_id,
            },
        );
        vec![create]
    }

    pub(super) fn web_created(&mut self, id: WidgetId) -> Vec<AppCommand> {
        if !self.state.web.awaiting_creation.remove(&id) {
            return Vec::new();
        }
        self.state.web.restoring.remove(&id);
        let mut commands = Vec::new();
        if let Some((conn, pending)) = self.web_take_pending_clip(id) {
            commands.push(reply(
                conn,
                ClipReply::Ack {
                    v: PROTOCOL_VERSION,
                    req_id: pending.req_id,
                    widget_id: id.to_string(),
                },
            ));
            self.append_widget_list_changes(&mut commands);
        }
        commands.extend(self.web_maybe_enter_after_create(id));
        commands
    }

    pub(super) fn web_create_failed(
        &mut self,
        id: WidgetId,
        error: WebErrorInfo,
    ) -> Vec<AppCommand> {
        if !self.state.web.awaiting_creation.contains(&id) {
            return Vec::new();
        }
        let mut commands = Vec::new();
        if let Some((conn, pending)) = self.web_take_pending_clip(id) {
            commands.push(error_reply(
                conn,
                pending.req_id,
                ErrCode::EngineFailed,
                "Could not create the web widget",
            ));
        }
        let restoring = self.state.web.restoring.remove(&id);
        self.web_before_close(id, &mut commands);
        if restoring {
            if let Some(widget) = self.state.widgets.get_mut(id) {
                widget.health = SourceHealth::PausedByUser;
            }
        } else {
            self.state.widgets.remove(id);
        }
        commands.push(AppCommand::Toast(
            ToastKind::Error,
            crate::i18n::format_text(self.strings().widget_creation_failed, error.message),
        ));
        self.append_widget_list_changes(&mut commands);
        commands
    }

    pub(super) fn web_take_pending_clip(
        &mut self,
        id: WidgetId,
    ) -> Option<(IngressConnId, PendingClip)> {
        let conn = self
            .state
            .web
            .pending_clips
            .iter()
            .find_map(|(conn, pending)| (pending.id == id).then_some(*conn))?;
        self.state
            .web
            .pending_clips
            .remove(&conn)
            .map(|pending| (conn, pending))
    }

    pub(super) fn web_refresh_requested(
        &mut self,
        conn: IngressConnId,
        mut request: RefreshCookiesRequest,
    ) -> Vec<AppCommand> {
        let req_id = safe_req_id(&request.req_id);
        if !self.state.config.web.companion.enabled {
            return vec![error_reply(
                conn,
                req_id,
                ErrCode::Declined,
                "Companion request declined",
            )];
        }
        request.cookie_policy = request
            .cookie_policy
            .restricted_by(self.state.config.web.companion.cookie_policy);
        let request = match request.validate(&ProtocolLimits::default()) {
            Ok(request) => request,
            Err(error) => return vec![error_reply(conn, req_id, error.code(), &error.to_string())],
        };
        let mut commands = Vec::new();
        for widget in self.state.widgets.iter() {
            if widget.health == SourceHealth::PausedByUser {
                continue;
            }
            let Some(clip) = widget
                .web_clip()
                .filter(|clip| clip.url.host() == request.url.host())
            else {
                continue;
            };
            let (cookies, _) = filter_cookies(
                request.cookies.clone(),
                &clip.url,
                clip.cookie_policy,
                MAX_COOKIES,
            );
            if cookies.is_empty() {
                continue;
            }
            commands.push(AppCommand::Web(WebCommand::SyncCookies {
                id: widget.id,
                cookies,
            }));
        }
        if commands.is_empty() {
            commands.push(error_reply(
                conn,
                req_id,
                ErrCode::Invalid,
                "No active widget accepts cookies for this site",
            ));
        } else {
            commands.push(reply(
                conn,
                ClipReply::RefreshAck {
                    v: PROTOCOL_VERSION,
                    req_id,
                    count: commands.len() as u32,
                },
            ));
        }
        commands
    }
}

pub(super) fn error_reply(
    conn: IngressConnId,
    req_id: String,
    code: ErrCode,
    message: &str,
) -> AppCommand {
    reply(
        conn,
        ClipReply::Error {
            v: PROTOCOL_VERSION,
            req_id,
            code,
            message: message.to_owned(),
        },
    )
}

fn reply(conn: IngressConnId, reply: ClipReply) -> AppCommand {
    AppCommand::Web(WebCommand::ReplyIngress { conn, reply })
}

fn safe_req_id(req_id: &str) -> String {
    if valid_request_id(req_id) {
        req_id.to_owned()
    } else {
        String::new()
    }
}
