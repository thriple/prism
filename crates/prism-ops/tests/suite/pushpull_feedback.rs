//! Push/Pull cases from the owner's testing (2026-11-08).

use prism_math::DVec3;
use prism_ops::check;
use prism_topo::Model;

fn v(x: f64, y: f64, z: f64) -> DVec3 {
    DVec3::new(x, y, z)
}

fn poly(m: &mut Model, pts: &[DVec3]) {
    for i in 0..pts.len() {
        prism_ops::add_segment(m, pts[i], pts[(i + 1) % pts.len()]);
    }
}

fn cube() -> Model {
    let mut m = Model::new();
    prism_ops::add_rect(&mut m, 0.0, 0.0, 4.0, 4.0, 0.0);
    let f = prism_ops::face_at(&m, v(2.0, 2.0, 0.0)).expect("base");
    prism_ops::push_pull(&mut m, f, 4.0, false);
    m
}

/// Every edge has exactly two faces: a closed solid with nothing missing.
fn closed(m: &Model) {
    let ef = m.edge_faces();
    for (id, e) in m.edges() {
        let n = ef.get(&id).map_or(0, |v| v.len());
        assert_eq!(
            n,
            2,
            "edge {:?}-{:?} has {n} faces",
            m.vertex(e.a),
            m.vertex(e.b)
        );
    }
}

fn normal_at(m: &Model, p: DVec3) -> DVec3 {
    let f = prism_ops::face_at(m, p).unwrap_or_else(|| panic!("a face at {p:?}"));
    m.face(f).expect("face").plane().unwrap().normal
}

#[allow(dead_code)]
fn dump(m: &Model) {
    for (id, f) in m.faces() {
        let pts: Vec<_> = m.points(&f.outer).iter().map(|p| (p.x, p.y, p.z)).collect();
        eprintln!(
            "{id:?} n={:?} outer={pts:?} holes={}",
            f.plane().unwrap().normal,
            f.holes.len()
        );
    }
}

#[test]
fn pushing_a_top_down_past_a_box_pulled_from_a_side() {
    let mut m = cube();
    // A rectangle on the side x = 4, reaching above half height, pulled out.
    poly(
        &mut m,
        &[
            v(4.0, 1.0, 1.0),
            v(4.0, 3.0, 1.0),
            v(4.0, 3.0, 3.5),
            v(4.0, 1.0, 3.5),
        ],
    );
    let r = prism_ops::face_at(&m, v(4.0, 2.0, 2.0)).expect("rect");
    prism_ops::push_pull(&mut m, r, 2.0, false);
    assert!(check::problems(&m).is_empty(), "{:?}", check::problems(&m));
    let top = prism_ops::face_at(&m, v(2.0, 2.0, 4.0)).expect("top");
    prism_ops::push_pull(&mut m, top, -2.0, false);
    assert!(check::problems(&m).is_empty(), "{:?}", check::problems(&m));
    closed(&m);
    // The pulled box's back, above the lowered top, is now closed, facing
    // into the cube's side (outward from the pulled box).
    assert_eq!(normal_at(&m, v(4.0, 2.0, 3.0)), v(-1.0, 0.0, 0.0));
    // Where the two still touch, there is no face between them.
    assert!(prism_ops::face_at(&m, v(4.0, 2.0, 1.5)).is_none());
    // The side around it is still there, facing out.
    assert_eq!(normal_at(&m, v(4.0, 0.5, 1.0)), v(1.0, 0.0, 0.0));
}

#[test]
fn pushing_a_ring_back_takes_its_walls_along() {
    let mut m = cube();
    let top = prism_ops::face_at(&m, v(2.0, 2.0, 4.0)).expect("top");
    prism_ops::offset::offset(&mut m, top, 1.0);
    let mid = prism_ops::face_at(&m, v(2.0, 2.0, 4.0)).expect("middle");
    prism_ops::push_pull(&mut m, mid, 2.0, false);
    let top2 = prism_ops::face_at(&m, v(2.0, 2.0, 6.0)).expect("top of pulled box");
    prism_ops::offset::offset(&mut m, top2, 0.5);
    let ring = prism_ops::face_at(&m, v(1.2, 2.0, 6.0)).expect("ring");
    prism_ops::push_pull(&mut m, ring, -1.0, false);
    assert!(check::problems(&m).is_empty(), "{:?}", check::problems(&m));
    closed(&m);
    // The middle stays up, on four new walls; the outer walls got shorter.
    assert!(
        prism_ops::face_at(&m, v(2.0, 2.0, 6.0)).is_some(),
        "the middle stays"
    );
    assert_eq!(normal_at(&m, v(1.0, 2.0, 4.5)), v(-1.0, 0.0, 0.0));
    assert!(
        prism_ops::face_at(&m, v(1.0, 2.0, 5.5)).is_none(),
        "no wall above the ring"
    );
    assert!(
        prism_ops::face_at(&m, v(1.2, 2.0, 5.0)).is_some(),
        "the ring moved down"
    );
    assert!(
        prism_ops::face_at(&m, v(1.2, 2.0, 6.0)).is_none(),
        "nothing left at the old height"
    );
}

#[test]
fn pushing_a_ring_all_the_way_back_leaves_no_slivers() {
    let mut m = cube();
    let top = prism_ops::face_at(&m, v(2.0, 2.0, 4.0)).expect("top");
    prism_ops::offset::offset(&mut m, top, 1.0);
    let mid = prism_ops::face_at(&m, v(2.0, 2.0, 4.0)).expect("middle");
    prism_ops::push_pull(&mut m, mid, 2.0, false);
    let top2 = prism_ops::face_at(&m, v(2.0, 2.0, 6.0)).expect("top of pulled box");
    prism_ops::offset::offset(&mut m, top2, 0.5);
    let ring = prism_ops::face_at(&m, v(1.2, 2.0, 6.0)).expect("ring");
    prism_ops::push_pull(&mut m, ring, -2.0, false);
    assert!(check::problems(&m).is_empty(), "{:?}", check::problems(&m));
    closed(&m);
    assert_eq!(normal_at(&m, v(1.2, 2.0, 4.0)), v(0.0, 0.0, 1.0));
    assert!(
        prism_ops::face_at(&m, v(2.0, 2.0, 6.0)).is_some(),
        "the middle stays"
    );
}

#[test]
fn two_boxes_of_different_heights_join() {
    let mut m = Model::new();
    prism_ops::add_rect(&mut m, 0.0, 0.0, 2.0, 2.0, 0.0);
    prism_ops::add_rect(&mut m, 2.0, 0.0, 4.0, 2.0, 0.0);
    let a = prism_ops::face_at(&m, v(1.0, 1.0, 0.0)).expect("a");
    prism_ops::push_pull(&mut m, a, 3.0, false);
    let b = prism_ops::face_at(&m, v(3.0, 1.0, 0.0)).expect("b");
    prism_ops::push_pull(&mut m, b, 1.0, false);
    assert!(check::problems(&m).is_empty(), "{:?}", check::problems(&m));
    // (Not checked as closed: a rectangle sharing an edge gets no base when
    // pulled, which is older behaviour.)
    // The boxes join: no face between them below the lower top, and the
    // taller box's wall above it.
    assert!(prism_ops::face_at(&m, v(2.0, 1.0, 0.5)).is_none());
    assert_eq!(normal_at(&m, v(2.0, 1.0, 2.0)), v(1.0, 0.0, 0.0));
}

fn block(m: &mut Model, x0: f64, y0: f64, x1: f64, y1: f64, h: f64) {
    prism_ops::add_rect(m, x0, y0, x1, y1, 0.0);
    let f = prism_ops::face_at(m, v((x0 + x1) / 2.0, (y0 + y1) / 2.0, 0.0)).expect("base");
    prism_ops::push_pull(m, f, h, false);
}

/// The owner's three blocks: B's side pulled until it meets A, then B's
/// front pushed in. Where faces meet back to back they go, as in SketchUp,
/// so nothing is left inside to show up later as a trench.
#[test]
fn pulling_a_face_flush_against_another_joins_the_blocks() {
    let mut m = Model::new();
    block(&mut m, 0.0, 0.0, 2.0, 2.0, 2.0); // A
    block(&mut m, 3.0, 0.5, 5.0, 2.5, 1.5); // B, a gap and an offset away
    let side = prism_ops::face_at(&m, v(3.0, 1.5, 0.75)).expect("B's side");
    prism_ops::push_pull(&mut m, side, 1.0, false);
    assert!(check::problems(&m).is_empty(), "{:?}", check::problems(&m));
    closed(&m);
    // Where B meets A there is no face; A's side stays above and beside B.
    assert!(
        prism_ops::face_at(&m, v(2.0, 1.0, 0.75)).is_none(),
        "no face between A and B"
    );
    assert_eq!(normal_at(&m, v(2.0, 1.0, 1.75)), v(1.0, 0.0, 0.0));
    assert_eq!(normal_at(&m, v(2.0, 0.25, 0.75)), v(1.0, 0.0, 0.0));

    // Push B's front in: A's side is uncovered there, and nothing else.
    let front = prism_ops::face_at(&m, v(4.0, 0.5, 0.75)).expect("B's front");
    prism_ops::push_pull(&mut m, front, -1.0, false);
    assert!(check::problems(&m).is_empty(), "{:?}", check::problems(&m));
    closed(&m);
    assert_eq!(normal_at(&m, v(2.0, 1.0, 0.75)), v(1.0, 0.0, 0.0));
    assert!(
        prism_ops::face_at(&m, v(2.0, 2.0, 0.75)).is_none(),
        "nothing left inside"
    );
}

/// The solid rule (DECISIONS #31): B's side pulled past A's side, into A.
/// The blocks join; nothing of either is left inside the other.
#[test]
fn pulling_a_block_into_another_joins_them() {
    let mut m = Model::new();
    block(&mut m, 0.0, 0.0, 2.0, 2.0, 2.0); // A
    block(&mut m, 3.0, 0.5, 5.0, 1.5, 1.0); // B
    let side = prism_ops::face_at(&m, v(3.0, 1.0, 0.5)).expect("B's side");
    prism_ops::push_pull(&mut m, side, 1.5, false); // 0.5 into A
    assert!(check::problems(&m).is_empty(), "{:?}", check::problems(&m));
    closed(&m);
    assert!(
        prism_ops::face_at(&m, v(1.5, 1.0, 0.5)).is_none(),
        "B's end is not left inside A"
    );
    assert!(
        prism_ops::face_at(&m, v(1.75, 1.2, 1.0)).is_none(),
        "B's top is not left inside A"
    );
    // A's side has a hole where B goes in, and is still there around it.
    assert!(prism_ops::face_at(&m, v(2.0, 1.0, 0.5)).is_none());
    assert_eq!(normal_at(&m, v(2.0, 1.0, 1.5)), v(1.0, 0.0, 0.0));
}

/// A box's side pulled toward a smaller block stops at it and joins it
/// (owner, 2026-11-09: Push/Pull never passes through a face; this used to
/// swallow the block).
#[test]
fn a_pull_stops_at_a_smaller_block_and_joins_it() {
    let mut m = Model::new();
    block(&mut m, 0.0, 0.0, 2.0, 4.0, 3.0); // big
    block(&mut m, 3.0, 1.0, 4.0, 2.0, 1.0); // small, beside it
    let side = prism_ops::face_at(&m, v(2.0, 3.0, 1.5)).expect("big's side");
    prism_ops::push_pull(&mut m, side, 3.0, false);
    assert!(check::problems(&m).is_empty(), "{:?}", check::problems(&m));
    closed(&m);
    // The side stopped at x = 3, flush with the block's near side.
    assert_eq!(normal_at(&m, v(3.0, 3.0, 1.5)), v(1.0, 0.0, 0.0));
    assert!(
        prism_ops::face_at(&m, v(5.0, 3.0, 1.5)).is_none(),
        "not past it"
    );
    // The two joined: no wall left between them, and the block's far side
    // is still there.
    assert!(
        prism_ops::face_at(&m, v(3.0, 1.5, 0.5)).is_none(),
        "no wall between"
    );
    assert_eq!(normal_at(&m, v(4.0, 1.5, 0.5)), v(1.0, 0.0, 0.0));
    // With Alt (new loop) it is not limited.
    let mut m = Model::new();
    block(&mut m, 0.0, 0.0, 2.0, 4.0, 3.0);
    block(&mut m, 3.0, 1.0, 4.0, 2.0, 1.0);
    let side = prism_ops::face_at(&m, v(2.0, 3.0, 1.5)).expect("big's side");
    prism_ops::push_pull(&mut m, side, 3.0, true);
    assert!(
        prism_ops::face_at(&m, v(5.0, 3.0, 1.5)).is_some(),
        "out to x = 5"
    );
}

/// A lone rectangle and an open box are never touched by the rule.
#[test]
fn faces_that_enclose_nothing_stay() {
    let mut m = Model::new();
    block(&mut m, 0.0, 0.0, 2.0, 2.0, 2.0);
    let top = prism_ops::face_at(&m, v(1.0, 1.0, 2.0)).expect("top");
    prism_ops::remove(
        &mut m,
        &prism_ops::Selection {
            faces: [top].into(),
            ..Default::default()
        },
    );
    let n = m.face_count();
    let side = prism_ops::face_at(&m, v(2.0, 1.0, 1.0)).expect("side");
    prism_ops::push_pull(&mut m, side, 1.0, false);
    assert_eq!(m.face_count(), n, "the open box keeps its faces");
}

/// A window pushed in past the back of a box cuts a tunnel: nothing sticks
/// out of the back, and the back has the opening (DECISIONS #31).
#[test]
fn pushing_a_window_out_through_the_back_cuts_a_tunnel() {
    let mut m = Model::new();
    block(&mut m, 0.0, 0.0, 4.0, 4.0, 2.0);
    poly(
        &mut m,
        &[
            v(1.0, 0.0, 0.5),
            v(3.0, 0.0, 0.5),
            v(3.0, 0.0, 1.5),
            v(1.0, 0.0, 1.5),
        ],
    );
    let win = prism_ops::face_at(&m, v(2.0, 0.0, 1.0)).expect("window");
    prism_ops::push_pull(&mut m, win, -6.0, false);
    assert!(check::problems(&m).is_empty(), "{:?}", check::problems(&m));
    closed(&m);
    let (_, hi) = m.bbox().expect("box");
    assert!((hi.y - 4.0).abs() < 1e-9, "nothing sticks out of the back");
    assert!(
        prism_ops::face_at(&m, v(2.0, 4.0, 1.0)).is_none(),
        "the back is open"
    );
    assert!(
        prism_ops::face_at(&m, v(2.0, 0.0, 1.0)).is_none(),
        "the front is open"
    );
    assert_eq!(
        normal_at(&m, v(1.0, 2.0, 1.0)),
        v(1.0, 0.0, 0.0),
        "the tunnel's wall faces in"
    );
}

/// A plate far thinner than it is wide (the renderer's thin-plate test:
/// 0.5 mm by 30 m) keeps all six faces: the solid rule's test points stay
/// inside the plate.
#[test]
fn a_very_thin_plate_keeps_its_faces() {
    for s in [1.5, 30.0, 300.0] {
        let mut m = Model::new();
        let t = 0.0005;
        prism_ops::add_rect(&mut m, -s / 2.0, 0.0, s / 2.0, t, 0.0);
        let f = prism_ops::face_at(&m, v(0.0, t / 2.0, 0.0)).expect("base");
        let up = m.face(f).unwrap().plane().unwrap().normal.z > 0.0;
        prism_ops::push_pull(&mut m, f, if up { s } else { -s }, false);
        // And a box behind it, pulled up as a solid of its own.
        prism_ops::add_rect(
            &mut m,
            -s * 0.2,
            t + 0.01,
            s * 0.2,
            t + 0.01 + s * 0.2,
            s * 0.3,
        );
        let g = prism_ops::face_at(&m, v(0.0, t + 0.01 + s * 0.1, s * 0.3)).expect("detail");
        let up = m.face(g).unwrap().plane().unwrap().normal.z > 0.0;
        prism_ops::push_pull(&mut m, g, if up { s * 0.4 } else { -s * 0.4 }, false);
        assert_eq!(m.face_count(), 12, "size {s}");
        closed(&m);
    }
}

/// Found while building Exact Curves 4b: a lone face pushed back (against
/// its normal) left only one face, because its walls faced in and the
/// inside test took them. It makes a box the other way, facing out.
#[test]
fn a_lone_face_pushed_back_makes_a_box() {
    let mut m = Model::new();
    prism_ops::add_rect(&mut m, 0.0, 0.0, 1.0, 1.0, 0.0);
    let f = m.faces().next().map(|(id, _)| id).expect("a face");
    prism_ops::push_pull(&mut m, f, -1.0, false);
    assert_eq!(m.face_count(), 6);
    let h = prism_ops::health::check(&m);
    assert_eq!((h.watertight, h.leaky), (1, 0));
    assert!(h.reversed.is_empty(), "{h:?}");
    assert_eq!(prism_ops::check::problems(&m), Vec::<String>::new());
}

/// The owner's wedge (session 5, 2026-11-09): a triangle drawn on a box's
/// back plane, against its upright edge, pushed back along the box. The
/// box's side faces the triangle, so that edge gets a wall (it used to
/// slide, squashing the side and leaving the wedge open with two walls
/// facing in). The triangle stays as the wedge's back.
#[test]
fn a_triangle_against_a_box_pushed_back_makes_a_closed_wedge() {
    let mut m = Model::new();
    block(&mut m, 0.0, 0.0, 2.0, 2.0, 2.0);
    poly(
        &mut m,
        &[v(2.0, 2.0, 0.0), v(2.0, 2.0, 2.0), v(6.0, 2.0, 0.0)],
    );
    let tri = prism_ops::face_at(&m, v(3.0, 2.0, 0.5)).expect("the triangle");
    let n = m.face(tri).unwrap().plane().unwrap().normal;
    prism_ops::push_pull(&mut m, tri, -2.0 * n.y, false);
    assert!(check::problems(&m).is_empty(), "{:?}", check::problems(&m));
    closed(&m);
    let h = prism_ops::health::check(&m);
    assert_eq!((h.watertight, h.leaky), (1, 0));
    assert!(h.reversed.is_empty(), "{h:?}");
    assert_eq!(
        normal_at(&m, v(3.0, 2.0, 0.5)),
        v(0.0, 1.0, 0.0),
        "the back"
    );
    assert_eq!(
        normal_at(&m, v(3.0, 1.0, 0.0)),
        v(0.0, 0.0, -1.0),
        "the bottom"
    );
    assert!(
        normal_at(&m, v(4.0, 1.0, 1.0)).z > 0.0,
        "the slope faces up"
    );
    // The box's side is inside the joined solid now.
    assert!(prism_ops::face_at(&m, v(2.0, 1.0, 1.0)).is_none());
}

/// Owner report (2026-11-24, recorded session `Prism_session_6.json`,
/// building a door): an arc drawn with both ends snapped onto an existing
/// box edge (a half circle, bulging away from the box) makes a small flap
/// face attached to that edge — which now has three faces on it (the box's
/// own two, plus the flap). Pulling the flap up far enough that its new
/// edge lands exactly on the box's own top corners (its vertices weld onto
/// them, `transform::weld_new`) never refused, and the box's own wall came
/// out with a face that used an edge far from it that was not on its
/// surface: silently corrupted geometry, read by the owner as "inside out"
/// faces. Root cause: `apply_weld` rebuilds any edge whose endpoints
/// changed under a new id, but `Model::link`'s relink only knew to search
/// by vertex pair, which can name the wrong edge once more than one
/// candidate joins the same two vertices (two edges can join the same two
/// points without being the same curve). `apply_weld` now carries its old
/// id -> new id edge map into `Model::edit_face_remapped`, so a face
/// follows its own edge to its new id first.
///
/// This fixes the corruption: the pull now succeeds (no refusal) and
/// never produces a face naming an edge that isn't its own. It does not
/// yet make the flap fully *join* the box into one closed solid (its own
/// cap, where the arc meets the box's top, is still left open) — that is
/// a second, separate gap in Push/Pull's "does this shape need its own
/// closing face" decision, left for its own fix: an attempt at it here
/// broke an already-correct, unrelated case (a flat face pulled out
/// beside a lofted one, `the_back_of_a_lofted_face_pulls_out_in_the_recorded_session`
/// in `prism-tools/tests/curved.rs`), so it was backed out rather than
/// shipped half right.
#[test]
fn a_flap_glued_to_a_box_edge_pulls_without_corrupting_its_wall() {
    let mut m = Model::new();
    block(&mut m, 0.0, 0.0, 4.0, 4.0, 4.0);
    // A half circle on the base, chord along the box's own edge x = 0,
    // bulging out to x = -2 (away from the box).
    prism_ops::add_arc(
        &mut m,
        v(0.0, 2.0, 0.0),
        v(0.0, 0.0, 1.0),
        2.0,
        v(0.0, 4.0, 0.0),
        std::f64::consts::PI,
    );
    let flap = prism_ops::face_at(&m, v(-1.0, 2.0, 0.0)).expect("the flap");
    // The shared edge now has three faces: the box's base, its own side,
    // and the flap.
    let shared = m
        .edges()
        .find(|(_, e)| {
            let (a, b) = (m.vertex(e.a), m.vertex(e.b));
            matches!(e.curve, prism_geom::Curve::Line)
                && a.distance(v(0.0, 0.0, 0.0)) < 1e-9
                && b.distance(v(0.0, 4.0, 0.0)) < 1e-9
        })
        .map(|(id, _)| id)
        .expect("the box's own edge");
    assert_eq!(m.edge_faces().get(&shared).map(|v| v.len()), Some(3));
    // The flap's own normal is -z (same as the box's base), so -4.0 pulls
    // it up by 4.0: exactly to the box's own top corners.
    let pulled = prism_ops::push_pull(&mut m, flap, -4.0, false);
    assert!(matches!(
        pulled,
        prism_ops::pushpull::Pulled::Extruded { .. }
    ));
    // The actual corruption the owner hit: a face using an edge that was
    // not really its own. Gone.
    assert!(check::problems(&m).is_empty(), "{:?}", check::problems(&m));
    assert!(
        prism_ops::health::check(&m).reversed.is_empty(),
        "no face should be turned the wrong way either"
    );
}

/// A new loop (Alt) pushed into a solid keeps its outside and leaves a new
/// face inside where it stopped (owner's corner test, 2026-11-27: the
/// walls faced into the solid and took the faces they lay on with them).
#[test]
fn a_new_loop_pushed_in_leaves_a_face_inside() {
    let mut m = cube();
    let top = prism_ops::face_at(&m, v(2.0, 2.0, 4.0)).expect("the top");
    prism_ops::push_pull(&mut m, top, -1.5, true);
    assert_eq!(check::problems(&m), Vec::<String>::new());
    let area = |m: &Model, n: DVec3| -> f64 {
        m.faces()
            .filter(|(_, f)| f.plane().is_some_and(|p| p.normal.dot(n) > 0.999))
            .map(|(id, _)| m.face_area(id))
            .sum()
    };
    // The sides keep all their area (now in two pieces each), the top is
    // still there, and a face 4 by 4 lies inside at z = 2.5.
    for n in [
        v(1.0, 0.0, 0.0),
        v(-1.0, 0.0, 0.0),
        v(0.0, 1.0, 0.0),
        v(0.0, -1.0, 0.0),
    ] {
        assert!((area(&m, n) - 16.0).abs() < 1e-9, "{n:?}: {}", area(&m, n));
    }
    assert!(
        prism_ops::face_at(&m, v(2.0, 2.0, 4.0)).is_some(),
        "the top"
    );
    let inner = prism_ops::face_at(&m, v(2.0, 2.0, 2.5)).expect("a face inside");
    assert!((m.face_area(inner) - 16.0).abs() < 1e-9);
    let h = prism_ops::health::check(&m);
    assert_eq!((h.watertight, h.leaky), (1, 0), "{h:?}");
}

/// Owner's session 11 (2026-12-03): a post with an arm on top, the arm
/// pulled up from the post's top with Ctrl so the face between them stayed.
/// Pulling the arm's end out took away the post's front and side, which it
/// only touches along an edge.
#[test]
fn pulling_a_stacked_blocks_side_leaves_the_block_below_whole() {
    let mut m = cube();
    let top = prism_ops::face_at(&m, v(2.0, 2.0, 4.0)).expect("top");
    prism_ops::push_pull(&mut m, top, 1.5, true);
    let side = prism_ops::face_at(&m, v(4.0, 2.0, 4.75)).expect("upper side");
    prism_ops::push_pull(&mut m, side, 2.0, false);
    // Every wall of the box below is still there.
    for p in [
        v(2.0, 0.0, 2.0),
        v(4.0, 2.0, 2.0),
        v(2.0, 4.0, 2.0),
        v(0.0, 2.0, 2.0),
        v(2.0, 2.0, 0.0),
    ] {
        assert!(prism_ops::face_at(&m, p).is_some(), "a wall at {p:?}");
    }
    // The arm reaches out to x = 6, with a face under the part that hangs
    // over, and no edge left with one face.
    assert!(prism_ops::face_at(&m, v(6.0, 2.0, 4.75)).is_some());
    assert!(prism_ops::face_at(&m, v(5.0, 2.0, 4.0)).is_some());
    let ef = m.edge_faces();
    for (id, e) in m.edges() {
        let n = ef.get(&id).map_or(0, |f| f.len());
        assert!(
            n >= 2,
            "edge {:?}-{:?} has {n} face",
            m.vertex(e.a),
            m.vertex(e.b)
        );
    }
    assert_eq!(check::problems(&m), Vec::<String>::new());
}
