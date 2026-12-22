//! Render > Lights and Environment (brief 69 part 3): the light mixer. The
//! sky with its image, the sun, and every lamp with its brightness, on and
//! off, and Solo; the picked lamp's settings below.

use egui::{RichText, Ui};
use prism_doc::light::SPOT;
use prism_doc::material::{linear_to_srgb, srgb_to_linear};
use prism_doc::{Environment, Light, LightKind};
use prism_tools::session::{LightOp, LightRow};
use prism_ui::theme::{color, size};
use prism_ui::widgets::{SideCard, SoftButton, SoftSlider, SoftToggle, field};

use super::panels::{ImageTo, PanelData, PanelOp, Panels, after_card};

pub const TITLE: &str = "Lights";

pub(super) fn card(ui: &mut Ui, p: &mut Panels, data: &PanelData, ops: &mut Vec<PanelOp>) {
    if !p.lights {
        return;
    }
    let d = &data.lights;
    let resp = SideCard::new(TITLE)
        .subtitle("For Render > Render View")
        .show(ui, p.folded.contains(TITLE), |ui| {
            sky(ui, &d.environment, d.image, ops);
            ui.add_space(size::MENU_PAD);
            caption(ui, "Lamps");
            // The tools are in the menu too; here they are at hand.
            ui.horizontal_wrapped(|ui| {
                for (name, tool) in [
                    ("Point", prism_tools::session::POINT_LIGHT),
                    ("Spot", prism_tools::session::SPOT_LIGHT),
                    ("Area", prism_tools::session::AREA_LIGHT),
                ] {
                    if ui
                        .add(SoftButton::new(format!("Add {name}")).small())
                        .on_hover_text("Click what it should light, then where it goes")
                        .clicked()
                    {
                        ops.push(PanelOp::Tool(tool));
                    }
                }
            });
            for r in &d.rows {
                row(ui, r, ops);
            }
            match d.rows.iter().find(|r| r.picked) {
                Some(r) => edit(ui, p, r, ops),
                None => p.light_name = None,
            }
        });
    if after_card(ui, &mut p.folded, TITLE, resp) {
        p.lights = false;
    }
}

/// The sky, its image, and the sun.
fn sky(ui: &mut Ui, now: &Environment, image: Option<[u32; 2]>, ops: &mut Vec<PanelOp>) {
    let mut ask = |what: &'static str, set: &dyn Fn(&mut Environment)| {
        let mut e = now.clone();
        set(&mut e);
        ops.push(PanelOp::Light(LightOp::Environment(e, what)));
    };
    if let Some(x) = level(ui, "Sky", now.sky, "1 is an ordinary day") {
        ask("sky", &|e| e.sky = x);
    }
    if let Some(x) = level(
        ui,
        "Sun",
        now.sun,
        "The sun of View Settings; 0 leaves the light to the sky and the lamps",
    ) {
        ask("sun", &|e| e.sun = x);
    }
    let mut pick = false;
    match image {
        None => {
            pick = ui
                .add(SoftButton::new("Sky Image…").small())
                .on_hover_text(
                    "A panorama all the way round (HDR, EXR, PNG or JPEG) that lights the scene",
                )
                .clicked();
        }
        Some([w, h]) => {
            caption(ui, &format!("Sky image: {w} × {h} pixels"));
            let mut turn = now.turn.to_degrees() as f32;
            caption(ui, &format!("Turn {turn:.0}°"));
            if ui
                .add(SoftSlider::new(&mut turn, -180.0..=180.0, "Turn").suffix("°"))
                .changed()
            {
                let turn = f64::from(turn.round()).to_radians();
                ask("turn", &|e| e.turn = turn);
            }
            let mut shown = now.shown;
            if ui
                .add(SoftToggle::new(&mut shown, "Show it behind the model"))
                .changed()
            {
                ask("shown", &|e| e.shown = shown);
            }
            ui.horizontal_wrapped(|ui| {
                pick = ui.add(SoftButton::new("Replace…").small()).clicked();
                if ui
                    .add(SoftButton::new("Remove Image").small())
                    .on_hover_text("Back to the drawn sky and sun")
                    .clicked()
                {
                    ask("image", &|e| {
                        e.image = None;
                        // It went out when the image came.
                        if e.sun == 0.0 {
                            e.sun = 1.0;
                        }
                    });
                }
            });
        }
    }
    if pick {
        ops.push(PanelOp::LoadImage(ImageTo::Sky));
    }
}

/// A brightness slider: the new value, if it moved. It runs with the root:
/// fine at the dim end, up to 100.
fn level(ui: &mut Ui, name: &str, now: f32, tip: &str) -> Option<f32> {
    let mut x = now.max(0.0).sqrt();
    caption(ui, &format!("{name} {now:.2}"));
    ui.add(SoftSlider::new(&mut x, 0.0..=10.0, name))
        .on_hover_text(tip)
        .changed()
        .then(|| (x * x * 100.0).round() / 100.0)
}

fn change(r: &LightRow, ops: &mut Vec<PanelOp>, what: &'static str, set: impl FnOnce(&mut Light)) {
    let mut l = r.light.clone();
    set(&mut l);
    ops.push(PanelOp::Light(LightOp::Edit(r.id, l, what)));
}

/// One lamp in the mixer.
fn row(ui: &mut Ui, r: &LightRow, ops: &mut Vec<PanelOp>) {
    ui.horizontal_wrapped(|ui| {
        let mut on = r.light.on;
        if ui
            .add(SoftToggle::new(&mut on, ""))
            .on_hover_text("On or off")
            .changed()
        {
            change(r, ops, "on", |l| l.on = on);
        }
        if ui
            .add(
                SoftButton::new(r.light.name.as_str())
                    .small()
                    .selected(r.picked),
            )
            .on_hover_text("Its settings")
            .clicked()
        {
            ops.push(PanelOp::Light(LightOp::Pick(r.id)));
        }
        if ui
            .add(SoftButton::new("Solo").small().selected(r.solo))
            .on_hover_text("Only this lamp's light, to see what it does (not saved)")
            .clicked()
        {
            ops.push(PanelOp::Light(LightOp::Solo(r.id)));
        }
        caption(ui, &format!("{:.2}", r.light.brightness));
    });
}

/// The picked lamp's settings.
fn edit(ui: &mut Ui, p: &mut Panels, r: &LightRow, ops: &mut Vec<PanelOp>) {
    ui.add_space(size::MENU_PAD);
    caption(ui, "Edit");
    let l = &r.light;
    ui.horizontal_wrapped(|ui| {
        ui.label("Name");
        if p.light_name.as_ref().is_none_or(|(id, _)| *id != r.id) {
            p.light_name = Some((r.id, l.name.clone()));
        }
        let text = &mut p.light_name.as_mut().expect("set").1;
        let resp = field(ui, text, "Name", 160.0);
        let typed = text.trim();
        if resp.lost_focus() && !typed.is_empty() && typed != l.name {
            change(r, ops, "name", |l| l.name = typed.to_owned());
        } else if !resp.has_focus() && *text != l.name {
            // It changed elsewhere (undo).
            text.clone_from(&l.name);
        }
    });
    if let Some(x) = level(
        ui,
        "Brightness",
        l.brightness,
        "1 makes what it aims at as bright as in the sun, however far off the lamp is",
    ) {
        change(r, ops, "brightness", |l| l.brightness = x);
    }
    ui.horizontal_wrapped(|ui| {
        ui.label("Colour");
        let mut rgb = l
            .color
            .map(|c| (linear_to_srgb(c.clamp(0.0, 1.0)) * 255.0).round() as u8);
        if egui::widgets::color_picker::color_edit_button_srgb(ui, &mut rgb).changed() {
            change(r, ops, "colour", |l| {
                l.color = rgb.map(|c| srgb_to_linear(f32::from(c) / 255.0));
            });
        }
    });
    if let LightKind::Spot {
        radius,
        angle,
        soft,
    } = l.kind
    {
        let mut deg = angle.to_degrees() as f32;
        caption(ui, &format!("Cone {deg:.0}°"));
        if ui
            .add(SoftSlider::new(&mut deg, 2.0..=170.0, "Cone").suffix("°"))
            .changed()
        {
            let angle = f64::from(deg.round()).to_radians().clamp(SPOT[0], SPOT[1]);
            change(r, ops, "cone", |l| {
                l.kind = LightKind::Spot {
                    radius,
                    angle,
                    soft,
                };
            });
        }
        let mut edge = soft as f32;
        caption(ui, &format!("Soft edge {edge:.2}"));
        if ui
            .add(SoftSlider::new(&mut edge, 0.0..=1.0, "Soft edge"))
            .changed()
        {
            let soft = f64::from((edge * 100.0).round() / 100.0);
            change(r, ops, "edge", |l| {
                l.kind = LightKind::Spot {
                    radius,
                    angle,
                    soft,
                };
            });
        }
    }
    for (which, name, shown) in &r.sizes {
        ui.horizontal_wrapped(|ui| {
            ui.label(*name);
            let mut text = match &p.light_size {
                Some((w, t)) if w == which => t.clone(),
                _ => shown.clone(),
            };
            let f = field(ui, &mut text, name, 120.0)
                .on_hover_text("A bigger lamp makes softer shadows; it is as bright");
            if f.has_focus() {
                p.light_size = Some((*which, text.clone()));
            }
            if f.lost_focus() {
                p.light_size = None;
                if text.trim() != shown {
                    ops.push(PanelOp::Light(LightOp::Size(r.id, *which, text)));
                }
            }
        });
    }
    if ui.add(SoftButton::new("Delete Light").small()).clicked() {
        ops.push(PanelOp::Light(LightOp::Delete(r.id)));
    }
}

fn caption(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).color(color::MUTED));
}
