//! Mesh import and export (brief 09).

use prism_file::mesh::{self, ExportOptions, Format, Mesh};
use prism_math::{DVec3, LengthUnit};
use prism_topo::Model;

fn areas(m: &Model) -> Vec<f64> {
    let mut a: Vec<f64> = m.faces().map(|(id, _)| m.face_area(id)).collect();
    a.sort_by(f64::total_cmp);
    a
}

fn close(a: &[f64], b: &[f64], tol: f64) {
    assert_eq!(a.len(), b.len(), "{a:?} vs {b:?}");
    for (x, y) in a.iter().zip(b) {
        assert!((x - y).abs() <= tol * (1.0 + y.abs()), "{a:?} vs {b:?}");
    }
}

fn ok(m: &Model) {
    let p = prism_ops::check::problems(m);
    assert!(p.is_empty(), "{p:?}");
}

fn models() -> Vec<Model> {
    vec![
        prism_tools::scenes::cube().model().clone(),
        // A box with a pocket: faces with holes.
        prism_tools::scenes::pocket().model().clone(),
    ]
}

/// Out and back in: the same faces (after merging), the same areas.
#[test]
fn every_format_round_trips() {
    for m in models() {
        for f in Format::ALL {
            let o = ExportOptions::for_format(f);
            let bytes = mesh::export(&m, None, &o);
            assert_eq!(
                bytes,
                mesh::export(&m, None, &o),
                "{f:?}: the same bytes twice"
            );
            let back = mesh::read(&bytes, f).unwrap_or_else(|e| panic!("{f:?}: {e}"));
            let scale = mesh::stated_unit(&bytes, f).unwrap_or(o.unit.metres());
            let model = mesh::build(&back, scale, o.y_up, true);
            ok(&model);
            // f32 formats (STL, GLB) round to about 1e-7.
            close(&areas(&model), &areas(&m), 1e-5);
            assert_eq!(model.face_count(), m.face_count(), "{f:?}");
        }
    }
}

#[test]
fn without_merging_triangles_stay_triangles() {
    let m = prism_tools::scenes::cube().model().clone();
    let o = ExportOptions::for_format(Format::Stl);
    let back = mesh::read(&mesh::export(&m, None, &o), Format::Stl).unwrap();
    assert_eq!(back.triangle_count(), 12);
    let model = mesh::build(&back, 1e-3, false, false);
    assert_eq!(model.face_count(), 12);
    ok(&model);
}

#[test]
fn hand_written_files_read() {
    let stl = b"solid t\nfacet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 1 0 0\nvertex 0 1 0\nendloop\nendfacet\nendsolid t\n";
    let m = mesh::read(stl, Format::Stl).unwrap();
    assert_eq!((m.positions.len(), m.polygons.len()), (3, 1));

    let obj = b"# a quad, a pentagon, negative indices\nv 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nf 1/1 2/2 3 4\nv 3 0 0\nv 4 0 0\nv 4.5 1 0\nv 3.5 2 0\nv 2.5 1 0\nf -5 -4 -3 -2 -1\n";
    let m = mesh::read(obj, Format::Obj).unwrap();
    assert_eq!(m.polygons, vec![vec![0, 1, 2, 3], vec![4, 5, 6, 7, 8]]);
    let model = mesh::build(&m, 1.0, false, true);
    assert_eq!(model.face_count(), 2);

    let ply = b"ply\nformat ascii 1.0\nelement vertex 4\nproperty float x\nproperty float y\nproperty float z\nelement face 1\nproperty list uchar int vertex_indices\nend_header\n0 0 0\n1 0 0\n1 1 0\n0 1 0\n4 0 1 2 3\n";
    let m = mesh::read(ply, Format::Ply).unwrap();
    assert_eq!(m.polygons, vec![vec![0, 1, 2, 3]]);
    assert_eq!(m.positions[2], DVec3::new(1.0, 1.0, 0.0));
}

#[test]
fn glb_applies_node_transforms() {
    // A unit triangle in a node moved by (10, 0, 0) and scaled by 2.
    let src = Mesh {
        positions: vec![DVec3::ZERO, DVec3::X, DVec3::Y],
        polygons: vec![vec![0, 1, 2]],
        ..Default::default()
    };
    let m = {
        let mut model = Model::new();
        let tri = mesh::build(&src, 1.0, false, false);
        model.append(&tri);
        model
    };
    let o = ExportOptions {
        format: Format::Glb,
        unit: LengthUnit::Metres,
        y_up: false,
        game_wheels: false,
    };
    let bytes = mesh::export(&m, None, &o);
    // Put a transform on the node.
    let json_len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    let mut doc: serde_json::Value = serde_json::from_slice(&bytes[20..20 + json_len]).unwrap();
    doc["nodes"][0]["translation"] = serde_json::json!([10.0, 0.0, 0.0]);
    doc["nodes"][0]["scale"] = serde_json::json!([2.0, 2.0, 2.0]);
    let mut js = serde_json::to_vec(&doc).unwrap();
    while !js.len().is_multiple_of(4) {
        js.push(b' ');
    }
    let bin = &bytes[20 + json_len..];
    let mut glb = Vec::new();
    let total = 20 + js.len() + bin.len();
    for w in [
        0x4654_6C67u32,
        2,
        total as u32,
        js.len() as u32,
        0x4E4F_534A,
    ] {
        glb.extend_from_slice(&w.to_le_bytes());
    }
    glb.extend_from_slice(&js);
    glb.extend_from_slice(bin);
    let back = mesh::read(&glb, Format::Glb).unwrap();
    let xs: Vec<f64> = back.positions.iter().map(|p| p.x).collect();
    assert!(xs.contains(&10.0) && xs.contains(&12.0), "{xs:?}");
}

#[test]
fn coplanar_triangles_merge_and_rings_get_holes() {
    // Two triangles of a square: one face.
    let sq = Mesh {
        positions: vec![
            DVec3::new(0.0, 0.0, 0.0),
            DVec3::new(1.0, 0.0, 0.0),
            DVec3::new(1.0, 1.0, 0.0),
            DVec3::new(0.0, 1.0, 0.0),
        ],
        polygons: vec![vec![0, 1, 2], vec![0, 2, 3]],
        ..Default::default()
    };
    let m = mesh::build(&sq, 1.0, false, true);
    assert_eq!(m.face_count(), 1);
    assert_eq!(m.edge_count(), 4, "the diagonal is gone");
    // A ring: a 3x3 square with the middle cell missing, as 8 quads.
    let mut ring = Mesh::default();
    for y in 0..4 {
        for x in 0..4 {
            ring.positions.push(DVec3::new(x as f64, y as f64, 0.0));
        }
    }
    for y in 0..3 {
        for x in 0..3 {
            if (x, y) == (1, 1) {
                continue;
            }
            let i = |x: u32, y: u32| y * 4 + x;
            ring.polygons
                .push(vec![i(x, y), i(x + 1, y), i(x + 1, y + 1), i(x, y + 1)]);
        }
    }
    let m = mesh::build(&ring, 1.0, false, true);
    assert_eq!(m.face_count(), 1);
    let f = m.faces().next().unwrap().1;
    assert_eq!(f.holes.len(), 1);
    close(&areas(&m), &[8.0], 1e-12);
    ok(&m);
    // A bend: two triangles not on one plane stay apart.
    let bend = Mesh {
        positions: vec![
            DVec3::new(0.0, 0.0, 0.0),
            DVec3::new(1.0, 0.0, 0.0),
            DVec3::new(0.0, 1.0, 0.0),
            DVec3::new(0.0, 0.0, 1.0),
        ],
        polygons: vec![vec![0, 1, 2], vec![1, 0, 3]],
        ..Default::default()
    };
    assert_eq!(mesh::build(&bend, 1.0, false, true).face_count(), 2);
}

#[test]
fn the_selection_exports_alone() {
    let m = prism_tools::scenes::cube().model().clone();
    let one: std::collections::BTreeSet<_> = m.faces().map(|(id, _)| id).take(1).collect();
    let o = ExportOptions::for_format(Format::Stl);
    let back = mesh::read(&mesh::export(&m, Some(&one), &o), Format::Stl).unwrap();
    assert_eq!(back.triangle_count(), 2);
}

#[test]
fn units_and_up_axis() {
    let m = prism_tools::scenes::cube().model().clone();
    let (lo, hi) = m.bbox().unwrap();
    let o = ExportOptions::for_format(Format::Obj);
    assert!(o.y_up);
    let back = mesh::read(&mesh::export(&m, None, &o), Format::Obj).unwrap();
    // In millimetres, Y up: the cube's height is along y.
    let size = back.size();
    assert!((size.y - (hi.z - lo.z) * 1000.0).abs() < 1e-6, "{size:?}");
    let model = mesh::build(&back, 1e-3, true, true);
    let (lo2, hi2) = model.bbox().unwrap();
    assert!(lo2.distance(lo) < 1e-9 && hi2.distance(hi) < 1e-9);
}

#[cfg(not(target_arch = "wasm32"))]
mod fuzz {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #![proptest_config(ProptestConfig { cases: 200, ..ProptestConfig::default() })]

        /// Damaged and cut-short files never panic.
        #[test]
        fn damaged_mesh_files_never_panic(
            which in 0usize..5,
            flips in prop::collection::vec((any::<prop::sample::Index>(), any::<u8>()), 0..6),
            cut in any::<prop::sample::Index>(),
        ) {
            let f = Format::ALL[which];
            let m = prism_tools::scenes::pocket().model().clone();
            let mut bytes = mesh::export(&m, None, &ExportOptions::for_format(f));
            for (i, x) in flips {
                let k = i.index(bytes.len());
                bytes[k] ^= x | 1;
            }
            let n = cut.index(bytes.len() + 1);
            if let Ok(mesh) = mesh::read(&bytes[..n], f) {
                let _ = mesh::build(&mesh, 1e-3, false, true);
            }
        }
    }
}

/// Prints how long the Large Scene takes out and back in (NOTES.md).
#[test]
#[ignore = "prints timings"]
fn large_scene_timing() {
    let m = prism_tools::scenes::large(50).model().clone();
    for f in Format::ALL {
        let o = ExportOptions::for_format(f);
        let t = std::time::Instant::now();
        let bytes = mesh::export(&m, None, &o);
        let out = t.elapsed();
        let t = std::time::Instant::now();
        let back = mesh::read(&bytes, f).unwrap();
        let model = mesh::build(
            &back,
            mesh::stated_unit(&bytes, f).unwrap_or(o.unit.metres()),
            o.y_up,
            true,
        );
        println!(
            "{:10} {:>8} KB  export {:>6.0} ms  import {:>6.0} ms  {} faces -> {}",
            f.name(),
            bytes.len() / 1024,
            out.as_secs_f64() * 1e3,
            t.elapsed().as_secs_f64() * 1e3,
            m.face_count(),
            model.face_count()
        );
    }
}

/// Curved faces export as triangles on their surface (Exact Curves 4a).
#[test]
fn cylinder_sides_export_as_triangles_on_the_surface() {
    let (r, h) = (1.5, 2.0);
    let m = prism_tools::scenes::cylinder(r, h);
    let sides: std::collections::BTreeSet<_> = m
        .faces()
        .filter(|(_, f)| f.is_curved())
        .map(|(id, _)| id)
        .collect();
    let o = ExportOptions {
        format: Format::Stl,
        unit: prism_math::LengthUnit::Metres,
        y_up: false,
        game_wheels: false,
    };
    let mesh = mesh::to_mesh(&m, Some(&sides), &o, false);
    let mut area = 0.0;
    for t in &mesh.polygons {
        let [a, b, c] = [0, 1, 2].map(|i| mesh.positions[t[i] as usize]);
        let n = (b - a).cross(c - a);
        // Facing out, away from the axis.
        let mid = (a + b + c) / 3.0;
        assert!(
            n.dot(mid.truncate().extend(0.0)) > 0.0,
            "faces out: {a} {b} {c} n={n}"
        );
        area += n.length() / 2.0;
        for p in [a, b, c] {
            assert!((p.truncate().length() - r).abs() < 1e-9, "on the surface");
        }
    }
    let exact = std::f64::consts::TAU * r * h;
    assert!((area - exact).abs() < exact * 1e-3, "{area} vs {exact}");
}

/// Spheres export as triangles on their surface, facing out (Exact Curves
/// 5b), covering it.
#[test]
fn spheres_export_as_triangles_on_the_surface() {
    let r = 1.5;
    let m = prism_tools::scenes::sphere(prism_math::DVec3::ZERO, r);
    let o = ExportOptions {
        format: Format::Stl,
        unit: prism_math::LengthUnit::Metres,
        y_up: false,
        game_wheels: false,
    };
    let mesh = mesh::to_mesh(&m, None, &o, false);
    let mut area = 0.0;
    for t in &mesh.polygons {
        let [a, b, c] = [0, 1, 2].map(|i| mesh.positions[t[i] as usize]);
        let n = (b - a).cross(c - a);
        area += n.length() / 2.0;
        for p in [a, b, c] {
            assert!((p.length() - r).abs() < 1e-9, "on the surface");
        }
    }
    let exact = 4.0 * std::f64::consts::PI * r * r;
    assert!((area - exact).abs() < exact * 1e-3, "{area} vs {exact}");
    // And it writes and reads back.
    let bytes = mesh::export(&m, None, &o);
    assert!(
        mesh::read(&bytes, Format::Stl)
            .expect("reads")
            .triangle_count()
            > 1000
    );
}

/// glTF carries materials (Basic Materials part 3): a textured cube out and
/// back in keeps its material's colour, image and size, every face painted,
/// and each face's texture placement.
#[test]
fn gltf_keeps_materials_and_texture_placement() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/acceptance/files/textured.prism"
    );
    let c = prism_file::read(&std::fs::read(path).expect("golden")).expect("opens");
    let asm = &c.assembly;
    let model = &asm.root().model;
    let o = ExportOptions::for_format(Format::Glb);
    let bytes = mesh::export_with(model, None, &o, Some(asm));
    let back = mesh::read(&bytes, Format::Glb).expect("reads");
    assert_eq!(back.materials.len(), 1);
    let (id, brick) = asm.materials().0.iter().next().expect("brick");
    let mm = &back.materials[0];
    assert_eq!(mm.name, brick.name);
    let t = mm.texture.as_ref().expect("its image");
    let image = asm.images().values().next().unwrap();
    assert_eq!(*t.bytes, *image.bytes, "the image as stored");
    assert_eq!(t.size, Some([0.4, 0.2]));
    assert_eq!(back.uvs.len(), back.positions.len());
    // In again: the same faces, painted, textures where they were.
    let (built, sizes) = mesh::build_painted(&back, 1.0, true, true);
    assert_eq!(sizes, vec![[0.4, 0.2]]);
    assert_eq!(
        built.face_count(),
        model.face_count(),
        "triangles merged back"
    );
    for (_, f) in built.faces() {
        assert_eq!(f.paint.front, Some(prism_topo::MaterialId(0)));
        let map = f.paint.uv.expect("placed");
        let p = built.loop_points(f, 0)[0];
        let (_, g) = model
            .faces()
            .find(|(_, g)| {
                g.plane().is_some_and(|q| {
                    q.distance(p).abs() < 1e-6 && q.normal.dot(f.plane().unwrap().normal) > 0.9
                })
            })
            .expect("the same face");
        assert_eq!(g.paint.front, Some(*id));
        let want = g.texture_map().unwrap();
        for q in built.loop_points(f, 0) {
            let (a, b) = (map.at(q), want.at(q));
            assert!(a.distance(b) < 1e-4, "{a} vs {b}");
        }
    }
    // Without materials nothing changes: one plain primitive.
    let plain = mesh::export(model, None, &o);
    let back = mesh::read(&plain, Format::Glb).unwrap();
    assert!(back.materials.is_empty() && back.uvs.is_empty());
}

fn textured_doc() -> prism_doc::Assembly {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/acceptance/files/textured.prism"
    );
    prism_file::read(&std::fs::read(path).expect("golden"))
        .expect("opens")
        .assembly
}

/// OBJ writes an .mtl and the images beside it, and reads them back
/// (Basic Materials part 3).
#[test]
fn obj_writes_and_reads_its_mtl_and_images() {
    let asm = textured_doc();
    let model = &asm.root().model;
    let o = ExportOptions::for_format(Format::Obj);
    let files = mesh::export_files(model, None, &o, Some(&asm), "My box");
    let names: Vec<&str> = files.iter().map(|f| f.0.as_str()).collect();
    assert_eq!(names, ["My box.obj", "My_box.mtl", "My_box_Brick.png"]);
    let obj = String::from_utf8_lossy(&files[0].1);
    assert!(obj.contains("mtllib My_box.mtl") && obj.contains("usemtl Brick"));
    assert!(obj.contains("\nvt "));
    let mtl = String::from_utf8_lossy(&files[1].1);
    assert!(mtl.contains("map_Kd My_box_Brick.png"), "{mtl}");
    let image = asm.images().values().next().unwrap();
    assert_eq!(files[2].1, *image.bytes);
    // Back in, the files found beside it.
    let mut m = mesh::read(&files[0].1, Format::Obj).expect("reads");
    let sibling = |n: &str| files.iter().find(|f| f.0 == n).map(|f| f.1.clone());
    mesh::obj_materials(&mut m, &files[0].1, &sibling);
    assert_eq!(m.materials.len(), 1);
    let mm = &m.materials[0];
    assert_eq!(mm.name, "Brick");
    assert_eq!(mm.texture.as_ref().and_then(|t| t.size), Some([0.4, 0.2]));
    let (_, brick) = asm.materials().0.iter().next().unwrap();
    for k in 0..3 {
        assert!(
            (mm.surface.base[k] - brick.surface().base[k]).abs() < 1e-3,
            "{:?}",
            mm.surface.base
        );
    }
    let (built, _) = mesh::build_painted(&m, o.unit.metres(), true, true);
    assert_eq!(built.face_count(), model.face_count());
    assert!(
        built
            .faces()
            .all(|(_, f)| f.paint.front.is_some() && f.paint.uv.is_some())
    );
    // Without the .mtl (the web), the material keeps its name only.
    let mut m = mesh::read(&files[0].1, Format::Obj).unwrap();
    mesh::obj_materials(&mut m, &files[0].1, &|_| None);
    assert_eq!(m.materials[0].name, "Brick");
    assert!(m.materials[0].texture.is_none());
}

/// 3MF carries colours as base materials; unpainted faces stay Default.
#[test]
fn three_mf_carries_colours() {
    let asm = textured_doc();
    let mut model = asm.root().model.clone();
    let first = model.faces().next().unwrap().0;
    model.edit_face(first, |f| f.paint = Default::default());
    let o = ExportOptions::for_format(Format::ThreeMf);
    let bytes = mesh::export_with(&model, None, &o, Some(&asm));
    let m = mesh::read(&bytes, Format::ThreeMf).expect("reads");
    assert_eq!(m.materials.len(), 1, "Default is not a material");
    assert_eq!(m.materials[0].name, "Brick");
    assert!(m.materials[0].texture.is_none(), "no textures in 3MF");
    let (built, _) = mesh::build_painted(&m, 1e-3, false, true);
    let painted = built
        .faces()
        .filter(|(_, f)| f.paint.front.is_some())
        .count();
    assert_eq!((built.face_count(), painted), (6, 5));
    // The colour, as near as 8 bits allow.
    let (_, brick) = asm.materials().0.iter().next().unwrap();
    let want = brick.surface().base;
    for (got, want) in m.materials[0].surface.base.iter().zip(want).take(3) {
        assert!((got - want).abs() < 0.01);
    }
}

/// Two triangles of a 1 m square whose shared corners are 5 µm apart
/// (as a file's rounding leaves them): they weld at the document's
/// tolerance (0.01 mm at Standard), not at a millionth of the mesh's size
/// as imports used to; a Fine document (0.001 mm) keeps them apart
/// (DECISIONS #42).
#[test]
fn a_mesh_welds_at_the_documents_tolerance() {
    let off = DVec3::new(5e-6, 0.0, 0.0);
    let m = Mesh {
        positions: vec![
            DVec3::ZERO,
            DVec3::new(1.0, 0.0, 0.0),
            DVec3::new(1.0, 1.0, 0.0),
            DVec3::ZERO + off,
            DVec3::new(1.0, 1.0, 0.0) + off,
            DVec3::new(0.0, 1.0, 0.0),
        ],
        polygons: vec![vec![0, 1, 2], vec![3, 4, 5]],
        ..Mesh::default()
    };
    let std = prism_math::Tol::default();
    let (welded, _) = mesh::build_painted_with(&m, 1.0, false, true, std);
    assert_eq!(welded.vertex_count(), 4, "welded at 0.01 mm");
    assert_eq!(welded.face_count(), 1, "and merged into one square");
    assert_eq!(welded.tol(), std);
    let fine = prism_math::Tol::new(prism_math::tol::FINE);
    let (apart, _) = mesh::build_painted_with(&m, 1.0, false, true, fine);
    assert_eq!(apart.vertex_count(), 6, "kept apart at 0.001 mm");
    // A mesh 100 km across cannot hold 0.01 mm: it welds at its own
    // precision, and says so.
    let big = mesh::weld_tolerance(&m, 1e5, false, std);
    assert!(big.dist > std.dist, "{big:?}");
    assert_eq!(mesh::weld_tolerance(&m, 1.0, false, std), std);
}

/// glTF carries glass, glow, clear coat and (as a normal map) bump, and
/// gives back all but the bump; OBJ carries glow (brief 69 part 2).
#[test]
fn gltf_carries_how_a_material_takes_light() {
    let asm = textured_doc();
    let (id, brick) = asm.materials().0.iter().next().unwrap();
    let model = &asm.root().model;
    let with = |set: &dyn Fn(&mut prism_doc::Material)| {
        let mut m = brick.clone();
        set(&mut m);
        let mut asm = asm.clone();
        asm.edit_material(*id, m.clone());
        (asm, m)
    };
    let plain = |m: &mut prism_doc::Material| {
        m.texture = None;
        let s = m.surface_mut();
        (s.glass, s.ior, s.coat, s.coat_roughness) = (0.75, 1.33, 0.5, 0.25);
        (s.film, s.film_shift) = (0.5, 0.5);
        s.glow = 8.0;
    };
    let lamp = |m: &mut prism_doc::Material| {
        let s = m.surface_mut();
        s.glow = 4.0;
        s.emission = Some([1.0, 0.5, 0.25]);
    };
    // A screen: it glows with its image. It has relief too.
    let screen = |m: &mut prism_doc::Material| {
        let s = m.surface_mut();
        (s.glow, s.bump) = (2.0, 0.5);
    };
    let sets: [&dyn Fn(&mut prism_doc::Material); 3] = [&plain, &lamp, &screen];
    for (k, set) in sets.into_iter().enumerate() {
        let (asm, m) = with(set);
        let o = ExportOptions::for_format(Format::Glb);
        let bytes = mesh::export_with(model, None, &o, Some(&asm));
        let back = mesh::read(&bytes, Format::Glb).expect("reads");
        let mut got = back.materials[0].surface;
        let want = m.surface();
        // An image shows as it is, so its colour is white in the file.
        got.base = want.base;
        got.bump = want.bump;
        assert_eq!(got, want, "material {k}");
        let text = String::from_utf8_lossy(&bytes);
        assert_eq!(text.contains("normalTexture"), k == 2);
        assert_eq!(text.contains("KHR_materials_transmission"), k == 0);
    }
    let (asm, _) = with(&lamp);
    let o = ExportOptions::for_format(Format::Obj);
    let files = mesh::export_files(model, None, &o, Some(&asm), "lamp");
    let mut m = mesh::read(&files[0].1, Format::Obj).unwrap();
    let sibling = |n: &str| files.iter().find(|f| f.0 == n).map(|f| f.1.clone());
    mesh::obj_materials(&mut m, &files[0].1, &sibling);
    let s = m.materials[0].surface;
    assert_eq!((s.glow, s.emission), (4.0, Some([1.0, 0.5, 0.25])));
}

/// A Prism file keeps every setting and the bump image; a material that
/// uses none is written as before.
#[test]
fn a_file_keeps_how_a_material_takes_light() {
    let asm = textured_doc();
    let (id, brick) = asm.materials().0.iter().next().unwrap();
    let text = serde_json::to_string(brick).unwrap();
    for key in ["glow", "glass", "ior", "coat", "bump", "emission"] {
        assert!(!text.contains(key), "{key} in {text}");
    }
    let mut m = brick.clone();
    m.bump_image = m.texture.take();
    let s = m.surface_mut();
    (s.glass, s.ior, s.coat, s.bump) = (1.0, 1.33, 0.5, 0.3);
    (s.glow, s.emission) = (2.0, Some([1.0, 0.5, 0.0]));
    let mut asm = asm.clone();
    asm.edit_material(*id, m.clone());
    let text = serde_json::to_string(&m).unwrap();
    assert_eq!(
        serde_json::from_str::<prism_doc::Material>(&text).unwrap(),
        m
    );
    // The bump image counts as used.
    assert_eq!(asm.purge_counts(), (0, 0));
}
