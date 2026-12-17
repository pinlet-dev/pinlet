use std::{rc::Rc, sync::Arc, time::Duration};

use pinlet_platform::EventSink;
use webview2_com::{
    BrowserProcessExitedEventHandler,
    Microsoft::Web::WebView2::Win32::{ICoreWebView2Environment, ICoreWebView2Environment5},
};
use windows::core::{Interface, Result};

use super::callbacks::Reply;

pub(super) const QUIT_LIMIT: Duration = Duration::from_secs(2);
pub(super) const CHECKPOINT_LIMIT: Duration = Duration::from_secs(2);
const EXIT_LIMIT: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TeardownStep {
    Checkpoint(Duration),
    DropHosts,
    AwaitExit(Duration),
    DropEnvironment,
    DropGraphics,
    Trim,
    SetCold,
}

pub(super) fn plan_teardown(quit: bool, ttl_days: u32) -> Vec<TeardownStep> {
    let mut steps = Vec::new();
    if ttl_days != 0 {
        steps.push(TeardownStep::Checkpoint(CHECKPOINT_LIMIT));
    }
    steps.extend([
        TeardownStep::DropHosts,
        TeardownStep::AwaitExit(if quit { QUIT_LIMIT } else { EXIT_LIMIT }),
        TeardownStep::DropEnvironment,
        TeardownStep::DropGraphics,
        TeardownStep::Trim,
        TeardownStep::SetCold,
    ]);
    steps
}

pub(super) struct ExitObserver {
    environment: ICoreWebView2Environment5,
    token: i64,
    reply: Rc<Reply<u32>>,
}

impl ExitObserver {
    pub fn arm(environment: &ICoreWebView2Environment, sink: &Arc<dyn EventSink>) -> Result<Self> {
        let environment: ICoreWebView2Environment5 = environment.cast()?;
        let reply = Reply::new(sink);
        let weak = Rc::downgrade(&reply);
        let handler = BrowserProcessExitedEventHandler::create(Box::new(move |_, args| {
            if let (Some(reply), Some(args)) = (weak.upgrade(), args) {
                let mut pid = 0;
                // SAFETY: The event supplies live arguments and the PID out pointer is writable.
                unsafe { args.BrowserProcessId(&mut pid) }?;
                reply.complete(pid);
            }
            Ok(())
        }));
        let mut token = 0;
        // SAFETY: The event handler and token out pointer are valid for this STA call.
        unsafe { environment.add_BrowserProcessExited(&handler, &mut token) }?;
        Ok(Self {
            environment,
            token,
            reply,
        })
    }

    pub fn take_exit(&self) -> Option<u32> {
        self.reply.take()
    }
}

impl Drop for ExitObserver {
    fn drop(&mut self) {
        // SAFETY: This guard owns the registration on this live publisher.
        let _ = unsafe { self.environment.remove_BrowserProcessExited(self.token) };
    }
}
