//! Read-only queries for the Windows version and user preferences.

pub(crate) mod backdrop;
pub mod capture_affinity;
pub mod locale;
pub mod motion;
pub mod os_version;
pub mod theme;
pub(crate) mod wgc_access;
pub mod window_cloak;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "reads the current Windows session's settings"]
    fn probe_windows_system() {
        let build = os_version::windows_build().unwrap();
        let theme = theme::app_theme().unwrap();
        let animations = motion::animations_enabled().unwrap();
        println!(
            "Build {build}, meets minimum: {}, apps theme: {}, animations: {animations}",
            os_version::supports_build(build),
            if theme == pinlet_ui::Theme::dark() {
                "dark"
            } else {
                "light"
            }
        );
    }
}
