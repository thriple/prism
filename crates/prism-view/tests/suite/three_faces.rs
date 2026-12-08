//! Profiles on edges with three or more faces (View & Materials Polish
//! part 2): the two faces either side of the widest gap round the edge
//! decide, as a two-face edge's faces do.

#![cfg(not(target_arch = "wasm32"))]

use prism_math::DVec3;
use prism_topo::Model;
use prism_view::scene::Scene;

/// A 2 m box from the origin, and `extra` drawn onto it.
fn boxed(extra: &[DVec3]) -> Scene {
    let mut m = Model::new();
    prism_ops::add_rect(&mut m, 0.0, 0.0, 2.0, 2.0, 0.0);
    let f = prism_ops::face_at(&m, DVec3::new(1.0, 1.0, 0.0)).expect("base");
    let up = m.face(f).unwrap().plane().unwrap().normal.z > 0.0;
    prism_ops::push_pull(&mut m, f, if up { 2.0 } else { -2.0 }, false);
    prism_ops::sticky::add_polygon(&mut m, extra);
    Scene::build(&m)
}

/// The normals the top right edge (x = 2, z = 2) is drawn with.
fn top_right(s: &Scene) -> [DVec3; 2] {
    let e = s
        .edges
        .iter()
        .find(|e| {
            (e.a.x - 2.0).abs() < 1e-9
                && (e.b.x - 2.0).abs() < 1e-9
                && (e.a.z - 2.0).abs() < 1e-9
                && (e.b.z - 2.0).abs() < 1e-9
        })
        .expect("the edge");
    [e.normals[0].unwrap(), e.normals[1].unwrap()]
}

#[test]
fn a_face_inside_a_box_leaves_its_edge_an_outline() {
    let s = boxed(&[
        DVec3::new(2.0, 0.0, 2.0),
        DVec3::new(2.0, 2.0, 2.0),
        DVec3::new(0.0, 2.0, 0.0),
        DVec3::new(0.0, 0.0, 0.0),
    ]);
    let [a, b] = top_right(&s);
    // The box's own top and side, facing out: an outline seen from the
    // side, not from above and the side at once.
    let up = |n: DVec3| n.dot(DVec3::Z) > 0.999;
    let right = |n: DVec3| n.dot(DVec3::X) > 0.999;
    assert!((up(a) && right(b)) || (right(a) && up(b)), "{a:?} {b:?}");
}

#[test]
fn a_fin_on_an_edge_is_never_an_outline() {
    let s = boxed(&[
        DVec3::new(2.0, 0.0, 2.0),
        DVec3::new(2.0, 2.0, 2.0),
        DVec3::new(3.0, 2.0, 3.0),
        DVec3::new(3.0, 0.0, 3.0),
    ]);
    let [a, b] = top_right(&s);
    // The faces spread more than half a turn: from anywhere, some lie
    // either side. Equal normals never make an outline.
    assert!(a.dot(b) > 0.999, "{a:?} {b:?}");
}
