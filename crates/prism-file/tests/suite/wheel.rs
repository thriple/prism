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

// ---------- the game version (part 6) ----------

use prism_file::mesh::wheel::{Detail, bake, game_wheel};

#[test]
fn a_flat_tread_bakes_to_a_flat_map_the_same_every_time() {
    let block = BLOCK.build();
    let a = bake(&block, 64, DVec3::ONE).expect("bakes");
    assert_eq!(a.w, 64);
    assert_eq!(a.h, (64.0_f64 * 0.04 / 0.12).round() as u32);
    assert!(
        a.rgb.chunks(3).all(|c| c == [128, 128, 255]),
        "flat, straight out"
    );
    assert_eq!(a.overhangs, 0);
    // A long pitch gets the size on its long side, not a tall map.
    let long = Primitive::Box {
        w: 0.05,
        d: 0.4,
        h: 0.008,
    }
    .build();
    let l = bake(&long, 64, DVec3::ONE).expect("bakes");
    assert_eq!((l.w, l.h), ((64.0_f64 * 0.05 / 0.4).round() as u32, 64));
    let b = bake(&block, 64, DVec3::ONE).unwrap();
    assert_eq!(
        prism_file::mesh::wheel::png(&a),
        prism_file::mesh::wheel::png(&b),
        "the same bytes"
    );
    // It is a PNG of that size, as Prism reads images.
    let img = prism_doc::Image::read(prism_file::mesh::wheel::png(&a)).expect("a PNG");
    let (w, h, _) = img.rgba(4096).expect("decodes");
    assert_eq!((w, h), (a.w, a.h));
}

#[test]
fn a_block_on_a_base_shows_its_rims_in_the_map() {
    // A base with a block standing up from its middle: the block's upright
    // walls show as a rim round it (leaning out of the block each way), its
    // top and the base round it flat.
    let mut m = prism_topo::Model::new();
    prism_ops::add_rect(&mut m, 0.0, 0.0, 0.1, 0.1, 0.0);
    let f = prism_ops::face_at(&m, DVec3::new(0.05, 0.05, 0.0)).unwrap();
    let up = m.face(f).unwrap().plane().unwrap().normal.z;
    prism_ops::push_pull(&mut m, f, 0.004 * up, false);
    prism_ops::add_rect(&mut m, 0.03, 0.03, 0.07, 0.07, 0.004);
    let f = prism_ops::face_at(&m, DVec3::new(0.05, 0.05, 0.004)).unwrap();
    let up = m.face(f).unwrap().plane().unwrap().normal.z;
    prism_ops::push_pull(&mut m, f, 0.006 * up, false);
    let map = bake(&m, 100, DVec3::ONE).expect("bakes");
    let px = |x: u32, y: u32| {
        let i = ((y * map.w + x) * 3) as usize;
        [map.rgb[i], map.rgb[i + 1], map.rgb[i + 2]]
    };
    let flat = [128, 128, 255];
    assert_eq!(px(50, 50), flat, "the block's top");
    assert_eq!(px(10, 50), flat, "the base");
    // The left wall (x = 0.03): leaning towards less x; the right, more.
    assert!(px(30, 50)[0] < 100, "{:?}", px(30, 50));
    assert!(px(70, 50)[0] > 156, "{:?}", px(70, 50));
    // The near wall (y = 0.03, towards the image's top): green up.
    assert!(px(50, 30)[1] > 156, "{:?}", px(50, 30));
}

#[test]
fn a_ramp_leans_the_map_across_and_not_along() {
    let mut ramp = BLOCK.build();
    let up: Vec<_> = ramp
        .vertices()
        .filter(|(_, p)| p.z > 0.0 && p.x > 0.0)
        .map(|(v, p)| (v, p + DVec3::Z * 0.004))
        .collect();
    for (v, p) in up {
        ramp.set_vertex(v, p);
    }
    let m = bake(&ramp, 32, DVec3::ONE).expect("bakes");
    let mid = &m.rgb[((m.h / 2 * m.w + m.w / 2) * 3) as usize..][..3];
    assert!(mid[0] < 126, "leans towards less x: {mid:?}");
    assert_eq!(mid[1], 128, "not along: {mid:?}");
}

#[test]
fn the_game_tire_has_smooth_normals_tangents_and_pitches_round() {
    let t = prism_ops::tire::Tire::default();
    let fit = prism_ops::tire::Fit::default();
    let block = BLOCK.build();
    let g = game_wheel(&t, &fit, Some(&block), Detail::Low).expect("made");
    let m = &g.mesh;
    let n = m.positions.len();
    assert!(n > 100);
    assert_eq!(m.normals.len(), n);
    assert_eq!(m.tangents.len(), n);
    assert_eq!(m.uvs.len(), n);
    for (nn, tt) in m.normals.iter().zip(&m.tangents) {
        let tv = DVec3::new(tt[0], tt[1], tt[2]);
        assert!((nn.length() - 1.0).abs() < 1e-9);
        assert!(nn.dot(tv).abs() < 1e-9, "tangent square to the normal");
    }
    for p in &m.polygons {
        assert!(p.iter().all(|i| (*i as usize) < n));
    }
    // Both materials: the band and the sides.
    assert!(m.polygon_materials.contains(&Some(0)));
    assert!(m.polygon_materials.contains(&Some(1)));
    // Round the tire, v runs once per pitch.
    let vmax = m.uvs.iter().map(|q| q.y).fold(0.0, f64::max);
    let count = t
        .layout(block.bbox().unwrap().0, block.bbox().unwrap().1, &fit, 1e-5)
        .unwrap()
        .count;
    assert!((vmax - f64::from(count)).abs() < 1e-9, "{vmax} {count}");
    // Faces look out: each band polygon's winding agrees with its normals.
    for (k, p) in m.polygons.iter().enumerate() {
        if p.len() < 3 {
            continue;
        }
        let q = p
            .iter()
            .map(|i| m.positions[*i as usize])
            .collect::<Vec<_>>();
        let face = (q[1] - q[0]).cross(q[2] - q[0]);
        if face.length() < 1e-12 {
            continue;
        }
        let avg: DVec3 = p.iter().map(|i| m.normals[*i as usize]).sum();
        assert!(face.dot(avg) > 0.0, "polygon {k} faces in");
    }
    assert!(g.map.is_some());
}

/// The JSON chunk of a GLB.
fn glb_json(bytes: &[u8]) -> serde_json::Value {
    let len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    serde_json::from_slice(&bytes[20..20 + len]).expect("JSON")
}

#[test]
fn the_game_export_writes_the_low_poly_tire_with_its_normal_map() {
    let (mut d, t) = tread();
    d.run(Command::MakeWheel { tread: t });
    let o = prism_file::mesh::ExportOptions {
        game_wheels: true,
        ..glb()
    };
    let s = prism_file::mesh::structured(d.assembly(), &o, "Car", true);
    let wheel = s
        .nodes
        .iter()
        .find(|n| n.name.starts_with("Wheel"))
        .unwrap();
    assert!(
        wheel.children.is_empty(),
        "the game tire stands in for them"
    );
    let m = &s.meshes[wheel.mesh.expect("a mesh")];
    assert!(!m.tangents.is_empty() && m.tangents.len() == m.positions.len());
    let j = glb_json(&prism_file::mesh::gltf::write_scene(&s));
    let tread = j["materials"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["name"] == "Tread")
        .expect("the tread band's material");
    assert!(tread["normalTexture"]["index"].is_u64());
    let prim = &j["meshes"][wheel.mesh.unwrap()]["primitives"][0]["attributes"];
    assert!(prim["TANGENT"].is_u64() && prim["NORMAL"].is_u64() && prim["TEXCOORD_0"].is_u64());
    // The hinge is still on the node.
    assert_eq!(
        wheel.extras.as_ref().unwrap()["prism"]["joint"]["kind"],
        "hinge"
    );
}

/// Owner, 2026-12-06: deleting the tread from the scene once the wheel is
/// finished keeps the wheel's tread, and the tread stays in the
/// Components window, named after its wheel.
#[test]
fn deleting_the_tread_keeps_it_in_the_wheel_and_the_components() {
    let (mut d, t) = tread();
    assert!(d.run(Command::MakeWheel { tread: t }));
    let (_, def) = the_wheel(&d);
    let tdef = d.assembly().root().instances[&t].def;
    let pitches = inside(&d, def).2;
    assert!(d.run(Command::EraseInstances {
        instances: [t].into(),
    }));
    let asm = d.assembly();
    assert_eq!(inside(&d, def).2, pitches, "the wheel keeps its tread");
    assert_eq!(asm.wheel(def).unwrap().built.note, None);
    let names: Vec<&str> = asm.components().into_iter().map(|(_, n)| n).collect();
    assert_eq!(names, ["Tread of Wheel", "Wheel"], "both listed");
    assert_eq!(asm.uses(tdef), 0);
}

/// Components are a library that builds up for the file: deleting the
/// last instance keeps the component; Delete Component removes it and
/// every instance, in one undo step.
#[test]
fn a_component_stays_until_deleted_from_the_components_window() {
    let (mut d, t) = tread();
    assert!(d.run(Command::MakeWheel { tread: t }));
    let (w, def) = the_wheel(&d);
    assert!(d.run(Command::EraseInstances {
        instances: [w].into(),
    }));
    assert!(d.assembly().def(def).is_some(), "kept, with no instance");
    assert!(d.run(Command::AddInstance {
        def,
        at: prism_math::DAffine3::IDENTITY,
    }));
    assert!(d.run(Command::AddInstance {
        def,
        at: prism_math::DAffine3::from_translation(DVec3::X * 3.0),
    }));
    assert_eq!(d.assembly().uses(def), 2);
    let steps = d.log().count();
    assert!(d.run(Command::DeleteComponent { def }));
    assert_eq!(d.log().count(), steps + 1, "one undo step");
    let asm = d.assembly();
    assert!(asm.def(def).is_none() && asm.uses(def) == 0);
    assert!(
        asm.def(ROOT)
            .unwrap()
            .instances
            .values()
            .all(|i| i.def != def)
    );
    // The tread, with no wheel left to keep it, is still a component.
    let tdef = asm.root().instances[&t].def;
    assert!(asm.def(tdef).unwrap().is_component());
    assert!(d.undo());
    assert_eq!(d.assembly().uses(def), 2, "undo brings them back");
}

/// Delete Component on the tread a wheel uses: it leaves the list and the
/// scene, and the wheel keeps it packed inside; the wheel deleted too, it
/// is gone for good.
#[test]
fn deleting_a_wheels_tread_component_leaves_the_wheel_whole() {
    let (mut d, t) = tread();
    assert!(d.run(Command::MakeWheel { tread: t }));
    let (_, def) = the_wheel(&d);
    let tdef = d.assembly().root().instances[&t].def;
    let pitches = inside(&d, def).2;
    assert!(d.run(Command::DeleteComponent { def: tdef }));
    let asm = d.assembly();
    assert!(
        asm.components().iter().all(|(id, _)| *id != tdef),
        "off the list"
    );
    assert!(asm.root().instances.get(&t).is_none(), "out of the scene");
    assert!(asm.def(tdef).is_some(), "kept for the wheel");
    assert_eq!(inside(&d, def).2, pitches);
    assert!(d.run(Command::DeleteComponent { def }));
    assert!(d.assembly().def(tdef).is_none(), "gone with its wheel");
}
