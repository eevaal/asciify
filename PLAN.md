# Implementation plan

Phase 0 is the authorized scope. Phase 1 requires explicit approval from the project owner.

## Phase 0 — Research & Architecture

- [x] Inspect the workspace, Rust toolchain, GitHub access, and branch setup.
- [x] Verify dependency versions and licenses. Inspect GPUI presentation and capture-library APIs.
- [x] Document contracts, rendering, frame ownership, platform risks, benchmarks, and phase acceptance criteria.
- [x] Prepare the MIT license, ignore rules, and contributor instructions.
- [ ] Configure and verify the GitHub Actions build matrix for the future workspace.
- [ ] Publish Phase 0 to public `main` and verify the milestones, issues, and labels.

## Phase 1 — Core Engine

- [ ] Add the Cargo workspace, lockfile, compiler pin, core crate, and CPU renderer.
- [ ] Implement checked frame views and bounded PNG/JPEG decoding for static input.
- [ ] Implement aspect-aware area sampling, tone controls, and deterministic glyph-coverage quantization.
- [ ] Rasterize a fixed glyph set to one CPU output image using reusable storage.
- [ ] Validate math, error paths, one-pixel and padded-stride inputs, reference raster output, and repeatability.
- [ ] Run format, Clippy, tests, builds, and release-mode benchmarks. Record results in the plan or evidence linked from GitHub.

## Later milestones

- [ ] Phase 2 — Verify GPUI startup, static preview, interactive settings, and atlas lifetime on target desktops.
- [ ] Phase 3 — Implement capture adapters and verify permissions, bounded buffering, device teardown, and CPU live-preview measurements.
- [ ] Phase 4 — Prototype GPU handoff, implement WGSL and glyph compositing, test CPU fallback, and qualify performance.
- [ ] Phase 5 — Implement advanced rendering features and versioned presets with fixtures.
- [ ] Phase 6 — Deliver still export, video playback, and recording with verified local files, cleanup, and licensing.
- [ ] Phase 7 — Package verified targets and publish the stable SemVer release on GitHub.
