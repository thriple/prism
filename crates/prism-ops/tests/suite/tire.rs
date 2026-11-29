//! The tire's body (Wheel Designer, brief 57 part 2): a valid, exact
//! closed solid turned from tangent arcs, of the size asked for.

#![cfg(not(target_arch = "wasm32"))]

use prism_ops::tire::{self, Piece, Tire};
use prism_ops::{check, validate};

use std::f64::consts::PI;

/// The cross-section as many points, counter-clockwise.
fn outline(t: &Tire) -> Vec<[f64; 2]> {
    let mut out = Vec::new();
    for p in t.profile().expect("a profile") {
        match p {
            Piece::Line { from, .. } => out.push(from),
            Piece::Arc {
                centre, from, to, ..
            } => {
                let ang = |q: [f64; 2]| (q[1] - centre[1]).atan2(q[0] - centre[0]);
                let (a0, mut a1) = (ang(from), ang(to));
                while a1 < a0 {
                    a1 += 2.0 * PI;
                }
                let r = (from[0] - centre[0]).hypot(from[1] - centre[1]);
                for i in 0..400 {
                    let a = a0 + (a1 - a0) * f64::from(i) / 400.0;
                    out.push([centre[0] + r * a.cos(), centre[1] + r * a.sin()]);
                }
            }
        }
    }
    out
}

/// Pappus: the volume a polygon makes turned about the across line.
fn turned_volume(pts: &[[f64; 2]]) -> f64 {
    let mut s = 0.0;
    for i in 0..pts.len() {
        let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
        s += (a[0] * b[1] - b[0] * a[1]) * (a[1] + b[1]);
    }
    (2.0 * PI * s / 6.0).abs()
}

fn solid(t: &Tire) -> prism_topo::Model {
    let m = t.body().expect("a body");
    let problems = check::problems(&m);
    assert!(problems.is_empty(), "{problems:?}");
    let checks = validate::validate(&m);
    assert_eq!(checks.len(), 1, "one solid");
    assert!(checks[0].valid, "{:?}", checks[0].reasons);
    let v = checks[0].volume.expect("closed");
    let want = turned_volume(&outline(t));
    assert!((v - want).abs() < 0.01 * want, "volume {v} against {want}");
    m
}

#[test]
fn the_standard_tire_is_an_exact_closed_solid_of_its_size() {
    let t = Tire::default();
    let m = solid(&t);
    // The size, from the exact cross-section (a box round curved faces
    // counts their control points, so it is not tight).
    let pts = outline(&t);
    let across = pts.iter().map(|p| p[0].abs()).fold(0.0, f64::max);
    let out = pts.iter().map(|p| p[1]).fold(0.0, f64::max);
    assert!((across - t.width / 2.0).abs() < 1e-6, "{across}");
    assert!((out - t.radius).abs() < 1e-6, "{out}");
    // Exact: the cross-section turned to any angle lies on the faces
    // (the turned arcs are rational surfaces, not fits).
    for phi in [0.3, 2.0, 4.4] {
        for q in pts.iter().step_by(37) {
            let p = prism_math::DVec3::new(q[0], q[1] * f64::sin(phi), q[1] * f64::cos(phi));
            let d = m
                .faces()
                .map(|(_, f)| f.surface.distance(p))
                .fold(f64::INFINITY, f64::min);
            assert!(d < 1e-9, "{d} at {p:?}");
        }
    }
    // The pieces join smoothly: each arc ends where the next starts, and
    // their tangents agree there (the bead seat's corners aside).
    let p = t.profile().unwrap();
    for w in p.windows(2) {
        let (a, b) = (w[0].to(), w[1].from());
        assert!((a[0] - b[0]).hypot(a[1] - b[1]) < 1e-12);
        if let (Piece::Arc { centre: c0, .. }, Piece::Arc { centre: c1, .. }) = (w[0], w[1]) {
            // Tangent arcs: both centres lie on the normal at the joint.
            let n0 = [a[0] - c0[0], a[1] - c0[1]];
            let n1 = [a[0] - c1[0], a[1] - c1[1]];
            let cross = n0[0] * n1[1] - n0[1] * n1[0];
            assert!(cross.abs() < 1e-12 * (1.0 + n0[0].hypot(n0[1]) * n1[0].hypot(n1[1])));
        }
    }
}

#[test]
fn softer_tires_bulge_out_and_sit_lower_and_round_ones_stay_valid() {
    let hard = Tire::default();
    let soft = Tire {
        pressure: 1.0,
        ..hard
    };
    solid(&hard);
    solid(&soft);
    let size = |t: &Tire| {
        let pts = outline(t);
        (
            pts.iter().map(|p| p[0]).fold(0.0, f64::max),
            pts.iter().map(|p| p[1]).fold(0.0, f64::max),
        )
    };
    let ((w0, r0), (w1, r1)) = (size(&hard), size(&soft));
    assert!(w1 > w0 * 1.1, "wider: {w1} {w0}");
    assert!(r1 < r0, "lower: {r1} {r0}");
    for roundness in [0.0, 0.5, 1.0] {
        solid(&Tire { roundness, ..hard });
    }
    // Very large and very small tires are just as exact.
    for k in [100.0, 0.05] {
        solid(&Tire {
            radius: hard.radius * k,
            width: hard.width * k,
            rim_radius: hard.rim_radius * k,
            ..hard
        });
    }
}

#[test]
fn impossible_tires_are_refused_with_a_reason() {
    let t = Tire::default();
    let bad = Tire {
        rim_radius: t.radius,
        ..t
    };
    assert_eq!(bad.body().err(), Some(tire::SIZES));
    let squat = Tire {
        radius: t.rim_radius + 0.01,
        roundness: 1.0,
        ..t
    };
    assert_eq!(squat.body().err(), Some(tire::SHAPE));
}

#[test]
fn the_hub_is_a_solid_disc_filling_the_rim() {
    let t = Tire::default();
    let m = t.hub();
    let checks = validate::validate(&m);
    assert!(checks.len() == 1 && checks[0].valid, "{checks:?}");
    let (lo, hi) = m.bbox().unwrap();
    assert!((lo.x + hi.x).abs() < 1e-9, "centred on the axle");
}
