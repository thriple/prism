//! The Soften Edges window (Drawing & Edit Polish part 3; owner,
//! 2026-12-08), as SketchUp's: a slider for the angle between faces below
//! which the selected edges are soft, and a switch for edges between faces
//! in one plane. Moving the slider changes the model as it goes, one undo
//! step for a run of changes; Soften all and Unsoften all are Edit >
//! Soften/Smooth's two ways.

use std::collections::BTreeSet;

use prism_doc::Command;
use prism_topo::EdgeId;

use super::Session;

/// The slider's first value, in degrees (SketchUp's).
pub(super) const DEFAULT_ANGLE: f64 = 20.0;

/// What the window shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SoftenPanel {
    /// The edges it works on (the selected ones and the selected faces').
    pub edges: usize,
    /// How many of them are soft now.
    pub soft: usize,
    /// Degrees.
    pub angle: f64,
    pub coplanar: bool,
}

/// What the window asks for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SoftenOp {
    /// The slider, in degrees.
    Angle(f64),
    /// Soften coplanar.
    Coplanar(bool),
    /// Soften all (true) or unsoften all (false).
    All(bool),
}

impl Session {
    /// The selected edges, and the edges of the selected faces.
    fn soften_edges(&self) -> BTreeSet<EdgeId> {
        let m = self.work_model();
        let mut edges = self.selection.edges.clone();
        for f in &self.selection.faces {
            if let Some(face) = m.face(*f) {
                edges.extend(face.edge_ids());
            }
        }
        edges.retain(|e| m.edge(*e).is_some());
        edges
    }

    pub fn soften_panel(&self) -> SoftenPanel {
        let edges = self.soften_edges();
        let m = self.work_model();
        SoftenPanel {
            edges: edges.len(),
            soft: edges
                .iter()
                .filter(|e| m.edge(**e).is_some_and(|x| x.soft))
                .count(),
            angle: self.soften_angle,
            coplanar: self.soften_coplanar,
        }
    }

    pub fn soften_input(&mut self, op: SoftenOp) {
        match op {
            SoftenOp::Angle(a) => {
                self.soften_angle = a.clamp(0.0, 180.0);
                self.soften_apply(true);
            }
            SoftenOp::Coplanar(on) => {
                self.soften_coplanar = on;
                self.soften_apply(true);
            }
            SoftenOp::All(soft) => {
                let edges = self.soften_edges();
                self.soften_live = None;
                if !edges.is_empty() {
                    self.cancel();
                    self.run(Command::Soften { edges, soft });
                }
            }
        }
        self.overlay_dirty = true;
        self.dirty = true;
    }

    /// Soften the edges at the window's angle. `live`: a change right after
    /// the window's last one replaces it (one undo step for a slider drag).
    fn soften_apply(&mut self, live: bool) {
        let edges = self.soften_edges();
        if edges.is_empty() {
            return;
        }
        if live && self.soften_live == Some(self.doc.revision()) && self.doc.undo() {
            self.model_changed();
        }
        let m = self.work_model();
        let (soft, plain) = prism_ops::soften::by_angle(
            m,
            &edges,
            self.soften_angle.to_radians(),
            self.soften_coplanar,
        );
        // Only what changes.
        let is_soft = |e: &EdgeId| m.edge(*e).is_some_and(|x| x.soft);
        let soft: BTreeSet<EdgeId> = soft.into_iter().filter(|e| !is_soft(e)).collect();
        let plain: BTreeSet<EdgeId> = plain.into_iter().filter(is_soft).collect();
        let mut commands = Vec::new();
        if !soft.is_empty() {
            commands.push(Command::Soften {
                edges: soft,
                soft: true,
            });
        }
        if !plain.is_empty() {
            commands.push(Command::Soften {
                edges: plain,
                soft: false,
            });
        }
        if commands.is_empty() {
            // Nothing changes now; a later change still starts afresh only
            // if the model moved on meanwhile.
            return;
        }
        self.cancel();
        if self.run(Command::Batch { commands }) && live {
            self.soften_live = Some(self.doc.revision());
        }
    }
}
