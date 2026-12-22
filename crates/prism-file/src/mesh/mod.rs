//! Mesh formats (brief 09): STL, OBJ, 3MF, glTF (GLB) and PLY, in and out.
//!
//! Pure: bytes in, bytes out. Export turns faces into triangles with the
//! viewport's triangulator (or keeps a face as one polygon where the format
//! allows and it has no holes). Import reads triangles or polygons, then
//! [`build`] welds them and merges coplanar triangles back into faces.

use std::collections::BTreeSet;

use prism_math::{DVec2, DVec3, LengthUnit};
use prism_topo::{FaceId, Model};

use crate::FileError;

mod build;
pub mod gltf;
mod obj;
mod ply;
mod scene;
mod stl;
mod threemf;
pub mod wheel;

pub use build::{build, build_painted, build_painted_with, weld_tolerance};
pub use scene::{
    assembly_of, assembly_of_with, export_structured, has_structure, read_structured, structured,
};

/// Triangles or polygons, as indices into `positions`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mesh {
    pub positions: Vec<DVec3>,
    pub polygons: Vec<Vec<u32>>,
    /// Materials (Basic Materials part 3), and each polygon's (empty: none
    /// at all).
    pub materials: Vec<MeshMaterial>,
    pub polygon_materials: Vec<Option<u32>>,
    /// Each position's place on its material's texture, in copies of the
    /// image, v down from the image's top as glTF and OBJ have it (empty:
    /// none).
    pub uvs: Vec<DVec2>,
    /// Each position's smooth normal (empty: worked out from the faces by
    /// whoever reads it). glTF only.
    pub normals: Vec<DVec3>,
    /// Each position's tangent along u, and the bitangent's sign (glTF's
    /// TANGENT), for a normal map (empty: none).
    pub tangents: Vec<[f64; 4]>,
}

/// A material as mesh formats carry it.
#[derive(Clone, Debug, PartialEq)]
pub struct MeshMaterial {
    pub name: String,
    /// Its colour and how it takes light. `bump` counts only here, as the
    /// strength of `relief`.
    pub surface: prism_doc::Principled,
    /// The base colour image, as stored (PNG or JPEG bytes).
    pub texture: Option<MeshImage>,
    /// A tangent-space normal map (glTF's `normalTexture`, green up), PNG.
    pub normal_texture: Option<MeshImage>,
    /// Its bump. glTF gets it as a normal map.
    pub relief: Option<Relief>,
}

/// A bump image, the size of one copy, and how far white stands above
/// black (metres).
#[derive(Clone, Debug, PartialEq)]
pub struct Relief {
    pub image: prism_doc::Image,
    pub size: [f64; 2],
    pub depth: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MeshImage {
    pub kind: prism_doc::image::ImageKind,
    pub bytes: std::sync::Arc<Vec<u8>>,
    /// One copy's size in the model (metres), where known (Prism's own
    /// exports and OBJ's `-s`); else worked out from the coordinates.
    pub size: Option<[f64; 2]>,
}

impl MeshMaterial {
    /// A document material as a mesh material (its image looked up).
    pub fn of(m: &prism_doc::Material, asm: &prism_doc::Assembly) -> MeshMaterial {
        let texture = m.texture.as_ref().and_then(|t| {
            let i = asm.images().get(&t.image)?;
            Some(MeshImage {
                kind: i.kind,
                bytes: i.bytes.clone(),
                size: Some(t.size),
            })
        });
        MeshMaterial {
            name: m.name.clone(),
            surface: m.surface(),
            texture,
            normal_texture: None,
            relief: m.relief().and_then(|(i, depth)| {
                Some(Relief {
                    image: asm.image(i)?.clone(),
                    size: m.image_size()?,
                    depth,
                })
            }),
        }
    }

    /// One copy's size of its images, where known.
    pub fn image_size(&self) -> Option<[f64; 2]> {
        let own = self.texture.as_ref().and_then(|t| t.size);
        own.or(self.relief.as_ref().map(|r| r.size))
    }

    /// The document material it becomes, and its image (to add first).
    pub fn to_doc(&self, size: [f64; 2]) -> (prism_doc::Material, Option<prism_doc::Image>) {
        let mut m = prism_doc::Material::colour(&self.name, [255, 255, 255]);
        *m.surface_mut() = self.surface;
        let image = self
            .texture
            .as_ref()
            .and_then(|t| prism_doc::Image::read(t.bytes.to_vec()).ok());
        if let Some(i) = &image {
            m.texture = Some(prism_doc::Texture {
                image: i.id(),
                size,
            });
        }
        (m, image)
    }
}

impl Mesh {
    pub fn triangle_count(&self) -> usize {
        self.polygons
            .iter()
            .map(|p| p.len().saturating_sub(2))
            .sum()
    }

    /// The size of the bounding box, in file units.
    pub fn size(&self) -> DVec3 {
        let mut it = self.positions.iter();
        let Some(first) = it.next() else {
            return DVec3::ZERO;
        };
        let (lo, hi) = it.fold((*first, *first), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
        hi - lo
    }
}

/// A mesh file format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Stl,
    Obj,
    ThreeMf,
    Glb,
    Ply,
}

impl Format {
    pub const ALL: [Format; 5] = [
        Format::ThreeMf,
        Format::Stl,
        Format::Glb,
        Format::Obj,
        Format::Ply,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Format::Stl => "STL",
            Format::Obj => "OBJ",
            Format::ThreeMf => "3MF",
            Format::Glb => "glTF (GLB)",
            Format::Ply => "PLY",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Format::Stl => "stl",
            Format::Obj => "obj",
            Format::ThreeMf => "3mf",
            Format::Glb => "glb",
            Format::Ply => "ply",
        }
    }

    /// The format of a file name, by its extension (`.gltf` reads as glTF).
    pub fn of(name: &str) -> Option<Format> {
        let ext = name.rsplit('.').next()?.to_ascii_lowercase();
        Some(match ext.as_str() {
            "stl" => Format::Stl,
            "obj" => Format::Obj,
            "3mf" => Format::ThreeMf,
            "glb" | "gltf" => Format::Glb,
            "ply" => Format::Ply,
            _ => return None,
        })
    }

    /// The unit the format itself states, if it does (3MF: millimetres,
    /// glTF: metres). The others need asking.
    pub fn own_unit(self) -> Option<LengthUnit> {
        match self {
            Format::ThreeMf => Some(LengthUnit::Millimetres),
            Format::Glb => Some(LengthUnit::Metres),
            _ => None,
        }
    }

    /// The usual up axis: Y for glTF and OBJ, Z for the rest.
    pub fn y_up(self) -> bool {
        matches!(self, Format::Glb | Format::Obj)
    }
}

/// How to export.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ExportOptions {
    pub format: Format,
    /// The unit the file's numbers are in.
    pub unit: LengthUnit,
    /// Turn Prism's Z up into Y up.
    pub y_up: bool,
    /// Wheels as their game version: a low-poly tire with a normal map
    /// (GLB with structure only, brief 57 part 6).
    pub game_wheels: bool,
}

impl ExportOptions {
    pub fn for_format(format: Format) -> Self {
        Self {
            format,
            unit: format.own_unit().unwrap_or(LengthUnit::Millimetres),
            y_up: format.y_up(),
            game_wheels: false,
        }
    }
}

/// A model point in the file's frame and unit.
fn out(p: DVec3, o: &ExportOptions) -> DVec3 {
    let p = p / o.unit.metres();
    if o.y_up {
        DVec3::new(p.x, p.z, -p.y)
    } else {
        p
    }
}

/// A model direction (a normal) in the file's frame: turned as points
/// are, not scaled.
fn out_dir(n: DVec3, o: &ExportOptions) -> DVec3 {
    let n = n.normalize_or_zero();
    if o.y_up {
        DVec3::new(n.x, n.z, -n.y)
    } else {
        n
    }
}

/// A file point back in metres, Z up.
pub fn into_model(p: DVec3, metres_per_unit: f64, y_up: bool) -> DVec3 {
    let p = if y_up { DVec3::new(p.x, -p.z, p.y) } else { p };
    p * metres_per_unit
}

/// The faces of a model (or just `faces`) as a mesh in the file's frame.
/// With `polygons`, faces without holes stay whole.
pub fn to_mesh(
    m: &Model,
    faces: Option<&BTreeSet<FaceId>>,
    o: &ExportOptions,
    polygons: bool,
) -> Mesh {
    to_mesh_faces(m, faces, o, polygons).0
}

/// [`to_mesh`], with the face each polygon came from.
fn to_mesh_faces(
    m: &Model,
    faces: Option<&BTreeSet<FaceId>>,
    o: &ExportOptions,
    polygons: bool,
) -> (Mesh, Vec<FaceId>) {
    let mut mesh = Mesh::default();
    let mut index = std::collections::BTreeMap::new();
    let mut face_of: Vec<FaceId> = Vec::new();
    let mut last: Option<FaceId> = None;
    for (id, f) in m.faces() {
        if faces.is_some_and(|s| !s.contains(&id)) {
            continue;
        }
        if let Some(l) = last {
            face_of.resize(mesh.polygons.len(), l);
        }
        last = Some(id);
        let mut idx = |v: prism_topo::VertexId, mesh: &mut Mesh| -> u32 {
            *index.entry(v).or_insert_with(|| {
                mesh.positions.push(out(m.vertex(v), o));
                (mesh.positions.len() - 1) as u32
            })
        };
        if let prism_geom::Surface::Cylinder(c) = f.surface {
            // A curved face: its drawn points, triangulated unrolled flat.
            let loops: Vec<Vec<(DVec3, DVec2)>> =
                (0..=f.holes.len()).map(|k| m.unrolled(f, k)).collect();
            let flat = |l: &Vec<(DVec3, DVec2)>| l.iter().map(|x| x.1).collect::<Vec<_>>();
            let holes: Vec<Vec<DVec2>> = loops[1..].iter().map(flat).collect();
            let base = mesh.positions.len() as u32;
            mesh.positions
                .extend(loops.iter().flatten().map(|x| out(x.0, o)));
            for t in prism_view_tess::triangulate_unrolled(&flat(&loops[0]), &holes) {
                let mut tri = [t[0], t[1], t[2]].map(|i| base + i as u32);
                if !c.outward {
                    tri.swap(1, 2);
                }
                mesh.polygons.push(tri.to_vec());
            }
            continue;
        }
        let grid = match f.surface.patch() {
            // A freeform face: its own grid.
            Some(_) if m.is_trimmed(f) => prism_view_tess::trimmed(m, f),
            Some(p) => Some(prism_view_tess::patch(p)),
            None => prism_view_tess::turned(m, f),
        };
        if let Some(t) = grid {
            // A cone, sphere or torus face: its grid of points on the
            // surface.
            let base = mesh.positions.len() as u32;
            mesh.positions.extend(t.points.iter().map(|p| out(*p, o)));
            for tri in t.tris {
                mesh.polygons.push(tri.map(|i| base + i as u32).to_vec());
            }
            continue;
        }
        if polygons && f.holes.is_empty() {
            let poly: Vec<u32> = f.outer.iter().map(|v| idx(*v, &mut mesh)).collect();
            mesh.polygons.push(poly);
            continue;
        }
        let Some(&plane) = f.plane() else { continue };
        let frame = plane.frame();
        let flat = |l: &[prism_topo::VertexId]| -> Vec<DVec2> {
            l.iter().map(|v| frame.to_2d(m.vertex(*v))).collect()
        };
        let outer = flat(&f.outer);
        let holes: Vec<Vec<DVec2>> = f.holes.iter().map(|h| flat(h)).collect();
        let all: Vec<prism_topo::VertexId> = f.loops().flatten().copied().collect();
        // The frame's normal may be the face's, or the opposite.
        let flip = frame.normal.dot(plane.normal) < 0.0;
        for t in prism_view_tess::triangulate(&outer, &holes) {
            let mut tri = [all[t[0]], all[t[1]], all[t[2]]];
            if flip {
                tri.swap(1, 2);
            }
            let tri: Vec<u32> = tri.iter().map(|v| idx(*v, &mut mesh)).collect();
            mesh.polygons.push(tri);
        }
    }
    if let Some(l) = last {
        face_of.resize(mesh.polygons.len(), l);
    }
    (mesh, face_of)
}

/// [`to_mesh`] with shared corners (for printing) and each polygon's front
/// material (3MF's colours).
pub fn to_coloured_mesh(
    m: &Model,
    faces: Option<&BTreeSet<FaceId>>,
    o: &ExportOptions,
    asm: &prism_doc::Assembly,
) -> Mesh {
    let (mut mesh, face_of) = to_mesh_faces(m, faces, o, false);
    let mut index: std::collections::BTreeMap<prism_topo::MaterialId, u32> = Default::default();
    for f in face_of {
        let mat = m
            .face(f)
            .and_then(|x| x.paint.front)
            .and_then(|id| Some((id, asm.material(id)?)));
        let k = mat.map(|(id, x)| {
            *index.entry(id).or_insert_with(|| {
                mesh.materials.push(MeshMaterial::of(x, asm));
                (mesh.materials.len() - 1) as u32
            })
        });
        mesh.polygon_materials.push(k);
    }
    if mesh.materials.is_empty() {
        mesh.polygon_materials.clear();
    }
    mesh
}

// The viewport's triangulator, so exports match what is drawn.
use prism_view::tess as prism_view_tess;

/// The faces of a model (or just `faces`) as triangles with their front
/// materials and texture coordinates, as the viewport draws them (Basic
/// Materials part 3). Each face has its own corners, with the normals
/// the viewport shades with: a flat face's own, a curved face's from its
/// exact surface, so curved faces look smooth in other programs too.
pub fn to_painted_mesh(
    m: &Model,
    faces: Option<&BTreeSet<FaceId>>,
    o: &ExportOptions,
    asm: &prism_doc::Assembly,
) -> Mesh {
    let scene = prism_view::Scene::build_with(m, false);
    let mut mesh = Mesh::default();
    let mut index: std::collections::BTreeMap<prism_topo::MaterialId, u32> = Default::default();
    let mut textured = false;
    for face in &scene.faces {
        if faces.is_some_and(|s| !s.contains(&face.id)) {
            continue;
        }
        let mat = face.paint[0].and_then(|id| Some((id, asm.material(id)?)));
        let k = mat.map(|(id, x)| {
            *index.entry(id).or_insert_with(|| {
                mesh.materials.push(MeshMaterial::of(x, asm));
                (mesh.materials.len() - 1) as u32
            })
        });
        let size = mat
            .and_then(|(_, x)| x.image_size())
            .filter(|_| {
                k.map(|k| &mesh.materials[k as usize])
                    .is_some_and(|m| m.texture.is_some() || m.relief.is_some())
            })
            .map(|s| DVec2::from_array(s).max(DVec2::splat(1e-9)));
        textured |= size.is_some();
        let mut corner: std::collections::BTreeMap<u32, u32> = Default::default();
        let tris = &scene.mesh.indices[face.tris.start as usize..face.tris.end as usize];
        for t in tris.as_chunks::<3>().0 {
            let poly = t
                .iter()
                .map(|&i| {
                    *corner.entry(i).or_insert_with(|| {
                        mesh.positions
                            .push(out(scene.mesh.positions[i as usize], o));
                        mesh.normals
                            .push(out_dir(scene.mesh.normals[i as usize], o));
                        let q = size.map_or(DVec2::ZERO, |s| scene.mesh.uvs[i as usize] / s);
                        mesh.uvs.push(DVec2::new(q.x, -q.y));
                        (mesh.positions.len() - 1) as u32
                    })
                })
                .collect();
            mesh.polygons.push(poly);
            mesh.polygon_materials.push(k);
        }
    }
    if !textured {
        mesh.uvs.clear();
    }
    if mesh.materials.is_empty() {
        mesh.polygon_materials.clear();
    }
    mesh
}

/// Export a model (or some of its faces) as `o.format`.
pub fn export(m: &Model, faces: Option<&BTreeSet<FaceId>>, o: &ExportOptions) -> Vec<u8> {
    export_with(m, faces, o, None)
}

/// Export with the document's materials (glTF carries them; the others
/// as their formats allow).
pub fn export_with(
    m: &Model,
    faces: Option<&BTreeSet<FaceId>>,
    o: &ExportOptions,
    asm: Option<&prism_doc::Assembly>,
) -> Vec<u8> {
    let painted = asm.filter(|a| !a.materials().0.is_empty());
    match o.format {
        Format::Stl => stl::write(&to_mesh(m, faces, o, false)),
        Format::Obj => obj::write(&to_mesh(m, faces, o, true)),
        Format::Ply => ply::write(&to_mesh(m, faces, o, true)),
        // As drawn, with normals, painted or not.
        Format::Glb => gltf::write(&to_painted_mesh(
            m,
            faces,
            o,
            painted.unwrap_or(&prism_doc::Assembly::default()),
        )),
        Format::ThreeMf => threemf::write(
            &match painted {
                Some(a) => to_coloured_mesh(m, faces, o, a),
                None => to_mesh(m, faces, o, false),
            },
            o.unit,
        ),
    }
}

/// Export as files: the model's file, plus for OBJ with materials its
/// `.mtl` and images, each (file name, bytes), named after `stem`.
pub fn export_files(
    m: &Model,
    faces: Option<&BTreeSet<FaceId>>,
    o: &ExportOptions,
    asm: Option<&prism_doc::Assembly>,
    stem: &str,
) -> Vec<(String, Vec<u8>)> {
    match asm.filter(|a| !a.materials().0.is_empty()) {
        Some(a) if o.format == Format::Obj => {
            obj::write_painted(&to_painted_mesh(m, faces, o, a), stem)
        }
        _ => vec![(
            format!("{stem}.{}", o.format.extension()),
            export_with(m, faces, o, asm),
        )],
    }
}

/// An OBJ's materials from the `.mtl` files it names: `read` gets a file
/// beside the OBJ by name (None where it cannot, as on the web; then the
/// materials keep their names, in white).
pub fn obj_materials(mesh: &mut Mesh, obj: &[u8], read: &dyn Fn(&str) -> Option<Vec<u8>>) {
    for lib in obj::mtl_libs(obj) {
        if let Some(mtl) = read(&lib) {
            obj::apply_mtl(mesh, &mtl, read);
        }
    }
}

/// Read a mesh file. The mesh is in the file's own unit and frame.
pub fn read(bytes: &[u8], format: Format) -> Result<Mesh, FileError> {
    let mesh = match format {
        Format::Stl => stl::read(bytes)?,
        Format::Obj => obj::read(bytes)?,
        Format::Ply => ply::read(bytes)?,
        Format::Glb => gltf::read(bytes)?,
        Format::ThreeMf => threemf::read(bytes)?,
    };
    let n = mesh.positions.len() as u32;
    if mesh.polygons.iter().flatten().any(|&i| i >= n) {
        return Err(FileError::Damaged("a face uses a missing vertex".into()));
    }
    if mesh.positions.iter().any(|p| !p.is_finite()) {
        return Err(FileError::Damaged("a vertex is not a finite number".into()));
    }
    Ok(mesh)
}

/// The unit a file states (metres per unit), if it does: 3MF says its own,
/// glTF is always metres. Others must be asked.
pub fn stated_unit(bytes: &[u8], format: Format) -> Option<f64> {
    match format {
        Format::ThreeMf => threemf::unit_of(bytes),
        Format::Glb => Some(1.0),
        _ => None,
    }
}

fn damaged(why: impl std::fmt::Display) -> FileError {
    FileError::Damaged(why.to_string())
}
