//! Openings (brief 62 part A): the hole a glued component cuts in the flat
//! face it is glued to. The hole is real geometry of that face, so
//! Push/Pull, Model Health and export all see it.
//!
//! - [`outline`]: the opening's shape, from the component's own geometry:
//!   the outside of its faces lying in its red-green plane.
//! - [`fits`]: whether that shape lies inside a face, clear of its edge and
//!   its other holes.
//! - [`cut`] and [`close`]: make the hole, and fill it again.

use std::collections::BTreeMap;

use prism_math::predicates::{Inside, point_in_polygon, signed_area2};
use prism_math::{DVec2, DVec3, Plane, Tol};
use prism_topo::{FaceId, Model, VertexId};

use crate::Selection;

/// The opening outline of a component's geometry (in its own
/// coordinates): the outer loop of its faces lying in its red-green plane
/// (z = 0), for a window drawn as a frame the frame's outside. None if no
/// face lies there.
pub fn outline(m: &Model) -> Option<Vec<DVec3>> {
    let tol = m.tol();
    let flat: Vec<FaceId> = m
        .faces()
        .filter(|(_, f)| {
            f.plane().is_some_and(|p| tol.parallel(p.normal, DVec3::Z))
                && f.outer.iter().all(|v| tol.is_zero(m.vertex(*v).z))
        })
        .map(|(id, _)| id)
        .collect();
    // The edges only one of those faces uses bound them; the biggest loop
    // they make is the outside.
    let mut uses: BTreeMap<(VertexId, VertexId), usize> = BTreeMap::new();
    for id in &flat {
        let Some(f) = m.face(*id) else { continue };
        for l in f.loops() {
            for i in 0..l.len() {
                let (a, b) = (l[i], l[(i + 1) % l.len()]);
                *uses.entry((a.min(b), a.max(b))).or_default() += 1;
            }
        }
    }
    let mut next: BTreeMap<VertexId, Vec<VertexId>> = BTreeMap::new();
    for ((a, b), n) in &uses {
        if *n == 1 {
            next.entry(*a).or_default().push(*b);
            next.entry(*b).or_default().push(*a);
        }
    }
    let mut best: Option<(f64, Vec<DVec3>)> = None;
    let mut seen: std::collections::BTreeSet<VertexId> = Default::default();
    for start in next.keys().copied().collect::<Vec<_>>() {
        if seen.contains(&start) {
            continue;
        }
        let mut chain = vec![start];
        seen.insert(start);
        let mut prev = None;
        let mut at = start;
        while let Some(step) = next
            .get(&at)
            .and_then(|n| n.iter().find(|v| Some(**v) != prev && !seen.contains(v)))
            .copied()
        {
            seen.insert(step);
            chain.push(step);
            prev = Some(at);
            at = step;
        }
        if chain.len() < 3 {
            continue;
        }
        let pts: Vec<DVec3> = chain
            .iter()
            .map(|v| {
                let p = m.vertex(*v);
                DVec3::new(p.x, p.y, 0.0)
            })
            .collect();
        let flat2: Vec<DVec2> = pts.iter().map(|p| p.truncate()).collect();
        let area = signed_area2(&flat2).abs();
        if best.as_ref().is_none_or(|(a, _)| area > *a) {
            best = Some((area, pts));
        }
    }
    best.filter(|(a, _)| *a > tol.area()).map(|(_, p)| p)
}

/// The face's plane and its loops in 2D on it.
fn face_2d(m: &Model, face: FaceId) -> Option<(prism_math::plane::Frame, Vec<Vec<DVec2>>)> {
    let f = m.face(face)?;
    let plane = f.plane()?;
    let frame = plane.frame();
    let loops = m
        .face_loop_points(f)
        .into_iter()
        .map(|l| l.into_iter().map(|p| frame.to_2d(p)).collect())
        .collect();
    Some((frame, loops))
}

/// Whether two segments cross or touch.
fn segments_meet(a: DVec2, b: DVec2, c: DVec2, d: DVec2) -> bool {
    use prism_math::predicates::orient2d;
    let (o1, o2) = (orient2d(a, b, c), orient2d(a, b, d));
    let (o3, o4) = (orient2d(c, d, a), orient2d(c, d, b));
    let apart = |x: f64, y: f64| (x > 0.0 && y > 0.0) || (x < 0.0 && y < 0.0);
    if apart(o1, o2) || apart(o3, o4) {
        return false;
    }
    if o1 == 0.0 && o2 == 0.0 {
        // On one line: do they overlap?
        let lo = |p: DVec2, q: DVec2| p.min(q);
        let hi = |p: DVec2, q: DVec2| p.max(q);
        let (l1, h1, l2, h2) = (lo(a, b), hi(a, b), lo(c, d), hi(c, d));
        return l1.x <= h2.x && l2.x <= h1.x && l1.y <= h2.y && l2.y <= h1.y;
    }
    true
}

/// Whether `pts` (a closed outline) lies in the plane of flat `face`,
/// inside its outer loop and clear of its holes, keeping at least the
/// tolerance from them. `own` is a hole to leave out (the one this opening
/// already cut, before it moves).
pub fn fits(m: &Model, face: FaceId, pts: &[DVec3], own: Option<&[DVec3]>) -> bool {
    let tol = m.tol();
    if pts.len() < 3 {
        return false;
    }
    let Some(plane) = m.face(face).and_then(|f| f.plane()) else {
        return false;
    };
    if !pts.iter().all(|p| plane.contains(*p, &tol)) {
        return false;
    }
    let Some((frame, loops)) = face_2d(m, face) else {
        return false;
    };
    let ours: Vec<DVec2> = pts.iter().map(|p| frame.to_2d(*p)).collect();
    let own2: Option<Vec<DVec2>> = own.map(|o| o.iter().map(|p| frame.to_2d(*p)).collect());
    let is_own = |l: &[DVec2]| {
        own2.as_ref().is_some_and(|o| {
            o.len() <= l.len()
                && o.iter()
                    .all(|p| l.iter().any(|q| q.distance(*p) < tol.dist))
        })
    };
    for (k, l) in loops.iter().enumerate() {
        if k > 0 && is_own(l) {
            continue;
        }
        // Inside the outer loop, outside every hole.
        let want = if k == 0 {
            Inside::Inside
        } else {
            Inside::Outside
        };
        if ours.iter().any(|p| point_in_polygon(*p, l) != want) {
            return false;
        }
        // A hole wholly inside the opening is not allowed either.
        if k > 0
            && l.iter()
                .any(|p| point_in_polygon(*p, &ours) != Inside::Outside)
        {
            return false;
        }
        // No edge of the loop crosses or comes within the tolerance of ours.
        for i in 0..ours.len() {
            let (a, b) = (ours[i], ours[(i + 1) % ours.len()]);
            for j in 0..l.len() {
                let (c, d) = (l[j], l[(j + 1) % l.len()]);
                if segments_meet(a, b, c, d) || near(a, b, c, tol) || near(c, d, a, tol) {
                    return false;
                }
            }
        }
    }
    true
}

/// Whether `p` is within the tolerance of the segment `a`-`b`.
fn near(a: DVec2, b: DVec2, p: DVec2, tol: Tol) -> bool {
    let ab = b - a;
    let t = if ab.length_squared() > 0.0 {
        ((p - a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (a + ab * t).distance(p) < tol.dist
}

/// The face with a hole whose points are `pts` (each within the
/// tolerance), and which hole it is (1 for the first).
pub fn host_of(m: &Model, pts: &[DVec3]) -> Option<(FaceId, usize)> {
    let tol = m.tol();
    for (id, f) in m.faces() {
        for k in 1..=f.holes.len() {
            let l = m.loop_points(f, k);
            if l.len() >= pts.len() && pts.iter().all(|p| l.iter().any(|q| tol.same_point(*p, *q)))
            {
                return Some((id, k));
            }
        }
    }
    None
}

/// Cut the opening `pts` through flat `face` (which it must [`fits`]):
/// its outline is drawn on the face and what is inside goes. Returns the
/// face that now holds the hole (drawing in a face can give it a new id).
pub fn cut(m: &mut Model, face: FaceId, pts: &[DVec3]) -> Option<FaceId> {
    let plane: Plane = *m.face(face)?.plane()?;
    let tol = m.tol();
    crate::add_polygon(m, pts);
    let frame = plane.frame();
    let ours: Vec<DVec2> = pts.iter().map(|p| frame.to_2d(*p)).collect();
    let inside: std::collections::BTreeSet<FaceId> = m
        .faces()
        .filter(|(_, f)| {
            f.plane()
                .is_some_and(|p| tol.parallel(p.normal, plane.normal))
                && f.outer.iter().all(|v| {
                    let p = m.vertex(*v);
                    plane.contains(p, &tol)
                        && point_in_polygon(frame.to_2d(p), &ours) != Inside::Outside
                })
        })
        .map(|(id, _)| id)
        .collect();
    if inside.is_empty() {
        return None;
    }
    crate::remove(
        m,
        &Selection {
            faces: inside,
            ..Default::default()
        },
    );
    host_of(m, pts).map(|(f, _)| f)
}

/// Fill the opening `pts` again: the edges of the hole go, which closes it.
/// Returns whether there was such a hole.
pub fn close(m: &mut Model, pts: &[DVec3]) -> bool {
    let Some((face, k)) = host_of(m, pts) else {
        return false;
    };
    let Some(f) = m.face(face) else {
        return false;
    };
    let edges = f.loop_edge_ids(k).iter().copied().collect();
    crate::remove(
        m,
        &Selection {
            edges,
            ..Default::default()
        },
    );
    true
}
