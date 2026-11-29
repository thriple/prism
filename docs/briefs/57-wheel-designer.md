# Wheel Designer (owner request, 2026-11-29, a detour like brief 53)

**Goal.** Design a tire tread flat, as if the tread were cut off the tire and laid out as a rectangle, then see it live on a tire. A Wheel Designer window takes a group or component as the tread and wraps it onto a standard tire. You set the tire's width, radius, roundness and pressure (the side walls squash). Editing the flat tread updates the tire. The centre is a blank disc (no hubcap). Prism bakes a normal map for games. The finished wheel is a component with its own hinge: listed in the Components window, placeable, saved in the `.prism` file, and readable by Beverly through GLB.

**Why it fits.** Most of the parts exist already:
- exact surfaces of revolution (`prism-geom` `Revolution`, `Torus`, `Cone`);
- the Bend deform and its NURBS refit to tolerance (brief 51 part 7, DECISIONS #40);
- Hinge joints (brief 53);
- images stored in the document (brief 28);
- a PNG writer (`prism-app/src/mcp/image.rs`);
- GLB export with materials and textures (briefs 35 and 50).

Missing: placing a component from the Components window; joints in GLB; a normal-map slot on materials.

## Design decisions (defaults; say so if any should be different)

- **The tread is the owner's own component, laid flat.** It sits in the model like any other component. Its axes say how it is read: x across the tread, y along the tire's rolling direction (one pitch, the repeating length), z up out of the tread. The base is z = 0. A group handed to the window is made into a component first, so the wheel can link to it.
- **The tire body is a revolved profile, kept exact.** The cross-section is made of lines and arcs: the crown (tread band), the shoulders, and the side walls down to the rim. Its faces are revolution surfaces (torus, cone, cylinder), not a mesh. Parameters:
  - outer radius;
  - width;
  - rim radius (the hole is a blank disc on each side);
  - roundness (0 is a flat crown with sharp shoulders, 1 a fully round crown);
  - pressure.

  The default size is a 205/55 R16 car tire.
- **Pressure squashes in two ways.**
  - (a) The side walls bulge all the way round and the radius drops a little. This only changes the profile, so the tire stays exact and round.
  - (b) A flat contact patch at the bottom, with the side walls bulging most there. This is a new Squash deform, refit as NURBS within tolerance (DECISIONS #40). It is refused, with a plain reason, if it is too tight to fit.

  Default: (b) stays at the bottom in the world while the wheel turns in Prism. The game export uses (a) only, since a flat spot baked into a spinning game mesh would turn with it.
- **Wrapping is a deform: one pitch wrapped, then repeated.** A flat point (x, y, z) maps to the crown surface at (x across, y around), lifted z along the surface normal. This is a cross bend for roundness plus a bend round the axle, fit within tolerance.
  - **One copy, many instances:** only one pitch is wrapped. It is placed as N instances turned round the axle, so an edit re-wraps one pitch, not the whole tire.
  - **Pitch count:** N is round(circumference / pitch length) by default and can be changed. The pitch is stretched to fit exactly, and the window shows the stretch as a percentage.
  - **Width:** the tread is stretched across to the crown's width.
  - **Height:** the relief height is kept real (not scaled).
  - **Contact patch:** pitches in it get their own squashed copy.
  - **Seam:** a pitch whose two ends don't meet is warned about, not refused (brief 54).
- **The tread sits on the crown as separate pieces,** not merged into the tire body. This keeps it live and quick. Edit > Bake Features turns the wheel into one plain solid.
- **Live link.** The wheel's definition stores the tread component's definition id. Any committed edit inside the tread re-wraps every wheel using it, in the same transaction, so undo is one step. While dragging, the wheel follows only if the re-wrap fits the frame budget; otherwise it updates on release.
- **Where you edit it.** The tire is edited in the main viewport. Drag handles on the wheel set radius and width, in the style of the Fillet handle (the owner's brief 53 preference for physical handles). The Wheel Designer window (Window menu, a side card) holds:
  - Use Selection (the tread);
  - fields and sliders for every parameter;
  - the pitch count and its stretch percentage;
  - Bake Normal Map with a size (512, 1024 or 2048);
  - Show Game Version.

  To edit the tread, open the tread component where it lies flat; the wheel beside it updates.
- **A built-in hinge.** A wheel definition carries its own axle: a Hinge with no limit, in the definition's own axes. No second part is picked; the other side is whatever contains the instance (the chassis group). Rotate on a wheel instance uses the axle automatically, the same as brief 53 picks up a joint's axis.
- **Game version and normal map.**
  - **Low-poly mesh:** the revolved body tessellated at a set segment count, with a smooth tread band. Its UVs run u across and v around, repeating once per pitch.
  - **The map:** one pitch tile, baked from above in the flat tread's own space. The flat tread is tessellated within tolerance, the highest surface wins, and normals come from the exact faces. It is tangent space with +Y up, as glTF and Bevy expect.
  - **Tangents:** the mesh exports its own TANGENT attribute, so Beverly doesn't need to recompute them.
  - **Overhangs:** an undercut (a sipe that leans sideways) cannot show in a map baked from above. The bake warns when it finds one.
  - **Viewport:** the renderer gains normal-map sampling so Show Game Version looks right in Prism too.
  - **Storage:** the baked PNG is stored as a document image, and materials get a `normal` texture slot.
- **Components window: placing.** Each row gets a Place button. The instance follows the cursor with inference, its insertion point at the definition's axes. Click to drop it, keep clicking for more copies, Esc to stop. Each drop is one undo step. Each row also gets a small picture, rendered off-screen as MCP screenshots are. This is within the file only. A library shared between files stays later (PLAN 1.2).
- **Beverly.** GLB export:
  - Each wheel node carries `extras.prism.joint = {kind: "hinge", origin, axis, min, max}` in the node's own metres, Y up.
  - Brief 53's two-part joints are exported too, with `a` and `b` naming their nodes.
  - Materials write `normalTexture`, and meshes write TANGENT.
  - A choice in the export dialog: full geometry, or the game version (low-poly plus normal map).
  - Prism reads its own extras back.
  - An addendum for Beverly, `50b-wheels-joints-glb.md`, lists the fields.
- **File:** schema 20 (wheel definition, tread link, definition hinge, normal slot).

## Parts, in order

1. **Components window places instances** (and row pictures). It comes first because the wheel needs it, and it stands on its own.
2. **Tire body kernel** (`prism-ops/src/tire.rs`):
   - the revolved profile from the parameters, with the blank discs;
   - the all-round bulge;
   - the Squash deform for the contact patch, with its refusals.
3. **Wrap:**
   - the flat-to-crown map as a deform kind;
   - one pitch, N instances;
   - stretch and seam checks;
   - squashed copies in the patch.
4. **The wheel as a live component and the window:**
   - the wheel definition and tread link;
   - re-wrap on tread edits;
   - the Wheel Designer card;
   - the radius and width handles;
   - commands, undo, the file (schema 20).
5. **Built-in hinge:** the definition axle, and Rotate picking it up.
6. **Game version and normal map:**
   - the low-poly mesh with UVs and tangents;
   - the bake;
   - the material normal slot;
   - normal maps drawn in the viewport.
7. **Beverly export:**
   - joints and normal maps in GLB, plus reading them back;
   - the export choice;
   - the 50b addendum.
8. **MCP:** make a wheel, set its parameters, bake, list and read it.

## Out of scope

- Hubcaps and rims (the centre stays a blank disc).
- Sidewall lettering and sidewall maps.
- Varying pitch lengths along the tire (real tires do this for noise).
- A component library shared between files.
- Physics: the squash is a look, not a simulation.

## Tests (beyond each part's own unit tests)

- A flat box tread wraps to an exact ring. Every face stays within tolerance of the analytic wrap, and the file is valid.
- Changing the tread re-wraps every wheel using it, and undo restores both in one step.
- Pitch count and stretch: a pitch of length L on radius R gives N = round(2πR / L), and each instance is turned by exactly 360° / N.
- Pressure 0 gives a round tire. Raising pressure widens the side walls and flattens the patch, and a patch too tight to fit is refused by name.
- The baked map of a flat box tread is flat (0.5, 0.5, 1.0) except at block edges. The same input gives the same bytes.
- GLB round trip keeps the hinge, the normal texture and the tangents. A wheel placed from the Components window turns about its axle with Rotate.

## Acceptance

- [ ] A flat tread designed as a rectangle shows on a tire, and an edit to it shows on the tire.
- [ ] Width, radius, roundness and pressure are set from the window or by dragging; the side walls squash.
- [ ] A normal map is baked and the game version looks right in Prism.
- [ ] The wheel is in the Components window, places from there, turns on its own hinge, is saved in the file, and opens in Beverly with its hinge and normal map.
