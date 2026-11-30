//! The Bend / Twist / Taper window (Shapes & Placement part 7d): the kind,
//! the amount, and what to do. The amount itself is set on the group, by
//! its handle or the measurement box.

use egui::{RichText, Ui};
use prism_ops::deform::DeformKind;
use prism_ui::theme::{color, size};
use prism_ui::widgets::{SideCard, SoftButton};

use super::panels::{PanelData, PanelOp, Panels, after_card};

pub(super) const TITLE: &str = "Bend / Twist / Taper";

pub(super) fn card(ui: &mut Ui, p: &mut Panels, data: &PanelData, ops: &mut Vec<PanelOp>) {
    let Some(d) = data.deform.as_ref().filter(|_| p.deform) else {
        return;
    };
    let resp = SideCard::new(TITLE)
        .subtitle(match &d.amount {
            Some(a) => format!("Amount {a}"),
            None => "Pick a group".to_owned(),
        })
        .show(ui, p.folded.contains(TITLE), |ui| {
            ui.horizontal(|ui| {
                for kind in [DeformKind::Bend, DeformKind::Twist, DeformKind::Taper] {
                    if ui
                        .add(
                            SoftButton::new(kind.name())
                                .small()
                                .selected(d.kind == kind),
                        )
                        .clicked()
                        && d.kind != kind
                    {
                        ops.push(PanelOp::Deform(kind));
                    }
                }
            });
            ui.add_space(size::MENU_PAD);
            ui.label(RichText::new(d.how).color(color::MUTED));
        });
    if after_card(ui, &mut p.folded, TITLE, resp) {
        p.deform = false;
    }
}
