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
fn a_cylinder_unrolls_to_a_rectangle_with_its_ends_as_pieces() {
    let (r, h) = (1.0, 2.0);
    let m = Primitive::Cylinder { r, h }.build();
    let bottom = face_at(&m, DVec3::new(0.0, 0.0, 0.0)).expect("the bottom");
    let u = unfold(&m, bottom).expect("unrolls");
    assert_eq!(u.pieces, 3, "the wall and the two ends");
    assert!(!u.overlaps);
    let problems = check::problems(&u.sheet);
    assert!(problems.is_empty(), "{problems:?}");
    assert!(
        (area(&u.sheet) - area(&m)).abs() < 1e-6,
        "{} {}",
        area(&u.sheet),
        area(&m)
    );
    for (_, p) in u.sheet.vertices() {
        assert!(p.z.abs() < 1e-12);
    }
    // The wall: its edges are straight lines, round its circumference.
    let long: Vec<f64> = u
        .sheet
        .edges()
        .filter(|(_, e)| matches!(e.curve, prism_geom::Curve::Line))
        .map(|(_, e)| u.sheet.vertex(e.a).distance(u.sheet.vertex(e.b)))
        .collect();
    let round = 2.0 * std::f64::consts::PI * r;
    let total: f64 = long.iter().filter(|l| (**l - h).abs() > 1e-6).sum();
    assert!(
        (total - 2.0 * round).abs() < 1e-6,
        "top and bottom of the wall: {total}"
    );
}

#[test]
fn a_cone_unrolls_to_a_sector_with_exact_arcs() {
    let m = Primitive::Cone { r: 1.0, h: 2.0 }.build();
    let bottom = face_at(&m, DVec3::new(0.0, 0.0, 0.0)).expect("the bottom");
    let u = unfold(&m, bottom).expect("unrolls");
    assert!(
        (area(&u.sheet) - area(&m)).abs() < 1e-6,
        "{} {}",
        area(&u.sheet),
        area(&m)
    );
    assert!(check::problems(&u.sheet).is_empty());
    let arcs = u
        .sheet
        .edges()
        .filter(|(_, e)| matches!(e.curve, prism_geom::Curve::Arc { .. }))
        .count();
    assert!(arcs >= 4, "the sector's rim and the base's circle: {arcs}");
}

#[test]
fn spheres_are_refused_with_the_reason() {
    let m = Primitive::Sphere { r: 1.0 }.build();
    let (f, _) = m.faces().next().unwrap();
    assert_eq!(unfold(&m, f).err(), Some(NOT_FLAT));
}
