//! Smart Guides (PLAN 5.1, brief 33 part 4): while a group, component or
//! whole body is moved or pasted, its box lines up with its neighbours'
//! boxes (low side, centre, high side, per axis) and snaps to gaps equal to
//! the gaps between them.
//!
//! - Pure: the session builds an `Index` of the neighbours' boxes when the
//!   move starts, and `snap` adjusts the move for each cursor position.
//! - The index sorts every box's three values per axis, so alignment looks
//!   only at values within the pull (a binary search), never at every box.
//! - Scale (`snap_scale`) lines the moving side up the same way, and
//!   matches a neighbour's size; Rotate (`snap_turn`) turns the object to
//!   face the same way as a neighbour, or square to it.
//! - The time budget lives with the caller (the app measures; this crate
//!   reads no clock): it lowers the `Level`, which drops equal spacing
//!   first, then far objects, then everything.

use prism_math::DVec3;

/// An axis-aligned box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub lo: DVec3,
    pub hi: DVec3,
}

impl Bounds {
    pub fn new(lo: DVec3, hi: DVec3) -> Self {
        Self {
            lo: lo.min(hi),
            hi: lo.max(hi),
        }
    }

    /// The box round some points, or None if there are none.
    pub fn around(pts: impl IntoIterator<Item = DVec3>) -> Option<Self> {
        let mut it = pts.into_iter();
        let first = it.next()?;
        Some(it.fold(Self::new(first, first), |b, p| b.with(p)))
    }

    pub fn with(self, p: DVec3) -> Self {
        Self {
            lo: self.lo.min(p),
            hi: self.hi.max(p),
        }
    }

    pub fn union(self, o: Self) -> Self {
        Self {
            lo: self.lo.min(o.lo),
            hi: self.hi.max(o.hi),
        }
    }

    pub fn centre(&self) -> DVec3 {
        (self.lo + self.hi) * 0.5
    }

    pub fn moved(&self, d: DVec3) -> Self {
        Self {
            lo: self.lo + d,
            hi: self.hi + d,
        }
    }

    /// Low side, centre and high side along an axis.
    fn values(&self, a: usize) -> [f64; 3] {
        [self.lo[a], (self.lo[a] + self.hi[a]) * 0.5, self.hi[a]]
    }
}

/// How much the guides do. The time budget steps down through these, one
/// step for every few slow moves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    /// Alignment and equal spacing.
    #[default]
    Full,
    /// Alignment only.
    AlignOnly,
    /// Alignment with the objects near the moving one only.
    Near,
    /// Nothing, until the next move.
    Paused,
}

impl Level {
    pub fn lower(self) -> Self {
        match self {
            Self::Full => Self::AlignOnly,
            Self::AlignOnly => Self::Near,
            Self::Near | Self::Paused => Self::Paused,
        }
    }

    /// What the status bar says at this level.
    pub fn notice(self) -> Option<&'static str> {
        match self {
            Self::Full => None,
            Self::AlignOnly => Some(
                "Smart Guides: equal spacing paused (over the time budget); alignment still on",
            ),
            Self::Near => Some("Smart Guides: only nearby objects (over the time budget)"),
            Self::Paused => Some(
                "Smart Guides paused: too many nearby objects. They come back on the next move",
            ),
        }
    }
}

/// What a guide shows.
#[derive(Clone, Debug, PartialEq)]
pub enum Guide {
    /// The moving box lines up with `other` along `axis` at `at`.
    Align {
        axis: usize,
        at: f64,
        other: Bounds,
        /// A centre took part (the line then joins the centres).
        centre: bool,
        /// Drawn: a centre match shows only once it is really lined up.
        show: bool,
    },
    /// Equal gaps along `axis`, each from one value to another: the new
    /// one (or two, in the middle of a gap) and all in the row as wide.
    Space { axis: usize, gaps: Gaps, gap: f64 },
    /// Scale: the scaled box `mine` is as big along `axis` as `other` is
    /// along `other_axis`.
    Size {
        axis: usize,
        other_axis: usize,
        size: f64,
        mine: Bounds,
        other: Bounds,
    },
    /// Rotate: the turned object's heading `mine` (through `at`) is
    /// parallel to `other`'s heading `along`, or square to it.
    Turn {
        other: Bounds,
        along: DVec3,
        at: DVec3,
        mine: DVec3,
        square: bool,
    },
    /// Rotate (Angle Guides): the turned object's edge (through `at` along
    /// `mine`, `half` long each way) is parallel to a neighbour's edge
    /// (through `other_at` along `along`).
    Angle {
        at: DVec3,
        mine: DVec3,
        half: f64,
        other_at: DVec3,
        along: DVec3,
        other_half: f64,
    },
    /// Move (Angle Guides): the object goes from `from` to `to` along the
    /// direction of an edge (through `other_at` along `along`).
    Along {
        from: DVec3,
        to: DVec3,
        other_at: DVec3,
        along: DVec3,
        other_half: f64,
    },
}

/// Gaps along an axis, each from one value to another.
type Gaps = Vec<(f64, f64)>;

/// The neighbours' boxes, sorted per axis for alignment.
#[derive(Clone, Debug, Default)]
pub struct Index {
    boxes: Vec<Bounds>,
    /// Per axis: (value, box, which) for each box's low side (0), centre
    /// (1) and high side (2).
    sorted: [Vec<(f64, u32, u8)>; 3],
}

impl Index {
    pub fn new(boxes: Vec<Bounds>) -> Self {
        let sorted = [0, 1, 2].map(|a| {
            let mut v: Vec<(f64, u32, u8)> = boxes
                .iter()
                .enumerate()
                .flat_map(|(i, b)| {
                    let [l, c, h] = b.values(a);
                    [(l, i as u32, 0), (c, i as u32, 1), (h, i as u32, 2)]
                })
                .collect();
            v.sort_by(|p, q| p.0.total_cmp(&q.0));
            v
        });
        Self { boxes, sorted }
    }

    pub fn len(&self) -> usize {
        self.boxes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.boxes.is_empty()
    }

    /// The values along `a` within `tol` of `v`, with their box and
    /// whether each is a centre.
    fn near(&self, a: usize, v: f64, tol: f64) -> impl Iterator<Item = (f64, usize, bool)> + '_ {
        let s = &self.sorted[a];
        let start = s.partition_point(|(x, _, _)| *x < v - tol);
        s[start..]
            .iter()
            .take_while(move |(x, _, _)| *x <= v + tol)
            .map(|(x, i, k)| (*x, *i as usize, *k == 1))
    }
}

/// How the guides are asked.
#[derive(Clone, Copy, Debug)]
pub struct Ask {
    /// The moving box where the move started.
    pub moving: Bounds,
    /// The move so far (from the cursor).
    pub delta: DVec3,
    /// The pull, in model units at the moving box.
    pub tol: f64,
    /// The axes it may line up along (a lock leaves one).
    pub axes: [bool; 3],
    pub level: Level,
    /// The most neighbours looked at for equal spacing.
    pub cap: usize,
}

/// Neighbours looked at in `Level::Near`: within this many of the moving
/// box's size from its centre.
const NEAR_SIZES: f64 = 3.0;

/// The move adjusted by the guides, and the guides to draw.
pub fn snap(index: &Index, ask: &Ask) -> (DVec3, Vec<Guide>) {
    let mut d = ask.delta;
    let mut guides = Vec::new();
    if ask.level == Level::Paused || index.is_empty() || ask.tol <= 0.0 {
        return (d, guides);
    }
    let tol = ask.tol;
    let now = ask.moving.moved(d);
    let centre = now.centre();
    let reach = (ask.moving.hi - ask.moving.lo).length().max(tol) * NEAR_SIZES;
    let near_enough =
        |b: &Bounds| ask.level != Level::Near || (b.centre() - centre).length() <= reach;
    // Only axes it is moving along: a box sliding on the ground is always
    // lined up in Z, which says nothing.
    let axes: Vec<usize> = (0..3)
        .filter(|&a| ask.axes[a] && ask.delta[a].abs() > tol)
        .collect();

    // 1. Alignment: low, centre or high against the same of a neighbour.
    for &a in &axes {
        let mine = now.values(a);
        let mut best: Option<(f64, f64, usize, bool, f64)> = None;
        for (i, v) in mine.iter().enumerate() {
            for (x, j, is_centre) in index.near(a, *v, tol) {
                let b = &index.boxes[j];
                if !near_enough(b) {
                    continue;
                }
                let df = x - v;
                let dist = (b.centre() - centre).length();
                let centre_used = i == 1 || is_centre;
                let better = match best {
                    None => true,
                    Some((bdf, _, _, _, bdist)) => {
                        df.abs() < bdf.abs() - 1e-12
                            || ((df.abs() - bdf.abs()).abs() <= 1e-12 && dist < bdist)
                    }
                };
                if better {
                    best = Some((df, x, j, centre_used, dist));
                }
            }
        }
        if let Some((df, at, j, centre_used, _)) = best {
            d[a] += df;
            guides.push(Guide::Align {
                axis: a,
                at,
                other: index.boxes[j],
                centre: centre_used,
                show: !centre_used || df.abs() < tol / 4.0,
            });
        }
    }

    // 2. Equal spacing, with the neighbours in the same row.
    if ask.level == Level::Full {
        let pool = nearest(index, centre, ask.cap);
        for &a in &axes {
            let now = ask.moving.moved(d);
            let (b1, b2) = ((a + 1) % 3, (a + 2) % 3);
            let in_row = |o: &Bounds| {
                [b1, b2]
                    .iter()
                    .all(|&q| o.lo[q] <= now.hi[q] + tol && o.hi[q] >= now.lo[q] - tol)
            };
            let row = spans(a, pool.iter().copied().filter(|o| in_row(o)));
            let size = now.hi[a] - now.lo[a];
            let (cur, mid) = (now.lo[a], (now.lo[a] + now.hi[a]) / 2.0);
            // The neighbours on either side, and every gap in the row.
            let split = row.partition_point(|(l, h)| (l + h) / 2.0 <= mid);
            let left = split.checked_sub(1).map(|i| row[i]);
            let right = row.get(split).copied();
            let between: Vec<(f64, f64)> = row
                .windows(2)
                .map(|w| (w[0].1, w[1].0))
                .filter(|(p, q)| q - p >= tol)
                .collect();
            let mut best: Option<(f64, f64, Gaps)> = None;
            let mut offer = |at: f64, gap: f64, new: Gaps| {
                // It has to fit between its neighbours.
                if left.is_some_and(|l| at < l.1 - tol)
                    || right.is_some_and(|r| at + size > r.0 + tol)
                {
                    return;
                }
                let df = at - cur;
                if df.abs() < tol && best.as_ref().is_none_or(|b| df.abs() < b.0.abs()) {
                    best = Some((df, gap, new));
                }
            };
            // As far from a neighbour as any two of the row are apart...
            for (p, q) in &between {
                let g = q - p;
                if let Some((_, h)) = left {
                    offer(h + g, g, vec![(h, h + g)]);
                }
                if let Some((l, _)) = right {
                    offer(l - g - size, g, vec![(l - g, l)]);
                }
            }
            // ...or in the middle of its own two.
            if let (Some((_, h)), Some((l, _))) = (left, right) {
                let half = (l - h - size) / 2.0;
                if half > tol {
                    offer(h + half, half, vec![(h, h + half), (l - half, l)]);
                }
            }
            if let Some((df, gap, mut gaps)) = best {
                d[a] += df;
                // The whole chain: every gap of the row that is as wide
                // (not the one it stands in).
                let (lo, hi) = (cur + df, cur + df + size);
                let slack = gap * SAME_GAP;
                gaps.extend(
                    between
                        .iter()
                        .filter(|(p, q)| ((q - p) - gap).abs() <= slack && (*q <= lo || *p >= hi)),
                );
                gaps.sort_by(|p, q| p.0.total_cmp(&q.0));
                guides.push(Guide::Space { axis: a, gaps, gap });
            }
        }
    }
    (d, guides)
}

/// Gaps this close to equal (relative) are one size.
const SAME_GAP: f64 = 1e-6;

/// What the boxes cover along `a`, low to high, overlapping ones merged.
fn spans<'a>(a: usize, boxes: impl Iterator<Item = &'a Bounds>) -> Vec<(f64, f64)> {
    let mut all: Vec<(f64, f64)> = boxes.map(|b| (b.lo[a], b.hi[a])).collect();
    all.sort_by(|p, q| p.0.total_cmp(&q.0));
    let mut out: Vec<(f64, f64)> = Vec::new();
    for (l, h) in all {
        match out.last_mut() {
            Some(last) if l <= last.1 => last.1 = last.1.max(h),
            _ => out.push((l, h)),
        }
    }
    out
}

/// How a Scale step asks: the factor `t` on the axes in `scaled`, about
/// `anchor`.
#[derive(Clone, Copy, Debug)]
pub struct ScaleAsk {
    /// The box being scaled, before scaling.
    pub moving: Bounds,
    pub anchor: DVec3,
    pub scaled: [bool; 3],
    pub t: f64,
    /// The pull, in model units at the moving box.
    pub tol: f64,
    pub level: Level,
    pub cap: usize,
}

impl ScaleAsk {
    fn scaled_box(&self, t: f64) -> Bounds {
        let k = DVec3::from_array([0, 1, 2].map(|a| if self.scaled[a] { t } else { 1.0 }));
        Bounds::new(
            self.anchor + (self.moving.lo - self.anchor) * k,
            self.anchor + (self.moving.hi - self.anchor) * k,
        )
    }
}

/// The scale factor adjusted by the guides, and the guides to draw: the
/// side (or centre) that moves lines up with a neighbour's side or centre,
/// or the size along an axis equals a neighbour's (PLAN 5.1 "equal size").
/// Equal sizes go with equal spacing when the time budget is short.
pub fn snap_scale(index: &Index, ask: &ScaleAsk) -> (f64, Vec<Guide>) {
    let t = ask.t;
    if ask.level == Level::Paused || index.is_empty() || ask.tol <= 0.0 {
        return (t, Vec::new());
    }
    let tol = ask.tol;
    let now = ask.scaled_box(t);
    let centre = now.centre();
    let reach = (now.hi - now.lo).length().max(tol) * NEAR_SIZES;
    let near_enough =
        |b: &Bounds| ask.level != Level::Near || (b.centre() - centre).length() <= reach;
    // (how far the moving side goes, the factor, the neighbour's distance,
    // the guide without its scaled box).
    let mut cands: Vec<(f64, f64, f64, Guide)> = Vec::new();
    let pool = nearest(index, centre, ask.cap);
    for a in (0..3).filter(|&a| ask.scaled[a]) {
        let start = ask.moving.values(a);
        let arm = |v: f64| v - ask.anchor[a];
        let far = start.iter().map(|v| arm(*v).abs()).fold(0.0, f64::max);
        if far <= tol * 1e-6 {
            continue;
        }
        // 1. A side or the centre that moves meets a neighbour's.
        for (i, v) in start.iter().enumerate() {
            let r = arm(*v);
            if r.abs() <= tol * 1e-6 {
                continue;
            }
            let pos = ask.anchor[a] + r * t;
            for (x, j, is_centre) in index.near(a, pos, tol) {
                let b = &index.boxes[j];
                if !near_enough(b) {
                    continue;
                }
                let k = (x - ask.anchor[a]) / r;
                if k <= 0.0 {
                    continue;
                }
                cands.push((
                    (x - pos).abs(),
                    k,
                    (b.centre() - centre).length(),
                    Guide::Align {
                        axis: a,
                        at: x,
                        other: *b,
                        centre: i == 1 || is_centre,
                        show: true,
                    },
                ));
            }
        }
        // 2. As big as a neighbour along this axis.
        let size = ask.moving.hi[a] - ask.moving.lo[a];
        if ask.level == Level::Full && size > tol * 1e-6 {
            for b in &pool {
                if !near_enough(b) {
                    continue;
                }
                // Its size along the same axis, then along the others.
                for c in [a, (a + 1) % 3, (a + 2) % 3] {
                    let other = b.hi[c] - b.lo[c];
                    if other < tol {
                        continue;
                    }
                    let k = other / size;
                    let dist = (k - t).abs() * far;
                    if dist < tol {
                        cands.push((
                            dist,
                            k,
                            (b.centre() - centre).length(),
                            Guide::Size {
                                axis: a,
                                other_axis: c,
                                size: other,
                                mine: now,
                                other: **b,
                            },
                        ));
                    }
                }
            }
        }
    }
    let Some(best) = cands
        .iter()
        .min_by(|p, q| p.0.total_cmp(&q.0).then(p.2.total_cmp(&q.2)))
        .map(|c| c.1)
    else {
        return (t, Vec::new());
    };
    let mine = ask.scaled_box(best);
    // Every match the chosen factor makes, one per axis and kind: the
    // sides before centres (the dragged side is what is watched), then the
    // nearest neighbour.
    let centre_used = |g: &Guide| match g {
        Guide::Align { centre, .. } => *centre,
        // The same way round before a width that matches a height.
        Guide::Size {
            axis, other_axis, ..
        } => axis != other_axis,
        _ => false,
    };
    cands.sort_by(|p, q| {
        centre_used(&p.3)
            .cmp(&centre_used(&q.3))
            .then(p.2.total_cmp(&q.2))
    });
    let mut guides: Vec<Guide> = Vec::new();
    for (_, k, _, g) in cands {
        if (k - best).abs() > 1e-9 * best.abs().max(1.0) {
            continue;
        }
        let key = |g: &Guide| match g {
            Guide::Align { axis, .. } => (*axis, 0),
            Guide::Size { axis, .. } => (*axis, 1),
            _ => (9, 9),
        };
        if guides.iter().any(|h| key(h) == key(&g)) {
            continue;
        }
        guides.push(match g {
            Guide::Size {
                axis,
                other_axis,
                size,
                other,
                ..
            } => Guide::Size {
                axis,
                other_axis,
                size,
                mine,
                other,
            },
            g => g,
        });
    }
    (best, guides)
}

/// The `cap` boxes nearest `centre`.
fn nearest(index: &Index, centre: DVec3, cap: usize) -> Vec<&Bounds> {
    let mut pool: Vec<&Bounds> = index.boxes.iter().collect();
    if pool.len() > cap {
        pool.select_nth_unstable_by(cap, |p, q| {
            (p.centre() - centre)
                .length_squared()
                .total_cmp(&(q.centre() - centre).length_squared())
        });
        pool.truncate(cap);
    }
    pool
}

/// A neighbour's heading for Rotate: the way it faces, with its box.
#[derive(Clone, Copy, Debug)]
pub struct Heading {
    pub dir: DVec3,
    pub bounds: Bounds,
}

/// How a Rotate step asks.
#[derive(Clone, Copy, Debug)]
pub struct TurnAsk {
    /// The moving object's heading and box before turning.
    pub mine: DVec3,
    pub moving: Bounds,
    /// The rotation: about `normal` through `centre`, by `angle`.
    pub centre: DVec3,
    pub normal: DVec3,
    pub angle: f64,
    /// The pull, as an angle.
    pub tol: f64,
    pub level: Level,
}

/// The angle adjusted so the moving object faces the same way as a
/// neighbour, or square to it (a quarter turn apart), and the guide.
/// Neighbours are matched only when their heading lies in the plane of
/// the turn. None when nothing is within the pull.
pub fn snap_turn(headings: &[Heading], ask: &TurnAsk) -> Option<(f64, Guide)> {
    if ask.level == Level::Paused || ask.tol <= 0.0 {
        return None;
    }
    let n = ask.normal.normalize_or_zero();
    let flat = |d: DVec3| {
        let p = d - n * n.dot(d);
        (p.length() >= 0.9 * d.length() && p.length() > 0.0).then(|| p.normalize())
    };
    let mine0 = flat(ask.mine)?;
    let turn = |a: f64, v: DVec3| prism_math::DQuat::from_axis_angle(n, a) * v;
    let now = turn(ask.angle, mine0);
    let at0 = ask.moving.centre();
    let at_now = ask.centre + turn(ask.angle, at0 - ask.centre);
    let quarter = std::f64::consts::FRAC_PI_2;
    let mut best: Option<(f64, f64, usize)> = None;
    for (i, h) in headings.iter().enumerate() {
        if ask.level == Level::Near {
            let reach = (ask.moving.hi - ask.moving.lo).length() * NEAR_SIZES;
            if (h.bounds.centre() - at_now).length() > reach {
                continue;
            }
        }
        let Some(d) = flat(h.dir) else { continue };
        let a = n.dot(now.cross(d)).atan2(now.dot(d));
        let df = a - (a / quarter).round() * quarter;
        let dist = (h.bounds.centre() - at_now).length();
        if df.abs() < ask.tol
            && best.is_none_or(|(bdf, bdist, _)| {
                df.abs() < bdf.abs() - 1e-12
                    || ((df.abs() - bdf.abs()).abs() <= 1e-12 && dist < bdist)
            })
        {
            best = Some((df, dist, i));
        }
    }
    let (df, _, i) = best?;
    let angle = ask.angle + df;
    let mine = turn(angle, mine0);
    let along = flat(headings[i].dir)?;
    Some((
        angle,
        Guide::Turn {
            other: headings[i].bounds,
            along,
            at: ask.centre + turn(angle, at0 - ask.centre),
            mine,
            square: mine.dot(along).abs() < 0.5,
        },
    ))
}

/// A straight edge for Angle Guides: its direction, middle and half length.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EdgeDir {
    pub dir: DVec3,
    pub mid: DVec3,
    pub half: f64,
}

/// Most edges listed per object for Angle Guides.
pub const EDGES_PER_OBJECT: usize = 12;

/// Up to [`EDGES_PER_OBJECT`] edges from segments `(a, b)`: longest first,
/// one per direction.
pub fn edge_dirs(segments: impl IntoIterator<Item = (DVec3, DVec3)>) -> Vec<EdgeDir> {
    let mut all: Vec<EdgeDir> = segments
        .into_iter()
        .filter_map(|(a, b)| {
            let d = b - a;
            (d.length() > 0.0).then(|| EdgeDir {
                dir: d.normalize(),
                mid: (a + b) * 0.5,
                half: d.length() * 0.5,
            })
        })
        .collect();
    all.sort_by(|x, y| y.half.total_cmp(&x.half));
    let mut out: Vec<EdgeDir> = Vec::new();
    for e in all {
        if out.len() >= EDGES_PER_OBJECT {
            break;
        }
        // Parallel within about half a degree: the same direction.
        if out.iter().all(|o| o.dir.dot(e.dir).abs() < 0.999_95) {
            out.push(e);
        }
    }
    out
}

/// A neighbour's edges for Angle Guides, with its box.
#[derive(Clone, Debug)]
pub struct Edges {
    pub bounds: Bounds,
    pub edges: Vec<EdgeDir>,
}

/// Angle Guides: the angle adjusted so one of the moving object's edges
/// `mine` (before turning) is parallel to a neighbour's edge, and the
/// guide. Only edges lying in the plane of the turn are compared. None
/// when nothing is within the pull.
pub fn snap_angle(neighbours: &[Edges], mine: &[EdgeDir], ask: &TurnAsk) -> Option<(f64, Guide)> {
    if ask.level == Level::Paused || ask.tol <= 0.0 {
        return None;
    }
    let n = ask.normal.normalize_or_zero();
    let flat = |d: DVec3| {
        let p = d - n * n.dot(d);
        (p.length() >= 0.9 * d.length() && p.length() > 0.0).then(|| p.normalize())
    };
    let turn = |a: f64, v: DVec3| prism_math::DQuat::from_axis_angle(n, a) * v;
    let at_now = ask.centre + turn(ask.angle, ask.moving.centre() - ask.centre);
    let half_turn = std::f64::consts::PI;
    let mine: Vec<(EdgeDir, DVec3)> = mine
        .iter()
        .filter_map(|e| Some((*e, flat(e.dir)?)))
        .collect();
    // (|off|, off, distance, mine, neighbour, its edge)
    let mut best: Option<(f64, f64, usize, usize, usize)> = None;
    for (i, nb) in neighbours.iter().enumerate() {
        let dist = (nb.bounds.centre() - at_now).length();
        if ask.level == Level::Near {
            let reach = (ask.moving.hi - ask.moving.lo).length() * NEAR_SIZES;
            if dist > reach {
                continue;
            }
        }
        for (k, e) in nb.edges.iter().enumerate() {
            let Some(d) = flat(e.dir) else { continue };
            for (j, (_, m0)) in mine.iter().enumerate() {
                let now = turn(ask.angle, *m0);
                let a = n.dot(now.cross(d)).atan2(now.dot(d));
                let off = a - (a / half_turn).round() * half_turn;
                if off.abs() < ask.tol && best.is_none_or(|(b, ..)| off.abs() < b.abs() - 1e-12) {
                    best = Some((off, dist, j, i, k));
                }
            }
        }
    }
    let (off, _, j, i, k) = best?;
    let angle = ask.angle + off;
    let (e, m0) = mine[j];
    let other = neighbours[i].edges[k];
    Some((
        angle,
        Guide::Angle {
            at: ask.centre + turn(angle, e.mid - ask.centre),
            mine: turn(angle, m0),
            half: e.half,
            other_at: other.mid,
            along: flat(other.dir)?,
            other_half: other.half,
        },
    ))
}

/// Move (Angle Guides): the move `ask.delta` turned onto the direction of
/// the nearest matching edge of `edges` (the neighbours' and the object's
/// own), and the guide. Edges along an axis are left out: the axes have
/// their own guides. None when nothing is within the pull.
pub fn snap_along(edges: &[Edges], ask: &Ask) -> Option<(DVec3, Guide)> {
    let d = ask.delta;
    if ask.level == Level::Paused
        || ask.axes != [true; 3]
        || ask.tol <= 0.0
        || d.length() <= ALONG_MIN * ask.tol
    {
        return None;
    }
    let centre = ask.moving.moved(d).centre();
    let reach = (ask.moving.hi - ask.moving.lo).length().max(ask.tol) * NEAR_SIZES;
    let mut best: Option<(f64, f64, DVec3, EdgeDir)> = None;
    for nb in edges {
        let far = (nb.bounds.centre() - centre).length();
        if ask.level == Level::Near && far > reach {
            continue;
        }
        for e in &nb.edges {
            if e.dir.abs().max_element() > ON_AXIS {
                continue;
            }
            let on = e.dir * d.dot(e.dir);
            let off = on.distance(d);
            if off < ask.tol
                && best.as_ref().is_none_or(|b| {
                    off < b.0 - ask.tol * 1e-9 || (off <= b.0 + ask.tol * 1e-9 && far < b.1)
                })
            {
                best = Some((off, far, on, *e));
            }
        }
    }
    let (_, _, on, e) = best?;
    let from = ask.moving.centre();
    Some((
        on,
        Guide::Along {
            from,
            to: from + on,
            other_at: e.mid,
            along: e.dir,
            other_half: e.half,
        },
    ))
}

/// A move shorter than this many pulls has no direction yet.
const ALONG_MIN: f64 = 4.0;
/// A direction this near an axis (its largest part) is the axis's.
const ON_AXIS: f64 = 0.999_95;
/// A part of a direction smaller than this is none (Scale's angles).
const NO_PART: f64 = 1e-3;

/// Scale (Angle Guides): the factor nearest `ask.t` that turns one of the
/// scaled object's sloped edges `mine` (before scaling) parallel to a
/// neighbour's, and the guide. Scaling all three axes alike turns nothing.
pub fn snap_slope(neighbours: &[Edges], mine: &[EdgeDir], ask: &ScaleAsk) -> Option<(f64, Guide)> {
    if ask.level == Level::Paused || ask.tol <= 0.0 || ask.scaled == [true; 3] {
        return None;
    }
    let m = DVec3::from_array(ask.scaled.map(|s| f64::from(u8::from(s))));
    let grow = |v: DVec3, t: f64| v * (m * t + (DVec3::ONE - m));
    let far = ((ask.moving.hi - ask.anchor).abs())
        .max((ask.moving.lo - ask.anchor).abs())
        .dot(m);
    let now = ask.scaled_box(ask.t);
    let reach = (now.hi - now.lo).length() * NEAR_SIZES;
    let mut best: Option<(f64, f64, EdgeDir, EdgeDir)> = None;
    for nb in neighbours {
        if ask.level == Level::Near && (nb.bounds.centre() - now.centre()).length() > reach {
            continue;
        }
        for o in &nb.edges {
            let (os, or) = (o.dir * m, o.dir * (DVec3::ONE - m));
            for e in mine {
                let (es, er) = (e.dir * m, e.dir * (DVec3::ONE - m));
                if [os, or, es, er].iter().any(|v| v.length() < NO_PART) {
                    continue;
                }
                // Both parts have to point the same way, or both opposite.
                let (cs, cr) = (
                    os.normalize().dot(es.normalize()),
                    or.normalize().dot(er.normalize()),
                );
                if cs.abs() < 1.0 - 1e-9 || cr.abs() < 1.0 - 1e-9 || cs * cr < 0.0 {
                    continue;
                }
                let t = (os.length() / or.length()) * (er.length() / es.length());
                let off = (t - ask.t).abs() * far;
                if off < ask.tol && best.as_ref().is_none_or(|b| off < b.0) {
                    best = Some((off, t, *e, *o));
                }
            }
        }
    }
    let (_, t, e, o) = best?;
    let dir = grow(e.dir, t);
    Some((
        t,
        Guide::Angle {
            at: ask.anchor + grow(e.mid - ask.anchor, t),
            mine: dir.normalize(),
            half: e.half * dir.length(),
            other_at: o.mid,
            along: o.dir,
            other_half: o.half,
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube(x: f64) -> Bounds {
        Bounds::new(DVec3::new(x, 0.0, 0.0), DVec3::new(x + 1.0, 1.0, 1.0))
    }

    fn ask(moving: Bounds, delta: DVec3) -> Ask {
        Ask {
            moving,
            delta,
            tol: 0.1,
            axes: [true; 3],
            level: Level::Full,
            cap: 200,
        }
    }

    #[test]
    fn a_box_lines_up_with_a_neighbour_on_the_axis_it_moves_along() {
        // A neighbour at x 0..4, the moving box starts at y = 3.
        let index = Index::new(vec![Bounds::new(DVec3::ZERO, DVec3::new(4.0, 1.0, 1.0))]);
        let start = Bounds::new(DVec3::new(5.0, 3.0, 0.0), DVec3::new(6.0, 4.0, 1.0));
        // Slide it left to x = 0.05: its low side meets the neighbour's.
        let (d, g) = snap(&index, &ask(start, DVec3::new(-4.95, 0.5, 0.0)));
        assert!((start.lo.x + d.x).abs() < 1e-12, "{d}");
        assert_eq!(d.y, 0.5, "y is free: nothing lines up within reach");
        assert!(matches!(g[0], Guide::Align { axis: 0, at, .. } if at == 0.0));
        // Z did not move, so no guide in Z although the boxes share it.
        assert!(g.iter().all(|g| !matches!(g, Guide::Align { axis: 2, .. })));
    }

    #[test]
    fn a_centre_match_snaps_but_shows_only_when_close() {
        let index = Index::new(vec![Bounds::new(DVec3::ZERO, DVec3::new(4.0, 1.0, 1.0))]);
        let start = Bounds::new(DVec3::new(10.0, 3.0, 0.0), DVec3::new(11.0, 4.0, 1.0));
        // Its centre (10.5) goes to 2.0 + 0.08: snaps, but too far to show.
        let (d, g) = snap(&index, &ask(start, DVec3::new(-8.42, 0.0, 0.0)));
        assert!((start.centre().x + d.x - 2.0).abs() < 1e-12);
        assert!(matches!(
            g[0],
            Guide::Align {
                centre: true,
                show: false,
                ..
            }
        ));
        let (_, g) = snap(&index, &ask(start, DVec3::new(-8.49, 0.0, 0.0)));
        assert!(matches!(
            g[0],
            Guide::Align {
                centre: true,
                show: true,
                ..
            }
        ));
    }

    #[test]
    fn a_gap_equal_to_the_neighbours_gap_snaps_after_before_and_between() {
        // Two cubes 1 apart: 0..1 and 2..3.
        let index = Index::new(vec![cube(0.0), cube(2.0)]);
        let start = cube(10.0);
        // After: low side at 4 (gap 1 after the second cube).
        let (d, g) = snap(&index, &ask(start, DVec3::new(-5.95, 0.0, 0.0)));
        assert!((start.lo.x + d.x - 4.0).abs() < 1e-12, "{d}");
        let space = g.iter().find_map(|g| match g {
            Guide::Space { gaps, gap, .. } => Some((gaps.clone(), *gap)),
            _ => None,
        });
        assert_eq!(space, Some((vec![(1.0, 2.0), (3.0, 4.0)], 1.0)));
        // Before: high side at -1.
        let (d, _) = snap(&index, &ask(start, DVec3::new(-11.96, 0.0, 0.0)));
        assert!((start.hi.x + d.x + 1.0).abs() < 1e-12, "{d}");
        // Between, in a wider gap: cubes at 0 and 4, a cube of 1 in the middle.
        let index = Index::new(vec![cube(0.0), cube(4.0)]);
        let (d, g) = snap(&index, &ask(start, DVec3::new(-7.94, 0.0, 0.0)));
        assert!((start.lo.x + d.x - 2.0).abs() < 1e-12, "{d}");
        assert!(
            g.iter()
                .any(|g| matches!(g, Guide::Space { gap, .. } if (*gap - 1.0).abs() < 1e-12))
        );
    }

    #[test]
    fn a_chain_shows_every_equal_gap_and_takes_a_gap_from_further_along() {
        let gaps = |g: &[Guide]| {
            g.iter().find_map(|g| match g {
                Guide::Space { gaps, .. } => Some(gaps.clone()),
                _ => None,
            })
        };
        // Four cubes 1 apart: the fifth shows all four gaps.
        let index = Index::new([0.0, 2.0, 4.0, 6.0].map(cube).to_vec());
        let (d, g) = snap(&index, &ask(cube(20.0), DVec3::new(-11.95, 0.0, 0.0)));
        assert!((20.0 + d.x - 8.0).abs() < 1e-12, "{d}");
        assert_eq!(
            gaps(&g),
            Some(vec![(1.0, 2.0), (3.0, 4.0), (5.0, 6.0), (7.0, 8.0)])
        );
        // Gaps of 1 and then 3: after the last cube the first gap counts.
        let index = Index::new([0.0, 2.0, 6.0].map(cube).to_vec());
        let (d, g) = snap(&index, &ask(cube(20.0), DVec3::new(-11.95, 0.0, 0.0)));
        assert!((20.0 + d.x - 8.0).abs() < 1e-12, "{d}");
        assert_eq!(gaps(&g), Some(vec![(1.0, 2.0), (7.0, 8.0)]));
        // It never lands on top of a neighbour to make a gap.
        let index = Index::new([0.0, 2.0, 3.5].map(cube).to_vec());
        let (_, g) = snap(&index, &ask(cube(20.0), DVec3::new(-15.95, 0.0, 0.0)));
        assert_eq!(gaps(&g), None);
    }

    fn slope(at: DVec3, dir: DVec3) -> Edges {
        Edges {
            bounds: Bounds::new(at, at + DVec3::ONE),
            edges: edge_dirs([(at, at + dir)]),
        }
    }

    #[test]
    fn a_move_runs_along_a_sloped_edge() {
        let dir = DVec3::new(3.0, 1.0, 0.0);
        let near = [slope(DVec3::splat(20.0), dir)];
        let a = ask(cube(0.0), DVec3::new(6.0, 2.05, 0.0));
        let (d, g) = snap_along(&near, &a).expect("along it");
        assert!(d.cross(dir).length() < 1e-12, "{d}");
        assert!(matches!(g, Guide::Along { .. }));
        // Too short to have a direction, out of the pull, or locked: no.
        for (delta, axes) in [
            (DVec3::new(0.3, 0.1, 0.0), [true; 3]),
            (DVec3::new(6.0, 2.5, 0.0), [true; 3]),
            (DVec3::new(6.0, 2.05, 0.0), [true, false, false]),
        ] {
            assert!(snap_along(&near, &Ask { delta, axes, ..a }).is_none());
        }
        // An edge along an axis has the axis's own guide.
        let flat = [slope(DVec3::ZERO, DVec3::X)];
        let delta = DVec3::new(6.0, 0.05, 0.0);
        assert!(snap_along(&flat, &Ask { delta, ..a }).is_none());
    }

    #[test]
    fn a_scale_turns_a_slope_parallel_to_a_neighbours() {
        // Rising 1 in 1; the neighbour rises 1 in 2: twice as long in x.
        let mine = edge_dirs([(DVec3::ZERO, DVec3::new(1.0, 0.0, 1.0))]);
        let near = [slope(DVec3::splat(20.0), DVec3::new(-2.0, 0.0, -1.0))];
        let ask = ScaleAsk {
            moving: cube(0.0),
            anchor: DVec3::ZERO,
            scaled: [true, false, false],
            t: 1.95,
            tol: 0.1,
            level: Level::Full,
            cap: 200,
        };
        let (t, g) = snap_slope(&near, &mine, &ask).expect("parallel");
        assert!((t - 2.0).abs() < 1e-12, "{t}");
        let Guide::Angle { mine: d, along, .. } = g else {
            panic!("{g:?}")
        };
        assert!(d.cross(along).length() < 1e-12);
        // Leaning the other way never becomes parallel.
        let other = [slope(DVec3::splat(20.0), DVec3::new(-2.0, 0.0, 1.0))];
        assert!(snap_slope(&other, &mine, &ask).is_none());
        // All axes alike turn nothing.
        let all = ScaleAsk {
            scaled: [true; 3],
            ..ask
        };
        assert!(snap_slope(&near, &mine, &all).is_none());
    }

    #[test]
    fn a_width_matches_a_neighbours_height() {
        // A neighbour 1 wide, 2 deep and 3 high, away from the scaled cube.
        let other = Bounds::new(DVec3::splat(20.0), DVec3::new(21.0, 22.0, 23.0));
        let ask = ScaleAsk {
            moving: cube(0.0),
            anchor: DVec3::ZERO,
            scaled: [true, false, false],
            t: 2.96,
            tol: 0.1,
            level: Level::Full,
            cap: 200,
        };
        let (t, g) = snap_scale(&Index::new(vec![other]), &ask);
        assert!((t - 3.0).abs() < 1e-12, "{t}");
        assert!(matches!(
            g[..],
            [Guide::Size {
                axis: 0,
                other_axis: 2,
                ..
            }]
        ));
    }

    #[test]
    fn only_neighbours_in_the_same_row_count_for_spacing() {
        // The pair is 5 m away in y: not in the moving cube's row.
        let far = |x: f64| cube(x).moved(DVec3::new(0.0, 5.0, 0.0));
        let index = Index::new(vec![far(0.0), far(2.0)]);
        let (_, g) = snap(&index, &ask(cube(10.0), DVec3::new(-5.95, 0.0, 0.0)));
        assert!(g.iter().all(|g| !matches!(g, Guide::Space { .. })));
    }

    #[test]
    fn levels_drop_spacing_then_far_objects_then_everything() {
        let index = Index::new(vec![
            cube(0.0),
            cube(2.0),
            cube(40.0).moved(DVec3::new(0.0, 0.0, 0.0)),
        ]);
        let a = ask(cube(10.0), DVec3::new(-5.95, 0.0, 0.0));
        let kinds = |l: Level| {
            let (_, g) = snap(&index, &Ask { level: l, ..a });
            g.iter()
                .map(|g| matches!(g, Guide::Space { .. }))
                .collect::<Vec<_>>()
        };
        assert!(kinds(Level::Full).contains(&true));
        assert!(!kinds(Level::AlignOnly).contains(&true));
        // Paused: the move is left alone.
        let (d, g) = snap(
            &index,
            &Ask {
                level: Level::Paused,
                ..a
            },
        );
        assert_eq!(d, a.delta);
        assert!(g.is_empty());
        // Near: a far box's side does not pull.
        let index = Index::new(vec![cube(100.0)]);
        let start = cube(108.0);
        let delta = DVec3::new(-7.95, 0.0, 0.0);
        let (d, _) = snap(
            &index,
            &Ask {
                level: Level::Near,
                ..ask(start, delta)
            },
        );
        assert!(
            (start.lo.x + d.x - 100.0).abs() < 1e-12,
            "near enough: 3 sizes"
        );
        let index = Index::new(vec![cube(0.0)]);
        let start = cube(100.0);
        let delta = DVec3::new(-99.95, 50.0, 0.0);
        let (d, _) = snap(
            &index,
            &Ask {
                level: Level::Near,
                ..ask(start, delta)
            },
        );
        assert_eq!(d, delta, "too far in Near");
        assert_eq!(Level::Full.lower().lower().lower(), Level::Paused);
        assert!(Level::Paused.notice().is_some() && Level::Full.notice().is_none());
    }

    #[test]
    fn a_lock_leaves_one_axis() {
        let index = Index::new(vec![cube(0.0)]);
        let start = Bounds::new(DVec3::new(5.0, 3.05, 0.0), DVec3::new(6.0, 4.05, 1.0));
        let mut a = ask(start, DVec3::new(-4.95, -3.0, 0.0));
        a.axes = [false, true, false];
        let (d, _) = snap(&index, &a);
        assert_eq!(d.x, -4.95, "x is not pulled under a y lock");
        assert!((start.lo.y + d.y).abs() < 1e-12);
    }

    #[test]
    fn the_index_finds_values_in_range_only() {
        let index = Index::new((0..100).map(|i| cube(f64::from(i) * 3.0)).collect());
        let found: Vec<f64> = index.near(0, 30.0, 0.6).map(|(x, _, _)| x).collect();
        assert_eq!(found, vec![30.0, 30.5]);
        assert_eq!(index.len(), 100);
    }

    fn scale_ask(moving: Bounds, anchor: DVec3, scaled: [bool; 3], t: f64) -> ScaleAsk {
        ScaleAsk {
            moving,
            anchor,
            scaled,
            t,
            tol: 0.1,
            level: Level::Full,
            cap: 200,
        }
    }

    #[test]
    fn a_scaled_box_takes_a_neighbours_size() {
        // A neighbour 2.5 wide far off in x; the cube scales in x from its
        // low side and comes near 2.5 wide (but its high side meets nothing).
        let index = Index::new(vec![Bounds::new(
            DVec3::new(20.0, 0.0, 0.0),
            DVec3::new(22.5, 1.0, 1.0),
        )]);
        let a = scale_ask(cube(0.0), DVec3::ZERO, [true, false, false], 2.46);
        let (t, g) = snap_scale(&index, &a);
        assert!((t - 2.5).abs() < 1e-12, "{t}");
        assert!(matches!(
            g[0],
            Guide::Size { axis: 0, size, mine, .. } if size == 2.5 && (mine.hi.x - 2.5).abs() < 1e-12
        ));
        // Too far from 2.5: left alone.
        let (t, g) = snap_scale(&index, &ScaleAsk { t: 2.3, ..a });
        assert_eq!(t, 2.3);
        assert!(g.is_empty());
        // Short of time: equal sizes go first.
        let (t, _) = snap_scale(
            &index,
            &ScaleAsk {
                level: Level::AlignOnly,
                ..a
            },
        );
        assert_eq!(t, 2.46);
    }

    #[test]
    fn the_side_being_dragged_lines_up_with_a_neighbour() {
        // A neighbour whose high side is at x = 3; the cube's high side is
        // dragged from 1 to 2.95 about its low side.
        let index = Index::new(vec![Bounds::new(
            DVec3::new(1.0, 4.0, 0.0),
            DVec3::new(3.0, 5.0, 1.0),
        )]);
        let a = scale_ask(cube(0.0), DVec3::ZERO, [true, false, false], 2.95);
        let (t, g) = snap_scale(&index, &a);
        assert!((t - 3.0).abs() < 1e-12, "{t}");
        assert!(
            g.iter()
                .any(|g| matches!(g, Guide::Align { axis: 0, at, .. } if *at == 3.0))
        );
        // About the centre both sides move: the low side, at -0.45 for
        // t = 1.9, is pulled to a neighbour's low side at -0.5 (t = 2).
        let index = Index::new(vec![Bounds::new(
            DVec3::new(-0.5, 4.0, 0.0),
            DVec3::new(0.2, 5.0, 1.0),
        )]);
        let a = scale_ask(cube(0.0), DVec3::new(0.5, 0.5, 0.5), [true; 3], 1.9);
        let (t, _) = snap_scale(&index, &a);
        assert!((t - 2.0).abs() < 1e-12, "{t}");
    }

    fn heading(dir: DVec3, x: f64) -> Heading {
        Heading {
            dir,
            bounds: cube(x),
        }
    }

    fn turn_ask(angle: f64) -> TurnAsk {
        TurnAsk {
            mine: DVec3::X,
            moving: cube(5.0),
            centre: DVec3::new(5.5, 0.5, 0.0),
            normal: DVec3::Z,
            angle,
            tol: 0.05,
            level: Level::Full,
        }
    }

    #[test]
    fn a_turn_makes_an_edge_parallel_to_a_neighbours_edge_at_any_angle() {
        let deg = |d: f64| d.to_radians();
        let at = |d: f64| DVec3::new(d.to_radians().cos(), d.to_radians().sin(), 0.0);
        // A wall's long edge at 33°, ten metres away.
        let wall = Edges {
            bounds: Bounds::new(DVec3::new(10.0, 0.0, 0.0), DVec3::new(12.0, 1.0, 1.0)),
            edges: edge_dirs([(
                DVec3::new(10.0, 0.0, 0.0),
                DVec3::new(10.0, 0.0, 0.0) + at(33.0) * 2.0,
            )]),
        };
        // The moving box's edges along x and y.
        let mine = edge_dirs([
            (DVec3::ZERO, DVec3::X),
            (DVec3::ZERO, DVec3::Y),
            (DVec3::ZERO, DVec3::Z),
        ]);
        assert_eq!(mine.len(), 3);
        let ask = |a: f64| TurnAsk {
            angle: a,
            ..turn_ask(0.0)
        };
        // 31.5°: its x edge pulled parallel to the wall, at 33°.
        let (a, g) = snap_angle(std::slice::from_ref(&wall), &mine, &ask(deg(31.5))).unwrap();
        assert!((a - deg(33.0)).abs() < 1e-12, "{}", a.to_degrees());
        assert!(matches!(g, Guide::Angle { .. }));
        // 124°: its y edge, at 123°.
        let (a, _) = snap_angle(std::slice::from_ref(&wall), &mine, &ask(deg(124.0))).unwrap();
        assert!((a - deg(123.0)).abs() < 1e-12, "{}", a.to_degrees());
        // 40°: nothing within the pull; paused: nothing.
        assert!(snap_angle(std::slice::from_ref(&wall), &mine, &ask(deg(40.0))).is_none());
        let paused = TurnAsk {
            level: Level::Paused,
            ..ask(deg(32.9))
        };
        assert!(snap_angle(std::slice::from_ref(&wall), &mine, &paused).is_none());
        // An edge standing up out of the plane of the turn is not matched.
        let up = Edges {
            bounds: wall.bounds,
            edges: edge_dirs([(DVec3::ZERO, DVec3::new(0.1, 0.05, 1.0))]),
        };
        assert!(snap_angle(&[up], &mine, &ask(deg(0.5))).is_none());
    }

    #[test]
    fn a_turn_matches_a_neighbours_heading_or_squares_to_it() {
        let deg = |d: f64| d.to_radians();
        let n = DVec3::new(deg(30.0).cos(), deg(30.0).sin(), 0.0);
        let hs = [heading(n, 0.0)];
        // 28.5°: pulled to 30°, parallel.
        let (a, g) = snap_turn(&hs, &turn_ask(deg(28.5))).unwrap();
        assert!((a - deg(30.0)).abs() < 1e-12, "{}", a.to_degrees());
        assert!(matches!(g, Guide::Turn { square: false, .. }));
        // 121°: pulled to 120°, square to it.
        let (a, g) = snap_turn(&hs, &turn_ask(deg(121.0))).unwrap();
        assert!((a - deg(120.0)).abs() < 1e-12);
        assert!(matches!(g, Guide::Turn { square: true, .. }));
        // 40°: nothing within the pull.
        assert!(snap_turn(&hs, &turn_ask(deg(40.0))).is_none());
        // A heading standing up out of the plane of the turn is not matched.
        let up = [heading(DVec3::new(0.1, 0.05, 1.0), 0.0)];
        assert!(snap_turn(&up, &turn_ask(deg(0.5))).is_none());
        assert!(
            snap_turn(
                &hs,
                &TurnAsk {
                    level: Level::Paused,
                    ..turn_ask(deg(29.9))
                }
            )
            .is_none()
        );
    }
}
