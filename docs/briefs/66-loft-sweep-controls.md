# Brief 66: Loft & Sweep Controls

Status: **built** (parts 1 to 4 on 2026-12-08 and 09, parts 5 and 6 on 2026-12-10; NOTES). Owner: "continue to Loft & Sweep Controls" (2026-12-08).

Scope: the PLAN row "Loft & Sweep Controls", `docs/feature-map.md` rows B and C (loft styles, end conditions, guide curves, rails, start points, live loft, Sweep twist and scale, caps, closing chains, cusps).

The owner saw the controls as a mockup first (the curve-tools mockup: loft card with Style, Tension, Start and Finish ends, "Show other styles as ghosts"; Sweep with twist, scale, caps and an upright rail).

Read first:
- the PLAN row and PLAN 1.4 (loft)
- `crates/prism-ops/src/sides.rs` (`Preset`, `loft_surface`, `made`)
- `crates/prism-tools/src/session/lofting.rs` (the Loft tool) and `crates/prism-app/src/chrome/loft.rs` (its window)
- NOTES "Loft Tool (brief 34)" and "Tool pass part 1 (brief 41)"

## Part 1: Styles, tension and ghosts

- The window's Smooth / Straight pair becomes a **Style** row:
  - **Normal**: smooth through every section, spaced by how far apart the sections are (the loft as it was).
  - **Loose**: the sections pull the surface like control points; it passes through the first and last only. The middle sections stay as curves.
  - **Tight**: smooth, but hugs each section more closely between them.
  - **Straight**: flat bands between sections.
  - **Uniform**: smooth, spaced evenly whatever the gaps between sections.
- **Tension** (0 to 100, 50 by default) tightens (more) or loosens (less) a smooth style between sections. It does nothing for Loose and Straight, and the slider is greyed then.
- **Show other styles as ghosts** (on by default): the other styles show as faint dashed lines over the preview, and over the last loft while a style can still change it.
- As before, a style or tension changes the last loft in place, one undo step. Styles and tension only shape a loft through three or more sections.
- Defaults:
  - Normal at tension 50 is exactly the old smooth loft, so old files and journals replay the same.
  - Tension works by pulling a row halfway between each pair of sections toward (or away from) the straight band, then fitting smoothly through the sections and those rows. It keeps the surface smooth (no crease at a section).
  - **Developable** waits for a later part: a true developable strip needs its own fitting. The window does not offer it yet.
- Test: each style passes (or, for Loose, does not pass) through the middle section; tension moves the surface between sections and not at them; old `straight` presets read back; the ghosts show and hide; the window changes the last loft.

## Part 2: End conditions

- Start and Finish each pick **Free**, **Tangent** (to the faces the section bounds) or **Curvature**, with a weight.
- In the viewport an arrow at each end shows the direction; dragging its tip sets the weight.
- Defaults (2026-12-08):
  - Tangent leaves along the face the section bounds, square to its edge, away from it. Where the section bounds several faces, the one it leaves most nearly toward the next section. Where it bounds none: square to a closed flat section, else square to the section toward the next one.
  - Curvature also bends as that face bends there (none for a free section or a flat face).
  - Weight 1.0 makes the loft leave about as fast as its length; 0.1 to 3.0.
  - Ends shape a loft through two sections whatever the style, and through more in a smooth style (not Loose or Straight).
  - The direction along a curved section is fitted to it (exact at its control points' Greville points), so tangency is within a small angle between them, as Loft's other fits.

## Part 3: Start points and guides

- A blue dot on each closed section is its start point; dragging it along the section untwists the loft.
- Dragging across the surface adds a guide curve that the loft must pass through.
- Defaults (2026-12-08):
  - A drag on the last loft (not on an edge, dot or arrow) pulls that spot, in the plane through it square to the view. The loft is fitted through a row across it there, moved by a smooth bump a quarter of the sections' length each way, so the spot goes exactly where it was dragged. Several pulls add up; "Clear" in the window takes them out. Each is one undo step with the loft (it is made again in place).
  - A Straight loft through three or more sections, and a Loose one, are not pulled.
  - Rails and a spine move to part 5: they steer sections the way Sweep's upright rail does, so they are built with it.

## Part 4: Live loft and closed lofts

- After a loft, moving a section updates the surface until the loft is exploded.
- A closed loft runs from the last section back to the first.

## Part 5: Sweep, caps and closing chains

- Sweep: twist along the path, scale at the end, keep the profile upright (rail). **Built (5a, 2026-12-10):** the Sweep window; upright keeps the blue axis up (no rail curve yet). NOTES.
- Loft: a rail or a spine picked to steer the sections (moved from part 3). **Built (5b, 2026-12-10):** the last curve picked, Steer in the Loft window. NOTES.
- Caps on lofts and the pipe.
- The closing-edge hint finds a chain of several runs; thin corners at cusps.
- **Built (5c, 2026-12-10):** Caps toggles in both windows; the hint follows a smooth chain through branches; sides meeting in line are filled as one. NOTES.

## Part 6: Extrude a curved face

- A curved face extruded straight or along a path into a solid, from the same card.
- **Built (2026-12-10):** select a freeform face and a path, then Draw > Surface > Sweep; the Sweep window changes it. NOTES.
