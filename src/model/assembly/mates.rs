//! Assembly constraints between the faces of two parts, after Inventor's and SolidWorks' mates:
//!
//! - **mate**: the faces touch, facing each other (`offset` mm apart);
//! - **flush**: the faces lie in one plane, facing the same way (`offset` mm apart);
//! - **angle**: the faces' normals are `angle` degrees apart;
//! - **insert**: two circles share an axis and their faces meet (a peg in a hole), `offset` mm along it.
//!
//! The first face's part stays, the second's moves, unless it is grounded (a grounded part never
//! moves). A new mate snaps the second part into place; after any change `solve_mates` turns and moves
//! every part that some mate moves, as little as it can, until all mates hold (damped least squares,
//! like the 2D constraint solver).

use super::faces::Face;
use super::{FaceRef, Part, V3, euler, mul, rotation_matrix};
use crate::library::Library;
use crate::model::{Document, State};
use rmcp::schemars::{self, JsonSchema};
use serde::{Deserialize, Serialize};

/// How mates hold their faces.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MateKind {
    Mate,
    Flush,
    Angle,
    Insert,
}

/// A face of a part.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct FaceOn {
    pub part: u64,
    pub face: FaceRef,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Mate {
    pub id: u64,
    pub kind: MateKind,
    /// The face that stays.
    pub a: FaceOn,
    /// The face whose part is moved to meet it.
    pub b: FaceOn,
    /// mate, flush, insert: mm between the faces along the first face's normal.
    #[serde(default)]
    pub offset: f64,
    /// angle: degrees between the faces' normals.
    #[serde(default)]
    pub angle: f64,
}

/// How far off satisfied a mate may be (mm, or mm-equivalent for directions).
const OK: f64 = 1e-4;
/// Directions weigh as much as this many mm (a part's typical size), so turning counts.
const WEIGHT: f64 = 100.0;

/// A mate that does not hold, and why.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Broken {
    pub mate: u64,
    pub error: String,
}

/// A part's pose while solving: rotation matrix and position.
#[derive(Clone, Copy)]
struct Pose {
    m: [V3; 3],
    p: V3,
}

impl Pose {
    fn of(part: &Part) -> Pose {
        Pose {
            m: part.matrix(),
            p: part.position,
        }
    }

    /// Turn by rotation vector `w` (radians) about the part's origin and move by `d`.
    fn nudged(&self, d: V3, w: V3) -> Pose {
        let q = rodrigues(w);
        Pose {
            m: matmul(&q, &self.m),
            p: add(self.p, d),
        }
    }

    fn face(&self, f: &Face) -> (V3, V3) {
        (add(mul(&self.m, f.point), self.p), mul(&self.m, f.normal))
    }
}

/// The residuals of one mate with faces a and b placed: all zero when it holds.
fn residuals(mate: &Mate, (pa, na): (V3, V3), (pb, nb): (V3, V3), out: &mut Vec<f64>) {
    let gap = dot(sub(pb, pa), na);
    let w = |v: V3| v.map(|x| x * WEIGHT);
    match mate.kind {
        MateKind::Mate => {
            out.extend(w(add(na, nb)));
            out.push(gap - mate.offset);
        }
        MateKind::Flush => {
            out.extend(w(sub(na, nb)));
            out.push(gap - mate.offset);
        }
        MateKind::Angle => out.push((dot(na, nb) - mate.angle.to_radians().cos()) * WEIGHT),
        MateKind::Insert => {
            out.extend(w(cross(na, nb)));
            let d = sub(pb, pa);
            out.extend(sub(d, na.map(|x| x * gap)));
            out.push(gap - mate.offset);
        }
    }
}

impl State {
    /// The parts mates move: every grounded-free part that is the second part of some mate.
    fn moving(&self) -> Vec<u64> {
        let mut ids: Vec<u64> = self
            .mates
            .iter()
            .map(|m| m.b.part)
            .filter(|id| self.part(*id).is_some_and(|p| !p.grounded))
            .collect();
        ids.sort_unstable();
        ids.dedup();
        ids
    }

    /// Both faces of every mate in their parts' frames; mates whose faces are gone are reported.
    fn mate_faces(&self, lib: &Library) -> (Vec<(usize, Face, Face)>, Vec<Broken>) {
        let (mut ok, mut broken) = (Vec::new(), Vec::new());
        for (n, m) in self.mates.iter().enumerate() {
            let face = |f: &FaceOn| {
                self.part(f.part)
                    .ok_or(format!("part {} is gone", f.part))
                    .and_then(|p| self.part_face(p, &f.face, lib))
            };
            match (face(&m.a), face(&m.b)) {
                (Ok(a), Ok(b)) => ok.push((n, a, b)),
                (Err(e), _) | (_, Err(e)) => broken.push(Broken {
                    mate: m.id,
                    error: e,
                }),
            }
        }
        (ok, broken)
    }

    /// How far each mate is from holding, by id (0 = it holds).
    pub fn mate_errors(&self, lib: &Library) -> Vec<(u64, Result<f64, String>)> {
        let (faces, broken) = self.mate_faces(lib);
        let mut out: Vec<(u64, Result<f64, String>)> =
            broken.into_iter().map(|b| (b.mate, Err(b.error))).collect();
        for (n, fa, fb) in faces {
            let m = &self.mates[n];
            let mut r = Vec::new();
            residuals(
                m,
                Pose::of(self.part(m.a.part).unwrap()).face(&fa),
                Pose::of(self.part(m.b.part).unwrap()).face(&fb),
                &mut r,
            );
            out.push((m.id, Ok(norm2(&r).sqrt())));
        }
        out.sort_by_key(|e| self.mates.iter().position(|m| m.id == e.0));
        out
    }

    /// Move the parts mates move until every mate holds, as little as possible. Returns whether
    /// anything moved, or the mates that do not hold (the parts are left at the best fit).
    pub fn solve_mates(&mut self, lib: &Library) -> Result<bool, Vec<Broken>> {
        if self.mates.is_empty() {
            return Ok(false);
        }
        let (faces, mut broken) = self.mate_faces(lib);
        let moving = self.moving();
        let poses: Vec<Pose> = moving
            .iter()
            .map(|id| Pose::of(self.part(*id).unwrap()))
            .collect();
        let fixed = |s: &State, id: u64| Pose::of(s.part(id).unwrap());
        let eval = |x: &[f64], out: &mut Vec<f64>| {
            out.clear();
            for (n, fa, fb) in &faces {
                let m = &self.mates[*n];
                let pose = |id: u64| match moving.iter().position(|p| *p == id) {
                    Some(k) => poses[k].nudged(
                        [x[6 * k], x[6 * k + 1], x[6 * k + 2]],
                        [x[6 * k + 3], x[6 * k + 4], x[6 * k + 5]],
                    ),
                    None => fixed(self, id),
                };
                residuals(m, pose(m.a.part).face(fa), pose(m.b.part).face(fb), out);
            }
        };
        let mut x = vec![0.0; 6 * moving.len()];
        let mut r = Vec::new();
        eval(&x, &mut r);
        let start = norm2(&r);
        if start.sqrt() < OK * 0.1 || moving.is_empty() {
            broken.extend(self.unmet(lib));
            return if broken.is_empty() {
                Ok(false)
            } else {
                Err(broken)
            };
        }
        let (n, mut lambda, mut cost) = (x.len(), 1e-3, start);
        let mut trial = Vec::new();
        for _ in 0..200 {
            // Jacobian by finite differences.
            let h = 1e-7;
            let mut jac = vec![vec![0.0; n]; r.len()];
            for j in 0..n {
                let mut xh = x.clone();
                xh[j] += h;
                eval(&xh, &mut trial);
                for (i, row) in jac.iter_mut().enumerate() {
                    row[j] = (trial[i] - r[i]) / h;
                }
            }
            let mut jtj = vec![vec![0.0; n]; n];
            let mut jtr = vec![0.0; n];
            for (i, row) in jac.iter().enumerate() {
                for a in 0..n {
                    jtr[a] += row[a] * r[i];
                    for b in 0..n {
                        jtj[a][b] += row[a] * row[b];
                    }
                }
            }
            let mut improved = false;
            for _ in 0..10 {
                let mut m = jtj.clone();
                for (a, row) in m.iter_mut().enumerate() {
                    row[a] += lambda * (1.0 + jtj[a][a]);
                }
                let Some(step) = solve_linear(m, jtr.iter().map(|v| -v).collect()) else {
                    break;
                };
                let xn: Vec<f64> = x.iter().zip(&step).map(|(a, b)| a + b).collect();
                eval(&xn, &mut trial);
                let c = norm2(&trial);
                if c < cost {
                    (x, cost, lambda) = (xn, c, (lambda / 3.0).max(1e-12));
                    r.clone_from(&trial);
                    improved = true;
                    break;
                }
                lambda *= 4.0;
            }
            if !improved || cost.sqrt() < OK * 1e-3 {
                break;
            }
        }
        for (k, id) in moving.iter().enumerate() {
            let pose = poses[k].nudged(
                [x[6 * k], x[6 * k + 1], x[6 * k + 2]],
                [x[6 * k + 3], x[6 * k + 4], x[6 * k + 5]],
            );
            let part = self.part_mut(*id).unwrap();
            part.rotation = euler(&pose.m);
            part.position = pose.p.map(tidy);
        }
        broken.extend(self.unmet(lib));
        if broken.is_empty() {
            Ok(true)
        } else {
            Err(broken)
        }
    }

    /// Mates (with their faces) that do not hold.
    fn unmet(&self, lib: &Library) -> Vec<Broken> {
        self.mate_errors(lib)
            .into_iter()
            .filter_map(|(id, e)| match e {
                Ok(v) if v > OK * 10.0 => Some(Broken {
                    mate: id,
                    error: format!(
                        "is {v:.4} off: it conflicts with other mates or grounded parts"
                    ),
                }),
                _ => None,
            })
            .collect()
    }

    /// Turn and move the second part of a new mate straight into place (before solving), so the
    /// solver starts near the meant answer: facing the right way and touching.
    fn snap(&mut self, mate: &Mate, lib: &Library) -> Result<(), String> {
        let Some(pb) = self.part(mate.b.part).filter(|p| !p.grounded).cloned() else {
            return Ok(());
        };
        let pa = self
            .part(mate.a.part)
            .ok_or(format!("no part with id {}", mate.a.part))?
            .clone();
        let fa = self.part_face(&pa, &mate.a.face, lib)?.placed(&pa);
        let fb = self.part_face(&pb, &mate.b.face, lib)?.placed(&pb);
        let target = match mate.kind {
            MateKind::Mate => Some(fa.normal.map(|v| -v)),
            MateKind::Flush => Some(fa.normal),
            MateKind::Insert => Some(if dot(fa.normal, fb.normal) >= 0.0 {
                fa.normal
            } else {
                fa.normal.map(|v| -v)
            }),
            MateKind::Angle => {
                let axis = cross(fa.normal, fb.normal);
                let axis = if len(axis) < 1e-9 {
                    any_perpendicular(fa.normal)
                } else {
                    scale(axis, 1.0 / len(axis))
                };
                // Turn fa's normal by the angle about the axis, toward fb's normal.
                Some(mul(
                    &rodrigues(scale(axis, mate.angle.to_radians())),
                    fa.normal,
                ))
            }
        };
        let mut part = pb.clone();
        if let Some(t) = target {
            // Keep what earlier mates fixed: turn only about the normals they hold (with one, about
            // that normal; with two or more the part cannot turn).
            let held: Vec<V3> = self.held_normals(&pb, lib);
            let q = match held.as_slice() {
                [] => Some(align(fb.normal, t)),
                [axis] => turn_within(*axis, fb.normal, t),
                _ => None,
            };
            if let Some(q) = q {
                turn_about(&mut part, &q, fb.point);
            }
        }
        if mate.kind != MateKind::Angle {
            let moved = self.part_face(&pb, &mate.b.face, lib)?.placed(&part);
            let gap = dot(sub(moved.point, fa.point), fa.normal);
            let shift = match mate.kind {
                MateKind::Insert => sub(add(fa.point, scale(fa.normal, mate.offset)), moved.point),
                _ => scale(fa.normal, mate.offset - gap),
            };
            part.position = add(part.position, shift);
        }
        *self.part_mut(pb.id).unwrap() = part;
        Ok(())
    }
}

impl State {
    /// The world normals of `part`'s faces that its mates already hold, without repeats.
    fn held_normals(&self, part: &Part, lib: &Library) -> Vec<V3> {
        let mut out: Vec<V3> = Vec::new();
        for m in &self.mates {
            let face = if m.b.part == part.id {
                &m.b
            } else if m.a.part == part.id {
                &m.a
            } else {
                continue;
            };
            let Ok(f) = self.part_face(part, &face.face, lib) else {
                continue;
            };
            let n = f.placed(part).normal;
            if out.iter().all(|o| len(cross(*o, n)) > 1e-6) {
                out.push(n);
            }
        }
        out
    }
}

impl Document {
    /// Add a mate: snap its second part into place and solve. Callers checkpoint first; on an error
    /// (a face that does not exist, mates that cannot all hold) the caller undoes.
    pub fn add_mate(
        &mut self,
        kind: MateKind,
        a: FaceOn,
        b: FaceOn,
        offset: f64,
        angle: f64,
        lib: &Library,
    ) -> Result<u64, String> {
        if a.part == b.part {
            return Err("a mate joins two different parts".into());
        }
        for f in [&a, &b] {
            let p = self
                .s
                .part(f.part)
                .ok_or(format!("no part with id {}", f.part))?;
            let face = self.s.part_face(p, &f.face, lib)?;
            let round = matches!(face.face, FaceRef::Circle { .. });
            if round != (kind == MateKind::Insert) {
                return Err(if round {
                    "a circle only takes an insert mate; mate, flush and angle need flat faces"
                        .into()
                } else {
                    "insert needs a circle (a round hole or outline) on both parts".into()
                });
            }
        }
        if !offset.is_finite() || !angle.is_finite() {
            return Err("offset and angle must be numbers".into());
        }
        let id = self.new_id();
        let mate = Mate {
            id,
            kind,
            a,
            b,
            offset,
            angle,
        };
        self.s.snap(&mate, lib)?;
        self.s.mates.push(mate);
        let solved = self.s.solve_mates(lib);
        self.touch();
        match solved {
            Ok(_) => Ok(id),
            Err(b) => Err(describe(&b)),
        }
    }

    /// Remove mates (the parts stay where they are). Callers checkpoint first.
    pub fn delete_mates(&mut self, ids: &[u64]) {
        self.s.mates.retain(|m| !ids.contains(&m.id));
        self.touch();
    }

    /// Parts are gone: their mates go too.
    pub(super) fn mates_forget(&mut self, parts: &[u64]) {
        self.s
            .mates
            .retain(|m| !parts.contains(&m.a.part) && !parts.contains(&m.b.part));
    }
}

/// The broken mates as one message.
pub fn describe(broken: &[Broken]) -> String {
    broken
        .iter()
        .map(|b| format!("mate {} {}", b.mate, b.error))
        .collect::<Vec<_>>()
        .join("; ")
}

/// Turn `part` by rotation `q` about the world point `pivot`.
fn turn_about(part: &mut Part, q: &[V3; 3], pivot: V3) {
    part.rotation = euler(&matmul(q, &part.matrix()));
    part.position = add(pivot, mul(q, sub(part.position, pivot)));
}

/// The rotation about `axis` that turns `u` as close to `v` as turning about it can; None when
/// `u` or `v` lies along the axis.
fn turn_within(axis: V3, u: V3, v: V3) -> Option<[V3; 3]> {
    let flat = |x: V3| sub(x, scale(axis, dot(x, axis)));
    let (pu, pv) = (flat(u), flat(v));
    if len(pu) < 1e-9 || len(pv) < 1e-9 {
        return None;
    }
    let angle = dot(cross(pu, pv), axis).atan2(dot(pu, pv));
    Some(rodrigues(scale(axis, angle)))
}

/// The smallest rotation turning unit vector `u` onto `v`.
fn align(u: V3, v: V3) -> [V3; 3] {
    let c = cross(u, v);
    let (s, d) = (len(c), dot(u, v));
    if s < 1e-12 {
        return if d > 0.0 {
            rotation_matrix([0.0; 3])
        } else {
            rodrigues(scale(any_perpendicular(u), std::f64::consts::PI))
        };
    }
    rodrigues(scale(c, s.atan2(d) / s))
}

fn any_perpendicular(u: V3) -> V3 {
    let other = if u[0].abs() < 0.9 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let c = cross(u, other);
    scale(c, 1.0 / len(c))
}

/// The rotation matrix of rotation vector `w` (axis × angle in radians).
fn rodrigues(w: V3) -> [V3; 3] {
    let t = len(w);
    if t < 1e-15 {
        return [[1.0, -w[2], w[1]], [w[2], 1.0, -w[0]], [-w[1], w[0], 1.0]];
    }
    let k = scale(w, 1.0 / t);
    let (s, c) = t.sin_cos();
    let v = 1.0 - c;
    [
        [
            c + k[0] * k[0] * v,
            k[0] * k[1] * v - k[2] * s,
            k[0] * k[2] * v + k[1] * s,
        ],
        [
            k[1] * k[0] * v + k[2] * s,
            c + k[1] * k[1] * v,
            k[1] * k[2] * v - k[0] * s,
        ],
        [
            k[2] * k[0] * v - k[1] * s,
            k[2] * k[1] * v + k[0] * s,
            c + k[2] * k[2] * v,
        ],
    ]
}

/// Solve `m · x = b` (Gaussian elimination with pivoting); None when singular.
fn solve_linear(mut m: Vec<Vec<f64>>, mut b: Vec<f64>) -> Option<Vec<f64>> {
    let n = b.len();
    for c in 0..n {
        let p = (c..n).max_by(|i, j| m[*i][c].abs().total_cmp(&m[*j][c].abs()))?;
        if m[p][c].abs() < 1e-300 {
            return None;
        }
        m.swap(c, p);
        b.swap(c, p);
        for r in c + 1..n {
            let f = m[r][c] / m[c][c];
            for k in c..n {
                m[r][k] -= f * m[c][k];
            }
            b[r] -= f * b[c];
        }
    }
    let mut x = vec![0.0; n];
    for r in (0..n).rev() {
        x[r] = (b[r] - (r + 1..n).map(|k| m[r][k] * x[k]).sum::<f64>()) / m[r][r];
    }
    Some(x)
}

fn tidy(v: f64) -> f64 {
    let r = (v * 1e6).round() / 1e6;
    if r == 0.0 { 0.0 } else { r }
}

fn matmul(a: &[V3; 3], b: &[V3; 3]) -> [V3; 3] {
    [0, 1, 2].map(|r| [0, 1, 2].map(|c| (0..3).map(|k| a[r][k] * b[k][c]).sum()))
}

fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn scale(a: V3, s: f64) -> V3 {
    a.map(|v| v * s)
}

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn len(a: V3) -> f64 {
    dot(a, a).sqrt()
}

fn norm2(r: &[f64]) -> f64 {
    r.iter().map(|v| v * v).sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Contour, Op, Shape};

    fn near(a: V3, b: V3) -> bool {
        (0..3).all(|k| (a[k] - b[k]).abs() < 1e-3)
    }

    /// A bottom (grounded) and a front panel, both lying flat.
    fn parts() -> (Document, u64, u64, u64, u64) {
        let lib = Library::default();
        let mut d = Document::new(300.0, 300.0);
        let bottom = d.add(
            "bottom",
            Op::Cut,
            Shape::path(Contour::rect(0.0, 0.0, 100.0, 60.0, 0.0)),
        );
        let front = d.add(
            "front",
            Op::Cut,
            Shape::path(Contour::rect(0.0, 100.0, 100.0, 50.0, 0.0)),
        );
        let b = d.add_part("bottom", vec![bottom], &lib).unwrap();
        let f = d.add_part("front", vec![front], &lib).unwrap();
        (d, b, f, bottom, front)
    }

    fn on(part: u64, face: FaceRef) -> FaceOn {
        FaceOn { part, face }
    }

    #[test]
    fn a_front_stands_up_on_the_bottom_with_three_mates() {
        let lib = Library::default();
        let (mut d, b, f, bottom, front) = parts();
        assert!(d.s.part(b).unwrap().grounded, "the first part is grounded");
        // The front's bottom edge (2D segment 2, y = 150) sits on the bottom's top face.
        let edge = FaceRef::Side {
            item: front,
            contour: 0,
            segment: 2,
        };
        d.add_mate(
            MateKind::Mate,
            on(b, FaceRef::Top),
            on(f, edge.clone()),
            0.0,
            0.0,
            &lib,
        )
        .unwrap();
        // Its outer face (the lasered top) is flush with the bottom's front edge (2D segment 2 of the
        // bottom, y = 60 → world y = 0).
        let front_edge = FaceRef::Side {
            item: bottom,
            contour: 0,
            segment: 2,
        };
        d.add_mate(
            MateKind::Flush,
            on(b, front_edge.clone()),
            on(f, FaceRef::Top),
            0.0,
            0.0,
            &lib,
        )
        .unwrap();
        // And its left side flush with the bottom's left side.
        let left = |item| FaceRef::Side {
            item,
            contour: 0,
            segment: 3,
        };
        d.add_mate(
            MateKind::Flush,
            on(b, left(bottom)),
            on(f, left(front)),
            0.0,
            0.0,
            &lib,
        )
        .unwrap();
        let p = d.s.part(f).unwrap();
        let [lo, hi] = d.s.part_bounds(p, &lib).unwrap();
        assert!(
            near(lo, [0.0, 0.0, 3.0]) && near(hi, [100.0, 3.0, 53.0]),
            "{lo:?} {hi:?}"
        );
        assert!(
            d.s.mate_errors(&lib)
                .iter()
                .all(|(_, e)| *e.as_ref().unwrap() < 1e-4)
        );
        assert!(d.s.check_assembly(&lib).interference.is_empty());

        // Moving the grounded bottom: the solver brings the front along.
        d.s.part_mut(b).unwrap().position = [10.0, 20.0, 0.0];
        assert_eq!(d.s.solve_mates(&lib), Ok(true));
        let [lo, _] = d.s.part_bounds(d.s.part(f).unwrap(), &lib).unwrap();
        assert!(near(lo, [10.0, 20.0, 3.0]), "{lo:?}");
        assert_eq!(d.s.solve_mates(&lib), Ok(false), "nothing left to do");

        // An offset lifts it.
        d.s.mates[0].offset = 5.0;
        d.s.solve_mates(&lib).unwrap();
        let [lo, _] = d.s.part_bounds(d.s.part(f).unwrap(), &lib).unwrap();
        assert!(near(lo, [10.0, 20.0, 8.0]), "{lo:?}");
    }

    #[test]
    fn wrong_faces_and_conflicts_are_refused() {
        let lib = Library::default();
        let (mut d, b, f, _, front) = parts();
        assert!(
            d.add_mate(
                MateKind::Mate,
                on(b, FaceRef::Top),
                on(b, FaceRef::Bottom),
                0.0,
                0.0,
                &lib
            )
            .is_err()
        );
        assert!(
            d.add_mate(
                MateKind::Insert,
                on(b, FaceRef::Top),
                on(f, FaceRef::Top),
                0.0,
                0.0,
                &lib
            )
            .unwrap_err()
            .contains("circle")
        );
        assert!(
            d.add_mate(
                MateKind::Mate,
                on(b, FaceRef::Top),
                on(
                    f,
                    FaceRef::Side {
                        item: front,
                        contour: 0,
                        segment: 9
                    }
                ),
                0.0,
                0.0,
                &lib
            )
            .unwrap_err()
            .contains("no such face")
        );
        // Mate and flush the same two faces: they cannot both hold.
        d.add_mate(
            MateKind::Mate,
            on(b, FaceRef::Top),
            on(f, FaceRef::Bottom),
            0.0,
            0.0,
            &lib,
        )
        .unwrap();
        assert!(
            d.add_mate(
                MateKind::Flush,
                on(b, FaceRef::Top),
                on(f, FaceRef::Bottom),
                0.0,
                0.0,
                &lib
            )
            .unwrap_err()
            .contains("conflicts")
        );
    }

    #[test]
    fn angle_and_insert() {
        let lib = Library::default();
        let (mut d, b, f, ..) = parts();
        d.add_mate(
            MateKind::Angle,
            on(b, FaceRef::Top),
            on(f, FaceRef::Top),
            0.0,
            30.0,
            &lib,
        )
        .unwrap();
        let fa =
            d.s.part_face(d.s.part(b).unwrap(), &FaceRef::Top, &lib)
                .unwrap()
                .placed(d.s.part(b).unwrap());
        let fb =
            d.s.part_face(d.s.part(f).unwrap(), &FaceRef::Top, &lib)
                .unwrap()
                .placed(d.s.part(f).unwrap());
        assert!((dot(fa.normal, fb.normal) - 30f64.to_radians().cos()).abs() < 1e-6);

        // A disc dropped into a hole: same axis, faces together.
        let plate = d.add(
            "plate",
            Op::Cut,
            Shape::Path {
                contours: vec![
                    Contour::rect(0.0, 200.0, 50.0, 50.0, 0.0),
                    Contour::circle(25.0, 225.0, 5.0),
                ],
            },
        );
        let disc = d.add(
            "disc",
            Op::Cut,
            Shape::path(Contour::circle(150.0, 150.0, 5.0)),
        );
        let p = d.add_part("plate", vec![plate], &lib).unwrap();
        let c = d.add_part("disc", vec![disc], &lib).unwrap();
        d.add_mate(
            MateKind::Insert,
            on(
                p,
                FaceRef::Circle {
                    item: plate,
                    contour: 1,
                },
            ),
            on(
                c,
                FaceRef::Circle {
                    item: disc,
                    contour: 0,
                },
            ),
            0.0,
            0.0,
            &lib,
        )
        .unwrap();
        let hole =
            d.s.part_face(
                d.s.part(p).unwrap(),
                &FaceRef::Circle {
                    item: plate,
                    contour: 1,
                },
                &lib,
            )
            .unwrap()
            .placed(d.s.part(p).unwrap());
        let [lo, hi] = d.s.part_bounds(d.s.part(c).unwrap(), &lib).unwrap();
        let mid = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
        assert!(
            (mid[0] - hole.point[0]).abs() < 1e-3 && (mid[1] - hole.point[1]).abs() < 1e-3,
            "{mid:?} {:?}",
            hole.point
        );
        assert!(
            (lo[2] - 0.0).abs() < 1e-3 && (hi[2] - 3.0).abs() < 1e-3,
            "the disc sits in the hole: {lo:?} {hi:?}"
        );
        assert!(
            d.s.check_assembly(&lib)
                .interference
                .iter()
                .all(|x| x.a != p || x.b != c),
            "it fits the hole"
        );
    }
}
