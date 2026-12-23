// How light becomes the picture's colours, and how the sums of light are
// kept. Shared by the path tracer and the denoiser.

// Keeps colours as they are up to bright, then rolls them off to white
// (after Khronos' PBR Neutral).
fn neutral(c0: vec3f) -> vec3f {
    let start = 0.8 - 0.04;
    let m = min(c0.r, min(c0.g, c0.b));
    let off = select(0.04, m - 6.25 * m * m, m < 0.08);
    var c = c0 - off;
    let peak = max(c.r, max(c.g, c.b));
    if peak < start { return c; }
    let d = 1.0 - start;
    let top = 1.0 - d * d / (peak + d - start);
    c *= top / peak;
    let g = 1.0 - 1.0 / (0.15 * (peak - top) + 1.0);
    return mix(c, vec3f(top), g);
}

fn to_screen(c: vec3f) -> vec3f {
    let x = clamp(c, vec3f(0.0), vec3f(1.0));
    return select(1.055 * pow(x, vec3f(1.0 / 2.4)) - 0.055, x * 12.92, x <= vec3f(0.0031308));
}

// A pixel's light: its sum in the first three numbers, then how many
// samples (12 bits) and the mean of their brightness squared (a float
// without its last bits), for how noisy it is.
struct Sum { light: vec3f, count: f32, square: f32 }

fn unpack_sum(s: vec4u) -> Sum {
    return Sum(bitcast<vec3f>(s.xyz), f32(s.w >> 20u), bitcast<f32>((s.w & 0xfffffu) << 11u));
}

fn pack_sum(s: Sum) -> vec4u {
    let square = (bitcast<u32>(s.square) + (1u << 10u)) >> 11u;
    // One number at a time: on Metal, wgpu cannot cast three from a struct.
    return vec4u(
        bitcast<u32>(s.light.x),
        bitcast<u32>(s.light.y),
        bitcast<u32>(s.light.z),
        (u32(s.count) << 20u) | (square & 0xfffffu),
    );
}

fn brightness(c: vec3f) -> f32 { return dot(c, vec3f(0.2126, 0.7152, 0.0722)); }
