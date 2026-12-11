use std::{collections::TryReserveError, ops::Range, sync::LazyLock};

use crate::{CellGrid, FrameView, GridGeometry, Ink, PixelFormat, RenderSettings, Tone};

static LINEAR_SRGB: LazyLock<[f64; 256]> = LazyLock::new(|| {
    std::array::from_fn(|value| {
        let encoded = value as f64 / 255.0;
        if encoded <= 0.04045 {
            encoded / 12.92
        } else {
            ((encoded + 0.055) / 1.055).powf(2.4)
        }
    })
});

/// Single-thread CPU reference converter that reuses its cell buffer.
#[derive(Debug, Default)]
pub struct CpuConverter {
    cells: Vec<u8>,
}

impl CpuConverter {
    /// Area-sample an sRGB frame into a monochrome ASCII grid.
    ///
    /// The result borrows this converter's buffer. Copy the glyphs if they must
    /// outlive the next conversion.
    pub fn convert(
        &mut self,
        frame: FrameView<'_>,
        settings: RenderSettings<'_>,
    ) -> Result<CellGrid<'_>, TryReserveError> {
        let geometry = GridGeometry::fit(frame, settings);
        let size = geometry.size();
        let len = size.cell_count();
        self.cells
            .try_reserve_exact(len.saturating_sub(self.cells.len()))?;
        self.cells.resize(len, b' ');

        let ink = settings.ink();
        let tone = settings.tone();
        let ramp = settings.ramp().as_str().as_bytes();
        let sampler = Sampler::new(frame, ink);
        let reverse = tone.inverted() ^ (ink == Ink::DarkOnLight);
        for (row_index, row) in self
            .cells
            .chunks_exact_mut(size.columns() as usize)
            .enumerate()
        {
            let vertical = Footprint::new(row_index as u32, frame.height(), size.rows());
            for (column, glyph) in row.iter_mut().enumerate() {
                let horizontal = Footprint::new(column as u32, frame.width(), size.columns());
                let luminance = sampler.average(horizontal, vertical);
                let adjusted = adjust(luminance, tone);
                let coverage = if reverse { 1.0 - adjusted } else { adjusted };
                *glyph = quantize(coverage, ramp);
            }
        }
        Ok(CellGrid {
            geometry,
            ink,
            glyphs: &self.cells,
        })
    }
}

/// Pixel coordinates scaled by cell count, so even fractional edges are exact.
#[derive(Clone, Copy)]
struct Footprint {
    start: u32,
    end: u32,
    unit: u32,
}

impl Footprint {
    fn new(index: u32, pixels: u32, cells: u32) -> Self {
        let start = index * pixels;
        Self {
            start,
            end: start + pixels,
            unit: cells,
        }
    }

    fn pixels(self) -> Range<u32> {
        self.start / self.unit..self.end.div_ceil(self.unit)
    }

    fn weight(self, pixel: u32) -> u32 {
        self.end.min((pixel + 1) * self.unit) - self.start.max(pixel * self.unit)
    }
}

struct Sampler<'a> {
    frame: FrameView<'a>,
    linear: &'static [f64; 256],
    red: usize,
    blue: usize,
    background: f64,
    area: f64,
}

impl<'a> Sampler<'a> {
    fn new(frame: FrameView<'a>, ink: Ink) -> Self {
        let (red, blue) = match frame.format() {
            PixelFormat::Rgba8 => (0, 2),
            PixelFormat::Bgra8 => (2, 0),
        };
        let background = match ink {
            Ink::LightOnDark => 0.0,
            Ink::DarkOnLight => 1.0,
        };
        Self {
            frame,
            linear: &LINEAR_SRGB,
            red,
            blue,
            background,
            area: f64::from(frame.width() * frame.height()),
        }
    }

    fn average(&self, x: Footprint, y: Footprint) -> f64 {
        let mut sum = 0.0;
        let columns = x.pixels();
        for row in y.pixels() {
            let row_weight = f64::from(y.weight(row));
            let bytes = self.frame.active_row(row);
            let active = &bytes[columns.start as usize * 4..columns.end as usize * 4];
            let (pixels, _) = active.as_chunks::<4>();
            let mut row_sum = 0.0;
            for (column, pixel) in columns.clone().zip(pixels) {
                let luminance = 0.2126 * self.linear[pixel[self.red] as usize]
                    + 0.7152 * self.linear[pixel[1] as usize]
                    + 0.0722 * self.linear[pixel[self.blue] as usize];
                let alpha = f64::from(pixel[3]) / 255.0;
                let composite = self.background + alpha * (luminance - self.background);
                row_sum += f64::from(x.weight(column)) * composite;
            }
            sum += row_weight * row_sum;
        }
        sum / self.area
    }
}

fn adjust(luminance: f64, tone: Tone) -> f64 {
    let value = ((luminance - 0.5) * tone.contrast() + 0.5 + tone.brightness()).clamp(0.0, 1.0);
    if tone.gamma() == 1.0 {
        value
    } else {
        value.powf(tone.gamma().recip())
    }
}

fn quantize(coverage: f64, ramp: &[u8]) -> u8 {
    let bin = (coverage * ramp.len() as f64) as usize;
    ramp[bin.min(ramp.len() - 1)]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{GlyphMetrics, GlyphRamp, GridSize};

    fn settings(columns: u32, rows: u32, tone: Tone, ink: Ink) -> RenderSettings<'static> {
        RenderSettings::new(
            columns,
            rows,
            GlyphMetrics::new(1, 1).unwrap(),
            GlyphRamp::new(" .+#").unwrap(),
            tone,
            ink,
        )
        .unwrap()
    }

    #[test]
    fn area_weights_fractional_edges_and_ignores_row_padding() {
        let bytes = [
            0, 0, 0, 255, 255, 255, 255, 255, 255, 255, 255, 255, 99, 99, 0, 0, 0, 255, 255, 255,
            255, 255, 255, 255, 255, 255,
        ];
        let frame = FrameView::new(&bytes, 3, 2, 14, PixelFormat::Rgba8).unwrap();
        let options = settings(2, 1, Tone::default(), Ink::LightOnDark);
        let mut converter = CpuConverter::default();
        let grid = converter.convert(frame, options).unwrap();
        assert_eq!(grid.geometry().size(), GridSize::new(2, 1).unwrap());
        assert_eq!(grid.glyphs(), b".#");
        let pointer = grid.glyphs().as_ptr();
        let again = converter.convert(frame, options).unwrap();
        assert_eq!(again.glyphs(), b".#");
        assert_eq!(again.glyphs().as_ptr(), pointer);
    }

    #[test]
    fn linear_light_alpha_and_channel_order_have_known_results() {
        let mut converter = CpuConverter::default();
        let options = settings(1, 1, Tone::default(), Ink::LightOnDark);
        for (pixel, format, expected) in [
            ([128, 128, 128, 255], PixelFormat::Rgba8, b' '),
            ([255, 255, 255, 128], PixelFormat::Rgba8, b'+'),
            ([255, 255, 255, 0], PixelFormat::Bgra8, b' '),
            ([0, 0, 255, 255], PixelFormat::Bgra8, b' '),
            ([0, 255, 0, 255], PixelFormat::Rgba8, b'+'),
            ([255, 0, 0, 255], PixelFormat::Bgra8, b' '),
        ] {
            let frame = FrameView::new(&pixel, 1, 1, 4, format).unwrap();
            assert_eq!(
                converter.convert(frame, options).unwrap().glyphs(),
                &[expected]
            );
        }
        let ramp = GlyphRamp::new("0123456789").unwrap();
        let options = RenderSettings::new(
            1,
            1,
            GlyphMetrics::REFERENCE,
            ramp,
            Tone::default(),
            Ink::LightOnDark,
        )
        .unwrap();
        let pixel = [0, 0, 255, 255];
        let rgba = FrameView::new(&pixel, 1, 1, 4, PixelFormat::Rgba8).unwrap();
        let bgra = FrameView::new(&pixel, 1, 1, 4, PixelFormat::Bgra8).unwrap();
        assert_eq!(converter.convert(rgba, options).unwrap().glyphs(), b"0");
        assert_eq!(converter.convert(bgra, options).unwrap().glyphs(), b"2");
    }

    #[test]
    fn tone_adjustment_and_ink_reversal_are_independent() {
        assert_eq!(adjust(0.2, Tone::new(-1.0, 1.0, 1.0, false).unwrap()), 0.0);
        assert_eq!(adjust(0.8, Tone::new(0.0, 2.0, 1.0, false).unwrap()), 1.0);
        assert_eq!(adjust(0.25, Tone::new(0.0, 1.0, 2.0, false).unwrap()), 0.5);
        let frame = FrameView::new(&[0, 0, 0, 255], 1, 1, 4, PixelFormat::Rgba8).unwrap();
        let inverted = Tone::new(0.0, 1.0, 1.0, true).unwrap();
        let mut converter = CpuConverter::default();
        for (tone, ink, glyph) in [
            (Tone::default(), Ink::LightOnDark, b' '),
            (inverted, Ink::LightOnDark, b'#'),
            (Tone::default(), Ink::DarkOnLight, b'#'),
            (inverted, Ink::DarkOnLight, b' '),
        ] {
            assert_eq!(
                converter
                    .convert(frame, settings(1, 1, tone, ink))
                    .unwrap()
                    .glyphs(),
                &[glyph]
            );
        }
        let transparent = FrameView::new(&[0; 4], 1, 1, 4, PixelFormat::Rgba8).unwrap();
        let white_background = settings(1, 1, Tone::default(), Ink::DarkOnLight);
        assert_eq!(
            converter
                .convert(transparent, white_background)
                .unwrap()
                .glyphs(),
            b" "
        );
    }

    #[test]
    fn quantization_uses_equal_bins_and_places_ties_in_the_denser_bin() {
        let ramp = b" .+#";
        assert_eq!(quantize(0.0, ramp), b' ');
        assert_eq!(quantize(0.25_f64.next_down(), ramp), b' ');
        assert_eq!(quantize(0.25, ramp), b'.');
        assert_eq!(quantize(0.5, ramp), b'+');
        assert_eq!(quantize(0.75, ramp), b'#');
        assert_eq!(quantize(1.0, ramp), b'#');
        assert_eq!(quantize(1.0, b"x"), b'x');
    }

    #[test]
    fn geometry_uses_glyph_aspect_and_reduces_columns_under_a_row_limit() {
        let data = [0; 32 * 16 * 4];
        let frame = FrameView::new(&data, 32, 16, 32 * 4, PixelFormat::Rgba8).unwrap();
        let settings_for = |rows| {
            RenderSettings::new(
                16,
                rows,
                GlyphMetrics::REFERENCE,
                GlyphRamp::default(),
                Tone::default(),
                Ink::default(),
            )
            .unwrap()
        };
        assert_eq!(
            GridGeometry::fit(frame, settings_for(16)).raster_dimensions(),
            (128, 64)
        );
        assert_eq!(
            GridGeometry::fit(frame, settings_for(2)).raster_dimensions(),
            (64, 32)
        );
    }
}
