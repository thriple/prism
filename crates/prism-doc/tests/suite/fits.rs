//! Tolerance modifiers (Fit & Mechanisms part 4): the drawn part never
//! changes; the copy made on export is grown or shrunk by the profile.

#![cfg(not(target_arch = "wasm32"))]

use std::collections::BTreeSet;

use prism_doc::{Command, Document, Fit, FitKind, InstanceId};
use prism_math::DVec3;
use prism_ops::Selection;

/// A 10 mm square peg, 20 mm tall, made into a group. Returns its instance.
fn peg(d: &mut Document) -> InstanceId {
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
        distance: if up { 0.020 } else { -0.020 },
        new_loop: false,
    });
    let m = d.model();
    let sel = Selection {
        edges: m.edges().map(|(id, _)| id).collect(),
        faces: m.faces().map(|(id, _)| id).collect(),
        ..Default::default()
    };
    let id = d.assembly().next_instance();
    assert!(d.run(Command::MakeGroup {
        selection: sel,
        instances: BTreeSet::new(),
    }));
    id
}

fn width(a: &prism_doc::Assembly, i: InstanceId) -> f64 {
    let (_, inst) = a.find_instance(i).expect("instance");
    let m = &a.def(inst.def).expect("def").model;
    let (lo, hi) = m
        .vertices()
        .map(|(_, p)| (p.x, p.x))
        .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
        .expect("points");
    hi - lo
}

#[test]
fn a_clearance_fit_exports_a_10mm_peg_at_9_8mm_and_leaves_it_drawn_at_10() {
    let mut d = Document::new();
    let p = peg(&mut d);
    let fdm = 2; // "FDM print": 0.2 mm clearance
    assert!(d.run(Command::SetFit {
        instances: [p].into(),
        fit: Some(Fit {
            kind: FitKind::Clearance,
            profile: fdm,
        }),
    }));
    assert!((width(d.assembly(), p) - 0.010).abs() < 1e-9);
    let (out, failed) = d.assembly().compensated();
    assert!(failed.is_empty());
    assert!((width(&out, p) - 0.0098).abs() < 1e-9, "{}", width(&out, p));
    // Undo takes the modifier off.
    d.undo();
    assert!(d.assembly().fit(p).is_none());
    assert!((width(&d.assembly().compensated().0, p) - 0.010).abs() < 1e-9);
}

#[test]
fn press_and_shrink_make_it_larger() {
    let mut d = Document::new();
    let p = peg(&mut d);
    d.run(Command::SetFit {
        instances: [p].into(),
        fit: Some(Fit {
            kind: FitKind::Press,
            profile: 2,
        }),
    });
    assert!((width(&d.assembly().compensated().0, p) - 0.0102).abs() < 1e-9);
    let mut fdm = d.assembly().profiles()[2].clone();
    fdm.shrink = 0.02;
    assert!(d.run(Command::SetProfile {
        index: 2,
        profile: fdm,
    }));
    d.run(Command::SetFit {
        instances: [p].into(),
        fit: Some(Fit {
            kind: FitKind::Shrink,
            profile: 2,
        }),
    });
    let w = width(&d.assembly().compensated().0, p);
    assert!((w * 0.98 - 0.010).abs() < 1e-9, "{w}");
}
