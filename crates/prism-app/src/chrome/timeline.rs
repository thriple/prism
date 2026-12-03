//! The animation timeline along the bottom of the window (brief 60; the
//! owner asked for it "as a bottom panel, as is traditional", After
//! Effects style).
//!
//! It shows while a timelapse plays back: a ruler in steps with the
//! playhead, a row with a tick for each frame, and a row of keys for each
//! track (the camera and the sun). Click or drag on the ruler to scrub;
//! drag a key to move it; right-click a key to change how it eases or take
//! it away; the + beside a track sets a key at the playhead. The wheel
//! zooms about the pointer, Shift and the wheel pans, and Fit shows it all.
//!
//! A key's shape says its ease, as in After Effects: a diamond moves
//! evenly, a circle eases in and out, a square holds.

use egui::{Align2, Area, Context, Id, Order, Pos2, Rect, Sense, Shape, Stroke, pos2, vec2};
use prism_doc::timeline::Ease;
use prism_tools::session::{TimelapseOp, TimelapsePanel, TrackKind};
use prism_ui::emboss;
use prism_ui::theme::{self, color, radius, size};
use prism_ui::widgets::SoftButton;

use super::Chrome;
use super::panels::PanelOp;

/// The timeline's own state: what part of it shows, and the key being
/// dragged.
#[derive(Clone, Debug, Default)]
pub struct View {
    /// The steps shown, first to last (None: all of it).
    span: Option<(f64, f64)>,
    /// A key being dragged: its track, where it was and where it is now
    /// (in steps).
    dragging: Option<(TrackKind, f64, f64)>,
}

/// The fewest steps the timeline zooms in to.
const MIN_SPAN: f64 = 2.0;

/// Points a wheel notch counts as.
const WHEEL_LINE: f32 = 40.0;

/// Maps steps to x across the track area.
#[derive(Clone, Copy, Debug)]
struct Scale {
    left: f32,
    width: f32,
    from: f64,
    to: f64,
}

impl Scale {
    fn x(&self, t: f64) -> f32 {
        let span = (self.to - self.from).max(1e-9);
        self.left + ((t - self.from) / span) as f32 * self.width
    }

    fn t(&self, x: f32) -> f64 {
        let span = self.to - self.from;
        self.from + f64::from((x - self.left) / self.width.max(1.0)) * span
    }
}

/// The steps between ruler numbers: 1, 2 or 5 times a power of ten, the
/// first leaving at least `gap` pixels between numbers.
fn tick_step(span: f64, width: f32, gap: f32) -> f64 {
    let per_px = span / f64::from(width.max(1.0));
    let least = per_px * f64::from(gap);
    let mut step = 1.0;
    loop {
        for m in [1.0, 2.0, 5.0] {
            if step * m >= least {
                return step * m;
            }
        }
        step *= 10.0;
    }
}

/// The span shown after zooming by `factor` (below 1 zooms in) about step
/// `at`, kept within the recording and at least a few steps wide.
fn zoomed(span: (f64, f64), at: f64, factor: f64, length: f64) -> (f64, f64) {
    let (a, b) = span;
    let width = ((b - a) * factor).clamp(MIN_SPAN.min(length.max(1.0)), length.max(1.0));
    let k = if b > a { (at - a) / (b - a) } else { 0.5 };
    let start = (at - width * k).clamp(0.0, (length - width).max(0.0));
    (start, start + width)
}

/// The span shown after moving it by `by` steps, kept within the recording.
fn panned(span: (f64, f64), by: f64, length: f64) -> (f64, f64) {
    let width = span.1 - span.0;
    let start = (span.0 + by).clamp(0.0, (length - width).max(0.0));
    (start, start + width)
}

/// Where the timeline goes: under the viewport, above the status bar.
pub(super) fn shown(chrome: &Chrome) -> bool {
    chrome.panel_data.timelapse.open
}

pub(super) fn show(chrome: &mut Chrome, ctx: &Context, rect: Rect) {
    let t = chrome.panel_data.timelapse.clone();
    let mut view = std::mem::take(&mut chrome.timeline);
    let mut ops = Vec::new();
    Area::new(Id::unique("timeline"))
        .order(Order::Middle)
        .fixed_pos(rect.min)
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(rect.size(), Sense::hover());
            let mut shapes = Vec::new();
            emboss::floating(&mut shapes, rect, radius::CARD, color::SURFACE, 1.0);
            ui.painter().extend(shapes);
            let inner = rect.shrink(size::TIMELINE_PAD);
            body(ui, inner, &t, &mut view, &mut ops);
        });
    chrome.timeline = view;
    chrome
        .panel_ops
        .extend(ops.into_iter().map(PanelOp::Timelapse));
}

fn body(
    ui: &mut egui::Ui,
    rect: Rect,
    t: &TimelapsePanel,
    view: &mut View,
    ops: &mut Vec<TimelapseOp>,
) {
    let length = t.length.max(1.0);
    let span = view
        .span
        .map(|(a, b)| (a.max(0.0), b.min(length)))
        .filter(|(a, b)| b > a)
        .unwrap_or((0.0, length));
    // The header: play, where it is, Fit.
    let header = Rect::from_min_size(rect.min, vec2(rect.width(), size::TIMELINE_ROW));
    let mut head = ui.new_child(egui::UiBuilder::new().max_rect(header));
    head.horizontal(|ui| {
        let (label, op) = if t.playing {
            ("Pause", TimelapseOp::Pause)
        } else {
            ("Play", TimelapseOp::Play)
        };
        if ui.add(SoftButton::new(label).small()).clicked() {
            ops.push(op);
        }
        let what = if t.step.is_empty() {
            "the start".to_owned()
        } else {
            t.step.clone()
        };
        ui.label(
            egui::RichText::new(format!(
                "Step {} of {}: {what}",
                t.time.round() as i64,
                t.length as i64
            ))
            .color(color::MUTED),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .add(SoftButton::new("Done").small())
                .on_hover_text("Back to the model (Esc)")
                .clicked()
            {
                ops.push(TimelapseOp::Close);
            }
            if ui
                .add(SoftButton::new("Fit").small().selected(view.span.is_none()))
                .on_hover_text("Show the whole recording (the wheel zooms, Shift pans)")
                .clicked()
            {
                view.span = None;
            }
        });
    });

    // The rows: the ruler, the frames, then one per track.
    let top = header.bottom() + size::MENU_PAD;
    let labels = Rect::from_min_max(
        pos2(rect.left(), top),
        pos2(rect.left() + size::TIMELINE_LABELS, rect.bottom()),
    );
    let area = Rect::from_min_max(pos2(labels.right(), top), rect.max);
    let mut shapes = Vec::new();
    emboss::soft(
        &mut shapes,
        area,
        radius::ITEM,
        -1.0,
        theme::depth::FIELD_WELL,
        color::FROST,
    );
    ui.painter().extend(shapes);
    let pad = size::TIMELINE_KEY * 2.0;
    let scale = Scale {
        left: area.left() + pad,
        width: area.width() - 2.0 * pad,
        from: span.0,
        to: span.1,
    };
    let ruler = Rect::from_min_size(area.min, vec2(area.width(), size::TIMELINE_RULER));
    let row = |k: usize| {
        Rect::from_min_size(
            pos2(area.left(), ruler.bottom() + k as f32 * size::TIMELINE_ROW),
            vec2(area.width(), size::TIMELINE_ROW),
        )
    };
    let painter = ui.painter().with_clip_rect(area);

    // The ruler's numbers and the lines under them.
    let step = tick_step(span.1 - span.0, scale.width, size::TIMELINE_TICK_GAP);
    let mut n = (span.0 / step).ceil() * step;
    while n <= span.1 + 1e-9 {
        let x = scale.x(n);
        painter.text(
            pos2(x + 3.0, ruler.center().y),
            Align2::LEFT_CENTER,
            format!("{}", n as i64),
            theme::mono(),
            color::MUTED,
        );
        painter.line_segment(
            [pos2(x, ruler.top() + 4.0), pos2(x, area.bottom())],
            Stroke::new(1.0, color::SEPARATOR.gamma_multiply(3.0)),
        );
        n += step;
    }

    // Row names, and the + that keys a track at the playhead.
    let names = [
        ("Steps", None),
        ("Camera", Some(TrackKind::Camera)),
        ("Sun", Some(TrackKind::Sun)),
    ];
    for (k, (name, track)) in names.iter().enumerate() {
        let r = row(k);
        let label = Rect::from_min_max(
            pos2(labels.left(), r.top()),
            pos2(labels.right(), r.bottom()),
        );
        ui.painter().text(
            pos2(label.left() + 4.0, label.center().y),
            Align2::LEFT_CENTER,
            *name,
            theme::small(),
            color::INK,
        );
        if let Some(track) = track {
            let plus = Rect::from_center_size(
                pos2(label.right() - 18.0, label.center().y),
                vec2(20.0, 20.0),
            );
            let tip = match track {
                TrackKind::Camera => "A camera key here, from the view now",
                TrackKind::Sun => "A sun key here, at the hour the sun has now",
            };
            let resp = ui
                .interact(plus, Id::unique(("timeline plus", k)), Sense::click())
                .on_hover_text(tip);
            let c = if resp.hovered() {
                color::INK_BRIGHT
            } else {
                color::MUTED
            };
            ui.painter()
                .text(plus.center(), Align2::CENTER_CENTER, "+", theme::body(), c);
            if resp.clicked() {
                ops.push(match track {
                    TrackKind::Camera => TimelapseOp::CameraKey,
                    TrackKind::Sun => TimelapseOp::SunKey(t.sun_hours.unwrap_or(12.0)),
                });
            }
        }
        if k > 0 {
            painter.line_segment(
                [r.left_top(), r.right_top()],
                Stroke::new(1.0, color::SEPARATOR.gamma_multiply(2.0)),
            );
        }
    }

    // A tick for each frame (one per pixel at most).
    let frames = row(0);
    let mut last_px = f32::NEG_INFINITY;
    for &m in &t.marks {
        let x = scale.x(m);
        if x - last_px < 1.0 || x < area.left() || x > area.right() {
            continue;
        }
        last_px = x;
        painter.line_segment(
            [
                pos2(x, frames.center().y - 5.0),
                pos2(x, frames.center().y + 5.0),
            ],
            Stroke::new(1.0, color::MUTED.gamma_multiply(0.7)),
        );
    }

    // Scrubbing: click or drag on the ruler or the frames row. The wheel
    // zooms, Shift and the wheel (or a sideways scroll) pans.
    let scrub = ui.interact(
        ruler.union(frames),
        Id::unique("timeline scrub"),
        Sense::click_and_drag(),
    );
    if (scrub.clicked() || scrub.dragged())
        && let Some(p) = scrub.interact_pointer_pos()
    {
        let at = scale.t(p.x).clamp(0.0, length);
        if (at - t.time).abs() > 0.25 {
            ops.push(TimelapseOp::SeekTime(at));
        }
    }
    let over = ui.rect_contains_pointer(area);
    if over {
        // Wheel notches (a line each) or trackpad points, as a distance
        // in points; Shift turns the wheel sideways.
        let (sideways, up, pointer) = ui.input(|i| {
            let mut side = 0.0;
            let mut up = 0.0;
            for e in &i.events {
                if let egui::Event::MouseWheel {
                    unit,
                    delta,
                    modifiers,
                    ..
                } = e
                {
                    let k = match unit {
                        egui::MouseWheelUnit::Point => 1.0,
                        _ => WHEEL_LINE,
                    };
                    if modifiers.shift {
                        side += (delta.x + delta.y) * k;
                    } else {
                        side += delta.x * k;
                        up += delta.y * k;
                    }
                }
            }
            (side, up, i.pointer.hover_pos())
        });
        if sideways != 0.0 {
            let by = -f64::from(sideways) / f64::from(scale.width) * (span.1 - span.0);
            view.span = Some(panned(span, by, length));
        } else if up != 0.0 {
            let at = pointer.map_or((span.0 + span.1) * 0.5, |p| scale.t(p.x));
            let factor = (-f64::from(up) * 0.004).exp();
            let s = zoomed(span, at, factor, length);
            view.span = (s != (0.0, length)).then_some(s);
        }
    }

    // The keys.
    for (k, (track, keys, c)) in [
        (TrackKind::Camera, &t.camera, color::ACCENT),
        (TrackKind::Sun, &t.sun, color::KEY_SUN),
    ]
    .into_iter()
    .enumerate()
    {
        let r = row(k + 1);
        for &(at, ease) in keys {
            let id = Id::unique(("timeline key", k, at.to_bits()));
            let hit = Rect::from_center_size(
                pos2(scale.x(at), r.center().y),
                vec2(size::TIMELINE_KEY * 3.0, size::TIMELINE_ROW),
            );
            if !area.intersects(hit) {
                continue;
            }
            let resp = ui
                .interact(hit, id, Sense::click_and_drag())
                .on_hover_text(format!("Step {}: {}", at as i64, ease_name(ease)));
            if resp.drag_started() {
                view.dragging = Some((track, at, at));
            }
            if resp.dragged()
                && let Some(p) = resp.interact_pointer_pos()
                && let Some((tr, from, to)) = &mut view.dragging
                && *tr == track
                && *from == at
            {
                *to = scale.t(p.x).round().clamp(0.0, length);
            }
            // Drawn where it is being dragged to; moved when let go.
            let x = match view.dragging {
                Some((tr, from, to)) if tr == track && from == at => scale.x(to),
                _ => scale.x(at),
            };
            if resp.drag_stopped()
                && let Some((tr, from, to)) = view.dragging.take()
                && tr == track
                && to != from
            {
                ops.push(TimelapseOp::MoveKey { track, from, to });
            }
            if resp.clicked() {
                ops.push(TimelapseOp::SeekTime(at));
            }
            resp.context_menu(|ui| {
                for e in [Ease::Linear, Ease::Smooth, Ease::Hold] {
                    if ui
                        .add(SoftButton::new(ease_name(e)).small().selected(e == ease))
                        .clicked()
                    {
                        ops.push(TimelapseOp::KeyEase { track, at, ease: e });
                        ui.close();
                    }
                }
                if ui.add(SoftButton::new("Delete Key").small()).clicked() {
                    ops.push(TimelapseOp::DeleteKey { track, at });
                    ui.close();
                }
            });
            let lit = resp.hovered() || resp.dragged();
            key_shape(
                &painter,
                pos2(x, r.center().y),
                ease,
                if lit { color::INK_BRIGHT } else { c },
            );
        }
    }

    // The playhead, over everything in the well.
    let x = scale.x(t.time);
    if x >= area.left() && x <= area.right() {
        painter.line_segment(
            [pos2(x, ruler.top()), pos2(x, area.bottom())],
            Stroke::new(1.5, color::WARN),
        );
        let s = size::TIMELINE_KEY;
        painter.add(Shape::convex_polygon(
            vec![
                pos2(x - s, ruler.top() + 2.0),
                pos2(x + s, ruler.top() + 2.0),
                pos2(x + s, ruler.top() + 2.0 + s),
                pos2(x, ruler.top() + 2.0 + 2.0 * s),
                pos2(x - s, ruler.top() + 2.0 + s),
            ],
            color::WARN,
            Stroke::NONE,
        ));
    }
}

fn ease_name(e: Ease) -> &'static str {
    match e {
        Ease::Linear => "Linear",
        Ease::Smooth => "Ease In and Out",
        Ease::Hold => "Hold",
    }
}

/// A key, shaped by its ease: diamond (linear), circle (smooth), square
/// (hold).
fn key_shape(p: &egui::Painter, at: Pos2, ease: Ease, c: egui::Color32) {
    let s = size::TIMELINE_KEY;
    let edge = Stroke::new(1.0, color::SHADOW_DARK);
    match ease {
        Ease::Linear => {
            p.add(Shape::convex_polygon(
                vec![
                    at + vec2(0.0, -s - 1.0),
                    at + vec2(s + 1.0, 0.0),
                    at + vec2(0.0, s + 1.0),
                    at + vec2(-s - 1.0, 0.0),
                ],
                c,
                edge,
            ));
        }
        Ease::Smooth => {
            p.circle(at, s, c, edge);
        }
        Ease::Hold => {
            p.rect(
                Rect::from_center_size(at, vec2(2.0 * s - 1.0, 2.0 * s - 1.0)),
                1.0,
                c,
                edge,
                egui::StrokeKind::Inside,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ruler_numbers_are_round_and_far_enough_apart() {
        assert_eq!(tick_step(10.0, 640.0, 64.0), 1.0);
        assert_eq!(tick_step(100.0, 640.0, 64.0), 10.0);
        assert_eq!(tick_step(300.0, 640.0, 64.0), 50.0);
        assert_eq!(tick_step(12_000.0, 800.0, 64.0), 1000.0);
    }

    #[test]
    fn steps_and_pixels_map_both_ways() {
        let s = Scale {
            left: 100.0,
            width: 500.0,
            from: 20.0,
            to: 70.0,
        };
        assert_eq!(s.x(20.0), 100.0);
        assert_eq!(s.x(70.0), 600.0);
        assert!((s.t(s.x(43.0)) - 43.0).abs() < 1e-4);
    }

    #[test]
    fn zoom_and_pan_stay_within_the_recording() {
        // In about the middle: the step under the pointer stays put.
        let z = zoomed((0.0, 100.0), 50.0, 0.5, 100.0);
        assert_eq!(z, (25.0, 75.0));
        // Out past the whole: all of it.
        assert_eq!(zoomed((25.0, 75.0), 50.0, 10.0, 100.0), (0.0, 100.0));
        // Never narrower than a few steps.
        let tight = zoomed((0.0, 5.0), 2.0, 0.01, 100.0);
        assert!((tight.1 - tight.0 - MIN_SPAN).abs() < 1e-9);
        assert_eq!(panned((10.0, 30.0), -50.0, 100.0), (0.0, 20.0));
        assert_eq!(panned((10.0, 30.0), 500.0, 100.0), (80.0, 100.0));
    }
}
