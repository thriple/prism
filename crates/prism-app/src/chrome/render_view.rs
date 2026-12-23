//! Render > Render View (brief 69 part 1): a window over the viewport with
//! the path-traced picture of what the viewport shows. It moves by its
//! title, resizes by its corner, and the program goes on working beside
//! it.

use egui::{Align2, Area, Context, Id, Order, Pos2, Rect, Sense, pos2, vec2};
use prism_ui::emboss;
use prism_ui::theme::{self, color, depth, radius, size};
use prism_ui::widgets::SoftButton;

use super::Chrome;

const TITLE: &str = "Render View";

/// The window, and how the picture stands.
#[derive(Default)]
pub struct RenderView {
    pub open: bool,
    /// Its corner and picture width (None: not placed yet).
    at: Option<(Pos2, f32)>,
    pub paused: bool,
    /// Save Image was pressed.
    pub save: bool,
    /// The picture's size in pixels.
    pub px: [u32; 2],
    pub texture: Option<egui::TextureId>,
    pub samples: u32,
    pub problem: Option<String>,
}

pub(super) fn show(chrome: &mut Chrome, ctx: &Context, viewport: Rect) {
    if !chrome.render.open {
        return;
    }
    let v = &mut chrome.render;
    let pad = size::RENDER_PAD;
    let shape = (viewport.height() / viewport.width().max(1.0)).clamp(0.1, 10.0);
    // Everything but the picture.
    let around = vec2(2.0 * pad, size::RENDER_HEAD + size::RENDER_FOOT);
    let screen = ctx.viewport_rect();
    let widest = (screen.width() - around.x)
        .min((screen.height() - around.y) / shape)
        .max(1.0);
    let (at, want) = v.at.unwrap_or_else(|| {
        let w = (viewport.width() * 0.5)
            .clamp(size::RENDER_LEAST, size::RENDER_WIDTH)
            .min(widest);
        (
            pos2(viewport.right() - w - around.x - pad, viewport.top() + pad),
            w,
        )
    });
    let w = want.clamp(size::RENDER_LEAST.min(widest), widest);
    let whole = vec2(w, w * shape) + around;
    let at = pos2(
        // Not under a side column that opened since.
        at.x.min(viewport.right() - whole.x).max(screen.left()),
        at.y.min(screen.bottom() - whole.y).max(screen.top()),
    );
    let mut placed = (at, w);
    Area::new(Id::unique("render-view"))
        .order(Order::Middle)
        .fixed_pos(at)
        .show(ctx, |ui| {
            let v = &mut chrome.render;
            let (r, _) = ui.allocate_exact_size(whole, Sense::click());
            let mut shapes = Vec::new();
            emboss::floating(&mut shapes, r, radius::CARD, color::SURFACE, 1.0);
            ui.painter().extend(shapes);

            let head = Rect::from_min_size(r.min, vec2(whole.x, size::RENDER_HEAD));
            let grip = ui.interact(head, Id::unique("render-view-head"), Sense::drag());
            placed.0 += grip.drag_delta();
            ui.painter().text(
                pos2(head.left() + pad, head.center().y),
                Align2::LEFT_CENTER,
                TITLE,
                theme::title(),
                color::INK,
            );
            let x = Rect::from_center_size(
                pos2(
                    head.right() - pad - size::CLOSE_BUTTON * 0.5,
                    head.center().y,
                ),
                vec2(size::CLOSE_BUTTON, size::CLOSE_BUTTON),
            );
            let close = ui.interact(x, Id::unique("render-view-close"), Sense::click());
            if close.hovered() {
                let mut s = Vec::new();
                emboss::inset(&mut s, x, radius::MENU_BUTTON, depth::MENU_INSET);
                ui.painter().extend(s);
            }
            ui.painter().text(
                x.center(),
                Align2::CENTER_CENTER,
                "×",
                theme::title(),
                color::INK,
            );
            if close.clicked() {
                v.open = false;
            }
            super::frame::soft_switch(
                chrome,
                ui,
                x.left() - size::ROW_GAP,
                head.center().y,
                "render.denoise",
                "Denoise",
                "Denoise: even out the grain while the picture is still rough. \
                 It changes less and less as samples add up.",
            );
            let v = &mut chrome.render;

            let picture =
                Rect::from_min_size(pos2(r.left() + pad, head.bottom()), vec2(w, w * shape));
            let ppp = ctx.pixels_per_point();
            v.px = [picture.width(), picture.height()].map(|s| (s * ppp).round().max(1.0) as u32);
            let round = emboss::fit(picture, radius::LIST_WELL);
            let mut shapes = vec![
                egui::epaint::RectShape::filled(picture, theme::corner(round), color::VIEWPORT)
                    .into(),
            ];
            if let Some(id) = v.texture.filter(|_| v.problem.is_none()) {
                let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                shapes.push(
                    egui::epaint::RectShape::filled(picture, theme::corner(round), color::UNTINTED)
                        .with_texture(id, uv)
                        .into(),
                );
            }
            emboss::inset(&mut shapes, picture, round, depth::WELL);
            ui.painter().extend(shapes);
            if chrome.panels.focusing {
                let pick = ui.interact(picture, Id::unique("render-view-focus"), Sense::click());
                if pick.hovered() {
                    ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
                }
                if let Some(at) = pick.interact_pointer_pos().filter(|_| pick.clicked()) {
                    let q = (at - picture.min) / picture.size();
                    chrome.panel_ops.push(super::PanelOp::Focus(
                        [f64::from(q.x), f64::from(q.y)],
                        f64::from(1.0 / shape),
                    ));
                    chrome.panels.focusing = false;
                }
            }
            if let Some(why) = &v.problem {
                let text =
                    ui.painter()
                        .layout(why.clone(), theme::body(), color::INK, w - 2.0 * pad);
                ui.painter()
                    .galley(picture.center() - text.size() * 0.5, text, color::INK);
            }

            let foot = Rect::from_min_max(
                pos2(r.left() + pad, picture.bottom()),
                pos2(r.right() - pad, r.bottom()),
            );
            ui.scope_builder(
                egui::UiBuilder::new()
                    .max_rect(foot)
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
                |ui| {
                    let most = chrome.panel_data.render.samples;
                    let busy = v.samples < most;
                    let label = if v.paused { "Resume" } else { "Pause" };
                    if ui
                        .add_enabled(v.paused || busy, SoftButton::new(label).small())
                        .clicked()
                    {
                        v.paused = !v.paused;
                    }
                    if ui
                        .add_enabled(v.texture.is_some(), SoftButton::new("Save Image…").small())
                        .clicked()
                    {
                        v.save = true;
                    }
                    ui.label(
                        egui::RichText::new(format!("{} of {most} samples", v.samples.min(most)))
                            .font(theme::mono())
                            .color(color::MUTED),
                    );
                },
            );

            // The bottom right corner resizes it.
            let corner = Rect::from_min_max(r.max - vec2(pad, pad) * 1.6, r.max);
            let c = ui.interact(corner, Id::unique("render-view-size"), Sense::drag());
            if c.hovered() || c.dragged() {
                ctx.set_cursor_icon(egui::CursorIcon::ResizeNwSe);
            }
            // Two short lines show where.
            let ink = if c.hovered() || c.dragged() {
                color::INK
            } else {
                color::MUTED
            };
            for k in [0.55, 0.85] {
                let m = r.max - vec2(pad, pad) * 0.6;
                ui.painter().line_segment(
                    [m - vec2(pad * k, 0.0), m - vec2(0.0, pad * k)],
                    egui::Stroke::new(size::HINT_LINE, ink),
                );
            }
            let d = c.drag_delta();
            placed.1 += if d.x.abs() > d.y.abs() {
                d.x
            } else {
                d.y / shape
            };
        });
    chrome.render.at = Some(placed);
}
