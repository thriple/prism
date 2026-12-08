//! The Soften Edges window (Drawing & Edit Polish part 3).

use prism_math::DVec3;
use prism_tools::session::SoftenOp;
use prism_tools::{Event, Input, Session};
use prism_topo::Model;

fn act(s: &mut Session, id: &str) {
    s.handle(&Event {
        t: 0.0,
        input: Input::Action { id: id.into() },
    });
}

/// A 12-sided prism (its sides meet at 30°, its ends at 90°) and, beside
/// it, a flat square cut in two by a line (two faces in one plane).
fn session() -> Session {
    let mut m = Model::new();
    let pts: Vec<DVec3> = (0..12)
        .map(|k| {
            let a = f64::from(k) * std::f64::consts::TAU / 12.0;
            DVec3::new(a.cos(), a.sin(), 0.0)
        })
        .collect();
    prism_ops::add_polygon(&mut m, &pts);
    let f = prism_ops::face_at(&m, DVec3::ZERO).expect("the 12-gon");
    let up = m.face(f).unwrap().plane().unwrap().normal.z > 0.0;
    prism_ops::push_pull(&mut m, f, if up { 1.0 } else { -1.0 }, false);
    prism_ops::add_rect(&mut m, 3.0, 0.0, 5.0, 1.0, 0.0);
    prism_ops::add_segment(&mut m, DVec3::new(4.0, 0.0, 0.0), DVec3::new(4.0, 1.0, 0.0));
    let mut d = prism_doc::Document::new();
    d.run(prism_doc::Command::Import { model: m });
    let mut s = Session::new(prism_doc::Document::new());
    s.open_document(d, None);
    act(&mut s, "edit.selall");
    s
}

fn soft(s: &Session) -> usize {
    s.model().edges().filter(|(_, e)| e.soft).count()
}

#[test]
fn the_slider_softens_edges_whose_faces_meet_below_its_angle() {
    let mut s = session();
    let p = s.soften_panel();
    assert_eq!((p.angle, p.coplanar, p.soft), (20.0, true, 0));
    // At 20°: only the line between the square's two halves (0°).
    s.soften_input(SoftenOp::Angle(20.0));
    assert_eq!(soft(&s), 1);
    // A drag past 30°: the prism's 12 sides too, one undo step in all.
    s.soften_input(SoftenOp::Angle(35.0));
    s.soften_input(SoftenOp::Angle(45.0));
    assert_eq!(soft(&s), 13);
    // Coplanar off: the square's line goes plain again.
    s.soften_input(SoftenOp::Coplanar(false));
    assert_eq!(soft(&s), 12);
    // Past 90°: the ends too.
    s.soften_input(SoftenOp::Angle(95.0));
    assert_eq!(soft(&s), 36);
    assert_eq!(s.soften_panel().soft, 36);
    act(&mut s, "edit.undo");
    assert_eq!(soft(&s), 0, "the window's changes are one undo step");
    // Soften all, Unsoften all.
    s.soften_input(SoftenOp::All(true));
    assert!(soft(&s) > 36, "the square's outline too");
    s.soften_input(SoftenOp::All(false));
    assert_eq!(soft(&s), 0);
}
