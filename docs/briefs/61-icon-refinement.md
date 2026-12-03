# Brief 61: refined icons with colour (built 2026-12-03)

Owner, 2026-12-03: "we also need more refined icons, make a plan on how you
would refine them, adding color too. Perhaps the toolsets would have a
shared color palette."

## Where the icons are today

- About 150 icons, one per action, written as small SVG snippets in
  `crates/prism-app/src/actions/table.rs` (taken from the prototype) and
  turned into polylines by `crates/prism-ui/src/icon.rs`.
- Every icon is drawn the same way: a single 1.7-unit stroke in a 24-unit
  box, in the ink colour, with no fills. The dock draws them at 22 px.
- The result reads as thin and samey: at 22 px many icons are a tangle of
  similar curves (Loft, Loft Tool, Sweep and Revolve look alike), and
  nothing tells the toolsets apart except where the icons sit.

## The plan

### 1. One icon language

- **Two tones.** The outline of the object is drawn in ink. The one part the
  tool makes or changes is drawn in the toolset's colour: the face Push/Pull
  moves, the new line, the path a sweep follows, the cut a boolean makes.
  You can tell what the tool does from the coloured part.
- **A soft fill.** The main shape can get a faint fill in the toolset's colour
  (about 20% opacity), so icons have some body and are not just wire.
- **A cleaner stroke.** The same 1.7 weight, with round caps and joins.
  Straight lines land on whole or half pixels at the dock's 22 px size so
  they stay crisp. No more than four strokes per icon, and no detail smaller
  than 2 units.
- **The same view everywhere.** 3D objects are drawn in one shared
  three-quarter view, so a box looks like the same box in every icon. Flat
  tools (Line, Rectangle) are drawn flat.

### 2. One colour per toolset

Each dock group gets one colour. All the colours have the same lightness and
strength on the dark surface, so no group shouts. Proposed (to be tuned in a
picture):

| Toolset | Colour | Why |
|---|---|---|
| Principal (Select, Erase, Paint) | ink only | always there, stays quiet |
| Draw | warm amber | marks being made |
| Edit | coral | changing what is there |
| Construct (tape, guides, dimensions) | mint | guides and measures |
| Camera | muted grey-blue | not an edit |
| View | violet | how it looks, not what it is |
| Shapes | pink | new forms (revolve, loft, sweep) |
| Copy & place | sky blue | where things go |
| Solid | orange-red | booleans cut and join |
| Fabricate | lime | making it real |

- The accent cyan (`#02ceff`) is left out of this table on purpose: it still
  means selected, focused or the active tool, so a toolset colour must never
  look like it.
- Colour is never the only cue: each group still has its own place on the
  dock and its own shapes, so the icons work for colour-blind users. The
  colours will be checked against the common colour-blind types.
- The colours become tokens in the theme layer (`prism-ui/src/theme.rs`,
  `color::TOOLSET_*`) and are added to `docs/UI-STYLE.md`.

### 3. States

- **Normal:** two tones, as above.
- **Hover:** the ink brightens a little.
- **Active tool:** unchanged, plus the cyan dot it has now.
- **Greyed out:** everything muted, with no colour, so colour also tells you
  a tool is available.
- **Menus and command search:** the same icons, drawn smaller and with the
  colour toned down, so lists stay calm.

### 4. What the drawing code needs

- `icon.rs` learns two marks in the SVG snippets: `class="tint"` (draw this
  in the toolset's colour) and `class="fill"` (fill this closed shape
  faintly). Closed paths are filled as triangulated meshes, so icons stay
  vector and sharp at any size and on high-resolution screens.
- The toolset of each action comes from the dock table, so the colour is
  never written twice. An action with no dock place takes its menu's
  toolset, or ink.
- No new dependency is needed.

### 5. How it gets done

1. **A contact sheet first.** A test renders every icon at 22 px and at
   44 px onto one picture, grouped by toolset, as they are now. This is the
   "before".
2. **A sample set.** Redraw eight icons across four toolsets (Line,
   Rectangle, Push/Pull, Move, Tape Measure, Loft Tool, Union, Section) in
   the new language and colours. **Show the owner the before and after
   before anything else is redrawn**, and tune the palette there.
3. **Redraw by toolset,** most-used first: Draw and Edit, then Construct,
   Shapes, Solid, Copy & place, Fabricate, then View and Camera, then menu
   only actions. Each batch comes with a contact sheet.
4. **Tests:** every action on the dock or in a menu has an icon; every icon
   parses; every `tint` icon belongs to a toolset with a colour; the contact
   sheet is kept as a screenshot test, so an icon that breaks shows up.
5. **Docs:** the icon rules and the palette go in `docs/UI-STYLE.md`.

### 6. Rules that still hold

- Prism draws its own icons. Nothing is copied from SketchUp, Blender or
  another app's icon set. An outside icon set is used only if its licence is
  on the allowed list (`CLAUDE.md`).
- The kit's look (Motion Kit, Soft glass, dark) stays: the icons sit on the
  embossed buttons as they do now.

## The owner's answers (2026-12-03)

1. **Colour on the whole icon where that suits it,** else on the part the
   tool changes (two tones). The soft fill and the tinted strokes can both
   be the toolset colour on a simple icon.
2. **Colour only on the toolbar docks.** Menus, context menus and command
   search keep the ink icons.
3. **As many or as few colours as look good:** each toolset has one
   dominant colour by quantity; a second accent inside an icon is fine.
   The table in section 2 is the starting point, tuned in the sample.

These replace the defaults in section 3 ("Menus and command search" now
stay ink).

## Built (2026-12-03)

The owner approved the sample ("I love the new icons!"). All 66 dock icons
are redrawn in the new language (`sheet.html` / `sheet.png` here; the dock in
the app: `dock-in-app.png`). `prism_ui::icon` reads `stroke="t"`, `fill`,
`fill-opacity`, `opacity` and `stroke-opacity`; the toolset colours are
`theme::color::TOOLSET_*`; the dock passes each button its toolset's colour.
Menus and search keep ink. The rules are in `docs/UI-STYLE.md`, "Tool icons".
Not done: a pixel screenshot test of the contact sheet (the tests check that
every icon parses and carries its toolset's colour); colour-blind check of
the palette by tool.
