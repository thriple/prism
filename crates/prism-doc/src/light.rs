//! Lamps and the light from outside, for the Render View (brief 69 part 3).
//! Lamps are in the world and change no geometry.

use prism_math::DVec3;
use serde::{Deserialize, Serialize};

use crate::image::ImageId;

/// A lamp's id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct LightId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum LightKind {
    /// Shines every way, from a ball of this radius.
    Point { radius: f64 },
    /// A cone `angle` across (radians); `soft` is how much of it the edge
    /// fades over (0 to 1).
    Spot { radius: f64, angle: f64, soft: f64 },
    /// A flat panel, shining from one side.
    Area { width: f64, height: f64 },
}

impl LightKind {
    pub fn name(&self) -> &'static str {
        match self {
            LightKind::Point { .. } => "Point",
            LightKind::Spot { .. } => "Spot",
            LightKind::Area { .. } => "Area",
        }
    }
}

/// A lamp. It points at `target`, and brightness 1 makes what is there as
/// bright as in the sun, however far away the lamp is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Light {
    pub name: String,
    pub kind: LightKind,
    pub at: DVec3,
    pub target: DVec3,
    /// Linear.
    pub color: [f32; 3],
    pub brightness: f32,
    pub on: bool,
}

/// The narrowest and widest a spot's cone can be (radians).
pub const SPOT: [f64; 2] = [0.02, 3.0];
/// The brightest a lamp can be.
pub const BRIGHTEST: f32 = 100.0;

impl Light {
    /// A new lamp of a kind ("Point", "Spot" or "Area"), sized to how far
    /// it is from its target.
    pub fn new(kind: &str, at: DVec3, target: DVec3) -> Light {
        let d = at.distance(target);
        let radius = d * 0.04;
        Light {
            name: String::new(),
            kind: match kind {
                "Spot" => LightKind::Spot {
                    radius,
                    angle: 50f64.to_radians(),
                    soft: 0.2,
                },
                "Area" => LightKind::Area {
                    width: d * 0.5,
                    height: d * 0.5,
                },
                _ => LightKind::Point { radius },
            },
            at,
            target,
            color: [1.0; 3],
            brightness: 1.0,
            on: true,
        }
    }

    /// The way it points.
    pub fn aim(&self) -> DVec3 {
        (self.target - self.at).normalize_or(DVec3::NEG_Z)
    }

    /// The way a panel's width runs: level, unless it points up or down.
    pub fn across(&self) -> DVec3 {
        let aim = self.aim();
        let level = aim.cross(DVec3::Z);
        // Near straight up or down, along red.
        if level.length() < 1e-3 {
            (DVec3::X - aim * aim.x).normalize()
        } else {
            level.normalize()
        }
    }

    /// Every number usable, and the lamp not on its own target.
    pub fn sound(&self) -> bool {
        let sizes = match self.kind {
            LightKind::Point { radius } => radius >= 0.0 && radius.is_finite(),
            LightKind::Spot {
                radius,
                angle,
                soft,
            } => {
                radius >= 0.0
                    && radius.is_finite()
                    && (SPOT[0]..=SPOT[1]).contains(&angle)
                    && (0.0..=1.0).contains(&soft)
            }
            LightKind::Area { width, height } => {
                width > 0.0 && height > 0.0 && width.is_finite() && height.is_finite()
            }
        };
        sizes
            && self.at.is_finite()
            && self.target.is_finite()
            && (self.target - self.at).try_normalize().is_some()
            && (0.0..=BRIGHTEST).contains(&self.brightness)
            && self.color.iter().all(|c| (0.0..=1.0).contains(c))
    }

    /// Everything `k` times larger about the origin: it looks the same.
    pub(crate) fn resize(&mut self, k: f64) {
        self.at *= k;
        self.target *= k;
        match &mut self.kind {
            LightKind::Point { radius } | LightKind::Spot { radius, .. } => *radius *= k,
            LightKind::Area { width, height } => {
                *width *= k;
                *height *= k;
            }
        }
    }
}

/// The light from outside.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Environment {
    /// A panorama in place of View Settings' sky.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image: Option<ImageId>,
    /// How far it is turned, clockwise from above (radians).
    pub turn: f64,
    /// The image shows behind the model.
    pub shown: bool,
    /// How bright the sky and the drawn sun are; 1 is as usual.
    pub sky: f32,
    pub sun: f32,
}

impl Default for Environment {
    fn default() -> Self {
        Environment {
            image: None,
            turn: 0.0,
            shown: true,
            sky: 1.0,
            sun: 1.0,
        }
    }
}

impl Environment {
    pub fn sound(&self) -> bool {
        let level = 0.0..=BRIGHTEST;
        self.turn.is_finite() && level.contains(&self.sky) && level.contains(&self.sun)
    }
}
