# Brief 51: Shapes & Placement (plan 2026-11-21)

The chunk is large, so it goes in parts, each one tool or small group of tools that works on its own. The owner chooses the order (this is a proposal, built in this order unless told otherwise). Everything reuses what exists: groups and components with their own axes, `CopyInstances` (copies, each one step further than the last), `Place`, the Inspector's modifier stack for the live parts.

| Part | What | Size |
|---|---|---|
| **1** | **Mirror**: the Mirror tool (click a face: a mirrored copy of the selected groups across its plane; Alt turns them over instead) and Edit > Mirror Copy across the red, green or blue plane through the selection. *Built 2026-11-21.* | S |
| 2 | **Array**: the Array tool with its window: linear (count, spacing, red/green/blue direction) and polar (count, angle, axis), for groups, components and loose faces and edges, with a ghost. *Built 2026-11-21.* Along a path, and live in the Inspector (one live Array feature per group, count and spacing editable after the fact), come later | M |
| 3 | **Align and Distribute**, **Center / Align**, **Drop to Face** (rest on whatever is below) for selected groups, working on their boxes. *Built 2026-11-22.* | M |
| 4 | **Primitives**: Box, Cylinder, Cone, Sphere, Torus, Capsule from a drag with typed values, each in a group that remembers its parameters (Inspector fields) until edited in a way that breaks them. *Built 2026-11-22* (click or drag; the window holds the sizes; on a face and a typed size after the drag come later) | M |
| 5 | **Trim / Extend** curves and edges to where they meet; **Project Curves** onto a face. *Built 2026-11-22* (straight edges; see below) | M |
| 6 | **Hole** (a counterbore or countersink at a picked point, live) and **Draft Angle** on faces. *Built 2026-11-22* | M |
| 7 | **Bend / Twist / Taper** (a deform of a group about an axis, live while its handle is dragged) | L |
| 8 | **Unfold and Lay Flat**: a face down on the ground; a developable surface or a box flattened to a sheet with fold lines | L |
| later | **Live symmetry mode**: edits to one half mirrored to the other as you model | L |

## Part 1: Mirror (built)

- **Command:** `Change::Mirror { origin, normal }`: a reflection in a plane, usable in `Place` (turn the groups over in place) and `CopyInstances` (a copy across the plane; the command is named "Mirror Copy"). Applied an even number of times it is no change. A group's own coordinates are handled (`change_to_local` moves the normal by the inverse transpose). Mirror images keep their faces facing out (as Flip Along already does).
- **Tool** (`tool.mirror`, `session/mirror.rs`): select groups or components first (a note says so otherwise). Hover a flat face anywhere in the model: a dashed square shows the plane. Click: a mirrored copy appears across it, one undo step; Alt+click turns the selected groups over instead of copying; an arrow key locks a direction and the plane then goes through the snapped point, square to that axis (the Section Plane tool's rules, `section_place`).
- **Menu:** Edit > Mirror Copy > Across X, Y or Z plane (red, green, blue) through the centre of the selected groups together; greyed with no group selected.
- **Loose geometry too (1b, 2026-11-21):** selected faces and edges are copied across the plane (`Command::MirrorCopy`, `transform::mirror_only`: points and arcs move, every loop is turned round so faces still face out, points that land on others weld, then the coplanar rule). Groups and loose geometry can be selected together. Alt turns only groups over; loose geometry is always copied. The Edit > Mirror Copy items are enabled for any selection.
- **Not in part 1:** live symmetry, a typed offset for the plane, and mirror of a group made unique (a copy shares its component, as any copy does).
- Tests: the tool, the menu action, the reflection maths including a slanted plane and local coordinates.

## Part 2: Array (built)

- **Tool** `tool.array` (`session/arraying.rs`, window `chrome/arraying.rs`): the window docks in the side column while the tool is active (like Text and Shell). Kind **Linear** (count, spacing in the document's unit, direction red, green or blue) or **Polar** (count, angle in degrees, axis through the middle of the selection; 360 spreads the copies round a full circle, less spreads them over that angle). Count is the number in all, the original included (2 to 501). A **ghost** shows the result while the window has it; **Make Array** makes it in one undo step (nothing selected says so).
- It reuses `CopyInstances` (groups and components) and `Copy` (loose faces and edges), whose step is a move or a turn: no new document command. Move and Rotate with Ctrl and `x5` already made arrays by hand; this adds exact numbers and the preview.
- **Left for later:** along a path; the Array as a live feature in the Inspector's stack (count and spacing editable afterwards); a spacing given as the gap between copies or the total length; the ghost does not follow a selection changed while the tool waits (press a window field to refresh).

## Part 3: Align, Distribute, Drop to Face, Center (built)

- **Where:** the Edit menu (and, for Drop to Face, the context menu). All work on the selected groups and components, by the smallest red/green/blue box that holds each one's blue box (so a turned group is lined up by its real extent). Each is one undo step (one `Place` per group that has to move, in one batch); nothing to do says so ("Already there").
- **Align** (`align.x|y|z.low|middle|high`): two or more groups. Low or high sides, or centres, are lined up to the whole selection's extent: Left/Right (red), Front/Back (green), Bottom/Top (blue), and Centre across each.
- **Distribute** (`dist.x|y|z`): three or more groups, equal gaps between the boxes along red, green or blue; the two outermost stay put.
- **Drop to Face** (`edit.drop`): each group falls straight down until it rests on the highest thing under it: another group's top (boxes that overlap it in plan), a flat face looking up, or the ground (a group already below the ground is left on its side of it). The lowest falls first, so a selected stack stays a stack.
- **Center / Align** (`edit.center`, now named **Center on Origin**): the selected groups together, their box middle on the red and green zero lines; the height stays.
- **Left out:** working on picked faces (align to a face you click), loose faces and edges (these work on groups only), and Drop to Face using loose faces inside an open group or sloped faces; hidden groups never count as a support.

### Part 3b: the Align and Distribute windows, toolbar buttons, context menu (2026-11-22)

- **Align window** (`win.align`, side card; Window menu and the dock): a 3 x 3 grid like an anchor picker: a right-angle wedge in each corner, a short bar on each edge, a hollow square in the middle. Corners line up two ways, edges one way (the side the cell is on), the middle centres both ways. **Seen from** Front / Side / Top picks the two axes the grid means (red across and blue up; green across and blue up; red across and green up, the back being up). Greyed with fewer than two groups selected. One undo step per click (`Session::align_cell`).
- **Distribute window** (`win.distribute`): three buttons, red, green and blue, each drawn as three evenly spaced marks. Greyed with fewer than three groups.
- **Dock** ("Copy & place" group): Align window, Distribute window, Drop to Face and Center on Origin (the last two act at once). The old placeholder buttons `tool.align` and `tool.drop` are gone (Drop to Face is `edit.drop`).
- **Right-click** (with a selection): Align (the nine one-way lines), Distribute, Drop to Face and Center on Origin.
- **Hotkeys:** every function is an action with a hotkey slot and no key by default: `align.{x,y,z}.{low,middle,high}`, `dist.{x,y,z}`, `edit.drop`, `edit.center`, `win.align`, `win.distribute`. The grid's two-way corners are made of two of the one-way lines (there is no action for each corner in each plane), so a key on a corner is a pair: bind the two lines you want, or use the window.

## Part 4: Primitives (built 2026-11-22)

- **Solids** (`prism_ops::primitives`): `Primitive::{Box, Cylinder, Cone, Sphere, Torus, Capsule}` with their sizes; `build()` makes an exact closed solid (planes for the box, cylinder, cone, sphere and torus surfaces, a capsule of a cylinder and two half spheres with poles) standing on the ground with its middle on the z axis, every face turned to look out. All six pass Solid > Validate with the right volume. The cylinder, cone, sphere and torus builders are the ones the test scenes had (now in `prism-ops`; `scenes` re-exports them). A size is at least 0.01 mm; a torus's tube must be thinner than its ring.
- **The group remembers:** `Definition.primitive` (saved in the file as `primitive` on the definition, no schema bump). It counts only while the group's geometry is exactly what that primitive makes and the group is not scaled (`Assembly::live_primitive`): edit a face, add a feature, scale it, and the sizes are gone and it is plain geometry; undo and they are back. Copies of a group keep it too.
- **Commands:** `AddPrimitive { primitive, at }` (a new group named for the kind, base middle at `at`) and `SetPrimitive { instance, primitive }` (made again in place, same position), each one undo step.
- **Tool** (`tool.prim`, `session/primitives.rs`, window `chrome/primitives.rs`): the Primitives menu items (`prim.box`, `prim.cyl`, `prim.cone`, `prim.sphere`, `prim.torus`, `prim.capsule`) pick the kind and the tool. The window has the six kinds and the chosen one's sizes as typed fields. A ghost shows it where the pointer is. **Click** to set it down on the snapped point; **press and drag**: a box takes width and depth from the two corners (the height is the window's), the round ones their radius (a torus its ring radius) from the middle out. The new group is selected and the window keeps the sizes.
- **Inspector:** a selected primitive group has a **Primitive** section with its sizes (`prim.<key>`); typing one makes it again in place.
- **Not in part 4:** standing on a face's plane (they stand on the ground direction, Z up, at the clicked point); a typed size right after the drag in the measurement box; a Smart-Guides-style snap of sizes; a live "primitive" feature that survives edits.

## Part 5: Trim / Extend and Project Curves (built 2026-11-22)

- **Trim / Extend** (`tool.trim`, `session/trimming.rs`, `prism_ops::trim`): drawn lines already cut each other where they cross, so **Trim** takes away one *piece* of a loose line or arc (what the click is on, between crossings and joints), as one `Erase` of that edge, unlike the Eraser which takes an arc whole. An edge that bounds a face is refused (the Eraser's job), so Trim never removes a face. **Extend** (hold Alt and click near a free end of a straight edge, `Command::Extend { edge, vertex }`) carries the edge on to the first thing in the way: another straight edge, an arc, or a flat face; the new piece cuts what it meets like a drawn line. Refused with a reason: the end is joined to something, the edge is curved, nothing is in the way.
- **Project Curves** (`tool.project`, `Command::Project { edges, face }`): select the lines first, then click a flat face; each is dropped straight onto it along its normal (lines, and arcs or circles in a plane parallel to the face) and cuts the face like a drawn edge. Edges of the face itself, lines square to it and other curves are left out; with nothing to project it says so.
- **Not in part 5:** extending arcs and splines; trimming splines or freeform edges at crossings they do not already have; projecting along another direction (the view, an axis) or onto a curved face; projecting arcs that are not parallel to the face (they would be ellipses).

## Part 6a: Draft Angle (built 2026-11-22; Hole is 6b)

- **Op** (`prism_ops::draft`, `Command::Draft { faces, origin, pull, angle }`): lean the chosen flat faces by an angle about the line where each meets the neutral plane (through `origin`, normal `pull` = the way the part comes out). A positive angle makes the part narrower along `pull`, a negative one wider; up to 45 degrees. Each corner of a leaned face moves to where its three faces now meet (so a corner needs exactly three faces: a corner with more, a curved face, a face parallel to the neutral plane, or corners that no longer meet are refused with a reason, and the model is untouched). The faces' planes are set exactly, so the solid stays valid.
- **Tool** (`tool.draft`, `session/drafting.rs`, window `chrome/drafting.rs`): select the flat faces first, set the angle in the window (default 3 degrees), then click the neutral face: the part comes out away from it. One undo step.
- **Not in 6a:** a ghost before the click; drafting curved faces; faces that meet in corners of more than three faces (chamfered corners); drafting a group's faces from outside it (select inside the open group).

## Part 6b: Hole (built 2026-11-22)

- **Cutters** (`prism_ops::hole`): `HoleSpec { diameter, depth (None = through), kind }` with kinds **Plain**, **Counterbore** (a wider, shallower step) and **Countersink** (a cone at the top, with its included angle). `cutter()` is an exact solid of revolution built by `lathe` (cylinders, cones and flat steps between rings, valid under Solid > Validate, volumes checked), standing with its surface at z = 0 and the hole going down; `check()` refuses a hole with a size under 0.01 mm, a bore not wider or not shallower than the hole, a sink not wider, an angle outside 10 to 170 degrees, or a sink as deep as the hole.
- **Command** `AddHole { spec, frame, body }`: the cutter is made as a group at `frame` (origin where the hole starts, z out of the face) and subtracted from the solid group `body` with the existing live boolean, so the hole stays in the group's features (take it out, bake it), in one undo step. Through uses the body's size. Refused before anything is made when the kernel refuses.
- **Tool** (`tool.hole`, `session/holing.rs`, window `chrome/holing.rs`): kind buttons, a Through switch and the sizes. Click a flat face of a solid group: the hole goes straight in from the clicked point (a snapped end, middle or circle centre on that face is used). Defaults are 50 mm across, 100 mm deep, counterbore 100 mm wide and 30 mm deep, countersink 100 mm and 90 degrees.
- **Not in 6b:** editing a hole's size afterwards (take it out and make it again; the cutter can be moved with the live boolean's own handle); holes in loose geometry (make the solid a group first); holes along a face's normal on curved faces; a ghost before the click; threads.

## Part 7: Bend, Twist, Taper (in progress, 2026-11-25)

7a (2026-11-23) built an exact-only Taper kernel and `Command::Taper`, refusing anything that could not stay exact. DECISIONS #40 (owner, 2026-11-24) changes the rule: a deform is CAD-style "accurate to tolerance", the way Fusion 360's Bend/Twist/Taper and Prism's own Loft already work. So the three share one new kernel, and Taper moves onto it.

- **One map, three kinds** (`prism_ops::deform`, `Deform { kind, origin, axis, dir, low, high, amount }`): an axis through `origin`, the span `low..high` along it (the group's own height by default), and `amount`:
  - **Taper**: the distance from the axis scaled from 1 at `low` to `amount` at `high`, straight in between and carried on past both ends.
  - **Twist**: turned about the axis by `amount` radians at `high`, none at `low`, in proportion between and past.
  - **Bend**: the span bent round a circular arc of `amount` radians towards `dir` (square to the axis), with the radius that keeps the axis its own length; below `low` nothing moves, above `high` the rest is carried on rigidly at the end's angle. A point at or past the bend's own centre would fold through itself: refused.
- **What stays exact stays exact.** Every vertex is moved. A line that is still straight stays a line, an arc that is still a circle stays an arc, a face that is still flat stays a plane (a tapered box is still six planes). Anything else is refit: an edge as a NURBS curve, a face as a NURBS patch trimmed by its own (refit) edges, both by the adaptive fitter Shell/Thicken already uses, within a fraction of the model's tolerance so edges and faces still meet. Freeform (NURBS) faces are refit the same way over their own patch.
- **Refused in this part, with the reason said:** cylinders, cones, spheres and tori (the exotic-surface case DECISIONS #40 leaves for later), a fold, an axis or span of no size, a taper to zero or less, a bend direction along the axis. Nothing changes when refused.
- **Live, like Round and Chamfer:** a `Feature` in the group's stack, so its amount and span can be changed afterwards and it can be taken out or baked.
- **Diegetic:** the tool draws the axis on the group with a handle at its top; dragging the handle sets the amount (an angle for Bend and Twist, a scale for Taper), with a live ghost, and the measurement box takes an exact value. No window beyond the three kinds.
- **Order of work:** 7b the kernel; 7c the live feature and Inspector fields; 7d the tool, menus and dock; 7e MCP. (MCP was dropped from the Wheel Designer by the owner; 7e is still in this plan.)
- **7b built (2026-11-25):** the kernel, including bends over only part of a shape (corner knots, multiplicity p, where an edge crosses a span end and its speed jumps).
- **7c built (2026-11-25):** `Feature::Deform { spec, broken }` in a group's stack (the last variant, so older files read unchanged; a file with one needs this version or newer). `Command::AddDeform { instance, spec }` (live) and `Command::SetDeform { def, index, spec }`; `Command::Taper` is now the live Taper about the group's upright axis (the old exact-only code is no longer used by the document). `Assembly::{deform_live, set_deform, upright_deform}`. `Stack::moved` carries the axis, direction and span with a placed or exploded body. Inspector rows per deform: amount (degrees for Bend and Twist, a scale for Taper), starts at, ends at (heights along the axis), with the usual preview while typing and refusals that say why; the Outliner lists it as `Bend 28.648°`. `Session::deform_selected(kind, amount)` deforms every selected group over its whole height (bend towards the red axis); the 7d tool and 7e MCP build on it. Not in 7c: the tool, handle and menus (7d), MCP (7e), changing a bend's direction or axis after the fact, and groups whose geometry sits only in child groups (only the group's own faces are deformed).
- **7d built (2026-11-30):** the tool (`tool.deform`, `session/deforming.rs`, window `chrome/deforming.rs` with Bend, Twist and Taper buttons; already in Modify > More Tools and the dock's Copy & place group). Click a group to pick it. Its axis is drawn on it, bent as the deform makes it, with a handle: at the top for a bend (the chord from the base to the handle leans half the bend's angle, so dragging sideways sets the angle), and out from the top for a twist (dragged round the axis) or a taper (dragged in or out: the scale). The group shows the result live while the handle is held; letting go sets it in one undo step, Esc keeps it as it was. The measurement box takes an exact amount: degrees for a bend or twist, a scale (0.5) or percentage (50%) for a taper. The tool changes the group's last deform when it is of the same kind, else adds a new one. Refusals say why. Not in 7d: choosing a bend's direction or the axis (always the group's upright axis, bending towards red), and a span shorter than the group's height (the Inspector's rows do that).
- **7e built (2026-11-30):** MCP `deform` (kind, amount in degrees or a scale, optional instance ids, else the selection), one undo step, refusals said; the deform then shows in `get_inspector` and is changed by `set_inspector` (already there since 7c).

## Part 8: Unfold and Lay Flat (built 2026-11-30, parts 8a and 8b)

Design defaults (say if any should be different):
- **Lay Flat** (`tool.layflat`, `session/unfolding.rs`): click a flat face of a group or component. The part turns about the clicked point so that face looks straight down, then moves down onto the ground (z = 0). It stays where it was across the ground. One undo step (a `Place` turn and a `Place` move in one `Batch`). Loose geometry is refused: make it a group first.
- **Unfold** (`tool.unfold`, kernel `prism_ops::unfold`): click a flat face of a group. The group's flat faces joined to it, edge to edge, are opened into that face's plane:
  - **How faces open:** breadth first from the clicked face. Each face turns about the edge it shares with the face it hangs from, so it lands on the far side of that edge. Those edges are the folds; the rest of the outline is the cut.
  - **Exact:** planes stay planes, lines lines, arcs arcs. Points and edges that land on each other along a fold are shared.
  - **Where the sheet goes:** a new group named "Unfolded" (`Command::AddGroup`), on the ground beside the part, outside up. The part itself is left as it is.
  - **Overlaps:** pieces that would lie over each other are warned about, not refused (brief 54). The sheet is still made; unfold from another face, or cut the part apart first.
  - **Curved faces:** refused by name.
- **8b built (2026-11-30, owner's choice: separate pieces):**
  - **Curved walls unroll exactly:** a cylinder's wall to (arc length round, height), a cone's to a sector about its apex. The sheet is built directly on the ground, outside up.
  - **Separate pieces:** a face hangs from another only across a straight edge they share (a fold). Faces joined only by a curved edge (a cylinder's or cone's round ends) are pieces of their own, laid out in a row beside the first.
  - **Edges stay exact:** a circle round a cylinder becomes a line, one round a cone an arc, and an arc in a flat face stays an arc. An edge that would come out as neither (an ellipse cut across a cylinder) is refused by name.
  - **Overlaps:** judged within each piece.
- **Not in 8:**
  - Spheres, tori and freeform faces (they do not lie flat; freeform developable faces could follow).
  - Choosing which edges are cut and which fold. The tree is breadth first from the clicked face.
  - Sheet thickness, bend allowance and K-factor for sheet metal.
  - Fold lines drawn dashed. They are ordinary lines in the sheet, and the outline is the cut.
  - Export of the sheet as DXF or SVG cut paths. The existing DXF and SVG export already writes it, so this is only a polish item.

