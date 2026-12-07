//! Fit Helper and Check Fit (Fit & Mechanisms part 5): mating parts are
//! found, and the fix goes on the hole or slot side.

use std::collections::BTreeSet;

use prism_doc::InstanceId;
use prism_math::{DAffine3, DVec3};
use prism_tools::fitting::{Band, Kind, Part, face_bands, find};
use prism_topo::Model;

fn v(x: f64, y: f64, z: f64) -> DVec3 {
    DVec3::new(x, y, z)
}

/// A box from `lo` to `hi`.
fn block(lo: DVec3, hi: DVec3) -> Model {
    let mut m = Model::new();
    prism_ops::add_rect(&mut m, lo.x, lo.y, hi.x, hi.y, lo.z);
    let f = prism_ops::face_at(&m, v((lo.x + hi.x) / 2.0, (lo.y + hi.y) / 2.0, lo.z)).unwrap();
    let up = m.face(f).unwrap().plane().unwrap().normal.z;
    prism_ops::push_pull(&mut m, f, (hi.z - lo.z) * up, false);
    m
}

/// A rod of radius `r` about (x, y), from z0 to z1.
fn rod(x: f64, y: f64, r: f64, z0: f64, z1: f64) -> Model {
    let mut m = Model::new();
    prism_ops::add_circle(&mut m, v(x, y, z0), DVec3::Z, r);
    let f = prism_ops::face_at(&m, v(x, y, z0)).unwrap();
    let up = m.face(f).unwrap().plane().unwrap().normal.z;
    prism_ops::push_pull(&mut m, f, (z1 - z0) * up, false);
    m
}

fn part(id: u32, m: Model) -> Part {
    Part {
        id: InstanceId(id),
        local: m,
        world: DAffine3::IDENTITY,
    }
}

fn tol() -> prism_math::Tol {
    Model::new().tol()
}

/// A 30 mm block with a 10 mm round hole through it, and a 10 mm peg in
/// the hole.
fn peg_and_hole() -> Vec<Part> {
    let b = block(v(0.0, 0.0, 0.0), v(0.03, 0.03, 0.01));
    let holed = prism_ops::boolean::boolean(
        &b,
        &rod(0.015, 0.015, 0.005, -0.005, 0.015),
        prism_ops::boolean::Op::Subtract,
    )
    .unwrap();
    vec![
        part(1, rod(0.015, 0.015, 0.005, -0.01, 0.02)),
        part(2, holed),
    ]
}

#[test]
fn a_peg_in_a_hole_is_found_and_the_hole_takes_the_fix() {
    let parts = peg_and_hole();
    let found = find(&parts, 0.0002, 0.0, None, &tol());
    let peg: Vec<_> = found.iter().filter(|f| f.kind == Kind::PegInHole).collect();
    assert_eq!(peg.len(), 1, "{found:?}");
    assert_eq!(peg[0].part, InstanceId(2), "the hole side");
    assert!(peg[0].value < 1e-9, "no gap");
    let holed = &parts[1].local;
    assert!(peg[0].faces.iter().all(|f| matches!(
        holed.face(*f).unwrap().surface,
        prism_geom::Surface::Cylinder(ref c) if !c.outward
    )));
    assert!(!found.iter().any(|f| f.kind == Kind::Overlap), "{found:?}");
}

#[test]
fn a_tab_in_a_slot_and_a_touching_pair() {
    // A 20 mm block with a 6 mm slot across it, 5 mm deep, and a 6 mm tab
    // standing in the slot.
    let b = block(v(0.0, 0.0, 0.0), v(0.02, 0.02, 0.01));
    let slotted = prism_ops::boolean::boolean(
        &b,
        &block(v(0.007, -0.001, 0.005), v(0.013, 0.021, 0.011)),
        prism_ops::boolean::Op::Subtract,
    )
    .unwrap();
    let tab = block(v(0.007, 0.005, 0.005), v(0.013, 0.015, 0.02));
    let found = find(&[part(1, tab), part(2, slotted)], 0.0002, 0.0, None, &tol());
    let slot: Vec<_> = found.iter().filter(|f| f.kind == Kind::TabInSlot).collect();
    assert_eq!(slot.len(), 1, "{found:?}");
    assert_eq!(slot[0].part, InstanceId(2), "the slot side");
    // Two boxes side by side.
    let a = block(v(0.0, 0.0, 0.0), v(0.01, 0.01, 0.01));
    let c = block(v(0.01, 0.0, 0.0), v(0.02, 0.01, 0.01));
    let found = find(&[part(1, a), part(2, c)], 0.0002, 0.0, None, &tol());
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].kind, Kind::Touching);
    // 0.1 mm apart: tighter than a 0.2 mm clearance.
    let a = block(v(0.0, 0.0, 0.0), v(0.01, 0.01, 0.01));
    let c = block(v(0.0101, 0.0, 0.0), v(0.02, 0.01, 0.01));
    let found = find(&[part(1, a), part(2, c)], 0.0002, 0.0, None, &tol());
    assert_eq!(found[0].kind, Kind::TooTight);
    assert!((found[0].value - 0.0001).abs() < 1e-9);
}

#[test]
fn overlaps_small_holes_and_sharp_corners() {
    let a = block(v(0.0, 0.0, 0.0), v(0.01, 0.01, 0.01));
    let c = block(v(0.005, 0.0, 0.0), v(0.02, 0.01, 0.01));
    let found = find(&[part(1, a), part(2, c)], 0.0002, 0.0, None, &tol());
    assert_eq!(found[0].kind, Kind::Overlap, "{found:?}");
    // A 2 mm hole, a 3.175 mm bit.
    let b = block(v(0.0, 0.0, 0.0), v(0.02, 0.02, 0.005));
    let holed = prism_ops::boolean::boolean(
        &b,
        &rod(0.01, 0.01, 0.001, -0.001, 0.006),
        prism_ops::boolean::Op::Subtract,
    )
    .unwrap();
    let found = find(&[part(1, holed)], 0.0002, 0.003_175, None, &tol());
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].kind, Kind::HoleUnderBit);
    assert!((found[0].value - 0.002).abs() < 1e-9);
    // An L: one inside corner along blue.
    let plate = block(v(0.0, 0.0, 0.0), v(0.02, 0.02, 0.006));
    let l = prism_ops::boolean::boolean(
        &plate,
        &block(v(0.01, 0.01, -0.001), v(0.03, 0.03, 0.007)),
        prism_ops::boolean::Op::Subtract,
    )
    .unwrap();
    let found = find(&[part(1, l)], 0.0002, 0.003_175, None, &tol());
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!((found[0].kind, found[0].value), (Kind::SharpCorners, 1.0));
}

#[test]
fn check_fit_colours_a_touching_pair_red() {
    let a = block(v(0.0, 0.0, 0.0), v(0.01, 0.01, 0.01));
    let c = block(v(0.01, 0.0, 0.0), v(0.02, 0.01, 0.01));
    let bands = face_bands(&[part(1, a.clone()), part(2, c)], 0.0002, &tol());
    let touching: BTreeSet<_> = bands
        .iter()
        .filter(|(_, b)| **b == Band::Touching)
        .map(|(k, _)| *k)
        .collect();
    // The two faces flat against each other, and the faces beside them
    // that meet the other box along an edge.
    let shared = prism_ops::face_at(&a, v(0.01, 0.005, 0.005)).unwrap();
    assert!(touching.contains(&(InstanceId(1), shared)), "{bands:?}");
    // The far side of each box is out of reach: not coloured.
    let far = prism_ops::face_at(&a, v(0.0, 0.005, 0.005)).unwrap();
    assert!(!bands.contains_key(&(InstanceId(1), far)));
    // 0.1 mm apart: amber; 0.5 mm: green.
    for (x, want) in [(0.0101, Band::Tight), (0.0105, Band::InRange)] {
        let c = block(v(x, 0.0, 0.0), v(0.02, 0.01, 0.01));
        let bands = face_bands(&[part(1, a.clone()), part(2, c)], 0.0002, &tol());
        assert_eq!(bands.get(&(InstanceId(1), shared)), Some(&want), "{x}");
    }
}

/// A session on a document with `parts` each made into a group.
fn session_with(parts: Vec<Model>) -> (prism_tools::Session, Vec<InstanceId>) {
    let mut d = prism_doc::Document::new();
    let mut ids = Vec::new();
    for m in parts {
        d.run(prism_doc::Command::Import { model: m });
        let sel = prism_ops::Selection {
            edges: d.model().edges().map(|(id, _)| id).collect(),
            faces: d.model().faces().map(|(id, _)| id).collect(),
            ..Default::default()
        };
        ids.push(d.assembly().next_instance());
        d.run(prism_doc::Command::MakeGroup {
            selection: sel,
            instances: BTreeSet::new(),
        });
    }
    let mut s = prism_tools::Session::new(prism_doc::Document::new());
    s.open_document(d, None);
    (s, ids)
}

fn act(s: &mut prism_tools::Session, id: &str) {
    s.handle(&prism_tools::Event {
        t: 0.0,
        input: prism_tools::Input::Action { id: id.into() },
    });
}

#[test]
fn the_fit_helper_fixes_a_peg_in_a_hole_on_the_hole_in_one_step() {
    let parts = peg_and_hole();
    let (mut s, ids) = session_with(parts.into_iter().map(|p| p.local).collect());
    let panel = s.fit_helper_panel();
    let k = panel
        .rows
        .iter()
        .position(|r| r.label == Kind::PegInHole.label())
        .unwrap_or_else(|| panic!("{panel:?}"));
    assert_eq!(panel.rows[k].fix, Some("Clearance on the hole"));
    // Selecting the row selects both parts.
    s.fit_helper_input(prism_tools::session::FitHelperOp::Select(k));
    assert_eq!(s.selected_groups().len(), 2);
    act(&mut s, "edit.desel");
    s.fit_helper_input(prism_tools::session::FitHelperOp::Fix(k));
    let asm = s.document().assembly();
    let hole_def = asm.find_instance(ids[1]).unwrap().1.def;
    let peg_def = asm.find_instance(ids[0]).unwrap().1.def;
    assert!(asm.face_fits().contains_key(&hole_def), "the hole side");
    assert!(
        !asm.face_fits().contains_key(&peg_def),
        "the peg stays nominal"
    );
    let row = &s.fit_helper_panel().rows[k];
    assert!(
        row.fix.is_none() && row.detail.ends_with("Fixed"),
        "{row:?}"
    );
    // Exported, the hole wall moves out by the profile's clearance
    // (0.1 mm): a 10 mm hole becomes 10.2 mm.
    let (out, failed) = asm.compensated();
    assert_eq!(failed, 0);
    let hole = &out
        .def(out.find_instance(ids[1]).unwrap().1.def)
        .unwrap()
        .model;
    let r = hole
        .faces()
        .find_map(|(_, f)| match &f.surface {
            prism_geom::Surface::Cylinder(c) if !c.outward => Some(c.radius),
            _ => None,
        })
        .unwrap();
    assert!((r - 0.0051).abs() < 1e-9, "{r}");
    act(&mut s, "edit.undo");
    assert!(
        s.document().assembly().face_fits().is_empty(),
        "one undo step"
    );
}

#[test]
fn check_fit_paints_a_touching_pair_red_and_leaves_the_document_alone() {
    let a = block(v(0.0, 0.0, 0.0), v(0.01, 0.01, 0.01));
    let c = block(v(0.01, 0.0, 0.0), v(0.02, 0.01, 0.01));
    let (mut s, _) = session_with(vec![a, c]);
    act(&mut s, "fit.check");
    assert!(s.check_fit_on());
    let scene = s.scene();
    let red = prism_doc::Material::colour("", [222, 64, 64]).srgba();
    let reds = scene
        .faces
        .iter()
        .filter(|f| {
            f.paint[0]
                .and_then(|m| scene.palette.get(&m))
                .is_some_and(|c| c.0 == red)
        })
        .count();
    assert!(reds >= 2, "the two faces flat against each other: {reds}");
    assert!(
        s.document().assembly().materials().0.is_empty(),
        "nothing added"
    );
    act(&mut s, "fit.check");
    assert!(!s.scene().faces.iter().any(|f| f.paint[0].is_some()));
}
