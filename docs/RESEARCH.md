# Phase 0 technology research

Reviewed 2026-12-11. Versions are a snapshot of stable crates.io releases and are candidates for review at their adoption phase. Licenses below refer to the named packages. Audit resolved transitive dependencies, native libraries, bundled fonts, and redistribution terms before distributing builds.

| Candidate | Release and declared license | Adoption decision |
| --- | --- | --- |
| [gpui](https://docs.rs/crate/gpui/0.3.0) | 0.3.0, Apache-2.0 | Phase 2 UI. The matching [gpui_platform 0.3.0](https://docs.rs/crate/gpui_platform/0.3.0) package selects the native platform backend. Verify their resolved dependencies in native CI. |
| [wgpu](https://docs.rs/crate/wgpu/31.0.1) | 31.0.1, MIT OR Apache-2.0 | Optional Phase 4 engine. Candidate backends are Metal, DX12, and Vulkan. Query required features and limits and retain CPU recovery. wgpu declares Rust 1.87. |
| [xcap](https://docs.rs/crate/xcap/0.10.0) | 0.10.0, Apache-2.0 | Phase 3 display-capture candidate. It exposes monitor recording and monitor/window snapshots. Window streaming requires a verified platform path. Check OS permissions, copy counts, and teardown on each backend. |
| [nokhwa](https://docs.rs/crate/nokhwa/0.10.11) | 0.10.11, Apache-2.0 | Phase 3 webcam candidate. Test AVFoundation, Media Foundation, and V4L2 separately. Enable the applicable native input and keep FFmpeg, OpenCV, and nokhwa's wgpu output out of the default path. |
| [image](https://docs.rs/crate/image/0.25.10) | 0.25.10, MIT OR Apache-2.0 | Phase 1 static decode with only PNG and JPEG if those formats meet fixture needs. Enforce input dimensions and memory limits. Declared Rust 1.88. |
| [rayon](https://docs.rs/crate/rayon/1.12.0) | 1.12.0, MIT OR Apache-2.0 | Add only if release benchmarks show the single-thread reference benefits from parallel row work. Use an owned pool or document shared scheduling. Declared Rust 1.80. |
| [serde](https://docs.rs/crate/serde/1.0.230) | 1.0.230, MIT OR Apache-2.0 | Add with the first persisted settings schema and migrations. Keep decoding presets separate from validating settings. Declared Rust 1.71. |
| [tracing](https://docs.rs/crate/tracing/0.1.44) | 0.1.44, MIT | Add when instrumenting stage timings and source lifecycle. Keep subscriber choice in Studio and emit no media or sensitive source identifiers. Declared Rust 1.65. |
| [tokio](https://docs.rs/crate/tokio/1.54.1) | 1.54.1, MIT | Defer. Native capture callbacks, dedicated bounded workers and GPUI scheduling can operate independently. Introduce a runtime only for a dependency or concurrency requirement. Declared Rust 1.85. |
| [ffmpeg-next](https://docs.rs/crate/ffmpeg-next/9.1.0) | 9.1.0, WTFPL for the bindings | Optional Phase 6 candidate for video files and recording. Verify compatible FFmpeg libraries, ABI, codecs, packaging, notices, and distribution obligations separately. Evaluate a user-provided FFmpeg executable or native codecs if bindings complicate supported builds. [FFmpeg licensing](https://ffmpeg.org/legal.html). |

The local Windows toolchain was Rust 1.99.1 on `x86_64-pc-windows-msvc` with Rustfmt and Clippy installed. Treat the declared minimum versions as inputs to a Phase 1 compiler pin and verify the actual dependency resolution on the CI matrix.

## GPUI presentation

Inspected GPUI 0.3.0 from the published Cargo package. Its source revision is [531fd5d](https://github.com/zed-industries/gpui/tree/531fd5df2f7fb9c6f8406f885c5254dfa5755ba9). The upstream desktop platform crates use Metal on macOS, DirectX 11 on Windows, and wgpu on Linux. That backend split affects texture ownership and resource sharing. [Upstream README](https://github.com/zed-industries/gpui/blob/531fd5df2f7fb9c6f8406f885c5254dfa5755ba9/README.md).

- `canvas` exposes a custom paint callback. `Window::paint_image` accepts `Arc<RenderImage>`, keys the sprite atlas by image identity and frame index, and uses the image's BGRA bytes on a cache miss. This is the first preview path. Confirm sustained updates and resource retirement with a moving synthetic frame. [GPUI window source](https://github.com/zed-industries/gpui/blob/531fd5df2f7fb9c6f8406f885c5254dfa5755ba9/crates/gpui/src/window.rs).
- `Window::paint_surface` is compiled for macOS and iOS and accepts `CFRetained<CVPixelBuffer>`. The reviewed API does not provide a portable import for an arbitrary `wgpu::Texture`. Treat Apple native-buffer presentation and platform-specific sharing as experiments that require explicit pixel-format, lifetime, and fence tests. [GPUI window source](https://github.com/zed-industries/gpui/blob/531fd5df2f7fb9c6f8406f885c5254dfa5755ba9/crates/gpui/src/window.rs).
- Start GPU experiments with an offscreen compute pass and bounded async staging into the image path. Compare cell-only readback to full raster readback and include GPUI upload in the end-to-end comparison. [wgpu buffer mapping](https://docs.rs/wgpu/31.0.1/wgpu/struct.Buffer.html).

## Capture decisions

XCap's source exposes `Monitor::video_recorder` and `Window::capture_image`. The crate describes recording as work in progress. Its macOS and Windows receiver can replace the oldest frame at capacity. The released X11 and Wayland recorders use unbounded `mpsc::channel()` queues. A bounded ASCIIFY mailbox downstream cannot bound that upstream queue. Use a capture backend with bounded buffering for production Linux streams. Evaluate a paced X11 adapter and a direct Wayland portal/PipeWire path. Consider direct Windows Graphics Capture or ScreenCaptureKit if a wrapper misses source or teardown requirements. [XCap package](https://docs.rs/crate/xcap/0.10.0), [X11 recorder source](https://docs.rs/crate/xcap/0.10.0/source/src/linux/xorg_video_recorder.rs), [Wayland recorder source](https://docs.rs/crate/xcap/0.10.0/source/src/linux/wayland_video_recorder.rs).

Nokhwa exposes enumeration, stream open and close, and frame retrieval. Adopt it after verifying camera permission, a native pixel format on each target, and release after a blocked frame wait. If a method cannot be interrupted within the required budget, use an adapter with a cancellable native wait. The libc and OS bindings should remain in capture adapters. [Nokhwa package and source](https://docs.rs/crate/nokhwa/0.10.11).

The research establishes source-level feasibility and gaps. Native builds, actual device capture, GPUI preview throughput, interop, and performance targets require experiments in later phases.
