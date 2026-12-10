//! Sides for the Loft tool (brief 34): chains of edges picked by hand,
//! what they make together (a ring to fill, or sections to loft through),
//! and the surfaces.
//!
//! - [`chain`]: the edges that run on from a picked one without a sharp
//!   turn.
//! - [`side`]: a chain of edges as one exact curve.
//! - [`shape`]: whether the sides close a ring, are separate sections, or
//!   almost close a ring (and which end is open).
//! - [`surfaces`]: the surfaces they make, for a preview; [`made`] puts
//!   them into the model.
//!
//! A ring of four sides is one Coons patch. Three, five or more are split
//! from a centre point: a curve from the centre to the middle of each
//! side, and a four-sided patch in each corner. The patches are exact
//! along the ring and smooth across the inner curves (their control rows
//! either side of an inner curve are made mirror images, in homogeneous
//! coordinates, so the surface is smooth there).

use std::collections::{BTreeMap, BTreeSet};

use prism_geom::{Curve, Nurbs, NurbsSurface, SkinEnd};
use prism_math::{DAffine3, DQuat, DVec3, newell};
use prism_topo::{EdgeId, FaceId, Model, VertexId};

use crate::loft::{DEGENERATE, middle};

/// Knots added to every curve of a split fill (0 is a side, 1 the centre).
const REFINE: [f64; 9] = [
    0.25, 0.5, 0.75, 0.875, 0.9375, 0.96875, 0.984375, 0.125, 0.375,
];

/// The default sharpest turn a side runs on through, in degrees.
pub const TURN_DEG: f64 = 30.0;
/// The most rows a preset can ask for.
pub const MAX_ROWS: usize = 8;

pub const NOT_JOINED: &str = "These edges do not join end to end in one run.";
pub const TOO_FEW: &str = "Pick two or more sides: sections to loft through, or a ring to fill.";
pub const RING_OF_TWO: &str =
    "Two sides that close a ring cannot be filled: split one so the ring has three or more sides.";
pub const OPEN: &str =
    "The sides neither close a ring nor stand apart: some touch and some do not.";
pub const CLOSED_SIDE: &str =
    "A closed curve can only be lofted through, not used as a side of a ring.";
pub const PERIODIC_PART: &str =
    "Part of a closed smooth curve cannot be a side yet; pick all of it.";

/// How a loft runs between its sections (brief 66).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Style {
    /// Smooth through every section, spaced by the gaps between them.
    #[default]
    Normal,
    /// The sections pull the surface like control points; it passes
    /// through the first and last only.
    Loose,
    /// Smooth, hugging each section more closely between them.
    Tight,
    /// Flat bands between sections.
    Straight,
    /// Smooth, spaced evenly whatever the gaps.
    Uniform,
}

impl Style {
    pub const ALL: [Style; 5] = [
        Style::Normal,
        Style::Loose,
        Style::Tight,
        Style::Straight,
        Style::Uniform,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Style::Normal => "Normal",
            Style::Loose => "Loose",
            Style::Tight => "Tight",
            Style::Straight => "Straight",
            Style::Uniform => "Uniform",
        }
    }

    /// What it does, for a tooltip.
    pub fn tip(self) -> &'static str {
        match self {
            Style::Normal => "Smooth through every section",
            Style::Loose => {
                "The sections pull the surface; it passes through the first and last only"
            }
            Style::Tight => "Smooth, hugging each section closely",
            Style::Straight => "Flat bands between sections",
            Style::Uniform => "Smooth, spaced evenly whatever the gaps between sections",
        }
    }

    /// Whether tension shapes it.
    pub fn tensioned(self) -> bool {
        matches!(self, Style::Normal | Style::Tight | Style::Uniform)
    }
}

/// What steers a loft between its sections (brief 66 part 5): the last
/// side picked, when not `None`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Steer {
    /// Nothing: the loft runs as it is fitted.
    #[default]
    None,
    /// A curve touching every section that the loft passes along: the
    /// rows between sections are carried so they meet it.
    Rail,
    /// A curve the rows between sections stand square to (a centreline).
    Spine,
}

impl Steer {
    pub const ALL: [Steer; 3] = [Steer::None, Steer::Rail, Steer::Spine];

    pub fn label(self) -> &'static str {
        match self {
            Steer::None => "None",
            Steer::Rail => "Rail",
            Steer::Spine => "Spine",
        }
    }

    pub fn tip(self) -> &'static str {
        match self {
            Steer::None => "Nothing steers the loft",
            Steer::Rail => "The last curve picked is a rail: the loft runs along it",
            Steer::Spine => {
                "The last curve picked is a spine: the loft stands square to it between sections"
            }
        }
    }
}

fn is_unsteered(s: &Steer) -> bool {
    *s == Steer::None
}

pub const STEER_FEW: &str = "Pick two sections or more, then the rail or spine last.";
pub const STEER_FILL: &str = "A rail or spine steers a loft through sections, not a fill.";
pub const STEER_STYLE: &str = "A Loose or Straight loft is not steered: pick another style.";
pub const STEER_CLOSED: &str = "A closed loft cannot be steered yet.";
pub const RAIL_OFF: &str = "The rail must touch every section.";
pub const RAIL_ORDER: &str = "The rail must run from the first section to the last, in order.";
pub const SPINE_FLAT: &str = "A row of the loft has no plane to stand square to the spine.";

/// The sections, and the side that steers them (the last picked) when
/// `preset` says one does.
pub fn steered(sides: &[Side], preset: Preset) -> (&[Side], Option<&Side>) {
    match sides.split_last() {
        Some((last, rest)) if preset.steer != Steer::None => (rest, Some(last)),
        _ => (sides, None),
    }
}

/// The tension a loft starts with (0 to 100).
pub const TENSION: u8 = 50;

/// How a loft leaves its first section or arrives at its last (brief 66
/// part 2).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum EndKind {
    /// However the loft runs.
    #[default]
    Free,
    /// Along the face the section bounds (smooth into it), or square to
    /// the section where it bounds none.
    Tangent,
    /// Tangent, and bending as the face bends there.
    Curvature,
}

impl EndKind {
    pub const ALL: [EndKind; 3] = [EndKind::Free, EndKind::Tangent, EndKind::Curvature];

    pub fn label(self) -> &'static str {
        match self {
            EndKind::Free => "Free",
            EndKind::Tangent => "Tangent",
            EndKind::Curvature => "Curvature",
        }
    }
}

/// The weight an end starts with, in tenths.
pub const END_WEIGHT: u8 = 10;
/// The most an end's weight can be, in tenths.
pub const MAX_END_WEIGHT: u8 = 30;

/// One end of a loft: how it leaves, and how strongly (in tenths: 10 is
/// 1.0, about the length of the loft).
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct End {
    pub kind: EndKind,
    pub weight: u8,
}

impl Default for End {
    fn default() -> End {
        End {
            kind: EndKind::Free,
            weight: END_WEIGHT,
        }
    }
}

/// Said for an end held on a smooth closed section.
pub const CLOSED_FEW: &str = "A closed loft needs three sections or more.";
pub const CLOSED_LOOSE: &str = "A Loose loft does not pass through its sections, so it cannot close back to the first: pick another style.";
pub const END_CLOSED: &str =
    "An end can only be held on a section with a start point; this closed curve has none yet.";

/// How the surface runs between sections, and how many rows of faces.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(from = "PresetRead")]
pub struct Preset {
    pub style: Style,
    /// How tight a smooth style is between sections, 0 to 100 (50 as
    /// fitted; more pulls toward the straight band, less bulges out).
    pub tension: u8,
    /// Rows of faces between each pair of sections, or in each patch of a
    /// fill (1 for none added).
    pub rows: usize,
    /// The first section's end and the last's.
    pub ends: [End; 2],
    /// Back from the last section to the first, smooth all round (brief
    /// 66 part 4): a ring of sections. Its ends are not held.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub closed: bool,
    /// How a fill (a ring of sides) leaves the faces beside its sides:
    /// Tangent or Curvature continues them across the edge.
    #[serde(default, skip_serializing_if = "is_free")]
    pub sides: End,
    /// The last side steers the loft (brief 66 part 5).
    #[serde(default, skip_serializing_if = "is_unsteered")]
    pub steer: Steer,
    /// Open flat ends of a loft through closed sections are closed by
    /// faces (brief 66 part 5).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub caps: bool,
}

fn is_free(e: &End) -> bool {
    *e == End::default()
}

/// A preset as read: older files say only straight or smooth.
#[derive(serde::Deserialize)]
struct PresetRead {
    #[serde(default)]
    style: Option<Style>,
    #[serde(default)]
    straight: bool,
    #[serde(default = "tension")]
    tension: u8,
    rows: usize,
    #[serde(default)]
    ends: [End; 2],
    #[serde(default)]
    closed: bool,
    #[serde(default)]
    sides: End,
    #[serde(default)]
    steer: Steer,
    #[serde(default)]
    caps: bool,
}

fn tension() -> u8 {
    TENSION
}

impl From<PresetRead> for Preset {
    fn from(r: PresetRead) -> Preset {
        let style = r.style.unwrap_or(if r.straight {
            Style::Straight
        } else {
            Style::Normal
        });
        Preset {
            style,
            tension: r.tension.min(100),
            rows: r.rows,
            ends: r.ends,
            closed: r.closed,
            sides: r.sides,
            steer: r.steer,
            caps: r.caps,
        }
    }
}

impl Preset {
    /// End `end`: 0 the first, 1 the last, [`FILL_SIDES`] a fill's sides.
    pub fn end(self, end: usize) -> End {
        self.ends.get(end).copied().unwrap_or(self.sides)
    }

    /// How far the rows halfway between sections are pulled toward the
    /// straight band (0 for none, less than 0 away from it).
    fn pull(self) -> f64 {
        let base = if self.style == Style::Tight { 0.5 } else { 0.0 };
        (base + (f64::from(self.tension) - f64::from(TENSION)) / 50.0 * 0.8).clamp(-0.8, 0.9)
    }
}

impl Default for Preset {
    fn default() -> Preset {
        Preset {
            style: Style::Normal,
            tension: TENSION,
            rows: 1,
            ends: [End::default(); 2],
            closed: false,
            sides: End::default(),
            steer: Steer::None,
            caps: false,
        }
    }
}

/// One side: its edges in order and the curve along them.
#[derive(Clone, Debug)]
pub struct Side {
    pub edges: Vec<EdgeId>,
    /// From the first edge's free end to the last's (for a closed run,
    /// round from the first vertex).
    pub curve: Nurbs,
    /// For a closed section of a loft: where it starts, as a share of the
    /// way round `curve` (0 to 1), set by hand (brief 66 part 3). None
    /// starts it beside the section before.
    pub start: Option<f64>,
}

impl Side {
    /// The curve, started where it was set to.
    fn started(&self) -> Nurbs {
        let c = &self.curve;
        let Some(f) = self.start.filter(|_| c.is_closed()) else {
            return c.clone();
        };
        let (lo, hi) = c.domain();
        let t = lo + (hi - lo) * f.clamp(0.0, 1.0);
        if c.is_periodic() {
            // A smooth closed curve starts at a control point: the nearest.
            let at = c.eval(t);
            let first = |x: &Nurbs| x.eval(x.domain().0);
            let k = (0..c.cage().len())
                .min_by(|a, b| {
                    first(&c.started_at(*a))
                        .distance(at)
                        .total_cmp(&first(&c.started_at(*b)).distance(at))
                })
                .unwrap_or(0);
            return c.started_at(k);
        }
        c.restarted(t).unwrap_or_else(|| c.clone())
    }

    pub fn ends(&self) -> (DVec3, DVec3) {
        let (a, b) = self.curve.domain();
        (self.curve.eval(a), self.curve.eval(b))
    }
}

/// The unit direction an edge leaves `v` in.
pub(crate) fn leaving(model: &Model, e: EdgeId, v: VertexId) -> Option<DVec3> {
    let x = model.edge(e)?;
    let c = x.curve_from(v);
    Some(c.start_tangent(model.vertex(v), model.vertex(x.other(v))))
}

/// Whether two edges lie on one curve: the same spline, arcs of one
/// circle, or edges drawn as one curve.
pub(crate) fn same_curve(model: &Model, a: EdgeId, b: EdgeId) -> bool {
    let (Some(x), Some(y)) = (model.edge(a), model.edge(b)) else {
        return false;
    };
    if x.curve_id.is_some() && x.curve_id == y.curve_id {
        return true;
    }
    let tol = model.tol();
    match (&x.curve, &y.curve) {
        (Curve::Spline(p), Curve::Spline(q)) => {
            std::sync::Arc::ptr_eq(&p.curve, &q.curve) || p.curve == q.curve
        }
        (
            Curve::Arc {
                centre: c1,
                axis: n1,
                radius: r1,
            },
            Curve::Arc {
                centre: c2,
                axis: n2,
                radius: r2,
            },
        ) => {
            tol.same_point(*c1, *c2)
                && (r1 - r2).abs() <= tol.dist
                && tol.parallel_over(*n1, *n2, r1.max(*r2))
        }
        _ => false,
    }
}

/// The edges joined to `start` that run on from it, end to end, while the
/// turn at each vertex is under `max_turn` radians. Where three or more
/// edges meet, only the same curve runs on. In order along the run;
/// `start` is among them.
pub fn chain(model: &Model, start: EdgeId, max_turn: f64) -> Vec<EdgeId> {
    let Some(first) = model.edge(start) else {
        return Vec::new();
    };
    let mut at: BTreeMap<VertexId, Vec<EdgeId>> = BTreeMap::new();
    for (id, e) in model.edges() {
        at.entry(e.a).or_default().push(id);
        at.entry(e.b).or_default().push(id);
    }
    let mut used: BTreeSet<EdgeId> = BTreeSet::from([start]);
    // Walk on from `v`, an end of the run.
    let walk = |from: EdgeId, v: VertexId, used: &mut BTreeSet<EdgeId>| {
        let mut out = Vec::new();
        let (mut e, mut v) = (from, v);
        // Arriving at `v` along `e`: the direction to carry on in.
        while let Some(arrive) = leaving(model, e, v).map(|d| -d) {
            // Where three or more edges meet, only the same curve runs on
            // (a line crossing a curve does not end it, and a curve does
            // not run into a box's edge it happens to touch).
            let junction = at.get(&v).map_or(0, Vec::len) > 2;
            let next = at
                .get(&v)
                .into_iter()
                .flatten()
                .filter(|k| !used.contains(k))
                .filter(|k| !junction || same_curve(model, e, **k))
                .filter_map(|k| Some((*k, leaving(model, *k, v)?)))
                .map(|(k, d)| (k, arrive.angle_between(d)))
                .filter(|(_, a)| *a < max_turn)
                .min_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
            let Some((k, _)) = next else { break };
            used.insert(k);
            out.push(k);
            let Some(x) = model.edge(k) else { break };
            v = x.other(v);
            e = k;
        }
        out
    };
    let ahead = walk(start, first.b, &mut used);
    let behind = walk(start, first.a, &mut used);
    behind
        .into_iter()
        .rev()
        .chain(std::iter::once(start))
        .chain(ahead)
        .collect()
}

/// An edge as a curve of its own, walked from `v`.
pub fn piece(model: &Model, e: EdgeId, v: VertexId) -> Result<Nurbs, &'static str> {
    let x = model.edge(e).ok_or(NOT_JOINED)?;
    let (a, b) = (model.vertex(v), model.vertex(x.other(v)));
    let c = x.curve_from(v);
    match &c {
        Curve::Line => Nurbs::line(a, b).ok_or(DEGENERATE),
        Curve::Arc { centre, axis, .. } => {
            Nurbs::arc(*centre, *axis, a, c.sweep(a, b)).ok_or(DEGENERATE)
        }
        Curve::Spline(s) => {
            if s.is_whole() {
                let whole = (*s.curve).clone();
                return Ok(if s.t0 > s.t1 { whole.reversed() } else { whole });
            }
            if s.curve.is_periodic() {
                return Err(PERIODIC_PART);
            }
            let part = s
                .curve
                .between(s.t0.min(s.t1), s.t0.max(s.t1))
                .ok_or(DEGENERATE)?;
            Ok(if s.t0 > s.t1 { part.reversed() } else { part })
        }
    }
}

/// Edges (in any order) as one side: put end to end and joined into one
/// exact curve. A closed run starts at its lowest vertex id.
pub fn side(model: &Model, edges: &[EdgeId]) -> Result<Side, &'static str> {
    let set: BTreeSet<EdgeId> = edges.iter().copied().collect();
    if set.is_empty() {
        return Err(NOT_JOINED);
    }
    let mut count: BTreeMap<VertexId, usize> = BTreeMap::new();
    for e in &set {
        let x = model.edge(*e).ok_or(NOT_JOINED)?;
        if x.a == x.b {
            // A closed curve in one edge (a circle).
            if set.len() != 1 {
                return Err(NOT_JOINED);
            }
            return Ok(Side {
                edges: vec![*e],
                curve: piece(model, *e, x.a)?,
                start: None,
            });
        }
        *count.entry(x.a).or_default() += 1;
        *count.entry(x.b).or_default() += 1;
    }
    if count.values().any(|n| *n > 2) {
        return Err(NOT_JOINED);
    }
    let ends: Vec<VertexId> = count
        .iter()
        .filter(|(_, n)| **n == 1)
        .map(|(v, _)| *v)
        .collect();
    let start = match ends.as_slice() {
        [a, _] => *a,
        [] => *count.keys().next().ok_or(NOT_JOINED)?,
        _ => return Err(NOT_JOINED),
    };
    let mut order = Vec::new();
    let mut pieces = Vec::new();
    let mut left = set.clone();
    let mut v = start;
    while !left.is_empty() {
        let e = *left
            .iter()
            .find(|e| model.edge(**e).is_some_and(|x| x.has(v)))
            .ok_or(NOT_JOINED)?;
        left.remove(&e);
        pieces.push(piece(model, e, v)?);
        order.push(e);
        v = model.edge(e).ok_or(NOT_JOINED)?.other(v);
    }
    let curve = if pieces.len() == 1 {
        pieces.remove(0)
    } else {
        Nurbs::joined(&pieces).ok_or(NOT_JOINED)?
    };
    Ok(Side {
        edges: order,
        curve,
        start: None,
    })
}

/// What the sides make.
#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    /// Fewer than two sides.
    Few,
    /// They join end to end in a ring, in the order picked: each side's
    /// end meets the next one's. `turned[i]` says side `i` runs backwards
    /// round it.
    Ring { turned: Vec<bool> },
    /// They do not touch: sections to loft through, in the order picked.
    Sections,
    /// They join in a chain that does not close: the ring's two open ends.
    Open { ends: [DVec3; 2] },
    /// Anything else.
    Mixed,
}

/// Whether the sides close a ring (in the order picked), stand apart, or
/// almost close a ring.
pub fn shape(sides: &[Side], tol: f64) -> Shape {
    if sides.len() < 2 {
        return Shape::Few;
    }
    let ends: Vec<(DVec3, DVec3)> = sides.iter().map(Side::ends).collect();
    let near = |a: DVec3, b: DVec3| a.distance(b) <= tol;
    let touch = |i: usize, j: usize| {
        let ((a0, a1), (b0, b1)) = (ends[i], ends[j]);
        near(a0, b0) || near(a0, b1) || near(a1, b0) || near(a1, b1)
    };
    let closed = sides.iter().any(|s| s.curve.is_closed());
    let any_touch = (0..sides.len()).any(|i| (i + 1..sides.len()).any(|j| touch(i, j)));
    if !any_touch {
        return Shape::Sections;
    }
    if closed {
        return Shape::Mixed;
    }
    // Walk the chain in the order picked: side 0 turned so its end meets
    // side 1.
    let n = sides.len();
    let mut turned = vec![false; n];
    let (a0, a1) = ends[0];
    let (b0, b1) = ends[1];
    if !(near(a1, b0) || near(a1, b1)) && (near(a0, b0) || near(a0, b1)) {
        turned[0] = true;
    }
    let end_of = |i: usize, t: bool| if t { ends[i].0 } else { ends[i].1 };
    let start_of = |i: usize, t: bool| if t { ends[i].1 } else { ends[i].0 };
    let mut joined = 1;
    for i in 1..n {
        let at = end_of(i - 1, turned[i - 1]);
        if near(ends[i].0, at) {
            turned[i] = false;
        } else if near(ends[i].1, at) {
            turned[i] = true;
        } else {
            break;
        }
        joined += 1;
    }
    let first = start_of(0, turned[0]);
    let last = end_of(n - 1, turned[n - 1]);
    if joined < n {
        return Shape::Mixed;
    }
    if near(first, last) {
        Shape::Ring { turned }
    } else {
        Shape::Open {
            ends: [last, first],
        }
    }
}

/// The order that joins sides picked in any order end to end, into a ring
/// or an open chain: None if they do not make one chain (or stand apart,
/// or one is closed).
pub fn ring_order(sides: &[Side], tol: f64) -> Option<Vec<usize>> {
    let n = sides.len();
    if n < 2 || sides.iter().any(|s| s.curve.is_closed()) {
        return None;
    }
    let ends: Vec<[DVec3; 2]> = sides
        .iter()
        .map(|s| {
            let (a, b) = s.ends();
            [a, b]
        })
        .collect();
    let near = |a: DVec3, b: DVec3| a.distance(b) <= tol;
    let touch = |i: usize, j: usize| ends[i].iter().any(|a| ends[j].iter().any(|b| near(*a, *b)));
    let neighbours: Vec<usize> = (0..n)
        .map(|i| (0..n).filter(|j| *j != i && touch(i, *j)).count())
        .collect();
    if neighbours.iter().any(|k| *k == 0 || *k > 2) {
        return None;
    }
    // Start at a chain end if there is one; leave by the end that touches.
    let start = (0..n).find(|i| neighbours[*i] == 1).unwrap_or(0);
    let mut out_end = if neighbours[start] == 1
        && (0..n).any(|j| j != start && ends[j].iter().any(|b| near(ends[start][0], *b)))
    {
        ends[start][0]
    } else {
        ends[start][1]
    };
    let mut order = vec![start];
    while order.len() < n {
        let next =
            (0..n).find(|j| !order.contains(j) && ends[*j].iter().any(|b| near(out_end, *b)))?;
        out_end = if near(ends[next][0], out_end) {
            ends[next][1]
        } else {
            ends[next][0]
        };
        order.push(next);
    }
    Some(order)
}

/// The sides' curves round the ring, each from its corner to the next.
fn round(sides: &[Side], turned: &[bool]) -> Vec<Nurbs> {
    sides
        .iter()
        .zip(turned)
        .map(|(s, t)| {
            if *t {
                s.curve.reversed().normalized()
            } else {
                s.curve.normalized()
            }
        })
        .collect()
}

/// A corner of a ring that turns less than this (degrees) is no corner:
/// the two sides meeting there are joined into one before filling (brief
/// 66 part 5), so no patch has a corner that runs straight on.
pub const FLAT_DEG: f64 = 5.0;

/// The ring's sides with every two that meet in line (turning less than
/// [`FLAT_DEG`]) joined into one, while three or more remain; None where
/// none do (or the sides make no ring).
fn flat_joined(model: &Model, sides: &[Side]) -> Option<Vec<Side>> {
    let Shape::Ring { turned } = shape(sides, model.tol().dist * 10.0) else {
        return None;
    };
    let n = sides.len();
    if n <= 3 {
        return None;
    }
    let ring = round(sides, &turned);
    let flat = (0..n).find(|&k| {
        let (a, b) = (&ring[k], &ring[(k + 1) % n]);
        let (_, ta) = a.eval_d(a.domain().1);
        let (_, tb) = b.eval_d(b.domain().0);
        match (ta.try_normalize(), tb.try_normalize()) {
            (Some(ta), Some(tb)) => ta.dot(tb) > FLAT_DEG.to_radians().cos(),
            _ => false,
        }
    })?;
    let next = (flat + 1) % n;
    let edges: Vec<EdgeId> = sides[flat]
        .edges
        .iter()
        .chain(&sides[next].edges)
        .copied()
        .collect();
    let joined = side(model, &edges).ok()?;
    let mut out: Vec<Side> = Vec::with_capacity(n - 1);
    for (k, s) in sides.iter().enumerate() {
        if k == flat {
            out.push(joined.clone());
        } else if k != next {
            out.push(s.clone());
        }
    }
    // Joined in turn while any more meet in line.
    Some(flat_joined(model, &out).unwrap_or(out))
}

/// The mean of each run of `degree` knots: where a control point's
/// influence is centred.
fn greville(c: &Nurbs) -> Vec<f64> {
    let p = c.degree();
    (0..c.points().len())
        .map(|i| c.knots()[i + 1..=i + p].iter().sum::<f64>() / p as f64)
        .collect()
}

/// A point times its weight, and the weight.
type H = (DVec3, f64);

fn h(c: &Nurbs, i: usize) -> H {
    let w = c.weights()[i];
    (c.points()[i] * w, w)
}

fn lerp(a: H, b: H, t: f64) -> H {
    (a.0.lerp(b.0, t), a.1 + (b.1 - a.1) * t)
}

/// The control net (homogeneous, `[i][j]` along u then v) inside four
/// alike-in-pairs curves: `bottom` and `top` along u, `left` and `right`
/// along v, corners shared. A bilinearly blended Coons patch, so exact
/// along all four (weighted curves too).
fn coons_net(bottom: &Nurbs, right: &Nurbs, top: &Nurbs, left: &Nurbs) -> Vec<Vec<H>> {
    let (gu, gv) = (greville(bottom), greville(left));
    let (nu, nv) = (gu.len(), gv.len());
    let (p00, p10) = (h(bottom, 0), h(bottom, nu - 1));
    let (p01, p11) = (h(top, 0), h(top, nu - 1));
    (0..nu)
        .map(|i| {
            (0..nv)
                .map(|j| {
                    let (x, y) = (gu[i], gv[j]);
                    let across = lerp(h(bottom, i), h(top, i), y);
                    let along = lerp(h(left, j), h(right, j), x);
                    let flat = lerp(lerp(p00, p10, x), lerp(p01, p11, x), y);
                    (across.0 + along.0 - flat.0, across.1 + along.1 - flat.1)
                })
                .collect()
        })
        .collect()
}

fn surface_of(net: &[Vec<H>], ku: &Nurbs, kv: &Nurbs) -> Option<NurbsSurface> {
    let (nu, nv) = (net.len(), net[0].len());
    let mut points = Vec::with_capacity(nu * nv);
    let mut weights = Vec::with_capacity(nu * nv);
    for col in net {
        for (p, w) in col {
            if w.is_nan() || *w <= 1e-9 {
                return None;
            }
            points.push(*p / *w);
            weights.push(*w);
        }
    }
    NurbsSurface::new(
        [ku.degree(), kv.degree()],
        [ku.knots().to_vec(), kv.knots().to_vec()],
        [nu, nv],
        points,
        weights,
        [false, false],
    )
}

/// The Coons patch inside four curves round a ring (each from its corner
/// to the next).
fn four(ring: &[Nurbs]) -> Option<NurbsSurface> {
    let ring: Vec<Nurbs> = ring.iter().map(Nurbs::unit_ends).collect::<Option<_>>()?;
    let bt = Nurbs::alike(&[ring[0].clone(), ring[2].reversed()])?;
    let lr = Nurbs::alike(&[ring[3].reversed(), ring[1].clone()])?;
    let net = coons_net(&bt[0], &lr[1], &bt[1], &lr[0]);
    surface_of(&net, &bt[0], &lr[0])
}

/// The unit normal the fill should have at `p` on a side running along
/// `t` with curvature `k`: the ring's normal `n`, leaned towards the side's
/// own bend where the side bends out of the ring's plane (so a ring of
/// arcs on a sphere fills as the sphere).
fn normal_at(n: DVec3, t: DVec3, k: DVec3) -> DVec3 {
    let flat = (n - t * n.dot(t)).normalize_or_zero();
    let bend = (k - t * k.dot(t)).normalize_or_zero();
    let a = bend.dot(flat);
    let lean = a.abs().sqrt();
    (flat * (1.0 - lean) + bend * a.signum() * lean)
        .try_normalize()
        .unwrap_or(flat)
}

/// Three, five or more sides: a centre point, a curve from it to the
/// middle of each side, and a four-sided patch in each corner, smooth
/// across the inner curves. Patch `i` has corner `i` (where side `i - 1`
/// ends and side `i` starts) at (0, 0), runs along side `i` in u and back
/// along side `i - 1` in v; the centre is at (1, 1).
fn split(ring: &[Nurbs]) -> Option<Vec<NurbsSurface>> {
    let n = ring.len();
    let halves: Vec<(Nurbs, Nurbs)> = ring
        .iter()
        .map(|c| {
            // Weight 1 at the corners; at the middle, the weight the split
            // gave, the same both sides, so the halves stay mirror images
            // there.
            let a = c
                .between(0.0, 0.5)?
                .reversed()
                .reweighted_end(1.0)?
                .reversed();
            let b = c.between(0.5, 1.0)?.reweighted_end(1.0)?;
            Some((a, b))
        })
        .collect::<Option<_>>()?;
    let mids: Vec<DVec3> = ring.iter().map(|c| c.eval(0.5)).collect();
    let tangents: Vec<DVec3> = ring
        .iter()
        .map(|c| c.eval_d(0.5).1.normalize_or_zero())
        .collect();
    let mut samples = Vec::new();
    for c in ring {
        for k in 0..8 {
            samples.push(c.eval(k as f64 / 8.0));
        }
    }
    let up = newell(&samples).try_normalize()?;
    let base = mids.iter().copied().sum::<DVec3>() / n as f64;
    // Into the ring at each middle: square to the side, in the plane the
    // fill should have there.
    let inward: Vec<DVec3> = (0..n)
        .map(|i| {
            let nm = normal_at(up, tangents[i], ring[i].curvature(0.5));
            let d = nm.cross(tangents[i]).normalize_or_zero();
            if d.dot(base - mids[i]) < 0.0 { -d } else { d }
        })
        .collect();
    // The centre: above the middles' mean by as much as a circular arc
    // leaving each middle along `inward` rises before it levels off.
    let height = (0..n)
        .map(|i| {
            let off = mids[i] - base;
            let e = off.dot(up);
            let d = (off - up * e).length();
            let theta = inward[i].dot(up).clamp(-1.0, 1.0).asin();
            e + d * (theta / 2.0).tan()
        })
        .sum::<f64>()
        / n as f64;
    let centre = base + up * height;
    // The inner curves, centre-level at the centre so every patch's normal
    // there is `up` (no crease at the centre).
    let inner: Vec<Nurbs> = (0..n)
        .map(|i| {
            let chord = centre.distance(mids[i]);
            let flat = (mids[i] - centre) - up * (mids[i] - centre).dot(up);
            let out = flat.try_normalize()?;
            Nurbs::open(
                &[
                    mids[i],
                    mids[i] + inward[i] * (chord / 3.0),
                    centre + out * (chord / 3.0),
                    centre,
                ],
                3,
            )
        })
        .collect::<Option<_>>()?;
    // Each inner curve weighted to match the side at its middle, and 1 at
    // the centre.
    let inner: Vec<Nurbs> = inner
        .iter()
        .zip(&halves)
        .map(|(c, (a, _))| {
            let wm = a.weights()[a.weights().len() - 1];
            c.scaled_weights(wm).reweighted_end(1.0)
        })
        .collect::<Option<_>>()?;
    // Everything alike, so every inner curve has the same knots in both
    // patches beside it.
    let mut all: Vec<Nurbs> = Vec::with_capacity(3 * n);
    for (a, b) in &halves {
        all.push(a.clone());
        all.push(b.reversed());
    }
    all.extend(inner.iter().cloned());
    let mut all = Nurbs::alike(&all)?;
    // Finer towards the centre, where the patches can only meet smoothly
    // on average: the more rows there, the smaller the area that is not
    // quite smooth (and near the centre every patch faces `up` anyway).
    for t in REFINE {
        if all[0].knots().iter().all(|k| (k - t).abs() > 1e-6) {
            all = all
                .iter()
                .map(|c| c.insert_knot(t))
                .collect::<Option<_>>()?;
        }
    }
    let first = |i: usize| &all[2 * i];
    let second_rev = |i: usize| &all[2 * i + 1];
    let seam = |i: usize| &all[2 * n + i];
    let prev = |i: usize| (i + n - 1) % n;
    let mut nets: Vec<Vec<Vec<H>>> = (0..n)
        .map(|i| coons_net(first(i), seam(i), seam(prev(i)), second_rev(prev(i))))
        .collect();
    let (nu, nv) = (nets[0].len(), nets[0][0].len());
    if nu < 4 || nv < 4 || nu != nv {
        return None;
    }
    // Smooth across each inner curve `i`: patch `i`'s column next to it
    // (u = 1) and patch `i + 1`'s row next to it (v = 1) made mirror images
    // about it. The rows at the ring and at the centre are left alone.
    let wanted: Vec<Vec<(usize, usize, usize, H)>> = (0..n)
        .map(|i| {
            let j = (i + 1) % n;
            let mut out = Vec::new();
            for k in 1..nv - 1 {
                let s = nets[i][nu - 1][k];
                let a = nets[i][nu - 2][k];
                let b = nets[j][k][nv - 2];
                let d = ((a.0 - b.0) * 0.5, (a.1 - b.1) * 0.5);
                out.push((i, nu - 2, k, (s.0 + d.0, s.1 + d.1)));
                out.push((j, k, nv - 2, (s.0 - d.0, s.1 - d.1)));
            }
            out
        })
        .collect();
    // A point next to two inner curves (beside the centre) takes the mean
    // of what each asks.
    let mut sum: BTreeMap<(usize, usize, usize), (DVec3, f64, f64)> = BTreeMap::new();
    for (p, i, j, x) in wanted.into_iter().flatten() {
        let e = sum.entry((p, i, j)).or_insert((DVec3::ZERO, 0.0, 0.0));
        e.0 += x.0;
        e.1 += x.1;
        e.2 += 1.0;
    }
    for ((p, i, j), (x, w, k)) in sum {
        nets[p][i][j] = (x / k, w / k);
    }
    nets.iter()
        .map(|net| surface_of(net, first(0), first(0)))
        .collect()
}

/// How much sharper a three-sided ring's sharpest corner must be than the
/// next to fill it as one patch running to that tip.
const TIP_SHARPER: f64 = 0.6;

/// A three-sided ring with one corner much sharper than the others (a
/// tip): which corner, and the ring as four sides from the side opposite
/// it (the base), the fourth side shrunk to the tip. Filled so, the base's
/// shape fades out toward the tip, where splitting the ring at a centre
/// point would bend it into a Y.
fn tipped(ring: &[Nurbs]) -> Option<(usize, Vec<Nurbs>)> {
    if ring.len() != 3 {
        return None;
    }
    // The angle at corner k, where side k - 1 ends and side k starts.
    let angle = |k: usize| {
        let (into, from) = (&ring[(k + 2) % 3], &ring[k]);
        let a = -into.eval_d(into.domain().1).1;
        let b = from.eval_d(from.domain().0).1;
        a.angle_between(b)
    };
    let mut angles: Vec<(f64, usize)> = (0..3).map(|k| (angle(k), k)).collect();
    angles.sort_by(|a, b| a.0.total_cmp(&b.0));
    let ((sharpest, t), (next, _)) = (angles[0], angles[1]);
    if sharpest.is_nan() || sharpest >= next * TIP_SHARPER {
        return None;
    }
    let tip = ring[t].eval(ring[t].domain().0);
    let point = Nurbs::new(
        1,
        vec![0.0, 0.0, 1.0, 1.0],
        vec![tip, tip],
        vec![1.0, 1.0],
        false,
    )?;
    Some((
        t,
        vec![
            ring[(t + 1) % 3].clone(),
            ring[(t + 2) % 3].clone(),
            point,
            ring[t].clone(),
        ],
    ))
}

/// The surfaces a ring of sides fills with (one for four sides, or three
/// with a tip), pulled at `guides` where it is one patch.
fn ring_surfaces(
    model: &Model,
    sides: &[Side],
    turned: &[bool],
    preset: Preset,
    guides: &[Guide],
) -> Result<Vec<NurbsSurface>, &'static str> {
    if sides.len() < 3 {
        return Err(RING_OF_TWO);
    }
    let ring = round(sides, turned);
    // Which side each edge of the patch lies on: v = 0, u = 1, v = 1, u = 0.
    // Pulled first, so the rows held at the sides stay as held.
    let (one, on) = if let Some((t, four_sides)) = tipped(&ring) {
        (
            four(&four_sides),
            [Some((t + 1) % 3), Some((t + 2) % 3), None, Some(t)],
        )
    } else if sides.len() == 4 {
        (four(&ring), [Some(0), Some(1), Some(2), Some(3)])
    } else {
        let mut patches = split_pulled(split(&ring).ok_or(DEGENERATE)?, guides);
        if preset.sides.kind != EndKind::Free {
            // Cut alike, so the points the patches share stay shared.
            patches = patches.into_iter().map(refined).collect::<Result<_, _>>()?;
        }
        // Patch i runs along side i (v = 0) and back along side i - 1
        // (u = 0); its other two edges are inner curves.
        let n = sides.len();
        return patches
            .into_iter()
            .enumerate()
            .map(|(i, p)| {
                let on = [Some(i), None, None, Some((i + n - 1) % n)];
                held_fill(
                    model,
                    p,
                    sides,
                    on,
                    [false, true, true, false],
                    preset.sides,
                )
            })
            .collect();
    };
    let one = fill_pulled(one.ok_or(DEGENERATE)?, guides)?;
    Ok(vec![held_fill(
        model,
        one,
        sides,
        on,
        [false; 4],
        preset.sides,
    )?])
}

/// Whether the sides make a fill (a ring), which [`Preset::sides`] can
/// hold to the faces beside it.
pub fn fill_sides_apply(model: &Model, sides: &[Side]) -> bool {
    matches!(shape(sides, model.tol().dist * 10.0), Shape::Ring { .. })
}

/// [`EndArrow::end`] for a fill's held sides.
pub const FILL_SIDES: usize = 2;

/// The arrows of a fill's held sides: at the middle of each side with a
/// face beside it, along the face away from it, as long as from there to
/// the fill's middle times the weight. Empty where the sides are free or
/// the sides make no fill.
pub fn fill_arrows(model: &Model, sides: &[Side], preset: Preset) -> Vec<EndArrow> {
    if preset.steer != Steer::None {
        return Vec::new();
    }
    if let Some(j) = flat_joined(model, sides) {
        return fill_arrows(model, &j, preset);
    }
    if preset.sides.kind == EndKind::Free || !fill_sides_apply(model, sides) {
        return Vec::new();
    }
    let mids: Vec<DVec3> = sides
        .iter()
        .map(|s| {
            let (lo, hi) = s.curve.domain();
            s.curve.eval(0.5 * (lo + hi))
        })
        .collect();
    let inside = mids.iter().copied().sum::<DVec3>() / mids.len() as f64;
    let edge_faces = model.edge_faces();
    sides
        .iter()
        .zip(&mids)
        .filter_map(|(side, mid)| {
            let face = beside(model, &edge_faces, side, inside)?;
            let lead = away(&face, *mid)?;
            Some(EndArrow {
                at: *mid,
                dir: lead * mid.distance(inside) * f64::from(preset.sides.weight) / 10.0,
                kind: preset.sides.kind,
                end: FILL_SIDES,
            })
        })
        .collect()
}

/// `s` cut at `PULL_KNOTS` even steps each way (where not cut already), so
/// rows near its edges can be shaped without moving much else.
fn refined(s: NurbsSurface) -> Result<NurbsSurface, &'static str> {
    let mut s = s;
    for d in 0..2 {
        let (lo, hi) = s.domain()[d];
        for k in 1..PULL_KNOTS {
            let t = lo + (hi - lo) * k as f64 / PULL_KNOTS as f64;
            if !s.knots()[d]
                .iter()
                .any(|x| (x - t).abs() < (hi - lo) * 1e-9)
            {
                s = s.insert_knot(d, t).ok_or(DEGENERATE)?;
            }
        }
    }
    Ok(s)
}

/// A face's surface and its loops' points.
type FaceHeld = (prism_geom::Surface, Vec<Vec<DVec3>>);

/// The face beside `side` that a fill toward `inside` carries on from: of
/// those its edges bound, the one leading most into the fill, if any.
fn beside(
    model: &Model,
    edge_faces: &BTreeMap<EdgeId, Vec<FaceId>>,
    side: &Side,
    inside: DVec3,
) -> Option<FaceHeld> {
    let (lo, hi) = side.curve.domain();
    let mid = side.curve.eval(0.5 * (lo + hi));
    let mut found: Vec<FaceId> = side
        .edges
        .iter()
        .flat_map(|e| edge_faces.get(e).cloned().unwrap_or_default())
        .collect();
    found.sort();
    found.dedup();
    found
        .into_iter()
        .filter_map(|f| {
            let x = model.face(f)?;
            let held = (x.surface.clone(), model.face_loop_points(x));
            let lean = away(&held, mid)?.dot(inside - mid);
            (lean > 0.0).then_some((lean, held))
        })
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, h)| h)
}

/// A fill's patch held to the faces beside its sides (`on` says which
/// side each edge of the patch lies on: v = 0, u = 1, v = 1, u = 0): with
/// Tangent, the two rows of control points nearest each held edge set so
/// the fill leaves the edge along the face (smooth into it); with
/// Curvature, the third row too, so it bends as the face bends there.
/// Within tolerance of exact along the edge, looser right at the corners,
/// where two held edges ask different things of the same points (they
/// take the mean). A side with no face beside it is left free. Where an
/// edge of the patch is `inner` (shared with another patch of a split
/// fill), the held rows run on to it, so both patches set its points alike.
fn held_fill(
    model: &Model,
    s: NurbsSurface,
    sides: &[Side],
    on: [Option<usize>; 4],
    inner: [bool; 4],
    end: End,
) -> Result<NurbsSurface, &'static str> {
    if end.kind == EndKind::Free {
        return Ok(s);
    }
    let edge_faces = model.edge_faces();
    let [(u0, u1), (v0, v1)] = s.domain();
    let centre = s.eval((u0 + u1) / 2.0, (v0 + v1) / 2.0);
    let faces: Vec<Option<FaceHeld>> = on
        .iter()
        .map(|k| beside(model, &edge_faces, &sides[(*k)?], centre))
        .collect();
    if faces.iter().all(Option::is_none) {
        return Ok(s);
    }
    let s = refined(s)?;
    let degree = s.degree();
    let knots = [s.knots()[0].to_vec(), s.knots()[1].to_vec()];
    let [nu, nv] = s.count();
    let size = s.eval(u0, v0).distance(s.eval(u1, v1)).max(1e-9);
    let greville = |d: usize, i: usize| {
        let p = degree[d];
        knots[d][i + 1..=i + p].iter().sum::<f64>() / p as f64
    };
    // What each point is asked to be (summed, with the weight it takes),
    // and how many ask.
    let mut asked: BTreeMap<(usize, usize), (DVec3, f64, f64)> = BTreeMap::new();
    for (b, face) in faces.iter().enumerate() {
        let Some((surface, loops)) = face else {
            continue;
        };
        // Across the edge: v for v = 0 and v = 1, u for the others; from
        // the far end of the knots for u = 1 and v = 1.
        let d = if b % 2 == 0 { 1 } else { 0 };
        let from_end = b == 1 || b == 2;
        let (n_along, n_across) = if d == 1 { (nu, nv) } else { (nv, nu) };
        let p = degree[d];
        if n_across < 6 || p < 1 {
            continue;
        }
        let kd: Vec<f64> = if from_end {
            knots[d].iter().rev().map(|k| -k).collect()
        } else {
            knots[d].clone()
        };
        let (d1, d2, d3) = (kd[p + 1] - kd[1], kd[p + 2] - kd[2], kd[p + 1] - kd[2]);
        let cell = |a: usize, depth: usize| {
            let depth = if from_end {
                n_across - 1 - depth
            } else {
                depth
            };
            if d == 1 { (a, depth) } else { (depth, a) }
        };
        let edge_t = match b {
            0 => v0,
            1 => u1,
            2 => v1,
            _ => u0,
        };
        let face = (surface.clone(), loops.clone());
        // The edges at either end of this one: u = 0 and u = 1 along v,
        // v = 0 and v = 1 along u.
        let (first, last) = if d == 1 { (3, 1) } else { (0, 2) };
        let from = if inner[first] { 0 } else { 1 };
        let to = if inner[last] { n_along } else { n_along - 1 };
        for a in from..to {
            let g = greville(1 - d, a);
            let q = if d == 1 {
                s.eval(g, edge_t)
            } else {
                s.eval(edge_t, g)
            };
            let Some(lead) = away(&face, q) else {
                continue;
            };
            let (c0, c1, c2) = (cell(a, 0), cell(a, 1), cell(a, 2));
            let (p0, p1) = (s.control(c0.0, c0.1), s.control(c1.0, c1.1));
            let w0 = s.weights()[c0.0 * nv + c0.1];
            // As fast across as it ran, times the weight.
            let speed = p as f64 / d1 * p0.distance(p1) * f64::from(end.weight) / 10.0;
            let first = lead * speed;
            let n1 = p0 + first * (d1 / p as f64);
            let mut ask = |c: (usize, usize), x: DVec3, w: Option<f64>| {
                let w = w.unwrap_or(s.weights()[c.0 * nv + c.1]);
                let e = asked.entry(c).or_insert((DVec3::ZERO, 0.0, 0.0));
                e.0 += x;
                e.1 += w;
                e.2 += 1.0;
            };
            if end.kind == EndKind::Curvature && p >= 2 && d3 > 0.0 {
                // The face's bend along `lead`, as fast as the fill runs.
                let h = size * 1e-3;
                let bend = (surface.project(q + lead * h) - q - lead * h) * (2.0 / (h * h));
                let second = bend * speed * speed;
                let n2 = n1 + (second * (d3 / (p - 1) as f64) + first) * (d2 / p as f64);
                // Rows 0 to 2 the same weight, so the bend is as set.
                ask(c1, n1, Some(w0));
                ask(c2, n2, Some(w0));
            } else {
                ask(c1, n1, None);
            }
        }
    }
    let mut points = s.points().to_vec();
    let mut weights = s.weights().to_vec();
    for ((i, j), (x, w, k)) in asked {
        points[i * nv + j] = x / k;
        weights[i * nv + j] = w / k;
    }
    NurbsSurface::new(degree, knots, [nu, nv], points, weights, [false, false]).ok_or(DEGENERATE)
}

/// How wide a pull on a fill spreads, a share of the fill each way.
const FILL_PULL_WIDTH: f64 = 0.5;

/// A one-patch fill pulled at each guide's spot (shares of its way along
/// and across) by the guide's `by`: its control points inside the edge
/// moved by a smooth bump round the spot, scaled so the spot moves exactly
/// by `by`. Its sides stay where they are.
fn fill_pulled(s: NurbsSurface, guides: &[Guide]) -> Result<NurbsSurface, &'static str> {
    if guides.is_empty() {
        return Ok(s);
    }
    // Cut it finer first, so a pull can bend a flat or coarse fill.
    let mut s = refined(s)?;
    let [nu, nv] = s.count();
    let gre = |d: usize, i: usize| {
        let p = s.degree()[d];
        s.knots()[d][i + 1..=i + p].iter().sum::<f64>() / p as f64
    };
    let gu: Vec<f64> = (0..nu).map(|i| gre(0, i)).collect();
    let gv: Vec<f64> = (0..nv).map(|j| gre(1, j)).collect();
    let [(u0, u1), (v0, v1)] = s.domain();
    let bump = |x: f64, at: f64, width: f64| {
        let r = (x - at).abs() / width;
        if r < 1.0 {
            0.5 * (1.0 + (std::f64::consts::PI * r).cos())
        } else {
            0.0
        }
    };
    for g in guides {
        let (u, v) = (
            u0 + (u1 - u0) * g.u.clamp(0.0, 1.0),
            v0 + (v1 - v0) * g.v.clamp(0.0, 1.0),
        );
        let moved = |k: f64| {
            let mut t = s.clone();
            for (i, x) in gu.iter().enumerate().take(nu - 1).skip(1) {
                for (j, y) in gv.iter().enumerate().take(nv - 1).skip(1) {
                    let w = bump(*x, u, (u1 - u0) * FILL_PULL_WIDTH)
                        * bump(*y, v, (v1 - v0) * FILL_PULL_WIDTH);
                    if w > 0.0 {
                        t.set_control(i, j, s.control(i, j) + g.by * (w * k));
                    }
                }
            }
            t
        };
        let want = g.by.length_squared();
        let got = (moved(1.0).eval(u, v) - s.eval(u, v)).dot(g.by);
        if want <= 0.0 || got <= 1e-12 * want {
            continue;
        }
        s = moved(want / got);
    }
    Ok(s)
}

/// A fill split round a centre point, pulled at each guide's spot (on
/// patch `patch`) by its `by`: every patch's control points inside the
/// ring moved by a smooth bump round the spot in space, scaled so the spot
/// moves exactly by `by`. A point two patches share moves the same in
/// both, so they still meet; the ring's sides stay where they are.
fn split_pulled(patches: Vec<NurbsSurface>, guides: &[Guide]) -> Vec<NurbsSurface> {
    let mut patches = patches;
    let mut lo = DVec3::splat(f64::INFINITY);
    let mut hi = DVec3::splat(f64::NEG_INFINITY);
    for s in &patches {
        let [nu, nv] = s.count();
        for i in 0..nu {
            for j in 0..nv {
                lo = lo.min(s.control(i, j));
                hi = hi.max(s.control(i, j));
            }
        }
    }
    let reach = lo.distance(hi) * FILL_PULL_WIDTH;
    if reach <= 0.0 {
        return patches;
    }
    for g in guides {
        let Some(s) = patches.get(g.patch) else {
            continue;
        };
        let [(u0, u1), (v0, v1)] = s.domain();
        let (u, v) = (
            u0 + (u1 - u0) * g.u.clamp(0.0, 1.0),
            v0 + (v1 - v0) * g.v.clamp(0.0, 1.0),
        );
        let spot = s.eval(u, v);
        let moved = |k: f64| -> Vec<NurbsSurface> {
            let bumped: Vec<NurbsSurface> = patches
                .iter()
                .map(|s| {
                    let mut t = s.clone();
                    let [nu, nv] = s.count();
                    // Row and column 0 lie on the ring's sides.
                    for i in 1..nu {
                        for j in 1..nv {
                            let p = s.control(i, j);
                            let r = p.distance(spot) / reach;
                            if r < 1.0 {
                                let w = 0.5 * (1.0 + (std::f64::consts::PI * r).cos());
                                t.set_control(i, j, p + g.by * (w * k));
                            }
                        }
                    }
                    t
                })
                .collect();
            smooth_across(&bumped)
        };
        // Smoothing is linear in the points, so the spot moves linearly
        // with `k`: from `rest` by `step` for each unit.
        let rest = moved(0.0)[g.patch].eval(u, v);
        let step = moved(1.0)[g.patch].eval(u, v) - rest;
        let want = g.by.length_squared();
        let got = step.dot(g.by);
        if want <= 0.0 || got <= 1e-12 * want {
            continue;
        }
        patches = moved((want - (rest - spot).dot(g.by)) / got);
    }
    patches
}

/// The patches of a split fill made smooth across each inner curve again:
/// patch `i`'s column next to it (u = 1) and patch `i + 1`'s row next to it
/// (v = 1) mirror images about it, as [`split`] makes them; a point next to
/// two inner curves takes the mean.
fn smooth_across(patches: &[NurbsSurface]) -> Vec<NurbsSurface> {
    let n = patches.len();
    let [nu, nv] = patches[0].count();
    if nu < 4 || nv < 4 || patches.iter().any(|p| p.count() != [nu, nv]) {
        return patches.to_vec();
    }
    let h = |p: usize, i: usize, j: usize| {
        let w = patches[p].weights()[i * nv + j];
        (patches[p].control(i, j) * w, w)
    };
    let mut sum: BTreeMap<(usize, usize, usize), (DVec3, f64, f64)> = BTreeMap::new();
    let mut add = |key, x: H| {
        let e = sum.entry(key).or_insert((DVec3::ZERO, 0.0, 0.0));
        e.0 += x.0;
        e.1 += x.1;
        e.2 += 1.0;
    };
    for i in 0..n {
        let j = (i + 1) % n;
        for k in 1..nv - 1 {
            let (s, a, b) = (h(i, nu - 1, k), h(i, nu - 2, k), h(j, k, nv - 2));
            let d = ((a.0 - b.0) * 0.5, (a.1 - b.1) * 0.5);
            add((i, nu - 2, k), (s.0 + d.0, s.1 + d.1));
            add((j, k, nv - 2), (s.0 - d.0, s.1 - d.1));
        }
    }
    let mut points: Vec<Vec<DVec3>> = patches.iter().map(|p| p.points().to_vec()).collect();
    let mut weights: Vec<Vec<f64>> = patches.iter().map(|p| p.weights().to_vec()).collect();
    for ((p, i, j), (x, w, k)) in sum {
        let w = w / k;
        if w <= 1e-9 {
            return patches.to_vec();
        }
        points[p][i * nv + j] = x / k / w;
        weights[p][i * nv + j] = w;
    }
    patches
        .iter()
        .zip(points.into_iter().zip(weights))
        .map(|(s, (pts, ws))| {
            NurbsSurface::new(
                s.degree(),
                [s.knots()[0].to_vec(), s.knots()[1].to_vec()],
                [nu, nv],
                pts,
                ws,
                [false, false],
            )
            .unwrap_or_else(|| s.clone())
        })
        .collect()
}

/// Spots (the patch, and shares of the way along and across it) a person
/// can pull the surface the sides make at, for the tool to show as
/// handles: the middle of a one-patch fill, the centre point of a fill
/// split round one, or the middle of each span between sections of a loft
/// that passes through them. None where it cannot be pulled.
pub fn pull_spots(model: &Model, all: &[Side], preset: Preset) -> Vec<(usize, f64, f64)> {
    let (sides, steer) = steered(all, preset);
    if steer.is_none()
        && let Some(j) = flat_joined(model, sides)
    {
        return pull_spots(model, &j, preset);
    }
    match shape(sides, model.tol().dist * 10.0) {
        Shape::Ring { .. } if steer.is_some() => Vec::new(),
        Shape::Ring { turned } => {
            let ring = round(sides, &turned);
            if tipped(&ring).is_some() {
                // Toward the base, where the fill is wide.
                vec![(0, 0.5, 0.35)]
            } else if sides.len() == 4 {
                vec![(0, 0.5, 0.5)]
            } else {
                // Every patch has the centre at (1, 1).
                vec![(0, 1.0, 1.0)]
            }
        }
        Shape::Sections => {
            let Ok((surface, params, through)) = loft_surface(model, all, preset, &[]) else {
                return Vec::new();
            };
            if !through || (preset.style == Style::Straight && params.len() > 2) {
                return Vec::new();
            }
            let [_, (v0, v1)] = surface.domain();
            params
                .windows(2)
                .map(|w| (0, 0.5, ((w[0] + w[1]) / 2.0 - v0) / (v1 - v0)))
                .collect()
        }
        _ => Vec::new(),
    }
}

/// The surface through sections, in the order given, and the parameter
/// of each section across it.
/// The sections' curves as the loft runs through them: each turned to run
/// the same way as the one before and, where they are closed, started
/// where it was set to or else beside the one before.
fn aligned(sides: &[Side]) -> Result<Vec<Nurbs>, &'static str> {
    let mut curves: Vec<Nurbs> = sides.iter().map(Side::started).collect();
    let closed = curves[0].is_closed();
    if curves.iter().any(|c| c.is_closed() != closed) {
        return Err(crate::loft::MIXED);
    }
    for j in 1..curves.len() {
        let prev = curves[j - 1].clone();
        let c = &mut curves[j];
        if closed {
            if newell(c.cage()).dot(newell(prev.cage())) < 0.0 {
                *c = c.reversed();
            }
            if sides[j].start.is_none() {
                *c = crate::loft::beside(&prev, c);
            }
        } else {
            let ends = |x: &Nurbs| {
                let (a, b) = x.domain();
                (x.eval(a), x.eval(b))
            };
            let ((a0, a1), (b0, b1)) = (ends(&prev), ends(c));
            if a0.distance(b0) + a1.distance(b1) > a0.distance(b1) + a1.distance(b0) {
                *c = c.reversed();
            }
        }
    }
    Ok(curves)
}

/// Where each closed section of a loft starts (None for an open one, or
/// sides that loft nothing): the points its start dot shows at.
pub fn start_points(model: &Model, sides: &[Side]) -> Vec<Option<DVec3>> {
    if sides.len() < 2 || shape(sides, model.tol().dist * 10.0) != Shape::Sections {
        return Vec::new();
    }
    let Ok(curves) = aligned(sides) else {
        return Vec::new();
    };
    curves
        .iter()
        .map(|c| c.is_closed().then(|| c.eval(c.domain().0)))
        .collect()
}

/// `sides` with the start points `starts` (one for each, or none).
pub fn with_starts(mut sides: Vec<Side>, starts: &[Option<f64>]) -> Vec<Side> {
    for (s, f) in sides.iter_mut().zip(starts) {
        s.start = *f;
    }
    sides
}

/// The loft through the sections, the values across where each section's
/// row falls (a closed loft's first again at the end), and whether it
/// passes through them all (not Loose).
fn loft_surface(
    model: &Model,
    sides: &[Side],
    preset: Preset,
    guides: &[Guide],
) -> Result<(NurbsSurface, Vec<f64>, bool), &'static str> {
    let (sides, steer) = steered(sides, preset);
    let curves = aligned(sides)?;
    let mut alike = Nurbs::alike(&curves).ok_or(crate::loft::NOT_ALIKE)?;
    let closed = preset.closed;
    if closed {
        if alike.len() < 3 {
            return Err(CLOSED_FEW);
        }
        if preset.style == Style::Loose {
            return Err(CLOSED_LOOSE);
        }
        // Back to the first: it is the last row too.
        alike.push(alike[0].clone());
    }
    let n = alike.len();
    let mut params = vec![0.0];
    for w in alike.windows(2) {
        let d = middle(&w[0]).distance(middle(&w[1]));
        params.push(params[params.len() - 1] + d);
    }
    let total = params[params.len() - 1];
    if total <= 0.0 || params.windows(2).any(|w| w[1] <= w[0]) {
        return Err(DEGENERATE);
    }
    for p in &mut params {
        *p /= total;
    }
    if preset.style == Style::Uniform {
        params = (0..n).map(|k| k as f64 / (n - 1) as f64).collect();
    }
    let held = holds(model, sides, &alike, preset, total, &BTreeSet::new());
    let skin = |rows: &[Nurbs], at: &[f64]| -> Result<NurbsSurface, &'static str> {
        if closed {
            // The last row is the first again.
            let m = rows.len() - 1;
            return NurbsSurface::skin_closed(&rows[..m], &at[..m]).ok_or(DEGENERATE);
        }
        match &held {
            None => prism_kernel::kernel().skin(rows, at),
            Some([a, b]) => {
                let e0 = a.skin_end(&rows[0])?;
                let e1 = b.skin_end(&rows[rows.len() - 1])?;
                NurbsSurface::skin_ends(rows, at, [&e0, &e1]).ok_or(DEGENERATE)
            }
        }
    };
    if steer.is_some() {
        if closed {
            return Err(STEER_CLOSED);
        }
        // Through two sections the style does not shape a loft.
        if n > 2 && matches!(preset.style, Style::Loose | Style::Straight) {
            return Err(STEER_STYLE);
        }
    }
    let mut through = true;
    let surface = if held.is_none() && (preset.style == Style::Straight || (n == 2 && !closed)) {
        straight_through(&alike, &params)?
    } else if held.is_none() && preset.style == Style::Loose {
        // The sections are the control rows; the rows of faces sit where
        // each pulls hardest.
        through = false;
        let q = (n - 1).min(3);
        let mut knots = vec![0.0; q + 1];
        for k in 1..n - q {
            knots.push(k as f64 / (n - q) as f64);
        }
        knots.extend(std::iter::repeat_n(1.0, q + 1));
        params = (0..n)
            .map(|k| knots[k + 1..=k + q].iter().sum::<f64>() / q as f64)
            .collect();
        rows_surface(&alike, q, knots)?
    } else {
        let smooth = skin(&alike, &params)?;
        let pull = if n == 2 { 0.0 } else { preset.pull() };
        if pull == 0.0 {
            smooth
        } else {
            pulled(&alike, &params, &smooth, pull, &skin)?
        }
    };
    // Steered by a rail or spine: rows between the sections carried to
    // it, and the loft fitted through them with the sections (no tension:
    // the rows set the shape between sections).
    let (base, base_at, surface) = match steer {
        Some(side) => {
            let tol = model.tol().dist * 10.0;
            let (rows, at) = steer_rows(&surface, &alike, &params, preset.steer, &side.curve, tol)?;
            let fitted = skin(&rows, &at)?;
            (rows, at, fitted)
        }
        None => (alike.clone(), params.clone(), surface),
    };
    // Guides pulled in by hand: rows of the surface as it is, moved, and
    // fitted through with the sections.
    let surface = if guides.is_empty() || !through || (preset.style == Style::Straight && n > 2) {
        surface
    } else {
        let (rows, at) = guide_rows(&surface, &base, &base_at, guides)?;
        let smooth = skin(&rows, &at)?;
        let pull = if n == 2 || steer.is_some() {
            0.0
        } else {
            preset.pull()
        };
        if pull == 0.0 {
            smooth
        } else {
            pulled(&rows, &at, &smooth, pull, &skin)?
        }
    };
    Ok((surface, params, through))
}

/// Rows across a loft between each pair of sections, steered.
const STEER_ROWS: usize = 6;

/// The rows a steered loft is fitted through, and where across: the
/// sections, and between each pair [`STEER_ROWS`] − 1 rows of `surface`
/// moved. A rail: each row is carried (moved without turning) so the point
/// on it, in proportion between where the rail meets the two sections,
/// lies on the rail at the place in proportion between. A spine: each row
/// is turned about its middle to stand square to the spine at the point
/// nearest that middle.
fn steer_rows(
    surface: &NurbsSurface,
    alike: &[Nurbs],
    params: &[f64],
    kind: Steer,
    c: &Nurbs,
    tol: f64,
) -> Result<(Vec<Nurbs>, Vec<f64>), &'static str> {
    let [(_, _), (v0, v1)] = surface.domain();
    let (lo, hi) = c.domain();
    let mut rows: Vec<Nurbs> = Vec::new();
    let mut at: Vec<f64> = Vec::new();
    // Where the rail meets each section: on the rail, and on the section.
    let mut meets: Vec<(f64, f64)> = Vec::new();
    if kind == Steer::Rail {
        for row in alike {
            let (r0, r1) = row.domain();
            let mut t = c.closest(middle(row), lo, hi);
            let mut u = row.closest(c.eval(t), r0, r1);
            for _ in 0..8 {
                t = c.closest(row.eval(u), lo, hi);
                u = row.closest(c.eval(t), r0, r1);
            }
            if c.eval(t).distance(row.eval(u)) > tol {
                return Err(RAIL_OFF);
            }
            meets.push((t, u));
        }
        let up = meets.windows(2).all(|w| w[1].0 > w[0].0);
        let down = meets.windows(2).all(|w| w[1].0 < w[0].0);
        if !up && !down {
            return Err(RAIL_ORDER);
        }
    }
    for j in 0..alike.len() {
        rows.push(alike[j].clone());
        at.push(params[j]);
        if j + 1 == alike.len() {
            break;
        }
        for k in 1..STEER_ROWS {
            let f = k as f64 / STEER_ROWS as f64;
            let v = params[j] + (params[j + 1] - params[j]) * f;
            let row = surface.iso(0, v0 + (v1 - v0) * v).ok_or(DEGENERATE)?;
            let moved = match kind {
                Steer::Rail => {
                    let ((ta, ua), (tb, mut ub)) = (meets[j], meets[j + 1]);
                    let (r0, r1) = row.domain();
                    // Round the shorter way on a closed row.
                    if row.is_closed() {
                        let period = r1 - r0;
                        if ub - ua > period / 2.0 {
                            ub -= period;
                        } else if ua - ub > period / 2.0 {
                            ub += period;
                        }
                    }
                    let mut u = ua + (ub - ua) * f;
                    if row.is_closed() {
                        u = r0 + (u - r0).rem_euclid(r1 - r0);
                    }
                    let by = c.eval(ta + (tb - ta) * f) - row.eval(u);
                    row.transformed(&DAffine3::from_translation(by))
                }
                Steer::Spine => {
                    let mid = middle(&row);
                    let n = row_normal(&row, surface, v0 + (v1 - v0) * v).ok_or(SPINE_FLAT)?;
                    let t = c
                        .eval_d(c.closest(mid, lo, hi))
                        .1
                        .try_normalize()
                        .ok_or(DEGENERATE)?;
                    let t = if t.dot(n) < 0.0 { -t } else { t };
                    let turn = DQuat::from_rotation_arc(n, t);
                    row.transformed(
                        &(DAffine3::from_translation(mid)
                            * DAffine3::from_quat(turn)
                            * DAffine3::from_translation(-mid)),
                    )
                }
                Steer::None => row,
            };
            rows.push(moved);
            at.push(v);
        }
    }
    let rows = Nurbs::alike(&rows).ok_or(crate::loft::NOT_ALIKE)?;
    Ok((rows, at))
}

/// The direction a row of a loft faces: square to its plane (Newell's
/// sum over points along it) where it is closed or bends, else the way
/// the loft runs there, square to the row.
fn row_normal(row: &Nurbs, surface: &NurbsSurface, v: f64) -> Option<DVec3> {
    let (r0, r1) = row.domain();
    let pts: Vec<DVec3> = (0..=32)
        .map(|k| row.eval(r0 + (r1 - r0) * k as f64 / 32.0))
        .collect();
    let n = newell(&pts);
    let span = pts[0].distance(pts[16]).max(pts[0].distance(pts[32]));
    // How the loft runs at the row's middle, square to its chord.
    let [(u0, u1), _] = surface.domain();
    let along = surface.eval_d(0.5 * (u0 + u1), v).2;
    let chord = (pts[32] - pts[0]).normalize_or_zero();
    let run = (along - chord * along.dot(chord)).try_normalize()?;
    if n.length() > span * span * 1e-3 {
        let n = n.normalize();
        Some(if n.dot(run) < 0.0 { -n } else { n })
    } else {
        Some(run)
    }
}

/// Whether the ends shape this loft: held ends on a smooth style, or on
/// two sections whatever the style.
fn ends_apply(preset: Preset, sections: usize) -> bool {
    !preset.closed
        && preset.ends.iter().any(|e| e.kind != EndKind::Free)
        && (sections == 2 || preset.style.tensioned())
}

/// The two ends' holds, if either end is held and they shape it.
fn holds(
    model: &Model,
    sides: &[Side],
    alike: &[Nurbs],
    preset: Preset,
    length: f64,
    exclude: &BTreeSet<FaceId>,
) -> Option<[Held; 2]> {
    let n = alike.len();
    if !ends_apply(preset, n) {
        return None;
    }
    let faces = model.edge_faces();
    let hold = |k: usize, other: usize, sign: f64| {
        Held::new(
            model,
            &faces,
            &sides[k],
            &alike[k],
            &alike[other],
            preset.ends[if k == 0 { 0 } else { 1 }],
            sign,
            length,
            exclude,
        )
    };
    Some([hold(0, 1, 1.0), hold(n - 1, n - 2, -1.0)])
}

/// What holds one end of a loft, worked out once and then asked at points
/// along the end row.
struct Held {
    kind: EndKind,
    /// 1 at the first section, -1 at the last: the loft runs from first to
    /// last.
    sign: f64,
    /// How long the derivative across is.
    size: f64,
    /// From this section's middle toward the next section's.
    toward: DVec3,
    /// A closed flat section's normal, toward the next.
    normal: Option<DVec3>,
    /// The face it runs on from: its surface and its loops' points.
    face: Option<(prism_geom::Surface, Vec<Vec<DVec3>>)>,
}

impl Held {
    #[allow(clippy::too_many_arguments)]
    fn new(
        model: &Model,
        faces: &BTreeMap<EdgeId, Vec<FaceId>>,
        side: &Side,
        row: &Nurbs,
        other: &Nurbs,
        end: End,
        sign: f64,
        length: f64,
        exclude: &BTreeSet<FaceId>,
    ) -> Held {
        let toward = middle(other) - middle(row);
        let flat = newell(row.cage());
        let normal = (row.is_closed() && flat.length() > 1e-12 * length * length)
            .then(|| flat.normalize() * flat.dot(toward).signum());
        let (lo, hi) = row.domain();
        let mid = row.eval((lo + hi) / 2.0);
        // Of the faces the section bounds, the one it runs on from most
        // nearly toward the next section.
        let mut found: Vec<FaceId> = side
            .edges
            .iter()
            .flat_map(|e| faces.get(e).cloned().unwrap_or_default())
            .filter(|f| !exclude.contains(f))
            .collect();
        found.sort();
        found.dedup();
        let face = found
            .into_iter()
            .filter_map(|f| {
                let x = model.face(f)?;
                let held = (x.surface.clone(), model.face_loop_points(x));
                let lean = away(&held, mid)?.dot(toward);
                Some((lean, held))
            })
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, h)| h);
        Held {
            kind: end.kind,
            sign,
            size: length * f64::from(end.weight) / 10.0,
            toward,
            normal,
            face,
        }
    }

    /// The way the loft runs at `p` (with `t` the section's direction
    /// there), as a unit vector toward the other sections.
    fn lead(&self, p: DVec3, t: DVec3) -> DVec3 {
        if let Some(d) = self.face.as_ref().and_then(|f| away(f, p)) {
            return d;
        }
        if let Some(n) = self.normal {
            return n;
        }
        let t = t.normalize_or_zero();
        (self.toward - t * self.toward.dot(t)).normalize_or_zero()
    }

    /// The first and second derivative across the loft at `p`.
    fn at(&self, p: DVec3, t: DVec3) -> (DVec3, DVec3) {
        let lead = self.lead(p, t);
        let d = lead * self.size * self.sign;
        let a = match (&self.face, self.kind) {
            (Some((surface, _)), EndKind::Curvature) => {
                // The face's bend along `lead`: how far it falls from the
                // straight line a small step along.
                let h = self.size * 1e-3;
                let q = surface.project(p + lead * h);
                (q - p - lead * h) * (2.0 / (h * h)) * self.size * self.size
            }
            _ => DVec3::ZERO,
        };
        (d, a)
    }

    /// The end as the skin takes it, on `row`.
    fn skin_end(&self, row: &Nurbs) -> Result<SkinEnd, &'static str> {
        let field = |second: bool| {
            row.field(&|t| {
                let (p, dt) = row.eval_d(t);
                let (d, a) = self.at(p, dt);
                if second { a } else { d }
            })
            .ok_or(END_CLOSED)
        };
        Ok(match self.kind {
            EndKind::Free => SkinEnd::Free,
            EndKind::Tangent => SkinEnd::Tangent(field(false)?),
            EndKind::Curvature => SkinEnd::Curvature(field(false)?, field(true)?),
        })
    }
}

/// Leaving a face at `p` on its edge: along its surface, square to the
/// edge, away from the face.
fn away(face: &(prism_geom::Surface, Vec<Vec<DVec3>>), p: DVec3) -> Option<DVec3> {
    let (surface, loops) = face;
    let mut best: Option<(f64, DVec3)> = None;
    for l in loops {
        for i in 0..l.len() {
            let (a, b) = (l[i], l[(i + 1) % l.len()]);
            let ab = b - a;
            if ab.length_squared() == 0.0 {
                continue;
            }
            let t = ((p - a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0);
            let d = (a + ab * t).distance(p);
            if best.is_none_or(|(x, _)| d < x) {
                best = Some((d, ab));
            }
        }
    }
    let (_, dir) = best?;
    // The face lies to the left of its loops, seen from its normal.
    dir.cross(surface.normal_at(p)).try_normalize()
}

/// An arrow for a held end: where it starts, the way and how long (the
/// loft's derivative across there), and its kind (brief 66 part 2).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EndArrow {
    pub at: DVec3,
    pub dir: DVec3,
    pub kind: EndKind,
    /// 0 for the first section, 1 for the last, [`FILL_SIDES`] for a
    /// fill's sides.
    pub end: usize,
}

/// The arrows of a loft's held ends, at the middle of each end section,
/// held against faces other than `exclude`. Empty where the ends do not
/// shape it.
pub fn end_arrows(
    model: &Model,
    sides: &[Side],
    preset: Preset,
    exclude: &BTreeSet<FaceId>,
) -> Vec<EndArrow> {
    let sides = steered(sides, preset).0;
    if sides.len() < 2 || shape(sides, model.tol().dist * 10.0) != Shape::Sections {
        return Vec::new();
    }
    let n = sides.len();
    let (first, last) = (&sides[0].curve, &sides[n - 1].curve);
    let length: f64 = sides
        .windows(2)
        .map(|w| middle(&w[0].curve).distance(middle(&w[1].curve)))
        .sum();
    if !ends_apply(preset, n) || length <= 0.0 {
        return Vec::new();
    }
    let faces = model.edge_faces();
    let mut out = Vec::new();
    for (k, row, other, sign) in [
        (0, first, &sides[1].curve, 1.0),
        (n - 1, last, &sides[n - 2].curve, -1.0),
    ] {
        let end = preset.ends[if k == 0 { 0 } else { 1 }];
        if end.kind == EndKind::Free {
            continue;
        }
        let h = Held::new(
            model, &faces, &sides[k], row, other, end, sign, length, exclude,
        );
        let (lo, hi) = row.domain();
        let (p, t) = row.eval_d((lo + hi) / 2.0);
        out.push(EndArrow {
            at: p,
            dir: h.at(p, t).0,
            kind: end.kind,
            end: usize::from(k != 0),
        });
    }
    out
}

/// A loft pulled by hand (brief 66 part 3): the surface at a spot (shares
/// of the way along the sections, `u`, and across them, `v`, from 0 to 1)
/// moved by `by`, and the loft fitted through it. It adds a guide across
/// the loft there. On a fill split round a centre point, `patch` says
/// which of its patches the spot is on.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Guide {
    pub u: f64,
    pub v: f64,
    pub by: DVec3,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub patch: usize,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

/// How wide a pull spreads along the sections, a share of their length
/// each way.
const PULL_WIDTH: f64 = 0.25;
/// Knots a pulled row is cut at first, so a pull can bend a straight one.
const PULL_KNOTS: usize = 16;

/// The rows a guided loft is fitted through, and where across: the
/// sections, and for each spot pulled, the row of `surface` there moved.
fn guide_rows(
    surface: &NurbsSurface,
    alike: &[Nurbs],
    params: &[f64],
    guides: &[Guide],
) -> Result<(Vec<Nurbs>, Vec<f64>), &'static str> {
    let [(u0, u1), (v0, v1)] = surface.domain();
    let mut rows: Vec<(f64, Nurbs)> = params.iter().copied().zip(alike.iter().cloned()).collect();
    // Pulls at one place across share a row.
    let mut spots: Vec<(f64, Vec<Guide>)> = Vec::new();
    for g in guides {
        let v = v0 + (v1 - v0) * g.v.clamp(0.0, 1.0);
        if params
            .iter()
            .any(|p| (v0 + (v1 - v0) * p - v).abs() < (v1 - v0) * 0.02)
        {
            continue;
        }
        match spots
            .iter_mut()
            .find(|(x, _)| (x - v).abs() < (v1 - v0) * 0.02)
        {
            Some((_, list)) => list.push(*g),
            None => spots.push((v, vec![*g])),
        }
    }
    for (v, list) in spots {
        let mut row = surface.iso(0, v).ok_or(DEGENERATE)?;
        let (lo, hi) = row.domain();
        for k in 1..PULL_KNOTS {
            let t = lo + (hi - lo) * k as f64 / PULL_KNOTS as f64;
            if !row.knots().iter().any(|x| (x - t).abs() < (hi - lo) * 1e-9) {
                row = row.insert_knot(t).ok_or(DEGENERATE)?;
            }
        }
        let mut moved = row.clone();
        for g in &list {
            let at = u0 + (u1 - u0) * g.u.clamp(0.0, 1.0);
            // Move by a bump round the spot, then scale it so the spot
            // itself moves by `by`.
            let bumped = bump(&moved, at, g.by);
            let got = (bumped.eval(at) - moved.eval(at)).dot(g.by);
            let want = g.by.length_squared();
            moved = if got > 1e-12 * want.max(1e-300) {
                bump(&moved, at, g.by * (want / got))
            } else {
                bumped
            };
        }
        rows.push((v, moved));
    }
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    let at: Vec<f64> = rows.iter().map(|r| r.0).collect();
    let curves: Vec<Nurbs> = rows.into_iter().map(|r| r.1).collect();
    let curves = Nurbs::alike(&curves).ok_or(crate::loft::NOT_ALIKE)?;
    Ok((curves, at))
}

/// `row` with its control points moved by `by`, the most at `at` and
/// less further off, none past [`PULL_WIDTH`] (round the seam of a
/// closed row).
fn bump(row: &Nurbs, at: f64, by: DVec3) -> Nurbs {
    let (lo, hi) = row.domain();
    let width = (hi - lo) * PULL_WIDTH;
    let p = row.degree();
    let knots = row.knots();
    let points: Vec<DVec3> = row
        .points()
        .iter()
        .enumerate()
        .map(|(i, q)| {
            let g = knots[i + 1..=i + p].iter().sum::<f64>() / p as f64;
            let mut d = (g - at).abs();
            if row.is_closed() {
                d = d.min(hi - lo - d);
            }
            let k = if d < width {
                0.5 * (1.0 + (std::f64::consts::PI * d / width).cos())
            } else {
                0.0
            };
            *q + by * k
        })
        .collect();
    Nurbs::new(
        p,
        knots.to_vec(),
        points,
        row.weights().to_vec(),
        row.is_periodic(),
    )
    .unwrap_or_else(|| row.clone())
}

/// The surface whose control rows across are the sections, `q` the
/// degree across and `knots` its knots that way.
fn rows_surface(alike: &[Nurbs], q: usize, knots: Vec<f64>) -> Result<NurbsSurface, &'static str> {
    let c = &alike[0];
    let (nu, nv) = (c.points().len(), alike.len());
    let mut points = Vec::with_capacity(nu * nv);
    let mut weights = Vec::with_capacity(nu * nv);
    for i in 0..nu {
        for s in alike {
            points.push(s.points()[i]);
            weights.push(s.weights()[i]);
        }
    }
    NurbsSurface::new(
        [c.degree(), q],
        [c.knots().to_vec(), knots],
        [nu, nv],
        points,
        weights,
        [c.is_periodic(), false],
    )
    .ok_or(DEGENERATE)
}

/// Straight between sections: the control rows are the sections'.
fn straight_through(alike: &[Nurbs], params: &[f64]) -> Result<NurbsSurface, &'static str> {
    let mut knots = vec![0.0];
    knots.extend(params.iter().copied());
    knots.push(1.0);
    rows_surface(alike, 1, knots)
}

/// How a loft is fitted through its rows at their values across.
type Skin<'a> = dyn Fn(&[Nurbs], &[f64]) -> Result<NurbsSurface, &'static str> + 'a;

/// A smooth loft with tension: through the sections and through a row
/// halfway between each pair, that row pulled by `pull` from where the
/// smooth loft runs toward the straight band (away for less than 0). So it
/// stays smooth at the sections.
fn pulled(
    alike: &[Nurbs],
    params: &[f64],
    smooth: &NurbsSurface,
    pull: f64,
    skin: &Skin<'_>,
) -> Result<NurbsSurface, &'static str> {
    let mut rows = Vec::with_capacity(2 * alike.len());
    let mut at = Vec::with_capacity(2 * alike.len());
    for j in 0..alike.len() {
        rows.push(alike[j].clone());
        at.push(params[j]);
        let Some(next) = alike.get(j + 1) else { break };
        let v = (params[j] + params[j + 1]) / 2.0;
        let fitted = smooth.iso(0, v).ok_or(DEGENERATE)?;
        let (a, b) = (&alike[j], next);
        // The straight band halfway: the homogeneous mean of the rows.
        let band = Nurbs::new(
            a.degree(),
            a.knots().to_vec(),
            a.points()
                .iter()
                .zip(b.points())
                .zip(a.weights().iter().zip(b.weights()))
                .map(|((p, q), (wp, wq))| (*p * *wp + *q * *wq) / (wp + wq))
                .collect(),
            a.weights()
                .iter()
                .zip(b.weights())
                .map(|(wp, wq)| (wp + wq) / 2.0)
                .collect(),
            a.is_periodic(),
        )
        .ok_or(DEGENERATE)?;
        let pair = Nurbs::alike(&[fitted, band]).ok_or(crate::loft::NOT_ALIKE)?;
        let (f, s) = (&pair[0], &pair[1]);
        let mut points = Vec::with_capacity(f.points().len());
        let mut weights = Vec::with_capacity(f.points().len());
        for i in 0..f.points().len() {
            let (wf, ws) = (f.weights()[i], s.weights()[i]);
            let w = wf * (1.0 - pull) + ws * pull;
            if w <= 0.0 {
                return Err(DEGENERATE);
            }
            points.push((f.points()[i] * wf * (1.0 - pull) + s.points()[i] * ws * pull) / w);
            weights.push(w);
        }
        rows.push(
            Nurbs::new(
                f.degree(),
                f.knots().to_vec(),
                points,
                weights,
                f.is_periodic(),
            )
            .ok_or(DEGENERATE)?,
        );
        at.push(v);
    }
    let rows = Nurbs::alike(&rows).ok_or(crate::loft::NOT_ALIKE)?;
    skin(&rows, &at)
}

/// The surfaces the sides make, for a preview: the patches of a ring, or
/// the loft through sections.
pub fn surfaces(
    model: &Model,
    sides: &[Side],
    preset: Preset,
) -> Result<Vec<NurbsSurface>, &'static str> {
    surfaces_guided(model, sides, preset, &[])
}

/// [`surfaces`], a loft pulled by `guides`.
pub fn surfaces_guided(
    model: &Model,
    sides: &[Side],
    preset: Preset,
    guides: &[Guide],
) -> Result<Vec<NurbsSurface>, &'static str> {
    let all = sides;
    let (sides, steer) = steered(all, preset);
    if steer.is_none()
        && let Some(j) = flat_joined(model, sides)
    {
        return surfaces_guided(model, &j, preset, guides);
    }
    match shape(sides, model.tol().dist * 10.0) {
        Shape::Ring { .. } if steer.is_some() => Err(STEER_FILL),
        Shape::Few if steer.is_some() => Err(STEER_FEW),
        Shape::Ring { turned } => ring_surfaces(model, sides, &turned, preset, guides),
        Shape::Sections => Ok(vec![loft_surface(model, all, preset, guides)?.0]),
        Shape::Few => Err(TOO_FEW),
        Shape::Open { .. } | Shape::Mixed => Err(OPEN),
    }
}

/// Values from 0 to 1 cutting it into `rows` equal parts, added to `cuts`.
fn with_rows(mut cuts: Vec<f64>, lo: f64, hi: f64, rows: usize) -> Vec<f64> {
    for k in 1..rows.clamp(1, MAX_ROWS) {
        let t = lo + (hi - lo) * k as f64 / rows as f64;
        if !cuts.iter().any(|c| (c - t).abs() <= (hi - lo) * 1e-6) {
            cuts.push(t);
        }
    }
    cuts.sort_by(f64::total_cmp);
    cuts
}

/// Where the vertices of `edges` fall on `c` (its ends included).
fn cuts_on(model: &Model, c: &Nurbs, edges: &[EdgeId], tol: f64) -> Vec<f64> {
    let (lo, hi) = c.domain();
    let mut out = vec![lo, hi];
    for e in edges {
        let Some(x) = model.edge(*e) else { continue };
        for p in [model.vertex(x.a), model.vertex(x.b)] {
            let t = c.closest(p, lo, hi);
            if c.eval(t).distance(p) <= tol
                && !out.iter().any(|k| (k - t).abs() <= (hi - lo) * 1e-6)
            {
                out.push(t);
            }
        }
    }
    out.sort_by(f64::total_cmp);
    out
}

/// Whether some face not in `new` walks `a` to `b` (so a new face beside
/// it should walk `b` to `a`).
fn walked_by_others(model: &Model, new: &BTreeSet<FaceId>, a: VertexId, b: VertexId) -> bool {
    model
        .faces()
        .any(|(id, f)| !new.contains(&id) && f.sides().any(|s| s.from == a && s.to == b))
}

/// The model with the sides' surface made, and its faces: a ring filled,
/// or a loft through sections. Edges inside the new surface are soft,
/// except where they lie on a picked side. Faces turn to match a face
/// already beside them.
pub fn made(
    model: &Model,
    sides: &[Side],
    preset: Preset,
) -> Result<(Model, Vec<FaceId>), &'static str> {
    made_guided(model, sides, preset, &[])
}

/// [`made`], a loft pulled by `guides`.
pub fn made_guided(
    model: &Model,
    sides: &[Side],
    preset: Preset,
    guides: &[Guide],
) -> Result<(Model, Vec<FaceId>), &'static str> {
    let tol10 = model.tol().dist * 10.0;
    let all = sides;
    let (sides, steer) = steered(all, preset);
    if steer.is_none()
        && let Some(j) = flat_joined(model, sides)
    {
        return made_guided(model, &j, preset, guides);
    }
    let picked: BTreeSet<EdgeId> = sides.iter().flat_map(|s| s.edges.clone()).collect();
    let mut w = model.clone();
    let mut faces = Vec::new();
    match shape(sides, tol10) {
        Shape::Ring { .. } if steer.is_some() => return Err(STEER_FILL),
        Shape::Few if steer.is_some() => return Err(STEER_FEW),
        Shape::Ring { turned } => {
            let surfs = ring_surfaces(model, sides, &turned, preset, guides)?;
            let mut ring = round(sides, &turned);
            // Edges of each side, as fractions of the side round the ring.
            let mut side_cuts: Vec<Vec<f64>> = (0..sides.len())
                .map(|i| cuts_on(model, &ring[i], &sides[i].edges, tol10))
                .collect();
            // A three-sided ring with a tip is laid as four sides, the
            // fourth shrunk to the tip.
            if let Some((t, four_sides)) = tipped(&ring) {
                side_cuts = vec![
                    side_cuts[(t + 1) % 3].clone(),
                    side_cuts[(t + 2) % 3].clone(),
                    Vec::new(),
                    side_cuts[t].clone(),
                ];
                ring = four_sides;
            }
            let n = ring.len();
            let lay_one = |w: &mut Model, s: NurbsSurface, us: Vec<f64>, vs: Vec<f64>, flip| {
                crate::loft::lay_at(w, s, us, &vs, flip)
            };
            // Which way round: against a face already on the first side.
            let corner = crate::sticky::vertex_at;
            let flip = {
                let c0 = ring[0].eval(0.0);
                let c1 = ring[0].eval(side_cuts[0].get(1).copied().unwrap_or(1.0));
                match (corner(model, c0), corner(model, c1)) {
                    (Some(a), Some(b)) => walked_by_others(model, &BTreeSet::new(), a, b),
                    _ => false,
                }
            };
            if n == 4 {
                // The top runs backwards round the ring.
                let mut us = side_cuts[0].clone();
                for t in &side_cuts[2] {
                    let t = 1.0 - t;
                    if !us.iter().any(|k| (k - t).abs() <= 1e-6) {
                        us.push(t);
                    }
                }
                us.sort_by(f64::total_cmp);
                let mut vs: Vec<f64> = side_cuts[1].clone();
                for t in &side_cuts[3] {
                    let t = 1.0 - t;
                    if !vs.iter().any(|k| (k - t).abs() <= 1e-6) {
                        vs.push(t);
                    }
                }
                vs.sort_by(f64::total_cmp);
                let vs = with_rows(vs, 0.0, 1.0, preset.rows);
                let s = surfs.into_iter().next().ok_or(DEGENERATE)?;
                let s = reparam(s);
                faces.extend(lay_one(&mut w, s, us, vs, flip)?);
            } else {
                // Patch i: u along the first half of side i, v back along
                // the second half of side i - 1. A cut on one half runs
                // across to an inner curve, which the next patch shares,
                // so both halves' cuts go into both directions.
                let half = |cuts: &[f64], second: bool| -> Vec<f64> {
                    cuts.iter()
                        .filter_map(|t| {
                            let x = if second { (1.0 - t) * 2.0 } else { t * 2.0 };
                            (x > 1e-6 && x < 1.0 - 1e-6).then_some(x)
                        })
                        .collect()
                };
                let own_u = |i: usize| half(&side_cuts[i], false);
                let own_v = |i: usize| half(&side_cuts[(i + n - 1) % n], true);
                let both = |a: Vec<f64>, b: Vec<f64>| {
                    let mut c = vec![0.0, 1.0];
                    c.extend(a);
                    c.extend(b);
                    c.sort_by(f64::total_cmp);
                    c.dedup_by(|a, b| (*a - *b).abs() <= 1e-6);
                    with_rows(c, 0.0, 1.0, preset.rows)
                };
                for (i, s) in surfs.into_iter().enumerate() {
                    // The top is the inner curve the patch before shares
                    // as its right; the right is the next patch's top.
                    let us = both(own_u(i), own_v((i + n - 1) % n));
                    let vs = both(own_v(i), own_u((i + 1) % n));
                    faces.extend(lay_one(&mut w, reparam(s), us, vs, flip)?);
                }
            }
        }
        Shape::Sections => {
            let (surface, params, through) = loft_surface(model, all, preset, guides)?;
            let last = params.len() - 1;
            let mut vs = Vec::new();
            for k in 0..params.len() {
                vs.push(params[k]);
                if k + 1 < params.len() {
                    let extra = with_rows(Vec::new(), params[k], params[k + 1], preset.rows);
                    vs.extend(extra);
                }
            }
            let closed = sides[0].curve.is_closed();
            let flipped = closed && {
                let [(a, _), (b, _)] = surface.domain();
                let p = surface.eval(a, b);
                surface.normal(a, b).dot(p - middle(&sides[0].curve)) < 0.0
            };
            let rows: Vec<(f64, Vec<EdgeId>)> = vs
                .iter()
                .map(|v| {
                    let on = params
                        .iter()
                        .position(|q| (q - v).abs() <= 1e-12)
                        .filter(|k| through || *k == 0 || *k == last)
                        .map(|k| sides[k % sides.len()].edges.clone())
                        .unwrap_or_default();
                    (*v, on)
                })
                .collect();
            let laid = crate::loft::lay(&mut w, surface, &rows, flipped)?;
            // Caps close the open flat ends of a loft through closed
            // sections (brief 66 part 5).
            let caps = if preset.caps && !preset.closed && sides.iter().all(|s| s.curve.is_closed())
            {
                crate::loft::cap(&mut w, &laid)?
            } else {
                Vec::new()
            };
            faces.extend(laid);
            faces.extend(caps);
        }
        Shape::Few => return Err(TOO_FEW),
        Shape::Open { .. } | Shape::Mixed => return Err(OPEN),
    }
    // Soft inside: an edge between two new faces that is not a picked side.
    let new: BTreeSet<FaceId> = faces.iter().copied().collect();
    // Each side's box (a curve lies inside its control points' box), so
    // most edges are ruled out without looking along the curve.
    let boxes: Vec<(DVec3, DVec3)> = sides
        .iter()
        .map(|s| {
            let pts = s.curve.points();
            let lo = pts.iter().fold(DVec3::splat(f64::MAX), |a, p| a.min(*p));
            let hi = pts.iter().fold(DVec3::splat(f64::MIN), |a, p| a.max(*p));
            (lo - DVec3::splat(tol10), hi + DVec3::splat(tol10))
        })
        .collect();
    let on_picked = |w: &Model, e: EdgeId| {
        picked.contains(&e)
            || w.edge(e).is_some_and(|x| {
                let (a, b) = (w.vertex(x.a), w.vertex(x.b));
                let mid = x.curve.point(a, b, 0.5);
                sides.iter().zip(&boxes).any(|(s, (lo, hi))| {
                    if mid.cmplt(*lo).any() || mid.cmpgt(*hi).any() {
                        return false;
                    }
                    let (lo, hi) = s.curve.domain();
                    s.curve.eval(s.curve.closest(mid, lo, hi)).distance(mid) <= tol10
                })
            })
    };
    let inner: Vec<EdgeId> = w
        .edge_faces()
        .into_iter()
        .filter(|(_, fs)| fs.len() == 2 && fs.iter().all(|f| new.contains(f)))
        .map(|(e, _)| e)
        .collect();
    for e in inner {
        if !on_picked(&w, e) {
            w.set_soft(e, true, true);
        }
    }
    Ok((w, faces))
}

/// The model with the surface the sides (each a list of edges, in the
/// order picked) make ([`made`]), or why not.
pub fn made_from(
    model: &Model,
    sides: &[Vec<EdgeId>],
    preset: Preset,
    starts: &[Option<f64>],
    guides: &[Guide],
) -> Result<(Model, Vec<FaceId>), &'static str> {
    let list: Vec<Side> = sides
        .iter()
        .map(|e| side(model, e))
        .collect::<Result<_, _>>()?;
    made_guided(model, &with_starts(list, starts), preset, guides)
}

/// Make the surface the sides make ([`made_from`]). The model is left
/// alone when refused.
pub fn make(
    model: &mut Model,
    sides: &[Vec<EdgeId>],
    preset: Preset,
    starts: &[Option<f64>],
    guides: &[Guide],
) -> Result<Vec<FaceId>, &'static str> {
    let (w, faces) = made_from(model, sides, preset, starts, guides)?;
    *model = w;
    Ok(faces)
}

/// The same surface over 0 to 1 both ways.
fn reparam(s: NurbsSurface) -> NurbsSurface {
    let [(u0, u1), (v0, v1)] = s.domain();
    let [ku, kv] = s.knots();
    let ku: Vec<f64> = ku.iter().map(|k| (k - u0) / (u1 - u0)).collect();
    let kv: Vec<f64> = kv.iter().map(|k| (k - v0) / (v1 - v0)).collect();
    NurbsSurface::new(
        s.degree(),
        [ku, kv],
        s.count(),
        s.points().to_vec(),
        s.weights().to_vec(),
        s.periodic(),
    )
    .unwrap_or(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sticky::{add_arc, add_segment};
    use std::f64::consts::FRAC_PI_2;

    /// Three quarter circles round the corner of a unit sphere.
    fn octant() -> (Model, Vec<Side>) {
        let mut m = Model::new();
        let mut sides = Vec::new();
        for (axis, start) in [
            (DVec3::X, DVec3::Y),
            (DVec3::Y, DVec3::Z),
            (DVec3::Z, DVec3::X),
        ] {
            let added = add_arc(&mut m, DVec3::ZERO, axis, 1.0, start, FRAC_PI_2);
            sides.push(added.edges);
        }
        let sides = sides.iter().map(|e| side(&m, e).unwrap()).collect();
        (m, sides)
    }

    /// Every edge of `faces` that only one of them uses lies on `on`;
    /// across every edge two of them share, their normals agree within
    /// `max_deg`.
    fn exact_and_smooth(m: &Model, faces: &[FaceId], on: impl Fn(DVec3) -> f64, max_deg: f64) {
        let ef = m.edge_faces();
        let new: BTreeSet<FaceId> = faces.iter().copied().collect();
        let mut seams = 0;
        for (e, fs) in ef {
            let fs: Vec<FaceId> = fs.into_iter().filter(|f| new.contains(f)).collect();
            let x = m.edge(e).unwrap();
            let (a, b) = (m.vertex(x.a), m.vertex(x.b));
            let pts: Vec<DVec3> = (0..=10)
                .map(|k| x.curve.point(a, b, k as f64 / 10.0))
                .collect();
            match fs.as_slice() {
                [_] => {
                    for p in &pts {
                        assert!(on(*p).abs() < 1e-9, "a side keeps its shape: {}", on(*p));
                    }
                }
                [f, g] => {
                    seams += 1;
                    assert!(x.soft, "an inner edge is soft");
                    let s1 = m.face(*f).unwrap().surface.clone();
                    let s2 = m.face(*g).unwrap().surface.clone();
                    for p in &pts {
                        let (n1, n2) = (s1.normal_at(*p), s2.normal_at(*p));
                        let deg = n1.angle_between(n2).to_degrees();
                        assert!(deg < max_deg, "a crease of {deg:.2} degrees at {p}");
                    }
                }
                _ => {}
            }
        }
        assert!(seams > 0);
    }

    #[test]
    fn sides_picked_out_of_order_are_put_round_the_ring() {
        let mut m = Model::new();
        let sq = [
            DVec3::ZERO,
            DVec3::new(3.0, 0.0, 0.5),
            DVec3::new(3.0, 3.0, 0.0),
            DVec3::new(0.0, 3.0, 0.5),
        ];
        let mut edges = Vec::new();
        for i in 0..4 {
            add_segment(&mut m, sq[i], sq[(i + 1) % 4]);
            edges.push(m.edges().last().unwrap().0);
        }
        // Picked as 0, 2, 1, 3: 0 and 2 do not touch.
        let picked: Vec<Side> = [0, 2, 1, 3]
            .iter()
            .map(|i| side(&m, &[edges[*i]]).unwrap())
            .collect();
        assert_eq!(shape(&picked, 1e-6), Shape::Mixed);
        let order = ring_order(&picked, 1e-6).unwrap();
        let ordered: Vec<Side> = order.iter().map(|i| picked[*i].clone()).collect();
        assert!(matches!(shape(&ordered, 1e-6), Shape::Ring { .. }));
        // Three of them, out of order: an open chain.
        let three: Vec<Side> = [0, 2, 1].iter().map(|i| picked[*i].clone()).collect();
        let order = ring_order(&three, 1e-6).unwrap();
        let ordered: Vec<Side> = order.iter().map(|i| three[*i].clone()).collect();
        assert!(matches!(shape(&ordered, 1e-6), Shape::Open { .. }));
        // Apart, or branching: no order.
        assert!(ring_order(&[picked[0].clone(), picked[1].clone()], 1e-6).is_none());
    }

    #[test]
    fn three_arcs_round_a_corner_fill_with_three_faces_meeting_in_the_middle() {
        let (m, sides) = octant();
        assert!(matches!(shape(&sides, 1e-6), Shape::Ring { .. }));
        let (w, faces) = made(&m, &sides, Preset::default()).unwrap();
        assert_eq!(faces.len(), 3);
        assert!(
            crate::check::problems(&w).is_empty(),
            "{:?}",
            crate::check::problems(&w)
        );
        exact_and_smooth(&w, &faces, |p| p.length() - 1.0, 2.0);
        // Close to the sphere inside, too.
        for f in &faces {
            let face = w.face(*f).unwrap();
            let patch = face.surface.patch().unwrap();
            let [(u0, u1), (v0, v1)] = patch.range();
            let p = patch.surface.eval((u0 + u1) / 2.0, (v0 + v1) / 2.0);
            assert!((p.length() - 1.0).abs() < 0.02, "{}", p.length());
        }
        // The three faces share one centre vertex.
        let shared = w
            .vertices()
            .filter(|(v, _)| faces.iter().all(|f| w.face(*f).unwrap().uses_vertex(*v)))
            .count();
        assert_eq!(shared, 1);
    }

    #[test]
    fn a_ring_of_four_stays_one_patch_and_five_fill_smoothly() {
        let mut m = Model::new();
        let sq = [
            DVec3::ZERO,
            DVec3::new(2.0, 0.0, 0.5),
            DVec3::new(2.0, 2.0, 0.0),
            DVec3::new(0.0, 2.0, 0.5),
        ];
        let mut sides = Vec::new();
        for i in 0..4 {
            let e = add_segment(&mut m, sq[i], sq[(i + 1) % 4]).edges;
            sides.push(side(&m, &e).unwrap());
        }
        let (w, faces) = made(&m, &sides, Preset::default()).unwrap();
        assert_eq!(faces.len(), 1);
        assert!(crate::check::problems(&w).is_empty());

        // Five arcs round a cap of a sphere.
        let mut m = Model::new();
        let corners: Vec<DVec3> = (0..5)
            .map(|k| {
                let a = k as f64 * std::f64::consts::TAU / 5.0;
                DVec3::new(a.cos() * 0.8, a.sin() * 0.8, 0.6)
            })
            .collect();
        let mut sides = Vec::new();
        for i in 0..5 {
            let (a, b) = (corners[i], corners[(i + 1) % 5]);
            // The great circle through a and b.
            let axis = a.cross(b).normalize();
            let added = add_arc(&mut m, DVec3::ZERO, axis, 1.0, a, a.angle_between(b));
            sides.push(side(&m, &added.edges).unwrap());
        }
        let (w, faces) = made(&m, &sides, Preset::default()).unwrap();
        assert_eq!(faces.len(), 5);
        assert!(
            crate::check::problems(&w).is_empty(),
            "{:?}",
            crate::check::problems(&w)
        );
        exact_and_smooth(&w, &faces, |p| p.length() - 1.0, 2.0);
    }

    #[test]
    fn separate_curves_loft_in_the_order_picked_smooth_or_straight() {
        let mut m = Model::new();
        let mut sides = Vec::new();
        for (y, z) in [(0.0, 0.0), (1.0, 1.0), (2.0, 0.0)] {
            let e = add_segment(&mut m, DVec3::new(0.0, y, z), DVec3::new(3.0, y, z)).edges;
            sides.push(side(&m, &e).unwrap());
        }
        assert_eq!(shape(&sides, 1e-6), Shape::Sections);
        let smooth = surfaces(&m, &sides, Preset::default()).unwrap();
        let straight = surfaces(
            &m,
            &sides,
            Preset {
                style: Style::Straight,
                ..Preset::default()
            },
        )
        .unwrap();
        // Halfway between the first two sections: the smooth one bulges
        // above the straight line.
        let at = |s: &NurbsSurface| {
            let v = s.closest(DVec3::new(1.5, 0.5, 2.0), s.domain());
            s.eval(v.0, v.1)
        };
        assert!(at(&smooth[0]).z > at(&straight[0]).z + 0.05);
        assert!((straight[0].degree()[1]) == 1);
        let (w, faces) = made(
            &m,
            &sides,
            Preset {
                rows: 3,
                ..Preset::default()
            },
        )
        .unwrap();
        assert_eq!(faces.len(), 6, "two gaps, three rows each");
        assert!(crate::check::problems(&w).is_empty());
        // The middle section stays a hard edge; the added rows are soft.
        let hard_inside = w
            .edges()
            .filter(|(_, e)| {
                !e.soft
                    && [e.a, e.b]
                        .iter()
                        .all(|v| (w.vertex(*v).y - 1.0).abs() < 1e-9)
            })
            .count();
        assert_eq!(hard_inside, 1);
    }

    /// Three straight sections, the middle one raised: a loft of each
    /// style, and how high it runs at the middle section and halfway to it.
    fn styled(style: Style, tension: u8) -> (f64, f64, usize) {
        let mut m = Model::new();
        let mut sides = Vec::new();
        for (y, z) in [(0.0, 0.0), (1.0, 1.0), (2.0, 0.0)] {
            let e = add_segment(&mut m, DVec3::new(0.0, y, z), DVec3::new(3.0, y, z)).edges;
            sides.push(side(&m, &e).unwrap());
        }
        let p = Preset {
            style,
            tension,
            ..Preset::default()
        };
        let s = &surfaces(&m, &sides, p).unwrap()[0];
        // The surface where it crosses y (the sections run along x).
        let z_at = |y: f64| {
            let mut best = (f64::MAX, 0.0);
            for k in 0..=400 {
                let p = s.eval(0.5, k as f64 / 400.0);
                if (p.y - y).abs() < best.0 {
                    best = ((p.y - y).abs(), p.z);
                }
            }
            best.1
        };
        let (_, faces) = made(&m, &sides, p).unwrap();
        (z_at(1.0), z_at(0.5), faces.len())
    }

    #[test]
    fn loft_styles_and_tension() {
        let (mid, half, faces) = styled(Style::Normal, TENSION);
        assert!((mid - 1.0).abs() < 1e-3, "through the middle: {mid}");
        assert_eq!(faces, 2);
        let (_, straight_half, _) = styled(Style::Straight, TENSION);
        assert!((straight_half - 0.5).abs() < 1e-3);
        assert!(half > straight_half + 0.05, "smooth bulges");
        // More tension pulls toward the straight band, less bulges more,
        // and the middle section stays on the surface.
        let (tmid, tight, _) = styled(Style::Normal, 100);
        let (lmid, loose, _) = styled(Style::Normal, 0);
        assert!((tmid - 1.0).abs() < 1e-3 && (lmid - 1.0).abs() < 1e-3);
        assert!(
            tight < half - 0.01 && tight > straight_half,
            "{tight} {half}"
        );
        assert!(loose > half + 0.01, "{loose} {half}");
        // Tight is between Normal and Straight; tension does nothing to
        // Straight.
        let (_, t, _) = styled(Style::Tight, TENSION);
        assert!(t < half - 0.01 && t > straight_half);
        assert_eq!(styled(Style::Straight, 0).1, straight_half);
        // Loose passes below the middle section and still makes faces.
        let (lm, _, lf) = styled(Style::Loose, TENSION);
        assert!(lm < 0.9, "{lm}");
        assert_eq!(lf, 2);
        // Uniform: the gaps are equal here, so it is the Normal loft.
        let (um, uh, _) = styled(Style::Uniform, TENSION);
        assert!((um - mid).abs() < 1e-9 && (uh - half).abs() < 1e-9);
    }

    #[test]
    fn a_held_end_leaves_the_face_it_bounds_along_it() {
        // A flat face in z = 0 below y = 0; its edge at y = 0 lofted to a
        // line above and beyond.
        let mut m = Model::new();
        crate::add_rect(&mut m, 0.0, -1.0, 3.0, 0.0, 0.0);
        let edge = m
            .edges()
            .find(|(_, e)| [e.a, e.b].iter().all(|v| m.vertex(*v).y.abs() < 1e-9))
            .map(|(id, _)| id)
            .unwrap();
        let far = add_segment(&mut m, DVec3::new(0.0, 2.0, 2.0), DVec3::new(3.0, 2.0, 2.0)).edges;
        let sides = vec![side(&m, &[edge]).unwrap(), side(&m, &far).unwrap()];
        // How steeply it rises just past the edge, along the middle.
        let rise = |p: Preset| {
            let s = &surfaces(&m, &sides, p).unwrap()[0];
            let [(u0, u1), (v0, v1)] = s.domain();
            let u = (u0 + u1) / 2.0;
            let (a, b) = (s.eval(u, v0), s.eval(u, v0 + (v1 - v0) * 0.01));
            let start = if a.y.abs() < 1e-9 {
                (a, b)
            } else {
                (s.eval(u, v1), s.eval(u, v1 - (v1 - v0) * 0.01))
            };
            let d = start.1 - start.0;
            d.z / d.y
        };
        let free = Preset::default();
        assert!((rise(free) - 1.0).abs() < 1e-6, "straight up the slope");
        let held = |kind| Preset {
            ends: [
                End {
                    kind,
                    weight: END_WEIGHT,
                },
                End::default(),
            ],
            ..Preset::default()
        };
        assert!(
            rise(held(EndKind::Tangent)).abs() < 0.05,
            "{}",
            rise(held(EndKind::Tangent))
        );
        assert!(rise(held(EndKind::Curvature)).abs() < 0.01);
        // Its arrow points away from the face, as long as the loft.
        let arrows = end_arrows(&m, &sides, held(EndKind::Tangent), &BTreeSet::new());
        assert_eq!(arrows.len(), 1);
        let a = arrows[0];
        assert_eq!(a.end, 0);
        assert!(a.dir.normalize().distance(DVec3::Y) < 1e-9, "{}", a.dir);
        assert!((a.dir.length() - 8.0_f64.sqrt()).abs() < 1e-9);
        // A heavier weight carries it further along the face's direction.
        let heavy = Preset {
            ends: [
                End {
                    kind: EndKind::Tangent,
                    weight: 25,
                },
                End::default(),
            ],
            ..Preset::default()
        };
        assert!(rise(heavy).abs() < 0.05);
        // It makes faces, and a loft between two free sections without a
        // face holds square to the section.
        let (w, faces) = made(&m, &sides, held(EndKind::Curvature)).unwrap();
        assert_eq!(faces.len(), 1);
        assert!(crate::check::problems(&w).is_empty());
    }

    #[test]
    fn a_start_point_set_by_hand_twists_the_loft_there() {
        let mut m = Model::new();
        let tau = std::f64::consts::TAU;
        let a = crate::add_arc(&mut m, DVec3::ZERO, DVec3::Z, 1.0, DVec3::X, tau).edges;
        let b = crate::add_arc(
            &mut m,
            DVec3::new(0.0, 0.0, 2.0),
            DVec3::Z,
            1.0,
            DVec3::X,
            tau,
        )
        .edges;
        let sides = vec![side(&m, &a).unwrap(), side(&m, &b).unwrap()];
        let dots = start_points(&m, &sides);
        assert!(dots[0].unwrap().distance(DVec3::X) < 1e-9);
        assert!(dots[1].unwrap().distance(DVec3::new(1.0, 0.0, 2.0)) < 1e-9);
        // The top one started a quarter of the way round.
        let twisted = with_starts(sides.clone(), &[None, Some(0.25)]);
        let dots = start_points(&m, &twisted);
        let top = dots[1].unwrap();
        assert!((top.z - 2.0).abs() < 1e-9);
        assert!(
            top.truncate().distance(DVec3::X.truncate()) > 1.0,
            "moved round: {top}"
        );
        let s = &surfaces(&m, &twisted, Preset::default()).unwrap()[0];
        let [(u0, _), (v0, v1)] = s.domain();
        assert!(s.eval(u0, v0).distance(DVec3::X) < 1e-9);
        assert!(s.eval(u0, v1).distance(top) < 1e-9, "the seam runs to it");
        let (w, faces) = made(&m, &twisted, Preset::default()).unwrap();
        assert!(!faces.is_empty());
        assert!(crate::check::problems(&w).is_empty());
        // A start on the first section moves the next too (it starts
        // beside it).
        let both = with_starts(sides, &[Some(0.5)]);
        let dots = start_points(&m, &both);
        assert!(dots[0].unwrap().distance(-DVec3::X) < 1e-9);
        assert!(dots[1].unwrap().distance(DVec3::new(-1.0, 0.0, 2.0)) < 1e-9);
    }

    /// A four-sided fill pulled at its middle goes there, its sides stay,
    /// and a three-sided one with a tip is one patch that can be pulled too.
    #[test]
    fn a_fill_is_pulled_at_a_spot_and_its_sides_stay() {
        let mut m = Model::new();
        let c = [
            DVec3::ZERO,
            DVec3::new(2.0, 0.0, 0.0),
            DVec3::new(2.0, 2.0, 0.0),
            DVec3::new(0.0, 2.0, 0.0),
        ];
        let edges: Vec<Vec<EdgeId>> = (0..4)
            .map(|i| add_segment(&mut m, c[i], c[(i + 1) % 4]).edges)
            .collect();
        let sides: Vec<Side> = edges.iter().map(|e| side(&m, e).unwrap()).collect();
        assert_eq!(
            pull_spots(&m, &sides, Preset::default()),
            vec![(0, 0.5, 0.5)]
        );
        let pull = Guide {
            u: 0.5,
            v: 0.5,
            by: DVec3::new(0.0, 0.0, 0.5),
            patch: 0,
        };
        let s = &surfaces_guided(&m, &sides, Preset::default(), &[pull]).unwrap()[0];
        let [(u0, u1), (v0, v1)] = s.domain();
        let mid = s.eval((u0 + u1) / 2.0, (v0 + v1) / 2.0);
        assert!(mid.distance(DVec3::new(1.0, 1.0, 0.5)) < 1e-9, "{mid}");
        for t in [0.0, 0.3, 0.7, 1.0] {
            let (u, v) = (u0 + (u1 - u0) * t, v0 + (v1 - v0) * t);
            for p in [s.eval(u, v0), s.eval(u, v1), s.eval(u0, v), s.eval(u1, v)] {
                assert!(p.z.abs() < 1e-12, "a side moved: {p}");
            }
        }
        let (w, faces) = made_guided(&m, &sides, Preset::default(), &[pull]).unwrap();
        assert!(!faces.is_empty());
        assert!(crate::check::problems(&w).is_empty());
        // A long thin triangle with a curved base (a hull's bottom): one
        // patch to its tip, which can be pulled.
        let mut m = Model::new();
        let tip = DVec3::new(0.5, 6.0, 0.0);
        let base = add_arc(
            &mut m,
            DVec3::new(0.5, 0.0, 0.5),
            -DVec3::Y,
            0.5f64.sqrt(),
            DVec3::new(-1.0, 0.0, -1.0).normalize(),
            FRAC_PI_2,
        )
        .edges;
        let edges = [
            base,
            add_segment(&mut m, DVec3::new(1.0, 0.0, 0.0), tip).edges,
            add_segment(&mut m, tip, DVec3::ZERO).edges,
        ];
        let sides: Vec<Side> = edges.iter().map(|e| side(&m, e).unwrap()).collect();
        assert_eq!(surfaces(&m, &sides, Preset::default()).unwrap().len(), 1);
        assert_eq!(pull_spots(&m, &sides, Preset::default()).len(), 1);
        let (w, faces) = made(&m, &sides, Preset::default()).unwrap();
        assert_eq!(faces.len(), 1);
        assert!(crate::check::problems(&w).is_empty());
        // The sphere's corner (three even corners) still splits in three.
        let (m, sides) = octant();
        assert_eq!(surfaces(&m, &sides, Preset::default()).unwrap().len(), 3);
    }

    /// A fill beside a flat face, held Tangent, leaves the face's edge
    /// along it (the face carries on smoothly); Curvature also starts it
    /// flat, as the face is; Free leaves at its own slope.
    #[test]
    fn a_fill_held_at_its_sides_carries_on_from_the_face_beside_it() {
        let mut m = Model::new();
        crate::add_rect(&mut m, 0.0, -2.0, 2.0, 0.0, 0.0);
        let c = [
            DVec3::ZERO,
            DVec3::new(2.0, 0.0, 0.0),
            DVec3::new(2.0, 1.0, 2.0),
            DVec3::new(0.0, 1.0, 2.5),
        ];
        let on_face = m
            .edges()
            .find(|(_, e)| [e.a, e.b].iter().all(|v| m.vertex(*v).y.abs() < 1e-9))
            .map(|(id, _)| id)
            .unwrap();
        let mut edges = vec![vec![on_face]];
        for i in 1..4 {
            edges.push(add_segment(&mut m, c[i], c[(i + 1) % 4]).edges);
        }
        let sides: Vec<Side> = edges.iter().map(|e| side(&m, e).unwrap()).collect();
        let held = |kind| Preset {
            sides: End {
                kind,
                weight: END_WEIGHT,
            },
            ..Preset::default()
        };
        // At shares along the edge on the face: the slope leaving it, and
        // the bend across it (the second derivative off its plane, over
        // the first's length squared).
        let leaving = |p: Preset, t: f64| {
            let s = &surfaces(&m, &sides, p).unwrap()[0];
            let [(u0, u1), (v0, v1)] = s.domain();
            let u = u0 + (u1 - u0) * t;
            assert!(s.eval(u, v0).y.abs() < 1e-9 && s.eval(u, v0).z.abs() < 1e-9);
            let h = (v1 - v0) * 1e-4;
            let (a, b, c) = (s.eval(u, v0), s.eval(u, v0 + h), s.eval(u, v0 + 2.0 * h));
            let d1 = (b - a) / h;
            let d2 = (c - b * 2.0 + a) / (h * h);
            (d1.z / d1.y, d2.z / d1.length_squared())
        };
        for t in [0.3, 0.5, 0.7] {
            let (free, _) = leaving(Preset::default(), t);
            assert!(free > 1.0, "free rises at its own slope: {free}");
            let (tangent, _) = leaving(held(EndKind::Tangent), t);
            assert!(tangent.abs() < 0.01, "tangent at {t}: {tangent}");
            let (curv, bend) = leaving(held(EndKind::Curvature), t);
            assert!(curv.abs() < 0.01, "curvature at {t}: {curv}");
            assert!(bend.abs() < 0.05, "flat like the face at {t}: {bend}");
        }
        // The other sides (no face) stay put.
        let s = &surfaces(&m, &sides, held(EndKind::Curvature)).unwrap()[0];
        let [(u0, u1), (v0, v1)] = s.domain();
        for t in [0.0, 0.3, 0.5, 1.0] {
            let (u, v) = (u0 + (u1 - u0) * t, v0 + (v1 - v0) * t);
            let far = s.eval(u, v1);
            assert!((far.y - 1.0).abs() < 1e-9, "{far}");
            assert!(
                (far.z - (2.0 + 0.5 * (1.0 - far.x / 2.0))).abs() < 1e-9,
                "{far}"
            );
            for p in [s.eval(u0, v), s.eval(u1, v)] {
                let x = if p.x < 1.0 { 0.0 } else { 2.0 };
                assert!(p.x == x && (p.z - p.y * (2.0 + 0.5 * (1.0 - x / 2.0))).abs() < 1e-9);
            }
        }
        let (w, faces) = made(&m, &sides, held(EndKind::Tangent)).unwrap();
        assert!(!faces.is_empty());
        assert!(crate::check::problems(&w).is_empty());
        // It reads back from a file, and a free one writes nothing new.
        let p = held(EndKind::Curvature);
        let back: Preset = serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
        assert_eq!(back, p);
        assert!(
            !serde_json::to_string(&Preset::default())
                .unwrap()
                .contains("sides")
        );
    }

    /// A five-sided fill (split round a centre point) beside a flat face,
    /// held Tangent, leaves the face's edge along it in every patch there,
    /// and its patches still meet; the held side shows an arrow.
    #[test]
    fn a_split_fill_held_at_its_sides_carries_on_from_the_face() {
        let mut m = Model::new();
        crate::add_rect(&mut m, 0.0, -2.0, 2.0, 0.0, 0.0);
        let on_face = m
            .edges()
            .find(|(_, e)| [e.a, e.b].iter().all(|v| m.vertex(*v).y.abs() < 1e-9))
            .map(|(id, _)| id)
            .unwrap();
        let c = [
            DVec3::new(2.0, 0.0, 0.0),
            DVec3::new(2.5, 1.5, 1.0),
            DVec3::new(1.0, 2.5, 2.0),
            DVec3::new(-0.5, 1.5, 1.0),
            DVec3::ZERO,
        ];
        let mut edges = vec![vec![on_face]];
        for i in 0..4 {
            edges.push(add_segment(&mut m, c[i], c[i + 1]).edges);
        }
        let sides: Vec<Side> = edges.iter().map(|e| side(&m, e).unwrap()).collect();
        let held = |kind| Preset {
            sides: End {
                kind,
                weight: END_WEIGHT,
            },
            ..Preset::default()
        };
        // The steepest the fill leaves the face's edge, over its patches.
        let steepest = |p: Preset| {
            let all = surfaces(&m, &sides, p).unwrap();
            assert_eq!(all.len(), 5);
            let mut worst: f64 = 0.0;
            let mut seen = 0;
            for s in &all {
                let [(u0, u1), (v0, v1)] = s.domain();
                for k in 1..10 {
                    let t = k as f64 / 10.0;
                    for (u, v) in [(u0 + (u1 - u0) * t, v0), (u0, v0 + (v1 - v0) * t)] {
                        let q = s.eval(u, v);
                        if q.y.abs() < 1e-9 && q.z.abs() < 1e-9 && q.x > 0.1 && q.x < 1.9 {
                            let n = s.normal(u, v);
                            let deg = n.angle_between(DVec3::Z).min(n.angle_between(-DVec3::Z));
                            worst = worst.max(deg.to_degrees());
                            seen += 1;
                        }
                    }
                }
            }
            assert!(seen >= 6, "{seen}");
            worst
        };
        assert!(steepest(Preset::default()) > 20.0);
        let tangent = steepest(held(EndKind::Tangent));
        assert!(tangent < 1.0, "{tangent}");
        let curv = steepest(held(EndKind::Curvature));
        assert!(curv < 1.0, "{curv}");
        let (w, faces) = made(&m, &sides, held(EndKind::Tangent)).unwrap();
        assert!(faces.len() >= 5);
        assert!(crate::check::problems(&w).is_empty());
        // One arrow, at the face's edge, along the face away from it.
        let arrows = fill_arrows(&m, &sides, held(EndKind::Tangent));
        assert_eq!(arrows.len(), 1);
        assert_eq!(arrows[0].end, FILL_SIDES);
        assert!(arrows[0].at.distance(DVec3::new(1.0, 0.0, 0.0)) < 1e-9);
        assert!(arrows[0].dir.normalize().distance(DVec3::Y) < 1e-9);
        assert!(fill_arrows(&m, &sides, Preset::default()).is_empty());
    }

    /// A fill split round a centre point is pulled at its centre: the
    /// centre goes there, the patches still meet, the sides stay.
    #[test]
    fn a_split_fill_is_pulled_at_its_centre() {
        let (m, sides) = octant();
        assert_eq!(
            pull_spots(&m, &sides, Preset::default()),
            vec![(0, 1.0, 1.0)]
        );
        let plain = surfaces(&m, &sides, Preset::default()).unwrap();
        let end = |s: &NurbsSurface, u: f64, v: f64| {
            let [(u0, u1), (v0, v1)] = s.domain();
            s.eval(u0 + (u1 - u0) * u, v0 + (v1 - v0) * v)
        };
        let centre = end(&plain[0], 1.0, 1.0);
        let by = centre.normalize() * 0.2;
        let pull = Guide {
            u: 1.0,
            v: 1.0,
            by,
            patch: 0,
        };
        let pulled = surfaces_guided(&m, &sides, Preset::default(), &[pull]).unwrap();
        assert_eq!(pulled.len(), 3);
        for s in &pulled {
            let c = end(s, 1.0, 1.0);
            assert!(c.distance(centre + by) < 1e-9, "{c}");
        }
        for (k, (a, b)) in plain.iter().zip(&pulled).enumerate() {
            let next = &pulled[(k + 1) % 3];
            for t in [0.0, 0.25, 0.5, 0.75, 1.0] {
                // The sides (v = 0 and u = 0) stay on the sphere.
                assert!(end(a, t, 0.0).distance(end(b, t, 0.0)) < 1e-12);
                assert!(end(a, 0.0, t).distance(end(b, 0.0, t)) < 1e-12);
                // Patch k's u = 1 is patch k + 1's v = 1, and they meet
                // smoothly there.
                let gap = end(b, 1.0, t).distance(end(next, t, 1.0));
                assert!(gap < 1e-9, "patches part by {gap}");
                if t > 0.0 && t < 1.0 {
                    let normal = |s: &NurbsSurface, u: f64, v: f64| {
                        let [(u0, u1), (v0, v1)] = s.domain();
                        s.normal(u0 + (u1 - u0) * u, v0 + (v1 - v0) * v)
                    };
                    let (na, nb) = (normal(b, 1.0, t), normal(next, t, 1.0));
                    let deg = na.angle_between(nb).min(na.angle_between(-nb)).to_degrees();
                    assert!(deg < 1.0, "a crease of {deg} degrees at {t}");
                }
            }
            // Its middle moved out too, less than the centre.
            let rise = end(b, 0.5, 0.5).length() - end(a, 0.5, 0.5).length();
            assert!(rise > 0.0 && rise < 0.2, "{rise}");
        }
        let (w, faces) = made_guided(&m, &sides, Preset::default(), &[pull]).unwrap();
        assert!(!faces.is_empty());
        assert!(crate::check::problems(&w).is_empty()); // Pulled off the middle and sideways: the spot goes there and the
        // patches still meet without a crease.
        let side_pull = Guide {
            u: 0.6,
            v: 0.4,
            by: DVec3::new(0.15, -0.1, 0.2),
            patch: 1,
        };
        let pulled = surfaces_guided(&m, &sides, Preset::default(), &[side_pull]).unwrap();
        let moved = end(&pulled[1], 0.6, 0.4) - end(&plain[1], 0.6, 0.4);
        assert!(moved.distance(side_pull.by) < 1e-9, "{moved}");
        let mut worst: f64 = 0.0;
        for k in 0..3 {
            let (a, b) = (&pulled[k], &pulled[(k + 1) % 3]);
            for t in [0.1, 0.3, 0.5, 0.7, 0.9] {
                let normal = |s: &NurbsSurface, u: f64, v: f64| {
                    let [(u0, u1), (v0, v1)] = s.domain();
                    s.normal(u0 + (u1 - u0) * u, v0 + (v1 - v0) * v)
                };
                let (na, nb) = (normal(a, 1.0, t), normal(b, t, 1.0));
                worst = worst.max(na.angle_between(nb).min(na.angle_between(-nb)).to_degrees());
            }
        }
        assert!(worst < 0.01, "a crease of {worst} degrees");
    }

    /// Four circles round the Z axis, lofted closed: a ring with no
    /// seam, smooth where it comes back to the first.
    #[test]
    fn a_closed_loft_comes_back_to_the_first_section_smoothly() {
        let mut m = Model::new();
        let tau = std::f64::consts::TAU;
        let mut sides = Vec::new();
        for k in 0..4 {
            let a = tau * k as f64 / 4.0;
            let (c, sn) = (a.cos(), a.sin());
            let centre = DVec3::new(2.0 * c, 2.0 * sn, 0.0);
            let normal = DVec3::new(-sn, c, 0.0);
            let e = crate::add_arc(&mut m, centre, normal, 0.5, DVec3::Z, tau).edges;
            sides.push(side(&m, &e).unwrap());
        }
        let closed = Preset {
            closed: true,
            ..Preset::default()
        };
        let s = &surfaces(&m, &sides, closed).unwrap()[0];
        let [(u0, u1), (v0, v1)] = s.domain();
        for u in [u0, (u0 + u1) / 2.0] {
            assert!(s.eval(u, v0).distance(s.eval(u, v1)) < 1e-9);
            let (_, _, d0) = s.eval_d(u, v0);
            let (_, _, d1) = s.eval_d(u, v1);
            assert!(d0.distance(d1) < 1e-6 * d0.length(), "{d0} {d1}");
        }
        let (w, faces) = made(&m, &sides, closed).unwrap();
        assert!(crate::check::problems(&w).is_empty());
        // Every edge of the ring has a loft face each side.
        let new: BTreeSet<FaceId> = faces.iter().copied().collect();
        for (e, fs) in w.edge_faces() {
            let on = fs.iter().filter(|f| new.contains(f)).count();
            assert!(on == 0 || on == 2, "edge {e:?} has {on} loft faces");
        }
        // Two sections are too few; Loose does not close.
        assert_eq!(made(&m, &sides[..2], closed).map(|_| ()), Err(CLOSED_FEW));
        let loose = Preset {
            style: Style::Loose,
            ..closed
        };
        assert_eq!(made(&m, &sides, loose).map(|_| ()), Err(CLOSED_LOOSE));
    }

    #[test]
    fn a_pulled_spot_moves_there_and_the_sections_stay() {
        let mut m = Model::new();
        let a = add_segment(&mut m, DVec3::ZERO, DVec3::new(3.0, 0.0, 0.0)).edges;
        let b = add_segment(&mut m, DVec3::new(0.0, 3.0, 0.0), DVec3::new(3.0, 3.0, 0.0)).edges;
        let sides = vec![side(&m, &a).unwrap(), side(&m, &b).unwrap()];
        let pull = Guide {
            patch: 0,
            u: 0.5,
            v: 0.5,
            by: DVec3::new(0.0, 0.0, 1.0),
        };
        let s = &surfaces_guided(&m, &sides, Preset::default(), &[pull]).unwrap()[0];
        let [(u0, u1), (v0, v1)] = s.domain();
        let at = |u: f64, v: f64| s.eval(u0 + (u1 - u0) * u, v0 + (v1 - v0) * v);
        assert!(
            at(0.5, 0.5).distance(DVec3::new(1.5, 1.5, 1.0)) < 1e-6,
            "{}",
            at(0.5, 0.5)
        );
        for u in [0.0, 0.3, 0.5, 1.0] {
            assert!(
                at(u, 0.0).z.abs() < 1e-9 && at(u, 1.0).z.abs() < 1e-9,
                "the sections stay"
            );
        }
        assert!(at(0.0, 0.5).z.abs() < 1e-9, "past the pull's reach along");
        let (w, faces) = made_guided(&m, &sides, Preset::default(), &[pull]).unwrap();
        assert_eq!(faces.len(), 1);
        assert!(crate::check::problems(&w).is_empty());
        // A Guide reads back.
        let back: Guide = serde_json::from_str(&serde_json::to_string(&pull).unwrap()).unwrap();
        assert_eq!(back, pull);
    }

    /// Two level circles of radius 1, the second at `(x, 0, z)`, and a
    /// curve through `pts` as the last side.
    fn two_circles_and(x: f64, z: f64, pts: &[DVec3]) -> (Model, Vec<Side>) {
        let mut m = Model::new();
        let tau = std::f64::consts::TAU;
        let mut sides = Vec::new();
        for c in [DVec3::ZERO, DVec3::new(x, 0.0, z)] {
            let e = crate::add_arc(&mut m, c, DVec3::Z, 1.0, DVec3::X, tau).edges;
            sides.push(side(&m, &e).unwrap());
        }
        let curve = Nurbs::open(pts, 3).unwrap();
        let e = crate::add_spline(&mut m, &curve).edges;
        sides.push(side(&m, &e).unwrap());
        (m, sides)
    }

    fn row_at(s: &NurbsSurface, v: f64) -> Vec<DVec3> {
        let [(u0, u1), (v0, v1)] = s.domain();
        (0..64)
            .map(|k| s.eval(u0 + (u1 - u0) * k as f64 / 64.0, v0 + (v1 - v0) * v))
            .collect()
    }

    #[test]
    fn a_rail_carries_the_loft_along_it() {
        let rail = [
            DVec3::new(1.0, 0.0, 0.0),
            DVec3::new(2.5, 0.0, 1.5),
            DVec3::new(2.5, 0.0, 2.5),
            DVec3::new(1.0, 0.0, 4.0),
        ];
        let (m, sides) = two_circles_and(0.0, 4.0, &rail);
        let railed = Preset {
            steer: Steer::Rail,
            ..Preset::default()
        };
        let s = &surfaces(&m, &sides, railed).unwrap()[0];
        let curve = &sides[2].curve;
        let (lo, hi) = curve.domain();
        // Halfway, a row passes through the rail's middle, and the sections
        // stay as drawn.
        let on = curve.eval((lo + hi) / 2.0);
        let near = row_at(s, 0.5)
            .iter()
            .map(|p| p.distance(on))
            .fold(f64::MAX, f64::min);
        assert!(near < 0.01, "{near}");
        for p in row_at(s, 0.0) {
            assert!((p.truncate().length() - 1.0).abs() < 1e-9 && p.z.abs() < 1e-9);
        }
        // Not steered, it stays a straight tube there.
        let plain = &surfaces(&m, &sides[..2], Preset::default()).unwrap()[0];
        let near = row_at(plain, 0.5)
            .iter()
            .map(|p| p.distance(on))
            .fold(f64::MAX, f64::min);
        assert!(near > 0.5);
        let (w, faces) = made(&m, &sides, railed).unwrap();
        assert!(!faces.is_empty());
        assert!(crate::check::problems(&w).is_empty());
        for e in &sides[2].edges {
            assert!(w.edge(*e).is_some(), "the rail stays");
        }
        // A rail that misses a section, and one on a fill, are refused.
        let off: Vec<DVec3> = rail
            .iter()
            .map(|p| *p + DVec3::new(0.5, 0.0, 0.0))
            .collect();
        let (m, sides) = two_circles_and(0.0, 4.0, &off);
        assert_eq!(surfaces(&m, &sides, railed).err(), Some(RAIL_OFF));
        let (mut m, mut sides) = octant();
        let e = add_segment(&mut m, DVec3::splat(2.0), DVec3::splat(3.0)).edges;
        sides.push(side(&m, &e).unwrap());
        assert_eq!(surfaces(&m, &sides, railed).err(), Some(STEER_FILL));
        let loose = Preset {
            style: Style::Loose,
            ..railed
        };
        let (m, sides) = two_circles_and(0.0, 4.0, &rail);
        assert!(
            surfaces(&m, &sides, loose).is_ok(),
            "two sections: no style"
        );
        assert_eq!(made(&m, &sides[..1], railed).map(|_| ()), Err(STEER_FEW));
    }

    #[test]
    fn a_spine_stands_the_rows_square_to_it() {
        // Two level circles, the second off to the side; a straight spine
        // from the first's middle to the second's, slanting.
        let spine = [
            DVec3::ZERO,
            DVec3::new(0.3, 0.0, 0.4),
            DVec3::new(0.6, 0.0, 0.8),
            DVec3::new(0.9, 0.0, 1.2),
        ];
        let (m, sides) = two_circles_and(0.9, 1.2, &spine);
        let normal = |s: &NurbsSurface| newell(&row_at(s, 0.5)).normalize();
        let plain = &surfaces(&m, &sides[..2], Preset::default()).unwrap()[0];
        assert!(normal(plain).z.abs() > 0.999, "level when not steered");
        let spined = Preset {
            steer: Steer::Spine,
            ..Preset::default()
        };
        let s = &surfaces(&m, &sides, spined).unwrap()[0];
        let n = normal(s);
        let along = DVec3::new(0.6, 0.0, 0.8);
        assert!(n.dot(along).abs() > 0.999, "{n}");
        let (w, _) = made(&m, &sides, spined).unwrap();
        assert!(crate::check::problems(&w).is_empty());
        // A steer reads back, and older presets have none.
        let back: Preset = serde_json::from_str(&serde_json::to_string(&spined).unwrap()).unwrap();
        assert_eq!(back, spined);
        assert!(
            !serde_json::to_string(&Preset::default())
                .unwrap()
                .contains("steer")
        );
    }

    #[test]
    fn caps_close_a_loft_through_closed_sections() {
        let mut m = Model::new();
        let tau = std::f64::consts::TAU;
        let mut sides = Vec::new();
        for (z, r) in [(0.0, 1.0), (1.5, 0.6), (3.0, 1.2)] {
            let e =
                crate::add_arc(&mut m, DVec3::new(0.0, 0.0, z), DVec3::Z, r, DVec3::X, tau).edges;
            sides.push(side(&m, &e).unwrap());
        }
        for f in m.faces().map(|(id, _)| id).collect::<Vec<_>>() {
            m.remove_face(f);
        }
        let caps = Preset {
            caps: true,
            ..Preset::default()
        };
        let (w, faces) = made(&m, &sides, Preset::default()).unwrap();
        assert!(w.edge_faces().values().any(|fs| fs.len() == 1), "open");
        let (w, with) = made(&m, &sides, caps).unwrap();
        assert!(crate::check::problems(&w).is_empty());
        assert_eq!(with.len(), faces.len() + 2);
        assert!(w.edge_faces().values().all(|fs| fs.len() == 2), "a solid");
        // Ends already closed by a face are left as they are.
        let mut drawn = Model::new();
        let mut sides = Vec::new();
        for z in [0.0, 2.0] {
            let e = crate::add_arc(
                &mut drawn,
                DVec3::new(0.0, 0.0, z),
                DVec3::Z,
                1.0,
                DVec3::X,
                tau,
            )
            .edges;
            sides.push(side(&drawn, &e).unwrap());
        }
        let discs = drawn.faces().count();
        let (w, _) = made(&drawn, &sides, caps).unwrap();
        let flat = w.faces().filter(|(_, f)| !f.surface.is_curved()).count();
        assert_eq!(flat, discs);
        // Open sections are not capped.
        let a = add_segment(&mut m, DVec3::new(5.0, 0.0, 0.0), DVec3::new(6.0, 0.0, 0.0)).edges;
        let b = add_segment(&mut m, DVec3::new(5.0, 2.0, 1.0), DVec3::new(6.0, 2.0, 1.0)).edges;
        let open = vec![side(&m, &a).unwrap(), side(&m, &b).unwrap()];
        let (_, made_open) = made(&m, &open, caps).unwrap();
        assert_eq!(made_open.len(), 1);
    }

    #[test]
    fn sides_that_meet_in_line_are_one_side_of_the_fill() {
        // Four sides: two lines in line along the bottom, then a curve up
        // and over, and one back down.
        let mut m = Model::new();
        let p = |x: f64, y: f64, z: f64| DVec3::new(x, y, z);
        let a = add_segment(&mut m, p(0.0, 0.0, 0.0), p(2.0, 0.0, 0.0)).edges;
        let b = add_segment(&mut m, p(2.0, 0.0, 0.0), p(4.0, 0.0, 0.0)).edges;
        let c = crate::add_spline(
            &mut m,
            &Nurbs::open(&[p(4.0, 0.0, 0.0), p(4.5, 2.0, 1.0), p(2.0, 3.0, 1.0)], 2).unwrap(),
        )
        .edges;
        let d = crate::add_spline(
            &mut m,
            &Nurbs::open(&[p(2.0, 3.0, 1.0), p(-0.5, 2.0, 1.0), p(0.0, 0.0, 0.0)], 2).unwrap(),
        )
        .edges;
        for f in m.faces().map(|(id, _)| id).collect::<Vec<_>>() {
            m.remove_face(f);
        }
        let sides: Vec<Side> = [a, b, c, d].iter().map(|e| side(&m, e).unwrap()).collect();
        let surfs = surfaces(&m, &sides, Preset::default()).unwrap();
        assert_eq!(
            surfs.len(),
            3,
            "filled as three sides, split round a centre"
        );
        // No patch has a corner where its sides run straight on: the
        // directions along u and v never lie in line.
        for s in &surfs {
            let [(u0, u1), (v0, v1)] = s.domain();
            for i in 0..=20 {
                for j in 0..=20 {
                    let u = u0 + (u1 - u0) * i as f64 / 20.0;
                    let v = v0 + (v1 - v0) * j as f64 / 20.0;
                    let (_, du, dv) = s.eval_d(u, v);
                    let sine = du.cross(dv).length() / (du.length() * dv.length());
                    assert!(sine > 0.1, "{sine} at {u} {v}");
                }
            }
        }
        let (w, faces) = made(&m, &sides, Preset::default()).unwrap();
        assert_eq!(faces.len(), 3);
        assert!(crate::check::problems(&w).is_empty());
        // The point where the two lines meet stays.
        assert!(
            w.vertices()
                .any(|(_, q)| q.distance(p(2.0, 0.0, 0.0)) < 1e-9)
        );
    }

    #[test]
    fn older_presets_read_as_styles() {
        let p: Preset = serde_json::from_str(r#"{"straight":true,"rows":2}"#).unwrap();
        assert_eq!(
            p,
            Preset {
                style: Style::Straight,
                tension: TENSION,
                rows: 2,
                ends: [End::default(); 2],
                closed: false,
                sides: End::default(),
                steer: Steer::None,
                caps: false,
            }
        );
        let p: Preset = serde_json::from_str(r#"{"straight":false,"rows":1}"#).unwrap();
        assert_eq!(p, Preset::default());
        let back: Preset = serde_json::from_str(
            &serde_json::to_string(&Preset {
                style: Style::Loose,
                tension: 80,
                rows: 3,
                closed: true,
                ..Preset::default()
            })
            .unwrap(),
        )
        .unwrap();
        assert_eq!(back.style, Style::Loose);
        assert_eq!(back.tension, 80);
    }

    #[test]
    fn circles_started_at_different_places_loft_without_a_twist() {
        let mut m = Model::new();
        let tau = std::f64::consts::TAU;
        let a = crate::add_arc(&mut m, DVec3::ZERO, DVec3::Z, 1.0, DVec3::X, tau).edges;
        let b = crate::add_arc(
            &mut m,
            DVec3::new(0.0, 0.0, 2.0),
            DVec3::Z,
            1.0,
            DVec3::new(0.0, 1.0, 2.0),
            tau,
        )
        .edges;
        let sides = vec![side(&m, &a).unwrap(), side(&m, &b).unwrap()];
        assert_eq!(shape(&sides, 1e-6), Shape::Sections);
        let s = &surfaces(&m, &sides, Preset::default()).unwrap()[0];
        let [(u0, u1), (v0, v1)] = s.domain();
        for k in 0..8 {
            let u = u0 + (u1 - u0) * k as f64 / 8.0;
            let (p, q) = (s.eval(u, v0), s.eval(u, v1));
            assert!(
                p.truncate().distance(q.truncate()) < 1e-9,
                "at {k}: {p} below {q}"
            );
        }
        let (w, faces) = made(&m, &sides, Preset::default()).unwrap();
        assert!(!faces.is_empty());
        assert!(crate::check::problems(&w).is_empty());
    }

    #[test]
    fn a_chain_runs_on_through_gentle_turns_and_stops_at_sharp_ones() {
        let mut m = Model::new();
        let pts = [
            DVec3::ZERO,
            DVec3::new(1.0, 0.0, 0.0),
            DVec3::new(2.0, 0.2, 0.0),
            DVec3::new(2.0, 1.2, 0.0),
        ];
        let mut ids = Vec::new();
        for w in pts.windows(2) {
            ids.extend(add_segment(&mut m, w[0], w[1]).edges);
        }
        let c = chain(&m, ids[0], TURN_DEG.to_radians());
        assert_eq!(c, vec![ids[0], ids[1]], "the 79 degree turn ends it");
        let all = chain(&m, ids[1], 85f64.to_radians());
        assert_eq!(all.len(), 3);
        let s = side(&m, &all).unwrap();
        let (a, b) = s.ends();
        assert!(a.distance(pts[0]) < 1e-12 || a.distance(pts[3]) < 1e-12);
        assert!(a.distance(b) > 1.0);
    }

    #[test]
    fn an_open_ring_says_where_it_is_open() {
        let (m, sides) = octant();
        let two = &sides[..2];
        let Shape::Open { ends } = shape(two, 1e-6) else {
            panic!("{:?}", shape(two, 1e-6));
        };
        let gap: BTreeSet<[i64; 3]> = ends
            .iter()
            .map(|p| (*p * 1e6).round().as_i64vec3().to_array())
            .collect();
        let want: BTreeSet<[i64; 3]> = [DVec3::X, DVec3::Y]
            .iter()
            .map(|p| (*p * 1e6).round().as_i64vec3().to_array())
            .collect();
        assert_eq!(gap, want);
        assert_eq!(made(&m, two, Preset::default()).unwrap_err(), OPEN);
    }
}
