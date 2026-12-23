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

// Soft in the lights and the darks, like film: AgX, by Troy Sobotka, with
// its curve as a polynomial.
fn film(c: vec3f) -> vec3f {
    let into = mat3x3f(
        0.842479062253094, 0.0423282422610123, 0.0423756549057051,
        0.0784335999999992, 0.878468636469772, 0.0784336,
        0.0792237451477643, 0.0791661274605434, 0.879142973793104,
    );
    let out = mat3x3f(
        1.19687900512017, -0.0528968517574562, -0.0529716355144438,
        -0.0980208811401368, 1.15190312990417, -0.0980434501171241,
        -0.0990297440797205, -0.0989611768448433, 1.15107367264116,
    );
    // In stops, from the darkest it tells apart to the brightest.
    let x = clamp((log2(max(into * c, vec3f(1e-10))) + 12.47393) / 16.5, vec3f(0.0), vec3f(1.0));
    let x2 = x * x;
    let x4 = x2 * x2;
    let y = 15.5 * x4 * x2 - 40.14 * x4 * x + 31.96 * x4 - 6.868 * x2 * x + 0.4298 * x2
        + 0.1191 * x - 0.00232;
    return clamp(out * y, vec3f(0.0), vec3f(1.0));
}

// Light as the picture shows it: `gain` is the exposure and warmth.
fn develop(light: vec3f, gain: vec3f, look: u32) -> vec3f {
    let c = light * gain;
    if look == 1u { return film(c); }
    if look == 2u { return to_screen(c); }
    return to_screen(neutral(c));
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
