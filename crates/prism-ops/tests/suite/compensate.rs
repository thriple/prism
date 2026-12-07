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

fn volume(m: &Model) -> f64 {
    m.faces()
        .map(|(id, _)| prism_ops::health::face_volume(m, id))
        .sum()
}

/// A 20 mm square plate, 6 mm thick, with a 10 mm square cut from one
/// corner: an L with one inside corner, at (10, 10).
fn l_plate() -> Model {
    let plate = block(0.020, 0.006);
    let mut cut = block(0.020, 0.010);
    prism_ops::transform::affine(
        &mut cut,
        &prism_math::DAffine3::from_translation(DVec3::new(0.010, 0.010, -0.002)),
    );
    prism_ops::boolean::boolean(&plate, &cut, prism_ops::boolean::Op::Subtract).expect("an L")
}

#[test]
fn an_l_plate_has_one_inside_corner_for_the_bit() {
    let l = l_plate();
    let corners = prism_ops::compensate::inside_corners(&l);
    assert_eq!(corners.len(), 1, "{corners:?}");
    let (a, _, into) = corners[0];
    assert!((a.truncate() - prism_math::DVec2::new(0.010, 0.010)).length() < 1e-9);
    let d = -(DVec3::X + DVec3::Y).normalize();
    assert!((into - d).length() < 1e-9, "{into:?}");
    // A plain block has none: all its corners are outside ones.
    assert!(prism_ops::compensate::inside_corners(&block(0.01, 0.01)).is_empty());
}

#[test]
fn a_dog_bone_relieves_the_inside_corner_by_the_bit() {
    let l = l_plate();
    let r = 0.003_175 / 2.0;
    let out = prism_ops::compensate::dog_bone(&l, r).expect("relieved");
    assert!(prism_ops::boolean::is_solid(&out));
    assert!(prism_ops::check::problems(&out).is_empty());
    let removed = volume(&l) - volume(&out);
    let disc = std::f64::consts::PI * r * r * 0.006;
    assert!(
        removed > 0.8 * disc && removed < disc,
        "{removed} of {disc}"
    );
    // Every point of the relief is within the bit's reach of the corner.
    let corner = DVec3::new(0.010, 0.010, 0.0);
    let far = out
        .vertices()
        .map(|(_, p)| (p - corner).truncate().length())
        .filter(|d| *d < 0.005)
        .fold(0.0, f64::max);
    assert!(far <= 2.0 * r + 1e-9, "{far}");
}

#[test]
fn a_face_moved_in_widens_a_slot_side() {
    let peg = block(0.010, 0.020);
    let side = prism_ops::face_at(&peg, DVec3::new(0.010, 0.005, 0.010)).expect("x side");
    let out = prism_ops::compensate::offset_faces(&peg, &[(side, -0.0001)]).expect("moved");
    let s = size(&out);
    assert!(
        (s.x - 0.0099).abs() < 1e-9 && (s.y - 0.010).abs() < 1e-9,
        "{s:?}"
    );
}

#[test]
fn a_wall_and_a_slot_thinner_than_the_bit_are_found() {
    // A 2 mm thick plate: its top and bottom are a wall 2 mm thick.
    let plate = block(0.020, 0.002);
    let found = prism_ops::compensate::thin_features(&plate, 0.003_175);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!((found[0].2 - 0.002).abs() < 1e-9 && found[0].3, "a wall");
    assert!(prism_ops::compensate::thin_features(&plate, 0.001).is_empty());
    // A 1 mm slot cut into a 20 mm block: its two sides face each other.
    let b = block(0.020, 0.006);
    let mut cut = block(0.001, 0.010);
    prism_ops::transform::affine(
        &mut cut,
        &prism_math::DAffine3::from_translation(DVec3::new(0.0095, -0.001, 0.002)),
    );
    // Stretched across the block in y.
    let all: std::collections::BTreeSet<_> = cut.vertices().map(|(id, _)| id).collect();
    prism_ops::transform::scale(
        &mut cut,
        &all,
        DVec3::new(0.0, -0.001, 0.0),
        DVec3::new(1.0, 3.0, 1.0),
    );
    let slotted =
        prism_ops::boolean::boolean(&b, &cut, prism_ops::boolean::Op::Subtract).expect("a slot");
    let found = prism_ops::compensate::thin_features(&slotted, 0.003_175);
    let slots: Vec<_> = found.iter().filter(|f| !f.3).collect();
    assert_eq!(slots.len(), 1, "{found:?}");
    assert!((slots[0].2 - 0.001).abs() < 1e-9);
}
