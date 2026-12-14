// A workgroup paints one 8x16 cell. Four one-byte glyphs share a word.
@group(0) @binding(0) var<storage, read> glyphs: array<u32>;
@group(0) @binding(1) var<storage, read> masks: array<u32>;
@group(0) @binding(2) var bitmap: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(3) var<uniform> dark_ink: u32;

@compute @workgroup_size(8, 16)
fn composite(@builtin(workgroup_id) cell: vec3u,
             @builtin(local_invocation_id) local: vec3u,
             @builtin(global_invocation_id) pixel: vec3u) {
    let index = cell.y * (textureDimensions(bitmap).x / 8u) + cell.x;
    let glyph = (glyphs[index / 4u] >> (8u * (index % 4u))) & 255u;
    let row = masks[glyph * 16u + local.y];
    let gray = f32(((row >> local.x) & 1u) ^ dark_ink);
    textureStore(bitmap, pixel.xy, vec4f(gray, gray, gray, 1.0));
}
