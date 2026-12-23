//! The path tracer, on the GPU (or Mesa's software one).

use std::collections::BTreeMap;

use prism_math::DVec3;
use prism_render::camera::{Camera, Lens};
use prism_render::trace::{
    LightShape, Lighting, Raw, Settings, SkyImage, Surface, TraceLight, TraceScene, Tracer,
};
use prism_render::{Scene, Style};
use prism_topo::MaterialId;
use prism_view::style::Rgba;

struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
}

fn gpu() -> Option<Gpu> {
    let found = pollster::block_on(async {
        let instance =
            wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions::default())
            .await
            .ok()?;
        // CI runs these there in a step of their own, with DXC.
        if Tracer::stand_in(&adapter.get_info()) && std::env::var_os("PRISM_REQUIRE_GPU").is_none()
        {
            return None;
        }
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                required_limits: wgpu::Limits::default().using_resolution(adapter.limits()),
                ..Default::default()
            })
            .await
            .ok()?;
        Some(Gpu { device, queue })
    });
    assert!(
        found.is_some() || std::env::var_os("PRISM_REQUIRE_GPU").is_none(),
        "no GPU to test with"
    );
    found
}

const W: u32 = 160;
const H: u32 = 120;

/// The picture after `samples`, RGBA from the top.
fn shot(
    g: &Gpu,
    scene: &Scene,
    camera: Camera,
    style: &Style,
    surface: Surface,
    samples: u32,
) -> Vec<[u8; 4]> {
    let made = Raw::of(scene, style, |_| Some(surface.clone())).finish();
    shot_of(g, &made, camera, style, samples)
}

fn shot_of(
    g: &Gpu,
    made: &TraceScene,
    camera: Camera,
    style: &Style,
    samples: u32,
) -> Vec<[u8; 4]> {
    lit_shot(g, made, camera, style, &Lighting::default(), samples)
}

fn lit_shot(
    g: &Gpu,
    made: &TraceScene,
    camera: Camera,
    style: &Style,
    lighting: &Lighting,
    samples: u32,
) -> Vec<[u8; 4]> {
    finished(g, made, camera, style, lighting, samples, false)
}

fn finished(
    g: &Gpu,
    made: &TraceScene,
    camera: Camera,
    style: &Style,
    lighting: &Lighting,
    samples: u32,
    denoise: bool,
) -> Vec<[u8; 4]> {
    let mut t = Tracer::new(&g.device);
    t.set(&Settings {
        denoise,
        ..Default::default()
    });
    t.set_scene(&g.device, made).expect("fits");
    t.aim(
        &g.device,
        &g.queue,
        [W, H],
        &camera,
        Lens::default(),
        style,
        lighting,
    );
    loop {
        let mut enc = g.device.create_command_encoder(&Default::default());
        let more = t.step(&g.device, &g.queue, &mut enc, samples);
        g.queue.submit([enc.finish()]);
        if !more {
            break;
        }
    }
    assert_eq!(t.samples(), samples);
    read(g, &t)
}

fn read(g: &Gpu, t: &Tracer) -> Vec<[u8; 4]> {
    let row = (W * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let buf = g.device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: u64::from(row * H),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let tex = t.texture().expect("aimed");
    let mut enc = g.device.create_command_encoder(&Default::default());
    enc.copy_texture_to_buffer(
        tex.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buf,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: None,
            },
        },
        tex.size(),
    );
    g.queue.submit([enc.finish()]);
    buf.slice(..).map_async(wgpu::MapMode::Read, |_| {});
    g.device
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("drawn");
    let data = buf.slice(..).get_mapped_range().expect("mapped");
    let px: Vec<[u8; 4]> = (0..H)
        .flat_map(|y| {
            data[(y * row) as usize..][..(W * 4) as usize]
                .as_chunks::<4>()
                .0
                .to_vec()
        })
        .collect();
    if let Some(dir) = std::env::var_os("PRISM_TRACE_PICTURES") {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let mut out = format!("P6 {W} {H} 255\n").into_bytes();
        out.extend(px.iter().flat_map(|p| [p[0], p[1], p[2]]));
        std::fs::write(
            std::path::Path::new(&dir).join(format!("trace-{n}.ppm")),
            out,
        )
        .expect("written");
    }
    px
}

fn mean(px: &[[u8; 4]], x: std::ops::Range<u32>, y: std::ops::Range<u32>) -> f64 {
    let mut sum = 0.0;
    let mut n = 0.0;
    for j in y {
        for i in x.clone() {
            let p = px[(j * W + i) as usize];
            sum += f64::from(p[0]) + f64::from(p[1]) + f64::from(p[2]);
            n += 3.0;
        }
    }
    sum / n
}

/// A scene of loose triangles, with smooth normals about `about`.
fn ball(r: f64, about: DVec3, material: MaterialId) -> Scene {
    let model = prism_topo::Model::new();
    let mut s = Scene::build(&model);
    let (n, m) = (32, 16);
    let at = |i: u32, j: u32| {
        // Closed to the last bit: at the seam, and at the poles.
        let i = if j == 0 || j == m { 0 } else { i % n };
        let (a, b) = (
            f64::from(i) / f64::from(n) * std::f64::consts::TAU,
            f64::from(j) / f64::from(m) * std::f64::consts::PI,
        );
        DVec3::new(b.sin() * a.cos(), b.sin() * a.sin(), b.cos())
    };
    for j in 0..m {
        for i in 0..n {
            let q = [at(i, j), at(i, j + 1), at(i + 1, j + 1), at(i + 1, j)];
            let k = s.mesh.positions.len() as u32;
            for p in q {
                s.mesh.positions.push(about + p * r);
                s.mesh.normals.push(p);
                s.mesh.uvs.push(Default::default());
                s.mesh.faces.push(0);
            }
            if j > 0 {
                s.mesh.indices.extend([k, k + 2, k + 3]);
            }
            if j + 1 < m {
                s.mesh.indices.extend([k, k + 1, k + 2]);
            }
        }
    }
    let end = s.mesh.indices.len() as u32;
    s.faces.push(prism_view::scene::SceneFace {
        id: prism_topo::FaceId(1),
        normal: DVec3::Z,
        origin: about,
        u: DVec3::X,
        v: DVec3::Y,
        outer: Vec::new(),
        holes: Vec::new(),
        lo: about - r,
        hi: about + r,
        tris: 0..end,
        faded: false,
        curved: None,
        paint: [Some(material); 2],
        inherited: None,
        cap: false,
        hidden: false,
    });
    s.bounds = Some((about - r, about + r));
    s.palette = BTreeMap::from([(material, Rgba::rgb(255, 255, 255))]);
    s
}

fn looking_at(p: DVec3, from: DVec3) -> Camera {
    Camera {
        eye: p + from,
        target: p,
    }
}

/// Light is neither made nor lost: a white matt ball in an even sky looks
/// exactly like the sky. Far from the axes too.
#[test]
fn a_white_ball_vanishes_in_a_white_sky() {
    let Some(g) = gpu() else { return };
    let grey = Rgba::rgb(170, 170, 170);
    let usual = Style::default();
    let style = Style {
        sky_top: grey,
        sky_horizon: grey,
        show_ground: false,
        diffuse: 0.0,
        // The sky lights as brightly as it looks.
        ambient: usual.ambient / 0.55,
        ..usual
    };
    for about in [DVec3::ZERO, DVec3::new(4000.0, -2500.0, 30.0)] {
        let s = ball(1.0, about, MaterialId(1));
        let c = looking_at(about, DVec3::new(0.0, -5.0, 1.0));
        for (roughness, metalness, slack) in [(1.0, 0.0, 6.0), (0.1, 1.0, 3.0)] {
            let look = Surface {
                roughness,
                metalness,
                ..Default::default()
            };
            let px = shot(&g, &s, c, &style, look, 64);
            let sky = mean(&px, 0..20, 0..20);
            let ball = mean(&px, 70..90, 50..70);
            assert!((sky - ball).abs() < slack, "{sky} {ball} {about}");
        }
    }
}

fn cube() -> prism_topo::Model {
    prism_tools::scenes::cube().model().clone()
}

/// The box throws its shadow away from the sun; the same render twice is
/// the same to the last bit.
#[test]
fn a_box_shades_the_ground() {
    let Some(g) = gpu() else { return };
    let s = Scene::build(&cube());
    let (lo, hi) = s.bounds.expect("a box");
    let mid = (lo + hi) * 0.5;
    // The sun low in the east: the shadow falls west.
    let style = Style {
        light: [1.0, 0.0, 1.0],
        ..Style::default()
    };
    let size = (hi - lo).length();
    let c = looking_at(mid, DVec3::new(0.0, -0.01, 1.0) * size * 3.0);
    let look = Surface {
        roughness: 0.5,
        metalness: 0.0,
        ..Default::default()
    };
    let px = shot(&g, &s, c, &style, look.clone(), 32);
    // From above, east is right. The box hovers 1 m up, so its shadow
    // runs from 4 m west to under it: look 2.5 m out on each side.
    let foc = f64::from(H) * 0.5 / (Lens::default().fov.to_radians() * 0.5).tan();
    let off = (foc * 2.5 / (size * 3.0 + mid.z)) as u32;
    let (cx, cy) = (W / 2, H / 2);
    let west = mean(&px, cx - off - 2..cx - off + 2, cy - 4..cy + 4);
    let east = mean(&px, cx + off - 2..cx + off + 2, cy - 4..cy + 4);
    assert!(east - west > 25.0, "east {east}, west {west}");
    assert!(
        px == shot(&g, &s, c, &style, look.clone(), 32),
        "not repeatable"
    );
}

/// An image sits on a face the way the viewport draws it: its top at the
/// top, its left at the left.
#[test]
fn an_image_is_the_right_way_round() {
    let Some(g) = gpu() else { return };
    let id = MaterialId(1);
    let mut s = ball(1.0, DVec3::ZERO, id);
    // One upright square, 2 m wide, seen from the front.
    let at = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
    s.mesh.positions = at.map(|(x, z)| DVec3::new(x, 0.0, z)).to_vec();
    s.mesh.normals = vec![-DVec3::Y; 4];
    s.mesh.uvs = at
        .map(|(x, z)| prism_math::DVec2::new(x + 1.0, z + 1.0))
        .to_vec();
    s.mesh.faces = vec![0; 4];
    s.mesh.indices = vec![0, 1, 2, 0, 2, 3];
    s.faces[0].tris = 0..6;
    let px: [[u8; 4]; 4] = [
        [255, 0, 0, 255],
        [0, 255, 0, 255],
        [0, 0, 255, 255],
        [255, 255, 255, 255],
    ];
    s.textures.insert(
        id,
        prism_view::scene::SceneTexture {
            key: "four".into(),
            size: [2.0, 2.0],
            width: 2,
            height: 2,
            rgba: std::sync::Arc::new(px.concat()),
            average: Rgba::rgb(128, 128, 128),
            clear: false,
        },
    );
    let look = Surface {
        roughness: 1.0,
        metalness: 0.0,
        ..Default::default()
    };
    let c = looking_at(DVec3::ZERO, DVec3::new(0.0, -5.0, 0.0));
    let out = shot(&g, &s, c, &Style::default(), look, 16);
    let foc = f64::from(H) * 0.5 / (Lens::default().fov.to_radians() * 0.5).tan();
    let q = (foc * 0.5 / 5.0) as u32;
    let (cx, cy) = (W / 2, H / 2);
    let at = |x: u32, y: u32| out[(y * W + x) as usize].map(i32::from);
    let [r, g, b, _] = at(cx - q, cy - q);
    assert!(r > g + 60 && r > b + 60, "top left {r} {g} {b}");
    let [r, g, b, _] = at(cx + q, cy - q);
    assert!(g > r + 60 && g > b + 60, "top right {r} {g} {b}");
    let [r, g, b, _] = at(cx - q, cy + q);
    assert!(b > r + 60 && b > g + 60, "bottom left {r} {g} {b}");
}

/// An even sky that lights as brightly as it looks, and nothing else.
fn even_sky() -> Style {
    let grey = Rgba::rgb(170, 170, 170);
    let usual = Style::default();
    Style {
        sky_top: grey,
        sky_horizon: grey,
        show_ground: false,
        diffuse: 0.0,
        ambient: usual.ambient / 0.55,
        ..usual
    }
}

/// Clear glass in an even sky cannot be seen: what it does not let through
/// it reflects. Solid (it bends light) and thin, coated and frosted.
#[test]
fn a_glass_ball_vanishes_in_an_even_sky() {
    let Some(g) = gpu() else { return };
    let style = even_sky();
    let solid = ball(1.0, DVec3::ZERO, MaterialId(1));
    // A ball with a hole is not solid.
    let mut thin = ball(1.0, DVec3::ZERO, MaterialId(1));
    thin.mesh.indices.truncate(thin.mesh.indices.len() - 6);
    thin.faces[0].tris.end -= 6;
    let clear = Surface {
        roughness: 0.0,
        glass: 1.0,
        ..Default::default()
    };
    let c = looking_at(DVec3::ZERO, DVec3::new(0.0, -5.0, 1.0));
    for (name, s) in [("solid", &solid), ("thin", &thin)] {
        for (roughness, coat, slack) in [(0.0, 0.0, 2.5), (0.0, 1.0, 5.0), (0.5, 0.0, 12.0)] {
            let look = Surface {
                roughness,
                coat,
                ..clear.clone()
            };
            let px = shot(&g, s, c, &style, look, 64);
            let sky = mean(&px, 0..20, 0..20);
            let ball = mean(&px, 70..90, 50..70);
            assert!(
                (sky - ball).abs() < slack,
                "{name} {roughness} {coat}: {sky} {ball}"
            );
        }
    }
}

/// Glass painted on the outside only, as the Paint Bucket does, is glass
/// from inside too.
#[test]
fn glass_painted_outside_is_clear() {
    let Some(g) = gpu() else { return };
    let mut s = ball(1.0, DVec3::ZERO, MaterialId(1));
    s.faces[0].paint[1] = None;
    let look = Surface {
        roughness: 0.0,
        glass: 1.0,
        ..Default::default()
    };
    let c = looking_at(DVec3::ZERO, DVec3::new(0.0, -5.0, 1.0));
    let px = shot(&g, &s, c, &even_sky(), look, 16);
    let (sky, ball) = (mean(&px, 0..20, 0..20), mean(&px, 70..90, 50..70));
    assert!((sky - ball).abs() < 3.0, "{sky} {ball}");
}

/// Square faces, each with its own material: middle, half its side, and
/// the way it faces (up or down).
fn squares(list: &[(DVec3, f64, f64, Rgba)]) -> Scene {
    let mut s = ball(1.0, DVec3::ZERO, MaterialId(0));
    let mut face = s.faces.remove(0);
    s.mesh = Default::default();
    s.palette.clear();
    for (i, (at, half, up, colour)) in list.iter().enumerate() {
        let k = s.mesh.positions.len() as u32;
        for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            s.mesh
                .positions
                .push(*at + DVec3::new(x * half, y * half, 0.0));
            s.mesh.normals.push(DVec3::Z * *up);
            s.mesh
                .uvs
                .push(prism_math::DVec2::new((x + 1.0) * half, (y + 1.0) * half));
            s.mesh.faces.push(i as u32);
        }
        let from = s.mesh.indices.len() as u32;
        s.mesh.indices.extend([k, k + 1, k + 2, k, k + 2, k + 3]);
        face.tris = from..from + 6;
        face.paint = [Some(MaterialId(i as u32)); 2];
        s.faces.push(face.clone());
        s.palette.insert(MaterialId(i as u32), *colour);
    }
    s.bounds = Some((DVec3::splat(-5.0), DVec3::splat(5.0)));
    s
}

/// What the screen shows of a linear grey (no brighter than it keeps).
fn on_screen(x: f64) -> f64 {
    // The tone curve takes a little off (as it does the 4 % a surface
    // reflects).
    let x = x - if x < 0.08 { x - 6.25 * x * x } else { 0.04 };
    (1.055 * x.powf(1.0 / 2.4) - 0.055) * 255.0
}

/// A small lamp over a grey floor: right below, the floor gets the lamp's
/// light times its area over the distance squared. Only faintly noisy, as
/// the lamp is aimed at.
#[test]
fn a_glowing_face_lights_the_floor() {
    let Some(g) = gpu() else { return };
    let black = Rgba::rgb(0, 0, 0);
    let style = Style {
        sky_top: black,
        sky_horizon: black,
        show_ground: false,
        diffuse: 0.0,
        ambient: 0.0,
        ..Style::default()
    };
    let white = Rgba::rgb(255, 255, 255);
    let s = squares(&[
        (DVec3::ZERO, 5.0, 1.0, white),
        (DVec3::Z * 2.0, 0.1, -1.0, white),
    ]);
    // The floor right under the lamp, seen from low at the side.
    let c = looking_at(DVec3::ZERO, DVec3::new(0.0, -6.0, 4.0));
    let glow = 20.0;
    for coat in [0.0, 1.0] {
        let made = Raw::of(&s, &style, |m| {
            Some(Surface {
                roughness: 1.0,
                glow: if m.0 == 1 { glow } else { 0.0 },
                coat,
                coat_roughness: 1.0,
                ..Default::default()
            })
        })
        .finish();
        let px = shot_of(&g, &made, c, &style, 64);
        let got = mean(&px, W / 2 - 3..W / 2 + 3, H / 2 - 3..H / 2 + 3);
        let want = on_screen(glow as f64 * 0.04 / (std::f64::consts::PI * 4.0));
        assert!((got - want).abs() < 8.0, "coat {coat}: {got} {want}");
    }
}

/// Bump: on a ramp from black on the left to white on the right, light from
/// the left finds the face leaning toward it.
#[test]
fn a_bump_leans_the_face() {
    let Some(g) = gpu() else { return };
    let grey = Rgba::rgb(120, 120, 120);
    let s = squares(&[(DVec3::ZERO, 2.0, 1.0, grey)]);
    let (w, h) = (64u32, 4u32);
    let across: Vec<u8> = (0..h)
        .flat_map(|_| (0..w).flat_map(|x| [(x * 4) as u8, (x * 4) as u8, (x * 4) as u8, 255]))
        .collect();
    let light = |x: f64| Style {
        light: [x, 0.0, 1.0],
        show_ground: false,
        ..Style::default()
    };
    let c = looking_at(DVec3::ZERO, DVec3::new(0.0, -0.01, 8.0));
    let look = |depth: f64| Surface {
        roughness: 1.0,
        bump: (depth > 0.0).then(|| prism_render::trace::Bump {
            key: "ramp".into(),
            width: w,
            height: h,
            rgba: std::sync::Arc::new(across.clone()),
            size: [4.0, 4.0],
            depth,
        }),
        ..Default::default()
    };
    let at = |x: f64, depth: f64| {
        let px = shot(&g, &s, c, &light(x), look(depth), 32);
        mean(&px, W / 2 - 8..W / 2 + 8, H / 2 - 8..H / 2 + 8)
    };
    let flat = at(-1.0, 0.0);
    let (toward, away) = (at(-1.0, 1.2), at(1.0, 1.2));
    assert!(toward > flat + 4.0, "{toward} {flat}");
    assert!(away < flat - 4.0, "{away} {flat}");
}

/// A white floor and a small square over it (at `lid`), matt.
fn floor_and_lid(style: &Style, lid: DVec3, half: f64) -> TraceScene {
    let white = Rgba::rgb(255, 255, 255);
    let s = squares(&[(DVec3::ZERO, 5.0, 1.0, white), (lid, half, -1.0, white)]);
    Raw::of(&s, style, |_| {
        Some(Surface {
            roughness: 1.0,
            ..Default::default()
        })
    })
    .finish()
}

/// The floor's brightness at a point of it, looked at from right above, and
/// how much its pixels differ there.
fn floor_at(px: &[[u8; 4]], of: impl Fn(DVec3) -> (f64, f64), p: DVec3) -> (f64, f64) {
    let (x, y) = of(p);
    let (x, y) = (x.round() as u32, y.round() as u32);
    let m = mean(px, x - 3..x + 3, y - 3..y + 3);
    let mut sum = 0.0;
    for j in y - 3..y + 3 {
        for i in x - 3..x + 3 {
            sum += (mean(px, i..i + 1, j..j + 1) - m).powi(2);
        }
    }
    (m, (sum / 36.0).sqrt())
}

fn screen(c: Camera) -> impl Fn(DVec3) -> (f64, f64) {
    let v = prism_render::camera::View::with_lens(&c, W.into(), H.into(), Lens::default());
    move |p| {
        let (s, _) = v.to_screen(p).expect("in front");
        (s.x, s.y)
    }
}

/// Each kind of lamp gives the floor what the sum says, off to the side
/// too, evenly; a lid shades it, and a spot stops at its cone.
#[test]
fn lamps_light_the_floor() {
    let Some(g) = gpu() else { return };
    let style = Style {
        show_ground: false,
        ..Style::default()
    };
    let c = looking_at(DVec3::ZERO, DVec3::new(0.0, -0.01, 14.0));
    let at_screen = screen(c);
    let made = floor_and_lid(&style, DVec3::new(-1.5, 0.0, 1.0), 0.3);
    let radius = 0.05;
    for (name, shape) in [
        ("ball", LightShape::Ball { radius }),
        (
            "spot",
            LightShape::Spot {
                radius,
                inner: 0.9,
                outer: 1.0,
            },
        ),
        (
            "panel",
            LightShape::Panel {
                width: 0.2,
                height: 0.1,
            },
        ),
    ] {
        let lighting = Lighting {
            sky: 0.0,
            sun: 0.0,
            lights: vec![TraceLight {
                shape,
                at: DVec3::Z * 2.0,
                aim: -DVec3::Z,
                across: DVec3::X,
                power: [2.0; 3],
            }],
            ..Default::default()
        };
        let px = lit_shot(&g, &made, c, &style, &lighting, 64);
        for x in [0.4, 1.5, 4.0] {
            let d2 = x * x + 4.0f64;
            let cos = 2.0 / d2.sqrt();
            // A panel gives less to the side.
            let own = match name {
                "panel" => cos,
                "spot" if cos < 1f64.cos() => 0.0,
                _ => 1.0,
            };
            let want = on_screen(2.0 / d2 * cos * own).max(0.0);
            let (got, noise) = floor_at(&px, &at_screen, DVec3::new(x, 0.0, 0.0));
            assert!((got - want).abs() < 9.0, "{name} at {x}: {got} {want}");
            assert!(noise < 8.0, "{name} at {x}: {noise}");
        }
        // The lid, half way up, shades twice as far out.
        let (dark, _) = floor_at(&px, &at_screen, DVec3::new(-3.0, 0.0, 0.0));
        let (light, _) = floor_at(&px, &at_screen, DVec3::new(2.0, 2.0, 0.0));
        assert!(dark < light * 0.4, "{name}: {dark} {light}");
    }
}

/// A lamp shows in a mirror as bright as it is, and not to the eye.
#[test]
fn a_mirror_shows_a_lamp() {
    let Some(g) = gpu() else { return };
    let style = Style {
        show_ground: false,
        ..Style::default()
    };
    let s = squares(&[(DVec3::ZERO, 5.0, 1.0, Rgba::rgb(255, 255, 255))]);
    let lighting = Lighting {
        sky: 0.0,
        sun: 0.0,
        // A panel that shows a half: pi times the power over its area.
        lights: vec![TraceLight {
            shape: LightShape::Panel {
                width: 2.0,
                height: 2.0,
            },
            at: DVec3::Z * 3.0,
            aim: -DVec3::Z,
            across: DVec3::X,
            power: [0.5 * 4.0 / std::f32::consts::PI; 3],
        }],
        ..Default::default()
    };
    // It lies in the mirror below the floor as far as it is above.
    let from = DVec3::new(0.0, -4.0, 4.0);
    let c = looking_at(DVec3::new(0.0, 0.0, -3.0), from);
    for roughness in [0.0, 0.1] {
        let made = Raw::of(&s, &style, |_| {
            Some(Surface {
                roughness,
                metalness: 1.0,
                ..Default::default()
            })
        })
        .finish();
        let px = lit_shot(&g, &made, c, &style, &lighting, 64);
        let got = mean(&px, W / 2 - 3..W / 2 + 3, H / 2 - 3..H / 2 + 3);
        assert!((got - on_screen(0.5)).abs() < 10.0, "{roughness}: {got}");
    }
    // Looked at itself, only the dark is there.
    let made = Raw::of(&s, &style, |_| None).finish();
    let c = looking_at(DVec3::Z * 3.0, DVec3::new(0.0, -1.0, -2.0));
    let px = lit_shot(&g, &made, c, &style, &lighting, 4);
    assert!(mean(&px, W / 2 - 3..W / 2 + 3, H / 2 - 3..H / 2 + 3) < 2.0);
}

fn sky_image(w: u32, h: u32, light: impl Fn(u32, u32) -> [f32; 3], level: f32) -> SkyImage {
    SkyImage {
        key: format!("{w} {h} {level}"),
        width: w,
        height: h,
        rgb: std::sync::Arc::new((0..w * h).map(|i| light(i % w, i / w)).collect()),
        level,
    }
}

/// An even sky image is an even sky: a white ball in it vanishes.
#[test]
fn a_white_ball_vanishes_in_an_even_image() {
    let Some(g) = gpu() else { return };
    let style = even_sky();
    let s = ball(1.0, DVec3::ZERO, MaterialId(1));
    let made = Raw::of(&s, &style, |_| {
        Some(Surface {
            roughness: 1.0,
            ..Default::default()
        })
    })
    .finish();
    let lighting = Lighting {
        image: Some(sky_image(64, 32, |_, _| [2.0; 3], 0.2)),
        ..Default::default()
    };
    let c = looking_at(DVec3::ZERO, DVec3::new(0.0, -5.0, 1.0));
    let px = lit_shot(&g, &made, c, &style, &lighting, 64);
    let (sky, ball) = (mean(&px, 0..20, 0..20), mean(&px, 70..90, 50..70));
    assert!((sky - on_screen(0.4)).abs() < 2.0, "{sky}");
    assert!((sky - ball).abs() < 6.0, "{sky} {ball}");
}

/// One bright pixel to the right of the image's middle, half way up: the
/// floor gets what the sum says without specks, the lid's shadow falls to
/// the left, and a quarter turn takes it round.
#[test]
fn a_bright_spot_in_the_image_casts_a_shadow() {
    let Some(g) = gpu() else { return };
    let style = Style {
        show_ground: false,
        ..Style::default()
    };
    let c = looking_at(DVec3::ZERO, DVec3::new(0.0, -0.01, 14.0));
    let at_screen = screen(c);
    let made = floor_and_lid(&style, DVec3::Z * 2.0, 0.5);
    let (w, h) = (256, 128);
    // At a quarter of the way down it stands 45 degrees up.
    let (x, y) = (192, 32);
    let down = (f64::from(y) + 0.5) / f64::from(h) * std::f64::consts::PI;
    let one = std::f64::consts::PI / f64::from(h);
    // A white floor gets a half: its light over pi.
    let level = 0.5 * std::f64::consts::PI / (1000.0 * one * one * down.sin() * down.cos());
    let spot = move |i, j| {
        if (i, j) == (x, y) {
            [1000.0; 3]
        } else {
            [0.0; 3]
        }
    };
    for (turn, shadow, clear) in [
        (0.0, -DVec3::X, DVec3::Y),
        (std::f64::consts::FRAC_PI_2, DVec3::Y, -DVec3::X),
    ] {
        let lighting = Lighting {
            image: Some(sky_image(w, h, spot, level as f32)),
            turn,
            sun: 0.0,
            ..Default::default()
        };
        let px = lit_shot(&g, &made, c, &style, &lighting, 64);
        let (dark, _) = floor_at(&px, &at_screen, shadow * 2.0);
        let (light, noise) = floor_at(&px, &at_screen, clear * 2.0);
        assert!((light - on_screen(0.5)).abs() < 8.0, "{light}");
        assert!(noise < 5.0, "{noise}");
        assert!(dark < light * 0.3, "turn {turn}: {dark} {light}");
    }
}

/// How far a picture is from another, root mean square.
fn apart(a: &[[u8; 4]], b: &[[u8; 4]]) -> f64 {
    let sum: f64 = a
        .iter()
        .zip(b)
        .flat_map(|(p, q)| (0..3).map(|k| (f64::from(p[k]) - f64::from(q[k])).powi(2)))
        .sum();
    (sum / (a.len() * 3) as f64).sqrt()
}

/// The denoiser brings a picture of few samples much nearer the finished
/// one, and leaves a finished one be.
#[test]
fn the_denoiser_evens_out_the_grain() {
    let Some(g) = gpu() else { return };
    let style = Style::default();
    let s = Scene::build(&cube());
    let made = Raw::of(&s, &style, |_| None).finish();
    let lamp = TraceLight {
        shape: LightShape::Ball { radius: 0.3 },
        at: DVec3::new(-3.0, -3.0, 4.0),
        aim: DVec3::new(3.0, 3.0, -4.0).normalize(),
        across: DVec3::X,
        power: [30.0, 18.0, 8.0],
    };
    let lighting = Lighting {
        lights: vec![lamp],
        ..Default::default()
    };
    let c = looking_at(DVec3::new(0.5, 0.5, 0.4), DVec3::new(-3.0, -4.0, 2.5));
    let of = |samples, denoise| finished(&g, &made, c, &style, &lighting, samples, denoise);
    let truth = of(1000, false);
    for (n, least) in [(1, 0.45), (16, 0.7), (512, 1.1)] {
        let grain = apart(&of(n, false), &truth);
        let even = apart(&of(n, true), &truth);
        assert!(even < grain * least, "{n} samples: {even} of {grain}");
    }
}

/// An image on a face keeps its edges under the denoiser, seen straight
/// and through clear glass; switching it off gives the samples
/// back as they were.
#[test]
fn the_denoiser_keeps_images_sharp() {
    let Some(g) = gpu() else { return };
    let white = Rgba::rgb(255, 255, 255);
    let style = Style {
        show_ground: false,
        ..Style::default()
    };
    let c = looking_at(DVec3::ZERO, DVec3::new(0.0, -0.01, 8.0));
    for (name, lid) in [("straight", false), ("through glass", true)] {
        let mut list = vec![(DVec3::ZERO, 2.0, 1.0, white)];
        if lid {
            list.push((DVec3::Z, 2.0, 1.0, white));
        }
        let mut s = squares(&list);
        // Black and white squares, 16 across.
        let px: Vec<u8> = (0..16 * 16)
            .flat_map(|i| {
                let v = if (i % 16 + i / 16) % 2 == 0 { 30 } else { 230 };
                [v, v, v, 255]
            })
            .collect();
        s.textures.insert(
            MaterialId(0),
            prism_view::scene::SceneTexture {
                key: "squares".into(),
                size: [4.0, 4.0],
                width: 16,
                height: 16,
                rgba: std::sync::Arc::new(px),
                average: Rgba::rgb(128, 128, 128),
                clear: false,
            },
        );
        let made = Raw::of(&s, &style, |m| {
            Some(Surface {
                roughness: if m.0 == 1 { 0.0 } else { 1.0 },
                glass: if m.0 == 1 { 1.0 } else { 0.0 },
                ..Default::default()
            })
        })
        .finish();
        let mut t = Tracer::new(&g.device);
        t.set_scene(&g.device, &made).expect("fits");
        let lens = Lens::default();
        t.aim(
            &g.device,
            &g.queue,
            [W, H],
            &c,
            lens,
            &style,
            &Lighting::default(),
        );
        let mut show = |denoise: bool| {
            t.set(&Settings {
                denoise,
                ..Default::default()
            });
            loop {
                let mut enc = g.device.create_command_encoder(&Default::default());
                let more = t.step(&g.device, &g.queue, &mut enc, 4);
                g.queue.submit([enc.finish()]);
                if !more {
                    break read(&g, &t);
                }
            }
        };
        let (grain, even, again) = (show(false), show(true), show(false));
        assert!(grain == again && grain != even, "{name}");
        // How much the middle's pixels differ from those beside them: the
        // squares' edges.
        let edges = |px: &[[u8; 4]]| {
            let mut sum = 0.0;
            for y in 40..80 {
                for x in 60..100 {
                    let at = |x: u32| f64::from(px[(y * W + x) as usize][1]);
                    sum += (at(x + 4) - at(x)).abs();
                }
            }
            sum
        };
        let kept = edges(&even) / edges(&grain);
        assert!(kept > 0.9, "{name}: {kept}");
    }
}

/// The picture of `made` with these settings.
fn set_shot(g: &Gpu, made: &TraceScene, c: Camera, style: &Style, set: &Settings) -> Vec<[u8; 4]> {
    let mut t = Tracer::new(&g.device);
    t.set(set);
    t.set_scene(&g.device, made).expect("fits");
    let lens = Lens::default();
    t.aim(
        &g.device,
        &g.queue,
        [W, H],
        &c,
        lens,
        style,
        &Lighting::default(),
    );
    let mut enc = g.device.create_command_encoder(&Default::default());
    while t.step(&g.device, &g.queue, &mut enc, 64) {
        g.queue.submit([enc.finish()]);
        enc = g.device.create_command_encoder(&Default::default());
    }
    g.queue.submit([enc.finish()]);
    read(g, &t)
}

/// Exposure, warmth and looks: one stop doubles the light, the film look
/// keeps grey grey, and none of them traces again.
#[test]
fn exposure_and_looks_only_show_the_light_otherwise() {
    let Some(g) = gpu() else { return };
    let grey = Rgba::rgb(120, 120, 120);
    let style = Style {
        sky_top: grey,
        sky_horizon: grey,
        show_ground: false,
        ..Style::default()
    };
    let s = ball(1.0, DVec3::ZERO, MaterialId(1));
    let made = Raw::of(&s, &style, |_| None).finish();
    let c = looking_at(DVec3::ZERO, DVec3::new(0.0, -5.0, 0.0));
    let mut t = Tracer::new(&g.device);
    t.set_scene(&g.device, &made).expect("fits");
    let lens = Lens::default();
    let mut sky = |set: Settings| {
        t.set(&set);
        t.aim(
            &g.device,
            &g.queue,
            [W, H],
            &c,
            lens,
            &style,
            &Lighting::default(),
        );
        let before = t.samples();
        loop {
            let mut enc = g.device.create_command_encoder(&Default::default());
            let more = t.step(&g.device, &g.queue, &mut enc, 2);
            g.queue.submit([enc.finish()]);
            if !more {
                break;
            }
        }
        (before, read(&g, &t)[(10 * W + 10) as usize])
    };
    let usual = Settings::default();
    let (_, [r, ..]) = sky(Settings { look: 2, ..usual });
    assert!((119..=121).contains(&r), "{r}");
    let (kept, [r, ..]) = sky(Settings {
        look: 2,
        gain: [2.0; 3],
        ..usual
    });
    // Twice the light of 120, as the screen shows it.
    let light = ((120.0 / 255.0 + 0.055) / 1.055f64).powf(2.4) * 2.0;
    let want = (1.055 * light.powf(1.0 / 2.4) - 0.055) * 255.0;
    assert_eq!(kept, 2, "it traced again");
    assert!((f64::from(r) - want).abs() < 1.5, "{r} {want}");
    let mut last = 0;
    for gain in [0.1, 0.5, 1.0, 4.0, 30.0] {
        let (_, [r, g, b, _]) = sky(Settings {
            look: 1,
            gain: [gain; 3],
            ..usual
        });
        assert!(r.abs_diff(g) < 3 && g.abs_diff(b) < 3, "{r} {g} {b}");
        assert!(g > last, "{g} after {last}");
        last = g;
    }
    assert!(last > 230, "{last}");
}

/// Focus blur: the edge of a square in focus is sharp, and one behind it
/// is smeared as far as asked.
#[test]
fn the_lens_blurs_what_is_out_of_focus() {
    let Some(g) = gpu() else { return };
    let (black, white) = (Rgba::rgb(0, 0, 0), Rgba::rgb(255, 255, 255));
    let style = Style {
        sky_top: white,
        sky_horizon: white,
        show_ground: false,
        ..Style::default()
    };
    let s = squares(&[(DVec3::ZERO, 1.0, 1.0, black)]);
    let made = Raw::of(&s, &style, |_| None).finish();
    let c = looking_at(DVec3::ZERO, DVec3::new(0.0, -0.01, 8.0));
    // How many pixels of the middle row are neither dark nor light.
    let edge = |focus: DVec3, blur: f32| {
        let set = Settings {
            focus: Some(focus),
            blur,
            ..Default::default()
        };
        let px = set_shot(&g, &made, c, &style, &set);
        (0..W)
            .filter(|x| (90..215).contains(&px[(H / 2 * W + x) as usize][1]))
            .count()
    };
    let sharp = edge(DVec3::ZERO, 0.1);
    // Focused half way to it, it is smeared by half of what a far point
    // is: 15 pixels at each side, about half of them neither.
    let soft = edge(DVec3::Z * 4.0, 0.25);
    assert!(sharp <= 4, "{sharp}");
    assert!((11..=18).contains(&soft), "{soft}");
}

/// Clay hides colour, image and glow, but not form.
#[test]
fn clay_is_plain_grey() {
    let Some(g) = gpu() else { return };
    let style = Style {
        show_ground: false,
        ..Style::default()
    };
    let s = squares(&[(DVec3::ZERO, 1.0, 1.0, Rgba::rgb(255, 0, 0))]);
    let glows = |_| {
        Some(Surface {
            glow: 3.0,
            ..Default::default()
        })
    };
    let made = Raw::of(&s, &style, glows).clay().finish();
    let c = looking_at(DVec3::ZERO, DVec3::new(0.0, -0.01, 8.0));
    let px = set_shot(&g, &made, c, &style, &Settings::default());
    let [r, gr, b, _] = px[(H / 2 * W + W / 2) as usize].map(i32::from);
    assert!(
        gr > 120 && (r - gr).abs() < 25 && (b - gr).abs() < 25,
        "{r} {gr} {b}"
    );
}

/// While the view moves the picture is a coarse one, whole after every
/// step; at rest it is the full one, and the coarse one shows until that
/// has a sample.
#[test]
fn it_is_coarse_while_moving_and_full_at_rest() {
    let Some(g) = gpu() else { return };
    let style = Style::default();
    let s = ball(1.0, DVec3::Z, MaterialId(1));
    let mut t = Tracer::new(&g.device);
    t.set_scene(&g.device, &Raw::of(&s, &style, |_| None).finish())
        .expect("fits");
    let lens = Lens::default();
    let lighting = Lighting::default();
    let mut frame = |x: f64, rest: bool| {
        t.hurry(4, rest);
        let c = looking_at(DVec3::Z, DVec3::new(x, -5.0, 2.0));
        let moved = t.aim(&g.device, &g.queue, [W, H], &c, lens, &style, &lighting);
        let mut enc = g.device.create_command_encoder(&Default::default());
        t.step(&g.device, &g.queue, &mut enc, 512);
        g.queue.submit([enc.finish()]);
        let wide = t.texture().expect("a picture").width();
        (moved, t.quick(), t.samples(), wide)
    };
    // Each move starts again, with a whole sample to show for it.
    for x in [0.0, 0.1, 0.2] {
        assert_eq!(frame(x, false), (true, true, 1, W / 4), "{x}");
    }
    // Still, but not for long yet: it gets better.
    assert_eq!(frame(0.2, false), (false, true, 2, W / 4));
    // At rest the full one starts, and is not lost on the next frame.
    let (moved, quick, n, wide) = frame(0.2, true);
    assert_eq!((moved, quick), (false, false));
    assert_eq!(wide, if n == 0 { W / 4 } else { W });
    let mut last = n;
    for _ in 0..40 {
        let (moved, quick, n, _) = frame(0.2, true);
        assert!(!moved && !quick && n >= last);
        last = n;
    }
    assert!(last > 0);
    // A move while at rest is coarse at once.
    assert_eq!(frame(0.3, true), (true, true, 1, W / 4));
}

/// A film gives a mirror the colours the sum says, seen from right above;
/// over paint they are fainter, but there.
#[test]
fn a_thin_film_colours_what_is_reflected() {
    let Some(g) = gpu() else { return };
    let grey = Rgba::rgb(188, 188, 188);
    let style = Style {
        sky_top: grey,
        sky_horizon: grey,
        show_ground: false,
        diffuse: 0.0,
        ..Style::default()
    };
    let s = squares(&[(DVec3::ZERO, 5.0, 1.0, Rgba::rgb(60, 60, 60))]);
    let c = looking_at(DVec3::ZERO, DVec3::new(0.0, -0.01, 8.0));
    let seen = |metalness: f32, film: [f32; 2]| {
        let look = Surface {
            roughness: 0.1,
            metalness,
            film,
            ..Default::default()
        };
        let px = shot(&g, &s, c, &style, look, 32);
        let mut sum = [0.0; 3];
        for y in H / 2 - 5..H / 2 + 5 {
            for x in W / 2 - 5..W / 2 + 5 {
                for (k, to) in sum.iter_mut().enumerate() {
                    *to += f64::from(px[(y * W + x) as usize][k]) / 100.0;
                }
            }
        }
        sum
    };
    for shift in [0.1, 0.35, 0.6, 0.9] {
        let want = prism_doc::material::film(1.0, shift);
        for metalness in [1.0, 0.0] {
            let got = seen(metalness, [1.0, shift]);
            for (a, b) in [(0, 1), (1, 2), (0, 2)] {
                if (want[a] - want[b]).abs() > 0.2 {
                    let same = (want[a] > want[b]) == (got[a] > got[b] + 1.0);
                    assert!(same, "{shift} {metalness}: {got:?} {want:?}");
                }
            }
        }
    }
    let plain = seen(1.0, [0.0, 0.5]);
    assert!((plain[0] - plain[2]).abs() < 3.0, "no film: {plain:?}");
}

/// Grain makes a face lit from the side uneven, and no brighter as a whole.
#[test]
fn grain_shows_in_light_from_the_side() {
    let Some(g) = gpu() else { return };
    let s = squares(&[(DVec3::ZERO, 2.0, 1.0, Rgba::rgb(200, 200, 200))]);
    let c = looking_at(DVec3::ZERO, DVec3::new(0.0, -4.0, 4.0));
    let style = Style {
        light: [-1.0, 0.0, 0.6],
        show_ground: false,
        ..Style::default()
    };
    let spread = |grain: f32| {
        let look = Surface {
            roughness: 0.5,
            grain,
            ..Default::default()
        };
        let px = shot(&g, &s, c, &style, look, 64);
        let (x, y) = (W / 2 - 15..W / 2 + 15, H / 2 - 15..H / 2 + 15);
        let m = mean(&px, x.clone(), y.clone());
        let mut sum = 0.0;
        for j in y {
            for i in x.clone() {
                sum += (mean(&px, i..i + 1, j..j + 1) - m).powi(2);
            }
        }
        (m, (sum / 900.0).sqrt())
    };
    let (smooth, even) = spread(0.0);
    let (rough, uneven) = spread(0.3);
    assert!(uneven > 3.0 * even + 2.0, "{uneven} {even}");
    assert!((rough - smooth).abs() < 60.0, "{rough} {smooth}");
}
