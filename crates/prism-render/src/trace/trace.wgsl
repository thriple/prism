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
    row0: u32, row1: u32, sample: u32, lamps: u32,
    tris: u32, ground: u32, fade: f32, lamp_power: f32,
    // The sky image: its size (0: none), how likely each unit of its light
    // is aimed at, and its turn (in whole turns).
    map_width: u32, map_height: u32, map_chance: f32, map_turn: f32,
    // The backdrop's brightness to the eye (0: the image shows instead),
    // the lights, whether glowing faces glow.
    seen_sky: f32, map_seen: u32, lights: u32, glows: u32,
    // How the light is shown; the lens (0: none) and how far off is sharp.
    gain: vec3f, look: u32,
    lens: f32, focus: f32, bounces: u32,
}

struct Node { lo: vec3f, first: u32, hi: vec3f, count: u32 }
struct Tri { v0: vec3f, front: u32, e1: vec3f, back: u32, e2: vec3f, solid: u32 }
struct Shade { n: array<vec4f, 3>, front_v: vec4f, back_u: vec4f, back_v: vec4f }
struct Mat {
    base: vec4f,
    roughness: f32, metalness: f32, texels: u32, width: u32,
    height: u32, bump_texels: u32, bump_width: u32, bump_height: u32,
    // The light it gives, times its image if `glow_image`; how bright.
    glow: vec3f, glow_image: u32,
    // How far white stands above black in the bump image.
    bump: f32, glass: f32, ior: f32, coat: f32,
    // `grain`: how wide the bumps of its grain are; `film`: how strong a
    // thin film is, and its shift, packed.
    coat_roughness: f32, brightness: f32, grain: f32, film: u32,
}
// One side of a glowing triangle (twice its number, and 1 for the back),
// and the share of all the light given up to and with it.
struct Lamp { side: u32, upto: f32 }
// A lamp: a ball (POINT, SPOT) or a panel (AREA) with half sides u and v.
// `power` is what a white face square to it, one unit away, shows.
struct Light {
    at: vec3f, radius: f32,
    aim: vec3f, inner: f32,
    u: vec3f, outer: f32,
    v: vec3f, area: f32,
    power: vec3f, kind: u32,
}

@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var<storage, read> nodes: array<Node>;
@group(0) @binding(2) var<storage, read> tris: array<Tri>;
@group(0) @binding(3) var<storage, read> shades: array<Shade>;
@group(0) @binding(4) var<storage, read> mats: array<Mat>;
@group(0) @binding(5) var<storage, read> texels: array<u32>;
@group(0) @binding(6) var<storage, read> lamps: array<Lamp>;
@group(1) @binding(0) var<storage, read_write> sums: array<vec4u>;
@group(1) @binding(1) var picture: texture_storage_2d<rgba8unorm, write>;
// What the denoiser goes by (see `guide`).
@group(1) @binding(2) var<storage, read_write> guides: array<vec4u>;
@group(2) @binding(0) var<storage, read> lights: array<Light>;
// The sky image, with the share of its row's light up to each pixel in the
// spare number; one more column has each row's share of it all.
@group(2) @binding(1) var sky_map: texture_2d<f32>;

const PI = 3.14159265;
const FAR = 1e30;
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

// The light that got by, after a `walk` for `shadow`.
var<private> got_by: vec3f;

// The nearest triangle before `most`; or, for `shadow`, how much light gets
// by, in `got_by`.
fn walk(o: vec3f, d: vec3f, most: f32, shadow: bool) -> Hit {
    var best = Hit(most, 0xffffffffu, 0.0, 0.0);
    got_by = vec3f(1.0);
    if u.tris == 0u { return best; }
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
                    got_by *= lets_by(h, d);
                    if all(got_by < vec3f(0.001)) {
                        got_by = vec3f(0.0);
                        return best;
                    }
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
    return best;
}

fn lit(o: vec3f, d: vec3f, most: f32) -> vec3f {
    walk(o, d, most, true);
    return got_by;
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

// Where a hit is on its side's image, in repeats.
fn place(h: Hit, front: bool) -> vec2f {
    let s = shades[h.tri];
    let w = vec3f(1.0 - h.u - h.v, h.u, h.v);
    if front {
        return vec2f(dot(w, vec3f(s.n[0].w, s.n[1].w, s.n[2].w)), dot(w, s.front_v.xyz));
    }
    return vec2f(dot(w, s.back_u.xyz), dot(w, s.back_v.xyz));
}

// The colour and opacity at a hit.
fn colour(m: Mat, h: Hit, front: bool) -> vec4f {
    if m.width == 0u { return m.base; }
    let q = place(h, front) * vec2f(f32(m.width), f32(m.height)) - 0.5;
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

// The bump image's height at a pixel, 0 to 1: its grey as stored.
fn high(m: Mat, x: i32, y: i32) -> f32 {
    let w = i32(m.bump_width);
    let h = i32(m.bump_height);
    let i = ((y % h + h) % h) * w + (x % w + w) % w;
    return brightness(unpack4x8unorm(texels[m.bump_texels + u32(i)]).rgb);
}

// The slope of the bump at a hit, along the face, as height over distance.
fn slope(m: Mat, h: Hit, front: bool) -> vec3f {
    let size = vec2f(f32(m.bump_width), f32(m.bump_height));
    let q = place(h, front) * size - 0.5;
    let f = floor(q);
    let x = i32(f.x);
    let y = i32(f.y);
    let k = q - f;
    // Heights of the four by four pixels around, without the corners.
    let a = high(m, x, y);
    let b = high(m, x + 1, y);
    let c = high(m, x, y + 1);
    let d = high(m, x + 1, y + 1);
    // Each pixel's own slope (between its neighbours), then between them.
    let across = mix(
        mix(b - high(m, x - 1, y), high(m, x + 2, y) - a, k.x),
        mix(d - high(m, x - 1, y + 1), high(m, x + 2, y + 1) - c, k.x),
        k.y,
    ) * 0.5 * size.x * m.bump;
    let down = mix(
        mix(c - high(m, x, y - 1), d - high(m, x + 1, y - 1), k.x),
        mix(high(m, x, y + 2) - a, high(m, x + 1, y + 2) - b, k.x),
        k.y,
    ) * 0.5 * size.y * m.bump;
    // From the image's ways to the triangle's edges, to space.
    let q0 = place(Hit(0.0, h.tri, 0.0, 0.0), front);
    let q1 = place(Hit(0.0, h.tri, 1.0, 0.0), front) - q0;
    let q2 = place(Hit(0.0, h.tri, 0.0, 1.0), front) - q0;
    let e1 = tris[h.tri].e1;
    let e2 = tris[h.tri].e2;
    let n = cross(e1, e2);
    let g = dot(vec2f(across, down), q1) * cross(e2, n)
        + dot(vec2f(across, down), q2) * cross(n, e1);
    return g / max(dot(n, n), 1e-30);
}

// A fixed number from -0.5 to 0.5 for a whole place.
fn speck(at: vec3i) -> f32 {
    var h = bitcast<u32>(at.x) * 0x9e3779b1u + bitcast<u32>(at.y) * 0x85ebca77u
        + bitcast<u32>(at.z) * 0xc2b2ae3du;
    h = (h ^ (h >> 15u)) * 0x2c1b3c6du;
    h = (h ^ (h >> 12u)) * 0x297a2d39u;
    return f32((h ^ (h >> 15u)) & 0xffffu) / 65535.0 - 0.5;
}

fn speckle(p: vec3f) -> f32 {
    let f = floor(p);
    let i = vec3i(f);
    let t = p - f;
    let k = t * t * (3.0 - 2.0 * t);
    var c: array<f32, 4>;
    for (var j = 0; j < 4; j++) {
        let at = i + vec3i(0, j & 1, j >> 1);
        c[j] = mix(speck(at), speck(at + vec3i(1, 0, 0)), k.x);
    }
    return mix(mix(c[0], c[1], k.y), mix(c[2], c[3], k.y), k.z);
}

// The normal n at p, leant by the surface's bump image and its grain.
fn lean(m: Mat, h: Hit, front: bool, p: vec3f, n: vec3f) -> vec3f {
    var out = n;
    if m.bump > 0.0 { out = normalize(out - slope(m, h, front)); }
    if m.grain > 0.0 {
        // Half a bump across; deeper on a rougher surface.
        let q = p / m.grain * 2.0;
        let to = vec3f(speckle(q), speckle(q + 31.7), speckle(q + 77.3));
        out = normalize(out + (0.25 + 1.1 * m.roughness) * to);
    }
    return out;
}

// How much light goes straight by a face to what it would shade. Glass
// casts a light shadow in its colour; the light it would gather is left
// out.
fn lets_by(h: Hit, d: vec3f) -> vec3f {
    let front = side(h, d);
    let tri = tris[h.tri];
    let m = mats[select(tri.back, tri.front, front)];
    if m.width == 0u && m.glass == 0.0 { return vec3f(1.0 - m.base.a); }
    let c = colour(m, h, front);
    let k = look(m, c, front, tri.solid == 1u);
    let cosine = abs(dot(normalize(cross(tri.e1, tri.e2)), d));
    let passed = (1.0 - m.metalness) * m.glass * k.tint * (1.0 - schlick(vec3f(k.f0), cosine));
    return 1.0 - c.a + c.a * passed;
}

// How a surface takes light. From the top: a clear coat, then a part that
// reflects (GGX; all of it in a metal), then glass and a matt part.
struct Look {
    base: vec3f, metal: f32,
    // The reflecting part's roughness squared, its reflection head on.
    alpha: f32, f0: f32,
    coat: f32, coat_alpha: f32,
    glass: f32, tint: vec3f,
    // The index on this side over the one beyond; a thin pane has the
    // same on both sides, and lets light straight through.
    eta: f32, thin: bool,
    matt: bool,
    // The film: how strong, and its shift.
    film: vec2f,
}

fn look(m: Mat, c: vec4f, front: bool, solid: bool) -> Look {
    let r = (m.ior - 1.0) / (m.ior + 1.0);
    return Look(
        c.rgb, m.metalness,
        max(m.roughness * m.roughness, 0.002), r * r,
        m.coat, max(m.coat_roughness * m.coat_roughness, 0.002),
        // A solid's colour is met going in and coming out: half each.
        m.glass, select(c.rgb, sqrt(c.rgb), solid),
        select(1.0 / m.ior, m.ior, solid && !front), !solid,
        false, unpack2x16unorm(m.film),
    );
}

fn paper(c: vec3f) -> Look {
    return Look(c, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, c, 1.0, true, true, vec2f(0.0));
}

fn schlick(f0: vec3f, c: f32) -> vec3f {
    return f0 + (1.0 - f0) * pow(clamp(1.0 - c, 0.0, 1.0), 5.0);
}

// How much of each colour a thin film reflects (as `film` in prism-doc's
// material.rs).
fn thin_film(c: f32, shift: f32) -> vec3f {
    let inside = sqrt(max(1.0 - (1.0 - c * c) / 1.96, 0.0));
    let way = 2.8 * (150.0 + 600.0 * shift) * inside;
    return 0.5 - 0.5 * cos(2.0 * PI * way / vec3f(610.0, 540.0, 450.0));
}

// How much is reflected at a cosine, by the film as strong as it is.
fn fresnel(k: Look, c: f32) -> vec3f {
    let f = bare_fresnel(k, c);
    if k.film.x == 0.0 { return f; }
    let rim = pow(clamp(1.0 - c, 0.0, 1.0), 5.0);
    let coloured = thin_film(c, k.film.y) * mix(0.35, 1.0, k.metal);
    return mix(f, max(mix(coloured, vec3f(1.0), rim), f * (1.0 - k.metal)), k.film.x);
}

// Without a film: Schlick's sum, or for glass the exact one, which knows
// when none gets out.
fn bare_fresnel(k: Look, c: f32) -> vec3f {
    let metal = schlick(k.base, c);
    if k.glass == 0.0 { return mix(schlick(vec3f(k.f0), c), metal, k.metal); }
    let s2 = k.eta * k.eta * (1.0 - c * c);
    var f = 1.0;
    if s2 < 1.0 {
        let ct = sqrt(1.0 - s2);
        let rs = (k.eta * c - ct) / (k.eta * c + ct);
        let rp = (k.eta * ct - c) / (k.eta * ct + c);
        f = 0.5 * (rs * rs + rp * rp);
        // A pane reflects at both its faces, back and forth.
        if k.thin { f = 2.0 * f / (1.0 + f); }
    }
    return mix(vec3f(f), metal, k.metal);
}

fn g1(c: f32, a: f32) -> f32 {
    return 2.0 * c / (c + sqrt(a * a + (1.0 - a * a) * c * c));
}

fn coat_share(k: Look, c: f32) -> f32 {
    return k.coat * (0.04 + 0.96 * pow(clamp(1.0 - c, 0.0, 1.0), 5.0));
}

// How often a tiny mirror that is part glass reflects, met at a cosine.
fn turns_back(k: Look, c: f32) -> f32 {
    if k.glass == 0.0 { return 1.0; }
    let f = brightness(fresnel(k, c));
    let tint = max(k.tint.r, max(k.tint.g, k.tint.b));
    return f / max(f + (1.0 - k.metal) * (1.0 - f) * k.glass * tint, 1e-6);
}

// How often to follow the coat, the tiny mirrors (back or through), and
// the matt part.
fn shares(k: Look, v: vec3f) -> vec3f {
    if k.matt { return vec3f(0.0, 0.0, 1.0); }
    let f = brightness(fresnel(k, v.z));
    let deep = (1.0 - k.metal) * (1.0 - f);
    let rest = 1.0 - k.metal;
    let s = vec3f(
        coat_share(k, v.z),
        f + deep * k.glass * max(k.tint.r, max(k.tint.g, k.tint.b)),
        deep * (1.0 - k.glass) * brightness(k.base),
    );
    // Never too seldom, or the few paths that go there make specks.
    let least = 0.1 * vec3f(k.coat, 1.0, rest * (1.0 - k.glass));
    let w = max(s, least);
    return w / dot(w, vec3f(1.0));
}

// A reflecting layer's light, without its colour, and how likely
// `tiny_mirror` is to send v to l.
fn gloss(alpha: f32, v: vec3f, l: vec3f, h: vec3f) -> vec2f {
    let a2 = alpha * alpha;
    let q = h.z * h.z * (a2 - 1.0) + 1.0;
    let p = g1(v.z, alpha) * a2 / (PI * q * q) / (4.0 * v.z);
    return vec2f(p * g1(l.z, alpha), p);
}

// What leaves toward v of the light from l on the same side (times the
// cosine), and how likely `choose` is to pick l. Both about the normal z.
fn reflect_light(k: Look, v: vec3f, l: vec3f) -> vec4f {
    if l.z <= 0.0 || v.z <= 0.0 { return vec4f(0.0); }
    if k.matt { return vec4f(k.base, 1.0) * l.z / PI; }
    let h = normalize(v + l);
    let hv = max(dot(h, v), 0.0);
    let f = fresnel(k, hv);
    let share = shares(k, v);
    let matt = k.base * (1.0 - k.metal) * (1.0 - k.glass) * (1.0 - f) * l.z / PI;
    let mirror = gloss(k.alpha, v, l, h);
    var out = matt + f * mirror.x;
    var p = share.z * l.z / PI + share.y * turns_back(k, hv) * mirror.y;
    if k.coat > 0.0 {
        let coat = gloss(k.coat_alpha, v, l, h);
        out = out * (1.0 - coat_share(k, v.z)) + coat_share(k, hv) * coat.x;
        p += share.x * coat.y;
    }
    return vec4f(out, p);
}

// The normal of one of the tiny mirrors seen from v (Heitz 2018).
fn tiny_mirror(a: f32, v: vec3f) -> vec3f {
    let r = rand2();
    let phi = 2.0 * PI * r.y;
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
    return normalize(vec3f(a * n.x, a * n.y, max(n.z, 0.0)));
}

// A direction to follow the light back along, what is left of it, and how
// likely it was (0 through glass, where no other way is weighed against it).
struct Way { l: vec3f, left: vec3f, p: f32 }

fn choose(k: Look, v: vec3f) -> Way {
    let share = shares(k, v);
    let pick = rand();
    var l: vec3f;
    if pick < share.x {
        l = reflect(-v, tiny_mirror(k.coat_alpha, v));
    } else if pick < share.x + share.y {
        let h = tiny_mirror(k.alpha, v);
        let hv = max(dot(h, v), 0.0);
        let back = turns_back(k, hv);
        l = reflect(-v, h);
        if rand() >= back {
            if !k.thin { l = refract(-v, h, k.eta); }
            // All that gets in goes through: what tiny facets would shade is
            // kept, or frosted glass would look sooty. (Past the angle where
            // glass turns to a mirror nothing gets in.)
            l.z = min(-abs(l.z), -1e-4);
            let through = (1.0 - fresnel(k, hv)) * (1.0 - k.metal) * k.glass
                * k.tint * (1.0 - coat_share(k, v.z));
            return Way(normalize(l), through / (share.y * (1.0 - back)), 0.0);
        }
    } else {
        let r = rand2();
        let s = sqrt(r.x);
        let phi = 2.0 * PI * r.y;
        l = vec3f(s * cos(phi), s * sin(phi), sqrt(max(1.0 - r.x, 0.0)));
    }
    let f = reflect_light(k, v, l);
    if f.w <= 0.0 { return Way(l, vec3f(0.0), 0.0); }
    return Way(l, f.rgb / f.w, f.w);
}

// ---- Glowing faces ----

struct Aim { at: vec3f, n: vec3f, light: vec3f, p: f32 }

// A place on one of the glowing faces, brighter and bigger ones oftener;
// `p` is how likely, for each unit of area.
fn aim_at_lamp() -> Aim {
    let r = rand();
    var lo = 0u;
    var hi = u.lamps - 1u;
    while lo < hi {
        let mid = (lo + hi) / 2u;
        if lamps[mid].upto <= r { lo = mid + 1u; } else { hi = mid; }
    }
    let tri = tris[lamps[lo].side / 2u];
    let front = lamps[lo].side % 2u == 0u;
    let m = mats[select(tri.back, tri.front, front)];
    let q = rand2();
    let s = sqrt(q.x);
    let h = Hit(0.0, lamps[lo].side / 2u, s * (1.0 - q.y), s * q.y);
    let c = colour(m, h, front);
    return Aim(
        tri.v0 + tri.e1 * h.u + tri.e2 * h.v,
        normalize(cross(tri.e1, tri.e2)) * select(-1.0, 1.0, front),
        glow(m, c) * c.a,
        m.brightness / u.lamp_power,
    );
}

fn glow(m: Mat, c: vec4f) -> vec3f {
    return m.glow * select(vec3f(1.0), c.rgb, m.glow_image == 1u);
}

// Two ways to find the same light: how far to trust the one with `a`.
fn trust(a: f32, b: f32) -> f32 {
    return a * a / max(a * a + b * b, 1e-30);
}

// ---- Lamps ----

const SPOT = 1u;
const AREA = 2u;

// How much of a lamp's power reaches a place, before distance: none behind
// a panel or outside a spot's cone.
fn faces(l: Light, p: vec3f) -> f32 {
    let c = dot(p - l.at, l.aim);
    if l.kind == AREA { return select(0.0, 1.0, c > 0.0); }
    if l.kind == SPOT {
        return smoothstep(l.outer, l.inner, c / max(length(p - l.at), 1e-20));
    }
    return 1.0;
}

// About how much light it gives there: how often to aim at it.
fn weight(l: Light, p: vec3f) -> f32 {
    let to = p - l.at;
    let near = select(l.radius * l.radius, l.area, l.kind == AREA);
    return brightness(l.power) * faces(l, p) / max(dot(to, to) + near, 1e-30);
}

fn weights(p: vec3f) -> f32 {
    var sum = 0.0;
    for (var i = 0u; i < u.lights; i++) { sum += weight(lights[i], p); }
    return sum;
}

// How much of all directions a ball fills, over a whole turn.
fn fills(l: Light, p: vec3f) -> f32 {
    let to = p - l.at;
    let s2 = l.radius * l.radius / dot(to, to);
    // From inside it, it cannot be aimed at.
    if s2 >= 1.0 { return 0.0; }
    return s2 / (1.0 + sqrt(1.0 - s2));
}

// Its light on a line that meets it, toward a place.
fn shine(l: Light, p: vec3f) -> vec3f {
    let size = select(PI * l.radius * l.radius, l.area, l.kind == AREA);
    return l.power * PI * faces(l, p) / size;
}

struct Beam { l: vec3f, far: f32, light: vec3f, p: f32 }

// A direction toward one of the lamps; `p` is how likely (0: none).
fn aim_at_light(o: vec3f) -> Beam {
    var out = Beam(vec3f(0.0), 0.0, vec3f(0.0), 0.0);
    let all_ = weights(o);
    if all_ <= 0.0 { return out; }
    var pick = rand() * all_;
    var i = 0u;
    for (; i < u.lights - 1u; i++) {
        pick -= weight(lights[i], o);
        if pick < 0.0 { break; }
    }
    let l = lights[i];
    let share = weight(l, o) / all_;
    let r = rand2();
    if l.kind == AREA {
        let to = l.at + l.u * (2.0 * r.x - 1.0) + l.v * (2.0 * r.y - 1.0) - o;
        out.far = length(to);
        out.l = to / max(out.far, 1e-20);
        let facing = -dot(out.l, l.aim);
        if facing <= 0.0 { return out; }
        out.p = share * out.far * out.far / (facing * l.area);
    } else {
        let f = fills(l, o);
        if f <= 0.0 { return out; }
        let to = l.at - o;
        let d = length(to);
        let c = 1.0 - r.x * f;
        let s2 = max(1.0 - c * c, 0.0);
        let a = 2.0 * PI * r.y;
        out.l = normalize(frame(to / d) * vec3f(sqrt(s2) * vec2f(cos(a), sin(a)), c));
        out.far = d * c - sqrt(max(l.radius * l.radius - d * d * s2, 0.0));
        out.p = share / (2.0 * PI * f);
    }
    out.light = shine(l, o);
    return out;
}

// The light of the lamps a line meets before `most`, for a face at `last`
// that sent it this way as likely as `chance`.
fn lights_met(o: vec3f, d: vec3f, most: f32, last: vec3f, chance: f32) -> vec3f {
    var sum = vec3f(0.0);
    let all_ = weights(last);
    for (var i = 0u; i < u.lights; i++) {
        let l = lights[i];
        let to = l.at - o;
        var p: f32;
        if l.kind == AREA {
            let facing = -dot(d, l.aim);
            if facing <= 0.0 { continue; }
            let t = -dot(to, l.aim) / facing;
            let q = d * t - to;
            if t <= 0.0 || t >= most || abs(dot(q, l.u)) > dot(l.u, l.u)
                || abs(dot(q, l.v)) > dot(l.v, l.v) { continue; }
            let away = o + d * t - last;
            p = dot(away, away) / (facing * l.area);
        } else {
            let c = dot(to, d);
            let off = to - d * c;
            let s = l.radius * l.radius - dot(off, off);
            if s < 0.0 { continue; }
            let t = c - sqrt(s);
            let f = fills(l, last);
            if t <= 0.0 || t >= most || f <= 0.0 { continue; }
            p = 1.0 / (2.0 * PI * f);
        }
        let there = p * weight(l, last) / max(all_, 1e-30);
        sum += shine(l, last) * select(1.0, trust(chance, there), chance > 0.0);
    }
    return sum;
}

// ---- Light from outside ----

fn map_pixel(x: i32, y: i32) -> vec3f {
    let w = i32(u.map_width);
    return textureLoad(sky_map, vec2i((x % w + w) % w, clamp(y, 0, i32(u.map_height) - 1)), 0).rgb;
}

// Where a direction is on the sky image: its middle looks along green.
fn on_map(d: vec3f) -> vec2f {
    let across = 0.5 + atan2(d.x, d.y) / (2.0 * PI) - u.map_turn;
    return vec2f(fract(across), acos(clamp(d.z, -1.0, 1.0)) / PI)
        * vec2f(f32(u.map_width), f32(u.map_height));
}

// Its light from a direction: pixel by pixel, as it is aimed at, or a
// bright pixel's light would leak to where nothing aims.
fn sky_image(d: vec3f) -> vec3f {
    let q = vec2i(on_map(d));
    return map_pixel(q.x, q.y);
}

// As the eye sees it: smooth between pixels.
fn sky_picture(d: vec3f) -> vec3f {
    let q = on_map(d) - 0.5;
    let f = floor(q);
    let x = i32(f.x);
    let y = i32(f.y);
    let k = q - f;
    return mix(
        mix(map_pixel(x, y), map_pixel(x + 1, y), k.x),
        mix(map_pixel(x, y + 1), map_pixel(x + 1, y + 1), k.x),
        k.y,
    );
}

// How likely `aim_at_sky` is to pick a direction. The ground hides the
// lower half from what stands on it.
fn sky_chance(d: vec3f, from_z: f32) -> f32 {
    if u.map_width == 0u || (u.ground == 1u && d.z < 0.0 && from_z > u.ground_z) { return 0.0; }
    let q = vec2i(on_map(d));
    return brightness(map_pixel(q.x, q.y)) * u.map_chance;
}

// The first of `count` pixels from `at` on, stepping along, whose share
// passes r.
fn find(r: f32, at: vec2i, step: vec2i, count: u32) -> i32 {
    var lo = 0;
    var hi = i32(count) - 1;
    while lo < hi {
        let mid = (lo + hi) / 2;
        if textureLoad(sky_map, at + step * mid, 0).a <= r { lo = mid + 1; } else { hi = mid; }
    }
    return lo;
}

// A direction toward the sky image, its bright parts oftener.
fn aim_at_sky() -> vec3f {
    let r = rand2();
    let y = find(r.x, vec2i(i32(u.map_width), 0), vec2i(0, 1), u.map_height);
    let x = find(r.y, vec2i(0, y), vec2i(1, 0), u.map_width);
    let q = (vec2f(f32(x), f32(y)) + rand2()) / vec2f(f32(u.map_width), f32(u.map_height));
    let across = (q.x + u.map_turn - 0.5) * 2.0 * PI;
    let down = q.y * PI;
    return vec3f(sin(down) * vec2f(sin(across), cos(across)), cos(down));
}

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

// A bounced sample, no brighter than CLAMP.
fn dim(c: vec3f) -> vec3f {
    return c * min(1.0, CLAMP / max(brightness(c), 1e-6));
}

// ---- A path ----

// Light that gets to a face if nothing is in between.
struct Ray {
    light: vec3f,
    far: f32,
    d: vec3f,
}

fn path(o0: vec3f, d0: vec3f) -> vec3f {
    var o = o0;
    var d = d0;
    var light = vec3f(0.0);
    var carry = vec3f(1.0);
    var bounce = 0;
    var passes = 0;
    var seen = true;
    // The last face that could have aimed at a lamp, and how likely it was
    // to send the path this way (0: none yet).
    var last = o0;
    var last_p = 0.0;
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
        // Lamps show in mirrors, not to the eye.
        if u.lights > 0u && !seen {
            light += dim(carry * lights_met(o, d, h.t, last, last_p));
        }
        if !on_ground && h.tri == 0xffffffffu {
            if u.map_width > 0u && (!seen || u.map_seen == 1u) {
                var got = carry * u.sky_light;
                if seen { got *= sky_picture(d); } else { got *= sky_image(d); }
                if last_p > 0.0 { got *= trust(last_p, sky_chance(d, last.z)); }
                if !seen { got = dim(got); }
                light += got;
            } else {
                // What the eye sees behind the model is the viewport's
                // backdrop as it is; as light it is scaled.
                light += carry * backdrop(d) * select(u.sky_light, u.seen_sky, seen);
            }
            break;
        }

        var p = o + d * h.t;
        var n: vec3f;
        var flat_n: vec3f;
        var start = p;
        var k: Look;
        var inside = false;
        var bumped = false;
        if on_ground {
            p.z = u.ground_z;
            start = p;
            n = vec3f(0.0, 0.0, 1.0);
            flat_n = n;
            k = paper(u.ground_bottom.rgb);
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
            // The light it gives.
            if m.brightness > 0.0 && u.glows == 1u {
                var got = carry * glow(m, c);
                if last_p > 0.0 {
                    let to = p - last;
                    let there = m.brightness / u.lamp_power * dot(to, to)
                        / max(-dot(normalize(to), flat_n), 1e-6);
                    got *= trust(last_p, there);
                }
                if !seen { got = dim(got); }
                light += got;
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
            if m.bump > 0.0 || m.grain > 0.0 {
                bumped = true;
                n = lean(m, h, front, p, n);
            }
            // Never a normal that faces away from the eye.
            let away = dot(n, d);
            if away > -0.001 { n = normalize(n - d * (away + 0.001)); }
            let solid = tri.solid == 1u;
            k = look(m, c, front, solid);
            inside = solid && !front;
        }
        let axes = frame(n);
        let v = -d * axes;
        let below = p - flat_n * nudge(p);
        start += flat_n * nudge(start);

        // What is aimed at, one kind after another. Whether its light gets
        // here is asked in one place below: shader compilers copy the walk
        // to every place it is called from, and Windows' own then takes
        // minutes.
        let kinds = select(select(3u, 4u, u.map_width > 0u), 0u, inside);
        for (var what = 0u; what < kinds; what++) {
            var ray = Ray(vec3f(0.0), 0.0, n);
            // The sun.
            if what == 0u && u.sun_light > 0.0 {
                let r = rand2();
                let a = 2.0 * PI * r.y;
                let sun = normalize(frame(u.sun)
                    * vec3f(sqrt(r.x) * u.spread * vec2f(cos(a), sin(a)), 1.0));
                let f = reflect_light(k, v, sun * axes);
                // A bump may lean toward a sun that is behind the face.
                if f.w > 0.0 && !(bumped && dot(sun, flat_n) <= 0.0) {
                    var got = carry * f.rgb * PI * u.sun_light * SUN_COLOUR;
                    if !seen { got = dim(got); }
                    // The ground hides the sun from what is under it.
                    if !(u.ground == 1u && start.z < u.ground_z && sun.z > 0.0) {
                        ray = Ray(got, FAR, sun);
                    }
                }
            }

            // A glowing face.
            if what == 1u && u.lamps > 0u {
                let a = aim_at_lamp();
                let to = a.at - start;
                let far = length(to);
                let l = to / max(far, 1e-20);
                let facing = -dot(l, a.n);
                let f = reflect_light(k, v, l * axes);
                if f.w > 0.0 && facing > 0.0 && !(bumped && dot(l, flat_n) <= 0.0)
                    && !(u.ground == 1u && start.z >= u.ground_z && a.at.z < u.ground_z) {
                    let there = a.p * far * far / facing;
                    var got = carry * f.rgb * a.light * trust(there, f.w) / there;
                    if !seen { got = dim(got); }
                    ray = Ray(got, far * 0.9999 - nudge(a.at), l);
                }
            }

            // A lamp.
            if what == 2u && u.lights > 0u {
                let a = aim_at_light(start);
                let f = reflect_light(k, v, a.l * axes);
                if a.p > 0.0 && f.w > 0.0 && !(bumped && dot(a.l, flat_n) <= 0.0)
                    && !(u.ground == 1u && start.z >= u.ground_z
                        && start.z + a.l.z * a.far < u.ground_z) {
                    var got = carry * f.rgb * a.light * trust(a.p, f.w) / a.p;
                    if !seen { got = dim(got); }
                    ray = Ray(got, a.far * 0.9999, a.l);
                }
            }

            // The sky image.
            if what == 3u && u.map_width > 0u && u.sky_light > 0.0 {
                let l = aim_at_sky();
                let p = sky_chance(l, start.z);
                let f = reflect_light(k, v, l * axes);
                if p > 0.0 && f.w > 0.0 && !(bumped && dot(l, flat_n) <= 0.0) {
                    var got = carry * f.rgb * sky_image(l) * u.sky_light * trust(p, f.w) / p;
                    if !seen { got = dim(got); }
                    ray = Ray(got, FAR, l);
                }
            }
            if ray.far > 0.0 {
                light += ray.light * lit(start, ray.d, ray.far);
            }
        }

        let way = choose(k, v);
        if all(way.left <= vec3f(0.0)) { break; }
        carry *= way.left;
        d = normalize(axes * way.l);
        // Through glass, or about inside it: not a bounce, and what it
        // meets counts as the last face's light.
        let through = way.l.z < 0.0;
        if through || inside {
            passes++;
            if passes > PASSES { break; }
        } else {
            bounce++;
            if bounce > i32(u.bounces) { break; }
            seen = false;
            last = start;
            last_p = way.p;
        }
        // A smooth normal can send it to the wrong side of the flat
        // triangle: turned back, so no light is lost at a ball's rim.
        let into = dot(d, flat_n);
        if through {
            if into >= 0.0 { d -= 2.0 * into * flat_n; }
            o = below;
        } else {
            if into <= 0.0 { d -= 2.0 * into * flat_n; }
            o = start;
        }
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

struct Line { o: vec3f, d: vec3f }

fn pixel_ray(px: u32, y: u32) -> Line {
    // A point in the pixel, weighted toward its middle (a tent).
    let r = rand2() * 2.0;
    let tent = select(1.0 - sqrt(2.0 - r), sqrt(r) - 1.0, r < vec2f(1.0));
    let s = vec2f(f32(px), f32(y)) + 0.5 + tent;
    let x = s.x - u.width * 0.5;
    let z = u.height * 0.5 - s.y;
    var o = u.eye;
    var d = u.forward;
    if u.parallel > 0.0 {
        o += (u.right * x + u.up * z) * u.parallel;
    } else {
        d = u.forward + (u.right * x + u.up * z) / u.foc;
        if u.lens > 0.0 {
            // Through a place on the lens, to where the middle's line meets
            // what is sharp.
            let r = rand2();
            let a = 2.0 * PI * r.y;
            let off = sqrt(r.x) * u.lens * (u.right * cos(a) + u.up * sin(a));
            o += off;
            d = d * u.focus - off;
        }
        d = normalize(d);
    }
    return Line(o, d);
}

@compute @workgroup_size(8, 8)
fn trace(@builtin(global_invocation_id) id: vec3u) {
    let w = u32(u.width);
    let y = id.y + u.row0;
    if id.x >= w || y >= u.row1 { return; }
    let i = y * w + id.x;
    state = hash(i ^ hash(u.sample));
    let r = pixel_ray(id.x, y);
    let c = path(r.o, r.d);
    var sum = unpack_sum(select(sums[i], vec4u(0u), u.sample == 0u));
    // A sample that is not a number is left out (NaN is not itself).
    if all(c == c) && all(c < vec3f(1e6)) {
        let b = brightness(c);
        sum.count += 1.0;
        sum.light += c;
        sum.square += (b * b - sum.square) / sum.count;
    }
    sums[i] = pack_sum(sum);
}

@compute @workgroup_size(8, 8)
fn resolve(@builtin(global_invocation_id) id: vec3u) {
    let w = u32(u.width);
    if id.x >= w || id.y >= u32(u.height) { return; }
    let s = unpack_sum(sums[id.y * w + id.x]);
    var c = vec4f(0.0);
    if s.count > 0.0 { c = vec4f(develop(s.light / s.count, u.gain, u.look), 1.0); }
    textureStore(picture, vec2i(id.xy), c);
}

// ---- What the denoiser goes by ----

// The colour, normal and distance of what a pixel shows. Clear glass and
// mirrors are looked through, so what is seen in them keeps its edges.
struct Guide { colour: vec3f, n: vec3f, near: f32 }

// Rougher than this (squared), a mirror shows itself, not what is in it.
const CLEAR = 0.02;

fn look_through(o0: vec3f, d0: vec3f) -> Guide {
    var o = o0;
    var d = d0;
    var g = Guide(vec3f(1.0), vec3f(0.0), 0.0);
    var far = 0.0;
    // Turns what a mirror shows back to where it seems to be.
    var turn = mat3x3f(1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0);
    for (var i = 0; i < 12; i++) {
        let h = walk(o, d, FAR, false);
        if u.ground == 1u && d.z < 0.0 && o.z > u.ground_z {
            let t = (u.ground_z - o.z) / d.z;
            if t < h.t - u.eps * 4.0 - t * 1e-5 {
                let p = o + d * t;
                let gone = smoothstep(0.15, 1.0, length(p.xy) / u.fade);
                g.colour *= mix(u.ground_bottom.rgb, backdrop(d), gone);
                g.n = turn * vec3f(0.0, 0.0, 1.0 - gone);
                g.near = 1.0 / (far + t);
                return g;
            }
        }
        if h.tri == 0xffffffffu {
            if u.map_width > 0u && u.map_seen == 1u {
                g.colour *= sky_picture(d) * u.sky_light;
            } else {
                g.colour *= backdrop(d);
            }
            return g;
        }
        let front = side(h, d);
        let tri = tris[h.tri];
        let m = mats[select(tri.back, tri.front, front)];
        let c = colour(m, h, front);
        let p = tri.v0 + tri.e1 * h.u + tri.e2 * h.v;
        let flat_n = normalize(cross(tri.e1, tri.e2)) * select(-1.0, 1.0, front);
        far += h.t;
        if rand() >= c.a {
            o = p - flat_n * nudge(p);
            continue;
        }
        let s = shades[h.tri];
        var n = normalize((s.n[0].xyz * (1.0 - h.u - h.v) + s.n[1].xyz * h.u + s.n[2].xyz * h.v)
            * select(-1.0, 1.0, front));
        n = lean(m, h, front, p, n);
        let k = look(m, c, front, tri.solid == 1u);
        if k.alpha < CLEAR && k.glass > 0.5 {
            var l = d;
            if !k.thin { l = refract(d, n, k.eta); }
            g.colour *= k.tint;
            if dot(l, flat_n) < 0.0 {
                d = normalize(l);
                o = p - flat_n * nudge(p);
            } else {
                // It cannot get out: the glass is a mirror here.
                d = reflect(d, flat_n);
                o = p + flat_n * nudge(p);
            }
            continue;
        }
        if k.alpha < CLEAR && k.metal > 0.5 {
            let l = reflect(d, n);
            if dot(l, flat_n) > 0.0 {
                g.colour *= k.base;
                turn = turn * mat3x3f(
                    vec3f(1.0, 0.0, 0.0) - 2.0 * n * n.x,
                    vec3f(0.0, 1.0, 0.0) - 2.0 * n * n.y,
                    vec3f(0.0, 0.0, 1.0) - 2.0 * n * n.z,
                );
                d = l;
                o = p + flat_n * nudge(p);
                continue;
            }
        }
        // What it reflects has no colour of its own: never quite black.
        g.colour *= k.base + 0.04;
        g.n = turn * n;
        g.near = 1.0 / far;
        return g;
    }
    return g;
}

fn unpack_guide(g: vec4u) -> Guide {
    let a = unpack2x16float(g.x);
    let b = unpack2x16float(g.y);
    let c = unpack2x16float(g.z);
    return Guide(vec3f(a, b.x), vec3f(b.y, c), bitcast<f32>(g.w));
}

// Adds what one more ray sees to the pixel's mean.
@compute @workgroup_size(8, 8)
fn guide(@builtin(global_invocation_id) id: vec3u) {
    let w = u32(u.width);
    if id.x >= w || id.y >= u32(u.height) { return; }
    let i = id.y * w + id.x;
    // The same place in the pixel as the light's sample.
    state = hash(i ^ hash(u.sample));
    let r = pixel_ray(id.x, id.y);
    var g = look_through(r.o, r.d);
    g.colour = min(g.colour, vec3f(1e4));
    if u.sample > 0u {
        let old = unpack_guide(guides[i]);
        let k = 1.0 / (f32(u.sample) + 1.0);
        g.colour = mix(old.colour, g.colour, k);
        g.n = mix(old.n, g.n, k);
        g.near = mix(old.near, g.near, k);
    }
    guides[i] = vec4u(
        pack2x16float(g.colour.rg),
        pack2x16float(vec2f(g.colour.b, g.n.x)),
        pack2x16float(g.n.yz),
        bitcast<u32>(g.near),
    );
}
