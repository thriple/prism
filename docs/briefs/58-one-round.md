# Brief 58: One round for every edge

Status: **plan, approved by the owner** (2026-12-01; reviewed for holes the same day). Replaces the case-by-case approach of brief 56 (Fillet Anywhere). Owner: "see if there's a more wholistic solution… a single method, with modifiers"; "generalized rules with a few cases for really difficult situations"; "No refusals. Either build it right or build it wrong, don't block the user except for the extremes past tolerance."

## Why

Fillet / Chamfer today is the kernel's blend plus 19 fallback methods (`rounds.rs`, `rolling.rs`: about 4,600 lines), tried one after another. Each fallback fixes the cases the kernel and the others cannot do. Pictures of all 89 rounds the tests make (2026-12-01) showed the cost:
- The kernel blend makes about half; the other half is spread over six fallback methods.
- Wrong shapes that pass their tests: the pyramid's apex domes into a spike (#76); a chain fillet stops at its turn (#85) where the chamfer does not (#86); a round ending at a face stops short instead of running out through it (#37, #8); a chamfer beside a freeform face is drawn back-side out (#67, to check with Model Health).
- Slow: the bent tube takes 9.7 s and the corner test 2.3 s, because the fallbacks try orders and methods in turn.

## The method

One rolling-ball round, built by Prism (the start is `rolling.rs`). The 89 cases stay as tests it must pass; they are not code paths.

**Six rules:**

1. **Any edge between two faces rounds,** flat, curved or freeform. The ball's centre runs along where the two faces, each moved in by the size, cross (Newton steps in the plane square to the edge, as `rolling.rs` does now).
2. **A chain carries on through its turns,** smooth or sharp, with no stop at the turn. One spine and one fitted surface per smooth run; a sharp turn is a corner (rule 3).
3. **Where rounds meet at a point:**
   - **The rolling ball wherever it fits:** all the rounds outside (or all inside) and one size. The faces stay flat, each edge is a cylinder (or the surface the ball sweeps), and the tip is a piece of sphere: one sphere where the ball touches every face (a square pyramid), or sphere pieces joined by short cylinders where it cannot (a lopsided point). Exact, nothing fitted. Three rounds at a corner (today's ball) is the simplest case.
   - **Two rounds at a corner whose other edges stay sharp** (a box's top edges, its upright edge not picked): the two round surfaces carry on until they cut each other, along an exact ellipse where they are cylinders (today's mitre). The patch only if they do not meet cleanly.
   - **Chamfers meeting at a point: flat facets** (owner, 2026-12-01). Three equal chamfers at a box corner give one flat triangle; where four or more, or different sizes, do not lie in one plane, the corner is closed by a few flat facets, never a curved patch.
   - **A fitted patch only where the ball cannot reach, for fillets:** inside and outside rounds at one point, different sizes, chamfers among fillets. One kind of n-sided patch built from the strips around it (the transfinite patches of Várady and Salvi: Kato, Generalized Coons), tangent within the precision, fitted with the solver Loft uses.
4. **A round that reaches the end of its edge** looks at how far the corner line turns there (DECISIONS #49):
   - turns less than the threshold: the round surface is carried straight on until it leaves the solid through an outside face, cleanly, even if that face's edge is rounded or chamfered too. Where the corner line itself carries on (an edge between the same faces, or faces beside them across lines drawn on them), the round follows it to where the corner really ends (owner's case 37, 2026-12-01): through tangent joins as one surface, through a kink under the threshold with a mitre (step 3). Where no corner line carries on, the round's surface is extended no further than **5 × the size**; past that it stops as if the line turned more;
   - turns more: the round stops against the face in its way (as the top of #37 does now).
5. **Lines drawn on faces are carried along:** the round trims them where it passes, without taking them off and drawing them back.
6. **A size too big is refused, and the tool stays live** (DECISIONS #45, changed): nothing is made, the edge stays picked, the cursor says why, and dragging back to a size that fits works without picking the edge again. What is **not** too big:
   - **the ball wider than a face beside the edge:** the round rolls on onto the next face (overflow; owner, 2026-12-01);
   - **a face beside the edge eaten whole:** that face goes, as in SketchUp (default, not yet asked).
   
   **Too big** is only: the round would fold over itself (a concave round tighter than the size, such as a fillet along a tight inside curve), or there is no place along the edge where the ball touches both faces.

**The cross-section is one curve:** a rational quadratic from one touch line to the other. Its middle weight sets the shape: the circle's weight is a fillet, weight 0 is a chamfer, anything else is a conic (rho, later). The two touch points come from the ball (fillet) or from the two setback distances (chamfer).

**Everything is solved at once, by groups:** edges that touch are one group; groups that do not touch are solved apart. In a group, every spine and touch line is traced first; where two neighbours' touch lines cross sets where each stops. Nothing is tried in orders.

**Faces are rebuilt once,** at the end: each face is trimmed by its touch lines, the new faces put in, with no booleans (`cut_corner`).

**Exact where it can be:** a circle profile on a straight spine is an exact cylinder; on a circular spine, an exact torus; the ball's tip an exact sphere. Everything else is fitted within the precision (#40).

## No refusals

The round is always built (owner). Where it cannot be made right, it is built as well as it can be, the tool says what is off, and Model Health marks the place (#45 kind 3). Refused only: a size too big for the edge (rule 6), and a line on a flat face (no corner to round).

**Repairs before the round:** the notch weld of brief 56 (a tiny gap closed for good) stays, as a clean-up of the model before the round, not as a round method.

## Not freezing the program

- **A step budget.** Every loop (Newton steps, marching, fitting spans) counts its steps against a budget that grows with the number of edges. A group that runs out of budget is left unrounded and marked (the cursor and Model Health say so); the other groups are built. Never a half-traced round. Steps are counted, not timed, so the same input gives the same result and replays.
- **Groups apart** (above): a large selection is many small problems.
- **While dragging,** each frame starts from the last frame's answer and fits coarser; the full fit is made on letting go (#47).
- **Long rounds a piece at a time** (#48): a group per frame, progress in the measurement box, Esc stops it.

## Change of plan (owner, 2026-12-02)

After step 2 had taken the new round from 15 to 36 of the 89 cases, each further end fix gained one to five cases, each its own code for one kind of end: the case-by-case pattern this brief set out to replace. The owner chose (DECISIONS #50):
- **Step 2 stops** at the step budget; its odd ends (overhangs, overflow past a small end face, lines on the end face passing other points) are left to the older methods.
- **Steps 3 and 4 go ahead:** corners (where the owner's verdicts and the slow cases are), then the tool.
- **Step 5 keeps the older methods** behind the new round instead of deleting them.

## Steps

Each step is a release; the old path stays as the fallback until step 5.

1. **One cross-section curve** (fillet, chamfer, conic weight) in `rolling.rs`; chamfers stop being a separate path. Check: today's rolling tests, fillet and chamfer.
2. **Groups solved at once,** with rule 4's run-on and stop, rule 5, rule 6's overflow and the step budget. Check: #37 and #8 cut out cleanly; the cove-and-bullnose fillet chain (#85) runs through its turn; a box rounded edge by edge (upright edges first, then the top loop) matches the box rounded all at once.
3. **Corners:** the rolling ball where it fits, two rounds cutting each other, flat facets for chamfers, the fitted patch where none of these. Check: the pyramid (#76) ends in a sphere with flat faces; a box's four top edges mitre; a bent tube's bend points; three and four chamfers at a point are flat; corner test 2.
4. **The tool:** too-big sizes refused while the tool stays live (rule 6); coarse fits while dragging; long rounds a piece at a time.
   *Built 2026-12-06:* too-big sizes refused (2026-12-04); each round is kept, so the refusal check, the preview and Enter make it once (the bent tube's Enter after its preview: about 21 s → instant); Enter on a round not made yet makes it beside the window, Esc stops it (DECISIONS #48 as changed). Not built: coarse fits while dragging (the slow rounds' time is the older methods trying in turn, not fitting, and the preview already runs beside the window) and a group per frame (a round is one solve). Both left for the owner's step 5 review.
5. **Switch over:** the new round is the only one. Before anything is deleted, the owner sees:
   - the 89 pictures made again from the new path;
   - every test that checked a shape the owner has since called wrong (such as the apex dome), rewritten to the owner's verdict, not kept passing;
   - a list of every case that goes from exact to fitted, or gets slower. Targets: under a frame while dragging, under 1 s to make each of the 89.
   
   *Changed 2026-12-07 (owner: "89 sounds like too many"):* reviewed instead on 15 cases, one of each kind (`docs/briefs/58-samples/review/`, verdicts in its README). Right: 1-4, 7, 9-11, 13-15. To fix: #5 and #6 (chamfered tips pointed), #8 (the L-block's chamfers by what is picked), #12 (a round stops where its picked edges stop). DECISIONS #46 and #49 changed to match.

   ~~Then the `round_*` fallbacks and the kernel blend call go.~~ Changed (DECISIONS #50): the new round is tried first, the older methods stay behind it.

Each step updates DECISIONS #44 (the order of geometry rules) where the round changes.

## Research

- Rolling-ball blends: Rossignac and Requicha; Klass and Kuhn (cited in [US5774359](https://patentimages.storage.googleapis.com/06/c8/7d/4ea0fc66aef4a5/US5774359.pdf)).
- Setback vertex blends as 2n-sided patches: Várady and Rockwood (CAD 29(6), 1997); [US8004517](https://image-ppubs.uspto.gov/dirsearch-public/print/downloadPdf/8004517).
- Transfinite n-sided patches: [Curved Ribbons (Várady, Salvi, Rockwood)](https://diglib.eg.org/items/3539b73d-7c1a-4a27-8ff4-df6839bc64b0); [Generalized Coons with Kato's blend](https://arxiv.org/pdf/2002.11212).
- Overflow (a round running off its face): [SMLib](https://docs.nvidia.com/smlib/manual/smlib/fillets), [T-FLEX](https://tflex.com/help/eng/T-FLEX%20CAD/17/blendedges_overflowprocessing.htm), [SolidWorks](https://help.solidworks.com/2022/english/SolidWorks/sldworks/c_example_overflow_type.htm).
- Rounding as shrinking then growing by a ball (opening and closing): [Filleting (Georgia Tech)](https://faculty.cc.gatech.edu/~jarek/papers/Filleting.pdf). Wrong for a whole solid (it rounds every edge), right at one point: rule 3's sphere tip.
- Conic cross-sections as one rational quadratic: [Rational quadratic conics](https://www.globalspec.com/reference/72191/203279/chapter-5-rational-quadratic-conics).

## The run-on angle (measured 2026-12-01)

The turn of the corner line at each round's end, in the 89 cases, against what the owner marked:

| Case | Turn | Owner |
|---|---|---|
| #13 | 17° | runs out cleanly (right) |
| #8 | 31° | should run out cleanly |
| #37, lower end (assumed: the end where a line carries straight on) | 1° | should run out cleanly |
| #37, upper end | 57° | stops against the face (right) |
| Chains (#82 to #87, corner test 2) | 1° to 2° | carry on |

Default threshold: **45°**, between 31° and 57°. Three marked ends is few; the step 5 pictures check it.
