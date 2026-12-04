//! Cut, Copy, Paste and Paste in Place; Lock and Unlock; Intersect Faces
//! With Context (Everyday Commands part 1, brief 33).
//!
//! - A clip is an assembly of its own (`Assembly::clip`), in world
//!   coordinates: the selected loose geometry at its root, and copies of the
//!   selected groups with everything they use. The app keeps it, so every
//!   open document shares it; in the session it is set by events, so a
//!   recorded session replays.
//! - Paste holds the copy at the low corner of its box and moves it with
//!   the inference engine until a click places it; Esc cancels.

use std::collections::BTreeSet;
use std::sync::Arc;

use prism_doc::{Assembly, Command, DefId, InstanceId};
use prism_math::{DAffine3, DVec3};
use prism_ops::Selection;
use prism_view::overlay::{Line, Overlay};

use super::Session;

/// What the status bar says when an edit would change a locked group.
pub const LOCKED: &str = "Locked: Edit > Hide & Lock > Unlock it first";
pub const ISECT_FIRST: &str = "Select the faces or groups to intersect first";
pub const PLACE_INSIDE: &str = "A component cannot be placed inside itself: close it first";

/// The most edges a pasted copy shows while it follows the cursor.
const PREVIEW_EDGES: usize = 4000;

/// A paste in progress: the clip, the point of it held at the cursor, and
/// its edges (drawn where it would go).
#[derive(Clone, Debug)]
pub(super) struct Pasting {
    what: Placing,
    grab: DVec3,
    lines: Vec<(DVec3, DVec3)>,
    /// From where it was copied to where it is now (Smart Guides adjust
    /// the cursor's point).
    delta: Option<DVec3>,
}

/// What follows the cursor: a paste, or a component from the Components
/// window (brief 57 part 1), held at its own axes' origin.
#[derive(Clone, Debug)]
enum Placing {
    Clip(Arc<Assembly>),
    Component(DefId),
    /// A component from the library (brief 62 part C): a clip holding one
    /// instance of it at its own axes. The first click brings it into the
    /// document; later clicks place that copy.
    Library(Arc<Assembly>),
}

impl Session {
    /// The clipboard (the app shares it between documents).
    pub fn clipboard(&self) -> Option<Arc<Assembly>> {
        self.clipboard.clone()
    }

    /// Set the clipboard (another document's copy).
    pub fn set_clipboard(&mut self, clip: Option<Arc<Assembly>>) {
        self.clipboard = clip;
    }

    pub(super) fn pasting(&self) -> bool {
        self.pasting.is_some()
    }

    /// Edit > Copy: the selection and the selected groups. Returns whether
    /// anything was copied.
    pub(super) fn copy(&mut self) -> bool {
        if self.selection.is_empty() && self.groups.is_empty() {
            return false;
        }
        let asm = self.doc.assembly();
        let Some(ctx) = asm.context_def(&self.ctx) else {
            return false;
        };
        // The work model is in world coordinates already.
        let mut work = self.work_model().clone();
        let geo = prism_ops::select::take(&mut work, &self.selection);
        let clip = asm.clip(ctx, &self.to_world, geo, &self.groups);
        if clip.is_empty() {
            return false;
        }
        self.clipboard = Some(Arc::new(clip));
        true
    }

    /// Edit > Cut: copy, then delete, as one step. A locked group is not cut.
    pub(super) fn cut(&mut self) {
        let cut = Command::Cut {
            selection: self.selection.clone(),
            instances: self.groups.clone(),
        };
        if cut.locked_in(self.doc.assembly()) {
            self.notice = Some(LOCKED);
            return;
        }
        if self.copy() {
            self.cancel();
            self.selection = Selection::default();
            self.groups.clear();
            self.run(cut);
        }
    }

    /// Edit > Paste: the copy follows the cursor until a click.
    pub(super) fn paste_start(&mut self) {
        let Some(clip) = self.clipboard.clone() else {
            return;
        };
        self.cancel();
        let flat = clip.flattened();
        if let Some((lo, _)) = flat.bbox() {
            self.follow_cursor(Placing::Clip(clip), &flat, lo);
        }
    }

    /// The Components window's Place: a new instance of `def` follows the
    /// cursor, held at its own axes' origin, until a click drops it; more
    /// clicks drop more, Esc stops. Says why when it cannot.
    pub(super) fn place_start(&mut self, def: DefId) {
        self.cancel();
        let asm = self.doc.assembly();
        if !asm.def(def).is_some_and(|d| d.is_component()) {
            return;
        }
        let inside = asm
            .context_def(&self.ctx)
            .is_some_and(|here| asm.holds(def, here));
        if inside {
            self.notice = Some(PLACE_INSIDE);
            return;
        }
        let Some(flat) = asm.def_flattened(def) else {
            return;
        };
        self.follow_cursor(Placing::Component(def), &flat, DVec3::ZERO);
    }

    /// The Components window's Library: a component from another file
    /// follows the cursor (as [`Session::place_start`]). `clip` is from
    /// `Assembly::component_clip`.
    pub(super) fn library_place_start(&mut self, clip: Arc<Assembly>) {
        self.cancel();
        if clip.top_components().len() != 1 {
            return;
        }
        let flat = clip.flattened();
        self.follow_cursor(Placing::Library(clip), &flat, DVec3::ZERO);
    }

    /// A clip that is one component that glues, and nothing else: its
    /// glue settings and where the clip holds it (a library component, or
    /// a copied glued window; Groups & Components 2).
    fn clip_glue(clip: &Assembly) -> Option<(prism_doc::Glue, DAffine3)> {
        let root = clip.root();
        if root.instances.len() != 1 || root.model.faces().next().is_some() {
            return None;
        }
        if root.model.edges().next().is_some() {
            return None;
        }
        let inst = root.instances.values().next()?;
        let def = clip.def(inst.def)?;
        Some((def.glue?, inst.transform))
    }

    /// Place a clip of one gluing component (see [`Self::clip_glue`]) moved
    /// by `at` (world), glued as aimed: one step that brings it in (or
    /// reuses the copy already here) and places it. Returns the instance
    /// and the definition it became here.
    fn glued_paste(&mut self, clip: &Arc<Assembly>, at: DAffine3) -> Option<(InstanceId, DefId)> {
        let aim = match self.glue_aim {
            Some(super::glueing::Aim::Onto(face, a)) => Some((face, a)),
            _ => None,
        };
        // The instance glued at `a`: the clip moved so its one instance
        // lands there.
        let held = Self::clip_glue(clip).map_or(DAffine3::IDENTITY, |(_, t)| t);
        let placed = aim.map(|(_, a)| a);
        let at = placed.map_or(at, |a| a * held.inverse());
        // Which instance the paste makes, and whether its opening fits:
        // tried on a copy first (the ids come out the same).
        let asm = self.doc.assembly();
        let ctx = asm.context_def(&self.ctx)?;
        let local = self.to_world.inverse() * at;
        let mut probe = asm.clone();
        let before: BTreeSet<InstanceId> = probe.def(ctx)?.instances.keys().copied().collect();
        Command::Paste {
            clip: Box::new((**clip).clone()),
            at: local,
        }
        .apply_in(&mut probe, ctx);
        let made = probe
            .def(ctx)?
            .instances
            .iter()
            .find(|(i, _)| !before.contains(i))
            .map(|(i, x)| (*i, x.def))?;
        let paste = Command::Paste {
            clip: Box::new((**clip).clone()),
            at,
        };
        let command = match aim {
            Some((face, a)) => {
                let local_a = self.to_world.inverse() * a;
                if !probe.opening_fits(ctx, made.0, face, &local_a) {
                    self.notice = Some(prism_doc::OPENING_OFF);
                    return None;
                }
                Command::Batch {
                    commands: vec![
                        paste,
                        Command::Glue {
                            instance: made.0,
                            face: Some(face),
                            at: a,
                        },
                    ],
                }
            }
            None => paste,
        };
        if !self.run(command) {
            return None;
        }
        self.set_groups(BTreeSet::from([made.0]));
        self.set_selection(Selection::default());
        Some(made)
    }

    /// Start something following the cursor, held at `grab`.
    fn follow_cursor(&mut self, what: Placing, flat: &prism_topo::Model, grab: DVec3) {
        let Some((lo, hi)) = flat.bbox() else {
            return;
        };
        let scene = prism_view::Scene::build(flat);
        let lines = scene
            .edges
            .iter()
            .flat_map(|e| {
                let pts: Vec<DVec3> = std::iter::once(e.a)
                    .chain(e.mid.iter().copied())
                    .chain(std::iter::once(e.b))
                    .collect();
                pts.windows(2).map(|w| (w[0], w[1])).collect::<Vec<_>>()
            })
            .take(PREVIEW_EDGES)
            .collect();
        self.pasting = Some(Pasting {
            what,
            grab,
            lines,
            delta: None,
        });
        self.smart_begin_paste(crate::smart::Bounds::new(lo, hi));
        self.overlay_dirty = true;
        self.dirty = true;
        self.refresh();
    }

    /// The click that places a paste.
    pub(super) fn paste_press(&mut self) {
        let Some(to) = self.inference.as_ref().map(|i| i.point) else {
            return;
        };
        let Some(p) = self.pasting.take() else {
            return;
        };
        self.smart_end();
        let d = p.delta.unwrap_or(to - p.grab);
        let at = DAffine3::from_translation(d);
        match &p.what {
            // A copied component that glues, aimed at a face: glued there
            // (Groups & Components 2), or refused and still held.
            Placing::Clip(clip)
                if Self::clip_glue(clip).is_some()
                    && matches!(self.glue_aim, Some(super::glueing::Aim::Onto(..))) =>
            {
                if self.glued_paste(clip, at).is_none() {
                    let notice = self.notice;
                    let flat = clip.flattened();
                    self.follow_cursor(Placing::Clip(clip.clone()), &flat, p.grab);
                    self.notice = notice;
                }
            }
            Placing::Clip(clip) => self.paste_at(clip.clone(), at),
            Placing::Component(def) => {
                let def = *def;
                let before = self.groups_in_open();
                // Glued where it was aimed (brief 62 part A), or refused.
                let placed = match self.glue_place(def) {
                    Some(placed) => placed,
                    None => self.run(Command::AddInstance { def, at }),
                };
                if placed {
                    let after = self.groups_in_open();
                    self.set_groups(after.difference(&before).copied().collect());
                    self.set_selection(Selection::default());
                }
                // Keep placing the same component until Esc.
                self.place_start(def);
            }
            Placing::Library(clip) => match self.glued_paste(clip, at) {
                // From now on it is the copy in the document.
                Some((_, def)) => self.place_start(def),
                // Refused (the opening runs off): keep holding it.
                None => {
                    let notice = self.notice;
                    self.library_place_start(clip.clone());
                    self.notice = notice;
                }
            },
        }
    }

    /// The cursor moved while pasting: where the copy would go.
    pub(super) fn paste_hover(&mut self, view: &prism_view::View, s: prism_math::DVec2) {
        let (Some(p), Some(i)) = (&self.pasting, &self.inference) else {
            return;
        };
        match &p.what {
            Placing::Component(def) => {
                let (def, at) = (*def, i.point);
                self.glue_place_hover(view, s, def, at);
            }
            Placing::Library(clip) | Placing::Clip(clip) => {
                let (at, grab) = (i.point, p.grab);
                match Self::clip_glue(clip) {
                    Some((glue, held)) => {
                        let placement = DAffine3::from_translation(at - grab) * held;
                        self.glue_hover_placed(view, s, glue, placement, at);
                    }
                    None => {
                        self.glue_aim = None;
                        self.glue_sign = None;
                    }
                }
            }
        }
        let (Some(p), Some(i)) = (&self.pasting, &self.inference) else {
            return;
        };
        let raw = i.point - p.grab;
        let d = self.smart_adjust(raw, view);
        if let Some(p) = &mut self.pasting {
            p.delta = Some(d);
        }
    }

    /// Edit > Paste in Place: where it was copied from.
    pub(super) fn paste_in_place(&mut self) {
        if let Some(clip) = self.clipboard.clone() {
            self.cancel();
            self.paste_at(clip, DAffine3::IDENTITY);
        }
    }

    /// Paste and select what was pasted.
    fn paste_at(&mut self, clip: Arc<Assembly>, at: DAffine3) {
        let here = |s: &Session| -> (BTreeSet<InstanceId>, Selection) {
            let m = s.work_model();
            (
                s.groups_in_open(),
                Selection {
                    edges: m.edges().map(|(id, _)| id).collect(),
                    faces: m.faces().map(|(id, _)| id).collect(),
                    ..Default::default()
                },
            )
        };
        let (g0, s0) = here(self);
        if self.run(Command::Paste {
            clip: Box::new((*clip).clone()),
            at,
        }) {
            let (g1, s1) = here(self);
            self.set_groups(g1.difference(&g0).copied().collect());
            self.set_selection(Selection {
                edges: s1.edges.difference(&s0.edges).copied().collect(),
                faces: s1.faces.difference(&s0.faces).copied().collect(),
                ..Default::default()
            });
        }
        self.overlay_dirty = true;
        self.dirty = true;
    }

    pub(super) fn paste_cancel(&mut self) {
        if self.pasting.take().is_some() {
            self.smart_end();
            self.overlay_dirty = true;
            self.dirty = true;
        }
    }

    pub(super) fn paste_hint(&self) -> Option<&'static str> {
        self.pasting.as_ref().map(|p| match p.what {
            Placing::Clip(_) => "Click to place the copy · it snaps like Move · Esc cancels",
            Placing::Component(_) | Placing::Library(_) => {
                "Click to place the component · click again for another · Esc stops"
            }
        })
    }

    /// The copy drawn where a click would put it.
    pub(super) fn paste_overlay(&self, o: &mut Overlay) {
        let (Some(p), Some(i)) = (&self.pasting, &self.inference) else {
            return;
        };
        let d = p.delta.unwrap_or(i.point - p.grab);
        let fb = &self.style.feedback;
        // A component about to glue is drawn lying on the face.
        let glued = match (&p.what, self.glue_aim) {
            (
                Placing::Component(_) | Placing::Library(_),
                Some(super::glueing::Aim::Onto(_, at)),
            ) => Some(at),
            _ => None,
        };
        let put = |x: DVec3| glued.map_or(x + d, |m| m.transform_point3(x));
        for (a, b) in &p.lines {
            o.lines.push(Line {
                a: put(*a),
                b: put(*b),
                color: fb.rubber_band,
                width: self.style.edge_width,
                dash: [0.0, 0.0],
            });
        }
    }

    /// Edit > Lock and Unlock: the selected groups.
    pub(super) fn set_locked(&mut self, locked: bool) {
        let asm = self.doc.assembly();
        let change: BTreeSet<InstanceId> = self
            .groups
            .iter()
            .copied()
            .filter(|g| asm.is_locked(*g) != locked)
            .collect();
        if !change.is_empty() {
            self.cancel();
            self.run(Command::SetLocked {
                instances: change,
                locked,
            });
            self.overlay_dirty = true;
        }
    }

    /// Whether a selected group is locked (an edit tool then does not
    /// start, and says why).
    pub(super) fn locked_selected(&mut self) -> bool {
        let asm = self.doc.assembly();
        let locked = self.groups.iter().any(|g| asm.is_locked(*g));
        if locked {
            self.notice = Some(LOCKED);
        }
        locked
    }

    /// Intersect Faces > With Context: the open group's faces against the
    /// visible geometry outside it.
    pub(super) fn intersect_with_context(&mut self) {
        if self.ctx.is_empty() {
            return;
        }
        let asm = self.doc.assembly();
        let mine = self.ctx.clone();
        // Everything shown, in the world, except the open group itself.
        let mut others = prism_topo::Model::new();
        for p in asm.placed_visible() {
            // The open group and what is in it, and the groups it is in
            // (their own geometry is added below).
            if p.path.starts_with(&mine) || mine.starts_with(&p.path) {
                continue;
            }
            if let Some(d) = asm.def(p.def) {
                let mut m = d.model.clone();
                prism_ops::transform::affine(&mut m, &p.world);
                others.append(&m);
            }
        }
        // The geometry of each definition on the way to the open group
        // (the root's, and each parent's) is outside it too.
        let mut path = Vec::new();
        for i in std::iter::once(None).chain(mine.iter().map(Some)) {
            if let Some(i) = i {
                path.push(*i);
            }
            if path.len() == mine.len() {
                break;
            }
            if let (Some(d), Some(w)) = (
                asm.context_def(&path).and_then(|d| asm.def(d)),
                asm.world_of(&path),
            ) {
                let mut m = d.model.clone();
                prism_ops::transform::affine(&mut m, &w);
                others.append(&m);
            }
        }
        if others.faces().next().is_none() {
            return;
        }
        self.cancel();
        self.run(Command::IntersectWith { others });
        self.refresh();
    }

    /// Intersect Faces > With Selection: the selected loose faces cut
    /// each other, and each selected group's own faces are cut where the
    /// other selected groups and faces cross them (new edges go inside
    /// each group, as SketchUp does). Nothing selected: it says so.
    pub(super) fn intersect_selection(&mut self) {
        let groups: Vec<InstanceId> = self.groups.iter().copied().collect();
        let faces = self.selection.faces.clone();
        if groups.is_empty() && faces.is_empty() {
            self.notice = Some(ISECT_FIRST);
            self.overlay_dirty = true;
            self.dirty = true;
            return;
        }
        if groups.is_empty() {
            self.cancel();
            self.run(Command::IntersectFaces { faces: Some(faces) });
            self.refresh();
            return;
        }
        if self.locked_selected() {
            return;
        }
        let asm = self.doc.assembly();
        // Each selected group's own faces, and the selected loose faces,
        // in the world.
        let placed: Vec<(Vec<InstanceId>, DAffine3, prism_topo::Model)> = groups
            .iter()
            .filter_map(|g| {
                let path = self.path_of(*g);
                let world = asm.world_of(&path)?;
                let mut m = asm.def(asm.context_def(&path)?)?.model.clone();
                prism_ops::transform::affine(&mut m, &world);
                Some((path, world, m))
            })
            .collect();
        let loose = (!faces.is_empty()).then(|| {
            let mut w = self.work_model().clone();
            let mut taken = prism_ops::select::take(
                &mut w,
                &Selection {
                    faces: faces.clone(),
                    ..Default::default()
                },
            );
            prism_ops::transform::affine(&mut taken, &self.to_world);
            taken
        });
        let mut commands = Vec::new();
        for (i, (path, world, _)) in placed.iter().enumerate() {
            let mut others = prism_topo::Model::new();
            for (j, (_, _, m)) in placed.iter().enumerate() {
                if i != j {
                    others.append(m);
                }
            }
            if let Some(l) = &loose {
                others.append(l);
            }
            if others.faces().next().is_none() {
                continue;
            }
            prism_ops::transform::affine(&mut others, &world.inverse());
            commands.push(Command::In {
                context: path.clone(),
                command: Box::new(Command::IntersectWith { others }),
            });
        }
        if loose.is_some() {
            let mut others = prism_topo::Model::new();
            for (_, _, m) in &placed {
                others.append(m);
            }
            commands.push(Command::IntersectFaces { faces: Some(faces) });
            commands.push(Command::IntersectWith { others });
        }
        if commands.is_empty() {
            self.notice = Some(ISECT_FIRST);
            return;
        }
        self.cancel();
        self.run(Command::Batch { commands });
        self.refresh();
    }
}
