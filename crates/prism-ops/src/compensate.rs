//! Tolerance compensation (Fit & Mechanisms part 4): a body grown or
//! shrunk all over by a distance, for the copy made on export. The drawn
//! model is never changed.
//!
//! Built on Shell (`shelling`): a closed body shelled by `d` with nothing
//! left open is two shells, the body as it was and its offset; the
//! offset is kept (turned to face out when it was inside).

use std::collections::BTreeSet;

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
