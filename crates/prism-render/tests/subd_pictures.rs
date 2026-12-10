//! Pictures of Smooth / Subdivide (brief 67 part 1), for the owner to
//! judge. Not a check: run by hand with
//! `cargo test --release -p prism-render --test subd_pictures -- --ignored`
//! and look in `target/viewport-screens` (files `subd-*.ppm`).

mod common;

use std::collections::BTreeSet;

use common::Gpu;
use prism_math::DVec3;
use prism_render::gpu::Highlight;
use prism_render::{Camera, Style};
use prism_topo::{FaceId, Model};

fn v(x: f64, y: f64, z: f64) -> DVec3 {
    DVec3::new(x, y, z)
}

/// The outline at height 0, pulled up by `h`.
fn block(outline: &[DVec3], h: f64) -> Model {
    let mut m = Model::new();
    prism_ops::add_polygon(&mut m, outline);
    let f = m.faces().map(|(id, _)| id).next().unwrap();
    let n = m.face(f).unwrap().plane().unwrap().normal;
    prism_ops::push_pull(&mut m, f, h * -n.z.signum(), false);
    m
}

fn look(target: DVec3, dist: f64, az: f64, el: f64) -> Camera {
    let (a, e) = (az.to_radians(), el.to_radians());
    Camera {
        eye: target + DVec3::new(e.cos() * a.cos(), e.cos() * a.sin(), e.sin()) * dist,
        target,
    }
}

fn shoot(g: &mut Gpu, cage: &Model, name: &str) {
    let all: BTreeSet<FaceId> = cage.faces().map(|(id, _)| id).collect();
    let (smooth, _) = prism_ops::subd::smooth(cage, &all).expect("smooths");
    let (lo, hi) = cage.vertices().fold(
        (DVec3::splat(f64::MAX), DVec3::splat(f64::MIN)),
        |(lo, hi), (_, p)| (lo.min(p), hi.max(p)),
    );
    let (c, size) = ((lo + hi) / 2.0, (hi - lo).length());
    let cam = look(c, size * 1.5, -55.0, 30.0);
    for (tag, m) in [("cage", cage), ("smooth", &smooth)] {
        let img = g.shot(
            m,
            cam,
            900,
            700,
            1.0,
            &Style::default(),
            &Highlight::default(),
        );
        img.save(&format!("subd-{name}-{tag}"));
    }
}

#[test]
#[ignore]
fn smooth_pictures() {
    let Some(mut g) = Gpu::new() else {
        eprintln!("no GPU");
        return;
    };
    let square = [v(0., 0., 0.), v(2., 0., 0.), v(2., 2., 0.), v(0., 2., 0.)];
    shoot(&mut g, &block(&square, 2.0), "1-cube");
    let long = [v(0., 0., 0.), v(4., 0., 0.), v(4., 1., 0.), v(0., 1., 0.)];
    shoot(&mut g, &block(&long, 1.0), "2-bar");
    let l = [
        v(0., 0., 0.),
        v(3., 0., 0.),
        v(3., 1., 0.),
        v(1., 1., 0.),
        v(1., 3., 0.),
        v(0., 3., 0.),
    ];
    shoot(&mut g, &block(&l, 1.0), "3-l-block");
    let tri = [v(0., 0., 0.), v(3., 0., 0.), v(0., 3., 0.)];
    shoot(&mut g, &block(&tri, 1.0), "4-wedge");
    let penta: Vec<DVec3> = (0..5)
        .map(|k| {
            let a = std::f64::consts::TAU * k as f64 / 5.0;
            v(a.cos() * 1.5, a.sin() * 1.5, 0.0)
        })
        .collect();
    shoot(&mut g, &block(&penta, 1.5), "5-pentagon");
}
