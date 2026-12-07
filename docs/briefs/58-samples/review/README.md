# Brief 58 step 5: the short review (2026-12-06)

The owner found the 89 cases too many, and many alike (they were every round the tests made, and the set and its verdicts were lost). This is one case of each kind instead. Each sheet: the picked edges before (top left), the result from two sides, and a close-up.

Made by `cargo test --release -p prism-render --test round_pictures review -- --ignored` (needs a GPU or Mesa's software renderer), then put together with ImageMagick's `montage`.

| # | Case | What to look for | Owner's verdict (2026-12-07) |
|---|---|---|---|
| 1 | Cube, all 12 edges, fillet | Each corner a smooth ball piece | Right |
| 2 | Box, the four top edges, fillet | The rounds mitre at the corners (upright edges stay sharp) | Right |
| 3 | Box corner, three chamfers | One flat triangle at the corner | Right |
| 4 | Pyramid tip, fillet (was #76) | The tip ends in a sphere piece, not a spike | Right |
| 5 | Pyramid tip, chamfer | The tip ends in flat facets | **Wrong:** the tip should be pointed, a small pyramid on the square, not cut flat |
| 6 | Lopsided pyramid tip, chamfer | Flat facets where the chamfers do not meet on one plane | **Wrong:** follows 5, the lopsided tip pointed too (an extension of 5) |
| 7 | L-block, inside upright edge and top edges, fillet | Inside round meeting outside ones | Right |
| 8 | L-block, the same, chamfer | As 7, flat | **To fix** (the angle was hard to see): with the inside upright edge picked, chamfer it first, then the top edges; without it, keep the inside corner tight and run the two top chamfers on until they meet on a diagonal (a mitre) |
| 9 | Cove and bullnose, chain along the top, fillet (was #85) | The round runs through the turns without stopping | Right |
| 10 | Cove and bullnose, chain, chamfer (was #86) | As 9, flat | Right |
| 11 | Corner test 2: the line and the arc | Approved 2026-12-04; here to check nothing changed | Right |
| 12 | Half of a top edge parted by a line (was #37's lower end) | The round carries on past the line, the whole corner | **Wrong:** only that segment is picked, so the round stops where the segment stops; it does not carry on past the line |
| 13 | A block whose front bends 30° at the round's end (like #8) | How the round ends at the bend | Right (13 and 14 are the same situation) |
| 14 | The same, bending 60° (like #37's upper end) | How the round ends at the bend (13 and 14 come out the same way: the round runs out through the bent face) | Right |
| 15 | A low block's top edge running into a taller block | The round stops cleanly against the wall | Right |

## Fixed after the review (2026-12-07)

- **#5, #6:** four or more chamfers at a tip now end pointed: one point on the even pyramid, a short ridge on the lopsided one. Three at a corner (#3) keep the flat triangle.
- **#8:** with only the two inside top edges picked (sheet `08b`), the inside corner stays sharp and the two chamfers meet on the diagonal. The tool already did this; nothing changed.
- **#12:** the round stops where the picked edge stops, in a flat cap, and the line drawn down the face stays.

