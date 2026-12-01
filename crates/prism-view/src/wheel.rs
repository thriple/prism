//! A wheel's game version (Wheel Designer, brief 57 parts 6 and 8): a low-poly
//! tire with smooth normals, texture places that repeat once per pitch and
//! its own tangents, and a normal map baked from the flat tread.
//!
//! The map is baked from above in the flat tread's own space: for each
//! pixel, the highest surface over it wins, and the normals come from how
//! that height changes (stretched as the tread is stretched onto the tire),
//! so blocks show their rims. They are stored in tangent space, green up,
//! as glTF and Bevy read them. Pure: the same tread gives the same bytes.

use prism_math::{DVec2, DVec3};
use prism_ops::tire::{Fit, Layout, Tire};
use prism_topo::Model;

/// A mesh as the game version is made: polygons as indices into the
/// positions, each with a material (0 the tread band, 1 the sides), and
/// per position a smooth normal, a tangent (with the bitangent's sign) and
/// a texture place.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mesh {
    pub positions: Vec<DVec3>,
    pub polygons: Vec<Vec<u32>>,
    pub polygon_materials: Vec<Option<u32>>,
    pub uvs: Vec<DVec2>,
    pub normals: Vec<DVec3>,
    pub tangents: Vec<[f64; 4]>,
}

pub use prism_ops::tire::Detail;

/// A normal map: RGB rows, top first.
#[derive(Clone, Debug, PartialEq)]
pub struct NormalMap {
    pub w: u32,
    pub h: u32,
    pub rgb: Vec<u8>,
    /// Pixels where a face looks down over another: an overhang a map
    /// baked from above cannot show.
    pub overhangs: usize,
}

/// One pitch of `tread` (flat, in its own axes) baked from above, `side`
/// pixels on its longer side (a long pitch is not given a tall map);
/// `stretch` is how much the tire stretches it across, along and up, so the
/// normals lean as they do on the tire.
pub fn bake(tread: &Model, side: u32, stretch: DVec3) -> Option<NormalMap> {
    let scene = crate::Scene::build(tread);
    let mesh = &scene.mesh;
    let (lo, hi) = tread.bbox()?;
    let size = hi - lo;
    if size.x <= 0.0 || size.y <= 0.0 || side == 0 {
        return None;
    }
    let n = f64::from(side);
    let (w, h) = if size.x >= size.y {
        (n as u32, ((n * size.y / size.x).round() as u32).max(4))
    } else {
        (((n * size.x / size.y).round() as u32).max(4), n as u32)
    };
    let mut top = vec![f64::NEG_INFINITY; (w * h) as usize];
    let mut down = vec![f64::NEG_INFINITY; (w * h) as usize];
    let px = |p: DVec3| {
        DVec2::new(
            (p.x - lo.x) / size.x * f64::from(w),
            (p.y - lo.y) / size.y * f64::from(h),
        )
    };
    for tri in mesh.indices.as_chunks::<3>().0 {
        {
            let t = [tri[0], tri[1], tri[2]].map(|i| mesh.positions[i as usize]);
            let n = (t[1] - t[0]).cross(t[2] - t[0]);
            let Some(n) = n.try_normalize() else { continue };
            let q = t.map(px);
            let (qlo, qhi) = (q[0].min(q[1]).min(q[2]), q[0].max(q[1]).max(q[2]));
            let area = (q[1] - q[0]).perp_dot(q[2] - q[0]);
            if area.abs() < 1e-12 {
                continue;
            }
            let (x0, x1) = (qlo.x.floor().max(0.0) as u32, (qhi.x.ceil() as u32).min(w));
            let (y0, y1) = (qlo.y.floor().max(0.0) as u32, (qhi.y.ceil() as u32).min(h));
            for y in y0..y1 {
                for x in x0..x1 {
                    let c = DVec2::new(f64::from(x) + 0.5, f64::from(y) + 0.5);
                    let b1 = (c - q[0]).perp_dot(q[2] - q[0]) / area;
                    let b2 = (q[1] - q[0]).perp_dot(c - q[0]) / area;
                    let b0 = 1.0 - b1 - b2;
                    if b0 < -1e-9 || b1 < -1e-9 || b2 < -1e-9 {
                        continue;
                    }
                    let z = t[0].z * b0 + t[1].z * b1 + t[2].z * b2;
                    let i = (y * w + x) as usize;
                    if n.z < -1e-6 {
                        down[i] = down[i].max(z);
                        continue;
                    }
                    if n.z > 1e-6 && z > top[i] {
                        top[i] = z;
                    }
                }
            }
        }
    }
    // The normals come from how the height changes (a height map turned
    // into a normal map), so a block's upright walls show as steep rims
    // round it, not only sloped faces. Heights and pixel sizes are taken
    // as the tire stretches them. Along the tread the map repeats, so it
    // wraps; across it stops at its sides. Where nothing is, the base.
    let height: Vec<f64> = top
        .iter()
        .map(|z| if z.is_finite() { *z } else { lo.z })
        .map(|z| (z - lo.z) * stretch.z)
        .collect();
    let (dx, dy) = (
        size.x * stretch.x / f64::from(w),
        size.y * stretch.y / f64::from(h),
    );
    let at = |x: i64, y: i64| -> f64 {
        let x = x.clamp(0, i64::from(w) - 1);
        let y = y.rem_euclid(i64::from(h));
        height[(y * i64::from(w) + x) as usize]
    };
    let mut rgb = Vec::with_capacity((w * h * 3) as usize);
    // Rows top first: v down from the image's top is along the tread (y).
    for y in 0..i64::from(h) {
        for x in 0..i64::from(w) {
            // Sobel: the slope each way, smoothed a pixel across.
            let gx = (at(x + 1, y - 1) + 2.0 * at(x + 1, y) + at(x + 1, y + 1)
                - at(x - 1, y - 1)
                - 2.0 * at(x - 1, y)
                - at(x - 1, y + 1))
                / (8.0 * dx);
            let gy = (at(x - 1, y + 1) + 2.0 * at(x, y + 1) + at(x + 1, y + 1)
                - at(x - 1, y - 1)
                - 2.0 * at(x, y - 1)
                - at(x + 1, y - 1))
                / (8.0 * dy);
            // A slope under a millionth is noise in the heights: flat.
            let flat = |g: f64| if g.abs() < 1e-6 { 0.0 } else { g };
            let n = DVec3::new(-flat(gx), -flat(gy), 1.0).normalize();
            // Tangent space: u across (+x), green up the image (towards
            // less v, which is -y), out (+z).
            let c = [n.x, -n.y, n.z];
            rgb.extend(c.map(|v| ((v * 0.5 + 0.5) * 255.0).round().clamp(0.0, 255.0) as u8));
        }
    }
    // A face looking down above the top one there is an overhang (the
    // tread's own underside is below it).
    let tol = tread.tol().dist;
    let overhangs = down
        .iter()
        .zip(&top)
        .filter(|(d, t)| t.is_finite() && **d > **t + tol)
        .count();
    Some(NormalMap {
        w,
        h,
        rgb,
        overhangs,
    })
}

/// The game version of a wheel, in its own axes (metres): the tire as one
/// mesh whose polygons are material 0 (the tread band, with the normal
/// map) or 1 (the side walls and the hub), and the map.
pub struct GameWheel {
    pub mesh: Mesh,
    pub map: Option<NormalMap>,
}

/// The game version of `tire` with `tread` (flat) laid on it by `fit`.
pub fn game_wheel(
    tire: &Tire,
    fit: &Fit,
    tread: Option<&Model>,
    detail: Detail,
) -> Result<GameWheel, &'static str> {
    game_wheel_with(tire, fit, tread, detail, true)
}

/// [`game_wheel`], with or without baking the map (a quick preview while
/// a handle is dragged needs only the mesh).
pub fn game_wheel_with(
    tire: &Tire,
    fit: &Fit,
    tread: Option<&Model>,
    detail: Detail,
    with_map: bool,
) -> Result<GameWheel, &'static str> {
    let walk = prism_ops::tire::Walk::new(&tire.profile()?);
    let half = walk.total / 2.0;
    let lay: Option<Layout> = match tread.and_then(|t| t.bbox().map(|b| (t, b))) {
        Some((t, (lo, hi))) => Some(tire.layout(lo, hi, fit, t.tol().dist)?),
        None => None,
    };
    // The band: where the tread lies, raised to the tread's top.
    let band = lay.as_ref().map(|l| {
        let (s0, s1) = (l.sigma(l.lo.x), l.sigma(l.hi.x));
        (s0.min(s1), s0.max(s1), (l.hi.z - l.lo.z) * l.height)
    });
    // Rows across: each arc in steps, plus the band's edges.
    let mut rows: Vec<f64> = Vec::new();
    let joints = walk.joints();
    let mut cuts = vec![-half];
    cuts.extend(joints.iter().rev().copied());
    cuts.push(half);
    cuts.sort_by(f64::total_cmp);
    for w in cuts.windows(2) {
        for k in 0..detail.across() {
            rows.push(w[0] + (w[1] - w[0]) * k as f64 / detail.across() as f64);
        }
    }
    rows.push(half);
    if let Some((s0, s1, _)) = band {
        rows.retain(|s| *s < s0 || *s > s1);
        let n = detail.across() * 2;
        for k in 0..=n {
            rows.push(s0 + (s1 - s0) * k as f64 / n as f64);
        }
    }
    rows.sort_by(f64::total_cmp);
    rows.dedup_by(|a, b| (*a - *b).abs() < 1e-9);

    let around = detail.around();
    let pitch = lay.as_ref().map_or(std::f64::consts::TAU, |l| {
        std::f64::consts::TAU / f64::from(l.count)
    });
    let mut m = Mesh::default();
    // One ring of vertices at `sigma`, lifted `lift`: its index.
    // `across`: 0 for the surface's own normal, 1 or -1 for a step facing
    // along the cross-section.
    let ring = |m: &mut Mesh, sigma: f64, lift: f64, u: f64, across: f64| -> u32 {
        let first = m.positions.len() as u32;
        let on = walk.at(sigma).expect("on the cross-section");
        let (a, r) = (on.at[0] + on.out[0] * lift, on.at[1] + on.out[1] * lift);
        let t2 = [on.out[1], -on.out[0]];
        for k in 0..=around {
            let phi = std::f64::consts::TAU * k as f64 / around as f64;
            let (s, c) = phi.sin_cos();
            m.positions.push(DVec3::new(a, r * s, r * c));
            let out = DVec3::new(on.out[0], on.out[1] * s, on.out[1] * c);
            let along = DVec3::new(t2[0], t2[1] * s, t2[1] * c);
            let (n, t) = if across == 0.0 {
                (out, along)
            } else {
                (along * across, out)
            };
            m.normals.push(n);
            // Green up the image is towards less v: against the roll.
            let b = -DVec3::new(0.0, c, -s);
            let sign = if n.cross(t).dot(b) < 0.0 { -1.0 } else { 1.0 };
            m.tangents.push([t.x, t.y, t.z, sign]);
            m.uvs.push(DVec2::new(u, phi / pitch));
        }
        first
    };
    let quads = |m: &mut Mesh, a: u32, b: u32, mat: u32| {
        for k in 0..around as u32 {
            // Counter-clockwise seen from outside.
            m.polygons.push(vec![a + k, a + k + 1, b + k + 1, b + k]);
            m.polygon_materials.push(Some(mat));
        }
    };
    let u_of = |s: f64| match band {
        Some((s0, s1, _)) => (s - s0) / (s1 - s0),
        None => 0.0,
    };
    let in_band = |s: f64| band.is_some_and(|(s0, s1, _)| s >= s0 - 1e-12 && s <= s1 + 1e-12);
    // From the right rim (sigma half) to the left (-half): rows in order.
    rows.reverse();
    let mut prev: Option<(u32, bool, f64)> = None;
    for &s in &rows {
        let lifted = in_band(s);
        let lift = if lifted {
            band.map_or(0.0, |b| b.2)
        } else {
            0.0
        };
        if let Some((p, was, ps)) = prev {
            if was != lifted {
                // A step at the band's edge (rows are made there), with
                // its own normals facing along the cross-section.
                let h = band.map_or(0.0, |b| b.2);
                if lifted {
                    let low = ring(&mut m, s, 0.0, u_of(s), 0.0);
                    quads(&mut m, p, low, 1);
                    let a = ring(&mut m, s, 0.0, u_of(s), 1.0);
                    let b = ring(&mut m, s, h, u_of(s), 1.0);
                    quads(&mut m, a, b, 1);
                    let high = ring(&mut m, s, h, u_of(s), 0.0);
                    prev = Some((high, true, s));
                } else {
                    let a = ring(&mut m, ps, h, u_of(ps), -1.0);
                    let b = ring(&mut m, ps, 0.0, u_of(ps), -1.0);
                    quads(&mut m, a, b, 1);
                    let low = ring(&mut m, ps, 0.0, u_of(ps), 0.0);
                    let here = ring(&mut m, s, 0.0, u_of(s), 0.0);
                    quads(&mut m, low, here, 1);
                    prev = Some((here, false, s));
                }
                continue;
            }
            let here = ring(&mut m, s, lift, u_of(s), 0.0);
            quads(&mut m, p, here, if lifted { 0 } else { 1 });
            prev = Some((here, lifted, s));
        } else {
            let here = ring(&mut m, s, lift, u_of(s), 0.0);
            prev = Some((here, lifted, s));
        }
    }
    // The hub: a flat disc each side, where the rim would be.
    for side in [1.0, -1.0] {
        let x = side * walk.at(half * side).map_or(0.0, |p| p.at[0].abs());
        let r = tire.rim_radius;
        let centre = m.positions.len() as u32;
        let n = DVec3::X * side;
        m.positions.push(DVec3::X * x);
        m.normals.push(n);
        m.tangents.push([0.0, 1.0, 0.0, 1.0]);
        m.uvs.push(DVec2::ZERO);
        for k in 0..=around {
            let phi = std::f64::consts::TAU * k as f64 / around as f64;
            m.positions
                .push(DVec3::new(x, r * phi.sin(), r * phi.cos()));
            m.normals.push(n);
            m.tangents.push([0.0, 1.0, 0.0, 1.0]);
            m.uvs.push(DVec2::ZERO);
        }
        for k in 0..around as u32 {
            let (a, b) = (centre + 1 + k, centre + 2 + k);
            m.polygons.push(if side > 0.0 {
                vec![centre, b, a]
            } else {
                vec![centre, a, b]
            });
            m.polygon_materials.push(Some(1));
        }
    }
    let map = match (tread.filter(|_| with_map), &lay) {
        (Some(t), Some(l)) => bake(
            t,
            detail.map(),
            DVec3::new(l.scale, l.along(), l.height.max(1e-6)),
        ),
        _ => None,
    };
    Ok(GameWheel { mesh: m, map })
}

/// A wheel drawn as its game version (Show Game Version, brief 57 part
/// 8): the mesh where the instance is, and its normal map's pixels.
#[derive(Clone, Debug)]
pub struct GameDraw {
    pub mesh: Mesh,
    /// The map as RGBA rows from the top, and a key naming it (the same
    /// pixels, the same key, so the renderer uploads each once).
    pub map: Option<(u32, u32, std::sync::Arc<Vec<u8>>)>,
    pub key: String,
}

impl Mesh {
    /// The mesh moved by `m` (normals and tangents turned with it).
    pub fn transformed(&self, m: &prism_math::DAffine3) -> Mesh {
        let n = m.matrix3.inverse().transpose();
        Mesh {
            positions: self
                .positions
                .iter()
                .map(|p| m.transform_point3(*p))
                .collect(),
            normals: self
                .normals
                .iter()
                .map(|v| (n * *v).normalize_or_zero())
                .collect(),
            tangents: self
                .tangents
                .iter()
                .map(|t| {
                    let v = (m.matrix3 * DVec3::new(t[0], t[1], t[2])).normalize_or_zero();
                    let flip = if m.matrix3.determinant() < 0.0 {
                        -1.0
                    } else {
                        1.0
                    };
                    [v.x, v.y, v.z, t[3] * flip]
                })
                .collect(),
            ..self.clone()
        }
    }
}

impl NormalMap {
    /// Its pixels as RGBA.
    pub fn rgba(&self) -> Vec<u8> {
        self.rgb
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|c| [c[0], c[1], c[2], 255])
            .collect()
    }
}
