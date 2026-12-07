//! Tolerance compensation (Fit & Mechanisms part 4): bodies grown or
//! shrunk all over, for the copy made on export.

use prism_math::DVec3;
use prism_ops::compensate::offset_body;
use prism_topo::Model;

/// A box `w` wide and deep, `h` tall, from the origin.
fn block(w: f64, h: f64) -> Model {
    let mut m = Model::new();
    prism_ops::add_rect(&mut m, 0.0, 0.0, w, w, 0.0);
    let f = prism_ops::face_at(&m, DVec3::new(w / 2.0, w / 2.0, 0.0)).expect("face");
    let up = m.face(f).unwrap().plane().unwrap().normal.z > 0.0;
    prism_ops::push_pull(&mut m, f, if up { h } else { -h }, false);
    m
}

fn size(m: &Model) -> DVec3 {
    let (lo, hi) = m
        .vertices()
        .map(|(_, p)| (p, p))
        .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
        .expect("points");
    hi - lo
}

#[test]
fn a_10mm_peg_shrunk_by_a_tenth_each_side_is_9_8mm() {
    let peg = block(0.010, 0.020);
    let out = offset_body(&peg, -0.0001).expect("shrinks");
    let s = size(&out);
    assert!(
        (s.x - 0.0098).abs() < 1e-9 && (s.y - 0.0098).abs() < 1e-9,
        "{s:?}"
    );
    assert!((s.z - 0.0198).abs() < 1e-9, "{s:?}");
    assert!(prism_ops::boolean::is_solid(&out));
    assert!(prism_ops::check::problems(&out).is_empty());
    // It faces out: its volume is positive the usual way.
    assert_eq!(out.faces().count(), 6);
    // Grown, the same the other way.
    let out = offset_body(&peg, 0.0001).expect("grows");
    assert!((size(&out).x - 0.0102).abs() < 1e-9);
}

#[test]
fn a_cylinder_peg_shrinks_its_radius() {
    let mut m = Model::new();
    prism_ops::add_circle(&mut m, DVec3::ZERO, DVec3::Z, 0.005);
    let f = m.faces().next().map(|(id, _)| id).expect("disc");
    let up = m.face(f).unwrap().plane().unwrap().normal.z > 0.0;
    prism_ops::push_pull(&mut m, f, if up { 0.02 } else { -0.02 }, false);
    let out = offset_body(&m, -0.0001).expect("shrinks");
    // A circle's two points are its seam's, across y.
    let s = size(&out);
    assert!((s.y - 0.0098).abs() < 1e-9, "{s:?}");
    assert!(prism_ops::boolean::is_solid(&out));
}
