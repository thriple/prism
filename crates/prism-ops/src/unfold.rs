//! Unfold (Shapes & Placement part 8): the flat faces joined to one face
//! laid out in that face's plane, as a sheet to cut, the way a box is
//! opened into its net. Each face turns about the edge it shares with the
//! face it hangs from until the two lie in one plane; those shared edges
//! are the folds, every other edge is cut. Faces are kept exact: a face
//! stays a plane, a line a line, an arc an arc.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use prism_math::{DAffine3, DQuat, DVec2, DVec3};
use prism_topo::{CurveId, EdgeId, Face, FaceId, Model, VertexId};

pub const NO_FACE: &str = "Click a flat face of the part to unfold from";
pub const NOT_FLAT: &str =
    "Only flat faces can be unfolded yet: curved ones (a cylinder, a cone) come later";
pub const OVERLAP: &str = "Some pieces lie over each other in the sheet: unfold from another face, or cut the part apart first";

/// An edge in the sheet: its two points, and where its middle is.
type EdgeKey = (VertexId, VertexId, (i64, i64, i64));

/// A part unfolded: the sheet, in the first face's plane, how many folds
/// it has, and whether any pieces lie over each other.
#[derive(Clone, Debug)]
pub struct Unfolded {
    pub sheet: Model,
    pub folds: usize,
    pub overlaps: bool,
}

/// Unfold the flat faces of `model` joined (edge to edge) to `root` into
/// `root`'s plane. Faces are reached breadth first from `root`, so each
/// hangs from the nearest face; an edge that more than two faces share
/// is not crossed.
pub fn unfold(model: &Model, root: FaceId) -> Result<Unfolded, &'static str> {
    let flat = |f: FaceId| model.face(f).and_then(|x| x.plane()).copied();
    if flat(root).is_none() {
        return Err(if model.face(root).is_some() {
            NOT_FLAT
        } else {
            NO_FACE
        });
    }
    let edge_faces = model.edge_faces();
    let mut place: BTreeMap<FaceId, DAffine3> = BTreeMap::new();
    let mut folds: BTreeSet<EdgeId> = BTreeSet::new();
    let mut queue = VecDeque::from([root]);
    place.insert(root, DAffine3::IDENTITY);
    while let Some(f) = queue.pop_front() {
        let Some(face) = model.face(f) else { continue };
        let nf = flat(f).ok_or(NOT_FLAT)?.normal;
        let at = place[&f];
        for side in face.sides() {
            let Some(others) = edge_faces.get(&side.edge) else {
                continue;
            };
            if others.len() != 2 {
                continue;
            }
            let g = if others[0] == f { others[1] } else { others[0] };
            if place.contains_key(&g) {
                continue;
            }
            let Some(pg) = flat(g) else {
                // A curved face joined to the part: not unfolded yet.
                return Err(NOT_FLAT);
            };
            // Turn g about the shared edge until its normal is f's: it
            // then lies in f's plane on the far side of the edge.
            let (a, b) = (model.vertex(side.from), model.vertex(side.to));
            let Some(u) = (b - a).try_normalize() else {
                continue;
            };
            let ng = pg.normal;
            let angle = u.dot(ng.cross(nf)).atan2(ng.dot(nf));
            let turn = DAffine3::from_translation(a)
                * DAffine3::from_quat(DQuat::from_axis_angle(u, angle))
                * DAffine3::from_translation(-a);
            place.insert(g, at * turn);
            folds.insert(side.edge);
            queue.push_back(g);
        }
    }

    // The sheet: every face where it was placed. Points that land on one
    // another (along a fold) are one point; so are edges.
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
    let mut outlines: Vec<Vec<DVec3>> = Vec::new();
    for (&f, at) in &place {
        let face = model.face(f).ok_or(NO_FACE)?;
        let mut vertex = |p: DVec3, sheet: &mut Model| {
            *points.entry(key(p)).or_insert_with(|| sheet.add_vertex(p))
        };
        let mut loops: Vec<Vec<VertexId>> = Vec::new();
        let mut loop_edges: Vec<Vec<EdgeId>> = Vec::new();
        for k in 0..face.loops().count() {
            let mut vs = Vec::new();
            let mut es = Vec::new();
            for side in face.loop_edges(k) {
                let e = model.edge(side.edge).ok_or(NO_FACE)?;
                let (pa, pb) = (model.vertex(side.from), model.vertex(side.to));
                let (qa, qb) = (at.transform_point3(pa), at.transform_point3(pb));
                let va = vertex(qa, &mut sheet);
                let vb = vertex(qb, &mut sheet);
                let mid = at.transform_point3(e.curve.point(pa, pb, 0.5));
                let id = (va.min(vb), va.max(vb), key(mid));
                let eid = match edges.get(&id) {
                    Some(x) => *x,
                    None => {
                        let curve = e.curve.transformed(at).ok_or(NOT_FLAT)?;
                        let cid = e
                            .curve_id
                            .map(|c| *curves.entry(c).or_insert_with(|| sheet.new_curve_id()));
                        // Stored from the edge's own first point.
                        let (from, to) = if e.a == side.from { (va, vb) } else { (vb, va) };
                        let x = sheet.add_curve_edge(from, to, curve, cid).ok_or(NOT_FLAT)?;
                        edges.insert(id, x);
                        x
                    }
                };
                vs.push(va);
                es.push(eid);
            }
            if k == 0 {
                outlines.push(
                    face.outer
                        .iter()
                        .map(|v| at.transform_point3(model.vertex(*v)))
                        .collect(),
                );
            }
            loops.push(vs);
            loop_edges.push(es);
        }
        let surface = face.surface.transformed(at).ok_or(NOT_FLAT)?;
        let outer = loops.remove(0);
        let mut out = Face::with_edges(outer, loops, surface, loop_edges);
        out.paint = face.paint;
        sheet.add_face(out);
    }
    let normal = flat(root).map_or(DVec3::Z, |p| p.normal);
    Ok(Unfolded {
        sheet,
        folds: folds.len(),
        overlaps: overlapping(&outlines, normal, tol.dist),
    })
}

/// Whether any two outlines (in one plane with this normal) overlap: an
/// edge of one crosses an edge of the other, or a point of one is well
/// inside the other.
fn overlapping(outlines: &[Vec<DVec3>], normal: DVec3, tol: f64) -> bool {
    let u = normal.any_orthonormal_vector();
    let v = normal.cross(u);
    let flat: Vec<Vec<DVec2>> = outlines
        .iter()
        .map(|o| o.iter().map(|p| DVec2::new(p.dot(u), p.dot(v))).collect())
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
    for i in 0..flat.len() {
        for j in i + 1..flat.len() {
            let (p, q) = (&flat[i], &flat[j]);
            for k in 0..p.len() {
                let (a, b) = (p[k], p[(k + 1) % p.len()]);
                for m in 0..q.len() {
                    if crosses(a, b, q[m], q[(m + 1) % q.len()]) {
                        return true;
                    }
                }
            }
            // One inside the other: its middle is inside.
            let mid = |poly: &[DVec2]| poly.iter().copied().sum::<DVec2>() / poly.len() as f64;
            if inside(mid(p), q) || inside(mid(q), p) {
                return true;
            }
        }
    }
    false
}
