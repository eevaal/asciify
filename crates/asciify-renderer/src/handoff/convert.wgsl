// Integer overlap weights match CpuConverter even for fractional footprints.
struct Settings {
    width: u32, height: u32, columns: u32, rows: u32,
    red_shift: u32, background: f32, reverse: u32, count: u32,
    contrast: f32, brightness: f32, exponent: f32,
    ramp: array<u32, 95>,
}
@group(0) @binding(0) var<storage, read> pixels: array<u32>;
@group(0) @binding(1) var<storage, read> config: Settings;
@group(0) @binding(2) var<storage, read> linear: array<f32, 256>;
@group(0) @binding(3) var<storage, read_write> cells: array<atomic<u32>>;
var<workgroup> sums: array<f32, 64>;

@compute @workgroup_size(64)
fn convert(@builtin(workgroup_id) cell: vec3u,
           @builtin(local_invocation_index) lane: u32) {
    let size = vec2u(config.width, config.height);
    let grid = vec2u(config.columns, config.rows);
    let start = cell.xy * size;
    let end = start + size;
    let origin = start / grid;
    let extent = (end + grid - 1u) / grid - origin;
    var sum = 0.0;
    for (var i = lane; i < extent.x * extent.y; i += 64u) {
        let xy = origin + vec2u(i % extent.x, i / extent.x);
        let weights = min(end, (xy + 1u) * grid) - max(start, xy * grid);
        let p = pixels[xy.y * config.width + xy.x];
        let r = linear[(p >> config.red_shift) & 255u];
        let g = linear[(p >> 8u) & 255u];
        let b = linear[(p >> (16u - config.red_shift)) & 255u];
        let luma = dot(vec3f(r, g, b), vec3f(0.2126, 0.7152, 0.0722));
        let alpha = f32(p >> 24u) / 255.0;
        sum += f32(weights.x * weights.y) * mix(config.background, luma, alpha);
    }
    sums[lane] = sum;
    for (var step = 32u; step > 0u; step >>= 1u) {
        workgroupBarrier();
        if lane < step {
            sums[lane] += sums[lane + step];
        }
    }
    if lane == 0u {
        let mean = sums[0] / f32(size.x * size.y);
        var tone = clamp((mean - 0.5) * config.contrast + 0.5 + config.brightness, 0.0, 1.0);
        if config.exponent != 1.0 && tone > 0.0 {
            tone = pow(tone, config.exponent);
        }
        let coverage = select(tone, 1.0 - tone, config.reverse != 0u);
        let bin = min(u32(coverage * f32(config.count)), config.count - 1u);
        let index = cell.y * grid.x + cell.x;
        // Each workgroup owns a different byte of a cleared word.
        atomicOr(&cells[index / 4u], config.ramp[bin] << (8u * (index % 4u)));
    }
}
