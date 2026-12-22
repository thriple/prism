//! A view style (PLAN 1.14): what is shown and how lines and faces look.
//! It is saved with the document. The named styles are presets: choosing
//! one sets every field, and later changes are kept.

use serde::{Deserialize, Serialize};

use crate::style::{FaceDraw, HiddenLines, Rgba, Style};

/// How faces look.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FaceStyle {
    /// Lit, in each face's colour or material (Default faces in the front
    /// and back colours): SketchUp's Shaded.
    Shaded,
    /// Lit, every face in the front and back colours, materials not shown:
    /// which side faces out is plain to see (SketchUp's Monochrome).
    BaseColour,
    /// Lit, front and back in one colour.
    Monochrome,
    /// Unlit, in the background colour: lines on top hide what is behind.
    HiddenLine,
    /// No faces: every line shows, and faces cannot be picked.
    Wireframe,
}

/// Colour of model edges.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LineColor {
    One,
    /// Edges along the red, green or blue axis in that colour.
    ByAxis,
}

/// How X-ray blends faces (View & Materials Polish part 3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum XRaySort {
    /// Each pixel blends every face over it in depth order: crossing faces
    /// look right from any side.
    #[default]
    Accurate,
    /// Faces blend in the order they are drawn: cheaper, but crossing
    /// faces can show the wrong one in front.
    Fast,
}

/// The named styles.
pub const PRESETS: [&str; 5] = ["Default", "Hidden Line", "X-ray", "Technical", "Wireframe"];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ViewStyle {
    /// The named style it started from.
    pub name: String,
    pub faces: bool,
    pub lines: bool,
    pub points: bool,
    pub axes: bool,
    pub ground: bool,
    pub grid: bool,
    pub guides: bool,
    /// Hidden objects drawn as ghosts that can be picked and unhidden.
    pub hidden: bool,
    /// Parts with a tolerance modifier drawn as they will be exported,
    /// grown or shrunk (Fit & Mechanisms part 4).
    pub compensated: bool,
    /// Section Display: the active section plane cuts the model (Annotation
    /// & Sections part 1), and whether the planes are drawn.
    pub section: bool,
    pub section_planes: bool,
    /// Dimensions are drawn (Annotation & Sections part 2).
    pub dimensions: bool,
    /// Construction planes are drawn, and used (Annotation & Sections part 4).
    pub work_planes: bool,
    /// Lamps are drawn (brief 69 part 3); they shine either way.
    pub lights: bool,
    /// Snap to the grid on the ground and the working plane (Annotation &
    /// Sections part 5): off by default, and weaker than any object snap.
    pub snap_grid: bool,
    /// Points.
    pub line_width: f32,
    /// Points; 0 turns profiles off.
    pub profile_width: f32,
    pub line_color: LineColor,
    pub hidden_lines: HiddenLines,
    pub face_style: FaceStyle,
    /// Textured materials drawn with their images (SketchUp's Shaded with
    /// Textures); off, in each image's average colour.
    pub textures: bool,
    /// Zebra stripes on faces: light and dark bands that a smooth surface
    /// carries smoothly and a crease breaks (Freeform NURBS part 6).
    pub zebra: bool,
    /// The stripes' width (1 as before; 2 twice as wide) and direction, in
    /// degrees (0 level bands, 90 upright ones) (View & Materials Polish
    /// part 6).
    pub zebra_width: f32,
    pub zebra_angle: f32,
    /// Curvature combs on selected freeform curves, and on the sides and
    /// inner lines of selected freeform faces.
    pub combs: bool,
    /// How long the combs' teeth are (1 as before) and how many there are
    /// (1 as before; 2 twice as many).
    pub comb_scale: f32,
    pub comb_density: f32,
    pub xray: bool,
    /// 0 to 1.
    pub xray_opacity: f32,
    pub xray_sort: XRaySort,
    /// Lighting: the sun (else the default light), and shadows.
    pub sun: bool,
    pub shadows: bool,
    /// When and where the sun is.
    pub month: u32,
    pub day: u32,
    pub hours: f64,
    pub utc_offset: f64,
    pub latitude: f64,
    pub longitude: f64,
    pub north: f64,
    /// How strong the lit side is, and how bright the shaded side stays.
    pub light: f32,
    pub dark: f32,
    /// Ground and sky (View & Materials Polish part 4): the colours of the
    /// sky's top, the horizon and the ground; how much the ground hides
    /// what is under it, and whether it shows from below.
    pub sky_colour: [u8; 3],
    pub horizon_colour: [u8; 3],
    pub ground_colour: [u8; 3],
    /// 0 to 1.
    pub ground_opacity: f32,
    pub ground_below: bool,
    /// Distance fog, starting and complete at these shares of the model's
    /// depth from the eye.
    pub fog: bool,
    pub fog_start: f32,
    pub fog_end: f32,
}

impl Default for ViewStyle {
    fn default() -> Self {
        Self::preset("Default").expect("the Default style")
    }
}

/// The default sky, horizon and ground colours.
const SKY: [u8; 3] = [0xc9, 0xd9, 0xea];
const HORIZON: [u8; 3] = [0xee, 0xf2, 0xf5];
const GROUND: [u8; 3] = [0xe9, 0xeb, 0xe9];

/// The ground darkens toward the bottom of the picture by this much.
const GROUND_DARKER: f32 = 0.93;

/// The background colour Hidden Line paints faces with.
const PAPER: Rgba = Rgba::rgb(0xff, 0xff, 0xff);

impl ViewStyle {
    /// A named style, if there is one by that name.
    pub fn preset(name: &str) -> Option<ViewStyle> {
        let base = ViewStyle {
            name: name.to_owned(),
            faces: true,
            lines: true,
            points: false,
            axes: true,
            ground: true,
            grid: true,
            guides: true,
            hidden: false,
            compensated: false,
            section: true,
            section_planes: true,
            dimensions: true,
            work_planes: true,
            lights: true,
            snap_grid: false,
            line_width: 1.5,
            // Profiles on by default (owner request, 2026-11-09).
            profile_width: 3.0,
            line_color: LineColor::One,
            hidden_lines: HiddenLines::Off,
            face_style: FaceStyle::Shaded,
            textures: true,
            zebra: false,
            zebra_width: 1.0,
            zebra_angle: 0.0,
            combs: false,
            comb_scale: 1.0,
            comb_density: 1.0,
            xray: false,
            xray_opacity: 0.5,
            xray_sort: XRaySort::Accurate,
            sun: false,
            shadows: true,
            // Midsummer afternoon in Guam, where the owner is.
            month: 6,
            day: 21,
            hours: 13.5,
            utc_offset: 10.0,
            latitude: 13.44,
            longitude: 144.79,
            north: 0.0,
            light: 0.34,
            dark: 0.66,
            sky_colour: SKY,
            horizon_colour: HORIZON,
            ground_colour: GROUND,
            ground_opacity: 0.0,
            ground_below: false,
            fog: false,
            fog_start: 0.3,
            fog_end: 1.0,
        };
        Some(match name {
            "Default" => base,
            "Hidden Line" => ViewStyle {
                face_style: FaceStyle::HiddenLine,
                ..base
            },
            "X-ray" => ViewStyle { xray: true, ..base },
            "Technical" => ViewStyle {
                face_style: FaceStyle::Monochrome,
                line_width: 1.0,
                profile_width: 0.0,
                ground: false,
                ..base
            },
            "Wireframe" => ViewStyle {
                face_style: FaceStyle::Wireframe,
                profile_width: 0.0,
                ..base
            },
            _ => return None,
        })
    }

    /// The drawing style this view style gives, on top of `base`.
    pub fn apply(&self, base: &Style) -> Style {
        let mut s = *base;
        s.edge_width = self.line_width;
        s.profile_width = self.profile_width;
        s.hidden_lines = self.hidden_lines;
        s.show_lines = self.lines;
        s.show_points = self.points;
        s.show_axes = self.axes;
        s.show_grid = self.grid;
        s.show_ground = self.ground;
        s.lines_by_axis = self.line_color == LineColor::ByAxis;
        s.textures = self.textures;
        s.zebra = self.zebra;
        s.zebra_width = self.zebra_width.clamp(0.1, 10.0);
        s.zebra_angle = self.zebra_angle.to_radians();
        let rgb = |c: [u8; 3]| Rgba::rgb(c[0], c[1], c[2]);
        s.sky_top = rgb(self.sky_colour);
        s.sky_horizon = rgb(self.horizon_colour);
        s.ground_near_horizon = rgb(self.ground_colour);
        s.ground_bottom = rgb(self
            .ground_colour
            .map(|v| (f32::from(v) * GROUND_DARKER).round() as u8));
        s.ground_opacity = self.ground_opacity.clamp(0.0, 1.0);
        s.ground_below = self.ground_below;
        s.fog = self.fog.then(|| {
            let a = self.fog_start.clamp(0.0, 1.0);
            [a, self.fog_end.clamp(a, 1.0)]
        });
        s.xray_accurate = self.xray_sort == XRaySort::Accurate;
        s.faces = if !self.faces || self.face_style == FaceStyle::Wireframe {
            FaceDraw::None
        } else if self.xray {
            FaceDraw::XRay
        } else {
            FaceDraw::Solid
        };
        match self.face_style {
            FaceStyle::Shaded | FaceStyle::Wireframe => {}
            FaceStyle::BaseColour => s.materials = false,
            FaceStyle::Monochrome => {
                s.face_back = s.face_front;
                s.materials = false;
            }
            FaceStyle::HiddenLine => {
                s.materials = false;
                s.face_front = PAPER;
                s.face_back = PAPER;
                s.shadow_alpha = 0.0;
            }
        }
        s.diffuse = self.light;
        s.ambient = self.dark;
        s.ground_shadow = self.shadows;
        s.face_shadows = false;
        if self.sun {
            let d = self.sun_direction();
            if d.z > 0.0 {
                s.light = d.to_array();
                s.shadow_dir = (-d).to_array();
                s.face_shadows = self.shadows;
            } else {
                // Night: no direct light and no shadows.
                s.diffuse = 0.0;
                s.ground_shadow = false;
            }
        }
        if self.face_style == FaceStyle::HiddenLine {
            s.ambient = 1.0;
            s.diffuse = 0.0;
            s.face_shadows = false;
        }
        if s.faces == FaceDraw::XRay {
            let a = crate::style::alpha(self.xray_opacity.clamp(0.0, 1.0));
            s.face_front = s.face_front.with_alpha(a);
            s.face_back = s.face_back.with_alpha(a);
        }
        s
    }

    /// The direction toward the sun (model coordinates).
    pub fn sun_direction(&self) -> prism_math::DVec3 {
        prism_math::sun::sun_direction(&prism_math::sun::SunPlace {
            month: self.month,
            day: self.day,
            hours: self.hours,
            utc_offset: self.utc_offset,
            latitude: self.latitude,
            longitude: self.longitude,
            north: self.north,
        })
    }

    /// Whether a View menu toggle is on.
    pub fn is_on(&self, id: &str) -> Option<bool> {
        Some(match id {
            "show.faces" => self.faces,
            "show.lines" => self.lines,
            "show.points" => self.points,
            "view.axes" => self.axes,
            "view.ground" => self.ground,
            "view.grid" => self.grid,
            "view.guides" => self.guides,
            "view.hidden" => self.hidden,
            "view.compensated" => self.compensated,
            "view.section" => self.section,
            "view.sectionplanes" => self.section_planes,
            "view.dimensions" => self.dimensions,
            "view.cplanes" => self.work_planes,
            "view.lights" => self.lights,
            "view.snap" => self.snap_grid,
            "view.xray" => self.xray,
            "view.wireframe" => self.face_style == FaceStyle::Wireframe,
            "view.basecolour" => self.face_style == FaceStyle::BaseColour,
            "view.colour" => self.face_style == FaceStyle::Shaded,
            "view.textures" => self.textures,
            "view.zebra" => self.zebra,
            "view.combs" => self.combs,
            "view.shadow" => self.shadows,
            "light.sun" => self.sun,
            "light.default" => !self.sun,
            _ => return None,
        })
    }

    /// Flip a View menu toggle. Returns false if `id` is not one.
    pub fn toggle(&mut self, id: &str) -> bool {
        let f = match id {
            "show.faces" => &mut self.faces,
            "show.lines" => &mut self.lines,
            "show.points" => &mut self.points,
            "view.axes" => &mut self.axes,
            "view.ground" => &mut self.ground,
            "view.grid" => &mut self.grid,
            "view.guides" => &mut self.guides,
            "view.hidden" => &mut self.hidden,
            "view.compensated" => &mut self.compensated,
            "view.section" => &mut self.section,
            "view.sectionplanes" => &mut self.section_planes,
            "view.dimensions" => &mut self.dimensions,
            "view.cplanes" => &mut self.work_planes,
            "view.lights" => &mut self.lights,
            "view.snap" => &mut self.snap_grid,
            "view.xray" => &mut self.xray,
            "view.shadow" => &mut self.shadows,
            "view.textures" => &mut self.textures,
            "view.zebra" => &mut self.zebra,
            "view.combs" => &mut self.combs,
            // One or the other.
            "light.sun" | "light.default" => {
                self.sun = id == "light.sun";
                return true;
            }
            // Face styles: one of them (X-ray goes with any).
            "view.wireframe" | "view.basecolour" | "view.colour" => {
                self.face_style = match id {
                    "view.wireframe" => FaceStyle::Wireframe,
                    "view.basecolour" => FaceStyle::BaseColour,
                    _ => FaceStyle::Shaded,
                };
                // Faces come back with a style that draws them.
                if id != "view.wireframe" {
                    self.faces = true;
                }
                return true;
            }
            _ => return false,
        };
        *f = !*f;
        true
    }
}

/// Whether two styles draw the same, whatever they are called.
pub fn same_look(a: &ViewStyle, b: &ViewStyle) -> bool {
    let mut b = b.clone();
    b.name.clone_from(&a.name);
    *a == b
}

/// The styles a document keeps (View & Materials Polish part 1): its own
/// styles, and its own versions of built-in ones, which win over the
/// built-in style of the same name. Saved in the file; not undo steps.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Styles {
    pub saved: Vec<ViewStyle>,
}

impl Styles {
    /// Whether `name` is one of the built-in styles.
    pub fn is_builtin(name: &str) -> bool {
        PRESETS.contains(&name)
    }

    /// The style called `name`: the document's version first.
    pub fn get(&self, name: &str) -> Option<ViewStyle> {
        self.saved
            .iter()
            .find(|s| s.name == name)
            .cloned()
            .or_else(|| ViewStyle::preset(name))
    }

    /// Every style, built-in ones first, in the order they show.
    pub fn all(&self) -> Vec<ViewStyle> {
        PRESETS
            .iter()
            .filter_map(|n| self.get(n))
            .chain(
                self.saved
                    .iter()
                    .filter(|s| !Self::is_builtin(&s.name))
                    .cloned(),
            )
            .collect()
    }

    /// Whether `v` differs from the style it is named after.
    pub fn changed(&self, v: &ViewStyle) -> bool {
        self.get(&v.name).is_none_or(|s| !same_look(&s, v))
    }

    /// Whether the document holds its own version of built-in `name`.
    pub fn overridden(&self, name: &str) -> bool {
        Self::is_builtin(name) && self.saved.iter().any(|s| s.name == name)
    }

    /// Write `v` into the style it is named after.
    pub fn update(&mut self, v: &ViewStyle) {
        match self.saved.iter_mut().find(|s| s.name == v.name) {
            Some(s) => *s = v.clone(),
            None => self.saved.push(v.clone()),
        }
    }

    /// Keep `v` as a new style, "Style 1", "Style 2" and so on; `v` takes
    /// the new name.
    pub fn save_new(&mut self, v: &mut ViewStyle) {
        let name = (1..)
            .map(|k| format!("Style {k}"))
            .find(|n| self.get(n).is_none())
            .unwrap_or_default();
        v.name = name;
        self.saved.push(v.clone());
    }

    /// Drop the document's version of built-in `name`: the built-in style.
    pub fn reset(&mut self, name: &str) -> Option<ViewStyle> {
        if !Self::is_builtin(name) {
            return None;
        }
        self.saved.retain(|s| s.name != name);
        ViewStyle::preset(name)
    }

    /// Rename a document style. Built-in styles keep their names, and two
    /// styles never share one.
    pub fn rename(&mut self, from: &str, to: &str) -> Result<(), &'static str> {
        let to = to.trim();
        if Self::is_builtin(from) {
            return Err("Built-in styles keep their names");
        }
        if to.is_empty() {
            return Err("A style needs a name");
        }
        if to != from && self.get(to).is_some() {
            return Err("There is already a style by that name");
        }
        let s = self
            .saved
            .iter_mut()
            .find(|s| s.name == from)
            .ok_or("No style by that name")?;
        s.name = to.to_owned();
        Ok(())
    }

    /// Delete a document style. Built-in styles stay.
    pub fn delete(&mut self, name: &str) -> bool {
        if Self::is_builtin(name) {
            return false;
        }
        let n = self.saved.len();
        self.saved.retain(|s| s.name != name);
        self.saved.len() != n
    }
}

/// The View menu's toggles.
pub const TOGGLES: [&str; 25] = [
    "show.faces",
    "show.lines",
    "show.points",
    "view.axes",
    "view.ground",
    "view.grid",
    "view.guides",
    "view.hidden",
    "view.compensated",
    "view.section",
    "view.sectionplanes",
    "view.dimensions",
    "view.cplanes",
    "view.lights",
    "view.snap",
    "view.xray",
    "view.wireframe",
    "view.basecolour",
    "view.colour",
    "view.textures",
    "view.zebra",
    "view.combs",
    "view.shadow",
    "light.sun",
    "light.default",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zebra_settings_reach_the_drawing_style() {
        let s = ViewStyle {
            zebra: true,
            zebra_width: 2.0,
            zebra_angle: 90.0,
            ..ViewStyle::default()
        }
        .apply(&Style::default());
        assert!(s.zebra);
        assert_eq!(s.zebra_width, 2.0);
        assert!((s.zebra_angle - std::f32::consts::FRAC_PI_2).abs() < 1e-6);
        let old: ViewStyle = serde_json::from_str(r#"{"name":"Old"}"#).expect("old style");
        assert_eq!(
            (old.zebra_width, old.comb_scale, old.comb_density),
            (1.0, 1.0, 1.0)
        );
    }

    #[test]
    fn ground_and_fog_reach_the_drawing_style() {
        let base = Style::default();
        let plain = ViewStyle::default().apply(&base);
        assert_eq!(plain.ground_opacity, 0.0);
        assert_eq!(plain.fog, None);
        assert_eq!(plain.sky_top, base.sky_top, "the default sky is unchanged");
        // The ground's darker bottom is worked out, within a shade of the old.
        let (a, b) = (plain.ground_bottom.0, base.ground_bottom.0);
        assert!((0..3).all(|i| a[i].abs_diff(b[i]) <= 3), "{a:?} vs {b:?}");
        let s = ViewStyle {
            sky_colour: [10, 20, 30],
            ground_colour: [100, 100, 100],
            ground_opacity: 2.0,
            ground_below: true,
            fog: true,
            fog_start: 0.6,
            fog_end: 0.4,
            ..ViewStyle::default()
        }
        .apply(&base);
        assert_eq!(s.sky_top, Rgba::rgb(10, 20, 30));
        assert_eq!(s.ground_near_horizon, Rgba::rgb(100, 100, 100));
        assert_eq!(s.ground_bottom, Rgba::rgb(93, 93, 93));
        assert_eq!(s.ground_opacity, 1.0);
        assert!(s.ground_below);
        assert_eq!(
            s.fog,
            Some([0.6, 0.6]),
            "the end never comes before the start"
        );
        // A style saved before part 4 reads back with them off.
        let old: ViewStyle = serde_json::from_str(r#"{"name":"Old"}"#).expect("old style");
        assert!(!old.fog && old.ground_opacity == 0.0 && old.sky_colour == SKY);
    }

    #[test]
    fn every_preset_exists_and_keeps_its_name() {
        for p in PRESETS {
            assert_eq!(ViewStyle::preset(p).expect("preset").name, p);
        }
        assert!(ViewStyle::preset("Nope").is_none());
    }

    #[test]
    fn styles_map_to_drawing() {
        let base = Style::default();
        let d = ViewStyle::default().apply(&base);
        assert_eq!(d.faces, FaceDraw::Solid);
        assert!(d.profile_width > d.edge_width, "profiles on by default");
        let w = ViewStyle::preset("Wireframe").unwrap().apply(&base);
        assert_eq!(w.faces, FaceDraw::None);
        let x = ViewStyle::preset("X-ray").unwrap().apply(&base);
        assert_eq!(x.faces, FaceDraw::XRay);
        assert!(x.face_front.0[3] < 255);
        let m = ViewStyle::preset("Technical").unwrap().apply(&base);
        assert_eq!(m.face_back, m.face_front);
        let mut b = ViewStyle::default();
        assert!(b.toggle("view.basecolour"));
        let bc = b.apply(&base);
        assert!(
            !bc.materials && bc.face_back != bc.face_front,
            "front and back, no materials"
        );
        let h = ViewStyle::preset("Hidden Line").unwrap().apply(&base);
        assert_eq!((h.face_front, h.diffuse), (PAPER, 0.0));
    }

    #[test]
    fn toggles_flip_and_read_back() {
        let mut v = ViewStyle::default();
        for id in TOGGLES {
            let was = v.is_on(id).expect("a toggle");
            assert!(v.toggle(id));
            assert_eq!(v.is_on(id), Some(!was));
        }
        assert!(!v.toggle("view.nothing"));
    }

    #[test]
    fn a_saved_style_reads_back_and_missing_fields_default() {
        let v = ViewStyle::preset("Technical").unwrap();
        let text = serde_json::to_string(&v).unwrap();
        assert_eq!(serde_json::from_str::<ViewStyle>(&text).unwrap(), v);
        let partial: ViewStyle = serde_json::from_str(r#"{"xray": true}"#).unwrap();
        assert!(partial.xray && partial.faces);
    }

    /// Saved styles (View & Materials Polish part 1).
    #[test]
    fn styles_are_saved_updated_renamed_and_deleted() {
        let mut book = Styles::default();
        let mut v = ViewStyle::default();
        assert!(!book.changed(&v));
        v.line_width = 3.0;
        assert!(book.changed(&v), "a change shows");
        book.save_new(&mut v);
        assert_eq!(v.name, "Style 1");
        assert!(!book.changed(&v));
        v.xray = true;
        assert!(book.changed(&v));
        book.update(&v);
        assert!(!book.changed(&v) && book.get("Style 1").unwrap().xray);
        assert_eq!(book.all().len(), PRESETS.len() + 1);
        // A built-in style, updated, is the document's version until reset.
        let d = ViewStyle {
            grid: false,
            ..Default::default()
        };
        book.update(&d);
        assert!(book.overridden("Default") && !book.get("Default").unwrap().grid);
        assert_eq!(book.all().len(), PRESETS.len() + 1, "still listed once");
        assert!(book.reset("Default").unwrap().grid);
        assert!(!book.overridden("Default"));
        // Built-in styles keep their names and stay.
        assert!(book.rename("Default", "Mine").is_err());
        assert!(!book.delete("X-ray"));
        assert!(book.rename("Style 1", "Technical").is_err(), "taken");
        assert!(book.rename("Style 1", " ").is_err());
        book.rename("Style 1", "Night").unwrap();
        assert!(book.get("Night").is_some_and(|s| s.xray));
        let text = serde_json::to_string(&book).unwrap();
        assert_eq!(serde_json::from_str::<Styles>(&text).unwrap(), book);
        assert!(book.delete("Night") && book.get("Night").is_none());
    }

    /// The face style buttons (owner, 2026-11-12): one of Wireframe, Base
    /// Colour and Colour/Material at a time; X-ray and Hidden Geometry
    /// stay separate.
    #[test]
    fn the_face_style_buttons_are_one_of_three() {
        let mut v = ViewStyle::default();
        assert_eq!(v.is_on("view.colour"), Some(true));
        v.toggle("view.xray");
        v.toggle("view.wireframe");
        assert_eq!(v.is_on("view.wireframe"), Some(true));
        assert_eq!(v.is_on("view.colour"), Some(false));
        assert!(v.xray && !v.hidden, "X-ray kept; hidden geometry still off");
        v.toggle("view.wireframe");
        assert_eq!(
            v.is_on("view.wireframe"),
            Some(true),
            "pressing it again keeps it"
        );
        v.faces = false;
        v.toggle("view.basecolour");
        assert!(v.faces && v.is_on("view.basecolour") == Some(true));
        v.toggle("view.colour");
        assert_eq!(v.face_style, FaceStyle::Shaded);
    }
}
