//! Window > Components (Groups & Components part 2): the document's
//! components, how many instances each has, select them all, rename, and
//! place a new instance (brief 57 part 1).

use std::collections::BTreeSet;

use egui::{RichText, Ui};
use prism_ui::theme::{self, color, size};
use prism_ui::widgets::{SideCard, SoftButton, field};

use super::Chrome;

/// A component's picture on its row, in points.
const PICTURE: f32 = 48.0;

/// Library components' pictures are kept under their key plus this, apart
/// from the document's (keyed by definition number).
pub const LIBRARY_PICTURE: u32 = 1 << 30;

/// One row: the definition's number, its name, its instances.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComponentRow {
    pub def: u32,
    pub name: String,
    pub uses: usize,
    /// What it glues to (brief 62 part A).
    pub glue: Option<prism_doc::Glue>,
    /// The wheel it is the tread of, if one uses it.
    pub tread_of: Option<String>,
}

/// A component row's right-click menu: Delete Component, and the row's
/// buttons again.
fn row_menu(
    resp: &egui::Response,
    row: &ComponentRow,
    ops: &mut Vec<ComponentOp>,
    state: &mut ComponentsWindow,
) {
    let def = row.def;
    resp.context_menu(|ui| {
        if ui.button("Place").clicked() {
            ops.push(ComponentOp::Place(def));
            ui.close();
        }
        if ui.button("Select Instances").clicked() {
            ops.push(ComponentOp::Select(def));
            ui.close();
        }
        if ui.button("Rename").clicked() {
            state.renaming = Some((def, row.name.clone()));
            ui.close();
        }
        ui.separator();
        if ui.button("Delete Component").clicked() {
            ops.push(ComponentOp::Delete(def));
            ui.close();
        }
    });
}

/// A component row dragged towards the viewport (egui's drag and drop
/// payload): let go over the viewport, an instance is placed there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ComponentDrag(pub u32);

/// What the window asks the session to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ComponentOp {
    /// A new instance follows the cursor until a click.
    Place(u32),
    Select(u32),
    Rename(u32, String),
    /// Delete Component: it and every instance of it (the row's
    /// right-click).
    Delete(u32),
    /// What it glues to and whether it cuts an opening.
    Glue(u32, Option<prism_doc::Glue>),
    /// The library's component with this key follows the cursor (brief
    /// 62 part C).
    PlaceLibrary(usize),
    /// Read the library folders again.
    ListLibrary,
    /// Open a `.prism` file and list its components (the web's way in).
    OpenLibraryFile,
}

/// What a component glues to, and Cut opening (brief 62 part A): the
/// choice made, if one was clicked. Entity Info shows it too.
pub(super) fn glue_picker(
    ui: &mut Ui,
    glue: Option<prism_doc::Glue>,
) -> Option<Option<prism_doc::Glue>> {
    use prism_doc::{Glue, GlueTo};
    let mut out = None;
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("Glues to").color(color::MUTED));
        if ui
            .add(SoftButton::new("Nothing").small().selected(glue.is_none()))
            .clicked()
        {
            out = Some(None);
        }
        for to in GlueTo::ALL {
            let on = glue.is_some_and(|g| g.to == to);
            if ui
                .add(SoftButton::new(to.label()).small().selected(on))
                .clicked()
            {
                out = Some(Some(Glue {
                    to,
                    cut: glue.is_some_and(|g| g.cut),
                }));
            }
        }
    });
    if let Some(g) = glue {
        let tip = "Cut a hole in the face it is glued to, the shape of its outline";
        if ui
            .add(SoftButton::new("Cut opening").small().selected(g.cut))
            .on_hover_text(tip)
            .clicked()
        {
            out = Some(Some(Glue { cut: !g.cut, ..g }));
        }
    }
    out
}

/// The window's own state: the row being renamed and its text.
#[derive(Clone, Debug, Default)]
pub struct ComponentsWindow {
    pub renaming: Option<(u32, String)>,
    /// The Library tab is showing (brief 62 part C).
    pub library: bool,
}

/// The Components window's card in the side column, while it is open.
pub(super) fn card(chrome: &mut Chrome, ui: &mut Ui, folded: &mut BTreeSet<&'static str>) {
    let Some(mut state) = chrome.components.clone() else {
        return;
    };
    let rows = chrome.component_rows.clone();
    let pictures = chrome.component_pictures.clone();
    let library = chrome.library.rows();
    let mut ops = Vec::new();
    let subtitle = if state.library {
        let n: usize = library.iter().map(|f| f.components.len()).sum();
        match n {
            0 => "Library: none found".to_owned(),
            1 => "Library: 1 component".to_owned(),
            n => format!("Library: {n} components"),
        }
    } else {
        match rows.len() {
            0 => "None yet: Edit > Make Component".to_owned(),
            1 => "1 component".to_owned(),
            n => format!("{n} components"),
        }
    };
    let r = SideCard::new("Components").subtitle(subtitle).show(
        ui,
        folded.contains("Components"),
        |ui| {
            ui.horizontal(|ui| {
                if ui
                    .add(
                        SoftButton::new("In this model")
                            .small()
                            .selected(!state.library),
                    )
                    .clicked()
                {
                    state.library = false;
                }
                if ui
                    .add(SoftButton::new("Library").small().selected(state.library))
                    .clicked()
                {
                    state.library = true;
                }
            });
            if state.library {
                library_tab(ui, &library, &pictures, &mut ops);
                return;
            }
            for row in &rows {
                ui.add_space(size::MENU_PAD);
                // Wrapped, so the buttons go to a second line rather than
                // widening the card past the window.
                ui.horizontal_wrapped(|ui| {
                    // The picture can be dragged into the viewport: the
                    // new instance follows the cursor and lands where it
                    // is let go (brief 62).
                    let grip = match pictures.get(&row.def) {
                        Some(id) => ui.add(
                            egui::Image::new((*id, egui::vec2(PICTURE, PICTURE)))
                                .sense(egui::Sense::drag()),
                        ),
                        None => ui.add(
                            egui::Label::new(RichText::new("⠿").color(color::MUTED))
                                .sense(egui::Sense::drag()),
                        ),
                    };
                    let grip = grip.on_hover_cursor(egui::CursorIcon::Grab);
                    row_menu(&grip, row, &mut ops, &mut state);
                    grip.dnd_set_drag_payload(ComponentDrag(row.def));
                    if grip.drag_started() {
                        ops.push(ComponentOp::Place(row.def));
                    }
                    match &mut state.renaming {
                        Some((def, text)) if *def == row.def => {
                            let resp = field(ui, text, "Name", 180.0);
                            let done =
                                resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                            if ui.add(SoftButton::new("Save").small()).clicked() || done {
                                ops.push(ComponentOp::Rename(row.def, text.clone()));
                                state.renaming = None;
                            }
                        }
                        _ => {
                            let name = ui.add(
                                egui::Label::new(RichText::new(&row.name).color(color::INK))
                                    .sense(egui::Sense::click()),
                            );
                            row_menu(&name, row, &mut ops, &mut state);
                            ui.label(
                                RichText::new(match (row.uses, &row.tread_of) {
                                    (0, Some(w)) => format!("tread of {w}"),
                                    (1, _) => "1 instance".to_owned(),
                                    (n, _) => format!("{n} instances"),
                                })
                                .font(theme::mono())
                                .color(color::MUTED),
                            );
                            if ui.add(SoftButton::new("Place").small()).clicked() {
                                ops.push(ComponentOp::Place(row.def));
                            }
                            if ui.add(SoftButton::new("Select").small()).clicked() {
                                ops.push(ComponentOp::Select(row.def));
                            }
                            if ui.add(SoftButton::new("Rename").small()).clicked() {
                                state.renaming = Some((row.def, row.name.clone()));
                            }
                        }
                    }
                });
                if let Some(g) = glue_picker(ui, row.glue) {
                    ops.push(ComponentOp::Glue(row.def, g));
                }
            }
        },
    );
    if super::panels::after_card(ui, folded, "Components", r) {
        chrome.components = None;
    } else {
        chrome.components = Some(state);
    }
    chrome.component_ops.extend(ops);
}

/// The Library tab: each file's components with their pictures, Place and
/// drag; a file that did not open greyed with the reason.
fn library_tab(
    ui: &mut Ui,
    files: &[crate::library::LibraryRow],
    pictures: &std::collections::BTreeMap<u32, egui::TextureId>,
    ops: &mut Vec<ComponentOp>,
) {
    ui.add_space(size::MENU_PAD);
    ui.horizontal_wrapped(|ui| {
        if cfg!(not(target_arch = "wasm32"))
            && ui
                .add(SoftButton::new("Refresh").small())
                .on_hover_text("Read the library folders again")
                .clicked()
        {
            ops.push(ComponentOp::ListLibrary);
        }
        if ui
            .add(SoftButton::new("Open a File…").small())
            .on_hover_text("List the components of a .prism file for this session")
            .clicked()
        {
            ops.push(ComponentOp::OpenLibraryFile);
        }
    });
    if files.is_empty() {
        let hint = if cfg!(target_arch = "wasm32") {
            "Open a .prism file to place its components."
        } else {
            "No files yet. Right-click a component and choose Save as Component…, \
             or put .prism files in Documents/Prism/Components (more folders in \
             Preferences)."
        };
        ui.label(RichText::new(hint).color(color::MUTED));
        return;
    }
    for f in files {
        ui.add_space(size::MENU_PAD);
        match &f.error {
            Some(why) => {
                ui.label(RichText::new(&f.file).color(color::MUTED))
                    .on_hover_text(why);
                // The plain part; the details show on hover.
                let plain = why.split(" (").next().unwrap_or(why);
                ui.label(
                    RichText::new(format!("Does not open: {plain}"))
                        .font(theme::mono())
                        .color(color::MUTED),
                )
                .on_hover_text(why);
            }
            None => {
                ui.label(RichText::new(&f.file).color(color::MUTED));
            }
        }
        for (k, name) in &f.components {
            ui.horizontal(|ui| {
                let key = LIBRARY_PICTURE + *k as u32;
                let grip = match pictures.get(&key) {
                    Some(id) => ui.add(
                        egui::Image::new((*id, egui::vec2(PICTURE, PICTURE)))
                            .sense(egui::Sense::drag()),
                    ),
                    None => ui.add(
                        egui::Label::new(RichText::new("⠿").color(color::MUTED))
                            .sense(egui::Sense::drag()),
                    ),
                };
                let grip = grip.on_hover_cursor(egui::CursorIcon::Grab);
                grip.dnd_set_drag_payload(ComponentDrag(key));
                if grip.drag_started() {
                    ops.push(ComponentOp::PlaceLibrary(*k));
                }
                ui.label(RichText::new(name).color(color::INK));
                if ui.add(SoftButton::new("Place").small()).clicked() {
                    ops.push(ComponentOp::PlaceLibrary(*k));
                }
            });
        }
    }
}
