//! Offset of faces: inward, outward, with holes, and past where sides meet.

#![cfg(not(target_arch = "wasm32"))]

use prism_math::DVec3;
use prism_ops::{check, offset};
use prism_topo::{FaceId, Model};
use proptest::prelude::*;

fn ok(m: &Model) {
    let p = check::problems(m);
    assert!(p.is_empty(), "{p:?}");
}

fn face(m: &Model, x: f64, y: f64) -> FaceId {
    prism_ops::face_at(m, DVec3::new(x, y, 0.0)).expect("a face there")
}

fn areas(m: &Model) -> Vec<f64> {
    let mut a: Vec<f64> = m.faces().map(|(id, _)| m.face_area(id)).collect();
    a.sort_by(f64::total_cmp);
    a
}

fn close(a: &[f64], b: &[f64]) {
    assert_eq!(a.len(), b.len(), "{a:?} vs {b:?}");
    for (x, y) in a.iter().zip(b) {
        assert!((x - y).abs() < 1e-9 * (1.0 + y.abs()), "{a:?} vs {b:?}");
    }
}

fn poly(m: &mut Model, pts: &[(f64, f64)]) {
    for i in 0..pts.len() {
        let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
        prism_ops::add_segment(m, DVec3::new(a.0, a.1, 0.0), DVec3::new(b.0, b.1, 0.0));
    }
}

#[test]
fn a_square_offsets_inward_into_a_ring_and_a_middle() {
    for k in [1e-3, 1.0, 1e3] {
        let mut m = Model::new();
        prism_ops::add_rect(&mut m, 0.0, 0.0, 4.0 * k, 4.0 * k, 0.0);
        let f = face(&m, 2.0 * k, 2.0 * k);
        assert_eq!(offset::offset(&mut m, f, 1.0 * k), Some(1.0 * k));
        ok(&m);
        close(&areas(&m), &[4.0 * k * k, 12.0 * k * k]);
    }
}

#[test]
fn a_square_offsets_outward_into_a_ring() {
    let mut m = Model::new();
    prism_ops::add_rect(&mut m, 0.0, 0.0, 4.0, 4.0, 0.0);
    let f = face(&m, 2.0, 2.0);
    offset::offset(&mut m, f, -1.0);
    ok(&m);
    // The 6 x 6 outline, less the 4 x 4 face, is a ring of 20.
    close(&areas(&m), &[16.0, 20.0]);
}

#[test]
fn an_l_shape_offsets_with_mitred_corners() {
    let mut m = Model::new();
    poly(
        &mut m,
        &[
            (0.0, 0.0),
            (4.0, 0.0),
            (4.0, 2.0),
            (2.0, 2.0),
            (2.0, 4.0),
            (0.0, 4.0),
        ],
    );
    let f = face(&m, 1.0, 1.0);
    offset::offset(&mut m, f, 0.5);
    ok(&m);
    // The inner L: (0.5..3.5 x 0.5..1.5) plus (0.5..1.5 x 1.5..3.5) = 3 + 2.
    close(&areas(&m), &[5.0, 7.0]);
}

#[test]
fn a_face_with_a_hole_offsets_both_loops() {
    let mut m = Model::new();
    prism_ops::add_rect(&mut m, 0.0, 0.0, 10.0, 10.0, 0.0);
    prism_ops::add_rect(&mut m, 4.0, 4.0, 6.0, 6.0, 0.0);
    let f = face(&m, 1.0, 1.0);
    assert_eq!(m.face(f).unwrap().holes.len(), 1);
    offset::offset(&mut m, f, 1.0);
    ok(&m);
    // Outer ring 100 - 64 = 36; the middle 64 - 16 = 48; the ring round the
    // hole 16 - 4 = 12; and the hole's own face, 4.
    close(&areas(&m), &[4.0, 12.0, 36.0, 48.0]);
}

/// Owner feedback (session 15, 2026-11-19): an offset goes as far as it is
/// asked, past where its sides meet. The lines cross, sticky geometry splits
/// them, and tidying up is the user's.
#[test]
fn too_far_goes_the_whole_way_and_stays_valid() {
    let mut m = Model::new();
    prism_ops::add_rect(&mut m, 0.0, 0.0, 4.0, 2.0, 0.0);
    let f = face(&m, 1.0, 1.0);
    assert_eq!(offset::offset(&mut m, f, 5.0), Some(5.0));
    ok(&m);
    // The sides passed each other: the new outline is turned round, round
    // the old one, and still drawn.
    assert_eq!(m.edges().count(), 8);
}

#[test]
fn holes_that_meet_the_outline_are_offset_through_it() {
    let mut m = Model::new();
    prism_ops::add_rect(&mut m, 0.0, 0.0, 10.0, 10.0, 0.0);
    prism_ops::add_rect(&mut m, 2.0, 2.0, 4.0, 4.0, 0.0);
    let f = face(&m, 8.0, 8.0);
    // The hole grows and the outline shrinks: they meet at 1.
    assert_eq!(offset::offset(&mut m, f, 3.0), Some(3.0));
    ok(&m);
}

/// An offset never refuses a face because of where its loops are: after one
/// that takes the inner face down to a hair's width, the next offset still
/// works, on the sliver, on the ring, and on a rectangle drawn round it.
#[test]
fn offsets_keep_working_after_one_that_closes_up() {
    let mut m = Model::new();
    prism_ops::add_rect(&mut m, 0.0, 0.0, 4.0, 2.0, 0.0);
    let f = face(&m, 0.5, 1.0);
    offset::offset(&mut m, f, 1.0 - 1e-9);
    ok(&m);
    for (x, y) in [(2.0, 1.0), (0.5, 1.0)] {
        let g = face(&m, x, y);
        assert!(offset::offset(&mut m, g, 0.2).is_some(), "at {x}, {y}");
        ok(&m);
    }
    prism_ops::add_rect(&mut m, -3.0, -3.0, 7.0, 5.0, 0.0);
    let ring = face(&m, -2.0, -2.0);
    assert_eq!(offset::offset(&mut m, ring, 0.5), Some(0.5));
    ok(&m);
}

#[test]
fn signed_distance_is_positive_inside() {
    let mut m = Model::new();
    prism_ops::add_rect(&mut m, 0.0, 0.0, 4.0, 4.0, 0.0);
    let f = face(&m, 2.0, 2.0);
    let d = |x, y| offset::signed_distance(&m, f, DVec3::new(x, y, 0.0)).unwrap();
    assert!((d(1.0, 2.0) - 1.0).abs() < 1e-12);
    assert!((d(-0.5, 2.0) + 0.5).abs() < 1e-12);
}

#[test]
fn a_tilted_face_offsets_in_its_own_plane() {
    let mut m = Model::new();
    prism_ops::add_rect(&mut m, 0.0, 0.0, 4.0, 4.0, 0.0);
    let f = face(&m, 2.0, 2.0);
    prism_ops::push_pull(&mut m, f, 3.0, false);
    // A side wall, upright in the x-z plane at y = 0.
    let wall = m
        .faces()
        .find(|(_, fc)| fc.plane().unwrap().normal.y < -0.9)
        .map(|(id, _)| id)
        .expect("the y = 0 wall");
    offset::offset(&mut m, wall, 0.5);
    ok(&m);
    let a = m.face_area(
        m.faces()
            .filter(|(_, fc)| fc.plane().unwrap().normal.y < -0.9)
            .map(|(id, _)| id)
            .min_by(|a, b| m.face_area(*a).total_cmp(&m.face_area(*b)))
            .unwrap(),
    );
    assert!((a - 3.0 * 2.0).abs() < 1e-9, "{a}");
}

proptest! {
    #[test]
    fn convex_inward_offsets_stay_inside_and_parallel(
        n in 3usize..9,
        r in 1.0f64..10.0,
        frac in 0.05f64..0.6,
        turn in 0.0f64..1.0,
    ) {
        let mut m = Model::new();
        let pts: Vec<(f64, f64)> = (0..n)
            .map(|i| {
                let t = (i as f64 + turn) / n as f64 * std::f64::consts::TAU;
                (r * t.cos(), r * t.sin())
            })
            .collect();
        poly(&mut m, &pts);
        let f = face(&m, 0.0, 0.0);
        // The inscribed radius bounds a valid offset.
        let inr = r * (std::f64::consts::PI / n as f64).cos();
        let d = inr * frac;
        let (loops, used) = offset::offset_loops(&m, f, d).expect("an offset");
        prop_assert!((used - d).abs() < 1e-12);
        let outer = &loops[0];
        let orig: Vec<DVec3> = m.face(f).unwrap().outer.iter().map(|v| m.vertex(*v)).collect();
        for i in 0..outer.len() {
            let e1 = (outer[(i + 1) % outer.len()] - outer[i]).normalize();
            let e0 = (orig[(i + 1) % orig.len()] - orig[i]).normalize();
            prop_assert!(e1.dot(e0) > 1.0 - 1e-9);
            let s = offset::signed_distance(&m, f, outer[i]).unwrap();
            prop_assert!(s > 0.0);
        }
        offset::offset(&mut m, f, d);
        prop_assert!(check::problems(&m).is_empty());
    }
}

/// The distance whose offset loop passes through a point: past a corner it
/// follows the mitre, not the straight line to the corner (owner feedback,
/// 2026-11-08).
#[test]
fn the_distance_through_a_point_follows_the_mitred_loop() {
    let mut m = Model::new();
    poly(&mut m, &[(0.0, 0.0), (4.0, 0.0), (4.0, 4.0), (0.0, 4.0)]);
    let f = face(&m, 2.0, 2.0);
    let at = |x, y| offset::distance_through(&m, f, DVec3::new(x, y, 0.0)).unwrap();
    // Beside an edge: the plain distance.
    assert!((at(5.0, 2.0) + 1.0).abs() < 1e-9);
    assert!((at(1.0, 2.0) - 1.0).abs() < 1e-9);
    // Off a corner: the loop 2 out runs through (6, 5); straight to the
    // corner would be 2.24.
    assert!((at(6.0, 5.0) + 2.0).abs() < 1e-9, "{}", at(6.0, 5.0));
    assert!((at(-1.0, -1.5) + 1.5).abs() < 1e-9);
}

// ---------- Faces with arcs (brief 24, step 3c) ----------

use std::f64::consts::{FRAC_PI_2, PI};

fn p(x: f64, y: f64) -> DVec3 {
    DVec3::new(x, y, 0.0)
}

/// Each arc's centre and radius.
fn arcs(m: &Model) -> Vec<(DVec3, f64)> {
    m.edges()
        .filter_map(|(_, e)| match e.curve {
            prism_geom::Curve::Arc { centre, radius, .. } => Some((centre, radius)),
            _ => None,
        })
        .collect()
}

#[test]
fn a_disc_offsets_to_a_concentric_circle_both_ways() {
    for d in [0.5, -0.5] {
        let mut m = Model::new();
        prism_ops::add_circle(&mut m, p(0.0, 0.0), DVec3::Z, 2.0);
        // (face_at goes by corners, and a disc has only its two seams.)
        let (f, _) = m.faces().next().expect("the disc");
        assert_eq!(offset::offset(&mut m, f, d), Some(d));
        let r = 2.0 - d;
        assert!(
            arcs(&m)
                .iter()
                .any(|(c, rr)| c.length() < 1e-12 && (rr - r).abs() < 1e-12)
        );
        let (small, big) = if d > 0.0 { (r, 2.0) } else { (2.0, r) };
        close(&areas(&m), &{
            let mut a = vec![PI * small * small, PI * (big * big - small * small)];
            a.sort_by(f64::total_cmp);
            a
        });
        ok(&m);
    }
}

/// A 4 by 2 rectangle with corners rounded to `r`.
fn rounded(m: &mut Model, r: f64) {
    let (w, h) = (4.0, 2.0);
    prism_ops::add_segment(m, p(r, 0.0), p(w - r, 0.0));
    prism_ops::add_segment(m, p(w, r), p(w, h - r));
    prism_ops::add_segment(m, p(w - r, h), p(r, h));
    prism_ops::add_segment(m, p(0.0, h - r), p(0.0, r));
    for (c, s) in [
        (p(w - r, r), p(w - r, 0.0)),
        (p(w - r, h - r), p(w, h - r)),
        (p(r, h - r), p(r, h)),
        (p(r, r), p(0.0, r)),
    ] {
        prism_ops::add_arc(m, c, DVec3::Z, r, s, FRAC_PI_2);
    }
}

fn rounded_area(w: f64, h: f64, r: f64) -> f64 {
    w * h - (4.0 - PI) * r * r
}

#[test]
fn a_rounded_rectangle_offsets_with_smaller_corners_then_sharp_ones() {
    let mut m = Model::new();
    rounded(&mut m, 0.5);
    assert_eq!(m.face_count(), 1);
    close(&areas(&m), &[rounded_area(4.0, 2.0, 0.5)]);
    let f = face(&m, 2.0, 1.0);
    assert_eq!(offset::offset(&mut m, f, 0.25), Some(0.25));
    let inner = rounded_area(3.5, 1.5, 0.25);
    close(&areas(&m), &{
        let mut a = vec![inner, rounded_area(4.0, 2.0, 0.5) - inner];
        a.sort_by(f64::total_cmp);
        a
    });
    assert_eq!(
        arcs(&m)
            .iter()
            .filter(|(_, r)| (r - 0.25).abs() < 1e-12)
            .count(),
        4
    );
    ok(&m);
    // Past the corner radius the corners shrink away: a sharp rectangle.
    let mut m = Model::new();
    rounded(&mut m, 0.5);
    let f = face(&m, 2.0, 1.0);
    assert_eq!(offset::offset(&mut m, f, 0.75), Some(0.75));
    close(&areas(&m), &[2.5 * 0.5, rounded_area(4.0, 2.0, 0.5) - 1.25]);
    ok(&m);
}

#[test]
fn a_bite_out_of_a_square_offsets_to_a_bigger_bite() {
    let mut m = Model::new();
    prism_ops::add_segment(&mut m, p(0.0, 0.0), p(1.0, 0.0));
    prism_ops::add_segment(&mut m, p(3.0, 0.0), p(4.0, 0.0));
    prism_ops::add_segment(&mut m, p(4.0, 0.0), p(4.0, 4.0));
    prism_ops::add_segment(&mut m, p(4.0, 4.0), p(0.0, 4.0));
    prism_ops::add_segment(&mut m, p(0.0, 4.0), p(0.0, 0.0));
    // A half circle into the square, from (1, 0) over the top to (3, 0).
    prism_ops::add_arc(&mut m, p(2.0, 0.0), DVec3::Z, 1.0, p(3.0, 0.0), PI);
    assert_eq!(m.face_count(), 1);
    close(&areas(&m), &[16.0 - PI / 2.0]);
    let f = face(&m, 2.0, 3.0);
    assert_eq!(offset::offset(&mut m, f, 0.25), Some(0.25));
    // Inside: the 3.5 square from 0.25, less the circle of radius 1.25 above
    // y = 0.25.
    let (r, h) = (1.25f64, 0.25f64);
    let segment = r * r * (h / r).acos() - h * (r * r - h * h).sqrt();
    let inner = 3.5 * 3.5 - segment;
    close(&areas(&m), &{
        let mut a = vec![inner, 16.0 - PI / 2.0 - inner];
        a.sort_by(f64::total_cmp);
        a
    });
    ok(&m);
}

/// Offset of an edge chain (Drawing & Edit Polish part 4): an L of two
/// lines moves to one side with a mitred corner; one straight run, a
/// branch or an arc is refused.
#[test]
fn an_edge_chain_offsets_with_a_mitred_corner() {
    let mut m = Model::new();
    let a = DVec3::new(0.0, 0.0, 0.0);
    let b = DVec3::new(4.0, 0.0, 0.0);
    let c = DVec3::new(4.0, 3.0, 0.0);
    prism_ops::add_segment(&mut m, a, b);
    prism_ops::add_segment(&mut m, b, c);
    let all: std::collections::BTreeSet<_> = m.edges().map(|(id, _)| id).collect();
    let ch = offset::chain(&m, &all).expect("an L");
    assert!(!ch.closed);
    // Inside the L's turn is +1 for one of the two orders it may come in.
    let inside = ch.signed_distance(DVec3::new(3.0, 1.0, 0.0)).signum();
    let out = ch.offset(inside * 1.0).expect("offset");
    let want = [
        DVec3::new(0.0, 1.0, 0.0),
        DVec3::new(3.0, 1.0, 0.0),
        DVec3::new(3.0, 3.0, 0.0),
    ];
    for w in want {
        assert!(out.iter().any(|p| p.distance(w) < 1e-12), "{w} in {out:?}");
    }
    assert!((ch.signed_distance(DVec3::new(3.0, 1.0, 0.0)).abs() - 1.0).abs() < 1e-12);
    // One straight run has no side.
    let mut s = Model::new();
    prism_ops::add_segment(&mut s, a, b);
    prism_ops::add_segment(&mut s, b, DVec3::new(8.0, 0.0, 0.0));
    let all: std::collections::BTreeSet<_> = s.edges().map(|(id, _)| id).collect();
    assert_eq!(offset::chain(&s, &all), Err(offset::CHAIN_FLAT));
    // A branch.
    prism_ops::add_segment(&mut m, b, DVec3::new(4.0, -3.0, 0.0));
    let all: std::collections::BTreeSet<_> = m.edges().map(|(id, _)| id).collect();
    assert_eq!(offset::chain(&m, &all), Err(offset::CHAIN_ONE_RUN));
}
