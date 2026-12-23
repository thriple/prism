use std::ops::RangeInclusive;

use egui::{Key, Rect, Response, Sense, Ui, Widget, pos2, vec2};

use crate::anim;
use crate::emboss;
use crate::glass::{self, Tint};
use crate::spring;
use crate::theme::{self, color, depth, motion, radius, size};

/// Slider with a glass-cutout rail and an opaque handle (kit `SoftSlider`).
/// The filled side of the rail is clear glass, the rest frosted. The handle
/// follows the pointer on a spring; holding it lifts it and shows the value.
pub struct SoftSlider<'a> {
    value: &'a mut f32,
    range: RangeInclusive<f32>,
    step: f32,
    label: String,
    suffix: String,
    width: f32,
    handle: f32,
    rail: f32,
    colours: Vec<egui::Color32>,
}

impl<'a> SoftSlider<'a> {
    pub fn new(value: &'a mut f32, range: RangeInclusive<f32>, label: impl Into<String>) -> Self {
        Self {
            value,
            range,
            // Smooth by default: a step of 1 left a 0-to-1 slider only its
            // two ends (owner, 2026-11-12). Callers that want whole steps
            // say so with `step`.
            step: 0.0,
            label: label.into(),
            suffix: String::new(),
            width: size::SLIDER_WIDTH,
            handle: size::SLIDER_HANDLE,
            rail: size::SLIDER_RAIL,
            colours: Vec::new(),
        }
    }

    /// The value moves in steps of this size (0, the default: smoothly;
    /// the arrow keys then move a hundredth of the range).
    pub fn step(mut self, step: f32) -> Self {
        self.step = step;
        self
    }

    /// A small one, this wide, for rows of several.
    pub fn small(mut self, width: f32) -> Self {
        self.width = width;
        self.handle = size::SLIDER_SMALL_HANDLE;
        self.rail = size::SLIDER_SMALL_RAIL;
        self
    }

    /// The rail shows these colours, evenly spread from end to end.
    pub fn colours(mut self, colours: Vec<egui::Color32>) -> Self {
        self.colours = colours;
        self
    }

    /// Text after the number in the value bubble, such as "%".
    pub fn suffix(mut self, suffix: impl Into<String>) -> Self {
        self.suffix = suffix.into();
        self
    }
}

/// Round `v` to the nearest step inside the range.
pub(crate) fn snap(v: f32, min: f32, max: f32, step: f32) -> f32 {
    let v = v.clamp(min, max);
    if step <= 0.0 {
        return v;
    }
    (((v - min) / step).round() * step + min).clamp(min, max)
}

impl Widget for SoftSlider<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let (min, max) = (*self.range.start(), *self.range.end());
        let handle = self.handle;
        let (rect, mut response) =
            ui.allocate_exact_size(vec2(self.width, handle), Sense::click_and_drag());
        let travel = (rect.width() - handle).max(1.0);
        let span = (max - min).max(f32::EPSILON);

        let before = *self.value;
        if let Some(p) = response.interact_pointer_pos()
            && (response.dragged() || response.clicked() || response.is_pointer_button_down_on())
        {
            response.request_focus();
            let v = min + (p.x - rect.left() - handle * 0.5) / travel * span;
            *self.value = snap(v, min, max, self.step);
        }
        if response.has_focus() {
            let step = if self.step > 0.0 {
                self.step
            } else {
                span / 100.0
            };
            let big = step * 10.0;
            ui.input(|i| {
                let mut v = *self.value;
                if i.key_pressed(Key::ArrowRight) || i.key_pressed(Key::ArrowUp) {
                    v += step;
                }
                if i.key_pressed(Key::ArrowLeft) || i.key_pressed(Key::ArrowDown) {
                    v -= step;
                }
                if i.key_pressed(Key::PageUp) {
                    v += big;
                }
                if i.key_pressed(Key::PageDown) {
                    v -= big;
                }
                if i.key_pressed(Key::Home) {
                    v = min;
                }
                if i.key_pressed(Key::End) {
                    v = max;
                }
                *self.value = snap(v, min, max, self.step);
            });
        }
        if *self.value != before {
            response.mark_changed();
        }
        let value = *self.value;
        let text = format!("{}{}", trim(value), self.suffix);
        response.widget_info(|| egui::WidgetInfo::slider(true, f64::from(value), &self.label));

        let ctx = ui.ctx().clone();
        let held = response.is_pointer_button_down_on() || response.dragged();
        let target = handle * 0.5 + (value - min) / span * travel;
        let cx = anim::spring(&ctx, response.id.with("x"), target, spring::HANDLE);
        let lift = anim::spring(
            &ctx,
            response.id.with("lift"),
            if held { depth::LIFTED } else { depth::REST },
            spring::LIFT,
        );
        let grow = anim::spring(
            &ctx,
            response.id.with("grow"),
            if held { 1.0 } else { 0.0 },
            spring::DOT,
        );
        let tip = anim::spring(
            &ctx,
            response.id.with("tip"),
            if held || response.hovered() { 1.0 } else { 0.0 },
            spring::SPRING_SNAPPY,
        );

        if ui.is_rect_visible(rect) {
            let painter = ui.painter();
            let rail = Rect::from_center_size(rect.center(), vec2(rect.width(), self.rail));
            let split = rect.left() + cx;
            let tints = [
                Tint {
                    area: Rect::from_min_max(rail.min, pos2(split, rail.max.y)),
                    frost: color::FROST_RAIL_FILLED,
                },
                Tint {
                    area: Rect::from_min_max(pos2(split, rail.min.y), rail.max),
                    frost: color::FROST_RAIL_EMPTY,
                },
            ];
            if self.colours.len() > 1 {
                painter.add(rainbow(rail, &self.colours));
            } else {
                glass::well_tinted(painter, rail, radius::ROUND, &tints, depth::RAIL_WELL);
            }

            let scale = 1.0 + (motion::HANDLE_GROW - 1.0) * grow;
            let centre = pos2(split, rect.center().y);
            let knob = Rect::from_center_size(centre, vec2(handle, handle) * scale);
            let mut shapes = Vec::new();
            emboss::soft(
                &mut shapes,
                knob,
                radius::ROUND,
                lift,
                depth::HANDLE,
                color::SURFACE,
            );
            // The dimple: a small pressed-in dot that lights up while held.
            let dimple = Rect::from_center_size(
                centre,
                vec2(size::SLIDER_DIMPLE, size::SLIDER_DIMPLE) * (handle / size::SLIDER_HANDLE),
            );
            let fill = if held { color::ACCENT } else { color::SURFACE };
            emboss::soft(
                &mut shapes,
                dimple,
                radius::ROUND,
                -1.0,
                depth::DIMPLE,
                fill,
            );
            super::paint(painter, shapes);
            if handle < size::SLIDER_HANDLE {
                let r = knob.width() * 0.5 - 1.0;
                painter.circle_stroke(centre, r, color::handle_ring());
            }
            super::focus(painter, &response, knob, radius::ROUND);

            if tip > 0.01 {
                value_tip(ui, centre, knob.height() * 0.5, &text, tip);
            }
        }
        response
    }
}

/// A round-ended bar running through `colours`.
fn rainbow(rail: Rect, colours: &[egui::Color32]) -> egui::Shape {
    const STEPS: usize = 64;
    let mut mesh = egui::Mesh::default();
    let r = rail.height() * 0.5;
    for i in 0..=STEPS {
        // Closer together at the round ends.
        let t = 0.5 - 0.5 * (std::f32::consts::PI * i as f32 / STEPS as f32).cos();
        let x = rail.left() + t * rail.width();
        let end = (r - (x - rail.left()).min(rail.right() - x)).max(0.0);
        let half = (r * r - end * end).max(0.0).sqrt();
        let at = t * (colours.len() - 1) as f32;
        let k = (at as usize).min(colours.len() - 2);
        let c = colours[k].lerp_to_gamma(colours[k + 1], at - k as f32);
        mesh.colored_vertex(pos2(x, rail.center().y - half), c);
        mesh.colored_vertex(pos2(x, rail.center().y + half), c);
        if i > 0 {
            let n = 2 * i as u32;
            mesh.add_triangle(n - 2, n - 1, n);
            mesh.add_triangle(n - 1, n, n + 1);
        }
    }
    egui::Shape::mesh(mesh)
}

/// The value bubble above the handle, popping up as `t` goes from 0 to 1.
fn value_tip(ui: &Ui, anchor: egui::Pos2, half: f32, text: &str, t: f32) {
    let mut painter = ui.ctx().layer_painter(egui::LayerId::new(
        egui::Order::Tooltip,
        ui.scope_id().with("value-tip"),
    ));
    painter.multiply_opacity(t.clamp(0.0, 1.0));
    let galley = painter.layout_no_wrap(text.to_owned(), theme::body_strong(), color::INK);
    let [px, py] = size::VALUE_TIP_PAD;
    let rise = (1.0 - t) * motion::POP_RISE;
    let size = galley.size() + vec2(2.0 * px, 2.0 * py);
    let size = vec2(size.x.max(size::SLIDER_HANDLE + px), size.y);
    let bottom = anchor.y - half - size::VALUE_TIP_GAP + rise;
    let r = Rect::from_min_size(pos2(anchor.x - size.x * 0.5, bottom - size.y), size);
    let mut shapes = Vec::new();
    emboss::soft(
        &mut shapes,
        r,
        radius::TOOLTIP,
        1.0,
        depth::TOOLTIP,
        color::SURFACE,
    );
    super::paint(&painter, shapes);
    painter.galley(r.center() - galley.size() * 0.5, galley, color::INK);
}

/// A number without a pointless ".0".
fn trim(v: f32) -> String {
    if v.fract() == 0.0 {
        format!("{v:.0}")
    } else {
        let s = format!("{v:.2}");
        s.trim_end_matches('0').trim_end_matches('.').to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapping_keeps_values_on_steps_and_in_range() {
        assert_eq!(snap(63.6, 0.0, 100.0, 1.0), 64.0);
        assert_eq!(snap(-5.0, 0.0, 100.0, 1.0), 0.0);
        assert_eq!(snap(250.0, 0.0, 100.0, 1.0), 100.0);
        assert_eq!(snap(0.37, 0.0, 1.0, 0.25), 0.25);
        assert_eq!(snap(0.37, 0.0, 1.0, 0.0), 0.37);
    }

    /// A slider over 0 to 1 takes values in between (owner, 2026-11-12:
    /// View Settings' Light and Dark only gave 0 or 100 %).
    #[test]
    fn a_small_range_slides_smoothly() {
        let ctx = egui::Context::default();
        let mut x = 0.5f32;
        let mut seen = Vec::new();
        for px in [0.3f32, 0.47, 0.81] {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(400.0, 100.0),
                )),
                ..Default::default()
            };
            let mut at = None;
            let mut out = ctx.run_ui(input, |ui| {
                let r = ui.add(SoftSlider::new(&mut x, 0.0..=1.0, "t"));
                at = Some(r.rect);
            });
            out.textures_delta.clear();
            let rect = at.expect("drawn");
            let p = egui::pos2(rect.left() + rect.width() * px, rect.center().y);
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(400.0, 100.0),
                )),
                events: vec![
                    egui::Event::PointerMoved(p),
                    egui::Event::PointerButton {
                        pos: p,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: Default::default(),
                    },
                ],
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                ui.add(SoftSlider::new(&mut x, 0.0..=1.0, "t"));
            });
            out.textures_delta.clear();
            seen.push(x);
            let release = egui::RawInput {
                events: vec![egui::Event::PointerButton {
                    pos: p,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: Default::default(),
                }],
                ..Default::default()
            };
            let mut out = ctx.run_ui(release, |ui| {
                ui.add(SoftSlider::new(&mut x, 0.0..=1.0, "t"));
            });
            out.textures_delta.clear();
        }
        assert!(
            seen.iter().all(|v| *v > 0.05 && *v < 0.95),
            "values in between: {seen:?}"
        );
        assert!(seen[0] < seen[1] && seen[1] < seen[2], "{seen:?}");
    }

    #[test]
    fn numbers_read_cleanly() {
        assert_eq!(trim(64.0), "64");
        assert_eq!(trim(0.25), "0.25");
        assert_eq!(trim(1.5), "1.5");
    }
}
