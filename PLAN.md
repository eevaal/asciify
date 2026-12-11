# Implementation plan

The project owner approved Phase 1. Phase 2 requires separate approval.

## Phase 0 — Research & Architecture

- [x] Inspect the workspace, Rust toolchain, GitHub access, and branch setup.
- [x] Verify dependency versions and licenses. Inspect GPUI presentation and capture-library APIs.
- [x] Document contracts, rendering, frame ownership, platform risks, benchmarks, and phase acceptance criteria.
- [x] Prepare the MIT license, ignore rules, and contributor instructions.
- [x] Configure and verify the GitHub Actions matrix on Windows 2025 x64, macOS 15 arm64, and Ubuntu 24.04 x64. The [Phase 0 run](https://github.com/eevaal/asciify/actions/runs/48792657804) passed on all three runners. Rust checks start when the workspace is added.
- [x] Publish Phase 0 to public `main` and verify the [milestones](https://github.com/eevaal/asciify/milestones), [issues](https://github.com/eevaal/asciify/issues), and labels.

## Phase 1 — Core Engine

The [Core Engine milestone](https://github.com/eevaal/asciify/milestone/2) tracks [workspace and contracts](https://github.com/eevaal/asciify/issues/2), [static conversion](https://github.com/eevaal/asciify/issues/3), and [CPU rasterization and benchmarks](https://github.com/eevaal/asciify/issues/4).

- [x] Add the Cargo workspace, lockfile, Rust 1.99.1 pin, core contracts, and reusable CPU surface.
- [x] Implement checked frame views and bounded PNG/JPEG decoding for static input.
- [x] Implement aspect-aware area sampling, tone controls, and deterministic glyph-coverage quantization.
- [x] Rasterize a fixed glyph set to one CPU output image using reusable storage.
- [x] Validate math, error paths, one-pixel and padded-stride inputs, reference raster output, and repeatability.
- [x] Run Rustfmt, Clippy, 19 tests, and locked builds on Windows, macOS, and Linux. Record the [native CI results](https://github.com/eevaal/asciify/actions/runs/48797993755) and [release-mode CPU baseline](docs/PERFORMANCE.md#phase-1-cpu-baseline).

## Later milestones

- [ ] Phase 2 — Verify GPUI startup, static preview, interactive settings, and atlas lifetime on target desktops.
- [ ] Phase 3 — Implement capture adapters and verify permissions, bounded buffering, device teardown, and CPU live-preview measurements.
- [ ] Phase 4 — Prototype GPU handoff, implement WGSL and glyph compositing, test CPU fallback, and qualify performance.
- [ ] Phase 5 — Implement advanced rendering features and versioned presets with fixtures.
- [ ] Phase 6 — Deliver still export, video playback, and recording with verified local files, cleanup, and licensing.
- [ ] Phase 7 — Package verified targets and publish the stable SemVer release on GitHub.
