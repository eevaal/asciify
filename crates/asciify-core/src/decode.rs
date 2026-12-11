use std::{
    fmt,
    io::{self, Cursor, Read},
};

use image::{DynamicImage, ImageDecoder, ImageError, ImageFormat, ImageReader, Limits};
use moxcms::{CmsError, ColorProfile, DataColorSpace, Layout, TransformOptions};

use crate::{Frame, FrameError, MAX_FRAME_EDGE, PixelFormat, frame::validate_dimensions};

/// Largest encoded PNG or JPEG accepted by the static reader.
pub const MAX_ENCODED_BYTES: usize = 32 * 1024 * 1024;
const MAX_ICC_BYTES: usize = 1024 * 1024;
const DECODER_ALLOCATION_BUDGET: u64 = 128 * 1024 * 1024;

/// An error reading or normalizing static image data.
#[derive(Debug)]
pub enum DecodeError {
    /// The encoded stream exceeds the input byte limit.
    InputTooLarge,
    /// The input signature is neither PNG nor JPEG.
    UnsupportedFormat,
    /// The embedded profile is too large or does not describe RGB samples.
    UnsupportedColorProfile,
    /// The input stream could not be read.
    Io(io::Error),
    /// The codec could not decode the image within its constraints.
    Codec(ImageError),
    /// The image dimensions or pixel layout exceed the CPU frame limits.
    Frame(FrameError),
    /// An embedded RGB profile could not be parsed or converted.
    Color(CmsError),
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InputTooLarge => f.write_str("encoded image exceeds 32 MiB"),
            Self::UnsupportedFormat => f.write_str("expected a PNG or JPEG image"),
            Self::UnsupportedColorProfile => {
                f.write_str("expected an RGB ICC profile of at most 1 MiB")
            }
            Self::Io(error) => write!(f, "could not read image: {error}"),
            Self::Codec(error) => write!(f, "could not decode image: {error}"),
            Self::Frame(error) => write!(f, "invalid image frame: {error}"),
            Self::Color(error) => write!(f, "could not convert ICC profile to sRGB: {error}"),
        }
    }
}

impl std::error::Error for DecodeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Codec(error) => Some(error),
            Self::Frame(error) => Some(error),
            Self::Color(error) => Some(error),
            _ => None,
        }
    }
}

/// Read a bounded PNG or JPEG from the current stream position.
pub fn decode_reader(reader: impl Read) -> Result<Frame, DecodeError> {
    let mut encoded = Vec::new();
    reader
        .take(MAX_ENCODED_BYTES as u64 + 1)
        .read_to_end(&mut encoded)
        .map_err(DecodeError::Io)?;
    decode_image(&encoded)
}

/// Decode the first image as tightly packed, oriented sRGB RGBA8 with straight alpha.
///
/// The codec is selected from the signature. RGB ICC profiles within the size
/// limit are converted to sRGB. Otherwise, unprofiled samples are interpreted as sRGB.
pub fn decode_image(encoded: &[u8]) -> Result<Frame, DecodeError> {
    if encoded.len() > MAX_ENCODED_BYTES {
        return Err(DecodeError::InputTooLarge);
    }
    let format = match image::guess_format(encoded) {
        Ok(format @ (ImageFormat::Png | ImageFormat::Jpeg)) => format,
        _ => return Err(DecodeError::UnsupportedFormat),
    };

    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_FRAME_EDGE);
    limits.max_image_height = Some(MAX_FRAME_EDGE);
    limits.max_alloc = Some(DECODER_ALLOCATION_BUDGET);
    let mut reader = ImageReader::with_format(Cursor::new(encoded), format);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(DecodeError::Codec)?;
    let (width, height) = decoder.dimensions();
    validate_dimensions(width, height).map_err(DecodeError::Frame)?;
    let orientation = decoder.orientation().map_err(DecodeError::Codec)?;
    let profile = decoder.icc_profile().map_err(DecodeError::Codec)?;

    let mut decoded = DynamicImage::from_decoder(decoder).map_err(DecodeError::Codec)?;
    decoded.apply_orientation(orientation);
    let rgba = decoded.into_rgba8();
    let (width, height) = rgba.dimensions();
    let mut bytes = rgba.into_raw();
    if let Some(profile) = profile {
        apply_rgb_profile(&profile, &mut bytes)?;
    }
    Frame::new(bytes, width, height, width as usize * 4, PixelFormat::Rgba8)
        .map_err(DecodeError::Frame)
}

fn apply_rgb_profile(profile: &[u8], rgba: &mut [u8]) -> Result<(), DecodeError> {
    if profile.len() > MAX_ICC_BYTES {
        return Err(DecodeError::UnsupportedColorProfile);
    }
    let source = ColorProfile::new_from_slice(profile).map_err(DecodeError::Color)?;
    if source.color_space != DataColorSpace::Rgb {
        return Err(DecodeError::UnsupportedColorProfile);
    }
    let transform = source
        .create_in_place_transform_8bit(
            Layout::Rgba,
            &ColorProfile::new_srgb(),
            TransformOptions::default(),
        )
        .map_err(DecodeError::Color)?;
    transform.transform(rgba).map_err(DecodeError::Color)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{
        ExtendedColorType, ImageEncoder,
        codecs::{jpeg::JpegEncoder, png::PngEncoder},
    };

    const ROTATE_90_EXIF: [u8; 26] = [
        b'I', b'I', 42, 0, 8, 0, 0, 0, 1, 0, 0x12, 1, 3, 0, 1, 0, 0, 0, 6, 0, 0, 0, 0, 0, 0, 0,
    ];

    #[test]
    fn png_preserves_alpha_and_honors_orientation() {
        let mut bytes = Vec::new();
        let mut encoder = PngEncoder::new(&mut bytes);
        encoder.set_exif_metadata(ROTATE_90_EXIF.to_vec()).unwrap();
        encoder
            .write_image(
                &[255, 0, 0, 128, 0, 255, 0, 64],
                2,
                1,
                ExtendedColorType::Rgba8,
            )
            .unwrap();
        let image = decode_reader(Cursor::new(bytes)).unwrap();
        let view = image.view();
        assert_eq!((view.width(), view.height()), (1, 2));
        assert_eq!(view.row(0), Some([255, 0, 0, 128].as_slice()));
        assert_eq!(view.row(1), Some([0, 255, 0, 64].as_slice()));
    }

    #[test]
    fn jpeg_uses_exif_and_becomes_opaque_rgba() {
        let mut bytes = Vec::new();
        let mut encoder = JpegEncoder::new_with_quality(&mut bytes, 95);
        encoder.set_exif_metadata(ROTATE_90_EXIF.to_vec()).unwrap();
        encoder
            .encode(&[20, 220], 2, 1, ExtendedColorType::L8)
            .unwrap();
        let image = decode_image(&bytes).unwrap();
        let view = image.view();
        assert_eq!((view.width(), view.height()), (1, 2));
        let dark = view.row(0).unwrap();
        let light = view.row(1).unwrap();
        assert!(dark[0] < 30 && light[0] > 210);
        assert_eq!((dark[3], light[3]), (255, 255));
    }

    #[test]
    fn embedded_wide_gamut_rgb_is_transformed_without_changing_alpha() {
        let mut bytes = Vec::new();
        let mut encoder = PngEncoder::new(&mut bytes);
        encoder
            .set_icc_profile(ColorProfile::new_display_p3().encode().unwrap())
            .unwrap();
        encoder
            .write_image(&[160, 100, 70, 91], 1, 1, ExtendedColorType::Rgba8)
            .unwrap();
        let frame = decode_image(&bytes).unwrap();
        let pixel = frame.view().row(0).unwrap();
        assert!(pixel[0] > 165 && pixel[1] < 100);
        assert_eq!(pixel[3], 91);
    }

    #[test]
    fn invalid_formats_truncated_files_and_overlong_streams_fail() {
        assert!(matches!(
            decode_image(b"GIF89a"),
            Err(DecodeError::UnsupportedFormat)
        ));
        assert!(matches!(
            decode_image(b"\x89PNG\r\n\x1a\n"),
            Err(DecodeError::Codec(_))
        ));
        let mut reader = io::repeat(0).take(MAX_ENCODED_BYTES as u64 + 2);
        assert!(matches!(
            decode_reader(&mut reader),
            Err(DecodeError::InputTooLarge)
        ));
        assert_eq!(reader.limit(), 1);
    }

    #[test]
    fn png_dimensions_are_checked_before_pixel_decode() {
        let mut bytes = Vec::new();
        PngEncoder::new(&mut bytes)
            .write_image(&[0, 0, 0, 0], 1, 1, ExtendedColorType::Rgba8)
            .unwrap();

        // Rewrite the dimensions and update the IHDR CRC. Keep the 1x1 IDAT to
        // distinguish an early dimensions error from a pixel decode error.
        fn change_size(bytes: &mut [u8], width: u32, height: u32) {
            bytes[16..20].copy_from_slice(&width.to_be_bytes());
            bytes[20..24].copy_from_slice(&height.to_be_bytes());
            let mut crc = u32::MAX;
            for byte in &bytes[12..29] {
                crc ^= u32::from(*byte);
                for _ in 0..8 {
                    crc = (crc >> 1) ^ (0xedb8_8320 & 0u32.wrapping_sub(crc & 1));
                }
            }
            bytes[29..33].copy_from_slice(&(!crc).to_be_bytes());
        }

        change_size(&mut bytes, MAX_FRAME_EDGE + 1, 1);
        assert!(matches!(
            decode_image(&bytes),
            Err(DecodeError::Codec(ImageError::Limits(_)))
        ));
        change_size(&mut bytes, MAX_FRAME_EDGE, MAX_FRAME_EDGE);
        assert!(matches!(
            decode_image(&bytes),
            Err(DecodeError::Frame(FrameError::DimensionsExceeded))
        ));
    }
}
