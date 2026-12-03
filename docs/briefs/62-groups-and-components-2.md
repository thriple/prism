# Groups & Components 2: glue, openings, and the leftovers

**Goal.** A window or door component sticks to a wall, slides along it, and cuts its own opening through it, and you can always tell beforehand whether it will glue. The leftovers of the first two Groups & Components chunks are closed. A small library lets you place components kept in other files.

**Read first:**
- PLAN 1.2 (Components), DECISIONS #20, #22, #23;
- NOTES "Groups & Components (part 1)", "(part 2: components)", "Group Axes", "View Settings 2";
- `docs/feature-map.md` C (the rows for this chunk);
- `crates/prism-doc/src/assembly.rs`, `crates/prism-tools/src/session/groups.rs`, `crates/prism-app/src/chrome/components.rs`.

Built in three parts, each tested, documented and pushed on its own.

## Part A: Glue to and Cut opening

- **What a component glues to** is part of its definition: *Nothing* (the default), *Any face*, *Horizontal faces*, *Vertical faces* or *Sloped faces*. **Cut opening** is a second setting of the definition, available when it glues. Both are set in Entity Info and in the Components window.
- **The glue plane** is the component's own red-green plane (its axes, Group Axes). What lies on that plane faces the face it is glued to.
- **Placing and moving.** With the Move tool (and when placing from the Components window), a component that can glue, held over a face it may glue to:
  - shows a small **glue sign** at the cursor (a magnet badge in the accent colour) before you click. No sign, no glue (DECISIONS #23);
  - lies flat on that face: its red-green plane on the face, its blue axis along the face's outward normal, keeping its turn about the normal;
  - is glued when placed. A glued instance remembers the face (by its stable id, in its parent's context).
- **A glued instance slides on its face.** Move keeps it in the face's plane; arrow keys and typed distances work as on that plane. Dragging it off the face onto another face it may glue to moves it there. Dragging it into empty space unglues it (the sign goes away first).
- **Moving the face moves what is glued to it.** Push/Pull, Move or Rotate of the face carries its glued instances along. Erasing the face unglues them.
- **Cut opening.** A glued instance whose definition cuts an opening cuts a hole in the face it is glued to, the shape of its **opening outline**: the outer loop of the definition's faces lying in its glue plane (for a window drawn as a frame, the frame's outside). The hole is **real geometry** of the host face, made by the same command that places or moves the instance, so Push/Pull, Model Health and export all see it. Moving the instance moves its hole in the same step. Unglue, Erase or Explode of the instance: Unglue and Erase close the hole again; Explode keeps it. A hole that would cross the face's edge is refused with a plain message ("The opening runs off the wall"), and the instance stays where it was.
- **The toggle.** Right-click menu and Edit menu: **Glue Components** (on by default). Off, nothing glues and no sign shows; instances already glued stay glued.
- **Files:** the definition's glue settings and each instance's glue face are saved; older files open with nothing glued.

## Part B: The leftovers

- **Explode selects what it exploded** (its loose geometry and the groups that were inside it).
- **Arrays of groups:** `x3` and `/4` typed after a Move copy repeat the copied groups and components too, not only loose geometry (component copies stay linked).
- **The Eraser over closed groups:** dragging the Eraser across a closed group or component erases it, as Delete does (one step for the whole drag, as for edges). Shift hides it instead.
- **Hiding loose faces and edges:** Hide (Edit menu, right-click) works on loose faces and edges as it does on groups: hidden ones are not drawn, picked or snapped to, and Show Hidden draws them as ghosts. Unhide Last, Unhide All and Unhide Selected work on them. Hidden stays free (PLAN 1.14).
- **Unhide Selected** shows something hidden by its tag by showing it in spite of the tag (a per-object override), and says so in the status bar.
- **Picking a ghost inside a visible group** (Show Hidden on) selects the ghost when the group is open, and the group when it is closed.
- **Paste reuses definitions:** a component pasted into the document it came from (or one holding the same definition) places a new instance of that definition instead of a copy with a new name.
- **The Components window places instances:** drag a component's row into the viewport, or click Place, to place a new instance on the Move tool's terms (gluing included).
- **The Outliner:**
  - drag rows to move groups and components into another group, or out to the top (one undoable step each; Make Group's rules apply, so a group cannot be dropped into itself);
  - a search field that keeps the rows whose name matches, with their parents shown;
  - filters: components only, hidden only, by tag.

## Part C: The components library

- **Window > Components** gets a second tab, **Library**: the components found in the `.prism` files of library folders.
- **Folders:** one per user to start, `Documents/Prism/Components` (made on first use); more can be added in Preferences. Each file contributes its top-level components (by name) with a thumbnail made when the file was saved.
- **Place** from the library copies the definition (and the materials it uses) into the document, and places an instance as in Part B. Placing the same library component again reuses the copy already in the document.
- **The web build** has no folders: the Library tab offers to open a `.prism` file and lists its components for this session.
- **Save as Component…** (right-click on a component) writes it as a file into the library folder.
- Files are read only through the normal file reader (no code runs), and a file that does not open is listed greyed with the reason.

## Out of scope
- GPU instancing (Performance & Scale).
- Dynamic components (attributes, formulas), online libraries, Make Component's "replace selection" option.
- Glue to curved faces: glue needs a flat face for now (a plain message says so).

## Tests
- **Part A:** a component glued to a wall slides along it and stays in its plane; a sloped-only component does not glue to a wall; the toggle off stops gluing; Push/Pull of the wall carries a glued window; Cut opening makes a hole that moves with the window, closes on Erase and stays on Explode; the hole refusal; undo and redo exact; file round trip and an older file; the glue sign shows in a session test before the click.
- **Part B:** one test per bullet, in prism-tools session tests (Explode selection; `x3` of a group and of a component; the Eraser drag; hide and unhide loose faces with Show Hidden; Unhide Selected on a tag-hidden object; ghost picking; paste reuse; Outliner drag, search and filter).
- **Part C:** library listing from a folder of test files (one broken), placing twice reuses the definition, Save as Component round trip; the web path lists an opened file.
- Golden case: `docs/acceptance/` gets a glued window cutting a wall.

## Acceptance
- [ ] A window component glued to a wall cuts its opening and slides along it (PLAN 6.0's check).
- [ ] You can see before clicking whether a component will glue, and gluing can be switched off.
- [ ] The leftovers in `docs/feature-map.md` C marked for this chunk are done.
- [ ] The library places components from other files.
- [ ] PLAN 6.0 updated, NOTES lists what is left, DECISIONS #42/#43 updated (Cut opening edits geometry).

## Open questions (defaults used until the owner decides)
- **Is the opening real geometry or only drawn?** Default: real (above). SketchUp only draws it; real geometry means Push/Pull and export see the hole, at the cost of the wall's face changing when the window moves.
- **Library folder:** default `Documents/Prism/Components`, more in Preferences.
- **Glue sign:** default a small magnet badge at the cursor in the accent colour.
