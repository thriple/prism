//! Sweep Motion Range (Fit & Mechanisms part 3): how close parts come,
//! and whether they run into each other, as one side of a joint moves.
//!
//! Each part is its triangles, for the gap between parts at each step (the
//! nearest two triangles), and its solid, for whether parts that touch
//! really overlap: only where the gap is within the tolerance is the
//! Intersect boolean asked, so faces that only touch (a door shut against
//! its frame) are not a collision. A part that is not a closed solid
//! counts as colliding wherever it touches.

use prism_math::{DAffine3, DVec3};
use prism_ops::boolean::{self, Op};
use prism_topo::Model;

/// One part, in the open group's coordinates.
#[derive(Clone, Debug)]
pub struct Body {
    tris: Vec<[DVec3; 3]>,
    lo: DVec3,
    hi: DVec3,
    model: Model,
}

impl Body {
    /// A part's geometry, already placed. None if it has no faces.
    pub fn of(model: Model) -> Option<Body> {
        let scene = prism_view::Scene::build(&model);
        let p = &scene.mesh.positions;
        let tris: Vec<[DVec3; 3]> = scene
            .mesh
            .indices
            .as_chunks::<3>()
            .0
            .iter()
            .map(|t| [p[t[0] as usize], p[t[1] as usize], p[t[2] as usize]])
            .collect();
        let (lo, hi) = bounds(tris.iter().flatten().copied())?;
        Some(Body {
            tris,
            lo,
            hi,
            model,
        })
    }

    fn moved(&self, m: &DAffine3) -> Body {
        let tris: Vec<[DVec3; 3]> = self
            .tris
            .iter()
            .map(|t| t.map(|p| m.transform_point3(p)))
            .collect();
        let (lo, hi) = bounds(tris.iter().flatten().copied()).unwrap_or((self.lo, self.hi));
        let mut model = self.model.clone();
        prism_ops::transform::affine(&mut model, m);
        Body {
            tris,
            lo,
            hi,
            model,
        }
    }
}

pub(crate) fn bounds(points: impl Iterator<Item = DVec3>) -> Option<(DVec3, DVec3)> {
    points.fold(None, |b, p| {
        Some(b.map_or((p, p), |(lo, hi): (DVec3, DVec3)| (lo.min(p), hi.max(p))))
    })
}

/// How far apart two boxes are (0 if they meet).
pub(crate) fn box_gap(alo: DVec3, ahi: DVec3, blo: DVec3, bhi: DVec3) -> f64 {
    let d = (blo - ahi).max(alo - bhi).max(DVec3::ZERO);
    d.length()
}

/// Where the moving parts are at a step, against the parts that stay.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Contact {
    /// The smallest gap between a moving part and one that stays.
    pub gap: f64,
    /// Whether they overlap (a volume in common).
    pub overlap: bool,
}

/// The moving parts moved by `m`, against the parts that stay.
pub fn contact(moving: &[Body], m: &DAffine3, still: &[Body], tol: f64) -> Contact {
    let moved: Vec<Body> = moving.iter().map(|b| b.moved(m)).collect();
    let mut gap = f64::INFINITY;
    for a in &moved {
        for b in still {
            if box_gap(a.lo, a.hi, b.lo, b.hi) < gap {
                gap = gap.min(body_gap(a, b, gap));
            }
        }
    }
    let overlap = gap <= tol
        && moved.iter().any(|a| {
            still.iter().any(|b| {
                box_gap(a.lo, a.hi, b.lo, b.hi) <= tol
                    && body_gap(a, b, f64::INFINITY) <= tol
                    && match boolean::boolean(&a.model, &b.model, Op::Intersect) {
                        Ok(both) => both.faces().next().is_some(),
                        // Not a closed solid: touching counts.
                        Err(_) => true,
                    }
            })
        });
    Contact { gap, overlap }
}

/// The smallest distance between two parts' triangles, or `best` if none
/// comes nearer.
fn body_gap(a: &Body, b: &Body, mut best: f64) -> f64 {
    let boxes = |t: &[DVec3; 3]| bounds(t.iter().copied()).expect("three points");
    let bb: Vec<(DVec3, DVec3)> = b.tris.iter().map(boxes).collect();
    for ta in &a.tris {
        let (alo, ahi) = boxes(ta);
        if box_gap(alo, ahi, b.lo, b.hi) >= best {
            continue;
        }
        for (tb, (blo, bhi)) in b.tris.iter().zip(&bb) {
            if box_gap(alo, ahi, *blo, *bhi) >= best {
                continue;
            }
            best = best.min(tri_gap(ta, tb));
            if best == 0.0 {
                return 0.0;
            }
        }
    }
    best
}

/// The distance between two triangles: 0 if one crosses the other, else
/// the nearest of a corner to the other's face and an edge to an edge.
pub(crate) fn tri_gap(a: &[DVec3; 3], b: &[DVec3; 3]) -> f64 {
    let edges = |t: &[DVec3; 3]| [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])];
    for (p, q) in edges(a) {
        if seg_hits_tri(p, q, b) {
            return 0.0;
        }
    }
    for (p, q) in edges(b) {
        if seg_hits_tri(p, q, a) {
            return 0.0;
        }
    }
    let mut d = f64::INFINITY;
    for p in a {
        d = d.min(point_tri(*p, b));
    }
    for p in b {
        d = d.min(point_tri(*p, a));
    }
    for (p, q) in edges(a) {
        for (r, s) in edges(b) {
            d = d.min(seg_seg(p, q, r, s));
        }
    }
    d
}

/// Whether the segment `p`-`q` passes through the triangle.
fn seg_hits_tri(p: DVec3, q: DVec3, t: &[DVec3; 3]) -> bool {
    let d = q - p;
    let e1 = t[1] - t[0];
    let e2 = t[2] - t[0];
    let h = d.cross(e2);
    let det = e1.dot(h);
    if det.abs() < 1e-300 {
        return false;
    }
    let f = 1.0 / det;
    let s = p - t[0];
    let u = f * s.dot(h);
    if !(0.0..=1.0).contains(&u) {
        return false;
    }
    let qv = s.cross(e1);
    let v = f * d.dot(qv);
    if v < 0.0 || u + v > 1.0 {
        return false;
    }
    let k = f * e2.dot(qv);
    (0.0..=1.0).contains(&k)
}

/// The distance from `p` to the triangle (Ericson, Real-Time Collision
/// Detection 5.1.5).
fn point_tri(p: DVec3, t: &[DVec3; 3]) -> f64 {
    let (a, b, c) = (t[0], t[1], t[2]);
    let ab = b - a;
    let ac = c - a;
    let ap = p - a;
    let d1 = ab.dot(ap);
    let d2 = ac.dot(ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return p.distance(a);
    }
    let bp = p - b;
    let d3 = ab.dot(bp);
    let d4 = ac.dot(bp);
    if d3 >= 0.0 && d4 <= d3 {
        return p.distance(b);
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        return p.distance(a + ab * v);
    }
    let cp = p - c;
    let d5 = ab.dot(cp);
    let d6 = ac.dot(cp);
    if d6 >= 0.0 && d5 <= d6 {
        return p.distance(c);
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        return p.distance(a + ac * w);
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return p.distance(b + (c - b) * w);
    }
    let denom = 1.0 / (va + vb + vc);
    let v = vb * denom;
    let w = vc * denom;
    p.distance(a + ab * v + ac * w)
}

/// The distance between segments `p`-`q` and `r`-`s` (Ericson 5.1.9).
fn seg_seg(p: DVec3, q: DVec3, r: DVec3, s: DVec3) -> f64 {
    let d1 = q - p;
    let d2 = s - r;
    let w = p - r;
    let a = d1.dot(d1);
    let e = d2.dot(d2);
    let f = d2.dot(w);
    let (sc, tc) = if a <= 1e-300 && e <= 1e-300 {
        (0.0, 0.0)
    } else if a <= 1e-300 {
        (0.0, (f / e).clamp(0.0, 1.0))
    } else {
        let c = d1.dot(w);
        if e <= 1e-300 {
            ((-c / a).clamp(0.0, 1.0), 0.0)
        } else {
            let b = d1.dot(d2);
            let denom = a * e - b * b;
            let mut sc = if denom > 0.0 {
                ((b * f - c * e) / denom).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let mut tc = (b * sc + f) / e;
            if tc < 0.0 {
                tc = 0.0;
                sc = (-c / a).clamp(0.0, 1.0);
            } else if tc > 1.0 {
                tc = 1.0;
                sc = ((b - c) / a).clamp(0.0, 1.0);
            }
            (sc, tc)
        }
    };
    (p + d1 * sc).distance(r + d2 * tc)
}

/// One way a joint is swept: its values in order from its zero, and what
/// each moves the moving side by.
#[derive(Clone, Debug)]
pub struct Leg {
    pub values: Vec<f64>,
}

/// What one leg found.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LegResult {
    /// The value where the parts first overlap, narrowed to the tolerance.
    pub hit: Option<f64>,
    /// The last value swept (the end of the leg, or the hit).
    pub reached: f64,
}

/// What a sweep found so far.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    pub legs: Vec<LegResult>,
    /// The smallest gap while clear: (leg, value, gap).
    pub closest: Option<(usize, f64, f64)>,
}

/// A sweep in progress: step by step, so a long one can be shown as it
/// goes and stopped.
pub struct Sweep {
    pub legs: Vec<Leg>,
    pub report: Report,
    leg: usize,
    step: usize,
    moving: Vec<Body>,
    still: Vec<Body>,
    tol: f64,
}

impl Sweep {
    pub fn new(legs: Vec<Leg>, moving: Vec<Body>, still: Vec<Body>, tol: f64) -> Sweep {
        let report = Report {
            legs: vec![LegResult::default(); legs.len()],
            closest: None,
        };
        Sweep {
            legs,
            report,
            leg: 0,
            step: 0,
            moving,
            still,
            tol,
        }
    }

    /// Whether every leg is swept.
    pub fn done(&self) -> bool {
        self.leg >= self.legs.len()
    }

    /// The leg and value the last step reached.
    pub fn at(&self) -> Option<(usize, f64)> {
        let leg = self.legs.get(self.leg)?;
        let k = self.step.checked_sub(1)?;
        Some((self.leg, *leg.values.get(k)?))
    }

    /// Sweep the next value; `pose` gives what a value moves the moving
    /// parts by (from where they are).
    pub fn step(&mut self, pose: &dyn Fn(usize, f64) -> DAffine3) {
        let Some(leg) = self.legs.get(self.leg) else {
            return;
        };
        let Some(&v) = leg.values.get(self.step) else {
            self.leg += 1;
            self.step = 0;
            return;
        };
        let li = self.leg;
        let c = contact(&self.moving, &pose(li, v), &self.still, self.tol);
        self.report.legs[li].reached = v;
        if c.overlap {
            let hit = match self.step.checked_sub(1).map(|k| leg.values[k]) {
                // Narrowed down between the last clear value and this one.
                Some(mut ok) => {
                    let mut bad = v;
                    for _ in 0..40 {
                        let mid = (ok + bad) / 2.0;
                        let c = contact(&self.moving, &pose(li, mid), &self.still, self.tol);
                        if c.overlap {
                            bad = mid;
                        } else {
                            ok = mid;
                        }
                    }
                    ok
                }
                // Already overlapping where it starts.
                None => v,
            };
            self.report.legs[li].hit = Some(hit);
            self.report.legs[li].reached = hit;
            self.leg += 1;
            self.step = 0;
            return;
        }
        if self.report.closest.is_none_or(|(_, _, g)| c.gap < g) {
            self.report.closest = Some((li, v, c.gap));
        }
        self.step += 1;
        if self.step >= leg.values.len() {
            self.leg += 1;
            self.step = 0;
        }
    }

    /// Run to the end.
    pub fn finish(&mut self, pose: &dyn Fn(usize, f64) -> DAffine3) {
        while !self.done() {
            self.step(pose);
        }
    }
}

/// `n` + 1 values from `from` to `to`, evenly.
pub fn values(from: f64, to: f64, n: usize) -> Vec<f64> {
    let n = n.max(1);
    (0..=n)
        .map(|i| from + (to - from) * i as f64 / n as f64)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tri(a: [f64; 3], b: [f64; 3], c: [f64; 3]) -> [DVec3; 3] {
        [DVec3::from(a), DVec3::from(b), DVec3::from(c)]
    }

    #[test]
    fn triangles_apart_crossing_and_edge_to_edge() {
        let a = tri([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
        // Straight above: the gap is the height.
        let b = tri([0.1, 0.1, 2.0], [0.5, 0.1, 2.0], [0.1, 0.5, 2.0]);
        assert!((tri_gap(&a, &b) - 2.0).abs() < 1e-12);
        // Through it.
        let c = tri([0.2, 0.2, -1.0], [0.3, 0.2, 1.0], [0.2, 0.3, 1.0]);
        assert_eq!(tri_gap(&a, &c), 0.0);
        // Crossed edges, 0.5 apart.
        let d = tri([0.5, -1.0, 0.5], [0.5, 1.0, 0.5], [3.0, 0.0, 5.0]);
        let e = tri([0.0, -1.0, 0.0], [3.0, -1.0, 0.0], [0.0, -2.0, 0.0]);
        assert!((tri_gap(&d, &e) - 0.5).abs() < 1e-12, "{}", tri_gap(&d, &e));
    }
}
