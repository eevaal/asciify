//! Release-mode stage timings on seeded synthetic RGBA images.

use std::{error::Error, hint::black_box, time::Instant};

use asciify_core::{
    CpuConverter, Frame, GlyphMetrics, GlyphRamp, Ink, PixelFormat, RenderSettings, Tone,
    decode_image,
};
use asciify_renderer::{RgbaSurface, rasterize};
use image::{ExtendedColorType, ImageEncoder, codecs::png::PngEncoder};

const WARMUP: usize = 10;
const SAMPLES: usize = 60;

const CASES: [(u32, u32, u32); 3] = [(1_280, 720, 80), (1_920, 1_080, 160), (3_840, 2_160, 240)];

fn main() -> Result<(), Box<dyn Error>> {
    println!("CPU reference benchmark ({WARMUP} warmups, {SAMPLES} measured samples per stage)");
    for (width, height, columns) in CASES {
        run_case(width, height, columns)?;
    }
    Ok(())
}

fn run_case(width: u32, height: u32, columns: u32) -> Result<(), Box<dyn Error>> {
    let frames = [pattern(width, height, 0)?, pattern(width, height, 1)?];
    let settings = RenderSettings::new(
        columns,
        128,
        GlyphMetrics::REFERENCE,
        GlyphRamp::default(),
        Tone::default(),
        Ink::LightOnDark,
    )?;
    let mut converter = CpuConverter::default();
    let grid = converter.convert(frames[0].view(), settings)?;
    let size = grid.geometry().size();
    let (out_w, out_h) = grid.geometry().raster_dimensions();
    let fixed_cells = grid.glyphs().to_vec();
    let fixed_grid = asciify_core::CellGrid::new(grid.geometry(), grid.ink(), &fixed_cells)?;
    let mut surface = RgbaSurface::new(out_w, out_h)?;
    println!();
    println!(
        "{width} × {height} input, {} × {} cells, {out_w} × {out_h} output",
        size.columns(),
        size.rows()
    );

    if width == 1_920 {
        let frame = frames[0].view();
        let mut encoded = Vec::new();
        let mut pixels = Vec::with_capacity(width as usize * height as usize * 4);
        for y in 0..frame.height() {
            pixels.extend_from_slice(frame.row(y).expect("fixture row is in bounds"));
        }
        PngEncoder::new(&mut encoded).write_image(
            &pixels,
            frame.width(),
            frame.height(),
            ExtendedColorType::Rgba8,
        )?;
        println!("  png_fixture_bytes={}", encoded.len());
        measure("PNG decode", |_| {
            black_box(decode_image(black_box(&encoded))?);
            Ok(())
        })?;
    }

    measure("Cell conversion", |i| {
        let grid = converter.convert(black_box(frames[i & 1].view()), settings)?;
        black_box(grid.glyphs());
        Ok(())
    })?;
    measure("RGBA compositing", |_| {
        rasterize(black_box(fixed_grid), &mut surface)?;
        black_box(surface.pixels());
        Ok(())
    })?;
    measure("Conversion + compositing", |i| {
        let grid = converter.convert(black_box(frames[i & 1].view()), settings)?;
        rasterize(grid, &mut surface)?;
        black_box(surface.pixels());
        Ok(())
    })?;
    Ok(())
}

fn pattern(width: u32, height: u32, phase: u32) -> Result<Frame, asciify_core::FrameError> {
    let bytes = (0..height)
        .flat_map(|y| {
            (0..width).flat_map(move |x| {
                [
                    (x * 37 + y * 13 + phase * 19) as u8,
                    (x * 11 + y * 29 + phase * 41) as u8,
                    (x * 17 + y * 23 + phase * 7) as u8,
                    if (x / 16 + y / 16 + phase).is_multiple_of(7) {
                        96
                    } else {
                        255
                    },
                ]
            })
        })
        .collect();
    Frame::new(bytes, width, height, width as usize * 4, PixelFormat::Rgba8)
}

fn measure(
    label: &str,
    mut operation: impl FnMut(usize) -> Result<(), Box<dyn Error>>,
) -> Result<(), Box<dyn Error>> {
    for i in 0..WARMUP {
        operation(i)?;
    }
    let mut samples = [0.0; SAMPLES];
    for (i, sample) in samples.iter_mut().enumerate() {
        let start = Instant::now();
        operation(i)?;
        *sample = start.elapsed().as_secs_f64() * 1_000.0;
    }
    samples.sort_by(f64::total_cmp);
    let median = f64::midpoint(samples[SAMPLES / 2 - 1], samples[SAMPLES / 2]);
    let p95 = samples[(SAMPLES * 95).div_ceil(100) - 1];
    println!("  {label:<26} p50={median:>7.3} ms  p95={p95:>7.3} ms");
    Ok(())
}
