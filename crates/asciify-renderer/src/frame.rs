use asciify_core::{CpuConverter, FrameView, RenderSettings};

#[cfg(feature = "gpu")]
use crate::handoff::{Handoff, Path, ProbeError};
use crate::{RasterError, RgbaSurface, rasterize};

/// The requested or effective engine for one rendering session.
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backend {
    /// CPU reference conversion and rasterization.
    #[default]
    Cpu,
    /// GPU conversion with the specified readback strategy.
    #[cfg(feature = "gpu")]
    Gpu(Path),
    /// GPU disabled for this session after a recoverable error.
    #[cfg(feature = "gpu")]
    Fallback(ProbeError),
}

impl Backend {
    /// Short status text for the last completed frame.
    pub fn label(self) -> &'static str {
        match self {
            Self::Cpu => "CPU",
            #[cfg(feature = "gpu")]
            Self::Gpu(Path::Cells) => "GPU · cells",
            #[cfg(feature = "gpu")]
            Self::Gpu(Path::Bitmap) => "GPU · bitmap",
            #[cfg(feature = "gpu")]
            Self::Fallback(_) => "CPU · fallback",
        }
    }
}

/// Reusable worker state. A GPU failure retries the same input on the CPU
/// and disables GPU attempts until a new renderer is created.
pub struct FrameRenderer {
    backend: Backend,
    cpu: CpuConverter,
    surface: RgbaSurface,
    #[cfg(feature = "gpu")]
    gpu: Option<Handoff>,
}

impl FrameRenderer {
    /// Create a renderer. GPU initialization is deferred to the first frame.
    pub fn new(backend: Backend) -> Result<Self, RasterError> {
        Ok(Self {
            backend,
            cpu: CpuConverter::default(),
            surface: RgbaSurface::new(1, 1)?,
            #[cfg(feature = "gpu")]
            gpu: None,
        })
    }

    /// Effective engine, including the reason for any automatic CPU recovery.
    pub fn backend(&self) -> Backend {
        self.backend
    }

    /// Return owned, tightly packed monochrome RGBA bytes at the fitted grid size.
    /// Run on a worker thread. GPU readback waits for a bounded device poll.
    pub fn render(
        &mut self,
        frame: FrameView<'_>,
        settings: RenderSettings<'_>,
    ) -> Result<Vec<u8>, RasterError> {
        #[cfg(feature = "gpu")]
        if let Backend::Gpu(path) = self.backend {
            match self.accelerate(frame, settings, path) {
                Ok(pixels) => return Ok(pixels),
                Err(reason) => {
                    self.gpu = None;
                    self.backend = Backend::Fallback(reason);
                }
            }
        }
        let cells = self
            .cpu
            .convert(frame, settings)
            .map_err(RasterError::Allocation)?;
        rasterize(cells, &mut self.surface)?;
        Ok(self.surface.pixels().to_vec())
    }

    #[cfg(feature = "gpu")]
    fn accelerate(
        &mut self,
        frame: FrameView<'_>,
        settings: RenderSettings<'_>,
        path: Path,
    ) -> Result<Vec<u8>, ProbeError> {
        let geometry = asciify_core::GridGeometry::fit(frame, settings);
        if self
            .gpu
            .as_ref()
            .is_none_or(|gpu| gpu.geometry() != geometry)
        {
            self.gpu = None;
            let gpu = Handoff::new(geometry, path)?;
            self.gpu = Some(gpu);
        }
        self.gpu
            .as_mut()
            .ok_or(ProbeError::Device)?
            .render_frame(frame, settings)
    }
}

#[cfg(all(test, feature = "gpu"))]
mod tests {
    use super::*;
    use asciify_core::{GlyphMetrics, GlyphRamp, Ink, PixelFormat, Tone};

    fn compare(
        cpu: &mut FrameRenderer,
        gpu: &mut FrameRenderer,
        frame: FrameView<'_>,
        settings: RenderSettings<'_>,
    ) {
        let expected = cpu.render(frame, settings).unwrap();
        let actual = gpu.render(frame, settings).unwrap();
        assert_eq!(actual.len(), expected.len());
        assert_eq!(
            actual.iter().zip(expected).position(|(a, b)| *a != b),
            None,
            "{settings:?}"
        );
    }

    #[test]
    #[ignore = "requires a native GPU adapter"]
    fn reference_pattern_matches_at_preview_scales() {
        // The same BGRA wave and initial phase as the paced Studio source.
        let mut cpu = FrameRenderer::new(Backend::Cpu).unwrap();
        let mut cells = FrameRenderer::new(Backend::Gpu(Path::Cells)).unwrap();
        let mut bitmap = FrameRenderer::new(Backend::Gpu(Path::Bitmap)).unwrap();
        for (width, height, columns) in [
            (1280, 720, 80),
            (1920, 1080, 160),
            (3840, 2160, 160),
            (3840, 2160, 240),
            (1280, 720, 240),
        ] {
            let mut bytes = vec![0; width * height * 4];
            for (y, row) in bytes.chunks_exact_mut(width * 4).enumerate() {
                for (x, pixel) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                    let wave = (x as u8).wrapping_add(17);
                    *pixel = [wave, y as u8, wave ^ y as u8, 255];
                }
            }
            let frame = FrameView::new(
                &bytes,
                width as u32,
                height as u32,
                width * 4,
                PixelFormat::Bgra8,
            )
            .unwrap();
            let settings = RenderSettings::new(
                columns,
                240,
                GlyphMetrics::REFERENCE,
                GlyphRamp::default(),
                Tone::default(),
                Ink::LightOnDark,
            )
            .unwrap();
            println!("Comparing {width}x{height} at {columns} columns");
            compare(&mut cpu, &mut cells, frame, settings);
            compare(&mut cpu, &mut bitmap, frame, settings);
            assert_eq!(cells.backend(), Backend::Gpu(Path::Cells));
            assert_eq!(bitmap.backend(), Backend::Gpu(Path::Bitmap));
        }
    }

    #[test]
    #[ignore = "requires a native GPU adapter"]
    fn gpu_conversion_and_loss_recovery() {
        let bytes: Vec<u8> = (0..(37 * 19 * 4 + 19))
            .map(|n| (n * 79 + n / 5) as u8)
            .collect();
        let mut cpu = FrameRenderer::new(Backend::Cpu).unwrap();
        for path in [Path::Cells, Path::Bitmap] {
            let backend = Backend::Gpu(path);
            let mut gpu = FrameRenderer::new(backend).unwrap();
            for format in [PixelFormat::Rgba8, PixelFormat::Bgra8] {
                let frame = FrameView::new(&bytes, 37, 19, 149, format)
                    .unwrap()
                    .crop(2, 1, 31, 17)
                    .unwrap();
                for ink in [Ink::DarkOnLight, Ink::LightOnDark] {
                    for tone in [Tone::default(), Tone::new(-0.12, 1.4, 1.9, true).unwrap()] {
                        let settings = RenderSettings::new(
                            13,
                            8,
                            GlyphMetrics::REFERENCE,
                            GlyphRamp::default(),
                            tone,
                            ink,
                        )
                        .unwrap();
                        compare(&mut cpu, &mut gpu, frame, settings);
                        assert_eq!(gpu.backend(), backend);
                    }
                }
            }
            let frame = FrameView::new(&bytes, 37, 19, 149, PixelFormat::Bgra8).unwrap();
            let settings = RenderSettings::default();
            compare(&mut cpu, &mut gpu, frame, settings);
            assert_eq!(gpu.backend(), backend);
            let device = gpu.gpu.as_ref().unwrap();
            println!("{path:?} {}", device.adapter());
            device.destroy_device();
            compare(&mut cpu, &mut gpu, frame, settings);
            assert!(matches!(gpu.backend(), Backend::Fallback(_)));
            assert!(gpu.gpu.is_none());
            compare(&mut cpu, &mut gpu, frame, settings);
            assert!(matches!(gpu.backend(), Backend::Fallback(_)));
        }
    }
}
