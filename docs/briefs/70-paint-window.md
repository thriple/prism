# 70: Paint (the selection, and one window for materials)

Status: **built (2026-12-23), all five parts.** The owner said yes to the mockup and asked for colour in the section icons. What was decided along the way: DECISIONS #76.

**Goal.** Paint what is selected in one click, and make colours, metal, glass, glow and iridescence in one small floating window whose swatches belong to the app.

**Read first:** brief 28 (materials), brief 69 part 2 (glass, glow, coat, bump), DECISIONS #69 and #75, `docs/ui-kit/components/DockPanel.tsx`.

## The owner's requests (2026-12-23)
Paint on a selection paints all of it. A colour selector with CMYK, RGB and HSB sliders and hex. A larger result swatch that can be dragged into the swatches; the swatches editable, saved in the app, exported and imported as a set. A floating pop-out with metalness, roughness, roughness scale and metal colour. Simple ways to make glass, iridescent tints and a glowing paint. Icons for the sections, as in the kit's Dock Panel.

## Part 1: paint the selection (built)
- A plain click on a selected face or group paints every selected face (the side seen under the cursor) and every selected group, in one undo step. The hover preview shows all of it.
- A selected group changes on every face, also faces and groups inside it with a material of their own. A locked group inside, and a component also placed outside the selection, keep their own.
- A click on something not selected, and Ctrl, Shift and Alt, work as before. So does a click on a group that is not selected: only its Default faces change.

## Part 2: the window, colour and swatches
- One floating window, **Paint**, in place of the Materials card. It stays open while painting (the kit's panel closes on a click outside; this one must not).
- Always visible: the result as a larger swatch, and the swatches. Below them the kit's Dock Panel row of icons: Colour, Metal, Glass, Iridescent, Glow. The icons are in colour. They are pages of one material, not kinds, so they combine; a dot marks each one in use. A sixth, More, has opacity, clear coat, textures and bump.
- Colour: CMYK, RGB or HSB sliders and a hex box. CMYK is the plain formula, not a print profile.
- Swatches: today's colours to start with, saved in the app. Drag the result onto the row to add one, onto a swatch to replace it; right-click to edit, replace, duplicate or delete (rename: edit it, change the name, Update Swatch). A swatch is a whole material. Painting copies it into the document, so changing a swatch later does not change what is painted.
- Export and import a set as one file, images included. Import adds to the swatches.
- The document's own materials, textures, opacity, clear coat and bump stay reachable in the same window.

## Part 3: metal and the ball
- The result and the swatches are drawn as a small lit ball, so metal and glass can be told apart.
- Metal: metalness, metal colour, roughness and roughness scale, with steel, gold, copper and aluminium to start from.
- Roughness scale (assumed): the size of the grain in the surface, from fine satin to coarse hammered. New in the tracer.

## Part 4: glass and glow
- Glass: one click makes clear glass in the colour chosen; then Tint, Frost and Bends light.
- Glow: one Brightness slider, in the paint's own colour.

## Part 5: iridescence
- New in the tracer: a thin film over the surface, over paint, metal or glass. Two sliders: Strength and Tint shift. glTF carries it (KHR_materials_iridescence).
