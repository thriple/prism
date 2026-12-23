//! Lamps (brief 69 part 3): the Add Light tools, dragging a lamp or what it
//! aims at in Select, their outlines, and the Lights window's requests.
//!
//! - **Tool:** click what it should light, then where the lamp goes: it
//!   lifts off along the face's normal, or goes to a point it snaps to; a
//!   typed distance and Enter sets it too.
//! - **Select:** a click on a lamp picks it; a drag moves it, or the point
//!   it aims at. The arrows lock an axis. Esc puts it back.
//! - Lamps are in the world, whichever group is open, and change no
//!   geometry: only the Render View shows their light.

use prism_doc::{Command, Environment, Image, Light, LightId, LightKind, RenderSettings};
use prism_infer::Kind;
use prism_math::{DVec2, DVec3};
use prism_view::View;
use prism_view::overlay::{Line, Mark, Overlay, Shape};

use super::annotations::Ann;
use super::sections::line_param;
use super::{BOX_MIN, SELECT, Session};

pub const POINT_LIGHT: &str = "tool.pointlight";
pub const SPOT_LIGHT: &str = "tool.spotlight";
pub const AREA_LIGHT: &str = "tool.arealight";

/// Whether a tool adds a lamp.
pub fn light_tool(t: &str) -> bool {
    matches!(t, POINT_LIGHT | SPOT_LIGHT | AREA_LIGHT)
}

fn kind_of(tool: &str) -> &'static str {
    match tool {
        SPOT_LIGHT => "Spot",
        AREA_LIGHT => "Area",
        _ => "Point",
    }
}

/// How near the cursor must be to a lamp's handle, pixels.
const HANDLE_PX: f64 = 10.0;
/// The sides a circle is drawn with.
const SIDES: usize = 32;

/// A lamp being placed: what it lights, and the lamp's place so far.
#[derive(Clone, Copy, Debug)]
pub(super) struct Place {
    target: DVec3,
    normal: DVec3,
    at: Option<DVec3>,
}

/// A lamp being dragged: as it was, and as it is shown.
#[derive(Clone, Debug)]
pub(super) struct Dragged {
    id: LightId,
    /// The point it aims at is dragged, not the lamp.
    aim: bool,
    down: DVec2,
    was: Light,
    now: Light,
}

/// A lamp's size, typed in the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LightField {
    Radius,
    Width,
    Height,
}

/// What the Lights window asks for.
#[derive(Clone, Debug, PartialEq)]
pub enum LightOp {
    Pick(LightId),
    /// A changed lamp; changes with the same name one after another (a
    /// slider's drag) are one undo step.
    Edit(LightId, Light, &'static str),
    /// A size as typed.
    Size(LightId, LightField, String),
    Delete(LightId),
    /// Show only this lamp's light, or all again.
    Solo(LightId),
    Environment(Environment, &'static str),
}

#[derive(Clone, Debug, PartialEq)]
pub struct LightRow {
    pub id: LightId,
    pub light: Light,
    pub picked: bool,
    pub solo: bool,
    /// Its sizes, as shown.
    pub sizes: Vec<(LightField, &'static str, String)>,
}

/// The Lights window.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LightsPanel {
    pub rows: Vec<LightRow>,
    pub environment: Environment,
    /// The sky image's size in pixels.
    pub image: Option<[u32; 2]>,
}

impl Session {
    /// The lamps as shown now: a dragged one where it is.
    pub fn lights(&self) -> Vec<(LightId, Light)> {
        self.doc
            .assembly()
            .lights()
            .0
            .iter()
            .map(|(id, l)| {
                let shown = self.light_drag.as_ref().filter(|d| d.id == *id);
                (*id, shown.map_or(l, |d| &d.now).clone())
            })
            .collect()
    }

    /// The lamp that shines alone, if one does.
    pub fn light_solo(&self) -> Option<LightId> {
        self.light_solo
            .filter(|id| self.doc.assembly().light(*id).is_some())
    }

    pub fn environment(&self) -> &Environment {
        self.doc.assembly().environment()
    }

    pub fn render(&self) -> &RenderSettings {
        self.doc.assembly().render()
    }

    /// Change the render settings; changes with the same name one after
    /// another (a slider's drag) are one undo step.
    pub fn set_render(&mut self, settings: RenderSettings, what: &str) {
        if settings.sound() && settings != *self.render() {
            self.light_slide(format!("render {what}"), Command::SetRender { settings });
        }
    }

    /// Focus the Render View on what is at a place in the picture (0 to 1
    /// across and down). False if nothing is there.
    pub fn focus_at(&mut self, across: f64, down: f64, shape: f64) -> bool {
        // The picture has the viewport's shape: any size will do.
        let (w, h) = (1000.0 * shape, 1000.0);
        let view = View::with_lens(&self.camera(), w, h, self.lens());
        let (o, d) = view.ray(DVec2::new(across * w, down * h));
        let ground = (d.z < 0.0 && o.z > 0.0).then(|| -o.z / d.z);
        let Some(t) = self.scene().ray_face(o, d).map(|(_, t)| t).or(ground) else {
            return false;
        };
        let now = *self.render();
        let settings = RenderSettings {
            focus: Some(o + d * t),
            // With all sharp, focusing would show nothing.
            blur: if now.blur > 0.0 { now.blur } else { 0.03 },
            ..now
        };
        self.set_render(settings, "focus");
        true
    }

    pub fn has_lights(&self) -> bool {
        !self.doc.assembly().lights().0.is_empty()
    }

    /// Run a lamp's command. The model is the same, so nothing of it is
    /// built again.
    pub(super) fn light_run(&mut self, c: Command) -> bool {
        let done = self.doc.run(c);
        self.light_slid = None;
        self.overlay_dirty = true;
        self.dirty = true;
        done
    }

    /// Add a lamp and pick it. None if a number in it is unusable.
    pub fn add_light(&mut self, light: Light) -> Option<LightId> {
        self.cancel();
        let id = LightId(self.doc.assembly().lights().1);
        self.light_run(Command::AddLight { light });
        self.doc.assembly().light(id)?;
        self.ann_select(Ann::Light(id));
        Some(id)
    }

    /// Change a lamp as one undo step (for the assistant).
    pub fn edit_light(&mut self, id: LightId, light: Light) {
        self.cancel();
        self.light_run(Command::EditLight { id, light });
    }

    /// A panorama for the sky. It has a sun of its own, so the drawn one
    /// goes out. One undo step.
    pub fn load_sky(&mut self, bytes: Vec<u8>) -> Result<(), &'static str> {
        let image = Image::read_sky(bytes)?;
        let environment = Environment {
            image: Some(image.id()),
            sun: 0.0,
            ..self.environment().clone()
        };
        self.cancel();
        self.light_run(Command::Batch {
            commands: vec![
                Command::AddImage { image },
                Command::SetEnvironment { environment },
            ],
        });
        Ok(())
    }

    pub fn lights_panel(&self) -> LightsPanel {
        let environment = self.environment().clone();
        let solo = self.light_solo();
        LightsPanel {
            rows: self
                .lights()
                .into_iter()
                .map(|(id, light)| {
                    use LightField::{Height, Radius, Width};
                    let show = |x: f64| self.number.show(x);
                    LightRow {
                        id,
                        picked: self.light_sel == Some(id),
                        solo: solo == Some(id),
                        sizes: match light.kind {
                            LightKind::Point { radius } | LightKind::Spot { radius, .. } => {
                                vec![(Radius, "Radius", show(radius))]
                            }
                            LightKind::Area { width, height } => vec![
                                (Width, "Width", show(width)),
                                (Height, "Height", show(height)),
                            ],
                        },
                        light,
                    }
                })
                .collect(),
            image: environment
                .image
                .as_ref()
                .and_then(|i| self.image(i))
                .map(|i| [i.width, i.height]),
            environment,
        }
    }

    /// Run a request of the Lights window; why it was refused, if it was.
    pub fn light_input(&mut self, op: LightOp) -> Option<&'static str> {
        match op {
            LightOp::Pick(id) => self.ann_select(Ann::Light(id)),
            LightOp::Edit(id, light, what) => {
                self.light_slide(format!("{} {what}", id.0), Command::EditLight { id, light });
            }
            LightOp::Environment(environment, what) => {
                self.light_slide(what.to_owned(), Command::SetEnvironment { environment });
            }
            LightOp::Size(id, field, text) => {
                let mut light = self.doc.assembly().light(id)?.clone();
                let least = match field {
                    LightField::Radius => 0.0,
                    _ => f64::MIN_POSITIVE,
                };
                let Some(x) = self.number.length(text.trim()).filter(|x| *x >= least) else {
                    return Some(super::materials::NOT_A_SIZE);
                };
                match (&mut light.kind, field) {
                    (LightKind::Point { radius } | LightKind::Spot { radius, .. }, _) => {
                        *radius = x;
                    }
                    (LightKind::Area { width, .. }, LightField::Width) => *width = x,
                    (LightKind::Area { height, .. }, _) => *height = x,
                }
                self.light_run(Command::EditLight { id, light });
            }
            LightOp::Delete(id) => {
                self.light_run(Command::DeleteLight { id });
            }
            LightOp::Solo(id) => {
                self.light_solo = (self.light_solo() != Some(id)).then_some(id);
                self.overlay_dirty = true;
            }
        }
        self.dirty = true;
        None
    }

    /// A slider's change: right after another of the same slider it takes
    /// its place, so a drag is one undo step.
    fn light_slide(&mut self, what: String, c: Command) {
        let again = self
            .light_slid
            .as_ref()
            .is_some_and(|(was, rev)| *was == what && *rev == self.doc.revision());
        if again {
            self.doc.undo();
        }
        self.light_run(c);
        self.light_slid = Some((what, self.doc.revision()));
    }

    /// Render > Lights: what is done to the picked lamp, or the newest.
    pub(super) fn light_action(&mut self, what: &str) {
        let all = self.doc.assembly().lights().0;
        let Some(id) = self
            .light_sel
            .filter(|id| all.contains_key(id))
            .or_else(|| all.keys().next_back().copied())
        else {
            return;
        };
        self.cancel();
        match what {
            "lamp.switch" => {
                let mut light = self.doc.assembly().light(id).expect("listed").clone();
                light.on = !light.on;
                self.light_run(Command::EditLight { id, light });
            }
            "lamp.solo" => {
                self.light_input(LightOp::Solo(id));
            }
            _ => {
                self.light_run(Command::DeleteLight { id });
            }
        }
    }

    // ---------- the tool ----------

    /// Where axis locks and guides run from, while a lamp is placed or
    /// dragged.
    pub(super) fn light_start(&self) -> Option<DVec3> {
        self.light_place.map(|p| p.target).or_else(|| {
            let d = self.light_drag.as_ref()?;
            Some(if d.aim { d.was.target } else { d.was.at })
        })
    }

    /// The snapped point under the cursor, if it is one: not just somewhere
    /// on a face or in space.
    fn light_snap(&self) -> Option<DVec3> {
        self.inference
            .as_ref()
            .filter(|i| {
                !matches!(
                    i.kind,
                    Kind::OnFace | Kind::OnPlane | Kind::OnGround | Kind::Free
                )
            })
            .map(|i| i.point)
    }

    pub(super) fn light_hover(&mut self, s: DVec2, view: &View) {
        let snap = self.light_snap();
        let (o, d) = view.ray(s);
        if let Some(p) = &mut self.light_place {
            // Off the face it lights, not along it.
            let clear = |q: &DVec3| {
                let up = *q - p.target;
                up.dot(p.normal) > up.length() * 0.02
            };
            // Still on what it lights: no way to go is meant yet.
            let near = view
                .to_screen(p.target)
                .is_some_and(|(q, _)| q.distance(s) < HANDLE_PX);
            p.at = snap.filter(|_| !near).filter(clear).or_else(|| {
                if near {
                    return None;
                }
                let t = line_param(o, d, p.target, p.normal)?;
                Some(p.target + p.normal * t)
            });
            self.overlay_dirty = true;
            self.dirty = true;
            return;
        }
        let on = self
            .inference
            .as_ref()
            .filter(|i| i.kind != Kind::Free)
            .map(|i| i.point);
        if let Some(g) = &mut self.light_drag {
            if (s - g.down).abs().max_element() < BOX_MIN {
                return;
            }
            let from = if g.aim { g.was.target } else { g.was.at };
            // What it aims at lies on what is under the cursor; a lamp
            // hangs in space, as far away as it was.
            let to = if g.aim { on } else { snap }.or_else(|| {
                let k = d.dot(view.f);
                (k > prism_math::tol::UNIT_GUARD).then(|| o + d * ((from - o).dot(view.f) / k))
            });
            let mut now = g.was.clone();
            if let Some(p) = to {
                if g.aim {
                    now.target = p;
                } else {
                    now.at = p;
                }
            }
            if now.sound() {
                g.now = now;
            }
            self.overlay_dirty = true;
            self.dirty = true;
        }
    }

    pub(super) fn light_tool_press(&mut self, s: DVec2) {
        self.update_hover(s);
        match self.light_place {
            None => {
                if let Some(i) = self.inference.clone() {
                    self.light_place = Some(Place {
                        target: i.point,
                        normal: self.plane_normal(&i),
                        at: None,
                    });
                    self.set_lock(super::Lock::None);
                }
            }
            Some(p) => {
                if let Some(at) = p.at {
                    self.light_put(p, at);
                }
            }
        }
        self.overlay_dirty = true;
        self.dirty = true;
        self.refresh();
    }

    fn light_put(&mut self, p: Place, at: DVec3) {
        if at.distance(p.target) > self.scene.tol.dist {
            self.add_light(Light::new(kind_of(&self.tool), at, p.target));
        }
    }

    /// Enter with a typed distance: the lamp goes that far, the way it is
    /// shown (or straight off the face).
    pub(super) fn light_enter(&mut self, text: &str) -> bool {
        let (Some(p), Some(d)) = (self.light_place, self.number.length(text.trim())) else {
            return false;
        };
        let way =
            p.at.and_then(|at| (at - p.target).try_normalize())
                .unwrap_or(p.normal);
        self.light_put(p, p.target + way * d);
        self.refresh();
        true
    }

    pub(super) fn light_measurement(&self) -> Option<(&'static str, String)> {
        let p = self.light_place?;
        Some(("Distance", self.number.show(p.at?.distance(p.target))))
    }

    pub(super) fn light_hint(&self) -> Option<&'static str> {
        if light_tool(&self.tool) {
            return Some(if self.light_place.is_some() {
                "Click where the lamp goes, or type how far off + Enter · arrows lock an axis · Esc cancels"
            } else {
                "Click what the lamp should light. Its light shows in Render > Render View"
            });
        }
        if self.light_drag.is_some() {
            return Some("Let go where it goes · arrows lock an axis · Esc puts it back");
        }
        (self.tool == SELECT && self.light_sel.is_some())
            .then_some("Drag the lamp, or the diamond it aims at · Delete removes it")
    }

    // ---------- Select ----------

    /// The lamp whose handle is under the cursor, and whether it is the
    /// point it aims at (shown for the picked one only).
    pub(super) fn light_at(&self, s: DVec2, view: &View) -> Option<(LightId, bool)> {
        if !self.view.lights {
            return None;
        }
        let near = |p: DVec3| {
            let (q, _) = view.to_screen(p)?;
            Some(q.distance(s)).filter(|d| *d <= HANDLE_PX)
        };
        let all = self.doc.assembly().lights().0;
        if let Some(id) = self.light_sel
            && let Some(l) = all.get(&id)
            && near(l.at).is_none()
            && near(l.target).is_some()
        {
            return Some((id, true));
        }
        all.iter()
            .filter_map(|(id, l)| Some((near(l.at)?, *id)))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, id)| (id, false))
    }

    /// A press on a lamp in Select picks it and starts a drag.
    pub(super) fn light_press(&mut self, s: DVec2) -> bool {
        if self.tool != SELECT || self.ann_moving() || self.pasting() || self.press_alt {
            return false;
        }
        let Some((id, aim)) = self.light_at(s, &self.view()) else {
            return false;
        };
        let was = self.doc.assembly().light(id).expect("found").clone();
        self.ann_select(Ann::Light(id));
        self.light_drag = Some(Dragged {
            id,
            aim,
            down: s,
            now: was.clone(),
            was,
        });
        true
    }

    pub(super) fn light_release(&mut self) -> bool {
        let Some(d) = self.light_drag.take() else {
            return false;
        };
        if d.now != d.was {
            self.light_run(Command::EditLight {
                id: d.id,
                light: d.now,
            });
        }
        self.inference = None;
        self.set_lock(super::Lock::None);
        self.overlay_dirty = true;
        self.dirty = true;
        true
    }

    // ---------- drawing ----------

    pub(super) fn light_overlay(&self, o: &mut Overlay) {
        if let Some(p) = &self.light_place
            && let Some(at) = p.at
            && at.distance(p.target) > self.scene.tol.dist
        {
            self.draw_light(o, &Light::new(kind_of(&self.tool), at, p.target), true);
        }
        if self.view.lights {
            for (id, l) in self.lights() {
                self.draw_light(o, &l, self.light_sel == Some(id));
            }
        }
    }

    fn draw_light(&self, o: &mut Overlay, l: &Light, picked: bool) {
        let mut color = if picked {
            self.style.selected
        } else {
            self.style.feedback.light
        };
        if !l.on {
            color = self.style.feedback.free;
        }
        let mut path = |p: &[DVec3], dash: [f32; 2]| {
            o.lines.extend(p.windows(2).map(|w| Line {
                a: w[0],
                b: w[1],
                color,
                width: if picked { 2.0 } else { 1.5 },
                dash,
            }));
        };
        let (aim, u) = (l.aim(), l.across());
        let v = aim.cross(u);
        let solid = [0.0, 0.0];
        let circle = |c: DVec3, a: DVec3, b: DVec3, r: f64| -> Vec<DVec3> {
            (0..=SIDES)
                .map(|k| {
                    let t = k as f64 / SIDES as f64 * std::f64::consts::TAU;
                    c + (a * t.cos() + b * t.sin()) * r
                })
                .collect()
        };
        let far = l.at.distance(l.target);
        match l.kind {
            LightKind::Point { radius } => {
                for (a, b) in [(u, v), (v, aim), (aim, u)] {
                    path(&circle(l.at, a, b, radius), solid);
                }
            }
            LightKind::Spot { angle, .. } => {
                // The cone, a third of the way.
                let (len, half) = (far / 3.0, angle * 0.5);
                let (c, r) = (l.at + aim * (len * half.cos()), len * half.sin());
                path(&circle(c, u, v, r), solid);
                for side in [u, v, -u, -v] {
                    path(&[l.at, c + side * r], solid);
                }
            }
            LightKind::Area { width, height } => {
                let (a, b) = (u * (width * 0.5), v * (height * 0.5));
                let c = l.at;
                path(
                    &[c - a - b, c + a - b, c + a + b, c - a + b, c - a - b],
                    solid,
                );
                path(&[c, c + aim * (width.min(height) * 0.35)], solid);
            }
        }
        if picked {
            path(&[l.at, l.target], [6.0, 4.0]);
            o.marks.push(Mark {
                at: l.target,
                shape: Shape::Diamond,
                color,
                size: 5.0,
            });
        }
        o.marks.push(Mark {
            at: l.at,
            shape: Shape::Circle,
            color,
            size: 5.0,
        });
    }
}
