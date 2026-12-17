#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod bootstrap;
#[cfg(windows)]
mod cli;
#[cfg(windows)]
mod cli_web;
#[cfg(windows)]
mod executor;
#[cfg(windows)]
pub mod export_worker;
#[cfg(windows)]
mod logging;
#[cfg(windows)]
mod persist;
#[cfg(windows)]
mod web_executor;
#[cfg(windows)]
mod windows_entry;

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    if let Err(error) = pinlet_platform_windows::runtime::dpi::enable_per_monitor_v2() {
        eprintln!("Pinlet could not enable Per-Monitor V2 DPI awareness: {error}");
    }
    windows_entry::run()
}

#[cfg(not(windows))]
fn main() {
    println!("Pinlet {}", env!("CARGO_PKG_VERSION"));
}
