// Accurate X-ray's last step (View & Materials Polish part 3): the faces'
// weighted colours, averaged, laid over the picture as much as the faces
// cover it.

@group(0) @binding(0) var accum_tex: texture_2d<f32>;
@group(0) @binding(1) var reveal_tex: texture_2d<f32>;

// One triangle over the whole picture.
@vertex
fn oit_vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);
}

@fragment
fn oit_fs(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let k = vec2<i32>(pos.xy);
    let reveal = textureLoad(reveal_tex, k, 0).r;
    if (reveal >= 0.9999) {
        discard;
    }
    let a = textureLoad(accum_tex, k, 0);
    return vec4<f32>(a.rgb / clamp(a.a, 1e-4, 5e4), 1.0 - reveal);
}
