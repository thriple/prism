//! What the tool hint panel (Help > Tool Hint Panel) says about each tool:
//! a line on what it does, and the steps to use it. The live hint for the
//! step in progress comes from [`crate::Session::hint`].

use crate::session::{self as s, TOOLS};

/// One tool's guide.
#[derive(Clone, Copy, Debug)]
pub struct Guide {
    /// What the tool does, in one line.
    pub what: &'static str,
    /// How to use it, step by step.
    pub steps: &'static [&'static str],
}

const fn g(what: &'static str, steps: &'static [&'static str]) -> Guide {
    Guide { what, steps }
}

/// The guide for a tool the session runs.
pub fn guide(tool: &str) -> Option<Guide> {
    Some(match tool {
        s::SELECT => g(
            "Pick points, edges, faces and groups to work on.",
            &[
                "Click to select; Shift toggles, Ctrl adds.",
                "Double-click a face for it and its edges; triple-click for everything connected.",
                "Drag left to right for a window box, right to left for a crossing box.",
                "Double-click a group to open it; Esc closes it.",
            ],
        ),
        s::LINE => g(
            "Draw edges. A closed loop on a plane becomes a face.",
            &[
                "Click a start point, then each next point.",
                "Arrows lock an axis; Shift holds the current inference.",
                "Type a length and press Enter.",
                "Esc stops the line.",
            ],
        ),
        s::FREEHAND => g(
            "Draw a smooth curve by hand.",
            &[
                "Press and drag over a face, the ground or a plane.",
                "Release to finish: the stroke is fitted to a smooth curve.",
                "End where you began to close it into a face.",
                "Hold Shift as you press to draw over anything in 3D, not on one plane.",
            ],
        ),
        s::RECT => g(
            "Draw a rectangle on a face or an axis plane.",
            &[
                "Click the first corner.",
                "Click the opposite corner, or type width,height and press Enter.",
                "Arrows pick the plane.",
            ],
        ),
        "solid.union" | "solid.isect" | "solid.split" => g(
            "Join solid groups (Union: two or more, keeping only the outside), keep what is in both (Intersect), or cut them into pieces (Split).",
            &[
                "Select two or more solid groups or components, then pick the command: it runs at once.",
                "Or pick it with nothing selected and click one solid, then the other.",
                "The result is a group; Undo brings the solids back.",
                "Solid > Validate and Heal says why a group is not a solid.",
            ],
        ),
        "solid.sub" | "solid.trim" => g(
            "Cut one solid with another.",
            &[
                "Click the cutter, then the solid to cut.",
                "Subtract removes the cutter; Trim keeps it.",
                "Esc starts over. Undo brings the solids back.",
            ],
        ),
        s::AXES_TOOL => g(
            "Set the axes of a group, a component, or the whole model: an origin and directions.",
            &[
                "In a group (double-click it, or right-click it and pick Change Axes) only that group's axes change.",
                "At the top level it sets the model's own axes: everything moves so they become the world's, and the view goes with it.",
                "Click the new origin.",
                "Click a point on the red axis, then a point that sets green.",
                "A group's contents stay where they are; its axes change for every copy of a component.",
                "Arrange > Axes > Reset Axes squares them again; Axes to Centre moves the origin to the middle.",
            ],
        ),
        s::TEXT_TOOL => g(
            "Set text down as geometry, in one of three fonts.",
            &[
                "Type the words in the Text window, pick Sans, Serif or Mono, and the capitals' height.",
                "Outline makes edges only, Face flat faces, Solid pulls them out by the depth.",
                "Click where it goes: on a face it lies on that face, reading upright; elsewhere on the ground.",
                "The text becomes a group named after it; Undo removes it. The ghost shows where it will land.",
            ],
        ),
        s::CPLANE_TOOL => g(
            "Set a plane to draw on, anywhere in space.",
            &[
                "Click where it goes: it lies square to the face under the cursor, or on the ground.",
                "The arrows lock it square to an axis; the click snaps like any drawing tool.",
                "Then every drawing tool draws on it, in front of the ground and what is behind it.",
                "Tools > Construction Plane stops using it or deletes it; View > Construction Planes hides them.",
            ],
        ),
        s::POINT_LIGHT | s::SPOT_LIGHT | s::AREA_LIGHT => g(
            "Add a lamp for the Render View.",
            &[
                "Click what it should light, then click where the lamp goes: straight off the face, or to a point it snaps to. Or type how far off and press Enter.",
                "Its light shows in Render > Render View, not in the viewport.",
                "In Select, drag the lamp, or the diamond it aims at. Delete removes it.",
                "Render > Lights sets its brightness, colour and size: a bigger lamp makes softer shadows.",
            ],
        ),
        s::DIM_TOOL => g(
            "Label a distance on the drawing.",
            &[
                "Click the first point, then the second: both snap like any other point.",
                "Click where the dimension line goes: it sits square to the measured line, towards that point.",
                "The label shows the length in the document's unit.",
                "Click a dimension's line to move it; Esc leaves it. Tools > Dimensions > Delete Dimension removes one; View > Dimensions hides them all.",
            ],
        ),
        s::MIRROR_TOOL => g(
            "Put a mirrored copy of a group, a component or loose faces across a plane.",
            &[
                "Select what to mirror first: groups, components, or faces and edges.",
                "Click a flat face anywhere in the model: the dashed square shows the plane, and the copy appears the other side of it.",
                "Hold Alt while you click to turn selected groups themselves over instead of copying them (loose faces are always copied).",
                "An arrow key locks the plane's direction: it then goes through the point you click, square to that axis.",
                "Arrange > Mirror Copy mirrors across the red, green or blue plane through the middle of the selection.",
            ],
        ),
        s::ARRAY_TOOL => g(
            "Make copies of what is selected in a row or round an axis.",
            &[
                "Select groups, components, faces or edges first.",
                "In the Array window pick Linear or Polar, type the count (the original counts) and the spacing or angle, and pick the axis.",
                "A ghost shows the result; Make Array does it in one undo step.",
                "Polar with 360 degrees spreads the copies round a full circle, about the middle of the selection.",
            ],
        ),
        s::TRIM_TOOL => g(
            "Take away a piece of a loose line or arc, or carry a line on to what is in its way.",
            &[
                "Click a piece of a loose line or arc (the piece between where it is crossed or joined) to trim it away.",
                "An edge that bounds a face is the Eraser's: Trim leaves faces alone.",
                "Hold Alt and click near a free end of a straight edge to extend it to the first edge or face in the way.",
            ],
        ),
        s::PROJECT_TOOL => g(
            "Drop lines straight onto a flat face, where they cut it.",
            &[
                "Select the lines (or arcs turned the same way as the face) first.",
                "Click a flat face: they are projected straight onto it along its normal.",
                "The new edges cut the face like drawn edges; lines square to the face have nothing to drop.",
            ],
        ),
        s::HOLE_TOOL => g(
            "Make a plain, counterbored or countersunk hole in a solid.",
            &[
                "Make the solid a group first, then pick the kind and type the sizes in the window (Through goes all the way).",
                "Click a flat face of the group: the hole goes in straight down from where you click (a snapped middle or circle centre is used).",
                "It is a live subtract: select the group and take the hole out or bake it in the Inspector.",
            ],
        ),
        s::DRAFT_TOOL => g(
            "Lean flat faces by an angle, as a mould or casting needs.",
            &[
                "Select the flat faces to lean (the walls).",
                "Set the angle in degrees in the window: positive makes the part narrower away from the neutral face, negative wider.",
                "Click the neutral face, the base the part comes out from: each selected face leans about where it meets it, and the corners follow.",
            ],
        ),
        s::DEFORM_TOOL => g(
            "Bend, twist or taper a group about its upright axis, live: change it again any time.",
            &[
                "Pick Bend, Twist or Taper in the window, then click the group.",
                "Drag the handle: at the top sideways to bend (towards red), round the axis to twist, in or out to taper. The group shows the result while you drag; let go to set it, Esc to keep it as it was.",
                "Or type the amount and press Enter: degrees for a bend or twist, a scale (0.5) or a percentage (50%) for a taper. Typing again changes the same deform.",
                "Faces that stop being flat are refit within the model's tolerance; the Inspector changes the amount and span later.",
            ],
        ),
        s::LAYFLAT_TOOL => g(
            "Put a part down on one of its faces, for printing or cutting.",
            &[
                "Click a flat face of a group or component.",
                "The part turns so that face lies on the ground, face down, staying where it is across the ground. One undo step.",
            ],
        ),
        s::UNFOLD_TOOL => g(
            "Open a part into a flat sheet with its folds, as a box opens into its net.",
            &[
                "Click the face of a group to unfold from: the others turn out about the straight edges they share with it.",
                "The sheet appears as a new group beside the part, on the ground, outside up; the shared edges are the folds, the outline is the cut. The part itself is left as it is.",
                "Cylinder and cone walls unroll exactly (a cylinder's to a rectangle, a cone's to a sector); faces joined only by a round edge, like a cylinder's ends, come out as pieces of their own beside it.",
                "If pieces would lie over each other, it says so: unfold from another face, or cut the part apart first. Spheres, tori and freeform faces do not lie flat and are refused.",
            ],
        ),
        s::PRIM_TOOL => g(
            "Set down a box, cylinder, cone, sphere, torus or capsule as a group that remembers its sizes.",
            &[
                "Pick the kind in the Primitives window, or from Draw > Primitives, and type its sizes.",
                "Click to set it down standing on that point, or press and drag: a box from corner to corner, the round ones from the middle out.",
                "Select the group and the Inspector shows its sizes; change one and it is made again in place.",
                "Edit its faces, or scale it, and it is just geometry from then on.",
            ],
        ),
        s::SECTION_TOOL => g(
            "Cut the model open with a plane, to look inside it.",
            &[
                "Click a flat face to place a plane on it; it faces you.",
                "Move the mouse to slide it along its normal, then click to set it.",
                "Click a plane's outline to pick it up again. Esc leaves it where it is.",
                "Tools > Section Plane flips it, turns its cutting on or off, or deletes it.",
                "View > Section Display and Section Planes show or hide the cut and the outlines. The model itself never changes.",
            ],
        ),
        s::RRECT => g(
            "Draw a rectangle at any angle, on any plane.",
            &[
                "Click the first corner, then the second: that is the first side.",
                "Click the width; snap to a point to tilt the rectangle up to it.",
                "Type a length, then a width or width,angle and press Enter.",
                "Arrows lock the first side's axis, then pick the width's plane.",
            ],
        ),
        s::CIRCLE => g(
            "Draw an exact circle.",
            &[
                "Click the centre, then a point on the radius.",
                "Type a radius and press Enter.",
                "Arrows pick the plane; double-click repeats the last size.",
            ],
        ),
        s::POLYGON => g(
            "Draw a regular polygon.",
            &[
                "Type the number of sides as 8s and press Enter.",
                "Click the centre, then a corner.",
                "Type a radius and press Enter.",
            ],
        ),
        s::ARC => g(
            "Draw an arc by its ends and its bulge.",
            &[
                "Click the start, then the end.",
                "Move to set the bulge and click; type a bulge or radius.",
            ],
        ),
        s::ARC2 => g(
            "Draw an arc from its centre.",
            &[
                "Click the centre, then the start.",
                "Click where it ends, or type an angle.",
            ],
        ),
        s::ARC3 => g(
            "Draw an arc through three points.",
            &["Click the start, a point on the arc, then the end."],
        ),
        s::ARC_CENTRE => g(
            "Draw an arc from its centre and two ends.",
            &["Click the centre, the start, then the end."],
        ),
        s::PIE => g(
            "Draw a pie slice: an arc closed to its centre.",
            &["Click the centre, the start, then the end."],
        ),
        s::CURVE => g(
            "Draw a NURBS curve from control points.",
            &[
                "Click each control point.",
                "Ctrl switches to a curve through the clicks.",
                "Double-click or Enter ends it; click the start to close it.",
            ],
        ),
        s::PUSH => g(
            "Push or pull a face into 3D.",
            &[
                "Click a face, move, then click; or type a distance.",
                "Alt pulls a new loop, leaving the old face.",
                "Double-click repeats the last distance.",
            ],
        ),
        s::MOVE => g(
            "Move the selection, or copy it.",
            &[
                "Click a point to move from, then where it goes.",
                "Tap Ctrl, before you click or while moving, to copy; type x3 or /3 after a copy for an array.",
                "Ctrl+D makes the next copy the same distance on, again and again.",
                "Arrows lock an axis; type a distance.",
                "A group or whole body lines up with its neighbours and snaps to equal gaps; Ctrl+U turns that off.",
            ],
        ),
        s::ROTATE => g(
            "Rotate the selection.",
            &[
                "Click the centre, then the start of the angle.",
                "Click the end, or type degrees; it snaps every 15 degrees.",
                "Tap Ctrl, before you click or while turning, to copy.",
                "Ctrl+D makes the next copy turned the same angle about the same centre.",
            ],
        ),
        s::SCALE => g(
            "Scale the selection by its grips.",
            &[
                "Drag a corner, edge or face grip.",
                "Type a factor; Alt scales about the centre.",
            ],
        ),
        s::ERASE => g(
            "Erase edges and guides.",
            &["Click or drag over what to erase. Faces meeting at it merge."],
        ),
        s::OFFSET => g(
            "Offset a face's edges inward or outward.",
            &["Click a face, move, then click; or type a distance."],
        ),
        s::TAPE => g(
            "Measure, and make guides.",
            &[
                "Click a start point, then the end.",
                "From an edge it makes a parallel guide. Ctrl measures only.",
            ],
        ),
        s::PROTRACTOR => g(
            "Make a guide at an angle.",
            &["Click the centre, then the base line, then the angle (or type it)."],
        ),
        s::FILLET => g(
            "Round or chamfer edges, with clean corners where they meet.",
            &[
                "Set the size in the Fillet window, or type it.",
                "Click an edge between two faces (a line in pieces is rounded whole).",
                "Double-click a face to round all its edges.",
                "Shift-click edges to gather them (or select them first), then Enter.",
            ],
        ),
        s::SHELL => g(
            "Give faces a thickness: a sheet becomes a slab, a closed body hollow.",
            &[
                "Click a face: its sheet or body is taken.",
                "Move out of the face to grow the wall outside, into it to make it inside, or type a thickness + Enter.",
                "Shift+click faces of a closed body to leave them open (a box becomes a tray).",
                "Click or Enter makes it. Esc steps back.",
                "Select the shell afterwards: a diamond on each open edge shows how its wall ends. Click it to switch Square and Flush; drag it on a straight edge to tilt the cut, snapping to nearby planes.",
            ],
        ),
        s::LOFT => g(
            "Fill a ring of sides, or loft through separate ones.",
            &[
                "Click an edge: the side runs on through gentle turns (Shift adds or removes one edge).",
                "Enter or Next Side finishes a side; pick the next.",
                "Sides that close a ring fill it; sides apart are lofted through, in order.",
                "Enter or Loft makes it. Esc steps back one side.",
            ],
        ),
        s::FOLLOW => g(
            "Sweep a face along a path.",
            &[
                "Select the path's edges, then click the face.",
                "Alt follows the selected face's own edge.",
            ],
        ),
        s::PAINT => g(
            "Paint faces with the chosen material.",
            &[
                "Pick a material in the Materials window, then click faces.",
                "Alt samples the material under the cursor.",
            ],
        ),
        s::TEXTURE => g(
            "Place a face's texture.",
            &["Drag the pins to move, turn and stretch it; Enter keeps it, Esc puts it back."],
        ),
        s::ORBIT => g(
            "Turn the view around the model.",
            &["Drag to orbit; Shift pans. Esc returns to your tool."],
        ),
        s::PAN => g(
            "Slide the view.",
            &["Drag to pan. Esc returns to your tool."],
        ),
        s::ZOOM => g(
            "Zoom the view.",
            &[
                "Drag up to zoom in, down to zoom out.",
                "Type a field of view in degrees and press Enter.",
            ],
        ),
        s::WINDOW => g(
            "Zoom to a box.",
            &["Drag a box around what to see. A click zooms in."],
        ),
        s::WALK => g(
            "Walk through the model.",
            &["Drag up and down to walk, left and right to turn."],
        ),
        s::LOOK => g(
            "Look around from where you stand.",
            &["Drag to turn your head."],
        ),
        s::HINGE_TOOL => g(
            "Join two parts so one turns about an axis through the other.",
            &[
                "Click the first part, then the second.",
                "Click an edge, a hole or cylinder's axis, or a face to set the axis.",
                "Drag a handle on the gizmo to limit how far it turns either way; drag it back to clear that limit. A click on its centre pin stops it at its current pose.",
                "Esc at any point starts over. Undo removes the joint.",
            ],
        ),
        s::SLIDE_TOOL => g(
            "Join two parts so one slides along an axis through the other.",
            &[
                "Click the first part, then the second.",
                "Click an edge, a hole or cylinder's axis, or a face to set the axis.",
                "Drag a handle on the gizmo to limit how far it slides either way; drag it back to clear that limit. A click on its centre pin stops it at its current pose.",
                "Esc at any point starts over. Undo removes the joint.",
            ],
        ),
        s::BALL_TOOL => g(
            "Join two parts so one turns any way about a point.",
            &[
                "Click the first part, then the second.",
                "Click a sphere, a hole's rim or a point to set the centre.",
                "Drag the handle on the gizmo's ring to limit how far it tilts; drag it back to clear the limit. Rotate on either part turns it about the centre.",
                "Esc at any point starts over. Undo removes the joint.",
            ],
        ),
        s::FIXED_TOOL => g(
            "Lock two parts together, each kept its own part.",
            &[
                "Click the first part, then the second.",
                "Moving, rotating or scaling either one moves the other with it.",
                "Esc starts over. Undo removes the joint.",
            ],
        ),
        _ => return None,
    })
}

/// Every tool the session runs has a guide.
pub fn missing() -> Vec<&'static str> {
    TOOLS.into_iter().filter(|t| guide(t).is_none()).collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_tool_has_a_guide() {
        assert_eq!(super::missing(), Vec::<&str>::new());
    }
}
