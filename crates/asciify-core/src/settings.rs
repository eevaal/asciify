use std::fmt;

use crate::grid::{GlyphMetrics, MAX_GRID_EDGE};

/// Built-in ASCII ramp from the sparsest glyph to the densest.
pub const DEFAULT_RAMP: &str = " .:-=+*#%@";

/// Invalid input to the settings or cell-grid contracts.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SettingsError {
    /// A glyph ramp is empty, too long, or contains characters outside printable ASCII.
    InvalidRamp,
    /// The glyph advance or line height is outside the supported range.
    InvalidMetrics,
    /// The specified grid dimensions or cell count are outside the supported range.
    InvalidGrid,
    /// The grid payload length disagrees with its geometry.
    CellCountMismatch,
    /// A grid glyph is outside printable ASCII.
    InvalidGlyph,
    /// Brightness must be finite and between -1 and 1.
    InvalidBrightness,
    /// Contrast must be finite and between 0 and 4.
    InvalidContrast,
    /// Gamma must be finite and between 0.1 and 10.
    InvalidGamma,
}

impl fmt::Display for SettingsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidRamp => "a ramp needs 1 to 95 printable ASCII characters",
            Self::InvalidMetrics => "glyph advance and line height must be between 1 and 256",
            Self::InvalidGrid => "grid dimensions exceed the supported bounds",
            Self::CellCountMismatch => "glyph count does not match the grid dimensions",
            Self::InvalidGlyph => "grid glyphs must be printable ASCII",
            Self::InvalidBrightness => "brightness must be between -1 and 1",
            Self::InvalidContrast => "contrast must be between 0 and 4",
            Self::InvalidGamma => "gamma must be between 0.1 and 10",
        })
    }
}

impl std::error::Error for SettingsError {}

pub(crate) fn is_printable(glyph: u8) -> bool {
    glyph == b' ' || glyph.is_ascii_graphic()
}

/// An ordered ramp of printable single-cell ASCII glyphs.
#[derive(Clone, Copy, Debug)]
pub struct GlyphRamp<'a>(&'a str);

impl<'a> GlyphRamp<'a> {
    /// Validate a borrowed ramp of 1 to 95 characters, ordered by increasing ink coverage.
    pub fn new(glyphs: &'a str) -> Result<Self, SettingsError> {
        if !(1..=95).contains(&glyphs.len()) || !glyphs.bytes().all(is_printable) {
            return Err(SettingsError::InvalidRamp);
        }
        Ok(Self(glyphs))
    }

    /// The validated ramp.
    pub fn as_str(self) -> &'a str {
        self.0
    }
}

impl Default for GlyphRamp<'_> {
    fn default() -> Self {
        Self(DEFAULT_RAMP)
    }
}

/// The fixed foreground and background used by the monochrome CPU reference.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Ink {
    /// White ink on an opaque black background.
    #[default]
    LightOnDark,
    /// Black ink on an opaque white background.
    DarkOnLight,
}

/// Validated linear-luminance controls.
#[derive(Clone, Copy, Debug)]
pub struct Tone {
    brightness: f64,
    contrast: f64,
    gamma: f64,
    inverted: bool,
}

impl Tone {
    /// Validate a brightness offset, contrast factor, gamma, and independent tone inversion.
    pub fn new(
        brightness: f64,
        contrast: f64,
        gamma: f64,
        inverted: bool,
    ) -> Result<Self, SettingsError> {
        if !(-1.0..=1.0).contains(&brightness) {
            return Err(SettingsError::InvalidBrightness);
        }
        if !(0.0..=4.0).contains(&contrast) {
            return Err(SettingsError::InvalidContrast);
        }
        if !(0.1..=10.0).contains(&gamma) {
            return Err(SettingsError::InvalidGamma);
        }
        Ok(Self {
            brightness,
            contrast,
            gamma,
            inverted,
        })
    }

    /// The additive offset in linear light.
    pub fn brightness(self) -> f64 {
        self.brightness
    }

    /// The multiplier applied around middle gray.
    pub fn contrast(self) -> f64 {
        self.contrast
    }

    /// The exponent denominator applied after clamping.
    pub fn gamma(self) -> f64 {
        self.gamma
    }

    /// Whether to reverse the adjusted tone.
    pub fn inverted(self) -> bool {
        self.inverted
    }
}

impl Default for Tone {
    fn default() -> Self {
        Self {
            brightness: 0.0,
            contrast: 1.0,
            gamma: 1.0,
            inverted: false,
        }
    }
}

/// An immutable snapshot of the options used for one conversion.
#[derive(Clone, Copy, Debug)]
pub struct RenderSettings<'a> {
    max_columns: u32,
    max_rows: u32,
    metrics: GlyphMetrics,
    ramp: GlyphRamp<'a>,
    tone: Tone,
    ink: Ink,
}

impl<'a> RenderSettings<'a> {
    /// Validate column and row limits and store the requested glyph and tone settings.
    pub fn new(
        max_columns: u32,
        max_rows: u32,
        metrics: GlyphMetrics,
        ramp: GlyphRamp<'a>,
        tone: Tone,
        ink: Ink,
    ) -> Result<Self, SettingsError> {
        if !(1..=MAX_GRID_EDGE).contains(&max_columns) || !(1..=MAX_GRID_EDGE).contains(&max_rows) {
            return Err(SettingsError::InvalidGrid);
        }
        Ok(Self {
            max_columns,
            max_rows,
            metrics,
            ramp,
            tone,
            ink,
        })
    }

    /// Maximum number of columns to use while fitting the input.
    pub fn max_columns(self) -> u32 {
        self.max_columns
    }

    /// Maximum number of rows to use while fitting the input.
    pub fn max_rows(self) -> u32 {
        self.max_rows
    }

    /// The physical cell size used when fitting the image.
    pub fn metrics(self) -> GlyphMetrics {
        self.metrics
    }

    /// The sparse-to-dense ramp.
    pub fn ramp(self) -> GlyphRamp<'a> {
        self.ramp
    }

    /// The linear-luminance transform.
    pub fn tone(self) -> Tone {
        self.tone
    }

    /// The foreground and background palette.
    pub fn ink(self) -> Ink {
        self.ink
    }
}

impl Default for RenderSettings<'_> {
    fn default() -> Self {
        Self {
            max_columns: 160,
            max_rows: 160,
            metrics: GlyphMetrics::default(),
            ramp: GlyphRamp::default(),
            tone: Tone::default(),
            ink: Ink::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_non_ascii_ramps_and_nonfinite_controls() {
        assert_eq!(GlyphRamp::new("").unwrap_err(), SettingsError::InvalidRamp);
        assert_eq!(
            GlyphRamp::new(" .\n").unwrap_err(),
            SettingsError::InvalidRamp
        );
        assert_eq!(
            GlyphRamp::new(" ░").unwrap_err(),
            SettingsError::InvalidRamp
        );
        assert_eq!(
            Tone::new(f64::NAN, 1.0, 1.0, false).unwrap_err(),
            SettingsError::InvalidBrightness
        );
        assert_eq!(
            Tone::new(0.0, f64::INFINITY, 1.0, false).unwrap_err(),
            SettingsError::InvalidContrast
        );
        assert_eq!(
            Tone::new(0.0, 1.0, 0.0, false).unwrap_err(),
            SettingsError::InvalidGamma
        );
    }
}
