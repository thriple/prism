//! Bend, Twist and Taper on whole groups (Shapes & Placement part 7c): each
//! selected group is deformed about its own upright axis over its whole
//! height, as a live feature the Inspector can change afterwards. The tool
//! with its handle (7d) and MCP (7e) build on this.

use prism_doc::Command;
use prism_ops::deform::DeformKind;

use super::Session;

pub const DEFORM_FIRST: &str = "Select the group to bend, twist or taper first";
pub const DEFORM_NOTHING: &str = "That group has no geometry of its own to bend, twist or taper";

impl Session {
    /// Bend, twist or taper every selected group by `amount` (radians for a
    /// bend or twist, a scale for a taper). Nothing changes, and the reason
    /// is shown, if any group cannot take it.
    pub fn deform_selected(&mut self, kind: DeformKind, amount: f64) -> bool {
        let ids: Vec<_> = self.groups.iter().copied().collect();
        if ids.is_empty() {
            self.notice = Some(DEFORM_FIRST);
            return false;
        }
        let mut commands = Vec::new();
        for id in ids {
            let asm = self.doc.assembly();
            let Some(def) = asm.context_def(&self.path_of(id)) else {
                continue;
            };
            let Some(spec) = asm.upright_deform(def, kind, amount) else {
                self.notice = Some(DEFORM_NOTHING);
                return false;
            };
            let model = &asm
                .def(def)
                .map_or_else(prism_topo::Model::new, |d| d.model.clone());
            if let Some(why) = spec
                .check()
                .or_else(|| prism_ops::deform::refusal(model, &spec))
            {
                self.notice = Some(why);
                return false;
            }
            commands.push(Command::AddDeform { instance: id, spec });
        }
        let command = match commands.len() {
            0 => return false,
            1 => commands.remove(0),
            _ => Command::Batch { commands },
        };
        self.cancel();
        self.notice = None;
        self.run(command)
    }
}

// ---------- the tool (Shapes & Placement part 7d) ----------

use prism_doc::{DefId, InstanceId};
use prism_math::{DAffine3, DVec2, DVec3};
use prism_ops::deform::Deform;
use prism_view::View;
use prism_view::overlay::{Line, Mark, Overlay, Shape};

pub const DEFORM_TOOL: &str = "tool.deform";
pub const DEFORM_PICK: &str = "Click a group to bend, twist or taper it";

/// A deform being set on the selected group: which group, which of its
/// deforms (None: a new one), the deform in the group's own coordinates,
/// and where the group is.
#[derive(Clone, Debug)]
pub struct DeformTarget {
    inst: InstanceId,
    def: DefId,
    index: Option<usize>,
    spec: Deform,
    to_world: DAffine3,
    /// How far from the axis the twist and taper handle sits.
    reach: f64,
}

/// What the Bend / Twist / Taper window shows.
#[derive(Clone, Debug, PartialEq)]
pub struct DeformPanel {
    pub kind: DeformKind,
    /// The amount as the measurement box takes it, if a group is chosen.
    pub amount: Option<String>,
    pub how: &'static str,
}

impl Session {
    /// The selected group's deform of the tool's kind: its last deform of
    /// that kind if it is the group's last feature, else a new one about
    /// the group's upright axis.
    pub(super) fn deform_target(&self) -> Option<DeformTarget> {
        if self.tool != DEFORM_TOOL {
            return None;
        }
        let [inst] = self.groups.iter().copied().collect::<Vec<_>>()[..] else {
            return None;
        };
        let asm = self.doc.assembly();
        let path = self.path_of(inst);
        let def = asm.context_def(&path)?;
        let to_world = asm.world_of(&path)?;
        let d = asm.def(def)?;
        let last = d.stack.as_ref().and_then(|s| {
            let k = s.features.len().checked_sub(1)?;
            match &s.features[k] {
                prism_doc::Feature::Deform { spec, .. } if spec.kind == self.deform_kind => {
                    Some((k, *spec))
                }
                _ => None,
            }
        });
        let (index, spec) = match last {
            Some((k, s)) => (Some(k), s),
            None => {
                let identity = if self.deform_kind == DeformKind::Taper {
                    1.0
                } else {
                    0.0
                };
                (None, asm.upright_deform(def, self.deform_kind, identity)?)
            }
        };
        let (lo, hi) = d.model.bbox()?;
        let reach = ((hi - lo).truncate().max_element() * 0.5).max(1e-6);
        Some(DeformTarget {
            inst,
            def,
            index,
            spec,
            to_world,
            reach,
        })
    }

    /// The handle's place on the group (in the world): the top of the
    /// axis as deformed, out from it for a twist or taper.
    fn deform_handle(t: &DeformTarget) -> DVec3 {
        let s = &t.spec;
        let top = s.origin + s.axis.normalize() * s.high;
        let at = match s.kind {
            DeformKind::Bend => top,
            _ => top + s.dir.normalize() * t.reach,
        };
        t.to_world.transform_point3(s.map(at))
    }

    /// The amount the pointer at `s` asks for, dragging `t`'s handle.
    fn deform_amount(&self, t: &DeformTarget, s: DVec2, view: &View) -> Option<f64> {
        let sp = &t.spec;
        let (axis, dir) = (sp.axis.normalize(), sp.dir.normalize());
        let w = |p: DVec3| t.to_world.transform_point3(p);
        let wv = |v: DVec3| t.to_world.transform_vector3(v).normalize();
        let local = |p: DVec3| t.to_world.inverse().transform_point3(p);
        match sp.kind {
            DeformKind::Bend => {
                // The chord from the base to the bent top leans half the
                // bend's angle from the axis.
                let q = super::edit::plane_point(view, s, w(sp.origin), wv(axis.cross(dir)))?;
                let r = local(q) - sp.origin;
                let (h, x) = (r.dot(axis) - sp.low, r.dot(dir));
                let a = 2.0 * x.atan2(h);
                Some(a.clamp(-std::f64::consts::PI * 1.9, std::f64::consts::PI * 1.9))
            }
            DeformKind::Twist | DeformKind::Taper => {
                let c = sp.origin + axis * sp.high;
                let q = super::edit::plane_point(view, s, w(c), wv(axis))?;
                let r = local(q) - c;
                let r = r - axis * r.dot(axis);
                if sp.kind == DeformKind::Twist {
                    Some(r.dot(axis.cross(dir)).atan2(r.dot(dir)))
                } else {
                    Some((r.length() / t.reach).max(0.01))
                }
            }
        }
    }

    /// The command that sets `t` to `amount`.
    fn deform_command(t: &DeformTarget, amount: f64) -> Command {
        let spec = Deform { amount, ..t.spec };
        match t.index {
            Some(index) => Command::SetDeform {
                def: t.def,
                index,
                spec,
            },
            None => Command::AddDeform {
                instance: t.inst,
                spec,
            },
        }
    }

    /// Hover with the tool: a dragged handle sets the amount, shown on the
    /// group as it would be.
    pub(super) fn deform_hover(&mut self, s: DVec2, view: &View) {
        let Some(t) = self.deform_drag.clone() else {
            return;
        };
        if let Some(a) = self.deform_amount(&t, s, view)
            && (a - self.deform_amount_now).abs() > 1e-6
        {
            self.deform_amount_now = a;
            let c = Self::deform_command(&t, a);
            let scene = self.preview_of(&c);
            self.set_preview_scene(Some(scene));
        }
        self.overlay_dirty = true;
        self.dirty = true;
    }

    /// A press: on the handle, starts dragging it; on a group, selects it.
    pub(super) fn deform_press(&mut self, s: DVec2) {
        let view = self.view();
        if let Some(t) = self.deform_target() {
            let grab = super::features::GRAB * self.settings.aperture;
            let near = view
                .to_screen(Self::deform_handle(&t))
                .is_some_and(|(q, _)| q.distance(s) < grab);
            if near {
                if self.locked_selected() {
                    return;
                }
                self.deform_amount_now = t.spec.amount;
                self.deform_drag = Some(t);
                self.overlay_dirty = true;
                return;
            }
        }
        let (o, d) = view.ray(s);
        let hit = self
            .scene
            .ray_face(o, d)
            .and_then(|(f, _)| self.owner(prism_view::pick::Hit::Face(f)));
        match hit {
            Some(super::groups::Owner::Child(i)) => {
                self.set_groups([i].into());
                self.set_selection(prism_ops::Selection::default());
            }
            _ => self.notice = Some(DEFORM_PICK),
        }
        self.overlay_dirty = true;
        self.dirty = true;
    }

    /// The button let go: the dragged amount is set, in one undo step.
    pub(super) fn deform_release(&mut self) -> bool {
        let Some(t) = self.deform_drag.take() else {
            return false;
        };
        self.set_preview_scene(None);
        let a = self.deform_amount_now;
        if (a - t.spec.amount).abs() > 1e-9 {
            self.deform_set(&t, a);
        }
        self.overlay_dirty = true;
        self.dirty = true;
        true
    }

    /// Set `t` to `amount`, or say why not.
    fn deform_set(&mut self, t: &DeformTarget, amount: f64) {
        let spec = Deform { amount, ..t.spec };
        if let Some(why) = spec.check() {
            self.notice = Some(why);
            return;
        }
        if t.index.is_none() {
            let asm = self.doc.assembly();
            if let Some(why) = asm
                .def(t.def)
                .and_then(|d| prism_ops::deform::refusal(&d.model, &spec))
            {
                self.notice = Some(why);
                return;
            }
        }
        self.notice = None;
        if !self.run(Self::deform_command(t, amount)) && t.index.is_some() {
            self.notice = Some(prism_ops::deform::FAILED);
        }
    }

    /// Esc while dragging: the group stays as it was.
    pub(super) fn deform_cancel(&mut self) {
        if self.deform_drag.take().is_some() {
            self.set_preview_scene(None);
            self.overlay_dirty = true;
        }
    }

    /// A typed amount (Enter): degrees for a bend or twist, a scale (or a
    /// percentage) for a taper. True if the tool took it.
    pub(super) fn deform_enter(&mut self, text: &str) -> bool {
        let Some(t) = self.deform_target().filter(|_| !text.trim().is_empty()) else {
            return false;
        };
        let raw = text.trim();
        let pct = raw.ends_with('%');
        let Ok(v) = raw.trim_end_matches(['%', '°']).trim().parse::<f64>() else {
            return true;
        };
        let amount = match t.spec.kind {
            DeformKind::Taper if pct => v / 100.0,
            DeformKind::Taper => v,
            _ => v.to_radians(),
        };
        self.deform_set(&t, amount);
        true
    }

    /// The tool's kind, from the window.
    pub(super) fn deform_kind_set(&mut self, kind: DeformKind) {
        self.deform_cancel();
        self.deform_kind = kind;
        self.overlay_dirty = true;
        self.dirty = true;
    }

    /// A change from the window, as an input (recorded).
    pub fn deform_input(&mut self, kind: DeformKind) {
        let t = self.time;
        self.handle(&super::Event {
            t,
            input: super::Input::Deform { kind },
        });
    }

    pub fn deform_panel(&self) -> Option<DeformPanel> {
        (self.tool == DEFORM_TOOL).then(|| DeformPanel {
            kind: self.deform_kind,
            amount: self.deform_target().map(|t| {
                let a = if self.deform_drag.is_some() {
                    self.deform_amount_now
                } else {
                    t.spec.amount
                };
                match t.spec.kind {
                    DeformKind::Taper => format!("{:.3}", a),
                    _ => format!("{:.2}°", a.to_degrees()),
                }
            }),
            how: self.deform_hint(),
        })
    }

    pub(super) fn deform_hint(&self) -> &'static str {
        if self.deform_drag.is_some() {
            return "Drag to set the amount · let go to set it · Esc keeps it as it was";
        }
        if self.deform_target().is_none() {
            return DEFORM_PICK;
        }
        match self.deform_kind {
            DeformKind::Bend => {
                "Drag the handle at the top to bend · or type an angle and press Enter"
            }
            DeformKind::Twist => {
                "Drag the handle round the axis to twist · or type an angle and press Enter"
            }
            DeformKind::Taper => {
                "Drag the handle in or out to taper · or type a scale (0.5 or 50%) and press Enter"
            }
        }
    }

    /// The axis on the group, as deformed, and the handle.
    pub(super) fn deform_overlay(&self, o: &mut Overlay) {
        let Some(t) = self.deform_target() else {
            return;
        };
        let fb = &self.style.feedback;
        let mut spec = t.spec;
        if self.deform_drag.is_some() {
            spec.amount = self.deform_amount_now;
        }
        let shown = DeformTarget { spec, ..t.clone() };
        let axis = spec.axis.normalize();
        let pts: Vec<DVec3> = (0..=24)
            .map(|k| {
                let h = spec.low + (spec.high - spec.low) * f64::from(k) / 24.0;
                t.to_world
                    .transform_point3(spec.map(spec.origin + axis * h))
            })
            .collect();
        for w in pts.windows(2) {
            o.lines.push(Line {
                a: w[0],
                b: w[1],
                color: fb.guide,
                width: fb.target_width,
                dash: [6.0, 4.0],
            });
        }
        let h = Self::deform_handle(&shown);
        if spec.kind != DeformKind::Bend
            && let Some(top) = pts.last()
        {
            o.lines.push(Line {
                a: *top,
                b: h,
                color: fb.guide,
                width: fb.target_width,
                dash: [0.0, 0.0],
            });
        }
        let color = if self.deform_drag.is_some() {
            self.style.hover
        } else {
            fb.guide
        };
        o.marks.push(Mark {
            at: h,
            shape: Shape::Square,
            color,
            size: fb.glyph_size,
        });
    }
}

// ---------- for the assistant (part 7e) ----------

impl Session {
    /// Bend, twist or taper groups (for the assistant): those named (in the
    /// open group), else the selected ones, by `amount` (radians for a bend
    /// or twist, a scale for a taper). Err says why not.
    pub fn deform_mcp(
        &mut self,
        kind: DeformKind,
        amount: f64,
        instances: &[u32],
    ) -> Result<(), &'static str> {
        if !instances.is_empty() {
            let asm = self.doc.assembly();
            let here = asm.context_def(&self.ctx).ok_or(DEFORM_FIRST)?;
            let ids: std::collections::BTreeSet<InstanceId> =
                instances.iter().map(|i| InstanceId(*i)).collect();
            let all_here = asm
                .def(here)
                .is_some_and(|d| ids.iter().all(|i| d.instances.contains_key(i)));
            if !all_here {
                return Err(DEFORM_FIRST);
            }
            self.set_groups(ids);
        }
        if self.deform_selected(kind, amount) {
            Ok(())
        } else {
            Err(self.notice.unwrap_or(DEFORM_FIRST))
        }
    }
}
