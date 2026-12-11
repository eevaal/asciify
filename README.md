# ASCIIFY

ASCIIFY is a native desktop studio that turns images into ASCII art. It runs on GPUI and uses a standalone Rust CPU engine.

Studio opens local PNG and JPEG images and includes a built-in orbital sample. The live preview responds to cell density, brightness, contrast, gamma, ink, and tone inversion. The [roadmap](docs/ROADMAP.md) covers capture, optional GPU acceleration, richer rendering, and export.

## Run Studio

Install the prerequisites for your [platform](docs/PLATFORM_SUPPORT.md#studio-build-prerequisites), then run from the workspace:

```sh
cargo run --locked --release -p asciify-studio
```

Choose **Open image…** or press Ctrl+O on Windows and Linux or Command+O on macOS. To restore the built-in source, choose **Use sample**. **Fullscreen** or F11 expands the preview. Escape returns to the workspace. The status strip shows the CPU engine, input and grid sizes, and the time it took to produce the displayed image. Continuous FPS and frame interval are unavailable for static sources.

## Core engine

`asciify-core` reads a bounded static image or accepts a borrowed RGBA8 or BGRA8 view, then produces a monochrome ASCII cell grid. `asciify-renderer` composites the grid into one reusable RGBA8 image with the built-in bitmap atlas. In a Rust crate that depends on both workspace packages:

```rust,no_run
use std::fs::File;

use asciify_core::{CpuConverter, RenderSettings, decode_reader};
use asciify_renderer::{RgbaSurface, rasterize};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let frame = decode_reader(File::open("input.png")?)?;
    let mut converter = CpuConverter::default();
    let grid = converter.convert(frame.view(), RenderSettings::default())?;

    let (width, height) = grid.geometry().raster_dimensions();
    let mut image = RgbaSurface::new(width, height)?;
    rasterize(grid, &mut image)?;
    // image.pixels() now contains the tightly packed RGBA8 preview.
    Ok(())
}
```

Run the locked test suite and the CPU baseline with the pinned Rust toolchain.

```sh
cargo test --locked --workspace
cargo bench --locked -p asciify-renderer --bench cpu_reference
```

## Design documents

| Document | Scope |
| --- | --- |
| [Architecture](docs/ARCHITECTURE.md) | Workspace, component interfaces, frame ownership, and Studio |
| [Research](docs/RESEARCH.md) | Dependency evidence, licenses, and decisions still requiring experiments |
| [Rendering](docs/RENDERING.md) | CPU reference algorithm and optional GPU path |
| [Platform support](docs/PLATFORM_SUPPORT.md) | Native capture APIs, permissions, and compatibility checks |
| [Performance](docs/PERFORMANCE.md) | Measurement protocol, frame budgets, and acceptance thresholds |
| [Roadmap](docs/ROADMAP.md) | Phase scope and exit criteria |
| [Implementation plan](PLAN.md) | Current status and ordered work |
| [Contributor instructions](AGENTS.md) | Repository conventions and publication workflow |

ASCIIFY processes media on the user's device. The [capture design](docs/ARCHITECTURE.md#frame-lifecycle) requires explicit source selection and a visible stop control. Telemetry is disabled by default. The project is distributed under the [MIT License](LICENSE).
