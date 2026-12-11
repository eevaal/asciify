use asciify_core::{CellGrid, GlyphMetrics, Ink};

use crate::{RasterError, RgbaSurface};

const WIDTH: usize = GlyphMetrics::REFERENCE.advance() as usize;
const HEIGHT: usize = GlyphMetrics::REFERENCE.line_height() as usize;
const ROW_BYTES: usize = WIDTH * 4;
const GLYPHS: &[u8; 11] = b" .:-=+*#%@?";
const FALLBACK_INDEX: usize = GLYPHS.len() - 1;

// Original 5-by-7 glyph masks, centered in 8-by-16 cells with doubled scanlines.
const MASKS: [[u8; 7]; GLYPHS.len()] = [
    [0, 0, 0, 0, 0, 0, 0],                               // space
    [0, 0, 0, 0, 0, 0b00100, 0b00100],                   // .
    [0, 0b00100, 0b00100, 0, 0b00100, 0b00100, 0],       // :
    [0, 0, 0, 0b11111, 0, 0, 0],                         // -
    [0, 0, 0b11110, 0, 0b11110, 0, 0],                   // =
    [0, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0], // +
    [0, 0b10101, 0b01110, 0b11111, 0b01110, 0b10101, 0], // *
    [
        0b01010, 0b01010, 0b11111, 0b01010, 0b11111, 0b01010, 0b01010,
    ], // #
    [
        0b11101, 0b10110, 0b11100, 0b00100, 0b00111, 0b01101, 0b10111,
    ], // %
    [
        0b01110, 0b11111, 0b10101, 0b10111, 0b10111, 0b10000, 0b01111,
    ], // @
    [0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0, 0b00100], // ?
];

type Atlas = [[[u8; ROW_BYTES]; HEIGHT]; GLYPHS.len()];
static LIGHT_ATLAS: Atlas = make_atlas(255, 0);
static DARK_ATLAS: Atlas = make_atlas(0, 255);
static INDICES: [usize; 128] = {
    let mut indices = [FALLBACK_INDEX; 128];
    let mut index = 0;
    while index < GLYPHS.len() {
        indices[GLYPHS[index] as usize] = index;
        index += 1;
    }
    indices
};

const fn make_atlas(foreground: u8, background: u8) -> Atlas {
    let mut atlas = [[[0; ROW_BYTES]; HEIGHT]; GLYPHS.len()];
    let mut glyph = 0;
    while glyph < GLYPHS.len() {
        let mut y = 0;
        while y < HEIGHT {
            let mut x = 0;
            while x < WIDTH {
                let ink = y > 0
                    && y < 15
                    && x > 0
                    && x < 6
                    && MASKS[glyph][(y - 1) / 2] & (1 << (5 - x)) != 0;
                let gray = if ink { foreground } else { background };
                let offset = x * 4;
                atlas[glyph][y][offset] = gray;
                atlas[glyph][y][offset + 1] = gray;
                atlas[glyph][y][offset + 2] = gray;
                atlas[glyph][y][offset + 3] = 255;
                x += 1;
            }
            y += 1;
        }
        glyph += 1;
    }
    atlas
}

/// Composite a reference grid into a single opaque RGBA8 surface.
///
/// The built-in 8 × 16 atlas supplies the default ramp and `?`. Other printable
/// glyphs appear as `?` in the bitmap and remain intact in the source grid.
/// The caller can reuse the same surface on successive renders.
pub fn rasterize(grid: CellGrid<'_>, target: &mut RgbaSurface) -> Result<(), RasterError> {
    let geometry = grid.geometry();
    if geometry.metrics() != GlyphMetrics::REFERENCE {
        return Err(RasterError::UnsupportedMetrics);
    }
    let (width, height) = geometry.raster_dimensions();
    target.resize(width, height)?;
    let atlas = match grid.ink() {
        Ink::LightOnDark => &LIGHT_ATLAS,
        Ink::DarkOnLight => &DARK_ATLAS,
    };
    let stride = width as usize * 4;
    let bands = target.pixels_mut().chunks_exact_mut(stride * HEIGHT);
    for (band, glyphs) in bands.zip(grid.rows()) {
        for (column, &glyph) in glyphs.iter().enumerate() {
            let start = column * ROW_BYTES;
            let tile = &atlas[INDICES[usize::from(glyph)]];
            for (row, mask) in band.chunks_exact_mut(stride).zip(tile) {
                row[start..start + ROW_BYTES].copy_from_slice(mask);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use asciify_core::{
        CpuConverter, DEFAULT_RAMP, FrameView, GlyphRamp, GridGeometry, GridSize, PixelFormat,
        RenderSettings, Tone,
    };

    fn grid(glyphs: &[u8], ink: Ink) -> CellGrid<'_> {
        let size = GridSize::new(glyphs.len().try_into().unwrap(), 1).unwrap();
        CellGrid::new(
            GridGeometry::new(size, GlyphMetrics::REFERENCE),
            ink,
            glyphs,
        )
        .unwrap()
    }

    #[test]
    fn coverage_increases_along_the_default_ramp() {
        assert_eq!(&GLYPHS[..FALLBACK_INDEX], DEFAULT_RAMP.as_bytes());
        let white_pixels = |tile: &[[u8; ROW_BYTES]; HEIGHT]| {
            tile.iter()
                .flatten()
                .copied()
                .step_by(4)
                .filter(|&gray| gray == 255)
                .count()
        };
        assert!(
            LIGHT_ATLAS[..FALLBACK_INDEX]
                .windows(2)
                .all(|pair| white_pixels(&pair[0]) < white_pixels(&pair[1]))
        );
    }

    #[test]
    fn dot_matches_the_reference_and_ink_reversal_overwrites_every_pixel() {
        let mut surface = RgbaSurface::new(1, 1).unwrap();
        rasterize(grid(b" .", Ink::LightOnDark), &mut surface).unwrap();
        assert_eq!(surface.dimensions(), (16, 16));
        let expected = (0..16)
            .flat_map(|y| {
                (0..16).flat_map(move |x| {
                    let gray = if x == 11 && (11..=14).contains(&y) {
                        255
                    } else {
                        0
                    };
                    [gray, gray, gray, 255]
                })
            })
            .collect::<Vec<_>>();
        assert_eq!(surface.pixels(), expected);
        let pointer = surface.pixels().as_ptr();
        rasterize(grid(b" .", Ink::DarkOnLight), &mut surface).unwrap();
        assert_eq!(surface.pixels().as_ptr(), pointer);
        for (i, (&actual, &original)) in surface.pixels().iter().zip(&expected).enumerate() {
            assert_eq!(actual, if i % 4 == 3 { 255 } else { 255 - original });
        }
    }

    #[test]
    fn unsupported_glyphs_use_the_question_mark_and_invalid_metrics_preserve_the_surface() {
        let mut surface = RgbaSurface::new(16, 16).unwrap();
        rasterize(grid(b"A?", Ink::LightOnDark), &mut surface).unwrap();
        let view = surface.as_frame();
        for row in 0..view.height() {
            let (left, right) = view.row(row).unwrap().split_at(32);
            assert_eq!(left, right);
        }
        assert!(surface.pixels().iter().step_by(4).any(|&gray| gray == 255));
        let snapshot = surface.pixels().to_vec();
        let size = GridSize::new(1, 1).unwrap();
        let geometry = GridGeometry::new(size, GlyphMetrics::new(9, 16).unwrap());
        let invalid = CellGrid::new(geometry, Ink::LightOnDark, b" ").unwrap();
        assert!(matches!(
            rasterize(invalid, &mut surface),
            Err(RasterError::UnsupportedMetrics)
        ));
        assert_eq!(surface.pixels(), snapshot);
    }

    #[test]
    fn converted_pixels_rasterize_with_the_same_grid_geometry() {
        let source = [0, 0, 0, 255, 255, 255, 255, 255];
        let frame = FrameView::new(&source, 2, 1, 8, PixelFormat::Rgba8).unwrap();
        let settings = RenderSettings::new(
            2,
            1,
            GlyphMetrics::REFERENCE,
            GlyphRamp::new(" .").unwrap(),
            Tone::default(),
            Ink::LightOnDark,
        )
        .unwrap();
        let mut converter = CpuConverter::default();
        let grid = converter.convert(frame, settings).unwrap();
        assert_eq!(grid.glyphs(), b" .");
        let mut surface = RgbaSurface::new(1, 1).unwrap();
        rasterize(grid, &mut surface).unwrap();
        assert_eq!(surface.dimensions(), grid.geometry().raster_dimensions());
        assert_eq!(&surface.as_frame().row(11).unwrap()[44..48], &[255; 4]);
    }
}
