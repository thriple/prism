// Prism's viewport shaders.
//
// Positions arrive as two f32 parts (high and low) of the f64 coordinate.
// Subtracting the eye's two parts first keeps everything relative to the
// eye, so a model far from the origin does not jitter (PLAN 4).
//
// Depth is reversed: 1 at the near plane, 0 at the far plane, and the
// buffer is 32-bit float.
//
// Colours are sRGB values, blended as the feel test's canvas blends them.

struct Globals {
    view_proj: mat4x4<f32>,
    eye_hi: vec4<f32>,
    // xyz: the eye's low part; w: the near distance.
    eye_lo: vec4<f32>,
    // width px, height px, pixels per point, horizon y px
    viewport: vec4<f32>,
    // light direction xyz, ambient
    light: vec4<f32>,
    // diffuse, profile width (points), grid fade distance, grid push
    params: vec4<f32>,
    front: vec4<f32>,
    back: vec4<f32>,
    sky_top: vec4<f32>,
    sky_horizon: vec4<f32>,
    ground_horizon: vec4<f32>,
    ground_bottom: vec4<f32>,
    // direction the light travels xyz, shadow alpha
    shadow: vec4<f32>,
    // tile px (points), dot px (points), zebra bands across the room,
    // zebra direction (radians, 0 for level bands)
    stipple: vec4<f32>,
    // From the eye-relative model to the sun's shadow map.
    light_vp: mat4x4<f32>,
    // on (1 or 0), depth bias, one texel, zebra stripes on (1 or 0)
    shadow_map: vec4<f32>,
    // the view direction xyz; w: 1 for a parallel projection
    look: vec4<f32>,
    // ground opacity, ground shown from below (1 or 0), fog start and
    // end along the view (equal when there is no fog)
    veil: vec4<f32>,
};

// The direction from a point (relative to the eye) toward the viewer.
fn toward_viewer(rel_pos: vec3<f32>) -> vec3<f32> {
    if (g.look.w > 0.5) {
        return -g.look.xyz;
    }
    return -rel_pos;
}

// Per draw: a colour and how to use it.
struct Draw {
    color: vec4<f32>,
    // mode (0 plain, 1 stipple; for lines: 0 normal, 1 hidden dashed, 2 hidden faint),
    // alpha factor, dash px, gap px
    mode: vec4<f32>,
};

@group(0) @binding(0) var<uniform> g: Globals;
@group(1) @binding(0) var<uniform> d: Draw;
// Lines only: which face is nearest at each pixel, and its depth.
@group(2) @binding(0) var ids: texture_2d<u32>;
// Lines only: that face's plane, as bits: normal xyz and offset, relative
// to the eye.
@group(2) @binding(1) var planes: texture_2d<u32>;
// Faces only: the sun's shadow map.
// The faces' textures, front and back (in the faces passes, where group
// 2 holds these instead of the lines' face ids).
@group(2) @binding(2) var tex_front: texture_2d<f32>;
@group(2) @binding(3) var tex_back: texture_2d<f32>;
@group(2) @binding(4) var tex_samp: sampler;
@group(3) @binding(0) var shadow_tex: texture_depth_2d;
@group(3) @binding(1) var shadow_samp: sampler_comparison;


fn rel(hi: vec3<f32>, lo: vec3<f32>) -> vec3<f32> {
    return (hi - g.eye_hi.xyz) + (lo - g.eye_lo.xyz);
}

// ---------- background: sky and ground gradients ----------

struct BgOut {
    @builtin(position) pos: vec4<f32>,
};

@vertex
fn bg_vs(@builtin(vertex_index) i: u32) -> BgOut {
    let uv = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    var o: BgOut;
    o.pos = vec4<f32>(uv * 2.0 - 1.0, 0.0, 1.0);
    return o;
}

fn ground_color(y: f32) -> vec4<f32> {
    let h = g.viewport.y;
    let hy = g.viewport.w;
    let y0 = max(0.0, hy);
    let t = clamp((y - y0) / max(1.0, h - y0), 0.0, 1.0);
    return mix(g.ground_horizon, g.ground_bottom, t);
}

fn sky_color(y: f32) -> vec4<f32> {
    let hy = g.viewport.w;
    let t = clamp(y / max(1.0, min(g.viewport.y, hy)), 0.0, 1.0);
    return mix(g.sky_top, g.sky_horizon, t);
}

fn background(y: f32) -> vec4<f32> {
    if (y < g.viewport.w) {
        return sky_color(y);
    }
    return ground_color(y);
}

// The ground and fog over a colour at r (relative to the eye), drawn at
// pixel row y (View & Materials Polish part 4). A point on the far side
// of the ground from the eye shows through it by the ground's opacity;
// from below, only when the ground is shown from below. Fog fades toward
// the background with distance along the view.
fn veiled(c: vec3<f32>, r: vec3<f32>, y: f32) -> vec3<f32> {
    var o = c;
    let eye_z = g.eye_hi.z + g.eye_lo.z;
    let z = r.z + eye_z;
    if (g.veil.x > 0.0 && z * eye_z < 0.0 && abs(z) > 1e-5 * abs(eye_z)
        && (eye_z > 0.0 || g.veil.y > 0.5)) {
        o = mix(o, ground_color(y).rgb, g.veil.x);
    }
    if (g.veil.w > g.veil.z) {
        let f = smoothstep(g.veil.z, g.veil.w, dot(r, g.look.xyz));
        o = mix(o, background(y).rgb, f);
    }
    return o;
}

@fragment
fn bg_fs(in: BgOut) -> @location(0) vec4<f32> {
    return background(in.pos.y);
}

// ---------- faces ----------

struct FaceIn {
    @location(0) hi: vec3<f32>,
    @location(1) lo: vec3<f32>,
    @location(2) normal: vec3<f32>,
    @location(3) face: u32,
    @location(4) faded: u32,
    @location(5) front: vec4<f32>,
    @location(6) back: vec4<f32>,
    @location(7) uv_front: vec2<f32>,
    @location(8) uv_back: vec2<f32>,
    @location(9) paint: u32,
};

struct FaceOut {
    // Invariant: the face-id pass must get exactly the same depths.
    @builtin(position) @invariant pos: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) @interpolate(flat) face: u32,
    @location(2) @interpolate(flat) faded: u32,
    // The point relative to the eye (for the face's plane in the id pass).
    @location(3) r: vec3<f32>,
    // Material colours, front and back (alpha 0: the style's colour).
    @location(4) @interpolate(flat) front: vec4<f32>,
    @location(5) @interpolate(flat) back: vec4<f32>,
    @location(6) uv_front: vec2<f32>,
    @location(7) uv_back: vec2<f32>,
    // Bits: 1 front painted, 2 back painted, 4 front textured, 8 back.
    @location(8) @interpolate(flat) paint: u32,
};

@vertex
fn face_vs(v: FaceIn) -> FaceOut {
    var o: FaceOut;
    o.r = rel(v.hi, v.lo);
    o.pos = g.view_proj * vec4<f32>(o.r, 1.0);
    o.normal = v.normal;
    o.face = v.face;
    o.faded = v.faded;
    o.front = v.front;
    o.back = v.back;
    o.uv_front = v.uv_front;
    o.uv_back = v.uv_back;
    o.paint = v.paint;
    return o;
}

// The faces seen from the sun, for its shadow map.
@vertex
fn sun_vs(v: FaceIn) -> @builtin(position) vec4<f32> {
    return g.light_vp * vec4<f32>(rel(v.hi, v.lo), 1.0);
}

// How much sun reaches the point `r` (relative to the eye): 1 in the open,
// 0 in shadow, between at a shadow's soft edge.
fn sun_lit(r: vec3<f32>) -> f32 {
    if (g.shadow_map.x < 0.5) {
        return 1.0;
    }
    let lp = g.light_vp * vec4<f32>(r, 1.0);
    let uv = vec2<f32>(lp.x * 0.5 + 0.5, 0.5 - lp.y * 0.5);
    if (any(uv < vec2<f32>(0.0)) || any(uv > vec2<f32>(1.0)) || lp.z > 1.0) {
        return 1.0;
    }
    let z = lp.z - g.shadow_map.y;
    var sum = 0.0;
    for (var i = -1; i <= 1; i++) {
        for (var j = -1; j <= 1; j++) {
            let o = vec2<f32>(f32(i), f32(j)) * g.shadow_map.z;
            sum += textureSampleCompareLevel(shadow_tex, shadow_samp, uv + o, z);
        }
    }
    return sum / 9.0;
}

@fragment
fn face_fs(in: FaceOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    return face_color(in, front);
}

// Accurate X-ray (View & Materials Polish part 3): weighted blended
// transparency. Each face adds its colour, weighted by nearness, to one
// target and multiplies how much of the background shows through into
// the other; a last pass divides out. The order faces come in does not
// matter.
struct OitOut {
    @location(0) accum: vec4<f32>,
    @location(1) reveal: vec4<f32>,
};

@fragment
fn face_oit_fs(in: FaceOut, @builtin(front_facing) front: bool) -> OitOut {
    let c = face_color(in, front);
    // Reversed depth: 1 at the near plane, toward 0 far away (near and
    // far fit the scene, so this needs no scale of the model's own).
    let z = in.pos.z;
    let w = c.a * clamp(3e3 * z * z * z, 1e-2, 3e3);
    var o: OitOut;
    o.accum = vec4<f32>(c.rgb * c.a, c.a) * w;
    o.reveal = vec4<f32>(c.a);
    return o;
}

fn face_color(in: FaceOut, front: bool) -> vec4<f32> {
    // Sampled before any branch (sampling needs uniform control flow).
    let tf = textureSample(tex_front, tex_samp, in.uv_front);
    let tb = textureSample(tex_back, tex_samp, in.uv_back);
    var n = normalize(in.normal);
    var base = g.front;
    if ((in.paint & 4u) != 0u) {
        base = vec4<f32>(tf.rgb, g.front.a * tf.a * in.front.a);
    } else if ((in.paint & 1u) != 0u) {
        base = vec4<f32>(in.front.rgb, g.front.a * in.front.a);
    }
    if (!front) {
        n = -n;
        base = g.back;
        if ((in.paint & 8u) != 0u) {
            base = vec4<f32>(tb.rgb, g.back.a * tb.a * in.back.a);
        } else if ((in.paint & 2u) != 0u) {
            base = vec4<f32>(in.back.rgb, g.back.a * in.back.a);
        }
    }
    let sh = g.light.w + g.params.x * max(0.0, dot(n, g.light.xyz)) * sun_lit(in.r);
    var c = base.rgb * sh;
    // Zebra stripes: bands of a striped room mirrored in the face. They
    // run smoothly over a smooth surface and break at a crease.
    if (g.shadow_map.w > 0.5) {
        let mirrored = reflect(-normalize(toward_viewer(in.r)), n);
        let across = vec3<f32>(sin(g.stipple.w), 0.0, cos(g.stipple.w));
        let band = dot(mirrored, across) * g.stipple.z;
        let edge = fwidth(band);
        let k = abs(fract(band) - 0.5) * 2.0;
        let stripe = smoothstep(0.5 - edge, 0.5 + edge, k);
        c = mix(vec3<f32>(0.1, 0.1, 0.12), vec3<f32>(0.96, 0.96, 0.94), stripe) * (0.7 + 0.3 * sh);
    }
    // Outside the open group: washed out toward white, so the group stands
    // out (PLAN 1.2).
    if (in.faded != 0u) {
        c = mix(c, vec3<f32>(1.0, 1.0, 1.0), 0.6);
    }
    c = veiled(c, in.r, in.pos.y);
    // Alpha is 1 except in X-ray, whose pipeline blends.
    return vec4<f32>(c, base.a);
}

// A second pass over the faces, with the depth test "equal", writes which
// face won each pixel, its depth and its plane. The lines test themselves
// against it.
struct IdOut {
    @location(0) id: vec2<u32>,
    @location(1) plane: vec4<u32>,
};

@fragment
fn id_fs(in: FaceOut) -> IdOut {
    var o: IdOut;
    o.id = vec2<u32>(in.face, bitcast<u32>(in.pos.z));
    let n = normalize(in.normal);
    o.plane = vec4<u32>(bitcast<vec3<u32>>(n), bitcast<u32>(dot(n, in.r)));
    return o;
}

// A tint over faces already drawn (hover, selection): plain or stipple.
@fragment
fn tint_fs(in: FaceOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    // The Paint Bucket's preview: the colour lit as the face would be.
    if (d.mode.x > 1.5) {
        var n = normalize(in.normal);
        if (!front) {
            n = -n;
        }
        let sh = g.light.w + g.params.x * max(0.0, dot(n, g.light.xyz)) * sun_lit(in.r);
        return vec4<f32>(d.color.rgb * sh, 1.0);
    }
    if (d.mode.x > 0.5) {
        let p = in.pos.xy / g.viewport.z;
        let tile = g.stipple.x;
        let dot_size = g.stipple.y;
        let m = p - floor(p / tile) * tile;
        let a = all(m >= vec2<f32>(1.0)) && all(m < vec2<f32>(1.0 + dot_size));
        let b = all(m >= vec2<f32>(4.0)) && all(m < vec2<f32>(4.0 + dot_size));
        if (!(a || b)) {
            discard;
        }
    }
    return d.color;
}

// ---------- ground shadow ----------

@vertex
fn shadow_vs(v: FaceIn) -> FaceOut {
    var r = rel(v.hi, v.lo);
    let z = r.z + g.eye_hi.z + g.eye_lo.z;
    if (z > 0.0) {
        r = r + g.shadow.xyz * (-z / g.shadow.z);
    }
    var o: FaceOut;
    o.pos = g.view_proj * vec4<f32>(r, 1.0);
    o.normal = v.normal;
    o.r = r;
    return o;
}

@fragment
fn shadow_fs(in: FaceOut) -> @location(0) vec4<f32> {
    // Drawn with a "min" blend, so overlapping shadows darken only once.
    let c = ground_color(in.pos.y);
    return vec4<f32>(c.rgb * (1.0 - g.shadow.w), 1.0);
}

// ---------- lines (instanced screen-space quads) ----------

struct LineIn {
    @location(0) a_hi: vec3<f32>,
    @location(1) a_lo: vec3<f32>,
    @location(2) b_hi: vec3<f32>,
    @location(3) b_lo: vec3<f32>,
    @location(4) n1: vec3<f32>,
    @location(5) n2: vec3<f32>,
    @location(6) color: vec4<f32>,
    // width (points), dash (points), gap (points)
    @location(7) shape: vec3<f32>,
    @location(8) flags: u32,
    // The faces this edge belongs to (numbered from 1; 0 for none).
    @location(9) faces: vec2<u32>,
};

// Flags.
const HAS_N1: u32 = 1u;
const HAS_N2: u32 = 2u;
const MODEL_EDGE: u32 = 4u;
const FADE: u32 = 8u;
const PUSH_BACK: u32 = 16u;
// A vertex dot: shown unless a face is in front of the vertex itself.
const POINT: u32 = 64u;
// Tool feedback, drawn over everything.
const NO_TEST: u32 = 128u;
// A glyph: shape number in the dash slot, radius in the gap slot.
const MARK: u32 = 256u;
// One of the line's faces is curved: a curved face wraps round, so it can
// hide its own edges (a cylinder's back rim behind its front wall).
const CURVED_OWN: u32 = 512u;
// How far behind its own curved face a line may be and still show: the
// face is drawn as flat facets, whose chords stray from the true surface
// (and from the exact edge on it) by about this fraction of the distance.
const CURVE_SLACK: f32 = 3e-3;
// A line may be this fraction of its depth behind a face and still show.
const DEPTH_SLACK: f32 = 5e-7;
// A line lies in a face's plane when both its ends are within this
// fraction of their distance from the eye (2 mm at 1 km; f32 rounding is
// about 100 times smaller).
const PLANE_SLACK: f32 = 2e-6;

struct LineOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) color: vec4<f32>,
    // along px, across px, length px, half width px
    @location(1) geo: vec4<f32>,
    // dash px, gap px
    @location(2) dash: vec2<f32>,
    @location(3) @interpolate(flat) faces: vec2<u32>,
    @location(4) @interpolate(flat) flags: u32,
    // Depth at each end.
    @location(5) @interpolate(flat) ends: vec2<f32>,
    // The line's direction on screen.
    @location(6) @interpolate(flat) dir: vec2<f32>,
    // Its ends relative to the eye.
    @location(7) @interpolate(flat) ra: vec3<f32>,
    @location(8) @interpolate(flat) rb: vec3<f32>,
    // Half the plain width in px: a profile's hidden pieces are drawn
    // plain (View & Materials Polish part 2).
    @location(9) @interpolate(flat) plain: f32,
};

fn to_px(c: vec4<f32>) -> vec2<f32> {
    let ndc = c.xy / c.w;
    return vec2<f32>((ndc.x * 0.5 + 0.5) * g.viewport.x, (0.5 - ndc.y * 0.5) * g.viewport.y);
}

@vertex
fn line_vs(@builtin(vertex_index) vi: u32, l: LineIn) -> LineOut {
    var o: LineOut;
    let ra = rel(l.a_hi, l.a_lo);
    let rb = rel(l.b_hi, l.b_lo);
    o.ra = ra;
    o.rb = rb;
    var ca = g.view_proj * vec4<f32>(ra, 1.0);
    var cb = g.view_proj * vec4<f32>(rb, 1.0);
    // Clip at the near plane (clip w is the distance along the view).
    let wmin = g.eye_lo.w;
    if (ca.w < wmin && cb.w < wmin) {
        o.pos = vec4<f32>(2.0, 2.0, 0.5, 1.0);
        return o;
    }
    if (ca.w < wmin) {
        ca = mix(ca, cb, (wmin - ca.w) / (cb.w - ca.w));
    }
    if (cb.w < wmin) {
        cb = mix(cb, ca, (wmin - cb.w) / (ca.w - cb.w));
    }
    var sa = to_px(ca);
    var sb = to_px(cb);
    var za = ca.z / ca.w;
    var zb = cb.z / cb.w;
    // Then to a band around the picture, so nothing gets huge. Depth is
    // affine along the line on screen, so it is cut the same way.
    let band = max(g.viewport.x, g.viewport.y);
    let lo = vec2<f32>(-band);
    let hi = vec2<f32>(g.viewport.x, g.viewport.y) + band;
    var t0 = 0.0;
    var t1 = 1.0;
    let dv = sb - sa;
    for (var i = 0; i < 2; i++) {
        if (abs(dv[i]) < 1e-9) {
            if (sa[i] < lo[i] || sa[i] > hi[i]) {
                t0 = 2.0;
            }
        } else {
            let ta = (lo[i] - sa[i]) / dv[i];
            let tb = (hi[i] - sa[i]) / dv[i];
            t0 = max(t0, min(ta, tb));
            t1 = min(t1, max(ta, tb));
        }
    }
    if (t0 > t1) {
        o.pos = vec4<f32>(2.0, 2.0, 0.5, 1.0);
        return o;
    }
    let a2 = sa + dv * t0;
    let b2 = sa + dv * t1;
    let za2 = mix(za, zb, t0);
    zb = mix(za, zb, t1);
    za = za2;
    sa = a2;
    sb = b2;
    let ppp = g.viewport.z;
    var width = l.shape.x;
    // Profile lines: edges between a face turned toward the eye and one
    // turned away, or edges with one face.
    if ((l.flags & MODEL_EDGE) != 0u && g.params.y > 0.0) {
        let to_eye = toward_viewer((ra + rb) * 0.5);
        let h1 = (l.flags & HAS_N1) != 0u;
        let h2 = (l.flags & HAS_N2) != 0u;
        let s1 = dot(l.n1, to_eye) > 0.0;
        let s2 = dot(l.n2, to_eye) > 0.0;
        if ((h1 && !h2) || (h1 && h2 && s1 != s2)) {
            width = max(width, g.params.y);
        }
    }
    let half = width * ppp * 0.5;
    o.plain = l.shape.x * ppp * 0.5;
    let reach = half + 1.0;
    var dir = sb - sa;
    let len = length(dir);
    if (len > 1e-6) {
        dir = dir / len;
    } else {
        dir = vec2<f32>(1.0, 0.0);
    }
    let nrm = vec2<f32>(-dir.y, dir.x);
    // Two triangles: corners (end, side).
    var ends = array<f32, 6>(0.0, 1.0, 0.0, 0.0, 1.0, 1.0);
    var sides = array<f32, 6>(-1.0, -1.0, 1.0, 1.0, -1.0, 1.0);
    let e = ends[vi];
    let s = sides[vi];
    let along = select(-reach, len + reach, e > 0.5);
    let across = s * reach;
    let p = sa + dir * along + nrm * across;
    let z = select(za, zb, e > 0.5);
    o.pos = vec4<f32>(p.x / g.viewport.x * 2.0 - 1.0, 1.0 - p.y / g.viewport.y * 2.0, z, 1.0);
    var color = l.color;
    if ((l.flags & FADE) != 0u) {
        let dist = length((ra + rb) * 0.5);
        color.a = color.a * clamp(1.25 - dist / g.params.z, 0.0, 1.0);
    }
    o.color = color;
    o.geo = vec4<f32>(along, across, len, half);
    o.dash = l.shape.yz * ppp;
    o.faces = l.faces;
    o.flags = l.flags;
    o.ends = vec2<f32>(za, zb);
    o.dir = dir;
    return o;
}

// The face number and depth stored at a pixel (clamped to the picture).
fn face_at(k: vec2<i32>) -> vec2<u32> {
    let size = vec2<i32>(textureDimensions(ids));
    return textureLoad(ids, clamp(k, vec2<i32>(0), size - 1), 0).xy;
}

// The depth of face `face` at screen point `p`, from the pixel `k` it is in
// and the face's depth gradient from neighbouring pixels of the same face
// (a planar face's depth is affine on screen, so this is exact).
fn face_depth(face: u32, d0: f32, k: vec2<i32>, p: vec2<f32>) -> f32 {
    var grad = vec2<f32>(0.0);
    let steps = array<vec2<i32>, 2>(vec2<i32>(1, 0), vec2<i32>(0, 1));
    for (var i = 0; i < 2; i++) {
        let s = steps[i];
        let a = face_at(k + s);
        let b = face_at(k - s);
        var gr = 0.0;
        if (a.x == face) {
            gr = bitcast<f32>(a.y) - d0;
        } else if (b.x == face) {
            gr = d0 - bitcast<f32>(b.y);
        }
        grad[i] = gr;
    }
    let c = vec2<f32>(k) + vec2<f32>(0.5);
    return d0 + dot(grad, p - c);
}

// Whether the line is in front of whatever face is drawn where it runs.
// Its own faces never hide it, so it needs no depth bias. Every fragment
// across the line's width asks about the same point on its centre line, so
// a line is hidden or shown across its whole width at once.
fn line_visible(in: LineOut) -> bool {
    if ((in.flags & NO_TEST) != 0u) {
        return true;
    }
    let along = in.geo.x;
    let across = in.geo.y;
    let len = in.geo.z;
    let nrm = vec2<f32>(-in.dir.y, in.dir.x);
    let tl = clamp(along, 0.0, len);
    let pc = in.pos.xy - nrm * across - in.dir * (along - tl);
    let k = vec2<i32>(floor(pc));
    let t = face_at(k);
    let face = t.x;
    if (face == 0u) {
        return true;
    }
    if (face == in.faces.x || face == in.faces.y) {
        if ((in.flags & CURVED_OWN) == 0u) {
            return true;
        }
        // Its own curved face: hidden only where the face is clearly in
        // front of it (the far side of a cylinder seen through the near).
        var zc = max(in.ends.x, in.ends.y);
        if (len >= 1.0) {
            zc = mix(in.ends.x, in.ends.y, tl / len);
        }
        return zc >= face_depth(face, bitcast<f32>(t.y), k, pc) * (1.0 - CURVE_SLACK);
    }
    // A face never hides a line lying in its own plane, however many faces
    // share the line (owner feedback, 2026-11-09). Not the ground grid and
    // axes: they sit behind faces lying on the ground.
    let pl = textureLoad(planes, clamp(k, vec2<i32>(0), vec2<i32>(textureDimensions(planes)) - 1), 0);
    let n = bitcast<vec3<f32>>(pl.xyz);
    let off = bitcast<f32>(pl.w);
    if ((in.flags & PUSH_BACK) == 0u
        && abs(dot(n, in.ra) - off) <= PLANE_SLACK * length(in.ra)
        && abs(dot(n, in.rb) - off) <= PLANE_SLACK * length(in.rb)) {
        return true;
    }
    if ((in.flags & POINT) != 0u) {
        // Any face through the vertex has the vertex's depth there, exactly
        // up to rounding; only a face clearly in front hides it.
        return max(in.ends.x, in.ends.y) >= face_depth(face, bitcast<f32>(t.y), k, pc) * (1.0 - 64.0 * DEPTH_SLACK);
    }
    // The line's depth there: exact along it, and the nearer end for a line
    // seen end on.
    var z = max(in.ends.x, in.ends.y);
    if (len >= 1.0) {
        z = mix(in.ends.x, in.ends.y, tl / len);
    }
    if ((in.flags & PUSH_BACK) != 0u) {
        // The ground grid and axes sit just behind faces lying on the ground.
        z = z * g.params.w;
    }
    return z >= face_depth(face, bitcast<f32>(t.y), k, pc) * (1.0 - DEPTH_SLACK);
}

@fragment
fn line_fs(in: LineOut) -> @location(0) vec4<f32> {
    if ((in.flags & MARK) != 0u) {
        return mark(in);
    }
    // Mode 0 draws visible lines; modes 1 and 2 draw only hidden ones.
    if (line_visible(in) != (d.mode.x < 0.5)) {
        discard;
    }
    let along = in.geo.x;
    let across = in.geo.y;
    let len = in.geo.z;
    // Hidden lines (modes 1 and 2): a profile seen through faces is not
    // an outline, so it is drawn at the plain width.
    var half = in.geo.w;
    if (d.mode.x > 0.5) {
        half = min(half, in.plain);
    }
    var dist = abs(across);
    if (along < 0.0) {
        dist = length(vec2<f32>(along, across));
    } else if (along > len) {
        dist = length(vec2<f32>(along - len, across));
    }
    let cover = clamp(half + 0.5 - dist, 0.0, 1.0);
    if (cover <= 0.0) {
        discard;
    }
    var dash = in.dash;
    if (d.mode.x > 0.5 && d.mode.x < 1.5) {
        dash = d.mode.zw * g.viewport.z;
    }
    if (dash.x > 0.0) {
        let period = dash.x + dash.y;
        let t = along - floor(along / period) * period;
        if (t > dash.x) {
            discard;
        }
    }
    var color = in.color;
    if (d.color.a > 0.0) {
        color = vec4<f32>(d.color.rgb, color.a);
    }
    var rgb = color.rgb;
    if ((in.flags & NO_TEST) == 0u) {
        let r = mix(in.ra, in.rb, clamp(along / max(len, 1e-6), 0.0, 1.0));
        rgb = veiled(rgb, r, in.pos.y);
    }
    return vec4<f32>(rgb, color.a * cover * d.mode.y);
}

// Glyphs (feel test `glyph(`): a coloured shape with a white outline.
// Shapes: 0 circle, 1 triangle, 2 square, 3 diamond, 4 cross, 5 ring,
// 6 diamond outline.
fn mark(in: LineOut) -> vec4<f32> {
    let ppp = g.viewport.z;
    let shape = u32(round(in.dash.x / ppp));
    let r = in.dash.y;
    // Screen offset from the centre (y down).
    let p = vec2<f32>(in.geo.x, in.geo.y);
    let edge = 2.0 * ppp;
    var d = length(p) - r;
    var stroke_only = false;
    var thin = 0.0;
    switch shape {
        case 1u: {
            // Pointing up: corners (0,-r-1), (r+1,r), (-r-1,r).
            let h = r + ppp;
            let a = vec2<f32>(abs(p.x), p.y);
            // The slanted side's outward normal.
            let n = normalize(vec2<f32>(r + h, -h));
            d = max(a.y - r, dot(a - vec2<f32>(0.0, -h), n));
        }
        case 2u: {
            d = max(abs(p.x), abs(p.y)) - r;
        }
        case 3u: {
            d = (abs(p.x) + abs(p.y) - (r + ppp)) * 0.7071;
        }
        case 4u: {
            // Two diagonal bars.
            let q = abs(p);
            let off = abs(q.x - q.y) * 0.7071;
            d = max(off - ppp, max(q.x, q.y) - r);
        }
        case 5u: {
            // A soft disc with a ring of the colour.
            let ring = abs(length(p) - r) - ppp;
            let ca = clamp(0.5 - ring, 0.0, 1.0);
            let fill = clamp(0.5 - (length(p) - r), 0.0, 1.0) * 0.2;
            let a = max(ca, fill);
            if (a <= 0.0) {
                discard;
            }
            return vec4<f32>(in.color.rgb, a * in.color.a);
        }
        case 6u: {
            stroke_only = true;
            d = (abs(p.x) + abs(p.y) - r) * 0.7071;
            thin = 0.75 * ppp;
        }
        default: {}
    }
    if (stroke_only) {
        let a = clamp(0.5 - (abs(d) - thin), 0.0, 1.0);
        if (a <= 0.0) {
            discard;
        }
        return vec4<f32>(in.color.rgb, a * in.color.a);
    }
    let inner = clamp(0.5 - d, 0.0, 1.0);
    let outer = clamp(0.5 - (d - edge), 0.0, 1.0);
    if (outer <= 0.0) {
        discard;
    }
    // White outline, colour inside.
    let c = mix(vec3<f32>(1.0), in.color.rgb, inner);
    return vec4<f32>(c, outer * in.color.a);
}

// ---------- tool feedback: filled triangles (the rectangle preview) ----------

struct TriIn {
    @location(0) hi: vec3<f32>,
    @location(1) lo: vec3<f32>,
    @location(2) color: vec4<f32>,
};

struct TriOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) color: vec4<f32>,
};

@vertex
fn tri_vs(v: TriIn) -> TriOut {
    var o: TriOut;
    o.pos = g.view_proj * vec4<f32>(rel(v.hi, v.lo), 1.0);
    o.color = v.color;
    return o;
}

@fragment
fn tri_fs(in: TriOut) -> @location(0) vec4<f32> {
    return in.color;
}

// ---------- a wheel's game version (Show Game Version, brief 57) ----------

struct GameIn {
    @location(0) hi: vec3<f32>,
    @location(1) lo: vec3<f32>,
    @location(2) normal: vec3<f32>,
    @location(3) tangent: vec4<f32>,
    @location(4) uv: vec2<f32>,
    // 1 on the tread band, which wears the normal map.
    @location(5) band: u32,
};

struct GameOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) tangent: vec4<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) r: vec3<f32>,
    @location(4) @interpolate(flat) band: u32,
};

@vertex
fn game_vs(v: GameIn) -> GameOut {
    var o: GameOut;
    o.r = rel(v.hi, v.lo);
    o.pos = g.view_proj * vec4<f32>(o.r, 1.0);
    o.normal = v.normal;
    o.tangent = v.tangent;
    o.uv = v.uv;
    o.band = v.band;
    return o;
}

// The game tire in the id pass, so lines behind it are hidden: one id
// for every game tire (no face's), its depth and its plane at the pixel.
@fragment
fn game_id_fs(in: GameOut) -> IdOut {
    var o: IdOut;
    o.id = vec2<u32>(0xfffffff0u, bitcast<u32>(in.pos.z));
    let n = normalize(in.normal);
    o.plane = vec4<u32>(bitcast<vec3<u32>>(n), bitcast<u32>(dot(n, in.r)));
    return o;
}

@fragment
fn game_fs(in: GameOut) -> @location(0) vec4<f32> {
    // The normal map is in the front texture slot (linear, green up).
    let t = textureSample(tex_front, tex_samp, in.uv);
    var n = normalize(in.normal);
    if (in.band == 1u) {
        let m = t.xyz * 2.0 - vec3<f32>(1.0);
        let tg = normalize(in.tangent.xyz - n * dot(in.tangent.xyz, n));
        let bt = cross(n, tg) * in.tangent.w;
        n = normalize(tg * m.x + bt * m.y + n * m.z);
    }
    let sh = g.light.w + g.params.x * max(0.0, dot(n, g.light.xyz)) * sun_lit(in.r);
    // Rubber: dark, with a little sheen toward the viewer.
    let v = normalize(toward_viewer(in.r));
    let h = normalize(v + g.light.xyz);
    let spec = pow(max(dot(n, h), 0.0), 24.0) * 0.08;
    let c = vec3<f32>(0.11, 0.11, 0.115) * sh + vec3<f32>(spec);
    return vec4<f32>(c, 1.0);
}
