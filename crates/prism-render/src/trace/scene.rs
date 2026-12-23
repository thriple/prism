//! What the path tracer reads: the viewport's triangles, their materials
//! and images, as flat arrays. Positions are f32 about the model's middle
//! ([`TraceScene::origin`]), so a model far from the axes keeps its detail.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use glam::{DVec2, DVec3, Vec3};
use prism_topo::MaterialId;
use prism_view::style::Rgba;
use prism_view::{Scene, Style};

use super::bvh::{self, Node};

/// How a material takes light, besides its colour.
#[derive(Clone, Debug, PartialEq)]
pub struct Surface {
    pub opacity: f32,
    pub roughness: f32,
    pub metalness: f32,
    /// How bright it glows, and the colour (linear; `None`: its own colour
    /// or image).
    pub glow: f32,
    pub emission: Option<[f32; 3]>,
    /// How much of it is glass, and its index of refraction.
    pub glass: f32,
    pub ior: f32,
    pub coat: f32,
    pub coat_roughness: f32,
    pub bump: Option<Bump>,
    /// How wide the bumps of its grain are, in metres (0: smooth).
    pub grain: f32,
    /// A thin film over it: how strong, and its shift.
    pub film: [f32; 2],
}

/// Relief from an image's brightness, at the size and place of the
/// material's texture.
#[derive(Clone, Debug, PartialEq)]
pub struct Bump {
    /// Names the image, as [`prism_view::SceneTexture::key`] does.
    pub key: String,
    pub width: u32,
    pub height: u32,
    pub rgba: Arc<Vec<u8>>,
    /// One copy's size, for a material without a texture (metres).
    pub size: [f64; 2],
    /// How far white stands above black (metres).
    pub depth: f64,
}

impl Default for Surface {
    /// Default faces: matt, like paper.
    fn default() -> Self {
        Surface {
            opacity: 1.0,
            roughness: 0.6,
            metalness: 0.0,
            glow: 0.0,
            emission: None,
            glass: 0.0,
            ior: 1.5,
            coat: 0.0,
            coat_roughness: 0.0,
            bump: None,
            grain: 0.0,
            film: [0.0; 2],
        }
    }
}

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
    /// 1 on a closed shape made only of glass, which bends light; other
    /// glass is a thin pane.
    solid: u32,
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
    bump_texels: u32,
    bump_width: u32,
    bump_height: u32,
    glow: [f32; 3],
    glow_image: u32,
    bump: f32,
    glass: f32,
    ior: f32,
    coat: f32,
    coat_roughness: f32,
    /// How bright its glow is, on average.
    brightness: f32,
    grain: f32,
    /// The film's two numbers, 16 bits each.
    film: u32,
}

/// One side of a glowing triangle: twice its number, and 1 for the back;
/// the share of all the light given up to and with it.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Lamp {
    side: u32,
    upto: f32,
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
    /// The glass triangles, with their corners as the model has them.
    glass: Vec<(u32, [DVec3; 3])>,
    origin: DVec3,
    radius: f32,
}

pub struct TraceScene {
    pub nodes: Vec<Node>,
    pub tris: Vec<Tri>,
    pub shades: Vec<Shade>,
    pub mats: Vec<Mat>,
    pub texels: Vec<u32>,
    pub lamps: Vec<Lamp>,
    /// Brightness times area, over every lamp.
    pub lamp_power: f32,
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

impl Mat {
    /// `average`: its image's colour, linear.
    fn of(base: [f32; 4], s: &Surface, average: Option<[f32; 4]>) -> Mat {
        let glows = s.glow > 0.0;
        // With an image, the glow is the image's; its average says how
        // bright.
        let image = glows && s.emission.is_none() && average.is_some();
        let own = [base[0], base[1], base[2]];
        let glow = match s.emission {
            _ if image => [s.glow; 3],
            c => c.unwrap_or(own).map(|c| c * s.glow.max(0.0)),
        };
        let shown = match average {
            Some(a) if image => [0, 1, 2].map(|i| glow[i] * a[i]),
            _ => glow,
        };
        Mat {
            base,
            roughness: s.roughness.clamp(0.0, 1.0),
            metalness: s.metalness.clamp(0.0, 1.0),
            glow,
            glow_image: u32::from(image),
            glass: s.glass.clamp(0.0, 1.0),
            ior: s.ior.clamp(1.0, 4.0),
            coat: s.coat.clamp(0.0, 1.0),
            coat_roughness: s.coat_roughness.clamp(0.0, 1.0),
            grain: s.grain.max(0.0),
            film: {
                let [a, b] = s.film.map(|x| (x.clamp(0.0, 1.0) * 65535.0).round() as u32);
                a | b << 16
            },
            brightness: shown[0] * 0.2126 + shown[1] * 0.7152 + shown[2] * 0.0722,
            ..bytemuck::Zeroable::zeroed()
        }
    }
}

/// The triangles that belong to a closed shape: every edge of it has a
/// triangle on both sides. Shapes are joined at shared edges.
fn closed(tris: &[(u32, [DVec3; 3])]) -> Vec<u32> {
    // Neighbours share their corners to the last bit (adding 0 makes one
    // of the two zeros).
    let key = |p: DVec3| (p + DVec3::ZERO).to_array().map(f64::to_bits);
    let mut edges: HashMap<[[u64; 3]; 2], (usize, usize)> = HashMap::new();
    let mut parent: Vec<usize> = (0..tris.len()).collect();
    fn root(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    for (i, (_, p)) in tris.iter().enumerate() {
        for k in 0..3 {
            let mut e = [key(p[k]), key(p[(k + 1) % 3])];
            e.sort_unstable();
            let (first, count) = edges.entry(e).or_insert((i, 0));
            *count += 1;
            let (a, b) = (root(&mut parent, *first), root(&mut parent, i));
            parent[a.max(b)] = a.min(b);
        }
    }
    let mut open = vec![false; tris.len()];
    for (first, count) in edges.values() {
        if count % 2 == 1 {
            open[root(&mut parent, *first)] = true;
        }
    }
    (0..tris.len())
        .filter(|i| !open[root(&mut parent, *i)])
        .map(|i| tris[i].0)
        .collect()
}

/// Every glowing side, and the light they give together.
fn lamps(tris: &[Tri], mats: &[Mat]) -> (Vec<Lamp>, f32) {
    let mut out = Vec::new();
    let mut sum = 0.0f64;
    for (i, t) in tris.iter().enumerate() {
        for (back, m) in [t.front, t.back].into_iter().enumerate() {
            let bright = mats[m as usize].brightness;
            let area = Vec3::from_array(t.e1)
                .cross(Vec3::from_array(t.e2))
                .length()
                * 0.5;
            if bright > 0.0 && area > 0.0 {
                sum += f64::from(bright * area);
                out.push((2 * i as u32 + back as u32, sum));
            }
        }
    }
    let lamps = out
        .into_iter()
        .map(|(side, upto)| Lamp {
            side,
            upto: (upto / sum) as f32,
        })
        .collect();
    (lamps, sum as f32)
}

impl Raw {
    /// Everything in plain light grey, to see its form.
    pub fn clay(mut self) -> Raw {
        let clay = Mat::of([0.6, 0.6, 0.6, 1.0], &Surface::default(), None);
        self.mats.fill(clay);
        self.texels.clear();
        self
    }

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
            glass: Vec::new(),
            origin,
            radius: ((hi - lo).length() * 0.5) as f32,
        };
        let plain = |c: Rgba| Mat::of(linear(c.with_alpha(255)), &Surface::default(), None);
        out.mats.push(plain(style.face_front));
        out.mats.push(plain(style.face_back));
        let surfaces: Vec<(MaterialId, Rgba, Surface)> = scene
            .palette
            .iter()
            .map(|(id, c)| (*id, *c, surface(*id).unwrap_or_default()))
            .collect();
        // Every image once, however many materials use it, and all halved
        // until they fit.
        let mut images: BTreeMap<&str, (&Arc<Vec<u8>>, u32, u32)> = scene
            .textures
            .values()
            .map(|t| (t.key.as_str(), (&t.rgba, t.width, t.height)))
            .collect();
        for b in surfaces.iter().filter_map(|(_, _, s)| s.bump.as_ref()) {
            images.insert(&b.key, (&b.rgba, b.width, b.height));
        }
        let total: usize = images.values().map(|(px, ..)| px.len() / 4).sum();
        let mut halvings = 0;
        while total >> (2 * halvings) > MOST_TEXELS {
            halvings += 1;
        }
        let places: BTreeMap<&str, [u32; 3]> = images
            .into_iter()
            .map(|(key, (px, w, h))| {
                let (mut px, mut w, mut h) = (px.to_vec(), w as usize, h as usize);
                for _ in 0..halvings {
                    (px, w, h) = halved(&px, w, h);
                }
                let at = out.texels.len() as u32;
                out.texels
                    .extend(px.as_chunks::<4>().0.iter().map(|p| u32::from_le_bytes(*p)));
                (key, [at, w as u32, h as u32])
            })
            .collect();
        // Each material's number, and the size of one copy of its images.
        let mut index: BTreeMap<MaterialId, (u32, Option<DVec2>)> = BTreeMap::new();
        for (id, colour, s) in &surfaces {
            let [r, g, b, _] = linear(*colour);
            let t = scene.textures.get(id);
            let mut m = Mat::of([r, g, b, s.opacity], s, t.map(|t| linear(t.average)));
            if let Some(t) = t {
                [m.texels, m.width, m.height] = places[t.key.as_str()];
            }
            if let Some(b) = &s.bump {
                [m.bump_texels, m.bump_width, m.bump_height] = places[b.key.as_str()];
                m.bump = b.depth as f32;
            }
            let size = t
                .map(|t| t.size)
                .or(s.bump.as_ref().map(|b| b.size))
                .map(|s| DVec2::from_array(s).max(DVec2::splat(1e-9)));
            index.insert(*id, (out.mats.len() as u32, size));
            out.mats.push(m);
        }
        for face in &scene.faces {
            let wears = |k: usize| face.paint[k].or(face.inherited);
            let side = |k: usize| {
                wears(k)
                    .and_then(|m| index.get(&m).copied())
                    .unwrap_or((k as u32, None))
            };
            let mut sides = [side(0), side(1)];
            let is_glass = |s: (u32, _)| out.mats[s.0 as usize].glass > 0.0;
            // Glass is glass from behind too, unless its back is painted.
            if is_glass(sides[0]) && wears(1).is_none() {
                sides[1] = sides[0];
            }
            let [front, back] = sides.map(|s| s.0);
            let glass = is_glass(sides[0]);
            // Repeats of the image, shifted by whole ones so they stay
            // small; images run from the top, v runs up the face.
            let mut shift: [Option<DVec2>; 2] = [None; 2];
            let mut place = |uv: DVec2, k: usize| {
                let Some(size) = sides[k].1 else {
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
                if glass {
                    out.glass
                        .push((out.tris.len() as u32, t.map(|i| scene.mesh.positions[i])));
                }
                out.tris.push(Tri {
                    v0: p[0].to_array(),
                    front,
                    e1: (p[1] - p[0]).to_array(),
                    back,
                    e2: (p[2] - p[0]).to_array(),
                    solid: 0,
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
    pub fn finish(mut self) -> TraceScene {
        for i in closed(&self.glass) {
            self.tris[i as usize].solid = 1;
        }
        let corners: Vec<[Vec3; 3]> = self
            .tris
            .iter()
            .map(|t| {
                let p = Vec3::from_array(t.v0);
                [p, p + Vec3::from_array(t.e1), p + Vec3::from_array(t.e2)]
            })
            .collect();
        let (nodes, order) = bvh::build(&corners);
        let tris: Vec<Tri> = order.iter().map(|i| self.tris[*i as usize]).collect();
        let (lamps, lamp_power) = lamps(&tris, &self.mats);
        TraceScene {
            nodes,
            tris,
            lamps,
            lamp_power,
            shades: order.iter().map(|i| self.shades[*i as usize]).collect(),
            mats: self.mats,
            texels: self.texels,
            origin: self.origin,
            radius: self.radius,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only a shape with no open edge is solid glass; a pane beside it, or
    /// a box with a side missing, is thin.
    #[test]
    fn closed_glass_is_solid() {
        let quad = |p: [DVec3; 4]| [[p[0], p[1], p[2]], [p[0], p[2], p[3]]];
        let bar = |x: f64, sides: usize| -> Vec<[DVec3; 3]> {
            // A three-sided bar: two ends and three sides.
            let c = |i: usize, z: f64| {
                let a = (i % 3) as f64;
                DVec3::new(x + a.cos(), a.sin(), z)
            };
            let mut t = vec![
                [c(0, 0.0), c(1, 0.0), c(2, 0.0)],
                [c(0, 1.0), c(1, 1.0), c(2, 1.0)],
            ];
            for i in 0..sides {
                t.extend(quad([c(i, 0.0), c(i + 1, 0.0), c(i + 1, 1.0), c(i, 1.0)]));
            }
            t
        };
        let mut all = bar(0.0, 3);
        all.extend(bar(5.0, 2));
        all.extend(quad(
            [DVec3::ZERO, DVec3::X, DVec3::ONE, DVec3::Y].map(|p| p * 0.1),
        ));
        let tris: Vec<_> = (0..).zip(all).collect();
        assert_eq!(closed(&tris), (0..8).collect::<Vec<u32>>());
    }
}
