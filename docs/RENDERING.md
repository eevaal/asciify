# Rendering

## CPU reference

1. Validate byte stride, dimensions, and crop bounds. Fit the original frame or a borrowed crop using the requested column limit. Derive rows as `round(columns * source_height * glyph_advance / (source_width * line_height))`. When the row or cell budget constrains the fit, reduce columns while preserving the nearest feasible cell aspect. Both axes have at least one cell.
2. Convert source RGB from sRGB to linear RGB and composite straight alpha over the selected background in linear light. Average area-weighted coverage for each cell. Test fractional cell edges as well as tiny or heavily downsampled images. Use an area reference first and compare faster separable or integral approaches against it.
3. Derive relative luminance from Rec. 709 coefficients `0.2126 R + 0.7152 G + 0.0722 B`. Apply brightness and contrast around middle gray, clamp, then apply configurable gamma as `value^(1/gamma)` with validated positive gamma. Preserve the averaged RGB for colored foreground. Apply saturation as interpolation away from luminance, with clamping. Keep tone inversion separate from style foreground/background inversion.
4. Quantize luminance to a glyph density. For white-on-black, coverage increases with tone. For black-on-white, use the inverse coverage. In Phase 1, use `min(floor(coverage * ramp_length), ramp_length - 1)` to select from a sparse-to-dense ramp. Ties at a bin boundary select the denser glyph. The ramp accepts 1–95 printable ASCII characters. Later phases can measure coverage from a selected font and use nearest-density lookup.
5. Produce a row-major cell grid and composite glyph tiles into a single reusable RGBA8 surface. The reference renderer uses fixed 8 × 16 pixel cells containing original 5 × 7 bitmaps with doubled scanlines. Both ink styles are expanded into RGBA tiles once at compile time. The atlas covers the built-in ramp and `?`. Custom printable ASCII glyphs remain in the cell grid and use `?` when rasterized without a tile. The fixed renderer rejects other cell metrics.

The bitmap masks are covered by the project's MIT license. Reference tests verify increasing mask coverage across the default ramp, exact pixels for a known mask, and stable fallback. Future font-backed rasterizers can validate their output with a pinned rasterizer and font.

### Static input limits

The reader accepts PNG and JPEG by signature, with a 32 MiB encoded limit, an 8,192-pixel edge limit, and at most 16,777,216 decoded pixels. The codec also receives a best-effort allocation budget. The first image is oriented using EXIF and converted to packed RGBA8 with straight alpha. Embedded RGB ICC profiles up to 1 MiB are converted to sRGB using the `moxcms` version already resolved by `image`. Unsupported or malformed ICC profiles produce errors when the decoder exposes them. Images without an ICC profile use sRGB samples. Phase 1 has no separate interpretation for other transfer metadata such as standalone PNG gamma tags or HDR signaling.

## Extended modes

- RGB mode carries averaged cell color. Monochrome mode uses the selected foreground and background. Custom palettes map colors using a documented distance metric in a consistent color space with deterministic ties.
- Ordered dithering perturbs quantization using fixed cell coordinates and a configurable strength. Explore Floyd–Steinberg for CPU/offline rendering with defined traversal, clamping, and edge handling. Avoid independently parallelizing dependent diffusion rows.
- Edge detection computes Sobel magnitude on sampled luminance with defined border handling. Blend or threshold this signal explicitly and keep uniform-field and step-edge fixtures.
- Braille uses a 2-by-4 sample grid per cell. Dot order per column is 1, 2, 3, 7 on the left and 4, 5, 6, 8 on the right. Form the mask with bit `dot - 1` and emit `U+2800 + mask`. Test all eight single dots, empty/full masks, and partial cells. Choose an available glyph or synthesize the dot mask as part of the coverage atlas.

## GPU handoff experiment

The optional `gpu-probe` feature adds [wgpu readback](../crates/asciify-renderer/src/handoff.rs) and a [Studio benchmark](../crates/asciify-studio/src/gpu_probe.rs). It starts with validated ASCII cells. One path maps the packed cell bytes for CPU rasterization. The other uses a [WGSL compute pass](../crates/asciify-renderer/src/handoff.wgsl) with one 8 × 16 workgroup per glyph. It reads row masks derived from the CPU atlas and writes a single RGBA8 texture. Monochrome output has identical RGBA and BGRA byte order.

Each worker owns one staging buffer. It requests [asynchronous mapping](https://docs.rs/wgpu/31.0.1/wgpu/struct.BufferSlice.html#method.map_async), waits with a bounded [device poll](https://docs.rs/wgpu/31.0.1/wgpu/struct.Device.html#method.poll), strips [row padding](https://docs.rs/wgpu/31.0.1/wgpu/constant.COPY_BYTES_PER_ROW_ALIGNMENT.html) and releases the view before unmapping. The probe reports failure if a GPU path fails so a CPU retry cannot skew the [measurements](PERFORMANCE.md#phase-4-gpu-handoff-probe).

## GPU frame conversion

Studio opts in with `--gpu-cells` or `--gpu-bitmap` in a build with the `gpu` feature. The shared [frame renderer](../crates/asciify-renderer/src/frame.rs) accepts the same validated frame view and immutable settings as the CPU. It fits the same reference grid, checks compute support, buffer limits and bitmap storage capability where needed, then creates a worker-owned device. It reuses the device and readback slot for the grid geometry. A grid resize rebuilds the resources. A larger input at the same geometry grows the source allocation.

The [upload code](../crates/asciify-renderer/src/handoff/convert.rs) packs active rows in a single queue write, including cropped views and padded strides. The [shader](../crates/asciify-renderer/src/handoff/convert.wgsl) uses one 64-lane workgroup per cell. Integer intersections preserve fractional area weights. A lookup table linearizes sRGB. The shader selects RGBA or BGRA channel order, composites straight alpha against the ink background, reduces Rec. 709 luminance, applies tone controls and quantizes against the selected ramp. Each group writes its own byte with an atomic OR into a cleared packed buffer. The bitmap mode reads that buffer directly in a second dispatch, without an intermediate readback.

The GPU uses f32 while the CPU sums in f64. The hardware fixtures require identical monochrome bytes for both paths, both ink styles, RGBA and BGRA crops, odd strides, changes of geometry and adjusted tone. Tests compare raw glyph IDs for one, four and 95 bins. They require exact representable quarter ties and exact results one millionth of a coverage unit on either side. They allow a difference of one adjacent bin at non-binary 95-step boundaries. These fixture tolerances do not imply bit-exact agreement for arbitrary inputs.

### Recovery and presentation

Initialization, unsupported device limits, device loss, validation errors and failed readbacks return typed errors. The worker discards the failed GPU state, retries the same borrowed input with the same settings on the CPU and keeps that renderer on CPU for the session. The displayed engine changes with the completed image. An independent live session may request a fresh device. GPUI still needs its own working platform renderer. The headless CPU engine has no graphics dependency.

Studio protects a pending image until its first successful paint or 30 ms from frame receipt, whichever comes first. Capture can replace the newest waiting frame throughout that interval. Stop, source changes and new settings invalidate stale output. The [paced benchmark](PERFORMANCE.md#phase-4-paced-frame-conversion) rejects a backend change so a CPU recovery cannot qualify GPU performance.
