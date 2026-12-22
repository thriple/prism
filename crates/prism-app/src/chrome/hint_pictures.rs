//! The tool hint panel's pictures (brief 68 part 7): what each tool's
//! clicks do, drawn in the theme's colours. Muted lines are there before,
//! accent lines are what the tool makes, and the numbered dots are the
//! clicks, in order.

use egui::{Align2, Color32, Painter, Pos2, Rect, Shape, Stroke, pos2, vec2};
use prism_tools::session as s;
use prism_ui::theme::{self, color, size};

/// The paper the pictures are drawn on; y goes down.
pub(super) const PAPER: (f32, f32) = (100.0, 56.0);

type P = (f32, f32);

/// One stroke of a picture.
#[derive(Clone, Debug)]
pub(super) enum Mark {
    /// A line that was there, one the tool makes, and one that only helps.
    Old(Vec<P>),
    New(Vec<P>),
    Dash(Vec<P>),
    /// A face that was there, and one the tool makes (convex).
    Face(Vec<P>),
    Fill(Vec<P>),
    /// The mouse goes from one place to the other.
    Arrow(P, P),
    /// A click, and its number.
    Click(P, u8),
    /// Words.
    Text(P, &'static str),
}
use Mark::{Arrow, Click, Dash, Face, Fill, New, Old, Text};

/// Points round an ellipse, from angle `a` to `b` (degrees, turning left).
fn arc(c: P, rx: f32, ry: f32, a: f32, b: f32) -> Vec<P> {
    (0..=24)
        .map(|k| {
            let t = (a + (b - a) * k as f32 / 24.0).to_radians();
            (c.0 + rx * t.cos(), c.1 - ry * t.sin())
        })
        .collect()
}

fn ring(c: P, rx: f32, ry: f32) -> Vec<P> {
    arc(c, rx, ry, 0.0, 360.0)
}

/// A closed outline.
fn closed(p: &[P]) -> Vec<P> {
    p.iter().chain(p.first()).copied().collect()
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> [P; 4] {
    [(x, y), (x + w, y), (x + w, y + h), (x, y + h)]
}

/// How far a box's back is shifted.
const BACK: P = (9.0, -6.0);

/// The lines of a box seen from the front, right and above: `x`, `y` is
/// the front's top left corner.
fn cuboid(x: f32, y: f32, w: f32, h: f32) -> [Vec<P>; 3] {
    let (dx, dy) = BACK;
    [
        closed(&rect(x, y, w, h)),
        vec![
            (x, y),
            (x + dx, y + dy),
            (x + w + dx, y + dy),
            (x + w + dx, y + h + dy),
            (x + w, y + h),
        ],
        vec![(x + w, y), (x + w + dx, y + dy)],
    ]
}

/// A box's top face.
fn top(x: f32, y: f32, w: f32) -> Vec<P> {
    let (dx, dy) = BACK;
    vec![(x, y), (x + dx, y + dy), (x + w + dx, y + dy), (x + w, y)]
}

fn old_box(x: f32, y: f32, w: f32, h: f32) -> Vec<Mark> {
    cuboid(x, y, w, h).into_iter().map(Old).collect()
}

fn new_box(x: f32, y: f32, w: f32, h: f32) -> Vec<Mark> {
    cuboid(x, y, w, h).into_iter().map(New).collect()
}

/// Two overlapping boxes from the side, for the solid tools.
const FIRST: P = (26.0, 10.0);
const SECOND: P = (44.0, 22.0);
const SOLID: P = (30.0, 24.0);

/// The picture for a tool the session runs.
pub(super) fn picture(tool: &str) -> Vec<Mark> {
    let (a, b) = (
        rect(FIRST.0, FIRST.1, SOLID.0, SOLID.1),
        rect(SECOND.0, SECOND.1, SOLID.0, SOLID.1),
    );
    let both = [
        FIRST,
        (56.0, 10.0),
        (56.0, 22.0),
        (74.0, 22.0),
        (74.0, 46.0),
        SECOND_LOW,
        (44.0, 34.0),
        (26.0, 34.0),
    ];
    const SECOND_LOW: P = (44.0, 46.0);
    let overlap = rect(44.0, 22.0, 12.0, 12.0);
    let bite = [
        FIRST,
        (56.0, 10.0),
        (56.0, 22.0),
        (44.0, 22.0),
        (44.0, 34.0),
        (26.0, 34.0),
    ];
    let clicks = [Click((32.0, 16.0), 1), Click((68.0, 40.0), 2)];
    let mut out = match tool {
        s::SELECT => {
            let mut m = vec![Fill(rect(18.0, 20.0, 26.0, 24.0).to_vec())];
            m.extend(old_box(18.0, 20.0, 26.0, 24.0));
            m.extend(old_box(62.0, 24.0, 18.0, 20.0));
            m.extend([
                New(closed(&rect(18.0, 20.0, 26.0, 24.0))),
                Click((31.0, 32.0), 1),
            ]);
            m
        }
        s::ERASE => vec![
            Old(vec![(20.0, 12.0), (80.0, 12.0)]),
            Old(vec![(20.0, 44.0), (80.0, 44.0)]),
            Dash(vec![(20.0, 28.0), (80.0, 28.0)]),
            Arrow((44.0, 18.0), (56.0, 38.0)),
        ],
        s::LINE => vec![
            New(vec![(18.0, 42.0), (44.0, 14.0), (80.0, 34.0)]),
            Click((18.0, 42.0), 1),
            Click((44.0, 14.0), 2),
            Click((80.0, 34.0), 3),
        ],
        s::FREEHAND | s::CURVE => {
            let wave: Vec<P> = (0..=24)
                .map(|k| {
                    let t = k as f32 / 24.0;
                    (
                        16.0 + 68.0 * t,
                        28.0 - 14.0 * (t * std::f32::consts::TAU).sin(),
                    )
                })
                .collect();
            if tool == s::CURVE {
                vec![
                    Dash(vec![(16.0, 28.0), (38.0, 6.0), (62.0, 50.0), (84.0, 28.0)]),
                    New(wave),
                    Click((16.0, 28.0), 1),
                    Click((38.0, 7.0), 2),
                    Click((62.0, 49.0), 3),
                    Click((84.0, 28.0), 4),
                ]
            } else {
                vec![
                    New(wave),
                    Click((16.0, 28.0), 1),
                    Arrow((70.0, 38.0), (84.0, 28.0)),
                ]
            }
        }
        s::RECT => vec![
            Fill(rect(24.0, 12.0, 52.0, 32.0).to_vec()),
            New(closed(&rect(24.0, 12.0, 52.0, 32.0))),
            Click((24.0, 44.0), 1),
            Click((76.0, 12.0), 2),
        ],
        s::RRECT => {
            let p = [(20.0, 38.0), (62.0, 48.0), (69.0, 20.0), (27.0, 10.0)];
            vec![
                Fill(p.to_vec()),
                New(closed(&p)),
                Click(p[0], 1),
                Click(p[1], 2),
                Click(p[2], 3),
            ]
        }
        s::CIRCLE => vec![
            Fill(ring((50.0, 28.0), 20.0, 20.0)),
            New(ring((50.0, 28.0), 20.0, 20.0)),
            Dash(vec![(50.0, 28.0), (70.0, 28.0)]),
            Click((50.0, 28.0), 1),
            Click((70.0, 28.0), 2),
        ],
        s::POLYGON => {
            let p: Vec<P> = (0..6)
                .map(|k| {
                    let t = (k as f32 * 60.0).to_radians();
                    (50.0 + 21.0 * t.cos(), 28.0 - 21.0 * t.sin())
                })
                .collect();
            vec![
                Fill(p.clone()),
                New(closed(&p)),
                Click((50.0, 28.0), 1),
                Click(p[0], 2),
            ]
        }
        s::ARC | s::ARC2 => vec![
            Dash(vec![(22.0, 40.0), (78.0, 40.0)]),
            New(arc((50.0, 40.0), 28.0, 26.0, 0.0, 180.0)),
            Click((22.0, 40.0), 1),
            Click((78.0, 40.0), 2),
            Click((50.0, 14.0), 3),
        ],
        s::ARC3 => vec![
            New(arc((50.0, 40.0), 28.0, 26.0, 0.0, 180.0)),
            Click((22.0, 40.0), 1),
            Click((40.0, 15.7), 2),
            Click((78.0, 40.0), 3),
        ],
        s::ARC_CENTRE | s::PIE => {
            let (c, from, to) = ((40.0, 44.0), (74.0, 44.0), (57.0, 14.6));
            let curve = arc(c, 34.0, 34.0, 0.0, 60.0);
            let mut m = Vec::new();
            if tool == s::PIE {
                let mut p = curve.clone();
                p.push(c);
                m.push(Fill(p));
                m.push(New(vec![from, c, to]));
            } else {
                m.push(Dash(vec![from, c, to]));
            }
            m.extend([New(curve), Click(c, 1), Click(from, 2), Click(to, 3)]);
            m
        }
        s::PUSH => {
            let mut m = old_box(32.0, 34.0, 28.0, 14.0);
            m.push(Fill(top(32.0, 16.0, 28.0)));
            m.extend(new_box(32.0, 16.0, 28.0, 32.0));
            m.push(Arrow((50.5, 31.0), (50.5, 13.0)));
            m
        }
        s::MOVE => {
            let mut m = old_box(14.0, 24.0, 20.0, 20.0);
            m.extend(new_box(60.0, 24.0, 20.0, 20.0));
            m.extend([
                Arrow((14.0, 49.0), (60.0, 49.0)),
                Click((14.0, 44.0), 1),
                Click((60.0, 44.0), 2),
            ]);
            m
        }
        s::ROTATE => {
            let (c, k) = ((34.0, 44.0), 30f32.to_radians());
            let turn = |p: P| {
                let (x, y) = (p.0 - c.0, p.1 - c.1);
                (
                    c.0 + x * k.cos() + y * k.sin(),
                    c.1 - x * k.sin() + y * k.cos(),
                )
            };
            let from = rect(34.0, 32.0, 36.0, 12.0);
            vec![
                Old(closed(&from)),
                New(closed(&from.map(turn))),
                Dash(arc(c, 42.0, 42.0, 0.0, 30.0)),
                Click(c, 1),
                Click((76.0, 44.0), 2),
                Click(turn((76.0, 44.0)), 3),
            ]
        }
        s::SCALE => vec![
            Old(closed(&rect(26.0, 26.0, 24.0, 18.0))),
            New(closed(&rect(26.0, 11.0, 44.0, 33.0))),
            Arrow((50.0, 26.0), (68.0, 12.5)),
            Click((50.0, 26.0), 1),
        ],
        s::OFFSET => vec![
            Old(closed(&rect(22.0, 8.0, 56.0, 40.0))),
            New(closed(&rect(32.0, 18.0, 36.0, 20.0))),
            Arrow((50.0, 8.0), (50.0, 18.0)),
        ],
        s::TAPE => vec![
            Old(vec![(18.0, 42.0), (82.0, 42.0)]),
            Dash(vec![(18.0, 18.0), (82.0, 18.0)]),
            Arrow((50.0, 42.0), (50.0, 18.0)),
            Click((50.0, 42.0), 1),
            Click((50.0, 18.0), 2),
        ],
        s::PROTRACTOR => vec![
            Old(vec![(22.0, 44.0), (80.0, 44.0)]),
            New(arc((22.0, 44.0), 24.0, 24.0, 0.0, 35.0)),
            Dash(vec![(22.0, 44.0), (71.0, 9.7)]),
            Click((22.0, 44.0), 1),
            Click((80.0, 44.0), 2),
            Click((71.0, 9.7), 3),
        ],
        s::FILLET => {
            let mut edge = vec![(24.0, 46.0), (24.0, 28.0)];
            edge.extend(arc((42.0, 28.0), 18.0, 18.0, 180.0, 90.0));
            edge.extend([(78.0, 10.0), (78.0, 46.0), (24.0, 46.0)]);
            vec![
                Dash(vec![(24.0, 28.0), (24.0, 10.0), (42.0, 10.0)]),
                New(edge),
                Click((24.0, 10.0), 1),
                Arrow((25.0, 11.0), (36.0, 22.0)),
            ]
        }
        s::SHELL => {
            let mut m = old_box(28.0, 20.0, 34.0, 26.0);
            m.extend([
                Fill(top(28.0, 20.0, 34.0)),
                New(closed(&[
                    (32.5, 18.8),
                    (38.5, 15.2),
                    (66.5, 15.2),
                    (60.5, 18.8),
                ])),
                Dash(closed(&rect(32.0, 22.0, 26.0, 20.0))),
                Click((49.5, 17.0), 1),
            ]);
            m
        }
        s::FOLLOW => {
            let path = arc((24.0, 44.0), 42.0, 32.0, 90.0, 0.0);
            vec![
                New(arc((24.0, 44.0), 48.0, 38.0, 90.0, 0.0)),
                New(arc((24.0, 44.0), 36.0, 26.0, 90.0, 0.0)),
                Dash(path),
                Fill(ring((24.0, 12.0), 3.0, 6.0)),
                New(ring((24.0, 12.0), 3.0, 6.0)),
                Click((24.0, 12.0), 1),
                Click((66.0, 44.0), 2),
            ]
        }
        s::LOFT => vec![
            Fill(vec![(26.0, 44.0), (36.0, 14.0), (64.0, 14.0), (74.0, 44.0)]),
            New(ring((50.0, 14.0), 14.0, 4.0)),
            New(ring((50.0, 44.0), 24.0, 6.0)),
            New(vec![(26.0, 44.0), (36.0, 14.0)]),
            New(vec![(74.0, 44.0), (64.0, 14.0)]),
            Click((50.0, 50.0), 1),
            Click((50.0, 18.0), 2),
        ],
        s::PAINT => {
            let mut m = vec![Fill(rect(32.0, 18.0, 30.0, 28.0).to_vec())];
            m.extend(old_box(32.0, 18.0, 30.0, 28.0));
            m.push(Click((47.0, 32.0), 1));
            m
        }
        s::TEXTURE => {
            let mut m = vec![Old(closed(&rect(24.0, 8.0, 52.0, 40.0)))];
            for k in 1..4 {
                let x = 24.0 + 13.0 * k as f32;
                m.push(New(vec![(x, 8.0), (x, 48.0)]));
            }
            m.extend([
                New(vec![(24.0, 21.0), (76.0, 21.0)]),
                New(vec![(24.0, 34.0), (76.0, 34.0)]),
                Arrow((37.0, 34.0), (50.0, 21.0)),
                Click((37.0, 34.0), 1),
            ]);
            m
        }
        s::ORBIT => {
            let mut m = old_box(38.0, 22.0, 18.0, 16.0);
            m.extend([
                New(arc((50.0, 30.0), 34.0, 14.0, 200.0, 335.0)),
                Arrow((78.0, 37.6), (82.0, 34.0)),
            ]);
            m
        }
        s::PAN => {
            let mut m = old_box(20.0, 24.0, 18.0, 16.0);
            m.extend([
                Arrow((50.0, 30.0), (76.0, 30.0)),
                Arrow((50.0, 30.0), (50.0, 10.0)),
            ]);
            m
        }
        s::ZOOM => {
            let mut m = old_box(20.0, 30.0, 10.0, 9.0);
            m.extend(new_box(52.0, 18.0, 26.0, 26.0));
            m.push(Arrow((38.0, 40.0), (38.0, 16.0)));
            m
        }
        s::WINDOW => {
            let mut m = old_box(42.0, 24.0, 16.0, 14.0);
            m.extend([
                Dash(closed(&rect(32.0, 10.0, 42.0, 34.0))),
                Arrow((32.0, 10.0), (74.0, 44.0)),
                Click((32.0, 10.0), 1),
            ]);
            m
        }
        s::WALK => vec![
            Old(vec![(10.0, 50.0), (44.0, 18.0)]),
            Old(vec![(90.0, 50.0), (56.0, 18.0)]),
            Old(vec![(10.0, 18.0), (90.0, 18.0)]),
            Arrow((50.0, 48.0), (50.0, 24.0)),
        ],
        s::LOOK => vec![
            New(arc((50.0, 40.0), 30.0, 26.0, 30.0, 150.0)),
            New(arc((50.0, 16.0), 30.0, 26.0, 210.0, 330.0)),
            Old(ring((50.0, 28.0), 7.0, 7.0)),
            Arrow((62.0, 28.0), (84.0, 28.0)),
            Arrow((38.0, 28.0), (16.0, 28.0)),
        ],
        s::POINT_LIGHT | s::SPOT_LIGHT | s::AREA_LIGHT => {
            let mut m = vec![Old(closed(&[
                (12.0, 46.0),
                (34.0, 34.0),
                (88.0, 34.0),
                (66.0, 46.0),
            ]))];
            match tool {
                s::AREA_LIGHT => m.push(New(closed(&[
                    (34.0, 14.0),
                    (44.0, 8.0),
                    (66.0, 8.0),
                    (56.0, 14.0),
                ]))),
                _ => m.push(New(ring((50.0, 11.0), 4.0, 4.0))),
            }
            if tool == s::SPOT_LIGHT {
                m.push(New(vec![(47.0, 14.0), (34.0, 40.0)]));
                m.push(New(vec![(53.0, 14.0), (66.0, 40.0)]));
            }
            m.push(Click((50.0, 40.0), 1));
            m.push(Arrow((50.0, 37.0), (50.0, 18.0)));
            m.push(Click((50.0, 11.0), 2));
            m
        }
        s::AXES_TOOL | s::CPLANE_TOOL => {
            let o = (42.0, 38.0);
            let mut m = Vec::new();
            if tool == s::CPLANE_TOOL {
                let p = [(16.0, 44.0), (34.0, 24.0), (84.0, 24.0), (66.0, 44.0)];
                m.push(Fill(p.to_vec()));
                m.push(New(closed(&p)));
                m.push(Arrow((50.0, 34.0), (50.0, 8.0)));
                m.push(Click((50.0, 34.0), 1));
            } else {
                m.push(Arrow(o, (78.0, 46.0)));
                m.push(Arrow(o, (68.0, 20.0)));
                m.push(Arrow(o, (42.0, 8.0)));
                m.push(Click(o, 1));
                m.push(Click((66.0, 43.3), 2));
                m.push(Click((59.0, 26.2), 3));
            }
            m
        }
        s::MIRROR_TOOL => vec![
            Old(closed(&[(16.0, 44.0), (42.0, 44.0), (42.0, 14.0)])),
            Dash(vec![(50.0, 5.0), (50.0, 51.0)]),
            Fill(vec![(84.0, 44.0), (58.0, 44.0), (58.0, 14.0)]),
            New(closed(&[(84.0, 44.0), (58.0, 44.0), (58.0, 14.0)])),
        ],
        s::ARRAY_TOOL => {
            let mut m = old_box(12.0, 26.0, 12.0, 14.0);
            for k in 1..4 {
                m.extend(new_box(12.0 + 19.0 * k as f32, 26.0, 12.0, 14.0));
            }
            m.push(Arrow((12.0, 47.0), (31.0, 47.0)));
            m
        }
        s::PRIM_TOOL => {
            let mut m = new_box(14.0, 20.0, 20.0, 24.0);
            m.extend([
                New(ring((66.0, 16.0), 14.0, 4.5)),
                New(arc((66.0, 42.0), 14.0, 4.5, 180.0, 360.0)),
                New(vec![(52.0, 16.0), (52.0, 42.0)]),
                New(vec![(80.0, 16.0), (80.0, 42.0)]),
                Click((14.0, 44.0), 1),
            ]);
            m
        }
        s::TRIM_TOOL => vec![
            Old(vec![(50.0, 6.0), (50.0, 50.0)]),
            New(vec![(16.0, 28.0), (50.0, 28.0)]),
            Dash(vec![(50.0, 28.0), (84.0, 28.0)]),
            Click((68.0, 28.0), 1),
        ],
        s::PROJECT_TOOL => vec![
            Old(ring((50.0, 10.0), 16.0, 5.0)),
            Face(vec![(16.0, 50.0), (32.0, 34.0), (84.0, 34.0), (68.0, 50.0)]),
            Old(closed(&[
                (16.0, 50.0),
                (32.0, 34.0),
                (84.0, 34.0),
                (68.0, 50.0),
            ])),
            Dash(vec![(34.0, 10.0), (34.0, 42.0)]),
            Dash(vec![(66.0, 10.0), (66.0, 42.0)]),
            New(ring((50.0, 42.0), 16.0, 5.0)),
        ],
        s::DRAFT_TOOL => vec![
            Old(vec![(30.0, 10.0), (30.0, 46.0)]),
            Dash(vec![(70.0, 10.0), (70.0, 46.0)]),
            New(closed(&[
                (30.0, 46.0),
                (70.0, 46.0),
                (60.0, 10.0),
                (30.0, 10.0),
            ])),
            Arrow((74.0, 12.0), (62.0, 12.0)),
        ],
        s::HOLE_TOOL => {
            let mut m = old_box(20.0, 26.0, 48.0, 20.0);
            m.extend([
                Fill(ring((48.5, 23.0), 9.0, 2.2)),
                New(ring((48.5, 23.0), 9.0, 2.2)),
                Dash(vec![(39.5, 23.0), (39.5, 46.0)]),
                Dash(vec![(57.5, 23.0), (57.5, 46.0)]),
                Click((48.5, 23.0), 1),
            ]);
            m
        }
        s::DEFORM_TOOL => vec![
            Old(closed(&rect(14.0, 12.0, 14.0, 34.0))),
            New(arc((84.0, 46.0), 42.0, 36.0, 180.0, 110.0)),
            New(arc((84.0, 46.0), 28.0, 22.0, 180.0, 110.0)),
            New(vec![(42.0, 46.0), (56.0, 46.0)]),
            New(vec![(69.6, 12.2), (74.4, 25.3)]),
            Arrow((32.0, 28.0), (42.0, 28.0)),
        ],
        s::LAYFLAT_TOOL => vec![
            Old(vec![(8.0, 48.0), (92.0, 48.0)]),
            Old(closed(&[
                (14.0, 34.0),
                (34.0, 14.0),
                (41.0, 21.0),
                (21.0, 41.0),
            ])),
            Arrow((42.0, 34.0), (52.0, 42.0)),
            New(closed(&rect(56.0, 38.0, 28.0, 10.0))),
        ],
        s::UNFOLD_TOOL => {
            let mut m = old_box(10.0, 26.0, 14.0, 14.0);
            m.push(Arrow((38.0, 30.0), (46.0, 30.0)));
            for (x, y) in [(50.0, 23.0), (61.0, 23.0), (72.0, 23.0), (83.0, 23.0)] {
                m.push(New(closed(&rect(x, y, 11.0, 11.0))));
            }
            m.push(New(closed(&rect(61.0, 12.0, 11.0, 11.0))));
            m.push(New(closed(&rect(61.0, 34.0, 11.0, 11.0))));
            m
        }
        s::SECTION_TOOL => {
            let mut m = old_box(26.0, 20.0, 40.0, 26.0);
            m.extend([
                Fill(vec![(46.0, 20.0), (55.0, 14.0), (55.0, 40.0), (46.0, 46.0)]),
                New(closed(&[
                    (43.0, 14.0),
                    (58.0, 4.0),
                    (58.0, 42.0),
                    (43.0, 52.0),
                ])),
                Arrow((50.0, 30.0), (76.0, 30.0)),
                Click((50.0, 30.0), 1),
            ]);
            m
        }
        s::DIM_TOOL => vec![
            Old(vec![(20.0, 44.0), (80.0, 44.0)]),
            New(vec![(20.0, 41.0), (20.0, 16.0)]),
            New(vec![(80.0, 41.0), (80.0, 16.0)]),
            New(vec![(20.0, 20.0), (80.0, 20.0)]),
            Text((50.0, 13.0), "2.50 m"),
            Click((20.0, 44.0), 1),
            Click((80.0, 44.0), 2),
            Click((50.0, 20.0), 3),
        ],
        s::TEXT_TOOL => vec![
            Dash(closed(&rect(24.0, 14.0, 52.0, 26.0))),
            Text((50.0, 27.0), "Prism"),
            Click((24.0, 40.0), 1),
        ],
        "solid.union" => vec![Fill(a.to_vec()), Fill(b.to_vec()), New(closed(&both))],
        "solid.isect" => vec![
            Old(closed(&a)),
            Old(closed(&b)),
            Fill(overlap.to_vec()),
            New(closed(&overlap)),
        ],
        "solid.sub" | "solid.trim" => {
            // The first is the cutter: the second keeps what it leaves.
            let left = [
                (56.0, 22.0),
                (74.0, 22.0),
                (74.0, 46.0),
                (44.0, 46.0),
                (44.0, 34.0),
                (56.0, 34.0),
            ];
            let first = if tool == "solid.trim" { Old } else { Dash };
            vec![first(closed(&a)), New(closed(&left))]
        }
        "solid.split" => vec![
            New(closed(&bite)),
            New(closed(&overlap)),
            New(closed(&both)),
            Fill(overlap.to_vec()),
        ],
        s::HINGE_TOOL => vec![
            Old(closed(&rect(18.0, 12.0, 28.0, 34.0))),
            Dash(vec![(48.0, 5.0), (48.0, 51.0)]),
            New(closed(&[
                (50.0, 12.0),
                (76.0, 6.0),
                (76.0, 40.0),
                (50.0, 46.0),
            ])),
            Arrow((80.0, 34.0), (84.0, 20.0)),
        ],
        s::SLIDE_TOOL => vec![
            Old(closed(&rect(12.0, 34.0, 76.0, 8.0))),
            New(closed(&rect(22.0, 18.0, 22.0, 16.0))),
            Arrow((50.0, 26.0), (80.0, 26.0)),
        ],
        s::BALL_TOOL => vec![
            Old(arc((50.0, 34.0), 15.0, 15.0, 160.0, 380.0)),
            New(ring((50.0, 34.0), 11.0, 11.0)),
            New(vec![(50.0, 23.0), (50.0, 6.0)]),
            Dash(arc((50.0, 34.0), 26.0, 26.0, 50.0, 130.0)),
        ],
        s::FIXED_TOOL => vec![
            Old(closed(&rect(20.0, 16.0, 30.0, 26.0))),
            New(closed(&rect(50.0, 16.0, 30.0, 26.0))),
            Click((50.0, 29.0), 1),
        ],
        _ => Vec::new(),
    };
    if tool.starts_with("solid.") && !out.is_empty() {
        out.extend(clicks);
    }
    out
}

/// Draw `tool`'s picture across `ui`'s width. Nothing if it has none.
pub(super) fn show(ui: &mut egui::Ui, tool: &str) {
    let marks = picture(tool);
    if marks.is_empty() {
        return;
    }
    let w = ui.available_width();
    let (r, _) = ui.allocate_exact_size(vec2(w, w * PAPER.1 / PAPER.0), egui::Sense::hover());
    draw(ui.painter(), r, &marks);
}

fn draw(p: &Painter, r: Rect, marks: &[Mark]) {
    let k = r.width() / PAPER.0;
    let at = |q: &P| pos2(r.left() + q.0 * k, r.top() + q.1 * k);
    let all = |l: &[P]| -> Vec<Pos2> { l.iter().map(at).collect() };
    let thin = |c: Color32| Stroke::new(size::HINT_LINE, c);
    for m in marks {
        match m {
            Mark::Old(l) => {
                p.add(Shape::line(all(l), thin(color::MUTED)));
            }
            Mark::New(l) => {
                p.add(Shape::line(all(l), thin(color::ACCENT)));
            }
            Mark::Dash(l) => {
                p.extend(Shape::dashed_line(
                    &all(l),
                    thin(color::MUTED),
                    size::HINT_DASH,
                    size::HINT_DASH,
                ));
            }
            Mark::Face(l) | Mark::Fill(l) => {
                let c = if matches!(m, Mark::Fill(_)) {
                    color::ACCENT
                } else {
                    color::MUTED
                };
                p.add(Shape::convex_polygon(
                    all(l),
                    c.gamma_multiply(color::BOX_FILL),
                    Stroke::NONE,
                ));
            }
            Mark::Arrow(a, b) => {
                let (a, b) = (at(a), at(b));
                let ink = thin(color::INK_BRIGHT);
                p.line_segment([a, b], ink);
                let back = (a - b).normalized() * size::HINT_ARROW;
                for side in [back.rot90(), -back.rot90()] {
                    p.line_segment([b, b + back + side * 0.5], ink);
                }
            }
            Mark::Click(..) | Mark::Text(..) => {}
        }
    }
    // The words and the clicks go on top of every line.
    for m in marks {
        match m {
            Mark::Click(q, n) => {
                p.circle_filled(at(q), size::HINT_CLICK, color::INK_BRIGHT);
                p.text(
                    at(q),
                    Align2::CENTER_CENTER,
                    n,
                    theme::mono_small(),
                    color::CURSOR_INK,
                );
            }
            Mark::Text(q, t) => {
                p.text(
                    at(q),
                    Align2::CENTER_CENTER,
                    *t,
                    theme::body_strong(),
                    color::ACCENT,
                );
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every tool that can be picked has a picture, and it stays on its
    /// paper.
    #[test]
    fn every_tool_has_a_picture_that_fits() {
        for t in s::TOOLS {
            let marks = picture(t);
            assert!(!marks.is_empty(), "{t} has no picture");
            for m in marks {
                let pts = match m {
                    Old(l) | New(l) | Dash(l) | Face(l) | Fill(l) => l,
                    Arrow(a, b) => vec![a, b],
                    Click(p, _) | Text(p, _) => vec![p],
                };
                for (x, y) in pts {
                    assert!(
                        (2.0..=PAPER.0 - 2.0).contains(&x) && (2.0..=PAPER.1 - 2.0).contains(&y),
                        "{t}: {x}, {y}"
                    );
                }
            }
        }
    }
}
