use std::{
    fs, io,
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
};

use pinlet_platform::{
    web::{ClearScope, WebError},
    EventSink,
};
use webview2_com::{
    ClearBrowsingDataCompletedHandler,
    Microsoft::Web::WebView2::Win32::{ICoreWebView2, ICoreWebView2Profile2, ICoreWebView2_13},
};
use windows::{
    core::{Interface, Result, PCWSTR},
    Win32::Foundation::{ERROR_INVALID_STATE, ERROR_SHARING_VIOLATION},
};

use crate::win_util::wstr::to_wide_nul;

use super::{callbacks::Reply, cookies::CookieBridge};

const REPARSE_POINT: u32 = 0x400;

pub(super) fn prepare(path: &Path) -> io::Result<()> {
    fs::create_dir_all(path)?;
    if fs::symlink_metadata(path)?.file_attributes() & REPARSE_POINT != 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Web profile is a reparse point",
        ));
    }
    Ok(())
}

pub(super) fn exceeds_limit(path: &Path, max_mb: u32) -> io::Result<bool> {
    let mut remaining = u64::from(max_mb) * 1024 * 1024;
    let mut dirs = vec![path.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        for child in fs::read_dir(dir)? {
            let child = child?;
            let metadata = child.metadata()?;
            if metadata.file_attributes() & REPARSE_POINT != 0 {
                continue;
            }
            if metadata.is_dir() {
                dirs.push(child.path());
            } else if let Some(left) = remaining.checked_sub(metadata.len()) {
                remaining = left;
            } else {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

pub(super) fn environment_error(error: windows::core::Error) -> WebError {
    match error.code() {
        code if code == ERROR_INVALID_STATE.to_hresult()
            || code == ERROR_SHARING_VIOLATION.to_hresult() =>
        {
            WebError::ProfileLocked
        }
        code => WebError::Engine(format!("Could not open WebView2 environment ({code:?})")),
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum ClearPlan {
    ActiveProfile,
    ActiveSite(String),
    ColdProfile(PathBuf),
    Unavailable,
}

pub(super) fn plan_clear(path: &Path, scope: ClearScope, active: bool, cold: bool) -> ClearPlan {
    match (scope, active, cold) {
        (ClearScope::AllSites, true, _) => ClearPlan::ActiveProfile,
        (ClearScope::Site(host), true, _) => ClearPlan::ActiveSite(host),
        (ClearScope::AllSites, false, true) => ClearPlan::ColdProfile(path.to_path_buf()),
        _ => ClearPlan::Unavailable,
    }
}

pub(super) fn clear_profile(
    webview: &ICoreWebView2,
    sink: &Arc<dyn EventSink>,
) -> Result<Rc<Reply<Result<()>>>> {
    let webview: ICoreWebView2_13 = webview.cast()?;
    let reply = Reply::new(sink);
    let weak = Rc::downgrade(&reply);
    let handler = ClearBrowsingDataCompletedHandler::create(Box::new(move |status| {
        if let Some(reply) = weak.upgrade() {
            reply.complete(status);
        }
        Ok(())
    }));
    // SAFETY: This command targets the live shared profile on the current STA.
    unsafe {
        let profile: ICoreWebView2Profile2 = webview.Profile()?.cast()?;
        profile.ClearBrowsingDataAll(&handler)?;
    }
    Ok(reply)
}

pub(super) fn clear_site(bridge: &CookieBridge, host: &str) -> Result<()> {
    for domain in [host.to_owned(), format!(".{host}")] {
        let domain = to_wide_nul(domain)?;
        // SAFETY: The domain is terminated and remains live throughout the synchronous call.
        unsafe {
            bridge.manager.DeleteCookiesWithDomainAndPath(
                PCWSTR::null(),
                PCWSTR(domain.as_ptr()),
                PCWSTR::null(),
            )?;
        }
    }
    Ok(())
}

pub(super) fn remove_cold_profile(path: &Path) -> io::Result<()> {
    let Some(parent) = path.parent() else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Missing web profile parent",
        ));
    };
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    if path.file_name().is_none_or(|name| name != "WebViewProfile")
        || metadata.file_attributes() & REPARSE_POINT != 0
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Unexpected web profile path",
        ));
    }
    let resolved = fs::canonicalize(path)?;
    if resolved.parent() != Some(fs::canonicalize(parent)?.as_path()) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Web profile resolved outside its data directory",
        ));
    }
    fs::remove_dir_all(resolved)
}
