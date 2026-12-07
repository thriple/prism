//! Prism's own rolling-ball round (brief 56; owner, 2026-11-30: "do the
//! smart thing"). The kernel rounds only between flat, cylindrical and
//! cone-shaped faces on a clean solid; this round needs only the two faces
//! beside the edges, of any kind (freeform faces, and rounds made before).
//!
//! A ball of the round's radius rolls along the edges touching both faces:
//! at each point of the run its centre is found (Newton steps on the two
//! faces' distances, in the plane square to the edge), and the round is
//! the arc of the ball between the two points it touches. That surface is
//! fitted as a NURBS patch within a tenth of the precision (as a deform's
//! faces are, DECISIONS #40), and put into the model directly: each face is
//! cut along the line the ball touches it, the faces at the run's ends
//! along the round's end, and the strip between taken out. No boolean is
//! used, so faces that meet the round tangentially are no trouble.
//!
//! So far: a fillet of a smooth run of edges (the faces beside it may
//! change along it, at joins where the run goes on smoothly), each end a
//! plain corner of three edges; the round runs on past each end and is
//! cut where it meets the third face there (keep surface).

use std::cell::RefCell;
use std::collections::BTreeSet;

use prism_geom::{NurbsSurface, Patch, Surface};
use prism_math::DVec3;
use prism_topo::{EdgeId, Face, FaceId, Model, VertexId};

/// The ball at one point of the run: its centre, where it touches the
/// two faces, and the cross-section between them (brief 58 step 1).
///
/// The cross-section is one curve for every round: a rational quadratic
/// from `touch[0]` to `touch[1]` whose middle point is where the faces'
/// tangent lines cross, with weight `weight`. The circle's weight (the
/// cosine of half its angle) makes a fillet, 0 a chamfer (a straight
/// line), anything between a conic.
#[derive(Clone, Copy, Debug)]
struct Ball {
    /// The ball's centre; for a chamfer, the edge's point mirrored across
    /// the chamfer, so the face's facing works out as a fillet's does.
    centre: DVec3,
    touch: [DVec3; 2],
    weight: f64,
    /// The middle point times its weight (kept finite as the weight goes
    /// to 0, where the middle point runs off to infinity).
    middle: DVec3,
}

impl Ball {
    /// A fillet's cross-section: the arc round `centre` between `touch`.
    fn arc(centre: DVec3, touch: [DVec3; 2]) -> Ball {
        let (x, y) = (touch[0] - centre, touch[1] - centre);
        let r = x.length();
        let half = x
            .normalize_or_zero()
            .dot(y.normalize_or_zero())
            .clamp(-1.0, 1.0)
            .acos()
            / 2.0;
        let weight = half.cos();
        // The tangent lines cross at centre + m * r / cos(half), m the
        // direction halfway between the touches.
        let middle = centre * weight + (x + y).normalize_or_zero() * r;
        Ball {
            centre,
            touch,
            weight,
            middle,
        }
    }

    /// A chamfer's cross-section: straight between `touch` (weight 0).
    fn line(centre: DVec3, touch: [DVec3; 2]) -> Ball {
        Ball {
            centre,
            touch,
            weight: 0.0,
            middle: DVec3::ZERO,
        }
    }
}

/// The run being rounded: its points and pieces in order.
struct Run {
    points: Vec<VertexId>,
    pieces: Vec<EdgeId>,
}

impl Run {
    /// The point and direction of travel at `u` (piece `floor(u)`, the
    /// fraction past it along that piece).
    fn at(&self, model: &Model, u: f64) -> Option<(DVec3, DVec3)> {
        let n = self.pieces.len();
        // Past either end, the end piece carried on.
        let k = (u.max(0.0).floor() as usize).min(n - 1);
        let f = u - k as f64;
        let x = model.edge(self.pieces[k])?;
        let (a, b) = (model.vertex(x.a), model.vertex(x.b));
        let forward = x.a == self.points[k];
        let g = if forward { f } else { 1.0 - f };
        let p = x.curve.point_past(a, b, g);
        let t = x.curve.tangent_at(a, b, p).normalize_or_zero();
        Some((p, if forward { t } else { -t }))
    }

    /// How long piece `k` is.
    fn length(&self, model: &Model, k: usize) -> Option<f64> {
        let x = model.edge(self.pieces[k])?;
        Some(x.curve.length(model.vertex(x.a), model.vertex(x.b)))
    }
}

/// The direction into face `f` from edge `e` at `p` (square to the edge,
/// along the face): the face lies to the left of the way its loop walks
/// the edge, about its normal.
fn into_face(model: &Model, f: FaceId, e: EdgeId, p: DVec3) -> Option<DVec3> {
    let face = model.face(f)?;
    let x = model.edge(e)?;
    let (a, b) = (model.vertex(x.a), model.vertex(x.b));
    let along = x.curve.tangent_at(a, b, p).normalize_or_zero();
    for k in 0..face.loops().count() {
        let vs = face.loops().nth(k)?;
        for (i, id) in face.loop_edge_ids(k).iter().enumerate() {
            if *id == e {
                let walk = if vs[i] == x.a { along } else { -along };
                let n = face.surface.normal_at(p).normalize_or_zero();
                return Some(n.cross(walk).normalize_or_zero());
            }
        }
    }
    None
}

/// The ball of radius `r` touching surfaces `s` near `q`, its centre in the
/// plane through `q` square to `t`, on the side `guess` is on (`sign`: the
/// faces' signed distance to the centre, -r inside the solid, r outside).
fn ball(s: [&Surface; 2], q: DVec3, t: DVec3, guess: DVec3, r: f64, sign: f64) -> Option<Ball> {
    let e1 = t.any_orthonormal_vector();
    let e2 = t.cross(e1);
    let (mut a, mut b) = ((guess - q).dot(e1), (guess - q).dot(e2));
    let scale = r.max(1e-9);
    for _ in 0..60 {
        let c = q + e1 * a + e2 * b;
        let f = [s[0].distance(c) - sign * r, s[1].distance(c) - sign * r];
        if f[0].abs().max(f[1].abs()) < scale * 1e-13 {
            break;
        }
        // The distance changes along the normal at the nearest point.
        let g: Vec<(f64, f64)> = s
            .iter()
            .map(|x| {
                let n = x.normal_at(x.project(c)).normalize_or_zero();
                (n.dot(e1), n.dot(e2))
            })
            .collect();
        let det = g[0].0 * g[1].1 - g[0].1 * g[1].0;
        if det.abs() < 1e-12 {
            return None;
        }
        let da = (f[0] * g[1].1 - f[1] * g[0].1) / det;
        let db = (g[0].0 * f[1] - g[1].0 * f[0]) / det;
        // Steps no longer than the radius, so Newton stays on its side.
        let len = (da * da + db * db).sqrt();
        let k = if len > r * 0.5 { r * 0.5 / len } else { 1.0 };
        a -= da * k;
        b -= db * k;
    }
    let c = q + e1 * a + e2 * b;
    let touch = [s[0].project(c), s[1].project(c)];
    let ok = touch
        .iter()
        .all(|p| (p.distance(c) - r).abs() <= r * 1e-9 + 1e-12);
    ok.then_some(Ball::arc(c, touch))
}

/// The point at `v` (0 to 1) along the cross-section, from where it
/// touches face 1 to where it touches face 2.
fn round_point(b: &Ball, v: f64) -> DVec3 {
    let (b0, b1, b2) = ((1.0 - v) * (1.0 - v), 2.0 * v * (1.0 - v), v * v);
    (b.touch[0] * b0 + b.middle * b1 + b.touch[1] * b2) / (b0 + b1 * b.weight + b2)
}

/// A chamfer's cross-section at `q` (the run's direction `t`): on each of
/// surfaces `s`, the point `d` from `q` in the plane square to `t`, found
/// from `q + u * d` (`u` the direction into each face), by Newton steps.
fn setback(s: [&Surface; 2], q: DVec3, t: DVec3, u: [DVec3; 2], d: f64) -> Option<Ball> {
    let e1 = t.any_orthonormal_vector();
    let e2 = t.cross(e1);
    let mut touch = [DVec3::ZERO; 2];
    for i in 0..2 {
        let mut p = q + u[i] * d;
        for _ in 0..60 {
            let f = [s[i].distance(p), (p - q).length() - d];
            if f[0].abs().max(f[1].abs()) < d * 1e-13 {
                break;
            }
            let n = s[i].normal_at(s[i].project(p)).normalize_or_zero();
            let w = (p - q).normalize_or_zero();
            let g = [(n.dot(e1), n.dot(e2)), (w.dot(e1), w.dot(e2))];
            let det = g[0].0 * g[1].1 - g[0].1 * g[1].0;
            if det.abs() < 1e-12 {
                return None;
            }
            let da = (f[0] * g[1].1 - f[1] * g[0].1) / det;
            let db = (g[0].0 * f[1] - g[1].0 * f[0]) / det;
            p -= e1 * da + e2 * db;
        }
        if s[i].distance(p).abs() > d * 1e-9 || ((p - q).length() - d).abs() > d * 1e-9 {
            return None;
        }
        touch[i] = p;
    }
    Some(Ball::line(touch[0] + touch[1] - q, touch))
}

/// What a round's end cuts across: the faces at the run's end besides the
/// run's two, all on one surface, and the lines drawn between them from
/// the end (which the round's end crosses and shortens, brief 58 rule 5).
#[derive(Clone)]
struct End {
    vertex: VertexId,
    faces: Vec<FaceId>,
    lines: Vec<EdgeId>,
    surface: Surface,
}

/// The faces at a run's end vertex `v` besides `f1` and `f2`: one face, or
/// several on one surface parted by lines drawn from `v`; every other edge
/// at `v` is on `f1` or `f2`.
fn end_faces(model: &Model, v: VertexId, f1: FaceId, f2: FaceId, run: EdgeId) -> Option<End> {
    let ef = model.edge_faces();
    let mut faces: BTreeSet<FaceId> = BTreeSet::new();
    let mut lines = Vec::new();
    let mut borders = Vec::new();
    for (id, _) in model.edges().filter(|(id, x)| x.has(v) && *id != run) {
        let fs = ef.get(&id)?;
        let others: Vec<FaceId> = fs
            .iter()
            .copied()
            .filter(|f| *f != f1 && *f != f2)
            .collect();
        match others.len() {
            // A seam between a side and an end face.
            1 if fs.len() == 2 => {}
            // A line between two end faces.
            2 if fs.len() == 2 => lines.push(id),
            // A side face's border (an open model).
            0 if fs.len() == 1 => borders.push(id),
            _ => return None,
        }
        faces.extend(others);
    }
    let faces: Vec<FaceId> = faces.into_iter().collect();
    if faces.is_empty() {
        return open_end(model, v, f1, f2, &borders);
    }
    if !borders.is_empty() || lines.len() + 1 != faces.len() {
        return None;
    }
    let surface = model.face(faces[0])?.surface.clone();
    if faces.len() > 1 {
        // On one surface: planes only, for now.
        let p = surface.plane()?;
        let tol = model.tol();
        for f in &faces[1..] {
            let q = *model.face(*f)?.surface.plane()?;
            if !(tol.parallel(p.normal, q.normal) && p.distance(q.origin).abs() <= tol.dist) {
                return None;
            }
        }
    }
    Some(End {
        vertex: v,
        faces,
        lines,
        surface,
    })
}

/// The end of a run at `v` where both side faces stop at a border (an open
/// model): the round stops on the plane through the two borders, with no
/// face across it.
fn open_end(model: &Model, v: VertexId, f1: FaceId, f2: FaceId, borders: &[EdgeId]) -> Option<End> {
    let [a, b] = borders[..] else { return None };
    let ef = model.edge_faces();
    let (fa, fb) = (ef.get(&a)?.first()?, ef.get(&b)?.first()?);
    if !((*fa == f1 && *fb == f2) || (*fa == f2 && *fb == f1)) {
        return None;
    }
    let leaving = |e: EdgeId| -> Option<DVec3> {
        let x = model.edge(e)?;
        let (p, q) = (model.vertex(x.a), model.vertex(x.b));
        let t = x
            .curve
            .tangent_at(p, q, model.vertex(v))
            .normalize_or_zero();
        Some(if x.a == v { t } else { -t })
    };
    let normal = leaving(a)?.cross(leaving(b)?).normalize_or_zero();
    if normal == DVec3::ZERO {
        return None;
    }
    let surface = Surface::Plane(prism_math::Plane::new(model.vertex(v), normal));
    let tol = model.tol();
    for e in [a, b] {
        let x = model.edge(e)?;
        if !surface.holds(&x.curve, model.vertex(x.a), model.vertex(x.b), tol.dist) {
            return None;
        }
    }
    Some(End {
        vertex: v,
        faces: Vec::new(),
        lines: Vec::new(),
        surface,
    })
}

/// One run being rounded: its pieces, the faces beside each (kept on the
/// same sides along it), and the ball rolling along it.
struct Roller<'a> {
    model: &'a Model,
    run: Run,
    sides: Vec<[FaceId; 2]>,
    surfaces: Vec<[Surface; 2]>,
    r: f64,
    /// A chamfer (`r` its size along each face), not a fillet.
    chamfer: bool,
    sign: f64,
    convex: bool,
    reach: f64,
    cache: RefCell<Vec<(f64, Ball)>>,
}

impl<'a> Roller<'a> {
    /// The run `edges` (one smooth chain, open), walked so that it ends at
    /// `ends_at` when given.
    fn new(
        model: &'a Model,
        edges: &BTreeSet<EdgeId>,
        r: f64,
        chamfer: bool,
        ends_at: Option<VertexId>,
    ) -> Option<Self> {
        let (mut points, mut pieces, closed) = crate::follow::chain(model, edges)?;
        if closed || r <= model.tol().dist {
            return None;
        }
        if ends_at.is_some_and(|v| points[0] == v) {
            points.reverse();
            pieces.reverse();
        }
        if ends_at.is_some_and(|v| *points.last().unwrap_or(&v) != v) {
            return None;
        }
        let ef = model.edge_faces();
        // A face carries on from the piece before, or the other does.
        let mut sides: Vec<[FaceId; 2]> = Vec::new();
        for e in &pieces {
            let [a, b] = ef.get(e)?[..].try_into().ok()?;
            if a == b {
                return None;
            }
            let pair = match sides.last() {
                None => [a, b],
                Some([s1, s2]) if a == *s1 || b == *s2 => [a, b],
                Some([s1, s2]) if b == *s1 || a == *s2 => [b, a],
                // Both faces change at the join (the corner line carries
                // on past lines drawn into both faces): each new face is
                // beside the old one across an edge at the join.
                Some([s1, s2]) => {
                    let at = points[sides.len()];
                    let beside = |f: FaceId, g: FaceId| {
                        model.edges().any(|(id, x)| {
                            x.has(at)
                                && ef
                                    .get(&id)
                                    .is_some_and(|fs| fs.contains(&f) && fs.contains(&g))
                        })
                    };
                    if beside(a, *s1) && beside(b, *s2) {
                        [a, b]
                    } else if beside(b, *s1) && beside(a, *s2) {
                        [b, a]
                    } else {
                        return None;
                    }
                }
            };
            sides.push(pair);
        }
        let surfaces: Vec<[Surface; 2]> = sides
            .iter()
            .map(|[a, b]| {
                Some([
                    model.face(*a)?.surface.clone(),
                    model.face(*b)?.surface.clone(),
                ])
            })
            .collect::<Option<_>>()?;
        let run = Run { points, pieces };
        // Which side the ball is on: inside the solid at an outside edge,
        // outside it at an inside one; the same all along.
        let mut convex = None;
        let mut reach: f64 = 0.0;
        for k in 0..run.pieces.len() {
            let (q, _) = run.at(model, k as f64 + 0.5)?;
            let u1 = into_face(model, sides[k][0], run.pieces[k], q)?;
            let u2 = into_face(model, sides[k][1], run.pieces[k], q)?;
            let here = surfaces[k][1].normal_at(q).normalize_or_zero().dot(u1) < 0.0;
            if convex.is_some_and(|c| c != here) {
                return None;
            }
            convex = Some(here);
            let half = u1.dot(u2).clamp(-1.0, 1.0).acos() / 2.0;
            if half.sin() < 1e-6 {
                return None;
            }
            reach = reach.max(r / half.sin());
        }
        let convex = convex?;
        let roller = Roller {
            model,
            run,
            sides,
            surfaces,
            r,
            chamfer,
            sign: if convex { -1.0 } else { 1.0 },
            convex,
            reach,
            cache: RefCell::new(Vec::new()),
        };
        // Every ball must be found along the run (walked in order, so each
        // starts from the last).
        let n = roller.n();
        let samples = roller.run.pieces.len() * 16;
        for i in 0..=samples {
            roller.solve(n * i as f64 / samples as f64)?;
        }
        Some(roller)
    }

    fn n(&self) -> f64 {
        self.run.pieces.len() as f64
    }

    fn piece(&self, u: f64) -> usize {
        (u.max(0.0).floor() as usize).min(self.run.pieces.len() - 1)
    }

    /// The ball at `u`, solved once (fitting asks the same `u` for every
    /// `v`), starting from the nearest one found.
    fn solve(&self, u: f64) -> Option<Ball> {
        if let Some((_, b)) = self.cache.borrow().iter().find(|(x, _)| *x == u) {
            return Some(*b);
        }
        if !crate::budget::spend(1) {
            return None;
        }
        let (q, t) = self.run.at(self.model, u)?;
        let k = self.piece(u);
        let near = self
            .cache
            .borrow()
            .iter()
            .filter(|(x, _)| (x - u).abs() < 0.25)
            .min_by(|a, b| (a.0 - u).abs().total_cmp(&(b.0 - u).abs()))
            .map(|(_, b)| b.centre);
        let guess = match near {
            Some(c) => c - t * (c - q).dot(t),
            None => {
                let a = into_face(self.model, self.sides[k][0], self.run.pieces[k], q)?;
                let b = into_face(self.model, self.sides[k][1], self.run.pieces[k], q)?;
                q + (a + b).normalize_or_zero() * (self.r / (a.angle_between(b) / 2.0).sin())
            }
        };
        let s = &self.surfaces[k];
        let b = if self.chamfer {
            let a = into_face(self.model, self.sides[k][0], self.run.pieces[k], q)?;
            let c = into_face(self.model, self.sides[k][1], self.run.pieces[k], q)?;
            setback([&s[0], &s[1]], q, t, [a, c], self.r)?
        } else {
            ball([&s[0], &s[1]], q, t, guess, self.r, self.sign)?
        };
        self.cache.borrow_mut().push((u, b));
        Some(b)
    }

    /// How far past each end the round is carried, in `u`.
    fn range(&self) -> Option<(f64, f64)> {
        let past = self.reach * 3.0 + self.r;
        let n = self.n();
        let lo = -past / self.run.length(self.model, 0)?;
        let hi = n + past / self.run.length(self.model, self.run.pieces.len() - 1)?;
        for i in (0..=16).rev() {
            self.solve(lo * i as f64 / 16.0)?;
        }
        for i in 0..=16 {
            self.solve(n + (hi - n) * i as f64 / 16.0)?;
        }
        Some((lo, hi))
    }

    /// The round over `lo..hi`, fitted within a tenth of the precision:
    /// full knots at each join (each piece is walked at its own speed).
    fn fit(&self, lo: f64, hi: f64) -> Option<NurbsSurface> {
        let fit = self.model.tol().dist * 0.1;
        let n = self.n();
        let f =
            |u: f64, v: f64| -> DVec3 { self.solve(u).map_or(DVec3::NAN, |b| round_point(&b, v)) };
        let joins: Vec<f64> = (1..self.run.pieces.len()).map(|k| k as f64).collect();
        let mut spans = [4usize, 2];
        loop {
            let mut stops = vec![lo, 0.0];
            stops.extend(joins.iter().copied());
            stops.extend([n, hi]);
            let mut nodes = vec![lo];
            for w in stops.windows(2) {
                for i in 1..=spans[0] {
                    nodes.push(w[0] + (w[1] - w[0]) * i as f64 / spans[0] as f64);
                }
            }
            let mut corners = joins.clone();
            corners.extend([0.0, n]);
            let knots_u = prism_geom::knots_over_corners(3, &nodes, &[], &corners)?;
            let knots_v = prism_geom::knots_over(
                3,
                &(0..=spans[1])
                    .map(|i| i as f64 / spans[1] as f64)
                    .collect::<Vec<_>>(),
                &[],
            )?;
            if !crate::budget::spend((nodes.len() * (spans[1] + 1)) as u64) {
                return None;
            }
            let s = NurbsSurface::fitted(&f, [3, 3], [knots_u, knots_v])?;
            // The worst miss each way: halfway between nodes along u (with
            // v fine), and halfway between nodes along v (with u fine).
            let miss = |u: f64, v: f64| s.eval(u, v).distance(f(u, v));
            let dv = 1.0 / spans[1] as f64;
            let along_u = nodes
                .windows(2)
                .flat_map(|w| (0..=8).map(move |j| ((w[0] + w[1]) / 2.0, j as f64 / 8.0)))
                .map(|(u, v)| miss(u, v))
                .fold(0.0, f64::max);
            let along_v = (0..spans[1])
                .flat_map(|j| nodes.iter().map(move |u| (*u, dv * (j as f64 + 0.5))))
                .map(|(u, v)| miss(u, v))
                .fold(0.0, f64::max);
            if !(along_u.is_finite() && along_v.is_finite()) {
                return None;
            }
            if along_u.max(along_v) <= fit {
                return Some(s);
            }
            if nodes.len() * spans[1] > 4096 {
                return None;
            }
            if along_u > fit {
                spans[0] *= 2;
            }
            if along_v > fit {
                spans[1] *= 2;
            }
        }
    }

    /// Where `surface` (this run's round over `lo..hi`) meets face surface
    /// `e` near end `k` (0 the start, 1 the end): for each `v`, the `u`
    /// where the round's point lies on it, and that curve fitted within a
    /// tenth of the precision.
    fn face_cut(
        &self,
        surface: &NurbsSurface,
        e: &Surface,
        k: usize,
        lo: f64,
        hi: f64,
    ) -> Option<Cut> {
        let tol = self.model.tol();
        let fit = tol.dist * 0.1;
        let n = self.n();
        let start = if k == 0 { 0.0 } else { n };
        let meet = |v: f64| -> Option<f64> {
            let d = |u: f64| e.distance(surface.eval(u, v));
            // Where the sign changes, scanning out from that end of the run
            // over the stretch the round was carried past it (and as far
            // back in): the nearest crossing, then halved down to it.
            let (a, b) = if k == 0 {
                (lo, (-lo).min(n / 2.0))
            } else {
                (n - (hi - n).min(n / 2.0), hi)
            };
            let steps = 256;
            let xs: Vec<f64> = (0..=steps)
                .map(|i| a + (b - a) * i as f64 / steps as f64)
                .collect();
            let ys: Vec<f64> = xs.iter().map(|u| d(*u)).collect();
            let (mut x0, mut x1, y0) = xs
                .windows(2)
                .zip(ys.windows(2))
                .filter(|(_, y)| y[0] == 0.0 || (y[0] < 0.0) != (y[1] < 0.0))
                .map(|(x, y)| (x[0], x[1], y[0]))
                .min_by(|p, q| (p.0 - start).abs().total_cmp(&(q.0 - start).abs()))?;
            if y0 == 0.0 {
                return Some(x0);
            }
            let neg = y0 < 0.0;
            for _ in 0..100 {
                let m = (x0 + x1) / 2.0;
                if (d(m) < 0.0) == neg {
                    x0 = m;
                } else {
                    x1 = m;
                }
            }
            let u = (x0 + x1) / 2.0;
            (d(u).abs() <= tol.dist * 1e-2).then_some(u)
        };
        let exact = |v: f64| meet(v).map(|u| surface.eval(u, v));
        let mut m = 2;
        let curve = loop {
            let knots = prism_geom::knots_over(
                3,
                &(0..=m).map(|i| i as f64 / m as f64).collect::<Vec<_>>(),
                &[],
            )?;
            for i in 0..=m * 4 {
                exact(i as f64 / (m * 4) as f64)?;
            }
            let c = prism_geom::Nurbs::fitted(&|v| exact(v).unwrap_or(DVec3::NAN), 3, knots)?;
            let worst = (0..m * 4)
                .map(|i| {
                    let v = (i as f64 + 0.5) / (m * 4) as f64;
                    exact(v).map_or(f64::INFINITY, |p| c.eval(v).distance(p))
                })
                .fold(0.0, f64::max);
            if worst <= fit {
                break c;
            }
            if m > 256 {
                return None;
            }
            m *= 2;
        };
        Some(Cut::Face {
            at: [meet(0.0)?, meet(1.0)?],
            curve,
        })
    }

    /// The `u` near this run's end where the ball's centre is `c` (the
    /// ball of a corner where three rounds meet).
    fn ball_cut(&self, c: DVec3, lo: f64, hi: f64) -> Option<f64> {
        let n = self.n();
        let gap = |u: f64| {
            self.solve(u)
                .map_or(f64::INFINITY, |b| b.centre.distance(c))
        };
        let (mut a, mut b) = ((n - 1.0).max(n / 2.0).max(lo), hi);
        let g = (5f64.sqrt() - 1.0) / 2.0;
        for _ in 0..120 {
            let (x, y) = (b - g * (b - a), a + g * (b - a));
            if gap(x) < gap(y) {
                b = y;
            } else {
                a = x;
            }
        }
        let u = (a + b) / 2.0;
        (gap(u) <= self.model.tol().dist * 0.1).then_some(u)
    }
}

/// Where a round stops at one end.
#[derive(Clone)]
enum Cut {
    /// Where it meets the face across that end: the `u` there at `v` = 0
    /// and 1, and the curve across.
    Face {
        at: [f64; 2],
        curve: prism_geom::Nurbs,
    },
    /// At the ball of a corner where three rounds meet: the `u` there.
    Ball(f64),
}

impl Cut {
    fn at(&self, v: usize) -> f64 {
        match self {
            Cut::Face { at, .. } => at[v],
            Cut::Ball(u) => *u,
        }
    }
}

/// A round ready to be put in: its run, its surface, and where it stops at
/// each end (a face at its start; a face or the corner ball at its end).
struct Round<'r, 'a> {
    roller: &'r Roller<'a>,
    surface: NurbsSurface,
    cuts: [Cut; 2],
    /// What the start cuts across, and the end unless at the corner or a
    /// mitre.
    ends: [Option<End>; 2],
    /// At a mitre (a sharp turn in the chain), the turn's number: the two
    /// rounds there share their end edge.
    mitre: [Option<usize>; 2],
}

/// The ball where three rounds meet at a corner: its centre, and the point
/// it touches each of the three faces at.
struct Corner {
    vertex: VertexId,
    centre: DVec3,
    touch: Vec<(FaceId, DVec3)>,
}

/// Fillet the smooth run `edges` with radius `r` by the rolling ball, if
/// it is one this round takes (see the module's notes). Returns the model
/// afterwards and the new face.
pub(crate) fn fillet(model: &Model, edges: &BTreeSet<EdgeId>, r: f64) -> Option<(Model, FaceId)> {
    rolled(model, edges, r, false)
}

/// Chamfer the smooth run `edges` by `d` along each face, the same way:
/// the cross-section a straight line between the points `d` from the edge
/// on each face.
pub(crate) fn chamfer(model: &Model, edges: &BTreeSet<EdgeId>, d: f64) -> Option<(Model, FaceId)> {
    rolled(model, edges, d, true)
}

fn rolled(
    model: &Model,
    edges: &BTreeSet<EdgeId>,
    r: f64,
    chamfer: bool,
) -> Option<(Model, FaceId)> {
    // Runs that do not touch are rounded apart, one after another.
    let groups = apart(model, edges);
    if groups.len() > 1 {
        let mut work = model.clone();
        let mut first = None;
        for g in groups {
            let (next, f) = rolled(&work, &g, r, chamfer)?;
            work = next;
            first = first.or(Some(f));
        }
        return Some((work, first?));
    }
    let edges = carried_on(model, edges);
    // A closed run of one or two pieces is halved first, so that no two
    // pieces share both their ends (a cylinder's rim of two half circles).
    if let Some((_, pieces, true)) = crate::follow::chain(model, &edges)
        && pieces.len() < 3
    {
        let mut work = model.clone();
        let mut halves = BTreeSet::new();
        for e in pieces {
            let x = work.edge(e)?.clone();
            let p = x.curve.point_past(work.vertex(x.a), work.vertex(x.b), 0.5);
            let v = work.add_vertex(p);
            let (h1, h2) = work.split_edge(e, v)?;
            halves.extend([h1, h2]);
        }
        return rolled(&work, &halves, r, chamfer);
    }
    if parted(model, &edges).is_some_and(|(runs, ..)| runs.len() > 1) {
        let (m, faces) = rolled_chain(model, &edges, r, chamfer)?;
        return Some((m, *faces.first()?));
    }
    let roller = Roller::new(model, &edges, r, chamfer, None)?;
    let round = face_ended(&roller, None)?;
    let (m, faces) = put(model, &[round], None)?;
    Some((m, *faces.first()?))
}

/// The largest turn at a run's end that the corner line may make and still
/// count as carrying on (DECISIONS #49).
const RUN_ON: f64 = 45.0;

/// `edges` (one open run) with the corner line followed past each end
/// while it carries on, tangent, between faces beside the run's two (the
/// same faces, or ones across a real edge at that point: a cove running
/// smoothly on into a flat). Not across a line drawn on a face: there the
/// round stops and ends in a flat cap (owner, 2026-12-07, review #12;
/// DECISIONS #49 as changed). Unchanged if `edges` is not one open run.
fn carried_on(model: &Model, edges: &BTreeSet<EdgeId>) -> BTreeSet<EdgeId> {
    let mut out = edges.clone();
    let Some((points, pieces, false)) = crate::follow::chain(model, edges) else {
        return out;
    };
    let ef = model.edge_faces();
    let tol = model.tol();
    let two = |e: EdgeId| -> Option<[FaceId; 2]> {
        let f = ef.get(&e)?;
        match f[..] {
            [a, b] if a != b => Some([a, b]),
            _ => None,
        }
    };
    // The direction along `e` leaving `v`.
    let leaving = |e: EdgeId, v: VertexId| -> Option<DVec3> {
        let x = model.edge(e)?;
        let (a, b) = (model.vertex(x.a), model.vertex(x.b));
        let t = x
            .curve
            .tangent_at(a, b, model.vertex(v))
            .normalize_or_zero();
        (t != DVec3::ZERO).then_some(if x.a == v { t } else { -t })
    };
    // Faces of one plane parted by a line drawn on them.
    let one_plane = |f: FaceId, g: FaceId| match (
        model.face(f).and_then(|x| x.plane()),
        model.face(g).and_then(|x| x.plane()),
    ) {
        (Some(a), Some(b)) => {
            tol.parallel(a.normal, b.normal)
                && a.normal.dot(b.normal) > 0.0
                && a.contains(b.origin, &tol)
        }
        _ => false,
    };
    let beside = |f: FaceId, g: FaceId, at: VertexId| {
        f == g
            || (!one_plane(f, g)
                && model.edges().any(|(id, x)| {
                    x.has(at)
                        && ef
                            .get(&id)
                            .is_some_and(|fs| fs.contains(&f) && fs.contains(&g))
                }))
    };
    let limit = RUN_ON.to_radians().cos();
    for (mut v, mut from) in [
        (points[0], pieces[0]),
        (
            *points.last().unwrap_or(&points[0]),
            *pieces.last().unwrap_or(&pieces[0]),
        ),
    ] {
        // At most as many steps as the model has edges.
        for _ in 0..model.edge_count() {
            let (Some(arriving), Some([f1, f2])) = (leaving(from, v).map(|t| -t), two(from)) else {
                break;
            };
            let next: Vec<(EdgeId, f64)> = model
                .edges()
                .filter(|(id, x)| *id != from && x.has(v) && !out.contains(id))
                .filter_map(|(id, _)| {
                    let [a, b] = two(id)?;
                    // Across a line drawn on one of the run's faces: no.
                    let parted = [a, b]
                        .into_iter()
                        .any(|x| [f1, f2].into_iter().any(|f| x != f && one_plane(x, f)));
                    let side = !parted
                        && ((beside(a, f1, v) && beside(b, f2, v))
                            || (beside(b, f1, v) && beside(a, f2, v)));
                    let t = leaving(id, v)?;
                    // Tangent joins only, for now: a kink under the limit
                    // is a mitred corner (brief 58 step 3).
                    (side && t.dot(arriving) > limit && tol.parallel(t, arriving))
                        .then_some((id, t.dot(arriving)))
                })
                .collect();
            let [(n, _)] = next[..] else { break };
            out.insert(n);
            from = n;
            v = match model.edge(n) {
                Some(x) => x.other(v),
                None => break,
            };
            if crate::follow::chain(model, &out).is_none_or(|(_, _, closed)| closed) {
                out.remove(&n);
                break;
            }
        }
    }
    out
}

/// Whether `edges` (as the round will take them) turn sharply anywhere,
/// so that rounds meet there in a mitre.
pub(crate) fn bends(model: &Model, edges: &BTreeSet<EdgeId>) -> bool {
    let tol = model.tol();
    apart(model, edges).iter().any(|g| {
        let g = carried_on(model, g);
        let Some((points, pieces, closed)) = crate::follow::chain(model, &g) else {
            return false;
        };
        let n = pieces.len();
        let leaving = |k: usize, v: VertexId| -> Option<DVec3> {
            let x = model.edge(pieces[k])?;
            let (a, b) = (model.vertex(x.a), model.vertex(x.b));
            let t = x
                .curve
                .tangent_at(a, b, model.vertex(v))
                .normalize_or_zero();
            Some(if x.a == v { t } else { -t })
        };
        (0..n).filter(|i| closed || *i > 0).any(|i| {
            let prev = (i + n - 1) % n;
            match (leaving(prev, points[i]), leaving(i, points[i])) {
                (Some(a), Some(b)) => !(tol.parallel(a, b) && a.dot(b) < 0.0),
                _ => false,
            }
        })
    })
}

/// `edges` in groups that share no point.
fn apart(model: &Model, edges: &BTreeSet<EdgeId>) -> Vec<BTreeSet<EdgeId>> {
    let mut groups: Vec<(BTreeSet<VertexId>, BTreeSet<EdgeId>)> = Vec::new();
    for e in edges {
        let Some(x) = model.edge(*e) else { continue };
        let mut g = (BTreeSet::from([x.a, x.b]), BTreeSet::from([*e]));
        // Merge every group this edge touches.
        let mut i = 0;
        while i < groups.len() {
            if groups[i].0.contains(&x.a) || groups[i].0.contains(&x.b) {
                let (vs, es) = groups.remove(i);
                g.0.extend(vs);
                g.1.extend(es);
            } else {
                i += 1;
            }
        }
        groups.push(g);
    }
    groups.into_iter().map(|(_, es)| es).collect()
}

/// `edges` (one chain, open or closed) parted at its sharp turns: the runs
/// in order, each run's edges, whether the chain closes (the last run then
/// turns into the first), and the point each run ends at. None unless
/// every turn is at a point of three or four edges.
#[allow(clippy::type_complexity)]
fn parted(
    model: &Model,
    edges: &BTreeSet<EdgeId>,
) -> Option<(Vec<BTreeSet<EdgeId>>, bool, Vec<VertexId>)> {
    let (points, pieces, closed) = crate::follow::chain(model, edges)?;
    let tol = model.tol();
    let n = pieces.len();
    // The direction along piece k leaving point `v`.
    let leaving = |k: usize, v: VertexId| -> Option<DVec3> {
        let x = model.edge(pieces[k])?;
        let (a, b) = (model.vertex(x.a), model.vertex(x.b));
        let t = x
            .curve
            .tangent_at(a, b, model.vertex(v))
            .normalize_or_zero();
        Some(if x.a == v { t } else { -t })
    };
    // Turns: at point i, between piece i-1 and piece i.
    let turns: Vec<usize> = (0..n)
        .filter(|i| closed || *i > 0)
        .filter(|i| {
            let prev = (i + n - 1) % n;
            let (Some(a), Some(b)) = (leaving(prev, points[*i]), leaving(*i, points[*i])) else {
                return true;
            };
            !(tol.parallel(a, b) && a.dot(b) < 0.0)
        })
        .collect();
    // Three edges at a turn (a box's corner), or four where the faces
    // beside both runs turn there too (a Follow Me tube's bend: each side
    // face mitred where the path bends).
    for i in &turns {
        if !(3..=4).contains(&model.edges().filter(|(_, x)| x.has(points[*i])).count()) {
            return None;
        }
    }
    // A closed smooth chain is parted at every point: each join is a
    // mitre square to the chain, where both rounds meet edge to edge.
    let turns = if turns.is_empty() && closed {
        (0..n).collect()
    } else {
        turns
    };
    if turns.is_empty() {
        return Some((vec![edges.clone()], false, vec![*points.last()?]));
    }
    // Runs between turns (a closed chain starts at its first turn).
    let start = if closed { turns[0] } else { 0 };
    let mut runs = Vec::new();
    let mut ends = Vec::new();
    let mut run = BTreeSet::new();
    for j in 0..n {
        let k = (start + j) % n;
        if j > 0 && turns.contains(&k) {
            runs.push(std::mem::take(&mut run));
            ends.push(points[k]);
        }
        run.insert(pieces[k]);
    }
    runs.push(run);
    ends.push(if closed {
        points[start]
    } else {
        *points.last()?
    });
    Some((runs, closed, ends))
}

/// Round a chain with sharp turns by `r` (brief 58 rule 2): a round per
/// run between turns, neighbours meeting in a mitre on the plane halving
/// the turn, which both rounds must cut the same way (the turn's faces
/// mirror each other there, as at a box's corner or a tube's bend).
fn rolled_chain(
    model: &Model,
    edges: &BTreeSet<EdgeId>,
    r: f64,
    chamfer: bool,
) -> Option<(Model, Vec<FaceId>)> {
    chain_mitred(model, edges, r, chamfer, false)
        .or_else(|| (!chamfer).then(|| chain_mitred(model, edges, r, chamfer, true))?)
}

/// [`rolled_chain`], meeting in the plane halving each turn, or (`exact`)
/// on the surface where the two fillets really cut each other.
fn chain_mitred(
    model: &Model,
    edges: &BTreeSet<EdgeId>,
    r: f64,
    chamfer: bool,
    exact: bool,
) -> Option<(Model, Vec<FaceId>)> {
    let (runs, closed, ends) = parted(model, edges)?;
    if runs.len() < 2 {
        return None;
    }
    let m = runs.len();
    // Each run walked the chain's way: it ends where the next begins.
    let rollers: Vec<Roller> = (0..m)
        .map(|i| {
            if i + 1 < m || closed {
                Roller::new(model, &runs[i], r, chamfer, Some(ends[i]))
            } else {
                // The open chain's last run: it starts at the turn before.
                let ro = Roller::new(model, &runs[i], r, chamfer, Some(ends[i]))?;
                (ro.run.points[0] == ends[i - 1]).then_some(ro)
            }
        })
        .collect::<Option<_>>()?;
    if rollers.iter().any(|ro| ro.convex != rollers[0].convex) {
        return None;
    }
    let ranges: Vec<(f64, f64)> = rollers.iter().map(|ro| ro.range()).collect::<Option<_>>()?;
    let surfaces: Vec<NurbsSurface> = rollers
        .iter()
        .zip(&ranges)
        .map(|(ro, (lo, hi))| ro.fit(*lo, *hi))
        .collect::<Option<_>>()?;
    // The plane halving turn i (after run i).
    let exact_mitres: Vec<std::cell::OnceCell<Option<Surface>>> =
        (0..m).map(|_| std::cell::OnceCell::new()).collect();
    let mitre_plane = |i: usize| -> Option<Surface> {
        let (a, b) = (&rollers[i], &rollers[(i + 1) % m]);
        if exact {
            return exact_mitres[i].get_or_init(|| bisector(a, b, r)).clone();
        }
        let (p, ta) = a.run.at(model, a.n())?;
        let (_, tb) = b.run.at(model, 0.0)?;
        let normal = (ta + tb).normalize_or_zero();
        (normal != DVec3::ZERO).then(|| Surface::Plane(prism_math::Plane::new(p, normal)))
    };
    let mut rounds = Vec::new();
    for i in 0..m {
        let ro = &rollers[i];
        let (lo, hi) = ranges[i];
        let first = ro.sides.first()?;
        let last = ro.sides.last()?;
        let (start, start_end, start_mitre) = if i > 0 || closed {
            let k = (i + m - 1) % m;
            (
                ro.face_cut(&surfaces[i], &mitre_plane(k)?, 0, lo, hi)?,
                None,
                Some(k),
            )
        } else {
            let e = end_faces(
                model,
                ro.run.points[0],
                first[0],
                first[1],
                ro.run.pieces[0],
            )?;
            (
                ro.face_cut(&surfaces[i], &e.surface, 0, lo, hi)?,
                Some(e),
                None,
            )
        };
        let (end, end_end, end_mitre) = if i + 1 < m || closed {
            (
                ro.face_cut(&surfaces[i], &mitre_plane(i)?, 1, lo, hi)?,
                None,
                Some(i),
            )
        } else {
            let e = end_faces(
                model,
                *ro.run.points.last()?,
                last[0],
                last[1],
                *ro.run.pieces.last()?,
            )?;
            (
                ro.face_cut(&surfaces[i], &e.surface, 1, lo, hi)?,
                Some(e),
                None,
            )
        };
        if !(start.at(0) < end.at(0) && start.at(1) < end.at(1)) {
            return None;
        }
        rounds.push(Round {
            roller: ro,
            surface: surfaces[i].clone(),
            cuts: [start, end],
            ends: [start_end, end_end],
            mitre: [start_mitre, end_mitre],
        });
    }
    // Both rounds at each turn cut the same mitre curve.
    for i in 0..m {
        if i + 1 == m && !closed {
            break;
        }
        let j = (i + 1) % m;
        let (Cut::Face { curve: a, .. }, Cut::Face { curve: b, .. }) =
            (&rounds[i].cuts[1], &rounds[j].cuts[0])
        else {
            return None;
        };
        let near = |p: DVec3, c: &prism_geom::Nurbs| {
            (0..=64)
                .map(|k| c.eval(k as f64 / 64.0).distance(p))
                .fold(f64::INFINITY, f64::min)
        };
        for k in 0..=16 {
            let p = a.eval(k as f64 / 16.0);
            if near(p, b) > model.tol().dist * 0.5 + a.eval(0.0).distance(a.eval(1.0)) / 64.0 {
                return None;
            }
        }
    }
    put(model, &rounds, None)
}

/// Where two fillets meeting at a turn cut each other (brief 58 rule 3),
/// as a surface for both to be cut by: their balls' centre lines lie in
/// one plane (both run along the face they share, `r` in from it), and the
/// points `r` from both lie over the curve in that plane as far from one
/// centre line as from the other. That curve, fitted within a tenth of the
/// precision, swept square to the plane. For two straight runs it is the
/// plane halving the turn; along a curved run it bends. None where the
/// centre lines do not meet in one plane.
fn bisector(a: &Roller, b: &Roller, r: f64) -> Option<Surface> {
    let tol = a.model.tol();
    // Each centre line near the turn as a fine polyline (a thousand
    // pieces: well inside the precision for any bend a round can follow).
    let line = |ro: &Roller, from: f64, to: f64| -> Option<Vec<DVec3>> {
        (0..=1000)
            .map(|i| {
                ro.solve(from + (to - from) * i as f64 / 1000.0)
                    .map(|x| x.centre)
            })
            .collect()
    };
    let (_, ahi) = a.range()?;
    let (blo, _) = b.range()?;
    let pa = line(a, (a.n() - 1.0).max(0.0), ahi)?;
    let pb = line(b, blo, b.n().min(1.0))?;
    let near = |q: DVec3, pl: &[DVec3]| -> (f64, DVec3) {
        let mut best = (f64::INFINITY, DVec3::ZERO);
        for w in pl.windows(2) {
            let d = w[1] - w[0];
            let t = ((q - w[0]).dot(d) / d.length_squared().max(prism_math::tol::GUARD))
                .clamp(0.0, 1.0);
            let x = w[0] + d * t;
            let e = q.distance(x);
            if e < best.0 {
                best = (e, d);
            }
        }
        best
    };
    // Where the centre lines cross.
    let mut x = pa[pa.len() / 2];
    for _ in 0..64 {
        let to_b = closest(x, &pb);
        x = closest(to_b, &pa);
    }
    let xb = closest(x, &pb);
    if x.distance(xb) > tol.dist {
        return None;
    }
    let (_, ta) = near(x, &pa);
    let (_, tb) = near(x, &pb);
    let (ta, tb) = (ta.normalize_or_zero(), tb.normalize_or_zero());
    let d = ta.cross(tb).normalize_or_zero();
    let across = (ta + tb).normalize_or_zero();
    if d == DVec3::ZERO || across == DVec3::ZERO {
        return None;
    }
    // Both centre lines in the plane square to `d` through the crossing.
    if pa.iter().chain(&pb).any(|p| d.dot(*p - x).abs() > tol.dist) {
        return None;
    }
    let w = d.cross(across).normalize_or_zero();
    let reach = 3.0 * r;
    let gap = |q: DVec3| near(q, &pa).0 - near(q, &pb).0;
    let at = |v: f64| -> Option<DVec3> {
        let along = reach * (2.0 * v - 1.0);
        // At the crossing itself every point across is as far from both.
        if along.abs() <= tol.dist {
            return Some(x - d * reach);
        }
        let q0 = x + w * along;
        // The crossing of `gap` along `across` nearest the line through x.
        let steps = 64;
        let hs: Vec<f64> = (0..=steps)
            .map(|i| reach * (2.0 * i as f64 / steps as f64 - 1.0))
            .collect();
        let gs: Vec<f64> = hs.iter().map(|h| gap(q0 + across * *h)).collect();
        let (mut h0, mut h1, g0) = hs
            .windows(2)
            .zip(gs.windows(2))
            .filter(|(_, g)| g[0] == 0.0 || (g[0] < 0.0) != (g[1] < 0.0))
            .map(|(h, g)| (h[0], h[1], g[0]))
            .min_by(|p, q| p.0.abs().total_cmp(&q.0.abs()))?;
        let neg = g0 < 0.0;
        for _ in 0..100 {
            let m = (h0 + h1) / 2.0;
            if (gap(q0 + across * m) < 0.0) == neg {
                h0 = m;
            } else {
                h1 = m;
            }
        }
        Some(q0 + across * ((h0 + h1) / 2.0) - d * reach)
    };
    let fit = tol.dist * 0.1;
    let mut m = 2;
    let curve = loop {
        let knots = prism_geom::knots_over(
            3,
            &(0..=m).map(|i| i as f64 / m as f64).collect::<Vec<_>>(),
            &[],
        )?;
        for i in 0..=m * 4 {
            at(i as f64 / (m * 4) as f64)?;
        }
        let c = prism_geom::Nurbs::fitted(&|v| at(v).unwrap_or(DVec3::NAN), 3, knots)?;
        let worst = (0..m * 4)
            .map(|i| {
                let v = (i as f64 + 0.5) / (m * 4) as f64;
                at(v).map_or(f64::INFINITY, |p| c.eval(v).distance(p))
            })
            .fold(0.0, f64::max);
        if worst <= fit {
            break c;
        }
        if m > 256 {
            return None;
        }
        m *= 2;
    };
    let surface = NurbsSurface::extrusion(&curve, d * (2.0 * reach))?;
    Some(Surface::Nurbs(Patch::whole(surface)))
}

/// The point of polyline `pl` nearest `q`.
fn closest(q: DVec3, pl: &[DVec3]) -> DVec3 {
    let mut best = (f64::INFINITY, q);
    for w in pl.windows(2) {
        let d = w[1] - w[0];
        let t =
            ((q - w[0]).dot(d) / d.length_squared().max(prism_math::tol::GUARD)).clamp(0.0, 1.0);
        let x = w[0] + d * t;
        if q.distance(x) < best.0 {
            best = (q.distance(x), x);
        }
    }
    best.1
}

/// The round of `roller`, cut at the face across its start, and across its
/// end unless it ends at `corner`.
fn face_ended<'r, 'a>(roller: &'r Roller<'a>, corner: Option<&Corner>) -> Option<Round<'r, 'a>> {
    let model = roller.model;
    let points = &roller.run.points;
    let (first, last) = (roller.sides.first()?, roller.sides.last()?);
    // The ends first (cheap), then the round (not).
    let start_at = end_faces(model, points[0], first[0], first[1], roller.run.pieces[0])?;
    let end_at = match corner {
        Some(_) => None,
        None => Some(end_faces(
            model,
            *points.last()?,
            last[0],
            last[1],
            *roller.run.pieces.last()?,
        )?),
    };
    let (lo, hi) = roller.range()?;
    let surface = roller.fit(lo, hi)?;
    let start = roller.face_cut(&surface, &start_at.surface, 0, lo, hi)?;
    let end = match (corner, &end_at) {
        (Some(c), _) => Cut::Ball(roller.ball_cut(c.centre, lo, hi)?),
        (None, Some(g)) => roller.face_cut(&surface, &g.surface, 1, lo, hi)?,
        (None, None) => return None,
    };
    if !(start.at(0) < end.at(0) && start.at(1) < end.at(1)) {
        return None;
    }
    Some(Round {
        roller,
        surface,
        cuts: [start, end],
        ends: [Some(start_at), end_at],
        mitre: [None, None],
    })
}

/// Fillet three runs of `edges` that meet at one corner (three edges, all
/// of them rounded) with radius `r`: each round stops at the ball that
/// touches all three faces there, and a piece of that ball (a sphere,
/// exact) closes the corner (brief 56 step 5, rolling-ball corner).
pub(crate) fn fillet_corner(
    model: &Model,
    edges: &BTreeSet<EdgeId>,
    r: f64,
) -> Option<(Model, Vec<FaceId>)> {
    // The corner: a point where three or more of the edges meet (a box's
    // corner, a pyramid's apex), and no others.
    let mut count: std::collections::BTreeMap<VertexId, usize> = Default::default();
    for e in edges {
        let x = model.edge(*e)?;
        *count.entry(x.a).or_default() += 1;
        *count.entry(x.b).or_default() += 1;
    }
    let corners: Vec<VertexId> = count
        .iter()
        .filter(|(_, n)| **n >= 3)
        .map(|(v, _)| *v)
        .collect();
    let [v] = corners[..] else { return None };
    let n = count[&v];
    if model.edges().filter(|(_, x)| x.has(v)).count() != n {
        return None;
    }
    // The runs out of it.
    let mut runs: Vec<BTreeSet<EdgeId>> = Vec::new();
    for e in edges
        .iter()
        .filter(|e| model.edge(**e).is_some_and(|x| x.has(v)))
    {
        let mut run = BTreeSet::from([*e]);
        let mut at = model.edge(*e)?.other(v);
        loop {
            let next: Vec<EdgeId> = edges
                .iter()
                .filter(|f| !run.contains(f) && model.edge(**f).is_some_and(|x| x.has(at)))
                .copied()
                .collect();
            let [n] = next[..] else { break };
            if at == v {
                break;
            }
            run.insert(n);
            at = model.edge(n)?.other(at);
        }
        runs.push(run);
    }
    if runs.len() != n || runs.iter().map(|r| r.len()).sum::<usize>() != edges.len() {
        return None;
    }
    let rollers: Vec<Roller> = runs
        .iter()
        .map(|run| Roller::new(model, run, r, false, Some(v)))
        .collect::<Option<_>>()?;
    if rollers.iter().any(|x| x.convex != rollers[0].convex) {
        return None;
    }
    // The faces at the corner (one between each two rounds), and the ball
    // touching all of them: where one ball cannot (a lopsided point), not
    // here.
    let mut faces: BTreeSet<FaceId> = BTreeSet::new();
    for x in &rollers {
        faces.extend(x.sides.last()?.iter().copied());
    }
    let faces: Vec<FaceId> = faces.into_iter().collect();
    if faces.len() != n {
        return None;
    }
    let surfaces: Vec<Surface> = faces
        .iter()
        .map(|f| Some(model.face(*f)?.surface.clone()))
        .collect::<Option<_>>()?;
    let guess = rollers
        .iter()
        .map(|x| x.solve(x.n()).map(|b| b.centre))
        .collect::<Option<Vec<_>>>()?
        .iter()
        .fold(DVec3::ZERO, |s, c| s + *c)
        / n as f64;
    let centre = corner_ball(&surfaces, guess, r, rollers[0].sign)?;
    let corner = Corner {
        vertex: v,
        centre,
        touch: faces
            .iter()
            .zip(&surfaces)
            .map(|(f, s)| (*f, s.project(centre)))
            .collect(),
    };
    let rounds: Vec<Round> = rollers
        .iter()
        .map(|x| face_ended(x, Some(&corner)))
        .collect::<Option<_>>()?;
    put(model, &rounds, Some(&corner))
}

/// The ball of radius `r` touching all the `surfaces` (three or more;
/// signed distance `sign * r` from each), by Gauss-Newton steps from
/// `guess`. None if no ball touches them all.
fn corner_ball(surfaces: &[Surface], guess: DVec3, r: f64, sign: f64) -> Option<DVec3> {
    let mut c = guess;
    for _ in 0..60 {
        let f: Vec<f64> = surfaces.iter().map(|s| s.distance(c) - sign * r).collect();
        if f.iter().all(|x| x.abs() < r * 1e-13 + 1e-15) {
            break;
        }
        let g: Vec<DVec3> = surfaces
            .iter()
            .map(|s| s.normal_at(s.project(c)).normalize_or_zero())
            .collect();
        // The normal equations: (G^T G) step = G^T f.
        let mut m = prism_math::DMat3::ZERO;
        let mut rhs = DVec3::ZERO;
        for (gi, fi) in g.iter().zip(&f) {
            m += prism_math::DMat3::from_cols(*gi * gi.x, *gi * gi.y, *gi * gi.z);
            rhs += *gi * *fi;
        }
        if m.determinant().abs() < 1e-12 {
            return None;
        }
        c -= m.inverse() * rhs;
    }
    surfaces
        .iter()
        .all(|s| (s.distance(c) - sign * r).abs() <= r * 1e-9)
        .then_some(c)
}

/// The rounds put into the model in place of their runs' corners: each
/// side face's loop has the stretch along a run replaced by the line the
/// ball touches it along, each end face's the stretch round the run's end
/// by the round's end; at a `corner`, the lines of two rounds on one face
/// meet where the corner ball touches it, and a piece of that ball closes
/// the gap between the three rounds. The runs and the short pieces at their
/// ends go.
fn put(model: &Model, rounds: &[Round], corner: Option<&Corner>) -> Option<(Model, Vec<FaceId>)> {
    let tol = model.tol();
    let mut work = model.clone();
    let mut inner: BTreeSet<VertexId> = BTreeSet::new();
    for x in rounds {
        inner.extend(x.roller.run.points.iter().copied());
    }
    // Where the corner ball touches each face: a new point.
    let touch: Vec<(FaceId, VertexId)> = corner
        .map(|c| {
            c.touch
                .iter()
                .map(|(f, p)| (*f, work.add_vertex(*p)))
                .collect()
        })
        .unwrap_or_default();
    let touch_of = |f: FaceId| touch.iter().find(|(g, _)| *g == f).map(|(_, v)| *v);
    let mut made = Vec::new();
    // Per round: its loop, and the parts of its lines that end at the
    // corner (to cut those faces together).
    let mut at_corner: Vec<(FaceId, VertexId)> = Vec::new();
    // Each mitre's shared edge, and the parts of lines on the face both
    // rounds share there, which meet at the mitre's point on that face.
    let mut mitres: std::collections::BTreeMap<usize, EdgeId> = Default::default();
    let mut at_mitre: Vec<(FaceId, VertexId, VertexId)> = Vec::new();
    let mut loops: Vec<(Vec<VertexId>, Vec<EdgeId>, Vec<EdgeId>)> = Vec::new();
    for round in rounds {
        let ro = round.roller;
        let sides = &ro.sides;
        let surface = &round.surface;
        let [_, (v0, v1)] = surface.domain();
        let mut lines: Vec<Vec<Part>> = Vec::new();
        for (j, v) in [v0, v1].into_iter().enumerate() {
            let iso = surface.iso(0, v)?;
            let (from, to) = (round.cuts[0].at(j), round.cuts[1].at(j));
            let mut stops = vec![(from, crate::insert_point(&mut work, iso.eval(from), &tol))];
            for k in 1..sides.len() {
                if sides[k][j] == sides[k - 1][j] {
                    continue;
                }
                // The edge between the two faces at that join.
                let ef = work.edge_faces();
                let seam = work
                    .edges()
                    .find(|(id, x)| {
                        x.has(ro.run.points[k])
                            && ef.get(id).is_some_and(|fs| {
                                fs.contains(&sides[k][j]) && fs.contains(&sides[k - 1][j])
                            })
                    })
                    .map(|(id, _)| id)?;
                let x = work.edge(seam)?.clone();
                let (sa, sb) = (work.vertex(x.a), work.vertex(x.b));
                let gap = |u: f64| {
                    let p = iso.eval(u);
                    x.curve.closest_point(sa, sb, p).distance(p)
                };
                let (mut a, mut b) = (k as f64 - 0.5, k as f64 + 0.5);
                let g = (5f64.sqrt() - 1.0) / 2.0;
                for _ in 0..100 {
                    let (c, d) = (b - g * (b - a), a + g * (b - a));
                    if gap(c) < gap(d) {
                        b = d;
                    } else {
                        a = c;
                    }
                }
                let u = (a + b) / 2.0;
                if gap(u) > tol.dist * 0.5 {
                    return None;
                }
                stops.push((u, crate::insert_point(&mut work, iso.eval(u), &tol)));
            }
            let last = match &round.cuts[1] {
                Cut::Ball(_) => touch_of(sides.last()?[j])?,
                Cut::Face { .. } => crate::insert_point(&mut work, iso.eval(to), &tol),
            };
            stops.push((to, last));
            let iso = std::sync::Arc::new(iso);
            let mut parts = Vec::new();
            for w in stops.windows(2) {
                let ((ua, va), (ub, vb)) = (w[0], w[1]);
                if ub <= ua || va == vb || inner.contains(&va) || inner.contains(&vb) {
                    return None;
                }
                let face = sides[ro.piece((ua + ub) / 2.0)][j];
                let curve = prism_geom::Curve::Spline(prism_geom::Spline {
                    curve: iso.clone(),
                    t0: ua,
                    t1: ub,
                });
                work.add_curve_edge(va, vb, curve, None)?;
                parts.push((face, va, vb, ua, ub));
            }
            lines.push(parts);
        }
        // A side line that ends past the run's end, on the seam between
        // that side and the end face carried back (a wall the round runs
        // into, going on below it): the seam is carried back to it.
        // A line drawn on the end face, from the end point away from the
        // round, that a side line ends on carried back (a wall in two
        // faces): the line is carried back to it the same way, and the
        // round's end no longer crosses it.
        let mut ends = round.ends.clone();
        for (k, end) in round.ends.iter().enumerate() {
            let Some(end) = end else { continue };
            for (j, parts) in lines.iter().enumerate() {
                let (b, side) = if k == 0 {
                    (parts.first()?.1, sides.first()?[j])
                } else {
                    (parts.last()?.2, sides.last()?[j])
                };
                if let Some(line) = line_back(&mut work, end, b) {
                    if let Some(e) = &mut ends[k] {
                        e.lines.retain(|l| *l != line);
                    }
                    continue;
                }
                seam_back(&mut work, end, side, b)?;
            }
        }
        let corners = [
            lines[0].first()?.1,
            lines[0].last()?.2,
            lines[1].last()?.2,
            lines[1].first()?.1,
        ];
        let distinct: BTreeSet<VertexId> = corners.iter().copied().collect();
        if distinct.len() != 4 {
            return None;
        }
        // Each end: its pieces from one side's line to the other's (more
        // than one where lines drawn on the end face cross it).
        // A mitre's edge: made by the first of its two rounds, shared by
        // the second (whose cut lies on it, checked when the cuts were made).
        let mut mitred = |work: &mut Model,
                          k: usize,
                          curve: &prism_geom::Nurbs,
                          a: VertexId,
                          b: VertexId|
         -> Option<Vec<(VertexId, EdgeId)>> {
            if let Some(e) = mitres.get(&k) {
                let x = work.edge(*e)?;
                return (x.has(a) && x.has(b) && a != b).then_some(vec![(a, *e)]);
            }
            let e = work.add_curve_edge(
                a,
                b,
                prism_geom::Curve::Spline(prism_geom::Spline::whole(curve.clone())),
                None,
            )?;
            mitres.insert(k, e);
            Some(vec![(a, e)])
        };
        let a0 = match (&round.cuts[0], &ends[0], round.mitre[0]) {
            (Cut::Face { curve, .. }, Some(end), _) => {
                end_pieces(&mut work, curve, corners[0], corners[3], end, &tol)?
            }
            (Cut::Face { curve, .. }, None, Some(k)) => {
                mitred(&mut work, k, curve, corners[0], corners[3])?
            }
            _ => return None,
        };
        let a1 = match (&round.cuts[1], &ends[1]) {
            (Cut::Face { curve, .. }, Some(end)) => {
                end_pieces(&mut work, curve, corners[1], corners[2], end, &tol)?
            }
            (Cut::Face { curve, .. }, None) => {
                mitred(&mut work, round.mitre[1]?, curve, corners[1], corners[2])?
            }
            (Cut::Ball(_), _) => {
                // The great circle of the corner ball between the two
                // points it touches this round's faces at, the short way.
                let c = corner?.centre;
                let (p, q) = (work.vertex(corners[1]), work.vertex(corners[2]));
                let axis = (p - c).cross(q - c).normalize_or_zero();
                let arc = prism_geom::Curve::Arc {
                    centre: c,
                    axis,
                    radius: ro.r,
                };
                vec![(
                    corners[1],
                    work.add_curve_edge(corners[1], corners[2], arc, None)?,
                )]
            }
        };
        let edge_of = |w: &Model, a: VertexId, b: VertexId| -> Option<EdgeId> {
            w.edges()
                .find(|(_, x)| x.has(a) && x.has(b) && x.curve.is_spline())
                .map(|(id, _)| id)
        };
        // The faces beside the run, cut along its lines: a part ending at
        // the corner waits for the other round's part on that face.
        for parts in &lines {
            for (face, a, b, ..) in parts {
                if matches!(round.cuts[1], Cut::Ball(_)) && touch_of(*face) == Some(*b) {
                    at_corner.push((*face, *a));
                    continue;
                }
                // At a mitre, on the face both rounds share: the line ends
                // inside that face, where the other round's line goes on.
                let on = |v: VertexId| work.face(*face).is_some_and(|f| f.uses_vertex(v));
                if round.mitre.iter().any(Option::is_some) && !(on(*a) && on(*b)) {
                    at_mitre.push((*face, *a, *b));
                    continue;
                }
                cut_corner(&mut work, *face, *a, *b, &[], &inner)?;
            }
        }
        for (end, pieces, to) in [(&ends[0], &a0, corners[3]), (&ends[1], &a1, corners[2])] {
            let Some(end) = end else { continue };
            // An open end has no face across it: the round's end is a border.
            if end.faces.is_empty() {
                continue;
            }
            let through: BTreeSet<VertexId> = [end.vertex].into();
            for (k, (a, _)) in pieces.iter().enumerate() {
                let b = pieces.get(k + 1).map_or(to, |(b, _)| *b);
                // The end face this piece lies in: the one round both ends.
                let face = end.faces.iter().copied().find(|f| {
                    work.face(*f)
                        .is_some_and(|x| x.uses_vertex(*a) && x.uses_vertex(b))
                })?;
                cut_corner(&mut work, face, *a, b, &[], &through)?;
            }
        }
        // The round's loop: along side 1, across the far end, back along
        // side 2, across the near end.
        let mut outer = Vec::new();
        let mut loop_edges = Vec::new();
        for (_, a, b, ..) in &lines[0] {
            outer.push(*a);
            loop_edges.push(edge_of(&work, *a, *b)?);
        }
        for (v, e) in &a1 {
            outer.push(*v);
            loop_edges.push(*e);
        }
        for (_, a, b, ..) in lines[1].iter().rev() {
            outer.push(*b);
            loop_edges.push(edge_of(&work, *a, *b)?);
        }
        // The start's pieces run from side 0 to side 1: walked back.
        let mut back = Vec::new();
        for (k, (_, e)) in a0.iter().enumerate().rev() {
            let to = a0.get(k + 1).map_or(corners[3], |(b, _)| *b);
            back.push((to, *e));
        }
        for (v, e) in back {
            outer.push(v);
            loop_edges.push(e);
        }
        let ends: BTreeSet<EdgeId> = a0.iter().chain(&a1).map(|(_, e)| *e).collect();
        let soft: Vec<EdgeId> = loop_edges
            .iter()
            .copied()
            .filter(|e| !ends.contains(e))
            .collect();
        loops.push((outer, loop_edges, soft));
    }
    // Each face rounds share at mitres: their lines on it join at the
    // mitres' points, into a path from the face's loop back to it, or a
    // whole new loop (a box's top inside four mitred rounds).
    let faces: BTreeSet<FaceId> = at_mitre.iter().map(|(f, ..)| *f).collect();
    for f in faces {
        let mut parts: Vec<(VertexId, VertexId)> = at_mitre
            .iter()
            .filter(|(g, ..)| *g == f)
            .map(|(_, a, b)| (*a, *b))
            .collect();
        let on = |w: &Model, v: VertexId| w.face(f).is_some_and(|x| x.uses_vertex(v));
        // Walk the parts end to end from one on the loop, else from any.
        let start = parts
            .iter()
            .flat_map(|(a, b)| [*a, *b])
            .find(|v| on(&work, *v))
            .or(parts.first().map(|p| p.0))?;
        let mut path = vec![start];
        while !parts.is_empty() {
            let at = *path.last()?;
            let k = parts.iter().position(|(a, b)| *a == at || *b == at)?;
            let (a, b) = parts.remove(k);
            path.push(if a == at { b } else { a });
        }
        if path.first() == path.last() && !on(&work, start) {
            // A whole new loop: in place of the loop round the runs, turning
            // the same way about the face's normal.
            path.pop();
            let x = work.face(f)?.clone();
            let n = x.surface.normal_at(work.vertex(path[0]));
            let turn = |vs: &[VertexId]| {
                let p: Vec<DVec3> = vs.iter().map(|v| work.vertex(*v)).collect();
                (0..p.len())
                    .map(|i| p[i].cross(p[(i + 1) % p.len()]))
                    .fold(DVec3::ZERO, |a, b| a + b)
                    .dot(n)
            };
            let loops: Vec<Vec<VertexId>> = x.loops().cloned().collect();
            let k = loops
                .iter()
                .position(|l| l.iter().any(|v| inner.contains(v)))?;
            if (turn(&path) > 0.0) != (turn(&loops[k]) > 0.0) {
                path.reverse();
            }
            work.edit_face(f, |g| {
                if k == 0 {
                    g.outer = path;
                } else {
                    g.holes[k - 1] = path;
                }
            });
        } else {
            let (a, b) = (*path.first()?, *path.last()?);
            if !(on(&work, a) && on(&work, b)) {
                return None;
            }
            cut_corner(&mut work, f, a, b, &path[1..path.len() - 1], &inner)?;
        }
    }
    // Each face at the corner: the two rounds' lines on it meet where the
    // ball touches it.
    if let Some(c) = corner {
        for (f, t) in &touch {
            let ends: Vec<VertexId> = at_corner
                .iter()
                .filter(|(g, _)| g == f)
                .map(|(_, a)| *a)
                .collect();
            let [a, b] = ends[..] else { return None };
            let through: BTreeSet<VertexId> = inner.iter().copied().chain([c.vertex]).collect();
            cut_corner(&mut work, *f, a, b, &[*t], &through)?;
        }
    }
    // What no face uses now goes: the runs, the short pieces at their ends
    // and joins, and their points.
    let used: BTreeSet<EdgeId> = work
        .faces()
        .flat_map(|(_, f)| f.edge_ids().collect::<Vec<_>>())
        .collect();
    let loose: Vec<EdgeId> = work
        .edges()
        .filter(|(id, x)| !used.contains(id) && inner.iter().any(|v| x.has(*v)))
        .map(|(id, _)| id)
        .collect();
    for e in loose {
        work.remove_edge(e);
    }
    for v in &inner {
        if work.edges().any(|(_, x)| x.has(*v)) {
            return None;
        }
        work.remove_vertex(*v);
    }
    let paint = {
        let s = &rounds.first()?.roller.sides[0];
        let get = |f: FaceId| model.face(f).map(|x| x.paint).unwrap_or_default();
        let (p1, p2) = (get(s[0]), get(s[1]));
        if p1.is_default() { p2 } else { p1 }
    };
    let convex = rounds.first()?.roller.convex;
    let mut softened: Vec<EdgeId> = Vec::new();
    for (round, (outer, loop_edges, soft)) in rounds.iter().zip(loops) {
        let id = work.add_face(Face::with_edges(
            outer,
            vec![],
            Surface::Nurbs(Patch::whole(round.surface.clone())),
            vec![loop_edges],
        ));
        // Facing out of the solid: away from the ball at an outside edge,
        // toward it at an inside one.
        let middle = round
            .roller
            .solve((round.cuts[0].at(0) + round.cuts[1].at(0)) / 2.0)?;
        let mid = round_point(&middle, 0.5);
        let face_n = work.face(id)?.surface.normal_at(mid);
        let out = if convex {
            mid - middle.centre
        } else {
            middle.centre - mid
        };
        if face_n.dot(out) < 0.0 {
            work.edit_face(id, |f| f.reverse());
        }
        work.edit_face(id, |f| f.paint = paint);
        softened.extend(soft);
        made.push(id);
    }
    // A mitre where the chain carries on smoothly (a closed smooth run's
    // joins) is a seam inside one surface: soft.
    for (k, e) in &mitres {
        let (a, b) = (&rounds[*k].roller, &rounds[(*k + 1) % rounds.len()].roller);
        let (_, ta) = a.run.at(model, a.n())?;
        let (_, tb) = b.run.at(model, 0.0)?;
        if tol.parallel(ta, tb) && ta.dot(tb) > 0.0 {
            work.set_soft(*e, true, true);
        }
    }
    // The piece of the corner ball between the rounds' ends: each round's
    // end an arc between two of the points the ball touches the faces at.
    if let Some(c) = corner {
        let arcs: Vec<EdgeId> = work
            .edges()
            .filter(|(_, x)| matches!(x.curve, prism_geom::Curve::Arc { centre, .. } if centre.distance(c.centre) <= tol.dist))
            .filter(|(_, x)| touch.iter().any(|(_, t)| x.has(*t)))
            .map(|(id, _)| id)
            .collect();
        if arcs.len() != touch.len() {
            return None;
        }
        // The arcs end to end, round the piece.
        let mut ts: Vec<VertexId> = vec![touch.first()?.1];
        let mut loop_edges: Vec<EdgeId> = Vec::new();
        while loop_edges.len() < arcs.len() {
            let at = *ts.last()?;
            let e = arcs
                .iter()
                .copied()
                .find(|e| !loop_edges.contains(e) && work.edge(*e).is_some_and(|x| x.has(at)))?;
            loop_edges.push(e);
            ts.push(work.edge(e)?.other(at));
        }
        if ts.pop() != ts.first().copied() {
            return None;
        }
        // Its axis square to the way the piece faces, so the piece lies
        // round the sphere's equator, never over a pole (a pyramid's apex
        // straight up).
        let towards = work
            .vertices()
            .filter(|(v, _)| ts.contains(v))
            .fold(DVec3::ZERO, |s, (_, p)| s + (p - c.centre))
            .normalize_or_zero();
        let sphere = prism_geom::Sphere {
            centre: c.centre,
            axis: towards.any_orthonormal_vector(),
            radius: rounds.first()?.roller.r,
            outward: convex,
        };
        let id = work.add_face(Face::with_edges(
            ts.clone(),
            vec![],
            Surface::Sphere(sphere),
            vec![loop_edges],
        ));
        // The loop turns counter-clockwise about the way the face points.
        let p: Vec<DVec3> = ts.iter().map(|t| work.vertex(*t)).collect();
        let mid = p.iter().fold(DVec3::ZERO, |s, q| s + *q) / p.len() as f64;
        let around = (0..p.len())
            .map(|i| (p[i] - mid).cross(p[(i + 1) % p.len()] - mid))
            .fold(DVec3::ZERO, |s, x| s + x);
        let facing = if convex {
            mid - c.centre
        } else {
            c.centre - mid
        };
        if around.dot(facing) < 0.0 {
            work.edit_face(id, |f| {
                f.reverse();
                f.surface = Surface::Sphere(sphere);
            });
        }
        work.edit_face(id, |f| f.paint = paint);
        made.push(id);
    }
    // The lines along a round's sides are soft only where it meets the
    // face beside it within the tolerance's angle (owner, 2026-12-04): a
    // fillet's, which is tangent; a chamfer's meets at an angle, hard.
    for e in softened {
        if meets_smoothly(&work, e) {
            work.set_soft(e, true, true);
        }
    }
    crate::check::problems(&work)
        .is_empty()
        .then_some((work, made))
}

/// Whether the two faces at edge `e` meet without a crease there, at its
/// middle: their normals within the tolerance's angle (`PARALLEL_MAX`,
/// the widest the parallel test ever allows; a fitted round is tangent
/// to well within it).
pub(crate) fn meets_smoothly(model: &Model, e: EdgeId) -> bool {
    let Some(fs) = model.edge_faces().get(&e).cloned() else {
        return false;
    };
    let [f, g] = fs[..] else { return false };
    let pts = model.edge_points(e);
    let Some(mid) = pts.get(pts.len() / 2).copied() else {
        return false;
    };
    let (Some(a), Some(b)) = (model.face(f), model.face(g)) else {
        return false;
    };
    let (na, nb) = (a.surface.normal_at(mid), b.surface.normal_at(mid));
    na.cross(nb).length() < prism_math::tol::PARALLEL_MAX && na.dot(nb) > 0.0
}

/// A round's end cut `curve` (from `from`, at 0, to `to`, at 1) put in as
/// edges: in pieces where it crosses `end`'s lines, each line split there
/// (its stretch toward the corner then goes with the corner). The pieces
/// in order, each by its first point.
fn end_pieces(
    work: &mut Model,
    curve: &prism_geom::Nurbs,
    from: VertexId,
    to: VertexId,
    end: &End,
    tol: &prism_math::Tol,
) -> Option<Vec<(VertexId, EdgeId)>> {
    let curve = std::sync::Arc::new(curve.clone());
    let (t0, t1) = curve.domain();
    let mut stops: Vec<(f64, DVec3)> = Vec::new();
    for line in &end.lines {
        let x = work.edge(*line)?.clone();
        let (a, b) = (work.vertex(x.a), work.vertex(x.b));
        let gap = |t: f64| {
            let p = curve.eval(t);
            x.curve.closest_point(a, b, p).distance(p)
        };
        let steps = 256;
        let best = (0..=steps)
            .map(|i| t0 + (t1 - t0) * i as f64 / steps as f64)
            .min_by(|p, q| gap(*p).total_cmp(&gap(*q)))?;
        let h = (t1 - t0) / steps as f64;
        let (mut lo, mut hi) = ((best - h).max(t0), (best + h).min(t1));
        let g = (5f64.sqrt() - 1.0) / 2.0;
        for _ in 0..100 {
            let (c, d) = (hi - g * (hi - lo), lo + g * (hi - lo));
            if gap(c) < gap(d) {
                hi = d;
            } else {
                lo = c;
            }
        }
        let t = (lo + hi) / 2.0;
        if gap(t) > tol.dist * 0.5 || t <= t0 || t >= t1 {
            return None;
        }
        stops.push((t, curve.eval(t)));
    }
    stops.sort_by(|p, q| p.0.total_cmp(&q.0));
    let mut points = vec![(t0, from)];
    for (t, p) in stops {
        points.push((t, crate::insert_point(work, p, tol)));
    }
    points.push((t1, to));
    let mut out = Vec::new();
    for w in points.windows(2) {
        let ((ta, va), (tb, vb)) = (w[0], w[1]);
        if va == vb {
            return None;
        }
        let piece = prism_geom::Curve::Spline(prism_geom::Spline {
            curve: curve.clone(),
            t0: ta,
            t1: tb,
        });
        out.push((va, work.add_curve_edge(va, vb, piece, None)?));
    }
    Some(out)
}

/// A part of a line the ball touches a side along: its face, its two
/// ends, and its range along the round.
type Part = (FaceId, VertexId, VertexId, f64, f64);

/// Point `b` (where a side line of a round ends, on face `side`) when it
/// is not on that face's loop: it lies on the straight seam between `side`
/// and an end face, carried back past the end point (a wall the round runs
/// into that goes on below it). The seam then runs from `b`, which takes
/// the end point's place in both faces. None if `b` is off the loop and
/// not on such a seam.
fn seam_back(work: &mut Model, end: &End, side: FaceId, b: VertexId) -> Option<()> {
    if work.face(side)?.uses_vertex(b) {
        return Some(());
    }
    let v = end.vertex;
    let tol = work.tol();
    let ef = work.edge_faces();
    let (pv, pb) = (work.vertex(v), work.vertex(b));
    let (w, wall) = work.edges().find_map(|(id, x)| {
        if !x.has(v) || !matches!(x.curve, prism_geom::Curve::Line) {
            return None;
        }
        let fs = ef.get(&id)?;
        let wall = *fs.iter().find(|f| end.faces.contains(f))?;
        if !fs.contains(&side) {
            return None;
        }
        let w = x.other(v);
        let (back, out) = (pv - work.vertex(w), pb - pv);
        (out.length() > tol.dist
            && tol.parallel_over(back.normalize(), out.normalize(), out.length())
            && back.dot(out) > 0.0)
            .then_some((w, wall))
    })?;
    work.add_curve_edge(b, w, prism_geom::Curve::Line, None)?;
    for f in [side, wall] {
        work.edit_face(f, |g| {
            for x in g.outer.iter_mut().chain(g.holes.iter_mut().flatten()) {
                if *x == v {
                    *x = b;
                }
            }
        });
    }
    Some(())
}

/// A straight line drawn on the end face from its end point (between two
/// end faces) whose carrying on back past the end point reaches `b`: the
/// line then runs from `b`, which takes the end point's place in both its
/// faces. The line, if so.
fn line_back(work: &mut Model, end: &End, b: VertexId) -> Option<EdgeId> {
    let v = end.vertex;
    let tol = work.tol();
    let (pv, pb) = (work.vertex(v), work.vertex(b));
    let (line, w) = end.lines.iter().find_map(|id| {
        let x = work.edge(*id)?;
        if !matches!(x.curve, prism_geom::Curve::Line) {
            return None;
        }
        let w = x.other(v);
        let (back, out) = (pv - work.vertex(w), pb - pv);
        (out.length() > tol.dist
            && tol.parallel_over(back.normalize(), out.normalize(), out.length())
            && back.dot(out) > 0.0)
            .then_some((*id, w))
    })?;
    // Nothing else may lie on the way from the end point to `b`.
    let seg = prism_geom::Curve::Line;
    if work
        .vertices()
        .any(|(id, p)| id != v && id != b && seg.closest_point(pv, pb, p).distance(p) <= tol.dist)
    {
        return None;
    }
    let faces: Vec<FaceId> = work.edge_faces().get(&line)?.clone();
    work.add_curve_edge(b, w, prism_geom::Curve::Line, None)?;
    for f in faces {
        work.edit_face(f, |g| {
            for l in std::iter::once(&mut g.outer).chain(g.holes.iter_mut()) {
                for x in l.iter_mut() {
                    if *x == v {
                        *x = b;
                    }
                }
                // `b` may be beside `v` already (on the face's loop).
                l.dedup();
                while l.len() > 1 && l.first() == l.last() {
                    l.pop();
                }
            }
        });
    }
    Some(line)
}

/// In face `face`, the stretch of a loop between `a` and `b` that passes
/// a point of `through` replaced by the new edge joining them (or by a
/// path through the points `mid`, in order from `a` to `b`). The face finds its sides' edges by their ends.
fn cut_corner(
    work: &mut Model,
    face: FaceId,
    a: VertexId,
    b: VertexId,
    mid: &[VertexId],
    through: &BTreeSet<VertexId>,
) -> Option<()> {
    let f = work.face(face)?.clone();
    let loops: Vec<Vec<VertexId>> = f.loops().cloned().collect();
    for (k, vs) in loops.iter().enumerate() {
        let n = vs.len();
        let (Some(ia), Some(ib)) = (
            vs.iter().position(|v| *v == a),
            vs.iter().position(|v| *v == b),
        ) else {
            continue;
        };
        // The stretch from `from` forward to `to`, ends included.
        let stretch = |from: usize, to: usize| -> Vec<usize> {
            let mut out = vec![from];
            let mut i = from;
            while i != to {
                i = (i + 1) % n;
                out.push(i);
            }
            out
        };
        let passes = |idx: &[usize]| {
            idx[1..idx.len() - 1]
                .iter()
                .any(|i| through.contains(&vs[*i]))
        };
        let (ab, ba) = (stretch(ia, ib), stretch(ib, ia));
        // Keep the stretch that does not pass the corner, and close it.
        // The stretch kept, and whether it runs from `a` to `b` (the new
        // points then close it from `b` back to `a`).
        let (keep, forward) = if passes(&ab) && !passes(&ba) {
            (ba, false)
        } else if passes(&ba) && !passes(&ab) {
            (ab, true)
        } else if (ab.len() == 2 || ba.len() == 2) && mid.is_empty() {
            // Side by side already (a seam carried back to `b`): only the
            // edge joining them is new.
            work.relink_face(face);
            return Some(());
        } else {
            return None;
        };
        let mut verts: Vec<VertexId> = keep.iter().map(|i| vs[*i]).collect();
        if forward {
            verts.extend(mid.iter().rev().copied());
        } else {
            verts.extend(mid.iter().copied());
        }
        work.edit_face(face, |g| {
            if k == 0 {
                g.outer = verts;
            } else {
                g.holes[k - 1] = verts;
            }
        });
        return Some(());
    }
    None
}

/// Brief 56 step 5: the small flat face that cuts off a point where four
/// or more rounds meet (a pyramid's apex) made a smooth dome instead, that
/// leaves each face and round round it at that one's own slope (so it
/// meets them tangentially). Over the flat face's plane, its height is a
/// blend of one slope per side: each side's slope times the distance from
/// that side, weighted to count alone near its own side (a transfinite
/// blend), so along each side it is flat on the plane and rises at that
/// side's slope. Fitted as a NURBS patch, within a tenth of the precision
/// along its sides; the face keeps its edges. False, changing nothing, if
/// it cannot be made.
pub(crate) fn dome(model: &mut Model, face: FaceId) -> bool {
    let Some(made) = domed(model, face) else {
        return false;
    };
    *model = made;
    true
}

/// A curve as a height above its chord: points along the chord (distance
/// along, height, rise per unit along).
struct Graph {
    along: DVec3,
    up: DVec3,
    len: f64,
    rows: Vec<(f64, f64, f64)>,
}

impl Graph {
    /// The height and rise at `x` along the chord.
    fn at(&self, x: f64) -> (f64, f64) {
        let first = self.rows[0];
        let last = *self.rows.last().unwrap_or(&first);
        if x <= first.0 {
            return (first.1 + first.2 * (x - first.0), first.2);
        }
        if x >= last.0 {
            return (last.1 + last.2 * (x - last.0), last.2);
        }
        let i = self
            .rows
            .partition_point(|r| r.0 <= x)
            .clamp(1, self.rows.len() - 1)
            - 1;
        let (a, b) = (self.rows[i], self.rows[i + 1]);
        let w = b.0 - a.0;
        let t = (x - a.0) / w;
        let (t2, t3) = (t * t, t * t * t);
        let y = (2.0 * t3 - 3.0 * t2 + 1.0) * a.1
            + (t3 - 2.0 * t2 + t) * w * a.2
            + (-2.0 * t3 + 3.0 * t2) * b.1
            + (t3 - t2) * w * b.2;
        let dy = ((6.0 * t2 - 6.0 * t) * a.1
            + (3.0 * t2 - 4.0 * t + 1.0) * w * a.2
            + (-6.0 * t2 + 6.0 * t) * b.1
            + (3.0 * t2 - 2.0 * t) * w * b.2)
            / w;
        (y, dy)
    }
}

fn domed(model: &Model, face: FaceId) -> Option<Model> {
    let tol = model.tol();
    let f = model.face(face)?;
    if !f.holes.is_empty() {
        return None;
    }
    let plane = *f.plane()?;
    let n = plane.normal;
    let ef = model.edge_faces();
    // Each side: its ends, curve, and the face beside it.
    struct Side {
        edge: EdgeId,
        a: DVec3,
        b: DVec3,
        curve: prism_geom::Curve,
        other: Surface,
    }
    let mut sides = Vec::new();
    for e in f.edge_ids() {
        let x = model.edge(e)?;
        let other = *ef.get(&e)?.iter().find(|g| **g != face)?;
        sides.push(Side {
            edge: e,
            a: model.vertex(x.a),
            b: model.vertex(x.b),
            curve: x.curve.clone(),
            other: model.face(other)?.surface.clone(),
        });
    }
    if sides.len() < 3 {
        return None;
    }
    // Each side's slope (the face beside it carried on across it, rising
    // per unit in), read at points along it once, between them read off a
    // smooth curve through those.
    const STEPS: usize = 32;
    let mut slopes: Vec<Vec<(DVec3, f64)>> = Vec::new();
    for s in &sides {
        let mut row = Vec::new();
        for i in 0..=STEPS {
            let b = s.curve.point(s.a, s.b, i as f64 / STEPS as f64);
            let inward = into_face(model, face, s.edge, b)?;
            let tau = s.curve.tangent_at(s.a, s.b, b).normalize_or_zero();
            let ng = s.other.normal_at(b).normalize_or_zero();
            let mut w = tau.cross(ng).normalize_or_zero();
            if w.dot(inward) < 0.0 {
                w = -w;
            }
            let ahead = w.dot(inward);
            if ahead < 0.05 {
                return None;
            }
            row.push((b, w.dot(n) / ahead));
        }
        slopes.push(row);
    }
    // Each curved side as a height above its chord, read at points along
    // the chord once (with its rise), between them by cubic Hermite steps;
    // past the chord's ends carried on straight.
    let mut graphs: Vec<Option<Graph>> = Vec::new();
    for s in &sides {
        if matches!(
            s.curve,
            prism_geom::Curve::Line | prism_geom::Curve::Arc { .. }
        ) {
            graphs.push(None);
            continue;
        }
        let len = s.a.distance(s.b);
        let along = (s.b - s.a) / len;
        let mid = s.curve.point(s.a, s.b, 0.5);
        let mut up = n.cross(along);
        if up.dot(into_face(model, face, s.edge, mid)?) < 0.0 {
            up = -up;
        }
        const K: usize = 256;
        let h = 1e-6;
        let mut rows: Vec<(f64, f64, f64)> = Vec::new();
        for i in 0..=K {
            let t = i as f64 / K as f64;
            let p = s.curve.point(s.a, s.b, t);
            let (p0, p1) = (
                s.curve.point(s.a, s.b, (t - h).max(0.0)),
                s.curve.point(s.a, s.b, (t + h).min(1.0)),
            );
            let dc = p1 - p0;
            let ds = dc.dot(along);
            if ds <= 0.0 {
                return None;
            }
            rows.push(((p - s.a).dot(along), (p - s.a).dot(up), dc.dot(up) / ds));
        }
        if rows.windows(2).any(|w| w[1].0 <= w[0].0) {
            return None;
        }
        graphs.push(Some(Graph {
            along,
            up,
            len,
            rows,
        }));
    }
    let slope_at = |k: usize, b: DVec3| -> f64 {
        let row = &slopes[k];
        // Where along the side `b` is: on the nearest stretch between two
        // read points.
        let i = (0..STEPS)
            .min_by(|x, y| {
                let d = |j: usize| {
                    let (p, q) = (row[j].0, row[j + 1].0);
                    let t = ((b - p).dot(q - p) / (q - p).length_squared()).clamp(0.0, 1.0);
                    (p + (q - p) * t).distance(b)
                };
                d(*x).total_cmp(&d(*y))
            })
            .unwrap_or(0);
        let (p, q) = (row[i].0, row[i + 1].0);
        let t = ((b - p).dot(q - p) / (q - p).length_squared()).clamp(0.0, 1.0);
        // Catmull-Rom through the read slopes.
        let y = |j: isize| row[j.clamp(0, STEPS as isize) as usize].1;
        let j = i as isize;
        let (y0, y1, y2, y3) = (y(j - 1), y(j), y(j + 1), y(j + 2));
        let t2 = t * t;
        0.5 * (2.0 * y1
            + (y2 - y0) * t
            + (2.0 * y0 - 5.0 * y1 + 4.0 * y2 - y3) * t2
            + (3.0 * y1 - y0 - 3.0 * y2 + y3) * t2 * t)
    };
    // At `x` in the plane, for side `s`: its nearest point, the signed
    // distance in from it, and its slope there (the face beside it carried
    // on across the side, rising per unit in).
    let near = |s: &Side, x: DVec3| -> Option<(f64, f64)> {
        let (b, d, foot) = match &s.curve {
            // The nearest point on the whole line or circle the side lies
            // on (not stopping at its ends, so the distance is smooth).
            prism_geom::Curve::Line => {
                let t = (s.b - s.a).normalize_or_zero();
                let b = s.a + t * (x - s.a).dot(t);
                let inward = into_face(model, face, s.edge, b)?;
                (b, (x - b).dot(inward), None)
            }
            prism_geom::Curve::Arc {
                centre,
                axis,
                radius,
            } => {
                let w = x - *centre;
                let w = (w - *axis * w.dot(*axis)).normalize_or_zero();
                if w == DVec3::ZERO {
                    return None;
                }
                let b = *centre + w * *radius;
                let inward = into_face(model, face, s.edge, b)?;
                (b, (x - b).dot(inward), None)
            }
            // A curve: as the height above its chord, over the chord (a
            // smooth function, nought along the curve), scaled to the
            // distance square to it there; read off the table made for it.
            _ => {
                let k = sides.iter().position(|x| x.edge == s.edge)?;
                let g = graphs[k].as_ref()?;
                let along = (x - s.a).dot(g.along);
                let (y, rise) = g.at(along);
                let b = s.a + g.along * along + g.up * y;
                let d = ((x - s.a).dot(g.up) - y) / (1.0 + rise * rise).sqrt();
                (
                    b,
                    d,
                    Some(
                        s.a + g.along * along.clamp(0.0, g.len)
                            + g.up * g.at(along.clamp(0.0, g.len)).0,
                    ),
                )
            }
        };
        // The slope where the side is: at the nearest point of the side
        // itself (past its ends, the slope at the end).
        let b = foot.unwrap_or_else(|| s.curve.closest_point(s.a, s.b, b));
        let k = sides.iter().position(|x| x.edge == s.edge)?;
        let slope = slope_at(k, b);
        // Trimmed to the side itself (Rvachev): nought only along the side,
        // not along the line or curve it lies on carried on past its ends;
        // the distance still, near the side.
        let half = s.a.distance(s.b) / 2.0;
        let trim = (half * half - (x - (s.a + s.b) / 2.0).length_squared()) / (2.0 * half);
        let cut = ((trim * trim + d.powi(4)).sqrt() - trim) / 2.0;
        Some(((d * d + cut * cut).sqrt(), slope))
    };
    let height = |x: DVec3| -> f64 {
        let got: Vec<(f64, f64)> = sides.iter().filter_map(|s| near(s, x)).collect();
        if got.len() != sides.len() {
            return f64::NAN;
        }
        // On a side (and at a corner, where two meet): nought.
        if got.iter().any(|(d, _)| d.abs() <= tol.dist * 1e-6) {
            return 0.0;
        }
        let eps = 1e-300;
        let (mut top, mut bottom) = (0.0, 0.0);
        for (k, (d, slope)) in got.iter().enumerate() {
            let w: f64 = got
                .iter()
                .enumerate()
                .filter(|(j, _)| *j != k)
                .map(|(_, (dj, _))| dj * dj)
                .product::<f64>()
                + eps;
            top += w * slope * d;
            bottom += w;
        }
        top / bottom
    };
    // The dome in five four-sided patches over the face's own shape: four
    // round its edge (each from a stretch of the edge in to a square in the
    // middle) and that square. Each patch is a map of its piece of the
    // plane (a Coons patch of its four sides), lifted by the height; so a
    // patch's sides are its rows of points, fitted from those points alone,
    // and the face's own edges come out within the precision however the
    // height bends inside.
    let loop_v: Vec<VertexId> = f.outer.clone();
    let loop_e: Vec<EdgeId> = f.loop_edge_ids(0).to_vec();
    let m = loop_v.len();
    if m < 4 || loop_e.len() != m {
        return None;
    }
    // The edge as one path: piece `i` from loop point `i` to `i + 1`, each
    // as long as it is.
    let piece = |i: usize, t: f64| -> Option<DVec3> {
        let x = model.edge(loop_e[i])?;
        let (a, b) = (model.vertex(x.a), model.vertex(x.b));
        // From loop point `i`, whichever way the curve itself runs.
        let start = model.vertex(loop_v[i]);
        let g = if x.curve.point(a, b, 0.0).distance(start)
            <= x.curve.point(a, b, 1.0).distance(start)
        {
            t
        } else {
            1.0 - t
        };
        Some(x.curve.point(a, b, g))
    };
    let lens: Vec<f64> = (0..m)
        .map(|i| {
            let x = model.edge(loop_e[i])?;
            Some(x.curve.length(model.vertex(x.a), model.vertex(x.b)))
        })
        .collect::<Option<_>>()?;
    let total: f64 = lens.iter().sum();
    let size = total / 4.0;
    // Four of the loop's points about a quarter of the way round apart.
    let mut quarters: Vec<usize> = Vec::new();
    let mut run = 0.0;
    for (i, l) in lens.iter().enumerate() {
        if quarters.len() < 4 && run >= total * quarters.len() as f64 / 4.0 - 1e-12 {
            quarters.push(i);
        }
        run += l;
    }
    if quarters.len() != 4 {
        return None;
    }
    let plane_pts: Vec<DVec3> = loop_v.iter().map(|v| model.vertex(*v)).collect();
    let centre = plane_pts.iter().fold(DVec3::ZERO, |a, p| a + *p) / m as f64;
    let inner: Vec<DVec3> = quarters
        .iter()
        .map(|i| centre + (plane_pts[*i] - centre) * 0.45)
        .collect();
    let lift = |x: DVec3| -> DVec3 { x + n * height(x) };
    let fit = tol.dist * 0.1;
    // A patch from a map of the unit square into the plane, with `joins`
    // (values of u where its first side passes from one piece of the edge
    // to the next).
    let make = |map: &dyn Fn(f64, f64) -> DVec3, joins: &[f64]| -> Option<NurbsSurface> {
        let f = |u: f64, v: f64| lift(map(u, v));
        let mut spans = 16;
        loop {
            let mut stops = vec![0.0];
            stops.extend(joins.iter().copied());
            stops.push(1.0);
            let mut nodes = vec![0.0];
            for w in stops.windows(2) {
                for i in 1..=spans {
                    nodes.push(w[0] + (w[1] - w[0]) * i as f64 / spans as f64);
                }
            }
            let mut uniform = vec![0.0];
            for i in 1..=spans {
                uniform.push(i as f64 / spans as f64);
            }
            let ku = prism_geom::knots_over_corners(3, &nodes, &[], joins)?;
            let kv = prism_geom::knots_over(3, &uniform, &[])?;
            let s = NurbsSurface::fitted(&f, [3, 3], [ku, kv])?;
            // Its four sides within a tenth of the precision; inside (a
            // shape of its own, not one it must match), within a
            // thousandth of the face's size of the blend.
            let k = 64;
            let side = (0..=k)
                .flat_map(|i| {
                    let a = i as f64 / k as f64;
                    [(a, 0.0), (a, 1.0), (0.0, a), (1.0, a)]
                })
                .map(|(u, v)| s.eval(u, v).distance(f(u, v)))
                .fold(0.0, f64::max);
            let inside = (0..16)
                .flat_map(|i| {
                    (0..16).map(move |j| ((i as f64 + 0.5) / 16.0, (j as f64 + 0.5) / 16.0))
                })
                .map(|(u, v)| s.eval(u, v).distance(f(u, v)))
                .fold(0.0, f64::max);
            if side.is_finite() && side <= fit && inside <= (tol.dist * 10.0).max(size * 1e-3) {
                return Some(s);
            }
            if spans >= 64 {
                return None;
            }
            spans *= 2;
        }
    };
    let mut patches: Vec<(NurbsSurface, Vec<VertexId>, Vec<EdgeId>)> = Vec::new();
    for k in 0..4 {
        let (i0, i1) = (quarters[k], quarters[(k + 1) % 4]);
        // The pieces of the edge from point i0 round to i1.
        let ids: Vec<usize> = std::iter::successors(Some(i0), |i| Some((i + 1) % m))
            .take_while(|i| *i != i1)
            .collect();
        let len: f64 = ids.iter().map(|i| lens[*i]).sum();
        let mut joins = Vec::new();
        let mut acc = 0.0;
        for i in &ids[..ids.len() - 1] {
            acc += lens[*i];
            joins.push(acc / len);
        }
        let bnd = |s: f64| -> DVec3 {
            let goal = s.clamp(0.0, 1.0) * len;
            let mut acc = 0.0;
            for (j, i) in ids.iter().enumerate() {
                if goal <= acc + lens[*i] || j + 1 == ids.len() {
                    return piece(*i, ((goal - acc) / lens[*i]).clamp(0.0, 1.0))
                        .unwrap_or(DVec3::NAN);
                }
                acc += lens[*i];
            }
            DVec3::NAN
        };
        let (b0, b1) = (plane_pts[i0], plane_pts[i1]);
        let (c0, c1) = (inner[k], inner[(k + 1) % 4]);
        let map = |s: f64, t: f64| -> DVec3 {
            let along = bnd(s);
            let across = c0.lerp(c1, s);
            let left = b0.lerp(c0, t);
            let right = b1.lerp(c1, t);
            along * (1.0 - t) + across * t + left * (1.0 - s) + right * s
                - (b0 * (1.0 - s) * (1.0 - t)
                    + b1 * s * (1.0 - t)
                    + c0 * (1.0 - s) * t
                    + c1 * s * t)
        };
        let s = make(&map, &joins)?;
        let mut outer: Vec<VertexId> = ids.iter().map(|i| loop_v[*i]).collect();
        outer.push(loop_v[i1]);
        let edges: Vec<EdgeId> = ids.iter().map(|i| loop_e[*i]).collect();
        patches.push((s, outer, edges));
    }
    let middle = |a: f64, b: f64| -> DVec3 {
        let (p0, p1, p2, p3) = (inner[0], inner[1], inner[2], inner[3]);
        p0 * (1.0 - a) * (1.0 - b) + p1 * a * (1.0 - b) + p2 * a * b + p3 * (1.0 - a) * b
    };
    let mid = make(&middle, &[])?;
    // Into the model: the middle square's corners, the lines in to them and
    // round it, and the five faces.
    let mut work = model.clone();
    let corner_ids: Vec<VertexId> = (0..4).map(|k| work.add_vertex(lift(inner[k]))).collect();
    let spline = |c: prism_geom::Nurbs| prism_geom::Curve::Spline(prism_geom::Spline::whole(c));
    let mut spokes = Vec::new();
    for k in 0..4 {
        let iso = patches[k].0.iso(1, 0.0)?;
        spokes.push(work.add_curve_edge(loop_v[quarters[k]], corner_ids[k], spline(iso), None)?);
    }
    let mut rim = Vec::new();
    for k in 0..4 {
        let iso = patches[k].0.iso(0, 1.0)?;
        rim.push(work.add_curve_edge(corner_ids[k], corner_ids[(k + 1) % 4], spline(iso), None)?);
    }
    let paint = f.paint;
    work.remove_face(face);
    let mut new_faces = Vec::new();
    for (k, (s, mut outer, mut edges)) in patches.into_iter().enumerate() {
        outer.push(corner_ids[(k + 1) % 4]);
        outer.push(corner_ids[k]);
        edges.push(spokes[(k + 1) % 4]);
        edges.push(rim[k]);
        edges.push(spokes[k]);
        new_faces.push((s, outer, edges));
    }
    new_faces.push((mid, corner_ids.clone(), rim.clone()));
    for (s, outer, edges) in new_faces {
        let mut patch = Patch::whole(s);
        // Facing the way the flat face did.
        let [(u0, u1), (v0, v1)] = patch.range();
        if patch
            .surface
            .normal((u0 + u1) / 2.0, (v0 + v1) / 2.0)
            .dot(n)
            < 0.0
        {
            patch.flipped = true;
        }
        let id = work.add_face(Face::with_edges(
            outer,
            vec![],
            Surface::Nurbs(patch),
            vec![edges],
        ));
        work.edit_face(id, |g| g.paint = paint);
    }
    for e in loop_e.iter().chain(&spokes).chain(&rim) {
        work.set_soft(*e, true, true);
    }
    crate::check::problems(&work).is_empty().then_some(work)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(x: f64, y: f64, z: f64) -> DVec3 {
        DVec3::new(x, y, z)
    }

    fn volume(m: &Model) -> f64 {
        m.faces()
            .map(|(id, _)| crate::health::face_volume(m, id))
            .sum()
    }

    fn cube() -> Model {
        let mut m = Model::new();
        crate::add_rect(&mut m, 0.0, 0.0, 1.0, 1.0, 0.0);
        let f = crate::face_at(&m, v(0.5, 0.5, 0.0)).unwrap();
        let up = m.face(f).unwrap().plane().unwrap().normal.z;
        crate::push_pull(&mut m, f, up, false);
        m
    }

    fn edge(m: &Model, p: DVec3, q: DVec3) -> EdgeId {
        let a = crate::vertex_at(m, p).unwrap();
        let b = crate::vertex_at(m, q).unwrap();
        m.edge_between(a, b).unwrap()
    }

    #[test]
    fn one_curve_makes_the_arc_and_the_line() {
        // A quarter arc of radius 2 round the origin, and the chamfer
        // across it: every point of the arc on the circle, every point of
        // the line on the line.
        let touch = [v(2.0, 0.0, 0.0), v(0.0, 2.0, 0.0)];
        let arc = Ball::arc(DVec3::ZERO, touch);
        let line = Ball::line(v(2.0, 2.0, 0.0), touch);
        for i in 0..=20 {
            let t = i as f64 / 20.0;
            let p = round_point(&arc, t);
            assert!((p.length() - 2.0).abs() < 1e-12, "{p}");
            let q = round_point(&line, t);
            assert!((q.x + q.y - 2.0).abs() < 1e-12 && q.z == 0.0, "{q}");
        }
        // A wide arc (three quarters of a half turn) too.
        let wide = Ball::arc(
            DVec3::ZERO,
            [v(2.0, 0.0, 0.0), v(-2f64.sqrt(), 2f64.sqrt(), 0.0)],
        );
        for i in 0..=20 {
            let p = round_point(&wide, i as f64 / 20.0);
            assert!((p.length() - 2.0).abs() < 1e-12 && p.y >= 0.0, "{p}");
        }
    }

    #[test]
    fn a_cube_edge_rolls_round_as_a_cylinder_would() {
        let m = cube();
        let e = edge(&m, v(0.0, 0.0, 1.0), v(1.0, 0.0, 1.0));
        let r = 0.1;
        let (w, _) = fillet(&m, &[e].into(), r).expect("rounded");
        clean(&w);
        let got = volume(&m) - volume(&w);
        let want = (1.0 - std::f64::consts::PI / 4.0) * r * r;
        assert!((got - want).abs() < 1e-3 * want, "{got} {want}");
    }

    fn clean(w: &Model) {
        assert_eq!(crate::check::problems(w), Vec::<String>::new());
        let h = crate::health::check(w);
        assert_eq!((h.watertight, h.leaky), (1, 0), "{h:?}");
        assert!(h.reversed.is_empty(), "{h:?}");
    }

    #[test]
    fn a_round_of_part_of_a_corner_stops_at_the_line() {
        // A line down the front face from the middle of the top edge parts
        // that edge in two: rounding one half rounds only that half, which
        // ends at the line in a flat cap (owner, 2026-12-07, review #12).
        let mut m = cube();
        crate::add_segment(&mut m, v(0.5, 0.0, 1.0), v(0.5, 0.0, 0.0));
        let e = edge(&m, v(0.0, 0.0, 1.0), v(0.5, 0.0, 1.0));
        let r = 0.1;
        for (fillet, want) in [(true, (1.0 - PI / 4.0) * r * r), (false, r * r / 2.0)] {
            let mut w = m.clone();
            crate::rounds::round_edges(&mut w, &[e].into(), r, fillet).expect("rounded");
            clean(&w);
            let got = volume(&m) - volume(&w);
            let want = want * 0.5;
            assert!((got - want).abs() < 1e-3 * want, "{fillet}: {got} {want}");
            // The other half of the top edge is still there, sharp.
            assert!(
                crate::vertex_at(&w, v(1.0, 0.0, 1.0)).is_some(),
                "{fillet}: the far corner"
            );
            // The line down the front is kept, from the ground up.
            assert!(
                w.edges().any(|(_, x)| {
                    let (a, b) = (w.vertex(x.a), w.vertex(x.b));
                    (a.x - 0.5).abs() < 1e-9
                        && (b.x - 0.5).abs() < 1e-9
                        && a.y.abs() < 1e-9
                        && b.y.abs() < 1e-9
                        && a.z.min(b.z).abs() < 1e-9
                }),
                "{fillet}: the line"
            );
        }
    }

    #[test]
    fn a_round_ends_across_a_line_drawn_on_its_end_face() {
        // The end face is parted by a line from the edge's end: the
        // round's end crosses it, and the line is shortened to meet it.
        let mut m = cube();
        crate::add_segment(&mut m, v(1.0, 0.0, 1.0), v(1.0, 1.0, 0.0));
        let e = edge(&m, v(0.0, 0.0, 1.0), v(1.0, 0.0, 1.0));
        let r = 0.1;
        let (w, _) = fillet(&m, &[e].into(), r).expect("rounded");
        clean(&w);
        let got = volume(&m) - volume(&w);
        let want = (1.0 - PI / 4.0) * r * r;
        assert!((got - want).abs() < 1e-3 * want, "{got} {want}");
        // The line now starts on the round's end, not at the old corner.
        assert!(crate::vertex_at(&w, v(1.0, 0.0, 1.0)).is_none());
        assert!(crate::vertex_at(&w, v(1.0, 1.0, 0.0)).is_some());
    }

    #[test]
    fn a_boxs_top_edges_round_with_mitred_corners() {
        // The four top edges, a closed chain turning square at each corner
        // (its upright edges left sharp): four rounds mitred at the
        // corners. The fillet's removed area slides along the square its
        // middle traces, (10 - 3 pi) / (12 - 3 pi) r in from each side.
        let m = cube();
        let top: BTreeSet<EdgeId> = [
            edge(&m, v(0.0, 0.0, 1.0), v(1.0, 0.0, 1.0)),
            edge(&m, v(1.0, 0.0, 1.0), v(1.0, 1.0, 1.0)),
            edge(&m, v(1.0, 1.0, 1.0), v(0.0, 1.0, 1.0)),
            edge(&m, v(0.0, 1.0, 1.0), v(0.0, 0.0, 1.0)),
        ]
        .into();
        let r = 0.1;
        let (w, faces) = rolled_chain(&m, &top, r, false).expect("rounded");
        assert_eq!(faces.len(), 4);
        clean(&w);
        let d = (10.0 - 3.0 * PI) / (12.0 - 3.0 * PI) * r;
        let want = (1.0 - PI / 4.0) * r * r * 4.0 * (1.0 - 2.0 * d);
        let got = volume(&m) - volume(&w);
        assert!((got - want).abs() < 1e-3 * want, "{got} {want}");
    }

    #[test]
    fn a_round_runs_into_a_wall_that_goes_on_below_it() {
        // An L profile pulled along x: a low block with a tall one behind.
        // The low block's top edge at x = 2 runs into the tall one's front,
        // which goes on below the round: the seam up the wall is carried
        // down to where the round's line on the end face ends.
        let mut m = Model::new();
        crate::add_polygon(
            &mut m,
            &[
                v(0.0, 0.0, 0.0),
                v(0.0, 3.0, 0.0),
                v(0.0, 3.0, 2.0),
                v(0.0, 2.0, 2.0),
                v(0.0, 2.0, 1.0),
                v(0.0, 0.0, 1.0),
            ],
        );
        let f = crate::face_at(&m, v(0.0, 1.0, 0.5)).unwrap();
        let nx = m.face(f).unwrap().plane().unwrap().normal.x;
        crate::push_pull(&mut m, f, 2.0 * nx.signum(), false);
        let e = edge(&m, v(2.0, 0.0, 1.0), v(2.0, 2.0, 1.0));
        let r = 0.3;
        let (w, _) = fillet(&m, &[e].into(), r).expect("filleted");
        clean(&w);
        let want = (1.0 - PI / 4.0) * r * r * 2.0;
        let got = volume(&m) - volume(&w);
        assert!((got - want).abs() < 1e-3 * want, "{got} {want}");
        let (w, _) = chamfer(&m, &[e].into(), r).expect("chamfered");
        clean(&w);
        let want = r * r / 2.0 * 2.0;
        let got = volume(&m) - volume(&w);
        assert!((got - want).abs() < 1e-3 * want, "{got} {want}");
    }

    #[test]
    fn a_round_runs_into_a_wall_parted_by_a_line_and_carries_the_line_down() {
        // A low block against a taller, wider one: the tall one's front is
        // two faces, parted by the line up from where the low top edge
        // meets it. The round's end goes down that line carried on, which
        // now runs from the round's end down, and nothing is crossed.
        let mut m = Model::new();
        let block = |m: &mut Model, x1: f64, y0: f64, y1: f64, h: f64| {
            crate::add_rect(m, 0.0, y0, x1, y1, 0.0);
            let f = crate::face_at(m, v(x1 / 2.0, (y0 + y1) / 2.0, 0.0)).unwrap();
            let up = m.face(f).unwrap().plane().unwrap().normal.z;
            crate::push_pull(m, f, h * up.signum(), false);
        };
        block(&mut m, 2.0, 0.0, 2.0, 1.0);
        block(&mut m, 3.0, 2.0, 3.0, 2.0);
        let e = edge(&m, v(2.0, 0.0, 1.0), v(2.0, 2.0, 1.0));
        let r = 0.3;
        let (w, _) = fillet(&m, &[e].into(), r).expect("filleted");
        clean(&w);
        let want = (1.0 - PI / 4.0) * r * r * 2.0;
        let got = volume(&m) - volume(&w);
        assert!((got - want).abs() < 1e-3 * want, "{got} {want}");
        // The line up the wall now starts where the round ends on it.
        let foot = crate::vertex_at(&w, v(2.0, 2.0, 1.0 - r)).expect("the round's end");
        let top = crate::vertex_at(&w, v(2.0, 2.0, 2.0)).unwrap();
        assert!(w.edge_between(foot, top).is_some(), "the line carried down");
        let (w, _) = chamfer(&m, &[e].into(), r).expect("chamfered");
        clean(&w);
    }

    #[test]
    fn a_round_on_an_open_box_stops_flush_with_its_rim() {
        // The box's top taken off: an upright edge's round stops on the
        // plane of the open rim, its top end a border like the rim's.
        let mut m = cube();
        let top = crate::face_at(&m, v(0.5, 0.5, 1.0)).unwrap();
        m.remove_face(top);
        let e = edge(&m, v(1.0, 0.0, 0.0), v(1.0, 0.0, 1.0));
        let r = 0.2;
        let (w, _) = fillet(&m, &[e].into(), r).expect("filleted");
        assert_eq!(crate::check::problems(&w), Vec::<String>::new());
        // The round's top border lies in the rim's plane.
        let up = w
            .edges()
            .filter(|(_, x)| x.curve.is_spline())
            .filter(|(_, x)| {
                (w.vertex(x.a).z - 1.0).abs() < 1e-9 && (w.vertex(x.b).z - 1.0).abs() < 1e-9
            })
            .count();
        assert_eq!(up, 1);
        let (w, _) = chamfer(&m, &[e].into(), r).expect("chamfered");
        assert_eq!(crate::check::problems(&w), Vec::<String>::new());
    }

    #[test]
    fn a_cylinders_rim_rounds_all_the_way_round() {
        // The rim (two half circles) is a closed smooth run: halved into
        // four pieces, rounded as one ring with soft seams. Pappus: the
        // corner's cross-section turned about the axis.
        let (big, h) = (1.0, 2.0);
        let mut m = Model::new();
        crate::add_circle(&mut m, DVec3::ZERO, DVec3::Z, big);
        let f = crate::face_at(&m, DVec3::ZERO).unwrap();
        let up = m.face(f).unwrap().plane().unwrap().normal.z;
        crate::push_pull(&mut m, f, h * up, false);
        let top = crate::face_at(&m, v(0.0, 0.0, h)).unwrap();
        let rim: BTreeSet<EdgeId> = m.face(top).unwrap().edge_ids().collect();
        let r = 0.2;
        let (w, _) = fillet(&m, &rim, r).expect("filleted");
        clean(&w);
        let d = (10.0 - 3.0 * PI) / (12.0 - 3.0 * PI) * r;
        let want = 2.0 * PI * (big - d) * (1.0 - PI / 4.0) * r * r;
        let got = volume(&m) - volume(&w);
        assert!((got - want).abs() < 1e-3 * want, "{got} {want}");
        let (w, _) = chamfer(&m, &rim, r).expect("chamfered");
        clean(&w);
        let want = 2.0 * PI * (big - r / 3.0) * r * r / 2.0;
        let got = volume(&m) - volume(&w);
        assert!((got - want).abs() < 1e-3 * want, "{got} {want}");
    }

    /// The share of the corner a fillet takes, and how far its middle
    /// (centroid) is from each face: (10 - 3 pi) / (12 - 3 pi) r.
    const PI: f64 = std::f64::consts::PI;

    #[test]
    fn a_round_runs_into_a_slanted_end_and_stops_in_it() {
        // A block whose right end leans back: the top front edge's round
        // ends in that slanted face.
        let mut m = Model::new();
        crate::add_polygon(
            &mut m,
            &[
                v(0.0, 0.0, 0.0),
                v(2.0, 0.0, 0.0),
                v(1.5, 1.0, 0.0),
                v(0.0, 1.0, 0.0),
            ],
        );
        let f = crate::face_at(&m, v(0.5, 0.5, 0.0)).unwrap();
        let up = m.face(f).unwrap().plane().unwrap().normal.z;
        crate::push_pull(&mut m, f, up, false);
        let e = edge(&m, v(0.0, 0.0, 1.0), v(2.0, 0.0, 1.0));
        let r = 0.1;
        let (w, _) = fillet(&m, &[e].into(), r).expect("rounded");
        clean(&w);
        // A prism cut by a plane: its area times its length at its middle.
        let c = (10.0 - 3.0 * PI) / (12.0 - 3.0 * PI) * r;
        let want = (1.0 - PI / 4.0) * r * r * (2.0 - 0.5 * c);
        let got = volume(&m) - volume(&w);
        assert!((got - want).abs() < 1e-3 * want, "{got} {want}");
    }

    #[test]
    fn an_inside_edge_rolls_round_too() {
        // An L-shaped block: the inside edge where the step meets the wall.
        let mut m = Model::new();
        crate::add_polygon(
            &mut m,
            &[
                v(0.0, 0.0, 0.0),
                v(0.0, 2.0, 0.0),
                v(0.0, 2.0, 1.0),
                v(0.0, 1.0, 1.0),
                v(0.0, 1.0, 2.0),
                v(0.0, 0.0, 2.0),
            ],
        );
        let f = crate::face_at(&m, v(0.0, 0.5, 0.5)).unwrap();
        let nx = m.face(f).unwrap().plane().unwrap().normal.x;
        crate::push_pull(&mut m, f, if nx > 0.0 { 1.0 } else { -1.0 }, false);
        let e = edge(&m, v(0.0, 1.0, 1.0), v(1.0, 1.0, 1.0));
        let r = 0.2;
        let (w, _) = fillet(&m, &[e].into(), r).expect("rounded");
        clean(&w);
        let want = (1.0 - PI / 4.0) * r * r;
        let got = volume(&w) - volume(&m);
        assert!((got - want).abs() < 1e-3 * want, "{got} {want}");
    }

    #[test]
    fn a_run_round_a_rounded_corner_rolls_as_one() {
        // A block whose outline has a rounded corner: its top edges along
        // a line, round the arc and along the next line are one smooth
        // run, beside three different walls.
        let mut m = Model::new();
        crate::add_segment(&mut m, v(0.0, 0.0, 0.0), v(2.0, 0.0, 0.0));
        crate::add_arc(
            &mut m,
            v(2.0, 1.0, 0.0),
            DVec3::Z,
            1.0,
            v(2.0, 0.0, 0.0),
            PI / 2.0,
        );
        crate::add_segment(&mut m, v(3.0, 1.0, 0.0), v(3.0, 3.0, 0.0));
        crate::add_segment(&mut m, v(3.0, 3.0, 0.0), v(0.0, 3.0, 0.0));
        crate::add_segment(&mut m, v(0.0, 3.0, 0.0), v(0.0, 0.0, 0.0));
        let f = crate::face_at(&m, v(1.0, 1.0, 0.0)).unwrap();
        let up = m.face(f).unwrap().plane().unwrap().normal.z;
        crate::push_pull(&mut m, f, up, false);
        let top = |p: DVec3| crate::vertex_at(&m, p).unwrap();
        let run: BTreeSet<EdgeId> = m
            .edges()
            .filter(|(_, x)| {
                let (a, b) = (m.vertex(x.a), m.vertex(x.b));
                a.z > 0.5
                    && b.z > 0.5
                    && (a.y < 1.0 + 1e-9 && b.y < 1.0 + 1e-9
                        || a.x > 3.0 - 1e-9 && b.x > 3.0 - 1e-9)
            })
            .map(|(id, _)| id)
            .collect();
        let _ = top;
        assert_eq!(run.len(), 3, "line, arc, line");
        let r = 0.1;
        let (w, _) = fillet(&m, &run, r).expect("rounded");
        clean(&w);
        let c = (10.0 - 3.0 * PI) / (12.0 - 3.0 * PI) * r;
        let want = (1.0 - PI / 4.0) * r * r * (2.0 + PI / 2.0 * (1.0 - c) + 2.0);
        let got = volume(&m) - volume(&w);
        assert!((got - want).abs() < 1e-3 * want, "{got} {want}");
        // As a chamfer: a triangle, its middle a third of the size in.
        let (w, _) = chamfer(&m, &run, r).expect("chamfered");
        clean(&w);
        let want = r * r / 2.0 * (2.0 + PI / 2.0 * (1.0 - r / 3.0) + 2.0);
        let got = volume(&m) - volume(&w);
        assert!((got - want).abs() < 1e-3 * want, "{got} {want}");
    }

    #[test]
    fn three_rounds_meet_in_a_piece_of_a_ball() {
        // A cube's three edges at one top corner, rounded together: each
        // round stops at the ball touching all three faces, and an eighth
        // of that ball closes the corner. What is taken: each edge's strip
        // up to the corner's cube, and the corner's cube less the eighth.
        let m = cube();
        let p = v(1.0, 1.0, 1.0);
        let set: BTreeSet<EdgeId> = [v(0.0, 1.0, 1.0), v(1.0, 0.0, 1.0), v(1.0, 1.0, 0.0)]
            .iter()
            .map(|q| edge(&m, *q, p))
            .collect();
        let r = 0.1;
        let (w, made) = fillet_corner(&m, &set, r).expect("rounded");
        clean(&w);
        assert_eq!(made.len(), 4, "three rounds and the ball");
        let a = (1.0 - PI / 4.0) * r * r;
        let want = 3.0 * a * (1.0 - r) + r * r * r * (1.0 - PI / 6.0);
        let got = volume(&m) - volume(&w);
        assert!((got - want).abs() < 1e-3 * want, "{got} {want}");
    }

    #[test]
    fn chamfers_roll_too() {
        // The cube's edge, the slanted end and the run round the rounded
        // corner, chamfered: a triangle of the size along each face.
        let d = 0.1;
        let m = cube();
        let e = edge(&m, v(0.0, 0.0, 1.0), v(1.0, 0.0, 1.0));
        let (w, _) = chamfer(&m, &[e].into(), d).expect("chamfered");
        clean(&w);
        let got = volume(&m) - volume(&w);
        let want = d * d / 2.0;
        assert!((got - want).abs() < 1e-6, "{got} {want}");
    }
}
