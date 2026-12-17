//! Platform-independent Pinlet domain logic.

#![forbid(unsafe_code)]

pub mod config;
pub mod controller;
pub mod error;
pub mod export;
pub mod geometry;
pub mod hotkey;
pub mod i18n;
pub mod image;
pub mod ocr;
pub mod recording;
pub mod screen_annotate;
pub mod scroll_capture;
pub mod selection;
pub mod web;
pub mod widget;

pub use error::{ConfigError, CoreError, ExportError};
