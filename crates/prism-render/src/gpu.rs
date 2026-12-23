//! Drawing the viewport with wgpu.
//!
//! The viewport is drawn into its own texture, which the app shows inside
//! the viewport well. Three passes: (1) sky and ground, the ground shadow,
//! faces, hover and selection tints; (2) the faces again, writing which face
//! is in front at each pixel; (3) the ground grid and axes, edges,
//! (optionally) hidden edges, highlighted edges and vertex dots. Every pass
//! has one colour target, as WebGL2 needs.
//!
//! Depth is reversed-Z in a 32-bit float buffer, with the far plane at
//! infinity and the near plane fitted
//! to what is visible every frame.
//!
//! There is no line bias. The second pass records, at each pixel, which
//! face is nearest and its depth. A line is never hidden by its own faces,
//! and any other face hides it if it is nearer (with a tiny tolerance that
//! scales with distance). So edges never flicker against the faces they
//! bound, and lines behind a thin wall stay hidden however far away it is.

use std::collections::{BTreeMap, BTreeSet};

use bytemuck::{Pod, Zeroable};
use prism_math::DVec3;
use prism_ops::select::Selection;
use wgpu::util::DeviceExt;

use crate::camera::{Camera, FOV_Y_DEG, View};
use crate::pick::Hit;
use crate::scene::Scene;
use crate::style::{FaceDraw, HiddenLines, Rgba, Style};

/// The texture format the viewport draws into (sRGB values, like the canvas).
pub const COLOR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// Accurate X-ray's targets: the weighted colours added up, and how much
/// of what is behind shows through (View & Materials Polish part 3).
const OIT_ACCUM: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const OIT_REVEAL: wgpu::TextureFormat = wgpu::TextureFormat::R16Float;
pub const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

/// Where faces are drawn: the face's number (from 1) and its depth.
pub const ID_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rg32Uint;
/// The nearest face's plane at each pixel, as bits (normal and offset).
const PLANE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba32Uint;
/// Back faces (seen from behind) are pushed back by a few float steps, so
/// a front face always wins a tie with a back face along a shared edge.
const BACK_BIAS_CONSTANT: i32 = -100;
/// The grid and axes sit this fraction of their depth behind faces on the ground.
const GRID_PUSH: f32 = 1.0 - 2e-6;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Globals {
    view_proj: [[f32; 4]; 4],
    eye_hi: [f32; 4],
    eye_lo: [f32; 4],
    viewport: [f32; 4],
    light: [f32; 4],
    params: [f32; 4],
    front: [f32; 4],
    back: [f32; 4],
    sky_top: [f32; 4],
    sky_horizon: [f32; 4],
    ground_horizon: [f32; 4],
    ground_bottom: [f32; 4],
    shadow: [f32; 4],
    stipple: [f32; 4],
    /// From the eye-relative model to the sun's shadow map.
    light_vp: [[f32; 4]; 4],
    /// On (1 or 0), depth bias, one texel in the map, unused.
    shadow_map: [f32; 4],
    /// The view direction; w is 1 for a parallel projection.
    look: [f32; 4],
    /// Ground opacity (0 for none), ground shown from below (1 or 0), and
    /// where fog starts and is complete along the view (both 0 for none).
    veil: [f32; 4],
}

/// Zebra stripes: bands across the striped room at the usual width.
const ZEBRA_BANDS: f32 = 7.0;

/// The sun's shadow map, in texels each way.
const SHADOW_SIZE: u32 = 2048;
/// How far a surface may be behind the depth in the map and still be lit,
/// as a share of the map's depth range.
const SHADOW_BIAS: f32 = 0.002;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Draw {
    color: [f32; 4],
    mode: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct FaceVertex {
    hi: [f32; 3],
    lo: [f32; 3],
    normal: [f32; 3],
    face: u32,
    /// 1 for faces outside the open group, drawn faded (PLAN 1.2).
    faded: u32,
    /// The material colours of the front and back (alpha 0: Default, drawn
    /// in the style's colour).
    front: [u8; 4],
    back: [u8; 4],
    /// Where the front's and back's textures are at this corner, in
    /// repeats of the image.
    uv_front: [f32; 2],
    uv_back: [f32; 2],
    /// Bits: [`PAINT_FRONT`], [`PAINT_BACK`], [`TEX_FRONT`], [`TEX_BACK`].
    paint: u32,
}

/// The front (or back) has a material: drawn in its colour, not the style's.
const PAINT_FRONT: u32 = 1;
const PAINT_BACK: u32 = 2;
/// The front (or back) is drawn with its texture.
const TEX_FRONT: u32 = 4;
const TEX_BACK: u32 = 8;

/// Faces drawn with one pair of textures (front, back), as a range of the
/// face indices.
struct Batch {
    range: std::ops::Range<u32>,
    group: usize,
}

/// A see-through triangle: drawn after the solid faces, sorted back to
/// front by its middle (View & Materials Polish part 5: per triangle, so
/// crossing see-through faces sort right where they overlap).
struct ClearTri {
    centre: DVec3,
    indices: [u32; 3],
    group: usize,
}

/// The textures a bind group holds: front and back image keys.
type TexturePair = (Option<String>, Option<String>);

/// See-through triangles from the farthest to the nearest.
fn clear_order(tris: &[ClearTri], eye: DVec3) -> Vec<usize> {
    let mut order: Vec<usize> = (0..tris.len()).collect();
    order.sort_by(|&a, &b| {
        let (da, db) = (
            tris[a].centre.distance_squared(eye),
            tris[b].centre.distance_squared(eye),
        );
        db.total_cmp(&da)
    });
    order
}

/// Put an image on the GPU, with its mipmaps.
fn upload(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    t: &prism_view::SceneTexture,
) -> wgpu::TextureView {
    let levels = mipmaps(t.width.max(1), t.height.max(1), &t.rgba);
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("face texture"),
        size: wgpu::Extent3d {
            width: t.width.max(1),
            height: t.height.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: levels.len() as u32,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    for (level, (w, h, px)) in levels.iter().enumerate() {
        if px.len() < (w * h * 4) as usize {
            break;
        }
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: level as u32,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            px,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(w * 4),
                rows_per_image: None,
            },
            wgpu::Extent3d {
                width: *w,
                height: *h,
                depth_or_array_layers: 1,
            },
        );
    }
    texture.create_view(&Default::default())
}

/// A texture's pixels and its smaller copies (mipmaps), each half the
/// size of the one before, down to one pixel.
fn mipmaps(width: u32, height: u32, rgba: &[u8]) -> Vec<(u32, u32, Vec<u8>)> {
    let mut out = vec![(width, height, rgba.to_vec())];
    while let Some((w, h, px)) = out.last()
        && (*w > 1 || *h > 1)
    {
        let (nw, nh) = ((*w / 2).max(1), (*h / 2).max(1));
        let mut next = vec![0u8; (nw * nh * 4) as usize];
        for y in 0..nh {
            for x in 0..nw {
                for c in 0..4 {
                    let mut sum = 0u32;
                    for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                        let sx = (2 * x + dx).min(w - 1);
                        let sy = (2 * y + dy).min(h - 1);
                        sum += u32::from(px[((sy * w + sx) * 4 + c) as usize]);
                    }
                    next[((y * nw + x) * 4 + c) as usize] = ((sum + 2) / 4) as u8;
                }
            }
        }
        out.push((nw, nh, next));
    }
    out
}

/// One line segment: two ends, the normals of its faces, colour and shape.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Debug)]
pub struct LineInstance {
    a_hi: [f32; 3],
    a_lo: [f32; 3],
    b_hi: [f32; 3],
    b_lo: [f32; 3],
    n1: [f32; 3],
    n2: [f32; 3],
    color: [u8; 4],
    /// Width, dash and gap, in points.
    shape: [f32; 3],
    flags: u32,
    faces: [u32; 2],
}

const HAS_N1: u32 = 1;
const HAS_N2: u32 = 2;
const MODEL_EDGE: u32 = 4;
const FADE: u32 = 8;
const PUSH_BACK: u32 = 16;
const POINT: u32 = 64;
const NO_TEST: u32 = 128;
const MARK: u32 = 256;
const CURVED_OWN: u32 = 512;

fn split(v: DVec3) -> ([f32; 3], [f32; 3]) {
    let hi = v.as_vec3();
    let lo = (v - hi.as_dvec3()).as_vec3();
    (hi.to_array(), lo.to_array())
}

impl LineInstance {
    pub fn new(a: DVec3, b: DVec3, color: Rgba, width: f32) -> Self {
        let (a_hi, a_lo) = split(a);
        let (b_hi, b_lo) = split(b);
        Self {
            a_hi,
            a_lo,
            b_hi,
            b_lo,
            n1: [0.0; 3],
            n2: [0.0; 3],
            color: color.0,
            shape: [width, 0.0, 0.0],
            flags: 0,
            faces: [0, 0],
        }
    }

    fn dashed(mut self, dash: [f32; 2]) -> Self {
        self.shape[1] = dash[0];
        self.shape[2] = dash[1];
        self
    }

    fn flags(mut self, f: u32) -> Self {
        self.flags |= f;
        self
    }
}

/// Near and far planes that just contain the visible things (the model,
/// the ground grid and the axes).
pub fn fit_depth(view: &View, boxes: &[(DVec3, DVec3)]) -> (f64, f64) {
    if view.parallel.is_some() {
        return fit_parallel(view, boxes);
    }
    let mut far: f64 = 0.0;
    let mut near = f64::MAX;
    for (lo, hi) in boxes {
        for i in 0..8 {
            let c = DVec3::new(
                if i & 1 == 0 { lo.x } else { hi.x },
                if i & 2 == 0 { lo.y } else { hi.y },
                if i & 4 == 0 { lo.z } else { hi.z },
            );
            far = far.max((c - view.eye).length());
        }
        let closest = view.eye.clamp(*lo, *hi);
        near = near.min(closest.distance(view.eye));
    }
    if far <= 0.0 {
        return (1e-3, 1.0);
    }
    let far = far * 1.05;
    (near.mul_add(0.5, 0.0).max(far * 1e-7), far)
}

/// A parallel view's depth range along the view: from the nearest to the
/// farthest corner, which may be behind the eye (the eye of a parallel view
/// is only a place to measure from).
fn fit_parallel(view: &View, boxes: &[(DVec3, DVec3)]) -> (f64, f64) {
    let (mut near, mut far) = (f64::MAX, f64::MIN);
    for (lo, hi) in boxes {
        for i in 0..8 {
            let c = DVec3::new(
                if i & 1 == 0 { lo.x } else { hi.x },
                if i & 2 == 0 { lo.y } else { hi.y },
                if i & 4 == 0 { lo.z } else { hi.z },
            );
            let z = (c - view.eye).dot(view.f);
            near = near.min(z);
            far = far.max(z);
        }
    }
    if near > far {
        return (0.0, 1.0);
    }
    let pad = (far - near).max(f64::MIN_POSITIVE) * 0.05;
    (near - pad, far + pad)
}

/// The view and projection for a lens: reversed-Z perspective with far at
/// infinity, or parallel with depth falling linearly from 1 at `near` to 0
/// at `far` (both along the view, from the eye).
pub fn lens_view_proj(view: &View, near: f64, far: f64) -> glam::DMat4 {
    use glam::{DMat4, DVec4};
    let Some(k) = view.parallel else {
        return view_proj(view, near);
    };
    let sx = 2.0 / (view.w * k);
    let sy = 2.0 / (view.h * k);
    let span = (far - near).max(f64::MIN_POSITIVE);
    // Camera space looks down -z: depth = (far - dist) / span, dist = -z.
    let proj = DMat4::from_cols(
        DVec4::new(sx, 0.0, 0.0, 0.0),
        DVec4::new(0.0, sy, 0.0, 0.0),
        DVec4::new(0.0, 0.0, 1.0 / span, 0.0),
        DVec4::new(0.0, 0.0, far / span, 1.0),
    );
    let look = DMat4::from_cols(
        DVec4::new(view.r.x, view.u.x, -view.f.x, 0.0),
        DVec4::new(view.r.y, view.u.y, -view.f.y, 0.0),
        DVec4::new(view.r.z, view.u.z, -view.f.z, 0.0),
        DVec4::W,
    );
    proj * look
}

/// The view and reversed-Z projection, for positions relative to the eye:
/// depth is 1 at `near` and falls to 0 at infinity.
pub fn view_proj(view: &View, near: f64) -> glam::DMat4 {
    use glam::{DMat4, DVec4};
    let f = 1.0 / (FOV_Y_DEG.to_radians() * 0.5).tan();
    // Far is at infinity: depth = near / distance. A finite far plane
    // makes depth the difference of two nearly equal numbers when the far
    // plane sits just behind the model, which lost the thin-plate test on
    // real GPUs at 1 km.
    let proj = DMat4::from_cols(
        DVec4::new(f / view.aspect(), 0.0, 0.0, 0.0),
        DVec4::new(0.0, f, 0.0, 0.0),
        DVec4::new(0.0, 0.0, 0.0, -1.0),
        DVec4::new(0.0, 0.0, near, 0.0),
    );
    // Camera space: x right, y up, looking down -z.
    let look = DMat4::from_cols(
        DVec4::new(view.r.x, view.u.x, -view.f.x, 0.0),
        DVec4::new(view.r.y, view.u.y, -view.f.y, 0.0),
        DVec4::new(view.r.z, view.u.z, -view.f.z, 0.0),
        DVec4::W,
    );
    proj * look
}

fn face_numbers(scene: &Scene, faces: [Option<prism_topo::FaceId>; 2]) -> [u32; 2] {
    faces.map(|f| {
        f.and_then(|f| scene.face_index.get(&f))
            .map_or(0, |i| *i as u32 + 1)
    })
}

/// The sun's orthographic view of the box `lo`–`hi`, relative to `eye`,
/// looking along `-light` (depth 0 nearest the sun).
fn sun_view_proj(light: DVec3, lo: DVec3, hi: DVec3, eye: DVec3) -> prism_math::DMat4 {
    let l = light.normalize_or(DVec3::Z);
    let c = (lo + hi) * 0.5 - eye;
    let r = (hi - lo).length().max(1e-9) * 0.5;
    let up = if l.z.abs() > 0.99 { DVec3::Y } else { DVec3::Z };
    // The sun's camera: at `p`, looking along `f`; x and y across the
    // model's radius, depth from 0.5 r to 3.5 r mapped to 0..1.
    let p = c + l * (2.0 * r);
    let f = -l;
    let right = f.cross(up).normalize();
    let u = right.cross(f);
    let (near, far) = (0.5 * r, 3.5 * r);
    let rows = [
        (right / r, -right.dot(p) / r),
        (u / r, -u.dot(p) / r),
        (f / (far - near), (-f.dot(p) - near) / (far - near)),
    ];
    let col = |k: usize| glam::DVec4::new(rows[0].0[k], rows[1].0[k], rows[2].0[k], 0.0);
    prism_math::DMat4::from_cols(
        col(0),
        col(1),
        col(2),
        glam::DVec4::new(rows[0].1, rows[1].1, rows[2].1, 1.0),
    )
}

/// What to show highlighted.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Highlight {
    pub hover: Option<Hit>,
    pub selection: Selection,
    /// The rest of what the hover takes: the other faces of a smooth
    /// surface, the other pieces of a curve (as a click would select).
    pub hover_more: Selection,
    /// The Paint Bucket's preview: these faces drawn lit in this colour,
    /// on the side seen.
    pub paint_preview: Option<(Vec<prism_topo::FaceId>, Rgba)>,
    /// Every line of the selected groups and components, drawn as
    /// selected (true: locked, in the locked colour), so the whole of each
    /// shows as taken, not just its box (owner, 2026-11-25).
    pub group_edges: Vec<(prism_topo::EdgeId, bool)>,
}

struct Target {
    size: [u32; 2],
    color: wgpu::Texture,
    color_view: wgpu::TextureView,
    ids: wgpu::Texture,
    ids_view: wgpu::TextureView,
    planes_view: wgpu::TextureView,
    depth_view: wgpu::TextureView,
    ids_group: wgpu::BindGroup,
    /// Accurate X-ray's two targets, and the group its last pass reads
    /// them with.
    accum_view: wgpu::TextureView,
    reveal_view: wgpu::TextureView,
    oit_group: wgpu::BindGroup,
}

struct Lines {
    buffer: Option<wgpu::Buffer>,
    count: u32,
}

impl Lines {
    fn empty() -> Self {
        Self {
            buffer: None,
            count: 0,
        }
    }

    fn set(&mut self, device: &wgpu::Device, label: &str, lines: &[LineInstance]) {
        self.count = lines.len() as u32;
        self.buffer = (!lines.is_empty()).then(|| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(label),
                contents: bytemuck::cast_slice(lines),
                usage: wgpu::BufferUsages::VERTEX,
            })
        });
    }

    fn draw<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        if let Some(b) = &self.buffer {
            pass.set_vertex_buffer(0, b.slice(..));
            pass.draw(0..6, 0..self.count);
        }
    }
}

struct Indices {
    buffer: Option<wgpu::Buffer>,
    count: u32,
}

impl Indices {
    fn set(&mut self, device: &wgpu::Device, label: &str, idx: &[u32]) {
        self.count = idx.len() as u32;
        self.buffer = (!idx.is_empty()).then(|| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(label),
                contents: bytemuck::cast_slice(idx),
                usage: wgpu::BufferUsages::INDEX,
            })
        });
    }
}

struct DrawSlot {
    buffer: wgpu::Buffer,
    group: wgpu::BindGroup,
}

pub struct Renderer {
    globals: wgpu::Buffer,
    globals_group: wgpu::BindGroup,
    draws: Vec<DrawSlot>,
    ids_layout: wgpu::BindGroupLayout,
    bg: wgpu::RenderPipeline,
    lay: crate::lay::Lay,
    shadow: wgpu::RenderPipeline,
    faces: [wgpu::RenderPipeline; 2],
    /// The faces' depth seen from the sun, and what faces read it with.
    shadow_map: wgpu::RenderPipeline,
    shadow_view: wgpu::TextureView,
    shadow_group: wgpu::BindGroup,
    /// Faces see-through (X-ray): blended over what is behind.
    xray: [wgpu::RenderPipeline; 2],
    /// Accurate X-ray: the faces' depth alone (for the tints), the faces
    /// added into the two targets, and the pass that lays them over.
    xray_depth: wgpu::RenderPipeline,
    oit: wgpu::RenderPipeline,
    oit_composite: wgpu::RenderPipeline,
    oit_layout: wgpu::BindGroupLayout,
    tints: [wgpu::RenderPipeline; 2],
    ids: [wgpu::RenderPipeline; 2],
    line: wgpu::RenderPipeline,
    target: Option<Target>,
    face_vertices: Option<wgpu::Buffer>,
    /// The faces, solid ones first, grouped by their textures.
    face_indices: Indices,
    batches: Vec<Batch>,
    /// How many indices the solid faces take (the rest are see-through).
    opaque_count: u32,
    clear_tris: Vec<ClearTri>,
    clear_indices: Option<wgpu::Buffer>,
    /// See-through faces, blended over what is behind.
    clear: [wgpu::RenderPipeline; 2],
    /// Uploaded images by id, and the texture bind groups of this scene
    /// (0 is plain white, for faces without textures).
    images: std::collections::HashMap<String, wgpu::TextureView>,
    tex_layout: wgpu::BindGroupLayout,
    tex_sampler: wgpu::Sampler,
    white: wgpu::TextureView,
    tex_groups: Vec<wgpu::BindGroup>,
    /// The bind groups of texture pairs, kept from one scene to the next
    /// while their images are in use (View & Materials Polish part 5).
    kept_groups: std::collections::HashMap<TexturePair, wgpu::BindGroup>,
    /// How many texture bind groups have been made (for tests).
    groups_made: u64,
    hover_faces: Indices,
    /// The Paint Bucket's preview, and its colour.
    preview_faces: Indices,
    preview_color: [f32; 4],
    selected_faces: Indices,
    edges: Lines,
    /// Outline lines of curved faces (Exact Curves 6d): found again
    /// whenever the eye or the line style changes.
    outlines: Lines,
    outline_src: prism_view::outline::Outlines,
    outline_key: Option<([f32; 3], [u8; 4], f32, u8)>,
    /// Every vertex as a dot (View > Show > Points).
    points: Lines,
    grid: Lines,
    grid_style: Option<Style>,
    highlight_lines: Lines,
    dots: Lines,
    tris: wgpu::RenderPipeline,
    /// Wheels drawn as their game version, and their normal maps by key.
    game_pipe: wgpu::RenderPipeline,
    game_ids: wgpu::RenderPipeline,
    game: Vec<GameGpu>,
    game_images: BTreeMap<String, wgpu::TextureView>,
    overlay_tris: Option<(wgpu::Buffer, u32)>,
    overlay: Lines,
}

/// A vertex of a wheel's game version (Show Game Version, brief 57).
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct GameVertex {
    hi: [f32; 3],
    lo: [f32; 3],
    normal: [f32; 3],
    tangent: [f32; 4],
    uv: [f32; 2],
    band: u32,
}

/// A wheel's game version on the GPU.
struct GameGpu {
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    count: u32,
    group: wgpu::BindGroup,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct TriVertex {
    hi: [f32; 3],
    lo: [f32; 3],
    color: [u8; 4],
}

// Draw slots.
const PLAIN: usize = 0;
const HOVER_TINT: usize = 1;
const SELECT_TINT: usize = 2;
const STIPPLE: usize = 3;
const HIDDEN: usize = 4;
const PREVIEW: usize = 5;

/// Everything one frame needs.
pub struct Frame<'a> {
    pub camera: Camera,
    /// Perspective or parallel, and the field of view.
    pub lens: crate::camera::Lens,
    /// Pixels per point.
    pub ppp: f32,
    pub style: &'a Style,
    pub shadow: bool,
    /// Bounds of the model, to fit the depth range.
    pub bounds: Option<(DVec3, DVec3)>,
    /// The path tracer's picture, in place of the faces, the sky and the
    /// lines of the model (Render View).
    pub traced: Option<&'a wgpu::TextureView>,
}

impl Renderer {
    pub fn new(device: &wgpu::Device) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("viewport shaders"),
            source: wgpu::ShaderSource::Wgsl(include_str!("viewport.wgsl").into()),
        });
        let uniform_layout = |label: &str| {
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some(label),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                }],
            })
        };
        let globals_layout = uniform_layout("viewport globals");
        let draw_layout = uniform_layout("viewport draw");
        let globals = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("viewport globals"),
            size: std::mem::size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let group = |layout: &wgpu::BindGroupLayout, buffer: &wgpu::Buffer| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: buffer.as_entire_binding(),
                }],
            })
        };
        let globals_group = group(&globals_layout, &globals);
        let draws = (0..6)
            .map(|_| {
                let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("viewport draw"),
                    size: std::mem::size_of::<Draw>() as u64,
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                let group = group(&draw_layout, &buffer);
                DrawSlot { buffer, group }
            })
            .collect();
        let ids_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("face ids"),
            entries: &[0, 1].map(|binding| wgpu::BindGroupLayoutEntry {
                binding,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Uint,
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }),
        });
        let oit_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("accurate x-ray"),
            entries: &[0, 1].map(|binding| wgpu::BindGroupLayoutEntry {
                binding,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }),
        });
        let shadow_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("sun shadow map"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                    count: None,
                },
            ],
        });
        let shadow_view = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("sun shadow map"),
                size: wgpu::Extent3d {
                    width: SHADOW_SIZE,
                    height: SHADOW_SIZE,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: DEPTH_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&Default::default());
        let shadow_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("sun shadow map"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });
        let shadow_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sun shadow map"),
            layout: &shadow_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&shadow_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&shadow_sampler),
                },
            ],
        });
        // Faces' textures, front and back (bindings 2 to 4, clear of the
        // lines' face ids at 0 and 1 in the same group number).
        let tex_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("face textures"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let tex_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("face textures"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let white = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("plain white"),
                size: wgpu::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            })
            .create_view(&Default::default());
        // Group 2 is the lines' face ids, or the faces' textures; faces
        // read the shadow map at 3.
        let faces_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("viewport faces"),
            bind_group_layouts: &[
                Some(&globals_layout),
                Some(&draw_layout),
                Some(&tex_layout),
                Some(&shadow_layout),
            ],
            immediate_size: 0,
        });
        let sun_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sun shadow map"),
            bind_group_layouts: &[Some(&globals_layout)],
            immediate_size: 0,
        });
        let lines_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("viewport lines"),
            bind_group_layouts: &[Some(&globals_layout), Some(&draw_layout), Some(&ids_layout)],
            immediate_size: 0,
        });

        let face_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<FaceVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x3, 3 => Uint32, 4 => Uint32, 5 => Unorm8x4, 6 => Unorm8x4, 7 => Float32x2, 8 => Float32x2, 9 => Uint32],
        };
        let line_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<LineInstance>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &wgpu::vertex_attr_array![
                0 => Float32x3, 1 => Float32x3, 2 => Float32x3, 3 => Float32x3,
                4 => Float32x3, 5 => Float32x3, 6 => Unorm8x4, 7 => Float32x3, 8 => Uint32,
                9 => Uint32x2
            ],
        };
        let tri_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<TriVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Unorm8x4],
        };
        let game_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<GameVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x3, 3 => Float32x4, 4 => Float32x2, 5 => Uint32],
        };
        let alpha = Some(wgpu::BlendState::ALPHA_BLENDING);
        let min_blend = Some(wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Min,
            },
            alpha: wgpu::BlendComponent::REPLACE,
        });
        let face_bias = wgpu::DepthBiasState::default();
        let back_bias = wgpu::DepthBiasState {
            constant: BACK_BIAS_CONSTANT,
            slope_scale: 0.0,
            clamp: 0.0,
        };
        // One colour target each. `compare` None means the lines pass, which
        // has no depth buffer.
        let pipeline = |label: &str,
                        vs: &str,
                        fs: &str,
                        buffers: &[wgpu::VertexBufferLayout],
                        blend: Option<wgpu::BlendState>,
                        compare: Option<wgpu::CompareFunction>,
                        write: bool,
                        bias: wgpu::DepthBiasState| {
            let target = |format| {
                Some(wgpu::ColorTargetState {
                    format,
                    blend,
                    // Depth only: the faces' depth for the tints over
                    // Accurate X-ray.
                    write_mask: if label == "x-ray depth" {
                        wgpu::ColorWrites::empty()
                    } else {
                        wgpu::ColorWrites::ALL
                    },
                })
            };
            let targets: Vec<_> = if fs == "id_fs" || fs == "game_id_fs" {
                vec![target(ID_FORMAT), target(PLANE_FORMAT)]
            } else if fs == "face_oit_fs" {
                let add = wgpu::BlendComponent {
                    src_factor: wgpu::BlendFactor::One,
                    dst_factor: wgpu::BlendFactor::One,
                    operation: wgpu::BlendOperation::Add,
                };
                let keep = wgpu::BlendComponent {
                    src_factor: wgpu::BlendFactor::Zero,
                    dst_factor: wgpu::BlendFactor::OneMinusSrc,
                    operation: wgpu::BlendOperation::Add,
                };
                vec![
                    Some(wgpu::ColorTargetState {
                        format: OIT_ACCUM,
                        blend: Some(wgpu::BlendState {
                            color: add,
                            alpha: add,
                        }),
                        write_mask: wgpu::ColorWrites::ALL,
                    }),
                    Some(wgpu::ColorTargetState {
                        format: OIT_REVEAL,
                        blend: Some(wgpu::BlendState {
                            color: keep,
                            alpha: keep,
                        }),
                        write_mask: wgpu::ColorWrites::ALL,
                    }),
                ]
            } else {
                vec![target(COLOR_FORMAT)]
            };
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(if compare.is_some() {
                    &faces_layout
                } else {
                    &lines_layout
                }),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(vs),
                    compilation_options: Default::default(),
                    buffers: &buffers.iter().cloned().map(Some).collect::<Vec<_>>(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &targets,
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    cull_mode: if label.ends_with("(front)") {
                        Some(wgpu::Face::Back)
                    } else if label.ends_with("(back)") {
                        Some(wgpu::Face::Front)
                    } else {
                        None
                    },
                    ..Default::default()
                },
                depth_stencil: compare.map(|c| wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(write),
                    depth_compare: Some(c),
                    stencil: wgpu::StencilState::default(),
                    bias,
                }),
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        use wgpu::CompareFunction as C;
        let none = wgpu::DepthBiasState::default();
        let face_l = std::slice::from_ref(&face_layout);
        let line_l = std::slice::from_ref(&line_layout);
        // Depth only, both sides of every face, pushed back a little so a
        // face does not shadow itself.
        let shadow_map = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("sun shadow map"),
            layout: Some(&sun_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("sun_vs"),
                compilation_options: Default::default(),
                buffers: &[Some(face_layout.clone())],
            },
            fragment: None,
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState {
                    constant: 2,
                    slope_scale: 2.0,
                    clamp: 0.0,
                },
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        Self {
            shadow_map,
            shadow_view,
            shadow_group,
            lay: crate::lay::Lay::new(device),
            bg: pipeline(
                "sky and ground",
                "bg_vs",
                "bg_fs",
                &[],
                None,
                Some(C::Always),
                false,
                none,
            ),
            shadow: pipeline(
                "ground shadow",
                "shadow_vs",
                "shadow_fs",
                face_l,
                min_blend,
                Some(C::Always),
                false,
                none,
            ),
            faces: [
                pipeline(
                    "faces (front)",
                    "face_vs",
                    "face_fs",
                    face_l,
                    None,
                    Some(C::Greater),
                    true,
                    face_bias,
                ),
                pipeline(
                    "faces (back)",
                    "face_vs",
                    "face_fs",
                    face_l,
                    None,
                    Some(C::Greater),
                    true,
                    back_bias,
                ),
            ],
            xray: [
                pipeline(
                    "x-ray faces (front)",
                    "face_vs",
                    "face_fs",
                    face_l,
                    alpha,
                    Some(C::Greater),
                    true,
                    face_bias,
                ),
                pipeline(
                    "x-ray faces (back)",
                    "face_vs",
                    "face_fs",
                    face_l,
                    alpha,
                    Some(C::Greater),
                    true,
                    back_bias,
                ),
            ],
            clear: [
                pipeline(
                    "see-through faces (front)",
                    "face_vs",
                    "face_fs",
                    face_l,
                    alpha,
                    Some(C::Greater),
                    false,
                    face_bias,
                ),
                pipeline(
                    "see-through faces (back)",
                    "face_vs",
                    "face_fs",
                    face_l,
                    alpha,
                    Some(C::Greater),
                    false,
                    back_bias,
                ),
            ],
            ids: [
                pipeline(
                    "face ids (front)",
                    "face_vs",
                    "id_fs",
                    face_l,
                    None,
                    Some(C::Equal),
                    false,
                    face_bias,
                ),
                pipeline(
                    "face ids (back)",
                    "face_vs",
                    "id_fs",
                    face_l,
                    None,
                    Some(C::Equal),
                    false,
                    back_bias,
                ),
            ],
            xray_depth: pipeline(
                "x-ray depth",
                "face_vs",
                "face_fs",
                face_l,
                None,
                Some(C::Greater),
                true,
                face_bias,
            ),
            oit: pipeline(
                "accurate x-ray faces",
                "face_vs",
                "face_oit_fs",
                face_l,
                None,
                Some(C::Always),
                false,
                face_bias,
            ),
            oit_composite: {
                let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some("accurate x-ray"),
                    source: wgpu::ShaderSource::Wgsl(include_str!("oit.wgsl").into()),
                });
                let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("accurate x-ray"),
                    bind_group_layouts: &[Some(&oit_layout)],
                    immediate_size: 0,
                });
                device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("accurate x-ray over the picture"),
                    layout: Some(&layout),
                    vertex: wgpu::VertexState {
                        module: &module,
                        entry_point: Some("oit_vs"),
                        compilation_options: Default::default(),
                        buffers: &[],
                    },
                    fragment: Some(wgpu::FragmentState {
                        module: &module,
                        entry_point: Some("oit_fs"),
                        compilation_options: Default::default(),
                        targets: &[Some(wgpu::ColorTargetState {
                            format: COLOR_FORMAT,
                            blend: alpha,
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                    }),
                    primitive: wgpu::PrimitiveState::default(),
                    depth_stencil: Some(wgpu::DepthStencilState {
                        format: DEPTH_FORMAT,
                        depth_write_enabled: Some(false),
                        depth_compare: Some(C::Always),
                        stencil: wgpu::StencilState::default(),
                        bias: none,
                    }),
                    multisample: wgpu::MultisampleState::default(),
                    multiview_mask: None,
                    cache: None,
                })
            },
            oit_layout,
            tints: [
                pipeline(
                    "face tints (front)",
                    "face_vs",
                    "tint_fs",
                    face_l,
                    alpha,
                    Some(C::GreaterEqual),
                    false,
                    face_bias,
                ),
                pipeline(
                    "face tints (back)",
                    "face_vs",
                    "tint_fs",
                    face_l,
                    alpha,
                    Some(C::GreaterEqual),
                    false,
                    back_bias,
                ),
            ],
            line: pipeline(
                "lines", "line_vs", "line_fs", line_l, alpha, None, false, none,
            ),
            game_pipe: pipeline(
                "game wheels (front)",
                "game_vs",
                "game_fs",
                std::slice::from_ref(&game_layout),
                None,
                Some(C::GreaterEqual),
                true,
                face_bias,
            ),
            game_ids: pipeline(
                "game wheel ids (front)",
                "game_vs",
                "game_id_fs",
                std::slice::from_ref(&game_layout),
                None,
                Some(C::Equal),
                false,
                face_bias,
            ),
            game: Vec::new(),
            game_images: BTreeMap::new(),
            tris: pipeline(
                "overlay triangles",
                "tri_vs",
                "tri_fs",
                std::slice::from_ref(&tri_layout),
                alpha,
                None,
                false,
                none,
            ),
            ids_layout,
            globals,
            globals_group,
            draws,
            target: None,
            face_vertices: None,
            face_indices: Indices {
                buffer: None,
                count: 0,
            },
            batches: Vec::new(),
            opaque_count: 0,
            clear_tris: Vec::new(),
            kept_groups: Default::default(),
            groups_made: 0,
            clear_indices: None,
            images: Default::default(),
            tex_groups: vec![device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("no textures"),
                layout: &tex_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(&white),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(&white),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: wgpu::BindingResource::Sampler(&tex_sampler),
                    },
                ],
            })],
            tex_layout,
            tex_sampler,
            white,
            hover_faces: Indices {
                buffer: None,
                count: 0,
            },
            preview_faces: Indices {
                buffer: None,
                count: 0,
            },
            preview_color: [0.0; 4],
            selected_faces: Indices {
                buffer: None,
                count: 0,
            },
            edges: Lines::empty(),
            outlines: Lines::empty(),
            outline_src: prism_view::outline::Outlines::default(),
            outline_key: None,
            points: Lines::empty(),
            grid: Lines::empty(),
            grid_style: None,
            highlight_lines: Lines::empty(),
            dots: Lines::empty(),
            overlay_tris: None,
            overlay: Lines::empty(),
        }
    }

    /// Upload the tools' feedback (guides, glyphs, rubber bands, previews).
    pub fn set_overlay(&mut self, device: &wgpu::Device, o: &prism_view::overlay::Overlay) {
        use prism_view::overlay::Shape;
        let mut lines: Vec<LineInstance> = o
            .lines
            .iter()
            .map(|l| {
                LineInstance::new(l.a, l.b, l.color, l.width)
                    .dashed(l.dash)
                    .flags(NO_TEST)
            })
            .collect();
        // Guides: faces in front of them hide them, as they do edges.
        lines.extend(
            o.tested
                .iter()
                .map(|l| LineInstance::new(l.a, l.b, l.color, l.width).dashed(l.dash)),
        );
        for m in &o.marks {
            let shape = match m.shape {
                Shape::Circle => 0.0,
                Shape::Triangle => 1.0,
                Shape::Square => 2.0,
                Shape::Diamond => 3.0,
                Shape::Cross => 4.0,
                Shape::Ring => 5.0,
                Shape::DiamondOutline => 6.0,
            };
            // The quad covers the shape and its outline.
            let mut l =
                LineInstance::new(m.at, m.at, m.color, 2.0 * (m.size + 4.0)).flags(MARK | NO_TEST);
            l.shape[1] = shape;
            l.shape[2] = m.size;
            lines.push(l);
        }
        self.overlay.set(device, "tool feedback", &lines);
        let verts: Vec<TriVertex> = o
            .tris
            .iter()
            .flat_map(|t| {
                t.p.map(|p| {
                    let (hi, lo) = split(p);
                    TriVertex {
                        hi,
                        lo,
                        color: t.color.0,
                    }
                })
            })
            .collect();
        self.overlay_tris = (!verts.is_empty()).then(|| {
            (
                device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("tool feedback triangles"),
                    contents: bytemuck::cast_slice(&verts),
                    usage: wgpu::BufferUsages::VERTEX,
                }),
                verts.len() as u32,
            )
        });
    }

    /// Upload the wheels drawn as their game version (when they changed):
    /// each mesh, and its normal map once.
    pub fn set_game(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        draws: &[prism_view::wheel::GameDraw],
    ) {
        let used: BTreeSet<&str> = draws.iter().map(|d| d.key.as_str()).collect();
        self.game_images.retain(|k, _| used.contains(k.as_str()));
        self.game.clear();
        for d in draws {
            if let (Some((w, h, px)), false) = (&d.map, self.game_images.contains_key(&d.key)) {
                let t = prism_view::SceneTexture {
                    key: d.key.clone(),
                    size: [1.0, 1.0],
                    width: *w,
                    height: *h,
                    rgba: px.clone(),
                    average: prism_view::style::Rgba([128, 128, 255, 255]),
                    clear: false,
                };
                self.game_images
                    .insert(d.key.clone(), upload(device, queue, &t));
            }
            let m = &d.mesh;
            let band: Vec<bool> = {
                let mut b = vec![false; m.positions.len()];
                for (p, mat) in m.polygons.iter().zip(&m.polygon_materials) {
                    if *mat == Some(0) {
                        for i in p {
                            b[*i as usize] = true;
                        }
                    }
                }
                b
            };
            let verts: Vec<GameVertex> = (0..m.positions.len())
                .map(|i| {
                    let (hi, lo) = split(m.positions[i]);
                    let n = m.normals.get(i).copied().unwrap_or(DVec3::Z).as_vec3();
                    let t = m.tangents.get(i).copied().unwrap_or([1.0, 0.0, 0.0, 1.0]);
                    let uv = m.uvs.get(i).copied().unwrap_or_default();
                    GameVertex {
                        hi,
                        lo,
                        normal: n.to_array(),
                        tangent: t.map(|x| x as f32),
                        uv: [uv.x as f32, uv.y as f32],
                        band: u32::from(band[i] && d.map.is_some()),
                    }
                })
                .collect();
            let idx: Vec<u32> = m
                .polygons
                .iter()
                .flat_map(|p| {
                    (1..p.len().saturating_sub(1)).flat_map(move |k| [p[0], p[k], p[k + 1]])
                })
                .collect();
            if verts.is_empty() || idx.is_empty() {
                continue;
            }
            let view = self.game_images.get(&d.key).unwrap_or(&self.white);
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("game wheel normal map"),
                layout: &self.tex_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(&self.white),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: wgpu::BindingResource::Sampler(&self.tex_sampler),
                    },
                ],
            });
            self.game.push(GameGpu {
                vertices: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("game wheel vertices"),
                    contents: bytemuck::cast_slice(&verts),
                    usage: wgpu::BufferUsages::VERTEX,
                }),
                indices: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("game wheel indices"),
                    contents: bytemuck::cast_slice(&idx),
                    usage: wgpu::BufferUsages::INDEX,
                }),
                count: idx.len() as u32,
                group,
            });
        }
    }

    /// Make sure the target is `w` by `h` pixels. Returns true if it was
    /// made again (so the app must show the new texture).
    pub fn resize(&mut self, device: &wgpu::Device, w: u32, h: u32) -> bool {
        let size = [w.max(1), h.max(1)];
        if self.target.as_ref().is_some_and(|t| t.size == size) {
            return false;
        }
        let extent = wgpu::Extent3d {
            width: size[0],
            height: size[1],
            depth_or_array_layers: 1,
        };
        let color = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("viewport colour"),
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: COLOR_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let depth = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("viewport depth"),
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let ids = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("viewport face ids"),
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: ID_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let ids_view = ids.create_view(&Default::default());
        let planes_view = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("viewport face planes"),
                size: extent,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: PLANE_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&Default::default());
        let ids_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("face ids"),
            layout: &self.ids_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&ids_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&planes_view),
                },
            ],
        });
        let oit_target = |label, format| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: extent,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        let accum_view = oit_target("accurate x-ray colours", OIT_ACCUM);
        let reveal_view = oit_target("accurate x-ray see-through", OIT_REVEAL);
        let oit_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("accurate x-ray"),
            layout: &self.oit_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&accum_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&reveal_view),
                },
            ],
        });
        self.target = Some(Target {
            size,
            accum_view,
            reveal_view,
            oit_group,
            color_view: color.create_view(&Default::default()),
            depth_view: depth.create_view(&Default::default()),
            ids_view,
            planes_view,
            ids_group,
            ids,
            color,
        });
        true
    }

    pub fn color_view(&self) -> Option<&wgpu::TextureView> {
        self.target.as_ref().map(|t| &t.color_view)
    }

    /// The face numbers and depths of the last frame (for tests).
    pub fn ids_texture(&self) -> Option<&wgpu::Texture> {
        self.target.as_ref().map(|t| &t.ids)
    }

    pub fn color_texture(&self) -> Option<&wgpu::Texture> {
        self.target.as_ref().map(|t| &t.color)
    }

    /// Upload the scene's faces and edges (when the model changed), and
    /// the images of its textured materials (once each).
    pub fn set_scene(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        scene: &Scene,
        style: &Style,
    ) {
        queue.write_texture(
            self.white.texture().as_image_copy(),
            &[255; 4],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4),
                rows_per_image: None,
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        // What each side of each face wears: its material, and that
        // material's texture if textures are drawn.
        let side = |face: &prism_view::scene::SceneFace, k: usize| {
            let m = face.paint[k].or(face.inherited)?;
            let colour = scene.palette.get(&m)?;
            let tex = scene.textures.get(&m);
            Some((*colour, tex))
        };
        let shown = |face: &prism_view::scene::SceneFace, k: usize| {
            style.materials.then(|| side(face, k)).flatten()
        };
        // Each face's texture pair, as a bind group number.
        let mut keys: Vec<TexturePair> = vec![(None, None)];
        let mut face_group = Vec::with_capacity(scene.faces.len());
        for face in &scene.faces {
            let key = |k: usize| {
                shown(face, k)
                    .and_then(|(_, t)| t)
                    .filter(|_| style.textures)
                    .map(|t| t.key.clone())
            };
            let pair = (key(0), key(1));
            let g = keys.iter().position(|x| *x == pair).unwrap_or_else(|| {
                keys.push(pair);
                keys.len() - 1
            });
            face_group.push(g);
        }
        // Upload images not yet on the GPU; forget those no longer used.
        let used: BTreeSet<&str> = keys
            .iter()
            .flat_map(|(a, b)| [a.as_deref(), b.as_deref()])
            .flatten()
            .collect();
        self.images.retain(|k, _| used.contains(k.as_str()));
        for t in scene.textures.values() {
            if used.contains(t.key.as_str()) && !self.images.contains_key(&t.key) {
                let view = upload(device, queue, t);
                self.images.insert(t.key.clone(), view);
            }
        }
        self.kept_groups.retain(|k, _| keys.contains(k));
        self.tex_groups.truncate(1);
        for key in &keys[1..] {
            if let Some(g) = self.kept_groups.get(key) {
                self.tex_groups.push(g.clone());
                continue;
            }
            let (a, b) = key;
            let view = |k: &Option<String>| {
                k.as_ref()
                    .and_then(|k| self.images.get(k))
                    .unwrap_or(&self.white)
            };
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("face textures"),
                layout: &self.tex_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(view(a)),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(view(b)),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: wgpu::BindingResource::Sampler(&self.tex_sampler),
                    },
                ],
            });
            self.groups_made += 1;
            self.kept_groups.insert(key.clone(), group.clone());
            self.tex_groups.push(group);
        }
        // Texture places in repeats, shifted by whole repeats per face so
        // the numbers stay small (f32) far from the origin.
        let mut shift: Vec<[Option<glam::DVec2>; 2]> = vec![[None; 2]; scene.faces.len()];
        let verts: Vec<FaceVertex> = (0..scene.mesh.positions.len())
            .map(|i| {
                let (p, n, f) = (
                    scene.mesh.positions[i],
                    scene.mesh.normals[i],
                    scene.mesh.faces[i],
                );
                let uv = scene.mesh.uvs.get(i).copied().unwrap_or_default();
                let (hi, lo) = split(p);
                let face = &scene.faces[f as usize];
                let mut paint = 0;
                let mut colour = [[0u8; 4]; 2];
                let mut uvs = [[0.0f32; 2]; 2];
                for k in 0..2 {
                    let Some((c, tex)) = shown(face, k) else {
                        continue;
                    };
                    paint |= [PAINT_FRONT, PAINT_BACK][k];
                    colour[k] = c.0;
                    let Some(t) = tex else { continue };
                    if style.textures {
                        paint |= [TEX_FRONT, TEX_BACK][k];
                        let size = glam::DVec2::from_array(t.size).max(glam::DVec2::splat(1e-9));
                        let q = uv / size;
                        let q = q - *shift[f as usize][k].get_or_insert(q.floor());
                        // Images run from the top; v runs up the face.
                        uvs[k] = [q.x as f32, -(q.y as f32)];
                    } else {
                        // The image's average colour, with the material's
                        // opacity.
                        let a = t.average.0;
                        colour[k] = [
                            a[0],
                            a[1],
                            a[2],
                            ((u32::from(a[3]) * u32::from(c.0[3])) / 255) as u8,
                        ];
                    }
                }
                FaceVertex {
                    hi,
                    lo,
                    normal: n.as_vec3().to_array(),
                    face: f + 1,
                    faded: u32::from(face.faded),
                    front: colour[0],
                    back: colour[1],
                    uv_front: uvs[0],
                    uv_back: uvs[1],
                    paint,
                }
            })
            .collect();
        self.face_vertices = (!verts.is_empty()).then(|| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("face vertices"),
                contents: bytemuck::cast_slice(&verts),
                usage: wgpu::BufferUsages::VERTEX,
            })
        });
        // Solid faces first, by texture pair; then the see-through ones.
        let clear: Vec<bool> = scene
            .faces
            .iter()
            .map(|f| style.materials && scene.see_through(f, style.textures))
            .collect();
        let mut order: Vec<usize> = (0..scene.faces.len()).collect();
        order.sort_by_key(|&k| (clear[k], face_group[k]));
        let mut indices: Vec<u32> = Vec::with_capacity(scene.mesh.indices.len());
        self.batches.clear();
        self.clear_tris.clear();
        self.opaque_count = 0;
        let mut last: Option<(bool, usize)> = None;
        for k in order {
            let face = &scene.faces[k];
            let tris = &scene.mesh.indices[face.tris.start as usize..face.tris.end as usize];
            let start = indices.len() as u32;
            indices.extend_from_slice(tris);
            let end = indices.len() as u32;
            if !clear[k] {
                self.opaque_count = end;
            } else {
                self.clear_tris
                    .extend(tris.as_chunks::<3>().0.iter().map(|t| ClearTri {
                        centre: (scene.mesh.positions[t[0] as usize]
                            + scene.mesh.positions[t[1] as usize]
                            + scene.mesh.positions[t[2] as usize])
                            / 3.0,
                        indices: [t[0], t[1], t[2]],
                        group: face_group[k],
                    }));
            }
            match self.batches.last_mut() {
                Some(b) if last == Some((clear[k], face_group[k])) => b.range.end = end,
                _ => self.batches.push(Batch {
                    range: start..end,
                    group: face_group[k],
                }),
            }
            last = Some((clear[k], face_group[k]));
        }
        self.face_indices.set(device, "face indices", &indices);
        let n_clear = self.clear_tris.len() * 3;
        self.clear_indices = (n_clear > 0).then(|| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("see-through face indices"),
                size: (n_clear * 4) as u64,
                usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        });
        let edges: Vec<LineInstance> = scene
            .edges
            .iter()
            .flat_map(|e| {
                // Along an axis, in its colour if asked; edges outside the
                // open group faint.
                let mut color = style.edge;
                if style.lines_by_axis && e.mid.is_empty() {
                    let d = (e.b - e.a).normalize_or_zero();
                    if let Some(i) = (0..3).find(|i| d[*i].abs() > 1.0 - 1e-9) {
                        color = style.axes[i];
                    }
                }
                if e.faded {
                    color = color.with_alpha(style.faded_alpha);
                }
                // A hidden object's ghost looks like a hidden line: faint,
                // and dashed unless hidden lines are set to Faint.
                if e.ghost {
                    color = style
                        .edge
                        .with_alpha(crate::style::alpha(style.hidden_alpha));
                }
                // A line with no face (drawn loose, say on a group's
                // surface from outside it) is drawn as a profile, as the
                // edges of a face on its own are: it stands out from the
                // group's own lines (owner, 2026-11-26).
                let width = if e.faces == [None, None] && !e.ghost {
                    style.edge_width.max(style.profile_width)
                } else {
                    style.edge_width
                };
                // An arc is drawn as its pieces.
                e.segments()
                    .map(|(a, b)| {
                        let mut l = LineInstance::new(a, b, color, width).flags(MODEL_EDGE);
                        if e.ghost && style.hidden_lines != HiddenLines::Faint {
                            l = l.dashed(style.hidden_dash);
                        }
                        if let Some(n) = e.normals[0] {
                            l.n1 = n.as_vec3().to_array();
                            l.flags |= HAS_N1;
                        }
                        if let Some(n) = e.normals[1] {
                            l.n2 = n.as_vec3().to_array();
                            l.flags |= HAS_N2;
                        }
                        l.faces = face_numbers(scene, e.own_faces());
                        if e.curved[0].is_some() {
                            l.flags |= CURVED_OWN;
                        }
                        l
                    })
                    .collect::<Vec<_>>()
            })
            .collect();
        self.edges.set(device, "edges", &edges);
        self.outline_src = prism_view::outline::Outlines::of(scene);
        self.outline_key = None;
        self.outlines = Lines::empty();
        let points: Vec<LineInstance> = scene
            .vertices
            .iter()
            .map(|(v, p)| {
                // Outside the open group: faded, as its lines are.
                let color = if scene.faded_vertices.contains(v) {
                    style.edge.with_alpha(style.faded_alpha)
                } else {
                    style.edge
                };
                LineInstance::new(*p, *p, color, style.point_size).flags(POINT)
            })
            .collect();
        self.points.set(device, "points", &points);
    }

    /// Rebuild what is highlighted (when the hover or the selection changed).
    pub fn set_highlight(
        &mut self,
        device: &wgpu::Device,
        scene: &Scene,
        h: &Highlight,
        style: &Style,
    ) {
        let tris = |faces: &mut dyn Iterator<Item = prism_topo::FaceId>| -> Vec<u32> {
            let mut out = Vec::new();
            for f in faces {
                if let Some(f) = scene.face(f) {
                    out.extend_from_slice(
                        &scene.mesh.indices[f.tris.start as usize..f.tris.end as usize],
                    );
                }
            }
            out
        };
        let hover_face = match h.hover {
            Some(Hit::Face(f)) => Some(f),
            _ => None,
        };
        self.hover_faces.set(
            device,
            "hovered face",
            &tris(
                &mut hover_face
                    .into_iter()
                    .chain(h.hover_more.faces.iter().copied()),
            ),
        );
        let (preview, color) = match &h.paint_preview {
            Some((faces, c)) => (tris(&mut faces.iter().copied()), c.to_f32()),
            None => (Vec::new(), [0.0; 4]),
        };
        self.preview_faces.set(device, "paint preview", &preview);
        self.preview_color = [color[0], color[1], color[2], 1.0];
        self.selected_faces.set(
            device,
            "selected faces",
            &tris(&mut h.selection.faces.iter().copied()),
        );
        let mut lines = Vec::new();
        let edge_line = |id, color| -> Vec<LineInstance> {
            scene.edge(id).map_or(Vec::new(), |e| {
                e.segments()
                    .map(|(a, b)| {
                        let mut l = LineInstance::new(a, b, color, style.highlight_width);
                        l.faces = face_numbers(scene, e.own_faces());
                        l
                    })
                    .collect()
            })
        };
        lines.extend(h.group_edges.iter().flat_map(|(e, locked)| {
            edge_line(
                *e,
                if *locked {
                    style.locked
                } else {
                    style.selected
                },
            )
        }));
        lines.extend(
            h.selection
                .edges
                .iter()
                .flat_map(|e| edge_line(*e, style.selected)),
        );
        if let Some(Hit::Edge(e)) = h.hover {
            lines.extend(edge_line(e, style.hover));
            for x in h.hover_more.edges.iter().filter(|x| **x != e) {
                lines.extend(edge_line(*x, style.hover));
            }
        }
        self.highlight_lines
            .set(device, "highlighted edges", &lines);
        let point = |id| {
            scene
                .vertices
                .binary_search_by(|(v, _)| v.cmp(&id))
                .ok()
                .map(|i| scene.vertices[i].1)
        };
        let mut dots = Vec::new();
        let mut dot = |p: DVec3, color: Rgba| {
            let r = style.vertex_dot_radius;
            let ring = style.vertex_ring_width * 0.5;
            dots.push(LineInstance::new(p, p, style.vertex_ring, 2.0 * (r + ring)).flags(POINT));
            dots.push(LineInstance::new(p, p, color, 2.0 * (r - ring)).flags(POINT));
        };
        let selected: BTreeSet<_> = h.selection.vertices.iter().copied().collect();
        for v in &selected {
            if let Some(p) = point(*v) {
                dot(p, style.selected);
            }
        }
        if let Some(Hit::Vertex(v)) = h.hover
            && let Some(p) = point(v)
        {
            dot(p, style.hover);
        }
        self.dots.set(device, "vertex dots", &dots);
    }

    /// The outline lines seen from this frame's eye, found again when the
    /// eye or the line style changed.
    fn ensure_outlines(&mut self, device: &wgpu::Device, f: &Frame) {
        if self.outline_src.is_empty() {
            return;
        }
        let s = f.style;
        let width = s.edge_width.max(s.profile_width);
        // A parallel view sees outlines as from very far back.
        let viewpoint = if f.lens.parallel {
            f.camera.eye - f.camera.forward() * (f.camera.distance() * 1e6)
        } else {
            f.camera.eye
        };
        let key = (
            viewpoint.as_vec3().to_array(),
            s.edge.0,
            width,
            s.faded_alpha,
        );
        if self.outline_key == Some(key) {
            return;
        }
        self.outline_key = Some(key);
        let lines: Vec<LineInstance> = self
            .outline_src
            .lines(viewpoint)
            .iter()
            .map(|l| {
                let color = if l.faded {
                    s.edge.with_alpha(s.faded_alpha)
                } else {
                    s.edge
                };
                // On the face's own rim as seen: its face never hides it.
                let mut x = LineInstance::new(l.a, l.b, color, width);
                x.faces = [l.index as u32 + 1, 0];
                x
            })
            .collect();
        self.outlines.set(device, "outlines", &lines);
    }

    fn ensure_grid(&mut self, device: &wgpu::Device, style: &Style) {
        if self.grid_style.as_ref() == Some(style) {
            return;
        }
        let mut lines = Vec::new();
        let n = if style.show_grid { style.grid_lines } else { 0 };
        let sp = style.grid_spacing;
        let step = style.grid_major_every.max(1);
        for k in -n..=n {
            if k == 0 {
                continue;
            }
            let major = k % step == 0;
            let (c, a, w) = if major {
                (
                    style.grid_major,
                    style.grid_major_alpha,
                    style.grid_major_width,
                )
            } else {
                (
                    style.grid_minor,
                    style.grid_minor_alpha,
                    style.grid_minor_width,
                )
            };
            let color = c.with_alpha(crate::style::alpha(a));
            let mut s = -n;
            while s < n {
                let s1 = (s + step).min(n);
                let (x, y0, y1) = (f64::from(k) * sp, f64::from(s) * sp, f64::from(s1) * sp);
                lines.push(
                    LineInstance::new(DVec3::new(x, y0, 0.0), DVec3::new(x, y1, 0.0), color, w)
                        .flags(FADE | PUSH_BACK),
                );
                lines.push(
                    LineInstance::new(DVec3::new(y0, x, 0.0), DVec3::new(y1, x, 0.0), color, w)
                        .flags(FADE | PUSH_BACK),
                );
                s = s1;
            }
        }
        let l = style.axis_length;
        let pos = crate::style::alpha(style.axis_alpha);
        let neg = crate::style::alpha(style.axis_negative_alpha);
        let axes = if style.show_axes { 3 } else { 0 };
        for (i, dir) in [DVec3::X, DVec3::Y, DVec3::Z]
            .into_iter()
            .enumerate()
            .take(axes)
        {
            let c = style.axes[i];
            lines.push(
                LineInstance::new(DVec3::ZERO, dir * l, c.with_alpha(pos), style.axis_width)
                    .flags(PUSH_BACK),
            );
            if i < 2 {
                lines.push(
                    LineInstance::new(-dir * l, DVec3::ZERO, c.with_alpha(neg), style.axis_width)
                        .dashed(style.axis_negative_dash)
                        .flags(PUSH_BACK),
                );
            }
        }
        self.grid.set(device, "grid and axes", &lines);
        self.grid_style = Some(*style);
    }

    /// The ground grid and the axes, as boxes (kept apart, so the eye is
    /// rarely inside one and the near plane can stay well away from it).
    fn ground_boxes(style: &Style) -> [(DVec3, DVec3); 4] {
        let g = f64::from(style.grid_lines) * style.grid_spacing;
        let l = style.axis_length;
        [
            (DVec3::new(-g, -g, 0.0), DVec3::new(g, g, 0.0)),
            (DVec3::new(-l, 0.0, 0.0), DVec3::new(l, 0.0, 0.0)),
            (DVec3::new(0.0, -l, 0.0), DVec3::new(0.0, l, 0.0)),
            (DVec3::ZERO, DVec3::new(0.0, 0.0, l)),
        ]
    }

    /// The hover, selection and preview tints over the faces drawn.
    fn draw_tints(&self, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_bind_group(2, &self.tex_groups[0], &[]);
        for p in &self.tints {
            pass.set_pipeline(p);
            for (idx, slots) in [
                (&self.selected_faces, &[SELECT_TINT, STIPPLE][..]),
                (&self.hover_faces, &[HOVER_TINT][..]),
                (&self.preview_faces, &[PREVIEW][..]),
            ] {
                if let Some(b) = &idx.buffer {
                    pass.set_index_buffer(b.slice(..), wgpu::IndexFormat::Uint32);
                    for slot in slots {
                        pass.set_bind_group(1, &self.draws[*slot].group, &[]);
                        pass.draw_indexed(0..idx.count, 0, 0..1);
                    }
                }
            }
        }
    }

    /// Accurate X-ray: every face added into the two targets, whatever its
    /// order, then laid over the picture, then the tints.
    fn accurate_xray(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        target: &Target,
        vb: &wgpu::Buffer,
        ib: &wgpu::Buffer,
    ) {
        let depth = || {
            Some(wgpu::RenderPassDepthStencilAttachment {
                view: &target.depth_view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            })
        };
        let clear = |view, c: f64| {
            Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: c,
                        g: c,
                        b: c,
                        a: c,
                    }),
                    store: wgpu::StoreOp::Store,
                },
            })
        };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("accurate x-ray faces"),
            color_attachments: &[
                clear(&target.accum_view, 0.0),
                clear(&target.reveal_view, 1.0),
            ],
            depth_stencil_attachment: depth(),
            ..Default::default()
        });
        pass.set_bind_group(0, &self.globals_group, &[]);
        pass.set_bind_group(1, &self.draws[PLAIN].group, &[]);
        pass.set_bind_group(3, &self.shadow_group, &[]);
        pass.set_vertex_buffer(0, vb.slice(..));
        pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
        pass.set_pipeline(&self.oit);
        for b in &self.batches {
            pass.set_bind_group(2, &self.tex_groups[b.group], &[]);
            pass.draw_indexed(b.range.clone(), 0, 0..1);
        }
        drop(pass);
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("accurate x-ray over the picture"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &target.color_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: depth(),
            ..Default::default()
        });
        pass.set_pipeline(&self.oit_composite);
        pass.set_bind_group(0, &target.oit_group, &[]);
        pass.draw(0..3, 0..1);
        pass.set_bind_group(0, &self.globals_group, &[]);
        pass.set_bind_group(1, &self.draws[PLAIN].group, &[]);
        pass.set_bind_group(3, &self.shadow_group, &[]);
        pass.set_vertex_buffer(0, vb.slice(..));
        self.draw_tints(&mut pass);
    }

    /// Draw one frame into the viewport texture.
    /// How many texture bind groups have been made so far: a scene built
    /// again with the same textures makes none (View & Materials Polish
    /// part 5).
    pub fn texture_groups_made(&self) -> u64 {
        self.groups_made
    }

    pub fn render(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        f: &Frame,
    ) {
        self.ensure_grid(device, f.style);
        self.ensure_outlines(device, f);
        let Some(target) = &self.target else {
            return;
        };
        let [w, h] = target.size;
        let ppp = f.ppp.max(0.1);
        let mut view = View::with_lens(
            &f.camera,
            f64::from(w) / f64::from(ppp),
            f64::from(h) / f64::from(ppp),
            f.lens,
        );
        // Drawn relative to the camera's own eye (a parallel view's stands
        // far back for picking), so positions keep their precision.
        view.eye = f.camera.eye;
        let mut boxes = Self::ground_boxes(f.style).to_vec();
        boxes.extend(f.bounds);
        let (near, far) = fit_depth(&view, &boxes);
        let vp = lens_view_proj(&view, near, far).as_mat4();
        // A parallel view clips no line at a near plane (clip w is 1).
        let near_clip = if view.parallel.is_some() { 0.0 } else { near };
        let (eye_hi, eye_lo) = split(view.eye);
        let s = f.style;
        let c = |c: Rgba| c.to_f32();
        let light = DVec3::from_array(s.light).normalize().as_vec3();
        let sd = DVec3::from_array(s.shadow_dir).normalize().as_vec3();
        // The sun's view of the model, relative to the eye (PLAN 4).
        let sun_vp = f
            .bounds
            .filter(|_| s.face_shadows && s.faces != FaceDraw::None && f.traced.is_none())
            .map(|(lo, hi)| sun_view_proj(DVec3::from_array(s.light), lo, hi, view.eye));
        // Fog runs over the model's own depth from the eye (PLAN 1.14).
        let fog = match (s.fog, f.bounds) {
            (Some([a, b]), Some((lo, hi))) => {
                let (mut dn, mut df) = (f64::MAX, f64::MIN);
                for i in 0..8 {
                    let p = DVec3::new(
                        if i & 1 == 0 { lo.x } else { hi.x },
                        if i & 2 == 0 { lo.y } else { hi.y },
                        if i & 4 == 0 { lo.z } else { hi.z },
                    );
                    let d = (p - view.eye).dot(view.f);
                    dn = dn.min(d);
                    df = df.max(d);
                }
                let dn = dn.max(0.0);
                let at = |t: f32| (dn + f64::from(t) * (df - dn)) as f32;
                (at(a), at(b).max(at(a) + 1e-6))
            }
            _ => (0.0, 0.0),
        };
        let globals = Globals {
            view_proj: vp.to_cols_array_2d(),
            eye_hi: [eye_hi[0], eye_hi[1], eye_hi[2], 0.0],
            eye_lo: [eye_lo[0], eye_lo[1], eye_lo[2], near_clip as f32],
            viewport: [
                w as f32,
                h as f32,
                ppp,
                (view.horizon_y() * f64::from(ppp)) as f32,
            ],
            light: [light.x, light.y, light.z, s.ambient],
            params: [s.diffuse, s.profile_width, s.grid_fade, GRID_PUSH],
            front: c(s.face_front),
            back: c(s.face_back),
            sky_top: c(s.sky_top),
            sky_horizon: c(s.sky_horizon),
            // Without the ground, the sky fills the background.
            ground_horizon: c(if s.show_ground {
                s.ground_near_horizon
            } else {
                s.sky_horizon
            }),
            ground_bottom: c(if s.show_ground {
                s.ground_bottom
            } else {
                s.sky_horizon
            }),
            shadow: [sd.x, sd.y, sd.z, s.shadow_alpha],
            stipple: [
                s.stipple_tile,
                s.stipple_dot,
                ZEBRA_BANDS / s.zebra_width.max(0.1),
                s.zebra_angle,
            ],
            light_vp: sun_vp.map_or([[0.0; 4]; 4], |m| m.as_mat4().to_cols_array_2d()),
            shadow_map: [
                if sun_vp.is_some() { 1.0 } else { 0.0 },
                SHADOW_BIAS,
                1.0 / SHADOW_SIZE as f32,
                if s.zebra { 1.0 } else { 0.0 },
            ],
            look: [
                view.f.x as f32,
                view.f.y as f32,
                view.f.z as f32,
                if view.parallel.is_some() { 1.0 } else { 0.0 },
            ],
            veil: [
                if s.show_ground { s.ground_opacity } else { 0.0 },
                if s.ground_below { 1.0 } else { 0.0 },
                fog.0,
                fog.1,
            ],
        };
        queue.write_buffer(&self.globals, 0, bytemuck::bytes_of(&globals));
        let tint = |col: Rgba, a: f32, mode: f32| Draw {
            color: {
                let mut v = col.to_f32();
                v[3] *= a;
                v
            },
            mode: [mode, 1.0, 0.0, 0.0],
        };
        let hidden = match s.hidden_lines {
            HiddenLines::Off | HiddenLines::Faint => [2.0, s.hidden_alpha, 0.0, 0.0],
            HiddenLines::Dashed => [1.0, s.hidden_alpha, s.hidden_dash[0], s.hidden_dash[1]],
        };
        let draws = [
            Draw {
                color: [0.0; 4],
                mode: [0.0, 1.0, 0.0, 0.0],
            },
            tint(s.hover, s.hover_face_alpha, 0.0),
            tint(s.selected, s.selected_face_alpha, 0.0),
            tint(s.stipple, 1.0, 1.0),
            Draw {
                color: [0.0; 4],
                mode: hidden,
            },
            Draw {
                color: self.preview_color,
                mode: [2.0, 1.0, 0.0, 0.0],
            },
        ];
        for (slot, d) in self.draws.iter().zip(draws) {
            queue.write_buffer(&slot.buffer, 0, bytemuck::bytes_of(&d));
        }

        if let (Some(_), Some(vb), Some(ib)) =
            (sun_vp, &self.face_vertices, &self.face_indices.buffer)
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("sun shadow map"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.shadow_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_pipeline(&self.shadow_map);
            pass.set_bind_group(0, &self.globals_group, &[]);
            pass.set_vertex_buffer(0, vb.slice(..));
            pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..self.opaque_count, 0, 0..1);
        }

        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("viewport faces"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &target.color_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::WHITE),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &target.depth_view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(0.0),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        pass.set_bind_group(0, &self.globals_group, &[]);
        pass.set_bind_group(1, &self.draws[PLAIN].group, &[]);
        pass.set_bind_group(2, &self.tex_groups[0], &[]);
        pass.set_bind_group(3, &self.shadow_group, &[]);
        pass.set_pipeline(&self.bg);
        pass.draw(0..3, 0..1);
        if !self.game.is_empty() {
            pass.set_pipeline(&self.game_pipe);
            for g in &self.game {
                pass.set_bind_group(2, &g.group, &[]);
                pass.set_vertex_buffer(0, g.vertices.slice(..));
                pass.set_index_buffer(g.indices.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..g.count, 0, 0..1);
            }
            pass.set_bind_group(2, &self.tex_groups[0], &[]);
        }

        // Accurate X-ray (View & Materials Polish part 3).
        let accurate = s.faces == FaceDraw::XRay && s.xray_accurate && f.traced.is_none();
        let faces = (s.faces != FaceDraw::None).then_some(()).and(
            self.face_vertices
                .as_ref()
                .zip(self.face_indices.buffer.as_ref()),
        );
        if let Some((vb, ib)) = faces {
            pass.set_vertex_buffer(0, vb.slice(..));
            if f.shadow && f.traced.is_none() {
                pass.set_pipeline(&self.shadow);
                pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..self.opaque_count, 0, 0..1);
            }
            pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
            // X-ray blends every face; otherwise the solid ones first, then
            // the see-through ones from the back to the front.
            let xray = s.faces == FaceDraw::XRay;
            let pipes: &[wgpu::RenderPipeline] = if accurate {
                std::slice::from_ref(&self.xray_depth)
            } else if xray {
                &self.xray
            } else {
                &self.faces
            };
            for p in pipes {
                pass.set_pipeline(p);
                for b in &self.batches {
                    if xray || b.range.end <= self.opaque_count {
                        pass.set_bind_group(2, &self.tex_groups[b.group], &[]);
                        pass.draw_indexed(b.range.clone(), 0, 0..1);
                    }
                }
            }
            if let (false, Some(cb)) = (xray, &self.clear_indices) {
                let order = clear_order(&self.clear_tris, view.eye);
                let idx: Vec<u32> = order
                    .iter()
                    .flat_map(|&k| self.clear_tris[k].indices)
                    .collect();
                queue.write_buffer(cb, 0, bytemuck::cast_slice(&idx));
                pass.set_index_buffer(cb.slice(..), wgpu::IndexFormat::Uint32);
                // Runs of triangles with the same textures, each drawn far
                // sides then near sides.
                let mut at = 0usize;
                while at < order.len() {
                    let group = self.clear_tris[order[at]].group;
                    let end = order[at..]
                        .iter()
                        .position(|&k| self.clear_tris[k].group != group)
                        .map_or(order.len(), |n| at + n);
                    let range = (at * 3) as u32..(end * 3) as u32;
                    pass.set_bind_group(2, &self.tex_groups[group], &[]);
                    for p in self.clear.iter().rev() {
                        pass.set_pipeline(p);
                        pass.draw_indexed(range.clone(), 0, 0..1);
                    }
                    at = end;
                }
            }
        }
        if let Some(view) = f.traced {
            self.lay.draw(device, &mut pass, view);
            pass.set_bind_group(0, &self.globals_group, &[]);
            pass.set_bind_group(1, &self.draws[PLAIN].group, &[]);
            pass.set_bind_group(3, &self.shadow_group, &[]);
        }
        if faces.is_some() && !accurate {
            self.draw_tints(&mut pass);
        }
        drop(pass);
        if let (true, Some((vb, ib))) = (accurate, faces) {
            self.accurate_xray(encoder, target, vb, ib);
        }

        // Which face is in front at each pixel, for the lines.
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("viewport face ids"),
            color_attachments: &[&target.ids_view, &target.planes_view].map(|view| {
                Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })
            }),
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &target.depth_view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        // Only solid faces hide lines (X-ray and Wireframe show them all).
        if let (Some(vb), Some(ib), FaceDraw::Solid) =
            (&self.face_vertices, &self.face_indices.buffer, s.faces)
        {
            pass.set_bind_group(0, &self.globals_group, &[]);
            pass.set_bind_group(1, &self.draws[PLAIN].group, &[]);
            pass.set_bind_group(2, &self.tex_groups[0], &[]);
            pass.set_bind_group(3, &self.shadow_group, &[]);
            pass.set_vertex_buffer(0, vb.slice(..));
            pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
            // See-through faces hide no lines.
            for p in &self.ids {
                pass.set_pipeline(p);
                pass.draw_indexed(0..self.opaque_count, 0, 0..1);
            }
        }
        // Game tires hide lines behind them too.
        if s.faces == FaceDraw::Solid && !self.game.is_empty() {
            pass.set_bind_group(0, &self.globals_group, &[]);
            pass.set_bind_group(1, &self.draws[PLAIN].group, &[]);
            pass.set_bind_group(3, &self.shadow_group, &[]);
            pass.set_pipeline(&self.game_ids);
            for g in &self.game {
                pass.set_bind_group(2, &g.group, &[]);
                pass.set_vertex_buffer(0, g.vertices.slice(..));
                pass.set_index_buffer(g.indices.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..g.count, 0, 0..1);
            }
        }
        drop(pass);

        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("viewport lines"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &target.color_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_bind_group(0, &self.globals_group, &[]);
        pass.set_bind_group(1, &self.draws[PLAIN].group, &[]);
        pass.set_bind_group(2, &target.ids_group, &[]);
        pass.set_pipeline(&self.line);
        if f.traced.is_none() {
            self.grid.draw(&mut pass);
        }
        if s.show_lines && f.traced.is_none() {
            self.edges.draw(&mut pass);
            if s.faces != FaceDraw::None {
                self.outlines.draw(&mut pass);
            }
            if s.hidden_lines != HiddenLines::Off {
                pass.set_bind_group(1, &self.draws[HIDDEN].group, &[]);
                self.edges.draw(&mut pass);
                pass.set_bind_group(1, &self.draws[PLAIN].group, &[]);
            }
        }
        if s.show_points && f.traced.is_none() {
            self.points.draw(&mut pass);
        }
        self.highlight_lines.draw(&mut pass);
        self.dots.draw(&mut pass);
        if let Some((b, n)) = &self.overlay_tris {
            pass.set_pipeline(&self.tris);
            pass.set_vertex_buffer(0, b.slice(..));
            pass.draw(0..*n, 0..1);
            pass.set_pipeline(&self.line);
        }
        self.overlay.draw(&mut pass);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two see-through faces crossing: their triangles interleave from the
    /// back to the front, rather than one face wholly before the other.
    #[test]
    fn see_through_triangles_sort_one_by_one() {
        let tri = |y: f64, group: usize| ClearTri {
            centre: DVec3::new(0.0, y, 0.0),
            indices: [0; 3],
            group,
        };
        // Face A's triangles at 1 and 4 m, face B's at 2 and 3 m.
        let tris = [tri(1.0, 1), tri(4.0, 1), tri(2.0, 2), tri(3.0, 2)];
        assert_eq!(clear_order(&tris, DVec3::ZERO), vec![1, 3, 2, 0]);
    }
}
