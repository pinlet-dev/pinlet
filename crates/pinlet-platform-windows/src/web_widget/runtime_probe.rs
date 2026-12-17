use pinlet_platform::web::WebRuntimeInfo;
use webview2_com::{
    take_pwstr, Microsoft::Web::WebView2::Win32::GetAvailableCoreWebView2BrowserVersionString,
};
use windows::core::{PCWSTR, PWSTR};

pub(super) fn probe() -> WebRuntimeInfo {
    if std::env::var_os("PINLET_FORCE_NO_WEBVIEW2").is_some_and(|value| value == "1") {
        return WebRuntimeInfo::Missing;
    }
    let mut version = PWSTR::null();
    // SAFETY: The out pointer is writable. The null folder selects the installed runtime.
    let result =
        unsafe { GetAvailableCoreWebView2BrowserVersionString(PCWSTR::null(), &mut version) };
    let version = take_pwstr(version);
    if result.is_ok() && !version.is_empty() {
        WebRuntimeInfo::Available { version }
    } else {
        WebRuntimeInfo::Missing
    }
}
