# Brief 69: Rendering

Status: **started** (part 1 built 2026-12-22; NOTES). Owner (2026-12-22): "We'll move onto Rendering after those", then "Start Rendering".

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
