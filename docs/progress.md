# Progress by chunk

The full "Where we are" notes for each chunk in `PLAN.md` section 6.0, moved here from the table on 2026-12-01 so the table stays readable. Newest notes go here; the table keeps a one-line status.

## Skeleton

Built and merged. Runs on Windows and macOS (checked); the web page and the iPad still to check (see NOTES.md)

## Soft Theme

Built: `prism-ui` theme layer, Plex fonts, soft controls, redraw only on change. Waiting for a person to check it on Windows and macOS (see NOTES.md)

## Core Model

Built: prism-math, -geom, -topo, -ops, -doc; all verified golden cases pass at three scales, property tests for the rules, exact undo (see NOTES.md)

## Viewport

Built: `prism-render` (camera, own triangulator, picking, reversed-Z wgpu renderer with no line bias), Select clicks, test scenes; pocket and thin-plate screenshot tests pass. Waiting for a person to check it on Windows and macOS (see NOTES.md)

## Actions & Keys

Built: registry from the prototype's tables, menus, dock, right-click menu, command search, keymap engine, shortcuts window, Planned Features. Waiting for a person to check it on Windows and macOS (see NOTES.md)

## Inference & Drawing

Built: `prism-infer` (the engine), `prism-tools` (Line, Rectangle, Select with box select, units, a replayable session), the measurement box, glyphs and guides. Waiting for the owner to try the feel (see NOTES.md)

## Edit Tools

All three parts built. Part 3: snapping to where faces cross, and Edit > Intersect Faces with the model or the selection (DECISIONS #29). Part 1 and 2: Push/Pull, Move and copy with arrays, Rotate with the full-circle protractor and plane lock, Scale, Eraser (part 1); Offset, Tape Measure, Protractor and guides in the model (part 2)

## Groups & Components

Built in 3 parts: groups (Make Group, select whole, move/rotate/scale/copy, open and close with the rest faded, Explode with the overlap rules, `.prism` schema 2), components (linked instances, Make Unique, Flip Along, the Components window), and hiding, tags, Outliner and Entity Info (hidden is free). Waiting for the owner to try it (see NOTES.md)

## Files & Formats

All three parts built: `prism-file` (the `.prism` format, and STL, OBJ, 3MF, GLB and PLY in and out), save and open natively and on the web, atomic save, autosave and recovery, recent files, the units dialog, Import and Export dialogs, drag and drop, document tabs, and double-click opens in the running Prism (DECISIONS #24, #27; the Windows installer waits for packaging)

## Model Health

Built in 2 parts: the checks, Window > Model Health (counts, select and zoom), Orient Faces, Reverse Faces, Clean Envelope, Remove Stray Edges; problems drawn in the model while the window is open, and a check on export. Waiting for the owner to try it

## View Settings

Built in 2 parts: view styles (Default, Hidden Line, X-ray, Technical, Wireframe), Show toggles, line and profile thickness (profiles on), colour by axis, hidden lines, the View Settings window, saved with the file; the sun from date, time and place, shadows on faces and the ground, Show Hidden ghosts. Waiting for the owner to try it

## Toolbars

Built (2 parts): layout, docks, floating, edit mode, View toolbar; the Toolbars window with drag-out, and reshaping. Owner request, built before Updates

## Updates

Built (brief 20): `update.json` in each release, Help > Check for Updates, checked download and swap. Not yet tried on a real release

## MCP Server

Built (2 parts, brief 21): the local server (both protocol eras); reading the model, selection, health and geometry; running actions; using tools at model points; screenshots; replaying sessions. Remote access (brief 52, owner request 2026-11-23, since the owner cannot use Claude Desktop): a second switch, "Allow connections from other devices" (off by default), listens on every interface instead of loopback only and stops checking the caller's `Origin` (the bearer token is the one guard left); Prism does not run a tunnel itself, that is the user's own setup. Not yet tried from Claude Code over a real tunnel

## Exact Curves

Part 1 of 5 built (loops list their edges, file layout 2). Parts 1 and 2 built (part 2, brief 23: arcs and circles in the core, exact crossings, picking, snapping, Model Health, and the Circle and Polygon tools, greyed but reachable over MCP). Part 3 is built too (brief 24: the Arc tools, tangents, Offset with arcs, corner fillets). Part 4 is built too (brief 25: cylinder surfaces in the core; Push/Pull makes cylinders, shaded and picked; soften and smooth; a new radius by Push/Pull). Part 6 is built (brief 27): 6a (the segment fallback) and 6b (exact crossings with curved faces, cutting them in (θ, s), Intersect Faces, sticky geometry on curved faces, faceting cut faces) and 6c (Push/Pull booleans with curved faces; a pull and a new radius stop at curved faces; Follow Me refuses a sweep that overlaps itself) and 6d (new sizes for cones, spheres and tori; outline lines along curved faces) and 6e (the curve tools active, a release) are built: **Exact Curves is done**. Part 5 is built (brief 26): 5a (fillet and chamfer of edges), 5b (cones, spheres and tori in the core), 5c (Follow Me along lines) and 5d (Follow Me along arcs, lathes, Alt) are built. 6 parts (5 by the owner, 2026-11-09, `docs/research/exact-curves.md`; part 6 added 2026-11-11, DECISIONS #33). Its tools are active since 6e (2026-11-11), now that curved faces work with the standard tools

## Basic Materials

Part 1 (colours) built and released: 1a the core (materials in the document, paint kept through edits, schema 8), 1b the Paint Bucket and colours in the viewport, 1c the Materials window, Entity Info, Select by material, Model Health and MCP. The Fillet window is built too (brief 29, owner request: the Fillet / Chamfer tool's kind and size in the right-hand column, with a live preview). Part 2 (textures) step 2a is built: images in the document and the file (schema 9), a material's texture and size, placement on flat faces carried by Move, Rotate and Scale, exact coordinates on curved faces. Step 2b is built: textures in the viewport (texture coordinates, batches by texture, View > Faces > Textures with average colours when off, see-through faces sorted back to front that hide nothing from picking). Step 2c is built and released: the Materials window loads images (or drop one on the window), sets a texture's size, replaces or removes it, and sets opacity; Model Health counts unused images; MCP lists textures. Part 3 is built and released: Position Texture (pins) and Reset, materials in glTF out and in, OBJ's .mtl and images, 3MF colours. **Basic Materials is done.** No bundled textures (DECISIONS #34, owner)

## NURBS Spike

Done (brief 30): **arris**, by its test results (12 of 12 cases against monstertruck's 4, NURBS booleans consistent, builds for the web without threads). `docs/research/nurbs-spike.md`, DECISIONS #9

## Freeform NURBS

Done (brief 31, six parts): NURBS curves and the Curve tool, freeform faces with adaptive tessellation, cage editing with Select, Move, Rotate and Scale, Loft, Revolve, Sweep and Patch (arris behind `prism-kernel`), Zebra Stripes and Curvature Combs. What is left is in NOTES, "Freeform NURBS: what the whole chunk left for later"

## Everyday Commands

**Done** (brief 33, 4 parts): Cut, Copy, Paste and Paste in Place, Lock and Unlock, Intersect Faces > With Context; standard views, Parallel Projection, Field of View, Zoom Selection, Zoom Window, Walk and Look Around; the Rotated Rectangle and Freehand tools, Preferences, About and the Tool Hint Panel; Smart Guides (alignment and equal gaps for groups, components and whole bodies in Move and Paste, a time budget, Ctrl+U). Next: the Loft Tool

## Loft Tool

**Done** (brief 34): Draw > Surface > Loft Tool; sides by click (angle threshold), Shift for single edges, Next Side, numbered colours; rings filled (four sides one patch, three and five-plus from a centre point, smooth seams), separate sides lofted in the order picked; open-ring tip with the closing edges; live preview, Enter, one undo; Smooth / Straight and Rows presets that change the last loft. Next: Fillet Joins

## Fillet Joins

**Done** (brief 32, four steps): the kernel bridge for solids; many edges rounded in one command through the kernel with clean corners (mitres, ball corners, exact ellipses), a single edge's round too; picking (double-click a face, Shift-click, selections, whole lines; the Fillet window on the set); open groups, MCP, golden file. Next: Solids & CAD

## Export for Beverly

**Done** (brief 35, two parts; owner request 2026-11-15, put before Solids & CAD): GLB export keeps groups and components (named, nested, own axes, shared meshes; a Game engine preset; Merge into one mesh as before); import reads them back. Next: Group Axes

## Group Axes

**Done** (brief 36; owner request 2026-11-15, put before Solids & CAD): Change Axes command, Axes tool, Edit > Axes menu and context menu, export pivot. Next: Solids & CAD

## Angle Guides

**Done** (brief 38; owner request 2026-11-15, built between Solids & CAD parts 1 and 2): Rotate compares the object's straight edges with its neighbours' in the plane of the turn and snaps an edge parallel to a neighbour's at any angle, with a Parallel guide along both; the heading match stays, the nearer wins. Next: Solids & CAD part 2

## Tool Pass

Parts 1 and 2 built (brief 41). Part 1: the Loft tool takes a ring's sides in any order, a click adds an edge that joins the side, Alt+click takes one edge, one Enter makes a closed ring, Rows show live, Smooth / Straight greyed where it changes nothing; a line across an arc parts it into two curves. Part 2: Draw > Surface's Loft, Revolve, Sweep and Patch wait for clicks with a ghost when the selection does not make them; tools that cannot change a closed group say to open it; Outer Shell removed (Union does it). Part 3, Shell / Thicken, has its own brief (42, parts 3a to 3d): 3a built, the operation for flat faces with straight edges (a sheet becomes a slab, a body hollow or a tray, exact thickness); 3b built, the tool (click, move or type, Shift+click leaves faces open, a ghost); 3c built, curved faces (arcs, cylinders, cones, spheres, tori, a freeform face on its own); 3d built: corners of four or more faces get a small face, and the window (thickness, inside or outside, open faces). The tool pass is done

## Effects

Brief 47 (2026-11-18), built (2026-11-18): one rule for every tool (the drawn lines new or gone after a command), timed from the session's events so it replays, on by default, saved in the preferences. Part 3 built (2026-11-18): Tile for new curved faces, Travel for Move / Rotate / Scale, Follow Me, Offset, a new group's box, planes and dimensions; Preferences > Effects length; snap to the model's origin

## Names, Tags & Game Roles

Parts 1, 2 and 3 built (owner's decision: no separate roles, just tags; several tags per object, typed or clicked, with a Beverly list of suggested words in the Tags window, written to the GLB as `extras.prism.tags`; a new component asks for its name: the Inspector opens with the field ready, Enter finishes, one undo step, a name already used is refused); tags on materials not built (brief 50)

## Wheel Designer

**Owner detour (2026-11-29), brief 57.** Built: the Components window places instances (with pictures); the exact tire body; the wrap (onto the cross-section, so a stretched tread rolls onto the side walls, lifted along the tire's normal); the live wheel component (rebuilt when its tread changes, one undo step; schema 20) and Window > Wheel Designer with typed fields; the built-in hinge (Rotate turns a wheel about its axle); the game version (low-poly tire, normal map baked from the flat tread, tangents, Detail) and GLB joints and wheels for Beverly (brief 50b). Also the drag handles on a selected wheel (Select tool; the wheel follows as a quick low-detail tire while dragging, made exactly on release), Show Game Version (the viewport draws each wheel as its game tire with its normal map) and Bake Normal Map (kept with the wheel as a document image, used by the export). Left: see NOTES

## Fillet Anywhere

**6 steps: 1 to 3 done, 4 and 5 mostly, 6 done** (2026-11-30). Steps 1 to 3 as before (slits, notches, exact plane–cylinder cuts; end caps that keep the surface; the local round). Step 4 (2026-11-30): a click collects the edge's smooth run; chains that turn are rounded run by run (the owner's cove-and-bullnose block rounds along its whole top); bends of straight chains are mitred with exact ellipses (a Follow Me tube bent in 3D rounds along its twelve long edges); edges beside freeform faces round; a round never adds approximate edges. Step 6: the tool says what it did (mitred, an end cap, a notch closed). Prism's own rolling-ball round (`rolling.rs`): fillets and chamfers between faces of any kind, fitted within the precision and put in without booleans; three rounds at a corner close in a piece of their ball (corner test 1 fillets); four or more at a point close in a smooth dome (a pyramid's apex). Left: a bent tube's bend points, three chamfers at a corner; corner test 2's 0.85 degree crease; the SketchUp example, which needs crossing cylinders built and kept exactly (a boolean fault, and an owner question on DECISIONS #32); step 1's openings not in one plane

## One Round

Step 1 built (2026-12-01): one cross-section curve for every round, a rational quadratic between the touch points with one weight (the circle's for a fillet, 0 for a chamfer, conics later); the chamfer's own straight-line path is gone.

Step 2 started (2026-12-01): a round follows its corner line on through tangent joins, including where lines drawn on both faces part them (owner's case 37); a round's end crosses lines drawn on its end face from the corner, which are shortened to meet it. Then: chains with sharp turns rounded run by run, mitred on the plane halving each turn (a box's four top edges, fillet and chamfer), where a face both rounds share gets the lines joined, or a whole new loop; runs that share no point rounded one after another. Measured on the 89 cases of 2026-12-01: the rolling round makes 25 (15 before); the rest still fall back to the old methods. Then (same day): closed smooth runs (a cylinder's rim, halved first when it has one or two pieces, its joins soft seams); open models (the round stops flush with the plane of the open rim); a round running into a wall that goes on below it (the seam up the wall carried down to the round's end), also where the wall is two faces parted by a line (the line carried down). The rolling round now makes 36 of the 89. Step 2 closed (owner, 2026-12-02, DECISIONS #50) with the step budget: every round counts its heavy steps (kernel rounds, priced by the freeform faces in the solid, tries of the older methods, balls solved, surfaces fitted) and is refused with a reason when out (2 million steps plus 250,000 per edge); the bent tube (whose chamfer took seven minutes) is now made by the new round in about a second, its chains mitred at bends where four edges meet. The odd ends stay with the older methods, which stay behind the new round. Step 3 (corners) started (2026-12-02): rounds meeting at a point where one ball touches every face (a pyramid's apex, owner's #76) end in a piece of that sphere, the faces staying flat; the apex test now checks that instead of brief 56's dome.

**Planned, brief 58.** 5 steps: one cross-section curve; groups solved at once with run-on past edges (DECISIONS #49); corners by the rolling ball or a fitted patch; the tool (too-big sizes refused while the tool stays live, #45); switch over after the owner looks at the new pictures

## Drawing that follows the view (brief 59, side quest)

**Part 0, timings (2026-12-02),** native release build, the session's own time per pointer move (`prism-tools` test `slow_cases`, run by hand; the GPU's time is not counted):

| Case | Per move |
|---|---|
| Orbit, any scene | under 0.1 ms |
| Push/Pull drag, Large Scene (15,000 faces) | 1,200 ms: the pull itself 716, the scene drawn again 55, its limit 8, the copy 12 |
| Push/Pull drag, 400 cylinders (1,600 faces, 203,000 triangles) | 400 ms: the pull 206, the scene 145 |
| Fillet drag, owner's session 22 | median under 0.1 ms, slowest 359 ms |

What they say:
- **The pull itself grows with the whole model, not with the face.** It copies the model and walks every face and edge more than once. Making it look only near the face is the biggest single win. It is outside this brief, so it is noted in NOTES as the next speed chunk.
- **Previews beside the window (Part B)** take the 1.2 s off the frame. The pointer, snap marker and measurement box stay live while the pull catches up.
- **Drawing detail (Part C)** is most of the scene time with many curves: 508 triangles per cylinder, whatever its size on screen.

**Part A built (2026-12-02):** freehand points and lengths round to a step that follows the zoom (DECISIONS #51).
- What rounds: lines, the sides of rectangles, radii, and Push/Pull, Move and Offset distances.
- A first point rounds in its plane.
- A lock to an axis through the start keeps its direction and rounds its length.
- Snaps, typed values and the grid stay exact.

**Part B, step 1 built (2026-12-02):** previews built beside the window.
- A tool asks for its preview as a job (a copy of the model and the tool's values, numbered); the session never runs a thread. Tests, replays and the web build run each job at once, as before.
- The native app runs jobs on a thread of their own, one at a time; a newer request replaces the waiting one, and a result older than the one on screen, or from before the tool moved on (Esc, a commit, any model change), is dropped.
- Moved first: Push/Pull, Offset, and Move / Rotate / Scale of loose geometry (the timing pass's slowest is Push/Pull).
- Step 2 (2026-12-02): letting go of a Push/Pull or Offset takes the model its preview on screen already built, when it is the same command on the same model (top level, no live features); otherwise it is built once. On the large scene that saves the pull's ~120 ms on release.
- Step 3 (2026-12-02): Fillet's preview (the round, its warnings, the largest-size search) is built beside the window too. Shell already builds a face at a time with Esc; left as it is.
- Not yet (before step 2): on release the final edit was still built in the frame (about 120 ms on the large scene now), without reusing a matching preview or a busy cursor; Fillet, Shell, Follow Me and the other tools' previews still build in the frame.

**Part C built (2026-12-02):** drawing detail follows the view (DECISIONS #54).
- Each object (the top level, the open group, each group or component definition) is drawn with its curves within half a pixel of the exact curve at its nearest point to the eye: 8 to 1,024 segments per turn instead of a fixed 128. Arcs, curved faces and freeform faces alike.
- Worked out when the scene is built, and again once the view has been still for 150 ms; an object is redrawn only when what it needs changed by 2× or more. Nothing is redrawn while orbiting, panning or zooming.
- Only drawing changes: the model, snaps (projected onto the exact curve) and exports keep the fixed 128. On in the app; tests and replays draw at 128.
- The 400 cylinders' scene: 129 ms at 128 per turn, 27 ms at 32, 10 ms at 8 (203,200, 49,600 and 11,200 triangles).

## Fit & Mechanisms

**Moved up ahead of Shapes & Placement's last two parts** (owner, 2026-11-24; needs doors, wheels and shock absorbers for Beverly vehicles). Brief 53, part 1 (Hinge and Slide) **built**: the data layer (a `Joint` document object in `prism-doc`, undoable, pruned when either part it names is gone; `joints.json`, file schema 19); the Hinge and Slide tools (click two parts, then an edge, a hole/cylinder axis, or a face to set the axis, with a live preview; Esc starts over); Rotate and Move picking up a joint on the one part selected (Rotate about a Hinge's own axis, Move kept along a Slide's), clamped to its limit, dragged or typed; the gizmo (every joint draws its own circle or rail with a diamond handle at each bound, hollow until set; Alt + click a handle to drag it to a limit or type one exactly; Alt + click the body to select it; Stop/Unstop/Remove Joint from Edit > Joint or the right-click menu); the bottom-centre island (diegetic design per the owner, 2026-11-24: a small Motion Kit `DynamicIsland`-style pill, shown only while a Hinge/Slide tool is active or a joint is selected, with each set bound as a typed field to correct exactly and a Remove Joint button — nothing else); and MCP (`list_joints`, `add_joint`, `remove_joint`). Shapes & Placement resumes now that this part is done. Tolerance modifier/profiles, Fit Helper/Check Fit, Ball/Fixed and Sweep Motion Range are later parts, in PLAN 1.15's own order

## Shapes & Placement

Brief 51 (2026-11-21), eight parts: parts 1 to 6 built (Hole in solid groups and Draft Angle on flat faces; Trim / Extend of loose edges and Project Curves onto a flat face; Primitives: Box, Cylinder, Cone, Sphere, Torus and Capsule as exact solids in groups that remember their sizes; Align, Distribute, Drop to Face and Center on Origin for groups, in Edit; Mirror: the Mirror tool puts a mirrored copy of the selected groups or loose faces across a clicked face, Alt turns groups over; Edit > Mirror Copy across the red, green or blue plane; Array: the Array tool with a window, linear and polar, with a ghost). **Resuming**: paused (owner, 2026-11-24) with Bend / Twist / Taper and Unfold / Lay Flat left, to let Fit & Mechanisms' Hinge and Slide part go ahead of it; that part is now built, so these two parts pick back up. Part 7 (Bend / Twist / Taper): the kernel (7b), the live feature with Inspector fields (7c) the tool with its handle, live result and typed amount (7d) and MCP (7e) are built. Part 8 built: Lay Flat (a group turned so a clicked face lies on the ground) and Unfold (a group opened into a sheet with folds, as a new group beside it; cylinder and cone walls unrolled exactly, round ends as separate pieces). Shapes & Placement is done apart from the later live-symmetry part

## Annotation & Sections

Brief 46 (2026-11-17), five parts. Part 1 built (2026-11-18): Section Planes and Section Display: planes are document objects (schema 12, undoable), the Section Plane tool places one on a face and slides it along its normal, the active plane cuts the viewport with cut lines and flat caps on closed solids, View > Section Display and Section Planes, Edit > Section Plane, MCP. Part 2 built (2026-11-18): Dimensions: linear dimensions between two inferred points with the line offset square to the measured line, the length labelled in the document's unit, picked up and moved by their line, saved in the file (schema 13), View > Dimensions, MCP. Part 3 built (2026-11-18): Text: three bundled fonts (Plex Sans, Serif, Mono; no system fonts, owner's choice), shaped with `rustybuzz`, set down by the Text tool as a group of flat faces, outlines or solids, a Text window, MCP. Part 4 built (2026-11-18): the model's own axes (the Axes tool at the top level moves everything, the view and undo with it) and Construction Planes (document objects, schema 14; the cursor lands on the one in use and every drawing tool draws on it; the Construction Plane tool, Edit > Construction Plane, View > Construction Planes, MCP). Gap pass built (2026-11-18): Alt + click picks section planes, dimensions and construction planes in Select (never plain clicks), typed distances, Delete and a right-click menu for them, construction planes move and can be made through three points, Text lands on the working plane, dimensions follow their vertices. Part 5 built (2026-11-18): View > Snap to Grid, and a Section view in the DXF / SVG export (exact arcs and curves where the cutting plane meets the model). The chunk is done; mesh, STEP and 3DM exports are not clipped by the cut (NOTES), and the other left-overs are in the feature map

## Inspector & Features

Brief 48 (2026-11-18), four parts. Part 1 built: Window > Inspector, schema-driven: name, tag, material, hide and lock, position and size of the selection with units and expressions (one undo step each, mixed values shown as "—", edits apply to all), faces, edges and volume, the area of selected faces; MCP `get_inspector` and `set_inspector`. Part 2 built (the modifier stack, first with the live fillet / chamfer): a round inside a group stays live, its size changes in the Inspector, direct edits run underneath it, a lost edge marks it broken, Bake (Edit > Bake Features) makes it plain, saved in the file (schema 15); features are selectable (Select picks one, an Outliner Features row, right-click Explode / Remove) and, with the Fillet tool, a handle on the selected fillet or chamfer sets its size by dragging; part 2 left: re-picking a broken feature's edges. Part 3a built: Union, Subtract and Intersect of two groups stay live (the first solid kept inside as the tool, schema 16); Part 3b built: the cutter's position and size as Inspector fields, a ghost of it while selected, and changing Union, Subtract or Intersect; shell, hole, array and mirror come next. Part 5a built: the Shell / Thicken tool stays live (schema 17); part 5b: a drag handle for its thickness. Shell of joined freeform faces (the boat hull, brief 49) is under way: part 1 built (a smoothly-joined freeform body becomes a slab with square rims), part 2 built for creases, both inside corners (a mitre that trims back within each face's own edge) and outside corners (part 2b: each face keeps its own straight offset edge instead, bridged by a small face at the gap). Three issues found testing this against the real boat hull are now fixed: a pre-existing part 3c one (a trimmed patch reading the wrong side of a repeated knot, blocking two of the hull's three NURBS faces from offsetting at all alone), one in part 2's own crease code (a vertex where a crease fades to tangent was wrongly refused as "too sharp"), and the outside-corner gap itself (part 2b). That true corner of three faces near the bow is now built too (part 2c): a face whose own offset the shared corner misses splits away on its own, a flat or other analytic face (which has no edge of its own to miss) always keeps the shared point, and more than one face missing it there still refuses by the same name (`CORNER`). Testing this against the real hull turned up two further bugs, both fixed the same day: a bridge wound the wrong way when only one of its two ends needed to split (its surface's own facing is now chosen from its own trim loop's winding, not a separate reference vector), and a fitted edge could stray off its own face's curved offset in the middle of a blend even where each of its own ends did not (now snapped back onto the real surface wherever a correction is blended in). The half-hull file now thickens both ways end to end, valid. Brief 49 is done: rim styles (Square or Flush to a plane, picked by the program where a boundary lies in a plane, set by handles with snapping and by Inspector and MCP rows, kept in the live shell) and walls that end flush both ways, the surface carried on past its edge where a cut leans away (NOTES "Brief 49 part 3d"). Part 4a built: a feature's field shows its result on the body while typed. Part 4b built: a round can be pointed at the edges selected in the viewport. Named parameters not started

## Solids & CAD

Part 1 of 6 built (brief 37): Solid > Validate and Heal, a Solids window with each solid's verdict, volume or reasons (Prism's checks and the kernel's checker), and Heal (weld near misses, merge repeated faces, repair curves, fill flat holes, orient, remove inside faces and stray edges) in one undo step; MCP `validate_solids` and `heal`. Part 2 built (brief 39): Union, Subtract, Intersect, Trim, Split and Outer Shell on solid groups, exact with Prism's own crossings and inside test (flat faces, cylinders, cones, spheres, tori); results as groups, one undo step; on a selection at once, or click the cutter then the solid. Part 3 (cutting freeform faces; the old part 3 was merged into it, owner 2026-11-16) is under way: step 3a built (freeform faces cut from their patch: area, volume, drawing, picking, export, the model check, files, MCP trims, and cutting one along edges on it); step 3b built (crossings with freeform faces traced in (u, v) and kept as cubics: Intersect Faces and the booleans take freeform faces). Step 3c built: the kernel's checker takes freeform faces (cut ones too), spheres, tori and cone tips, so Validate checks them; Push/Pull of a freeform face, with Prism's own offset (the kernel cannot offset one; NOTES "Solids & CAD part 3c"). Part 3 is done. Part 4 is done (brief 43): Edit > Weld, and Solid > Convert > Curve Chain ↔ NURBS Curve and Faces ↔ Smooth Patch. Part 5 (brief 44, STEP import and export through the kernel's own STEP reader and writer, arris-io) is under way: 5a, the bridge (`prism_kernel::step`), 5b, File > Export > STEP, and 5c, STEP import, are built: part 5 is done. Part 6 (brief 45) is under way: 6a, File > Export > DXF / SVG (laid flat, or seen from the top, front or side, arcs as arcs, splines as splines), is built; 6b, DXF and SVG import (File > Import and drops: edges on the ground in a group, faces where they close), is built. 6c, 3DM: the trial of its library failed (its writer takes one Brep per file, no layers, groups or blocks; NOTES "Solids & CAD part 6c: the 3DM trial"), and the owner chose (2026-11-17): STEP serves Rhino for now (Rhino reads its solids, surfaces, names, colours and groups; only layers are lost), and 3DM comes back when the library writes whole models. Part 6 is done, without 3DM. Next (owner): a cleanup pass for bugs. Moved up to follow Fillet Joins (2026-11-13); its NURBS fillets are Fillet Joins
