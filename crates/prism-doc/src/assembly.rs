//! Groups (PLAN 1.2, 1.9): the document's geometry as definitions, each a
//! model in its own coordinates, placed in its parent by instances.
//!
//! - The root is a definition too ([`ROOT`]).
//! - A group is a definition with one instance. Copying a group copies its
//!   definition, so copies are independent at once (DECISIONS #22).
//! - Every operation on a model works inside a definition unchanged: that
//!   is what keeps a group's geometry from sticking to anything outside.
//! - Definitions sit behind an `Arc` and are copied on write, so an undo
//!   step shares every definition it did not change.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use prism_math::{DAffine3, DQuat, DVec3};
use prism_ops::select::Selection;
use prism_ops::transform;
use prism_topo::{EdgeId, FaceId, MaterialId, Model, VertexId};

use crate::light::{Environment, Light, LightId};
use crate::material::Material;
use crate::render::RenderSettings;
use crate::stack::{BoolKind, EdgeRef, FaceRef, Feature, Stack};
use serde::{Deserialize, Serialize};

mod glue;
mod wheel;
pub use glue::{GLUE_CURVED, Glue, GlueTo, OPENING_OFF, Opening};
pub use wheel::{Built, NOT_A_WHEEL, TREAD_GONE, Wheel};

/// A definition's id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct DefId(pub u32);

/// An instance's id, unique in the whole document (a path of them names an
/// open group).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct InstanceId(pub u32);

/// A tag's id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct TagId(pub u32);

/// A section plane's id (Annotation & Sections part 1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct SectionId(pub u32);

/// A section plane: a plane in the world that can cut the model away on
/// the side its normal points to. It changes no geometry.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Section {
    pub name: String,
    pub origin: DVec3,
    /// Unit length. The side it points to is the side that is cut away.
    pub normal: DVec3,
}

/// A construction plane's id (Annotation & Sections part 4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct WorkPlaneId(pub u32);

/// A construction plane: a plane in the world that the drawing tools use
/// as their working plane when it is the active one. It changes no
/// geometry.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorkPlane {
    pub name: String,
    pub origin: DVec3,
    /// Unit length.
    pub normal: DVec3,
}

/// A dimension's id (Annotation & Sections part 2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct DimId(pub u32);

/// A linear dimension: the distance between two points, drawn offset to
/// one side. In world coordinates; it changes no geometry.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Dimension {
    pub a: DVec3,
    pub b: DVec3,
    /// From the measured line to the dimension line (square to it).
    pub offset: DVec3,
}

/// Where a dimension's end is attached: a vertex of the model in the group
/// at `path` (the instances from the top; empty for the top model). The
/// end follows that vertex when it moves (geometry moved, or a group moved).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Anchor {
    pub path: Vec<InstanceId>,
    pub vertex: VertexId,
}

impl Dimension {
    fn is_usable(&self) -> bool {
        self.a.is_finite() && self.b.is_finite() && self.offset.is_finite() && self.a != self.b
    }

    /// The distance measured.
    pub fn length(&self) -> f64 {
        self.a.distance(self.b)
    }
}

/// A joint's id (Fit & Mechanisms part 1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct JointId(pub u32);

/// What a joint lets its two parts do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum JointKind {
    /// Rotate about the axis. A limit, if any, is in degrees.
    Hinge,
    /// Move along the axis. A limit, if any, is in model units.
    Slide,
    /// Turn about a point, any way (Fit & Mechanisms part 2). The axis is
    /// the part's stem, from the centre towards it; a limit, if any, is
    /// `max` only: the most the stem may tilt (a cone), in radians.
    Ball,
    /// The two parts locked together: moving one moves the other. No axis
    /// to speak of (its origin is where the gizmo is drawn) and no limit.
    Fixed,
}

/// A joint between two instances: an axis in the world, an independent
/// min and max either side of the pose it was made at (its own zero, each
/// set or cleared on its own, dragged out from the gizmo), and whether it
/// is stopped at its current pose. It changes no geometry.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Joint {
    pub a: InstanceId,
    pub b: InstanceId,
    pub axis_origin: DVec3,
    /// Unit length.
    pub axis_dir: DVec3,
    pub kind: JointKind,
    /// Relative to the joint's own zero.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub stopped: bool,
    /// The second part's pose in the first's own coordinates when the
    /// joint was made (its zero): where the joint is now is worked out
    /// from it (Fit & Mechanisms part 3). Filled in when missing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zero: Option<DAffine3>,
}

fn is_false(b: &bool) -> bool {
    !*b
}

impl Joint {
    /// A bound that is not a usable number is unset instead.
    fn usable_bound(bound: Option<f64>) -> Option<f64> {
        bound.filter(|v| v.is_finite())
    }

    /// Whether `value` is within this joint's own bounds (`true` always
    /// without a limit on that side).
    pub fn in_bounds(&self, value: f64) -> bool {
        self.min.is_none_or(|lo| value >= lo) && self.max.is_none_or(|hi| value <= hi)
    }

    /// `value` brought inside this joint's bounds, nearest side.
    pub fn clamp(&self, value: f64) -> f64 {
        let value = self.min.map_or(value, |lo| value.max(lo));
        self.max.map_or(value, |hi| value.min(hi))
    }
}

impl Joint {
    /// A Ball joint's turn of `angle` about `axis` (unit), cut short where
    /// its stem would leave the cone: `stem` is where the stem points now,
    /// turned with the part (`k` = 1) or against it (`k` = -1, the other
    /// part turning), and the cone is measured from `axis_dir`. A stem
    /// already outside may still turn back in. Without a cone, unchanged.
    pub fn clamp_turn(&self, stem: DVec3, axis: DVec3, angle: f64, k: f64) -> f64 {
        let Some(cone) = self.max else {
            return angle;
        };
        let tilt =
            |t: f64| (DQuat::from_axis_angle(axis, k * t) * stem).angle_between(self.axis_dir);
        let most = cone.max(tilt(0.0));
        // Walk out to the first step past the cone, then narrow it down.
        const STEPS: usize = 256;
        let mut ok = 0.0;
        for i in 1..=STEPS {
            let t = angle * i as f64 / STEPS as f64;
            if tilt(t) > most {
                let mut bad = t;
                for _ in 0..60 {
                    let mid = (ok + bad) / 2.0;
                    if tilt(mid) > most {
                        bad = mid;
                    } else {
                        ok = mid;
                    }
                }
                return ok;
            }
            ok = t;
        }
        angle
    }
}

/// A tag: a name, and whether what is on it is shown.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tag {
    pub name: String,
    pub visible: bool,
}

/// Which boolean the Solid menu runs on two groups (Solids & CAD part 2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SolidOp {
    Union,
    Intersect,
    /// The second less the first (the first is the cutter); both go.
    Subtract,
    /// As Subtract, keeping the cutter.
    Trim,
    /// Three groups: each less the other, and what is in both.
    Split,
}

/// Said when there is no group there to taper.
pub const NO_GROUP: &str = "Select a group to taper";
/// Said when a boolean has fewer than two groups.
pub const TWO_SOLIDS: &str = "Pick two different solid groups or components.";
/// Said for a group with groups inside.
pub const NESTED: &str = "A group with groups inside cannot be used yet. Explode them first.";

/// The root definition: the model outside every group.
pub const ROOT: DefId = DefId(0);

/// A definition placed in its parent.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Instance {
    pub def: DefId,
    /// From the definition's coordinates to its parent's.
    pub transform: DAffine3,
}

/// Geometry in its own coordinates, and the instances placed in it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Definition {
    pub model: Model,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub instances: BTreeMap<InstanceId, Instance>,
    /// A component's name; a group has none. Copies of a component's
    /// instance share the definition; copies of a group get their own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Live features: when set, `model` is `stack.base` with them applied
    /// (Inspector part 2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stack: Option<Stack>,
    /// The primitive this group was made as, while its geometry is still
    /// exactly what that makes (Shapes & Placement part 4).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub primitive: Option<prism_ops::primitives::Primitive>,
    /// A wheel made from a tire and a tread, kept live (brief 57 part 4):
    /// what is inside is made from it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wheel: Option<Wheel>,
    /// What a component glues to and whether it cuts an opening (brief 62
    /// part A); None: it does not glue.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub glue: Option<Glue>,
}

impl Definition {
    pub fn is_component(&self) -> bool {
        self.name.is_some()
    }

    /// A direct edit of the body as drawn: to its base when it has live
    /// features (see `Stack::edit`).
    pub fn edit_direct(&mut self, targets: Option<crate::stack::Targets>, f: impl Fn(&mut Model)) {
        match self.stack.take() {
            Some(stack) => {
                let (s, m, _) = stack.edit(&self.model, targets, f);
                self.model = m;
                self.stack = (!s.features.is_empty()).then_some(s);
            }
            None => f(&mut self.model),
        }
    }

    /// Add geometry to the body: to its base when it has live features,
    /// and the features run again.
    fn add_geometry(&mut self, add: impl FnOnce(&mut Model)) {
        match &mut self.stack {
            Some(stack) => {
                add(&mut stack.base);
                self.model = stack.evaluate();
            }
            None => add(&mut self.model),
        }
    }
}

/// An instance as placed in the world, for drawing and picking.
#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    /// The instances from the root down to this one.
    pub path: Vec<InstanceId>,
    pub def: DefId,
    /// From the definition's coordinates to the world.
    pub world: DAffine3,
}

/// Every definition, and the counters that hand out new ids.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Assembly {
    defs: BTreeMap<DefId, Arc<Definition>>,
    next_def: u32,
    next_instance: u32,
    /// Instances hidden on purpose (PLAN 1.14).
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    hidden: BTreeSet<InstanceId>,
    /// Instances shown in spite of a hidden tag (Unhide Selected, brief 62).
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    shown_anyway: BTreeSet<InstanceId>,
    /// Instances' own names.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    names: BTreeMap<InstanceId, String>,
    /// Which tag each instance is on.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    /// The tags an instance is on (any number; it is hidden if any is).
    on_tag: BTreeMap<InstanceId, BTreeSet<TagId>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    tags: BTreeMap<TagId, Tag>,
    #[serde(default)]
    next_tag: u32,
    /// The document's materials (Basic Materials), shared by every model.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    materials: BTreeMap<MaterialId, Material>,
    /// Texture images by their content (part 2): each stored once.
    images: BTreeMap<crate::image::ImageId, crate::image::Image>,
    #[serde(default)]
    next_material: u32,
    /// Instances painted as a whole: drawn on their Default faces.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    painted: BTreeMap<InstanceId, MaterialId>,
    /// Instances locked against edits (Everyday Commands part 1).
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    locked: BTreeSet<InstanceId>,
    /// Section planes (Annotation & Sections part 1).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    sections: BTreeMap<SectionId, Section>,
    #[serde(default)]
    next_section: u32,
    /// The plane that cuts, if any: only one does at a time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    active_section: Option<SectionId>,
    /// Dimensions (Annotation & Sections part 2).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    dimensions: BTreeMap<DimId, Dimension>,
    #[serde(default)]
    next_dim: u32,
    /// What each end of a dimension is attached to, if anything.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    dim_anchors: BTreeMap<DimId, [Option<Anchor>; 2]>,
    /// Construction planes (Annotation & Sections part 4).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    work_planes: BTreeMap<WorkPlaneId, WorkPlane>,
    #[serde(default)]
    next_work_plane: u32,
    /// The working plane the drawing tools use, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    active_work_plane: Option<WorkPlaneId>,
    /// Lamps and the light from outside (brief 69 part 3).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    lights: BTreeMap<LightId, Light>,
    #[serde(default)]
    next_light: u32,
    #[serde(default)]
    environment: Environment,
    #[serde(default)]
    render: RenderSettings,
    /// Hinge and Slide joints (Fit & Mechanisms part 1).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    joints: BTreeMap<JointId, Joint>,
    #[serde(default)]
    next_joint: u32,
    /// Tolerance modifiers on groups and components (Fit & Mechanisms
    /// part 4), and the document's profiles (None: the starting three).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    fits: BTreeMap<InstanceId, crate::fit::Fit>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    profiles: Option<Vec<crate::fit::Profile>>,
    /// Tolerance modifiers on single faces of a definition (part 4b).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    face_fits: BTreeMap<DefId, BTreeMap<FaceId, crate::fit::Fit>>,
    /// The document's tolerance (DECISIONS #42): one fixed distance, given
    /// to every definition's model.
    #[serde(default)]
    tol: prism_math::Tol,
    /// Instances glued to a face of the geometry they sit in (brief 62
    /// part A): that definition and the face.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    glued: BTreeMap<InstanceId, (DefId, FaceId)>,
    /// The openings glued instances cut now.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    openings: BTreeMap<InstanceId, Opening>,
}

/// An instance's name, tag and whether it is hidden (for files).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Attributes {
    pub hidden: bool,
    /// Shown in spite of a hidden tag.
    pub shown_anyway: bool,
    pub locked: bool,
    pub name: Option<String>,
    pub tags: BTreeSet<TagId>,
}

impl Default for Assembly {
    fn default() -> Self {
        Self::with_model(Model::new())
    }
}

impl Assembly {
    /// Only a root, holding `model`.
    pub fn with_model(model: Model) -> Self {
        let tol = model.tol();
        Self {
            defs: [(
                ROOT,
                Arc::new(Definition {
                    model,
                    instances: BTreeMap::new(),
                    name: None,
                    stack: None,
                    primitive: None,
                    wheel: None,
                    glue: None,
                }),
            )]
            .into(),
            next_def: 1,
            next_instance: 0,
            hidden: BTreeSet::new(),
            shown_anyway: BTreeSet::new(),
            names: BTreeMap::new(),
            on_tag: BTreeMap::new(),
            tags: BTreeMap::new(),
            next_tag: 0,
            materials: BTreeMap::new(),
            images: BTreeMap::new(),
            next_material: 0,
            painted: BTreeMap::new(),
            locked: BTreeSet::new(),
            sections: BTreeMap::new(),
            next_section: 0,
            active_section: None,
            work_planes: BTreeMap::new(),
            next_work_plane: 0,
            active_work_plane: None,
            lights: BTreeMap::new(),
            next_light: 0,
            environment: Default::default(),
            render: Default::default(),
            dimensions: BTreeMap::new(),
            next_dim: 0,
            dim_anchors: BTreeMap::new(),
            joints: BTreeMap::new(),
            next_joint: 0,
            fits: BTreeMap::new(),
            face_fits: BTreeMap::new(),
            profiles: None,
            tol,
            glued: BTreeMap::new(),
            openings: BTreeMap::new(),
        }
    }

    /// The document's tolerance (DECISIONS #42).
    pub fn tol(&self) -> prism_math::Tol {
        self.tol
    }

    /// Set the document's tolerance, on every definition's model (and its
    /// live features' base).
    pub fn set_tol(&mut self, tol: prism_math::Tol) {
        self.tol = tol;
        self.keep_tol();
    }

    /// Give the document's tolerance to any model that does not have it
    /// (one an edit built afresh): cheap when all already do.
    /// After a command: in every model it changed (`before` is the
    /// assembly before it), a curve another passes through partway parts
    /// there ([`prism_ops::sticky::part_crossed_curves`]), so Select and
    /// Erase see the same pieces whatever edit made the crossing.
    pub fn part_crossed_curves(&mut self, before: &Assembly) {
        for (id, d) in self.defs.iter_mut() {
            if before.defs.get(id).is_some_and(|b| Arc::ptr_eq(b, d)) {
                continue;
            }
            let mut m = d.model.clone();
            if prism_ops::sticky::part_crossed_curves(&mut m) {
                Arc::make_mut(d).model = m;
            }
        }
    }

    pub fn keep_tol(&mut self) {
        let tol = self.tol;
        for d in self.defs.values_mut() {
            let stale =
                d.model.tol() != tol || d.stack.as_ref().is_some_and(|s| s.base.tol() != tol);
            if stale {
                let d = Arc::make_mut(d);
                d.model.set_tol(tol);
                if let Some(st) = &mut d.stack {
                    st.base.set_tol(tol);
                }
            }
        }
    }

    /// The counters for new definitions and instances (for files).
    pub fn counters(&self) -> (u32, u32) {
        (self.next_def, self.next_instance)
    }

    /// An assembly from its parts (a file). Refused if they do not fit: no
    /// root, an instance of a missing definition, a definition inside
    /// itself, an id at or above its counter, or an instance id used twice.
    pub fn from_parts(
        defs: BTreeMap<DefId, Definition>,
        next_def: u32,
        next_instance: u32,
    ) -> Result<Assembly, String> {
        if !defs.contains_key(&ROOT) {
            return Err("no root definition".into());
        }
        let mut seen: BTreeSet<InstanceId> = BTreeSet::new();
        for (id, d) in &defs {
            if id.0 >= next_def {
                return Err(format!("definition {} is not below its counter", id.0));
            }
            for (i, inst) in &d.instances {
                if i.0 >= next_instance || !seen.insert(*i) {
                    return Err(format!(
                        "instance {} is repeated or not below its counter",
                        i.0
                    ));
                }
                if !defs.contains_key(&inst.def) || inst.def == ROOT {
                    return Err(format!("instance {} places a missing definition", i.0));
                }
                if !inst.transform.is_finite() {
                    return Err(format!("instance {} has no finite placement", i.0));
                }
            }
        }
        // No definition may contain itself, however deep.
        fn reaches(
            defs: &BTreeMap<DefId, Definition>,
            from: DefId,
            to: DefId,
            depth: usize,
        ) -> bool {
            if depth > defs.len() {
                return true;
            }
            defs.get(&from).is_some_and(|d| {
                d.instances
                    .values()
                    .any(|i| i.def == to || reaches(defs, i.def, to, depth + 1))
            })
        }
        if let Some(id) = defs.keys().find(|id| reaches(&defs, **id, **id, 0)) {
            return Err(format!("definition {} contains itself", id.0));
        }
        let tol = defs
            .get(&ROOT)
            .map_or_else(prism_math::Tol::default, |d| d.model.tol());
        Ok(Assembly {
            defs: defs.into_iter().map(|(k, v)| (k, Arc::new(v))).collect(),
            next_def,
            next_instance,
            hidden: BTreeSet::new(),
            shown_anyway: BTreeSet::new(),
            names: BTreeMap::new(),
            on_tag: BTreeMap::new(),
            tags: BTreeMap::new(),
            next_tag: 0,
            materials: BTreeMap::new(),
            images: BTreeMap::new(),
            next_material: 0,
            painted: BTreeMap::new(),
            locked: BTreeSet::new(),
            sections: BTreeMap::new(),
            next_section: 0,
            active_section: None,
            work_planes: BTreeMap::new(),
            next_work_plane: 0,
            active_work_plane: None,
            lights: BTreeMap::new(),
            next_light: 0,
            environment: Default::default(),
            render: Default::default(),
            dimensions: BTreeMap::new(),
            next_dim: 0,
            dim_anchors: BTreeMap::new(),
            joints: BTreeMap::new(),
            next_joint: 0,
            fits: BTreeMap::new(),
            face_fits: BTreeMap::new(),
            profiles: None,
            tol,
            glued: BTreeMap::new(),
            openings: BTreeMap::new(),
        })
    }

    /// Set the tags and each instance's name, tag and hidden flag (a file).
    /// Entries for instances or tags that do not exist are dropped.
    pub fn with_attributes(
        mut self,
        tags: BTreeMap<TagId, Tag>,
        next_tag: u32,
        attrs: BTreeMap<InstanceId, Attributes>,
    ) -> Assembly {
        self.next_tag = next_tag.max(tags.keys().next_back().map_or(0, |t| t.0 + 1));
        self.tags = tags;
        for (i, a) in attrs {
            if a.hidden {
                self.hidden.insert(i);
            }
            if a.shown_anyway {
                self.shown_anyway.insert(i);
            }
            if a.locked {
                self.locked.insert(i);
            }
            if let Some(n) = a.name {
                self.names.insert(i, n);
            }
            let on: BTreeSet<TagId> = a
                .tags
                .into_iter()
                .filter(|t| self.tags.contains_key(t))
                .collect();
            if !on.is_empty() {
                self.on_tag.insert(i, on);
            }
        }
        self.prune();
        self
    }

    /// Each instance's name, tag and hidden flag, where any is set.
    pub fn attributes(&self) -> BTreeMap<InstanceId, Attributes> {
        let mut out: BTreeMap<InstanceId, Attributes> = BTreeMap::new();
        for i in &self.hidden {
            out.entry(*i).or_default().hidden = true;
        }
        for i in &self.shown_anyway {
            out.entry(*i).or_default().shown_anyway = true;
        }
        for i in &self.locked {
            out.entry(*i).or_default().locked = true;
        }
        for (i, n) in &self.names {
            out.entry(*i).or_default().name = Some(n.clone());
        }
        for (i, t) in &self.on_tag {
            out.entry(*i).or_default().tags = t.clone();
        }
        out
    }

    /// The tags, and the counter for new ones (for files).
    pub fn tags(&self) -> (&BTreeMap<TagId, Tag>, u32) {
        (&self.tags, self.next_tag)
    }

    // ---------- hiding, names and tags (part 3) ----------

    /// Whether an instance is hidden on purpose.
    pub fn is_hidden(&self, i: InstanceId) -> bool {
        self.hidden.contains(&i)
    }

    /// Whether an instance is shown: not hidden, and not on a hidden tag
    /// (unless shown in spite of it).
    pub fn is_shown(&self, i: InstanceId) -> bool {
        !self.hidden.contains(&i) && (self.shown_anyway.contains(&i) || !self.on_hidden_tag(i))
    }

    /// Whether an instance is on a hidden tag.
    pub fn on_hidden_tag(&self, i: InstanceId) -> bool {
        self.on_tag.get(&i).is_some_and(|on| {
            on.iter()
                .any(|t| self.tags.get(t).is_some_and(|t| !t.visible))
        })
    }

    /// Whether an instance is shown in spite of a hidden tag.
    pub fn is_shown_anyway(&self, i: InstanceId) -> bool {
        self.shown_anyway.contains(&i)
    }

    pub fn name_of(&self, i: InstanceId) -> Option<&str> {
        self.names.get(&i).map(String::as_str)
    }

    /// The first tag an instance is on (by tag id).
    pub fn tag_of(&self, i: InstanceId) -> Option<TagId> {
        self.on_tag.get(&i).and_then(|t| t.iter().next().copied())
    }

    /// Every tag an instance is on, by tag id.
    pub fn tags_of(&self, i: InstanceId) -> Vec<TagId> {
        self.on_tag
            .get(&i)
            .map_or(Vec::new(), |t| t.iter().copied().collect())
    }

    pub fn tag(&self, t: TagId) -> Option<&Tag> {
        self.tags.get(&t)
    }

    /// Hide or show instances.
    /// Showing one on a hidden tag shows it in spite of the tag; hiding it
    /// again drops that.
    pub fn set_hidden(&mut self, instances: &BTreeSet<InstanceId>, hidden: bool) {
        for i in instances {
            if hidden {
                self.hidden.insert(*i);
                self.shown_anyway.remove(i);
            } else {
                self.hidden.remove(i);
                if self.on_hidden_tag(*i) {
                    self.shown_anyway.insert(*i);
                }
            }
        }
        self.prune();
    }

    /// Name an instance (an empty name clears it).
    /// Whether an instance is locked against edits.
    pub fn is_locked(&self, i: InstanceId) -> bool {
        self.locked.contains(&i)
    }

    /// Whether a path of instances (an open group) goes through a locked one.
    pub fn path_locked(&self, path: &[InstanceId]) -> bool {
        path.iter().any(|i| self.is_locked(*i))
    }

    // ---------- dimensions (Annotation & Sections part 2) ----------

    /// The dimensions, and the counter for new ones (for files).
    pub fn dimensions(&self) -> (&BTreeMap<DimId, Dimension>, u32) {
        (&self.dimensions, self.next_dim)
    }

    pub fn dimension(&self, id: DimId) -> Option<&Dimension> {
        self.dimensions.get(&id)
    }

    /// Set the dimensions from a file; unusable ones (not finite, or both
    /// points the same) are dropped.
    pub fn with_dimensions(mut self, dims: BTreeMap<DimId, Dimension>, next: u32) -> Self {
        self.dimensions = dims.into_iter().filter(|(_, d)| d.is_usable()).collect();
        self.next_dim = next.max(self.dimensions.keys().next_back().map_or(0, |k| k.0 + 1));
        self
    }

    /// Add a dimension. None if the points are not finite or are the same.
    pub fn add_dimension(&mut self, d: Dimension) -> Option<DimId> {
        if !d.is_usable() {
            return None;
        }
        let id = DimId(self.next_dim);
        self.next_dim += 1;
        self.dimensions.insert(id, d);
        Some(id)
    }

    /// Move a dimension's line to a new offset.
    pub fn move_dimension(&mut self, id: DimId, offset: DVec3) {
        if offset.is_finite()
            && let Some(d) = self.dimensions.get_mut(&id)
        {
            d.offset = offset;
        }
    }

    pub fn delete_dimension(&mut self, id: DimId) {
        self.dimensions.remove(&id);
        self.dim_anchors.remove(&id);
    }

    /// What the dimensions' ends are attached to (for files).
    pub fn dim_anchors(&self) -> &BTreeMap<DimId, [Option<Anchor>; 2]> {
        &self.dim_anchors
    }

    /// Set the anchors from a file.
    pub fn with_dim_anchors(mut self, anchors: BTreeMap<DimId, [Option<Anchor>; 2]>) -> Self {
        self.dim_anchors = anchors
            .into_iter()
            .filter(|(id, _)| self.dimensions.contains_key(id))
            .collect();
        self
    }

    /// Attach a dimension's ends (None leaves an end free).
    pub fn anchor_dimension(&mut self, id: DimId, a: Option<Anchor>, b: Option<Anchor>) {
        if !self.dimensions.contains_key(&id) {
            return;
        }
        if a.is_none() && b.is_none() {
            self.dim_anchors.remove(&id);
        } else {
            self.dim_anchors.insert(id, [a, b]);
        }
    }

    /// Where an anchor is now, in the world; None if its group or vertex
    /// is gone.
    fn anchor_at(&self, an: &Anchor) -> Option<DVec3> {
        let mut def = ROOT;
        let mut m = DAffine3::IDENTITY;
        for id in &an.path {
            let inst = self.def(def)?.instances.get(id)?;
            m *= inst.transform;
            def = inst.def;
        }
        let model = &self.def(def)?.model;
        model
            .has_vertex(an.vertex)
            .then(|| m.transform_point3(model.vertex(an.vertex)))
    }

    /// Move each attached dimension end to where its vertex is now (after
    /// an edit); an end whose vertex or group is gone is let go. The
    /// dimension line keeps its side and distance.
    pub fn follow_dimensions(&mut self) {
        let ids: Vec<DimId> = self.dim_anchors.keys().copied().collect();
        for id in ids {
            let (Some(mut d), Some(anchors)) = (
                self.dimensions.get(&id).copied(),
                self.dim_anchors.get(&id).cloned(),
            ) else {
                self.dim_anchors.remove(&id);
                continue;
            };
            let mut kept = anchors.clone();
            let mut ends = [d.a, d.b];
            for k in 0..2 {
                if let Some(an) = &anchors[k] {
                    match self.anchor_at(an) {
                        Some(p) => ends[k] = p,
                        None => kept[k] = None,
                    }
                }
            }
            if [d.a, d.b] != ends {
                let line = (ends[1] - ends[0]).normalize_or_zero();
                let offset = d.offset - line * d.offset.dot(line);
                if ends[0] != ends[1] && line != DVec3::ZERO && offset.is_finite() {
                    d.a = ends[0];
                    d.b = ends[1];
                    if offset.length() > 0.0 {
                        d.offset = offset;
                    }
                    self.dimensions.insert(id, d);
                }
            }
            if kept.iter().all(Option::is_none) {
                self.dim_anchors.remove(&id);
            } else {
                self.dim_anchors.insert(id, kept);
            }
        }
    }

    // ---------- section planes (Annotation & Sections part 1) ----------

    /// The section planes, and the counter for new ones (for files).
    pub fn sections(&self) -> (&BTreeMap<SectionId, Section>, u32) {
        (&self.sections, self.next_section)
    }

    pub fn section(&self, id: SectionId) -> Option<&Section> {
        self.sections.get(&id)
    }

    /// The plane that cuts now.
    pub fn active_section(&self) -> Option<(SectionId, &Section)> {
        let id = self.active_section?;
        self.sections.get(&id).map(|s| (id, s))
    }

    /// Set the planes from a file. A plane that is not a plane (a zero or
    /// unusable normal) is dropped; `active` must name one that is left.
    pub fn with_sections(
        mut self,
        sections: BTreeMap<SectionId, Section>,
        next: u32,
        active: Option<SectionId>,
    ) -> Self {
        self.sections = sections
            .into_iter()
            .filter_map(|(id, mut s)| {
                let n = s.normal.normalize_or_zero();
                (n != DVec3::ZERO && s.origin.is_finite()).then(|| {
                    // A unit normal is kept as it is (normalising it again
                    // would change its last digits and break exact round trips).
                    if (s.normal.length() - 1.0).abs() > 1e-12 {
                        s.normal = n;
                    }
                    (id, s)
                })
            })
            .collect();
        self.next_section = next.max(self.sections.keys().next_back().map_or(0, |k| k.0 + 1));
        self.active_section = active.filter(|a| self.sections.contains_key(a));
        self
    }

    /// Add a plane through `origin` whose normal points to the side that is
    /// cut away. It becomes the active one. None for an unusable normal.
    pub fn add_section(&mut self, origin: DVec3, normal: DVec3) -> Option<SectionId> {
        let n = normal.normalize_or_zero();
        if n == DVec3::ZERO || !origin.is_finite() {
            return None;
        }
        let id = SectionId(self.next_section);
        self.next_section += 1;
        let name = format!("Section {}", id.0 + 1);
        self.sections.insert(
            id,
            Section {
                name,
                origin,
                normal: n,
            },
        );
        self.active_section = Some(id);
        Some(id)
    }

    /// Move a plane's origin (it keeps its direction).
    pub fn move_section(&mut self, id: SectionId, origin: DVec3) {
        if origin.is_finite()
            && let Some(s) = self.sections.get_mut(&id)
        {
            s.origin = origin;
        }
    }

    /// Cut away the other side instead.
    pub fn flip_section(&mut self, id: SectionId) {
        if let Some(s) = self.sections.get_mut(&id) {
            s.normal = -s.normal;
        }
    }

    /// Make a plane the one that cuts, or stop any plane cutting.
    pub fn set_active_section(&mut self, id: SectionId, active: bool) {
        if !self.sections.contains_key(&id) {
            return;
        }
        if active {
            self.active_section = Some(id);
        } else if self.active_section == Some(id) {
            self.active_section = None;
        }
    }

    pub fn rename_section(&mut self, id: SectionId, name: &str) {
        let name = name.trim();
        if !name.is_empty()
            && let Some(s) = self.sections.get_mut(&id)
        {
            s.name = name.to_owned();
        }
    }

    pub fn delete_section(&mut self, id: SectionId) {
        self.sections.remove(&id);
        if self.active_section == Some(id) {
            self.active_section = None;
        }
    }

    // ---------- construction planes (Annotation & Sections part 4) ----------

    /// The construction planes, and the counter for new ones (for files).
    pub fn work_planes(&self) -> (&BTreeMap<WorkPlaneId, WorkPlane>, u32) {
        (&self.work_planes, self.next_work_plane)
    }

    pub fn work_plane(&self, id: WorkPlaneId) -> Option<&WorkPlane> {
        self.work_planes.get(&id)
    }

    /// The working plane the drawing tools use now.
    pub fn active_work_plane(&self) -> Option<(WorkPlaneId, &WorkPlane)> {
        let id = self.active_work_plane?;
        self.work_planes.get(&id).map(|p| (id, p))
    }

    /// Set the planes from a file. One with an unusable normal is dropped;
    /// `active` must name one that is left.
    pub fn with_work_planes(
        mut self,
        planes: BTreeMap<WorkPlaneId, WorkPlane>,
        next: u32,
        active: Option<WorkPlaneId>,
    ) -> Self {
        self.work_planes = planes
            .into_iter()
            .filter_map(|(id, mut p)| {
                let n = p.normal.normalize_or_zero();
                (n != DVec3::ZERO && p.origin.is_finite()).then(|| {
                    // A unit normal is kept as it is, so files round trip.
                    if (p.normal.length() - 1.0).abs() > 1e-12 {
                        p.normal = n;
                    }
                    (id, p)
                })
            })
            .collect();
        self.next_work_plane = next.max(self.work_planes.keys().next_back().map_or(0, |k| k.0 + 1));
        self.active_work_plane = active.filter(|a| self.work_planes.contains_key(a));
        self
    }

    /// Add a plane and make it the working plane. None if the normal is
    /// unusable.
    pub fn add_work_plane(&mut self, origin: DVec3, normal: DVec3) -> Option<WorkPlaneId> {
        let n = normal.normalize_or_zero();
        if n == DVec3::ZERO || !origin.is_finite() {
            return None;
        }
        let id = WorkPlaneId(self.next_work_plane);
        self.next_work_plane += 1;
        self.work_planes.insert(
            id,
            WorkPlane {
                name: format!("Plane {}", id.0 + 1),
                origin,
                normal: n,
            },
        );
        self.active_work_plane = Some(id);
        Some(id)
    }

    /// Move a plane's origin (it keeps its direction).
    pub fn move_work_plane(&mut self, id: WorkPlaneId, origin: DVec3) {
        if origin.is_finite()
            && let Some(p) = self.work_planes.get_mut(&id)
        {
            p.origin = origin;
        }
    }

    /// Make a plane the working plane, or stop it being one.
    pub fn set_active_work_plane(&mut self, id: WorkPlaneId, active: bool) {
        if !self.work_planes.contains_key(&id) {
            return;
        }
        if active {
            self.active_work_plane = Some(id);
        } else if self.active_work_plane == Some(id) {
            self.active_work_plane = None;
        }
    }

    pub fn rename_work_plane(&mut self, id: WorkPlaneId, name: &str) {
        let name = name.trim();
        if !name.is_empty()
            && let Some(p) = self.work_planes.get_mut(&id)
        {
            p.name = name.to_owned();
        }
    }

    pub fn delete_work_plane(&mut self, id: WorkPlaneId) {
        self.work_planes.remove(&id);
        if self.active_work_plane == Some(id) {
            self.active_work_plane = None;
        }
    }

    // ---------- lights (brief 69 part 3) ----------

    /// The lamps, and the counter for new ones (for files).
    pub fn lights(&self) -> (&BTreeMap<LightId, Light>, u32) {
        (&self.lights, self.next_light)
    }

    pub fn light(&self, id: LightId) -> Option<&Light> {
        self.lights.get(&id)
    }

    pub fn environment(&self) -> &Environment {
        &self.environment
    }

    pub fn render(&self) -> &RenderSettings {
        &self.render
    }

    pub fn set_render(&mut self, r: RenderSettings) {
        if r.sound() {
            self.render = r;
        }
    }

    /// Set them from a file. A lamp with an unusable number is dropped, as
    /// is a sky image the file has not got (give the images first).
    pub fn with_lights(
        mut self,
        lights: BTreeMap<LightId, Light>,
        next: u32,
        environment: Environment,
    ) -> Self {
        self.lights = lights;
        self.lights.retain(|_, l| l.sound());
        self.next_light = next.max(self.lights.keys().next_back().map_or(0, |k| k.0 + 1));
        self.set_environment(environment);
        self
    }

    /// Add a lamp; one without a name is named after its kind. None if a
    /// number in it is unusable.
    pub fn add_light(&mut self, mut light: Light) -> Option<LightId> {
        if !light.sound() {
            return None;
        }
        let id = LightId(self.next_light);
        self.next_light += 1;
        if light.name.trim().is_empty() {
            light.name = format!("{} {}", light.kind.name(), id.0 + 1);
        }
        self.lights.insert(id, light);
        Some(id)
    }

    pub fn edit_light(&mut self, id: LightId, light: Light) {
        if light.sound()
            && let Some(l) = self.lights.get_mut(&id)
        {
            *l = light;
        }
    }

    pub fn delete_light(&mut self, id: LightId) {
        self.lights.remove(&id);
    }

    pub fn set_environment(&mut self, mut e: Environment) {
        if e.image
            .as_ref()
            .is_some_and(|i| !self.images.contains_key(i))
        {
            e.image = None;
        }
        if !e.sound() {
            return;
        }
        let old = std::mem::replace(&mut self.environment, e).image;
        // A sky is big, and no use to a material.
        if let Some(i) = old
            && self.images.get(&i).is_some_and(|x| x.kind.is_light())
            && self.environment.image.as_ref() != Some(&i)
        {
            self.images.remove(&i);
        }
    }

    // ---------- joints (Fit & Mechanisms part 1) ----------

    /// The joints, and the counter for new ones (for files).
    pub fn joints(&self) -> (&BTreeMap<JointId, Joint>, u32) {
        (&self.joints, self.next_joint)
    }

    pub fn joint(&self, id: JointId) -> Option<&Joint> {
        self.joints.get(&id)
    }

    /// The joint naming `i` as one of its two parts, if any (for Rotate
    /// and Move to find, and for Remove Joint on a selected part).
    pub fn joint_of(&self, i: InstanceId) -> Option<(JointId, &Joint)> {
        self.joints
            .iter()
            .find(|(_, j)| j.a == i || j.b == i)
            .map(|(id, j)| (*id, j))
    }

    /// The parts that move with `moving`: everything joined to them, part
    /// to part, except across `through` (the joint the motion is about, so
    /// its other side stays put). A tree of joints moves its branch; a
    /// closed loop has no free side and moves as one. Includes `moving`.
    pub fn carried(
        &self,
        moving: &BTreeSet<InstanceId>,
        through: Option<JointId>,
    ) -> BTreeSet<InstanceId> {
        let mut out = moving.clone();
        loop {
            let before = out.len();
            for (id, j) in &self.joints {
                if Some(*id) == through {
                    continue;
                }
                if out.contains(&j.a) {
                    out.insert(j.b);
                }
                if out.contains(&j.b) {
                    out.insert(j.a);
                }
            }
            if out.len() == before {
                return out;
            }
        }
    }

    /// Set the joints from a file. One with an unusable axis, naming the
    /// same instance for both parts, or with a backwards limit (`max` less
    /// than `min`) is dropped.
    pub fn with_joints(mut self, joints: BTreeMap<JointId, Joint>, next: u32) -> Self {
        self.joints = joints
            .into_iter()
            .filter_map(|(id, mut j)| {
                let n = j.axis_dir.normalize_or_zero();
                if n == DVec3::ZERO || !j.axis_origin.is_finite() || j.a == j.b {
                    return None;
                }
                // A unit axis is kept as it is, so files round trip exactly.
                if (j.axis_dir.length() - 1.0).abs() > 1e-12 {
                    j.axis_dir = n;
                }
                j.min = Joint::usable_bound(j.min);
                j.max = Joint::usable_bound(j.max);
                if let (Some(lo), Some(hi)) = (j.min, j.max)
                    && lo > hi
                {
                    return None;
                }
                Some((id, j))
            })
            .collect();
        self.next_joint = next.max(self.joints.keys().next_back().map_or(0, |k| k.0 + 1));
        // A joint saved before it kept its zero: where it is now is zero.
        let zeros: Vec<(JointId, DAffine3)> = self
            .joints
            .iter()
            .filter(|(_, j)| j.zero.is_none())
            .filter_map(|(id, j)| {
                let (_, ia) = self.find_instance(j.a)?;
                let (_, ib) = self.find_instance(j.b)?;
                Some((*id, ia.transform.inverse() * ib.transform))
            })
            .collect();
        for (id, z) in zeros {
            if let Some(j) = self.joints.get_mut(&id) {
                j.zero = Some(z);
            }
        }
        self
    }

    /// Where a joint is now, from its zero: a Hinge's angle (radians,
    /// within a half turn either way), a Slide's distance, a Ball's tilt
    /// from its stem (radians); 0 for a Fixed joint.
    pub fn joint_value(&self, id: JointId) -> Option<f64> {
        let j = self.joints.get(&id)?;
        let (ctx, ia) = self.find_instance(j.a)?;
        let (_, ib) = self.find_instance(j.b)?;
        let w = self.def_world(ctx)?;
        // The second part's motion since its zero, in the first's frame.
        let d = ia.transform.inverse() * ib.transform * j.zero?.inverse();
        let to_a = (w * ia.transform).inverse();
        let axis = to_a.transform_vector3(j.axis_dir).normalize_or_zero();
        let origin = to_a.transform_point3(j.axis_origin);
        Some(match j.kind {
            JointKind::Hinge => {
                let q = DQuat::from_mat3(&d.matrix3);
                let a = 2.0 * q.xyz().dot(axis).atan2(q.w);
                // Into (-pi, pi].
                let tau = std::f64::consts::TAU;
                let a = a.rem_euclid(tau);
                if a > std::f64::consts::PI { a - tau } else { a }
            }
            JointKind::Slide => (d.transform_point3(origin) - origin).dot(axis),
            JointKind::Ball => d.transform_vector3(axis).angle_between(axis),
            JointKind::Fixed => 0.0,
        })
    }

    /// Where a Ball joint's stem points now, in the world: its stem as
    /// made, turned with the second part since.
    pub fn joint_stem(&self, id: JointId) -> Option<DVec3> {
        let j = self.joints.get(&id)?;
        let (ctx, ia) = self.find_instance(j.a)?;
        let (_, ib) = self.find_instance(j.b)?;
        let w = self.def_world(ctx)?;
        let m = w * ib.transform * j.zero?.inverse() * ia.transform.inverse() * w.inverse();
        Some(m.transform_vector3(j.axis_dir).normalize_or(j.axis_dir))
    }

    /// A joint's second part's motion since its zero, against its first
    /// part as it is now, in the world: where the joint has moved it.
    pub fn joint_motion(&self, id: JointId) -> Option<DAffine3> {
        let j = self.joints.get(&id)?;
        let (ctx, ia) = self.find_instance(j.a)?;
        let (_, ib) = self.find_instance(j.b)?;
        let w = self.def_world(ctx)?;
        Some(w * ib.transform * j.zero?.inverse() * ia.transform.inverse() * w.inverse())
    }

    // ---------- tolerances (Fit & Mechanisms part 4) ----------

    /// The document's machine and material profiles.
    pub fn profiles(&self) -> Vec<crate::fit::Profile> {
        self.profiles
            .clone()
            .unwrap_or_else(crate::fit::starting_profiles)
    }

    /// Whether the profiles are the starting three, unchanged (for files).
    pub fn own_profiles(&self) -> Option<&Vec<crate::fit::Profile>> {
        self.profiles.as_ref()
    }

    /// Change profile `k` (or add one at the end, `k` past the last).
    pub fn set_profile(&mut self, k: usize, p: crate::fit::Profile) {
        let mut all = self.profiles();
        if k < all.len() {
            all[k] = p;
        } else {
            all.push(p);
        }
        self.profiles = Some(all);
    }

    pub fn fits(&self) -> &BTreeMap<InstanceId, crate::fit::Fit> {
        &self.fits
    }

    pub fn fit(&self, i: InstanceId) -> Option<crate::fit::Fit> {
        self.fits.get(&i).copied()
    }

    /// Put a modifier on instances, or take theirs off (None).
    pub fn set_fit(&mut self, instances: &BTreeSet<InstanceId>, fit: Option<crate::fit::Fit>) {
        for i in instances {
            if self.find_instance(*i).is_none() {
                continue;
            }
            match fit {
                Some(f) => self.fits.insert(*i, f),
                None => self.fits.remove(i),
            };
        }
    }

    /// Set the modifiers and profiles from a file.
    pub fn with_fits(
        mut self,
        fits: BTreeMap<InstanceId, crate::fit::Fit>,
        profiles: Option<Vec<crate::fit::Profile>>,
    ) -> Self {
        self.fits = fits;
        self.profiles = profiles;
        self
    }

    /// Every definition's face modifiers.
    pub fn face_fits(&self) -> &BTreeMap<DefId, BTreeMap<FaceId, crate::fit::Fit>> {
        &self.face_fits
    }

    /// A face's modifier.
    pub fn face_fit(&self, def: DefId, f: FaceId) -> Option<crate::fit::Fit> {
        self.face_fits.get(&def)?.get(&f).copied()
    }

    /// Put a modifier on faces of `def`, or take theirs off (None).
    pub fn set_face_fit(
        &mut self,
        def: DefId,
        faces: &BTreeSet<FaceId>,
        fit: Option<crate::fit::Fit>,
    ) {
        let Some(d) = self.def(def) else {
            return;
        };
        let live: Vec<FaceId> = faces
            .iter()
            .copied()
            .filter(|f| d.model.face(*f).is_some())
            .collect();
        let map = self.face_fits.entry(def).or_default();
        for f in live {
            match fit {
                Some(x) => map.insert(f, x),
                None => map.remove(&f),
            };
        }
        if map.is_empty() {
            self.face_fits.remove(&def);
        }
    }

    /// Set the face modifiers from a file.
    pub fn with_face_fits(
        mut self,
        face_fits: BTreeMap<DefId, BTreeMap<FaceId, crate::fit::Fit>>,
    ) -> Self {
        self.face_fits = face_fits;
        self
    }

    /// The copy made on export (PLAN 1.15). First each definition's faces
    /// with a modifier are moved along their normals (every copy of a
    /// component alike: it is the component's own geometry). Then each
    /// group or component with a modifier is grown, shrunk, scaled or
    /// relieved by its profile's amount, its own geometry only (groups
    /// inside it are left as drawn); a component with a modifier gets a
    /// copy of its own. Also says how many parts could not be changed
    /// (not closed solids, or a face that would not move): they are left
    /// as drawn.
    pub fn compensated(&self) -> (Assembly, usize) {
        let mut out = self.clone();
        let mut failed = 0;
        let profiles = self.profiles();
        for (def, faces) in &self.face_fits {
            let Some(model) = self.def(*def).map(|d| d.model.clone()) else {
                continue;
            };
            let moves: Vec<(FaceId, f64)> = faces
                .iter()
                .filter_map(|(f, fit)| Some((*f, fit.amounts(profiles.get(fit.profile)?).0)))
                .collect();
            match prism_ops::compensate::offset_faces(&model, &moves) {
                Ok(m) => {
                    if let Some(d) = out.def_mut_live(*def) {
                        d.model = m;
                    }
                }
                Err(_) => failed += 1,
            }
        }
        for (i, fit) in &self.fits {
            let Some((parent, inst)) = self.find_instance(*i) else {
                continue;
            };
            let Some(p) = profiles.get(fit.profile) else {
                continue;
            };
            let (d, k) = fit.amounts(p);
            let Some(model) = out.def(inst.def).map(|d| d.model.clone()) else {
                continue;
            };
            let made = if fit.kind == crate::fit::FitKind::DogBone {
                prism_ops::compensate::dog_bone(&model, p.tool / 2.0)
            } else {
                prism_ops::compensate::offset_body(&model, d)
            };
            let mut m = match made {
                Ok(m) => m,
                Err(_) => {
                    failed += 1;
                    continue;
                }
            };
            if k != 1.0 {
                let pts: Vec<DVec3> = m.vertices().map(|(_, p)| p).collect();
                if let Some((lo, hi)) = pts
                    .iter()
                    .map(|p| (*p, *p))
                    .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
                {
                    let c = (lo + hi) / 2.0;
                    let s = DAffine3::from_translation(c)
                        * DAffine3::from_scale(DVec3::splat(k))
                        * DAffine3::from_translation(-c);
                    prism_ops::transform::affine(&mut m, &s);
                }
            }
            let Some(def) = out.copy_def(inst.def) else {
                continue;
            };
            if let Some(d) = out.def_mut_live(def) {
                d.model = m;
            }
            if let Some(d) = out.def_mut_live(parent)
                && let Some(x) = d.instances.get_mut(i)
            {
                x.def = def;
            }
        }
        (out, failed)
    }

    /// A copy for Check Fit (Fit & Mechanisms part 5): `materials` added,
    /// and each `(instance, face)` painted with the one at its index, on
    /// both sides. Each instance named gets a copy of its own definition,
    /// so other copies of a component stay as they are.
    pub fn painted_copy(
        &self,
        faces: &BTreeMap<(InstanceId, FaceId), usize>,
        materials: &[crate::Material],
    ) -> Assembly {
        let mut out = self.clone();
        let ids: Vec<MaterialId> = materials
            .iter()
            .map(|m| out.add_material(m.clone()))
            .collect();
        let mut by_part: BTreeMap<InstanceId, Vec<(FaceId, MaterialId)>> = BTreeMap::new();
        for ((i, f), k) in faces {
            if let Some(m) = ids.get(*k) {
                by_part.entry(*i).or_default().push((*f, *m));
            }
        }
        for (i, paint) in by_part {
            let Some((parent, inst)) = self.find_instance(i) else {
                continue;
            };
            let Some(def) = out.copy_def(inst.def) else {
                continue;
            };
            if let Some(d) = out.def_mut_live(def) {
                for (f, m) in paint {
                    d.model.edit_face(f, |face| {
                        face.paint.front = Some(m);
                        face.paint.back = Some(m);
                    });
                }
            }
            if let Some(d) = out.def_mut_live(parent)
                && let Some(x) = d.instances.get_mut(&i)
            {
                x.def = def;
            }
        }
        out
    }

    /// A definition's coordinates in the world (for the joints' own,
    /// which are in the world).
    pub fn def_world_of(&self, def: DefId) -> Option<DAffine3> {
        self.def_world(def)
    }

    /// A new joint between `a` and `b`, two different instances of `ctx`,
    /// about the axis through `origin` along `dir`. None if `a` and `b`
    /// are not two different instances of the same group, or the axis is
    /// unusable. No limit either side, not stopped.
    pub fn add_joint(
        &mut self,
        ctx: DefId,
        kind: JointKind,
        a: InstanceId,
        b: InstanceId,
        origin: DVec3,
        dir: DVec3,
    ) -> Option<JointId> {
        let n = dir.normalize_or_zero();
        if a == b || n == DVec3::ZERO || !origin.is_finite() {
            return None;
        }
        let def = self.def(ctx)?;
        let (Some(ia), Some(ib)) = (def.instances.get(&a), def.instances.get(&b)) else {
            return None;
        };
        let zero = Some(ia.transform.inverse() * ib.transform);
        let id = JointId(self.next_joint);
        self.next_joint += 1;
        self.joints.insert(
            id,
            Joint {
                a,
                b,
                axis_origin: origin,
                axis_dir: n,
                kind,
                min: None,
                max: None,
                stopped: false,
                zero,
            },
        );
        Some(id)
    }

    /// Set or clear one of a joint's two bounds (`true` for `max`, `false`
    /// for `min`); `None` clears it. The other bound is unchanged.
    pub fn set_joint_bound(&mut self, id: JointId, max: bool, value: Option<f64>) {
        let Some(j) = self.joints.get_mut(&id) else {
            return;
        };
        let value = Joint::usable_bound(value);
        // A Ball's one limit is its cone (`max`, how far it tilts either
        // way, at most a half turn); a Fixed joint has none.
        let (max, value) = match j.kind {
            JointKind::Fixed => return,
            JointKind::Ball if !max => return,
            JointKind::Ball => (true, value.map(|v| v.abs().min(std::f64::consts::PI))),
            _ => (max, value),
        };
        if max {
            j.max = value;
        } else {
            j.min = value;
        }
        // A bound dragged past the other is refused, not swapped: the
        // other bound is left as it was instead of flipping meaning.
        if let (Some(lo), Some(hi)) = (j.min, j.max)
            && lo > hi
        {
            if max {
                j.max = None;
            } else {
                j.min = None;
            }
        }
    }

    pub fn set_joint_stopped(&mut self, id: JointId, stopped: bool) {
        if let Some(j) = self.joints.get_mut(&id) {
            j.stopped = stopped;
        }
    }

    pub fn delete_joint(&mut self, id: JointId) {
        self.joints.remove(&id);
    }

    /// Lock or unlock instances (anywhere: instance ids are unique).
    pub fn set_locked(&mut self, instances: &BTreeSet<InstanceId>, locked: bool) {
        let alive: BTreeSet<InstanceId> = self
            .defs
            .values()
            .flat_map(|d| d.instances.keys().copied())
            .collect();
        for i in instances.iter().filter(|i| alive.contains(i)) {
            if locked {
                self.locked.insert(*i);
            } else {
                self.locked.remove(i);
            }
        }
    }

    pub fn set_name(&mut self, i: InstanceId, name: &str) {
        let name = name.trim();
        if name.is_empty() {
            self.names.remove(&i);
        } else {
            self.names.insert(i, name.to_owned());
        }
        self.prune();
    }

    /// A new, shown tag with a free name. Returns it.
    pub fn add_tag(&mut self, name: &str) -> TagId {
        let base = name.trim();
        let base = if base.is_empty() { "Tag" } else { base };
        let taken = |n: &str| self.tags.values().any(|t| t.name == n);
        let name = if taken(base) {
            (2..)
                .map(|k| format!("{base} {k}"))
                .find(|n| !taken(n))
                .unwrap_or_default()
        } else {
            base.to_owned()
        };
        let id = TagId(self.next_tag);
        self.next_tag += 1;
        self.tags.insert(
            id,
            Tag {
                name,
                visible: true,
            },
        );
        id
    }

    /// Rename a tag (refused if empty or taken).
    pub fn rename_tag(&mut self, t: TagId, name: &str) -> bool {
        let name = name.trim();
        if name.is_empty() || self.tags.iter().any(|(id, x)| *id != t && x.name == name) {
            return false;
        }
        match self.tags.get_mut(&t) {
            Some(x) => {
                x.name = name.to_owned();
                true
            }
            None => false,
        }
    }

    /// Show or hide a tag.
    pub fn set_tag_visible(&mut self, t: TagId, visible: bool) {
        if let Some(x) = self.tags.get_mut(&t) {
            x.visible = visible;
        }
    }

    /// Put instances on a tag (None: on no tag).
    pub fn set_tag(&mut self, instances: &BTreeSet<InstanceId>, tag: Option<TagId>) {
        for i in instances {
            match tag.filter(|t| self.tags.contains_key(t)) {
                Some(t) => {
                    self.on_tag.insert(*i, [t].into());
                }
                None => {
                    self.on_tag.remove(i);
                }
            }
        }
        self.prune();
    }

    /// Put instances on a tag too (`on`), or take them off it, leaving
    /// their other tags.
    pub fn tag_on(&mut self, instances: &BTreeSet<InstanceId>, tag: TagId, on: bool) {
        if !self.tags.contains_key(&tag) {
            return;
        }
        for i in instances {
            if on {
                self.on_tag.entry(*i).or_default().insert(tag);
            } else if let Some(t) = self.on_tag.get_mut(i) {
                t.remove(&tag);
                if t.is_empty() {
                    self.on_tag.remove(i);
                }
            }
        }
        self.prune();
    }

    /// Give instances exactly these tags.
    pub fn set_tags(&mut self, instances: &BTreeSet<InstanceId>, tags: &BTreeSet<TagId>) {
        let on: BTreeSet<TagId> = tags
            .iter()
            .copied()
            .filter(|t| self.tags.contains_key(t))
            .collect();
        for i in instances {
            if on.is_empty() {
                self.on_tag.remove(i);
            } else {
                self.on_tag.insert(*i, on.clone());
            }
        }
        self.prune();
    }

    /// How many instances are on a tag.
    pub fn on_tag_count(&self, t: TagId) -> usize {
        self.on_tag.values().filter(|x| x.contains(&t)).count()
    }

    pub fn root(&self) -> &Definition {
        &self.defs[&ROOT]
    }

    pub fn def(&self, id: DefId) -> Option<&Definition> {
        self.defs.get(&id).map(|d| &**d)
    }

    /// The definition as shared between undo steps: the same `Arc` means
    /// not changed since (what a cache of its drawing keys on).
    pub fn def_shared(&self, id: DefId) -> Option<&Arc<Definition>> {
        self.defs.get(&id)
    }

    pub fn defs(&self) -> impl Iterator<Item = (DefId, &Definition)> + '_ {
        self.defs.iter().map(|(id, d)| (*id, &**d))
    }

    /// The definition, copied first if an undo step shares it.
    /// For a change to the definition's geometry the live features do not
    /// know about: they are baked into it first, so nothing is lost or put
    /// out of step. Use `def_mut_live` for what leaves the geometry alone.
    pub fn def_mut(&mut self, id: DefId) -> Option<&mut Definition> {
        let d = self.def_mut_live(id)?;
        d.stack = None;
        Some(d)
    }

    /// The definition, copied first if an undo step shares it, with its
    /// live features kept: for changes to its instances or name, or to
    /// geometry the caller also applies to the stack's base.
    pub fn def_mut_live(&mut self, id: DefId) -> Option<&mut Definition> {
        self.defs.get_mut(&id).map(Arc::make_mut)
    }

    // ---------- live features (Inspector part 2) ----------

    /// Round `edges` of the body in `ctx` as a live feature. The edges are
    /// those of the model as drawn, which is the base with the features so
    /// far applied. Changes nothing when the kernel refuses.
    pub fn round_live(
        &mut self,
        ctx: DefId,
        edges: &BTreeSet<EdgeId>,
        size: f64,
        fillet: bool,
    ) -> bool {
        let Some(d) = self.def_mut_live(ctx) else {
            return false;
        };
        let refs: Vec<EdgeRef> = edges
            .iter()
            .filter_map(|e| EdgeRef::of(&d.model, *e))
            .collect();
        if refs.len() != edges.len() {
            return false;
        }
        let mut stack = d
            .stack
            .clone()
            .unwrap_or_else(|| Stack::new(d.model.clone()));
        let model = stack.push_on(
            &d.model,
            Feature::Round {
                edges: refs,
                size,
                fillet,
                broken: false,
            },
        );
        if stack.features.last().is_some_and(Feature::is_broken) {
            return false;
        }
        d.model = model;
        d.stack = Some(stack);
        true
    }

    /// Loft through `sides` (or fill inside them) as a live feature (brief
    /// 66 part 4): moving a section runs it again. False, and nothing
    /// changes, if it does not fit.
    pub fn loft_live(
        &mut self,
        ctx: DefId,
        sides: &[Vec<EdgeId>],
        preset: prism_ops::sides::Preset,
        starts: &[Option<f64>],
        guides: &[prism_ops::sides::Guide],
    ) -> bool {
        let Some(d) = self.def_mut_live(ctx) else {
            return false;
        };
        let refs: Option<Vec<Vec<EdgeRef>>> = sides
            .iter()
            .map(|side| side.iter().map(|e| EdgeRef::of(&d.model, *e)).collect())
            .collect();
        let Some(refs) = refs else {
            return false;
        };
        let mut stack = d
            .stack
            .clone()
            .unwrap_or_else(|| Stack::new(d.model.clone()));
        let model = stack.push_on(
            &d.model,
            Feature::Loft {
                sides: refs,
                preset,
                starts: starts.to_vec(),
                guides: guides.to_vec(),
                broken: false,
            },
        );
        if stack.features.last().is_some_and(Feature::is_broken) {
            return false;
        }
        d.model = model;
        d.stack = Some(stack);
        true
    }

    /// Smooth the closed body `faces` make (brief 67 part 2): the faces go,
    /// and a live feature keeps them as the control cage of the smooth body
    /// that takes their place. False, and nothing changes, if they do not
    /// make a cage or it does not smooth to a solid.
    pub fn smooth_live(&mut self, ctx: DefId, faces: &BTreeSet<FaceId>) -> bool {
        let Some(d) = self.def_mut_live(ctx) else {
            return false;
        };
        let Ok(cage) = prism_ops::subd::cage_mesh(&d.model, faces) else {
            return false;
        };
        let mut next = d.clone();
        let targets = crate::stack::Targets {
            faces: faces.clone(),
            ..Default::default()
        };
        next.edit_direct(Some(targets), |m| prism_ops::subd::remove_cage(m, faces));
        let mut stack = next
            .stack
            .clone()
            .unwrap_or_else(|| Stack::new(next.model.clone()));
        let model = stack.push_on(
            &next.model,
            Feature::Smooth {
                cage,
                broken: false,
            },
        );
        if stack.features.last().is_some_and(Feature::is_broken) {
            return false;
        }
        d.model = model;
        d.stack = Some(stack);
        true
    }

    /// Move the `points` of a live smooth's cage by `m` (in the body's own
    /// coordinates) and run the features again. A move after which the
    /// cage does not smooth to a solid is not taken.
    pub fn move_smooth_cage(
        &mut self,
        def: DefId,
        index: usize,
        points: &BTreeSet<usize>,
        m: &DAffine3,
    ) -> bool {
        let Some(d) = self.def_mut_live(def) else {
            return false;
        };
        let Some(stack) = &d.stack else {
            return false;
        };
        let mut next = stack.clone();
        let Some(Feature::Smooth { cage, .. }) = next.features.get_mut(index) else {
            return false;
        };
        if points.is_empty() || points.iter().any(|&i| i >= cage.pts.len()) {
            return false;
        }
        for &i in points {
            cage.pts[i] = m.transform_point3(cage.pts[i]);
        }
        let model = next.evaluate();
        if next.features[index].is_broken() {
            return false;
        }
        d.model = model;
        d.stack = Some(next);
        true
    }

    /// Shell or thicken the bodies of `faces`, leaving `open` open, and
    /// keep it live (like a round). False, and nothing changes, if the
    /// kernel refuses.
    pub fn shell_live(
        &mut self,
        ctx: DefId,
        faces: &BTreeSet<FaceId>,
        open: &BTreeSet<FaceId>,
        thickness: f64,
    ) -> bool {
        let Some(d) = self.def_mut_live(ctx) else {
            return false;
        };
        let refs = |set: &BTreeSet<FaceId>| -> Option<Vec<FaceRef>> {
            set.iter().map(|f| FaceRef::of(&d.model, *f)).collect()
        };
        let (Some(faces), Some(open)) = (refs(faces), refs(open)) else {
            return false;
        };
        let mut stack = d
            .stack
            .clone()
            .unwrap_or_else(|| Stack::new(d.model.clone()));
        let model = stack.push_on(
            &d.model,
            Feature::Shell {
                faces,
                open,
                thickness,
                rims: Vec::new(),
                broken: false,
            },
        );
        if stack.features.last().is_some_and(Feature::is_broken) {
            return false;
        }
        d.model = model;
        d.stack = Some(stack);
        true
    }

    /// Change a live feature's size and run the features again.
    pub fn set_feature_size(&mut self, def: DefId, index: usize, new: f64) -> bool {
        let Some(d) = self.def_mut_live(def) else {
            return false;
        };
        let Some(stack) = &mut d.stack else {
            return false;
        };
        let mut next = stack.clone();
        match next.features.get_mut(index) {
            Some(Feature::Round { size, .. }) => *size = new,
            Some(Feature::Shell { thickness, .. }) => *thickness = new,
            _ => return false,
        }
        // A size the kernel refuses is not taken.
        let model = next.evaluate();
        if next.features[index].is_broken() {
            return false;
        }
        d.model = model;
        d.stack = Some(next);
        true
    }

    /// Move and stretch a live boolean's second solid, and run the features
    /// again. A change that breaks the shape is not taken.
    pub fn set_cutter(&mut self, def: DefId, index: usize, min: DVec3, max: DVec3) -> bool {
        let Some(d) = self.def_mut_live(def) else {
            return false;
        };
        let Some(stack) = &mut d.stack else {
            return false;
        };
        let mut next = stack.clone();
        if !next
            .features
            .get_mut(index)
            .is_some_and(|f| f.tool_box() != Some((min, max)) && f.set_tool_box(min, max))
        {
            return false;
        }
        let model = next.evaluate();
        if next.features[index].is_broken() {
            return false;
        }
        d.model = model;
        d.stack = Some(next);
        true
    }

    /// Point a live round at other edges and run the features again. Edges
    /// that are not there, or a result the kernel refuses, change nothing.
    pub fn set_feature_edges(&mut self, def: DefId, index: usize, edges: &[EdgeRef]) -> bool {
        let Some(d) = self.def_mut_live(def) else {
            return false;
        };
        let Some(stack) = &mut d.stack else {
            return false;
        };
        let mut next = stack.clone();
        if !next.set_edges(index, edges) {
            return false;
        }
        let model = next.evaluate();
        if next.features[index].is_broken() {
            return false;
        }
        d.model = model;
        d.stack = Some(next);
        true
    }

    /// Choose how the wall at one open boundary of a live shell ends (brief
    /// 49 part 3), and run the features again. A style the kernel refuses is
    /// not taken. `None` hands the boundary back to the program.
    pub fn set_rim_style(
        &mut self,
        def: DefId,
        index: usize,
        edge: &EdgeRef,
        style: Option<prism_ops::shelling::RimStyle>,
    ) -> bool {
        let Some(d) = self.def_mut_live(def) else {
            return false;
        };
        let Some(stack) = &mut d.stack else {
            return false;
        };
        let mut next = stack.clone();
        if !next.set_rim(index, edge, style) {
            return false;
        }
        let model = next.evaluate();
        if next.features[index].is_broken() {
            return false;
        }
        d.model = model;
        d.stack = Some(next);
        true
    }

    /// Make a live boolean another kind and run the features again. A kind
    /// that breaks the shape (nothing left, say) is not taken.
    pub fn set_bool_kind(&mut self, def: DefId, index: usize, op: BoolKind) -> bool {
        let Some(d) = self.def_mut_live(def) else {
            return false;
        };
        let Some(stack) = &mut d.stack else {
            return false;
        };
        let mut next = stack.clone();
        if !next
            .features
            .get_mut(index)
            .is_some_and(|f| f.set_bool_kind(op))
        {
            return false;
        }
        let model = next.evaluate();
        if next.features[index].is_broken() {
            return false;
        }
        d.model = model;
        d.stack = Some(next);
        true
    }

    /// Take a live feature off and run the rest again.
    pub fn remove_feature(&mut self, def: DefId, index: usize) -> bool {
        let Some(d) = self.def_mut_live(def) else {
            return false;
        };
        let Some(stack) = &mut d.stack else {
            return false;
        };
        if index >= stack.features.len() {
            return false;
        }
        stack.features.remove(index);
        d.model = stack.evaluate();
        if stack.features.is_empty() {
            d.stack = None;
        }
        true
    }

    /// Bake one feature (and the ones before it).
    pub fn explode_feature(&mut self, def: DefId, index: usize) -> bool {
        let Some(d) = self.def_mut_live(def) else {
            return false;
        };
        let Some(stack) = &d.stack else {
            return false;
        };
        if index >= stack.features.len() {
            return false;
        }
        let next = stack.explode(index);
        d.model = next.base.clone();
        d.stack = None;
        if !next.features.is_empty() {
            let mut next = next;
            d.model = next.evaluate();
            d.stack = Some(next);
        }
        true
    }

    /// Turn the live features into plain geometry.
    pub fn bake(&mut self, def: DefId) -> bool {
        match self.def_mut_live(def) {
            Some(d) if d.stack.is_some() => {
                d.stack = None;
                true
            }
            _ => false,
        }
    }

    /// Whether two assemblies share this definition (not a copy of it).
    pub fn shares(&self, other: &Assembly, id: DefId) -> bool {
        match (self.defs.get(&id), other.defs.get(&id)) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }

    /// The definition a path of instances leads to (the root for none).
    pub fn context_def(&self, path: &[InstanceId]) -> Option<DefId> {
        let mut def = ROOT;
        for id in path {
            def = self.def(def)?.instances.get(id)?.def;
        }
        Some(def)
    }

    /// Move the instance at the end of `path` into the definition `into`
    /// leads to (the root for none), keeping it where it is in the world.
    /// Refused (false) into itself or anything inside it, into where it
    /// already is, or for a path that is not there.
    pub fn move_into(&mut self, path: &[InstanceId], into: &[InstanceId]) -> bool {
        let Some((&i, parent)) = path.split_last() else {
            return false;
        };
        if into.starts_with(path) {
            return false;
        }
        let (Some(from), Some(to)) = (self.context_def(parent), self.context_def(into)) else {
            return false;
        };
        let Some(inst) = self.def(from).and_then(|d| d.instances.get(&i)).cloned() else {
            return false;
        };
        if from == to || to == inst.def || self.def_contains(inst.def, to) {
            return false;
        }
        let (Some(w_from), Some(w_to)) = (self.world_of(parent), self.world_of(into)) else {
            return false;
        };
        let transform = w_to.inverse() * w_from * inst.transform;
        if !transform.is_finite() {
            return false;
        }
        if let Some(d) = self.def_mut_live(from) {
            d.instances.remove(&i);
        }
        if let Some(d) = self.def_mut_live(to) {
            d.instances.insert(
                i,
                Instance {
                    def: inst.def,
                    transform,
                },
            );
        }
        self.prune();
        true
    }

    /// Whether definition `a` places `b`, however deep.
    pub fn def_contains(&self, a: DefId, b: DefId) -> bool {
        let mut seen = BTreeSet::new();
        let mut todo = vec![a];
        while let Some(d) = todo.pop() {
            if !seen.insert(d) {
                continue;
            }
            for inst in self.def(d).into_iter().flat_map(|x| x.instances.values()) {
                if inst.def == b {
                    return true;
                }
                todo.push(inst.def);
            }
        }
        false
    }

    /// From the coordinates inside a path to the world.
    pub fn world_of(&self, path: &[InstanceId]) -> Option<DAffine3> {
        let mut def = ROOT;
        let mut m = DAffine3::IDENTITY;
        for id in path {
            let inst = self.def(def)?.instances.get(id)?;
            m *= inst.transform;
            def = inst.def;
        }
        Some(m)
    }

    /// Every instance in the world, parents before children.
    pub fn placed(&self) -> Vec<Placed> {
        self.placed_where(|_| true)
    }

    /// The shown instances (a hidden instance hides what is inside it).
    pub fn placed_visible(&self) -> Vec<Placed> {
        self.placed_where(|i| self.is_shown(i))
    }

    fn placed_where(&self, keep: impl Fn(InstanceId) -> bool) -> Vec<Placed> {
        let mut out = Vec::new();
        let mut stack = vec![(Vec::new(), ROOT, DAffine3::IDENTITY)];
        while let Some((path, def, world)) = stack.pop() {
            let Some(d) = self.def(def) else { continue };
            for (id, inst) in d.instances.iter().rev() {
                if !keep(*id) {
                    continue;
                }
                let mut p = path.clone();
                p.push(*id);
                stack.push((p, inst.def, world * inst.transform));
            }
            if !path.is_empty() {
                out.push(Placed { path, def, world });
            }
        }
        out
    }

    /// Everything as one model in world coordinates, groups placed and
    /// added beside the root's geometry, not joined (mesh export).
    pub fn flattened(&self) -> Model {
        let mut out = self.root().model.clone();
        for p in self.placed() {
            if let Some(d) = self.def(p.def) {
                let mut m = d.model.clone();
                transform::affine(&mut m, &p.world);
                out.append(&m);
            }
        }
        out
    }

    /// A definition's geometry and everything inside it, in its own axes,
    /// as one model (the Components window's preview while placing).
    pub fn def_flattened(&self, def: DefId) -> Option<Model> {
        let top = self.def(def)?;
        let mut out = top.model.clone();
        let mut stack: Vec<(DefId, DAffine3)> = top
            .instances
            .values()
            .map(|i| (i.def, i.transform))
            .collect();
        while let Some((d, t)) = stack.pop() {
            let Some(x) = self.def(d) else { continue };
            let mut m = x.model.clone();
            transform::affine(&mut m, &t);
            out.append(&m);
            stack.extend(x.instances.values().map(|i| (i.def, t * i.transform)));
        }
        Some(out)
    }

    /// What is shown as one model in world coordinates (mesh export),
    /// groups' materials on their Default faces.
    pub fn flattened_visible(&self) -> Model {
        let mut out = self.root().model.clone();
        for p in self.placed_visible() {
            if let Some(d) = self.def(p.def) {
                let mut m = d.model.clone();
                // As shown: the group's material on Default sides, and
                // textures placed in the group's own coordinates (so they
                // travel with it).
                let group = p.path.iter().rev().find_map(|i| self.painted_with(*i));
                let ids: Vec<prism_topo::FaceId> = m.faces().map(|(id, _)| id).collect();
                for f in ids {
                    m.edit_face(f, |x| {
                        x.paint.front = x.paint.front.or(group);
                        x.paint.back = x.paint.back.or(group);
                        if x.paint.front.is_some() || x.paint.back.is_some() {
                            x.paint.uv = x.texture_frame();
                        }
                    });
                }
                transform::affine(&mut m, &p.world);
                out.append(&m);
            }
        }
        out
    }

    /// Whether there are any groups.
    pub fn has_instances(&self) -> bool {
        !self.root().instances.is_empty()
    }

    fn new_def(&mut self, mut def: Definition) -> DefId {
        let id = DefId(self.next_def);
        self.next_def += 1;
        def.model.set_tol(self.tol);
        if let Some(st) = &mut def.stack {
            st.base.set_tol(self.tol);
        }
        self.defs.insert(id, Arc::new(def));
        id
    }

    fn new_instance(&mut self) -> InstanceId {
        let id = InstanceId(self.next_instance);
        self.next_instance += 1;
        id
    }

    /// The id the next new instance gets.
    pub fn next_instance(&self) -> InstanceId {
        InstanceId(self.next_instance)
    }

    /// Keep id counters from going back (after undo): no id is handed out
    /// twice. Definitions are only copied where a counter is behind.
    pub fn keep_counters_from(&mut self, newer: &Assembly) {
        self.next_material = self.next_material.max(newer.next_material);
        self.next_section = self.next_section.max(newer.next_section);
        self.next_work_plane = self.next_work_plane.max(newer.next_work_plane);
        self.next_light = self.next_light.max(newer.next_light);
        self.next_dim = self.next_dim.max(newer.next_dim);
        self.next_def = self.next_def.max(newer.next_def);
        self.next_instance = self.next_instance.max(newer.next_instance);
        for (id, d) in &newer.defs {
            let c = d.model.counters();
            if let Some(mine) = self.defs.get_mut(id)
                && mine.model.counters() != c
            {
                Arc::make_mut(mine).model.keep_counters_at_least(c);
            }
        }
    }

    /// A deep copy of a definition, nested groups included, as new
    /// definitions (DECISIONS #22).
    fn copy_def(&mut self, id: DefId) -> Option<DefId> {
        let d = self.def(id)?.clone();
        let mut instances = BTreeMap::new();
        for inst in d.instances.values() {
            // A component inside stays the same component.
            let def = if self.def(inst.def)?.is_component() {
                inst.def
            } else {
                self.copy_def(inst.def)?
            };
            let new = self.new_instance();
            instances.insert(
                new,
                Instance {
                    def,
                    transform: inst.transform,
                },
            );
        }
        Some(self.new_def(Definition {
            model: d.model,
            instances,
            name: d.name,
            stack: d.stack,
            primitive: None,
            wheel: None,
            glue: None,
        }))
    }

    /// The first free component name from `base` ("Box", "Box#2", ...).
    pub fn free_name(&self, base: &str) -> String {
        let base = base.split('#').next().unwrap_or(base).trim();
        let base = if base.is_empty() { "Component" } else { base };
        let taken = |n: &str| self.defs().any(|(_, d)| d.name.as_deref() == Some(n));
        if !taken(base) {
            return base.to_owned();
        }
        (2..)
            .map(|k| format!("{base}#{k}"))
            .find(|n| !taken(n))
            .unwrap_or_default()
    }

    /// The components, by name.
    pub fn components(&self) -> Vec<(DefId, &str)> {
        let mut out: Vec<(DefId, &str)> = self
            .defs()
            .filter_map(|(id, d)| d.name.as_deref().map(|n| (id, n)))
            .collect();
        out.sort_by(|a, b| a.1.cmp(b.1));
        out
    }

    /// How many instances place a definition, in the whole document.
    pub fn uses(&self, def: DefId) -> usize {
        self.placed().iter().filter(|p| p.def == def).count()
    }

    /// Make Component: as Make Group, but the definition is a component
    /// named `base` (or the next free name).
    pub fn make_component(
        &mut self,
        ctx: DefId,
        sel: &Selection,
        instances: &BTreeSet<InstanceId>,
        base: &str,
    ) -> Option<InstanceId> {
        let id = self.make_group(ctx, sel, instances)?;
        let name = self.free_name(base);
        let def = self.def(ctx)?.instances.get(&id)?.def;
        self.def_mut_live(def)?.name = Some(name);
        Some(id)
    }

    /// Make Unique: each instance gets its own copy of its definition, as
    /// a component with a new name.
    pub fn make_unique(&mut self, ctx: DefId, instances: &BTreeSet<InstanceId>) {
        for i in instances {
            let Some(inst) = self.def(ctx).and_then(|d| d.instances.get(i)).copied() else {
                continue;
            };
            let Some(old) = self.def(inst.def).cloned() else {
                continue;
            };
            if old.name.is_none() || self.uses(inst.def) < 2 {
                continue;
            }
            let Some(new) = self.copy_def(inst.def) else {
                continue;
            };
            let name = self.free_name(old.name.as_deref().unwrap_or("Component"));
            if let Some(d) = self.def_mut_live(new) {
                d.name = Some(name);
            }
            if let Some(slot) = self.def_mut_live(ctx).and_then(|d| d.instances.get_mut(i)) {
                slot.def = new;
            }
        }
    }

    /// Rename a component (refused if the name is empty or taken).
    pub fn rename(&mut self, def: DefId, name: &str) -> bool {
        let name = name.trim();
        if name.is_empty()
            || self
                .defs()
                .any(|(id, d)| id != def && d.name.as_deref() == Some(name))
        {
            return false;
        }
        match self.def_mut_live(def) {
            Some(d) if d.name.is_some() => {
                d.name = Some(name.to_owned());
                true
            }
            _ => false,
        }
    }

    /// Delete Component (the Components window): every instance of the
    /// component `def` goes, wherever it is, and the component with it.
    /// One a wheel uses as its tread only leaves the list: the wheel keeps
    /// it, packed inside, until the wheel goes too. False if `def` is no
    /// component.
    pub fn delete_component(&mut self, def: DefId) -> bool {
        if def == ROOT || !self.def(def).is_some_and(Definition::is_component) {
            return false;
        }
        let users: Vec<DefId> = self
            .defs
            .iter()
            .filter(|(_, d)| d.instances.values().any(|i| i.def == def))
            .map(|(id, _)| *id)
            .collect();
        for u in users {
            if let Some(d) = self.def_mut_live(u) {
                d.instances.retain(|_, i| i.def != def);
            }
        }
        if self.is_tread(def) {
            if let Some(d) = self.def_mut_live(def) {
                d.name = None;
            }
        } else {
            self.defs.remove(&def);
        }
        self.prune();
        true
    }

    /// Whether a wheel uses `def` as its tread.
    pub fn is_tread(&self, def: DefId) -> bool {
        self.defs
            .values()
            .any(|d| d.wheel.as_ref().is_some_and(|w| w.tread == Some(def)))
    }

    /// Drop definitions nothing keeps. Components stay, placed or not: the
    /// Components window lists them until Delete Component (owner,
    /// 2026-12-06: "Components are like a library that builds up for that
    /// save-file"). A wheel keeps its tread. A group no instance reaches
    /// goes, with whatever only it reached.
    fn prune(&mut self) {
        let mut reached: BTreeSet<DefId> = [ROOT].into();
        let mut stack = vec![ROOT];
        let kept: Vec<DefId> = self
            .defs
            .iter()
            .filter(|(_, d)| d.is_component())
            .map(|(id, _)| *id)
            .chain(
                self.defs
                    .values()
                    .filter_map(|d| d.wheel.as_ref().and_then(|w| w.tread)),
            )
            .collect();
        for d in kept {
            if self.defs.contains_key(&d) && reached.insert(d) {
                stack.push(d);
            }
        }
        while let Some(d) = stack.pop() {
            if let Some(def) = self.def(d) {
                for inst in def.instances.values() {
                    if reached.insert(inst.def) {
                        stack.push(inst.def);
                    }
                }
            }
        }
        self.defs.retain(|id, _| reached.contains(id));
        let alive: BTreeSet<InstanceId> = self
            .defs
            .values()
            .flat_map(|d| d.instances.keys().copied())
            .collect();
        self.hidden.retain(|i| alive.contains(i));
        self.shown_anyway.retain(|i| alive.contains(i));
        self.names.retain(|i, _| alive.contains(i));
        self.on_tag.retain(|i, _| alive.contains(i));
        self.painted.retain(|i, _| alive.contains(i));
        self.locked.retain(|i| alive.contains(i));
        // Openings stay until `follow_glue` closes them.
        self.glued.retain(|i, _| alive.contains(i));
        self.joints
            .retain(|_, j| alive.contains(&j.a) && alive.contains(&j.b));
        self.fits.retain(|i, _| alive.contains(i));
    }

    /// Make Group: the selection (and the selected groups) in `ctx` move
    /// into a new group, placed at the corner of their box. Returns it.
    pub fn make_group(
        &mut self,
        ctx: DefId,
        sel: &Selection,
        instances: &BTreeSet<InstanceId>,
    ) -> Option<InstanceId> {
        let parent = self.def(ctx)?;
        let instances: BTreeSet<InstanceId> = instances
            .iter()
            .copied()
            .filter(|i| parent.instances.contains_key(i))
            .collect();
        if sel.is_empty() && instances.is_empty() {
            return None;
        }
        let parent = self.def_mut_live(ctx)?;
        // A body with live features gives its solids' features to the group.
        let mut carried: Option<Stack> = None;
        let mut geo = match parent.stack.take() {
            Some(mut stack) if !sel.is_empty() => {
                let (taken, c) = stack.take(&parent.model, sel);
                carried = c;
                if stack.features.is_empty() {
                    parent.model = stack.base;
                } else {
                    parent.model = stack.evaluate();
                    parent.stack = Some(stack);
                }
                taken
            }
            other => {
                parent.stack = other;
                prism_ops::select::take(&mut parent.model, sel)
            }
        };
        let moved: Vec<(InstanceId, Instance)> = instances
            .iter()
            .filter_map(|i| parent.instances.remove(i).map(|inst| (*i, inst)))
            .collect();
        // The group's origin: the low corner of what goes in.
        let mut lo = geo.bbox().map(|(lo, _)| lo);
        for (_, inst) in &moved {
            let at = inst.transform.translation;
            lo = Some(lo.map_or(at, |l: DVec3| l.min(at)));
        }
        let origin = lo.unwrap_or(DVec3::ZERO);
        let back = DAffine3::from_translation(-origin);
        transform::affine(&mut geo, &back);
        if let Some(c) = &mut carried {
            c.moved(&back);
            geo = c.evaluate();
        }
        let moved_ids: Vec<InstanceId> = moved.iter().map(|(i, _)| *i).collect();
        let inner = moved
            .into_iter()
            .map(|(i, inst)| {
                (
                    i,
                    Instance {
                        def: inst.def,
                        transform: back * inst.transform,
                    },
                )
            })
            .collect();
        let def = self.new_def(Definition {
            model: geo,
            instances: inner,
            name: None,
            stack: carried,
            primitive: None,
            wheel: None,
            glue: None,
        });
        let id = self.new_instance();
        self.def_mut_live(ctx)?.instances.insert(
            id,
            Instance {
                def,
                transform: DAffine3::from_translation(origin),
            },
        );
        // A glued instance grouped with its wall stays glued to it.
        for i in moved_ids {
            self.carry_glue(i, ctx, def, &back);
        }
        Some(id)
    }

    /// Put a finished model in a new group in `ctx`, named `name`, placed
    /// by `at` (the model is in the group's own coordinates). Returns the
    /// group; None if the model is empty.
    pub fn add_group_model(
        &mut self,
        ctx: DefId,
        model: Model,
        name: &str,
        at: DAffine3,
    ) -> Option<InstanceId> {
        if model.face_count() == 0 && model.edge_count() == 0 {
            return None;
        }
        self.def(ctx)?;
        let def = self.new_def(Definition {
            model,
            instances: BTreeMap::new(),
            name: None,
            stack: None,
            primitive: None,
            wheel: None,
            glue: None,
        });
        let id = self.new_instance();
        self.def_mut_live(ctx)?
            .instances
            .insert(id, Instance { def, transform: at });
        self.set_name(id, name);
        Some(id)
    }

    /// A new instance of the component `def` in `ctx`, placed by `at`
    /// (Components window, brief 57 part 1). Nothing when `def` is not a
    /// component, or when `ctx` is `def` itself or inside it (a component
    /// cannot hold itself).
    pub fn add_instance(&mut self, ctx: DefId, def: DefId, at: DAffine3) -> Option<InstanceId> {
        if !self.def(def)?.is_component() || self.def(ctx).is_none() || self.holds(def, ctx) {
            return None;
        }
        let id = self.new_instance();
        self.def_mut_live(ctx)?
            .instances
            .insert(id, Instance { def, transform: at });
        Some(id)
    }

    /// Whether `inner` is `outer` or used anywhere inside it.
    pub fn holds(&self, outer: DefId, inner: DefId) -> bool {
        let mut stack = vec![outer];
        let mut seen = BTreeSet::new();
        while let Some(d) = stack.pop() {
            if d == inner {
                return true;
            }
            if seen.insert(d)
                && let Some(x) = self.def(d)
            {
                stack.extend(x.instances.values().map(|i| i.def));
            }
        }
        false
    }

    /// A new group made as a primitive, placed by `at` (Shapes &
    /// Placement part 4). It remembers the primitive until its geometry is
    /// edited.
    pub fn add_primitive(
        &mut self,
        ctx: DefId,
        p: prism_ops::primitives::Primitive,
        at: DAffine3,
    ) -> Option<InstanceId> {
        let id = self.add_group_model(ctx, p.build(), p.name(), at)?;
        let def = self.def(ctx)?.instances.get(&id)?.def;
        self.def_mut_live(def)?.primitive = Some(p);
        Some(id)
    }

    /// The primitive an instance still is: remembered, and its geometry
    /// exactly what that makes, and not scaled since (so its sizes are
    /// what they say).
    pub fn live_primitive(
        &self,
        ctx: DefId,
        id: InstanceId,
    ) -> Option<prism_ops::primitives::Primitive> {
        let inst = self.def(ctx)?.instances.get(&id)?;
        let d = self.def(inst.def)?;
        let p = d.primitive?;
        let m = inst.transform.matrix3;
        let unit = |v: DVec3| (v.length() - 1.0).abs() < 1e-9;
        (unit(m.x_axis)
            && unit(m.y_axis)
            && unit(m.z_axis)
            && d.stack.is_none()
            && d.model == p.build())
        .then_some(p)
    }

    /// Make a primitive again at other sizes, in place. False if the
    /// instance is no longer that primitive.
    pub fn set_primitive(
        &mut self,
        ctx: DefId,
        id: InstanceId,
        p: prism_ops::primitives::Primitive,
    ) -> bool {
        if self.live_primitive(ctx, id).is_none() {
            return false;
        }
        let Some(def) = self
            .def(ctx)
            .and_then(|d| d.instances.get(&id))
            .map(|i| i.def)
        else {
            return false;
        };
        let Some(d) = self.def_mut_live(def) else {
            return false;
        };
        d.model = p.build();
        d.primitive = Some(p);
        true
    }

    /// Shrink or grow a whole group toward its own upright axis (Shapes &
    /// Placement part 7): `top_scale` at its top, 1.0 at its bottom. It is
    /// a live feature, so it can be changed afterwards.
    pub fn taper(
        &mut self,
        ctx: DefId,
        instance: InstanceId,
        top_scale: f64,
    ) -> Result<(), &'static str> {
        let def = self
            .def(ctx)
            .and_then(|d| d.instances.get(&instance))
            .map(|i| i.def)
            .ok_or(NO_GROUP)?;
        let spec = self
            .upright_deform(def, prism_ops::deform::DeformKind::Taper, top_scale)
            .ok_or(NO_GROUP)?;
        self.deform_live(def, spec)
    }

    /// A deform of `kind` about the group's own upright axis through the
    /// middle of its base, over its whole height, by `amount`. A bend goes
    /// towards +X. None for a group with no geometry.
    pub fn upright_deform(
        &self,
        def: DefId,
        kind: prism_ops::deform::DeformKind,
        amount: f64,
    ) -> Option<prism_ops::deform::Deform> {
        let (lo, hi) = self.def(def)?.model.bbox()?;
        Some(prism_ops::deform::Deform {
            kind,
            origin: DVec3::new((lo.x + hi.x) * 0.5, (lo.y + hi.y) * 0.5, lo.z),
            axis: DVec3::Z,
            dir: DVec3::X,
            low: 0.0,
            high: hi.z - lo.z,
            amount,
        })
    }

    /// Bend, twist or taper the body of `def` as a live feature (Shapes &
    /// Placement part 7c). Nothing changes, and the reason comes back, when
    /// the shape cannot take it.
    pub fn deform_live(
        &mut self,
        def: DefId,
        spec: prism_ops::deform::Deform,
    ) -> Result<(), &'static str> {
        let d = self.def_mut_live(def).ok_or(NO_GROUP)?;
        let mut stack = d
            .stack
            .clone()
            .unwrap_or_else(|| Stack::new(d.model.clone()));
        let model = stack.push_on(
            &d.model,
            Feature::Deform {
                spec,
                broken: false,
            },
        );
        if stack.features.last().is_some_and(Feature::is_broken) {
            return Err(
                prism_ops::deform::refusal(&d.model, &spec).unwrap_or(prism_ops::deform::FAILED)
            );
        }
        d.model = model;
        d.stack = Some(stack);
        Ok(())
    }

    /// Change a live deform's axis, span or amount and run the features
    /// again. A change the shape cannot take is not taken.
    pub fn set_deform(
        &mut self,
        def: DefId,
        index: usize,
        spec: prism_ops::deform::Deform,
    ) -> bool {
        let Some(d) = self.def_mut_live(def) else {
            return false;
        };
        let Some(stack) = &mut d.stack else {
            return false;
        };
        let mut next = stack.clone();
        match next.features.get_mut(index) {
            Some(Feature::Deform { spec: s, .. }) if *s != spec => *s = spec,
            _ => return false,
        }
        let model = next.evaluate();
        if next.features[index].is_broken() {
            return false;
        }
        d.model = model;
        d.stack = Some(next);
        true
    }

    /// Explode: the group's geometry, placed, joins `ctx`'s model, where
    /// the overlap rules run (PLAN 1.9); its own groups become `ctx`'s.
    pub fn explode(&mut self, ctx: DefId, id: InstanceId) -> bool {
        let Some(inst) = self.def(ctx).and_then(|d| d.instances.get(&id)).copied() else {
            return false;
        };
        let Some(child) = self.def(inst.def).cloned() else {
            return false;
        };
        let mut geo = child.model;
        transform::affine(&mut geo, &inst.transform);
        let Some(parent) = self.def_mut_live(ctx) else {
            return false;
        };
        match child.stack {
            // The body's live features go with it, on the base.
            Some(mut carried) => {
                carried.moved(&inst.transform);
                let stack = parent
                    .stack
                    .get_or_insert_with(|| Stack::new(parent.model.clone()));
                join(&mut stack.base, &carried.base);
                stack.adopt(carried.features);
                parent.model = stack.evaluate();
            }
            None => parent.add_geometry(|m| join(m, &geo)),
        }
        parent.instances.remove(&id);
        // Its opening stays, as part of the geometry now.
        self.forget_glue(id);
        let Some(parent) = self.def_mut_live(ctx) else {
            return false;
        };
        let moved: Vec<InstanceId> = child.instances.keys().copied().collect();
        for (cid, ci) in child.instances {
            parent.instances.insert(
                cid,
                Instance {
                    def: ci.def,
                    transform: inst.transform * ci.transform,
                },
            );
        }
        // What was glued inside stays glued, now to the parent's geometry
        // (when nothing else uses the exploded definition).
        let shared = self
            .defs()
            .any(|(_, d)| d.instances.values().any(|x| x.def == inst.def));
        if !shared {
            for cid in moved {
                self.carry_glue(cid, inst.def, ctx, &inst.transform);
            }
        }
        self.prune();
        true
    }

    // ---------- the clipboard (Everyday Commands part 1) ----------

    /// Copy: a selection in `ctx` as an assembly of its own, in world
    /// coordinates (`to_world` maps `ctx` there). Its root holds the loose
    /// geometry (`geo`, already in world coordinates) and the instances,
    /// with everything they use: definitions, materials, images, tags.
    /// Copies are not locked.
    pub fn clip(
        &self,
        ctx: DefId,
        to_world: &DAffine3,
        geo: Model,
        instances: &BTreeSet<InstanceId>,
    ) -> Assembly {
        let placed: BTreeMap<InstanceId, Instance> = self
            .def(ctx)
            .map(|d| {
                instances
                    .iter()
                    .filter_map(|i| {
                        d.instances.get(i).map(|x| {
                            (
                                *i,
                                Instance {
                                    def: x.def,
                                    transform: *to_world * x.transform,
                                },
                            )
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let mut out = self.clone();
        out.defs.insert(
            ROOT,
            Arc::new(Definition {
                model: geo,
                instances: placed,
                name: None,
                stack: None,
                primitive: None,
                wheel: None,
                glue: None,
            }),
        );
        // Lamps and the sky are the document's, not the clip's.
        out.lights.clear();
        out.environment = Default::default();
        out.render = Default::default();
        out.prune();
        out.purge_materials();
        let used: BTreeSet<TagId> = out.on_tag.values().flatten().copied().collect();
        out.tags.retain(|t, _| used.contains(t));
        out.locked.clear();
        out
    }

    /// A component on its own, as a clip (the components library, brief
    /// 62 part C): one instance of `def` at its own axes, with everything
    /// it uses (its components, materials, images). None if `def` is not a
    /// component.
    pub fn component_clip(&self, def: DefId) -> Option<Assembly> {
        let mut a = self.clone();
        let id = a.add_instance(ROOT, def, DAffine3::IDENTITY)?;
        let empty = Model::with_tol(self.tol());
        Some(a.clip(ROOT, &DAffine3::IDENTITY, empty, &BTreeSet::from([id])))
    }

    /// The components a file offers the library: those placed at its top
    /// level, each once, sorted by name.
    pub fn top_components(&self) -> Vec<(DefId, String)> {
        let mut out: Vec<(DefId, String)> = self
            .root()
            .instances
            .values()
            .map(|i| i.def)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .filter_map(|d| Some((d, self.def(d)?.name.clone()?)))
            .collect();
        out.sort_by(|a, b| a.1.cmp(&b.1).then(a.0.cmp(&b.0)));
        out
    }

    /// Whether a clip holds nothing.
    pub fn is_empty(&self) -> bool {
        let r = self.root();
        r.instances.is_empty() && r.model.vertices().next().is_none()
    }

    /// Paste: a clip's contents into `ctx`, moved by `at` (from the clip's
    /// coordinates to `ctx`'s). Loose geometry joins `ctx`'s by the overlap
    /// rules; groups stay groups. A material, image or tag that is already
    /// here (the same name and value) is reused, as is a component whose
    /// definition is the same; a different component with a name in use
    /// gets a new name.
    pub fn paste(&mut self, ctx: DefId, clip: &Assembly, at: &DAffine3) -> bool {
        if self.def(ctx).is_none() || clip.is_empty() {
            return false;
        }
        let mut map = Remap::default();
        for img in clip.images.values() {
            self.add_image(img.clone());
        }
        for (id, m) in &clip.materials {
            let here = self
                .materials
                .iter()
                .find(|(_, x)| *x == m)
                .map(|(k, _)| *k);
            let to = here.unwrap_or_else(|| self.add_material(m.clone()));
            map.materials.insert(*id, to);
        }
        for (id, t) in &clip.tags {
            let here = self
                .tags
                .iter()
                .find(|(_, x)| x.name == t.name)
                .map(|(k, _)| *k);
            let to = here.unwrap_or_else(|| self.add_tag(&t.name));
            map.tags.insert(*id, to);
        }
        let root = clip.root().clone();
        for (ci, inst) in &root.instances {
            let Some(def) = self.bring(clip, inst.def, &mut map) else {
                continue;
            };
            let id = self.new_instance();
            if let Some(d) = self.def_mut_live(ctx) {
                d.instances.insert(
                    id,
                    Instance {
                        def,
                        transform: *at * inst.transform,
                    },
                );
            }
            self.copy_attributes(clip, *ci, id, &map);
        }
        let mut geo = root.model;
        crate::material::remap(&mut geo, &map.materials);
        transform::affine(&mut geo, at);
        if geo.vertices().next().is_some()
            && let Some(d) = self.def_mut_live(ctx)
        {
            d.add_geometry(|m| join(m, &geo));
        }
        self.prune();
        true
    }

    /// A clip's definition brought into this assembly (its own instances
    /// first). Returns its id here.
    fn bring(&mut self, clip: &Assembly, d: DefId, map: &mut Remap) -> Option<DefId> {
        if let Some(x) = map.defs.get(&d) {
            return Some(*x);
        }
        let src = clip.def(d)?.clone();
        let mut model = src.model.clone();
        crate::material::remap(&mut model, &map.materials);
        let mut instances = BTreeMap::new();
        let mut inner = Vec::new();
        for (ci, inst) in &src.instances {
            let def = self.bring(clip, inst.def, map)?;
            inner.push((*ci, def, inst.transform));
        }
        // A component already here, the same, is reused.
        if src.is_component() {
            let same = self.defs.iter().find(|(k, x)| {
                **k != ROOT
                    && x.name == src.name
                    && x.glue == src.glue
                    && x.model == model
                    && x.instances.len() == inner.len()
                    && x.instances
                        .values()
                        .zip(&inner)
                        .all(|(a, (_, def, t))| a.def == *def && a.transform == *t)
            });
            if let Some((k, _)) = same {
                let k = *k;
                map.defs.insert(d, k);
                return Some(k);
            }
        }
        for (ci, def, transform) in inner {
            let id = self.new_instance();
            instances.insert(id, Instance { def, transform });
            self.copy_attributes(clip, ci, id, map);
        }
        let name = src.name.as_deref().map(|n| {
            if self.defs().any(|(_, x)| x.name.as_deref() == Some(n)) {
                self.free_name(n)
            } else {
                n.to_owned()
            }
        });
        let k = self.new_def(Definition {
            model,
            instances,
            name,
            stack: None,
            primitive: None,
            wheel: None,
            glue: src.glue,
        });
        map.defs.insert(d, k);
        Some(k)
    }

    /// A clip instance's name, tag, paint and hidden flag, onto `to`.
    fn copy_attributes(&mut self, clip: &Assembly, from: InstanceId, to: InstanceId, map: &Remap) {
        if let Some(n) = clip.names.get(&from) {
            self.names.insert(to, n.clone());
        }
        if let Some(on) = clip.on_tag.get(&from) {
            let mine: BTreeSet<TagId> =
                on.iter().filter_map(|t| map.tags.get(t).copied()).collect();
            if !mine.is_empty() {
                self.on_tag.insert(to, mine);
            }
        }
        if let Some(m) = clip.painted.get(&from).and_then(|m| map.materials.get(m)) {
            self.painted.insert(to, *m);
        }
        if clip.hidden.contains(&from) {
            self.hidden.insert(to);
        }
        if clip.shown_anyway.contains(&from) {
            self.shown_anyway.insert(to);
        }
    }

    /// Where an instance is placed: the definition it is in, and itself
    /// (instance ids are unique in the document).
    pub fn find_instance(&self, i: InstanceId) -> Option<(DefId, Instance)> {
        self.defs
            .iter()
            .find_map(|(d, def)| def.instances.get(&i).map(|inst| (*d, *inst)))
    }

    /// Every point of a definition's contents in its own coordinates: its
    /// vertices and those of its groups, placed (Group Axes).
    pub fn content_points(&self, def: DefId) -> Vec<DVec3> {
        let Some(d) = self.def(def) else {
            return Vec::new();
        };
        let mut out: Vec<DVec3> = d.model.vertices().map(|(_, p)| p).collect();
        for inst in d.instances.values() {
            out.extend(
                self.content_points(inst.def)
                    .into_iter()
                    .map(|p| inst.transform.transform_point3(p)),
            );
        }
        out
    }

    /// Change Axes (brief 36): `axes` (in the definition's own coordinates)
    /// become its origin and directions. Its contents move by the inverse
    /// and every instance of it by `axes`, so nothing moves in the world,
    /// every copy of a component included. False if nothing changed.
    pub fn change_axes(&mut self, def: DefId, axes: &DAffine3) -> bool {
        let det = axes.matrix3.determinant();
        if def == ROOT
            || !det.is_finite()
            || det.abs() < prism_math::tol::GUARD
            || !self.defs.contains_key(&def)
        {
            return false;
        }
        if *axes == DAffine3::IDENTITY {
            return false;
        }
        let back = axes.inverse();
        if let Some(d) = self.def_mut(def) {
            transform::affine(&mut d.model, &back);
            for inst in d.instances.values_mut() {
                inst.transform = back * inst.transform;
            }
        }
        let parents: Vec<DefId> = self
            .defs
            .iter()
            .filter(|(_, d)| d.instances.values().any(|i| i.def == def))
            .map(|(id, _)| *id)
            .collect();
        for p in parents {
            if let Some(d) = self.def_mut(p) {
                for inst in d.instances.values_mut().filter(|i| i.def == def) {
                    inst.transform *= *axes;
                }
            }
        }
        true
    }

    /// The model's own axes (Annotation & Sections part 4): `axes` (a
    /// rigid frame in world coordinates) become the world's origin and
    /// directions. Everything moves by the inverse: the loose geometry,
    /// guides, the groups and components placed at the top level, section
    /// planes, construction planes and dimensions. What is inside a group keeps its own
    /// coordinates. False if nothing changed (not rigid, or the same).
    pub fn change_model_axes(&mut self, axes: &DAffine3) -> bool {
        let m = axes.matrix3;
        let rigid = m.determinant() > 0.0
            && m.x_axis.is_finite()
            && m.y_axis.is_finite()
            && m.z_axis.is_finite()
            && axes.translation.is_finite()
            && (m.x_axis.length() - 1.0).abs() < 1e-9
            && (m.y_axis.length() - 1.0).abs() < 1e-9
            && (m.z_axis.length() - 1.0).abs() < 1e-9
            && m.x_axis.dot(m.y_axis).abs() < 1e-9
            && m.x_axis.dot(m.z_axis).abs() < 1e-9
            && m.y_axis.dot(m.z_axis).abs() < 1e-9;
        if !rigid || *axes == DAffine3::IDENTITY {
            return false;
        }
        let back = axes.inverse();
        if let Some(d) = self.def_mut(ROOT) {
            transform::affine(&mut d.model, &back);
            for inst in d.instances.values_mut() {
                inst.transform = back * inst.transform;
            }
        }
        for s in self.sections.values_mut() {
            s.origin = back.transform_point3(s.origin);
            s.normal = back.transform_vector3(s.normal).normalize();
        }
        for p in self.work_planes.values_mut() {
            p.origin = back.transform_point3(p.origin);
            p.normal = back.transform_vector3(p.normal).normalize();
        }
        for l in self.lights.values_mut() {
            l.at = back.transform_point3(l.at);
            l.target = back.transform_point3(l.target);
        }
        for d in self.dimensions.values_mut() {
            d.a = back.transform_point3(d.a);
            d.b = back.transform_point3(d.b);
            d.offset = back.transform_vector3(d.offset);
        }
        for j in self.joints.values_mut() {
            j.axis_origin = back.transform_point3(j.axis_origin);
            j.axis_dir = back.transform_vector3(j.axis_dir).normalize();
        }
        true
    }

    /// Resize the whole model `k` times larger about the world origin
    /// (the Tape Measure's typed length, Drawing & Edit Polish part 4):
    /// every definition's geometry, where each group sits (its turn kept,
    /// so groups are not left scaled), planes, dimensions and joints (a
    /// Slide's limits are distances). False for a factor that is not a
    /// usable size, or 1.
    pub fn resize_model(&mut self, k: f64) -> bool {
        if !k.is_finite() || k <= 0.0 || k == 1.0 {
            return false;
        }
        let s = DAffine3::from_scale(DVec3::splat(k));
        let ids: Vec<DefId> = self.defs.keys().copied().collect();
        for id in ids {
            if let Some(d) = self.def_mut(id) {
                transform::affine(&mut d.model, &s);
                for inst in d.instances.values_mut() {
                    inst.transform.translation *= k;
                }
            }
        }
        for sec in self.sections.values_mut() {
            sec.origin *= k;
        }
        for p in self.work_planes.values_mut() {
            p.origin *= k;
        }
        for l in self.lights.values_mut() {
            l.resize(k);
        }
        if let Some(p) = &mut self.render.focus {
            *p *= k;
        }
        for d in self.dimensions.values_mut() {
            d.a *= k;
            d.b *= k;
            d.offset *= k;
        }
        for j in self.joints.values_mut() {
            j.axis_origin *= k;
            if let Some(z) = &mut j.zero {
                z.translation *= k;
            }
            if j.kind == JointKind::Slide {
                j.min = j.min.map(|v| v * k);
                j.max = j.max.map(|v| v * k);
            }
        }
        true
    }

    /// Reset Axes (brief 36): the axes for instance `i` that are square
    /// with its parent's again, origin at the low corner of the contents.
    /// A group scaled unevenly keeps its directions (only the origin
    /// moves), so curved geometry stays exact.
    pub fn reset_axes(&self, i: InstanceId) -> Option<DAffine3> {
        let (_, inst) = self.find_instance(i)?;
        let m = inst.transform.matrix3;
        let c = m.determinant().cbrt();
        let mut turn = m.inverse() * prism_math::DMat3::from_diagonal(DVec3::splat(c));
        if !c.is_finite() || prism_geom::even_scale(&DAffine3::from_mat3(turn)).is_none() {
            turn = prism_math::DMat3::IDENTITY;
        }
        let back = turn.inverse();
        let pts = self.content_points(inst.def);
        let lo = pts
            .iter()
            .map(|p| back * *p)
            .reduce(DVec3::min)
            .unwrap_or(DVec3::ZERO);
        Some(DAffine3::from_mat3_translation(turn, turn * lo))
    }

    /// Axes to Centre (brief 36): the axes for definition `def` with the
    /// origin at the centre of its contents' box, directions kept.
    pub fn centre_axes(&self, def: DefId) -> Option<DAffine3> {
        let pts = self.content_points(def);
        let lo = pts.iter().copied().reduce(DVec3::min)?;
        let hi = pts.iter().copied().reduce(DVec3::max)?;
        Some(DAffine3::from_translation((lo + hi) * 0.5))
    }

    /// Change the placement of instances in `ctx` by `m` (in `ctx`'s
    /// coordinates).
    pub fn place(&mut self, ctx: DefId, instances: &BTreeSet<InstanceId>, m: &DAffine3) {
        if let Some(d) = self.def_mut_live(ctx) {
            for i in instances {
                if let Some(inst) = d.instances.get_mut(i) {
                    inst.transform = *m * inst.transform;
                }
            }
        }
        // A joint goes with its first part (its axis is in the world; `m`
        // is in `ctx`'s own coordinates): a Hinge or Slide turned or slid
        // along itself is unchanged, a Ball's stem turns with it.
        let Some(w) = self.def_world(ctx) else {
            return;
        };
        let m = w * *m * w.inverse();
        for j in self.joints.values_mut() {
            if instances.contains(&j.a) {
                j.axis_origin = m.transform_point3(j.axis_origin);
                j.axis_dir = m.transform_vector3(j.axis_dir).normalize_or(j.axis_dir);
            }
        }
    }

    /// Where a definition's coordinates sit in the world, through the
    /// first instance of it at each level (a group has only one).
    fn def_world(&self, def: DefId) -> Option<DAffine3> {
        if def == ROOT {
            return Some(DAffine3::IDENTITY);
        }
        let mut chain = Vec::new();
        let mut at = def;
        while at != ROOT {
            let (parent, inst) = self.defs.iter().find_map(|(pid, p)| {
                p.instances
                    .values()
                    .find(|i| i.def == at)
                    .map(|i| (*pid, *i))
            })?;
            chain.push(inst.transform);
            at = parent;
            if chain.len() > self.defs.len() {
                return None;
            }
        }
        Some(chain.iter().rev().fold(DAffine3::IDENTITY, |w, t| w * *t))
    }

    /// Copies of instances in `ctx`, each `steps[k]` from the original.
    /// Each copy of a group is a group of its own (DECISIONS #22).
    pub fn copy(&mut self, ctx: DefId, instances: &BTreeSet<InstanceId>, steps: &[DAffine3]) {
        let originals: Vec<(InstanceId, Instance)> = self
            .def(ctx)
            .map(|d| {
                instances
                    .iter()
                    .filter_map(|i| d.instances.get(i).map(|x| (*i, *x)))
                    .collect()
            })
            .unwrap_or_default();
        for m in steps {
            for (from, inst) in &originals {
                // A component's copies share it; a group's copies do not.
                let shared = self.def(inst.def).is_some_and(Definition::is_component);
                let Some(def) = (if shared {
                    Some(inst.def)
                } else {
                    self.copy_def(inst.def)
                }) else {
                    continue;
                };
                let id = self.new_instance();
                if let Some(d) = self.def_mut_live(ctx) {
                    d.instances.insert(
                        id,
                        Instance {
                            def,
                            transform: *m * inst.transform,
                        },
                    );
                }
                // A copy keeps its original's name and tag.
                if let Some(n) = self.names.get(from).cloned() {
                    self.names.insert(id, n);
                }
                if let Some(t) = self.on_tag.get(from).cloned() {
                    self.on_tag.insert(id, t);
                }
                if let Some(mat) = self.painted.get(from).copied() {
                    self.painted.insert(id, mat);
                }
                // A copy of a glued instance glues too, if it lies on the
                // same face plane.
                self.glue_copy(ctx, *from, id);
            }
        }
    }

    // ---------- booleans (Solids & CAD part 2, brief 39) ----------

    /// A group's own geometry, placed in `ctx`. Refused for a group with
    /// groups inside (explode them first).
    fn solid_in(&self, ctx: DefId, id: InstanceId) -> Result<(Instance, Model), &'static str> {
        let inst = *self
            .def(ctx)
            .and_then(|d| d.instances.get(&id))
            .ok_or(prism_ops::boolean::NOT_SOLID)?;
        let def = self.def(inst.def).ok_or(prism_ops::boolean::NOT_SOLID)?;
        if !def.instances.is_empty() {
            return Err(NESTED);
        }
        let mut m = def.model.clone();
        transform::affine(&mut m, &inst.transform);
        Ok((inst, m))
    }

    /// A hole in the solid group `body`: the cutter made at `frame` (its z
    /// axis out of the face, its origin where the hole starts) and
    /// subtracted, live. Nothing changes if the kernel refuses.
    pub fn add_hole(
        &mut self,
        ctx: DefId,
        spec: prism_ops::hole::HoleSpec,
        frame: DAffine3,
        body: InstanceId,
    ) -> Result<(), &'static str> {
        let (_, bm) = self.solid_in(ctx, body)?;
        let through = bm
            .bbox()
            .map_or(1.0, |(lo, hi)| (hi - lo).length() * 1.05 + 1e-3);
        spec.check(through)?;
        let before = self.clone();
        let cutter = self
            .add_group_model(ctx, spec.cutter(through), "Hole", frame)
            .ok_or("The hole could not be made")?;
        match self.boolean(ctx, SolidOp::Subtract, cutter, body) {
            Ok(_) => Ok(()),
            Err(e) => {
                *self = before;
                Err(e)
            }
        }
    }

    /// The results of `op` on `first` and `second` (groups in `ctx`), each
    /// with the instance whose axes it takes, without changing anything.
    pub fn boolean_results(
        &self,
        ctx: DefId,
        op: SolidOp,
        first: InstanceId,
        second: InstanceId,
    ) -> Result<Vec<(Instance, Model)>, &'static str> {
        use prism_ops::boolean::{Op, boolean};
        if first == second {
            return Err(TWO_SOLIDS);
        }
        let (fi, fm) = self.solid_in(ctx, first)?;
        let (si, sm) = self.solid_in(ctx, second)?;
        Ok(match op {
            SolidOp::Union => vec![(si, boolean(&fm, &sm, Op::Union)?)],
            SolidOp::Intersect => vec![(si, boolean(&fm, &sm, Op::Intersect)?)],
            // The first is the cutter; the second is cut.
            SolidOp::Subtract | SolidOp::Trim => vec![(si, boolean(&sm, &fm, Op::Subtract)?)],
            SolidOp::Split => vec![
                (si, boolean(&sm, &fm, Op::Subtract)?),
                (fi, boolean(&fm, &sm, Op::Subtract)?),
                (si, boolean(&fm, &sm, Op::Intersect)?),
            ],
        })
    }

    /// Run a boolean: the results become groups in `ctx` at their axes, and
    /// the inputs go (Trim keeps the cutter). Returns the new groups.
    pub fn boolean(
        &mut self,
        ctx: DefId,
        op: SolidOp,
        first: InstanceId,
        second: InstanceId,
    ) -> Result<Vec<InstanceId>, &'static str> {
        let results = self.boolean_results(ctx, op, first, second)?;
        let gone: BTreeSet<InstanceId> = if op == SolidOp::Trim {
            [second].into()
        } else {
            [first, second].into()
        };
        // Union, Subtract and Intersect stay live: the second solid with the
        // first kept inside as the tool, until the stack is baked.
        let live = match op {
            SolidOp::Union => Some(BoolKind::Union),
            SolidOp::Subtract => Some(BoolKind::Subtract),
            SolidOp::Intersect => Some(BoolKind::Intersect),
            SolidOp::Trim | SolidOp::Split => None,
        }
        .and_then(|kind| {
            let plain = &results.first()?.1;
            self.live_boolean(ctx, kind, first, second, plain)
        });
        let made = self.replace_with(ctx, &gone, results);
        if let (Some((stack, model)), [id]) = (live, made.as_slice())
            && let Some(def) = self
                .def(ctx)
                .and_then(|d| d.instances.get(id))
                .map(|i| i.def)
            && let Some(d) = self.def_mut_live(def)
        {
            d.model = model;
            d.stack = Some(stack);
        }
        Ok(made)
    }

    /// The stack of a live boolean: `second`'s body (with its own features)
    /// then `first` as the tool, in `second`'s coordinates, and what it
    /// makes. None if the kernel refuses it that way, or makes something
    /// other than the plain boolean `plain` did (coplanar faces can come out
    /// differently with the solids in another place or order).
    fn live_boolean(
        &self,
        ctx: DefId,
        kind: BoolKind,
        first: InstanceId,
        second: InstanceId,
        plain: &Model,
    ) -> Option<(Stack, Model)> {
        let (_, mut tool) = self.solid_in(ctx, first).ok()?;
        let at = *self.def(ctx)?.instances.get(&second)?;
        let body = self.def(at.def)?;
        transform::affine(&mut tool, &at.transform.inverse());
        let mut stack = body
            .stack
            .clone()
            .unwrap_or_else(|| Stack::new(body.model.clone()));
        let model = stack.push_on(
            &body.model,
            Feature::Boolean {
                op: kind,
                tool,
                broken: false,
            },
        );
        let ok = stack.features.last().is_some_and(|f| !f.is_broken())
            && model.face_count() == plain.face_count()
            && model.vertices().count() == plain.vertices().count();
        ok.then_some((stack, model))
    }

    /// Outer Shell: the union of all of `instances` (in id order), at the
    /// first one's axes, without changing anything.
    pub fn outer_shell_result(
        &self,
        ctx: DefId,
        instances: &BTreeSet<InstanceId>,
    ) -> Result<(Instance, Model), &'static str> {
        let mut it = instances.iter();
        let first = it.next().ok_or(TWO_SOLIDS)?;
        let (fi, mut acc) = self.solid_in(ctx, *first)?;
        let mut n = 1;
        for id in it {
            let (_, m) = self.solid_in(ctx, *id)?;
            acc = prism_ops::boolean::boolean(&acc, &m, prism_ops::boolean::Op::Union)?;
            n += 1;
        }
        if n < 2 {
            return Err(TWO_SOLIDS);
        }
        Ok((fi, acc))
    }

    /// Outer Shell, run. Returns the new group.
    pub fn outer_shell(
        &mut self,
        ctx: DefId,
        instances: &BTreeSet<InstanceId>,
    ) -> Result<Vec<InstanceId>, &'static str> {
        let r = self.outer_shell_result(ctx, instances)?;
        Ok(self.replace_with(ctx, instances, vec![r]))
    }

    /// Erase `gone` from `ctx` and add each result with faces as a group
    /// placed like its instance.
    fn replace_with(
        &mut self,
        ctx: DefId,
        gone: &BTreeSet<InstanceId>,
        results: Vec<(Instance, Model)>,
    ) -> Vec<InstanceId> {
        self.erase(ctx, gone);
        let mut made = Vec::new();
        for (at, mut m) in results {
            if m.faces().next().is_none() {
                continue;
            }
            transform::affine(&mut m, &at.transform.inverse());
            let def = self.new_def(Definition {
                model: m,
                instances: BTreeMap::new(),
                name: None,
                stack: None,
                primitive: None,
                wheel: None,
                glue: None,
            });
            let id = self.new_instance();
            if let Some(d) = self.def_mut_live(ctx) {
                d.instances.insert(
                    id,
                    Instance {
                        def,
                        transform: at.transform,
                    },
                );
                made.push(id);
            }
        }
        made
    }

    /// Erase instances from `ctx`.
    pub fn erase(&mut self, ctx: DefId, instances: &BTreeSet<InstanceId>) {
        if let Some(d) = self.def_mut_live(ctx) {
            for i in instances {
                d.instances.remove(i);
            }
        }
        self.prune();
    }

    // ---------- materials (Basic Materials) ----------

    /// The materials, and the counter for new ones (for files).
    pub fn materials(&self) -> (&BTreeMap<MaterialId, Material>, u32) {
        (&self.materials, self.next_material)
    }

    pub fn material(&self, id: MaterialId) -> Option<&Material> {
        self.materials.get(&id)
    }

    /// Instances painted as a whole (for files).
    pub fn painted(&self) -> &BTreeMap<InstanceId, MaterialId> {
        &self.painted
    }

    /// The material an instance is painted with, if any.
    pub fn painted_with(&self, i: InstanceId) -> Option<MaterialId> {
        self.painted.get(&i).copied()
    }

    /// Materials, counter and painted instances read from a file. Faces and
    /// instances naming a material that is missing go back to Default.
    pub fn with_materials(
        mut self,
        materials: BTreeMap<MaterialId, Material>,
        next: u32,
        painted: BTreeMap<InstanceId, MaterialId>,
    ) -> Assembly {
        self.next_material = next.max(materials.keys().next_back().map_or(0, |m| m.0 + 1));
        self.materials = materials;
        self.painted = painted;
        self.drop_missing_materials();
        self.prune();
        self
    }

    /// Add a material (its name made unique). Returns its id.
    pub fn add_material(&mut self, mut m: Material) -> MaterialId {
        m.name = crate::material::free_name(&self.materials, &m.name);
        let id = MaterialId(self.next_material);
        self.next_material += 1;
        self.materials.insert(id, m);
        id
    }

    /// Change a material (its name kept unique among the others).
    pub fn edit_material(&mut self, id: MaterialId, mut m: Material) {
        if !self.materials.contains_key(&id) {
            return;
        }
        let others: BTreeMap<MaterialId, Material> = self
            .materials
            .iter()
            .filter(|(k, _)| **k != id)
            .map(|(k, v)| (*k, v.clone()))
            .collect();
        m.name = crate::material::free_name(&others, &m.name);
        self.materials.insert(id, m);
    }

    /// Remove a material: what used it goes back to Default.
    pub fn remove_material(&mut self, id: MaterialId) {
        if self.materials.remove(&id).is_some() {
            self.drop_missing_materials();
        }
    }

    /// Every material nothing uses.
    pub fn unused_materials(&self) -> BTreeSet<MaterialId> {
        let used: BTreeSet<MaterialId> = self
            .defs
            .values()
            .flat_map(|d| crate::material::used_in(&d.model))
            .chain(self.painted.values().copied())
            .collect();
        self.materials
            .keys()
            .filter(|m| !used.contains(m))
            .copied()
            .collect()
    }

    /// Remove every material nothing uses, then every image no material
    /// uses.
    pub fn purge_materials(&mut self) {
        for m in self.unused_materials() {
            self.materials.remove(&m);
        }
        self.purge_images();
    }

    // ---------- images (Basic Materials part 2) ----------

    /// The texture images (for files).
    pub fn images(&self) -> &BTreeMap<crate::image::ImageId, crate::image::Image> {
        &self.images
    }

    pub fn image(&self, id: &crate::image::ImageId) -> Option<&crate::image::Image> {
        self.images.get(id)
    }

    /// Keep an image (once: the same bytes have the same id).
    pub fn add_image(&mut self, image: crate::image::Image) {
        self.images.entry(image.id()).or_insert(image);
    }

    /// Images read from a file. A texture naming a missing image is
    /// dropped (the material keeps its colour).
    pub fn with_images(
        mut self,
        images: BTreeMap<crate::image::ImageId, crate::image::Image>,
    ) -> Assembly {
        self.images = images;
        for m in self.materials.values_mut() {
            if m.texture
                .as_ref()
                .is_some_and(|t| !self.images.contains_key(&t.image))
            {
                m.texture = None;
            }
            if m.bump_image
                .as_ref()
                .is_some_and(|t| !self.images.contains_key(&t.image))
            {
                m.bump_image = None;
            }
        }
        self
    }

    /// Images no material uses, nor the sky.
    pub fn unused_images(&self) -> BTreeSet<crate::image::ImageId> {
        let used: BTreeSet<&crate::image::ImageId> = self
            .materials
            .values()
            .flat_map(|m| m.images())
            // A wheel's baked normal map (brief 57).
            .chain(
                self.defs
                    .values()
                    .filter_map(|d| d.wheel.as_ref().and_then(|w| w.map.as_ref())),
            )
            .chain(&self.environment.image)
            .collect();
        self.images
            .keys()
            .filter(|i| !used.contains(i))
            .cloned()
            .collect()
    }

    /// How many materials and images Purge Unused removes: the unused
    /// materials, and the images no material uses once they are gone.
    pub fn purge_counts(&self) -> (usize, usize) {
        let gone = self.unused_materials();
        let used: BTreeSet<&crate::image::ImageId> = self
            .materials
            .iter()
            .filter(|(id, _)| !gone.contains(*id))
            .flat_map(|(_, m)| m.images())
            .chain(
                self.defs
                    .values()
                    .filter_map(|d| d.wheel.as_ref().and_then(|w| w.map.as_ref())),
            )
            .chain(&self.environment.image)
            .collect();
        let images = self.images.keys().filter(|i| !used.contains(i)).count();
        (gone.len(), images)
    }

    /// Remove every image no material uses.
    pub fn purge_images(&mut self) {
        for i in self.unused_images() {
            self.images.remove(&i);
        }
    }

    /// Paint instances as a whole (None: back to Default).
    pub fn paint_instances(&mut self, instances: &BTreeSet<InstanceId>, m: Option<MaterialId>) {
        for i in instances {
            match m.filter(|m| self.materials.contains_key(m)) {
                Some(m) => {
                    self.painted.insert(*i, m);
                }
                None => {
                    self.painted.remove(i);
                }
            }
        }
        self.prune();
    }

    /// Paint instances as a whole, and take away what the faces and groups
    /// inside have of their own, so that all of them show it. A component
    /// that is also placed outside these, and a locked group, keep theirs.
    pub fn paint_all(&mut self, instances: &BTreeSet<InstanceId>, m: Option<MaterialId>) {
        self.paint_instances(instances, m);
        let mut inside = BTreeSet::new();
        let mut keep = BTreeSet::new();
        for p in self.placed() {
            let Some(k) = p.path.iter().position(|i| instances.contains(i)) else {
                keep.insert(p.def);
                continue;
            };
            if p.path[k + 1..].iter().any(|i| self.is_locked(*i)) {
                keep.insert(p.def);
            } else {
                inside.insert(p.def);
            }
        }
        for id in inside.difference(&keep) {
            let Some(d) = self.def_mut_live(*id) else {
                continue;
            };
            crate::material::unpaint(&mut d.model);
            // The live features' base too, or the next run brings it back.
            if let Some(s) = &mut d.stack {
                crate::material::unpaint(&mut s.base);
            }
            let within: Vec<InstanceId> = d.instances.keys().copied().collect();
            for i in within {
                if !self.is_locked(i) {
                    self.painted.remove(&i);
                }
            }
        }
        // One selected inside another keeps what it was just given.
        self.paint_instances(instances, m);
    }

    /// Replace one material by another on faces (and painted instances),
    /// in `ctx` only or everywhere.
    pub fn replace_material(
        &mut self,
        ctx: Option<DefId>,
        from: Option<MaterialId>,
        to: Option<MaterialId>,
    ) {
        let ids: Vec<DefId> = match ctx {
            Some(c) => vec![c],
            None => self.defs.keys().copied().collect(),
        };
        for id in ids {
            let sides = self
                .def(id)
                .map(|d| crate::material::sides_with(&d.model, from))
                .unwrap_or_default();
            if sides.is_empty() {
                continue;
            }
            if let Some(d) = self.def_mut_live(id) {
                crate::material::paint(&mut d.model, &sides, to);
                // The live features' base too, or the next run loses it.
                if let Some(s) = &mut d.stack {
                    let base = crate::material::sides_with(&s.base, from);
                    crate::material::paint(&mut s.base, &base, to);
                }
            }
        }
        if from.is_some() {
            let insts: BTreeSet<InstanceId> = match ctx {
                Some(c) => self
                    .def(c)
                    .map(|d| d.instances.keys().copied().collect())
                    .unwrap_or_default(),
                None => self.painted.keys().copied().collect(),
            };
            for i in insts {
                if self.painted.get(&i).copied() == from {
                    match to {
                        Some(t) => {
                            self.painted.insert(i, t);
                        }
                        None => {
                            self.painted.remove(&i);
                        }
                    }
                }
            }
        }
    }

    /// Faces and instances naming a material not in the table go back to
    /// Default.
    fn drop_missing_materials(&mut self) {
        let have: BTreeSet<MaterialId> = self.materials.keys().copied().collect();
        self.painted.retain(|_, m| have.contains(m));
        let ids: Vec<DefId> = self.defs.keys().copied().collect();
        for id in ids {
            let stale = self.def(id).is_some_and(|d| {
                crate::material::used_in(&d.model)
                    .iter()
                    .any(|m| !have.contains(m))
            });
            if !stale {
                continue;
            }
            if let Some(d) = self.def_mut_live(id) {
                let clear = |m: &mut Model| {
                    let faces: Vec<FaceId> = m.faces().map(|(f, _)| f).collect();
                    for f in faces {
                        m.edit_face(f, |x| {
                            if x.paint.front.is_some_and(|m| !have.contains(&m)) {
                                x.paint.front = None;
                            }
                            if x.paint.back.is_some_and(|m| !have.contains(&m)) {
                                x.paint.back = None;
                            }
                        });
                    }
                };
                clear(&mut d.model);
                if let Some(s) = &mut d.stack {
                    clear(&mut s.base);
                }
            }
        }
    }
}

/// How a clip's ids map to an assembly's, while pasting.
#[derive(Default)]
struct Remap {
    materials: BTreeMap<MaterialId, MaterialId>,
    tags: BTreeMap<TagId, TagId>,
    defs: BTreeMap<DefId, DefId>,
}

/// Join `geo` to `model`: points on points weld, then faces on one plane
/// are rebuilt as one set of regions (#30) and repeated faces become one
/// (Explode, Paste).
fn join(model: &mut Model, geo: &Model) {
    let before: BTreeSet<VertexId> = model.vertices().map(|(v, _)| v).collect();
    model.append(geo);
    let new: BTreeSet<VertexId> = model
        .vertices()
        .map(|(v, _)| v)
        .filter(|v| !before.contains(v))
        .collect();
    let at: Vec<DVec3> = new.iter().map(|v| model.vertex(*v)).collect();
    let tol = model.tol();
    transform::weld_new(model, &new, &tol);
    let touched: BTreeSet<VertexId> = model
        .vertices()
        .filter(|(_, p)| at.iter().any(|q| tol.same_point(*p, *q)))
        .map(|(v, _)| v)
        .collect();
    prism_ops::settle::settle(model, &touched);
    prism_ops::settle::dedupe_faces(model);
}
