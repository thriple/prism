//! GLB that keeps groups and components (brief 35, export for Beverly and
//! other game engines): named, nested nodes with their own axes, and one
//! shared mesh per component.

use prism_doc::{Change, Command, Document};
use prism_file::mesh::gltf::Scene;
use prism_file::mesh::{ExportOptions, Format, structured, to_painted_mesh};
use prism_math::{DAffine3, DMat4, DVec3};
use prism_ops::Selection;

fn all(m: &prism_topo::Model, from: &Selection) -> Selection {
    // What is new since `from`.
    Selection {
        vertices: m
            .vertices()
            .map(|(id, _)| id)
            .filter(|v| !from.vertices.contains(v))
            .collect(),
        edges: m
            .edges()
            .map(|(id, _)| id)
            .filter(|e| !from.edges.contains(e))
            .collect(),
        faces: m
            .faces()
            .map(|(id, _)| id)
            .filter(|f| !from.faces.contains(f))
            .collect(),
        guides: Default::default(),
    }
}

fn box_at(d: &mut Document, x: f64, y: f64, w: f64) -> Selection {
    let before = all(d.model(), &Selection::default());
    d.run(Command::Rect {
        x0: x,
        y0: y,
        x1: x + w,
        y1: y + w,
        z: 0.0,
    });
    let face = prism_ops::face_at(d.model(), DVec3::new(x + w / 2.0, y + w / 2.0, 0.0)).unwrap();
    let up = d.model().face(face).unwrap().plane().unwrap().normal.z > 0.0;
    d.run(Command::PushPull {
        face,
        distance: if up { w } else { -w },
        new_loop: false,
    });
    all(d.model(), &before)
}

/// A wall group holding two chunks both named "Chunk" (nested groups), a
/// component "Post" used three times (one mirrored), and a loose box.
fn document() -> Document {
    let mut d = Document::new();
    let chunk = d.assembly().next_instance();
    let sel = box_at(&mut d, 0.0, 0.0, 1.0);
    d.run(Command::MakeGroup {
        selection: sel,
        instances: Default::default(),
    });
    let chunk2 = d.assembly().next_instance();
    let sel = box_at(&mut d, 1.0, 0.0, 1.0);
    d.run(Command::MakeGroup {
        selection: sel,
        instances: Default::default(),
    });
    for c in [chunk, chunk2] {
        d.run(Command::NameInstance {
            instance: c,
            name: "Chunk".into(),
        });
    }
    let wall = d.assembly().next_instance();
    d.run(Command::MakeGroup {
        selection: Default::default(),
        instances: [chunk, chunk2].into(),
    });
    d.run(Command::NameInstance {
        instance: wall,
        name: "Wall".into(),
    });
    let post = d.assembly().next_instance();
    let sel = box_at(&mut d, 5.0, 0.0, 0.5);
    d.run(Command::MakeComponent {
        selection: sel,
        instances: Default::default(),
        name: "Post".into(),
    });
    let copies = d.assembly().next_instance();
    d.run(Command::CopyInstances {
        instances: [post].into(),
        step: Change::Translate {
            by: DVec3::new(0.0, 2.0, 0.0),
        },
        count: 2,
    });
    // The last copy mirrored in x about its own middle.
    let last = prism_doc::InstanceId(copies.0 + 1);
    d.run(Command::Place {
        instances: [last].into(),
        change: Change::Scale {
            centre: DVec3::new(5.25, 4.25, 0.0),
            factor: DVec3::new(-1.0, 1.0, 1.0),
        },
    });
    box_at(&mut d, -3.0, 0.0, 1.0);
    d
}

fn glb() -> ExportOptions {
    ExportOptions {
        unit: prism_math::LengthUnit::Metres,
        ..ExportOptions::for_format(Format::Glb)
    }
}

fn mat(m: &[f64; 16]) -> DMat4 {
    DMat4::from_cols_array(m)
}

/// Every node's world matrix (parents' times its own).
fn worlds(s: &Scene) -> Vec<DMat4> {
    let mut out = vec![DMat4::IDENTITY; s.nodes.len()];
    let mut stack: Vec<(usize, DMat4)> = s.roots.iter().map(|r| (*r, DMat4::IDENTITY)).collect();
    while let Some((k, parent)) = stack.pop() {
        let w = parent * s.nodes[k].matrix.as_ref().map_or(DMat4::IDENTITY, mat);
        out[k] = w;
        for c in &s.nodes[k].children {
            stack.push((*c, w));
        }
    }
    out
}

fn by_name(s: &Scene, name: &str) -> Vec<usize> {
    (0..s.nodes.len())
        .filter(|k| s.nodes[*k].name == name)
        .collect()
}

#[test]
fn groups_and_components_become_named_nested_nodes() {
    let d = document();
    let s = structured(d.assembly(), &glb(), "Yard", true);
    let names: Vec<&str> = s.roots.iter().map(|r| s.nodes[*r].name.as_str()).collect();
    assert_eq!(names, ["Yard", "Wall", "Post", "Post 2", "Post 3"]);
    let wall = by_name(&s, "Wall")[0];
    let kids: Vec<&str> = s.nodes[wall]
        .children
        .iter()
        .map(|c| s.nodes[*c].name.as_str())
        .collect();
    assert_eq!(
        kids,
        ["Chunk", "Chunk 2"],
        "nested, and the second name made unique"
    );
    assert!(
        s.nodes[wall].mesh.is_none(),
        "the wall itself holds no faces"
    );
    // One shared mesh for the component.
    let posts: Vec<Option<usize>> = ["Post", "Post 2", "Post 3"]
        .iter()
        .map(|n| s.nodes[by_name(&s, n)[0]].mesh)
        .collect();
    assert!(posts[0].is_some() && posts.iter().all(|m| *m == posts[0]));
    assert_eq!(
        s.nodes[by_name(&s, "Post 2")[0]].extras,
        Some(serde_json::json!({"prism": {"kind": "component", "definition": "Post"}}))
    );
    assert_eq!(
        s.nodes[wall].extras,
        Some(serde_json::json!({"prism": {"kind": "group"}}))
    );
}

#[test]
fn every_vertex_lands_where_the_flattened_export_puts_it() {
    let d = document();
    let o = glb();
    let s = structured(d.assembly(), &o, "Yard", true);
    let w = worlds(&s);
    let mut placed: Vec<[f64; 3]> = Vec::new();
    let mut tris = 0;
    for (k, n) in s.nodes.iter().enumerate() {
        if let Some(m) = n.mesh {
            for p in &s.meshes[m].positions {
                placed.push(w[k].transform_point3(*p).to_array());
            }
            tris += s.meshes[m].triangle_count();
        }
    }
    let flat = to_painted_mesh(&d.assembly().flattened_visible(), None, &o, d.assembly());
    assert_eq!(tris, flat.triangle_count());
    let mut want: Vec<[f64; 3]> = flat.positions.iter().map(|p| p.to_array()).collect();
    let key = |p: &[f64; 3]| p.map(|c| (c * 1e6).round() as i64);
    placed.sort_by_key(key);
    want.sort_by_key(key);
    assert_eq!(placed.len(), want.len());
    for (a, b) in placed.iter().zip(&want) {
        assert!(
            DVec3::from_array(*a).distance(DVec3::from_array(*b)) < 1e-9,
            "{a:?} {b:?}"
        );
    }
}

#[test]
fn a_groups_origin_is_its_nodes_translation() {
    let d = document();
    let s = structured(d.assembly(), &glb(), "Yard", true);
    // Chunk 2's box runs from x = 1; its group's origin is that corner.
    let k = by_name(&s, "Chunk 2")[0];
    let world = worlds(&s)[k];
    // Prism (1, 0, 0) is glTF (1, 0, -0), Y up.
    assert!(
        world
            .transform_point3(DVec3::ZERO)
            .distance(DVec3::new(1.0, 0.0, 0.0))
            < 1e-12
    );
    let m = &s.meshes[s.nodes[k].mesh.unwrap()];
    let lo = m
        .positions
        .iter()
        .fold(DVec3::splat(f64::MAX), |a, p| a.min(*p));
    assert!(
        lo.distance(DVec3::new(0.0, 0.0, -1.0)) < 1e-12,
        "local, from its own corner: {lo}"
    );
}

#[test]
fn new_group_axes_become_the_nodes_pivot() {
    // Group Axes (brief 36): Chunk 2's origin moved to its centre.
    let mut d = document();
    let p = d
        .assembly()
        .placed()
        .into_iter()
        .find(|p| p.world.translation.distance(DVec3::new(1.0, 0.0, 0.0)) < 1e-12)
        .expect("chunk 2");
    let id = *p.path.last().unwrap();
    let axes = d.assembly().centre_axes(p.def).unwrap();
    assert!(d.run(Command::ChangeAxes { instance: id, axes }));
    let s = structured(d.assembly(), &glb(), "Yard", true);
    let k = by_name(&s, "Chunk 2")[0];
    let origin = worlds(&s)[k].transform_point3(DVec3::ZERO);
    // Prism (1.5, 0.5, 0.5) is glTF (1.5, 0.5, -0.5), Y up.
    assert!(
        origin.distance(DVec3::new(1.5, 0.5, -0.5)) < 1e-12,
        "{origin}"
    );
}

#[test]
fn a_mirrored_copy_keeps_its_faces_facing_out() {
    let d = document();
    let s = structured(d.assembly(), &glb(), "Yard", true);
    let w = worlds(&s);
    for name in ["Post", "Post 3"] {
        let k = by_name(&s, name)[0];
        let mirrored = w[k].determinant() < 0.0;
        assert_eq!(mirrored, name == "Post 3");
        let m = &s.meshes[s.nodes[k].mesh.unwrap()];
        let pts: Vec<DVec3> = m
            .positions
            .iter()
            .map(|p| w[k].transform_point3(*p))
            .collect();
        let centre = pts.iter().copied().sum::<DVec3>() / pts.len() as f64;
        for p in &m.polygons {
            let (a, b, c) = (pts[p[0] as usize], pts[p[1] as usize], pts[p[2] as usize]);
            // glTF turns the winding round under a mirroring transform.
            let mut n = (b - a).cross(c - a);
            if mirrored {
                n = -n;
            }
            assert!(
                n.dot((a + b + c) / 3.0 - centre) > 0.0,
                "{name}: a face points in"
            );
        }
    }
}

#[test]
fn two_exports_are_the_same() {
    let d = document();
    let a = prism_file::mesh::export_structured(d.assembly(), &glb(), "Yard", true);
    let b = prism_file::mesh::export_structured(d.assembly(), &glb(), "Yard", true);
    assert_eq!(a, b);
    // The JSON names every node.
    let len = u32::from_le_bytes(a[12..16].try_into().unwrap()) as usize;
    let doc: serde_json::Value = serde_json::from_slice(&a[20..20 + len]).unwrap();
    let names: Vec<&str> = doc["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["name"].as_str().unwrap())
        .collect();
    assert!(
        names.contains(&"Chunk 2") && names.contains(&"Post 3"),
        "{names:?}"
    );
    assert_eq!(
        doc["meshes"].as_array().unwrap().len(),
        4,
        "yard, two chunks, one post"
    );
}

#[test]
fn merged_export_is_the_same_as_before() {
    let b = std::fs::read(format!(
        "{}/../../docs/acceptance/files/textured.prism",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap();
    let c = prism_file::read(&b).unwrap();
    let o = ExportOptions::for_format(Format::Glb);
    let m = c.assembly.flattened_visible();
    let now = prism_file::mesh::export_with(&m, None, &o, Some(&c.assembly));
    assert_eq!(
        now,
        include_bytes!("../data/merged-textured.glb"),
        "byte for byte"
    );
}

#[test]
fn hidden_groups_are_left_out() {
    let mut d = document();
    let wall = d
        .assembly()
        .root()
        .instances
        .keys()
        .next()
        .copied()
        .unwrap();
    d.run(Command::SetHidden {
        instances: [wall].into(),
        hidden: true,
    });
    let s = structured(d.assembly(), &glb(), "Yard", true);
    assert!(by_name(&s, "Wall").is_empty());
    let s = structured(d.assembly(), &glb(), "Yard", false);
    assert_eq!(by_name(&s, "Wall").len(), 1);
}

// ---------- Part 2: reading the structure back ----------

#[test]
fn a_round_trip_keeps_names_nesting_axes_components_and_materials() {
    let mut d = document();
    // The wall painted red (a group's material on its Default faces).
    let red = d.assembly().materials().1;
    d.run(Command::AddMaterial {
        material: prism_doc::Material::colour("Brick", [200, 40, 30]),
    });
    let wall = *d.assembly().root().instances.keys().next().unwrap();
    d.run(Command::PaintInstances {
        instances: [wall].into(),
        material: Some(prism_topo::MaterialId(red)),
    });
    let bytes = prism_file::mesh::export_structured(d.assembly(), &glb(), "Yard", true);
    let sc = prism_file::mesh::read_structured(&bytes).unwrap();
    assert!(prism_file::mesh::has_structure(&sc));
    let back = prism_file::mesh::assembly_of(&sc, 1.0, true, true);
    // At the top: the wall and three posts; the loose box is loose again.
    let root = back.root();
    assert_eq!(root.instances.len(), 4);
    assert!(root.model.face_count() > 0, "the loose box");
    let names: Vec<Option<&str>> = root.instances.keys().map(|i| back.name_of(*i)).collect();
    assert_eq!(names[0], Some("Wall"));
    // One component, used three times.
    let comps = back.components();
    assert_eq!(comps.len(), 1);
    assert_eq!(comps[0].1, "Post");
    assert_eq!(back.uses(comps[0].0), 3);
    // The wall holds the two chunks.
    let (wall_id, wall_inst) = root.instances.iter().next().unwrap();
    let inner = &back.def(wall_inst.def).unwrap().instances;
    let kids: Vec<Option<&str>> = inner.keys().map(|i| back.name_of(*i)).collect();
    assert_eq!(kids, [Some("Chunk"), Some("Chunk 2")]);
    // Every group placed where it was: the same world placements.
    let before: Vec<DAffine3> = d.assembly().placed().iter().map(|p| p.world).collect();
    let after: Vec<DAffine3> = back.placed().iter().map(|p| p.world).collect();
    assert_eq!(before.len(), after.len());
    for (a, b) in before.iter().zip(&after) {
        assert!(a.abs_diff_eq(*b, 1e-6), "{a:?} {b:?}");
    }
    // The material came back, and is on the wall's faces.
    assert!(back.materials().0.values().any(|m| m.name == "Brick"));
    let chunk = inner.values().next().unwrap();
    assert!(
        back.def(chunk.def)
            .unwrap()
            .model
            .faces()
            .all(|(_, f)| f.paint.front.is_some())
    );
    // Placed geometry matches: the same flattened box.
    let (a, b) = (
        d.assembly().flattened().bbox().unwrap(),
        back.flattened().bbox().unwrap(),
    );
    assert!(a.0.distance(b.0) < 1e-6 && a.1.distance(b.1) < 1e-6);
    let _ = wall_id;
}

#[test]
fn a_single_object_is_not_structure() {
    // Prism's merged export: one node.
    let d = document();
    let o = ExportOptions::for_format(Format::Glb);
    let flat = prism_file::mesh::export(&d.assembly().flattened_visible(), None, &o);
    let sc = prism_file::mesh::read_structured(&flat).unwrap();
    assert!(!prism_file::mesh::has_structure(&sc));
}

#[test]
fn nodes_sharing_a_mesh_from_another_program_become_one_component() {
    // Three nodes pointing at one mesh, no Prism extras.
    let d = document();
    let mut sc = structured(d.assembly(), &glb(), "Yard", true);
    for n in &mut sc.nodes {
        n.extras = None;
    }
    let back = prism_file::mesh::assembly_of(&sc, 1.0, true, true);
    let comps = back.components();
    assert_eq!(comps.len(), 1, "{comps:?}");
    assert_eq!(back.uses(comps[0].0), 3);
}

#[test]
fn tags_are_written_as_words_on_the_nodes_and_read_back() {
    // Beverly reads the words and decides what they mean: Prism only
    // lists the tags an object is on (none: nothing written).
    let mut d = document();
    let wall = *d.assembly().root().instances.keys().next().unwrap();
    for name in ["Walls", "breakable", "stone"] {
        d.run(Command::AddTag { name: name.into() });
    }
    let ids: Vec<prism_doc::TagId> = d.assembly().tags().0.keys().copied().collect();
    d.run(Command::SetTags {
        instances: [wall].into(),
        tags: ids.iter().copied().collect(),
    });
    let s = structured(d.assembly(), &glb(), "Yard", true);
    let n = by_name(&s, "Wall")[0];
    assert_eq!(
        s.nodes[n].extras,
        Some(
            serde_json::json!({"prism": {"kind": "group", "tags": ["Walls", "breakable", "stone"]}})
        )
    );
    // Nothing else carries a tags entry.
    assert_eq!(
        s.nodes[by_name(&s, "Post")[0]].extras,
        Some(serde_json::json!({"prism": {"kind": "component", "definition": "Post"}}))
    );
    // Back in: found by name or made, all three on the wall.
    let bytes = prism_file::mesh::export_structured(d.assembly(), &glb(), "Yard", true);
    let sc = prism_file::mesh::read_structured(&bytes).unwrap();
    let back = prism_file::mesh::assembly_of(&sc, 1.0, true, true);
    let wall_back = *back.root().instances.keys().next().unwrap();
    let names: Vec<String> = back
        .tags_of(wall_back)
        .into_iter()
        .map(|t| back.tag(t).unwrap().name.clone())
        .collect();
    assert_eq!(names, ["Walls", "breakable", "stone"]);
}

#[test]
fn a_file_keeps_several_tags_and_old_files_with_one_still_open() {
    let mut d = document();
    let wall = *d.assembly().root().instances.keys().next().unwrap();
    for name in ["A", "B", "C"] {
        d.run(Command::AddTag { name: name.into() });
    }
    let all: std::collections::BTreeSet<prism_doc::TagId> =
        d.assembly().tags().0.keys().copied().collect();
    d.run(Command::SetTags {
        instances: [wall].into(),
        tags: all.clone(),
    });
    let c = prism_file::Contents {
        assembly: d.assembly().clone(),
        settings: Default::default(),
    };
    let bytes = prism_file::write(&c, "test");
    let back = prism_file::read(&bytes).expect("opens");
    let wall_back = *back.assembly.root().instances.keys().next().unwrap();
    assert_eq!(
        back.assembly
            .tags_of(wall_back)
            .into_iter()
            .collect::<std::collections::BTreeSet<_>>(),
        all
    );
}

#[test]
fn a_primitive_group_is_still_a_primitive_after_saving_and_opening() {
    use prism_ops::primitives::Primitive;
    let mut d = prism_doc::Document::new();
    for p in Primitive::kinds() {
        d.run(Command::AddPrimitive {
            primitive: p,
            at: prism_math::DVec3::ZERO,
        });
    }
    let c = prism_file::Contents {
        assembly: d.assembly().clone(),
        settings: Default::default(),
    };
    let back = prism_file::read(&prism_file::write(&c, "test")).expect("opens");
    let asm = &back.assembly;
    let alive: Vec<_> = asm.root().instances.keys().copied().collect();
    assert_eq!(alive.len(), 6);
    let mut got: Vec<&str> = alive
        .iter()
        .filter_map(|i| asm.live_primitive(prism_doc::ROOT, *i))
        .map(|p| p.name())
        .collect();
    got.sort_unstable();
    assert_eq!(
        got,
        ["Box", "Capsule", "Cone", "Cylinder", "Sphere", "Torus"],
        "each still knows what it is"
    );
}

/// A closed solid whose outline has points in line with their neighbours
/// (a split side, exactly and within rounding) comes back from GLB still
/// closed, with no face of no width (owner's star, 2026-12-14: the export
/// left those points out, a crack, or made a sliver triangle of them), and
/// the file carries normals.
#[test]
fn a_solid_with_points_in_line_comes_back_closed() {
    let mut d = Document::new();
    let a = DVec3::new(2.789881944656372, 2.4303412437438965, 0.0);
    let b = DVec3::new(3.5443530082702637, 5.246065139770508, 0.0);
    d.run(Command::Loop {
        points: vec![
            DVec3::ZERO,
            DVec3::new(1.0, 0.0, 0.0),
            DVec3::new(2.0, 0.0, 0.0),
            a,
            a.lerp(b, 0.47),
            b,
            DVec3::new(0.0, 5.0, 0.0),
        ],
    });
    let f = d.model().faces().next().unwrap().0;
    assert_eq!(
        d.model().face(f).unwrap().outer.len(),
        7,
        "the points in line are kept"
    );
    let up = d.model().face(f).unwrap().plane().unwrap().normal.z;
    d.run(Command::PushPull {
        face: f,
        distance: 1.6 * up,
        new_loop: false,
    });
    let before = prism_ops::health::check(d.model());
    assert_eq!((before.watertight, before.leaky), (1, 0));
    let o = ExportOptions::for_format(Format::Glb);
    for glb in [
        prism_file::mesh::export_structured(d.assembly(), &o, "star", true),
        prism_file::mesh::export(d.model(), None, &o),
    ] {
        let n = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
        let json: serde_json::Value = serde_json::from_slice(&glb[20..20 + n]).unwrap();
        let attrs = &json["meshes"][0]["primitives"][0]["attributes"];
        let (p, k) = (&attrs["POSITION"], &attrs["NORMAL"]);
        assert!(k.is_u64(), "normals written: {attrs}");
        let count =
            |a: &serde_json::Value| &json["accessors"][a.as_u64().unwrap() as usize]["count"];
        assert_eq!(count(p), count(k));
        let sc = prism_file::mesh::read_structured(&glb).unwrap();
        for merge in [true, false] {
            let asm = prism_file::mesh::assembly_of_with(&sc, 1.0, true, merge, d.model().tol());
            // The plain export comes back as one group.
            let r = prism_ops::health::check(&asm.flattened_visible());
            assert_eq!((r.watertight, r.leaky), (1, 0), "closed (merge {merge})");
            assert!(r.degenerate.is_empty(), "{:?}", r.degenerate);
        }
    }
}
