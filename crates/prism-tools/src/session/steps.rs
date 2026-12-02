//! Freehand input rounds to a step that follows the zoom (DECISIONS #51,
//! brief 59 Part A): far away, a point lands on whole feet; close up, on
//! tenths of a millimetre. Snaps to geometry and typed values stay exact.

use prism_infer::{Inference, Kind};
use prism_math::DVec3;
use prism_view::View;

use super::Session;
use crate::units::{nice_step, round_to};

/// Whether a point is freehand: on a face, plane or the ground, or in the
/// air, with nothing exact snapped to.
pub(super) fn freehand(i: &Inference) -> bool {
    matches!(
        i.kind,
        Kind::OnFace | Kind::OnPlane | Kind::OnGround | Kind::Free
    ) && i.label != "On Grid"
}

impl Session {
    /// The step a freehand length at `p` rounds to.
    pub(super) fn step_at(&self, view: &View, p: DVec3) -> Option<f64> {
        let (_, depth) = view.to_screen(p)?;
        Some(nice_step(view.units_per_px(depth), self.step_units()?))
    }

    /// Turn the rounding of freehand input off or on (tests about other
    /// things place exact points by clicking).
    pub fn set_view_steps(&mut self, on: bool) {
        self.view_steps = on;
    }

    /// The units steps are counted in, or None where input is not rounded
    /// (a replay of a recording made before it).
    pub(super) fn step_units(&self) -> Option<prism_math::DisplayUnits> {
        self.view_steps.then_some(self.number.units)
    }

    /// Round a freehand point: its length from `start` when there is one
    /// (the direction kept, so axis locks hold), else its place in the
    /// plane it lies on. A point that would leave its face stays exact.
    pub(super) fn round_freehand(&self, i: &mut Inference, view: &View, start: Option<DVec3>) {
        // A lock along a line through the start (an axis from it) sets
        // the direction only: the length is still freehand.
        let along_start = start.is_some_and(|a| {
            i.kind == Kind::Guide
                && !i.guides.is_empty()
                && i.guides.iter().all(|g| {
                    let q = a - g.origin;
                    (q - g.dir * q.dot(g.dir) / g.dir.length_squared()).length()
                        <= self.scene.tol.dist
                })
        });
        if !freehand(i) && !along_start {
            return;
        }
        let Some(step) = self.step_at(view, i.point) else {
            return;
        };
        let p = match start {
            Some(a) => {
                let d = i.point - a;
                let len = d.length();
                if len <= self.scene.tol.dist {
                    return;
                }
                let r = round_to(len, step).max(step);
                a + d * (r / len)
            }
            None => {
                let Some((o, u, v)) = self.plane_of(i) else {
                    return;
                };
                let q = i.point - o;
                o + u * round_to(q.dot(u), step) + v * round_to(q.dot(v), step)
            }
        };
        if i.kind == Kind::OnFace && !self.on_face(view, i, p) {
            return;
        }
        i.point = p;
    }

    /// The plane a first point lies in, as an origin and two directions
    /// along it: the ground's x and y, the working plane's, or a flat
    /// face's (lined up with the world's origin).
    fn plane_of(&self, i: &Inference) -> Option<(DVec3, DVec3, DVec3)> {
        match i.kind {
            Kind::OnGround => Some((DVec3::new(0.0, 0.0, i.point.z), DVec3::X, DVec3::Y)),
            Kind::OnPlane => {
                let w = self.work_plane_ctx()?;
                let (u, v) = prism_infer::plane_frame(w.normal);
                Some((w.origin, u, v))
            }
            Kind::OnFace => {
                let n = self.scene.face(i.face?)?.flat_normal()?;
                let (u, v) = prism_infer::plane_frame(n);
                Some((n * i.point.dot(n), u, v))
            }
            _ => None,
        }
    }

    /// Whether `p` is still on the face `i` landed on: the face seen there
    /// is the same one, and `p` lies in its plane.
    fn on_face(&self, view: &View, i: &Inference, p: DVec3) -> bool {
        let (Some(f), Some((q, _))) = (i.face, view.to_screen(p)) else {
            return false;
        };
        let tol = self.scene.tol.dist;
        let in_plane = self
            .scene
            .face(f)
            .and_then(|sf| sf.flat_normal())
            .is_some_and(|n| (p - i.point).dot(n).abs() <= tol);
        let (o, d) = view.ray(q);
        in_plane && self.scene.ray_face(o, d).is_some_and(|(g, _)| g == f)
    }
}
