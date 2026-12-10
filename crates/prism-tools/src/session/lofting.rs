//! The Loft tool (brief 34): pick sides by hand, then fill the ring they
//! close or loft through them.
//!
//! - A click on an edge picks the whole side: the edges that run on from
//!   it without a turn sharper than the window's threshold. A click on an
//!   edge that joins the side being picked adds it (and its run). Alt+click
//!   takes the one edge alone, whatever the threshold (owner, Session 10).
//!   Shift adds or removes one edge. Next Side (or Enter) finishes the side.
//! - Sides that close a ring fill it, in whatever order they were picked;
//!   sides that stand apart are lofted through, in the order picked. While
//!   they are valid the surface shows as a preview; Loft (or Enter) makes
//!   it, one command. Enter makes a ring as soon as it closes, even while
//!   its last side is being picked.
//! - Sides that almost close a ring: a tip says where it is open and the
//!   edges that would close it are highlighted; a click takes them (on the
//!   side being picked if they join it, else as a side).
//! - Curves selected when the tool starts become its sides (owner,
//!   2026-12-03), split and ordered as `loft_from_selection` says.
//! - Esc steps back one side; with none, it leaves the tool.
//! - Right after a loft, the presets (style, tension, rows) change it.
//!   Style and tension only shape a loft through three or more sections,
//!   so they are greyed for a ring or two sections (brief 66).
//! - The other styles show as faint dashed ghosts over the preview, and
//!   over the last loft while a preset can change it.

use std::collections::BTreeSet;

use prism_doc::Command;
use prism_geom::NurbsSurface;
use prism_math::{DVec2, DVec3};
use prism_ops::sides::{self, End, EndArrow, EndKind, Guide, Preset, Shape, Side, Steer, Style};
use prism_topo::EdgeId;
use prism_view::overlay::{Label, Line, Overlay};
use prism_view::{Hit, View};
use serde::{Deserialize, Serialize};

use super::{Event, Input, Response, SELECT, Session};

pub const LOFT: &str = "tool.loft";

const HOW: &str = "Click an edge to pick a side, then edges that join it to add them · Alt+click takes one edge alone · Shift adds or removes one edge · Enter or Next Side when the side is done · Esc steps back";
const READY: &str = "Enter or Loft makes it · click an edge to pick another side";
const AFTER: &str = "Drag the surface (or an orange dot) to pull it into shape · Shift-click a pull's dot to take it out · drag a blue dot to move a section's start · drag an arrow's tip to set its weight · click an edge to start another";
const TAKEN: &str =
    "That edge is already in a side. Esc steps back, or remove the side in the window.";

/// Lines across each way in a preview surface.
const PREVIEW_LINES: usize = 6;
/// Points along each preview line.
const PREVIEW_STEPS: usize = 24;

/// A change from the Loft window (recorded as `Input::Loft`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum LoftOp {
    /// Finish the side being picked.
    NextSide,
    /// Make the surface.
    Make,
    /// Take side `i` out (counting from 0, in the order picked).
    Remove(usize),
    /// The sharpest turn a side runs on through, in degrees.
    Turn(f64),
    /// Straight between sections (else smooth): from recordings made
    /// before the styles.
    Straight(bool),
    /// How the loft runs between sections.
    Style(Style),
    /// Tension, 0 to 100.
    Tension(u8),
    /// Show the other styles as ghosts.
    Ghosts(bool),
    /// Back from the last section to the first (brief 66 part 4).
    Closed(bool),
    /// How end `end` (0 the first section, 1 the last) is held.
    End { end: usize, kind: EndKind },
    /// End `end`'s weight, in tenths.
    EndWeight { end: usize, weight: u8 },
    /// How a fill leaves the faces beside its sides, and how strongly.
    Sides(End),
    /// Where closed section `section` starts, as a share of the way round
    /// its curve (brief 66 part 3).
    Start { section: usize, at: f64 },
    /// The last loft pulled at a spot (brief 66 part 3).
    Pull(Guide),
    /// Pull `index` of the last loft moved on by `by`.
    MovePull { index: usize, by: DVec3 },
    /// Pull `index` taken out.
    RemovePull(usize),
    /// Take out the pulls.
    ClearPulls,
    /// Rows of faces.
    Rows(usize),
    /// The last side picked steers the loft: a rail or a spine (brief 66
    /// part 5).
    Steer(Steer),
    /// Close the open flat ends of a loft through closed sections.
    Caps(bool),
}

/// What the Loft window shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LoftPanel {
    /// Each finished side: how many edges it has.
    pub sides: Vec<usize>,
    /// Edges in the side being picked.
    pub current: usize,
    pub turn_deg: f64,
    pub style: Style,
    pub tension: u8,
    /// Style and tension change the loft (three or more sections).
    pub style_applies: bool,
    pub ghosts: bool,
    /// Back from the last section to the first.
    pub closed: bool,
    /// What the last side picked is: a rail, a spine, or a section.
    pub steer: Steer,
    /// Open flat ends closed by faces.
    pub caps: bool,
    pub ends: [End; 2],
    /// The ends shape the loft: through sections, two of them or in a
    /// smooth style.
    pub ends_apply: bool,
    /// How a fill leaves the faces beside its sides.
    pub fill_sides: End,
    /// Those shape it: a fill of one patch.
    pub fill_sides_apply: bool,
    /// Spots the last loft was pulled at.
    pub pulls: usize,
    pub rows: usize,
    pub can_next: bool,
    pub can_make: bool,
    /// What the sides make now ("Fill a ring of 3 sides", ...).
    pub makes: Option<String>,
    /// Whether a preset changes the last loft.
    pub changes_last: bool,
    /// Where the ring is open, or why the sides make nothing.
    pub tip: Option<String>,
    pub how: &'static str,
}

/// What the sides make, worked out.
#[derive(Default)]
struct Found {
    /// The sides in the order they make it (round the ring).
    ordered: Vec<Vec<EdgeId>>,
    /// They close a ring of three or more.
    ring: bool,
    /// How many sections they loft through (0 for a ring).
    sections: usize,
    closing: Vec<EdgeId>,
    tip: Option<&'static str>,
    makes: Option<String>,
    preview: Vec<NurbsSurface>,
    /// The edges of the faces it would make (the rows show).
    cuts: Vec<Vec<DVec3>>,
}

/// The tool's state while sides are picked.
#[derive(Clone, Debug, Default)]
pub(super) struct Lofting {
    sides: Vec<Vec<EdgeId>>,
    current: Vec<EdgeId>,
    /// The edge the current side was picked from (a new threshold picks
    /// again from it); None once Shift has changed it.
    from: Option<EdgeId>,
    /// The edges that would close an almost-closed ring.
    closing: Vec<EdgeId>,
    tip: Option<&'static str>,
    makes: Option<String>,
    valid: bool,
    ordered: Vec<Vec<EdgeId>>,
    ring: bool,
    sections: usize,
    preview: Vec<NurbsSurface>,
    cuts: Vec<Vec<DVec3>>,
    /// The other styles' surfaces, drawn faintly.
    ghosts: Vec<NurbsSurface>,
    /// The held ends' arrows.
    arrows: Vec<EndArrow>,
    /// An arrow's tip being dragged.
    drag: Option<ArrowDrag>,
    /// Each closed section's start dot: the section and where it is.
    dots: Vec<(usize, DVec3)>,
    /// A start dot being dragged.
    start_drag: Option<StartDrag>,
    /// The loft being pulled at a spot.
    pull: Option<PullDrag>,
    /// The last loft's handles to pull it by: each pull made (its index
    /// and where it is now), and spots it can be pulled at.
    pulls: Vec<(usize, DVec3)>,
    spots: Vec<(usize, f64, f64, DVec3)>,
}

/// Each pull made (its index and where it is now), and spots a loft can
/// be pulled at (shares along and across, and the point).
type PullHandles = (Vec<(usize, DVec3)>, Vec<(usize, f64, f64, DVec3)>);

/// A spot on the last loft being dragged.
#[derive(Clone, Copy, Debug)]
struct PullDrag {
    at: DVec3,
    /// The spot: its patch, and shares of the way along and across it.
    patch: usize,
    u: f64,
    v: f64,
    /// Square to the view where it was grabbed: the drag moves in the
    /// plane through the spot.
    normal: DVec3,
    by: DVec3,
    /// The pull being moved again, if it is one already made.
    index: Option<usize>,
}

/// A section's start dot being dragged round it.
#[derive(Clone, Debug)]
struct StartDrag {
    section: usize,
    curve: prism_geom::Nurbs,
    at: f64,
}

/// Points tried round a section for a dragged start dot.
const START_STEPS: usize = 360;

/// An end arrow's tip being dragged to set its weight.
#[derive(Clone, Copy, Debug)]
struct ArrowDrag {
    end: usize,
    at: DVec3,
    /// Along the arrow.
    unit: DVec3,
    /// How far the tip moves for a tenth of weight.
    per_tenth: f64,
    weight: u8,
}

/// How much of an end's derivative its arrow shows.
const ARROW_SHOW: f64 = 0.25;

impl Lofting {
    fn all(&self) -> Vec<Vec<EdgeId>> {
        let mut out = self.sides.clone();
        if !self.current.is_empty() {
            out.push(self.current.clone());
        }
        out
    }

    fn used(&self) -> BTreeSet<EdgeId> {
        self.sides.iter().flatten().copied().collect()
    }

    pub(super) fn is_empty(&self) -> bool {
        self.sides.is_empty() && self.current.is_empty()
    }
}

impl Session {
    fn loft_turn_rad(&self) -> f64 {
        self.loft_turn.to_radians()
    }

    pub(super) fn loft_hover(&mut self, s: DVec2, view: &View) {
        if self.loft_drag_arrow(s, view)
            || self.loft_drag_start(s, view)
            || self.loft_drag_surface(s, view)
        {
            return;
        }
        let h = super::edit::edge_pick(&self.scene, view, s, self.settings.aperture);
        self.set_hover_pick(h);
    }

    pub(super) fn loft_press(&mut self, s: DVec2, shift: bool) {
        self.loft_notice = None;
        if self.loft_grab_arrow(s)
            || self.loft_grab_start(s)
            || self.loft_grab_pull(s, shift)
            || self.loft_grab_surface(s)
        {
            return;
        }
        let Some(e) = self.hover.and_then(|p| match p.hit {
            Hit::Edge(e) => Some(e),
            _ => None,
        }) else {
            return;
        };
        if self.lofting.is_empty() {
            // Starting again: the presets now shape the new one.
            self.loft_last = None;
            self.loft_before = None;
            self.loft_starts.clear();
            self.loft_guides.clear();
        }
        let joins = self.loft_joins(e);
        let alt = self.press_alt;
        let l = &mut self.lofting;
        if alt && !shift && !l.used().contains(&e) {
            // Alt: this edge alone, whatever the sharpest turn, added to
            // the side being picked if it joins it.
            if !joins {
                l.current.clear();
            }
            if !l.current.contains(&e) {
                l.current.push(e);
            }
            l.from = None;
        } else if l.closing.contains(&e) {
            // The edges that close the ring: on the side being picked if
            // they join it, else a side of their own.
            let c = std::mem::take(&mut l.closing);
            if joins {
                l.current.extend(c);
            } else {
                if !l.current.is_empty() {
                    let c = std::mem::take(&mut l.current);
                    l.sides.push(c);
                }
                l.sides.push(c);
            }
            l.from = None;
        } else if l.used().contains(&e) {
            self.loft_notice = Some(TAKEN);
        } else if shift {
            match l.current.iter().position(|k| *k == e) {
                Some(i) => {
                    l.current.remove(i);
                }
                None => l.current.push(e),
            }
            l.from = None;
        } else if joins {
            self.loft_extend(e);
        } else {
            self.loft_pick_from(e);
        }
        self.loft_update();
    }

    /// Starting the tool with curves selected: they become its sides
    /// (owner, 2026-12-03), split as clicks would split them (a run of
    /// selected edges that turns no sharper than the threshold is one
    /// side). Sides that stand apart are put in order the way the old
    /// Loft command guessed it: from the one furthest from the middle of
    /// them all, each next the nearest. A ring is filled whatever the order.
    pub(super) fn loft_from_selection(&mut self) {
        let mut left: BTreeSet<EdgeId> = self.selection.edges.clone();
        if left.is_empty() || !self.lofting.is_empty() {
            return;
        }
        let model = self.work_model();
        let turn = self.loft_turn_rad();
        let mut picked: Vec<Vec<EdgeId>> = Vec::new();
        while let Some(&e) = left.iter().next() {
            let run = sides::chain(model, e, turn);
            let side = match run.iter().position(|k| *k == e) {
                Some(at) => {
                    let (mut lo, mut hi) = (at, at);
                    while lo > 0 && left.contains(&run[lo - 1]) {
                        lo -= 1;
                    }
                    while hi + 1 < run.len() && left.contains(&run[hi + 1]) {
                        hi += 1;
                    }
                    run[lo..=hi].to_vec()
                }
                None => vec![e],
            };
            for k in &side {
                left.remove(k);
            }
            picked.push(side);
        }
        let middle = |side: &Vec<EdgeId>| {
            let pts: Vec<DVec3> = side
                .iter()
                .filter_map(|e| model.edge(*e))
                .flat_map(|x| [model.vertex(x.a), model.vertex(x.b)])
                .collect();
            pts.iter().sum::<DVec3>() / pts.len().max(1) as f64
        };
        let mids: Vec<DVec3> = picked.iter().map(middle).collect();
        let centre = mids.iter().sum::<DVec3>() / mids.len() as f64;
        let mut rest: Vec<usize> = (0..picked.len()).collect();
        let first = rest
            .iter()
            .copied()
            .max_by(|a, b| {
                mids[*a]
                    .distance(centre)
                    .total_cmp(&mids[*b].distance(centre))
                    .then(b.cmp(a))
            })
            .unwrap_or(0);
        rest.retain(|i| *i != first);
        let mut order = vec![first];
        while !rest.is_empty() {
            let last = mids[order[order.len() - 1]];
            let (k, _) = rest
                .iter()
                .enumerate()
                .min_by(|(_, a), (_, b)| {
                    mids[**a]
                        .distance(last)
                        .total_cmp(&mids[**b].distance(last))
                        .then(a.cmp(b))
                })
                .expect("not empty");
            order.push(rest.remove(k));
        }
        self.loft_last = None;
        self.loft_before = None;
        self.loft_starts.clear();
        self.loft_guides.clear();
        self.lofting.sides = order.into_iter().map(|i| picked[i].clone()).collect();
        self.loft_update();
    }

    /// Whether `e`, not yet picked, joins a free end of the side being
    /// picked.
    fn loft_joins(&self, e: EdgeId) -> bool {
        let model = self.work_model();
        let l = &self.lofting;
        if l.current.is_empty() || l.current.contains(&e) {
            return false;
        }
        let mut count: std::collections::BTreeMap<prism_topo::VertexId, usize> = Default::default();
        for k in &l.current {
            if let Some(x) = model.edge(*k) {
                *count.entry(x.a).or_default() += 1;
                *count.entry(x.b).or_default() += 1;
            }
        }
        model
            .edge(e)
            .is_some_and(|x| [x.a, x.b].iter().any(|v| count.get(v) == Some(&1)))
    }

    /// Add `e`, and the run from it, to the side being picked: up to edges
    /// already picked.
    fn loft_extend(&mut self, e: EdgeId) {
        let mut stop = self.lofting.used();
        stop.extend(self.lofting.current.iter().copied());
        let run = sides::chain(self.work_model(), e, self.loft_turn_rad());
        let at = run.iter().position(|k| *k == e).unwrap_or(0);
        let (mut lo, mut hi) = (at, at);
        while lo > 0 && !stop.contains(&run[lo - 1]) {
            lo -= 1;
        }
        while hi + 1 < run.len() && !stop.contains(&run[hi + 1]) {
            hi += 1;
        }
        self.lofting.current.extend_from_slice(&run[lo..=hi]);
        self.lofting.from = None;
    }

    /// The current side: the run of edges from `e`, leaving out edges
    /// already in a side.
    fn loft_pick_from(&mut self, e: EdgeId) {
        let used = self.lofting.used();
        let run = sides::chain(self.work_model(), e, self.loft_turn_rad());
        // Stop the run where it reaches a side already picked.
        let at = run.iter().position(|k| *k == e).unwrap_or(0);
        let mut lo = at;
        while lo > 0 && !used.contains(&run[lo - 1]) {
            lo -= 1;
        }
        let mut hi = at;
        while hi + 1 < run.len() && !used.contains(&run[hi + 1]) {
            hi += 1;
        }
        self.lofting.current = run[lo..=hi].to_vec();
        self.lofting.from = Some(e);
    }

    /// Work out what the sides make: the preview, the tip, the closing
    /// edges.
    pub(super) fn loft_update(&mut self) {
        // Sides whose edges went (undo) are dropped.
        let model = self.work_model();
        let keep = |s: &[EdgeId]| s.iter().all(|e| model.edge(*e).is_some());
        let sides: Vec<Vec<EdgeId>> = self
            .lofting
            .sides
            .iter()
            .filter(|s| keep(s))
            .cloned()
            .collect();
        let current: Vec<EdgeId> = self
            .lofting
            .current
            .iter()
            .copied()
            .filter(|e| model.edge(*e).is_some())
            .collect();
        self.lofting.sides = sides;
        self.lofting.current = current;
        let found = self.loft_found();
        let l = &mut self.lofting;
        l.valid = !found.preview.is_empty();
        l.makes = if l.valid { found.makes } else { None };
        l.ordered = found.ordered;
        l.ring = found.ring;
        l.sections = found.sections;
        l.preview = found.preview;
        l.cuts = found.cuts;
        l.tip = found.tip;
        l.closing = found.closing;
        self.lofting.ghosts = self.loft_ghost_surfaces();
        self.lofting.arrows = self.loft_end_arrows();
        self.lofting.dots = self.loft_start_dots();
        (self.lofting.pulls, self.lofting.spots) = self.loft_pull_handles();
        self.overlay_dirty = true;
        self.dirty = true;
    }

    /// The sides `edges` make, with the start points set for them.
    fn loft_side_list(&self, edges: &[Vec<EdgeId>]) -> Result<Vec<Side>, &'static str> {
        let model = self.loft_shown_model();
        let list = edges
            .iter()
            .map(|e| sides::side(model, e))
            .collect::<Result<Vec<Side>, _>>()?;
        Ok(sides::with_starts(list, &self.loft_starts_for(edges)))
    }

    /// The start points set for sections `edges` (each found by its
    /// lowest edge), or none.
    fn loft_starts_for(&self, edges: &[Vec<EdgeId>]) -> Vec<Option<f64>> {
        let starts: Vec<Option<f64>> = edges
            .iter()
            .map(|s| {
                s.iter()
                    .min()
                    .and_then(|e| self.loft_starts.get(e))
                    .copied()
            })
            .collect();
        if starts.iter().all(Option::is_none) {
            Vec::new()
        } else {
            starts
        }
    }

    /// The loft command for `edges`.
    fn loft_command(&self, edges: Vec<Vec<EdgeId>>, preset: Preset) -> Command {
        Command::LoftSides {
            starts: self.loft_starts_for(&edges),
            sides: edges,
            preset,
            guides: self.loft_guides.clone(),
        }
    }

    /// A press on the last loft (not on an edge) starts pulling it there.
    fn loft_grab_surface(&mut self, s: DVec2) -> bool {
        if !self.lofting.is_empty() || self.loft_last.is_none() {
            return false;
        }
        if matches!(self.hover.map(|p| p.hit), Some(Hit::Edge(_))) {
            return false;
        }
        let (o, d) = self.view().ray(s);
        let Some((f, t)) = self.scene.ray_face(o, d) else {
            return false;
        };
        if !self.loft_last_faces.contains(&f) {
            return false;
        }
        let at = o + d * t;
        let Some((list, model)) = self.loft_shown_sides() else {
            return false;
        };
        if sides::pull_spots(model, &list, self.loft_preset).is_empty() {
            return false;
        }
        // The patch nearest the spot pressed.
        let Some((patch, (u, v), range)) = self
            .loft_pulled_surfaces()
            .iter()
            .enumerate()
            .map(|(k, s)| {
                let range = s.domain();
                let uv = s.closest(at, range);
                (k, uv, range, s.eval(uv.0, uv.1).distance(at))
            })
            .min_by(|a, b| a.3.total_cmp(&b.3))
            .map(|(k, uv, range, _)| (k, uv, range))
        else {
            return false;
        };
        let [(u0, u1), (v0, v1)] = range;
        self.lofting.pull = Some(PullDrag {
            at,
            patch,
            u: (u - u0) / (u1 - u0),
            v: (v - v0) / (v1 - v0),
            normal: d,
            by: DVec3::ZERO,
            index: None,
        });
        self.overlay_dirty = true;
        true
    }

    /// The last loft's surfaces as they are now, pulls and all.
    fn loft_pulled_surfaces(&self) -> Vec<NurbsSurface> {
        let Some((list, model)) = self.loft_shown_sides() else {
            return Vec::new();
        };
        sides::surfaces_guided(model, &list, self.loft_preset, &self.loft_guides)
            .unwrap_or_default()
    }

    /// The last loft's pull handles: where each pull is now, and the spots
    /// it can be pulled at.
    fn loft_pull_handles(&self) -> PullHandles {
        if !self.lofting.is_empty() || self.loft_last.is_none() {
            return (Vec::new(), Vec::new());
        }
        let Some((list, model)) = self.loft_shown_sides() else {
            return (Vec::new(), Vec::new());
        };
        let spots = sides::pull_spots(model, &list, self.loft_preset);
        if spots.is_empty() {
            return (Vec::new(), Vec::new());
        }
        let surfaces = self.loft_pulled_surfaces();
        let at = |k: usize, u: f64, v: f64| {
            let s = surfaces.get(k)?;
            let [(u0, u1), (v0, v1)] = s.domain();
            Some(s.eval(u0 + (u1 - u0) * u, v0 + (v1 - v0) * v))
        };
        let pulls = self
            .loft_guides
            .iter()
            .enumerate()
            .filter_map(|(i, g)| Some((i, at(g.patch, g.u, g.v)?)))
            .collect();
        let spots = spots
            .into_iter()
            .filter_map(|(k, u, v)| Some((k, u, v, at(k, u, v)?)))
            .collect();
        (pulls, spots)
    }

    /// A press on a pull's dot starts moving that pull (with Shift, takes
    /// it out); on a spot's dot, starts a pull there.
    fn loft_grab_pull(&mut self, s: DVec2, shift: bool) -> bool {
        let view = self.view();
        let grab = super::features::GRAB * self.settings.aperture;
        let near = |p: DVec3| view.to_screen(p).is_some_and(|(q, _)| q.distance(s) < grab);
        let d = view.ray(s).1;
        if let Some(&(index, at)) = self.lofting.pulls.iter().find(|(_, p)| near(*p)) {
            if shift {
                self.loft_set(LoftOp::RemovePull(index));
                return true;
            }
            let Some(g) = self.loft_guides.get(index) else {
                return false;
            };
            self.lofting.pull = Some(PullDrag {
                at,
                patch: g.patch,
                u: g.u,
                v: g.v,
                normal: d,
                by: DVec3::ZERO,
                index: Some(index),
            });
        } else if let Some(&(patch, u, v, at)) =
            self.lofting.spots.iter().find(|(_, _, _, p)| near(*p))
        {
            self.lofting.pull = Some(PullDrag {
                at,
                patch,
                u,
                v,
                normal: d,
                by: DVec3::ZERO,
                index: None,
            });
        } else {
            return false;
        }
        self.overlay_dirty = true;
        true
    }

    /// Dragging a spot of the loft: it follows the cursor in the plane
    /// square to the view through it.
    fn loft_drag_surface(&mut self, s: DVec2, view: &View) -> bool {
        let Some(p) = self.lofting.pull.as_mut() else {
            return false;
        };
        let (o, d) = view.ray(s);
        let den = d.dot(p.normal);
        if den.abs() > 1e-12 {
            let t = (p.at - o).dot(p.normal) / den;
            p.by = o + d * t - p.at;
        }
        self.overlay_dirty = true;
        self.dirty = true;
        true
    }

    /// The closed sections' start dots.
    fn loft_start_dots(&self) -> Vec<(usize, DVec3)> {
        let Some((list, model)) = self.loft_shown_sides() else {
            return Vec::new();
        };
        sides::start_points(model, &list)
            .into_iter()
            .enumerate()
            .filter_map(|(i, p)| Some((i, p?)))
            .collect()
    }

    /// The edges of the sections shown (being picked, or the last loft's).
    fn loft_shown_edges(&self) -> Option<Vec<Vec<EdgeId>>> {
        let l = &self.lofting;
        if l.is_empty() {
            self.loft_last.clone()
        } else if l.valid && !l.ring {
            Some(l.ordered.clone())
        } else {
            None
        }
    }

    /// A press on a start dot starts dragging it round its section.
    fn loft_grab_start(&mut self, s: DVec2) -> bool {
        let view = self.view();
        let grab = super::features::GRAB * self.settings.aperture;
        let Some(&(section, at)) = self.lofting.dots.iter().find(|(_, p)| {
            view.to_screen(*p)
                .is_some_and(|(q, _)| q.distance(s) < grab)
        }) else {
            return false;
        };
        let Some(edges) = self.loft_shown_edges() else {
            return false;
        };
        let Some(side) = edges
            .get(section)
            .and_then(|e| sides::side(self.loft_shown_model(), e).ok())
        else {
            return false;
        };
        let c = side.curve;
        let (lo, hi) = c.domain();
        let f = (c.closest(at, lo, hi) - lo) / (hi - lo);
        self.lofting.start_drag = Some(StartDrag {
            section,
            curve: c,
            at: f,
        });
        self.overlay_dirty = true;
        true
    }

    /// Dragging a start dot: it goes to the point of its section nearest
    /// the cursor on screen.
    fn loft_drag_start(&mut self, s: DVec2, view: &View) -> bool {
        let Some(d) = self.lofting.start_drag.as_mut() else {
            return false;
        };
        let (lo, hi) = d.curve.domain();
        let best = (0..START_STEPS)
            .filter_map(|k| {
                let f = k as f64 / START_STEPS as f64;
                let (q, _) = view.to_screen(d.curve.eval(lo + (hi - lo) * f))?;
                Some((q.distance(s), f))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, f)) = best {
            d.at = f;
        }
        self.overlay_dirty = true;
        self.dirty = true;
        true
    }

    /// Make the last loft again in place (one undo step), as it is now
    /// set; if that is refused, keep it as it was and say why.
    fn loft_remake(&mut self) {
        let Some(last) = self.loft_last.clone() else {
            return;
        };
        if !self.lofting.is_empty() {
            return;
        }
        if self.doc.undo() {
            self.model_changed();
        }
        let c = self.loft_command(last, self.loft_preset);
        match c.refusal(self.work_model()) {
            None => {
                let before = self.face_ids();
                self.loft_before = Some(self.work_model().clone());
                self.run(c);
                self.loft_last_faces = self.new_faces(&before);
            }
            Some(why) => {
                if self.doc.redo() {
                    self.model_changed();
                }
                self.loft_notice = Some(why);
            }
        }
    }

    /// The sides the ghosts and arrows are for: those being picked when
    /// they loft through sections, else the last loft's (with the faces it
    /// made, to leave out).
    fn loft_shown_sides(&self) -> Option<(Vec<Side>, &prism_topo::Model)> {
        let edges = self.loft_shown_edges()?;
        Some((self.loft_side_list(&edges).ok()?, self.loft_shown_model()))
    }

    /// The model the sections shown are in: for the last loft, the model
    /// before it was made (its edges may since be cut where the loft's
    /// seams meet them).
    fn loft_shown_model(&self) -> &prism_topo::Model {
        match (
            &self.loft_before,
            self.lofting.is_empty() && self.loft_last.is_some(),
        ) {
            (Some(m), true) => m,
            _ => self.work_model(),
        }
    }

    /// The arrows of the held ends, or of a fill's held sides.
    fn loft_end_arrows(&self) -> Vec<EndArrow> {
        let Some((list, model)) = self.loft_shown_sides() else {
            return Vec::new();
        };
        let mut arrows = sides::end_arrows(model, &list, self.loft_preset, &BTreeSet::new());
        arrows.extend(sides::fill_arrows(model, &list, self.loft_preset));
        arrows
    }

    /// How many sections the loft shown runs through (0 for a ring).
    fn loft_sections(&self) -> usize {
        let l = &self.lofting;
        if l.is_empty() && self.loft_last.is_some() {
            self.loft_last_sections
        } else {
            l.sections
        }
    }

    /// Whether the loft shown is a fill of one patch, which can be held
    /// to the faces beside its sides.
    fn loft_fill_sides_apply(&self) -> bool {
        let l = &self.lofting;
        let edges = if l.is_empty() {
            self.loft_last.clone()
        } else {
            l.valid.then(|| l.ordered.clone())
        };
        edges.is_some_and(|e| {
            self.loft_side_list(&e)
                .is_ok_and(|list| sides::fill_sides_apply(self.loft_shown_model(), &list))
        })
    }

    fn loft_ends_apply(&self, p: Preset) -> bool {
        let n = self.loft_sections();
        !p.closed && (n == 2 || (n > 2 && p.style.tensioned()))
    }

    /// A press on an arrow's tip starts dragging it.
    fn loft_grab_arrow(&mut self, s: DVec2) -> bool {
        let view = self.view();
        let grab = super::features::GRAB * self.settings.aperture;
        let hit = self.lofting.arrows.iter().find(|a| {
            view.to_screen(a.at + a.dir * ARROW_SHOW)
                .is_some_and(|(q, _)| q.distance(s) < grab)
        });
        let Some(a) = hit.copied() else {
            return false;
        };
        let weight = self.loft_preset.end(a.end).weight.max(1);
        self.lofting.drag = Some(ArrowDrag {
            end: a.end,
            at: a.at,
            unit: a.dir.normalize(),
            per_tenth: a.dir.length() * ARROW_SHOW / f64::from(weight),
            weight,
        });
        self.overlay_dirty = true;
        true
    }

    /// Dragging an arrow's tip: the weight follows the nearest point of
    /// the arrow's line to the cursor.
    fn loft_drag_arrow(&mut self, s: DVec2, view: &View) -> bool {
        let Some(d) = self.lofting.drag.as_mut() else {
            return false;
        };
        let (o, r) = view.ray(s);
        // The closest point of the line at + unit * t to the ray.
        let w = d.at - o;
        let b = d.unit.dot(r);
        let den = 1.0 - b * b;
        if den > 1e-9 {
            let t = (b * w.dot(r) - w.dot(d.unit)) / den;
            d.weight = (t / d.per_tenth)
                .round()
                .clamp(1.0, f64::from(sides::MAX_END_WEIGHT)) as u8;
        }
        self.overlay_dirty = true;
        self.dirty = true;
        true
    }

    /// The button let go on a dragged arrow: the weight is set.
    pub(super) fn loft_release(&mut self) {
        if let Some(p) = self.lofting.pull.take()
            && p.by.length() > 0.0
        {
            self.loft_set(match p.index {
                Some(index) => LoftOp::MovePull { index, by: p.by },
                None => LoftOp::Pull(Guide {
                    u: p.u,
                    v: p.v,
                    by: p.by,
                    patch: p.patch,
                }),
            });
        }
        if let Some(d) = self.lofting.start_drag.take() {
            self.loft_set(LoftOp::Start {
                section: d.section,
                at: d.at,
            });
        }
        if let Some(d) = self.lofting.drag.take() {
            self.loft_set(if d.end == sides::FILL_SIDES {
                LoftOp::Sides(End {
                    weight: d.weight,
                    ..self.loft_preset.sides
                })
            } else {
                LoftOp::EndWeight {
                    end: d.end,
                    weight: d.weight,
                }
            });
        }
    }

    /// The other styles' lofts through the sections being picked, or
    /// through the last loft's while a preset can change it.
    fn loft_ghost_surfaces(&self) -> Vec<NurbsSurface> {
        if !self.loft_ghosts || !self.loft_straight_applies() {
            return Vec::new();
        }
        let Some((list, model)) = self.loft_shown_sides() else {
            return Vec::new();
        };
        Style::ALL
            .into_iter()
            .filter(|s| *s != self.loft_preset.style)
            .filter_map(|style| {
                let p = Preset {
                    style,
                    ..self.loft_preset
                };
                sides::surfaces(model, &list, p).ok()?.into_iter().next()
            })
            .collect()
    }

    fn loft_found(&self) -> Found {
        let model = self.work_model();
        let mut all = self.lofting.all();
        let mut list: Vec<Side> = match all.iter().map(|e| sides::side(model, e)).collect() {
            Ok(list) => list,
            Err(why) => {
                return Found {
                    tip: Some(why),
                    ..Found::default()
                };
            }
        };
        let tol = model.tol().dist * 10.0;
        // The last side steers the loft: it is not a section (brief 66
        // part 5).
        let steer = match self.loft_preset.steer {
            Steer::None => None,
            kind => all.pop().zip(list.pop()).map(|s| (kind, s)),
        };
        // Sides picked out of order round a ring: put them in order.
        if sides::shape(&list, tol) == Shape::Mixed
            && let Some(order) = sides::ring_order(&list, tol)
        {
            list = order.iter().map(|i| list[*i].clone()).collect();
            all = order.iter().map(|i| all[*i].clone()).collect();
        }
        let list = sides::with_starts(list, &self.loft_starts_for(&all));
        let shape = sides::shape(&list, tol);
        let ring = matches!(shape, Shape::Ring { .. }) && list.len() > 2;
        let sections = if shape == Shape::Sections {
            list.len()
        } else {
            0
        };
        let mut closing = Vec::new();
        let (mut tip, makes) = match shape {
            Shape::Few => (None, None),
            Shape::Ring { .. } if steer.is_some() => (Some(sides::STEER_FILL), None),
            Shape::Ring { .. } if list.len() == 2 => (Some(sides::RING_OF_TWO), None),
            Shape::Ring { .. } => (None, Some(format!("Fill a ring of {} sides", list.len()))),
            Shape::Sections => (
                None,
                Some(match steer {
                    Some((Steer::Rail, _)) => {
                        format!("Loft through {} sections along a rail", list.len())
                    }
                    Some((Steer::Spine, _)) => {
                        format!("Loft through {} sections square to a spine", list.len())
                    }
                    _ => format!("Loft through {} sections", list.len()),
                }),
            ),
            Shape::Open { ends } => {
                closing = self.loft_closing(ends);
                let tip = if closing.is_empty() {
                    "The ring is open between the first side's start and the last side's end."
                } else {
                    "The ring is open: click the highlighted edges to close it."
                };
                (Some(tip), None)
            }
            Shape::Mixed => (Some(sides::OPEN), None),
        };
        // The steering side goes back on the end, where the loft finds it.
        let mut list = list;
        if let Some((_, (edges, side))) = steer {
            all.push(edges);
            list.push(side);
        }
        let mut preview = Vec::new();
        let mut cuts = Vec::new();
        if makes.is_some() {
            match sides::surfaces(model, &list, self.loft_preset) {
                Ok(s) => preview = s,
                Err(why) => tip = Some(why),
            }
            if let Ok((w, faces)) = sides::made(model, &list, self.loft_preset) {
                cuts = face_lines(&w, &faces);
            }
        }
        Found {
            ordered: all,
            ring,
            sections,
            closing,
            tip,
            makes,
            preview,
            cuts,
        }
    }

    /// The run of edges, not yet in a side, that joins the ring's two open
    /// ends.
    fn loft_closing(&self, ends: [DVec3; 2]) -> Vec<EdgeId> {
        let model = self.work_model();
        let used: BTreeSet<EdgeId> = self.lofting.all().into_iter().flatten().collect();
        let Some(a) = prism_ops::sticky::vertex_at(model, ends[0]) else {
            return Vec::new();
        };
        let Some(b) = prism_ops::sticky::vertex_at(model, ends[1]) else {
            return Vec::new();
        };
        // A run from an edge at one end that reaches the other: first runs
        // at the window's threshold, then any run of edges.
        for turn in [self.loft_turn_rad(), std::f64::consts::PI] {
            for (id, e) in model.edges() {
                if used.contains(&id) || !(e.has(a) || e.has(b)) {
                    continue;
                }
                let run = sides::chain(model, id, turn);
                if run.iter().any(|k| used.contains(k)) {
                    continue;
                }
                // The run's ends, trimmed to the stretch from a to b.
                if let Some(part) = between_ends(model, &run, a, b) {
                    return part;
                }
            }
        }
        // Else the shortest chain of several runs between them (broken
        // where other lines branch off), along edges in no side, through no
        // point of one, and turning no sharper than a side may.
        shortest_chain(model, &used, a, b, self.loft_turn_rad()).unwrap_or_default()
    }

    /// Finish the side being picked.
    fn loft_next(&mut self) {
        let l = &mut self.lofting;
        if l.current.is_empty() {
            return;
        }
        let c = std::mem::take(&mut l.current);
        l.sides.push(c);
        l.from = None;
        self.loft_update();
    }

    /// Make the surface: one command.
    fn loft_make(&mut self) {
        if !self.lofting.valid {
            self.loft_notice = self.lofting.tip.is_none().then_some(sides::TOO_FEW);
            return;
        }
        let all = self.lofting.ordered.clone();
        let sections = self.lofting.sections;
        let c = self.loft_command(all.clone(), self.loft_preset);
        if let Some(why) = c.refusal(self.work_model()) {
            self.loft_notice = Some(why);
            return;
        }
        let before = self.face_ids();
        let model = self.work_model().clone();
        if self.run(c) {
            self.loft_before = Some(model);
            self.lofting = Lofting::default();
            self.loft_last = Some(all);
            self.loft_last_sections = sections;
            self.loft_last_faces = self.new_faces(&before);
            self.lofting.ghosts = self.loft_ghost_surfaces();
            self.lofting.arrows = self.loft_end_arrows();
            self.lofting.dots = self.loft_start_dots();
            (self.lofting.pulls, self.lofting.spots) = self.loft_pull_handles();
            self.overlay_dirty = true;
            self.refresh();
        }
    }

    /// A preset: changes the last loft in place (one undo step) when
    /// nothing new has been picked since; else the preview.
    fn loft_set_preset(&mut self, p: Preset) {
        if p == self.loft_preset {
            return;
        }
        // A style, tension or end that changes nothing here: keep it for
        // the next.
        let old = self.loft_preset;
        let shapes = p.rows != old.rows
            || ((p.style != old.style || p.tension != old.tension) && self.loft_straight_applies())
            || ((p.ends != old.ends || p.style != old.style)
                && (self.loft_ends_apply(p) || self.loft_ends_apply(old)))
            || (p.sides != old.sides && self.loft_fill_sides_apply())
            || p.steer != old.steer
            || p.caps != old.caps;
        self.loft_preset = p;
        if !shapes {
            self.loft_update();
            self.refresh();
            return;
        }
        self.loft_remake();
        self.loft_update();
        self.refresh();
    }

    pub(super) fn loft_set(&mut self, op: LoftOp) {
        self.loft_notice = None;
        match op {
            LoftOp::NextSide => self.loft_next(),
            LoftOp::Make => self.loft_make(),
            LoftOp::Remove(i) => {
                if i < self.lofting.sides.len() {
                    self.lofting.sides.remove(i);
                    self.loft_update();
                }
            }
            LoftOp::Turn(deg) => {
                self.loft_turn = deg.clamp(1.0, 90.0);
                if let Some(e) = self.lofting.from {
                    self.loft_pick_from(e);
                    self.loft_update();
                }
            }
            LoftOp::Straight(s) => self.loft_set_preset(Preset {
                style: if s { Style::Straight } else { Style::Normal },
                ..self.loft_preset
            }),
            LoftOp::Style(style) => self.loft_set_preset(Preset {
                style,
                ..self.loft_preset
            }),
            LoftOp::Closed(closed) => self.loft_set_preset(Preset {
                closed,
                ..self.loft_preset
            }),
            LoftOp::Tension(t) => self.loft_set_preset(Preset {
                tension: t.min(100),
                ..self.loft_preset
            }),
            LoftOp::End { end, kind } => {
                let mut p = self.loft_preset;
                if let Some(e) = p.ends.get_mut(end) {
                    e.kind = kind;
                }
                self.loft_set_preset(p);
            }
            LoftOp::EndWeight { end, weight } => {
                let mut p = self.loft_preset;
                if let Some(e) = p.ends.get_mut(end) {
                    e.weight = weight.clamp(1, sides::MAX_END_WEIGHT);
                }
                self.loft_set_preset(p);
            }
            LoftOp::Sides(end) => self.loft_set_preset(Preset {
                sides: End {
                    kind: end.kind,
                    weight: end.weight.clamp(1, sides::MAX_END_WEIGHT),
                },
                ..self.loft_preset
            }),
            LoftOp::Start { section, at } => {
                if let Some(key) = self
                    .loft_shown_edges()
                    .and_then(|e| e.get(section).and_then(|s| s.iter().min().copied()))
                {
                    self.loft_starts.insert(key, at.rem_euclid(1.0));
                    self.loft_remake();
                    self.loft_update();
                    self.refresh();
                }
            }
            LoftOp::Pull(g) => {
                if self.lofting.is_empty() && self.loft_last.is_some() {
                    self.loft_guides.push(g);
                    self.loft_remake();
                    self.loft_update();
                    self.refresh();
                }
            }
            LoftOp::MovePull { index, by } => {
                if self.lofting.is_empty()
                    && let Some(g) = self.loft_guides.get_mut(index)
                {
                    g.by += by;
                    self.loft_remake();
                    self.loft_update();
                    self.refresh();
                }
            }
            LoftOp::RemovePull(index) => {
                if self.lofting.is_empty() && index < self.loft_guides.len() {
                    self.loft_guides.remove(index);
                    self.loft_remake();
                    self.loft_update();
                    self.refresh();
                }
            }
            LoftOp::ClearPulls => {
                if !self.loft_guides.is_empty() {
                    self.loft_guides.clear();
                    self.loft_remake();
                    self.loft_update();
                    self.refresh();
                }
            }
            LoftOp::Ghosts(on) => {
                self.loft_ghosts = on;
                self.lofting.ghosts = self.loft_ghost_surfaces();
            }
            LoftOp::Caps(caps) => self.loft_set_preset(Preset {
                caps,
                ..self.loft_preset
            }),
            LoftOp::Steer(steer) => self.loft_set_preset(Preset {
                steer,
                ..self.loft_preset
            }),
            LoftOp::Rows(r) => self.loft_set_preset(Preset {
                rows: r.clamp(1, sides::MAX_ROWS),
                ..self.loft_preset
            }),
        }
        self.overlay_dirty = true;
        self.dirty = true;
    }

    /// A change from the Loft window, recorded like any input.
    pub fn loft_input(&mut self, op: LoftOp) {
        let t = self.time;
        self.handle(&Event {
            t,
            input: Input::Loft { op },
        });
    }

    fn face_ids(&self) -> BTreeSet<prism_topo::FaceId> {
        self.work_model().faces().map(|(id, _)| id).collect()
    }

    fn new_faces(&self, before: &BTreeSet<prism_topo::FaceId>) -> Vec<prism_topo::FaceId> {
        self.work_model()
            .faces()
            .map(|(id, _)| id)
            .filter(|id| !before.contains(id))
            .collect()
    }

    /// Whether a style or tension would change the loft: only through
    /// three or more sections (the sides picked, else the last loft).
    fn loft_straight_applies(&self) -> bool {
        let l = &self.lofting;
        if l.is_empty() && self.loft_last.is_some() {
            self.loft_last_sections > 2
        } else {
            l.is_empty() || l.sections > 2
        }
    }

    /// Enter: make the surface when the sides are done or close a ring,
    /// else finish the side being picked.
    pub(super) fn loft_enter(&mut self) -> bool {
        if self.tool != LOFT {
            return false;
        }
        let l = &self.lofting;
        if l.current.is_empty() || (l.valid && l.ring) {
            self.loft_make();
        } else {
            self.loft_next();
        }
        true
    }

    /// Esc: drop the side being picked, else the last side; with none,
    /// leave the tool. True if it was used here.
    pub(super) fn loft_escape(&mut self, resp: &mut Response) -> bool {
        if self.tool != LOFT {
            return false;
        }
        let l = &mut self.lofting;
        if !l.current.is_empty() {
            l.current.clear();
            l.from = None;
        } else if l.sides.pop().is_none() {
            self.set_tool(SELECT);
            resp.tool = Some(SELECT.to_owned());
            return true;
        }
        self.loft_update();
        self.refresh();
        true
    }

    /// Forget the sides (leaving the tool).
    pub(super) fn loft_clear(&mut self) {
        if !self.lofting.is_empty() || !self.lofting.preview.is_empty() {
            self.lofting = Lofting::default();
            self.overlay_dirty = true;
        }
        self.loft_notice = None;
    }

    /// Whether the Loft tool has sides picked.
    pub(super) fn loft_busy(&self) -> bool {
        self.tool == LOFT && !self.lofting.is_empty()
    }

    /// What the Loft window shows, while the tool is active.
    pub fn loft_panel(&self) -> Option<LoftPanel> {
        (self.tool == LOFT).then(|| {
            let l = &self.lofting;
            LoftPanel {
                sides: l.sides.iter().map(Vec::len).collect(),
                current: l.current.len(),
                turn_deg: self.loft_turn,
                style: self.loft_preset.style,
                tension: self.loft_preset.tension,
                style_applies: self.loft_straight_applies(),
                ghosts: self.loft_ghosts,
                closed: self.loft_preset.closed,
                steer: self.loft_preset.steer,
                caps: self.loft_preset.caps,
                ends: self.loft_preset.ends,
                ends_apply: self.loft_ends_apply(self.loft_preset),
                fill_sides: self.loft_preset.sides,
                fill_sides_apply: self.loft_fill_sides_apply(),
                pulls: self.loft_guides.len(),
                rows: self.loft_preset.rows,
                can_next: !l.current.is_empty(),
                can_make: l.valid,
                makes: l.makes.clone(),
                changes_last: self.loft_last.is_some() && l.is_empty(),
                tip: l.tip.map(str::to_owned),
                how: HOW,
            }
        })
    }

    /// The sides picked so far, the side being picked last (for tests and
    /// MCP).
    pub fn loft_sides(&self) -> Vec<Vec<EdgeId>> {
        self.lofting.all()
    }

    /// The edges that would close an almost-closed ring.
    pub fn loft_closing_edges(&self) -> &[EdgeId] {
        &self.lofting.closing
    }

    /// Whether the preview shows a surface.
    pub fn loft_previewing(&self) -> bool {
        !self.lofting.preview.is_empty()
    }

    pub(super) fn loft_hint(&self) -> &'static str {
        let l = &self.lofting;
        if let Some(n) = self.loft_notice.or(l.tip) {
            return n;
        }
        if l.is_empty() && self.loft_last.is_some() {
            return AFTER;
        }
        if l.valid && (l.current.is_empty() || l.ring) {
            return READY;
        }
        HOW
    }

    /// The sides in their colours and numbered, the side being picked, the
    /// closing edges, and the preview.
    pub(super) fn loft_overlay(&self, o: &mut Overlay) {
        if self.tool != LOFT {
            return;
        }
        let fb = &self.style.feedback;
        let model = self.work_model();
        let mut draw = |edges: &[EdgeId], color, dash: [f32; 2], width: f32| {
            let mut pts = Vec::new();
            for e in edges {
                let p = model.edge_points(*e);
                for w in p.windows(2) {
                    o.lines.push(Line {
                        a: w[0],
                        b: w[1],
                        color,
                        width,
                        dash,
                    });
                }
                pts.extend(p);
            }
            pts
        };
        let solid = [0.0, 0.0];
        for (i, s) in self.lofting.sides.iter().enumerate() {
            let color = fb.loft_sides[i % fb.loft_sides.len()];
            let pts = draw(s, color, solid, fb.target_width);
            if let Some(at) = pts.get(pts.len() / 2) {
                o.labels.push(Label {
                    at: *at,
                    offset: [8.0, -12.0],
                    text: format!("{}", i + 1),
                    color,
                });
            }
        }
        draw(
            &self.lofting.current,
            fb.loft_current,
            solid,
            fb.target_width,
        );
        draw(
            &self.lofting.closing,
            fb.loft_close,
            fb.guide_dash,
            fb.target_width,
        );
        // The faces it makes, rows and all; right after a loft, the faces
        // a preset would change.
        let last;
        let cuts = if self.lofting.is_empty() && self.loft_last.is_some() {
            let faces: Vec<_> = self
                .loft_last_faces
                .iter()
                .copied()
                .filter(|f| model.face(*f).is_some())
                .collect();
            last = face_lines(model, &faces);
            &last
        } else {
            &self.lofting.cuts
        };
        for pts in cuts {
            for w in pts.windows(2) {
                o.lines.push(Line {
                    a: w[0],
                    b: w[1],
                    color: fb.loft_preview,
                    width: fb.target_width,
                    dash: solid,
                });
            }
        }
        let ghost = [fb.guide_dash[0] * 0.5, fb.guide_dash[1] * 0.5];
        for s in &self.lofting.ghosts {
            surface_lines(o, s, fb.loft_ghost, fb.guide_width, ghost);
        }
        for s in &self.lofting.preview {
            surface_lines(o, s, fb.loft_preview, fb.guide_width, solid);
        }
        // A spot being pulled: where it goes.
        if let Some(p) = &self.lofting.pull {
            o.lines.push(Line {
                a: p.at,
                b: p.at + p.by,
                color: fb.loft_preview,
                width: fb.target_width,
                dash: fb.guide_dash,
            });
            o.marks.push(prism_view::overlay::Mark {
                at: p.at + p.by,
                shape: prism_view::overlay::Shape::Circle,
                color: fb.loft_preview,
                size: 4.0,
            });
        }
        // Where the last loft was pulled (orange), and spots to pull it
        // at (faint); one being moved shows where it goes, above.
        for (i, p) in &self.lofting.pulls {
            if self.lofting.pull.is_some_and(|d| d.index == Some(*i)) {
                continue;
            }
            o.marks.push(prism_view::overlay::Mark {
                at: *p,
                shape: prism_view::overlay::Shape::Circle,
                color: fb.loft_pull,
                size: 5.0,
            });
        }
        for (_, _, _, p) in &self.lofting.spots {
            o.marks.push(prism_view::overlay::Mark {
                at: *p,
                shape: prism_view::overlay::Shape::Circle,
                color: fb.loft_spot,
                size: 4.0,
            });
        }
        // The closed sections' start dots; a dragged one where it is now.
        for (i, p) in &self.lofting.dots {
            let at = match &self.lofting.start_drag {
                Some(d) if d.section == *i => {
                    let (lo, hi) = d.curve.domain();
                    d.curve.eval(lo + (hi - lo) * d.at)
                }
                _ => *p,
            };
            o.marks.push(prism_view::overlay::Mark {
                at,
                shape: prism_view::overlay::Shape::Circle,
                color: fb.loft_start,
                size: 5.0,
            });
        }
        // The held ends' arrows; a dragged one at its new weight.
        for a in &self.lofting.arrows {
            let set = f64::from(self.loft_preset.end(a.end).weight.max(1));
            let now = match self.lofting.drag {
                Some(d) if d.end == a.end => f64::from(d.weight),
                _ => set,
            };
            let shaft = a.dir * ARROW_SHOW * now / set;
            let tip = a.at + shaft;
            let side =
                shaft.cross(DVec3::Z).try_normalize().unwrap_or(DVec3::X) * shaft.length() * 0.12;
            for (p, q) in [
                (a.at, tip),
                (tip, tip - shaft * 0.2 + side),
                (tip, tip - shaft * 0.2 - side),
            ] {
                o.lines.push(Line {
                    a: p,
                    b: q,
                    color: fb.loft_end,
                    width: fb.target_width,
                    dash: solid,
                });
            }
            let kind = if a.kind == EndKind::Curvature {
                "curvature"
            } else {
                "tangent"
            };
            o.labels.push(Label {
                at: tip,
                offset: [10.0, -4.0],
                text: format!("{kind} · {:.1}", now / 10.0),
                color: fb.loft_end,
            });
        }
    }
}

/// Lines across a surface each way, for a preview.
fn surface_lines(
    o: &mut Overlay,
    s: &NurbsSurface,
    color: prism_view::style::Rgba,
    width: f32,
    dash: [f32; 2],
) {
    let [(u0, u1), (v0, v1)] = s.domain();
    for k in 0..=PREVIEW_LINES {
        let f = k as f64 / PREVIEW_LINES as f64;
        for along_u in [true, false] {
            let at = |t: f64| {
                if along_u {
                    s.eval(u0 + (u1 - u0) * t, v0 + (v1 - v0) * f)
                } else {
                    s.eval(u0 + (u1 - u0) * f, v0 + (v1 - v0) * t)
                }
            };
            for j in 0..PREVIEW_STEPS {
                o.lines.push(Line {
                    a: at(j as f64 / PREVIEW_STEPS as f64),
                    b: at((j + 1) as f64 / PREVIEW_STEPS as f64),
                    color,
                    width,
                    dash,
                });
            }
        }
    }
}

/// The edges of `faces`, as lines of points.
pub(super) fn face_lines(
    model: &prism_topo::Model,
    faces: &[prism_topo::FaceId],
) -> Vec<Vec<DVec3>> {
    let set: BTreeSet<prism_topo::FaceId> = faces.iter().copied().collect();
    model
        .edge_faces()
        .into_iter()
        .filter(|(_, fs)| fs.iter().any(|f| set.contains(f)))
        .map(|(e, _)| model.edge_points(e))
        .collect()
}

/// The stretch of `run` (edges in order, end to end) from vertex `a` to
/// vertex `b`, if both are on it.
fn between_ends(
    model: &prism_topo::Model,
    run: &[EdgeId],
    a: prism_topo::VertexId,
    b: prism_topo::VertexId,
) -> Option<Vec<EdgeId>> {
    // The vertices along the run.
    let first = model.edge(*run.first()?)?;
    let mut v = match run.get(1).and_then(|k| model.edge(*k)) {
        Some(next) if next.has(first.b) => first.a,
        Some(_) => first.b,
        None => first.a,
    };
    let mut verts = vec![v];
    for e in run {
        v = model.edge(*e)?.other(v);
        verts.push(v);
    }
    let i = verts.iter().position(|x| *x == a)?;
    let j = verts.iter().position(|x| *x == b)?;
    let (lo, hi) = (i.min(j), i.max(j));
    (lo < hi).then(|| run[lo..hi].to_vec())
}

/// The shortest chain of edges (by length) from `a` to `b`, using no edge
/// in `used`, passing through no other point of one, and turning by no
/// more than `turn` (radians) where two of its edges meet.
fn shortest_chain(
    model: &prism_topo::Model,
    used: &BTreeSet<EdgeId>,
    a: prism_topo::VertexId,
    b: prism_topo::VertexId,
    turn: f64,
) -> Option<Vec<EdgeId>> {
    use std::cmp::Reverse;
    use std::collections::{BTreeMap, BinaryHeap};
    let blocked: BTreeSet<prism_topo::VertexId> = used
        .iter()
        .filter_map(|e| model.edge(*e))
        .flat_map(|x| [x.a, x.b])
        .filter(|v| *v != a && *v != b)
        .collect();
    let mut next: BTreeMap<prism_topo::VertexId, Vec<(EdgeId, prism_topo::VertexId, f64)>> =
        BTreeMap::new();
    for (id, e) in model.edges() {
        if used.contains(&id) || blocked.contains(&e.a) || blocked.contains(&e.b) || e.a == e.b {
            continue;
        }
        let len: f64 = model
            .edge_points(id)
            .windows(2)
            .map(|w| w[0].distance(w[1]))
            .sum();
        next.entry(e.a).or_default().push((id, e.b, len));
        next.entry(e.b).or_default().push((id, e.a, len));
    }
    // Dijkstra's search; lengths are kept in whole nanometres so they order.
    let mut best: BTreeMap<prism_topo::VertexId, (u64, Option<(EdgeId, prism_topo::VertexId)>)> =
        BTreeMap::new();
    let mut heap = BinaryHeap::new();
    best.insert(a, (0, None));
    heap.push(Reverse((0u64, a)));
    while let Some(Reverse((d, v))) = heap.pop() {
        if v == b {
            break;
        }
        if best.get(&v).is_some_and(|(k, _)| *k < d) {
            continue;
        }
        // The way the chain arrives at `v`.
        let arriving = best
            .get(&v)
            .and_then(|(_, by)| *by)
            .and_then(|(e, _)| leaving(model, e, v).map(|d| -d));
        for (e, w, len) in next.get(&v).into_iter().flatten() {
            if let (Some(i), Some(o)) = (arriving, leaving(model, *e, v))
                && i.angle_between(o) > turn
            {
                continue;
            }
            let nd = d + (len * 1e9).round() as u64;
            if best.get(w).is_none_or(|(k, _)| nd < *k) {
                best.insert(*w, (nd, Some((*e, v))));
                heap.push(Reverse((nd, *w)));
            }
        }
    }
    let mut out = Vec::new();
    let mut v = b;
    while v != a {
        let (_, Some((e, from))) = best.get(&v)? else {
            return None;
        };
        out.push(*e);
        v = *from;
    }
    out.reverse();
    (!out.is_empty()).then_some(out)
}

/// The direction edge `e` leaves point `v` in.
fn leaving(model: &prism_topo::Model, e: EdgeId, v: prism_topo::VertexId) -> Option<DVec3> {
    let x = model.edge(e)?;
    let pts = model.edge_points(e);
    let n = pts.len();
    if n < 2 {
        return None;
    }
    let d = if x.a == v {
        pts[1] - pts[0]
    } else {
        pts[n - 2] - pts[n - 1]
    };
    d.try_normalize()
}
