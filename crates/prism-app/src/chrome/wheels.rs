//! The Wheel Designer window (brief 57 part 4): Make Wheel from the
//! selected tread, and the selected wheel's tire and tread as typed
//! fields. Window > Wheel Designer opens it in the side column.

use egui::{RichText, Ui};
use prism_tools::session::WheelOp;
use prism_ui::theme::{color, size};
use prism_ui::widgets::{SideCard, SoftButton, SoftToggle, field};

use super::panels::{PanelData, PanelOp, Panels, after_card};

pub(super) const WHEEL: &str = "Wheel Designer";

pub(super) fn card(ui: &mut Ui, p: &mut Panels, data: &PanelData, ops: &mut Vec<PanelOp>) {
    if !p.wheel {
        return;
    }
    let w = &data.wheel;
    let resp = SideCard::new(WHEEL)
        .subtitle(if w.fields.is_empty() {
            "Select a flat tread, or a wheel"
        } else {
            "The selected wheel"
        })
        .show(ui, p.folded.contains(WHEEL), |ui| {
            let tip = "Wrap the selected group or component, drawn flat (across red, along green, up blue), onto a new tire a metre above it";
            if ui
                .add_enabled(w.can_make, SoftButton::new("Make Wheel").small())
                .on_hover_text(tip)
                .on_disabled_hover_text(tip)
                .clicked()
            {
                ops.push(PanelOp::Wheel(WheelOp::Make));
            }
            for (f, shown) in &w.fields {
                ui.add_space(size::MENU_PAD);
                ui.horizontal(|ui| {
                    ui.label(f.label());
                    let mut text = match &p.wheel_typing {
                        Some((g, t)) if g == f => t.clone(),
                        _ => shown.clone(),
                    };
                    let r = field(ui, &mut text, "", 120.0);
                    if r.has_focus() {
                        p.wheel_typing = Some((*f, text.clone()));
                    }
                    if r.lost_focus() {
                        p.wheel_typing = None;
                        if text.trim() != shown {
                            ops.push(PanelOp::WheelText(*f, text));
                        }
                    }
                });
            }
            if !w.fields.is_empty() {
                ui.add_space(size::MENU_PAD);
                muted(
                    ui,
                    &format!(
                        "{} pitches round, each {:.1} % of its own length",
                        w.count, w.along
                    ),
                );
            }
            ui.add_space(size::MENU_PAD);
            let mut show = w.show_game;
            if ui
                .add(SoftToggle::new(&mut show, "Show game version"))
                .on_hover_text("Draw wheels as the low-poly tire with its normal map, as a game shows them")
                .changed()
            {
                ops.push(PanelOp::Wheel(WheelOp::ShowGame(show)));
            }
            if !w.fields.is_empty() {
                ui.horizontal(|ui| {
                    let tip = "Bake the tread's normal map at the game detail, and keep it with the wheel";
                    if ui
                        .add_enabled(w.can_bake, SoftButton::new("Bake Normal Map").small())
                        .on_hover_text(tip)
                        .on_disabled_hover_text("This wheel has no tread to bake from")
                        .clicked()
                    {
                        ops.push(PanelOp::Wheel(WheelOp::Bake));
                    }
                    muted(
                        ui,
                        &match w.baked {
                            Some((x, y)) => format!("Baked, {x} × {y}"),
                            None => "Not baked".to_owned(),
                        },
                    );
                });
            }
            if let Some(note) = &w.note {
                ui.label(RichText::new(note).color(color::WARN));
            }
        });
    if after_card(ui, &mut p.folded, WHEEL, resp) {
        p.wheel = false;
    }
}

fn muted(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).color(color::MUTED));
}
