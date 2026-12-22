# Brief 69: Rendering

Status: **started** (parts 1 and 2 built 2026-12-22; NOTES). Owner (2026-12-22): "We'll move onto Rendering after those", then "Start Rendering".

Read `CLAUDE.md`, PLAN 1.16, 4 (materials, GPU compute), 4.1 and 6.0a, and `docs/research/risks.md` items 1 and 3 first.

## How it opens (DECISIONS #68)

The mode switcher (Modes & Scenes) comes later, so rendering needs no mode: **Render > Render View** opens a window over the viewport, and you go on modelling beside it. It follows the viewport's camera and the model as they change. When modes exist, the Render mode opens the same window.

## The parts

The split in PLAN 6.0a, with the path tracer moved into part 1 (a render view with nothing behind it could not be tried).

1. **Render View and the path tracer.** Below.
2. **Materials.** Emission, glass and refraction, clear coat, bump; the settings in the Materials window.
3. **Lights and HDRI.** Point, spot, area and sun lights as objects, an HDRI file, the light mixer.
4. **The denoiser.**
5. **The rest of 1.16.** Render Settings and presets, final size, depth of field, view transforms, passes and EXR, the queue; the viewport's shadow cascades and edge shadows.
6. **The Blender bridge,** out of process (Blender is GPL).

Each part's section is written just before it is built.

## Part 1: Render View and the path tracer

- **The window:** Render > Render View. It can be moved and resized, keeps the viewport's shape, and has the sample count, Pause and Save Image (PNG).
- **It is live:** moving the camera starts the picture again at once; an edit starts it again when the edit is done. The picture sharpens until 512 samples, then the program rests.
- **What it shows:** what the viewport shows (hidden things left out, section cuts kept) without lines or tools. Materials with their colour, image, roughness, metalness and opacity; Default faces in the style's front and back colours; smooth curved faces; the ground while the style shows it.
- **Light:** the sun or the default light, and the sky, from View Settings, with its light and shade sliders. Soft shadows and light bouncing between faces.
- **The tracer:** WebGPU compute in `prism-render`, from the same triangles the viewport draws. The same scene, camera and sample count give the same picture.
- **The interface stays quick:** each frame traces only as many pixels as the last frames had time for.
- **Closed costs nothing:** closing the window frees its GPU memory.
- **Without WebGPU compute** (an old browser or GPU) the window says so, and the rest of Prism works as before.
- **MCP:** `run_action` opens it; `screenshot` takes `render: true` for its picture.
- **Tests:** the triangle tree against testing every triangle; a white ball in an even white sky vanishes (no light made or lost); the shadow falls where it should; the same render twice is the same.
- **Out of this part:** everything listed under parts 2 to 6.

## Part 2: Materials

Each setting is a slider in the Materials window, shows live in the Render View, is one undo step per drag, and is kept in the file. A material that uses none of them is stored as before (no new schema: older versions leave them out).

- **Glass:** light goes through and bends (its index, 1.5 to start). A closed shape made only of glass is solid and bends light; any other glass face (a window in a wall) is a thin pane and lets it straight through. Roughness frosts it. Raising Glass from nothing sets roughness to 0, so it starts clear. The colour tints what passes, and the shadow. The viewport draws it see-through.
- **Glow:** the face gives light, in its own colour or image or in a colour you pick. 1 is as bright as white in the sun. Small bright faces light the scene without specks (they are aimed at, like the sun).
- **Clear coat:** a second shiny layer, with its own roughness.
- **Bump:** relief from the material's image, or from a bump image of its own (white is high). 100 % is 5 % of the image's width.
- **Export:** glTF carries glass, index, glow and coat (Khronos' extensions) and bump as a normal map, and reads all but the normal map back. OBJ carries glow.
- **MCP:** `get_model` lists them; `edit_material` changes any setting of a material in one undo step.
- **Tests:** a clear glass ball in an even sky vanishes, solid and thin; a small lamp lights a floor as the sum says; bump leans the light the right way; which glass is solid; the file and glTF keep every setting.
- **Out of this part:** colour that deepens with thickness, normal-map images, roughness and metalness images, lamps as objects (part 3).
