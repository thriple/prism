// The path tracer. One call of `trace` adds one sample to each pixel of a
// band of rows; `resolve` turns the sums into the picture.

struct Uniforms {
    eye: vec3f, foc: f32,
    right: vec3f, width: f32,
    up: vec3f, height: f32,
    forward: vec3f, parallel: f32,
    // Toward the sun; how far its disc spreads (tangent).
    sun: vec3f, spread: f32,
    // A white face square to the sun and the open sky gets this much.
    sun_light: f32, sky_light: f32, ground_z: f32, eps: f32,
    sky_top: vec4f,
    sky_horizon: vec4f,
    ground_horizon: vec4f,
    ground_bottom: vec4f,
    row0: u32, row1: u32, sample: u32, pad0: u32,
    tris: u32, ground: u32, fade: f32, pad1: u32,
}

struct Node { lo: vec3f, first: u32, hi: vec3f, count: u32 }
struct Tri { v0: vec3f, front: u32, e1: vec3f, back: u32, e2: vec3f, pad: u32 }
struct Shade { n: array<vec4f, 3>, front_v: vec4f, back_u: vec4f, back_v: vec4f }
struct Mat {
    base: vec4f,
    roughness: f32, metalness: f32, texels: u32, width: u32,
    height: u32, p0: u32, p1: u32, p2: u32,
}

@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var<storage, read> nodes: array<Node>;
@group(0) @binding(2) var<storage, read> tris: array<Tri>;
@group(0) @binding(3) var<storage, read> shades: array<Shade>;
@group(0) @binding(4) var<storage, read> mats: array<Mat>;
@group(0) @binding(5) var<storage, read> texels: array<u32>;
@group(1) @binding(0) var<storage, read_write> sums: array<vec4f>;
@group(1) @binding(1) var picture: texture_storage_2d<rgba8unorm, write>;

const PI = 3.14159265;
const FAR = 1e30;
const BOUNCES = 8;
// The sun is a little warm, to balance the blue sky: a white face in both
// looks white.
const SUN_COLOUR = vec3f(1.1, 1.0, 0.88);
// See-through faces a path may pass besides its bounces.
const PASSES = 24;
// The brightest a bounced sample may be: a rare bright path would leave a
// speck that takes thousands of samples to fade.
const CLAMP = 8.0;

// ---- Random numbers: a fixed run for each pixel and sample ----

var<private> state: u32;

fn hash(x: u32) -> u32 {
    let s = x * 747796405u + 2891336453u;
    let w = ((s >> ((s >> 28u) + 4u)) ^ s) * 277803737u;
    return (w >> 22u) ^ w;
}

fn rand() -> f32 {
    state = state * 747796405u + 2891336453u;
    let w = ((state >> ((state >> 28u) + 4u)) ^ state) * 277803737u;
    return f32(((w >> 22u) ^ w) >> 8u) / 16777216.0;
}

fn rand2() -> vec2f {
    let a = rand();
    return vec2f(a, rand());
}

// ---- What a ray meets ----

struct Hit { t: f32, tri: u32, u: f32, v: f32 }

fn box_near(n: Node, o: vec3f, inv: vec3f, most: f32) -> f32 {
    let a = (n.lo - o) * inv;
    let b = (n.hi - o) * inv;
    let lo = min(a, b);
    let hi = max(a, b);
    let near = max(max(lo.x, lo.y), max(lo.z, 0.0));
    let far = min(min(hi.x, hi.y), min(hi.z, most));
    return select(FAR, near, near <= far * 1.0000004);
}

fn meet(i: u32, o: vec3f, d: vec3f, most: f32) -> Hit {
    let e1 = tris[i].e1;
    let e2 = tris[i].e2;
    let p = cross(d, e2);
    let det = dot(e1, p);
    var h = Hit(FAR, i, 0.0, 0.0);
    if det == 0.0 { return h; }
    let k = 1.0 / det;
    let s = o - tris[i].v0;
    let a = dot(s, p) * k;
    let q = cross(s, e1);
    let b = dot(d, q) * k;
    let t = dot(e2, q) * k;
    if a >= 0.0 && b >= 0.0 && a + b <= 1.0 && t > 0.0 && t < most {
        h = Hit(t, i, a, b);
    }
    return h;
}

fn safe_inverse(d: vec3f) -> vec3f {
    let tiny = vec3f(1e-20);
    return 1.0 / select(d, tiny, abs(d) < tiny);
}

// The nearest triangle; or, for `shadow`, how much light gets by before
// `most` in `t` (1 for all of it).
fn walk(o: vec3f, d: vec3f, most: f32, shadow: bool) -> Hit {
    var best = Hit(most, 0xffffffffu, 0.0, 0.0);
    var through = 1.0;
    if u.tris == 0u {
        if shadow { best.t = 1.0; }
        return best;
    }
    let inv = safe_inverse(d);
    var stack: array<u32, 64>;
    var top = 0;
    var at = 0u;
    loop {
        let n = nodes[at];
        if n.count > 0u {
            for (var i = n.first; i < n.first + n.count; i++) {
                let h = meet(i, o, d, best.t);
                if h.t >= best.t { continue; }
                if shadow {
                    through *= 1.0 - opacity(h, d);
                    if through < 0.001 { return Hit(0.0, i, 0.0, 0.0); }
                } else {
                    best = h;
                }
            }
        } else {
            let a = box_near(nodes[n.first], o, inv, best.t);
            let b = box_near(nodes[n.first + 1u], o, inv, best.t);
            let first = select(n.first + 1u, n.first, a <= b);
            if min(a, b) < FAR {
                if max(a, b) < FAR {
                    stack[top] = 2u * n.first + 1u - first;
                    top++;
                }
                at = first;
                continue;
            }
        }
        if top == 0 { break; }
        top--;
        at = stack[top];
    }
    if shadow { best.t = through; }
    return best;
}

// ---- Materials ----

fn side(h: Hit, d: vec3f) -> bool {
    return dot(cross(tris[h.tri].e1, tris[h.tri].e2), d) < 0.0;
}

fn to_linear(c: vec3f) -> vec3f {
    return select(pow((c + 0.055) / 1.055, vec3f(2.4)), c / 12.92, c <= vec3f(0.04045));
}

fn texel(m: Mat, x: i32, y: i32) -> vec4f {
    let w = i32(m.width);
    let h = i32(m.height);
    let i = ((y % h + h) % h) * w + (x % w + w) % w;
    let c = unpack4x8unorm(texels[m.texels + u32(i)]);
    return vec4f(to_linear(c.rgb), c.a);
}

// The colour and opacity at a hit.
fn colour(m: Mat, h: Hit, front: bool) -> vec4f {
    if m.width == 0u { return m.base; }
    let s = shades[h.tri];
    let w = vec3f(1.0 - h.u - h.v, h.u, h.v);
    var q: vec2f;
    if front {
        q = vec2f(dot(w, vec3f(s.n[0].w, s.n[1].w, s.n[2].w)), dot(w, s.front_v.xyz));
    } else {
        q = vec2f(dot(w, s.back_u.xyz), dot(w, s.back_v.xyz));
    }
    q = q * vec2f(f32(m.width), f32(m.height)) - 0.5;
    let f = floor(q);
    let x = i32(f.x);
    let y = i32(f.y);
    let k = q - f;
    let c = mix(
        mix(texel(m, x, y), texel(m, x + 1, y), k.x),
        mix(texel(m, x, y + 1), texel(m, x + 1, y + 1), k.x),
        k.y,
    );
    return vec4f(c.rgb, c.a * m.base.a);
}

fn opacity(h: Hit, d: vec3f) -> f32 {
    let front = side(h, d);
    let m = mats[select(tris[h.tri].back, tris[h.tri].front, front)];
    if m.width == 0u { return m.base.a; }
    return colour(m, h, front).a;
}

// A metallic-roughness surface: a matt part under a clear reflecting one
// (GGX), or metal.
struct Look { base: vec3f, metal: f32, alpha: f32, matt: bool }

fn schlick(f0: vec3f, c: f32) -> vec3f {
    return f0 + (1.0 - f0) * pow(clamp(1.0 - c, 0.0, 1.0), 5.0);
}

fn mirror_colour(k: Look) -> vec3f {
    return select(mix(vec3f(0.04), k.base, k.metal), vec3f(0.0), k.matt);
}

fn g1(c: f32, a: f32) -> f32 {
    return 2.0 * c / (c + sqrt(a * a + (1.0 - a * a) * c * c));
}

fn brightness(c: vec3f) -> f32 { return dot(c, vec3f(0.2126, 0.7152, 0.0722)); }

// How often to follow the reflection rather than the matt part.
fn mirror_share(k: Look, v: vec3f) -> f32 {
    if k.matt { return 0.0; }
    let f = brightness(schlick(mirror_colour(k), v.z));
    let d = brightness(k.base) * (1.0 - k.metal) * (1.0 - f);
    return clamp(f / max(f + d, 1e-6), 0.1, 1.0 - 0.1 * (1.0 - k.metal));
}

// What leaves toward v of the light from l (times the cosine), and how
// likely `choose` is to pick l. Both about the normal z.
fn reflect_light(k: Look, v: vec3f, l: vec3f) -> vec4f {
    if l.z <= 0.0 || v.z <= 0.0 { return vec4f(0.0); }
    let h = normalize(v + l);
    let hv = max(dot(h, v), 0.0);
    let f = select(schlick(mirror_colour(k), hv), vec3f(0.0), k.matt);
    let matt = k.base * (1.0 - k.metal) * (1.0 - f) / PI;
    var mirror = vec3f(0.0);
    var p = 0.0;
    if !k.matt {
        let a2 = k.alpha * k.alpha;
        let q = h.z * h.z * (a2 - 1.0) + 1.0;
        let d = a2 / (PI * q * q);
        let gv = g1(v.z, k.alpha);
        mirror = f * d * gv * g1(l.z, k.alpha) / (4.0 * v.z * l.z);
        p = gv * d / (4.0 * v.z);
    }
    let share = mirror_share(k, v);
    return vec4f((matt + mirror) * l.z, mix(l.z / PI, p, share));
}

// A direction to follow the light back along.
fn choose(k: Look, v: vec3f) -> vec3f {
    let pick = rand();
    let r = rand2();
    let phi = 2.0 * PI * r.y;
    if pick >= mirror_share(k, v) {
        let s = sqrt(r.x);
        return vec3f(s * cos(phi), s * sin(phi), sqrt(max(1.0 - r.x, 0.0)));
    }
    // One of the tiny mirrors seen from v (Heitz 2018).
    let a = k.alpha;
    let vh = normalize(vec3f(a * v.x, a * v.y, v.z));
    let len = vh.x * vh.x + vh.y * vh.y;
    var t1 = vec3f(1.0, 0.0, 0.0);
    if len > 0.0 { t1 = vec3f(-vh.y, vh.x, 0.0) / sqrt(len); }
    let t2 = cross(vh, t1);
    let s = sqrt(r.x);
    let p1 = s * cos(phi);
    let half = 0.5 * (1.0 + vh.z);
    let p2 = (1.0 - half) * sqrt(max(1.0 - p1 * p1, 0.0)) + half * s * sin(phi);
    let n = p1 * t1 + p2 * t2 + sqrt(max(1.0 - p1 * p1 - p2 * p2, 0.0)) * vh;
    let h = normalize(vec3f(a * n.x, a * n.y, max(n.z, 0.0)));
    return reflect(-v, h);
}

// ---- Light from outside ----

// The view style's sky, and its ground below the horizon.
fn backdrop(d: vec3f) -> vec3f {
    if d.z >= 0.0 { return mix(u.sky_horizon.rgb, u.sky_top.rgb, sqrt(d.z)); }
    if u.ground == 0u { return u.sky_horizon.rgb; }
    return mix(u.ground_horizon.rgb, u.ground_bottom.rgb, sqrt(-d.z));
}

fn frame(n: vec3f) -> mat3x3f {
    let s = select(-1.0, 1.0, n.z >= 0.0);
    let a = -1.0 / (s + n.z);
    let b = n.x * n.y * a;
    return mat3x3f(
        vec3f(1.0 + s * n.x * n.x * a, s * b, -s * n.x),
        vec3f(b, s + n.y * n.y * a, -n.y),
        n,
    );
}

// ---- A path ----

fn path(o0: vec3f, d0: vec3f) -> vec3f {
    var o = o0;
    var d = d0;
    var light = vec3f(0.0);
    var carry = vec3f(1.0);
    var bounce = 0;
    var passes = 0;
    var seen = true;
    loop {
        var h = walk(o, d, FAR, false);
        // The ground, seen from above only. A face lying on it wins.
        var on_ground = false;
        if u.ground == 1u && d.z < 0.0 && o.z > u.ground_z {
            let t = (u.ground_z - o.z) / d.z;
            if t < h.t - u.eps * 4.0 - t * 1e-5 {
                on_ground = true;
                h.t = t;
                // Far away it melts into the backdrop.
                let p = o + d * t;
                let far = smoothstep(0.15, 1.0, length(p.xy) / u.fade);
                if rand() < far { h.tri = 0xffffffffu; on_ground = false; }
            }
        }
        if !on_ground && h.tri == 0xffffffffu {
            let sky = backdrop(d);
            // What the eye sees behind the model is the viewport's
            // backdrop as it is; as light it is scaled.
            light += carry * sky * select(u.sky_light, 1.0, seen);
            break;
        }

        var p = o + d * h.t;
        var n: vec3f;
        var flat_n: vec3f;
        var start = p;
        var k: Look;
        if on_ground {
            p.z = u.ground_z;
            start = p;
            n = vec3f(0.0, 0.0, 1.0);
            flat_n = n;
            k = Look(u.ground_bottom.rgb, 0.0, 1.0, true);
        } else {
            let front = side(h, d);
            let tri = tris[h.tri];
            let m = mats[select(tri.back, tri.front, front)];
            let c = colour(m, h, front);
            flat_n = normalize(cross(tri.e1, tri.e2)) * select(-1.0, 1.0, front);
            if rand() >= c.a {
                // Straight through a see-through face.
                passes++;
                if passes > PASSES { break; }
                o = p - flat_n * nudge(p);
                continue;
            }
            let s = shades[h.tri];
            let w = vec3f(1.0 - h.u - h.v, h.u, h.v);
            let turn = select(-1.0, 1.0, front);
            let n0 = s.n[0].xyz * turn;
            let n1 = s.n[1].xyz * turn;
            let n2 = s.n[2].xyz * turn;
            n = normalize(n0 * w.x + n1 * w.y + n2 * w.z);
            // On the triangle exactly, then lifted to the smooth surface it
            // stands for, so its own corners cast no shadow on it (Hanika).
            p = tri.v0 + tri.e1 * h.u + tri.e2 * h.v;
            let q0 = p - tri.v0;
            let q1 = p - (tri.v0 + tri.e1);
            let q2 = p - (tri.v0 + tri.e2);
            start = p - (min(dot(q0, n0), 0.0) * n0 * w.x
                + min(dot(q1, n1), 0.0) * n1 * w.y
                + min(dot(q2, n2), 0.0) * n2 * w.z);
            // Never a normal that faces away from the eye.
            let away = dot(n, d);
            if away > -0.001 { n = normalize(n - d * (away + 0.001)); }
            k = Look(c.rgb, m.metalness, max(m.roughness * m.roughness, 0.002), false);
        }
        let axes = frame(n);
        let v = -d * axes;
        start += flat_n * nudge(start);

        // The sun.
        if u.sun_light > 0.0 {
            let r = rand2();
            let a = 2.0 * PI * r.y;
            let sun = normalize(frame(u.sun)
                * vec3f(sqrt(r.x) * u.spread * vec2f(cos(a), sin(a)), 1.0));
            let f = reflect_light(k, v, sun * axes);
            if f.w > 0.0 {
                var got = carry * f.rgb * PI * u.sun_light * SUN_COLOUR;
                if !seen { got *= min(1.0, CLAMP / max(brightness(got), 1e-6)); }
                // The ground hides the sun from what is under it.
                if !(u.ground == 1u && start.z < u.ground_z && sun.z > 0.0) {
                    light += got * walk(start, sun, FAR, true).t;
                }
            }
        }

        bounce++;
        if bounce > BOUNCES { break; }
        let l = choose(k, v);
        let f = reflect_light(k, v, l);
        if f.w <= 0.0 { break; }
        carry *= f.rgb / f.w;
        d = normalize(axes * l);
        // A smooth normal can send it into the flat triangle: turned back
        // out, so no light is lost at a ball's rim.
        let into = dot(d, flat_n);
        if into <= 0.0 { d -= 2.0 * into * flat_n; }
        o = start;
        seen = false;
        // Dim paths end early, the rest make up for them.
        if bounce > 2 {
            let keep = clamp(max(carry.r, max(carry.g, carry.b)), 0.05, 1.0);
            if rand() >= keep { break; }
            carry /= keep;
        }
    }
    return light;
}

// Far enough off a face not to meet it again.
fn nudge(p: vec3f) -> f32 {
    let a = abs(p);
    return u.eps + 1e-6 * max(a.x, max(a.y, a.z));
}

@compute @workgroup_size(8, 8)
fn trace(@builtin(global_invocation_id) id: vec3u) {
    let w = u32(u.width);
    let y = id.y + u.row0;
    if id.x >= w || y >= u.row1 { return; }
    let i = y * w + id.x;
    state = hash(i ^ hash(u.sample));
    // A point in the pixel, weighted toward its middle (a tent).
    let r = rand2() * 2.0;
    let tent = select(1.0 - sqrt(2.0 - r), sqrt(r) - 1.0, r < vec2f(1.0));
    let s = vec2f(f32(id.x), f32(y)) + 0.5 + tent;
    let x = s.x - u.width * 0.5;
    let z = u.height * 0.5 - s.y;
    var o = u.eye;
    var d = u.forward;
    if u.parallel > 0.0 {
        o += (u.right * x + u.up * z) * u.parallel;
    } else {
        d = normalize(u.forward + (u.right * x + u.up * z) / u.foc);
    }
    let c = path(o, d);
    let old = select(sums[i], vec4f(0.0), u.sample == 0u);
    // A sample that is not a number is left out (NaN is not itself).
    if all(c == c) && all(c < vec3f(1e6)) {
        sums[i] = old + vec4f(c, 1.0);
    } else {
        sums[i] = old;
    }
}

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

@compute @workgroup_size(8, 8)
fn resolve(@builtin(global_invocation_id) id: vec3u) {
    let w = u32(u.width);
    if id.x >= w || id.y >= u32(u.height) { return; }
    let s = sums[id.y * w + id.x];
    var c = vec4f(0.0);
    if s.w > 0.0 { c = vec4f(to_screen(neutral(s.rgb / s.w)), 1.0); }
    textureStore(picture, vec2i(id.xy), c);
}
