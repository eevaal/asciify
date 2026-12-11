use crate::{
    FrameView,
    settings::{Ink, RenderSettings, SettingsError, is_printable},
};

/// Maximum number of columns or rows of a cell grid.
pub const MAX_GRID_EDGE: u32 = 1_024;
/// Maximum number of cells in a grid.
pub const MAX_GRID_CELLS: u32 = 262_144;

/// Pixel advance and line height for a monospaced cell.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GlyphMetrics {
    advance: u32,
    line_height: u32,
}

impl GlyphMetrics {
    /// The fixed cell size used by the built-in reference atlas.
    pub const REFERENCE: Self = Self {
        advance: 8,
        line_height: 16,
    };

    /// Validate a cell size from 1 to 256 pixels per dimension.
    pub fn new(advance: u32, line_height: u32) -> Result<Self, SettingsError> {
        if !(1..=256).contains(&advance) || !(1..=256).contains(&line_height) {
            return Err(SettingsError::InvalidMetrics);
        }
        Ok(Self {
            advance,
            line_height,
        })
    }

    /// Horizontal pixel advance of each glyph.
    pub const fn advance(self) -> u32 {
        self.advance
    }

    /// Pixel height of each row of glyphs.
    pub const fn line_height(self) -> u32 {
        self.line_height
    }
}

impl Default for GlyphMetrics {
    fn default() -> Self {
        Self::REFERENCE
    }
}

/// Validated ASCII grid dimensions.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GridSize {
    columns: u32,
    rows: u32,
}

impl GridSize {
    /// Check that the dimensions and their product are within the supported bounds.
    pub fn new(columns: u32, rows: u32) -> Result<Self, SettingsError> {
        if !(1..=MAX_GRID_EDGE).contains(&columns)
            || !(1..=MAX_GRID_EDGE).contains(&rows)
            || columns * rows > MAX_GRID_CELLS
        {
            return Err(SettingsError::InvalidGrid);
        }
        Ok(Self { columns, rows })
    }

    /// Number of glyphs per row.
    pub fn columns(self) -> u32 {
        self.columns
    }

    /// Number of rows.
    pub fn rows(self) -> u32 {
        self.rows
    }

    /// Number of cells in the row-major payload.
    pub fn cell_count(self) -> usize {
        (self.columns * self.rows) as usize
    }
}

/// The grid shape and the pixel dimensions of each cell.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GridGeometry {
    size: GridSize,
    metrics: GlyphMetrics,
}

impl GridGeometry {
    /// Associate a validated grid size with its cell metrics.
    pub fn new(size: GridSize, metrics: GlyphMetrics) -> Self {
        Self { size, metrics }
    }

    /// Fit a frame to the requested limits using the physical glyph aspect ratio.
    ///
    /// If the corresponding row count exceeds either budget, reduce the column
    /// count first. Frames at extreme aspect ratios still use at least one cell
    /// along each axis.
    pub fn fit(frame: FrameView<'_>, settings: RenderSettings<'_>) -> Self {
        let metrics = settings.metrics();
        let column_weight = u64::from(frame.height()) * u64::from(metrics.advance());
        let row_weight = u64::from(frame.width()) * u64::from(metrics.line_height());
        let rows_at = |columns: u32| {
            ((u64::from(columns) * column_weight + row_weight / 2) / row_weight).max(1)
        };
        let row_limit = u64::from(settings.max_rows());
        let mut columns = settings.max_columns();
        if rows_at(columns) > row_limit {
            columns = ((row_limit * row_weight + column_weight / 2) / column_weight)
                .clamp(1, u64::from(columns)) as u32;
        }
        loop {
            let rows = rows_at(columns).min(row_limit) as u32;
            if columns * rows <= MAX_GRID_CELLS {
                return Self::new(GridSize { columns, rows }, metrics);
            }
            columns -= 1;
        }
    }

    /// The dimensions in cells.
    pub fn size(self) -> GridSize {
        self.size
    }

    /// The cell size in pixels.
    pub fn metrics(self) -> GlyphMetrics {
        self.metrics
    }

    /// The natural dimensions of an unscaled raster in pixels.
    pub fn raster_dimensions(self) -> (u32, u32) {
        (
            self.size.columns() * self.metrics.advance(),
            self.size.rows() * self.metrics.line_height(),
        )
    }
}

/// A borrowed, row-major ASCII result with one printable glyph per cell.
#[derive(Clone, Copy, Debug)]
pub struct CellGrid<'a> {
    pub(crate) geometry: GridGeometry,
    pub(crate) ink: Ink,
    pub(crate) glyphs: &'a [u8],
}

impl<'a> CellGrid<'a> {
    /// Validate a glyph payload supplied by a caller or another renderer.
    pub fn new(geometry: GridGeometry, ink: Ink, glyphs: &'a [u8]) -> Result<Self, SettingsError> {
        if glyphs.len() != geometry.size().cell_count() {
            return Err(SettingsError::CellCountMismatch);
        }
        if !glyphs.iter().copied().all(is_printable) {
            return Err(SettingsError::InvalidGlyph);
        }
        Ok(Self {
            geometry,
            ink,
            glyphs,
        })
    }

    /// Grid shape and cell metrics.
    pub fn geometry(self) -> GridGeometry {
        self.geometry
    }

    /// Foreground and background palette.
    pub fn ink(self) -> Ink {
        self.ink
    }

    /// The row-major ASCII glyph bytes.
    pub fn glyphs(self) -> &'a [u8] {
        self.glyphs
    }

    /// Iterate over rows of printable ASCII bytes.
    pub fn rows(self) -> impl ExactSizeIterator<Item = &'a [u8]> {
        self.glyphs
            .chunks_exact(self.geometry.size().columns() as usize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_bounds_and_cell_payload_are_checked() {
        assert_eq!(GridSize::new(0, 1), Err(SettingsError::InvalidGrid));
        assert_eq!(GridSize::new(1_024, 1_024), Err(SettingsError::InvalidGrid));
        assert_eq!(
            GlyphMetrics::new(257, 1),
            Err(SettingsError::InvalidMetrics)
        );
        let geometry = GridGeometry::new(GridSize::new(2, 1).unwrap(), GlyphMetrics::REFERENCE);
        assert_eq!(geometry.raster_dimensions(), (16, 16));
        assert_eq!(
            CellGrid::new(geometry, Ink::LightOnDark, b"a").unwrap_err(),
            SettingsError::CellCountMismatch
        );
        assert_eq!(
            CellGrid::new(geometry, Ink::LightOnDark, b"\0a").unwrap_err(),
            SettingsError::InvalidGlyph
        );
    }
}
