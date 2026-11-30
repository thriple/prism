//! Unfold (Shapes & Placement part 8): a part's faces laid out flat as a
//! sheet to cut, the way a box is opened into its net. Built directly in
//! the sheet (the ground, z = 0, outside up):
//!
//! - a flat face moves rigidly;
//! - a cylinder's or cone's wall unrolls exactly (8b): a cylinder's to
//!   (arc length round, height), a cone's to a sector about its apex;
//! - a face hangs from the face before it across a straight edge they
//!   share (a fold); faces joined only by a curved edge (a cylinder's round
//!   end) are separate pieces, laid out beside the first (owner,
//!   2026-11-30).
//!
//! Every edge comes out exact: a line stays a line, a circle round a
//! cylinder becomes a line, one round a cone an arc, an arc in a flat face
//! an arc. An edge that would not (an ellipse cut across a cylinder) is
//! refused with the reason.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use prism_geom::{Curve, Surface};
use prism_math::{DVec2, DVec3, Plane};
use prism_topo::{CurveId, EdgeId, Face, FaceId, Model, VertexId};

pub const NO_FACE: &str = "Click a face of the part to unfold from";
pub const NOT_FLAT: &str = "Only flat faces and the walls of cylinders and cones can be unfolded: spheres, tori and freeform faces do not lie flat";
pub const NOT_EXACT: &str = "An edge on a curved wall would not come out as a line or an arc in the sheet: cut the part there first";
pub const OVERLAP: &str = "Some pieces lie over each other in the sheet: unfold from another face, or cut the part apart first";

/// A part unfolded: the sheet (on the ground, outside up), how many folds
/// and pieces it has, and whether any faces in a piece lie over each other.
#[derive(Clone, Debug)]
pub struct Unfolded {
    pub sheet: Model,
    pub folds: usize,
    pub pieces: usize,
    pub overlaps: bool,
}

/// An edge in the sheet: its two points, and where its middle is.
type EdgeKey = (VertexId, VertexId, (i64, i64, i64));

/// How a face lies flat, before it is placed: a point of the face to its
/// place in the face's own flat frame.
#[derive(Clone, Copy, Debug)]
enum Flat {
    Plane {
        origin: DVec3,
        u: DVec3,
        v: DVec3,
    },
    Cylinder {
        origin: DVec3,
        axis: DVec3,
        e1: DVec3,
        radius: f64,
        sign: f64,
        /// The angle the face's own first point is at (angles are taken
        /// near it, so a face across the angle's seam unrolls in one).
        theta0: f64,
    },
    Cone {
        apex: DVec3,
        axis: DVec3,
        e1: DVec3,
        sin: f64,
        sign: f64,
        theta0: f64,
    },
}

impl Flat {
    fn of(model: &Model, f: &Face) -> Option<Flat> {
        // The angle round the axis of the face's middle: its points and the
        // middles of its edges, as directions from the axis, summed (a half
        // cylinder's middle is a quarter turn from both its sides).
        let angle = |o: DVec3, a: DVec3, e1: DVec3| {
            let mut sum = DVec3::ZERO;
            for side in f.loop_edges(0) {
                let Some(e) = model.edge(side.edge) else {
                    continue;
                };
                let (pa, pb) = (model.vertex(e.a), model.vertex(e.b));
                for p in [pa, e.curve.point(pa, pb, 0.5)] {
                    let d = p - o;
                    sum += (d - a * d.dot(a)).normalize_or_zero();
                }
            }
            sum.dot(a.cross(e1)).atan2(sum.dot(e1))
        };
        Some(match &f.surface {
            Surface::Plane(pl) => {
                let fr = pl.frame();
                // u × v must be the face's normal, so the outside looks up.
                let (u, v) = if fr.u.cross(fr.v).dot(pl.normal) > 0.0 {
                    (fr.u, fr.v)
                } else {
                    (fr.v, fr.u)
                };
                Flat::Plane {
                    origin: pl.origin,
                    u,
                    v,
                }
            }
            Surface::Cylinder(c) => {
                let e1 = c.axis.any_orthonormal_vector();
                Flat::Cylinder {
                    origin: c.origin,
                    axis: c.axis,
                    e1,
                    radius: c.radius,
                    sign: if c.outward { 1.0 } else { -1.0 },
                    theta0: angle(c.origin, c.axis, e1),
                }
            }
            Surface::Cone(c) => {
                let e1 = c.axis.any_orthonormal_vector();
                Flat::Cone {
                    apex: c.apex,
                    axis: c.axis,
                    e1,
                    sin: c.half_angle.sin(),
                    sign: if c.outward { 1.0 } else { -1.0 },
                    theta0: angle(c.apex, c.axis, e1),
                }
            }
            _ => return None,
        })
    }

    /// Where `p` (on the face) is in the face's flat frame.
    fn at(&self, p: DVec3) -> DVec2 {
        let near = |theta: f64, theta0: f64| {
            let d = (theta - theta0 + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU)
                - std::f64::consts::PI;
            theta0 + d
        };
        match *self {
            Flat::Plane { origin, u, v } => DVec2::new((p - origin).dot(u), (p - origin).dot(v)),
            Flat::Cylinder {
                origin,
                axis,
                e1,
                radius,
                sign,
                theta0,
            } => {
                let d = p - origin;
                let h = d.dot(axis);
                let r = d - axis * h;
                let t = near(r.dot(axis.cross(e1)).atan2(r.dot(e1)), theta0);
                DVec2::new(sign * radius * t, h)
            }
            Flat::Cone {
                apex,
                axis,
                e1,
                sin,
                sign,
                theta0,
            } => {
                let d = p - apex;
                let l = d.length();
                let r = d - axis * d.dot(axis);
                let t = near(r.dot(axis.cross(e1)).atan2(r.dot(e1)), theta0);
                let phi = -sign * t * sin;
                DVec2::new(l * phi.cos(), l * phi.sin())
            }
        }
    }
}

/// A turn and a move in the plane (no mirror).
#[derive(Clone, Copy, Debug)]
struct Place2 {
    cos: f64,
    sin: f64,
    by: DVec2,
}

impl Place2 {
    const NONE: Place2 = Place2 {
        cos: 1.0,
        sin: 0.0,
        by: DVec2::ZERO,
    };

    fn apply(&self, p: DVec2) -> DVec2 {
        DVec2::new(
            self.cos * p.x - self.sin * p.y,
            self.sin * p.x + self.cos * p.y,
        ) + self.by
    }

    /// The placement taking `a` to `pa` and `b` to `pb` (the same length).
    fn taking(a: DVec2, b: DVec2, pa: DVec2, pb: DVec2) -> Option<Place2> {
        let (d, e) = (b - a, pb - pa);
        if d.length() < 1e-15 || e.length() < 1e-15 {
            return None;
        }
        let ang = e.y.atan2(e.x) - d.y.atan2(d.x);
        let (sin, cos) = ang.sin_cos();
        let mut p = Place2 {
            cos,
            sin,
            by: DVec2::ZERO,
        };
        p.by = pa - p.apply(a);
        Some(p)
    }
}

/// Unfold the faces of `model` joined (edge to edge) to `root`. Faces are
/// reached breadth first from `root`, so each hangs from the nearest face
/// it shares a straight edge with; an edge that more than two faces share
/// is not crossed.
pub fn unfold(model: &Model, root: FaceId) -> Result<Unfolded, &'static str> {
    let face = model.face(root).ok_or(NO_FACE)?;
    Flat::of(model, face).ok_or(NOT_FLAT)?;
    let edge_faces = model.edge_faces();
    let other = |e: EdgeId, f: FaceId| -> Option<FaceId> {
        let fs = edge_faces.get(&e)?;
        (fs.len() == 2).then(|| if fs[0] == f { fs[1] } else { fs[0] })
    };
    // Every face joined to the root, and how each lies flat.
    let mut flat: BTreeMap<FaceId, Flat> = BTreeMap::new();
    let mut order: Vec<FaceId> = Vec::new();
    let mut queue = VecDeque::from([root]);
    while let Some(f) = queue.pop_front() {
        if flat.contains_key(&f) {
            continue;
        }
        let face = model.face(f).ok_or(NO_FACE)?;
        flat.insert(f, Flat::of(model, face).ok_or(NOT_FLAT)?);
        order.push(f);
        for side in face.sides() {
            if let Some(g) = other(side.edge, f)
                && !flat.contains_key(&g)
            {
                queue.push_back(g);
            }
        }
    }
    // Pieces: faces hung from one another across straight edges.
    let mut place: BTreeMap<FaceId, (usize, Place2)> = BTreeMap::new();
    let mut folds: BTreeSet<EdgeId> = BTreeSet::new();
    let mut pieces = 0;
    for &start in &order {
        if place.contains_key(&start) {
            continue;
        }
        let piece = pieces;
        pieces += 1;
        place.insert(start, (piece, Place2::NONE));
        let mut queue = VecDeque::from([start]);
        while let Some(f) = queue.pop_front() {
            let (_, at) = place[&f];
            let Some(face) = model.face(f) else { continue };
            for side in face.sides() {
                let Some(g) = other(side.edge, f) else {
                    continue;
                };
                if place.contains_key(&g) {
                    continue;
                }
                let Some(e) = model.edge(side.edge) else {
                    continue;
                };
                if !matches!(e.curve, Curve::Line) {
                    continue;
                }
                let (a, b) = (model.vertex(side.from), model.vertex(side.to));
                let (fa, fb) = (flat[&f], flat[&g]);
                let (pa, pb) = (at.apply(fa.at(a)), at.apply(fa.at(b)));
                let Some(pg) = Place2::taking(fb.at(a), fb.at(b), pa, pb) else {
                    continue;
                };
                place.insert(g, (piece, pg));
                folds.insert(side.edge);
                queue.push_back(g);
            }
        }
    }
    // Where a point of face f goes in its piece.
    let sheet_at = |f: FaceId, p: DVec3| place[&f].1.apply(flat[&f].at(p));
    // Pieces side by side: each moved to sit after the one before.
    let mut boxes = vec![(DVec2::INFINITY, DVec2::NEG_INFINITY); pieces];
    for &f in &order {
        let Some(face) = model.face(f) else { continue };
        for p in model.face_loop_points(face).iter().flatten() {
            let q = sheet_at(f, *p);
            let b = &mut boxes[place[&f].0];
            *b = (b.0.min(q), b.1.max(q));
        }
    }
    let biggest = boxes
        .iter()
        .map(|(lo, hi)| (*hi - *lo).max_element())
        .fold(0.0, f64::max);
    let gap = biggest * 0.1;
    let mut shift = vec![DVec2::ZERO; pieces];
    let mut x = boxes.first().map_or(0.0, |b| b.0.x);
    let y = boxes.first().map_or(0.0, |b| b.0.y);
    for (k, (lo, hi)) in boxes.iter().enumerate() {
        shift[k] = DVec2::new(x - lo.x, y - lo.y);
        x += hi.x - lo.x + gap;
    }
    let to_sheet = |f: FaceId, p: DVec3| {
        let q = sheet_at(f, p) + shift[place[&f].0];
        DVec3::new(q.x, q.y, 0.0)
    };

    // The sheet. Points that land on one another (along a fold) are one
    // point; so are edges.
    let tol = model.tol();
    let key = |p: DVec3| {
        let q = (p / (tol.dist * 0.5)).round();
        (q.x as i64, q.y as i64, q.z as i64)
    };
    let mut sheet = Model::new();
    sheet.set_tol(tol);
    let mut points: BTreeMap<(i64, i64, i64), VertexId> = BTreeMap::new();
    let mut edges: BTreeMap<EdgeKey, EdgeId> = BTreeMap::new();
    let mut curves: BTreeMap<CurveId, CurveId> = BTreeMap::new();
    let mut outlines: Vec<(usize, Vec<DVec3>)> = Vec::new();
    for &f in &order {
        let face = model.face(f).ok_or(NO_FACE)?;
        let mut vertex = |p: DVec3, sheet: &mut Model| {
            *points.entry(key(p)).or_insert_with(|| sheet.add_vertex(p))
        };
        let mut loops: Vec<Vec<VertexId>> = Vec::new();
        let mut loop_edges: Vec<Vec<EdgeId>> = Vec::new();
        let mut outline = Vec::new();
        for k in 0..face.loops().count() {
            let mut vs = Vec::new();
            let mut es = Vec::new();
            for side in face.loop_edges(k) {
                let e = model.edge(side.edge).ok_or(NO_FACE)?;
                let (pa, pb) = (model.vertex(e.a), model.vertex(e.b));
                let (qa, qb) = (to_sheet(f, pa), to_sheet(f, pb));
                let mid = to_sheet(f, e.curve.point(pa, pb, 0.5));
                let (va, vb) = (vertex(qa, &mut sheet), vertex(qb, &mut sheet));
                if k == 0 {
                    // Points along it, for the overlap test.
                    for i in 0..8 {
                        let t = f64::from(i) / 8.0;
                        let t = if e.a == side.from { t } else { 1.0 - t };
                        outline.push(to_sheet(f, e.curve.point(pa, pb, t)));
                    }
                }
                let id = (va.min(vb), va.max(vb), key(mid));
                let eid = match edges.get(&id) {
                    Some(x) => *x,
                    None => {
                        let at = |t: f64| to_sheet(f, e.curve.point(pa, pb, t));
                        let curve = flat_curve(&at, tol.dist).ok_or(NOT_EXACT)?;
                        let cid = e
                            .curve_id
                            .map(|c| *curves.entry(c).or_insert_with(|| sheet.new_curve_id()));
                        let x = sheet.add_curve_edge(va, vb, curve, cid).ok_or(NOT_EXACT)?;
                        edges.insert(id, x);
                        x
                    }
                };
                vs.push(if side.from == e.a { va } else { vb });
                es.push(eid);
            }
            loops.push(vs);
            loop_edges.push(es);
        }
        outlines.push((place[&f].0, outline));
        let outer = loops.remove(0);
        let ground = Surface::Plane(Plane::new(DVec3::ZERO, DVec3::Z));
        let mut out = Face::with_edges(outer, loops, ground, loop_edges);
        out.paint = face.paint;
        sheet.add_face(out);
    }
    Ok(Unfolded {
        sheet,
        folds: folds.len(),
        pieces,
        overlaps: overlapping(&outlines, tol.dist),
    })
}

/// The curve through `at(0)`..`at(1)` in the sheet: a line or an arc,
/// checked at points along it; None if it is neither.
fn flat_curve(at: &dyn Fn(f64) -> DVec3, tol: f64) -> Option<Curve> {
    let (a, b, m) = (at(0.0), at(1.0), at(0.5));
    let samples: Vec<DVec3> = (1..8).map(|i| at(f64::from(i) / 8.0)).collect();
    let chord = b - a;
    let off_line = |p: DVec3| {
        let t = if chord.length_squared() > 0.0 {
            ((p - a).dot(chord) / chord.length_squared()).clamp(0.0, 1.0)
        } else {
            0.0
        };
        p.distance(a + chord * t)
    };
    if samples.iter().all(|p| off_line(*p) <= tol) {
        return Some(Curve::Line);
    }
    // The circle through a, m and b (in the ground plane).
    let (p, q, r) = (a.truncate(), m.truncate(), b.truncate());
    let d = 2.0 * (p.x * (q.y - r.y) + q.x * (r.y - p.y) + r.x * (p.y - q.y));
    if d.abs() < 1e-18 {
        return None;
    }
    let sq = |v: DVec2| v.length_squared();
    let c = DVec2::new(
        (sq(p) * (q.y - r.y) + sq(q) * (r.y - p.y) + sq(r) * (p.y - q.y)) / d,
        (sq(p) * (r.x - q.x) + sq(q) * (p.x - r.x) + sq(r) * (q.x - p.x)) / d,
    );
    let radius = c.distance(p);
    if !samples
        .iter()
        .all(|s| (s.truncate().distance(c) - radius).abs() <= tol)
    {
        return None;
    }
    // Counter-clockwise about the axis from a, through the middle.
    let turn = (p - c).perp_dot(q - c);
    Some(Curve::Arc {
        centre: DVec3::new(c.x, c.y, 0.0),
        axis: if turn >= 0.0 { DVec3::Z } else { -DVec3::Z },
        radius,
    })
}

/// Whether any two outlines in one piece (in the ground plane) overlap: an
/// edge of one crosses an edge of the other, or one is inside the other.
fn overlapping(outlines: &[(usize, Vec<DVec3>)], tol: f64) -> bool {
    let flat: Vec<(usize, Vec<DVec2>)> = outlines
        .iter()
        .map(|(k, o)| (*k, o.iter().map(|p| p.truncate()).collect()))
        .collect();
    let inside = |p: DVec2, poly: &[DVec2]| {
        let mut c = false;
        for i in 0..poly.len() {
            let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
            if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x) {
                c = !c;
            }
        }
        c
    };
    let crosses = |a: DVec2, b: DVec2, c: DVec2, d: DVec2| {
        let o = |p: DVec2, q: DVec2, r: DVec2| (q - p).perp_dot(r - p);
        let (d1, d2, d3, d4) = (o(c, d, a), o(c, d, b), o(a, b, c), o(a, b, d));
        let s = tol * ((b - a).length() + (d - c).length());
        ((d1 > s && d2 < -s) || (d1 < -s && d2 > s)) && ((d3 > s && d4 < -s) || (d3 < -s && d4 > s))
    };
    let mid = |poly: &[DVec2]| poly.iter().copied().sum::<DVec2>() / poly.len().max(1) as f64;
    for i in 0..flat.len() {
        for j in i + 1..flat.len() {
            let ((ki, p), (kj, q)) = (&flat[i], &flat[j]);
            if ki != kj || p.is_empty() || q.is_empty() {
                continue;
            }
            for k in 0..p.len() {
                let (a, b) = (p[k], p[(k + 1) % p.len()]);
                for m in 0..q.len() {
                    if crosses(a, b, q[m], q[(m + 1) % q.len()]) {
                        return true;
                    }
                }
            }
            if inside(mid(p), q) || inside(mid(q), p) {
                return true;
            }
        }
    }
    false
}
