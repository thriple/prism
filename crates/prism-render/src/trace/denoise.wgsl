// The denoiser: evens out the grain of a picture with few samples. Each
// pixel is averaged with those around it that show the same surface and
// whose light differs by no more than their noise, over wider and wider
// rings (after Dammertz 2010 and Schied 2017). Colours are taken out first
// and put back after, so images on faces stay sharp. The more samples, the
// less it changes.

struct Uniforms {
    right: vec3f, foc: f32,
    up: vec3f, width: f32,
    forward: vec3f, height: f32,
    parallel: f32, step: i32, loose: f32, look: u32,
    gain: vec3f,
}

@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var<storage, read> sums: array<vec4u>;
@group(0) @binding(2) var<storage, read> guides: array<vec4u>;
// Light without the surface's colour, and how noisy it is (variance).
@group(0) @binding(3) var<storage, read> from_: array<vec4f>;
@group(0) @binding(4) var<storage, read_write> to: array<vec4f>;
@group(0) @binding(5) var picture: texture_storage_2d<rgba8unorm, write>;

struct Guide { colour: vec3f, n: vec3f, near: f32 }

fn guide_at(i: u32) -> Guide {
    let g = guides[i];
    let a = unpack2x16float(g.x);
    let b = unpack2x16float(g.y);
    let c = unpack2x16float(g.z);
    return Guide(max(vec3f(a, b.x), vec3f(1e-3)), vec3f(b.y, c), bitcast<f32>(g.w));
}

fn index(q: vec2i) -> u32 { return u32(q.y) * u32(u.width) + u32(q.x); }

fn inside(q: vec2i) -> bool {
    return all(q >= vec2i(0)) && q.x < i32(u.width) && q.y < i32(u.height);
}

// Where a pixel's surface is, from the eye.
fn place(q: vec2i, near: f32) -> vec3f {
    let x = f32(q.x) + 0.5 - u.width * 0.5;
    let z = u.height * 0.5 - f32(q.y) - 0.5;
    if u.parallel > 0.0 {
        return (u.right * x + u.up * z) * u.parallel + u.forward / near;
    }
    return normalize(u.forward + (u.right * x + u.up * z) / u.foc) / near;
}

// How much two pixels show the same surface, 0 to 1.
fn same(a: Guide, at: vec3f, b: Guide, q: vec2i) -> f32 {
    let d = a.n - b.n;
    let turned = dot(d, d) * 40.0;
    if turned > 12.0 { return 0.0; }
    // Both the backdrop, or one of them.
    if a.near == 0.0 || b.near == 0.0 { return select(0.0, 1.0, a.near == b.near); }
    let pixel = select(1.0 / (a.near * u.foc), u.parallel, u.parallel > 0.0);
    let off = abs(dot(a.n, place(q, b.near) - at)) / pixel;
    return exp(-turned - off * 0.5);
}

@compute @workgroup_size(8, 8)
fn prepare(@builtin(global_invocation_id) id: vec3u) {
    let p = vec2i(id.xy);
    if !inside(p) { return; }
    let i = index(p);
    let g = guide_at(i);
    let s = unpack_sum(sums[i]);
    let n = max(s.count, 1.0);
    var light = s.light / n / g.colour;
    let at = place(p, max(g.near, 1e-20));
    // One pixel's few samples can miss what the next one's found, so the
    // noise is that of the surface around it.
    var sum = 0.0;
    var mean = 0.0;
    var square = 0.0;
    var noise = 0.0;
    var own = 0.0;
    for (var y = -3; y <= 3; y++) {
        for (var x = -3; x <= 3; x++) {
            let q = p + vec2i(x, y);
            if !inside(q) { continue; }
            let j = index(q);
            let h = guide_at(j);
            let w = same(g, at, h, q);
            if w < 0.01 { continue; }
            let t = unpack_sum(sums[j]);
            let c = max(t.count, 1.0);
            let b = brightness(t.light) / c;
            let k = 1.0 / brightness(h.colour);
            sum += w;
            mean += w * b * k;
            square += w * b * b * k * k;
            let v = max(t.square - b * b, 0.0) / max(c - 1.0, 1.0) * k * k;
            noise += w * v;
            if x == 0 && y == 0 { own = v; }
        }
    }
    sum = max(sum, 1e-6);
    mean /= sum;
    let differ = max(square / sum - mean * mean, 0.0);
    // With many samples each pixel knows its own.
    var spread = mix(noise / sum, own, smoothstep(16.0, 256.0, n));
    // Too few to tell from: how much the pixels differ.
    if n < 4.0 { spread = max(spread, differ); }
    // A lone pixel far brighter than the rest is a speck: a rare bright
    // path, found too early.
    if n < 64.0 && sum > 8.0 {
        light *= min(1.0, (mean + 2.5 * sqrt(differ)) / max(brightness(light), 1e-6));
    }
    to[i] = vec4f(light, max(spread, 0.0));
}

@compute @workgroup_size(8, 8)
fn spread(@builtin(global_invocation_id) id: vec3u) {
    let p = vec2i(id.xy);
    if !inside(p) { return; }
    let i = index(p);
    let c = from_[i];
    let g = guide_at(i);
    let at = place(p, max(g.near, 1e-20));
    var ring = array<f32, 3>(0.375, 0.25, 0.0625);
    // The noise, evened out a little.
    var noise = 0.0;
    var share = 0.0;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let q = p + vec2i(x, y);
            if !inside(q) { continue; }
            let w = ring[abs(x)] * ring[abs(y)];
            noise += w * from_[index(q)].w;
            share += w;
        }
    }
    let loose = 1.0 / (u.loose * sqrt(noise / share) + 1e-5);
    var light = vec3f(0.0);
    var spread = 0.0;
    var sum = 0.0;
    for (var y = -2; y <= 2; y++) {
        for (var x = -2; x <= 2; x++) {
            let q = p + vec2i(x, y) * u.step;
            if !inside(q) { continue; }
            let j = index(q);
            let o = from_[j];
            var w = ring[abs(x)] * ring[abs(y)];
            if x != 0 || y != 0 {
                w *= same(g, at, guide_at(j), q) * exp(-brightness(abs(o.rgb - c.rgb)) * loose);
            }
            light += o.rgb * w;
            spread += o.w * w * w;
            sum += w;
        }
    }
    to[i] = vec4f(light / sum, spread / (sum * sum));
}

@compute @workgroup_size(8, 8)
fn finish(@builtin(global_invocation_id) id: vec3u) {
    let p = vec2i(id.xy);
    if !inside(p) { return; }
    let i = index(p);
    let c = from_[i].rgb * guide_at(i).colour;
    textureStore(picture, p, vec4f(develop(c, u.gain, u.look), 1.0));
}
