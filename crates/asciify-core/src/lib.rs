//! CPU-side image and cell contracts for ASCIIFY.

mod convert;
mod decode;
mod frame;
mod grid;
mod settings;

pub use convert::CpuConverter;
pub use decode::{DecodeError, MAX_ENCODED_BYTES, decode_image, decode_reader};
pub use frame::{Frame, FrameError, FrameView, MAX_FRAME_EDGE, MAX_FRAME_PIXELS, PixelFormat};
pub use grid::{CellGrid, GlyphMetrics, GridGeometry, GridSize, MAX_GRID_CELLS, MAX_GRID_EDGE};
pub use settings::{DEFAULT_RAMP, GlyphRamp, Ink, RenderSettings, SettingsError, Tone};
