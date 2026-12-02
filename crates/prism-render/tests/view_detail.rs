//! Brief 59 Part C: a cylinder drawn at the fineness its distance needs
//! (half a pixel), against the fixed 128 per turn, close up and far off.
//! Pictures for the owner; the check is that the outline is as smooth.

mod common;

use common::Gpu;
use prism_math::DVec3;
use prism_render::gpu::Highlight;
use prism_render::{Camera, Style};

fn cylinder() -> prism_topo::Model {
    let mut m = prism_topo::Model::new();
    let added = prism_ops::sticky::add_circle(&mut m, DVec3::ZERO, DVec3::Z, 1.0);
    prism_ops::push_pull(&mut m, added.faces[0], 1.0, false);
    m
}

#[test]
fn a_cylinder_at_the_detail_its_distance_needs() {
    let Some(mut g) = Gpu::new() else {
        return;
    };
    let m = cylinder();
    let (w, h) = (600, 450);
    let style = Style::default();
    for (name, eye) in [
        ("near", DVec3::new(0.0, -2.6, 1.6)),
        ("far", DVec3::new(0.0, -40.0, 24.0)),
    ] {
        let cam = Camera {
            eye,
            target: DVec3::new(0.0, 0.0, 0.5),
        };
        let view = prism_render::View::new(&cam, f64::from(w), f64::from(h));
        let (lo, hi) = m.bbox().expect("box");
        let near = eye.clamp(lo, hi);
        let n = prism_geom::per_turn_for(0.5 * view.units_per_px(near.distance(eye)), 1.0);
        for (label, per_turn) in [("fixed", prism_geom::SEGMENTS_PER_TURN), ("view", n)] {
            let scene = prism_geom::with_per_turn(per_turn, || prism_view::Scene::build(&m));
            g.renderer.resize(&g.device, w, h);
            g.renderer.set_scene(&g.device, &g.queue, &scene, &style);
            g.renderer
                .set_highlight(&g.device, &scene, &Highlight::default(), &style);
            let img = g.draw(cam, w, h, 1.0, &style, scene.bounds);
            img.save(&format!("detail_{name}_{label}_{per_turn}"));
            println!(
                "{name} {label}: {per_turn} per turn, {} triangles",
                scene.mesh.indices.len() / 3
            );
        }
    }
}
