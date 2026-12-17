use std::process::ExitCode;

use crate::{bootstrap, cli::Options};

pub(crate) fn run() -> ExitCode {
    match Options::parse(std::env::args_os().skip(1)).and_then(bootstrap::run) {
        Ok(0) => ExitCode::SUCCESS,
        Ok(_) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("Pinlet startup or runtime failed: {error}");
            ExitCode::FAILURE
        }
    }
}
