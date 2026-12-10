//! Draw > Surface's Loft, Revolve, Sweep and Patch when the selection does
//! not make them yet (tool pass part 2, owner 2026-11-16: "visual feedback
//! to a tool like that is nice"). Picking one with the curves selected
//! makes it at once, as before. Otherwise it waits: the hint says what to
//! click, a click on a curve adds it or takes it out (no Shift needed),
//! and once the curves make the surface a ghost of its faces shows and
//! Enter makes it. Esc, or another tool, leaves.

use std::collections::BTreeSet;

use prism_doc::Command;
use prism_math::DVec3;
use prism_topo::{EdgeId, FaceId};
use prism_view::overlay::{Line, Overlay};

use prism_ops::sweep::Shape;

use super::{SELECT, Session};

/// The command waiting for its curves.
#[derive(Clone, Debug)]
pub(super) struct SurfacePick {
    action: &'static str,
    /// The selected edges the ghost was made for.
    key: Vec<EdgeId>,
    /// And the selected faces (a face to sweep into a solid).
    key_faces: Vec<FaceId>,
    /// Why the selection does not make it yet, if it does not.
    why: Option<&'static str>,
    /// The edges of the faces it would make.
    ghost: Vec<Vec<DVec3>>,
}

/// The action id as a static string, if it is one of these.
fn surface_action(id: &str) -> Option<&'static str> {
    ["surf.loft", "surf.revolve", "surf.sweep", "surf.patch"]
        .into_iter()
        .find(|a| *a == id)
}

/// The command for `action` from the selected curves (and, for Sweep, a
/// face to sweep into a solid).
pub(super) fn command(
    action: &str,
    edges: BTreeSet<EdgeId>,
    faces: BTreeSet<FaceId>,
    shape: Shape,
) -> Command {
    match action {
        "surf.loft" => Command::Loft { edges },
        "surf.revolve" => Command::Revolve { edges },
        "surf.sweep" => Command::Sweep {
            edges,
            shape,
            faces,
        },
        _ => Command::Patch { edges },
    }
}

/// The Sweep window's twist, end scale and upright (brief 66 part 5),
/// shown while a sweep waits for its curves and after one is made (then
/// a change makes the last sweep again).
#[derive(Clone, Debug, PartialEq)]
pub struct SweepInfo {
    /// Degrees by the path's end.
    pub twist: String,
    /// The size at the end, 1 unchanged.
    pub scale: String,
    pub upright: bool,
    /// A pipe's open ends closed by faces.
    pub caps: bool,
    /// A change makes the last sweep again.
    pub changes_last: bool,
    pub refused: Option<&'static str>,
}

/// A change in the Sweep window (recorded as `Input::Sweep`).
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum SweepOp {
    /// Degrees, as typed ("90", "90°").
    Twist(String),
    /// A scale ("0.5") or a percentage ("50%").
    Scale(String),
    Upright(bool),
    Caps(bool),
}

pub const BAD_TWIST: &str = "Type the twist in degrees, such as 90.";
pub const BAD_SCALE_TEXT: &str = "Type the end scale as a number (0.5) or a percentage (50%).";

/// A number with up to three decimals, without trailing zeros.
fn short(v: f64) -> String {
    let t = format!("{v:.3}");
    let t = t.trim_end_matches('0').trim_end_matches('.');
    if t == "-0" {
        "0".to_owned()
    } else {
        t.to_owned()
    }
}

/// What to click, for each.
fn how(action: &str) -> &'static str {
    match action {
        "surf.loft" => "Loft: click the curves to loft through · Enter makes it · Esc leaves",
        "surf.revolve" => {
            "Revolve: click the outline or curves to turn (any shape, open or closed) and the straight line to turn them about · Enter makes it · Esc leaves"
        }
        "surf.sweep" => {
            "Sweep: click the profile and the path it runs along (or a curved face and a path, for a solid) · Enter makes it · Esc leaves"
        }
        _ => "Patch: click curves joined end to end in a ring · Enter makes it · Esc leaves",
    }
}

fn ready(action: &str) -> &'static str {
    match action {
        "surf.loft" => "Enter makes the loft · click curves to add or take out · Esc leaves",
        "surf.revolve" => "Enter makes the revolve · click edges to add or take out · Esc leaves",
        "surf.sweep" => "Enter makes the sweep · click curves to add or take out · Esc leaves",
        _ => "Enter makes the patch · click curves to add or take out · Esc leaves",
    }
}

impl Session {
    /// Draw > Surface's commands: made at once when the selection makes
    /// them, else they wait for clicks.
    pub(super) fn surface_action(&mut self, id: &str) {
        let Some(action) = surface_action(id) else {
            return;
        };
        let edges = self.selection.edges.clone();
        let faces = self.selection.faces.clone();
        let refused = command(action, edges, faces, self.sweep_shape).refusal(self.work_model());
        if refused.is_none() {
            self.surface_pick = None;
            self.surface_from_selection(action);
            return;
        }
        // Mid-way through something else (sides picked in the Loft tool, a
        // move): only say what it needs, as before, and lose nothing.
        if self.in_operation() || self.loft_busy() {
            self.cage_notice = refused;
            self.overlay_dirty = true;
            return;
        }
        if self.tool != SELECT {
            self.set_tool(SELECT);
        }
        self.cage_notice = None;
        self.surface_pick = Some(SurfacePick {
            action,
            key: Vec::new(),
            key_faces: Vec::new(),
            why: None,
            ghost: Vec::new(),
        });
        self.surface_update();
    }

    /// Whether clicks add to the selection (no Shift needed).
    pub(super) fn surface_picking(&self) -> bool {
        self.surface_pick.is_some() && self.tool == SELECT
    }

    /// After any input: the ghost follows the selection.
    pub(super) fn surface_update(&mut self) {
        if self.tool != SELECT {
            self.surface_pick = None;
            return;
        }
        let Some(p) = &self.surface_pick else {
            return;
        };
        let key: Vec<EdgeId> = self.selection.edges.iter().copied().collect();
        let key_faces: Vec<FaceId> = self.selection.faces.iter().copied().collect();
        if key == p.key
            && key_faces == p.key_faces
            && (!p.ghost.is_empty() || p.why.is_some() || key.is_empty())
        {
            return;
        }
        let action = p.action;
        let model = self.work_model();
        let c = command(
            action,
            key.iter().copied().collect(),
            key_faces.iter().copied().collect(),
            self.sweep_shape,
        );
        let (why, ghost) = match c.refusal(model) {
            Some(why) => (Some(why), Vec::new()),
            None => {
                let mut w = model.clone();
                let before: BTreeSet<_> = w.faces().map(|(id, _)| id).collect();
                c.apply(&mut w);
                let new: Vec<_> = w
                    .faces()
                    .map(|(id, _)| id)
                    .filter(|id| !before.contains(id))
                    .collect();
                (None, super::lofting::face_lines(&w, &new))
            }
        };
        self.surface_pick = Some(SurfacePick {
            action,
            key,
            key_faces,
            why,
            ghost,
        });
        self.overlay_dirty = true;
        self.dirty = true;
    }

    /// Enter: make it, if the curves do.
    pub(super) fn surface_enter(&mut self) -> bool {
        let Some(p) = &self.surface_pick else {
            return false;
        };
        if self.tool != SELECT {
            return false;
        }
        if p.why.is_none() && !p.ghost.is_empty() {
            let action = p.action;
            self.surface_pick = None;
            self.surface_from_selection(action);
        }
        true
    }

    /// Esc: stop waiting (the selection stays).
    pub(super) fn surface_escape(&mut self) -> bool {
        if self.surface_pick.take().is_some() {
            self.overlay_dirty = true;
            self.dirty = true;
            return true;
        }
        false
    }

    /// The Sweep window, while a sweep waits for its curves or the last
    /// edit is a sweep made here.
    pub fn sweep_info(&self) -> Option<SweepInfo> {
        let picking = self
            .surface_pick
            .as_ref()
            .is_some_and(|p| p.action == "surf.sweep");
        let changes_last = !picking && self.sweep_last_live();
        if !picking && !changes_last {
            return None;
        }
        let s = self.sweep_shape;
        Some(SweepInfo {
            twist: short(s.twist.to_degrees()),
            scale: short(s.scale),
            upright: s.upright,
            caps: s.caps,
            changes_last,
            refused: self.sweep_notice,
        })
    }

    /// Whether the last edit is still the sweep made here.
    fn sweep_last_live(&self) -> bool {
        self.sweep_last.is_some() && self.doc.undo_name() == Some("Sweep")
    }

    /// A change from the Sweep window, recorded like any input.
    pub fn sweep_window(&mut self, op: SweepOp) {
        let t = self.time;
        self.handle(&super::Event {
            t,
            input: super::Input::Sweep { op },
        });
    }

    /// A change in the Sweep window: kept for the next sweep, and the last
    /// one made again with it (one undo step). Refused, nothing changes
    /// and the window says why.
    pub(super) fn sweep_set(&mut self, op: SweepOp) {
        let was = self.sweep_shape;
        let mut shape = was;
        self.sweep_notice = None;
        match op {
            SweepOp::Twist(t) => match t.trim().trim_end_matches('°').trim().parse::<f64>() {
                Ok(v) if v.is_finite() => shape.twist = v.to_radians(),
                _ => self.sweep_notice = Some(BAD_TWIST),
            },
            SweepOp::Scale(t) => {
                let t = t.trim();
                let pct = t.ends_with('%');
                match t.trim_end_matches('%').trim().parse::<f64>() {
                    Ok(v) if v.is_finite() => shape.scale = if pct { v / 100.0 } else { v },
                    _ => self.sweep_notice = Some(BAD_SCALE_TEXT),
                }
            }
            SweepOp::Upright(u) => shape.upright = u,
            SweepOp::Caps(c) => shape.caps = c,
        }
        if self.sweep_notice.is_none() && !(shape.scale > 0.0 && shape.scale <= 100.0) {
            self.sweep_notice = Some(prism_ops::sweep::BAD_SCALE);
        }
        if self.sweep_notice.is_some() || shape == was {
            self.dirty = true;
            return;
        }
        self.sweep_shape = shape;
        if let Some(p) = &mut self.surface_pick {
            // The ghost is made again with it.
            p.key.clear();
            p.ghost.clear();
            p.why = None;
            self.surface_update();
        } else if self.sweep_last_live() {
            let (edges, faces) = self.sweep_last.clone().unwrap_or_default();
            if self.doc.undo() {
                self.model_changed();
            }
            let c = command("surf.sweep", edges, faces, shape);
            match c.refusal(self.work_model()) {
                None => {
                    self.selection = prism_ops::Selection::default();
                    let before: BTreeSet<_> = self.work_model().faces().map(|(id, _)| id).collect();
                    if self.run(c) {
                        self.select_new_faces(&before);
                    }
                }
                Some(why) => {
                    if self.doc.redo() {
                        self.model_changed();
                    }
                    self.sweep_shape = was;
                    self.sweep_notice = Some(why);
                }
            }
        }
        self.overlay_dirty = true;
        self.dirty = true;
        self.refresh();
    }

    pub(super) fn surface_hint(&self) -> Option<&'static str> {
        let p = self.surface_pick.as_ref().filter(|_| self.tool == SELECT)?;
        Some(match p.why {
            // Curves picked that cannot make it: why (the "Select ..."
            // reasons only say what to click, which the hint says better).
            Some(why) if !why.starts_with("Select") => why,
            _ if p.ghost.is_empty() => how(p.action),
            _ => ready(p.action),
        })
    }

    /// Why the curves picked so far do not make it (for the window and
    /// tests).
    pub fn surface_waiting(&self) -> Option<(&'static str, Option<&'static str>, bool)> {
        self.surface_pick
            .as_ref()
            .map(|p| (p.action, p.why, !p.ghost.is_empty()))
    }

    pub(super) fn surface_overlay(&self, o: &mut Overlay) {
        let Some(p) = &self.surface_pick else {
            return;
        };
        let fb = &self.style.feedback;
        for pts in &p.ghost {
            for w in pts.windows(2) {
                o.lines.push(Line {
                    a: w[0],
                    b: w[1],
                    color: fb.loft_preview,
                    width: fb.target_width,
                    dash: [0.0, 0.0],
                });
            }
        }
    }
}
