//! Push/Pull, Move, Rotate, Scale and the Eraser (brief 06), as in the feel
//! test. Each step previews on a copy of the model and commits one command.

use std::collections::BTreeSet;

use prism_doc::{Change, Command, Motion};
use prism_infer::{AXES, Kind};
use prism_math::{DQuat, DVec2, DVec3};
use prism_ops::select::Selection;
use prism_topo::{EdgeId, FaceId, GuideId, Model, VertexId};
use prism_view::View;
use prism_view::clicks::click_select;
use prism_view::overlay::{Label, Line, Mark, Overlay, Shape, Tri};
use prism_view::pick::{self, Hit};
use prism_view::style::alpha;

use super::construct::{OFFSET, PROTRACTOR, TAPE};
use super::follow::FOLLOW;
use super::lofting::LOFT;
use super::paint::PAINT;
use super::round::FILLET;
use super::shelling::SHELL;
use super::texpos::TEXTURE;
use super::{LastOp, Session, rect_basis};

pub const PUSH: &str = "tool.push";
pub const MOVE: &str = "tool.move";
pub const ROTATE: &str = "tool.rotate";
pub const SCALE: &str = "tool.scale";
pub const ERASE: &str = "tool.erase";

/// Push/Pull's snaps: match an endpoint or an edge's middle within this many pixels (times the
/// aperture), the ground within 12, and zero within 6.
const PUSH_MATCH: f64 = 14.0;
const PUSH_GROUND: f64 = 12.0;
const PUSH_ZERO: f64 = 6.0;
/// Rotate: soft snap to 15° within this many radians; Shift gives 45° steps.
const SOFT_STEP: f64 = std::f64::consts::PI / 12.0;
const SOFT_REACH: f64 = 0.045;
const SHIFT_STEP: f64 = std::f64::consts::PI / 4.0;
/// Protractor radius on screen, in points.
pub(super) const PROTRACTOR_RADIUS: f64 = 80.0;
/// A press that moves less than this before release is a click.
pub(super) const DRAG_MIN: f64 = 6.0;
/// A fast Eraser drag is checked every this many points between moves.
const ERASE_STEP: f64 = 3.0;

#[derive(Clone, Debug)]
pub(super) enum EditOp {
    /// Follow Me dragged from a face, as in SketchUp: the path grows along
    /// the edges joined to it, to the one under the cursor.
    Follow {
        profile: FaceId,
        path: BTreeSet<EdgeId>,
        /// Where the path stops partway along its last edge.
        end: Option<DVec3>,
        /// Where the press was, while the button is down: releasing after
        /// a drag commits (click-move-click works too).
        pressed: Option<DVec2>,
    },
    Push {
        face: FaceId,
        p0: DVec3,
        n: DVec3,
        d: f64,
        new_loop: bool,
        snap: Option<(String, DVec3)>,
        /// Where the press was, while the button is down: releasing after
        /// a drag commits (click-move-click works too).
        pressed: Option<DVec2>,
    },
    Move {
        from: DVec3,
        selection: Selection,
        verts: BTreeSet<VertexId>,
        delta: DVec3,
        copy: bool,
        /// A Slide joint the moved instance is one part of (Fit &
        /// Mechanisms part 1): `delta` is kept along its axis and clamped
        /// to its range.
        joint: Option<prism_doc::JointId>,
    },
    Rotate {
        centre: DVec3,
        normal: DVec3,
        /// The start arm, once set.
        u0: Option<DVec3>,
        /// The current arm.
        u1: Option<DVec3>,
        angle: f64,
        selection: Selection,
        verts: BTreeSet<VertexId>,
        copy: bool,
        /// Where the centre was pressed, while the button is still down.
        pressed: Option<DVec2>,
        /// A Hinge joint the rotated instance is one part of (Fit &
        /// Mechanisms part 1): `centre` and `normal` are its axis, and
        /// `angle` is clamped to its limit.
        joint: Option<prism_doc::JointId>,
    },
    /// Scale by a grip of the box round the selection (`scalebox`).
    Scale {
        /// Per axis 0, 1 or 2: low, middle or high on the box.
        grip: [u8; 3],
        /// The point it scales about.
        anchor: DVec3,
        /// The factor along each axis.
        k: DVec3,
        verts: BTreeSet<VertexId>,
    },
    Erase {
        edges: BTreeSet<EdgeId>,
        guides: BTreeSet<GuideId>,
        /// Closed groups and components dragged over: erased whole, as
        /// Delete does (Groups & Components 2).
        groups: BTreeSet<prism_doc::InstanceId>,
        /// Shift held: hide what is dragged over instead of erasing it.
        hide: bool,
        /// Ctrl: soften the edges instead (true); Ctrl+Shift: unsoften
        /// them (false). Exact Curves 4c.
        soften: Option<bool>,
    },
    Offset {
        face: FaceId,
        /// The face's plane.
        origin: DVec3,
        n: DVec3,
        /// The cursor's distance from the outline when clicked.
        d0: f64,
        d: f64,
        /// The cursor on the plane.
        at: DVec3,
        /// Where it was begun, on the plane.
        start: DVec3,
    },
    /// Offset of selected edges joined in one run (Drawing & Edit Polish
    /// part 4): the chain, the cursor's distance from it when clicked, and
    /// the distance now.
    OffsetEdges {
        chain: prism_ops::offset::Chain,
        d0: f64,
        d: f64,
    },
    Tape {
        start: DVec3,
        /// Started on an edge: its direction (the guide is parallel to it).
        along: Option<DVec3>,
        edge: Option<EdgeId>,
        end: DVec3,
    },
    Protractor {
        centre: DVec3,
        normal: DVec3,
        u0: Option<DVec3>,
        u1: Option<DVec3>,
        angle: f64,
        pressed: Option<DVec2>,
    },
}

pub(super) fn is_edit(t: &str) -> bool {
    matches!(
        t,
        PUSH | MOVE
            | ROTATE
            | SCALE
            | ERASE
            | OFFSET
            | TAPE
            | PROTRACTOR
            | FILLET
            | SHELL
            | LOFT
            | FOLLOW
            | PAINT
            | TEXTURE
            | super::trimming::TRIM_TOOL
            | super::trimming::PROJECT_TOOL
            | super::drafting::DRAFT_TOOL
            | super::holing::HOLE_TOOL
            | super::deforming::DEFORM_TOOL
            | super::unfolding::LAYFLAT_TOOL
            | super::unfolding::UNFOLD_TOOL
    ) || super::booleans::is_solid_tool(t)
}

/// The rotation of `p` about the line through `c` along unit `n`.
fn rotate_point(p: DVec3, c: DVec3, n: DVec3, a: f64) -> DVec3 {
    c + DQuat::from_axis_angle(n, a) * (p - c)
}

/// Where the ray through `s` meets the plane through `c` with normal `n`.
pub(super) fn plane_point(view: &View, s: DVec2, c: DVec3, n: DVec3) -> Option<DVec3> {
    let (o, d) = view.ray(s);
    let den = n.dot(d);
    if den.abs() < 1e-3 {
        return None;
    }
    let t = n.dot(c - o) / den;
    (t > 0.0).then(|| o + d * t)
}

/// The closest point on the line `a + u t` to the ray: its parameter t.
pub(super) fn along_line(o: DVec3, d: DVec3, a: DVec3, u: DVec3) -> Option<f64> {
    let w = o - a;
    let (dd, du, uu) = (d.dot(d), d.dot(u), u.dot(u));
    let den = dd * uu - du * du;
    if den.abs() <= 1e-14 * dd * uu {
        return None;
    }
    Some((dd * u.dot(w) - du * d.dot(w)) / den)
}

impl Session {
    pub(super) fn edit_wants_inference(&self) -> bool {
        matches!(self.tool.as_str(), MOVE | ROTATE | TAPE | PROTRACTOR)
            || (self.tool == OFFSET && matches!(self.edit, Some(EditOp::Offset { .. })))
            // Push/Pull matches what the engine snaps to, and Follow Me
            // stops where it snaps on the path (owner, 2026-11-12).
            || (self.tool == PUSH && matches!(self.edit, Some(EditOp::Push { .. })))
            || (self.tool == FOLLOW && matches!(self.edit, Some(EditOp::Follow { .. })))
            // Scale's grip goes level with what it snaps to.
            || (self.tool == SCALE && matches!(self.edit, Some(EditOp::Scale { .. })))
            // A texture's pins snap too.
            || (self.tool == TEXTURE && self.texpos_active())
    }

    /// The selection a tool works on: the selection, or else (Move, Rotate)
    /// the item under the cursor, or (Scale) what is connected to it.
    pub(super) fn working_selection(&self, s: DVec2, connected: bool) -> Selection {
        if !self.selection.is_empty() || !self.groups.is_empty() {
            return self.selection.clone();
        }
        let hit = pick::pick(&self.scene, &self.view(), s, self.settings.aperture)
            .map(|p| p.hit)
            .filter(|h| self.owner(*h).is_none());
        match hit {
            Some(h) if connected => click_select(self.work_model(), Some(h), 3),
            Some(h) => click_select(self.work_model(), Some(h), 1),
            None => Selection::default(),
        }
    }

    /// The protractor's plane before a rotation starts: the lock, the face
    /// under the cursor, the ground, else the view's main plane.
    fn protractor_normal(&self) -> DVec3 {
        if let Some(n) = self.rot_lock {
            return n;
        }
        if let Some(i) = &self.inference {
            // A curved face has no plane: the ground or the view's.
            if let Some(n) = i
                .face
                .and_then(|f| self.scene.face(f))
                .and_then(|f| f.flat_normal())
            {
                return n;
            }
            if i.kind == Kind::OnPlane
                && let Some((_, p)) = self.doc.assembly().active_work_plane()
            {
                return p.normal;
            }
            if i.kind == Kind::OnGround {
                return DVec3::Z;
            }
            // Snapped to a point or an edge: the face under the cursor, or
            // the ground if the point is on it.
            if let Some(s) = self.cursor {
                let (o, d) = self.view().ray(s);
                if let Some(n) = self
                    .scene
                    .ray_face(o, d)
                    .and_then(|(f, _)| self.scene.face(f))
                    .and_then(|f| f.flat_normal())
                {
                    return n;
                }
            }
            if i.point.z.abs() <= self.scene.tol.dist {
                return DVec3::Z;
            }
        }
        let f = self.view().f;
        let a = (0..3)
            .max_by(|&i, &j| f[i].abs().total_cmp(&f[j].abs()))
            .unwrap_or(2);
        AXES[a]
    }

    /// Up in Rotate: lock the protractor to the face under the cursor (or to
    /// blue); Right and Left lock it to red and green; Down releases.
    pub(super) fn rotate_arrow(&mut self, axis: Option<u8>, up: bool) {
        self.rot_lock = match (up, axis) {
            (true, _) => Some(
                self.inference
                    .as_ref()
                    .and_then(|i| i.face)
                    .and_then(|f| self.scene.face(f))
                    .and_then(|f| f.flat_normal())
                    .unwrap_or(DVec3::Z),
            ),
            (false, Some(a)) => Some(AXES[a as usize]),
            (false, None) => None,
        };
        self.overlay_dirty = true;
        self.dirty = true;
    }

    /// Hover and previews for the edit tools, after inference ran.
    pub(super) fn edit_hover(&mut self, s: DVec2, view: &View) {
        match self.tool.as_str() {
            PAINT => self.paint_hover(s, view),
            t if super::booleans::is_solid_tool(t) => self.solid_hover(s, view),
            TEXTURE => self.texpos_hover(s, view),
            FILLET => self.round_hover(s, view),
            super::trimming::TRIM_TOOL => self.trim_hover(s, view),
            super::trimming::PROJECT_TOOL => self.project_hover(s, view),
            super::drafting::DRAFT_TOOL => self.draft_hover(s, view),
            super::deforming::DEFORM_TOOL => self.deform_hover(s, view),
            super::unfolding::LAYFLAT_TOOL | super::unfolding::UNFOLD_TOOL => {
                self.unfold_hover(s, view)
            }
            super::holing::HOLE_TOOL => self.hole_hover(s, view),
            SHELL => self.shell_hover(s, view),
            LOFT => self.loft_hover(s, view),
            FOLLOW => self.follow_hover(s, view),
            PUSH => {
                if let Some(EditOp::Push { .. }) = &self.edit {
                    self.push_drag(s, view);
                } else {
                    // Only the open group's own faces can be pulled.
                    let h = self
                        .scene
                        .ray_face(view.ray(s).0, view.ray(s).1)
                        .filter(|(f, _)| !self.scene.face_owner.contains_key(f))
                        .map(|(f, t)| prism_view::Picked {
                            hit: Hit::Face(f),
                            point: view.ray(s).0 + view.ray(s).1 * t,
                        });
                    self.set_hover_pick(h);
                }
            }
            ERASE => {
                let mut h = edge_pick(&self.scene, view, s, self.settings.aperture);
                // A guide nearer than the edge wins.
                let g = self.guide_pick(view, s).filter(|(_, gd)| {
                    h.is_none_or(|p| {
                        view.to_screen(p.point)
                            .is_none_or(|(q, _)| q.distance(s) > *gd)
                    })
                });
                if g.is_some() {
                    h = None;
                }
                let g = g.map(|(id, _)| id);
                if g != self.hover_guide {
                    self.hover_guide = g;
                    self.overlay_dirty = true;
                    self.dirty = true;
                }
                self.set_hover_pick(h);
                // The Eraser takes an arc's whole curve.
                let curve = match h.map(|p| p.hit) {
                    Some(Hit::Edge(e)) => self.work_model().curve_edges(e),
                    _ => Vec::new(),
                };
                // A closed group under the cursor, with no loose edge nearer.
                let group = if h.is_none() && g.is_none() {
                    self.erase_group_at(view, s)
                } else {
                    None
                };
                if let Some(EditOp::Erase {
                    edges,
                    guides,
                    groups,
                    hide,
                    soften,
                }) = &mut self.edit
                {
                    let g = if soften.is_some() || *hide { None } else { g };
                    let mut more = false;
                    if soften.is_none()
                        && let Some(group) = group
                    {
                        more |= groups.insert(group);
                    }
                    for e in curve {
                        more |= edges.insert(e);
                    }
                    if let Some(g) = g {
                        more |= guides.insert(g);
                    }
                    if more {
                        self.overlay_dirty = true;
                        self.dirty = true;
                    }
                }
                self.erase_between(s, view);
            }
            OFFSET => self.offset_hover(s, view),
            TAPE => self.tape_drag(),
            PROTRACTOR => self.transform_drag(s, view),
            SCALE => {
                // What a click would pick shows while nothing is selected.
                if self.edit.is_none()
                    && self.selection.is_empty()
                    && self.groups.is_empty()
                    && !self.cage_active()
                {
                    let h = pick::pick(&self.scene, view, s, self.settings.aperture);
                    self.set_hover_pick(h);
                } else if self.hover.is_some() {
                    self.set_hover_pick(None);
                }
                self.scale_hover(s, view);
            }
            MOVE | ROTATE => {
                if self.edit.is_none() && self.selection.is_empty() {
                    let h = pick::pick(&self.scene, view, s, self.settings.aperture);
                    self.set_hover_pick(h);
                } else if self.hover.is_some() {
                    self.set_hover_pick(None);
                }
                if self.tool == MOVE {
                    self.turn_grips_hover(s, view);
                }
                self.transform_drag(s, view);
            }
            _ => {}
        }
        // A closed group's faces and edges are not these tools' to change:
        // say how to get at them (tool pass part 2).
        let over = matches!(self.tool.as_str(), PUSH | OFFSET | FILLET | FOLLOW | SHELL)
            && self.edit.is_none()
            && self.hover.is_none()
            && self
                .scene
                .ray_face(view.ray(s).0, view.ray(s).1)
                .is_some_and(|(f, _)| self.scene.face_owner.contains_key(&f));
        if over != self.over_closed_group {
            self.over_closed_group = over;
            self.dirty = true;
        }
    }

    /// A fast drag of the Eraser jumps between mouse moves: the edges
    /// under the line from the last position to this one go too
    /// (Drawing & Edit Polish part 4).
    fn erase_between(&mut self, s: DVec2, view: &View) {
        let prev = self.erase_last.replace(s);
        if !matches!(self.edit, Some(EditOp::Erase { .. })) {
            self.erase_last = None;
            return;
        }
        let Some(prev) = prev else { return };
        let n = (prev.distance(s) / ERASE_STEP).ceil() as usize;
        let mut found = BTreeSet::new();
        for k in 1..n {
            let q = prev.lerp(s, k as f64 / n as f64);
            if let Some(Hit::Edge(e)) =
                edge_pick(&self.scene, view, q, self.settings.aperture).map(|p| p.hit)
            {
                found.extend(self.work_model().curve_edges(e));
            }
        }
        if let Some(EditOp::Erase { edges, .. }) = &mut self.edit {
            let before = edges.len();
            edges.extend(found);
            if edges.len() != before {
                self.overlay_dirty = true;
                self.dirty = true;
            }
        }
    }

    pub(super) fn set_hover_pick(&mut self, h: Option<prism_view::Picked>) {
        if h.map(|p| p.hit) != self.hover.map(|p| p.hit) {
            self.highlight_dirty = true;
            self.dirty = true;
        }
        self.hover = h;
    }

    /// What the inference engine snapped to, for Push/Pull to match its
    /// height: points, edges and arcs, crossings, guides, and lines from
    /// other points square to the push. Not the pushed face's own, which
    /// moves with it.
    fn push_inferred(&self) -> Option<(String, DVec3)> {
        let Some(EditOp::Push { face, n, .. }) = &self.edit else {
            return None;
        };
        let i = self.inference.as_ref()?;
        let f = self.work_model().face(*face)?;
        let own_edge = i.edge.is_some_and(|e| f.edge_ids().any(|x| x == e));
        let own_vertex = i
            .vertex
            .is_some_and(|v| f.loops().flatten().any(|x| *x == v));
        if own_edge || own_vertex || i.face == Some(*face) {
            return None;
        }
        let usable = match i.kind {
            Kind::Guide => i.guides.first().is_some_and(|g| g.dir.dot(*n).abs() < 1e-6),
            k => k.is_point() || matches!(k, Kind::OnEdge | Kind::OnArc),
        };
        usable.then(|| (format!("Match {}", i.label), i.point))
    }

    fn push_drag(&mut self, s: DVec2, view: &View) {
        let inferred = self.push_inferred();
        let units = self.step_units();
        let Some(EditOp::Push {
            face,
            p0,
            n,
            d,
            snap,
            ..
        }) = &mut self.edit
        else {
            return;
        };
        let face = *face;
        let (o, dir) = view.ray(s);
        let mut t = along_line(o, dir, *p0, *n).unwrap_or(*d);
        *snap = None;
        let ap = self.settings.aperture;
        let mut best = f64::MAX;
        for &(_, p) in &self.scene.vertices {
            if let Some((q, _)) = view.to_screen(p) {
                let dd = q.distance(s);
                if dd < PUSH_MATCH * ap && dd < best {
                    best = dd;
                    t = (p - *p0).dot(*n);
                    *snap = Some(("Match Endpoint".to_owned(), p));
                }
            }
        }
        // An edge's middle in sight (owner, 2026-11-09), as in SketchUp;
        // an end as near wins.
        let tol = self.scene.tol.dist;
        for e in &self.scene.edges {
            let p = e.curve.point(e.a, e.b, 0.5);
            if let Some((q, _)) = view.to_screen(p) {
                let dd = q.distance(s);
                let in_sight = || {
                    let (o, d) = view.ray(q);
                    let tp = (p - o).dot(d) / d.length_squared();
                    self.scene
                        .ray_face(o, d)
                        .is_none_or(|(_, t)| (tp - t) * d.length() <= tol)
                };
                if dd < PUSH_MATCH * ap && dd < best && in_sight() {
                    best = dd;
                    t = (p - *p0).dot(*n);
                    *snap = Some(("Match Midpoint".to_owned(), p));
                }
            }
        }
        // Whatever else the inference engine snaps to (an edge, an arc, a
        // crossing, a guide, a point lined up along the face): its height
        // (owner, 2026-11-12: edges were not matched).
        if snap.is_none()
            && let Some((label, p)) = inferred
        {
            t = (p - *p0).dot(*n);
            *snap = Some((label, p));
        }
        // Over a face parallel to the pushed one: pull level with it
        // (a lower stair step up to the next).
        if snap.is_none()
            && let Some((g, tg)) = self.scene.ray_face(o, dir).filter(|(g, _)| *g != face)
            && let Some(gf) = self.scene.face(g)
            && gf
                .flat_normal()
                .is_some_and(|g| self.scene.tol.parallel(g, *n))
        {
            let q = o + dir * tg;
            t = (q - *p0).dot(*n);
            *snap = Some(("On Face".to_owned(), q));
        }
        if snap.is_none() && n.z.abs() > 0.3 {
            let tg = -p0.z / n.z;
            let gp = *p0 + *n * tg;
            if view
                .to_screen(gp)
                .is_some_and(|(q, _)| q.distance(s) < PUSH_GROUND * ap)
            {
                t = tg;
                *snap = Some(("On Ground".to_owned(), gp));
            }
        }
        if snap.is_none()
            && let (Some((a, _)), Some((b, _))) =
                (view.to_screen(*p0 + *n * t), view.to_screen(*p0))
            && a.distance(b) < PUSH_ZERO
        {
            t = 0.0;
        }
        // Nothing snapped: the distance rounds to the step the zoom gives
        // there (DECISIONS #51).
        if snap.is_none()
            && let Some(units) = units
            && let Some((_, depth)) = view.to_screen(*p0 + *n * t)
        {
            let step = crate::units::nice_step(view.units_per_px(depth), units);
            t = crate::units::round_to(t, step);
        }
        *d = t;
        self.stop_at_faces();
        self.update_preview();
    }

    /// Push/Pull stops at the first face in its way (owner, 2026-11-09),
    /// and says so; Alt's new loop is not limited.
    fn stop_at_faces(&mut self) {
        let Some(EditOp::Push {
            face,
            p0,
            n,
            d,
            new_loop: false,
            ..
        }) = self.edit.clone()
        else {
            return;
        };
        let lim = prism_ops::reach::limit(self.work_model(), face, d);
        if (lim - d).abs() > self.scene.tol.dist
            && let Some(EditOp::Push {
                d: dd, snap: ss, ..
            }) = &mut self.edit
        {
            *dd = lim;
            *ss = Some(("Stops at Face".to_owned(), p0 + n * lim));
        }
    }

    fn transform_drag(&mut self, s: DVec2, view: &View) {
        let Some(i) = self.inference.clone() else {
            return;
        };
        let shift = self.shift_held;
        // Move: Smart Guides adjust where the cursor puts it.
        if let Some(EditOp::Move { from, joint, .. }) = &self.edit {
            let (from, joint) = (*from, *joint);
            // A component that glues lies on the face under the cursor, or
            // slides along its own (brief 62 part A).
            if let Some(slide) = self.glue_move_hover(view, s, from) {
                let d = slide.unwrap_or(i.point - from);
                if let Some(EditOp::Move { delta, .. }) = &mut self.edit {
                    *delta = d;
                }
                self.update_preview();
                return;
            }
            let raw = i.point - from;
            let d = self.smart_adjust(raw, view);
            let d = self.joint_clamp_delta(joint, d);
            if let Some(EditOp::Move { delta, .. }) = &mut self.edit {
                *delta = d;
            }
            self.update_preview();
            return;
        }
        let (c, n, start, rotate, joint) = match &self.edit {
            Some(EditOp::Rotate {
                centre,
                normal,
                u0,
                joint,
                ..
            }) => (*centre, *normal, *u0, true, *joint),
            Some(EditOp::Protractor {
                centre, normal, u0, ..
            }) => (*centre, *normal, *u0, false, None),
            _ => return,
        };
        let Some(p) = plane_point(view, s, c, n) else {
            return;
        };
        let v = p - c;
        if v.length() <= 0.0 {
            return;
        }
        let u = v.normalize();
        let a = start.map(|a0| {
            let a = n.dot(a0.cross(u)).atan2(a0.dot(u));
            if shift {
                (a / SHIFT_STEP).round() * SHIFT_STEP
            } else {
                let r = (a / SOFT_STEP).round() * SOFT_STEP;
                let soft = ((a - r).abs() < SOFT_REACH).then_some(r);
                // Smart Guides: turn to face the same way as a neighbour,
                // or square to it.
                if rotate {
                    self.smart_turn(a, soft, c, n, v, view)
                } else {
                    soft.unwrap_or(a)
                }
            }
        });
        if shift {
            self.smart_clear();
        }
        let a = a.map(|v| self.joint_clamp_angle(joint, n, v));
        if let Some(EditOp::Rotate { u1, angle, .. } | EditOp::Protractor { u1, angle, .. }) =
            &mut self.edit
        {
            *u1 = Some(u);
            if let Some(a) = a {
                *angle = a;
            }
        }
        self.update_preview();
    }

    /// Show the step in progress on a copy of the model.
    pub(super) fn update_preview(&mut self) {
        // Follow Me keeps the sweep it previewed for its path.
        if matches!(self.edit, Some(EditOp::Follow { .. })) {
            return;
        }
        // Groups moving: the preview is the document with the step applied.
        if !self.groups.is_empty()
            && let Some(e @ (EditOp::Move { .. } | EditOp::Rotate { .. } | EditOp::Scale { .. })) =
                &self.edit
        {
            let scene = self.transform_command(e).map(|c| self.preview_of(&c));
            self.set_preview_scene(scene);
            self.overlay_dirty = true;
            self.dirty = true;
            return;
        }
        // A whole body moved or turned rigidly: move what is drawn instead
        // of rebuilding the model (big imported meshes stay smooth).
        if !self.moves_part_of_live_body()
            && let Some(scene) = self.rigid_preview()
        {
            self.refused = None;
            self.set_preview_scene(Some(scene));
            self.overlay_dirty = true;
            self.dirty = true;
            return;
        }
        let base = self.work_model();
        let refused = match &self.edit {
            Some(EditOp::Push {
                face, d, new_loop, ..
            }) => Command::PushPull {
                face: *face,
                distance: *d,
                new_loop: *new_loop,
            }
            .refusal(base),
            Some(EditOp::Offset { face, d, .. }) => Command::Offset {
                face: *face,
                distance: *d,
            }
            .refusal(base),
            Some(e @ (EditOp::Move { .. } | EditOp::Rotate { .. } | EditOp::Scale { .. })) => {
                self.transform_command(e).and_then(|c| c.refusal(base))
            }
            _ => None,
        };
        // Built from a copy, beside the window in the app (brief 59 Part B),
        // with the command letting go would run when it is exactly that.
        type Job = Box<dyn FnOnce() -> Option<Model> + Send>;
        let job: Option<(Option<Command>, Job)> = match &self.edit {
            Some(EditOp::Push {
                face, d, new_loop, ..
            }) => {
                let (mut m, face, d, new_loop) = (base.clone(), *face, *d, *new_loop);
                let c = (d.abs() > 0.0).then_some(Command::PushPull {
                    face,
                    distance: d,
                    new_loop,
                });
                Some((
                    c,
                    Box::new(move || {
                        if d.abs() > 0.0 {
                            prism_ops::push_pull(&mut m, face, d, new_loop);
                        }
                        Some(m)
                    }) as Job,
                ))
            }
            Some(EditOp::Offset { face, d, .. }) => {
                let (mut m, face, d) = (base.clone(), *face, *d);
                let c = (d.abs() > 0.0).then_some(Command::Offset { face, distance: d });
                Some((
                    c,
                    Box::new(move || {
                        if d.abs() > 0.0 {
                            prism_ops::offset::offset(&mut m, face, d);
                        }
                        Some(m)
                    }) as Job,
                ))
            }
            Some(e @ (EditOp::Move { .. } | EditOp::Rotate { .. } | EditOp::Scale { .. })) => {
                let live = self.live_stack();
                self.transform_command(e).map(|c| {
                    let mut m = base.clone();
                    let key = c.clone();
                    (
                        Some(key),
                        Box::new(move || {
                            // Live features (a loft through the sections
                            // moved, brief 66 part 4) run again as it goes.
                            match live {
                                Some(stack) => {
                                    let (_, shown, _) = stack.edit(&m, c.targets(), |x| c.apply(x));
                                    m = shown;
                                }
                                None => c.apply(&mut m),
                            }
                            Some(m)
                        }) as Job,
                    )
                })
            }
            _ => None,
        };
        self.refused = refused;
        match job {
            Some((commits_as, job)) => self.request_preview(commits_as, job),
            None => self.set_preview(None),
        }
        self.overlay_dirty = true;
        self.dirty = true;
    }

    /// The preview of a move or rotation that moves whole faces and edges
    /// only, made by moving the drawn scene. None if it changes any face's
    /// shape (then the model is rebuilt), or is a copy.
    /// Whether the step moves only part of a body with live features:
    /// then they run again, and what is drawn cannot just be moved.
    fn moves_part_of_live_body(&self) -> bool {
        let verts = match &self.edit {
            Some(EditOp::Move { verts, .. } | EditOp::Rotate { verts, .. }) => verts,
            _ => return false,
        };
        let asm = self.doc.assembly();
        let def = asm.context_def(&self.ctx).unwrap_or(prism_doc::ROOT);
        asm.def(def).is_some_and(|d| d.stack.is_some())
            && self
                .work_model()
                .vertices()
                .any(|(v, _)| !verts.contains(&v))
    }

    fn rigid_preview(&self) -> Option<prism_view::Scene> {
        match &self.edit {
            Some(EditOp::Move {
                verts,
                delta,
                copy: false,
                ..
            }) => {
                let d = *delta;
                self.scene.rigidly_moved(verts, |p| p + d, |n| n)
            }
            Some(EditOp::Rotate {
                verts,
                centre,
                normal,
                angle,
                copy: false,
                u0: Some(_),
                ..
            }) => {
                let q = DQuat::from_axis_angle(normal.normalize(), *angle);
                let c = *centre;
                self.scene
                    .rigidly_moved(verts, |p| c + q * (p - c), |n| q * n)
            }
            _ => None,
        }
    }

    /// How a move, rotation or scale in progress changes the selected
    /// groups (their blue boxes follow it).
    pub(super) fn group_change(&self) -> Option<Change> {
        match self.edit.as_ref()? {
            EditOp::Move { delta, .. } => Some(Change::Translate { by: *delta }),
            EditOp::Rotate {
                centre,
                normal,
                angle,
                u0,
                ..
            } => u0.as_ref().map(|_| Change::Rotate {
                centre: *centre,
                axis: *normal,
                angle: *angle,
            }),
            EditOp::Scale { anchor, k, .. } => Some(Change::Scale {
                centre: *anchor,
                factor: *k,
            }),
            _ => None,
        }
    }

    /// The command a move, rotation or scale in progress would commit.
    /// The open body's live features, in the coordinates of the model
    /// tools work on (the world's, with a group open). None when it has
    /// none.
    fn live_stack(&self) -> Option<prism_doc::Stack> {
        let asm = self.doc.assembly();
        let def = asm.context_def(&self.ctx).unwrap_or(prism_doc::ROOT);
        let mut stack = asm.def(def)?.stack.clone()?;
        if !self.ctx.is_empty() {
            stack.moved(&self.to_world);
        }
        Some(stack)
    }

    pub(super) fn transform_command(&self, e: &EditOp) -> Option<Command> {
        if let Some(c) = self.glue_command(e) {
            return Some(c);
        }
        match e {
            EditOp::Move {
                selection,
                verts,
                delta,
                copy,
                joint,
                ..
            } => {
                let geometry = (!selection.is_empty()).then(|| {
                    if *copy {
                        Command::Copy {
                            selection: selection.clone(),
                            step: Motion::Translate { by: *delta },
                            count: 1,
                        }
                    } else {
                        Command::Translate {
                            vertices: verts.clone(),
                            by: *delta,
                        }
                    }
                });
                self.with_groups(geometry, Change::Translate { by: *delta }, *copy, *joint)
            }
            EditOp::Rotate {
                centre,
                normal,
                angle,
                selection,
                verts,
                copy,
                u0,
                joint,
                ..
            } => {
                u0.as_ref()?;
                let geometry = (!selection.is_empty()).then(|| {
                    if *copy {
                        Command::Copy {
                            selection: selection.clone(),
                            step: Motion::Rotate {
                                centre: *centre,
                                axis: *normal,
                                angle: *angle,
                            },
                            count: 1,
                        }
                    } else {
                        Command::Rotate {
                            vertices: verts.clone(),
                            centre: *centre,
                            axis: *normal,
                            angle: *angle,
                        }
                    }
                });
                let change = Change::Rotate {
                    centre: *centre,
                    axis: *normal,
                    angle: *angle,
                };
                self.with_groups(geometry, change, *copy, *joint)
            }
            EditOp::Scale { anchor, k, .. } if self.cage_active() => {
                self.cage_command(prism_ops::transform::scaling(*anchor, *k))
            }
            EditOp::Scale {
                anchor, k, verts, ..
            } => {
                let geometry = (!verts.is_empty()).then(|| Command::Scale {
                    vertices: verts.clone(),
                    centre: *anchor,
                    factor: *k,
                });
                let change = Change::Scale {
                    centre: *anchor,
                    factor: *k,
                };
                self.with_groups(geometry, change, false, None)
            }
            _ => None,
        }
    }

    /// A left press with an edit tool.
    pub(super) fn edit_press(&mut self, s: DVec2, n_clicks: u32, shift: bool, ctrl: bool) {
        match self.tool.as_str() {
            PAINT => self.paint_press(shift, ctrl),
            t if super::booleans::is_solid_tool(t) => self.solid_press(s),
            TEXTURE => self.texpos_press(s),
            FILLET => self.round_press(s, n_clicks, shift, ctrl),
            super::trimming::TRIM_TOOL => self.trim_press(s),
            super::trimming::PROJECT_TOOL => self.project_press(),
            super::drafting::DRAFT_TOOL => self.draft_press(),
            super::deforming::DEFORM_TOOL => self.deform_press(s),
            super::unfolding::LAYFLAT_TOOL | super::unfolding::UNFOLD_TOOL => self.unfold_press(s),
            super::holing::HOLE_TOOL => self.hole_press(s),
            SHELL => self.shell_press(s, shift),
            LOFT => self.loft_press(s, shift),
            FOLLOW => self.follow_press(s),
            PUSH => self.push_press(s, n_clicks),
            ERASE => {
                let mut edges = BTreeSet::new();
                if let Some(Hit::Edge(e)) = self.hover.map(|p| p.hit) {
                    edges.extend(self.work_model().curve_edges(e));
                }
                let soften = ctrl.then_some(!shift);
                // Softening leaves guides and groups alone.
                let (guides, groups) = if soften.is_some() {
                    (BTreeSet::new(), BTreeSet::new())
                } else {
                    let view = self.view();
                    let group = if edges.is_empty() && self.hover_guide.is_none() {
                        self.erase_group_at(&view, s)
                    } else {
                        None
                    };
                    (
                        self.hover_guide.into_iter().collect(),
                        group.into_iter().collect(),
                    )
                };
                // Shift hides groups and loose edges; guides cannot hide.
                let hide = shift && soften.is_none();
                let guides = if hide { BTreeSet::new() } else { guides };
                self.edit = Some(EditOp::Erase {
                    edges,
                    guides,
                    groups,
                    hide,
                    soften,
                });
                self.erase_last = Some(s);
                self.overlay_dirty = true;
            }
            OFFSET => self.offset_press(s, n_clicks),
            TAPE => self.tape_press(n_clicks),
            PROTRACTOR => self.protractor_press(s),
            MOVE => self.move_press(s),
            ROTATE => self.rotate_press(s),
            SCALE => self.scale_press(s),
            _ => {}
        }
    }

    pub(super) fn edit_release(&mut self, s: DVec2) {
        if self.tool == super::deforming::DEFORM_TOOL {
            self.deform_release();
            return;
        }
        if self.tool == SHELL && (self.shell_handle_release() || self.rim_release()) {
            return;
        }
        if self.tool == FILLET {
            self.round_release();
            return;
        }
        if self.tool == FOLLOW {
            self.follow_release(s);
            return;
        }
        if self.tool == TEXTURE {
            self.texpos_release();
            return;
        }
        if self.tool == LOFT {
            self.loft_release();
            return;
        }
        let view = self.view();
        match &mut self.edit {
            Some(EditOp::Erase {
                edges,
                guides,
                groups,
                hide,
                soften,
            }) => {
                let soften = *soften;
                if *hide {
                    // Shift: groups and loose edges are hidden, not
                    // erased, in one step.
                    let instances = std::mem::take(groups);
                    let hidden_edges = std::mem::take(edges);
                    self.edit = None;
                    let mut commands = Vec::new();
                    let last = (instances.clone(), hidden_edges.clone());
                    if !instances.is_empty() {
                        self.groups.retain(|g| !instances.contains(g));
                        commands.push(Command::SetHidden {
                            instances,
                            hidden: true,
                        });
                    }
                    if !hidden_edges.is_empty() {
                        self.selection.edges.retain(|e| !hidden_edges.contains(e));
                        commands.push(Command::HideLoose {
                            edges: hidden_edges,
                            faces: BTreeSet::new(),
                            hidden: true,
                        });
                    }
                    let done = match commands.len() {
                        0 => false,
                        1 => {
                            let c = commands.remove(0);
                            self.run(c)
                        }
                        _ => self.run(Command::Batch { commands }),
                    };
                    if done {
                        // Unhide Last brings back what this drag hid.
                        self.last_hidden = last.0;
                        self.last_hidden_loose = (last.1, BTreeSet::new());
                    }
                    return;
                }
                let selection = Selection {
                    edges: std::mem::take(edges),
                    guides: std::mem::take(guides),
                    ..Default::default()
                };
                let instances = std::mem::take(groups);
                self.edit = None;
                match soften {
                    Some(soft) if !selection.edges.is_empty() => {
                        self.run(Command::Soften {
                            edges: selection.edges,
                            soft,
                        });
                    }
                    None if !selection.is_empty() || !instances.is_empty() => {
                        let mut commands = Vec::new();
                        if !selection.is_empty() {
                            commands.push(Command::Erase { selection });
                        }
                        if !instances.is_empty() {
                            self.groups.retain(|g| !instances.contains(g));
                            commands.push(Command::EraseInstances { instances });
                        }
                        self.run(Command::Batch { commands });
                    }
                    _ => {}
                }
                self.overlay_dirty = true;
            }
            Some(EditOp::Push { pressed, .. }) => {
                // Pressed, dragged and released: the pull is done.
                if pressed.take().is_some_and(|p| p.distance(s) >= DRAG_MIN) {
                    self.finish_edit();
                }
            }
            Some(
                EditOp::Rotate {
                    pressed,
                    u0,
                    centre,
                    normal,
                    ..
                }
                | EditOp::Protractor {
                    pressed,
                    u0,
                    centre,
                    normal,
                    ..
                },
            ) => {
                let dragged = pressed.take().is_some_and(|p| p.distance(s) >= DRAG_MIN);
                // Released after a drag from the centre: the drag sets the start arm.
                if dragged
                    && u0.is_none()
                    && let Some(q) = plane_point(&view, s, *centre, *normal)
                    && q.distance(*centre) > 0.0
                {
                    *u0 = Some((q - *centre).normalize());
                    self.overlay_dirty = true;
                } else if dragged && u0.is_some() && self.tool == MOVE {
                    // Dragged from one of Move's rotate grips: done.
                    self.finish_edit();
                }
            }
            _ => {}
        }
    }

    fn push_press(&mut self, s: DVec2, n_clicks: u32) {
        if let Some(EditOp::Push { face, d, .. }) = self.edit.clone() {
            // A quick second click without pulling repeats the last distance.
            if n_clicks == 2
                && d.abs() <= self.scene.tol.dist
                && let Some(last) = self.last_push
            {
                self.edit = None;
                self.set_preview(None);
                self.commit_push(face, last.0, last.1);
                return;
            }
            self.finish_edit();
            return;
        }
        let view = self.view();
        let (o, dir) = view.ray(s);
        // Only the open group's own faces: a closed group's are not pulled.
        let Some((face, t)) = self
            .scene
            .ray_face(o, dir)
            .filter(|(f, _)| !self.scene.face_owner.contains_key(f))
        else {
            return;
        };
        let p0 = o + dir * t;
        // A cylinder face pulls straight out from its axis at the click
        // (a new radius).
        let n = self.scene.face(face).map_or(DVec3::Z, |f| match &f.curved {
            Some(c) => c.surface.normal_at(p0),
            None => f.normal,
        });
        self.edit = Some(EditOp::Push {
            face,
            p0,
            n,
            d: 0.0,
            new_loop: self.alt_loop,
            snap: None,
            pressed: Some(s),
        });
        self.last_op = None;
        self.overlay_dirty = true;
    }

    fn commit_push(&mut self, face: FaceId, d: f64, new_loop: bool) {
        // A new loop is for one pull (owner, 2026-11-11: it stayed on
        // unseen and left faces behind).
        self.alt_loop = false;
        if self.run_reusing(Command::PushPull {
            face,
            distance: d,
            new_loop,
        }) {
            self.last_push = Some((d, new_loop));
            self.last_op = Some(LastOp::Push { face, d, new_loop });
        }
    }

    fn move_press(&mut self, s: DVec2) {
        if self.edit.is_some() {
            self.finish_edit();
            return;
        }
        // A rotate grip turns the selection instead.
        if self.turn_grip_press(s) {
            return;
        }
        let groups = self.groups_for_tool(s);
        if self.locked_selected() {
            return;
        }
        let selection = self.working_selection(s, false);
        if selection.is_empty() && !groups {
            return;
        }
        let Some(i) = self.inference.clone() else {
            return;
        };
        let verts = selection.all_vertices(self.work_model());
        self.smart_begin_move(&verts);
        // A Slide joint on the one part selected keeps the drag along its
        // own axis (Fit & Mechanisms part 1). Not while copying.
        let joint = (!self.ctrl_copy)
            .then(|| self.joint_for_edit(&selection, false))
            .flatten()
            .map(|(id, _)| id);
        self.edit = Some(EditOp::Move {
            from: i.point,
            selection,
            verts,
            delta: DVec3::ZERO,
            copy: self.ctrl_copy,
            joint,
        });
        self.after_start();
    }

    fn rotate_press(&mut self, s: DVec2) {
        match &mut self.edit {
            None => {
                // The selection, or with nothing selected the item under
                // the cursor alone, as in SketchUp (DECISIONS #26): a
                // hovered face twists, and the faces attached to it fold.
                let groups = self.groups_for_tool(s);
                if self.locked_selected() {
                    return;
                }
                let selection = self.working_selection(s, false);
                if selection.is_empty() && !groups {
                    return;
                }
                let Some(i) = self.inference.clone() else {
                    return;
                };
                // A Hinge joint on the one part selected overrides the
                // usual face-hover plane: it turns about its own axis
                // (Fit & Mechanisms part 1). Not while copying: the copy
                // is not the joint's own part.
                let joint = (!self.ctrl_copy)
                    .then(|| self.joint_for_edit(&selection, true))
                    .flatten();
                // A wheel turns about its own axle, a hinge with no limit
                // (brief 57 part 5).
                let axle = (joint.is_none() && !self.ctrl_copy)
                    .then(|| self.wheel_axle(&selection))
                    .flatten();
                let (centre, normal) = match (&joint, axle) {
                    // A Ball turns about its centre, any way: the usual
                    // plane, through the centre (Fit & Mechanisms part 2).
                    (Some((_, j)), _) if j.kind == prism_doc::JointKind::Ball => {
                        (j.axis_origin, self.protractor_normal())
                    }
                    (Some((_, j)), _) => (j.axis_origin, j.axis_dir),
                    (None, Some(a)) => a,
                    (None, None) => (i.point, self.protractor_normal()),
                };
                let verts = selection.all_vertices(self.work_model());
                self.smart_begin_turn(&verts, normal);
                self.edit = Some(EditOp::Rotate {
                    centre,
                    normal,
                    u0: None,
                    u1: None,
                    angle: 0.0,
                    selection,
                    verts,
                    copy: self.ctrl_copy,
                    pressed: Some(s),
                    joint: joint.map(|(id, _)| id),
                });
                self.after_start();
            }
            Some(EditOp::Rotate { u0, u1, .. }) if u0.is_none() => {
                if let Some(u) = *u1 {
                    *u0 = Some(u);
                    self.overlay_dirty = true;
                }
            }
            Some(_) => self.finish_edit(),
        }
    }

    fn protractor_press(&mut self, s: DVec2) {
        match &mut self.edit {
            None => {
                let Some(i) = self.inference.clone() else {
                    return;
                };
                let normal = self.protractor_normal();
                self.edit = Some(EditOp::Protractor {
                    centre: i.point,
                    normal,
                    u0: None,
                    u1: None,
                    angle: 0.0,
                    pressed: Some(s),
                });
                self.after_start();
            }
            Some(EditOp::Protractor { u0, u1, .. }) if u0.is_none() => {
                if let Some(u) = *u1 {
                    *u0 = Some(u);
                    self.overlay_dirty = true;
                }
            }
            Some(_) => self.finish_edit(),
        }
    }

    pub(super) fn after_start(&mut self) {
        self.last_op = None;
        self.lock = prism_infer::Lock::None;
        self.mem.clear();
        self.overlay_dirty = true;
        self.refresh();
    }

    /// Commit the step in progress.
    pub(super) fn finish_edit(&mut self) {
        let Some(e) = self.edit.take() else {
            return;
        };
        self.smart_end();
        self.set_preview(None);
        self.typed.clear();
        self.lock = prism_infer::Lock::None;
        match e {
            EditOp::Push {
                face, d, new_loop, ..
            } => {
                if d.abs() > self.scene.tol.dist {
                    self.commit_push(face, d, new_loop);
                }
            }
            EditOp::Erase { .. } => {}
            ref t if self.finish_construct(t) => {}
            ref t => {
                let still = match t {
                    EditOp::Move { delta, .. } => {
                        delta.length() <= self.scene.tol.dist
                            && !matches!(self.glue_aim, Some(super::glueing::Aim::Onto(..)))
                    }
                    EditOp::Rotate { angle, .. } => angle.abs() < 1e-12,
                    EditOp::Scale { k, .. } => (*k - DVec3::ONE).abs().max_element() < 1e-12,
                    _ => true,
                };
                if !still
                    && let Some(c) = self.transform_command(t)
                    && !self.glue_refused(&c)
                    && self.run(c)
                {
                    self.last_op = Some(LastOp::Edit(t.clone()));
                    self.note_dup(t, 1);
                }
            }
        }
        self.glue_aim = None;
        self.glue_sign = None;
        // A copy is for one move or turn at a time (Ctrl+D repeats it).
        self.ctrl_copy = false;
        self.mem.clear();
        self.overlay_dirty = true;
        self.dirty = true;
    }

    /// Esc during an edit step.
    pub(super) fn cancel_edit(&mut self) {
        self.smart_end();
        if self.edit.take().is_some() {
            self.set_preview(None);
        }
    }

    /// Ctrl tapped: toggle copy (Move, Rotate), before the first click (for
    /// the next one) or while it is in progress.
    pub(super) fn toggle_copy(&mut self) {
        // Only while moving or rotating, so Ctrl+Z and other shortcuts do
        // not flip it (as in the feel test).
        if self.tool == TAPE {
            self.measure_only = !self.measure_only;
            self.overlay_dirty = true;
            self.dirty = true;
            return;
        }
        // Before the first click: copy is on for the next move or turn.
        if self.edit.is_none() && matches!(self.tool.as_str(), MOVE | ROTATE) {
            self.ctrl_copy = !self.ctrl_copy;
            self.overlay_dirty = true;
            self.dirty = true;
            return;
        }
        if let Some(EditOp::Move { copy, .. } | EditOp::Rotate { copy, .. }) = &mut self.edit {
            *copy = !*copy;
            self.ctrl_copy = *copy;
            self.update_preview();
            self.overlay_dirty = true;
        }
    }

    /// Alt tapped: toggle Push/Pull's new loop.
    pub(super) fn toggle_loop(&mut self) {
        if self.tool != PUSH {
            return;
        }
        self.alt_loop = !self.alt_loop;
        if let Some(EditOp::Push { new_loop, .. }) = &mut self.edit {
            *new_loop = self.alt_loop;
            self.update_preview();
        }
        self.overlay_dirty = true;
    }

    /// Enter with typed text while an edit step is in progress. Returns
    /// true if it was used.
    pub(super) fn edit_enter(&mut self, text: &str) -> bool {
        let nf = self.number;
        let Some(e) = self.edit.clone() else {
            return false;
        };
        if self.construct_enter(&e, text).is_some() {
            self.refresh();
            return true;
        }
        match e {
            EditOp::Push {
                face, d, new_loop, ..
            } => {
                let Some(v) = nf.length(text) else {
                    return true;
                };
                self.edit = None;
                self.set_preview(None);
                // The pull's side, and a typed minus turns it round.
                let sign = if d < 0.0 { -1.0 } else { 1.0 };
                self.commit_push(face, sign * v, new_loop);
            }
            EditOp::Move {
                mut delta,
                joint,
                from,
                ..
            } => {
                // A typed point: where the start point goes, or how far.
                if let Some((p, relative)) = nf.point(text) {
                    let p = DVec3::from_array(p);
                    let d = if relative { p } else { p - from };
                    let d = self.joint_clamp_delta(joint, d);
                    if let Some(EditOp::Move { delta, .. }) = &mut self.edit {
                        *delta = d;
                    }
                    self.finish_edit();
                    return true;
                }
                let Some(v) = nf.length(text) else {
                    return true;
                };
                let mut dir = delta.normalize_or_zero();
                if let prism_infer::Lock::Axis(a) = self.lock {
                    let ax = AXES[a as usize];
                    dir = if dir.dot(ax) < 0.0 { -ax } else { ax };
                }
                if dir == DVec3::ZERO {
                    dir = DVec3::X;
                }
                delta = self.joint_clamp_delta(joint, dir * v);
                if let Some(EditOp::Move { delta: d, .. }) = &mut self.edit {
                    *d = delta;
                }
                self.finish_edit();
            }
            EditOp::Rotate {
                u0: Some(_),
                joint,
                normal,
                ..
            } => {
                let Ok(deg) = text.trim().trim_end_matches('°').parse::<f64>() else {
                    return true;
                };
                let a = self.joint_clamp_angle(joint, normal, deg.to_radians());
                if let Some(EditOp::Rotate { angle, .. }) = &mut self.edit {
                    *angle = a;
                }
                self.finish_edit();
            }
            EditOp::Scale { grip, .. } => {
                let Ok(k) = text.trim().trim_end_matches(['x', '×']).parse::<f64>() else {
                    return true;
                };
                if k > 0.0 {
                    let f = self.scale_factor(grip, k);
                    if let Some(EditOp::Scale { k: kk, .. }) = &mut self.edit {
                        *kk = f;
                    }
                    self.finish_edit();
                }
            }
            _ => return false,
        }
        self.refresh();
        true
    }

    /// Enter with typed text right after an edit: change it, or make an
    /// array after a copy (`x5`, `/5`). Returns true if it was used.
    pub(super) fn edit_retype(&mut self, text: &str) -> bool {
        let nf = self.number;
        let t = text.trim();
        if let Some(LastOp::Edit(e)) = &self.last_op
            && self.construct_retype(&e.clone(), t).is_some()
        {
            self.refresh();
            return true;
        }
        match self.last_op.clone() {
            Some(LastOp::Offset { face, d }) => {
                let Some(v) = nf.length(t) else { return true };
                if self.doc.undo() {
                    self.model_changed();
                }
                let sign = if d < 0.0 { -1.0 } else { 1.0 };
                self.commit_offset(face, sign * v.abs());
            }
            Some(LastOp::Push { face, d, new_loop }) => {
                let Some(v) = nf.length(t) else { return true };
                if self.doc.undo() {
                    self.model_changed();
                }
                let sign = if d < 0.0 { -1.0 } else { 1.0 };
                self.commit_push(face, sign * v.abs(), new_loop);
            }
            Some(LastOp::Edit(mut e)) => {
                // Arrays after a copy.
                if let EditOp::Move {
                    copy: true,
                    selection,
                    delta,
                    ..
                } = &e
                {
                    let (count, step) = if let Some(n) = t.strip_prefix(['x', '*']) {
                        let Ok(n) = n.trim().parse::<u32>() else {
                            return true;
                        };
                        (n, *delta)
                    } else if let Some(n) = t.strip_prefix('/') {
                        let Ok(n) = n.trim().parse::<u32>() else {
                            return true;
                        };
                        (n, *delta / f64::from(n.max(1)))
                    } else {
                        (0, DVec3::ZERO)
                    };
                    if count > 0 {
                        if self.doc.undo() {
                            self.model_changed();
                        }
                        let selection = selection.clone();
                        let mut op = e.clone();
                        if let EditOp::Move { delta: d, .. } = &mut op {
                            *d = step;
                        }
                        // The copied groups and components too (component
                        // copies stay linked).
                        let geometry = (!selection.is_empty()).then(|| Command::Copy {
                            selection,
                            step: Motion::Translate { by: step },
                            count,
                        });
                        let groups = (!self.groups.is_empty()).then(|| Command::CopyInstances {
                            instances: self.groups.clone(),
                            step: Change::Translate { by: step },
                            count,
                        });
                        let command = match (geometry, groups) {
                            (Some(g), Some(i)) => Some(Command::Batch {
                                commands: vec![g, i],
                            }),
                            (g, i) => g.or(i),
                        };
                        if let Some(c) = command
                            && self.run(c)
                        {
                            self.note_dup(&op, count);
                        }
                        return true;
                    }
                }
                match &mut e {
                    EditOp::Move { delta, joint, .. } => {
                        let Some(v) = nf.length(t) else { return true };
                        *delta =
                            self.joint_clamp_delta(*joint, delta.normalize_or_zero() * v.abs());
                    }
                    EditOp::Rotate {
                        angle,
                        joint,
                        normal,
                        ..
                    } => {
                        let Ok(deg) = t.trim_end_matches('°').parse::<f64>() else {
                            return true;
                        };
                        *angle = self.joint_clamp_angle(*joint, *normal, deg.to_radians());
                    }
                    EditOp::Scale { k, grip, .. } => {
                        let Ok(f) = t.trim_end_matches(['x', '×']).parse::<f64>() else {
                            return true;
                        };
                        if f <= 0.0 {
                            return true;
                        }
                        *k = self.scale_factor(*grip, f);
                    }
                    _ => return false,
                }
                if self.doc.undo() {
                    self.model_changed();
                }
                if let Some(c) = self.transform_command(&e) {
                    self.run(c);
                    self.last_op = Some(LastOp::Edit(e.clone()));
                    self.note_dup(&e, 1);
                }
            }
            _ => return false,
        }
        self.refresh();
        true
    }

    /// The measurement box while an edit tool is active.
    pub(super) fn edit_measurement(&self) -> Option<(&'static str, String)> {
        if let Some(m) = self.construct_measurement() {
            return Some(m);
        }
        let nf = &self.number;
        Some(match (&self.edit, &self.last_op) {
            (Some(EditOp::Push { d, .. }), _) => ("Distance", nf.show(*d)),
            (Some(EditOp::Move { delta, .. }), _) => ("Distance", nf.show(delta.length())),
            (
                Some(EditOp::Rotate {
                    angle, u0: Some(_), ..
                }),
                _,
            ) => ("Angle", format!("{:.1}°", angle.to_degrees())),
            (Some(EditOp::Rotate { .. }), _) => ("Angle", String::new()),
            (Some(EditOp::Scale { k, .. }), _) => ("Scale", show_factor(*k)),
            (None, Some(LastOp::Push { d, .. })) => ("Distance", nf.show(*d)),
            (None, Some(LastOp::Edit(EditOp::Move { delta, .. }))) => {
                ("Distance", nf.show(delta.length()))
            }
            (None, Some(LastOp::Edit(EditOp::Rotate { angle, .. }))) => {
                ("Angle", format!("{:.1}°", angle.to_degrees()))
            }
            (None, Some(LastOp::Edit(EditOp::Scale { k, .. }))) => ("Scale", show_factor(*k)),
            (None, _) if self.tool == FILLET => self.round_measurement(),
            (None, _) if self.tool == SHELL => self.shell_measurement(),
            (None, _) if self.tool == PUSH => (
                "Distance",
                self.last_push.map_or(String::new(), |(d, _)| nf.show(d)),
            ),
            _ => return None,
        })
    }

    pub(super) fn edit_hint(&self) -> Option<&'static str> {
        if let Some(h) = self.construct_hint() {
            return Some(h);
        }
        Some(match (self.tool.as_str(), &self.edit) {
            (PUSH, Some(EditOp::Push { new_loop: true, .. })) => {
                "NEW LOOP: the original face stays · move to pull · click to finish · Alt turns it off · Esc cancels"
            }
            (PUSH, Some(_)) => {
                "Move to pull · click to finish · type a distance + Enter · Alt toggles new loop · Esc cancels"
            }
            (PUSH, None) if self.alt_loop => {
                "NEW LOOP on for the next pull: the original face stays · Alt turns it off"
            }
            (PUSH, None) => {
                "Click a face to push or pull it · double-click repeats the last distance · Alt toggles new loop"
            }
            (MOVE, Some(EditOp::Rotate { .. })) => {
                "Move to rotate about the centre (15° snaps, Shift for 45°) · click to finish · type degrees + Enter · Esc cancels"
            }
            (MOVE, None) if self.turn_grips.is_some_and(|g| g.hot.is_some()) => {
                "Click the grip to turn the selection about its centre"
            }
            (MOVE, Some(_)) => {
                "Move to place · click to finish · Ctrl copies · arrows lock an axis · type a distance + Enter · Esc cancels"
            }
            (MOVE, None) if self.ctrl_copy => {
                "COPY on for the next move: click a point on the selection · Ctrl turns it off · then Ctrl+D repeats it"
            }
            (MOVE, None) => {
                "Click a point on the selection (or on what you point at) to move it · Ctrl copies, then type x5 or /5 for an array"
            }
            (ROTATE, Some(EditOp::Rotate { u0: None, .. })) => {
                "Click (or drag from the centre and release) to set the start direction"
            }
            (ROTATE, Some(_)) => {
                "Move to rotate (15° snaps, Shift for 45°) · click to finish · Ctrl copies · type degrees + Enter"
            }
            (ROTATE, None) if self.ctrl_copy => {
                "COPY on for the next turn: click the rotation centre · Ctrl turns it off · then Ctrl+D repeats it"
            }
            (ROTATE, None) => {
                "Click the rotation centre · Up locks the protractor to the face under it, then move it anywhere · Right and Left lock red and green"
            }
            (SCALE, Some(_)) => {
                "Move to scale · click to finish · type a factor + Enter · Shift: a face grip scales evenly, an edge grip each way · Alt: about the centre · Esc cancels"
            }
            (SCALE, None) => {
                "Drag a grip: corners scale evenly, edges two ways, faces one way · Alt toggles scaling about the centre · click something to pick it"
            }
            (FILLET, _) => self.round_hint(),
            (super::trimming::TRIM_TOOL, _) => self.trim_hint(),
            (super::trimming::PROJECT_TOOL, _) => self.project_hint(),
            (super::drafting::DRAFT_TOOL, _) => self.draft_hint(),
            (super::deforming::DEFORM_TOOL, _) => self.deform_hint(),
            (super::unfolding::LAYFLAT_TOOL | super::unfolding::UNFOLD_TOOL, _) => {
                self.unfold_hint()
            }
            (super::holing::HOLE_TOOL, _) => self.hole_hint(),
            (SHELL, _) => self.shell_hint(),
            (LOFT, _) => self.loft_hint(),
            (PAINT, _) => self.paint_hint(),
            (FOLLOW, _) => self.follow_hint(),
            (ERASE, _) => {
                "Click or drag over edges or groups to erase them · Shift hides groups · Ctrl softens · Ctrl+Shift unsoftens"
            }
            _ => return None,
        })
    }

    /// What the edit tools draw over the model.
    pub(super) fn edit_overlay(&self, o: &mut Overlay) {
        self.paint_overlay(o);
        self.follow_overlay(o);
        self.texpos_overlay(o);
        if self.tool == SCALE {
            self.scale_overlay(o);
        }
        self.turn_grips_overlay(o);
        let fb = &self.style.feedback;
        let view = self.view();
        let px = |p: DVec3| view.to_screen(p).map_or(0.0, |(_, d)| view.units_per_px(d));
        // New Loop on before the pull starts: say so at the cursor, not
        // only in the hint line (owner, 2026-11-17).
        if self.tool == PUSH
            && self.alt_loop
            && self.edit.is_none()
            && let Some(s) = self.cursor
        {
            let (eye, dir) = view.ray(s);
            let c = self.camera();
            o.labels.push(Label {
                at: eye + dir * c.eye.distance(c.target),
                offset: [14.0, -16.0],
                text: "New loop".into(),
                color: fb.pill,
            });
        }
        // Copy on before the move starts: say so at the cursor too.
        if matches!(self.tool.as_str(), MOVE | ROTATE)
            && self.ctrl_copy
            && self.edit.is_none()
            && let Some(s) = self.cursor
        {
            let (eye, dir) = view.ray(s);
            let c = self.camera();
            o.labels.push(Label {
                at: eye + dir * c.eye.distance(c.target),
                offset: [14.0, -16.0],
                text: "Copy".into(),
                color: fb.pill,
            });
        }
        match &self.edit {
            Some(EditOp::Push {
                p0,
                n,
                d,
                new_loop,
                snap,
                ..
            }) => {
                let e = *p0 + *n * *d;
                o.lines.push(Line {
                    a: *p0,
                    b: e,
                    color: fb.rubber_band,
                    width: 1.4,
                    dash: [4.0, 4.0],
                });
                let mut text = self.number.show(*d);
                if *new_loop {
                    text.push_str("  New loop");
                }
                if let Some((label, from)) = snap {
                    o.lines.push(Line {
                        a: *from,
                        b: e,
                        color: fb.parallel,
                        width: fb.guide_width,
                        dash: fb.guide_dash,
                    });
                    o.marks.push(Mark {
                        at: e,
                        shape: Shape::Circle,
                        color: fb.endpoint,
                        size: fb.glyph_size,
                    });
                    text.push_str("  ");
                    text.push_str(label);
                }
                o.labels.push(Label {
                    at: e,
                    offset: [14.0, -16.0],
                    text,
                    color: fb.pill,
                });
            }
            Some(EditOp::Move {
                from, delta, copy, ..
            }) => {
                let to = *from + *delta;
                o.lines.push(Line {
                    a: *from,
                    b: to,
                    color: fb.rubber_band,
                    width: 1.4,
                    dash: [4.0, 4.0],
                });
                o.labels.push(Label {
                    at: to,
                    offset: [14.0, -16.0],
                    text: format!(
                        "{}{}",
                        if *copy { "Copy " } else { "" },
                        self.number.show(delta.length())
                    ),
                    color: fb.pill,
                });
            }
            Some(EditOp::Erase { edges, groups, .. }) => {
                // A marked group: its drawn edges, in the erase colour.
                let marked: Vec<EdgeId> = self
                    .scene
                    .edge_owner
                    .iter()
                    .filter(|(_, k)| {
                        matches!(
                            self.owners_get(**k),
                            Some(super::groups::Owner::Child(g)) if groups.contains(&g)
                        )
                    })
                    .map(|(e, _)| *e)
                    .collect();
                for e in edges
                    .iter()
                    .chain(&marked)
                    .filter_map(|e| self.scene.edge(*e))
                {
                    for (a, b) in e.segments() {
                        o.lines.push(Line {
                            a,
                            b,
                            color: fb.erase,
                            width: fb.target_width,
                            dash: [0.0, 0.0],
                        });
                    }
                }
            }
            _ => {}
        }
        if self.tool == ERASE
            && let Some(Hit::Edge(e)) = self.hover.map(|p| p.hit)
        {
            // The whole curve the Eraser would take.
            for e in self.work_model().curve_edges(e) {
                let Some(e) = self.scene.edge(e) else {
                    continue;
                };
                for (a, b) in e.segments() {
                    o.lines.push(Line {
                        a,
                        b,
                        color: fb.erase,
                        width: fb.target_width,
                        dash: [0.0, 0.0],
                    });
                }
            }
        }
        self.construct_overlay(o);
        // The protractor (Edit Cage draws its own).
        // Move shows it on a hovered rotate grip, and while turning by one.
        let grip = (self.tool == MOVE)
            .then_some(self.turn_grips)
            .flatten()
            .and_then(|g| Some((g, g.grips[g.hot?])))
            .filter(|_| self.edit.is_none());
        let grip_turn = self.tool == MOVE && matches!(self.edit, Some(EditOp::Rotate { .. }));
        if (self.tool == ROTATE && !self.cage_active())
            || self.tool == PROTRACTOR
            || grip.is_some()
            || grip_turn
        {
            let (c, n, u0, u1, angle, copy) = match &self.edit {
                Some(EditOp::Rotate {
                    centre,
                    normal,
                    u0,
                    u1,
                    angle,
                    copy,
                    ..
                }) => (*centre, *normal, *u0, *u1, *angle, *copy),
                Some(EditOp::Protractor {
                    centre,
                    normal,
                    u0,
                    u1,
                    angle,
                    ..
                }) => (*centre, *normal, *u0, *u1, *angle, false),
                _ => match (&grip, &self.inference) {
                    (Some((g, p)), _) => (
                        g.centre,
                        g.normal,
                        None,
                        Some((*p - g.centre).normalize()),
                        0.0,
                        false,
                    ),
                    (None, Some(i)) => (i.point, self.protractor_normal(), None, None, 0.0, false),
                    (None, None) => return,
                },
            };
            let r = px(c) * PROTRACTOR_RADIUS;
            if r <= 0.0 {
                return;
            }
            let (a, b) = rect_basis(n);
            let pt = |t: f64| c + (a * t.cos() + b * t.sin()) * r;
            let seg = 72;
            for k in 0..seg {
                let (t0, t1) = (
                    f64::from(k) / f64::from(seg) * std::f64::consts::TAU,
                    f64::from(k + 1) / f64::from(seg) * std::f64::consts::TAU,
                );
                o.lines.push(Line {
                    a: pt(t0),
                    b: pt(t1),
                    color: fb.protractor,
                    width: 1.2,
                    dash: [0.0, 0.0],
                });
            }
            for k in 0..24 {
                let t = f64::from(k) / 24.0 * std::f64::consts::TAU;
                let inner = if k % 6 == 0 { 0.86 } else { 0.93 };
                o.lines.push(Line {
                    a: c.lerp(pt(t), inner),
                    b: pt(t),
                    color: fb.protractor,
                    width: 1.0,
                    dash: [0.0, 0.0],
                });
            }
            o.marks.push(Mark {
                at: c,
                shape: Shape::Circle,
                color: self.style.selected,
                size: 4.5,
            });
            if let Some(l) = self.rot_lock {
                let _ = l;
                o.labels.push(Label {
                    at: c,
                    offset: [12.0, 22.0],
                    text: "Plane locked".into(),
                    color: fb.pill,
                });
            }
            match (u0, u1) {
                (None, Some(u)) => o.lines.push(Line {
                    a: c,
                    b: c + u * r,
                    color: fb.rubber_band,
                    width: 1.6,
                    dash: [0.0, 0.0],
                }),
                (Some(s0), _) => {
                    o.lines.push(Line {
                        a: c,
                        b: c + s0 * r,
                        color: fb.rubber_band,
                        width: 1.6,
                        dash: [0.0, 0.0],
                    });
                    let now = rotate_point(c + s0 * r, c, n, angle);
                    o.lines.push(Line {
                        a: c,
                        b: now,
                        color: self.style.selected,
                        width: 2.0,
                        dash: [0.0, 0.0],
                    });
                    let steps = 24;
                    for k in 0..steps {
                        let p0 = rotate_point(
                            c + s0 * r * 0.5,
                            c,
                            n,
                            angle * f64::from(k) / f64::from(steps),
                        );
                        let p1 = rotate_point(
                            c + s0 * r * 0.5,
                            c,
                            n,
                            angle * f64::from(k + 1) / f64::from(steps),
                        );
                        o.tris.push(Tri {
                            p: [c, p0, p1],
                            color: self.style.selected.with_alpha(alpha(0.18)),
                        });
                    }
                    o.labels.push(Label {
                        at: now,
                        offset: [12.0, -14.0],
                        text: format!(
                            "{:.1}°{}",
                            angle.to_degrees(),
                            if copy { " copy" } else { "" }
                        ),
                        color: fb.pill,
                    });
                }
                _ => {}
            }
        }
    }
}

/// The edge under the cursor (the Eraser picks only edges).
pub(super) fn edge_pick(
    scene: &prism_view::Scene,
    view: &View,
    s: DVec2,
    aperture: f64,
) -> Option<prism_view::Picked> {
    let (o, d) = view.ray(s);
    let mut best: Option<(f64, EdgeId, DVec3)> = None;
    // Edges of closed groups are not erased one by one (Delete erases a
    // group whole).
    for e in scene
        .edges
        .iter()
        .filter(|e| !scene.edge_owner.contains_key(&e.id))
    {
        // An arc is picked along its drawn pieces.
        for (a, b) in e.segments() {
            let u = b - a;
            let Some(t) = along_line(o, d, a, u) else {
                continue;
            };
            let p = a + u * t.clamp(0.0, 1.0);
            let Some((q, _)) = view.to_screen(p) else {
                continue;
            };
            let dist = q.distance(s);
            if dist < pick::EDGE_RADIUS * aperture
                && best.is_none_or(|b| dist < b.0)
                && !scene.occluded(view.eye, p)
            {
                best = Some((dist, e.id, p));
            }
        }
    }
    best.map(|(_, id, p)| prism_view::Picked {
        hit: Hit::Edge(id),
        point: p,
    })
}

/// A scale factor: one number when even, else one per axis.
fn show_factor(k: DVec3) -> String {
    if (k.x - k.y).abs() < 1e-9 && (k.y - k.z).abs() < 1e-9 {
        format!("{:.3}×", k.x)
    } else {
        format!("{:.3}, {:.3}, {:.3}×", k.x, k.y, k.z)
    }
}
