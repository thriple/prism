//! The action registry: every tool, command and setting, with its menu path,
//! default key, "enabled when" rule, and whether Rust can run it yet.

use std::collections::HashMap;

use super::table::{self, ACTIONS, BEHAVIOURS, DOCK, MENUBAR};
use super::table_types::Item;

/// What happens when an action runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Run {
    /// Not built yet: shown greyed out, cannot run.
    NotBuilt,
    /// Picks a tool. The tools themselves come in later chunks.
    Tool,
    /// Sends an event that later chunks will handle (New, Select All…).
    Event,
    /// Done in this app now (opens a window, toggles a panel).
    Command,
}

/// When an action can run, beyond being built.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum When {
    Always,
    CanUndo,
    CanRedo,
    HasSelection,
    /// Groups are selected (Explode).
    HasGroups,
    /// A live feature is selected (Explode Fillet / Chamfer).
    HasFeature,
    /// The document has a section plane (Annotation & Sections part 1).
    HasSections,
    /// The document has a dimension (Annotation & Sections part 2).
    HasDimensions,
    /// The document has a construction plane (Annotation & Sections part 4).
    HasWorkPlanes,
    HasLights,
    /// The document has a joint (Fit & Mechanisms part 1).
    HasJoints,
    /// A recent-file slot: enabled while that many files are remembered.
    Recent(usize),
    /// A label only ("No recent files").
    Never,
}

/// Whether a menu item shows a check mark, and why.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Check {
    None,
    /// Checked while this tool is the active one.
    ActiveTool,
    /// Checked while its setting is on.
    Toggle,
}

/// Modes (PLAN 1.11) are not built yet; every action applies in all of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    All,
}

impl Mode {
    pub fn label(self) -> &'static str {
        match self {
            Mode::All => "All modes",
        }
    }
}

/// One registered action.
#[derive(Clone, Debug)]
pub struct Action {
    pub id: &'static str,
    pub name: &'static str,
    /// Menus leading to it, top first ("Edit", "Hide & Lock").
    pub menu_path: Vec<&'static str>,
    /// Default key in the SketchUp preset, in the prototype's notation.
    pub default_key: &'static str,
    pub run: Run,
    pub when: When,
    pub check: Check,
    pub mode: Mode,
}

impl Action {
    /// Built means Rust does what the action promises. Picking a tool whose
    /// behaviour is not built yet, or sending an event nobody handles, is not.
    pub fn built(&self) -> bool {
        self.run != Run::NotBuilt
    }
}

/// What the "enabled when" rules look at.
#[derive(Clone, Copy, Debug, Default)]
pub struct Context {
    pub can_undo: bool,
    pub can_redo: bool,
    pub has_selection: bool,
    /// Groups are selected.
    pub has_groups: bool,
    /// A live feature (a fillet or chamfer) is selected.
    pub has_feature: bool,
    /// The document has a section plane.
    pub has_sections: bool,
    /// The document has a dimension.
    pub has_dimensions: bool,
    /// The document has a construction plane.
    pub has_work_planes: bool,
    pub has_lights: bool,
    /// The document has a joint.
    pub has_joints: bool,
    /// How many recent files are remembered.
    pub recent: usize,
}

/// Actions Rust runs in this chunk (opens a window, toggles a panel).
const COMMANDS: [&str; 48] = [
    // The Soften Edges window (Drawing & Edit Polish part 3).
    "win.soften",
    // The Tolerance window (Fit & Mechanisms part 4).
    "tol.mod",
    // The Fit Helper window (part 5).
    "fit.helper",
    // The Timelapse window and the timeline (brief 60).
    "win.timelapse",
    "win.timeline",
    // Effects (brief 47): kept in the preferences.
    "view.effects",
    // Solids & CAD part 1 (brief 37): opens the Solids window.
    "solid.heal",
    // Everyday Commands part 4 (brief 33): kept in the preferences.
    "view.smart",
    // Everyday Commands part 3 (brief 33).
    "win.prefs",
    "help.about",
    // The menu bar from the keyboard (brief 68).
    "help.menus",
    "help.hints",
    // The Render View (brief 69).
    "render.view",
    // Kept in the preferences.
    "render.denoise",
    "render.settings",
    "render.final",
    "render.materials",
    "render.lights",
    "render.env",
    "help.feel",
    // MCP Server (brief 21).
    "help.mcp",
    // Updates (brief 20).
    "help.update",
    // Toolbars (brief 19).
    "view.toolbars",
    "view.edittoolbars",
    "view.resettoolbars",
    // View Settings: these open the View Settings window.
    "view.sunset",
    "view.settings",
    "view.linew",
    "view.outline",
    "view.edges",
    "view.faces",
    "view.styles",
    "win.health",
    "win.materials",
    "win.components",
    "win.wheel",
    "win.outliner",
    "win.info",
    "win.inspector",
    "win.tags",
    "win.align",
    "win.distribute",
    "help.features",
    "help.search",
    "help.keys",
    "win.hotkeys",
    "help.debug",
    "help.themedemo",
];
/// Prototype commands kept as events for later chunks.
const EVENTS: [&str; 8] = [
    "cmd:new",
    "cmd:undo",
    "cmd:redo",
    "cmd:delete",
    "cmd:selall",
    "cmd:desel",
    "cmd:extents",
    "cmd:shadow",
];
/// Settings that show a check mark while on.
const TOGGLES: [&str; 35] = [
    // The Render View and its denoiser (brief 69).
    "render.view",
    "render.denoise",
    // Glue Components (brief 62 part A): on by default.
    "edit.glue",
    // Check Fit (Fit & Mechanisms part 5).
    "fit.check",
    // The modeling recorder (brief 60): ticked while recording.
    "rec.model",
    "view.effects",
    "view.smart",
    "view.hidden",
    "view.compensated",
    "view.section",
    "view.sectionplanes",
    "view.dimensions",
    "view.cplanes",
    "view.lights",
    "view.snap",
    "view.wireframe",
    "view.basecolour",
    "view.colour",
    "view.textures",
    "light.sun",
    "light.default",
    "view.shadow",
    "view.guides",
    "show.faces",
    "show.lines",
    "show.points",
    "view.axes",
    "view.ground",
    "view.grid",
    "view.xray",
    "help.debug",
    "help.themedemo",
    "help.record",
    // The lens: one of the two is ticked (Camera menu).
    "cam.persp",
    "cam.parallel",
];

/// Decide how an imported action runs in Rust.
fn run_of(id: &str, proto_run: &str) -> Run {
    if COMMANDS.contains(&id) {
        Run::Command
    } else if id.starts_with("help.scene.")
        || id == "help.record"
        || id == "rec.model"
        || id == "view.guides"
        // View Settings: the toggles are handled by the session.
        || prism_view::view_style::TOGGLES.contains(&id)
        || id.starts_with("file.")
        || id == "exp.3mf"
        || id == "exp.gltf"
        || id == "exp.game"
        // Solids & CAD part 5b (brief 44).
        || id == "exp.step"
        // Solids & CAD part 6a (brief 45).
        || id == "exp.dxf"
        || id == "isect.model"
        || id == "isect.sel"
        // Everyday Commands part 2 (brief 33): the Camera menu.
        || id.starts_with("cam.v.")
        || matches!(id, "cam.persp" | "cam.parallel" | "cam.fov" | "cam.zoomsel")
        // Everyday Commands part 1 (brief 33).
        || id == "isect.ctx"
        || matches!(
            id,
            "edit.copy"
                | "edit.cut"
                | "edit.paste"
                | "edit.pasteip"
                | "edit.duplicate"
                | "edit.lock"
                | "edit.unlock"
        )
        // Groups & Components part 1: handled by the session.
        || id == "edit.group"
        || id == "edit.explode"
        || id == "edit.bake"
        || id == "edit.explode_feature"
        || id == "edit.remove_feature"
        // Part 2: components and mirroring.
        || id == "edit.comp"
        || id == "edit.unique"
        // Group Axes (brief 36).
        || id.starts_with("axes.")
        // Model Health.
        || id == "edit.revface"
        || id == "edit.orient"
        // Basic Materials 1c.
        || id == "edit.selmat"
        // Basic Materials part 3.
        || id == "tex.reset"
        // Freeform NURBS part 3: cage editing.
        || id == "cage.edit"
        || id == "cage.add"
        // Freeform NURBS part 4 (Loft left the menu 2026-12-03: the Loft
        // tool takes the selected curves).
        || id == "surf.revolve"
        // Freeform NURBS part 5.
        || id == "surf.sweep"
        || id == "surf.patch"
        // Exact Curves 4c.
        || id == "edit.soften"
        // Solids & CAD part 4 (brief 43).
        || id == "edit.weld"
        || id == "conv.curve"
        || id == "conv.patch"
        // Cage & Subdivision part 1 (brief 67).
        || id == "tool.subd"
        // Menu clean-up (2026-12-11).
        || id == "edit.open"
        // Part 3: hiding.
        || matches!(
            id,
            "edit.hide" | "edit.unhide" | "edit.unhideall" | "edit.unhidelast" | "edit.isolate"
        )
        // Glue and Cut opening (brief 62 part A).
        || id == "edit.glue"
        || id == "fit.check"
        || id == "edit.unglue"
        || id.starts_with("flip.")
        || id.starts_with("mirror.")
        // Shapes & Placement part 4: the kinds in the Primitives menu.
        || id.starts_with("prim.")
        // Shapes & Placement part 3: line up, space out, drop, centre.
        || id.starts_with("align.")
        || id.starts_with("dist.")
        || matches!(id, "edit.drop" | "edit.center")
        // Annotation & Sections part 1.
        || id.starts_with("section.")
        || id.starts_with("dim.")
        || id.starts_with("cplane.")
        || id.starts_with("lamp.")
        || id.starts_with("joint.")
        || id == "mech.sweep"
        || id == "win.nexttab"
        || id == "win.prevtab"
    {
        // The file actions (brief 08) are handled by the app.
        // Test scenes for the viewport (brief 04), handled by the app.
        Run::Event
    } else if prism_tools::session::TOOLS.contains(&id) {
        // Only tools the session really runs can be picked (DECISIONS #20):
        // the rest stay greyed until they are built, even partly.
        Run::Tool
    } else if EVENTS.contains(&proto_run) {
        Run::Event
    } else {
        Run::NotBuilt
    }
}

fn when_of(rule: &str) -> When {
    match rule {
        "undo" => When::CanUndo,
        "redo" => When::CanRedo,
        "sel" => When::HasSelection,
        _ => When::Always,
    }
}

/// The registry: every action, in the prototype's order.
pub struct Registry {
    actions: Vec<Action>,
    index: HashMap<&'static str, usize>,
}

impl Registry {
    pub fn new() -> Self {
        let mut paths: HashMap<&'static str, Vec<&'static str>> = HashMap::new();
        fn walk(
            items: &'static [Item],
            path: &mut Vec<&'static str>,
            out: &mut HashMap<&'static str, Vec<&'static str>>,
        ) {
            for item in items {
                match item {
                    Item::Action(id) => {
                        out.entry(id).or_insert_with(|| path.clone());
                    }
                    Item::Sub(name, sub) => {
                        path.push(name);
                        walk(sub, path, out);
                        path.pop();
                    }
                    Item::Separator => {}
                }
            }
        }
        for (menu, items) in MENUBAR {
            walk(items, &mut vec![*menu], &mut paths);
        }

        let actions: Vec<Action> = ACTIONS
            .iter()
            .map(|r| {
                let run = run_of(r.id, r.proto_run);
                Action {
                    id: r.id,
                    name: r.name,
                    menu_path: paths.get(r.id).cloned().unwrap_or_default(),
                    default_key: r.key,
                    run,
                    when: match r.id.strip_prefix("file.recent") {
                        Some("") => When::Never,
                        Some(n) => n.parse().map_or(When::Always, When::Recent),
                        None if matches!(
                            r.id,
                            "isect.sel"
                                | "edit.copy"
                                | "edit.cut"
                                | "edit.duplicate"
                                | "edit.group"
                                | "edit.comp"
                                | "edit.revface"
                                | "edit.soften"
                                | "edit.weld"
                                | "conv.curve"
                                | "conv.patch"
                                | "tool.subd"
                        ) =>
                        {
                            When::HasSelection
                        }
                        // Flip Along turns loose parts over too (2026-12-11).
                        None if r.id.starts_with("flip.") => When::HasSelection,
                        None if r.id.starts_with("section.") => When::HasSections,
                        None if r.id.starts_with("dim.") => When::HasDimensions,
                        None if r.id.starts_with("cplane.") => When::HasWorkPlanes,
                        None if r.id.starts_with("lamp.") => When::HasLights,
                        None if r.id.starts_with("joint.") => When::HasJoints,
                        None if r.id.starts_with("mirror.") => When::HasSelection,
                        // Groups, or loose faces and edges (brief 62).
                        None if r.id == "edit.hide" => When::HasSelection,
                        None if r.id == "edit.explode_feature" || r.id == "edit.remove_feature" => {
                            When::HasFeature
                        }
                        None if r.id == "edit.explode"
                            || r.id == "edit.unglue"
                            || r.id == "file.savecomp"
                            || r.id == "edit.unique"
                            || r.id == "edit.lock"
                            || r.id == "edit.unlock"
                            || r.id == "edit.isolate"
                            || r.id == "edit.open"
                            || r.id.starts_with("axes.") =>
                        {
                            When::HasGroups
                        }
                        None => when_of(r.when),
                    },
                    check: if run == Run::Tool {
                        Check::ActiveTool
                    } else if TOGGLES.contains(&r.id) {
                        Check::Toggle
                    } else {
                        Check::None
                    },
                    mode: Mode::All,
                }
            })
            .collect();
        let index = actions.iter().enumerate().map(|(i, a)| (a.id, i)).collect();
        Self { actions, index }
    }

    pub fn get(&self, id: &str) -> Option<&Action> {
        self.index.get(id).map(|&i| &self.actions[i])
    }

    pub fn all(&self) -> &[Action] {
        &self.actions
    }

    /// Whether the action can run now.
    pub fn enabled(&self, id: &str, ctx: &Context) -> bool {
        self.get(id).is_some_and(|a| {
            a.run != Run::NotBuilt
                && match a.when {
                    When::Always => true,
                    When::CanUndo => ctx.can_undo,
                    When::CanRedo => ctx.can_redo,
                    When::HasSelection => ctx.has_selection,
                    When::HasGroups => ctx.has_groups,
                    When::HasFeature => ctx.has_feature,
                    When::HasSections => ctx.has_sections,
                    When::HasDimensions => ctx.has_dimensions,
                    When::HasWorkPlanes => ctx.has_work_planes,
                    When::HasLights => ctx.has_lights,
                    When::HasJoints => ctx.has_joints,
                    When::Recent(n) => n <= ctx.recent,
                    When::Never => false,
                }
        })
    }

    /// Why an action cannot run, for its tooltip.
    pub fn why_disabled(&self, id: &str, ctx: &Context) -> Option<&'static str> {
        let a = self.get(id)?;
        if a.run == Run::NotBuilt {
            return Some("Not built yet");
        }
        match a.when {
            When::CanUndo if !ctx.can_undo => Some("Nothing to undo"),
            When::CanRedo if !ctx.can_redo => Some("Nothing to redo"),
            When::HasSelection if !ctx.has_selection => Some("Select something first"),
            When::HasGroups if !ctx.has_groups => Some("Select a group first"),
            When::HasFeature if !ctx.has_feature => Some("Select a fillet or chamfer first"),
            When::HasSections if !ctx.has_sections => Some("Place a section plane first"),
            When::HasDimensions if !ctx.has_dimensions => Some("Make a dimension first"),
            When::HasWorkPlanes if !ctx.has_work_planes => Some("Place a construction plane first"),
            When::HasLights if !ctx.has_lights => Some("Add a light first"),
            When::HasJoints if !ctx.has_joints => Some("Make a joint first"),
            When::Recent(n) if n > ctx.recent => Some("No file here yet"),
            When::Never => Some("Files you open or save are listed here"),
            _ => None,
        }
    }

    /// The top-level menus.
    pub fn menubar(&self) -> &'static [(&'static str, &'static [Item])] {
        MENUBAR
    }

    /// The tool dock's groups.
    pub fn dock(&self) -> &'static [(&'static str, &'static [&'static str])] {
        DOCK
    }

    /// The icon drawing for an action, if it has one.
    pub fn icon(&self, id: &str) -> Option<&'static str> {
        table::ICONS
            .iter()
            .find(|(i, _)| *i == id)
            .map(|(_, svg)| *svg)
    }

    /// All icons, for checking that each one draws.
    pub fn icons(&self) -> &'static [(&'static str, &'static str)] {
        table::ICONS
    }
}

impl Default for Registry {
    fn default() -> Self {
        Self::new()
    }
}

/// An owned menu entry, for menus built at run time (the context menu).
#[derive(Clone, Debug, PartialEq)]
pub enum Entry {
    Action(&'static str),
    Separator,
    Sub(&'static str, Vec<Entry>),
}

impl Entry {
    pub fn from_items(items: &'static [Item]) -> Vec<Entry> {
        items
            .iter()
            .map(|i| match i {
                Item::Action(id) => Entry::Action(id),
                Item::Separator => Entry::Separator,
                Item::Sub(name, sub) => Entry::Sub(name, Entry::from_items(sub)),
            })
            .collect()
    }
}

/// What is under the cursor or selected, for the right-click menu.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Selection {
    pub faces: usize,
    pub edges: usize,
    pub points: usize,
    pub groups: usize,
    /// A section plane, dimension, construction plane or joint picked
    /// with Alt + click or by right-click: "section", "dimension",
    /// "cplane", "joint" or "light".
    pub annotation: Option<&'static str>,
    /// A live feature is selected: "Fillet" or "Chamfer".
    pub feature: Option<&'static str>,
    /// Of the groups, how many are components.
    pub components: usize,
    /// A selected component has other copies (Make Unique).
    pub copies: bool,
    /// A selected component is glued (Unglue).
    pub glued: bool,
    /// A selected group is locked (Unlock rather than Lock).
    pub locked: bool,
    /// The selected faces' bodies can be smoothed (Smooth / Subdivide).
    pub smooth: bool,
    /// A selected face is freeform (its cage, Convert).
    pub freeform: bool,
    /// A selected edge is a NURBS curve (its cage).
    pub curves: bool,
}

impl Selection {
    pub fn is_empty(&self) -> bool {
        self.faces + self.edges + self.points + self.groups == 0 && self.annotation.is_none()
    }

    /// The menu's heading: "Empty space", "1 face", "2 faces, 3 edges".
    pub fn label(&self) -> String {
        match self.annotation {
            Some("section") => return "Section plane".to_owned(),
            Some("dimension") => return "Dimension".to_owned(),
            Some("cplane") => return "Construction plane".to_owned(),
            Some("joint") => return "Joint".to_owned(),
            Some("light") => return "Light".to_owned(),
            _ => {}
        }
        if let Some(name) = self.feature {
            return name.to_owned();
        }
        let parts: Vec<String> = [
            (self.groups, "group"),
            (self.faces, "face"),
            (self.edges, "edge"),
            (self.points, "point"),
        ]
        .into_iter()
        .filter(|(n, _)| *n > 0)
        .map(|(n, w)| format!("{n} {w}{}", if n > 1 { "s" } else { "" }))
        .collect();
        if parts.is_empty() {
            "Empty space".to_owned()
        } else {
            parts.join(", ")
        }
    }
}

/// The right-click menu for a selection, following the prototype's `onContext`.
pub fn context_menu(sel: Selection) -> Vec<Entry> {
    use Entry::{Action as A, Separator as S, Sub};
    match sel.annotation {
        Some("section") => {
            return vec![
                A("section.flip"),
                A("section.active"),
                S,
                A("section.delete"),
            ];
        }
        Some("dimension") => return vec![A("dim.delete")],
        Some("cplane") => return vec![A("cplane.active"), S, A("cplane.delete")],
        Some("light") => {
            return vec![
                A("lamp.switch"),
                A("lamp.solo"),
                A("render.lights"),
                S,
                A("lamp.delete"),
            ];
        }
        Some("joint") => {
            return vec![A("joint.stop"), A("joint.unstop"), S, A("joint.delete")];
        }
        _ => {}
    }
    if sel.feature.is_some() {
        return vec![
            A("edit.explode_feature"),
            A("edit.remove_feature"),
            A("edit.bake"),
            S,
            A("edit.desel"),
            A("win.info"),
        ];
    }
    if sel.is_empty() {
        return vec![
            A("edit.paste"),
            A("edit.pasteip"),
            S,
            A("edit.selall"),
            A("edit.unhidelast"),
            A("edit.unhideall"),
            S,
            A("edit.undo"),
            A("edit.redo"),
            S,
            A("cam.extents"),
            A("win.info"),
        ];
    }
    // Menu clean-up (owner, 2026-12-11): only what fits the selection, the
    // most particular first, with Flip Along high up; lines that cannot
    // run now are left out when the menu opens (`prune`).
    let loose = sel.faces + sel.edges + sel.points > 0;
    let groups = sel.groups > 0;
    let mut items = Vec::new();
    if groups && sel.groups == 1 && !loose {
        items.push(A("edit.open"));
    }
    items.push(Sub(
        "Flip Along",
        vec![A("flip.x"), A("flip.y"), A("flip.z")],
    ));
    if sel.faces > 0 {
        if sel.smooth {
            items.push(A("tool.subd"));
        }
        if sel.freeform {
            items.push(Sub("Cage", vec![A("cage.edit"), A("cage.add")]));
            items.push(A("conv.patch"));
        }
        items.extend([
            A("edit.revface"),
            A("edit.orient"),
            Sub("Texture", vec![A("tool.texture"), A("tex.reset")]),
            A("edit.selmat"),
        ]);
    }
    // Edges picked with their faces (a triple-click) come with them: the
    // edge lines show for edges picked on their own.
    if sel.edges > 0 && sel.faces == 0 {
        if sel.curves {
            items.push(Sub("Cage", vec![A("cage.edit"), A("cage.add")]));
        }
        items.extend([
            A("edit.soften"),
            A("win.soften"),
            A("edit.weld"),
            A("conv.curve"),
        ]);
    }
    if groups {
        items.push(A("edit.explode"));
        if sel.copies {
            items.push(A("edit.unique"));
        }
        if sel.components > 0 {
            items.push(A("file.savecomp"));
        }
        if sel.glued {
            items.push(A("edit.unglue"));
        }
    }
    items.push(S);
    if loose || sel.groups > 1 {
        items.push(A("edit.group"));
    }
    if loose || (groups && sel.components < sel.groups) {
        items.push(A("edit.comp"));
    }
    let mut arrange = vec![Sub(
        "Mirror Copy",
        vec![A("mirror.x"), A("mirror.y"), A("mirror.z")],
    )];
    if groups {
        arrange.extend([
            Sub(
                "Align",
                vec![
                    A("align.x.low"),
                    A("align.x.middle"),
                    A("align.x.high"),
                    S,
                    A("align.y.low"),
                    A("align.y.middle"),
                    A("align.y.high"),
                    S,
                    A("align.z.low"),
                    A("align.z.middle"),
                    A("align.z.high"),
                ],
            ),
            Sub("Distribute", vec![A("dist.x"), A("dist.y"), A("dist.z")]),
            A("edit.drop"),
            A("edit.center"),
        ]);
        if sel.groups > 1 {
            arrange.extend([S, A("win.align"), A("win.distribute")]);
        }
    }
    items.push(Sub("Arrange", arrange));
    if groups {
        items.push(Sub(
            "Axes",
            vec![A("axes.change"), A("axes.reset"), A("axes.centre")],
        ));
    }
    if groups || sel.faces > 0 {
        items.push(Sub(
            "Intersect Faces",
            vec![A("isect.model"), A("isect.sel"), A("isect.ctx")],
        ));
    }
    items.extend([S, A("edit.cut"), A("edit.copy"), A("edit.delete"), S]);
    items.extend([A("edit.hide"), A("edit.isolate")]);
    if groups {
        items.push(A(if sel.locked {
            "edit.unlock"
        } else {
            "edit.lock"
        }));
    }
    items.extend([S, A("cam.zoomsel"), A("win.info")]);
    items
}

/// The right-click menu as shown: lines `can_run` turns down are left out
/// (not greyed), then submenus left empty, and doubled or dangling
/// separators.
pub fn prune(entries: Vec<Entry>, can_run: &dyn Fn(&str) -> bool) -> Vec<Entry> {
    let kept: Vec<Entry> = entries
        .into_iter()
        .filter_map(|e| match e {
            Entry::Action(id) => can_run(id).then_some(Entry::Action(id)),
            Entry::Sub(name, sub) => {
                let sub = prune(sub, can_run);
                sub.iter()
                    .any(|x| !matches!(x, Entry::Separator))
                    .then_some(Entry::Sub(name, sub))
            }
            Entry::Separator => Some(Entry::Separator),
        })
        .collect();
    let mut out: Vec<Entry> = Vec::with_capacity(kept.len());
    for e in kept {
        let sep = matches!(e, Entry::Separator);
        if sep && (out.is_empty() || matches!(out.last(), Some(Entry::Separator))) {
            continue;
        }
        out.push(e);
    }
    if matches!(out.last(), Some(Entry::Separator)) {
        out.pop();
    }
    out
}

/// One line in the Planned Features window.
#[derive(Clone, Debug, PartialEq)]
pub struct Feature {
    pub name: &'static str,
    pub built: bool,
}

/// The Planned Features list: actions grouped by top-level menu (each once),
/// then the behaviours. Built means built in this Rust app.
pub fn planned_features(reg: &Registry) -> Vec<(&'static str, Vec<Feature>)> {
    let mut seen = std::collections::HashSet::new();
    seen.insert("file.recent"); // a placeholder, not a feature
    let mut groups = Vec::new();
    for (menu, items) in MENUBAR {
        let mut out = Vec::new();
        collect(items, &mut seen, &mut out);
        let feats = out
            .into_iter()
            .filter_map(|id| reg.get(id))
            .map(|a| Feature {
                name: a.name,
                built: a.built(),
            })
            .collect();
        groups.push((*menu, feats));
    }
    let behaviours = BEHAVIOURS
        .iter()
        .map(|(name, _prototype_has_it)| Feature {
            name,
            built: BUILT_BEHAVIOURS.contains(name),
        })
        .collect();
    groups.push(("Behaviours and feel", behaviours));
    groups
}

/// Behaviours from the prototype's list that the Rust app has now.
const BUILT_BEHAVIOURS: [&str; 39] = [
    "Hole: plain, counterbore and countersink holes in solid groups, live",
    "Draft Angle: lean selected flat faces about a neutral face",
    "Trim loose edges, Extend a free end (Alt), and Project Curves onto a face",
    "Primitives: box, cylinder, cone, sphere, torus and capsule that remember their sizes",
    "Align, Distribute, Drop to Face and Center on Origin for groups and components",
    "Duplicate Again (Ctrl+D) repeats the last copy; Ctrl before the first click copies",
    "Several tags per object, typed with Enter or clicked, and a Beverly list of suggested tags",
    "Name a new component as it is made (Inspector opens, Name field ready, Enter)",
    "Snap to grid (optional)",
    "Groups and components, open and exit",
    "Command search (Shift+S)",
    "Inference: endpoint, midpoint, on-edge, on-face, guides",
    "Hover-wake anchors and guide intersections",
    "Axis locks (arrows and Shift)",
    "Typed values in the measurement box",
    "Selectable points, edges and faces",
    "Snap target highlight (point and edge)",
    "No overlapping coplanar faces: overlaps are split, faces with holes",
    "Size-relative tolerance (mm to km)",
    "Esc cancels, then backs out",
    "Zoom to cursor, orbit around the point under the cursor",
    "Box select: window (left to right) and crossing (right to left), Shift toggles, Ctrl adds",
    "Keymap presets (SketchUp, Blender, Fusion)",
    "Push/Pull: stretch, extrude, Alt new loop",
    "Live ghost previews",
    "Tool memory: double-click or Enter repeats the last value",
    // Everyday Commands part 4 (brief 33).
    "Smart Guides: align and equal spacing (Move, Paste), equal sizes (Scale), matching angles and edges parallel to a neighbour's at any angle (Rotate), time budget, Ctrl+U",
    // Fillet Joins step C.
    "Fillet Joins: round many edges at once with clean corners (double-click a face, Shift-click, selection, whole lines)",
    // Export for Beverly (brief 35).
    "Export for game engines: groups and components as named objects in GLB, components shared",
    // Group Axes (brief 36).
    "Group axes: set a group's or component's origin and directions (Axes tool, Reset Axes, Axes to Centre)",
    // Annotation & Sections part 1.
    "Section planes: cut the model open in the viewport (Section Plane tool, Section Display)",
    // Annotation & Sections part 3.
    "Text: words set down as geometry in three bundled fonts (Text tool)",
    // Annotation & Sections part 4.
    "Model axes: set the whole model's origin and directions (Axes tool at the top level)",
    "Construction planes: a plane to draw on anywhere, with inference (Construction Plane tool)",
    // Annotation & Sections part 2.
    "Dimensions: measure between two points and label the length (Dimensions tool)",
    // Freeform NURBS parts 1 and 2: curves and surfaces are in the model.
    "Exact circles, arcs and NURBS",
    "Model Health: reversed faces, holes, interior faces, nesting counts",
    "Save, open and export",
    "Trackpad gestures",
];

fn collect(
    items: &'static [Item],
    seen: &mut std::collections::HashSet<&'static str>,
    out: &mut Vec<&'static str>,
) {
    for item in items {
        match item {
            Item::Action(id) => {
                if seen.insert(id) {
                    out.push(id);
                }
            }
            Item::Sub(_, sub) => collect(sub, seen, out),
            Item::Separator => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids_in(items: &[Entry], out: &mut Vec<&'static str>) {
        for e in items {
            match e {
                Entry::Action(id) => out.push(id),
                Entry::Sub(_, sub) => ids_in(sub, out),
                Entry::Separator => {}
            }
        }
    }

    /// Owner, 2026-11-16: every planned feature has a chunk that builds it
    /// (`docs/feature-map.md`), and every chunk named there is in the plan.
    #[test]
    fn every_unbuilt_feature_has_a_chunk() {
        let map = include_str!("../../../../docs/feature-map.md");
        let plan = include_str!("../../../../PLAN.md");
        let chunks: Vec<&str> = plan
            .lines()
            .filter_map(|l| l.strip_prefix("| **")?.split("** |").next())
            .collect();
        let rows: Vec<Vec<&str>> = map
            .lines()
            .filter(|l| l.starts_with("| ") && !l.starts_with("|---"))
            .map(|l| l.split('|').map(str::trim).collect())
            .collect();
        for r in &rows {
            let chunk = r[r.len() - 2];
            assert!(
                chunk == "Chunk" || chunks.contains(&chunk),
                "{chunk:?} is not a chunk in PLAN 6.0"
            );
        }
        let table_a = &map[map.find("## A.").unwrap()..map.find("## B.").unwrap()];
        let names: Vec<&str> = table_a
            .lines()
            .filter(|l| l.starts_with("| "))
            .filter_map(|l| l.split('|').nth(2).map(str::trim))
            .collect();
        let reg = Registry::new();
        for (_, feats) in planned_features(&reg) {
            for f in feats.iter().filter(|f| !f.built) {
                assert!(
                    names.contains(&f.name),
                    "{:?} is not built and has no chunk in docs/feature-map.md",
                    f.name
                );
            }
        }
    }

    #[test]
    fn every_action_has_a_menu_path() {
        let reg = Registry::new();
        let missing: Vec<_> = reg
            .all()
            .iter()
            .filter(|a| a.menu_path.is_empty())
            .map(|a| a.id)
            .collect();
        assert!(missing.is_empty(), "no menu path: {missing:?}");
    }

    /// View Settings part 1: the View menu's items work, except lighting
    /// and hidden geometry (part 2) and section display.
    /// Every behaviour ticked as built is one the Planned Features window
    /// lists (a misspelt name would stay unticked).
    #[test]
    fn every_built_behaviour_is_listed() {
        for b in BUILT_BEHAVIOURS {
            assert!(BEHAVIOURS.iter().any(|(n, _)| *n == b), "{b} is not listed");
        }
    }

    #[test]
    fn the_view_menu_is_built() {
        let reg = Registry::new();
        for id in prism_view::view_style::TOGGLES.into_iter().chain([
            "view.settings",
            "view.linew",
            "view.outline",
            "view.edges",
            "view.faces",
            "view.styles",
            "view.shadow",
            "view.sunset",
            "light.sun",
            "light.default",
            "view.hidden",
            "edit.unhide",
        ]) {
            assert!(reg.get(id).is_some_and(Action::built), "{id} is greyed");
        }
        // View Settings (with Lighting) is listed with the other windows.
        let (_, window) = reg
            .menubar()
            .iter()
            .find(|(n, _)| *n == "Window")
            .expect("a Window menu");
        let mut ids = Vec::new();
        ids_in(&Entry::from_items(window), &mut ids);
        assert!(ids.contains(&"view.settings"));
    }

    #[test]
    fn menus_dock_and_context_only_name_registered_actions() {
        let reg = Registry::new();
        let mut ids = Vec::new();
        for (_, items) in reg.menubar() {
            ids_in(&Entry::from_items(items), &mut ids);
        }
        for (_, group) in reg.dock() {
            ids.extend(group.iter());
        }
        for sel in [
            Selection::default(),
            Selection {
                faces: 1,
                edges: 2,
                points: 0,
                groups: 1,
                annotation: None,
                feature: None,
                ..Default::default()
            },
            Selection {
                annotation: Some("section"),
                ..Default::default()
            },
            Selection {
                annotation: Some("dimension"),
                ..Default::default()
            },
            Selection {
                annotation: Some("cplane"),
                ..Default::default()
            },
            Selection {
                annotation: Some("light"),
                ..Default::default()
            },
        ] {
            ids_in(&context_menu(sel), &mut ids);
        }
        for (id, _) in reg.icons() {
            ids.push(id);
        }
        let unknown: Vec<_> = ids.into_iter().filter(|id| reg.get(id).is_none()).collect();
        assert!(unknown.is_empty(), "not in the registry: {unknown:?}");
    }

    #[test]
    fn ids_are_unique_and_the_import_is_complete() {
        let reg = Registry::new();
        let mut ids: Vec<_> = reg.all().iter().map(|a| a.id).collect();
        let n = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), n, "duplicate ids");
        assert!(n > 180, "only {n} actions");
        assert!(reg.get("help.smartdemo").is_none(), "prototype-only helper");
        for id in [
            "file.docsettings",
            "help.pen",
            "script.console",
            "view.smart",
        ] {
            assert!(reg.get(id).is_some(), "{id} missing");
        }
        assert!(reg.menubar().iter().any(|(m, _)| *m == "Scripting"));
    }

    /// Exact Curves 6e: the curve tools are active, with menu paths, on
    /// the dock, and with their hotkeys; none is greyed any more.
    #[test]
    fn the_curve_tools_are_active() {
        let reg = Registry::new();
        let ctx = Context::default();
        for id in [
            "tool.circle",
            "tool.polygon",
            "tool.arc",
            "arc.2",
            "arc.3",
            "arc.c",
            "arc.p",
            "tool.fillet",
            "tool.followme",
        ] {
            let a = reg.get(id).expect(id);
            assert!(a.built() && reg.enabled(id, &ctx), "{id} is greyed");
            assert_eq!(a.run, Run::Tool, "{id}");
            assert!(!a.menu_path.is_empty(), "{id} has no menu path");
        }
        let docked: Vec<&str> = reg
            .dock()
            .iter()
            .flat_map(|(_, ids)| ids.iter().copied())
            .collect();
        for id in ["tool.circle", "tool.followme", "tool.fillet"] {
            assert!(docked.contains(&id), "{id} is not on the dock");
        }
        assert_eq!(reg.get("tool.circle").map(|a| a.default_key), Some("C"));
        assert_eq!(reg.get("tool.arc").map(|a| a.default_key), Some("A"));
    }

    /// Basic Materials 1b: the Paint Bucket is built (B, on the dock).
    #[test]
    fn the_paint_bucket_is_active() {
        let reg = Registry::new();
        let ctx = Context::default();
        let a = reg.get("tool.paint").expect("tool.paint");
        assert!(a.built() && reg.enabled("tool.paint", &ctx));
        assert_eq!(a.run, Run::Tool);
        assert_eq!(a.default_key, "B");
        assert!(!a.menu_path.is_empty());
        assert!(
            reg.dock()
                .iter()
                .any(|(_, ids)| ids.contains(&"tool.paint"))
        );
    }

    /// Brief 34: the Loft tool is built, in Draw > Surface and on the dock.
    #[test]
    fn the_loft_tool_is_active() {
        let reg = Registry::new();
        let ctx = Context::default();
        let a = reg.get("tool.loft").expect("tool.loft");
        assert!(a.built() && reg.enabled("tool.loft", &ctx));
        assert_eq!(a.run, Run::Tool);
        assert!(a.menu_path.contains(&"Surface"), "{:?}", a.menu_path);
        assert!(reg.dock().iter().any(|(_, ids)| ids.contains(&"tool.loft")));
    }

    #[test]
    fn greyed_actions_cannot_run_and_say_why() {
        let reg = Registry::new();
        let ctx = Context::default();
        assert!(reg.enabled("exp.step", &ctx), "built (brief 44)");
        assert!(reg.enabled("exp.dxf", &ctx), "built (brief 45)");
        assert!(!reg.enabled("exp.3dm", &ctx));
        assert_eq!(reg.why_disabled("exp.3dm", &ctx), Some("Not built yet"));
        assert!(!reg.enabled("edit.undo", &ctx));
        assert_eq!(reg.why_disabled("edit.undo", &ctx), Some("Nothing to undo"));
        let ctx = Context {
            can_undo: true,
            ..ctx
        };
        assert!(reg.enabled("edit.undo", &ctx));
        assert!(reg.enabled("tool.line", &ctx));
        assert!(reg.enabled("help.features", &ctx));
        assert!(!reg.enabled("no.such.action", &ctx));
    }

    /// Menu clean-up (owner, 2026-12-11): Flip Along is near the top for
    /// loose parts, groups and components; Smooth shows only for a cage it
    /// takes; and lines that cannot run are left out, not greyed.
    #[test]
    fn the_right_click_menu_is_short_and_flip_is_high_up() {
        let top = |s: Selection| -> Vec<String> {
            context_menu(s)
                .iter()
                .take(3)
                .map(|e| match e {
                    Entry::Action(id) => id.to_string(),
                    Entry::Sub(n, _) => n.to_string(),
                    Entry::Separator => "-".into(),
                })
                .collect()
        };
        for s in [
            Selection {
                faces: 6,
                edges: 12,
                ..Default::default()
            },
            Selection {
                groups: 1,
                ..Default::default()
            },
            Selection {
                groups: 1,
                components: 1,
                ..Default::default()
            },
        ] {
            assert!(
                top(s).contains(&"Flip Along".to_owned()),
                "{s:?}: {:?}",
                top(s)
            );
        }
        let ids = |s| {
            let mut v = Vec::new();
            ids_in(&context_menu(s), &mut v);
            v
        };
        let cube = Selection {
            faces: 6,
            edges: 12,
            smooth: true,
            ..Default::default()
        };
        assert!(ids(cube).contains(&"tool.subd"));
        assert!(
            !ids(Selection {
                smooth: false,
                ..cube
            })
            .contains(&"tool.subd")
        );
        assert!(!ids(cube).contains(&"cage.edit"), "not freeform");
        // Unique only with other copies; Unglue only when glued.
        let comp = Selection {
            groups: 1,
            components: 1,
            ..Default::default()
        };
        assert!(!ids(comp).contains(&"edit.unique") && !ids(comp).contains(&"edit.unglue"));
        let comp = Selection {
            copies: true,
            glued: true,
            ..comp
        };
        assert!(ids(comp).contains(&"edit.unique") && ids(comp).contains(&"edit.unglue"));
        // What cannot run goes, and the menu is a short one.
        let reg = Registry::new();
        let ctx = Context {
            has_selection: true,
            ..Context::default()
        };
        let shown = prune(context_menu(cube), &|id| reg.enabled(id, &ctx));
        let mut v = Vec::new();
        ids_in(&shown, &mut v);
        assert!(v.iter().all(|id| reg.enabled(id, &ctx)), "{v:?}");
        assert!(shown.len() <= 20, "{} lines", shown.len());
        assert!(!matches!(shown.first(), Some(Entry::Separator)));
        assert!(!matches!(shown.last(), Some(Entry::Separator)));
        assert!(
            shown
                .windows(2)
                .all(|w| !(matches!(w[0], Entry::Separator) && matches!(w[1], Entry::Separator)))
        );
    }

    #[test]
    fn context_menu_follows_the_selection() {
        let ids = |s| {
            let mut v = Vec::new();
            ids_in(&context_menu(s), &mut v);
            v
        };
        let empty = ids(Selection::default());
        assert!(empty.contains(&"edit.paste") && !empty.contains(&"edit.delete"));
        let face = ids(Selection {
            faces: 1,
            ..Default::default()
        });
        assert!(face.contains(&"edit.revface") && !face.contains(&"edit.weld"));
        let edge = ids(Selection {
            edges: 2,
            ..Default::default()
        });
        assert!(edge.contains(&"edit.weld") && !edge.contains(&"edit.revface"));
        assert_eq!(
            Selection {
                faces: 1,
                edges: 3,
                points: 0,
                groups: 0,
                annotation: None,
                feature: None,
                ..Default::default()
            }
            .label(),
            "1 face, 3 edges"
        );
        assert_eq!(Selection::default().label(), "Empty space");
    }

    #[test]
    fn planned_features_cover_every_menu_action_once() {
        let reg = Registry::new();
        let groups = planned_features(&reg);
        let total: usize = groups.iter().map(|(_, f)| f.len()).sum();
        let built: usize = groups
            .iter()
            .flat_map(|(_, f)| f)
            .filter(|f| f.built)
            .count();
        let menu_actions = reg.all().iter().filter(|a| a.id != "file.recent").count();
        assert_eq!(total, menu_actions + BEHAVIOURS.len());
        assert!(built >= COMMANDS.len());
        assert!(built < total);
    }
}
