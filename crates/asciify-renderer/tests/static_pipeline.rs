//! Public API integration test for decoding, conversion, and rasterization.

use std::io::Cursor;

use asciify_core::{
    CpuConverter, GlyphMetrics, GlyphRamp, Ink, RenderSettings, Tone, decode_reader,
};
use asciify_renderer::{RgbaSurface, rasterize};
use image::{ExtendedColorType, ImageEncoder, codecs::png::PngEncoder};

#[test]
fn png_to_rgba_preview_preserves_transparency_and_cell_geometry() {
    let mut encoded = Vec::new();
    let source = [255, 0, 0, 0, 255, 255, 255, 255];
    PngEncoder::new(&mut encoded)
        .write_image(&source, 2, 1, ExtendedColorType::Rgba8)
        .unwrap();
    let frame = decode_reader(Cursor::new(encoded)).unwrap();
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
    let grid = converter.convert(frame.view(), settings).unwrap();
    assert_eq!(grid.glyphs(), b" .");

    let mut surface = RgbaSurface::new(1, 1).unwrap();
    rasterize(grid, &mut surface).unwrap();
    assert_eq!(surface.dimensions(), (16, 16));
    assert_eq!(surface.dimensions(), grid.geometry().raster_dimensions());
    let row = surface.as_frame().row(11).unwrap();
    assert_eq!(&row[..4], &[0, 0, 0, 255]);
    assert_eq!(&row[44..48], &[255, 255, 255, 255]);
}
