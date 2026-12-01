# Brief 58: One round for every edge

Status: **plan, approved by the owner** (2026-12-01). Replaces the case-by-case approach of brief 56 (Fillet Anywhere). Owner: "see if there's a more wholistic solution… a single method, with modifiers"; "generalized rules with a few cases for really difficult situations"; "No refusals. Either build it right or build it wrong, don't block the user except for the extremes past tolerance."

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
   - **A fitted patch only where the ball cannot reach:** inside and outside rounds at one point, different sizes, chamfers among fillets, chamfers meeting. One kind of n-sided patch built from the strips around it (the transfinite patches of Várady and Salvi: Kato, Generalized Coons), tangent within the precision, fitted with the solver Loft uses. Three equal chamfers at a box corner give a flat triangle.
4. **A round that reaches the end of its edge** looks at how far the corner line turns there (DECISIONS #49):
   - turns less than the threshold: the round carries on along the line, and where that line ends at an outside face, it cuts out through that face cleanly, even if that face's edge is rounded or chamfered too;
   - turns more: the round stops against the face in its way (as the top of #37 does now).
5. **Lines drawn on faces are carried along:** the round trims them where it passes, without taking them off and drawing them back.
6. **A size too big is refused, and the tool stays live** (DECISIONS #45, changed): nothing is made, the edge stays picked, the cursor says why, and dragging back to a size that fits works without picking the edge again.

**The cross-section is one curve:** a rational quadratic from one touch line to the other. Its middle weight sets the shape: the circle's weight is a fillet, weight 0 is a chamfer, anything else is a conic (rho, later). The two touch points come from the ball (fillet) or from the two setback distances (chamfer).

**Everything is solved at once, by groups:** edges that touch are one group; groups that do not touch are solved apart. In a group, every spine and touch line is traced first; where two neighbours' touch lines cross sets where each stops. Nothing is tried in orders.

**Faces are rebuilt once,** at the end: each face is trimmed by its touch lines, the new faces put in, with no booleans (`cut_corner`).

**Exact where it can be:** a circle profile on a straight spine is an exact cylinder; on a circular spine, an exact torus; the ball's tip an exact sphere. Everything else is fitted within the precision (#40).

## No refusals

The round is always built (owner). Where it cannot be made right, it is built as well as it can be, the tool says what is off, and Model Health marks the place (#45 kind 3). Refused only: a size too big for the edge (rule 6), and a line on a flat face (no corner to round).

## Not freezing the program

- **A step budget.** Every loop (Newton steps, marching, fitting spans) counts its steps against a budget that grows with the number of edges. Out of budget, the round is finished as it stands (built, marked). Steps are counted, not timed, so the same input gives the same result and replays.
- **Groups apart** (above): a large selection is many small problems.
- **While dragging,** each frame starts from the last frame's answer and fits coarser; the full fit is made on letting go (#47).
- **Long rounds a piece at a time** (#48): a group per frame, progress in the measurement box, Esc stops it.

## Steps

Each step is a release; the old path stays as the fallback until step 5.

1. **One cross-section curve** (fillet, chamfer, conic weight) in `rolling.rs`; chamfers stop being a separate path. Check: today's rolling tests, fillet and chamfer.
2. **Groups solved at once,** with rule 4's run-on and stop, rule 5 and the step budget. Check: #37 and #8 cut out cleanly; the cove-and-bullnose fillet chain (#85) runs through its turn.
3. **Corners:** the rolling ball where it fits, the fitted patch where not. Check: the pyramid (#76) ends in a sphere with flat faces; a bent tube's bend points; three chamfers at a corner; corner test 2.
4. **The tool:** too-big sizes refused while the tool stays live (rule 6); coarse fits while dragging; long rounds a piece at a time.
5. **Switch over:** the new round is the only one. The 89 pictures are made again from the new path for the owner to look at **before** the old methods are deleted. Then `round_*` fallbacks and the kernel blend call go.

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
