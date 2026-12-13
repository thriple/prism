//! Smooth / Subdivide (Cage & Subdivision part 1, brief 67).

#![cfg(not(target_arch = "wasm32"))]

use std::collections::BTreeSet;

use prism_geom::Surface;
use prism_math::{DVec3, Plane};
use prism_ops::{boolean, check, subd};
use prism_topo::{Face, FaceId, Model, VertexId};

/// A body of flat faces from points and anticlockwise rings.
fn body(pts: &[[f64; 3]], rings: &[&[usize]]) -> Model {
    let mut m = Model::new();
    let v: Vec<VertexId> = pts
        .iter()
        .map(|p| m.add_vertex(DVec3::from_array(*p)))
        .collect();
    for r in rings {
        let outer: Vec<VertexId> = r.iter().map(|i| v[*i]).collect();
        for i in 0..outer.len() {
            m.add_edge(outer[i], outer[(i + 1) % outer.len()]);
        }
        let p = m.points(&outer);
        let mut n = DVec3::ZERO;
        for i in 0..p.len() {
            n += p[i].cross(p[(i + 1) % p.len()]);
        }
        let centre = p.iter().copied().sum::<DVec3>() / p.len() as f64;
        m.add_face(Face::new(
            outer,
            vec![],
            Surface::Plane(Plane::new(centre, n.normalize())),
        ));
    }
    m
}

fn cube() -> Model {
    body(
        &[
            [0., 0., 0.],
            [1., 0., 0.],
            [1., 1., 0.],
            [0., 1., 0.],
            [0., 0., 1.],
            [1., 0., 1.],
            [1., 1., 1.],
            [0., 1., 1.],
        ],
        &[
            &[0, 3, 2, 1],
            &[4, 5, 6, 7],
            &[0, 1, 5, 4],
            &[1, 2, 6, 5],
            &[2, 3, 7, 6],
            &[3, 0, 4, 7],
        ],
    )
}

/// A prism on a triangle: three- and four-sided faces side by side.
fn wedge() -> Model {
    body(
        &[
            [0., 0., 0.],
            [2., 0., 0.],
            [0., 2., 0.],
            [0., 0., 1.],
            [2., 0., 1.],
            [0., 2., 1.],
        ],
        &[
            &[0, 2, 1],
            &[3, 4, 5],
            &[0, 1, 4, 3],
            &[1, 2, 5, 4],
            &[2, 0, 3, 5],
        ],
    )
}

fn all(m: &Model) -> BTreeSet<FaceId> {
    m.faces().map(|(id, _)| id).collect()
}

fn smooth_ok(m: &Model) -> (Model, BTreeSet<FaceId>) {
    let (out, made) = subd::smooth(m, &all(m)).unwrap();
    assert!(boolean::is_solid(&out));
    let p = check::problems(&out);
    assert!(p.is_empty(), "{p:?}");
    (out, made)
}

#[test]
fn a_box_cage_smooths_into_a_closed_rounded_solid() {
    let m = cube();
    let (out, made) = smooth_ok(&m);
    assert_eq!(made.len(), 6);
    assert_eq!(out.faces().count(), 6);
    // Every face is a freeform surface now, inside the cage and rounded.
    let centre = DVec3::splat(0.5);
    for f in &made {
        let face = out.face(*f).unwrap();
        let patch = face.surface.patch().expect("a freeform face");
        let mid = patch.surface.eval(0.5, 0.5);
        // The middle of each face sits well inside the cage face (0.5
        // from the centre) but well out from the middle.
        let d = (mid - centre).abs().max_element();
        assert!(d > 0.3 && d < 0.5, "{d}");
        // The surface faces out.
        let n = patch.normal(0.5, 0.5);
        assert!(n.dot(mid - centre) > 0.0);
    }
}

#[test]
fn three_and_four_sided_faces_smooth_together() {
    let m = wedge();
    let (out, made) = smooth_ok(&m);
    // Two triangles make three faces each; three four-sided faces one each.
    assert_eq!(made.len(), 9);
    assert_eq!(out.faces().count(), 9);
}

#[test]
fn an_open_cage_or_a_curved_face_is_refused() {
    let m = cube();
    let mut some = all(&m);
    let first = *some.iter().next().unwrap();
    some.remove(&first);
    assert_eq!(subd::smooth(&m, &some).unwrap_err(), subd::NOT_CLOSED);
    let (round, _) = smooth_ok(&m);
    assert_eq!(
        subd::smooth(&round, &all(&round)).unwrap_err(),
        subd::NOT_FLAT
    );
}

/// Brief 67 part 2: the kept cage smooths on its own, bent faces and all;
/// a cage whose points meet or that turns inside out is refused.
#[test]
fn a_kept_cage_smooths_after_its_points_move() {
    let m = cube();
    let all: BTreeSet<FaceId> = m.faces().map(|(id, _)| id).collect();
    let mut cage = subd::cage_mesh(&m, &all).unwrap();
    assert_eq!(cage.pts.len(), 8);
    // As Smooth does: the same body from the cage alone.
    let (whole, _) = subd::smooth(&m, &all).unwrap();
    let mut empty = m.clone();
    subd::remove_cage(&mut empty, &all);
    assert_eq!(empty.faces().count(), 0);
    let (alone, made) = subd::with_smooth(&empty, &cage).unwrap();
    assert_eq!(made.len(), 6);
    assert_eq!(alone.bbox(), whole.bbox());
    // One corner pulled out: its faces bend, and it still smooths.
    let top = (0..8)
        .max_by(|a, b| {
            cage.pts[*a]
                .length_squared()
                .total_cmp(&cage.pts[*b].length_squared())
        })
        .unwrap();
    let p = cage.pts[top];
    cage.pts[top] = p * 1.5;
    let (bent, _) = subd::with_smooth(&empty, &cage).unwrap();
    assert!(check::problems(&bent).is_empty());
    assert!(bent.bbox().unwrap().1.max_element() > whole.bbox().unwrap().1.max_element());
    // Two points in one place, or every point through the middle.
    let mut met = cage.clone();
    let other = cage.faces.iter().find(|f| f.contains(&top)).unwrap();
    let k = other.iter().position(|v| *v == top).unwrap();
    met.pts[top] = met.pts[other[(k + 1) % other.len()]];
    assert_eq!(subd::smooth_body(&m, &met).err(), Some(subd::COLLAPSED));
    // Mirrored in place, its faces point in.
    let mut inside = cage.clone();
    let mid = inside.pts.iter().copied().sum::<DVec3>() / 8.0;
    for p in &mut inside.pts {
        p.x = 2.0 * mid.x - p.x;
    }
    assert_eq!(subd::smooth_body(&m, &inside).err(), Some(subd::COLLAPSED));
}
