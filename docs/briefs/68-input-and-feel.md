# Brief 68: Input & Feel

Status: **built** (2026-12-22, all 7 parts; NOTES). Waiting for a person to try it, above all on a Mac. Owner (2026-12-22): "let's jump to Input & Feel and do Feel Panel, Smarter Guides, angle guides, Mouse and navigation, then Menu access, double clicks, tool hint panel. Scrap the rest for now. We'll move onto Rendering after those."

Read `CLAUDE.md`, PLAN 1.6, 1.12 and 5.1, briefs 33 and 38 (Smart Guides, Angle Guides), and `docs/feature-map.md` first.

**Out of this chunk** (owner, "scrap the rest for now"): pen and tablet input, the Blender and Fusion keymap presets, the printable cheat sheet, Walk collision. They wait in the plan's last row, Input & Feel 2. Brief 67 (Cage & Subdivision) pauses after its part 2.

## Part 1: Feel Panel

- Help > Developer > Feel Panel opens a side window with the feel sliders, live while you work in the viewport: pick aperture, snap release, hover wake, Ease zoom, and Reset. The same values as Preferences, so a change in one shows in the other.

## Part 2: Smart Guides

- **Chains:** the equal gap is shown between every pair of neighbours in the row that has it, not only one pair, and the space between two neighbours further along the row counts too.
- **Equal sizes** in Scale match across axes: a width can match a neighbour's height.
- **Copies** (Move with Ctrl) count the original as a neighbour.
- **Behind faces:** the part of a guide hidden by the model is drawn faint.
- **Labels** never sit on top of each other.
- **View Settings** gets the switch for the guides.

## Part 3: Angle Guides

- **Curved edges** take part: an arc or curve by the directions at its two ends and by the line between them.
- **Move:** moving along the direction of a neighbour's edge snaps to it.
- **Line:** the segment being drawn turns parallel or square to nearby edges without waking them first.
- **Scale:** scaling on some axes only snaps when a sloped edge comes parallel to a neighbour's edge.

## Part 4: Mouse and navigation

- Preferences > Mouse and Navigation: which button (with Shift or Ctrl) orbits, pans and zooms; invert the wheel; zoom and orbit speed; what a two-finger scroll does (pan, orbit or zoom). DECISIONS #4 stays the default.
- With the right button bound to navigation, a right-click that does not drag still opens the menu.

## Part 5: Menu access

- F10 opens the menu bar; the arrows, Enter and Esc then work as they do now. Alt is not used: a tap of Alt is Push/Pull's new loop.
- On a Mac the menus are in the system menu bar at the top of the screen, built from the same registry.

## Part 6: Double-clicks

- A press counts from when the button went down, not from when a slow frame got to it.

## Part 7: The tool hint panel's pictures

- A small picture for each tool, drawn by the app in the theme's colours (no image files), showing what the clicks do.
