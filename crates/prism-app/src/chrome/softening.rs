//! The Soften Edges window (Drawing & Edit Polish part 3): a slider for the
//! angle between faces below which the selected edges soften, as
//! SketchUp's. Window > Soften Edges opens it in the side column.

use egui::{RichText, Ui};
use prism_tools::session::SoftenOp;
use prism_ui::theme::{color, size};
use prism_ui::widgets::{SideCard, SoftButton, SoftSlider, SoftToggle};

use super::panels::{PanelData, PanelOp, Panels, after_card};

pub(super) const TITLE: &str = "Soften Edges";

pub(super) fn card(ui: &mut Ui, p: &mut Panels, data: &PanelData, ops: &mut Vec<PanelOp>) {
    if !p.soften {
        return;
    }
    let f = &data.soften;
    let subtitle = if f.edges == 0 {
        "Select edges or faces".to_owned()
    } else {
        format!("{} of {} edges soft", f.soft, f.edges)
    };
    let resp = SideCard::new(TITLE)
        .subtitle(&subtitle)
        .show(ui, p.folded.contains(TITLE), |ui| {
            ui.add_enabled_ui(f.edges > 0, |ui| {
                let mut angle = f.angle as f32;
                if ui
                    .add(
                        SoftSlider::new(&mut angle, 0.0..=180.0, "Angle between faces")
                            .step(1.0)
                            .suffix("°"),
                    )
                    .changed()
                {
                    ops.push(PanelOp::Soften(SoftenOp::Angle(f64::from(angle))));
                }
                ui.add_space(size::MENU_PAD);
                let mut coplanar = f.coplanar;
                if ui
                    .add(SoftToggle::new(&mut coplanar, "Soften coplanar"))
                    .changed()
                {
                    ops.push(PanelOp::Soften(SoftenOp::Coplanar(coplanar)));
                }
                ui.add_space(size::MENU_PAD);
                ui.horizontal_wrapped(|ui| {
                    if ui.add(SoftButton::new("Soften all").small()).clicked() {
                        ops.push(PanelOp::Soften(SoftenOp::All(true)));
                    }
                    if ui.add(SoftButton::new("Unsoften all").small()).clicked() {
                        ops.push(PanelOp::Soften(SoftenOp::All(false)));
                    }
                });
            });
            ui.add_space(size::MENU_PAD);
            ui.label(
                RichText::new("Edges whose faces meet at less than the angle are soft")
                    .color(color::MUTED),
            );
        });
    if after_card(ui, &mut p.folded, TITLE, resp) {
        p.soften = false;
    }
}
