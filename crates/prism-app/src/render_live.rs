//! The Render View's work on the GPU (brief 69): loads the scene into the
//! path tracer when an edit is done, traces a frame's worth at a time (a
//! coarse picture while things move), and reads the picture back to save
//! it. Made when it is switched on, dropped when it is switched off.

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc::Receiver;

use prism_doc::LightKind;
use prism_render::trace::{
    Bump, LightShape, Lighting, Pacer, Raw, Settings, SkyImage, Surface, TraceLight, TraceScene,
    Tracer,
};
use web_time::Instant;

use crate::mcp::image::Rgba;

/// How long the model must be still before it is loaded again (seconds):
/// a drag changes it every frame.
const SETTLE: f64 = 0.15;

/// How long the view, lamps and settings must be still before the full
/// picture starts (seconds).
const REST: f64 = 0.15;

/// What the scene was made from: tab, model version, the colours of
/// Default faces, and whether all is clay.
pub type SceneKey = (usize, u64, [prism_view::style::Rgba; 2], bool);

/// What to render this frame.
pub struct Job<'a> {
    /// The picture's size in pixels.
    pub size: [u32; 2],
    pub key: SceneKey,
    pub scene: &'a prism_render::Scene,
    pub style: &'a prism_render::Style,
    pub camera: prism_render::Camera,
    pub lens: prism_render::camera::Lens,
    pub surface: &'a dyn Fn(prism_topo::MaterialId) -> Option<Surface>,
    pub lighting: Lighting,
    pub settings: Settings,
    /// Samples each pixel gets before the picture is done.
    pub samples: u32,
    pub paused: bool,
    /// Read the picture back.
    pub save: bool,
}

/// How it stands after a frame.
#[derive(Default)]
pub struct Progress {
    /// The picture to show in the viewport. None while the model changes:
    /// the viewport shows it as usual.
    pub picture: Option<wgpu::TextureView>,
    pub samples: u32,
    /// Draw another frame soon: `Some(0.0)` for at once.
    pub again: Option<f64>,
    /// Why there is no picture.
    pub problem: Option<String>,
    /// The picture asked for with `save`, a few frames later.
    pub saved: Option<Rgba>,
}

/// A material as the tracer reads it (`None`: the document has none).
pub fn surface_of(s: &prism_tools::Session, id: prism_topo::MaterialId) -> Option<Surface> {
    let (m, relief) = s.material(id)?;
    let p = m.surface();
    let bump = relief.and_then(|(image, depth)| {
        let px = image.viewport()?;
        Some(Bump {
            key: image.id().0,
            width: px.width,
            height: px.height,
            rgba: px.rgba.clone(),
            size: m.image_size()?,
            depth,
        })
    });
    Some(Surface {
        opacity: p.base[3],
        roughness: p.roughness,
        metalness: p.metalness,
        glow: p.glow,
        emission: p.emission,
        glass: p.glass,
        ior: p.ior,
        coat: p.coat,
        coat_roughness: p.coat_roughness,
        bump,
        grain: if p.grain > 0.0 {
            prism_doc::material::grain_size(p.grain)
        } else {
            0.0
        },
        film: [p.film, p.film_shift],
    })
}

/// The document's render settings as the tracer reads them.
pub fn settings_of(r: &prism_doc::RenderSettings, denoise: bool) -> Settings {
    use prism_doc::Look;
    Settings {
        bounces: r.bounces,
        blur: r.blur,
        focus: r.focus,
        gain: r.gain(),
        look: match r.look {
            Look::Neutral => 0,
            Look::Film => 1,
            Look::Plain => 2,
        },
        denoise,
        smooth: r.smooth,
    }
}

/// The document's lamps, sky image and levels as the tracer reads them. A
/// lamp shown alone puts everything else out.
pub fn lighting_of(s: &prism_tools::Session) -> Lighting {
    let solo = s.light_solo();
    let e = s.environment();
    let lights = s
        .lights()
        .into_iter()
        .filter(|(id, l)| match solo {
            Some(one) => *id == one,
            None => l.on && l.brightness > 0.0,
        })
        .map(|(_, l)| {
            let far = l.at.distance(l.target);
            // A lamp of no size would be endlessly bright.
            let ball = |r: f64| r.max(far * 1e-3);
            TraceLight {
                shape: match l.kind {
                    LightKind::Point { radius } => LightShape::Ball {
                        radius: ball(radius),
                    },
                    LightKind::Spot {
                        radius,
                        angle,
                        soft,
                    } => LightShape::Spot {
                        radius: ball(radius),
                        inner: angle * 0.5 * (1.0 - soft),
                        outer: angle * 0.5,
                    },
                    LightKind::Area { width, height } => LightShape::Panel { width, height },
                },
                at: l.at,
                aim: l.aim(),
                across: l.across(),
                // Brightness is what its target shows.
                power: l.color.map(|c| c * l.brightness * (far * far) as f32),
            }
        })
        .collect();
    let alone = solo.is_some();
    Lighting {
        lights,
        image: e
            .image
            .as_ref()
            .filter(|_| !alone)
            .and_then(|id| Some((id, s.image(id)?.sky()?)))
            .map(|(id, sky)| SkyImage {
                key: id.0.clone(),
                width: sky.width,
                height: sky.height,
                rgb: sky.rgb.clone(),
                level: sky.level,
            }),
        turn: e.turn,
        shown: e.shown,
        sky: if alone { 0.0 } else { e.sky },
        sun: if alone { 0.0 } else { e.sun },
        glows: !alone,
    }
}

/// Why this GPU cannot render, if it cannot.
pub fn cannot(device: &wgpu::Device, gpu: &wgpu::AdapterInfo) -> Option<String> {
    if !Tracer::supported(&device.limits()) {
        Some("This GPU or browser cannot render: it has no compute shaders (WebGPU).".into())
    } else if Tracer::stand_in(gpu) {
        Some(
            "Rendering needs the graphics card's driver, and Windows is running without it.".into(),
        )
    } else {
        None
    }
}

/// A picture on its way back from the GPU.
pub struct Reading {
    buffer: wgpu::Buffer,
    /// 0 waiting, 1 done, 2 failed.
    state: Arc<AtomicU8>,
    size: [u32; 2],
    row: u32,
}

impl Reading {
    /// Once its copy was sent to the GPU: `None` while it is not here yet,
    /// `Some(None)` if it failed.
    pub fn poll(&self, device: &wgpu::Device) -> Option<Option<Rgba>> {
        if self.state.load(Ordering::Acquire) == NOT_ASKED {
            self.state.store(WAITING, Ordering::Release);
            let state = self.state.clone();
            self.buffer
                .slice(..)
                .map_async(wgpu::MapMode::Read, move |res| {
                    state.store(if res.is_ok() { DONE } else { FAILED }, Ordering::Release);
                });
        }
        let _ = device.poll(wgpu::PollType::Poll);
        match self.state.load(Ordering::Acquire) {
            DONE => Some(finish_read(self)),
            FAILED => Some(None),
            _ => None,
        }
    }
}

#[derive(Default)]
pub struct Live {
    tracer: Option<Tracer>,
    /// How coarse the picture is while things move, and when they last did.
    pacer: Pacer,
    moved: Option<Instant>,
    /// The scene loaded or being built.
    loaded: Option<SceneKey>,
    /// The last one seen, and since when.
    seen: Option<(SceneKey, Instant)>,
    building: Option<Receiver<TraceScene>>,
    problem: Option<String>,
    /// When the last frame traced, if it did, and whether it was coarse.
    last: Option<(Instant, bool)>,
    /// The picture is to be saved, once it is a full one.
    save: bool,
    reading: Option<Reading>,
}

impl Live {
    pub fn frame(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        ctx: &egui::Context,
        job: &Job,
    ) -> Progress {
        if let Some(why) = cannot(device, &device.adapter_info()) {
            return Progress {
                problem: Some(why),
                ..Default::default()
            };
        }
        let now = Instant::now();
        let mut again: Option<f64> = None;
        let mut sooner = |t: f64| again = Some(again.map_or(t, |a| a.min(t)));
        // A changed model is loaded once it has been still a moment; the
        // first at once.
        if self.seen.as_ref().is_none_or(|(k, _)| *k != job.key) {
            self.seen = Some((job.key, now));
        }
        if self.loaded != Some(job.key) && self.building.is_none() {
            let still = self
                .seen
                .as_ref()
                .map_or(0.0, |(_, t)| now.duration_since(*t).as_secs_f64());
            if self.loaded.is_none() || still >= SETTLE {
                self.loaded = Some(job.key);
                let raw = Raw::of(job.scene, job.style, job.surface);
                self.building = Some(build(if job.key.3 { raw.clay() } else { raw }, ctx));
            } else {
                sooner(SETTLE - still);
            }
        }
        let tracer = self.tracer.get_or_insert_with(|| Tracer::new(device));
        if let Some(s) = self.building.as_ref().and_then(|r| r.try_recv().ok()) {
            self.building = None;
            self.problem = tracer.set_scene(device, &s).err();
            sooner(0.0);
        }
        self.save |= job.save;
        if self.loaded != Some(job.key) || self.building.is_some() || !tracer.loaded() {
            self.last = None;
            return Progress {
                again,
                problem: self.problem.clone(),
                ..Default::default()
            };
        }
        tracer.set(&job.settings);
        let rest = self
            .moved
            .is_some_and(|t| now.duration_since(t).as_secs_f64() >= REST);
        tracer.hurry(self.pacer.divide(), rest);
        if tracer.aim(
            device,
            queue,
            job.size,
            &job.camera,
            job.lens,
            job.style,
            &job.lighting,
        ) {
            self.moved = Some(now);
        }
        let quick = tracer.quick();
        if let Some((last, was)) = self.last.take()
            && was == quick
        {
            let dt = now.duration_since(last).as_secs_f64();
            if quick {
                self.pacer.frame(dt);
            } else {
                tracer.pace(dt);
            }
        }
        let mut enc = device.create_command_encoder(&Default::default());
        // One sample at least, so a pause still shows where you look.
        let most = if job.paused { 1 } else { job.samples };
        if tracer.step(device, queue, &mut enc, most) || quick {
            self.last = Some((now, quick));
            sooner(0.0);
        }
        if self.save
            && self.reading.is_none()
            && !quick
            && tracer.samples() > 0
            && let Some(t) = tracer.texture()
        {
            self.reading = Some(start_read(device, &mut enc, t));
            self.save = false;
        }
        queue.submit([enc.finish()]);
        let mut saved = None;
        if let Some(r) = &self.reading {
            match r.poll(device) {
                Some(p) => {
                    saved = p;
                    self.reading = None;
                }
                None => sooner(0.0),
            }
        }
        Progress {
            picture: tracer.texture().map(|t| t.create_view(&Default::default())),
            samples: tracer.samples(),
            again,
            problem: self.problem.clone(),
            saved,
        }
    }

    /// The picture, for the assistant.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn picture(&self) -> Option<&wgpu::Texture> {
        self.tracer
            .as_ref()
            .filter(|t| t.loaded())
            .and_then(|t| t.texture())
    }
}

const WAITING: u8 = 0;
const DONE: u8 = 1;
const FAILED: u8 = 2;
/// The copy is recorded but not yet sent to the GPU.
const NOT_ASKED: u8 = 3;

/// Build the triangle tree away from the interface, where there are
/// threads.
pub fn build(raw: Raw, ctx: &egui::Context) -> Receiver<TraceScene> {
    let (tx, rx) = std::sync::mpsc::channel();
    let ctx = ctx.clone();
    let work = move || {
        let _ = tx.send(raw.finish());
        ctx.request_repaint();
    };
    #[cfg(not(target_arch = "wasm32"))]
    std::thread::spawn(work);
    #[cfg(target_arch = "wasm32")]
    work();
    rx
}

pub fn start_read(
    device: &wgpu::Device,
    enc: &mut wgpu::CommandEncoder,
    t: &wgpu::Texture,
) -> Reading {
    let size = [t.width(), t.height()];
    let row = (size[0] * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("render to save"),
        size: u64::from(row) * u64::from(size[1]),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    enc.copy_texture_to_buffer(
        t.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: None,
            },
        },
        t.size(),
    );
    Reading {
        buffer,
        state: Arc::new(AtomicU8::new(NOT_ASKED)),
        size,
        row,
    }
}

fn finish_read(r: &Reading) -> Option<Rgba> {
    let data = r.buffer.slice(..).get_mapped_range().ok()?;
    let [w, h] = r.size;
    let mut px = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        let at = (y * r.row) as usize;
        px.extend_from_slice(&data[at..at + (w * 4) as usize]);
    }
    Some(Rgba { w, h, px })
}
