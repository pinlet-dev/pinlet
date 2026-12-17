use std::{rc::Rc, sync::Arc};

use pinlet_core::web::{
    portal::PortalGeometry, portal_css::build_injection, ScrollbarPolicy, WebClipSpec,
};
use pinlet_platform::EventSink;
use webview2_com::{
    AddScriptToExecuteOnDocumentCreatedCompletedHandler,
    CallDevToolsProtocolMethodCompletedHandler, ExecuteScriptCompletedHandler,
    Microsoft::Web::WebView2::Win32::ICoreWebView2,
};
use windows::core::{w, Result, PCWSTR};

use crate::win_util::wstr::to_wide_nul;

use super::callbacks::Reply;

pub(super) struct Installation {
    viewport: Option<Rc<Reply<Result<()>>>>,
    script: Option<Rc<Reply<Result<()>>>>,
    existing: Option<Rc<Reply<Result<()>>>>,
}

impl Installation {
    pub fn ready(&mut self) -> Result<bool> {
        for pending in [&mut self.viewport, &mut self.script, &mut self.existing] {
            if let Some(result) = pending.as_ref().and_then(|reply| reply.take()) {
                result?;
                *pending = None;
            }
        }
        Ok(self.viewport.is_none() && self.script.is_none() && self.existing.is_none())
    }
}

pub(super) fn install(
    webview: &ICoreWebView2,
    spec: &WebClipSpec,
    geometry: PortalGeometry,
    sink: &Arc<dyn EventSink>,
    reused: bool,
) -> Result<Installation> {
    let mut document = spec.clone();
    // The source used zero gutter. On a desktop that chooses classic WebView2
    // bars the per-document hide rules preserve that source width.
    if document.scrollbar == ScrollbarPolicy::TransparentGutter
        && document.viewport.scrollbar_w_css == 0
    {
        document.scrollbar = ScrollbarPolicy::Hide;
    }
    let script = to_wide_nul(build_injection(&document, geometry.css_translate))?;
    let viewport = lock_viewport(webview, spec, sink)?;
    let reply = Reply::new(sink);
    let weak = Rc::downgrade(&reply);
    let callback =
        AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(move |status, _| {
            if let Some(reply) = weak.upgrade() {
                reply.complete(status);
            }
            Ok(())
        }));
    // SAFETY: The script is terminated and COM retains the registration callback.
    unsafe { webview.AddScriptToExecuteOnDocumentCreated(PCWSTR(script.as_ptr()), &callback) }?;
    let existing = if reused {
        document.scroll = pinlet_core::web::CssPoint { x: 0.0, y: 0.0 };
        let css = to_wide_nul(build_injection(&document, geometry.css_translate))?;
        let reply = Reply::new(sink);
        let weak = Rc::downgrade(&reply);
        let callback = ExecuteScriptCompletedHandler::create(Box::new(move |status, _| {
            if let Some(reply) = weak.upgrade() {
                reply.complete(status);
            }
            Ok(())
        }));
        // SAFETY: This static builder output is terminated and the existing page belongs to this STA.
        unsafe { webview.ExecuteScript(PCWSTR(css.as_ptr()), &callback) }?;
        Some(reply)
    } else {
        None
    };
    Ok(Installation {
        viewport: Some(viewport),
        script: Some(reply),
        existing,
    })
}

fn lock_viewport(
    webview: &ICoreWebView2,
    spec: &WebClipSpec,
    sink: &Arc<dyn EventSink>,
) -> Result<Rc<Reply<Result<()>>>> {
    // WebView2 can send intermediate viewport sizes during a raster scale change.
    // Pin the layout viewport separately. The controller still owns pixel size and DPR.
    let params = format!(
        r#"{{"width":{},"height":{},"deviceScaleFactor":0,"mobile":false,"dontSetVisibleSize":true}}"#,
        spec.viewport.width_css, spec.viewport.height_css,
    );
    let params = to_wide_nul(params)?;
    let reply = Reply::new(sink);
    let weak = Rc::downgrade(&reply);
    let handler = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |status, _| {
        if let Some(reply) = weak.upgrade() {
            reply.complete(status);
        }
        Ok(())
    }));
    // SAFETY: The method name and arguments stay live for the STA call. WebView2 retains the handler.
    unsafe {
        webview.CallDevToolsProtocolMethod(
            w!("Emulation.setDeviceMetricsOverride"),
            PCWSTR(params.as_ptr()),
            &handler,
        )?;
    }
    Ok(reply)
}
