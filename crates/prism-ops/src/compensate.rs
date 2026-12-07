//! Tolerance compensation (Fit & Mechanisms part 4): a body grown or
//! shrunk all over by a distance, for the copy made on export. The drawn
//! model is never changed.
//!
//! Built on Shell (`shelling`): a closed body shelled by `d` with nothing
//! left open is two shells, the body as it was and its offset; the
//! offset is kept (turned to face out when it was inside).

use std::collections::BTreeSet;

use prism_math::DVec3;
use prism_topo::{FaceId, Model};

/// Said when a body cannot be offset (not closed, or Shell refused it).
pub const NOT_OFFSET: &str =
    "This part could not be grown or shrunk: it needs to be a closed solid.";

/// `model`'s closed bodies, each moved out (`d` more than zero) or in
/// along every face's normal by `d`: a 10 mm peg offset by -0.1 is 9.8 mm,
/// and its holes grow by as much. Unchanged for `d` of zero.
pub fn offset_body(model: &Model, d: f64) -> Result<Model, &'static str> {
    if d == 0.0 || model.faces().next().is_none() {
        return Ok(model.clone());
    }
    if !crate::boolean::is_solid(model) {
        return Err(NOT_OFFSET);
    }
    let faces: BTreeSet<FaceId> = model.faces().map(|(id, _)| id).collect();
    let (built, _) =
        crate::shelling::slab(model, &faces, &BTreeSet::new(), d).map_err(|_| NOT_OFFSET)?;
    // The shell's faces that are where the body's were: every corner at
    // one of the body's corners (the offset's corners all moved by `d`).
    let tol = model.tol();
    let corners: Vec<prism_math::DVec3> = model.vertices().map(|(_, p)| p).collect();
    let on_body = |m: &Model, f: FaceId| {
        m.face(f).is_some_and(|face| {
            face.outer
                .iter()
                .chain(face.holes.iter().flatten())
                .map(|v| m.vertex(*v))
                .all(|p| corners.iter().any(|q| tol.same_point(p, *q)))
        })
    };
    let mut out = built.clone();
    let drop: BTreeSet<FaceId> = built
        .faces()
        .map(|(id, _)| id)
        .filter(|f| on_body(&built, *f))
        .collect();
    crate::thicken::remove_faces(&mut out, &drop);
    crate::health::remove_stray(&mut out);
    if d < 0.0 {
        // The inner wall faces into the hollow: turn it to face out.
        let all: BTreeSet<FaceId> = out.faces().map(|(id, _)| id).collect();
        crate::health::reverse(&mut out, &all);
    }
    if !crate::boolean::is_solid(&out) {
        return Err(NOT_OFFSET);
    }
    Ok(out)
}

/// Said when a face of a modifier could not be moved.
pub const FACE_NOT_MOVED: &str =
    "A face with a tolerance modifier could not be moved: it went out as drawn.";

/// `model` with each face moved along its own normal by its distance
/// (out for more than zero), the way Push/Pull moves it: a slot's side
/// faces moved in by -0.1 make it 0.2 mm wider; a hole's wall moved by
/// -0.1 makes the hole 0.2 mm wider. Faces gone from the model are
/// skipped; a face that cannot be moved is an error.
pub fn offset_faces(model: &Model, faces: &[(FaceId, f64)]) -> Result<Model, &'static str> {
    let mut m = model.clone();
    for (f, d) in faces {
        if *d == 0.0 || m.face(*f).is_none() {
            continue;
        }
        if crate::pushpull::push_pull(&mut m, *f, *d, false) == crate::pushpull::Pulled::Nothing {
            return Err(FACE_NOT_MOVED);
        }
    }
    Ok(m)
}

/// Said when a dog-bone could not be cut.
pub const NO_DOG_BONE: &str =
    "The inside corners could not be relieved: the part needs to be a closed solid.";

/// The inside corners a router bit of radius `r`, cutting down the
/// part's own blue axis, cannot reach: straight edges along blue between
/// two flat faces, with the solid wrapped more than half way round them.
/// Each is the edge's two ends and the way into the solid along the
/// corner's middle.
pub fn inside_corners(model: &Model) -> Vec<(DVec3, DVec3, DVec3)> {
    let tol = model.tol();
    let faces: Vec<crate::shell::ShellFace> = model
        .faces()
        .filter_map(|(id, _)| crate::shell::ShellFace::of(model, id))
        .collect();
    let mut out = Vec::new();
    for (e, fs) in model.edge_faces() {
        let [f1, f2] = fs[..] else { continue };
        let Some(edge) = model.edge(e) else { continue };
        if !matches!(edge.curve, prism_geom::Curve::Line) {
            continue;
        }
        let (a, b) = (model.vertex(edge.a), model.vertex(edge.b));
        let along = b - a;
        if !tol.parallel_over(along.normalize_or_zero(), DVec3::Z, along.length()) {
            continue;
        }
        let (Some(p1), Some(p2)) = (
            model.face(f1).and_then(|f| f.plane().copied()),
            model.face(f2).and_then(|f| f.plane().copied()),
        ) else {
            continue;
        };
        let (n1, n2) = (p1.normal, p2.normal);
        if tol.parallel(n1, n2) {
            continue;
        }
        // Beside a convex edge, a step out from one face and back in
        // across the other is outside; beside an inside corner it is in
        // the solid.
        let mid = (a + b) / 2.0;
        let eps = tol.dist * 20.0;
        let probe = mid + (n1 - n2 * 0.5) * eps;
        let probe2 = mid + (n2 - n1 * 0.5) * eps;
        let inside = |p| crate::shell::winding(&faces, p, &tol).is_some_and(|w| w >= 1);
        if inside(probe) && inside(probe2) {
            out.push((a, b, -(n1 + n2).normalize()));
        }
    }
    out
}

/// `model` with a round relief of radius `r` cut at each of its
/// [`inside_corners`], through the corner (a dog-bone), so a square
/// corner of the part it fits fits all the way in.
pub fn dog_bone(model: &Model, r: f64) -> Result<Model, &'static str> {
    if r <= 0.0 {
        return Ok(model.clone());
    }
    if !crate::boolean::is_solid(model) {
        return Err(NO_DOG_BONE);
    }
    let tol = model.tol();
    let faces: Vec<crate::shell::ShellFace> = model
        .faces()
        .filter_map(|(id, _)| crate::shell::ShellFace::of(model, id))
        .collect();
    // Past an end with nothing beyond it (a plate cut through), the
    // cutter runs on a little, so it does not end in the part's own face;
    // against a floor (a pocket) it stops there.
    let open = |p: DVec3| crate::shell::winding(&faces, p, &tol) == Some(0);
    let mut m = model.clone();
    for (a, b, into) in inside_corners(model) {
        let (mut lo, mut hi) = if a.z < b.z { (a, b) } else { (b, a) };
        let eps = tol.dist * 20.0;
        if open(lo + into * r - DVec3::Z * eps) {
            lo -= DVec3::Z * r;
        }
        if open(hi + into * r + DVec3::Z * eps) {
            hi += DVec3::Z * r;
        }
        // A circle pulled up, as a person would draw it.
        let mut c = Model::new();
        crate::add_circle(&mut c, DVec3::ZERO, DVec3::Z, r);
        let Some(base) = crate::face_at(&c, DVec3::ZERO) else {
            return Err(NO_DOG_BONE);
        };
        let up = c
            .face(base)
            .and_then(|f| f.plane())
            .map_or(1.0, |p| p.normal.z);
        crate::pushpull::push_pull(&mut c, base, (hi.z - lo.z) * up, false);
        // The circle reaches a little past the corner (10 tolerances), so
        // it crosses both walls instead of just touching their edge.
        let at = lo + into * (r - tol.dist * 10.0);
        crate::transform::affine(&mut c, &prism_math::DAffine3::from_translation(at));
        m = crate::boolean::boolean(&m, &c, crate::boolean::Op::Subtract)
            .map_err(|_| NO_DOG_BONE)?;
    }
    Ok(m)
}

/// Walls thinner and slots narrower than `min` (Model Health's minimum
/// feature, part 4b): pairs of flat faces facing straight away from each
/// other (a wall, material between) or straight at each other (a slot,
/// air between), less than `min` apart, whose outlines overlap seen along
/// their normal (by their boxes, so an L-shaped face can overlap a face
/// beside it that it does not really face). Each is the two faces, their
/// distance apart, and whether it is a wall.
pub fn thin_features(model: &Model, min: f64) -> Vec<(FaceId, FaceId, f64, bool)> {
    let tol = model.tol();
    if min <= tol.dist {
        return Vec::new();
    }
    let flat: Vec<(FaceId, prism_math::Plane, Vec<DVec3>)> = model
        .faces()
        .filter_map(|(id, f)| {
            let p = *f.plane()?;
            let pts = f.loops().flatten().map(|v| model.vertex(*v)).collect();
            Some((id, p, pts))
        })
        .collect();
    let mut out = Vec::new();
    for (i, (fa, pa, a)) in flat.iter().enumerate() {
        for (fb, pb, b) in &flat[i + 1..] {
            let n = pa.normal;
            if !tol.parallel(n, -pb.normal) || n.dot(pb.normal) > 0.0 {
                continue;
            }
            let gap = (pb.origin - pa.origin).dot(n);
            if gap.abs() <= tol.dist || gap.abs() >= min {
                continue;
            }
            // Seen along the normal: the two boxes overlap, by more than
            // the tolerance each way.
            let u = n.any_orthonormal_vector();
            let v = n.cross(u);
            let span = |pts: &[DVec3]| {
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
            };
            let (ax0, ax1, ay0, ay1) = span(a);
            let (bx0, bx1, by0, by1) = span(b);
            let over =
                ax1.min(bx1) - ax0.max(bx0) > tol.dist && ay1.min(by1) - ay0.max(by0) > tol.dist;
            if over {
                // Faces pointing away from each other hold material
                // between them: b is behind a.
                out.push((*fa, *fb, gap.abs(), gap < 0.0));
            }
        }
    }
    out
}
