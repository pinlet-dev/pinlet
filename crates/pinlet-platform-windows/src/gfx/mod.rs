//! GPU resources for the Windows rendering backend.

mod composition;
mod d2d_painter;
mod d2d_shapes;
mod device;
mod surface;
mod text;
mod texture;

pub use d2d_painter::D2dPainter;
pub use device::GfxDevice;
pub use surface::{DrawSession, WindowSurface};
pub(crate) use text::TextCache;
pub(crate) use texture::read_bgra_texture;
pub use texture::FrameTexture;

#[cfg(test)]
mod smoke;
