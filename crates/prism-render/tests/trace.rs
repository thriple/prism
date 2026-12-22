//! The path tracer, on the GPU (or Mesa's software one).

use std::collections::BTreeMap;

use prism_math::DVec3;
use prism_render::camera::{Camera, Lens};
use prism_render::trace::{Raw, Surface, Tracer};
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
    made: &prism_render::trace::TraceScene,
    camera: Camera,
    style: &Style,
    samples: u32,
) -> Vec<[u8; 4]> {
    let mut t = Tracer::new(&g.device);
    t.set_scene(&g.device, made).expect("fits");
    t.aim(&g.device, [W, H], &camera, Lens::default(), style);
    loop {
        let mut enc = g.device.create_command_encoder(&Default::default());
        let more = t.step(&g.queue, &mut enc, samples);
        g.queue.submit([enc.finish()]);
        if !more {
            break;
        }
    }
    assert_eq!(t.samples(), samples);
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
    let x = x - (x - 6.25 * x * x).min(0.04);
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
