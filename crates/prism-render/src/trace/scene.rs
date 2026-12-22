//! What the path tracer reads: the viewport's triangles, their materials
//! and images, as flat arrays. Positions are f32 about the model's middle
//! ([`TraceScene::origin`]), so a model far from the axes keeps its detail.

use std::collections::BTreeMap;

use glam::{DVec2, DVec3, Vec3};
use prism_topo::MaterialId;
use prism_view::style::Rgba;
use prism_view::{Scene, Style};

use super::bvh::{self, Node};

/// How a material takes light, besides its colour.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Surface {
    pub roughness: f32,
    pub metalness: f32,
}

/// The surface of Default faces: matt, like paper.
const DEFAULT: Surface = Surface {
    roughness: 0.6,
    metalness: 0.0,
};

/// A triangle's corner and edges, for finding hits. The spare numbers are
/// its materials, front and back.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Tri {
    v0: [f32; 3],
    front: u32,
    e1: [f32; 3],
    back: u32,
    e2: [f32; 3],
    pad: u32,
}

/// Its corners' normals and places on the front's and back's images.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Shade {
    /// Each normal, with the front image's place across in the spare number.
    n: [[f32; 4]; 3],
    /// The front image's places up, then the back's across and up.
    front_v: [f32; 4],
    back_u: [f32; 4],
    back_v: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Mat {
    /// Linear, with the opacity.
    base: [f32; 4],
    roughness: f32,
    metalness: f32,
    /// Where its image starts in the texels; its size, 0 for none.
    texels: u32,
    width: u32,
    height: u32,
    pad: [u32; 3],
}

/// The most texels sent: past this, images are halved until they fit.
const MOST_TEXELS: usize = 16 << 20;

/// The arrays before their tree is built: quick to make, so it can be done
/// where the scene lives, and [`Raw::finish`] elsewhere.
pub struct Raw {
    tris: Vec<Tri>,
    shades: Vec<Shade>,
    mats: Vec<Mat>,
    texels: Vec<u32>,
    origin: DVec3,
    radius: f32,
}

pub struct TraceScene {
    pub nodes: Vec<Node>,
    pub tris: Vec<Tri>,
    pub shades: Vec<Shade>,
    pub mats: Vec<Mat>,
    pub texels: Vec<u32>,
    /// The model point the positions are about.
    pub origin: DVec3,
    /// From there to the model's farthest corner.
    pub radius: f32,
}

pub(super) fn linear(c: Rgba) -> [f32; 4] {
    let [r, g, b, a] = c.to_f32();
    let l = |c: f32| {
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    [l(r), l(g), l(b), a]
}

/// An image at half the size (the mean of each four pixels).
fn halved(px: &[u8], w: usize, h: usize) -> (Vec<u8>, usize, usize) {
    let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
    let mut out = Vec::with_capacity(nw * nh * 4);
    for y in 0..nh {
        for x in 0..nw {
            for c in 0..4 {
                let at = |dx: usize, dy: usize| {
                    let (x, y) = ((x * 2 + dx).min(w - 1), (y * 2 + dy).min(h - 1));
                    u32::from(px[(y * w + x) * 4 + c])
                };
                out.push(((at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1) + 2) / 4) as u8);
            }
        }
    }
    (out, nw, nh)
}

impl Raw {
    /// Everything the scene shows. `surface` says how a material takes
    /// light (`None`: one the document no longer has).
    pub fn of(
        scene: &Scene,
        style: &Style,
        surface: impl Fn(MaterialId) -> Option<Surface>,
    ) -> Raw {
        let (lo, hi) = scene.bounds.unwrap_or((DVec3::ZERO, DVec3::ZERO));
        let origin = (lo + hi) * 0.5;
        let mut out = Raw {
            tris: Vec::with_capacity(scene.mesh.indices.len() / 3),
            shades: Vec::with_capacity(scene.mesh.indices.len() / 3),
            mats: Vec::new(),
            texels: Vec::new(),
            origin,
            radius: ((hi - lo).length() * 0.5) as f32,
        };
        let mat = |base: [f32; 4], s: Surface| Mat {
            base,
            roughness: s.roughness.clamp(0.0, 1.0),
            metalness: s.metalness.clamp(0.0, 1.0),
            texels: 0,
            width: 0,
            height: 0,
            pad: [0; 3],
        };
        out.mats
            .push(mat(linear(style.face_front.with_alpha(255)), DEFAULT));
        out.mats
            .push(mat(linear(style.face_back.with_alpha(255)), DEFAULT));
        let total: usize = scene.textures.values().map(|t| t.rgba.len() / 4).sum();
        let mut halvings = 0;
        while total >> (2 * halvings) > MOST_TEXELS {
            halvings += 1;
        }
        let mut images: BTreeMap<&str, (u32, u32, u32)> = BTreeMap::new();
        let mut index: BTreeMap<MaterialId, u32> = BTreeMap::new();
        for (id, colour) in &scene.palette {
            let mut m = mat(linear(*colour), surface(*id).unwrap_or(DEFAULT));
            if let Some(t) = scene.textures.get(id) {
                let (at, w, h) = *images.entry(&t.key).or_insert_with(|| {
                    let (mut px, mut w, mut h) =
                        (t.rgba.to_vec(), t.width as usize, t.height as usize);
                    for _ in 0..halvings {
                        (px, w, h) = halved(&px, w, h);
                    }
                    let at = out.texels.len() as u32;
                    out.texels.extend(
                        px.as_chunks::<4>()
                            .0
                            .iter()
                            .map(|p| u32::from_le_bytes(*p)),
                    );
                    (at, w as u32, h as u32)
                });
                (m.texels, m.width, m.height) = (at, w, h);
            }
            index.insert(*id, out.mats.len() as u32);
            out.mats.push(m);
        }
        for face in &scene.faces {
            let wears = |k: usize| face.paint[k].or(face.inherited);
            let side = |k: usize| {
                wears(k)
                    .and_then(|m| index.get(&m).copied())
                    .unwrap_or(k as u32)
            };
            let (front, back) = (side(0), side(1));
            // Repeats of the image, shifted by whole ones so they stay
            // small; images run from the top, v runs up the face.
            let mut shift: [Option<DVec2>; 2] = [None; 2];
            let size = [0, 1].map(|k| {
                wears(k)
                    .and_then(|m| scene.textures.get(&m))
                    .map(|t| DVec2::from_array(t.size).max(DVec2::splat(1e-9)))
            });
            let mut place = |uv: DVec2, k: usize| {
                let Some(size) = size[k] else {
                    return [0.0; 2];
                };
                let q = uv / size;
                let q = q - *shift[k].get_or_insert(q.floor());
                [q.x as f32, -(q.y as f32)]
            };
            let ix = &scene.mesh.indices[face.tris.start as usize..face.tris.end as usize];
            for t in ix.as_chunks::<3>().0 {
                let mut t = t.map(|i| i as usize);
                let p = t.map(|i| (scene.mesh.positions[i] - origin).as_vec3());
                let turned = (p[1] - p[0])
                    .cross(p[2] - p[0])
                    .dot(scene.mesh.normals[t[0]].as_vec3())
                    < 0.0;
                // Wound so the front is where the normal points.
                if turned {
                    t.swap(1, 2);
                }
                let p = t.map(|i| (scene.mesh.positions[i] - origin).as_vec3());
                out.tris.push(Tri {
                    v0: p[0].to_array(),
                    front,
                    e1: (p[1] - p[0]).to_array(),
                    back,
                    e2: (p[2] - p[0]).to_array(),
                    pad: 0,
                });
                let uv = t.map(|i| {
                    let uv = scene.mesh.uvs.get(i).copied().unwrap_or_default();
                    [place(uv, 0), place(uv, 1)]
                });
                let row = |k: usize, c: usize| [uv[0][k][c], uv[1][k][c], uv[2][k][c], 0.0];
                let n = [0, 1, 2].map(|i| {
                    let n = scene.mesh.normals[t[i]].as_vec3();
                    [n.x, n.y, n.z, uv[i][0][0]]
                });
                out.shades.push(Shade {
                    n,
                    front_v: row(0, 1),
                    back_u: row(1, 0),
                    back_v: row(1, 1),
                });
            }
        }
        out
    }

    /// Build the tree (the slow part on a big model).
    pub fn finish(self) -> TraceScene {
        let corners: Vec<[Vec3; 3]> = self
            .tris
            .iter()
            .map(|t| {
                let p = Vec3::from_array(t.v0);
                [p, p + Vec3::from_array(t.e1), p + Vec3::from_array(t.e2)]
            })
            .collect();
        let (nodes, order) = bvh::build(&corners);
        TraceScene {
            nodes,
            tris: order.iter().map(|i| self.tris[*i as usize]).collect(),
            shades: order.iter().map(|i| self.shades[*i as usize]).collect(),
            mats: self.mats,
            texels: self.texels,
            origin: self.origin,
            radius: self.radius,
        }
    }
}
