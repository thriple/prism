//! The Wheel Designer window (brief 57 part 4): make a wheel from the
//! selected tread, and change the selected wheel's tire and how its tread
//! lies on it. Every change is an input, so a recorded session replays.

use prism_doc::{Command, DefId, InstanceId, Wheel};

use super::Session;

pub const WHEEL_PICK: &str = "Select one group or component drawn flat as a tread, then Make Wheel";
pub const BAKE_NOTHING: &str = "This wheel has no tread to bake a normal map from";

/// One value of a wheel the window shows and changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum WheelField {
    Radius,
    Width,
    RimRadius,
    /// 0 to 100 %.
    Roundness,
    /// 0 (hard) to 100 % (soft).
    Pressure,
    /// The tread's relief, % of its own.
    Height,
    /// Sideways along the cross-section, a length.
    Shift,
    /// Across, % of the crown.
    Stretch,
    /// How many pitches round; 0 as many as fit.
    Pitches,
    /// The game version's detail: 0 low, 1 medium, 2 high.
    Detail,
}

impl WheelField {
    pub const ALL: [WheelField; 10] = [
        WheelField::Radius,
        WheelField::Width,
        WheelField::RimRadius,
        WheelField::Roundness,
        WheelField::Pressure,
        WheelField::Height,
        WheelField::Shift,
        WheelField::Stretch,
        WheelField::Pitches,
        WheelField::Detail,
    ];

    pub fn label(self) -> &'static str {
        match self {
            WheelField::Radius => "Radius",
            WheelField::Width => "Width",
            WheelField::RimRadius => "Rim radius",
            WheelField::Roundness => "Roundness",
            WheelField::Pressure => "Softness",
            WheelField::Height => "Tread height",
            WheelField::Shift => "Tread shift",
            WheelField::Stretch => "Tread stretch",
            WheelField::Pitches => "Pitches",
            WheelField::Detail => "Game detail",
        }
    }

    fn is_length(self) -> bool {
        matches!(
            self,
            WheelField::Radius | WheelField::Width | WheelField::RimRadius | WheelField::Shift
        )
    }

    pub(super) fn get(self, w: &Wheel) -> f64 {
        match self {
            WheelField::Radius => w.tire.radius,
            WheelField::Width => w.tire.width,
            WheelField::RimRadius => w.tire.rim_radius,
            WheelField::Roundness => w.tire.roundness * 100.0,
            WheelField::Pressure => w.tire.pressure * 100.0,
            WheelField::Height => w.fit.height * 100.0,
            WheelField::Shift => w.fit.shift,
            WheelField::Stretch => w.fit.stretch * 100.0,
            WheelField::Pitches => f64::from(w.fit.pitches.unwrap_or(0)),
            WheelField::Detail => match w.detail {
                prism_ops::tire::Detail::Low => 0.0,
                prism_ops::tire::Detail::Medium => 1.0,
                prism_ops::tire::Detail::High => 2.0,
            },
        }
    }

    /// `w` with this value set to `v` (as the window shows it).
    pub fn set(self, w: &Wheel, v: f64) -> Wheel {
        let mut w = w.clone();
        match self {
            WheelField::Radius => w.tire.radius = v,
            WheelField::Width => w.tire.width = v,
            WheelField::RimRadius => w.tire.rim_radius = v,
            WheelField::Roundness => w.tire.roundness = (v / 100.0).clamp(0.0, 1.0),
            WheelField::Pressure => w.tire.pressure = (v / 100.0).clamp(0.0, 1.0),
            WheelField::Height => w.fit.height = (v / 100.0).max(0.0),
            WheelField::Shift => w.fit.shift = v,
            WheelField::Stretch => w.fit.stretch = (v / 100.0).max(0.01),
            WheelField::Pitches => {
                w.fit.pitches = (v.round() >= 1.0).then(|| v.round().min(10_000.0) as u32);
            }
            WheelField::Detail => {
                w.detail = match v.round() as i64 {
                    i64::MIN..=0 => prism_ops::tire::Detail::Low,
                    1 => prism_ops::tire::Detail::Medium,
                    _ => prism_ops::tire::Detail::High,
                };
            }
        }
        w
    }
}

/// A change from the window.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum WheelOp {
    /// A wheel from the selected tread.
    Make,
    /// The selected wheel's value.
    Set(WheelField, f64),
    /// Bake the selected wheel's normal map and keep it on the wheel.
    Bake,
    /// Show the selected wheel as its game version in the viewport, or as
    /// it is.
    ShowGame(bool),
}

/// What the window shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WheelPanel {
    /// The selected wheel's values, as text, when one is selected.
    pub fields: Vec<(WheelField, String)>,
    pub count: u32,
    /// The stretch along, in %.
    pub along: f64,
    pub note: Option<String>,
    /// One group or component (not a wheel) is selected.
    pub can_make: bool,
    /// The baked normal map's size, if the wheel has one.
    pub baked: Option<(u32, u32)>,
    /// The wheel has a tread to bake.
    pub can_bake: bool,
    /// Wheels are shown as their game version.
    pub show_game: bool,
}

impl Session {
    /// The wheel `def` as its game version, placed by `world`: its mesh
    /// and map made once per wheel as it is (kept until it changes), the
    /// baked map when it has one.
    pub(super) fn game_draw(
        &self,
        asm: &prism_doc::Assembly,
        def: DefId,
        world: &prism_math::DAffine3,
    ) -> Option<prism_view::wheel::GameDraw> {
        let w = asm.wheel(def)?;
        let tread = w.tread.and_then(|t| asm.def_flattened(t));
        let mut cache = self.game_cache.borrow_mut();
        let fresh = cache
            .get(&def)
            .is_some_and(|(spec, m, _)| spec == w && m.as_ref() == tread.as_ref());
        if !fresh {
            let g =
                prism_view::wheel::game_wheel(&w.tire, &w.fit, tread.as_ref(), w.detail).ok()?;
            let map = match w.map.as_ref().and_then(|id| asm.images().get(id)) {
                Some(img) => img
                    .rgba(prism_doc::image::VIEWPORT_MAX)
                    .map(|(x, y, px)| (x, y, std::sync::Arc::new(px))),
                None => g
                    .map
                    .as_ref()
                    .map(|m| (m.w, m.h, std::sync::Arc::new(m.rgba()))),
            };
            let key = format!("wheel {} {}", def.0, self.doc.revision());
            let draw = prism_view::wheel::GameDraw {
                mesh: g.mesh,
                map,
                key,
            };
            cache.insert(def, (w.clone(), tread.clone(), draw));
        }
        let (_, _, d) = cache.get(&def)?;
        Some(prism_view::wheel::GameDraw {
            mesh: d.mesh.transformed(world),
            map: d.map.clone(),
            key: d.key.clone(),
        })
    }

    /// A wheel at a shape being dragged to: the low-detail game tire, no
    /// map (fast enough to follow the pointer).
    pub(super) fn quick_game_draw(
        &self,
        asm: &prism_doc::Assembly,
        spec: &Wheel,
        world: &prism_math::DAffine3,
    ) -> Option<prism_view::wheel::GameDraw> {
        let tread = spec.tread.and_then(|t| asm.def_flattened(t));
        let g = prism_view::wheel::game_wheel_with(
            &spec.tire,
            &spec.fit,
            tread.as_ref(),
            prism_ops::tire::Detail::Low,
            false,
        )
        .ok()?;
        Some(prism_view::wheel::GameDraw {
            mesh: g.mesh.transformed(world),
            map: None,
            key: String::new(),
        })
    }

    /// The scene and game draws again, with the dragged wheel at its new
    /// shape (or as it is, when none is dragged).
    fn wheel_preview_update(&mut self) {
        if self.wheel_preview.is_none() {
            self.set_preview_scene(None);
            self.build_scene();
            return;
        }
        self.preview_built();
    }

    /// The wheels drawn as their game version, while Show Game Version is
    /// on.
    pub fn game_draws(&self) -> &[prism_view::wheel::GameDraw] {
        &self.game_draws
    }

    /// Bake `def`'s normal map from its tread, as a PNG image.
    fn bake_wheel(&self, def: DefId) -> Option<prism_doc::Image> {
        let asm = self.doc.assembly();
        let w = asm.wheel(def)?;
        let tread = asm.def_flattened(w.tread?)?;
        let (lo, hi) = tread.bbox()?;
        let lay = w.tire.layout(lo, hi, &w.fit, tread.tol().dist).ok()?;
        let stretch = prism_math::DVec3::new(lay.scale, lay.along(), lay.height.max(1e-6));
        let map = prism_view::wheel::bake(&tread, w.detail.map(), stretch)?;
        prism_doc::Image::from_rgb(map.w, map.h, &map.rgb)
    }

    /// The one selected wheel: its instance and definition.
    fn selected_wheel(&self) -> Option<(InstanceId, DefId)> {
        let asm = self.doc.assembly();
        let [one] = self.groups.iter().copied().collect::<Vec<_>>()[..] else {
            return None;
        };
        let here = asm.context_def(&self.ctx)?;
        let def = asm.def(here)?.instances.get(&one)?.def;
        asm.wheel(def).is_some().then_some((one, def))
    }

    /// The axle of the one wheel selected, alone: a point on it and its
    /// direction, in the world (Rotate turns it about this, brief 57 part
    /// 5).
    pub(super) fn wheel_axle(
        &self,
        selection: &prism_ops::Selection,
    ) -> Option<(prism_math::DVec3, prism_math::DVec3)> {
        if !selection.is_empty() {
            return None;
        }
        let (i, _) = self.selected_wheel()?;
        let mut path = self.ctx.clone();
        path.push(i);
        let w = self.doc.assembly().world_of(&path)?;
        let dir = w.matrix3.x_axis.try_normalize()?;
        Some((w.translation, dir))
    }

    /// `v` of field `f` as the window shows it.
    fn wheel_text_of(&self, f: WheelField, w: &Wheel, v: f64) -> String {
        match f {
            _ if f.is_length() => self.number.show(v),
            WheelField::Pitches if v == 0.0 => format!("Auto ({})", w.built.count),
            WheelField::Pitches => format!("{v}"),
            WheelField::Detail => ["Low", "Medium", "High"][(v as usize).min(2)].to_owned(),
            _ => format!("{} %", (v * 10.0).round() / 10.0),
        }
    }

    pub fn wheel_panel(&self) -> WheelPanel {
        let asm = self.doc.assembly();
        let mut p = WheelPanel {
            can_make: self.groups.len() == 1 && self.selected_wheel().is_none(),
            show_game: self.show_game,
            ..Default::default()
        };
        if let Some(w) = self.selected_wheel().and_then(|(_, d)| asm.wheel(d)) {
            p.fields = WheelField::ALL
                .iter()
                .map(|f| (*f, self.wheel_text_of(*f, w, f.get(w))))
                .collect();
            p.count = w.built.count;
            p.along = w.built.along * 100.0;
            p.note = w.built.note.clone();
            p.can_bake = w.tread.is_some();
            p.baked = w
                .map
                .as_ref()
                .and_then(|id| asm.images().get(id))
                .map(|i| (i.width, i.height));
        }
        p
    }

    /// A change from the window, as an input (recorded).
    pub fn wheel_input(&mut self, op: WheelOp) {
        let t = self.time;
        self.handle(&super::Event {
            t,
            input: super::Input::WheelDesigner { op },
        });
    }

    /// A field's text: a length or a number (a % sign is allowed). Text
    /// that is neither changes nothing.
    pub fn wheel_text(&mut self, field: WheelField, text: &str) {
        let t = text.trim().trim_end_matches('%').trim();
        let v = if field.is_length() {
            self.number.length(t)
        } else if field == WheelField::Pitches && t.to_lowercase().starts_with("auto") {
            Some(0.0)
        } else if field == WheelField::Detail {
            ["low", "medium", "high"]
                .iter()
                .position(|n| n.starts_with(&t.to_lowercase()) && !t.is_empty())
                .map(|k| k as f64)
                .or_else(|| t.parse::<f64>().ok())
        } else {
            t.parse::<f64>().ok()
        };
        if let Some(v) = v.filter(|v| v.is_finite()) {
            self.wheel_input(WheelOp::Set(field, v));
        }
    }

    pub(super) fn wheel_set(&mut self, op: &WheelOp) {
        match op {
            WheelOp::Make => {
                let [tread] = self.groups.iter().copied().collect::<Vec<_>>()[..] else {
                    self.notice = Some(WHEEL_PICK);
                    return;
                };
                if self.selected_wheel().is_some() {
                    self.notice = Some(WHEEL_PICK);
                    return;
                }
                let before = self.groups_in_open();
                if self.run(Command::MakeWheel { tread }) {
                    let after = self.groups_in_open();
                    self.set_groups(after.difference(&before).copied().collect());
                }
            }
            WheelOp::Bake => {
                let Some((_, def)) = self.selected_wheel() else {
                    return;
                };
                match self.bake_wheel(def) {
                    Some(image) => {
                        self.run(Command::BakeWheel { def, image });
                    }
                    None => self.notice = Some(BAKE_NOTHING),
                }
            }
            WheelOp::ShowGame(on) => {
                if self.show_game != *on {
                    self.show_game = *on;
                    self.model_changed();
                }
            }
            WheelOp::Set(field, v) => {
                let Some((_, def)) = self.selected_wheel() else {
                    return;
                };
                let asm = self.doc.assembly();
                let Some(w) = asm.wheel(def) else { return };
                let next = field.set(w, *v);
                if next == *w {
                    return;
                }
                if let Some(why) = asm.wheel_refusal(&next) {
                    self.notice = Some(why);
                    return;
                }
                self.run(Command::SetWheel {
                    def,
                    wheel: Box::new(next),
                });
            }
        }
        self.overlay_dirty = true;
        self.dirty = true;
    }
}

// ---------- the handles on the wheel (part 4b) ----------

use prism_math::{DAffine3, DVec2, DVec3};
use prism_view::View;
use prism_view::overlay::{Label, Line, Mark, Overlay, Shape};

pub const WHEEL_DRAG: &str = "Drag to change the wheel · let go to set it · Esc keeps it as it was";

impl WheelField {
    /// What dragging this field's handle does, shown while the cursor is
    /// over it.
    fn handle_hint(self) -> &'static str {
        match self {
            WheelField::Radius => "Radius: drag up or down to make the tire bigger or smaller",
            WheelField::Width => "Width: drag sideways to make the tire wider or narrower",
            WheelField::RimRadius => "Rim radius: drag up or down to change the rim's size",
            WheelField::Roundness => {
                "Roundness: drag in for a rounder crown, out for a flatter one"
            }
            WheelField::Pressure => "Softness: drag down for a softer tire whose side walls bulge",
            WheelField::Height => "Tread height: drag up or down to raise or lower the tread",
            WheelField::Shift => "Tread shift: drag sideways to move the tread across the tire",
            WheelField::Stretch => "Tread stretch: drag in or out to stretch the tread across",
            WheelField::Pitches | WheelField::Detail => WHEEL_DRAG,
        }
    }

    /// The handles' colours come in three groups: the tire's size, its
    /// shape, and the tread on it.
    fn group(self) -> usize {
        match self {
            WheelField::Radius | WheelField::Width | WheelField::RimRadius => 0,
            WheelField::Roundness | WheelField::Pressure => 1,
            _ => 2,
        }
    }
}

/// A handle on the selected wheel being dragged: the value it changes,
/// along which line, and by how much per unit along it.
#[derive(Clone, Debug)]
pub struct WheelDrag {
    def: DefId,
    field: WheelField,
    anchor: DVec3,
    axis: DVec3,
    rate: f64,
    start: f64,
    /// Where along the line it was grabbed.
    grabbed: f64,
    value: f64,
}

/// One handle: the value, where it sits, the line it moves on, and the
/// value's change per unit along that line (in the window's units).
struct WheelHandle {
    field: WheelField,
    at: DVec3,
    axis: DVec3,
    rate: f64,
}

impl Session {
    /// The selected wheel's handles, in the world (with the Select tool).
    fn wheel_handles(&self) -> Option<(DefId, DAffine3, Vec<WheelHandle>)> {
        if self.tool != super::SELECT {
            return None;
        }
        let (i, def) = self.selected_wheel()?;
        let asm = self.doc.assembly();
        let w = asm.wheel(def)?;
        let mut path = self.ctx.clone();
        path.push(i);
        let to = asm.world_of(&path)?;
        let t = &w.tire;
        let (x, z) = (to.matrix3.x_axis.normalize(), to.matrix3.z_axis.normalize());
        let p = |a: f64, r: f64| to.transform_point3(DVec3::new(a, 0.0, r));
        let wall = (t.radius - t.rim_radius).max(1e-9);
        let lift = asm
            .def_flattened(w.tread.unwrap_or(def))
            .and_then(|m| m.bbox())
            .map_or(0.0, |(lo, hi)| (hi.z - lo.z) * w.fit.height);
        let h = |field, at, axis, rate| WheelHandle {
            field,
            at,
            axis,
            rate,
        };
        let mut out = vec![
            h(WheelField::Radius, p(0.0, t.radius + lift), z, 1.0),
            h(
                WheelField::Width,
                p(t.width / 2.0, (t.radius + t.rim_radius) / 2.0),
                x,
                2.0,
            ),
            h(
                WheelField::RimRadius,
                p(t.width * 0.4, t.rim_radius),
                z,
                1.0,
            ),
            h(
                WheelField::Roundness,
                p(t.width * 0.35, t.radius + lift),
                -x,
                100.0 / (t.width * 0.35),
            ),
            h(
                WheelField::Pressure,
                p(0.0, -t.radius),
                z,
                100.0 / (wall * 0.3),
            ),
        ];
        if w.tread.is_some() {
            out.push(h(
                WheelField::Height,
                p(-t.width * 0.2, t.radius + lift),
                z,
                100.0 / lift.max(1e-6) * w.fit.height,
            ));
            out.push(h(
                WheelField::Shift,
                p(w.fit.shift, t.radius + lift * 2.0),
                x,
                1.0,
            ));
            out.push(h(
                WheelField::Stretch,
                p(-t.width * 0.4, t.radius + lift),
                -x,
                100.0 / (t.width * 0.4) * w.fit.stretch,
            ));
        }
        Some((def, to, out))
    }

    /// Where along the line through `at` along `axis` the cursor's ray
    /// comes closest.
    fn along_line(view: &View, s: DVec2, at: DVec3, axis: DVec3) -> f64 {
        let (o, d) = view.ray(s);
        let w = o - at;
        let (a, b, c) = (axis.dot(axis), axis.dot(d), d.dot(d));
        let (dd, e) = (axis.dot(w), d.dot(w));
        let den = a * c - b * b;
        if den.abs() < 1e-12 {
            return 0.0;
        }
        (dd * c - b * e) / den
    }

    /// A press on one of the selected wheel's handles starts dragging it.
    pub(super) fn wheel_handle_press(&mut self, s: DVec2) -> bool {
        let Some(def) = self.selected_wheel().map(|(_, d)| d) else {
            return false;
        };
        let Some(h) = self.wheel_handle_at(s) else {
            return false;
        };
        let view = self.view();
        let Some(w) = self.doc.assembly().wheel(def) else {
            return false;
        };
        let start = h.field.get(w);
        self.wheel_drag = Some(WheelDrag {
            def,
            field: h.field,
            anchor: h.at,
            axis: h.axis,
            rate: h.rate,
            start,
            grabbed: Self::along_line(&view, s, h.at, h.axis),
            value: start,
        });
        self.overlay_dirty = true;
        self.dirty = true;
        true
    }

    /// While a handle is held: the value from how far along its line the
    /// cursor is. A value the tire cannot take is not followed.
    pub(super) fn wheel_handle_drag(&mut self, s: DVec2) -> bool {
        let Some(d) = self.wheel_drag.clone() else {
            return false;
        };
        let view = self.view();
        let t = Self::along_line(&view, s, d.anchor, d.axis) - d.grabbed;
        let mut v = d.start + d.rate * t;
        if d.field == WheelField::Pitches {
            v = v.round();
        }
        let asm = self.doc.assembly();
        if let Some(w) = asm.wheel(d.def) {
            let next = d.field.set(w, v);
            let moved = next != *w;
            if asm.wheel_refusal(&next).is_none()
                && let Some(x) = &mut self.wheel_drag
            {
                let changed = x.value != d.field.get(&next);
                x.value = d.field.get(&next);
                if changed && moved {
                    self.wheel_preview = Some((d.def, next));
                    self.wheel_preview_update();
                }
            }
        }
        self.overlay_dirty = true;
        self.dirty = true;
        true
    }

    /// The button let go: the dragged value is set, in one undo step.
    pub(super) fn wheel_handle_release(&mut self) -> bool {
        let Some(d) = self.wheel_drag.take() else {
            return false;
        };
        let had = self.wheel_preview.take().is_some();
        if had {
            self.set_preview_scene(None);
        }
        if d.value != d.start {
            self.wheel_set(&WheelOp::Set(d.field, d.value));
        } else if had {
            self.wheel_preview_update();
        }
        self.overlay_dirty = true;
        self.dirty = true;
        true
    }

    pub(super) fn wheel_hint(&self) -> Option<&'static str> {
        if self.wheel_drag.is_some() {
            return Some(WHEEL_DRAG);
        }
        self.wheel_hover.map(WheelField::handle_hint)
    }

    /// The handle under the cursor at `s`, if any.
    fn wheel_handle_at(&self, s: DVec2) -> Option<WheelHandle> {
        let (_, _, handles) = self.wheel_handles()?;
        let view = self.view();
        let grab = super::features::GRAB * self.settings.aperture;
        handles
            .into_iter()
            .filter_map(|h| {
                let (q, _) = view.to_screen(h.at)?;
                let d = q.distance(s);
                (d < grab).then_some((d, h))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, h)| h)
    }

    /// The cursor moved to `s` (no handle held): which handle it is over.
    pub(super) fn wheel_handle_hover(&mut self, s: DVec2) {
        let over = self.wheel_handle_at(s).map(|h| h.field);
        if over != self.wheel_hover {
            self.wheel_hover = over;
            self.overlay_dirty = true;
            self.dirty = true;
        }
    }

    /// The handles, and while one is dragged, the new cross-section as a
    /// ghost on both sides.
    pub(super) fn wheel_overlay(&self, o: &mut Overlay) {
        let Some((def, to, handles)) = self.wheel_handles() else {
            return;
        };
        let fb = &self.style.feedback;
        let drag = self.wheel_drag.as_ref();
        let Some(w) = self.doc.assembly().wheel(def) else {
            return;
        };
        let groups = [fb.dimension, fb.parallel, fb.effect];
        for h in &handles {
            let held = drag.is_some_and(|d| d.field == h.field);
            let lit = held || (drag.is_none() && self.wheel_hover == Some(h.field));
            o.marks.push(Mark {
                at: h.at,
                shape: Shape::Square,
                color: if lit {
                    self.style.hover
                } else {
                    groups[h.field.group()]
                },
                size: if lit {
                    fb.glyph_size * 1.4
                } else {
                    fb.glyph_size
                },
            });
            // A two-headed arrow along the line it moves on, so each shows
            // which way it drags (not while another is held).
            if drag.is_none() || held {
                let color = if lit {
                    self.style.hover
                } else {
                    groups[h.field.group()]
                };
                let along = h.axis.normalize_or_zero();
                // Square to it in the wheel's cross-section (which holds
                // every handle's line).
                let side = to.matrix3.y_axis.cross(along).normalize_or_zero();
                let len = w.tire.radius * 0.08;
                let head = len * 0.35;
                let mut seg = |a: DVec3, b: DVec3| {
                    o.lines.push(Line {
                        a,
                        b,
                        color,
                        width: fb.target_width,
                        dash: [0.0, 0.0],
                    });
                };
                let (a, b) = (h.at - along * len, h.at + along * len);
                seg(a, b);
                for (tip, back) in [(b, -along), (a, along)] {
                    seg(tip, tip + (back + side * 0.6) * head);
                    seg(tip, tip + (back - side * 0.6) * head);
                }
            }
            // Its name over it, and while held its value.
            if lit {
                let text = match drag {
                    Some(d) if held => {
                        format!(
                            "{} {}",
                            h.field.label(),
                            self.wheel_text_of(h.field, w, d.value)
                        )
                    }
                    _ => h.field.label().to_owned(),
                };
                o.labels.push(Label {
                    at: h.at,
                    offset: [10.0, -14.0],
                    text,
                    color: groups[h.field.group()],
                });
            }
        }
        let Some(d) = drag else { return };
        o.lines.push(Line {
            a: d.anchor - d.axis * 1e3,
            b: d.anchor + d.axis * 1e3,
            color: fb.guide,
            width: fb.target_width,
            dash: [6.0, 4.0],
        });
        let next = d.field.set(w, d.value);
        let Ok(pieces) = next.tire.profile() else {
            return;
        };
        for flip in [1.0, -1.0] {
            let at = |q: [f64; 2]| to.transform_point3(DVec3::new(q[0], 0.0, q[1] * flip));
            for p in &pieces {
                let (a, b) = (p.from(), p.to());
                let pts: Vec<[f64; 2]> = match *p {
                    prism_ops::tire::Piece::Arc { centre, radius, .. } => {
                        let ang = |q: [f64; 2]| (q[1] - centre[1]).atan2(q[0] - centre[0]);
                        let a0 = ang(a);
                        let sweep = (ang(b) - a0).rem_euclid(std::f64::consts::TAU);
                        (0..=16)
                            .map(|k| {
                                let t = a0 + sweep * f64::from(k) / 16.0;
                                [centre[0] + radius * t.cos(), centre[1] + radius * t.sin()]
                            })
                            .collect()
                    }
                    prism_ops::tire::Piece::Line { .. } => vec![a, b],
                };
                for s in pts.windows(2) {
                    o.lines.push(Line {
                        a: at(s[0]),
                        b: at(s[1]),
                        color: self.style.hover,
                        width: fb.target_width,
                        dash: [0.0, 0.0],
                    });
                }
            }
        }
    }
}
