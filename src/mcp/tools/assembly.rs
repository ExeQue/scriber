//! MCP tools for the 3D assembly: parts made of 2D items, extruded and placed in space (see
//! `model/assembly.rs`), and a rendered picture of it.

use super::{Server, ToolResult, fail, ok};
use crate::export::render3d;
use crate::library;
use crate::model::assembly::{FaceOn, FaceRef, MateKind, V3, describe, outline_bbox};
use crate::model::{Document, State};
use base64::Engine;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{CallToolResult, ContentBlock};
use rmcp::schemars::{self, JsonSchema};
use rmcp::{tool, tool_router};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Debug, Deserialize, JsonSchema)]
pub struct AddPart {
    /// The 2D items the part is made of; empty = the selection. Cut lines give its outline and holes,
    /// engraved areas and scored lines show on its top face. The same items may make several parts (copies).
    #[serde(default)]
    pub items: Vec<u64>,
    #[serde(default)]
    pub name: String,
    /// Thickness in mm; missing = the document material's thickness (3 mm without a material).
    pub thickness: Option<f64>,
    /// Where the part's origin goes [x, y, z] mm; missing = on the floor beside the other parts.
    pub position: Option<V3>,
    /// Degrees about X, then Y, then Z [rx, ry, rz]; missing = lying flat.
    pub rotation: Option<V3>,
    /// [r, g, b]; missing = the material's colour.
    pub color: Option<[u8; 3]>,
    /// Mates never move a grounded part; missing = grounded when it is the first part.
    pub grounded: Option<bool>,
    /// How solid it looks in 3D, 0.05 to 1 (1 = solid, the default).
    pub opacity: Option<f64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct UpdatePart {
    pub id: u64,
    pub name: Option<String>,
    /// Replaces the items it is made of.
    pub items: Option<Vec<u64>>,
    /// mm; null = the document material's thickness.
    #[serde(default, deserialize_with = "present")]
    pub thickness: Option<Option<f64>>,
    pub position: Option<V3>,
    pub rotation: Option<V3>,
    /// [r, g, b]; [] = the material's colour.
    pub color: Option<Vec<u8>>,
    /// Mates never move a grounded part.
    pub grounded: Option<bool>,
    /// How solid it looks in 3D, 0.05 to 1 (1 = solid). See-through parts show what is behind
    /// them and cast no shadow: good for assembly instructions.
    pub opacity: Option<f64>,
}

/// A field that is there (even as null) is Some, so null can clear.
fn present<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Option<f64>>, D::Error> {
    Option::<f64>::deserialize(d).map(Some)
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct DeleteParts {
    pub ids: Vec<u64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct Export3dPng {
    /// Where to write the PNG. Without a path the image is returned so you can look at it.
    pub path: Option<String>,
    /// iso (default), front (from -Y), back, left (from -X), right, top or bottom.
    pub view: Option<String>,
    /// Instead of a named view: degrees around Z (0 = from the front, 90 = from the right) …
    pub yaw: Option<f64>,
    /// … and degrees above the floor (90 = from above).
    pub pitch: Option<f64>,
    /// Parallel projection, no perspective (good for checking that edges line up). Default false.
    #[serde(default)]
    pub ortho: bool,
    /// Pixels; default 1024 × 768.
    pub width: Option<usize>,
    pub height: Option<usize>,
    /// Part ids drawn highlighted.
    #[serde(default)]
    pub highlight: Vec<u64>,
    /// Write each part's id and name on it, so you can tell them apart. Default false.
    #[serde(default)]
    pub labels: bool,
    /// Exploded view: parts moved apart by this times their distance from the assembly's middle
    /// (0.5 is a good start; 0 = as assembled).
    #[serde(default)]
    pub explode: f64,
    /// Cut the assembly open to look inside: everything beyond the plane is left out.
    pub section: Option<Section>,
    /// Run check_assembly and show interference in red (the parts tinted, each overlap boxed).
    #[serde(default)]
    pub clashes: bool,
    /// A picture of the finished piece: sunlight with shadows on a floor, soft edges. Default false
    /// (the plain working view, better for checking edges).
    #[serde(default)]
    pub shaded: bool,
    /// Draw the floor (grid, or the shaded floor with shadows). Default true.
    pub floor: Option<bool>,
    /// Show the materials' textures (set with set_material_texture). Default true.
    pub textures: Option<bool>,
    /// Draw the parts' outline edges. Default true.
    pub edges: Option<bool>,
    /// Background colour [r, g, b], e.g. [255, 255, 255] for white; default light grey.
    pub background: Option<[u8; 3]>,
    /// Parts drawn see-through in this picture only (for assembly steps: the parts already in
    /// place faded, the new one solid). The document is not changed.
    #[serde(default)]
    pub ghost: Vec<u64>,
    /// How solid the ghosted parts are, 0.05 (barely there) to 1; default 0.25.
    pub ghost_opacity: Option<f64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct Export3dGif {
    /// Frames per second, 1 to 50. Exact only for 100 / n (50, 33.3, 25, 20, 16.7, …). Default: with
    /// seconds, the highest exact rate the length and size allow (within the 200 million pixel cap);
    /// else 25.
    pub fps: Option<f64>,
    /// Pictures in the animation, 2 to 720; default 72 (5° apart on a full turn).
    pub frames: Option<usize>,
    /// Or the length in seconds: frames = seconds × fps.
    pub seconds: Option<f64>,
    /// How far the view turns over the animation, degrees; default 360. Negative turns the other
    /// way; 0 stands still (with explode_cycle: parts going apart and back).
    pub degrees: Option<f64>,
    /// Explode out to this (0.5 is a good start) and back in once per loop; default 0 (none).
    #[serde(default)]
    pub explode_cycle: f64,
    /// Play once instead of looping forever. Default false.
    #[serde(default)]
    pub once: bool,
    /// The first frame, as in export_3d_png; path is required (a .gif file).
    #[serde(flatten)]
    pub shot: Export3dPng,
}

/// The picture export_3d_png's arguments ask for (`size` when they give none).
fn shot(p: &Export3dPng, size: [usize; 2]) -> Result<render3d::Shot, String> {
    let (yaw, pitch) = view_angles(p.view.as_deref(), p.yaw, p.pitch)?;
    let section = match &p.section {
        Some(sec) => Some((axis_index(&sec.axis)?, sec.at, sec.keep_above)),
        None => None,
    };
    if !p.explode.is_finite() || !(0.0..=10.0).contains(&p.explode) {
        return Err("explode is 0 to 10".into());
    }
    Ok(render3d::Shot {
        yaw,
        pitch,
        ortho: p.ortho,
        size: [p.width.unwrap_or(size[0]), p.height.unwrap_or(size[1])],
        highlight: p.highlight.clone(),
        labels: p.labels,
        explode: p.explode,
        section,
        clashes: p.clashes,
        shaded: p.shaded,
        floor: p.floor.unwrap_or(true),
        textures: p.textures.unwrap_or(true),
        edges: p.edges.unwrap_or(true),
        background: p.background,
        ghost: p.ghost.clone(),
        ghost_opacity: p.ghost_opacity.unwrap_or(0.25),
    })
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct Section {
    /// x, y or z: the plane is square to this axis.
    pub axis: String,
    /// Where the plane is along the axis, mm.
    pub at: f64,
    /// Keep the side above the plane (larger coordinates) instead of below. Default false.
    #[serde(default)]
    pub keep_above: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct PartFaces {
    /// Part ids; empty = every part.
    #[serde(default)]
    pub parts: Vec<u64>,
    /// Only these kinds of face: top, bottom, side, circle; empty = all.
    #[serde(default)]
    pub kinds: Vec<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct AddMate {
    /// mate: the faces touch facing each other; flush: they lie in one plane facing the same way;
    /// angle: their normals are `angle` degrees apart; insert: two circles share an axis and their
    /// faces meet (a peg in a hole).
    pub kind: MateKind,
    /// The face that stays (its part does not move for this mate).
    pub a: FaceOn,
    /// The face whose part is moved to meet it.
    pub b: FaceOn,
    /// mate, flush, insert: mm between the faces along a's normal (a gap; negative goes into it). Default 0.
    #[serde(default)]
    pub offset: f64,
    /// angle: degrees between the normals.
    #[serde(default)]
    pub angle: f64,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct UpdateMate {
    pub id: u64,
    pub offset: Option<f64>,
    pub angle: Option<f64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct DeleteMates {
    pub ids: Vec<u64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct MeasureFaces {
    pub a: FaceOn,
    pub b: FaceOn,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ExportStl {
    /// Where to write the .stl file (absolute path).
    pub path: String,
    /// Only these parts; empty = all.
    #[serde(default)]
    pub parts: Vec<u64>,
}

fn r3(v: V3) -> V3 {
    v.map(round)
}

/// The faces of the parts as the tools report them, in the world.
fn faces_json(s: &State, parts: &[u64], kinds: &[String]) -> Value {
    let lib = library::get().clone();
    let list: Vec<Value> = s
        .parts
        .iter()
        .filter(|p| parts.is_empty() || parts.contains(&p.id))
        .map(|p| {
            let faces: Vec<Value> = s
                .part_faces(p, &lib)
                .into_iter()
                .map(|f| f.placed(p))
                .filter(|f| kinds.is_empty() || kinds.iter().any(|k| *k == kind_name(&f.face)))
                .map(|f| {
                    let mut v = serde_json::to_value(&f).unwrap();
                    v["point"] = json!(r3(f.point));
                    v["normal"] = json!(r3(f.normal));
                    v
                })
                .collect();
            json!({"part": p.id, "name": p.name, "faces": faces})
        })
        .collect();
    json!(list)
}

fn kind_name(f: &FaceRef) -> &'static str {
    match f {
        FaceRef::Top => "top",
        FaceRef::Bottom => "bottom",
        FaceRef::Side { .. } => "side",
        FaceRef::Circle { .. } => "circle",
    }
}

/// The mates with how far each is from holding.
fn mates_json(s: &State) -> Value {
    let lib = library::get().clone();
    let errors = s.mate_errors(&lib);
    json!(
        s.mates
            .iter()
            .map(|m| {
                let mut v = serde_json::to_value(m).unwrap();
                match errors.iter().find(|e| e.0 == m.id).map(|e| &e.1) {
                    Some(Ok(e)) => {
                        v["holds"] = json!(*e < 1e-3);
                        v["error"] = json!(round(*e));
                    }
                    Some(Err(e)) => {
                        v["holds"] = json!(false);
                        v["problem"] = json!(e);
                    }
                    None => {}
                }
                v
            })
            .collect::<Vec<_>>()
    )
}

/// Solve the mates after a change; the mates that do not hold, for the reply (null when all do).
fn settle_mates(d: &mut Document) -> Value {
    let lib = library::get().clone();
    match d.s.solve_mates(&lib) {
        Ok(_) => Value::Null,
        Err(b) => json!(describe(&b)),
    }
}

fn axis_index(a: &str) -> Result<usize, String> {
    match a {
        "x" | "X" => Ok(0),
        "y" | "Y" => Ok(1),
        "z" | "Z" => Ok(2),
        _ => Err(format!("axis is x, y or z, not {a}")),
    }
}

/// A part as the tools report it: its own fields, the thickness used, its size flat (w, h, t)
/// and the box it takes up in the world.
fn part_json(s: &State, id: u64) -> Value {
    let lib = library::get();
    let Some(p) = s.part(id) else {
        return Value::Null;
    };
    let mut v = serde_json::to_value(p).unwrap();
    let t = s.part_thickness(p, &lib);
    v["thickness"] = json!(t);
    v["thickness_from_material"] = json!(p.thickness.is_none());
    if let Some([_, _, w, h]) = outline_bbox(s, p) {
        v["size"] = json!([round(w), round(h), round(t)]);
    }
    if let Some([lo, hi]) = s.part_bounds(p, &lib) {
        v["bounds"] = json!({"min": lo.map(round), "max": hi.map(round)});
    }
    v
}

fn round(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0 + 0.0
}

fn parts(d: &Document) -> Value {
    json!(
        d.s.parts
            .iter()
            .map(|p| part_json(&d.s, p.id))
            .collect::<Vec<_>>()
    )
}

fn check_v3(name: &str, v: Option<V3>) -> Result<(), String> {
    match v {
        Some(v) if v.iter().any(|x| !x.is_finite()) => {
            Err(format!("{name} must be three finite numbers"))
        }
        _ => Ok(()),
    }
}

fn check_thickness(t: Option<f64>) -> Result<(), String> {
    match t {
        Some(t) if !(t > 0.0 && t <= 1000.0) => {
            Err("thickness must be more than 0 mm (and at most 1000)".into())
        }
        _ => Ok(()),
    }
}

/// The yaw and pitch of a named view, or those given.
pub(super) fn view_angles(
    view: Option<&str>,
    yaw: Option<f64>,
    pitch: Option<f64>,
) -> Result<(f64, f64), String> {
    let name = view.unwrap_or("iso");
    let (_, y, p) = render3d::VIEWS
        .iter()
        .find(|(n, ..)| *n == name)
        .ok_or_else(|| {
            format!(
                "unknown view {name}; use one of: {}",
                render3d::VIEWS.map(|v| v.0).join(", ")
            )
        })?;
    Ok((yaw.unwrap_or(*y), pitch.unwrap_or(*p)))
}

#[tool_router(router = assembly_router, vis = "pub(super)")]
impl Server {
    #[tool(
        description = "List the parts of the 3D assembly. A part is 2D items (its cut outline with holes; engraving and scored lines on its top face) extruded to the material's thickness and placed in 3D. Each: id, name, items, thickness (mm, and whether it comes from the material), color, position [x, y, z] and rotation [rx, ry, rz], size [w, h, thickness] as it lies flat, and bounds (min and max corner in the world). World Z points up; the floor is z = 0."
    )]
    fn list_parts(&self) -> ToolResult {
        ok(json!({"parts": parts(&self.doc.lock())}))
    }

    #[tool(
        description = "Add a part to the 3D assembly from 2D items (empty = the selection): their cut outline, with holes, becomes a solid of the material's thickness (or thickness mm). In its own frame the part lies flat as it looks on the canvas from above: x right, y up the screen, origin at the bottom-left corner of the outline's bounding box, from z = 0 to z = thickness (the top face is the lasered side). It is turned by rotation (degrees about X, then Y, then Z; right-handed, counter-clockwise looking down the axis toward the origin) around that origin, then moved to position. Example: rotation [90, 0, 0] stands a panel up facing the front (-Y), its thickness going toward -Y. Without position it is put on the floor beside the other parts. The same items can make several parts (two equal box sides). One undo step. Returns the part."
    )]
    fn add_part(&self, Parameters(p): Parameters<AddPart>) -> ToolResult {
        if let Err(e) = check_v3("position", p.position)
            .and(check_v3("rotation", p.rotation))
            .and(check_thickness(p.thickness))
        {
            return fail(e);
        }
        self.with(|d| {
            let items = if p.items.is_empty() {
                d.selection.clone()
            } else {
                p.items.clone()
            };
            if items.is_empty() {
                return fail("no items given and nothing is selected");
            }
            let before = d.s.clone();
            let lib = library::get().clone();
            let name = if p.name.is_empty() {
                d.item(items[0]).map(|i| i.name.clone()).unwrap_or_default()
            } else {
                p.name.clone()
            };
            let id = match d.add_part(&name, items, &lib) {
                Ok(id) => id,
                Err(e) => return fail(e),
            };
            d.push_undo(before);
            let part = d.s.part_mut(id).unwrap();
            part.thickness = p.thickness;
            part.color = p.color;
            if let Some(v) = p.position {
                part.position = v;
            }
            if let Some(v) = p.rotation {
                part.rotation = v;
            }
            if let Some(g) = p.grounded {
                part.grounded = g;
            }
            if let Some(o) = p.opacity {
                part.opacity = (o < 1.0).then_some(o.clamp(0.05, 1.0));
            }
            ok(part_json(&d.s, id))
        })
    }

    #[tool(
        description = "Change a part of the 3D assembly: name, items (replaces them), thickness (mm; null = the material's), position [x, y, z], rotation [rx, ry, rz] (degrees about X, then Y, then Z, around the part's origin; see add_part) or color ([r, g, b]; [] = the material's). One undo step. Returns the part."
    )]
    fn update_part(&self, Parameters(p): Parameters<UpdatePart>) -> ToolResult {
        if let Err(e) = check_v3("position", p.position)
            .and(check_v3("rotation", p.rotation))
            .and(check_thickness(p.thickness.flatten()))
        {
            return fail(e);
        }
        let color = match p.color.as_deref() {
            None => None,
            Some([]) => Some(None),
            Some(&[r, g, b]) => Some(Some([r, g, b])),
            Some(_) => return fail("color is [r, g, b] or [] for the material's colour"),
        };
        self.with(|d| {
            if d.s.part(p.id).is_none() {
                return fail(format!("no part with id {}", p.id));
            }
            if let Some(items) = &p.items {
                if let Err(e) = d.resolve(items) {
                    return fail(e);
                }
                let mut test = d.s.part(p.id).unwrap().clone();
                test.items = items.clone();
                if outline_bbox(&d.s, &test).is_none() {
                    return fail(
                        "these items enclose no area: a part needs a closed shape (a cut outline)",
                    );
                }
            }
            d.checkpoint();
            let part = d.s.part_mut(p.id).unwrap();
            if let Some(n) = &p.name {
                part.name = n.clone();
            }
            if let Some(items) = &p.items {
                part.items = items.clone();
            }
            if let Some(t) = p.thickness {
                part.thickness = t;
            }
            if let Some(v) = p.position {
                part.position = v;
            }
            if let Some(v) = p.rotation {
                part.rotation = v;
            }
            if let Some(c) = color {
                part.color = c;
            }
            if let Some(g) = p.grounded {
                part.grounded = g;
            }
            if let Some(o) = p.opacity {
                part.opacity = (o < 1.0).then_some(o.clamp(0.05, 1.0));
            }
            let broken = settle_mates(d);
            let mut v = part_json(&d.s, p.id);
            if !broken.is_null() {
                v["mates_not_holding"] = broken;
            }
            ok(v)
        })
    }

    #[tool(
        description = "Remove parts from the 3D assembly (their 2D items stay). One undo step. Returns the parts left."
    )]
    fn delete_parts(&self, Parameters(p): Parameters<DeleteParts>) -> ToolResult {
        self.with(|d| {
            if let Some(bad) = p.ids.iter().find(|id| d.s.part(**id).is_none()) {
                return fail(format!("no part with id {bad}"));
            }
            d.checkpoint();
            d.delete_parts(&p.ids);
            ok(json!({"parts": parts(d)}))
        })
    }

    #[tool(
        description = "Render the 3D assembly as a PNG: shaded parts with their outline edges, engraving and scored lines, on a floor grid (10 mm squares, every 100 mm darker), fitted to the picture. view: iso (default), front, back, left, right, top or bottom; or yaw (degrees around Z, 0 = from the front/-Y, 90 = from the right/+X) and pitch (degrees above the floor). ortho: true for a parallel projection. highlight: part ids to tint. labels: write each part's id and name on it. explode: move the parts apart (0.5 is a good start). section: {axis, at, keep_above} cuts the assembly open at a plane to look inside, framed on what is left (a close-up of that end). Cut walls of wood and plywood/MDF parts are drawn charred, as the laser leaves them. clashes: show interference in red. shaded: sunlight, shadows and a floor, for a picture of the finished piece. floor: false leaves the floor out. textures: false shows the materials without their textures; edges: false leaves out the outline edges; background: [r, g, b] (e.g. [255, 255, 255] for white). ghost: part ids drawn see-through in this picture only (a part's own opacity is set with update_part). Without a path the image is returned so you can look at it."
    )]
    fn export_3d_png(&self, Parameters(p): Parameters<Export3dPng>) -> ToolResult {
        let shot = match shot(&p, [1024, 768]) {
            Ok(s) => s,
            Err(e) => return fail(e),
        };
        let state = self.doc.lock().s.clone();
        if state.parts.is_empty() {
            return fail("the assembly has no parts yet; add some with add_part");
        }
        let lib = library::get().clone();
        let png = match render3d::png(&state, &lib, &shot) {
            Ok(png) => png,
            Err(e) => return fail(e),
        };
        match p.path {
            Some(path) => match std::fs::write(&path, png) {
                Ok(()) => ok(json!({"path": path})),
                Err(e) => fail(format!("cannot write {path}: {e}")),
            },
            None => Ok(CallToolResult::success(vec![ContentBlock::image(
                base64::engine::general_purpose::STANDARD.encode(png),
                "image/png",
            )])),
        }
    }

    #[tool(
        description = "Render the 3D assembly as an animated GIF turntable: the view turns about the upright axis through the assembly's middle, framed so the parts stay in the picture all the way round. Takes every export_3d_png option (view or yaw/pitch for the first frame, ortho, width/height (default 640 × 480, at most 2048), highlight, labels, explode, section, clashes, shaded, floor, ghost); path is required and should end in .gif. fps 1 to 50 (default: with seconds, the highest exact rate the length and size allow, else 25): a GIF stores frame times in hundredths of a second, so only 100 / n (50, 33.3, 25, 20, 16.7, …) is exact, others are rounded (the reply gives the fps it plays at). frames (2 to 720, default 72) or seconds sets the length; degrees (default 360, negative = the other way, 0 = no turn) how far it turns over it. explode_cycle: explode out to this and back in once per loop. once: play once instead of looping forever. 256 colours per frame. frames × width × height is capped at 200 million pixels. Returns path, frames, fps, seconds and bytes."
    )]
    fn export_3d_gif(&self, Parameters(p): Parameters<Export3dGif>) -> ToolResult {
        let Some(path) = p.shot.path.clone() else {
            return fail("give path: where to write the GIF");
        };
        let shot = match shot(&p.shot, [640, 480]) {
            Ok(s) => s,
            Err(e) => return fail(e),
        };
        // Without fps: the suggested rate for the length (seconds, else 72 frames at 25 fps).
        let fps = p.fps.unwrap_or_else(|| match (p.frames, p.seconds) {
            (None, Some(sec)) => render3d::suggested_fps(sec, shot.size),
            _ => 25.0,
        });
        let frames = match (p.frames, p.seconds) {
            (Some(n), _) => n,
            (None, Some(sec)) if sec.is_finite() && sec > 0.0 => (sec * fps).round() as usize,
            (None, Some(_)) => return fail("seconds must be more than 0"),
            (None, None) => 72,
        };
        let spin = render3d::Spin {
            frames,
            fps,
            degrees: p.degrees.unwrap_or(360.0),
            explode_cycle: p.explode_cycle,
            once: p.once,
        };
        if let Some(e) = spin.error(shot.size) {
            return fail(e);
        }
        let state = self.doc.lock().s.clone();
        if state.parts.is_empty() {
            return fail("the assembly has no parts yet; add some with add_part");
        }
        let lib = library::get().clone();
        let gif = match render3d::gif(&state, &lib, &shot, &spin) {
            Ok(g) => g,
            Err(e) => return fail(e),
        };
        let (cs, real_fps) = spin.delay();
        match std::fs::write(&path, &gif) {
            Ok(()) => ok(json!({
                "path": path,
                "frames": frames,
                "fps": real_fps,
                "seconds": frames as f64 * cs as f64 / 100.0,
                "bytes": gif.len(),
            })),
            Err(e) => fail(format!("cannot write {path}: {e}")),
        }
    }

    #[tool(
        description = "List the faces of parts (empty parts = all), in the world: kind top (the lasered side), bottom, side (the wall along straight segment `segment` of contour `contour` of a cut item, numbered as in 2D) or circle (a round hole or outline: centre on the top face, axis = normal, radius); each with point (its middle), normal (unit, out of the material) and size [length, width]. kinds filters (top, bottom, side, circle). Use them to measure and to name faces for add_mate."
    )]
    fn list_part_faces(&self, Parameters(p): Parameters<PartFaces>) -> ToolResult {
        let d = self.doc.lock();
        if let Some(bad) = p.parts.iter().find(|id| d.s.part(**id).is_none()) {
            return fail(format!("no part with id {bad}"));
        }
        ok(json!({"parts": faces_json(&d.s, &p.parts, &p.kinds)}))
    }

    #[tool(
        description = "Check the 3D assembly: interference (pairs of parts that take up the same space: about how many mm³ and the box around the overlap, so a finger joint that is too long or two panels in one place show up; export_3d_png with clashes: true shows them), contacts (pairs that touch), floating (parts touching neither another part nor the floor) and below_floor. Also the mates that do not hold. Changes nothing."
    )]
    fn check_assembly(&self) -> ToolResult {
        let s = self.doc.lock().s.clone();
        let lib = library::get().clone();
        let r = s.check_assembly(&lib);
        let clashes: Vec<Value> = r.interference.iter().map(|c| json!({"a": c.a, "b": c.b, "volume": round(c.volume), "region": {"min": r3(c.region[0]), "max": r3(c.region[1])}})).collect();
        let unmet: Vec<Value> = s
            .mate_errors(&lib)
            .into_iter()
            .filter_map(|(id, e)| match e {
                Ok(v) if v > 1e-3 => Some(json!({"mate": id, "error": round(v)})),
                Ok(_) => None,
                Err(e) => Some(json!({"mate": id, "problem": e})),
            })
            .collect();
        ok(
            json!({"ok": clashes.is_empty() && unmet.is_empty(), "interference": clashes, "contacts": r.contacts, "floating": r.floating, "below_floor": r.below_floor, "mates_not_holding": unmet}),
        )
    }

    #[tool(
        description = "Measure between two faces (see list_part_faces): angle between their normals (degrees), distance from b's point to a's plane along a's normal (signed: positive in front of a), and the distance between their points."
    )]
    fn measure_faces(&self, Parameters(p): Parameters<MeasureFaces>) -> ToolResult {
        let d = self.doc.lock();
        let lib = library::get().clone();
        let face = |f: &FaceOn| {
            d.s.part(f.part)
                .ok_or(format!("no part with id {}", f.part))
                .and_then(|part| d.s.part_face(part, &f.face, &lib).map(|x| x.placed(part)))
        };
        let (a, b) = match (face(&p.a), face(&p.b)) {
            (Ok(a), Ok(b)) => (a, b),
            (Err(e), _) | (_, Err(e)) => return fail(e),
        };
        let dot = |u: V3, v: V3| u[0] * v[0] + u[1] * v[1] + u[2] * v[2];
        let diff = [0, 1, 2].map(|k| b.point[k] - a.point[k]);
        ok(json!({
            "angle": round(dot(a.normal, b.normal).clamp(-1.0, 1.0).acos().to_degrees()),
            "distance_along_normal": round(dot(diff, a.normal)),
            "point_distance": round(dot(diff, diff).sqrt()),
            "a": {"point": r3(a.point), "normal": r3(a.normal)},
            "b": {"point": r3(b.point), "normal": r3(b.normal)},
        }))
    }

    #[tool(
        description = "Add an assembly constraint between faces of two parts (as Inventor's constraints and SolidWorks' mates); name faces as list_part_faces does ({part, face: {kind: top}}, {kind: side, item, contour, segment}, {kind: circle, item, contour}). kind mate: the faces touch facing each other; flush: they lie in one plane facing the same way; angle: their normals are `angle` degrees apart; insert: two circles share an axis and meet (a peg in a hole; circles only). offset: mm between them along a's normal. a's part stays, b's part is turned and moved into place at once, then every mate is solved again (grounded parts never move; the first part is grounded). Usually three mates fix a panel: e.g. its bottom edge mate on the base's top, its outer face flush with the base's edge, its end flush with the base's end. Refused, and nothing changes, when the face does not exist or the mates cannot all hold. One undo step. Returns the mate and both parts."
    )]
    fn add_mate(&self, Parameters(p): Parameters<AddMate>) -> ToolResult {
        self.with(|d| {
            let lib = library::get().clone();
            let before = d.s.clone();
            match d.add_mate(p.kind, p.a.clone(), p.b.clone(), p.offset, p.angle, &lib) {
                Ok(id) => {
                    d.push_undo(before);
                    let mate = d.s.mates.iter().find(|m| m.id == id).cloned();
                    ok(json!({"mate": mate, "a": part_json(&d.s, p.a.part), "b": part_json(&d.s, p.b.part)}))
                }
                Err(e) => {
                    d.s = before;
                    d.touch();
                    fail(e)
                }
            }
        })
    }

    #[tool(
        description = "Change a mate's offset (mm) or angle (degrees); the parts follow. Refused when the mates can then no longer all hold. One undo step."
    )]
    fn update_mate(&self, Parameters(p): Parameters<UpdateMate>) -> ToolResult {
        if p.offset.is_some_and(|v| !v.is_finite()) || p.angle.is_some_and(|v| !v.is_finite()) {
            return fail("offset and angle must be numbers");
        }
        self.with(|d| {
            let Some(n) = d.s.mates.iter().position(|m| m.id == p.id) else {
                return fail(format!("no mate with id {}", p.id));
            };
            let before = d.s.clone();
            let m = &mut d.s.mates[n];
            m.offset = p.offset.unwrap_or(m.offset);
            m.angle = p.angle.unwrap_or(m.angle);
            let broken = settle_mates(d);
            if !broken.is_null() {
                d.s = before;
                d.touch();
                return fail(format!("refused: {}", broken.as_str().unwrap_or_default()));
            }
            d.push_undo(before);
            ok(json!({"mates": mates_json(&d.s)}))
        })
    }

    #[tool(
        description = "Remove mates (the parts stay where they are). One undo step. Returns the mates left."
    )]
    fn delete_mates(&self, Parameters(p): Parameters<DeleteMates>) -> ToolResult {
        self.with(|d| {
            if let Some(bad) = p
                .ids
                .iter()
                .find(|id| !d.s.mates.iter().any(|m| m.id == **id))
            {
                return fail(format!("no mate with id {bad}"));
            }
            d.checkpoint();
            d.delete_mates(&p.ids);
            ok(json!({"mates": mates_json(&d.s)}))
        })
    }

    #[tool(
        description = "List the assembly's mates: id, kind, faces a and b, offset, angle, and whether each holds (error: how far off; problem: a face that is gone, e.g. after editing the 2D shape)."
    )]
    fn list_mates(&self) -> ToolResult {
        ok(json!({"mates": mates_json(&self.doc.lock().s)}))
    }

    #[tool(
        description = "Write the 3D assembly (or some parts) as a binary STL file in mm, for 3D printing, other CAD programs or viewers. Engraving and scored lines are not in it."
    )]
    fn export_stl(&self, Parameters(p): Parameters<ExportStl>) -> ToolResult {
        let state = self.doc.lock().s.clone();
        let lib = library::get().clone();
        match crate::export::stl::stl(&state, &lib, &p.parts)
            .and_then(|b| Ok(std::fs::write(&p.path, b)?))
        {
            Ok(()) => ok(json!({"path": p.path})),
            Err(e) => fail(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Shared, Workspace};
    use std::sync::Arc;

    fn server() -> (Server, Shared) {
        let ws = Workspace::new(Document::new(300.0, 200.0));
        let doc = ws.active().1;
        (Server::new(ws, Arc::new(|| {})), doc)
    }

    fn args<T: serde::de::DeserializeOwned>(v: Value) -> Parameters<T> {
        Parameters(serde_json::from_value(v).unwrap())
    }

    fn reply(r: ToolResult) -> Value {
        let r = r.unwrap();
        let t = r.content[0].as_text().unwrap().text.clone();
        assert_ne!(r.is_error, Some(true), "{t}");
        serde_json::from_str(&t).unwrap()
    }

    fn error(r: ToolResult) -> String {
        let r = r.unwrap();
        assert_eq!(r.is_error, Some(true));
        r.content[0].as_text().unwrap().text.clone()
    }

    #[test]
    fn parts_are_added_changed_rendered_and_deleted() {
        let (s, doc) = server();
        let out = reply(s.add_items(args(json!({"items": [
            {"shape": {"kind": "rect", "x": 0, "y": 0, "w": 100, "h": 50}},
            {"shape": {"kind": "line", "x1": 0, "y1": 0, "x2": 10, "y2": 10}},
        ]}))));
        let (panel, line) = (
            out["ids"][0].as_u64().unwrap(),
            out["ids"][1].as_u64().unwrap(),
        );
        assert!(error(s.add_part(args(json!({})))).contains("nothing is selected"));
        assert!(error(s.add_part(args(json!({"items": [line]})))).contains("no area"));
        assert!(error(s.export_3d_png(args(json!({})))).contains("no parts"));
        assert!(
            doc.lock().s.parts.is_empty(),
            "failed adds leave nothing behind"
        );

        let p = reply(s.add_part(args(json!({"items": [panel], "name": "side", "rotation": [90, 0, 0], "position": [0, 3, 0]}))));
        let id = p["id"].as_u64().unwrap();
        assert_eq!(
            (p["size"].clone(), p["thickness_from_material"].clone()),
            (json!([100.0, 50.0, 3.0]), json!(true))
        );
        assert_eq!(
            p["bounds"],
            json!({"min": [0.0, 0.0, 0.0], "max": [100.0, 3.0, 50.0]})
        );

        let p = reply(s.update_part(args(
            json!({"id": id, "thickness": 6, "color": [10, 20, 30]}),
        )));
        assert_eq!(
            (p["thickness"].clone(), p["color"].clone()),
            (json!(6.0), json!([10, 20, 30]))
        );
        let p = reply(s.update_part(args(json!({"id": id, "thickness": null, "color": []}))));
        assert_eq!((p["thickness"].clone(), p.get("color")), (json!(3.0), None));
        assert!(
            error(s.update_part(args(json!({"id": id, "thickness": 0})))).contains("thickness")
        );
        assert!(error(s.update_part(args(json!({"id": id, "items": [line]})))).contains("no area"));
        assert!(error(s.update_part(args(json!({"id": 999})))).contains("no part"));

        let r = s
            .export_3d_png(args(json!({"view": "front", "width": 64, "height": 48})))
            .unwrap();
        assert!(r.content[0].as_image().is_some());
        assert!(error(s.export_3d_png(args(json!({"view": "sideways"})))).contains("unknown view"));

        // A turntable GIF: 30 fps is not a whole number of hundredths, so it plays at 33.3.
        let gif = std::env::temp_dir().join(format!("scriber-turn-{}.gif", std::process::id()));
        let g = reply(s.export_3d_gif(args(json!({"path": gif, "width": 64, "height": 48, "frames": 6, "fps": 30, "shaded": true}))));
        assert_eq!((g["frames"].as_u64(), g["fps"].as_f64()), (Some(6), Some(100.0 / 3.0)));
        assert_eq!(&std::fs::read(&gif).unwrap()[..6], b"GIF89a");
        std::fs::remove_file(&gif).ok();
        assert!(error(s.export_3d_gif(args(json!({"width": 64, "height": 48})))).contains("path"));
        assert!(error(s.export_3d_gif(args(json!({"path": gif, "fps": 60})))).contains("fps"));
        assert!(error(s.export_3d_gif(args(json!({"path": gif, "width": 2048, "height": 2048, "frames": 720})))).contains("too much"));

        assert_eq!(reply(s.list_parts())["parts"].as_array().unwrap().len(), 1);
        assert_eq!(
            reply(s.delete_parts(args(json!({"ids": [id]}))))["parts"],
            json!([])
        );
        assert!(reply(s.undo())["undone"].as_bool().unwrap());
        assert_eq!(doc.lock().s.parts.len(), 1, "undo brings the part back");
    }

    #[test]
    fn faces_mates_checks_and_files() {
        let (s, doc) = server();
        let out = reply(s.add_items(args(json!({"items": [
            {"shape": {"kind": "rect", "x": 0, "y": 0, "w": 100, "h": 60}},
            {"shape": {"kind": "rect", "x": 0, "y": 100, "w": 100, "h": 50}},
        ]}))));
        let (bottom, front) = (
            out["ids"][0].as_u64().unwrap(),
            out["ids"][1].as_u64().unwrap(),
        );
        let b = reply(s.add_part(args(json!({"items": [bottom]}))))["id"]
            .as_u64()
            .unwrap();
        let f = reply(s.add_part(args(json!({"items": [front]}))))["id"]
            .as_u64()
            .unwrap();
        assert_eq!(reply(s.list_part_faces(args(json!({"parts": [b], "kinds": ["side"]}))))["parts"][0]["faces"].as_array().unwrap().len(), 4);

        // Stand the front on the bottom with three mates.
        let side =
            |item: u64, segment: u64| json!({"kind": "side", "item": item, "segment": segment});
        reply(s.add_mate(args(json!({"kind": "mate", "a": {"part": b, "face": {"kind": "top"}}, "b": {"part": f, "face": side(front, 2)}}))));
        reply(s.add_mate(args(json!({"kind": "flush", "a": {"part": b, "face": side(bottom, 2)}, "b": {"part": f, "face": {"kind": "top"}}}))));
        let m = reply(s.add_mate(args(json!({"kind": "flush", "a": {"part": b, "face": side(bottom, 3)}, "b": {"part": f, "face": side(front, 3)}}))));
        assert_eq!(
            m["b"]["bounds"],
            json!({"min": [0.0, 0.0, 3.0], "max": [100.0, 3.0, 53.0]})
        );
        let check = reply(s.check_assembly());
        assert_eq!(
            (check["ok"].clone(), check["contacts"].clone()),
            (json!(true), json!([[b, f]]))
        );
        let measured = reply(s.measure_faces(args(json!({"a": {"part": b, "face": {"kind": "top"}}, "b": {"part": f, "face": {"kind": "top"}}}))));
        assert_eq!(measured["angle"], 90.0);

        // An offset that pushes the front 1 mm into the bottom: it follows, and the check sees it.
        let first = reply(s.list_mates())["mates"][0]["id"].as_u64().unwrap();
        reply(s.update_mate(args(json!({"id": first, "offset": -1}))));
        let check = reply(s.check_assembly());
        assert_eq!(check["ok"], false);
        let top = check["interference"][0]["region"]["max"][2]
            .as_f64()
            .unwrap();
        assert!(
            (2.8..3.2).contains(&top),
            "the overlap ends at the bottom's top: {top}"
        );
        let r = s.export_3d_png(args(json!({"width": 64, "height": 48, "labels": true, "clashes": true, "explode": 0.5, "section": {"axis": "x", "at": 50}}))).unwrap();
        assert!(r.content[0].as_image().is_some());
        assert!(
            error(s.export_3d_png(args(json!({"section": {"axis": "w", "at": 1}}))))
                .contains("axis")
        );

        // A conflicting mate is refused and changes nothing.
        let before = doc.lock().s.clone();
        assert!(error(s.add_mate(args(json!({"kind": "flush", "a": {"part": b, "face": {"kind": "top"}}, "b": {"part": f, "face": side(front, 2)}})))).contains("conflicts"));
        assert_eq!(doc.lock().s.parts, before.parts);
        assert_eq!(doc.lock().s.mates.len(), 3);

        let path = std::env::temp_dir().join(format!("scriber-test-{}.stl", std::process::id()));
        reply(s.export_stl(args(json!({"path": path.to_string_lossy()}))));
        assert_eq!(std::fs::read(&path).unwrap().len(), 84 + 50 * 24);
        let _ = std::fs::remove_file(path);

        // Deleting a part takes its mates along.
        reply(s.delete_parts(args(json!({"ids": [f]}))));
        assert!(
            reply(s.list_mates())["mates"]
                .as_array()
                .unwrap()
                .is_empty()
        );
    }
}
