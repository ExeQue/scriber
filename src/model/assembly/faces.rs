//! A part's named faces, for measuring, inspecting and mates: its top (the lasered side) and
//! bottom, a side wall for every straight segment of its outline and holes, and a circle for every
//! round outline or hole. Each has a centre point and an outward normal (for a circle: its axis,
//! the top's normal), in the part's own frame; `Face::placed` puts them in the world.

use super::{Part, TOL, V3, loops, mul, outline_bbox, split};
use crate::library::Library;
use crate::model::{Point, State, geom};
use rmcp::schemars::{self, JsonSchema};
use serde::{Deserialize, Serialize};

/// Which face of a part.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FaceRef {
    /// The lasered side (z = thickness in the part's frame).
    Top,
    /// The side it lies on (z = 0).
    Bottom,
    /// The wall along straight segment `segment` (from vertex k to k + 1) of contour `contour` of a
    /// cut item, as the 2D references number them.
    Side {
        item: u64,
        #[serde(default)]
        contour: usize,
        segment: usize,
    },
    /// A round outline or hole (a full circle in contour `contour` of `item`): its centre on the top
    /// face and its axis.
    Circle {
        item: u64,
        #[serde(default)]
        contour: usize,
    },
}

/// A face's place and direction.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Face {
    pub face: FaceRef,
    /// Its middle (for a circle: its centre on the top face), mm.
    pub point: V3,
    /// Unit vector out of the material (for a circle: the top's normal, its axis).
    pub normal: V3,
    /// Length and width of a flat face (a side: segment length and thickness), mm.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<[f64; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub radius: Option<f64>,
}

impl Face {
    /// This face (in the part's frame) where `part` is in the world.
    pub fn placed(&self, part: &Part) -> Face {
        Face {
            point: part.place(self.point),
            normal: mul(&part.matrix(), self.normal),
            ..self.clone()
        }
    }
}

/// Whether a local 2D point is inside the material (even-odd over the outline and holes).
pub(super) fn inside(body: &[Vec<Point>], p: Point) -> bool {
    body.iter().filter(|l| geom::point_in_poly(p, l)).count() % 2 == 1
}

impl State {
    /// Every face of a part, in its own frame. Arcs that are not full circles have no face.
    pub fn part_faces(&self, part: &Part, lib: &Library) -> Vec<Face> {
        let Some([bx, by, w, h]) = outline_bbox(self, part) else {
            return Vec::new();
        };
        let t = self.part_thickness(part, lib);
        let local = |p: Point| [p[0] - bx, by + h - p[1]];
        let sp = split(self, part);
        let body: Vec<Vec<Point>> = loops(&sp.body)
            .iter()
            .map(|l| l.iter().map(|p| local(*p)).collect())
            .collect();
        let mut out = vec![
            Face {
                face: FaceRef::Top,
                point: [w / 2.0, h / 2.0, t],
                normal: [0.0, 0.0, 1.0],
                size: Some([w, h]),
                radius: None,
            },
            Face {
                face: FaceRef::Bottom,
                point: [w / 2.0, h / 2.0, 0.0],
                normal: [0.0, 0.0, -1.0],
                size: Some([w, h]),
                radius: None,
            },
        ];
        for item in &sp.body {
            for (ci, c) in item
                .shape
                .laser_contours()
                .iter()
                .enumerate()
                .filter(|(_, c)| c.closed)
            {
                if let Some((centre, r)) = c.as_circle() {
                    let [x, y] = local(centre);
                    out.push(Face {
                        face: FaceRef::Circle {
                            item: item.id,
                            contour: ci,
                        },
                        point: [x, y, t],
                        normal: [0.0, 0.0, 1.0],
                        size: None,
                        radius: Some(r),
                    });
                    continue;
                }
                let n = c.vertices.len();
                for k in 0..n {
                    let (a, b) = (c.vertices[k], c.vertices[(k + 1) % n]);
                    if a.bulge.abs() > 1e-9 {
                        continue;
                    }
                    let (pa, pb) = (local([a.x, a.y]), local([b.x, b.y]));
                    let (dx, dy) = (pb[0] - pa[0], pb[1] - pa[1]);
                    let len = dx.hypot(dy);
                    if len < 1e-9 {
                        continue;
                    }
                    let mid = [(pa[0] + pb[0]) / 2.0, (pa[1] + pb[1]) / 2.0];
                    let mut nrm = [dy / len, -dx / len];
                    let probe = (TOL * 0.5).min(len / 4.0);
                    if inside(&body, [mid[0] + nrm[0] * probe, mid[1] + nrm[1] * probe]) {
                        nrm = [-nrm[0], -nrm[1]];
                    }
                    out.push(Face {
                        face: FaceRef::Side {
                            item: item.id,
                            contour: ci,
                            segment: k,
                        },
                        point: [mid[0], mid[1], t / 2.0],
                        normal: [nrm[0], nrm[1], 0.0],
                        size: Some([len, t]),
                        radius: None,
                    });
                }
            }
        }
        out
    }

    /// The face of `part` a ray from `origin` along `dir` (world) hits first, and where (world).
    /// With `circles`, a hit on the top or bottom near a round hole or outline picks that circle.
    #[cfg(test)]
    pub fn face_at(
        &self,
        part: &Part,
        lib: &Library,
        origin: V3,
        dir: V3,
        circles: bool,
    ) -> Option<(FaceRef, V3)> {
        self.faces_at(part, lib, origin, dir, circles, 0.0)
            .into_iter()
            .next()
    }

    /// Every face of `part` the ray passes through, nearest first (each once), for picking the one
    /// behind ("Select Other"). A hit on the top or bottom within `snap` mm of a wall's edge picks
    /// that wall first, so thin edges can be clicked.
    pub fn faces_at(
        &self,
        part: &Part,
        lib: &Library,
        origin: V3,
        dir: V3,
        circles: bool,
        snap: f64,
    ) -> Vec<(FaceRef, V3)> {
        let Some([bx, by, _, bh]) = outline_bbox(self, part) else {
            return Vec::new();
        };
        let t = self.part_thickness(part, lib);
        let body: Vec<Vec<Point>> = loops(&split(self, part).body)
            .iter()
            .map(|l| l.iter().map(|p| [p[0] - bx, by + bh - p[1]]).collect())
            .collect();
        let m = part.matrix();
        let tr = |v: V3| [0, 1, 2].map(|c| (0..3).map(|r| m[r][c] * v[r]).sum::<f64>());
        let o = tr([0, 1, 2].map(|k| origin[k] - part.position[k]));
        let d = tr(dir);
        let at = |s: f64| [o[0] + d[0] * s, o[1] + d[1] * s, o[2] + d[2] * s];
        let faces = self.part_faces(part, lib);
        let mut hits: Vec<(f64, FaceRef)> = Vec::new();
        let mut take = |s: f64, f: FaceRef| {
            if s > 0.0 {
                hits.push((s, f));
            }
        };
        for f in &faces {
            match &f.face {
                FaceRef::Top | FaceRef::Bottom if d[2].abs() > 1e-12 => {
                    let s = (f.point[2] - o[2]) / d[2];
                    let h = at(s);
                    if inside(&body, [h[0], h[1]]) {
                        // Close to a wall's edge: that wall, a hair in front of the top.
                        let edge = (snap > 0.0)
                            .then(|| {
                                faces.iter().find(|w| {
                                    let n = w.normal;
                                    let (dx, dy) = (h[0] - w.point[0], h[1] - w.point[1]);
                                    matches!(w.face, FaceRef::Side { .. })
                                        && (dx * n[0] + dy * n[1]).abs() < snap
                                        && (dx * -n[1] + dy * n[0]).abs()
                                            <= w.size.map_or(0.0, |z| z[0]) / 2.0
                                })
                            })
                            .flatten();
                        if let Some(w) = edge {
                            take(s - 1e-6, w.face.clone());
                        }
                        let near = circles
                            .then(|| {
                                faces.iter().find(|c| {
                                    matches!(c.face, FaceRef::Circle { .. })
                                        && (h[0] - c.point[0]).hypot(h[1] - c.point[1])
                                            < c.radius.unwrap_or(0.0) + 2.0
                                })
                            })
                            .flatten();
                        take(s, near.map_or(f.face.clone(), |c| c.face.clone()));
                    }
                }
                FaceRef::Side { .. } => {
                    let n = f.normal;
                    let dn = d[0] * n[0] + d[1] * n[1];
                    if dn.abs() < 1e-12 {
                        continue;
                    }
                    let s = ((f.point[0] - o[0]) * n[0] + (f.point[1] - o[1]) * n[1]) / dn;
                    let h = at(s);
                    let along = (h[0] - f.point[0]) * -n[1] + (h[1] - f.point[1]) * n[0];
                    if along.abs() <= f.size.map_or(0.0, |z| z[0]) / 2.0 + 1e-9
                        && (-1e-9..=t + 1e-9).contains(&h[2])
                    {
                        take(s, f.face.clone());
                    }
                }
                FaceRef::Circle { .. } => {
                    // The round wall: |(o + s d) - c| = r in the plane.
                    let (r, c) = (f.radius.unwrap_or(0.0), f.point);
                    let (px, py) = (o[0] - c[0], o[1] - c[1]);
                    let a = d[0] * d[0] + d[1] * d[1];
                    let b = 2.0 * (px * d[0] + py * d[1]);
                    let disc = b * b - 4.0 * a * (px * px + py * py - r * r);
                    if a < 1e-12 || disc < 0.0 {
                        continue;
                    }
                    for s in [
                        (-b - disc.sqrt()) / (2.0 * a),
                        (-b + disc.sqrt()) / (2.0 * a),
                    ] {
                        if (0.0..=t).contains(&at(s)[2]) {
                            take(s, f.face.clone());
                        }
                    }
                }
                _ => {}
            }
        }
        hits.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut out: Vec<(FaceRef, V3)> = Vec::new();
        for (s, f) in hits {
            if !out.iter().any(|o| o.0 == f) {
                out.push((f, part.place(at(s))));
            }
        }
        out
    }

    /// The outline of a face in the world, as closed polylines (to highlight it).
    pub fn face_outline(&self, part: &Part, face: &FaceRef, lib: &Library) -> Vec<Vec<V3>> {
        let Ok(f) = self.part_face(part, face, lib) else {
            return Vec::new();
        };
        let t = self.part_thickness(part, lib);
        let local: Vec<Vec<V3>> = match face {
            FaceRef::Top | FaceRef::Bottom => {
                let Some([bx, by, _, bh]) = outline_bbox(self, part) else {
                    return Vec::new();
                };
                let z = if *face == FaceRef::Top { t } else { 0.0 };
                loops(&split(self, part).body)
                    .iter()
                    .map(|l| l.iter().map(|p| [p[0] - bx, by + bh - p[1], z]).collect())
                    .collect()
            }
            FaceRef::Side { .. } => {
                let (n, half) = (f.normal, f.size.map_or(0.0, |z| z[0]) / 2.0);
                let a = [f.point[0] - n[1] * half, f.point[1] + n[0] * half];
                let b = [f.point[0] + n[1] * half, f.point[1] - n[0] * half];
                vec![vec![
                    [a[0], a[1], 0.0],
                    [b[0], b[1], 0.0],
                    [b[0], b[1], t],
                    [a[0], a[1], t],
                ]]
            }
            FaceRef::Circle { .. } => {
                let r = f.radius.unwrap_or(0.0);
                let ring = |z: f64| {
                    (0..48)
                        .map(|k| {
                            let a = k as f64 * std::f64::consts::TAU / 48.0;
                            [f.point[0] + r * a.cos(), f.point[1] + r * a.sin(), z]
                        })
                        .collect()
                };
                vec![ring(0.0), ring(t)]
            }
        };
        local
            .into_iter()
            .map(|l| l.into_iter().map(|p| part.place(p)).collect())
            .collect()
    }

    /// One face of a part, in its own frame.
    pub fn part_face(&self, part: &Part, face: &FaceRef, lib: &Library) -> Result<Face, String> {
        self.part_faces(part, lib).into_iter().find(|f| f.face == *face).ok_or_else(|| {
            let what = match face {
                FaceRef::Top | FaceRef::Bottom => "it has no outline".to_string(),
                FaceRef::Side { item, contour, segment } => format!("item {item} contour {contour} segment {segment} is not a straight segment of its cut outline"),
                FaceRef::Circle { item, contour } => format!("item {item} contour {contour} is not a full circle of its cut outline"),
            };
            format!("part {} has no such face: {what}", part.id)
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::library::Library;
    use crate::model::{Contour, Document, Op, Shape};

    use super::*;

    #[test]
    fn sides_point_out_of_the_material_and_holes_into_them() {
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
        let round = d.add(
            "round",
            Op::Cut,
            Shape::path(Contour::circle(40.0, 35.0, 3.0)),
        );
        let id = d.add_part("p", vec![plate, hole, round], &lib).unwrap();
        let part = d.s.part(id).unwrap().clone();
        let faces = d.s.part_faces(&part, &lib);
        assert_eq!(faces.len(), 2 + 4 + 4 + 1);
        // The plate's top edge in 2D (y = 20) is its far side in the part's frame (y = 30), facing +y.
        let top_edge =
            d.s.part_face(
                &part,
                &FaceRef::Side {
                    item: plate,
                    contour: 0,
                    segment: 0,
                },
                &lib,
            )
            .unwrap();
        assert_eq!(
            (top_edge.point, top_edge.normal),
            ([20.0, 30.0, 1.5], [0.0, 1.0, 0.0])
        );
        // The hole's matching wall faces the other way, into the hole.
        let hole_edge =
            d.s.part_face(
                &part,
                &FaceRef::Side {
                    item: hole,
                    contour: 0,
                    segment: 0,
                },
                &lib,
            )
            .unwrap();
        assert_eq!(hole_edge.normal, [0.0, -1.0, 0.0]);
        let c =
            d.s.part_face(
                &part,
                &FaceRef::Circle {
                    item: round,
                    contour: 0,
                },
                &lib,
            )
            .unwrap();
        assert_eq!((c.point, c.radius), ([30.0, 15.0, 3.0], Some(3.0)));
        assert!(
            d.s.part_face(
                &part,
                &FaceRef::Circle {
                    item: plate,
                    contour: 0
                },
                &lib
            )
            .is_err()
        );
        // Placed: stood up facing the front, the top's normal points to -Y.
        d.s.part_mut(id).unwrap().rotation = [90.0, 0.0, 0.0];
        let part = d.s.part(id).unwrap();
        let top =
            d.s.part_face(part, &FaceRef::Top, &lib)
                .unwrap()
                .placed(part);
        assert!((top.normal[1] + 1.0).abs() < 1e-9, "{:?}", top.normal);

        // A ray from the front hits the top (now facing -Y); one from the right hits the right wall.
        let hit =
            d.s.face_at(part, &lib, [20.0, -100.0, 15.0], [0.0, 1.0, 0.0], false)
                .unwrap();
        assert_eq!(hit.0, FaceRef::Top);
        assert!((hit.1[1] + 3.0).abs() < 1e-9, "{:?}", hit.1);
        let right =
            d.s.face_at(part, &lib, [100.0, -1.5, 5.0], [-1.0, 0.0, 0.0], false)
                .unwrap();
        assert_eq!(
            right.0,
            FaceRef::Side {
                item: plate,
                contour: 0,
                segment: 1
            }
        );
        // On the material next to the round hole, with circles wanted, the circle is picked.
        let c =
            d.s.face_at(part, &lib, [34.0, -100.0, 15.0], [0.0, 1.0, 0.0], true)
                .unwrap();
        assert_eq!(
            c.0,
            FaceRef::Circle {
                item: round,
                contour: 0
            }
        );
        // Behind the top: the bottom ("Select Other"); near the top's edge, with snap, the wall.
        let all =
            d.s.faces_at(part, &lib, [5.0, -100.0, 15.0], [0.0, 1.0, 0.0], false, 0.0);
        let kinds: Vec<FaceRef> = all.iter().map(|h| h.0.clone()).collect();
        assert_eq!(kinds, vec![FaceRef::Top, FaceRef::Bottom]);
        let edge =
            d.s.faces_at(part, &lib, [5.0, -100.0, 29.5], [0.0, 1.0, 0.0], false, 1.0);
        assert_eq!(
            edge[0].0,
            FaceRef::Side {
                item: plate,
                contour: 0,
                segment: 0
            }
        );
        assert_eq!(d.s.face_outline(part, &FaceRef::Top, &lib).len(), 3);
    }
}
