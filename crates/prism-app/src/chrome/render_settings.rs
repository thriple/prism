//! Render > Render Settings (brief 69 part 5): how good the Render View's
//! picture gets, and how its light is shown.

use egui::{RichText, Ui};
use prism_doc::Look;
use prism_doc::render::{
    MOST_BLUR, MOST_BOUNCES, MOST_EXPOSURE, MOST_MINUTES, MOST_SAMPLES, PRESETS, RenderSettings,
    SIZES,
};
use prism_ui::theme::{color, size};
use prism_ui::widgets::{SideCard, SoftButton, SoftSlider, SoftToggle};

use super::render_view::{samples_box, typed as typed_box};
use crate::prefs::Prefs;

use super::panels::{PanelData, PanelOp, Panels, after_card};

pub const TITLE: &str = "Render Settings";

pub(super) fn card(
    ui: &mut Ui,
    p: &mut Panels,
    data: &PanelData,
    prefs: &mut Prefs,
    ops: &mut Vec<PanelOp>,
) {
    if !p.render {
        return;
    }
    let now = data.render;
    let mut picking = p.focusing;
    let mut typed = Vec::new();
    let (folder, _) = prefs.render_to();
    let mut image = false;
    let resp = SideCard::new(TITLE)
        .subtitle("The Render View, and Render Image")
        .show(ui, p.folded.contains(TITLE), |ui| {
            let mut ask = |what: &'static str, set: &dyn Fn(&mut RenderSettings)| {
                let mut r = now;
                set(&mut r);
                ops.push(PanelOp::Render(r, what));
            };
            ui.label("Render Image");
            let row = |ui: &mut Ui, name: &str, add: &mut dyn FnMut(&mut Ui)| {
                ui.horizontal(|ui| {
                    ui.set_min_height(size::FIELD_HEIGHT);
                    caption(ui, name);
                    add(ui);
                });
            };
            row(ui, "Longer side", &mut |ui| {
                let shown = now.size.to_string();
                let tip = "Pixels on the longer side. The picture has the viewport's shape.";
                if let Some(n) = typed_box(ui, "size", &shown, "", size::NUMBER_BOX, tip)
                    .and_then(|t| t.trim().parse::<u32>().ok())
                {
                    let n = n.clamp(*SIZES.start(), *SIZES.end());
                    ask("size", &|r| r.size = n);
                }
                let [w, h] = crate::render_final::size_of(now.size, data.render_px);
                caption(ui, &format!("{w} × {h}"));
            });
            row(ui, "Samples", &mut |ui| {
                let shown = now.final_samples.to_string();
                let tip = "The image is done at this many samples";
                if let Some(n) = typed_box(ui, "final", &shown, "", size::NUMBER_BOX, tip)
                    .and_then(|t| t.trim().parse::<u32>().ok())
                {
                    let n = n.clamp(1, MOST_SAMPLES);
                    ask("final samples", &|r| r.final_samples = n);
                }
            });
            row(ui, "Time limit", &mut |ui| {
                let shown = if now.limit > 0.0 {
                    crate::render_final::clock(f64::from(now.limit) * 60.0)
                } else {
                    String::new()
                };
                let tip = "Minutes (5, or 1:30). The image is done then, if the samples are not \
                           reached first. Empty: no limit.";
                if let Some(m) = typed_box(ui, "limit", &shown, "None", size::NUMBER_BOX, tip)
                    .and_then(|t| crate::render_final::minutes(&t))
                {
                    ask("limit", &|r| r.limit = m.min(MOST_MINUTES));
                }
                caption(ui, "min");
            });
            row(ui, "Name", &mut |ui| {
                let tip = "Each image gets the next number after it";
                let hint = crate::render_final::NAME;
                if let Some(t) = typed_box(
                    ui,
                    "name",
                    &prefs.render_name,
                    hint,
                    size::NUMBER_BOX * 2.0,
                    tip,
                ) {
                    prefs.render_name = match t.trim() {
                        "" => String::new(),
                        t => crate::render_final::clean(t),
                    };
                }
                #[cfg(not(target_arch = "wasm32"))]
                if ui
                    .add(SoftButton::new("Folder…").small())
                    .on_hover_text(&folder)
                    .clicked()
                    && let Some(f) = crate::library::pick_folder()
                {
                    prefs.render_folder = f;
                }
            });
            ui.horizontal(|ui| {
                image = ui
                    .add_enabled(!data.rendering, SoftButton::new("Render").small())
                    .on_hover_text(format!("Saves to {folder}"))
                    .clicked();
                if let Some(f) = &data.render_next {
                    caption(ui, f);
                }
            });

            ui.add_space(size::MENU_PAD);
            ui.label("Render View");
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
            ui.horizontal(|ui| {
                ui.set_min_height(size::FIELD_HEIGHT);
                caption(ui, "Samples");
                samples_box(ui, &now, &mut typed);
            });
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
                    .on_hover_text("Then click in the viewport on what should be sharp")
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
    ops.append(&mut typed);
    if image {
        ops.push(PanelOp::RenderImage);
    }
    if after_card(ui, &mut p.folded, TITLE, resp) {
        p.render = false;
        p.focusing = false;
    }
}

fn caption(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).color(color::MUTED));
}
