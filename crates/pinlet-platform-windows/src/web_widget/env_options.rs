use std::path::PathBuf;

use pinlet_core::{config::WebConfig, i18n::AppLanguage};
use pinlet_platform::PlatformPaths;
use webview2_com::{
    CoreWebView2EnvironmentOptions,
    Microsoft::Web::WebView2::Win32::ICoreWebView2EnvironmentOptions,
};

pub(crate) const DESKTOP_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) \
    AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36 Edg/131.0.0.0";

const DEFAULT_ARGS: &str = "--disable-backgrounding-occluded-windows \
    --disable-renderer-backgrounding --autoplay-policy=no-user-gesture-required";

pub(super) struct EnvSpec {
    pub user_data_dir: PathBuf,
    pub args: String,
    pub language: Option<&'static str>,
}

pub(super) fn build_env_spec(paths: &PlatformPaths, cfg: &WebConfig) -> EnvSpec {
    let mut args = format!("{DEFAULT_ARGS} --user-agent=\"{DESKTOP_USER_AGENT}\"");
    if !cfg.smartscreen_checks {
        args.push_str(" --disable-features=msSmartScreenProtection");
    }
    // The per-document CSS controls scrollbar width and paint.
    EnvSpec {
        user_data_dir: paths.web_profile_dir.clone(),
        args,
        language: webview_language(crate::system::locale::preference()),
    }
}

fn webview_language(preference: AppLanguage) -> Option<&'static str> {
    preference
        .explicit()
        .map(pinlet_core::i18n::ResolvedLanguage::locale_tag)
}

impl EnvSpec {
    pub fn options(&self) -> windows::core::Result<ICoreWebView2EnvironmentOptions> {
        let options = CoreWebView2EnvironmentOptions::default();
        // SAFETY: The options are newly allocated and have not been shared with COM.
        unsafe {
            options.set_additional_browser_arguments(self.args.clone());
            options.set_are_browser_extensions_enabled(false);
        }
        let options: ICoreWebView2EnvironmentOptions = options.into();
        if let Some(language) = self.language {
            let language = crate::win_util::wstr::to_wide_nul(language)?;
            // SAFETY: The new options and terminated locale tag live through this call.
            unsafe { options.SetLanguage(windows::core::PCWSTR(language.as_ptr())) }?;
        }
        Ok(options)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_languages_propagate_to_the_webview_environment_options() {
        assert_eq!(webview_language(AppLanguage::System), None);
        for preference in AppLanguage::ALL.into_iter().skip(1) {
            let spec = EnvSpec {
                user_data_dir: PathBuf::new(),
                args: String::new(),
                language: webview_language(preference),
            };
            let options = spec.options().unwrap();
            let expected =
                crate::win_util::wstr::to_wide_nul(preference.resolve(None).locale_tag()).unwrap();
            let mut language = windows::core::PWSTR::null();
            // SAFETY: This output receives an owned COM task allocation for the option's language.
            unsafe { options.Language(&mut language).unwrap() };
            // SAFETY: The successful property read returns a NUL-terminated string owned here.
            let actual = unsafe { language.as_wide() };
            let matches = actual == &expected[..expected.len() - 1];
            // SAFETY: The property getter allocated this string with the COM task allocator.
            unsafe { windows::Win32::System::Com::CoTaskMemFree(Some(language.0.cast())) };
            assert!(matches);
        }
    }

    #[test]
    fn env_spec_includes_standard_desktop_edge_chrome_user_agent() {
        let paths = PlatformPaths {
            config_dir: PathBuf::new(),
            cache_dir: PathBuf::new(),
            log_dir: PathBuf::new(),
            default_save_dir: PathBuf::new(),
            default_recording_dir: PathBuf::new(),
            exe_path: PathBuf::new(),
            web_profile_dir: PathBuf::from("profile"),
            native_host_dir: PathBuf::new(),
        };
        let spec = build_env_spec(&paths, &WebConfig::default());
        assert!(spec.args.contains("--user-agent="));
        assert!(spec.args.contains("Chrome/"));
        assert!(spec.args.contains("Edg/"));
    }

    #[test]
    fn env_options_propagate_autoplay_policy_argument() {
        let paths = PlatformPaths {
            config_dir: PathBuf::new(),
            cache_dir: PathBuf::new(),
            log_dir: PathBuf::new(),
            default_save_dir: PathBuf::new(),
            default_recording_dir: PathBuf::new(),
            exe_path: PathBuf::new(),
            web_profile_dir: PathBuf::from("profile"),
            native_host_dir: PathBuf::new(),
        };
        let options = build_env_spec(&paths, &WebConfig::default())
            .options()
            .unwrap();
        let mut raw = windows::core::PWSTR::null();
        // SAFETY: Output receives an owned COM task allocation for AdditionalBrowserArguments.
        unsafe { options.AdditionalBrowserArguments(&mut raw).unwrap() };
        // SAFETY: Successful getter returns a NUL-terminated UTF-16 string owned here.
        let args = unsafe { raw.to_string().unwrap() };
        // SAFETY: COM task allocator allocated the returned PWSTR.
        unsafe { windows::Win32::System::Com::CoTaskMemFree(Some(raw.0.cast())) };
        assert!(args.contains("--autoplay-policy=no-user-gesture-required"));
    }
}
