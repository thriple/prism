//! GPU setup and the per-frame draw: the viewport's picture (when it
//! changed), then the screen with the egui interface over it.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use winit::dpi::PhysicalSize;
use winit::window::Window;

/// The window background behind the app's frame, from the theme layer.
const CLEAR: egui::Color32 = prism_ui::theme::color::SURFACE;

pub struct Gpu {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    adapter_info: wgpu::AdapterInfo,
    egui: egui_wgpu::Renderer,
    viewport: prism_render::gpu::Renderer,
    /// The viewport's picture, as egui knows it.
    viewport_texture: Option<egui::TextureId>,
    thumbs: Thumbs,
    /// The Render View's path tracer, while it is open (brief 69).
    live: Option<crate::render_live::Live>,
    /// The image being rendered (Render Image).
    image: Option<crate::render_final::Final>,
}

/// The Components window's pictures (brief 57 part 1): each component
/// drawn off screen from the iso view, again only when its geometry
/// changes. Made on first use.
#[derive(Default)]
struct Thumbs {
    renderer: Option<prism_render::gpu::Renderer>,
    made: BTreeMap<u32, Thumb>,
    /// The styles' pictures, by style name.
    styles: BTreeMap<String, StyleThumb>,
}

struct StyleThumb {
    /// The style it shows.
    look: prism_view::ViewStyle,
    id: egui::TextureId,
    _texture: wgpu::Texture,
}

struct Thumb {
    /// What it shows.
    model: prism_topo::Model,
    id: egui::TextureId,
    _texture: wgpu::Texture,
}

/// A component's picture, in pixels each way.
pub const THUMB_PX: u32 = 96;

/// What the viewport needs this frame.
pub struct ViewportDraw<'a> {
    /// Its size in pixels.
    pub size: [u32; 2],
    /// The scene, when it changed.
    pub upload: Option<&'a prism_render::Scene>,
    /// The highlight, when it changed.
    pub highlight: Option<(&'a prism_render::Scene, prism_render::gpu::Highlight)>,
    /// The tools' feedback, when it changed.
    pub overlay: Option<&'a prism_view::overlay::Overlay>,
    /// Wheels drawn as their game version, with the scene.
    pub game: &'a [prism_view::wheel::GameDraw],
    /// Draw the picture again (camera, scene, highlight or style changed).
    pub redraw: bool,
    pub frame: prism_render::gpu::Frame<'a>,
}

impl Gpu {
    pub async fn new(window: Arc<Window>) -> Self {
        let instance = wgpu::util::new_instance_with_webgpu_detection(
            wgpu::InstanceDescriptor::new_without_display_handle_from_env(),
        )
        .await;
        let surface = instance
            .create_surface(window.clone())
            .expect("could not create a drawing surface");
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
                apply_limit_buckets: false,
            })
            .await
            .expect("no suitable GPU adapter");
        let adapter_info = adapter.get_info();
        log::info!("GPU adapter: {adapter_info:?}");

        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("prism device"),
                required_limits: limits(&adapter.limits()),
                ..Default::default()
            })
            .await
            .expect("could not open the GPU device");

        let size = window.inner_size();
        let caps = surface.get_capabilities(&adapter);
        let format = pick_format(&caps.formats);
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: wgpu::PresentMode::AutoVsync,
            desired_maximum_frame_latency: 2,
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
            color_space: wgpu::SurfaceColorSpace::Auto,
        };
        surface.configure(&device, &config);

        let egui = egui_wgpu::Renderer::new(&device, format, egui_wgpu::RendererOptions::default());
        let viewport = prism_render::gpu::Renderer::new(&device);

        Self {
            surface,
            device,
            queue,
            config,
            adapter_info,
            egui,
            viewport,
            viewport_texture: None,
            thumbs: Thumbs::default(),
            live: None,
            image: None,
        }
    }

    /// The components' pictures made so far.
    pub fn thumb_ids(&self) -> BTreeMap<u32, egui::TextureId> {
        self.thumbs.made.iter().map(|(d, t)| (*d, t.id)).collect()
    }

    /// Whether the picture of `def` already shows `model`.
    pub fn thumb_current(&self, def: u32, model: &prism_topo::Model) -> bool {
        self.thumbs
            .made
            .get(&def)
            .is_some_and(|t| t.model == *model)
    }

    /// Forget the pictures of components no longer listed.
    pub fn keep_thumbs(&mut self, defs: &BTreeSet<u32>) {
        let gone: Vec<u32> = self
            .thumbs
            .made
            .keys()
            .filter(|d| !defs.contains(d))
            .copied()
            .collect();
        for d in gone {
            if let Some(t) = self.thumbs.made.remove(&d) {
                self.egui.free_texture(&t.id);
            }
        }
    }

    /// Draw the picture of `def` from its geometry, in the viewport's
    /// colours without the grid, axes or ground shadow.
    pub fn draw_thumb(&mut self, def: u32, model: &prism_topo::Model, style: &prism_render::Style) {
        let old = self.thumbs.made.get(&def).map(|t| t.id);
        let Some((id, texture)) = self.picture(model, style, old) else {
            return;
        };
        self.thumbs.made.insert(
            def,
            Thumb {
                model: model.clone(),
                id,
                _texture: texture,
            },
        );
    }

    /// The styles' pictures made so far (View & Materials Polish part 1).
    pub fn style_thumb_ids(&self) -> BTreeMap<String, egui::TextureId> {
        self.thumbs
            .styles
            .iter()
            .map(|(n, t)| (n.clone(), t.id))
            .collect()
    }

    /// Whether the picture of style `name` already shows `look`.
    pub fn style_thumb_current(&self, name: &str, look: &prism_view::ViewStyle) -> bool {
        self.thumbs
            .styles
            .get(name)
            .is_some_and(|t| t.look == *look)
    }

    /// Forget the pictures of styles no longer listed.
    pub fn keep_style_thumbs(&mut self, names: &BTreeSet<String>) {
        let gone: Vec<String> = self
            .thumbs
            .styles
            .keys()
            .filter(|n| !names.contains(*n))
            .cloned()
            .collect();
        for n in gone {
            if let Some(t) = self.thumbs.styles.remove(&n) {
                self.egui.free_texture(&t.id);
            }
        }
    }

    /// Draw the sample model in style `look`, as style `name`'s picture.
    pub fn draw_style_thumb(
        &mut self,
        name: &str,
        look: &prism_view::ViewStyle,
        model: &prism_topo::Model,
    ) {
        let style = prism_render::Style {
            show_grid: false,
            show_axes: false,
            ..look.apply(&prism_render::Style::default())
        };
        let old = self.thumbs.styles.get(name).map(|t| t.id);
        let Some((id, texture)) = self.picture(model, &style, old) else {
            return;
        };
        self.thumbs.styles.insert(
            name.to_owned(),
            StyleThumb {
                look: look.clone(),
                id,
                _texture: texture,
            },
        );
    }

    /// Draw `model` from the iso view into a picture egui can show,
    /// reusing texture id `old` when there is one.
    fn picture(
        &mut self,
        model: &prism_topo::Model,
        style: &prism_render::Style,
        old: Option<egui::TextureId>,
    ) -> Option<(egui::TextureId, wgpu::Texture)> {
        let scene = prism_render::Scene::build(model);
        let (lo, hi) = scene.bounds?;
        let style = prism_render::Style {
            show_grid: false,
            show_axes: false,
            ground_shadow: false,
            ..*style
        };
        let (device, queue) = (&self.device, &self.queue);
        let r = self
            .thumbs
            .renderer
            .get_or_insert_with(|| prism_render::gpu::Renderer::new(device));
        r.resize(device, THUMB_PX, THUMB_PX);
        r.set_scene(device, queue, &scene, &style);
        r.set_highlight(device, &scene, &Default::default(), &style);
        let iso = prism_render::camera::standard_view("iso").unwrap_or(prism_math::DVec3::X);
        let camera = prism_render::Camera {
            eye: -iso,
            target: prism_math::DVec3::ZERO,
        }
        .extents(lo, hi, 1.0);
        let mut enc = device.create_command_encoder(&Default::default());
        r.render(
            device,
            queue,
            &mut enc,
            &prism_render::gpu::Frame {
                camera,
                lens: Default::default(),
                ppp: 1.0,
                style: &style,
                shadow: false,
                bounds: scene.bounds,
                traced: None,
            },
        );
        let src = r.color_texture()?;
        let size = src.size();
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("component picture"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: src.format(),
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        enc.copy_texture_to_texture(src.as_image_copy(), texture.as_image_copy(), size);
        queue.submit([enc.finish()]);
        let view = texture.create_view(&Default::default());
        let id = match old {
            Some(old) => {
                self.egui.update_egui_texture_from_wgpu_texture(
                    device,
                    &view,
                    wgpu::FilterMode::Linear,
                    old,
                );
                old
            }
            None => self
                .egui
                .register_native_texture(device, &view, wgpu::FilterMode::Linear),
        };
        Some((id, texture))
    }

    pub fn adapter_summary(&self) -> String {
        format!(
            "{} ({:?})",
            self.adapter_info.name, self.adapter_info.backend
        )
    }

    pub fn resize(&mut self, size: PhysicalSize<u32>) {
        if size.width == 0 || size.height == 0 {
            // Minimised: keep the old surface until the window comes back.
            return;
        }
        self.config.width = size.width;
        self.config.height = size.height;
        self.surface.configure(&self.device, &self.config);
    }

    /// The viewport's last picture, read back from the GPU (the MCP
    /// server's screenshot). Waits for the GPU, so native only.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn read_viewport(&self) -> Option<crate::mcp::image::Rgba> {
        self.read(self.viewport.color_texture()?)
    }

    /// The Render View's picture so far, the same way.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn read_render(&self) -> Option<crate::mcp::image::Rgba> {
        self.read(self.live.as_ref()?.picture()?)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn read(&self, tex: &wgpu::Texture) -> Option<crate::mcp::image::Rgba> {
        let (w, h) = (tex.width(), tex.height());
        let row = (w * 4).div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
            * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let buf = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("screenshot"),
            size: u64::from(row * h),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut enc = self.device.create_command_encoder(&Default::default());
        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buf,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: Some(h),
                },
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit([enc.finish()]);
        let slice = buf.slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| {});
        self.device.poll(wgpu::PollType::wait_indefinitely()).ok()?;
        let data = slice.get_mapped_range().ok()?;
        let mut px = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            px.extend_from_slice(&data[(y * row) as usize..(y * row + w * 4) as usize]);
        }
        Some(crate::mcp::image::Rgba { w, h, px })
    }

    /// Trace one frame's worth of the Render View.
    pub fn trace(
        &mut self,
        ctx: &egui::Context,
        job: &crate::render_live::Job,
    ) -> crate::render_live::Progress {
        self.live
            .get_or_insert_default()
            .frame(&self.device, &self.queue, ctx, job)
    }

    /// Start Render Image.
    pub fn start_image(
        &mut self,
        ctx: &egui::Context,
        raw: prism_render::trace::Raw,
        order: crate::render_final::Order,
    ) -> Result<(), String> {
        let f =
            crate::render_final::Final::start(&self.device, &self.adapter_info, ctx, raw, order)?;
        self.image = Some(f);
        Ok(())
    }

    /// One frame's worth of it, if one is being rendered.
    pub fn image_frame(&mut self) -> Option<crate::render_final::Step> {
        let step = self.image.as_mut()?.frame(&self.device, &self.queue);
        if matches!(step, crate::render_final::Step::Done(_)) {
            self.image = None;
        }
        Some(step)
    }

    /// End it now: with what it has, or with nothing.
    pub fn end_image(&mut self, keep: bool) {
        match &mut self.image {
            Some(f) if keep => f.finish = true,
            _ => self.image = None,
        }
    }

    pub fn tracing(&self) -> bool {
        self.live.is_some()
    }

    /// The Render View closed: free what it held.
    pub fn end_trace(&mut self) {
        self.live = None;
    }

    /// The viewport's picture for egui to show (after the first frame).
    pub fn viewport_texture(&self) -> Option<egui::TextureId> {
        self.viewport_texture
    }

    /// Get the viewport's picture ready: size, scene, highlight. Returns
    /// whether it must be drawn this frame.
    fn prepare_viewport(&mut self, v: &ViewportDraw) -> bool {
        let [w, h] = v.size;
        let mut redraw = v.redraw;
        if self.viewport.resize(&self.device, w, h) {
            let view = self.viewport.color_view().expect("just made");
            match self.viewport_texture {
                None => {
                    self.viewport_texture = Some(self.egui.register_native_texture(
                        &self.device,
                        view,
                        wgpu::FilterMode::Nearest,
                    ));
                }
                Some(id) => self.egui.update_egui_texture_from_wgpu_texture(
                    &self.device,
                    view,
                    wgpu::FilterMode::Nearest,
                    id,
                ),
            }
            redraw = true;
        }
        if let Some(scene) = v.upload {
            self.viewport
                .set_scene(&self.device, &self.queue, scene, v.frame.style);
            self.viewport.set_game(&self.device, &self.queue, v.game);
            redraw = true;
        }
        if let Some((scene, h)) = &v.highlight {
            self.viewport
                .set_highlight(&self.device, scene, h, v.frame.style);
            redraw = true;
        }
        if let Some(o) = v.overlay {
            self.viewport.set_overlay(&self.device, o);
            redraw = true;
        }
        redraw
    }

    pub fn render(
        &mut self,
        jobs: &[egui::ClippedPrimitive],
        mut textures: egui::TexturesDelta,
        pixels_per_point: f32,
        viewport: Option<ViewportDraw>,
    ) {
        // Apply texture changes even if this frame is skipped, so none are lost.
        for (id, deltas) in textures.set.drain() {
            for delta in &deltas {
                self.egui
                    .update_texture(&self.device, &self.queue, id, delta);
            }
        }
        let freed: Vec<egui::TextureId> = textures.free.drain().collect();
        let draw_viewport = viewport.as_ref().is_some_and(|v| self.prepare_viewport(v));
        let frame = viewport
            .as_ref()
            .filter(|_| draw_viewport)
            .map(|v| &v.frame);
        self.draw(jobs, pixels_per_point, frame);
        for id in &freed {
            self.egui.free_texture(id);
        }
    }

    fn draw(
        &mut self,
        jobs: &[egui::ClippedPrimitive],
        pixels_per_point: f32,
        viewport: Option<&prism_render::gpu::Frame>,
    ) {
        let frame = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(t)
            | wgpu::CurrentSurfaceTexture::Suboptimal(t) => t,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                self.surface.configure(&self.device, &self.config);
                return;
            }
            wgpu::CurrentSurfaceTexture::Timeout
            | wgpu::CurrentSurfaceTexture::Occluded
            | wgpu::CurrentSurfaceTexture::Validation => return,
        };
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());

        let screen = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [self.config.width, self.config.height],
            pixels_per_point,
        };
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("frame"),
            });
        if let Some(f) = viewport {
            self.viewport
                .render(&self.device, &self.queue, &mut encoder, f);
        }
        let mut buffers =
            self.egui
                .update_buffers(&self.device, &self.queue, &mut encoder, jobs, &screen);

        {
            let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("clear and overlay"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(clear_color(self.config.format)),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            let mut pass = pass.forget_lifetime();
            self.egui.render(&mut pass, jobs, &screen);
        }

        buffers.push(encoder.finish());
        self.queue.submit(buffers);
        self.queue.present(frame);
    }
}

/// The least the viewport needs, and what the path tracer needs where the
/// adapter has it (WebGL2 does not).
fn limits(has: &wgpu::Limits) -> wgpu::Limits {
    let base = wgpu::Limits::downlevel_webgl2_defaults().using_resolution(has.clone());
    if !prism_render::trace::Tracer::supported(has) {
        return base;
    }
    wgpu::Limits {
        max_storage_buffers_per_shader_stage: has.max_storage_buffers_per_shader_stage,
        max_storage_textures_per_shader_stage: has.max_storage_textures_per_shader_stage,
        max_storage_buffer_binding_size: has.max_storage_buffer_binding_size,
        max_buffer_size: has.max_buffer_size,
        max_dynamic_uniform_buffers_per_pipeline_layout: has
            .max_dynamic_uniform_buffers_per_pipeline_layout,
        max_compute_workgroup_storage_size: has.max_compute_workgroup_storage_size,
        max_compute_invocations_per_workgroup: has.max_compute_invocations_per_workgroup,
        max_compute_workgroup_size_x: has.max_compute_workgroup_size_x,
        max_compute_workgroup_size_y: has.max_compute_workgroup_size_y,
        max_compute_workgroup_size_z: has.max_compute_workgroup_size_z,
        max_compute_workgroups_per_dimension: has.max_compute_workgroups_per_dimension,
        ..base
    }
}

/// Prefer a plain (non-sRGB) 8-bit format, which egui expects; fall back to
/// whatever the surface offers first.
fn pick_format(formats: &[wgpu::TextureFormat]) -> wgpu::TextureFormat {
    formats
        .iter()
        .copied()
        .find(|f| {
            matches!(
                f,
                wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Rgba8Unorm
            )
        })
        .unwrap_or(formats[0])
}

/// The clear colour for this surface format. An sRGB surface expects linear
/// values; a plain one takes the sRGB values as they are.
fn clear_color(format: wgpu::TextureFormat) -> wgpu::Color {
    let [r, g, b] = [CLEAR.r(), CLEAR.g(), CLEAR.b()].map(|c| {
        let c = f64::from(c) / 255.0;
        if format.is_srgb() {
            srgb_to_linear(c)
        } else {
            c
        }
    });
    wgpu::Color { r, g, b, a: 1.0 }
}

fn srgb_to_linear(c: f64) -> f64 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_surface_gets_srgb_values_unchanged() {
        let c = clear_color(wgpu::TextureFormat::Bgra8Unorm);
        assert!((c.r - f64::from(CLEAR.r()) / 255.0).abs() < 1e-12);
        assert!((c.b - f64::from(CLEAR.b()) / 255.0).abs() < 1e-12);
    }

    #[test]
    fn srgb_surface_gets_linear_values() {
        let c = clear_color(wgpu::TextureFormat::Bgra8UnormSrgb);
        // Linear light is darker than the sRGB value for dark greys.
        let srgb = f64::from(CLEAR.r()) / 255.0;
        assert!((c.r - srgb_to_linear(srgb)).abs() < 1e-12);
        assert!(c.r < srgb * 0.2, "r was {}", c.r);
        // The known value for #26: about 0.019.
        assert!((srgb_to_linear(38.0 / 255.0) - 0.019_382).abs() < 1e-5);
    }

    #[test]
    fn prefers_a_plain_format() {
        let formats = [
            wgpu::TextureFormat::Bgra8UnormSrgb,
            wgpu::TextureFormat::Bgra8Unorm,
        ];
        assert_eq!(pick_format(&formats), wgpu::TextureFormat::Bgra8Unorm);
        assert_eq!(
            pick_format(&[wgpu::TextureFormat::Rgba16Float]),
            wgpu::TextureFormat::Rgba16Float
        );
    }
}
