
#[test]
fn zz_probe() {
    use std::time::Instant;
    let start = Instant::now();
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let adapter = pollster::block_on(instance.request_adapter(&Default::default())).expect("adapter");
    println!("@@ {:?}", adapter.get_info());
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_limits: wgpu::Limits::default().using_resolution(adapter.limits()),
        ..Default::default()
    })).expect("device");
    device.on_uncaptured_error(std::sync::Arc::new(|e| println!("@@ error {e}")));
    device.set_device_lost_callback(|r, m| println!("@@ lost {r:?} {m}"));
    let g = Gpu { device, queue };
    let mut t = Tracer::new(&g.device);
    println!("@@ made in {:.1} s", start.elapsed().as_secs_f64());
    let white = Rgba::rgb(255, 255, 255);
    let bare = Style { show_ground: false, ..Style::default() };
    let matt = |_: MaterialId| Some(Surface { roughness: 1.0, ..Default::default() });
    let dark = Lighting { sky: 0.0, sun: 0.0, ..Default::default() };
    let lamp = Lighting { lights: vec![TraceLight { shape: LightShape::Ball { radius: 0.05 }, at: DVec3::Z * 2.0, aim: -DVec3::Z, across: DVec3::X, power: [2.0; 3] }], ..dark.clone() };
    let map = Lighting { image: Some(sky_image(64, 32, |_, _| [2.0; 3], 0.2)), sun: 0.0, ..Default::default() };
    let floor = || squares(&[(DVec3::ZERO, 5.0, 1.0, white), (DVec3::new(-1.5, 0.0, 1.0), 0.3, -1.0, white)]);
    let above = looking_at(DVec3::ZERO, DVec3::new(0.0, -0.01, 14.0));
    let low = looking_at(DVec3::ZERO, DVec3::new(0.0, -5.0, 1.0));
    for (name, scene, style, light, camera) in [
        ("sky only", ball(1.0, DVec3::ZERO, MaterialId(1)), even_sky(), Lighting { sun: 0.0, ..Default::default() }, low),
        ("sun", floor(), bare.clone(), Lighting { sky: 0.0, ..Default::default() }, above),
        ("lamp", floor(), bare.clone(), lamp, above),
        ("image", floor(), bare.clone(), map, above),
    ] {
        let made = Raw::of(&scene, &style, matt).finish();
        t.set_scene(&g.device, &made).expect("fits");
        t.aim(&g.device, &g.queue, [W, H], &camera, Lens::default(), &style, &light);
        let s = Instant::now();
        let mut worst = 0.0f64;
        let mut steps = 0;
        loop {
            let one = Instant::now();
            let mut enc = g.device.create_command_encoder(&Default::default());
            let more = t.step(&g.queue, &mut enc, 8);
            g.queue.submit([enc.finish()]);
            let r = g.device.poll(wgpu::PollType::wait_indefinitely());
            if r.is_err() { println!("@@ poll {r:?}"); }
            worst = worst.max(one.elapsed().as_secs_f64());
            steps += 1;
            if !more || s.elapsed().as_secs() > 60 { break; }
        }
        println!("@@ {name}: {steps} steps, {:.2} s, worst {worst:.2} s", s.elapsed().as_secs_f64());
        let tex = t.texture().expect("aimed");
        let row = (W * 4).next_multiple_of(256);
        let buf = g.device.create_buffer(&wgpu::BufferDescriptor { label: None, size: u64::from(row * H), usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
        let mut enc = g.device.create_command_encoder(&Default::default());
        enc.copy_texture_to_buffer(tex.as_image_copy(), wgpu::TexelCopyBufferInfo { buffer: &buf, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: None } }, tex.size());
        g.queue.submit([enc.finish()]);
        buf.slice(..).map_async(wgpu::MapMode::Read, |r| if r.is_err() { println!("@@ map {r:?}") });
        g.device.poll(wgpu::PollType::wait_indefinitely()).expect("drawn");
        let data = buf.slice(..).get_mapped_range().expect("mapped");
        let px: Vec<[u8; 4]> = (0..H).flat_map(|y| data[(y * row) as usize..][..(W * 4) as usize].as_chunks::<4>().0.to_vec()).collect();
        for j in 0..4 {
            println!("@@    {:?}", (0..6).map(|i| mean(&px, i * W / 6..(i + 1) * W / 6, j * H / 4..(j + 1) * H / 4).round() as i32).collect::<Vec<_>>());
        }
    }
}
