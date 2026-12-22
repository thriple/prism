//! Groups in the session (Groups & Components part 1).
//!
//! - The open group (the root when none is open) is worked on as a model in
//!   world coordinates, with its own ids, so every tool works unchanged.
//!   Commands are put into the group's own coordinates when they run.
//! - Everything else is merged into the scene with ids of its own
//!   ([`Scene::merge`]): a group inside the open one is picked as a whole
//!   and can be selected; geometry outside the open group is drawn faded,
//!   cannot be picked for editing, and a click on it closes the group.
//! - Inference sees all of it, so drawing snaps to other groups too.

use std::collections::BTreeSet;

use prism_doc::{Change, Command, InstanceId, ROOT};
use prism_math::{DAffine3, DVec3};
use prism_ops::Selection;
use prism_topo::Model;
use prism_view::{Hit, Scene};

use super::Session;

/// Who owns something merged into the scene.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Owner {
    /// A group inside the open one (or at the root): picked as a whole.
    Child(InstanceId),
    /// Outside the open group: drawn faded, not editable.
    Outside,
}

/// A scene seen from the open group, and what it was built from.
struct Built {
    scene: Scene,
    owners: Vec<Owner>,
    pieces: Vec<Piece>,
    work: Option<Model>,
    to_world: DAffine3,
    /// Wheels drawn as their game version (Show Game Version).
    game: Vec<prism_view::wheel::GameDraw>,
    /// The segments per turn each object was drawn with, and the boxes
    /// to look at again once the view settles (brief 59 Part C).
    detail: super::detail::Needs,
}

/// A merged piece of the scene, kept for previews.
#[derive(Clone, Debug)]
pub(super) struct Piece {
    scene: Scene,
    owner: u32,
    faded: bool,
}

/// The status bar after Unhide Selected shows something on a hidden tag.
pub const SHOWN_IN_SPITE_OF_TAG: &str =
    "Shown in spite of its tag: the tag stays hidden; Hide hides it again";

/// A hidden object's ghost (owner, 2026-11-09): its edges only, drawn
/// the way hidden lines are. No faces, so it casts no shadow and hides
/// nothing; it is picked by its edges.
fn ghost(mut s: Scene) -> Scene {
    s.faces.clear();
    s.face_index.clear();
    s.mesh = Default::default();
    s.mesh_vertex_ids.clear();
    for e in &mut s.edges {
        e.ghost = true;
        e.normals = [None, None];
        e.faces = [None, None];
        e.curved = [None, None];
    }
    s
}

/// How far the open group's dashed box stands off its contents, as a
/// share of their largest size.
const OPEN_BOX_MARGIN: f64 = 0.05;

/// The material of the nearest painted instance on a path (DECISIONS #35).
fn group_paint(asm: &prism_doc::Assembly, path: &[InstanceId]) -> Option<prism_topo::MaterialId> {
    path.iter().rev().find_map(|i| asm.painted_with(*i))
}

/// The open group's own scene: its group's material on Default faces, and
/// the colours of the document's materials.
fn dress(asm: &prism_doc::Assembly, ctx: &[InstanceId], scene: &mut Scene) {
    scene.set_inherited(group_paint(asm, ctx));
    scene.palette = asm
        .materials()
        .0
        .iter()
        .map(|(id, m)| (*id, prism_view::style::Rgba(m.viewport_srgba())))
        .collect();
    scene.textures = asm
        .materials()
        .0
        .iter()
        .filter_map(|(id, m)| {
            let t = m.texture.as_ref()?;
            let px = asm.images().get(&t.image)?.viewport()?;
            Some((
                *id,
                prism_view::SceneTexture {
                    key: t.image.0.clone(),
                    size: t.size,
                    width: px.width,
                    height: px.height,
                    rgba: px.rgba.clone(),
                    average: prism_view::style::Rgba(px.average),
                    clear: px.clear,
                },
            ))
        })
        .collect();
}

/// A component just made, waiting for its name (brief 50 part 1): what it
/// was made from, to make it again with the name, and the log's length
/// right after it.
pub(super) struct Naming {
    id: InstanceId,
    selection: Selection,
    instances: BTreeSet<InstanceId>,
    log: usize,
}

impl Session {
    /// The open group, as a path of instances from the root (empty at the root).
    pub fn open_path(&self) -> &[InstanceId] {
        &self.ctx
    }

    /// The selected groups (inside the open one).
    pub fn selected_groups(&self) -> &BTreeSet<InstanceId> {
        &self.groups
    }

    /// The model the tools work on: the open group's, in world coordinates.
    pub fn work_model(&self) -> &Model {
        self.work.as_ref().unwrap_or_else(|| self.doc.model())
    }

    /// From the open group's coordinates to the world.
    pub fn open_transform(&self) -> DAffine3 {
        self.to_world
    }

    /// Who owns what a pick hit, if it is not the open group's own.
    pub fn owner(&self, hit: Hit) -> Option<Owner> {
        self.scene
            .owner_of(hit)
            .and_then(|k| self.owners.get(k as usize).copied())
    }

    /// Who owns the scene's owner number `k`.
    pub(super) fn owners_get(&self, k: u32) -> Option<Owner> {
        self.owners.get(k as usize).copied()
    }

    /// The closed, unlocked group or component (in the open one) whose
    /// face is under `s`: what the Eraser takes whole.
    pub(super) fn erase_group_at(
        &self,
        view: &prism_view::View,
        s: prism_math::DVec2,
    ) -> Option<InstanceId> {
        let (o, d) = view.ray(s);
        let (f, _) = self.scene.ray_face(o, d)?;
        match self.owner(Hit::Face(f))? {
            Owner::Child(g) if !self.doc.assembly().is_locked(g) => Some(g),
            _ => None,
        }
    }

    /// Rebuild the scene (and the work model) from the document.
    pub(super) fn build_scene(&mut self) {
        // An open group that no longer exists (after undo) closes.
        while self.doc.assembly().context_def(&self.ctx).is_none() {
            self.ctx.pop();
        }
        // View > Show Compensated: parts with a tolerance modifier as
        // they will be exported. Not while a group is open: what is
        // edited is the drawn geometry.
        // Check Fit: the drawn parts' faces coloured by their gap.
        let asm = if self.check_fit {
            self.check_fit_copy(self.doc.assembly())
        } else if self.view.compensated
            && self.ctx.is_empty()
            && (!self.doc.assembly().fits().is_empty()
                || !self.doc.assembly().face_fits().is_empty())
        {
            self.doc.assembly().compensated().0
        } else {
            self.doc.assembly().clone()
        };
        let b = self.built(&asm);
        let def = asm.context_def(&self.ctx).unwrap_or(ROOT);
        self.groups
            .retain(|g| asm.def(def).is_some_and(|d| d.instances.contains_key(g)));
        self.to_world = b.to_world;
        self.work = b.work;
        self.owners = b.owners;
        self.pieces = b.pieces;
        self.scene = b.scene;
        self.game_draws = b.game;
        (self.detail.used, self.detail.placed) = b.detail;
        self.set_pick_flags();
    }

    /// The document's scene again as a preview (the game draws with it),
    /// for a wheel being dragged to a new shape.
    pub(super) fn preview_built(&mut self) {
        let asm = self.doc.assembly().clone();
        let b = self.built(&asm);
        self.game_draws = b.game;
        self.set_preview_scene(Some(b.scene));
    }

    /// The whole scene of `asm` as the document's would be drawn (a
    /// timelapse frame).
    pub(super) fn scene_of(&self, asm: &prism_doc::Assembly) -> Scene {
        self.built(asm).scene
    }

    /// The scene of an assembly, seen from the open group.
    fn built(&self, asm: &prism_doc::Assembly) -> Built {
        let def = asm.context_def(&self.ctx).unwrap_or(ROOT);
        let to_world = asm.world_of(&self.ctx).unwrap_or(DAffine3::IDENTITY);
        // The work model: the open group's own, placed in the world.
        let work = if self.ctx.is_empty() {
            None
        } else {
            let mut m = asm.def(def).map(|d| d.model.clone()).unwrap_or_default();
            prism_ops::transform::affine(&mut m, &to_world);
            Some(m)
        };
        let placed_all = if self.view.hidden {
            asm.placed()
        } else {
            asm.placed_visible()
        };
        // Each object drawn as finely as its distance needs (brief 59 Part
        // C): the top level, the open group, and each definition placed.
        let own = work.as_ref().unwrap_or(&asm.root().model);
        let mut objects: Vec<(prism_doc::DefId, &Model, DAffine3)> =
            vec![(def, own, DAffine3::IDENTITY)];
        if !self.ctx.is_empty() {
            objects.push((ROOT, &asm.root().model, DAffine3::IDENTITY));
        }
        objects.extend(
            placed_all
                .iter()
                .filter_map(|p| asm.def(p.def).map(|d| (p.def, &d.model, p.world))),
        );
        let (needs, boxes) = self.detail_needs(&objects);
        let mut used = std::collections::BTreeMap::new();
        let mut draw = |d: prism_doc::DefId, m: &Model, guides: bool| {
            let n = self.detail_for(d, needs.get(&d).copied());
            if needs.contains_key(&d) {
                used.insert(d, n);
            }
            prism_geom::with_per_turn(n, || Scene::build_with(m, guides))
        };
        // A definition's own scene, kept between rebuilds while it is the
        // same (the same shared copy, drawn as finely): a wheel's tire and
        // tread pitch took most of every edit's time to draw again (owner,
        // 2026-12-06: two wheels made drawing a box slow).
        let mut cache = self.def_scenes.borrow_mut();
        let mut kept = std::collections::BTreeSet::new();
        let mut cached_used = Vec::new();
        let mut owners = Vec::new();
        let mut pieces = Vec::new();
        if !self.ctx.is_empty() {
            owners.push(Owner::Outside);
            pieces.push(Piece {
                scene: draw(ROOT, &asm.root().model, false),
                owner: 0,
                faded: true,
            });
        }
        // Each definition's scene is built once, in its own coordinates,
        // and placed for each instance (rebuilt only for a stretch).
        let mut local: std::collections::BTreeMap<prism_doc::DefId, Scene> = Default::default();
        // Hidden must be free (PLAN 1.14): hidden instances, and those on
        // hidden tags, are not built, so nothing draws, picks or snaps to
        // them, unless View > Hidden Geometry shows them as ghosts.
        let mut game = Vec::new();
        for placed in placed_all {
            if placed.path == self.ctx {
                continue;
            }
            // Show Game Version: a wheel is drawn as its game tire, and
            // what is inside it is left out (brief 57 part 8).
            // A wheel whose handle is being dragged is drawn the quick way
            // too, at its new shape (brief 57 part 8).
            let dragged =
                |d: prism_doc::DefId| self.wheel_preview.as_ref().is_some_and(|(p, _)| *p == d);
            let as_game =
                |d: prism_doc::DefId| (self.show_game && asm.wheel(d).is_some()) || dragged(d);
            if as_game(placed.def) {
                game.extend(match &self.wheel_preview {
                    Some((p, spec)) if *p == placed.def => {
                        self.quick_game_draw(asm, spec, &placed.world)
                    }
                    _ => self.game_draw(asm, placed.def, &placed.world),
                });
            }
            let in_wheel = (1..placed.path.len())
                .any(|k| asm.context_def(&placed.path[..k]).is_some_and(as_game));
            if in_wheel {
                continue;
            }
            let hidden = placed.path.iter().any(|i| !asm.is_shown(*i));
            let inside = placed.path.len() > self.ctx.len() && placed.path.starts_with(&self.ctx);
            // Other instances of the open component show the edit live.
            let sibling = !self.ctx.is_empty() && placed.def == def;
            let owner = if inside {
                Owner::Child(placed.path[self.ctx.len()])
            } else {
                Owner::Outside
            };
            let k = owners.iter().position(|o| *o == owner).unwrap_or_else(|| {
                owners.push(owner);
                owners.len() - 1
            });
            let Some(d) = asm.def(placed.def) else {
                continue;
            };
            if d.model.face_count() == 0 && d.model.edge_count() == 0 {
                continue;
            }
            let base = local.entry(placed.def).or_insert_with(|| {
                let shared = asm.def_shared(placed.def);
                let n = self.detail_for(placed.def, needs.get(&placed.def).copied());
                kept.insert(placed.def);
                if let (Some(shared), Some((a, cn, sc))) = (shared, cache.get(&placed.def))
                    && std::sync::Arc::ptr_eq(a, shared)
                    && *cn == n
                {
                    if needs.contains_key(&placed.def) {
                        cached_used.push((placed.def, n));
                    }
                    return sc.clone();
                }
                let sc = draw(placed.def, &d.model, false);
                if let Some(shared) = shared {
                    cache.insert(placed.def, (shared.clone(), n, sc.clone()));
                }
                sc
            });
            let mut scene = base.placed(&placed.world).unwrap_or_else(|| {
                let mut m = d.model.clone();
                prism_ops::transform::affine(&mut m, &placed.world);
                draw(placed.def, &m, false)
            });
            scene.set_inherited(group_paint(asm, &placed.path));
            pieces.push(Piece {
                scene: if hidden { ghost(scene) } else { scene },
                owner: k as u32,
                faded: hidden || (!inside && !sibling),
            });
        }
        // What no longer draws is let go (hidden must be free).
        cache.retain(|d, _| kept.contains(d));
        drop(cache);
        let mut scene = draw(
            def,
            work.as_ref().unwrap_or(&asm.root().model),
            self.view.guides,
        );
        drop(draw);
        used.extend(cached_used);
        dress(asm, &self.ctx, &mut scene);
        for p in &pieces {
            scene.merge(p.scene.clone(), p.owner, p.faded);
        }
        if !pieces.is_empty() {
            scene.join_open_edges();
        }
        if !self.view.hidden {
            scene.drop_soft();
        }
        self.section_cut(asm, &mut scene);
        Built {
            scene,
            owners,
            pieces,
            work,
            to_world,
            game,
            detail: (used, boxes),
        }
    }

    /// The scene a command would make, groups and all (previews of moves
    /// that take groups along).
    pub(super) fn preview_of(&self, c: &Command) -> Scene {
        let mut asm = self.doc.assembly().clone();
        let def = asm.context_def(&self.ctx).unwrap_or(ROOT);
        let local = asm
            .def(def)
            .map(|d| c.to_local(&self.to_world.inverse(), &d.model))
            .unwrap_or_else(|| c.clone());
        let before = asm.clone();
        local.apply_in(&mut asm, def);
        // Openings follow in the preview too (brief 62 part A).
        asm.follow_glue(&before);
        self.built(&asm).scene
    }

    /// The open group's scene with everything else merged in.
    pub(super) fn compose(&self, mut own: Scene) -> Scene {
        dress(self.doc.assembly(), &self.ctx, &mut own);
        for p in &self.pieces {
            own.merge(p.scene.clone(), p.owner, p.faded);
        }
        if !self.pieces.is_empty() {
            own.join_open_edges();
        }
        if !self.view.hidden {
            own.drop_soft();
        }
        self.section_cut(self.doc.assembly(), &mut own);
        own
    }

    /// Run a command in the open group, in its own coordinates.
    /// `c` as it is run in the open group: in its own coordinates, with
    /// the model it runs on (the top level's own, with no group open).
    pub(super) fn local_command(&self, c: &Command) -> Option<(Model, Command)> {
        if self.ctx.is_empty() {
            return Some((self.doc.model().clone(), c.clone()));
        }
        let asm = self.doc.assembly();
        let def = asm.context_def(&self.ctx).and_then(|d| asm.def(d))?;
        Some((
            def.model.clone(),
            c.clone().to_local(&self.to_world.inverse(), &def.model),
        ))
    }

    pub(super) fn run_here(&mut self, c: Command) -> bool {
        if self.ctx.is_empty() {
            return self.doc.run(c);
        }
        let asm = self.doc.assembly();
        let Some(def) = asm.context_def(&self.ctx).and_then(|d| asm.def(d)) else {
            return false;
        };
        let local = c.to_local(&self.to_world.inverse(), &def.model);
        let ctx = self.ctx.clone();
        self.doc.run_in(&ctx, local)
    }

    /// Open a group inside the open one (double-click, Enter).
    pub fn open_group(&mut self, id: InstanceId) {
        if self.doc.assembly().is_locked(id) {
            self.notice = Some(super::LOCKED);
            self.overlay_dirty = true;
            self.dirty = true;
            return;
        }
        self.cancel();
        self.ctx.push(id);
        self.groups.clear();
        self.selection = Selection::default();
        self.model_changed();
        self.refresh();
    }

    /// Close the open group, one level (Esc, a click outside). Returns
    /// whether one was open.
    pub(super) fn close_group(&mut self) -> bool {
        let Some(id) = self.ctx.pop() else {
            return false;
        };
        self.cancel();
        self.selection = Selection::default();
        self.groups = [id].into();
        self.model_changed();
        self.refresh();
        true
    }

    /// Every line drawn for the selected groups and components (and the
    /// groups inside them), with whether each is locked: the highlight
    /// draws them all, not only the box round each.
    pub fn group_edges(&self) -> Vec<(prism_topo::EdgeId, bool)> {
        if self.groups.is_empty() || self.timelapse_open() {
            return Vec::new();
        }
        let asm = self.doc.assembly();
        let picked: std::collections::BTreeMap<u32, bool> = self
            .owners
            .iter()
            .enumerate()
            .filter_map(|(k, o)| match o {
                Owner::Child(g) if self.groups.contains(g) => Some((k as u32, asm.is_locked(*g))),
                _ => None,
            })
            .collect();
        self.display_scene()
            .edge_owner
            .iter()
            .filter_map(|(e, k)| picked.get(k).map(|locked| (*e, *locked)))
            .collect()
    }

    /// Set the selected groups.
    pub(super) fn set_groups(&mut self, g: BTreeSet<InstanceId>) {
        if g != self.groups {
            self.groups = g;
            self.highlight_dirty = true;
            self.overlay_dirty = true;
            self.dirty = true;
        }
    }

    /// Edit > Make Group (G): the selection and the selected groups.
    pub(super) fn make_group(&mut self) {
        if self.selection.is_empty() && self.groups.is_empty() {
            return;
        }
        self.cancel();
        let id = self.doc.assembly().next_instance();
        let c = Command::MakeGroup {
            selection: self.selection.clone(),
            instances: self.groups.clone(),
        };
        if self.run(c) {
            self.selection = Selection::default();
            self.set_groups([id].into());
        }
    }

    /// The window opens the Inspector at the name field when this is true
    /// (once).
    pub fn take_name_request(&mut self) -> bool {
        std::mem::take(&mut self.name_request)
    }

    /// The name field was left with Esc: the default name stays, and the
    /// making is no longer waiting for a name.
    pub fn name_cancelled(&mut self) {
        self.naming = None;
    }

    /// Another component already has `name` (case aside): `of` is the
    /// instance being named, whose own component does not count.
    pub(super) fn component_name_taken(&self, of: InstanceId, name: &str) -> bool {
        let asm = self.doc.assembly();
        let own = asm.find_instance(of).map(|(_, i)| i.def);
        asm.components()
            .into_iter()
            .any(|(d, n)| Some(d) != own && n.eq_ignore_ascii_case(name))
    }

    /// A name for the component just made, replacing "Component" in the
    /// same undo step: the making is undone and done again with the name
    /// (when nothing else has happened since). False if it was no longer
    /// possible, and the name goes the ordinary way.
    pub(super) fn name_new_component(&mut self, id: InstanceId, name: &str) -> bool {
        let Some(n) = self.naming.take() else {
            return false;
        };
        let still = n.id == id
            && self.doc.log().count() == n.log
            && matches!(self.doc.undo_command(), Some(Command::MakeComponent { .. }));
        if !still {
            return false;
        }
        let ctx = self.doc.undo_context();
        if !self.doc.undo() {
            return false;
        }
        self.ctx = ctx;
        self.last_op = None;
        self.effects_clear();
        self.model_changed();
        let new = self.doc.assembly().next_instance();
        let c = Command::MakeComponent {
            selection: n.selection,
            instances: n.instances,
            name: name.to_owned(),
        };
        if self.run(c) {
            self.selection = Selection::default();
            self.set_groups([new].into());
            true
        } else {
            false
        }
    }

    /// Edit > Make Component: as Make Group, as a named component.
    pub(super) fn make_component(&mut self) {
        if self.selection.is_empty() && self.groups.is_empty() {
            return;
        }
        self.cancel();
        let id = self.doc.assembly().next_instance();
        let c = Command::MakeComponent {
            selection: self.selection.clone(),
            instances: self.groups.clone(),
            name: "Component".into(),
        };
        let (selection, instances) = (self.selection.clone(), self.groups.clone());
        let log = self.doc.log().count() + 1;
        if self.run(c) {
            self.selection = Selection::default();
            self.set_groups([id].into());
            // It asks for its name: the Inspector opens with the field
            // ready, and the name given replaces the default in the same
            // undo step (`name_new_component`).
            self.naming = Some(Naming {
                id,
                selection,
                instances,
                log,
            });
            self.name_request = true;
        }
    }

    /// The components (Window > Components): id, name and how many
    /// instances place each in the whole model.
    pub fn component_rows(&self) -> Vec<(prism_doc::DefId, String, usize)> {
        let asm = self.doc.assembly();
        asm.components()
            .into_iter()
            .map(|(id, name)| (id, name.to_owned(), asm.uses(id)))
            .collect()
    }

    /// The name of the wheel that uses component `def` as its tread.
    pub fn tread_of(&self, def: prism_doc::DefId) -> Option<String> {
        let asm = self.doc.assembly();
        asm.defs()
            .find(|(_, d)| d.wheel.as_ref().is_some_and(|w| w.tread == Some(def)))
            .and_then(|(_, d)| d.name.clone())
    }

    /// A component's geometry and everything inside it, in its own axes
    /// (the Components window's picture).
    pub fn component_model(&self, def: prism_doc::DefId) -> Option<prism_topo::Model> {
        self.doc.assembly().def_flattened(def)
    }

    /// Select every instance of a component in the open group.
    /// The component of the one selected instance, if one component is all
    /// that is selected (Save as Component, brief 62 part C).
    pub fn selected_component(&self) -> Option<prism_doc::DefId> {
        if self.groups.len() != 1 || !self.selection.is_empty() {
            return None;
        }
        let i = *self.groups.iter().next()?;
        let (_, inst) = self.doc.assembly().find_instance(i)?;
        self.doc
            .assembly()
            .def(inst.def)
            .is_some_and(|d| d.is_component())
            .then_some(inst.def)
    }

    pub fn select_component(&mut self, def: prism_doc::DefId) {
        let asm = self.doc.assembly();
        let here = asm
            .context_def(&self.ctx)
            .and_then(|d| asm.def(d))
            .map(|d| {
                d.instances
                    .iter()
                    .filter(|(id, i)| i.def == def && asm.is_shown(**id))
                    .map(|(id, _)| *id)
                    .collect()
            })
            .unwrap_or_default();
        self.set_selection(Selection::default());
        self.set_groups(here);
    }

    /// Rename a component. Returns false if the name is empty or taken.
    pub fn rename_component(&mut self, def: prism_doc::DefId, name: &str) -> bool {
        self.run(Command::Rename {
            def,
            name: name.to_owned(),
        })
    }

    /// Delete Component (the Components window's right-click): it and
    /// every instance of it go, in one undo step. An open group inside one
    /// of its instances is closed first. A wheel's tread only leaves the
    /// list; the wheel keeps it.
    pub fn delete_component(&mut self, def: prism_doc::DefId) -> bool {
        let asm = self.doc.assembly();
        let inside = self.ctx.iter().position(|i| {
            asm.find_instance(*i)
                .is_some_and(|(_, inst)| inst.def == def)
        });
        if let Some(k) = inside {
            while self.ctx.len() > k && self.close_group() {}
        }
        self.cancel();
        self.set_groups(BTreeSet::new());
        self.run(Command::DeleteComponent { def })
    }

    // ---------- panels (part 3) ----------

    /// The Outliner's rows: every instance, depth first.
    pub fn outline(&self) -> Vec<OutlineRow> {
        let asm = self.doc.assembly();
        let mut out = Vec::new();
        let mut stack: Vec<(Vec<InstanceId>, prism_doc::DefId)> = vec![(Vec::new(), ROOT)];
        while let Some((path, def)) = stack.pop() {
            let Some(d) = asm.def(def) else { continue };
            for (id, inst) in d.instances.iter().rev() {
                let mut p = path.clone();
                p.push(*id);
                stack.push((p, inst.def));
            }
            if let Some(last) = path.last() {
                let kind = asm.def(def).and_then(|d| d.name.clone());
                out.push(OutlineRow {
                    label: asm
                        .name_of(*last)
                        .map(str::to_owned)
                        .or(kind.clone())
                        .unwrap_or_else(|| "Group".to_owned()),
                    component: kind.is_some(),
                    tags: asm.tags_of(*last),
                    kind: kind.unwrap_or_else(|| "Group".to_owned()),
                    depth: path.len() - 1,
                    shown: path.iter().all(|i| asm.is_shown(*i)),
                    hidden: asm.is_hidden(*last),
                    locked: asm.is_locked(*last),
                    selected: path.len() == self.ctx.len() + 1
                        && path.starts_with(&self.ctx)
                        && self.groups.contains(last),
                    open: self.ctx == path,
                    features: self.feature_items(&path),
                    path,
                });
            }
        }
        out
    }

    /// The Outliner's drag (brief 62): the group or component at `path`
    /// into the one at `into` (the top level for none), in one step,
    /// staying where it is. Refused into itself or anything inside it, and
    /// for the open group or one it is in.
    pub fn move_into(&mut self, path: &[InstanceId], into: &[InstanceId]) -> bool {
        if path.is_empty() || self.ctx.starts_with(path) {
            return false;
        }
        self.cancel();
        let ok = self.run(Command::MoveInto {
            path: path.to_vec(),
            into: into.to_vec(),
        });
        if ok {
            self.groups.clear();
        }
        ok
    }

    /// The live features of the loose geometry at the top level.
    pub fn top_features(&self) -> Vec<FeatureItem> {
        self.feature_items(&[])
    }

    /// The live features of the group at `path` (the top level for none),
    /// for the Outliner.
    fn feature_items(&self, path: &[InstanceId]) -> Vec<FeatureItem> {
        let asm = self.doc.assembly();
        let Some(stack) = asm
            .context_def(path)
            .and_then(|d| asm.def(d))
            .and_then(|d| d.stack.as_ref())
        else {
            return Vec::new();
        };
        let chosen = (self.ctx == path)
            .then(|| self.selected_feature())
            .flatten();
        stack
            .features
            .iter()
            .enumerate()
            .map(|(i, f)| FeatureItem {
                label: match f {
                    prism_doc::Feature::Round { size, .. } => {
                        format!("{} {}", f.name(), self.number.show(*size))
                    }
                    prism_doc::Feature::Shell { thickness, .. } => {
                        format!("{} {}", f.name(), self.number.show(*thickness))
                    }
                    prism_doc::Feature::Boolean { .. }
                    | prism_doc::Feature::Loft { .. }
                    | prism_doc::Feature::Smooth { .. } => f.name().to_owned(),
                    prism_doc::Feature::Deform { spec, .. } => {
                        format!("{} {}", f.name(), deform_amount_text(spec))
                    }
                },
                broken: f.is_broken(),
                selected: chosen == Some(i),
            })
            .collect()
    }

    /// Select a feature of the group at `path` (the top level for none):
    /// the Outliner's Features row.
    pub fn select_feature_at(&mut self, path: &[InstanceId], index: usize) {
        if self.ctx != path {
            self.open_path_to(path);
        }
        self.select_feature(index);
    }

    /// Select an instance anywhere in the tree (the Outliner): its parent
    /// group is opened if needed.
    pub fn select_path(&mut self, path: &[InstanceId]) {
        let Some((last, parent)) = path.split_last() else {
            return;
        };
        if self.doc.assembly().context_def(path).is_none() {
            return;
        }
        if self.ctx != parent {
            self.cancel();
            self.ctx = parent.to_vec();
            self.selection = Selection::default();
            self.model_changed();
        }
        self.set_selection(Selection::default());
        self.set_groups([*last].into());
    }

    /// Open an instance anywhere in the tree (the Outliner's double-click).
    pub fn open_path_to(&mut self, path: &[InstanceId]) {
        if let Some((last, parent)) = path.split_last() {
            self.select_path(path);
            if self.ctx == parent {
                self.open_group(*last);
            }
        }
    }

    /// Hide or show one instance (the Outliner's eye).
    pub fn set_hidden(&mut self, id: InstanceId, hidden: bool) {
        self.run(Command::SetHidden {
            instances: [id].into(),
            hidden,
        });
    }

    /// What Entity Info shows: the one selected group, else the geometry.
    pub fn entity_info(&self) -> EntityInfo {
        let asm = self.doc.assembly();
        if self.groups.len() == 1 && self.selection.is_empty() {
            let id = *self.groups.iter().next().expect("one");
            let mut path = self.ctx.clone();
            path.push(id);
            let def = asm.context_def(&path).and_then(|d| asm.def(d));
            return EntityInfo::Instance {
                id,
                name: asm.name_of(id).unwrap_or_default().to_owned(),
                kind: def
                    .and_then(|d| d.name.clone())
                    .map_or("Group".to_owned(), |n| format!("Component \"{n}\"")),
                tags: asm.tags_of(id),
                hidden: asm.is_hidden(id),
                locked: asm.is_locked(id),
                material: self.material_name(asm.painted_with(id)),
                glue: asm
                    .context_def(&path)
                    .filter(|d| asm.def(*d).is_some_and(|x| x.is_component()))
                    .map(|d| (d, asm.def(d).and_then(|x| x.glue))),
            };
        }
        let m = self.work_model();
        let area: f64 = self.selection.faces.iter().map(|f| m.face_area(*f)).sum();
        EntityInfo::Geometry {
            groups: self.groups.len(),
            faces: self.selection.faces.len(),
            edges: self.selection.edges.len(),
            points: self.selection.vertices.len(),
            area,
            area_text: self.area_text(area),
            materials: self.selection_materials(),
        }
    }

    /// Name an instance (Entity Info, the Outliner).
    pub fn name_instance(&mut self, id: InstanceId, name: &str) {
        self.run(Command::NameInstance {
            instance: id,
            name: name.to_owned(),
        });
    }

    /// The tags: id, name, shown, and how many instances are on each.
    pub fn tag_rows(&self) -> Vec<(prism_doc::TagId, String, bool, usize)> {
        let asm = self.doc.assembly();
        asm.tags()
            .0
            .iter()
            .map(|(id, t)| (*id, t.name.clone(), t.visible, asm.on_tag_count(*id)))
            .collect()
    }

    /// Whether a tag other than `except` already has this name (case aside).
    fn tag_name_taken(&self, name: &str, except: Option<prism_doc::TagId>) -> bool {
        self.tag_rows()
            .iter()
            .any(|t| Some(t.0) != except && t.1.eq_ignore_ascii_case(name))
    }

    /// Run a tag command from the Tags window or Entity Info. A name that
    /// is empty or already a tag's is refused, with the words to show.
    pub fn tag_command(&mut self, c: TagOp) -> Result<(), String> {
        let cmd = match c {
            TagOp::Add(name) => {
                let name = name.trim().to_owned();
                self.check_tag_name(&name, None)?;
                Command::AddTag { name }
            }
            TagOp::Rename(tag, name) => {
                let name = name.trim().to_owned();
                self.check_tag_name(&name, Some(tag))?;
                Command::RenameTag { tag, name }
            }
            TagOp::Show(tag, visible) => Command::SetTagVisible { tag, visible },
            TagOp::Toggle(tag) => {
                let name = self
                    .tag_rows()
                    .into_iter()
                    .find(|t| t.0 == tag)
                    .map(|t| t.1);
                return self.toggle_tag(self.groups.clone(), &name.unwrap_or_default());
            }
            TagOp::ToggleNamed(name) => return self.toggle_tag(self.groups.clone(), &name),
            TagOp::PutSelected(tag) => Command::SetTag {
                instances: self.groups.clone(),
                tag,
            },
        };
        self.run(cmd);
        Ok(())
    }

    /// The commands that make the tags among `names` that do not exist
    /// yet, and the ids of all of them (new tags take the next ids).
    fn tags_for(&self, names: &[String]) -> (Vec<Command>, BTreeSet<prism_doc::TagId>) {
        let mut next = self.doc.assembly().tags().1;
        let rows = self.tag_rows();
        let mut made: Vec<(String, prism_doc::TagId)> = Vec::new();
        let (mut commands, mut ids) = (Vec::new(), BTreeSet::new());
        for n in names {
            let same = |x: &str| x.eq_ignore_ascii_case(n);
            let found = rows
                .iter()
                .find(|r| same(&r.1))
                .map(|r| r.0)
                .or_else(|| made.iter().find(|m| same(&m.0)).map(|m| m.1));
            let id = found.unwrap_or_else(|| {
                let id = prism_doc::TagId(next);
                next += 1;
                commands.push(Command::AddTag { name: n.clone() });
                made.push((n.clone(), id));
                id
            });
            ids.insert(id);
        }
        (commands, ids)
    }

    /// Put `instances` on exactly the tags named (new names make tags), in
    /// one undo step. No names: on no tag.
    pub(super) fn set_tags_named(&mut self, instances: BTreeSet<InstanceId>, names: &[String]) {
        let (mut commands, tags) = self.tags_for(names);
        commands.push(Command::SetTags { instances, tags });
        self.cancel();
        self.run(Command::Batch { commands });
    }

    /// One tag on or off for `instances`: off if all are on it, else on.
    pub(super) fn toggle_tag(
        &mut self,
        instances: BTreeSet<InstanceId>,
        name: &str,
    ) -> Result<(), String> {
        let name = name.trim();
        if instances.is_empty() {
            return Err("Select a group or component first".into());
        }
        if name.is_empty() {
            return Err("Give the tag a name".into());
        }
        let (mut commands, ids) = self.tags_for(&[name.to_owned()]);
        let tag = *ids.iter().next().expect("one tag");
        let asm = self.doc.assembly();
        let all = instances.iter().all(|i| asm.tags_of(*i).contains(&tag));
        commands.push(Command::TagOn {
            instances,
            tag,
            on: !all,
        });
        self.cancel();
        self.run(Command::Batch { commands });
        Ok(())
    }

    fn check_tag_name(&self, name: &str, except: Option<prism_doc::TagId>) -> Result<(), String> {
        if name.is_empty() {
            Err("Give the tag a name".into())
        } else if self.tag_name_taken(name, except) {
            Err(format!("A tag is already called {name}"))
        } else {
            Ok(())
        }
    }

    /// Edit > Make Unique: the selected instances get their own copies.
    pub(super) fn make_unique(&mut self) {
        if !self.groups.is_empty() {
            self.cancel();
            self.run(Command::MakeUnique {
                instances: self.groups.clone(),
            });
        }
    }

    /// Arrange > Flip Along: mirror each selected group about its own centre
    /// along a world axis (0 red, 1 green, 2 blue).
    ///
    /// Loose geometry (2026-12-11) is turned over in place about its own
    /// centre too, but only whole loose parts: a face or edge joined to
    /// the rest of a body would tear it, so then the status line says so.
    pub(super) fn flip(&mut self, axis: usize) {
        if self.groups.is_empty() && self.selection.is_empty() {
            return;
        }
        let loose = if self.selection.is_empty() {
            None
        } else {
            let m = self.work_model();
            if !whole_parts(m, &self.selection) {
                self.notice = Some(FLIP_WHOLE);
                self.overlay_dirty = true;
                self.dirty = true;
                return;
            }
            let vs = self.selection.all_vertices(m);
            let (lo, hi) = vs.iter().map(|v| m.vertex(*v)).fold(
                (DVec3::splat(f64::MAX), DVec3::splat(f64::MIN)),
                |(lo, hi), p| (lo.min(p), hi.max(p)),
            );
            let mut normal = DVec3::ZERO;
            normal[axis] = 1.0;
            Some(Command::Flip {
                selection: self.selection.clone(),
                origin: (lo + hi) / 2.0,
                normal,
            })
        };
        self.cancel();
        let mut factor = DVec3::ONE;
        factor[axis] = -1.0;
        let mut commands: Vec<Command> = self
            .groups
            .iter()
            .filter_map(|g| {
                let c = self.group_box(*g)?;
                let centre = c.iter().copied().sum::<DVec3>() / 8.0;
                Some(Command::Place {
                    instances: [*g].into(),
                    change: Change::Scale { centre, factor },
                })
            })
            .collect();
        commands.extend(loose);
        if commands.len() == 1 {
            self.run(commands.pop().expect("one"));
        } else {
            self.run(Command::Batch { commands });
        }
    }

    /// Edit > Explode: the selected groups join the open one.
    pub(super) fn explode(&mut self) {
        if self.groups.is_empty() {
            return;
        }
        self.cancel();
        // What was here before: ids only grow (DECISIONS #52), so what
        // the explode brings out is what is new.
        let m = self.model();
        let (vs, es, fs): (BTreeSet<_>, BTreeSet<_>, BTreeSet<_>) = (
            m.vertices().map(|(id, _)| id).collect(),
            m.edges().map(|(id, _)| id).collect(),
            m.faces().map(|(id, _)| id).collect(),
        );
        let had = self.groups_in_open();
        let commands = self
            .groups
            .iter()
            .map(|g| Command::Explode { instance: *g })
            .collect();
        if !self.run(Command::Batch { commands }) {
            return;
        }
        // Explode selects what it exploded.
        let m = self.model();
        let selection = Selection {
            vertices: m
                .vertices()
                .map(|(id, _)| id)
                .filter(|id| !vs.contains(id))
                .collect(),
            edges: m
                .edges()
                .map(|(id, _)| id)
                .filter(|id| !es.contains(id))
                .collect(),
            faces: m
                .faces()
                .map(|(id, _)| id)
                .filter(|id| !fs.contains(id))
                .collect(),
            ..Selection::default()
        };
        self.selection = selection;
        self.groups = self.groups_in_open().difference(&had).copied().collect();
    }

    /// Bake Features: the live features of the selected groups, or with
    /// none selected of the open group (loose geometry at the top), become
    /// plain geometry, in one step.
    pub(super) fn bake_features(&mut self) {
        let asm = self.doc.assembly();
        let defs: Vec<_> = if self.groups.is_empty() {
            self.features_target().into_iter().collect()
        } else {
            self.groups
                .iter()
                .filter_map(|g| asm.context_def(&self.path_of(*g)))
                .collect()
        };
        let commands: Vec<Command> = defs
            .into_iter()
            .filter(|d| asm.def(*d).is_some_and(|d| d.stack.is_some()))
            .map(|def| Command::BakeFeatures { def })
            .collect();
        if commands.is_empty() {
            return;
        }
        self.cancel();
        self.run(Command::Batch { commands });
    }

    /// Delete: the selection and the selected groups, in one step.
    pub(super) fn delete(&mut self) {
        // A plane or dimension picked with Alt + click, and nothing else.
        if self.selection.is_empty() && self.groups.is_empty() && self.ann_delete() {
            return;
        }
        let mut commands = Vec::new();
        if !self.selection.is_empty() {
            commands.push(Command::Erase {
                selection: std::mem::take(&mut self.selection),
            });
        }
        if !self.groups.is_empty() {
            commands.push(Command::EraseInstances {
                instances: std::mem::take(&mut self.groups),
            });
        }
        if !commands.is_empty() {
            self.run(Command::Batch { commands });
        }
    }

    /// The shown groups in the open one (Select All).
    pub(super) fn all_groups(&self) -> BTreeSet<InstanceId> {
        self.groups_here(true)
    }

    /// Every group in the open one, shown or not.
    pub(super) fn groups_in_open(&self) -> BTreeSet<InstanceId> {
        self.groups_here(false)
    }

    /// The groups in the open one: all, or only the shown ones.
    fn groups_here(&self, shown_only: bool) -> BTreeSet<InstanceId> {
        let asm = self.doc.assembly();
        asm.context_def(&self.ctx)
            .and_then(|d| asm.def(d))
            .map(|d| {
                d.instances
                    .keys()
                    .copied()
                    .filter(|i| !shown_only || asm.is_shown(*i))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Edit > Hide: the selected groups, and the selected loose edges and
    /// faces (brief 62), in one step.
    pub(super) fn hide(&mut self) {
        let edges = self.selection.edges.clone();
        let faces = self.selection.faces.clone();
        if self.groups.is_empty() && edges.is_empty() && faces.is_empty() {
            return;
        }
        self.cancel();
        let g = std::mem::take(&mut self.groups);
        let mut commands = Vec::new();
        if !g.is_empty() {
            commands.push(Command::SetHidden {
                instances: g.clone(),
                hidden: true,
            });
        }
        if !edges.is_empty() || !faces.is_empty() {
            commands.push(Command::HideLoose {
                edges: edges.clone(),
                faces: faces.clone(),
                hidden: true,
            });
        }
        if self.run(Command::Batch { commands }) {
            self.selection = Selection::default();
            self.last_hidden = g;
            self.last_hidden_loose = (edges, faces);
        }
    }

    /// The hidden loose edges and faces of the open group, or of those in
    /// `only`.
    fn hidden_loose(
        &self,
        only: Option<&Selection>,
    ) -> (BTreeSet<prism_topo::EdgeId>, BTreeSet<prism_topo::FaceId>) {
        let m = self.model();
        let edges = m
            .edges()
            .filter(|(id, e)| e.hidden && only.is_none_or(|s| s.edges.contains(id)))
            .map(|(id, _)| id)
            .collect();
        let faces = m
            .faces()
            .filter(|(id, f)| f.hidden && only.is_none_or(|s| s.faces.contains(id)))
            .map(|(id, _)| id)
            .collect();
        (edges, faces)
    }

    /// Show these loose edges and faces again, with these groups, in one
    /// step.
    fn unhide(
        &mut self,
        instances: BTreeSet<InstanceId>,
        (edges, faces): (BTreeSet<prism_topo::EdgeId>, BTreeSet<prism_topo::FaceId>),
    ) {
        let mut commands = Vec::new();
        if !instances.is_empty() {
            commands.push(Command::SetHidden {
                instances,
                hidden: false,
            });
        }
        if !edges.is_empty() || !faces.is_empty() {
            commands.push(Command::HideLoose {
                edges,
                faces,
                hidden: false,
            });
        }
        if !commands.is_empty() {
            self.cancel();
            self.run(Command::Batch { commands });
        }
    }

    /// Edit > Unhide All: every hidden group in the open one.
    /// Show the selected groups again (picked as ghosts, View > Hidden
    /// Geometry).
    pub(super) fn unhide_selected(&mut self) {
        let asm = self.doc.assembly();
        let hidden: BTreeSet<InstanceId> = self
            .groups
            .iter()
            .copied()
            .filter(|i| !asm.is_shown(*i))
            .collect();
        // On a hidden tag: shown in spite of it (brief 62), and said so.
        let by_tag = hidden
            .iter()
            .any(|i| asm.on_hidden_tag(*i) && !asm.is_shown_anyway(*i));
        let selection = self.selection.clone();
        let loose = self.hidden_loose(Some(&selection));
        self.unhide(hidden, loose);
        if by_tag {
            self.notice = Some(SHOWN_IN_SPITE_OF_TAG);
        }
    }

    pub(super) fn unhide_all(&mut self) {
        let asm = self.doc.assembly();
        let hidden: BTreeSet<InstanceId> = self
            .groups_here(false)
            .into_iter()
            .filter(|i| asm.is_hidden(*i))
            .collect();
        let loose = self.hidden_loose(None);
        self.unhide(hidden, loose);
    }

    /// Edit > Unhide Last: what the last Hide hid.
    pub(super) fn unhide_last(&mut self) {
        let last = std::mem::take(&mut self.last_hidden);
        let (edges, faces) = std::mem::take(&mut self.last_hidden_loose);
        // Only what is still there and still hidden.
        let m = self.model();
        let edges = edges
            .into_iter()
            .filter(|e| m.edge(*e).is_some_and(|x| x.hidden))
            .collect();
        let faces = faces
            .into_iter()
            .filter(|f| m.face(*f).is_some_and(|x| x.hidden))
            .collect();
        self.unhide(last, (edges, faces));
    }

    /// Edit > Isolate: hide every other group in the open one.
    pub(super) fn isolate(&mut self) {
        if self.groups.is_empty() {
            return;
        }
        let others: BTreeSet<InstanceId> = self
            .all_groups()
            .into_iter()
            .filter(|i| !self.groups.contains(i))
            .collect();
        if !others.is_empty() {
            self.cancel();
            if self.run(Command::SetHidden {
                instances: others.clone(),
                hidden: true,
            }) {
                self.last_hidden = others;
                self.last_hidden_loose = Default::default();
            }
        }
    }

    /// A group's box in the world: its corners, for the blue box (PLAN 1.2).
    pub fn group_box(&self, id: InstanceId) -> Option<[DVec3; 8]> {
        let mut path = self.ctx.clone();
        path.push(id);
        self.path_box(&path, 0.0)
    }

    /// The open group's box in the world (the dashed box). It stands a
    /// little off its contents on every side, so it shows even round a
    /// flat rectangle (owner feedback).
    pub fn open_box(&self) -> Option<[DVec3; 8]> {
        if self.ctx.is_empty() {
            return None;
        }
        self.path_box(&self.ctx, OPEN_BOX_MARGIN)
    }

    /// `margin`: added on every side, as a share of the box's largest size.
    fn path_box(&self, path: &[InstanceId], margin: f64) -> Option<[DVec3; 8]> {
        let asm = self.doc.assembly();
        let def = asm.context_def(path)?;
        let world = asm.world_of(path)?;
        let (lo, hi) = def_bounds(asm, def)?;
        let pad = DVec3::splat((hi - lo).max_element() * margin);
        Some(corners(lo - pad, hi + pad).map(|p| world.transform_point3(p)))
    }

    /// The groups a box selects, taking their pieces out of `hits`: in a
    /// window, a group whose every edge is inside; in a crossing, any it
    /// touches. Shift toggles and Ctrl adds, as for geometry.
    pub(super) fn box_groups(
        &self,
        hits: &mut crate::select::BoxHits,
        crossing: bool,
        b: &super::BoxOp,
    ) -> BTreeSet<InstanceId> {
        use std::collections::BTreeMap;
        let mut touched: BTreeMap<u32, usize> = BTreeMap::new();
        for e in &hits.edges {
            if let Some(k) = self.scene.edge_owner.get(e) {
                *touched.entry(*k).or_default() += 1;
            }
        }
        let mut total: BTreeMap<u32, usize> = BTreeMap::new();
        for k in self.scene.edge_owner.values() {
            *total.entry(*k).or_default() += 1;
        }
        hits.edges
            .retain(|e| !self.scene.edge_owner.contains_key(e));
        hits.faces
            .retain(|f| !self.scene.face_owner.contains_key(f));
        hits.vertices
            .retain(|v| !self.scene.vertex_owner.contains_key(v));
        let mut out = if b.shift || b.ctrl {
            b.groups.clone()
        } else {
            BTreeSet::new()
        };
        for (k, n) in touched {
            let Some(Owner::Child(g)) = self.owners.get(k as usize).copied() else {
                continue;
            };
            if crossing || total.get(&k) == Some(&n) {
                if b.shift && out.contains(&g) {
                    out.remove(&g);
                } else {
                    out.insert(g);
                }
            }
        }
        out
    }

    /// The blue box of each selected group, and the dashed box of the open
    /// group (PLAN 1.2). Faces in front hide them, as they hide edges.
    pub(super) fn group_boxes(&self, o: &mut prism_view::overlay::Overlay) {
        let box_lines = |c: [DVec3; 8], color, width, dash| {
            (0..8usize).flat_map(move |i| {
                [1usize, 2, 4]
                    .into_iter()
                    .filter(move |b| i & b == 0)
                    .map(move |b| prism_view::overlay::Line {
                        a: c[i],
                        b: c[i | b],
                        color,
                        width,
                        dash,
                    })
            })
        };
        if let Some(c) = self.open_box() {
            o.tested.extend(box_lines(
                c,
                self.style.open_box,
                self.style.edge_width,
                self.style.open_box_dash,
            ));
        }
        // While the groups are being moved, turned or scaled, the box goes
        // with them.
        let step = self
            .group_change()
            .map(|c| c.affine(1.0))
            .unwrap_or(prism_math::DAffine3::IDENTITY);
        for g in &self.groups {
            if let Some(c) = self.group_box(*g) {
                let locked = self.doc.assembly().is_locked(*g);
                o.tested.extend(box_lines(
                    c.map(|p| step.transform_point3(p)),
                    if locked {
                        self.style.locked
                    } else {
                        self.style.selected
                    },
                    self.style.highlight_width,
                    [0.0, 0.0],
                ));
            }
        }
    }

    /// With nothing selected, Move, Rotate and Scale take the group under
    /// the cursor (and select it). Returns whether there are groups to move.
    pub(super) fn groups_for_tool(&mut self, s: prism_math::DVec2) -> bool {
        if self.selection.is_empty() && self.groups.is_empty() {
            let hit = prism_view::pick::pick(&self.scene, &self.view(), s, self.settings.aperture);
            if let Some(Owner::Child(g)) = hit.and_then(|h| self.owner(h.hit)) {
                self.set_groups([g].into());
            }
        }
        !self.groups.is_empty()
    }

    /// The command for the selected groups' part of a move, rotation or
    /// scale (`copy`: copies, each group its own), joined to `geometry`.
    pub(super) fn with_groups(
        &self,
        geometry: Option<Command>,
        change: Change,
        copy: bool,
        through: Option<prism_doc::JointId>,
    ) -> Option<Command> {
        let groups = (!self.groups.is_empty()).then(|| {
            if copy {
                Command::CopyInstances {
                    instances: self.groups.clone(),
                    step: change,
                    count: 1,
                }
            } else {
                // Joined parts come along, except across the joint the
                // motion is about (Fit & Mechanisms part 2).
                Command::Place {
                    instances: self.joint_carried(through),
                    change,
                }
            }
        });
        match (geometry, groups) {
            (Some(g), Some(i)) => Some(Command::Batch {
                commands: vec![g, i],
            }),
            (g, i) => g.or(i),
        }
    }

    /// The selected groups' corners in the world (Scale's box).
    pub(super) fn groups_corners(&self) -> Vec<DVec3> {
        self.groups
            .iter()
            .filter_map(|g| self.group_box(*g))
            .flatten()
            .collect()
    }
}

/// One row of the Outliner.
#[derive(Clone, Debug, PartialEq)]
pub struct OutlineRow {
    /// The instances from the root down to this one.
    pub path: Vec<InstanceId>,
    pub depth: usize,
    /// Its own name, or its component's name, or "Group".
    pub label: String,
    /// "Group" or the component's name.
    pub kind: String,
    /// A component's instance (not a group).
    pub component: bool,
    /// The tags it is on.
    pub tags: Vec<prism_doc::TagId>,
    /// Shown: neither it nor a parent is hidden (tags included).
    pub shown: bool,
    /// Hidden on purpose (its eye is closed).
    pub hidden: bool,
    /// Locked against edits (brief 33).
    pub locked: bool,
    pub selected: bool,
    /// It is the open group.
    pub open: bool,
    /// Its live fillets and chamfers.
    pub features: Vec<FeatureItem>,
}

/// What the Outliner shows (brief 62): rows whose name holds `text`
/// (case aside), and only components, only hidden ones, or only those on
/// `tag`. Empty: everything.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OutlineFilter {
    pub text: String,
    pub components_only: bool,
    pub hidden_only: bool,
    pub tag: Option<prism_doc::TagId>,
}

impl OutlineFilter {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    fn keeps(&self, r: &OutlineRow) -> bool {
        let text = self.text.trim().to_lowercase();
        (text.is_empty()
            || r.label.to_lowercase().contains(&text)
            || r.kind.to_lowercase().contains(&text))
            && (!self.components_only || r.component)
            && (!self.hidden_only || !r.shown)
            && self.tag.is_none_or(|t| r.tags.contains(&t))
    }
}

/// The rows `filter` keeps, each with its parents (so it is clear where it
/// is), in the Outliner's order.
pub fn filter_outline(rows: &[OutlineRow], filter: &OutlineFilter) -> Vec<OutlineRow> {
    if filter.is_empty() {
        return rows.to_vec();
    }
    let kept: Vec<&Vec<InstanceId>> = rows
        .iter()
        .filter(|r| filter.keeps(r))
        .map(|r| &r.path)
        .collect();
    rows.iter()
        .filter(|r| kept.iter().any(|k| k.starts_with(&r.path)))
        .cloned()
        .collect()
}

/// One live feature in the Outliner.
#[derive(Clone, Debug, PartialEq)]
pub struct FeatureItem {
    /// "Fillet 0.200 m".
    pub label: String,
    pub broken: bool,
    pub selected: bool,
}

/// What Entity Info shows.
#[derive(Clone, Debug, PartialEq)]
pub enum EntityInfo {
    Instance {
        id: InstanceId,
        name: String,
        kind: String,
        tags: Vec<prism_doc::TagId>,
        hidden: bool,
        locked: bool,
        /// Painted as a whole with it ("Default": not painted).
        material: String,
        /// A component's definition and what it glues to (brief 62 part
        /// A); None for a group.
        glue: Option<(prism_doc::DefId, Option<prism_doc::Glue>)>,
    },
    Geometry {
        groups: usize,
        faces: usize,
        edges: usize,
        points: usize,
        area: f64,
        /// The area in the display unit, with its unit ("71.350 m²").
        area_text: String,
        /// The selected faces' front and back materials ("Several" when
        /// they differ); None with no face selected.
        materials: Option<(String, String)>,
    },
}

/// The words Beverly (the game tool) acts on, offered in the Tags window
/// to click: a tag with the word is put on the selection. Prism does not
/// know what they mean; any other tag can be typed. Grouped for the list.
pub const BEVERLY_TAGS: [(&str, &[&str]); 5] = [
    (
        "Collision",
        &["collider", "walkthrough", "trigger", "nocollide"],
    ),
    ("Physics", &["loose", "breakable"]),
    (
        "Surface",
        &[
            "climbable",
            "ladder",
            "slippery",
            "water",
            "ground",
            "diggable",
            "grind rail",
            "perch",
            "paths ignore",
        ],
    ),
    (
        "Material",
        &[
            "stone", "wood", "metal", "grass", "dirt", "sand", "gravel", "snow", "carpet", "glass",
            "ice", "rubber",
        ],
    ),
    (
        "Parts",
        &[
            "door", "button", "lift", "platform", "light", "socket", "seat", "lod1", "lod2",
            "editor",
        ],
    ),
];

/// A change from the Tags window or Entity Info.
#[derive(Clone, Debug, PartialEq)]
pub enum TagOp {
    /// A new tag with this name.
    Add(String),
    Rename(prism_doc::TagId, String),
    Show(prism_doc::TagId, bool),
    /// Put the selected groups on a tag (None: on no tag).
    PutSelected(Option<prism_doc::TagId>),
    /// Put the selected groups on this tag as well, or, when all of them
    /// are on it, take them off it. Their other tags stay.
    Toggle(prism_doc::TagId),
    /// The same for a tag by name: a name that is new makes the tag (one
    /// undo step with putting the selection on it).
    ToggleNamed(String),
}

/// The box of a definition's geometry and everything nested in it.
fn def_bounds(asm: &prism_doc::Assembly, def: prism_doc::DefId) -> Option<(DVec3, DVec3)> {
    let d = asm.def(def)?;
    let mut b = d.model.bbox();
    for inst in d.instances.values() {
        if let Some((lo, hi)) = def_bounds(asm, inst.def) {
            for p in corners(lo, hi) {
                let p = inst.transform.transform_point3(p);
                b = Some(b.map_or((p, p), |(l, h)| (l.min(p), h.max(p))));
            }
        }
    }
    b
}

/// A box's eight corners (bit 0 picks x, bit 1 y, bit 2 z).
pub(crate) fn corners(lo: DVec3, hi: DVec3) -> [DVec3; 8] {
    std::array::from_fn(|i| {
        DVec3::new(
            if i & 1 == 0 { lo.x } else { hi.x },
            if i & 2 == 0 { lo.y } else { hi.y },
            if i & 4 == 0 { lo.z } else { hi.z },
        )
    })
}

/// A deform's amount as the Inspector and Outliner say it: degrees for a
/// bend or twist, a scale for a taper.
pub(super) fn deform_amount_text(spec: &prism_ops::deform::Deform) -> String {
    use prism_ops::deform::DeformKind;
    let round = |x: f64| (x * 1000.0).round() / 1000.0;
    match spec.kind {
        DeformKind::Bend | DeformKind::Twist => format!("{}°", round(spec.amount.to_degrees())),
        DeformKind::Taper => format!("×{}", round(spec.amount)),
    }
}

/// Said when Flip Along is asked to turn over part of a loose body.
pub const FLIP_WHOLE: &str =
    "Flip Along turns over whole loose parts: select all of it (triple-click), or make it a group.";

/// Whether every face and edge that touches the selection's points is in
/// it: the selection is whole loose parts, not part of a body.
fn whole_parts(m: &prism_topo::Model, sel: &Selection) -> bool {
    let vs = sel.all_vertices(m);
    let mut edges_in: BTreeSet<prism_topo::EdgeId> = sel.edges.clone();
    for f in &sel.faces {
        if let Some(face) = m.face(*f) {
            edges_in.extend(face.sides().map(|s| s.edge));
        }
    }
    m.faces()
        .all(|(id, f)| sel.faces.contains(&id) || !f.loops().flatten().any(|v| vs.contains(v)))
        && m.edges()
            .all(|(id, e)| edges_in.contains(&id) || !(vs.contains(&e.a) || vs.contains(&e.b)))
}
