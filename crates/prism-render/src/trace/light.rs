//! Lamps and the sky image, as the path tracer reads them (brief 69 part
//! 3). They are apart from the scene, so changing a lamp loads nothing else.

use std::sync::Arc;

use glam::DVec3;
use wgpu::util::DeviceExt;

/// The light besides the scene's own.
#[derive(Clone, Debug, PartialEq)]
pub struct Lighting {
    pub lights: Vec<TraceLight>,
    /// A panorama in place of the view style's sky.
    pub image: Option<SkyImage>,
    /// Its turn (radians, clockwise from above), and whether the eye sees it.
    pub turn: f64,
    pub shown: bool,
    /// How bright the sky and the sun are; 1 is as usual.
    pub sky: f32,
    pub sun: f32,
    /// Glowing faces glow.
    pub glows: bool,
}

impl Default for Lighting {
    fn default() -> Self {
        Lighting {
            lights: Vec::new(),
            image: None,
            turn: 0.0,
            shown: true,
            sky: 1.0,
            sun: 1.0,
            glows: true,
        }
    }
}

#[derive(Clone, Debug)]
pub struct SkyImage {
    /// Names it.
    pub key: String,
    pub width: u32,
    pub height: u32,
    /// Linear light, from straight up at the top; `level` times it lights a
    /// flat white face to white.
    pub rgb: Arc<Vec<[f32; 3]>>,
    pub level: f32,
}

impl PartialEq for SkyImage {
    fn eq(&self, o: &SkyImage) -> bool {
        self.key == o.key
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LightShape {
    Ball {
        radius: f64,
    },
    /// Full light within `inner` of the way it points, none past `outer`
    /// (radians).
    Spot {
        radius: f64,
        inner: f64,
        outer: f64,
    },
    Panel {
        width: f64,
        height: f64,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TraceLight {
    pub shape: LightShape,
    pub at: DVec3,
    /// The way it points, and a panel's width (unit, square to each other).
    pub aim: DVec3,
    pub across: DVec3,
    /// What a white face shows, square to it on its middle line, one metre
    /// away (linear).
    pub power: [f32; 3],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Packed {
    at: [f32; 3],
    radius: f32,
    aim: [f32; 3],
    inner: f32,
    u: [f32; 3],
    outer: f32,
    v: [f32; 3],
    area: f32,
    power: [f32; 3],
    kind: u32,
}

impl TraceLight {
    fn packed(&self, origin: DVec3) -> Packed {
        let mut p = Packed {
            at: (self.at - origin).as_vec3().to_array(),
            aim: self.aim.as_vec3().to_array(),
            power: self.power,
            ..bytemuck::Zeroable::zeroed()
        };
        match self.shape {
            LightShape::Ball { radius } => p.radius = radius as f32,
            LightShape::Spot {
                radius,
                inner,
                outer,
            } => {
                p.kind = 1;
                p.radius = radius as f32;
                p.outer = outer.cos() as f32;
                p.inner = (inner.cos() as f32).max(p.outer + 1e-5);
            }
            LightShape::Panel { width, height } => {
                p.kind = 2;
                let u = self.across * (width * 0.5);
                let v = self.aim.cross(self.across) * (height * 0.5);
                p.u = u.as_vec3().to_array();
                p.v = v.as_vec3().to_array();
                p.area = (width * height) as f32;
            }
        }
        p
    }
}

/// What the uniforms say of the sky image.
#[derive(Clone, Copy)]
pub(super) struct Map {
    pub width: u32,
    pub height: u32,
    pub level: f32,
    pub chance: f32,
}

/// The sky image's texture.
struct Sky {
    texture: wgpu::Texture,
    map: Map,
}

pub(super) struct Loaded {
    of: Lighting,
    origin: DVec3,
    sky: Sky,
    group: wgpu::BindGroup,
}

/// The image's pixels, each with the share of its row's light up to and
/// with it; and at the end of each row, the share of all the light up to
/// and with that row. Then the chance of aiming at each unit of brightness.
fn shares(s: &SkyImage) -> (Vec<[f32; 4]>, f32) {
    let (w, h) = (s.width as usize, s.height as usize);
    let bright = |p: &[f32; 3]| f64::from(p[0] * 0.2126 + p[1] * 0.7152 + p[2] * 0.0722);
    let rows: Vec<f64> = s
        .rgb
        .chunks(w)
        .enumerate()
        .map(|(y, row)| {
            let down = (y as f64 + 0.5) / h as f64 * std::f64::consts::PI;
            row.iter().map(bright).sum::<f64>() * down.sin()
        })
        .collect();
    let all: f64 = rows.iter().sum::<f64>().max(f64::MIN_POSITIVE);
    let mut out = Vec::with_capacity((w + 1) * h);
    let mut above = 0.0;
    for (row, light) in s.rgb.chunks(w).zip(&rows) {
        let own: f64 = row.iter().map(bright).sum::<f64>().max(f64::MIN_POSITIVE);
        let mut upto = 0.0;
        for p in row {
            upto += bright(p);
            out.push([p[0], p[1], p[2], (upto / own) as f32]);
        }
        above += light;
        out.push([0.0, 0.0, 0.0, (above / all) as f32]);
    }
    let turns = 2.0 * std::f64::consts::PI * std::f64::consts::PI;
    (out, ((w * h) as f64 / (turns * all)) as f32)
}

impl Sky {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue, s: Option<&SkyImage>) -> Sky {
        let (width, height) = s.map_or((0, 1), |s| (s.width, s.height));
        let (px, chance) = s.map_or((vec![[0.0; 4]], 0.0), shares);
        let texture = device.create_texture_with_data(
            queue,
            &wgpu::TextureDescriptor {
                label: Some("trace sky"),
                size: wgpu::Extent3d {
                    width: width + 1,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba32Float,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            bytemuck::cast_slice(&px),
        );
        Sky {
            texture,
            map: Map {
                width,
                height,
                level: s.map_or(0.0, |s| s.level),
                chance,
            },
        }
    }
}

impl Loaded {
    /// `old`: what was loaded before; its sky is kept if it is the same.
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        layout: &wgpu::BindGroupLayout,
        of: &Lighting,
        origin: DVec3,
        old: Option<Loaded>,
    ) -> Loaded {
        let sky = old
            .filter(|o| o.of.image == of.image)
            .map_or_else(|| Sky::new(device, queue, of.image.as_ref()), |o| o.sky);
        let packed: Vec<Packed> = of.lights.iter().map(|l| l.packed(origin)).collect();
        let lights = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("trace lights"),
            contents: if packed.is_empty() {
                &[0; size_of::<Packed>()]
            } else {
                bytemuck::cast_slice(&packed)
            },
            usage: wgpu::BufferUsages::STORAGE,
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("trace lights"),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: lights.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(
                        &sky.texture.create_view(&Default::default()),
                    ),
                },
            ],
        });
        Loaded {
            of: of.clone(),
            origin,
            sky,
            group,
        }
    }

    pub fn is(&self, of: &Lighting, origin: DVec3) -> bool {
        self.of == *of && self.origin == origin
    }

    pub fn map(&self) -> Option<Map> {
        Some(self.sky.map).filter(|m| m.width > 0)
    }

    pub fn group(&self) -> &wgpu::BindGroup {
        &self.group
    }
}
