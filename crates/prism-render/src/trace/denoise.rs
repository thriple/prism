//! The denoiser (brief 69 part 4): evens out the grain of the picture so
//! far, going by what each pixel shows (see `denoise.wgsl`).

use wgpu::util::DeviceExt;

/// Rays a pixel's colour, normal and distance are averaged from: enough
/// for smooth edges, and more where a lens blurs what they see.
const GUIDES: [u32; 2] = [16, 256];

pub fn guides(blurred: bool) -> u32 {
    GUIDES[usize::from(blurred)]
}

/// How far each round looks, in pixels.
const STEPS: [i32; 5] = [1, 2, 4, 8, 16];

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Uniforms {
    right: [f32; 3],
    foc: f32,
    up: [f32; 3],
    width: f32,
    forward: [f32; 3],
    height: f32,
    parallel: f32,
    step: i32,
    loose: f32,
    look: u32,
    gain: [f32; 3],
    pad: u32,
}

pub struct Denoiser {
    guide: wgpu::ComputePipeline,
    prepare: wgpu::ComputePipeline,
    spread: wgpu::ComputePipeline,
    finish: wgpu::ComputePipeline,
    guide_layout: wgpu::BindGroupLayout,
    layout: wgpu::BindGroupLayout,
}

/// Its buffers for one picture.
pub struct Room {
    guide_group: wgpu::BindGroup,
    guides: wgpu::Buffer,
    work: [wgpu::Buffer; 2],
}

/// How far apart light may be and still be averaged, in its noise: with one
/// sample, and with 256 or more.
const LOOSE: [f32; 2] = [5.0, 1.5];

fn mix([a, b]: [f32; 2], k: f32) -> f32 {
    a + (b - a) * k.clamp(0.0, 1.0)
}

impl Denoiser {
    /// `module` is the path tracer's shader, and `scene` and `lights` its
    /// layouts.
    pub fn new(
        device: &wgpu::Device,
        module: &wgpu::ShaderModule,
        scene: &wgpu::BindGroupLayout,
        lights: &wgpu::BindGroupLayout,
    ) -> Denoiser {
        let entry = |binding: u32, ty: wgpu::BindingType| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty,
            count: None,
        };
        let buffer = |ty: wgpu::BufferBindingType| wgpu::BindingType::Buffer {
            ty,
            has_dynamic_offset: false,
            min_binding_size: None,
        };
        let read = buffer(wgpu::BufferBindingType::Storage { read_only: true });
        let write = buffer(wgpu::BufferBindingType::Storage { read_only: false });
        let guide_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("guides"),
            entries: &[entry(2, write)],
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("denoise"),
            entries: &[
                entry(0, buffer(wgpu::BufferBindingType::Uniform)),
                entry(1, read),
                entry(2, read),
                entry(3, read),
                entry(4, write),
                entry(
                    5,
                    wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: wgpu::TextureFormat::Rgba8Unorm,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                ),
            ],
        });
        let own = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("denoise"),
            source: wgpu::ShaderSource::Wgsl(
                concat!(include_str!("denoise.wgsl"), include_str!("tone.wgsl")).into(),
            ),
        });
        let pipeline =
            |name: &str, module: &wgpu::ShaderModule, groups: &[Option<&wgpu::BindGroupLayout>]| {
                let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some(name),
                    bind_group_layouts: groups,
                    ..Default::default()
                });
                device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                    label: Some(name),
                    layout: Some(&layout),
                    module,
                    entry_point: Some(name),
                    compilation_options: Default::default(),
                    cache: None,
                })
            };
        Denoiser {
            guide: pipeline(
                "guide",
                module,
                &[Some(scene), Some(&guide_layout), Some(lights)],
            ),
            prepare: pipeline("prepare", &own, &[Some(&layout)]),
            spread: pipeline("spread", &own, &[Some(&layout)]),
            finish: pipeline("finish", &own, &[Some(&layout)]),
            guide_layout,
            layout,
        }
    }

    pub fn room(&self, device: &wgpu::Device, [w, h]: [u32; 2]) -> Room {
        let buffer = |label: &str| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: u64::from(w) * u64::from(h) * 16,
                usage: wgpu::BufferUsages::STORAGE,
                mapped_at_creation: false,
            })
        };
        let guides = buffer("guides");
        Room {
            guide_group: device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("guides"),
                layout: &self.guide_layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 2,
                    resource: guides.as_entire_binding(),
                }],
            }),
            guides,
            work: [buffer("denoise a"), buffer("denoise b")],
        }
    }

    /// Add one ray to each pixel's guide; groups 0 and 2 are the tracer's.
    pub fn guide(&self, pass: &mut wgpu::ComputePass, room: &Room, [w, h]: [u32; 2]) {
        pass.set_bind_group(1, &room.guide_group, &[]);
        pass.set_pipeline(&self.guide);
        pass.dispatch_workgroups(w.div_ceil(8), h.div_ceil(8), 1);
    }

    /// Turn the sums into an even picture.
    #[allow(clippy::too_many_arguments)]
    pub fn run(
        &self,
        device: &wgpu::Device,
        pass: &mut wgpu::ComputePass,
        room: &Room,
        shot: &super::Uniforms,
        set: &super::Settings,
        samples: u32,
        sums: &wgpu::Buffer,
        picture: &wgpu::TextureView,
    ) {
        // How different neighbours' light may be, in their noise: a lot at
        // first, when the noise itself is a guess, and little at the end.
        let loose = mix(LOOSE, (samples as f32).log2() / 8.0) * set.smooth.max(1e-3);
        let group = |step: i32, from: usize| {
            let uniforms = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("denoise"),
                contents: bytemuck::bytes_of(&Uniforms {
                    right: shot.right,
                    foc: shot.foc,
                    up: shot.up,
                    width: shot.width,
                    forward: shot.forward,
                    height: shot.height,
                    parallel: shot.parallel,
                    step,
                    loose,
                    look: set.look,
                    gain: set.gain,
                    pad: 0,
                }),
                usage: wgpu::BufferUsages::UNIFORM,
            });
            let whole = [
                &uniforms,
                sums,
                &room.guides,
                &room.work[from],
                &room.work[1 - from],
            ];
            let mut entries: Vec<_> = whole
                .iter()
                .enumerate()
                .map(|(i, b)| wgpu::BindGroupEntry {
                    binding: i as u32,
                    resource: b.as_entire_binding(),
                })
                .collect();
            entries.push(wgpu::BindGroupEntry {
                binding: 5,
                resource: wgpu::BindingResource::TextureView(picture),
            });
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("denoise"),
                layout: &self.layout,
                entries: &entries,
            })
        };
        let mut go = |pipeline: &wgpu::ComputePipeline, step: i32, from: usize| {
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &group(step, from), &[]);
            pass.dispatch_workgroups(
                (shot.width as u32).div_ceil(8),
                (shot.height as u32).div_ceil(8),
                1,
            );
        };
        go(&self.prepare, 0, 1);
        let mut at = 0;
        for step in STEPS {
            go(&self.spread, step, at);
            at = 1 - at;
        }
        go(&self.finish, 0, at);
    }
}
