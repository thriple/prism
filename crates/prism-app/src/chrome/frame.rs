//! The top bar with the menu bar, the viewport's frame and the status bar.

use egui::{Align2, Area, Context, Id, Order, Rect, Sense, pos2, vec2};
use prism_ui::emboss;
use prism_ui::theme::{self, color, depth, radius, size};
use prism_ui::widgets::SoftToggle;

use super::DocEvent;
use super::{Chrome, Layout, MenuKind, OpenMenu, dock};
use crate::actions::registry::Entry;
use egui::epaint::RectShape;

pub(super) fn show(chrome: &mut Chrome, ctx: &Context) -> Layout {
    let screen = ctx.viewport_rect();
    let g = size::GAP;
    let top = Rect::from_min_size(
        screen.min + vec2(g, 0.0),
        vec2(screen.width() - 2.0 * g, size::TOP_BAR_HEIGHT),
    );
    let status = Rect::from_min_max(
        pos2(screen.left() + g, screen.bottom() - size::STATUS_HEIGHT),
        pos2(screen.right() - g, screen.bottom()),
    );
    // The top dock, under the menu bar: no space when it is empty.
    let top_h = dock::top_height(chrome, top.width());
    let top_dock = Rect::from_min_size(pos2(top.left(), top.bottom()), vec2(top.width(), top_h));
    let body_top = if top_h > 0.0 {
        top_dock.bottom() + size::TOP_GAP
    } else {
        top.bottom()
    };
    let body_bottom = status.top();
    // The left rail: no space when it is empty either.
    let left_w = dock::left_width(chrome, vec2(screen.width(), body_bottom - body_top));
    let dock_rect = Rect::from_min_max(
        pos2(screen.left() + g, body_top),
        pos2(screen.left() + g + left_w, body_bottom),
    );
    let after_rail = if left_w > 0.0 {
        dock_rect.right() + g
    } else {
        screen.left() + g
    };
    // The document tabs: a thin strip above the viewport, as wide as it.
    let strip = Rect::from_min_max(
        pos2(after_rail, body_top),
        pos2(screen.right() - g, body_top + size::TAB_HEIGHT),
    );
    // Docked windows (Outliner, Model Health, ...) take a column on the
    // right; the viewport gives up the room.
    let side = chrome.side_open().then(|| {
        Rect::from_min_max(
            pos2(
                screen.right() - g - size::SIDE_WIDTH,
                strip.bottom() + size::TAB_GAP,
            ),
            pos2(screen.right() - g, body_bottom),
        )
    });
    chrome.side_rect = side;
    // The animation timeline (brief 60): along the bottom, under the
    // viewport, while a timelapse plays back.
    let right = side.map_or(screen.right(), |r| r.left()) - g;
    let timeline = super::timeline::shown(chrome).then(|| {
        Rect::from_min_max(
            pos2(after_rail, body_bottom - super::timeline::height(chrome)),
            pos2(right, body_bottom - g),
        )
    });
    let viewport = Rect::from_min_max(
        pos2(after_rail, strip.bottom() + size::TAB_GAP),
        pos2(right, timeline.map_or(body_bottom, |r| r.top() - g)),
    );

    top_bar(chrome, ctx, top);
    tabs(chrome, ctx, strip);
    if let Some(r) = timeline {
        super::timeline::show(chrome, ctx, r);
    }
    dock::show(chrome, ctx, dock_rect, top_dock, viewport);

    // The viewport: a sunken well showing the renderer's picture, with the
    // well's inner shadow over its edge. The app handles the mouse over it.
    let texture = chrome.viewport_texture;
    let response = Area::new(Id::unique("viewport"))
        .order(Order::Background)
        .fixed_pos(viewport.min)
        .show(ctx, |ui| {
            let (rect, resp) = ui.allocate_exact_size(viewport.size(), Sense::click_and_drag());
            let r = emboss::fit(rect, radius::CARD);
            let mut shapes =
                vec![RectShape::filled(rect, theme::corner(r), color::VIEWPORT).into()];
            if let Some(id) = texture {
                let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                shapes.push(
                    RectShape::filled(rect, theme::corner(r), color::UNTINTED)
                        .with_texture(id, uv)
                        .into(),
                );
            }
            emboss::inset(&mut shapes, rect, r, depth::WELL);
            ui.painter().extend(shapes);
            // Tool feedback text over the picture, clipped to the well.
            let painter = ui.painter().with_clip_rect(rect);
            if let Some((b, crossing, label)) = &chrome.viewport_box {
                let c = if *crossing {
                    color::BOX_CROSSING
                } else {
                    color::BOX_WINDOW
                };
                painter.rect_filled(*b, 0.0, c.gamma_multiply(color::BOX_FILL));
                let stroke = egui::Stroke::new(size::BOX_STROKE, c);
                if *crossing {
                    let pts = [
                        b.left_top(),
                        b.right_top(),
                        b.right_bottom(),
                        b.left_bottom(),
                        b.left_top(),
                    ];
                    painter.extend(egui::Shape::dashed_line(
                        &pts,
                        stroke,
                        size::BOX_DASH,
                        size::BOX_GAP,
                    ));
                } else {
                    painter.rect_stroke(*b, 0.0, stroke, egui::StrokeKind::Inside);
                }
                pill(&painter, b.left_top() + vec2(8.0, -14.0), label, c);
            }
            for (at, text, c) in &chrome.viewport_labels {
                pill(&painter, *at, text, *c);
            }
            for (at, kind, _) in &chrome.viewport_badges {
                match kind {
                    // The glue sign is in the accent colour (brief 62).
                    prism_view::overlay::BadgeKind::Magnet => {
                        prism_ui::widgets::badge::magnet_badge(&painter, *at, color::ACCENT)
                    }
                }
            }
            if resp.clicked() {
                chrome.menu = None;
            }
            resp
        })
        .inner;

    // The joint island (brief 53): floats over the viewport, bottom
    // centre, independent of the side column.
    {
        let data = chrome.panel_data.clone();
        let mut p = chrome.panels.clone();
        let mut ops = Vec::new();
        super::joints::show(ctx, viewport, &data, &mut p, &mut ops);
        chrome.panels = p;
        chrome.panel_ops.extend(ops);
    }

    // The status bar: the tool's hint, then the lock chip, the measurement
    // box and the build.
    Area::new(Id::unique("status"))
        .order(Order::Background)
        .fixed_pos(status.min)
        .interactable(false)
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(status.size(), Sense::hover());
            let p = ui.painter();
            let build = p.text(
                pos2(rect.right() - size::TOP_BAR_PAD, rect.center().y),
                Align2::RIGHT_CENTER,
                crate::overlay::BUILD,
                theme::mono(),
                color::MUTED,
            );
            // The measurement box: a sunken well with the value in it.
            let well = Rect::from_min_size(
                pos2(
                    build.left() - size::STATUS_ITEM_GAP * 2.0 - size::MEASURE_WIDTH,
                    rect.center().y - size::MEASURE_HEIGHT * 0.5,
                ),
                vec2(size::MEASURE_WIDTH, size::MEASURE_HEIGHT),
            );
            let mut shapes = Vec::new();
            emboss::soft(
                &mut shapes,
                well,
                radius::MEASURE,
                -1.0,
                depth::FIELD_WELL,
                color::SURFACE,
            );
            p.extend(shapes);
            let (label, value, typing) = &chrome.measure;
            p.text(
                pos2(well.right() - size::MEASURE_PAD, well.center().y),
                Align2::RIGHT_CENTER,
                if *typing {
                    format!("{value}▏")
                } else {
                    value.clone()
                },
                theme::mono_value(),
                if *typing { color::ACCENT } else { color::INK },
            );
            let lab = p.text(
                pos2(well.left() - size::STATUS_ITEM_GAP, rect.center().y),
                Align2::RIGHT_CENTER,
                label,
                theme::small(),
                color::MUTED,
            );
            let mut left_end = lab.left();
            if let Some((text, c)) = &chrome.lock_chip {
                let g = p.layout_no_wrap(text.clone(), theme::small(), color::INK_BRIGHT);
                let w = g.size().x + 2.0 * size::CHIP_PAD;
                let chip = Rect::from_min_size(
                    pos2(
                        left_end - size::STATUS_ITEM_GAP * 2.0 - w,
                        rect.center().y - size::CHIP_HEIGHT * 0.5,
                    ),
                    vec2(w, size::CHIP_HEIGHT),
                );
                p.rect_filled(chip, theme::corner(radius::ROUND), *c);
                p.galley(chip.center() - g.size() * 0.5, g, color::INK_BRIGHT);
                left_end = chip.left();
            }
            // One line: a narrow window cuts the hint short with "…" and
            // shows it whole on hover (owner, 2026-12-03).
            let colour = if chrome.status_warn {
                color::WARN
            } else {
                color::MUTED
            };
            let wide = (left_end - rect.left() - 3.0 * size::TOP_BAR_PAD).max(50.0);
            let mut job = egui::text::LayoutJob::simple_singleline(
                chrome.status.clone(),
                theme::body(),
                colour,
            );
            job.wrap = egui::text::TextWrapping {
                max_width: wide,
                max_rows: 1,
                break_anywhere: true,
                overflow_character: Some('…'),
            };
            let hint = p.layout_job(job);
            let at = pos2(
                rect.left() + size::TOP_BAR_PAD,
                rect.center().y - hint.size().y * 0.5,
            );
            let cut = hint.elided;
            let area = Rect::from_min_size(at, hint.size());
            p.galley(at, hint, colour);
            if cut {
                ui.interact(area, Id::unique("status-hint"), Sense::hover())
                    .on_hover_text(chrome.status.clone());
            }
        });

    Layout {
        viewport,
        response: Some(response),
    }
}

/// Where each menu bar title is, for opening its menu below it.
#[derive(Clone, Copy)]
pub(super) struct BarTitle {
    pub rect: Rect,
}

/// The open documents (brief 11): a compact row of tabs under the menu
/// bar, as wide as the viewport (the owner's choice). Each tab shows the
/// file's name, a dot while unsaved, and a close button; "+" makes a new
/// document.
fn tabs(chrome: &mut Chrome, ctx: &Context, strip: Rect) {
    Area::new(Id::unique("document-tabs"))
        .order(Order::Background)
        .fixed_pos(strip.min)
        .show(ctx, |ui| {
            let (row, _) = ui.allocate_exact_size(strip.size(), Sense::hover());
            let font = theme::small();
            let pad = size::TAB_PAD;
            let close_w = size::TAB_HEIGHT * 0.8;
            let n = chrome.docs.len().max(1) as f32;
            // Tabs share the row; each is at most TAB_MAX wide.
            let plus_w = size::TAB_HEIGHT;
            let each = ((row.width() - plus_w - size::TAB_GAP * n) / n).min(size::TAB_MAX);
            let mut x = row.left();
            for (i, (name, dirty)) in chrome.docs.clone().iter().enumerate() {
                let r = Rect::from_min_size(pos2(x, row.top()), vec2(each, row.height()));
                x += each + size::TAB_GAP;
                let active = i == chrome.active_doc;
                let id = Id::unique(("doc-tab", i));
                let resp = ui.interact(r, id, Sense::click());
                let fill = if active {
                    color::SURFACE
                } else if resp.hovered() {
                    color::FROST.gamma_multiply(1.4)
                } else {
                    color::FROST
                };
                ui.painter().rect_filled(r, radius::BAR, fill);
                if active {
                    let line = Rect::from_min_max(
                        pos2(r.left() + pad, r.bottom() - size::TAB_MARK),
                        pos2(r.right() - pad, r.bottom()),
                    );
                    ui.painter().rect_filled(line, 0.0, color::ACCENT);
                }
                let text = format!("{name}{}", if *dirty { " •" } else { "" });
                let clip = Rect::from_min_max(r.min, pos2(r.right() - close_w, r.bottom()));
                ui.painter().with_clip_rect(clip).text(
                    pos2(r.left() + pad, r.center().y),
                    Align2::LEFT_CENTER,
                    text,
                    font.clone(),
                    if active { color::INK } else { color::MUTED },
                );
                let x_rect = Rect::from_center_size(
                    pos2(r.right() - close_w * 0.6, r.center().y),
                    vec2(close_w * 0.8, close_w * 0.8),
                );
                let x_resp = ui.interact(x_rect, id.with("close"), Sense::click());
                if x_resp.hovered() {
                    ui.painter().rect_filled(x_rect, radius::BAR, color::FROST);
                }
                ui.painter().text(
                    x_rect.center(),
                    Align2::CENTER_CENTER,
                    "×",
                    font.clone(),
                    if x_resp.hovered() {
                        color::INK
                    } else {
                        color::MUTED
                    },
                );
                if x_resp.clicked() {
                    chrome.doc_event = Some(DocEvent::Close(i));
                } else if resp.clicked() {
                    chrome.doc_event = Some(DocEvent::Switch(i));
                }
                resp.on_hover_text(name.clone());
            }
            let plus = Rect::from_min_size(pos2(x, row.top()), vec2(plus_w, row.height()));
            let resp = ui.interact(plus, Id::unique("doc-tab-new"), Sense::click());
            if resp.hovered() {
                ui.painter().rect_filled(plus, radius::BAR, color::FROST);
            }
            ui.painter().text(
                plus.center(),
                Align2::CENTER_CENTER,
                "+",
                theme::body(),
                color::INK,
            );
            if resp.clicked() {
                chrome.doc_event = Some(DocEvent::New);
            }
            resp.on_hover_text("New document");
        });
}

fn top_bar(chrome: &mut Chrome, ctx: &Context, rect: Rect) {
    Area::new(Id::unique("top-bar"))
        .order(Order::Background)
        .fixed_pos(rect.min)
        .show(ctx, |ui| {
            let (bar, _) = ui.allocate_exact_size(rect.size(), Sense::hover());
            // A narrow window (owner, 2026-12-03): first the corner
            // switches lose their labels, then the menu titles tighten, then
            // the app's name goes, and last the menus that still do not fit
            // move into a "More" menu at the end.
            let menus = if chrome.system_menu {
                // On a Mac they are at the top of the screen.
                Default::default()
            } else {
                chrome.reg.menubar()
            };
            let widths = |pad: f32| -> Vec<f32> {
                menus
                    .iter()
                    .map(|(name, _)| {
                        ui.painter()
                            .layout_no_wrap((*name).to_owned(), theme::body_medium(), color::INK)
                            .size()
                            .x
                            + 2.0 * pad
                    })
                    .collect()
            };
            let name_w = ui
                .painter()
                .layout_no_wrap("Prism".to_owned(), theme::title(), color::INK)
                .size()
                .x
                + size::TOP_BAR_PAD;
            let row = |ws: &[f32]| ws.iter().map(|w| w + size::MENU_BAR_GAP).sum::<f32>();
            let room = |labels: bool| corner_left(ui, bar, labels) - bar.left() - size::TOP_BAR_PAD;
            let full = widths(size::MENU_BAR_BUTTON_PAD);
            let tight = widths(size::MENU_BAR_BUTTON_PAD * 0.5);
            let (labels, pad, show_name) = if name_w + row(&full) <= room(true) {
                (true, size::MENU_BAR_BUTTON_PAD, true)
            } else if name_w + row(&full) <= room(false) {
                (false, size::MENU_BAR_BUTTON_PAD, true)
            } else if name_w + row(&tight) <= room(false) {
                (false, size::MENU_BAR_BUTTON_PAD * 0.5, true)
            } else {
                (false, size::MENU_BAR_BUTTON_PAD * 0.5, false)
            };
            let ws = widths(pad);
            let space = room(labels) - if show_name { name_w } else { 0.0 };
            let more_w = ui
                .painter()
                .layout_no_wrap(MORE.to_owned(), theme::body_medium(), color::INK)
                .size()
                .x
                + 2.0 * pad;
            let shown = if row(&ws) <= space {
                ws.len()
            } else {
                let mut used = more_w + size::MENU_BAR_GAP;
                ws.iter()
                    .take_while(|w| {
                        used += *w + size::MENU_BAR_GAP;
                        used <= space
                    })
                    .count()
            };

            let mut x = bar.left() + size::TOP_BAR_PAD;
            if show_name {
                let title = ui.painter().text(
                    pos2(x, bar.center().y),
                    Align2::LEFT_CENTER,
                    "Prism",
                    theme::title(),
                    color::INK,
                );
                x = title.right() + size::TOP_BAR_PAD;
            }
            corner_toggles(chrome, ui, bar, labels);

            let open_bar = match &chrome.menu {
                Some(OpenMenu {
                    kind: MenuKind::Bar(i),
                    ..
                }) => Some(*i),
                _ => None,
            };
            let mut titles = Vec::new();
            for (i, (name, _)) in menus.iter().enumerate().take(shown) {
                let galley = ui.painter().layout_no_wrap(
                    (*name).to_owned(),
                    theme::body_medium(),
                    color::INK,
                );
                let w = galley.size().x + 2.0 * pad;
                let r = Rect::from_center_size(
                    pos2(x + w * 0.5, bar.center().y),
                    vec2(w, size::MENU_BAR_BUTTON_HEIGHT),
                );
                x += w + size::MENU_BAR_GAP;
                let resp = ui.interact(r, Id::unique(("menu-bar", i)), Sense::click());
                let open = open_bar == Some(i);
                let sink = prism_ui::anim::spring(
                    ctx,
                    resp.id.with("sink"),
                    if open { 1.0 } else { 0.0 },
                    prism_ui::spring::SPRING_SNAPPY,
                );
                if sink > 0.01 {
                    let mut v = Vec::new();
                    emboss::inset(&mut v, r, radius::MENU_BUTTON, depth::MENU_INSET * sink);
                    ui.painter().extend(v);
                }
                let ink = if resp.hovered() || open {
                    color::INK_BRIGHT
                } else {
                    color::INK
                };
                ui.painter()
                    .galley(r.center() - galley.size() * 0.5, galley, ink);
                if resp.clicked() {
                    if open {
                        chrome.menu = None;
                    } else {
                        chrome.open_menu(MenuKind::Bar(i));
                    }
                } else if resp.hovered() && open_bar.is_some() && !open {
                    // While a menu is open, hovering another title switches to it.
                    chrome.open_menu(MenuKind::Bar(i));
                }
                titles.push(BarTitle { rect: r });
            }
            if shown < menus.len() {
                let galley =
                    ui.painter()
                        .layout_no_wrap(MORE.to_owned(), theme::body_medium(), color::INK);
                let r = Rect::from_center_size(
                    pos2(x + more_w * 0.5, bar.center().y),
                    vec2(more_w, size::MENU_BAR_BUTTON_HEIGHT),
                );
                let resp = ui.interact(r, Id::unique("menu-bar-more"), Sense::click());
                let ink = if resp.hovered() {
                    color::INK_BRIGHT
                } else {
                    color::INK
                };
                ui.painter()
                    .galley(r.center() - galley.size() * 0.5, galley, ink);
                if resp.clicked() {
                    let entries = menus[shown..]
                        .iter()
                        .map(|(name, items)| Entry::Sub(name, Entry::from_items(items)))
                        .collect();
                    chrome.menu = None;
                    chrome.open_menu(MenuKind::Context {
                        at: r.left_bottom() + vec2(0.0, size::MENU_GAP),
                        heading: String::new(),
                        entries,
                    });
                }
            }
            ctx.data_mut(|d| d.insert_temp(Id::unique("menu-bar-titles"), titles));
        });
}

/// The top right corner of the menu bar (brief 60, the owner's layout):
/// Record Modeling in the corner, red while it records, and View > Effects
/// beside it. Each runs the same action as its menu.
fn corner_toggles(chrome: &mut Chrome, ui: &mut egui::Ui, bar: Rect, labels: bool) {
    let y = bar.center().y;
    let right = bar.right() - size::TOP_BAR_PAD;
    let label = |l: &'static str| if labels { l } else { "" };
    let recording = chrome.is_on("rec.model");
    let r = soft_switch(
        chrome,
        ui,
        right,
        y,
        "rec.model",
        label("Record"),
        "Record Modeling: keeps every edit you make, to play back as a timelapse. \
         Off until you press it; press again to stop.",
    );
    // A red dot before it while recording.
    let dot = r.left() - size::ROW_GAP;
    if recording {
        ui.painter()
            .circle_filled(pos2(dot, y), size::RECORD_DOT, color::WARN);
    }
    let r = soft_switch(
        chrome,
        ui,
        dot - size::RECORD_DOT - size::TOP_BAR_PAD,
        y,
        "view.effects",
        label("Effects"),
        "Effects: a short line animation when an edit finishes",
    );
    soft_switch(
        chrome,
        ui,
        r.left() - size::TOP_BAR_PAD,
        y,
        "render.view",
        label("Render"),
        "Render View: the viewport with real light, and its settings at the side",
    );
}

/// The title of the menu that holds the menus a narrow window has no room
/// for.
const MORE: &str = "More";

/// Where the corner switches start, from the left (see `corner_toggles`).
fn corner_left(ui: &egui::Ui, bar: Rect, labels: bool) -> f32 {
    let one = |label: &str| {
        let text = if labels {
            ui.painter()
                .layout_no_wrap(label.to_owned(), theme::body(), color::INK)
                .size()
                .x
                + size::ROW_GAP * 1.6
        } else {
            0.0
        };
        text + size::TOGGLE_SMALL[0]
    };
    bar.right()
        - size::TOP_BAR_PAD
        - one("Record")
        - size::ROW_GAP
        - size::RECORD_DOT
        - size::TOP_BAR_PAD
        - one("Effects")
        - size::TOP_BAR_PAD
        - one("Render")
        - size::TOP_BAR_PAD
}

/// The kit's switch for action `id`, its right end at `right`: returns
/// where it went.
pub(super) fn soft_switch(
    chrome: &mut Chrome,
    ui: &mut egui::Ui,
    right: f32,
    y: f32,
    id: &'static str,
    label: &str,
    hover: &str,
) -> Rect {
    let mut on = chrome.is_on(id);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), theme::body(), color::INK);
    let [w, h] = size::TOGGLE_SMALL;
    let width = if label.is_empty() {
        w
    } else {
        galley.size().x + size::ROW_GAP * 1.6 + w
    };
    let r = Rect::from_min_size(pos2(right - width, y - h * 0.5), vec2(width, h));
    let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(r));
    let resp = inner
        .add(SoftToggle::new(&mut on, label).small())
        .on_hover_text(hover);
    if resp.changed() {
        chrome.run(id, super::Source::Menu);
    }
    r
}

/// A dark pill with white text (feel test `pill(`): its left middle at `at`.
fn pill(p: &egui::Painter, at: egui::Pos2, text: &str, fill: egui::Color32) {
    let g = p.layout_no_wrap(text.to_owned(), theme::mono_small(), color::INK_BRIGHT);
    let r = Rect::from_min_size(
        pos2(at.x, at.y - size::PILL_HEIGHT * 0.5),
        vec2(g.size().x + 2.0 * size::PILL_PAD, size::PILL_HEIGHT),
    );
    p.rect_filled(r, theme::corner(radius::PILL), fill);
    p.galley(
        pos2(r.left() + size::PILL_PAD, r.center().y - g.size().y * 0.5),
        g,
        color::INK_BRIGHT,
    );
}
