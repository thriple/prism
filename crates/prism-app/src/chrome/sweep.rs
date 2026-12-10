//! The Sweep window (brief 66 part 5): twist along the path, scale at its
//! end, and keeping the profile upright. In the side column while Draw >
//! Surface > Sweep waits for its curves, and after a sweep is made (then
//! a change makes it again).

use egui::{RichText, Ui};
use prism_tools::session::SweepOp;
use prism_ui::theme::{color, size};
use prism_ui::widgets::{SideCard, SoftButton, SoftToggle, field};

use super::panels::{PanelData, PanelOp, Panels, after_card};

pub(super) fn card(ui: &mut Ui, p: &mut Panels, data: &PanelData, ops: &mut Vec<PanelOp>) {
    let Some(r) = data.sweep.as_ref() else {
        // Shown again for the next sweep.
        p.sweep_closed = false;
        return;
    };
    if p.sweep_closed {
        return;
    }
    let resp = SideCard::new("Sweep")
        .subtitle("The profile along the path")
        .show(ui, p.folded.contains("Sweep"), |ui| {
            for (label, shown, typed, tip, make) in [
                (
                    "Twist",
                    &r.twist,
                    &mut p.sweep_twist,
                    "Degrees the profile turns about the path by its end",
                    SweepOp::Twist as fn(String) -> SweepOp,
                ),
                (
                    "End scale",
                    &r.scale,
                    &mut p.sweep_scale,
                    "Its size at the end: 1 is unchanged, 0.5 or 50% is half",
                    SweepOp::Scale as fn(String) -> SweepOp,
                ),
            ] {
                ui.horizontal(|ui| {
                    ui.label(label).on_hover_text(tip);
                    // Keeps what is typed while it has the keys.
                    let mut text = typed.clone().unwrap_or_else(|| shown.clone());
                    let f = field(ui, &mut text, "", 90.0);
                    if f.has_focus() {
                        *typed = Some(text.clone());
                    }
                    if f.lost_focus() {
                        *typed = None;
                        if text.trim() != shown {
                            ops.push(PanelOp::Sweep(make(text)));
                        }
                    }
                });
                ui.add_space(size::MENU_PAD);
            }
            ui.horizontal(|ui| {
                for (label, upright, tip) in [
                    (
                        "Follow path",
                        false,
                        "The profile turns with the path's bends, never twisting about it",
                    ),
                    (
                        "Upright",
                        true,
                        "The profile's up stays as near the blue axis as the path allows",
                    ),
                ] {
                    if ui
                        .add(
                            SoftButton::new(label)
                                .small()
                                .selected(r.upright == upright),
                        )
                        .on_hover_text(tip)
                        .clicked()
                    {
                        ops.push(PanelOp::Sweep(SweepOp::Upright(upright)));
                    }
                }
            });
            ui.add_space(size::MENU_PAD);
            let mut caps = r.caps;
            if ui
                .add(SoftToggle::new(&mut caps, "Caps: close a pipe's ends"))
                .on_hover_text("Close the open flat ends of a pipe with faces, making a solid")
                .changed()
            {
                ops.push(PanelOp::Sweep(SweepOp::Caps(caps)));
            }
            ui.add_space(size::MENU_PAD);
            if let Some(why) = r.refused {
                ui.label(RichText::new(why).color(color::WARN));
            }
            if r.changes_last {
                ui.label(RichText::new("A change makes the last sweep again.").color(color::MUTED));
            }
        });
    if after_card(ui, &mut p.folded, "Sweep", resp) {
        p.sweep_closed = true;
    }
}
