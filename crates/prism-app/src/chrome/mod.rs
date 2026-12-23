//! The app's frame around the viewport, all generated from the action
//! registry: top bar with menus, tool dock, right-click menu, status bar,
//! command search, the hotkeys window and the Planned Features window.

mod arraying;
mod ball;
mod colours;
mod components;
mod deforming;
mod drafting;
mod feel;
mod fillet;
mod hint_pictures;
mod hints;
mod holing;
mod inspector;
mod joints;
mod lights;
mod loft;
mod materials;
mod panels;
mod placing;
mod primitives;
mod shell;
mod sweep;
mod texting;
mod timelapse;
mod timeline;
pub use materials::image_loaded;
pub use panels::{ImageTo, PanelData, PanelOp, StyleOp};
pub(crate) mod dock;
mod features;
mod fit_helper;
mod fitting;
mod frame;
mod hotkeys;
mod mcp_window;
mod menus;
mod palette;
mod prefs;
pub mod render_settings;
pub mod render_view;
mod softening;
mod toolbar_list;
pub(crate) mod updates;
mod wheels;

use std::collections::{HashMap, HashSet};

use egui::{Context, Pos2, Rect};
use prism_ui::icon::Icon;

use crate::actions::esc::{EscAction, EscState, on_esc};
#[cfg(test)]
use crate::actions::keymap::Chord;
use crate::actions::keymap::{KeyPress, Keymap, Platform, Preset};
use crate::actions::registry::{Check, Entry, Run, Selection};
use crate::actions::{self, Registry};
use crate::storage;
pub use components::{ComponentDrag, ComponentOp, ComponentRow, LIBRARY_PICTURE};

pub use hotkeys::HotkeysWindow;

/// Where an action was started from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Menu,
    Dock,
    Context,
    Key,
    Search,
    /// An AI assistant, through the MCP server (brief 21).
    Assistant,
}

/// Clicked in the document tabs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocEvent {
    Switch(usize),
    New,
    Close(usize),
}

/// An action that ran, for later chunks to handle (tools, files, edits).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActionEvent {
    pub id: &'static str,
    pub source: Source,
}

/// An open menu: from the menu bar, or the right-click menu.
#[derive(Clone, Debug)]
pub(crate) enum MenuKind {
    Bar(usize),
    Context {
        at: Pos2,
        heading: String,
        entries: Vec<Entry>,
    },
}

/// Which rows are highlighted and which submenus are open, per level.
#[derive(Clone, Debug, Default)]
pub(crate) struct Level {
    pub highlight: Option<usize>,
    pub open_sub: Option<usize>,
}

#[derive(Clone, Debug)]
pub(crate) struct OpenMenu {
    pub kind: MenuKind,
    pub levels: Vec<Level>,
    /// Counts menu openings, so each one pops in afresh.
    pub serial: u64,
}

/// The layout this frame: where the viewport is, and the mouse over it.
#[derive(Clone, Debug)]
pub struct Layout {
    pub viewport: Rect,
    pub response: Option<egui::Response>,
}

pub struct Chrome {
    pub(crate) reg: Registry,
    pub keymap: Keymap,
    pub(crate) platform: Platform,
    pub(crate) icons: HashMap<&'static str, Icon>,
    /// The picked tool (its behaviour comes in later chunks).
    pub active_tool: &'static str,
    toggles: HashSet<&'static str>,
    pub(crate) menu: Option<OpenMenu>,
    menu_serial: u64,
    pub(crate) palette: Option<palette::Palette>,
    pub(crate) features_open: bool,
    pub(crate) hotkeys: Option<HotkeysWindow>,
    /// Window > Components, when open.
    pub(crate) components: Option<components::ComponentsWindow>,
    /// The document's components (set by the app each frame).
    pub component_rows: Vec<components::ComponentRow>,
    /// What the Components window asked for, for the app to pass on.
    pub component_ops: Vec<components::ComponentOp>,
    /// Each component's picture, once drawn (brief 57 part 1); library
    /// components' under `components::LIBRARY_PICTURE` plus their key.
    pub component_pictures: std::collections::BTreeMap<u32, egui::TextureId>,
    /// Each style's picture in View Settings, by name (View & Materials
    /// Polish part 1).
    pub style_pictures: std::collections::BTreeMap<String, egui::TextureId>,
    /// Each texture image's picture in the Materials window (View &
    /// Materials Polish part 5).
    pub image_pictures: std::collections::BTreeMap<prism_doc::ImageId, egui::TextureHandle>,
    /// The Paint window's swatches, and the balls it draws.
    pub swatches: crate::swatches::Swatches,
    balls: ball::Balls,
    /// The components library as last listed (brief 62 part C).
    pub library: crate::library::Library,
    /// The extra library folders (Preferences).
    pub(crate) library_folders: Vec<String>,
    /// Outliner, Entity Info and Tags: which are open, their data, and
    /// what they asked for.
    pub(crate) panels: panels::Panels,
    pub panel_data: PanelData,
    pub panel_ops: Vec<PanelOp>,
    /// The animation timeline's zoom and drag (brief 60).
    timeline: timeline::View,
    /// The column on the right of the viewport where those windows dock,
    /// while one is open (set by the frame each frame).
    pub(crate) side_rect: Option<egui::Rect>,
    /// Where the toolbars are, edit mode, and one being dragged (brief 19).
    pub(crate) toolbars: dock::Toolbars,
    /// Help > Check for Updates: its window, and the check (brief 20).
    pub(crate) updates_open: bool,
    pub(crate) updater: crate::update::Updater,
    /// Help > MCP Server: its window, and the server (brief 21).
    pub(crate) mcp_open: bool,
    pub mcp: crate::mcp::Mcp,
    pub(crate) status: String,
    /// The status is a notice (red), not the tool's hint.
    pub(crate) status_warn: bool,
    /// Actions that ran and are waiting for a chunk that handles them.
    pub events: Vec<ActionEvent>,
    /// The recent files' names, for File > Open Recent.
    pub recent: Vec<String>,
    /// The open documents (name, unsaved), the active one, whether the
    /// list is open, and what was picked in it (brief 11).
    pub docs: Vec<(String, bool)>,
    pub active_doc: usize,
    pub doc_event: Option<DocEvent>,
    pub rules: actions::Context,
    /// Save keymap changes to disk (off in tests).
    persist: bool,
    /// The renderer's picture of the model, shown in the viewport well.
    pub viewport_texture: Option<egui::TextureId>,
    /// Drawn over the picture: label pills (screen position, text, pill colour).
    pub viewport_labels: Vec<(Pos2, String, egui::Color32)>,
    /// Badges beside the cursor (the glue sign), centred on screen.
    pub viewport_badges: Vec<(Pos2, prism_view::overlay::BadgeKind, egui::Color32)>,
    /// A box-select rectangle (crossing when true) and its label.
    pub viewport_box: Option<(Rect, bool, String)>,
    /// The status bar's right side: the lock chip and the measurement box.
    pub lock_chip: Option<(String, egui::Color32)>,
    pub measure: (String, String, bool),
    /// A message that replaces the tool hint until the tool changes.
    pub(crate) note: Option<(String, &'static str)>,
    /// Edit > Preferences (brief 33): the settings and whether the window
    /// is open; the open model's tolerance, shown there (set each frame).
    pub prefs: crate::prefs::Prefs,
    pub(crate) prefs_open: bool,
    pub tolerance: String,
    /// Help > About.
    pub(crate) about_open: bool,
    /// The Render View (brief 69).
    pub render: render_view::RenderView,
    /// The menus are in the system's menu bar (a Mac), not in the window.
    pub system_menu: bool,
}

impl Chrome {
    /// The chrome with the saved keymap, or the SketchUp keys if none is saved.
    pub fn new(platform: Platform) -> Self {
        let reg = Registry::new();
        let keymap = storage::load_keymap()
            .and_then(|text| Keymap::from_json(&text).ok())
            .unwrap_or_else(|| Keymap::from_preset(Preset::SketchUp, &reg));
        let mut c = Self::with_keymap(platform, keymap);
        c.persist = true;
        c.swatches = crate::swatches::Swatches::load();
        c.library_folders = crate::library::extra_folders();
        let mcp = storage::load_mcp()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_else(|| {
                // Saved now, so the token stays the same next time.
                let s = crate::mcp::Settings::default();
                storage::save_mcp(&serde_json::to_string_pretty(&s).unwrap_or_default());
                s
            });
        c.mcp = crate::mcp::Mcp::new(mcp);
        if let Some(t) = storage::load_prefs() {
            c.prefs = crate::prefs::Prefs::from_json(&t);
        }
        let names = dock::names(&c);
        if let Some(l) = storage::load_toolbars()
            .and_then(|text| crate::toolbars::Layout::from_json(&text, &names))
        {
            c.toolbars = dock::Toolbars::new(l);
        }
        c
    }

    /// The chrome with a given keymap, saving nothing.
    pub fn with_keymap(platform: Platform, keymap: Keymap) -> Self {
        let reg = Registry::new();
        let icons = reg
            .icons()
            .iter()
            .filter_map(|(id, svg)| match Icon::parse(svg) {
                Ok(icon) => Some((*id, icon)),
                Err(e) => {
                    log::warn!("icon {id}: {e}");
                    None
                }
            })
            .collect();
        Self {
            reg,
            keymap,
            platform,
            icons,
            active_tool: "tool.select",
            // The ground shadow starts on, as in the prototype.
            toggles: HashSet::from(["view.shadow", "view.guides"]),
            menu: None,
            menu_serial: 0,
            palette: None,
            features_open: false,
            components: None,
            component_rows: Vec::new(),
            component_pictures: Default::default(),
            style_pictures: Default::default(),
            image_pictures: Default::default(),
            swatches: Default::default(),
            balls: Default::default(),
            library: Default::default(),
            library_folders: Vec::new(),
            component_ops: Vec::new(),
            panels: Default::default(),
            panel_data: Default::default(),
            panel_ops: Vec::new(),
            timeline: Default::default(),
            side_rect: None,
            toolbars: dock::Toolbars::new(crate::toolbars::Layout::default_for(
                &Registry::new().dock().iter().map(|(n, _)| *n).collect::<Vec<_>>(),
            )),
            hotkeys: None,
            updates_open: false,
            updater: Default::default(),
            mcp_open: false,
            mcp: Default::default(),
            status_warn: false,
            status: "Middle-drag orbits, Shift+middle-drag pans, the wheel zooms. Greyed items are not built yet.".to_owned(),
            events: Vec::new(),
            recent: Vec::new(),
            docs: Vec::new(),
            active_doc: 0,
            doc_event: None,
            rules: actions::Context::default(),
            persist: false,
            viewport_texture: None,
            viewport_labels: Vec::new(),
            viewport_badges: Vec::new(),
            viewport_box: None,
            lock_chip: None,
            measure: (String::new(), String::new(), false),
            note: None,
            prefs: Default::default(),
            prefs_open: false,
            tolerance: String::new(),
            about_open: false,
            render: Default::default(),
            system_menu: false,
        }
    }

    /// Show a message in the status bar until the tool changes.
    pub fn status_note(&mut self, text: String) {
        self.note = Some((text, self.active_tool));
    }

    /// Show the tool's hint, unless a message is up for this tool.
    pub fn set_hint(&mut self, hint: &str, warn: bool) {
        self.status_warn = warn;
        match &self.note {
            Some((text, tool)) if *tool == self.active_tool => self.status = text.clone(),
            _ => {
                self.note = None;
                self.status = hint.to_owned();
            }
        }
    }

    /// The registry's id for a tool name (so a `String` from the session can
    /// become the chrome's `&'static str`).
    pub fn tool_id(&self, id: &str) -> Option<&'static str> {
        self.reg.get(id).map(|a| a.id)
    }

    pub fn menu_close(&mut self) {
        self.menu = None;
    }

    /// Whether a menu, the search or a window has the keys.
    /// Whether the Outliner, Entity Info or Tags is open (their data is
    /// only gathered then).
    pub fn panels_open(&self) -> bool {
        self.panels.any_open()
            || self.panels.materials
            || self.fillet_shown()
            || self.loft_shown()
            || self.shell_shown()
            || self.text_shown()
            || self.array_shown()
            || self.prim_shown()
            || self.draft_shown()
            || self.hole_shown()
            || self.deform_shown()
    }

    /// Whether the Bend / Twist / Taper window shows: open, with its tool.
    pub(crate) fn deform_shown(&self) -> bool {
        self.panels.deform && self.active_tool == prism_tools::session::DEFORM_TOOL
    }

    /// Whether the Hole window shows: open, and only with its tool.
    pub(crate) fn hole_shown(&self) -> bool {
        self.panels.hole && self.active_tool == prism_tools::session::HOLE_TOOL
    }

    /// Whether the Draft Angle window shows: open, and only with its tool.
    pub(crate) fn draft_shown(&self) -> bool {
        self.panels.draft && self.active_tool == prism_tools::session::DRAFT_TOOL
    }

    /// Whether the Primitives window shows: open, and only with its tool.
    pub(crate) fn prim_shown(&self) -> bool {
        self.panels.prim && self.active_tool == prism_tools::session::PRIM_TOOL
    }

    /// Whether the Shell / Thicken window shows: open, and only with its
    /// tool.
    pub(crate) fn shell_shown(&self) -> bool {
        self.panels.shell && self.active_tool == prism_tools::session::SHELL
    }

    /// Whether the Text window shows: open, and only with its tool.
    pub(crate) fn text_shown(&self) -> bool {
        self.panels.text && self.active_tool == prism_tools::session::TEXT_TOOL
    }

    /// Whether the Array window shows: open, and only with its tool.
    pub(crate) fn array_shown(&self) -> bool {
        self.panels.array && self.active_tool == prism_tools::session::ARRAY_TOOL
    }

    /// Whether the Loft window shows: open, and only with its tool.
    pub(crate) fn loft_shown(&self) -> bool {
        self.panels.loft && self.active_tool == prism_tools::session::LOFT
    }

    /// Whether the Fillet window shows: open, and only with its tool
    /// (brief 29).
    pub(crate) fn fillet_shown(&self) -> bool {
        self.panels.fillet && self.active_tool == prism_tools::session::FILLET
    }

    /// Whether Model Health is open (its checks run only then).
    pub fn health_open(&self) -> bool {
        self.panels.health
    }

    /// Whether the Solids window (Solid > Validate and Heal) is open.
    pub fn solids_open(&self) -> bool {
        self.panels.solids
    }

    /// Whether Model Health's problems are drawn in the model.
    pub fn health_marks(&self) -> bool {
        self.panels.health && !self.panels.health_marks_off
    }

    pub fn ui_open_pub(&self) -> bool {
        self.ui_open()
    }

    /// What a menu row says: the action's name, or a recent file's name.
    /// None for a row that is hidden (an empty recent slot, or "No recent
    /// files" once there are some).
    pub fn label(&self, id: &str) -> Option<String> {
        let name = self.reg.get(id)?.name;
        match id.strip_prefix("file.recent") {
            Some("") => self.recent.is_empty().then(|| name.to_owned()),
            Some(n) => {
                let i = n.parse::<usize>().ok()?.checked_sub(1)?;
                self.recent.get(i).cloned()
            }
            None => Some(name.to_owned()),
        }
    }

    /// Set a toggle's check mark (from state kept elsewhere, such as the
    /// view style in the session).
    pub fn set_on(&mut self, id: &'static str, on: bool) {
        if on {
            self.toggles.insert(id);
        } else {
            self.toggles.remove(id);
        }
    }

    pub fn is_on(&self, id: &str) -> bool {
        self.toggles.contains(id)
    }

    pub(crate) fn checked(&self, id: &str) -> bool {
        match self.reg.get(id).map(|a| a.check) {
            Some(Check::ActiveTool) => self.active_tool == id,
            Some(Check::Toggle) => self.is_on(id),
            _ => false,
        }
    }

    pub(crate) fn enabled(&self, id: &str) -> bool {
        self.reg.enabled(id, &self.rules)
    }

    /// The key an action shows in menus and tooltips.
    pub(crate) fn key_label(&self, id: &str) -> String {
        self.keymap
            .primary(id)
            .map(|c| c.label(self.platform))
            .unwrap_or_default()
    }

    /// Tooltip text: name, key, and why it is greyed.
    pub(crate) fn tip(&self, id: &str) -> String {
        let Some(a) = self.reg.get(id) else {
            return String::new();
        };
        let mut t = a.name.to_owned();
        let key = self.key_label(id);
        if !key.is_empty() {
            t.push_str("   ");
            t.push_str(&key);
        }
        if let Some(why) = self.reg.why_disabled(id, &self.rules) {
            t.push_str("   ·   ");
            t.push_str(why);
        }
        t
    }

    /// Run an action, if it can run now.
    pub fn run(&mut self, id: &'static str, source: Source) {
        let Some(a) = self.reg.get(id).cloned() else {
            return;
        };
        if !self.enabled(id) {
            return;
        }
        match a.run {
            Run::NotBuilt => return,
            Run::Tool => {
                self.active_tool = id;
                self.note = None;
                // The Paint Bucket brings its Materials window (owner,
                // 2026-11-12).
                if id == "tool.paint" {
                    self.panels.materials = true;
                }
                // The lamps' tools bring the Lights window (brief 69).
                if prism_tools::session::light_tool(id) {
                    self.panels.lights = true;
                    self.panels.folded.remove(lights::TITLE);
                }
                // The Fillet tool brings its settings window (brief 29).
                if id == prism_tools::session::FILLET {
                    self.panels.fillet = true;
                    self.panels.folded.remove("Fillet");
                }
                // So does Shell / Thicken (brief 42).
                if id == prism_tools::session::SHELL {
                    self.panels.shell = true;
                    self.panels.folded.remove("Shell / Thicken");
                }
                // So does the Text tool (Annotation & Sections part 3).
                if id == prism_tools::session::TEXT_TOOL {
                    self.panels.text = true;
                    self.panels.folded.remove("Text");
                }
                // So does the Array tool (Shapes & Placement part 2).
                if id == prism_tools::session::ARRAY_TOOL {
                    self.panels.array = true;
                    self.panels.folded.remove("Array");
                }
                // So does the Hole tool (Shapes & Placement part 6).
                if id == prism_tools::session::HOLE_TOOL {
                    self.panels.hole = true;
                    self.panels.folded.remove("Hole");
                }
                // So does Bend / Twist / Taper (Shapes & Placement 7d).
                if id == prism_tools::session::DEFORM_TOOL {
                    self.panels.deform = true;
                    self.panels.folded.remove(deforming::TITLE);
                }
                // So does Draft Angle (Shapes & Placement part 6).
                if id == prism_tools::session::DRAFT_TOOL {
                    self.panels.draft = true;
                    self.panels.folded.remove("Draft Angle");
                }
                // So does the Primitives tool (Shapes & Placement part 4).
                if id == prism_tools::session::PRIM_TOOL {
                    self.panels.prim = true;
                    self.panels.folded.remove("Primitives");
                }
                // So does the Loft tool (brief 34).
                if id == prism_tools::session::LOFT {
                    self.panels.loft = true;
                    self.panels.folded.remove("Loft");
                }
            }
            Run::Event => {
                // A kind from the Primitives menu is the tool with that kind.
                if id.starts_with("prim.") {
                    self.active_tool = prism_tools::session::PRIM_TOOL;
                    self.note = None;
                    self.panels.prim = true;
                    self.panels.folded.remove("Primitives");
                }
                if a.check == Check::Toggle && !self.toggles.remove(id) {
                    self.toggles.insert(id);
                }
                self.status = a.name.to_owned();
            }
            Run::Command => {
                match id {
                    "help.features" => self.features_open = true,
                    "win.components" => {
                        self.components.get_or_insert_with(Default::default);
                    }
                    "win.outliner" => self.panels.outliner = true,
                    "win.info" => self.panels.info = true,
                    "win.inspector" => self.panels.inspector = true,
                    "win.tags" => self.panels.tags = true,
                    "tol.mod" => {
                        self.panels.fit = true;
                        self.panels.folded.remove(fitting::TITLE);
                    }
                    "win.soften" => {
                        self.panels.soften = true;
                        self.panels.folded.remove(softening::TITLE);
                    }
                    "fit.helper" => {
                        self.panels.fit_helper = true;
                        self.panels.folded.remove(fit_helper::TITLE);
                    }
                    "win.wheel" => {
                        self.panels.wheel = true;
                        self.panels.folded.remove(wheels::WHEEL);
                    }
                    "win.align" => {
                        self.panels.align = true;
                        self.panels.folded.remove("Align");
                    }
                    "win.distribute" => {
                        self.panels.distribute = true;
                        self.panels.folded.remove("Distribute");
                    }
                    "win.health" => self.panels.health = true,
                    "solid.heal" => {
                        self.panels.solids = true;
                        self.panels.folded.remove("Solids");
                    }
                    "win.materials" | "render.materials" => self.panels.materials = true,
                    "render.settings" => {
                        self.panels.render = true;
                        self.panels.folded.remove(render_settings::TITLE);
                    }
                    "render.lights" | "render.env" => {
                        self.panels.lights = true;
                        self.panels.folded.remove(lights::TITLE);
                    }
                    "win.timelapse" => self.panels.timelapse = true,
                    // The timeline shows while the recording plays back:
                    // open the playback (and its window) at once.
                    "win.timeline" => {
                        self.panels.timelapse = true;
                        self.panels.folded.remove("Timelapse");
                        let t = &self.panel_data.timelapse;
                        if !t.open && t.steps > 0 {
                            self.panel_ops.push(panels::PanelOp::Timelapse(
                                prism_tools::session::TimelapseOp::Open,
                            ));
                        }
                    }
                    "view.edittoolbars" => self.toolbars.editing = true,
                    "view.toolbars" => self.toolbars.window = true,
                    "help.mcp" => self.mcp_open = true,
                    "win.prefs" => self.prefs_open = true,
                    "help.about" => self.about_open = true,
                    "help.menus" if self.system_menu => {
                        self.status_note(
                            "The menus are at the top of the screen: Ctrl+F2 opens them.".into(),
                        );
                    }
                    "help.menus" => {
                        self.open_menu(MenuKind::Bar(0));
                        // The first item is ready for Enter and the arrows.
                        let first = Entry::from_items(self.reg.menubar()[0].1)
                            .iter()
                            .position(|e| menus::selectable(self, e));
                        if let Some(m) = &mut self.menu {
                            m.levels[0].highlight = first;
                        }
                    }
                    "help.hints" => self.panels.hints = true,
                    "render.view" => {
                        let on = !self.render.open;
                        self.render.open = on;
                        self.set_on(id, on);
                        // Its settings come and go with it, unless they
                        // were open already.
                        if on {
                            self.render.brought = !self.panels.render;
                            self.panels.render = true;
                            self.panels.folded.remove(render_settings::TITLE);
                        } else if std::mem::take(&mut self.render.brought) {
                            self.panels.render = false;
                        }
                    }
                    "render.final" => {
                        self.render.start = true;
                    }
                    "help.feel" => {
                        self.panels.feel = true;
                        self.panels.folded.remove(feel::TITLE);
                    }
                    "view.smart" => {
                        let mut p = self.prefs.clone();
                        p.smart_guides = !p.smart_guides;
                        prefs::set(self, p);
                        self.set_on(id, self.prefs.smart_guides);
                    }
                    "view.effects" => {
                        let mut p = self.prefs.clone();
                        p.effects = !p.effects;
                        prefs::set(self, p);
                        self.set_on(id, self.prefs.effects);
                    }
                    "render.denoise" => {
                        let mut p = self.prefs.clone();
                        p.denoise = !p.denoise;
                        prefs::set(self, p);
                        self.set_on(id, self.prefs.denoise);
                    }
                    "help.update" => {
                        self.updates_open = true;
                        self.updater.check();
                    }
                    "view.resettoolbars" => {
                        let names = dock::names(self);
                        self.toolbars.layout = crate::toolbars::Layout::default_for(&names);
                    }
                    "view.settings" | "view.linew" | "view.outline" | "view.edges"
                    | "view.faces" | "view.styles" | "view.sunset" => self.panels.view = true,
                    "help.search" => self.palette = Some(palette::Palette::default()),
                    "help.keys" | "win.hotkeys" => {
                        self.hotkeys.get_or_insert_with(HotkeysWindow::default);
                    }
                    _ => {
                        if a.check == Check::Toggle && !self.toggles.remove(id) {
                            self.toggles.insert(id);
                        }
                    }
                }
                self.status = a.name.trim_end_matches('…').to_owned();
            }
        }
        // Every command closes the menus but the one that opens them.
        if id != "help.menus" {
            self.menu = None;
        }
        self.events.push(ActionEvent { id, source });
    }

    fn ui_open(&self) -> bool {
        self.menu.is_some()
            || self.palette.is_some()
            || self.features_open
            || self.hotkeys.is_some()
            || self.toolbars.editing
            || self.toolbars.window
            || self.updates_open
            || self.mcp_open
            || self.prefs_open
            || self.about_open
    }

    /// Whether a window is docked in the side column. These windows do
    /// not take the keyboard or dim the viewport.
    pub(crate) fn side_open(&self) -> bool {
        self.components.is_some()
            || self.panels.any_open()
            || self.fillet_shown()
            || self.loft_shown()
            || self.shell_shown()
            || self.text_shown()
            || self.array_shown()
            || self.prim_shown()
            || self.draft_shown()
            || self.hole_shown()
            || self.deform_shown()
    }

    /// Close the topmost open thing (Esc rule, step 2).
    fn close_top(&mut self) {
        if self.menu.is_some() {
            self.menu = None;
        } else if self.toolbars.editing {
            self.toolbars.editing = false;
        } else if self.toolbars.window {
            self.toolbars.window = false;
        } else if self.updates_open {
            self.updates_open = false;
        } else if self.mcp_open {
            self.mcp_open = false;
        } else if self.prefs_open {
            self.prefs_open = false;
        } else if self.about_open {
            self.about_open = false;
        } else if self.palette.is_some() {
            self.palette = None;
        } else if let Some(h) = &mut self.hotkeys {
            if !h.cancel_pending() {
                self.hotkeys = None;
            }
        } else {
            self.features_open = false;
        }
    }

    /// A key was pressed. Returns true if the chrome used it.
    /// `typing` is true while a text field has the keyboard.
    pub fn key(&mut self, press: &KeyPress, typing: bool) -> bool {
        if let Some(h) = &mut self.hotkeys
            && h.recording()
        {
            h.record(press, &mut self.keymap, &self.reg, self.platform);
            self.save_keymap();
            return true;
        }
        if press.code == "Escape" {
            let state = EscState {
                operation: false,
                ui_open: self.ui_open(),
                in_group: false,
            };
            return match on_esc(state) {
                EscAction::CloseUi => {
                    self.close_top();
                    true
                }
                _ => false,
            };
        }
        // Menus and search use the arrows and Enter themselves.
        if typing || self.menu.is_some() || self.palette.is_some() || press.is_modifier() {
            return false;
        }
        // The timeline's keys (Delete, Ctrl+C...) while it has the focus.
        if timeline::key(self, press) {
            return true;
        }
        let chord = press.chord(self.platform);
        let found = self
            .keymap
            .lookup(&chord, actions::registry::Mode::All)
            .and_then(|id| self.reg.get(id))
            .map(|a| a.id);
        match found {
            Some(id) => {
                self.run(id, Source::Key);
                true
            }
            None => false,
        }
    }

    pub(crate) fn save_keymap(&self) {
        if self.persist {
            storage::save_keymap(&self.keymap.to_json());
        }
    }

    /// Open a menu (replacing any open one).
    pub(crate) fn open_menu(&mut self, kind: MenuKind) {
        self.menu_serial += 1;
        self.menu = Some(OpenMenu {
            kind,
            levels: vec![Level::default()],
            serial: self.menu_serial,
        });
    }

    /// Open the right-click menu at `at` for `sel`.
    pub fn open_context(&mut self, at: Pos2, sel: Selection) {
        self.open_menu(MenuKind::Context {
            at,
            heading: sel.label(),
            entries: actions::registry::prune(actions::registry::context_menu(sel), &|id| {
                self.enabled(id)
            }),
        });
    }

    /// Draw the frame and everything that floats over it.
    pub fn show(&mut self, ctx: &Context) -> Layout {
        let layout = frame::show(self, ctx);
        if let Some(l) = self.toolbars.take_changed()
            && self.persist
        {
            storage::save_toolbars(&l.to_json());
        }
        render_view::show(self, ctx, layout.viewport);
        menus::show(self, ctx);
        dock::open_menu(self);
        palette::show(self, ctx);
        features::show(self, ctx);
        hotkeys::show(self, ctx);
        panels::show(self, ctx);
        materials::show(self, ctx, layout.viewport);
        toolbar_list::show(self, ctx);
        updates::show(self, ctx);
        mcp_window::show(self, ctx);
        prefs::show(self, ctx);
        prefs::about(self, ctx);
        layout
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chrome() -> Chrome {
        let reg = Registry::new();
        Chrome::with_keymap(
            Platform::Windows,
            Keymap::from_preset(Preset::SketchUp, &reg),
        )
    }

    fn press(code: &str) -> KeyPress {
        KeyPress {
            code: code.into(),
            ctrl: false,
            cmd: false,
            shift: false,
            alt: false,
        }
    }

    #[test]
    fn keys_pick_tools_and_send_events() {
        let mut c = chrome();
        assert!(c.key(&press("KeyL"), false));
        assert_eq!(c.active_tool, "tool.line");
        assert!(c.checked("tool.line") && !c.checked("tool.select"));
        assert_eq!(
            c.events.last(),
            Some(&ActionEvent {
                id: "tool.line",
                source: Source::Key
            })
        );
        // While typing in a field, letters are text, not shortcuts.
        assert!(!c.key(&press("KeyR"), true));
        assert_eq!(c.active_tool, "tool.line");
    }

    #[test]
    fn greyed_actions_do_nothing() {
        let mut c = chrome();
        c.run("conv.curve", Source::Menu);
        c.run("edit.undo", Source::Menu); // nothing to undo
        assert!(c.events.is_empty());
    }

    /// Everyday Commands part 4: Ctrl+U turns Smart Guides off and on, and
    /// the preference keeps it.
    #[test]
    fn ctrl_u_switches_smart_guides() {
        let mut c = chrome();
        assert!(c.prefs.smart_guides, "on by default");
        let mut ctrl_u = press("KeyU");
        ctrl_u.ctrl = true;
        assert!(c.key(&ctrl_u, false));
        assert!(!c.prefs.smart_guides && !c.checked("view.smart"));
        assert_eq!(c.events.last().map(|e| e.id), Some("view.smart"));
        c.run("view.smart", Source::Menu);
        assert!(c.prefs.smart_guides && c.checked("view.smart"));
    }

    #[test]
    fn esc_closes_the_topmost_thing_first() {
        let mut c = chrome();
        let mut shift_s = press("KeyS");
        shift_s.shift = true;
        assert!(c.key(&shift_s, false));
        assert!(c.palette.is_some(), "Shift+S opens command search");
        c.run("help.features", Source::Menu);
        c.open_context(Pos2::ZERO, Selection::default());
        assert!(c.key(&press("Escape"), false));
        assert!(c.menu.is_none() && c.palette.is_some());
        assert!(c.key(&press("Escape"), false));
        assert!(c.palette.is_none() && c.features_open);
        assert!(c.key(&press("Escape"), false));
        assert!(!c.features_open);
        assert!(!c.key(&press("Escape"), false), "nothing left to close");
    }

    #[test]
    fn while_a_menu_is_open_shortcuts_wait() {
        let mut c = chrome();
        c.open_menu(MenuKind::Bar(0));
        assert!(!c.key(&press("KeyL"), false));
        assert_eq!(c.active_tool, "tool.select");
    }

    #[test]
    fn recording_a_conflicting_key_offers_the_choices() {
        let mut c = chrome();
        c.run("win.hotkeys", Source::Menu);
        let h = c.hotkeys.as_mut().expect("open");
        h.start_recording("tool.rect", 0);
        assert!(
            c.key(&press("KeyL"), false),
            "the press goes to the recorder"
        );
        let h = c.hotkeys.as_ref().expect("open");
        assert_eq!(h.pending_others(), Some(vec!["tool.line".to_owned()]));
        // Nothing changed until a choice is made.
        assert_eq!(
            c.keymap.lookup(
                &Chord::parse("L").expect("parses"),
                crate::actions::registry::Mode::All
            ),
            Some("tool.line")
        );
        // Esc drops the choice and keeps the window open.
        assert!(c.key(&press("Escape"), false));
        assert!(
            c.hotkeys
                .as_ref()
                .is_some_and(|h| h.pending_others().is_none())
        );
    }

    #[test]
    fn the_toolbars_window_opens_and_esc_closes_it() {
        let mut c = chrome();
        assert!(c.enabled("view.toolbars"));
        c.run("view.toolbars", Source::Menu);
        assert!(c.toolbars.window && c.ui_open());
        assert!(c.key(&press("Escape"), false));
        assert!(!c.toolbars.window);
    }

    #[test]
    fn check_for_updates_opens_its_window() {
        let mut c = chrome();
        assert!(c.enabled("help.update"));
        c.run("help.update", Source::Menu);
        assert!(c.updates_open);
        // Tests are builds made by hand: nothing to compare with.
        assert_eq!(c.updater.status(), crate::update::Status::Local);
        assert!(c.key(&press("Escape"), false));
        assert!(!c.updates_open);
    }

    #[test]
    fn preferences_about_and_tool_hints_open_and_close() {
        let mut c = chrome();
        for id in ["win.prefs", "help.about"] {
            assert!(c.enabled(id), "{id}");
            c.run(id, Source::Menu);
            assert!(c.ui_open(), "{id}");
            assert!(c.key(&press("Escape"), false));
            assert!(!c.ui_open(), "{id}");
        }
        // The hint panel docks in the side column, like the Outliner.
        c.run("help.hints", Source::Menu);
        assert!(c.panels.hints && c.side_open() && !c.ui_open());
    }

    /// F10 opens the first menu with its first item picked; the arrows go
    /// on from there. On a Mac it says where the menus are.
    #[test]
    fn f10_opens_the_menus() {
        let mut c = chrome();
        assert!(c.key(&press("F10"), false));
        let m = c.menu.as_ref().expect("open");
        assert!(matches!(m.kind, MenuKind::Bar(0)) && m.levels[0].highlight.is_some());
        assert!(c.key(&press("Escape"), false));
        assert!(c.menu.is_none());
        c.system_menu = true;
        assert!(c.key(&press("F10"), false) && c.menu.is_none());
    }

    /// Render > Render View opens its window, and closes it again.
    #[test]
    fn the_render_view_opens_and_closes() {
        let mut c = chrome();
        assert!(c.enabled("render.view"));
        c.run("render.view", Source::Menu);
        assert!(c.render.open && !c.ui_open());
        // The usual view: nothing is traced yet.
        assert_eq!((c.render.samples, c.render.paused), (0, false));
        // Its settings open with it, and go with it.
        assert!(c.panels.render && c.is_on("render.view"));
        c.run("render.view", Source::Menu);
        assert!(!c.render.open && !c.panels.render && !c.is_on("render.view"));
        // Settings that were open already stay.
        c.run("render.settings", Source::Menu);
        c.run("render.view", Source::Menu);
        c.run("render.view", Source::Menu);
        assert!(!c.render.open && c.panels.render);
        // The denoiser is on until switched off.
        assert!(c.prefs.denoise);
        c.run("render.denoise", Source::Menu);
        assert!(!c.prefs.denoise && !c.is_on("render.denoise"));
        c.run("render.denoise", Source::Menu);
        assert!(c.prefs.denoise && c.is_on("render.denoise"));
        // Its materials are the Materials window's.
        c.panels.materials = false;
        c.run("render.materials", Source::Menu);
        assert!(c.panels.materials);
        c.run("render.final", Source::Menu);
        assert!(c.render.start);
        c.run("render.settings", Source::Menu);
        assert!(c.panels.render && c.side_open());
        for id in ["render.lights", "render.env", "tool.spotlight"] {
            c.panels.lights = false;
            c.run(id, Source::Menu);
            assert!(c.panels.lights, "{id}");
        }
    }

    /// The Feel Panel docks at the side, and shows the preferences' values.
    #[test]
    fn the_feel_panel_opens_and_resets() {
        let mut c = chrome();
        assert!(c.enabled("help.feel"));
        c.run("help.feel", Source::Menu);
        assert!(c.panels.feel && c.side_open() && !c.ui_open());
        let mut p = c.prefs.clone();
        p.inference.aperture = 2.0;
        p.ease_zoom = false;
        p.smart_guides = false;
        p.reset_feel();
        assert_eq!(p.inference, prism_infer::Settings::default());
        assert!(p.ease_zoom && !p.smart_guides, "only the feel");
    }

    #[test]
    fn preferences_are_kept_in_range() {
        let mut c = chrome();
        let mut p = c.prefs.clone();
        p.inference.aperture = 50.0;
        prefs::set(&mut c, p);
        assert_eq!(c.prefs.inference.aperture, crate::prefs::APERTURE.1);
    }

    #[test]
    fn toggles_check_and_uncheck() {
        let mut c = chrome();
        c.run("help.debug", Source::Menu);
        assert!(c.is_on("help.debug") && c.checked("help.debug"));
        c.run("help.debug", Source::Menu);
        assert!(!c.is_on("help.debug"));
    }

    /// The Camera menu ticks the lens in use (the app sets it from the
    /// session every frame).
    #[test]
    fn the_lens_in_use_is_ticked() {
        let mut c = chrome();
        c.set_on("cam.persp", true);
        c.set_on("cam.parallel", false);
        assert!(c.checked("cam.persp") && !c.checked("cam.parallel"));
        c.set_on("cam.persp", false);
        c.set_on("cam.parallel", true);
        assert!(!c.checked("cam.persp") && c.checked("cam.parallel"));
    }

    /// Choosing the Paint Bucket opens the Materials window (owner,
    /// 2026-11-12).
    #[test]
    fn the_paint_bucket_opens_the_materials_window() {
        let mut c = chrome();
        assert!(!c.panels.materials);
        c.run("tool.paint", Source::Key);
        assert_eq!(c.active_tool, "tool.paint");
        assert!(c.panels.materials && !c.side_open(), "it floats");
    }

    /// Solid > Validate and Heal opens the Solids window, unfolded
    /// (brief 37).
    #[test]
    fn validate_and_heal_opens_the_solids_window() {
        let mut c = chrome();
        c.panels.folded.insert("Solids");
        assert!(!c.solids_open());
        c.run("solid.heal", Source::Menu);
        assert!(c.solids_open() && c.panels_open());
        assert!(!c.panels.folded.contains("Solids"));
    }

    /// Choosing the Fillet tool opens its window, unfolded; it is shown
    /// only while that tool is active (brief 29).
    #[test]
    fn the_fillet_tool_opens_its_window_only_while_active() {
        let mut c = chrome();
        assert!(!c.fillet_shown() && !c.side_open());
        c.panels.folded.insert("Fillet");
        c.run("tool.fillet", Source::Key);
        assert!(c.fillet_shown() && c.side_open() && c.panels_open());
        assert!(!c.panels.folded.contains("Fillet"));
        c.run("tool.select", Source::Key);
        assert!(!c.fillet_shown() && !c.side_open(), "not with another tool");
        c.run("tool.fillet", Source::Key);
        assert!(c.fillet_shown());
    }

    /// Shell / Thicken brings its window the same way (brief 42).
    #[test]
    fn the_shell_tool_opens_its_window_only_while_active() {
        let mut c = chrome();
        c.panels.folded.insert("Shell / Thicken");
        c.run("tool.shell", Source::Key);
        assert!(c.shell_shown() && c.side_open() && c.panels_open());
        assert!(!c.panels.folded.contains("Shell / Thicken"));
        c.run("tool.select", Source::Key);
        assert!(!c.shell_shown() && !c.side_open(), "not with another tool");
    }

    /// The Text tool brings its window the same way (Annotation & Sections
    /// part 3).
    #[test]
    fn the_text_tool_opens_its_window_only_while_active() {
        let mut c = chrome();
        assert!(!c.text_shown() && !c.side_open());
        c.panels.folded.insert("Text");
        c.run("tool.text", Source::Key);
        assert!(c.text_shown() && c.side_open() && c.panels_open());
        assert!(!c.panels.folded.contains("Text"));
        c.run("tool.select", Source::Key);
        assert!(!c.text_shown() && !c.side_open(), "not with another tool");
    }

    /// The Loft tool brings its window the same way (brief 34).
    #[test]
    fn the_loft_tool_opens_its_window_only_while_active() {
        let mut c = chrome();
        assert!(!c.loft_shown() && !c.side_open());
        c.run("tool.loft", Source::Key);
        assert!(c.loft_shown() && c.side_open() && c.panels_open());
        c.run("tool.select", Source::Key);
        assert!(!c.loft_shown() && !c.side_open());
    }
}
