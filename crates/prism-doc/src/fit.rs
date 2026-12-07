//! Machining tolerances (Fit & Mechanisms part 4, PLAN 1.15): machine and
//! material profiles, and the tolerance modifier on a group or component.
//!
//! The drawn model never changes. A modifier is applied to the copy made
//! on export ([`crate::Assembly::compensated`]), and View > Show
//! Compensated shows that copy.

use serde::{Deserialize, Serialize};

/// A machine and material: what the modifiers take their amounts from.
/// Lengths in model units (metres); shrink a share (0.01 is 1%).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    pub name: String,
    /// The width the cutter takes (a laser's beam, a saw's blade).
    pub kerf: f64,
    /// The cutter's diameter (a router bit).
    pub tool: f64,
    /// The gap a part should leave to slide into another.
    pub clearance: f64,
    /// How much the material shrinks as it cools (a print).
    pub shrink: f64,
    /// The thinnest wall or narrowest slot the machine makes well (Model
    /// Health flags thinner ones; 4b). Zero: not checked.
    #[serde(default)]
    pub min_feature: f64,
}

/// The three profiles a document starts with (brief 63).
pub fn starting_profiles() -> Vec<Profile> {
    vec![
        Profile {
            name: "Laser, 6 mm ply".to_owned(),
            kerf: 0.000_15,
            tool: 0.0,
            clearance: 0.000_1,
            shrink: 0.0,
            min_feature: 0.000_5,
        },
        Profile {
            name: "CNC, 3.175 mm bit".to_owned(),
            kerf: 0.003_175,
            tool: 0.003_175,
            clearance: 0.000_2,
            shrink: 0.0,
            min_feature: 0.003_175,
        },
        Profile {
            name: "FDM print".to_owned(),
            kerf: 0.0,
            tool: 0.0,
            clearance: 0.000_2,
            shrink: 0.0,
            min_feature: 0.000_8,
        },
    ]
}

/// What a modifier does to its part on export.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FitKind {
    /// Smaller all over by the profile's clearance (half each side): a
    /// peg or tab that should slide in; its own holes grow as much.
    Clearance,
    /// Larger all over by the profile's clearance: a part pressed in.
    Press,
    /// Larger by the profile's shrink, about its own middle, so it shrinks
    /// back to size as it cools.
    Shrink,
    /// Larger all over by half the profile's kerf: the cut, on the waste
    /// side of the line, leaves the part at its drawn size (4b).
    Kerf,
    /// A round relief the size of the profile's bit at each inside corner
    /// along the part's blue axis, so a square corner fits all the way in
    /// (4b).
    DogBone,
}

impl FitKind {
    pub const ALL: [FitKind; 5] = [
        FitKind::Clearance,
        FitKind::Press,
        FitKind::Shrink,
        FitKind::Kerf,
        FitKind::DogBone,
    ];

    /// The kinds a single face can take: it moves along its own normal.
    pub const FACE: [FitKind; 2] = [FitKind::Clearance, FitKind::Press];

    pub fn name(self) -> &'static str {
        match self {
            FitKind::Clearance => "Clearance fit",
            FitKind::Press => "Press fit",
            FitKind::Shrink => "Shrink",
            FitKind::Kerf => "Kerf",
            FitKind::DogBone => "Dog-bone",
        }
    }
}

/// A tolerance modifier on a group or component instance: which kind,
/// and which profile (by its place in the document's list) it takes its
/// amount from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fit {
    pub kind: FitKind,
    pub profile: usize,
}

impl Fit {
    /// How far each face moves out (in, for less than zero), and how much
    /// the part is scaled, with `p` its profile.
    pub fn amounts(&self, p: &Profile) -> (f64, f64) {
        match self.kind {
            FitKind::Clearance => (-p.clearance / 2.0, 1.0),
            FitKind::Press => (p.clearance / 2.0, 1.0),
            FitKind::Shrink => (0.0, 1.0 / (1.0 - p.shrink.clamp(0.0, 0.5))),
            FitKind::Kerf => (p.kerf / 2.0, 1.0),
            FitKind::DogBone => (0.0, 1.0),
        }
    }
}
