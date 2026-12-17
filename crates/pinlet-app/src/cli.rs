use std::ffi::OsString;

use tracing::level_filters::LevelFilter;

use crate::cli_web::{DebugWebClip, WebArguments};

#[derive(Debug, PartialEq)]
pub(crate) struct Options {
    pub(crate) autostart: bool,
    pub(crate) quit: bool,
    pub(crate) selftest_wgc_calibration: bool,
    pub(crate) log_level: LevelFilter,
    pub(crate) debug_web: Option<DebugWebClip>,
}

impl Options {
    pub(crate) fn parse(arguments: impl IntoIterator<Item = OsString>) -> Result<Self, String> {
        let mut options = Self {
            autostart: false,
            quit: false,
            selftest_wgc_calibration: false,
            log_level: LevelFilter::INFO,
            debug_web: None,
        };
        let mut web = WebArguments::default();
        let mut arguments = arguments.into_iter();
        while let Some(argument) = arguments.next() {
            let option = argument
                .to_str()
                .ok_or_else(|| format!("Command-line option is not Unicode: {argument:?}"))?;
            match option {
                "--autostart" => options.autostart = true,
                // Legacy no-op flag retained for backwards compatibility with existing scripts.
                "--no-splash" => {}
                "--quit" => options.quit = true,
                "--selftest-wgc-calibration" => options.selftest_wgc_calibration = true,
                "--log-level" => {
                    let value = arguments
                        .next()
                        .ok_or_else(|| "--log-level requires a level".to_owned())?;
                    let level = value
                        .to_str()
                        .ok_or_else(|| "--log-level requires a Unicode level name".to_owned())?;
                    options.log_level = parse_level(level)?;
                }
                option => match option.strip_prefix("--log-level=") {
                    Some(level) => options.log_level = parse_level(level)?,
                    None if web.parse(option, &mut arguments)? => {}
                    None => return Err(format!("Unknown command-line option {option:?}")),
                },
            }
        }
        options.debug_web = web.finish()?;
        Ok(options)
    }
}

fn parse_level(value: &str) -> Result<LevelFilter, String> {
    match value.to_ascii_lowercase().as_str() {
        "off" => Ok(LevelFilter::OFF),
        "error" => Ok(LevelFilter::ERROR),
        "warn" => Ok(LevelFilter::WARN),
        "info" => Ok(LevelFilter::INFO),
        "debug" => Ok(LevelFilter::DEBUG),
        "trace" => Ok(LevelFilter::TRACE),
        _ => Err(format!(
            "Invalid log level {value:?}. Use off, error, warn, info, debug, or trace."
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(arguments: &[&str]) -> Result<Options, String> {
        Options::parse(arguments.iter().map(OsString::from))
    }

    #[test]
    fn startup_flags_and_default_log_level() {
        let defaults = parse(&[]).unwrap();
        assert_eq!(defaults.log_level, LevelFilter::INFO);
        assert!(!defaults.autostart);
        assert!(!defaults.quit);
        assert!(!defaults.selftest_wgc_calibration);

        let options = parse(&["--autostart", "--no-splash", "--quit"]).unwrap();
        assert!(options.autostart);
        assert!(options.quit);
    }

    #[test]
    fn parses_the_wgc_calibration_diagnostic() {
        assert!(
            parse(&["--selftest-wgc-calibration"])
                .unwrap()
                .selftest_wgc_calibration
        );
    }

    #[test]
    fn parses_log_level_with_separate_or_inline_value() {
        assert_eq!(
            parse(&["--log-level", "TrAcE"]).unwrap().log_level,
            LevelFilter::TRACE
        );
        assert_eq!(
            parse(&["--log-level=off"]).unwrap().log_level,
            LevelFilter::OFF
        );
        assert_eq!(
            parse(&["--log-level=error", "--log-level", "debug"])
                .unwrap()
                .log_level,
            LevelFilter::DEBUG,
        );
    }

    #[test]
    fn rejects_missing_invalid_or_unknown_arguments() {
        for arguments in [
            &["--log-level"][..],
            &["--log-level="],
            &["--log-level", "verbose"],
            &["--unknown"],
            &["some-file"],
        ] {
            assert!(parse(arguments).is_err(), "{arguments:?}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn rejects_ill_formed_windows_arguments() {
        use std::os::windows::ffi::OsStringExt;

        let invalid = OsString::from_wide(&[0xd800]);
        assert!(Options::parse([invalid.clone()]).is_err());
        assert!(Options::parse([OsString::from("--log-level"), invalid]).is_err());
    }
}
