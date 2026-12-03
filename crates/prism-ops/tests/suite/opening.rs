//! Openings a glued component cuts (brief 62 part A).

use prism_math::DVec3;
use prism_ops::opening;
use prism_topo::Model;

fn v(x: f64, y: f64, z: f64) -> DVec3 {
    DVec3::new(x, y, z)
}

/// A wall 4 wide and 3 high in the plane y = 0.
fn wall() -> Model {
    let mut m = Model::new();
    prism_ops::add_polygon(
        &mut m,
        &[v(0., 0., 0.), v(4., 0., 0.), v(4., 0., 3.), v(0., 0., 3.)],
    );
    m
}

fn window(x: f64, z: f64) -> Vec<DVec3> {
    vec![
        v(x, 0., z),
        v(x + 1., 0., z),
        v(x + 1., 0., z + 1.),
        v(x, 0., z + 1.),
    ]
}

#[test]
fn the_outline_is_the_outside_of_the_faces_in_the_glue_plane() {
    // A frame: a square with a square hole, lying at z = 0, and a box
    // standing on it that is not in the plane.
    let mut m = Model::new();
    prism_ops::add_polygon(
        &mut m,
        &[v(0., 0., 0.), v(1., 0., 0.), v(1., 2., 0.), v(0., 2., 0.)],
    );
    prism_ops::add_polygon(
        &mut m,
        &[
            v(0.2, 0.2, 0.),
            v(0.8, 0.2, 0.),
            v(0.8, 1.8, 0.),
            v(0.2, 1.8, 0.),
        ],
    );
    let glass = prism_ops::face_at(&m, v(0.5, 1.0, 0.)).unwrap();
    prism_ops::remove(
        &mut m,
        &prism_ops::Selection {
            faces: [glass].into(),
            ..Default::default()
        },
    );
    let o = opening::outline(&m).expect("an outline");
    assert_eq!(o.len(), 4);
    for p in [v(0., 0., 0.), v(1., 0., 0.), v(1., 2., 0.), v(0., 2., 0.)] {
        assert!(o.iter().any(|q| q.distance(p) < 1e-9), "{p} in {o:?}");
    }
    // Nothing in the plane: no outline.
    let mut up = Model::new();
    prism_ops::add_polygon(
        &mut up,
        &[v(0., 0., 1.), v(1., 0., 1.), v(1., 1., 1.), v(0., 1., 1.)],
    );
    assert!(opening::outline(&up).is_none());
}

#[test]
fn an_opening_is_cut_closed_and_refused_off_the_wall() {
    let mut m = wall();
    let f = prism_ops::face_at(&m, v(0.5, 0., 0.5)).unwrap();
    let w = window(1.0, 1.0);
    assert!(opening::fits(&m, f, &w, None));
    // Running off the side, touching the edge, or out of the plane: no.
    assert!(!opening::fits(&m, f, &window(3.5, 1.0), None));
    assert!(!opening::fits(&m, f, &window(3.0, 1.0), None));
    let lifted: Vec<DVec3> = w.iter().map(|p| *p + DVec3::Y * 0.1).collect();
    assert!(!opening::fits(&m, f, &lifted, None));

    let host = opening::cut(&mut m, f, &w).expect("cut");
    assert_eq!(m.faces().count(), 1);
    assert_eq!(m.face(host).unwrap().holes.len(), 1);
    assert!(prism_ops::check::problems(&m).is_empty());
    // A second window may not overlap the first, except where it is its own.
    assert!(!opening::fits(&m, host, &window(1.5, 1.5), None));
    assert!(opening::fits(&m, host, &window(1.5, 1.5), Some(&w)));
    assert!(opening::fits(&m, host, &window(2.5, 1.0), None));

    assert!(opening::close(&mut m, &w));
    assert_eq!(m.faces().count(), 1);
    assert_eq!(m.edges().count(), 4, "no stray edges left");
    let (_, f) = m.faces().next().unwrap();
    assert!(f.holes.is_empty());
    assert!(!opening::close(&mut m, &w), "nothing to close now");
}
