//! Windows backend for Pinlet.

#![cfg(windows)]
#![deny(unsafe_op_in_unsafe_fn, clippy::undocumented_unsafe_blocks)]

pub mod browser_probe;
mod browser_probe_clipboard;
pub mod capture;
pub mod gfx;
pub mod monitors;
pub mod overlay;
pub mod paths;
pub mod recorder;
pub mod runtime;
pub mod system;
pub mod win_util;

mod autostart;
mod clipboard;
mod hotkey;
pub(crate) mod ocr_engine;
mod tray;
mod ui_host;
#[cfg(feature = "web")]
mod web_widget;
