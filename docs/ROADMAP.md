# Roadmap

Each phase is a milestone with exit criteria. Phase 2 was approved by the project owner. Phase 3 requires separate approval.

| Phase | Deliverable | Exit criteria |
| --- | --- | --- |
| 0 — Research & Architecture | Design, dependency and OS review, initial GitHub setup, CI configuration, and issue backlog. | Publish reviewed documentation and MIT license to public `main`. Verify the phase milestones and backlog. Confirm CI configuration and report the limits of docs-only runs. |
| 1 — Core Engine | Cargo workspace, static PNG/JPEG ingest, validated glyph ramp and geometry, CPU cell conversion and raster reference. | Deterministic fixtures pass for color interpretation, quantization, aspect, bounds, and invalid input. Rustfmt, Clippy, tests, and native builds pass on the three CI targets. Record release-mode baselines. |
| 2 — GPUI Studio | Native Studio with a single-surface static image preview, source/settings UI, full-screen mode, and actual status data when available. | Verify native startup, image selection and interactive settings on target desktop sessions. Verify changing previews and image-atlas retirement under load. |
| 3 — Real-Time Capture | Display/window and webcam source adapters with explicit permissions, capability detection, bounded queues, and stop/restart. | Verify each enabled path on a target desktop, including denial, unavailable sources, switching, stop/restart and revocation where applicable. Capture a 30 FPS reference scenario or record the measured release-blocking gap. |
| 4 — GPU Acceleration | Optional WGSL conversion, glyph atlas, offscreen batching and presentation adapter with CPU recovery. | Compare CPU/GPU fixtures, exercise loss recovery, and publish end-to-end throughput and latency evidence. Enable GPU mode where measured qualification supports it. |
| 5 — Advanced Rendering | RGB and palette modes, Braille, dithering, edge detection, and persisted presets. | Golden fixtures cover output modes, and presets round-trip with validation and schema compatibility. Preview metrics cover enabled features. |
| 6 — Export & Recording | Still-image export, local video files, and recording with bounded encoding. | Verify output dimensions, timestamps, overload and encoder failure behavior, disk errors, cancellation, and complete finalization. Review packaging and redistribution of selected codecs. |
| 7 — Public Release | Packages for verified targets, user documentation, and the first stable GitHub Release. | Pass the release matrix, desktop smoke tests, privacy and dependency review, and artifact installation checks. Publish versioned release notes and checksums. |

Use [Semantic Versioning](https://semver.org/) with `vMAJOR.MINOR.PATCH` tags and GitHub Releases. Use `0.y.z` versions and pre-release identifiers when appropriate before declaring stable user and SDK contracts. Tag checked commits and include known limitations, the supported target matrix, third-party notices, and checksums with the release. No binaries ship during Phase 0.

Future integrations include an OBS filter, an Unreal Engine 5 post-process plugin, and a reusable SDK. They share rendering specifications, settings schemas and fixtures where useful.
