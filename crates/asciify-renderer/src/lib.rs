//! Bounded CPU surfaces used to rasterize ASCIIFY cell grids.

mod cpu;
mod frame;
pub use frame::{Backend, FrameRenderer};

use std::{collections::TryReserveError, fmt};

use asciify_core::{FrameView, MAX_FRAME_EDGE, MAX_FRAME_PIXELS, PixelFormat};

pub use cpu::rasterize;

/// Errors produced while provisioning a surface or rasterizing glyphs.
#[derive(Debug)]
pub enum RasterError {
    /// The width, height, or total number of pixels exceeds the surface limits.
    InvalidDimensions,
    /// The grid's cell size does not match the fixed 8 × 16 bitmap atlas.
    UnsupportedMetrics,
    /// An allocation for the surface could not be reserved.
    Allocation(TryReserveError),
}

impl fmt::Display for RasterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidDimensions => f.write_str("dimensions exceed the CPU surface limit"),
            Self::UnsupportedMetrics => {
                f.write_str("the reference atlas requires 8 × 16 pixel cells")
            }
            Self::Allocation(error) => write!(f, "could not allocate the CPU surface: {error}"),
        }
    }
}

impl std::error::Error for RasterError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Allocation(error) => Some(error),
            Self::InvalidDimensions | Self::UnsupportedMetrics => None,
        }
    }
}

/// Reusable, tightly packed RGBA8 surface with bounded dimensions.
#[derive(Debug)]
pub struct RgbaSurface {
    pixels: Vec<u8>,
    width: u32,
    height: u32,
}

impl RgbaSurface {
    /// Allocate a transparent surface within the supported frame dimensions.
    pub fn new(width: u32, height: u32) -> Result<Self, RasterError> {
        let mut surface = Self {
            pixels: Vec::new(),
            width: 0,
            height: 0,
        };
        surface.resize(width, height)?;
        Ok(surface)
    }

    /// Change the dimensions, preserving the allocation when capacity suffices.
    ///
    /// New bytes are zeroed. The caller should overwrite retained pixels before presenting.
    pub fn resize(&mut self, width: u32, height: u32) -> Result<(), RasterError> {
        let area = u64::from(width) * u64::from(height);
        if area == 0 || area > MAX_FRAME_PIXELS || width > MAX_FRAME_EDGE || height > MAX_FRAME_EDGE
        {
            return Err(RasterError::InvalidDimensions);
        }
        let len = area as usize * 4;
        if len > self.pixels.len() {
            self.pixels
                .try_reserve_exact(len - self.pixels.len())
                .map_err(RasterError::Allocation)?;
        }
        self.pixels.resize(len, 0);
        self.width = width;
        self.height = height;
        Ok(())
    }

    /// Width and height in pixels.
    pub fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// Tightly packed sRGB RGBA bytes with straight alpha.
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    /// Mutably borrow the pixels without changing their shape.
    pub fn pixels_mut(&mut self) -> &mut [u8] {
        &mut self.pixels
    }

    /// Borrow this raster as a checked input view.
    pub fn as_frame(&self) -> FrameView<'_> {
        FrameView::new(
            &self.pixels,
            self.width,
            self.height,
            self.width as usize * 4,
            PixelFormat::Rgba8,
        )
        .expect("surface layout is validated by resize")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shrinking_and_regrowing_within_capacity_reuses_the_buffer() {
        let mut surface = RgbaSurface::new(8, 8).unwrap();
        let pointer = surface.pixels().as_ptr();
        surface.resize(1, 1).unwrap();
        surface.resize(4, 4).unwrap();
        assert_eq!(surface.pixels().as_ptr(), pointer);
        assert_eq!(surface.as_frame().row(3).unwrap().len(), 16);
        assert!(matches!(
            surface.resize(8_192, 8_192),
            Err(RasterError::InvalidDimensions)
        ));
        assert_eq!(surface.dimensions(), (4, 4));
    }
}

#[cfg(feature = "gpu")]
pub mod handoff;
