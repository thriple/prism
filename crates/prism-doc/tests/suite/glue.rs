//! Glue and Cut opening (brief 62 part A), at the document level.

use std::collections::BTreeSet;

use prism_doc::{Command, Document, Glue, GlueTo, InstanceId, ROOT};
use prism_math::{DAffine3, DMat3, DVec3};
use prism_ops::Selection;
use prism_topo::FaceId;

fn v(x: f64, y: f64, z: f64) -> DVec3 {
    DVec3::new(x, y, z)
}

/// A wall 4 long, 0.2 thick and 3 high; its front face is at y = 0.
fn wall(d: &mut Document) {
    d.run(Command::Rect {
        x0: 0.0,
        y0: 0.0,
        x1: 4.0,
        y1: 0.2,
        z: 0.0,
    });
    let f = prism_ops::face_at(d.model(), v(2.0, 0.1, 0.0)).expect("base");
    let up = d.model().face(f).unwrap().plane().unwrap().normal.z > 0.0;
    d.run(Command::PushPull {
        face: f,
        distance: if up { 3.0 } else { -3.0 },
        new_loop: false,
    });
}

fn front(d: &Document) -> FaceId {
    d.model()
        .faces()
        .find(|(_, f)| {
            f.plane()
                .is_some_and(|p| p.normal.y < -0.9 && p.origin.y.abs() < 1e-9)
        })
        .map(|(id, _)| id)
        .expect("the front")
}

fn holes(d: &Document) -> usize {
    d.model().face(front(d)).unwrap().holes.len()
}

/// A window: a flat 1 by 1.5 face lying in its own red-green plane, made
/// a component that glues to vertical faces and cuts an opening.
fn window(d: &mut Document) -> InstanceId {
    d.run(Command::Rect {
        x0: 10.0,
        y0: 10.0,
        x1: 11.0,
        y1: 11.5,
        z: 0.0,
    });
    let f = prism_ops::face_at(d.model(), v(10.5, 10.5, 0.0)).expect("pane");
    let id = d.assembly().next_instance();
    let mut selection = Selection::default();
    selection.faces.insert(f);
    selection
        .edges
        .extend(d.model().face(f).unwrap().edge_ids());
    assert!(d.run(Command::MakeComponent {
        selection,
        instances: BTreeSet::new(),
        name: "Window".into(),
    }));
    let def = d.assembly().context_def(&[id]).unwrap();
    assert!(d.run(Command::SetGlue {
        def,
        glue: Some(Glue {
            to: GlueTo::Vertical,
            cut: true,
        }),
    }));
    id
}

/// On the front face: its red along x, its green up, its blue out (-y).
fn on_front(x: f64, z: f64) -> DAffine3 {
    DAffine3::from_mat3_translation(
        DMat3::from_cols(DVec3::X, DVec3::Z, -DVec3::Y),
        v(x, 0.0, z),
    )
}

fn opening_x(d: &Document, w: InstanceId) -> f64 {
    let o = d.assembly().opening(w).expect("an opening");
    assert_eq!(o.def, ROOT);
    o.points.iter().map(|p| p.x).fold(f64::MAX, f64::min)
}

#[test]
fn a_glued_window_cuts_its_opening_and_takes_it_along() {
    let mut d = Document::new();
    wall(&mut d);
    let w = window(&mut d);
    assert_eq!(holes(&d), 0);
    assert!(d.run(Command::Glue {
        instance: w,
        face: Some(front(&d)),
        at: on_front(1.0, 1.0),
    }));
    assert_eq!(holes(&d), 1, "the opening is cut");
    assert_eq!(d.assembly().glued_to(w), Some(front(&d)));
    assert!((opening_x(&d, w) - 1.0).abs() < 1e-9);
    assert!(prism_ops::check::problems(d.model()).is_empty());

    // Sliding it moves the hole in the same step.
    assert!(d.run(Command::Glue {
        instance: w,
        face: Some(front(&d)),
        at: on_front(2.5, 1.0),
    }));
    assert_eq!(holes(&d), 1);
    assert!((opening_x(&d, w) - 2.5).abs() < 1e-9);
    let edges = d.model().edges().count();
    assert_eq!(edges, 12 + 4, "the old hole's edges went");

    // Undo and redo are exact.
    let after = d.assembly().clone();
    assert!(d.undo());
    assert!((opening_x(&d, w) - 1.0).abs() < 1e-9);
    assert!(d.redo());
    assert_eq!(d.assembly(), &after);

    // Erase closes the hole; undo brings it back.
    assert!(d.run(Command::EraseInstances {
        instances: [w].into(),
    }));
    assert_eq!(holes(&d), 0);
    assert_eq!(d.model().edges().count(), 12, "no stray edges");
    assert!(d.assembly().opening(w).is_none());
    assert!(d.undo());
    assert_eq!(holes(&d), 1);

    // Explode keeps it.
    assert!(d.run(Command::Explode { instance: w }));
    assert_eq!(holes(&d), 1, "the hole stays after Explode");
    assert!(d.assembly().opening(w).is_none());
}

#[test]
fn pulling_the_wall_carries_what_is_glued_to_it() {
    let mut d = Document::new();
    wall(&mut d);
    let w = window(&mut d);
    let f = front(&d);
    assert!(d.run(Command::Glue {
        instance: w,
        face: Some(f),
        at: on_front(1.0, 1.0),
    }));
    let f = front(&d);
    assert!(d.run(Command::PushPull {
        face: f,
        distance: 0.5,
        new_loop: false,
    }));
    let (_, inst) = d.assembly().find_instance(w).unwrap();
    assert!(
        (inst.transform.translation - v(1.0, -0.5, 1.0)).length() < 1e-9,
        "went with the face: {:?}",
        inst.transform.translation
    );
    let o = d.assembly().opening(w).expect("still cut");
    assert!(o.points.iter().all(|p| (p.y + 0.5).abs() < 1e-9));
    assert!(d.assembly().glued_to(w).is_some());
}

#[test]
fn unglue_and_turning_cut_off_close_the_hole() {
    let mut d = Document::new();
    wall(&mut d);
    let w = window(&mut d);
    assert!(d.run(Command::Glue {
        instance: w,
        face: Some(front(&d)),
        at: on_front(1.0, 1.0),
    }));
    let def = d.assembly().context_def(&[w]).unwrap();
    assert!(d.run(Command::SetGlue {
        def,
        glue: Some(Glue {
            to: GlueTo::Vertical,
            cut: false,
        }),
    }));
    assert_eq!(holes(&d), 0, "no cut, no hole");
    assert!(d.assembly().glued_to(w).is_some(), "still glued");
    assert!(d.undo());
    assert_eq!(holes(&d), 1);
    assert!(d.run(Command::Glue {
        instance: w,
        face: None,
        at: on_front(1.0, 1.0) * DAffine3::from_translation(v(0.0, 0.0, 1.0)),
    }));
    assert_eq!(holes(&d), 0);
    assert!(d.assembly().glued_to(w).is_none());
}

#[test]
fn glue_kinds_take_their_faces() {
    let tol = prism_math::Tol::default();
    let up = DVec3::Z;
    let side = -DVec3::Y;
    let slope = v(0.0, -1.0, 1.0).normalize();
    assert!(GlueTo::Horizontal.accepts(up, &tol) && GlueTo::Horizontal.accepts(-up, &tol));
    assert!(!GlueTo::Horizontal.accepts(side, &tol));
    assert!(GlueTo::Vertical.accepts(side, &tol) && !GlueTo::Vertical.accepts(slope, &tol));
    assert!(GlueTo::Sloped.accepts(slope, &tol) && !GlueTo::Sloped.accepts(side, &tol));
    assert!(
        GlueTo::ALL
            .iter()
            .all(|g| GlueTo::Any.accepts(g_n(*g), &tol))
    );
}

fn g_n(g: GlueTo) -> DVec3 {
    match g {
        GlueTo::Horizontal | GlueTo::Any => DVec3::Z,
        GlueTo::Vertical => DVec3::X,
        GlueTo::Sloped => v(1.0, 0.0, 1.0).normalize(),
    }
}

/// Copies of a glued window glue too while they stay in the wall's plane
/// and their openings fit; one moved off the wall or off its end does not
/// (Groups & Components 2, leftovers).
#[test]
fn copies_of_a_glued_window_glue_and_cut_their_openings() {
    let mut d = Document::new();
    wall(&mut d);
    let w = window(&mut d);
    assert!(d.run(Command::Glue {
        instance: w,
        face: Some(front(&d)),
        at: on_front(0.2, 1.0),
    }));
    let copies = |d: &Document| -> Vec<InstanceId> {
        d.assembly()
            .root()
            .instances
            .keys()
            .copied()
            .filter(|i| *i != w)
            .collect()
    };
    // Two copies along the wall, 1.3 apart: both glued, three holes.
    assert!(d.run(Command::CopyInstances {
        instances: [w].into(),
        step: prism_doc::Change::Translate {
            by: v(1.3, 0.0, 0.0)
        },
        count: 2,
    }));
    let c = copies(&d);
    assert_eq!(c.len(), 2);
    assert!(c.iter().all(|i| d.assembly().glued_to(*i).is_some()));
    assert_eq!(holes(&d), 3, "each copy cut its opening");
    assert!(prism_ops::check::problems(d.model()).is_empty());
    // One undo takes both copies and their holes.
    assert!(d.undo());
    assert_eq!(holes(&d), 1);

    // A copy off the wall's plane is not glued.
    assert!(d.run(Command::CopyInstances {
        instances: [w].into(),
        step: prism_doc::Change::Translate {
            by: v(0.0, -1.0, 0.0)
        },
        count: 1,
    }));
    let c = copies(&d);
    assert!(d.assembly().glued_to(c[0]).is_none(), "off the plane");
    assert_eq!(holes(&d), 1);
    assert!(d.undo());

    // A copy whose opening would run off the end of the wall is not.
    assert!(d.run(Command::CopyInstances {
        instances: [w].into(),
        step: prism_doc::Change::Translate {
            by: v(3.3, 0.0, 0.0)
        },
        count: 1,
    }));
    let c = copies(&d);
    assert!(d.assembly().glued_to(c[0]).is_none(), "runs off the end");
    assert_eq!(holes(&d), 1);
}

/// A window glued to a wall inside a group stays glued, hole and all,
/// when the group is exploded (Groups & Components 2, leftovers).
#[test]
fn exploding_a_group_keeps_what_is_glued_inside_it() {
    let mut d = Document::new();
    let w0 = window(&mut d);
    let def = d.assembly().find_instance(w0).unwrap().1.def;
    let mut m = Document::new();
    wall(&mut m);
    let g = d.assembly().next_instance();
    assert!(d.run(Command::AddGroup {
        model: m.model().clone(),
        name: "Wall".into(),
        at: DAffine3::from_translation(v(0.0, 5.0, 0.0)),
    }));
    let gdef = d.assembly().context_def(&[g]).unwrap();
    let w = d.assembly().next_instance();
    let inside = |c: Command| Command::In {
        context: vec![g],
        command: Box::new(c),
    };
    assert!(d.run(inside(Command::AddInstance {
        def,
        at: on_front(1.0, 1.0),
    })));
    let front_in = |d: &Document| {
        d.assembly()
            .def(gdef)
            .unwrap()
            .model
            .faces()
            .find(|(_, f)| {
                f.plane()
                    .is_some_and(|p| p.normal.y < -0.9 && p.origin.y.abs() < 1e-9)
            })
            .map(|(id, _)| id)
            .unwrap()
    };
    let f = front_in(&d);
    assert!(d.run(inside(Command::Glue {
        instance: w,
        face: Some(f),
        at: on_front(1.0, 1.0),
    })));
    assert!(d.assembly().opening(w).is_some(), "cut inside the group");
    assert!(d.run(Command::Explode { instance: g }));
    let asm = d.assembly();
    assert_eq!(asm.parent_of(w), Some(ROOT));
    let host = asm.glued_to(w).expect("still glued");
    let o = asm.opening(w).expect("its opening came along");
    assert_eq!(o.def, ROOT);
    assert!(
        o.points.iter().all(|p| (p.y - 5.0).abs() < 1e-9),
        "moved with it"
    );
    let face = d.model().face(host).unwrap();
    assert_eq!(face.holes.len(), 1);
    // And it still slides along the wall, its hole with it.
    let at = DAffine3::from_translation(v(0.0, 5.0, 0.0)) * on_front(2.0, 1.0);
    assert!(d.run(Command::Glue {
        instance: w,
        face: Some(host),
        at,
    }));
    let o = d.assembly().opening(w).expect("an opening");
    assert!((o.points.iter().map(|p| p.x).fold(f64::MAX, f64::min) - 2.0).abs() < 1e-9);
    assert!(prism_ops::check::problems(d.model()).is_empty());
}

/// A glued window turned in its wall's plane stays glued and its hole
/// turns with it; turned off the plane it is unglued and its hole closes
/// (Groups & Components 2, leftovers).
#[test]
fn turning_a_glued_window_off_its_wall_unglues_it() {
    let mut d = Document::new();
    wall(&mut d);
    let w = window(&mut d);
    assert!(d.run(Command::Glue {
        instance: w,
        face: Some(front(&d)),
        at: on_front(1.0, 1.0),
    }));
    let centre = v(1.5, 0.0, 1.75);
    // In the plane: about the wall's normal.
    assert!(d.run(Command::Place {
        instances: [w].into(),
        change: prism_doc::Change::Rotate {
            centre,
            axis: DVec3::Y,
            angle: 0.3,
        },
    }));
    assert!(d.assembly().glued_to(w).is_some(), "turned in the plane");
    assert_eq!(holes(&d), 1);
    assert!(prism_ops::check::problems(d.model()).is_empty());
    // Off the plane: about the upright.
    assert!(d.run(Command::Place {
        instances: [w].into(),
        change: prism_doc::Change::Rotate {
            centre,
            axis: DVec3::Z,
            angle: 0.5,
        },
    }));
    assert!(d.assembly().glued_to(w).is_none(), "off the wall: unglued");
    assert_eq!(holes(&d), 0, "its hole closed");
    assert!(d.assembly().opening(w).is_none());
    assert!(d.undo());
    assert!(d.assembly().glued_to(w).is_some());
    assert_eq!(holes(&d), 1);
}

/// Grouping a wall with its glued window keeps the window glued inside
/// the group; grouping the window alone ungues it and closes its hole
/// (Groups & Components 2, leftovers).
#[test]
fn grouping_a_wall_with_its_window_keeps_the_glue() {
    let mut d = Document::new();
    wall(&mut d);
    let w = window(&mut d);
    assert!(d.run(Command::Glue {
        instance: w,
        face: Some(front(&d)),
        at: on_front(1.0, 1.0),
    }));
    let all = || {
        let mut s = Selection::default();
        s.faces.extend(d.model().faces().map(|(id, _)| id));
        s.edges.extend(d.model().edges().map(|(id, _)| id));
        s
    };
    let selection = all();
    let g = d.assembly().next_instance();
    assert!(d.run(Command::MakeGroup {
        selection,
        instances: [w].into(),
    }));
    let asm = d.assembly();
    let gdef = asm.context_def(&[g]).unwrap();
    assert_eq!(asm.parent_of(w), Some(gdef));
    let host = asm.glued_to(w).expect("still glued, inside the group");
    assert_eq!(
        asm.def(gdef).unwrap().model.face(host).unwrap().holes.len(),
        1
    );
    assert_eq!(asm.opening(w).unwrap().def, gdef);
    assert!(d.undo());

    // The window alone into a group: unglued, the wall's hole closed.
    assert!(d.run(Command::MakeGroup {
        selection: Selection::default(),
        instances: [w].into(),
    }));
    assert!(d.assembly().glued_to(w).is_none());
    assert_eq!(holes(&d), 0, "the hole left behind is closed");
    assert!(prism_ops::check::problems(d.model()).is_empty());
}
