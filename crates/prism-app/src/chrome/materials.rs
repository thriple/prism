//! The Paint window (brief 70; Window > Paint and Materials): a floating
//! card with the material in hand as a ball, the app's swatches or the
//! document's materials, and its settings in sections, picked by icons
//! along the bottom (the kit's `DockPanel`). A swatch is painted with as a
//! copy; a material of the document changes everywhere it is used. A PNG or
//! JPEG dropped on the app becomes a new textured material
//! ([`image_loaded`]).

use std::sync::LazyLock;

use egui::{Color32, Context, Rect, Response, RichText, Sense, Shape, Ui, pos2, vec2};
use prism_doc::material::{Material, Principled};
use prism_tools::session::{Brush, MaterialOp, MaterialRow, PAINT};
use prism_topo::MaterialId;
use prism_ui::icon::Icon;
use prism_ui::theme::{self, color, depth, radius, size};
use prism_ui::widgets::{SoftButton, SoftSlider, ball_swatch, field, image_swatch, swatch};
use prism_ui::{emboss, spring};

use super::Chrome;
use super::colours::{self, Dials, Model};
use super::panels::{ImageTo, PanelOp, Panels};
use super::render_view::typed;
use crate::swatches::Swatch;

/// What the window remembers while it is used.
#[derive(Clone, Debug, Default)]
pub struct Window {
    page: usize,
    /// The document's materials show, not the swatches.
    pub in_model: bool,
    model: Model,
    dials: Dials,
    /// The swatch in hand.
    swatch: Option<usize>,
}

/// The material in hand.
struct Hand {
    material: Material,
    /// It is the document's: changes show everywhere it is used.
    id: Option<MaterialId>,
}

impl Hand {
    /// Ask for it changed.
    fn change(&self, ops: &mut Vec<PanelOp>, set: impl FnOnce(&mut Principled)) {
        let mut m = self.material.clone();
        set(m.surface_mut());
        self.give(ops, m);
    }

    fn give(&self, ops: &mut Vec<PanelOp>, m: Material) {
        ops.push(PanelOp::Material(match self.id {
            Some(id) => MaterialOp::Edit(id, m),
            None => MaterialOp::Mix(m, None),
        }));
    }

    fn rgb(&self) -> [u8; 3] {
        let [r, g, b, _] = self.material.srgba();
        [r, g, b]
    }
}

/// A section: its name, and its icon in layers, each in its colour.
struct Page {
    name: &'static str,
    icon: Vec<(Icon, Color32)>,
}

static PAGES: LazyLock<Vec<Page>> = LazyLock::new(|| {
    let page = |name, layers: &[(&str, Color32)]| Page {
        name,
        icon: layers
            .iter()
            .map(|(svg, c)| {
                let svg = svg.replace('\'', "\"");
                (Icon::parse(&svg).expect("a drawn icon"), *c)
            })
            .collect(),
    };
    vec![
        page(
            "Colour",
            &[
                (
                    "<path d='M12 3.5c-4.8 0-8.5 3.6-8.5 8.3 0 4.8 3.8 8.7 8.4 8.7 1.4 0 2.1-.9 2.1-1.9 0-1.4-1.2-1.7-1.2-2.9 0-1 .8-1.7 1.9-1.7h2.3c2.2 0 3.5-1.5 3.5-3.6 0-4-3.8-6.9-8.5-6.9z'/>",
                    color::INK,
                ),
                (
                    "<circle cx='7.6' cy='12' r='1.4' fill='t' stroke='none'/>",
                    color::PAINT_RED,
                ),
                (
                    "<circle cx='9.4' cy='7.8' r='1.4' fill='t' stroke='none'/>",
                    color::PAINT_YELLOW,
                ),
                (
                    "<circle cx='13.8' cy='7' r='1.4' fill='t' stroke='none'/>",
                    color::PAINT_GREEN,
                ),
                (
                    "<circle cx='17' cy='10' r='1.4' fill='t' stroke='none'/>",
                    color::PAINT_BLUE,
                ),
            ],
        ),
        page(
            "Metal",
            &[(
                "<path d='M3.5 17.5l2.6-6h11.8l2.6 6z' fill='t' fill-opacity='.35' stroke='t'/><path d='M6.1 11.5l2.4-4.5h7l2.4 4.5M9.5 14.5h5' stroke='t'/>",
                color::PAINT_GOLD,
            )],
        ),
        page(
            "Glass",
            &[(
                "<path d='M6 4h12l-1.7 16h-8.6z' stroke='t'/><path d='M6.7 10.5h10.6l-1 9.5h-8.6z' fill='t' fill-opacity='.35' stroke='t'/>",
                color::PAINT_GLASS,
            )],
        ),
        page(
            "Iridescent",
            &[
                (
                    "<path d='M3.5 17.5a8.5 8.5 0 0 1 17 0' stroke='t'/>",
                    color::PAINT_PINK,
                ),
                (
                    "<path d='M7 17.5a5 5 0 0 1 10 0' stroke='t'/>",
                    color::PAINT_VIOLET,
                ),
                (
                    "<path d='M10.4 17.5a1.6 1.6 0 0 1 3.2 0' stroke='t'/>",
                    color::PAINT_MINT,
                ),
            ],
        ),
        page(
            "Glow",
            &[
                (
                    "<circle cx='12' cy='12' r='3.8' fill='t' stroke='t'/>",
                    color::PAINT_YELLOW,
                ),
                (
                    "<path d='M12 3v2M12 19v2M3 12h2M19 12h2M5.6 5.6L7 7M17 17l1.4 1.4M18.4 5.6L17 7M7 17l-1.4 1.4' stroke='t'/>",
                    color::PAINT_LAMP,
                ),
            ],
        ),
        page(
            "More",
            &[(
                "<circle cx='5.5' cy='12' r='1.5' fill='ink' stroke='none'/><circle cx='12' cy='12' r='1.5' fill='ink' stroke='none'/><circle cx='18.5' cy='12' r='1.5' fill='ink' stroke='none'/>",
                color::INK,
            )],
        ),
    ]
});

/// An image picked or dropped: onto a material, or as a new
/// material, which is picked for the Paint Bucket and shown in the open
/// Materials window. Says in the status bar if the image cannot be read.
pub fn image_loaded(
    chrome: &mut super::Chrome,
    s: &mut prism_tools::Session,
    to: ImageTo,
    o: crate::doc_files::Opened,
) {
    let done = match to {
        ImageTo::Sky => {
            match s.load_sky(o.bytes) {
                Ok(()) => s.mark_all_dirty(),
                Err(why) => chrome.status_note(format!("{}: {why}", o.name)),
            }
            return;
        }
        ImageTo::Bump(id) => s.load_bump(id, o.bytes).map(|()| None),
        ImageTo::Texture(id) => s.load_image(Some(id), &o.name, o.bytes),
        ImageTo::New => s.load_image(None, &o.name, o.bytes),
    };
    match done {
        Ok(tool) => {
            if let Some(tool) = tool {
                chrome.active_tool = tool;
            }
            chrome.panels.materials = true;
            chrome.panels.paint.in_model = true;
            chrome.panels.texture_text = None;
            s.mark_all_dirty();
        }
        Err(why) => chrome.status_note(format!("{}: {why}", o.name)),
    }
}

impl Chrome {
    /// Save the swatches, except in tests.
    fn swatches_changed(&self) {
        if self.persist {
            self.swatches.save();
        }
    }

    /// Put a material of the document in the swatches, at `at` in place of
    /// the one there.
    pub fn keep_swatch(&mut self, s: &prism_tools::Session, id: MaterialId, at: Option<usize>) {
        let Some((m, _)) = s.material(id) else { return };
        let mut images: Vec<prism_doc::Image> = Vec::new();
        for i in m.images().filter_map(|i| s.image(i)) {
            if !images.contains(i) {
                images.push(i.clone());
            }
        }
        let new = Swatch {
            material: m.clone(),
            images,
        };
        self.put_swatch(new, at);
    }

    fn put_swatch(&mut self, new: Swatch, at: Option<usize>) {
        let list = &mut self.swatches.list;
        self.panels.paint.swatch = match at.and_then(|i| Some((i, list.get_mut(i)?))) {
            Some((i, old)) => {
                *old = new;
                Some(i)
            }
            None => {
                list.push(new);
                Some(list.len() - 1)
            }
        };
        self.swatches_changed();
    }

    /// Add the swatches of a file, and say how many.
    pub fn import_swatches(&mut self, bytes: &[u8]) {
        let said = match self.swatches.import(bytes) {
            Ok(0) => "Those swatches are all here already.".to_owned(),
            Ok(1) => "1 swatch added.".to_owned(),
            Ok(n) => format!("{n} swatches added."),
            Err(e) => format!("Could not import: {e}."),
        };
        self.status_note(said);
        self.panels.paint.in_model = false;
        self.swatches_changed();
    }
}

/// What was asked of the swatches this frame.
enum Ask {
    Put(Option<usize>),
    Copy(usize),
    Remove(usize),
}

/// The window, over the viewport `area`.
pub(super) fn show(chrome: &mut Chrome, ctx: &Context, area: Rect) {
    if !chrome.panels.materials {
        return;
    }
    let mut p = std::mem::take(&mut chrome.panels);
    let mut ops = Vec::new();
    let mut ask = None;
    let data = &chrome.panel_data;
    let row = match data.brush {
        Brush::Material(id) => data.materials.iter().find(|m| m.id == id).cloned(),
        _ => None,
    };
    let row = row.as_ref();
    let hand = match (row, &data.mix) {
        (Some(m), _) => Hand {
            material: m.material.clone(),
            id: Some(m.id),
        },
        (None, Some(m)) => Hand {
            material: m.clone(),
            id: None,
        },
        (None, None) => {
            let [r, g, b, _] = data.default_colour;
            Hand {
                material: Material::colour("Default", [r, g, b]),
                id: None,
            }
        }
    };
    // The built-in colour the bucket starts with is a mix like any other,
    // so changing it never changes what is painted.
    if matches!(data.brush, Brush::Palette(_)) && data.mix.is_some() {
        ops.push(PanelOp::Material(MaterialOp::Mix(
            hand.material.clone(),
            Some(Vec::new()),
        )));
    }
    if hand.id.is_some() {
        p.paint.swatch = None;
    }
    p.paint.swatch = p.paint.swatch.filter(|i| *i < chrome.swatches.list.len());
    p.paint.dials.follow(hand.rgb());

    let mut close = false;
    egui::Area::new(egui::Id::unique("paint"))
        .order(egui::Order::Middle)
        .default_pos(area.min + vec2(size::GAP, size::GAP))
        .movable(true)
        .constrain(true)
        .show(ctx, |ui| {
            let back = ui.painter().add(Shape::Noop);
            let inner = egui::Frame::new()
                .inner_margin(egui::Margin::same(size::TIMELINE_PAD as i8))
                .show(ui, |ui| {
                    ui.set_width(size::PAINT_WIDTH);
                    close = title(ui);
                    let ball = result(ui, chrome, &p.paint, &hand, row, &mut ops, &mut ask);
                    let drop = swatches(ui, chrome, &mut p.paint, &mut ops, &mut ask);
                    drag(ui, &ball.0, ball.1, &mut p.paint, drop, &mut ask);
                    sections(ui, &mut p, &hand, row, &mut ops);
                });
            let mut shapes = Vec::new();
            emboss::floating(
                &mut shapes,
                inner.response.rect,
                radius::CARD,
                color::SURFACE,
                1.0,
            );
            ui.painter().set(back, Shape::Vec(shapes));
        });
    p.materials = !close;
    chrome.panels = p;
    chrome.balls.sweep();
    match ask {
        Some(Ask::Put(at)) => match hand.id {
            Some(id) => ops.push(PanelOp::KeepSwatch(id, at)),
            None => {
                // A swatch's own images go along with a copy of it.
                let from = chrome.panels.paint.swatch;
                let images = from
                    .and_then(|i| chrome.swatches.list.get(i))
                    .map(|s| s.images.clone())
                    .unwrap_or_default();
                let new = Swatch {
                    material: hand.material,
                    images,
                };
                chrome.put_swatch(new, at);
            }
        },
        Some(Ask::Copy(i)) => {
            let copy = chrome.swatches.list[i].clone();
            chrome.swatches.list.insert(i + 1, copy);
            chrome.swatches_changed();
        }
        Some(Ask::Remove(i)) => {
            chrome.swatches.list.remove(i);
            chrome.panels.paint.swatch = None;
            chrome.swatches_changed();
        }
        None => {}
    }
    chrome.panel_ops.extend(ops);
}

/// The title and the close button. True if closed.
fn title(ui: &mut Ui) -> bool {
    let (rect, _) = ui.allocate_exact_size(
        vec2(ui.available_width(), size::CLOSE_BUTTON),
        Sense::hover(),
    );
    ui.painter().text(
        rect.left_center() + vec2(size::ITEM_GAP, 0.0),
        egui::Align2::LEFT_CENTER,
        "Paint",
        theme::title(),
        color::INK,
    );
    let b = size::CLOSE_BUTTON;
    let close = Rect::from_min_size(pos2(rect.right() - b, rect.top()), vec2(b, b));
    let r = ui.interact(close, ui.scope_id().with("close"), Sense::click());
    if r.hovered() {
        let mut v = Vec::new();
        emboss::inset(&mut v, close, radius::MENU_BUTTON, depth::MENU_INSET);
        ui.painter().extend(v);
    }
    ui.painter().text(
        close.center(),
        egui::Align2::CENTER_CENTER,
        "×",
        theme::title(),
        color::INK,
    );
    r.on_hover_text("Close").clicked()
}

/// The ball of what is in hand, its name, and what changing it does.
/// Returns the ball's response and picture, to drag.
fn result(
    ui: &mut Ui,
    chrome: &mut Chrome,
    w: &Window,
    hand: &Hand,
    row: Option<&MaterialRow>,
    ops: &mut Vec<PanelOp>,
    ask: &mut Option<Ask>,
) -> (Response, egui::TextureId) {
    let picture = row
        .and_then(|m| chrome.image_pictures.get(m.image.as_ref()?))
        .map(egui::TextureHandle::id);
    let own = w.swatch.and_then(|i| chrome.swatches.list.get(i));
    let changed = own.is_some_and(|s| s.material != hand.material);
    let images = own.map(|s| s.images.clone()).unwrap_or_default();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = size::SIDE_GAP;
        let (rect, ball) = ui.allocate_exact_size(
            vec2(size::PAINT_WELL, size::PAINT_WELL),
            Sense::click_and_drag(),
        );
        let mut well = Vec::new();
        emboss::inset(&mut well, rect, radius::CARD, depth::FIELD_WELL);
        ui.painter().extend(well);
        let picture = picture.unwrap_or_else(|| {
            chrome.balls.of(
                ui.ctx(),
                &hand.material,
                &images,
                pixels(ui, size::PAINT_BALL),
            )
        });
        egui::Image::new((picture, vec2(size::PAINT_BALL, size::PAINT_BALL))).paint_at(
            ui,
            Rect::from_center_size(rect.center(), vec2(size::PAINT_BALL, size::PAINT_BALL)),
        );
        let ball = ball
            .on_hover_cursor(egui::CursorIcon::Grab)
            .on_hover_text("Drag into the swatches to keep it, or onto one to replace it");
        ui.vertical(|ui| {
            let name = typed(
                ui,
                "name",
                &hand.material.name,
                "Name",
                ui.available_width(),
                "Its name",
            );
            if let Some(n) = name.filter(|n| !n.trim().is_empty()) {
                let mut m = hand.material.clone();
                m.name = n.trim().to_owned();
                hand.give(ops, m);
            }
            if hand.id.is_some() {
                note(ui, "In the model: changes show everywhere it is used.");
            } else if changed {
                if ui
                    .add(SoftButton::new("Update Swatch").small())
                    .on_hover_text("Change the swatch to this. What is painted stays.")
                    .clicked()
                {
                    *ask = Some(Ask::Put(w.swatch));
                }
            } else {
                note(ui, "Drag the ball into the swatches to keep it.");
            }
        });
        (ball, picture)
    })
    .inner
}

/// The swatches, or the document's materials. Returns where each swatch is
/// and the space around them, to drop on.
fn swatches(
    ui: &mut Ui,
    chrome: &mut Chrome,
    w: &mut Window,
    ops: &mut Vec<PanelOp>,
    ask: &mut Option<Ask>,
) -> (Vec<Rect>, Rect) {
    ui.add_space(size::ITEM_GAP);
    ui.horizontal(|ui| {
        for (model, name) in [(false, "Swatches"), (true, "In Model")] {
            if ui
                .add(SoftButton::new(name).small().selected(w.in_model == model))
                .clicked()
            {
                w.in_model = model;
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if w.in_model {
                let (mats, images) = chrome.panel_data.purge;
                if mats + images > 0
                    && ui
                        .add(SoftButton::new(format!("Purge ({})", mats + images)).small())
                        .on_hover_text(format!(
                            "Remove what is unused: {}",
                            purge_text(mats, images)
                        ))
                        .clicked()
                {
                    ops.push(PanelOp::Material(MaterialOp::Purge));
                }
                return;
            }
            if ui
                .add(SoftButton::new("Export…").small())
                .on_hover_text("Save the swatches as a file, for another computer")
                .clicked()
            {
                ops.push(PanelOp::ExportSwatches);
            }
            if ui
                .add(SoftButton::new("Import…").small())
                .on_hover_text("Add the swatches of a file to these")
                .clicked()
            {
                ops.push(PanelOp::ImportSwatches);
            }
        });
    });
    let mut places = Vec::new();
    let px = pixels(ui, size::SWATCH);
    let area = ui
        .horizontal_wrapped(|ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing = vec2(size::SWATCH_GAP, size::SWATCH_GAP);
            if w.in_model {
                model_swatches(ui, chrome, ops, px);
                return;
            }
            for (i, s) in chrome.swatches.list.iter().enumerate() {
                let picture = chrome.balls.of(ui.ctx(), &s.material, &s.images, px);
                let r = ball_swatch(ui, picture, w.swatch == Some(i))
                    .on_hover_text(format!("{} (right-click for more)", s.material.name));
                places.push(r.rect);
                if r.clicked() {
                    w.swatch = Some(i);
                    pick_swatch(ops, s);
                }
                r.context_menu(|ui| {
                    if ui.button("Edit").clicked() {
                        w.swatch = Some(i);
                        pick_swatch(ops, s);
                    }
                    if ui.button("Replace with the Ball").clicked() {
                        *ask = Some(Ask::Put(Some(i)));
                    }
                    if ui.button("Duplicate").clicked() {
                        *ask = Some(Ask::Copy(i));
                    }
                    if ui.button("Delete").clicked() {
                        *ask = Some(Ask::Remove(i));
                    }
                });
            }
            if ui
                .add(SoftButton::new("+").small())
                .on_hover_text("Add the ball to the swatches")
                .clicked()
            {
                *ask = Some(Ask::Put(None));
            }
        })
        .response
        .rect;

    (places, area.expand(size::SWATCH_GAP))
}

/// Paint with a copy of a swatch.
fn pick_swatch(ops: &mut Vec<PanelOp>, s: &Swatch) {
    ops.push(PanelOp::Material(MaterialOp::Mix(
        s.material.clone(),
        Some(s.images.clone()),
    )));
    ops.push(PanelOp::Tool(PAINT));
}

/// Default and the document's materials.
fn model_swatches(ui: &mut Ui, chrome: &mut Chrome, ops: &mut Vec<PanelOp>, px: usize) {
    let data = &chrome.panel_data;
    let pick = |ops: &mut Vec<PanelOp>, b| ops.push(PanelOp::Material(MaterialOp::Pick(b)));
    let plain = swatch(
        ui,
        theme::srgba(data.default_colour),
        data.brush == Brush::Default,
    );
    if plain.on_hover_text("Default: takes paint off").clicked() {
        pick(ops, Brush::Default);
    }
    for m in &data.materials {
        let chosen = data.brush == Brush::Material(m.id);
        let image = m.image.as_ref().and_then(|i| chrome.image_pictures.get(i));
        let r = match image {
            Some(t) => image_swatch(ui, t.id(), chosen),
            None => {
                let picture = chrome.balls.of(ui.ctx(), &m.material, &[], px);
                ball_swatch(ui, picture, chosen)
            }
        };
        let r = r.on_hover_text(format!(
            "{}{} (right-click for more)",
            m.name,
            if m.used { "" } else { ", not used" }
        ));
        if r.clicked() {
            pick(ops, Brush::Material(m.id));
        }
        r.context_menu(|ui| {
            if ui.button("Add to Swatches").clicked() {
                ops.push(PanelOp::KeepSwatch(m.id, None));
            }
            if ui.button("Duplicate").clicked() {
                ops.push(PanelOp::Material(MaterialOp::Duplicate(m.id)));
            }
            if ui
                .button("Delete")
                .on_hover_text("Faces using it go back to Default")
                .clicked()
            {
                ops.push(PanelOp::Material(MaterialOp::Delete(m.id)));
            }
        });
    }
}

/// The ball dragged to the swatches: onto one, or among them.
fn drag(
    ui: &mut Ui,
    ball: &Response,
    picture: egui::TextureId,
    w: &mut Window,
    (places, area): (Vec<Rect>, Rect),
    ask: &mut Option<Ask>,
) {
    if ball.drag_started() {
        w.in_model = false;
    }
    if !ball.dragged() && !ball.drag_stopped() {
        return;
    }
    let Some(at) = ui.ctx().pointer_latest_pos() else {
        return;
    };
    let over = places.iter().position(|r| r.contains(at));
    if ball.drag_stopped() {
        if area.contains(at) {
            *ask = Some(Ask::Put(over));
        }
        return;
    }
    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    let p = ui.ctx().layer_painter(egui::LayerId::new(
        egui::Order::Tooltip,
        ui.scope_id().with("ball"),
    ));
    if let Some(r) = over
        .map(|i| places[i])
        .or(area.contains(at).then_some(area))
    {
        p.rect_stroke(
            r,
            radius::MENU_BUTTON,
            color::swatch_ring(true),
            egui::StrokeKind::Outside,
        );
    }
    let half = vec2(size::SWATCH, size::SWATCH) * 0.75;
    p.image(
        picture,
        Rect::from_center_size(at, half * 2.0),
        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
        color::UNTINTED,
    );
}

/// The settings of the section shown, over the icons that pick it.
fn sections(
    ui: &mut Ui,
    p: &mut Panels,
    hand: &Hand,
    row: Option<&MaterialRow>,
    ops: &mut Vec<PanelOp>,
) {
    ui.add_space(size::ITEM_GAP);
    let back = ui.painter().add(Shape::Noop);
    let card = egui::Frame::new()
        .inner_margin(egui::Margin::same(size::MENU_PAD as i8))
        .show(ui, |ui| {
            egui::Frame::new()
                .inner_margin(egui::Margin::same(size::MENU_PAD as i8))
                .show(ui, |ui| {
                    ui.set_min_height(size::PAINT_PAGE);
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing = vec2(size::MENU_PAD, size::MENU_PAD);
                    ui.push_id(p.paint.page, |ui| match p.paint.page {
                        0 => colour_page(ui, &mut p.paint, hand, ops),
                        1 => metal_page(ui, &mut p.paint, hand, ops),
                        2 => glass_page(ui, &mut p.paint, hand, ops),
                        3 => film_page(ui, hand, ops),
                        4 => glow_page(ui, hand, ops),
                        _ => more_page(ui, p, hand, row, ops),
                    });
                });
            tabs(ui, &mut p.paint.page, &hand.material);
        });
    let mut v = Vec::new();
    emboss::inset(&mut v, card.response.rect, radius::CARD, depth::FIELD_WELL);
    ui.painter().set(back, Shape::Vec(v));
}

/// The row of icons: the one shown grows into a pill with its name, and a
/// dot marks those in use.
fn tabs(ui: &mut Ui, page: &mut usize, m: &Material) {
    let s = m.surface();
    let used = [
        false,
        s.metalness > 0.0,
        s.glass > 0.0,
        s.film > 0.0,
        s.glow > 0.0,
        s.coat > 0.0 || s.base[3] < 1.0 || m.texture.is_some() || m.bump_image.is_some(),
    ];
    let h = size::PAINT_TAB;
    let pad = (h - size::PAINT_ICON) * 0.5;
    let widths: Vec<f32> = PAGES
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let name =
                ui.painter()
                    .layout_no_wrap(t.name.to_owned(), theme::body_medium(), color::INK);
            let open = if i == *page { 1.0 } else { 0.0 };
            let open = prism_ui::anim::spring(
                ui.ctx(),
                ui.scope_id().with(("tab", i)),
                open,
                spring::SPRING_SNAPPY,
            );
            h + open * (name.size().x + size::MENU_PAD + pad)
        })
        .collect();
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
    let free = row.width() - widths.iter().sum::<f32>();
    let gap = (free / (PAGES.len() - 1) as f32).max(0.0);
    let mut x = row.left();
    for (i, t) in PAGES.iter().enumerate() {
        let rect = Rect::from_min_size(pos2(x, row.top()), vec2(widths[i], h));
        x += widths[i] + gap;
        let r = ui
            .interact(rect, ui.scope_id().with(("page", i)), Sense::click())
            .on_hover_text(t.name);
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t.name));
        if r.clicked() {
            *page = i;
        }
        let shown = i == *page;
        let p = ui.painter().with_clip_rect(rect);
        if shown || r.hovered() {
            let mut v = Vec::new();
            if shown {
                emboss::soft(
                    &mut v,
                    rect.shrink(depth::GROOVE),
                    radius::ROUND,
                    1.0,
                    depth::GROOVE,
                    color::SURFACE,
                );
            } else {
                emboss::inset(&mut v, rect, radius::ROUND, depth::MENU_INSET);
            }
            ui.painter().extend(v);
        }
        let icon = Rect::from_min_size(
            rect.min + vec2(pad, pad),
            vec2(size::PAINT_ICON, size::PAINT_ICON),
        );
        for (layer, c) in &t.icon {
            layer.paint_toned(&p, icon, color::INK, *c);
        }
        if widths[i] > h + 1.0 {
            p.text(
                pos2(icon.right() + size::MENU_PAD, rect.center().y),
                egui::Align2::LEFT_CENTER,
                t.name,
                theme::body_medium(),
                color::INK,
            );
        }
        if used[i] {
            ui.painter().circle_filled(
                rect.right_top() + vec2(-size::PAINT_DOT * 2.0, size::PAINT_DOT * 2.0),
                size::PAINT_DOT,
                color::ACCENT,
            );
        }
    }
}

/// A slider in a row: its name, itself, and the value as `show` writes it.
/// The new value, if it moved.
fn slide(
    ui: &mut Ui,
    name: &str,
    now: f32,
    most: f32,
    rail: Vec<Color32>,
    show: impl Fn(f32) -> String,
) -> Option<f32> {
    let mut x = now;
    ui.horizontal(|ui| {
        ui.set_height(size::PAINT_ROW);
        let (rect, _) =
            ui.allocate_exact_size(vec2(size::PAINT_LABEL, size::PAINT_ROW), Sense::hover());
        ui.painter().text(
            rect.left_center(),
            egui::Align2::LEFT_CENTER,
            name,
            theme::body(),
            color::INK,
        );
        let wide = ui.available_width() - size::PAINT_VALUE - ui.spacing().item_spacing.x;
        let moved = ui
            .add(
                SoftSlider::new(&mut x, 0.0..=most, name)
                    .small(wide)
                    .colours(rail),
            )
            .changed();
        let (rect, _) =
            ui.allocate_exact_size(vec2(size::PAINT_VALUE, size::PAINT_ROW), Sense::hover());
        ui.painter().text(
            rect.right_center(),
            egui::Align2::RIGHT_CENTER,
            show(x),
            theme::mono(),
            color::MUTED,
        );
        moved.then_some(x)
    })
    .inner
}

/// A row for one of the surface's amounts, 0 to 100 %.
fn amount(
    ui: &mut Ui,
    hand: &Hand,
    ops: &mut Vec<PanelOp>,
    name: &str,
    now: f32,
    set: impl FnOnce(&mut Principled, f32),
) {
    if let Some(x) = slide(ui, name, now, 1.0, Vec::new(), percent) {
        hand.change(ops, |s| set(s, (x * 100.0).round() / 100.0));
    }
}

fn percent(x: f32) -> String {
    format!("{:.0}%", x * 100.0)
}

/// Give a surface a screen colour, its opacity kept.
fn tint(s: &mut Principled, rgb: [u8; 3]) {
    let new = Material::colour("", rgb).surface().base;
    s.base[..3].copy_from_slice(&new[..3]);
}

/// What a button of [`made`] does to the material.
type Make<'a> = &'a dyn Fn(&mut Principled);

/// Buttons that each make a well-known material of the one in
/// hand. A mix takes the name too.
fn made(ui: &mut Ui, hand: &Hand, ops: &mut Vec<PanelOp>, list: &[(&str, Make)]) {
    for (name, set) in list {
        if ui.add(SoftButton::new(*name).small()).clicked() {
            let mut m = hand.material.clone();
            set(m.surface_mut());
            if hand.id.is_none() {
                m.name = (*name).to_owned();
            }
            hand.give(ops, m);
        }
    }
}

fn colour_page(ui: &mut Ui, w: &mut Window, hand: &Hand, ops: &mut Vec<PanelOp>) {
    if hand.material.texture.is_some() {
        note(ui, "Its image gives the colour. The image is under More.");
        return;
    }
    let rgb = hand.rgb();
    ui.horizontal(|ui| {
        for (m, name) in Model::ALL {
            if ui
                .add(SoftButton::new(name).small().selected(w.model == m))
                .clicked()
            {
                w.model = m;
            }
        }
        let wide = ui.available_width();
        if let Some(t) = typed(ui, "hex", &colours::hex(rgb), "#rrggbb", wide, "Hex code")
            && let Some(rgb) = colours::from_hex(&t)
        {
            hand.change(ops, |s| tint(s, rgb));
        }
    });
    let v = w.dials.get(w.model);
    for (i, (name, most)) in w.model.parts().iter().enumerate() {
        // The rail shows what the slider would give along it.
        let rail = (0..=12)
            .map(|k| {
                let mut v = v;
                v[i] = most * k as f32 / 12.0;
                if w.model == Model::Hsb && i == 0 {
                    (v[1], v[2]) = (100.0, 100.0);
                }
                let [r, g, b] = colours::colour(w.model, v);
                theme::srgba([r, g, b, 255])
            })
            .collect();
        if let Some(x) = slide(ui, name, v[i], *most, rail, |x| format!("{x:.0}")) {
            let mut v = v;
            v[i] = x;
            let rgb = w.dials.set(w.model, v);
            hand.change(ops, |s| tint(s, rgb));
        }
    }
    let s = hand.material.surface();
    amount(ui, hand, ops, "Roughness", s.roughness, |s, x| {
        s.roughness = x
    });
}

/// A row that turns the colour's hue.
fn hue(ui: &mut Ui, name: &str, w: &mut Window, hand: &Hand, ops: &mut Vec<PanelOp>) {
    let [h, s, b, _] = w.dials.get(Model::Hsb);
    let rail = (0..=12)
        .map(|k| {
            let v = [k as f32 * 30.0, s.max(35.0), b.max(80.0), 0.0];
            let [r, g, b] = colours::colour(Model::Hsb, v);
            theme::srgba([r, g, b, 255])
        })
        .collect();
    if let Some(h) = slide(ui, name, h, 360.0, rail, |x| format!("{x:.0}°")) {
        // A grey has no hue to turn: it takes some colour.
        let s = if s < 5.0 { 35.0 } else { s };
        let rgb = w.dials.set(Model::Hsb, [h, s, b, 0.0]);
        hand.change(ops, |s| tint(s, rgb));
    }
}

fn metal_page(ui: &mut Ui, w: &mut Window, hand: &Hand, ops: &mut Vec<PanelOp>) {
    let metal = |rgb: [u8; 3], rough: f32| {
        move |s: &mut Principled| {
            tint(s, rgb);
            (s.metalness, s.roughness, s.glass, s.glow) = (1.0, rough, 0.0, 0.0);
        }
    };
    ui.horizontal(|ui| {
        made(
            ui,
            hand,
            ops,
            &[
                ("Steel", &metal([0xc9, 0xcc, 0xd1], 0.3)),
                ("Gold", &metal([0xf2, 0xc0, 0x63], 0.2)),
                ("Copper", &metal([0xe0, 0x8f, 0x6d], 0.22)),
                ("Aluminium", &metal([0xdf, 0xe2, 0xe6], 0.45)),
            ],
        );
    });
    let s = hand.material.surface();
    amount(ui, hand, ops, "Metallic", s.metalness, |s, x| {
        s.metalness = x;
        if x > 0.0 {
            s.glass = 0.0;
        }
    });
    if hand.material.texture.is_none() {
        hue(ui, "Metal colour", w, hand, ops);
    }
    amount(ui, hand, ops, "Roughness", s.roughness, |s, x| {
        s.roughness = x
    });
    let shown = |x: f32| match prism_doc::material::grain_size(x) * 1000.0 {
        _ if x == 0.0 => "none".to_owned(),
        mm if mm < 10.0 => format!("{mm:.1}mm"),
        mm => format!("{mm:.0}mm"),
    };
    if let Some(x) = slide(ui, "Grain size", s.grain, 1.0, Vec::new(), shown) {
        hand.change(ops, |s| s.grain = (x * 100.0).round() / 100.0);
    }
}

/// Glass from now on, clear unless it was glass already.
fn to_glass(s: &mut Principled) {
    if s.glass == 0.0 {
        s.roughness = 0.0;
        s.glass = 1.0;
    }
    (s.metalness, s.glow) = (0.0, 0.0);
}

fn glass_page(ui: &mut Ui, w: &mut Window, hand: &Hand, ops: &mut Vec<PanelOp>) {
    let s = hand.material.surface();
    ui.horizontal(|ui| {
        let on = s.glass > 0.0;
        if ui
            .add(SoftButton::new("Glass").small().selected(on))
            .on_hover_text(if on {
                "Back to paint"
            } else {
                "Clear glass in this colour"
            })
            .clicked()
        {
            hand.change(ops, |s| {
                if on {
                    (s.glass, s.roughness) = (0.0, Principled::default().roughness);
                } else {
                    to_glass(s);
                }
            });
        }
        made(
            ui,
            hand,
            ops,
            &[
                ("Frosted", &|s: &mut Principled| {
                    to_glass(s);
                    s.roughness = 0.4;
                }),
                ("Diamond", &|s: &mut Principled| {
                    to_glass(s);
                    tint(s, [255, 255, 255]);
                    (s.ior, s.roughness) = (2.42, 0.0);
                }),
            ],
        );
    });
    if hand.material.texture.is_none() {
        let [h, sat, b, _] = w.dials.get(Model::Hsb);
        if let Some(x) = slide(ui, "Tint", sat / 100.0, 1.0, Vec::new(), percent) {
            let rgb = w.dials.set(Model::Hsb, [h, x * 100.0, b, 0.0]);
            hand.change(ops, |s| {
                to_glass(s);
                tint(s, rgb);
            });
        }
        hue(ui, "Tint colour", w, hand, ops);
    }
    let frost = if s.glass > 0.0 { s.roughness } else { 0.0 };
    amount(ui, hand, ops, "Frost", frost, |s, x| {
        to_glass(s);
        s.roughness = x;
    });
    let index = |x: f32| format!("{:.2}", 1.0 + x);
    if let Some(x) = slide(ui, "Bends light", s.ior - 1.0, 1.5, Vec::new(), index) {
        hand.change(ops, |s| {
            to_glass(s);
            s.ior = ((1.0 + x) * 100.0).round() / 100.0;
        });
    }
}

fn film_page(ui: &mut Ui, hand: &Hand, ops: &mut Vec<PanelOp>) {
    let film =
        |film: f32, shift: f32| move |s: &mut Principled| (s.film, s.film_shift) = (film, shift);
    ui.horizontal(|ui| {
        for (name, set) in [
            ("None", film(0.0, 0.0)),
            ("Pearl", film(0.4, 0.2)),
            ("Soap", film(0.8, 0.5)),
            ("Beetle", film(1.0, 0.3)),
        ] {
            if ui.add(SoftButton::new(name).small()).clicked() {
                hand.change(ops, set);
            }
        }
    });
    let s = hand.material.surface();
    amount(ui, hand, ops, "Strength", s.film, |s, x| s.film = x);
    // The rail shows the colour seen head on.
    let rail = (0..=24)
        .map(|k| {
            let c = prism_doc::material::film(1.0, k as f32 / 24.0);
            let [r, g, b] =
                c.map(|c| (prism_doc::material::linear_to_srgb(c) * 255.0).round() as u8);
            theme::srgba([r, g, b, 255])
        })
        .collect();
    if let Some(x) = slide(ui, "Tint shift", s.film_shift, 1.0, rail, percent) {
        hand.change(ops, |s| {
            s.film_shift = (x * 200.0).round() / 200.0;
            if s.film == 0.0 {
                s.film = 0.8;
            }
        });
    }
    note(ui, "Goes over paint, metal or glass. Strongest on metal.");
}

fn glow_page(ui: &mut Ui, hand: &Hand, ops: &mut Vec<PanelOp>) {
    let s = hand.material.surface();
    // The slider runs with the root: fine at the dim end, up to 100.
    let shown = |x: f32| match x * x {
        g if g < 10.0 => format!("{g:.1}"),
        g => format!("{g:.0}"),
    };
    let now = s.glow.max(0.0).sqrt();
    if let Some(x) = slide(ui, "Brightness", now, 10.0, Vec::new(), shown) {
        hand.change(ops, |s| {
            s.glow = (x * x * 100.0).round() / 100.0;
            if s.glow > 0.0 {
                s.glass = 0.0;
            }
        });
    }
    note(
        ui,
        "Glows in its own colour, and lights what is near it in the render. 1 is as bright as white in the sun; a lamp in a room needs 10 or more.",
    );
    if s.emission.is_some()
        && ui
            .add(SoftButton::new("Glow in Its Own Colour").small())
            .on_hover_text("It glows in another colour now")
            .clicked()
    {
        hand.change(ops, |s| s.emission = None);
    }
}

/// See-through, clear coat, and its images.
fn more_page(
    ui: &mut Ui,
    p: &mut Panels,
    hand: &Hand,
    row: Option<&MaterialRow>,
    ops: &mut Vec<PanelOp>,
) {
    let s = hand.material.surface();
    amount(ui, hand, ops, "Opacity", s.base[3], |s, x| s.base[3] = x);
    amount(ui, hand, ops, "Clear coat", s.coat, |s, x| s.coat = x);
    if s.coat > 0.0 {
        amount(ui, hand, ops, "Coat rough", s.coat_roughness, |s, x| {
            s.coat_roughness = x
        });
    }
    let Some(m) = row else {
        if ui
            .add(SoftButton::new("New from Image…").small())
            .on_hover_text("A PNG or JPEG; you can also drop one on the window")
            .clicked()
        {
            ops.push(PanelOp::LoadImage(ImageTo::New));
        }
        note(
            ui,
            "To give this one an image, paint with it first, then pick it under In Model.",
        );
        return;
    };
    texture(ui, p, m, ops);
    if m.texture.is_some() || m.bump_image.is_some() {
        amount(ui, hand, ops, "Bump", s.bump, |s, x| s.bump = x);
    }
    ui.horizontal_wrapped(|ui| {
        let own = m.bump_image.is_some();
        let label = if own {
            "Replace Bump Image…"
        } else {
            "Bump Image…"
        };
        if ui
            .add(SoftButton::new(label).small())
            .on_hover_text("A PNG or JPEG whose white parts stand out and black parts lie deep")
            .clicked()
        {
            ops.push(PanelOp::LoadImage(ImageTo::Bump(m.id)));
        }
        if own
            && ui
                .add(SoftButton::new("Remove Bump Image").small())
                .clicked()
        {
            ops.push(PanelOp::Material(MaterialOp::RemoveBump(m.id)));
        }
    });
}

/// What Purge Unused removes, in words.
fn purge_text(mats: usize, images: usize) -> String {
    let n = |k: usize, one: &str, many: &str| format!("{k} {}", if k == 1 { one } else { many });
    match (mats, images) {
        (m, 0) => n(m, "material", "materials"),
        (0, i) => n(i, "image", "images"),
        (m, i) => format!(
            "{} and {}",
            n(m, "material", "materials"),
            n(i, "image", "images")
        ),
    }
}

/// The chosen material's texture: load or replace its image, its size in
/// the model (the shape kept unless unlocked), or remove it.
fn texture(ui: &mut Ui, p: &mut Panels, m: &MaterialRow, ops: &mut Vec<PanelOp>) {
    ui.add_space(size::MENU_PAD);
    if m.texture.is_none() {
        caption(ui, "Texture: none");
        if ui
            .add(SoftButton::new("Load Image…").small())
            .on_hover_text("A PNG or JPEG, repeated to fill each face")
            .clicked()
        {
            ops.push(PanelOp::LoadImage(ImageTo::Texture(m.id)));
        }
    }
    // The bump image shares the texture's size, or has it alone.
    let Some(t) = m.texture.as_ref().or(m.bump_image.as_ref()) else {
        return;
    };
    let what = if m.texture.is_some() {
        "Texture"
    } else {
        "Bump image"
    };
    caption(
        ui,
        &format!("{what}: {} × {} pixels", t.pixels[0], t.pixels[1]),
    );
    let text = match &mut p.texture_text {
        Some((id, x)) if *id == m.id => x,
        _ => {
            p.texture_text = Some((m.id, t.size_text.clone()));
            &mut p.texture_text.as_mut().expect("set").1
        }
    };
    let mut typed = None;
    egui::Grid::new("texture size").show(ui, |ui| {
        for (k, label) in ["Width", "Height"].into_iter().enumerate() {
            ui.label(label);
            let resp = field(ui, &mut text[k], label, 120.0);
            if resp.lost_focus() && text[k].trim() != t.size_text[k] {
                typed = Some((k, text[k].clone()));
            }
            ui.end_row();
        }
    });
    if let Some((k, text)) = typed {
        ops.push(PanelOp::Material(MaterialOp::TextureSize {
            id: m.id,
            text,
            height: k == 1,
            keep_shape: !p.texture_free_shape,
        }));
        p.texture_text = None;
    } else if !ui.memory(|mem| mem.focused().is_some())
        && p.texture_text
            .as_ref()
            .is_some_and(|(_, x)| *x != t.size_text)
    {
        // The size changed elsewhere (undo, the other side): follow it.
        p.texture_text = None;
    }
    let mut keep = !p.texture_free_shape;
    if ui
        .add(prism_ui::widgets::SoftToggle::new(&mut keep, "Keep shape"))
        .changed()
    {
        p.texture_free_shape = !keep;
    }
    if m.texture.is_none() {
        return;
    }
    ui.horizontal_wrapped(|ui| {
        if ui.add(SoftButton::new("Replace Image…").small()).clicked() {
            ops.push(PanelOp::LoadImage(ImageTo::Texture(m.id)));
        }
        if ui
            .add(SoftButton::new("Remove Texture").small())
            .on_hover_text("Back to its colour")
            .clicked()
        {
            ops.push(PanelOp::Material(MaterialOp::RemoveTexture(m.id)));
        }
    });
}

fn caption(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).color(color::MUTED));
}

/// A line of help.
fn note(ui: &mut Ui, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).font(theme::small()).color(color::MUTED)).wrap());
}

/// A picture's pixels for so many points on this screen.
fn pixels(ui: &Ui, points: f32) -> usize {
    (points * ui.ctx().pixels_per_point()).ceil() as usize
}

#[cfg(test)]
mod tests {
    use super::*;
    use prism_doc::material::IOR;

    /// Every section draws, for a mix, with either list, and the bucket's
    /// first colour becomes a mix.
    #[test]
    fn every_section_draws() {
        let mut c = Chrome::with_keymap(
            crate::chrome::Platform::Windows,
            crate::chrome::Keymap::from_preset(
                crate::chrome::Preset::SketchUp,
                &crate::chrome::Registry::new(),
            ),
        );
        c.run("tool.paint", crate::chrome::Source::Menu);
        c.panel_data.mix = Some(Material::colour("Red", [200, 30, 30]));
        let ctx = Context::default();
        theme::install(&ctx);
        for page in 0..PAGES.len() * 2 {
            c.panels.paint.page = page % PAGES.len();
            c.panels.paint.in_model = page >= PAGES.len();
            let mut out = ctx.run_ui(Default::default(), |ui| {
                let area = Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 900.0));
                show(&mut c, ui.ctx(), area);
            });
            out.textures_delta.clear();
            assert!(c.panels.materials, "still open");
        }
        assert!(matches!(
            c.panel_ops[0],
            PanelOp::Material(MaterialOp::Mix(..))
        ));
    }

    /// Glass starts clear, and frost set after that stays.
    #[test]
    fn glass_starts_clear() {
        let mut s = Principled::default();
        assert!(s.roughness > 0.0);
        to_glass(&mut s);
        assert_eq!((s.glass, s.roughness), (1.0, 0.0));
        s.roughness = 0.3;
        to_glass(&mut s);
        assert_eq!((s.roughness, s.ior), (0.3, IOR));
    }
}
