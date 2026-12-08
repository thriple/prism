//! Offset of a planar face: every loop (the outline and its holes) moves the
//! same distance into the face (positive) or out of it (negative), with
//! mitred corners.
//!
//! The offset goes as far as it is asked, even past where edges meet or turn
//! round: the new lines cross the old ones and each other, sticky geometry
//! splits them there, and tidying up is the user's job (as when an offset
//! is taken too far in SketchUp). The only limits are what cannot be built:
//! a corner with no mitre, a spline, an arc that would shrink to nothing.

use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::{PI, TAU};

use prism_geom::{Curve, circle_circle, circle_line};
use prism_math::predicates::{Inside, point_in_polygon};
use prism_math::{DVec2, DVec3};
use prism_topo::{EdgeId, FaceId, Model, VertexId};

use crate::{add_arc, add_segment};

/// The 2D frame of a face: the outline winds counter-clockwise in it.
struct Flat {
    origin: DVec3,
    u: DVec3,
    v: DVec3,
}

impl Flat {
    fn new(origin: DVec3, n: DVec3) -> Self {
        let helper = if n.x.abs() < 0.9 { DVec3::X } else { DVec3::Y };
        let u = n.cross(helper).normalize();
        let v = n.cross(u);
        Self { origin, u, v }
    }

    fn to_2d(&self, p: DVec3) -> DVec2 {
        let d = p - self.origin;
        DVec2::new(d.dot(self.u), d.dot(self.v))
    }

    fn to_3d(&self, p: DVec2) -> DVec3 {
        self.origin + self.u * p.x + self.v * p.y
    }
}

/// The face's loops in 2D (outline first) and its frame. Every loop has
/// the face on its left.
fn flat_loops(model: &Model, face: FaceId) -> Option<(Flat, Vec<Vec<DVec2>>)> {
    let f = model.face(face)?;
    let n = f.plane()?.normal;
    let origin = model.vertex(*f.outer.first()?);
    let flat = Flat::new(origin, n);
    let loops = f
        .loops()
        .map(|l| l.iter().map(|v| flat.to_2d(model.vertex(*v))).collect())
        .collect();
    Some((flat, loops))
}

/// One loop moved `d` to its left, with mitred corners. Points where the
/// loop doubles straight back have no mitre: None.
fn offset_loop(l: &[DVec2], d: f64) -> Option<Vec<DVec2>> {
    let n = l.len();
    let left = |a: DVec2, b: DVec2| {
        let t = (b - a).normalize();
        DVec2::new(-t.y, t.x)
    };
    (0..n)
        .map(|i| {
            let (p0, p, p1) = (l[(i + n - 1) % n], l[i], l[(i + 1) % n]);
            let (n0, n1) = (left(p0, p), left(p, p1));
            let k = 1.0 + n0.dot(n1);
            (k > 1e-9).then(|| p + (n0 + n1) * (d / k))
        })
        .collect()
}

/// The loops of `face` offset by `distance` (positive into the face), in
/// 3D, outline first, and the distance used, which is `distance`. None if
/// a corner has no mitre (an edge doubles straight back).
pub fn offset_loops(model: &Model, face: FaceId, distance: f64) -> Option<(Vec<Vec<DVec3>>, f64)> {
    let (flat, loops) = flat_loops(model, face)?;
    let out: Vec<Vec<DVec2>> = loops
        .iter()
        .map(|l| offset_loop(l, distance))
        .collect::<Option<_>>()?;
    Some((
        out.iter()
            .map(|l| l.iter().map(|p| flat.to_3d(*p)).collect())
            .collect(),
        distance,
    ))
}

/// The result at `distance` if valid, or at the largest valid distance
/// short of it (to within `step`); None if that is within `gap` of zero.
fn largest_valid<T>(
    distance: f64,
    gap: f64,
    step: f64,
    at: impl Fn(f64) -> Option<T>,
) -> Option<(T, f64)> {
    if let Some(out) = at(distance) {
        return Some((out, distance));
    }
    let (mut lo, mut hi) = (0.0f64, distance.abs());
    while hi - lo > step {
        let mid = 0.5 * (lo + hi);
        if at(mid.copysign(distance)).is_some() {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    if lo <= gap {
        return None;
    }
    let used = lo.copysign(distance);
    Some((at(used)?, used))
}

/// One piece of a loop, walked from `a` to `b`, the face on its left.
#[derive(Clone, Debug)]
pub struct Piece {
    pub a: DVec3,
    pub b: DVec3,
    /// The curve walked from `a` to `b`.
    pub curve: Curve,
}

/// The loops of `face` as pieces (lines and arcs), outline first.
fn face_pieces(model: &Model, face: FaceId) -> Option<Vec<Vec<Piece>>> {
    let f = model.face(face)?;
    (0..f.loops().count())
        .map(|k| {
            let sides: Vec<_> = f.loop_edges(k).collect();
            (sides.len() == f.loops().nth(k)?.len()).then_some(())?;
            sides
                .iter()
                .map(|s| {
                    let e = model.edge(s.edge)?;
                    Some(Piece {
                        a: model.vertex(s.from),
                        b: model.vertex(s.to),
                        curve: e.curve_from(s.from),
                    })
                })
                .collect()
        })
        .collect()
}

/// A piece's offset, as an unbounded line or circle: its curve, and where
/// its ends go if nothing trims them.
fn moved(p: &Piece, n: DVec3, d: f64) -> Option<Piece> {
    match p.curve {
        // A spline keeps its own curve here: its offset is worked out where
        // the pieces join (`spline_side`), and fitted once the joints are known.
        Curve::Spline(ref sp) => Some(Piece {
            a: spline_side(sp, n, d, 0.0),
            b: spline_side(sp, n, d, 1.0),
            curve: p.curve.clone(),
        }),
        Curve::Line => {
            let left = n.cross(p.b - p.a).normalize_or_zero();
            Some(Piece {
                a: p.a + left * d,
                b: p.b + left * d,
                curve: Curve::Line,
            })
        }
        Curve::Arc {
            centre,
            axis,
            radius,
        } => {
            // Walking counter-clockwise about the face's normal, the face
            // (the left) is towards the centre.
            let r = if axis.dot(n) > 0.0 {
                radius - d
            } else {
                radius + d
            };
            (r > 0.0).then(|| Piece {
                a: centre + (p.a - centre).normalize() * r,
                b: centre + (p.b - centre).normalize() * r,
                curve: Curve::Arc {
                    centre,
                    axis,
                    radius: r,
                },
            })
        }
    }
}

/// The point at fraction `s` of a spline's offset, `d` to the left of its
/// walk (the face is on the left), carried on straight past either end.
fn spline_side(sp: &prism_geom::Spline, n: DVec3, d: f64, s: f64) -> DVec3 {
    sp.point_past(s) + n.cross(sp.tangent(s.clamp(0.0, 1.0))) * d
}

/// The fraction near `s0` (within half a length either way) where `f`
/// crosses zero, the nearest crossing to `s0`.
fn root_near(f: impl Fn(f64) -> f64, s0: f64) -> Option<f64> {
    const STEPS: usize = 100;
    let at = |i: usize| s0 - 0.5 + i as f64 / STEPS as f64;
    let mut best: Option<f64> = None;
    let mut prev = f(at(0));
    for i in 1..=STEPS {
        let (a, b) = (at(i - 1), at(i));
        let cur = f(b);
        if prev == 0.0 || (prev < 0.0) != (cur < 0.0) {
            let (mut lo, mut hi, mut flo) = (a, b, prev);
            for _ in 0..60 {
                let mid = 0.5 * (lo + hi);
                let fm = f(mid);
                if (fm < 0.0) == (flo < 0.0) {
                    lo = mid;
                    flo = fm;
                } else {
                    hi = mid;
                }
            }
            let r = 0.5 * (lo + hi);
            if best.is_none_or(|x| (r - s0).abs() < (x - s0).abs()) {
                best = Some(r);
            }
        }
        prev = cur;
    }
    best
}

/// Where the offsets of two spline pieces meet: the fractions along each
/// and the point, found by Newton's method from where their ends went.
fn spline_spline(
    p: &prism_geom::Spline,
    q: &prism_geom::Spline,
    n: DVec3,
    d: f64,
    eps: f64,
) -> Option<(DVec3, f64, f64)> {
    let helper = if n.x.abs() < 0.9 { DVec3::X } else { DVec3::Y };
    let e1 = n.cross(helper).normalize();
    let e2 = n.cross(e1);
    let (mut s, mut u) = (1.0, 0.0);
    let flat = |s: f64, u: f64| {
        let r = spline_side(p, n, d, s) - spline_side(q, n, d, u);
        (r.dot(e1), r.dot(e2))
    };
    for _ in 0..60 {
        let (f1, f2) = flat(s, u);
        if f1.hypot(f2) <= eps * 1e-3 {
            return Some((spline_side(p, n, d, s), s, u));
        }
        let h = 1e-6;
        let (a1, a2) = flat(s + h, u);
        let (b1, b2) = flat(s, u + h);
        let (j11, j21) = ((a1 - f1) / h, (a2 - f2) / h);
        let (j12, j22) = ((b1 - f1) / h, (b2 - f2) / h);
        let det = j11 * j22 - j12 * j21;
        if det.abs() < 1e-18 {
            return None;
        }
        let ds = (f1 * j22 - f2 * j12) / det;
        let du = (j11 * f2 - j21 * f1) / det;
        // Stay near the ends: a joint far along either curve is no joint.
        let (ns, nu) = (s - ds, u - du);
        if !(-0.5..=1.5).contains(&ns) || !(-0.5..=1.5).contains(&nu) {
            return None;
        }
        s = ns;
        u = nu;
    }
    None
}

/// [`join`] when either piece is a spline (a piece that is one still holds
/// the original curve, offset `d`): the joint, and the fraction along each
/// spline where the offset begins or ends there.
fn join_spline(
    p: &Piece,
    q: &Piece,
    n: DVec3,
    d: f64,
    eps: f64,
) -> Option<(DVec3, Option<f64>, Option<f64>)> {
    if p.b.distance(q.a) <= eps {
        let sp = matches!(p.curve, Curve::Spline(_)).then_some(1.0);
        let sq = matches!(q.curve, Curve::Spline(_)).then_some(0.0);
        return Some((p.b.lerp(q.a, 0.5), sp, sq));
    }
    let side = |c: &Curve, s: f64| match c {
        Curve::Spline(sp) => spline_side(sp, n, d, s),
        _ => DVec3::ZERO,
    };
    match (&p.curve, &q.curve) {
        (Curve::Spline(a), Curve::Spline(b)) => {
            let (x, s, u) = spline_spline(a, b, n, d, eps)?;
            Some((x, Some(s), Some(u)))
        }
        (Curve::Spline(_), other) | (other, Curve::Spline(_)) => {
            // The spline is the first piece (joint near its end) or the second
            // (near its start).
            let first = matches!(p.curve, Curve::Spline(_));
            let sp = if first { &p.curve } else { &q.curve };
            let s0 = if first { 1.0 } else { 0.0 };
            let other_piece = if first { q } else { p };
            let dist = |x: DVec3| match other {
                Curve::Line => {
                    let dir = (other_piece.b - other_piece.a).normalize_or_zero();
                    (x - other_piece.a).dot(n.cross(dir))
                }
                Curve::Arc {
                    centre,
                    axis,
                    radius,
                } => {
                    let w = x - *centre;
                    (w - *axis * w.dot(*axis)).length() - radius
                }
                Curve::Spline(_) => 0.0,
            };
            let s = root_near(|s| dist(side(sp, s)), s0)?;
            let x = side(sp, s);
            Some(if first {
                (x, Some(s), None)
            } else {
                (x, None, Some(s))
            })
        }
        _ => None,
    }
}

/// The spline through the offset of `sp` from fraction `s0` to `s1`, from
/// the joint `a` to the joint `b`.
fn fitted_side(
    sp: &prism_geom::Spline,
    n: DVec3,
    d: f64,
    (s0, s1): (f64, f64),
    (a, b): (DVec3, DVec3),
) -> Option<Curve> {
    const SAMPLES: usize = 48;
    let mut pts: Vec<DVec3> = (0..SAMPLES)
        .map(|i| spline_side(sp, n, d, s0 + (s1 - s0) * i as f64 / (SAMPLES - 1) as f64))
        .collect();
    pts[0] = a;
    pts[SAMPLES - 1] = b;
    let fit = prism_geom::Nurbs::through(&pts, false)?;
    Some(Curve::Spline(prism_geom::Spline::whole(fit)))
}

/// Where two moved pieces join: the point their lines or circles share
/// nearest to where their ends went. None if they do not meet.
fn join(p: &Piece, q: &Piece, n: DVec3, eps: f64) -> Option<DVec3> {
    let near = p.b.lerp(q.a, 0.5);
    if p.b.distance(q.a) <= eps {
        return Some(near);
    }
    let pts = match (p.curve.clone(), q.curve.clone()) {
        (Curve::Spline(_), _) | (_, Curve::Spline(_)) => return None,
        (Curve::Line, Curve::Line) => {
            let (u, w) = (p.b - p.a, q.b - q.a);
            let den = n.dot(u.cross(w));
            if den.abs() <= 1e-12 * u.length() * w.length() {
                return None;
            }
            let t = n.dot((q.a - p.a).cross(w)) / den;
            vec![p.a + u * t]
        }
        (
            Curve::Line,
            Curve::Arc {
                centre,
                axis,
                radius,
            },
        ) => circle_line(centre, axis, radius, p.a, p.b, eps),
        (
            Curve::Arc {
                centre,
                axis,
                radius,
            },
            Curve::Line,
        ) => circle_line(centre, axis, radius, q.a, q.b, eps),
        (
            Curve::Arc {
                centre: c1,
                axis: a1,
                radius: r1,
            },
            Curve::Arc {
                centre: c2,
                axis: a2,
                radius: r2,
            },
        ) => circle_circle((c1, a1, r1), (c2, a2, r2), eps),
    };
    pts.into_iter()
        .min_by(|x, y| x.distance(near).total_cmp(&y.distance(near)))
}

/// The pieces of a loop moved `d` to their left and joined, or None if an
/// arc cannot be built (it would shrink to nothing or turn inside out). A
/// line may shrink away or turn round: that is the user's to tidy. An arc
/// whose radius would reach zero is dropped, and its neighbours join
/// directly.
fn offset_pieces(l: &[Piece], n: DVec3, d: f64, gap: f64) -> Option<Vec<Piece>> {
    let kept: Vec<(&Piece, Piece)> = l
        .iter()
        .filter_map(|p| match moved(p, n, d) {
            Some(m) => Some(Some((p, m))),
            // Only an arc can shrink away.
            None if p.curve.is_curved() => None,
            None => Some(None),
        })
        .collect::<Option<_>>()?;
    let k = kept.len();
    if k < 2 {
        return None;
    }
    type Joint = (DVec3, Option<f64>, Option<f64>);
    let joints: Vec<Joint> = (0..k)
        .map(|i| {
            let (p, q) = (&kept[i].1, &kept[(i + 1) % k].1);
            if matches!(p.curve, Curve::Spline(_)) || matches!(q.curve, Curve::Spline(_)) {
                join_spline(p, q, n, d, gap * 0.1)
            } else {
                join(p, q, n, gap * 0.1).map(|x| (x, None, None))
            }
        })
        .collect::<Option<_>>()?;
    let out: Vec<Piece> = (0..k)
        .map(|i| {
            let (before, after) = (&joints[(i + k - 1) % k], &joints[i]);
            let curve = match &kept[i].1.curve {
                // Fitted through the offset between its two joints.
                Curve::Spline(sp) => {
                    let (s0, s1) = (before.2?, after.1?);
                    fitted_side(sp, n, d, (s0, s1), (before.0, after.0))
                }
                c => Some(c.clone()),
            }?;
            Some(Piece {
                a: before.0,
                b: after.0,
                curve,
            })
        })
        .collect::<Option<_>>()?;
    for ((p, _), q) in kept.iter().zip(&out) {
        let ok = match q.curve {
            Curve::Spline(_) => q.a.distance(q.b) >= gap,
            Curve::Line => q.a.distance(q.b) >= gap,
            Curve::Arc { radius, .. } => {
                let (s0, s1) = (p.curve.sweep(p.a, p.b), q.curve.sweep(q.a, q.b));
                radius >= gap && s1 * radius >= gap && (s1 - s0).abs() < PI && s1 < TAU
            }
        };
        if !ok {
            return None;
        }
    }
    Some(out)
}

/// [`offset_loops`] for a face with arcs: its loops as pieces.
pub fn offset_arc_loops(
    model: &Model,
    face: FaceId,
    distance: f64,
) -> Option<(Vec<Vec<Piece>>, f64)> {
    let f = model.face(face)?;
    let n = f.plane()?.normal;
    let loops = face_pieces(model, face)?;
    let tol = model.tol();
    let gap = tol.dist * 10.0;
    let at = |d: f64| -> Option<Vec<Vec<Piece>>> {
        let out: Vec<Vec<Piece>> = loops
            .iter()
            .map(|l| offset_pieces(l, n, d, gap))
            .collect::<Option<_>>()?;
        (!out.iter().any(|l| grazes(l, gap))).then_some(out)
    };
    largest_valid(distance, gap, tol.dist, at)
}

/// How many points along each spline piece [`grazes`] looks at.
const GRAZE_SAMPLES: usize = 64;
/// Two pieces running within `gap` of each other at less than this angle
/// (as a sine, about 6°) graze rather than cross.
const GRAZE_SINE: f64 = 0.1;
/// Whether an offset loop grazes itself: a spline piece runs alongside
/// another piece within `gap`, without crossing it at an angle. Near a
/// joint the two share, a point whose nearest place on the other piece is
/// that joint is only the corner itself, and does not count; a loop that
/// is nothing but a sliver thinner than `gap` (two joints, sides alongside)
/// does. A fitted spline wobbles within its fit, so
/// along a near-miss it crosses the other piece several times within the
/// tolerance, and those crossings weld into points where holes touch
/// (owner's arch, tolerance stage 2). A clean crossing is still allowed:
/// an offset may go past where its sides meet.
fn grazes(l: &[Piece], gap: f64) -> bool {
    let samples = |p: &Piece| -> Vec<DVec3> {
        (0..=GRAZE_SAMPLES)
            .map(|k| p.curve.point(p.a, p.b, k as f64 / GRAZE_SAMPLES as f64))
            .collect()
    };
    let boxed = |pts: &[DVec3]| {
        let first = pts[0];
        pts.iter()
            .fold((first, first), |(lo, hi), p| (lo.min(*p), hi.max(*p)))
    };
    let all: Vec<Vec<DVec3>> = l.iter().map(samples).collect();
    let boxes: Vec<(DVec3, DVec3)> = all.iter().map(|s| boxed(s)).collect();
    let pad = DVec3::splat(gap);
    for (i, a) in l.iter().enumerate() {
        if !matches!(a.curve, Curve::Spline(_)) {
            continue;
        }
        for (j, b) in l.iter().enumerate() {
            if i == j
                || (boxes[i].0 - pad).cmpgt(boxes[j].1).any()
                || (boxes[i].1 + pad).cmplt(boxes[j].0).any()
            {
                continue;
            }
            let joints: Vec<DVec3> = [a.a, a.b]
                .into_iter()
                .filter(|p| p.distance(b.a) <= gap || p.distance(b.b) <= gap)
                .collect();
            let pts = &all[i];
            for k in 1..GRAZE_SAMPLES {
                let p = pts[k];
                let q = b.curve.closest_point(b.a, b.b, p);
                if q.distance(p) >= gap || joints.iter().any(|j| j.distance(q) <= gap) {
                    continue;
                }
                // Alongside, or across: the two directions there.
                let ta = (pts[k + 1] - pts[k - 1]).normalize_or_zero();
                let near = all[j]
                    .windows(2)
                    .min_by(|x, y| {
                        let d =
                            |w: &[DVec3]| w[0].distance(q) + w[1].distance(q) - w[0].distance(w[1]);
                        d(x).total_cmp(&d(y))
                    })
                    .map(|w| (w[1] - w[0]).normalize_or_zero())
                    .unwrap_or(DVec3::ZERO);
                if ta.cross(near).length() < GRAZE_SINE {
                    return true;
                }
            }
        }
    }
    false
}

/// The signed distance from `p` (on or near the face's plane) to the face's
/// loops: positive inside the face, negative outside.
pub fn signed_distance(model: &Model, face: FaceId, p: DVec3) -> Option<f64> {
    if model.face_has_arcs(face) {
        // Along the curves, and inside by the drawn outline.
        let f = model.face(face)?;
        let flat = Flat::new(model.vertex(*f.outer.first()?), f.plane()?.normal);
        let best = face_pieces(model, face)?
            .iter()
            .flatten()
            .map(|x| x.curve.closest_point(x.a, x.b, p).distance(p))
            .fold(f64::INFINITY, f64::min);
        let q = flat.to_2d(p);
        let poly = |k: usize| -> Vec<DVec2> {
            model
                .loop_points(f, k)
                .iter()
                .map(|x| flat.to_2d(*x))
                .collect()
        };
        let inside = point_in_polygon(q, &poly(0)) != Inside::Outside
            && (1..f.loops().count()).all(|k| point_in_polygon(q, &poly(k)) != Inside::Inside);
        return Some(if inside { best } else { -best });
    }
    let (flat, loops) = flat_loops(model, face)?;
    let q = flat.to_2d(p);
    let mut best = f64::INFINITY;
    for l in &loops {
        let n = l.len();
        for i in 0..n {
            let (a, b) = (l[i], l[(i + 1) % n]);
            let e = b - a;
            let t = ((q - a).dot(e) / e.length_squared().max(f64::MIN_POSITIVE)).clamp(0.0, 1.0);
            best = best.min(q.distance(a + e * t));
        }
    }
    let inside = point_in_polygon(q, &loops[0]) != Inside::Outside
        && loops[1..]
            .iter()
            .all(|h| point_in_polygon(q, h) != Inside::Inside);
    Some(if inside { best } else { -best })
}

/// The offset distance whose loops pass through `p` (on or near the face's
/// plane): positive into the face. Each edge, moved its own distance from
/// `p`'s line, is tried; the smallest that reaches `p` between its mitred
/// ends wins. Falls back to [`signed_distance`].
pub fn distance_through(model: &Model, face: FaceId, p: DVec3) -> Option<f64> {
    if model.face_has_arcs(face) {
        return arc_distance_through(model, face, p).or_else(|| signed_distance(model, face, p));
    }
    let (flat, loops) = flat_loops(model, face)?;
    let q = flat.to_2d(p);
    let slack = model.tol().dist;
    let mut best: Option<f64> = None;
    for l in &loops {
        let n = l.len();
        for i in 0..n {
            let (a, b) = (l[i], l[(i + 1) % n]);
            let t = (b - a).normalize_or_zero();
            let d = DVec2::new(-t.y, t.x).dot(q - a);
            let Some(moved) = offset_loop(l, d) else {
                continue;
            };
            let (a1, b1) = (moved[i], moved[(i + 1) % n]);
            let e = b1 - a1;
            let len = e.length();
            let along = (q - a1).dot(e) / len.max(f64::MIN_POSITIVE);
            if e.dot(b - a) > 0.0
                && along >= -slack
                && along <= len + slack
                && best.is_none_or(|x| d.abs() < x.abs())
            {
                best = Some(d);
            }
        }
    }
    best.or_else(|| signed_distance(model, face, p))
}

/// The offset distance that puts the loops through `p`, measured from the
/// edge of the face nearest `start` (where the offset was begun): `p`'s
/// distance from that edge's line, positive into the face. This is how
/// Offset matches a point in another plane: the distance does not jump to
/// whichever edge `p` happens to lie on. Faces with arcs use
/// [`distance_through`].
pub fn distance_from_nearest_edge(
    model: &Model,
    face: FaceId,
    start: DVec3,
    p: DVec3,
) -> Option<f64> {
    if model.face_has_arcs(face) {
        return distance_through(model, face, p);
    }
    let (flat, loops) = flat_loops(model, face)?;
    let (s, q) = (flat.to_2d(start), flat.to_2d(p));
    let mut best: Option<(f64, DVec2, DVec2)> = None;
    for l in &loops {
        let n = l.len();
        for i in 0..n {
            let (a, b) = (l[i], l[(i + 1) % n]);
            let e = b - a;
            let t = ((s - a).dot(e) / e.length_squared().max(f64::MIN_POSITIVE)).clamp(0.0, 1.0);
            let gap = s.distance(a + e * t);
            if best.is_none_or(|(g, ..)| gap < g) {
                best = Some((gap, a, b));
            }
        }
    }
    let (_, a, b) = best?;
    let t = (b - a).normalize_or_zero();
    (t != DVec2::ZERO).then(|| DVec2::new(-t.y, t.x).dot(q - a))
}

/// [`distance_through`] for a face with arcs: the nearest piece that `p`
/// lies beside (within its length, or its sweep), by how far it is to
/// that piece's left.
fn arc_distance_through(model: &Model, face: FaceId, p: DVec3) -> Option<f64> {
    let n = model.face(face)?.plane()?.normal;
    let slack = model.tol().dist;
    face_pieces(model, face)?
        .iter()
        .flatten()
        .filter_map(|x| match x.curve {
            Curve::Spline(_) => Some(x.curve.closest_point(x.a, x.b, p).distance(p)),
            Curve::Line => {
                let e = x.b - x.a;
                let along = (p - x.a).dot(e) / e.length_squared().max(f64::MIN_POSITIVE);
                let len = e.length();
                (along * len >= -slack && along * len <= len + slack)
                    .then(|| n.cross(e).normalize_or_zero().dot(p - x.a))
            }
            Curve::Arc {
                centre,
                axis,
                radius,
            } => {
                let w = p - centre;
                let off = (w - axis * w.dot(axis)).length();
                // Beside the arc: the closest point on it is not an end.
                let q = x.curve.closest_point(x.a, x.b, p);
                let on = q.distance(centre + (w - axis * w.dot(axis)).normalize_or_zero() * radius)
                    <= slack;
                let d = if axis.dot(n) > 0.0 {
                    radius - off
                } else {
                    off - radius
                };
                on.then_some(d)
            }
        })
        .min_by(|a, b| a.abs().total_cmp(&b.abs()))
}

/// Offset a face: add its offset loops as edges (they split the face, or
/// add a ring round it). Returns the distance used, if anything was added.
/// Said when Offset is asked to offset a curved face.
pub const CURVED_OFFSET: &str = "Curved faces cannot be offset yet.";

/// Said when no distance gives a valid outline.
pub const NO_OFFSET: &str = "That face cannot be offset: an edge would vanish or cross.";

/// Why `offset` would do nothing for this face and distance, if it would.
pub fn refusal(model: &Model, face: FaceId, distance: f64) -> Option<&'static str> {
    if model.face(face)?.is_curved() {
        return Some(CURVED_OFFSET);
    }
    if model.tol().is_zero(distance) {
        return None;
    }
    let found = if model.face_has_arcs(face) {
        offset_arc_loops(model, face, distance).is_some()
    } else {
        offset_loops(model, face, distance).is_some()
    };
    (!found).then_some(NO_OFFSET)
}

pub fn offset(model: &mut Model, face: FaceId, distance: f64) -> Option<f64> {
    if model.tol().is_zero(distance) {
        return None;
    }
    if model.face_has_arcs(face) {
        let (loops, used) = offset_arc_loops(model, face, distance)?;
        for p in loops.iter().flatten() {
            match p.curve {
                Curve::Spline(ref sp) => {
                    crate::add_spline(model, &sp.curve);
                }
                Curve::Line => {
                    add_segment(model, p.a, p.b);
                }
                Curve::Arc {
                    centre,
                    axis,
                    radius,
                } => {
                    add_arc(model, centre, axis, radius, p.a, p.curve.sweep(p.a, p.b));
                }
            }
        }
        return Some(used);
    }
    let (loops, used) = offset_loops(model, face, distance)?;
    for l in &loops {
        for i in 0..l.len() {
            add_segment(model, l[i], l[(i + 1) % l.len()]);
        }
    }
    Some(used)
}

/// A chain of selected edges to offset (Drawing & Edit Polish part 4, as
/// SketchUp's Offset of edges): its points in order, whether it closes,
/// and the normal of the plane it lies in.
#[derive(Clone, Debug, PartialEq)]
pub struct Chain {
    pub points: Vec<DVec3>,
    pub closed: bool,
    pub normal: DVec3,
}

/// Why a set of edges cannot be offset as a chain.
pub const CHAIN_ONE_RUN: &str = "Offset takes edges joined end to end in one run";
pub const CHAIN_STRAIGHT: &str = "Offset of edges takes straight edges only, for now";
pub const CHAIN_FLAT: &str = "Offset takes edges that lie in one plane and turn at least once";

/// The edges `edges` as one chain: straight, joined end to end without
/// branching, in one plane that they turn in.
pub fn chain(model: &Model, edges: &BTreeSet<EdgeId>) -> Result<Chain, &'static str> {
    let mut ends: BTreeMap<VertexId, Vec<EdgeId>> = BTreeMap::new();
    for e in edges {
        let edge = model.edge(*e).ok_or(CHAIN_ONE_RUN)?;
        if !matches!(edge.curve, prism_geom::Curve::Line) {
            return Err(CHAIN_STRAIGHT);
        }
        ends.entry(edge.a).or_default().push(*e);
        ends.entry(edge.b).or_default().push(*e);
    }
    if edges.len() < 2 {
        return Err(CHAIN_FLAT);
    }
    if ends.values().any(|v| v.len() > 2) {
        return Err(CHAIN_ONE_RUN);
    }
    let first = ends
        .iter()
        .find(|(_, v)| v.len() == 1)
        .or_else(|| ends.iter().next())
        .map(|(k, _)| *k)
        .ok_or(CHAIN_ONE_RUN)?;
    let closed = ends.values().all(|v| v.len() == 2);
    let mut verts = vec![first];
    let mut used = BTreeSet::new();
    let mut at = first;
    while let Some(e) = ends[&at].iter().find(|e| !used.contains(*e)).copied() {
        used.insert(e);
        let edge = model.edge(e).ok_or(CHAIN_ONE_RUN)?;
        at = if edge.a == at { edge.b } else { edge.a };
        if at == first {
            break;
        }
        verts.push(at);
    }
    if used.len() != edges.len() {
        return Err(CHAIN_ONE_RUN);
    }
    let points: Vec<DVec3> = verts.iter().map(|v| model.vertex(*v)).collect();
    // The plane: the widest turn along the chain.
    let tol = model.tol();
    let mut normal = DVec3::ZERO;
    for w in points.windows(3) {
        let n = (w[1] - w[0]).cross(w[2] - w[1]);
        if n.length() > normal.length() {
            normal = n;
        }
    }
    if closed && points.len() >= 3 {
        let k = points.len();
        for i in [k - 2, k - 1] {
            let (a, b, c) = (points[i], points[(i + 1) % k], points[(i + 2) % k]);
            let n = (b - a).cross(c - b);
            if n.length() > normal.length() {
                normal = n;
            }
        }
    }
    let scale = points
        .windows(2)
        .map(|w| w[0].distance(w[1]))
        .fold(0.0, f64::max);
    if normal.length() <= tol.dist * scale {
        return Err(CHAIN_FLAT);
    }
    let normal = normal.normalize();
    if points
        .iter()
        .any(|p| (*p - points[0]).dot(normal).abs() > tol.dist)
    {
        return Err(CHAIN_FLAT);
    }
    Ok(Chain {
        points,
        closed,
        normal,
    })
}

impl Chain {
    /// The side of segment `i` that a positive distance goes to (in the
    /// plane, square to the segment).
    pub fn side(&self, i: usize) -> DVec3 {
        let k = self.points.len();
        let (a, b) = (self.points[i], self.points[(i + 1) % k]);
        self.normal.cross(b - a).normalize()
    }

    fn segments(&self) -> usize {
        if self.closed {
            self.points.len()
        } else {
            self.points.len() - 1
        }
    }

    /// The signed distance of `p` (in the plane) from the nearest
    /// segment, positive on its `side`.
    pub fn signed_distance(&self, p: DVec3) -> f64 {
        let k = self.points.len();
        (0..self.segments())
            .map(|i| {
                let (a, b) = (self.points[i], self.points[(i + 1) % k]);
                let t = ((p - a).dot(b - a) / (b - a).length_squared()).clamp(0.0, 1.0);
                let q = a.lerp(b, t);
                (p.distance(q), (p - q).dot(self.side(i)))
            })
            .min_by(|x, y| x.0.total_cmp(&y.0))
            .map_or(0.0, |(d, s)| if s < 0.0 { -d } else { d })
    }

    /// The chain moved `d` to its side, with mitred corners. None where a
    /// corner turns back on itself.
    pub fn offset(&self, d: f64) -> Option<Vec<DVec3>> {
        let k = self.points.len();
        let n = self.segments();
        (0..k)
            .map(|i| {
                let before = if i > 0 {
                    Some(i - 1)
                } else if self.closed {
                    Some(k - 1)
                } else {
                    None
                };
                let after = (i < n).then_some(i);
                let s = match (before, after) {
                    (Some(a), Some(b)) => {
                        let (s1, s2) = (self.side(a), self.side(b));
                        let den = 1.0 + s1.dot(s2);
                        if den < 1e-9 {
                            return None;
                        }
                        (s1 + s2) / den
                    }
                    (Some(a), None) => self.side(a),
                    (None, Some(b)) => self.side(b),
                    (None, None) => return None,
                };
                Some(self.points[i] + s * d)
            })
            .collect()
    }
}
