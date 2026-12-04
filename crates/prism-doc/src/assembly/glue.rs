//! Glue and Cut opening (brief 62 part A). A component's definition says
//! what it glues to ([`Glue`]); an instance glued to a flat face of the
//! geometry it sits in remembers that face, and, if its component cuts an
//! opening, the hole it cut there.
//!
//! The glue and the hole are kept right after every step
//! ([`Assembly::follow_glue`], run by the document after each command):
//! - a face that moved carries what is glued to it (if that did not move
//!   in the same step); a face that went unglues it;
//! - each opening is where its instance is now: the old hole is closed
//!   and the new one cut, in the same step. An erased instance's hole
//!   closes; Explode keeps it (it drops the record first).

use prism_math::{DAffine3, DMat3, DVec3, Tol};
use prism_topo::{FaceId, Model};
use serde::{Deserialize, Serialize};

use super::{Assembly, DefId, InstanceId};

pub const OPENING_OFF: &str = "The opening runs off the wall";
pub const GLUE_CURVED: &str = "Glue needs a flat face";

/// The faces a component may glue to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum GlueTo {
    Any,
    Horizontal,
    Vertical,
    Sloped,
}

impl GlueTo {
    pub const ALL: [GlueTo; 4] = [
        GlueTo::Any,
        GlueTo::Horizontal,
        GlueTo::Vertical,
        GlueTo::Sloped,
    ];

    pub fn label(self) -> &'static str {
        match self {
            GlueTo::Any => "Any face",
            GlueTo::Horizontal => "Horizontal faces",
            GlueTo::Vertical => "Vertical faces",
            GlueTo::Sloped => "Sloped faces",
        }
    }

    /// Whether a face with (unit) normal `n` is one of these.
    pub fn accepts(self, n: DVec3, tol: &Tol) -> bool {
        let level = tol.parallel(n, DVec3::Z);
        let upright = tol.perpendicular(n, DVec3::Z);
        match self {
            GlueTo::Any => true,
            GlueTo::Horizontal => level,
            GlueTo::Vertical => upright,
            GlueTo::Sloped => !level && !upright,
        }
    }
}

/// What a component glues to, and whether it cuts an opening in the face.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Glue {
    pub to: GlueTo,
    pub cut: bool,
}

/// An opening an instance cut: in which definition's geometry, and its
/// outline there.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Opening {
    pub def: DefId,
    pub points: Vec<DVec3>,
}

/// The step that takes a flat face from where it was to where it is: from
/// two of its corners that stayed its corners, or, failing that, along its
/// normal. None if it did not move (or no rigid step fits).
fn face_motion(before: &Model, fb: FaceId, after: &Model, fa: FaceId) -> Option<DAffine3> {
    let tol = after.tol();
    let (b, a) = (before.face(fb)?, after.face(fa)?);
    let (pb, pa) = (*b.plane()?, *a.plane()?);
    let same: Vec<_> = b
        .outer
        .iter()
        .filter(|v| a.outer.contains(v) && after.has_vertex(**v))
        .copied()
        .collect();
    let moved = same
        .iter()
        .any(|v| !tol.same_point(before.vertex(*v), after.vertex(*v)));
    if same.len() >= 2 {
        if !moved {
            return None;
        }
        let v0 = same[0];
        let v1 = *same
            .iter()
            .find(|v| !tol.same_point(before.vertex(**v), before.vertex(v0)))?;
        let frame = |m: &Model, n: DVec3| -> DAffine3 {
            let o = m.vertex(v0);
            let x = (m.vertex(v1) - o).normalize();
            let y = n.cross(x);
            DAffine3::from_mat3_translation(DMat3::from_cols(x, y, n), o)
        };
        return Some(frame(after, pa.normal) * frame(before, pb.normal).inverse());
    }
    if pb.normal.dot(pa.normal) > 0.0 && tol.parallel(pb.normal, pa.normal) {
        let by = pb.normal * pb.distance(pa.origin);
        return (by.length() >= tol.dist).then(|| DAffine3::from_translation(by));
    }
    None
}

impl Assembly {
    /// Which definition holds instance `i`.
    pub fn parent_of(&self, i: InstanceId) -> Option<DefId> {
        self.find_instance(i).map(|(d, _)| d)
    }

    /// The face `i` is glued to (in the geometry it sits in), if any.
    pub fn glued_to(&self, i: InstanceId) -> Option<FaceId> {
        self.glued.get(&i).map(|(_, f)| *f)
    }

    /// Every glued instance and its face (for files).
    pub fn glued(&self) -> impl Iterator<Item = (InstanceId, FaceId)> + '_ {
        self.glued.iter().map(|(i, (_, f))| (*i, *f))
    }

    /// The opening `i` cut, if any (for files and tests).
    pub fn opening(&self, i: InstanceId) -> Option<&Opening> {
        self.openings.get(&i)
    }

    /// Set what is glued and the openings cut (a file): entries for
    /// instances that do not exist are dropped.
    pub fn with_glue(
        mut self,
        glued: impl IntoIterator<Item = (InstanceId, FaceId)>,
        openings: impl IntoIterator<Item = (InstanceId, Vec<DVec3>)>,
    ) -> Assembly {
        for (i, f) in glued {
            if let Some(d) = self.parent_of(i) {
                self.glued.insert(i, (d, f));
            }
        }
        for (i, points) in openings {
            if let Some(def) = self.parent_of(i) {
                self.openings.insert(i, Opening { def, points });
            }
        }
        self
    }

    /// Place `i` (in `ctx`) at `at` and glue it to `face`, or unglue it.
    pub fn glue(&mut self, ctx: DefId, i: InstanceId, face: Option<FaceId>, at: DAffine3) {
        let Some(d) = self.def_mut_live(ctx) else {
            return;
        };
        let Some(inst) = d.instances.get_mut(&i) else {
            return;
        };
        inst.transform = at;
        match face {
            Some(f) => {
                self.glued.insert(i, (ctx, f));
            }
            None => {
                self.glued.remove(&i);
            }
        }
    }

    /// What a component glues to (None: nothing).
    pub fn set_glue(&mut self, def: DefId, glue: Option<Glue>) {
        let is_component = self.def(def).is_some_and(|d| d.is_component());
        if !is_component {
            return;
        }
        if let Some(d) = self.def_mut_live(def) {
            d.glue = glue;
        }
    }

    /// The opening outline instance `i` would cut now, in the coordinates
    /// of the geometry it sits in, and the face it is glued to.
    pub fn wanted_opening(&self, i: InstanceId) -> Option<(DefId, FaceId, Vec<DVec3>)> {
        let (d, f) = *self.glued.get(&i)?;
        let (parent, inst) = self.find_instance(i)?;
        if parent != d {
            return None;
        }
        let def = self.def(inst.def)?;
        if !def.glue.is_some_and(|g| g.cut) {
            return None;
        }
        let pts = prism_ops::opening::outline(&def.model)?;
        Some((
            d,
            f,
            pts.into_iter()
                .map(|p| inst.transform.transform_point3(p))
                .collect(),
        ))
    }

    /// Whether instance `i`, placed at `at` in `ctx`, would cut an
    /// opening that fits `face` (true when it cuts none).
    pub fn opening_fits(&self, ctx: DefId, i: InstanceId, face: FaceId, at: &DAffine3) -> bool {
        let Some((_, inst)) = self.find_instance(i) else {
            return true;
        };
        let Some(def) = self.def(inst.def) else {
            return true;
        };
        if !def.glue.is_some_and(|g| g.cut) {
            return true;
        }
        let Some(pts) = prism_ops::opening::outline(&def.model) else {
            return true;
        };
        let pts: Vec<DVec3> = pts.into_iter().map(|p| at.transform_point3(p)).collect();
        let own = self
            .openings
            .get(&i)
            .filter(|o| o.def == ctx)
            .map(|o| o.points.clone());
        self.def(ctx)
            .is_some_and(|d| prism_ops::opening::fits(&d.model, face, &pts, own.as_deref()))
    }

    /// A copy `id` (in `ctx`) of glued instance `from` glues too when it
    /// still lies flat in its original's face plane, on a face of that
    /// plane its opening fits (Groups & Components 2). The opening itself
    /// is cut by [`Self::follow_glue`] after the step.
    pub(super) fn glue_copy(&mut self, ctx: DefId, from: InstanceId, id: InstanceId) {
        let Some((d, f)) = self.glued.get(&from).copied() else {
            return;
        };
        let Some(face) = self.copy_host(ctx, d, f, id) else {
            return;
        };
        self.glued.insert(id, (ctx, face));
    }

    fn copy_host(&self, ctx: DefId, d: DefId, f: FaceId, id: InstanceId) -> Option<FaceId> {
        if d != ctx {
            return None;
        }
        let here = self.def(ctx)?;
        let inst = here.instances.get(&id)?;
        let def = self.def(inst.def)?;
        let glue = def.glue?;
        let model = &here.model;
        let tol = model.tol();
        let plane = *model.face(f)?.plane()?;
        let blue = inst.transform.matrix3.z_axis.normalize_or_zero();
        let flat = blue.dot(plane.normal) > 0.0 && tol.parallel(blue, plane.normal);
        if !flat || plane.distance(inst.transform.translation).abs() > tol.dist {
            return None;
        }
        let outline = glue
            .cut
            .then(|| prism_ops::opening::outline(&def.model))
            .flatten()
            .map(|pts| {
                pts.into_iter()
                    .map(|p| inst.transform.transform_point3(p))
                    .collect::<Vec<_>>()
            });
        let at = match &outline {
            Some(pts) => pts.iter().fold(DVec3::ZERO, |s, p| s + *p) / pts.len() as f64,
            None => inst.transform.translation,
        };
        let face = prism_ops::face_at(model, at)?;
        let same_plane = model.face(face)?.plane().is_some_and(|p| {
            p.normal.dot(plane.normal) > 0.0
                && tol.parallel(p.normal, plane.normal)
                && plane.distance(p.origin).abs() <= tol.dist
        });
        if !same_plane {
            return None;
        }
        match &outline {
            Some(pts) => prism_ops::opening::fits(model, face, pts, None).then_some(face),
            None => Some(face),
        }
    }

    /// Explode or Make Group moved instance `i` from `from` into `ctx`,
    /// placed by `t`: its glue and opening go with it, onto the face of
    /// `ctx` that now holds its hole (or lies under it). Unglued when no
    /// such face is found (its wall stayed behind).
    pub(super) fn carry_glue(&mut self, i: InstanceId, from: DefId, ctx: DefId, t: &DAffine3) {
        let Some((d, _)) = self.glued.get(&i).copied() else {
            return;
        };
        if d != from {
            return;
        }
        let opening = self
            .openings
            .get(&i)
            .filter(|o| o.def == from)
            .map(|o| Opening {
                def: ctx,
                points: o.points.iter().map(|p| t.transform_point3(*p)).collect(),
            });
        let Some(here) = self.def(ctx) else {
            return;
        };
        let face = match &opening {
            Some(o) => prism_ops::opening::host_of(&here.model, &o.points).map(|(f, _)| f),
            None => here
                .instances
                .get(&i)
                .and_then(|x| prism_ops::face_at(&here.model, x.transform.translation)),
        };
        match face {
            Some(f) => {
                self.glued.insert(i, (ctx, f));
                if let Some(o) = opening {
                    self.openings.insert(i, o);
                }
            }
            // Unglued; its old opening record stays so the hole left
            // behind is closed after the step.
            None => {
                self.glued.remove(&i);
            }
        }
    }

    /// Whether instance `i` (in `d`) lies flat on face `f`'s plane: its
    /// blue axis along the face's normal and its origin in the plane.
    fn lies_on(&self, i: InstanceId, d: DefId, f: FaceId) -> bool {
        let Some(here) = self.def(d) else {
            return false;
        };
        let (Some(inst), Some(p)) = (
            here.instances.get(&i),
            here.model.face(f).and_then(|x| x.plane()),
        ) else {
            return false;
        };
        let tol = here.model.tol();
        let blue = inst.transform.matrix3.z_axis.normalize_or_zero();
        blue.dot(p.normal) > 0.0
            && tol.parallel(blue, p.normal)
            && p.distance(inst.transform.translation).abs() <= tol.dist
    }

    /// Drop instance `i`'s glue and opening record, keeping the hole (for
    /// Explode).
    pub(super) fn forget_glue(&mut self, i: InstanceId) {
        self.glued.remove(&i);
        self.openings.remove(&i);
    }

    /// Keep glue and openings right after a step (see the module notes).
    pub fn follow_glue(&mut self, before: &Assembly) {
        if self.glued.is_empty() && self.openings.is_empty() {
            return;
        }
        // 1. The glue: faces that went or moved.
        let glued: Vec<(InstanceId, DefId, FaceId)> =
            self.glued.iter().map(|(i, (d, f))| (*i, *d, *f)).collect();
        for (i, d, f) in glued {
            let here = self.find_instance(i);
            let glues = here
                .and_then(|(_, inst)| self.def(inst.def))
                .is_some_and(|x| x.glue.is_some());
            let Some((parent, inst)) = here.filter(|(p, _)| *p == d && glues) else {
                self.glued.remove(&i);
                continue;
            };
            let Some(model) = self.def(parent).map(|x| &x.model) else {
                self.glued.remove(&i);
                continue;
            };
            let old_plane = before
                .def(d)
                .and_then(|x| x.model.face(f))
                .and_then(|x| x.plane().copied());
            let now = if model.face(f).is_some_and(|x| x.plane().is_some()) {
                Some(f)
            } else {
                // The face that took its place: the one holding the hole,
                // or the one under the instance's origin, in the same plane.
                let found = match self.openings.get(&i) {
                    Some(o) => prism_ops::opening::host_of(model, &o.points).map(|(f, _)| f),
                    None => prism_ops::face_at(model, inst.transform.translation),
                };
                let tol = model.tol();
                found.filter(|nf| {
                    let p = model.face(*nf).and_then(|x| x.plane());
                    match (p, old_plane) {
                        (Some(p), Some(o)) => {
                            p.normal.dot(o.normal) > 0.0 && tol.parallel(p.normal, o.normal)
                        }
                        // The face's id was already stale before this step:
                        // the flat face holding its hole will do.
                        (Some(_), None) => self.openings.contains_key(&i),
                        _ => false,
                    }
                })
            };
            let Some(nf) = now else {
                self.glued.remove(&i);
                continue;
            };
            self.glued.insert(i, (d, nf));
            // The face moved and the instance did not: it goes along.
            let still = before
                .find_instance(i)
                .is_some_and(|(p, b)| p == d && b.transform == inst.transform);
            let motion = still
                .then(|| {
                    let bm = &before.def(d)?.model;
                    let model = &self.def(d)?.model;
                    // The face before: the same id, or (after a cut gave
                    // it a new one) the one that held the hole.
                    let fb = if bm.face(f).is_some() {
                        f
                    } else {
                        let o = before.openings.get(&i)?;
                        prism_ops::opening::host_of(bm, &o.points)?.0
                    };
                    face_motion(bm, fb, model, nf)
                })
                .flatten();
            if let Some(t) = motion {
                if let Some(x) = self.def_mut_live(d).and_then(|x| x.instances.get_mut(&i)) {
                    x.transform = t * x.transform;
                }
                if let Some(o) = self.openings.get_mut(&i) {
                    for p in &mut o.points {
                        *p = t.transform_point3(*p);
                    }
                }
            }
            // Turned or moved off its face's plane: no longer glued (its
            // opening closes below). A turn in the plane keeps it.
            if !self.lies_on(i, d, nf) {
                self.glued.remove(&i);
            }
        }
        // 2. The openings: each where its instance is now.
        let ids: std::collections::BTreeSet<InstanceId> = self
            .openings
            .keys()
            .chain(self.glued.keys())
            .copied()
            .collect();
        for i in ids {
            let want = self.wanted_opening(i);
            let have = self.openings.get(&i).cloned();
            if let (Some((d, _, w)), Some(h)) = (&want, &have) {
                let tol = self.tol;
                let same = *d == h.def
                    && w.len() == h.points.len()
                    && w.iter().zip(&h.points).all(|(a, b)| tol.same_point(*a, *b));
                let cut = self
                    .def(*d)
                    .is_some_and(|x| prism_ops::opening::host_of(&x.model, w).is_some());
                if same && cut {
                    continue;
                }
            }
            if let Some(h) = have {
                if let Some(x) = self.def_mut_live(h.def) {
                    x.edit_direct(None, |m| {
                        prism_ops::opening::close(m, &h.points);
                    });
                }
                self.openings.remove(&i);
            }
            let Some((d, face, pts)) = want else {
                continue;
            };
            let Some(model) = self.def(d).map(|x| &x.model) else {
                continue;
            };
            // Closing the old hole may have changed the face's id.
            let face = if model.face(face).is_some() {
                Some(face)
            } else {
                let c = pts.iter().fold(DVec3::ZERO, |s, p| s + *p) / pts.len() as f64;
                prism_ops::face_at(model, c)
            };
            let Some(face) = face.filter(|f| prism_ops::opening::fits(model, *f, &pts, None))
            else {
                continue;
            };
            let mut host = None;
            if let Some(x) = self.def_mut_live(d) {
                let mut m = x.model.clone();
                host = prism_ops::opening::cut(&mut m, face, &pts);
                if host.is_some() {
                    x.edit_direct(None, |w| *w = m.clone());
                }
            }
            if let Some(h) = host {
                // Others glued to the face the cut renumbered follow it.
                if h != face {
                    for (gd, gf) in self.glued.values_mut() {
                        if *gd == d && *gf == face {
                            *gf = h;
                        }
                    }
                }
                self.glued.insert(i, (d, h));
                self.openings.insert(
                    i,
                    Opening {
                        def: d,
                        points: pts,
                    },
                );
            }
        }
    }
}
