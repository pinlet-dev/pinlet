use std::{io, path::PathBuf, str::Utf8Error};

use thiserror::Error;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum CoreError {
    #[error("crop rectangle is outside the image")]
    CropOutOfBounds,
    #[error("image stride or data length is invalid")]
    InvalidImageLayout,
    #[error("image byte count exceeds the supported size")]
    ImageSizeOverflow,
    #[error("could not allocate the image buffer")]
    ImageAllocationFailed,
}

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("configuration path has no file name: {path:?}")]
    InvalidPath { path: PathBuf },
    #[error("could not {operation} at {path:?}: {source}")]
    Io {
        operation: &'static str,
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("invalid UTF-8 in configuration at {path:?}: {source}")]
    InvalidEncoding {
        path: PathBuf,
        #[source]
        source: Utf8Error,
    },
    #[error("invalid TOML configuration at {path:?}: {source}")]
    Parse {
        path: PathBuf,
        #[source]
        source: Box<toml::de::Error>,
    },
    #[error("could not serialize configuration for {path:?}: {source}")]
    Serialize {
        path: PathBuf,
        #[source]
        source: Box<toml::ser::Error>,
    },
    #[error("configuration schema {found} is newer than supported schema {supported}")]
    UnsupportedSchema { found: i64, supported: u32 },
}

impl ConfigError {
    pub(crate) fn io(operation: &'static str, path: &std::path::Path, source: io::Error) -> Self {
        Self::Io {
            operation,
            path: path.to_owned(),
            source,
        }
    }
}

#[derive(Debug, Error)]
pub enum ExportError {
    #[error("cannot encode an empty image")]
    EmptyImage,
    #[error("image dimensions {w} × {h} exceed the JPEG limit")]
    JpegDimensions { w: u32, h: u32 },
    #[error("invalid civil date or time")]
    InvalidCivilTime,
    #[error("Unix timestamp {seconds} falls outside years 0001 through 9999")]
    UnixTimeOutOfRange { seconds: i64 },
    #[error(transparent)]
    Image(#[from] CoreError),
    #[error("PNG encoding failed: {0}")]
    Png(#[from] png::EncodingError),
    #[error("PNG decoding failed: {0}")]
    PngDecode(#[from] png::DecodingError),
    #[error("snapshot PNG has an unexpected size or pixel format")]
    InvalidSnapshotPng,
    #[error("JPEG encoding failed: {0}")]
    Jpeg(#[from] jpeg_encoder::EncodingError),
}
