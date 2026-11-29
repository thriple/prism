//! A tire's body (Wheel Designer, brief 57 part 2): a cross-section of
//! tangent arcs turned a full turn about the axle, kept exact, and a blank
//! disc in the middle where the rim would be.
//!
//! The wheel's own axes: the axle is red (x), the middle of the tire is at
//! the origin, and up is blue (z). The cross-section is drawn as
//! (across, out): `across` along the axle, `out` the distance from it.
//! From the rim on the right it runs up the side wall to the widest point,
//! round the shoulder, over the crown, and down the other side, each arc
//! tangent to the next; the bead seat along the rim closes it.

use prism_math::DVec3;
use prism_topo::Model;

/// The widest crown half-angle, at roundness 1 (degrees): the crown then
/// covers nearly the whole width, as a motorcycle tire's does.
const ROUND_DEG: f64 = 60.0;
/// The crown half-angle at roundness 0 (degrees): nearly flat.
const FLAT_DEG: f64 = 2.0;
/// The tread band's share of the section width, flat and round.
const BAND_FLAT: f64 = 0.8;
const BAND_ROUND: f64 = 0.98;
/// The rim's half width, as a share of the section width.
const RIM_SHARE: f64 = 0.4;
/// At full softness (pressure 1): the side walls bulge out by this share
/// of the width, and the tire is lower by this share of its side wall.
const BULGE: f64 = 0.12;
const DROP: f64 = 0.04;

pub const SIZES: &str =
    "The tire's radius must be bigger than the rim's, and its width more than zero";
pub const SHAPE: &str =
    "That tire's side wall is too short for its shoulders: make it taller or less round";

/// What sets a tire's shape. Lengths are in model units (metres).
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Tire {
    /// To the top of the tread band, at full pressure.
    pub radius: f64,
    /// The section width, at full pressure.
    pub width: f64,
    pub rim_radius: f64,
    /// 0 a nearly flat crown, 1 a round one (0 to 1).
    pub roundness: f64,
    /// 0 full pressure, 1 soft: the side walls bulge and the tire is lower.
    pub pressure: f64,
}

impl Default for Tire {
    /// A 205/55 R16 car tire.
    fn default() -> Self {
        let width = 0.205;
        let rim_radius = 16.0 * 0.0254 / 2.0;
        Tire {
            radius: rim_radius + width * 0.55,
            width,
            rim_radius,
            roundness: 0.3,
            pressure: 0.0,
        }
    }
}

/// One piece of the cross-section, as (across, out).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Piece {
    /// Counter-clockwise (seen with across to the right and out up) from
    /// `from` to `to` round `centre`.
    Arc {
        centre: [f64; 2],
        radius: f64,
        from: [f64; 2],
        to: [f64; 2],
    },
    Line {
        from: [f64; 2],
        to: [f64; 2],
    },
}

impl Piece {
    pub fn from(&self) -> [f64; 2] {
        match *self {
            Piece::Arc { from, .. } | Piece::Line { from, .. } => from,
        }
    }
    pub fn to(&self) -> [f64; 2] {
        match *self {
            Piece::Arc { to, .. } | Piece::Line { to, .. } => to,
        }
    }
}

impl Tire {
    /// The cross-section, counter-clockwise from the rim on the right:
    /// side wall, shoulder, crown, shoulder, side wall, bead seat.
    pub fn profile(&self) -> Result<Vec<Piece>, &'static str> {
        let ok = |v: f64| v.is_finite() && v > 0.0;
        if !ok(self.width) || !ok(self.rim_radius) || !ok(self.radius - self.rim_radius) {
            return Err(SIZES);
        }
        let k = self.roundness.clamp(0.0, 1.0);
        let p = self.pressure.clamp(0.0, 1.0);
        let wall = self.radius - self.rim_radius;
        let outer = self.radius - DROP * p * wall;
        let half = self.width * (1.0 + BULGE * p) / 2.0;
        let band = self.width * (BAND_FLAT + (BAND_ROUND - BAND_FLAT) * k) / 2.0;
        let theta = (FLAT_DEG + (ROUND_DEG - FLAT_DEG) * k).to_radians();
        let (s, c) = theta.sin_cos();
        let rc = band / s;
        let rs = (half - band) / (1.0 - s);
        let cc = [0.0, outer - rc];
        let cs = [(rc - rs) * s, cc[1] + (rc - rs) * c];
        let crown = [band, cc[1] + rc * c];
        let widest = [half, cs[1]];
        let rim = [self.width * RIM_SHARE, self.rim_radius];
        let (d, e) = (widest[0] - rim[0], widest[1] - rim[1]);
        // The side wall needs room below the shoulder, and the shoulder must
        // be the smaller arc.
        if !(rs > 0.0 && rs < rc && e > rs * 0.25 && d > 0.0) {
            return Err(SHAPE);
        }
        let rw = (d * d + e * e) / (2.0 * d);
        let cw = [widest[0] - rw, widest[1]];
        let m = |q: [f64; 2]| [-q[0], q[1]];
        Ok(vec![
            Piece::Arc {
                centre: cw,
                radius: rw,
                from: rim,
                to: widest,
            },
            Piece::Arc {
                centre: cs,
                radius: rs,
                from: widest,
                to: crown,
            },
            Piece::Arc {
                centre: cc,
                radius: rc,
                from: crown,
                to: m(crown),
            },
            Piece::Arc {
                centre: m(cs),
                radius: rs,
                from: m(crown),
                to: m(widest),
            },
            Piece::Arc {
                centre: m(cw),
                radius: rw,
                from: m(widest),
                to: m(rim),
            },
            Piece::Line {
                from: m(rim),
                to: rim,
            },
        ])
    }

    /// The tire as an exact closed solid: the cross-section turned about
    /// the axle (red).
    pub fn body(&self) -> Result<Model, &'static str> {
        let pieces = self.profile()?;
        let mut m = Model::new();
        let at = |q: [f64; 2]| DVec3::new(q[0], 0.0, q[1]);
        let mut first = None;
        let mut prev = None;
        for piece in &pieces {
            let a = prev.unwrap_or_else(|| m.add_vertex(at(piece.from())));
            first.get_or_insert(a);
            let b = match (piece, first) {
                (Piece::Line { .. }, Some(f)) if piece.to() == pieces[0].from() => f,
                _ => m.add_vertex(at(piece.to())),
            };
            let curve = match *piece {
                Piece::Arc { centre, radius, .. } => prism_geom::Curve::Arc {
                    centre: at(centre),
                    // Counter-clockwise across-to-out is about -y.
                    axis: -DVec3::Y,
                    radius,
                },
                Piece::Line { .. } => prism_geom::Curve::Line,
            };
            m.add_curve_edge(a, b, curve, None).ok_or(SHAPE)?;
            prev = Some(b);
        }
        // The axle, to turn about: a line through the middle, clear of the
        // cross-section.
        let half = self.width;
        let (x0, x1) = (
            m.add_vertex(-DVec3::X * half),
            m.add_vertex(DVec3::X * half),
        );
        let axle = m
            .add_curve_edge(x0, x1, prism_geom::Curve::Line, None)
            .ok_or(SHAPE)?;
        let edges = m.edges().map(|(id, _)| id).collect();
        let (mut w, _) = crate::loft::revolved(&m, &edges)?;
        w.remove_edge(axle);
        for v in [x0, x1] {
            w.remove_vertex(v);
        }
        crate::health::orient(&mut w, None);
        Ok(w)
    }

    /// The blank disc where the rim and hub would be: a solid cylinder
    /// along the axle, the rim's radius, as wide as the bead seats.
    pub fn hub(&self) -> Model {
        let half = self.width * RIM_SHARE;
        let mut m = crate::primitives::cylinder(self.rim_radius, 2.0 * half);
        // The primitive stands on z; turn it to lie along x, centred.
        let turn = prism_math::DAffine3::from_cols(DVec3::Z, DVec3::Y, -DVec3::X, DVec3::X * half);
        crate::transform::affine(&mut m, &turn);
        crate::health::orient(&mut m, None);
        m
    }
}

pub const NO_TREAD: &str =
    "The tread is empty: draw it flat first (across red, along green, up blue)";
pub const TOO_WIDE: &str =
    "The tread reaches past the rim: stretch it less or move it back to the middle";
pub const TREAD_CURVED: &str =
    "Cylinders, cones, spheres and tori in a tread cannot be wrapped yet: make them freeform first";

/// How much detail a wheel's game version has (brief 57 part 6): only
/// that; the wheel itself is always exact to the document's tolerance.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Detail {
    Low,
    #[default]
    Medium,
    High,
}

impl Detail {
    /// Steps round the tire.
    pub fn around(self) -> usize {
        match self {
            Detail::Low => 48,
            Detail::Medium => 96,
            Detail::High => 192,
        }
    }
    /// Steps per arc of the cross-section.
    pub fn across(self) -> usize {
        match self {
            Detail::Low => 3,
            Detail::Medium => 6,
            Detail::High => 12,
        }
    }
    /// The normal map's width, across the tread (pixels).
    pub fn map(self) -> u32 {
        match self {
            Detail::Low => 512,
            Detail::Medium => 1024,
            Detail::High => 2048,
        }
    }
}

/// How the flat tread lies on the tire (brief 57 part 3).
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Fit {
    /// How many pitches round the tire; `None` as many as fit at the
    /// tread's own length.
    pub pitches: Option<u32>,
    /// Sideways, along the cross-section from the crown's middle (model
    /// units, towards red).
    pub shift: f64,
    /// Across, on top of the stretch that fits the tread to the crown (1
    /// is the crown exactly).
    pub stretch: f64,
    /// The relief's height, as a share of the tread's own (1 as drawn).
    pub height: f64,
}

impl Default for Fit {
    fn default() -> Self {
        Fit {
            pitches: None,
            shift: 0.0,
            stretch: 1.0,
            height: 1.0,
        }
    }
}

/// One pitch of tread wrapped onto the tire, to be placed `count` times
/// round the axle, each turned by a full turn over `count`.
#[derive(Clone, Debug)]
pub struct Wrapped {
    pub pitch: Model,
    pub count: u32,
    /// How much the pitch was stretched along to fit round exactly (1 as
    /// drawn), measured on the crown.
    pub along: f64,
    /// The pitch's two ends do not match, so a seam shows between pitches.
    pub open_seam: bool,
}

/// A point on the cross-section and the way out of the tire there.
#[derive(Clone, Copy, Debug)]
pub struct OnProfile {
    pub at: [f64; 2],
    pub out: [f64; 2],
}

/// The outer cross-section (no bead seat), walked by length.
pub struct Walk {
    /// Each arc: centre, radius, start angle, sweep (counter-clockwise),
    /// and the length from the right rim to its start.
    arcs: Vec<([f64; 2], f64, f64, f64, f64)>,
    pub total: f64,
    /// The crown's length.
    pub crown: f64,
}

impl Walk {
    pub fn new(pieces: &[Piece]) -> Walk {
        let mut arcs = Vec::new();
        let mut run = 0.0;
        let mut crown = 0.0;
        for (i, p) in pieces.iter().enumerate() {
            if let Piece::Arc {
                centre,
                radius,
                from,
                to,
            } = *p
            {
                let ang = |q: [f64; 2]| (q[1] - centre[1]).atan2(q[0] - centre[0]);
                let a0 = ang(from);
                let sweep = (ang(to) - a0).rem_euclid(std::f64::consts::TAU);
                arcs.push((centre, radius, a0, sweep, run));
                run += radius * sweep;
                if i == 2 {
                    crown = radius * sweep;
                }
            }
        }
        Walk {
            arcs,
            total: run,
            crown,
        }
    }

    /// `sigma` from the crown's middle, positive towards the right rim.
    pub fn at(&self, sigma: f64) -> Option<OnProfile> {
        let t = self.total / 2.0 - sigma;
        if !(-1e-12..=self.total + 1e-12).contains(&t) {
            return None;
        }
        let k = self.arcs.iter().rposition(|a| a.4 <= t).unwrap_or(0);
        let (c, r, a0, sweep, start) = self.arcs[k];
        let a = a0 + ((t - start) / r).min(sweep);
        let out = [a.cos(), a.sin()];
        Some(OnProfile {
            at: [c[0] + r * out[0], c[1] + r * out[1]],
            out,
        })
    }

    /// Where one arc meets the next, as `sigma`.
    pub fn joints(&self) -> Vec<f64> {
        self.arcs
            .iter()
            .skip(1)
            .map(|a| self.total / 2.0 - a.4)
            .collect()
    }
}

impl Tire {
    /// One pitch of `tread` (drawn flat: red across, green along, blue up;
    /// placed by its box, its middle across on the crown's middle, its
    /// lowest point on the tire) wrapped onto the tire, accurate to
    /// tolerance (DECISIONS #40). Each point goes onto the cross-section
    /// at its place across (measured along the cross-section, so a wide
    /// tread rolls over the shoulders), round the axle by its place along,
    /// and out along the tire's own normal under it by its height, so
    /// nothing on a side wall leans. Nothing for a tread it cannot fit.
    /// Where a tread with box `lo`..`hi` goes on the tire with `fit`.
    pub fn layout(
        &self,
        lo: DVec3,
        hi: DVec3,
        fit: &Fit,
        tol: f64,
    ) -> Result<Layout, &'static str> {
        let walk = Walk::new(&self.profile()?);
        let (width, length) = (hi.x - lo.x, hi.y - lo.y);
        if width <= tol || length <= tol {
            return Err(NO_TREAD);
        }
        let mut l = Layout {
            lo,
            hi,
            middle: (lo.x + hi.x) / 2.0,
            scale: walk.crown / width * fit.stretch.max(1e-6),
            shift: fit.shift,
            count: 1,
            turn: 0.0,
            top: walk.at(0.0).map_or(self.radius, |p| p.at[1]),
            height: fit.height.max(0.0),
            walk,
        };
        let half = l.walk.total / 2.0;
        if [lo.x, hi.x].iter().any(|x| l.sigma(*x).abs() > half + tol) {
            return Err(TOO_WIDE);
        }
        let round = std::f64::consts::TAU * l.top;
        l.count = fit
            .pitches
            .unwrap_or_else(|| (round / length).round().max(1.0) as u32)
            .max(1);
        l.turn = std::f64::consts::TAU / f64::from(l.count) / length;
        Ok(l)
    }

    pub fn wrap(&self, tread: &Model, fit: &Fit) -> Result<Wrapped, &'static str> {
        let (lo, hi) = tread.bbox().ok_or(NO_TREAD)?;
        let tol = tread.tol();
        if tread.faces().any(|(_, f)| {
            !matches!(
                f.surface,
                prism_geom::Surface::Plane(_) | prism_geom::Surface::Nurbs(_)
            )
        }) {
            return Err(TREAD_CURVED);
        }
        let lay = self.layout(lo, hi, fit, tol.dist)?;
        let walk = &lay.walk;
        let (middle, scale, top, count, turn, height) = (
            lay.middle, lay.scale, lay.top, lay.count, lay.turn, lay.height,
        );
        let half = walk.total / 2.0;
        let length = hi.y - lo.y;
        let round = std::f64::consts::TAU * top;
        let sigma = |x: f64| lay.sigma(x);
        let map = |p: DVec3| {
            let s = sigma(p.x).clamp(-half, half);
            let on = walk.at(s).unwrap_or(OnProfile {
                at: [0.0, top],
                out: [0.0, 1.0],
            });
            let h = (p.z - lo.z) * height;
            let (a, r) = (on.at[0] + on.out[0] * h, on.at[1] + on.out[1] * h);
            let phi = (p.y - lo.y) * turn;
            DVec3::new(a, r * phi.sin(), r * phi.cos())
        };
        let folds = |_: DVec3, _: f64| false;
        let creases = walk
            .joints()
            .iter()
            .map(|s| middle + (s - fit.shift) / scale)
            .collect();
        let w = crate::deform::Warp {
            map: &map,
            folds: &folds,
            origin: DVec3::ZERO,
            axis: DVec3::X,
            creases,
        };
        let mut pitch = tread.clone();
        crate::deform::warp(&mut pitch, &w)?;
        Ok(Wrapped {
            pitch,
            count,
            along: round / f64::from(count) / length,
            open_seam: !ends_match(tread, lo.y, hi.y),
        })
    }
}

/// Where a tread goes on a tire: across onto the cross-section, round by
/// its place along, out by its height.
pub struct Layout {
    pub walk: Walk,
    /// The tread's box.
    pub lo: DVec3,
    pub hi: DVec3,
    pub middle: f64,
    /// Across: cross-section length per unit of the tread's width.
    pub scale: f64,
    pub shift: f64,
    pub count: u32,
    /// Round: radians per unit of the tread's length.
    pub turn: f64,
    /// The crown's top, from the axle.
    pub top: f64,
    /// The relief's share of its own height.
    pub height: f64,
}

impl Layout {
    /// The tread's `x` as a place along the cross-section.
    pub fn sigma(&self, x: f64) -> f64 {
        self.shift + (x - self.middle) * self.scale
    }

    /// How much the pitch is stretched along, measured on the crown.
    pub fn along(&self) -> f64 {
        self.turn * self.top
    }
}

/// Whether the points on the tread's two ends (its first and last place
/// along) match across and up, so pitches join without a seam.
fn ends_match(tread: &Model, y0: f64, y1: f64) -> bool {
    let tol = tread.tol();
    let end = |y: f64| -> Vec<(f64, f64)> {
        let mut v: Vec<(f64, f64)> = tread
            .vertices()
            .filter(|(_, p)| (p.y - y).abs() <= tol.dist)
            .map(|(_, p)| (p.x, p.z))
            .collect();
        v.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
        v
    };
    let (a, b) = (end(y0), end(y1));
    a.len() == b.len()
        && a.iter()
            .zip(&b)
            .all(|(p, q)| (p.0 - q.0).abs() <= tol.dist && (p.1 - q.1).abs() <= tol.dist)
}
