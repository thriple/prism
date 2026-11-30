//! Unfold (Shapes & Placement part 8): a part's flat faces opened into one
//! plane, exact, with its folds.

#![cfg(not(target_arch = "wasm32"))]

use prism_math::DVec3;
use prism_ops::primitives::Primitive;
use prism_ops::unfold::{NOT_FLAT, unfold};
use prism_ops::{check, face_at};

fn area(m: &prism_topo::Model) -> f64 {
    m.faces().map(|(id, _)| m.face_area(id)).sum()
}

#[test]
fn a_box_opens_into_its_net_in_the_bottoms_plane() {
    let m = Primitive::Box {
        w: 2.0,
        d: 3.0,
        h: 1.0,
    }
    .build();
    let bottom = face_at(&m, DVec3::new(0.0, 0.0, 0.0)).expect("the bottom");
    let u = unfold(&m, bottom).expect("unfolds");
    assert_eq!(u.sheet.face_count(), 6);
    assert_eq!(u.folds, 5, "a net of six faces has five folds");
    assert!(!u.overlaps);
    let problems = check::problems(&u.sheet);
    assert!(problems.is_empty(), "{problems:?}");
    // All in the bottom's plane, every face still flat, the same area.
    for (_, p) in u.sheet.vertices() {
        assert!(p.z.abs() < 1e-9, "{p:?}");
    }
    for (_, f) in u.sheet.faces() {
        let n = f.plane().expect("flat").normal;
        assert!((n.z.abs() - 1.0).abs() < 1e-12);
    }
    assert!((area(&u.sheet) - area(&m)).abs() < 1e-9);
    // Folds are shared edges: fewer edges than six separate faces have.
    assert_eq!(u.sheet.edge_count(), 24 - 5);
}

#[test]
fn curved_faces_are_refused_with_the_reason() {
    let m = Primitive::Cylinder { r: 1.0, h: 2.0 }.build();
    let bottom = face_at(&m, DVec3::new(0.0, 0.0, 0.0)).expect("the bottom");
    assert_eq!(unfold(&m, bottom).err(), Some(NOT_FLAT));
}
