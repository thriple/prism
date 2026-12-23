**New: the Paint window** (Paint Bucket, or Window > Paint and Materials). One small window that stays open while you paint. Mix a colour with HSB, RGB or CMYK sliders or a hex code, and see it on a lit ball. The icons add Metal, Glass, Iridescent and Glow to the same paint.

**Your own swatches.** Drag the ball into the swatches to keep it, or onto one to replace it; right-click a swatch to edit, duplicate or delete it. They are kept in the app, for every file, and Export and Import move a set to another computer.

**New in renders: grain and iridescence.** Grain size takes metal from fine satin to coarse hammered. Iridescent puts a thin shifting film, as on pearl, soap or a beetle, over paint, metal or glass.

**Paint everything selected.** Select faces, a whole body, groups or components, then click any of them with the Paint Bucket: all of it takes the colour, in one undo step.

**New: the Render View fills the viewport.** Switch it on with **Render** at the top right; its settings open beside it. Orbit, select and draw as usual: the picture is coarser while you move and sharpens when you stop. The bar at the bottom has the samples, Pause and Denoise.

**New: Render Image** (Render menu, set up in Render Settings). Choose the size, samples, a time limit and a name; it saves itself as Renderpic_001, 002 and so on, and you can keep working.

**New: Render Settings** (in the Render menu). Quality, exposure, warmth, a film look, focus blur (click in the viewport on what should be sharp), and Clay to see only the form.

**New: Denoise** (in the Render View). The picture looks clean after a few samples instead of hundreds. It is on to start with; switch it off in the window's title bar or the Render menu.

**More room for the model.** Tool buttons are smaller, and the bar around the menus, Effects and Record is gone, so the top and the left rail take much less space.

**New: lights** (Render > Add Light, seen in the Render View). Add point, spot and area lamps: click what to light, then where the lamp goes. Drag a lamp or its target to move it. Render > Lights mixes the sky, the sun and every lamp, with brightness, colour, size and Solo.

**New: sky images.** Light the scene with a panorama (HDR, EXR, PNG or JPEG), turn it, and show it behind the model or not. Dropping an HDR or EXR file on the window loads it.

**New: glass, glow, clear coat and bump** (in the Paint window, seen in the Render View). Glass bends light, tints it, and frosts with roughness. Glowing faces light the scene, in their own colour or their image. Clear coat adds a lacquer layer. Bump gives relief from the texture or an image of its own. glTF export carries them all.

**Fixed:** Ctrl+Z and other Ctrl shortcuts work right after you use a slider or a button in a panel.

**New: Render View** (Render menu). A window over the viewport shows your model with real light: soft shadows, light bouncing between faces, reflections and metal. It follows the camera and your edits, and the picture sharpens while you watch. Pause it, resize it, or save it as a PNG. Light comes from View Settings, and materials use their roughness and metalness.

**New: Mouse and Navigation settings** (Window > Preferences). Choose which button orbits, pans and zooms, what a two-finger scroll does, the zoom and orbit speed, and which way the wheel zooms.

**New: Feel Panel** (Help > Developer). The snapping and zoom sliders in a side window, live while you draw.

**Smart Guides see more.** Every equal gap in a row is marked, a width can match a neighbour's height, and a copy lines up with its original. Parts of a guide behind the model are faint, and labels keep apart. View Settings has a switch for the guides.

**Angle Guides in more tools.** Move follows the direction of a neighbour's edge, Line turns square or parallel to the edges near it, and Scale stops when a slope matches its neighbour's. Curved edges count too.

**Pictures in the Tool Hint Panel** (Help menu). Each tool has a small picture that shows what its clicks do.

**Menus from the keyboard.** F10 opens the menu bar; the arrows, Enter and Esc do the rest. On a Mac the menus are now at the top of the screen.

**Quick double-clicks count on slow frames.** Two clicks are timed by when you pressed, not by when a heavy model got round to them.

**Fixed: GLB export left cracks.** A face with a corner in line with its neighbours (a side split by a point, say) was exported with a crack beside it, and sometimes a triangle of no width, so a solid re-imported from GLB came back open, with a Degenerate face in Model Health. It now comes back closed. The same fix removes hairline cracks in the viewport.

**GLB export now includes normals.** Curved faces shade smoothly in other programs and game engines, instead of showing their facets.

**Smooth keeps its cage.** After Smooth / Subdivide the box you started from stays with the smooth body, drawn dashed when you select it. Choose Edit Cage, pick cage points (click, or drag a box), then Move, Rotate or Scale them: the body smooths again to follow, one undo step each move. Bake (Edit menu or the Inspector) drops the cage and keeps the shape.

**Tidier menus.** Two new menus, Modify and Arrange, take the shape-editing and arranging commands out of Edit and Tools, so each menu is shorter and every command is listed once. The right-click menu now shows only what fits what you picked, with Flip Along near the top, and Open Group to step inside a group.

**Flip Along works on loose parts.** Select a whole loose part (triple-click) and Flip Along turns it over about its middle, as it does for groups and components.

**New: Smooth / Subdivide** (Modify menu, the dock's Shapes group, or right-click). Pick any face of a box or other body made of flat faces, then Smooth / Subdivide: the body becomes the smooth rounded shape its faces outline, the way subdivision modellers smooth a cage. The result is exact curved faces, ready for the other tools. Undo brings the box back.

**New: sweep a curved face into a solid.** Select a curved face and a path (a line, arc or curve), then Draw > Surface > Sweep. A straight path pushes the face out along it; a curved path carries it round, and the Sweep window twists, scales or keeps it upright.

**New: caps** (Loft and Sweep windows). Close the open flat ends of a loft through closed curves, or of a pipe, to make a solid.

**Better ring fills.** When the edges that close a ring are broken by a line branching off, the Loft tool still highlights them all, and one click takes them. Two sides that meet in a straight line are filled as one side, so the fill has no squeezed corner there.

**New: steer a loft with a rail or spine** (Loft window > Steer). Pick the sections, then one more curve: as a Rail the loft runs out along it between sections; as a Spine the loft stands square to it, like a centreline.

**New: Sweep window** (Draw > Surface > Sweep). Twist the profile as it runs along the path, grow or shrink it toward the end (type 0.5 or 50%), or keep it upright so it stays level up a climbing path. The window shows while you pick the curves, and right after a sweep each change reshapes it in place.

**Fill sides on every fill, with arrows.** Fill sides (Tangent or Curvature) now work on fills of three, five or more sides too. Each held side shows an arrow: drag its tip to set how far the face's direction carries in. Pulling a fill no longer undoes its held sides, and pulling a fill of three, five or more sides keeps it smooth where its parts meet.

**New: fills carry on from the faces beside them** (Loft window > Fill sides). Set a fill's sides to Tangent and it leaves each face beside it smoothly, with no crease along the edge; Curvature bends with the face too. The weight sets how far the face's direction carries in. Works on fills of four sides, or three with a sharp tip.

**New: pull fills of three, five or more sides.** Fills split round a centre point can now be pulled too: drag the dot at the centre (or anywhere on the fill), and every part moves together.

**Fixed: three-sided fills with a sharp tip** (like a hull's bottom running to the bow) no longer bend into a Y. They fill as one smooth surface, the curve of the wide end fading out toward the tip.

**New: pull fills into shape, with handles.** Fills of four sides (or three with a tip) can now be dragged into shape like lofts. After a loft or fill, faint orange dots show where to grab it, and each pull you make gets its own orange dot: drag it to move that pull again, or Shift-click it to take it out.

**New: live lofts.** A loft now stays live: move, turn or scale one of its sections and the loft follows, while you drag and when you let go. It shows as "Loft" in the Inspector's features, where Explode or Bake makes it plain geometry.

**New: closed lofts** (Loft window > Closed). A loft through three sections or more can run on from the last back to the first, smooth all the way round, for rings and loops.

**Faster lofts.** Making or remaking a loft with many sections and rows is about four times faster.

**New: shape a loft by hand.** After a loft, drag any spot on it to pull the surface there into shape (Clear in the Loft window takes the pulls out). Closed sections show a blue dot where they start: drag it round the section to untwist (or twist) the loft.

**New: loft end conditions** (Loft window). Set the start and finish of a loft to Free, Tangent or Curvature: a loft from the edge of a face now leaves it smoothly, along the face (and bending with it for Curvature). Each held end shows an arrow in the view; drag its tip, or use the weight slider, to set how far the loft carries that direction.

**New: loft styles and tension** (Loft window). Pick how a loft runs between its sections: Normal, Loose (the sections pull it but it passes through the first and last only), Tight, Straight or Uniform. Tension pulls a smooth loft tighter between sections or lets it bulge. The other styles show as faint ghosts so you can compare, and right after a loft each change reshapes it in place.

**New: curvature settings** (View Settings). With zebra stripes on, set the stripes' width and direction; with curvature combs on, set the combs' scale and density. Select a freeform face and its combs show on its sides and on lines across it. Saved with each style.

**Position Texture on curved faces and several faces at once.** Position Texture now works on cylinders, cones, balls and freeform patches as well as flat faces. Select several textured faces and they move together. While positioning, type `0.5,0` to move the texture, `30°` to turn it or `2x` to make it twice the size; Enter with nothing typed keeps it.

**Textures follow turned faces.** Turning a painted cylinder about its own axis now turns its texture with it, and the texture stays put when the file is saved and opened again.

**Materials window:** textured materials show a picture of their image, and Purge Unused counts the images it removes too.

**Fixed: see-through faces that cross** are now sorted triangle by triangle, so they no longer cover each other wrongly where they overlap.

**New: ground and sky settings** (View Settings > Ground and sky). Pick the sky, horizon and ground colours. Ground opacity hides what is under the ground (seen from above), and "Show ground from below" does the same from underneath. Fog fades the far parts of the model into the background, from a start to an end you set. All of it is saved with each style.

**New: accurate X-ray** (View Settings > X-ray > Sorting). Faces that cross through each other now blend correctly from any side, instead of one hiding the other. Fast is still there for very large models.

**Better profile lines.** Edges where three or more faces meet get the right outline, a profile line seen through faces (with hidden lines shown) is drawn thin, and points outside the group you are editing fade with it.

**New: saved styles** (View Settings). The styles now show as pictures of a small house drawn in each style. Change any setting and the style is marked as changed: Update Style keeps the change, Save as New Style keeps it as a style of your own, which you can rename or delete. Your styles are saved with the file.

**New: Soften Edges window** (Window > Soften Edges, also in the Edit menu). Select edges or faces and drag the angle slider: edges whose faces meet at less than the angle turn soft, the rest plain. "Soften coplanar" decides edges between flat neighbours.

**New: smaller tool gaps closed.** The Tape Measure resizes the model: measure between two points, type the length it should be. Offset works on selected edges joined in a run (not just faces). The Axes tool takes typed points and a typed turn. A fast Eraser drag no longer skips edges.

**New: smarter typing in the measurement box.** Type sums anywhere a length goes (`1m+20cm`, `2*25.4mm`). A number with no unit is in the document's unit. Type `[x, y, z]` to put a line's point (or Move's start point) at a place, or `<dx, dy, dz>` for how far to go. While drawing lines, type a new length before moving the mouse to change the segment you just typed.

**New: 45° hints for the Line tool.** While drawing a line, wake an edge (hover it a moment) and the line snaps at 45° to it, either way.

**New: rotate grips in Move.** With Move, hover a selected group or component: plus marks appear on the side under the cursor. Hover one and the protractor shows; click it to turn the part about its centre, with Rotate's usual snapping and typed angle.

**New: Tolerance Modifier** (Tools > Fabrication). Select a group or component and give it a Clearance fit, Press fit or Shrink. The part you drew stays exactly as drawn; when you export, it goes out smaller, larger or scaled by the amount in its machine profile (Laser, CNC or FDM print to start, each editable). View > Show > Compensated shows the parts as they will be exported.

**New: more tolerance modifiers.** Select faces (inside a group) and give them a Clearance or Press fit: only those faces move on export, so a slot can be widened without touching the rest of the part. Two more kinds for whole parts: Kerf (the outline goes out half the cutter's width larger, so a laser or saw cut leaves the part at its drawn size) and Dog-bone (each inside corner gets a round relief the size of the router bit, so a square corner fits all the way in). Model Health now lists parts with walls or slots thinner than their machine can make (each profile has a Minimum feature).

**New: Fit Helper and Check Fit** (Tools > Fabrication, View). The Fit Helper lists what your parts get wrong for their machine: a peg in a hole or a tab in a slot with no clearance, parts touching or too tight, overlaps, holes smaller than the bit and inside corners sharper than it. One click puts the right fix on the right side: the clearance goes on the hole or the slot. Check Fit colours each face by its gap to the nearest part: red touching or overlapping, amber too tight, green in range.

**Fixed: small round holes and notches.** Cutting a round hole or notch a few millimetres across with a boolean could leave the result open; it is now a closed solid at any size.

**New: Sweep Motion Range** (Tools > Mechanisms). Select a joint, or one of its parts, and it runs through its whole range, showing where the parts first run into each other each way and how close they come, with buttons to go to each spot. Esc stops it. Joint limits now hold over several turns, counted from where the joint was made.

**New: Ball and Fixed joints.** Ball turns a part any way about a point, with an optional cone limiting its tilt; Fixed locks two parts so they move together. Joined parts now move as a chain: turning a door on its hinge takes the handle fixed to it, and moving a chassis takes its wheels. A stopped joint now really holds its part still.

**Changed: Fillet / Chamfer, after the owner's review.** Four or more chamfers meeting at a tip (a pyramid's point) now end pointed instead of cut flat; three at a box corner keep their flat triangle. A round of part of an edge (one piece of a line split by a line drawn on a face) stops where that piece stops, in a flat cap, and the drawn line stays.

**Faster: Fillet / Chamfer.** A round is worked out once: the preview, the check and Enter share it, so Enter after the preview is instant (a bent tube's twelve edges took about 21 s and now take no time once the preview shows). Enter before the preview is ready no longer freezes the window: it says "Rounding", the view can still be moved, and Esc stops it.

**Changed: components stay in the file until you delete them.** Deleting the last copy of a component from the model no longer removes it from the Components window: the window is the file's own library. Right-click a component there and choose Delete Component to remove it and every copy of it (one undo step).

**Changed: a finished wheel keeps its tread.** Make Wheel turns the tread into a component named "Tread of Wheel". You can now delete the tread from the scene, or the wheel, or both; both stay in the Components window, and the wheel keeps its tread even if you delete the tread from the window.

**Faster: models with wheels.** With two treaded wheels in a test scene, finishing an edit took about a second and now takes under a tenth of one (unchanged groups and components are no longer drawn again after every edit), and moving the cursor with a drawing tool took 28 ms a move and now takes under 1 ms (snapping skips curved edges far from the cursor).

**New: Record Modeling.** A Record switch in the top right corner of the menu bar (the Effects switch now sits beside it) keeps every edit you make to the model and its materials, and nothing else: not the camera, not groups opened, not menus or lighting. It is off until you turn it on, and a red dot shows while it records. The recording is kept in a file beside your model (`name.prismrec`), written when you stop and each time you save, so your `.prism` files stay as small as before. Window > Timelapse plays it back in the viewport: play and pause, scrub to any step, choose 1 to 1,000 steps a second, and leave out work you undid or show it. Your model is not touched while it plays; the camera still moves, and Esc or Done goes back. The camera can stay where you put it, turn once round the finished model, follow the work step by step, or fly along camera keys you set. "One day" moves the sun from sunrise to sunset over the playback, with shadows, and you can key the hour at any step; your own view settings come back when you are done. In the Windows and Mac apps the steps are replayed beside the window, so a slow step (a big Fillet) does not stop the camera or the window while it plays. While it plays, a timeline along the bottom of the window shows the steps, the camera keys and the sun keys, with a red playhead you click or drag to scrub. Drag a key to move it; right-click it to make it move evenly, ease in and out, or hold, or to delete it; the + beside a track adds a key where the playhead is. The mouse wheel zooms the timeline and Shift with the wheel scrolls it. Select several keys by Shift-clicking or dragging a box (Ctrl+A takes them all), then drag, delete, copy (Ctrl+C) and paste them at the playhead (Ctrl+V). The Graph button shows each camera or sun value as a curve: drag a key's point to change its value, and drag the handles of a selected key to shape its ease, overshoot included. Double-click a key, or right-click it and pick Edit Values…, to type its step and values exactly (the sun's hour as 19:30). Dragging the playhead or keys to the edge of a zoomed-in timeline scrolls it. Window > Timeline opens the playback and its timeline in one step. Play now starts where the playhead is: from the start after it has stopped at the end, and from where you scrubbed to (it used to jump ahead by however long the pointer had been resting on the panels).

**Changed: one click outside a group or component clears the selection first.** With something selected inside an open group or component, a click outside it only deselects; the next click leaves it. You no longer leave by accident while you only meant to deselect.

**Faster: zooming and moving a thickened freeform shape.** After Shell / Thicken on a curved body (a boat hull), the Inspector's Volume worked out a full solid check again on every zoom or move, which took seconds. It now works out the volume alone, once per change.

**Fixed: the thickness handle of a shell.** A shell whose first face is curved now has its thickness handle too (it needed a flat face), and inside a moved or mirrored component the handles and the drag preview sit where the shape is. The handles show with the Shell tool and with the Select tool once the shell is selected; with Select, selecting the whole group or component is enough, and dragging a handle opens it for you.

**New: tool icons with colour.** Every tool on the toolbars is redrawn, and each toolset has its own colour: amber for drawing, coral for editing, mint for measuring and guides, pink for shapes, orange for solids, and so on. The coloured part shows what the tool makes or changes. Menus and command search keep the plain icons.

**Changed: toolbars fill their space.** Each toolset now fills the full width of the toolbar dock, and a set that does not divide evenly widens its last buttons instead of leaving gaps. When the window is too short to show every tool, the left toolbar grows to up to four columns (never more than a quarter of the window). In a narrow window the menu bar folds the menus that do not fit into a More menu, and the Effects and Record switches drop their labels.

**Changed: one Loft.** Draw > Surface has one Loft now, the tool. Select the curves first and start it: they become its sides at once (a ring of curves fills, curves apart loft through in order), and Enter makes it. You can still click edges to pick sides as before.

**Changed: the Window menu is in alphabetical order** (Preferences, Keyboard Shortcuts and the document switching stay at the bottom).

**Fixed: pulling out one block of two stacked ones took faces off the other.** With a block pulled up on top of another with Ctrl (the face between them kept), pulling the top block's end out removed the lower block's front and side, which the pull only touched along an edge. They stay now (the owner's session 11).

**Faster: curves are drawn as finely as the view needs.** A circle across the room is drawn with a few segments, one filling the screen with many more (up to eight times finer than before), always within half a pixel of the true curve. The drawing catches up a moment after you stop orbiting or zooming. Snapping, the model and exports still use the exact curves. A scene of 400 cylinders seen from afar redraws about five times faster.

**Faster: the window keeps up during Push/Pull, Offset, Move and Fillet.** The preview of these tools (Fillet's warnings and largest-size search included) is now built beside the window (in the Windows and Mac apps). The cursor, the snap marker and the measurement box follow the pointer at once, and the shape catches up as soon as it is ready, instead of the whole window waiting for each step. Letting go is quicker too: the shape already shown is kept, not built a second time. The finished edit is the same.

**Faster: Push/Pull in large models.** Each preview of a pull now looks only at the faces near the one you pull when it works out where faces cross, instead of trying every pair of faces in the model. A pull on a 15,000-face scene takes about 120 ms, down from 530; on a scene of 400 cylinders, about 100 ms, down from 160. The result is the same.

**Changed: Explode selects what it exploded,** so you can move or group it again at once.

**Fixed: arrays of groups.** Typing x3 or /4 after copying groups or components with Move now makes the array of them too, not only of loose lines and faces.

**New: the Eraser takes groups.** Drag the Eraser across a group or component to erase it, in one step with the lines you drag over. Hold Shift to hide it instead.

**New: hide lines and faces.** Edit > Hide now works on loose lines and faces too, not only groups. View > Hidden Geometry shows them faintly so you can pick them and Unhide them.

**New: show one object on a hidden tag.** Pick it with View > Hidden Geometry on and choose Unhide Selected: it shows in spite of its tag, and the tag stays hidden. Hide hides it again.

**New: drag a component in.** Drag a component's picture from the Components window into the view to place a copy where you let go.

**New: the Outliner can rearrange and search.** Drag a row onto another to put that group inside it, or onto "top level" to take it out. A search box and Components, Hidden and tag filters narrow the list.

**New: windows and doors glue to walls.** Set what a component glues to in Entity Info or the Components window (any face, horizontal, vertical or sloped faces) and whether it cuts an opening. Moving or placing it over such a face lays it flat on the face, and a magnet badge at the cursor tells you before you click. A glued window slides along its wall, and its opening is a real hole in the wall that moves with it; pulling the wall takes the window along. Erase or Unglue closes the hole; Explode keeps it. Edit > Glue Components turns gluing off.

**Better: glued windows and doors.** Copies glue too: copy a glued window along its wall with Move and Ctrl (or type x3 for an array), or copy and paste it, and each copy glues and cuts its own opening. Exploding a group keeps the windows glued inside it, and grouping a wall with its windows keeps them glued. A window turned off its wall comes unglued and its hole closes; turned within the wall it stays. Gluing no longer reaches a wall hidden behind another object. Fixed: placing a second window on a wall could leave the first unglued, its hole closed, at the next edit.

**Fixed: small things in groups and hiding.** Select All leaves hidden lines and faces out. Shift with the Eraser hides lines as well as groups. Esc stops placing a component even straight after clicking Place. A selected button (a tab, a filter, what a component glues to) now shows in the accent colour, so it is easy to see which one is on. The components library reads only the files that changed when you refresh it.

**Fixed: chamfering the inside corner of an L-shaped block.** Chamfering the inside upright edge together with the two top edges that meet it cut far too much off the corner. It now comes out as if you had chamfered the upright edge first and then the two top edges, with a small facet at the corner.

**Changed: Fillet and Chamfer refuse a size that is too big.** A size more than the edges take is no longer made at the largest size that fits. Nothing is made, the edges stay picked, and the label by the handle says why and the most they take; type or drag a size that fits and press Enter.

**Fixed: chamfer lines drawn soft.** Where a chamfer made by Prism's own round met its faces, the line was drawn dashed and the chamfer shaded as if smooth. Those lines are now hard; a fillet's lines, which meet its faces smoothly, stay soft.

**Better: chamfers meeting at a lopsided point.** Chamfering every edge at the tip of an uneven pyramid, where the chamfers do not meet on one plane, now closes the tip with a few flat facets instead of being refused after a long wait.

**Changed: Entity Info shows the area's unit.** The area of the selected faces is given in your display unit with its decimals, such as 71.350 m², instead of a bare number.

**New: a components library.** Window > Components has a Library tab listing the components in the Prism files of your Documents/Prism/Components folder (add more folders in Preferences). Click Place, or drag a picture into the view: a window glues to a wall and cuts its opening just like one of your own. Placing it again reuses the copy already in your model. Right-click a component and choose Save as Component… to add it to your library. A file that does not open is listed greyed with the reason. On the web, Open a File… lists a file's components for the session.

**Fixed: two fillets meeting at a corner along a curve.** Filleting a curved edge (a cove) together with a straight one that meets it at a sharp corner left a small ledge where the straight round stopped short. The two rounds now run on until they meet each other cleanly, as at the corner of a box.

**New: chamfers meeting at a point.** Chamfering all the edges at a pyramid's tip (or any point where the chamfers' edges meet on one plane) now cuts the tip off with one flat face, and each chamfer stays a flat face running exactly onto it. It used to be refused.

**Changed: Fillet / Chamfer messages in plain English.** The messages no longer start with "Refused:" or talk about the kernel, solids or approximations; they say what is in the way and, where it helps, what to try (a smaller size, fewer edges at once). No message starts with "Refused:" any more, in any tool; the ones that spoke of kernels, solids or tolerances are reworded.

**Fixed: arcs and circles drawn inside a stretched group or component.** In a component scaled more along one direction than another (one mirrored at half width, say), an arc drawn on a face came up short of the point you clicked and was stored as many short straight pieces, with a message about an approximation. It is now an exact curve that ends where you clicked and divides the face (the owner's windshield bezel). Scaling an arc or circle unevenly also keeps it an exact curve now.

**Fixed: Fillet / Chamfer on the inside corners of a windshield bezel.** A body that earlier edits had broken into many flat facets, with a few faults of its own, refused every fillet with "an edge of this solid is an approximation". Straight edges between flat faces on such a body now fillet and chamfer.

**Fixed: cutting a rounded shape with a plane at a slight angle.** A cut (by a push, a boolean or a round) almost square to a curved face, a degree or so off, could leave the shape open, with faces missing beside the cut. It now closes.

**Fixed: Fillet / Chamfer along the inside of a curved wall.** Where a floor meets a curved wall (a channel that turns a rounded corner), the floor's edge along the curve, and the straight edge it runs smoothly into, now round, alone or together (the owner's second corner test). Where the curve meets a straight wall at a slight angle instead of smoothly, the chain still does not round; that is next.

**Fixed: a fault elsewhere on a body no longer stops Fillet / Chamfer.** If something far from the edge makes the whole body unroundable (an edge stored as an approximation, for example), the edge is now rounded in a small box around it and joined back, and the rest of the body is left as it was. On the owner's session-29 body, five more edges round. Edges along smooth curved runs and at busy corners still refuse; those are the next steps.

**Fixed: Push/Pull with a new loop (Alt) pushed into a solid ate it away.** Pushing a face in with Alt ate the faces around it (bottom, sides, top) back to where the push stopped. Now the outside stays exactly as it was, and a new face is left inside where the push stopped, with its outline drawn on the faces around it (the owner's corner test).

**Fixed: Fillet / Chamfer next to a curved wall cut by a sloping one.** Where a flat face cut across a curved one, Prism kept the cut as many short straight pieces, and no edge of that whole body would round ("an edge of this solid is an approximation"). The cut is now made exact while rounding, so the curve itself and the edges beside it round (the owner's corner test). Where three inside rounds meet at one corner, they do not yet round together; the message now says the corner could not be rounded, not that an edge is an approximation.

**Fixed: Fillet / Chamfer on bodies with a stray line or a tiny gap.** A line drawn into a face that ends inside it, or a gap a fraction of a millimetre long left by an earlier edit, made a whole body count as "not a closed solid", so most of its edges would not round together or beside curved faces. Those edges now round: the line is set aside while rounding and drawn back, and the tiny gap is closed for good (the shape moves by less than the gap). On the owner's session-29 body, 81 edge rounds now work where 16 did. Edges that run into a wall or a busier corner beside them still refuse; that is the next step.

**Fixed: fillet and chamfer on open shapes.** Edges that are not on a closed solid (an open box, a shell left open) now round like edges of a solid: edges that meet at a corner, edges beside a curved face, and long runs, instead of only one plain straight edge at a time. The opening stays open.

**Fixed: more corners round.** Where an inside fillet meets outside ones (the inner corner of an L-shaped block), the rounds are made one after another and close the corner. Where four or more rounds meet at a point (a pyramid's tip), the tip is first trimmed by a small flat facet, so the rounds can end cleanly; a smooth patch there comes later. Tool previews now also show curves divided where shapes cross, as the finished edit will.

**Fixed: overlapping shapes now divide each other's curves, not only their faces.** Where an arc, a polygon's side or a curve crosses another, however they came to cross (drawn, moved, copied, pasted or exploded), it is now separate pieces on each side of the crossing. Clicking one with Erase or Select takes just that piece. Before, one click could erase a whole polygon or arc, outline and all.

**Fixed: a circle copied and turned on top of itself fell apart into loose lines.** Rotating a copy of a disc about its centre (to cut a slice) left every arc twice over where the copies overlap, so no face could be made and Remove Stray erased it all. The overlapping arcs now become one and the disc is cut into slices.

**Changed: Shell / Thicken joins every piece, a face at a time.** A shell built face by face no longer stops joining after 12 faces (the rest used to be left overlapping). On a body of many faces it is made a face at a time: you see it build, the box says how far it is ("12 of 59 faces"), you can still orbit, and Esc stops it without making anything. A body of many curved faces can take a while.

**Changed: Fillet / Chamfer too large makes the largest that fits.** Ask for a size more than the edges can take, by typing it or dragging, and you see the largest round that works, with an orange note saying so. Enter makes that size. It used to show nothing.

**New: a size handle for Fillet / Chamfer.** Collected edges are now highlighted, and a square handle sits on the round's edge with its size written beside it ("Fillet 0.2 m"). Drag the handle to size the round, then press Enter to make it. If a size can't be made, the label turns orange and says why, and the last size that worked stays on screen.

**Fixed: Fillet / Chamfer refused edges it should round.** Edges split by lines drawn across the faces beside them now round as one (the owner's seven top edges, refused at every size, fillet together). A shallow edge, where two faces meet at a small angle, takes any size that fits (the kernel refused small rounds there). Edges that are not on a closed solid round too: two faces meeting at the edge are all it needs (straight edges between flat faces so far). Clicking a line drawn on a flat face now says there is no corner there to round, instead of "the kernel could not round these edges".

**Faster: dragging a Shell's thickness handle** on a body with open rims. The way each rim ends (flush with a plane where it can be) is picked once when the drag starts and kept while you drag, instead of being worked out again on every move; letting go picks again. About five times faster on the owner's lofted body. **Dragging a rim's tilt handle** now answers at once when a tilt cannot be made; one that can still takes a moment per move on a large body.

**Faster: dragging a live feature's handle** (Shell thickness and rims, a fillet's size handle, the Inspector's live fields). Only the feature being dragged, and those after it, are worked out again on each move, not every feature from the start; and when a preview is slow, the pointer's in-between positions are skipped, so the handle follows where the pointer is now instead of catching up. A single heavy shell still takes a moment per update.

**Fixed: Fillet / Chamfer stopped far short of the size you dragged to** when a line was drawn on a face at the end of the edge, or the edge beside it had once been split (a round on the owner's ceiling edge stopped at 0.028 m where 0.2 m fits). It now rounds past those lines and keeps them, trimmed where the round cuts into their face.

**Changed: dragging a fillet or chamfer too far no longer blanks the preview.** The last size that worked stays on screen, and the reason shows next to the cursor in orange, both when dragging from an edge and when dragging a selected round's square handle.

**Faster: Shell / Thicken, booleans and Model Health on freeform (lofted) faces.** Finding the nearest point on a freeform face worked out a grid of up to 4,000 points every time; it is now worked out once per face and kept, with exactly the same results. Adding a shell, round, deform or boolean to a group no longer runs every one before it again. Replaying the owner's three Shell clicks on a lofted body went from about two minutes to fifteen seconds; Model Health on a model of many separate pieces from five minutes to about one. **Still to fix:** a shell built face by face on a body of more than 12 faces keeps its pieces side by side, overlapping (Model Health shows where).

**Changed: a taper or deform whose two ends are closer than the document's precision now says so** instead of trying (it used to accept any span over a millionth of a millimetre). Arcs are judged as lying in a plane by how far they stray over their radius, not by a fixed angle. No other visible change: this release names the program's remaining small numbers by what they are for.

**New: File > Document Settings > Precision.** Choose how close two points must be to count as the same: Fine (0.001 mm) for small parts, Standard (0.01 mm), Coarse (0.1 mm) for sites and terrain, or type your own. Before you apply a coarser one, it tells you how many points and lines in the document are closer than that and would merge. It is an ordinary edit: Undo puts it back. A line typed shorter than the precision now says why nothing appeared, and how to draw smaller. Model Health warns when a model is too far from the origin for its precision. Opening a file that keeps an older precision says so.

**Fixed: moving a face exactly onto another kept the wrong one.** Of two faces that end up in the same place, the one you moved now goes and the one that stayed put is kept, with its paint, whichever was drawn first. Moves also weld points faster on large models (a grid instead of comparing every point with every other).

**Changed: "parallel" and "the same plane" now follow the document's precision.** Two faces count as one plane when their far edges are within the precision (0.01 mm by default), not when they are within a fixed angle. Large faces that are very slightly tilted no longer merge with their far edges well apart, and small faces at a hair's angle that are within the precision now merge as they should. Imported meshes join corners at the document's precision too; a mesh too large to hold its numbers that finely joins them at the file's own precision, and the import says so.

**Fixed: offsetting a curved face as far as it goes** (an arch offset past where its sides meet) could leave a chain of tiny holes touching at points. It now stops just short, with one clean face, at every precision.

**Fixed: thickening a fold that turns right back on itself, into the fold,** was sometimes bridged at the default precision instead of being built face by face with a warning. It is recognised at every precision now.

**Changed: one precision for the whole document.** How close two points must be to count as the same is now one fixed distance per document (0.01 mm for new documents), the same in every group, instead of a millionth of each group's own size. Drawing something far away no longer loosens it. Files saved before keep the precision they were made with (a millionth of their size, finer if their smallest details need it). A setting to change it comes later.

**Faster: Shell / Thicken, booleans and Push/Pull into solids.** Joining two solids no longer runs the whole Model Health check three times or searches every line of the model for each new one, and finds crossings once instead of twice. A shell built face by face that took minutes now takes seconds.

**Shell / Thicken no longer refuses: it builds and warns.** Where a shape cannot be shelled as one piece, it is built anyway (face by face, the pieces joined) and a warning says why and what to check; the parts to check are drawn orange on the preview, so you can see which way will not work before clicking. The warning also shows in the Shell window and the status bar. A wall under 0.1 cm is made with a "Very thin" warning instead of being refused. Faces the tool used to turn round or cut square without saying now say so too. On a body with many faces that cannot be joined into one piece, the pieces are kept side by side and may overlap (Model Health shows where).

**Fixed: an open box with a leaning face would not shell** (a truck cab with a sloped windscreen and no roof: "that thickness turns a face inside out" at any thickness). It shells both ways now.

**New: loose lines show as profiles.** A line drawn on a group's surface from outside it (not part of the group, and with no face of its own) is drawn thick, like the edges of a loose face already are, so you can tell it from the group's own lines.

**Fixed: the line where a box's top meets a cylinder wall** (after Intersect Faces) drew dashed. It draws whole now.

**New in this build: a selected group or component lights up all its lines,** not just the box round it, so you can see the whole thing is selected (a locked one in the locked colour).

**Fixed: a cylinder wall with a hole in it** (after Intersect Faces with a box through it) drew as a fan of wrong triangles across the cylinder. It draws properly now. **A line drawn over a hidden line shows:** a line drawn straight down a cylinder's wall at its seam used to vanish into the hidden seam line.

**Also new: the top of a cylinder can be scaled, moved and turned.** Select the top (or bottom) face and use Scale, Move or Rotate: the side follows. Scaled evenly about its centre it becomes a cone; slid sideways the side leans; scaled one way the top becomes an exact ellipse; turned, the side twists. All exact, not facets. The Scale tool's box now fits circles and curves properly, so a circle has grips.

**Also new: Fillet / Chamfer shows what is waiting.** Edges you click are rounded only when you press Enter; until then the round shows selected (blue), so it no longer looks finished before it is.

**Also new: curves follow the same rules as flat faces.**
- **Curved faces cut and merge like flat ones.** An arc or circle lying on a cylinder, cone or sphere cuts it, as a line cuts a flat face. Where two curved faces overlap on one surface (a wall pushed over an existing wheel well), they become one set of faces instead of two on top of each other. It happens after every edit, not just Push/Pull.
- **Circles no longer vanish.** Moving, copying or pushing anything onto existing geometry could delete every circle's face nearby. Fixed, along with arcs left twice in the same place after a Push/Pull, which made thin slivers and doubled walls.
- **Intersect Faces > With Selection works with groups.** Select groups (and faces): each is cut where the others cross it, in one undo step. With nothing selected it says what to select instead of doing nothing.
- **Reversed faces draw no false outlines.** A purple (reversed) face no longer gets thick profile lines along edges it shares with faces in its own plane.
- **Shell works on shapes with round cut-outs.** A box with half-round wheel wells (or any curved face meeting flat ones) used to be refused ("more than three faces meet at a corner"). It now hollows or thickens properly, with or without open faces.
- **Alt/Option Push/Pull cuts through what it passes.** A plain push still stops at the first face in its way. A new-loop push goes on past, and now cuts the faces it crosses (a floor pushed down past wheel wells), instead of leaving them crossing.
- **Hover lights the whole curved face.** Pushing a wheel well deeper, or pushing a face across onto one, could leave hard lines inside the curved surface, so hovering lit only part of it. Those lines are now soft, as a cylinder's own seams are.
- **The line where two mirrored halves meet** draws as an ordinary line between both halves, not as a heavy outline that could flicker when orbiting low.
- **The camera can orbit under the ground** to look at a model from below.
- **Bend / Twist / Taper (groundwork).** Taper on a group is now a live feature you can change in the Inspector afterwards; the Bend / Twist / Taper tool itself comes next.

**Also recent: where a shell's walls end.**
- **Shell / Thicken of joined freeform faces (the boat hull) can end its walls flush.** An open edge that lies in a flat plane, such as the hull's centre line, ends in that plane by itself, so two mirrored halves meet exactly. Select the shell with the Shell tool: a diamond sits on each open edge. Click it to switch between a square cut and a flush one; drag it along a straight edge to tilt the cut, and it snaps to nearby planes. One undo step each. The Inspector lists each edge too (Square or Flush, and the tilt in degrees for a straight one), so you can type it instead.
- It works both ways now: where the cut leans over the surface the wall is trimmed back, and where it leans away the surface is carried on past its own edge to meet the plane (the hull thickened outward ends flush along its centre line too). A cut that would need the surface carried on a very long way says so and keeps the square cut. A single freeform surface takes a flush edge as well, and dragging an edge snaps to guide lines and to the faces of other parts beside it.
- **Thin walls.** The boat hull now thickens from 0.1 mm to 5 cm either way (it used to refuse anything under 5 cm inward). Shell / Thicken now refuses a wall under 0.1 cm with a red message; drawing and Push/Pull stay exact to 0.01 cm.
- **A new component asks for its name.** Make Component opens the Inspector with the Name field ready: type a name and press Enter (Esc keeps "Component"). The naming is part of making it, so one undo takes both away. A name another component already has is refused.
- **Tags you can type, and several per object.** In the Inspector or Entity Info, type tag names with commas between (`Walls, breakable`) and press Enter: new names make the tags, existing ones are used, None clears. Click a tag's button to put it on or take it off. In the Tags window, Add tag opens a name field ready to type (Enter makes it, Esc drops it); a name already used is refused in red. A **Beverly** list in the Tags window has the words Beverly acts on (collider, breakable, loose, stone, door...): click one to tag the selection. An object is hidden if any of its tags is hidden. Game-engine GLB files list each node's tags in `extras.prism.tags`, and Prism reads them back.
- **Mirror.** Select groups, components or loose faces and edges, pick the Mirror tool and click a flat face: a mirrored copy appears across that face's plane (Alt turns selected groups over instead of copying; an arrow key locks the plane's direction). Edit > Mirror Copy does the red, green or blue plane through the middle of the selection.
- **Array tool.** Select groups, components, faces or edges, pick Array and set it in the window: Linear (count, spacing, red, green or blue direction) or Polar (count, angle, axis). A ghost shows the result; Make Array does it in one undo step.
- **Duplicate Again (Ctrl+D), and Ctrl before you click.** After you copy something with Move or Rotate, Ctrl+D makes the next copy the same distance on (or the same angle round the same centre), and again each time you press it: a chain for layouts. It works for groups and loose geometry, and carries on after an `x5` array. Tapping Ctrl now also works before the first click of a Move or Rotate (the hint and a label at the cursor say Copy is on), as well as while moving.
- **Revolve makes a proper solid.** Turning a closed outline (a rectangle, hexagon, circle, a shape with an arc side, even one with a hole) now leaves every face looking out of the solid; before, some came out inside-out. The hint says any outline or curve works. A shape touching the axis is still refused.
- **Align, Distribute, Drop to Face.** Select groups or components, then Edit > Align (left, right, centre, front, back, bottom, top), Edit > Distribute (equal gaps along red, green or blue) or Edit > Drop to Face (each one falls until it rests on what is below it, or the ground). Edit > Center on Origin puts the selection round the zero lines. One undo step each.
- **Align and Distribute windows.** The dock's Copy & place group has Align (a 3 x 3 grid: wedges for corners, bars for edges, a hollow square for the middle; pick Front, Side or Top for the two directions), Distribute (red, green or blue), Drop to Face and Center on Origin. Right-click a selection for Align, Distribute, Drop to Face and Center on Origin too. Every one has a hotkey slot (none set by default).
- **Primitives.** Draw > Primitives (or the Primitives button): Box, Cylinder, Cone, Sphere, Torus and Capsule as exact solids. Pick the kind and type its sizes in the window, then click to set it down or press and drag (a box from corner to corner, the round ones from the middle out). Each one is a group that remembers its sizes: select it and the Inspector shows them, and changing one makes it again in place. Edit its faces or scale it and it becomes plain geometry.
- **Trim / Extend and Project Curves.** Trim / Extend: click a piece of a loose line or arc to take it away (edges of faces are left to the Eraser); hold Alt and click near a free end of a straight edge to carry it on to the first edge or face in its way. Project Curves: select lines, then click a flat face to drop them straight onto it, where they cut it.
- **Draft Angle.** Select flat faces, set the angle in the Draft Angle window and click the neutral face (the base the part comes out from): the faces lean about where they meet it and the corners follow, so the part is exactly valid. Positive narrows the part away from the base, negative widens it.
- **Holes.** The Hole tool makes a plain, counterbored or countersunk hole where you click a flat face of a solid group (set the kind, sizes and Through in its window). It is a live subtract, so it can be taken out or baked from the Inspector, and one undo removes it.
- Also recent: live Union, Subtract and Intersect with a visible cutter, a live Shell with a thickness handle, Fillet and chamfer on selected edges, construction planes and the model's own axes.

These builds are not signed with a paid Apple or Microsoft certificate yet, so both systems warn the first time.

**macOS** (universal: Apple Silicon and Intel)
1. Unzip and move `Prism.app` to Applications.
2. Double-click it. macOS says it cannot check the app for malware. Click **Done**.
3. Open **System Settings > Privacy & Security**, scroll down to the line about Prism, and click **Open Anyway**. Confirm with your password.

After that it opens normally. Alternatively, run this once in Terminal: `xattr -dr com.apple.quarantine /Applications/Prism.app`

**Windows**
Unzip and run `Prism.exe`. If SmartScreen warns, choose **More info**, then **Run anyway**.
