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

/// One row: the definition's number, its name, its instances.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComponentRow {
    pub def: u32,
    pub name: String,
    pub uses: usize,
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
}

/// The window's own state: the row being renamed and its text.
#[derive(Clone, Debug, Default)]
pub struct ComponentsWindow {
    pub renaming: Option<(u32, String)>,
}

/// The Components window's card in the side column, while it is open.
pub(super) fn card(chrome: &mut Chrome, ui: &mut Ui, folded: &mut BTreeSet<&'static str>) {
    let Some(mut state) = chrome.components.clone() else {
        return;
    };
    let rows = chrome.component_rows.clone();
    let pictures = chrome.component_pictures.clone();
    let mut ops = Vec::new();
    let r = SideCard::new("Components")
        .subtitle(match rows.len() {
            0 => "None yet: Edit > Make Component".to_owned(),
            1 => "1 component".to_owned(),
            n => format!("{n} components"),
        })
        .show(ui, folded.contains("Components"), |ui| {
            for row in &rows {
                ui.add_space(size::MENU_PAD);
                ui.horizontal(|ui| {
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
                            ui.label(RichText::new(&row.name).color(color::INK));
                            ui.label(
                                RichText::new(match row.uses {
                                    1 => "1 instance".to_owned(),
                                    n => format!("{n} instances"),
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
            }
        });
    if super::panels::after_card(ui, folded, "Components", r) {
        chrome.components = None;
    } else {
        chrome.components = Some(state);
    }
    chrome.component_ops.extend(ops);
}
