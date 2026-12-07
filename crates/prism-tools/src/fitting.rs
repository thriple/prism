//! Fit Helper and Check Fit (Fit & Mechanisms part 5, PLAN 1.15): where
//! parts meet, and how close.
//!
//! Each part is its own geometry placed in the world. Between two parts:
//! flat faces facing each other within reach (or touching), and round
//! faces on one axis (a peg in a hole), say how they mate; an Intersect
//! with a volume says they overlap. A part's own holes smaller than the
//! bit, and inside corners the bit cannot reach, are found on it alone.
//! The fix always goes on the hole or slot side (PLAN 1.15).

use std::collections::{BTreeMap, BTreeSet};

use prism_doc::InstanceId;
use prism_geom::Surface;
use prism_math::{DAffine3, DVec3, Tol};
use prism_ops::boolean::{self, Op};
use prism_topo::{FaceId, Model};

use crate::motion::{bounds, box_gap, tri_gap};

/// One part: its own geometry, and where it is.
#[derive(Clone, Debug)]
pub struct Part {
    pub id: InstanceId,
    /// In the part's own coordinates (its blue axis is the bit's).
    pub local: Model,
    pub world: DAffine3,
}

impl Part {
    fn placed(&self) -> Model {
        let mut m = self.local.clone();
        prism_ops::transform::affine(&mut m, &self.world);
        m
    }
}

/// What the Fit Helper found.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    /// Two parts share a volume.
    Overlap,
    /// A round peg in a round hole, on one axis.
    PegInHole,
    /// A part between two faces of another that face each other.
    TabInSlot,
    /// Flat faces touching, with no gap.
    Touching,
    /// Flat faces closer than the profile's clearance.
    TooTight,
    /// A round hole narrower than the bit.
    HoleUnderBit,
    /// Inside corners along blue, sharper than the bit can cut.
    SharpCorners,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Overlap => "Overlap",
            Kind::PegInHole => "Peg in a hole",
            Kind::TabInSlot => "Tab in a slot",
            Kind::Touching => "Touching, no gap",
            Kind::TooTight => "Tighter than the profile",
            Kind::HoleUnderBit => "Hole smaller than the bit",
            Kind::SharpCorners => "Inside corners sharper than the bit",
        }
    }
}

/// One finding.
#[derive(Clone, Debug, PartialEq)]
pub struct Finding {
    pub kind: Kind,
    /// The part the fix goes on (the hole or slot side), and the other.
    pub part: InstanceId,
    pub other: Option<InstanceId>,
    /// `part`'s faces involved (its own ids): those the fix moves.
    pub faces: BTreeSet<FaceId>,
    /// The smallest gap (mating parts), the hole's width, or how many
    /// corners.
    pub value: f64,
}

/// Two faces, one of each part, facing each other `gap` apart; `round`
/// for a peg and a hole, `a_hole` when it is the first part's face that
/// is the hole.
#[derive(Clone, Copy, Debug)]
struct Facing {
    fa: FaceId,
    fb: FaceId,
    gap: f64,
    round: bool,
    a_hole: bool,
}

/// How far apart facing faces are still taken as mating.
fn reach(clearance: f64, tol: &Tol) -> f64 {
    (clearance * 5.0).max(tol.dist * 100.0)
}

/// The extent of `pts` along `u` and `v`.
fn span(pts: &[DVec3], u: DVec3, v: DVec3) -> (f64, f64, f64, f64) {
    pts.iter().fold(
        (
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
        ),
        |(x0, x1, y0, y1), p| {
            let (x, y) = (p.dot(u), p.dot(v));
            (x0.min(x), x1.max(x), y0.min(y), y1.max(y))
        },
    )
}

fn corners(m: &Model, f: FaceId) -> Vec<DVec3> {
    m.face(f)
        .map(|x| x.loops().flatten().map(|v| m.vertex(*v)).collect())
        .unwrap_or_default()
}

/// The faces of `a` and `b` (both placed) that face each other within
/// `reach`.
fn facing(a: &Model, b: &Model, reach: f64, tol: &Tol) -> Vec<Facing> {
    let mut out = Vec::new();
    for (fa, xa) in a.faces() {
        for (fb, xb) in b.faces() {
            match (&xa.surface, &xb.surface) {
                (Surface::Plane(pa), Surface::Plane(pb)) => {
                    let n = pa.normal;
                    if !tol.parallel(n, -pb.normal) || n.dot(pb.normal) > 0.0 {
                        continue;
                    }
                    let gap = (pb.origin - pa.origin).dot(n);
                    if gap < -tol.dist || gap > reach {
                        continue;
                    }
                    let u = n.any_orthonormal_vector();
                    let v = n.cross(u);
                    let (ax0, ax1, ay0, ay1) = span(&corners(a, fa), u, v);
                    let (bx0, bx1, by0, by1) = span(&corners(b, fb), u, v);
                    if ax1.min(bx1) - ax0.max(bx0) > tol.dist
                        && ay1.min(by1) - ay0.max(by0) > tol.dist
                    {
                        out.push(Facing {
                            fa,
                            fb,
                            gap: gap.max(0.0),
                            round: false,
                            a_hole: false,
                        });
                    }
                }
                (Surface::Cylinder(ca), Surface::Cylinder(cb)) => {
                    if ca.outward == cb.outward || !tol.parallel(ca.axis, cb.axis) {
                        continue;
                    }
                    // On one axis.
                    let off = cb.origin - ca.origin;
                    if (off - ca.axis * off.dot(ca.axis)).length() > tol.dist {
                        continue;
                    }
                    let (hole, peg) = if ca.outward { (cb, ca) } else { (ca, cb) };
                    let gap = hole.radius - peg.radius;
                    if gap < -tol.dist || gap > reach {
                        continue;
                    }
                    // Overlapping along the axis.
                    let along = |pts: Vec<DVec3>| {
                        pts.iter()
                            .fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), p| {
                                let t = p.dot(ca.axis);
                                (l.min(t), h.max(t))
                            })
                    };
                    let (a0, a1) = along(corners(a, fa));
                    let (b0, b1) = along(corners(b, fb));
                    if a1.min(b1) - a0.max(b0) > tol.dist {
                        out.push(Facing {
                            fa,
                            fb,
                            gap: gap.max(0.0),
                            round: true,
                            a_hole: !ca.outward,
                        });
                    }
                }
                _ => {}
            }
        }
    }
    out
}

/// Whether two of `faces` of `m` (flat) face each other across a gap:
/// the walls of a slot.
fn slot_walls(m: &Model, faces: &BTreeSet<FaceId>, tol: &Tol) -> bool {
    let planes: Vec<prism_math::Plane> = faces
        .iter()
        .filter_map(|f| m.face(*f)?.plane().copied())
        .collect();
    planes.iter().enumerate().any(|(i, p)| {
        planes[i + 1..].iter().any(|q| {
            tol.parallel(p.normal, -q.normal)
                && p.normal.dot(q.normal) < 0.0
                && p.normal.dot(q.origin - p.origin) > tol.dist
        })
    })
}

/// Whether two placed solids share a volume.
fn overlap(a: &Model, b: &Model) -> bool {
    match boolean::boolean(a, b, Op::Intersect) {
        Ok(both) => {
            let v: f64 = both
                .faces()
                .map(|(f, _)| prism_ops::health::face_volume(&both, f))
                .sum();
            let t = a.tol().dist;
            v > t * t * t * 1000.0
        }
        Err(_) => false,
    }
}

/// Everything the Fit Helper finds among `parts`, with the profile's
/// `clearance` and bit diameter `tool` (0: no bit). With `only`, only
/// findings that involve one of those parts.
pub fn find(
    parts: &[Part],
    clearance: f64,
    tool: f64,
    only: Option<&BTreeSet<InstanceId>>,
    tol: &Tol,
) -> Vec<Finding> {
    let placed: Vec<Model> = parts.iter().map(Part::placed).collect();
    let boxes: Vec<Option<(DVec3, DVec3)>> = placed
        .iter()
        .map(|m| bounds(m.vertices().map(|(_, p)| p)))
        .collect();
    let wanted = |i: InstanceId| only.is_none_or(|s| s.contains(&i));
    let reach = reach(clearance, tol);
    let mut out = Vec::new();
    for i in 0..parts.len() {
        for j in i + 1..parts.len() {
            let (pa, pb) = (&parts[i], &parts[j]);
            if !wanted(pa.id) && !wanted(pb.id) {
                continue;
            }
            let (Some((alo, ahi)), Some((blo, bhi))) = (boxes[i], boxes[j]) else {
                continue;
            };
            if box_gap(alo, ahi, blo, bhi) > reach {
                continue;
            }
            let (a, b) = (&placed[i], &placed[j]);
            if box_gap(alo, ahi, blo, bhi) <= tol.dist && overlap(a, b) {
                out.push(Finding {
                    kind: Kind::Overlap,
                    part: pb.id,
                    other: Some(pa.id),
                    faces: BTreeSet::new(),
                    value: 0.0,
                });
                continue;
            }
            let pairs = facing(a, b, reach, tol);
            if pairs.is_empty() {
                continue;
            }
            let gap_of = |ps: &[&Facing]| ps.iter().map(|p| p.gap).fold(f64::INFINITY, f64::min);
            // A peg in a hole: the hole gets the clearance.
            let round: Vec<&Facing> = pairs.iter().filter(|p| p.round).collect();
            if !round.is_empty() {
                let a_hole = round[0].a_hole;
                let (part, other) = if a_hole {
                    (pa.id, pb.id)
                } else {
                    (pb.id, pa.id)
                };
                out.push(Finding {
                    kind: Kind::PegInHole,
                    part,
                    other: Some(other),
                    faces: round
                        .iter()
                        .map(|p| if a_hole { p.fa } else { p.fb })
                        .collect(),
                    value: gap_of(&round),
                });
            }
            let flat: Vec<&Facing> = pairs.iter().filter(|p| !p.round).collect();
            if flat.is_empty() {
                continue;
            }
            let fa: BTreeSet<FaceId> = flat.iter().map(|p| p.fa).collect();
            let fb: BTreeSet<FaceId> = flat.iter().map(|p| p.fb).collect();
            // A tab in a slot: the slot's walls get the clearance.
            let slot = if slot_walls(b, &fb, tol) {
                Some((pb.id, pa.id, fb.clone()))
            } else if slot_walls(a, &fa, tol) {
                Some((pa.id, pb.id, fa.clone()))
            } else {
                None
            };
            if let Some((part, other, faces)) = slot {
                out.push(Finding {
                    kind: Kind::TabInSlot,
                    part,
                    other: Some(other),
                    faces,
                    value: gap_of(&flat),
                });
                continue;
            }
            // Faces flat against each other, or nearly: the second
            // part's side gets the clearance, unless swapped.
            let tight: Vec<&Facing> = flat
                .iter()
                .copied()
                .filter(|p| p.gap < clearance - tol.dist || p.gap <= tol.dist)
                .collect();
            if tight.is_empty() {
                continue;
            }
            let g = gap_of(&tight);
            out.push(Finding {
                kind: if g <= tol.dist {
                    Kind::Touching
                } else {
                    Kind::TooTight
                },
                part: pb.id,
                other: Some(pa.id),
                faces: tight.iter().map(|p| p.fb).collect(),
                value: g,
            });
        }
    }
    if tool > 0.0 {
        for p in parts.iter().filter(|p| wanted(p.id)) {
            let small: BTreeSet<FaceId> = p
                .local
                .faces()
                .filter(|(_, f)| {
                    matches!(&f.surface, Surface::Cylinder(c)
                        if !c.outward && c.radius * 2.0 < tool - tol.dist)
                })
                .map(|(id, _)| id)
                .collect();
            if let Some(w) = small
                .iter()
                .filter_map(|f| match &p.local.face(*f)?.surface {
                    Surface::Cylinder(c) => Some(c.radius * 2.0),
                    _ => None,
                })
                .reduce(f64::min)
            {
                out.push(Finding {
                    kind: Kind::HoleUnderBit,
                    part: p.id,
                    other: None,
                    faces: small,
                    value: w,
                });
            }
            let n = prism_ops::compensate::inside_corners(&p.local).len();
            if n > 0 {
                out.push(Finding {
                    kind: Kind::SharpCorners,
                    part: p.id,
                    other: None,
                    faces: BTreeSet::new(),
                    value: n as f64,
                });
            }
        }
    }
    out
}

/// How Check Fit colours a face.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Band {
    /// Overlapping another part, or touching it.
    Touching,
    /// Closer than the profile's clearance.
    Tight,
    /// In range: at least the clearance, within reach.
    InRange,
}

/// Check Fit: each face of each part within reach of another part, by
/// its smallest gap to any other part (the nearest two triangles; a face
/// inside another part counts as touching).
pub fn face_bands(
    parts: &[Part],
    clearance: f64,
    tol: &Tol,
) -> BTreeMap<(InstanceId, FaceId), Band> {
    let reach = reach(clearance, tol);
    let placed: Vec<Model> = parts.iter().map(Part::placed).collect();
    // Each part's triangles, by face.
    let tris: Vec<Vec<(FaceId, [DVec3; 3])>> = placed
        .iter()
        .map(|m| {
            let s = prism_view::Scene::build(m);
            let p = &s.mesh.positions;
            s.mesh
                .indices
                .as_chunks::<3>()
                .0
                .iter()
                .filter_map(|t| {
                    let k = *s.mesh.faces.get(t[0] as usize)? as usize;
                    let f = s.faces.get(k)?.id;
                    Some((f, [p[t[0] as usize], p[t[1] as usize], p[t[2] as usize]]))
                })
                .collect()
        })
        .collect();
    let boxes: Vec<Option<(DVec3, DVec3)>> = tris
        .iter()
        .map(|t| bounds(t.iter().flat_map(|(_, x)| x.iter().copied())))
        .collect();
    let mut out = BTreeMap::new();
    for i in 0..parts.len() {
        let Some((alo, ahi)) = boxes[i] else { continue };
        let mut gaps: BTreeMap<FaceId, f64> = BTreeMap::new();
        for j in 0..parts.len() {
            let Some((blo, bhi)) = boxes[j] else { continue };
            if i == j || box_gap(alo, ahi, blo, bhi) > reach {
                continue;
            }
            for (f, ta) in &tris[i] {
                let (tlo, thi) = bounds(ta.iter().copied()).expect("three points");
                if box_gap(tlo, thi, blo, bhi) > reach {
                    continue;
                }
                let best = gaps.entry(*f).or_insert(f64::INFINITY);
                // Inside the other part: as good as touching.
                let mid = (ta[0] + ta[1] + ta[2]) / 3.0;
                if boolean::inside(&placed[j], mid) == Some(true) {
                    *best = 0.0;
                    continue;
                }
                for (_, tb) in &tris[j] {
                    if *best == 0.0 {
                        break;
                    }
                    let (ulo, uhi) = bounds(tb.iter().copied()).expect("three points");
                    if box_gap(tlo, thi, ulo, uhi) >= best.min(reach + tol.dist) {
                        continue;
                    }
                    *best = best.min(tri_gap(ta, tb));
                }
            }
        }
        for (f, g) in gaps {
            let band = if g <= tol.dist {
                Band::Touching
            } else if g < clearance - tol.dist {
                Band::Tight
            } else if g <= reach {
                Band::InRange
            } else {
                continue;
            };
            out.insert((parts[i].id, f), band);
        }
    }
    out
}
