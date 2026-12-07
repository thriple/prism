//! Hinge and Slide joints (Fit & Mechanisms part 1): plain document
//! objects between two instances. They change no geometry, undo and
//! redo exactly, and are dropped when either part they name is gone.

#![cfg(not(target_arch = "wasm32"))]

use std::collections::BTreeSet;

use prism_doc::{Command, Document, InstanceId, JointKind};
use prism_math::DVec3;
use prism_ops::Selection;

fn v(x: f64, y: f64, z: f64) -> DVec3 {
    DVec3::new(x, y, z)
}

fn everything(m: &prism_topo::Model) -> Selection {
    Selection {
        edges: m.edges().map(|(id, _)| id).collect(),
        faces: m.faces().map(|(id, _)| id).collect(),
        ..Default::default()
    }
}

/// A box at `at`, 1x1x1, made into its own group at the root. Returns its
/// instance id.
fn boxed_group(d: &mut Document, at: DVec3) -> InstanceId {
    d.run(Command::Rect {
        x0: at.x,
        y0: at.y,
        x1: at.x + 1.0,
        y1: at.y + 1.0,
        z: at.z,
    });
    let f = prism_ops::face_at(d.model(), at + v(0.5, 0.5, 0.0)).expect("base");
    let up = d.model().face(f).expect("face").plane().unwrap().normal.z > 0.0;
    d.run(Command::PushPull {
        face: f,
        distance: if up { 1.0 } else { -1.0 },
        new_loop: false,
    });
    let id = d.assembly().next_instance();
    assert!(d.run(Command::MakeGroup {
        selection: everything(d.model()),
        instances: BTreeSet::new(),
    }));
    id
}

#[test]
fn adding_a_hinge_or_a_slide_and_undo_removes_it() {
    let mut d = Document::new();
    let a = boxed_group(&mut d, v(0.0, 0.0, 0.0));
    let b = boxed_group(&mut d, v(2.0, 0.0, 0.0));
    assert!(d.run(Command::AddJoint {
        kind: JointKind::Hinge,
        a,
        b,
        origin: v(1.0, 0.0, 0.0),
        dir: v(0.0, 1.0, 0.0),
    }));
    let (joints, _) = d.assembly().joints();
    assert_eq!(joints.len(), 1);
    let (id, j) = joints.iter().next().expect("one");
    assert_eq!(j.kind, JointKind::Hinge);
    assert_eq!((j.a, j.b), (a, b));
    assert_eq!(j.axis_origin, v(1.0, 0.0, 0.0));
    assert_eq!(j.axis_dir, v(0.0, 1.0, 0.0));
    assert!(j.min.is_none() && j.max.is_none() && !j.stopped);
    let id = *id;

    assert!(d.undo());
    assert!(d.assembly().joints().0.is_empty());
    assert!(d.redo());
    assert_eq!(d.assembly().joint(id).expect("back").a, a);

    // A Slide the same way.
    assert!(d.run(Command::AddJoint {
        kind: JointKind::Slide,
        a,
        b,
        origin: v(1.0, 0.0, 0.0),
        dir: v(1.0, 0.0, 0.0),
    }));
    assert_eq!(d.assembly().joints().0.len(), 2);
}

#[test]
fn a_joint_is_refused_for_the_same_instance_or_an_unusable_axis() {
    let mut d = Document::new();
    let a = boxed_group(&mut d, v(0.0, 0.0, 0.0));
    assert!(!d.run(Command::AddJoint {
        kind: JointKind::Hinge,
        a,
        b: a,
        origin: v(0.0, 0.0, 0.0),
        dir: v(1.0, 0.0, 0.0),
    }));
    let b = boxed_group(&mut d, v(2.0, 0.0, 0.0));
    assert!(!d.run(Command::AddJoint {
        kind: JointKind::Hinge,
        a,
        b,
        origin: v(0.0, 0.0, 0.0),
        dir: v(0.0, 0.0, 0.0),
    }));
    // An instance not in the root context (made up) is refused too.
    assert!(!d.run(Command::AddJoint {
        kind: JointKind::Hinge,
        a,
        b: InstanceId(9999),
        origin: v(0.0, 0.0, 0.0),
        dir: v(1.0, 0.0, 0.0),
    }));
    assert!(d.assembly().joints().0.is_empty());
}

#[test]
fn each_bound_is_set_and_cleared_on_its_own() {
    let mut d = Document::new();
    let a = boxed_group(&mut d, v(0.0, 0.0, 0.0));
    let b = boxed_group(&mut d, v(2.0, 0.0, 0.0));
    d.run(Command::AddJoint {
        kind: JointKind::Hinge,
        a,
        b,
        origin: v(1.0, 0.0, 0.0),
        dir: v(0.0, 1.0, 0.0),
    });
    let id = *d.assembly().joints().0.keys().next().expect("one");

    assert!(d.run(Command::SetJointBound {
        id,
        max: true,
        value: Some(90.0),
    }));
    assert_eq!(d.assembly().joint(id).unwrap().max, Some(90.0));
    assert_eq!(d.assembly().joint(id).unwrap().min, None);

    assert!(d.run(Command::SetJointBound {
        id,
        max: false,
        value: Some(-30.0),
    }));
    assert_eq!(d.assembly().joint(id).unwrap().min, Some(-30.0));
    assert_eq!(d.assembly().joint(id).unwrap().max, Some(90.0));

    // Clearing one bound leaves the other.
    assert!(d.run(Command::SetJointBound {
        id,
        max: true,
        value: None,
    }));
    assert_eq!(d.assembly().joint(id).unwrap().max, None);
    assert_eq!(d.assembly().joint(id).unwrap().min, Some(-30.0));
}

#[test]
fn a_bound_dragged_past_the_other_is_refused_and_the_other_stays() {
    let mut d = Document::new();
    let a = boxed_group(&mut d, v(0.0, 0.0, 0.0));
    let b = boxed_group(&mut d, v(2.0, 0.0, 0.0));
    d.run(Command::AddJoint {
        kind: JointKind::Slide,
        a,
        b,
        origin: v(1.0, 0.0, 0.0),
        dir: v(1.0, 0.0, 0.0),
    });
    let id = *d.assembly().joints().0.keys().next().expect("one");
    d.run(Command::SetJointBound {
        id,
        max: true,
        value: Some(5.0),
    });
    // Trying to push min past the existing max leaves min unset, and max
    // as it was.
    d.run(Command::SetJointBound {
        id,
        max: false,
        value: Some(10.0),
    });
    let j = d.assembly().joint(id).unwrap();
    assert_eq!(j.max, Some(5.0));
    assert_eq!(j.min, None);
}

#[test]
fn stopped_toggles_and_the_joint_can_be_removed() {
    let mut d = Document::new();
    let a = boxed_group(&mut d, v(0.0, 0.0, 0.0));
    let b = boxed_group(&mut d, v(2.0, 0.0, 0.0));
    d.run(Command::AddJoint {
        kind: JointKind::Hinge,
        a,
        b,
        origin: v(1.0, 0.0, 0.0),
        dir: v(0.0, 1.0, 0.0),
    });
    let id = *d.assembly().joints().0.keys().next().expect("one");
    assert!(d.run(Command::SetJointStopped { id, stopped: true }));
    assert!(d.assembly().joint(id).unwrap().stopped);
    assert!(d.run(Command::SetJointStopped { id, stopped: false }));
    assert!(!d.assembly().joint(id).unwrap().stopped);

    assert!(d.run(Command::DeleteJoint { id }));
    assert!(d.assembly().joint(id).is_none());
}

#[test]
fn joint_of_finds_it_from_either_part_and_erasing_one_drops_it() {
    let mut d = Document::new();
    let a = boxed_group(&mut d, v(0.0, 0.0, 0.0));
    let b = boxed_group(&mut d, v(2.0, 0.0, 0.0));
    d.run(Command::AddJoint {
        kind: JointKind::Hinge,
        a,
        b,
        origin: v(1.0, 0.0, 0.0),
        dir: v(0.0, 1.0, 0.0),
    });
    assert_eq!(d.assembly().joint_of(a).expect("found via a").1.b, b);
    assert_eq!(d.assembly().joint_of(b).expect("found via b").1.a, a);

    d.run(Command::EraseInstances {
        instances: [a].into(),
    });
    assert!(d.assembly().joints().0.is_empty());
}

#[test]
fn changing_the_models_axes_moves_a_joints_axis_too() {
    let mut d = Document::new();
    let a = boxed_group(&mut d, v(0.0, 0.0, 0.0));
    let b = boxed_group(&mut d, v(2.0, 0.0, 0.0));
    d.run(Command::AddJoint {
        kind: JointKind::Hinge,
        a,
        b,
        origin: v(1.0, 0.0, 0.0),
        dir: v(0.0, 1.0, 0.0),
    });
    let id = *d.assembly().joints().0.keys().next().expect("one");
    assert!(d.run(Command::ChangeModelAxes {
        axes: prism_math::DAffine3::from_translation(v(1.0, 0.0, 0.0)),
    }));
    let j = d.assembly().joint(id).unwrap();
    assert!((j.axis_origin - v(0.0, 0.0, 0.0)).length() < 1e-9);
    assert!((j.axis_dir - v(0.0, 1.0, 0.0)).length() < 1e-9);
}

// ---------- Ball and Fixed joints (Fit & Mechanisms part 2) ----------

fn joint_doc(kind: JointKind) -> (Document, InstanceId, InstanceId, prism_doc::JointId) {
    let mut d = Document::new();
    let a = boxed_group(&mut d, v(0.0, 0.0, 0.0));
    let b = boxed_group(&mut d, v(2.0, 0.0, 0.0));
    assert!(d.run(Command::AddJoint {
        kind,
        a,
        b,
        origin: v(1.5, 0.5, 0.5),
        dir: v(1.0, 0.0, 0.0),
    }));
    let id = *d.assembly().joints().0.keys().next().expect("one");
    (d, a, b, id)
}

#[test]
fn a_ball_or_fixed_joint_undoes_and_redoes_exactly() {
    for kind in [JointKind::Ball, JointKind::Fixed] {
        let (mut d, a, b, id) = joint_doc(kind);
        let j = *d.assembly().joint(id).unwrap();
        assert_eq!((j.kind, j.a, j.b), (kind, a, b));
        assert!(d.undo());
        assert!(d.assembly().joints().0.is_empty());
        assert!(d.redo());
        assert_eq!(*d.assembly().joint(id).unwrap(), j);
    }
}

#[test]
fn a_balls_one_limit_is_its_cone_and_a_fixed_joint_has_none() {
    let (mut d, _, _, id) = joint_doc(JointKind::Ball);
    d.run(Command::SetJointBound {
        id,
        max: false,
        value: Some(0.3),
    });
    assert_eq!(d.assembly().joint(id).unwrap().min, None, "no min");
    d.run(Command::SetJointBound {
        id,
        max: true,
        value: Some(-0.5),
    });
    assert_eq!(
        d.assembly().joint(id).unwrap().max,
        Some(0.5),
        "a cone has no side"
    );

    let (mut d, _, _, id) = joint_doc(JointKind::Fixed);
    d.run(Command::SetJointBound {
        id,
        max: true,
        value: Some(0.5),
    });
    assert_eq!(d.assembly().joint(id).unwrap().max, None);
}

#[test]
fn a_balls_turn_stops_at_its_cone() {
    let (mut d, _, _, id) = joint_doc(JointKind::Ball);
    d.run(Command::SetJointBound {
        id,
        max: true,
        value: Some(30f64.to_radians()),
    });
    let j = *d.assembly().joint(id).unwrap();
    let stem = d.assembly().joint_stem(id).unwrap();
    assert!((stem - j.axis_dir).length() < 1e-12, "at its zero");
    // Square to the stem: the turn is the tilt.
    let a = j.clamp_turn(stem, v(0.0, 0.0, 1.0), 80f64.to_radians(), 1.0);
    assert!((a - 30f64.to_radians()).abs() < 1e-9, "{}", a.to_degrees());
    let a = j.clamp_turn(stem, v(0.0, 0.0, 1.0), -0.2, 1.0);
    assert!((a + 0.2).abs() < 1e-12);
    // About the stem itself: only a twist, never limited.
    assert_eq!(j.clamp_turn(stem, v(1.0, 0.0, 0.0), 3.0, 1.0), 3.0);
    // At 45 degrees to the stem: a bigger turn gives the same tilt.
    let axis = v(1.0, 0.0, 1.0).normalize();
    let a = j.clamp_turn(stem, axis, 170f64.to_radians(), 1.0);
    let turned = prism_math::DQuat::from_axis_angle(axis, a) * stem;
    assert!((turned.angle_between(j.axis_dir) - 30f64.to_radians()).abs() < 1e-9);
    assert!(a > 30f64.to_radians());
}

#[test]
fn a_joint_knows_where_it_is_from_its_zero() {
    let (mut d, a, b, id) = joint_doc(JointKind::Hinge);
    // The hinge is along x through (1.5, 0.5, 0.5): turn b about it.
    let turn = |d: &mut Document, i: InstanceId, angle: f64| {
        d.run(Command::Place {
            instances: [i].into(),
            change: prism_doc::Change::Rotate {
                centre: v(1.5, 0.5, 0.5),
                axis: v(1.0, 0.0, 0.0),
                angle,
            },
        });
    };
    assert_eq!(d.assembly().joint_value(id), Some(0.0));
    turn(&mut d, b, 0.5);
    turn(&mut d, b, 0.25);
    assert!((d.assembly().joint_value(id).unwrap() - 0.75).abs() < 1e-12);
    // The first part turned the same way: the joint turns back.
    turn(&mut d, a, 0.25);
    assert!((d.assembly().joint_value(id).unwrap() - 0.5).abs() < 1e-12);
    // Both moved together: unchanged.
    d.run(Command::Place {
        instances: [a, b].into(),
        change: prism_doc::Change::Rotate {
            centre: v(0.0, 0.0, 0.0),
            axis: v(0.0, 0.0, 1.0),
            angle: 1.0,
        },
    });
    assert!((d.assembly().joint_value(id).unwrap() - 0.5).abs() < 1e-12);

    let (mut d, _, b, id) = joint_doc(JointKind::Slide);
    d.run(Command::Place {
        instances: [b].into(),
        change: prism_doc::Change::Translate {
            by: v(0.3, 0.0, 0.0),
        },
    });
    assert!((d.assembly().joint_value(id).unwrap() - 0.3).abs() < 1e-12);
}

#[test]
fn moving_both_parts_moves_their_joint_and_one_part_leaves_it() {
    let (mut d, a, b, id) = joint_doc(JointKind::Ball);
    d.run(Command::Place {
        instances: [a, b].into(),
        change: prism_doc::Change::Translate {
            by: v(0.0, 3.0, 0.0),
        },
    });
    assert!((d.assembly().joint(id).unwrap().axis_origin - v(1.5, 3.5, 0.5)).length() < 1e-9);
    d.run(Command::Place {
        instances: [b].into(),
        change: prism_doc::Change::Rotate {
            centre: v(1.5, 3.5, 0.5),
            axis: v(0.0, 0.0, 1.0),
            angle: 0.5,
        },
    });
    let j = d.assembly().joint(id).unwrap();
    assert!((j.axis_origin - v(1.5, 3.5, 0.5)).length() < 1e-9);
    assert!(
        (j.axis_dir - v(1.0, 0.0, 0.0)).length() < 1e-9,
        "the stem stays"
    );
}

#[test]
fn a_chain_carries_its_branch_but_not_across_the_joint_moved_about() {
    let mut d = Document::new();
    let chassis = boxed_group(&mut d, v(0.0, 0.0, 0.0));
    let arm = boxed_group(&mut d, v(2.0, 0.0, 0.0));
    let wheel = boxed_group(&mut d, v(4.0, 0.0, 0.0));
    let other = boxed_group(&mut d, v(6.0, 0.0, 0.0));
    let add = |d: &mut Document, kind, a, b| {
        d.run(Command::AddJoint {
            kind,
            a,
            b,
            origin: v(0.0, 0.0, 0.0),
            dir: v(0.0, 0.0, 1.0),
        });
        *d.assembly().joints().0.keys().next_back().unwrap()
    };
    let hinge = add(&mut d, JointKind::Hinge, chassis, arm);
    add(&mut d, JointKind::Hinge, arm, wheel);
    let asm = d.assembly();
    // The arm turned on its hinge takes the wheel, not the chassis.
    assert_eq!(asm.carried(&[arm].into(), Some(hinge)), [arm, wheel].into());
    // Moved freely, the whole tree comes; a part joined to nothing stays.
    assert_eq!(
        asm.carried(&[wheel].into(), None),
        [chassis, arm, wheel].into()
    );
    assert!(!asm.carried(&[chassis].into(), None).contains(&other));
    // A closed loop has no free side: it all moves.
    add(&mut d, JointKind::Fixed, wheel, chassis);
    assert_eq!(
        d.assembly().carried(&[arm].into(), Some(hinge)),
        [chassis, arm, wheel].into()
    );
}
