//! Texture > Position (Basic Materials part 3, brief 28; View & Materials
//! Polish part 5): move, turn and size a texture with two pins, as in
//! SketchUp, on flat and curved faces, on one face or several.
//!
//! Pick the tool with textured faces selected, or click a textured face
//! with it. Two pins sit on a corner of one copy of the image: drag the
//! **red pin** (or anywhere else on the faces) to move the texture; drag
//! the **green pin** to turn it and change its size about the red pin.
//! Pins snap with the inference engine. Typed values work too: `0.5,0.2`
//! moves the texture that far along its width and height, `30°` turns it
//! about the red pin, `2x` makes it twice the size. Enter (with nothing
//! typed), or a click off the faces, keeps the placement as one command
//! (`Command::MoveTexture`); Esc puts it back.
//!
//! The tool works in each face's own texture coordinates (as the scene
//! has them), so a curved face (cylinder, cone, ball, patch) is placed as
//! a flat one is: the move, turn and size apply to the texture as laid on
//! the surface. With several faces chosen, the one clicked carries the
//! pins and the others move with it.

use prism_doc::Command;
use prism_math::{DAffine2, DVec2, DVec3};
use prism_topo::{FaceId, UvMap};
use prism_view::overlay::{Line, Mark, Overlay, Shape};
use prism_view::{Scene, View};

use super::Session;

pub const TEXTURE: &str = "tool.texture";

/// Said when the tool is given something it cannot position.
pub const NOT_TEXTURED: &str = "Click a face painted with a textured material";

/// Said when a typed value is not a move, turn or size.
pub const NOT_A_PLACEMENT: &str = "Type 0.5,0 to move the texture, 30° to turn it or 2x to size it";

/// The pin being dragged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pin {
    /// Moves the texture.
    Move,
    /// Turns and sizes it about the red pin.
    Turn,
}

/// A texture being positioned.
#[derive(Clone, Debug)]
pub(super) struct TexPos {
    /// The face with the pins.
    face: FaceId,
    /// Every face being positioned (the pinned one first).
    faces: Vec<FaceId>,
    /// The pinned face is flat: points off it still have a texture place.
    flat: bool,
    /// The change so far, in texture coordinates: a place `x` in the
    /// texture as it was becomes `by(x)`.
    by: DAffine2,
    /// One copy of the image, in metres.
    size: [f64; 2],
    grab: Option<Grab>,
}

#[derive(Clone, Copy, Debug)]
struct Grab {
    pin: Pin,
    /// Where the drag started (in the texture as it was), and the change
    /// then.
    from: DVec2,
    by0: DAffine2,
    /// The red and green pins in the texture as it is (fixed while
    /// dragging, so they ride with it).
    red: DVec2,
    green: DVec2,
}

/// The triangles of a face in the scene, as mesh vertex numbers.
fn triangles(scene: &Scene, face: FaceId) -> Vec<[usize; 3]> {
    let Some(f) = scene.face(face) else {
        return Vec::new();
    };
    scene.mesh.indices[f.tris.start as usize..f.tris.end as usize]
        .as_chunks::<3>()
        .0
        .iter()
        .map(|t| t.map(|i| i as usize))
        .collect()
}

/// The barycentric weights of `p` in the triangle `a b c` (2D), and how
/// far outside it `p` is (0 inside).
fn weights(p: DVec2, [a, b, c]: [DVec2; 3]) -> Option<([f64; 3], f64)> {
    let (e1, e2, q) = (b - a, c - a, p - a);
    let area = e1.perp_dot(e2);
    if area.abs() <= f64::MIN_POSITIVE {
        return None;
    }
    // p = a + w1 (b - a) + w2 (c - a).
    let w1 = q.perp_dot(e2) / area;
    let w2 = e1.perp_dot(q) / area;
    let w = [1.0 - w1 - w2, w1, w2];
    let out = -w.iter().copied().fold(0.0, f64::min);
    Some((w, out))
}

/// The texture place (as the scene has it) of `p` on `face`: from the
/// triangle it lies on, or the nearest one.
fn uv_at(scene: &Scene, face: FaceId, p: DVec3) -> Option<DVec2> {
    let (pos, uvs) = (&scene.mesh.positions, &scene.mesh.uvs);
    let mut best: Option<(f64, DVec2)> = None;
    for t in triangles(scene, face) {
        let [a, b, c] = t.map(|i| pos[i]);
        let Some(n) = (b - a).cross(c - a).try_normalize() else {
            continue;
        };
        // Laid flat in the triangle's own plane.
        let x = (b - a).normalize();
        let y = n.cross(x);
        let flat = |q: DVec3| DVec2::new((q - a).dot(x), (q - a).dot(y));
        let Some((w, out)) = weights(flat(p), [flat(a), flat(b), flat(c)]) else {
            continue;
        };
        let size = (b - a).length() + (c - a).length();
        let score = (p - a).dot(n).abs() + out * size;
        if best.is_none_or(|(s, _)| score < s) {
            best = Some((
                score,
                uvs[t[0]] * w[0] + uvs[t[1]] * w[1] + uvs[t[2]] * w[2],
            ));
        }
    }
    best.map(|b| b.1)
}

/// The point of `face` at texture place `uv` (as the scene has it). Off a
/// curved face there is none; off a flat face, the point on its plane.
fn point_at(scene: &Scene, face: FaceId, uv: DVec2, flat: bool) -> Option<DVec3> {
    let (pos, uvs) = (&scene.mesh.positions, &scene.mesh.uvs);
    let mut best: Option<(f64, DVec3)> = None;
    for t in triangles(scene, face) {
        let Some((w, out)) = weights(uv, t.map(|i| uvs[i])) else {
            continue;
        };
        if best.is_none_or(|(o, _)| out < o) {
            best = Some((out, pos[t[0]] * w[0] + pos[t[1]] * w[1] + pos[t[2]] * w[2]));
        }
    }
    let (out, p) = best?;
    (flat || out <= 1e-6).then_some(p)
}

/// Turn and size about `at` (in the plane), by `angle` and `k`.
fn about(at: DVec2, angle: f64, k: f64) -> DAffine2 {
    DAffine2::from_translation(at)
        * DAffine2::from_scale_angle_translation(DVec2::splat(k), angle, DVec2::ZERO)
        * DAffine2::from_translation(-at)
}

impl TexPos {
    pub(super) fn face(&self) -> FaceId {
        self.face
    }
}

impl Session {
    /// Start positioning the texture on `face` (and the other textured
    /// faces selected with it), if it is textured.
    pub(super) fn texpos_start(&mut self, face: FaceId) -> bool {
        let Some(size) = self.texture_size(face) else {
            return false;
        };
        if self.scene.face(face).is_none() {
            return false;
        }
        let mut faces = vec![face];
        if self.selection.faces.contains(&face) {
            faces.extend(
                self.selection
                    .faces
                    .iter()
                    .copied()
                    .filter(|f| *f != face && self.texture_size(*f).is_some()),
            );
        }
        let flat = self
            .work_model()
            .face(face)
            .is_some_and(|f| f.plane().is_some());
        self.texpos = Some(TexPos {
            face,
            faces,
            flat,
            by: DAffine2::IDENTITY,
            size,
            grab: None,
        });
        self.texpos_notice = None;
        self.texpos_preview();
        true
    }

    /// One copy of the texture on `face`, if it wears one.
    fn texture_size(&self, face: FaceId) -> Option<[f64; 2]> {
        let m = self.work_model();
        let f = m.face(face)?;
        let asm = self.doc.assembly();
        [f.paint.front, f.paint.back]
            .into_iter()
            .flatten()
            .find_map(|id| asm.material(id).and_then(|x| x.texture.as_ref()))
            .map(|t| t.size)
            .filter(|s| s[0] > 0.0 && s[1] > 0.0)
    }

    /// The tool was picked: a textured face already selected starts it.
    pub(super) fn texpos_picked(&mut self) {
        let first = self
            .selection
            .faces
            .iter()
            .copied()
            .find(|f| self.texture_size(*f).is_some());
        if let Some(f) = first {
            self.texpos_start(f);
        }
    }

    /// Whether a texture is being positioned.
    pub(super) fn texpos_active(&self) -> bool {
        self.texpos.is_some()
    }

    /// The red and green pins, in the texture as it is now: a corner of
    /// the copy of the image at the middle of the face, and one image
    /// width along. On a curved face the corner (or the green pin) may be
    /// off the face: then the middle itself, and a shorter step.
    fn texpos_pin_places(&self, t: &TexPos) -> (DVec2, DVec2) {
        if let Some(g) = &t.grab {
            return (g.red, g.green);
        }
        let [w, h] = t.size;
        let middle = self.texpos_middle(t);
        let q = t.by.transform_point2(middle);
        let on = |p: DVec2| {
            point_at(
                &self.scene,
                t.face,
                t.by.inverse().transform_point2(p),
                t.flat,
            )
            .is_some()
        };
        let corner = DVec2::new((q.x / w).floor() * w, (q.y / h).floor() * h);
        let red = if on(corner) { corner } else { q };
        let mut step = w;
        for _ in 0..6 {
            if on(red + DVec2::new(step, 0.0)) {
                break;
            }
            step *= 0.5;
        }
        (red, red + DVec2::new(step, 0.0))
    }

    /// The texture place (as it was) at the middle of the pinned face.
    fn texpos_middle(&self, t: &TexPos) -> DVec2 {
        let Some(f) = self.scene.face(t.face) else {
            return DVec2::ZERO;
        };
        let centre = f.lo.lerp(f.hi, 0.5);
        if t.flat {
            return uv_at(&self.scene, t.face, centre).unwrap_or_default();
        }
        // A curved face: the corner of its mesh nearest the middle of its
        // corners (the middle of its box can be off it, on the axis).
        let ids: Vec<usize> = triangles(&self.scene, t.face).concat();
        let pos = &self.scene.mesh.positions;
        let mean = ids.iter().map(|&i| pos[i]).sum::<DVec3>() / ids.len().max(1) as f64;
        ids.iter()
            .min_by(|&&a, &&b| {
                pos[a]
                    .distance_squared(mean)
                    .total_cmp(&pos[b].distance_squared(mean))
            })
            .map_or(DVec2::ZERO, |&i| self.scene.mesh.uvs[i])
    }

    /// Where a place in the texture as it is now sits on the pinned face.
    fn texpos_world(&self, t: &TexPos, p: DVec2) -> Option<DVec3> {
        point_at(
            &self.scene,
            t.face,
            t.by.inverse().transform_point2(p),
            t.flat,
        )
    }

    /// The pins, for tests and the overlay.
    pub fn texture_pins(&self) -> Option<(DVec3, DVec3)> {
        let t = self.texpos.as_ref()?;
        let (red, green) = self.texpos_pin_places(t);
        Some((self.texpos_world(t, red)?, self.texpos_world(t, green)?))
    }

    /// A flat pinned face's placement being shown (for tests).
    pub fn texture_map_now(&self) -> Option<UvMap> {
        let t = self.texpos.as_ref()?;
        let map = self.work_model().face(t.face)?.texture_map()?;
        Some(map.then(&t.by))
    }

    /// The change being shown, in texture coordinates (for tests).
    pub fn texture_change_now(&self) -> Option<DAffine2> {
        self.texpos.as_ref().map(|t| t.by)
    }

    /// The texture place (as it was) under the cursor: on one of the faces
    /// being positioned (the inference's point when it lies on it), else
    /// on a flat pinned face's plane.
    fn texpos_uv(&self, t: &TexPos, s: DVec2, view: &View) -> Option<DVec2> {
        let (o, d) = view.ray(s);
        if let Some((f, dist)) = self.scene.ray_face(o, d)
            && t.faces.contains(&f)
        {
            let hit = o + d * dist;
            // The inference's point when it is near (pins snap to points).
            let p = match &self.inference {
                Some(i) if i.point.distance(hit) <= 0.02 * dist * d.length() => i.point,
                _ => hit,
            };
            return uv_at(&self.scene, f, p);
        }
        if !t.flat {
            return None;
        }
        let plane = *self.work_model().face(t.face)?.plane()?;
        if let Some(i) = &self.inference
            && plane.distance(i.point).abs() <= self.scene.tol.dist
        {
            return uv_at(&self.scene, t.face, i.point);
        }
        let k = d.dot(plane.normal);
        if k.abs() <= 1e-12 {
            return None;
        }
        let x = (plane.origin - o).dot(plane.normal) / k;
        (x > 0.0).then(|| uv_at(&self.scene, t.face, o + d * x))?
    }

    pub(super) fn texpos_press(&mut self, s: DVec2) {
        let view = self.view();
        let Some(t) = self.texpos.clone() else {
            // Not started: a click on a textured face starts it.
            let (o, d) = view.ray(s);
            let hit = self
                .scene
                .ray_face(o, d)
                .filter(|(f, _)| !self.scene.face_owner.contains_key(f));
            match hit {
                Some((f, _)) if self.texpos_start(f) => {}
                _ => self.texpos_notice = Some(NOT_TEXTURED),
            }
            return;
        };
        let (red, green) = self.texpos_pin_places(&t);
        let near = |p: DVec2| {
            self.texpos_world(&t, p)
                .and_then(|w| view.to_screen(w))
                .is_some_and(|(q, _)| q.distance(s) <= self.settings.aperture.max(8.0))
        };
        let on_faces = {
            let (o, d) = view.ray(s);
            self.scene
                .ray_face(o, d)
                .is_some_and(|(f, _)| t.faces.contains(&f))
        };
        let inv = t.by.inverse();
        let (pin, from) = if near(green) {
            (Pin::Turn, inv.transform_point2(green))
        } else if near(red) {
            (Pin::Move, inv.transform_point2(red))
        } else if on_faces && let Some(q) = self.texpos_uv(&t, s, &view) {
            (Pin::Move, q)
        } else {
            // A click off the faces keeps the placement.
            self.texpos_commit();
            return;
        };
        if let Some(t) = &mut self.texpos {
            t.grab = Some(Grab {
                pin,
                from,
                by0: t.by,
                red,
                green,
            });
        }
        self.overlay_dirty = true;
    }

    /// Dragging a pin (after inference ran).
    pub(super) fn texpos_hover(&mut self, s: DVec2, view: &View) {
        let Some(t) = &self.texpos else { return };
        let Some(g) = t.grab else {
            self.overlay_dirty = true;
            return;
        };
        let Some(q) = self.texpos_uv(t, s, view) else {
            return;
        };
        // The change in the texture as it was, which the texture follows.
        let step = match g.pin {
            Pin::Move => DAffine2::from_translation(q - g.from),
            Pin::Turn => {
                let r = g.by0.inverse().transform_point2(g.red);
                let (a, b) = (g.from - r, q - r);
                let k = b.length() / a.length().max(f64::MIN_POSITIVE);
                if k <= 1e-6 || !k.is_finite() {
                    return;
                }
                about(r, a.angle_to(b), k)
            }
        };
        if let Some(t) = &mut self.texpos {
            t.by = g.by0 * step.inverse();
        }
        self.texpos_preview();
    }

    pub(super) fn texpos_release(&mut self) {
        if let Some(t) = &mut self.texpos {
            t.grab = None;
        }
        self.overlay_dirty = true;
    }

    /// A value typed while positioning: `dx,dy` moves the texture along
    /// its width and height, `30°` turns it about the red pin, `2x` sizes
    /// it about the red pin. False if the text is none of these.
    pub(super) fn texpos_typed(&mut self, text: &str) -> bool {
        let Some(t) = self.texpos.clone() else {
            return false;
        };
        let text = text.trim();
        let (red, _) = self.texpos_pin_places(&t);
        let r = t.by.inverse().transform_point2(red);
        // A plain number, in the document's decimal mark.
        let plain = |x: &str| -> Option<f64> {
            x.trim()
                .replace(self.number.decimal, ".")
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite())
        };
        let step = if let Some(deg) = text
            .strip_suffix('°')
            .or_else(|| text.strip_suffix("deg"))
            .and_then(plain)
        {
            about(r, deg.to_radians(), 1.0)
        } else if let Some(k) = text
            .strip_suffix(['x', 'X', '*'])
            .and_then(plain)
            .filter(|k| *k > 1e-6)
        {
            about(r, 0.0, k)
        } else if let Some((a, b)) = self.number.lengths(text) {
            // Moved along the texture's own width and height, as laid now.
            let along = |v: DVec2| t.by.inverse().transform_vector2(v);
            let shift = along(DVec2::new(a, b.unwrap_or(0.0)));
            DAffine2::from_translation(shift)
        } else {
            return false;
        };
        if let Some(t) = &mut self.texpos {
            t.by *= step.inverse();
        }
        self.texpos_notice = None;
        self.texpos_preview();
        true
    }

    /// Enter or a click off the faces: keep the placement (one command).
    pub(super) fn texpos_commit(&mut self) {
        let Some(t) = self.texpos.take() else { return };
        self.set_preview_scene(None);
        if t.by != DAffine2::IDENTITY {
            self.run(Command::MoveTexture {
                faces: t.faces.iter().copied().collect(),
                by: t.by,
            });
        }
        self.overlay_dirty = true;
        self.dirty = true;
    }

    /// Esc: put it back.
    pub(super) fn texpos_cancel(&mut self) {
        if self.texpos.take().is_some() {
            self.set_preview_scene(None);
        }
    }

    /// The scene with the faces' textures where they are now.
    fn texpos_preview(&mut self) {
        let Some(t) = &self.texpos else { return };
        let mut scene: Scene = self.scene.clone();
        for f in &t.faces {
            let ids: std::collections::BTreeSet<usize> =
                triangles(&scene, *f).concat().into_iter().collect();
            for i in ids {
                scene.mesh.uvs[i] = t.by.transform_point2(scene.mesh.uvs[i]);
            }
        }
        self.set_preview_scene(Some(scene));
        self.overlay_dirty = true;
    }

    /// Texture > Reset Position: the selected faces go back to the default
    /// placement.
    pub(super) fn texture_reset(&mut self) {
        let m = self.work_model();
        let faces: std::collections::BTreeSet<FaceId> = self
            .selection
            .faces
            .iter()
            .copied()
            .filter(|f| {
                m.face(*f).is_some_and(|x| {
                    x.paint.place.is_some() || x.plane().is_some() && x.paint.uv.is_some()
                })
            })
            .collect();
        if faces.is_empty() {
            return;
        }
        self.cancel();
        self.run(Command::PlaceTexture { faces, map: None });
        self.mark_all_dirty();
    }

    pub(super) fn texpos_hint(&self) -> Option<&'static str> {
        if self.tool != TEXTURE {
            return None;
        }
        if let (Some(_), Some(n)) = (&self.texpos, self.texpos_notice) {
            return Some(n);
        }
        Some(match &self.texpos {
            None => self
                .texpos_notice
                .unwrap_or("Click a textured face to position its texture"),
            Some(t) if t.grab.is_some() => "Drag to place · release to drop the pin",
            Some(_) => {
                "Drag the red pin (or the face) to move · the green pin turns and sizes · type 0.5,0 to move, 30° to turn, 2x to size · Enter or click off to finish · Esc cancels"
            }
        })
    }

    /// The pins and one copy of the image outlined (along the surface on
    /// a curved face, where it lies on the face).
    pub(super) fn texpos_overlay(&self, o: &mut Overlay) {
        let Some(t) = &self.texpos else { return };
        let fb = &self.style.feedback;
        let (red, green) = self.texpos_pin_places(t);
        let [w, h] = t.size;
        let c = [(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)].map(|(x, y)| red + DVec2::new(x, y));
        // Flat: the sides as they are; curved: each side in short steps.
        let steps = if t.flat { 1 } else { 16 };
        for k in 0..4 {
            let (a, b) = (c[k], c[(k + 1) % 4]);
            let pts: Vec<Option<DVec3>> = (0..=steps)
                .map(|i| self.texpos_world(t, a.lerp(b, i as f64 / steps as f64)))
                .collect();
            for pair in pts.windows(2) {
                if let [Some(a), Some(b)] = pair {
                    o.lines.push(Line {
                        a: *a,
                        b: *b,
                        color: fb.rubber_band,
                        width: 1.2,
                        dash: [4.0, 3.0],
                    });
                }
            }
        }
        for (at, color) in [(red, self.style.axes[0]), (green, self.style.axes[1])] {
            let Some(at) = self.texpos_world(t, at) else {
                continue;
            };
            o.marks.push(Mark {
                at,
                shape: Shape::Ring,
                color,
                size: fb.woken_size * 1.6,
            });
        }
    }
}
