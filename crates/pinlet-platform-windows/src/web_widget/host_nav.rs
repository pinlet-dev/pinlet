use std::{
    cell::Cell,
    rc::{Rc, Weak},
};

use pinlet_core::{
    controller::{PageEvent, ToastKind},
    web::WebUrl,
    widget::WidgetId,
};
use pinlet_platform::web::NavAction;
use webview2_com::{
    take_pwstr, DownloadStartingEventHandler, ExecuteScriptCompletedHandler,
    Microsoft::Web::WebView2::Win32::*, NavigationStartingEventHandler,
    NewWindowRequestedEventHandler, PermissionRequestedEventHandler,
};
use windows::{
    core::{w, Interface, Result, BOOL, PCWSTR, PWSTR},
    Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
};

use crate::win_util::wstr::to_wide_nul;

use super::{
    callbacks::{CallbackQueue, HostEvent},
    host_events::TokenBag,
};

pub(super) struct NavigationTarget {
    pub queue: Rc<CallbackQueue>,
    pub allow_clipboard_read: Cell<bool>,
}

pub(super) fn current_host_matches(web: &ICoreWebView2, target: &WebUrl) -> bool {
    let mut source = PWSTR::null();
    // SAFETY: The WebView and the writable string output are on the owning STA.
    let available = unsafe { web.Source(&mut source) }.is_ok();
    let source = take_pwstr(source);
    available && WebUrl::parse(&source).is_ok_and(|url| url.host() == target.host())
}

pub(super) fn install(
    web: &ICoreWebView2,
    id: Option<WidgetId>,
    target: Weak<NavigationTarget>,
    tokens: &mut TokenBag,
) -> Result<()> {
    let nav_target = target.clone();
    let starting = NavigationStartingEventHandler::create(Box::new(move |_, args| {
        if let Some(args) = args {
            let mut raw = PWSTR::null();
            // SAFETY: These are the live navigation arguments on the owning STA.
            unsafe { args.Uri(&mut raw) }?;
            let uri = take_pwstr(raw);
            let allowed = navigation_allowed(&uri)
                || (id.is_none() && (uri == "about:blank" || uri.starts_with("data:text/html")));
            if !allowed {
                // SAFETY: WebView2 requires cancellation before this event returns.
                unsafe { args.SetCancel(true) }?;
            } else if let (Some(target), Some(id)) = (nav_target.upgrade(), id) {
                target
                    .queue
                    .push(HostEvent::Page(id, PageEvent::NavStarted));
            }
        }
        Ok(())
    }));
    tokens.register(
        web,
        &starting,
        ICoreWebView2::add_NavigationStarting,
        ICoreWebView2::remove_NavigationStarting,
    )?;

    let popup = NewWindowRequestedEventHandler::create(Box::new(move |sender, args| {
        if let Some(args) = args {
            let mut raw = PWSTR::null();
            let mut user = BOOL(0);
            // SAFETY: The callback owns this decision and both output values are writable.
            unsafe {
                args.SetHandled(true)?;
                args.IsUserInitiated(&mut user)?;
                args.Uri(&mut raw)?;
            }
            if let (Some(webview), Some(url)) =
                (sender, popup_url(&take_pwstr(raw), user.as_bool()))
            {
                // Keep all target="_blank" / window.open links inside the current WebView2
                // instead of launching an external system browser.
                let _ = navigate(&webview, NavAction::Go(url));
            }
        }
        Ok(())
    }));
    tokens.register(
        web,
        &popup,
        ICoreWebView2::add_NewWindowRequested,
        ICoreWebView2::remove_NewWindowRequested,
    )?;

    let permission_target = target.clone();
    let permission = PermissionRequestedEventHandler::create(Box::new(move |_, args| {
        if let Some(args) = args {
            let mut kind = COREWEBVIEW2_PERMISSION_KIND::default();
            // SAFETY: The output and permission arguments are valid within this callback.
            unsafe {
                args.PermissionKind(&mut kind)?;
                if let Ok(args3) = args.cast::<ICoreWebView2PermissionRequestedEventArgs3>() {
                    args3.SetSavesInProfile(false)?;
                }
                args.SetState(permission_state(
                    kind,
                    permission_target
                        .upgrade()
                        .is_some_and(|target| target.allow_clipboard_read.get()),
                ))?;
            }
        }
        Ok(())
    }));
    tokens.register(
        web,
        &permission,
        ICoreWebView2::add_PermissionRequested,
        ICoreWebView2::remove_PermissionRequested,
    )?;

    let downloadable: ICoreWebView2_4 = web.cast()?;
    let download = DownloadStartingEventHandler::create(Box::new(move |_, args| {
        if let Some(args) = args {
            // SAFETY: The live download arguments allow cancellation and suppressing the UI.
            unsafe {
                args.SetCancel(true)?;
                args.SetHandled(true)?;
            }
            if let Some(target) = target.upgrade() {
                target.queue.push(HostEvent::Toast(
                    ToastKind::Info,
                    pinlet_core::i18n::NoticeText::DownloadsDisabled,
                ));
            }
        }
        Ok(())
    }));
    tokens.register(
        &downloadable,
        &download,
        ICoreWebView2_4::add_DownloadStarting,
        ICoreWebView2_4::remove_DownloadStarting,
    )
}

pub(super) fn popup_url(uri: &str, user_initiated: bool) -> Option<WebUrl> {
    user_initiated.then(|| WebUrl::parse(uri).ok()).flatten()
}

pub(super) fn navigation_allowed(uri: &str) -> bool {
    WebUrl::parse(uri).is_ok()
}

pub(super) fn permission_state(
    kind: COREWEBVIEW2_PERMISSION_KIND,
    allow_read: bool,
) -> COREWEBVIEW2_PERMISSION_STATE {
    if kind == COREWEBVIEW2_PERMISSION_KIND_CLIPBOARD_READ && allow_read {
        COREWEBVIEW2_PERMISSION_STATE_ALLOW
    } else {
        COREWEBVIEW2_PERMISSION_STATE_DENY
    }
}

pub(super) fn navigate(webview: &ICoreWebView2, action: NavAction) -> Result<()> {
    // SAFETY: The webview belongs to the STA and Navigate consumes a terminated buffer synchronously.
    unsafe {
        match action {
            NavAction::Reload => webview.Reload(),
            NavAction::Back => webview.GoBack(),
            NavAction::Forward => webview.GoForward(),
            NavAction::Go(url) => {
                let uri = to_wide_nul(url.as_str())?;
                webview.Navigate(PCWSTR(uri.as_ptr()))
            }
        }
    }
}

pub(super) const WAKE_AUDIO_SCRIPT: &str = "document.querySelectorAll('video,audio').forEach(el => { el.muted = false; if (el.paused) el.play().catch(() => {}); });";

pub(super) fn wake_page_audio(webview: &ICoreWebView2) -> Result<()> {
    let script = to_wide_nul(WAKE_AUDIO_SCRIPT)?;
    let handler = ExecuteScriptCompletedHandler::create(Box::new(|_, _| Ok(())));
    // SAFETY: The static script is NUL-terminated for this STA call and WebView2 retains the stateless handler.
    unsafe { webview.ExecuteScript(PCWSTR(script.as_ptr()), &handler) }
}

pub(super) fn read_muted(webview: &ICoreWebView2, fallback: bool) -> bool {
    if let Ok(web8) = webview.cast::<ICoreWebView2_8>() {
        let mut muted = BOOL(0);
        // SAFETY: Reads the current mute state from this live STA WebView2.
        if unsafe { web8.IsMuted(&mut muted) }.is_ok() {
            return muted.as_bool();
        }
    }
    fallback
}

pub(crate) fn open_external(url: &WebUrl) -> std::result::Result<(), String> {
    let uri = to_wide_nul(url.as_str()).map_err(|_| "Invalid web address")?;
    // SAFETY: WebUrl accepts HTTP(S) only, and the action and URI are terminated strings.
    let status = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(uri.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    if status.0 as isize <= 32 {
        return Err("Could not open the link in the browser".into());
    }
    Ok(())
}
