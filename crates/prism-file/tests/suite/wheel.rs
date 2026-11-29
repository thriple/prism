//! A wheel kept live (Wheel Designer, brief 57 part 4): made from a flat
//! tread, made again when the tread or the tire changes, one undo step
//! each, and kept by the file.

use prism_doc::{Command, DefId, Document, InstanceId, ROOT};
use prism_math::DVec3;
use prism_ops::primitives::Primitive;

const BLOCK: Primitive = Primitive::Box {
    w: 0.12,
    d: 0.04,
    h: 0.008,
};

/// A document with one flat block of tread, and the tread's instance.
fn tread() -> (Document, InstanceId) {
    let mut d = Document::new();
    d.run(Command::AddPrimitive {
        primitive: BLOCK,
        at: DVec3::ZERO,
    });
    let t = *d.assembly().root().instances.keys().next().unwrap();
    (d, t)
}

fn the_wheel(d: &Document) -> (InstanceId, DefId) {
    let asm = d.assembly();
    asm.root()
        .instances
        .iter()
        .find(|(_, i)| asm.wheel(i.def).is_some())
        .map(|(id, i)| (*id, i.def))
        .expect("a wheel")
}

/// The names inside the wheel, and how many of each.
fn inside(d: &Document, wheel: DefId) -> (usize, usize, usize) {
    let asm = d.assembly();
    let names: Vec<String> = asm
        .def(wheel)
        .unwrap()
        .instances
        .keys()
        .map(|i| asm.name_of(*i).unwrap_or_default().to_owned())
        .collect();
    let n = |s: &str| names.iter().filter(|x| *x == s).count();
    (n("Tire"), n("Hub"), n("Tread"))
}

#[test]
fn a_wheel_is_made_above_its_tread_with_the_pitches_round_it() {
    let (mut d, t) = tread();
    let steps = d.log().count();
    assert!(d.run(Command::MakeWheel { tread: t }));
    assert_eq!(d.log().count(), steps + 1, "one undo step");
    let (w, def) = the_wheel(&d);
    let asm = d.assembly();
    let spec = asm.wheel(def).unwrap();
    assert!(asm.def(def).unwrap().is_component(), "a component");
    let tdef = asm.root().instances[&t].def;
    assert_eq!(spec.tread, Some(tdef));
    assert!(
        asm.def(tdef).unwrap().is_component(),
        "the tread became one"
    );
    let (tire, hub, pitches) = inside(&d, def);
    assert_eq!((tire, hub), (1, 1));
    assert_eq!(pitches as u32, spec.built.count);
    assert!(pitches > 40, "{pitches}");
    assert_eq!(spec.built.note, None);
    // About a metre above the tread, its axle along red.
    let at = asm.world_of(&[w]).unwrap().translation;
    let low = at.z - spec.tire.radius;
    assert!((low - (0.008 + 1.0)).abs() < 1e-9, "{low}");
    // What is inside is locked: it is made, not drawn.
    for i in asm.def(def).unwrap().instances.keys() {
        assert!(asm.is_locked(*i));
    }
}

#[test]
fn editing_the_tread_makes_the_wheel_again_in_the_same_undo_step() {
    let (mut d, t) = tread();
    d.run(Command::MakeWheel { tread: t });
    let (_, def) = the_wheel(&d);
    let before = d.assembly().wheel(def).unwrap().built.count;
    // Twice as long: half as many pitches.
    assert!(d.run(Command::SetPrimitive {
        instance: t,
        primitive: Primitive::Box {
            w: 0.12,
            d: 0.08,
            h: 0.008,
        },
    }));
    let after = d.assembly().wheel(def).unwrap().built.count;
    assert_eq!(after, (f64::from(before) / 2.0).round() as u32);
    assert_eq!(inside(&d, def).2 as u32, after);
    d.undo();
    assert_eq!(d.assembly().wheel(def).unwrap().built.count, before);
    assert_eq!(inside(&d, def).2 as u32, before, "undo took both back");
}

#[test]
fn changing_the_tire_makes_it_again_and_a_bad_one_is_refused() {
    let (mut d, t) = tread();
    d.run(Command::MakeWheel { tread: t });
    let (_, def) = the_wheel(&d);
    let mut spec = d.assembly().wheel(def).unwrap().clone();
    spec.tire.radius *= 2.0;
    spec.tire.rim_radius *= 2.0;
    assert_eq!(d.assembly().wheel_refusal(&spec), None);
    let n0 = spec.built.count;
    d.run(Command::SetWheel {
        def,
        wheel: Box::new(spec.clone()),
    });
    let n1 = d.assembly().wheel(def).unwrap().built.count;
    assert!(n1 > n0 * 3 / 2, "{n0} {n1}");
    // Past the rim: refused before it is run.
    spec.fit.stretch = 9.0;
    assert_eq!(
        d.assembly().wheel_refusal(&spec),
        Some(prism_ops::tire::TOO_WIDE)
    );
}

#[test]
fn a_wheel_is_kept_by_the_file() {
    let (mut d, t) = tread();
    d.run(Command::MakeWheel { tread: t });
    let c = prism_file::Contents {
        assembly: d.assembly().clone(),
        settings: Default::default(),
    };
    let back = prism_file::read(&prism_file::write(&c, "test")).expect("opens");
    let (_, def) = the_wheel(&d);
    assert_eq!(back.assembly.wheel(def), d.assembly().wheel(def));
    assert_eq!(
        back.assembly.def(def).unwrap().instances.len(),
        d.assembly().def(def).unwrap().instances.len()
    );
    let _ = ROOT;
}

// ---------- for Beverly (part 7) ----------

fn glb() -> prism_file::mesh::ExportOptions {
    prism_file::mesh::ExportOptions {
        unit: prism_math::LengthUnit::Metres,
        ..prism_file::mesh::ExportOptions::for_format(prism_file::mesh::Format::Glb)
    }
}

#[test]
fn a_wheels_node_carries_its_hinge_for_game_engines() {
    let (mut d, t) = tread();
    d.run(Command::MakeWheel { tread: t });
    let s = prism_file::mesh::structured(d.assembly(), &glb(), "Car", true);
    let wheel = s
        .nodes
        .iter()
        .find(|n| n.name.starts_with("Wheel"))
        .expect("a wheel node");
    let j = &wheel.extras.as_ref().unwrap()["prism"]["joint"];
    assert_eq!(j["kind"], "hinge");
    assert_eq!(j["space"], "local");
    assert_eq!(j["axis"], serde_json::json!([1.0, 0.0, 0.0]));
    // It survives the file: written and read back.
    let bytes = prism_file::mesh::gltf::write_scene(&s);
    let back = prism_file::mesh::read_structured(&bytes).expect("reads");
    let wheel = back
        .nodes
        .iter()
        .find(|n| n.name.starts_with("Wheel"))
        .unwrap();
    assert_eq!(
        wheel.extras.as_ref().unwrap()["prism"]["joint"]["kind"],
        "hinge"
    );
}

#[test]
fn a_door_hinge_is_written_on_its_part_naming_the_other() {
    let mut d = Document::new();
    for x in [0.0, 2.0] {
        d.run(Command::AddPrimitive {
            primitive: Primitive::Box {
                w: 1.0,
                d: 1.0,
                h: 1.0,
            },
            at: DVec3::X * x,
        });
    }
    let ids: Vec<InstanceId> = d.assembly().root().instances.keys().copied().collect();
    d.run(Command::AddJoint {
        kind: prism_doc::JointKind::Hinge,
        a: ids[0],
        b: ids[1],
        origin: DVec3::new(1.0, 0.0, 0.0),
        dir: DVec3::Z,
    });
    let id = *d.assembly().joints().0.keys().next().unwrap();
    d.run(Command::SetJointBound {
        id,
        max: true,
        value: Some(1.5),
    });
    let s = prism_file::mesh::structured(d.assembly(), &glb(), "Yard", true);
    let with: Vec<_> = s
        .nodes
        .iter()
        .filter(|n| {
            n.extras
                .as_ref()
                .is_some_and(|e| !e["prism"]["joint"].is_null())
        })
        .collect();
    assert_eq!(with.len(), 1);
    let j = &with[0].extras.as_ref().unwrap()["prism"]["joint"];
    assert_eq!(j["kind"], "hinge");
    assert_eq!(j["max"], 1.5);
    assert!(j["min"].is_null());
    // Y up: Prism's blue axis is the file's Y.
    assert_eq!(j["axis"], serde_json::json!([0.0, 1.0, 0.0]));
    let other = j["other"].as_str().unwrap();
    assert!(s.nodes.iter().any(|n| n.name == other) && other != with[0].name);
}
