//! Drawing detail that follows the view (brief 59 Part C, DECISIONS #54).
//!
//! Each object (the top level's own geometry, and each group or component
//! definition) is drawn with its curves cut finely enough to stay within
//! half a pixel of the exact curve at its nearest point to the eye: from 8
//! to 1,024 segments per turn, instead of a fixed 128. Only drawing
//! changes: the model, snaps (which project onto the exact curve) and
//! exports keep their own fixed fineness.
//!
//! An object's fineness is worked out when the scene is built, and again
//! once the view has been still for 150 ms; it is redrawn only if what it
//! needs changed by 2× or more. Nothing is redrawn while orbiting,
//! panning or zooming. The session reads no clock: the time comes with
//! the events (a wake-up the app sends, as for inference).

use std::collections::BTreeMap;

use prism_doc::DefId;
use prism_math::{DAffine3, DVec3};
use prism_topo::Model;
use prism_view::{Camera, View};

use super::Session;

/// How long the view stays still before detail is looked at again.
pub(super) const SETTLE: f64 = 0.15;

/// The chord drawn curves stay within, in pixels.
const PIXELS: f64 = 0.5;

/// A placed object: its definition, its box in the world and the largest
/// radius of its curves there.
pub(super) type PlacedBox = (DefId, DVec3, DVec3, f64);

/// What each definition needs, and the placed objects it was worked out
/// from.
pub(super) type Needs = (BTreeMap<DefId, usize>, Vec<PlacedBox>);

/// A definition's largest curve radius and its own box, once each.
type OwnCurves = BTreeMap<(DefId, *const Model), Option<(f64, DVec3, DVec3)>>;

/// What detail each object is drawn with, and what it is worked out from.
#[derive(Debug, Default)]
pub(super) struct Detail {
    /// On in the app; off in tests and replays, which draw at the fixed
    /// fineness (the same scene, whatever the camera).
    pub(super) on: bool,
    /// Segments per turn each object is drawn with now.
    pub(super) used: BTreeMap<DefId, usize>,
    /// Each placed object, as last built: its definition, its box in the
    /// world and the largest radius of its curves there.
    pub(super) placed: Vec<PlacedBox>,
    /// The view as last seen, and when it last changed.
    seen: Option<(Camera, f64, f64)>,
    moved_at: Option<f64>,
}

/// The largest radius among `m`'s curves (arcs, curved faces): how far a
/// drawn curve can stray from the exact one. None if it has none.
pub(super) fn largest_radius(m: &Model) -> Option<f64> {
    let mut r: Option<f64> = None;
    let mut take = |x: f64| {
        if x.is_finite() && x > 0.0 {
            r = Some(r.map_or(x, |y: f64| y.max(x)));
        }
    };
    for (_, e) in m.edges() {
        match &e.curve {
            prism_geom::Curve::Arc { radius, .. } => take(*radius),
            prism_geom::Curve::Spline(_) => {
                take(m.vertex(e.a).distance(m.vertex(e.b)) / 2.0);
            }
            prism_geom::Curve::Line => {}
        }
    }
    for (_, f) in m.faces() {
        if f.is_curved() {
            take(m.face_extent(f) / 2.0);
        }
    }
    r
}

/// `lo`–`hi` placed by `world`: the box round its eight corners.
fn placed_box(lo: DVec3, hi: DVec3, world: &DAffine3) -> (DVec3, DVec3) {
    let mut out = (DVec3::INFINITY, DVec3::NEG_INFINITY);
    for k in 0..8 {
        let c = DVec3::new(
            if k & 1 == 0 { lo.x } else { hi.x },
            if k & 2 == 0 { lo.y } else { hi.y },
            if k & 4 == 0 { lo.z } else { hi.z },
        );
        let p = world.transform_point3(c);
        out = (out.0.min(p), out.1.max(p));
    }
    out
}

/// The segments per turn an object in the box `lo`–`hi` with curves up
/// to `radius` needs, seen through `view`.
pub(super) fn needed(view: &View, lo: DVec3, hi: DVec3, radius: f64) -> usize {
    let near = view.eye.clamp(lo, hi);
    let chord = PIXELS * view.units_per_px(near.distance(view.eye));
    prism_geom::per_turn_for(chord, radius)
}

/// Whether `a` and `b` differ by 2× or more.
fn far_apart(a: usize, b: usize) -> bool {
    a.max(b) >= 2 * a.min(b)
}

impl Session {
    /// Draw each object with the detail its distance needs (the app), or
    /// always at the fixed fineness (tests and replays: the default).
    pub fn set_view_detail(&mut self, on: bool) {
        if self.detail.on != on {
            self.detail.on = on;
            self.detail.used.clear();
            self.build_scene();
            self.version += 1;
            self.dirty = true;
        }
    }

    /// The segments per turn each placed definition is drawn with (ROOT
    /// for the top level), for tests and the debug panel.
    pub fn drawn_detail(&self) -> &BTreeMap<DefId, usize> {
        &self.detail.used
    }

    /// The view the detail is worked out for, if it can be (a window with
    /// a size).
    fn detail_view(&self) -> Option<View> {
        (self.detail.on && self.size.0 > 0.0 && self.size.1 > 0.0).then(|| self.view())
    }

    /// The segments per turn to draw definition `def` with, given what it
    /// needs (`need`, None for an object with no curves): kept as it is
    /// unless that is 2× or more off. Fixed when detail is off.
    pub(super) fn detail_for(&self, def: DefId, need: Option<usize>) -> usize {
        let Some(need) = need.filter(|_| self.detail.on) else {
            return prism_geom::SEGMENTS_PER_TURN;
        };
        match self.detail.used.get(&def) {
            Some(&used) if !far_apart(used, need) => used,
            _ => need,
        }
    }

    /// What each placed object needs from here: `(def, model, world)` for
    /// each, the most of any of its instances. Records the boxes for the
    /// check once the view settles.
    pub(super) fn detail_needs(&self, objects: &[(DefId, &Model, DAffine3)]) -> Needs {
        let mut needs: BTreeMap<DefId, usize> = BTreeMap::new();
        let mut placed = Vec::new();
        let Some(view) = self.detail_view() else {
            return (needs, placed);
        };
        // Each definition's curves and box once, however many times it is
        // placed.
        let mut own: OwnCurves = BTreeMap::new();
        for (def, m, world) in objects {
            let found = *own
                .entry((*def, *m as *const Model))
                .or_insert_with(|| Some((largest_radius(m)?, m.bbox()?.0, m.bbox()?.1)));
            let Some((radius, lo, hi)) = found else {
                continue;
            };
            let scale = [
                world.matrix3.x_axis,
                world.matrix3.y_axis,
                world.matrix3.z_axis,
            ]
            .iter()
            .map(|c| c.length())
            .fold(0.0, f64::max);
            let (lo, hi) = placed_box(lo, hi, world);
            let radius = radius * scale;
            let n = needed(&view, lo, hi, radius);
            needs
                .entry(*def)
                .and_modify(|x| *x = (*x).max(n))
                .or_insert(n);
            placed.push((*def, lo, hi, radius));
        }
        (needs, placed)
    }

    /// The segments per turn the open group's own geometry (or the top
    /// level's) is drawn with: its previews are drawn the same way.
    pub(super) fn own_detail(&self) -> usize {
        let def = self
            .doc
            .assembly()
            .context_def(&self.ctx)
            .unwrap_or(prism_doc::ROOT);
        self.detail
            .used
            .get(&def)
            .copied()
            .unwrap_or(prism_geom::SEGMENTS_PER_TURN)
    }

    /// When the view must be still until before detail is looked at again
    /// (for the app's wake-up).
    pub(super) fn detail_wake(&self) -> Option<f64> {
        self.detail.moved_at.map(|t| t + SETTLE)
    }

    /// After each event: note a view that moved, and once it has been
    /// still for [`SETTLE`], redraw the objects whose detail is 2× off.
    pub(super) fn detail_after(&mut self, t: f64) {
        if !self.detail.on {
            return;
        }
        let now = (self.camera(), self.size.0, self.size.1);
        if self.detail.seen != Some(now) {
            // The first view seen (the window opening) counts as a move.
            self.detail.seen = Some(now);
            self.detail.moved_at = Some(t);
            return;
        }
        let Some(at) = self.detail.moved_at else {
            return;
        };
        if t < at + SETTLE || self.motion.is_some() {
            return;
        }
        self.detail.moved_at = None;
        let Some(view) = self.detail_view() else {
            return;
        };
        let mut needs: BTreeMap<DefId, usize> = BTreeMap::new();
        for (def, lo, hi, radius) in &self.detail.placed {
            let n = needed(&view, *lo, *hi, *radius);
            needs
                .entry(*def)
                .and_modify(|x| *x = (*x).max(n))
                .or_insert(n);
        }
        let stale = needs.iter().any(|(def, need)| {
            self.detail
                .used
                .get(def)
                .is_none_or(|used| far_apart(*used, *need))
        });
        if stale {
            self.build_scene();
            self.version += 1;
            self.highlight_dirty = true;
            self.dirty = true;
        }
    }
}
