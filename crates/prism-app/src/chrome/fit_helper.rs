//! The Fit Helper window (Fit & Mechanisms part 5): what the selected
//! parts (or all of them) get wrong for the machine profile, each with a
//! one-click fix. Tools > Fabrication > Fit Helper opens it in the side
//! column.

use egui::{RichText, Ui};
use prism_tools::session::FitHelperOp;
use prism_ui::theme::{color, size};
use prism_ui::widgets::{SideCard, SoftButton};

use super::panels::{PanelData, PanelOp, Panels, after_card};

pub(super) const TITLE: &str = "Fit Helper";

pub(super) fn card(ui: &mut Ui, p: &mut Panels, data: &PanelData, ops: &mut Vec<PanelOp>) {
    if !p.fit_helper {
        return;
    }
    let f = &data.fit_helper;
    let resp = SideCard::new(TITLE)
        .subtitle(&f.scope)
        .show(ui, p.folded.contains(TITLE), |ui| {
            if f.rows.is_empty() {
                ui.label(RichText::new("Nothing to fix").color(color::MUTED));
            }
            for (k, row) in f.rows.iter().enumerate() {
                ui.add_space(size::MENU_PAD / 2.0);
                ui.horizontal_wrapped(|ui| {
                    if ui.add(SoftButton::new(row.label).small()).clicked() {
                        ops.push(PanelOp::FitHelper(FitHelperOp::Select(k)));
                    }
                    if let Some(fix) = row.fix
                        && ui.add(SoftButton::new(fix).small()).clicked()
                    {
                        ops.push(PanelOp::FitHelper(FitHelperOp::Fix(k)));
                    }
                });
                ui.label(RichText::new(&row.detail).color(color::MUTED));
            }
        });
    if after_card(ui, &mut p.folded, TITLE, resp) {
        p.fit_helper = false;
    }
}
