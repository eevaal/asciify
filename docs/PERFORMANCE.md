# Performance and measurement

## Targets

| Scenario | Working target |
| --- | --- |
| MVP live preview | Sustain 30 new preview frames per second with a paced 30 FPS source and sufficient CPU headroom. The nominal frame budget is 33.3 ms. |
| Accelerated live preview | Sustain 60 new preview frames per second with a paced 60 FPS source on a documented supported GPU. The nominal frame budget is 16.7 ms. |
| Responsiveness | Keep capture, conversion, GPU mapping and file I/O off the UI thread. Maintain bounded memory and recover after overload, stop, and source changes. |

These are acceptance targets for the scenario below. Establish a separate baseline for each OS and engine backend.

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
