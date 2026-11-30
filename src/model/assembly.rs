//! The 3D assembly: flat parts made of 2D items, extruded to the material's thickness and placed in
//! space, so a project (a box, a stand, a lamp) can be seen put together. The 2D drawing stays the
//! source: a part refers to items, so editing them changes the part.
//!
//! Each part has its own frame. Its items lie flat in the XY plane as they look from above on the
//! canvas: x to the right, y up the screen (2D y grows down, so it is flipped), with the origin at
//! the bottom-left corner of the outline's bounding box; the material goes from z = 0 to z = thickness
//! and the face at z = thickness is the one the laser marks. The part is turned by `rotation`
//! (degrees about X, then Y, then Z, right-handed: positive is counter-clockwise looking from the
//! axis' positive end) around that origin, then moved to `position`. World Z points up.

mod check;
mod faces;
mod mates;

pub use check::Report;
pub use faces::FaceRef;
pub use mates::{FaceOn, Mate, MateKind, describe};

use super::layer::Back;
use super::{Document, Item, Op, Point, Shape, State, geom};
use crate::library::Library;
use rmcp::schemars::{self, JsonSchema};
use serde::{Deserialize, Serialize};

pub type V3 = [f64; 3];

/// Thickness of a part when the document has no material (mm).
pub const DEFAULT_THICKNESS: f64 = 3.0;
/// Space left between parts placed side by side (mm).
const GAP: f64 = 10.0;
/// How closely curves are followed in 3D (mm).
const TOL: f64 = 0.1;
/// A wall corner sharper than this (degrees) gets an edge line.
const CREASE: f64 = 25.0;

/// One flat part of the assembly.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Part {
    pub id: u64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// The 2D items it is made of: cut lines give its outline and holes (even-odd), engraved areas
    /// and scored lines are drawn on its top face. Without cut items every closed shape is the outline.
    pub items: Vec<u64>,
    /// Material thickness in mm; missing = the document material's thickness (else 3 mm).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thickness: Option<f64>,
    /// Where the part's origin is, in mm.
    #[serde(default)]
    pub position: V3,
    /// Degrees about X, then Y, then Z (right-handed, around the part's origin).
    #[serde(default)]
    pub rotation: V3,
    /// Colour [r, g, b]; missing = the material's colour (wood when it has none).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<[u8; 3]>,
    /// Mates never move it (as Inventor's grounded part). The first part is grounded.
    #[serde(default, skip_serializing_if = "is_false")]
    pub grounded: bool,
    /// How solid it looks in 3D, 0.05 to 1; missing = 1. See-through parts show what is behind them
    /// (pictures for assembly instructions) and cast no shadow.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opacity: Option<f64>,
}

fn is_false(b: &bool) -> bool {
    !b
}

/// A part's geometry in world coordinates (mm), ready to draw.
#[derive(Clone, Debug, Default)]
pub struct Solid {
    pub part: u64,
    /// The material: top, bottom and walls.
    pub faces: Vec<[V3; 3]>,
    /// Engraved areas on the top face.
    pub marks: Vec<[V3; 3]>,
    /// Outline edges (top and bottom loops, sharp wall corners).
    pub edges: Vec<[V3; 2]>,
    /// Scored lines on the top face.
    pub scores: Vec<[V3; 2]>,
    /// The sheet's normal (local +Z): faces across it are the top and bottom, faces along it the
    /// cut walls.
    pub up: V3,
    /// Where a world point lies on the sheet it was cut from (mm, as in 2D): x = a · p + d for
    /// row [a0, a1, a2, d], y likewise, and the third row its height in the material from the
    /// bottom face (for the material's texture).
    pub to_sheet: [[f64; 4]; 3],
    /// How thick it is (mm).
    pub thickness: f64,
}

impl Solid {
    /// The sheet point (mm) of world point `p`, and its height in the material from the bottom face.
    pub fn sheet(&self, p: V3) -> [f64; 3] {
        self.to_sheet.map(|r| r[0] * p[0] + r[1] * p[1] + r[2] * p[2] + r[3])
    }

    /// Move it by `d` (keeping where its points lie on the sheet).
    pub fn shift(&mut self, d: V3) {
        let add = |p: &mut V3| (0..3).for_each(|k| p[k] += d[k]);
        self.faces.iter_mut().chain(self.marks.iter_mut()).flatten().for_each(add);
        self.edges.iter_mut().chain(self.scores.iter_mut()).flatten().for_each(add);
        for r in &mut self.to_sheet {
            r[3] -= r[0] * d[0] + r[1] * d[1] + r[2] * d[2];
        }
    }
}

/// See `State::solid_key`.
pub type SolidKey = (u64, u64, Vec<(Item, Op, bool, Back)>);

impl Solid {
    /// This local geometry turned and moved to where `part` is.
    pub fn placed(&self, part: &Part) -> Solid {
        let (m, at) = (part.matrix(), part.position);
        let place = |p: &V3| {
            let r = mul(&m, *p);
            [r[0] + at[0], r[1] + at[1], r[2] + at[2]]
        };
        Solid {
            part: part.id,
            faces: self.faces.iter().map(|t| t.each_ref().map(place)).collect(),
            marks: self.marks.iter().map(|t| t.each_ref().map(place)).collect(),
            edges: self.edges.iter().map(|l| l.each_ref().map(place)).collect(),
            scores: self
                .scores
                .iter()
                .map(|l| l.each_ref().map(place))
                .collect(),
            up: mul(&m, self.up),
            // world = M · local + at, so local = Mᵀ · (world - at): a row a becomes M · a.
            to_sheet: self.to_sheet.map(|r| {
                let a = mul(&m, [r[0], r[1], r[2]]);
                [a[0], a[1], a[2], r[3] - (a[0] * at[0] + a[1] * at[1] + a[2] * at[2])]
            }),
            thickness: self.thickness,
        }
    }
}

impl Part {
    /// Rotation matrix (rows) for `rotation`: Rz · Ry · Rx.
    pub fn matrix(&self) -> [V3; 3] {
        rotation_matrix(self.rotation)
    }

    /// A local point in world coordinates.
    pub fn place(&self, p: V3) -> V3 {
        let m = self.matrix();
        let r = mul(&m, p);
        [
            r[0] + self.position[0],
            r[1] + self.position[1],
            r[2] + self.position[2],
        ]
    }
}

impl Part {
    /// Turn the part `degrees` about the world axis `axis` (0 = X, 1 = Y, 2 = Z) through `centre`.
    pub fn turn(&mut self, axis: usize, degrees: f64, centre: V3) {
        let mut a = [0.0; 3];
        a[axis] = degrees;
        let t = rotation_matrix(a);
        let m = self.matrix();
        let tm = [0, 1, 2].map(|r| [0, 1, 2].map(|c| (0..3).map(|k| t[r][k] * m[k][c]).sum()));
        self.rotation = euler(&tm);
        let p = mul(&t, [0, 1, 2].map(|k| self.position[k] - centre[k]));
        self.position = [0, 1, 2].map(|k| tidy(p[k] + centre[k]));
    }
}

/// The angles [rx, ry, rz] of a rotation matrix (the inverse of `rotation_matrix`), in -180..180.
pub fn euler(m: &[V3; 3]) -> V3 {
    let ry = (-m[2][0]).clamp(-1.0, 1.0).asin();
    let (rx, rz) = if ry.cos() > 1e-9 {
        (m[2][1].atan2(m[2][2]), m[1][0].atan2(m[0][0]))
    } else {
        // Straight up or down: X and Z turn about the same axis; put it all in X.
        ((m[0][1] * ry.sin()).atan2(m[1][1]), 0.0)
    };
    [rx, ry, rz].map(|a| tidy(a.to_degrees()))
}

/// Drop floating-point dust (89.99999999 → 90, -0 → 0).
fn tidy(v: f64) -> f64 {
    let r = (v * 1e6).round() / 1e6;
    if r == 0.0 { 0.0 } else { r }
}

pub fn rotation_matrix([rx, ry, rz]: V3) -> [V3; 3] {
    let (sx, cx) = rx.to_radians().sin_cos();
    let (sy, cy) = ry.to_radians().sin_cos();
    let (sz, cz) = rz.to_radians().sin_cos();
    // Rz * Ry * Rx
    [
        [cz * cy, cz * sy * sx - sz * cx, cz * sy * cx + sz * sx],
        [sz * cy, sz * sy * sx + cz * cx, sz * sy * cx - cz * sx],
        [-sy, cy * sx, cy * cx],
    ]
}

pub fn mul(m: &[V3; 3], p: V3) -> V3 {
    [0, 1, 2].map(|r| m[r][0] * p[0] + m[r][1] * p[1] + m[r][2] * p[2])
}

/// Which of a part's items make the material and which only mark its face.
struct Split<'a> {
    body: Vec<&'a Item>,
    engrave: Vec<&'a Item>,
    score: Vec<&'a Item>,
    /// Engraved and scored on the bottom face (items on a back-side layer), with how the part was
    /// turned over for them.
    back_engrave: Vec<(&'a Item, Back)>,
    back_score: Vec<(&'a Item, Back)>,
}

fn split<'a>(s: &'a State, part: &Part) -> Split<'a> {
    let all: Vec<&Item> = part
        .items
        .iter()
        .filter_map(|id| s.items.iter().find(|i| i.id == *id))
        .collect();
    let items: Vec<&Item> = all.iter().copied().filter(|i| s.visible(i)).collect();
    let solid = |i: &&Item| i.shape.has_area() && !matches!(i.shape, Shape::Image { .. });
    let mut cut: Vec<&Item> = items
        .iter()
        .copied()
        .filter(|i| s.effective_op(i) == Op::Cut)
        .filter(solid)
        .collect();
    if cut.is_empty() {
        cut = items
            .iter()
            .copied()
            .filter(|i| s.effective_op(i) != Op::NoOutput)
            .filter(solid)
            .collect();
    }
    if cut.is_empty() {
        // Shapes that are never lasered still make a part: bought parts such as a dowel (a circle
        // on the No output layer or a hidden one, as thick as the dowel is long).
        cut = all.iter().copied().filter(solid).collect();
    }
    let rest = items
        .iter()
        .copied()
        .filter(|i| !cut.iter().any(|c| c.id == i.id));
    let (mut engrave, mut score, mut back_engrave, mut back_score) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for i in rest {
        let back = s.on_back(i);
        match (s.effective_op(i), back) {
            (Op::Engrave, Back::Front) if !matches!(i.shape, Shape::Image { .. }) => engrave.push(i),
            (Op::Engrave, _) if !matches!(i.shape, Shape::Image { .. }) => back_engrave.push((i, back)),
            (Op::Score | Op::Cut, Back::Front) => score.push(i),
            (Op::Score | Op::Cut, _) => back_score.push((i, back)),
            _ => {}
        }
    }
    Split {
        body: cut,
        engrave,
        score,
        back_engrave,
        back_score,
    }
}

/// An item's closed contours.
fn closed(i: &Item) -> Vec<geom::Contour> {
    i.shape.laser_contours().iter().filter(|c| c.closed).cloned().collect()
}

/// Closed outlines of items as point loops (the repeated end point dropped).
fn loops(items: &[&Item]) -> Vec<Vec<Point>> {
    flat_loops(items.iter().flat_map(|i| closed(i)))
}

/// The engraved areas (each item's closed contours) that lie on the material: together, cut by
/// the body's outline and holes.
fn marks(engrave: Vec<Vec<geom::Contour>>, body: Vec<geom::Contour>) -> Vec<Vec<Point>> {
    if engrave.is_empty() {
        return Vec::new();
    }
    use super::ops::{BoolOp, boolean};
    let engraved = boolean(BoolOp::Union, &engrave);
    flat_loops(boolean(BoolOp::Intersection, &[engraved, body]).into_iter())
}

fn flat_loops(contours: impl Iterator<Item = geom::Contour>) -> Vec<Vec<Point>> {
    contours
        .map(|c| c.flatten(TOL))
        .map(|mut l| {
            if l.len() > 1 && l.first() == l.last() {
                l.pop();
            }
            l
        })
        .filter(|l| l.len() >= 3)
        .collect()
}

/// The 2D bounding box of the part's outline ([x, y, w, h]), which sets its local origin.
pub fn outline_bbox(s: &State, part: &Part) -> Option<geom::BBox> {
    let body = split(s, part).body;
    let boxes: Vec<geom::BBox> = body
        .iter()
        .flat_map(|i| {
            i.shape
                .laser_contours()
                .iter()
                .filter(|c| c.closed)
                .map(|c| c.bbox())
                .collect::<Vec<_>>()
        })
        .collect();
    geom::union(&boxes)
}

impl State {
    pub fn part(&self, id: u64) -> Option<&Part> {
        self.parts.iter().find(|p| p.id == id)
    }

    pub fn part_mut(&mut self, id: u64) -> Option<&mut Part> {
        self.parts.iter_mut().find(|p| p.id == id)
    }

    /// The thickness a part is made with: its own, else the document material's, else 3 mm.
    pub fn part_thickness(&self, part: &Part, lib: &Library) -> f64 {
        part.thickness
            .or_else(|| {
                self.material
                    .as_deref()
                    .and_then(|m| lib.material(m))
                    .map(|m| m.thickness)
                    .filter(|t| *t > 0.0)
            })
            .unwrap_or(DEFAULT_THICKNESS)
    }

    /// What a part's shape depends on, apart from where it is: when this is unchanged,
    /// `local_solid` gives the same, and only the placement needs redoing.
    pub fn solid_key(&self, part: &Part, lib: &Library) -> SolidKey {
        let items = part
            .items
            .iter()
            .filter_map(|id| self.items.iter().find(|i| i.id == *id))
            .map(|i| (i.clone(), self.effective_op(i), self.visible(i), self.on_back(i)))
            .collect();
        // The sheet's width: a back turned over with the whole sheet is mirrored about its middle.
        (self.part_thickness(part, lib).to_bits(), self.width.to_bits(), items)
    }

    /// The part's geometry in its own frame (see the module comment); empty when its items enclose
    /// no area. `Solid::placed` puts it where the part is.
    pub fn local_solid(&self, part: &Part, lib: &Library) -> Solid {
        let t = self.part_thickness(part, lib);
        let sp = split(self, part);
        let mut out = Solid {
            part: part.id,
            up: [0.0, 0.0, 1.0],
            ..Solid::default()
        };
        let Some([bx, by, bw, bh]) = outline_bbox(self, part) else {
            return out;
        };
        // local (x, y) = (sheet x - bx, by + bh - sheet y)
        out.to_sheet = [[1.0, 0.0, 0.0, bx], [0.0, -1.0, 0.0, by + bh], [0.0, 0.0, 1.0, 0.0]];
        out.thickness = t;
        let local = |p: Point, z: f64| [p[0] - bx, by + bh - p[1], z];
        let body = loops(&sp.body);
        if let Some((v, idx)) = geom::tessellate(&body) {
            for tri in idx.chunks(3) {
                let p = |k: usize| [v[tri[k] as usize][0] as f64, v[tri[k] as usize][1] as f64];
                out.faces
                    .push([local(p(0), t), local(p(1), t), local(p(2), t)]);
                out.faces
                    .push([local(p(0), 0.0), local(p(2), 0.0), local(p(1), 0.0)]);
            }
        }
        for l in &body {
            let n = l.len();
            for k in 0..n {
                let (a, b) = (l[k], l[(k + 1) % n]);
                let [a0, b0, a1, b1] = [local(a, 0.0), local(b, 0.0), local(a, t), local(b, t)];
                out.faces.push([a0, b0, b1]);
                out.faces.push([a0, b1, a1]);
                out.edges.push([a0, b0]);
                out.edges.push([a1, b1]);
                let prev = l[(k + n - 1) % n];
                if turn(prev, a, b) > CREASE {
                    out.edges.push([a0, a1]);
                }
            }
        }
        // Marks sit on the top face; the renderer draws them in front of it. Only where there is
        // material: a hole cut through an engraved area stays open.
        let body: Vec<geom::Contour> = sp.body.iter().flat_map(|i| closed(i)).collect();
        let front = |i: &&Item| i.shape.laser_contours().into_owned();
        // The back side is drawn as the laser engraves it with the sheet as a jig: the part turned
        // over left to right in its hole, or the whole sheet turned over. Mirrored back about the
        // part's or the sheet's upright middle line, it lies on the bottom face.
        let flip = geom::Transform { mirror_x: true, ..Default::default() };
        let back = |(i, how): &(&Item, Back)| -> Vec<geom::Contour> {
            let mid = if *how == Back::Sheet { self.width / 2.0 } else { bx + bw / 2.0 };
            i.shape.laser_contours().iter().map(|c| c.transformed(&flip, [mid, by])).collect()
        };
        let front_engrave: Vec<Vec<geom::Contour>> = sp.engrave.iter().map(front).collect();
        let back_engrave: Vec<Vec<geom::Contour>> = sp.back_engrave.iter().map(back).collect();
        for (areas, at) in [(front_engrave, t), (back_engrave, 0.0)] {
            let areas = areas.into_iter().map(|cs| cs.into_iter().filter(|c| c.closed).collect()).collect();
            if let Some((v, idx)) = geom::tessellate(&marks(areas, body.clone())) {
                for tri in idx.chunks(3) {
                    let p = |k: usize| [v[tri[k] as usize][0] as f64, v[tri[k] as usize][1] as f64];
                    out.marks.push([local(p(0), at), local(p(1), at), local(p(2), at)]);
                }
            }
        }
        let lines = [(sp.score.iter().flat_map(front).collect::<Vec<_>>(), t), (sp.back_score.iter().flat_map(back).collect(), 0.0)];
        for (contours, at) in lines {
            for c in &contours {
                for w in c.flatten(TOL).windows(2) {
                    out.scores.push([local(w[0], at), local(w[1], at)]);
                }
            }
        }
        out
    }

    /// The part's box in world coordinates: [min, max]; None when it has no outline.
    pub fn part_bounds(&self, part: &Part, lib: &Library) -> Option<[V3; 2]> {
        let [_, _, w, h] = outline_bbox(self, part)?;
        let t = self.part_thickness(part, lib);
        let corners = (0..8).map(|k| {
            part.place([
                if k & 1 == 0 { 0.0 } else { w },
                if k & 2 == 0 { 0.0 } else { h },
                if k & 4 == 0 { 0.0 } else { t },
            ])
        });
        Some(bounds(corners))
    }

    /// The box around every part, [min, max]; None without parts.
    pub fn assembly_bounds(&self, lib: &Library) -> Option<[V3; 2]> {
        let boxes: Vec<[V3; 2]> = self
            .parts
            .iter()
            .filter_map(|p| self.part_bounds(p, lib))
            .collect();
        (!boxes.is_empty()).then(|| bounds(boxes.iter().flatten().copied()))
    }
}

/// How far the direction turns at `b` going a → b → c, in degrees (0 = straight on).
fn turn(a: Point, b: Point, c: Point) -> f64 {
    let (u, v) = ([b[0] - a[0], b[1] - a[1]], [c[0] - b[0], c[1] - b[1]]);
    let cross = u[0] * v[1] - u[1] * v[0];
    let dot = u[0] * v[0] + u[1] * v[1];
    cross.atan2(dot).abs().to_degrees()
}

pub fn bounds(points: impl Iterator<Item = V3>) -> [V3; 2] {
    points.fold([[f64::MAX; 3], [f64::MIN; 3]], |[lo, hi], p| {
        [
            [0, 1, 2].map(|k| lo[k].min(p[k])),
            [0, 1, 2].map(|k| hi[k].max(p[k])),
        ]
    })
}

impl Document {
    /// Add a part made of `items`, set down on the floor beside the other parts. Returns its id.
    /// Callers checkpoint first.
    pub fn add_part(&mut self, name: &str, items: Vec<u64>, lib: &Library) -> Result<u64, String> {
        let items = self.resolve(&items)?;
        if items.is_empty() {
            return Err("a part needs at least one item".into());
        }
        let id = self.new_id();
        let mut part = Part {
            id,
            name: name.into(),
            items,
            thickness: None,
            position: [0.0; 3],
            rotation: [0.0; 3],
            color: None,
            grounded: self.s.parts.is_empty(),
            opacity: None,
        };
        if outline_bbox(&self.s, &part).is_none() {
            return Err(
                "these items enclose no area: a part needs a closed shape (a cut outline)".into(),
            );
        }
        if let Some([_, hi]) = self.s.assembly_bounds(lib) {
            part.position[0] = (hi[0] + GAP).ceil();
        }
        self.s.parts.push(part);
        self.touch();
        Ok(id)
    }

    /// Remove parts (their items stay in the drawing). Callers checkpoint first.
    pub fn delete_parts(&mut self, ids: &[u64]) {
        self.s.parts.retain(|p| !ids.contains(&p.id));
        self.mates_forget(ids);
        self.touch();
    }

    /// Items are gone: parts forget them, and parts left with nothing are removed.
    pub(super) fn parts_forget(&mut self, ids: &[u64]) {
        for p in &mut self.s.parts {
            p.items.retain(|i| !ids.contains(i));
        }
        let gone: Vec<u64> = self
            .s
            .parts
            .iter()
            .filter(|p| p.items.is_empty())
            .map(|p| p.id)
            .collect();
        self.s.parts.retain(|p| !p.items.is_empty());
        self.mates_forget(&gone);
    }

    /// Item `old` was replaced by `new` (break apart): parts that had it get the new ones.
    pub(super) fn parts_replace(&mut self, old: u64, new: &[u64]) {
        for p in self.s.parts.iter_mut().filter(|p| p.items.contains(&old)) {
            p.items.extend_from_slice(new);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Contour;

    fn near(a: V3, b: V3) -> bool {
        (0..3).all(|k| (a[k] - b[k]).abs() < 1e-9)
    }

    #[test]
    fn a_panel_with_a_hole_is_extruded_and_placed() {
        let lib = Library::default();
        let mut d = Document::new(200.0, 200.0);
        let plate = d.add(
            "plate",
            Op::Cut,
            Shape::path(Contour::rect(10.0, 20.0, 40.0, 30.0, 0.0)),
        );
        let hole = d.add(
            "hole",
            Op::Cut,
            Shape::path(Contour::rect(20.0, 30.0, 10.0, 10.0, 0.0)),
        );
        let logo = d.add(
            "logo",
            Op::Engrave,
            Shape::path(Contour::rect(35.0, 25.0, 5.0, 5.0, 0.0)),
        );
        // An engraved band partly over the hole: the hole stays open (80 of its 200 mm²).
        let band = d.add(
            "band",
            Op::Engrave,
            Shape::path(Contour::rect(12.0, 28.0, 20.0, 10.0, 0.0)),
        );
        // Engraved on the back, as drawn for the part turned over left to right in its hole.
        let back = d.add_layer("Back", Op::Engrave);
        d.s.layer_mut(back).unwrap().back = Back::Part;
        let mark = d.add_to(back, "back", Shape::path(Contour::rect(12.0, 25.0, 5.0, 5.0, 0.0)));
        // And on a layer for the whole sheet turned over: drawn mirrored about the sheet's middle
        // (x = 100), where the part lies on the turned sheet.
        let sheet = d.add_layer("Back of sheet", Op::Engrave);
        d.s.layer_mut(sheet).unwrap().back = Back::Sheet;
        let mark2 = d.add_to(sheet, "back", Shape::path(Contour::rect(180.0, 25.0, 5.0, 5.0, 0.0)));
        let id = d.add_part("side", vec![plate, hole, logo, band, mark, mark2], &lib).unwrap();
        let part = d.s.part(id).unwrap().clone();
        assert_eq!(d.s.part_thickness(&part, &lib), DEFAULT_THICKNESS);
        let solid = d.s.local_solid(&part, &lib).placed(&part);
        // Top and bottom faces (area 1200 - 100 each) and walls round both loops.
        let area: f64 = solid.faces.iter().map(tri_area).sum();
        let walls = (140.0 + 40.0) * 3.0;
        assert!((area - (2.0 * 1100.0 + walls)).abs() < 1e-6, "{area}");
        let (top, under): (Vec<_>, Vec<_>) = solid.marks.iter().partition(|t| t[0][2] > 0.0);
        let marks: f64 = top.iter().copied().map(tri_area).sum();
        assert!((marks - (25.0 + 120.0)).abs() < 1e-6, "{marks}");
        // On the bottom face, mirrored: 2D x 12..17 is x 43..48 on the part turned back over.
        let (a, b): (Vec<&[V3; 3]>, Vec<&[V3; 3]>) = under.iter().partition(|t| t.iter().all(|p| p[0] > 20.0));
        let a = bounds(a.iter().flat_map(|t| t.iter().copied()));
        assert!(near(a[0], [33.0, 20.0, 0.0]) && near(a[1], [38.0, 25.0, 0.0]), "{a:?}");
        // 2D x 180..185 on the turned sheet is x 15..20 on the part.
        let b = bounds(b.iter().flat_map(|t| t.iter().copied()));
        assert!(near(b[0], [5.0, 20.0, 0.0]) && near(b[1], [10.0, 25.0, 0.0]), "{b:?}");
        // The 2D top-left corner (10, 20) is local (0, 30): y flips, origin bottom-left.
        assert_eq!(
            d.s.part_bounds(&part, &lib).unwrap(),
            [[0.0, 0.0, 0.0], [40.0, 30.0, 3.0]]
        );

        // Standing it up (90° about X) puts its height along Z and its thickness along -Y.
        d.s.part_mut(id).unwrap().rotation = [90.0, 0.0, 0.0];
        d.s.part_mut(id).unwrap().position = [5.0, 0.0, 0.0];
        let part = d.s.part(id).unwrap();
        let [lo, hi] = d.s.part_bounds(part, &lib).unwrap();
        assert!(
            near(lo, [5.0, -3.0, 0.0]) && near(hi, [45.0, 0.0, 30.0]),
            "{lo:?} {hi:?}"
        );
    }

    #[test]
    fn parts_follow_their_items() {
        let lib = Library::default();
        let mut d = Document::new(200.0, 200.0);
        let a = d.add(
            "a",
            Op::Cut,
            Shape::path(Contour::rect(0.0, 0.0, 10.0, 10.0, 0.0)),
        );
        let b = d.add(
            "b",
            Op::Cut,
            Shape::path(Contour::rect(0.0, 0.0, 20.0, 10.0, 0.0)),
        );
        let line = d.add(
            "line",
            Op::Cut,
            Shape::path(Contour::line([0.0, 0.0], [5.0, 5.0])),
        );
        assert!(
            d.add_part("open", vec![line], &lib).is_err(),
            "an open line has no area"
        );
        assert!(d.add_part("ghost", vec![999], &lib).is_err());
        // A part only for 3D (a dowel) sits on a hidden layer, so it is never lasered.
        let hidden = d.add_layer("3D only", Op::Cut);
        d.s.layer_mut(hidden).unwrap().visible = false;
        let dowel = d.add_to(hidden, "dowel", Shape::path(Contour::circle(100.0, 100.0, 4.0)));
        let pd = d.add_part("dowel", vec![dowel], &lib).unwrap();
        assert!(!d.s.local_solid(d.s.part(pd).unwrap(), &lib).faces.is_empty());
        d.delete_parts(&[pd]);
        let pa = d.add_part("a", vec![a], &lib).unwrap();
        let pb = d.add_part("b", vec![b], &lib).unwrap();
        assert_eq!(
            d.s.part(pb).unwrap().position,
            [10.0 + GAP, 0.0, 0.0],
            "placed beside the first"
        );
        d.checkpoint();
        d.delete(&[a]);
        assert!(d.s.part(pa).is_none(), "a part without items goes");
        assert!(d.undo() && d.s.part(pa).is_some(), "undo brings it back");
        let c = d.add(
            "ring",
            Op::Cut,
            Shape::Path {
                contours: vec![
                    Contour::circle(50.0, 50.0, 10.0),
                    Contour::circle(50.0, 50.0, 5.0),
                ],
            },
        );
        let pc = d.add_part("ring", vec![c], &lib).unwrap();
        let parts = d.break_apart(c).unwrap();
        assert_eq!(
            d.s.part(pc).unwrap().items,
            parts,
            "break apart keeps the part"
        );
    }

    #[test]
    fn turning_about_world_axes() {
        let mut p = Part {
            id: 1,
            name: String::new(),
            items: vec![],
            thickness: None,
            position: [10.0, 0.0, 0.0],
            rotation: [0.0; 3],
            color: None,
            grounded: false,
            opacity: None,
        };
        // A quarter turn about world X through the origin: local Y becomes Z.
        p.turn(0, 90.0, [0.0; 3]);
        assert_eq!(p.rotation, [90.0, 0.0, 0.0]);
        assert!(near(p.place([0.0, 1.0, 0.0]), [10.0, 0.0, 1.0]));
        // Then about world Z through (10, 0, 0): it stays put and faces the side.
        p.turn(2, 90.0, [10.0, 0.0, 0.0]);
        assert_eq!(p.position, [10.0, 0.0, 0.0]);
        assert_eq!(p.rotation, [90.0, 0.0, 90.0]);
        // Every turn is the same as rotating the placed points.
        for (axis, deg) in [(1, 90.0), (0, -90.0), (2, 45.0), (1, 30.0)] {
            let before = p.place([3.0, 4.0, 5.0]);
            let c = [1.0, 2.0, 3.0];
            p.turn(axis, deg, c);
            let mut a = [0.0; 3];
            a[axis] = deg;
            let want = mul(&rotation_matrix(a), [0, 1, 2].map(|k| before[k] - c[k]));
            let got = p.place([3.0, 4.0, 5.0]);
            assert!(
                (0..3).all(|k| (got[k] - (want[k] + c[k])).abs() < 1e-5),
                "{axis} {deg}: {got:?}"
            );
        }
    }

    fn tri_area(t: &[V3; 3]) -> f64 {
        let (u, v) = (
            [0, 1, 2].map(|k| t[1][k] - t[0][k]),
            [0, 1, 2].map(|k| t[2][k] - t[0][k]),
        );
        let c = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt() / 2.0
    }
}
