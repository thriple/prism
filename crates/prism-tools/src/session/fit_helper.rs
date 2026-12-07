//! The Fit Helper window and Check Fit (Fit & Mechanisms part 5) in the
//! session: what is found among the parts of the open group (involving
//! the selected ones, when any are), selecting a finding's parts, its
//! one-step fix, and the faces coloured by their gap.

use std::collections::{BTreeMap, BTreeSet};

use prism_doc::{Command, Fit, FitKind, InstanceId};

use super::Session;
use crate::fitting::{Band, Finding, Kind, Part, face_bands, find};

/// A change from the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum FitHelperOp {
    /// Select finding `k`'s parts.
    Select(usize),
    /// Run finding `k`'s fix.
    Fix(usize),
}

/// One row of the window.
#[derive(Clone, Debug, PartialEq)]
pub struct FitHelperRow {
    pub label: &'static str,
    pub detail: String,
    /// The fix's button label, if there is one to make.
    pub fix: Option<&'static str>,
}

/// What the window shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FitHelperPanel {
    /// Which parts were checked, and against which profile.
    pub scope: String,
    pub rows: Vec<FitHelperRow>,
}

/// The cache of findings: the document's revision, the selected parts
/// and the profile they were found for.
pub(super) type FitCache = std::cell::RefCell<Option<(FitKey, Vec<Finding>)>>;
type FitKey = (u64, Vec<InstanceId>, Vec<InstanceId>, usize);

/// Check Fit's colours: touching, tight, in range.
fn band_materials() -> [prism_doc::Material; 3] {
    [
        prism_doc::Material::colour("Check Fit: touching", [222, 64, 64]),
        prism_doc::Material::colour("Check Fit: tight", [240, 168, 40]),
        prism_doc::Material::colour("Check Fit: in range", [72, 178, 96]),
    ]
}

impl Session {
    /// The open group's parts that are shown, each in its own
    /// coordinates and placed in the world.
    pub(super) fn fit_parts(&self) -> Vec<Part> {
        let asm = self.doc.assembly();
        asm.placed_visible()
            .into_iter()
            .filter(|p| p.path.len() == self.ctx.len() + 1 && p.path.starts_with(&self.ctx))
            .filter_map(|p| {
                Some(Part {
                    id: *p.path.last()?,
                    local: asm.def(p.def)?.model.clone(),
                    world: p.world,
                })
            })
            .collect()
    }

    /// The profile the Fit Helper and Check Fit use: the one shown in
    /// the Tolerance window.
    fn fit_helper_profile(&self) -> (usize, prism_doc::Profile) {
        let all = self.doc.assembly().profiles();
        let k = self.fit_profile.min(all.len().saturating_sub(1));
        (k, all.get(k).cloned().unwrap_or_else(|| all[0].clone()))
    }

    /// What the Fit Helper finds now (worked out once per change).
    pub(super) fn fit_findings(&self) -> Vec<Finding> {
        let parts = self.fit_parts();
        let (k, profile) = self.fit_helper_profile();
        let key: FitKey = (
            self.doc.revision(),
            self.groups.iter().copied().collect(),
            parts.iter().map(|p| p.id).collect(),
            k,
        );
        if let Some((have, found)) = self.fit_cache.borrow().as_ref()
            && *have == key
        {
            return found.clone();
        }
        let only = (!self.groups.is_empty()).then_some(&self.groups);
        let found = find(
            &parts,
            profile.clearance,
            profile.tool,
            only,
            &self.doc.assembly().tol(),
        );
        *self.fit_cache.borrow_mut() = Some((key, found.clone()));
        found
    }

    /// Whether finding `f`'s fix is already made.
    fn fit_fixed(&self, f: &Finding) -> bool {
        let asm = self.doc.assembly();
        match f.kind {
            Kind::SharpCorners => asm.fit(f.part).is_some_and(|x| x.kind == FitKind::DogBone),
            _ => asm.find_instance(f.part).is_some_and(|(_, inst)| {
                !f.faces.is_empty() && f.faces.iter().all(|x| asm.face_fit(inst.def, *x).is_some())
            }),
        }
    }

    fn fit_name(&self, i: InstanceId) -> String {
        self.doc
            .assembly()
            .name_of(i)
            .filter(|n| !n.is_empty())
            .unwrap_or("a part")
            .to_owned()
    }

    /// What the Fit Helper window shows.
    pub fn fit_helper_panel(&self) -> FitHelperPanel {
        let (_, profile) = self.fit_helper_profile();
        let n = self.fit_parts().len();
        let scope = if self.groups.is_empty() {
            format!("{n} parts, for {}", profile.name)
        } else {
            format!(
                "The {} selected, against the other parts, for {}",
                self.groups.len(),
                profile.name
            )
        };
        let rows = self
            .fit_findings()
            .iter()
            .map(|f| {
                let who = match f.other {
                    Some(o) => format!("{} and {}", self.fit_name(f.part), self.fit_name(o)),
                    None => self.fit_name(f.part),
                };
                let what = match f.kind {
                    Kind::Overlap => "they share a volume".to_owned(),
                    Kind::PegInHole | Kind::TabInSlot | Kind::Touching | Kind::TooTight => {
                        if f.value <= self.doc.assembly().tol().dist {
                            "no gap".to_owned()
                        } else {
                            format!("{} gap", self.number.show(f.value))
                        }
                    }
                    Kind::HoleUnderBit => format!(
                        "{} across, the bit {}",
                        self.number.show(f.value),
                        self.number.show(profile.tool)
                    ),
                    Kind::SharpCorners => format!("{} along blue", f.value as usize),
                };
                let fixed = self.fit_fixed(f);
                let needs = match f.kind {
                    Kind::PegInHole | Kind::TabInSlot => f.value < profile.clearance,
                    Kind::Touching | Kind::TooTight | Kind::SharpCorners => true,
                    Kind::Overlap | Kind::HoleUnderBit => false,
                };
                let fix = match f.kind {
                    _ if fixed || !needs => None,
                    Kind::PegInHole => Some("Clearance on the hole"),
                    Kind::TabInSlot => Some("Clearance on the slot"),
                    Kind::Touching | Kind::TooTight => Some("Clearance on this side"),
                    Kind::SharpCorners => Some("Dog-bone"),
                    Kind::Overlap | Kind::HoleUnderBit => None,
                };
                let done = if fixed { ". Fixed" } else { "" };
                FitHelperRow {
                    label: f.kind.label(),
                    detail: format!("{who}: {what}{done}"),
                    fix,
                }
            })
            .collect();
        FitHelperPanel { scope, rows }
    }

    /// A change from the window, as an input (recorded).
    pub fn fit_helper_input(&mut self, op: FitHelperOp) {
        let t = self.time;
        self.handle(&super::Event {
            t,
            input: super::Input::FitHelper { op },
        });
    }

    pub(super) fn fit_helper_set(&mut self, op: FitHelperOp) {
        let found = self.fit_findings();
        match op {
            FitHelperOp::Select(k) => {
                let Some(f) = found.get(k) else { return };
                let parts: BTreeSet<InstanceId> = std::iter::once(f.part).chain(f.other).collect();
                self.set_selection(Default::default());
                self.set_groups(parts);
            }
            FitHelperOp::Fix(k) => {
                let Some(f) = found.get(k) else { return };
                let (profile, _) = self.fit_helper_profile();
                let asm = self.doc.assembly();
                let c = match f.kind {
                    Kind::SharpCorners => Command::SetFit {
                        instances: [f.part].into(),
                        fit: Some(Fit {
                            kind: FitKind::DogBone,
                            profile,
                        }),
                    },
                    Kind::PegInHole | Kind::TabInSlot | Kind::Touching | Kind::TooTight => {
                        let Some((_, inst)) = asm.find_instance(f.part) else {
                            return;
                        };
                        Command::SetFaceFit {
                            def: inst.def,
                            faces: f.faces.clone(),
                            fit: Some(Fit {
                                kind: FitKind::Clearance,
                                profile,
                            }),
                        }
                    }
                    Kind::Overlap | Kind::HoleUnderBit => return,
                };
                self.run(c);
            }
        }
    }

    /// Whether Check Fit colours the faces.
    pub fn check_fit_on(&self) -> bool {
        self.check_fit
    }

    pub(super) fn set_check_fit(&mut self, on: bool) {
        if self.check_fit != on {
            self.check_fit = on;
            self.model_changed();
            self.refresh();
        }
    }

    /// The document with Check Fit's colours painted on every shown
    /// part's faces within reach of another part.
    pub(super) fn check_fit_copy(&self, asm: &prism_doc::Assembly) -> prism_doc::Assembly {
        let (_, profile) = self.fit_helper_profile();
        let bands = face_bands(&self.fit_parts(), profile.clearance, &asm.tol());
        let colours: BTreeMap<_, usize> = bands
            .into_iter()
            .map(|(k, b)| {
                (
                    k,
                    match b {
                        Band::Touching => 0,
                        Band::Tight => 1,
                        Band::InRange => 2,
                    },
                )
            })
            .collect();
        asm.painted_copy(&colours, &band_materials())
    }
}
