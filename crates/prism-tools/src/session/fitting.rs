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
    MinFeature,
}

impl ProfileField {
    pub const ALL: [ProfileField; 5] = [
        ProfileField::Kerf,
        ProfileField::Tool,
        ProfileField::Clearance,
        ProfileField::Shrink,
        ProfileField::MinFeature,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ProfileField::Kerf => "Kerf",
            ProfileField::Tool => "Bit diameter",
            ProfileField::Clearance => "Clearance",
            ProfileField::Shrink => "Shrink",
            ProfileField::MinFeature => "Minimum feature",
        }
    }

    fn get(self, p: &Profile) -> f64 {
        match self {
            ProfileField::Kerf => p.kerf,
            ProfileField::Tool => p.tool,
            ProfileField::Clearance => p.clearance,
            ProfileField::Shrink => p.shrink,
            ProfileField::MinFeature => p.min_feature,
        }
    }

    fn set(self, p: &mut Profile, v: f64) {
        match self {
            ProfileField::Kerf => p.kerf = v.max(0.0),
            ProfileField::Tool => p.tool = v.max(0.0),
            ProfileField::Clearance => p.clearance = v.max(0.0),
            ProfileField::Shrink => p.shrink = v.clamp(0.0, 0.5),
            ProfileField::MinFeature => p.min_feature = v.max(0.0),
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
    /// How many groups and components are selected, or faces when no
    /// group is (`faces`).
    pub selected: usize,
    pub faces: bool,
    /// The kinds the selection can take (a face only moves).
    pub kinds: Vec<FitKind>,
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
pub const FIT_PICK: &str = "Select a group, a component or faces to put a tolerance modifier on";
/// Said when a face is given a kind only a whole part takes.
pub const FIT_FACE: &str = "A face takes a Clearance or Press fit; Shrink, Kerf and Dog-bone are for a whole group or component";

/// What the window's modifier goes on.
enum Target {
    Parts(std::collections::BTreeSet<prism_doc::InstanceId>),
    Faces(
        prism_doc::DefId,
        std::collections::BTreeSet<prism_topo::FaceId>,
    ),
}

impl Session {
    /// The selected groups and components, or else the selected faces of
    /// the open group.
    fn fit_target(&self) -> Option<Target> {
        if !self.groups.is_empty() {
            return Some(Target::Parts(self.groups.clone()));
        }
        if self.selection.faces.is_empty() {
            return None;
        }
        let def = self
            .doc
            .assembly()
            .context_def(&self.ctx)
            .unwrap_or(prism_doc::ROOT);
        Some(Target::Faces(def, self.selection.faces.clone()))
    }

    /// The modifier of each thing selected.
    fn fit_target_fits(&self, t: &Target) -> Vec<Option<Fit>> {
        let asm = self.doc.assembly();
        match t {
            Target::Parts(g) => g.iter().map(|i| asm.fit(*i)).collect(),
            Target::Faces(d, fs) => fs.iter().map(|f| asm.face_fit(*d, *f)).collect(),
        }
    }

    /// What the Tolerance window shows for the selection.
    pub fn fit_panel(&self) -> FitPanel {
        let asm = self.doc.assembly();
        let profiles = asm.profiles();
        let target = self.fit_target();
        let fits = target
            .as_ref()
            .map_or_else(Vec::new, |t| self.fit_target_fits(t));
        let first = fits.first().copied().flatten();
        let mixed = fits.iter().any(|f| *f != fits[0]);
        let profile = first
            .map(|f| f.profile)
            .unwrap_or(self.fit_profile)
            .min(profiles.len().saturating_sub(1));
        let faces = matches!(target, Some(Target::Faces(..)));
        let mut p = FitPanel {
            selected: fits.len(),
            faces,
            kinds: if faces {
                FitKind::FACE.to_vec()
            } else {
                FitKind::ALL.to_vec()
            },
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
                    match f.kind {
                        FitKind::Shrink => {
                            format!("Exported {:.2} % larger", (k - 1.0) * 100.0)
                        }
                        FitKind::DogBone => format!(
                            "Inside corners relieved for a {} bit",
                            self.number.show(pr.tool)
                        ),
                        _ if faces => format!(
                            "Exported with the faces moved {} {}",
                            if d < 0.0 { "in" } else { "out" },
                            self.number.show(d.abs())
                        ),
                        _ => format!(
                            "Exported {} each side {}",
                            if d < 0.0 { "smaller" } else { "larger" },
                            self.number.show(d.abs())
                        ),
                    }
                }
                None if mixed => "The selection's modifiers differ".to_owned(),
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

    /// The command that puts `fit` on the target.
    fn fit_command(t: Target, fit: Option<Fit>) -> Command {
        match t {
            Target::Parts(instances) => Command::SetFit { instances, fit },
            Target::Faces(def, faces) => Command::SetFaceFit { def, faces, fit },
        }
    }

    pub(super) fn fit_set(&mut self, op: &FitOp) {
        let asm = self.doc.assembly();
        let target = self.fit_target();
        let chosen = target
            .as_ref()
            .and_then(|t| self.fit_target_fits(t).into_iter().flatten().next())
            .map_or(self.fit_profile, |f| f.profile);
        match op {
            FitOp::Kind(kind) => {
                let Some(t) = target else {
                    self.notice = Some(FIT_PICK);
                    return;
                };
                if let (Target::Faces(..), Some(k)) = (&t, kind)
                    && !FitKind::FACE.contains(k)
                {
                    self.notice = Some(FIT_FACE);
                    return;
                }
                let fit = kind.map(|kind| Fit {
                    kind,
                    profile: chosen,
                });
                self.run(Self::fit_command(t, fit));
            }
            FitOp::Profile(k) => {
                self.fit_profile = *k;
                let Some(t) = target else { return };
                let kind = self
                    .fit_target_fits(&t)
                    .into_iter()
                    .flatten()
                    .next()
                    .map(|f| f.kind);
                // Only the things that have a modifier change profile.
                let t = match t {
                    Target::Parts(g) => {
                        Target::Parts(g.into_iter().filter(|i| asm.fit(*i).is_some()).collect())
                    }
                    Target::Faces(d, fs) => Target::Faces(
                        d,
                        fs.into_iter()
                            .filter(|f| asm.face_fit(d, *f).is_some())
                            .collect(),
                    ),
                };
                if let Some(kind) = kind {
                    self.run(Self::fit_command(t, Some(Fit { kind, profile: *k })));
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
