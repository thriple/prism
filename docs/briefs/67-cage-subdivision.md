# Brief 67: Cage & Subdivision

Status: **started** (part 1 built 2026-12-10, pictures approved by the owner 2026-12-13: "Smooth / Subdivide pics look good"; part 2 built 2026-12-13; NOTES). Owner: "finish off brief 66 then start on the next chunk" (2026-12-10).

Scope: the PLAN row "Cage & Subdivision", `docs/feature-map.md` row C (Smooth / Subdivide, insert edge loop, box select and turning of control points, cage edits across seams and on trimmed faces, surfaces that come to a point), PLAN 1.1 (cage editing, "Smooth" with G1/G2).

Read first:
- the PLAN row, PLAN 1.1, and the T-splines note in PLAN section 2 (SubD goes one way, to NURBS)
- `crates/prism-ops/src/cage.rs` (control points of one curve or surface) and `crates/prism-ops/src/subd.rs` (this brief)
- NOTES "Freeform NURBS part 3" (cage editing)

The goal, from the PLAN row: a boxy cage is subdivided into a smooth exact surface and edited further.

## Part 1: Smooth / Subdivide

- Pick any face of a closed body of flat faces (a box drawn and pulled, say), then Smooth / Subdivide (Modify menu, right-click, the dock's Shapes group, or command search). The whole body becomes the smooth surface the cage subdivides toward, as freeform faces. One undo step; the new faces are selected.
- How it smooths: the Catmull-Clark rules every SubD modeller uses, so a cage drawn here behaves as a cage drawn elsewhere.
- What it makes: a four-sided cage face becomes one smooth face; an n-sided face becomes n four-sided faces meeting at its middle. A four-sided face beside an n-sided one has a point halfway along that side, where the n-sided face's pieces meet.
- Accurate to tolerance (CLAUDE.md): away from the points where other than four faces meet, the faces are exactly the subdivision surface (it is a B-spline there). At such a point the fit is refined toward the point until what is left is under a tenth of the model's tolerance.
- Refused with a reason: an open cage, a face that is already curved or has curved edges, a face with a hole.
- Defaults (DECISIONS #64): every edge smooth (creases come in part 3); the cage is not kept (part 2 keeps it).
- Tests: a cube, prisms on 3, 5 and 6 sides, measured against the true subdivision surface; a box, a wedge, refusals in the model; the action in the session (one face picked smooths the body; undo).

## Part 2: The live cage

- After Smooth, the cage stays with the smooth body as its control net (drawn dashed, as a NURBS cage is), until it is baked.
- Moving cage points (Move, typed distances, inference) re-smooths the body in place; one undo step per move.
- Box select of cage points; Rotate and Scale turn and size the picked points about their middle (this also covers a NURBS cage: feature-map C "box select and turning of control points").

## Part 3: Creases and open cages

- An edge of the cage can be marked sharp; the smooth surface keeps a crease along it (the Catmull-Clark crease rules). A sharp corner where three sharp edges meet stays a point.
- An open cage (a single sheet, a box with no lid) smooths with its open edges kept as a boundary.

## Part 4: Insert edge loop

- Click an edge of a cage; a loop of new edges runs across the four-sided faces until it meets an n-sided one or comes back round. Slide it along before the click that places it.

## Part 5: Smooth a flat region into a patch

- Select a region of flat faces on a body and Smooth it: the region becomes a smooth patch that meets the faces around it tangent (G1) or with matching curvature (G2), picked in the window.

## Part 6: Cage edits across seams and on trimmed faces

- Moving control points on a face that meets others across a fill's seams moves the matching points on the other side, so the seam stays joined.
- A face cut from a larger surface (a trimmed face) can have its control points moved; the cut follows the surface.

## Part 7: Surfaces that come to a point

- Three-sided freeform faces (one side shrunk to a point) and poles (a ring of faces meeting at one point, as at the top of a sphere) can be made and edited without pinching or tearing.
