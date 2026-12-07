//! The Tolerance window (Fit & Mechanisms part 4): a modifier on the
//! selected groups and components (or faces, 4b), the machine profile it takes its
//! amount from, and that profile's values. Tools > Fabrication > Tolerance
//! Modifier opens it in the side column.

use egui::{RichText, Ui};
use prism_tools::session::FitOp;
use prism_ui::theme::{color, size};
use prism_ui::widgets::{SideCard, SoftButton, field};

use super::panels::{PanelData, PanelOp, Panels, after_card};

pub(super) const TITLE: &str = "Tolerance";

pub(super) fn card(ui: &mut Ui, p: &mut Panels, data: &PanelData, ops: &mut Vec<PanelOp>) {
    if !p.fit {
        return;
    }
    let f = &data.fit;
    let resp = SideCard::new(TITLE)
        .subtitle(if f.selected == 0 {
            "Select a group, a component or faces"
        } else {
            "Applied on export; the drawn part stays as it is"
        })
        .show(ui, p.folded.contains(TITLE), |ui| {
            ui.add_enabled_ui(f.selected > 0, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let none = f.kind.is_none() && !f.mixed;
                    if ui
                        .add(SoftButton::new("None").small().selected(none))
                        .clicked()
                    {
                        ops.push(PanelOp::Fit(FitOp::Kind(None)));
                    }
                    for k in f.kinds.iter().copied() {
                        let on = f.kind == Some(k) && !f.mixed;
                        if ui
                            .add(SoftButton::new(k.name()).small().selected(on))
                            .clicked()
                        {
                            ops.push(PanelOp::Fit(FitOp::Kind(Some(k))));
                        }
                    }
                });
            });
            ui.add_space(size::MENU_PAD);
            ui.label(RichText::new("Profile").color(color::MUTED));
            ui.horizontal_wrapped(|ui| {
                for (k, name) in f.profiles.iter().enumerate() {
                    if ui
                        .add(SoftButton::new(name).small().selected(f.profile == k))
                        .clicked()
                    {
                        p.fit_typing = None;
                        ops.push(PanelOp::Fit(FitOp::Profile(k)));
                    }
                }
            });
            for (key, shown) in &f.fields {
                ui.add_space(size::MENU_PAD / 2.0);
                ui.horizontal(|ui| {
                    ui.label(key.label());
                    let mut text = match &p.fit_typing {
                        Some((g, t)) if g == key => t.clone(),
                        _ => shown.clone(),
                    };
                    let r = field(ui, &mut text, "", 110.0);
                    if r.has_focus() {
                        p.fit_typing = Some((*key, text.clone()));
                    }
                    if r.lost_focus() {
                        p.fit_typing = None;
                        if text.trim() != shown {
                            ops.push(PanelOp::FitText(*key, text));
                        }
                    }
                });
            }
            if !f.effect.is_empty() && f.selected > 0 {
                ui.add_space(size::MENU_PAD);
                ui.label(RichText::new(&f.effect).color(color::MUTED));
            }
        });
    if after_card(ui, &mut p.folded, TITLE, resp) {
        p.fit = false;
    }
}
