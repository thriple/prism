# Brief 59: Drawing that follows the view

Status: **plan, waiting for the owner's go-ahead** (2026-12-02). This is a side quest. Brief 58 (One Round) pauses at step 3 and continues after it.

Owner: "a rectangle being drawn doesn't need draw precision to a thousandth of an inch if the view is showing in tens of feet... If I want actual precision, I'll type it in." The owner also asked for two speed items to be folded in: keeping up with the pointer during slow edits, and drawing detail that follows the view (NOTES, "Drawing speed, for a later chunk").

## What is there today

- **Points:**
  - A freehand point lands exactly where the cursor's ray meets the face, plane or ground, at any zoom.
  - The only rounding is the grid snap. It is off by default, uses a fixed spacing, and works only on the ground or working plane (`workplanes.rs` `snap_to_grid`).
- **Pointer moves:**
  - Moves in one frame are merged, and only the last is sent (`viewport.rs`, since 2026-11-26).
  - Each preview is still built inside the frame (`set_preview`, 30 calls in 9 tool files), and it rebuilds the whole scene (`Scene::build_with`).
  - So a slow preview freezes the frame, and the cursor, snap marker and measurement box freeze with it.
- **Curves:**
  - Every curve is drawn with a fixed 128 segments per turn (`prism_geom::SEGMENTS_PER_TURN`, `segments`), whether it fills the screen or is a speck.
  - Freeform faces are also cut into triangles at one fixed fineness (`tess.rs`).

## Part 0: a timing pass, first

Time the cases the owner finds slow before changing anything. Use a native release build, and add a `preview_ms` to `Timings` next to `pick_ms`, `infer_ms` and `scene_ms`.

**Cases:**
- the owner's tread file: orbiting, then Push/Pull on a block;
- a large Push/Pull;
- Fillet dragging on the bent tube;
- Shell;
- Follow Me;
- a scene with many circles, both far away and close.

Write the numbers in `docs/progress.md`. They decide the order of Parts B and C, and which tools move first in Part B.

## Part A: freehand input rounds to a step that follows the zoom

**The step:**
- It is the smallest "nice" length that covers at least **3 pixels** where the point is: 1, 2 or 5 × a power of ten, in the document's display unit.
- In Feet and Inches, it is counted in inches up to 12 inches, then 1, 2, 5, 10… feet.
- It is never finer than the measurement box can show (the document's display decimals), so the box always shows the exact drawn value.
- Example: zoomed out to tens of feet, a step might be 1 ft; zoomed in on a bolt, 0.1 mm.

**What is rounded** (only when nothing exact was snapped to):
- A first point on the ground, a working plane, or a flat face: its coordinates in that plane, the same way the grid snap rounds. If the rounded point would fall off the face, the exact point is used.
- Each next point:
  - its length from the previous point; the direction is kept, so axis and guide locks still hold.
  - A rectangle rounds each side.
  - A circle or polygon rounds its radius, and an arc its radius and chord.
- Push/Pull, Move and Offset: the distance.
- Rotate keeps its existing angle steps.

**What stays exact:**
- Snaps to geometry: endpoint, midpoint, on edge, on arc, centre, intersection, guide, origin.
- Typed values.
- The grid snap, when on: its spacing wins.
- Points on curved faces.

**Where it is built:**
- `prism-tools`, one function that takes the pixel size at a point and the display units and returns the step.
- It is applied after inference and the grid snap.
- The pixel size comes from the view (`View`), so it is pure, and replays give the same points.

**Recorded as DECISIONS #51.** Default to assume: 3 pixels, 1/2/5 steps, and the floor set by the display decimals.

**Tests:**
- The same pointer move gives a 1 ft length when zoomed out and a 0.1 mm length when zoomed in.
- A snapped endpoint stays exact at any zoom.
- A typed `1.2345` stays `1.2345`.
- The measurement box shows the rounded value with no trailing digits.
- The floor follows the display decimals.
- Feet and inches steps.
- A rounded point near a flat face's edge stays on the face.
- An axis lock still holds after rounding.

## Part B: previews built beside the window (native)

The frame never waits for a preview. The cursor, snap marker and measurement box follow the pointer at once, and the screen shows the last finished preview until a newer one is ready.

**How it works:**
- **The session stays pure.** Instead of building a preview inside `handle`, a tool asks for one: a job made of the model, the tool's parameters and a sequence number. The app runs it.
  - On native, the app runs jobs on one worker thread.
  - On the web, and in tests, it runs them at once in the same call, which gives today's behaviour. So replays and tests give the same results.
- **One running, one waiting.** A new request replaces the waiting one. A finished result is shown only if it is newer than the one on screen. A running job is not stopped; the step budget (DECISIONS #50) already limits rounds.
- **Release:**
  - If the last finished preview matches the final parameters, its model is used.
  - Otherwise the final edit is built once. A build longer than half a second shows the busy cursor and can be cancelled with Esc, as the export can.
- **Order:** the tools the timing pass finds slowest go first; Fillet and Shell are likely. The rest move over one at a time, each a small change.

**Tests:**
- A newer request replaces a waiting one.
- An older result arriving late is dropped.
- The committed model is the same whether the preview ran beside the window or inline.
- A replayed log gives the same document.
- Esc during a long build changes nothing.

## Part C: drawing detail follows the view

**Fineness per object:**
- Each top-level object (each mesh Prism already keeps per component) is drawn at a fineness worth **half a pixel** at its nearest point to the eye.
- Curves get from 8 to 1,024 segments per turn, instead of a fixed 128.
- Freeform faces use the same fineness for their triangles.

**When it is rebuilt:**
- Only when the view has been still for 150 ms, and only for objects whose needed fineness changed by 2× or more.
- The app sends a "view settled" event with the time, so the session stays pure.
- Nothing is rebuilt while orbiting, panning or zooming.

**What does not change:**
- Snaps on curves project onto the exact curve, not onto the drawn segments. This is checked for every snap kind.
- Picking may use the drawn mesh, but its answer is the same face or edge.
- Exports keep their own fixed fineness; they do not follow the view.
- The model itself is never touched. Drawing detail is display only.

**Tests:**
- A circle far away has fewer segments than one close up.
- Moving the view a little does not rebuild anything.
- Nothing is rebuilt while orbiting.
- An on-arc snap is exact at the coarsest detail.
- An export is the same at any zoom.

## Order

1. Part 0: timings.
2. Part A.
3. Part B, then C, unless the timings say C first.

Each part is a commit of its own, with clippy (native and wasm32), fmt and tests passing. `PLAN.md` section 6.0 and `NOTES.md` are updated at the end.

## Not in this brief

- Keeping each face's triangles between edits, so an edit re-triangulates only the faces it changed. This is the next speed chunk; Part B makes it matter less, but it is still the big win for large models.
- Worker threads on the web (DECISIONS: no WASM threads yet).
- Drawing repeated components once on the GPU (instancing).

## Questions for the owner (defaults used until answered)

1. Is 3 pixels the right "few pixels"? A larger step is easier to hit, and a smaller one feels freer.
2. Should points on edges also round their distance along the edge? Default: no, a snap stays exact.
3. Should rounding show anywhere beyond the measurement box, for example a tick on the rubber band? Default: no.
