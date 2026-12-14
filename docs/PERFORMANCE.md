# Performance and measurement

## Targets

| Scenario | Working target |
| --- | --- |
| MVP live preview | Sustain 30 new preview frames per second with a paced 30 FPS source and sufficient CPU headroom. The nominal frame budget is 33.3 ms. |
| Accelerated live preview | Sustain 60 new preview frames per second with a paced 60 FPS source on a documented supported GPU. The nominal frame budget is 16.7 ms. |
| Responsiveness | Keep capture, conversion, GPU mapping and file I/O off the UI thread. Maintain bounded memory and recover after overload, stop, and source changes. |

These are acceptance targets for the scenario below. Establish a separate baseline for each OS and engine backend.

## Phase 1 CPU baseline

Measured on 2026-12-11 on an Intel Core i5-10400F (6 cores, 12 threads), Windows 11 Pro x64 build 26300, and Rust 1.99.1 `x86_64-pc-windows-msvc`. The [benchmark source](../crates/asciify-renderer/benches/cpu_reference.rs) generates two deterministic RGBA frames for each size. The timed conversion alternates the frames, uses neutral tone and the default 8 × 16 atlas, and reuses the cell and raster allocations after warmup. The decode stage uses one 7,082,088-byte PNG made from the first 1080p frame. PNG encoding and fixture creation happen outside the timed sections. Each stage uses 10 warmups and 60 single-threaded measurements in Cargo's optimized bench profile.

```sh
cargo bench --locked -p asciify-renderer --bench cpu_reference
```

| Input → grid → RGBA output | PNG decode p50 / p95 | Cell conversion p50 / p95 | Compositing p50 / p95 | Conversion + compositing p50 / p95 |
| --- | ---: | ---: | ---: | ---: |
| 1280 × 720 → 80 × 23 → 640 × 368 | — | 2.723 / 3.520 ms | 0.035 / 0.036 ms | 2.781 / 3.362 ms |
| 1920 × 1080 → 160 × 45 → 1280 × 720 | 23.735 / 25.227 ms | 6.053 / 7.168 ms | 0.141 / 0.149 ms | 6.305 / 8.292 ms |
| 3840 × 2160 → 240 × 68 → 1920 × 1088 | — | 25.972 / 27.682 ms | 0.313 / 0.454 ms | 26.171 / 29.269 ms |

These are headless CPU timings on one machine. Preview qualification in later phases also measures capture, graphics upload, presentation and sustained throughput on the target systems.

## Reproducible protocol

- Benchmark optimized builds on a reference 1920 × 1080 paced synthetic source with moving seeded patterns, a 160 × 45 grid, and a 1280 × 720 preview. Use static PNG input for decode tests and 720p/4K plus 80 × 24 and 240 × 68 grids as scaling checks. Document exact fixtures, input and raster dimensions, font, features, binary revision, compiler, capture backend, OS, compositor, CPU, GPU and driver.
- Warm up for 10 seconds, take three 60-second samples, and run a 10-minute soak with resize, settings changes, input switching, and stop/restart. Compare CPU, GPU with compact-grid readback, and GPU with bitmap readback using the same options. Verify capture paths independently with real devices.
- For paced input, collect one-second throughput windows, p50/p95/p99 processing latency and frame intervals, counts for received, dropped, completed and presented sequences, per-stage CPU timing and GPU time where queries are supported, and peak and post-warmup memory. On a qualifying reference machine, target mean throughput of at least 29.5 FPS or 59 FPS respectively across the 60-second samples, p95 intervals within 1.25 frame budgets, and under 2% drops after warmup. Treat intentionally overloaded and variable-content capture tests separately.
- Exercise a slow renderer and a slow consumer. Verify that only the newest pending preview survives, queues and retained bytes plateau, and the UI reacts by the next normal presentation opportunity. Measure stop-to-preview-clear and stop-to-device-release separately. Target at most 1 second for normal device release after calling stop and report exceptions such as a driver that cannot interrupt its frame wait.
- Start with benchmarks for decode, area sampling, tone-to-glyph conversion, glyph packing/compositing, upload, readback, and end-to-end preview. Capture reports with hardware metadata before making throughput claims. Keep hosted CI timings informational until a stable benchmark machine exists.

## Metrics shown in Studio

| Metric | Measurement |
| --- | --- |
| Capture FPS | Unique source frames accepted at the adapter, counted over a rolling monotonic interval. Unchanged window content can produce fewer frames. |
| Render FPS | Distinct completed preview sequences painted or submitted by Studio per rolling interval. Repaints of the same sequence are excluded. Without a display-present callback this measures submission. |
| Frame time | Interval between consecutive distinct preview submissions, shown in milliseconds. |
| Processing latency | Time from source callback receipt to the completed render ready for presentation. Measure receipt-to-submission separately to show presentation handoff cost. |
| Input resolution, grid and backend | Actual input dimensions, computed cell geometry, and backend of the currently shown result. |

Show unavailable metrics as unavailable. Use source PTS for playback and a monotonic local clock for latency unless a source clock has been calibrated. Report privacy-safe timings, drop reasons, queue occupancy and stage counters. Exclude media content and source names.

## Copy and allocation budget

A packed 1920 × 1080 BGRA frame occupies about 7.9 MiB. A single full-frame pass at 60 FPS moves about 475 MiB/s before driver transfers, upload, atlas storage or display scaling. A 160 × 45 grid at 16 bytes per cell is about 113 KiB. Measure copies at every boundary before choosing full-raster readback.

Start with one pending input, one running render and one pending preview. Count leases held by Studio, GPU staging and capture callbacks separately. An initial GPU limit of three in-flight submissions needs independent validation for backpressure, including retired buffers when the input resizes. Count bytes rather than relying on slot count alone. Use leased buffers for hot paths, release mapped memory promptly and avoid per-cell heap allocation. Add parallel work only after stage measurements justify it.

## Phase 3 live preview

Run the optimized desktop benchmark in a visible window with the default settings. Do not interact with the test window while it samples.

```sh
cargo run --locked --release -p asciify-studio -- --live-bench
```

Measured 2026-12-12 on Apple M3 arm64, macOS 27.3 build 26C5047e, WindowServer and the system Metal driver, Rust 1.100.1, GPUI 0.3.0. The [benchmark](../crates/asciify-studio/src/smoke.rs) used the pipeline in 8f95d78 before adding opt-in device diagnostics. The [pattern](../crates/asciify-capture/src/lib.rs) advances a wrapping horizontal ramp from seed 17 by three each frame and combines it with the row index using XOR. Input was 1920 × 1080 BGRA, paced at 30 Hz, neutral CPU conversion with the 8 × 16 reference atlas, 160 × 45 cells and a 1280 × 720 bitmap fitted to the resized Studio window. Each sample covers 60 seconds after a shared 10-second warmup.

| Sample | Received | Input drops | Completed | Submitted | FPS | Processing ms p50 / p95 / p99 | Submission ms p50 / p95 / p99 | Interval ms p50 / p95 / p99 |
| --- | ---: | ---: | ---: | ---: | ---: | --- | --- | --- |
| 1 | 1799 | 8 | 1792 | 1525 | 25.42 | 8.56 / 12.54 / 14.18 | 31.90 / 36.03 / 36.71 | 33.34 / 33.85 / 36.34 |
| 2 | 1769 | 18 | 1750 | 746 | 12.43 | 7.89 / 12.19 / 13.67 | 23.08 / 36.98 / 40.82 | 33.33 / 33.73 / 66.59 |
| 3 | 1798 | 4 | 1795 | 465 | 7.75 | 7.71 / 12.01 / 14.54 | 33.08 / 37.69 / 39.18 | 33.33 / 34.34 / 50.21 |

**Initial run.** Mean submission was 15.20 FPS against the 29.5 FPS floor. The adapter dropped 30 of 5366 inputs (0.56%). Studio completed 5337 renders but submitted only 2736 distinct frames. The three samples contained 8, 34 and 42 one-second windows with no submissions. Visibility and occlusion were not independently logged, so the cause of the gaps is unresolved. Interval percentiles alone miss these stalls. Two earlier attempts were interrupted and excluded. The harness now checks session identity and settings and rejects a missing timing sample.

Processing and submission distributions cover submitted sequences only. The timer starts when the synthetic frame is ready. Submission ends on a successful GPUI paint call. There is no display-present timestamp. Stage counts use independent boundaries, so a frame can span adjacent samples. Peak resident memory reported by macOS time was 132,972,544 bytes for Studio. The smoke test observed preview state clear in 0.006 ms and synthetic shutdown within 26.34 ms, including the test polling delay. See [device results](PLATFORM_SUPPORT.md#live-capture) separately. Per-stage live profiling, native driver memory bounds and Windows/Linux performance runs are still pending.

### Visible-window repeat and lifecycle soak

Run `cargo run --locked --release -p asciify-studio -- --live-soak` for the same three samples followed by repeated resize, tone inversion, live-to-static switching and restart through minute ten. The test checks that each restart receives a frame from its new generation. Closing the test window early fails the run. The quick CI smoke test exercises the same sources without extended sampling.

In the 6f6150e repeat on the same machine, GPUI reported a visible window at all 180 one-second boundaries. No second had zero submissions. This sampling cannot establish visibility between checks or retrospectively explain the first run.

| Sample | Received | Input drops | Completed | Submitted | FPS | Processing ms p50 / p95 / p99 | Submission ms p50 / p95 / p99 | Interval ms p50 / p95 / p99 |
| --- | ---: | ---: | ---: | ---: | ---: | --- | --- | --- |
| 1 | 1800 | 3 | 1797 | 1797 | 29.95 | 8.34 / 12.89 / 13.96 | 15.46 / 19.87 / 24.22 | 33.33 / 33.72 / 49.95 |
| 2 | 1799 | 3 | 1796 | 1796 | 29.93 | 9.15 / 13.03 / 14.59 | 15.29 / 29.89 / 30.92 | 33.33 / 50.12 / 50.70 |
| 3 | 1799 | 1 | 1798 | 1797 | 29.95 | 9.61 / 13.12 / 14.60 | 18.74 / 29.59 / 30.19 | 33.33 / 49.96 / 50.36 |

**Qualification is blocked on frame pacing.** The visible repeat averaged 29.94 FPS (5390 submissions in 180 seconds) and 7 of 5398 inputs were dropped (0.13%). Throughput and input drops meet the targets, but the second and third p95 intervals exceeded the 41.67 ms limit. These synthetic runs do not establish camera or display throughput.

The 600.50-second synthetic soak completed seven resize, settings, switch and restart cycles with no pool saturation. Studio RSS sampled every five seconds from 00:15 through 10:02 ranged from 44,272 to 67,584 KiB. It was 59,504 KiB at 00:15 and 46,768 KiB at the final sample. These observations cover the Studio process, excluding native device helpers and separate driver allocations. The last minute ended with GPUI reporting the window invisible, 1663 received, 72 pending replacements and only 22 submissions. Visibility was sampled once at that minute boundary. The test still observed a fresh generation on restart, then preview clear in 0.107 ms and synthetic stop within 229.96 ms. The lifecycle assertions passed independently of the pacing criteria.

## Phase 4 GPU handoff probe

Run on a visible desktop with a native adapter. The second command exercises the hardware test normally skipped in CI.

```sh
cargo run --locked --release -p asciify-studio --features gpu-probe -- --gpu-handoff
cargo test --locked --release -p asciify-renderer --features gpu-probe --lib -- --include-ignored --nocapture
```

On 2026-12-14 the [Studio probe](../crates/asciify-studio/src/gpu_probe.rs) at `1ada7e9` ran on Apple M3 arm64, macOS 27.3 build 26C5047e, WindowServer, system Metal, Rust 1.100.1, wgpu 31.0.1 and GPUI 0.3.0. wgpu supplied no separate driver version. This is the only adapter tested. DX12 and Vulkan remain unverified.

### From validated cells to GPUI

Each path displays the same moving bands of 160 × 45 ASCII cells at 1280 × 720 pixels. The probe checks both GPU outputs byte for byte against the CPU during ten warmup frames per path. It then measures 120 frames per path, waiting for the first successful paint of each image ID before issuing another. The separate hardware test matched the CPU for all 95 printable ASCII characters in both ink modes with padded rows and repeated staging reuse.

Times below are p50 / p95 / p99 in milliseconds from one release run. Worker time starts after grid validation and ends with a new RenderImage. It includes any queue writes, GPU work, mapping and packing. Paint time covers the host call to GPUI's `paint_image` for a fresh image. Total time starts with the same grid and ends when that call returns successfully, including UI scheduling. These measurements exclude input conversion, capture and startup. They cannot establish GPU upload completion, display presentation or sustained FPS.

| Path | Worker | Paint call | Total | Staging bytes |
| --- | ---: | ---: | ---: | ---: |
| CPU raster | 0.561 / 1.343 / 1.448 | 1.202 / 2.016 / 2.158 | 16.381 / 16.882 / 17.236 | 0 |
| Cell readback and CPU raster | 2.092 / 3.236 / 3.319 | 1.791 / 2.434 / 2.544 | 16.357 / 16.911 / 17.202 | 7,200 |
| WGSL raster and bitmap readback | 2.342 / 3.400 / 3.496 | 1.805 / 2.281 / 2.491 | 16.369 / 17.261 / 17.384 | 3,686,400 |

### Per-frame copies and decision

All paths make one full 3,686,400-byte host copy into owned image storage and submit one fresh bitmap to the [GPUI atlas](RESEARCH.md#gpui-presentation). The CPU paths copy the raster surface. The GPU bitmap path copies the mapped rows directly into packed image storage. Counts below cover additional explicit operations in the [handoff code](../crates/asciify-renderer/src/handoff.rs). They exclude internal driver and GPUI copies.

| Path | Host grid copies | Queue writes | GPU copies to one reusable staging slot |
| --- | ---: | --- | --- |
| CPU raster | 0 | 0 | 0 |
| Cell readback | 1 | 1 grid of 7,200 bytes | 1 buffer copy of 7,200 bytes |
| Bitmap readback | 1 | 1 grid of 7,200 bytes and 1 four-byte ink value | 1 texture copy of 3,686,400 bytes |

The GPU paths upload a CPU-generated grid to isolate handoff costs. Neither improved worker time. Compact readback needs 512 times less staging memory, making it the first candidate to retest with GPU-generated cells. The bitmap path also holds an offscreen texture and a persistent glyph atlas outside staging. The similar total times give no reason yet to add platform-specific native sharing. Keep CPU rendering as the default. Neither GPU path qualifies for live preview until the full paced protocol, driver checks and recovery tests pass.
