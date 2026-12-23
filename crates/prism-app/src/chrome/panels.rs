//! Window > Outliner, Entity Info and Tags (Groups & Components part 3).
//! The app hands the rows in each frame and passes the requests on to the
//! session.

use std::collections::BTreeSet;

use egui::{Context, RichText, Ui};
use prism_doc::{InstanceId, TagId};
use prism_tools::{EntityInfo, OutlineRow};
use prism_ui::theme::{self, color, size};
use prism_ui::widgets::{SideCard, SideCardResponse, SoftButton, field};

use super::Chrome;

/// Where a loaded image goes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum ImageTo {
    /// Onto a new material.
    #[default]
    New,
    /// A material's texture, or its bump.
    Texture(prism_topo::MaterialId),
    Bump(prism_topo::MaterialId),
    /// The sky (the Lights window).
    Sky,
}

/// What the panels ask the session to do.
#[derive(Clone, Debug, PartialEq)]
pub enum PanelOp {
    /// The Timelapse window (brief 60).
    Timelapse(prism_tools::session::TimelapseOp),
    /// The Inspector's name field was left with Esc: a component just
    /// made keeps its default name (brief 50 part 1).
    NameCancelled,
    Select(Vec<InstanceId>),
    /// A live feature in the Outliner: the group's path (empty for the top
    /// level) and its index.
    SelectFeature(Vec<InstanceId>, usize),
    Open(Vec<InstanceId>),
    /// The Outliner's drag: a group into another (the top level for none).
    MoveInto(Vec<InstanceId>, Vec<InstanceId>),
    Hide(InstanceId, bool),
    Name(InstanceId, String),
    /// A component's glue settings, from Entity Info (brief 62 part A).
    Glue(prism_doc::DefId, Option<prism_doc::Glue>),
    Tag(prism_tools::TagOp),
    /// The Inspector: a field's key and what was typed or picked.
    Inspect(String, String),
    /// A field's text changed while it has the keys: show the result.
    InspectPreview(String, String),
    /// The field was left: the preview goes.
    InspectPreviewEnd,
    /// Model Health: select a row's items, or run its fix.
    HealthSelect(&'static str),
    HealthFix(&'static str),
    /// The Solids window: select a solid, or heal.
    SolidSelect(prism_tools::session::SolidOf),
    Heal,
    /// View Settings: the new view style.
    View(prism_view::ViewStyle),
    /// View Settings: a saved style picked, kept, renamed or deleted.
    Style(StyleOp),
    /// The Materials window.
    Material(prism_tools::session::MaterialOp),
    LoadImage(ImageTo),
    /// The Paint window: put a material of the document in the swatches
    /// (in place of one), or import or export the set.
    KeepSwatch(prism_topo::MaterialId, Option<usize>),
    ImportSwatches,
    ExportSwatches,
    /// Pick a tool.
    Tool(&'static str),
    /// The Lights window.
    Light(prism_tools::session::LightOp),
    /// Changed render settings, and which.
    Render(prism_doc::RenderSettings, &'static str),
    /// Focus the Render View on a place in the picture (0 to 1 across and
    /// down; its width over its height).
    Focus([f64; 2], f64),
    /// Render Image.
    RenderImage,
    /// The Fillet window: its kind, or its size as typed.
    Round(prism_tools::session::RoundOp),
    RoundSize(String),
    /// The Sweep window.
    Sweep(prism_tools::session::SweepOp),
    /// The Shell / Thicken window: a change, or its thickness as typed.
    Shell(prism_tools::session::ShellSet),
    ShellSize(String),
    /// The Loft window.
    Loft(prism_tools::session::LoftOp),
    /// The Bend / Twist / Taper window's kind.
    Deform(prism_ops::deform::DeformKind),
    /// The Wheel Designer window: a change, or a field's text.
    Wheel(prism_tools::session::WheelOp),
    WheelText(prism_tools::session::WheelField, String),
    Fit(prism_tools::session::FitOp),
    FitHelper(prism_tools::session::FitHelperOp),
    Soften(prism_tools::session::SoftenOp),
    FitText(prism_tools::session::ProfileField, String),
    /// The Text window: a change to its settings.
    Text(prism_tools::session::TextSet),
    Array(prism_tools::session::ArraySet),
    /// The Hole window: a kind, the through switch, or a size as typed.
    Hole(prism_tools::session::HoleSet),
    /// The Draft Angle window: the angle as typed.
    Draft(prism_tools::session::DraftSet),
    /// The joint island: a bound as typed, or Remove Joint.
    JointBound(prism_tools::session::JointIslandSet),
    JointRemove,
    /// A Go To button of Sweep Motion Range's findings.
    SweepGoTo(usize),
    /// The Primitives window: a kind, or a size as typed.
    Prim(prism_tools::session::PrimSet),
    /// The Align window: a cell of its grid in a plane.
    Align {
        plane: usize,
        col: usize,
        row: usize,
    },
    /// The Distribute window: along red (0), green (1) or blue (2).
    Distribute(usize),
}

/// The panels' data, set by the app each frame.
/// What the style gallery asks for (View & Materials Polish part 1).
#[derive(Clone, Debug, PartialEq)]
pub enum StyleOp {
    Pick(String),
    Update,
    SaveNew,
    Reset,
    Rename(String, String),
    Delete(String),
}

#[derive(Clone, Debug, Default)]
pub struct PanelData {
    pub outline: Vec<OutlineRow>,
    /// The live features of the loose geometry at the top level.
    pub top_features: Vec<prism_tools::session::FeatureItem>,
    pub info: Option<EntityInfo>,
    /// The Inspector window's fields.
    pub inspector: prism_tools::session::Inspector,
    /// Tag id, name, shown, instances on it.
    pub tags: Vec<(TagId, String, bool, usize)>,
    /// Model Health's rows (computed when the model changes while open).
    pub health: Vec<prism_tools::HealthRow>,
    /// The Solids window's rows (computed when the model changes while open).
    pub solids: Vec<prism_tools::session::SolidRow>,
    /// View Settings' style.
    pub view: prism_view::ViewStyle,
    /// View Settings' styles, in the order shown (while it is open);
    /// whether the view differs from its style, and whether that style
    /// is the document's version of a built-in one.
    pub styles: Vec<String>,
    pub style_changed: bool,
    pub style_overridden: bool,
    pub lights: prism_tools::session::LightsPanel,
    pub render: prism_doc::RenderSettings,
    /// The viewport in pixels, the file Render Image would make, and
    /// whether it is at work.
    pub render_px: [u32; 2],
    pub render_next: Option<String>,
    pub rendering: bool,
    /// The Materials window: the document's materials, the Paint Bucket's
    /// brush, and Default's colour (the style's front colour).
    pub materials: Vec<prism_tools::session::MaterialRow>,
    /// The materials and images Purge Unused would remove.
    pub purge: (usize, usize),
    pub brush: prism_tools::session::Brush,
    /// What the brush holds that the document does not have.
    pub mix: Option<prism_doc::Material>,
    pub default_colour: [u8; 4],
    /// The Fillet window (while its tool is active).
    pub round: Option<prism_tools::session::RoundPanel>,
    /// The Sweep window (while a sweep waits or was just made).
    pub sweep: Option<prism_tools::session::SweepInfo>,
    /// The Timelapse window's state (brief 60).
    pub timelapse: prism_tools::session::TimelapsePanel,
    /// The Shell / Thicken window (while its tool is active).
    pub shell: Option<prism_tools::session::ShellPanel>,
    /// The Loft window (while its tool is active).
    pub loft: Option<prism_tools::session::LoftPanel>,
    /// The Text window (while its tool is active).
    pub text: Option<prism_tools::session::TextPanel>,
    /// The Array window (while its tool is active).
    pub array: Option<prism_tools::session::ArrayPanel>,
    /// The Hole window (while its tool is active).
    pub hole: Option<prism_tools::session::HolePanel>,
    /// The Wheel Designer window (brief 57 part 4).
    pub wheel: prism_tools::session::WheelPanel,
    pub fit: prism_tools::session::FitPanel,
    pub fit_helper: prism_tools::session::FitHelperPanel,
    pub soften: prism_tools::session::SoftenPanel,
    /// The Draft Angle window (while its tool is active).
    pub draft: Option<prism_tools::session::DraftPanel>,
    /// The Bend / Twist / Taper window (while its tool is active).
    pub deform: Option<prism_tools::session::DeformPanel>,
    /// The Primitives window (while its tool is active).
    pub prim: Option<prism_tools::session::PrimPanel>,
    /// How many groups are selected (the Align and Distribute windows).
    pub groups: usize,
    /// The bottom-centre joint island (while a Hinge/Slide tool is
    /// active, or an existing joint is selected).
    pub joint_island: Option<prism_tools::session::JointIsland>,
}

/// Which panels are open, and text being edited.
#[derive(Clone, Debug, Default)]
pub struct Panels {
    pub outliner: bool,
    /// The Outliner's search text and filters (brief 62).
    pub outline_filter: prism_tools::session::OutlineFilter,
    /// The groups whose Features row is open in the Outliner (empty path
    /// for the top level).
    pub features_open: std::collections::BTreeSet<Vec<InstanceId>>,
    /// Help > Tool Hint Panel.
    pub hints: bool,
    /// Help > Developer > Feel Panel.
    pub feel: bool,
    pub info: bool,
    /// The Inspector window, the field being typed in, and why the last
    /// edit was refused.
    pub inspector: bool,
    pub inspector_edit: Option<(String, String)>,
    pub inspector_error: Option<String>,
    /// The Inspector field to put the keys in next frame, with its text
    /// selected (a component just made asks for its name).
    pub inspector_focus: Option<String>,
    pub tags: bool,
    pub health: bool,
    /// The Solids window (Solid > Validate and Heal), and what the last
    /// Heal did.
    pub solids: bool,
    pub healed: Option<String>,
    /// View Settings.
    pub view: bool,
    /// The Materials window, and the chosen material's name being edited.
    pub materials: bool,
    pub paint: super::materials::Window,
    /// The Lights window, and the picked lamp's name and sizes being typed.
    pub lights: bool,
    /// Render Settings.
    pub render: bool,
    /// Pick Focus was pressed: a click in the Render View sets it.
    pub focusing: bool,
    pub light_name: Option<(prism_doc::LightId, String)>,
    pub light_size: Option<(prism_tools::session::LightField, String)>,
    /// View Settings: the shown document style's name being typed.
    pub style_name: Option<(String, String)>,
    /// The chosen material's texture width and height being typed.
    pub texture_text: Option<(prism_topo::MaterialId, [String; 2])>,
    /// Typing a texture's width leaves its height alone (the shape is
    /// kept by default).
    pub texture_free_shape: bool,
    /// On the web, the image being picked is for this material (or a new
    /// one); it arrives a few frames later.
    pub image_for: Option<ImageTo>,
    /// The Fillet window (shown only with its tool), and its size field
    /// while it is being typed in.
    pub fillet: bool,
    pub fillet_size: Option<String>,
    /// The Timelapse window (brief 60).
    pub timelapse: bool,
    /// The Shell / Thicken window (shown only with its tool), and its
    /// thickness field while it is being typed in.
    pub shell: bool,
    pub shell_size: Option<String>,
    /// The Sweep window closed by hand (until the next sweep), and its
    /// fields while being typed in.
    pub sweep_closed: bool,
    pub sweep_twist: Option<String>,
    pub sweep_scale: Option<String>,
    /// The Loft window (shown only with its tool).
    pub loft: bool,
    /// The Text window (shown only with its tool), and its fields while
    /// they are being typed in.
    pub text: bool,
    pub text_words: Option<String>,
    pub text_height: Option<String>,
    pub text_depth: Option<String>,
    /// The Array window (shown only with its tool), and its fields while
    /// they are being typed in.
    pub array: bool,
    pub array_count: Option<String>,
    pub array_spacing: Option<String>,
    pub array_angle: Option<String>,
    /// The Primitives window (shown only with its tool), and the size
    /// being typed (its key and text).
    pub hole: bool,
    pub hole_typing: Option<(&'static str, String)>,
    pub draft: bool,
    pub draft_typing: Option<String>,
    /// The Bend / Twist / Taper window (shown only with its tool).
    pub deform: bool,
    /// The joint island's own field being typed: which bound (true for
    /// max), and the text.
    pub joint_typing: Option<(bool, String)>,
    pub prim: bool,
    pub prim_typing: Option<(&'static str, String)>,
    /// The Align and Distribute windows, and the plane the Align grid is
    /// seen from (0 front, 1 side, 2 top).
    pub align: bool,
    pub distribute: bool,
    pub align_plane: usize,
    /// The Wheel Designer window, and the field being typed in.
    pub wheel: bool,
    pub wheel_typing: Option<(prism_tools::session::WheelField, String)>,
    /// The Tolerance window (Fit & Mechanisms part 4).
    pub fit: bool,
    pub fit_typing: Option<(prism_tools::session::ProfileField, String)>,
    /// The Fit Helper window (part 5).
    pub fit_helper: bool,
    /// The Soften Edges window (Drawing & Edit Polish part 3).
    pub soften: bool,
    /// Model Health's problems not drawn in the model (its switch off).
    pub health_marks_off: bool,
    /// The name field in Entity Info, and which instance it is for.
    pub name_edit: Option<(InstanceId, String)>,
    /// The tag field in Entity Info, and which instance it is for.
    pub info_tag: Option<(InstanceId, String)>,
    /// A tag being renamed.
    pub tag_edit: Option<(TagId, String)>,
    /// A new tag's name being typed (Add tag), and whether it still has to
    /// take the keys.
    pub tag_new: Option<String>,
    pub tag_new_focus: bool,
    /// Why the last tag change was refused.
    pub tag_error: Option<String>,
    /// The side windows folded to their titles.
    pub folded: BTreeSet<&'static str>,
}

impl Panels {
    pub fn any_open(&self) -> bool {
        self.timelapse
            || self.outliner
            || self.hints
            || self.feel
            || self.info
            || self.inspector
            || self.tags
            || self.health
            || self.solids
            || self.view
            || self.lights
            || self.render
            || self.align
            || self.distribute
            || self.wheel
            || self.fit
            || self.fit_helper
            || self.soften
    }
}

pub(super) fn show(chrome: &mut Chrome, ctx: &Context) {
    let Some(rect) = chrome.side_rect else {
        return;
    };
    let data = chrome.panel_data.clone();
    let style_pictures = chrome.style_pictures.clone();
    let mut p = chrome.panels.clone();
    let mut prefs = chrome.prefs.clone();
    let mut ops = Vec::new();
    egui::Area::new(egui::Id::unique("side-column"))
        .order(egui::Order::Middle)
        .fixed_pos(rect.min)
        .show(ctx, |ui| {
            // The whole column, every frame: the app redraws only on change,
            // so a size taken from the last frame would cut new cards off.
            ui.set_min_size(rect.size());
            ui.set_max_size(rect.size());
            egui::ScrollArea::vertical()
                .max_height(rect.height())
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.set_width(rect.width());
                    if chrome.active_tool == prism_tools::session::FILLET {
                        super::fillet::card(ui, &mut p, &data, &mut ops);
                    }
                    if chrome.active_tool == prism_tools::session::SHELL {
                        super::shell::card(ui, &mut p, &data, &mut ops);
                    }
                    if chrome.active_tool == prism_tools::session::LOFT {
                        super::loft::card(ui, &mut p, &data, &mut ops);
                    }
                    if chrome.active_tool == prism_tools::session::ARRAY_TOOL {
                        super::arraying::card(ui, &mut p, &data, &mut ops);
                    }
                    if chrome.active_tool == prism_tools::session::HOLE_TOOL {
                        super::holing::card(ui, &mut p, &data, &mut ops);
                    }
                    if chrome.active_tool == prism_tools::session::DRAFT_TOOL {
                        super::drafting::card(ui, &mut p, &data, &mut ops);
                    }
                    if chrome.active_tool == prism_tools::session::DEFORM_TOOL {
                        super::deforming::card(ui, &mut p, &data, &mut ops);
                    }
                    if chrome.active_tool == prism_tools::session::PRIM_TOOL {
                        super::primitives::card(ui, &mut p, &data, &mut ops);
                    }
                    if chrome.active_tool == prism_tools::session::TEXT_TOOL {
                        super::texting::card(ui, &mut p, &data, &mut ops);
                    }
                    super::sweep::card(ui, &mut p, &data, &mut ops);
                    super::timelapse::card(ui, &mut p, &data, &mut ops);
                    super::placing::align_card(ui, &mut p, &data, &mut ops);
                    super::wheels::card(ui, &mut p, &data, &mut ops);
                    super::fitting::card(ui, &mut p, &data, &mut ops);
                    super::fit_helper::card(ui, &mut p, &data, &mut ops);
                    super::softening::card(ui, &mut p, &data, &mut ops);
                    super::placing::distribute_card(ui, &mut p, &data, &mut ops);
                    super::hints::card(chrome, ui, &mut p);
                    super::feel::card(ui, &mut p, &mut prefs);
                    super::inspector::card(ui, &mut p, &data, &mut ops);
                    info(ui, &mut p, &data, &mut ops);
                    super::lights::card(ui, &mut p, &data, &mut ops);
                    super::render_settings::card(ui, &mut p, &data, &mut prefs, &mut ops);
                    outliner(ui, &mut p, &data, &mut ops);
                    super::components::card(chrome, ui, &mut p.folded);
                    tags(ui, &mut p, &data, &mut ops);
                    health(ui, &mut p, &data, &mut ops);
                    solids(ui, &mut p, &data, &mut ops);
                    view(ui, &mut p, &data, &style_pictures, &mut prefs, &mut ops);
                    // Room for the last card's shadow.
                    ui.add_space(size::GAP);
                });
        });
    chrome.panels = p;
    super::prefs::set(chrome, prefs);
    chrome.panel_ops.extend(ops);
}

/// After a side window's card: fold or unfold it, and space before the
/// next. Returns true if it was closed.
pub(super) fn after_card(
    ui: &mut Ui,
    folded: &mut BTreeSet<&'static str>,
    name: &'static str,
    r: SideCardResponse,
) -> bool {
    if r.toggle && !folded.remove(name) {
        folded.insert(name);
    }
    ui.add_space(size::SIDE_GAP);
    r.close
}

/// A body's live features: one "Features" row that opens to list them.
fn features_rows(
    ui: &mut Ui,
    p: &mut Panels,
    path: &[InstanceId],
    depth: usize,
    items: &[prism_tools::session::FeatureItem],
    ops: &mut Vec<PanelOp>,
) {
    if items.is_empty() {
        return;
    }
    let open = p.features_open.contains(path);
    ui.horizontal(|ui| {
        ui.add_space(depth as f32 * 14.0);
        let head = format!(
            "{} Features ({})",
            if open { "-" } else { "+" },
            items.len()
        );
        let any = items.iter().any(|i| i.selected);
        let color = if any { color::ACCENT } else { color::MUTED };
        if ui
            .add(egui::Label::new(RichText::new(head).color(color)).sense(egui::Sense::click()))
            .clicked()
        {
            if open {
                p.features_open.remove(path);
            } else {
                p.features_open.insert(path.to_vec());
            }
        }
    });
    if !open {
        return;
    }
    for (i, item) in items.iter().enumerate() {
        ui.horizontal(|ui| {
            ui.add_space((depth + 1) as f32 * 14.0);
            let text = RichText::new(&item.label).color(if item.broken {
                color::WARN
            } else if item.selected {
                color::ACCENT
            } else {
                color::INK
            });
            if ui
                .add(egui::Label::new(text).sense(egui::Sense::click()))
                .clicked()
            {
                ops.push(PanelOp::SelectFeature(path.to_vec(), i));
            }
        });
    }
}

/// An Outliner row being dragged: its path (egui's drag and drop payload).
#[derive(Clone, Debug)]
struct OutlineDrag(Vec<InstanceId>);

fn outliner(ui: &mut Ui, p: &mut Panels, data: &PanelData, ops: &mut Vec<PanelOp>) {
    if !p.outliner {
        return;
    }
    let rows = prism_tools::session::filter_outline(&data.outline, &p.outline_filter);
    let r = SideCard::new("Outliner")
        .subtitle(match data.outline.len() {
            0 => "No groups yet".to_owned(),
            1 => "1 group or component".to_owned(),
            n => format!("{n} groups and components"),
        })
        .show(ui, p.folded.contains("Outliner"), |ui| {
            // Search and filters (brief 62).
            let f = &mut p.outline_filter;
            field(ui, &mut f.text, "Search", 200.0);
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add(
                        SoftButton::new("Components")
                            .small()
                            .selected(f.components_only),
                    )
                    .clicked()
                {
                    f.components_only = !f.components_only;
                }
                if ui
                    .add(SoftButton::new("Hidden").small().selected(f.hidden_only))
                    .clicked()
                {
                    f.hidden_only = !f.hidden_only;
                }
                for (id, name, _, _) in &data.tags {
                    let on = f.tag == Some(*id);
                    if ui.add(SoftButton::new(name).small().selected(on)).clicked() {
                        f.tag = (!on).then_some(*id);
                    }
                }
            });
            ui.add_space(size::MENU_PAD);
            // While a row is dragged: a place to drop it at the top level.
            let dragging = egui::DragAndDrop::has_payload_of_type::<OutlineDrag>(ui.ctx());
            if dragging {
                let top = ui.add(
                    egui::Label::new(RichText::new("Drop here: top level").color(color::MUTED))
                        .sense(egui::Sense::hover()),
                );
                if let Some(d) = top.dnd_release_payload::<OutlineDrag>() {
                    ops.push(PanelOp::MoveInto(d.0.clone(), Vec::new()));
                }
            }
            egui::ScrollArea::vertical()
                .max_height(360.0)
                .show(ui, |ui| {
                    features_rows(ui, p, &[], 0, &data.top_features, ops);
                    for row in &rows {
                        ui.horizontal(|ui| {
                            ui.add_space(row.depth as f32 * 14.0);
                            let eye = if row.hidden { "○" } else { "●" };
                            if ui
                                .add(SoftButton::new(eye).small())
                                .on_hover_text(if row.hidden { "Show" } else { "Hide" })
                                .clicked()
                            {
                                ops.push(PanelOp::Hide(
                                    *row.path.last().expect("row"),
                                    !row.hidden,
                                ));
                            }
                            let mut text = RichText::new(&row.label);
                            text = if !row.shown {
                                text.color(color::MUTED)
                            } else if row.selected || row.open {
                                text.color(color::ACCENT)
                            } else {
                                text.color(color::INK)
                            };
                            let resp =
                                ui.add(egui::Label::new(text).sense(egui::Sense::click_and_drag()));
                            // Drag a row onto another to move it in.
                            resp.dnd_set_drag_payload(OutlineDrag(row.path.clone()));
                            if let Some(d) = resp.dnd_release_payload::<OutlineDrag>() {
                                if d.0 != row.path {
                                    ops.push(PanelOp::MoveInto(d.0.clone(), row.path.clone()));
                                }
                            } else if resp.double_clicked() {
                                ops.push(PanelOp::Open(row.path.clone()));
                            } else if resp.clicked() {
                                ops.push(PanelOp::Select(row.path.clone()));
                            }
                            if dragging && resp.contains_pointer() {
                                ui.painter().rect_stroke(
                                    resp.rect.expand(size::DROP_OUTSET),
                                    size::DROP_RADIUS,
                                    (size::DROP_STROKE, color::ACCENT),
                                    egui::StrokeKind::Outside,
                                );
                            }
                            if row.label != row.kind {
                                ui.label(
                                    RichText::new(&row.kind)
                                        .font(theme::mono())
                                        .color(color::MUTED),
                                );
                            }
                        });
                        features_rows(ui, p, &row.path, row.depth + 1, &row.features, ops);
                    }
                    if rows.is_empty() && !data.outline.is_empty() {
                        ui.label(RichText::new("Nothing matches").color(color::MUTED));
                    }
                });
        });
    if after_card(ui, &mut p.folded, "Outliner", r) {
        p.outliner = false;
    }
}

fn info(ui: &mut Ui, p: &mut Panels, data: &PanelData, ops: &mut Vec<PanelOp>) {
    if !p.info {
        return;
    }
    let r = SideCard::new("Entity Info").show(ui, p.folded.contains("Entity Info"), |ui| {
        match &data.info {
            Some(EntityInfo::Instance {
                id,
                name,
                kind,
                tags: on,
                hidden,
                locked,
                material,
                glue,
            }) => {
                let kind = if *locked {
                    format!("{kind} (locked)")
                } else {
                    kind.clone()
                };
                ui.label(RichText::new(kind).color(color::MUTED));
                ui.add_space(size::MENU_PAD);
                ui.horizontal_wrapped(|ui| {
                    ui.label("Name");
                    let text = match &mut p.name_edit {
                        Some((i, t)) if i == id => t,
                        _ => {
                            p.name_edit = Some((*id, name.clone()));
                            &mut p.name_edit.as_mut().expect("set").1
                        }
                    };
                    let resp = field(ui, text, "No name", 180.0);
                    if resp.lost_focus() && *text != *name {
                        ops.push(PanelOp::Name(*id, text.clone()));
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label("Tags");
                    // Typed, comma between: a name that is new makes the tag.
                    let now = on
                        .iter()
                        .filter_map(|t| data.tags.iter().find(|r| r.0 == *t))
                        .map(|r| r.1.clone())
                        .collect::<Vec<_>>()
                        .join(", ");
                    let text = match &mut p.info_tag {
                        Some((i, t)) if i == id => t,
                        _ => {
                            p.info_tag = Some((*id, now.clone()));
                            &mut p.info_tag.as_mut().expect("set").1
                        }
                    };
                    let w = field(ui, text, "None", 120.0);
                    if w.lost_focus() {
                        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                            p.info_tag = None;
                        } else if *text != now {
                            ops.push(PanelOp::Inspect("tag".into(), text.clone()));
                            p.info_tag = None;
                        }
                    }
                    if !w.has_focus() {
                        p.info_tag = None;
                    }
                    let none = on.is_empty();
                    if ui
                        .add(SoftButton::new("None").small().selected(none))
                        .clicked()
                    {
                        ops.push(PanelOp::Tag(prism_tools::TagOp::PutSelected(None)));
                    }
                    for (t, tname, _, _) in &data.tags {
                        if ui
                            .add(SoftButton::new(tname).small().selected(on.contains(t)))
                            .clicked()
                        {
                            ops.push(PanelOp::Tag(prism_tools::TagOp::Toggle(*t)));
                        }
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label("Material");
                    ui.label(RichText::new(material).color(color::MUTED));
                });
                if let Some((def, g)) = glue
                    && let Some(new) = super::components::glue_picker(ui, *g)
                {
                    ops.push(PanelOp::Glue(*def, new));
                }
                if ui
                    .add(SoftButton::new(if *hidden { "Show" } else { "Hide" }).small())
                    .clicked()
                {
                    ops.push(PanelOp::Hide(*id, !hidden));
                }
            }
            Some(EntityInfo::Geometry {
                groups,
                faces,
                edges,
                points,
                area_text,
                materials,
                ..
            }) => {
                p.name_edit = None;
                let line = |n: usize, w: &str| format!("{n} {w}{}", if n == 1 { "" } else { "s" });
                ui.label(
                    [
                        line(*groups, "group"),
                        line(*faces, "face"),
                        line(*edges, "edge"),
                        line(*points, "point"),
                    ]
                    .join(", "),
                );
                if *faces > 0 {
                    ui.label(
                        RichText::new(format!("Area {area_text}"))
                            .font(theme::mono())
                            .color(color::MUTED),
                    );
                }
                if let Some((front, back)) = materials {
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Front");
                        ui.label(RichText::new(front).color(color::MUTED));
                        ui.label("Back");
                        ui.label(RichText::new(back).color(color::MUTED));
                    });
                }
            }
            None => {
                ui.label(RichText::new("Nothing selected").color(color::MUTED));
            }
        }
    });
    if after_card(ui, &mut p.folded, "Entity Info", r) {
        p.info = false;
    }
}

fn tags(ui: &mut Ui, p: &mut Panels, data: &PanelData, ops: &mut Vec<PanelOp>) {
    if !p.tags {
        return;
    }
    let r = SideCard::new("Tags")
        .subtitle("Show or hide everything on a tag")
        .show(ui, p.folded.contains("Tags"), |ui| {
            for (t, name, shown, count) in &data.tags {
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add(SoftButton::new(if *shown { "●" } else { "○" }).small())
                        .clicked()
                    {
                        ops.push(PanelOp::Tag(prism_tools::TagOp::Show(*t, !shown)));
                    }
                    match &mut p.tag_edit {
                        Some((id, text)) if id == t => {
                            let w = field(ui, text, "Name", 140.0);
                            let enter =
                                w.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                            let esc =
                                w.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape));
                            if esc {
                                p.tag_edit = None;
                            } else if enter || ui.add(SoftButton::new("Save").small()).clicked() {
                                ops.push(PanelOp::Tag(prism_tools::TagOp::Rename(
                                    *t,
                                    text.clone(),
                                )));
                                p.tag_edit = None;
                            }
                        }
                        _ => {
                            ui.label(RichText::new(name).color(if *shown {
                                color::INK
                            } else {
                                color::MUTED
                            }));
                            ui.label(
                                RichText::new(count.to_string())
                                    .font(theme::mono())
                                    .color(color::MUTED),
                            );
                            if ui.add(SoftButton::new("Rename").small()).clicked() {
                                p.tag_edit = Some((*t, name.clone()));
                            }
                            if ui.add(SoftButton::new("On selected").small()).clicked() {
                                ops.push(PanelOp::Tag(prism_tools::TagOp::Toggle(*t)));
                            }
                        }
                    }
                });
            }
            ui.add_space(size::MENU_PAD);
            if let Some(text) = &mut p.tag_new {
                // A new tag: its name field has the keys; Enter makes it,
                // Esc drops it.
                let mut done = false;
                ui.horizontal_wrapped(|ui| {
                    let w = field(ui, text, "New tag name", 160.0);
                    if p.tag_new_focus {
                        p.tag_new_focus = false;
                        w.request_focus();
                    }
                    if w.lost_focus() {
                        if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                            ops.push(PanelOp::Tag(prism_tools::TagOp::Add(text.clone())));
                        }
                        done = true;
                    }
                });
                if done {
                    p.tag_new = None;
                }
            } else if ui.add(SoftButton::new("Add tag").small()).clicked() {
                p.tag_new = Some(String::new());
                p.tag_new_focus = true;
                p.tag_error = None;
            }
            // Words Beverly acts on: click one to put it on the selection (it
            // is made as a tag if it is not one yet); click again to take it off.
            egui::CollapsingHeader::new(RichText::new("Beverly").color(color::INK))
                .id_salt("beverly_tags")
                .show(ui, |ui| {
                    for (group, words) in prism_tools::BEVERLY_TAGS {
                        ui.label(RichText::new(group).color(color::MUTED));
                        ui.horizontal_wrapped(|ui| {
                            for w in words {
                                let on = data.tags.iter().any(|t| t.1.eq_ignore_ascii_case(w));
                                if ui.add(SoftButton::new(*w).small().selected(on)).clicked() {
                                    ops.push(PanelOp::Tag(prism_tools::TagOp::ToggleNamed(
                                        (*w).to_owned(),
                                    )));
                                }
                            }
                        });
                    }
                });
            if let Some(why) = &p.tag_error {
                ui.label(RichText::new(why).color(color::WARN));
            }
        });
    if after_card(ui, &mut p.folded, "Tags", r) {
        p.tags = false;
    }
}

fn health(ui: &mut Ui, p: &mut Panels, data: &PanelData, ops: &mut Vec<PanelOp>) {
    if !p.health {
        return;
    }
    let problems: usize = data
        .health
        .iter()
        // Nesting and approximate curves are information, not problems.
        .filter(|r| r.key != "nesting" && r.key != "approx")
        .map(|r| r.count)
        .sum();
    let r = SideCard::new("Model Health")
        .subtitle(if problems == 0 {
            "Nothing found".to_owned()
        } else {
            format!("{problems} things to look at")
        })
        .show(ui, p.folded.contains("Model Health"), |ui| {
            for row in &data.health {
                ui.horizontal_wrapped(|ui| {
                    let colour = if row.count == 0 {
                        color::MUTED
                    } else {
                        color::INK
                    };
                    let name = ui.add(
                        egui::Label::new(RichText::new(row.label).color(colour))
                            .sense(egui::Sense::click()),
                    );
                    if name.clicked() && row.count > 0 {
                        ops.push(PanelOp::HealthSelect(row.key));
                    }
                    if row.key != "nesting" {
                        ui.label(
                            RichText::new(row.count.to_string())
                                .font(theme::mono())
                                .color(colour),
                        );
                    }
                    if !row.detail.is_empty() {
                        ui.label(RichText::new(&row.detail).color(color::MUTED));
                    }
                    if let Some(fix) = row.fix
                        && ui.add(SoftButton::new(fix).small()).clicked()
                    {
                        ops.push(PanelOp::HealthFix(row.key));
                    }
                });
            }
            ui.add_space(size::MENU_PAD);
            let mut show = !p.health_marks_off;
            ui.add(prism_ui::widgets::SoftToggle::new(
                &mut show,
                "Show in the model",
            ));
            p.health_marks_off = !show;
            ui.label(RichText::new("Click a row to select and zoom to it.").color(color::MUTED));
        });
    if after_card(ui, &mut p.folded, "Model Health", r) {
        p.health = false;
    }
}

/// Solid > Validate and Heal (Solids & CAD part 1, brief 37).
fn solids(ui: &mut Ui, p: &mut Panels, data: &PanelData, ops: &mut Vec<PanelOp>) {
    if !p.solids {
        return;
    }
    let valid = data.solids.iter().filter(|r| r.valid).count();
    let r = SideCard::new("Solids")
        .subtitle(match data.solids.len() {
            0 => "No faces".to_owned(),
            n if valid == n => format!("{n} valid"),
            n => format!("{valid} of {n} valid"),
        })
        .show(ui, p.folded.contains("Solids"), |ui| {
            for row in &data.solids {
                ui.horizontal_wrapped(|ui| {
                    let name = ui.add(
                        egui::Label::new(RichText::new(&row.name).color(color::INK))
                            .sense(egui::Sense::click()),
                    );
                    if name.clicked() {
                        ops.push(PanelOp::SolidSelect(row.of.clone()));
                    }
                    let (word, colour) = if row.valid {
                        ("Valid", color::MUTED)
                    } else {
                        ("Not a solid", color::INK)
                    };
                    ui.label(RichText::new(word).color(colour));
                    if let Some(v) = &row.volume {
                        ui.label(RichText::new(v).font(theme::mono()).color(color::MUTED));
                    }
                });
                for why in &row.reasons {
                    ui.label(RichText::new(format!("  {why}")).color(color::MUTED));
                }
                if let Some(note) = row.note {
                    ui.label(RichText::new(format!("  {note}")).color(color::MUTED));
                }
            }
            ui.add_space(size::MENU_PAD);
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add(SoftButton::new("Heal").small())
                    .on_hover_text(
                        "Weld near misses, fill flat holes, orient faces, remove inside faces",
                    )
                    .clicked()
                {
                    ops.push(PanelOp::Heal);
                }
                if let Some(h) = &p.healed {
                    ui.label(RichText::new(h).color(color::MUTED));
                }
            });
            ui.label(RichText::new("Click a name to select and zoom to it.").color(color::MUTED));
        });
    if after_card(ui, &mut p.folded, "Solids", r) {
        p.solids = false;
    }
}

fn view(
    ui: &mut Ui,
    p: &mut Panels,
    data: &PanelData,
    pictures: &std::collections::BTreeMap<String, egui::TextureId>,
    prefs: &mut crate::prefs::Prefs,
    ops: &mut Vec<PanelOp>,
) {
    use prism_view::style::HiddenLines;
    use prism_view::view_style::{FaceStyle, LineColor};
    if !p.view {
        return;
    }
    let mut v = data.view.clone();
    let subtitle = if data.style_changed {
        format!("{} ● changed", v.name)
    } else {
        v.name.clone()
    };
    let r = SideCard::new("View Settings").subtitle(subtitle).show(
        ui,
        p.folded.contains("View Settings"),
        |ui| {
            styles(ui, p, data, pictures, ops);
            ui.add_space(size::MENU_PAD);
            ui.label(RichText::new("Show").color(color::MUTED));
            ui.horizontal_wrapped(|ui| {
                for (on, label) in [
                    (&mut v.faces, "Faces"),
                    (&mut v.lines, "Lines"),
                    (&mut v.points, "Points"),
                    (&mut v.axes, "Axes"),
                    (&mut v.ground, "Ground"),
                    (&mut v.grid, "Grid"),
                    (&mut v.guides, "Guides"),
                    (&mut v.hidden, "Hidden"),
                ] {
                    ui.add(prism_ui::widgets::SoftToggle::new(on, label));
                }
                // Kept in the preferences, not in the style.
                ui.add(prism_ui::widgets::SoftToggle::new(
                    &mut prefs.smart_guides,
                    "Smart Guides",
                ));
            });
            ui.add_space(size::MENU_PAD);
            const FACES: [&str; 5] = [
                "Colour/Material",
                "Base Colour",
                "Monochrome",
                "Hidden Line",
                "Wireframe",
            ];
            const FACE_STYLES: [FaceStyle; 5] = [
                FaceStyle::Shaded,
                FaceStyle::BaseColour,
                FaceStyle::Monochrome,
                FaceStyle::HiddenLine,
                FaceStyle::Wireframe,
            ];
            let mut f = FACE_STYLES
                .iter()
                .position(|s| *s == v.face_style)
                .unwrap_or(0);
            if ui
                .add(prism_ui::widgets::SoftSelect::new(&mut f, &FACES, "Faces"))
                .changed()
            {
                v.face_style = FACE_STYLES[f.min(FACE_STYLES.len() - 1)];
            }
            ui.horizontal_wrapped(|ui| {
                ui.add(prism_ui::widgets::SoftToggle::new(
                    &mut v.textures,
                    "Textures",
                ));
                ui.add(prism_ui::widgets::SoftToggle::new(&mut v.xray, "X-ray"));
            });
            ui.horizontal_wrapped(|ui| {
                ui.add(prism_ui::widgets::SoftToggle::new(
                    &mut v.zebra,
                    "Zebra stripes",
                ));
                ui.add(prism_ui::widgets::SoftToggle::new(
                    &mut v.combs,
                    "Curvature combs",
                ));
            });
            curvature(ui, &mut v);
            if v.xray {
                caption(ui, format!("Opacity {:.0} %", v.xray_opacity * 100.0));
                let mut o = v.xray_opacity * 100.0;
                if ui
                    .add(
                        prism_ui::widgets::SoftSlider::new(&mut o, 10.0..=90.0, "Opacity")
                            .suffix(" %"),
                    )
                    .changed()
                {
                    v.xray_opacity = o / 100.0;
                }
                // Accurate: crossing faces look right from any side
                // (View & Materials Polish part 3).
                use prism_view::view_style::XRaySort;
                const SORTS: [&str; 2] = ["Accurate", "Fast"];
                let mut k = usize::from(v.xray_sort == XRaySort::Fast);
                if ui
                    .add(prism_ui::widgets::SoftSelect::new(
                        &mut k, &SORTS, "Sorting",
                    ))
                    .changed()
                {
                    v.xray_sort = if k == 1 {
                        XRaySort::Fast
                    } else {
                        XRaySort::Accurate
                    };
                }
            }
            ui.add_space(size::MENU_PAD);
            caption(ui, format!("Line thickness {:.1} pt", v.line_width));
            ui.add(
                prism_ui::widgets::SoftSlider::new(&mut v.line_width, 0.5..=4.0, "Line thickness")
                    .suffix(" pt"),
            );
            caption(
                ui,
                if v.profile_width > 0.0 {
                    format!("Profile thickness {:.1} pt", v.profile_width)
                } else {
                    "Profiles off".to_owned()
                },
            );
            ui.add(
                prism_ui::widgets::SoftSlider::new(
                    &mut v.profile_width,
                    0.0..=6.0,
                    "Profile thickness",
                )
                .suffix(" pt"),
            );
            const COLORS: [&str; 2] = ["One colour", "By axis"];
            let mut c = usize::from(v.line_color == LineColor::ByAxis);
            if ui
                .add(prism_ui::widgets::SoftSelect::new(
                    &mut c,
                    &COLORS,
                    "Line colour",
                ))
                .changed()
            {
                v.line_color = if c == 1 {
                    LineColor::ByAxis
                } else {
                    LineColor::One
                };
            }
            const HIDDEN: [&str; 3] = ["Not drawn", "Dashed", "Faint"];
            const HIDDEN_LINES: [HiddenLines; 3] =
                [HiddenLines::Off, HiddenLines::Dashed, HiddenLines::Faint];
            let mut h = HIDDEN_LINES
                .iter()
                .position(|x| *x == v.hidden_lines)
                .unwrap_or(0);
            if ui
                .add(prism_ui::widgets::SoftSelect::new(
                    &mut h,
                    &HIDDEN,
                    "Hidden lines",
                ))
                .changed()
            {
                v.hidden_lines = HIDDEN_LINES[h.min(2)];
            }
            lighting(ui, &mut v);
            ground_and_sky(ui, &mut v);
        },
    );
    if v != data.view {
        ops.push(PanelOp::View(v));
    }
    if after_card(ui, &mut p.folded, "View Settings", r) {
        p.view = false;
    }
}

/// The size of a style's picture in the gallery.
const STYLE_PICTURE: f32 = 64.0;

/// View Settings' style gallery (View & Materials Polish part 1): a
/// picture of the sample house in each style, then what can be done with
/// the one shown.
fn styles(
    ui: &mut Ui,
    p: &mut Panels,
    data: &PanelData,
    pictures: &std::collections::BTreeMap<String, egui::TextureId>,
    ops: &mut Vec<PanelOp>,
) {
    use prism_view::view_style::Styles;
    let current = &data.view.name;
    ui.horizontal_wrapped(|ui| {
        for name in &data.styles {
            let on = name == current;
            ui.vertical(|ui| {
                ui.set_width(STYLE_PICTURE);
                let size = egui::vec2(STYLE_PICTURE, STYLE_PICTURE);
                let resp = match pictures.get(name) {
                    Some(id) => ui.add(egui::Image::new((*id, size)).sense(egui::Sense::click())),
                    None => ui.allocate_response(size, egui::Sense::click()),
                };
                ui.painter().rect_stroke(
                    resp.rect,
                    theme::radius::TOOLTIP,
                    color::swatch_ring(on),
                    egui::StrokeKind::Outside,
                );
                let label = ui.add(
                    egui::Label::new(RichText::new(name).font(theme::small()).color(if on {
                        color::INK
                    } else {
                        color::MUTED
                    }))
                    .truncate()
                    .sense(egui::Sense::click()),
                );
                if resp.clicked() || label.clicked() {
                    ops.push(PanelOp::Style(super::StyleOp::Pick(name.clone())));
                }
                resp.on_hover_text(name.as_str());
            });
        }
    });
    let builtin = Styles::is_builtin(current);
    ui.horizontal_wrapped(|ui| {
        if ui
            .add(
                SoftButton::new("Update Style")
                    .small()
                    .enabled(data.style_changed),
            )
            .on_hover_text("Keep these settings in the style")
            .clicked()
        {
            ops.push(PanelOp::Style(super::StyleOp::Update));
        }
        if ui
            .add(SoftButton::new("Save as New Style").small())
            .clicked()
        {
            ops.push(PanelOp::Style(super::StyleOp::SaveNew));
        }
        if builtin
            && data.style_overridden
            && ui
                .add(SoftButton::new("Reset Style").small())
                .on_hover_text("Back to the built-in version")
                .clicked()
        {
            ops.push(PanelOp::Style(super::StyleOp::Reset));
        }
    });
    if !builtin {
        ui.horizontal_wrapped(|ui| {
            let text = match &mut p.style_name {
                Some((n, t)) if n == current => t,
                _ => {
                    p.style_name = Some((current.clone(), current.clone()));
                    &mut p.style_name.as_mut().expect("set").1
                }
            };
            let resp = field(ui, text, "Name", 140.0);
            if resp.lost_focus() && text.trim() != current.as_str() {
                ops.push(PanelOp::Style(super::StyleOp::Rename(
                    current.clone(),
                    text.clone(),
                )));
                p.style_name = None;
            }
            if ui.add(SoftButton::new("Delete").small()).clicked() {
                ops.push(PanelOp::Style(super::StyleOp::Delete(current.clone())));
                p.style_name = None;
            }
        });
    }
}

/// A slider's name and value, above it.
fn caption(ui: &mut Ui, text: String) {
    ui.label(RichText::new(text).color(color::MUTED));
}

/// View Settings' Lighting section (part 2): the sun and shadows.
/// Zebra stripes' width and direction, and the combs' scale and density
/// (View & Materials Polish part 6), shown while each is on.
fn curvature(ui: &mut Ui, v: &mut prism_view::ViewStyle) {
    use prism_ui::widgets::SoftSlider;
    // Written back only when the slider moves; `step` rounds the value.
    let slider = |ui: &mut Ui, text: String, value: &mut f32, range, step: f32| {
        caption(ui, text);
        let mut x = *value;
        if ui.add(SoftSlider::new(&mut x, range, "")).changed() {
            *value = (x / step).round() * step;
        }
    };
    if v.zebra {
        let w = v.zebra_width;
        slider(
            ui,
            format!("Stripe width {w:.1}x"),
            &mut v.zebra_width,
            0.2..=5.0,
            0.1,
        );
        let a = v.zebra_angle;
        slider(
            ui,
            format!("Stripe direction {a:.0}°"),
            &mut v.zebra_angle,
            0.0..=180.0,
            1.0,
        );
    }
    if v.combs {
        let k = v.comb_scale;
        slider(
            ui,
            format!("Comb scale {k:.1}x"),
            &mut v.comb_scale,
            0.2..=5.0,
            0.1,
        );
        let n = v.comb_density;
        slider(
            ui,
            format!("Comb density {n:.1}x"),
            &mut v.comb_density,
            0.25..=4.0,
            0.25,
        );
    }
}

/// Ground and sky (PLAN 1.14; View & Materials Polish part 4): the
/// colours, how much the ground hides, and distance fog.
fn ground_and_sky(ui: &mut Ui, v: &mut prism_view::ViewStyle) {
    use prism_ui::widgets::{SoftSlider, SoftToggle};
    ui.add_space(size::MENU_PAD);
    ui.label(RichText::new("Ground and sky").color(color::MUTED));
    ui.horizontal_wrapped(|ui| {
        for (name, c) in [
            ("Sky", &mut v.sky_colour),
            ("Horizon", &mut v.horizon_colour),
            ("Ground", &mut v.ground_colour),
        ] {
            ui.label(name);
            egui::widgets::color_picker::color_edit_button_srgb(ui, c);
        }
    });
    // Whole percents, written back only when the slider moves.
    let percent = |ui: &mut Ui, text: &str, value: &mut f32| {
        caption(ui, format!("{text} {:.0} %", *value * 100.0));
        let mut x = *value * 100.0;
        if ui.add(SoftSlider::new(&mut x, 0.0..=100.0, "")).changed() {
            *value = x.round() / 100.0;
        }
    };
    percent(ui, "Ground opacity", &mut v.ground_opacity);
    ui.add(SoftToggle::new(
        &mut v.ground_below,
        "Show ground from below",
    ));
    ui.add(SoftToggle::new(&mut v.fog, "Fog"));
    if v.fog {
        percent(ui, "Fog start", &mut v.fog_start);
        percent(ui, "Fog end", &mut v.fog_end);
    }
}

fn lighting(ui: &mut Ui, v: &mut prism_view::ViewStyle) {
    use prism_ui::widgets::{SoftSlider, SoftToggle};
    ui.add_space(size::MENU_PAD);
    ui.label(RichText::new("Lighting").color(color::MUTED));
    ui.horizontal_wrapped(|ui| {
        ui.add(SoftToggle::new(&mut v.sun, "Sun"));
        ui.add(SoftToggle::new(&mut v.shadows, "Shadows"));
    });
    // Each value is written back only when its slider moves, so a value
    // that f32 cannot hold exactly is not "changed" every frame.
    let slider = |ui: &mut Ui, text: String, value: f64, range| -> Option<f64> {
        caption(ui, text);
        let mut x = value as f32;
        ui.add(SoftSlider::new(&mut x, range, ""))
            .changed()
            .then_some(f64::from(x))
    };
    if v.sun {
        const MONTHS: [&str; 12] = [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ];
        let m = MONTHS[(v.month.clamp(1, 12) - 1) as usize];
        if let Some(x) = slider(ui, format!("Month {m}"), f64::from(v.month), 1.0..=12.0) {
            v.month = x.round() as u32;
        }
        if let Some(x) = slider(ui, format!("Day {}", v.day), f64::from(v.day), 1.0..=31.0) {
            v.day = x.round() as u32;
        }
        let (h, min) = (
            v.hours.floor() as u32,
            (v.hours.fract() * 60.0).round() as u32,
        );
        if let Some(x) = slider(ui, format!("Time {h:02}:{min:02}"), v.hours, 0.0..=24.0) {
            v.hours = (x * 12.0).round() / 12.0;
        }
        if let Some(x) = slider(
            ui,
            format!("Latitude {:.2}°", v.latitude),
            v.latitude,
            -90.0..=90.0,
        ) {
            v.latitude = (x * 100.0).round() / 100.0;
        }
        if let Some(x) = slider(
            ui,
            format!("Longitude {:.2}°", v.longitude),
            v.longitude,
            -180.0..=180.0,
        ) {
            v.longitude = (x * 100.0).round() / 100.0;
        }
        if let Some(x) = slider(
            ui,
            format!("UTC {:+.1} h", v.utc_offset),
            v.utc_offset,
            -12.0..=14.0,
        ) {
            v.utc_offset = (x * 2.0).round() / 2.0;
        }
        if let Some(x) = slider(ui, format!("North {:.0}°", v.north), v.north, 0.0..=360.0) {
            v.north = x.round();
        }
    }
    if let Some(x) = slider(
        ui,
        format!("Light {:.0} %", v.light * 100.0),
        f64::from(v.light),
        0.0..=1.0,
    ) {
        v.light = ((x * 100.0).round() / 100.0) as f32;
    }
    if let Some(x) = slider(
        ui,
        format!("Dark {:.0} %", v.dark * 100.0),
        f64::from(v.dark),
        0.0..=1.0,
    ) {
        v.dark = ((x * 100.0).round() / 100.0) as f32;
    }
}
