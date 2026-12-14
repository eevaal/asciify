//! Serial handoff benchmark. Time only the path from validated cells to paint.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use asciify_core::{CellGrid, DEFAULT_RAMP, GlyphMetrics, GridGeometry, GridSize, Ink};
use asciify_renderer::{
    RgbaSurface,
    handoff::{Handoff, Path},
    rasterize,
};
use gpui::{AppContext, AsyncApp, RenderImage, WindowHandle};

use crate::{preview::Preview, smoke::Probe, studio::Studio};

const WARMUP: usize = 10;
const SAMPLES: usize = 120;

struct Worker {
    path: Option<Path>,
    geometry: GridGeometry,
    gpu: Option<Handoff>,
    reference: RgbaSurface,
    glyphs: Vec<u8>,
}

impl Worker {
    fn new(path: Option<Path>) -> Result<Self, String> {
        let size = GridSize::new(160, 45).map_err(|e| e.to_string())?;
        let geometry = GridGeometry::new(size, GlyphMetrics::REFERENCE);
        let gpu = path
            .map(|p| Handoff::new(geometry, p))
            .transpose()
            .map_err(|e| e.to_string())?;
        if let Some(gpu) = &gpu {
            println!(
                "Adapter {} staging={} bytes",
                gpu.adapter(),
                gpu.staging_bytes()
            );
        }
        let reference = RgbaSurface::new(1, 1).map_err(|e| e.to_string())?;
        Ok(Self {
            path,
            geometry,
            gpu,
            reference,
            glyphs: vec![0; size.cell_count()],
        })
    }

    fn frame(&mut self, phase: usize) -> Result<(Preview, Instant), String> {
        let ramp = DEFAULT_RAMP.as_bytes();
        for (i, glyph) in self.glyphs.iter_mut().enumerate() {
            *glyph = ramp[((i % 160 + phase) / 4 + i / 160) % ramp.len()];
        }
        let ink = Ink::LightOnDark;
        let cells = CellGrid::new(self.geometry, ink, &self.glyphs).map_err(|e| e.to_string())?;
        let start = Instant::now();
        let pixels = if let Some(gpu) = &mut self.gpu {
            let pixels = gpu.render(cells).map_err(|e| e.to_string())?;
            if phase < WARMUP {
                rasterize(cells, &mut self.reference).map_err(|e| e.to_string())?;
                if pixels != self.reference.pixels() {
                    return Err("GPU handoff differs from CPU reference".into());
                }
            }
            pixels
        } else {
            rasterize(cells, &mut self.reference).map_err(|e| e.to_string())?;
            self.reference.pixels().to_vec()
        };
        let (width, height) = self.geometry.raster_dimensions();
        let bytes =
            image::RgbaImage::from_raw(width, height, pixels).ok_or("invalid handoff output")?;
        let image = Arc::new(RenderImage::new([image::Frame::new(bytes)]));
        Ok((
            Preview {
                backend: self
                    .path
                    .map(asciify_renderer::Backend::Gpu)
                    .unwrap_or_default(),
                image,
                grid: self.geometry.size(),
                input: (width, height),
                ink,
                processing: start.elapsed(),
            },
            start,
        ))
    }
}

fn report(label: &str, times: &mut [Duration]) {
    times.sort_unstable();
    let ms = [50, 95, 99].map(|p| times[(times.len() * p).div_ceil(100) - 1].as_secs_f64() * 1000.);
    println!("{label} p50/p95/p99 ms {ms:.3?}");
}

pub(crate) async fn run(
    handle: WindowHandle<Studio>,
    cx: &mut AsyncApp,
    probe: &Probe,
) -> Result<(), String> {
    for (label, path) in [
        ("CPU raster", None),
        ("GPU cell readback + CPU raster", Some(Path::Cells)),
        ("GPU raster + bitmap readback", Some(Path::Bitmap)),
    ] {
        println!("{label} · 160 x 45 cells · 1280 x 720 · {SAMPLES} samples");
        let mut worker = cx
            .background_spawn(async move { Worker::new(path) })
            .await?;
        let mut processing = Vec::with_capacity(SAMPLES);
        let mut submission = Vec::with_capacity(SAMPLES);
        let mut paint = Vec::with_capacity(SAMPLES);
        for phase in 0..WARMUP + SAMPLES {
            let (returned, result) = cx
                .background_spawn(async move {
                    let result = worker.frame(phase);
                    (worker, result)
                })
                .await;
            worker = returned;
            let (preview, start) = result?;
            let id = preview.image.id;
            let elapsed = preview.processing;
            handle
                .update(cx, |studio, window, cx| {
                    probe.handoff.set(Some(label));
                    studio.replace_preview(preview, window);
                    cx.notify();
                })
                .map_err(|e| e.to_string())?;
            // Never queue another image until the first successful paint of this ID.
            let (end, paint_time) = loop {
                if probe.painted.get() == Some(id) {
                    break probe.paint_timing.take().ok_or("missing paint timing")?;
                }
                if start.elapsed() > Duration::from_secs(5) {
                    return Err("handoff paint timed out. Keep the test window visible.".into());
                }
                cx.background_executor()
                    .timer(Duration::from_millis(1))
                    .await;
            };
            if phase >= WARMUP {
                processing.push(elapsed);
                submission.push(end - start);
                paint.push(paint_time);
            }
        }
        cx.background_spawn(async move { drop(worker) }).await;
        report("worker", &mut processing);
        report("paint_image", &mut paint);
        report("through GPUI paint", &mut submission);
    }
    Ok(())
}
