//! The path tracer (brief 69): follows light through the scene the
//! viewport shows, on the GPU's compute shaders. Each call adds samples to
//! a picture that sharpens over time; the same scene, view and number of
//! samples give the same picture.

pub mod bvh;
mod denoise;
mod light;
mod pace;
mod scene;

pub use light::{LightShape, Lighting, SkyImage, TraceLight};
pub use scene::{Bump, Raw, Surface, TraceScene};

use glam::DVec3;
use prism_view::Style;
use prism_view::camera::{Camera, Lens, View};
use wgpu::util::DeviceExt;

pub use pace::Pacer;

/// How to make the picture, besides what is in it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// How often light may bounce between faces.
    pub bounces: u32,
    /// How wide a point far behind the focus is smeared, as a part of the
    /// picture's height (0: all is sharp), and what is sharp (`None`: what
    /// the camera turns about).
    pub blur: f32,
    pub focus: Option<DVec3>,
    /// What light is multiplied by before it is shown.
    pub gain: [f32; 3],
    /// Colours as they are until nearly white (0), like film (1), or as
    /// they are throughout (2).
    pub look: u32,
    /// Even out the grain, and how strongly (0 to 1).
    pub denoise: bool,
    pub smooth: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            bounces: 8,
            blur: 0.0,
            focus: None,
            gain: [1.0; 3],
            look: 0,
            denoise: false,
            smooth: 1.0,
        }
    }
}

/// How much light a white face gets from an open sky, and from the sun
/// square to it, at View Settings' usual light and shade.
const SKY_LIGHT: f32 = 0.55;
const SUN_LIGHT: f32 = 0.6;
/// How soft the sun's shadows are: the spread of its disc (tangent). A
/// little wider than the real sun's, which looks hard in a small scene.
const SUN_SPREAD: f32 = 0.02;
/// The ground melts into the backdrop by this many model sizes away.
const GROUND_FADE: f32 = 16.0;

/// Pixels traced in one frame: never fewer, so slow GPUs still get there.
const LEAST_WORK: u32 = 1 << 15;
/// The pieces of work one frame can hold.
const SLOTS: u32 = 16;
/// A uniform slot's size (WebGPU's alignment).
const SLOT: u64 = 256;

#[repr(C)]
#[derive(Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
struct Uniforms {
    eye: [f32; 3],
    foc: f32,
    right: [f32; 3],
    width: f32,
    up: [f32; 3],
    height: f32,
    forward: [f32; 3],
    parallel: f32,
    sun: [f32; 3],
    spread: f32,
    sun_light: f32,
    sky_light: f32,
    ground_z: f32,
    eps: f32,
    sky_top: [f32; 4],
    sky_horizon: [f32; 4],
    ground_horizon: [f32; 4],
    ground_bottom: [f32; 4],
    row0: u32,
    row1: u32,
    sample: u32,
    lamps: u32,
    tris: u32,
    ground: u32,
    fade: f32,
    lamp_power: f32,
    map_width: u32,
    map_height: u32,
    map_chance: f32,
    map_turn: f32,
    seen_sky: f32,
    map_seen: u32,
    lights: u32,
    glows: u32,
    gain: [f32; 3],
    look: u32,
    lens: f32,
    focus: f32,
    bounces: u32,
    pad: u32,
}

struct Loaded {
    group: wgpu::BindGroup,
    origin: DVec3,
    radius: f32,
    tris: u32,
    lamps: u32,
    lamp_power: f32,
}

struct Target {
    size: [u32; 2],
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    sums: wgpu::Buffer,
    group: wgpu::BindGroup,
}

/// What the picture's texture shows.
#[derive(Clone, Copy, PartialEq)]
enum Shown {
    /// The samples as they are.
    Grain,
    /// Evened out, from so many samples and guides.
    Even(u32, u32),
    /// Something older: other settings.
    Stale,
}

pub struct Tracer {
    trace: wgpu::ComputePipeline,
    resolve: wgpu::ComputePipeline,
    scene_layout: wgpu::BindGroupLayout,
    target_layout: wgpu::BindGroupLayout,
    uniforms: wgpu::Buffer,
    lights_layout: wgpu::BindGroupLayout,
    lights: Option<light::Loaded>,
    scene: Option<Loaded>,
    target: Option<Target>,
    /// What the picture so far shows.
    shot: Option<Uniforms>,
    /// The shot at full size: what was asked for last.
    asked: Option<Uniforms>,
    /// Quick while things move (see [`Tracer::hurry`]): how coarse, and
    /// whether they have come to rest.
    hurry: Option<(u32, bool)>,
    /// This shot is a quick one: a whole sample every step.
    quick: bool,
    /// The picture of the other size (the coarse one, or the full one),
    /// and its denoiser's room. It shows until the new one has a sample.
    spare: Option<(Target, Option<denoise::Room>)>,
    /// The denoiser, once it is first used, and its buffers for this size
    /// of picture.
    denoiser: Option<denoise::Denoiser>,
    room: Option<denoise::Room>,
    settings: Settings,
    /// Guides done for it.
    guides: u32,
    shown: Shown,
    module: wgpu::ShaderModule,
    /// Whole samples done, and the rows of the next.
    sample: u32,
    row: u32,
    /// Pixels to trace a frame.
    work: u32,
}

impl Tracer {
    /// Whether this GPU (or browser) can trace.
    pub fn supported(limits: &wgpu::Limits) -> bool {
        limits.max_storage_buffers_per_shader_stage >= 8
            && limits.max_compute_invocations_per_workgroup >= 64
    }

    /// The most pixels a picture may have: 16 bytes each in one buffer.
    pub fn most_pixels(limits: &wgpu::Limits) -> u64 {
        limits
            .max_storage_buffer_binding_size
            .min(limits.max_buffer_size)
            / 16
    }

    /// Windows' stand-in for a graphics driver. With the shader compiler
    /// that comes with Windows it works for minutes and then shows black;
    /// with the newer one (DXC, as in CI) it is fine.
    pub fn stand_in(gpu: &wgpu::AdapterInfo) -> bool {
        gpu.backend == wgpu::Backend::Dx12 && gpu.device_type == wgpu::DeviceType::Cpu
    }

    pub fn new(device: &wgpu::Device) -> Tracer {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("trace"),
            source: wgpu::ShaderSource::Wgsl(
                concat!(include_str!("trace.wgsl"), include_str!("tone.wgsl")).into(),
            ),
        });
        let entry = |binding: u32, ty: wgpu::BindingType| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty,
            count: None,
        };
        let storage = |read_only: bool| wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only },
            has_dynamic_offset: false,
            min_binding_size: None,
        };
        let uniform = wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: true,
            min_binding_size: wgpu::BufferSize::new(size_of::<Uniforms>() as u64),
        };
        let mut entries = vec![entry(0, uniform)];
        entries.extend((1..7).map(|b| entry(b, storage(true))));
        let scene_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("trace scene"),
            entries: &entries,
        });
        let target_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("trace picture"),
            entries: &[
                entry(0, storage(false)),
                entry(
                    1,
                    wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: wgpu::TextureFormat::Rgba8Unorm,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                ),
            ],
        });
        let lights_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("trace lights"),
            entries: &[
                entry(0, storage(true)),
                entry(
                    1,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
            ],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("trace"),
            bind_group_layouts: &[
                Some(&scene_layout),
                Some(&target_layout),
                Some(&lights_layout),
            ],
            ..Default::default()
        });
        let pipeline = |name: &str| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(name),
                layout: Some(&layout),
                module: &module,
                entry_point: Some(name),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        Tracer {
            trace: pipeline("trace"),
            resolve: pipeline("resolve"),
            uniforms: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("trace uniforms"),
                // One more for the guides, and one to show the picture.
                size: SLOT * u64::from(SLOTS + 2),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            scene_layout,
            target_layout,
            lights_layout,
            lights: None,
            scene: None,
            target: None,
            shot: None,
            asked: None,
            hurry: None,
            quick: false,
            spare: None,
            denoiser: None,
            room: None,
            settings: Settings::default(),
            guides: 0,
            shown: Shown::Grain,
            module,
            sample: 0,
            row: 0,
            work: LEAST_WORK * 8,
        }
    }

    /// Load a scene; the picture starts again. Refused when this GPU
    /// cannot hold it.
    pub fn set_scene(&mut self, device: &wgpu::Device, s: &TraceScene) -> Result<(), String> {
        let most = device
            .limits()
            .max_storage_buffer_binding_size
            .min(device.limits().max_buffer_size);
        // An empty buffer cannot be bound: a missing part is one blank.
        let bytes: [&[u8]; 6] = [
            bytemuck::cast_slice(&s.nodes),
            bytemuck::cast_slice(&s.tris),
            bytemuck::cast_slice(&s.shades),
            bytemuck::cast_slice(&s.mats),
            bytemuck::cast_slice(&s.texels),
            bytemuck::cast_slice(&s.lamps),
        ];
        if bytes.iter().any(|b| b.len() as u64 > most) {
            self.scene = None;
            return Err("The model is too big for this GPU to render.".into());
        }
        let buffers = bytes.map(|b| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("trace scene"),
                contents: if b.is_empty() { &[0; 96] } else { b },
                usage: wgpu::BufferUsages::STORAGE,
            })
        });
        let mut entries = vec![wgpu::BindGroupEntry {
            binding: 0,
            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                buffer: &self.uniforms,
                offset: 0,
                size: wgpu::BufferSize::new(size_of::<Uniforms>() as u64),
            }),
        }];
        entries.extend(
            buffers
                .iter()
                .enumerate()
                .map(|(i, b)| wgpu::BindGroupEntry {
                    binding: i as u32 + 1,
                    resource: b.as_entire_binding(),
                }),
        );
        self.scene = Some(Loaded {
            group: device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("trace scene"),
                layout: &self.scene_layout,
                entries: &entries,
            }),
            origin: s.origin,
            radius: s.radius,
            tris: s.tris.len() as u32,
            lamps: s.lamps.len() as u32,
            lamp_power: s.lamp_power,
        });
        self.shot = None;
        self.asked = None;
        Ok(())
    }

    /// Before [`Tracer::aim`]: while things move, trace a picture `divide`
    /// times coarser each way, a whole sample every step, and the full one
    /// once they are at `rest`.
    pub fn hurry(&mut self, divide: u32, rest: bool) {
        self.hurry = Some((divide.max(1), rest));
    }

    /// Point it: the picture starts again if anything it shows changed.
    /// Returns whether it did.
    #[allow(clippy::too_many_arguments)]
    pub fn aim(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        size: [u32; 2],
        camera: &Camera,
        lens: Lens,
        style: &Style,
        lighting: &Lighting,
    ) -> bool {
        let size = size.map(|s| s.clamp(1, device.limits().max_texture_dimension_2d));
        let Some(scene) = &self.scene else {
            return false;
        };
        if self
            .lights
            .as_ref()
            .is_none_or(|l| !l.is(lighting, scene.origin))
        {
            let old = self.lights.take();
            self.lights = Some(light::Loaded::new(
                device,
                queue,
                &self.lights_layout,
                lighting,
                scene.origin,
                old,
            ));
            self.asked = None;
            self.shot = None;
        }
        let map = self.lights.as_ref().and_then(|l| l.map());
        let shot = |size| {
            let set = &self.settings;
            uniforms(scene, size, camera, lens, style, lighting, map, set)
        };
        let asked = shot(size);
        let moved = self.asked != Some(asked);
        let divide = self
            .hurry
            .filter(|(_, rest)| moved || !rest)
            .map(|(divide, _)| divide);
        let size = size.map(|s| s.div_ceil(divide.unwrap_or(1)));
        let shot = shot(size);
        self.asked = Some(asked);
        self.quick = divide.is_some();
        if self.target.as_ref().is_none_or(|t| t.size != size) {
            let old = self.target.take().map(|t| (t, self.room.take()));
            let (target, room) = match std::mem::replace(&mut self.spare, old) {
                Some((t, room)) if t.size == size => (t, room),
                _ => (self.make_target(device, size), None),
            };
            self.target = Some(target);
            self.room = room;
            self.shot = None;
        }
        if self.shot != Some(shot) {
            self.shot = Some(shot);
            self.sample = 0;
            self.row = 0;
            self.guides = 0;
            self.shown = Shown::Grain;
        }
        moved
    }

    fn make_target(&self, device: &wgpu::Device, size: [u32; 2]) -> Target {
        let [width, height] = size;
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("render"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::STORAGE_BINDING
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let sums = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("trace sums"),
            size: u64::from(width) * u64::from(height) * 16,
            usage: wgpu::BufferUsages::STORAGE,
            mapped_at_creation: false,
        });
        let view = texture.create_view(&Default::default());
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("trace picture"),
            layout: &self.target_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: sums.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
            ],
        });
        Target {
            size,
            texture,
            view,
            sums,
            group,
        }
    }

    /// How to make the picture; before [`Tracer::aim`]. What only shows the
    /// light otherwise (gain, look, denoiser) keeps the samples so far.
    pub fn set(&mut self, settings: &Settings) {
        if self.settings != *settings {
            self.settings = *settings;
            self.shown = Shown::Stale;
        }
        if !settings.denoise {
            self.room = None;
            self.guides = 0;
            if let Some((_, room)) = &mut self.spare {
                *room = None;
            }
        }
    }

    fn make_denoiser(&self, device: &wgpu::Device) -> denoise::Denoiser {
        denoise::Denoiser::new(
            device,
            &self.module,
            &self.scene_layout,
            &self.lights_layout,
        )
    }

    /// After [`Tracer::aim`]: make the room the denoiser needs now, not at
    /// the first step, to see whether the GPU has it.
    pub fn reserve(&mut self, device: &wgpu::Device) {
        if let (true, Some(t)) = (self.settings.denoise, &self.target) {
            let size = t.size;
            let d = self.make_denoiser(device);
            self.room = Some(d.room(device, size));
            self.denoiser = Some(d);
        }
    }

    /// How long the last frame took (seconds) while tracing: the next one
    /// does more or less work, to keep the interface quick.
    pub fn pace(&mut self, dt: f64) {
        let most = self
            .target
            .as_ref()
            .map_or(LEAST_WORK, |t| (t.size[0] * t.size[1]).saturating_mul(8))
            .max(LEAST_WORK);
        if dt < 1.0 / 55.0 {
            self.work += self.work / 4;
        } else if dt > 1.0 / 40.0 {
            self.work = self.work / 3 * 2;
        }
        self.work = self.work.clamp(LEAST_WORK, most);
    }

    /// Trace one frame's worth, up to `samples` in all, and show it.
    /// Returns whether there is more to do.
    pub fn step(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        enc: &mut wgpu::CommandEncoder,
        samples: u32,
    ) -> bool {
        let (Some(scene), Some(target), Some(lights), Some(shot)) =
            (&self.scene, &self.target, &self.lights, self.shot)
        else {
            return false;
        };
        let [w, h] = target.size;
        let mut left = match self.sample < samples {
            true if self.quick => w * h,
            true => self.work,
            false => 0,
        };
        let mut slots: Vec<u8> = Vec::new();
        let mut rows = Vec::new();
        while left > 0 && self.sample < samples && (rows.len() as u32) < SLOTS {
            // Whole work groups of 8 rows.
            let n = left.div_ceil(w).next_multiple_of(8).min(h - self.row);
            let u = Uniforms {
                row0: self.row,
                row1: self.row + n,
                sample: self.sample,
                ..shot
            };
            slots.extend_from_slice(bytemuck::bytes_of(&u));
            slots.resize((rows.len() + 1) * SLOT as usize, 0);
            rows.push(n);
            left = left.saturating_sub(n * w);
            self.row += n;
            if self.row >= h {
                self.row = 0;
                self.sample += 1;
            }
        }
        if self.settings.denoise && self.denoiser.is_none() {
            self.denoiser = Some(self.make_denoiser(device));
        }
        let denoiser = self.denoiser.as_ref().filter(|_| self.settings.denoise);
        let guides = denoise::guides(shot.lens > 0.0);
        let guide = denoiser.is_some() && self.guides < guides;
        if guide {
            let u = Uniforms {
                sample: self.guides,
                ..shot
            };
            // In its own slot: the others may still be wanted.
            queue.write_buffer(
                &self.uniforms,
                u64::from(SLOTS) * SLOT,
                bytemuck::bytes_of(&u),
            );
        }
        if !slots.is_empty() {
            queue.write_buffer(&self.uniforms, 0, &slots);
        }
        let show = Uniforms {
            gain: self.settings.gain,
            look: self.settings.look,
            ..shot
        };
        queue.write_buffer(
            &self.uniforms,
            u64::from(SLOTS + 1) * SLOT,
            bytemuck::bytes_of(&show),
        );
        let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("trace"),
            timestamp_writes: None,
        });
        pass.set_bind_group(1, &target.group, &[]);
        pass.set_bind_group(2, lights.group(), &[]);
        pass.set_pipeline(&self.trace);
        for (i, n) in rows.iter().enumerate() {
            pass.set_bind_group(0, &scene.group, &[(i as u64 * SLOT) as u32]);
            pass.dispatch_workgroups(w.div_ceil(8), n.div_ceil(8), 1);
        }
        let more = self.sample < samples;
        let Some(denoiser) = denoiser.filter(|_| self.sample > 0 || guide) else {
            if !rows.is_empty() || self.shown != Shown::Grain {
                self.resolve(&mut pass, target, scene);
                self.shown = Shown::Grain;
            }
            return more;
        };
        let room = self
            .room
            .get_or_insert_with(|| denoiser.room(device, target.size));
        if guide {
            pass.set_bind_group(0, &scene.group, &[(u64::from(SLOTS) * SLOT) as u32]);
            denoiser.guide(&mut pass, room, target.size);
            self.guides += 1;
        }
        let more = more || self.guides < guides;
        if self.sample == 0 {
            self.resolve(&mut pass, target, scene);
            return true;
        }
        // Not after every sample: each time there is a quarter more to go
        // by, and at the end.
        let due = match self.shown {
            Shown::Grain | Shown::Stale => true,
            Shown::Even(s, _) if more => self.sample >= s + s.div_ceil(4),
            done => done != Shown::Even(self.sample, self.guides),
        };
        if due {
            denoiser.run(
                device,
                &mut pass,
                room,
                &shot,
                &self.settings,
                self.sample,
                &target.sums,
                &target.view,
            );
            self.shown = Shown::Even(self.sample, self.guides);
        }
        more
    }

    /// The samples as they are, into the picture.
    fn resolve(&self, pass: &mut wgpu::ComputePass, target: &Target, scene: &Loaded) {
        let [w, h] = target.size;
        pass.set_bind_group(0, &scene.group, &[(u64::from(SLOTS + 1) * SLOT) as u32]);
        pass.set_bind_group(1, &target.group, &[]);
        pass.set_pipeline(&self.resolve);
        pass.dispatch_workgroups(w.div_ceil(8), h.div_ceil(8), 1);
    }

    /// The picture: see-through where nothing is traced yet, unless there
    /// is one of another size to show meanwhile.
    pub fn texture(&self) -> Option<&wgpu::Texture> {
        let spare = self.spare.as_ref().map(|(t, _)| t);
        let t = self.target.as_ref();
        if self.sample == 0 { spare.or(t) } else { t }.map(|t| &t.texture)
    }

    /// Whether the picture is a coarse one, for while things move.
    pub fn quick(&self) -> bool {
        self.quick
    }

    /// Whole samples done.
    pub fn samples(&self) -> u32 {
        self.sample
    }

    pub fn loaded(&self) -> bool {
        self.scene.is_some()
    }
}

#[allow(clippy::too_many_arguments)]
fn uniforms(
    scene: &Loaded,
    [w, h]: [u32; 2],
    camera: &Camera,
    lens: Lens,
    style: &Style,
    lighting: &Lighting,
    map: Option<light::Map>,
    set: &Settings,
) -> Uniforms {
    let view = View::with_lens(camera, f64::from(w), f64::from(h), lens);
    let linear = scene::linear;
    // The view style's sliders, about their usual places.
    let usual = Style::default();
    // Near faces of a small model must not be stepped over, nor far ones
    // met twice.
    let far = (view.eye - scene.origin).length() as f32;
    // How far off what is sharp is, along the way the camera looks. A flat
    // (parallel) view has no lens.
    let focus = (set.focus.unwrap_or(camera.target) - view.eye)
        .dot(view.f)
        .max(1e-3 * f64::from(scene.radius.max(1e-6))) as f32;
    let blur = if view.parallel.is_none() {
        set.blur
    } else {
        0.0
    };
    Uniforms {
        eye: (view.eye - scene.origin).as_vec3().to_array(),
        foc: view.foc as f32,
        right: view.r.as_vec3().to_array(),
        width: w as f32,
        up: view.u.as_vec3().to_array(),
        height: h as f32,
        forward: view.f.as_vec3().to_array(),
        parallel: view.parallel.unwrap_or(0.0) as f32,
        sun: DVec3::from_array(style.light)
            .normalize_or(DVec3::Z)
            .as_vec3()
            .to_array(),
        spread: SUN_SPREAD,
        sun_light: SUN_LIGHT * style.diffuse / usual.diffuse * lighting.sun,
        sky_light: match map {
            Some(m) => m.level * lighting.sky,
            None => SKY_LIGHT * style.ambient / usual.ambient * lighting.sky,
        },
        ground_z: -scene.origin.z as f32,
        eps: 1e-5 * scene.radius + 1e-7 * far,
        sky_top: linear(style.sky_top),
        sky_horizon: linear(style.sky_horizon),
        ground_horizon: linear(style.ground_near_horizon),
        ground_bottom: linear(style.ground_bottom),
        row0: 0,
        row1: 0,
        sample: 0,
        lamps: if lighting.glows { scene.lamps } else { 0 },
        tris: scene.tris,
        ground: u32::from(style.show_ground),
        fade: GROUND_FADE * scene.radius.max(1e-6),
        lamp_power: scene.lamp_power,
        map_width: map.map_or(0, |m| m.width),
        map_height: map.map_or(0, |m| m.height),
        map_chance: map.map_or(0.0, |m| m.chance),
        map_turn: (lighting.turn / std::f64::consts::TAU).rem_euclid(1.0) as f32,
        // A dark sky looks dark; a bright one keeps the viewport's colours.
        seen_sky: lighting.sky.min(1.0),
        map_seen: u32::from(lighting.shown),
        lights: lighting.lights.len() as u32,
        glows: u32::from(lighting.glows),
        // How it is shown is not part of the shot: see `step`.
        gain: [1.0; 3],
        look: 0,
        // A far point is smeared over the lens as seen from the focus.
        lens: 0.5 * blur * focus * h as f32 / view.foc as f32,
        focus: if blur > 0.0 { focus } else { 0.0 },
        bounces: set.bounces,
        pad: 0,
    }
}
