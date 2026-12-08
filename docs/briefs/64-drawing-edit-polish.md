# Brief 64: Drawing & Edit Polish

Status: **started**; parts 1 and 2 built (2026-12-08, NOTES). Started 2026-12-08 (owner: "Go ahead with the Drawing & Edit Polish items"). Part 1 is the owner's two requests of 2026-12-07; the defaults below stand until the owner says otherwise. Kept small (owner, 2026-12-06: "keep that chunk simple and easy"). Four parts, each a release.

Read first: PLAN row "Drawing & Edit Polish"; `crates/prism-infer/src/lib.rs` (guides, woken points); `crates/prism-tools/src/session/edit.rs` (Move, Rotate, the protractor); `crates/prism-tools/src/session/scalebox.rs` (the box round the selection).

## Part 1: Line 45° hints and Move's rotate grips (owner requests)

- **45° hints, Line tool only.** With a line started and an edge woken (hovered until it wakes), two more guides go through the start point: at 45° to the edge, each way ("45° from Edge"). They lie in the planes of the edge's faces, and in the plane through the edge and the start point; a lone edge with the start on its own line uses the axis planes that hold it. A guide that repeats one already there (an axis, Parallel) is left out. Default: 45° only, no 90° ("Perpendicular to Edge" is a separate ask).
- **Move's rotate grips.** With Move, hovering a selected group or component shows four small plus marks on the face of its box under the cursor, on the lines through that face's centre. Hovering a plus shows the protractor at the face's centre, lying in the face. Clicking it starts a turn about the line through the box's centre, square to that face, with the arm from the centre to the plus: move and click (or drag and release) to finish, with Rotate's 15° steps, Shift for 45°, Smart Guides and a typed angle. Ctrl copies, as in Rotate. Defaults: the box is the same world-aligned box Scale uses; no grips on loose geometry, or on a part a joint or a wheel's axle turns (Rotate there keeps its own axis).
- Test: a woken edge gives a 45° guide through the start in the Line tool and none in Rectangle; hovering a selected group with Move shows four grips, and a click on one and a typed 90 turns the group a quarter turn about its centre, in one undo step.

## Part 2: The measurement box

Arithmetic (`NumberFormat::expression` is built); a bare number in the document's unit (default: the unit shown in Model Info, not metres); `[x,y,z]` (an absolute point) and `<dx,dy,dz>` (relative to the start); retyping the previous segment while a line chains.

## Part 3: Soften Edges window (owner, 2026-12-08)

Window > Soften Edges (also in the Edit menu and the edge context menu) opens a side card, as SketchUp's Soften Edges tray; Edit > Soften/Smooth stays the quick toggle (the assistant's `run_action` uses it). The card has a slider for the angle between faces (0° to 180°, default 20°) below which the selected edges are soft, the rest plain, updated live, a run of changes one undo step; a "Soften coplanar" switch (on: edges between faces in one plane soften whatever the angle). With nothing selected the card says to select edges or faces (a selected face brings its edges). Today's toggle (all soft, or all plain) stays as the card's two buttons.

Dropped (owner, 2026-12-08: "not sure we need guides"): guides picked, deleted and carried by Move and Rotate. The Eraser still erases them.

The Eraser's keys stay as they are (owner, 2026-12-08): Ctrl+click softens, Ctrl+Shift un-softens, Shift hides.

## Part 4: Small tool gaps

The Tape Measure's "type a length to resize the model"; Offset of edge chains; typed values in the Axes tool; a midpoint snap on a spline; the Eraser stepping over an edge on a fast drag (it erases what the swept line crossed).
