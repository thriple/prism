//! The Wheel Designer window (brief 57 part 4): make a wheel from the
//! selected tread, and change the selected wheel's tire and how its tread
//! lies on it. Every change is an input, so a recorded session replays.

use prism_doc::{Command, DefId, InstanceId, Wheel};

use super::Session;

pub const WHEEL_PICK: &str = "Select one group or component drawn flat as a tread, then Make Wheel";

/// One value of a wheel the window shows and changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum WheelField {
    Radius,
    Width,
    RimRadius,
    /// 0 to 100 %.
    Roundness,
    /// 0 (hard) to 100 % (soft).
    Pressure,
    /// The tread's relief, % of its own.
    Height,
    /// Sideways along the cross-section, a length.
    Shift,
    /// Across, % of the crown.
    Stretch,
    /// How many pitches round; 0 as many as fit.
    Pitches,
}

impl WheelField {
    pub const ALL: [WheelField; 9] = [
        WheelField::Radius,
        WheelField::Width,
        WheelField::RimRadius,
        WheelField::Roundness,
        WheelField::Pressure,
        WheelField::Height,
        WheelField::Shift,
        WheelField::Stretch,
        WheelField::Pitches,
    ];

    pub fn label(self) -> &'static str {
        match self {
            WheelField::Radius => "Radius",
            WheelField::Width => "Width",
            WheelField::RimRadius => "Rim radius",
            WheelField::Roundness => "Roundness",
            WheelField::Pressure => "Softness",
            WheelField::Height => "Tread height",
            WheelField::Shift => "Tread shift",
            WheelField::Stretch => "Tread stretch",
            WheelField::Pitches => "Pitches",
        }
    }

    fn is_length(self) -> bool {
        matches!(
            self,
            WheelField::Radius | WheelField::Width | WheelField::RimRadius | WheelField::Shift
        )
    }

    fn get(self, w: &Wheel) -> f64 {
        match self {
            WheelField::Radius => w.tire.radius,
            WheelField::Width => w.tire.width,
            WheelField::RimRadius => w.tire.rim_radius,
            WheelField::Roundness => w.tire.roundness * 100.0,
            WheelField::Pressure => w.tire.pressure * 100.0,
            WheelField::Height => w.fit.height * 100.0,
            WheelField::Shift => w.fit.shift,
            WheelField::Stretch => w.fit.stretch * 100.0,
            WheelField::Pitches => f64::from(w.fit.pitches.unwrap_or(0)),
        }
    }

    /// `w` with this value set to `v` (as the window shows it).
    pub fn set(self, w: &Wheel, v: f64) -> Wheel {
        let mut w = w.clone();
        match self {
            WheelField::Radius => w.tire.radius = v,
            WheelField::Width => w.tire.width = v,
            WheelField::RimRadius => w.tire.rim_radius = v,
            WheelField::Roundness => w.tire.roundness = (v / 100.0).clamp(0.0, 1.0),
            WheelField::Pressure => w.tire.pressure = (v / 100.0).clamp(0.0, 1.0),
            WheelField::Height => w.fit.height = (v / 100.0).max(0.0),
            WheelField::Shift => w.fit.shift = v,
            WheelField::Stretch => w.fit.stretch = (v / 100.0).max(0.01),
            WheelField::Pitches => {
                w.fit.pitches = (v.round() >= 1.0).then(|| v.round().min(10_000.0) as u32);
            }
        }
        w
    }
}

/// A change from the window.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum WheelOp {
    /// A wheel from the selected tread.
    Make,
    /// The selected wheel's value.
    Set(WheelField, f64),
}

/// What the window shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WheelPanel {
    /// The selected wheel's values, as text, when one is selected.
    pub fields: Vec<(WheelField, String)>,
    pub count: u32,
    /// The stretch along, in %.
    pub along: f64,
    pub note: Option<String>,
    /// One group or component (not a wheel) is selected.
    pub can_make: bool,
}

impl Session {
    /// The one selected wheel: its instance and definition.
    fn selected_wheel(&self) -> Option<(InstanceId, DefId)> {
        let asm = self.doc.assembly();
        let [one] = self.groups.iter().copied().collect::<Vec<_>>()[..] else {
            return None;
        };
        let here = asm.context_def(&self.ctx)?;
        let def = asm.def(here)?.instances.get(&one)?.def;
        asm.wheel(def).is_some().then_some((one, def))
    }

    /// The axle of the one wheel selected, alone: a point on it and its
    /// direction, in the world (Rotate turns it about this, brief 57 part
    /// 5).
    pub(super) fn wheel_axle(
        &self,
        selection: &prism_ops::Selection,
    ) -> Option<(prism_math::DVec3, prism_math::DVec3)> {
        if !selection.is_empty() {
            return None;
        }
        let (i, _) = self.selected_wheel()?;
        let mut path = self.ctx.clone();
        path.push(i);
        let w = self.doc.assembly().world_of(&path)?;
        let dir = w.matrix3.x_axis.try_normalize()?;
        Some((w.translation, dir))
    }

    pub fn wheel_panel(&self) -> WheelPanel {
        let asm = self.doc.assembly();
        let mut p = WheelPanel {
            can_make: self.groups.len() == 1 && self.selected_wheel().is_none(),
            ..Default::default()
        };
        if let Some(w) = self.selected_wheel().and_then(|(_, d)| asm.wheel(d)) {
            p.fields = WheelField::ALL
                .iter()
                .map(|f| {
                    let v = f.get(w);
                    let text = match f {
                        _ if f.is_length() => self.number.show(v),
                        WheelField::Pitches if v == 0.0 => format!("Auto ({})", w.built.count),
                        WheelField::Pitches => format!("{v}"),
                        _ => format!("{} %", (v * 10.0).round() / 10.0),
                    };
                    (*f, text)
                })
                .collect();
            p.count = w.built.count;
            p.along = w.built.along * 100.0;
            p.note = w.built.note.clone();
        }
        p
    }

    /// A change from the window, as an input (recorded).
    pub fn wheel_input(&mut self, op: WheelOp) {
        let t = self.time;
        self.handle(&super::Event {
            t,
            input: super::Input::WheelDesigner { op },
        });
    }

    /// A field's text: a length or a number (a % sign is allowed). Text
    /// that is neither changes nothing.
    pub fn wheel_text(&mut self, field: WheelField, text: &str) {
        let t = text.trim().trim_end_matches('%').trim();
        let v = if field.is_length() {
            self.number.length(t)
        } else if field == WheelField::Pitches && t.to_lowercase().starts_with("auto") {
            Some(0.0)
        } else {
            t.parse::<f64>().ok()
        };
        if let Some(v) = v.filter(|v| v.is_finite()) {
            self.wheel_input(WheelOp::Set(field, v));
        }
    }

    pub(super) fn wheel_set(&mut self, op: &WheelOp) {
        match op {
            WheelOp::Make => {
                let [tread] = self.groups.iter().copied().collect::<Vec<_>>()[..] else {
                    self.notice = Some(WHEEL_PICK);
                    return;
                };
                if self.selected_wheel().is_some() {
                    self.notice = Some(WHEEL_PICK);
                    return;
                }
                let before = self.groups_in_open();
                if self.run(Command::MakeWheel { tread }) {
                    let after = self.groups_in_open();
                    self.set_groups(after.difference(&before).copied().collect());
                }
            }
            WheelOp::Set(field, v) => {
                let Some((_, def)) = self.selected_wheel() else {
                    return;
                };
                let asm = self.doc.assembly();
                let Some(w) = asm.wheel(def) else { return };
                let next = field.set(w, *v);
                if next == *w {
                    return;
                }
                if let Some(why) = asm.wheel_refusal(&next) {
                    self.notice = Some(why);
                    return;
                }
                self.run(Command::SetWheel {
                    def,
                    wheel: Box::new(next),
                });
            }
        }
        self.overlay_dirty = true;
        self.dirty = true;
    }
}
