# Brief 69: Rendering

Status: **started** (parts 1 to 3 built 2026-12-22, parts 4 and 5a 2026-12-23; NOTES). Owner (2026-12-22): "We'll move onto Rendering after those", then "Start Rendering".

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

## Part 3: Lights and HDRI

- **Lamps:** Point, Spot and Area, as objects in the world. They change no geometry, and the viewport shows their outlines (View > Show > Lights hides those; the lamps still shine). Light shows in the Render View.
- **Placing one** (Render > Add Light): click what it should light, then click where the lamp goes. It lifts off the face or ground along its normal, goes to any point it snaps to, and takes a typed distance.
- **Every lamp aims at a point.** In Select, drag the lamp or its aim point; the lamp keeps pointing at it. The arrows lock an axis, Delete removes it, a right-click opens its menu.
- **Brightness 1** makes what the lamp aims at as bright as in the sun, however far off the lamp is, so a lamp looks right on a watch or a house. From there light falls off as in life.
- **Size** softens the shadows. A lamp shows in mirrors but not to the eye.
- **The sun** stays View Settings' sun: no second kind. The Lights window sets how bright it and the sky are in the render.
- **Sky image:** an HDR, EXR, PNG or JPEG panorama. It lights the scene and shows behind it (that can be turned off), with a turn and a brightness. It is scaled so 1 lights a flat white face as usual daylight does, whatever the file. Loading one turns the drawn sun off, as the image has its own. The image is aimed at, so its sun casts shadows without specks.
- **The Lights window** (Render > Lights…, and Environment…) is the light mixer: sky, sun and every lamp with its brightness, on and off, and Solo. Solo is for looking: it is not saved.
- **Kept in the file** (`lights.json`; older versions leave them out). Each change is one undo step.
- **MCP:** `list_lights`, `add_light`, `edit_light`, `set_environment`.
- **Tests:** a lamp's light on a floor against the sum, for each kind; an even sky image looks like an even sky; the image is the right way round; a bright spot in it lights without specks and as the sum says; the drag, the tool and undo; the file.
- **Out of this part** (part 5): IES profiles, colour by temperature, exposure, a see-through background and shadow catcher. Lamps in glTF, and lamps inside groups, are not planned yet.

## Part 4: The denoiser

- **What it does:** a picture of a few samples looks nearly finished: the grain is evened out while edges, shadows and images on faces stay sharp. It changes less and less as samples add up, and a finished picture hardly at all.
- **Our own, on the GPU** (DECISIONS #72), so it works the same on the web, on a Mac and on Windows, with nothing to install.
- **How:** each pixel is averaged with those around it that show the same surface and whose light differs by no more than their noise, over wider and wider rings. It knows each pixel's surface colour, direction and distance; clear glass and mirrors are looked through.
- **The switch:** Denoise in the Render View's title bar and in the Render menu. On to start with, remembered in the preferences. Switching never starts the picture again.
- **Save Image and the assistant's screenshot** give what the window shows.
- **Off costs nothing:** its memory is freed.
- **Tests:** pictures of 1, 16 and 512 samples against one of 1000; an image stays sharp, seen straight and through glass; switched off, the samples are back as they were.
- **Out of this part** (part 5, Render Settings): a strength setting, and choosing it apart for the final picture.

## Part 5: The rest of 1.16

In four slices, each usable by itself:

- **5a. Render Settings.** Below.
- **5b. The final picture.** Its own size (typed, or a multiple of the view), rendered in the background with progress and Cancel; PNG, JPEG and EXR; a see-through background and a shadow catcher; the passes (depth, normal, colour, and so on).
- **5c. The queue.** Several renders one after another, a history to compare, a turntable.
- **5d. Viewport shadows.** Cascades and edge shadows. Last: the owner said shadows are not important now (2026-12-08).

### 5a: Render Settings

A window at the side (Render > Render Settings…). Kept in the file, each change one undo step.

- **Quality:** Draft, Preview and Final, or samples (up to 4000) and bounces by hand. More samples carry on from the picture so far.
- **Denoise strength,** 0 to 100 %.
- **Exposure** in stops, **Warmth,** and the **Look:** Neutral (as in the viewport), Film (AgX) or Plain. They show the same light otherwise, so the picture does not start again.
- **Focus blur,** as a part of the picture's height, so it looks the same on a watch and on a house. **Pick Focus,** then a click in the Render View, says what is sharp; it stays sharp as you turn about the model.
- **Clay:** everything in plain grey.
- **MCP:** `set_render`.
- **Out of 5a:** a time limit and a noise limit, separate limits for each kind of bounce, f-stops and sensor sizes, ISO and shutter, glare and vignette.
