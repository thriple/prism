//! Help > Developer > Feel Panel (brief 68 part 1): the feel sliders in a
//! side window, live while you draw. The values are the preferences', so
//! Preferences shows the same ones.

use egui::Ui;
use prism_ui::theme::size;
use prism_ui::widgets::{SideCard, SoftButton, SoftToggle};

use super::panels::{Panels, after_card};
use super::prefs::{feel_sliders, note};
use crate::prefs::Prefs;

pub(super) const TITLE: &str = "Feel";

pub(super) fn card(ui: &mut Ui, p: &mut Panels, prefs: &mut Prefs) {
    if !p.feel {
        return;
    }
    let resp = SideCard::new(TITLE).subtitle("Snapping and zoom").show(
        ui,
        p.folded.contains(TITLE),
        |ui| {
            feel_sliders(ui, prefs, true);
            ui.add_space(size::MENU_PAD);
            ui.add(SoftToggle::new(&mut prefs.ease_zoom, "Ease zoom"));
            note(ui, "The view glides to its new place after a wheel step.");
            ui.add_space(size::MENU_PAD);
            if ui.add(SoftButton::new("Reset").small()).clicked() {
                prefs.reset_feel();
            }
        },
    );
    if after_card(ui, &mut p.folded, TITLE, resp) {
        p.feel = false;
    }
}
