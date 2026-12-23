// The path tracer's picture over the viewport's faces, stretched to fit.

struct Out { @builtin(position) pos: vec4f, @location(0) uv: vec2f }

@group(0) @binding(0) var picture: texture_2d<f32>;
@group(0) @binding(1) var smoothly: sampler;

@vertex
fn lay_vs(@builtin(vertex_index) i: u32) -> Out {
    let uv = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return Out(vec4f(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0), uv);
}

@fragment
fn lay_fs(in: Out) -> @location(0) vec4f {
    return textureSampleLevel(picture, smoothly, in.uv, 0.0);
}
