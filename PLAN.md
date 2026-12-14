# Implementation plan

The project owner approved Phase 4. Phase 3 capture qualification remains open.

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

## Phase 2 — GPUI Studio

The [GPUI Studio milestone](https://github.com/eevaal/asciify/milestone/3) tracks the [native preview path](https://github.com/eevaal/asciify/issues/5) and [Studio controls](https://github.com/eevaal/asciify/issues/6).

- [x] Build matched GPUI packages and present the CPU raster as a single native preview image. The [first Studio build](https://github.com/eevaal/asciify/actions/runs/48826246642) passed on Windows, macOS, and Linux.
- [x] Add local PNG/JPEG selection, render controls, full-screen mode, and measured status.
- [x] Verify native startup, resize, redraw coalescing, and CPU image retirement on the [desktop smoke matrix](https://github.com/eevaal/asciify/actions/runs/48828253742). Record [platform prerequisites and atlas diagnostic limits](docs/PLATFORM_SUPPORT.md#studio-smoke-tests).

## Phase 3 — Real-Time Capture

The [Real-Time Capture milestone](https://github.com/eevaal/asciify/milestone/4) tracks [display and window capture](https://github.com/eevaal/asciify/issues/7), [webcams](https://github.com/eevaal/asciify/issues/8) and [bounded live preview](https://github.com/eevaal/asciify/issues/9). Qualification remains open.

- [x] Integrate a three-lease capture pool, replaceable input, bounded rendering, generation checks, explicit stop, source switching and measured live status.
- [x] Exercise the synthetic 1080p source, slow consumers, saturated buffers, stalled read cancellation, settings, stop/restart and return to static input on macOS.
- [x] Verify [macOS window and camera delivery](docs/PLATFORM_SUPPORT.md#manual-capture-checks), window-to-camera switching and helper exit on the local desktop.
- [x] Record the [three-sample CPU preview gap](docs/PERFORMANCE.md#phase-3-live-preview). The visible-window repeat reached 29.94 FPS, with p95 intervals above budget in two samples.
- [ ] Verify the remaining macOS permission and device cases, Windows and Linux builds and native capture, including Wayland GNOME/KDE picker differences.
- [x] Complete the [ten-minute lifecycle soak](docs/PERFORMANCE.md#visible-window-repeat-and-lifecycle-soak) with seven synthetic source restarts and sampled memory.
- [ ] Qualify frame pacing at 30 FPS and characterize visibility-related submission gaps.

## Phase 4 — GPU Acceleration

The [GPU Acceleration milestone](https://github.com/eevaal/asciify/milestone/5) tracks [GPUI handoff measurements](https://github.com/eevaal/asciify/issues/10) and [optional WGSL rendering with CPU recovery](https://github.com/eevaal/asciify/issues/11).

- [x] Compare CPU rasterization, compact cell readback and WGSL bitmap readback from a fixed grid in a [native Studio window on Metal](docs/PERFORMANCE.md#phase-4-gpu-handoff-probe).
- [x] Check both readback paths against the CPU raster for printable ASCII, both ink settings and padded rows on Apple M3.
- [x] Convert source frames to cells in [WGSL](crates/asciify-renderer/src/handoff/convert.wgsl) and verify [CPU parity and quantization tolerances](docs/RENDERING.md#gpu-frame-conversion) on Metal.
- [x] Check device capabilities and exercise same-frame CPU recovery after deliberate device destruction on both paths. Verify [720p through 4K fixtures](docs/PERFORMANCE.md#hardware-parity-and-recovery).
- [x] Measure the [paced 1080p reference](docs/PERFORMANCE.md#phase-4-paced-frame-conversion) through GPUI on Apple M3. Both GPU modes passed three visible 60-second samples. Complete the ten-minute lifecycle run with cell readback.
- [ ] Qualify DX12 and Vulkan independently, verify native sources and recovery on target desktops and review per-driver enablement. Keep GPU rendering opt-in and CPU as the default.

## Later milestones

- [ ] Phase 5 — Implement advanced rendering features and versioned presets with fixtures.
- [ ] Phase 6 — Deliver still export, video playback, and recording with verified local files, cleanup, and licensing.
- [ ] Phase 7 — Package verified targets and publish the stable SemVer release on GitHub.
