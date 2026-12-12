use std::{error::Error, io, sync::Arc, time::Duration};

use asciify_core::{
    CpuConverter, Frame, FrameError, FrameView, GridSize, Ink, PixelFormat, RenderSettings,
};
use asciify_renderer::{RasterError, RgbaSurface, rasterize};
use gpui::RenderImage;

pub(crate) type PreviewError = Box<dyn Error + Send + Sync>;

pub(crate) struct Preview {
    pub(crate) image: Arc<RenderImage>,
    pub(crate) input: (u32, u32),
    pub(crate) grid: GridSize,
    pub(crate) ink: Ink,
    pub(crate) processing: Duration,
}

pub(crate) struct PreviewRenderer {
    converter: CpuConverter,
    surface: RgbaSurface,
}

impl PreviewRenderer {
    pub(crate) fn new() -> Result<Self, RasterError> {
        Ok(Self {
            converter: CpuConverter::default(),
            surface: RgbaSurface::new(1, 1)?,
        })
    }

    pub(crate) fn render(
        &mut self,
        input: FrameView<'_>,
        settings: RenderSettings<'_>,
    ) -> Result<Preview, PreviewError> {
        let started = std::time::Instant::now();
        let cells = self.converter.convert(input, settings)?;
        rasterize(cells, &mut self.surface)?;
        let (width, height) = self.surface.dimensions();
        let mut bgra = self.surface.pixels().to_vec();
        // GPUI reads BGRA bytes from the image buffer without a channel conversion.
        for pixel in bgra.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
        let bytes = image::RgbaImage::from_raw(width, height, bgra).ok_or_else(|| {
            io::Error::other("preview buffer does not match the raster dimensions")
        })?;
        Ok(Preview {
            image: Arc::new(RenderImage::new([image::Frame::new(bytes)])),
            input: (input.width(), input.height()),
            grid: cells.geometry().size(),
            ink: cells.ink(),
            processing: started.elapsed(),
        })
    }
}

/// A synthetic local sample with smooth tones, texture and high-contrast edges.
pub(crate) fn orbital_sample(phase: u32) -> Result<Frame, FrameError> {
    const WIDTH: u32 = 640;
    const HEIGHT: u32 = 400;
    let bytes = (0..HEIGHT)
        .flat_map(|y| {
            (0..WIDTH).flat_map(move |x| {
                let px = (f64::from(x) - 320.0) / 160.0;
                let py = (f64::from(y) - 185.0) / 160.0;
                let radius_squared = px * px + py * py;
                let tilted_y = py + 0.30 * px;
                let ring_radius = (px * px + (tilted_y * 3.8).powi(2)).sqrt();
                let ring_tone = if (0.88..1.74).contains(&ring_radius) {
                    let bands = (ring_radius * 40.0 + f64::from(phase) * 0.1).sin() * 0.10;
                    (0.56 + bands) * (1.0 - (ring_radius - 1.24).abs() * 0.7)
                } else {
                    0.0
                };
                let hash = x.wrapping_mul(3_747_613_937) ^ y.wrapping_mul(668_265_263);
                let stars = if hash.rotate_left(13).wrapping_mul(1_274_126_177) % 521 == 0 {
                    0.42
                } else {
                    0.018
                };
                let tone = if radius_squared < 0.65 && (tilted_y < 0.0 || ring_tone == 0.0) {
                    let z = (1.0 - radius_squared / 0.65).sqrt();
                    let diffuse = (0.77 * z - 0.52 * px - 0.32 * py).clamp(0.0, 1.0);
                    let clouds = (py * 28.0 + px * 1.9 + (px * 7.0).sin() * 0.55).sin() * 0.13;
                    0.07 + diffuse * (0.76 + clouds)
                } else {
                    stars + ring_tone
                };
                let gray = (tone.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0) as u8;
                [gray, gray, gray, 255]
            })
        })
        .collect();
    Frame::new(bytes, WIDTH, HEIGHT, WIDTH as usize * 4, PixelFormat::Rgba8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_produces_a_single_render_image_with_measured_geometry() {
        let mut renderer = PreviewRenderer::new().unwrap();
        let frame = orbital_sample(0).unwrap();
        let result = renderer
            .render(frame.view(), RenderSettings::default())
            .unwrap();
        assert_eq!(result.input, (640, 400));
        assert_eq!((result.grid.columns(), result.grid.rows()), (160, 50));
        assert_eq!(result.image.frame_count(), 1);
        let size = result.image.size(0);
        assert_eq!((size.width.0, size.height.0), (1_280, 800));
        let bytes = result.image.as_bytes(0).unwrap();
        assert!(bytes.iter().step_by(4).any(|&byte| byte > 0));
        assert!(bytes.iter().step_by(4).any(|&byte| byte == 0));
    }
}
