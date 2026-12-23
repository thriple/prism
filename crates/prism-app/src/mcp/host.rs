//! The tools, run on the main thread against the open document (brief
//! 21). Actions go through the registry exactly as a menu click does, so
//! every change is a command in the undo history.

use serde_json::{Value, json};

use prism_math::DVec3;
use prism_tools::{Button, Input, Key};

use super::protocol::{Host, Output};
use crate::chrome::{Chrome, Source};
use crate::files::Files;
use crate::viewport::Viewport;

pub struct AppHost<'a> {
    pub chrome: &'a mut Chrome,
    pub viewport: &'a mut Viewport,
    pub files: &'a mut Files,
    /// Next and previous tab, for the app to apply.
    pub tab_actions: &'a mut Vec<isize>,
    /// The tool the viewport has (kept in step when a tool is picked).
    pub last_tool: &'a mut &'static str,
}

/// Most faces and edges `get_geometry` lists unless asked.
const GEOMETRY_LIMIT: usize = 200;

/// A number for reading: six decimals is a micrometre.
fn round(x: f64) -> f64 {
    (x * 1e6).round() / 1e6
}

fn point(p: DVec3) -> Value {
    json!([round(p.x), round(p.y), round(p.z)])
}

fn parse_point(v: &Value) -> Option<DVec3> {
    let a = v.as_array()?;
    if a.len() != 3 {
        return None;
    }
    Some(DVec3::new(a[0].as_f64()?, a[1].as_f64()?, a[2].as_f64()?))
}

impl Host for AppHost<'_> {
    fn call(&mut self, name: &str, args: &Value) -> Result<Output, String> {
        self.chrome.rules = crate::app::rules(self.viewport, self.chrome.recent.len());
        let v = match name {
            "get_model" => self.model(),
            "get_selection" => self.selection(),
            "get_inspector" => self.inspector(),
            "set_inspector" => {
                let get = |k: &str| args.get(k).and_then(Value::as_str);
                let (Some(key), Some(value)) = (get("key"), get("value")) else {
                    return Err("key and value are text".into());
                };
                self.viewport.session.inspector_set(key, value)?;
                self.inspector()
            }
            "get_health" => self.health(),
            "validate_solids" => self.solids(),
            "heal" => {
                let did = self.viewport.session.heal_solids();
                json!({"healed": did, "solids": self.solids()})
            }
            "export_step" => self.export_step(args)?,
            "export_dxf" => self.export_drawing(args, prism_file::drawing::Format::Dxf)?,
            "export_svg" => self.export_drawing(args, prism_file::drawing::Format::Svg)?,
            "import_dxf" => self.import_drawing(args, prism_file::drawing::Format::Dxf)?,
            "import_svg" => self.import_drawing(args, prism_file::drawing::Format::Svg)?,
            "import_step" => self.import_step(args)?,
            "list_actions" => self.actions(args.get("query").and_then(Value::as_str)),
            "get_geometry" => self.geometry(
                args.get("limit")
                    .and_then(Value::as_u64)
                    .map_or(GEOMETRY_LIMIT, |n| n as usize),
            ),
            "use_tool" => self.use_tool(args)?,
            "add_text" => self.add_text(args)?,
            "list_dimensions" => self.dimensions(),
            "add_dimension" => {
                let get = |k: &str| args.get(k).and_then(parse_point);
                let (Some(a), Some(b), Some(offset)) = (get("a"), get("b"), get("offset")) else {
                    return Err("a, b and offset are [x, y, z]".into());
                };
                match self.viewport.session.add_dimension_line(a, b, offset) {
                    Some(id) => json!({"id": id, "dimensions": self.dimensions()}),
                    None => return Err("a and b must be two different points".into()),
                }
            }
            "list_sections" => self.sections(),
            "add_section" => {
                let origin = args.get("origin").and_then(parse_point);
                let normal = args.get("normal").and_then(parse_point);
                let (Some(origin), Some(normal)) = (origin, normal) else {
                    return Err("origin and normal are [x, y, z]".into());
                };
                match self.viewport.session.add_section_plane(origin, normal) {
                    Some(id) => json!({"id": id, "sections": self.sections()}),
                    None => return Err("that is not a plane: the normal has no length".into()),
                }
            }
            "set_section_active" => {
                let id = args
                    .get("id")
                    .and_then(Value::as_u64)
                    .ok_or("id is the number from list_sections")?;
                let active = args.get("active").and_then(Value::as_bool).unwrap_or(true);
                if !self
                    .viewport
                    .session
                    .set_section_plane_active(id as u32, active)
                {
                    return Err(format!("no section plane {id}"));
                }
                self.sections()
            }
            "list_construction_planes" => self.work_planes(),
            "add_construction_plane" => {
                let three: Option<Vec<prism_math::DVec3>> = args
                    .get("points")
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(parse_point).collect());
                let (origin, normal) = match three {
                    // Through three points: the first is the origin.
                    Some(p) if p.len() == 3 => (p[0], (p[1] - p[0]).cross(p[2] - p[0])),
                    Some(_) => return Err("points are three [x, y, z] points".into()),
                    None => {
                        let origin = args.get("origin").and_then(parse_point);
                        let normal = args.get("normal").and_then(parse_point);
                        let (Some(origin), Some(normal)) = (origin, normal) else {
                            return Err(
                                "give origin and normal as [x, y, z], or three points".into()
                            );
                        };
                        (origin, normal)
                    }
                };
                match self.viewport.session.add_work_plane(origin, normal) {
                    Some(id) => json!({"id": id, "planes": self.work_planes()}),
                    None => return Err("that is not a plane: the normal has no length".into()),
                }
            }
            "set_construction_plane_active" => {
                let id = args
                    .get("id")
                    .and_then(Value::as_u64)
                    .ok_or("id is the number from list_construction_planes")?;
                let active = args.get("active").and_then(Value::as_bool).unwrap_or(true);
                if !self
                    .viewport
                    .session
                    .set_work_plane_active(id as u32, active)
                {
                    return Err(format!("no construction plane {id}"));
                }
                self.work_planes()
            }
            "list_lights" => self.lights(),
            "add_light" => self.add_light(args)?,
            "edit_light" => self.edit_light(args)?,
            "set_environment" => self.set_environment(args)?,
            "set_render" => self.set_render(args)?,
            "list_joints" => self.joints(),
            "add_joint" => {
                let kind = match args.get("kind").and_then(Value::as_str) {
                    Some("hinge") => prism_doc::JointKind::Hinge,
                    Some("slide") => prism_doc::JointKind::Slide,
                    Some("ball") => prism_doc::JointKind::Ball,
                    Some("fixed") => prism_doc::JointKind::Fixed,
                    _ => {
                        return Err("kind is \"hinge\", \"slide\", \"ball\" or \"fixed\"".into());
                    }
                };
                let a = args.get("a").and_then(Value::as_u64);
                let b = args.get("b").and_then(Value::as_u64);
                let origin = args.get("origin").and_then(parse_point);
                let dir = args.get("dir").and_then(parse_point);
                let (Some(a), Some(b), Some(origin), Some(dir)) = (a, b, origin, dir) else {
                    return Err(
                        "a, b (instance ids), origin and dir are required ([x, y, z] for origin and dir)"
                            .into(),
                    );
                };
                match self
                    .viewport
                    .session
                    .add_joint_mcp(kind, a as u32, b as u32, origin, dir)
                {
                    Some(id) => json!({"id": id, "joints": self.joints()}),
                    None => {
                        return Err(
                            "a and b must be two different parts in the open group, with an axis that has length"
                                .into(),
                        );
                    }
                }
            }
            "remove_joint" => {
                let id = args
                    .get("id")
                    .and_then(Value::as_u64)
                    .ok_or("id is the number from list_joints")?;
                if !self.viewport.session.remove_joint_mcp(id as u32) {
                    return Err(format!("no joint {id}"));
                }
                self.joints()
            }
            "deform" => {
                let kind = match args.get("kind").and_then(Value::as_str) {
                    Some("bend") => prism_ops::deform::DeformKind::Bend,
                    Some("twist") => prism_ops::deform::DeformKind::Twist,
                    Some("taper") => prism_ops::deform::DeformKind::Taper,
                    _ => return Err("kind is \"bend\", \"twist\" or \"taper\"".into()),
                };
                let amount = args.get("amount").and_then(Value::as_f64).ok_or(
                    "amount is a number: degrees for a bend or twist, a scale for a taper",
                )?;
                let amount = match kind {
                    prism_ops::deform::DeformKind::Taper => amount,
                    _ => amount.to_radians(),
                };
                let ids: Vec<u32> = args
                    .get("instances")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(Value::as_u64)
                            .map(|i| i as u32)
                            .collect()
                    })
                    .unwrap_or_default();
                self.viewport
                    .session
                    .deform_mcp(kind, amount, &ids)
                    .map_err(|why| why.to_owned())?;
                json!({"done": true, "undo": "run_action edit.undo", "inspector": "get_inspector shows it as feature rows; set_inspector changes its amount and span"})
            }
            "paint" => self.paint(args)?,
            "edit_material" => self.edit_material(args)?,
            "replay_session" => replay(args)?,
            "run_action" => self.run(args.get("id").and_then(Value::as_str))?,
            // The app takes it after drawing the next frame.
            "screenshot" => return Err("Screenshots are taken by the app's window.".into()),
            _ => return Err(format!("Unknown tool: {name}")),
        };
        Ok(Output::Text(
            serde_json::to_string_pretty(&v).unwrap_or_default(),
        ))
    }
}

impl AppHost<'_> {
    fn counts(&self) -> Value {
        let c = self.viewport.counts();
        json!({"faces": c.faces, "edges": c.edges, "points": c.points, "groups": c.groups})
    }

    fn model(&self) -> Value {
        let s = &self.viewport.session;
        let m = s.work_model();
        let groups: Vec<Value> = s
            .outline()
            .into_iter()
            .map(|r| {
                json!({
                    "label": r.label,
                    "kind": r.kind,
                    "depth": r.depth,
                    "shown": r.shown,
                    "hidden": r.hidden,
                    "locked": r.locked,
                    "selected": r.selected,
                    "open": r.open,
                })
            })
            .collect();
        let document = self
            .chrome
            .docs
            .get(self.chrome.active_doc)
            .map(|(name, unsaved)| json!({"name": name, "unsaved": unsaved}));
        let units = s.number.units;
        let bounds = s
            .scene()
            .bounds
            .map(|(lo, hi)| json!({"min": point(lo), "max": point(hi)}));
        json!({
            "document": document,
            "units": {
                "shown_in": units.length.name(),
                "decimals": units.decimals,
                "coordinates": "Points and lengths in the tools are metres; typed values are read in the shown unit unless they name one (400mm, 2.5m, 3').",
            },
            "bounds": bounds,
            "tool": self.chrome.active_tool,
            "in_open_group": !s.open_path().is_empty(),
            "model": {
                "faces": m.face_count(),
                "edges": m.edge_count(),
                "points": m.vertex_count(),
                "note": "Counts are for the open group's model (the whole model when no group is open).",
            },
            "groups_and_components": groups,
            "selection": self.counts(),
            "view_style": s.view_style().name,
            "camera": {
                "eye": point(s.camera().eye),
                "target": point(s.camera().target),
                "projection": if s.lens().parallel { "parallel" } else { "perspective" },
                "field_of_view_degrees": s.lens().fov,
                "note": "Change it with run_action: cam.v.top (and front, back, left, right, bottom, iso), cam.persp, cam.parallel, cam.zoomsel, cam.extents.",
            },
            "materials": s.material_rows().into_iter().map(|r| json!({
                "id": r.id.0,
                "name": r.name,
                "colour": format!("#{:02x}{:02x}{:02x}", r.srgba[0], r.srgba[1], r.srgba[2]),
                "opacity": f32::from(r.srgba[3]) / 255.0,
                "roughness": r.roughness,
                "metalness": r.metalness,
                "glass": r.material.surface().glass,
                "ior": r.material.surface().ior,
                "glow": r.material.surface().glow,
                // Null: it glows in its own colour or image.
                "glow_colour": r.material.surface().emission.map(hex_of),
                "coat": r.material.surface().coat,
                "coat_roughness": r.material.surface().coat_roughness,
                "bump": r.material.surface().bump,
                "grain": r.material.surface().grain,
                "film": r.material.surface().film,
                "film_shift": r.material.surface().film_shift,
                "bump_image": r.bump_image.map(|t| t.pixels),
                "used": r.used,
                // A textured material's colour above is its image's average.
                "texture": r.texture.map(|t| json!({
                    "pixels": t.pixels,
                    "width_m": t.size[0],
                    "height_m": t.size[1],
                })),
            })).collect::<Vec<_>>(),
            "can_undo": self.viewport.can_undo(),
            "can_redo": self.viewport.can_redo(),
        })
    }

    fn selection(&self) -> Value {
        use prism_tools::session::EntityInfo;
        match self.viewport.session.entity_info() {
            EntityInfo::Instance {
                name,
                kind,
                tags,
                hidden,
                locked,
                material,
                ..
            } => json!({
                "kind": kind,
                "name": name,
                "tags": tags.iter().map(|t| t.0).collect::<Vec<_>>(),
                "hidden": hidden,
                "locked": locked,
                "material": material,
            }),
            EntityInfo::Geometry {
                groups,
                faces,
                edges,
                points,
                area,
                materials,
                ..
            } => json!({
                "groups": groups,
                "faces": faces,
                "edges": edges,
                "points": points,
                "face_area": area,
                "materials": materials.map(|(f, b)| json!({"front": f, "back": b})),
            }),
        }
    }

    fn inspector(&self) -> Value {
        use prism_tools::session::FieldKind;
        let i = self.viewport.session.inspector();
        let sections: Vec<Value> = i
            .sections
            .iter()
            .map(|s| {
                let fields: Vec<Value> = s
                    .fields
                    .iter()
                    .map(|f| {
                        let kind = match &f.kind {
                            FieldKind::Text => "text",
                            FieldKind::Length => "length",
                            FieldKind::Toggle => "toggle",
                            FieldKind::Choice(_) => "choice",
                            FieldKind::Suggest(_) => "suggest",
                            FieldKind::Fixed => "fixed",
                            FieldKind::Action => "action",
                        };
                        let mut v = json!({
                            "key": f.key, "label": f.label, "kind": kind,
                            "value": f.text, "mixed": f.mixed,
                        });
                        if let FieldKind::Choice(o) | FieldKind::Suggest(o) = &f.kind {
                            v["options"] = json!(o);
                        }
                        v
                    })
                    .collect();
                json!({"title": s.title, "fields": fields})
            })
            .collect();
        json!({"summary": i.summary, "path": i.path, "sections": sections})
    }

    fn health(&self) -> Value {
        let rows: Vec<Value> = self
            .viewport
            .session
            .health_rows()
            .into_iter()
            .map(|r| {
                json!({
                    "check": r.key,
                    "label": r.label,
                    "count": r.count,
                    "detail": r.detail,
                    "fix": r.fix,
                })
            })
            .collect();
        json!(rows)
    }

    /// File > Export > STEP's text (Solids & CAD part 5b).
    fn export_step(&self, args: &Value) -> Result<Value, String> {
        let unit = match args.get("unit").and_then(Value::as_str).unwrap_or("mm") {
            "mm" => prism_math::LengthUnit::Millimetres,
            "cm" => prism_math::LengthUnit::Centimetres,
            "m" => prism_math::LengthUnit::Metres,
            "in" => prism_math::LengthUnit::Inches,
            u => return Err(format!("Unknown unit {u}: use mm, cm, m or in")),
        };
        let s = &self.viewport.session;
        let only = args
            .get("selection_only")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let faces = only.then(|| s.selection().faces.clone());
        let e =
            prism_file::step::export(s.document().assembly(), "Prism model", unit, faces.as_ref())
                .map_err(str::to_owned)?;
        Ok(json!({
            "summary": e.summary(),
            "solids": e.solids,
            "sheets": e.sheets,
            "left_out": e.left_out,
            "text": e.text,
        }))
    }

    /// File > Export > DXF / SVG's text (Solids & CAD part 6a).
    fn export_drawing(
        &self,
        args: &Value,
        format: prism_file::drawing::Format,
    ) -> Result<Value, String> {
        use prism_file::drawing::{self, View};
        let unit = match args.get("unit").and_then(Value::as_str).unwrap_or("mm") {
            "mm" => prism_math::LengthUnit::Millimetres,
            "cm" => prism_math::LengthUnit::Centimetres,
            "m" => prism_math::LengthUnit::Metres,
            "in" => prism_math::LengthUnit::Inches,
            u => return Err(format!("Unknown unit {u}: use mm, cm, m or in")),
        };
        let name = args.get("view").and_then(Value::as_str).unwrap_or("flat");
        let view = View::of(name).ok_or(format!(
            "Unknown view {name}: use flat, top, front, side or section"
        ))?;
        let s = &self.viewport.session;
        let only = args
            .get("selection_only")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let none_f = Default::default();
        let none_e = Default::default();
        let none_g = Default::default();
        let scope = drawing::Scope {
            path: s.open_path(),
            faces: if only { &s.selection().faces } else { &none_f },
            edges: if only { &s.selection().edges } else { &none_e },
            groups: if only { s.selected_groups() } else { &none_g },
        };
        let (comp, _) = s.document().assembly().compensated();
        let e = drawing::export(&comp, scope, view, unit, format).map_err(str::to_owned)?;
        Ok(json!({
            "summary": e.summary(),
            "parts": e.parts,
            "paths": e.paths,
            "left_out": e.left_out,
            "close": e.close,
            "text": e.text,
        }))
    }

    /// File > Import of DXF or SVG text (Solids & CAD part 6b).
    fn import_drawing(
        &mut self,
        args: &Value,
        format: prism_file::drawing::Format,
    ) -> Result<Value, String> {
        use prism_file::drawing;
        let text = args
            .get("text")
            .and_then(Value::as_str)
            .ok_or("This tool needs the file's text")?;
        let unit = match args.get("unit").and_then(Value::as_str).unwrap_or("mm") {
            "mm" => prism_math::LengthUnit::Millimetres,
            "cm" => prism_math::LengthUnit::Centimetres,
            "m" => prism_math::LengthUnit::Metres,
            "in" => prism_math::LengthUnit::Inches,
            u => return Err(format!("Unknown unit {u}: use mm, cm, m or in")),
        };
        let read = drawing::read(text.as_bytes(), format)?;
        let metres = read.stated.unwrap_or(drawing::metres(unit));
        let made = drawing::import(&read, metres, "Drawing")?;
        let (summary, edges, faces) = (made.summary(), made.edges, made.faces);
        if !self.viewport.session.import_assembly(made.assembly) {
            return Err("Nothing to import".into());
        }
        Ok(json!({
            "summary": summary,
            "edges": edges,
            "faces": faces,
            "left_out": read.skipped,
        }))
    }

    /// File > Import of STEP text (Solids & CAD part 5c).
    fn import_step(&mut self, args: &Value) -> Result<Value, String> {
        let text = args
            .get("text")
            .and_then(Value::as_str)
            .ok_or("import_step needs the STEP text")?;
        let s = &mut self.viewport.session;
        let read = prism_file::step::import(text, s.model().tol().dist)?;
        let summary = read.summary();
        let (solids, sheets, refused) = (read.solids, read.sheets, read.refused.clone());
        if !s.import_assembly(read.assembly) {
            return Err("Nothing to import".into());
        }
        Ok(json!({
            "summary": summary,
            "solids": solids,
            "sheets": sheets,
            "refused": refused,
        }))
    }

    fn add_text(&mut self, args: &Value) -> Result<Value, String> {
        use prism_tools::session::{TextKind, TextSettings};
        let text = args
            .get("text")
            .and_then(Value::as_str)
            .ok_or("text is the words to set")?;
        let word = |k: &str| args.get(k).and_then(Value::as_str);
        let mut set = TextSettings {
            text: text.to_owned(),
            ..TextSettings::default()
        };
        if let Some(w) = word("font") {
            set.font = prism_text::Font::from_word(w).ok_or("font is Sans, Serif or Mono")?;
        }
        if let Some(h) = args.get("height").and_then(Value::as_f64) {
            set.height = h;
        }
        if let Some(d) = args.get("depth").and_then(Value::as_f64) {
            set.depth = d;
        }
        set.kind = match word("mode").map(str::to_ascii_lowercase).as_deref() {
            None | Some("face") => TextKind::Face,
            Some("outline") => TextKind::Outline,
            Some("solid") => TextKind::Solid,
            Some(_) => return Err("mode is Face, Outline or Solid".into()),
        };
        let origin = args
            .get("origin")
            .and_then(parse_point)
            .unwrap_or(DVec3::ZERO);
        let normal = args.get("normal").and_then(parse_point).unwrap_or(DVec3::Z);
        let missing = prism_text::layout(&set.text, set.font, set.height).missing;
        let id = self
            .viewport
            .session
            .add_text(set, origin, normal)
            .map_err(str::to_owned)?;
        Ok(json!({"id": id, "missing": missing}))
    }

    fn dimensions(&self) -> Value {
        let rows: Vec<Value> = self
            .viewport
            .session
            .document()
            .assembly()
            .dimensions()
            .0
            .iter()
            .map(|(id, d)| {
                json!({
                    "id": id.0,
                    "a": point(d.a),
                    "b": point(d.b),
                    "offset": point(d.offset),
                    "length": round(d.length()),
                })
            })
            .collect();
        json!(rows)
    }

    fn sections(&self) -> Value {
        let asm = self.viewport.session.document().assembly();
        let active = asm.active_section().map(|(id, _)| id);
        let rows: Vec<Value> = asm
            .sections()
            .0
            .iter()
            .map(|(id, s)| {
                json!({
                    "id": id.0,
                    "name": s.name,
                    "origin": point(s.origin),
                    "normal": point(s.normal),
                    "active": active == Some(*id),
                })
            })
            .collect();
        json!(rows)
    }

    fn work_planes(&self) -> Value {
        let asm = self.viewport.session.document().assembly();
        let active = asm.active_work_plane().map(|(id, _)| id);
        let rows: Vec<Value> = asm
            .work_planes()
            .0
            .iter()
            .map(|(id, p)| {
                json!({
                    "id": id.0,
                    "name": p.name,
                    "origin": point(p.origin),
                    "normal": point(p.normal),
                    "active": active == Some(*id),
                })
            })
            .collect();
        json!(rows)
    }

    fn lights(&self) -> Value {
        use prism_doc::LightKind as K;
        let s = &self.viewport.session;
        let rows: Vec<Value> = s
            .lights()
            .iter()
            .map(|(id, l)| {
                let mut v = json!({
                    "id": id.0,
                    "name": l.name,
                    "kind": l.kind.name().to_lowercase(),
                    "at": point(l.at),
                    "target": point(l.target),
                    "colour": hex_of(l.color),
                    "brightness": l.brightness,
                    "on": l.on,
                });
                match l.kind {
                    K::Point { radius } => v["radius"] = json!(radius),
                    K::Spot {
                        radius,
                        angle,
                        soft,
                    } => {
                        v["radius"] = json!(radius);
                        v["angle"] = json!(angle.to_degrees());
                        v["soft"] = json!(soft);
                    }
                    K::Area { width, height } => {
                        v["width"] = json!(width);
                        v["height"] = json!(height);
                    }
                }
                v
            })
            .collect();
        let e = s.environment();
        json!({
            "lights": rows,
            "environment": {
                "sky_image": e.image.as_ref().map(|i| i.0.clone()),
                "turn": e.turn.to_degrees(),
                "shown": e.shown,
                "sky": e.sky,
                "sun": e.sun,
            },
        })
    }

    fn add_light(&mut self, args: &Value) -> Result<Value, String> {
        let kind = match args.get("kind").and_then(Value::as_str) {
            Some("point") => "Point",
            Some("spot") => "Spot",
            Some("area") => "Area",
            _ => return Err("kind is point, spot or area".into()),
        };
        let at = args.get("at").and_then(parse_point);
        let target = args.get("target").and_then(parse_point);
        let (Some(at), Some(target)) = (at, target) else {
            return Err("give at and target as [x, y, z]".into());
        };
        let light = change_light(prism_doc::Light::new(kind, at, target), args)?;
        let id = self
            .viewport
            .session
            .add_light(light)
            .ok_or("the lamp must stand away from its target")?;
        Ok(json!({"id": id.0, "lights": self.lights()["lights"]}))
    }

    fn edit_light(&mut self, args: &Value) -> Result<Value, String> {
        let s = &mut self.viewport.session;
        let id = args
            .get("id")
            .and_then(Value::as_u64)
            .map(|n| prism_doc::LightId(n as u32))
            .ok_or("id is the number from list_lights")?;
        let old = s
            .document()
            .assembly()
            .light(id)
            .ok_or_else(|| format!("no light {}", id.0))?
            .clone();
        if args.get("delete").and_then(Value::as_bool) == Some(true) {
            s.light_input(prism_tools::session::LightOp::Delete(id));
        } else {
            let light = change_light(old, args)?;
            if !light.sound() {
                return Err("the lamp must stand away from its target".into());
            }
            s.edit_light(id, light);
        }
        Ok(self.lights()["lights"].clone())
    }

    fn set_environment(&mut self, args: &Value) -> Result<Value, String> {
        let s = &mut self.viewport.session;
        // Everything is checked first, so a refusal changes nothing.
        let mut e = s.environment().clone();
        let [sky, sun] = ["sky", "sun"].map(|k| number_in(args, k, 0.0, 100.0));
        let turn = number_in(args, "turn", -360.0, 360.0)?;
        let (sky, sun) = (sky?, sun?);
        if let Some(path) = args.get("sky_image").and_then(Value::as_str) {
            let o = crate::doc_files::open_path(path)?;
            s.load_sky(o.bytes)?;
            e = s.environment().clone();
        } else if args.get("sky_image").is_some_and(Value::is_null) && e.image.take().is_some() {
            e.sun = 1.0;
        }
        if let Some(x) = sky {
            e.sky = x as f32;
        }
        if let Some(x) = sun {
            e.sun = x as f32;
        }
        if let Some(x) = turn {
            e.turn = x.to_radians();
        }
        if let Some(x) = args.get("shown").and_then(Value::as_bool) {
            e.shown = x;
        }
        if e != *s.environment() {
            s.light_input(prism_tools::session::LightOp::Environment(e, "assistant"));
        }
        Ok(self.lights()["environment"].clone())
    }

    /// Change the render settings given, and return them all.
    fn set_render(&mut self, args: &Value) -> Result<Value, String> {
        use prism_doc::{Look, render};
        let s = &mut self.viewport.session;
        let mut r = *s.render();
        let whole = |k: &str, most: u32| -> Result<Option<u32>, String> {
            Ok(number_in(args, k, 1.0, f64::from(most))?.map(|x| x.round() as u32))
        };
        if let Some(x) = whole("samples", render::MOST_SAMPLES)? {
            r.samples = x;
        }
        if let Some(x) = whole("bounces", render::MOST_BOUNCES)? {
            r.bounces = x;
        }
        if let Some(x) = whole("final_samples", render::MOST_SAMPLES)? {
            r.final_samples = x;
        }
        if let Some(x) = whole("size", *render::SIZES.end())? {
            r.size = x;
        }
        let stops = f64::from(render::MOST_EXPOSURE);
        for (k, lo, hi, to) in [
            ("denoise", 0.0, 1.0, &mut r.smooth),
            ("exposure", -stops, stops, &mut r.exposure),
            ("warmth", -1.0, 1.0, &mut r.warmth),
            (
                "minutes",
                0.0,
                f64::from(render::MOST_MINUTES),
                &mut r.limit,
            ),
            ("blur", 0.0, f64::from(render::MOST_BLUR), &mut r.blur),
        ] {
            if let Some(x) = number_in(args, k, lo, hi)? {
                *to = x as f32;
            }
        }
        match args.get("focus") {
            None => {}
            Some(Value::Null) => r.focus = None,
            Some(p) => r.focus = Some(parse_point(p).ok_or("focus is [x, y, z] or null")?),
        }
        if let Some(x) = args.get("clay").and_then(Value::as_bool) {
            r.clay = x;
        }
        if let Some(name) = args.get("look").and_then(Value::as_str) {
            r.look = Look::ALL
                .into_iter()
                .find(|l| l.name().eq_ignore_ascii_case(name))
                .ok_or("look is \"neutral\", \"film\" or \"plain\"")?;
        }
        if !r.sound() {
            return Err("a setting is out of range".into());
        }
        s.set_render(r, "assistant");
        let r = s.render();
        Ok(json!({
            "samples": r.samples,
            "bounces": r.bounces,
            "denoise": r.smooth,
            "exposure": r.exposure,
            "warmth": r.warmth,
            "look": r.look.name().to_lowercase(),
            "blur": r.blur,
            "focus": r.focus.map(point),
            "clay": r.clay,
            "size": r.size,
            "final_samples": r.final_samples,
            "minutes": r.limit,
        }))
    }

    fn joints(&self) -> Value {
        let asm = self.viewport.session.document().assembly();
        let rows: Vec<Value> = asm
            .joints()
            .0
            .iter()
            .map(|(id, j)| {
                json!({
                    "id": id.0,
                    "kind": match j.kind {
                        prism_doc::JointKind::Hinge => "hinge",
                        prism_doc::JointKind::Slide => "slide",
                        prism_doc::JointKind::Ball => "ball",
                        prism_doc::JointKind::Fixed => "fixed",
                    },
                    "a": j.a.0,
                    "b": j.b.0,
                    "origin": point(j.axis_origin),
                    "dir": point(j.axis_dir),
                    "min": j.min,
                    "max": j.max,
                    "stopped": j.stopped,
                })
            })
            .collect();
        json!(rows)
    }

    fn solids(&self) -> Value {
        use prism_tools::session::SolidOf;
        let rows: Vec<Value> = self
            .viewport
            .session
            .solid_rows()
            .into_iter()
            .map(|r| {
                let (faces, group) = match &r.of {
                    SolidOf::Faces(f) => (f.iter().map(|x| x.0).collect::<Vec<_>>(), None),
                    SolidOf::Group(g) => (Vec::new(), Some(g.0)),
                };
                json!({
                    "name": r.name,
                    "valid": r.valid,
                    "volume": r.volume,
                    "reasons": r.reasons,
                    "note": r.note,
                    "faces": faces,
                    "group": group,
                })
            })
            .collect();
        json!(rows)
    }

    fn actions(&self, query: Option<&str>) -> Value {
        let words: Vec<String> = query
            .unwrap_or("")
            .split_whitespace()
            .map(str::to_lowercase)
            .collect();
        let rows: Vec<Value> = self
            .chrome
            .reg
            .all()
            .iter()
            .filter(|a| {
                let hay = format!("{} {} {}", a.id, a.name, a.menu_path.join(" ")).to_lowercase();
                words.iter().all(|w| hay.contains(w))
            })
            .map(|a| {
                let mut row = json!({
                    "id": a.id,
                    "name": a.name,
                    "menu": a.menu_path.join(" > "),
                    "can_run": self.chrome.enabled(a.id),
                });
                let key = self.chrome.key_label(a.id);
                if !key.is_empty() {
                    row["key"] = json!(key);
                }
                if let Some(why) = self.chrome.reg.why_disabled(a.id, &self.chrome.rules) {
                    row["why_not"] = json!(why);
                }
                row
            })
            .collect();
        json!(rows)
    }

    /// A tool picked from the chrome reaches the viewport now (the app
    /// would do it on the next frame).
    fn follow_tool(&mut self) {
        if self.chrome.active_tool != *self.last_tool {
            self.viewport.tool_changed(self.chrome.active_tool);
            *self.last_tool = self.chrome.active_tool;
        }
    }

    fn geometry(&self, limit: usize) -> Value {
        let s = &self.viewport.session;
        let m = s.work_model();
        let t = s.open_transform();
        let faces: Vec<Value> = m
            .faces()
            .take(limit)
            .map(|(id, f)| {
                let outer: Vec<Value> = m
                    .points(&f.outer)
                    .into_iter()
                    .map(|p| point(t.transform_point3(p)))
                    .collect();
                let mut j = json!({
                    "id": id.0,
                    "area": round(m.face_area(id)),
                    "outer": outer,
                    "holes": f.holes.len(),
                    // Material ids (get_model lists them); null is Default.
                    "front_material": f.paint.front.map(|m| m.0),
                    "back_material": f.paint.back.map(|m| m.0),
                });
                match f.surface.clone() {
                    prism_geom::Surface::Plane(pl) => {
                        j["normal"] = point(t.transform_vector3(pl.normal).normalize_or_zero());
                    }
                    // A curved face (Exact Curves part 4), as placed in the
                    // world.
                    prism_geom::Surface::Cylinder(c) => {
                        let c = c.transformed(&t).unwrap_or(c);
                        j["cylinder"] = json!({
                            "origin": point(c.origin),
                            "axis": point(c.axis),
                            "radius": round(c.radius),
                            "outward": c.outward,
                        });
                    }
                    // Exact Curves 5b, as placed in the world.
                    other => match other.transformed(&t).unwrap_or(other) {
                        prism_geom::Surface::Cone(c) => {
                            j["cone"] = json!({
                                "apex": point(c.apex),
                                "axis": point(c.axis),
                                "half_angle_degrees": round(c.half_angle.to_degrees()),
                                "outward": c.outward,
                            });
                        }
                        prism_geom::Surface::Sphere(x) => {
                            j["sphere"] = json!({
                                "centre": point(x.centre),
                                "axis": point(x.axis),
                                "radius": round(x.radius),
                                "outward": x.outward,
                            });
                        }
                        prism_geom::Surface::Torus(x) => {
                            j["torus"] = json!({
                                "centre": point(x.centre),
                                "axis": point(x.axis),
                                "major_radius": round(x.major),
                                "minor_radius": round(x.minor),
                                "outward": x.outward,
                            });
                        }
                        prism_geom::Surface::Nurbs(x) => {
                            let s = &x.surface;
                            j["nurbs"] = json!({
                                "degree": s.degree(),
                                "control_points": s.count(),
                                "closed": s.periodic(),
                                "u": [x.u.0, x.u.1],
                                "v": [x.v.0, x.v.1],
                                "faces_along_its_normal": !x.flipped,
                                "net": s.points().iter().map(|p| point(*p)).collect::<Vec<_>>(),
                            });
                            // A face cut from its patch (Solids & CAD part
                            // 3): its loops in (u, v), outer first.
                            if m.is_trimmed(f) {
                                let loops: Vec<Vec<[f64; 2]>> = (0..f.loops().count())
                                    .map(|k| {
                                        m.patch_loop(f, k)
                                            .into_iter()
                                            .map(|x| [round(x.1.x), round(x.1.y)])
                                            .collect()
                                    })
                                    .collect();
                                j["nurbs"]["trims"] = json!(loops);
                            }
                        }
                        _ => {}
                    },
                }
                j
            })
            .collect();
        let edges: Vec<Value> = m
            .edges()
            .take(limit)
            .map(|(id, e)| {
                let (a, b) = (
                    t.transform_point3(m.vertex(e.a)),
                    t.transform_point3(m.vertex(e.b)),
                );
                // An arc as placed in the world (an even group scale keeps
                // it an arc).
                let c = e.curve.transformed(&t).unwrap_or(e.curve.clone());
                let mut j = json!({
                    "id": id.0,
                    "a": point(a),
                    "b": point(b),
                    "length": round(c.length(a, b)),
                });
                if let prism_geom::Curve::Arc {
                    centre,
                    axis,
                    radius,
                } = &c
                {
                    j["arc"] = json!({
                        "centre": point(*centre),
                        "axis": [round(axis.x), round(axis.y), round(axis.z)],
                        "radius": round(*radius),
                        "runs": "counter-clockwise about the axis from a to b",
                    });
                }
                if let prism_geom::Curve::Spline(s) = &c {
                    j["spline"] = json!({
                        "degree": s.curve.degree(),
                        "closed": s.curve.is_closed(),
                        "control_points": s.curve.cage().iter().map(|p| point(*p)).collect::<Vec<_>>(),
                        "knots": s.curve.knots(),
                        "weights": s.curve.weights(),
                        "from": s.t0,
                        "to": s.t1,
                    });
                }
                if let Some(cid) = e.curve_id {
                    j["curve"] = json!(cid.0);
                }
                // Exact Curves 4c: soft edges are not drawn; shading runs
                // across smooth ones.
                if e.soft {
                    j["soft"] = json!(true);
                }
                if e.smooth {
                    j["smooth"] = json!(true);
                }
                // Exact Curves 6a: a fine segment standing in for a curve
                // that is not a line or arc (DECISIONS #32).
                if e.approx {
                    j["approx"] = json!(true);
                }
                j
            })
            .collect();
        // Rounds (Fillet Joins): curved faces with a soft, smooth line
        // to a neighbour, as a fillet makes them.
        let ef = m.edge_faces();
        let rounds = m
            .faces()
            .filter(|(id, f)| {
                f.is_curved()
                    && f.edge_ids().any(|e| {
                        m.edge(e).is_some_and(|x| x.soft && x.smooth)
                            && ef.get(&e).is_some_and(|fs| fs.contains(id))
                    })
            })
            .count();
        json!({
            "faces_total": m.face_count(),
            "edges_total": m.edge_count(),
            "rounds": rounds,
            "faces": faces,
            "edges": edges,
            "note": "World coordinates in metres, for the open group's model (the whole model when no group is open). Areas are in square metres.",
        })
    }

    /// MCP `paint`: faces by id or the selection, with a material.
    fn paint(&mut self, args: &Value) -> Result<Value, String> {
        use prism_doc::FaceSide;
        use prism_tools::session::PaintWith;
        let s = &mut self.viewport.session;
        let sides: Vec<FaceSide> = match args.get("side").and_then(Value::as_str).unwrap_or("front")
        {
            "front" => vec![FaceSide::Front],
            "back" => vec![FaceSide::Back],
            "both" => vec![FaceSide::Front, FaceSide::Back],
            other => return Err(format!("side is front, back or both, not {other}.")),
        };
        let mut faces: Vec<prism_topo::FaceId> = args
            .get("faces")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_u64)
                    .map(|n| prism_topo::FaceId(n as u32))
                    .collect()
            })
            .unwrap_or_default();
        let mut groups = std::collections::BTreeSet::new();
        if args.get("selection").and_then(Value::as_bool) == Some(true) {
            faces.extend(s.selection().faces.iter().copied());
            groups = s.selected_groups().clone();
        }
        let with = if args.get("default").and_then(Value::as_bool) == Some(true) {
            PaintWith::Default
        } else if let Some(hex) = args.get("colour").and_then(Value::as_str) {
            let rgb = colour_of(hex)?;
            let name = args
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or(hex)
                .to_owned();
            PaintWith::New(prism_doc::Material::colour(&name, rgb))
        } else {
            PaintWith::Existing(material_in(s, args).ok_or(
                "Say what to paint with: material (an id or name from get_model), colour, or \
                 default.",
            )?)
        };
        let set = faces
            .iter()
            .flat_map(|f| sides.iter().map(move |sd| (*f, *sd)))
            .collect();
        let m = s.paint_with(set, groups, with)?;
        Ok(json!({
            "painted_with": m.map(|m| m.0),
            "material": s.material_name(m),
            "model": self.model()["materials"],
        }))
    }

    /// MCP `edit_material`: the settings given, in one undo step.
    fn edit_material(&mut self, args: &Value) -> Result<Value, String> {
        use prism_doc::material::srgb_to_linear;
        let s = &mut self.viewport.session;
        let id = material_in(s, args).ok_or("No such material (get_model lists them).")?;
        let (m, _) = s.material(id).ok_or("No such material.")?;
        let mut m = m.clone();
        if let Some(name) = args.get("name").and_then(Value::as_str) {
            m.name = name.trim().to_owned();
        }
        let light =
            |hex: &str| colour_of(hex).map(|c| c.map(|c| srgb_to_linear(f32::from(c) / 255.0)));
        let p = m.surface_mut();
        if let Some(hex) = args.get("colour").and_then(Value::as_str) {
            p.base[..3].copy_from_slice(&light(hex)?);
        }
        match args.get("glow_colour") {
            Some(Value::String(hex)) => p.emission = Some(light(hex)?),
            Some(Value::Null) => p.emission = None,
            _ => {}
        }
        for (key, to, lo, hi) in [
            ("opacity", &mut p.base[3], 0.0, 1.0),
            ("roughness", &mut p.roughness, 0.0, 1.0),
            ("metalness", &mut p.metalness, 0.0, 1.0),
            ("glass", &mut p.glass, 0.0, 1.0),
            ("ior", &mut p.ior, 1.0, 2.5),
            ("glow", &mut p.glow, 0.0, 100.0),
            ("coat", &mut p.coat, 0.0, 1.0),
            ("coat_roughness", &mut p.coat_roughness, 0.0, 1.0),
            ("bump", &mut p.bump, 0.0, 1.0),
            ("grain", &mut p.grain, 0.0, 1.0),
            ("film", &mut p.film, 0.0, 1.0),
            ("film_shift", &mut p.film_shift, 0.0, 1.0),
        ] {
            let Some(v) = args.get(key) else { continue };
            match v.as_f64() {
                Some(x) if (lo..=hi).contains(&x) => *to = x as f32,
                _ => return Err(format!("{key} is a number from {lo} to {hi}.")),
            }
        }
        s.edit_material(id, m);
        Ok(json!({"material": id.0, "model": self.model()["materials"]}))
    }

    /// Each step is done before the next and before the answer: previews
    /// and a Fillet's Enter are made at once, not beside the window.
    fn use_tool(&mut self, args: &Value) -> Result<Value, String> {
        let background = self.viewport.session.background_previews();
        self.viewport.session.set_background_previews(false);
        let r = self.use_tool_steps(args);
        self.viewport.session.set_background_previews(background);
        r
    }

    fn use_tool_steps(&mut self, args: &Value) -> Result<Value, String> {
        if let Some(tool) = args.get("tool").and_then(Value::as_str) {
            let is_tool = self
                .chrome
                .reg
                .get(tool)
                .is_some_and(|a| a.run == crate::actions::registry::Run::Tool);
            if !is_tool {
                return Err(format!(
                    "{tool} is not a tool. list_actions shows them (tool.…)."
                ));
            }
            self.run(Some(tool))?;
        }
        // Clicks are projected through the camera where it is going.
        self.viewport.session.settle_camera();
        let steps = args
            .get("steps")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let mut clicks = Vec::new();
        for (i, step) in steps.iter().enumerate() {
            let at = |key: &str| step.get(key).map(parse_point);
            if let Some(p) = at("double_click") {
                // Two clicks at the same moment: a double-click (the
                // Fillet tool rounds all of a face's edges).
                let p =
                    p.ok_or_else(|| format!("Step {}: a point is [x, y, z] in metres.", i + 1))?;
                let view = self.viewport.session.view();
                let s = view
                    .to_screen(p)
                    .map(|(s, _)| s)
                    .filter(|s| s.x >= 0.0 && s.y >= 0.0 && s.x <= view.w && s.y <= view.h)
                    .ok_or_else(|| {
                        format!(
                            "Step {}: the point {p} is outside the view, so nothing more was done.",
                            i + 1
                        )
                    })?;
                self.viewport.drive(Input::Move { x: s.x, y: s.y });
                for _ in 0..2 {
                    self.viewport.drive(Input::Press {
                        button: Button::Left,
                        x: s.x,
                        y: s.y,
                        shift: false,
                        ctrl: false,
                        alt: false,
                    });
                    self.viewport.drive(Input::Release {
                        button: Button::Left,
                    });
                }
                clicks.push(json!({"asked": point(p), "double": true}));
            } else if let Some(p) = at("click").or_else(|| at("move")) {
                let p =
                    p.ok_or_else(|| format!("Step {}: a point is [x, y, z] in metres.", i + 1))?;
                let view = self.viewport.session.view();
                let s = view
                    .to_screen(p)
                    .map(|(s, _)| s)
                    .filter(|s| s.x >= 0.0 && s.y >= 0.0 && s.x <= view.w && s.y <= view.h)
                    .ok_or_else(|| {
                        format!(
                            "Step {}: the point {p} is outside the view, so nothing more was done. Change the view first (run_action cam.extents, or a standard view such as cam.v.top).",
                            i + 1
                        )
                    })?;
                self.viewport.drive(Input::Move { x: s.x, y: s.y });
                if step.get("click").is_some() {
                    let landed = self.viewport.session.inference().map(
                        |f| json!({"point": point(f.point), "snapped_to": format!("{:?}", f.kind)}),
                    );
                    // Keys held for this click: "ctrl", "shift", "alt".
                    let held: Vec<&str> = step
                        .get("keys")
                        .and_then(Value::as_array)
                        .map(|a| a.iter().filter_map(Value::as_str).collect())
                        .unwrap_or_default();
                    let has = |k: &str| held.contains(&k);
                    self.viewport.drive(Input::Press {
                        button: Button::Left,
                        x: s.x,
                        y: s.y,
                        shift: has("shift"),
                        ctrl: has("ctrl"),
                        alt: has("alt"),
                    });
                    self.viewport.drive(Input::Release {
                        button: Button::Left,
                    });
                    clicks.push(json!({"asked": point(p), "landed": landed}));
                }
            } else if let Some(text) = step.get("type").and_then(Value::as_str) {
                self.viewport.drive(Input::Text {
                    text: text.to_owned(),
                });
                self.viewport.drive(Input::Key { key: Key::Enter });
            } else if let Some(k) = step.get("key").and_then(Value::as_str) {
                let key = match k {
                    "Enter" => Key::Enter,
                    "Escape" => Key::Escape,
                    "Backspace" => Key::Backspace,
                    _ => {
                        return Err(format!(
                            "Step {}: keys are Enter, Escape or Backspace.",
                            i + 1
                        ));
                    }
                };
                self.viewport.drive(Input::Key { key });
            } else if let Some(axis) = step.get("lock").and_then(Value::as_str) {
                let key = match axis {
                    "red" => Key::Right,
                    "green" => Key::Left,
                    "blue" => Key::Up,
                    _ => return Err(format!("Step {}: lock red, green or blue.", i + 1)),
                };
                self.viewport.drive(Input::Key { key });
            } else {
                return Err(format!(
                    "Step {}: use click, double_click, move, type, key or lock.",
                    i + 1
                ));
            }
        }
        self.viewport.session.mark_all_dirty();
        let s = &self.viewport.session;
        let (value, unit, _) = s.measurement();
        let m = s.work_model();
        Ok(json!({
            "tool": self.chrome.active_tool,
            "clicks": clicks,
            "hint": s.hint(),
            "measurement": format!("{value} {unit}").trim().to_owned(),
            "in_operation": s.in_operation(),
            "model": {"faces": m.face_count(), "edges": m.edge_count(), "points": m.vertex_count()},
            "selection": self.counts(),
            "can_undo": self.viewport.can_undo(),
        }))
    }

    fn run(&mut self, id: Option<&str>) -> Result<Value, String> {
        let id = id.ok_or("run_action needs an id (see list_actions).")?;
        let id = self
            .chrome
            .tool_id(id)
            .ok_or_else(|| format!("There is no action {id}. list_actions shows them."))?;
        if !self.chrome.enabled(id) {
            let name = self.chrome.reg.get(id).map_or(id, |a| a.name);
            let why = self
                .chrome
                .reg
                .why_disabled(id, &self.chrome.rules)
                .unwrap_or("it cannot run now");
            return Err(format!("{name} cannot run now: {why}."));
        }
        self.chrome.run(id, Source::Assistant);
        crate::app::dispatch(self.chrome, self.viewport, self.files, self.tab_actions);
        self.follow_tool();
        self.viewport.session.mark_all_dirty();
        self.chrome.rules = crate::app::rules(self.viewport, self.chrome.recent.len());
        Ok(json!({
            "ran": id,
            "status": self.chrome.status,
            "tool": self.chrome.active_tool,
            "selection": self.counts(),
            "can_undo": self.viewport.can_undo(),
            "can_redo": self.viewport.can_redo(),
        }))
    }
}

/// Play a recording in a session of its own.
fn replay(args: &Value) -> Result<Value, String> {
    let text = match (
        args.get("json").and_then(Value::as_str),
        args.get("path").and_then(Value::as_str),
    ) {
        (Some(j), _) => j.to_owned(),
        (None, Some(p)) => {
            #[cfg(not(target_arch = "wasm32"))]
            {
                std::fs::read_to_string(p).map_err(|e| format!("Could not read {p} ({e})."))?
            }
            #[cfg(target_arch = "wasm32")]
            {
                return Err(format!("Files cannot be read here ({p})."));
            }
        }
        (None, None) => return Err("Give a recording's path or its json.".into()),
    };
    let r: prism_tools::Recording = serde_json::from_str(&text)
        .map_err(|e| format!("That is not a recorded session ({e})."))?;
    let s = prism_tools::Session::replay(&r);
    let m = s.model();
    Ok(json!({
        "events": r.events.len(),
        "matches_recording": if r.result.is_empty() { Value::Null } else { json!(r.ends_with_document(s.document())) },
        "end": {"faces": m.face_count(), "edges": m.edge_count(), "points": m.vertex_count(), "tool": s.tool()},
    }))
}

/// `#rrggbb` as sRGB.
fn colour_of(hex: &str) -> Result<[u8; 3], String> {
    let h = hex.trim_start_matches('#');
    let byte = |i: usize| h.get(i..i + 2).and_then(|x| u8::from_str_radix(x, 16).ok());
    match (byte(0), byte(2), byte(4), h.len()) {
        (Some(r), Some(g), Some(b), 6) => Ok([r, g, b]),
        _ => Err(format!("colour is #rrggbb, not {hex}.")),
    }
}

/// A number between two others, if `args` has it.
fn number_in(args: &Value, key: &str, lo: f64, hi: f64) -> Result<Option<f64>, String> {
    match args.get(key) {
        None => Ok(None),
        Some(v) => v
            .as_f64()
            .filter(|x| (lo..=hi).contains(x))
            .map(Some)
            .ok_or_else(|| format!("{key} is {lo} to {hi}.")),
    }
}

/// A lamp with what `args` give changed.
fn change_light(mut l: prism_doc::Light, args: &Value) -> Result<prism_doc::Light, String> {
    use prism_doc::LightKind as K;
    for (key, to) in [("at", &mut l.at), ("target", &mut l.target)] {
        if let Some(v) = args.get(key) {
            *to = parse_point(v).ok_or_else(|| format!("{key} is [x, y, z]"))?;
        }
    }
    if let Some(name) = args.get("name").and_then(Value::as_str) {
        l.name = name.to_owned();
    }
    if let Some(c) = args.get("colour").and_then(Value::as_str) {
        l.color = colour_of(c)?.map(|c| prism_doc::material::srgb_to_linear(f32::from(c) / 255.0));
    }
    if let Some(x) = number_in(args, "brightness", 0.0, 100.0)? {
        l.brightness = x as f32;
    }
    if let Some(on) = args.get("on").and_then(Value::as_bool) {
        l.on = on;
    }
    let size = |key: &str| number_in(args, key, 1e-6, 1e6);
    match &mut l.kind {
        K::Point { radius } => *radius = number_in(args, "radius", 0.0, 1e6)?.unwrap_or(*radius),
        K::Spot {
            radius,
            angle,
            soft,
        } => {
            *radius = number_in(args, "radius", 0.0, 1e6)?.unwrap_or(*radius);
            *angle = number_in(args, "angle", 2.0, 170.0)?.map_or(*angle, f64::to_radians);
            *soft = number_in(args, "soft", 0.0, 1.0)?.unwrap_or(*soft);
        }
        K::Area { width, height } => {
            *width = size("width")?.unwrap_or(*width);
            *height = size("height")?.unwrap_or(*height);
        }
    }
    Ok(l)
}

/// A linear colour as `#rrggbb`.
fn hex_of(c: [f32; 3]) -> String {
    let [r, g, b] =
        c.map(|c| (prism_doc::material::linear_to_srgb(c.clamp(0.0, 1.0)) * 255.0).round() as u8);
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// The material `args` name, by id or name.
fn material_in(s: &prism_tools::Session, args: &Value) -> Option<prism_topo::MaterialId> {
    match args.get("material") {
        Some(Value::Number(n)) => n.as_u64().map(|n| prism_topo::MaterialId(n as u32)),
        Some(Value::String(name)) => s.material_named(name),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actions::Registry;
    use crate::actions::keymap::{Keymap, Platform, Preset};

    fn value(out: Result<Output, String>) -> Value {
        match out.expect("a result") {
            Output::Text(t) => serde_json::from_str(&t).expect("json"),
            Output::Image { .. } => panic!("text expected"),
        }
    }

    /// The chrome and a viewport on `doc`, 1000 by 700 points.
    fn parts(doc: prism_doc::Document) -> (Chrome, Viewport, Files) {
        let reg = Registry::new();
        let chrome = Chrome::with_keymap(
            Platform::Windows,
            Keymap::from_preset(Preset::SketchUp, &reg),
        );
        let mut viewport = Viewport::with_document(doc);
        viewport.drive(Input::Resize {
            w: 1000.0,
            h: 700.0,
        });
        let files = Files::new(&viewport.session, 1);
        (chrome, viewport, files)
    }

    /// Validate and Heal over MCP (brief 37): a box is valid; with its top
    /// gone it is not, and `heal` fills it in one undo step.
    #[test]
    fn export_step_gives_the_text_of_a_box() {
        let doc = prism_tools::scenes::cube();
        let (mut chrome, mut viewport, mut files) =
            parts(prism_doc::Document::with_model(doc.model().clone()));
        let (mut tabs, mut tool) = (Vec::new(), "tool.select");
        let mut h = AppHost {
            chrome: &mut chrome,
            viewport: &mut viewport,
            files: &mut files,
            tab_actions: &mut tabs,
            last_tool: &mut tool,
        };
        let r = value(h.call("export_step", &json!({"unit": "in"})));
        assert_eq!(r["solids"], 1, "{r}");
        assert_eq!(r["summary"], "1 solid");
        assert!(r["text"].as_str().unwrap().starts_with("ISO-10303-21;"));
        assert!(h.call("export_step", &json!({"unit": "ft"})).is_err());
        // Its own STEP back in: a second box, as a group, one undo step.
        let text = r["text"].as_str().unwrap().to_owned();
        let r = value(h.call("import_step", &json!({"text": text})));
        assert_eq!(r["solids"], 1, "{r}");
        assert!(h.call("import_step", &json!({"text": "not STEP"})).is_err());
        assert_eq!(viewport.session.document().assembly().placed().len(), 1);
        // One undo takes the import away.
        viewport.session.handle(&prism_tools::Event {
            t: 1.0,
            input: Input::Action {
                id: "edit.undo".into(),
            },
        });
        assert_eq!(viewport.session.document().assembly().placed().len(), 0);
    }

    #[test]
    fn the_inspector_reads_and_sets_a_groups_fields() {
        let (mut chrome, mut viewport, mut files) = parts(prism_tools::scenes::pocket());
        let (mut tabs, mut tool) = (Vec::new(), "tool.select");
        let mut h = AppHost {
            chrome: &mut chrome,
            viewport: &mut viewport,
            files: &mut files,
            tab_actions: &mut tabs,
            last_tool: &mut tool,
        };
        let field = |v: &Value, key: &str| {
            v["sections"]
                .as_array()
                .unwrap()
                .iter()
                .flat_map(|s| s["fields"].as_array().unwrap().clone())
                .find(|f| f["key"] == key)
                .unwrap_or_else(|| panic!("no field {key}"))
        };
        let none = value(h.call("get_inspector", &json!({})));
        assert_eq!(none["summary"], "Nothing selected");
        assert!(
            h.call("set_inspector", &json!({"key": "x", "value": "1"}))
                .is_err()
        );
        value(h.call("run_action", &json!({"id": "edit.selall"})));
        value(h.call("run_action", &json!({"id": "edit.group"})));
        let v = value(h.call("get_inspector", &json!({})));
        assert_eq!(v["summary"], "Group");
        assert_eq!(field(&v, "name")["kind"], "text");
        assert_eq!(field(&v, "tag")["options"], json!(["None"]));
        let moved = value(h.call("set_inspector", &json!({"key": "x", "value": "2*0.5m"})));
        assert_eq!(field(&moved, "x")["value"], "1.000 m");
        assert!(
            h.call("set_inspector", &json!({"key": "w", "value": "oops"}))
                .is_err()
        );
        value(h.call("run_action", &json!({"id": "edit.undo"})));
        let back = value(h.call("get_inspector", &json!({})));
        assert_ne!(field(&back, "x")["value"], "1.000 m");
    }

    #[test]
    fn text_is_added_as_a_named_group() {
        let (mut chrome, mut viewport, mut files) = parts(prism_doc::Document::new());
        let (mut tabs, mut tool) = (Vec::new(), "tool.select");
        let mut h = AppHost {
            chrome: &mut chrome,
            viewport: &mut viewport,
            files: &mut files,
            tab_actions: &mut tabs,
            last_tool: &mut tool,
        };
        let r = value(h.call(
            "add_text",
            &json!({"text": "Hi", "font": "Serif", "mode": "Solid", "depth": 0.1, "origin": [1, 2, 0]}),
        ));
        assert_eq!(r["missing"], 0);
        let asm = h.viewport.session.document().assembly();
        assert_eq!(asm.root().instances.len(), 1);
        let id = *asm.root().instances.keys().next().unwrap();
        assert_eq!(asm.name_of(id), Some("Text: Hi"));
        assert!(h.call("add_text", &json!({"text": ""})).is_err());
        assert!(
            h.call("add_text", &json!({"text": "x", "font": "Comic"}))
                .is_err()
        );
        assert!(
            h.call("add_text", &json!({"text": "x", "mode": "Wavy"}))
                .is_err()
        );
        assert!(
            h.call("add_text", &json!({"text": "x", "height": -1}))
                .is_err()
        );
        assert!(h.call("add_text", &json!({})).is_err());
    }

    #[test]
    fn dimensions_are_listed_and_added() {
        let (mut chrome, mut viewport, mut files) = parts(prism_tools::scenes::pocket());
        let (mut tabs, mut tool) = (Vec::new(), "tool.select");
        let mut h = AppHost {
            chrome: &mut chrome,
            viewport: &mut viewport,
            files: &mut files,
            tab_actions: &mut tabs,
            last_tool: &mut tool,
        };
        assert_eq!(value(h.call("list_dimensions", &json!({}))), json!([]));
        let r = value(h.call(
            "add_dimension",
            &json!({"a": [0, 0, 0], "b": [3, 4, 0], "offset": [0, 0, 1]}),
        ));
        assert_eq!(r["id"], 0);
        assert_eq!(r["dimensions"][0]["length"], 5.0);
        assert!(
            h.call(
                "add_dimension",
                &json!({"a": [1, 1, 1], "b": [1, 1, 1], "offset": [0, 0, 1]})
            )
            .is_err()
        );
        assert!(h.call("add_dimension", &json!({"a": [0, 0]})).is_err());
    }

    #[test]
    fn section_planes_are_listed_added_and_switched() {
        let (mut chrome, mut viewport, mut files) = parts(prism_tools::scenes::pocket());
        let (mut tabs, mut tool) = (Vec::new(), "tool.select");
        let mut h = AppHost {
            chrome: &mut chrome,
            viewport: &mut viewport,
            files: &mut files,
            tab_actions: &mut tabs,
            last_tool: &mut tool,
        };
        assert_eq!(value(h.call("list_sections", &json!({}))), json!([]));
        let r = value(h.call(
            "add_section",
            &json!({"origin": [0.0, 0.0, 1.0], "normal": [0.0, 0.0, 2.0]}),
        ));
        assert_eq!(r["id"], 0);
        assert_eq!(r["sections"][0]["normal"], json!([0.0, 0.0, 1.0]));
        assert_eq!(r["sections"][0]["active"], true);
        assert!(h.viewport.session.scene().cut.is_some(), "the view is cut");
        let r = value(h.call("set_section_active", &json!({"id": 0, "active": false})));
        assert_eq!(r[0]["active"], false);
        assert!(h.viewport.session.scene().cut.is_none());
        assert!(h.call("set_section_active", &json!({"id": 7})).is_err());
        assert!(
            h.call(
                "add_section",
                &json!({"origin": [0, 0, 0], "normal": [0, 0, 0]})
            )
            .is_err()
        );
        assert!(h.call("add_section", &json!({"origin": [0, 0]})).is_err());
    }

    #[test]
    fn lights_are_added_changed_and_reach_the_render() {
        let (mut chrome, mut viewport, mut files) = parts(prism_tools::scenes::pocket());
        let (mut tabs, mut tool) = (Vec::new(), "tool.select");
        let mut h = AppHost {
            chrome: &mut chrome,
            viewport: &mut viewport,
            files: &mut files,
            tab_actions: &mut tabs,
            last_tool: &mut tool,
        };
        let r = value(h.call(
            "add_light",
            &json!({"kind": "spot", "at": [0, 0, 3], "target": [0, 0, 1], "angle": 60, "soft": 0.5}),
        ));
        assert_eq!(r["id"], 0);
        assert_eq!(r["lights"][0]["name"], "Spot 1");
        let r = value(h.call(
            "edit_light",
            &json!({"id": 0, "brightness": 2, "colour": "#ff0000"}),
        ));
        assert_eq!(
            (&r[0]["brightness"], &r[0]["colour"]),
            (&json!(2.0), &json!("#ff0000"))
        );
        for bad in [
            json!({"id": 4}),
            json!({"id": 0, "angle": 500}),
            json!({"id": 0, "target": [0, 0, 3]}),
        ] {
            assert!(h.call("edit_light", &bad).is_err(), "{bad}");
        }
        let r = value(h.call(
            "set_environment",
            &json!({"sky": 0.2, "sun": 0, "turn": 90}),
        ));
        assert_eq!((&r["sun"], &r["turn"]), (&json!(0.0), &json!(90.0)));
        assert!(h.call("set_environment", &json!({"sky": -1})).is_err());
        assert!(
            h.call("set_environment", &json!({"sky_image": "/no/such.hdr"}))
                .is_err()
        );
        let r = value(h.call(
            "set_render",
            &json!({"samples": 64, "look": "film", "focus": [1, 2, 3], "blur": 0.1}),
        ));
        assert_eq!((&r["samples"], &r["look"]), (&json!(64), &json!("film")));
        for bad in [
            json!({"look": "odd"}),
            json!({"samples": 0}),
            json!({"focus": 1}),
        ] {
            assert!(h.call("set_render", &bad).is_err(), "{bad}");
        }
        assert_eq!(value(h.call("set_render", &json!({}))), r);
        let l = crate::render_live::lighting_of(&viewport.session);
        assert_eq!((l.sky, l.sun, l.lights.len()), (0.2, 0.0, 1));
        // Twice the sun, two metres away.
        assert_eq!(l.lights[0].power, [8.0, 0.0, 0.0]);
        let id = prism_doc::LightId(0);
        let s = &mut viewport.session;
        s.light_input(prism_tools::session::LightOp::Solo(id));
        assert_eq!(crate::render_live::lighting_of(s).sky, 0.0);
    }

    #[test]
    fn construction_planes_are_listed_added_and_switched() {
        let (mut chrome, mut viewport, mut files) = parts(prism_tools::scenes::pocket());
        let (mut tabs, mut tool) = (Vec::new(), "tool.select");
        let mut h = AppHost {
            chrome: &mut chrome,
            viewport: &mut viewport,
            files: &mut files,
            tab_actions: &mut tabs,
            last_tool: &mut tool,
        };
        assert_eq!(
            value(h.call("list_construction_planes", &json!({}))),
            json!([])
        );
        let r = value(h.call(
            "add_construction_plane",
            &json!({"origin": [0.0, 0.0, 1.0], "normal": [0.0, 0.0, 2.0]}),
        ));
        assert_eq!(r["id"], 0);
        assert_eq!(r["planes"][0]["normal"], json!([0.0, 0.0, 1.0]));
        assert_eq!(r["planes"][0]["active"], true);
        let r = value(h.call(
            "set_construction_plane_active",
            &json!({"id": 0, "active": false}),
        ));
        assert_eq!(r[0]["active"], false);
        assert!(
            h.call("set_construction_plane_active", &json!({"id": 7}))
                .is_err()
        );
        assert!(
            h.call(
                "add_construction_plane",
                &json!({"origin": [0, 0, 0], "normal": [0, 0, 0]})
            )
            .is_err()
        );
        assert!(
            h.call("add_construction_plane", &json!({"origin": [0, 0]}))
                .is_err()
        );
        // Through three points (a wall across x = 2).
        let r = value(h.call(
            "add_construction_plane",
            &json!({"points": [[2, 0, 0], [2, 1, 0], [2, 0, 1]]}),
        ));
        assert_eq!(r["planes"][1]["normal"], json!([1.0, 0.0, 0.0]), "{r}");
        assert!(
            h.call(
                "add_construction_plane",
                &json!({"points": [[0, 0, 0], [1, 0, 0], [2, 0, 0]]})
            )
            .is_err(),
            "three in a line"
        );
    }

    /// Two 1 m boxed groups, side by side, each its own group, and their
    /// instance ids.
    fn two_boxes() -> (prism_doc::Document, u32, u32) {
        let mut doc = prism_doc::Document::new();
        let mut ids = Vec::new();
        for at in [0.0, 2.0] {
            doc.run(prism_doc::Command::Rect {
                x0: at,
                y0: 0.0,
                x1: at + 1.0,
                y1: 1.0,
                z: 0.0,
            });
            let f = prism_ops::face_at(doc.model(), prism_math::DVec3::new(at + 0.5, 0.5, 0.0))
                .expect("base");
            doc.run(prism_doc::Command::PushPull {
                face: f,
                distance: 1.0,
                new_loop: false,
            });
            ids.push(doc.assembly().next_instance().0);
            let n = everything(doc.model());
            doc.run(prism_doc::Command::MakeGroup {
                selection: n,
                instances: std::collections::BTreeSet::new(),
            });
        }
        (doc, ids[0], ids[1])
    }

    fn everything(m: &prism_topo::Model) -> prism_ops::Selection {
        prism_ops::Selection {
            edges: m.edges().map(|(id, _)| id).collect(),
            faces: m.faces().map(|(id, _)| id).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn a_group_is_tapered_and_a_bad_bend_says_why() {
        let (doc, a, _) = two_boxes();
        let (mut chrome, mut viewport, mut files) = parts(doc);
        let (mut tabs, mut tool) = (Vec::new(), "tool.select");
        let mut h = AppHost {
            chrome: &mut chrome,
            viewport: &mut viewport,
            files: &mut files,
            tab_actions: &mut tabs,
            last_tool: &mut tool,
        };
        let r = h.call(
            "deform",
            &json!({"kind": "taper", "amount": 0.5, "instances": [a]}),
        );
        assert!(r.is_ok(), "{r:?}");
        let asm = h.viewport.session.document().assembly();
        let def = asm.root().instances[&prism_doc::InstanceId(a)].def;
        assert!(asm.def(def).unwrap().stack.is_some(), "a live feature");
        assert!(
            h.call("deform", &json!({"kind": "wobble", "amount": 1}))
                .is_err()
        );
        let r = h.call(
            "deform",
            &json!({"kind": "bend", "amount": 720, "instances": [a]}),
        );
        assert!(r.is_err(), "a fold is refused with the reason");
    }

    #[test]
    fn joints_are_listed_added_and_removed() {
        let (doc, a, b) = two_boxes();
        let (mut chrome, mut viewport, mut files) = parts(doc);
        let (mut tabs, mut tool) = (Vec::new(), "tool.select");
        let mut h = AppHost {
            chrome: &mut chrome,
            viewport: &mut viewport,
            files: &mut files,
            tab_actions: &mut tabs,
            last_tool: &mut tool,
        };
        assert_eq!(value(h.call("list_joints", &json!({}))), json!([]));
        let r = value(h.call(
            "add_joint",
            &json!({
                "kind": "hinge",
                "a": a,
                "b": b,
                "origin": [0.0, 0.0, 0.0],
                "dir": [0.0, 0.0, 1.0],
            }),
        ));
        assert_eq!(r["id"], 0);
        assert_eq!(r["joints"][0]["kind"], "hinge");
        assert_eq!(r["joints"][0]["dir"], json!([0.0, 0.0, 1.0]));
        assert_eq!(r["joints"][0]["min"], Value::Null);
        assert_eq!(r["joints"][0]["stopped"], false);

        assert!(
            h.call(
                "add_joint",
                &json!({"kind": "hinge", "a": a, "b": a, "origin": [0, 0, 0], "dir": [0, 0, 1]})
            )
            .is_err(),
            "the same part twice"
        );
        assert!(
            h.call(
                "add_joint",
                &json!({"kind": "slide", "a": a, "b": b, "origin": [0, 0, 0], "dir": [0, 0, 0]})
            )
            .is_err(),
            "an axis with no length"
        );
        assert!(h.call("remove_joint", &json!({"id": 7})).is_err());

        let r = value(h.call("remove_joint", &json!({"id": 0})));
        assert_eq!(r, json!([]));
        assert_eq!(value(h.call("list_joints", &json!({}))), json!([]));
    }

    /// DXF and SVG over MCP (brief 45): a box laid flat is one closed
    /// polyline; the square comes back in as a group, one undo step; the
    /// Section view needs a cutting plane and then draws the cut.
    #[test]
    fn export_and_import_dxf_and_svg_over_mcp() {
        let doc = prism_tools::scenes::cube();
        let (mut chrome, mut viewport, mut files) =
            parts(prism_doc::Document::with_model(doc.model().clone()));
        let (mut tabs, mut tool) = (Vec::new(), "tool.select");
        let mut h = AppHost {
            chrome: &mut chrome,
            viewport: &mut viewport,
            files: &mut files,
            tab_actions: &mut tabs,
            last_tool: &mut tool,
        };
        let r = value(h.call("export_dxf", &json!({})));
        assert_eq!(r["summary"], "1 path in 1 part", "{r}");
        let dxf = r["text"].as_str().unwrap().to_owned();
        assert!(dxf.contains("LWPOLYLINE"));
        let r = value(h.call("export_svg", &json!({"view": "front", "unit": "in"})));
        assert!(r["text"].as_str().unwrap().starts_with("<?xml"), "{r}");
        assert!(h.call("export_svg", &json!({"view": "below"})).is_err());
        // The square back in, as a group; one undo takes it away.
        let groups = |h: &AppHost| h.viewport.session.document().assembly().placed().len();
        let r = value(h.call("import_dxf", &json!({"text": dxf})));
        assert_eq!(r["summary"], "4 edges and 1 face", "{r}");
        assert_eq!(groups(&h), 1);
        value(h.call("run_action", &json!({"id": "edit.undo"})));
        assert_eq!(groups(&h), 0);
        assert!(h.call("import_svg", &json!({"text": "<svg"})).is_err());
        // The Section view needs a cutting plane; with one it is the cut.
        assert!(h.call("export_dxf", &json!({"view": "section"})).is_err());
        value(h.call(
            "add_section",
            &json!({"origin": [0.0, 0.0, 5.0], "normal": [0.0, 0.0, 1.0]}),
        ));
        // A plane that misses the box (it spans z 1 to 3) draws nothing.
        assert!(h.call("export_dxf", &json!({"view": "section"})).is_err());
        value(h.call(
            "add_section",
            &json!({"origin": [0.0, 0.0, 2.0], "normal": [0.0, 0.0, 1.0]}),
        ));
        let r = value(h.call("export_dxf", &json!({"view": "section"})));
        assert!(r["text"].as_str().unwrap().contains("LWPOLYLINE"), "{r}");
    }

    #[test]
    fn validate_solids_and_heal_a_box() {
        let doc = prism_tools::scenes::cube();
        let mut m = doc.model().clone();
        let top = m
            .faces()
            .find(|(_, f)| f.plane().is_some_and(|p| p.normal.z > 0.9))
            .map(|(id, _)| id)
            .unwrap();
        let (mut chrome, mut viewport, mut files) =
            parts(prism_doc::Document::with_model(m.clone()));
        let (mut tabs, mut tool) = (Vec::new(), "tool.select");
        let mut h = AppHost {
            chrome: &mut chrome,
            viewport: &mut viewport,
            files: &mut files,
            tab_actions: &mut tabs,
            last_tool: &mut tool,
        };
        let r = value(h.call("validate_solids", &json!({})));
        assert_eq!(r[0]["valid"], true, "{r}");
        assert_eq!(r[0]["volume"], "8.000 m³");
        assert_eq!(r[0]["faces"].as_array().unwrap().len(), 6);
        m.remove_face(top);
        let (mut chrome, mut viewport, mut files) = parts(prism_doc::Document::with_model(m));
        let mut h = AppHost {
            chrome: &mut chrome,
            viewport: &mut viewport,
            files: &mut files,
            tab_actions: &mut tabs,
            last_tool: &mut tool,
        };
        let r = value(h.call("validate_solids", &json!({})));
        assert_eq!(r[0]["valid"], false);
        assert_eq!(r[0]["reasons"], json!(["4 open edges (holes)"]));
        let r = value(h.call("heal", &json!({})));
        assert_eq!(r["healed"], "Filled 1 hole");
        assert_eq!(r["solids"][0]["valid"], true, "{r}");
        value(h.call("run_action", &json!({"id": "edit.undo"})));
        assert_eq!(
            value(h.call("validate_solids", &json!({})))[0]["valid"],
            false
        );
    }

    #[test]
    fn use_tool_draws_a_box_by_clicks_and_typing() {
        let (mut chrome, mut viewport, mut files) = parts(prism_doc::Document::new());
        let (mut tabs, mut tool) = (Vec::new(), "tool.select");
        let mut h = AppHost {
            chrome: &mut chrome,
            viewport: &mut viewport,
            files: &mut files,
            tab_actions: &mut tabs,
            last_tool: &mut tool,
        };
        let r = value(h.call(
            "use_tool",
            &json!({"tool": "tool.rect", "steps": [{"click": [0, 0, 0]}, {"click": [2, 1, 0]}]}),
        ));
        assert_eq!(r["model"]["faces"], 1, "{r}");
        assert_eq!(r["clicks"][1]["landed"]["point"], json!([2.0, 1.0, 0.0]));
        // Push it up by a typed height.
        let r = value(h.call(
            "use_tool",
            &json!({"tool": "tool.push", "steps": [{"click": [1, 0.5, 0]}, {"move": [1, 0.5, 0.3]}, {"type": "1.5"}]}),
        ));
        assert_eq!(r["model"]["faces"], 6, "{r}");
        let g = value(h.call("get_geometry", &json!({})));
        let top = g["faces"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["normal"] == json!([0.0, 0.0, 1.0]))
            .expect("a top face");
        assert_eq!(top["area"], 2.0);
        assert!(top["outer"].as_array().unwrap().iter().all(|p| p[2] == 1.5));
        assert_eq!(*h.last_tool, "tool.push");
        // A point behind the camera stops the steps.
        let e = h
            .call("use_tool", &json!({"steps": [{"click": [0, -1000, 0]}]}))
            .unwrap_err();
        assert!(e.contains("outside the view"), "{e}");
        assert!(h.call("use_tool", &json!({"tool": "edit.selall"})).is_err());
        // Undo takes the push back.
        value(h.call("run_action", &json!({"id": "edit.undo"})));
        assert_eq!(value(h.call("get_model", &json!({})))["model"]["faces"], 1);
    }

    #[test]
    fn use_tool_rounds_a_boxs_top_with_a_double_click() {
        let (mut chrome, mut viewport, mut files) = parts(prism_doc::Document::new());
        let (mut tabs, mut tool) = (Vec::new(), "tool.select");
        let mut h = AppHost {
            chrome: &mut chrome,
            viewport: &mut viewport,
            files: &mut files,
            tab_actions: &mut tabs,
            last_tool: &mut tool,
        };
        value(h.call(
            "use_tool",
            &json!({"tool": "tool.rect", "steps": [{"click": [0, 0, 0]}, {"click": [2, 2, 0]}]}),
        ));
        value(h.call(
            "use_tool",
            &json!({"tool": "tool.push", "steps": [{"click": [1, 1, 0]}, {"move": [1, 1, 0.3]}, {"type": "2"}]}),
        ));
        let r = value(h.call(
            "use_tool",
            &json!({"tool": "tool.fillet", "steps": [{"type": "0.2"}, {"double_click": [1, 1, 2]}, {"key": "Enter"}]}),
        ));
        assert_eq!(r["model"]["faces"], 10, "{r}");
        let g = value(h.call("get_geometry", &json!({})));
        assert_eq!(g["rounds"], 4, "the four top edges");
        assert!(
            g["edges"]
                .as_array()
                .unwrap()
                .iter()
                .all(|e| e.get("approx").is_none()),
            "the mitres are exact"
        );
    }

    #[test]
    fn use_tool_draws_circles_and_polygons() {
        let (mut chrome, mut viewport, mut files) = parts(prism_doc::Document::new());
        let (mut tabs, mut tool) = (Vec::new(), "tool.select");
        let mut h = AppHost {
            chrome: &mut chrome,
            viewport: &mut viewport,
            files: &mut files,
            tab_actions: &mut tabs,
            last_tool: &mut tool,
        };
        // Active since Exact Curves 6e.
        assert!(h.chrome.enabled("tool.circle"));
        assert!(h.chrome.enabled("tool.polygon"));
        let r = value(h.call(
            "use_tool",
            &json!({"tool": "tool.circle", "steps": [{"lock": "blue"}, {"click": [0, 0, 0]}, {"move": [0.5, 0, 0]}, {"type": "1"}]}),
        ));
        assert_eq!(r["model"]["faces"], 1, "{r}");
        let g = value(h.call("get_geometry", &json!({})));
        let edges = g["edges"].as_array().unwrap();
        assert_eq!(edges.len(), 2, "{g}");
        for e in edges {
            assert_eq!(e["arc"]["radius"], 1.0, "{e}");
            assert_eq!(e["arc"]["centre"], json!([0.0, 0.0, 0.0]));
            assert_eq!(e["curve"], edges[0]["curve"], "one curve");
        }
        let r = value(h.call(
            "use_tool",
            &json!({"tool": "tool.polygon", "steps": [{"type": "5s"}, {"lock": "blue"}, {"click": [4, 0, 0]}, {"click": [5, 0, 0]}]}),
        ));
        assert_eq!(r["model"]["faces"], 2, "{r}");
        let g = value(h.call("get_geometry", &json!({})));
        let sides: Vec<&Value> = g["edges"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e.get("arc").is_none())
            .collect();
        assert_eq!(sides.len(), 5);
        assert!(sides.iter().all(|e| e["curve"] == sides[0]["curve"]));
    }

    #[test]
    fn use_tool_draws_each_kind_of_arc() {
        let (mut chrome, mut viewport, mut files) = parts(prism_doc::Document::new());
        let (mut tabs, mut tool) = (Vec::new(), "tool.select");
        let mut h = AppHost {
            chrome: &mut chrome,
            viewport: &mut viewport,
            files: &mut files,
            tab_actions: &mut tabs,
            last_tool: &mut tool,
        };
        for id in ["arc.2", "arc.3", "arc.c", "arc.p", "tool.arc"] {
            assert!(h.chrome.enabled(id), "{id} active since Exact Curves 6e");
        }
        let steps = [
            (
                "arc.2",
                json!([{"lock": "blue"}, {"click": [0, 0, 0]}, {"click": [1, 0, 0]}, {"move": [0.5, 0.2, 0]}, {"type": "0.5"}]),
            ),
            (
                "arc.3",
                json!([{"lock": "blue"}, {"click": [0, 1, 0]}, {"click": [0.5, 1.5, 0]}, {"click": [1, 1, 0]}]),
            ),
            (
                "arc.c",
                json!([{"lock": "blue"}, {"click": [-1, 0, 0]}, {"move": [-0.5, 0, 0]}, {"type": "0.5"}, {"move": [-1, 0.5, 0]}, {"type": "90"}]),
            ),
            (
                "arc.p",
                json!([{"lock": "blue"}, {"click": [-1, 1, 0]}, {"click": [-0.5, 1, 0]}, {"move": [-0.65, 1.35, 0]}, {"click": [-1, 1.5, 0]}]),
            ),
        ];
        for (tool, s) in steps {
            value(h.call("use_tool", &json!({"tool": tool, "steps": s})));
        }
        let g = value(h.call("get_geometry", &json!({})));
        let arcs: Vec<&Value> = g["edges"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e.get("arc").is_some())
            .collect();
        let has = |c: [f64; 3]| {
            arcs.iter()
                .any(|e| e["arc"]["centre"] == json!(c) && e["arc"]["radius"] == json!(0.5))
        };
        assert_eq!(arcs.len(), 4, "{g}");
        assert!(has([0.5, 0.0, 0.0]), "the half circle: {g}");
        assert!(has([0.5, 1.0, 0.0]), "through three points: {g}");
        assert!(has([-1.0, 0.0, 0.0]), "by centre: {g}");
        assert!(has([-1.0, 1.0, 0.0]), "the pie: {g}");
        assert_eq!(g["faces_total"], 1, "the pie is a face");
    }

    /// Freeform NURBS part 1: the Curve tool by clicks, and the curve in
    /// `get_geometry`.
    #[test]
    fn use_tool_draws_a_nurbs_curve() {
        let (mut chrome, mut viewport, mut files) = parts(prism_doc::Document::new());
        let (mut tabs, mut tool) = (Vec::new(), "tool.select");
        let mut h = AppHost {
            chrome: &mut chrome,
            viewport: &mut viewport,
            files: &mut files,
            tab_actions: &mut tabs,
            last_tool: &mut tool,
        };
        assert!(h.chrome.enabled("tool.curve"));
        value(h.call(
            "use_tool",
            &json!({"tool": "tool.curve", "steps": [{"click": [0, 0, 0]}, {"click": [1, 2, 0]}, {"click": [3, 2, 0]}, {"click": [4, 0, 0]}, {"key": "Enter"}]}),
        ));
        let g = value(h.call("get_geometry", &json!({})));
        let edges = g["edges"].as_array().unwrap();
        assert_eq!(edges.len(), 1, "{g}");
        let s = &edges[0]["spline"];
        assert_eq!(s["degree"], 3, "{g}");
        assert_eq!(s["closed"], false);
        assert_eq!(s["control_points"].as_array().unwrap().len(), 4);
        assert_eq!(s["control_points"][1], json!([1.0, 2.0, 0.0]));
    }

    /// Exact Curves 5b: cones, spheres and tori are listed with their
    /// parameters.
    #[test]
    fn approximate_curves_show_in_geometry_and_health() {
        // An ellipse as fine segments (as a cut of two cylinders is kept;
        // an uneven scale of a circle now keeps it exact).
        let mut m = prism_topo::Model::new();
        let ring: Vec<_> = (0..48)
            .map(|k| {
                let t = std::f64::consts::TAU * k as f64 / 48.0;
                m.add_vertex(prism_math::DVec3::new(2.0 * t.cos(), t.sin(), 0.0))
            })
            .collect();
        m.add_approx_curve(&ring, true);
        let (mut chrome, mut viewport, mut files) = parts(prism_doc::Document::with_model(m));
        let (mut tabs, mut tool) = (Vec::new(), "tool.select");
        let mut h = AppHost {
            chrome: &mut chrome,
            viewport: &mut viewport,
            files: &mut files,
            tab_actions: &mut tabs,
            last_tool: &mut tool,
        };
        let g = value(h.call("get_geometry", &json!({})));
        let edges = g["edges"].as_array().unwrap();
        assert!(
            !edges.is_empty() && edges.iter().all(|e| e["approx"] == true),
            "{g}"
        );
        let r = value(h.call("get_health", &json!({})));
        let row = r
            .as_array()
            .unwrap()
            .iter()
            .find(|x| x["check"] == "approx")
            .cloned()
            .expect("the row");
        assert_eq!(row["count"], 1, "one curve: {row}");
    }

    #[test]
    fn get_geometry_lists_a_cut_freeform_faces_trims() {
        use prism_geom::{Curve, NurbsSurface, Patch, Spline, Surface};
        use prism_math::DVec3;
        use std::sync::Arc;
        // A flat bilinear patch over the unit square, cut to an L.
        let k = vec![0.0, 0.0, 1.0, 1.0];
        let pts = vec![
            DVec3::new(0.0, 0.0, 0.0),
            DVec3::new(0.0, 1.0, 0.0),
            DVec3::new(1.0, 0.0, 0.0),
            DVec3::new(1.0, 1.0, 0.0),
        ];
        let s = Arc::new(
            NurbsSurface::new(
                [1, 1],
                [k.clone(), k],
                [2, 2],
                pts,
                vec![1.0; 4],
                [false; 2],
            )
            .unwrap(),
        );
        let uv = [
            (0.0, 0.0),
            (1.0, 0.0),
            (1.0, 0.5),
            (0.5, 0.5),
            (0.5, 1.0),
            (0.0, 1.0),
        ];
        let mut m = prism_topo::Model::new();
        let vs: Vec<_> = uv
            .iter()
            .map(|(u, v)| m.add_vertex(s.eval(*u, *v)))
            .collect();
        let mut edges = Vec::new();
        for i in 0..uv.len() {
            let (a, b) = (uv[i], uv[(i + 1) % uv.len()]);
            let (d, at, t0, t1) = if a.1 == b.1 {
                (0, a.1, a.0, b.0)
            } else {
                (1, a.0, a.1, b.1)
            };
            let c = Curve::Spline(Spline {
                curve: Arc::new(s.iso(d, at).unwrap()),
                t0,
                t1,
            });
            edges.push(
                m.add_curve_edge(vs[i], vs[(i + 1) % uv.len()], c, None)
                    .unwrap(),
            );
        }
        let patch = Patch {
            surface: s.clone(),
            u: (0.0, 1.0),
            v: (0.0, 1.0),
            flipped: false,
        };
        m.add_face(prism_topo::Face::with_edges(
            vs,
            vec![],
            Surface::Nurbs(patch),
            vec![edges],
        ));
        let (mut chrome, mut viewport, mut files) = parts(prism_doc::Document::with_model(m));
        let (mut tabs, mut tool) = (Vec::new(), "tool.select");
        let mut h = AppHost {
            chrome: &mut chrome,
            viewport: &mut viewport,
            files: &mut files,
            tab_actions: &mut tabs,
            last_tool: &mut tool,
        };
        let g = value(h.call("get_geometry", &json!({})));
        let trims = &g["faces"][0]["nurbs"]["trims"];
        assert_eq!(trims.as_array().map(Vec::len), Some(1), "{g}");
        assert_eq!(trims[0][0], json!([0.0, 0.0]));
        assert!(trims[0].as_array().unwrap().contains(&json!([0.5, 0.5])));
    }

    #[test]
    fn get_geometry_lists_cones_spheres_and_tori() {
        let mut m = prism_tools::scenes::sphere(prism_math::DVec3::new(0.0, 0.0, 5.0), 2.0);
        m.append(&prism_tools::scenes::cone(1.0, 2.0));
        m.append(&prism_tools::scenes::torus(3.0, 0.5));
        let (mut chrome, mut viewport, mut files) = parts(prism_doc::Document::with_model(m));
        let (mut tabs, mut tool) = (Vec::new(), "tool.select");
        let mut h = AppHost {
            chrome: &mut chrome,
            viewport: &mut viewport,
            files: &mut files,
            tab_actions: &mut tabs,
            last_tool: &mut tool,
        };
        let g = value(h.call("get_geometry", &json!({})));
        let of = |kind: &str| -> Vec<Value> {
            g["faces"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(|f| f.get(kind).cloned())
                .collect()
        };
        let (spheres, cones, tori) = (of("sphere"), of("cone"), of("torus"));
        assert_eq!((spheres.len(), cones.len(), tori.len()), (2, 2, 4), "{g}");
        assert_eq!(spheres[0]["radius"], 2.0);
        assert_eq!(spheres[0]["centre"], json!([0.0, 0.0, 5.0]));
        assert_eq!(cones[0]["apex"], json!([0.0, 0.0, 2.0]));
        assert_eq!(cones[0]["axis"], json!([0.0, 0.0, -1.0]));
        assert_eq!(tori[0]["major_radius"], 3.0);
        assert_eq!(tori[0]["minor_radius"], 0.5);
        assert_eq!(tori[0]["outward"], true);
    }

    #[test]
    fn use_tool_pulls_a_disc_into_a_cylinder() {
        let (mut chrome, mut viewport, mut files) = parts(prism_doc::Document::new());
        let (mut tabs, mut tool) = (Vec::new(), "tool.select");
        let mut h = AppHost {
            chrome: &mut chrome,
            viewport: &mut viewport,
            files: &mut files,
            tab_actions: &mut tabs,
            last_tool: &mut tool,
        };
        let r = value(h.call(
            "use_tool",
            &json!({"tool": "tool.circle", "steps": [{"click": [0, 0, 0]}, {"click": [0.5, 0, 0]}]}),
        ));
        assert_eq!(r["model"]["faces"], 1, "{r}");
        let r = value(h.call(
            "use_tool",
            &json!({"tool": "tool.push", "steps": [{"click": [0.1, 0.1, 0]}, {"move": [0.1, 0.1, 0.3]}, {"type": "1.5"}]}),
        ));
        assert_eq!(r["model"]["faces"], 4, "{r}");
        let g = value(h.call("get_geometry", &json!({})));
        let sides: Vec<&Value> = g["faces"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|f| f["cylinder"].is_object())
            .collect();
        assert_eq!(sides.len(), 2, "{g}");
        for f in sides {
            assert_eq!(f["cylinder"]["radius"], 0.5);
            assert_eq!(f["cylinder"]["axis"], json!([0.0, 0.0, 1.0]));
            assert_eq!(f["cylinder"]["outward"], true);
        }
        // Its two seams are soft and smooth (Exact Curves 4c).
        let soft = |g: &Value| -> usize {
            g["edges"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|e| e["soft"] == true && e["smooth"] == true)
                .count()
        };
        assert_eq!(soft(&g), 2, "{g}");
        // Edit > Soften/Smooth reaches run_action: a top edge picked and
        // softened.
        value(h.call(
            "use_tool",
            &json!({"tool": "tool.select", "steps": [{"click": [0.5, 0, 1.5]}]}),
        ));
        let r = value(h.call("run_action", &json!({"id": "edit.soften"})));
        let g = value(h.call("get_geometry", &json!({})));
        assert_eq!(soft(&g), 4, "the top circle's two halves too: {r}");
        // Push/Pull on the side gives a new radius (Exact Curves 4d).
        let r = value(h.call(
            "use_tool",
            &json!({"tool": "tool.push", "steps": [{"click": [0.3, -0.4, 0.75]}, {"move": [0.45, -0.6, 0.75]}, {"type": "0.25"}]}),
        ));
        assert_eq!(r["model"]["faces"], 4, "{r}");
        let g = value(h.call("get_geometry", &json!({})));
        let radii: Vec<&Value> = g["faces"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|f| f["cylinder"].get("radius"))
            .collect();
        assert_eq!(radii, [&json!(0.75), &json!(0.75)], "{g}");
    }

    #[test]
    fn intersect_faces_cuts_a_cylinder() {
        let (mut chrome, mut viewport, mut files) = parts(prism_doc::Document::new());
        let (mut tabs, mut tool) = (Vec::new(), "tool.select");
        let mut h = AppHost {
            chrome: &mut chrome,
            viewport: &mut viewport,
            files: &mut files,
            tab_actions: &mut tabs,
            last_tool: &mut tool,
        };
        value(h.call(
            "use_tool",
            &json!({"tool": "tool.circle", "steps": [{"click": [0, 0, 0]}, {"click": [0.5, 0, 0]}]}),
        ));
        value(h.call(
            "use_tool",
            &json!({"tool": "tool.push", "steps": [{"click": [0.1, 0.1, 0]}, {"move": [0.1, 0.1, 0.3]}, {"type": "1.5"}]}),
        ));
        // An upright square through the cylinder, at y = 0.2: up, across
        // and down by typed lengths, then back to the start.
        value(h.call(
            "use_tool",
            &json!({"tool": "tool.line", "steps": [
                {"click": [-1, 0.2, 0]}, {"move": [-1, 0.2, 1]}, {"type": "2"},
                {"move": [0, 0.2, 2]}, {"type": "2"},
                {"move": [1, 0.2, 1]}, {"type": "2"},
                {"click": [-1, 0.2, 0]}
            ]}),
        ));
        let cylinders = |h: &mut AppHost| -> usize {
            let g = value(h.call("get_geometry", &json!({})));
            g["faces"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|f| f["cylinder"].is_object())
                .count()
        };
        assert_eq!(cylinders(&mut h), 2);
        value(h.call("run_action", &json!({"id": "isect.model"})));
        // Two lines down the side cut the half they cross in three
        // (Exact Curves 6b).
        assert_eq!(cylinders(&mut h), 4);
        // Nothing crosses any more and nothing is off its curve (the
        // square sticking through the solid leaves open and shared edges).
        let health = value(h.call("get_health", &json!({})));
        for row in health.as_array().unwrap() {
            if ["crossing", "arcs", "approx", "degenerate"]
                .contains(&row["check"].as_str().unwrap())
            {
                assert_eq!(row["count"], 0, "{health}");
            }
        }
    }

    #[test]
    fn a_line_drawn_down_a_cylinder_splits_it() {
        let (mut chrome, mut viewport, mut files) = parts(prism_doc::Document::new());
        let (mut tabs, mut tool) = (Vec::new(), "tool.select");
        let mut h = AppHost {
            chrome: &mut chrome,
            viewport: &mut viewport,
            files: &mut files,
            tab_actions: &mut tabs,
            last_tool: &mut tool,
        };
        value(h.call(
            "use_tool",
            &json!({"tool": "tool.circle", "steps": [{"click": [0, 0, 0]}, {"click": [0.5, 0, 0]}]}),
        ));
        value(h.call(
            "use_tool",
            &json!({"tool": "tool.push", "steps": [{"click": [0.1, 0.1, 0]}, {"move": [0.1, 0.1, 0.3]}, {"type": "1.5"}]}),
        ));
        // From the bottom circle to the top one, straight up the side
        // (Exact Curves 6b-2: it sticks to the cylinder and splits it).
        let (x, y) = (0.5 * 0.5f64, -0.5 * 0.75f64.sqrt());
        let r = value(h.call(
            "use_tool",
            &json!({"tool": "tool.line", "steps": [
                {"click": [x, y, 0]}, {"move": [x, y, 0.7]}, {"type": "1.5"}
            ]}),
        ));
        let g = value(h.call("get_geometry", &json!({})));
        let sides = g["faces"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|f| f["cylinder"].is_object())
            .count();
        assert_eq!(sides, 3, "{r}");
    }

    #[test]
    fn use_tool_fillets_a_box_edge() {
        let (mut chrome, mut viewport, mut files) = parts(prism_doc::Document::new());
        let (mut tabs, mut tool) = (Vec::new(), "tool.select");
        let mut h = AppHost {
            chrome: &mut chrome,
            viewport: &mut viewport,
            files: &mut files,
            tab_actions: &mut tabs,
            last_tool: &mut tool,
        };
        value(h.call(
            "use_tool",
            &json!({"tool": "tool.rect", "steps": [{"click": [0, 0, 0]}, {"click": [2, 2, 0]}]}),
        ));
        let r = value(h.call(
            "use_tool",
            &json!({"tool": "tool.push", "steps": [{"click": [1, 1, 0]}, {"move": [1, 1, 0.5]}, {"type": "2"}]}),
        ));
        assert_eq!(r["model"]["faces"], 6, "{r}");
        // Fillet (brief 26), active since Exact Curves 6e.
        let r = value(h.call(
            "use_tool",
            &json!({"tool": "tool.fillet", "steps": [{"click": [2, 0, 1]}, {"type": "0.25"}]}),
        ));
        assert_eq!(r["model"]["faces"], 7, "{r}");
        let g = value(h.call("get_geometry", &json!({})));
        let radii: Vec<&Value> = g["faces"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|f| f["cylinder"].get("radius"))
            .collect();
        assert_eq!(radii, [&json!(0.25)], "{g}");
    }

    /// Follow Me (brief 26, step 5c): select a line, then click the profile.
    #[test]
    fn use_tool_follows_a_path_with_a_profile() {
        let mut m = prism_topo::Model::new();
        let c = [(-0.5, 1.5), (0.5, 1.5), (0.5, 2.5), (-0.5, 2.5)]
            .map(|(y, z)| prism_math::DVec3::new(0.0, y, z));
        for i in 0..4 {
            prism_ops::add_segment(&mut m, c[i], c[(i + 1) % 4]);
        }
        prism_ops::add_segment(
            &mut m,
            prism_math::DVec3::ZERO,
            prism_math::DVec3::new(3.0, 0.0, 0.0),
        );
        let (mut chrome, mut viewport, mut files) = parts(prism_doc::Document::with_model(m));
        let (mut tabs, mut tool) = (Vec::new(), "tool.select");
        let mut h = AppHost {
            chrome: &mut chrome,
            viewport: &mut viewport,
            files: &mut files,
            tab_actions: &mut tabs,
            last_tool: &mut tool,
        };
        value(h.call("run_action", &json!({"id": "cam.extents"})));
        value(h.call(
            "use_tool",
            &json!({"tool": "tool.select", "steps": [{"click": [1.5, 0, 0]}]}),
        ));
        let r = value(h.call(
            "use_tool",
            &json!({"tool": "tool.followme", "steps": [{"click": [0, 0, 2]}]}),
        ));
        assert_eq!(r["model"]["faces"], 6, "a box along the line: {r}");
    }

    #[test]
    fn geometry_lists_a_cylinder_face() {
        let mut doc = prism_doc::Document::new();
        doc.run(prism_doc::Command::Import {
            model: prism_tools::scenes::cylinder(1.5, 2.0),
        });
        let (mut chrome, mut viewport, mut files) = parts(doc);
        let (mut tabs, mut tool) = (Vec::new(), "tool.select");
        let mut h = AppHost {
            chrome: &mut chrome,
            viewport: &mut viewport,
            files: &mut files,
            tab_actions: &mut tabs,
            last_tool: &mut tool,
        };
        let g = value(h.call("get_geometry", &json!({})));
        let faces = g["faces"].as_array().unwrap();
        let sides: Vec<&Value> = faces.iter().filter(|f| f["cylinder"].is_object()).collect();
        assert_eq!(sides.len(), 2, "{g}");
        for f in sides {
            let c = &f["cylinder"];
            assert_eq!(c["radius"], 1.5);
            assert_eq!(c["axis"], json!([0.0, 0.0, 1.0]));
            assert_eq!(c["outward"], true);
            assert!(f["normal"].is_null(), "no single normal");
        }
        assert_eq!(faces.iter().filter(|f| f["normal"].is_array()).count(), 2);
    }

    #[test]
    fn geometry_lists_faces_up_to_a_limit() {
        let (mut chrome, mut viewport, mut files) = parts(prism_tools::scenes::cube());
        let (mut tabs, mut tool) = (Vec::new(), "tool.select");
        let mut h = AppHost {
            chrome: &mut chrome,
            viewport: &mut viewport,
            files: &mut files,
            tab_actions: &mut tabs,
            last_tool: &mut tool,
        };
        let g = value(h.call("get_geometry", &json!({"limit": 2})));
        assert_eq!(g["faces_total"], 6);
        assert_eq!(g["faces"].as_array().unwrap().len(), 2);
        assert_eq!(g["edges"].as_array().unwrap().len(), 2);
        let all = value(h.call("get_geometry", &json!({})));
        for f in all["faces"].as_array().unwrap() {
            let n: f64 = f["normal"]
                .as_array()
                .unwrap()
                .iter()
                .map(|c| c.as_f64().unwrap().powi(2))
                .sum();
            assert!((n - 1.0).abs() < 1e-9, "unit normals");
        }
        assert_eq!(
            value(h.call("get_model", &json!({})))["units"]["shown_in"],
            "Metres"
        );
    }

    #[test]
    fn replay_says_whether_a_recording_matches() {
        let mut s = prism_tools::Session::new(prism_doc::Document::new());
        s.handle(&prism_tools::Event {
            t: 0.0,
            input: Input::Resize {
                w: 1000.0,
                h: 700.0,
            },
        });
        s.start_recording();
        for input in [
            Input::Tool {
                id: "tool.rect".into(),
            },
            Input::Move { x: 400.0, y: 400.0 },
            Input::Press {
                button: Button::Left,
                x: 400.0,
                y: 400.0,
                shift: false,
                ctrl: false,
                alt: false,
            },
            Input::Release {
                button: Button::Left,
            },
            Input::Move { x: 600.0, y: 450.0 },
            Input::Press {
                button: Button::Left,
                x: 600.0,
                y: 450.0,
                shift: false,
                ctrl: false,
                alt: false,
            },
            Input::Release {
                button: Button::Left,
            },
        ] {
            s.handle(&prism_tools::Event { t: 1.0, input });
        }
        let json = s.stop_recording().expect("recorded");
        let r = replay(&json!({"json": json})).expect("replays");
        assert_eq!(r["matches_recording"], true);
        assert_eq!(r["end"]["faces"], 1);
        let mut changed: Value = serde_json::from_str(&json).unwrap();
        changed["result"] = json!("{}");
        let r = replay(&json!({"json": changed.to_string()})).expect("replays");
        assert_eq!(r["matches_recording"], false);
        assert!(replay(&json!({"path": "/no/such/file.json"})).is_err());
        assert!(replay(&json!({})).is_err());
    }

    #[test]
    fn tools_read_the_model_and_run_actions_with_undo() {
        let reg = Registry::new();
        let mut chrome = Chrome::with_keymap(
            Platform::Windows,
            Keymap::from_preset(Preset::SketchUp, &reg),
        );
        // The start scene: a cube.
        let mut viewport = Viewport::new();
        let mut files = Files::new(&viewport.session, 1);
        let (mut tabs, mut tool) = (Vec::new(), "tool.select");
        let mut h = AppHost {
            chrome: &mut chrome,
            viewport: &mut viewport,
            files: &mut files,
            tab_actions: &mut tabs,
            last_tool: &mut tool,
        };
        let none = json!({});
        let m = value(h.call("get_model", &none));
        assert_eq!(m["model"]["faces"], 6);
        assert_eq!(m["can_redo"], false);
        // Greyed actions are refused with the reason.
        let e = h
            .call("run_action", &json!({"id": "edit.redo"}))
            .unwrap_err();
        assert!(e.contains("Nothing to redo"), "{e}");
        assert!(h.call("run_action", &json!({"id": "edit.nope"})).is_err());
        assert!(h.call("run_action", &none).is_err());
        // Select All, as the menu does.
        let r = value(h.call("run_action", &json!({"id": "edit.selall"})));
        assert_eq!(r["selection"]["faces"], 6);
        assert_eq!(value(h.call("get_selection", &none))["faces"], 6);
        // Make Group, then undo it through the same history.
        value(h.call("run_action", &json!({"id": "edit.group"})));
        let m = value(h.call("get_model", &none));
        assert_eq!(m["model"]["faces"], 0, "the cube went into the group");
        assert_eq!(m["groups_and_components"].as_array().unwrap().len(), 1);
        assert_eq!(m["can_undo"], true);
        value(h.call("run_action", &json!({"id": "edit.undo"})));
        assert_eq!(value(h.call("get_model", &none))["model"]["faces"], 6);
        // The action list, filtered.
        let a = value(h.call("list_actions", &json!({"query": "select all"})));
        let row = a
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == "edit.selall")
            .expect("listed");
        assert_eq!(row["can_run"], true);
        assert_eq!(row["key"], "Ctrl+A");
        // Model Health answers.
        assert!(value(h.call("get_health", &none)).as_array().is_some());
    }

    /// MCP lists a textured material's image size and real size (Basic
    /// Materials 2c); its colour is the image's average.
    #[test]
    fn get_model_shows_textures() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../docs/acceptance/files/textured.prism"
        );
        let c = prism_file::read(&std::fs::read(path).expect("golden")).expect("opens");
        let (mut chrome, mut viewport, mut files) =
            parts(prism_doc::Document::with_assembly(c.assembly));
        let (mut tabs, mut tool) = (Vec::new(), "tool.select");
        let mut h = AppHost {
            chrome: &mut chrome,
            viewport: &mut viewport,
            files: &mut files,
            tab_actions: &mut tabs,
            last_tool: &mut tool,
        };
        let m = value(h.call("get_model", &json!({})));
        let t = &m["materials"][0]["texture"];
        assert_eq!(t["width_m"], 0.4, "{m}");
        assert_eq!(t["height_m"], 0.2);
        assert!(t["pixels"][0].as_u64().is_some_and(|w| w > 0));
    }

    /// A PNG dropped on the window becomes a new textured material, picked
    /// for the Paint Bucket with the Materials window open (Basic Materials
    /// 2c); a file that is not really an image says so.
    #[test]
    fn a_dropped_image_becomes_a_textured_material() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../docs/acceptance/files/textured.prism"
        );
        let c = prism_file::read(&std::fs::read(path).expect("golden")).expect("opens");
        let png = c
            .assembly
            .images()
            .values()
            .next()
            .expect("an image")
            .clone();
        let (mut chrome, mut viewport, mut files) = parts(prism_tools::scenes::cube());
        let o = |name: &str, bytes: Vec<u8>| crate::doc_files::Opened {
            name: name.into(),
            path: None,
            bytes,
        };
        files.dropped(
            o("bricks.png", png.bytes.to_vec()),
            &mut viewport.session,
            &mut chrome,
        );
        let rows = viewport.session.material_rows();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].name, "bricks");
        assert!(rows[0].texture.is_some());
        assert_eq!(chrome.active_tool, prism_tools::session::PAINT);
        assert!(chrome.panels.materials, "the Materials window opens");
        files.dropped(
            o("fake.jpg", b"no".to_vec()),
            &mut viewport.session,
            &mut chrome,
        );
        assert_eq!(viewport.session.material_rows().len(), 1, "nothing added");
        assert!(
            chrome
                .note
                .as_ref()
                .is_some_and(|(t, _)| t.starts_with("fake.jpg: "))
        );
    }

    /// MCP `edit_material` (brief 69 part 2): the settings given, in one
    /// undo step; the Render View gets them all; a wrong one is refused.
    #[test]
    fn edit_material_changes_what_is_given() {
        let (mut chrome, mut viewport, mut files) = parts(prism_tools::scenes::cube());
        let (mut tabs, mut tool) = (Vec::new(), "tool.select");
        let mut h = AppHost {
            chrome: &mut chrome,
            viewport: &mut viewport,
            files: &mut files,
            tab_actions: &mut tabs,
            last_tool: &mut tool,
        };
        let face = value(h.call("get_geometry", &json!({})))["faces"][0]["id"].clone();
        h.call(
            "paint",
            &json!({"faces": [face], "colour": "#cc3322", "name": "Lamp"}),
        )
        .expect("painted");
        let r = value(h.call(
            "edit_material",
            &json!({"material": "Lamp", "glow": 12, "glow_colour": "#ffcc88", "glass": 0.5}),
        ));
        let m = &r["model"][0];
        assert_eq!(
            (&m["glow"], &m["glass"], &m["glow_colour"], &m["colour"]),
            (
                &json!(12.0),
                &json!(0.5),
                &json!("#ffcc88"),
                &json!("#cc3322")
            ),
            "{r}"
        );
        assert!(
            h.call("edit_material", &json!({"material": "Lamp", "ior": 9}))
                .is_err()
        );
        assert!(
            h.call("edit_material", &json!({"material": "none"}))
                .is_err()
        );
        let s = &mut viewport.session;
        let id = s.material_named("Lamp").expect("there");
        let look = crate::render_live::surface_of(s, id).expect("a surface");
        assert_eq!((look.glow, look.glass, look.ior), (12.0, 0.5, 1.5));
        s.handle(&prism_tools::Event {
            t: 0.0,
            input: prism_tools::Input::Action {
                id: "edit.undo".into(),
            },
        });
        assert_eq!(
            crate::render_live::surface_of(s, id).map(|l| l.glow),
            Some(0.0)
        );
    }

    /// MCP `paint` (Basic Materials 1c): a new colour on faces by id, one
    /// undo step; an existing material by name on the selection; the
    /// Paint Bucket through use_tool, with keys held.
    #[test]
    fn paint_colours_faces_and_the_bucket_takes_keys() {
        let (mut chrome, mut viewport, mut files) = parts(prism_tools::scenes::cube());
        let (mut tabs, mut tool) = (Vec::new(), "tool.select");
        let mut h = AppHost {
            chrome: &mut chrome,
            viewport: &mut viewport,
            files: &mut files,
            tab_actions: &mut tabs,
            last_tool: &mut tool,
        };
        let g = value(h.call("get_geometry", &json!({})));
        let faces = g["faces"].as_array().unwrap().clone();
        let top = faces
            .iter()
            .find(|f| f["normal"] == json!([0.0, 0.0, 1.0]))
            .expect("top")["id"]
            .clone();
        let r = value(h.call(
            "paint",
            &json!({"faces": [top], "colour": "#cc3322", "name": "Brick"}),
        ));
        assert_eq!(r["material"], "Brick", "{r}");
        let id = r["painted_with"].clone();
        let g = value(h.call("get_geometry", &json!({})));
        let painted: Vec<&Value> = g["faces"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|f| f["front_material"] == id)
            .collect();
        assert_eq!(painted.len(), 1);
        let m = value(h.call("get_model", &json!({})));
        assert_eq!(m["materials"][0]["name"], "Brick");
        assert_eq!(m["materials"][0]["colour"], "#cc3322");
        assert_eq!(m["materials"][0]["used"], true);
        assert_eq!(m["materials"][0]["texture"], Value::Null);
        // One step: Undo takes the paint and the new material away.
        value(h.call("run_action", &json!({"id": "edit.undo"})));
        assert!(
            value(h.call("get_model", &json!({})))["materials"]
                .as_array()
                .unwrap()
                .is_empty()
        );
        value(h.call("run_action", &json!({"id": "edit.redo"})));
        // By name, on the selection (every face), both sides.
        value(h.call("run_action", &json!({"id": "edit.selall"})));
        value(h.call(
            "paint",
            &json!({"selection": true, "material": "brick", "side": "both"}),
        ));
        let g = value(h.call("get_geometry", &json!({})));
        assert!(
            g["faces"]
                .as_array()
                .unwrap()
                .iter()
                .all(|f| f["front_material"] == id && f["back_material"] == id)
        );
        assert!(
            h.call("paint", &json!({"faces": [top], "material": "nothing"}))
                .is_err()
        );
        assert!(
            h.call("paint", &json!({"faces": [top], "colour": "red"}))
                .is_err()
        );
        // The bucket: Ctrl held fills every joined Default face.
        value(h.call(
            "paint",
            &json!({"selection": true, "default": true, "side": "both"}),
        ));
        value(h.call("run_action", &json!({"id": "edit.desel"})));
        value(h.call("run_action", &json!({"id": "cam.extents"})));
        let r = value(h.call(
            "use_tool",
            &json!({"tool": "tool.paint", "steps": [{"click": [0, 0, 2], "keys": ["ctrl"]}]}),
        ));
        assert!(r.get("clicks").is_some(), "{r}");
        let g = value(h.call("get_geometry", &json!({})));
        let filled = g["faces"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|f| !f["front_material"].is_null())
            .count();
        assert_eq!(filled, 6, "Ctrl filled every connected Default face");
    }
}
