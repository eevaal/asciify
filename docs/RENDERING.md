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

## Planned GPU pipeline

Upload supported CPU input once per frame. Introduce native capture-texture import only after measuring it on the target backend. Convert and downsample in WGSL, retain tiles or intermediate textures on the device, and write glyph IDs plus color into a storage buffer. Compare integer quantization and floating-point tolerance against CPU fixtures, including samples near bin edges. A glyph atlas with padding and nearest or suitable filtered sampling supports one instanced draw into an offscreen target. Keep atlas updates tied to font and scale changes.

Test two GPUI handoffs. Read back compact cells and rasterize on CPU, or composite on GPU and read back a BGRA bitmap. Use a finite staging ring and async mapping on the render worker. Honor wgpu's row alignment when copying a texture to a buffer, strip padding where necessary, and release mapped views before unmapping and reusing a slot. Present only completed frames. A device loss, missing limits, or staging failure routes to CPU and updates the backend label after CPU output completes. [wgpu buffer API](https://docs.rs/wgpu/31.0.1/wgpu/struct.Buffer.html).

The CPU engine is a fallback for ASCIIFY's conversion and rasterization. GPUI still needs a working platform renderer to show Studio. The headless engine remains usable when Studio cannot initialize graphics.
