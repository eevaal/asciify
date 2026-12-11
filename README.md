# ASCIIFY

ASCIIFY is a planned native desktop studio for turning images and live video into ASCII art. The Rust engine will also be usable independently as a library.

The first development milestone delivers a deterministic CPU engine for static PNG and JPEG images. Later milestones add an interactive GPUI preview, display and window capture, webcams, optional GPU acceleration, richer rendering modes, and image and video export. Capture of games will use the operating system's display or window capture facilities where available. OBS Studio, Unreal Engine 5, and SDK integrations are future work.

The Rust workspace contains the Phase 1 engine and CPU bitmap renderer. GitHub Actions checks the workspace on Windows, macOS, and Linux. Studio and native capture are later milestones.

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

ASCIIFY processes media on the user's device. Capture is explicit, identifies the active source, and can be stopped from Studio. The design includes no default telemetry. The project is distributed under the [MIT License](LICENSE).
