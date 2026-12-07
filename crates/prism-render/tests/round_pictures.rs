//! Pictures of brief 58 step 3's corners, for the owner to judge. Not a
//! check: run by hand with
//! `cargo test --release -p prism-render --test round_pictures -- --ignored`
//! and look in `target/viewport-screens` (files `s3-*.ppm`).

mod common;

use std::collections::BTreeSet;
use std::f64::consts::FRAC_PI_2;

use common::Gpu;
use prism_math::DVec3;
use prism_render::gpu::Highlight;
use prism_render::{Camera, Style};
use prism_topo::{EdgeId, Model};

fn v(x: f64, y: f64, z: f64) -> DVec3 {
    DVec3::new(x, y, z)
}

/// Push/pull the face at `p` by `d` along its outward side.
fn pull(m: &mut Model, p: DVec3, d: f64) {
    let f = prism_ops::face_at(m, p).expect("a face");
    let n = m.face(f).unwrap().plane().unwrap().normal;
    let up = if n.z.abs() > 0.5 {
        n.z.signum()
    } else if n.x.abs() > 0.5 {
        n.x.signum()
    } else {
        n.y.signum()
    };
    prism_ops::push_pull(m, f, d * up, false);
}

fn rect(m: &mut Model, x0: f64, y0: f64, x1: f64, y1: f64) {
    prism_ops::add_polygon(
        m,
        &[
            v(x0, y0, 0.0),
            v(x1, y0, 0.0),
            v(x1, y1, 0.0),
            v(x0, y1, 0.0),
        ],
    );
}

fn cube(l: f64) -> Model {
    let mut m = Model::new();
    rect(&mut m, 0.0, 0.0, l, l);
    pull(&mut m, v(l / 2.0, l / 2.0, 0.0), l);
    m
}

fn pyramid() -> (Model, BTreeSet<EdgeId>) {
    let mut m = Model::new();
    let base = [
        v(0.0, 0.0, 0.0),
        v(2.0, 0.0, 0.0),
        v(2.0, 2.0, 0.0),
        v(0.0, 2.0, 0.0),
    ];
    let apex = v(1.0, 1.0, 1.5);
    for i in 0..4 {
        prism_ops::add_polygon(&mut m, &[base[(i + 1) % 4], base[i], apex]);
    }
    prism_ops::add_polygon(&mut m, &[base[3], base[2], base[1], base[0]]);
    prism_ops::health::orient(&mut m, None);
    let slants = m
        .edges()
        .filter(|(_, e)| m.vertex(e.a) == apex || m.vertex(e.b) == apex)
        .map(|(id, _)| id)
        .collect();
    (m, slants)
}

fn edge(m: &Model, p: DVec3, q: DVec3) -> EdgeId {
    let at = |x: DVec3| {
        m.vertices()
            .find(|(_, y)| y.distance(x) < 1e-9)
            .map(|(id, _)| id)
            .expect("a point")
    };
    m.edge_between(at(p), at(q)).expect("an edge")
}

fn look(target: DVec3, dist: f64, az: f64, el: f64) -> Camera {
    let (a, e) = (az.to_radians(), el.to_radians());
    Camera {
        eye: target + DVec3::new(e.cos() * a.cos(), e.cos() * a.sin(), e.sin()) * dist,
        target,
    }
}

/// Two views of the whole shape, plus any close-ups given.
fn shoot(g: &mut Gpu, m: &Model, name: &str, close: &[(&str, Camera)]) {
    shoot_picked(g, m, &BTreeSet::new(), name, close);
}

/// [`shoot`], with `picked` drawn selected (the edges before the round).
fn shoot_picked(
    g: &mut Gpu,
    m: &Model,
    picked: &BTreeSet<EdgeId>,
    name: &str,
    close: &[(&str, Camera)],
) {
    let mut selection = prism_ops::select::Selection::default();
    selection.edges.extend(picked.iter().copied());
    let highlight = Highlight {
        selection,
        ..Highlight::default()
    };
    let (lo, hi) = m.vertices().fold(
        (DVec3::splat(f64::MAX), DVec3::splat(f64::MIN)),
        |(lo, hi), (_, p)| (lo.min(p), hi.max(p)),
    );
    let (c, size) = ((lo + hi) / 2.0, (hi - lo).length());
    let mut cams = vec![
        ("a", look(c, size * 1.6, -55.0, 30.0)),
        ("b", look(c, size * 1.6, 125.0, 35.0)),
    ];
    cams.extend_from_slice(close);
    for (tag, cam) in cams {
        let img = g.shot(m, cam, 1200, 800, 1.0, &Style::default(), &highlight);
        img.save(&format!("s3-{name}-{tag}"));
    }
}

fn round(
    m: &Model,
    edges: &BTreeSet<EdgeId>,
    size: f64,
    fillet: bool,
    name: &str,
) -> Option<Model> {
    let mut w = m.clone();
    let t = std::time::Instant::now();
    match prism_ops::rounds::round_edges(&mut w, edges, size, fillet) {
        Ok(_) => {
            eprintln!(
                "{name}: {} faces, {:.2} s, problems {:?}",
                w.faces().count(),
                t.elapsed().as_secs_f64(),
                prism_ops::check::problems(&w)
            );
            Some(w)
        }
        Err(why) => {
            eprintln!("{name}: refused: {why}");
            None
        }
    }
}

#[test]
#[ignore]
fn step_3_corners() {
    let Some(mut g) = Gpu::new() else {
        eprintln!("no GPU");
        return;
    };

    // 1. A cube with all twelve edges rounded.
    let c = cube(2.0);
    let all: BTreeSet<EdgeId> = c.edges().map(|(id, _)| id).collect();
    if let Some(m) = round(&c, &all, 0.3, true, "rounded cube") {
        shoot(
            &mut g,
            &m,
            "1-rounded-cube",
            &[("corner", look(v(2.0, 0.0, 2.0), 1.8, -45.0, 35.0))],
        );
    }

    // 2. An L-shaped block: the inside upright edge and the top edges
    // rounded together (an inside round meeting outside ones).
    let mut l = Model::new();
    prism_ops::add_polygon(
        &mut l,
        &[
            v(0.0, 0.0, 0.0),
            v(3.0, 0.0, 0.0),
            v(3.0, 1.0, 0.0),
            v(1.0, 1.0, 0.0),
            v(1.0, 3.0, 0.0),
            v(0.0, 3.0, 0.0),
        ],
    );
    pull(&mut l, v(0.5, 0.5, 0.0), 1.0);
    let le: BTreeSet<EdgeId> = l
        .edges()
        .filter(|(_, e)| {
            let (a, b) = (l.vertex(e.a), l.vertex(e.b));
            (a.z == 1.0 && b.z == 1.0) || (a.x == 1.0 && b.x == 1.0 && a.y == 1.0 && b.y == 1.0)
        })
        .map(|(id, _)| id)
        .collect();
    let inner = look(v(1.0, 1.0, 1.0), 2.2, 45.0, 35.0);
    for (fillet, size, name) in [
        (true, 0.2, "2-l-block-fillet"),
        (false, 0.1, "2-l-block-chamfer"),
    ] {
        if let Some(m) = round(&l, &le, size, fillet, name) {
            shoot(&mut g, &m, name, &[("inside", inner)]);
        }
    }
    shoot_picked(&mut g, &l, &le, "2-l-block-picked", &[("inside", inner)]);

    // 3. The cove and bullnose profile: every edge along its top, and the
    // cove with the top where they meet at a sharp corner.
    let mut p = Model::new();
    let at = |y: f64, z: f64| v(0.0, y, z);
    prism_ops::add_segment(&mut p, at(0.0, 0.0), at(3.5, 0.0));
    prism_ops::add_segment(&mut p, at(3.5, 0.0), at(3.5, 1.0));
    prism_ops::add_arc(&mut p, at(3.0, 1.0), DVec3::X, 0.5, at(3.5, 1.0), FRAC_PI_2);
    prism_ops::add_segment(&mut p, at(3.0, 1.5), at(2.0, 1.5));
    prism_ops::add_arc(&mut p, at(2.0, 2.0), DVec3::X, 0.5, at(1.5, 2.0), FRAC_PI_2);
    prism_ops::add_segment(&mut p, at(1.5, 2.0), at(0.0, 2.0));
    prism_ops::add_segment(&mut p, at(0.0, 2.0), at(0.0, 0.0));
    let f = prism_ops::face_at(&p, v(0.0, 1.0, 0.5)).expect("profile");
    let nx = p.face(f).unwrap().plane().unwrap().normal.x;
    prism_ops::push_pull(&mut p, f, if nx > 0.0 { 1.5 } else { -1.5 }, false);
    let e = |y0: f64, z0: f64, y1: f64, z1: f64| edge(&p, v(1.5, y0, z0), v(1.5, y1, z1));
    let chain: BTreeSet<EdgeId> = [
        e(3.5, 1.0, 3.0, 1.5),
        e(3.0, 1.5, 2.0, 1.5),
        e(2.0, 1.5, 1.5, 2.0),
        e(1.5, 2.0, 0.0, 2.0),
    ]
    .into();
    let sharp: BTreeSet<EdgeId> = [e(2.0, 1.5, 1.5, 2.0), e(1.5, 2.0, 0.0, 2.0)].into();
    let kink = look(v(1.5, 1.5, 2.0), 1.6, 20.0, 30.0);
    for (set, fillet, name) in [
        (&chain, true, "3-cove-chain-fillet"),
        (&chain, false, "3-cove-chain-chamfer"),
        (&sharp, true, "3-cove-and-top-fillet"),
    ] {
        if let Some(m) = round(&p, set, 0.1, fillet, name) {
            shoot(&mut g, &m, name, &[("kink", kink)]);
        }
    }

    // 4. The owner's corner test 2: the line and the arc it runs into.
    let file = prism_file::read(include_bytes!(
        "../../prism-tools/tests/data/owner-corner-test-2.prism"
    ))
    .expect("the file");
    let ct = file.assembly.root().model.clone();
    let run: BTreeSet<EdgeId> = [EdgeId(57), EdgeId(58)].into();
    // Close up on the arc, from above and from the side.
    let x = ct.edge(EdgeId(58)).expect("the arc").clone();
    let mid = (ct.vertex(x.a) + ct.vertex(x.b)) / 2.0;
    let near = [
        ("top", look(mid, 3.0, -90.0, 75.0)),
        (
            "near",
            look(mid + DVec3::new(0.0, 0.0, 0.3), 3.0, -135.0, 40.0),
        ),
    ];
    if let Some(m) = round(&ct, &run, 0.2, true, "4-corner-test-2") {
        shoot(&mut g, &m, "4-corner-test-2", &near);
    }
    shoot_picked(&mut g, &ct, &run, "4-corner-test-2-before", &near);

    // 5. Points where rounds meet: the pyramid's tip (fillets end in a
    // sphere, chamfers in a flat face) and a box corner's three chamfers.
    let (py, slants) = pyramid();
    let tip = look(v(1.0, 1.0, 1.3), 1.6, -60.0, 35.0);
    for (fillet, size, name) in [
        (true, 0.2, "5-pyramid-fillet"),
        (false, 0.2, "5-pyramid-chamfer"),
    ] {
        if let Some(m) = round(&py, &slants, size, fillet, name) {
            shoot(&mut g, &m, name, &[("tip", tip)]);
        }
    }
    let b = cube(2.0);
    let corner: BTreeSet<EdgeId> = b
        .edges()
        .filter(|(_, e)| {
            let (p, q) = (b.vertex(e.a), b.vertex(e.b));
            p.distance(v(2.0, 2.0, 2.0)) < 1e-9 || q.distance(v(2.0, 2.0, 2.0)) < 1e-9
        })
        .map(|(id, _)| id)
        .collect();
    if let Some(m) = round(&b, &corner, 0.3, false, "5-box-corner-chamfer") {
        shoot(
            &mut g,
            &m,
            "5-box-corner-chamfer",
            &[("corner", look(v(2.0, 2.0, 2.0), 2.0, 45.0, 35.0))],
        );
    }
}

/// The edge of `m` lying along the line through `p` and `q` (both ends on
/// it), the longest: an edge after an earlier round shortened it.
fn along(m: &Model, p: DVec3, q: DVec3) -> Option<EdgeId> {
    let d = (q - p).normalize();
    let on = |x: DVec3| (x - p - d * (x - p).dot(d)).length() < 1e-6;
    m.edges()
        .filter(|(_, e)| {
            matches!(e.curve, prism_geom::Curve::Line) && on(m.vertex(e.a)) && on(m.vertex(e.b))
        })
        .max_by(|(_, a), (_, b)| {
            let la = m.vertex(a.a).distance(m.vertex(a.b));
            let lb = m.vertex(b.a).distance(m.vertex(b.b));
            la.total_cmp(&lb)
        })
        .map(|(id, _)| id)
}

/// The owner's order (2026-12-04): the L-block's inside upright edge
/// chamfered first, then the two inside top edges that meet it; beside it
/// the three at once. And corner test 2: the wall's base edge next to the
/// arc rounded after the arc and line, and all three at once.
#[test]
#[ignore]
fn owner_order() {
    let Some(mut g) = Gpu::new() else {
        eprintln!("no GPU");
        return;
    };
    let mut l = Model::new();
    prism_ops::add_polygon(
        &mut l,
        &[
            v(0.0, 0.0, 0.0),
            v(3.0, 0.0, 0.0),
            v(3.0, 1.0, 0.0),
            v(1.0, 1.0, 0.0),
            v(1.0, 3.0, 0.0),
            v(0.0, 3.0, 0.0),
        ],
    );
    pull(&mut l, v(0.5, 0.5, 0.0), 1.0);
    let upright = edge(&l, v(1.0, 1.0, 0.0), v(1.0, 1.0, 1.0));
    let tops = |m: &Model| -> BTreeSet<EdgeId> {
        [
            along(m, v(1.0, 2.0, 1.0), v(1.0, 3.0, 1.0)),
            along(m, v(2.0, 1.0, 1.0), v(3.0, 1.0, 1.0)),
        ]
        .into_iter()
        .flatten()
        .collect()
    };
    let inner = look(v(1.0, 1.0, 1.0), 2.2, 45.0, 35.0);
    for (fillet, size, tag) in [(false, 0.1, "chamfer"), (true, 0.15, "fillet")] {
        // In turn: the upright edge, then the two top edges.
        let first = round(&l, &[upright].into(), size, fillet, "upright first");
        if let Some(a) = first {
            let t = tops(&a);
            eprintln!("top edges found after the first: {}", t.len());
            if let Some(b) = round(&a, &t, size, fillet, "then the tops") {
                shoot(
                    &mut g,
                    &b,
                    &format!("6-l-{tag}-in-turn"),
                    &[("inside", inner)],
                );
            }
        }
        // All three at once.
        let mut all = tops(&l);
        all.insert(upright);
        if let Some(b) = round(&l, &all, size, fillet, "three at once") {
            shoot(
                &mut g,
                &b,
                &format!("6-l-{tag}-at-once"),
                &[("inside", inner)],
            );
        }
    }

    // Corner test 2: the base edge next to the arc.
    let file = prism_file::read(include_bytes!(
        "../../prism-tools/tests/data/owner-corner-test-2.prism"
    ))
    .expect("the file");
    let ct = file.assembly.root().model.clone();
    let arc = ct.edge(EdgeId(58)).expect("the arc").clone();
    let line = ct.edge(EdgeId(57)).expect("the line").clone();
    let shared = [line.a, line.b];
    let far = if shared.contains(&arc.a) {
        arc.b
    } else {
        arc.a
    };
    let next: Vec<EdgeId> = ct
        .edges()
        .filter(|(id, e)| {
            *id != EdgeId(58)
                && (e.a == far || e.b == far)
                && (ct.vertex(e.a).z - ct.vertex(far).z).abs() < 1e-9
                && (ct.vertex(e.b).z - ct.vertex(far).z).abs() < 1e-9
        })
        .map(|(id, _)| id)
        .collect();
    eprintln!("floor edges at the arc's far end: {next:?}");
    let p = ct.vertex(far);
    let near = [
        ("top", look(p, 3.0, -90.0, 75.0)),
        (
            "near",
            look(p + DVec3::new(0.0, 0.0, 0.3), 3.0, -135.0, 40.0),
        ),
    ];
    let run: BTreeSet<EdgeId> = [EdgeId(57), EdgeId(58)].into();
    let mut picked = run.clone();
    picked.extend(next.iter().copied());
    shoot_picked(&mut g, &ct, &picked, "7-corner-test-2-next-picked", &near);
    if let Some(&n) = next.first() {
        let e = ct.edge(n).unwrap();
        let (a, b) = (ct.vertex(e.a), ct.vertex(e.b));
        if let Some(m) = round(&ct, &run, 0.2, true, "arc and line") {
            let t: BTreeSet<EdgeId> = along(&m, a, b).into_iter().collect();
            if let Some(m2) = round(&m, &t, 0.2, true, "then the base edge") {
                shoot(&mut g, &m2, "7-corner-test-2-next-in-turn", &near);
            }
        }
        if let Some(m) = round(&ct, &picked, 0.2, true, "all three at once") {
            shoot(&mut g, &m, "7-corner-test-2-next-at-once", &near);
        }
    }
}

/// Four chamfers at a lopsided pyramid's tip (2026-12-04): the chamfers'
/// meeting points are not on one plane, so the tip closes with a fan of
/// flat facets (DECISIONS #46).
#[test]
#[ignore]
fn lopsided_tip() {
    let Some(mut g) = Gpu::new() else {
        eprintln!("no GPU");
        return;
    };
    let mut m = Model::new();
    let base = [
        v(0.0, 0.0, 0.0),
        v(3.0, 0.0, 0.0),
        v(3.0, 2.0, 0.0),
        v(0.0, 2.0, 0.0),
    ];
    let apex = v(1.0, 0.7, 1.5);
    for i in 0..4 {
        prism_ops::add_polygon(&mut m, &[base[(i + 1) % 4], base[i], apex]);
    }
    prism_ops::add_polygon(&mut m, &[base[3], base[2], base[1], base[0]]);
    prism_ops::health::orient(&mut m, None);
    let slants: BTreeSet<EdgeId> = m
        .edges()
        .filter(|(_, e)| m.vertex(e.a) == apex || m.vertex(e.b) == apex)
        .map(|(id, _)| id)
        .collect();
    let tip = look(apex - v(0.0, 0.0, 0.2), 1.4, -60.0, 40.0);
    if let Some(r) = round(&m, &slants, 0.2, false, "lopsided tip chamfer") {
        shoot(&mut g, &r, "8-lopsided-tip-chamfer", &[("tip", tip)]);
    }
}

/// One review case: the picked edges before, the result from two sides
/// and a close-up, saved as `review-<name>-<n>` (brief 58 step 5's short
/// review, 2026-12-06). Refusals are said, not drawn.
#[allow(clippy::too_many_arguments)]
fn review_case(
    g: &mut Gpu,
    m: &Model,
    picked: &BTreeSet<EdgeId>,
    size: f64,
    fillet: bool,
    name: &str,
    close: Camera,
) {
    let (lo, hi) = m.vertices().fold(
        (DVec3::splat(f64::MAX), DVec3::splat(f64::MIN)),
        |(lo, hi), (_, p)| (lo.min(p), hi.max(p)),
    );
    let (c, size_box) = ((lo + hi) / 2.0, (hi - lo).length());
    let a = look(c, size_box * 1.6, -55.0, 30.0);
    let b = look(c, size_box * 1.6, 125.0, 35.0);
    let mut selection = prism_ops::select::Selection::default();
    selection.edges.extend(picked.iter().copied());
    let before = Highlight {
        selection,
        ..Highlight::default()
    };
    let (w, h) = (900, 600);
    g.shot(m, a, w, h, 1.0, &Style::default(), &before)
        .save(&format!("review-{name}-0"));
    let Some(r) = round(m, picked, size, fillet, name) else {
        return;
    };
    for (i, cam) in [a, b, close].into_iter().enumerate() {
        g.shot(&r, cam, w, h, 1.0, &Style::default(), &Highlight::default())
            .save(&format!("review-{name}-{}", i + 1));
    }
}

/// A block 1 high whose front edge bends by `deg` degrees at x = 2 (seen
/// from above), and its first top front edge: rounding it alone shows
/// whether the round runs on round the bend (under 45 degrees) or stops
/// against the face (DECISIONS #49; the owner's #8 at 31 and #37 at 57).
fn bent_front(deg: f64) -> (Model, EdgeId) {
    let (s, c) = deg.to_radians().sin_cos();
    let bend = v(2.0 + 1.5 * c, 1.5 * s, 0.0);
    let back = bend + v(-2.0 * s, 2.0 * c, 0.0);
    let mut m = Model::new();
    prism_ops::add_polygon(
        &mut m,
        &[
            v(0.0, 0.0, 0.0),
            v(2.0, 0.0, 0.0),
            bend,
            back,
            v(0.0, back.y, 0.0),
        ],
    );
    pull(&mut m, v(0.5, 0.5, 0.0), 1.0);
    let e = edge(&m, v(0.0, 0.0, 1.0), v(2.0, 0.0, 1.0));
    (m, e)
}

/// Brief 58 step 5's short review (owner, 2026-12-06: the 89 cases were
/// too many and many alike): 15 cases, one of each kind of round.
#[test]
#[ignore]
fn review() {
    let Some(mut g) = Gpu::new() else {
        eprintln!("no GPU");
        return;
    };
    let g = &mut g;
    // 1-3. A box: every edge, the four top edges, three chamfers at a corner.
    let c = cube(2.0);
    let all: BTreeSet<EdgeId> = c.edges().map(|(id, _)| id).collect();
    let corner = look(v(2.0, 0.0, 2.0), 1.8, -45.0, 35.0);
    review_case(g, &c, &all, 0.3, true, "01-cube-all-edges-fillet", corner);
    let top: BTreeSet<EdgeId> = c
        .edges()
        .filter(|(_, e)| c.vertex(e.a).z == 2.0 && c.vertex(e.b).z == 2.0)
        .map(|(id, _)| id)
        .collect();
    review_case(g, &c, &top, 0.3, true, "02-box-top-edges-fillet", corner);
    let three: BTreeSet<EdgeId> = c
        .edges()
        .filter(|(_, e)| {
            let (p, q) = (c.vertex(e.a), c.vertex(e.b));
            p.distance(v(2.0, 2.0, 2.0)) < 1e-9 || q.distance(v(2.0, 2.0, 2.0)) < 1e-9
        })
        .map(|(id, _)| id)
        .collect();
    let far = look(v(2.0, 2.0, 2.0), 2.0, 45.0, 35.0);
    review_case(
        g,
        &c,
        &three,
        0.3,
        false,
        "03-box-corner-three-chamfers",
        far,
    );

    // 4-6. Points: the pyramid's tip (#76), and a lopsided one.
    let (py, slants) = pyramid();
    let tip = look(v(1.0, 1.0, 1.3), 1.6, -60.0, 35.0);
    review_case(g, &py, &slants, 0.2, true, "04-pyramid-tip-fillet", tip);
    review_case(g, &py, &slants, 0.2, false, "05-pyramid-tip-chamfer", tip);
    let mut lp = Model::new();
    let base = [
        v(0.0, 0.0, 0.0),
        v(3.0, 0.0, 0.0),
        v(3.0, 2.0, 0.0),
        v(0.0, 2.0, 0.0),
    ];
    let apex = v(1.0, 0.7, 1.5);
    for i in 0..4 {
        prism_ops::add_polygon(&mut lp, &[base[(i + 1) % 4], base[i], apex]);
    }
    prism_ops::add_polygon(&mut lp, &[base[3], base[2], base[1], base[0]]);
    prism_ops::health::orient(&mut lp, None);
    let ls: BTreeSet<EdgeId> = lp
        .edges()
        .filter(|(_, e)| lp.vertex(e.a) == apex || lp.vertex(e.b) == apex)
        .map(|(id, _)| id)
        .collect();
    let ltip = look(apex - v(0.0, 0.0, 0.2), 1.4, -60.0, 40.0);
    review_case(g, &lp, &ls, 0.2, false, "06-lopsided-tip-chamfer", ltip);

    // 7-8. An L-block: the inside upright edge with the top edges (an
    // inside round meeting outside ones).
    let mut l = Model::new();
    prism_ops::add_polygon(
        &mut l,
        &[
            v(0.0, 0.0, 0.0),
            v(3.0, 0.0, 0.0),
            v(3.0, 1.0, 0.0),
            v(1.0, 1.0, 0.0),
            v(1.0, 3.0, 0.0),
            v(0.0, 3.0, 0.0),
        ],
    );
    pull(&mut l, v(0.5, 0.5, 0.0), 1.0);
    let le: BTreeSet<EdgeId> = l
        .edges()
        .filter(|(_, e)| {
            let (a, b) = (l.vertex(e.a), l.vertex(e.b));
            (a.z == 1.0 && b.z == 1.0) || (a.x == 1.0 && b.x == 1.0 && a.y == 1.0 && b.y == 1.0)
        })
        .map(|(id, _)| id)
        .collect();
    let inner = look(v(1.0, 1.0, 1.0), 2.2, 45.0, 35.0);
    review_case(g, &l, &le, 0.2, true, "07-l-block-fillet", inner);
    review_case(g, &l, &le, 0.1, false, "08-l-block-chamfer", inner);
    // Without the inside upright edge: the two inside top edges meet on a
    // diagonal (owner, 2026-12-07).
    let two: BTreeSet<EdgeId> = [
        edge(&l, v(1.0, 1.0, 1.0), v(1.0, 3.0, 1.0)),
        edge(&l, v(1.0, 1.0, 1.0), v(3.0, 1.0, 1.0)),
    ]
    .into();
    review_case(
        g,
        &l,
        &two,
        0.1,
        false,
        "08b-l-block-chamfer-tops-only",
        inner,
    );

    // 9-10. The cove and bullnose: a chain along the top through its
    // turns (#85 fillet, #86 chamfer).
    let mut p = Model::new();
    let at = |y: f64, z: f64| v(0.0, y, z);
    prism_ops::add_segment(&mut p, at(0.0, 0.0), at(3.5, 0.0));
    prism_ops::add_segment(&mut p, at(3.5, 0.0), at(3.5, 1.0));
    prism_ops::add_arc(&mut p, at(3.0, 1.0), DVec3::X, 0.5, at(3.5, 1.0), FRAC_PI_2);
    prism_ops::add_segment(&mut p, at(3.0, 1.5), at(2.0, 1.5));
    prism_ops::add_arc(&mut p, at(2.0, 2.0), DVec3::X, 0.5, at(1.5, 2.0), FRAC_PI_2);
    prism_ops::add_segment(&mut p, at(1.5, 2.0), at(0.0, 2.0));
    prism_ops::add_segment(&mut p, at(0.0, 2.0), at(0.0, 0.0));
    let f = prism_ops::face_at(&p, v(0.0, 1.0, 0.5)).expect("profile");
    let nx = p.face(f).unwrap().plane().unwrap().normal.x;
    prism_ops::push_pull(&mut p, f, if nx > 0.0 { 1.5 } else { -1.5 }, false);
    let e = |y0: f64, z0: f64, y1: f64, z1: f64| edge(&p, v(1.5, y0, z0), v(1.5, y1, z1));
    let chain: BTreeSet<EdgeId> = [
        e(3.5, 1.0, 3.0, 1.5),
        e(3.0, 1.5, 2.0, 1.5),
        e(2.0, 1.5, 1.5, 2.0),
        e(1.5, 2.0, 0.0, 2.0),
    ]
    .into();
    let kink = look(v(1.5, 1.5, 2.0), 1.6, 20.0, 30.0);
    review_case(g, &p, &chain, 0.1, true, "09-cove-chain-fillet", kink);
    review_case(g, &p, &chain, 0.1, false, "10-cove-chain-chamfer", kink);

    // 11. The owner's corner test 2: the line and the arc it runs into.
    let file = prism_file::read(include_bytes!(
        "../../prism-tools/tests/data/owner-corner-test-2.prism"
    ))
    .expect("the file");
    let ct = file.assembly.root().model.clone();
    let run: BTreeSet<EdgeId> = [EdgeId(57), EdgeId(58)].into();
    let x = ct.edge(EdgeId(58)).expect("the arc").clone();
    let mid = (ct.vertex(x.a) + ct.vertex(x.b)) / 2.0;
    let near = look(mid + DVec3::new(0.0, 0.0, 0.3), 3.0, -135.0, 40.0);
    review_case(g, &ct, &run, 0.2, true, "11-corner-test-2", near);

    // 12. A round's end, where a line on the face parts the edge: it
    // carries on past the line (#37's lower end).
    let mut lm = cube(2.0);
    prism_ops::add_segment(&mut lm, v(1.0, 0.0, 2.0), v(1.0, 0.0, 0.0));
    let half = edge(&lm, v(0.0, 0.0, 2.0), v(1.0, 0.0, 2.0));
    let line = look(v(1.0, 0.0, 2.0), 2.0, -70.0, 30.0);
    review_case(
        g,
        &lm,
        &[half].into(),
        0.3,
        true,
        "12-runs-on-past-a-line",
        line,
    );

    // 13-14. A round's end where the corner bends: 30 degrees runs on
    // (#8), 60 degrees stops against the face (#37's upper end).
    for (deg, name) in [(30.0, "13-corner-turns-30"), (60.0, "14-corner-turns-60")] {
        let (m, e) = bent_front(deg);
        let bend = look(v(2.0, 0.0, 1.0), 2.2, -80.0, 35.0);
        review_case(g, &m, &[e].into(), 0.2, true, name, bend);
    }

    // 15. A low block's top edge running into a taller block behind it.
    let mut wall = Model::new();
    prism_ops::add_polygon(
        &mut wall,
        &[
            v(0.0, 0.0, 0.0),
            v(0.0, 3.0, 0.0),
            v(0.0, 3.0, 2.0),
            v(0.0, 2.0, 2.0),
            v(0.0, 2.0, 1.0),
            v(0.0, 0.0, 1.0),
        ],
    );
    let f = prism_ops::face_at(&wall, v(0.0, 1.0, 0.5)).unwrap();
    let nx = wall.face(f).unwrap().plane().unwrap().normal.x;
    prism_ops::push_pull(&mut wall, f, 2.0 * nx.signum(), false);
    let we = edge(&wall, v(2.0, 0.0, 1.0), v(2.0, 2.0, 1.0));
    let foot = look(v(2.0, 2.0, 1.0), 2.0, -30.0, 30.0);
    review_case(
        g,
        &wall,
        &[we].into(),
        0.3,
        true,
        "15-runs-into-a-wall",
        foot,
    );
}
