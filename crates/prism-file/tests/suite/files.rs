//! The .prism file: exact round trips, reproducible bytes, versions and
//! damaged files (brief 08, "Tests").

use prism_doc::Command;
use prism_file::{CameraData, Contents, FileError, Journal, Settings, read, write};
use prism_math::{DQuat, DVec3, DisplayUnits, LengthUnit};
use prism_topo::{Guide, Model};

fn rich() -> Model {
    let mut d = prism_tools::scenes::pocket();
    // Rotated, so coordinates are not round numbers.
    let all = d.model().vertices().map(|(id, _)| id).collect();
    d.run(Command::Rotate {
        vertices: all,
        centre: DVec3::new(0.3, -0.7, 0.1),
        axis: DVec3::new(1.0, 2.0, 3.0),
        angle: 0.731,
    });
    d.run(Command::AddGuide {
        guide: Guide::Line {
            origin: DVec3::new(0.1, 0.2, 0.3),
            dir: DQuat::from_rotation_z(0.3) * DVec3::X,
        },
    });
    d.run(Command::AddGuide {
        guide: Guide::Point {
            at: DVec3::new(1.0 / 3.0, 2.0, 0.0),
        },
    });
    d.model().clone()
}

fn contents(model: Model) -> Contents {
    Contents {
        assembly: prism_doc::Assembly::with_model(model),
        settings: Settings {
            units: DisplayUnits {
                length: LengthUnit::FeetInches,
                decimals: 2,
            },
            camera: Some(CameraData {
                parallel: true,
                fov: Some(50.0),
                eye: [1.0 / 7.0, -8.0, 9.0],
                target: [0.0, 0.1, 0.2],
            }),
            ..Settings::default()
        },
    }
}

fn models() -> Vec<Model> {
    vec![
        Model::new(),
        prism_tools::scenes::cube().model().clone(),
        prism_tools::scenes::pocket().model().clone(),
        prism_tools::scenes::plate().model().clone(),
        prism_tools::scenes::large(8).model().clone(),
        rich(),
    ]
}

#[test]
fn round_trips_are_exact() {
    for m in models() {
        let c = contents(m);
        let back = read(&write(&c, "test")).expect("opens");
        // Bit for bit: the JSON form writes every f64 exactly.
        assert_eq!(back.model().to_json(), c.model().to_json());
        assert_eq!(back.model().counters(), c.model().counters());
        assert_eq!(back, c);
    }
}

/// Hidden edges and faces (Edit > Hide, geometry layout 10) come back
/// hidden.
#[test]
fn hidden_edges_and_faces_round_trip() {
    let mut m = rich();
    let e = m.edges().next().map(|(id, _)| id).expect("an edge");
    let f = m.faces().next().map(|(id, _)| id).expect("a face");
    m.set_edge_hidden(e, true);
    m.set_face_hidden(f, true);
    let c = contents(m);
    let back = read(&write(&c, "test")).expect("opens");
    assert!(back.model().edge(e).is_some_and(|x| x.hidden));
    assert!(back.model().face(f).is_some_and(|x| x.hidden));
    assert_eq!(back.model().edges().filter(|(_, x)| x.hidden).count(), 1);
    assert_eq!(back, c);
}

/// A turned face's texture frame and a curved face's texture placement
/// (View & Materials Polish part 5, geometry layout 11) come back.
#[test]
fn curved_texture_placement_round_trips() {
    let mut m = Model::new();
    prism_ops::add_circle(&mut m, DVec3::ZERO, DVec3::Z, 1.0);
    let disc = m.faces().next().map(|(id, _)| id).expect("a disc");
    let up = m.face(disc).unwrap().plane().unwrap().normal.z;
    prism_ops::push_pull(&mut m, disc, 2.0 * up, false);
    let sides: Vec<_> = m
        .faces()
        .filter(|(_, f)| f.is_curved())
        .map(|(id, _)| id)
        .collect();
    for f in &sides {
        m.edit_face(*f, |x| x.paint.front = Some(prism_topo::MaterialId(0)));
    }
    let all = m.vertices().map(|(id, _)| id).collect();
    prism_ops::transform::rotate(&mut m, &all, DVec3::ZERO, DVec3::Z, 0.7);
    let place = prism_math::DAffine2::from_angle_translation(0.3, prism_math::DVec2::new(0.1, 0.2));
    m.edit_face(sides[0], |x| x.paint.place = Some(place));
    let c = contents(m);
    let back = read(&write(&c, "test")).expect("opens");
    let paint = |c: &Contents, f| c.model().face(f).map(|x| x.paint);
    assert!(paint(&c, sides[0]).and_then(|p| p.uv).is_some(), "turned");
    for f in &sides {
        assert_eq!(paint(&back, *f), paint(&c, *f));
    }
    assert_eq!(paint(&back, sides[0]).and_then(|p| p.place), Some(place));
    assert_eq!(back, c);
}

#[test]
fn the_same_document_gives_the_same_bytes() {
    let c = contents(rich());
    assert_eq!(write(&c, "test"), write(&c.clone(), "test"));
}

#[test]
fn json_numbers_come_back_bit_for_bit() {
    let mut x: u64 = 0x9E37_79B9_7F4A_7C15;
    for _ in 0..20_000 {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        let f = f64::from_bits(x);
        if !f.is_finite() {
            continue;
        }
        let back: f64 = serde_json::from_str(&serde_json::to_string(&f).unwrap()).unwrap();
        assert_eq!(back.to_bits(), f.to_bits(), "{f:e}");
    }
}

#[test]
fn unknown_document_fields_survive() {
    let mut c = contents(Model::new());
    c.settings
        .extra
        .insert("future".into(), serde_json::json!({"a": [1, 2]}));
    let back = read(&write(&c, "test")).expect("opens");
    assert_eq!(back.settings.extra, c.settings.extra);
}

#[test]
fn a_newer_file_is_refused_and_an_older_one_migrates() {
    let c = contents(rich());
    let bytes = write(&c, "test");
    let mut raw = zip_entries(&bytes);
    let manifest = raw.iter_mut().find(|(n, _)| n == "manifest.json").unwrap();
    let mut v: serde_json::Value = serde_json::from_slice(&manifest.1).unwrap();
    v["schema"] = serde_json::json!(prism_file::SCHEMA + 1);
    manifest.1 = serde_json::to_vec(&v).unwrap();
    let newer = rezip(&raw);
    assert_eq!(
        read(&newer),
        Err(FileError::Newer {
            schema: prism_file::SCHEMA + 1
        })
    );
    let old = prism_file::schema_0_for_tests(c.model());
    let back = read(&old).expect("migrates");
    assert_eq!(back.model().to_json(), c.model().to_json());
    assert_eq!(back.settings, Settings::default());
}

#[test]
fn not_prism_files_and_damage_are_refused() {
    assert!(matches!(read(b""), Err(FileError::NotPrism(_))));
    assert!(matches!(read(b"hello"), Err(FileError::NotPrism(_))));
    let bytes = write(&contents(rich()), "test");
    for cut in [10, bytes.len() / 2, bytes.len() - 1] {
        assert!(read(&bytes[..cut]).is_err(), "cut at {cut}");
    }
    // A zip without our manifest.
    let other = rezip(&[("readme.txt".into(), b"hi".to_vec())]);
    assert!(matches!(read(&other), Err(FileError::NotPrism(_))));
    // Geometry whose face uses a missing edge.
    let mut raw = zip_entries(&bytes);
    let geo = raw
        .iter_mut()
        .find(|(n, _)| n == "geometry/model.bin")
        .unwrap();
    geo.1.truncate(geo.1.len() / 2);
    assert!(matches!(read(&rezip(&raw)), Err(FileError::Damaged(_))));
}

#[test]
fn the_recovery_journal_replays() {
    let base = prism_tools::scenes::cube().model().clone();
    let mut d = prism_doc::Document::with_model(base.clone());
    let cmds = [
        Command::Rect {
            x0: 2.0,
            y0: 2.0,
            x1: 3.0,
            y1: 3.5,
            z: 0.0,
        },
        Command::Segment {
            p: DVec3::new(2.0, 2.5, 0.0),
            q: DVec3::new(3.0, 2.7, 0.0),
        },
    ];
    for c in &cmds {
        d.run(c.clone());
    }
    let j = Journal {
        path: Some("C:/models/a.prism".into()),
        commands: d.log().cloned().collect(),
    };
    let back = Journal::from_json(&j.to_json()).expect("reads");
    assert_eq!(back, j);
    assert_eq!(
        back.restore(prism_doc::Assembly::with_model(base))
            .model()
            .to_json(),
        d.model().to_json()
    );
}

fn zip_entries(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
    use std::io::Read;
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    (0..z.len())
        .map(|i| {
            let mut f = z.by_index(i).unwrap();
            let mut d = Vec::new();
            f.read_to_end(&mut d).unwrap();
            (f.name().unwrap().into_owned(), d)
        })
        .collect()
}

fn rezip(files: &[(String, Vec<u8>)]) -> Vec<u8> {
    use std::io::Write;
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (n, d) in files {
        z.start_file(n.as_str(), zip::write::SimpleFileOptions::default())
            .unwrap();
        z.write_all(d).unwrap();
    }
    z.finish().unwrap().into_inner()
}

#[cfg(not(target_arch = "wasm32"))]
mod fuzz {
    use proptest::prelude::*;

    proptest! {
        #![proptest_config(ProptestConfig { cases: 300, ..ProptestConfig::default() })]

        /// Flipping bytes anywhere never panics: the file opens or is refused.
        #[test]
        fn damaged_bytes_never_panic(flips in prop::collection::vec((any::<prop::sample::Index>(), any::<u8>()), 1..8)) {
            let mut bytes = prism_file::write(&super::contents(super::rich()), "test");
            for (i, x) in flips {
                let k = i.index(bytes.len());
                bytes[k] ^= x | 1;
            }
            let _ = prism_file::read(&bytes);
        }
    }
}

#[test]
fn names_tags_hidden_and_locked_flags_round_trip() {
    use prism_doc::{Command, Document};
    let mut d = Document::new();
    d.run(Command::Rect {
        x0: 0.0,
        y0: 0.0,
        x1: 1.0,
        y1: 1.0,
        z: 0.0,
    });
    let m = d.model();
    let sel = prism_ops::Selection {
        edges: m.edges().map(|(id, _)| id).collect(),
        faces: m.faces().map(|(id, _)| id).collect(),
        ..Default::default()
    };
    let g = d.assembly().next_instance();
    d.run(Command::MakeGroup {
        selection: sel,
        instances: Default::default(),
    });
    d.run(Command::NameInstance {
        instance: g,
        name: "Plate".into(),
    });
    d.run(Command::AddTag {
        name: "Parts".into(),
    });
    d.run(Command::SetTag {
        instances: [g].into(),
        tag: Some(prism_doc::TagId(0)),
    });
    d.run(Command::SetTagVisible {
        tag: prism_doc::TagId(0),
        visible: false,
    });
    d.run(Command::SetHidden {
        instances: [g].into(),
        hidden: true,
    });
    // Locks too (schema 11).
    d.run(Command::SetLocked {
        instances: [g].into(),
        locked: true,
    });
    assert!(d.assembly().is_locked(g));
    let c = Contents {
        assembly: d.assembly().clone(),
        settings: Default::default(),
    };
    let bytes = prism_file::write(&c, "test");
    let back = prism_file::read(&bytes).expect("reads");
    assert_eq!(back.assembly, c.assembly);
    assert_eq!(prism_file::write(&back, "test"), bytes);
    // Shown in spite of its hidden tag (schema 21).
    d.run(Command::SetHidden {
        instances: [g].into(),
        hidden: false,
    });
    assert!(d.assembly().is_shown_anyway(g) && d.assembly().is_shown(g));
    let c = Contents {
        assembly: d.assembly().clone(),
        settings: Default::default(),
    };
    let back = prism_file::read(&prism_file::write(&c, "test")).expect("reads");
    assert!(back.assembly.is_shown_anyway(g) && back.assembly.is_shown(g));
    assert_eq!(back.assembly, c.assembly);
}

/// Section planes are saved and read back exactly, with the one that cuts
/// (schema 12); a file with none has no `sections.json`.
#[test]
fn section_planes_round_trip() {
    let mut d = prism_tools::scenes::pocket();
    let plain = prism_file::write(
        &Contents {
            assembly: d.assembly().clone(),
            settings: Default::default(),
        },
        "test",
    );
    assert!(!String::from_utf8_lossy(&plain).contains("sections.json"));
    d.run(Command::AddSection {
        origin: DVec3::new(1.0 / 3.0, 0.5, 1.0),
        normal: DVec3::new(0.3, -0.2, 0.9),
    });
    d.run(Command::AddSection {
        origin: DVec3::new(0.0, 0.0, 2.0),
        normal: DVec3::Z,
    });
    let first = d.assembly().sections().0.keys().next().copied().unwrap();
    d.run(Command::RenameSection {
        id: first,
        name: "Floor plan".into(),
    });
    let c = Contents {
        assembly: d.assembly().clone(),
        settings: Default::default(),
    };
    let bytes = write(&c, "test");
    let back = read(&bytes).expect("reads");
    assert_eq!(back.assembly, c.assembly);
    assert_eq!(back.assembly.sections().0.len(), 2);
    assert_eq!(
        back.assembly.active_section().map(|(id, _)| id),
        c.assembly.active_section().map(|(id, _)| id)
    );
    assert_eq!(write(&back, "test"), bytes);
    // A new plane after reading gets a fresh id.
    let mut d2 = prism_doc::Document::with_assembly(back.assembly);
    d2.run(Command::AddSection {
        origin: DVec3::ZERO,
        normal: DVec3::X,
    });
    assert_eq!(d2.assembly().sections().0.len(), 3);
}

/// Construction planes are saved and read back exactly (schema 14); a file
/// with none has no `planes.json`.
#[test]
fn construction_planes_round_trip() {
    let mut d = prism_tools::scenes::pocket();
    let plain = write(
        &Contents {
            assembly: d.assembly().clone(),
            settings: Default::default(),
        },
        "test",
    );
    assert!(!String::from_utf8_lossy(&plain).contains("planes.json"));
    d.run(Command::AddWorkPlane {
        origin: DVec3::new(1.0 / 3.0, 0.5, 1.0),
        normal: DVec3::new(0.3, -0.2, 0.9),
    });
    d.run(Command::AddWorkPlane {
        origin: DVec3::new(0.0, 0.0, 2.0),
        normal: DVec3::Z,
    });
    let first = d.assembly().work_planes().0.keys().next().copied().unwrap();
    d.run(Command::RenameWorkPlane {
        id: first,
        name: "Wall".into(),
    });
    let c = Contents {
        assembly: d.assembly().clone(),
        settings: Default::default(),
    };
    let bytes = write(&c, "test");
    let back = read(&bytes).expect("reads");
    assert_eq!(back.assembly, c.assembly);
    assert_eq!(back.assembly.work_planes().0.len(), 2);
    assert_eq!(
        back.assembly.active_work_plane().map(|(id, _)| id),
        c.assembly.active_work_plane().map(|(id, _)| id)
    );
    assert_eq!(write(&back, "test"), bytes);
    let mut d2 = prism_doc::Document::with_assembly(back.assembly);
    d2.run(Command::AddWorkPlane {
        origin: DVec3::ZERO,
        normal: DVec3::X,
    });
    assert_eq!(d2.assembly().work_planes().0.len(), 3);
}

/// Dimensions are saved and read back exactly (schema 13); a file with
/// none has no `dimensions.json`.
#[test]
fn dimensions_round_trip() {
    let mut d = prism_tools::scenes::pocket();
    let plain = write(
        &Contents {
            assembly: d.assembly().clone(),
            settings: Default::default(),
        },
        "test",
    );
    assert!(!String::from_utf8_lossy(&plain).contains("dimensions.json"));
    d.run(Command::AddDimension {
        a: DVec3::new(0.1, 1.0 / 3.0, 0.0),
        b: DVec3::new(4.0, 0.7, 2.0),
        offset: DVec3::new(0.0, -0.5, 1.0 / 7.0),
    });
    d.run(Command::AddDimension {
        a: DVec3::ZERO,
        b: DVec3::X,
        offset: DVec3::Z,
    });
    let c = Contents {
        assembly: d.assembly().clone(),
        settings: Default::default(),
    };
    let bytes = write(&c, "test");
    let back = read(&bytes).expect("reads");
    assert_eq!(back.assembly, c.assembly);
    assert_eq!(back.assembly.dimensions().0.len(), 2);
    assert_eq!(write(&back, "test"), bytes);
    let mut d2 = prism_doc::Document::with_assembly(back.assembly);
    d2.run(Command::AddDimension {
        a: DVec3::ZERO,
        b: DVec3::Y,
        offset: DVec3::Z,
    });
    assert_eq!(d2.assembly().dimensions().0.len(), 3);
}

/// A box, made into its own group at `at`. Returns its instance id.
fn boxed_group(d: &mut prism_doc::Document, at: DVec3) -> prism_doc::InstanceId {
    d.run(Command::Rect {
        x0: at.x,
        y0: at.y,
        x1: at.x + 1.0,
        y1: at.y + 1.0,
        z: at.z,
    });
    let f = prism_ops::face_at(d.model(), at + DVec3::new(0.5, 0.5, 0.0)).expect("base");
    let up = d.model().face(f).expect("face").plane().unwrap().normal.z > 0.0;
    d.run(Command::PushPull {
        face: f,
        distance: if up { 1.0 } else { -1.0 },
        new_loop: false,
    });
    let id = d.assembly().next_instance();
    assert!(d.run(Command::MakeGroup {
        selection: prism_ops::Selection {
            edges: d.model().edges().map(|(id, _)| id).collect(),
            faces: d.model().faces().map(|(id, _)| id).collect(),
            ..Default::default()
        },
        instances: Default::default(),
    }));
    id
}

/// Tolerance modifiers and edited profiles are saved and read back
/// exactly (schema 24); a file with neither has no `fits.json`.
#[test]
fn fits_round_trip() {
    let mut d = prism_doc::Document::new();
    let a = boxed_group(&mut d, DVec3::ZERO);
    let plain = write(
        &Contents {
            assembly: d.assembly().clone(),
            settings: Default::default(),
        },
        "test",
    );
    assert!(!String::from_utf8_lossy(&plain).contains("fits.json"));
    d.run(Command::SetFit {
        instances: [a].into(),
        fit: Some(prism_doc::Fit {
            kind: prism_doc::FitKind::Press,
            profile: 1,
        }),
    });
    let mut p = d.assembly().profiles()[0].clone();
    p.kerf = 0.0002;
    d.run(Command::SetProfile {
        index: 0,
        profile: p,
    });
    let c = Contents {
        assembly: d.assembly().clone(),
        settings: Default::default(),
    };
    let bytes = write(&c, "test");
    let back = read(&bytes).expect("reads");
    assert_eq!(back.assembly, c.assembly);
    assert_eq!(back.assembly.fit(a).unwrap().profile, 1);
    assert_eq!(back.assembly.profiles()[0].kerf, 0.0002);
    assert_eq!(write(&back, "test"), bytes);
    // A face's modifier, a Dog-bone, and a minimum feature (schema 25).
    let def = d.assembly().find_instance(a).unwrap().1.def;
    let face = d
        .assembly()
        .def(def)
        .unwrap()
        .model
        .faces()
        .next()
        .unwrap()
        .0;
    d.run(Command::SetFaceFit {
        def,
        faces: [face].into(),
        fit: Some(prism_doc::Fit {
            kind: prism_doc::FitKind::Clearance,
            profile: 2,
        }),
    });
    d.run(Command::SetFit {
        instances: [a].into(),
        fit: Some(prism_doc::Fit {
            kind: prism_doc::FitKind::DogBone,
            profile: 1,
        }),
    });
    let c = Contents {
        assembly: d.assembly().clone(),
        settings: Default::default(),
    };
    let back = read(&write(&c, "test")).expect("reads");
    assert_eq!(back.assembly, c.assembly);
    assert_eq!(back.assembly.face_fit(def, face).unwrap().profile, 2);
    assert_eq!(back.assembly.profiles()[1].min_feature, 0.003_175);
}

/// Joints are saved and read back exactly (schema 19); a file with none
/// has no `joints.json`.
#[test]
fn joints_round_trip() {
    let mut d = prism_doc::Document::new();
    let a = boxed_group(&mut d, DVec3::ZERO);
    let b = boxed_group(&mut d, DVec3::new(2.0, 0.0, 0.0));
    let plain = write(
        &Contents {
            assembly: d.assembly().clone(),
            settings: Default::default(),
        },
        "test",
    );
    assert!(!String::from_utf8_lossy(&plain).contains("joints.json"));
    d.run(Command::AddJoint {
        kind: prism_doc::JointKind::Hinge,
        a,
        b,
        origin: DVec3::new(1.0, 1.0 / 3.0, 0.0),
        dir: DVec3::new(0.0, 1.0, 0.0),
    });
    let id = *d.assembly().joints().0.keys().next().unwrap();
    d.run(Command::SetJointBound {
        id,
        max: true,
        value: Some(90.0),
    });
    d.run(Command::SetJointStopped { id, stopped: true });
    let c = Contents {
        assembly: d.assembly().clone(),
        settings: Default::default(),
    };
    let bytes = write(&c, "test");
    let back = read(&bytes).expect("reads");
    assert_eq!(back.assembly, c.assembly);
    assert_eq!(back.assembly.joints().0.len(), 1);
    let j = back.assembly.joint(id).expect("kept");
    assert_eq!(j.max, Some(90.0));
    assert_eq!(j.min, None);
    assert!(j.stopped);
    assert_eq!(write(&back, "test"), bytes);
    // A new joint after reading gets a fresh id.
    let mut d2 = prism_doc::Document::with_assembly(back.assembly);
    d2.run(Command::AddJoint {
        kind: prism_doc::JointKind::Slide,
        a,
        b,
        origin: DVec3::ZERO,
        dir: DVec3::X,
    });
    assert_eq!(d2.assembly().joints().0.len(), 2);
    // Ball and Fixed (schema 23), a Ball's cone kept exactly.
    for kind in [prism_doc::JointKind::Ball, prism_doc::JointKind::Fixed] {
        d2.run(Command::AddJoint {
            kind,
            a,
            b,
            origin: DVec3::new(0.25, 0.5, 0.75),
            dir: DVec3::new(0.0, 0.6, 0.8),
        });
    }
    let ball = *d2.assembly().joints().0.keys().nth(2).unwrap();
    d2.run(Command::SetJointBound {
        id: ball,
        max: true,
        value: Some(0.7),
    });
    let c = Contents {
        assembly: d2.assembly().clone(),
        settings: Default::default(),
    };
    let back = read(&write(&c, "test")).expect("reads");
    assert_eq!(back.assembly, c.assembly);
    assert_eq!(back.assembly.joint(ball).unwrap().max, Some(0.7));
    // GLB carries them for game engines, like a Hinge or Slide.
    let opts = prism_file::mesh::ExportOptions {
        unit: prism_math::LengthUnit::Metres,
        ..prism_file::mesh::ExportOptions::for_format(prism_file::mesh::Format::Glb)
    };
    let s = prism_file::mesh::structured(&back.assembly, &opts, "Joints", true);
    // All four are on the first part's node: the first as `joint`, all
    // of them in `joints`.
    let p = s
        .nodes
        .iter()
        .filter_map(|n| n.extras.as_ref())
        .map(|e| &e["prism"])
        .find(|p| !p["joints"].is_null())
        .expect("a node with its joints");
    assert_eq!(p["joint"]["kind"], "hinge");
    let kinds: Vec<&str> = p["joints"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|j| j["kind"].as_str())
        .collect();
    assert_eq!(kinds, ["hinge", "slide", "ball", "fixed"]);
}

/// Curved faces are saved and read back exactly (Exact Curves 4a).
#[test]
fn cylinders_round_trip_exactly() {
    let m = prism_tools::scenes::cylinder(1.25, 0.5);
    let c = Contents::with_model(m.clone(), Settings::default());
    let back = read(&write(&c, "test")).expect("opens");
    assert_eq!(back.model().to_json(), m.to_json());
    assert_eq!(
        back.model().faces().filter(|(_, f)| f.is_curved()).count(),
        2
    );
}

/// Soft and smooth edges are kept (Exact Curves 4c).
#[test]
fn soft_edges_round_trip() {
    let mut m = Model::new();
    prism_ops::add_circle(&mut m, DVec3::ZERO, DVec3::Z, 1.0);
    let f = m.faces().next().map(|(id, _)| id).expect("a disc");
    prism_ops::push_pull(&mut m, f, 1.0, false);
    assert_eq!(m.edges().filter(|(_, e)| e.soft && e.smooth).count(), 2);
    let c = Contents::with_model(m.clone(), Settings::default());
    let back = read(&write(&c, "test")).expect("opens");
    assert_eq!(back.model().to_json(), m.to_json());
}

/// A dimension's attached ends are saved and read back (inside the same
/// schema: `dimensions.json` gains an optional field).
#[test]
fn dimension_anchors_round_trip() {
    use prism_doc::{Anchor, DimId};
    let mut d = prism_tools::scenes::pocket();
    let v = d.model().vertices().next().map(|(id, _)| id).unwrap();
    let p = d.model().vertex(v);
    d.run(Command::Batch {
        commands: vec![
            Command::AddDimension {
                a: p,
                b: p + DVec3::X,
                offset: DVec3::Z,
            },
            Command::AnchorDimension {
                id: DimId(0),
                a: Some(Anchor {
                    path: Vec::new(),
                    vertex: v,
                }),
                b: None,
            },
        ],
    });
    let c = Contents {
        assembly: d.assembly().clone(),
        settings: Default::default(),
    };
    let bytes = write(&c, "test");
    let back = read(&bytes).expect("reads");
    assert_eq!(back.assembly, c.assembly);
    assert_eq!(back.assembly.dim_anchors().len(), 1);
    assert_eq!(write(&back, "test"), bytes);
}

/// Live features are saved with their base and read back exactly (schema 15).
#[test]
fn live_features_round_trip() {
    use prism_doc::{Command, Document};
    let mut d = Document::new();
    d.run(Command::Rect {
        x0: 0.0,
        y0: 0.0,
        x1: 2.0,
        y1: 2.0,
        z: 0.0,
    });
    let f = d.model().faces().next().unwrap().0;
    let up = d.model().face(f).unwrap().plane().unwrap().normal.z;
    d.run(Command::PushPull {
        face: f,
        distance: 2.0 * up,
        new_loop: false,
    });
    let m = d.model();
    let sel = prism_ops::Selection {
        vertices: m.vertices().map(|(id, _)| id).collect(),
        edges: m.edges().map(|(id, _)| id).collect(),
        faces: m.faces().map(|(id, _)| id).collect(),
        ..Default::default()
    };
    let g = d.assembly().next_instance();
    d.run(Command::MakeGroup {
        selection: sel,
        instances: Default::default(),
    });
    let def = d.assembly().find_instance(g).unwrap().1.def;
    let edge = d
        .assembly()
        .def(def)
        .unwrap()
        .model
        .edges()
        .next()
        .unwrap()
        .0;
    assert!(d.run_in(
        &[g],
        Command::RoundEdges {
            edges: [edge].into(),
            size: 0.25,
            fillet: true,
        }
    ));
    assert!(d.assembly().def(def).unwrap().stack.is_some());
    let c = Contents {
        assembly: d.assembly().clone(),
        settings: Default::default(),
    };
    let bytes = prism_file::write(&c, "test");
    let back = prism_file::read(&bytes).expect("reads");
    assert_eq!(back.assembly, c.assembly);
    assert!(back.assembly.def(def).unwrap().stack.is_some());
    assert_eq!(prism_file::write(&back, "test"), bytes);
}

/// Live features on loose geometry (the root) are saved too.
#[test]
fn live_features_on_loose_geometry_round_trip() {
    use prism_doc::{Command, Document};
    let mut d = Document::new();
    d.run(Command::Rect {
        x0: 0.0,
        y0: 0.0,
        x1: 2.0,
        y1: 2.0,
        z: 0.0,
    });
    let f = d.model().faces().next().unwrap().0;
    let up = d.model().face(f).unwrap().plane().unwrap().normal.z;
    d.run(Command::PushPull {
        face: f,
        distance: 2.0 * up,
        new_loop: false,
    });
    let edge = d
        .model()
        .edges()
        .find(|(_, e)| (d.model().vertex(e.a).z - d.model().vertex(e.b).z).abs() > 1.0)
        .unwrap()
        .0;
    assert!(d.run(Command::RoundEdges {
        edges: [edge].into(),
        size: 0.25,
        fillet: true,
    }));
    assert!(d.assembly().root().stack.is_some());
    let c = Contents {
        assembly: d.assembly().clone(),
        settings: Default::default(),
    };
    let bytes = prism_file::write(&c, "test");
    let back = prism_file::read(&bytes).expect("reads");
    assert_eq!(back.assembly, c.assembly);
    assert!(
        back.assembly.root().stack.is_some(),
        "still live after saving"
    );
    assert_eq!(prism_file::write(&back, "test"), bytes);
}

/// A live boolean is saved with its tool and read back exactly (schema 16).
#[test]
fn live_booleans_round_trip() {
    use prism_doc::{Command, Document, SolidOp};
    let mut d = Document::new();
    let group = |d: &mut Document, at: f64| {
        d.run(Command::Rect {
            x0: at,
            y0: at,
            x1: at + 2.0,
            y1: at + 2.0,
            z: 0.0,
        });
        let f = prism_ops::face_at(d.model(), DVec3::new(at + 1.0, at + 1.0, 0.0)).unwrap();
        let up = d.model().face(f).unwrap().plane().unwrap().normal.z;
        d.run(Command::PushPull {
            face: f,
            distance: 2.0 * up,
            new_loop: false,
        });
        let m = d.model();
        let sel = prism_ops::Selection {
            vertices: m.vertices().map(|(id, _)| id).collect(),
            edges: m.edges().map(|(id, _)| id).collect(),
            faces: m.faces().map(|(id, _)| id).collect(),
            ..Default::default()
        };
        let g = d.assembly().next_instance();
        assert!(d.run(Command::MakeGroup {
            selection: sel,
            instances: Default::default(),
        }));
        g
    };
    let a = group(&mut d, 0.0);
    let b = group(&mut d, 1.0);
    assert!(d.run(Command::Boolean {
        op: SolidOp::Subtract,
        first: a,
        second: b,
    }));
    let c = Contents {
        assembly: d.assembly().clone(),
        settings: Default::default(),
    };
    let bytes = prism_file::write(&c, "test");
    let back = prism_file::read(&bytes).expect("reads");
    assert_eq!(back.assembly, c.assembly);
    let def = back.assembly.root().instances.values().next().unwrap().def;
    let stack = back
        .assembly
        .def(def)
        .unwrap()
        .stack
        .as_ref()
        .expect("live");
    match &stack.features[0] {
        prism_doc::Feature::Boolean { tool, .. } => {
            assert!(tool.face_count() > 0, "the tool came back")
        }
        f => panic!("{f:?}"),
    }
    assert_eq!(prism_file::write(&back, "test"), bytes);
}

#[test]
fn live_shells_round_trip() {
    use prism_doc::{Command, Document};
    let mut d = Document::new();
    d.run(Command::Rect {
        x0: 0.0,
        y0: 0.0,
        x1: 2.0,
        y1: 2.0,
        z: 0.0,
    });
    let f = prism_ops::face_at(d.model(), DVec3::new(1.0, 1.0, 0.0)).unwrap();
    let up = d.model().face(f).unwrap().plane().unwrap().normal.z;
    d.run(Command::PushPull {
        face: f,
        distance: 2.0 * up,
        new_loop: false,
    });
    let top = prism_ops::face_at(d.model(), DVec3::new(1.0, 1.0, 2.0)).unwrap();
    let side = prism_ops::face_at(d.model(), DVec3::new(1.0, 0.0, 1.0)).unwrap();
    assert!(d.run(Command::Shell {
        faces: [side].into(),
        open: [top].into(),
        thickness: -0.1,
    }));
    assert!(d.assembly().root().stack.is_some(), "live");
    let c = Contents {
        assembly: d.assembly().clone(),
        settings: Default::default(),
    };
    let bytes = prism_file::write(&c, "test");
    let back = prism_file::read(&bytes).expect("reads");
    assert_eq!(back.assembly, c.assembly);
}

/// A component copied through the system clipboard's text and pasted back
/// into the document it came from places a new instance of the same
/// definition, not a renamed copy (Groups & Components 2, part B).
#[test]
fn a_component_pasted_through_the_clipboard_text_is_reused() {
    use prism_doc::{Command, Document, ROOT};
    let mut d = Document::new();
    d.run(Command::Rect {
        x0: 0.0,
        y0: 0.0,
        x1: 1.0,
        y1: 1.0,
        z: 0.0,
    });
    let m = d.model();
    let sel = prism_ops::Selection {
        edges: m.edges().map(|(id, _)| id).collect(),
        faces: m.faces().map(|(id, _)| id).collect(),
        ..Default::default()
    };
    let c = d.assembly().next_instance();
    d.run(Command::MakeComponent {
        selection: sel,
        instances: Default::default(),
        name: "Tile".into(),
    });
    let clip = d.assembly().clip(
        ROOT,
        &prism_math::DAffine3::IDENTITY,
        Model::new(),
        &[c].into(),
    );
    let text = prism_file::clip::to_text(&clip, "test");
    let back = prism_file::clip::from_text(&text).expect("a clip");
    let mut asm = d.assembly().clone();
    assert!(asm.paste(
        ROOT,
        &back,
        &prism_math::DAffine3::from_translation(DVec3::new(3.0, 0.0, 0.0))
    ));
    assert_eq!(asm.components().len(), 1, "the same definition");
    let defs: std::collections::BTreeSet<_> =
        asm.root().instances.values().map(|i| i.def).collect();
    assert_eq!(asm.root().instances.len(), 2);
    assert_eq!(defs.len(), 1);
}

/// A window glued to a wall, with the opening it cut, is saved and read
/// back exactly (schema 22), and still follows after reading.
#[test]
fn glue_and_openings_round_trip() {
    use prism_doc::Document;
    use prism_math::{DAffine3, DMat3};
    let (d, w) = super::golden::glued_window();
    let front = |d: &Document| {
        d.model()
            .faces()
            .find(|(_, f)| {
                f.plane()
                    .is_some_and(|p| p.normal.y < -0.9 && p.origin.y.abs() < 1e-9)
            })
            .map(|(id, _)| id)
            .unwrap()
    };
    let on = |x: f64| {
        DAffine3::from_mat3_translation(
            DMat3::from_cols(DVec3::X, DVec3::Z, -DVec3::Y),
            DVec3::new(x, 0.0, 1.0),
        )
    };
    assert!(d.assembly().opening(w).is_some());
    let c = Contents {
        assembly: d.assembly().clone(),
        settings: Default::default(),
    };
    let bytes = prism_file::write(&c, "test");
    let back = prism_file::read(&bytes).expect("reads");
    assert_eq!(back.assembly, c.assembly);
    assert_eq!(prism_file::write(&back, "test"), bytes);
    // After reading, sliding it still moves its hole.
    let mut d2 = Document::with_assembly(back.assembly);
    let f = front(&d2);
    assert!(d2.run(Command::Glue {
        instance: w,
        face: Some(f),
        at: on(2.0),
    }));
    let left = d2
        .assembly()
        .opening(w)
        .unwrap()
        .points
        .iter()
        .map(|p| p.x)
        .fold(f64::MAX, f64::min);
    assert!((left - 2.0).abs() < 1e-9);
    assert_eq!(d2.model().face(front(&d2)).unwrap().holes.len(), 1);
}

/// Lamps, the sky's settings and an HDR sky come back as they were (brief
/// 69 part 3).
#[test]
fn lamps_and_a_sky_round_trip() {
    use prism_doc::{Command, Environment, Image, Light, LightId};
    let mut d = prism_tools::scenes::cube();
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::from(image::Rgb32FImage::from_fn(16, 8, |x, _| {
        image::Rgb([x as f32 * 40.0, 1.0, 0.5])
    }))
    .write_to(&mut out, image::ImageFormat::Hdr)
    .expect("hdr");
    let sky = Image::read_sky(out.into_inner()).expect("a sky");
    let id = sky.id();
    let (at, target) = (DVec3::new(1.0, 2.0, 3.0), DVec3::ZERO);
    let mut commands = vec![Command::AddImage { image: sky }];
    for kind in ["Point", "Spot", "Area"] {
        let mut light = Light::new(kind, at, target);
        light.brightness = 2.5;
        commands.push(Command::AddLight { light });
    }
    commands.push(Command::SetEnvironment {
        environment: Environment {
            image: Some(id.clone()),
            turn: 1.5,
            shown: false,
            sky: 0.25,
            sun: 0.0,
        },
    });
    d.run(Command::Batch { commands });
    d.run(Command::DeleteLight { id: LightId(1) });
    d.run(Command::SetRender {
        settings: prism_doc::RenderSettings {
            samples: 2000,
            look: prism_doc::Look::Film,
            blur: 0.1,
            focus: Some(at),
            ..Default::default()
        },
    });
    let c = Contents {
        assembly: d.assembly().clone(),
        settings: Settings::default(),
    };
    let back = read(&write(&c, "test")).expect("reads").assembly;
    let was = d.assembly();
    assert_eq!(back.lights().0.len(), 2);
    assert_eq!(back.lights(), was.lights());
    assert_eq!(back.environment(), was.environment());
    assert_eq!(back.render(), was.render());
    assert_eq!(back.render().focus, Some(at));
    let level = |a: &prism_doc::Assembly| {
        let s = a.image(&id).expect("kept").sky().expect("light");
        (s.width, s.height, s.level)
    };
    assert_eq!(level(&back), level(was));
}
