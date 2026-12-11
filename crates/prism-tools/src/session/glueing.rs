//! Glue in the session (brief 62 part A): a component that can glue,
//! moved with the Move tool or placed from the Components window, lies
//! flat on the face under the cursor and is glued when placed. A sign at
//! the cursor shows beforehand that it will glue; no sign, no glue
//! (DECISIONS #23).
//!
//! - Over a face it may glue to: its red-green plane on the face, its blue
//!   axis along the face's outward normal, keeping its turn about it.
//! - Glued already: it slides in its face's plane (over its own opening
//!   too), as far as the face goes; typed distances and arrow keys work on
//!   that plane.
//! - Anywhere else it moves freely and unglues.

use prism_doc::{Command, DefId, Glue, InstanceId};
use prism_math::predicates::{Inside, point_in_polygon};
use prism_math::{DAffine3, DQuat, DVec2, DVec3};
use prism_topo::FaceId;
use prism_view::View;
use prism_view::overlay::{Badge, BadgeKind, Overlay};

use super::Session;
use super::edit::EditOp;

/// Where what is being moved or placed would glue.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Aim {
    /// Along the face it is glued to.
    Slide(FaceId),
    /// Onto another face, placed at `at` (its definition to the world).
    Onto(FaceId, DAffine3),
}

impl Session {
    /// Edit > Glue Components: whether anything glues (on by default).
    pub fn glue_on(&self) -> bool {
        self.glue_on
    }

    pub fn set_glue_on(&mut self, on: bool) {
        self.glue_on = on;
        if !on {
            self.glue_aim = None;
            self.glue_sign = None;
        }
        self.overlay_dirty = true;
        self.dirty = true;
    }

    /// Where the glue sign is (in the world) while what is being moved or
    /// placed would glue on the next click.
    pub fn glue_sign(&self) -> Option<DVec3> {
        self.glue_aim.and(self.glue_sign)
    }

    /// A component's glue settings, if it glues and Glue Components is on.
    fn glue_of(&self, def: DefId) -> Option<Glue> {
        if !self.glue_on {
            return None;
        }
        self.doc.assembly().def(def).and_then(|d| d.glue)
    }

    /// The one instance being moved, if it can glue: a single selected
    /// component that glues, with no loose geometry, not a copy.
    pub(super) fn gluing(&self) -> Option<(InstanceId, Glue)> {
        if self.groups.len() != 1 || !self.selection.is_empty() || self.ctrl_copy {
            return None;
        }
        let i = *self.groups.iter().next()?;
        let (_, inst) = self.doc.assembly().find_instance(i)?;
        Some((i, self.glue_of(inst.def)?))
    }

    /// Instance `i`'s placement in the world.
    pub(super) fn placement(&self, i: InstanceId) -> Option<DAffine3> {
        let (_, inst) = self.doc.assembly().find_instance(i)?;
        Some(self.to_world * inst.transform)
    }

    /// The face `i` is glued to, if it is glued in the open group.
    fn host(&self, i: InstanceId) -> Option<FaceId> {
        let asm = self.doc.assembly();
        let here = asm.context_def(&self.ctx)?;
        (asm.parent_of(i) == Some(here))
            .then(|| asm.glued_to(i))
            .flatten()
    }

    /// The nearest face of the open group's own geometry under `s` that
    /// faces the eye: its id, the point hit and its normal (None for a
    /// curved face, with the point).
    fn face_under(&self, view: &View, s: DVec2) -> Option<(FaceId, DVec3, Option<DVec3>)> {
        let (o, d) = view.ray(s);
        let m = self.work_model();
        let mut best: Option<(f64, FaceId, DVec3, Option<DVec3>)> = None;
        for (id, f) in m.faces() {
            if f.hidden {
                continue;
            }
            let Some(p) = f.plane() else {
                // A curved face: only to say glue needs a flat one.
                if let Some((t, hit)) = self.scene_hit(id, o, d)
                    && best.as_ref().is_none_or(|b| t < b.0)
                {
                    best = Some((t, id, hit, None));
                }
                continue;
            };
            let dn = d.dot(p.normal);
            if dn >= 0.0 {
                continue;
            }
            let t = (p.origin - o).dot(p.normal) / dn;
            if t <= 0.0 || best.as_ref().is_some_and(|b| t >= b.0) {
                continue;
            }
            let q = o + d * t;
            let frame = p.frame();
            let loops = m.face_loop_points(f);
            let inside = loops.iter().enumerate().all(|(k, l)| {
                let l2: Vec<DVec2> = l.iter().map(|x| frame.to_2d(*x)).collect();
                let at = point_in_polygon(frame.to_2d(q), &l2);
                if k == 0 {
                    at == Inside::Inside
                } else {
                    at == Inside::Outside
                }
            });
            if inside {
                best = Some((t, id, q, Some(p.normal)));
            }
        }
        let (t, id, q, n) = best?;
        // Not behind another group: a face of any other group or component
        // nearer along the ray hides it (the instance being moved does not,
        // nor anything lying in the face's own plane, such as a pane in
        // its own opening).
        let moving = self.gluing().map(|(i, _)| i);
        let near = t - self.scene.tol.dist;
        let hidden = self.scene.faces.iter().any(|f| {
            let Some(k) = self.scene.face_owner.get(&f.id) else {
                return false;
            };
            if matches!(self.owners_get(*k), Some(super::groups::Owner::Child(g)) if Some(g) == moving)
            {
                return false;
            }
            f.hit(o, d).is_some_and(|ft| ft < near)
        });
        (!hidden).then_some((id, q, n))
    }

    /// Where the ray meets curved face `id` as drawn (from the scene).
    fn scene_hit(&self, id: FaceId, o: DVec3, d: DVec3) -> Option<(f64, DVec3)> {
        self.scene
            .faces
            .iter()
            .filter(|f| f.id == id)
            .find_map(|f| f.hit(o, d))
            .map(|t| (t, o + d * t))
    }

    /// Where `s` meets the plane of face `host`, if inside its outer loop
    /// (its holes, the instance's own opening among them, do not count).
    fn on_host(&self, view: &View, s: DVec2, host: FaceId) -> Option<(DVec3, DVec3)> {
        let m = self.work_model();
        let f = m.face(host)?;
        let p = f.plane()?;
        let q = super::edit::plane_point(view, s, p.origin, p.normal)?;
        let frame = p.frame();
        let outer: Vec<DVec2> = m
            .loop_points(f, 0)
            .iter()
            .map(|x| frame.to_2d(*x))
            .collect();
        (point_in_polygon(frame.to_2d(q), &outer) == Inside::Inside).then_some((q, p.normal))
    }

    /// The placement that lays `placement` flat on a face with normal `n`
    /// at `q`: its blue axis turned onto `n` the shortest way (keeping its
    /// turn about it), and the point `grab` of it brought to `q`.
    fn glue_flat(placement: DAffine3, grab: DVec3, q: DVec3, n: DVec3) -> DAffine3 {
        let blue = placement.matrix3.z_axis.normalize_or_zero();
        let turn = if blue.dot(n) < -1.0 + 1e-12 {
            let red = placement.matrix3.x_axis.normalize_or_zero();
            DQuat::from_axis_angle(red, std::f64::consts::PI)
        } else {
            DQuat::from_rotation_arc(blue, n)
        };
        let turned = DAffine3::from_quat(turn);
        let offset = turned.transform_vector3(placement.translation - grab);
        let origin = q + offset;
        let origin = origin - n * n.dot(origin - q);
        DAffine3::from_mat3_translation(turned.matrix3 * placement.matrix3, origin)
    }

    /// Aim for something being moved or placed: glue `glue`, now at
    /// `placement` (its definition to the world), held at `grab`, glued
    /// to `host` if it is. Sets the sign. Returns the aim and, when
    /// sliding, the point under the cursor on the host's plane.
    pub(super) fn aim_at(
        &mut self,
        view: &View,
        s: DVec2,
        glue: Glue,
        placement: DAffine3,
        grab: DVec3,
        host: Option<FaceId>,
    ) -> Option<(Aim, Option<DVec3>)> {
        self.glue_sign = None;
        if let Some(h) = host
            && let Some((q, _)) = self.on_host(view, s, h)
        {
            self.glue_sign = Some(q);
            return Some((Aim::Slide(h), Some(q)));
        }
        let (f, q, n) = self.face_under(view, s)?;
        let Some(n) = n else {
            self.notice = Some(prism_doc::GLUE_CURVED);
            return None;
        };
        if !glue.to.accepts(n, &self.scene.tol) {
            return None;
        }
        self.glue_sign = Some(q);
        if Some(f) == host {
            return Some((Aim::Slide(f), Some(q)));
        }
        Some((Aim::Onto(f, Self::glue_flat(placement, grab, q, n)), None))
    }

    /// Move: the cursor moved while the gluing instance is being moved.
    /// Returns the step it slides by, if it slides.
    pub(super) fn glue_move_hover(
        &mut self,
        view: &View,
        s: DVec2,
        from: DVec3,
    ) -> Option<Option<DVec3>> {
        let (i, glue) = self.gluing()?;
        let placement = self.placement(i)?;
        let host = self.host(i);
        let aim = self.aim_at(view, s, glue, placement, from, host);
        self.glue_aim = aim.map(|(a, _)| a);
        let slide = aim.and_then(|(_, q)| q).map(|q| {
            let Some(Aim::Slide(h)) = self.glue_aim else {
                return q - from;
            };
            let n = self
                .work_model()
                .face(h)
                .and_then(|f| f.plane())
                .map_or(DVec3::ZERO, |p| p.normal);
            let mut d = q - from;
            if let prism_infer::Lock::Axis(a) = self.lock {
                let ax = prism_infer::AXES[a as usize];
                d = ax * d.dot(ax);
            }
            d - n * n.dot(d)
        });
        Some(slide)
    }

    /// The command a move of the gluing instance commits, if it glues or
    /// unglues: onto a face, along its face by `delta`, or off it.
    pub(super) fn glue_command(&self, e: &EditOp) -> Option<Command> {
        let EditOp::Move {
            delta, copy: false, ..
        } = e
        else {
            return None;
        };
        let (i, _) = self.gluing()?;
        let placement = self.placement(i)?;
        let host = self.host(i);
        match self.glue_aim {
            Some(Aim::Onto(f, at)) => Some(Command::Glue {
                instance: i,
                face: Some(f),
                at,
            }),
            Some(Aim::Slide(f)) => {
                let n = self
                    .work_model()
                    .face(f)
                    .and_then(|x| x.plane())
                    .map_or(DVec3::ZERO, |p| p.normal);
                let d = *delta - n * n.dot(*delta);
                Some(Command::Glue {
                    instance: i,
                    face: Some(f),
                    at: DAffine3::from_translation(d) * placement,
                })
            }
            None => host.map(|_| Command::Glue {
                instance: i,
                face: None,
                at: DAffine3::from_translation(*delta) * placement,
            }),
        }
    }

    /// Whether a glue command would cut an opening that does not fit; if
    /// so, says so (the instance stays where it was).
    pub(super) fn glue_refused(&mut self, c: &Command) -> bool {
        let Command::Glue {
            instance,
            face: Some(f),
            at,
        } = c
        else {
            return false;
        };
        let asm = self.doc.assembly();
        let Some(ctx) = asm.context_def(&self.ctx) else {
            return false;
        };
        let local = self.to_world.inverse() * *at;
        if asm.opening_fits(ctx, *instance, *f, &local) {
            return false;
        }
        self.notice = Some(prism_doc::OPENING_OFF);
        self.overlay_dirty = true;
        self.dirty = true;
        true
    }

    /// The Components window's Place: where a new instance of `def` would
    /// glue under the cursor (held at its own origin).
    pub(super) fn glue_place_hover(&mut self, view: &View, s: DVec2, def: DefId, at: DVec3) {
        let glue = self.glue_of(def);
        self.glue_hover(view, s, glue, at);
    }

    /// Where a component that glues as `glue` would land with the cursor
    /// at `at` (a library component is not in the document yet).
    pub(super) fn glue_hover(&mut self, view: &View, s: DVec2, glue: Option<Glue>, at: DVec3) {
        self.glue_aim = None;
        self.glue_sign = None;
        let Some(glue) = glue else {
            return;
        };
        let placement = DAffine3::from_translation(at);
        self.glue_hover_placed(view, s, glue, placement, at);
    }

    /// As [`Self::glue_hover`], for something now at `placement` (its
    /// definition to the world), held at `grab`.
    pub(super) fn glue_hover_placed(
        &mut self,
        view: &View,
        s: DVec2,
        glue: Glue,
        placement: DAffine3,
        grab: DVec3,
    ) {
        self.glue_aim = None;
        self.glue_sign = None;
        if !self.glue_on {
            return;
        }
        self.glue_aim = self
            .aim_at(view, s, glue, placement, grab, None)
            .map(|(a, _)| a);
    }

    /// Place a new instance of `def` glued as aimed: one step. Returns
    /// whether it was placed (false: not aimed, or refused).
    pub(super) fn glue_place(&mut self, def: DefId) -> Option<bool> {
        let Some(Aim::Onto(face, at)) = self.glue_aim else {
            return None;
        };
        let asm = self.doc.assembly();
        let instance = asm.next_instance();
        // The opening must fit: try it on a copy first.
        let fits = {
            let mut probe = asm.clone();
            let ctx = probe.context_def(&self.ctx)?;
            let local = self.to_world.inverse() * at;
            Command::AddInstance { def, at: local }.apply_in(&mut probe, ctx);
            probe.opening_fits(ctx, instance, face, &local)
        };
        if !fits {
            self.notice = Some(prism_doc::OPENING_OFF);
            return Some(false);
        }
        Some(self.run(Command::Batch {
            commands: vec![
                Command::AddInstance { def, at },
                Command::Glue {
                    instance,
                    face: Some(face),
                    at,
                },
            ],
        }))
    }

    /// Unglue: the selected glued instances stay where they are, unglued;
    /// their openings close. One step.
    pub(super) fn unglue_selected(&mut self) {
        let commands: Vec<Command> = self
            .groups
            .iter()
            .filter(|i| self.host(**i).is_some())
            .filter_map(|i| {
                Some(Command::Glue {
                    instance: *i,
                    face: None,
                    at: self.placement(*i)?,
                })
            })
            .collect();
        match commands.len() {
            0 => {}
            1 => {
                self.run(commands.into_iter().next().expect("one"));
            }
            _ => {
                self.run(Command::Batch { commands });
            }
        }
    }

    /// What the right-click menu needs to know about the selection
    /// (menu clean-up, 2026-12-11): which lines apply to it.
    pub fn context_facts(&self) -> super::ContextFacts {
        let asm = self.doc.assembly();
        let mut f = super::ContextFacts::default();
        for i in &self.groups {
            if let Some((_, inst)) = asm.find_instance(*i)
                && asm.def(inst.def).is_some_and(|d| d.is_component())
            {
                f.components += 1;
                f.copies |= asm.uses(inst.def) > 1;
            }
            f.glued |= self.host(*i).is_some();
            f.locked |= asm.is_locked(*i);
        }
        let m = self.work_model();
        let faces = &self.selection.faces;
        f.freeform = faces
            .iter()
            .any(|x| m.face(*x).is_some_and(|x| x.surface.patch().is_some()));
        f.smooth =
            !faces.is_empty() && prism_ops::subd::cage_ok(m, &prism_ops::subd::bodies_of(m, faces));
        f.curves = self
            .selection
            .edges
            .iter()
            .any(|e| m.edge(*e).is_some_and(|e| e.curve.spline().is_some()));
        f
    }

    /// What component `def` glues to (Entity Info, the Components window).
    pub fn component_glue(&self, def: DefId) -> Option<Glue> {
        self.doc.assembly().def(def).and_then(|d| d.glue)
    }

    /// Set what component `def` glues to and whether it cuts an opening.
    pub fn set_component_glue(&mut self, def: DefId, glue: Option<Glue>) -> bool {
        self.cancel();
        self.run(Command::SetGlue { def, glue })
    }

    /// The glue sign: a small badge at the cursor in the accent colour.
    pub(super) fn glue_overlay(&self, o: &mut Overlay) {
        if let Some(at) = self.glue_sign() {
            o.badges.push(Badge {
                at,
                // Up and left of the cursor: the snap labels sit to its
                // right.
                offset: [-20.0, -20.0],
                kind: BadgeKind::Magnet,
                color: self.style.selected,
            });
        }
    }
}
