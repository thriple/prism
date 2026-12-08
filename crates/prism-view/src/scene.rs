//! The visible scene: what drawing and picking both work from.
//!
//! Built from the model when it changes (not every frame). It is the one
//! place that decides what is visible, so when hiding arrives (PLAN 1.14,
//! "hidden must be free") hidden objects are left out here and nothing else
//! has to know about them.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use prism_math::predicates::{Inside, point_in_polygon};
use prism_math::{DVec2, DVec3, Tol};
use prism_topo::{EdgeId, FaceId, Guide, GuideId, MaterialId, Model, VertexId};

use crate::style::Rgba;

use crate::tess::triangulate;

/// One face, ready for picking and drawing.
#[derive(Clone, Debug)]
pub struct SceneFace {
    pub id: FaceId,
    /// The face's own outward normal (unit).
    pub normal: DVec3,
    /// A point on its plane.
    pub origin: DVec3,
    /// 2D frame on the plane.
    pub u: DVec3,
    pub v: DVec3,
    pub outer: Vec<DVec2>,
    pub holes: Vec<Vec<DVec2>>,
    pub lo: DVec3,
    pub hi: DVec3,
    /// Its triangles in the mesh, as a range of `Mesh::indices`.
    pub tris: Range<u32>,
    /// Drawn faded: outside the open group (PLAN 1.2).
    pub faded: bool,
    /// A curved face (Exact Curves part 4): then `outer` and `holes` are
    /// its loops unrolled flat, `normal` is only its normal at the first
    /// corner, and it has no plane.
    pub curved: Option<Curved>,
    /// Its own materials, front and back (None: Default).
    pub paint: [Option<MaterialId>; 2],
    /// The material of the nearest painted group it is in, drawn on its
    /// Default sides (DECISIONS #35).
    pub inherited: Option<MaterialId>,
    /// A section plane's cap (Annotation & Sections part 1): drawn, but not
    /// part of the model, so never picked or selected.
    pub cap: bool,
    /// Hidden with Edit > Hide: left out by [`Scene::drop_soft`], drawn
    /// faded (a ghost) while View > Hidden Geometry keeps it.
    pub hidden: bool,
}

/// What picking a curved face needs.
#[derive(Clone, Debug)]
pub struct Curved {
    pub surface: prism_geom::Surface,
    /// The first corner of the outer loop: distance 0 round, unrolled.
    pub start: DVec3,
    /// The outer loop's points in space.
    pub outer: Vec<DVec3>,
    /// Cones, spheres and tori (Exact Curves 5b): the drawn triangles, which
    /// a ray meets first; the point is then put on the exact surface. Empty
    /// for a cylinder, which is met exactly.
    pub tris: Vec<[DVec3; 3]>,
}

impl Curved {
    /// `p` (on the surface) unrolled, as each way round it could be. Only
    /// for a cylinder.
    fn unrolled(&self, c: &prism_geom::Cylinder, p: DVec3) -> [DVec2; 3] {
        let r0 = (self.start - c.axis_point(self.start)).normalize_or_zero();
        let w = c.axis.cross(r0);
        let q = p - c.axis_point(p);
        let phi = q.dot(w).atan2(q.dot(r0));
        let h = (p - c.origin).dot(c.axis);
        let tau = std::f64::consts::TAU;
        [phi, phi + tau, phi - tau].map(|a| DVec2::new(a * c.radius, h))
    }

    /// The nearest drawn triangle the ray meets, then along the ray onto
    /// the exact surface (a few Newton steps on the distance).
    fn hit_turned(&self, o: DVec3, d: DVec3) -> Option<f64> {
        let mut best: Option<f64> = None;
        for t in &self.tris {
            if let Some(x) = ray_triangle(o, d, t)
                && best.is_none_or(|b| x < b)
            {
                best = Some(x);
            }
        }
        let mut t = best?;
        let t0 = t;
        if let Some(patch) = self.surface.patch() {
            // A freeform face: the drawn point put on the surface once.
            let q = patch.project(o + d * t0);
            let t = (q - o).dot(d) / d.length_squared();
            let near = (t - t0).abs() * d.length() <= 0.1 * self.size();
            return Some(if t > 0.0 && near { t } else { t0 });
        }
        for _ in 0..4 {
            let p = o + d * t;
            let slope = self.surface.normal_at(p).dot(d);
            if slope.abs() < 1e-9 * d.length() {
                break;
            }
            t -= self.surface.distance(p) / slope;
        }
        // Keep the triangle's point if the steps wandered off.
        let near = (t - t0).abs() * d.length() <= 0.1 * self.size();
        Some(if t > 0.0 && near { t } else { t0 })
    }

    fn size(&self) -> f64 {
        let (mut lo, mut hi) = (self.start, self.start);
        for p in &self.outer {
            lo = lo.min(*p);
            hi = hi.max(*p);
        }
        (hi - lo).length().max(f64::MIN_POSITIVE)
    }
}

/// Where the ray from `o` along `d` meets triangle `t` (distance along it,
/// in units of `d`), from either side.
fn ray_triangle(o: DVec3, d: DVec3, t: &[DVec3; 3]) -> Option<f64> {
    let (e1, e2) = (t[1] - t[0], t[2] - t[0]);
    let p = d.cross(e2);
    let det = e1.dot(p);
    if det.abs() <= prism_math::tol::NONZERO {
        return None;
    }
    let inv = 1.0 / det;
    let s = o - t[0];
    let u = s.dot(p) * inv;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = s.cross(e1);
    let v = d.dot(q) * inv;
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let x = e2.dot(q) * inv;
    (x > 0.0).then_some(x)
}

impl SceneFace {
    /// Its plane's normal; None for a curved face, which has no plane
    /// for tools to draw on.
    pub fn flat_normal(&self) -> Option<DVec3> {
        self.curved.is_none().then_some(self.normal)
    }

    /// The outer loop's points in space.
    pub fn outer_points(&self) -> Vec<DVec3> {
        match &self.curved {
            Some(c) => c.outer.clone(),
            None => self
                .outer
                .iter()
                .map(|q| self.origin + self.u * q.x + self.v * q.y)
                .collect(),
        }
    }

    /// The face for crossing tests (`prism_ops::intersect`). Not for a
    /// curved face.
    pub fn flat(&self) -> prism_ops::intersect::Flat {
        prism_ops::intersect::Flat {
            origin: self.origin,
            u: self.u,
            v: self.v,
            normal: self.normal,
            outer: self.outer.clone(),
            holes: self.holes.clone(),
            lo: self.lo,
            hi: self.hi,
        }
    }

    fn to_2d(&self, p: DVec3) -> DVec2 {
        let d = p - self.origin;
        DVec2::new(d.dot(self.u), d.dot(self.v))
    }

    /// Where the ray hits this face (distance along it), if it does.
    pub fn hit(&self, o: DVec3, d: DVec3) -> Option<f64> {
        if let Some(c) = &self.curved {
            if !ray_box(o, d, self.lo, self.hi) {
                return None;
            }
            let prism_geom::Surface::Cylinder(cyl) = c.surface else {
                return c.hit_turned(o, d);
            };
            return cyl
                .ray_hits(o, d)
                .into_iter()
                .filter(|t| *t > 0.0)
                .find(|t| c.unrolled(&cyl, o + d * *t).iter().any(|q| self.inside(*q)));
        }
        let den = self.normal.dot(d);
        if den.abs() < prism_math::tol::GUARD || !ray_box(o, d, self.lo, self.hi) {
            return None;
        }
        let t = (self.origin - o).dot(self.normal) / den;
        if t <= 0.0 {
            return None;
        }
        let q = self.to_2d(o + d * t);
        self.inside(q).then_some(t)
    }

    fn inside(&self, q: DVec2) -> bool {
        point_in_polygon(q, &self.outer) != Inside::Outside
            && self
                .holes
                .iter()
                .all(|h| point_in_polygon(q, h) != Inside::Inside)
    }
}

/// A slab test, slightly widened so faces lying in the box's own walls pass.
fn ray_box(o: DVec3, d: DVec3, lo: DVec3, hi: DVec3) -> bool {
    let pad = (hi - lo).max_element() * 1e-9 + 1e-300;
    let (lo, hi) = (lo - DVec3::splat(pad), hi + DVec3::splat(pad));
    let mut t0 = 0.0f64;
    let mut t1 = f64::INFINITY;
    for k in 0..3 {
        if d[k].abs() < prism_math::tol::NONZERO {
            if o[k] < lo[k] || o[k] > hi[k] {
                return false;
            }
            continue;
        }
        let a = (lo[k] - o[k]) / d[k];
        let b = (hi[k] - o[k]) / d[k];
        t0 = t0.max(a.min(b));
        t1 = t1.min(a.max(b));
        if t0 > t1 {
            return false;
        }
    }
    true
}

/// One edge, with the normals of the faces that use it (for the profile pass).
#[derive(Clone, Debug)]
pub struct SceneEdge {
    pub id: EdgeId,
    pub va: VertexId,
    pub vb: VertexId,
    pub a: DVec3,
    pub b: DVec3,
    /// An arc's drawn points between `a` and `b` (empty for a line).
    pub mid: Vec<DVec3>,
    /// The exact curve, walked from `a` to `b`.
    pub curve: prism_geom::Curve,
    /// The first two faces' normals; `None` where there are fewer faces.
    pub normals: [Option<DVec3>; 2],
    /// The first two faces that use it.
    pub faces: [Option<FaceId>; 2],
    /// The first two of its faces that are curved. Where more than two
    /// faces meet (a box top cut into a cylinder wall), `faces` may hold
    /// flat ones only, but the curved ones are its own as well.
    pub curved: [Option<FaceId>; 2],
    /// Drawn faded: outside the open group.
    pub faded: bool,
    /// A hidden object shown by View > Hidden Geometry: drawn dashed.
    pub ghost: bool,
    /// A soft edge (Exact Curves 4c): drawn as a ghost, and left out of
    /// the scene unless View > Hidden Geometry is on ([`Scene::drop_soft`]).
    pub soft: bool,
}

impl SceneEdge {
    /// The two faces it is drawn against as its own (which never hide
    /// it): its curved faces first, then the rest of `faces`. A flat face
    /// never hides a line lying in its plane anyway, but a curved one,
    /// drawn as flat facets, strays in front of its own edge.
    pub fn own_faces(&self) -> [Option<FaceId>; 2] {
        let mut out = [None; 2];
        let mut k = 0;
        for f in self.curved.iter().chain(&self.faces).flatten() {
            if k < 2 && !out.contains(&Some(*f)) {
                out[k] = Some(*f);
                k += 1;
            }
        }
        out
    }

    /// The straight pieces it is drawn and picked with, from `a` to `b`.
    pub fn segments(&self) -> impl Iterator<Item = (DVec3, DVec3)> + '_ {
        let pts = std::iter::once(self.a)
            .chain(self.mid.iter().copied())
            .chain(std::iter::once(self.b));
        pts.clone().zip(pts.skip(1))
    }
}

/// The display triangles of all faces: one vertex per face corner, so every
/// face shades flat with its own normal.
#[derive(Clone, Debug, Default)]
pub struct Mesh {
    pub positions: Vec<DVec3>,
    pub normals: Vec<DVec3>,
    /// Each corner's place on a texture, in metres (Basic Materials part
    /// 2): a flat face's placement, a curved face's surface unrolled. Its
    /// material's texture size turns it into repeats.
    pub uvs: Vec<DVec2>,
    /// Which face (index into `Scene::faces`) each vertex belongs to.
    pub faces: Vec<u32>,
    pub indices: Vec<u32>,
}

#[derive(Clone, Debug)]
pub struct Scene {
    pub faces: Vec<SceneFace>,
    pub face_index: BTreeMap<FaceId, usize>,
    pub edges: Vec<SceneEdge>,
    pub edge_index: BTreeMap<EdgeId, usize>,
    pub vertices: Vec<(VertexId, DVec3)>,
    /// The vertices drawn faded: outside the open group (View & Materials
    /// Polish part 2).
    pub faded_vertices: BTreeSet<VertexId>,
    pub mesh: Mesh,
    pub bounds: Option<(DVec3, DVec3)>,
    pub tol: Tol,
    /// The guides, if they are shown (hidden guides are left out, so they
    /// cost nothing: PLAN 1.14).
    pub guides: Vec<(GuideId, Guide)>,
    /// Whether faces hide what is behind them from picking and snapping
    /// (not in X-ray or Wireframe), and whether they can be picked at all
    /// (not in Wireframe). Set from the view style (PLAN 1.14).
    pub faces_hide: bool,
    pub faces_pick: bool,
    /// Whether materials and their textures are drawn (from the view
    /// style): only then are see-through faces see-through.
    pub materials_shown: bool,
    pub textures_shown: bool,
    /// The model vertex of each mesh corner (for cheap rigid previews).
    pub mesh_vertex_ids: Vec<VertexId>,
    /// Who owns the faces, edges and points merged in from other models
    /// (groups): their ids are at or above [`FOREIGN`], and the owner is a
    /// number the caller chose. The model's own ids are not listed.
    pub face_owner: BTreeMap<FaceId, u32>,
    pub edge_owner: BTreeMap<EdgeId, u32>,
    pub vertex_owner: BTreeMap<VertexId, u32>,
    /// The colours of the materials faces use (filled by whoever knows the
    /// document's materials; a face whose material is missing is drawn
    /// Default).
    pub palette: BTreeMap<MaterialId, Rgba>,
    /// The textures of the textured materials faces use (Basic Materials
    /// part 2), filled the same way.
    pub textures: BTreeMap<MaterialId, SceneTexture>,
    /// Set when a section plane cut this scene ([`Scene::cut_by`]).
    pub cut: Option<crate::section::SectionCut>,
}

/// A textured material's image, ready to draw.
#[derive(Clone, Debug)]
pub struct SceneTexture {
    /// The image's id: materials sharing an image share one upload.
    pub key: String,
    /// One copy's width and height in the model (metres).
    pub size: [f64; 2],
    pub width: u32,
    pub height: u32,
    /// sRGB with straight alpha, row by row from the top.
    pub rgba: std::sync::Arc<Vec<u8>>,
    /// Drawn instead of the image by the Shaded style without textures.
    pub average: Rgba,
    /// Whether any pixel is see-through.
    pub clear: bool,
}

fn paint_of(f: &prism_topo::Face) -> [Option<MaterialId>; 2] {
    [f.paint.front, f.paint.back]
}

/// Ids merged in from other models start here, clear of a model's own.
pub const FOREIGN: u32 = 1 << 31;

thread_local! {
    /// Where this thread counts the faces it draws, when something long
    /// (an export) wants to show its progress.
    static FACES_DRAWN: std::cell::RefCell<Option<std::sync::Arc<std::sync::atomic::AtomicU64>>> =
        const { std::cell::RefCell::new(None) };
}

/// Count every face this thread draws into `counter` from now on (None to
/// stop), so a long export can show how far it is. Only a count: what is
/// drawn is the same either way.
pub fn count_faces_into(counter: Option<std::sync::Arc<std::sync::atomic::AtomicU64>>) {
    FACES_DRAWN.with(|c| *c.borrow_mut() = counter);
}

impl Scene {
    pub fn build(model: &Model) -> Scene {
        Self::build_with(model, true)
    }

    /// The scene, with or without the guides.
    pub fn build_with(model: &Model, show_guides: bool) -> Scene {
        let mut s = Scene {
            faces: Vec::new(),
            face_index: BTreeMap::new(),
            edges: Vec::new(),
            edge_index: BTreeMap::new(),
            vertices: Vec::new(),
            faded_vertices: BTreeSet::new(),
            mesh: Mesh::default(),
            bounds: model.bbox(),
            tol: model.tol(),
            mesh_vertex_ids: Vec::new(),
            face_owner: BTreeMap::new(),
            edge_owner: BTreeMap::new(),
            vertex_owner: BTreeMap::new(),
            palette: BTreeMap::new(),
            textures: BTreeMap::new(),
            cut: None,
            faces_hide: true,
            faces_pick: true,
            materials_shown: true,
            textures_shown: true,
            guides: if show_guides {
                model.guides().map(|(id, g)| (id, *g)).collect()
            } else {
                Vec::new()
            },
        };
        let edge_faces = model.edge_faces();
        let counter = FACES_DRAWN.with(|c| c.borrow().clone());
        for (id, f) in model.faces() {
            if let Some(c) = &counter {
                c.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }
            if f.surface.is_curved() {
                let at = s.mesh.uvs.len();
                if let prism_geom::Surface::Cylinder(c) = f.surface {
                    s.add_curved(model, id, f, c);
                } else {
                    s.add_turned(model, id, f);
                }
                // Its texture as Position Texture placed it.
                if let Some(d) = f.paint.place {
                    for q in &mut s.mesh.uvs[at..] {
                        *q = d.transform_point2(*q);
                    }
                }
                continue;
            }
            let Some(&plane) = f.plane() else { continue };
            let frame = plane.frame();
            let (u, v) = if frame.normal.dot(plane.normal) >= 0.0 {
                (frame.u, frame.v)
            } else {
                // Keep u × v along the face's own normal.
                (frame.v, frame.u)
            };
            // Arcs give their drawn points; each point belongs to the vertex
            // its side starts at (for moving previews).
            let loops = model.face_loop_points(f);
            let pts: Vec<DVec3> = loops.iter().flatten().copied().collect();
            let mut owners: Vec<VertexId> = Vec::with_capacity(pts.len());
            for (k, l) in f.loops().enumerate() {
                let edges = f.loop_edge_ids(k);
                for (i, v) in l.iter().enumerate() {
                    owners.push(*v);
                    let inner = edges.get(i).and_then(|e| model.edge(*e)).map_or(0, |e| {
                        e.curve
                            .inner_points(model.vertex(e.a), model.vertex(e.b))
                            .len()
                    });
                    owners.extend(std::iter::repeat_n(*v, inner));
                }
            }
            let (mut lo, mut hi) = (pts[0], pts[0]);
            for p in &pts {
                lo = lo.min(*p);
                hi = hi.max(*p);
            }
            let mut face = SceneFace {
                id,
                paint: paint_of(f),
                inherited: None,
                cap: false,
                hidden: false,
                normal: plane.normal,
                origin: plane.origin,
                u,
                v,
                outer: Vec::new(),
                holes: Vec::new(),
                lo,
                hi,
                tris: 0..0,
                faded: false,
                curved: None,
            };
            face.outer = loops[0].iter().map(|p| face.to_2d(*p)).collect();
            face.holes = loops[1..]
                .iter()
                .map(|h| h.iter().map(|p| face.to_2d(*p)).collect())
                .collect();
            let start = s.mesh.indices.len() as u32;
            let base = s.mesh.positions.len() as u32;
            s.mesh.positions.extend_from_slice(&pts);
            s.mesh_vertex_ids.extend(owners);
            s.mesh
                .normals
                .extend(std::iter::repeat_n(plane.normal, pts.len()));
            let map = f
                .texture_map()
                .unwrap_or_else(|| prism_topo::UvMap::default_for(&plane));
            s.mesh.uvs.extend(pts.iter().map(|p| map.at(*p)));
            s.mesh
                .faces
                .extend(std::iter::repeat_n(s.faces.len() as u32, pts.len()));
            for t in triangulate(&face.outer, &face.holes) {
                s.mesh.indices.extend(t.iter().map(|&i| base + i as u32));
            }
            face.tris = start..s.mesh.indices.len() as u32;
            s.face_index.insert(id, s.faces.len());
            s.faces.push(face);
        }
        for (id, e) in model.edges() {
            let mid = model.vertex(e.a).lerp(model.vertex(e.b), 0.5);
            let mut fs: Vec<FaceId> = edge_faces.get(&id).cloned().unwrap_or_default();
            // Which way each face walks the edge: two faces that agree on
            // which side is out walk it opposite ways. A face walking it
            // the same way as the first is reversed against it (purple), so
            // its normal is turned back for the profile pass: a reversed
            // face is not a fold (owner, 2026-11-25).
            let walks = |f: FaceId| {
                model
                    .face(f)
                    .and_then(|x| {
                        (0..x.loops().count()).find_map(|k| x.loop_edges(k).find(|s| s.edge == id))
                    })
                    .map(|s| s.from == e.a)
            };
            let reference = fs.first().copied();
            let first = reference.and_then(walks);
            let normal = |f: FaceId| {
                let n = model.face(f).map(|x| x.surface.normal_at(mid))?;
                let against = Some(f) != reference && first.is_some() && walks(f) == first;
                Some(if against { -n } else { n })
            };
            // An edge with three or more faces (View & Materials Polish
            // part 2): around the edge, the faces leave one widest gap.
            // The edge is an outline exactly when the faces seen from the
            // eye all lie to one side of it, which depends only on the two
            // faces either side of that gap: they go first, with normals
            // turned out into the gap, so the two-face rule decides. With
            // no gap of half a turn or more, no view sees them all on one
            // side: the two normals are made equal, never an outline.
            let mut pair: Option<[DVec3; 2]> = None;
            if fs.len() > 2 {
                let (pa, pb) = (model.vertex(e.a), model.vertex(e.b));
                let axis = (pb - pa).normalize_or_zero();
                // Each face's direction into itself, square to the edge:
                // its loops wind counter-clockwise about its normal, so the
                // face lies left of the way it walks the edge.
                let into: Vec<(FaceId, DVec3)> = fs
                    .iter()
                    .filter_map(|&f| {
                        let n = model.face(f)?.surface.normal_at(mid);
                        let walk = if walks(f)? { axis } else { -axis };
                        Some((f, n.cross(walk).normalize_or_zero()))
                    })
                    .filter(|(_, d)| *d != DVec3::ZERO)
                    .collect();
                if into.len() == fs.len() && axis != DVec3::ZERO {
                    let u = into[0].1;
                    let w = axis.cross(u);
                    let mut around: Vec<(f64, FaceId, DVec3)> = into
                        .iter()
                        .map(|&(f, d)| (d.dot(w).atan2(d.dot(u)), f, d))
                        .collect();
                    around.sort_by(|a, b| a.0.total_cmp(&b.0));
                    let k = around.len();
                    // The gap from face i, turning forward, to face i + 1.
                    let gap = |i: usize| {
                        let next = around[(i + 1) % k].0;
                        let g = next - around[i].0;
                        if i + 1 == k {
                            g + std::f64::consts::TAU
                        } else {
                            g
                        }
                    };
                    let widest = (0..k)
                        .max_by(|&i, &j| gap(i).total_cmp(&gap(j)))
                        .unwrap_or(0);
                    let (a, b) = (around[widest], around[(widest + 1) % k]);
                    let na = axis.cross(a.2);
                    let nb = if gap(widest) >= std::f64::consts::PI {
                        b.2.cross(axis)
                    } else {
                        na
                    };
                    fs.retain(|f| *f != a.1 && *f != b.1);
                    fs.splice(0..0, [a.1, b.1]);
                    pair = Some([na, nb]);
                }
            }
            let fid = |k: usize| fs.get(k).copied();
            let n = |k: usize| fid(k).and_then(normal);
            let mut bent = fs
                .iter()
                .copied()
                .filter(|f| model.face(*f).is_some_and(|x| x.is_curved()));
            s.edge_index.insert(id, s.edges.len());
            s.edges.push(SceneEdge {
                id,
                va: e.a,
                vb: e.b,
                a: model.vertex(e.a),
                b: model.vertex(e.b),
                mid: e.curve.inner_points(model.vertex(e.a), model.vertex(e.b)),
                curve: e.curve.clone(),
                normals: pair.map_or([n(0), n(1)], |p| p.map(Some)),
                faces: [fid(0), fid(1)],
                curved: [bent.next(), bent.next()],
                faded: false,
                // A hidden edge goes the way a soft one does.
                ghost: e.soft || e.hidden,
                soft: e.soft || e.hidden,
            });
        }
        for f in &mut s.faces {
            if model.face(f.id).is_some_and(|x| x.hidden) {
                f.hidden = true;
                f.faded = true;
            }
        }
        s.smooth_normals(model, &edge_faces);
        s.vertices = model.vertices().collect();
        s
    }

    /// Leave soft and hidden edges and hidden faces out: nothing draws,
    /// picks or snaps to them (View > Hidden Geometry keeps them, drawn as
    /// ghosts). A hidden face's triangles stay in the mesh, unused.
    pub fn drop_soft(&mut self) {
        if self.faces.iter().any(|f| f.hidden) {
            self.faces.retain(|f| !f.hidden);
            self.face_index = self
                .faces
                .iter()
                .enumerate()
                .map(|(i, f)| (f.id, i))
                .collect();
        }
        if !self.edges.iter().any(|e| e.soft) {
            return;
        }
        self.edges.retain(|e| !e.soft);
        self.edge_index = self
            .edges
            .iter()
            .enumerate()
            .map(|(i, e)| (e.id, i))
            .collect();
    }

    /// Shading runs across smooth edges: where faces meet along one, their
    /// points there share one normal, the average of theirs.
    fn smooth_normals(&mut self, model: &Model, edge_faces: &BTreeMap<EdgeId, Vec<FaceId>>) {
        // Points of each face, by exact position.
        let key = |p: DVec3| p.to_array().map(f64::to_bits);
        let mut at: BTreeMap<(usize, [u64; 3]), Vec<usize>> = BTreeMap::new();
        let mut parent: Vec<usize> = (0..self.mesh.positions.len()).collect();
        fn root(parent: &mut [usize], i: usize) -> usize {
            let mut r = i;
            while parent[r] != r {
                r = parent[r];
            }
            parent[i] = r;
            r
        }
        let mut any = false;
        for (id, e) in model.edges().filter(|(_, e)| e.smooth) {
            let Some([fa, fb]) = edge_faces.get(&id).and_then(|f| {
                let fa = *self.face_index.get(f.first()?)?;
                let fb = *self.face_index.get(f.get(1)?)?;
                Some([fa, fb])
            }) else {
                continue;
            };
            if at.is_empty() {
                for (i, (p, f)) in self.mesh.positions.iter().zip(&self.mesh.faces).enumerate() {
                    at.entry((*f as usize, key(*p))).or_default().push(i);
                }
            }
            let (pa, pb) = (model.vertex(e.a), model.vertex(e.b));
            let pts = std::iter::once(pa)
                .chain(e.curve.inner_points(pa, pb))
                .chain(std::iter::once(pb));
            for p in pts {
                let k = key(p);
                let (Some(xs), Some(ys)) = (at.get(&(fa, k)), at.get(&(fb, k))) else {
                    continue;
                };
                for &x in xs.iter().chain(ys) {
                    let (rx, r0) = (root(&mut parent, x), root(&mut parent, xs[0]));
                    parent[rx] = r0;
                    any = true;
                }
            }
        }
        if !any {
            return;
        }
        let mut sum: BTreeMap<usize, DVec3> = BTreeMap::new();
        let roots: Vec<usize> = (0..parent.len()).map(|i| root(&mut parent, i)).collect();
        for (r, n) in roots.iter().zip(&self.mesh.normals) {
            *sum.entry(*r).or_default() += *n;
        }
        for (r, n) in roots.iter().zip(&mut self.mesh.normals) {
            *n = sum[r].normalize_or_zero();
        }
    }

    /// A curved face: its loops unrolled, triangulated so every triangle
    /// lies on the surface, with the surface's normal at every point (so
    /// it shades round).
    fn add_curved(
        &mut self,
        model: &Model,
        id: FaceId,
        f: &prism_topo::Face,
        c: prism_geom::Cylinder,
    ) {
        let loops: Vec<Vec<(DVec3, DVec2)>> =
            (0..=f.holes.len()).map(|k| model.unrolled(f, k)).collect();
        let pts: Vec<DVec3> = loops.iter().flatten().map(|x| x.0).collect();
        let Some(&first) = pts.first() else { return };
        // Each point belongs to the vertex its side starts at.
        let mut owners: Vec<VertexId> = Vec::with_capacity(pts.len());
        for (k, l) in f.loops().enumerate() {
            let edges = f.loop_edge_ids(k);
            for (i, v) in l.iter().enumerate() {
                owners.push(*v);
                let inner = edges.get(i).and_then(|e| model.edge(*e)).map_or(0, |e| {
                    e.curve
                        .inner_points(model.vertex(e.a), model.vertex(e.b))
                        .len()
                });
                owners.extend(std::iter::repeat_n(*v, inner));
            }
        }
        let (mut lo, mut hi) = (first, first);
        for p in &pts {
            lo = lo.min(*p);
            hi = hi.max(*p);
        }
        let flat = |l: &Vec<(DVec3, DVec2)>| l.iter().map(|x| x.1).collect::<Vec<_>>();
        let frame = prism_math::Plane::new(c.origin, c.axis).frame();
        let mut face = SceneFace {
            id,
            paint: paint_of(f),
            inherited: None,
            cap: false,
            hidden: false,
            normal: c.normal_at(first),
            origin: c.origin,
            u: frame.u,
            v: frame.v,
            outer: flat(&loops[0]),
            holes: loops[1..].iter().map(flat).collect(),
            lo,
            hi,
            tris: 0..0,
            faded: false,
            curved: Some(Curved {
                surface: prism_geom::Surface::Cylinder(c),
                start: first,
                outer: loops[0].iter().map(|x| x.0).collect(),
                tris: Vec::new(),
            }),
        };
        let start = self.mesh.indices.len() as u32;
        let base = self.mesh.positions.len() as u32;
        // The unrolled points, and the triangles over them. A face with a
        // hole is not zipped band by band, so a triangle can join points
        // far round the cylinder, whose flat chord cuts through it (owner,
        // 2026-11-25: a wall with a box intersected through it drew as a
        // fan across its inside): such triangles are split until no side
        // turns more than a step, each new point put on the surface.
        let mut flat_pts: Vec<DVec2> = loops.iter().flatten().map(|x| x.1).collect();
        let mut all_pts = pts.clone();

        let r0 = (first - c.axis_point(first)).normalize_or_zero();
        let w0 = c.axis.cross(r0);
        let lift = |q: DVec2| {
            let t = q.x / c.radius;
            c.origin + c.axis * q.y + (r0 * t.cos() + w0 * t.sin()) * c.radius
        };
        let step = c.radius * std::f64::consts::TAU / 64.0;
        let mut tris = crate::tess::triangulate_unrolled(&face.outer, &face.holes);
        if !f.holes.is_empty() {
            let had = flat_pts.len();
            tris = crate::tess::in_columns(&mut flat_pts, tris, step);
            for q in &flat_pts[had..] {
                all_pts.push(lift(*q));
                owners.push(VertexId(u32::MAX));
            }
        }
        self.mesh.positions.extend_from_slice(&all_pts);
        self.mesh_vertex_ids.extend(owners);
        self.mesh
            .normals
            .extend(all_pts.iter().map(|p| c.normal_at(*p)));
        // Unrolled is θ·r from the first corner, with no jump at the seam;
        // texture coordinates count θ from the surface's own frame.
        if let Some(rev) = f.surface.revolution() {
            let k = loops[0][0].1;
            let theta0 = rev.param(first).0 - k.x / c.radius;
            let at = turned_texture(&rev, f);
            self.mesh.uvs.extend(
                all_pts
                    .iter()
                    .zip(&flat_pts)
                    .map(|(p, q)| at(theta0 + q.x / c.radius, rev.param(*p).1)),
            );
        } else {
            self.mesh
                .uvs
                .extend(std::iter::repeat_n(DVec2::ZERO, all_pts.len()));
        }
        self.mesh
            .faces
            .extend(std::iter::repeat_n(self.faces.len() as u32, all_pts.len()));
        for mut t in tris {
            // Unrolled, counter-clockwise turns about the outward normal.
            if !c.outward {
                t.swap(1, 2);
            }
            self.mesh.indices.extend(t.iter().map(|&i| base + i as u32));
        }
        face.tris = start..self.mesh.indices.len() as u32;
        self.face_index.insert(id, self.faces.len());
        self.faces.push(face);
    }

    /// A cone, sphere or torus face (Exact Curves 5b): drawn from a grid on
    /// the surface (`tess::turned`), with the surface's normals.
    fn add_turned(&mut self, model: &Model, id: FaceId, f: &prism_topo::Face) {
        if let Some(p) = f.surface.patch()
            && model.is_trimmed(f)
        {
            // A freeform face cut from its patch (Solids & CAD part 3):
            // its (u, v) region, triangulated.
            let Some(t) = crate::tess::trimmed(model, f) else {
                return;
            };
            let uvs = t.params.clone();
            let frame = (p.surface.eval(p.u.0, p.v.0), DVec3::X, DVec3::Y);
            let loops: Vec<Vec<DVec2>> = (0..f.loops().count())
                .map(|k| model.patch_loop(f, k).into_iter().map(|x| x.1).collect())
                .collect();
            let (outer, holes) = (loops[0].clone(), loops[1..].to_vec());
            self.add_grid(model, id, f, t, frame, (outer, holes), uvs);
            return;
        }
        if let Some(p) = f.surface.patch() {
            // A freeform face: its own grid, and (u, v) for its flat frame.
            let t = crate::tess::patch(p);
            let uvs = t.params.clone();
            let frame = (p.surface.eval(p.u.0, p.v.0), DVec3::X, DVec3::Y);
            let ring = vec![
                DVec2::new(p.u.0, p.v.0),
                DVec2::new(p.u.1, p.v.0),
                DVec2::new(p.u.1, p.v.1),
                DVec2::new(p.u.0, p.v.1),
            ];
            self.add_grid(model, id, f, t, frame, (ring, Vec::new()), uvs);
            return;
        }
        let Some(t) = crate::tess::turned(model, f) else {
            return;
        };
        let rev = f.surface.revolution().expect("a turned surface");
        let flat =
            |k: usize| -> Vec<DVec2> { model.param_loop(f, k).into_iter().map(|x| x.1).collect() };
        let at = turned_texture(&rev, f);
        let uvs = t.params.iter().map(|q| at(q.x, q.y)).collect();
        let flats = (flat(0), (1..=f.holes.len()).map(flat).collect());
        self.add_grid(model, id, f, t, (rev.origin, rev.u, rev.v), flats, uvs);
    }

    /// A curved face drawn from a grid of points on its surface. `frame`
    /// and `flats` are its loops laid out flat (for tools that ask), `uvs`
    /// each point's texture place in metres.
    #[allow(clippy::too_many_arguments)]
    fn add_grid(
        &mut self,
        model: &Model,
        id: FaceId,
        f: &prism_topo::Face,
        t: crate::tess::Turned,
        frame: (DVec3, DVec3, DVec3),
        flats: (Vec<DVec2>, Vec<Vec<DVec2>>),
        uvs: Vec<DVec2>,
    ) {
        let Some(&first) = t.points.first() else {
            return;
        };
        let (mut lo, mut hi) = (first, first);
        for p in &t.points {
            lo = lo.min(*p);
            hi = hi.max(*p);
        }
        let outer: Vec<DVec3> = model.loop_points(f, 0);
        let start = outer.first().copied().unwrap_or(first);
        let mut face = SceneFace {
            id,
            paint: paint_of(f),
            inherited: None,
            cap: false,
            hidden: false,
            normal: f.surface.normal_at(start),
            origin: frame.0,
            u: frame.1,
            v: frame.2,
            outer: flats.0,
            holes: flats.1,
            lo,
            hi,
            tris: 0..0,
            faded: false,
            curved: Some(Curved {
                surface: f.surface.clone(),
                start,
                outer,
                tris: t.tris.iter().map(|x| x.map(|i| t.points[i])).collect(),
            }),
        };
        let start_index = self.mesh.indices.len() as u32;
        let base = self.mesh.positions.len() as u32;
        // The grid's points belong to the face's first corner (a moving
        // preview takes a face whole or not at all).
        let owner = f.outer[0];
        self.mesh.positions.extend_from_slice(&t.points);
        self.mesh_vertex_ids
            .extend(std::iter::repeat_n(owner, t.points.len()));
        self.mesh.normals.extend_from_slice(&t.normals);
        self.mesh.uvs.extend(uvs);
        self.mesh
            .faces
            .extend(std::iter::repeat_n(self.faces.len() as u32, t.points.len()));
        for tri in &t.tris {
            self.mesh
                .indices
                .extend(tri.iter().map(|&i| base + i as u32));
        }
        face.tris = start_index..self.mesh.indices.len() as u32;
        self.face_index.insert(id, self.faces.len());
        self.faces.push(face);
    }

    /// The scene with the vertices `moving` sent through a rigid motion
    /// (`f` for points, `nf` for directions), without rebuilding or
    /// triangulating anything. None unless every face and edge moves whole
    /// or not at all; then the caller rebuilds. This makes Move and Rotate
    /// previews of whole bodies cheap on big models.
    pub fn rigidly_moved(
        &self,
        moving: &BTreeSet<VertexId>,
        f: impl Fn(DVec3) -> DVec3,
        nf: impl Fn(DVec3) -> DVec3,
    ) -> Option<Scene> {
        let mut s = self.clone();
        // Edges: whole or not at all.
        for e in &mut s.edges {
            match (moving.contains(&e.va), moving.contains(&e.vb)) {
                (true, true) => {
                    e.a = f(e.a);
                    e.b = f(e.b);
                    for q in &mut e.mid {
                        *q = f(*q);
                    }
                    for n in e.normals.iter_mut().flatten() {
                        *n = nf(*n);
                    }
                }
                (false, false) => {}
                _ => return None,
            }
        }
        // Faces: a face moves if its edges did; check its vertices.
        let mut moved_face = vec![false; s.faces.len()];
        for (k, face) in s.faces.iter_mut().enumerate() {
            let r = face.tris.clone();
            let first = s.mesh.indices.get(r.start as usize).copied();
            let Some(first) = first else { continue };
            let on = moving.contains(&self.mesh_vertex_id(first)?);
            // Every corner of the face must agree.
            for &i in &s.mesh.indices[r.start as usize..r.end as usize] {
                if moving.contains(&self.mesh_vertex_id(i)?) != on {
                    return None;
                }
            }
            if on {
                moved_face[k] = true;
                face.origin = f(face.origin);
                face.u = nf(face.u);
                face.v = nf(face.v);
                face.normal = nf(face.normal);
                if let Some(c) = &mut face.curved {
                    c.surface = c.surface.mapped(&f, &nf);
                    for t in &mut c.tris {
                        *t = t.map(&f);
                    }
                    c.start = f(c.start);
                    c.outer.iter_mut().for_each(|q| *q = f(*q));
                }
            }
        }
        for i in 0..s.mesh.positions.len() {
            if moved_face[s.mesh.faces[i] as usize] {
                s.mesh.positions[i] = f(s.mesh.positions[i]);
                s.mesh.normals[i] = nf(s.mesh.normals[i]);
            }
        }
        // Each moved face's box, from its corners.
        let mut boxes: Vec<Option<(DVec3, DVec3)>> = vec![None; s.faces.len()];
        for (i, p) in s.mesh.positions.iter().enumerate() {
            let k = s.mesh.faces[i] as usize;
            if moved_face[k] {
                let b = boxes[k].get_or_insert((*p, *p));
                *b = (b.0.min(*p), b.1.max(*p));
            }
        }
        for (k, b) in boxes.into_iter().enumerate() {
            if let Some((lo, hi)) = b {
                s.faces[k].lo = lo;
                s.faces[k].hi = hi;
            }
        }
        for (id, p) in &mut s.vertices {
            if moving.contains(id) {
                *p = f(*p);
            }
        }
        let mut it = s.vertices.iter().map(|(_, p)| *p);
        s.bounds = it
            .next()
            .map(|first| it.fold((first, first), |(lo, hi), p| (lo.min(p), hi.max(p))));
        Some(s)
    }

    /// Open edges (one face) of different pieces that lie on each other,
    /// as where two mirrored halves of a component meet, are one edge
    /// between both faces: each copy takes the other's face as its second.
    /// Drawn alone, each was an outline (thick, as any edge with one face)
    /// and the other half's face counted as a stranger, hiding it by a
    /// hair at grazing angles (owner, 2026-11-25: the centre line between
    /// two halves jittered while orbiting low).
    pub fn join_open_edges(&mut self) {
        let cell = (self.tol.dist * 64.0).max(f64::MIN_POSITIVE);
        let key = |p: DVec3| {
            let q = (p / cell).round();
            (q.x as i64, q.y as i64, q.z as i64)
        };
        type Cell = (i64, i64, i64);
        let mut by_ends: BTreeMap<(Cell, Cell), Vec<usize>> = BTreeMap::new();
        for (i, e) in self.edges.iter().enumerate() {
            if e.faces[0].is_none() || e.faces[1].is_some() {
                continue;
            }
            let (ka, kb) = (key(e.a), key(e.b));
            by_ends.entry((ka.min(kb), ka.max(kb))).or_default().push(i);
        }
        // The same line, or the same arc (its drawn points the same, in
        // either order).
        let same_path = |x: &SceneEdge, y: &SceneEdge| {
            let near = |p: &DVec3, q: &DVec3| p.distance(*q) <= cell;
            let forward = x.mid.iter().zip(&y.mid).all(|(p, q)| near(p, q));
            let backward = x
                .mid
                .iter()
                .zip(y.mid.iter().rev())
                .all(|(p, q)| near(p, q));
            x.mid.len() == y.mid.len() && (forward || backward)
        };
        for group in by_ends.values() {
            // Exactly two copies, of different faces: one edge between
            // them. More than two is left as it is.
            let [i, j] = group.as_slice() else {
                continue;
            };
            let (x, y) = (&self.edges[*i], &self.edges[*j]);
            if x.faces[0] == y.faces[0] || !same_path(x, y) {
                continue;
            }
            let (fx, nx) = (x.faces[0], x.normals[0]);
            let (fy, ny) = (y.faces[0], y.normals[0]);
            let (cx, cy) = (x.curved[0], y.curved[0]);
            self.edges[*i].faces[1] = fy;
            self.edges[*i].normals[1] = ny;
            self.edges[*j].faces[1] = fx;
            self.edges[*j].normals[1] = nx;
            self.edges[*i].curved = if cx.is_some() { [cx, cy] } else { [cy, None] };
            self.edges[*j].curved = if cy.is_some() { [cy, cx] } else { [cx, None] };
        }
    }

    /// Merge another model's scene in (a group's geometry, already in
    /// world coordinates), with new ids at or above [`FOREIGN`] and owned by
    /// `owner`. Its guides are left out: guides belong to the open group.
    pub fn merge(&mut self, other: Scene, owner: u32, faded: bool) {
        let f0 = self
            .face_owner
            .keys()
            .next_back()
            .map_or(FOREIGN, |k| k.0 + 1);
        let e0 = self
            .edge_owner
            .keys()
            .next_back()
            .map_or(FOREIGN, |k| k.0 + 1);
        let v0 = self
            .vertex_owner
            .keys()
            .next_back()
            .map_or(FOREIGN, |k| k.0 + 1);
        let fmap: BTreeMap<FaceId, FaceId> = other
            .faces
            .iter()
            .enumerate()
            .map(|(i, f)| (f.id, FaceId(f0 + i as u32)))
            .collect();
        let vmap: BTreeMap<VertexId, VertexId> = other
            .vertices
            .iter()
            .enumerate()
            .map(|(i, (v, _))| (*v, VertexId(v0 + i as u32)))
            .collect();
        let face_base = self.faces.len() as u32;
        let index_base = self.mesh.indices.len() as u32;
        let corner_base = self.mesh.positions.len() as u32;
        for mut f in other.faces {
            f.id = fmap[&f.id];
            f.tris = f.tris.start + index_base..f.tris.end + index_base;
            f.faded = faded || f.hidden;
            self.face_owner.insert(f.id, owner);
            self.face_index.insert(f.id, self.faces.len());
            self.faces.push(f);
        }
        for (i, mut e) in other.edges.into_iter().enumerate() {
            e.id = EdgeId(e0 + i as u32);
            e.va = vmap.get(&e.va).copied().unwrap_or(e.va);
            e.vb = vmap.get(&e.vb).copied().unwrap_or(e.vb);
            e.faces = e.faces.map(|f| f.and_then(|f| fmap.get(&f).copied()));
            e.curved = e.curved.map(|f| f.and_then(|f| fmap.get(&f).copied()));
            e.faded = faded;
            self.edge_owner.insert(e.id, owner);
            self.edge_index.insert(e.id, self.edges.len());
            self.edges.push(e);
        }
        for (v, p) in other.vertices {
            let id = vmap[&v];
            self.vertex_owner.insert(id, owner);
            if faded {
                self.faded_vertices.insert(id);
            }
            self.vertices.push((id, p));
        }
        self.palette.extend(other.palette);
        self.textures.extend(other.textures);
        self.mesh.positions.extend(other.mesh.positions);
        self.mesh.normals.extend(other.mesh.normals);
        self.mesh.uvs.extend(other.mesh.uvs);
        self.mesh
            .faces
            .extend(other.mesh.faces.into_iter().map(|k| k + face_base));
        self.mesh
            .indices
            .extend(other.mesh.indices.into_iter().map(|i| i + corner_base));
        self.mesh_vertex_ids.extend(
            other
                .mesh_vertex_ids
                .into_iter()
                .map(|v| vmap.get(&v).copied().unwrap_or(v)),
        );
        self.bounds = match (self.bounds, other.bounds) {
            (Some(a), Some(b)) => Some((a.0.min(b.0), a.1.max(b.1))),
            (a, b) => a.or(b),
        };
    }

    /// This scene placed by `m` (a group's instance), without rebuilding:
    /// for moves, turns, mirrors and even scales only. None for a stretch
    /// along some axes (then the caller builds the scene again).
    pub fn placed(&self, m: &prism_math::DAffine3) -> Option<Scene> {
        let lin = m.matrix3;
        let det = lin.determinant();
        let k = det.abs().cbrt();
        if !k.is_finite() || k <= 0.0 {
            return None;
        }
        // An even scale: the columns are perpendicular and of length k.
        let g = lin.transpose() * lin;
        let tol = 1e-9 * k * k;
        let even = (g.x_axis.x - k * k).abs() < tol
            && (g.y_axis.y - k * k).abs() < tol
            && (g.z_axis.z - k * k).abs() < tol
            && g.x_axis.y.abs() < tol
            && g.x_axis.z.abs() < tol
            && g.y_axis.z.abs() < tol;
        if !even {
            return None;
        }
        let mirror = det < 0.0;
        let p = |v: DVec3| m.transform_point3(v);
        let dir = |v: DVec3| (lin * v) / k;
        let mut s = self.clone();
        for f in &mut s.faces {
            f.origin = p(f.origin);
            f.normal = dir(f.normal);
            let (u, v) = (dir(f.u), dir(f.v));
            let scale2 = |q: &DVec2| -> DVec2 {
                if mirror {
                    // Swap the axes so u x v stays along the normal.
                    DVec2::new(q.y, q.x) * k
                } else {
                    *q * k
                }
            };
            if mirror {
                f.u = v;
                f.v = u;
            } else {
                f.u = u;
                f.v = v;
            }
            if let Some(c) = &mut f.curved {
                // Unrolled: lengths scale; a mirror turns the way round.
                let unroll = |q: &DVec2| DVec2::new(if mirror { -q.x } else { q.x }, q.y) * k;
                f.outer = f.outer.iter().map(unroll).collect();
                f.holes = f
                    .holes
                    .iter()
                    .map(|h| h.iter().map(unroll).collect())
                    .collect();
                c.surface = c
                    .surface
                    .transformed(m)
                    .unwrap_or_else(|| c.surface.clone());
                for t in &mut c.tris {
                    *t = t.map(p);
                }
                c.start = p(c.start);
                c.outer.iter_mut().for_each(|q| *q = p(*q));
            } else {
                f.outer = f.outer.iter().map(scale2).collect();
                f.holes = f
                    .holes
                    .iter()
                    .map(|h| h.iter().map(scale2).collect())
                    .collect();
            }
            let (a, b) = (p(f.lo), p(f.hi));
            f.lo = a.min(b);
            f.hi = a.max(b);
        }
        for e in &mut s.edges {
            e.a = p(e.a);
            e.b = p(e.b);
            for q in &mut e.mid {
                *q = p(*q);
            }
            for n in e.normals.iter_mut().flatten() {
                *n = dir(*n);
            }
        }
        for (_, v) in &mut s.vertices {
            *v = p(*v);
        }
        for q in &mut s.mesh.positions {
            *q = p(*q);
        }
        for n in &mut s.mesh.normals {
            *n = dir(*n);
        }
        if mirror {
            // A mirror turns every triangle round; turn them back so the
            // front still faces out.
            for t in s.mesh.indices.as_chunks_mut::<3>().0 {
                t.swap(1, 2);
            }
        }
        // Each face's true box, from its corners (a turn changes it).
        let mut boxes: Vec<Option<(DVec3, DVec3)>> = vec![None; s.faces.len()];
        for (i, q) in s.mesh.positions.iter().enumerate() {
            let b = boxes[s.mesh.faces[i] as usize].get_or_insert((*q, *q));
            *b = (b.0.min(*q), b.1.max(*q));
        }
        for (f, b) in s.faces.iter_mut().zip(boxes) {
            if let Some((lo, hi)) = b {
                f.lo = lo;
                f.hi = hi;
            }
        }
        let mut it = s.vertices.iter().map(|(_, q)| *q);
        s.bounds = it
            .next()
            .map(|first| it.fold((first, first), |(lo, hi), q| (lo.min(q), hi.max(q))));
        s.guides.clear();
        Some(s)
    }

    /// Who owns what a pick hit, if it came from another model ([`Scene::merge`]).
    pub fn owner_of(&self, hit: crate::Hit) -> Option<u32> {
        match hit {
            crate::Hit::Vertex(v) => self.vertex_owner.get(&v).copied(),
            crate::Hit::Edge(e) => self.edge_owner.get(&e).copied(),
            crate::Hit::Face(f) => self.face_owner.get(&f).copied(),
        }
    }

    /// The model vertex a mesh corner came from.
    fn mesh_vertex_id(&self, i: u32) -> Option<VertexId> {
        self.mesh_vertex_ids.get(i as usize).copied()
    }

    pub fn face(&self, id: FaceId) -> Option<&SceneFace> {
        self.face_index.get(&id).map(|&i| &self.faces[i])
    }

    pub fn edge(&self, id: EdgeId) -> Option<&SceneEdge> {
        self.edge_index.get(&id).map(|&i| &self.edges[i])
    }

    /// The material drawn on a face's front (or back): its own, else its
    /// group's.
    pub fn material_on(&self, id: FaceId, front: bool) -> Option<MaterialId> {
        let f = self.face(id)?;
        f.paint[usize::from(!front)].or(f.inherited)
    }

    /// Give every face the material of the group it is in (None: no
    /// painted group).
    pub fn set_inherited(&mut self, m: Option<MaterialId>) {
        for f in &mut self.faces {
            f.inherited = m;
        }
    }

    /// Whether the ray from `o` along `d` sees the front of face `id`
    /// where it first meets it (None if it misses the face's triangles).
    pub fn seen_front(&self, id: FaceId, o: DVec3, d: DVec3) -> Option<bool> {
        let f = self.face(id)?;
        let idx = &self.mesh.indices[f.tris.start as usize..f.tris.end as usize];
        idx.chunks(3)
            .filter(|t| t.len() == 3)
            .filter_map(|t| {
                let p = [0, 1, 2].map(|k| self.mesh.positions[t[k] as usize]);
                let n: DVec3 = t.iter().map(|k| self.mesh.normals[*k as usize]).sum();
                ray_triangle(o, d, &p).map(|x| (x, n.dot(d) < 0.0))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|x| x.1)
    }

    /// Whether `p` is on the side a section plane leaves (always, if none
    /// cuts this scene).
    pub fn kept(&self, p: DVec3) -> bool {
        self.cut
            .as_ref()
            .is_none_or(|c| c.plane.dist(p) <= self.tol.dist)
    }

    /// The nearest face the ray hits, and how far along.
    pub fn ray_face(&self, o: DVec3, d: DVec3) -> Option<(FaceId, f64)> {
        if !self.faces_pick {
            return None;
        }
        self.faces
            .iter()
            .filter(|f| !f.cap)
            .filter_map(|f| f.hit(o, d).map(|t| (f.id, t)))
            .filter(|(_, t)| self.kept(o + d * *t))
            .min_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)))
    }

    /// Whether something hides `p` from `eye`. Faces through `p` itself do not.
    pub fn occluded(&self, eye: DVec3, p: DVec3) -> bool {
        if !self.faces_hide {
            return false;
        }
        let dv = p - eye;
        let len = dv.length();
        if len <= 0.0 {
            return false;
        }
        let d = dv / len;
        let slack = self.tol.dist + len * 1e-9;
        self.faces.iter().any(|f| {
            !(self.materials_shown && self.see_through(f, self.textures_shown))
                && f.hit(eye, d)
                    .is_some_and(|t| t < len - slack && self.kept(eye + d * t))
        })
    }

    /// Whether a face is drawn see-through (Basic Materials part 2): a
    /// material on either side with opacity below 1, or (if textures are
    /// drawn) a texture with see-through pixels. Such faces do not hide
    /// what is behind them from picking and snapping.
    pub fn see_through(&self, f: &SceneFace, textures: bool) -> bool {
        f.paint.iter().any(|side| {
            let Some(m) = side.or(f.inherited) else {
                return false;
            };
            self.palette.get(&m).is_some_and(|c| c.0[3] < 255)
                || (textures && self.textures.get(&m).is_some_and(|t| t.clear))
        })
    }
}
/// A turned face's texture place at (θ, s), counted from the frame its
/// texture travels with (View & Materials Polish part 5): turning the face
/// about its own axis turns its texture, and sliding it along the axis
/// slides the texture.
fn turned_texture<'a>(
    rev: &'a prism_geom::Revolution,
    f: &prism_topo::Face,
) -> impl Fn(f64, f64) -> DVec2 + 'a {
    let (turn, slide) = match f.paint.uv {
        Some(m) => {
            let u = m.u - rev.axis * m.u.dot(rev.axis);
            let slide = match rev.profile {
                prism_geom::Profile::Line { .. } => (m.origin - rev.origin).dot(rev.axis),
                prism_geom::Profile::Circle { .. } => 0.0,
            };
            (u.dot(rev.v).atan2(u.dot(rev.u)), slide)
        }
        None => (0.0, 0.0),
    };
    move |theta, s| rev.texture_at(theta - turn, s - slide)
}
