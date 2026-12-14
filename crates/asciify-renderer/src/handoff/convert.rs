use super::{Handoff, ProbeError, Usage};
use asciify_core::{FrameView, Ink, PixelFormat, RenderSettings};
use wgpu::util::DeviceExt;

pub(super) struct Conversion {
    pixels: wgpu::Buffer,
    config: wgpu::Buffer,
    pipeline: wgpu::ComputePipeline,
    bindings: wgpu::BindGroup,
}

// Eleven scalar settings and up to 95 ASCII code points, all little-endian.
const WORDS: usize = 11 + 95;

impl Conversion {
    pub(super) fn new(gpu: &Handoff, size: u64) -> Result<Self, ProbeError> {
        let device = &gpu.device;
        let limits = device.limits();
        if size > limits.max_buffer_size || size > limits.max_storage_buffer_binding_size {
            return Err(ProbeError::Unsupported);
        }
        let shader = device.create_shader_module(wgpu::include_wgsl!("convert.wgsl"));
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("Area sampling and ASCII quantization"),
            layout: None,
            module: &shader,
            entry_point: Some("convert"),
            compilation_options: Default::default(),
            cache: None,
        });
        if gpu.failed.load(std::sync::atomic::Ordering::Acquire) {
            return Err(ProbeError::Device);
        }
        let storage = |label, size| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage: Usage::STORAGE | Usage::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let pixels = storage("Packed source", size);
        let config = storage("Conversion settings", (WORDS * 4) as u64);
        let linear: Vec<_> = (0..256)
            .flat_map(|value| {
                let encoded = f64::from(value) / 255.0;
                let light = if encoded <= 0.04045 {
                    encoded / 12.92
                } else {
                    ((encoded + 0.055) / 1.055).powf(2.4)
                };
                (light as f32).to_le_bytes()
            })
            .collect();
        let lut = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Linear sRGB"),
            contents: &linear,
            usage: Usage::STORAGE,
        });
        let entries = [&pixels, &config, &lut, &gpu.cells]
            .into_iter()
            .enumerate()
            .map(|(binding, buffer)| wgpu::BindGroupEntry {
                binding: binding as u32,
                resource: buffer.as_entire_binding(),
            })
            .collect::<Vec<_>>();
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &entries,
        });
        Ok(Self {
            pixels,
            config,
            pipeline,
            bindings,
        })
    }

    pub(super) fn capacity(&self) -> u64 {
        self.pixels.size()
    }

    pub(super) fn encode(
        &self,
        gpu: &Handoff,
        frame: FrameView<'_>,
        settings: RenderSettings<'_>,
        encoder: &mut wgpu::CommandEncoder,
    ) -> Result<(), ProbeError> {
        let row = frame.width() as usize * 4;
        let bytes = wgpu::BufferSize::new(row as u64 * u64::from(frame.height()))
            .ok_or(ProbeError::Geometry)?;
        {
            // Copy only active bytes. Crops can start mid-row and use an odd stride.
            let mut upload = gpu
                .queue
                .write_buffer_with(&self.pixels, 0, bytes)
                .ok_or(ProbeError::Device)?;
            for y in 0..frame.height() {
                let start = y as usize * row;
                upload
                    .slice(start..start + row)
                    .copy_from_slice(frame.row(y).ok_or(ProbeError::Geometry)?);
            }
        }
        let grid = gpu.geometry.size();
        let dark = settings.ink() == Ink::DarkOnLight;
        let tone = settings.tone();
        let ramp = settings.ramp().as_str().as_bytes();
        let fields = [
            frame.width(),
            frame.height(),
            grid.columns(),
            grid.rows(),
            if frame.format() == PixelFormat::Rgba8 {
                0
            } else {
                16
            },
            (u32::from(dark) as f32).to_bits(),
            u32::from(tone.inverted() ^ dark),
            ramp.len() as u32,
            (tone.contrast() as f32).to_bits(),
            (tone.brightness() as f32).to_bits(),
            (tone.gamma().recip() as f32).to_bits(),
        ];
        let mut data = [0; WORDS * 4];
        for (word, value) in data.as_chunks_mut::<4>().0.iter_mut().zip(
            fields
                .into_iter()
                .chain(ramp.iter().copied().map(u32::from)),
        ) {
            word.copy_from_slice(&value.to_le_bytes());
        }
        gpu.queue.write_buffer(&self.config, 0, &data);
        encoder.clear_buffer(&gpu.cells, 0, None);
        let mut pass = encoder.begin_compute_pass(&Default::default());
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bindings, &[]);
        pass.dispatch_workgroups(grid.columns(), grid.rows(), 1);
        Ok(())
    }
}
