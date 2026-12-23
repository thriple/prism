//! A colour swatch (the Materials window): a rounded square of the
//! colour, ringed in the accent when it is the one chosen.

use egui::{Color32, Response, Sense, StrokeKind, TextureId, Ui, vec2};

use crate::theme::{color, radius, size};

/// A clickable swatch of `colour`; `chosen` rings it.
pub fn swatch(ui: &mut Ui, colour: Color32, chosen: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(size::SWATCH, size::SWATCH), Sense::click());
    ui.painter().rect_filled(rect, radius::MENU_BUTTON, colour);
    ring(ui, rect, response, chosen)
}

/// A clickable swatch showing a picture (a texture's image).
pub fn image_swatch(ui: &mut Ui, picture: TextureId, chosen: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(size::SWATCH, size::SWATCH), Sense::click());
    egui::Image::new((picture, rect.size()))
        .corner_radius(radius::MENU_BUTTON)
        .paint_at(ui, rect);
    ring(ui, rect, response, chosen)
}

/// The swatch's edge, and its ring when chosen or hovered.
fn ring(ui: &Ui, rect: egui::Rect, response: Response, chosen: bool) -> Response {
    let p = ui.painter();
    p.rect_stroke(
        rect,
        radius::MENU_BUTTON,
        color::swatch_edge(),
        StrokeKind::Inside,
    );
    if chosen || response.hovered() {
        p.rect_stroke(
            rect.expand(size::SWATCH_RING),
            radius::MENU_BUTTON + size::SWATCH_RING,
            color::swatch_ring(chosen),
            StrokeKind::Outside,
        );
    }
    response
}

/// A clickable round swatch (the picture has the ball), ringed when chosen.
pub fn ball_swatch(ui: &mut Ui, picture: TextureId, chosen: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(size::SWATCH, size::SWATCH), Sense::click());
    egui::Image::new((picture, rect.size())).paint_at(ui, rect);
    if chosen || response.hovered() {
        ui.painter().circle_stroke(
            rect.center(),
            rect.width() * 0.5 + size::SWATCH_RING * 0.5,
            color::swatch_ring(chosen),
        );
    }
    response
}
