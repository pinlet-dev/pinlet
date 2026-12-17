use std::{
    collections::HashSet,
    rc::Rc,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

use pinlet_platform::EventSink;
use webview2_com::{
    take_pwstr, GetCookiesCompletedHandler,
    Microsoft::Web::WebView2::Win32::{
        ICoreWebView2Cookie, ICoreWebView2CookieList, ICoreWebView2CookieManager,
    },
};
use windows::core::{w, Error, Result, BOOL, PWSTR};
use windows::Win32::Foundation::E_POINTER;

use super::callbacks::Reply;

pub(super) struct SessionCookiePromoter {
    pub allow_hosts: HashSet<String>,
    pub ttl_days: u32,
}

pub(super) struct Checkpoint {
    manager: ICoreWebView2CookieManager,
    reply: Rc<Reply<Result<ICoreWebView2CookieList>>>,
    promoter: SessionCookiePromoter,
}

impl SessionCookiePromoter {
    pub fn run(
        self,
        manager: &ICoreWebView2CookieManager,
        sink: &Arc<dyn EventSink>,
    ) -> Result<Checkpoint> {
        let reply = Reply::new(sink);
        let weak = Rc::downgrade(&reply);
        let handler = GetCookiesCompletedHandler::create(Box::new(move |status, list| {
            if let Some(reply) = weak.upgrade() {
                reply.complete(
                    status.and_then(|()| list.ok_or_else(|| Error::from_hresult(E_POINTER))),
                );
            }
            Ok(())
        }));
        // SAFETY: The empty URI requests the profile cookie list and COM retains its handler.
        unsafe { manager.GetCookies(w!(""), &handler) }?;
        Ok(Checkpoint {
            manager: manager.clone(),
            reply,
            promoter: self,
        })
    }
}

impl Checkpoint {
    pub fn poll(&self) -> Option<Result<usize>> {
        self.reply
            .take()
            .map(|result| result.and_then(|cookies| self.promote(cookies)))
    }

    fn promote(&self, list: ICoreWebView2CookieList) -> Result<usize> {
        let mut count = 0;
        // SAFETY: The list and its out parameter remain live on the STA.
        unsafe { list.Count(&mut count) }?;
        let mut promoted = 0;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs_f64();
        for index in 0..count {
            // SAFETY: index lies within the count from this immutable list.
            let cookie = unsafe { list.GetValueAtIndex(index) }?;
            if let Some(expiry) = cookie_expiry(&cookie, &self.promoter, now)? {
                // SAFETY: CopyCookie preserves the flags of the original. Only the expiry changes.
                unsafe {
                    let persistent = self.manager.CopyCookie(&cookie)?;
                    persistent.SetExpires(expiry)?;
                    self.manager.AddOrUpdateCookie(&persistent)?;
                }
                promoted += 1;
            }
        }
        Ok(promoted)
    }
}

fn cookie_expiry(
    cookie: &ICoreWebView2Cookie,
    promoter: &SessionCookiePromoter,
    now: f64,
) -> Result<Option<f64>> {
    let mut session = BOOL(0);
    // SAFETY: The property writes a BOOL to this initialized out parameter.
    unsafe { cookie.IsSession(&mut session) }?;
    if !session.as_bool() {
        return Ok(None);
    }
    let mut domain = PWSTR::null();
    // SAFETY: On success WebView2 returns a CoTaskMem-allocated domain string.
    unsafe { cookie.Domain(&mut domain) }?;
    Ok(select_promotable(
        session.as_bool(),
        &take_pwstr(domain),
        &promoter.allow_hosts,
        now,
        promoter.ttl_days,
    ))
}

pub(super) fn select_promotable(
    session: bool,
    domain: &str,
    allow_hosts: &HashSet<String>,
    now: f64,
    ttl_days: u32,
) -> Option<f64> {
    let domain = domain.to_ascii_lowercase();
    let allowed = if let Some(suffix) = domain.strip_prefix('.') {
        suffix.contains('.')
            && allow_hosts.iter().any(|host| {
                host == suffix
                    || host
                        .strip_suffix(suffix)
                        .is_some_and(|prefix| prefix.ends_with('.'))
            })
    } else {
        !domain.is_empty() && allow_hosts.contains(&domain)
    };
    (session && ttl_days > 0 && allowed && now.is_finite())
        .then_some(now + f64::from(ttl_days) * 86_400.0)
}
