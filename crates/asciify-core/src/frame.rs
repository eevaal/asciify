use std::fmt;

/// Maximum width or height of a CPU input frame, in pixels.
pub const MAX_FRAME_EDGE: u32 = 8_192;
/// Maximum number of pixels in a CPU input frame.
pub const MAX_FRAME_PIXELS: u64 = 16_777_216;
const BYTES_PER_PIXEL: usize = 4;

/// Channel order for packed sRGB with straight alpha.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PixelFormat {
    /// Red, green, blue, alpha.
    Rgba8,
    /// Blue, green, red, alpha.
    Bgra8,
}

/// Reasons a CPU frame or crop cannot be represented.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FrameError {
    /// Dimensions must both be positive.
    Empty,
    /// Dimensions exceed the supported edge or area.
    DimensionsExceeded,
    /// The stride is shorter than one packed pixel row.
    StrideTooSmall,
    /// The byte offset of the last row cannot be represented.
    LayoutOverflow,
    /// The input does not contain all active pixels.
    BufferTooShort,
    /// The crop is empty or extends past the source frame.
    CropOutOfBounds,
}

impl fmt::Display for FrameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Empty => "frame dimensions must be positive",
            Self::DimensionsExceeded => "frame dimensions exceed the CPU input limit",
            Self::StrideTooSmall => "frame stride is shorter than a pixel row",
            Self::LayoutOverflow => "frame byte layout overflows",
            Self::BufferTooShort => "frame data does not contain all active pixels",
            Self::CropOutOfBounds => "crop is empty or outside the frame",
        })
    }
}

impl std::error::Error for FrameError {}

pub(crate) fn validate_dimensions(width: u32, height: u32) -> Result<(), FrameError> {
    if width == 0 || height == 0 {
        return Err(FrameError::Empty);
    }
    if width > MAX_FRAME_EDGE
        || height > MAX_FRAME_EDGE
        || u64::from(width) * u64::from(height) > MAX_FRAME_PIXELS
    {
        return Err(FrameError::DimensionsExceeded);
    }
    Ok(())
}

#[derive(Clone, Copy, Debug)]
struct Layout {
    width: u32,
    height: u32,
    stride: usize,
    format: PixelFormat,
}

impl Layout {
    fn new(
        byte_len: usize,
        width: u32,
        height: u32,
        stride: usize,
        format: PixelFormat,
    ) -> Result<Self, FrameError> {
        validate_dimensions(width, height)?;
        let row_bytes = width as usize * BYTES_PER_PIXEL;
        if stride < row_bytes {
            return Err(FrameError::StrideTooSmall);
        }
        let required = (height as usize - 1)
            .checked_mul(stride)
            .and_then(|offset| offset.checked_add(row_bytes))
            .ok_or(FrameError::LayoutOverflow)?;
        if byte_len < required {
            return Err(FrameError::BufferTooShort);
        }
        Ok(Self {
            width,
            height,
            stride,
            format,
        })
    }
}

/// A checked, borrowed view of packed sRGB pixels.
#[derive(Clone, Copy, Debug)]
pub struct FrameView<'a> {
    bytes: &'a [u8],
    layout: Layout,
}

impl<'a> FrameView<'a> {
    /// Validate dimensions, stride, and the last active pixel.
    ///
    /// The final row may omit trailing padding.
    pub fn new(
        bytes: &'a [u8],
        width: u32,
        height: u32,
        stride: usize,
        format: PixelFormat,
    ) -> Result<Self, FrameError> {
        let layout = Layout::new(bytes.len(), width, height, stride, format)?;
        Ok(Self { bytes, layout })
    }

    /// The frame width in pixels.
    pub fn width(self) -> u32 {
        self.layout.width
    }

    /// The frame height in pixels.
    pub fn height(self) -> u32 {
        self.layout.height
    }

    /// The number of bytes between consecutive row starts.
    pub fn stride(self) -> usize {
        self.layout.stride
    }

    /// The pixel channel order.
    pub fn format(self) -> PixelFormat {
        self.layout.format
    }

    /// The active pixel bytes of a row, excluding padding.
    pub fn row(self, y: u32) -> Option<&'a [u8]> {
        (y < self.height()).then(|| self.active_row(y))
    }

    pub(crate) fn active_row(self, y: u32) -> &'a [u8] {
        let start = y as usize * self.stride();
        &self.bytes[start..start + self.width() as usize * BYTES_PER_PIXEL]
    }

    /// A zero-copy rectangular subview in pixel coordinates.
    pub fn crop(self, x: u32, y: u32, width: u32, height: u32) -> Result<Self, FrameError> {
        if width == 0
            || height == 0
            || x.checked_add(width)
                .is_none_or(|right| right > self.width())
            || y.checked_add(height)
                .is_none_or(|bottom| bottom > self.height())
        {
            return Err(FrameError::CropOutOfBounds);
        }
        let start = y as usize * self.stride() + x as usize * BYTES_PER_PIXEL;
        Self::new(
            &self.bytes[start..],
            width,
            height,
            self.stride(),
            self.format(),
        )
    }
}

/// Owned CPU pixels whose layout is validated at construction.
#[derive(Debug)]
pub struct Frame {
    bytes: Vec<u8>,
    layout: Layout,
}

impl Frame {
    /// Take ownership of packed or padded pixel data without copying it.
    pub fn new(
        bytes: Vec<u8>,
        width: u32,
        height: u32,
        stride: usize,
        format: PixelFormat,
    ) -> Result<Self, FrameError> {
        let layout = Layout::new(bytes.len(), width, height, stride, format)?;
        Ok(Self { bytes, layout })
    }

    /// Borrow the pixels using the stored layout.
    pub fn view(&self) -> FrameView<'_> {
        FrameView {
            bytes: &self.bytes,
            layout: self.layout,
        }
    }

    /// Recover the pixel allocation, including any padding.
    pub fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn padded_rows_and_crop_allow_an_unpadded_tail() {
        let bytes = [
            1, 2, 3, 4, 5, 6, 7, 8, 99, 99, 10, 11, 12, 13, 14, 15, 16, 17,
        ];
        let frame = FrameView::new(&bytes, 2, 2, 10, PixelFormat::Bgra8).unwrap();
        assert_eq!(frame.row(1), Some(&bytes[10..18]));
        assert_eq!(frame.row(2), None);
        let crop = frame.crop(1, 0, 1, 2).unwrap();
        assert_eq!(crop.row(0), Some(&bytes[4..8]));
        assert_eq!(crop.row(1), Some(&bytes[14..18]));
        assert_eq!(crop.stride(), 10);
        assert_eq!(crop.format(), PixelFormat::Bgra8);
        assert_eq!(
            crop.crop(u32::MAX, 0, 2, 1).unwrap_err(),
            FrameError::CropOutOfBounds
        );
    }

    #[test]
    fn rejects_invalid_layouts() {
        let view = |width, height, stride| {
            FrameView::new(&[0; 19], width, height, stride, PixelFormat::Rgba8)
        };
        assert_eq!(view(0, 1, 4).unwrap_err(), FrameError::Empty);
        assert_eq!(
            view(8_192, 8_192, 32_768).unwrap_err(),
            FrameError::DimensionsExceeded
        );
        assert_eq!(view(2, 1, 7).unwrap_err(), FrameError::StrideTooSmall);
        assert_eq!(
            view(1, 2, usize::MAX).unwrap_err(),
            FrameError::LayoutOverflow
        );
        assert_eq!(view(2, 2, 12).unwrap_err(), FrameError::BufferTooShort);
        assert!(view(1, 1, usize::MAX).is_ok());
    }
}
