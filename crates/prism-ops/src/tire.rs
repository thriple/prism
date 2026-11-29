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
