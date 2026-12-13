//! Smooth / Subdivide (Cage & Subdivision part 1, brief 67): a closed body
//! of flat faces, read as a subdivision cage, becomes the smooth surface
//! that Catmull-Clark subdivision of it tends to, as NURBS faces fitted to
//! within the model's tolerance (CLAUDE.md: accurate to tolerance).
//!
//! How:
//! - The cage is subdivided once, so every face is four-sided. A four-sided
//!   cage face is one smooth face; an n-sided one is n, meeting at its
//!   middle.
//! - Subdividing further gives points that are exactly on the smooth
//!   surface (each vertex taken to its limit), on an even grid over every
//!   face. Each face is fitted through its grid with one bicubic surface,
//!   on the same knots everywhere, so faces that meet share their edge
//!   exactly.
//! - The grid doubles until the fit is within half the tolerance at the
//!   points between those it was fitted through.

use std::collections::{BTreeMap, BTreeSet};

use prism_geom::{Curve, NurbsSurface, Patch, Spline, Surface};
use prism_math::DVec3;
use prism_topo::{EdgeId, Face, FaceId, Model, VertexId};

pub const NOT_FLAT: &str = "Smooth works on a cage of flat faces with straight edges. Curved faces cannot be smoothed again yet.";
pub const NOT_CLOSED: &str =
    "Select a closed body (a solid) of flat faces to smooth. Open cages are not smoothed yet.";
pub const HOLED: &str =
    "A face of the cage has a hole in it. Split it into faces without holes first.";
pub const TOO_FINE: &str = "The smooth surface needs more detail than this model's tolerance allows. Make the cage less tight, or the tolerance coarser.";
pub const FAILED: &str = "The smooth surface could not be fitted.";
pub const COLLAPSED: &str = "Cage points meet, or the cage turns inside out: it no longer makes a solid. Try a smaller move.";

/// A cage: points, and faces as lists of point indices walked
/// anticlockwise seen from outside.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Mesh {
    pub pts: Vec<DVec3>,
    pub faces: Vec<Vec<usize>>,
}

fn key(a: usize, b: usize) -> (usize, usize) {
    (a.min(b), a.max(b))
}

/// One Catmull-Clark step, and where each old point, edge and face went.
struct Step {
    mesh: Mesh,
    /// Old point index to new.
    vmap: Vec<usize>,
    /// Old edge to its new edge point.
    emap: BTreeMap<(usize, usize), usize>,
    /// Old face to its new face point.
    fmap: Vec<usize>,
}

fn subdivide(m: &Mesh) -> Step {
    let nv = m.pts.len();
    let fp: Vec<DVec3> = m
        .faces
        .iter()
        .map(|f| f.iter().map(|i| m.pts[*i]).sum::<DVec3>() / f.len() as f64)
        .collect();
    let mut adj: BTreeMap<(usize, usize), Vec<usize>> = BTreeMap::new();
    for (fi, f) in m.faces.iter().enumerate() {
        for i in 0..f.len() {
            adj.entry(key(f[i], f[(i + 1) % f.len()]))
                .or_default()
                .push(fi);
        }
    }
    // Each point: the face points round it, and the edge middles.
    let mut fsum = vec![DVec3::ZERO; nv];
    let mut fcount = vec![0usize; nv];
    for (fi, f) in m.faces.iter().enumerate() {
        for i in f {
            fsum[*i] += fp[fi];
            fcount[*i] += 1;
        }
    }
    let mut rsum = vec![DVec3::ZERO; nv];
    let mut rcount = vec![0usize; nv];
    for (a, b) in adj.keys() {
        let mid = (m.pts[*a] + m.pts[*b]) * 0.5;
        for i in [*a, *b] {
            rsum[i] += mid;
            rcount[i] += 1;
        }
    }
    let mut pts: Vec<DVec3> = (0..nv)
        .map(|i| {
            let n = rcount[i] as f64;
            let f = fsum[i] / fcount[i].max(1) as f64;
            let r = rsum[i] / rcount[i].max(1) as f64;
            (f + r * 2.0 + m.pts[i] * (n - 3.0)) / n
        })
        .collect();
    let fmap: Vec<usize> = (0..fp.len()).map(|k| nv + k).collect();
    pts.extend(&fp);
    let mut emap = BTreeMap::new();
    for ((a, b), fs) in &adj {
        let mut p = m.pts[*a] + m.pts[*b];
        for f in fs {
            p += fp[*f];
        }
        emap.insert((*a, *b), pts.len());
        pts.push(p / (2 + fs.len()) as f64);
    }
    let vmap: Vec<usize> = (0..nv).collect();
    let mut faces = Vec::new();
    for (fi, f) in m.faces.iter().enumerate() {
        let n = f.len();
        for c in 0..n {
            let (prev, here, next) = (f[(c + n - 1) % n], f[c], f[(c + 1) % n]);
            faces.push(vec![
                vmap[here],
                emap[&key(here, next)],
                fmap[fi],
                emap[&key(prev, here)],
            ]);
        }
    }
    Step {
        mesh: Mesh { pts, faces },
        vmap,
        emap,
        fmap,
    }
}

#[cfg(test)]
/// Where each point of an all-four-sided cage ends up on the smooth
/// surface: (n² p + 4 Σ edge neighbours + Σ diagonals) / (n (n + 5)).
fn limit(m: &Mesh) -> Vec<DVec3> {
    let nv = m.pts.len();
    let mut e = vec![DVec3::ZERO; nv];
    let mut d = vec![DVec3::ZERO; nv];
    let mut n = vec![0usize; nv];
    for f in &m.faces {
        for c in 0..4 {
            let (a, b, x, y) = (f[c], f[(c + 1) % 4], f[(c + 2) % 4], f[(c + 3) % 4]);
            // Each edge neighbour is met in two faces, so twice over here.
            e[a] += m.pts[b] + m.pts[y];
            d[a] += m.pts[x];
            n[a] += 1;
        }
    }
    (0..nv)
        .map(|i| {
            let k = n[i] as f64;
            (m.pts[i] * k * k + e[i] * 2.0 + d[i]) / (k * (k + 5.0))
        })
        .collect()
}

/// A face's grid of cage points after the first step (`s` by `s`,
/// `v[i * s + j]`, i along u).
#[derive(Clone, Debug)]
struct Grid {
    s: usize,
    v: Vec<usize>,
    /// For a 2 by 2 face: whether the cage face beyond each side (from
    /// corner 0 to 1, and so on) is four-sided too.
    quad_beside: [bool; 4],
}

impl Grid {
    fn at(&self, i: usize, j: usize) -> usize {
        self.v[i * self.s + j]
    }
}

/// The grids after the first step: one per four-sided cage face (2 by 2
/// cells), one per corner of any other (1 cell).
fn first_grids(m: &Mesh, step: &Step) -> Vec<Grid> {
    let walked = Walked::new(m);
    let beside = |fi: usize| {
        let f = &m.faces[fi];
        [0, 1, 2, 3].map(|k| {
            walked
                .from(f[(k + 1) % 4], f[k])
                .is_some_and(|x| x.len() == 4)
        })
    };
    let mut out = Vec::new();
    for (fi, f) in m.faces.iter().enumerate() {
        let n = f.len();
        let e = |a: usize, b: usize| step.emap[&key(f[a % n], f[b % n])];
        if n == 4 {
            let vm = |k: usize| step.vmap[f[k]];
            // u from corner 0 to 1, v from corner 0 to 3.
            let v = vec![
                vm(0),
                e(3, 0),
                vm(3),
                e(0, 1),
                step.fmap[fi],
                e(2, 3),
                vm(1),
                e(1, 2),
                vm(2),
            ];
            out.push(Grid {
                s: 3,
                v,
                quad_beside: beside(fi),
            });
        } else {
            for c in 0..n {
                // u toward the next corner, v toward the one before.
                let v = vec![step.vmap[f[c]], e(c + n - 1, c), e(c, c + 1), step.fmap[fi]];
                out.push(Grid {
                    s: 2,
                    v,
                    quad_beside: [false; 4],
                });
            }
        }
    }
    out
}

/// A cage with its faces found by their edges walked one way.
struct Walked<'a> {
    mesh: &'a Mesh,
    /// (a, b) to the face that walks from a to b.
    by_edge: BTreeMap<(usize, usize), usize>,
}

impl<'a> Walked<'a> {
    fn new(mesh: &'a Mesh) -> Walked<'a> {
        let mut by_edge = BTreeMap::new();
        for (fi, f) in mesh.faces.iter().enumerate() {
            for i in 0..f.len() {
                by_edge.insert((f[i], f[(i + 1) % f.len()]), fi);
            }
        }
        Walked { mesh, by_edge }
    }

    /// The face walking from `a` to `b`, turned to start at `a`.
    fn from(&self, a: usize, b: usize) -> Option<Vec<usize>> {
        let f = &self.mesh.faces[*self.by_edge.get(&(a, b))?];
        let k = f.iter().position(|x| *x == a)?;
        Some((0..f.len()).map(|i| f[(k + i) % f.len()]).collect())
    }

    fn valence(&self, v: usize) -> usize {
        self.by_edge.keys().filter(|(a, _)| *a == v).count()
    }

    /// The 3 by 3 points about corner `c` of the face that walks c, a, d,
    /// b (`net[i + 1][j + 1]`, i toward a, j toward b). Where `c` is not
    /// met by four faces, the point diagonally behind it is made up so the
    /// four behind it are a parallelogram.
    fn net(&self, c: usize, a: usize, b: usize) -> Option<[[DVec3; 3]; 3]> {
        let p = |i: usize| self.mesh.pts[i];
        let inside = self.from(c, a)?;
        let below = self.from(a, c)?; // a, c, (0,-1), (1,-1)
        let left = self.from(c, b)?; // c, b, (-1,1), (-1,0)
        let (d, x0, x1, y1, y0) = (inside[2], below[2], below[3], left[2], left[3]);
        let diag = if self.valence(c) == 4 {
            let back = self.from(x0, c)?; // (0,-1), c, (-1,0), (-1,-1)
            if back[2] != y0 {
                return None;
            }
            p(back[3])
        } else {
            p(y0) + p(x0) - p(c)
        };
        Some([
            [diag, p(y0), p(y1)],
            [p(x0), p(c), p(b)],
            [p(x1), p(a), p(d)],
        ])
    }
}

/// The part of `m` within reach of `c`: the faces with a corner at most
/// two edges from it. The points kept, renumbered, and old index to new.
fn crop(m: &Mesh, c: usize) -> (Mesh, BTreeMap<usize, usize>) {
    let mut near: BTreeSet<usize> = [c].into();
    for _ in 0..2 {
        let mut more = Vec::new();
        for f in &m.faces {
            for i in 0..f.len() {
                let (a, b) = (f[i], f[(i + 1) % f.len()]);
                if near.contains(&a) {
                    more.push(b);
                } else if near.contains(&b) {
                    more.push(a);
                }
            }
        }
        near.extend(more);
    }
    let mut map = BTreeMap::new();
    let mut out = Mesh::default();
    for f in &m.faces {
        if f.iter().any(|v| near.contains(v)) {
            let ring = f
                .iter()
                .map(|v| {
                    *map.entry(*v).or_insert_with(|| {
                        out.pts.push(m.pts[*v]);
                        out.pts.len() - 1
                    })
                })
                .collect();
            out.faces.push(ring);
        }
    }
    (out, map)
}

/// The uniform cubic B-spline about 0, two steps wide each way.
fn bspline(t: f64) -> f64 {
    let t = t.abs();
    if t >= 2.0 {
        0.0
    } else if t >= 1.0 {
        (2.0 - t).powi(3) / 6.0
    } else {
        (4.0 - 6.0 * t * t + 3.0 * t * t * t) / 6.0
    }
}

/// Refining a uniform spline once, along one way: the weights of the old
/// points at -1, 0 and 1 for the new point at -1 or 0.
fn refined(i: i32) -> [f64; 3] {
    if i == 0 {
        [0.125, 0.75, 0.125]
    } else {
        [0.5, 0.5, 0.0]
    }
}

/// What a corner where the cage is irregular adds, level by level, to the
/// uniform spline over the face: the four weights behind it
/// (`d[level][i + 1][j + 1]`, i and j -1 or 0), the spline step that level,
/// and how the face's (u, v) map to the corner's (i, j).
struct Correction {
    d: Vec<[[DVec3; 2]; 2]>,
    h: Vec<f64>,
    turn: usize,
}

impl Correction {
    /// The corner's (i, j) from the face's (u, v): the face's corners
    /// (0,0), (1,0), (1,1), (0,1) in turn, each walked anticlockwise.
    fn local(&self, u: f64, v: f64) -> (f64, f64) {
        match self.turn {
            0 => (u, v),
            1 => (v, 1.0 - u),
            2 => (1.0 - u, 1.0 - v),
            _ => (1.0 - v, u),
        }
    }

    fn at(&self, u: f64, v: f64) -> DVec3 {
        let (s, t) = self.local(u, v);
        let mut sum = DVec3::ZERO;
        for (d, h) in self.d.iter().zip(&self.h) {
            if s >= 2.0 * h || t >= 2.0 * h {
                break;
            }
            for (a, row) in d.iter().enumerate() {
                let bs = bspline(s / h - (a as f64 - 1.0));
                if bs == 0.0 {
                    continue;
                }
                for (b, w) in row.iter().enumerate() {
                    sum += *w * (bs * bspline(t / h - (b as f64 - 1.0)));
                }
            }
        }
        sum
    }
}

/// The corrections at a corner c (walked c, a, ..., b) of a face whose
/// first spline step is `h`, until the points about it are closer than
/// `small`.
fn correction(
    m: &Mesh,
    c: usize,
    a: usize,
    b: usize,
    h: f64,
    small: f64,
    turn: usize,
) -> Result<Correction, &'static str> {
    let (mut mesh, map) = crop(m, c);
    let (mut c, mut a, mut b) = (map[&c], map[&a], map[&b]);
    let mut out = Correction {
        d: Vec::new(),
        h: Vec::new(),
        turn,
    };
    let mut step_h = h;
    let mut net = Walked::new(&mesh).net(c, a, b).ok_or(FAILED)?;
    for _ in 0..MAX_DEPTH {
        let spread = net
            .iter()
            .flatten()
            .map(|p| p.distance(net[1][1]))
            .fold(0.0, f64::max);
        if spread < small {
            return Ok(out);
        }
        let st = subdivide(&mesh);
        let (c2, a2, b2) = (st.vmap[c], st.emap[&key(c, a)], st.emap[&key(c, b)]);
        let (m2, map) = crop(&st.mesh, c2);
        let finer = Walked::new(&m2)
            .net(map[&c2], map[&a2], map[&b2])
            .ok_or(FAILED)?;
        step_h *= 0.5;
        let mut d = [[DVec3::ZERO; 2]; 2];
        for (i, row) in d.iter_mut().enumerate() {
            for (j, x) in row.iter_mut().enumerate() {
                let (wi, wj) = (refined(i as i32 - 1), refined(j as i32 - 1));
                let mut r = DVec3::ZERO;
                for (p, wp) in wi.iter().enumerate() {
                    for (q, wq) in wj.iter().enumerate() {
                        r += net[p][q] * (wp * wq);
                    }
                }
                *x = finer[i][j] - r;
            }
        }
        out.d.push(d);
        out.h.push(step_h);
        (mesh, c, a, b, net) = (m2, map[&c2], map[&a2], map[&b2], finer);
    }
    Err(TOO_FINE)
}

/// The most levels a corner is followed down: far past any tolerance.
const MAX_DEPTH: usize = 60;

/// One smooth face.
pub struct Chart {
    pub surface: NurbsSurface,
    /// Its outline anticlockwise: cage points and where they are in (u, v).
    ring: Vec<(usize, [f64; 2])>,
    /// For each side of the outline from the point of the same number:
    /// the cage point halfway along it, where two sides could share both
    /// ends (else none).
    middles: Vec<usize>,
}

/// The smooth surface of a closed cage, its points off the true surface
/// by less than `within` (only ever within a tiny patch at an irregular
/// corner; elsewhere it is the same surface).
pub fn smooth_mesh(cage: &Mesh, within: f64) -> Result<Vec<Chart>, &'static str> {
    let step = subdivide(cage);
    let grids = first_grids(cage, &step);
    let mesh = &step.mesh;
    let walked = Walked::new(mesh);
    let p = |i: usize| mesh.pts[i];
    // Per face: the uniform spline net (one ring wider than the grid) and
    // its corners' corrections.
    let mut faces = Vec::new();
    for g in &grids {
        let n = g.s - 1;
        let h = 1.0 / n as f64;
        let w = n + 3;
        let mut net = vec![DVec3::ZERO; w * w];
        let mut put = |i: i64, j: i64, x: DVec3| net[(i + 1) as usize * w + (j + 1) as usize] = x;
        for i in 0..=n {
            for j in 0..=n {
                put(i as i64, j as i64, p(g.at(i, j)));
            }
        }
        let mut corrections = Vec::new();
        // The corners anticlockwise, each with its next and previous grid
        // point, and the way out of the face along each of its sides.
        let ends = [(0, 0), (n, 0), (n, n), (0, n)];
        for (turn, &(ci, cj)) in ends.iter().enumerate() {
            let (ni, nj) = ends[(turn + 1) % 4];
            let (pi, pj) = ends[(turn + 3) % 4];
            let step_to = |ti: usize, tj: usize| {
                (
                    (ti as i64 - ci as i64).signum(),
                    (tj as i64 - cj as i64).signum(),
                )
            };
            let (ai, aj) = step_to(ni, nj);
            let (bi, bj) = step_to(pi, pj);
            let (c, a, b) = (
                g.at(ci, cj),
                g.at((ci as i64 + ai) as usize, (cj as i64 + aj) as usize),
                g.at((ci as i64 + bi) as usize, (cj as i64 + bj) as usize),
            );
            let local = walked.net(c, a, b).ok_or(FAILED)?;
            // local[i + 1][j + 1] is the point i along a, j along b.
            for (li, row) in local.iter().enumerate() {
                for (lj, x) in row.iter().enumerate() {
                    let (li, lj) = (li as i64 - 1, lj as i64 - 1);
                    put(
                        ci as i64 + li * ai + lj * bi,
                        cj as i64 + li * aj + lj * bj,
                        *x,
                    );
                }
            }
            corrections.push(correction(mesh, c, a, b, h, within, turn)?);
        }
        for k in 0..n {
            // Each side's cells walked anticlockwise: the face beyond walks
            // the other way, and its far corners are the row beyond.
            let sides = [
                ((k, 0), (k + 1, 0), (0i64, -1i64)),
                ((n, k), (n, k + 1), (1, 0)),
                ((n - k, n), (n - k - 1, n), (0, 1)),
                ((0, n - k), (0, n - k - 1), (-1, 0)),
            ];
            for ((xi, xj), (yi, yj), (oi, oj)) in sides {
                let beyond = walked.from(g.at(yi, yj), g.at(xi, xj)).ok_or(FAILED)?;
                // beyond = y, x, x out, y out
                put(xi as i64 + oi, xj as i64 + oj, p(beyond[2]));
                put(yi as i64 + oi, yj as i64 + oj, p(beyond[3]));
            }
        }
        faces.push((g, n, h, net, corrections));
    }
    // The same knots for every face: the uniform ones of the 2 by 2 face,
    // and ever closer toward each end, as deep as any corner went.
    let depth = faces
        .iter()
        .flat_map(|f| f.4.iter().map(|c| c.h.len()))
        .max()
        .unwrap_or(0);
    let mut inner: Vec<f64> = vec![0.5];
    let mut t = 0.5;
    for _ in 0..depth {
        t *= 0.5;
        inner.push(t);
        inner.push(1.0 - t);
    }
    inner.sort_by(f64::total_cmp);
    let mut knots = vec![0.0; 4];
    knots.extend(inner);
    knots.extend([1.0; 4]);
    let mut charts = Vec::new();
    for (g, n, h, net, corrections) in faces {
        let w = n + 3;
        let f = |u: f64, v: f64| {
            let (fu, fv) = (u / h, v / h);
            let mut sum = DVec3::ZERO;
            let (iu, iv) = (fu.floor() as i64, fv.floor() as i64);
            for i in iu - 1..=iu + 2 {
                for j in iv - 1..=iv + 2 {
                    if i < -1 || j < -1 || i > n as i64 + 1 || j > n as i64 + 1 {
                        continue;
                    }
                    let b = bspline(fu - i as f64) * bspline(fv - j as f64);
                    if b != 0.0 {
                        sum += net[(i + 1) as usize * w + (j + 1) as usize] * b;
                    }
                }
            }
            for c in &corrections {
                sum += c.at(u, v);
            }
            sum
        };
        let surface =
            NurbsSurface::fitted(&f, [3, 3], [knots.clone(), knots.clone()]).ok_or(FAILED)?;
        // The corners anticlockwise, and on a 2 by 2 face's side where
        // the cage face beyond is not four-sided, the point halfway, where
        // that face's own faces meet.
        let ends = [(0, 0), (n, 0), (n, n), (0, n)];
        let uv = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        let mut ring = Vec::new();
        let mut halves = Vec::new();
        for k in 0..4 {
            ring.push((g.at(ends[k].0, ends[k].1), uv[k]));
            if n == 2 {
                let (mi, mj) = (
                    (ends[k].0 + ends[(k + 1) % 4].0) / 2,
                    (ends[k].1 + ends[(k + 1) % 4].1) / 2,
                );
                let m = g.at(mi, mj);
                if g.quad_beside[k] {
                    halves.push(m);
                } else {
                    let half = [
                        (uv[k][0] + uv[(k + 1) % 4][0]) / 2.0,
                        (uv[k][1] + uv[(k + 1) % 4][1]) / 2.0,
                    ];
                    halves.push(usize::MAX);
                    ring.push((m, half));
                    halves.push(usize::MAX);
                }
            } else {
                halves.push(usize::MAX);
            }
        }
        charts.push(Chart {
            surface,
            ring,
            middles: halves,
        });
    }
    Ok(charts)
}

/// The cage of `faces`, if they are a closed body of flat faces with
/// straight edges and no holes, walked anticlockwise from outside; and
/// the model's points behind its points.
fn cage_of(model: &Model, faces: &BTreeSet<FaceId>) -> Result<(Mesh, Vec<VertexId>), &'static str> {
    let mut index: BTreeMap<VertexId, usize> = BTreeMap::new();
    let mut ids = Vec::new();
    let mut mesh = Mesh::default();
    let mut directed: BTreeMap<(usize, usize), usize> = BTreeMap::new();
    for f in faces {
        let face = model.face(*f).ok_or(NOT_CLOSED)?;
        if face.plane().is_none() {
            return Err(NOT_FLAT);
        }
        if face.loops().count() > 1 {
            return Err(HOLED);
        }
        for side in face.sides() {
            let e = model.edge(side.edge).ok_or(NOT_CLOSED)?;
            if !matches!(e.curve, Curve::Line) {
                return Err(NOT_FLAT);
            }
        }
        let mut ring = Vec::new();
        for v in face.loops().next().into_iter().flatten() {
            let k = *index.entry(*v).or_insert_with(|| {
                ids.push(*v);
                mesh.pts.push(model.vertex(*v));
                mesh.pts.len() - 1
            });
            ring.push(k);
        }
        for i in 0..ring.len() {
            *directed
                .entry((ring[i], ring[(i + 1) % ring.len()]))
                .or_default() += 1;
        }
        mesh.faces.push(ring);
    }
    // Closed and walked one way: every edge once each way.
    let closed = directed
        .iter()
        .all(|((a, b), n)| *n == 1 && directed.get(&(*b, *a)) == Some(&1));
    if !closed || mesh.faces.len() < 4 {
        return Err(NOT_CLOSED);
    }
    // Outward: a positive volume.
    if volume6(&mesh) < 0.0 {
        for f in &mut mesh.faces {
            f.reverse();
        }
    }
    Ok((mesh, ids))
}

/// Six times the volume the cage's faces close round (each face fanned
/// from its first point, so a bent face counts too): negative when they
/// face in.
fn volume6(mesh: &Mesh) -> f64 {
    mesh.faces
        .iter()
        .map(|f| {
            (1..f.len() - 1)
                .map(|i| mesh.pts[f[0]].dot(mesh.pts[f[i]].cross(mesh.pts[f[i + 1]])))
                .sum::<f64>()
        })
        .sum()
}

/// A moved cage still makes a body: no edge shorter than the tolerance,
/// and it has not turned inside out.
fn cage_sound(cage: &Mesh, tol: f64) -> Result<(), &'static str> {
    let short = cage.faces.iter().any(|f| {
        (0..f.len()).any(|k| cage.pts[f[k]].distance(cage.pts[f[(k + 1) % f.len()]]) <= tol)
    });
    if short || volume6(cage) <= 6.0 * tol.powi(3) {
        return Err(COLLAPSED);
    }
    Ok(())
}

/// Whether `faces` are a cage Smooth takes: a closed body of flat faces
/// with straight edges and no holes. Cheap: nothing is smoothed.
pub fn cage_ok(model: &Model, faces: &BTreeSet<FaceId>) -> bool {
    cage_of(model, faces).is_ok()
}

/// The closed bodies with any of `faces` in them: what Smooth smooths
/// when only some of a body's faces are picked. `faces` as they are where
/// none is on a closed body.
pub fn bodies_of(model: &Model, faces: &BTreeSet<FaceId>) -> BTreeSet<FaceId> {
    let mut out: BTreeSet<FaceId> = BTreeSet::new();
    for shell in crate::solid::closed_shells(model) {
        if shell.iter().any(|f| faces.contains(f)) {
            out.extend(shell);
        }
    }
    if out.is_empty() { faces.clone() } else { out }
}

/// The cage `faces` make (a closed body of flat faces), as a mesh: what a
/// live Smooth keeps and lets its points be moved (brief 67 part 2).
pub fn cage_mesh(model: &Model, faces: &BTreeSet<FaceId>) -> Result<Mesh, &'static str> {
    Ok(cage_of(model, faces)?.0)
}

/// The smooth body of `cage` (its faces need not be flat: a point moved
/// bends them), as a model of its own with `model`'s tolerance.
pub fn smooth_body(model: &Model, cage: &Mesh) -> Result<Model, &'static str> {
    let tol = model.tol();
    cage_sound(cage, tol.dist)?;
    let charts = smooth_mesh(cage, tol.dist * 0.1)?;
    let s = charts_model(&charts, &tol)?;
    if !crate::boolean::is_solid(&s) {
        return Err(FAILED);
    }
    Ok(s)
}

/// `model` with the smooth body of `cage` joined in, and its faces.
pub fn with_smooth(model: &Model, cage: &Mesh) -> Result<(Model, BTreeSet<FaceId>), &'static str> {
    let s = smooth_body(model, cage)?;
    let mut w = model.clone();
    let before: BTreeSet<FaceId> = w.faces().map(|(id, _)| id).collect();
    crate::boolean::join(&mut w, &s, &model.tol());
    let made = w
        .faces()
        .map(|(id, _)| id)
        .filter(|id| !before.contains(id))
        .collect();
    Ok((w, made))
}

/// Take the cage `faces` out of `model`, as Smooth does before the smooth
/// body goes in.
pub fn remove_cage(model: &mut Model, faces: &BTreeSet<FaceId>) {
    crate::thicken::remove_faces(model, faces);
}

/// Smooth / Subdivide: `faces` (a closed body of flat faces) give way to
/// the smooth surface of the cage they make. The model after, and the
/// new faces.
pub fn smooth(
    model: &Model,
    faces: &BTreeSet<FaceId>,
) -> Result<(Model, BTreeSet<FaceId>), &'static str> {
    let (cage, _) = cage_of(model, faces)?;
    let tol = model.tol();
    let s = smooth_body(model, &cage)?;
    let mut w = model.clone();
    let before: BTreeSet<FaceId> = w.faces().map(|(id, _)| id).collect();
    crate::thicken::remove_faces(&mut w, faces);
    crate::boolean::join(&mut w, &s, &tol);
    let made = w
        .faces()
        .map(|(id, _)| id)
        .filter(|id| !before.contains(id))
        .collect();
    Ok((w, made))
}

/// The charts as faces of a model of their own, sharing their corners and
/// sides.
fn charts_model(charts: &[Chart], tol: &prism_math::Tol) -> Result<Model, &'static str> {
    let mut s = Model::with_tol(*tol);
    let mut verts: BTreeMap<usize, VertexId> = BTreeMap::new();
    let mut edges: BTreeMap<(usize, usize, usize), EdgeId> = BTreeMap::new();
    for ch in charts {
        let sf = &ch.surface;
        let vs: Vec<VertexId> = ch
            .ring
            .iter()
            .map(|(k, [u, v])| {
                *verts
                    .entry(*k)
                    .or_insert_with(|| s.add_vertex(sf.eval(*u, *v)))
            })
            .collect();
        let mut es = Vec::new();
        let n = ch.ring.len();
        for k in 0..n {
            let ((a, p), (b, q)) = (ch.ring[k], ch.ring[(k + 1) % n]);
            let id = (a.min(b), ch.middles[k], a.max(b));
            let e = match edges.get(&id) {
                Some(e) => *e,
                None => {
                    // Along u where v stays, else along v.
                    let (d, fixed, t0, t1) = if p[1] == q[1] {
                        (0, p[1], p[0], q[0])
                    } else {
                        (1, p[0], p[1], q[1])
                    };
                    let line = sf.iso(d, fixed).ok_or(FAILED)?;
                    let part = line.between(t0.min(t1), t0.max(t1)).ok_or(FAILED)?;
                    let curve = if t1 < t0 { part.reversed() } else { part };
                    let e = s
                        .add_curve_edge(
                            vs[k],
                            vs[(k + 1) % n],
                            Curve::Spline(Spline::whole(curve)),
                            None,
                        )
                        .ok_or(FAILED)?;
                    // The faces meet smoothly: a soft seam.
                    s.set_soft(e, true, true);
                    edges.insert(id, e);
                    e
                }
            };
            es.push(e);
        }
        s.add_face(Face::with_edges(
            vs,
            vec![],
            Surface::Nurbs(Patch::whole(sf.clone())),
            vec![es],
        ));
    }
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn cube(size: f64) -> Mesh {
        let p = |x: f64, y: f64, z: f64| DVec3::new(x, y, z) * size;
        Mesh {
            pts: vec![
                p(0., 0., 0.),
                p(1., 0., 0.),
                p(1., 1., 0.),
                p(0., 1., 0.),
                p(0., 0., 1.),
                p(1., 0., 1.),
                p(1., 1., 1.),
                p(0., 1., 1.),
            ],
            faces: vec![
                vec![0, 3, 2, 1],
                vec![4, 5, 6, 7],
                vec![0, 1, 5, 4],
                vec![1, 2, 6, 5],
                vec![2, 3, 7, 6],
                vec![3, 0, 4, 7],
            ],
        }
    }

    /// The largest miss between the charts and the true smooth surface,
    /// at the limit points of the cage subdivided `levels` more times.
    fn miss(cage: &Mesh, charts: &[Chart], levels: usize) -> f64 {
        let step = subdivide(cage);
        let grids = first_grids(cage, &step);
        let mut mesh = step.mesh;
        let mut maps: Vec<Vec<usize>> = grids.iter().map(|g| g.v.clone()).collect();
        let mut sides: Vec<usize> = grids.iter().map(|g| g.s).collect();
        for _ in 0..levels {
            let st = subdivide(&mesh);
            for (v, s) in maps.iter_mut().zip(sides.iter_mut()) {
                let s2 = 2 * *s - 1;
                let at = |i: usize, j: usize| v[i * *s + j];
                let mut nv = vec![0; s2 * s2];
                for i in 0..s2 {
                    for j in 0..s2 {
                        let (a, b) = (i / 2, j / 2);
                        nv[i * s2 + j] = match (i % 2, j % 2) {
                            (0, 0) => st.vmap[at(a, b)],
                            (1, 0) => st.emap[&key(at(a, b), at(a + 1, b))],
                            (0, 1) => st.emap[&key(at(a, b), at(a, b + 1))],
                            _ => {
                                // The face point of the cell: the new point
                                // the two edge points of it share.
                                let e1 = st.emap[&key(at(a, b), at(a + 1, b))];
                                let e2 = st.emap[&key(at(a, b), at(a, b + 1))];
                                *st.mesh
                                    .faces
                                    .iter()
                                    .find(|f| f.contains(&e1) && f.contains(&e2))
                                    .map(|f| {
                                        f.iter()
                                            .find(|x| {
                                                **x != e1 && **x != e2 && **x != st.vmap[at(a, b)]
                                            })
                                            .unwrap()
                                    })
                                    .unwrap()
                            }
                        };
                    }
                }
                *v = nv;
                *s = s2;
            }
            mesh = st.mesh;
        }
        let pts = limit(&mesh);
        let mut worst: f64 = 0.0;
        for ((v, s), ch) in maps.iter().zip(&sides).zip(charts) {
            let k = (*s - 1) as f64;
            for i in 0..*s {
                for j in 0..*s {
                    let p = ch.surface.eval(i as f64 / k, j as f64 / k);
                    worst = worst.max(p.distance(pts[v[i * s + j]]));
                }
            }
        }
        worst
    }

    #[test]
    fn a_cube_cage_is_the_true_smooth_surface() {
        for size in [0.1, 1.0, 10.0] {
            let cage = cube(size);
            let charts = smooth_mesh(&cage, 1e-6).unwrap();
            let worst = miss(&cage, &charts, 4);
            eprintln!(
                "size {size}: {} charts, {:?} control points, miss {worst:e}",
                charts.len(),
                charts[0].surface.count()
            );
            assert!(worst < 1e-6, "{worst}");
        }
    }

    /// A prism on an n-sided ring: n-sided ends, four-sided sides.
    fn prism(n: usize) -> Mesh {
        let mut pts = Vec::new();
        for z in [0.0, 1.0] {
            for k in 0..n {
                let a = std::f64::consts::TAU * k as f64 / n as f64;
                pts.push(DVec3::new(a.cos(), a.sin(), z));
            }
        }
        let mut faces = vec![(0..n).rev().collect::<Vec<_>>(), (n..2 * n).collect()];
        for k in 0..n {
            let k1 = (k + 1) % n;
            faces.push(vec![k, k1, n + k1, n + k]);
        }
        Mesh { pts, faces }
    }

    #[test]
    fn other_sided_faces_are_the_true_smooth_surface_too() {
        for n in [3, 5, 6] {
            let cage = prism(n);
            let charts = smooth_mesh(&cage, 1e-6).unwrap();
            assert_eq!(charts.len(), 2 * n + n);
            let worst = miss(&cage, &charts, 3);
            assert!(worst < 1e-6, "{n}: {worst}");
        }
    }
}
