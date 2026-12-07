//! The Tolerance window (Fit & Mechanisms part 4, PLAN 1.15): a
//! modifier on the selected groups and components (Clearance, Press,
//! Shrink, or none), the profile it takes its amount from, and that
//! profile's values. The drawn parts never change; export and View >
//! Show Compensated use the grown or shrunk copy.

use prism_doc::{Command, Fit, FitKind, Profile};

use super::Session;

/// A profile value the window shows as a field.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ProfileField {
    Kerf,
    Tool,
    Clearance,
    Shrink,
}

impl ProfileField {
    pub const ALL: [ProfileField; 4] = [
        ProfileField::Kerf,
        ProfileField::Tool,
        ProfileField::Clearance,
        ProfileField::Shrink,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ProfileField::Kerf => "Kerf",
            ProfileField::Tool => "Bit diameter",
            ProfileField::Clearance => "Clearance",
            ProfileField::Shrink => "Shrink",
        }
    }

    fn get(self, p: &Profile) -> f64 {
        match self {
            ProfileField::Kerf => p.kerf,
            ProfileField::Tool => p.tool,
            ProfileField::Clearance => p.clearance,
            ProfileField::Shrink => p.shrink,
        }
    }

    fn set(self, p: &mut Profile, v: f64) {
        match self {
            ProfileField::Kerf => p.kerf = v.max(0.0),
            ProfileField::Tool => p.tool = v.max(0.0),
            ProfileField::Clearance => p.clearance = v.max(0.0),
            ProfileField::Shrink => p.shrink = v.clamp(0.0, 0.5),
        }
    }
}

/// A change from the window.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum FitOp {
    /// The selected parts' modifier (None takes it off).
    Kind(Option<FitKind>),
    /// The profile the selected parts' modifier takes its amount from.
    Profile(usize),
    /// A value of the shown profile.
    Set(ProfileField, f64),
}

/// What the window shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FitPanel {
    /// How many groups and components are selected.
    pub selected: usize,
    /// Their modifier's kind, when they all have the same (None: none).
    pub kind: Option<FitKind>,
    /// Their modifiers differ.
    pub mixed: bool,
    /// Every profile's name; `profile` is the one shown.
    pub profiles: Vec<String>,
    pub profile: usize,
    /// The shown profile's values, as text.
    pub fields: Vec<(ProfileField, String)>,
    /// What the selected parts will be on export, in a line.
    pub effect: String,
}

/// Said when the window is used with nothing selected.
pub const FIT_PICK: &str = "Select a group or component to put a tolerance modifier on";

impl Session {
    /// What the Tolerance window shows for the selection.
    pub fn fit_panel(&self) -> FitPanel {
        let asm = self.doc.assembly();
        let profiles = asm.profiles();
        let fits: Vec<Option<Fit>> = self.groups.iter().map(|i| asm.fit(*i)).collect();
        let first = fits.first().copied().flatten();
        let mixed = fits.iter().any(|f| *f != fits[0]);
        let profile = first
            .map(|f| f.profile)
            .unwrap_or(self.fit_profile)
            .min(profiles.len().saturating_sub(1));
        let mut p = FitPanel {
            selected: self.groups.len(),
            kind: first.map(|f| f.kind),
            mixed,
            profiles: profiles.iter().map(|p| p.name.clone()).collect(),
            profile,
            ..Default::default()
        };
        if let Some(pr) = profiles.get(profile) {
            p.fields = ProfileField::ALL
                .iter()
                .map(|f| (*f, self.fit_text_of(*f, f.get(pr))))
                .collect();
            p.effect = match first.filter(|_| !mixed) {
                Some(f) => {
                    let (d, k) = f.amounts(pr);
                    if f.kind == FitKind::Shrink {
                        format!("Exported {:.2} % larger", (k - 1.0) * 100.0)
                    } else {
                        format!(
                            "Exported {} each side {}",
                            if d < 0.0 { "smaller" } else { "larger" },
                            self.number.show(d.abs())
                        )
                    }
                }
                None if mixed => "The selected parts' modifiers differ".to_owned(),
                None => "Exported as drawn".to_owned(),
            };
        }
        p
    }

    fn fit_text_of(&self, f: ProfileField, v: f64) -> String {
        match f {
            ProfileField::Shrink => format!("{} %", (v * 1000.0).round() / 10.0),
            _ => self.number.show(v),
        }
    }

    /// A change from the window, as an input (recorded).
    pub fn fit_input(&mut self, op: FitOp) {
        let t = self.time;
        self.handle(&super::Event {
            t,
            input: super::Input::Tolerance { op },
        });
    }

    /// A typed profile value: a length, or a percentage for Shrink.
    pub fn fit_text(&mut self, field: ProfileField, text: &str) {
        let t = text.trim();
        let v = if field == ProfileField::Shrink {
            t.trim_end_matches('%')
                .trim()
                .parse::<f64>()
                .ok()
                .map(|v| v / 100.0)
        } else {
            self.number.length(t)
        };
        if let Some(v) = v.filter(|v| v.is_finite()) {
            self.fit_input(FitOp::Set(field, v));
        }
    }

    pub(super) fn fit_set(&mut self, op: &FitOp) {
        let asm = self.doc.assembly();
        let chosen = self
            .groups
            .iter()
            .find_map(|i| asm.fit(*i))
            .map_or(self.fit_profile, |f| f.profile);
        match op {
            FitOp::Kind(kind) => {
                if self.groups.is_empty() {
                    self.notice = Some(FIT_PICK);
                    return;
                }
                let fit = kind.map(|kind| Fit {
                    kind,
                    profile: chosen,
                });
                self.run(Command::SetFit {
                    instances: self.groups.clone(),
                    fit,
                });
            }
            FitOp::Profile(k) => {
                self.fit_profile = *k;
                let with: std::collections::BTreeSet<_> = self
                    .groups
                    .iter()
                    .copied()
                    .filter(|i| asm.fit(*i).is_some())
                    .collect();
                let kind = with.iter().find_map(|i| asm.fit(*i)).map(|f| f.kind);
                if let Some(kind) = kind {
                    self.run(Command::SetFit {
                        instances: with,
                        fit: Some(Fit { kind, profile: *k }),
                    });
                }
            }
            FitOp::Set(field, v) => {
                let mut p = match asm.profiles().get(chosen) {
                    Some(p) => p.clone(),
                    None => return,
                };
                field.set(&mut p, *v);
                self.run(Command::SetProfile {
                    index: chosen,
                    profile: p,
                });
            }
        }
    }
}
