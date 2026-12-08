//! The Soften Edges window (Drawing & Edit Polish part 3): which edges
//! soften at an angle.

use std::collections::BTreeSet;

use prism_topo::{EdgeId, Model};

/// The angle (radians) between the normals of the two faces on edge `e`,
/// at its middle: 0 where they lie in one plane. None for an edge with
/// other than two faces.
pub fn face_angle(model: &Model, faces: &[prism_topo::FaceId], e: EdgeId) -> Option<f64> {
    let [f, g] = faces else { return None };
    let edge = model.edge(e)?;
    let mid = crate::rounds::middle(model, edge);
    let (a, b) = (model.face(*f)?, model.face(*g)?);
    let (na, nb) = (a.surface.normal_at(mid), b.surface.normal_at(mid));
    Some(na.cross(nb).length().atan2(na.dot(nb)))
}

/// Split `edges` into those that soften at `angle` (radians: the faces
/// meet at no more than it) and those left plain. `coplanar` off: edges
/// between faces in one plane stay plain whatever the angle. Edges with
/// other than two faces are in neither.
pub fn by_angle(
    model: &Model,
    edges: &BTreeSet<EdgeId>,
    angle: f64,
    coplanar: bool,
) -> (BTreeSet<EdgeId>, BTreeSet<EdgeId>) {
    let edge_faces = model.edge_faces();
    let (mut soft, mut plain) = (BTreeSet::new(), BTreeSet::new());
    for e in edges {
        let Some(a) = edge_faces.get(e).and_then(|fs| face_angle(model, fs, *e)) else {
            continue;
        };
        let flat = a < prism_math::tol::PARALLEL_MAX;
        if a <= angle && (coplanar || !flat) {
            soft.insert(*e);
        } else {
            plain.insert(*e);
        }
    }
    (soft, plain)
}
