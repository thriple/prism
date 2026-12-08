//! Move's rotate grips (Drawing & Edit Polish part 1; owner, 2026-12-07),
//! as in SketchUp: hovering a selected group or component with Move shows
//! four plus marks on the face of its box under the cursor. Hovering one
//! shows the protractor at that face's centre, lying in the face; clicking
//! it turns the selection about the line through the box's centre, square
//! to the face, with Rotate's steps, Smart Guides and typed angle.

use prism_math::{DVec2, DVec3};
use prism_view::View;
use prism_view::overlay::{Mark, Overlay, Shape};

use super::Session;
use super::edit::EditOp;
use crate::session::MOVE;

/// A grip is under the cursor within this many points (as Scale's).
const GRIP_REACH: f64 = 9.0;
/// How far out from the face's centre the grips sit, as a share of its
/// half size.
const OUT: f64 = 0.6;
/// Opposite grips must be this many reaches apart on screen, or there is
/// no room left to grab the part itself: a small part shows none.
const ROOM: f64 = 4.0;

/// The grips on one face of the selection's box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct TurnGrips {
    /// The face's centre and outward normal.
    pub centre: DVec3,
    pub normal: DVec3,
    pub grips: [DVec3; 4],
    /// The grip under the cursor.
    pub hot: Option<usize>,
}

/// The face of box `lo`..`hi` the ray `o` + t `d` enters first: its centre,
/// outward normal and the two half sides along the face.
fn entered_face(lo: DVec3, hi: DVec3, o: DVec3, d: DVec3) -> Option<(DVec3, DVec3, [DVec3; 2])> {
    let pad = (hi - lo).max_element() * 1e-9;
    let mut best: Option<(f64, usize, f64)> = None;
    for a in 0..3 {
        if d[a].abs() < 1e-12 {
            continue;
        }
        // The side the ray comes in through.
        let (side, sign) = if d[a] > 0.0 {
            (lo[a], -1.0)
        } else {
            (hi[a], 1.0)
        };
        let t = (side - o[a]) / d[a];
        if t <= 0.0 || best.is_some_and(|b| b.0 <= t) {
            continue;
        }
        let p = o + d * t;
        let inside = (0..3)
            .filter(|&b| b != a)
            .all(|b| p[b] >= lo[b] - pad && p[b] <= hi[b] + pad);
        if inside {
            best = Some((t, a, sign));
        }
    }
    let (_, a, sign) = best?;
    let mut n = DVec3::ZERO;
    n[a] = sign;
    let mut c = (lo + hi) * 0.5;
    c[a] = if sign > 0.0 { hi[a] } else { lo[a] };
    let half: Vec<DVec3> = (0..3)
        .filter(|&b| b != a)
        .map(|b| {
            let mut v = DVec3::ZERO;
            v[b] = (hi[b] - lo[b]) * 0.5;
            v
        })
        .collect();
    // A face with no width (a flat part seen edge on) has no grips.
    if half.iter().any(|v| v.length() <= pad) {
        return None;
    }
    Some((c, n, [half[0], half[1]]))
}

impl Session {
    /// The grips under the cursor at `s`, if Move is idle over a selected
    /// group or component. Not for a part a joint or a wheel's axle turns:
    /// Rotate keeps its own axis there.
    pub(super) fn turn_grips_at(&self, view: &View, s: DVec2) -> Option<TurnGrips> {
        if self.tool != MOVE
            || self.edit.is_some()
            || self.groups.is_empty()
            || !self.selection.is_empty()
            || self.cage_active()
        {
            return None;
        }
        let none = prism_ops::Selection::default();
        if self.joint_for_edit(&none, true).is_some() || self.wheel_axle(&none).is_some() {
            return None;
        }
        let b = self.scale_boxes()?;
        let reach = GRIP_REACH * self.settings.aperture;
        let near = |g: &TurnGrips| -> Option<usize> {
            g.grips
                .iter()
                .enumerate()
                .filter_map(|(k, p)| Some((k, view.to_screen(*p)?.0.distance(s))))
                .filter(|(_, d)| *d < reach)
                .min_by(|x, y| x.1.total_cmp(&y.1))
                .map(|(k, _)| k)
        };
        // The face already shown keeps its grips while one is hovered
        // (a grip can sit just past the box's outline on screen).
        if let Some(g) = &self.turn_grips
            && let Some(k) = near(g)
        {
            return Some(TurnGrips { hot: Some(k), ..*g });
        }
        let (o, d) = view.ray(s);
        let (centre, normal, [u, w]) = entered_face(b.lo, b.hi, o, d)?;
        let mut g = TurnGrips {
            centre,
            normal,
            grips: [
                centre + u * OUT,
                centre - u * OUT,
                centre + w * OUT,
                centre - w * OUT,
            ],
            hot: None,
        };
        let apart = |i: usize, j: usize| {
            let (p, q) = (view.to_screen(g.grips[i])?, view.to_screen(g.grips[j])?);
            Some(p.0.distance(q.0))
        };
        if [apart(0, 1), apart(2, 3)]
            .iter()
            .any(|d| d.is_none_or(|d| d < ROOM * reach))
        {
            return None;
        }
        g.hot = near(&g);
        Some(g)
    }

    /// Move's hover, while idle: update the grips shown.
    pub(super) fn turn_grips_hover(&mut self, s: DVec2, view: &View) {
        let g = self.turn_grips_at(view, s);
        if g != self.turn_grips {
            self.turn_grips = g;
            self.overlay_dirty = true;
            self.dirty = true;
        }
    }

    /// A press on a grip: start the turn, its start arm through the grip.
    /// Returns false if no grip is under the cursor.
    pub(super) fn turn_grip_press(&mut self, s: DVec2) -> bool {
        let view = self.view();
        let Some(g) = self.turn_grips_at(&view, s) else {
            return false;
        };
        let Some(k) = g.hot else {
            return false;
        };
        if self.locked_selected() {
            return true;
        }
        let arm = (g.grips[k] - g.centre).normalize();
        let selection = prism_ops::Selection::default();
        let verts = selection.all_vertices(self.work_model());
        self.smart_begin_turn(&verts, g.normal);
        self.turn_grips = None;
        self.edit = Some(EditOp::Rotate {
            centre: g.centre,
            normal: g.normal,
            u0: Some(arm),
            u1: Some(arm),
            angle: 0.0,
            selection,
            verts,
            copy: self.ctrl_copy,
            pressed: Some(s),
            joint: None,
        });
        self.after_start();
        true
    }

    /// The grips, the hovered one larger.
    pub(super) fn turn_grips_overlay(&self, o: &mut Overlay) {
        let Some(g) = &self.turn_grips else { return };
        if self.tool != MOVE || self.edit.is_some() {
            return;
        }
        let fb = &self.style.feedback;
        for (k, p) in g.grips.iter().enumerate() {
            let on = g.hot == Some(k);
            o.marks.push(Mark {
                at: *p,
                shape: Shape::Cross,
                color: if on { fb.pill } else { self.style.selected },
                size: if on { 7.0 } else { 5.0 },
            });
        }
    }
}
