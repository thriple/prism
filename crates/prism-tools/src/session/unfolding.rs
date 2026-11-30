//! Lay Flat and Unfold (Shapes & Placement part 8): click a face of a
//! group. Lay Flat turns the group so that face lies on the ground, face
//! down, for printing or cutting. Unfold lays the group's flat faces out
//! in that face's plane, as a sheet with its folds, in a new group beside
//! it on the ground; the part itself is left as it is.

use prism_doc::{Change, Command, InstanceId};
use prism_math::{DAffine3, DQuat, DVec2, DVec3};
use prism_view::View;
use prism_view::pick::Hit;

use super::Session;
use super::groups::Owner;

pub const LAYFLAT_TOOL: &str = "tool.layflat";
pub const UNFOLD_TOOL: &str = "tool.unfold";
pub const LAYFLAT_PICK: &str =
    "Click a flat face of a group: the group turns so that face lies on the ground";
pub const UNFOLD_PICK: &str =
    "Click a flat face of a group: its faces are laid out flat from that one, beside it";
pub const GROUP_ONLY: &str =
    "Lay Flat and Unfold work on groups and components: make the part one first";

impl Session {
    /// The group under the pointer and the flat face hit, in the world:
    /// a point on it and its outward normal.
    fn flat_face_at(
        &self,
        s: DVec2,
        view: &View,
    ) -> Option<(Option<InstanceId>, DVec3, DVec3, Hit)> {
        let (o, d) = view.ray(s);
        let (f, t) = self.scene.ray_face(o, d)?;
        let n = self.scene.face(f)?.flat_normal()?;
        let hit = Hit::Face(f);
        let inst = match self.owner(hit) {
            Some(Owner::Child(i)) => Some(i),
            _ => None,
        };
        Some((inst, o + d * t, n, hit))
    }

    pub(super) fn unfold_hover(&mut self, s: DVec2, view: &View) {
        let h = self
            .flat_face_at(s, view)
            .map(|(_, p, _, hit)| prism_view::Picked { hit, point: p });
        self.set_hover_pick(h);
    }

    pub(super) fn unfold_press(&mut self, s: DVec2) {
        let view = self.view();
        let Some((inst, p, n, _)) = self.flat_face_at(s, &view) else {
            return;
        };
        let Some(inst) = inst else {
            self.notice = Some(GROUP_ONLY);
            self.overlay_dirty = true;
            self.dirty = true;
            return;
        };
        if self.doc.assembly().is_locked(inst) {
            self.notice = Some(super::clip::LOCKED);
            return;
        }
        self.cancel();
        if self.tool == LAYFLAT_TOOL {
            self.lay_flat(inst, p, n);
        } else {
            self.unfold_group(inst, p);
        }
        self.overlay_dirty = true;
        self.dirty = true;
    }

    /// Turn `inst` about `p` so the face there (normal `n`) looks down,
    /// then down onto the ground. One undo step.
    fn lay_flat(&mut self, inst: InstanceId, p: DVec3, n: DVec3) {
        let down = -DVec3::Z;
        let axis = n.cross(down);
        let (axis, angle) = match axis.try_normalize() {
            Some(a) => (a, n.dot(down).clamp(-1.0, 1.0).acos()),
            None if n.dot(down) > 0.0 => (DVec3::X, 0.0),
            None => (DVec3::X, std::f64::consts::PI),
        };
        let instances: std::collections::BTreeSet<InstanceId> = [inst].into();
        let mut commands = Vec::new();
        if angle.abs() > 1e-12 {
            commands.push(Command::Place {
                instances: instances.clone(),
                change: Change::Rotate {
                    centre: p,
                    axis,
                    angle,
                },
            });
        }
        if p.z.abs() > 0.0 {
            commands.push(Command::Place {
                instances,
                change: Change::Translate {
                    by: DVec3::new(0.0, 0.0, -p.z),
                },
            });
        }
        self.notice = None;
        match commands.len() {
            0 => self.notice = Some("Already lying on that face"),
            1 => {
                self.run(commands.remove(0));
            }
            _ => {
                self.run(Command::Batch { commands });
            }
        }
    }

    /// Lay `inst`'s flat faces out from the face at `p`, as a new group on
    /// the ground beside it, outside up.
    fn unfold_group(&mut self, inst: InstanceId, p: DVec3) {
        let asm = self.doc.assembly();
        let path = self.path_of(inst);
        let (Some(def), Some(to_world)) = (asm.context_def(&path), asm.world_of(&path)) else {
            return;
        };
        let Some(model) = asm.def(def).map(|d| d.model.clone()) else {
            return;
        };
        let local = to_world.inverse().transform_point3(p);
        let Some(root) = prism_ops::face_at(&model, local) else {
            self.notice = Some(prism_ops::unfold::NO_FACE);
            return;
        };
        let u = match prism_ops::unfold::unfold(&model, root) {
            Ok(u) => u,
            Err(why) => {
                self.notice = Some(why);
                return;
            }
        };
        let Some(n) = model.face(root).and_then(|f| f.plane()).map(|pl| pl.normal) else {
            return;
        };
        // In the world, turned so its outside looks up.
        let n = to_world.transform_vector3(n).normalize();
        let turn = match n.cross(DVec3::Z).try_normalize() {
            Some(a) => DQuat::from_axis_angle(a, n.dot(DVec3::Z).clamp(-1.0, 1.0).acos()),
            None if n.z > 0.0 => DQuat::IDENTITY,
            None => DQuat::from_axis_angle(DVec3::X, std::f64::consts::PI),
        };
        let mut sheet = u.sheet;
        prism_ops::transform::affine(&mut sheet, &(DAffine3::from_quat(turn) * to_world));
        let (Some((lo, hi)), Some((glo, ghi))) = (sheet.bbox(), model_box(&model, &to_world))
        else {
            return;
        };
        // Beside the part, on the ground.
        let gap = (ghi - glo).max_element().max(hi.x - lo.x) * 0.1;
        let at = DVec3::new(ghi.x + gap, glo.y, 0.0);
        prism_ops::transform::affine(&mut sheet, &DAffine3::from_translation(-lo));
        self.notice = u.overlaps.then_some(prism_ops::unfold::OVERLAP);
        let before = self.groups_in_open();
        if self.run(Command::AddGroup {
            model: sheet,
            name: "Unfolded".into(),
            at: DAffine3::from_translation(at),
        }) {
            let after = self.groups_in_open();
            self.set_groups(after.difference(&before).copied().collect());
        }
    }

    pub(super) fn unfold_hint(&self) -> &'static str {
        if self.tool == LAYFLAT_TOOL {
            LAYFLAT_PICK
        } else {
            UNFOLD_PICK
        }
    }
}

/// The box round `model` placed by `to_world`.
fn model_box(model: &prism_topo::Model, to_world: &DAffine3) -> Option<(DVec3, DVec3)> {
    let (lo, hi) = model.bbox()?;
    Some(
        (0..8).fold((DVec3::INFINITY, DVec3::NEG_INFINITY), |(a, b), i| {
            let p = to_world.transform_point3(DVec3::new(
                if i & 1 == 0 { lo.x } else { hi.x },
                if i & 2 == 0 { lo.y } else { hi.y },
                if i & 4 == 0 { lo.z } else { hi.z },
            ));
            (a.min(p), b.max(p))
        }),
    )
}
