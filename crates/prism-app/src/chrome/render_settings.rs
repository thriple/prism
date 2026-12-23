//! Render > Render Settings (brief 69 part 5): how good the Render View's
//! picture gets, and how its light is shown.

use egui::{RichText, Ui};
use prism_doc::Look;
use prism_doc::render::{
    MOST_BLUR, MOST_BOUNCES, MOST_EXPOSURE, MOST_SAMPLES, PRESETS, RenderSettings,
};
use prism_ui::theme::{color, size};
use prism_ui::widgets::{SideCard, SoftButton, SoftSlider, SoftToggle};

use super::panels::{PanelData, PanelOp, Panels, after_card};

pub const TITLE: &str = "Render Settings";

pub(super) fn card(ui: &mut Ui, p: &mut Panels, data: &PanelData, ops: &mut Vec<PanelOp>) {
    if !p.render {
        return;
    }
    let now = data.render;
    let mut picking = p.focusing;
    let resp = SideCard::new(TITLE)
        .subtitle("For Render > Render View")
        .show(ui, p.folded.contains(TITLE), |ui| {
            let mut ask = |what: &'static str, set: &dyn Fn(&mut RenderSettings)| {
                let mut r = now;
                set(&mut r);
                ops.push(PanelOp::Render(r, what));
            };
            caption(ui, "Quality");
            ui.horizontal_wrapped(|ui| {
                for (name, samples, bounces) in PRESETS {
                    let on = (now.samples, now.bounces) == (samples, bounces);
                    if ui
                        .add(SoftButton::new(name).small().selected(on))
                        .on_hover_text(format!("{samples} samples, {bounces} bounces"))
                        .clicked()
                    {
                        ask("quality", &|r| (r.samples, r.bounces) = (samples, bounces));
                    }
                }
            });
            // Fine at the low end.
            let mut x = (now.samples as f32).log2();
            let most = (MOST_SAMPLES as f32).log2();
            caption(ui, &format!("Samples {}", now.samples));
            if ui
                .add(SoftSlider::new(&mut x, 0.0..=most, "Samples").step(0.25))
                .on_hover_text("More is cleaner, and takes longer")
                .changed()
            {
                let n = (x.exp2().round() as u32).clamp(1, MOST_SAMPLES);
                ask("samples", &|r| r.samples = n);
            }
            let mut x = now.bounces as f32;
            caption(ui, &format!("Bounces {}", now.bounces));
            if ui
                .add(SoftSlider::new(&mut x, 1.0..=MOST_BOUNCES as f32, "Bounces").step(1.0))
                .on_hover_text("How often light may bounce between faces: more lightens rooms")
                .changed()
            {
                ask("bounces", &|r| r.bounces = x.round() as u32);
            }
            let mut x = now.smooth * 100.0;
            caption(ui, &format!("Denoise {x:.0} %"));
            if ui
                .add(SoftSlider::new(&mut x, 0.0..=100.0, "Denoise").suffix(" %"))
                .on_hover_text("How strongly grain is evened out, while Denoise is on")
                .changed()
            {
                ask("smooth", &|r| r.smooth = x.round() / 100.0);
            }

            ui.add_space(size::MENU_PAD);
            let mut x = now.exposure;
            caption(ui, &format!("Exposure {x:+.1}"));
            if ui
                .add(SoftSlider::new(&mut x, -MOST_EXPOSURE..=MOST_EXPOSURE, "Exposure").step(0.1))
                .on_hover_text("Each step of 1 doubles or halves the light")
                .changed()
            {
                ask("exposure", &|r| r.exposure = (x * 10.0).round() / 10.0);
            }
            let mut x = now.warmth;
            caption(ui, &format!("Warmth {x:+.2}"));
            if ui
                .add(SoftSlider::new(&mut x, -1.0..=1.0, "Warmth").step(0.05))
                .on_hover_text("Left is cooler, right is warmer")
                .changed()
            {
                ask("warmth", &|r| r.warmth = (x * 20.0).round() / 20.0);
            }
            ui.horizontal_wrapped(|ui| {
                ui.label("Look");
                for look in Look::ALL {
                    let tip = match look {
                        Look::Neutral => "Colours as in the viewport, until nearly white",
                        Look::Film => "Softer lights and darks, like film",
                        Look::Plain => "Colours as they are; too bright is plain white",
                    };
                    let b = SoftButton::new(look.name())
                        .small()
                        .selected(now.look == look);
                    if ui.add(b).on_hover_text(tip).clicked() {
                        ask("look", &|r| r.look = look);
                    }
                }
            });

            ui.add_space(size::MENU_PAD);
            let mut x = now.blur * 100.0;
            caption(ui, &format!("Focus blur {x:.1} %"));
            if ui
                .add(SoftSlider::new(&mut x, 0.0..=MOST_BLUR * 100.0, "Focus blur").step(0.1))
                .on_hover_text(
                    "How far things well behind the focus smear, as a part of the picture's \
                     height. A parallel view has none.",
                )
                .changed()
            {
                ask("blur", &|r| r.blur = (x * 10.0).round() / 1000.0);
            }
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add(SoftButton::new("Pick Focus").small().selected(picking))
                    .on_hover_text("Then click in the Render View on what should be sharp")
                    .clicked()
                {
                    picking = !picking;
                }
                if now.focus.is_some()
                    && ui
                        .add(SoftButton::new("Middle").small())
                        .on_hover_text("Focus on what the camera turns about")
                        .clicked()
                {
                    ask("focus", &|r| r.focus = None);
                }
            });
            let mut clay = now.clay;
            if ui
                .add(SoftToggle::new(&mut clay, "Clay"))
                .on_hover_text("Everything in plain grey, to see its form")
                .changed()
            {
                ask("clay", &|r| r.clay = clay);
            }
            if now != RenderSettings::default()
                && ui.add(SoftButton::new("Reset").small()).clicked()
            {
                ask("reset", &|r| *r = RenderSettings::default());
            }
        });
    p.focusing = picking;
    if after_card(ui, &mut p.folded, TITLE, resp) {
        p.render = false;
        p.focusing = false;
    }
}

fn caption(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).color(color::MUTED));
}
