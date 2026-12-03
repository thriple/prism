//! The owner's session 11 (2026-12-03): a post with an arm on top (the
//! arm pulled up from the post's top with Ctrl, so the face between them
//! stayed). Pulling the arm's end out (event 4826) took away the post's
//! front, with its hole, and one side: faces the pull only touched along
//! an edge. `solid::keep_boundary` no longer tests faces that meet the
//! swept block only along a line or at a point.

use prism_math::DVec3;
use prism_tools::session::{Recording, Session};

fn replay_to(n: usize) -> Session {
    let mut r: Recording =
        serde_json::from_str(include_str!("../data/owner-session-11.json")).expect("recording");
    r.events.truncate(n);
    Session::replay(&r)
}

#[test]
fn pulling_the_arm_out_leaves_the_post_whole() {
    let s = replay_to(4827);
    assert_eq!(s.document().undo_name(), Some("Push/Pull"));
    let m = s.work_model();
    // The arm reaches out to x = 15.39.
    assert!(prism_ops::face_at(m, DVec3::new(15.39, 2.0, 4.85)).is_some());
    // The post's front (with the hole where the bar meets it) and its side
    // under the arm are still there.
    assert!(
        prism_ops::face_at(m, DVec3::new(12.0, 0.65, 3.0)).is_some(),
        "front"
    );
    assert!(
        prism_ops::face_at(m, DVec3::new(11.35, 2.0, 3.0)).is_some(),
        "side"
    );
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
    assert_eq!(prism_ops::check::problems(m), Vec::<String>::new());
}
