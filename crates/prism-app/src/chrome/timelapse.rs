//! The Timelapse window (brief 60 Part 6): plays the modeling recording
//! back in the viewport, in the side column. Window > Timelapse opens it;
//! the Record switch in the top right corner makes the recording.

use egui::{RichText, Ui};
use prism_tools::session::{CameraPath, TimelapseOp};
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
            ui.add_space(size::MENU_PAD);
            ui.label("Camera");
            ui.horizontal_wrapped(|ui| {
                for (label, path, tip) in [
                    (
                        "Still",
                        CameraPath::Still,
                        "Where you put it: orbit, pan and zoom as usual",
                    ),
                    (
                        "Turntable",
                        CameraPath::Turntable,
                        "Once round the finished model",
                    ),
                    (
                        "Follow",
                        CameraPath::Follow,
                        "Eases toward what each step changed",
                    ),
                    ("Keyed", CameraPath::Keyed, "Along the camera keys you set"),
                ] {
                    if ui
                        .add(SoftButton::new(label).small().selected(t.path == path))
                        .on_hover_text(tip)
                        .clicked()
                    {
                        ops.push(PanelOp::Timelapse(TimelapseOp::Path(path)));
                    }
                }
            });
            ui.horizontal(|ui| {
                if ui
                    .add(SoftButton::new("Key this view").small())
                    .on_hover_text(
                        "A camera key at this step, from the view now (Keyed follows them)",
                    )
                    .clicked()
                {
                    ops.push(PanelOp::Timelapse(TimelapseOp::CameraKey));
                }
                if t.camera_keys > 0
                    && ui
                        .add(SoftButton::new("Clear").small())
                        .on_hover_text("Take away every camera key")
                        .clicked()
                {
                    ops.push(PanelOp::Timelapse(TimelapseOp::ClearCameraKeys));
                }
            });
            muted(ui, &format!("{} camera keys", t.camera_keys));
            ui.add_space(size::MENU_PAD);
            ui.label("Sun");
            ui.horizontal(|ui| {
                let day = t.sun_keys > 0;
                if ui
                    .add(SoftButton::new("One day").small().selected(day))
                    .on_hover_text("Sunrise at the first step to sunset at the last, with shadows")
                    .clicked()
                {
                    ops.push(PanelOp::Timelapse(TimelapseOp::OneDay(true)));
                }
                if day
                    && ui
                        .add(SoftButton::new("No sun").small())
                        .on_hover_text("Take away every sun key (the view's own light)")
                        .clicked()
                {
                    ops.push(PanelOp::Timelapse(TimelapseOp::OneDay(false)));
                }
            });
            muted(
                ui,
                &match t.sun_hours {
                    Some(h) => format!(
                        "The hour at this step: {:02}:{:02}",
                        h as u32,
                        ((h.fract()) * 60.0).round() as u32
                    ),
                    None => "The hour at this step (sets a sun key)".to_owned(),
                },
            );
            let mut hours = t.sun_hours.unwrap_or(12.0) as f32;
            if ui
                .add(SoftSlider::new(&mut hours, 0.0..=24.0, "Hour at this step").step(0.25))
                .on_hover_text("A sun key at this step: the time of day here")
                .changed()
            {
                ops.push(PanelOp::Timelapse(TimelapseOp::SunKey(f64::from(hours))));
            }
            muted(ui, &format!("{} sun keys", t.sun_keys));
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
