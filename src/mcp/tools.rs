//! The MCP tools: one per document command, mirroring what the GUI can do.

use crate::export;
use crate::model::constraints::attach;
use crate::model::{BoolOp, Contour, Document, Guide, Kind, Op, Ref, Shape, Shared, Tabs, Transform, Workspace, text, turn};
use base64::Engine;
use rmcp::handler::server::{router::tool::ToolRouter, wrapper::Parameters};
use rmcp::model::{CallToolResult, ContentBlock, Implementation, ServerCapabilities, ServerConfig};
use rmcp::schemars::{self, JsonSchema};
use rmcp::{ErrorData as McpError, ServerHandler, tool, tool_handler, tool_router};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

mod annotations;
mod assembly;
mod documents;
mod editing;
mod items_file;
mod laser;
mod layers;
mod library_sources;
mod reply;
mod xtool;

use reply::{Detail, IdsDetail, changed};

const INSTRUCTIONS: &str = "Scriber is a 2D CAD program for laser cutters. You edit the documents that are open in the user's Scriber window; every change shows there live and the user can undo it.
Documents: Scriber holds several open documents, one per tab; the active tab is the one the person sees. Every document tool takes an optional document (an id from list_documents) and works on the active tab without it. list_documents shows the open ones; open opens a .scrbr project in a new tab (or returns the tab that has it) and gives its id, list_recent_projects lists recently used projects (and the .scrbr files in a folder), new_document starts an empty one, import_xs opens an xTool Studio project (.xs) as a new document with its layers, settings and groups, save and close_document (refuses unsaved changes unless discard_changes) finish one. Pass the id as document to work on a document that is not active. Do not switch the person's tab (open/new_document activate: true, activate_document) unless they ask to see something.
Units are millimetres. Origin is the top-left corner of the material, x grows right, y grows DOWN (like SVG). Angles are degrees, positive = clockwise on screen.
Layers, as in xTool Studio: every item sits on one layer, and the layer's op says what the laser does with it: cut (red, cut through along the line), score (blue, mark a line), engrave (black, burn the whole area inside closed paths, text and images; an open path on an engrave layer is scored) or no_output (grey, notes, dimensions and helpers for people, never lasered). A layer can also carry its own power/speed/passes and, for engrave, lines_per_cm (else the material library's preset for its op), so two engrave layers can engrave at different depths. Hidden layers are not lasered or exported; items on locked layers cannot be edited. list_layers, add_layer, update_layer, delete_layer manage them; add_items/update_item take a layer id, or an op, which means the first layer with that op (made if there is none). Example: a coaster with an engraved face is two items with the same shape, one on an engrave layer and one on a cut layer.
A path holds one or more contours; several contours make a compound path whose holes stay empty when engraved (even-odd). Use combine_items/break_apart to build or split them.
CAD operations: fillet, chamfer, offset (also kerf compensation), boolean (union/difference/intersection), array_rectangular, array_polar, trim, stretch, join, explode, align, break_item, extend, lengthen, match_properties, group/ungroup, select_similar and quick_select. Guide lines (add_items kind xline/ray/centerline/centermark) help placing things and are never lasered or exported.
Contours are polylines whose segments can be arcs: each vertex has a bulge = tan(sweep/4) for the segment to the next vertex (0 = straight). Prefer add_items with kind rect/circle/arc/polygon/line/polyline over building arcs by hand; for Bézier curves use kind curve (quadratic or cubic control points, turned into arcs), for SVG path data import_svg with data. Big batches: write the items array to a JSON file and give add_items its path.
Constraints (as in AutoCAD) bind geometry: add_constraint (coincident, parallel, tangent, …; the first object stays, the second moves), add_dimensional_constraint (a named parameter like d1 = 40 or d2 = d1 / 2 that drives the size), set_parameter, list_constraints, delete_constraints, auto_constrain. A reference names geometry in a path: {kind: point, item, vertex}, {kind: segment, item, segment} (segment k runs from vertex k to k+1; a circle is segment 0), {kind: centre, item, segment}, {kind: item, item}; contour defaults to 0. After every change the solver keeps all constraints satisfied, moving as little as possible; a change that cannot be satisfied is refused and undone, naming the conflicting constraints.
Start with get_document; it includes the user's current selection, and tools that take ids use the selection when ids is empty. Your changes leave the user's selection alone (items you add or copy are not selected); only select, select_similar, quick_select and add_items with select: true change it. A large document comes back as a summary without geometry (or ask for one with geometry: false); get_document with ids gives the geometry of particular items. Tools that change items reply compactly (per item id, name, layer, op, kind, bbox, rotation, contour and vertex counts); pass verbose: true for the full geometry. Call export_png without a path to look at the result.
Mirrored copy: transform_items with mirror_x/mirror_y and copy: true. boolean keeps the first item's layer (and so its op). import_svg maps colours to ops (shapes with neither fill nor stroke, or a grey or green fill, come in as no_output, useful as boolean cutters) and says which SVG element (svg_id, element index) each item came from. import_dxf brings in DXF files with one layer per DXF layer (pass layers: {name: op} to choose; it replies with the names and the ops used); export_dxf writes one for CAD programs.
Laser settings: list_machines and list_materials show the user's machines and material library; set_laser_setup picks the document's machine, laser module and material, and get_laser_setup returns the power/speed/passes to use per operation and per layer. save_machine, save_material and set_material_setting add or change; delete_material, delete_material_setting (one profile) and delete_machine remove (this cannot be undone: ask the person first; items from a library source are read-only), restore_machine brings back a deleted built-in machine. Before the user lasers, run preflight_check and look at export_png with preview: true.
Import and share: search_xtool_materials and import_xtool_materials copy settings from xTool Studio's local material cache (only materials the user opened there), import_xtool_project only the laser settings of an .xs project (import_xs opens the whole project); export_library and import_library write and merge .scrlib files for other Scriber users.
Library sources: people can subscribe to machine and material libraries published in public GitHub repositories (subscribe_library with owner/repo or a URL, and optionally a track: a branch, a tag, the latest release or a fixed commit). Their machines and materials are read-only in the library (saving one with the same id makes the user's own copy, which wins). The editor syncs them at start at most once a day; sync_library_sources syncs now and says what changed. list_library_sources, set_library_source (track, enabled) and unsubscribe_library (ask first) manage them; export_library_repository writes the user's own items as a repository folder to publish.
3D assembly: the drawing's flat parts can be put together in 3D to see the finished project. add_part makes a part of 2D items (empty = the selection): their cut outline with holes, extruded to the material's thickness (or its own), engraving and scored lines on its top face; the same items may make several parts. A part lies flat as on the canvas seen from above (x right, y up the screen, origin at the outline's bottom-left corner, top face at z = thickness), is turned by rotation [rx, ry, rz] (degrees about X, then Y, then Z, right-handed) around that origin and moved to position [x, y, z]; world Z is up and the floor is z = 0. rotation [90, 0, 0] stands a panel up facing the front (-Y), its thickness toward -Y. list_parts gives each part's size and world bounds (use them to make parts meet), update_part and delete_parts change and remove parts, export_3d_png renders the assembly (view iso/front/back/left/right/top/bottom, ortho for a parallel projection): look at it after placing parts. Mates (as in Inventor/SolidWorks) place parts by their faces instead of numbers: list_part_faces names each part's faces (top, bottom, side per straight cut segment, circle per round hole) with world point and normal; add_mate {kind: mate|flush|angle|insert, a, b, offset, angle} moves b's part so the faces meet (a's part stays; grounded parts, the first by default, never move), and every later change keeps all mates holding; list_mates, update_mate, delete_mates. Inspect: check_assembly finds interference (parts that cut into each other, e.g. a tab too long for its slot), contacts, floating parts and mates that do not hold; measure_faces gives angle and distance between two faces; export_3d_png takes labels, explode, section {axis, at} and clashes (interference in red). export_stl writes the assembly for other programs.
Review comments: the person can pin comments on the canvas (on a spot or on shapes) to tell you what to change. To follow a review, loop: wait_for_annotations (pass the revision from its last reply) blocks until the person comments, replies or reopens one, then act on each comment, and answer with reply_annotation (resolve: true when it is done, saying what you changed; ask in a reply when unsure). list_annotations shows them all (status: open for the open ones); add_annotation leaves a note for the person. Comments are not lasered, exported or undone with undo.";

// ---------- parameters ----------

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ShapeInput {
    Line { x1: f64, y1: f64, x2: f64, y2: f64 },
    /// Rectangle with top-left corner (x, y); corner_radius rounds the corners.
    Rect { x: f64, y: f64, w: f64, h: f64, #[serde(default)] corner_radius: f64 },
    Circle { cx: f64, cy: f64, r: f64 },
    /// Arc around (cx, cy) from start to end degrees, clockwise on screen (0° = right, 90° = down).
    Arc { cx: f64, cy: f64, r: f64, start: f64, end: f64 },
    /// Regular polygon; r is the distance from centre to corners; the first corner points up before rotation.
    Polygon { cx: f64, cy: f64, r: f64, sides: u32, #[serde(default)] rotation: f64 },
    /// Straight segments through the points.
    Polyline { points: Vec<[f64; 2]>, #[serde(default)] closed: bool },
    /// Full control: one or more contours with arc bulges (several = compound path).
    Path { contours: Vec<Contour> },
    /// Bézier curves (as in SVG paths): from start, each segment goes to `to` straight (no controls),
    /// as a quadratic (one control point) or a cubic curve (two). Curves become arcs within tolerance
    /// mm (default 0.01). For SVG path data (a `d` string) use import_svg with data instead.
    Curve {
        start: [f64; 2],
        segments: Vec<CurveSegment>,
        #[serde(default)]
        closed: bool,
        tolerance: Option<f64>,
    },
    /// Text; (x, y) is the start of the baseline; size is the font size in mm. font is an installed family
    /// (see list_fonts) or sans-serif (default), serif or monospace. It is lasered as the glyph outlines.
    Text {
        x: f64,
        y: f64,
        size: f64,
        text: String,
        #[serde(default)]
        rotation: f64,
        font: Option<String>,
        #[serde(default)]
        bold: bool,
        #[serde(default)]
        italic: bool,
    },
    /// A measurement from point 1 to point 2, drawn offset mm to the left of that direction.
    Dimension { x1: f64, y1: f64, x2: f64, y2: f64, #[serde(default = "default_dim_offset")] offset: f64 },
    /// Guide line (construction line, never lasered or exported): endless through (x, y) at angle degrees (clockwise, 0 = right).
    Xline { x: f64, y: f64, angle: f64 },
    /// Guide ray from (x, y) to infinity at angle degrees.
    Ray { x: f64, y: f64, angle: f64 },
    /// Guide centre line between two lines: give `of` (the two line ids; it then follows them) or the end points.
    Centerline {
        #[serde(default)]
        x1: f64,
        #[serde(default)]
        y1: f64,
        #[serde(default)]
        x2: f64,
        #[serde(default)]
        y2: f64,
        #[serde(default)]
        of: Vec<u64>,
    },
    /// Guide centre mark (cross) on a circle or arc: give `of` (its id; it then follows it) or centre and radius.
    Centermark {
        #[serde(default)]
        cx: f64,
        #[serde(default)]
        cy: f64,
        #[serde(default)]
        r: f64,
        of: Option<u64>,
    },
}

/// One segment of a curve.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct CurveSegment {
    pub to: [f64; 2],
    /// 0 = straight line, 1 = quadratic, 2 = cubic Bézier control points.
    #[serde(default)]
    pub controls: Vec<[f64; 2]>,
}

fn default_dim_offset() -> f64 {
    5.0
}

impl ShapeInput {
    /// Default name and the shape.
    fn build(self) -> (&'static str, Shape) {
        use ShapeInput as S;
        match self {
            S::Line { x1, y1, x2, y2 } => ("line", Shape::path(Contour::line([x1, y1], [x2, y2]))),
            S::Rect { x, y, w, h, corner_radius } => ("rectangle", Shape::path(Contour::rect(x, y, w, h, corner_radius))),
            S::Circle { cx, cy, r } => ("circle", Shape::path(Contour::circle(cx, cy, r))),
            S::Arc { cx, cy, r, start, end } => ("arc", Shape::path(Contour::arc(cx, cy, r, start, end))),
            S::Polygon { cx, cy, r, sides, rotation } => ("polygon", Shape::path(Contour::polygon(cx, cy, r, sides, rotation))),
            S::Polyline { points, closed } => ("polyline", Shape::path(Contour::polyline(&points, closed))),
            S::Path { contours } => ("path", Shape::Path { contours }),
            S::Curve { start, segments, closed, tolerance } => {
                let segments: Vec<_> = segments.into_iter().map(|s| (s.controls, s.to)).collect();
                let contour = export::svg_import::bezier_contour(start, &segments, closed, tolerance.unwrap_or(0.01));
                ("curve", Shape::Path { contours: contour.into_iter().collect() })
            }
            S::Text { x, y, size, text, rotation, font, bold, italic } => {
                let font = font.unwrap_or_else(|| text::DEFAULT_FONT.into());
                ("text", Shape::Text { x, y, size, text, rotation, font, bold, italic })
            }
            S::Dimension { x1, y1, x2, y2, offset } => ("dimension", Shape::Dimension { x1, y1, x2, y2, offset }),
            S::Xline { x, y, angle } => ("guide line", Shape::Guide(Guide::Xline { x, y, angle })),
            S::Ray { x, y, angle } => ("ray", Shape::Guide(Guide::Ray { x, y, angle })),
            S::Centerline { x1, y1, x2, y2, of } => ("centre line", Shape::Guide(Guide::Centerline { x1, y1, x2, y2, of })),
            S::Centermark { cx, cy, r, of } => ("centre mark", Shape::Guide(Guide::Centermark { cx, cy, r, of })),
        }
    }

    /// It builds a path (not text, a dimension or a guide).
    fn is_path(&self) -> bool {
        use ShapeInput as S;
        !matches!(self, S::Text { .. } | S::Dimension { .. } | S::Xline { .. } | S::Ray { .. } | S::Centerline { .. } | S::Centermark { .. })
    }

    /// Why the input cannot be used: a text font that is not installed, a bad curve.
    fn input_error(&self) -> Option<String> {
        match self {
            ShapeInput::Text { font: Some(f), .. } => text::font_error(f),
            ShapeInput::Curve { start, segments, tolerance, .. } => {
                if segments.iter().all(|s| (s.to[0] - start[0]).hypot(s.to[1] - start[1]) < 1e-9) {
                    Some("a curve needs a segment that ends away from its start".into())
                } else if segments.iter().any(|s| s.controls.len() > 2) {
                    Some("a curve segment has 0, 1 or 2 control points".into())
                } else if tolerance.is_some_and(|t| !(t.is_finite() && t > 0.0)) {
                    Some("tolerance must be a positive number".into())
                } else {
                    None
                }
            }
            _ => None,
        }
    }
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct NewItem {
    pub shape: ShapeInput,
    /// Layer id (see list_layers); wins over op.
    pub layer: Option<u64>,
    /// Without a layer: the first layer with this op (made if there is none). Default cut; engrave
    /// for text; no_output for dimensions and guides.
    pub op: Option<Op>,
    /// Deprecated, kept for old clients: true means op engrave.
    pub fill: Option<bool>,
    pub name: Option<String>,
    pub note: Option<String>,
    /// Paths only: leave short pieces uncut so the part stays in the sheet, e.g. {"size": 0.2,
    /// "mode": "distance", "distance": 20} (a tab every 20 mm) or {"size": 0.2, "mode": "count", "count": 2}.
    pub tabs: Option<Tabs>,
}

/// Tabs that are wrong, or given for something other than a path.
fn tabs_error(tabs: Option<&Tabs>, path: bool) -> Option<String> {
    let t = tabs?;
    t.error().or_else(|| (!path).then(|| "tabs only apply to paths".to_string()))
}

/// A field that is there (even as null) is Some, so null can clear.
fn present_tabs<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Option<Tabs>>, D::Error> {
    Option::<Tabs>::deserialize(d).map(Some)
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct AddItems {
    #[serde(default)]
    pub items: Vec<NewItem>,
    /// Or a JSON file (absolute path) holding the same items array (or {"items": [...]}), for big batches.
    pub path: Option<String>,
    /// Select the new items in the GUI (default false: the user's selection stays as it is).
    pub select: Option<bool>,
    /// Join the new items to what they touch, as drawing in the GUI does (INFER): coincident on
    /// ends and centres within 1e-6 mm of another item's, concentric for shared arc centres.
    /// Default false.
    pub infer: Option<bool>,
    #[serde(flatten)]
    pub detail: Detail,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct UpdateItem {
    pub id: Option<u64>,
    /// Or several items, all given the same changes (e.g. tabs on every part of a sheet).
    #[serde(default)]
    pub ids: Vec<u64>,
    pub name: Option<String>,
    /// Move it to this layer (see list_layers); wins over op.
    pub layer: Option<u64>,
    /// Move it to the first layer with this op (made if there is none).
    pub op: Option<Op>,
    /// Deprecated, kept for old clients: true means op engrave.
    pub fill: Option<bool>,
    pub note: Option<String>,
    /// Replace the geometry.
    pub shape: Option<ShapeInput>,
    /// Text only: change the font family (see list_fonts), keeping everything else.
    pub font: Option<String>,
    /// Turn the item to this angle in degrees (clockwise positive) about the centre of its own box.
    /// get_document reports each item's rotation; a new shape starts at 0 (text and images: their rotation).
    pub rotation: Option<f64>,
    /// Paths only: the item's tabs (as in add_items); null removes them.
    #[serde(default, deserialize_with = "present_tabs")]
    pub tabs: Option<Option<Tabs>>,
    #[serde(flatten)]
    pub detail: Detail,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct Ids {
    /// Item ids; empty = the user's current selection.
    #[serde(default)]
    pub ids: Vec<u64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct OneId {
    /// Item id; missing = the single selected item.
    pub id: Option<u64>,
    #[serde(flatten)]
    pub detail: Detail,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct GetDocument {
    /// Only these items; empty = all. Picked items come with their geometry unless geometry is false.
    #[serde(default)]
    pub ids: Vec<u64>,
    /// true: every item's geometry; false: summary only (id, name, layer, op, kind, bbox, rotation,
    /// contour and vertex counts). Default: geometry, unless the reply would be very large.
    pub geometry: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct TransformItems {
    #[serde(default)]
    pub ids: Vec<u64>,
    #[serde(flatten)]
    pub transform: Transform,
    /// Transform copies and leave the originals where they are (e.g. mirror_x with copy for a mirrored copy).
    #[serde(default)]
    pub copy: bool,
    #[serde(flatten)]
    pub detail: Detail,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct Duplicate {
    #[serde(default)]
    pub ids: Vec<u64>,
    #[serde(default)]
    pub dx: f64,
    #[serde(default)]
    pub dy: f64,
    #[serde(flatten)]
    pub detail: Detail,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct Measure {
    #[serde(default)]
    pub ids: Vec<u64>,
    /// Also measure the straight distance between two points.
    pub from: Option<[f64; 2]>,
    pub to: Option<[f64; 2]>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct Notes {
    pub notes: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct Canvas {
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ImportImage {
    /// File to import (PNG, JPEG, WebP, BMP, GIF, TIFF).
    pub path: Option<String>,
    /// Or the image bytes, base64 encoded.
    pub data_base64: Option<String>,
    #[serde(default)]
    pub x: f64,
    #[serde(default)]
    pub y: f64,
    /// Width in mm; height follows the aspect ratio. Default 10 px per mm, capped to the material.
    pub width: Option<f64>,
    pub name: Option<String>,    #[serde(flatten)]
    pub detail: Detail,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ImportSvg {
    /// SVG file to import.
    pub path: Option<String>,
    /// Or the SVG itself: its text, or base64.
    pub data: Option<String>,
    /// Left edge of the drawing in mm; default: where the file puts it.
    pub x: Option<f64>,
    /// Top edge of the drawing in mm; default: where the file puts it.
    pub y: Option<f64>,
    /// Scale the drawing to this width in mm (overrides scale).
    pub width: Option<f64>,
    /// Extra factor on the file's own size; 1.333 (96/72) for 72 DPI files. Default 1.
    pub scale: Option<f64>,
    /// Largest distance in mm between a curve and the arcs that replace it. Default 0.01.
    pub tolerance: Option<f64>,
    /// Tabs (as in add_items) for every cut path it brings in, e.g. on a sheet of parts.
    pub tabs: Option<Tabs>,
    #[serde(flatten)]
    pub detail: Detail,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ExportSvg {
    pub path: String,
    /// Include no_output items (notes, dimensions, helpers). Default false, because laser software would burn them.
    #[serde(default)]
    pub include_annotations: bool,
}

/// What to do with a DXF layer on import.
#[derive(Clone, Copy, Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DxfLayerOp {
    Cut,
    Score,
    Engrave,
    #[serde(alias = "annotate", alias = "none")]
    NoOutput,
    /// Leave the layer out.
    Skip,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ImportDxf {
    /// DXF file to import (ASCII or binary, R12 to 2018).
    pub path: String,
    /// Op per DXF layer name (the names import_dxf replies with; a layer with several colours is
    /// split as "name #rrggbb"): cut, score, engrave, no_output or skip. Layers not named get the
    /// guess from their name and colour.
    #[serde(default)]
    pub layers: BTreeMap<String, DxfLayerOp>,
    /// Left edge of the drawing in mm; default: where the file puts it (DXF origin = the material's bottom-left corner).
    pub x: Option<f64>,
    /// Top edge of the drawing in mm (give x and y together).
    pub y: Option<f64>,
    /// Largest distance in mm between an ellipse or spline and the arcs that replace it. Default 0.01.
    pub tolerance: Option<f64>,
    #[serde(flatten)]
    pub detail: Detail,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ExportDxf {
    /// Where to write the .dxf.
    pub path: String,
    /// Include no_output layers (notes, helpers). Default false, because laser software would burn them.
    #[serde(default)]
    pub include_no_output: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ExportXs {
    /// Where to write the .xs project.
    pub path: String,
    /// Put no_output layers in as reference: on the canvas, marked not to be processed. Default true; false leaves them out.
    pub include_no_output: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ExportPng {
    /// Where to write the PNG. Without a path the image is returned so you can look at it.
    pub path: Option<String>,
    /// Resolution; default: 2048 px on the material's longest side. Images returned inline stay under 8000 px.
    pub dpi: Option<f64>,
    /// Default true.
    pub include_annotations: Option<bool>,
    /// Render what the laser makes instead of the drawing: material colour, burned areas, thin cut and
    /// score lines, cut-out pieces shadowed with their holes open; no-output items and guides hidden.
    /// Engraved areas and score lines are darker the more energy their laser settings give
    /// (power x passes / speed, x lines per cm for engrave).
    #[serde(default)]
    pub preview: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct Fillet {
    /// Item ids; empty = the selection. Two open lines/polylines are joined where they meet, and that corner is rounded.
    #[serde(default)]
    pub ids: Vec<u64>,
    /// Arc radius in mm (0 with two open items just joins them into a sharp corner).
    pub radius: f64,
    /// Only round the corner nearest this point; missing = every sharp corner.
    pub at: Option<[f64; 2]>,
    /// Two-object form (AutoCAD FILLET/CHAMFER picking two objects): the first object and where it
    /// was picked; needs `second` too, and then `ids` and `at` are ignored.
    pub first: Option<ObjectPick>,
    /// The second object and where it was picked.
    pub second: Option<ObjectPick>,
    #[serde(flatten)]
    pub detail: Detail,
}

/// An object picked at a point: the point chooses the segment, the side kept and which corner is meant.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct ObjectPick {
    pub id: u64,
    pub at: [f64; 2],
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct Chamfer {
    /// Item ids; empty = the selection. Two open lines/polylines are joined where they meet, and that corner is cut.
    #[serde(default)]
    pub ids: Vec<u64>,
    /// How far back along the incoming side (or the first item) the cut starts, in mm.
    pub distance: f64,
    /// Along the outgoing side (or the second item); default = distance.
    pub distance2: Option<f64>,
    /// Only cut the corner nearest this point; missing = every sharp corner.
    pub at: Option<[f64; 2]>,
    /// Two-object form (AutoCAD FILLET/CHAMFER picking two objects): the first object and where it
    /// was picked; needs `second` too, and then `ids` and `at` are ignored.
    pub first: Option<ObjectPick>,
    /// The second object and where it was picked.
    pub second: Option<ObjectPick>,
    #[serde(flatten)]
    pub detail: Detail,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct Offset {
    #[serde(default)]
    pub ids: Vec<u64>,
    /// mm. Positive = outward for closed shapes (holes shrink), to the left on screen for open ones; negative = inward / right.
    pub distance: f64,
    #[serde(flatten)]
    pub detail: Detail,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct BooleanItems {
    /// Two or more closed paths; empty = the selection. For difference the first one is the base.
    #[serde(default)]
    pub ids: Vec<u64>,
    pub operation: BoolOp,
    #[serde(flatten)]
    pub detail: Detail,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ArrayRect {
    #[serde(default)]
    pub ids: Vec<u64>,
    pub rows: u32,
    pub columns: u32,
    /// Distance between columns in mm (negative = to the left).
    #[serde(default)]
    pub dx: f64,
    /// Distance between rows in mm (positive = down).
    #[serde(default)]
    pub dy: f64,
    #[serde(flatten)]
    pub detail: Detail,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ArrayPolar {
    #[serde(default)]
    pub ids: Vec<u64>,
    /// Items in total, the original included.
    pub count: u32,
    pub centre: [f64; 2],
    /// Degrees to spread them over, positive = clockwise; default 360 (evenly round).
    pub angle: Option<f64>,
    /// Turn the copies with the angle (default true); false only moves them.
    pub rotate: Option<bool>,
    #[serde(flatten)]
    pub detail: Detail,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct Trim {
    /// The item to trim; missing = the single selected item.
    pub id: Option<u64>,
    /// A point on the piece to remove.
    pub at: [f64; 2],
    /// Cutting edges; empty = every other path.
    #[serde(default)]
    pub edges: Vec<u64>,
    /// Keep each new end on the edge it was trimmed against (a coincident constraint, as INFER
    /// does while drawing). Default true.
    pub constrain: Option<bool>,
    #[serde(flatten)]
    pub detail: Detail,
}

// ---------- server ----------

#[derive(Clone)]
pub struct Server {
    /// The open documents.
    pub(super) ws: Workspace,
    /// The document this call works on: the one named by its `document` argument, else the
    /// active tab (see `for_call`).
    pub(super) doc: Shared,
    /// That document's id.
    pub(super) id: u64,
    repaint: Arc<dyn Fn() + Send + Sync>,
    tool_router: ToolRouter<Self>,
}

pub(super) type ToolResult = Result<CallToolResult, McpError>;

pub(super) fn ok(v: Value) -> ToolResult {
    Ok(CallToolResult::success(vec![ContentBlock::text(v.to_string())]))
}

pub(super) fn fail(msg: impl std::fmt::Display) -> ToolResult {
    Ok(CallToolResult::error(vec![ContentBlock::text(msg.to_string())]))
}

impl Server {
    pub fn new(ws: Workspace, repaint: Arc<dyn Fn() + Send + Sync>) -> Self {
        let (id, doc) = ws.active();
        Self { doc, id, ws, repaint, tool_router: Self::tool_router() + Self::constraint_router() + Self::laser_router() + Self::editing_router() + Self::layers_router() + Self::xtool_router() + Self::sources_router() + Self::annotations_router() + Self::documents_router() + Self::assembly_router() }
    }

    /// Run `f` on the locked document, then repaint the GUI.
    /// The document settles its constraints afterwards; a change that breaks them is undone and
    /// the tool fails with the conflicting constraints.
    /// The person's selection stays as it was (minus items that are gone or now locked or hidden):
    /// items an agent adds never replace it. Tools that select on purpose use `with_select`.
    pub(super) fn with(&self, f: impl FnOnce(&mut Document) -> ToolResult) -> ToolResult {
        self.with_select(false, f)
    }

    /// Like `with`; `selects` = the tool sets the selection on purpose, so it is kept.
    pub(super) fn with_select(&self, selects: bool, f: impl FnOnce(&mut Document) -> ToolResult) -> ToolResult {
        let mut d = self.doc.lock();
        let before = d.selection.clone();
        // A panic is caught while the lock is still held, so the document is restored, not left half-changed.
        let r = d.guarded(f).unwrap_or_else(fail);
        let settled = d.settle(true);
        if !selects {
            let s = &d.s;
            let kept = before.into_iter().filter(|id| s.items.iter().any(|i| i.id == *id && s.editable(i))).collect();
            d.selection = kept;
        }
        drop(d);
        (self.repaint)();
        match settled {
            Ok(()) => r,
            Err(e) => fail(format!("refused: {e}; the change was undone")),
        }
    }

    /// Run a two-object fillet or chamfer.
    fn edit_objects(&self, picks: Result<Picks, &str>, verbose: bool, f: impl FnOnce(&mut Document, (u64, [f64; 2]), (u64, [f64; 2])) -> Result<Vec<u64>, String>) -> ToolResult {
        let [a, b] = match picks {
            Ok(p) => p,
            Err(e) => return fail(e),
        };
        self.edit_ids(&[a.0, b.0], |d, _| match f(d, a, b) {
            Ok(ids) => ok(changed(d, &ids, verbose)),
            Err(e) => fail(e),
        })
    }

    /// Like `with`, for commands that act on ids (empty = selection) and change the document.
    pub(super) fn edit_ids(&self, ids: &[u64], f: impl FnOnce(&mut Document, Vec<u64>) -> ToolResult) -> ToolResult {
        self.with(|d| {
            let ids = if ids.is_empty() { d.selection.clone() } else { ids.to_vec() };
            if ids.is_empty() {
                return fail("no ids given and nothing is selected");
            }
            match d.resolve_editable(&ids) {
                Ok(ids) => {
                    d.checkpoint();
                    f(d, ids)
                }
                Err(e) => fail(e),
            }
        })
    }
}

#[tool_router]
impl Server {
    #[tool(description = "Get the document: material size, notes, layers, the user's selection, and every item (or only ids) with op, bounding box, rotation and its geometry. geometry: false gives a summary without geometry; a large document gets the summary unless geometry is set, with a note saying so: then ask for the geometry of particular ids.")]
    fn get_document(&self, Parameters(p): Parameters<GetDocument>) -> ToolResult {
        ok(reply::document(&self.doc.lock(), &p.ids, p.geometry))
    }

    #[tool(description = "List the font families installed on this computer, for a text's font. sans-serif, serif and monospace also work and pick the system's default of that kind; generic says which installed family each one draws with.")]
    fn list_fonts(&self) -> ToolResult {
        let generic: serde_json::Map<String, serde_json::Value> = text::generic_families().into_iter().map(|(g, f)| (g.to_owned(), json!(f))).collect();
        ok(json!({"fonts": text::families(), "generic": generic}))
    }

    #[tool(description = "Select items in the GUI (empty list clears the selection).")]
    fn select(&self, Parameters(p): Parameters<Ids>) -> ToolResult {
        self.with_select(true, |d| match d.resolve_editable(&p.ids) {
            Ok(ids) => {
                d.selection = ids;
                d.rev += 1;
                ok(json!({"selection": d.selection}))
            }
            Err(e) => fail(e),
        })
    }

    #[tool(description = "Add items (line, rect, circle, arc, polygon, polyline, path, curve (Bézier), text, dimension) and guide lines (xline, ray, centerline, centermark: construction lines for drawing, never lasered or exported), each on a layer (by id, or by op: the first layer with it). Returns ids and the items compactly (id, name, layer, op, kind, bbox, rotation, contour/vertex counts; verbose: true for geometry). Big batches: write the items array to a JSON file and pass its path instead of items. One undo step. The old fill: true is still accepted and means op engrave.")]
    fn add_items(&self, Parameters(mut p): Parameters<AddItems>) -> ToolResult {
        match (&p.path, p.items.is_empty()) {
            (Some(_), false) => return fail("give items or path, not both"),
            (Some(path), true) => match items_file::load(path) {
                Ok(items) => p.items = items,
                Err(e) => return fail(e),
            },
            (None, _) => {}
        }
        if p.items.is_empty() {
            return fail("no items given");
        }
        if let Some(e) = p.items.iter().find_map(|it| it.shape.input_error().or_else(|| tabs_error(it.tabs.as_ref(), it.shape.is_path()))) {
            return fail(e);
        }
        let select = p.select.unwrap_or(false);
        self.with_select(select, |d| {
            if let Some(l) = p.items.iter().filter_map(|it| it.layer).find(|l| d.s.layer(*l).is_none()) {
                return fail(format!("no layer with id {l}; see list_layers"));
            }
            d.checkpoint();
            let (mut ids, mut own) = (Vec::new(), Vec::new());
            for it in p.items {
                let (kind, shape) = it.shape.build();
                let default_op = match shape {
                    Shape::Dimension { .. } | Shape::Guide(_) => Op::NoOutput,
                    Shape::Text { .. } => Op::Engrave,
                    _ => Op::Cut,
                };
                let op = if it.fill == Some(true) { Op::Engrave } else { it.op.unwrap_or(default_op) };
                let layer = it.layer.unwrap_or_else(|| d.layer_for(op));
                let id = d.add_to(layer, it.name.as_deref().unwrap_or(kind), shape);
                let item = d.item_mut(id).unwrap();
                (item.note, item.tabs) = (it.note.unwrap_or_default(), it.tabs);
                if kind == "polygon" {
                    own.push((Kind::Regular, vec![Ref::Item { item: id }]));
                }
                ids.push(id);
            }
            if select {
                d.selection = ids.clone();
            }
            let found: Vec<_> = if p.infer.unwrap_or(false) { ids.iter().flat_map(|id| attach::link_constraints(&d.s, *id, &attach::touching(&d.s, *id))).collect() } else { Vec::new() };
            let inferred = d.constrain_new(own, found);
            let mut out = changed(d, &ids, p.detail.verbose);
            out["inferred_constraints"] = json!(inferred);
            ok(out)
        })
    }

    #[tool(description = "Change an item's name, layer (or op: moves it to the first layer with that op), note, tabs (paths; null removes them), geometry, rotation (degrees, about its own centre) or (text only) font. ids instead of id gives several items the same changes in one call (one undo step), e.g. tabs on every cut part of a sheet. The old fill: true is still accepted and means op engrave.")]
    fn update_item(&self, Parameters(p): Parameters<UpdateItem>) -> ToolResult {
        let targets: Vec<u64> = p.id.into_iter().chain(p.ids.iter().copied()).collect();
        if targets.is_empty() {
            return fail("give id or ids");
        }
        if let Some(e) = p.shape.as_ref().and_then(ShapeInput::input_error).or_else(|| p.font.as_deref().and_then(text::font_error)) {
            return fail(e);
        }
        for id in &targets {
            let (is_text, is_path) = self.doc.lock().item(*id).map_or((false, false), |i| (matches!(i.shape, Shape::Text { .. }), matches!(i.shape, Shape::Path { .. })));
            let to_path = p.shape.as_ref().map_or(is_path, ShapeInput::is_path);
            if let Some(e) = p.tabs.as_ref().and_then(|t| tabs_error(t.as_ref(), to_path)) {
                return fail(if targets.len() > 1 { format!("item {id}: {e}") } else { e });
            }
            if p.font.is_some() && !is_text && !matches!(p.shape, Some(ShapeInput::Text { .. })) {
                return fail("font only applies to text items");
            }
        }
        let shape = p.shape.map(|s| s.build().1);
        self.edit_ids(&targets, |d, ids| {
            let op = if p.fill == Some(true) { Some(Op::Engrave) } else { p.op };
            let layer = match (p.layer, op) {
                (Some(l), _) if d.s.layer(l).is_none() => return fail(format!("no layer with id {l}; see list_layers")),
                (Some(l), _) => Some(l),
                (None, Some(op)) => Some(d.layer_for(op)),
                (None, None) => None,
            };
            for id in &ids {
                let item = d.item_mut(*id).unwrap();
                if let Some(n) = &p.name {
                    item.name = n.clone();
                }
                if let Some(l) = layer {
                    item.layer = l;
                }
                if let Some(n) = &p.note {
                    item.note = n.clone();
                }
                if let Some(s) = &shape {
                    item.shape = s.clone();
                    item.rotation = turn::own_rotation(&item.shape);
                }
                if let (Some(f), Shape::Text { font, .. }) = (&p.font, &mut item.shape) {
                    *font = f.clone();
                }
                if let Some(t) = &p.tabs {
                    item.tabs = *t;
                }
            }
            if let Some(a) = p.rotation
                && let Err(e) = d.set_rotation(&ids, a)
            {
                return fail(e);
            }
            ok(changed(d, &ids, p.detail.verbose))
        })
    }

    #[tool(description = "Delete items (empty ids = the selection).")]
    fn delete_items(&self, Parameters(p): Parameters<Ids>) -> ToolResult {
        self.edit_ids(&p.ids, |d, ids| {
            d.delete(&ids);
            ok(json!({"deleted": ids}))
        })
    }

    #[tool(description = "Move, rotate, scale and/or mirror items (empty ids = the selection). Order: mirror, scale, rotate around the pivot, then move by dx/dy. The pivot defaults to the centre of the items' bounding box. Each item's rotation (see get_document) adds the rotate angle; a mirror negates it; a non-uniform scale resets it to 0 unless the item's angle is a multiple of 90°. copy: true transforms copies and keeps the originals (a mirrored copy: mirror_x or mirror_y with copy).")]
    fn transform_items(&self, Parameters(p): Parameters<TransformItems>) -> ToolResult {
        self.edit_ids(&p.ids, |d, mut ids| {
            if p.copy {
                ids = d.duplicate(&ids, 0.0, 0.0);
            }
            d.transform(&ids, &p.transform);
            let mut out = changed(d, &ids, p.detail.verbose);
            out["bbox"] = json!(d.bbox(&ids));
            ok(out)
        })
    }

    #[tool(description = "Copy items, offset by dx/dy (empty ids = the selection).")]
    fn duplicate_items(&self, Parameters(p): Parameters<Duplicate>) -> ToolResult {
        self.edit_ids(&p.ids, |d, ids| {
            let new = d.duplicate(&ids, p.dx, p.dy);
            ok(changed(d, &new, p.detail.verbose))
        })
    }

    #[tool(description = "Combine paths into one compound path (empty ids = the selection). Holes stay empty when engraved. Keeps the first item's name and op.")]
    fn combine_items(&self, Parameters(p): Parameters<IdsDetail>) -> ToolResult {
        self.edit_ids(&p.ids, |d, ids| match d.combine(&ids) {
            Ok(id) => ok(changed(d, &[id], p.detail.verbose)),
            Err(e) => fail(e),
        })
    }

    #[tool(description = "Split a compound path into one item per contour.")]
    fn break_apart(&self, Parameters(p): Parameters<OneId>) -> ToolResult {
        let ids: Vec<u64> = p.id.into_iter().collect();
        self.edit_ids(&ids, |d, ids| match ids.as_slice() {
            [id] => match d.break_apart(*id) {
                Ok(new) => ok(changed(d, &new, p.detail.verbose)),
                Err(e) => fail(e),
            },
            _ => fail("give one id or select exactly one item"),
        })
    }

    #[tool(description = "Measure items (empty ids = the selection, or everything when nothing is selected): bounding box, outline length and area per item, plus the total laser path length per op. Pass from/to to measure a distance.")]
    fn measure(&self, Parameters(p): Parameters<Measure>) -> ToolResult {
        let d = self.doc.lock();
        let ids: Vec<u64> = match (p.ids.is_empty(), d.selection.is_empty()) {
            (true, true) => d.s.items.iter().map(|i| i.id).collect(),
            (true, false) => d.selection.clone(),
            _ => match d.resolve(&p.ids) {
                Ok(ids) => ids,
                Err(e) => return fail(e),
            },
        };
        let mut totals = serde_json::Map::new();
        let items: Vec<Value> = d
            .s
            .items
            .iter()
            .filter(|i| ids.contains(&i.id))
            .map(|i| {
                let m = i.shape.metrics();
                // Open engrave paths are scored, so they count as score length.
                let op = d.s.effective_op(i);
                if matches!(op, Op::Cut | Op::Score) && matches!(i.shape, Shape::Path { .. } | Shape::Text { .. }) {
                    let key = format!("{}_length", serde_json::to_value(op).unwrap().as_str().unwrap());
                    let t = totals.get(&key).and_then(Value::as_f64).unwrap_or(0.0);
                    totals.insert(key, json!(t + m.length));
                }
                if d.s.engraves_area(i) {
                    let t = totals.get("engrave_area").and_then(Value::as_f64).unwrap_or(0.0);
                    totals.insert("engrave_area".into(), json!(t + m.area.unwrap_or(0.0)));
                }
                json!({"id": i.id, "name": i.name, "layer": i.layer, "op": d.s.op(i), "metrics": m})
            })
            .collect();
        let mut out = json!({"items": items, "bbox": d.bbox(&ids), "totals": totals});
        if let (Some(a), Some(b)) = (p.from, p.to) {
            out["distance"] = json!((b[0] - a[0]).hypot(b[1] - a[1]));
            out["angle"] = json!((b[1] - a[1]).atan2(b[0] - a[0]).to_degrees());
        }
        ok(out)
    }

    #[tool(description = "Replace the document's free-form notes (shown in the GUI's notes panel; saved with the file).")]
    fn set_notes(&self, Parameters(p): Parameters<Notes>) -> ToolResult {
        self.with(|d| {
            d.checkpoint();
            d.s.notes = p.notes;
            ok(json!({"ok": true}))
        })
    }

    #[tool(description = "Set the material (canvas) size in mm.")]
    fn set_canvas(&self, Parameters(p): Parameters<Canvas>) -> ToolResult {
        if p.width <= 0.0 || p.height <= 0.0 {
            return fail("width and height must be positive");
        }
        self.with(|d| {
            d.checkpoint();
            d.s.width = p.width;
            d.s.height = p.height;
            ok(json!({"width": p.width, "height": p.height}))
        })
    }

    #[tool(description = "Import an image from a file or base64 data. It is converted to greyscale and placed as an engraved item. Returns the item.")]
    fn import_image(&self, Parameters(p): Parameters<ImportImage>) -> ToolResult {
        let bytes = match (&p.path, &p.data_base64) {
            (Some(path), _) => std::fs::read(path).map_err(anyhow::Error::from),
            (None, Some(b64)) => base64::engine::general_purpose::STANDARD.decode(b64.trim()).map_err(anyhow::Error::from),
            _ => Err(anyhow::anyhow!("give path or data_base64")),
        };
        let img = match bytes.and_then(|b| export::image::to_grey(&b)) {
            Ok(i) => i,
            Err(e) => return fail(format!("cannot import image: {e}")),
        };
        let file_name = p.path.as_deref().and_then(|s| PathBuf::from(s).file_name().map(|f| f.to_string_lossy().into_owned()));
        let name = p.name.or(file_name).unwrap_or_else(|| "image".into());
        self.with(|d| {
            d.checkpoint();
            let id = d.place_image(img, [p.x, p.y], p.width, &name);
            ok(changed(d, &[id], p.detail.verbose))
        })
    }

    #[tool(description = "Export the document as SVG in mm for laser software (red = cut, blue = score, black = engrave lines and filled areas), one group (Inkscape layer) per shown layer in laser order; hidden layers are left out.")]
    fn export_svg(&self, Parameters(p): Parameters<ExportSvg>) -> ToolResult {
        let svg = export::svg(&self.doc.lock().s, p.include_annotations);
        match std::fs::write(&p.path, svg) {
            Ok(()) => ok(json!({"path": p.path})),
            Err(e) => fail(format!("cannot write {}: {e}", p.path)),
        }
    }

    #[tool(description = "Export the document as DXF (ASCII, AutoCAD 2004, $INSUNITS = mm) for CAD programs and laser software: one DXF layer per shown layer (its name, and its colour as AutoCAD colour index plus true colour), contours as LWPOLYLINE with arcs (bulges), full circles as CIRCLE, text as its outlines. The DXF origin is the material's bottom-left corner (y up). Hidden layers, guides, dimensions and images are left out; no_output layers only with include_no_output.")]
    fn export_dxf(&self, Parameters(p): Parameters<ExportDxf>) -> ToolResult {
        let out = match export::dxf::dxf(&self.doc.lock().s, p.include_no_output) {
            Ok(o) => o,
            Err(e) => return fail(e),
        };
        match std::fs::write(&p.path, &out.bytes) {
            Ok(()) => ok(json!({"path": p.path, "layers": out.layers, "entities": out.entities, "skipped_images": out.skipped})),
            Err(e) => fail(format!("cannot write {}: {e}", p.path)),
        }
    }

    #[tool(description = "Export the document as an xTool Studio project (.xs) for the document's xTool machine and laser module: one xTool colour layer per shown layer, named after it (a colour another exported layer already has is nudged by one step per channel so layers never merge), each cut/score/engrave layer with its processing type (cut, score = vector engraving, engrave = fill) and the layer's power, speed and passes (and lines per cm). no_output layers go in as reference: on the canvas but never processed (xTool's ignoredDisplayIds); include_no_output: false leaves them out. Text goes out as outlines; hidden layers, guides and dimensions are left out; rotated or unreadable images are skipped (listed in `skipped`).")]
    fn export_xs(&self, Parameters(p): Parameters<ExportXs>) -> ToolResult {
        let state = self.doc.lock().s.clone();
        let name = PathBuf::from(&p.path).file_stem().map_or("Scriber".into(), |s| s.to_string_lossy().into_owned());
        let lib = crate::library::get().clone(); // not locked while xs renders the cover (it locks the library)
        let x = match export::xs(&state, &lib, &name, p.include_no_output.unwrap_or(true)) {
            Ok(x) => x,
            Err(e) => return fail(e.to_string()),
        };
        match std::fs::write(&p.path, &x.bytes) {
            Ok(()) => ok(json!({"path": p.path, "elements": x.elements, "layers": x.layers, "skipped": x.skipped, "notes": x.notes})),
            Err(e) => fail(format!("cannot write {}: {e}", p.path)),
        }
    }

    #[tool(description = "Render the document to PNG (preview: true shows what the laser makes). With a path it is written to that file; without, the image is returned so you can see the drawing.")]
    fn export_png(&self, Parameters(p): Parameters<ExportPng>) -> ToolResult {
        let state = self.doc.lock().s.clone();
        let dpi = export::png_dpi(&state, p.dpi, p.path.is_none());
        let png = if p.preview { export::preview_png(&state, dpi) } else { export::png(&state, dpi, p.include_annotations.unwrap_or(true)) };
        let png = match png {
            Ok(png) => png,
            Err(e) => return fail(e),
        };
        match p.path {
            Some(path) => match std::fs::write(&path, png) {
                Ok(()) => ok(json!({"path": path, "dpi": dpi})),
                Err(e) => fail(format!("cannot write {path}: {e}")),
            },
            None => Ok(CallToolResult::success(vec![ContentBlock::image(base64::engine::general_purpose::STANDARD.encode(png), "image/png")])),
        }
    }

    #[tool(description = "Undo the last change (the user's or yours).")]
    fn undo(&self) -> ToolResult {
        self.with(|d| ok(json!({"undone": d.undo()})))
    }

    #[tool(description = "Redo the last undone change.")]
    fn redo(&self) -> ToolResult {
        self.with(|d| ok(json!({"redone": d.redo()})))
    }

    #[tool(description = "Round corners with an arc (empty ids = the selection): the corner nearest `at`, or every sharp corner between straight segments. With exactly two open lines/polylines, they are extended or shortened to meet, joined into one path, and that corner is rounded (AutoCAD FILLET of two objects). With `first` and `second` (each an id and the point it was picked at), fillets any two objects as AutoCAD does: lines, arcs, circles and end segments of open polylines (lines touching end to end count as one polyline); the picks choose the kept sides and which arc is meant, lines and arcs are trimmed or extended to the arc, circles stay, two open paths become one, parallel lines get a half-circle cap, radius 0 makes a sharp corner. Returns the new and changed ids.")]
    fn fillet(&self, Parameters(p): Parameters<Fillet>) -> ToolResult {
        if let Some(picks) = two_objects(&p.first, &p.second) {
            return self.edit_objects(picks, p.detail.verbose, |d, a, b| d.fillet_objects(a, b, p.radius));
        }
        self.edit_ids(&p.ids, |d, ids| match d.fillet(&ids, p.radius, p.at) {
            Ok(()) => ok(changed(d, &existing(d, &ids), p.detail.verbose)),
            Err(e) => fail(e),
        })
    }

    #[tool(description = "Cut corners off with a straight line (empty ids = the selection): the corner nearest `at`, or every sharp corner. distance goes back along the incoming side, distance2 (default = distance) along the outgoing one. Two open lines/polylines are joined where they meet, like fillet. With `first` and `second`, chamfers two picked objects as AutoCAD does (lines, arcs and end segments of open polylines; not circles): distance from the corner along the first (along the arc for arcs), distance2 along the second; 0 and 0 makes a sharp corner. Returns the new and changed ids.")]
    fn chamfer(&self, Parameters(p): Parameters<Chamfer>) -> ToolResult {
        if let Some(picks) = two_objects(&p.first, &p.second) {
            return self.edit_objects(picks, p.detail.verbose, |d, a, b| d.chamfer_objects(a, b, p.distance, p.distance2.unwrap_or(p.distance)));
        }
        self.edit_ids(&p.ids, |d, ids| match d.chamfer(&ids, p.distance, p.distance2.unwrap_or(p.distance), p.at) {
            Ok(()) => ok(changed(d, &existing(d, &ids), p.detail.verbose)),
            Err(e) => fail(e),
        })
    }

    #[tool(description = "Add offset copies of paths (empty ids = the selection), keeping the originals. Positive distance = outward for closed shapes (their holes shrink), to the left on screen for open ones. For laser kerf compensation of a part, offset by half the kerf and cut the copy.")]
    fn offset(&self, Parameters(p): Parameters<Offset>) -> ToolResult {
        self.edit_ids(&p.ids, |d, ids| match d.offset(&ids, p.distance) {
            Ok(new) => {
                let mut out = changed(d, &new, p.detail.verbose);
                out["bbox"] = json!(d.bbox(&new));
                ok(out)
            }
            Err(e) => fail(e),
        })
    }

    #[tool(description = "Union, difference or intersection of two or more closed paths (empty ids = the selection). Difference subtracts the others from the first id. The result replaces the first item, keeping its name, layer and so its op (the other items' layers do not matter: a no-output cutter subtracted from a cut part leaves a cut part); holes become contours of a compound path; the other items are deleted. Returns the result compactly (verbose: true for its geometry).")]
    fn boolean(&self, Parameters(p): Parameters<BooleanItems>) -> ToolResult {
        self.edit_ids(&p.ids, |d, ids| match d.boolean(&ids, p.operation) {
            Ok(id) => ok(changed(d, &[id], p.detail.verbose)),
            Err(e) => fail(e),
        })
    }

    #[tool(description = "Copy items into a grid (empty ids = the selection): rows × columns in total, the original being the top-left cell, dx mm between columns and dy between rows.")]
    fn array_rectangular(&self, Parameters(p): Parameters<ArrayRect>) -> ToolResult {
        self.edit_ids(&p.ids, |d, ids| match d.array_rectangular(&ids, p.rows, p.columns, p.dx, p.dy) {
            Ok(new) => {
                ok(changed(d, &new, p.detail.verbose))
            }
            Err(e) => fail(e),
        })
    }

    #[tool(description = "Copy items around a centre (empty ids = the selection): count items in total spread over angle degrees (default 360 = evenly round, positive = clockwise). rotate (default true) turns each copy; false keeps its orientation.")]
    fn array_polar(&self, Parameters(p): Parameters<ArrayPolar>) -> ToolResult {
        self.edit_ids(&p.ids, |d, ids| match d.array_polar(&ids, p.count, p.centre, p.angle.unwrap_or(360.0), p.rotate.unwrap_or(true)) {
            Ok(new) => {
                ok(changed(d, &new, p.detail.verbose))
            }
            Err(e) => fail(e),
        })
    }

    #[tool(description = "Trim a path (AutoCAD TRIM): the piece around `at` is removed back to the nearest crossings with the cutting edges (default: every other path). An open line keeps the parts on either side; a closed shape needs two crossings and becomes open. An item with nothing left is deleted. Constraints on the item follow what is left (a trimmed circle's tangents move to the arc), and each new end stays on its cutting edge unless constrain is false.")]
    fn trim(&self, Parameters(p): Parameters<Trim>) -> ToolResult {
        let ids: Vec<u64> = p.id.into_iter().collect();
        self.edit_ids(&ids, |d, ids| match ids.as_slice() {
            [id] => match d.trim(*id, p.at, &p.edges, p.constrain.unwrap_or(true)) {
                Ok(()) => ok(changed(d, &[*id], p.detail.verbose)),
                Err(e) => fail(e),
            },
            _ => fail("give one id or select exactly one item"),
        })
    }

    #[tool(description = "Import a DXF file (ASCII or binary, R12 to 2018). LINE, ARC, CIRCLE, LWPOLYLINE/POLYLINE (arcs stay arcs), ELLIPSE and SPLINE (fitted as arcs within tolerance), TEXT/MTEXT (text items in the default font) and INSERT (blocks, nested, arrays) come in; POINT, HATCH, DIMENSION and the like are left out (listed in skipped). Units follow $INSUNITS (no units = mm); the DXF origin goes to the material's bottom-left corner unless x/y place the drawing's top-left corner. Lines and arcs touching end to end are joined, closed contours inside one another become one compound path. Each DXF layer (or layer and colour, named \"name #rrggbb\", when a layer has several colours) goes on a Scriber layer of that name with the op from layers, else guessed: a name saying cut/score/engrave/no output, else its colour (red cut, blue score, black/dark grey engrave, grey no_output, white and others cut); layers turned off in the DXF are skipped unless named. Returns ids, bbox, units, layers (name, colour, op or skip, items) and skipped.")]
    fn import_dxf(&self, Parameters(p): Parameters<ImportDxf>) -> ToolResult {
        let bytes = match std::fs::read(&p.path) {
            Ok(b) => b,
            Err(e) => return fail(format!("cannot read {}: {e}", p.path)),
        };
        let ops: BTreeMap<String, Option<Op>> = p
            .layers
            .iter()
            .map(|(name, op)| {
                let op = match op {
                    DxfLayerOp::Cut => Some(Op::Cut),
                    DxfLayerOp::Score => Some(Op::Score),
                    DxfLayerOp::Engrave => Some(Op::Engrave),
                    DxfLayerOp::NoOutput => Some(Op::NoOutput),
                    DxfLayerOp::Skip => None,
                };
                (name.clone(), op)
            })
            .collect();
        let at = (p.x.is_some() || p.y.is_some()).then(|| [p.x.unwrap_or(0.0), p.y.unwrap_or(0.0)]);
        self.with(|d| {
            let dxf = match export::dxf::import::read(&bytes, d.s.height, p.tolerance.unwrap_or(0.01)) {
                Ok(x) => x,
                Err(e) => return fail(e),
            };
            let before = d.s.clone();
            match d.import_dxf(&dxf, &ops, at) {
                Ok(ids) => {
                    d.push_undo(before);
                    let layers: Vec<Value> = dxf
                        .groups
                        .iter()
                        .map(|g| {
                            let op = ops.get(&g.name).copied().unwrap_or(g.guess);
                            let [r, gr, b] = g.rgb;
                            json!({"name": g.name, "colour": format!("#{r:02x}{gr:02x}{b:02x}"), "op": op.map_or(json!("skip"), |o| json!(o)), "items": g.shapes.len()})
                        })
                        .collect();
                    let mut out = changed(d, &ids, p.detail.verbose);
                    out["bbox"] = json!(d.bbox(&ids));
                    out["units"] = json!(dxf.units);
                    out["layers"] = json!(layers);
                    out["skipped"] = json!(dxf.skipped);
                    ok(out)
                }
                Err(e) => fail(e),
            }
        })
    }

    #[tool(description = "Import an SVG file (path) or SVG text/base64 (data). Each path becomes an item (subpaths stay one compound path), curves become arcs, text becomes outlines and raster images greyscale images. Stroke colour sets the op: red = cut, blue = score, black/dark = engrave, grey or green = no_output, other colours = cut. A fill on a closed path means engrave the area, except a grey or green fill (no_output); a path with both a fill and a stroke becomes two items (the fill's op, then the stroke's) unless both give the same op. A path with neither fill nor stroke (or a fully transparent fill) comes in as no_output, handy as a boolean cutter. Each item goes on the current layer when that has its op, else on the first layer with it. Units in the file (mm, cm, in) are honoured; plain numbers are px at 96 per inch. tabs gives every cut path the same tabs. Returns ids and items (compact, verbose: true for geometry), each with svg_id (the element's id, empty when it has none) and element (index of the SVG path/image in document order; one element can give two items).")]
    fn import_svg(&self, Parameters(p): Parameters<ImportSvg>) -> ToolResult {
        let bytes = match (&p.path, &p.data) {
            (Some(path), _) => std::fs::read(path).map_err(|e| format!("cannot read {path}: {e}")),
            (None, Some(d)) if d.trim_start().starts_with('<') => Ok(d.clone().into_bytes()),
            (None, Some(d)) => base64::engine::general_purpose::STANDARD.decode(d.trim()).map_err(|e| format!("data is neither SVG text nor base64: {e}")),
            _ => Err("give path or data".into()),
        };
        let bytes = match bytes {
            Ok(b) => b,
            Err(e) => return fail(e),
        };
        let defaults = export::svg_import::ImportOptions::default();
        let opts = export::svg_import::ImportOptions {
            x: p.x,
            y: p.y,
            width: p.width,
            scale: p.scale.unwrap_or(defaults.scale),
            tolerance: p.tolerance.unwrap_or(defaults.tolerance),
            dir: p.path.as_deref().and_then(|f| PathBuf::from(f).parent().map(PathBuf::from)),
        };
        if let Some(e) = p.tabs.as_ref().and_then(Tabs::error) {
            return fail(e);
        }
        self.with(|d| {
            let before = d.s.clone();
            match d.import_svg_sources(&bytes, &opts) {
                Ok(new) => {
                    d.push_undo(before);
                    let ids: Vec<u64> = new.iter().map(|(id, _)| *id).collect();
                    if let Some(t) = &p.tabs {
                        let cut: Vec<u64> = ids.iter().copied().filter(|id| d.item(*id).is_some_and(|i| matches!(i.shape, Shape::Path { .. }) && d.s.effective_op(i) == Op::Cut)).collect();
                        for id in cut {
                            d.item_mut(id).unwrap().tabs = Some(*t);
                        }
                    }
                    let items: Vec<Value> = new
                        .iter()
                        .map(|(id, src)| {
                            let mut v = reply::item(d, d.item(*id).unwrap(), p.detail.verbose);
                            v["svg_id"] = json!(src.svg_id);
                            v["element"] = json!(src.element);
                            v
                        })
                        .collect();
                    ok(json!({"ids": ids, "bbox": d.bbox(&ids), "items": items}))
                }
                Err(e) => fail(e),
            }
        })
    }
}

/// The two picks of the two-object fillet/chamfer form: (id, point) each.
type Picks = [(u64, [f64; 2]); 2];

/// Both picks of the two-object fillet/chamfer form, None when neither is given.
fn two_objects(first: &Option<ObjectPick>, second: &Option<ObjectPick>) -> Option<Result<Picks, &'static str>> {
    match (first, second) {
        (None, None) => None,
        (Some(a), Some(b)) => Some(Ok([(a.id, a.at), (b.id, b.at)])),
        _ => Some(Err("give both first and second, or neither")),
    }
}

/// The ids that still exist (fillet and chamfer may merge two items into one).
fn existing(d: &Document, ids: &[u64]) -> Vec<u64> {
    ids.iter().copied().filter(|id| d.item(*id).is_some()).collect()
}

#[cfg(test)]
mod tests;

#[tool_handler(router = self.tool_router)]
impl ServerHandler for Server {
    // The document routing (see `documents`): resolve `document`, add it to the schemas.
    async fn call_tool(&self, request: rmcp::model::CallToolRequestParams, context: rmcp::service::RequestContext<rmcp::RoleServer>) -> Result<rmcp::model::CallToolResponse, McpError> {
        self.call(request, context).await
    }

    async fn list_tools(&self, _request: Option<rmcp::model::PaginatedRequestParams>, context: rmcp::service::RequestContext<rmcp::RoleServer>) -> Result<rmcp::model::ListToolsResult, McpError> {
        Ok(self.list(&context))
    }

    fn get_tool(&self, name: &str) -> Option<rmcp::model::Tool> {
        self.tool_router.get(name).cloned().map(documents::with_document)
    }

    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("scriber", env!("CARGO_PKG_VERSION")))
            .with_instructions(INSTRUCTIONS)
    }
}
