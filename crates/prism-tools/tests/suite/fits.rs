//! The Tolerance window (Fit & Mechanisms part 4): a modifier on the
//! selected parts, its profile's values typed, and View > Show
//! Compensated drawing the parts as they will be exported.

use std::collections::BTreeSet;

use prism_doc::{Command, Document, FitKind};
use prism_math::DVec3;
use prism_ops::Selection;
use prism_tools::session::{FitOp, ProfileField};
use prism_tools::{Event, Input, Session};

/// A 10 mm cube made into a group, in a session with it selected.
fn peg() -> Session {
    let mut d = Document::new();
    d.run(Command::Rect {
        x0: 0.0,
        y0: 0.0,
        x1: 0.010,
        y1: 0.010,
        z: 0.0,
    });
    let f = prism_ops::face_at(d.model(), DVec3::new(0.005, 0.005, 0.0)).expect("base");
    let up = d.model().face(f).unwrap().plane().unwrap().normal.z > 0.0;
    d.run(Command::PushPull {
        face: f,
        distance: if up { 0.010 } else { -0.010 },
        new_loop: false,
    });
    let m = d.model();
    let sel = Selection {
        edges: m.edges().map(|(id, _)| id).collect(),
        faces: m.faces().map(|(id, _)| id).collect(),
        ..Default::default()
    };
    d.run(Command::MakeGroup {
        selection: sel,
        instances: BTreeSet::new(),
    });
    let mut s = Session::new(Document::new());
    s.open_document(d, None);
    act(&mut s, "edit.selall");
    assert_eq!(s.selected_groups().len(), 1);
    s
}

fn act(s: &mut Session, id: &str) {
    s.handle(&Event {
        t: 0.0,
        input: Input::Action { id: id.into() },
    });
}

fn width(s: &Session) -> f64 {
    let (lo, hi) = s.scene().bounds.expect("drawn");
    hi.x - lo.x
}

#[test]
fn a_clearance_fit_from_the_window_shows_compensated_and_undoes() {
    let mut s = peg();
    s.fit_input(FitOp::Profile(2)); // FDM print, 0.2 mm
    s.fit_input(FitOp::Kind(Some(FitKind::Clearance)));
    let p = s.fit_panel();
    assert_eq!(p.kind, Some(FitKind::Clearance));
    assert_eq!(p.profile, 2);
    assert!(p.effect.contains("smaller"), "{}", p.effect);
    assert!((width(&s) - 0.010).abs() < 1e-9, "drawn as it is");
    act(&mut s, "view.compensated");
    assert!((width(&s) - 0.0098).abs() < 1e-9, "{}", width(&s));
    // A typed clearance changes the profile, and the shown part with it.
    s.fit_text(ProfileField::Clearance, "0.4mm");
    assert!((width(&s) - 0.0096).abs() < 1e-9, "{}", width(&s));
    act(&mut s, "edit.undo");
    assert!((width(&s) - 0.0098).abs() < 1e-9);
    act(&mut s, "edit.undo");
    assert_eq!(s.fit_panel().kind, None);
    assert!((width(&s) - 0.010).abs() < 1e-9);
}

#[test]
fn nothing_selected_is_refused_plainly() {
    let mut s = peg();
    act(&mut s, "edit.desel");
    s.fit_input(FitOp::Kind(Some(FitKind::Press)));
    assert_eq!(s.hint(), prism_tools::session::FIT_PICK);
}

#[test]
fn faces_take_a_clearance_but_not_a_shrink() {
    let mut s = peg();
    act(&mut s, "view.compensated");
    // Into the group, and every face of it selected.
    let i = *s.selected_groups().iter().next().unwrap();
    let def = s.document().assembly().find_instance(i).unwrap().1.def;
    s.open_group(i);
    act(&mut s, "edit.selall");
    let p = s.fit_panel();
    assert!(p.faces && p.selected == 6, "{p:?}");
    assert_eq!(p.kinds, FitKind::FACE.to_vec());
    s.fit_input(FitOp::Kind(Some(FitKind::Shrink)));
    assert_eq!(s.hint(), prism_tools::session::FIT_FACE);
    s.fit_input(FitOp::Profile(2));
    s.fit_input(FitOp::Kind(Some(FitKind::Clearance)));
    let fits = &s.document().assembly().face_fits()[&def];
    assert_eq!(fits.len(), 6);
    assert!(
        s.fit_panel().effect.contains("moved in"),
        "{}",
        s.fit_panel().effect
    );
    // Drawn as it is while the group is open; closed, every face moved
    // in by 0.1 mm: 9.8 mm across.
    assert!((width(&s) - 0.010).abs() < 1e-9, "{}", width(&s));
    s.handle(&Event {
        t: 0.0,
        input: Input::Key {
            key: prism_tools::Key::Escape,
        },
    });
    s.handle(&Event {
        t: 0.0,
        input: Input::Key {
            key: prism_tools::Key::Escape,
        },
    });
    assert!((width(&s) - 0.0098).abs() < 1e-9, "{}", width(&s));
}

#[test]
fn model_health_flags_a_part_thinner_than_its_bit() {
    let mut s = peg();
    // CNC: a 3.175 mm bit, but the peg is 10 mm: nothing thin.
    s.fit_input(FitOp::Profile(1));
    s.fit_input(FitOp::Kind(Some(FitKind::Clearance)));
    let row = |s: &Session| {
        s.health_rows()
            .into_iter()
            .find(|r| r.key == "minfeature")
            .unwrap()
    };
    assert_eq!(row(&s).count, 0);
    // A 20 mm minimum: the peg's 10 mm walls are too thin.
    s.fit_text(ProfileField::MinFeature, "20mm");
    let r = row(&s);
    assert_eq!(r.count, 1);
    assert!(r.detail.contains("wall"), "{}", r.detail);
    act(&mut s, "edit.desel");
    s.select_health("minfeature");
    assert_eq!(s.selected_groups().len(), 1);
}
