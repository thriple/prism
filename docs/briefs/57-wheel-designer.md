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

## What the research said (2026-11-29)

- **Artists already work this way.** Blender and Max users model one flat tread piece that tiles, array it, and bend it round the wheel with a curve or bend modifier, then bake the detail onto a low-poly tire. The common complaint is the gap between the first and last piece, which they fix by nudging by hand. Prism fits the pitch exactly instead, so there is no gap. Baking from the flat piece is the usual tip, because the tiling is easy to check there.
- **Tire profiles are tangent arcs.** Tire patents describe the cross-section as a crown arc, smaller shoulder arcs tangent to it (shoulder radius about 0.2 to 0.4 of the crown's), and a side wall arc running on to the rim, all smoothly joined. A car's crown radius is several times the tread width; a motorcycle's is under the section width. So roundness runs the crown radius from very large (nearly flat) down to half the tread width (a round motorcycle crown).
- **glTF and Bevy normal maps:** glTF's normal maps are tangent space with green up (+Y), in MikkTSpace. Bevy follows glTF and only flips green for DirectX-style maps. Bevy makes tangents when a file has none, but writing our own keeps the map and mesh in step.
- **Joints in glTF have no finished standard.** Khronos has a draft physics extension (`KHR_physics_rigid_bodies`) with joints and limits; OMI has `OMI_physics_joint` (used by Godot). Bevy reads neither by itself (its physics crates, Avian and Rapier, have revolute joints). So Prism writes its own `extras.prism.joint`, which Beverly reads, laid out like the Khronos draft's joint (an anchor, an axis, an angle limit) so moving to it later is easy.

Sources: [Polycount](https://polycount.com/discussion/comment/974423), [Blender Artists](https://blenderartists.org/t/trouble-bending-tread-around-wheel-base/643399), [Wheel and Tire Pro](https://superhivemarket.com/products/wheel-and-tire-pro/docs), [tire profile patent](https://image-ppubs.uspto.gov/dirsearch-public/print/downloadPdf/11440353), [KHR_physics_rigid_bodies](https://github.com/eoineoineoin/glTF_Physics), [OMI_physics_joint](https://omigroup.github.io/gltf-extensions/OMI_physics_joint), [Bevy normal mapping fix](https://github.com/bevyengine/bevy/pull/10326).

## Design decisions (defaults; say so if any should be different)

- **The tread is the owner's own component, laid flat.** It sits in the model like any other component. Its axes say how it is read: x across the tread, y along the tire's rolling direction (one pitch, the repeating length), z up out of the tread. The base is z = 0. A group handed to the window is made into a component first, so the wheel can link to it.
- **The tire body is a revolved profile, kept exact.** The cross-section is tangent arcs: the crown arc (tread band), a shoulder arc each side, and a side wall arc each side down to the rim, each joining the next smoothly. Roundness sets the crown radius (from nearly flat to half the tread width); the shoulder radius follows it (a quarter of the crown's, never more than the shoulder room allows). Its faces are revolution surfaces (torus, cone, cylinder), not a mesh. Parameters:
  - outer radius;
  - width;
  - rim radius (the hole is a blank disc on each side);
  - roundness (0 is a flat crown with sharp shoulders, 1 a fully round crown);
  - pressure.

  The default size is a 205/55 R16 car tire.
- **Pressure bulges the side walls, all the way round.** Lower pressure makes both side walls bulge outward and drops the radius a little. This only changes the profile, so the tire stays exact and round, and the game version is the same tire. No flat contact patch (owner, 2026-11-29).
- **Wrapping is a deform: one pitch wrapped, then repeated.** A flat point (x, y, z) maps onto the tire's profile at (x across, y around), lifted z along the surface normal. x is measured along the profile curve itself, not straight across, so a tread wider than the crown carries on over the shoulders and down the side walls. The wrap is fit within tolerance.
  - **One copy, many instances:** only one pitch is wrapped. It is placed as N instances turned round the axle, so an edit re-wraps one pitch, not the whole tire.
  - **Pitch count:** N is round(circumference / pitch length) by default and can be changed. The pitch is stretched along to fit exactly, and the window shows the stretch as a percentage.
  - **Width:** at first the tread is stretched across to fit the crown exactly (owner, 2026-11-29).
  - **Height:** a tread height handle (and field) scales the relief, starting at the tread's own height. The flat tread's own height is never changed by it.
  - **Placement:** shift sideways, and stretch across from the fitted width. Stretching past the crown rolls the tread around the shoulders onto the side walls, as off-road tires have. Both are fields in the window and handles on the wheel.
  - **No skew on the side walls:** every point is lifted along the normal of the tire's surface at the point under it, wherever that is (crown, shoulder or side wall). A block on the side wall stands out from the side wall, it is not leaned over towards the tread's own up direction.
  - **Seam:** a pitch whose two ends don't meet is warned about, not refused (brief 54).
- **The tread sits on the tire as separate pieces,** not merged into the tire body (owner, 2026-11-29). This keeps it live and quick. Edit > Bake Features turns the wheel into one plain solid.
- **Live link.** The wheel's definition stores the tread component's definition id. Any committed edit inside the tread re-wraps every wheel using it, in the same transaction, so undo is one step. While dragging, the wheel follows only if the re-wrap fits the frame budget; otherwise it updates on release.
- **Where you edit it** (owner, 2026-11-29). A new wheel appears about 1 m above the flat tread, so both are in view: open the tread and edit it, and the wheel above updates. The wheel has handles in the viewport (radius, width, roundness, pressure, tread height, and the tread's sideways shift and stretch), in the style of the Fillet handle. The Wheel Designer window (Window menu, a side card) has the same values as fields and sliders, plus:
  - Use Selection (the tread);
  - the pitch count and its stretch percentage;
  - Detail;
  - Bake Normal Map;
  - Show Game Version.
- **A built-in hinge.** A wheel definition carries its own axle: a Hinge with no limit, in the definition's own axes. No second part is picked; the other side is whatever contains the instance (the chassis group). Rotate on a wheel instance uses the axle automatically, the same as brief 53 picks up a joint's axis.
- **Game version and normal map.**
  - **Low-poly mesh:** the revolved body tessellated with a smooth tread band. Its UVs run u across the profile (as far as the tread reaches, side walls included) and v around, repeating once per pitch.
  - **Detail:** one slider sets the game version's segment counts (around and across) and the map size (512, 1024 or 2048). The exact wheel is unaffected: its accuracy is the document's fixed tolerance, so a tire a few inches across and one 100 ft across are both exact. Scaling a wheel instance by hand works as for any component.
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
   - the all-round side-wall bulge from pressure.
3. **Wrap:**
   - the flat-to-profile map as a deform kind, with placement (shift and stretch across);
   - one pitch, N instances;
   - stretch and seam checks.
4. **The wheel as a live component and the window:**
   - the wheel definition and tread link;
   - re-wrap on tread edits;
   - a new wheel appears about 1 m above the tread;
   - the Wheel Designer card;
   - the handles (radius, width, roundness, pressure, tread height, placement);
   - commands, undo, the file (schema 20).
5. **Built-in hinge:** the definition axle, and Rotate picking it up.
6. **Game version and normal map:**
   - the low-poly mesh with UVs and tangents, its density from the Detail slider;
   - the bake;
   - the material normal slot;
   - normal maps drawn in the viewport.
7. **Beverly export:**
   - joints and normal maps in GLB, plus reading them back;
   - the export choice;
   - the 50b addendum.

## Out of scope

- Hubcaps and rims (the centre stays a blank disc).
- Sidewall lettering and sidewall maps.
- Varying pitch lengths along the tire (real tires do this for noise).
- A component library shared between files.
- A flat contact patch (owner, 2026-11-29: pressure only bulges the side walls all the way round).
- MCP support (owner, 2026-11-29).
- Physics: the bulge is a look, not a simulation.

## Tests (beyond each part's own unit tests)

- A flat box tread wraps to an exact ring. Every face stays within tolerance of the analytic wrap, and the file is valid.
- Changing the tread re-wraps every wheel using it, and undo restores both in one step.
- Pitch count and stretch: a pitch of length L on radius R gives N = round(2πR / L), and each instance is turned by exactly 360° / N.
- Pressure 0 gives the plain profile. Raising it bulges both side walls equally and lowers the radius, and the tire stays a surface of revolution.
- Fit and height: a new wheel's tread spans the crown exactly; the height handle scales the relief only.
- Placement: a stretched tread rolls over the shoulders onto the side walls, still within tolerance of the analytic wrap, and a block's side on the side wall stays along the side wall's normal (no skew).
- Detail changes only the game version (segment counts and map size), never the exact wheel.
- The baked map of a flat box tread is flat (0.5, 0.5, 1.0) except at block edges. The same input gives the same bytes.
- GLB round trip keeps the hinge, the normal texture and the tangents. A wheel placed from the Components window turns about its axle with Rotate.

## Where it is (2026-11-29)

Built: parts 1, 2, 3, 4 (the window with typed fields, and drag handles on the selected wheel with the Select tool: a ghost of the new cross-section while dragging, set on release in one undo step), 5, 6 (the game mesh, the bake, the export) and 7 (joints and wheels in GLB, brief 50b). Part 8 (2026-11-30, owner's timer): Show Game Version draws each wheel as its game tire with its normal map in Prism's viewport (its own pipeline, hiding lines behind it); while a handle is dragged the wheel follows as a quick low-detail tire, made exactly on release; Bake Normal Map keeps the map with the wheel as a document image until the wheel changes, and the export uses it. See NOTES.md.

## Acceptance

- [x] A flat tread designed as a rectangle shows on a tire, and an edit to it shows on the tire.
- [ ] Width, radius, roundness, pressure, tread height, placement and detail are set from the window or by dragging handles; the side walls bulge. (Done; while dragging, the wheel follows as a quick low-detail tire.)
- [x] A normal map is baked and the game version looks right in Prism. (Done: Bake Normal Map, and Show Game Version in the viewport.)
- [ ] The wheel is in the Components window, places from there, turns on its own hinge, is saved in the file, and opens in Beverly with its hinge and normal map. (All but the check in Beverly, the owner's.)
