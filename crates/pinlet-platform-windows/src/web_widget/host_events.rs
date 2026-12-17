use std::rc::Weak;

use pinlet_core::{controller::PageEvent, widget::WidgetId};
use webview2_com::{
    take_pwstr, DocumentTitleChangedEventHandler,
    Microsoft::Web::WebView2::Win32::{
        ICoreWebView2, COREWEBVIEW2_PROCESS_FAILED_KIND,
        COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED, COREWEBVIEW2_WEB_ERROR_STATUS,
    },
    NavigationCompletedEventHandler, ProcessFailedEventHandler,
};
use windows::core::{Result, BOOL, PWSTR};

use super::callbacks::{CallbackQueue, HostEvent};

#[derive(Default)]
pub(super) struct TokenBag(Vec<Box<dyn FnOnce()>>);

impl TokenBag {
    pub fn push(&mut self, remove: impl FnOnce() + 'static) {
        self.0.push(Box::new(remove));
    }

    pub fn register<'handler, T: Clone + 'static, H>(
        &mut self,
        publisher: &T,
        handler: &'handler H,
        add: unsafe fn(&T, &'handler H, *mut i64) -> Result<()>,
        remove: unsafe fn(&T, i64) -> Result<()>,
    ) -> Result<()> {
        let mut token = 0;
        // SAFETY: Each call passes paired add/remove methods on the publisher's owning STA.
        unsafe { add(publisher, handler, &mut token) }?;
        let publisher = publisher.clone();
        self.push(move || {
            // SAFETY: Registration succeeded and this closure owns the unique removal.
            let _ = unsafe { remove(&publisher, token) };
        });
        Ok(())
    }

    pub fn clear(&mut self) {
        while let Some(remove) = self.0.pop() {
            remove();
        }
    }
}

impl Drop for TokenBag {
    fn drop(&mut self) {
        self.clear();
    }
}

pub(super) fn install(
    web: &ICoreWebView2,
    id: WidgetId,
    queue: Weak<CallbackQueue>,
    tokens: &mut TokenBag,
) -> Result<()> {
    let nav_queue = queue.clone();
    let navigation = NavigationCompletedEventHandler::create(Box::new(move |_, args| {
        if let (Some(queue), Some(args)) = (nav_queue.upgrade(), args) {
            let mut success = BOOL(0);
            let mut status = COREWEBVIEW2_WEB_ERROR_STATUS::default();
            // SAFETY: The navigation arguments and writable output fields live through the call.
            unsafe {
                args.IsSuccess(&mut success)?;
                if !success.as_bool() {
                    args.WebErrorStatus(&mut status)?;
                }
            }
            let event = if success.as_bool() {
                PageEvent::NavDone
            } else {
                PageEvent::NavFailed { code: status.0 }
            };
            queue.push(HostEvent::Page(id, event));
        }
        Ok(())
    }));
    tokens.register(
        web,
        &navigation,
        ICoreWebView2::add_NavigationCompleted,
        ICoreWebView2::remove_NavigationCompleted,
    )?;

    let title_queue = queue.clone();
    let title = DocumentTitleChangedEventHandler::create(Box::new(move |sender, _| {
        if let (Some(queue), Some(sender)) = (title_queue.upgrade(), sender) {
            let mut raw = PWSTR::null();
            // SAFETY: The event supplies a live sender, which allocates the title through CoTaskMem.
            unsafe { sender.DocumentTitle(&mut raw) }?;
            let title = take_pwstr(raw).trim().chars().take(128).collect();
            queue.push(HostEvent::Page(id, PageEvent::Title(title)));
        }
        Ok(())
    }));
    tokens.register(
        web,
        &title,
        ICoreWebView2::add_DocumentTitleChanged,
        ICoreWebView2::remove_DocumentTitleChanged,
    )?;

    let failure = ProcessFailedEventHandler::create(Box::new(move |_, args| {
        if let (Some(queue), Some(args)) = (queue.upgrade(), args) {
            let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
            // SAFETY: The failure event exposes its kind through a writable output field.
            unsafe { args.ProcessFailedKind(&mut kind) }?;
            let event = if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED {
                PageEvent::Crashed
            } else {
                PageEvent::ProcessFailed {
                    kind: kind.0.to_string(),
                }
            };
            queue.push(HostEvent::Page(id, event));
        }
        Ok(())
    }));
    tokens.register(
        web,
        &failure,
        ICoreWebView2::add_ProcessFailed,
        ICoreWebView2::remove_ProcessFailed,
    )
}
