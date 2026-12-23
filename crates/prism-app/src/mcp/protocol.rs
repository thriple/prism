//! The Model Context Protocol messages (brief 21), with no sockets: one
//! JSON-RPC message in, the HTTP status and body out. Both eras are spoken:
//! the `initialize` handshake (2025-03-26 to 2025-11-25) and the stateless
//! 2026-07-28 revision (version in each request's `_meta`).

use serde_json::{Value, json};

/// The stateless revision.
pub const MODERN: &str = "2026-07-28";
/// Versions that start with `initialize`, newest first.
pub const LEGACY: [&str; 3] = ["2025-11-25", "2025-06-18", "2025-03-26"];

const VERSION_KEY: &str = "io.modelcontextprotocol/protocolVersion";
const SERVER_INFO_KEY: &str = "io.modelcontextprotocol/serverInfo";

/// What a tool gives back.
#[derive(Clone, Debug, PartialEq)]
pub enum Output {
    Text(String),
    /// A PNG, and a line about it.
    Image {
        png: Vec<u8>,
        text: String,
    },
}

impl From<String> for Output {
    fn from(s: String) -> Self {
        Output::Text(s)
    }
}

/// What runs the tools (the app, or a fake in tests).
pub trait Host {
    /// Run tool `name`. `Err` is a tool error the assistant sees (not a
    /// protocol error).
    fn call(&mut self, name: &str, args: &Value) -> Result<Output, String>;
}

/// The HTTP answer: a status, and a JSON body unless there is none.
#[derive(Clone, Debug, PartialEq)]
pub struct Reply {
    pub status: u16,
    pub body: Option<Value>,
}

impl Reply {
    fn ok(id: &Value, result: Value) -> Reply {
        Reply {
            status: 200,
            body: Some(json!({"jsonrpc": "2.0", "id": id, "result": result})),
        }
    }

    fn error(status: u16, id: &Value, code: i64, message: &str, data: Option<Value>) -> Reply {
        let mut e = json!({"code": code, "message": message});
        if let Some(d) = data {
            e["data"] = d;
        }
        Reply {
            status,
            body: Some(json!({"jsonrpc": "2.0", "id": id, "error": e})),
        }
    }
}

fn server_info() -> Value {
    json!({"name": "Prism", "version": env!("CARGO_PKG_VERSION")})
}

const INSTRUCTIONS: &str = "Prism is a 3D modeler. get_model describes the open document; \
    list_actions shows what can run now; run_action runs one exactly as a menu click would, \
    and every change can be undone with run_action edit.undo.";

/// The tools, in a fixed order.
/// The options of `export_dxf` and `export_svg`.
fn drawing_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "view": {"type": "string", "enum": ["flat", "top", "front", "side", "section"], "description": "flat (default): each part's largest flat face, or each selected flat face, laid flat in a row; top, front or side: the edges seen straight on (hidden lines are not removed); section: where the cutting section plane meets the model (arcs and curves exact; needs a cutting plane)."},
            "unit": {"type": "string", "enum": ["mm", "cm", "m", "in"], "description": "The file's unit (default mm)."},
            "selection_only": {"type": "boolean", "description": "Only the selected faces, edges and groups (default false)."}
        },
    })
}

/// The options of `import_dxf` and `import_svg`.
fn drawing_in_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "text": {"type": "string", "description": "The file's text."},
            "unit": {"type": "string", "enum": ["mm", "cm", "m", "in"], "description": "The file's unit when it does not give one (default mm)."}
        },
        "required": ["text"],
    })
}

pub fn tools() -> Value {
    let none = json!({"type": "object", "properties": {}});
    json!([
        {
            "name": "get_model",
            "title": "Describe the model",
            "description": "The open document: units, the tool, counts of faces, edges and points, the open group, the groups and components (as the Outliner shows them), the view style, and whether Undo and Redo can run.",
            "inputSchema": none,
        },
        {
            "name": "get_selection",
            "title": "Describe the selection",
            "description": "What is selected, as Entity Info shows it: a group or component (name, kind, tag, hidden), or loose geometry (counts and face area).",
            "inputSchema": none,
        },
        {
            "name": "get_inspector",
            "title": "Read the Inspector",
            "description": "The Inspector's fields for the selection: a summary, the open groups, and sections of fields (key, label, kind, value, and `mixed` when the selected groups differ). Select a group or component first (Select tool or run_action).",
            "inputSchema": none,
        },
        {
            "name": "set_inspector",
            "title": "Change an Inspector field",
            "description": "Set field `key` (from get_inspector: name, tag, hidden, locked, x, y, z for the position of the selection's low corner, w, d, h for its size) to `value`. Lengths take units and simple expressions (`2*25.4mm`). Applies to every selected group; one undo step. A live feature's rows (select it, or the body that has it): `feature.N.size`, and for a live Shell of freeform faces `feature.N.rim.B` (`Square` or `Flush`: how the wall ends at its B-th open boundary) and `feature.N.rim.B.tilt` (degrees, on a straight flush boundary). A refusal says why and changes nothing.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "key": {"type": "string"},
                    "value": {"type": "string"},
                },
                "required": ["key", "value"],
            },
        },
        {
            "name": "get_health",
            "title": "Model Health",
            "description": "Model Health's checks on the open group's model: each check, how many problems, details, and whether a fix exists.",
            "inputSchema": none,
        },
        {
            "name": "validate_solids",
            "title": "Validate solids",
            "description": "Solid > Validate and Heal: each solid in the open group (its loose pieces of faces, then its groups and components), whether it is a valid solid (closed, facing out, nothing crossing, passed by the kernel's checker), its volume, and the reasons it is not.",
            "inputSchema": none,
        },
        {
            "name": "heal",
            "title": "Heal solids",
            "description": "Heal the open group's loose geometry (the selected faces' pieces, if faces are selected) in one undo step: weld near misses, merge repeated faces, put curves back, fill flat holes, orient faces, remove inside faces and stray edges. Returns what it did and the solids after.",
            "inputSchema": none,
        },
        {
            "name": "export_step",
            "title": "Export STEP",
            "description": "File > Export > STEP: the document's solids and sheets as STEP AP214 text, groups and components as named products, hidden ones left out. Returns the text, how many solids and sheets went, and why any were left out.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "unit": {"type": "string", "enum": ["mm", "cm", "m", "in"], "description": "The file's unit (default mm)."},
                    "selection_only": {"type": "boolean", "description": "Only the selected loose faces (default false)."}
                },
            },
        },
        {
            "name": "export_dxf",
            "title": "Export DXF",
            "description": "File > Export > DXF / SVG as DXF (AutoCAD 2000 text) for routers, lasers and CNC: lines, arcs, circles, ellipses and splines as themselves, a chain of lines and arcs as one polyline with bulges, each part a layer. Returns the text, how many paths and parts went, and why anything was left out.",
            "inputSchema": drawing_schema(),
        },
        {
            "name": "export_svg",
            "title": "Export SVG",
            "description": "File > Export > DXF / SVG as SVG, at its true size in mm, cm or inches: one path per chain, arcs as arcs, splines as quadratic or cubic curves, each part a group. Returns the text, how many paths and parts went, what was left out and what is only close.",
            "inputSchema": drawing_schema(),
        },
        {
            "name": "import_dxf",
            "title": "Import DXF",
            "description": "File > Import of DXF text: lines, arcs, circles, ellipses, polylines (with bulges), splines and blocks placed come in on the ground as a group, closed loops as faces, points as guide points, in one undo step. Text, dimensions and hatches are left out and counted.",
            "inputSchema": drawing_in_schema(),
        },
        {
            "name": "import_svg",
            "title": "Import SVG",
            "description": "File > Import of SVG text: paths, lines, polylines, polygons, rectangles, circles and ellipses, through their transforms, come in on the ground as a group at the page's true size, closed loops as faces, in one undo step. Text and images are left out and counted.",
            "inputSchema": drawing_in_schema(),
        },
        {
            "name": "import_step",
            "title": "Import STEP",
            "description": "File > Import of STEP AP214 or AP242 text: each part comes in as a group named after it, a part used more than once as a component, colours as materials, in one undo step. Returns what came in and what was refused, with why.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "text": {"type": "string", "description": "The STEP file's text."}
                },
                "required": ["text"],
            },
        },
        {
            "name": "list_actions",
            "title": "List actions",
            "description": "Prism's actions (the same ones as the menus, toolbars and keys): id, name, menu path, key, and whether it can run now (and why not). Filter with an optional query matched against id, name and menu path.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": {"type": "string", "description": "Words to match, such as \"group\" or \"view\"."}
                },
            },
        },
        {
            "name": "get_geometry",
            "title": "List faces and edges",
            "description": "The open group's faces (id, area in square metres, outer loop points, number of holes, and a flat face's unit normal or a curved face's `cylinder` (axis origin, unit axis, radius), `cone` (apex, unit axis into the cone, half angle in degrees), `sphere` (centre, the axis it was turned about, radius) or `torus` (centre, unit axis, major and minor radius), each with whether it faces outward) and edges (id, end points, length; an arc also gives its centre, axis and radius, and the edges of one circle, arc or polygon share a `curve` number; `soft` edges are not drawn and shading runs smoothly across `smooth` ones; `approx` edges are fine straight segments standing in for a curve that is not a line or arc), in world coordinates and metres. Up to `limit` of each (default 200); the totals are always given.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "limit": {"type": "integer", "minimum": 0, "description": "Most faces and most edges to list."}
                },
            },
        },
        {
            "name": "use_tool",
            "title": "Use a tool",
            "description": "Use Prism's tools as a person would. Optionally pick `tool` (an id such as tool.line, tool.rect, tool.pushpull, tool.move; see list_actions; tool.circle and tool.polygon take the centre, then the radius, sides typed as 8s; arc.2 takes start, end, then bulge, or a typed bulge or radius as 2r; arc.3 three points on it; arc.c and arc.p the centre, the start, then the end, or a typed radius and angle in degrees; tool.curve takes control points, then the key Enter, or a click on its start to close it), then run `steps` in order. A step is one of: {\"click\": [x, y, z]} (press and release at a model point, in metres; add \"keys\": [\"shift\"] to hold keys), {\"double_click\": [x, y, z]} (tool.fillet collects all of a face's edges this way; its clicks collect edges, and the key Enter, or a typed size, rounds them together), {\"move\": [x, y, z]} (hover there, for direction and inference), {\"type\": \"2.5\"} (type into the measurement box and press Enter; units such as 400mm work), {\"key\": \"Enter\"|\"Escape\"|\"Backspace\"}, {\"lock\": \"red\"|\"green\"|\"blue\"} (lock an axis). Points are projected through the current view, so they must be visible; inference snaps a click to nearby points, edges and faces, and each click reports where it landed. Exact sizes come from typed values. Every change is undoable (run_action edit.undo).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "tool": {"type": "string", "description": "A tool's action id, picked before the steps."},
                    "steps": {
                        "type": "array",
                        "items": {"type": "object"},
                        "description": "Clicks, moves, typed values, keys and axis locks, in order."
                    }
                },
            },
        },
        {
            "name": "add_text",
            "title": "Add text",
            "description": "Set `text` down as a new group named after it (one undo step), in one of the three bundled fonts: `font` Sans (the default), Serif or Mono. `height` is the capital letters' height in metres (default 0.2). `mode` is Face (flat faces, the default), Outline (edges only) or Solid (pulled out `depth` metres, default 0.05). It goes at `origin` [x, y, z] on a plane with `normal` [x, y, z] (default the ground, facing up), reading along the world x (or y on a plane square to x), upright. Returns the group's id and how many characters the font lacks (those draw nothing).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "text": {"type": "string"},
                    "font": {"type": "string", "enum": ["Sans", "Serif", "Mono"]},
                    "height": {"type": "number"},
                    "mode": {"type": "string", "enum": ["Face", "Outline", "Solid"]},
                    "depth": {"type": "number"},
                    "origin": {"type": "array", "items": {"type": "number"}},
                    "normal": {"type": "array", "items": {"type": "number"}},
                },
                "required": ["text"],
            },
        },
        {
            "name": "list_dimensions",
            "title": "List dimensions",
            "description": "The document's dimensions: id, the two points, the offset of the dimension line, and the measured length in metres. Dimensions label the drawing only; the model is not changed.",
            "inputSchema": none,
        },
        {
            "name": "add_dimension",
            "title": "Add a dimension",
            "description": "Add a linear dimension between points `a` and `b` ([x, y, z], metres), with its line `offset` ([x, y, z]) from the measured line. One undo step (run_action edit.undo). Returns its id.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "a": {"type": "array", "items": {"type": "number"}},
                    "b": {"type": "array", "items": {"type": "number"}},
                    "offset": {"type": "array", "items": {"type": "number"}},
                },
                "required": ["a", "b", "offset"],
            },
        },
        {
            "name": "list_sections",
            "title": "List section planes",
            "description": "The document's section planes: id, name, origin, normal (the side it points to is cut away) and whether it is the one that cuts. Sections cut the viewport only; the model is not changed.",
            "inputSchema": none,
        },
        {
            "name": "add_section",
            "title": "Add a section plane",
            "description": "Add a section plane through `origin` [x, y, z] (metres) whose `normal` [x, y, z] points to the side to cut away. It becomes the plane that cuts. One undo step (run_action edit.undo). Returns its id.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "origin": {"type": "array", "items": {"type": "number"}},
                    "normal": {"type": "array", "items": {"type": "number"}},
                },
                "required": ["origin", "normal"],
            },
        },
        {
            "name": "set_section_active",
            "title": "Turn a section plane's cutting on or off",
            "description": "Make plane `id` (from list_sections) the one that cuts (`active` true, the default), or stop it cutting. Only one cuts at a time.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": {"type": "integer"},
                    "active": {"type": "boolean"},
                },
                "required": ["id"],
            },
        },
        {
            "name": "list_construction_planes",
            "title": "List construction planes",
            "description": "The document's construction planes: id, name, origin, normal and whether it is the working plane the drawing tools use. They change no geometry.",
            "inputSchema": none,
        },
        {
            "name": "add_construction_plane",
            "title": "Add a construction plane",
            "description": "Add a construction plane through `origin` [x, y, z] (metres) square to `normal` [x, y, z], or through three `points` (the first is its origin). It becomes the working plane: the cursor lands on it and the drawing tools draw on it. One undo step (run_action edit.undo). Returns its id.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "origin": {"type": "array", "items": {"type": "number"}},
                    "normal": {"type": "array", "items": {"type": "number"}},
                    "points": {"type": "array", "items": {"type": "array", "items": {"type": "number"}}, "description": "Three points [x, y, z] the plane passes through, instead of origin and normal."},
                },
            },
        },
        {
            "name": "set_construction_plane_active",
            "title": "Use a construction plane, or stop",
            "description": "Make plane `id` (from list_construction_planes) the working plane (`active` true, the default), or stop using it. Only one is in use at a time.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": {"type": "integer"},
                    "active": {"type": "boolean"},
                },
                "required": ["id"],
            },
        },
        {
            "name": "list_lights",
            "title": "List lights",
            "description": "The lamps (id, name, kind, place, target, colour, brightness, sizes) and the environment (sky image, its turn in degrees, how bright the sky and sun are; 1 is an ordinary day). They show in the Render View only (run_action render.view, then screenshot with render true).",
            "inputSchema": none,
        },
        {
            "name": "add_light",
            "title": "Add a light",
            "description": "Add a lamp: a point, a spot or an area (a panel shining from one side). One undo step. Returns its id.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "kind": {"type": "string", "enum": ["point", "spot", "area"]},
                    "at": {"type": "array", "items": {"type": "number"}, "description": "Where the lamp is, [x, y, z] in metres."},
                    "target": {"type": "array", "items": {"type": "number"}, "description": "What it points at."},
                    "name": {"type": "string"},
                    "colour": {"type": "string", "description": "#rrggbb."},
                    "brightness": {"type": "number", "description": "0 to 100: 1 makes its target as bright as in the sun, however far away the lamp is."},
                    "on": {"type": "boolean"},
                    "radius": {"type": "number", "description": "A point's or spot's size in metres: bigger makes softer shadows."},
                    "angle": {"type": "number", "description": "A spot's cone from side to side, 2 to 170 degrees."},
                    "soft": {"type": "number", "description": "How much of a spot's cone its edge fades over, 0 to 1."},
                    "width": {"type": "number", "description": "An area lamp's size in metres."},
                    "height": {"type": "number"},
                },
                "required": ["kind", "at", "target"],
            },
        },
        {
            "name": "edit_light",
            "title": "Change or delete a light",
            "description": "Change settings of a lamp, in one undo step; what is not given stays.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": {"type": "integer", "description": "From list_lights."},
                    "delete": {"type": "boolean"},
                    "at": {"type": "array", "items": {"type": "number"}, "description": "Where the lamp is, [x, y, z] in metres."},
                    "target": {"type": "array", "items": {"type": "number"}, "description": "What it points at."},
                    "name": {"type": "string"},
                    "colour": {"type": "string", "description": "#rrggbb."},
                    "brightness": {"type": "number", "description": "0 to 100: 1 makes its target as bright as in the sun, however far away the lamp is."},
                    "on": {"type": "boolean"},
                    "radius": {"type": "number", "description": "A point's or spot's size in metres: bigger makes softer shadows."},
                    "angle": {"type": "number", "description": "A spot's cone from side to side, 2 to 170 degrees."},
                    "soft": {"type": "number", "description": "How much of a spot's cone its edge fades over, 0 to 1."},
                    "width": {"type": "number", "description": "An area lamp's size in metres."},
                    "height": {"type": "number"},
                },
                "required": ["id"],
            },
        },
        {
            "name": "set_environment",
            "title": "Set the light from outside",
            "description": "The Render View's sky and sun; what is not given stays. A sky image lights the scene and turns the drawn sun off (give sun to keep it).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "sky_image": {"type": ["string", "null"], "description": "A panorama's file on this computer (HDR, EXR, PNG or JPEG), or null for the drawn sky."},
                    "turn": {"type": "number", "description": "The image's turn in degrees, clockwise from above."},
                    "shown": {"type": "boolean", "description": "The image shows behind the model."},
                    "sky": {"type": "number", "description": "0 to 100; 1 is an ordinary day."},
                    "sun": {"type": "number", "description": "0 to 100; 1 is an ordinary day."},
                },
            },
        },
        {
            "name": "set_render",
            "title": "Render settings",
            "description": "How the Render View makes its picture; what is not given stays. Returns them all, so call it with nothing to read them. Take the picture with screenshot and render: true.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "samples": {"type": "integer", "description": "1 to 4000; more is cleaner and slower."},
                    "bounces": {"type": "integer", "description": "How often light bounces between faces, 1 to 32."},
                    "denoise": {"type": "number", "description": "How strongly grain is evened out, 0 to 1."},
                    "exposure": {"type": "number", "description": "In stops, -5 to 5: 1 more is twice as bright."},
                    "warmth": {"type": "number", "description": "-1 (cool) to 1 (warm)."},
                    "look": {"type": "string", "enum": ["neutral", "film", "plain"]},
                    "blur": {"type": "number", "description": "How far things far behind the focus are smeared, as a part of the picture's height, 0 to 0.25."},
                    "focus": {"type": ["array", "null"], "items": {"type": "number"}, "description": "The point that is sharp, [x, y, z] in metres; null for what the camera turns about."},
                    "clay": {"type": "boolean", "description": "Everything in plain grey."},
                    "size": {"type": "integer", "description": "Render Image (run_action render.final): pixels on its longer side, 16 to 16384."},
                    "final_samples": {"type": "integer", "description": "Render Image's own samples."},
                    "minutes": {"type": "number", "description": "Render Image is done after this long, or at its samples; 0 for no limit."},
                },
            },
        },
        {
            "name": "list_joints",
            "title": "List joints",
            "description": "The document's joints (hinge, slide, ball, fixed): id, kind, the two parts' instance ids (a, b), axis origin and dir ([x, y, z]; a ball's centre and its stem, a fixed joint's gizmo point), min and max (radians for a Hinge, metres for a Slide, max only for a Ball: its cone, radians; null where unset), and whether it is stopped (held at its current pose).",
            "inputSchema": none,
        },
        {
            "name": "add_joint",
            "title": "Add a joint",
            "description": "Add a joint between parts `a` and `b` (instance ids, from get_model or get_selection), about the line through `origin` [x, y, z] (metres) along `dir` [x, y, z]: a hinge turns about it, a slide moves along it, a ball turns about `origin` with `dir` its stem, a fixed joint locks the two together (`origin` is where its gizmo is drawn). No limit is set; a limit is dragged on the joint's own gizmo in the viewport, the same as a person would. Refused if a and b are the same part, either is outside the open group, or dir has no length. One undo step (run_action edit.undo). Returns its id.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "kind": {"type": "string", "enum": ["hinge", "slide", "ball", "fixed"]},
                    "a": {"type": "integer"},
                    "b": {"type": "integer"},
                    "origin": {"type": "array", "items": {"type": "number"}},
                    "dir": {"type": "array", "items": {"type": "number"}},
                },
                "required": ["kind", "a", "b", "origin", "dir"],
            },
        },
        {
            "name": "remove_joint",
            "title": "Remove a joint",
            "description": "Remove joint `id` (from list_joints). The two parts stay where they are; Rotate and Move go back to their usual plane-normal guess, unclamped.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": {"type": "integer"},
                },
                "required": ["id"],
            },
        },
        {
            "name": "deform",
            "title": "Bend, twist or taper",
            "description": "Bend, twist or taper groups about their own upright axis over their whole height, as a live feature (Shapes & Placement 7). `instances` (ids in the open group, from get_model) are used, else the selected groups. `amount` is degrees for a bend (towards red) or twist, a scale at the top for a taper (0.5 halves it). Accurate to tolerance: faces that stop being flat are refit as freeform within the model's tolerance. Refused with the reason when the shape cannot take it (it would fold, a curved cylinder face, a taper to zero). One undo step. Afterwards get_inspector lists it as a feature, and set_inspector changes its amount and span.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "kind": {"type": "string", "enum": ["bend", "twist", "taper"]},
                    "amount": {"type": "number"},
                    "instances": {"type": "array", "items": {"type": "integer"}},
                },
                "required": ["kind", "amount"],
            },
        },
        {
            "name": "paint",
            "title": "Paint faces or groups",
            "description": "Paint faces (by id, from get_geometry) or the selection with a material, in one undoable step. The material is an existing one by `material` (its id or name, from get_model), a new plain colour by `colour` (\"#rrggbb\", with an optional `name`), or `default` (back to Default). `side` is front (the outside, the default), back, or both. With `selection`, the selected faces and groups are painted (a group as a whole: its Default faces show the material). The Paint Bucket itself is tool.paint in use_tool, whose clicks take `keys` (ctrl fills connected, shift replaces everywhere, ctrl+shift in the open group, alt samples).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "faces": {"type": "array", "items": {"type": "integer"}, "description": "Face ids in the open group."},
                    "selection": {"type": "boolean", "description": "Paint the selected faces and groups."},
                    "side": {"type": "string", "enum": ["front", "back", "both"]},
                    "material": {"description": "An existing material's id or name."},
                    "colour": {"type": "string", "description": "A new plain colour, #rrggbb."},
                    "name": {"type": "string", "description": "The new colour's name."},
                    "default": {"type": "boolean", "description": "Back to Default."}
                },
            },
        },
        {
            "name": "edit_material",
            "title": "Change a material",
            "description": "Change settings of an existing material, in one undoable step; what is not given stays. Everything but colour and opacity shows in the Render View (run_action render.view, then screenshot with render true). Clear glass needs roughness 0. A closed shape made only of glass bends light; a single glass face is a thin pane.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "material": {"description": "The material's id or name (get_model lists them)."},
                    "name": {"type": "string", "description": "A new name."},
                    "colour": {"type": "string", "description": "#rrggbb."},
                    "opacity": {"type": "number", "description": "0 to 1."},
                    "roughness": {"type": "number", "description": "0 (a mirror) to 1 (matt)."},
                    "metalness": {"type": "number", "description": "0 to 1."},
                    "glass": {"type": "number", "description": "How much light goes through, 0 to 1."},
                    "ior": {"type": "number", "description": "How far it bends light, 1 to 2.5: water 1.33, glass 1.5."},
                    "glow": {"type": "number", "description": "The light it gives, 0 to 100: 1 is as bright as white in the sun."},
                    "glow_colour": {"type": ["string", "null"], "description": "#rrggbb, or null for its own colour or image."},
                    "coat": {"type": "number", "description": "A clear shiny layer on top, 0 to 1."},
                    "coat_roughness": {"type": "number", "description": "0 to 1."},
                    "bump": {"type": "number", "description": "Relief from its bump image, or its texture, 0 to 1."},
                    "grain": {"type": "number", "description": "Size of the grain in the surface, 0 (none), fine satin, to 1 (hammered); roughness makes it deeper."},
                    "film": {"type": "number", "description": "A thin iridescent film, 0 to 1."},
                    "film_shift": {"type": "number", "description": "Which colours the film gives, 0 to 1."}
                },
                "required": ["material"],
            },
        },
        {
            "name": "screenshot",
            "title": "Screenshot",
            "description": "A picture of the viewport as it is after the latest change (PNG, at most 1024 pixels wide). With render true: the path-traced picture in the Render View so far (open it first with run_action render.view, and give it a few seconds to sharpen).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "render": {"type": "boolean", "description": "The Render View's picture instead of the viewport's."}
                },
            },
        },
        {
            "name": "replay_session",
            "title": "Replay a recorded session",
            "description": "Play a session recorded with Help > Record Session, from a file path or its JSON text, in a separate session (the open document is not changed). Says whether the end matches what was recorded, and the end's counts.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "The recording's file on this computer."},
                    "json": {"type": "string", "description": "Or the recording's JSON text."}
                },
            },
        },
        {
            "name": "run_action",
            "title": "Run an action",
            "description": "Run one action by id (from list_actions), exactly as clicking it in a menu would. Tools such as tool.line are picked, not used. Changes go through the undo history: run_action edit.undo takes one back.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": {"type": "string", "description": "The action's id, such as edit.selall or view.xray."}
                },
                "required": ["id"],
            },
        },
    ])
}

/// Handle one message. `header` is the `MCP-Protocol-Version` header.
pub fn handle(msg: &Value, header: Option<&str>, host: &mut dyn Host) -> Reply {
    let null = Value::Null;
    let Some(method) = msg.get("method").and_then(Value::as_str) else {
        return Reply::error(400, &null, -32600, "Invalid request", None);
    };
    // A notification (no id): accepted, nothing to answer.
    let Some(id) = msg.get("id") else {
        return Reply {
            status: 202,
            body: None,
        };
    };
    let params = msg.get("params").cloned().unwrap_or(json!({}));
    let meta_version = params
        .get("_meta")
        .and_then(|m| m.get(VERSION_KEY))
        .and_then(Value::as_str);

    // The stateless revision names its version in every request.
    let modern = match meta_version {
        Some(v) => {
            if let Some(h) = header
                && h != v
            {
                return Reply::error(
                    400,
                    id,
                    -32020,
                    &format!(
                        "Header mismatch: MCP-Protocol-Version header value '{h}' does not match body value '{v}'"
                    ),
                    None,
                );
            }
            if v != MODERN {
                return Reply::error(
                    400,
                    id,
                    -32022,
                    "Unsupported protocol version",
                    Some(json!({"supported": [MODERN], "requested": v})),
                );
            }
            true
        }
        None => false,
    };
    let finish = |mut result: Value| {
        result["resultType"] = json!("complete");
        if modern {
            result["_meta"] = json!({ SERVER_INFO_KEY: server_info() });
        }
        Reply::ok(id, result)
    };

    match method {
        "initialize" => {
            let asked = params.get("protocolVersion").and_then(Value::as_str);
            let version = asked.filter(|v| LEGACY.contains(v)).unwrap_or(LEGACY[0]);
            finish(json!({
                "protocolVersion": version,
                "capabilities": {"tools": {}},
                "serverInfo": server_info(),
                "instructions": INSTRUCTIONS,
            }))
        }
        "server/discover" => finish(json!({
            "supportedVersions": [MODERN],
            "capabilities": {"tools": {}},
            "instructions": INSTRUCTIONS,
            "ttlMs": 3_600_000,
            "cacheScope": "private",
        })),
        "ping" => finish(json!({})),
        "tools/list" => finish(json!({
            "tools": tools(),
            "ttlMs": 3_600_000,
            "cacheScope": "private",
        })),
        "tools/call" => {
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let known = tools()
                .as_array()
                .is_some_and(|t| t.iter().any(|t| t["name"] == name));
            if !known {
                return Reply::error(200, id, -32602, &format!("Unknown tool: {name}"), None);
            }
            let args = params.get("arguments").cloned().unwrap_or(json!({}));
            let (content, is_error) = match host.call(name, &args) {
                Ok(Output::Text(t)) => (json!([{"type": "text", "text": t}]), false),
                Ok(Output::Image { png, text }) => (
                    json!([
                        {"type": "image", "data": super::image::base64(&png), "mimeType": "image/png"},
                        {"type": "text", "text": text},
                    ]),
                    false,
                ),
                Err(e) => (json!([{"type": "text", "text": e}]), true),
            };
            finish(json!({
                "content": content,
                "isError": is_error,
            }))
        }
        _ => Reply::error(
            if modern { 404 } else { 200 },
            id,
            -32601,
            &format!("Method not found: {method}"),
            None,
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake(Vec<String>);
    impl Host for Fake {
        fn call(&mut self, name: &str, args: &Value) -> Result<Output, String> {
            self.0.push(name.to_owned());
            if name == "screenshot" {
                return Ok(Output::Image {
                    png: b"foo".to_vec(),
                    text: "800 x 600".into(),
                });
            }
            match args.get("id").and_then(Value::as_str) {
                Some("bad") => Err("greyed".into()),
                _ => Ok(format!("ran {name}").into()),
            }
        }
    }

    fn req(method: &str, params: Value) -> Value {
        json!({"jsonrpc": "2.0", "id": 7, "method": method, "params": params})
    }

    fn modern(method: &str, mut params: Value) -> Value {
        params["_meta"] = json!({ VERSION_KEY: MODERN });
        req(method, params)
    }

    fn result(r: &Reply) -> &Value {
        &r.body.as_ref().expect("a body")["result"]
    }

    #[test]
    fn initialize_answers_with_a_version_it_knows() {
        let mut h = Fake(vec![]);
        let r = handle(
            &req("initialize", json!({"protocolVersion": "2025-06-18"})),
            None,
            &mut h,
        );
        assert_eq!(r.status, 200);
        assert_eq!(result(&r)["protocolVersion"], "2025-06-18");
        assert_eq!(result(&r)["serverInfo"]["name"], "Prism");
        assert!(result(&r)["capabilities"]["tools"].is_object());
        let r = handle(
            &req("initialize", json!({"protocolVersion": "1999-01-01"})),
            None,
            &mut h,
        );
        assert_eq!(result(&r)["protocolVersion"], LEGACY[0]);
    }

    #[test]
    fn notifications_get_202_and_no_body() {
        let r = handle(
            &json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
            None,
            &mut Fake(vec![]),
        );
        assert_eq!(
            r,
            Reply {
                status: 202,
                body: None
            }
        );
    }

    #[test]
    fn discover_and_list_in_the_new_revision() {
        let mut h = Fake(vec![]);
        let r = handle(&modern("server/discover", json!({})), Some(MODERN), &mut h);
        assert_eq!(result(&r)["supportedVersions"], json!([MODERN]));
        assert_eq!(result(&r)["resultType"], "complete");
        assert_eq!(result(&r)["_meta"][SERVER_INFO_KEY]["name"], "Prism");
        let r = handle(&modern("tools/list", json!({})), None, &mut h);
        let names: Vec<_> = result(&r)["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(
            names,
            [
                "get_model",
                "get_selection",
                "get_inspector",
                "set_inspector",
                "get_health",
                "validate_solids",
                "heal",
                "export_step",
                "export_dxf",
                "export_svg",
                "import_dxf",
                "import_svg",
                "import_step",
                "list_actions",
                "get_geometry",
                "use_tool",
                "add_text",
                "list_dimensions",
                "add_dimension",
                "list_sections",
                "add_section",
                "set_section_active",
                "list_construction_planes",
                "add_construction_plane",
                "set_construction_plane_active",
                "list_lights",
                "add_light",
                "edit_light",
                "set_environment",
                "set_render",
                "list_joints",
                "add_joint",
                "remove_joint",
                "deform",
                "paint",
                "edit_material",
                "screenshot",
                "replay_session",
                "run_action"
            ]
        );
        assert!(result(&r)["ttlMs"].is_number());
        assert_eq!(result(&r)["cacheScope"], "private");
    }

    #[test]
    fn tool_calls_reach_the_host_and_errors_are_tool_errors() {
        let mut h = Fake(vec![]);
        let call = |name: &str, id: &str| {
            req("tools/call", json!({"name": name, "arguments": {"id": id}}))
        };
        let r = handle(&call("run_action", "edit.selall"), None, &mut h);
        assert_eq!(result(&r)["content"][0]["text"], "ran run_action");
        assert_eq!(result(&r)["isError"], false);
        let r = handle(&call("run_action", "bad"), None, &mut h);
        assert_eq!(result(&r)["isError"], true);
        assert_eq!(result(&r)["content"][0]["text"], "greyed");
        // A picture comes back as image content.
        let r = handle(&call("screenshot", ""), None, &mut h);
        let c = &result(&r)["content"];
        assert_eq!(c[0]["type"], "image");
        assert_eq!(c[0]["mimeType"], "image/png");
        assert_eq!(c[0]["data"], "Zm9v");
        assert_eq!(c[1]["text"], "800 x 600");
        let r = handle(&call("no_such_tool", ""), None, &mut h);
        assert_eq!(r.body.unwrap()["error"]["code"], -32602);
        assert_eq!(h.0, ["run_action", "run_action", "screenshot"]);
    }

    #[test]
    fn unknown_methods_and_versions() {
        let mut h = Fake(vec![]);
        // Older clients: a JSON-RPC error in a 200.
        let r = handle(&req("resources/list", json!({})), None, &mut h);
        assert_eq!(
            (r.status, r.body.unwrap()["error"]["code"].clone()),
            (200, json!(-32601))
        );
        // The new revision: 404.
        let r = handle(&modern("resources/list", json!({})), None, &mut h);
        assert_eq!(r.status, 404);
        // A version we do not speak.
        let mut m = req("tools/list", json!({}));
        m["params"]["_meta"] = json!({ VERSION_KEY: "2099-01-01" });
        let r = handle(&m, None, &mut h);
        assert_eq!(r.status, 400);
        let e = &r.body.unwrap()["error"];
        assert_eq!(e["code"], -32022);
        assert_eq!(e["data"]["supported"], json!([MODERN]));
        // The header and the body disagree.
        let r = handle(&modern("tools/list", json!({})), Some("2025-11-25"), &mut h);
        assert_eq!(r.status, 400);
        assert_eq!(r.body.unwrap()["error"]["code"], -32020);
        // Not JSON-RPC at all.
        assert_eq!(handle(&json!({"x": 1}), None, &mut h).status, 400);
    }
}
