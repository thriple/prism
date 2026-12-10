//! Sweep and Patch (Freeform NURBS part 5).
//!
//! - **Sweep** of two open curves: the profile (the curve the path starts
//!   on) is carried along the path, turning with it as a pipe's circle
//!   does. Along a straight path that is a slide, and exact.
//! - **Sweep** of a closed curve along an open one (a pipe): the closed
//!   curve is carried along the path, turning with it and never twisting
//!   about it (rotation-minimising frames), and the kernel skins a surface
//!   through the copies. It passes through every copy; between them it is
//!   fitted, not exact.
//! - **Patch**: the surface inside a ring of curves, exact along it,
//!   filled as the Loft tool fills a ring (its corners are where it turns
//!   sharply).

use std::collections::{BTreeMap, BTreeSet};

use prism_geom::{Nurbs, NurbsSurface};
use prism_math::{DAffine3, DMat3, DVec3};
use prism_topo::{EdgeId, FaceId, Model, VertexId};

use crate::loft::{DEGENERATE, Section, lay, middle, sections};
use crate::sides;

pub const TWO_FOR_SWEEP: &str =
    "Select two curves to sweep: a profile and a path (lines and arcs count as curves).";
pub const BOTH_CLOSED: &str = "Two closed curves cannot be swept. One must be open (the path).";
pub const FOUR_FOR_PATCH: &str = "Select curves joined end to end in one ring to patch.";
pub const BAD_SCALE: &str = "The end scale must be more than zero and at most 100.";
pub const STRAIGHT_UP: &str =
    "The path runs straight up somewhere, so an upright profile has no level to keep there.";

/// How the profile changes along the path (brief 66 part 5). The plain
/// shape (no twist, end scale 1, turning with the path) is the sweep as
/// it always was.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Shape {
    /// Turned about the path by this much (radians) by its end, in
    /// proportion along it.
    pub twist: f64,
    /// Its size at the end (1 is unchanged), in proportion along it,
    /// about the path.
    pub scale: f64,
    /// Kept upright: its up stays as near the blue axis as the path
    /// allows, instead of turning with the path's bends.
    pub upright: bool,
    /// A pipe's open flat ends closed by faces.
    #[serde(default)]
    pub caps: bool,
}

impl Default for Shape {
    fn default() -> Self {
        Shape {
            twist: 0.0,
            scale: 1.0,
            upright: false,
            caps: false,
        }
    }
}

impl Shape {
    /// The sweep as it always was.
    pub fn is_plain(&self) -> bool {
        *self == Shape::default()
    }
}

/// The values of a curve's parameter where the edges on it have vertices,
/// with its two ends, in order.
fn cuts(model: &Model, c: &Nurbs, edges: &[EdgeId]) -> Vec<f64> {
    let (lo, hi) = c.domain();
    let tol = model.tol().dist * 10.0;
    let mut out = vec![lo, hi];
    for e in edges {
        let Some(x) = model.edge(*e) else { continue };
        for p in [model.vertex(x.a), model.vertex(x.b)] {
            let t = c.closest(p, lo, hi);
            if c.eval(t).distance(p) <= tol
                && !out.iter().any(|k| (k - t).abs() <= (hi - lo) * 1e-9)
            {
                out.push(t);
            }
        }
    }
    out.sort_by(f64::total_cmp);
    out
}

fn ends(c: &Nurbs) -> (DVec3, DVec3) {
    let (a, b) = c.domain();
    (c.eval(a), c.eval(b))
}

/// `a` slid along `b` (from `b`'s start), keeping its direction: u along
/// `a`, v along `b`.
fn slid(a: &Nurbs, b: &Nurbs) -> Option<NurbsSurface> {
    let from = ends(b).0;
    let (na, nb) = (a.points().len(), b.points().len());
    let mut points = Vec::with_capacity(na * nb);
    let mut weights = Vec::with_capacity(na * nb);
    for i in 0..na {
        for j in 0..nb {
            points.push(a.points()[i] + b.points()[j] - from);
            weights.push(a.weights()[i] * b.weights()[j]);
        }
    }
    NurbsSurface::new(
        [a.degree(), b.degree()],
        [a.knots().to_vec(), b.knots().to_vec()],
        [na, nb],
        points,
        weights,
        [a.is_periodic(), b.is_periodic()],
    )
}

/// Copies of `profile` carried along `path`, turning with it and not
/// twisting about it (or kept upright), twisted and scaled as `shape`
/// says; the first is the profile itself. The second value is each
/// copy's share of the way along.
fn carried(
    profile: &Nurbs,
    path: &Nurbs,
    shape: &Shape,
) -> Result<(Vec<Nurbs>, Vec<f64>), &'static str> {
    let (moves, params) = frames(path, shape)?;
    let copies = moves
        .iter()
        .enumerate()
        .map(|(k, m)| {
            if k == 0 {
                // No turn, twist or scale yet: the profile itself.
                profile.clone()
            } else {
                profile.transformed(m)
            }
        })
        .collect();
    Ok((copies, params))
}

/// The moves that carry something at `path`'s start along it, turning
/// with it (or kept upright), twisted and scaled as `shape` says (the
/// first is no move), and each one's share of the way along.
fn frames(path: &Nurbs, shape: &Shape) -> Result<(Vec<DAffine3>, Vec<f64>), &'static str> {
    let (lo, hi) = path.domain();
    // Enough copies that a twist turns no more than 15 degrees between two.
    let turns = (shape.twist.abs().to_degrees() / 15.0).ceil() as usize;
    let n = (path.steps(lo, hi) / 4).clamp(4, 48).max(turns).min(96);
    let at = |k: usize| lo + (hi - lo) * k as f64 / n as f64;
    let frame = |k: usize| {
        let (x, d) = path.eval_d(at(k));
        Some((x, d.try_normalize()?))
    };
    // The path's points, directions and the side direction of each frame.
    let (x0, t0) = frame(0).ok_or(DEGENERATE)?;
    let mut xs = vec![x0];
    let mut ts = vec![t0];
    let mut rs = Vec::new();
    if shape.upright {
        // Up is the blue axis as seen square to the path.
        for k in 1..=n {
            let (x1, t1) = frame(k).ok_or(DEGENERATE)?;
            xs.push(x1);
            ts.push(t1);
        }
        for t in &ts {
            let up = DVec3::Z - *t * t.z;
            if up.length() < prism_math::tol::PARALLEL_MAX {
                return Err(STRAIGHT_UP);
            }
            rs.push(up.normalize().cross(*t));
        }
    } else {
        // Any direction square to the path's start.
        let seed = if t0.x.abs() < 0.9 { DVec3::X } else { DVec3::Y };
        let r0 = (seed - t0 * seed.dot(t0)).normalize();
        rs.push(r0);
        let (mut x, mut t, mut r) = (x0, t0, r0);
        for k in 1..=n {
            let (x1, t1) = frame(k).ok_or(DEGENERATE)?;
            // The double reflection step (Wang, Jüttler, Zheng and Liu).
            let v1 = x1 - x;
            let c1 = v1.length_squared();
            if c1 <= 0.0 {
                return Err(DEGENERATE);
            }
            let rl = r - v1 * (2.0 / c1 * v1.dot(r));
            let tl = t - v1 * (2.0 / c1 * v1.dot(t));
            let v2 = t1 - tl;
            let c2 = v2.length_squared();
            let r1 = if c2 > 0.0 {
                rl - v2 * (2.0 / c2 * v2.dot(rl))
            } else {
                rl
            };
            let r1 = (r1 - t1 * r1.dot(t1)).normalize();
            xs.push(x1);
            ts.push(t1);
            rs.push(r1);
            (x, t, r) = (x1, t1, r1);
        }
    }
    let mut params = vec![0.0];
    let mut length = 0.0;
    for w in xs.windows(2) {
        let step = w[0].distance(w[1]);
        if step <= 0.0 {
            return Err(DEGENERATE);
        }
        length += step;
        params.push(length);
    }
    for p in &mut params {
        *p /= length;
    }
    let base = DMat3::from_cols(t0, rs[0], t0.cross(rs[0]));
    let mut moves = Vec::with_capacity(n + 1);
    for k in 0..=n {
        let (x1, t1, r1, s) = (xs[k], ts[k], rs[k], params[k]);
        if k == 0 {
            moves.push(DAffine3::IDENTITY);
            continue;
        }
        let turn = DMat3::from_cols(t1, r1, t1.cross(r1)) * base.transpose();
        let twist = DMat3::from_axis_angle(t1, shape.twist * s);
        let size = 1.0 + (shape.scale - 1.0) * s;
        moves.push(
            DAffine3::from_translation(x1)
                * DAffine3::from_mat3(twist * turn * size)
                * DAffine3::from_translation(-x0),
        );
    }
    Ok((moves, params))
}

/// Of two open curves, which is the profile and which the path (turned
/// to start at the profile): the path starts on the profile (its nearer
/// end is the closer to it). When both touch the other (they meet end to
/// end), the profile is the flat curve whose plane the other leaves most
/// squarely (a line has no plane of its own), then the shorter.
fn profile_and_path<'a>(a: &'a Section, b: &'a Section) -> (&'a Section, Nurbs) {
    let gap = |profile: &Nurbs, path: &Nurbs| {
        let (lo, hi) = profile.domain();
        let (p0, p1) = ends(path);
        let d0 = profile.eval(profile.closest(p0, lo, hi)).distance(p0);
        let d1 = profile.eval(profile.closest(p1, lo, hi)).distance(p1);
        (d0.min(d1), d1 < d0)
    };
    let size = |c: &Nurbs| {
        c.points()
            .windows(2)
            .map(|w| w[0].distance(w[1]))
            .sum::<f64>()
    };
    let (ga, flip_b) = gap(&a.curve, &b.curve);
    let (gb, flip_a) = gap(&b.curve, &a.curve);
    let scale = size(&a.curve)
        .max(size(&b.curve))
        .max(prism_math::tol::NONZERO);
    // How squarely `other` leaves `profile`'s plane where it starts.
    let square = |profile: &Nurbs, other: &Nurbs| {
        let Some(plane) = profile.plane(scale * 1e-9) else {
            return 0.0;
        };
        if straight(profile) {
            return 0.0;
        }
        let (lo, hi) = other.domain();
        let (p0, p1) = ends(other);
        let (plo, phi) = profile.domain();
        let near = |p: DVec3| profile.eval(profile.closest(p, plo, phi)).distance(p);
        let t = if near(p1) < near(p0) { hi } else { lo };
        other
            .eval_d(t)
            .1
            .normalize_or_zero()
            .dot(plane.normal)
            .abs()
    };
    let a_is_profile = if (ga - gb).abs() <= scale * 1e-9 {
        let (sa, sb) = (square(&a.curve, &b.curve), square(&b.curve, &a.curve));
        if (sa - sb).abs() > 1e-9 {
            sa > sb
        } else {
            size(&a.curve) <= size(&b.curve)
        }
    } else {
        ga < gb
    };
    let turned = |c: &Nurbs, flip: bool| if flip { c.reversed() } else { c.clone() };
    if a_is_profile {
        (a, turned(&b.curve, flip_b))
    } else {
        (b, turned(&a.curve, flip_a))
    }
}

/// Whether a curve is a straight line (all its control points on one).
fn straight(c: &Nurbs) -> bool {
    let pts = c.points();
    let (p0, p1) = (pts[0], pts[pts.len() - 1]);
    let d = p1 - p0;
    let len = d.length();
    len > 0.0
        && pts
            .iter()
            .all(|p| (*p - p0).cross(d).length() <= len * len * 1e-12)
}

/// The model with the two selected curves swept, and the faces made; or
/// why not.
pub fn swept(
    model: &Model,
    edges: &BTreeSet<EdgeId>,
) -> Result<(Model, Vec<FaceId>), &'static str> {
    swept_shaped(model, edges, &Shape::default())
}

/// [`swept`], the profile changing along the path as `shape` says.
pub fn swept_shaped(
    model: &Model,
    edges: &BTreeSet<EdgeId>,
    shape: &Shape,
) -> Result<(Model, Vec<FaceId>), &'static str> {
    if !(shape.scale > 0.0 && shape.scale <= 100.0) || !shape.twist.is_finite() {
        return Err(BAD_SCALE);
    }
    let list = sections(model, edges);
    let [a, b] = list.as_slice() else {
        return Err(TWO_FOR_SWEEP);
    };
    let mut w = model.clone();
    let faces = match (a.curve.is_closed(), b.curve.is_closed()) {
        (true, true) => return Err(BOTH_CLOSED),
        (false, false) => {
            let (profile, path) = profile_and_path(a, b);
            // Caps only close a pipe; an open profile's ends are not flat.
            let bare = Shape {
                caps: false,
                ..*shape
            };
            let upright = Shape {
                upright: true,
                ..Shape::default()
            };
            if straight(&path) && (bare.is_plain() || bare == upright) {
                // Along a straight path, sliding is turning: exact.
                let surface = slid(&profile.curve, &path).ok_or(DEGENERATE)?;
                let path_edges = if std::ptr::eq(profile, a) {
                    &b.edges
                } else {
                    &a.edges
                };
                let mut rows: Vec<(f64, Vec<EdgeId>)> = cuts(model, &path, path_edges)
                    .into_iter()
                    .map(|v| (v, Vec::new()))
                    .collect();
                rows[0].1 = profile.edges.clone();
                lay(&mut w, surface, &rows, false)?
            } else {
                // Along a curved path the profile turns with it, as a
                // pipe's circle does.
                let (copies, params) = carried(&profile.curve, &path, &bare)?;
                let surface = prism_kernel::kernel().skin(&copies, &params)?;
                let rows = vec![(0.0, profile.edges.clone()), (1.0, Vec::new())];
                lay(&mut w, surface, &rows, false)?
            }
        }
        (pa, _) => {
            let (profile, path): (&Section, &Section) = if pa { (a, b) } else { (b, a) };
            let (copies, params) = carried(&profile.curve, &path.curve, shape)?;
            let surface = prism_kernel::kernel().skin(&copies, &params)?;
            // A pipe faces away from its middle.
            let [(u0, _), (v0, _)] = surface.domain();
            let p = surface.eval(u0, v0);
            let flipped = surface.normal(u0, v0).dot(p - middle(&profile.curve)) < 0.0;
            let rows = vec![(0.0, profile.edges.clone()), (1.0, Vec::new())];
            let mut faces = lay(&mut w, surface, &rows, flipped)?;
            if shape.caps {
                let caps = crate::loft::cap(&mut w, &faces)?;
                faces.extend(caps);
            }
            faces
        }
    };
    Ok((w, faces))
}

/// Sweep the two selected curves ([`swept`]). The model is left alone when
/// refused.
pub fn sweep(model: &mut Model, edges: &BTreeSet<EdgeId>) -> Result<Vec<FaceId>, &'static str> {
    sweep_shaped(model, edges, &Shape::default())
}

/// [`sweep`] with a [`Shape`].
pub fn sweep_shaped(
    model: &mut Model,
    edges: &BTreeSet<EdgeId>,
    shape: &Shape,
) -> Result<Vec<FaceId>, &'static str> {
    let (w, faces) = swept_shaped(model, edges, shape)?;
    *model = w;
    Ok(faces)
}

/// The model with the ring of selected curves patched, and the faces made;
/// or why not. The ring is split into sides where it turns a corner (as
/// sharp as the Loft tool's sides break at, [`sides::TURN_DEG`]), so a
/// side may be drawn in pieces; a ring with fewer than three corners is
/// split where its curves meet. It is filled as the Loft tool fills a
/// ring: four sides make one Coons patch, three or five or more are split
/// from a centre into four-sided patches, smooth across.
pub fn patched(
    model: &Model,
    edges: &BTreeSet<EdgeId>,
) -> Result<(Model, Vec<FaceId>), &'static str> {
    let ring = ring_sides(model, edges).ok_or(FOUR_FOR_PATCH)?;
    sides::made_from(model, &ring, sides::Preset::default(), &[], &[])
}

/// The selected edges in order round the one ring they make, cut into
/// sides at its corners; None if they do not make one ring.
fn ring_sides(model: &Model, edges: &BTreeSet<EdgeId>) -> Option<Vec<Vec<EdgeId>>> {
    let mut at: BTreeMap<VertexId, Vec<EdgeId>> = BTreeMap::new();
    for e in edges {
        let x = model.edge(*e)?;
        at.entry(x.a).or_default().push(*e);
        at.entry(x.b).or_default().push(*e);
    }
    if at.values().any(|v| v.len() != 2) {
        return None;
    }
    // Round the ring: each edge, and the vertex it runs on to.
    let first = *edges.iter().next()?;
    let mut order = vec![first];
    let mut joints = Vec::new();
    let mut v = model.edge(first)?.b;
    loop {
        joints.push(v);
        let last = order[order.len() - 1];
        let next = *at.get(&v)?.iter().find(|k| **k != last)?;
        if next == first {
            break;
        }
        order.push(next);
        v = model.edge(next)?.other(v);
    }
    let n = order.len();
    if n != edges.len() {
        return None;
    }
    // Joint i is where edge i meets edge i + 1.
    let max = sides::TURN_DEG.to_radians();
    let turn = |i: usize| {
        let arrive = -sides::leaving(model, order[i], joints[i])?;
        let leave = sides::leaving(model, order[(i + 1) % n], joints[i])?;
        Some(arrive.angle_between(leave))
    };
    let mut corners: Vec<usize> = (0..n)
        .filter(|i| turn(*i).is_some_and(|t| t >= max))
        .collect();
    if corners.len() < 3 {
        corners = (0..n)
            .filter(|i| !sides::same_curve(model, order[*i], order[(i + 1) % n]))
            .collect();
    }
    if corners.is_empty() {
        return None;
    }
    let k = corners.len();
    Some(
        (0..k)
            .map(|c| {
                let (from, to) = (corners[c] + 1, corners[(c + 1) % k] + 1);
                let count = match (to + n - from) % n {
                    0 => n,
                    m => m,
                };
                (0..count).map(|j| order[(from + j) % n]).collect()
            })
            .collect(),
    )
}

/// Patch the ring of selected curves ([`patched`]). The model is left
/// alone when refused.
pub fn patch(model: &mut Model, edges: &BTreeSet<EdgeId>) -> Result<Vec<FaceId>, &'static str> {
    let (w, faces) = patched(model, edges)?;
    *model = w;
    Ok(faces)
}

pub const FACE_AND_PATH: &str =
    "Select one curved face and one path (a curve, line or arc) to sweep it into a solid.";
pub const FACE_KIND: &str =
    "Only a freeform face can be swept into a solid yet; a flat face is pulled with Push/Pull.";
pub const FACE_ALONG: &str =
    "The path runs along the face where it starts, so the face would sweep flat.";
pub const FACE_SOLID: &str = "The face swept along this path does not close a solid.";

/// The solid a freeform face sweeps (brief 66 part 6): the face carried
/// along the path (from the path's start, turning, twisting and scaling as
/// a sweep does), its copy at the end and the sides its edges sweep,
/// closed and facing out. A straight path with no twist or scale makes an
/// exact extrusion; otherwise the sides are fitted through the edges'
/// copies, as a pipe is. The face is replaced by the solid (on a solid,
/// by its sides and end, as Push/Pull of a freeform face does).
pub fn face_swept(
    model: &Model,
    faces: &BTreeSet<FaceId>,
    edges: &BTreeSet<EdgeId>,
    shape: &Shape,
) -> Result<(Model, Vec<FaceId>), &'static str> {
    if !(shape.scale > 0.0 && shape.scale <= 100.0) || !shape.twist.is_finite() {
        return Err(BAD_SCALE);
    }
    let [face] = faces.iter().copied().collect::<Vec<_>>()[..] else {
        return Err(FACE_AND_PATH);
    };
    let f = model.face(face).ok_or(FACE_AND_PATH)?;
    // The face's own edges selected with it are not the path.
    let own: BTreeSet<EdgeId> = f.edge_ids().collect();
    let edges: BTreeSet<EdgeId> = edges.difference(&own).copied().collect();
    let list = sections(model, &edges);
    let [path] = list.as_slice() else {
        return Err(FACE_AND_PATH);
    };
    if path.curve.is_closed() {
        return Err(FACE_AND_PATH);
    }
    let patch = f.surface.patch().ok_or(FACE_KIND)?.clone();
    // The path runs from its end nearer the face.
    let pts: Vec<DVec3> = f.loops().flatten().map(|v| model.vertex(*v)).collect();
    let centre = pts.iter().sum::<DVec3>() / pts.len().max(1) as f64;
    let (p0, p1) = ends(&path.curve);
    let path = if p1.distance(centre) < p0.distance(centre) {
        path.curve.reversed()
    } else {
        path.curve.clone()
    };
    let (lo, _) = path.domain();
    let t0 = path.eval_d(lo).1.try_normalize().ok_or(DEGENERATE)?;
    let n = patch.normal_at(patch.project(centre));
    // Out: the face's normal side leads.
    let lead = t0.dot(n);
    if lead.abs() < 0.05 {
        return Err(FACE_ALONG);
    }
    let out = lead > 0.0;
    let bare = Shape {
        caps: false,
        ..*shape
    };
    let exact = straight(&path)
        && (bare.is_plain()
            || bare
                == Shape {
                    upright: true,
                    ..Shape::default()
                });
    let (moves, params) = if exact {
        let (a, b) = ends(&path);
        (
            vec![DAffine3::IDENTITY, DAffine3::from_translation(b - a)],
            vec![0.0, 1.0],
        )
    } else {
        frames(&path, &bare)?
    };
    let end = *moves.last().ok_or(DEGENERATE)?;
    let eps = model.tol().dist * 0.1;

    let mut s = Model::with_tol(model.tol());
    let mut low: BTreeMap<VertexId, VertexId> = BTreeMap::new();
    let mut up: BTreeMap<VertexId, VertexId> = BTreeMap::new();
    for v in f.loops().flatten() {
        if !low.contains_key(v) {
            let p = model.vertex(*v);
            low.insert(*v, s.add_vertex(p));
            up.insert(*v, s.add_vertex(end.transform_point3(p)));
        }
    }
    let mut rise: BTreeMap<VertexId, EdgeId> = BTreeMap::new();
    let mut bottom_of: BTreeMap<EdgeId, EdgeId> = BTreeMap::new();
    let mut top_of: BTreeMap<EdgeId, EdgeId> = BTreeMap::new();
    for side in f.sides() {
        if bottom_of.contains_key(&side.edge) {
            continue;
        }
        let e = model.edge(side.edge).ok_or(DEGENERATE)?;
        let c = sides::piece(model, side.edge, e.a)?;
        // u along the edge from a to b, v along the path.
        let surface = if exact {
            NurbsSurface::extrusion(&c, end.translation).ok_or(DEGENERATE)?
        } else {
            let copies: Vec<Nurbs> = moves.iter().map(|m| c.transformed(m)).collect();
            prism_kernel::kernel().skin(&copies, &params)?
        };
        let [(u0, u1), _] = surface.domain();
        for (v, u) in [(e.a, u0), (e.b, u1)] {
            if rise.contains_key(&v) {
                continue;
            }
            let r = if exact {
                s.add_edge(low[&v], up[&v])
            } else {
                let path_of = surface.iso(1, u).ok_or(DEGENERATE)?;
                s.add_curve_edge(
                    low[&v],
                    up[&v],
                    prism_geom::Curve::Spline(prism_geom::Spline::whole(path_of)),
                    None,
                )
            };
            rise.insert(v, r.ok_or(DEGENERATE)?);
        }
        let top_curve = e.curve.transformed(&end).unwrap_or_else(|| {
            prism_geom::Curve::Spline(prism_geom::Spline::whole(c.transformed(&end)))
        });
        let b = s
            .add_curve_edge(low[&e.a], low[&e.b], e.curve.clone(), None)
            .ok_or(DEGENERATE)?;
        let t = s
            .add_curve_edge(up[&e.a], up[&e.b], top_curve, None)
            .ok_or(DEGENERATE)?;
        bottom_of.insert(side.edge, b);
        top_of.insert(side.edge, t);
        // As Push/Pull's slab: walked the way the face walks it, the face is
        // on its left and the side faces right, out of the solid.
        let flip = (side.from == e.a) != out;
        let wall = prism_geom::Patch {
            flipped: flip,
            ..prism_geom::Patch::whole(surface)
        };
        let (va, vb, ua, ub) = (low[&e.a], low[&e.b], up[&e.a], up[&e.b]);
        let (ra, rb) = (rise[&e.a], rise[&e.b]);
        let (loop_v, loop_e) = if flip {
            (vec![va, ua, ub, vb], vec![ra, t, rb, b])
        } else {
            (vec![va, vb, ub, ua], vec![b, rb, t, ra])
        };
        s.add_face(prism_topo::Face::with_edges(
            loop_v,
            vec![],
            crate::thicken::flat(&wall, eps).unwrap_or(prism_geom::Surface::Nurbs(wall)),
            vec![loop_e],
        ));
    }
    let copy = |map: &BTreeMap<VertexId, VertexId>,
                edges: &BTreeMap<EdgeId, EdgeId>,
                surface: prism_geom::Surface| {
        let mut vs: Vec<Vec<VertexId>> = f
            .loops()
            .map(|l| l.iter().map(|v| map[v]).collect())
            .collect();
        let es: Vec<Vec<EdgeId>> = (0..vs.len())
            .map(|k| f.loop_edges(k).map(|x| edges[&x.edge]).collect())
            .collect();
        let outer = vs.remove(0);
        prism_topo::Face::with_edges(outer, vs, surface, es)
    };
    let mut bottom = copy(&low, &bottom_of, f.surface.clone());
    let mut lid = copy(
        &up,
        &top_of,
        prism_geom::Surface::Nurbs(patch.transformed(&end)),
    );
    if out {
        bottom.reverse();
    } else {
        lid.reverse();
    }
    let base = s.add_face(bottom);
    s.add_face(lid);
    if !crate::boolean::is_solid(&s) {
        return Err(FACE_SOLID);
    }
    // As Push/Pull of a freeform face: a lone face becomes the solid; on
    // a solid, the face gives way to the new sides and end.
    let mut w = model.clone();
    let on_solid = crate::solid::closed_shells(model)
        .iter()
        .any(|sh| sh.contains(&face));
    if on_solid {
        s.remove_face(base);
        if !out {
            let all: BTreeSet<FaceId> = s.faces().map(|(id, _)| id).collect();
            crate::health::reverse(&mut s, &all);
        }
    }
    let before: BTreeSet<FaceId> = w.faces().map(|(id, _)| id).collect();
    let tol = model.tol();
    crate::thicken::remove_faces(&mut w, &[face].into());
    crate::boolean::join(&mut w, &s, &tol);
    let made = w
        .faces()
        .map(|(id, _)| id)
        .filter(|id| !before.contains(id))
        .collect();
    Ok((w, made))
}
