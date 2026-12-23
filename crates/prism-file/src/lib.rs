//! The `.prism` file (PLAN 1.13): a document to bytes and back, exactly.
//!
//! A `.prism` file is a zip holding:
//! - `manifest.json`: the format, the schema version, the app that wrote it,
//!   the units and the list of entries;
//! - `document.json`: settings that are not geometry (units, camera). Fields
//!   this version does not know are kept and written back;
//! - `geometry/model.bin`: the root model (outside every group) in postcard,
//!   with its stable ids and id counters. Its layout is its own versioned
//!   struct here, not the in-memory `Model`, so the two can change
//!   separately;
//! - only when there are groups: `groups.json`, the definitions and the
//!   instances that place them, and `geometry/defs/<id>.bin`, each group's
//!   own model in the same layout (schema 2);
//! - only when there are materials: `materials.json` (schema 8), and each
//!   texture image as it was loaded, `images/<id>.png` or `.jpg`, named by
//!   its content (schema 9).
//!
//! Pure: no clock, no files, no randomness. The same document gives the
//! same bytes, because every zip entry has a fixed timestamp.

use std::collections::BTreeMap;
use std::io::{Cursor, Read, Write};

use prism_doc::{Assembly, DefId, Definition, Instance, InstanceId, ROOT};
use prism_math::DisplayUnits;
use prism_math::{DAffine3, DVec3};
use prism_topo::Model;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

pub mod clip;
pub mod drawing;
mod geometry;
pub mod library;
pub mod mesh;
mod migrate;
pub mod recording;
pub mod step;

#[doc(hidden)]
pub use migrate::schema_0_for_tests;
pub use migrate::{Raw, migrate};

/// The schema this version writes. Older schemas are migrated on open;
/// newer ones are refused. Schema 3: loops name their edges (geometry
/// layout 2). Schema 4: arcs and curve ids (geometry layout 3). Schema 5:
/// soft and smooth edges (geometry layout 4; cylinder faces too). Schema 6:
/// cone, sphere and torus faces (geometry layout 5). Schema 7: approximate
/// edges (geometry layout 6, DECISIONS #32). Schema 8: materials
/// (`materials.json`) and painted faces (geometry layout 7). Schema 9:
/// texture images (`images/`) and texture placement on faces (geometry
/// layout 8). Schema 10: NURBS curves and patches (geometry layout 9). Schema 11:
/// locked groups (`groups.json`). Schema 12: section planes (`sections.json`).
/// Schema 13: dimensions (`dimensions.json`). Schema 14: construction
/// planes (`planes.json`). Schema 16: a live boolean's tool is saved beside the base (`<id>.tool<k>.bin`). Schema 15: live features (`features` in
/// `groups.json`, the base in `geometry/defs/<id>.base.bin`). Schema 17: the
/// live shell. Schema 18: a live shell's rim styles (`rims`). Schema 19:
/// Hinge and Slide joints (`joints.json`). Schema 20: wheels (`wheel` in
/// `groups.json`). Schema 21: hidden edges and faces (geometry layout 10), and groups shown
/// in spite of a hidden tag (`shown_anyway` in `groups.json`). Schema 22:
/// glue. Schema 23: Ball and Fixed joints. Schema 24: tolerance modifiers
/// and profiles (`fits.json`). Schema 25: modifiers on faces, Kerf and
/// Dog-bone, a profile's minimum feature. Schema 26: curved faces' texture
/// placement (geometry layout 11).
pub const SCHEMA: u32 = 26;
/// The `format` field of every manifest.
pub const FORMAT: &str = "prism";
/// The file extension.
pub const EXTENSION: &str = "prism";

const MANIFEST: &str = "manifest.json";
const DOCUMENT: &str = "document.json";
const LIGHTS: &str = "lights.json";
/// The render settings (brief 69 part 5), if they are not the usual ones.
/// Older versions leave them out, like the lamps.
const RENDER: &str = "render.json";
const MODEL: &str = "geometry/model.bin";
const GROUPS: &str = "groups.json";
const MATERIALS: &str = "materials.json";
const SECTIONS: &str = "sections.json";
const DIMENSIONS: &str = "dimensions.json";
const PLANES: &str = "planes.json";
const JOINTS: &str = "joints.json";
const FITS: &str = "fits.json";

/// The document's construction planes (schema 14).
#[derive(Serialize, Deserialize)]
struct PlanesV1 {
    next: u32,
    /// The working plane, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    active: Option<u32>,
    planes: Vec<PlaneV1>,
}

#[derive(Serialize, Deserialize)]
struct PlaneV1 {
    id: u32,
    name: String,
    origin: [f64; 3],
    normal: [f64; 3],
}

/// The lamps, the sky image and how bright the sky is (brief 69 part 3).
/// An older Prism leaves the file out, as it does new material settings, so
/// there is no new schema.
#[derive(Serialize, Deserialize)]
struct LightsV1 {
    next: u32,
    lights: Vec<(u32, prism_doc::Light)>,
    #[serde(default)]
    environment: prism_doc::Environment,
}

/// The document's dimensions (schema 13).
#[derive(Serialize, Deserialize)]
struct DimensionsV1 {
    next: u32,
    dimensions: Vec<DimensionV1>,
}

#[derive(Serialize, Deserialize)]
struct DimensionV1 {
    id: u32,
    a: [f64; 3],
    b: [f64; 3],
    offset: [f64; 3],
    /// What the ends are attached to, if anything (kept in the same
    /// schema: older readers leave it out).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    anchors: Option<[Option<AnchorV1>; 2]>,
}

/// A vertex of the model in the group at `path`.
#[derive(Clone, Serialize, Deserialize)]
struct AnchorV1 {
    path: Vec<u32>,
    vertex: u32,
}

/// The document's section planes (schema 12).
#[derive(Serialize, Deserialize)]
struct SectionsV1 {
    next: u32,
    /// The plane that cuts, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    active: Option<u32>,
    sections: Vec<SectionV1>,
}

#[derive(Serialize, Deserialize)]
struct SectionV1 {
    id: u32,
    name: String,
    origin: [f64; 3],
    normal: [f64; 3],
}

/// The document's joints (schema 19; Ball and Fixed, schema 23).
#[derive(Serialize, Deserialize)]
struct JointsV1 {
    next: u32,
    joints: Vec<JointV1>,
}

#[derive(Serialize, Deserialize)]
struct JointV1 {
    id: u32,
    a: u32,
    b: u32,
    kind: prism_doc::JointKind,
    axis_origin: [f64; 3],
    axis_dir: [f64; 3],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    max: Option<f64>,
    #[serde(default, skip_serializing_if = "is_false")]
    stopped: bool,
    /// The second part in the first's frame when made (schema 23): the
    /// affine's 12 numbers, column by column.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    zero: Option<[f64; 12]>,
}

/// Tolerance modifiers and the document's own profiles (schema 24).
#[derive(Serialize, Deserialize)]
struct FitsV1 {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    fits: Vec<(u32, prism_doc::Fit)>,
    /// None: the starting three.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    profiles: Option<Vec<prism_doc::Profile>>,
    /// Modifiers on single faces (schema 25): (definition, face, modifier).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    faces: Vec<(u32, u32, prism_doc::Fit)>,
}

/// The document's materials (schema 8).
#[derive(Serialize, Deserialize)]
struct MaterialsV1 {
    next: u32,
    materials: Vec<(u32, prism_doc::Material)>,
    /// Groups and components painted as a whole: (instance, material).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    painted: Vec<(u32, u32)>,
}

fn image_path(i: &prism_doc::Image) -> String {
    format!("images/{}.{}", i.id().0, i.kind.extension())
}

fn def_path(id: u32) -> String {
    format!("geometry/defs/{id}.bin")
}

/// The geometry a definition's live features are applied to.
fn base_path(id: u32) -> String {
    format!("geometry/defs/{id}.base.bin")
}
/// The tool of a live boolean: the `k`th feature of a definition.
fn tool_path(id: u32, k: usize) -> String {
    format!("geometry/defs/{id}.tool{k}.bin")
}
/// The largest entry read (a damaged size field must not exhaust memory).
const MAX_ENTRY: u64 = 1 << 32;

/// Where the camera was.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CameraData {
    pub eye: [f64; 3],
    pub target: [f64; 3],
    /// Parallel projection, and the field of view in degrees (optional:
    /// files before Everyday Commands part 2 have neither).
    #[serde(default, skip_serializing_if = "is_false")]
    pub parallel: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fov: Option<f64>,
}

/// What a file holds besides the geometry.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default)]
    pub units: DisplayUnits,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera: Option<CameraData>,
    /// The document's tolerance in metres (DECISIONS #42), only as the
    /// file carries it: the document holds it (`Assembly::tol`). On save it
    /// is written from the document, and left out when it is the one
    /// [`precision_for`] would choose on reading; on reading it goes to the
    /// document and is cleared here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub precision: Option<f64>,
    /// Fields written by a newer version of Prism, kept as they were.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A document as a file holds it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Contents {
    /// The geometry: the root model and its groups.
    pub assembly: Assembly,
    pub settings: Settings,
}

impl Contents {
    /// A document with no groups.
    pub fn with_model(model: Model, settings: Settings) -> Contents {
        Contents {
            assembly: Assembly::with_model(model),
            settings,
        }
    }

    /// The root model: the geometry outside every group.
    pub fn model(&self) -> &Model {
        &self.assembly.root().model
    }
}

/// `groups.json`: the instance tree.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct GroupsV1 {
    next_def: u32,
    next_instance: u32,
    /// Every definition, the root (0) included, with what it places.
    defs: Vec<DefV1>,
    /// Tags (part 3; older files have none).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    tags: Vec<TagV1>,
    #[serde(default, skip_serializing_if = "is_zero")]
    next_tag: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct TagV1 {
    id: u32,
    name: String,
    visible: bool,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

fn is_false(b: &bool) -> bool {
    !*b
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct DefV1 {
    id: u32,
    /// Live features, in order (schema 15); their base is in
    /// `geometry/defs/<id>.base.bin`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    features: Vec<prism_doc::Feature>,
    /// A component's name; groups have none (part 1 files never do).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    /// The primitive the group was made as and still is (part 4).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    primitive: Option<prism_ops::primitives::Primitive>,
    /// What a wheel is made from (schema 20).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    wheel: Option<prism_doc::Wheel>,
    /// What a component glues to (schema 22).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    glue: Option<prism_doc::Glue>,
    #[serde(default)]
    instances: Vec<InstanceV1>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct InstanceV1 {
    id: u32,
    def: u32,
    /// The placement: the three columns of the matrix, then the move.
    transform: [f64; 12],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    /// The first tag (as older files wrote their one), and any more.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tag: Option<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    more_tags: Vec<u32>,
    #[serde(default, skip_serializing_if = "is_false")]
    hidden: bool,
    /// Shown in spite of a hidden tag (schema 21).
    #[serde(default, skip_serializing_if = "is_false")]
    shown_anyway: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    locked: bool,
    /// The face it is glued to, in the geometry it sits in (schema 22).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    glued: Option<u32>,
    /// The opening it cut there, if any.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    opening: Vec<[f64; 3]>,
}

/// Why a file could not be opened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileError {
    /// Not a `.prism` file at all.
    NotPrism(String),
    /// Written by a newer Prism.
    Newer { schema: u32 },
    /// A `.prism` file, but damaged.
    Damaged(String),
}

impl std::fmt::Display for FileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FileError::NotPrism(why) => write!(f, "this is not a Prism file ({why})"),
            FileError::Newer { schema } => write!(
                f,
                "this file was made by a newer version of Prism (file format {schema}; this version reads up to {SCHEMA}). Update Prism to open it"
            ),
            FileError::Damaged(why) => write!(f, "the file is damaged ({why})"),
        }
    }
}

impl std::error::Error for FileError {}

/// One entry of the manifest.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub path: String,
    pub kind: String,
    pub version: u32,
}

/// The manifest.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    pub format: String,
    pub schema: u32,
    pub app: String,
    pub units: String,
    pub entries: Vec<Entry>,
}

/// The `.prism` bytes for a document. `app` is the version of Prism
/// writing it.
pub fn write(c: &Contents, app: &str) -> Vec<u8> {
    let manifest = Manifest {
        format: FORMAT.to_owned(),
        schema: SCHEMA,
        app: app.to_owned(),
        units: c.settings.units.length.name().to_owned(),
        entries: vec![
            Entry {
                path: DOCUMENT.to_owned(),
                kind: "document".to_owned(),
                version: 1,
            },
            Entry {
                path: MODEL.to_owned(),
                kind: "geometry".to_owned(),
                version: geometry::VERSION,
            },
        ],
    };
    let mut manifest = manifest;
    // The document's tolerance goes with its settings, unless it is the
    // one reading the file would choose anyway (so a file at the default
    // saves as it always did).
    let tol = c.assembly.tol();
    let settings = Settings {
        precision: (tol != precision_for(&c.assembly)).then_some(tol.dist),
        ..c.settings.clone()
    };
    let mut files: Vec<(String, Vec<u8>)> = vec![
        (DOCUMENT.to_owned(), pretty(&settings)),
        (MODEL.to_owned(), geometry::encode(c.model())),
    ];
    let asm = &c.assembly;
    let (materials, next_material) = asm.materials();
    if !materials.is_empty() {
        manifest.entries.push(Entry {
            path: MATERIALS.to_owned(),
            kind: "materials".to_owned(),
            version: 1,
        });
        let m = MaterialsV1 {
            next: next_material,
            materials: materials.iter().map(|(id, m)| (id.0, m.clone())).collect(),
            painted: asm.painted().iter().map(|(i, m)| (i.0, m.0)).collect(),
        };
        files.push((MATERIALS.to_owned(), pretty(&m)));
    }
    let (sections, next_section) = asm.sections();
    if !sections.is_empty() {
        manifest.entries.push(Entry {
            path: SECTIONS.to_owned(),
            kind: "sections".to_owned(),
            version: 1,
        });
        let m = SectionsV1 {
            next: next_section,
            active: asm.active_section().map(|(id, _)| id.0),
            sections: sections
                .iter()
                .map(|(id, s)| SectionV1 {
                    id: id.0,
                    name: s.name.clone(),
                    origin: s.origin.to_array(),
                    normal: s.normal.to_array(),
                })
                .collect(),
        };
        files.push((SECTIONS.to_owned(), pretty(&m)));
    }
    let (planes, next_plane) = asm.work_planes();
    if !planes.is_empty() {
        manifest.entries.push(Entry {
            path: PLANES.to_owned(),
            kind: "planes".to_owned(),
            version: 1,
        });
        let m = PlanesV1 {
            next: next_plane,
            active: asm.active_work_plane().map(|(id, _)| id.0),
            planes: planes
                .iter()
                .map(|(id, p)| PlaneV1 {
                    id: id.0,
                    name: p.name.clone(),
                    origin: p.origin.to_array(),
                    normal: p.normal.to_array(),
                })
                .collect(),
        };
        files.push((PLANES.to_owned(), pretty(&m)));
    }
    let (lights, next_light) = asm.lights();
    if !lights.is_empty() || *asm.environment() != Default::default() {
        manifest.entries.push(Entry {
            path: LIGHTS.to_owned(),
            kind: "lights".to_owned(),
            version: 1,
        });
        let m = LightsV1 {
            next: next_light,
            lights: lights.iter().map(|(id, l)| (id.0, l.clone())).collect(),
            environment: asm.environment().clone(),
        };
        files.push((LIGHTS.to_owned(), pretty(&m)));
    }
    if *asm.render() != Default::default() {
        manifest.entries.push(Entry {
            path: RENDER.to_owned(),
            kind: "render".to_owned(),
            version: 1,
        });
        files.push((RENDER.to_owned(), pretty(asm.render())));
    }
    let (dims, next_dim) = asm.dimensions();
    if !dims.is_empty() {
        manifest.entries.push(Entry {
            path: DIMENSIONS.to_owned(),
            kind: "dimensions".to_owned(),
            version: 1,
        });
        let m = DimensionsV1 {
            next: next_dim,
            dimensions: dims
                .iter()
                .map(|(id, d)| DimensionV1 {
                    id: id.0,
                    a: d.a.to_array(),
                    b: d.b.to_array(),
                    offset: d.offset.to_array(),
                    anchors: asm.dim_anchors().get(id).map(|pair| {
                        pair.clone().map(|a| {
                            a.map(|a| AnchorV1 {
                                path: a.path.iter().map(|i| i.0).collect(),
                                vertex: a.vertex.0,
                            })
                        })
                    }),
                })
                .collect(),
        };
        files.push((DIMENSIONS.to_owned(), pretty(&m)));
    }
    let (joints, next_joint) = asm.joints();
    if !joints.is_empty() {
        manifest.entries.push(Entry {
            path: JOINTS.to_owned(),
            kind: "joints".to_owned(),
            version: 1,
        });
        let m = JointsV1 {
            next: next_joint,
            joints: joints
                .iter()
                .map(|(id, j)| JointV1 {
                    id: id.0,
                    a: j.a.0,
                    b: j.b.0,
                    kind: j.kind,
                    axis_origin: j.axis_origin.to_array(),
                    axis_dir: j.axis_dir.to_array(),
                    min: j.min,
                    max: j.max,
                    stopped: j.stopped,
                    zero: j.zero.map(|z| z.to_cols_array()),
                })
                .collect(),
        };
        files.push((JOINTS.to_owned(), pretty(&m)));
    }
    if !asm.fits().is_empty() || asm.own_profiles().is_some() || !asm.face_fits().is_empty() {
        manifest.entries.push(Entry {
            path: FITS.to_owned(),
            kind: "fits".to_owned(),
            version: 1,
        });
        let m = FitsV1 {
            fits: asm.fits().iter().map(|(i, f)| (i.0, *f)).collect(),
            profiles: asm.own_profiles().cloned(),
            faces: asm
                .face_fits()
                .iter()
                .flat_map(|(d, fs)| fs.iter().map(move |(f, x)| (d.0, f.0, *x)))
                .collect(),
        };
        files.push((FITS.to_owned(), pretty(&m)));
    }
    for image in asm.images().values() {
        let path = image_path(image);
        manifest.entries.push(Entry {
            path: path.clone(),
            // An older Prism cannot read these, and must not try.
            kind: if image.kind.is_light() {
                "sky"
            } else {
                "image"
            }
            .to_owned(),
            version: 1,
        });
        files.push((path, image.bytes.as_ref().clone()));
    }
    let (tags, next_tag) = asm.tags();
    if asm.defs().count() > 1
        || asm.has_instances()
        || !tags.is_empty()
        || asm.root().stack.is_some()
    {
        let (next_def, next_instance) = asm.counters();
        let attrs = asm.attributes();
        let groups = GroupsV1 {
            next_def,
            next_instance,
            defs: asm
                .defs()
                .map(|(id, d)| DefV1 {
                    id: id.0,
                    features: d.stack.as_ref().map_or(Vec::new(), |s| s.features.clone()),
                    name: d.name.clone(),
                    primitive: d.primitive,
                    wheel: d.wheel.clone(),
                    glue: d.glue,
                    instances: d
                        .instances
                        .iter()
                        .map(|(i, inst)| {
                            let a = attrs.get(i).cloned().unwrap_or_default();
                            InstanceV1 {
                                id: i.0,
                                def: inst.def.0,
                                transform: inst.transform.to_cols_array(),
                                name: a.name,
                                tag: a.tags.iter().next().map(|t| t.0),
                                more_tags: a.tags.iter().skip(1).map(|t| t.0).collect(),
                                hidden: a.hidden,
                                shown_anyway: a.shown_anyway,
                                locked: a.locked,
                                glued: asm.glued_to(*i).map(|f| f.0),
                                opening: asm
                                    .opening(*i)
                                    .map(|o| o.points.iter().map(|p| p.to_array()).collect())
                                    .unwrap_or_default(),
                            }
                        })
                        .collect(),
                })
                .collect(),
            tags: tags
                .iter()
                .map(|(id, t)| TagV1 {
                    id: id.0,
                    name: t.name.clone(),
                    visible: t.visible,
                })
                .collect(),
            next_tag,
        };
        files.push((GROUPS.to_owned(), pretty(&groups)));
        manifest.entries.push(Entry {
            path: GROUPS.to_owned(),
            kind: "groups".to_owned(),
            version: 1,
        });
        for (id, d) in asm.defs() {
            if id != ROOT {
                files.push((def_path(id.0), geometry::encode(&d.model)));
                manifest.entries.push(Entry {
                    path: def_path(id.0),
                    kind: "geometry".to_owned(),
                    version: geometry::VERSION,
                });
            }
            if let Some(stack) = &d.stack {
                files.push((base_path(id.0), geometry::encode(&stack.base)));
                manifest.entries.push(Entry {
                    path: base_path(id.0),
                    kind: "geometry".to_owned(),
                    version: geometry::VERSION,
                });
                for (k, f) in stack.features.iter().enumerate() {
                    if let prism_doc::Feature::Boolean { tool, .. } = f {
                        files.push((tool_path(id.0, k), geometry::encode(tool)));
                        manifest.entries.push(Entry {
                            path: tool_path(id.0, k),
                            kind: "geometry".to_owned(),
                            version: geometry::VERSION,
                        });
                    }
                }
            }
        }
    }
    // A fixed order, so the same document gives the same bytes.
    files.sort_by(|a, b| a.0.cmp(&b.0));
    let mut all: Vec<(&str, Vec<u8>)> = vec![(MANIFEST, pretty(&manifest))];
    all.extend(files.iter().map(|(p, b)| (p.as_str(), b.clone())));
    zip_files(&all)
}

/// Open `.prism` bytes.
pub fn read(bytes: &[u8]) -> Result<Contents, FileError> {
    let raw = unzip(bytes)?;
    let raw = migrate(raw)?;
    let doc = raw
        .files
        .get(DOCUMENT)
        .ok_or_else(|| FileError::Damaged(format!("no {DOCUMENT}")))?;
    let settings: Settings =
        serde_json::from_slice(doc).map_err(|e| FileError::Damaged(format!("{DOCUMENT}: {e}")))?;
    let version = raw
        .entry(MODEL)
        .map(|e| e.version)
        .ok_or_else(|| FileError::Damaged(format!("no {MODEL} in the manifest")))?;
    let bin = raw
        .files
        .get(MODEL)
        .ok_or_else(|| FileError::Damaged(format!("no {MODEL}")))?;
    let model = geometry::decode(bin, version)?;
    let mut assembly = match raw.files.get(GROUPS) {
        None => Assembly::with_model(model),
        Some(json) => read_groups(&raw, json, model)?,
    };
    // Images first: a texture naming one that is missing is dropped.
    let mut images = BTreeMap::new();
    let listed: Vec<Entry> = raw
        .manifest
        .get("entries")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|e| serde_json::from_value::<Entry>(e.clone()).ok())
        .filter(|e| e.kind == "image" || e.kind == "sky")
        .collect();
    for e in listed {
        let bytes = raw
            .files
            .get(&e.path)
            .ok_or_else(|| FileError::Damaged(format!("no {}", e.path)))?;
        let read = match e.kind.as_str() {
            "sky" => prism_doc::Image::read_sky,
            _ => prism_doc::Image::read,
        };
        let image =
            read(bytes.clone()).map_err(|why| FileError::Damaged(format!("{}: {why}", e.path)))?;
        images.insert(image.id(), image);
    }
    if let Some(json) = raw.files.get(MATERIALS) {
        let m: MaterialsV1 = serde_json::from_slice(json)
            .map_err(|e| FileError::Damaged(format!("{MATERIALS}: {e}")))?;
        assembly = assembly.with_materials(
            m.materials
                .into_iter()
                .map(|(id, x)| (prism_topo::MaterialId(id), x))
                .collect(),
            m.next,
            m.painted
                .into_iter()
                .map(|(i, x)| (InstanceId(i), prism_topo::MaterialId(x)))
                .collect(),
        );
    }
    let mut assembly = assembly.with_images(images);
    if let Some(json) = raw.files.get(SECTIONS) {
        let m: SectionsV1 = serde_json::from_slice(json)
            .map_err(|e| FileError::Damaged(format!("{SECTIONS}: {e}")))?;
        assembly = assembly.with_sections(
            m.sections
                .into_iter()
                .map(|s| {
                    (
                        prism_doc::SectionId(s.id),
                        prism_doc::Section {
                            name: s.name,
                            origin: prism_math::DVec3::from_array(s.origin),
                            normal: prism_math::DVec3::from_array(s.normal),
                        },
                    )
                })
                .collect(),
            m.next,
            m.active.map(prism_doc::SectionId),
        );
    }
    if let Some(json) = raw.files.get(PLANES) {
        let m: PlanesV1 = serde_json::from_slice(json)
            .map_err(|e| FileError::Damaged(format!("{PLANES}: {e}")))?;
        assembly = assembly.with_work_planes(
            m.planes
                .into_iter()
                .map(|p| {
                    (
                        prism_doc::WorkPlaneId(p.id),
                        prism_doc::WorkPlane {
                            name: p.name,
                            origin: prism_math::DVec3::from_array(p.origin),
                            normal: prism_math::DVec3::from_array(p.normal),
                        },
                    )
                })
                .collect(),
            m.next,
            m.active.map(prism_doc::WorkPlaneId),
        );
    }
    if let Some(json) = raw.files.get(LIGHTS) {
        let m: LightsV1 = serde_json::from_slice(json)
            .map_err(|e| FileError::Damaged(format!("{LIGHTS}: {e}")))?;
        assembly = assembly.with_lights(
            m.lights
                .into_iter()
                .map(|(id, l)| (prism_doc::LightId(id), l))
                .collect(),
            m.next,
            m.environment,
        );
    }
    if let Some(json) = raw.files.get(RENDER) {
        assembly.set_render(
            serde_json::from_slice(json)
                .map_err(|e| FileError::Damaged(format!("{RENDER}: {e}")))?,
        );
    }
    if let Some(json) = raw.files.get(DIMENSIONS) {
        let m: DimensionsV1 = serde_json::from_slice(json)
            .map_err(|e| FileError::Damaged(format!("{DIMENSIONS}: {e}")))?;
        let anchors: std::collections::BTreeMap<_, _> = m
            .dimensions
            .iter()
            .filter_map(|d| {
                let pair = d.anchors.clone()?.map(|a| {
                    a.map(|a| prism_doc::Anchor {
                        path: a.path.into_iter().map(prism_doc::InstanceId).collect(),
                        vertex: prism_topo::VertexId(a.vertex),
                    })
                });
                Some((prism_doc::DimId(d.id), pair))
            })
            .collect();
        assembly = assembly
            .with_dimensions(
                m.dimensions
                    .into_iter()
                    .map(|d| {
                        (
                            prism_doc::DimId(d.id),
                            prism_doc::Dimension {
                                a: prism_math::DVec3::from_array(d.a),
                                b: prism_math::DVec3::from_array(d.b),
                                offset: prism_math::DVec3::from_array(d.offset),
                            },
                        )
                    })
                    .collect(),
                m.next,
            )
            .with_dim_anchors(anchors);
    }
    if let Some(json) = raw.files.get(JOINTS) {
        let m: JointsV1 = serde_json::from_slice(json)
            .map_err(|e| FileError::Damaged(format!("{JOINTS}: {e}")))?;
        assembly = assembly.with_joints(
            m.joints
                .into_iter()
                .map(|j| {
                    (
                        prism_doc::JointId(j.id),
                        prism_doc::Joint {
                            a: InstanceId(j.a),
                            b: InstanceId(j.b),
                            axis_origin: prism_math::DVec3::from_array(j.axis_origin),
                            axis_dir: prism_math::DVec3::from_array(j.axis_dir),
                            kind: j.kind,
                            min: j.min,
                            max: j.max,
                            stopped: j.stopped,
                            zero: j.zero.map(|z| prism_math::DAffine3::from_cols_array(&z)),
                        },
                    )
                })
                .collect(),
            m.next,
        );
    }
    if let Some(json) = raw.files.get(FITS) {
        let m: FitsV1 =
            serde_json::from_slice(json).map_err(|e| FileError::Damaged(format!("{FITS}: {e}")))?;
        let mut faces: std::collections::BTreeMap<
            prism_doc::DefId,
            std::collections::BTreeMap<prism_topo::FaceId, prism_doc::Fit>,
        > = Default::default();
        for (d, f, x) in m.faces {
            faces
                .entry(prism_doc::DefId(d))
                .or_default()
                .insert(prism_topo::FaceId(f), x);
        }
        assembly = assembly
            .with_fits(
                m.fits
                    .into_iter()
                    .map(|(i, f)| (InstanceId(i), f))
                    .collect(),
                m.profiles,
            )
            .with_face_fits(faces);
    }
    // The document's tolerance: the file's own, or (none saved: the
    // default, or an older file) one its smallest details survive
    // (DECISIONS #42).
    let mut settings = settings;
    let tol = settings
        .precision
        .take()
        .map_or_else(|| precision_for(&assembly), prism_math::Tol::new);
    assembly.set_tol(tol);
    Ok(Contents { assembly, settings })
}

/// The tolerance for a document saved without one (DECISIONS #42): the
/// one it was made with, a millionth of its size (what every edit used
/// before the tolerance was fixed, so an older file behaves as it did),
/// made finer by tens while its shortest edge is under ten tolerances, so
/// nothing in it merges. Standard for a document with no geometry.
pub fn precision_for(assembly: &Assembly) -> prism_math::Tol {
    use prism_math::tol::{MIN, STANDARD};
    let mut extent: f64 = 0.0;
    let mut shortest = f64::INFINITY;
    for (_, d) in assembly.defs() {
        let m = &d.model;
        if let Some((lo, hi)) = m.bbox() {
            extent = extent.max((hi - lo).max_element());
        }
        for (_, e) in m.edges() {
            let l = m.vertex(e.a).distance(m.vertex(e.b));
            if l > 0.0 {
                shortest = shortest.min(l);
            }
        }
    }
    let mut t = if extent > 0.0 {
        prism_math::Tol::for_extent(extent).dist
    } else {
        STANDARD
    };
    while t > MIN && shortest < 10.0 * t {
        t /= 10.0;
    }
    prism_math::Tol::new(t)
}

/// The groups: `groups.json` and each definition's model.
fn read_groups(raw: &Raw, json: &[u8], root: Model) -> Result<Assembly, FileError> {
    let g: GroupsV1 =
        serde_json::from_slice(json).map_err(|e| FileError::Damaged(format!("{GROUPS}: {e}")))?;
    let mut defs = BTreeMap::new();
    let mut attrs = BTreeMap::new();
    let mut glued = Vec::new();
    let mut openings = Vec::new();
    let mut root = Some(root);
    for d in g.defs {
        let model = if d.id == ROOT.0 {
            root.take()
                .ok_or_else(|| FileError::Damaged("the root is listed twice".into()))?
        } else {
            let path = def_path(d.id);
            let version = raw
                .entry(&path)
                .map(|e| e.version)
                .ok_or_else(|| FileError::Damaged(format!("no {path} in the manifest")))?;
            let bin = raw
                .files
                .get(&path)
                .ok_or_else(|| FileError::Damaged(format!("no {path}")))?;
            geometry::decode(bin, version)?
        };
        let stack = if d.features.is_empty() {
            None
        } else {
            let path = base_path(d.id);
            let version = raw
                .entry(&path)
                .map(|e| e.version)
                .ok_or_else(|| FileError::Damaged(format!("no {path} in the manifest")))?;
            let bin = raw
                .files
                .get(&path)
                .ok_or_else(|| FileError::Damaged(format!("no {path}")))?;
            let mut features = d.features.clone();
            for (k, f) in features.iter_mut().enumerate() {
                if let prism_doc::Feature::Boolean { tool, .. } = f {
                    let path = tool_path(d.id, k);
                    let version = raw
                        .entry(&path)
                        .map(|e| e.version)
                        .ok_or_else(|| FileError::Damaged(format!("no {path} in the manifest")))?;
                    let bin = raw
                        .files
                        .get(&path)
                        .ok_or_else(|| FileError::Damaged(format!("no {path}")))?;
                    *tool = geometry::decode(bin, version)?;
                }
            }
            Some(prism_doc::Stack {
                base: geometry::decode(bin, version)?,
                features,
            })
        };
        for i in &d.instances {
            if let Some(f) = i.glued {
                glued.push((InstanceId(i.id), prism_topo::FaceId(f)));
            }
            if !i.opening.is_empty() {
                openings.push((
                    InstanceId(i.id),
                    i.opening.iter().map(|p| DVec3::from_array(*p)).collect(),
                ));
            }
            attrs.insert(
                InstanceId(i.id),
                prism_doc::Attributes {
                    hidden: i.hidden,
                    shown_anyway: i.shown_anyway,
                    locked: i.locked,
                    name: i.name.clone(),
                    tags: i
                        .tag
                        .into_iter()
                        .chain(i.more_tags.iter().copied())
                        .map(prism_doc::TagId)
                        .collect(),
                },
            );
        }
        let instances = d
            .instances
            .iter()
            .map(|i| {
                (
                    InstanceId(i.id),
                    Instance {
                        def: DefId(i.def),
                        transform: DAffine3::from_cols_array(&i.transform),
                    },
                )
            })
            .collect();
        if defs
            .insert(
                DefId(d.id),
                Definition {
                    model,
                    instances,
                    name: d.name,
                    stack,
                    primitive: d.primitive,
                    wheel: d.wheel,
                    glue: d.glue,
                },
            )
            .is_some()
        {
            return Err(FileError::Damaged(format!(
                "definition {} appears twice",
                d.id
            )));
        }
    }
    let tags = g
        .tags
        .into_iter()
        .map(|t| {
            (
                prism_doc::TagId(t.id),
                prism_doc::Tag {
                    name: t.name,
                    visible: t.visible,
                },
            )
        })
        .collect();
    Ok(Assembly::from_parts(defs, g.next_def, g.next_instance)
        .map_err(FileError::Damaged)?
        .with_attributes(tags, g.next_tag, attrs)
        .with_glue(glued, openings))
}

fn pretty<T: Serialize>(v: &T) -> Vec<u8> {
    let mut out = serde_json::to_vec_pretty(v).unwrap_or_default();
    out.push(b'\n');
    out
}

/// A zip of these files, deflated, with fixed timestamps and permissions.
pub(crate) fn zip_files(files: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .last_modified_time(zip::DateTime::default())
        // The same "made by" system everywhere (zip marks Windows files as
        // DOS otherwise), so the bytes do not depend on the platform.
        .system(zip::System::Unix)
        .unix_permissions(0o644);
    for (name, data) in files {
        // Writing to memory cannot fail.
        let _ = z.start_file(*name, opts);
        let _ = z.write_all(data);
    }
    z.finish().map(Cursor::into_inner).unwrap_or_default()
}

/// The files in a zip, and its manifest.
fn unzip(bytes: &[u8]) -> Result<Raw, FileError> {
    let files = unzip_any(bytes)?;
    let m = files
        .get(MANIFEST)
        .ok_or_else(|| FileError::NotPrism(format!("no {MANIFEST}")))?;
    let manifest: Value =
        serde_json::from_slice(m).map_err(|e| FileError::Damaged(format!("{MANIFEST}: {e}")))?;
    if manifest.get("format").and_then(Value::as_str) != Some(FORMAT) {
        return Err(FileError::NotPrism("the manifest is not Prism's".into()));
    }
    Ok(Raw { manifest, files })
}

/// The files in a zip, by name (each read up to [`MAX_ENTRY`]).
pub(crate) fn unzip_any(bytes: &[u8]) -> Result<BTreeMap<String, Vec<u8>>, FileError> {
    let mut z = zip::ZipArchive::new(Cursor::new(bytes))
        .map_err(|e| FileError::NotPrism(format!("not a zip: {e}")))?;
    let mut files = BTreeMap::new();
    for i in 0..z.len() {
        let mut f = z
            .by_index(i)
            .map_err(|e| FileError::Damaged(format!("entry {i}: {e}")))?;
        if f.is_dir() {
            continue;
        }
        let name = f
            .name()
            .map_err(|e| FileError::Damaged(format!("entry {i}'s name: {e}")))?
            .into_owned();
        let mut data = Vec::new();
        (&mut f)
            .take(MAX_ENTRY)
            .read_to_end(&mut data)
            .map_err(|e| FileError::Damaged(format!("{name}: {e}")))?;
        files.insert(name, data);
    }
    Ok(files)
}

/// The recovery journal: the commands run since the base model (the last
/// save or open), as JSON. The base model is kept beside it as a `.prism`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Journal {
    /// Where the document was saved, if it was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// The commands run since the base model, oldest first.
    #[serde(default)]
    pub commands: Vec<prism_doc::Command>,
}

impl Journal {
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    pub fn from_json(text: &str) -> Result<Journal, FileError> {
        serde_json::from_str(text).map_err(|e| FileError::Damaged(format!("journal: {e}")))
    }

    /// The document the journal brings back: the base geometry with the
    /// commands run on it again (an empty undo history before them).
    pub fn restore(&self, base: Assembly) -> prism_doc::Document {
        let mut d = prism_doc::Document::with_assembly(base);
        for c in &self.commands {
            d.run(c.clone());
        }
        d
    }
}
