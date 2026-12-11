# Rendering

## CPU reference

1. Validate byte stride, image dimensions, crop and orientation, supported formats, and renderer limits. Fit the source inside the preview or an explicit crop. Preserve aspect ratio. With a fixed column count, derive rows as `round(columns * source_height * glyph_advance / (source_width * line_height))`, clamped to at least one and to the configured grid limit. Use the actual rasterized advance and line height to account for glyph proportions and HiDPI.
2. Convert source RGB from sRGB to linear RGB and composite straight alpha over the selected background in linear light. Average area-weighted coverage for each cell. Test fractional cell edges as well as tiny or heavily downsampled images. Use an area reference first and compare faster separable or integral approaches against it.
3. Derive relative luminance from Rec. 709 coefficients `0.2126 R + 0.7152 G + 0.0722 B`. Apply brightness and contrast around middle gray, clamp, then apply configurable gamma as `value^(1/gamma)` with validated positive gamma. Preserve the averaged RGB for colored foreground. Apply saturation as interpolation away from luminance, with clamping. Keep tone inversion separate from style foreground/background inversion.
4. Quantize luminance to a glyph density. For white-on-black, coverage increases with tone. For black-on-white, use the inverse coverage. Phase 1 can use a documented, sparse-to-dense ramp and evenly spaced bins. Lock exact thresholds, ties, clamping, and both inversion controls in tests. Later allow density measurement from the selected font's glyph masks and nearest-density lookup. Define stable replacement for missing or non-single-cell glyphs.
5. Produce a row-major cell grid. Rasterize each unique glyph once at the configured font, size, and scale, then composite masks into one output surface. Preserve grid geometry between ASCII and the raster output. Make exported image encoding independent of preview texture ownership.

Phase 1 uses a legally redistributable font if bundling is needed and checks glyph advance, line height, and stable fallback explicitly. Use fixed metrics and synthetic masks for portable output assertions. The algorithm's portable contract is the cell grid with documented quantization. Validate pixel-matching fixtures with a pinned rasterizer and font.

## Extended modes

- RGB mode carries averaged cell color. Monochrome mode uses the selected foreground and background. Custom palettes map colors using a documented distance metric in a consistent color space with deterministic ties.
- Ordered dithering perturbs quantization using fixed cell coordinates and a configurable strength. Explore Floyd–Steinberg for CPU/offline rendering with defined traversal, clamping, and edge handling. Avoid independently parallelizing dependent diffusion rows.
- Edge detection computes Sobel magnitude on sampled luminance with defined border handling. Blend or threshold this signal explicitly and keep uniform-field and step-edge fixtures.
- Braille uses a 2-by-4 sample grid per cell. Dot order per column is 1, 2, 3, 7 on the left and 4, 5, 6, 8 on the right. Form the mask with bit `dot - 1` and emit `U+2800 + mask`. Test all eight single dots, empty/full masks, and partial cells. Choose an available glyph or synthesize the dot mask as part of the coverage atlas.

## GPU pipeline

Upload supported CPU input once per frame. Introduce native capture-texture import only after measuring it on the target backend. Convert and downsample in WGSL, retain tiles or intermediate textures on the device, and write glyph IDs plus color into a storage buffer. Compare integer quantization and floating-point tolerance against CPU fixtures, including samples near bin edges. A glyph atlas with padding and nearest or suitable filtered sampling supports one instanced draw into an offscreen target. Keep atlas updates tied to font and scale changes.

Test two GPUI handoffs. Read back compact cells and rasterize on CPU, or composite on GPU and read back a BGRA bitmap. Use a finite staging ring and async mapping on the render worker. Honor wgpu's row alignment when copying a texture to a buffer, strip padding where necessary, and release mapped views before unmapping and reusing a slot. Present only completed frames. A device loss, missing limits, or staging failure routes to CPU and updates the backend label after CPU output completes. [wgpu buffer API](https://docs.rs/wgpu/31.0.1/wgpu/struct.Buffer.html).

The CPU engine is a fallback for ASCIIFY's conversion and rasterization. GPUI still needs a working platform renderer to show Studio. The headless engine remains usable when Studio cannot initialize graphics.
