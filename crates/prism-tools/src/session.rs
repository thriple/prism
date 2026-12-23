//! The viewport session: the document, the camera, the tools, the inference
//! memory, the selection and the measurement box, driven by a stream of
//! [`Event`]s.
//!
//! Pure: the app turns mouse and keys into events with their times, and
//! reads back what to draw. The same events replay to the same model, which
//! is how recorded sessions become tests (PLAN 5).

use std::collections::BTreeSet;

use prism_doc::{Command, Document, InstanceId};
use prism_infer::{self as infer, AXES, Context, Inference, Kind, Lock, Memory, Settings};
use prism_math::{DVec2, DVec3};
use prism_ops::select::Selection;
use prism_topo::Model;
use prism_view::Scene;
use prism_view::camera::{
    self, Camera, EASE_EXTENTS, EASE_WHEEL, MIN_DISTANCE_TOLS, Motion, View, ZOOM_PER_DRAG_PX,
};
use prism_view::clicks::{ClickSeries, click_select};
use prism_view::overlay::{Label, Line, Mark, Overlay, ScreenBox, Shape, Tri};
use prism_view::pick::{self, Hit, Picked};
use prism_view::style::{Rgba, Style, alpha};
use serde::{Deserialize, Serialize};

use crate::select::box_select;

mod annotations;
mod arcs;
mod arraying;
mod axes;
mod background;
mod booleans;
mod cage;
mod clip;
mod construct;
mod curve;
mod deforming;
mod detail;
mod dimensions;
mod drafting;
mod draw;
mod duplicate;
mod edit;
mod effects;
mod features;
mod fit_helper;
mod fitting;
mod follow;
mod glueing;
mod grips;
mod groups;
mod health;
mod holing;
mod inspector;
mod joints;
mod lights;
mod lofting;
mod materials;
mod mirror;
mod nav;
mod paint;
mod placement;
mod precision;
mod primitives;
mod rims;
mod round;
mod scalebox;
mod sections;
mod shapes;
mod shelling;
mod smart;
mod softening;
mod solids;
mod steps;
mod surfacing;
mod sweeping;
mod texpos;
mod texting;
mod timelapse;
mod trimming;
mod unfolding;
mod views;
mod wheels;
mod workplanes;
use crate::units::NumberFormat;
pub use arcs::{ARC, ARC_CENTRE, ARC2, ARC3, PIE};
pub use arraying::{
    ARRAY_NOTHING, ARRAY_TOOL, ArrayKind, ArrayPanel, ArraySet, ArraySettings, MAX_COPIES,
};
pub use axes::{AXES_TOOL, axes_from};
pub use background::{PreviewJob, PreviewResult};
pub use booleans::SOLID_TOOLS;
pub use cage::PICK_FIRST;
pub use clip::{ISECT_FIRST, LOCKED};
pub use construct::{OFFSET, PROTRACTOR, TAPE, TAPE_RESIZE_GROUP, TAPE_RESIZED};
pub use curve::{CURVE, curve_for};
pub use deforming::{DEFORM_FIRST, DEFORM_NOTHING};
pub use deforming::{DEFORM_PICK, DEFORM_TOOL, DeformPanel};
pub use dimensions::{DIM_TOOL, offset_towards};
pub use drafting::{DRAFT_FIRST, DRAFT_TOOL, DraftPanel, DraftSet};
pub use draw::{FREEHAND, RRECT, freehand_curve, rrect_corners, simplify};
pub use edit::{ERASE, MOVE, PUSH, ROTATE, SCALE};
use edit::{EditOp, is_edit};
pub use fit_helper::{FitHelperOp, FitHelperPanel, FitHelperRow};
pub use fitting::{FIT_FACE, FIT_PICK, FitOp, FitPanel, ProfileField};
pub use follow::FOLLOW;
pub use groups::{
    BEVERLY_TAGS, EntityInfo, FLIP_WHOLE, FeatureItem, OutlineFilter, OutlineRow, Owner, TagOp,
    filter_outline,
};
pub use health::{HealthRow, precision_text};
pub use holing::{HOLE_TOOL, HolePanel, HoleSet, HoleSettings};
pub use inspector::{Field, FieldKind, Inspector, Section};
pub use joints::{BALL_TOOL, FIXED_TOOL, HINGE_TOOL, JointIsland, JointIslandSet, SLIDE_TOOL};
pub use lofting::{LOFT, LoftOp, LoftPanel};
pub use materials::{MaterialOp, MaterialRow, NOT_A_SIZE, PaintWith, TextureRow};
pub use mirror::{MIRROR_NOTHING, MIRROR_TOOL};
pub use nav::{Nav, NavButton, NavMove};
pub use paint::{Brush, PAINT};
pub use precision::{BELOW_PRECISION, PRESETS, PrecisionChange};
pub use primitives::{PRIM_TOOL, PrimPanel, PrimSet};
pub use round::{FILLET, ROUNDING, ROUNDING_STOPPED, RoundOp, RoundPanel};
pub use sections::{SECTION_TOOL, line_param};
pub use shapes::{CIRCLE, DEFAULT_SIDES, POLYGON, polygon_points};
/// What the right-click menu needs to know about the selection, beyond
/// counts ([`Session::context_facts`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ContextFacts {
    /// Selected groups that are components.
    pub components: usize,
    /// A selected component has other copies (Make Unique).
    pub copies: bool,
    /// A selected component is glued (Unglue).
    pub glued: bool,
    /// A selected group is locked (Unlock).
    pub locked: bool,
    /// The selected faces' bodies can be smoothed (Smooth / Subdivide).
    pub smooth: bool,
    /// A selected face is freeform (cage, convert to flat faces).
    pub freeform: bool,
    /// A selected edge is a NURBS curve (cage).
    pub curves: bool,
}

pub use lights::{
    AREA_LIGHT, LightField, LightOp, LightRow, LightsPanel, POINT_LIGHT, SPOT_LIGHT, light_tool,
};
pub use shelling::{JOB_RUNNING, JOB_STOPPED, SHELL, ShellPanel, ShellSet};
pub use smart::BUDGET_MS as SMART_BUDGET_MS;
pub use softening::{SoftenOp, SoftenPanel};
pub use solids::{SolidOf, SolidRow};
pub use surfacing::{BAD_SCALE_TEXT, BAD_TWIST, SweepInfo, SweepOp};
pub use sweeping::{
    SWEEP_FIXED, SWEEP_NO_JOINT, SWEEP_NO_RANGE, SWEEP_STOPPED, SWEEPING, SweepIsland,
};
pub use texpos::{NOT_A_PLACEMENT, NOT_TEXTURED, TEXTURE};
pub use texting::{MAX_TEXT, TEXT_TOOL, TextKind, TextPanel, TextSet, TextSettings, frame_on};
pub use timelapse::{
    CameraPath, TimelapseOp, TimelapsePanel, TrackKind, camera_channel, channels, keys_shift,
    sun_channel,
};
pub use trimming::{PROJECT_FIRST, PROJECT_TOOL, TRIM_TOOL};
pub use unfolding::{GROUP_ONLY, LAYFLAT_TOOL, UNFOLD_TOOL};
pub use views::{LOOK, WALK, WINDOW};
pub use wheels::{BAKE_NOTHING, WHEEL_PICK, WheelField, WheelOp, WheelPanel};
pub use workplanes::CPLANE_TOOL;

/// Tool ids (the action registry's).
pub const SELECT: &str = "tool.select";
pub const LINE: &str = "tool.line";
pub const RECT: &str = "tool.rect";
pub const ORBIT: &str = "cam.orbit";
pub const PAN: &str = "cam.pan";
pub const ZOOM: &str = "cam.zoom";

/// Every tool the session runs. The action registry greys out every other
/// tool (DECISIONS #20), so this list is the one place that says what is built.
/// Said when a tool that changes faces and edges points at a closed group.
pub const CLOSED_GROUP: &str =
    "That is inside a group: double-click it with Select (Space) to open it, then use this tool";

pub const TOOLS: [&str; 60] = [
    SELECT,
    LINE,
    RECT,
    ORBIT,
    PAN,
    ZOOM,
    PUSH,
    MOVE,
    ROTATE,
    SCALE,
    ERASE,
    OFFSET,
    TAPE,
    PROTRACTOR,
    // The curve tools, active since Exact Curves 6e.
    CIRCLE,
    POLYGON,
    arcs::ARC,
    arcs::ARC2,
    arcs::ARC3,
    arcs::ARC_CENTRE,
    arcs::PIE,
    round::FILLET,
    // Shell / Thicken (brief 42, part 3b).
    shelling::SHELL,
    follow::FOLLOW,
    // The Loft tool (brief 34).
    lofting::LOFT,
    // Basic Materials 1b.
    paint::PAINT,
    // Basic Materials part 3: Texture > Position.
    texpos::TEXTURE,
    // Freeform NURBS part 1.
    curve::CURVE,
    // Everyday Commands part 2: camera tools.
    views::WALK,
    views::LOOK,
    views::WINDOW,
    // Everyday Commands part 3.
    draw::RRECT,
    draw::FREEHAND,
    // Group Axes (brief 36).
    axes::AXES_TOOL,
    // Shapes & Placement part 1.
    mirror::MIRROR_TOOL,
    arraying::ARRAY_TOOL,
    // Shapes & Placement part 4.
    primitives::PRIM_TOOL,
    trimming::TRIM_TOOL,
    trimming::PROJECT_TOOL,
    drafting::DRAFT_TOOL,
    holing::HOLE_TOOL,
    // Shapes & Placement part 7d.
    deforming::DEFORM_TOOL,
    // Shapes & Placement part 8.
    unfolding::LAYFLAT_TOOL,
    unfolding::UNFOLD_TOOL,
    // Annotation & Sections part 1.
    sections::SECTION_TOOL,
    workplanes::CPLANE_TOOL,
    // Rendering part 3 (brief 69): lamps.
    lights::POINT_LIGHT,
    lights::SPOT_LIGHT,
    lights::AREA_LIGHT,
    // Annotation & Sections part 2.
    dimensions::DIM_TOOL,
    // Annotation & Sections part 3.
    texting::TEXT_TOOL,
    // Solids & CAD part 2 (brief 39): the Solid menu's booleans.
    booleans::UNION,
    booleans::SUBTRACT,
    booleans::INTERSECT,
    booleans::TRIM,
    booleans::SPLIT,
    // Fit & Mechanisms part 1 (brief 53): Hinge and Slide joints.
    joints::HINGE_TOOL,
    joints::SLIDE_TOOL,
    // Fit & Mechanisms part 2 (brief 63): Ball and Fixed joints.
    joints::BALL_TOOL,
    joints::FIXED_TOOL,
];

fn is_nav(t: &str) -> bool {
    matches!(
        t,
        ORBIT | PAN | ZOOM | views::WALK | views::LOOK | views::WINDOW
    )
}

/// A box drag shorter than this (points) is a click.
pub const BOX_MIN: f64 = 6.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Button {
    Left,
    Middle,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Key {
    Enter,
    Escape,
    Backspace,
    Up,
    Down,
    Left,
    Right,
}

/// One input, in viewport points (0,0 at the viewport's top left).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Input {
    Resize {
        w: f64,
        h: f64,
    },
    Move {
        x: f64,
        y: f64,
    },
    Press {
        button: Button,
        x: f64,
        y: f64,
        shift: bool,
        ctrl: bool,
        /// Alt (Option) held: the Paint Bucket samples.
        #[serde(default)]
        alt: bool,
    },
    Release {
        button: Button,
    },
    /// A mouse wheel, in notches (positive zooms in).
    Wheel {
        x: f64,
        y: f64,
        notches: f64,
    },
    /// Two-finger trackpad scroll, in points.
    Scroll {
        x: f64,
        y: f64,
        dx: f64,
        dy: f64,
    },
    Pinch {
        x: f64,
        y: f64,
        factor: f64,
    },
    Key {
        key: Key,
    },
    ShiftDown,
    ShiftUp,
    /// Ctrl (Option on a Mac) pressed: copy in Move and Rotate.
    CtrlTap,
    /// Alt pressed: new loop in Push/Pull.
    AltTap,
    /// Ctrl (Cmd on a Mac) and Alt (Option) held or not, sent when they
    /// change (the Paint Bucket's preview follows them).
    Held {
        ctrl: bool,
        alt: bool,
    },
    /// Characters for the measurement box.
    Text {
        text: String,
    },
    /// A change from the Fillet window.
    Round {
        op: RoundOp,
    },
    /// A change from the Shell / Thicken window.
    Shell {
        op: ShellSet,
    },
    /// A change from the Sweep window (brief 66 part 5).
    Sweep {
        op: SweepOp,
    },
    /// A change from the Loft window.
    Loft {
        op: LoftOp,
    },
    /// The Components window's Place: a new instance of this component
    /// follows the cursor (brief 57 part 1).
    Place {
        def: prism_doc::DefId,
    },
    /// The Components window's Library: a component from another file
    /// (a clip from `Assembly::component_clip`) follows the cursor; the
    /// first click brings it in (brief 62 part C).
    PlaceLibrary {
        clip: Box<prism_doc::Assembly>,
    },
    /// The Bend / Twist / Taper window's kind (Shapes & Placement 7d).
    Deform {
        kind: prism_ops::deform::DeformKind,
    },
    /// A change from the Wheel Designer window (brief 57 part 4).
    WheelDesigner {
        op: WheelOp,
    },
    /// A change from the Tolerance window (Fit & Mechanisms part 4).
    Tolerance {
        op: FitOp,
    },
    /// A change from the Fit Helper window (Fit & Mechanisms part 5).
    FitHelper {
        op: FitHelperOp,
    },
    /// A change from the Timelapse window (brief 60).
    Timelapse {
        op: TimelapseOp,
    },
    Tool {
        id: String,
    },
    Action {
        id: String,
    },
    /// Only time passes (easing, waking points).
    Time,
    /// Edits made outside the viewport's inputs (a window's field, the
    /// Inspector, the Materials window): added to a recording so a replay
    /// makes them too.
    Commands {
        commands: Vec<prism_doc::Command>,
    },
    /// The view, open group or selection changed outside the viewport's
    /// inputs (a Model Health row zooming to its problem, the Outliner):
    /// added to a recording so a replay clicks where the person did.
    View {
        camera: Camera,
        open: Vec<InstanceId>,
        groups: BTreeSet<InstanceId>,
        selection: Selection,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Event {
    /// Seconds.
    pub t: f64,
    pub input: Input,
}

/// A recorded session: where it started, what happened, and the model it
/// ended with.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Recording {
    /// What this file is (see [`Recording::ABOUT`]); written first so a person
    /// opening the file sees it at the top.
    #[serde(default)]
    pub about: String,
    pub model: Model,
    pub camera: Camera,
    pub tool: String,
    pub size: (f64, f64),
    pub settings: Settings,
    pub events: Vec<Event>,
    /// The model's geometry at the end (`Model::geometry_json`).
    pub result: String,
    /// Whether Push/Pull's new loop was on when recording started.
    #[serde(default)]
    pub alt_loop: bool,
    /// Whether Move or Rotate's copy was tapped on before the first click.
    #[serde(default)]
    pub ctrl_copy: bool,
    /// The Paint Bucket's brush when recording started, and a copy of its
    /// material (the recording's model does not hold the material table).
    #[serde(default)]
    pub brush: Brush,
    #[serde(default)]
    pub brush_copy: Option<prism_doc::Material>,
    /// The document's materials when recording started, so painted faces
    /// replay in their colours.
    #[serde(default)]
    pub materials: Vec<(prism_topo::MaterialId, prism_doc::Material)>,
    /// The Fillet window's size and kind when recording started.
    #[serde(default)]
    pub round_size: Option<f64>,
    #[serde(default)]
    pub round_chamfer: bool,
    /// The Shell / Thicken window's thickness and direction when recording
    /// started.
    #[serde(default)]
    pub shell_size: Option<f64>,
    #[serde(default)]
    pub shell_outside: bool,
    /// The whole document's groups and components when recording started
    /// (`model` is only the top level, which is empty when everything is
    /// in components), the group that was open, and the groups selected.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assembly: Option<prism_doc::Assembly>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub open: Vec<InstanceId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub selected: Vec<InstanceId>,
    /// The assembly at the end, as JSON: every group and component, not
    /// only the top level that `result` holds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result_assembly: Option<String>,
    /// The rest of the state a replay needs to read the same clicks and
    /// typed numbers the same way (units, lens, view settings...).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<StartState>,
    /// Recorded since long edits are made a piece at a time, a step each
    /// frame (`Time`): a replay steps them the same way. Older recordings
    /// make them at once.
    #[serde(default)]
    pub jobs: bool,
    /// Recorded since freehand input rounds to a step that follows the
    /// zoom (DECISIONS #51): a replay rounds the same way. Older
    /// recordings place points where the cursor was.
    #[serde(default)]
    pub steps: bool,
    /// Recorded since the Loft tool takes the curves selected when it
    /// starts as its sides (owner, 2026-12-03). Older recordings start it
    /// with no sides.
    #[serde(default)]
    pub loft_selection: bool,
}

/// What a session holds besides the model that changes how inputs are
/// read: typed numbers follow the units, picks follow the lens, and so on.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StartState {
    pub units: prism_math::DisplayUnits,
    pub decimal: char,
    pub lens: prism_view::Lens,
    pub view: prism_view::ViewStyle,
    pub smart_on: bool,
    #[serde(default)]
    pub nav: Nav,
    pub selection: Selection,
    pub sides: u32,
    pub last_push: Option<(f64, bool)>,
    pub last_offset: Option<f64>,
    pub last_tape: Option<f64>,
    /// What Copy had put on the clipboard, for a Paste in the recording.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clipboard: Option<prism_doc::Assembly>,
}

impl Recording {
    /// The note saved at the top of every recording.
    pub const ABOUT: &'static str = "This is a recorded Prism session: Prism's own format for replaying and debugging a session, not a model file. The fields from `model` down to `selected` are the state when recording began. `events` are every input in order (`t` is seconds; `input` is a Move, Press, Release, Wheel, Key, Action, Tool, Held or Time), and `Session::replay` in the prism-tools crate plays them back exactly: the tests use it. `result` and `result_assembly` are the geometry at the end, for checking a replay against. Send the whole file with a bug report.";

    /// Whether `doc` is the document this recording ended with: the top
    /// level as [`Recording::ends_with`] says and, when the recording kept
    /// the groups and components, all of them.
    pub fn ends_with_document(&self, doc: &Document) -> bool {
        self.ends_with(doc.model())
            && self
                .result_assembly
                .as_ref()
                .is_none_or(|r| serde_json::to_string(doc.assembly()).is_ok_and(|now| now == *r))
    }

    /// Whether `model` is the one this recording ended with. A recording
    /// saved before loops named their edges is read back as a model (which
    /// finds them), so it still matches.
    pub fn ends_with(&self, model: &Model) -> bool {
        let now = model.geometry_json();
        now == self.result || Model::from_json(&self.result).is_ok_and(|m| m.geometry_json() == now)
    }
}

/// What the app should do after an event.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Response {
    /// Open the right-click menu here (viewport points).
    pub context_menu: Option<DVec2>,
    /// The active tool changed (Esc left Orbit, Pan or Zoom; a line closed).
    pub tool: Option<String>,
    /// Esc was used.
    pub used_escape: bool,
}

#[derive(Clone, Copy, Debug)]
enum Drag {
    Orbit { pivot: DVec3 },
    Pan { grab: DVec3 },
    Zoom { toward: DVec3 },
    Walk,
    Look,
    Window,
}

#[derive(Clone, Copy, Debug)]
struct RectOp {
    start: DVec3,
    /// The plane it started on. While the far corner snaps to a point off
    /// it, the rectangle stands up toward that point (`normal` turns), as
    /// the Rotated Rectangle and the Arc tools follow their points (Session
    /// 8: a corner straight above the first made no rectangle).
    base: DVec3,
    normal: DVec3,
    u: DVec3,
    v: DVec3,
    du: f64,
    dv: f64,
}

impl RectOp {
    fn corners(&self) -> [DVec3; 4] {
        let s = self.start;
        let (a, b) = (self.u * self.du, self.v * self.dv);
        [s, s + a, s + a + b, s + b]
    }
}

#[derive(Clone, Debug)]
struct BoxOp {
    down: DVec2,
    now: DVec2,
    pre: usize,
    shift: bool,
    ctrl: bool,
    /// Pressed on empty space: a click (not a drag) closes the open group.
    empty: bool,
    /// The selected groups when the press began.
    groups: BTreeSet<prism_doc::InstanceId>,
}

/// The last operation, which typing can still change (Appendix A ★).
#[derive(Clone, Debug)]
enum LastOp {
    Line {
        from: DVec3,
        dir: DVec3,
        len: f64,
    },
    Rect {
        op: RectOp,
    },
    Push {
        face: prism_topo::FaceId,
        d: f64,
        new_loop: bool,
    },
    Offset {
        face: prism_topo::FaceId,
        d: f64,
    },
    Edit(EditOp),
}

#[derive(Clone, Debug)]
pub struct Timings {
    pub pick_ms: f64,
    pub infer_ms: f64,
    pub scene_ms: f64,
}

/// Each placed definition's kept scene: its shared copy, the detail it was
/// drawn at, and the scene.
type DefScenes = std::collections::BTreeMap<
    prism_doc::DefId,
    (std::sync::Arc<prism_doc::Definition>, usize, Scene),
>;

pub struct Session {
    doc: Document,
    version: u64,
    scene: Scene,
    camera: Camera,
    motion: Option<Motion>,
    size: (f64, f64),
    time: f64,
    cursor: Option<DVec2>,
    tool: String,
    before_nav: String,
    hover: Option<Picked>,
    selection: Selection,
    /// Selections saved at the start of a box drag.
    saved: Vec<Selection>,
    /// The selection before the current click series began.
    series_pre: Selection,
    clicks: ClickSeries,
    middle_clicks: ClickSeries,
    /// Preferences > Mouse and Navigation (brief 68), a right press that
    /// may be a click, and the last scroll's time and point.
    pub nav: Nav,
    right_press: Option<nav::RightPress>,
    scroll_at: Option<(f64, DVec3)>,
    drag: Option<Drag>,
    boxing: Option<BoxOp>,
    line_start: Option<DVec3>,
    rect: Option<RectOp>,
    rect_memory: Option<(f64, f64)>,
    /// The circle or polygon being drawn, the last radius, and the
    /// polygon's side count.
    shape: Option<shapes::ShapeOp>,
    /// The arc being drawn (the Arc tools).
    arc: Option<arcs::ArcOp>,
    /// The Curve tool's curve in progress, and whether it passes through
    /// its clicks.
    curve: Option<curve::CurveOp>,
    /// Edit Cage (Freeform NURBS part 3), and what it last refused.
    cage: Option<cage::CageEdit>,
    cage_notice: Option<&'static str>,
    curve_through: bool,
    /// The Arc tools' last typed radius (for fillets), the corner of the
    /// last fillet (a typed radius changes it), and why the last fillet
    /// was refused.
    arc_radius: Option<f64>,
    last_fillet: Option<DVec3>,
    arc_notice: Option<&'static str>,
    /// The Fillet / Chamfer tool: its size, the edge it last rounded (and
    /// whether as a fillet), and why it last refused.
    round_size: Option<f64>,
    round_last: Option<(round::Target, bool)>,
    round_notice: Option<&'static str>,
    /// The Fillet window's kind (chamfer, else fillet), the cursor, what
    /// the preview shows, and why the hovered edge cannot be rounded.
    round_chamfer: bool,
    round_at: Option<DVec2>,
    round_shown: Option<(round::Target, bool, Option<f64>)>,
    round_refused: Option<&'static str>,
    /// The round message is a warning (built as far as it goes), not a
    /// refusal.
    round_warning: bool,
    /// What the previewed round did that the user is told (brief 56 step
    /// 6: mitred, an end cap, a notch closed).
    round_note: Option<&'static str>,
    /// A size past what the edges take, refused (brief 58 rule 6): the
    /// size asked, the largest that works (said, so dragging back to it
    /// works), and why the size asked could not be.
    round_clamped: Option<(f64, f64, &'static str)>,
    /// The largest size that works for a target, kept while the size asked
    /// stays past it: (document revision, target, fillet, size, model).
    round_limit: round::LimitCache,
    /// The faces and lines the collected edges' round would make, shown
    /// selected until Enter makes it (owner, 2026-11-25: a click looked
    /// finished, so Space left the tool and the round was gone).
    round_pending: Selection,
    round_down: Option<round::Down>,
    /// A round being made beside the window after Enter (brief 58 step 4).
    round_commit: Option<round::Committing>,
    /// The size handle of the selected feature, while it is dragged, and
    /// its guide.
    round_handle: Option<features::Handle>,
    /// A drag of a live shell's thickness handle.
    shell_handle: Option<shelling::ShellHandle>,
    /// A long edit made a piece at a time, a step each frame, shown as it
    /// goes; Esc stops it (owner, 2026-11-26).
    job: Option<shelling::JobRun>,
    /// Sweep Motion Range, running, and what the last one found.
    sweep: Option<sweeping::SweepRun>,
    sweep_done: Option<sweeping::SweepDone>,
    /// The Tolerance window's profile while nothing selected has a modifier.
    fit_profile: usize,
    /// Check Fit colours the faces (Fit & Mechanisms part 5), and the
    /// Fit Helper's findings, worked out once per change.
    check_fit: bool,
    fit_cache: fit_helper::FitCache,
    /// Make a long edit all at once (replaying a recording made before
    /// edits could be made a piece at a time).
    sync_jobs: bool,
    /// Whether freehand input rounds to the zoom's step (off only to
    /// replay recordings made before it).
    view_steps: bool,
    /// Whether the Loft tool takes the selected curves as its sides when
    /// it starts (off only to replay older recordings).
    loft_selection: bool,
    rim_cache: rims::RimCell,
    rim_drag: Option<rims::RimDrag>,
    /// A component just made, waiting for its name (brief 50 part 1).
    naming: Option<groups::Naming>,
    /// The Inspector is to open with the name field ready (taken by the
    /// window once).
    name_request: bool,
    guide_cache: features::GuideCache,
    /// The Loft tool: the sides being picked, the threshold (degrees), the
    /// presets, the sides of the last loft (presets change it), and why it
    /// last refused.
    lofting: lofting::Lofting,
    loft_turn: f64,
    loft_preset: prism_ops::sides::Preset,
    /// Show the other loft styles as ghosts (brief 66).
    loft_ghosts: bool,
    /// Where closed loft sections start, set by hand: by each section's
    /// lowest edge, a share of the way round (brief 66 part 3).
    loft_starts: std::collections::BTreeMap<prism_topo::EdgeId, f64>,
    /// The model before the last loft was made: its sections as picked.
    loft_before: Option<prism_topo::Model>,
    /// Spots the last loft was pulled at (brief 66 part 3).
    loft_guides: Vec<prism_ops::sides::Guide>,
    loft_last: Option<Vec<Vec<prism_topo::EdgeId>>>,
    /// How many sections the last loft went through (0 for a ring).
    loft_last_sections: usize,
    /// The faces the last loft made (drawn while a preset can change it).
    loft_last_faces: Vec<prism_topo::FaceId>,
    /// Shell / Thicken: the shell being sized, and the faces left open.
    shell_op: Option<shelling::ShellOp>,
    shell_open: BTreeSet<prism_topo::FaceId>,
    /// The Shell / Thicken window's thickness and direction.
    shell_size: Option<f64>,
    shell_outside: bool,
    /// Draw > Surface's command waiting for its curves.
    surface_pick: Option<surfacing::SurfacePick>,
    /// The Sweep window's twist, end scale and upright (brief 66 part 5).
    sweep_shape: prism_ops::sweep::Shape,
    /// The curves of the last sweep made, for the window to make it again.
    sweep_last: Option<(BTreeSet<prism_topo::EdgeId>, BTreeSet<prism_topo::FaceId>)>,
    sweep_notice: Option<&'static str>,
    /// The pointer is over a closed group with a tool that cannot change it.
    over_closed_group: bool,
    loft_notice: Option<&'static str>,
    follow_notice: Option<&'static str>,
    /// Follow Me follows the selected face's edge (Alt).
    follow_perimeter: bool,
    /// The Scale tool: the grip under the cursor, and whether it scales
    /// about the centre (Alt).
    scale_grip: Option<[u8; 3]>,
    /// Move's rotate grips on the face of the selection's box under the
    /// cursor (Drawing & Edit Polish part 1).
    turn_grips: Option<grips::TurnGrips>,
    /// A line segment was just typed and the mouse has not moved since:
    /// typing again changes it (Drawing & Edit Polish part 2).
    line_typed: bool,
    /// The Soften Edges window's angle (degrees) and coplanar switch, and
    /// the document's revision after its last change (Drawing & Edit
    /// Polish part 3).
    soften_angle: f64,
    soften_coplanar: bool,
    soften_live: Option<u64>,
    /// Where the Eraser's drag was at the last move (part 4).
    erase_last: Option<DVec2>,
    /// The Tape Measure's last point-to-point distance: a length typed
    /// next resizes the model to it (part 4).
    tape_resize: Option<f64>,
    scale_centre: bool,
    shape_radius: Option<f64>,
    /// The circle or polygon just drawn, its radius, and the document's
    /// revision then (typing a radius changes it while nothing else has).
    last_shape: Option<(shapes::ShapeOp, f64, u64)>,
    sides: u32,
    last_op: Option<LastOp>,
    /// What Ctrl+D (Duplicate Again) repeats.
    dup: Option<duplicate::DupMemo>,
    pub settings: Settings,
    mem: Memory,
    lock: Lock,
    shift_locked: bool,
    inference: Option<Inference>,
    typed: String,
    pub number: NumberFormat,
    pub style: Style,
    pub ease: bool,
    pub reduce_motion: bool,
    /// Effects (brief 47): on, and the ones running.
    effects_on: bool,
    effects_length: f64,
    /// The Inspector's volume, for the selection it was worked out for.
    feature_cache: features::FeatureCache,
    /// The model just before the feature being dragged or typed into.
    before_cache: features::BeforeCache,
    inspector_volume: inspector::VolumeCache,
    effects: Vec<prism_view::effects::Effect>,
    dirty: bool,
    highlight_dirty: bool,
    overlay_dirty: bool,
    recording: Option<Recording>,
    /// The document's revision and log length after the last recorded
    /// input, to see edits no input made.
    rec_seen: (u64, usize),
    /// The view, open group and selection after the last recorded input.
    rec_view: Option<(Camera, Vec<InstanceId>, BTreeSet<InstanceId>, Selection)>,
    timings: Timings,
    /// Time measurements are taken by the app; the session never reads a clock.
    pub measure: Option<fn() -> f64>,
    /// An edit tool's step in progress, and the model it previews.
    edit: Option<EditOp>,
    preview: Option<Scene>,
    /// Preview jobs asked for and shown (brief 59 Part B).
    previews: background::Previews,
    /// Drawing detail that follows the view (brief 59 Part C).
    detail: detail::Detail,
    /// Each placed definition's own scene, kept between rebuilds while the
    /// definition is the same shared copy, drawn as finely.
    def_scenes: std::cell::RefCell<DefScenes>,
    /// The modeling recording played back (brief 60), and what it draws.
    playback: Option<timelapse::Playback>,
    playback_scene: Option<Scene>,
    /// Keys copied on the timeline (kept while the session lasts).
    key_clip: timelapse::KeyClip,
    /// Rotate's protractor plane, once locked (DECISIONS #18).
    rot_lock: Option<DVec3>,
    shift_held: bool,
    /// Copy (Ctrl) and new loop (Alt) toggles.
    ctrl_copy: bool,
    alt_loop: bool,
    /// Alt was held at the last press (the Paint Bucket samples).
    press_alt: bool,
    /// Ctrl and Alt held now (`Input::Held`).
    ctrl_held: bool,
    alt_held: bool,
    /// The Paint Bucket: what it paints with, whether the next click
    /// samples (Alt tapped), and what is under it.
    brush: Brush,
    brush_copy: Option<prism_doc::Material>,
    /// The images a mixed brush uses.
    brush_images: Vec<prism_doc::Image>,
    sampling: bool,
    paint_at: Option<paint::PaintAt>,
    /// Push/Pull's last distance, for double-click.
    last_push: Option<(f64, bool)>,
    /// Offset's and Tape Measure's last distances, for double-click.
    last_offset: Option<f64>,
    last_tape: Option<f64>,
    /// Tape Measure measures without making a guide (Ctrl).
    measure_only: bool,
    /// What is shown and how (View Settings, PLAN 1.14); `style` follows it.
    view: prism_view::ViewStyle,
    /// The document's saved styles (View & Materials Polish part 1).
    styles: prism_view::view_style::Styles,
    /// The guide under the Eraser.
    hover_guide: Option<prism_topo::GuideId>,
    /// Why the edit in progress changes nothing (arcs), for the status bar.
    refused: Option<&'static str>,
    /// Why the Materials window's last request was refused.
    material_refused: Option<&'static str>,
    /// Texture > Position: the texture being placed, and why the last
    /// click could not start it.
    texpos: Option<texpos::TexPos>,
    texpos_notice: Option<&'static str>,
    /// The open group (empty at the root), and the selected groups in it.
    ctx: Vec<prism_doc::InstanceId>,
    groups: BTreeSet<prism_doc::InstanceId>,
    /// Model Health drawn in the model, and its last check.
    health_view: bool,
    health_report: Option<prism_ops::health::Report>,
    /// What the last Hide hid (Unhide Last).
    last_hidden: BTreeSet<prism_doc::InstanceId>,
    /// The loose edges and faces the last Hide hid (brief 62).
    last_hidden_loose: (BTreeSet<prism_topo::EdgeId>, BTreeSet<prism_topo::FaceId>),
    /// Owners of the pieces merged into the scene, and the pieces.
    owners: Vec<groups::Owner>,
    pieces: Vec<groups::Piece>,
    /// The open group's model in world coordinates (None at the root).
    work: Option<Model>,
    to_world: prism_math::DAffine3,
    /// The clipboard (shared by the app's documents), a paste following
    /// the cursor, and why the last edit was refused (a locked group).
    clipboard: Option<std::sync::Arc<prism_doc::Assembly>>,
    pasting: Option<clip::Pasting>,
    /// Glue Components (on by default), where what is being moved or
    /// placed would glue, and the sign's place (brief 62 part A).
    glue_on: bool,
    glue_aim: Option<glueing::Aim>,
    glue_sign: Option<DVec3>,
    /// Bend / Twist / Taper (7d): the tool's kind, the handle being
    /// dragged and the amount it is at.
    deform_kind: prism_ops::deform::DeformKind,
    deform_drag: Option<deforming::DeformTarget>,
    deform_amount_now: f64,
    /// A handle on the selected wheel being dragged (brief 57 part 4b).
    wheel_drag: Option<wheels::WheelDrag>,
    /// The selected wheel's handle under the cursor.
    wheel_hover: Option<wheels::WheelField>,
    /// Wheels drawn as their game version (brief 57 part 8), what they
    /// draw, and each wheel's game version as last made.
    show_game: bool,
    game_draws: Vec<prism_view::wheel::GameDraw>,
    /// The wheel whose handle is being dragged, at the shape dragged to.
    wheel_preview: Option<(prism_doc::DefId, prism_doc::Wheel)>,
    #[allow(clippy::type_complexity)]
    game_cache: std::cell::RefCell<
        std::collections::BTreeMap<
            prism_doc::DefId,
            (prism_doc::Wheel, Option<Model>, prism_view::wheel::GameDraw),
        >,
    >,
    /// Smart Guides: on or off (View > Smart Guides), the time budget in
    /// milliseconds, and the guides of the move in progress.
    smart_on: bool,
    smart_budget: f64,
    smart: Option<smart::SmartOp>,
    notice: Option<&'static str>,
    /// The Solid tools: the first solid clicked (brief 39).
    solid_first: Option<prism_doc::InstanceId>,
    /// Perspective or parallel, and the field of view (part 2); the Zoom
    /// Window box being dragged.
    lens: prism_view::Lens,
    zoom_box: Option<(DVec2, DVec2)>,
    /// The Rotated Rectangle and Freehand tools in progress (part 3).
    rrect: Option<draw::RRect>,
    freehand: Option<draw::Freehand>,
    /// The Axes tool's clicks (brief 36).
    axes_op: Option<axes::AxesOp>,
    /// The Hinge/Slide tool's clicks (Fit & Mechanisms part 1).
    joint_op: Option<joints::JointOp>,
    /// The selected joint, and a handle picked up to drag (Alt + click,
    /// the same way a section plane or construction plane is).
    joint_sel: Option<prism_doc::JointId>,
    joint_drag: Option<joints::JointDrag>,
    /// The Section Plane tool (Annotation & Sections part 1): the plane
    /// being moved, the one picked, and the ghost on the face under the cursor.
    section_op: Option<sections::SectionOp>,
    section_sel: Option<prism_doc::SectionId>,
    section_ghost: Option<(DVec3, DVec3)>,
    /// Where the Mirror tool's click would put its plane.
    mirror_ghost: Option<(DVec3, DVec3)>,
    /// The Array window's settings.
    array_set: arraying::ArraySettings,
    /// The Primitives tool: what it makes, where a press began, and the
    /// ghost shown.
    prim: prism_ops::primitives::Primitive,
    prim_down: Option<(DVec3, DVec2)>,
    /// The Draft Angle tool: the angle (radians).
    draft_angle: f64,
    /// The Hole tool's settings.
    hole: holing::HoleSettings,
    prim_shown: Option<(prism_ops::primitives::Primitive, DVec3)>,
    /// Where the Construction Plane tool would put a plane: origin, normal.
    cplane_ghost: Option<(DVec3, DVec3)>,
    /// The Dimensions tool (part 2): the one being made or moved, and the
    /// one picked.
    dim_op: Option<dimensions::DimOp>,
    dim_sel: Option<prism_doc::DimId>,
    /// Construction planes: the one picked with Alt + click, the one being
    /// moved, and the points of a plane being made from three.
    cplane_sel: Option<prism_doc::WorkPlaneId>,
    cplane_op: Option<annotations::PlaneOp>,
    cplane_pts: Vec<DVec3>,
    /// Lamps: the one picked, the one being placed or dragged, the one
    /// shown alone, and the last slider's change (so a drag is one step).
    light_sel: Option<prism_doc::LightId>,
    light_place: Option<lights::Place>,
    light_drag: Option<lights::Dragged>,
    light_solo: Option<prism_doc::LightId>,
    light_slid: Option<(String, u64)>,
    /// The Text tool (part 3): the window's settings and the ghost's place.
    text_set: texting::TextSettings,
    text_ghost: Option<prism_math::DAffine3>,
}

impl Session {
    pub fn new(doc: Document) -> Self {
        let mut scene = Scene::build(doc.model());
        // Soft edges are hidden until View > Hidden Geometry shows them.
        scene.drop_soft();
        let mut s = Self {
            edit: None,
            preview: None,
            previews: background::Previews::default(),
            detail: detail::Detail::default(),
            def_scenes: Default::default(),
            playback: None,
            playback_scene: None,
            key_clip: Default::default(),
            rot_lock: None,
            shift_held: false,
            curve: None,
            rrect: None,
            freehand: None,
            axes_op: None,
            joint_op: None,
            joint_sel: None,
            joint_drag: None,
            section_op: None,
            section_sel: None,
            section_ghost: None,
            mirror_ghost: None,
            array_set: arraying::ArraySettings::default(),
            prim: prism_ops::primitives::Primitive::kinds()[0],
            prim_down: None,
            draft_angle: 3.0_f64.to_radians(),
            hole: holing::HoleSettings::default(),
            prim_shown: None,
            cplane_ghost: None,
            dim_op: None,
            text_set: texting::TextSettings::default(),
            text_ghost: None,
            dim_sel: None,
            cplane_sel: None,
            cplane_op: None,
            cplane_pts: Vec::new(),
            light_sel: None,
            light_place: None,
            light_drag: None,
            light_solo: None,
            light_slid: None,
            cage: None,
            cage_notice: None,
            curve_through: false,
            ctrl_copy: false,
            alt_loop: false,
            press_alt: false,
            ctrl_held: false,
            alt_held: false,
            brush: Brush::default(),
            brush_copy: None,
            brush_images: Vec::new(),
            sampling: false,
            paint_at: None,
            last_push: None,
            last_offset: None,
            last_tape: None,
            measure_only: false,
            view: prism_view::ViewStyle::default(),
            styles: Default::default(),
            hover_guide: None,
            refused: None,
            material_refused: None,
            texpos: None,
            texpos_notice: None,
            ctx: Vec::new(),
            groups: BTreeSet::new(),
            last_hidden: BTreeSet::new(),
            last_hidden_loose: Default::default(),
            health_view: false,
            health_report: None,
            owners: Vec::new(),
            pieces: Vec::new(),
            work: None,
            to_world: prism_math::DAffine3::IDENTITY,
            clipboard: None,
            pasting: None,
            glue_on: true,
            glue_aim: None,
            glue_sign: None,
            wheel_drag: None,
            wheel_hover: None,
            deform_kind: prism_ops::deform::DeformKind::Bend,
            deform_drag: None,
            deform_amount_now: 0.0,
            show_game: false,
            game_draws: Vec::new(),
            wheel_preview: None,
            game_cache: Default::default(),
            smart_on: true,
            smart_budget: smart::BUDGET_MS,
            smart: None,
            notice: None,
            solid_first: None,
            lens: prism_view::Lens::default(),
            zoom_box: None,
            doc,
            version: 1,
            scene,
            camera: Camera::home(),
            motion: None,
            size: (800.0, 600.0),
            time: 0.0,
            cursor: None,
            tool: SELECT.to_owned(),
            before_nav: SELECT.to_owned(),
            hover: None,
            selection: Selection::default(),
            saved: Vec::new(),
            series_pre: Selection::default(),
            clicks: ClickSeries::default(),
            middle_clicks: ClickSeries::default(),
            nav: Nav::default(),
            right_press: None,
            scroll_at: None,
            drag: None,
            boxing: None,
            line_start: None,
            rect: None,
            rect_memory: None,
            shape: None,
            arc: None,
            arc_radius: None,
            last_fillet: None,
            arc_notice: None,
            round_size: None,
            round_last: None,
            round_notice: None,
            round_chamfer: false,
            round_at: None,
            round_shown: None,
            round_refused: None,
            round_warning: false,
            round_note: None,
            round_clamped: None,
            round_limit: std::cell::RefCell::new(None),
            round_pending: Selection::default(),
            round_down: None,
            round_commit: None,
            round_handle: None,
            shell_handle: None,
            job: None,
            sweep: None,
            sweep_done: None,
            fit_profile: 0,
            check_fit: false,
            fit_cache: Default::default(),
            sync_jobs: false,
            view_steps: true,
            loft_selection: true,
            rim_cache: std::cell::RefCell::new(None),
            rim_drag: None,
            naming: None,
            name_request: false,
            guide_cache: Default::default(),
            lofting: lofting::Lofting::default(),
            loft_turn: prism_ops::sides::TURN_DEG,
            loft_preset: prism_ops::sides::Preset::default(),
            loft_ghosts: true,
            loft_starts: std::collections::BTreeMap::new(),
            loft_before: None,
            loft_guides: Vec::new(),
            loft_last: None,
            loft_last_sections: 0,
            loft_last_faces: Vec::new(),
            shell_op: None,
            shell_open: BTreeSet::new(),
            shell_size: None,
            shell_outside: false,
            surface_pick: None,
            sweep_shape: Default::default(),
            sweep_last: None,
            sweep_notice: None,
            over_closed_group: false,
            loft_notice: None,
            follow_notice: None,
            follow_perimeter: false,
            scale_grip: None,
            turn_grips: None,
            line_typed: false,
            soften_angle: softening::DEFAULT_ANGLE,
            soften_coplanar: true,
            soften_live: None,
            erase_last: None,
            tape_resize: None,
            scale_centre: false,
            shape_radius: None,
            last_shape: None,
            sides: shapes::DEFAULT_SIDES,
            last_op: None,
            dup: None,
            settings: Settings::default(),
            mem: Memory::default(),
            lock: Lock::None,
            shift_locked: false,
            inference: None,
            typed: String::new(),
            number: NumberFormat::default(),
            style: prism_view::ViewStyle::default().apply(&Style::default()),
            ease: true,
            reduce_motion: false,
            effects_on: true,
            effects_length: prism_view::effects::DURATION,
            feature_cache: Default::default(),
            before_cache: Default::default(),
            inspector_volume: Default::default(),
            effects: Vec::new(),
            dirty: true,
            highlight_dirty: true,
            overlay_dirty: true,
            recording: None,
            rec_seen: (0, 0),
            rec_view: None,
            timings: Timings {
                pick_ms: 0.0,
                infer_ms: 0.0,
                scene_ms: 0.0,
            },
            measure: None,
        };
        // Groups, and materials' colours and textures, need the full build.
        let asm = s.doc.assembly();
        if asm.has_instances() || !asm.materials().0.is_empty() || asm.active_section().is_some() {
            s.build_scene();
        }
        s
    }

    // ---------- reading ----------

    pub fn model(&self) -> &Model {
        self.doc.model()
    }
    pub fn document(&self) -> &Document {
        &self.doc
    }
    pub fn scene(&self) -> &Scene {
        &self.scene
    }
    /// What to draw: the preview of a step in progress, or the model.
    pub fn display_scene(&self) -> &Scene {
        // A timelapse playing shows the recording, not the document.
        self.playback_scene
            .as_ref()
            .or(self.preview.as_ref())
            .unwrap_or(&self.scene)
    }

    fn set_preview(&mut self, m: Option<Model>) {
        let detail = self.own_detail();
        let scene = m.map(|m| {
            let own = prism_geom::with_per_turn(detail, || Scene::build_with(&m, self.view.guides));
            self.compose(own)
        });
        self.set_preview_scene(scene);
    }

    /// Show a scene made another way (a rigid move of the drawn scene).
    /// Any preview job asked for before is dropped.
    fn set_preview_scene(&mut self, scene: Option<Scene>) {
        self.forget_preview_jobs();
        self.show_preview_scene(scene);
    }

    fn show_preview_scene(&mut self, scene: Option<Scene>) {
        let had = self.preview.is_some();
        self.preview = scene;
        if had || self.preview.is_some() {
            self.version += 1;
            self.highlight_dirty = true;
            self.dirty = true;
        }
    }
    /// Start or stop the modeling recorder (brief 60): never on unless
    /// asked.
    pub fn record_modeling(&mut self, on: bool) {
        if on {
            self.doc.start_recording();
        } else {
            self.doc.stop_recording();
        }
        self.dirty = true;
    }

    /// Whether the modeling recorder is on.
    pub fn modeling_recording_on(&self) -> bool {
        self.doc.is_recording()
    }

    /// What the modeling recorder holds, if anything.
    pub fn modeling_recording(&self) -> Option<&prism_doc::recorder::Recording> {
        self.doc.recording()
    }

    /// Take a recording read from beside the document.
    pub fn set_modeling_recording(&mut self, rec: prism_doc::recorder::Recording) {
        self.doc.set_recording(rec);
    }

    /// How many steps the modeling recorder holds.
    pub fn modeling_steps(&self) -> usize {
        self.doc
            .recording()
            .map_or(0, prism_doc::recorder::Recording::len)
    }

    /// Changes whenever the model does.
    pub fn version(&self) -> u64 {
        self.version
    }
    pub fn camera(&self) -> Camera {
        self.motion.as_ref().map_or(self.camera, Motion::current)
    }
    pub fn tool(&self) -> &str {
        &self.tool
    }
    pub fn selection(&self) -> &Selection {
        &self.selection
    }
    pub fn hover(&self) -> Option<Hit> {
        // A timelapse playing shows no hover of the document.
        if self.playback.is_some() {
            return None;
        }
        self.hover.map(|p| p.hit)
    }

    /// What else the hover takes, as a click would select it: the whole
    /// smooth surface of a hovered face, the whole curve of a hovered arc
    /// (owner, 2026-11-11: hovering highlighted half a cylinder).
    pub fn hover_more(&self) -> Selection {
        let mut sel = Selection::default();
        if self.playback.is_some() {
            return sel;
        }
        let m = self.work_model();
        match self.hover() {
            Some(Hit::Face(f)) if m.face(f).is_some() => {
                sel.faces.extend(prism_ops::select::surface(m, f));
            }
            Some(Hit::Edge(e)) if m.edge(e).is_some() => {
                sel.edges.extend(m.curve_edges(e));
            }
            _ => {}
        }
        sel
    }
    pub fn inference(&self) -> Option<&Inference> {
        self.inference.as_ref()
    }
    pub fn timings(&self) -> &Timings {
        &self.timings
    }
    pub fn view(&self) -> View {
        View::with_lens(&self.camera(), self.size.0, self.size.1, self.lens)
    }
    pub fn is_recording(&self) -> bool {
        self.recording.is_some()
    }
    /// Whether a tool step is in progress (a line or rectangle started).
    pub fn in_operation(&self) -> bool {
        self.line_start.is_some()
            || self.rect.is_some()
            || self.shape.is_some()
            || self.arc.is_some()
            || self.curve.is_some()
            || self.rrect.is_some()
            || self.freehand.is_some()
            || self.axes_op.is_some()
            || self.section_op.is_some()
            || self.dim_op.is_some()
            || self.cplane_op.is_some()
            || !self.cplane_pts.is_empty()
            || self.light_place.is_some()
            || self.light_drag.is_some()
            || self.solid_first.is_some()
            || self.cage_start().is_some()
            || self.boxing.is_some()
            || self.edit.is_some()
            || self.shell_op.is_some()
            || self.texpos_active()
            || self.pasting()
            || self.wheel_drag.is_some()
            || self.deform_drag.is_some()
    }
    pub fn take_dirty(&mut self) -> bool {
        std::mem::take(&mut self.dirty)
    }
    pub fn take_highlight_dirty(&mut self) -> bool {
        std::mem::take(&mut self.highlight_dirty)
    }
    pub fn take_overlay_dirty(&mut self) -> bool {
        std::mem::take(&mut self.overlay_dirty)
    }
    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    /// Draw everything again: the picture, the highlight and the tool
    /// feedback (after switching to this document's tab).
    pub fn mark_all_dirty(&mut self) {
        self.dirty = true;
        self.highlight_dirty = true;
        self.overlay_dirty = true;
    }
    /// Whether the camera is still easing (keep drawing frames).
    pub fn animating(&self) -> bool {
        self.motion.is_some() || !self.effects.is_empty() || self.job.is_some() || self.sweeping()
    }
    /// When a hovered point will wake, so the app can wake the session then.
    pub fn next_wake(&self) -> Option<f64> {
        let infer = if self.wants_inference() {
            self.mem.wakes_at(&self.settings)
        } else {
            None
        };
        // The view still for a moment: detail is looked at again; a
        // timelapse playing wakes every frame.
        [infer, self.detail_wake(), self.timelapse_wake()]
            .into_iter()
            .flatten()
            .reduce(f64::min)
    }

    /// Whether this character goes to the measurement box rather than to a
    /// shortcut.
    pub fn accepts_char(&self, c: char) -> bool {
        if !self.typed.is_empty() {
            return !c.is_control();
        }
        let editable = self.in_operation() && self.boxing.is_none()
            || self.ann_typing()
            || self.last_op.is_some() && self.typing_tool()
            || self.tool == FILLET
            || self.tool == texpos::TEXTURE && self.texpos_active()
            || self.tool == ZOOM
            || self.tool == views::WALK;
        editable && (c.is_ascii_digit() || c == '.' || c == '-' || c == self.number.decimal)
    }

    fn typing_tool(&self) -> bool {
        self.tool == LINE
            || self.tool == RECT
            || self.tool == RRECT
            || shapes::is_shape(&self.tool)
            || arcs::is_arc(&self.tool)
            || matches!(
                self.tool.as_str(),
                PUSH | MOVE | ROTATE | SCALE | OFFSET | TAPE | PROTRACTOR
            )
    }

    /// The measurement box: its label, value, and whether it shows typing.
    pub fn measurement(&self) -> (String, String, bool) {
        if let Some((l, v)) = self.job_measurement() {
            return (l.to_owned(), v, false);
        }
        let nf = &self.number;
        let (label, value) = if let Some((l, v)) = self.fov_measurement() {
            (l, v)
        } else if let Some((l, v)) = self.edit_measurement() {
            (l, v)
        } else if let Some((l, v)) = self.rrect_measurement() {
            (l, v)
        } else if let Some((l, v)) = self.shape_measurement() {
            (l, v)
        } else if let Some((l, v)) = self.arc_measurement() {
            (l, v)
        } else if let Some((l, v)) = self.light_measurement() {
            (l, v)
        } else if let (Some(start), Some(i)) = (self.line_start, &self.inference) {
            ("Length", nf.show(start.distance(i.point)))
        } else if let Some(r) = &self.rect {
            ("Size", nf.show_pair(r.du.abs(), r.dv.abs()))
        } else if self.tool == RECT {
            match self.rect_memory {
                Some((w, h)) => ("Size", nf.show_pair(w, h)),
                None => ("Size", String::new()),
            }
        } else {
            match (&self.last_op, self.typing_tool()) {
                (Some(LastOp::Line { len, .. }), true) => ("Length", nf.show(*len)),
                (Some(LastOp::Rect { op }), true) => {
                    ("Size", nf.show_pair(op.du.abs(), op.dv.abs()))
                }
                _ => ("", String::new()),
            }
        };
        if !self.typed.is_empty() {
            return (label.to_owned(), self.typed.clone(), true);
        }
        let value = if value.is_empty() {
            "—".to_owned()
        } else {
            value
        };
        (label.to_owned(), value, false)
    }

    /// The status bar's hint for the tool's next step (feel test `hintText(`).
    /// The hint is a notice: a refusal, or an edit that did more than asked.
    pub fn hint_is_notice(&self) -> bool {
        self.notice.is_some()
    }

    pub fn hint(&self) -> &'static str {
        if let Some(h) = self.notice {
            return h;
        }
        if let Some(h) = self.surface_hint() {
            return h;
        }
        if self.over_closed_group && self.edit.is_none() {
            return CLOSED_GROUP;
        }
        if let Some(h) = self.paste_hint().or_else(|| self.wheel_hint()) {
            return h;
        }
        if let Some(h) = self.camera_hint() {
            return h;
        }
        if let Some(h) = self.cage_hint() {
            return h;
        }
        // Only for the edit it was worked out for (not a later Eraser drag).
        if let Some(r) = self.refused.filter(|_| {
            matches!(
                self.edit,
                Some(
                    edit::EditOp::Push { .. }
                        | edit::EditOp::Offset { .. }
                        | edit::EditOp::Move { .. }
                        | edit::EditOp::Rotate { .. }
                        | edit::EditOp::Scale { .. }
                )
            )
        }) {
            return r;
        }
        if let Some(h) = self.texpos_hint() {
            return h;
        }
        if let Some(h) = self.edit_hint() {
            return h;
        }
        if let Some(h) = self.shape_hint() {
            return h;
        }
        if let Some(h) = self.arc_hint() {
            return h;
        }
        if let Some(h) = self.curve_hint() {
            return h;
        }
        if let Some(h) = self
            .rrect_hint()
            .or_else(|| self.freehand_hint())
            .or_else(|| self.axes_hint())
            .or_else(|| self.mirror_hint())
            .or_else(|| self.array_hint())
            .or_else(|| self.prim_hint())
            .or_else(|| self.section_hint())
            .or_else(|| self.work_plane_hint())
            .or_else(|| self.light_hint())
            .or_else(|| self.dim_hint())
            .or_else(|| self.text_hint())
            .or_else(|| self.solid_hint())
            .or_else(|| self.joint_hint())
        {
            return h;
        }
        match self.tool.as_str() {
            LINE if self.line_start.is_some() => {
                "Click the next point · Shift locks the inference · arrows lock an axis · type a length + Enter · Esc stops"
            }
            LINE => {
                "Click a start point. Hover points to wake them, then draw aligned to them from elsewhere."
            }
            RECT if self.rect.is_some() => {
                "Click the opposite corner · type width,height + Enter (2,1.5) · arrows pick the plane · Esc cancels"
            }
            RECT => "Click the first corner. It draws on the face or plane under the cursor.",
            SELECT if self.shell_target().is_some() => shelling::HANDLE,
            SELECT => {
                "Click to select · Shift toggles · Ctrl adds · double-click face + edges · triple-click connected · drag a box · Del deletes"
            }
            ORBIT => {
                "Orbit: drag to look around (Shift pans) · wheel zooms · Esc returns to your tool"
            }
            PAN => "Pan: drag to slide the view · wheel zooms · Esc returns to your tool",
            ZOOM => "Zoom: drag up to zoom in, down to zoom out · Esc returns to your tool",
            _ => "Middle-drag orbits, Shift+middle-drag pans, the wheel zooms.",
        }
    }

    /// The lock chip's text.
    pub fn lock_text(&self) -> Option<String> {
        match self.lock {
            Lock::Axis(a) => Some(format!("{} locked", infer::AXIS_NAMES[a as usize])),
            Lock::None => None,
        }
    }

    // ---------- recording ----------

    pub fn start_recording(&mut self) {
        self.recording = Some(Recording {
            about: Recording::ABOUT.to_owned(),
            model: self.doc.model().clone(),
            camera: self.camera(),
            tool: self.tool.clone(),
            size: self.size,
            settings: self.settings,
            events: Vec::new(),
            result: String::new(),
            alt_loop: self.alt_loop,
            ctrl_copy: self.ctrl_copy,
            brush: self.brush,
            brush_copy: match self.brush {
                Brush::Material(id) => self
                    .doc
                    .assembly()
                    .material(id)
                    .or(self.brush_copy.as_ref())
                    .cloned(),
                Brush::Mix => self.brush_copy.clone(),
                _ => None,
            },
            materials: self
                .doc
                .assembly()
                .materials()
                .0
                .iter()
                .map(|(id, m)| (*id, m.clone()))
                .collect(),
            round_size: self.round_size,
            round_chamfer: self.round_chamfer,
            shell_size: self.shell_size,
            shell_outside: self.shell_outside,
            assembly: Some(self.doc.assembly().clone()),
            open: self.ctx.clone(),
            selected: self.groups.iter().copied().collect(),
            result_assembly: None,
            start: Some(StartState {
                units: self.number.units,
                decimal: self.number.decimal,
                lens: self.lens,
                view: self.view.clone(),
                smart_on: self.smart_on,
                nav: self.nav,
                selection: self.selection.clone(),
                sides: self.sides,
                last_push: self.last_push,
                last_offset: self.last_offset,
                last_tape: self.last_tape,
                clipboard: self.clipboard.as_deref().cloned(),
            }),
            jobs: true,
            steps: self.view_steps,
            loft_selection: self.loft_selection,
        });
        self.rec_seen = (self.doc.revision(), self.doc.log().count());
        self.rec_view = Some(self.view_state());
    }

    fn view_state(&self) -> (Camera, Vec<InstanceId>, BTreeSet<InstanceId>, Selection) {
        (
            self.camera,
            self.ctx.clone(),
            self.groups.clone(),
            self.selection.clone(),
        )
    }

    /// Stop recording and return it, as JSON.
    pub fn stop_recording(&mut self) -> Option<String> {
        self.record_outside();
        let mut r = self.recording.take()?;
        r.result = self.doc.model().geometry_json();
        r.result_assembly = serde_json::to_string(self.doc.assembly()).ok();
        serde_json::to_string_pretty(&r).ok()
    }

    /// Play a recording from its start. Returns the session at the end.
    pub fn replay(r: &Recording) -> Session {
        let next = r.materials.last().map_or(0, |(id, _)| id.0 + 1);
        // A recording that kept the whole assembly starts from it; an older
        // one starts from its top-level model and materials.
        let asm = r.assembly.clone().unwrap_or_else(|| {
            prism_doc::Assembly::with_model(r.model.clone()).with_materials(
                r.materials.iter().cloned().collect(),
                next,
                Default::default(),
            )
        });
        let mut s = Session::new(Document::with_assembly(asm));
        if !r.open.is_empty() {
            s.ctx = r.open.clone();
            s.build_scene();
        }
        s.groups = r.selected.iter().copied().collect();
        s.camera = r.camera;
        s.tool = r.tool.clone();
        s.size = r.size;
        s.settings = r.settings;
        s.ease = false;
        s.alt_loop = r.alt_loop;
        s.ctrl_copy = r.ctrl_copy;
        s.brush = r.brush;
        s.brush_copy = r.brush_copy.clone();
        s.round_size = r.round_size;
        s.round_chamfer = r.round_chamfer;
        s.shell_size = r.shell_size;
        s.shell_outside = r.shell_outside;
        s.sync_jobs = !r.jobs;
        s.view_steps = r.steps;
        s.loft_selection = r.loft_selection;
        if let Some(st) = &r.start {
            s.number = NumberFormat {
                decimal: st.decimal,
                units: st.units,
            };
            s.set_lens(st.lens);
            s.set_view_style(st.view.clone());
            s.smart_on = st.smart_on;
            s.nav = st.nav;
            s.selection = st.selection.clone();
            s.sides = st.sides;
            s.last_push = st.last_push;
            s.last_offset = st.last_offset;
            s.last_tape = st.last_tape;
            s.clipboard = st.clipboard.clone().map(std::sync::Arc::new);
            s.highlight_dirty = true;
        }
        for e in &r.events {
            s.handle(e);
        }
        s
    }

    // ---------- handling ----------

    /// Edits made since the last input that no input made (a window's
    /// field, the Inspector): put in the recording as commands, so the
    /// replay makes them. Undo made the same way becomes Undo actions.
    fn record_outside(&mut self) {
        if self.recording.is_none() {
            return;
        }
        self.record_commands_outside();
        let now = self.view_state();
        if self.rec_view.as_ref() != Some(&now) {
            let (camera, open, groups, selection) = now.clone();
            let t = self.time;
            if let Some(r) = &mut self.recording {
                r.events.push(Event {
                    t,
                    input: Input::View {
                        camera,
                        open,
                        groups,
                        selection,
                    },
                });
            }
            self.rec_view = Some(now);
        }
    }

    fn record_commands_outside(&mut self) {
        if self.doc.revision() == self.rec_seen.0 {
            return;
        }
        let (_, len) = self.rec_seen;
        let now = self.doc.log().count();
        let t = self.time;
        let mut inputs = Vec::new();
        if now > len {
            let commands: Vec<_> = self.doc.log().skip(len).cloned().collect();
            inputs.push(Input::Commands { commands });
        } else {
            for _ in now..len {
                inputs.push(Input::Action {
                    id: "edit.undo".into(),
                });
            }
        }
        self.rec_seen = (self.doc.revision(), now);
        if let Some(r) = &mut self.recording {
            r.events
                .extend(inputs.into_iter().map(|input| Event { t, input }));
        }
    }

    pub fn handle(&mut self, e: &Event) -> Response {
        self.record_outside();
        if let Some(r) = &mut self.recording {
            r.events.push(e.clone());
        }
        // Steps the modeling recorder keeps carry this event's time.
        self.doc.set_time(e.t);
        let resp = self.handle_input(e);
        self.detail_after(e.t);
        if self.recording.is_some() {
            self.rec_seen = (self.doc.revision(), self.doc.log().count());
            self.rec_view = Some(self.view_state());
        }
        resp
    }

    fn handle_input(&mut self, e: &Event) -> Response {
        let dt = (e.t - self.time).max(0.0);
        self.time = e.t;
        if let Some(m) = &mut self.motion {
            self.dirty = true;
            if !m.step(dt) {
                self.motion = None;
            }
        }
        self.effects_age();
        // A timelapse playing: time moves it on; only the camera, its
        // window and Esc (which closes it) get through.
        if self.playback.is_some() {
            self.timelapse_time(dt);
            if matches!(e.input, Input::Key { key: Key::Escape }) {
                self.timelapse_set(TimelapseOp::Close);
                return Response::default();
            }
            if !self.timelapse_allows(&e.input) {
                return Response::default();
            }
        }
        let mut resp = Response::default();
        // A Weld refusal lasts until the next click or command.
        if matches!(e.input, Input::Press { .. } | Input::Action { .. })
            && self.notice.is_some_and(|n| {
                [
                    prism_ops::curves::NOTHING,
                    prism_ops::curves::NOT_A_CHAIN,
                    prism_ops::curves::ALREADY,
                    prism_ops::convert::NOTHING,
                    prism_ops::convert::NOT_A_CHAIN,
                    prism_ops::convert::MIXED,
                    prism_ops::convert::MEETS,
                    prism_ops::convert::CURVED,
                    prism_ops::convert::FAILED,
                    prism_ops::convert::NO_FACES,
                    prism_ops::convert::NOT_A_GRID,
                    prism_ops::convert::BORDERS,
                    prism_ops::convert::TRIMMED,
                ]
                .contains(&n)
            })
        {
            self.notice = None;
            self.overlay_dirty = true;
        }
        if self.job_input(&e.input, &mut resp)
            || self.round_commit_input(&e.input, &mut resp)
            || self.sweep_input(&e.input, &mut resp)
        {
            return resp;
        }
        match &e.input {
            Input::Resize { w, h } => {
                if (*w, *h) != self.size {
                    self.size = (w.max(1.0), h.max(1.0));
                    self.dirty = true;
                }
            }
            Input::Move { x, y } => self.moved(DVec2::new(*x, *y)),
            Input::Press {
                button,
                x,
                y,
                shift,
                ctrl,
                alt,
            } => {
                self.press_alt = *alt;
                // Picking curves for a surface: a click adds or takes out.
                let shift = *shift || self.surface_picking();
                self.press(*button, DVec2::new(*x, *y), shift, *ctrl, &mut resp);
            }
            Input::Release { button } => {
                self.release(*button);
                if *button == Button::Right
                    && let Some(s) = self.nav_right_click()
                {
                    self.right_click(s, &mut resp);
                }
            }
            Input::Wheel { x, y, notches } => {
                let s = DVec2::new(*x, *y);
                self.settle_goal();
                let view = self.view();
                let q = self.surface(&view, s);
                let goal = self.camera.wheel_lens(
                    q,
                    self.nav_notches(*notches),
                    self.min_distance(),
                    self.lens,
                );
                self.ease_to(goal, EASE_WHEEL);
                self.refresh();
            }
            Input::Scroll { x, y, dx, dy } => {
                self.nav_scroll(DVec2::new(*x, *y), DVec2::new(*dx, *dy));
            }
            Input::Pinch { x, y, factor } => {
                self.settle();
                let view = self.view();
                let q = self.surface(&view, DVec2::new(*x, *y));
                self.camera = self.camera.pinch_lens(
                    q,
                    factor.powf(self.nav.zoom_speed),
                    self.min_distance(),
                    self.lens,
                );
                self.dirty = true;
                self.refresh();
            }
            Input::Key { key } => self.key(*key, &mut resp),
            Input::ShiftDown => {
                self.shift_held = true;
                self.paint_keys_changed();
                if let Some(i) = &self.inference
                    && let Some(a) = i.axis
                    && self.lock == Lock::None
                    && i.kind == Kind::Guide
                {
                    self.set_lock(Lock::Axis(a));
                    self.shift_locked = true;
                }
            }
            Input::CtrlTap => self.toggle_copy(),
            Input::AltTap if self.tool == SCALE => self.toggle_scale_centre(),
            Input::AltTap if self.tool == FOLLOW => self.toggle_follow_perimeter(),
            Input::AltTap if self.tool == PAINT => self.toggle_sampling(),
            Input::Held { ctrl, alt } => {
                if *ctrl && !self.ctrl_held && self.tool == CURVE {
                    self.curve_through = !self.curve_through;
                    self.overlay_dirty = true;
                    self.dirty = true;
                }
                self.ctrl_held = *ctrl;
                self.alt_held = *alt;
                self.paint_keys_changed();
                self.round_preview();
            }
            Input::Round { op } => self.round_set(*op),
            Input::Shell { op } => self.shell_set(*op),
            Input::Sweep { op } => self.sweep_set(op.clone()),
            Input::Loft { op } => self.loft_set(*op),
            Input::Timelapse { op } => self.timelapse_set(op.clone()),
            Input::Place { def } => self.place_start(*def),
            Input::PlaceLibrary { clip } => {
                self.library_place_start(std::sync::Arc::new((**clip).clone()))
            }
            Input::WheelDesigner { op } => self.wheel_set(op),
            Input::Tolerance { op } => self.fit_set(op),
            Input::FitHelper { op } => self.fit_helper_set(*op),
            Input::Deform { kind } => self.deform_kind_set(*kind),
            Input::AltTap => self.toggle_loop(),
            Input::ShiftUp => {
                self.shift_held = false;
                self.paint_keys_changed();
                if self.shift_locked {
                    self.shift_locked = false;
                    self.set_lock(Lock::None);
                }
            }
            Input::Text { text } => {
                self.typed.push_str(text);
                self.overlay_dirty = true;
            }
            Input::Tool { id } => self.set_tool(id),
            Input::Action { id } => self.action(id),
            Input::Commands { commands } => {
                for c in commands {
                    self.doc.run(c.clone());
                }
                self.model_changed();
            }
            Input::View {
                camera,
                open,
                groups,
                selection,
            } => {
                self.motion = None;
                self.camera = *camera;
                if self.ctx != *open {
                    self.cancel();
                    self.ctx = open.clone();
                    self.model_changed();
                }
                self.groups = groups.clone();
                self.selection = selection.clone();
                self.highlight_dirty = true;
                self.overlay_dirty = true;
                self.dirty = true;
                self.refresh();
            }
            Input::Time => {
                if self.mem.tick(self.time, &self.settings) {
                    self.refresh();
                }
            }
        }
        if self.surface_pick.is_some() {
            self.surface_update();
        }
        resp
    }

    fn set_tool(&mut self, id: &str) {
        if id == self.tool {
            return;
        }
        self.cage_notice = None;
        self.notice = None;
        self.tape_resize = None;
        if is_nav(id) && !is_nav(&self.tool) {
            self.before_nav = self.tool.clone();
        }
        let was_array = self.tool == ARRAY_TOOL || self.tool == PRIM_TOOL;
        self.cancel();
        self.over_closed_group = false;
        self.tool = id.to_owned();
        if was_array {
            self.set_preview_scene(None);
        }
        if id == ARRAY_TOOL {
            self.array_preview();
        }
        if id == PRIM_TOOL {
            self.prim_shown = None;
            self.prim_ghost();
        }
        // A new loop is for one pull at a time, never left on unseen.
        self.alt_loop = false;
        self.sampling = false;
        self.paint_at = None;
        self.last_shape = None;
        self.rot_lock = None;
        self.ctrl_copy = false;
        self.mem.clear();
        self.lock = Lock::None;
        self.last_op = None;
        self.drag = None;
        if self.hover.take().is_some() {
            self.highlight_dirty = true;
            self.dirty = true;
        }
        self.inference = None;
        if id == TEXTURE {
            self.texpos_picked();
        }
        if booleans::is_solid_tool(id) {
            self.solid_tool_picked();
        }
        if id == LOFT && self.loft_selection {
            self.loft_from_selection();
        }
        self.overlay_dirty = true;
        self.dirty = true;
        self.refresh();
    }

    fn set_lock(&mut self, l: Lock) {
        self.lock = l;
        self.overlay_dirty = true;
        self.refresh();
    }

    /// Cancel the step in progress; the tool stays.
    fn cancel(&mut self) {
        self.cancel_edit();
        self.paste_cancel();
        self.glue_aim = None;
        self.glue_sign = None;
        if self.wheel_drag.take().is_some() {
            self.overlay_dirty = true;
        }
        self.deform_cancel();
        if self.wheel_preview.take().is_some() {
            self.set_preview_scene(None);
            self.build_scene();
        }
        self.line_start = None;
        self.prim_down = None;
        self.rect = None;
        self.shape = None;
        self.arc = None;
        self.curve = None;
        self.rrect = None;
        self.freehand = None;
        self.axes_op = None;
        self.joint_op = None;
        self.joint_drag = None;
        self.section_op = None;
        self.section_ghost = None;
        self.cplane_ghost = None;
        self.dim_op = None;
        self.cplane_op = None;
        self.cplane_pts.clear();
        self.light_place = None;
        self.light_drag = None;
        self.solid_first = None;
        self.cage_cancel();
        self.last_fillet = None;
        self.round_last = None;
        self.round_notice = None;
        self.round_clear();
        self.loft_clear();
        self.shell_clear();
        self.follow_notice = None;
        self.follow_perimeter = false;
        self.texpos_cancel();
        self.texpos_notice = None;
        self.boxing = None;
        self.typed.clear();
        self.lock = Lock::None;
        self.shift_locked = false;
        self.overlay_dirty = true;
        self.dirty = true;
    }

    fn key(&mut self, key: Key, resp: &mut Response) {
        match key {
            Key::Escape => {
                resp.used_escape = true;
                if !self.typed.is_empty() {
                    self.typed.clear();
                    self.overlay_dirty = true;
                } else if is_nav(&self.tool) {
                    let back = self.before_nav.clone();
                    self.set_tool(&back);
                    resp.tool = Some(back);
                } else if self.surface_escape()
                    || self.shell_escape()
                    || self.loft_escape(resp)
                    || self.round_escape()
                {
                } else if self.in_operation() {
                    self.cancel();
                    self.refresh();
                } else if self.lock != Lock::None || !self.mem.woken.is_empty() {
                    self.lock = Lock::None;
                    self.mem.clear();
                    self.overlay_dirty = true;
                    self.refresh();
                } else if self.cage.is_some() {
                    self.cage_leave();
                } else if !self.close_group() {
                    resp.used_escape = false;
                }
            }
            Key::Backspace => {
                self.typed.pop();
                self.overlay_dirty = true;
            }
            Key::Enter => self.enter(),
            Key::Up | Key::Right | Key::Left | Key::Down if self.walk_key(key) => {}
            Key::Up | Key::Right | Key::Left | Key::Down
                if matches!(self.tool.as_str(), ROTATE | PROTRACTOR) && self.edit.is_none() =>
            {
                let axis = match key {
                    Key::Right => Some(0),
                    Key::Left => Some(1),
                    _ => None,
                };
                self.rotate_arrow(axis, key == Key::Up);
            }
            Key::Up | Key::Right | Key::Left => {
                let a = match key {
                    Key::Up => 2,
                    Key::Right => 0,
                    _ => 1,
                };
                let l = if self.lock == Lock::Axis(a) {
                    Lock::None
                } else {
                    Lock::Axis(a)
                };
                self.shift_locked = false;
                self.set_lock(l);
            }
            Key::Down => {
                self.shift_locked = false;
                self.set_lock(Lock::None);
            }
        }
    }

    // ---------- camera ----------

    fn min_distance(&self) -> f64 {
        self.scene.tol.dist * MIN_DISTANCE_TOLS
    }

    fn surface(&self, view: &View, s: DVec2) -> DVec3 {
        let fallback = pick::fallback_distance(&self.scene, view, self.camera.target);
        camera::surface_point(view, s, pick::model_point(&self.scene, view, s), fallback)
    }

    fn settle(&mut self) {
        if let Some(m) = self.motion.take() {
            self.camera = m.goal();
        }
    }

    /// Finish any camera ease now (an assistant clicking at model points
    /// needs the camera where it is going, not where it is on the way).
    pub fn settle_camera(&mut self) {
        if self.motion.is_some() {
            self.settle();
            self.dirty = true;
        }
    }

    /// Wheel steps during an ease build on its goal.
    fn settle_goal(&mut self) {
        if let Some(m) = &self.motion {
            self.camera = m.goal();
        }
    }

    fn ease_to(&mut self, goal: Camera, duration: f64) {
        let now = self.camera();
        self.motion = (self.ease && !self.reduce_motion).then(|| Motion::new(now, goal, duration));
        self.camera = goal;
        self.dirty = true;
    }

    // ---------- the model ----------

    fn run(&mut self, c: Command) -> bool {
        self.run_with(c, None)
    }

    /// [`Session::run`], taking the model the preview on screen already
    /// built for `c` when it has one (letting go after a pull: brief 59
    /// Part B), instead of building it again.
    fn run_reusing(&mut self, c: Command) -> bool {
        let built = self.take_built(&c);
        self.run_with(c, built)
    }

    fn run_with(&mut self, c: Command, built: Option<Model>) -> bool {
        // Nothing changes a locked group: say so instead.
        if c.locked_in(self.doc.assembly()) {
            self.notice = Some(LOCKED);
            self.overlay_dirty = true;
            self.dirty = true;
            return false;
        }
        let before = self.effect_before();
        let kind = self.effect_kind(&c);
        let live = self.live_features();
        let asked = inspector::takes_features_off(&c);
        let changed = match built {
            Some(m) => self.doc.run_built(c, m),
            None => self.run_here(c),
        };
        if changed {
            // An edit of what a live feature made bakes it (said so).
            if !asked && self.live_features() < live {
                self.notice = Some(inspector::FEATURE_BAKED);
            }
            self.model_changed();
            self.effect_after(before, kind);
            true
        } else {
            false
        }
    }

    fn model_changed(&mut self) {
        self.version += 1;
        // A preview still being built is of the old model.
        self.forget_preview_jobs();
        // The Fillet preview was of the old model.
        if self.round_shown.take().is_some() && self.tool == FILLET {
            self.preview = None;
            self.highlight_dirty = true;
        }
        let t0 = self.measure.map(|f| f());
        self.build_scene();
        self.cage_check();
        if self.tool == lofting::LOFT {
            self.loft_update();
        }
        // The face being positioned went (undo, another edit).
        if let Some(f) = self.texpos.as_ref().map(|t| t.face())
            && self.work_model().face(f).is_none()
        {
            self.texpos_cancel();
        }
        if self.health_view {
            self.refresh_health();
        }
        if let (Some(f), Some(t0)) = (self.measure, t0) {
            self.timings.scene_ms = (f() - t0) * 1e3;
        }
        let m = self.work.as_ref().unwrap_or_else(|| self.doc.model());
        self.selection.vertices.retain(|v| m.has_vertex(*v));
        self.selection.edges.retain(|e| m.edge(*e).is_some());
        self.selection.faces.retain(|f| m.face(*f).is_some());
        self.selection.guides.retain(|g| m.guide(*g).is_some());
        self.hover_guide = None;
        self.hover = None;
        self.mem.prev = None;
        self.highlight_dirty = true;
        self.overlay_dirty = true;
        self.dirty = true;
    }

    /// Open a document (File > New and Open): the selection, tool steps and
    /// undo history start fresh. With a camera, the view goes there; else
    /// it fits the model.
    pub fn open_document(&mut self, doc: Document, camera: Option<Camera>) {
        self.load(doc);
        if let Some(c) = camera {
            self.motion = None;
            self.camera = c;
            self.dirty = true;
        }
    }

    /// Add imported geometry beside the model, in one undo step, and fit
    /// the view to it. Returns whether anything was added.
    pub fn import(&mut self, model: Model) -> bool {
        self.import_painted(model, Vec::new())
    }

    /// [`Session::import`] with the file's materials (Basic Materials part
    /// 3): faces painted `MaterialId(k)` get the `k`-th of `materials`,
    /// which are added to the document (with their images) in the same
    /// step.
    pub fn import_painted(
        &mut self,
        mut model: Model,
        materials: Vec<(prism_doc::Material, Option<prism_doc::Image>)>,
    ) -> bool {
        let Some((lo, hi)) = model.bbox() else {
            return false;
        };
        self.cancel();
        let next = self.doc.assembly().materials().1;
        let ids: Vec<prism_topo::FaceId> = model.faces().map(|(id, _)| id).collect();
        for f in ids {
            model.edit_face(f, |x| {
                for side in [&mut x.paint.front, &mut x.paint.back] {
                    *side = side
                        .filter(|k| (k.0 as usize) < materials.len())
                        .map(|k| prism_topo::MaterialId(next + k.0));
                }
            });
        }
        let mut commands = Vec::new();
        for (m, image) in materials {
            if let Some(image) = image {
                commands.push(Command::AddImage { image });
            }
            commands.push(Command::AddMaterial { material: m });
        }
        commands.push(Command::Import { model });
        if !self.run(Command::Batch { commands }) {
            return false;
        }
        let goal = self.camera.extents(lo, hi, self.view().aspect());
        self.ease_to(goal, EASE_EXTENTS);
        self.refresh();
        true
    }

    /// Import a file's objects as groups and components (brief 35): the
    /// clip is pasted where it stands, one undo step, and the view fits it.
    pub fn import_assembly(&mut self, clip: prism_doc::Assembly) -> bool {
        let Some((lo, hi)) = clip.flattened().bbox() else {
            return false;
        };
        self.cancel();
        // Where it stands in the world (the command places it in the open
        // group's coordinates).
        if !self.run(Command::Paste {
            clip: Box::new(clip),
            at: prism_math::DAffine3::IDENTITY,
        }) {
            return false;
        }
        let goal = self.camera.extents(lo, hi, self.view().aspect());
        self.ease_to(goal, EASE_EXTENTS);
        self.refresh();
        true
    }

    /// What is shown and how (View Settings).
    pub fn view_style(&self) -> &prism_view::ViewStyle {
        &self.view
    }

    /// Change the view style: the drawing style follows, and faces stop
    /// hiding or being picked in X-ray and Wireframe.
    pub fn set_view_style(&mut self, v: prism_view::ViewStyle) {
        if v == self.view {
            return;
        }
        // Guides and hidden objects change what the scene holds.
        let rebuild = v.guides != self.view.guides
            || v.hidden != self.view.hidden
            || v.compensated != self.view.compensated
            || v.section != self.view.section;
        self.view = v;
        self.style = self.view.apply(&Style::default());
        if rebuild {
            self.model_changed();
        } else {
            self.set_pick_flags();
            self.version += 1;
            self.highlight_dirty = true;
            self.overlay_dirty = true;
            self.dirty = true;
        }
        self.refresh();
    }

    /// The document's saved styles.
    pub fn styles(&self) -> &prism_view::view_style::Styles {
        &self.styles
    }

    /// Replace the saved styles (a file opened).
    pub fn set_styles(&mut self, styles: prism_view::view_style::Styles) {
        self.styles = styles;
    }

    /// Whether the view differs from the style it is named after.
    pub fn style_changed(&self) -> bool {
        self.styles.changed(&self.view)
    }

    /// Show the style called `name`.
    pub fn pick_style(&mut self, name: &str) -> bool {
        let Some(v) = self.styles.get(name) else {
            return false;
        };
        self.set_view_style(v);
        true
    }

    /// Write the view's changes into its style.
    pub fn update_style(&mut self) {
        self.styles.update(&self.view);
        self.notice = Some("Style updated");
    }

    /// Keep the view as a new style, and name the view after it.
    pub fn save_style_as_new(&mut self) {
        let mut v = self.view.clone();
        self.styles.save_new(&mut v);
        self.notice = Some("Saved as a new style");
        self.view.name = v.name;
    }

    /// Back to the built-in version of the view's style.
    pub fn reset_style(&mut self) {
        if let Some(v) = self.styles.reset(&self.view.name.clone()) {
            self.set_view_style(v);
        }
    }

    /// Rename a document style (the view follows when it shows it).
    pub fn rename_style(&mut self, from: &str, to: &str) {
        match self.styles.rename(from, to) {
            Ok(()) => {
                if self.view.name == from {
                    self.view.name = to.trim().to_owned();
                }
            }
            Err(e) => self.notice = Some(e),
        }
    }

    /// Delete a document style. The view keeps its look; it is then named
    /// after Default and shows as changed.
    pub fn delete_style(&mut self, name: &str) {
        if !self.styles.delete(name) {
            self.notice = Some("Built-in styles stay");
            return;
        }
        if self.view.name == name {
            self.view.name = prism_view::view_style::PRESETS[0].to_owned();
        }
    }

    /// Whether faces hide and can be picked, from the view style.
    fn set_pick_flags(&mut self) {
        use prism_view::style::FaceDraw;
        self.scene.faces_hide = self.style.faces == FaceDraw::Solid;
        self.scene.faces_pick = self.style.faces != FaceDraw::None;
        // Check Fit's colours are materials: shown whatever the face style.
        self.scene.materials_shown = self.style.materials || self.check_fit;
        self.scene.textures_shown = self.style.textures;
    }

    /// How lengths are shown (File > Document Settings).
    pub fn set_units(&mut self, units: prism_math::DisplayUnits) {
        if self.number.units != units {
            self.number.units = units;
            self.overlay_dirty = true;
            self.dirty = true;
        }
    }

    fn load(&mut self, doc: Document) {
        self.doc = doc;
        // Caches keyed on the old document's revision.
        self.inspector_volume.take();
        self.light_slid = None;
        self.light_solo = None;
        self.light_sel = None;
        self.ctx.clear();
        self.groups.clear();
        self.selection = Selection::default();
        self.cancel();
        self.last_op = None;
        self.mem.clear();
        self.effects_clear();
        self.model_changed();
        if let Some((lo, hi)) = self.scene.bounds {
            let goal = Camera::home().extents(lo, hi, self.view().aspect());
            self.motion = None;
            self.camera = goal;
        }
    }

    fn set_selection(&mut self, s: Selection) {
        if s != self.selection {
            self.selection = s;
            self.highlight_dirty = true;
            self.dirty = true;
        }
    }

    fn action(&mut self, id: &str) {
        if self.camera_action(id) {
            return;
        }
        // A tool's action picks it, even when the app thinks it is active
        // already (the session may have changed tool on its own, as Draw >
        // Surface's commands do when they wait for curves).
        if TOOLS.contains(&id) && id != self.tool && !is_nav(id) {
            self.set_tool(id);
        }
        match id {
            "cam.extents" => {
                if let Some((lo, hi)) = self.scene.bounds {
                    let goal = self.camera.extents(lo, hi, self.view().aspect());
                    self.ease_to(goal, EASE_EXTENTS);
                }
            }
            "edit.selall" => {
                // Hidden loose geometry stays out, as hidden groups do.
                let m = self.work_model();
                let s = Selection {
                    vertices: Default::default(),
                    edges: m
                        .edges()
                        .filter(|(_, e)| !e.hidden)
                        .map(|(id, _)| id)
                        .collect(),
                    faces: m
                        .faces()
                        .filter(|(_, f)| !f.hidden)
                        .map(|(id, _)| id)
                        .collect(),
                    ..Default::default()
                };
                self.set_selection(s);
                self.set_groups(self.all_groups());
            }
            "edit.desel" => {
                self.set_selection(Selection::default());
                self.set_groups(BTreeSet::new());
            }
            "edit.delete" => self.delete(),
            // Everyday Commands part 1 (brief 33).
            "edit.copy" => {
                self.copy();
            }
            "edit.cut" => self.cut(),
            "edit.paste" => self.paste_start(),
            "edit.pasteip" => self.paste_in_place(),
            "edit.lock" => self.set_locked(true),
            "edit.unlock" => self.set_locked(false),
            "isect.ctx" => self.intersect_with_context(),
            "edit.selmat" => self.select_same_material(),
            "tex.reset" => self.texture_reset(),
            "cage.edit" => self.cage_toggle(),
            "cage.add" => self.cage_add(),
            "surf.loft" | "surf.revolve" | "surf.sweep" | "surf.patch" => self.surface_action(id),
            "edit.group" => self.make_group(),
            "edit.comp" => self.make_component(),
            // Edit > Reverse Faces and Orient Faces (Model Health).
            "edit.revface" => {
                if !self.selection.faces.is_empty() {
                    let faces = self.selection.faces.clone();
                    self.cancel();
                    self.run(Command::ReverseFaces { faces });
                }
            }
            // Edit > Soften/Smooth (Exact Curves 4c): the selected edges,
            // or plain again if all of them are soft already.
            "edit.soften" => {
                let edges = self.selection.edges.clone();
                if !edges.is_empty() {
                    let m = self.work_model();
                    let soft = !edges.iter().all(|e| m.edge(*e).is_some_and(|x| x.soft));
                    self.cancel();
                    self.run(Command::Soften { edges, soft });
                }
            }
            // Edit > Weld and Solid > Convert > Curve Chain ↔ NURBS Curve
            // (brief 43): on the selected edges, or the status line says
            // why not.
            "edit.weld" | "conv.curve" | "conv.patch" => {
                let edges = self.selection.edges.clone();
                let c = match id {
                    "edit.weld" => Command::Weld { edges },
                    "conv.curve" => Command::ConvertCurve { edges },
                    _ => Command::ConvertFaces {
                        faces: self.selection.faces.clone(),
                    },
                };
                if let Some(why) = c.refusal(self.work_model()) {
                    self.notice = Some(why);
                    self.overlay_dirty = true;
                    self.dirty = true;
                } else {
                    self.cancel();
                    self.run(c);
                }
            }
            // Smooth / Subdivide (brief 67 part 1): the closed bodies of the
            // selected faces, or the status line says why not.
            // Open Group (menu clean-up, 2026-12-11): as a double-click.
            "edit.open" => {
                if self.selection.is_empty() && self.groups.len() == 1 {
                    let g = *self.groups.iter().next().expect("one");
                    self.open_group(g);
                }
            }
            "tool.subd" => {
                let before: BTreeSet<prism_topo::FaceId> =
                    self.work_model().faces().map(|(id, _)| id).collect();
                let faces = prism_ops::subd::bodies_of(self.work_model(), &self.selection.faces);
                let c = Command::Smooth { faces };
                let why = match &c {
                    Command::Smooth { faces } if faces.is_empty() => {
                        Some(prism_ops::subd::NOT_CLOSED)
                    }
                    _ => c.refusal(self.work_model()),
                };
                if let Some(why) = why {
                    self.notice = Some(why);
                    self.overlay_dirty = true;
                    self.dirty = true;
                } else {
                    self.cancel();
                    self.run(c);
                    self.select_new_faces(&before);
                }
            }
            "edit.orient" => {
                let faces =
                    (!self.selection.faces.is_empty()).then(|| self.selection.faces.clone());
                self.cancel();
                self.run(Command::OrientFaces { faces });
            }
            "edit.hide" => self.hide(),
            "edit.glue" => self.set_glue_on(!self.glue_on),
            "edit.unglue" => self.unglue_selected(),
            "edit.unhideall" => self.unhide_all(),
            "edit.unhide" => self.unhide_selected(),
            "edit.unhidelast" => self.unhide_last(),
            "edit.isolate" => self.isolate(),
            "edit.unique" => self.make_unique(),
            "axes.change" => self.change_axes(),
            "axes.reset" => self.reset_axes(false),
            "axes.centre" => self.reset_axes(true),
            "section.flip" | "section.active" | "section.delete" => self.section_action(id),
            "dim.delete" => self.dim_delete(),
            "cplane.active" | "cplane.delete" => self.work_plane_action(id),
            "lamp.switch" | "lamp.solo" | "lamp.delete" => self.light_action(id),
            "joint.stop" | "joint.unstop" | "joint.delete" => self.joint_action(id),
            "mech.sweep" => self.sweep_start(),
            "fit.check" => self.set_check_fit(!self.check_fit),
            "flip.x" => self.flip(0),
            "flip.y" => self.flip(1),
            "flip.z" => self.flip(2),
            "edit.duplicate" => self.duplicate_again(),
            a if a.starts_with("prim.") => self.prim_pick(a),
            a if a.starts_with("align.") => self.align_action(a),
            "dist.x" => self.distribute(0),
            "dist.y" => self.distribute(1),
            "dist.z" => self.distribute(2),
            "edit.drop" => self.drop_to_face(),
            "edit.center" => self.centre_on_origin(),
            "mirror.x" => self.mirror_axis(0),
            "mirror.y" => self.mirror_axis(1),
            "mirror.z" => self.mirror_axis(2),
            "edit.explode" => self.explode(),
            "edit.bake" => self.bake_features(),
            "edit.explode_feature" => self.explode_selected_feature(),
            "edit.remove_feature" => self.remove_selected_feature(),
            "edit.undo" => {
                self.cancel();
                // Undo of an edit inside a group opens that group again.
                let ctx = self.doc.undo_context();
                let axes = self.doc.undo_command().and_then(axes::model_axes_of);
                if self.doc.undo() {
                    if let Some(a) = axes {
                        self.move_view(&a);
                    }
                    self.ctx = ctx;
                    self.last_op = None;
                    self.effects_clear();
                    self.model_changed();
                }
            }
            "edit.redo" => {
                self.cancel();
                let ctx = self.doc.redo_context();
                let axes = self.doc.redo_command().and_then(axes::model_axes_of);
                if self.doc.redo() {
                    if let Some(a) = axes {
                        self.move_view(&a.inverse());
                    }
                    self.ctx = ctx;
                    self.last_op = None;
                    self.effects_clear();
                    self.model_changed();
                }
            }
            "file.new" => self.load(Document::new()),
            // Edit > Intersect Faces (DECISIONS #29).
            "isect.model" => {
                self.cancel();
                self.run(Command::IntersectFaces { faces: None });
                self.refresh();
            }
            "isect.sel" => self.intersect_selection(),
            id if prism_view::view_style::TOGGLES.contains(&id) => {
                let mut v = self.view.clone();
                v.toggle(id);
                self.set_view_style(v);
            }
            _ => {
                if let Some(doc) = crate::scenes::by_action(id) {
                    self.load(doc);
                }
            }
        }
    }

    // ---------- the mouse ----------

    fn wants_inference(&self) -> bool {
        self.tool == LINE
            || self.tool == RECT
            || shapes::is_shape(&self.tool)
            || arcs::is_arc(&self.tool)
            || self.tool == CURVE
            || self.tool == RRECT
            || self.tool == FREEHAND
            || self.tool == AXES_TOOL
            || self.tool == SECTION_TOOL
            || self.tool == MIRROR_TOOL
            || self.tool == PRIM_TOOL
            || self.tool == HOLE_TOOL
            || self.tool == CPLANE_TOOL
            || light_tool(&self.tool)
            || self.light_drag.is_some()
            || self.tool == DIM_TOOL
            || self.tool == TEXT_TOOL
            || joints::is_joint_tool(&self.tool)
            || self.ann_moving()
            || self.cage_wants_inference()
            || self.edit_wants_inference()
            || self.pasting()
    }

    /// What the tool is doing, with the working plane if one is in use.
    fn context(&self) -> Context {
        let mut c = self.tool_context();
        c.work_plane = self.work_plane_ctx();
        c.origin = self.view.axes;
        c
    }

    fn tool_context(&self) -> Context {
        if self.pasting() {
            return Context::default();
        }
        if self.cage_takes() {
            return Context {
                start: self.cage_start(),
                ..Default::default()
            };
        }
        // From where a dragged lamp was, or up from what it lights.
        if let Some(start) = self.light_start() {
            return Context {
                start: Some(start),
                ..Default::default()
            };
        }
        match self.tool.as_str() {
            LINE => Context {
                start: self.line_start,
                diagonals: true,
                near: self.smart_on,
                ..Default::default()
            },
            RECT => Context {
                start: self.rect.map(|r| r.start),
                no_lock: true,
                ..Default::default()
            },
            CIRCLE | POLYGON => Context {
                start: self.shape.map(|r| r.centre),
                no_lock: true,
                ..Default::default()
            },
            t if arcs::is_arc(t) => Context {
                start: self.arc.as_ref().and_then(|a| a.pts.last().copied()),
                no_lock: true,
                ..Default::default()
            },
            CURVE => Context {
                start: self.curve.as_ref().and_then(|c| c.pts.last().copied()),
                ..Default::default()
            },
            // The first side locks like a line; then the arrows pick the plane.
            RRECT => Context {
                start: self.rrect.map(|r| r.b.unwrap_or(r.a)),
                no_lock: self.rrect.is_some_and(|r| r.b.is_some()),
                ..Default::default()
            },
            DIM_TOOL => Context {
                start: self.dim_op.map(|o| o.b.map_or(o.a, |_| o.at)),
                ..Default::default()
            },
            AXES_TOOL => Context {
                start: self.axes_op.map(|a| a.red.unwrap_or(a.origin)),
                ..Default::default()
            },
            MOVE => match &self.edit {
                // A turn from Move's grips: as Rotate's.
                Some(EditOp::Rotate { centre, .. }) => Context {
                    start: Some(*centre),
                    no_lock: true,
                    ..Default::default()
                },
                Some(EditOp::Move {
                    from, verts, copy, ..
                }) => Context {
                    start: Some(*from),
                    // A copy leaves the original in place, so it can be snapped to.
                    exclude: if *copy {
                        Default::default()
                    } else {
                        verts.clone()
                    },
                    no_lock: false,
                    ..Default::default()
                },
                _ => Context::default(),
            },
            TAPE => Context {
                start: match &self.edit {
                    Some(EditOp::Tape { start, .. }) => Some(*start),
                    _ => None,
                },
                ..Default::default()
            },
            ROTATE | PROTRACTOR => match &self.edit {
                Some(EditOp::Rotate { centre, .. } | EditOp::Protractor { centre, .. }) => {
                    Context {
                        start: Some(*centre),
                        no_lock: true,
                        ..Default::default()
                    }
                }
                _ => Context {
                    no_lock: true,
                    ..Default::default()
                },
            },
            _ => Context::default(),
        }
    }

    /// Infer again at the cursor (after the model, lock or woken points
    /// changed), and update the tool's preview.
    fn refresh(&mut self) {
        if let Some(s) = self.cursor
            && self.drag.is_none()
        {
            self.update_hover(s);
        }
    }

    fn update_hover(&mut self, s: DVec2) {
        let view = self.view();
        if self.wants_inference() {
            let t0 = self.measure.map(|f| f());
            let ctx = self.context();
            let mut i = infer::infer(
                &self.scene,
                &view,
                s,
                &ctx,
                self.lock,
                &self.mem,
                &self.settings,
            );
            if self.mem.observe(&i, self.time, &self.settings) {
                i = infer::infer(
                    &self.scene,
                    &view,
                    s,
                    &ctx,
                    self.lock,
                    &self.mem,
                    &self.settings,
                );
                self.mem.prev = i.key;
            }
            if let (Some(f), Some(t0)) = (self.measure, t0) {
                self.timings.infer_ms = (f() - t0) * 1e3;
            }
            self.snap_to_grid(&mut i, s, &view);
            // A rectangle rounds its sides, not its diagonal (below).
            let rect_step = if self.rect.is_some() {
                self.step_at(&view, i.point).filter(|_| steps::freehand(&i))
            } else {
                // A curve's control points round in their plane, as a
                // first point does: their lengths from each other mean
                // nothing.
                let start = ctx.start.filter(|_| self.tool != CURVE);
                // Angles and ratios keep their own steps.
                if !matches!(self.tool.as_str(), ROTATE | SCALE | PROTRACTOR) {
                    self.round_freehand(&mut i, &view, start);
                }
                None
            };
            if let Some(r) = &mut self.rect {
                // A snapped point is used where it is: off the first plane,
                // the rectangle stands up toward it; back on it otherwise.
                // A locked axis keeps its plane.
                if !matches!(self.lock, Lock::Axis(_)) {
                    let n = stand_up(r.start, r.base, &i, self.scene.tol.dist).unwrap_or(r.base);
                    if n != r.normal {
                        r.normal = n;
                        (r.u, r.v) = rect_basis(n);
                    }
                }
                let q = rect_point(&self.scene, &view, s, &i, r.start, r.normal);
                let d = q - r.start;
                r.du = d.dot(r.u);
                r.dv = d.dot(r.v);
                if let Some(step) = rect_step {
                    r.du = crate::units::round_to(r.du, step);
                    r.dv = crate::units::round_to(r.dv, step);
                }
            }
            if self.inference.as_ref() != Some(&i) {
                self.inference = Some(i);
                self.overlay_dirty = true;
                self.dirty = true;
            }
            self.shape_hover(s, &view);
            self.rrect_hover(s, &view);
            self.axes_hover();
            self.section_hover(s, &view);
            self.mirror_hover(s, &view);
            self.prim_hover(s, &view);
            self.dim_hover();
            self.work_plane_hover();
            self.light_hover(s, &view);
            self.joint_hover(s, &view);
            self.text_hover(s, &view);
            self.arc_hover(s, &view);
            self.cage_hover();
            self.paste_hover(&view, s);
            if is_edit(&self.tool) {
                self.edit_hover(s, &view);
            }
        } else if is_edit(&self.tool) {
            self.edit_hover(s, &view);
        } else if self.tool == SELECT && self.boxing.is_none() {
            let t0 = self.measure.map(|f| f());
            let h = pick::pick(&self.scene, &view, s, self.settings.aperture);
            if let (Some(f), Some(t0)) = (self.measure, t0) {
                self.timings.pick_ms = (f() - t0) * 1e3;
            }
            if h.map(|p| p.hit) != self.hover.map(|p| p.hit) {
                self.highlight_dirty = true;
                self.dirty = true;
            }
            self.hover = h;
        }
        // After inference: a plane or dimension picked up in Select goes
        // level with what snaps.
        self.ann_hover(s, &view);
    }

    fn moved(&mut self, s: DVec2) {
        if self.wheel_handle_drag(s) || self.shell_select_drag(s) {
            self.cursor = Some(s);
            return;
        }
        self.wheel_handle_hover(s);
        let last = self.cursor.replace(s);
        if last != Some(s) {
            self.line_typed = false;
        }
        // The New Loop label follows the cursor.
        let armed = (self.tool == PUSH && self.alt_loop)
            || (matches!(self.tool.as_str(), MOVE | ROTATE) && self.ctrl_copy);
        if armed && self.edit.is_none() {
            self.overlay_dirty = true;
            self.dirty = true;
        }
        self.nav_moved(s);
        if let (Some(drag), Some(last)) = (self.drag, last) {
            let d = s - last;
            let c = match drag {
                Drag::Orbit { pivot } => {
                    let d = d * self.nav.orbit_speed;
                    self.camera.orbit_drag(pivot, d.x, d.y)
                }
                Drag::Pan { grab } => self.camera.pan(&self.view(), grab, d),
                Drag::Zoom { toward } => self.camera.zoom_lens(
                    toward,
                    -d.y * ZOOM_PER_DRAG_PX * self.nav.zoom_speed,
                    self.lens,
                ),
                other => match self.camera_drag(other, s, d) {
                    Some(c) => c,
                    None => return,
                },
            };
            self.camera = c;
            self.dirty = true;
            return;
        }
        if self.freehand_drag(s) {
            return;
        }
        if let Some(b) = &mut self.boxing {
            b.now = s;
            self.overlay_dirty = true;
            self.dirty = true;
            return;
        }
        self.update_hover(s);
    }

    fn press(&mut self, button: Button, s: DVec2, shift: bool, ctrl: bool, resp: &mut Response) {
        self.cursor = Some(s);
        if self.notice.take().is_some() {
            self.overlay_dirty = true;
        }
        if button == Button::Left && self.wheel_handle_press(s) {
            return;
        }
        if button == Button::Left && !shift && !ctrl && self.light_press(s) {
            return;
        }
        // A live shell's handles work with Select too (owner, 2026-12-03).
        if button == Button::Left && !shift && !ctrl && self.shell_select_press(s) {
            return;
        }
        match button {
            Button::Left if self.pasting() => {
                self.update_hover(s);
                self.paste_press();
            }
            Button::Middle | Button::Right if self.nav_press(button, s, shift, ctrl) => {}
            Button::Middle => {}
            Button::Left if is_nav(&self.tool) => {
                self.settle();
                if let Some(d) = self.camera_press(s) {
                    self.drag = Some(d);
                    return;
                }
                let view = self.view();
                let q = self.surface(&view, s);
                self.drag = Some(match self.tool.as_str() {
                    ORBIT if !shift => Drag::Orbit { pivot: q },
                    ZOOM => Drag::Zoom { toward: q },
                    _ => Drag::Pan { grab: q },
                });
            }
            Button::Left if self.cage_takes() => self.cage_press(s, shift, ctrl),
            Button::Left => match self.tool.as_str() {
                SELECT => self.select_press(s, shift, ctrl),
                LINE => self.line_press(s),
                RECT => self.rect_press(s),
                CIRCLE | POLYGON => {
                    let n = self.clicks.press(self.time, s);
                    self.shape_press(s, n);
                }
                t if arcs::is_arc(t) => {
                    let n = self.clicks.press(self.time, s);
                    self.arc_press(s, n);
                }
                CURVE => {
                    let n = self.clicks.press(self.time, s);
                    self.curve_press(s, n);
                }
                RRECT => self.rrect_press(s),
                AXES_TOOL => self.axes_press(s),
                SECTION_TOOL => self.section_press(s),
                MIRROR_TOOL => self.mirror_press(s),
                PRIM_TOOL => self.prim_press(s),
                CPLANE_TOOL => self.work_plane_press(s, shift),
                t if light_tool(t) => self.light_tool_press(s),
                DIM_TOOL => self.dim_press(s),
                t if joints::is_joint_tool(t) => self.joint_press(s),
                TEXT_TOOL => self.text_press(s),
                FREEHAND => self.freehand_press(s, shift),
                t if is_edit(t) => {
                    let n = self.clicks.press(self.time, s);
                    self.update_hover(s);
                    self.edit_press(s, n, shift, ctrl);
                    self.refresh();
                }
                _ => {}
            },
            Button::Right => self.right_click(s, resp),
        }
    }

    /// A right-click: what is under it, and the menu.
    fn right_click(&mut self, s: DVec2, resp: &mut Response) {
        let on_model = pick::pick(&self.scene, &self.view(), s, self.settings.aperture).is_some();
        self.ann_right_click(s, on_model);
        if self.tool == SELECT
            && let Some(h) = pick::pick(&self.scene, &self.view(), s, self.settings.aperture)
        {
            let has = match h.hit {
                Hit::Vertex(v) => self.selection.vertices.contains(&v),
                Hit::Edge(e) => self.selection.edges.contains(&e),
                Hit::Face(f) => self.selection.faces.contains(&f),
            };
            match self.owner(h.hit) {
                Some(Owner::Child(g)) => {
                    if !self.groups.contains(&g) {
                        self.set_selection(Selection::default());
                        self.set_groups([g].into());
                    }
                }
                Some(Owner::Outside) => {}
                None if !has => {
                    self.set_groups(BTreeSet::new());
                    let named = self
                        .feature_click(h.hit)
                        .unwrap_or_else(|| click_select(self.work_model(), Some(h.hit), 1));
                    self.set_selection(named);
                }
                None => {}
            }
        }
        resp.context_menu = Some(s);
    }

    fn release(&mut self, button: Button) {
        if button == Button::Left
            && (self.wheel_handle_release()
                || self.light_release()
                || self.freehand_release()
                || self.shell_select_release())
        {
            return;
        }
        match button {
            Button::Left if self.boxing.is_some() && self.cage_active() => {
                let b = self.boxing.take().expect("box");
                self.cage_box(b.down, b.now, b.shift, b.ctrl);
            }
            Button::Left if self.boxing.is_some() => {
                let b = self.boxing.take().expect("box");
                let pre = self.saved.pop().unwrap_or_default();
                let _ = b.pre;
                let dragged = (b.now - b.down).abs().max_element() >= BOX_MIN;
                // A click on empty space leaves the open group, but first
                // only clears what was selected (owner, 2026-12-03: one
                // click too many left every group at once).
                let had = pre != Selection::default() || !b.groups.is_empty();
                if !dragged && b.empty && !b.shift && !b.ctrl && !had {
                    self.close_group();
                }
                if dragged {
                    let crossing = b.now.x < b.down.x;
                    let (lo, hi) = (b.down.min(b.now), b.down.max(b.now));
                    let mut hits = box_select(&self.scene, &self.view(), lo, hi, crossing);
                    let groups = self.box_groups(&mut hits, crossing, &b);
                    self.set_groups(groups);
                    let mut sel = if b.shift || b.ctrl {
                        pre
                    } else {
                        Selection::default()
                    };
                    for e in hits.edges {
                        if b.shift && sel.edges.contains(&e) {
                            sel.edges.remove(&e);
                        } else {
                            sel.edges.insert(e);
                        }
                    }
                    for v in hits.vertices {
                        if b.shift && sel.vertices.contains(&v) {
                            sel.vertices.remove(&v);
                        } else {
                            sel.vertices.insert(v);
                        }
                    }
                    for f in hits.faces {
                        if b.shift && sel.faces.contains(&f) {
                            sel.faces.remove(&f);
                        } else {
                            sel.faces.insert(f);
                        }
                    }
                    self.set_selection(sel);
                }
                self.overlay_dirty = true;
                self.dirty = true;
            }
            Button::Left if self.tool == PRIM_TOOL => self.prim_release(),
            Button::Left if is_edit(&self.tool) && self.drag.is_none() => {
                if let Some(c) = self.cursor {
                    self.edit_release(c);
                }
                self.refresh();
            }
            Button::Left if matches!(self.drag, Some(Drag::Window)) => {
                self.drag = None;
                self.window_release();
            }
            _ => self.drag = None,
        }
    }

    fn select_press(&mut self, s: DVec2, shift: bool, ctrl: bool) {
        // A plane or dimension picked up with Alt + click is set down by
        // the next click; Alt + click picks them (nothing else does).
        if self.ann_moving() {
            self.ann_set(s);
            return;
        }
        // Alt + click picks a plane or dimension; with none there, it picks
        // the plain face (not the feature that made it).
        if self.press_alt
            && (self.ann_picked().is_some() || self.ann_pick(s, &self.view()).is_some())
        {
            self.ann_press(s);
            return;
        }
        let plain = self.press_alt;
        self.ann_clear();
        let n = self.clicks.press(self.time, s);
        let hit = pick::pick(&self.scene, &self.view(), s, self.settings.aperture).map(|p| p.hit);
        let groups_before = self.groups.clone();
        // A group is picked whole; a double-click opens it. Geometry
        // outside the open group closes it (PLAN 1.2).
        match hit.and_then(|h| self.owner(h)) {
            Some(Owner::Outside) => {
                // As a click on empty space: what is selected is cleared
                // first, and the next click leaves the group.
                if self.selection != Selection::default() || !groups_before.is_empty() {
                    self.set_selection(Selection::default());
                    self.set_groups(BTreeSet::new());
                } else {
                    self.close_group();
                }
                return;
            }
            Some(Owner::Child(g)) => {
                if n >= 2 && !shift && !ctrl {
                    self.open_group(g);
                    return;
                }
                let mut gs = if shift || ctrl {
                    groups_before.clone()
                } else {
                    BTreeSet::new()
                };
                if shift && gs.contains(&g) {
                    gs.remove(&g);
                } else {
                    gs.insert(g);
                }
                if !shift && !ctrl {
                    self.set_selection(Selection::default());
                }
                self.set_groups(gs);
                if n == 1 {
                    self.saved.push(self.selection.clone());
                    self.boxing = Some(BoxOp {
                        down: s,
                        now: s,
                        pre: self.saved.len(),
                        shift,
                        ctrl,
                        empty: false,
                        groups: groups_before,
                    });
                }
                return;
            }
            None => {}
        }
        if !shift && !ctrl {
            self.set_groups(BTreeSet::new());
        }
        let pre = self.selection.clone();
        if n == 1 {
            self.series_pre = pre.clone();
        }
        // What this click names: the item, a face and its edges (double),
        // or everything connected (triple).
        // A face a live feature made picks the feature (Alt picks the face).
        let feature = match hit {
            Some(Hit::Face(f)) if n == 1 && !plain => self.feature_of_face(f),
            _ => None,
        }
        .and_then(|i| self.feature_faces().get(i).cloned());
        let named = match (&feature, hit) {
            (Some(faces), _) => Selection {
                faces: faces.clone(),
                ..Selection::default()
            },
            (None, Some(h)) => click_select(self.work_model(), Some(h), n.min(3)),
            (None, None) => Selection::default(),
        };
        // With Shift or Ctrl, a double or triple click works from the
        // selection as it was before the series started, so other
        // selections are kept. Shift takes the named things out if the
        // clicked item was already selected, and adds them otherwise.
        let base = &self.series_pre;
        let sel = if shift || ctrl {
            let was = match &feature {
                Some(faces) => faces.is_subset(&base.faces),
                None => hit.is_some_and(|h| contains(base, h)),
            };
            let mut out = base.clone();
            if shift && was {
                remove_all(&mut out, &named);
            } else {
                add_all(&mut out, &named);
            }
            out
        } else {
            named
        };
        self.set_selection(sel);
        if n == 1 {
            self.saved.push(pre);
            self.boxing = Some(BoxOp {
                down: s,
                now: s,
                pre: self.saved.len(),
                shift,
                ctrl,
                empty: hit.is_none(),
                groups: groups_before,
            });
        }
    }

    fn line_press(&mut self, s: DVec2) {
        self.line_typed = false;
        self.update_hover(s);
        let Some(i) = self.inference.clone() else {
            return;
        };
        match self.line_start {
            None => {
                self.line_start = Some(i.point);
                self.lock = Lock::None;
                self.last_op = None;
                self.overlay_dirty = true;
            }
            Some(start) => {
                if i.point.distance(start) <= self.scene.tol.dist {
                    self.line_start = None;
                    self.overlay_dirty = true;
                    return;
                }
                self.commit_line(start, i.point);
            }
        }
        self.refresh();
    }

    fn commit_line(&mut self, start: DVec3, end: DVec3) {
        let faces = self.work_model().face_count();
        let made = self.run(Command::Segment { p: start, q: end });
        self.warn_below_precision(start.distance(end));
        self.typed.clear();
        self.lock = Lock::None;
        self.shift_locked = false;
        self.mem.clear();
        let len = start.distance(end);
        if made {
            self.last_op = Some(LastOp::Line {
                from: start,
                dir: (end - start) / len.max(f64::MIN_POSITIVE),
                len,
            });
        }
        // The line chains on from its end, unless it just closed a face.
        let end_at = prism_ops::vertex_at(self.work_model(), end)
            .map(|v| self.work_model().vertex(v))
            .unwrap_or(end);
        self.line_start = (self.work_model().face_count() <= faces).then_some(end_at);
        self.overlay_dirty = true;
    }

    fn rect_press(&mut self, s: DVec2) {
        self.update_hover(s);
        let Some(i) = self.inference.clone() else {
            return;
        };
        match self.rect {
            None => {
                let normal = self.plane_normal(&i);
                let (u, v) = rect_basis(normal);
                self.rect = Some(RectOp {
                    start: i.point,
                    base: normal,
                    normal,
                    u,
                    v,
                    du: 0.0,
                    dv: 0.0,
                });
                self.last_op = None;
                self.overlay_dirty = true;
            }
            Some(op) => {
                // A click that makes nothing keeps the first corner, as in
                // the other drawing tools.
                let tiny = self.scene.tol.dist.max(op.start.length() * 1e-12);
                if op.du.abs() > tiny && op.dv.abs() > tiny {
                    self.commit_rect(op);
                }
            }
        }
        self.refresh();
    }

    fn commit_rect(&mut self, op: RectOp) {
        self.rect = None;
        self.typed.clear();
        self.lock = Lock::None;
        self.overlay_dirty = true;
        let tiny = self.scene.tol.dist.max(op.start.length() * 1e-12);
        if op.du.abs() <= tiny || op.dv.abs() <= tiny {
            return;
        }
        if self.run(Command::Loop {
            points: op.corners().to_vec(),
        }) {
            self.rect_memory = Some((op.du.abs(), op.dv.abs()));
            self.last_op = Some(LastOp::Rect { op });
        }
        self.mem.clear();
    }

    /// The plane a rectangle starts on (feel test `rotNormal(`): the locked
    /// axis, the face under the cursor, the ground, else the view's main axis.
    fn plane_normal(&self, i: &Inference) -> DVec3 {
        if let Lock::Axis(a) = self.lock {
            return AXES[a as usize];
        }
        // A curved face has no plane: the ground or the view's.
        if let Some(n) = i
            .face
            .and_then(|f| self.scene.face(f))
            .and_then(|f| f.flat_normal())
        {
            return n;
        }
        if i.kind == Kind::OnPlane
            && let Some((_, p)) = self.doc.assembly().active_work_plane()
        {
            return p.normal;
        }
        if i.kind == Kind::OnGround {
            return DVec3::Z;
        }
        // A point on a guide or an edge: the face under the cursor, if the
        // point lies in its plane.
        if let Some(s) = self.cursor {
            let (o, d) = self.view().ray(s);
            if let Some(f) = self
                .scene
                .ray_face(o, d)
                .and_then(|(f, _)| self.scene.face(f))
                && let Some(n) = f.flat_normal()
                && (i.point - f.origin).dot(n).abs() <= self.scene.tol.dist * 10.0
            {
                return n;
            }
        }
        // The origin lies on the ground: draw there, as from the ground.
        if i.kind == Kind::Origin {
            return DVec3::Z;
        }
        let f = self.view().f;
        let a = (0..3)
            .max_by(|&i, &j| f[i].abs().total_cmp(&f[j].abs()))
            .unwrap_or(2);
        AXES[a]
    }

    // ---------- typing ----------

    fn enter(&mut self) {
        if self.surface_enter() {
            return;
        }
        if self.texpos_active() {
            // A typed move, turn or size; with nothing typed, keep it.
            let text = std::mem::take(&mut self.typed);
            self.overlay_dirty = true;
            if text.trim().is_empty() {
                self.texpos_commit();
            } else if !self.texpos_typed(&text) {
                self.texpos_notice = Some(NOT_A_PLACEMENT);
            }
            return;
        }
        let text = std::mem::take(&mut self.typed);
        self.overlay_dirty = true;
        if self.fov_enter(&text) {
            return;
        }
        if text.is_empty()
            && self.edit.is_none()
            && self.tool == SELECT
            && self.selection.is_empty()
            && self.groups.len() == 1
        {
            let g = *self.groups.iter().next().expect("one group");
            self.open_group(g);
            return;
        }
        if self.edit.is_some() {
            self.edit_enter(&text);
            return;
        }
        if self.ann_enter(&text) {
            return;
        }
        if self.rrect_enter(&text)
            || self.shape_enter(&text)
            || self.arc_enter(&text)
            || self.round_enter(&text)
            || self.deform_enter(&text)
            || self.shell_enter(&text)
            || (text.is_empty() && self.loft_enter())
            || self.curve_enter()
            || self.cage_enter(&text)
        {
            return;
        }
        let nf = self.number;
        // A typed point: `[x,y,z]` where the line goes, `<dx,dy,dz>` how far.
        if self.tool == LINE
            && let Some((p, relative)) = nf.point(&text)
        {
            let p = DVec3::from_array(p);
            match self.line_start {
                Some(start) => {
                    let end = if relative { start + p } else { p };
                    if end.distance(start) > self.scene.tol.dist {
                        self.commit_line(start, end);
                        self.line_typed = true;
                    }
                }
                // The first point: where it is (relative means nothing yet).
                None if !relative => {
                    self.line_typed = false;
                    self.line_start = Some(p);
                    self.last_op = None;
                    self.overlay_dirty = true;
                }
                None => {}
            }
            self.refresh();
            return;
        }
        if self.axes_enter(&text) || self.tape_resize_enter(&text) {
            return;
        }
        if !text.is_empty() && self.edit_retype(&text) {
            return;
        }
        if let (Some(start), LINE) = (self.line_start, self.tool.as_str()) {
            let Some(v) = nf.length(&text) else { return };
            // Typed again before the mouse moves: the segment just typed
            // changes, as in SketchUp (Drawing & Edit Polish part 2).
            if self.line_typed
                && let Some(LastOp::Line { from, dir, .. }) = self.last_op.clone()
            {
                if self.doc.undo() {
                    self.model_changed();
                }
                self.commit_line(from, from + dir * v);
                self.line_typed = true;
                self.refresh();
                return;
            }
            let mut dir = self
                .inference
                .as_ref()
                .map(|i| i.point - start)
                .unwrap_or(DVec3::X)
                .normalize_or_zero();
            if let Lock::Axis(a) = self.lock {
                let ax = AXES[a as usize];
                dir = if dir.dot(ax) < 0.0 { -ax } else { ax };
            }
            if dir == DVec3::ZERO {
                dir = DVec3::X;
            }
            self.commit_line(start, start + dir * v);
            self.line_typed = true;
            self.refresh();
            return;
        }
        if let Some(mut op) = self.rect {
            let size = if text.is_empty() {
                self.rect_memory.map(|(w, h)| (w, Some(h)))
            } else {
                nf.lengths(&text)
            };
            let Some((w, h)) = size else { return };
            let h = h.unwrap_or(w);
            op.du = if op.du < 0.0 { -w.abs() } else { w.abs() };
            op.dv = if op.dv < 0.0 { -h.abs() } else { h.abs() };
            self.commit_rect(op);
            self.refresh();
            return;
        }
        // Change the last operation.
        match (self.last_op.clone(), self.typing_tool()) {
            (Some(LastOp::Line { from, dir, .. }), true) => {
                let Some(v) = nf.length(&text) else { return };
                if self.doc.undo() {
                    self.model_changed();
                }
                let end = from + dir * v;
                self.run(Command::Segment { p: from, q: end });
                self.warn_below_precision(v.abs());
                self.last_op = Some(LastOp::Line {
                    from,
                    dir,
                    len: v.abs(),
                });
            }
            (Some(LastOp::Rect { mut op }), true) => {
                let Some((w, h)) = nf.lengths(&text) else {
                    return;
                };
                let h = h.unwrap_or(w);
                if self.doc.undo() {
                    self.model_changed();
                }
                op.du = op.du.signum() * w.abs();
                op.dv = op.dv.signum() * h.abs();
                self.run(Command::Loop {
                    points: op.corners().to_vec(),
                });
                self.rect_memory = Some((w.abs(), h.abs()));
                self.last_op = Some(LastOp::Rect { op });
            }
            _ => {}
        }
        self.refresh();
    }

    // ---------- feedback ----------

    /// What the tools want drawn over the model.
    pub fn overlay(&self) -> Overlay {
        let mut o = Overlay::default();
        self.group_boxes(&mut o);
        self.health_marks(&mut o);
        self.combs_overlay(&mut o);
        self.effects_overlay(&mut o);
        let fb = &self.style.feedback;
        let view = self.view();
        if let Some(b) = &self.boxing
            && (b.now - b.down).abs().max_element() >= BOX_MIN
        {
            let crossing = b.now.x < b.down.x;
            o.screen_box = Some(ScreenBox {
                min: b.down.min(b.now),
                max: b.down.max(b.now),
                crossing,
            });
            o.box_label = Some(format!(
                "{}{}",
                if crossing { "Crossing" } else { "Window" },
                if b.shift {
                    "  toggle"
                } else if b.ctrl {
                    "  add"
                } else {
                    ""
                }
            ));
        }
        self.guides_overlay(&mut o);
        if is_edit(&self.tool) {
            self.edit_overlay(&mut o);
        }
        self.paste_overlay(&mut o);
        self.glue_overlay(&mut o);
        self.deform_overlay(&mut o);
        self.wheel_overlay(&mut o);
        self.smart_overlay(&mut o);
        self.round_overlay(&mut o);
        self.cutter_overlay(&mut o);
        self.loft_overlay(&mut o);
        self.surface_overlay(&mut o);
        self.shell_overlay(&mut o);
        self.window_overlay(&mut o);
        // Section planes and dimensions stay drawn whatever the tool.
        self.section_overlay(&mut o);
        self.mirror_overlay(&mut o);
        self.work_plane_overlay(&mut o);
        self.light_overlay(&mut o);
        self.dim_overlay(&mut o);
        self.joints_overlay(&mut o);
        self.text_overlay(&mut o);
        self.smooth_cage_overlay(&mut o);
        if !self.wants_inference() {
            return o;
        }
        // Woken points and edges.
        for w in &self.mem.woken {
            o.marks.push(Mark {
                at: w.point,
                shape: Shape::DiamondOutline,
                color: if w.edge_dir.is_some() {
                    fb.parallel
                } else {
                    fb.woken
                },
                size: fb.woken_size,
            });
        }
        // The centre of an arc that is hovered or woken, to be snapped to.
        let arcs = self.mem.woken.iter().map(|w| w.key).chain(
            self.inference
                .as_ref()
                .filter(|i| matches!(i.kind, Kind::OnArc | Kind::Midpoint | Kind::Quadrant))
                .and_then(|i| i.key),
        );
        for k in arcs {
            if let prism_infer::Key::Edge(e) | prism_infer::Key::Mid(e) = k
                && let Some(prism_geom::Curve::Arc { centre, .. }) =
                    self.scene.edge(e).map(|e| e.curve.clone())
            {
                o.marks.push(Mark {
                    at: centre,
                    shape: Shape::Cross,
                    color: fb.woken,
                    size: fb.woken_size,
                });
            }
        }
        let Some(i) = &self.inference else {
            return o;
        };
        let axis_color = |a: u8| self.style.axes[a as usize];
        let px = |p: DVec3| view.to_screen(p).map_or(0.0, |(_, d)| view.units_per_px(d));
        // Guides the snap sits on, a little past the snap.
        for g in &i.guides {
            let r = i.point - g.origin;
            let along = r.dot(g.dir);
            let past = px(i.point) * 20.0;
            let end = g.origin + g.dir * (along + if along >= 0.0 { past } else { -past });
            o.lines.push(Line {
                a: g.origin,
                b: end,
                color: match g.source {
                    infer::GuideSource::Stored(_) => fb.guide,
                    infer::GuideSource::Crossing(..) => fb.guide_cross,
                    infer::GuideSource::Tangent(..) => fb.tangent,
                    _ => g.axis.map_or(fb.parallel, axis_color),
                },
                width: fb.guide_width,
                dash: fb.guide_dash,
            });
        }
        // The rubber band.
        if let Some(start) = self.line_start {
            let color = i.axis.map_or(fb.rubber_band, axis_color);
            o.lines.push(Line {
                a: start,
                b: i.point,
                color,
                width: fb.rubber_band_width,
                dash: [0.0, 0.0],
            });
            o.labels.push(Label {
                at: start.lerp(i.point, 0.5),
                offset: [10.0, -14.0],
                text: self.number.show(start.distance(i.point)),
                color: fb.pill,
            });
        }
        // The rectangle preview.
        if let Some(r) = &self.rect {
            let c = r.corners();
            o.tris.push(Tri {
                p: [c[0], c[1], c[2]],
                color: fb.preview_fill,
            });
            o.tris.push(Tri {
                p: [c[0], c[2], c[3]],
                color: fb.preview_fill,
            });
            for k in 0..4 {
                o.lines.push(Line {
                    a: c[k],
                    b: c[(k + 1) % 4],
                    color: fb.rubber_band,
                    width: fb.rubber_band_width,
                    dash: [0.0, 0.0],
                });
            }
            o.labels.push(Label {
                at: c[0].lerp(c[2], 0.5),
                offset: [-40.0, 0.0],
                text: format!(
                    "{} × {}",
                    self.number.show(r.du.abs()).trim_end_matches(" m"),
                    self.number.show(r.dv.abs())
                ),
                color: fb.pill,
            });
        }
        self.shape_overlay(&mut o);
        self.arc_overlay(&mut o);
        self.curve_overlay(&mut o);
        self.rrect_overlay(&mut o);
        self.axes_overlay(&mut o);
        self.joint_overlay(&mut o);
        self.freehand_overlay(&mut o);
        self.cage_overlay(&mut o);
        // The snap: its target, glyph and label.
        let glyph_color = match i.kind {
            Kind::Endpoint => fb.endpoint,
            Kind::Midpoint | Kind::Quadrant => fb.midpoint,
            Kind::Centre => fb.endpoint,
            Kind::OnEdge | Kind::OnArc => fb.on_edge,
            Kind::OnFace | Kind::OnPlane => fb.on_face,
            Kind::OnGround => fb.on_ground,
            Kind::Intersection => fb.intersection,
            Kind::GuideCross => fb.guide_cross,
            Kind::Guide => fb.intersection,
            Kind::Tangent => fb.tangent,
            Kind::GuidePoint | Kind::Origin => fb.endpoint,
            Kind::Free => fb.free,
        };
        let color = i.axis.map_or(glyph_color, axis_color);
        if let Some(e) = i.edge.and_then(|e| self.scene.edge(e))
            && matches!(
                i.kind,
                Kind::OnEdge | Kind::OnArc | Kind::Midpoint | Kind::Quadrant
            )
        {
            for (a, b) in e.segments() {
                o.lines.push(Line {
                    a,
                    b,
                    color: color.with_alpha(alpha(fb.target_glow_alpha)),
                    width: fb.target_glow_width,
                    dash: [0.0, 0.0],
                });
                o.lines.push(Line {
                    a,
                    b,
                    color,
                    width: fb.target_width,
                    dash: [0.0, 0.0],
                });
            }
        }
        if i.vertex.is_some() {
            o.marks.push(Mark {
                at: i.point,
                shape: Shape::Ring,
                color,
                size: fb.target_ring,
            });
        }
        let shape = match i.kind {
            Kind::Endpoint | Kind::Free | Kind::Guide | Kind::Tangent => Shape::Circle,
            Kind::Midpoint | Kind::Quadrant => Shape::Triangle,
            Kind::Centre | Kind::Origin => Shape::Ring,
            Kind::OnEdge | Kind::OnArc => Shape::Square,
            Kind::OnFace | Kind::OnPlane | Kind::OnGround => Shape::Diamond,
            Kind::Intersection | Kind::GuideCross | Kind::GuidePoint => Shape::Cross,
        };
        o.marks.push(Mark {
            at: i.point,
            shape,
            color,
            size: fb.glyph_size,
        });
        if i.kind != Kind::Free {
            let pill = if color == fb.intersection {
                fb.pill
            } else {
                color
            };
            o.labels.push(Label {
                at: i.point,
                offset: [14.0, 20.0],
                text: i.label.clone(),
                color: pill,
            });
        }
        o
    }

    /// Colour for the lock chip (the locked axis's colour).
    pub fn lock_color(&self) -> Option<Rgba> {
        match self.lock {
            Lock::Axis(a) => Some(self.style.axes[a as usize]),
            Lock::None => None,
        }
    }
}

fn contains(s: &Selection, h: Hit) -> bool {
    match h {
        Hit::Vertex(v) => s.vertices.contains(&v),
        Hit::Edge(e) => s.edges.contains(&e),
        Hit::Face(f) => s.faces.contains(&f),
    }
}

fn add_all(s: &mut Selection, o: &Selection) {
    s.vertices.extend(o.vertices.iter().copied());
    s.edges.extend(o.edges.iter().copied());
    s.faces.extend(o.faces.iter().copied());
}

fn remove_all(s: &mut Selection, o: &Selection) {
    s.vertices.retain(|v| !o.vertices.contains(v));
    s.edges.retain(|e| !o.edges.contains(e));
    s.faces.retain(|f| !o.faces.contains(f));
}

/// The plane a two-corner shape stands on when its far corner snaps to a
/// point off its first plane `base`: through the start, holding the
/// first plane's normal and the point (one side square to the first
/// plane). None on the plane, for a point not snapped, or one straight
/// along the normal (no plane holds a rectangle there).
fn stand_up(start: DVec3, base: DVec3, i: &Inference, tol: f64) -> Option<DVec3> {
    if matches!(
        i.kind,
        Kind::OnFace | Kind::OnPlane | Kind::OnGround | Kind::Free
    ) {
        return None;
    }
    let d = i.point - start;
    if d.dot(base).abs() <= tol {
        return None;
    }
    let across = d - base * d.dot(base);
    (across.length() > tol).then(|| base.cross(across).normalize())
}

/// Two directions on a rectangle's plane, along the world axes where they
/// can be (feel test `rectBasis(`).
pub fn rect_basis(n: DVec3) -> (DVec3, DVec3) {
    if n.z.abs() > 0.99 {
        return (DVec3::X, DVec3::Y);
    }
    if n.x.abs() > 0.99 {
        return (DVec3::Y, DVec3::Z);
    }
    if n.y.abs() > 0.99 {
        return (DVec3::X, DVec3::Z);
    }
    let u = n.cross(DVec3::Z).normalize();
    (u, n.cross(u))
}

/// Where the rectangle's far corner goes: a snapped point projected onto
/// its plane, otherwise the cursor's ray meeting the plane.
/// [`rect_point`] for tools drawn on a plane through `start` with normal
/// `n`, ignoring guides along the normal (on the plane each is one point).
fn plane_point(
    scene: &Scene,
    view: &View,
    s: DVec2,
    i: &Inference,
    start: DVec3,
    n: DVec3,
) -> DVec3 {
    let along_normal =
        i.kind == Kind::Guide && i.guides.first().is_some_and(|g| g.dir.dot(n).abs() > 0.99);
    if along_normal {
        let mut free = i.clone();
        free.kind = Kind::Free;
        return rect_point(scene, view, s, &free, start, n);
    }
    rect_point(scene, view, s, i, start, n)
}

fn rect_point(
    scene: &Scene,
    view: &View,
    s: DVec2,
    i: &Inference,
    start: DVec3,
    n: DVec3,
) -> DVec3 {
    let snapped = !matches!(
        i.kind,
        Kind::OnFace | Kind::OnPlane | Kind::OnGround | Kind::Free
    );
    if !snapped {
        let (o, d) = view.ray(s);
        let den = n.dot(d);
        if den.abs() > 1e-3 {
            let t = n.dot(start - o) / den;
            let reach = scene
                .bounds
                .map_or(1.0, |(lo, hi)| lo.distance(hi))
                .max(view.eye.distance(start))
                * 100.0;
            if t > 0.0 && t < reach {
                return o + d * t;
            }
        }
    }
    let p = i.point;
    p - n * (p - start).dot(n)
}
