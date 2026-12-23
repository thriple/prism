//! Render > Render View (brief 69 part 5e): the viewport shows the
//! path-traced picture, and this bar at its foot says how far it is.

use egui::{Align2, Area, Context, Id, Order, RichText, Sense, Ui, vec2};
use prism_doc::RenderSettings;
use prism_doc::render::MOST_SAMPLES;
use prism_ui::emboss;
use prism_ui::theme::{self, color, radius, size};
use prism_ui::widgets::{SoftButton, SoftToggle, field};

use crate::render_final::{Standing, clock};

use super::{Chrome, PanelOp, Source};

/// The Render View, and how its picture stands.
#[derive(Default)]
pub struct RenderView {
    pub open: bool,
    /// Render Settings opened with it, and closes with it.
    pub brought: bool,
    pub paused: bool,
    /// Save Image was pressed.
    pub save: bool,
    pub samples: u32,
    pub problem: Option<String>,
    /// Render Image was asked for; how it stands while it works; and that
    /// it is to end, with the picture so far or without.
    pub start: bool,
    pub image: Option<Standing>,
    pub end: Option<bool>,
    /// The file it would make, for a folder and name.
    pub next: Option<((String, String), String)>,
    /// The viewport in pixels.
    pub px: [u32; 2],
}

pub(super) fn show(chrome: &mut Chrome, ctx: &Context, viewport: egui::Rect) {
    if !chrome.render.open && chrome.render.image.is_none() {
        return;
    }
    // Pick Focus: the next click in the picture.
    if chrome.panels.focusing && chrome.render.open {
        Area::new(Id::unique("render-focus"))
            .order(Order::Background)
            .fixed_pos(viewport.min)
            .show(ctx, |ui| {
                let (r, pick) = ui.allocate_exact_size(viewport.size(), Sense::click());
                if pick.hovered() {
                    ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
                }
                if let Some(at) = pick.interact_pointer_pos().filter(|_| pick.clicked()) {
                    let q = (at - r.min) / r.size();
                    chrome.panel_ops.push(PanelOp::Focus(
                        [f64::from(q.x), f64::from(q.y)],
                        f64::from(r.width() / r.height()),
                    ));
                    chrome.panels.focusing = false;
                }
            });
    }
    Area::new(Id::unique("render-bar"))
        .order(Order::Middle)
        .pivot(Align2::CENTER_BOTTOM)
        .fixed_pos(viewport.center_bottom() - vec2(0.0, size::RENDER_PAD))
        .show(ctx, |ui| {
            let back = ui.painter().add(egui::Shape::Noop);
            let bar = egui::Frame::new()
                .inner_margin(size::RENDER_PAD * 0.75)
                .show(ui, |ui| ui.horizontal(|ui| bar(chrome, ui)));
            let mut shapes = Vec::new();
            emboss::floating(
                &mut shapes,
                bar.response.rect,
                radius::CARD,
                color::SURFACE,
                1.0,
            );
            ui.painter().set(back, egui::Shape::Vec(shapes));
        });
}

fn bar(chrome: &mut Chrome, ui: &mut Ui) {
    // All as tall as the box, so that they line up.
    ui.set_min_height(size::FIELD_HEIGHT);
    if let Some(s) = chrome.render.image.clone() {
        return image_bar(chrome, ui, &s);
    }
    let now = chrome.panel_data.render;
    let v = &mut chrome.render;
    if let Some(why) = &v.problem {
        ui.label(RichText::new(why).color(color::INK));
    } else {
        let label = if v.paused { "Resume" } else { "Pause" };
        if ui
            .add_enabled(
                v.paused || v.samples < now.samples,
                SoftButton::new(label).small(),
            )
            .clicked()
        {
            v.paused = !v.paused;
        }
        let done = RichText::new(format!("{:>4} of", v.samples.min(now.samples)))
            .font(theme::mono())
            .color(color::MUTED);
        ui.label(done);
        samples_box(ui, &now, &mut chrome.panel_ops);
        ui.label(RichText::new("samples").color(color::MUTED));
        ui.add_space(size::ROW_GAP);
        let mut on = chrome.prefs.denoise;
        if ui
            .add(SoftToggle::new(&mut on, "Denoise").small())
            .on_hover_text("Even out the grain while the picture is still rough")
            .changed()
        {
            chrome.run("render.denoise", Source::Menu);
        }
        if ui.add(SoftButton::new("Settings…").small()).clicked() {
            chrome.run("render.settings", Source::Menu);
        }
        let v = &mut chrome.render;
        if ui
            .add_enabled(v.samples > 0, SoftButton::new("Save Image…").small())
            .clicked()
        {
            v.save = true;
        }
    }
    if ui
        .add(SoftButton::new("×").small())
        .on_hover_text("Back to the usual view")
        .clicked()
    {
        chrome.run("render.view", Source::Menu);
    }
}

/// Render Image at work: how far, and two ways to end it.
fn image_bar(chrome: &mut Chrome, ui: &mut Ui, s: &Standing) {
    let muted = |t: String| RichText::new(t).font(theme::mono()).color(color::MUTED);
    ui.label("Rendering");
    if s.saving {
        ui.label(muted("saving…".into()));
        return;
    }
    ui.label(muted(format!("{} of {} samples", s.samples, s.of)));
    ui.label(muted(match s.limit {
        Some(l) => format!("{} of {}", clock(s.time), clock(l)),
        None => clock(s.time),
    }));
    if ui
        .add_enabled(s.samples > 0, SoftButton::new("Finish Now").small())
        .on_hover_text("Save the picture as it is")
        .clicked()
    {
        chrome.render.end = Some(true);
    }
    if ui
        .add(SoftButton::new("Cancel").small())
        .on_hover_text("Stop, and save nothing")
        .clicked()
    {
        chrome.render.end = Some(false);
    }
}

/// How many samples to go to, typed.
pub(super) fn samples_box(ui: &mut Ui, now: &RenderSettings, ops: &mut Vec<PanelOp>) {
    let tip = format!("Samples each pixel gets, 1 to {MOST_SAMPLES}");
    let shown = now.samples.to_string();
    if let Some(n) = typed(ui, "samples", &shown, "", size::NUMBER_BOX, &tip)
        .and_then(|t| t.trim().parse::<u32>().ok())
    {
        let samples = n.clamp(1, MOST_SAMPLES);
        ops.push(PanelOp::Render(RenderSettings { samples, ..*now }, "typed"));
    }
}

/// A box to type in: what was typed, once Enter or a click elsewhere ends
/// it. It keeps the text while it has the keys.
pub(super) fn typed(
    ui: &mut Ui,
    what: &str,
    shown: &str,
    hint: &str,
    width: f32,
    tip: &str,
) -> Option<String> {
    let id = ui.scope_id().with(what);
    let mut text = ui
        .data(|d| d.get_temp::<String>(id))
        .unwrap_or_else(|| shown.to_owned());
    let f = field(ui, &mut text, hint, width).on_hover_text(tip);
    // On the frame Enter is pressed it still has the focus, too.
    if f.lost_focus() {
        ui.data_mut(|d| d.remove::<String>(id));
        return (text != shown).then_some(text);
    }
    if f.has_focus() {
        ui.data_mut(|d| d.insert_temp(id, text));
    }
    None
}
