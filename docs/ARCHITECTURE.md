# Architecture

## Workspace and dependency boundaries

| Crate | Responsibilities and dependencies |
| --- | --- |
| `asciify-core` | Validated pixel views, settings, grid geometry, CPU conversion, cell buffers, and typed errors. No UI, OS capture, or GPU dependency. |
| `asciify-capture` | Adapter capabilities, permissions, device lifecycle, timestamp normalization, and safe delivery of frames to the engine. Depends on core. |
| `asciify-renderer` | Glyph metrics, atlas generation, CPU compositing and optional wgpu/WGSL processing and compositing. Depends on core. |
| `asciify-export` | Explicit still export and later recording. Depends on core and renderer contracts. |
| `asciify-studio` | GPUI application, capture and render coordination, presentation adapter, settings, presets, and status. Depends on the other crates as their capabilities ship. |

Phase 1 starts with core and the CPU renderer. Add the remaining crates and their native dependencies as their first capabilities land. Keep WGSL with the renderer and share scalar rendering fixtures across its backends. Version serialized settings before saving presets. Publish core as a Rust library when its API is stable enough to support independently.

## Data contracts

Phase 1 implements the CPU frame, settings, cell grid and raster contracts. Capture sessions, capture timestamps, presentation, and export describe later phases.

| Type or boundary | Contract |
| --- | --- |
| `FrameView<'a>` | Borrowed packed RGBA8 or BGRA8 view with width, height, byte stride, and validated byte length. Phase 1 outputs normalized sRGB with straight alpha. Normalize orientation and honor valid profile information at ingest when supported. Define unsupported color profiles and formats explicitly. |
| `Frame` | Owned immutable lease of CPU bytes and metadata. Add a private capture/renderer adapter for native buffers when tested. Keep device handles outside the public core API. |
| `FrameMeta` | Sequence, source session generation, dimensions, format, monotonic receive timestamp, and optional source time with its clock domain. Store video PTS separately. |
| `RenderSettings` | Validated grid bounds, glyph metrics, printable ASCII ramp, tone controls, and monochrome ink. A later Studio can associate these immutable settings with a generation. |
| `CellGrid` | Row-major printable ASCII bytes with cell geometry and monochrome ink. Conversion reuses its cell buffer, which is borrowed by the returned grid. Later render modes can add color and Braille representations. |
| `FrameSource` / `CaptureSession` | Enumerate capabilities or open the OS picker, open an explicitly selected source, publish frames and status, stop idempotently and signal worker completion. |
| Renderer | Convert a validated frame and settings to cells or a raster surface. Present immutable output with source sequence and settings generation. Use a separate CPU path for headless use and GPU recovery. |
| Studio presentation | Present one image per preview and retain a bounded set of leases. GUI callbacks do lightweight state updates and paint. |
| Export | Snapshot an owned raster for stills. Give recording an independent bounded queue and write to a temporary output until successful finalization. |

Validate dimensions, stride, byte range, grid size, and allocations with checked arithmetic before indexing or reserving. Keep pixel format and color space explicit at the capture boundary. Permit GPU capture imports only while the producer grants ownership or after a safe transfer into renderer-owned storage.

## Frame lifecycle

```mermaid
flowchart LR
  S[File or live source] --> A[Source adapter]
  A --> M[Latest-frame mailbox]
  M --> R[Processing and glyph rendering]
  R --> P[Latest completed preview]
  P --> U[GPUI preview]
  R --> E[Independent bounded export queue]
```

Source adapters own OS callbacks and consume driver frames on their supported threads. For live sources, use a one-frame mailbox between capture and rendering. Publishing replaces the pending frame and increments a drop counter. Use a one-frame publication slot for completed previews. Keep pools bounded by slot count and bytes, including allocations retired by resize. A pool slot can be reused only after all readers release it and the GPU signals completion. On pool or GPU saturation, discard a live frame and recycle its lease. Allocate on configuration changes within the memory budget.

File inputs retain their latest decoded image for interactive settings changes. Real-time file preview follows presentation timestamps, and deterministic offline export preserves frame order through a separate backpressured path. Live recording has an explicit queue limit and reports overload to the user. Background work applies no backpressure to Studio's UI thread.

The session moves from Idle to Starting, Running, Stopping, and back to Idle, with errors surfaced independently of the mailbox. Source changes and stop advance the generation and invalidate pending work. Stop immediately clears the live preview, cancels OS acquisition, closes permissions sessions or interrupts reads, and joins workers away from the UI thread. Keep the device in Stopping until teardown is acknowledged. Closing Studio uses the same path. Reject late outputs from older source or settings generations.

## Studio and presentation

Studio will offer a central preview, source picker, rendering controls, full-screen preview, preset and palette management, save controls, and a persistent stop control while capture is active. Show CPU or GPU switching when both engine backends are available. Show active source, Capture FPS, Render FPS, frame time, processing latency, input dimensions, ASCII grid dimensions, and active engine backend with data from the [measurement model](PERFORMANCE.md).

Draw CPU output initially as a single BGRA image in GPUI. Reuse an existing preview for UI repaints and replace its image identity only when a new raster is available. Verify atlas churn, retiring images, and redraw coalescing on all target platforms. A wgpu engine would own offscreen resources independently. GPUI 0.3.0's `paint_surface` is Apple-gated and takes a retained `CVPixelBuffer`. The portable image path uses GPUI's atlas. Measure that upload and any GPU readback before enabling the acceleration path. See [the source review](RESEARCH.md#gpui-presentation).

Keep captures, settings, and export local. Opt into the system picker or permission request in direct response to the user. Model denied or revoked permission, disconnection, and an unavailable backend as actionable states. Avoid default logging of media, full paths, source titles, or device identifiers.

Unreal Engine can use the same tone mapping, density rules, presets, and fixtures in a separate C++/HLSL plugin that consumes Scene Color or Scene Depth and exposes editor and Blueprint controls. An OBS filter can use OBS's own source and graphics lifetimes. An SDK can expose the core contract once versioned. These integrations follow the desktop release milestones.
