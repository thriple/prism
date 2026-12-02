//! The Timelapse window (brief 60 Part 6): plays the modeling recording
//! back in the viewport, in the side column. Window > Timelapse opens it;
//! the Record switch in the top right corner makes the recording.

use egui::{RichText, Ui};
use prism_tools::session::TimelapseOp;
use prism_ui::theme::{color, size};
use prism_ui::widgets::{SideCard, SoftButton, SoftSlider};

use super::panels::{PanelData, PanelOp, Panels, after_card};

/// Speeds offered, steps a second.
const SPEEDS: [f64; 7] = [1.0, 5.0, 10.0, 30.0, 100.0, 300.0, 1000.0];

pub(super) fn card(ui: &mut Ui, p: &mut Panels, data: &PanelData, ops: &mut Vec<PanelOp>) {
    if !p.timelapse {
        return;
    }
    let t = &data.timelapse;
    let subtitle = if t.recording {
        format!("Recording · {} steps", t.steps)
    } else {
        format!("{} steps recorded", t.steps)
    };
    let resp = SideCard::new("Timelapse").subtitle(&subtitle).show(
        ui,
        p.folded.contains("Timelapse"),
        |ui| {
            if !t.open {
                if t.steps == 0 {
                    muted(
                        ui,
                        "Turn on Record in the top right corner, model, then play it back here.",
                    );
                    return;
                }
                if ui
                    .add(SoftButton::new("Play back"))
                    .on_hover_text("Show the recording in the viewport, from its first step")
                    .clicked()
                {
                    ops.push(PanelOp::Timelapse(TimelapseOp::Open));
                }
                return;
            }
            ui.horizontal(|ui| {
                let (label, op, tip) = if t.playing {
                    ("Pause", TimelapseOp::Pause, "Stop where it is")
                } else {
                    ("Play", TimelapseOp::Play, "Play on from here")
                };
                if ui.add(SoftButton::new(label)).on_hover_text(tip).clicked() {
                    ops.push(PanelOp::Timelapse(op));
                }
                if ui
                    .add(SoftButton::new("Done").small())
                    .on_hover_text("Back to the model (Esc)")
                    .clicked()
                {
                    ops.push(PanelOp::Timelapse(TimelapseOp::Close));
                }
            });
            ui.add_space(size::MENU_PAD);
            let last = t.frames.saturating_sub(1).max(1);
            let mut at = t.frame as f32;
            if ui
                .add(SoftSlider::new(&mut at, 0.0..=last as f32, "Step").step(1.0))
                .changed()
            {
                ops.push(PanelOp::Timelapse(TimelapseOp::Seek(at.round() as usize)));
            }
            let what = if t.step.is_empty() {
                "The start".to_owned()
            } else {
                t.step.clone()
            };
            muted(ui, &format!("{} of {}: {what}", t.frame, last));
            ui.add_space(size::MENU_PAD);
            ui.label("Steps a second");
            ui.horizontal_wrapped(|ui| {
                for v in SPEEDS {
                    let chosen = (t.speed - v).abs() < 1e-9;
                    if ui
                        .add(SoftButton::new(format!("{v}")).small().selected(chosen))
                        .clicked()
                    {
                        ops.push(PanelOp::Timelapse(TimelapseOp::Speed(v)));
                    }
                }
            });
            ui.add_space(size::MENU_PAD);
            if ui
                .add(
                    SoftButton::new("Show undone work")
                        .small()
                        .selected(t.show_undone),
                )
                .on_hover_text("Also show work you later undid (off: only the work that stayed)")
                .clicked()
            {
                ops.push(PanelOp::Timelapse(TimelapseOp::ShowUndone(!t.show_undone)));
            }
            muted(
                ui,
                "The camera still moves while it plays. Camera paths and the sun come next.",
            );
        },
    );
    if after_card(ui, &mut p.folded, "Timelapse", resp) {
        p.timelapse = false;
        if t.open {
            ops.push(PanelOp::Timelapse(TimelapseOp::Close));
        }
    }
}

fn muted(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).color(color::MUTED));
}
