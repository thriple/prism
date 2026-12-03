# Brief 60: the modeling recorder (timelapse)

Status: **go-ahead given** (owner, 2026-12-02 evening), with the answers below. Work starts with the layout change and the animation timeline, then Part 1.

Owner: "a recorder for modeling that was independent of the main camera and time, so it would just record edits (without stuff like going into/out of groups, or opening menus, no lighting edits, or really anything unrelated to the model's geometry and materials). Basically the same info as the undo/redo system, but designed to hold thousands of steps instead, then allow playback of edits at an adjustable speed and with camera pathing options (and extra credit for allowing the sun/shadows to be keyframed so it looks like a timelapse)... Maybe as a separate file from undo/redo?"

## What is there today

- **Undo/redo** (`prism-doc` `Document`): each step keeps its command and a whole copy of the document before and after it. Right for undo, wrong for thousands of steps: on a large model that is gigabytes.
- **Commands** (`prism_doc::Command`, about 130 kinds) are small, saved with serde, and run the same way every time: tests already rebuild documents from command logs (`Document::replay`). A command is a few bytes to a few kilobytes; only imports and pastes carry whole models.
- **Not commands at all:** the camera, opening and closing groups, selection, tools, menus, view styles, lighting. The recorder never sees them.
- **Commands that change no geometry:** hide/show, tag visibility, lock, section planes on or off. Recorded (so replay stays exact) but marked silent: playback passes over them without spending a frame.
- **The sun** (`prism_math::sun`): a pure function of month, day, hour and place. Shadows are drawn from it. Easy to animate.
- **Session recordings** (`Recording`, Help > Record) are a different thing: every mouse event, for bug reports. They stay as they are.

## The idea

The recorder keeps, for each document, a **separate file** beside it: `name.prismrec`. In it:

1. **Steps:** each command that changed the document, in order, with when it happened (event time, for "real pace" playback only) and whether it is silent. Undo and redo are steps too ("back to step 812"), so playback can show work being taken back, or leave undone work out.
2. **Keyframes:** a whole copy of the document every so often (every 200 steps, or sooner after slow or large steps), compressed. Playback jumps to the nearest keyframe and replays forward from there, so seeking anywhere takes well under a second.
3. **A check at each keyframe:** replaying the steps since the last keyframe must give that keyframe exactly. If a later Prism version would make a step come out differently, playback uses the keyframe there and carries on. A recording never drifts.

Thousands of steps then cost a few megabytes, not gigabytes, and the undo history is untouched.

## Parts

### Part 1: the recorder (`prism-doc`, no UI)

- A `Recorder` beside `Document`: `run`, `undo` and `redo` report each change to it; it keeps steps and makes keyframes.
- Off until Start is pressed; records until Stop.
- Edits made while it was off, or in another copy of the file, start a new **segment** with its own first keyframe, so the recording stays truthful.
- Pure: no clock (times come with the events), no threads.
- **Tests:** replaying any recording gives the document exactly, at every keyframe and at the end; 10,000 steps on the large scene stay under a size and time budget; silent steps change no geometry; undo and redo steps replay.

### Part 2: the file (`prism-file`)

- `name.prismrec` is a zip like `.prism`: a manifest (version, which document it belongs to, by an id saved in both), the keyframes (the same geometry format as `.prism`), and the steps in chunks of a few hundred.
- New chunks are written as you work, so nothing is rewritten. A crash loses at most the last chunk, the same way autosave works.
- Read only through the parser, like every other file.
- Opening a document with a recording beside it picks the recording up. A recording whose last keyframe does not match the document starts a new segment.
- The web build keeps it in browser storage, as it does autosave.

### Part 3: playback (`prism-tools`, pure)

- A **player** with: play, pause, step forward and back, a timeline to scrub, and speed from 1 step a second to 1,000.
- **Pacing:** even (each step the same time). Real-time and by-size pacing were **dropped** (owner, 2026-12-03: "Don't need real-time or by-size pacing, can skip that").
- **Options:** leave out undone work; leave out silent steps (on by default); start from any step.
- Frames are built beside the window (brief 59 Part B), with the next steps prepared ahead, so a slow step (a big Fillet) does not stall playback. Playback never touches the open document.

### Part 4: camera paths

All independent of the camera you modeled with:
- **Still:** one view you choose.
- **Turntable:** circles the model at a height and speed you set, framed on the finished model so the view does not jump as the model grows.
- **Follow the work:** eases toward each step's changed area from a set angle, smoothed so it does not twitch; can zoom out to show the whole model every so often.
- **Keyframed path:** camera keys placed on the timeline (at steps), joined smoothly.
- The camera you modeled with is not recorded (open question 5).

### Part 5: sun and shadows (the timelapse)

- Sun keys on the same timeline: date and time of day at a step (for example, 6 am at the first step and 7 pm at the last, so a day passes while the model is built).
- Between keys the hour moves smoothly. Shadows come from the sun as they do now.
- A preset "one day" fills in the keys.

### Part 6: the window (`prism-app`)

- The Record toggle in the top right corner of the menu bar (Start/Stop, red while recording), with the Effects toggle beside it.
- Window > Timelapse: the timeline with steps, camera keys and sun keys; play controls; speed; camera path; sun. Motion Kit look.
- Playback shows in its own view, so the document is never changed by watching it.

### Part 7: export

- A picture sequence (PNG) at a chosen size and frame rate, rendered off screen with the renderer the screenshot tests use.
- An animated GIF or WebP, with the `image` crate already in the build.
- Video (MP4) is open question 4.

## Order and size

Parts 1 and 2 first: once those are in, every session is being recorded even before playback exists. Then 3 and 6 (playback you can watch), then 4, 5 and 7. Roughly seven working sessions, each ending with tests, CI and a release note.

## The owner's answers (2026-12-02)

1. **Separate file:** yes, `name.prismrec` beside `name.prism`.
2. **Recording is a Start/Stop toggle**, never on by default ("no need to balloon the save files each time"). Nothing is recorded until Start; Stop ends it. Starting again on a model with a recording adds a new segment to it.
3. **Undone work in playback:** left out, with a checkbox to show it (default taken; not answered).
4. **Export:** PNG sequence and animated GIF/WebP first; MP4 later through OpenH264.
5. **The camera you modeled with:** not recorded ("it would jump around too much").
6. **Materials:** painting and material edits are steps; adding an unused material is silent (default taken; not answered).

**Layout** (owner's marked-up screenshot, `60-owner-layout.webp`): the **Record** toggle goes in the **top right corner** of the menu bar, and the **Effects** toggle moves from beside the Help menu to sit **next to it**. Playback and camera paths go in a side **Timelapse** window.

**Keyframes:** "we have to build the animation timeline sometime, may as well be now." So the timeline under Parts 4 and 5 is built as Prism's general **animation timeline** (keys on tracks, each track a value that changes over time: camera, sun, later anything else), not a one-off for timelapses. The timelapse uses it with its time measured in steps.

Recorded as DECISIONS #55.

## Order (revised)

0. Move the Effects toggle to the top right and add the Record toggle beside it (Start/Stop, red while recording).
1. Part 1, the recorder; Part 2, the file.
2. The animation timeline (tracks, keys, smooth in-betweens), pure and tested.
3. Part 3, playback; Part 6, the Timelapse window.
4. Part 4, camera paths, and Part 5, sun keys, on the timeline.
5. Part 7, export: **on hold** (owner, 2026-12-03).

**The timeline's look** (owner, 2026-12-03): "I'd like it as a bottom panel, as is traditional... After Effects ... makes more sense for our limited use-case." Built: while a timelapse plays back, a panel under the viewport holds Play, the step shown, Fit and Done; a ruler in steps with the playhead (click or drag to scrub); a Steps row with a tick per frame; Camera and Sun rows of keys (drag to move, right-click for Linear / Ease In and Out / Hold / Delete Key, + to key the playhead). The wheel zooms about the pointer, Shift and the wheel pans.

**More timeline features** (owner, 2026-12-03: "more timeline features are good", and the graph editor "complete"): keys are selected by click, Shift-click, a box dragged over the rows, or Ctrl+A; the selection moves together, is deleted with Delete, copied with Ctrl+C and pasted at the playhead with Ctrl+V (also on the right-click menus). The **Graph** button turns the rows into a graph editor: pick Camera or Sun, show or hide each channel (Eye X/Y/Z, Target X/Y/Z; Hour, Day), drag a key's point to change its value and time, and drag the handles of a selected key to shape its ease (a custom cubic Bézier, overshoot allowed). Double-click a key (or right-click, Edit Values…) to type its step and values. Dragging the playhead or keys near the edge scrolls the timeline. One ease per key, shared by its channels (owner: "That's fine").
