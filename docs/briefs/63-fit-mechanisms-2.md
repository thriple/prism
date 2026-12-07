# Brief 63: Fit & Mechanisms, the rest (parts 2 to 5)

Status: **approved** (2026-12-07). Answers: all as the defaults. Parts 2, 3 and 4a built 2026-12-07 (NOTES); part 4 is split in two (4a: the modifier on groups and components; 4b: on faces, kerf and dog-bone on DXF/SVG, minimum feature). Part 1 (Hinge and Slide) is built (brief 53). This brief covers the rest of PLAN 1.15, in four parts, each a release. Kept simple: each part does one thing, with defaults below for every open choice.

Read first: PLAN 1.15; brief 53 (how joints, their gizmo and the island work); `crates/prism-doc/src/assembly.rs` (`Joint`, `JointKind`); `crates/prism-tools/src/session/joints.rs`; `crates/prism-ops/src/boolean.rs` (Intersect, used for collisions).

## Part 2: Ball and Fixed joints

- **Ball:** rotate about a point. Made like a Hinge (pick two parts, then a point with the inference: a sphere's centre, a point, an edge's end). Rotate on one part turns it about the point, any axis. Limit: an optional cone (the most it may tilt from where it was made), dragged on the gizmo like a Hinge's bound, typed exactly in the island. Twist limit: left out unless asked.
- **Fixed:** two parts locked together. Moving, rotating or scaling one moves the other with it. No limits, no axis; the gizmo is a small clasp between them.
- **Chains:** a part joined to a part joined to a third (a tree) moves its children with it. Closed loops (a four-bar linkage) stay out, as PLAN 1.15 says.
- GLB export carries both, like Hinge and Slide (brief 50b).

## Part 3: Sweep Motion Range

- Select a joint (or one of its parts), then **Tools > Sweep Motion Range**. The part runs through the joint's whole range (a Hinge's or Ball's limits, a Slide's range; a joint with no limit: one full turn, or is refused for a Slide), shown as it goes, a piece at a time with Esc to stop (DECISIONS #48).
- It reports the first position where the parts collide (their solids overlap: Intersect gives a volume) and the smallest gap over the whole sweep, both in the island, with "Go to" buttons that pose the part there.
- Steps: 1° for turns, 1/100 of the range for slides, then narrowed down to the tolerance where a collision starts.
- A Hinge with no limit is swept both ways from its zero, and the first collision each way is reported (a steering hinge: where its limits should go).
- Only the joint's two parts are checked against each other, and against anything else in the same open group.

## Part 4: Tolerance modifier and profiles

- **Machine and material profiles** saved in the file: name, kerf, tool diameter, clearance, shrink. Three to start: "Laser, 6 mm ply" (kerf 0.15 mm), "CNC, 3.175 mm bit", "FDM print" (clearance 0.2 mm). Editable in a small window.
- **The modifier** on a group, component or face: Clearance fit, Press fit, Kerf / tool compensation, Inside corner relief (dog-bone), Shrink. The drawn model never changes; the modifier is applied to the copy made on export (STL, 3MF, DXF/SVG), and **View > Show Compensated** shows that copy.
- Minimum feature: flagged in Model Health, not changed.

## Part 5: Fit Helper and Check Fit

- **Fit Helper** (a Model Health-style list, on the selection): pegs in holes, tabs in slots, parts touching with no gap, overlaps, gaps tighter than the profile allows, holes smaller than the tool, inside corners sharper than the tool. One click puts the right modifier on the right side (the hole or slot side gets the clearance).
- **Check Fit** colours faces by their gap to the nearest other part: red overlapping or touching, amber tighter than the profile, green in range.

## Questions for the owner (defaults used until answered)

1. **Order:** parts 2, 3, 4, 5 as listed (mechanisms first, for the Beverly vehicles)? *Default: yes.*
2. **Ball twist limit:** leave out? *Default: left out.*
3. **Fixed joint vs a group:** Fixed keeps two parts separate (each its own component, each exported as its own node) but moving together. Is that wanted, or is grouping them enough? *Default: build it; it keeps parts apart for export and Sweep.*
4. **Sweep with no limit on a Hinge:** one full turn? *Default: yes.* Owner asked about axles (a wheel's built-in axle is a Hinge with no limit). One turn is an axle's whole range: every pose repeats after 360°. A wheel's built-in axle is not swept (owner: its rolling is obvious). The useful case is a wheel on a steering Hinge the user makes: Sweep finds where the wheel first hits, each way, which is where its steering limits go.
5. **Profiles:** the three starting presets above? *Default: yes.*

## Tests (each part)

- Part 2: a Ball joint turns its part about the point and stops at the cone; a Fixed pair moves as one; a chain moves its children; undo, redo and a file round trip keep every field.
- Part 3: a door hinged into a frame collides at the angle worked out by hand; a piston's smallest gap in its housing is the gap drawn; Esc stops a sweep and changes nothing.
- Part 4: a 10 mm peg's exported copy with 0.2 mm clearance is 9.8 mm and the drawn one still 10 mm; a laser outline is offset by half the kerf on the right side; a dog-bone at an inside corner smaller than the bit.
- Part 5: a peg in a hole is found and its fix puts the clearance on the hole; Check Fit colours a touching pair red.
