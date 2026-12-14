//! Frame conversion and readback for the optional GPU renderer and handoff probe.
//! One staging slot per probe. Construct and run on a background worker.

mod convert;

use asciify_core::{FrameView, RenderSettings};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};

use asciify_core::{CellGrid, GlyphMetrics, GridGeometry, Ink, MAX_FRAME_EDGE, MAX_FRAME_PIXELS};
use wgpu::{BufferUsages as Usage, util::DeviceExt};

use crate::{RgbaSurface, cpu::packed_atlas, rasterize};

/// What crosses from the GPU to the CPU.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Path {
    /// One ASCII byte per cell followed by CPU rasterization.
    Cells,
    /// A monochrome texture composited by the compute shader.
    Bitmap,
}

/// Recoverable errors in the optional handoff experiment.
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum ProbeError {
    /// The adapter or a device with the required capabilities was unavailable.
    Unsupported,
    /// Unsupported dimensions, metrics or a change of geometry.
    Geometry,
    /// The GPU reported a validation, allocation or device error.
    Device,
    /// A submission timed out or the buffer could not be mapped.
    Readback,
    /// Readback contained invalid glyphs or could not be rasterized.
    Raster,
}

impl std::fmt::Display for ProbeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Unsupported => "no compatible GPU device",
            Self::Geometry => "unsupported or changed grid geometry",
            Self::Device => "GPU device or pipeline failed",
            Self::Readback => "GPU readback failed or timed out",
            Self::Raster => "invalid cell data or raster allocation failure",
        })
    }
}
impl std::error::Error for ProbeError {}

#[derive(Debug)]
struct Layout {
    width: u32,
    height: u32,
    pitch: u32,
    cells: usize,
}

impl Layout {
    fn new(grid: GridGeometry) -> Result<Self, ProbeError> {
        let (width, height) = grid.raster_dimensions();
        if grid.metrics() != GlyphMetrics::REFERENCE
            || width.max(height) > MAX_FRAME_EDGE
            || u64::from(width) * u64::from(height) > MAX_FRAME_PIXELS
        {
            return Err(ProbeError::Geometry);
        }
        Ok(Self {
            width,
            height,
            pitch: (width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT),
            cells: grid.size().cell_count().next_multiple_of(4),
        })
    }

    fn bytes(&self, path: Path) -> u64 {
        match path {
            Path::Cells => self.cells as u64,
            Path::Bitmap => u64::from(self.pitch) * u64::from(self.height),
        }
    }
}

struct Compositor {
    pipeline: wgpu::ComputePipeline,
    bindings: wgpu::BindGroup,
    texture: wgpu::Texture,
    ink: wgpu::Buffer,
}

impl Compositor {
    fn new(device: &wgpu::Device, layout: &Layout, cells: &wgpu::Buffer) -> Self {
        let shader = device.create_shader_module(wgpu::include_wgsl!("handoff.wgsl"));
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("ASCII atlas"),
            layout: None,
            module: &shader,
            entry_point: Some("composite"),
            compilation_options: Default::default(),
            cache: None,
        });
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("ASCII bitmap"),
            size: wgpu::Extent3d {
                width: layout.width,
                height: layout.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = texture.create_view(&Default::default());
        let atlas = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("ASCII masks"),
            contents: &packed_atlas(),
            usage: Usage::STORAGE,
        });
        let ink = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Ink"),
            size: 4,
            usage: Usage::UNIFORM | Usage::COPY_DST,
            mapped_at_creation: false,
        });
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: cells.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: atlas.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: ink.as_entire_binding(),
                },
            ],
        });
        Self {
            pipeline,
            bindings,
            texture,
            ink,
        }
    }

    fn encode(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        grid: GridGeometry,
        output: &wgpu::Buffer,
        pitch: u32,
    ) {
        {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.bindings, &[]);
            pass.dispatch_workgroups(grid.size().columns(), grid.size().rows(), 1);
        }
        encoder.copy_texture_to_buffer(
            self.texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: output,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(pitch),
                    rows_per_image: None,
                },
            },
            self.texture.size(),
        );
    }
}

/// Serial GPU handoff experiment. Drop after a device or readback failure.
pub struct Handoff {
    device: wgpu::Device,
    queue: wgpu::Queue,
    adapter: String,
    failed: Arc<AtomicBool>,
    geometry: GridGeometry,
    layout: Layout,
    cells: wgpu::Buffer,
    staging: wgpu::Buffer,
    compositor: Option<Compositor>,
    conversion: Option<convert::Conversion>,
    upload: Vec<u8>,
    surface: RgbaSurface,
}

impl Handoff {
    /// Request a native device and allocate a fixed set of buffers for one geometry.
    pub fn new(geometry: GridGeometry, path: Path) -> Result<Self, ProbeError> {
        let layout = Layout::new(geometry)?;
        if wgpu::Instance::enabled_backend_features().is_empty() {
            return Err(ProbeError::Unsupported);
        }
        let instance = wgpu::Instance::default();
        let adapter = pollster::block_on(instance.request_adapter(&Default::default()))
            .map_err(|_| ProbeError::Unsupported)?;
        let info = adapter.get_info();
        let downlevel = adapter.get_downlevel_capabilities();
        if !downlevel
            .flags
            .contains(wgpu::DownlevelFlags::COMPUTE_SHADERS)
            || (path == Path::Bitmap
                && !adapter
                    .get_texture_format_features(wgpu::TextureFormat::Rgba8Unorm)
                    .allowed_usages
                    .contains(wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::COPY_SRC))
        {
            return Err(ProbeError::Unsupported);
        }
        let (device, queue) = pollster::block_on(adapter.request_device(&Default::default()))
            .map_err(|_| ProbeError::Unsupported)?;
        let limits = device.limits();
        if layout.width.max(layout.height) > limits.max_texture_dimension_2d
            || layout.bytes(path) > limits.max_buffer_size
        {
            return Err(ProbeError::Unsupported);
        }
        let failed = Arc::new(AtomicBool::new(false));
        let lost = failed.clone();
        device.set_device_lost_callback(move |_, _| lost.store(true, Ordering::Release));
        let error = failed.clone();
        device.on_uncaptured_error(Arc::new(move |cause: wgpu::Error| {
            eprintln!("GPU probe error: {cause}");
            error.store(true, Ordering::Release);
        }));
        let cells = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ASCII glyphs"),
            size: layout.cells as u64,
            mapped_at_creation: false,
            usage: Usage::STORAGE | Usage::COPY_DST | Usage::COPY_SRC,
        });
        let staging = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Readback"),
            size: layout.bytes(path),
            mapped_at_creation: false,
            usage: Usage::COPY_DST | Usage::MAP_READ,
        });
        let compositor = (path == Path::Bitmap).then(|| Compositor::new(&device, &layout, &cells));
        if failed.load(Ordering::Acquire) {
            return Err(ProbeError::Device);
        }
        Ok(Self {
            device,
            queue,
            failed,
            geometry,
            cells,
            staging,
            compositor,
            conversion: None,
            adapter: format!(
                "{:?} {} {} {}",
                info.backend, info.name, info.driver, info.driver_info
            ),
            upload: vec![0; layout.cells],
            layout,
            surface: RgbaSurface::new(1, 1).map_err(|_| ProbeError::Raster)?,
        })
    }

    /// Graphics API, adapter name and driver strings reported by wgpu.
    pub fn adapter(&self) -> &str {
        &self.adapter
    }

    /// Bytes in the single staging allocation, including alignment padding.
    pub fn staging_bytes(&self) -> u64 {
        self.staging.size()
    }

    /// Upload glyphs and return a tightly packed monochrome GPUI bitmap.
    /// Waits for async mapping on the caller's worker thread, never on the UI thread.
    pub fn render(&mut self, grid: CellGrid<'_>) -> Result<Vec<u8>, ProbeError> {
        if self.geometry != grid.geometry() {
            return Err(ProbeError::Geometry);
        }
        if self.failed.load(Ordering::Acquire) {
            return Err(ProbeError::Device);
        }
        let glyphs = grid.glyphs();
        self.upload[..glyphs.len()].copy_from_slice(glyphs);
        self.queue.write_buffer(&self.cells, 0, &self.upload);
        self.finish(
            self.device.create_command_encoder(&Default::default()),
            grid.ink(),
        )
    }

    pub(crate) fn geometry(&self) -> GridGeometry {
        self.geometry
    }

    pub(crate) fn render_frame(
        &mut self,
        frame: FrameView<'_>,
        settings: RenderSettings<'_>,
    ) -> Result<Vec<u8>, ProbeError> {
        if self.failed.load(Ordering::Acquire) {
            return Err(ProbeError::Device);
        }
        let bytes = u64::from(frame.width()) * u64::from(frame.height()) * 4;
        if self
            .conversion
            .as_ref()
            .is_none_or(|c| c.capacity() < bytes)
        {
            self.conversion = Some(convert::Conversion::new(self, bytes)?);
        }
        if self.failed.load(Ordering::Acquire) {
            return Err(ProbeError::Device);
        }
        let mut encoder = self.device.create_command_encoder(&Default::default());
        self.conversion.as_ref().ok_or(ProbeError::Device)?.encode(
            self,
            frame,
            settings,
            &mut encoder,
        )?;
        self.finish(encoder, settings.ink())
    }

    #[cfg(test)]
    pub(crate) fn destroy_device(&self) {
        self.device.destroy();
        self.device
            .poll(wgpu::PollType::Poll)
            .expect("poll destroyed device");
    }

    fn finish(
        &mut self,
        mut encoder: wgpu::CommandEncoder,
        ink: Ink,
    ) -> Result<Vec<u8>, ProbeError> {
        if let Some(pass) = &self.compositor {
            let dark = u32::from(ink == Ink::DarkOnLight);
            self.queue.write_buffer(&pass.ink, 0, &dark.to_le_bytes());
            pass.encode(
                &mut encoder,
                self.geometry,
                &self.staging,
                self.layout.pitch,
            );
        } else {
            encoder.copy_buffer_to_buffer(&self.cells, 0, &self.staging, 0, self.staging.size());
        }
        let submission = self
            .queue
            .submit([encoder.finish()])
            .ok_or(ProbeError::Device)?;
        let slice = self.staging.slice(..);
        let (tx, rx) = mpsc::sync_channel(1);
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = tx.try_send(result);
        });
        let poll = self.device.poll(wgpu::PollType::Wait {
            submission_index: Some(submission),
            timeout: Some(Duration::from_secs(5)),
        });
        if poll.is_err() || !matches!(rx.try_recv(), Ok(Ok(()))) {
            self.failed.store(true, Ordering::Release);
            return Err(ProbeError::Readback);
        }
        // Drop the view before unmapping even if validation or rasterization fails.
        let result = (|| {
            let mapped = slice.get_mapped_range().map_err(|_| ProbeError::Readback)?;
            if self.failed.load(Ordering::Acquire) {
                return Err(ProbeError::Device);
            }
            if self.compositor.is_some() {
                unpack(&mapped, &self.layout)
            } else {
                #[cfg(test)]
                self.upload.copy_from_slice(&mapped);
                let cells = CellGrid::new(
                    self.geometry,
                    ink,
                    &mapped[..self.geometry.size().cell_count()],
                )
                .map_err(|_| ProbeError::Raster)?;
                rasterize(cells, &mut self.surface).map_err(|_| ProbeError::Raster)?;
                // Monochrome RGBA and BGRA have identical channel bytes.
                Ok(self.surface.pixels().to_vec())
            }
        })();
        self.staging.unmap();
        result
    }
}

fn unpack(mapped: &[u8], layout: &Layout) -> Result<Vec<u8>, ProbeError> {
    if mapped.len() as u64 != layout.bytes(Path::Bitmap) {
        return Err(ProbeError::Readback);
    }
    let row = layout.width as usize * 4;
    let mut pixels = Vec::new();
    pixels
        .try_reserve_exact(row * layout.height as usize)
        .map_err(|_| ProbeError::Raster)?;
    for line in mapped.chunks_exact(layout.pitch as usize) {
        pixels.extend_from_slice(&line[..row]);
    }
    Ok(pixels)
}

#[cfg(test)]
mod tests {
    use super::*;
    use asciify_core::GridSize;

    fn geometry(columns: u32, rows: u32) -> GridGeometry {
        GridGeometry::new(
            GridSize::new(columns, rows).unwrap(),
            GlyphMetrics::REFERENCE,
        )
    }

    #[test]
    fn readback_limits_and_padding_are_checked() {
        let reference = Layout::new(geometry(160, 45)).unwrap();
        assert_eq!(reference.bytes(Path::Cells), 7200);
        assert_eq!(reference.bytes(Path::Bitmap), 3_686_400);
        let tiny = Layout::new(geometry(1, 1)).unwrap();
        assert_eq!(tiny.bytes(Path::Cells), 4);
        assert_eq!(tiny.bytes(Path::Bitmap), 4096);
        let mut padded = vec![0xff; 4096];
        for (n, row) in padded.chunks_exact_mut(tiny.pitch as usize).enumerate() {
            row[..32].fill(n as u8);
        }
        assert_eq!(
            unpack(&padded, &tiny).unwrap(),
            (0..16).flat_map(|y| [y; 32]).collect::<Vec<u8>>()
        );
        assert_eq!(unpack(&padded[..4095], &tiny), Err(ProbeError::Readback));
        assert_eq!(
            Layout::new(geometry(1, 513)).unwrap_err(),
            ProbeError::Geometry
        );
        assert_eq!(
            Layout::new(geometry(1024, 129)).unwrap_err(),
            ProbeError::Geometry
        );
    }

    #[test]
    #[ignore = "requires a native GPU adapter"]
    fn gpu_bins_match_cpu_at_and_around_thresholds() {
        use asciify_core::{CpuConverter, GlyphRamp, PixelFormat, Tone};
        let mut cpu = CpuConverter::default();
        let mut gpu = Handoff::new(geometry(1, 1), Path::Cells).unwrap();
        let frame = FrameView::new(&[0, 0, 0, 255], 1, 1, 4, PixelFormat::Rgba8).unwrap();
        let printable: String = (' '..='~').collect();
        for ramp in ["@", " .+#", printable.as_str()] {
            for boundary in 0..=ramp.len() {
                for offset in [-0.000_001, 0.0, 0.000_001] {
                    let value = (boundary as f64 / ramp.len() as f64 + offset).clamp(0.0, 1.0);
                    let settings = RenderSettings::new(
                        1,
                        1,
                        GlyphMetrics::REFERENCE,
                        GlyphRamp::new(ramp).unwrap(),
                        Tone::new(value, 1.0, 1.0, false).unwrap(),
                        Ink::LightOnDark,
                    )
                    .unwrap();
                    let expected = cpu.convert(frame, settings).unwrap().glyphs()[0];
                    gpu.render_frame(frame, settings).unwrap();
                    let actual = gpu.upload[0];
                    // Binary quarter steps are exact. A non-binary boundary
                    // can round to either adjacent bin in f32 versus f64.
                    if offset == 0.0 && ramp.len() == 95 {
                        assert!(
                            expected.abs_diff(actual) <= 1,
                            "{boundary} {expected} {actual}"
                        );
                    } else {
                        assert_eq!(actual, expected, "{value} with {} bins", ramp.len());
                    }
                }
            }
        }
    }

    #[test]
    #[ignore = "requires a native GPU adapter"]
    fn gpu_readback_matches_reference() {
        // Both the final word and every texture row need padding.
        let shape = geometry(19, 5);
        let mut glyphs: Vec<u8> = (32..=126).collect();
        let mut reference = RgbaSurface::new(1, 1).unwrap();
        for path in [Path::Cells, Path::Bitmap] {
            let mut gpu = Handoff::new(shape, path).unwrap();
            println!("{path:?} {} staging={}", gpu.adapter(), gpu.staging_bytes());
            for ink in [Ink::LightOnDark, Ink::DarkOnLight, Ink::LightOnDark] {
                glyphs.rotate_left(7);
                let grid = CellGrid::new(shape, ink, &glyphs).unwrap();
                rasterize(grid, &mut reference).unwrap();
                let pixels = gpu.render(grid).unwrap();
                assert_eq!(pixels.len(), reference.pixels().len());
                assert_eq!(
                    pixels
                        .iter()
                        .zip(reference.pixels())
                        .position(|(a, b)| a != b),
                    None
                );
            }
            let wrong = CellGrid::new(geometry(1, 1), Ink::LightOnDark, b"@").unwrap();
            assert_eq!(gpu.render(wrong), Err(ProbeError::Geometry));
        }
    }
}
