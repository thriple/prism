//! Sweep Motion Range (Fit & Mechanisms part 3, brief 63).
//!
//! Select a joint (or one of its parts), then Tools > Mechanisms > Sweep
//! Motion Range. The joint's second part, with what it carries, runs
//! through the joint's range from its zero, a few steps each frame and
//! shown as it goes, Esc to stop (DECISIONS #48). It is checked against
//! everything else in the open group. The island then says where it first
//! collides each way and the smallest gap, with Go To buttons that pose
//! it there (one undo step). Nothing changes until one is clicked.
//!
//! - A Hinge: 1° steps each way to its bounds, or a half turn each way
//!   with no bound (a steering hinge: where its limits should go).
//! - A Slide: each bound that is set, in 100 steps; refused with none.
//! - A Ball: tilted 1° at a time out to its cone (a quarter turn without
//!   one), in 24 directions round its stem.
//! - A Fixed joint does not move: refused.

use std::collections::BTreeSet;
use std::f64::consts::{FRAC_PI_2, PI, TAU};

use prism_doc::{Change, Command, InstanceId, JointId, JointKind};
use prism_math::{DAffine3, DQuat, DVec3};

use super::Session;
use crate::motion::{Body, Leg, Report, Sweep, values};

/// Said while a sweep runs, when it is stopped, and when it is refused.
pub const SWEEPING: &str = "Sweeping the joint's range · Esc stops";
pub const SWEEP_STOPPED: &str = "Sweep stopped. Nothing was changed.";
pub const SWEEP_NO_JOINT: &str = "Select a joint, or one part of a joint, to sweep.";
pub const SWEEP_FIXED: &str = "A Fixed joint does not move, so there is nothing to sweep.";
pub const SWEEP_NO_RANGE: &str = "Drag out the slide's range first: it has no end to sweep to.";

/// How many directions round a Ball's stem are swept.
const BALL_WAYS: usize = 24;
/// Steps swept each frame.
const STEPS_PER_FRAME: usize = 6;

/// A sweep running, piece by piece.
pub(super) struct SweepRun {
    joint: JointId,
    kind: JointKind,
    moving: BTreeSet<InstanceId>,
    sweep: Sweep,
}

/// What the last sweep found, for the island.
#[derive(Clone, Debug)]
pub(super) struct SweepDone {
    joint: JointId,
    kind: JointKind,
    report: Report,
}

/// The island's sweep part: what was found, and the poses to go to.
#[derive(Clone, Debug, PartialEq)]
pub struct SweepIsland {
    /// Still sweeping (Esc stops).
    pub running: bool,
    pub lines: Vec<String>,
    /// Each Go To button's label; its index is what to pass back.
    pub go_to: Vec<String>,
}

/// The joint's motion of its second part to `value` on leg `leg`, in the
/// world, from its zero.
fn motion_at(kind: JointKind, origin: DVec3, axis: DVec3, leg: usize, value: f64) -> DAffine3 {
    let about = |dir: DVec3, angle: f64| {
        DAffine3::from_translation(origin)
            * DAffine3::from_quat(DQuat::from_axis_angle(dir, angle))
            * DAffine3::from_translation(-origin)
    };
    match kind {
        JointKind::Hinge => about(axis, value),
        JointKind::Slide => DAffine3::from_translation(axis * value),
        JointKind::Ball => about(ball_tilt_axis(axis, leg), value),
        JointKind::Fixed => DAffine3::IDENTITY,
    }
}

/// The axis a Ball tilts about on leg `leg`: square to the stem, turned
/// `leg` 24ths of a turn round it.
fn ball_tilt_axis(stem: DVec3, leg: usize) -> DVec3 {
    let (u, w) = prism_infer::plane_frame(stem);
    let h = leg as f64 / BALL_WAYS as f64 * TAU;
    let towards = u * h.cos() + w * h.sin();
    stem.cross(towards).normalize_or(u)
}

/// A rigid motion about a fixed point (or a slide) as a Place change.
fn change_of(kind: JointKind, origin: DVec3, m: &DAffine3) -> Change {
    if kind == JointKind::Slide {
        return Change::Translate { by: m.translation };
    }
    let (axis, angle) = DQuat::from_mat3(&m.matrix3).to_axis_angle();
    Change::Rotate {
        centre: origin,
        axis: axis.normalize_or(DVec3::Z),
        angle,
    }
}

impl Session {
    /// The joint to sweep: the selected one, else the one joint (not
    /// Fixed) of the one selected part.
    fn sweep_target(&self) -> Option<JointId> {
        let asm = self.doc.assembly();
        if let Some(id) = self.joint_sel.filter(|id| asm.joint(*id).is_some()) {
            return Some(id);
        }
        if self.groups.len() != 1 {
            return None;
        }
        let i = *self.groups.iter().next()?;
        let mut found = asm
            .joints()
            .0
            .iter()
            .filter(|(_, j)| (j.a == i || j.b == i) && j.kind != JointKind::Fixed);
        let (id, _) = found.next()?;
        found.next().is_none().then_some(*id)
    }

    /// Tools > Mechanisms > Sweep Motion Range.
    pub(super) fn sweep_start(&mut self) {
        self.cancel();
        self.sweep_done = None;
        let Some(id) = self.sweep_target() else {
            self.notice = Some(SWEEP_NO_JOINT);
            self.dirty = true;
            return;
        };
        let asm = self.doc.assembly();
        let Some(j) = asm.joint(id).copied() else {
            return;
        };
        let legs: Vec<Leg> = match j.kind {
            JointKind::Fixed => {
                self.notice = Some(SWEEP_FIXED);
                self.dirty = true;
                return;
            }
            JointKind::Hinge => [j.max.unwrap_or(PI), j.min.unwrap_or(-PI)]
                .into_iter()
                .map(|end| Leg {
                    values: values(0.0, end, (end.abs().to_degrees().ceil() as usize).max(1)),
                })
                .collect(),
            JointKind::Slide => {
                if j.min.is_none() && j.max.is_none() {
                    self.notice = Some(SWEEP_NO_RANGE);
                    self.dirty = true;
                    return;
                }
                [j.max.unwrap_or(0.0), j.min.unwrap_or(0.0)]
                    .into_iter()
                    .map(|end| Leg {
                        values: values(0.0, end, 100),
                    })
                    .collect()
            }
            JointKind::Ball => {
                let end = j.max.unwrap_or(FRAC_PI_2);
                let n = (end.to_degrees().ceil() as usize).max(1);
                (0..BALL_WAYS)
                    .map(|_| Leg {
                        values: values(0.0, end, n),
                    })
                    .collect()
            }
        };
        // The second part and what it carries moves; everything else in
        // the open group stays.
        let moving = asm.carried(&[j.b].into(), Some(id));
        let def = asm.context_def(&self.ctx).unwrap_or(prism_doc::ROOT);
        let Some(d) = asm.def(def) else { return };
        let body = |i: &InstanceId| {
            let inst = d.instances.get(i)?;
            let mut m = asm.def_flattened(inst.def)?;
            prism_ops::transform::affine(&mut m, &inst.transform);
            Body::of(m)
        };
        let moving_bodies: Vec<Body> = moving.iter().filter_map(body).collect();
        let mut still: Vec<Body> = d
            .instances
            .keys()
            .filter(|i| !moving.contains(i) && !asm.is_hidden(**i))
            .filter_map(body)
            .collect();
        still.extend(Body::of(d.model.clone()));
        let tol = asm.tol().dist;
        self.joint_sel = Some(id);
        self.sweep = Some(SweepRun {
            joint: id,
            kind: j.kind,
            moving,
            sweep: Sweep::new(legs, moving_bodies, still, tol),
        });
        if self.sync_jobs {
            self.sweep_steps(usize::MAX);
        } else {
            self.notice = Some(SWEEPING);
            self.overlay_dirty = true;
            self.dirty = true;
        }
    }

    /// What a value on a leg moves the moving parts by now, in the open
    /// group's coordinates (None if the joint is gone).
    fn sweep_pose(&self, id: JointId, leg: usize, value: f64) -> Option<DAffine3> {
        let asm = self.doc.assembly();
        let j = asm.joint(id)?;
        let now = asm.joint_motion(id)?;
        let world = motion_at(j.kind, j.axis_origin, j.axis_dir, leg, value) * now.inverse();
        Some(self.to_world.inverse() * world * self.to_world)
    }

    /// Up to `n` steps of the running sweep; the last shows the result.
    fn sweep_steps(&mut self, n: usize) {
        let Some(mut run) = self.sweep.take() else {
            return;
        };
        let id = run.joint;
        let pose = |leg: usize, v: f64| self.sweep_pose(id, leg, v).unwrap_or(DAffine3::IDENTITY);
        let mut k = 0;
        while k < n && !run.sweep.done() {
            run.sweep.step(&pose);
            k += 1;
        }
        if !run.sweep.done() {
            // Shown where it has got to.
            if let Some((leg, v)) = run.sweep.at() {
                let c = self.sweep_command(&run.moving, run.joint, leg, v);
                let scene = c.map(|c| self.preview_of(&c));
                self.set_preview_scene(scene);
            }
            self.sweep = Some(run);
            self.dirty = true;
            self.overlay_dirty = true;
            return;
        }
        self.set_preview_scene(None);
        self.notice = None;
        self.sweep_done = Some(SweepDone {
            joint: run.joint,
            kind: run.kind,
            report: run.sweep.report,
        });
        self.overlay_dirty = true;
        self.dirty = true;
        self.refresh();
    }

    /// The Place command that poses the joint at `value` on `leg`.
    fn sweep_command(
        &self,
        moving: &BTreeSet<InstanceId>,
        id: JointId,
        leg: usize,
        value: f64,
    ) -> Option<Command> {
        let asm = self.doc.assembly();
        let j = asm.joint(id)?;
        let now = asm.joint_motion(id)?;
        let m = motion_at(j.kind, j.axis_origin, j.axis_dir, leg, value) * now.inverse();
        Some(Command::Place {
            instances: moving.clone(),
            change: change_of(j.kind, j.axis_origin, &m),
        })
    }

    /// While a sweep runs: a frame's time sweeps the next steps, Esc stops
    /// it and changes nothing, the view can still be moved, and anything
    /// else waits. True if the input was taken.
    pub(super) fn sweep_input(&mut self, input: &super::Input, resp: &mut super::Response) -> bool {
        use super::{Button, Input, Key};
        if self.sweep.is_none() {
            return false;
        }
        match input {
            Input::Time => {
                self.sweep_steps(STEPS_PER_FRAME);
                true
            }
            Input::Key { key: Key::Escape } => {
                self.sweep = None;
                self.set_preview_scene(None);
                self.notice = Some(SWEEP_STOPPED);
                resp.used_escape = true;
                self.overlay_dirty = true;
                self.refresh();
                true
            }
            Input::Move { .. }
            | Input::Wheel { .. }
            | Input::Resize { .. }
            | Input::Held { .. }
            | Input::Press {
                button: Button::Middle,
                ..
            }
            | Input::Release {
                button: Button::Middle,
            } => false,
            _ => true,
        }
    }

    /// Whether a sweep is running (keep drawing frames).
    pub(super) fn sweeping(&self) -> bool {
        self.sweep.is_some()
    }

    /// The Go To poses of the last sweep of `id`: (label, leg, value).
    fn sweep_marks(&self, id: JointId) -> Vec<(String, usize, f64)> {
        let Some(done) = self.sweep_done.as_ref().filter(|d| d.joint == id) else {
            return Vec::new();
        };
        let r = &done.report;
        let mut out = Vec::new();
        match done.kind {
            JointKind::Ball => {
                // The smallest tilt that hits, of every direction.
                let first = r
                    .legs
                    .iter()
                    .enumerate()
                    .filter_map(|(k, l)| l.hit.map(|h| (k, h)))
                    .min_by(|a, b| a.1.total_cmp(&b.1));
                if let Some((k, h)) = first {
                    out.push(("First hit".to_owned(), k, h));
                }
            }
            _ => {
                for (k, l) in r.legs.iter().enumerate() {
                    if let Some(h) = l.hit {
                        let way = if k == 0 { "+" } else { "−" };
                        out.push((format!("Hit {way}"), k, h));
                    }
                }
            }
        }
        if let Some((k, v, _)) = r.closest {
            out.push(("Closest".to_owned(), k, v));
        }
        out
    }

    /// A joint value as text: degrees for a turn, a length for a slide.
    fn sweep_value_text(&self, kind: JointKind, v: f64) -> String {
        match kind {
            JointKind::Slide => self.number.show(v),
            _ => format!("{}°", (v.to_degrees() * 10.0).round() / 10.0),
        }
    }

    /// The island's sweep lines for joint `id`, while it runs or once done.
    pub(super) fn sweep_island(&self, id: JointId) -> Option<SweepIsland> {
        if self.sweep.as_ref().is_some_and(|r| r.joint == id) {
            return Some(SweepIsland {
                running: true,
                lines: vec!["Sweeping… Esc stops".to_owned()],
                go_to: Vec::new(),
            });
        }
        let done = self.sweep_done.as_ref().filter(|d| d.joint == id)?;
        let r = &done.report;
        let mut lines = Vec::new();
        match done.kind {
            JointKind::Ball => {
                let first = r.legs.iter().filter_map(|l| l.hit).reduce(f64::min);
                lines.push(match first {
                    Some(h) => format!("Hits at {} tilt", self.sweep_value_text(done.kind, h)),
                    None => {
                        let end = r.legs.first().map_or(0.0, |l| l.reached);
                        format!(
                            "Clear every way to {}",
                            self.sweep_value_text(done.kind, end)
                        )
                    }
                });
            }
            _ => {
                let verb = if done.kind == JointKind::Slide {
                    "Sliding"
                } else {
                    "Turning"
                };
                for (k, l) in r.legs.iter().enumerate() {
                    let way = if k == 0 { "+" } else { "−" };
                    lines.push(match l.hit {
                        Some(h) => format!(
                            "{verb} {way}: hits at {}",
                            self.sweep_value_text(done.kind, h)
                        ),
                        None => format!(
                            "{verb} {way}: clear to {}",
                            self.sweep_value_text(done.kind, l.reached)
                        ),
                    });
                }
            }
        }
        if let Some((_, v, gap)) = r.closest {
            let at = match done.kind {
                JointKind::Ball => format!("{} tilt", self.sweep_value_text(done.kind, v)),
                _ => self.sweep_value_text(done.kind, v),
            };
            lines.push(if gap <= self.doc.assembly().tol().dist {
                format!("Touches at {at}")
            } else {
                format!("Smallest gap {} at {at}", self.number.show(gap))
            });
        }
        Some(SweepIsland {
            running: false,
            lines,
            go_to: self
                .sweep_marks(id)
                .into_iter()
                .map(|(label, ..)| label)
                .collect(),
        })
    }

    /// Go To button `k` of the island: pose the joint there (one undo
    /// step).
    pub fn sweep_go_to(&mut self, k: usize) {
        let Some(done) = &self.sweep_done else {
            return;
        };
        let id = done.joint;
        let Some((_, leg, v)) = self.sweep_marks(id).into_iter().nth(k) else {
            return;
        };
        let Some(j) = self.doc.assembly().joint(id).copied() else {
            return;
        };
        let moving = self.doc.assembly().carried(&[j.b].into(), Some(id));
        if let Some(c) = self.sweep_command(&moving, id, leg, v) {
            self.run(c);
        }
        self.overlay_dirty = true;
        self.dirty = true;
        self.refresh();
    }
}
