//! The animation timeline along the bottom of the window (brief 60; the
//! owner asked for it "as a bottom panel, as is traditional", After
//! Effects style).
//!
//! It shows while a timelapse plays back: a ruler in steps with the
//! playhead, and either a row of keys for each track (the camera and the
//! sun) or, with Graph on, the graph editor: the track's values as curves.
//!
//! - Click or drag on the ruler to scrub. Dragging the playhead or keys
//!   near or past an edge scrolls the timeline that way.
//! - Click a key to select it, Shift-click to add or take it away, drag a
//!   box over empty space to select the keys in it. Drag a selected key to
//!   move every selected key.
//! - Right-click a key for its ease (for every selected key), Delete,
//!   Copy and Paste. Delete or Backspace, Ctrl+C, Ctrl+V (at the playhead)
//!   and Ctrl+A work while the timeline has the focus.
//! - Double-click a key (or right-click, Edit Values…) to type its step
//!   and values; hours read as 19:30 or 19.5.
//! - The + beside a track sets a key at the playhead.
//! - The wheel zooms about the pointer, Shift and the wheel pans, Fit shows
//!   it all.
//!
//! In the graph editor each value of the track (Eye X ... Target Z, or the
//! hour and day) is a curve, the visible ones fitted to the height. Drag a
//! key's point up or down to change that value, sideways to move it in
//! time. A selected key shows handles on the curve leaving it and coming
//! into it: dragging them shapes how it eases to the next key (a custom
//! ease, shared by all the track's values). The legend's names show or hide
//! each curve.
//!
//! A key's shape says its ease, as in After Effects: a diamond moves
//! evenly, a circle eases in and out, a square holds, an hourglass is a
//! custom ease from the graph editor.

use egui::{
    Align2, Area, Color32, Context, Id, Order, Pos2, Rect, Sense, Shape, Stroke, pos2, vec2,
};
use prism_doc::timeline::{Ease, Timeline};
use prism_tools::session::{
    TimelapseOp, TimelapsePanel, TrackKind, camera_channel, channels, keys_shift, sun_channel,
};
use prism_ui::emboss;
use prism_ui::theme::{self, color, radius, size};
use prism_ui::widgets::SoftButton;

use super::Chrome;
use super::panels::PanelOp;
use crate::actions::keymap::KeyPress;

/// A key on the timeline: its track and time.
type KeyRef = (TrackKind, f64);

/// The timeline's own state: what part of it shows, what is selected, and
/// what is being dragged.
#[derive(Clone, Debug)]
pub struct View {
    /// The steps shown, first to last (None: all of it).
    span: Option<(f64, f64)>,
    selected: Vec<KeyRef>,
    drag: Option<Drag>,
    /// The graph editor, showing this track (None: the rows of keys).
    graph: Option<TrackKind>,
    /// Curves hidden in the graph editor.
    hidden: Vec<(TrackKind, usize)>,
    /// The timeline was clicked last (it takes Delete, Ctrl+C...).
    focused: bool,
    /// A key's values being typed in.
    edit: Option<KeyEdit>,
    /// Where the graph editor drew its handles and points (for tests).
    #[cfg(test)]
    spots: Vec<(&'static str, usize, f64, Pos2)>,
}

impl Default for View {
    fn default() -> Self {
        View {
            span: None,
            selected: Vec::new(),
            drag: None,
            graph: None,
            // The day of the year is on another scale from the hour: shown
            // when asked for.
            hidden: vec![(TrackKind::Sun, 1)],
            focused: false,
            edit: None,
            #[cfg(test)]
            spots: Vec::new(),
        }
    }
}

#[derive(Clone, Debug)]
enum Drag {
    /// The selected keys, moved along by `by` steps.
    Keys { grab: f64, by: f64 },
    /// A box being drawn to select keys (`add`: Shift held).
    Box { from: Pos2, to: Pos2, add: bool },
    /// A key's point in the graph editor: its value, and the selected keys
    /// moved along by `by`.
    Point {
        track: TrackKind,
        at: f64,
        channel: usize,
        grab: f64,
        value: f64,
        by: f64,
    },
    /// A handle in the graph editor: the ease of the key at `from`.
    Handle {
        track: TrackKind,
        from: f64,
        ease: Ease,
    },
}

/// A key's step and values as typed: `texts[0]` is the step, then one per
/// channel.
#[derive(Clone, Debug)]
struct KeyEdit {
    track: TrackKind,
    at: f64,
    texts: Vec<String>,
    /// Where it opens (its bottom left corner).
    pos: Pos2,
    /// Opened this frame (the click that opened it does not close it).
    fresh: bool,
    /// The texts that did not read as numbers.
    bad: Vec<usize>,
}

/// The fewest steps the timeline zooms in to.
const MIN_SPAN: f64 = 2.0;

/// How far in from the track area's edges a drag starts to scroll it.
const EDGE: f32 = 16.0;

/// Points a wheel notch counts as.
const WHEEL_LINE: f32 = 40.0;

/// The colours of a track's curves, by channel.
const CURVES: [Color32; 6] = [
    Color32::from_rgb(0xff, 0x6b, 0x6b),
    Color32::from_rgb(0x6b, 0xe0, 0x7a),
    Color32::from_rgb(0x5a, 0x9b, 0xff),
    Color32::from_rgb(0xff, 0xa8, 0x5a),
    Color32::from_rgb(0x9b, 0xe8, 0xd8),
    Color32::from_rgb(0xc8, 0x8b, 0xff),
];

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

/// Maps values to y up the graph.
#[derive(Clone, Copy, Debug)]
struct Values {
    top: f32,
    height: f32,
    lo: f64,
    hi: f64,
}

impl Values {
    fn y(&self, v: f64) -> f32 {
        let k = (v - self.lo) / (self.hi - self.lo).max(1e-12);
        self.top + self.height - k as f32 * self.height
    }

    fn v(&self, y: f32) -> f64 {
        let k = f64::from((self.top + self.height - y) / self.height.max(1.0));
        self.lo + k * (self.hi - self.lo)
    }
}

/// A round step at least `least` long: 1, 2 or 5 times a power of ten.
fn nice_step(least: f64) -> f64 {
    if !(least.is_finite() && least > 0.0) {
        return 1.0;
    }
    let mut step = 10f64.powf(least.log10().floor());
    loop {
        for m in [1.0, 2.0, 5.0] {
            if step * m >= least {
                return step * m;
            }
        }
        step *= 10.0;
    }
}

/// The steps between ruler numbers: a round number of whole steps leaving
/// at least `gap` pixels between numbers.
fn tick_step(span: f64, width: f32, gap: f32) -> f64 {
    nice_step(span / f64::from(width.max(1.0)) * f64::from(gap)).max(1.0)
}

/// The span shown after zooming by `factor` (below 1 zooms in) about step
/// `at`, kept within the recording and at least [`MIN_SPAN`] steps wide.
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

/// A track's keys: time and ease.
/// The span scrolled while a drag holds the pointer at `x`, near or past
/// the track area's edge, for `dt` seconds: faster the further past.
/// None when the pointer is clear of the edges or nothing is hidden.
fn edge_scroll(
    span: (f64, f64),
    length: f64,
    x: f32,
    scale: &Scale,
    dt: f32,
) -> Option<(f64, f64)> {
    let (lo, hi) = (scale.left + EDGE, scale.left + scale.width - EDGE);
    let over = if x < lo {
        x - lo
    } else if x > hi {
        x - hi
    } else {
        return None;
    };
    // Two spans a second at 80 px past the edge zone, never stopped dead.
    let k = f64::from((over / 80.0).clamp(-1.0, 1.0));
    let k = k.signum() * k.abs().max(0.1);
    let moved = panned(span, k * 2.0 * (span.1 - span.0) * f64::from(dt), length);
    (moved != span).then_some(moved)
}

/// An hour as typed: "19:30" or "19.5".
fn read_hours(s: &str) -> Option<f64> {
    let s = s.trim();
    match s.split_once(':') {
        Some((h, m)) => {
            let h: f64 = h.trim().parse().ok()?;
            let m: f64 = m.trim().parse().ok()?;
            (h >= 0.0 && (0.0..60.0).contains(&m)).then_some(h + m / 60.0)
        }
        None => s.parse().ok().filter(|v: &f64| v.is_finite()),
    }
}

/// An hour shown as h:mm.
fn show_hours(h: f64) -> String {
    let m = (h * 60.0).round() as i64;
    format!("{}:{:02}", m / 60, m % 60)
}

/// The key editor for `key`, filled with its values.
fn open_edit(tl: &Timeline, key: KeyRef, pos: Pos2) -> KeyEdit {
    let (track, at) = key;
    let mut texts = vec![format!("{}", at as i64)];
    for c in 0..channels(track).len() {
        let v = value_at(tl, track, c, at).unwrap_or(0.0);
        texts.push(match (track, c) {
            (TrackKind::Sun, 0) => show_hours(v),
            (TrackKind::Sun, _) => format!("{}", v.round() as i64),
            _ => fmt_value(v),
        });
    }
    KeyEdit {
        track,
        at,
        texts,
        pos,
        fresh: true,
        bad: Vec::new(),
    }
}

/// The ops that set a key to the values typed in `e`; or the texts that
/// do not read as numbers.
fn edit_ops(tl: &Timeline, e: &KeyEdit, length: f64) -> Result<Vec<TimelapseOp>, Vec<usize>> {
    let read = |i: usize| -> Option<f64> {
        let s = e.texts[i].trim();
        if e.track == TrackKind::Sun && i == 1 {
            read_hours(s)
        } else {
            s.parse::<f64>().ok().filter(|v| v.is_finite())
        }
    };
    let bad: Vec<usize> = (0..e.texts.len()).filter(|&i| read(i).is_none()).collect();
    if !bad.is_empty() {
        return Err(bad);
    }
    let mut ops = Vec::new();
    for c in 0..e.texts.len() - 1 {
        let value = read(c + 1).unwrap_or_default();
        let now = value_at(tl, e.track, c, e.at).unwrap_or(f64::NAN);
        if (value - now).abs() > 1e-9 || now.is_nan() {
            ops.push(TimelapseOp::SetKeyValue {
                track: e.track,
                at: e.at,
                channel: c,
                value,
            });
        }
    }
    let step = read(0).unwrap_or(e.at).round().clamp(0.0, length);
    if step != e.at {
        ops.push(TimelapseOp::MoveKeys {
            keys: vec![(e.track, e.at)],
            by: step - e.at,
        });
    }
    Ok(ops)
}

fn keys_of(t: &TimelapsePanel, track: TrackKind) -> &[(f64, Ease)] {
    match track {
        TrackKind::Camera => &t.camera,
        TrackKind::Sun => &t.sun,
    }
}

/// Every key on every track.
fn all_keys(t: &TimelapsePanel) -> Vec<KeyRef> {
    [TrackKind::Camera, TrackKind::Sun]
        .into_iter()
        .flat_map(|tr| keys_of(t, tr).iter().map(move |k| (tr, k.0)))
        .collect()
}

/// Value `channel` of `track` at time `at`.
fn value_at(tl: &Timeline, track: TrackKind, channel: usize, at: f64) -> Option<f64> {
    match track {
        TrackKind::Camera => tl.camera.at(at).map(|k| camera_channel(&k, channel)),
        TrackKind::Sun => tl.sun.at(at).map(|k| sun_channel(&k, channel)),
    }
}

/// Each key of `track`: its time, ease and the value of `channel`.
fn key_values(tl: &Timeline, track: TrackKind, channel: usize) -> Vec<(f64, Ease, f64)> {
    match track {
        TrackKind::Camera => tl
            .camera
            .keys()
            .iter()
            .map(|k| (k.at, k.ease, camera_channel(&k.value, channel)))
            .collect(),
        TrackKind::Sun => tl
            .sun
            .keys()
            .iter()
            .map(|k| (k.at, k.ease, sun_channel(&k.value, channel)))
            .collect(),
    }
}

/// `tl` with a value of one key changed (the graph editor's drag, shown
/// before it is let go).
fn with_value(tl: &mut Timeline, track: TrackKind, at: f64, channel: usize, value: f64) {
    match track {
        TrackKind::Camera => {
            if let Some(k) = tl.camera.keys().iter().find(|k| k.at == at) {
                let (mut v, e) = (k.value, k.ease);
                if channel < 3 {
                    v.eye[channel] = value;
                } else if channel < 6 {
                    v.target[channel - 3] = value;
                }
                tl.camera.set(at, v, e);
            }
        }
        TrackKind::Sun => {
            if let Some(k) = tl.sun.keys().iter().find(|k| k.at == at) {
                let (mut v, e) = (k.value, k.ease);
                match channel {
                    0 => v.hours = value.clamp(0.0, 24.0),
                    _ => v.day = value.round().clamp(1.0, 365.0),
                }
                tl.sun.set(at, v, e);
            }
        }
    }
}

/// `tl` with a key's ease changed (a handle's drag, shown live).
fn with_ease(tl: &mut Timeline, track: TrackKind, at: f64, ease: Ease) {
    match track {
        TrackKind::Camera => tl.camera.set_ease(at, ease),
        TrackKind::Sun => tl.sun.set_ease(at, ease),
    };
}

/// Where the timeline goes: under the viewport, above the status bar.
pub(super) fn shown(chrome: &Chrome) -> bool {
    chrome.panel_data.timelapse.open
}

/// Its height: taller with the graph editor.
pub(super) fn height(chrome: &Chrome) -> f32 {
    if chrome.timeline.graph.is_some() {
        size::TIMELINE_GRAPH_HEIGHT
    } else {
        size::TIMELINE_HEIGHT
    }
}

/// A key pressed while the timeline has the focus: Delete or Backspace,
/// Ctrl+C, Ctrl+V and Ctrl+A act on its keys. Returns whether it used it.
pub(super) fn key(chrome: &mut Chrome, press: &KeyPress) -> bool {
    if !shown(chrome) || !chrome.timeline.focused {
        return false;
    }
    let t = &chrome.panel_data.timelapse;
    let view = &mut chrome.timeline;
    let ctrl = press.ctrl || press.cmd;
    let op = match (press.code.as_str(), ctrl) {
        ("Delete" | "Backspace", false) if !view.selected.is_empty() => {
            Some(TimelapseOp::DeleteKeys {
                keys: std::mem::take(&mut view.selected),
            })
        }
        ("KeyC", true) if !view.selected.is_empty() => Some(TimelapseOp::CopyKeys {
            keys: view.selected.clone(),
        }),
        ("KeyV", true) if t.can_paste => Some(TimelapseOp::PasteKeys),
        ("KeyA", true) => {
            view.selected = all_keys(t);
            return true;
        }
        _ => None,
    };
    match op {
        Some(op) => {
            chrome.panel_ops.push(PanelOp::Timelapse(op));
            true
        }
        None => false,
    }
}

pub(super) fn show(chrome: &mut Chrome, ctx: &Context, rect: Rect) {
    let t = chrome.panel_data.timelapse.clone();
    let mut view = std::mem::take(&mut chrome.timeline);
    // Keys that are gone are no longer selected.
    let all = all_keys(&t);
    view.selected.retain(|k| all.contains(k));
    // The focus follows the last click: on the timeline or elsewhere.
    if let Some(p) = ctx.input(|i| {
        i.pointer
            .any_pressed()
            .then(|| i.pointer.interact_pos())
            .flatten()
    }) {
        view.focused = rect.contains(p);
    }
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
    // Keys moved together: the selection moves with them.
    for op in &ops {
        if let TimelapseOp::MoveKeys { keys, by } = op {
            let by = keys_shift(keys, *by, t.length);
            for k in view.selected.iter_mut() {
                if keys.contains(k) {
                    k.1 += by;
                }
            }
        }
    }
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
    #[cfg(test)]
    view.spots.clear();
    let length = t.length.max(1.0);
    let span = view
        .span
        .map(|(a, b)| (a.max(0.0), b.min(length)))
        .filter(|(a, b)| b > a)
        .unwrap_or((0.0, length));
    header(ui, rect, t, view, ops);

    let top = rect.top() + size::TIMELINE_ROW + size::MENU_PAD;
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
    let rows = Rect::from_min_max(pos2(area.left(), ruler.bottom()), area.max);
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
    // A tick for each frame along the ruler's foot (one per pixel at most).
    let mut last_px = f32::NEG_INFINITY;
    for &m in &t.marks {
        let x = scale.x(m);
        if x - last_px < 1.0 || x < area.left() || x > area.right() {
            continue;
        }
        last_px = x;
        painter.line_segment(
            [pos2(x, ruler.bottom() - 5.0), pos2(x, ruler.bottom() - 1.0)],
            Stroke::new(1.0, color::MUTED.gamma_multiply(0.7)),
        );
    }

    // Scrubbing: click or drag on the ruler.
    let scrub = ui.interact(ruler, Id::unique("timeline scrub"), Sense::click_and_drag());
    if (scrub.clicked() || scrub.dragged())
        && let Some(p) = scrub.interact_pointer_pos()
    {
        let x = p.x.clamp(scale.left, scale.left + scale.width);
        let at = scale.t(x).clamp(0.0, length);
        if (at - t.time).abs() > 0.25 {
            ops.push(TimelapseOp::SeekTime(at));
        }
    }
    zoom_and_pan(ui, area, scale, span, length, view);

    // Empty space: a box selects; a click clears the selection; a
    // right-click offers Paste and Select All. Made before the keys, so
    // they are on top of it.
    let back = ui.interact(rows, Id::unique("timeline back"), Sense::click_and_drag());
    let shift = ui.input(|i| i.modifiers.shift);
    // From where the button went down, not where the drag was noticed.
    if back.drag_started()
        && let Some(p) = ui
            .input(|i| i.pointer.press_origin())
            .or(back.interact_pointer_pos())
    {
        view.drag = Some(Drag::Box {
            from: p,
            to: p,
            add: shift,
        });
    }
    if back.clicked() && !shift {
        view.selected.clear();
    }
    back.context_menu(|ui| {
        if ui
            .add(SoftButton::new("Paste at Playhead").small())
            .clicked()
        {
            ops.push(TimelapseOp::PasteKeys);
            ui.close();
        }
        if ui.add(SoftButton::new("Select All").small()).clicked() {
            view.selected = all_keys(t);
            ui.close();
        }
    });

    // The box's picked keys, known once it is let go.
    let mut boxed: Vec<KeyRef> = Vec::new();
    match view.graph {
        None => rows_view(ui, &painter, labels, rows, scale, t, view, ops, &mut boxed),
        Some(track) => graph_view(
            ui, &painter, labels, rows, scale, t, track, view, ops, &mut boxed,
        ),
    }

    // The box: drawn while dragged; its keys selected when let go.
    if let Some(Drag::Box { from, to, add }) = &mut view.drag {
        if back.dragged()
            && let Some(p) = back.interact_pointer_pos()
        {
            *to = p;
        }
        let r = Rect::from_two_pos(*from, *to);
        painter.rect_filled(r, 0.0, color::BOX_WINDOW.gamma_multiply(color::BOX_FILL));
        painter.rect_stroke(
            r,
            0.0,
            Stroke::new(size::BOX_STROKE, color::BOX_WINDOW),
            egui::StrokeKind::Inside,
        );
        if back.drag_stopped() {
            let add = *add;
            if !add {
                view.selected.clear();
            }
            for k in boxed {
                if !view.selected.contains(&k) {
                    view.selected.push(k);
                }
            }
            view.drag = None;
        }
    }

    // Dragging the playhead, keys or points near or past an edge scrolls
    // the timeline that way.
    let dragging = scrub.dragged()
        || (matches!(view.drag, Some(Drag::Keys { .. } | Drag::Point { .. }))
            && ui.input(|i| i.pointer.primary_down()));
    if dragging
        && let Some(p) = ui.input(|i| i.pointer.latest_pos())
        && let Some(moved) = edge_scroll(
            span,
            length,
            p.x,
            &scale,
            ui.input(|i| i.stable_dt).min(0.1),
        )
    {
        view.span = Some(moved);
        ui.ctx().request_repaint();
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
    editor(ui.ctx(), t, view, ops);
}

/// The key editor: the step and each value of one key, typed in. Enter or
/// Apply sets them; Esc, Cancel or a click elsewhere leaves them.
fn editor(ctx: &Context, t: &TimelapsePanel, view: &mut View, ops: &mut Vec<TimelapseOp>) {
    let Some(mut e) = view.edit.take() else {
        return;
    };
    if !keys_of(t, e.track).iter().any(|k| k.0 == e.at) {
        return;
    }
    let names = channels(e.track);
    let mut done = false;
    let mut apply = false;
    let label_w = 64.0;
    let field_w = 84.0;
    let resp = Area::new(Id::unique("timeline key editor"))
        .order(Order::Foreground)
        .pivot(Align2::LEFT_BOTTOM)
        .fixed_pos(e.pos)
        .constrain(true)
        .show(ctx, |ui| {
            let bg = ui.painter().add(Shape::Noop);
            let inner = egui::Frame::new()
                .inner_margin(egui::Margin::same(size::MENU_PAD as i8 + 4))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                    ui.label(
                        egui::RichText::new(match e.track {
                            TrackKind::Camera => "Camera key",
                            TrackKind::Sun => "Sun key",
                        })
                        .font(theme::small())
                        .color(color::INK_BRIGHT),
                    );
                    let mut row = |ui: &mut egui::Ui, i: usize, name: &str, e: &mut KeyEdit| {
                        ui.add_sized(
                            vec2(label_w, size::FIELD_HEIGHT),
                            egui::Label::new(egui::RichText::new(name).font(theme::small()).color(
                                if e.bad.contains(&i) {
                                    color::WARN
                                } else {
                                    color::MUTED
                                },
                            )),
                        );
                        let f = prism_ui::widgets::field(ui, &mut e.texts[i], "", field_w);
                        if e.fresh && i == 1 {
                            f.request_focus();
                        }
                        if f.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                            apply = true;
                        }
                    };
                    ui.horizontal(|ui| row(ui, 0, "Step", &mut e));
                    match e.track {
                        TrackKind::Camera => {
                            for k in 0..3 {
                                ui.horizontal(|ui| {
                                    row(ui, k + 1, names[k], &mut e);
                                    row(ui, k + 4, names[k + 3], &mut e);
                                });
                            }
                        }
                        TrackKind::Sun => {
                            ui.horizontal(|ui| {
                                row(ui, 1, names[0], &mut e);
                                row(ui, 2, names[1], &mut e);
                            });
                        }
                    }
                    ui.horizontal(|ui| {
                        if ui.add(SoftButton::new("Apply").small()).clicked() {
                            apply = true;
                        }
                        if ui.add(SoftButton::new("Cancel").small()).clicked() {
                            done = true;
                        }
                    });
                });
            let mut shapes = Vec::new();
            prism_ui::widgets::menu::card(&mut shapes, inner.response.rect);
            ui.painter().set(bg, Shape::Vec(shapes));
        });
    let rect = resp.response.rect;
    let (esc, clicked_away) = ctx.input(|i| {
        (
            i.key_pressed(egui::Key::Escape),
            i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !rect.contains(p)),
        )
    });
    if apply {
        match edit_ops(&t.timeline, &e, t.length.max(1.0)) {
            Ok(more) => {
                ops.extend(more);
                done = true;
            }
            Err(bad) => e.bad = bad,
        }
    }
    if esc || (clicked_away && !e.fresh) {
        done = true;
    }
    e.fresh = false;
    if !done {
        view.edit = Some(e);
    }
}

/// The header: Play, where it is, Graph, Fit and Done.
fn header(
    ui: &mut egui::Ui,
    rect: Rect,
    t: &TimelapsePanel,
    view: &mut View,
    ops: &mut Vec<TimelapseOp>,
) {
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
            if ui
                .add(
                    SoftButton::new("Graph")
                        .small()
                        .selected(view.graph.is_some()),
                )
                .on_hover_text(
                    "The graph editor: each value as a curve, with handles to shape the eases",
                )
                .clicked()
            {
                view.graph = match view.graph {
                    Some(_) => None,
                    // The selected key's track, else one with keys.
                    None => Some(
                        view.selected
                            .first()
                            .map(|k| k.0)
                            .or_else(|| (!t.camera.is_empty()).then_some(TrackKind::Camera))
                            .or_else(|| (!t.sun.is_empty()).then_some(TrackKind::Sun))
                            .unwrap_or(TrackKind::Camera),
                    ),
                };
                view.drag = None;
            }
        });
    });
}

/// The wheel zooms about the pointer; Shift and the wheel, or a sideways
/// scroll, pans.
fn zoom_and_pan(
    ui: &egui::Ui,
    area: Rect,
    scale: Scale,
    span: (f64, f64),
    length: f64,
    view: &mut View,
) {
    if !ui.rect_contains_pointer(area) {
        return;
    }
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

/// The + beside a track: a key at the playhead.
fn plus(
    ui: &mut egui::Ui,
    at: Pos2,
    track: TrackKind,
    t: &TimelapsePanel,
    ops: &mut Vec<TimelapseOp>,
) {
    let r = Rect::from_center_size(at, vec2(20.0, 20.0));
    let tip = match track {
        TrackKind::Camera => "A camera key here, from the view now",
        TrackKind::Sun => "A sun key here, at the hour the sun has now",
    };
    let resp = ui
        .interact(
            r,
            Id::unique(("timeline plus", track as u8)),
            Sense::click(),
        )
        .on_hover_text(tip);
    let c = if resp.hovered() {
        color::INK_BRIGHT
    } else {
        color::MUTED
    };
    ui.painter()
        .text(r.center(), Align2::CENTER_CENTER, "+", theme::body(), c);
    if resp.clicked() {
        ops.push(match track {
            TrackKind::Camera => TimelapseOp::CameraKey,
            TrackKind::Sun => TimelapseOp::SunKey(t.sun_hours.unwrap_or(12.0)),
        });
    }
}

/// A key's own handling, the same in both views: selection on click, the
/// start of a move on drag, its menu on right-click. Returns whether it is
/// selected.
fn key_response(
    resp: &egui::Response,
    key: KeyRef,
    ease: Ease,
    t: &TimelapsePanel,
    view: &mut View,
    ops: &mut Vec<TimelapseOp>,
) -> bool {
    let shift = resp.ctx.input(|i| i.modifiers.shift);
    if resp.clicked() {
        if shift {
            match view.selected.iter().position(|k| *k == key) {
                Some(i) => {
                    view.selected.remove(i);
                }
                None => view.selected.push(key),
            }
        } else {
            view.selected = vec![key];
        }
    }
    if resp.drag_started() && !view.selected.contains(&key) {
        if shift {
            view.selected.push(key);
        } else {
            view.selected = vec![key];
        }
    }
    if resp.double_clicked() {
        view.selected = vec![key];
        view.edit = Some(open_edit(&t.timeline, key, resp.rect.center_top()));
    }
    resp.context_menu(|ui| {
        if !view.selected.contains(&key) {
            view.selected = vec![key];
        }
        let keys = view.selected.clone();
        if ui.add(SoftButton::new("Edit Values…").small()).clicked() {
            view.edit = Some(open_edit(&t.timeline, key, resp.rect.center_top()));
            ui.close();
        }
        for e in [Ease::Linear, Ease::Smooth, Ease::Hold] {
            if ui
                .add(SoftButton::new(ease_name(e)).small().selected(e == ease))
                .clicked()
            {
                ops.push(TimelapseOp::KeysEase {
                    keys: keys.clone(),
                    ease: e,
                });
                ui.close();
            }
        }
        if matches!(ease, Ease::Custom { .. }) {
            ui.add_enabled(
                false,
                SoftButton::new("Custom (graph)").small().selected(true),
            );
        }
        ui.separator();
        if ui.add(SoftButton::new("Copy").small()).clicked() {
            ops.push(TimelapseOp::CopyKeys { keys: keys.clone() });
            ui.close();
        }
        if t.can_paste
            && ui
                .add(SoftButton::new("Paste at Playhead").small())
                .clicked()
        {
            ops.push(TimelapseOp::PasteKeys);
            ui.close();
        }
        let label = if keys.len() > 1 {
            "Delete Keys"
        } else {
            "Delete Key"
        };
        if ui.add(SoftButton::new(label).small()).clicked() {
            ops.push(TimelapseOp::DeleteKeys { keys });
            view.selected.clear();
            ui.close();
        }
    });
    view.selected.contains(&key)
}

/// The rows of keys: one per track.
#[allow(clippy::too_many_arguments)]
fn rows_view(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    labels: Rect,
    rows: Rect,
    scale: Scale,
    t: &TimelapsePanel,
    view: &mut View,
    ops: &mut Vec<TimelapseOp>,
    boxed: &mut Vec<KeyRef>,
) {
    let length = t.length.max(1.0);
    let tracks = [
        (TrackKind::Camera, "Camera", color::ACCENT),
        (TrackKind::Sun, "Sun", color::KEY_SUN),
    ];
    let row = |k: usize| {
        Rect::from_min_size(
            pos2(
                rows.left(),
                rows.top() + 4.0 + k as f32 * size::TIMELINE_ROW,
            ),
            vec2(rows.width(), size::TIMELINE_ROW),
        )
    };
    let the_box = match &view.drag {
        Some(Drag::Box { from, to, .. }) => Some(Rect::from_two_pos(*from, *to)),
        _ => None,
    };
    for (k, (track, name, c)) in tracks.into_iter().enumerate() {
        let r = row(k);
        ui.painter().text(
            pos2(labels.left() + 4.0, r.center().y),
            Align2::LEFT_CENTER,
            name,
            theme::small(),
            color::INK,
        );
        plus(ui, pos2(labels.right() - 18.0, r.center().y), track, t, ops);
        if k > 0 {
            painter.line_segment(
                [r.left_top(), r.right_top()],
                Stroke::new(1.0, color::SEPARATOR.gamma_multiply(2.0)),
            );
        }
        for &(at, ease) in keys_of(t, track) {
            let key = (track, at);
            let mut x = scale.x(at);
            let id = Id::unique(("timeline key", track as u8, at.to_bits()));
            let hit = Rect::from_center_size(
                pos2(x, r.center().y),
                vec2(size::TIMELINE_KEY * 3.0, size::TIMELINE_ROW),
            );
            if the_box.is_some_and(|b| b.contains(hit.center())) {
                boxed.push(key);
            }
            if !rows.intersects(hit) {
                continue;
            }
            let resp = ui
                .interact(hit, id, Sense::click_and_drag())
                .on_hover_text(format!("Step {}: {}", at as i64, ease_name(ease)));
            let selected = key_response(&resp, key, ease, t, view, ops);
            if resp.drag_started() {
                view.drag = Some(Drag::Keys { grab: at, by: 0.0 });
            }
            if resp.dragged()
                && let Some(p) = resp.interact_pointer_pos()
                && let Some(Drag::Keys { grab, by }) = &mut view.drag
            {
                *by = (scale.t(p.x).clamp(0.0, length) - *grab).round();
            }
            if let Some(Drag::Keys { by, .. }) = &view.drag
                && selected
            {
                let by = keys_shift(&view.selected, *by, length);
                x = scale.x(at + by);
            }
            if resp.drag_stopped()
                && let Some(Drag::Keys { by, .. }) = view.drag.take()
                && by != 0.0
            {
                ops.push(TimelapseOp::MoveKeys {
                    keys: view.selected.clone(),
                    by,
                });
            }
            let lit = resp.hovered() || resp.dragged();
            key_shape(painter, pos2(x, r.center().y), ease, c, selected, lit);
        }
    }
}

/// The graph editor for `track`.
#[allow(clippy::too_many_arguments)]
fn graph_view(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    labels: Rect,
    rows: Rect,
    scale: Scale,
    t: &TimelapsePanel,
    track: TrackKind,
    view: &mut View,
    ops: &mut Vec<TimelapseOp>,
    boxed: &mut Vec<KeyRef>,
) {
    let length = t.length.max(1.0);
    // The labels: the two tracks to choose from, and the chosen one's
    // curves, each shown or hidden with a click.
    let mut y = labels.top() + 4.0;
    for (tr, name) in [(TrackKind::Camera, "Camera"), (TrackKind::Sun, "Sun")] {
        let r = Rect::from_min_size(pos2(labels.left(), y), vec2(labels.width() - 28.0, 22.0));
        let chosen = tr == track;
        let resp = ui.interact(r, Id::unique(("graph track", tr as u8)), Sense::click());
        ui.painter().text(
            pos2(r.left() + 4.0, r.center().y),
            Align2::LEFT_CENTER,
            name,
            theme::small(),
            if chosen {
                color::INK_BRIGHT
            } else {
                color::MUTED
            },
        );
        if resp.clicked() && !chosen {
            view.graph = Some(tr);
            view.drag = None;
        }
        plus(ui, pos2(labels.right() - 18.0, r.center().y), tr, t, ops);
        y += 22.0;
        if chosen {
            for (c, cname) in channels(tr).iter().enumerate() {
                let r = Rect::from_min_size(
                    pos2(labels.left() + 10.0, y),
                    vec2(labels.width() - 14.0, 17.0),
                );
                let shown = !view.hidden.contains(&(tr, c));
                let resp = ui
                    .interact(
                        r,
                        Id::unique(("graph channel", tr as u8, c)),
                        Sense::click(),
                    )
                    .on_hover_text("Show or hide this curve");
                let dot = if shown {
                    CURVES[c]
                } else {
                    color::MUTED.gamma_multiply(0.5)
                };
                ui.painter()
                    .circle_filled(pos2(r.left() + 4.0, r.center().y), 3.5, dot);
                ui.painter().text(
                    pos2(r.left() + 13.0, r.center().y),
                    Align2::LEFT_CENTER,
                    *cname,
                    theme::small(),
                    if shown { color::INK } else { color::MUTED },
                );
                if resp.clicked() {
                    if shown {
                        view.hidden.push((tr, c));
                    } else {
                        view.hidden.retain(|h| *h != (tr, c));
                    }
                }
                y += 17.0;
            }
        }
    }

    let shown: Vec<usize> = (0..channels(track).len())
        .filter(|c| !view.hidden.contains(&(track, *c)))
        .collect();
    let keys = keys_of(t, track);
    if keys.is_empty() || shown.is_empty() {
        painter.text(
            rows.center(),
            Align2::CENTER_CENTER,
            if keys.is_empty() {
                "No keys on this track yet: the + adds one at the playhead"
            } else {
                "Every curve is hidden: click a name on the left to show it"
            },
            theme::small(),
            color::MUTED,
        );
        return;
    }

    // The timeline as it is shown: with the drag in progress applied.
    let mut tl = t.timeline.clone();
    match &view.drag {
        Some(Drag::Point {
            track: tr,
            at,
            channel,
            value,
            ..
        }) if *tr == track => with_value(&mut tl, track, *at, *channel, *value),
        Some(Drag::Handle {
            track: tr,
            from,
            ease,
        }) if *tr == track => with_ease(&mut tl, track, *from, *ease),
        _ => {}
    }
    // The selected keys' shift while a point is dragged.
    let moving = match &view.drag {
        Some(Drag::Point { by, .. }) => keys_shift(&view.selected, *by, length),
        _ => 0.0,
    };

    // The values shown: every visible curve over the span, fitted.
    let samples = (scale.width / 2.0).max(8.0) as usize;
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    let mut curves: Vec<(usize, Vec<(f32, f64)>)> = Vec::new();
    for &c in &shown {
        let mut pts = Vec::with_capacity(samples + 1);
        for k in 0..=samples {
            let x = scale.left + scale.width * k as f32 / samples as f32;
            if let Some(v) = value_at(&tl, track, c, scale.t(x)) {
                lo = lo.min(v);
                hi = hi.max(v);
                pts.push((x, v));
            }
        }
        for (_, _, v) in key_values(&tl, track, c) {
            lo = lo.min(v);
            hi = hi.max(v);
        }
        curves.push((c, pts));
    }
    if !(lo.is_finite() && hi.is_finite()) {
        return;
    }
    if hi - lo < 1e-9 {
        lo -= 1.0;
        hi += 1.0;
    }
    let margin = (hi - lo) * 0.12;
    let vals = Values {
        top: rows.top() + 8.0,
        height: rows.height() - 16.0,
        lo: lo - margin,
        hi: hi + margin,
    };

    // Value lines with their numbers.
    let step = nice_step((vals.hi - vals.lo) / f64::from(vals.height.max(1.0)) * 26.0);
    let mut v = (vals.lo / step).ceil() * step;
    while v <= vals.hi {
        let y = vals.y(v);
        painter.line_segment(
            [pos2(rows.left(), y), pos2(rows.right(), y)],
            Stroke::new(1.0, color::SEPARATOR.gamma_multiply(1.5)),
        );
        let text = if step >= 1.0 {
            format!("{v:.0}")
        } else {
            let places = (-step.log10()).ceil().max(0.0) as usize;
            format!("{v:.places$}")
        };
        painter.text(
            pos2(rows.left() + 4.0, y - 1.0),
            Align2::LEFT_BOTTOM,
            text,
            theme::mono(),
            color::MUTED,
        );
        v += step;
    }

    // The curves.
    for (c, pts) in &curves {
        let line: Vec<Pos2> = pts.iter().map(|(x, v)| pos2(*x, vals.y(*v))).collect();
        painter.add(Shape::line(line, Stroke::new(1.5, CURVES[*c])));
    }

    let the_box = match &view.drag {
        Some(Drag::Box { from, to, .. }) => Some(Rect::from_two_pos(*from, *to)),
        _ => None,
    };

    // Handles of the selected keys: on the curve leaving each (its own
    // ease) and coming into it (the key before's ease).
    let handle_drag_done = handles(ui, painter, scale, vals, &tl, track, &shown, view, ops);

    // The keys' points, on each visible curve.
    for &c in &shown {
        let kv = key_values(&tl, track, c);
        for &(at, ease, v) in &kv {
            let key = (track, at);
            let shift = if view.selected.contains(&key) {
                moving
            } else {
                0.0
            };
            let mut p = pos2(scale.x(at + shift), vals.y(v));
            if let Some(b) = the_box
                && b.contains(p)
                && !boxed.contains(&key)
            {
                boxed.push(key);
            }
            if !rows.expand(4.0).contains(p) {
                continue;
            }
            #[cfg(test)]
            view.spots.push(("point", c, at, p));
            let hit = Rect::from_center_size(p, vec2(12.0, 12.0));
            let id = Id::unique(("graph point", track as u8, c, at.to_bits()));
            let resp = ui
                .interact(hit, id, Sense::click_and_drag())
                .on_hover_text(format!(
                    "{}: {} at step {}",
                    channels(track)[c],
                    fmt_value(v),
                    at as i64
                ));
            let selected = key_response(&resp, key, ease, t, view, ops);
            if resp.drag_started() && !handle_drag_done {
                view.drag = Some(Drag::Point {
                    track,
                    at,
                    channel: c,
                    grab: at,
                    value: v,
                    by: 0.0,
                });
            }
            if resp.dragged()
                && let Some(pp) = resp.interact_pointer_pos()
                && let Some(Drag::Point {
                    at: dat,
                    channel,
                    grab,
                    value,
                    by,
                    ..
                }) = &mut view.drag
                && *dat == at
                && *channel == c
            {
                *value = vals.v(pp.y);
                *by = (scale.t(pp.x).clamp(0.0, length) - *grab).round();
                p.y = vals.y(*value);
            }
            if resp.drag_stopped()
                && let Some(Drag::Point {
                    at: dat,
                    channel,
                    value,
                    by,
                    ..
                }) = view.drag.take()
            {
                if (value - v).abs() > 0.0 {
                    ops.push(TimelapseOp::SetKeyValue {
                        track,
                        at: dat,
                        channel,
                        value,
                    });
                }
                if by != 0.0 {
                    ops.push(TimelapseOp::MoveKeys {
                        keys: view.selected.clone(),
                        by,
                    });
                }
            }
            let lit = resp.hovered() || resp.dragged();
            key_shape(painter, p, ease, CURVES[c], selected, lit);
        }
    }
}

/// The handles of the selected keys in the graph editor. Returns whether a
/// handle's drag ended this frame.
#[allow(clippy::too_many_arguments)]
fn handles(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    scale: Scale,
    vals: Values,
    tl: &Timeline,
    track: TrackKind,
    shown: &[usize],
    view: &mut View,
    ops: &mut Vec<TimelapseOp>,
) -> bool {
    let mut ended = false;
    for &c in shown {
        let kv = key_values(tl, track, c);
        for i in 0..kv.len() {
            let (at, _, _) = kv[i];
            if !view.selected.contains(&(track, at)) {
                continue;
            }
            // (segment start index, whether this is its out handle).
            let mut segs = Vec::new();
            if i + 1 < kv.len() {
                segs.push((i, true));
            }
            if i > 0 {
                segs.push((i - 1, false));
            }
            for (s, out) in segs {
                let (ta, ease, va) = kv[s];
                let (tb, _, vb) = kv[s + 1];
                let Some((h_out, h_in)) = ease.handles() else {
                    continue;
                };
                let (span, dv) = (tb - ta, vb - va);
                if span <= 0.0 || dv.abs() < (vals.hi - vals.lo) * 1e-6 {
                    continue;
                }
                let (hx, hy) = if out { h_out } else { h_in };
                let anchor = if out {
                    pos2(scale.x(ta), vals.y(va))
                } else {
                    pos2(scale.x(tb), vals.y(vb))
                };
                let at_pt = pos2(scale.x(ta + hx * span), vals.y(va + hy * dv));
                let id = Id::unique(("graph handle", track as u8, c, ta.to_bits(), out));
                let resp = ui
                    .interact(
                        Rect::from_center_size(at_pt, vec2(10.0, 10.0)),
                        id,
                        Sense::drag(),
                    )
                    .on_hover_text("Drag to shape how it eases (a custom ease)");
                if resp.drag_started() {
                    view.drag = Some(Drag::Handle {
                        track,
                        from: ta,
                        ease,
                    });
                }
                if resp.dragged()
                    && let Some(p) = resp.interact_pointer_pos()
                    && let Some(Drag::Handle { from, ease: e, .. }) = &mut view.drag
                    && *from == ta
                {
                    let x = (scale.t(p.x) - ta) / span;
                    let y = (vals.v(p.y) - va) / dv;
                    *e = if out {
                        Ease::custom((x, y), h_in)
                    } else {
                        Ease::custom(h_out, (x, y))
                    };
                }
                if resp.drag_stopped()
                    && let Some(Drag::Handle { from, ease: e, .. }) = view.drag.take()
                {
                    ops.push(TimelapseOp::KeysEase {
                        keys: vec![(track, from)],
                        ease: e,
                    });
                    ended = true;
                }
                #[cfg(test)]
                view.spots
                    .push((if out { "out" } else { "in" }, c, ta, at_pt));
                let c_line = CURVES[c].gamma_multiply(0.8);
                painter.line_segment([anchor, at_pt], Stroke::new(1.0, c_line));
                let fill = if resp.hovered() || resp.dragged() {
                    color::INK_BRIGHT
                } else {
                    color::SURFACE
                };
                painter.circle(at_pt, 3.5, fill, Stroke::new(1.5, CURVES[c]));
            }
        }
    }
    ended
}

fn fmt_value(v: f64) -> String {
    if v.abs() >= 100.0 {
        format!("{v:.1}")
    } else {
        format!("{v:.3}")
    }
}

fn ease_name(e: Ease) -> &'static str {
    match e {
        Ease::Linear => "Linear",
        Ease::Smooth => "Ease In and Out",
        Ease::Hold => "Hold",
        Ease::Custom { .. } => "Custom (graph)",
    }
}

/// A key, shaped by its ease: diamond (linear), circle (smooth), square
/// (hold), hourglass (custom). Selected keys are drawn bright with a ring.
fn key_shape(p: &egui::Painter, at: Pos2, ease: Ease, c: Color32, selected: bool, lit: bool) {
    let s = size::TIMELINE_KEY;
    let fill = if selected || lit {
        color::INK_BRIGHT
    } else {
        c
    };
    let edge = if selected {
        Stroke::new(2.0, c)
    } else {
        Stroke::new(1.0, color::SHADOW_DARK)
    };
    match ease {
        Ease::Linear => {
            p.add(Shape::convex_polygon(
                vec![
                    at + vec2(0.0, -s - 1.0),
                    at + vec2(s + 1.0, 0.0),
                    at + vec2(0.0, s + 1.0),
                    at + vec2(-s - 1.0, 0.0),
                ],
                fill,
                edge,
            ));
        }
        Ease::Smooth => {
            p.circle(at, s, fill, edge);
        }
        Ease::Hold => {
            p.rect(
                Rect::from_center_size(at, vec2(2.0 * s - 1.0, 2.0 * s - 1.0)),
                1.0,
                fill,
                edge,
                egui::StrokeKind::Inside,
            );
        }
        Ease::Custom { .. } => {
            for dir in [-1.0, 1.0] {
                p.add(Shape::convex_polygon(
                    vec![
                        at,
                        at + vec2(-s, dir * (s + 1.0)),
                        at + vec2(s, dir * (s + 1.0)),
                    ],
                    fill,
                    edge,
                ));
            }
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
        // Never less than a step.
        assert_eq!(tick_step(2.0, 800.0, 64.0), 1.0);
        // Values can have fractional steps.
        assert_eq!(nice_step(0.03), 0.05);
        assert_eq!(nice_step(0.2), 0.2);
        assert_eq!(nice_step(7.0), 10.0);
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
        let v = Values {
            top: 10.0,
            height: 100.0,
            lo: -2.0,
            hi: 8.0,
        };
        assert_eq!(v.y(8.0), 10.0, "the highest value at the top");
        assert_eq!(v.y(-2.0), 110.0);
        assert!((v.v(v.y(3.3)) - 3.3).abs() < 1e-4);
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

    #[test]
    fn a_drag_at_an_edge_scrolls_that_way() {
        let s = Scale {
            left: 100.0,
            width: 500.0,
            from: 20.0,
            to: 40.0,
        };
        let span = (20.0, 40.0);
        // Clear of the edges: nothing.
        assert_eq!(edge_scroll(span, 100.0, 350.0, &s, 0.1), None);
        // Past the right edge: later steps come into view, faster further out.
        let near = edge_scroll(span, 100.0, 600.0, &s, 0.1).unwrap();
        let far = edge_scroll(span, 100.0, 800.0, &s, 0.1).unwrap();
        assert!(near.0 > 20.0 && far.0 > near.0, "{near:?} {far:?}");
        assert!((far.1 - far.0 - 20.0).abs() < 1e-9, "the zoom stays");
        // Past the left edge: back toward the start, stopping there.
        let back = edge_scroll(span, 100.0, 0.0, &s, 10.0).unwrap();
        assert_eq!(back, (0.0, 20.0));
        assert_eq!(edge_scroll((0.0, 20.0), 100.0, 0.0, &s, 0.1), None);
        // All of it shown: nothing to scroll.
        assert_eq!(edge_scroll((0.0, 100.0), 100.0, 800.0, &s, 0.1), None);
    }

    #[test]
    fn hours_read_and_show_as_clock_times() {
        assert_eq!(read_hours("19:30"), Some(19.5));
        assert_eq!(read_hours(" 7.25 "), Some(7.25));
        assert_eq!(read_hours("7:75"), None);
        assert_eq!(read_hours("dusk"), None);
        assert_eq!(show_hours(19.5), "19:30");
        assert_eq!(show_hours(6.0), "6:00");
    }

    #[test]
    fn typed_values_become_ops_for_what_changed() {
        use prism_doc::timeline::SunKey;
        let mut tl = Timeline::default();
        tl.sun.set(
            4.0,
            SunKey {
                day: 172.0,
                hours: 9.0,
            },
            Ease::Smooth,
        );
        let mut e = open_edit(&tl, (TrackKind::Sun, 4.0), Pos2::ZERO);
        assert_eq!(e.texts, vec!["4", "9:00", "172"]);
        // Nothing changed: nothing to do.
        assert_eq!(edit_ops(&tl, &e, 10.0), Ok(vec![]));
        e.texts = vec!["6".into(), "17:15".into(), "172".into()];
        assert_eq!(
            edit_ops(&tl, &e, 10.0),
            Ok(vec![
                TimelapseOp::SetKeyValue {
                    track: TrackKind::Sun,
                    at: 4.0,
                    channel: 0,
                    value: 17.25
                },
                TimelapseOp::MoveKeys {
                    keys: vec![(TrackKind::Sun, 4.0)],
                    by: 2.0
                },
            ])
        );
        // Not numbers: which ones, and nothing done.
        e.texts = vec!["x".into(), "9".into(), "".into()];
        assert_eq!(edit_ops(&tl, &e, 10.0), Err(vec![0, 2]));
    }

    fn panel() -> TimelapsePanel {
        TimelapsePanel {
            open: true,
            length: 10.0,
            camera: vec![(2.0, Ease::Smooth), (6.0, Ease::Linear)],
            sun: vec![(0.0, Ease::Linear)],
            can_paste: true,
            ..TimelapsePanel::default()
        }
    }

    fn press(code: &str, ctrl: bool) -> KeyPress {
        KeyPress {
            code: code.into(),
            ctrl,
            cmd: false,
            shift: false,
            alt: false,
        }
    }

    fn chrome() -> Chrome {
        let reg = crate::actions::registry::Registry::new();
        Chrome::with_keymap(
            crate::actions::keymap::Platform::Windows,
            crate::actions::keymap::Keymap::from_preset(
                crate::actions::keymap::Preset::SketchUp,
                &reg,
            ),
        )
    }

    #[test]
    fn keys_go_to_the_timeline_only_while_it_has_the_focus() {
        let mut c = chrome();
        c.panel_data.timelapse = panel();
        assert!(!key(&mut c, &press("KeyA", true)), "not focused");
        c.timeline.focused = true;
        assert!(key(&mut c, &press("KeyA", true)));
        assert_eq!(c.timeline.selected.len(), 3, "Ctrl+A selects every key");
        assert!(key(&mut c, &press("KeyC", true)));
        assert!(key(&mut c, &press("KeyV", true)));
        assert!(key(&mut c, &press("Delete", false)));
        assert!(c.timeline.selected.is_empty());
        let ops: Vec<_> = c
            .panel_ops
            .iter()
            .map(|o| match o {
                PanelOp::Timelapse(op) => op.clone(),
                _ => panic!("not a timeline op"),
            })
            .collect();
        assert!(matches!(&ops[0], TimelapseOp::CopyKeys { keys } if keys.len() == 3));
        assert_eq!(ops[1], TimelapseOp::PasteKeys);
        assert!(matches!(&ops[2], TimelapseOp::DeleteKeys { keys } if keys.len() == 3));
        // Nothing selected: Delete is left for the rest of the app.
        assert!(!key(&mut c, &press("Delete", false)));
        // Closed: never.
        c.panel_data.timelapse.open = false;
        assert!(!key(&mut c, &press("KeyA", true)));
    }
}

#[cfg(test)]
mod driven {
    //! The panel driven with pointer events, without a window.
    use super::*;
    use egui::{Event, PointerButton, RawInput};

    const RECT: Rect = Rect {
        min: pos2(0.0, 0.0),
        max: pos2(800.0, 172.0),
    };

    struct Rig {
        ctx: Context,
        view: View,
        t: TimelapsePanel,
        ops: Vec<TimelapseOp>,
    }

    impl Rig {
        fn new(t: TimelapsePanel) -> Rig {
            let ctx = Context::default();
            ctx.set_fonts(prism_ui::fonts::definitions());
            Rig {
                ctx,
                view: View::default(),
                t,
                ops: Vec::new(),
            }
        }

        fn frame(&mut self, events: Vec<Event>) {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 400.0))),
                events,
                ..Default::default()
            };
            let (view, t, ops) = (&mut self.view, &self.t, &mut self.ops);
            let mut out = self.ctx.run_ui(input, |ui| {
                let ctx = ui.ctx().clone();
                Area::new(Id::unique("timeline"))
                    .fixed_pos(RECT.min)
                    .show(&ctx, |ui| {
                        let (r, _) = ui.allocate_exact_size(RECT.size(), Sense::hover());
                        body(ui, r.shrink(size::TIMELINE_PAD), t, view, ops);
                    });
            });
            out.textures_delta.clear();
        }

        fn drag(&mut self, from: Pos2, to: Pos2) {
            self.frame(vec![Event::PointerMoved(from)]);
            self.frame(vec![Event::PointerButton {
                pos: from,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Default::default(),
            }]);
            for k in 1..=5 {
                let p = from + (to - from) * (k as f32 / 5.0);
                self.frame(vec![Event::PointerMoved(p)]);
            }
            self.frame(vec![Event::PointerButton {
                pos: to,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Default::default(),
            }]);
            self.frame(vec![]);
        }

        /// Where step `at` is across the track area, and a track row's
        /// middle (0 camera, 1 sun).
        fn at(&self, at: f64, row: usize) -> Pos2 {
            let pad = size::TIMELINE_PAD;
            let left = RECT.left() + pad + size::TIMELINE_LABELS + size::TIMELINE_KEY * 2.0;
            let width = RECT.width() - 2.0 * pad - size::TIMELINE_LABELS - size::TIMELINE_KEY * 4.0;
            let top = RECT.top() + pad + size::TIMELINE_ROW + size::MENU_PAD + size::TIMELINE_RULER;
            pos2(
                left + width * (at / self.t.length) as f32,
                top + 4.0 + (row as f32 + 0.5) * size::TIMELINE_ROW,
            )
        }
    }

    fn panel() -> TimelapsePanel {
        TimelapsePanel {
            open: true,
            length: 10.0,
            camera: vec![
                (2.0, Ease::Smooth),
                (6.0, Ease::Linear),
                (9.0, Ease::Smooth),
            ],
            sun: vec![(0.0, Ease::Linear), (10.0, Ease::Linear)],
            ..TimelapsePanel::default()
        }
    }

    #[test]
    fn a_box_selects_the_keys_in_it() {
        let mut r = Rig::new(panel());
        r.frame(vec![]);
        let from = r.at(1.0, 0) - vec2(0.0, 10.0);
        let to = r.at(7.0, 0) + vec2(0.0, 10.0);
        r.drag(from, to);
        assert_eq!(
            r.view.selected,
            vec![(TrackKind::Camera, 2.0), (TrackKind::Camera, 6.0)]
        );
    }

    #[test]
    fn dragging_a_selected_key_moves_them_all() {
        let mut r = Rig::new(panel());
        r.frame(vec![]);
        r.view.selected = vec![(TrackKind::Camera, 2.0), (TrackKind::Camera, 6.0)];
        let from = r.at(6.0, 0);
        r.drag(from, r.at(7.0, 0));
        assert_eq!(
            r.ops,
            vec![TimelapseOp::MoveKeys {
                keys: vec![(TrackKind::Camera, 2.0), (TrackKind::Camera, 6.0)],
                by: 1.0
            }]
        );
    }

    fn graph_panel() -> TimelapsePanel {
        use prism_doc::timeline::SunKey;
        let mut tl = Timeline::default();
        for (at, h) in [(0.0, 6.0), (5.0, 18.0), (10.0, 8.0)] {
            tl.sun.set(
                at,
                SunKey {
                    day: 172.0,
                    hours: h,
                },
                Ease::Smooth,
            );
        }
        TimelapsePanel {
            open: true,
            length: 10.0,
            sun: tl.sun.keys().iter().map(|k| (k.at, k.ease)).collect(),
            timeline: tl,
            ..TimelapsePanel::default()
        }
    }

    fn spot(r: &Rig, kind: &str, at: f64) -> Pos2 {
        r.view
            .spots
            .iter()
            .find(|s| s.0 == kind && s.1 == 0 && s.2 == at)
            .map(|s| s.3)
            .unwrap_or_else(|| panic!("no {kind} at {at}: {:?}", r.view.spots))
    }

    #[test]
    fn the_graph_editor_sets_values_and_shapes_eases() {
        let mut r = Rig::new(graph_panel());
        r.view.graph = Some(TrackKind::Sun);
        r.frame(vec![]);
        r.frame(vec![]);
        // Drag the middle key's point up: its hour goes up.
        let p = spot(&r, "point", 5.0);
        r.drag(p, p - vec2(0.0, 20.0));
        assert!(
            matches!(r.ops.as_slice(), [TimelapseOp::SetKeyValue { track: TrackKind::Sun, at, channel: 0, value }] if *at == 5.0 && *value > 18.0),
            "{:?}",
            r.ops
        );
        assert_eq!(r.view.selected, vec![(TrackKind::Sun, 5.0)]);
        r.ops.clear();
        // Selected: its handles show; dragging the one leaving it makes a
        // custom ease for that key.
        r.frame(vec![]);
        let h = spot(&r, "out", 5.0);
        r.drag(h, h + vec2(10.0, -30.0));
        assert!(
            matches!(r.ops.as_slice(), [TimelapseOp::KeysEase { keys, ease: Ease::Custom { .. } }] if keys == &vec![(TrackKind::Sun, 5.0)]),
            "{:?}",
            r.ops
        );
        assert_eq!(
            r.view.selected,
            vec![(TrackKind::Sun, 5.0)],
            "still selected"
        );
        r.ops.clear();
        // The handle coming in shapes the key before's ease.
        r.frame(vec![]);
        let h = spot(&r, "in", 0.0);
        r.drag(h, h + vec2(-10.0, 10.0));
        assert!(
            matches!(r.ops.as_slice(), [TimelapseOp::KeysEase { keys, ease: Ease::Custom { .. } }] if keys == &vec![(TrackKind::Sun, 0.0)]),
            "{:?}",
            r.ops
        );
    }

    fn click(r: &mut Rig, p: Pos2) {
        r.frame(vec![Event::PointerMoved(p)]);
        for pressed in [true, false] {
            r.frame(vec![Event::PointerButton {
                pos: p,
                button: PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            }]);
        }
    }

    #[test]
    fn a_double_clicked_key_takes_typed_values() {
        let mut r = Rig::new(graph_panel());
        r.frame(vec![]);
        let p = r.at(5.0, 1);
        click(&mut r, p);
        click(&mut r, p);
        r.frame(vec![]);
        let e = r.view.edit.as_ref().expect("the editor opens");
        assert_eq!(e.texts, vec!["5", "18:00", "172"]);
        // The hour field has the focus: type over it and press Enter.
        r.frame(vec![
            Event::Key {
                key: egui::Key::A,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::COMMAND,
            },
            Event::Text("20:30".into()),
        ]);
        r.frame(vec![Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        }]);
        r.frame(vec![]);
        assert_eq!(
            r.ops,
            vec![TimelapseOp::SetKeyValue {
                track: TrackKind::Sun,
                at: 5.0,
                channel: 0,
                value: 20.5
            }]
        );
        assert!(r.view.edit.is_none(), "closed once applied");
    }

    #[test]
    fn scrubbing_past_the_edge_scrolls_the_timeline() {
        let mut r = Rig::new(panel());
        r.view.span = Some((0.0, 4.0));
        r.frame(vec![]);
        let ruler_y = RECT.top() + size::TIMELINE_PAD + size::TIMELINE_ROW + size::MENU_PAD + 6.0;
        let from = pos2(400.0, ruler_y);
        r.frame(vec![Event::PointerMoved(from)]);
        r.frame(vec![Event::PointerButton {
            pos: from,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Default::default(),
        }]);
        r.frame(vec![Event::PointerMoved(pos2(500.0, ruler_y))]);
        r.frame(vec![Event::PointerMoved(pos2(900.0, ruler_y))]);
        for _ in 0..20 {
            r.frame(vec![]);
        }
        let span = r.view.span.unwrap();
        assert!(span.0 > 0.5, "scrolled right: {span:?}");
        assert!((span.1 - span.0 - 4.0).abs() < 1e-9, "same zoom");
        assert!(
            matches!(r.ops.last(), Some(TimelapseOp::SeekTime(at)) if *at > 3.0),
            "the playhead stays at the edge: {:?}",
            r.ops.last()
        );
    }
}
