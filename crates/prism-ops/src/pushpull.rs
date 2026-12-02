//! Push/Pull of a face, decided edge by edge.
//!
//! - An edge whose other faces all run along the push direction (the walls
//!   of a box, under its top) slides with the face: those faces stretch.
//!   An edge with no other face slides when lines run back along the push
//!   from both its ends (an open box).
//! - Every other edge gets a new wall between where it was and where it
//!   goes (a face pulled out of a bigger face, or the hole of a ring whose
//!   middle stays behind).
//! - A face with no sliding edge extrudes whole; a standalone face (sharing
//!   no edge) also gets a base, so the result is closed.
//! - With `new_loop` (Alt) the original boundary stays as a face, and a new
//!   loop is extruded from it.
//!
//! Afterwards the coplanar rule runs on every plane the pull touched
//! ([`crate::settle`]).

use std::collections::{BTreeMap, BTreeSet};

use prism_geom::Surface;
use prism_math::{DVec3, Plane};
use prism_topo::{EdgeId, Face, FaceId, Model, VertexId, loop_pairs};

use crate::transform;

/// What Push/Pull did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pulled {
    Nothing,
    Stretched,
    Extruded { walls: Vec<FaceId> },
}

fn key(a: VertexId, b: VertexId) -> (VertexId, VertexId) {
    (a.min(b), a.max(b))
}

/// Said when a pull would bend a curved face beside the pulled face, or a
/// face or arc beside a pulled cylinder.
pub const CURVED_PULL: &str = "This pull would bend a curved face, or a face beside a cylinder. Tap Alt to pull it out as a new piece instead: the faces beside it stay as they are.";

/// Why pulling `face` by `distance` is refused, if it is. A curved face
/// takes a new radius ([`crate::radius`]). A face beside a curved face can
/// be pulled when the curved face runs along the pull (the cap of a
/// cylinder), so it only stretches.
pub fn refusal(model: &Model, face: FaceId, distance: f64) -> Option<&'static str> {
    refusal_with(model, face, distance, false)
}

/// [`refusal`], with Alt's new loop on or off. With a new loop the faces
/// beside the pulled one stay where they are, so none of them bends. A
/// NURBS face beside it never bends either: it does not run along the
/// pull, so the pull leaves it and makes a new side (owner's recorded
/// test, 2026-11-14: the back of a lofted shape would not pull out).
pub fn refusal_with(
    model: &Model,
    face: FaceId,
    distance: f64,
    new_loop: bool,
) -> Option<&'static str> {
    let f = model.face(face)?;
    if f.surface.patch().is_some() {
        return crate::thicken::slab(model, face, distance).err();
    }
    let Some(plane) = f.plane() else {
        return crate::radius::refusal(model, face, distance);
    };
    if new_loop {
        return None;
    }
    let tol = model.tol();
    let bends = model.faces().any(|(g, x)| {
        g != face
            && match x.surface.clone() {
                Surface::Cylinder(c) => {
                    !tol.parallel(c.axis, plane.normal)
                        && x.loops().flatten().any(|v| f.uses_vertex(*v))
                }
                Surface::Plane(_) | Surface::Nurbs(_) => false,
                // Cones, spheres and tori bend under any pull beside them.
                _ => x.loops().flatten().any(|v| f.uses_vertex(*v)),
            }
    });
    bends.then_some(CURVED_PULL)
}

/// Pull `face` by `distance` along its normal. A curved face takes a new
/// radius instead (Alt's new loop does not apply to it).
pub fn push_pull(model: &mut Model, face: FaceId, distance: f64, new_loop: bool) -> Pulled {
    let tol = model.tol();
    let Some(f) = model.face(face).cloned() else {
        return Pulled::Nothing;
    };
    if f.surface.patch().is_some() {
        // A freeform face moves out along its normal (Solids & CAD 3c).
        return if crate::thicken::pull(model, face, distance).is_ok() {
            Pulled::Stretched
        } else {
            Pulled::Nothing
        };
    }
    if f.is_curved() {
        // A new radius stops where it meets another face (6c-2).
        let distance = crate::reach::limit(model, face, distance);
        return if crate::radius::apply(model, face, distance) {
            Pulled::Stretched
        } else {
            Pulled::Nothing
        };
    }
    if refusal_with(model, face, distance, new_loop).is_some() {
        return Pulled::Nothing;
    }
    let Some(&plane) = f.plane() else {
        return Pulled::Nothing;
    };
    // A face against an edge already shared by two others (a flat glued to
    // a solid's own edge) can need a wall that, once its vertices land on
    // existing ones, leaves no single edge to give a curved wall: rare, and
    // only caught by bookkeeping after the fact (owner's recorded session,
    // 2026-11-24: an arc-bottomed flap pulled to a door's height came out
    // using a far-off edge that was not on its own surface). Checked
    // cheaply (no geometry, just references) and backed out if so, rather
    // than committing it.
    let before = model.clone();
    // It stops at the first face in its way (Alt's new loop is not
    // limited: the original loop stays behind).
    let distance = if new_loop {
        distance
    } else {
        crate::reach::limit(model, face, distance)
    };
    if tol.is_zero(distance) {
        return Pulled::Nothing;
    }
    let n = plane.normal;
    let shift = n * distance;
    // On a solid, Push/Pull is a boolean with the block the face sweeps,
    // arcs and curved faces included (Exact Curves 6c).
    let swept = if new_loop {
        None
    } else {
        crate::solid::Swept::of(model, face, distance)
    };
    // A new loop pushed into the solid the face is on: halfway along the
    // push, from a point inside the face, is inside that solid.
    let pushed_in = new_loop && {
        let pts = model.points(&f.outer);
        let centre = pts.iter().copied().sum::<DVec3>() / pts.len().max(1) as f64;
        crate::face_at(model, centre) == Some(face)
            && crate::solid::Swept::of(model, face, distance)
                .and_then(|s| s.was_inside(centre + shift * 0.5))
                .unwrap_or(false)
    };
    // The planes around the face, before the edit: a face there may shrink
    // to nothing, and its plane may still need a face (a post left on top).
    let around_planes: Vec<Plane> = {
        let vs: BTreeSet<VertexId> = f.loops().flatten().copied().collect();
        model
            .faces()
            .filter(|(_, g)| g.loops().flatten().any(|v| vs.contains(v)))
            .filter_map(|(_, g)| g.plane().copied())
            .collect()
    };
    // Edges made by the pull have ids from here on (ids only grow).
    let first_edge = model.counters().edge;
    let made = |id: &EdgeId| id.0 >= first_edge;
    let edge_faces = model.edge_faces();
    let face_edges_before: BTreeSet<EdgeId> = edge_faces
        .iter()
        .filter(|(_, f)| !f.is_empty())
        .map(|(e, _)| *e)
        .collect();
    let others = |e: prism_topo::EdgeId| -> Vec<FaceId> {
        edge_faces
            .get(&e)
            .map(|v| v.iter().copied().filter(|x| *x != face).collect())
            .unwrap_or_default()
    };
    // A face that runs along the push and lies behind the face (the walls
    // under a box's top), so it can stretch.
    let origin = plane.origin;
    let along = |g: FaceId| {
        model.face(g).is_some_and(|g| {
            let pts = model.points(&g.outer);
            let centre = pts.iter().copied().sum::<DVec3>() / pts.len() as f64;
            let runs_along = match g.surface.clone() {
                Surface::Plane(p) => tol.perpendicular(p.normal, n),
                Surface::Cylinder(c) => tol.parallel(c.axis, n),
                _ => false,
            };
            runs_along && (centre - origin).dot(n) < 0.0
        })
    };
    // A point with a line running back from it along the push (an open box).
    let line_behind = |v: VertexId| {
        let at = model.vertex(v);
        model.edges().filter(|(_, e)| e.has(v)).any(|(_, e)| {
            let d = model.vertex(e.other(v)) - at;
            d.length() > tol.dist
                && tol.parallel_over(d.normalize(), n, d.length())
                && d.dot(n) < 0.0
        })
    };

    // Which edges slide and which get a wall.
    let pairs: Vec<(VertexId, VertexId)> = f.loops().flat_map(|l| loop_pairs(l)).collect();
    let mut standalone = true;
    let mut any_slide = false;
    let mut any_open = false;
    // Shares an edge with a face at an angle to it (drawn against a solid,
    // not only beside faces on its own plane).
    let mut against = false;
    // A neighbour faces away from the pulled face across the edge (the
    // walls under a box's top), not towards it (the side of another solid
    // the face was drawn against).
    let faces_away = |g: FaceId, edge: EdgeId, from: VertexId| {
        let Some(e) = model.edge(edge) else {
            return false;
        };
        let (ea, eb) = (model.vertex(e.a), model.vertex(e.b));
        // Midway along the edge (on an arc, not its chord), and the way
        // the face's loop walks it there.
        let mid = e.curve.point(ea, eb, 0.5);
        let walk = e.curve.start_tangent(mid, eb) * if from == e.a { 1.0 } else { -1.0 };
        let inward = n.cross(walk);
        model
            .face(g)
            .is_some_and(|g| g.surface.normal_at(mid).dot(inward) < tol.dist)
    };
    let mut walls_at: BTreeSet<(VertexId, VertexId)> = BTreeSet::new();
    let mut slides: Vec<((VertexId, VertexId), Vec<FaceId>)> = Vec::new();
    // A hole shared with another face: a ring round a face, which keeps no
    // base (DECISIONS #14).
    let hole_edges: BTreeSet<EdgeId> = (1..1 + f.holes.len())
        .flat_map(|k| f.loop_edge_ids(k).to_vec())
        .collect();
    let mut ring = false;
    for side in f.sides() {
        let (a, b) = (side.from, side.to);
        let o = others(side.edge);
        if o.is_empty() {
            if line_behind(a) && line_behind(b) {
                slides.push(((a, b), o));
            } else {
                any_open = true;
                walls_at.insert(key(a, b));
            }
            continue;
        }
        standalone = false;
        ring |= hole_edges.contains(&side.edge);
        against |= o.iter().any(|g| {
            model
                .face(*g)
                .is_some_and(|g| !g.plane().is_some_and(|p| tol.parallel(p.normal, n)))
        });
        if o.iter().all(|g| along(*g) && faces_away(*g, side.edge, a)) {
            any_slide = true;
            slides.push(((a, b), o));
        } else {
            walls_at.insert(key(a, b));
        }
    }
    if new_loop || !any_slide {
        walls_at = pairs.iter().map(|&(a, b)| key(a, b)).collect();
        slides.clear();
    }

    // A vertex moves in place when nothing that stays behind uses it: none
    // of its edges on the face gets a wall, every other face at it runs
    // along the push, and every other edge at it points along the push.
    let on_face: BTreeSet<(VertexId, VertexId)> = pairs.iter().map(|&(a, b)| key(a, b)).collect();
    let verts: BTreeSet<VertexId> = f.loops().flatten().copied().collect();
    let in_place = |v: VertexId| -> bool {
        if on_face
            .iter()
            .any(|&(a, b)| (a == v || b == v) && walls_at.contains(&(a, b)))
        {
            return false;
        }
        let faces_ok = model
            .faces()
            .filter(|(id, g)| *id != face && g.uses_vertex(v))
            .all(|(id, _)| along(id));
        let at = model.vertex(v);
        let edges_ok = model.edges().filter(|(_, e)| e.has(v)).all(|(_, e)| {
            let w = e.other(v);
            if on_face.contains(&key(v, w)) {
                return true;
            }
            let d = model.vertex(w) - at;
            d.length() > tol.dist && tol.parallel_over(d.normalize(), n, d.length())
        });
        faces_ok && edges_ok
    };
    let mut staying: BTreeSet<VertexId> = verts.iter().copied().filter(|v| !in_place(*v)).collect();
    // An arc with one end staying and one moving would bend; one that
    // slides would need a stretched arc in its neighbour. Not yet.
    let arc_sides: Vec<(VertexId, VertexId)> = f
        .sides()
        .filter(|s| model.edge(s.edge).is_some_and(|e| e.curve.is_curved()))
        .map(|s| (s.from, s.to))
        .collect();
    let bends = arc_sides.iter().any(|(a, b)| {
        staying.contains(a) != staying.contains(b)
            || slides.iter().any(|(k, _)| {
                key(k.0, k.1) == key(*a, *b) && (staying.contains(a) || staying.contains(b))
            })
    });
    if bends {
        // On a solid, every side gets a wall instead, and the solid rule
        // takes away what ends up inside (part of a cylinder's cap pushed
        // in: Exact Curves 6c). Off a solid it would bend: refused.
        if swept.is_none() {
            return Pulled::Nothing;
        }
        walls_at = pairs.iter().map(|&(a, b)| key(a, b)).collect();
        slides.clear();
        staying = verts.clone();
    }
    let moving: BTreeSet<VertexId> = verts.difference(&staying).copied().collect();

    // New points for the vertices that stay behind.
    let mut to: BTreeMap<VertexId, VertexId> = BTreeMap::new();
    for v in f.loops().flatten() {
        if to.contains_key(v) {
            continue;
        }
        let w = if staying.contains(v) {
            model.add_vertex(model.vertex(*v) + shift)
        } else {
            *v
        };
        to.insert(*v, w);
    }
    let new: BTreeSet<VertexId> = staying.iter().map(|v| to[v]).collect();

    // Sliding edges: a neighbour that ran along a-b now runs a, a', b', b,
    // leaving out the points that move in place.
    for ((a, b), neighbours) in &slides {
        if !staying.contains(a) && !staying.contains(b) {
            continue;
        }
        for g in neighbours {
            let chain: Vec<VertexId> = [*a, to[a], to[b], *b].into();
            for w in chain.windows(2) {
                model.add_edge(w[0], w[1]);
            }
            model.edit_face(*g, |gf| {
                for l in std::iter::once(&mut gf.outer).chain(gf.holes.iter_mut()) {
                    let len = l.len();
                    let Some(i) = (0..len).find(|&i| key(l[i], l[(i + 1) % len]) == key(*a, *b))
                    else {
                        continue;
                    };
                    let (x, y) = (l[i], l[(i + 1) % len]);
                    let mut mid = Vec::new();
                    if staying.contains(&x) {
                        mid.push(to[&x]);
                    }
                    if staying.contains(&y) {
                        mid.push(to[&y]);
                    }
                    for (k, m) in mid.into_iter().enumerate() {
                        l.insert(i + 1 + k, m);
                    }
                    break;
                }
            });
        }
    }

    // Where each side of the face goes: the same edge when both its ends
    // move in place, else a copy at the new points (an arc moved, with a
    // new curve id per curve).
    // Made as each wall needs it, then for the other sides (the order
    // edges were made in before arcs, so recorded sessions still match).
    let step = prism_math::DAffine3::from_translation(shift);
    let mut moved_edge: BTreeMap<EdgeId, EdgeId> = BTreeMap::new();
    let mut new_curve: BTreeMap<prism_topo::CurveId, prism_topo::CurveId> = BTreeMap::new();
    let mut move_side = |model: &mut Model, edge: EdgeId| -> Option<EdgeId> {
        if let Some(c) = moved_edge.get(&edge) {
            return Some(*c);
        }
        let e = model.edge(edge).cloned()?;
        let (na, nb) = (to[&e.a], to[&e.b]);
        let copy = if na == e.a && nb == e.b {
            Some(edge)
        } else if let Some(curve) = e.curve.transformed(&step).filter(|c| c.is_curved()) {
            let id = e
                .curve_id
                .map(|c| *new_curve.entry(c).or_insert_with(|| model.new_curve_id()));
            model.add_curve_edge(na, nb, curve, id)
        } else {
            model.add_edge(na, nb)
        }?;
        moved_edge.insert(edge, copy);
        Some(copy)
    };

    // Walls: flat for a line, part of a cylinder for an arc, part of a
    // NURBS surface for a spline (one surface for each curve, shared by
    // the walls along it).
    let mut walls = Vec::new();
    let mut seams: Vec<EdgeId> = Vec::new();
    let mut extruded: Vec<(
        std::sync::Arc<prism_geom::Nurbs>,
        std::sync::Arc<prism_geom::NurbsSurface>,
    )> = Vec::new();
    for side in f.sides() {
        let (u, w) = (side.from, side.to);
        if !walls_at.contains(&key(u, w)) {
            continue;
        }
        let (nu, nw) = (to[&u], to[&w]);
        let quad = vec![u, w, nw, nu];
        let arc = model.edge(side.edge).and_then(|e| match e.curve {
            prism_geom::Curve::Arc { centre, radius, .. } => Some((centre, radius)),
            _ => None,
        });
        let spline = model
            .edge(side.edge)
            .and_then(|e| e.curve_from(u).spline().cloned());
        let up = model.add_edge(w, nw);
        let top = move_side(model, side.edge);
        let down = model.add_edge(nu, u);
        if let Some(sp) = spline {
            let (Some(up), Some(top), Some(down)) = (up, top, down) else {
                continue;
            };
            let surface = match extruded
                .iter()
                .find(|x| std::sync::Arc::ptr_eq(&x.0, &sp.curve))
            {
                Some(x) => Some(x.1.clone()),
                None => prism_geom::NurbsSurface::extrusion(&sp.curve, shift).map(|s| {
                    let s = std::sync::Arc::new(s);
                    extruded.push((sp.curve.clone(), s.clone()));
                    s
                }),
            };
            let Some(surface) = surface else { continue };
            seams.extend([up, down]);
            // It faces the way its loop winds, as a flat wall does: along
            // the side, then up.
            let patch = prism_geom::Patch {
                surface,
                u: (sp.t0, sp.t1),
                v: (0.0, 1.0),
                flipped: sp.t1 < sp.t0,
            };
            walls.push(model.add_face(Face::with_edges(
                quad,
                vec![],
                Surface::Nurbs(patch),
                vec![vec![side.edge, up, top, down]],
            )));
            continue;
        }
        let Some((centre, radius)) = arc else {
            if let Some(plane) = Plane::fit(&model.points(&quad), &tol) {
                walls.push(model.add_face(Face::new(quad, vec![], Surface::Plane(plane))));
            }
            continue;
        };
        let (Some(up), Some(top), Some(down)) = (up, top, down) else {
            continue;
        };
        seams.extend([up, down]);
        let cylinder = prism_geom::Cylinder {
            origin: centre,
            axis: n,
            radius,
            outward: true,
        };
        let wall = model.add_face(Face::with_edges(
            quad,
            vec![],
            Surface::Cylinder(cylinder),
            vec![vec![side.edge, up, top, down]],
        ));
        // It faces out where its loop winds counter-clockwise unrolled, as
        // a flat wall faces the way its loop winds.
        if let Some(g) = model.face(wall) {
            let p = model.unrolled(g, 0);
            let area: f64 = (0..p.len())
                .map(|i| p[i].1.perp_dot(p[(i + 1) % p.len()].1))
                .sum();
            if area < 0.0 {
                model.edit_face(wall, |g| g.surface = g.surface.flipped());
            }
        }
        walls.push(wall);
    }

    for side in f.sides() {
        move_side(model, side.edge);
    }
    let moved_edge = moved_edge;

    // The face moves out.
    let remap = |l: &[VertexId]| -> Vec<VertexId> { l.iter().map(|v| to[v]).collect() };
    let loop_edges = |k: usize, map: &dyn Fn(EdgeId) -> EdgeId| -> Vec<EdgeId> {
        f.loop_edge_ids(k).iter().map(|e| map(*e)).collect()
    };
    let n_loops = 1 + f.holes.len();
    let moved_edges: Vec<Vec<EdgeId>> = (0..n_loops)
        .map(|k| loop_edges(k, &|e| moved_edge.get(&e).copied().unwrap_or(e)))
        .collect();
    let old_plane = plane;
    let moved_plane = Plane::new(old_plane.origin + shift, old_plane.normal);
    let mut moved_face = Face::with_edges(
        remap(&f.outer),
        f.holes.iter().map(|h| remap(h)).collect(),
        Surface::Plane(moved_plane),
        moved_edges,
    );
    // The moved face keeps its paint; new walls are Default (#36).
    moved_face.paint = f.paint;
    model.edit_face(face, |g| *g = moved_face);

    let original = |flip: bool| -> Face {
        let edges: Vec<Vec<EdgeId>> = (0..n_loops).map(|k| loop_edges(k, &|e| e)).collect();
        let mut o = Face::with_edges(
            f.outer.clone(),
            f.holes.clone(),
            Surface::Plane(old_plane),
            edges,
        );
        o.paint = f.paint;
        if flip {
            o.reverse();
        }
        o
    };
    // A base left behind faces out of the new solid: it shows the colour
    // the face had on its outside, whichever side was painted (owner,
    // 2026-11-12: the base keeps the colour it started with).
    let base = |flip: bool| -> Face {
        let mut o = original(flip);
        o.paint.front = o.paint.front.or(o.paint.back);
        o
    };
    if new_loop && !standalone {
        // Alt: the original boundary stays as a face.
        model.add_face(original(false));
        // The walls were wound for a pull out. Pushed into a solid, they
        // would face into it, back to back with the faces they lie on, and
        // both would go (owner's corner test, 2026-11-27: a new loop pushed
        // into the front ate the bottom, sides and top back to where it
        // stopped). Turned round, they face out as those faces do and
        // merge with them: the same outside, a new face inside.
        if pushed_in {
            for w in &walls {
                model.edit_face(*w, |g| g.reverse());
            }
        }
    } else if standalone || (any_open && !any_slide && (against || !ring)) {
        // A face that extrudes whole keeps its base, so the solid is
        // closed: a lone face, one with free sides drawn against a solid (a
        // triangle on a box's edge), or one with free sides beside faces on
        // its own plane (two rectangles sharing an edge, as SketchUp does:
        // owner, 2026-11-12). A ring round another face keeps none
        // (DECISIONS #14).
        if distance > 0.0 {
            // A base facing the other way closes the solid.
            model.add_face(base(true));
        } else {
            // Pushed back: the moved face now faces the other way, and the
            // original stays as the cap.
            // (Its surface is the moved plane, which turns round too.)
            // The walls were wound for a pull out: they turn round too, so
            // the solid faces out.
            model.edit_face(face, |g| g.reverse());
            model.add_face(base(false));
            for w in &walls {
                model.edit_face(*w, |g| g.reverse());
            }
        }
        // The moved face shows its colour outside too.
        model.edit_face(face, |g| g.paint.front = g.paint.front.or(g.paint.back));
    }

    // Edges of the old boundary that no face uses any more.
    for e in f.edge_ids() {
        if model.edge(e).is_some() && !model.faces().any(|(_, g)| g.uses_edge(e)) {
            model.remove_edge(e);
        }
    }

    // Move the points that go in place (this refits the faces around them
    // and welds), then let new points land on existing ones (a box pulled
    // up beside another shares its edges).
    let landing: Vec<DVec3> = moving
        .iter()
        .map(|v| model.vertex(*v) + shift)
        .chain(new.iter().map(|v| model.vertex(*v)))
        .collect();
    if !moving.is_empty() {
        transform::translate_few(model, &moving, shift);
    }
    transform::weld_new(model, &new, &tol);
    walls.retain(|w| model.face(*w).is_some());

    let touched: BTreeSet<VertexId> = model
        .vertices()
        .filter(|(_, p)| landing.iter().any(|q| tol.same_point(*p, *q)))
        .map(|(id, _)| id)
        .collect();
    let test = swept.as_ref().map(|s| move |x: DVec3| s.inside(x));
    let test: Option<&dyn Fn(DVec3) -> Option<bool>> =
        test.as_ref().map(|f| f as &dyn Fn(DVec3) -> Option<bool>);
    crate::settle::settle_with(model, &touched, &around_planes, test);
    // Alt's new loop is not stopped by faces in its way, so it cuts them
    // where it crosses them, as any edit does (owner, 2026-11-25: a floor
    // pushed down past half-round wheel wells left them crossing, uncut).
    if new_loop {
        let made: BTreeSet<FaceId> = std::iter::once(face)
            .chain(walls.iter().copied())
            .filter(|g| model.face(*g).is_some())
            .collect();
        if crate::intersect::intersect_faces(model, Some(&made)) > 0 {
            crate::settle::dedupe_faces(model);
        }
    }
    // New edges lying on a curved face beside it (a wall on a cylinder's
    // own surface) split it, so the solid rule can take its pieces.
    let added: Vec<EdgeId> = model.edges_since(first_edge).map(|(id, _)| id).collect();
    crate::cut::split_along(model, &added);
    // Alt keeps the original face on purpose, inside or not.
    if !new_loop {
        crate::solid::keep_boundary(model, &touched, swept.as_ref());
    }
    crate::settle::dedupe_faces(model);
    if !new_loop {
        join_left_behind(model, &f.edge_ids().collect::<Vec<_>>());
    }
    // Edges the edit left without a face (a box pushed flat, faces
    // removed as inside) go, with their points; loose lines drawn before
    // stay.
    let now = edges_with_faces(model);
    let left: Vec<prism_topo::EdgeId> = model
        .edges()
        .filter(|(id, _)| !now.contains(id) && (face_edges_before.contains(id) || made(id)))
        .map(|(id, _)| id)
        .collect();
    let mut ends = BTreeSet::new();
    for e in left {
        if let Some(ed) = model.edge(e) {
            ends.insert(ed.a);
            ends.insert(ed.b);
        }
        model.remove_edge(e);
    }
    for v in ends {
        if !model.edges().any(|(_, e)| e.has(v)) && !model.faces().any(|(_, f)| f.uses_vertex(v)) {
            model.remove_vertex(v);
        }
    }
    walls.retain(|w| model.face(*w).is_some());
    // The walls' seams, and any edge the pull made in their place (a weld
    // or a cut can replace a seam with an edge of its own).

    let new_edges: BTreeSet<EdgeId> = model.edges_since(first_edge).map(|(id, _)| id).collect();
    let edge_faces = faces_of(model, &new_edges);
    seams.extend(new_edges.iter().copied().filter(|id| {
        edge_faces.get(id).is_some_and(|fs| {
            fs.iter()
                .any(|f| model.face(*f).is_some_and(|x| x.is_curved()))
        })
    }));
    soften_seams(model, &seams);

    if !model.bookkeeping_problems().is_empty() {
        *model = before;
        return Pulled::Nothing;
    }
    if new.is_empty() {
        Pulled::Stretched
    } else {
        Pulled::Extruded { walls }
    }
}

/// The pulled face's old outline, where it now only parts two pieces of
/// one smooth curved surface (a wheel well's back pushed deeper: new
/// curved walls under the old, round the same cylinder), is a soft, smooth
/// line, as a cylinder's two halves are, so hovering or clicking one
/// piece takes the whole surface (owner, 2026-11-25: a wheel well pushed
/// deeper lit only part of itself on hover). Alt's new loop keeps its
/// outline on purpose. (The flat case, a pocket's floor pushed deeper,
/// still leaves its line between the walls: NOTES.)
fn join_left_behind(model: &mut Model, edges: &[EdgeId]) {
    let edge_faces = faces_of(model, &edges.iter().copied().collect());
    for e in edges {
        let (Some(edge), Some(fs)) = (model.edge(*e), edge_faces.get(e)) else {
            continue;
        };
        let [a, b] = fs.as_slice() else {
            continue;
        };
        let (Some(fa), Some(fb)) = (model.face(*a), model.face(*b)) else {
            continue;
        };
        if edge.soft || !fa.is_curved() || !fb.is_curved() {
            continue;
        }
        let (ea, eb) = (model.vertex(edge.a), model.vertex(edge.b));
        let smooth = [0.25, 0.5, 0.75].iter().all(|t| {
            let p = edge.curve.point(ea, eb, *t);
            fa.surface.normal_at(p).dot(fb.surface.normal_at(p)) > 1.0 - prism_math::tol::ANGLE
        });
        if smooth {
            model.set_soft(*e, true, true);
        }
    }
}

/// The lines along a curved wall's sides are soft and smooth where the
/// faces on both sides meet without a crease (two halves of a circle, a
/// rounded corner's arc and its straight neighbours).
fn soften_seams(model: &mut Model, seams: &[EdgeId]) {
    let edge_faces = faces_of(model, &seams.iter().copied().collect());
    for e in seams {
        let (Some(edge), Some(fs)) = (model.edge(*e), edge_faces.get(e)) else {
            continue;
        };
        let mid = model.vertex(edge.a).lerp(model.vertex(edge.b), 0.5);
        let normals: Vec<DVec3> = fs
            .iter()
            .filter_map(|f| model.face(*f))
            .map(|f| f.surface.normal_at(mid))
            .collect();
        if let [a, b] = normals.as_slice()
            && a.dot(*b) > 1.0 - prism_math::tol::ANGLE
        {
            model.set_soft(*e, true, true);
        }
    }
}

/// Edges that at least one face runs along.
fn edges_with_faces(model: &Model) -> BTreeSet<prism_topo::EdgeId> {
    model.faces().flat_map(|(_, f)| f.edge_ids()).collect()
}

/// [`Model::edge_faces`] for only `edges` (the faces in id order).
fn faces_of(model: &Model, edges: &BTreeSet<EdgeId>) -> BTreeMap<EdgeId, Vec<FaceId>> {
    let mut map: BTreeMap<EdgeId, Vec<FaceId>> = BTreeMap::new();
    if edges.is_empty() {
        return map;
    }
    for (id, f) in model.faces() {
        for e in f.edge_ids() {
            if edges.contains(&e) {
                map.entry(e).or_default().push(id);
            }
        }
    }
    map
}
