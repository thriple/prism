# Brief 65: View & Materials Polish

Status: **built** (parts 1 to 6) (2026-12-08, NOTES). Started 2026-12-08 (owner: "Go for Save Styles. Go for Profiles. Accurate X-ray is go"; earlier the same day: "we should do fog and ground options … Material stuff we should do").

Scope (owner, 2026-12-08):
- **In:** saved styles, profiles and points, accurate X-ray, fog and ground options, the material items, curvature comb settings.
- **Out:**
  - Shadow cascades and edge shadows ("Shadows aren't important right now"). They move to the Rendering row.
  - The time slider. It is dropped, because the timeline covers it.

The owner saw these as mockups first:
- `https://claude.ai/artifact/CBkpukcuEXQEn69wjfbufg`: styles, profiles, X-ray
- `https://claude.ai/artifact/MFNfWk6U1KVyGgGfV2Sruh`: combs

Read first:
- the PLAN row "View & Materials Polish" and PLAN 1.14
- `crates/prism-view/src/view_style.rs`, which holds `ViewStyle` and the presets
- `crates/prism-app/src/chrome/panels.rs` (`fn view`), the View Settings card
- `crates/prism-render`, for the profile pass and X-ray

## Part 1: Saved styles

- View Settings shows the styles as a gallery. There is a picture of a small sample model in each style, with its name under it.
  - The built-in styles come first: Default, Hidden Line, X-ray, Technical and Wireframe.
  - The document's own styles come after them.
- Changing any setting marks the style as changed ("● changed"). This mark lets you do one of two things:
  - **Update Style** writes the change into that style.
  - **Save as New Style** adds a style named "Style 1", "Style 2" and so on, and makes it the current style.
  - Updating a built-in style keeps the new version in the document under the same name. **Reset Style** returns it to the built-in one.
- A document style can be renamed and deleted. A built-in style can do neither.
- The styles are saved in the `.prism` file (settings key `styles`). This is not an undo step, the same as the rest of View Settings.
- Defaults:
  - The sample model is a small gable house, so faces, lines, profiles and X-ray all show.
  - Scenes will remember their style when Modes & Scenes is built.
- Test:
  - A style saved, changed and updated reads back from the file.
  - The changed mark follows edits, and goes away again after Update and after a pick.
  - Built-in styles refuse to be renamed or deleted.

## Part 2: Profiles and points

- Profiles on edges with three or more faces: such an edge is a profile when its faces turned toward the viewer do not all lie on one side of it.
- A profile that sits behind other faces is drawn as a plain hidden line, never heavy. This uses the id buffer.
- The points of faded groups, which other groups fade to while you edit one, are drawn faded too.

## Part 3: Accurate X-ray

- In X-ray, a Sorting setting offers **Fast** (faces sorted by depth, as today) and **Accurate** (order-independent: weighted blended transparency, which works on the web without extra GPU features).
- The default is Accurate.
- Test: two faces that cross give the same picture from both sides.

## Part 4: Fog and ground

PLAN 1.14's ground and sky:
- the ground colour and its opacity
- whether the model shows below the ground
- a sky gradient and a horizon colour
- distance fog: on or off, with a start and an end

These are saved per style.

## Part 5: Materials

From `docs/feature-map.md` rows 111 and 112:
- A cylinder's texture turns with it.
- Textures can be placed on a patch.
- Position Texture works on curved faces, with pins on more than one face and typed values.
- Image thumbnails show in the Materials window.
- Purge Unused counts images.
- See-through faces are sorted per triangle.
- Textured batches are kept between rebuilds.

## Part 6: Curvature comb settings

- Comb scale and comb density.
- Combs on the sides of faces and on the lines inside them.
- Zebra stripe width and direction.
- These are saved per style.
