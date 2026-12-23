//! Materials (Basic Materials, brief 28). The document keeps one table of
//! materials, shared by every group's model; a face names a material for
//! its front and its back, and a group or component instance can name one
//! too (drawn on its Default faces, DECISIONS #35).
//!
//! A material is a node graph from day one (PLAN 4). For now the graph is
//! one principled-surface node with glTF's metallic-roughness inputs, so
//! the path tracer (Rendering) will need no file change.

use std::collections::{BTreeMap, BTreeSet};

use prism_topo::{FaceId, MaterialId, Model};
use serde::{Deserialize, Serialize};

/// The principled surface's inputs.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Principled {
    /// Base colour, linear RGBA; alpha is opacity.
    pub base: [f32; 4],
    pub roughness: f32,
    pub metalness: f32,
    /// The light it gives (brief 69 part 2): 1 is as bright as white in
    /// the sun. In `emission`'s colour (linear), or None for its own colour
    /// or image. Left out of files while unused, like all below.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub glow: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub emission: Option<[f32; 3]>,
    /// How much light goes through it as through glass, 0 to 1.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub glass: f32,
    /// Its index of refraction: how far it bends light.
    #[serde(default = "usual_ior", skip_serializing_if = "is_usual_ior")]
    pub ior: f32,
    /// A clear shiny layer on top, 0 to 1, and its own roughness.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub coat: f32,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub coat_roughness: f32,
    /// How strong the relief of its bump image is, 0 to 1
    /// ([`BUMP_DEPTH`]).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub bump: f32,
    /// The size of the grain in the surface, 0 (none) to 1 (hammered);
    /// how deep it is follows the roughness ([`grain_size`]).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub grain: f32,
    /// A thin film that colours its reflections by the angle: how strong,
    /// and how far the colours are shifted round, 0 to 1 each.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub film: f32,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub film_shift: f32,
}

/// How thick the film is at a shift, in nanometres.
pub fn film_thickness(shift: f32) -> f32 {
    150.0 + 600.0 * shift
}

/// The shift that makes a film this thick.
pub fn film_shift(nanometres: f32) -> f32 {
    ((nanometres - 150.0) / 600.0).clamp(0.0, 1.0)
}

/// The index of refraction of the film.
pub const FILM_IOR: f32 = 1.4;

/// How much red, green and blue a thin film reflects, seen at a cosine:
/// light from its two sides meets in step or out of step.
pub fn film(cosine: f32, shift: f32) -> [f32; 3] {
    let inside = (1.0 - (1.0 - cosine * cosine) / (FILM_IOR * FILM_IOR))
        .max(0.0)
        .sqrt();
    let way = 2.0 * FILM_IOR * film_thickness(shift) * inside;
    [610.0, 540.0, 450.0].map(|wave| 0.5 - 0.5 * (std::f32::consts::TAU * way / wave).cos())
}

/// How wide the bumps of a grain are, in metres: 0.5 mm to 200 mm.
pub fn grain_size(grain: f32) -> f32 {
    0.0005 * 400f32.powf(grain.clamp(0.0, 1.0))
}

/// Window glass, and most clear plastics and varnishes.
pub const IOR: f32 = 1.5;

/// Bump at full strength: white stands this much of the image's width
/// above black.
pub const BUMP_DEPTH: f64 = 0.05;

fn is_zero(x: &f32) -> bool {
    *x == 0.0
}

fn usual_ior() -> f32 {
    IOR
}

fn is_usual_ior(x: &f32) -> bool {
    *x == IOR
}

impl Default for Principled {
    fn default() -> Self {
        Principled {
            base: [0.8, 0.8, 0.8, 1.0],
            roughness: 0.5,
            metalness: 0.0,
            glow: 0.0,
            emission: None,
            glass: 0.0,
            ior: IOR,
            coat: 0.0,
            coat_roughness: 0.0,
            bump: 0.0,
            grain: 0.0,
            film: 0.0,
            film_shift: 0.0,
        }
    }
}

impl Principled {
    /// Glow with this much light (linear): the brightest of the three as
    /// the strength, and the rest as its colour.
    pub fn set_light(&mut self, light: [f32; 3]) {
        let top = light[0].max(light[1]).max(light[2]);
        if top > 0.0 && top.is_finite() {
            self.glow = top;
            self.emission = Some(light.map(|c| c.max(0.0) / top));
        }
    }
}

/// One node of a material's graph.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Node {
    Principled(Principled),
}

/// A material: its name and its graph (the last node is the output).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Material {
    pub name: String,
    pub nodes: Vec<Node>,
    /// The principled surface's base-colour image, if it has one (part 2):
    /// it replaces the base colour's red, green and blue; alpha still
    /// comes from the base colour.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub texture: Option<crate::image::Texture>,
    /// The image its bump comes from (white is high), if not the texture
    /// (brief 69 part 2). Its size counts only without a texture.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bump_image: Option<crate::image::Texture>,
}

impl Material {
    /// A plain colour, given in sRGB (0 to 255), as colour pickers show it.
    pub fn colour(name: &str, srgb: [u8; 3]) -> Material {
        let lin = srgb.map(|c| srgb_to_linear(f32::from(c) / 255.0));
        Material {
            name: name.to_owned(),
            nodes: vec![Node::Principled(Principled {
                base: [lin[0], lin[1], lin[2], 1.0],
                ..Principled::default()
            })],
            texture: None,
            bump_image: None,
        }
    }

    /// Every image it uses.
    pub fn images(&self) -> impl Iterator<Item = &crate::image::ImageId> {
        self.texture
            .iter()
            .chain(&self.bump_image)
            .map(|t| &t.image)
    }

    /// One copy's size in the model, shared by its images.
    pub fn image_size(&self) -> Option<[f64; 2]> {
        self.texture
            .as_ref()
            .or(self.bump_image.as_ref())
            .map(|t| t.size)
    }

    pub fn set_image_size(&mut self, size: [f64; 2]) {
        for t in self.texture.iter_mut().chain(&mut self.bump_image) {
            t.size = size;
        }
    }

    /// The image its relief comes from, and how far white stands above
    /// black (metres), if it has any.
    pub fn relief(&self) -> Option<(&crate::image::ImageId, f64)> {
        let t = self.bump_image.as_ref().or(self.texture.as_ref())?;
        let depth = f64::from(self.surface().bump) * BUMP_DEPTH * self.image_size()?[0];
        (depth > 0.0).then_some((&t.image, depth))
    }

    /// The surface the graph ends in.
    pub fn surface(&self) -> Principled {
        match self.nodes.last() {
            Some(Node::Principled(p)) => *p,
            None => Principled::default(),
        }
    }

    pub fn surface_mut(&mut self) -> &mut Principled {
        if self.nodes.is_empty() {
            self.nodes.push(Node::Principled(Principled::default()));
        }
        match self.nodes.last_mut() {
            Some(Node::Principled(p)) => p,
            None => unreachable!("a node was just pushed"),
        }
    }

    /// What the viewport draws: [`Material::srgba`], with glass
    /// see-through.
    pub fn viewport_srgba(&self) -> [u8; 4] {
        let mut c = self.srgba();
        let through = 0.75 * self.surface().glass.clamp(0.0, 1.0);
        c[3] = (f32::from(c[3]) * (1.0 - through)).round() as u8;
        c
    }

    /// The base colour in sRGB with alpha (for the screen).
    pub fn srgba(&self) -> [u8; 4] {
        let b = self.surface().base;
        let c = |x: f32| (linear_to_srgb(x.clamp(0.0, 1.0)) * 255.0).round() as u8;
        [
            c(b[0]),
            c(b[1]),
            c(b[2]),
            (b[3].clamp(0.0, 1.0) * 255.0).round() as u8,
        ]
    }
}

/// The built-in plain colours (sRGB), offered before a material exists
/// (the Paint Bucket's first colour, and the Materials window's palette).
/// No textures are bundled (DECISIONS #34).
pub const PALETTE: [(&str, [u8; 3]); 16] = [
    ("Brick Red", [0xb0, 0x4a, 0x3a]),
    ("Terracotta", [0xc8, 0x6f, 0x4b]),
    ("Sand", [0xd9, 0xc3, 0x9a]),
    ("Butter", [0xf0, 0xd6, 0x6e]),
    ("Olive", [0x7d, 0x86, 0x45]),
    ("Leaf", [0x5c, 0x9a, 0x52]),
    ("Teal", [0x3d, 0x8c, 0x8a]),
    ("Sky", [0x7f, 0xb4, 0xdc]),
    ("Slate Blue", [0x4e, 0x66, 0x9e]),
    ("Plum", [0x7d, 0x4e, 0x82]),
    ("Rose", [0xd6, 0x8c, 0x9f]),
    ("Walnut", [0x6b, 0x4a, 0x32]),
    ("Charcoal", [0x3a, 0x3c, 0x40]),
    ("Concrete", [0x9a, 0x9a, 0x96]),
    ("Chalk", [0xec, 0xea, 0xe4]),
    ("White", [0xff, 0xff, 0xff]),
];

pub fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

pub fn linear_to_srgb(c: f32) -> f32 {
    if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

/// Which side of a face.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum FaceSide {
    Front,
    Back,
}

/// Paint face sides of a model with `material` (None: back to Default).
pub fn paint(m: &mut Model, sides: &BTreeSet<(FaceId, FaceSide)>, material: Option<MaterialId>) {
    for (f, side) in sides {
        m.edit_face(*f, |x| match side {
            FaceSide::Front => x.paint.front = material,
            FaceSide::Back => x.paint.back = material,
        });
    }
}

/// Every face side of a model painted with `from`.
pub fn sides_with(m: &Model, from: Option<MaterialId>) -> BTreeSet<(FaceId, FaceSide)> {
    let mut out = BTreeSet::new();
    for (id, f) in m.faces() {
        if f.paint.front == from {
            out.insert((id, FaceSide::Front));
        }
        if f.paint.back == from {
            out.insert((id, FaceSide::Back));
        }
    }
    out
}

/// Every face back to Default.
pub fn unpaint(m: &mut Model) {
    let own: BTreeSet<(FaceId, FaceSide)> = m
        .faces()
        .filter(|(_, f)| !f.paint.is_default())
        .flat_map(|(id, _)| [(id, FaceSide::Front), (id, FaceSide::Back)])
        .collect();
    paint(m, &own, None);
}

/// The faces joined to `start` through shared edges whose same side has
/// the same material as `start`'s (the Paint Bucket's fill connected).
pub fn connected_same(m: &Model, start: FaceId, side: FaceSide) -> BTreeSet<(FaceId, FaceSide)> {
    let get = |f: FaceId| {
        m.face(f).map(|x| match side {
            FaceSide::Front => x.paint.front,
            FaceSide::Back => x.paint.back,
        })
    };
    let Some(want) = get(start) else {
        return BTreeSet::new();
    };
    let edge_faces = m.edge_faces();
    let mut seen: BTreeSet<FaceId> = [start].into();
    let mut todo = vec![start];
    while let Some(f) = todo.pop() {
        let Some(face) = m.face(f) else { continue };
        for e in face.edge_ids() {
            for g in edge_faces.get(&e).into_iter().flatten() {
                if !seen.contains(g) && get(*g) == Some(want) {
                    seen.insert(*g);
                    todo.push(*g);
                }
            }
        }
    }
    seen.into_iter().map(|f| (f, side)).collect()
}

/// Change the materials a model's faces name (pasting into another
/// document); a material not in `map` is kept.
pub fn remap(m: &mut Model, map: &BTreeMap<MaterialId, MaterialId>) {
    if map.iter().all(|(a, b)| a == b) {
        return;
    }
    let faces: Vec<FaceId> = m.faces().map(|(id, _)| id).collect();
    let to = |x: Option<MaterialId>| x.map(|k| map.get(&k).copied().unwrap_or(k));
    for f in faces {
        m.edit_face(f, |x| {
            x.paint.front = to(x.paint.front);
            x.paint.back = to(x.paint.back);
        });
    }
}

/// The materials a model's faces use.
pub fn used_in(m: &Model) -> BTreeSet<MaterialId> {
    m.faces()
        .flat_map(|(_, f)| [f.paint.front, f.paint.back])
        .flatten()
        .collect()
}

/// A name not yet in `taken`: `base`, or `base #2`, `base #3`...
pub fn free_name(taken: &BTreeMap<MaterialId, Material>, base: &str) -> String {
    let used = |n: &str| taken.values().any(|m| m.name == n);
    if !used(base) {
        return base.to_owned();
    }
    (2..)
        .map(|k| format!("{base} #{k}"))
        .find(|n| !used(n))
        .unwrap_or_else(|| base.to_owned())
}
