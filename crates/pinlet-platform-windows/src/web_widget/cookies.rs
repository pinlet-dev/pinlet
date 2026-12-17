use pinlet_core::web::{
    cookie::{validate_cookie_for_url, CookieRecord, SameSite, MAX_COOKIES},
    CookiePolicy, WebUrl,
};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2, ICoreWebView2CookieManager, ICoreWebView2_2,
    COREWEBVIEW2_COOKIE_SAME_SITE_KIND_LAX, COREWEBVIEW2_COOKIE_SAME_SITE_KIND_NONE,
    COREWEBVIEW2_COOKIE_SAME_SITE_KIND_STRICT,
};
use windows::core::{Interface, Result, PCWSTR};

use crate::win_util::wstr::to_wide_nul;

pub(super) struct CookieBridge {
    pub manager: ICoreWebView2CookieManager,
}

impl CookieBridge {
    pub fn new(webview: &ICoreWebView2) -> Result<Self> {
        let webview: ICoreWebView2_2 = webview.cast()?;
        // SAFETY: pinlet accesses the cookie manager only on the creating STA.
        let manager = unsafe { webview.CookieManager() }?;
        Ok(Self { manager })
    }

    pub fn apply(
        &self,
        cookies: Vec<CookieRecord>,
        url: &WebUrl,
        policy: CookiePolicy,
    ) -> (u32, u32) {
        let mut applied = 0u32;
        let mut rejected = 0u32;
        for (index, record) in cookies.into_iter().enumerate() {
            if index < MAX_COOKIES
                && validate_cookie_for_url(&record, url, policy).is_ok()
                && self.write(&record).is_ok()
            {
                applied += 1;
            } else {
                rejected = rejected.saturating_add(1);
            }
            drop(record);
        }
        (applied, rejected)
    }

    fn write(&self, record: &CookieRecord) -> Result<()> {
        let name = to_wide_nul(&record.name)?;
        let domain = to_wide_nul(record.domain.to_ascii_lowercase())?;
        let path = to_wide_nul(&record.path)?;
        let mut value = to_wide_nul(&record.value)?;
        // SAFETY: All four strings are terminated UTF-16 buffers live through the call.
        let cookie = unsafe {
            self.manager.CreateCookie(
                PCWSTR(name.as_ptr()),
                PCWSTR(value.as_ptr()),
                PCWSTR(domain.as_ptr()),
                PCWSTR(path.as_ptr()),
            )
        };
        std::hint::black_box(&mut value).fill(0);
        std::hint::black_box(&value);
        let cookie = cookie?;
        // SAFETY: The new cookie and its owning manager are live on this STA.
        unsafe {
            cookie.SetIsSecure(record.secure)?;
            cookie.SetIsHttpOnly(record.http_only)?;
            match record.same_site {
                SameSite::Unspecified => {}
                SameSite::NoRestriction => {
                    cookie.SetSameSite(COREWEBVIEW2_COOKIE_SAME_SITE_KIND_NONE)?
                }
                SameSite::Lax => cookie.SetSameSite(COREWEBVIEW2_COOKIE_SAME_SITE_KIND_LAX)?,
                SameSite::Strict => {
                    cookie.SetSameSite(COREWEBVIEW2_COOKIE_SAME_SITE_KIND_STRICT)?
                }
            }
            if let Some(expiry) = record.expires_unix_s {
                cookie.SetExpires(expiry)?;
            }
            self.manager.AddOrUpdateCookie(&cookie)
        }
    }
}
