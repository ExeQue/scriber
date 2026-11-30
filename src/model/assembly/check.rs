//! Checking the assembly: parts that cut into each other (interference), parts that touch, and
//! parts that float in the air or sink through the floor. Interference is measured by sampling the
//! space where two parts' boxes overlap and keeping the points inside both, so it finds a finger that
//! is 0.5 mm too long as well as two panels in the same place.

use super::faces::inside;
use super::{Part, V3, bounds, loops, mul, outline_bbox, split};
use crate::library::Library;
use crate::model::{Point, State, geom};
use serde::Serialize;

/// Points closer than this to a face count as on it, not inside (mm).
const SKIN: f64 = 0.02;
/// Parts closer than this touch (mm).
const TOUCH: f64 = 0.05;
/// Most sample points per pair of parts.
const SAMPLES: f64 = 200_000.0;
/// The finest sample spacing (mm).
const FINEST: f64 = 0.05;

/// Two parts that take up the same space.
#[derive(Clone, Debug, Serialize)]
pub struct Clash {
    pub a: u64,
    pub b: u64,
    /// Roughly how much they overlap, mm³.
    pub volume: f64,
    /// The box around the overlap: [min, max] in the world.
    pub region: [V3; 2],
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Report {
    pub interference: Vec<Clash>,
    /// Pairs of parts that touch without cutting into each other.
    pub contacts: Vec<[u64; 2]>,
    /// Parts that touch neither another part nor the floor.
    pub floating: Vec<u64>,
    /// Parts that go below the floor (z < 0).
    pub below_floor: Vec<u64>,
}

/// A part's material, ready for point tests.
struct Body {
    id: u64,
    loops: Vec<Vec<Point>>,
    t: f64,
    part: Part,
    /// Its rotation matrix, and the transpose (world to part).
    inv: [V3; 3],
    bounds: [V3; 2],
}

impl Body {
    /// Whether a world point is inside the material, `margin` mm in from its faces (negative: within
    /// that much outside them).
    fn holds(&self, p: V3, margin: f64) -> bool {
        let d = [0, 1, 2].map(|k| p[k] - self.part.position[k]);
        let l = mul(&self.inv, d);
        if l[2] < margin || l[2] > self.t - margin {
            return false;
        }
        let q = [l[0], l[1]];
        let edge = self
            .loops
            .iter()
            .flat_map(|lp| {
                (0..lp.len()).map(move |k| geom::segment_distance(q, lp[k], lp[(k + 1) % lp.len()]))
            })
            .fold(f64::MAX, f64::min);
        if margin >= 0.0 {
            inside(&self.loops, q) && edge > margin
        } else {
            inside(&self.loops, q) || edge <= -margin
        }
    }
}

impl State {
    fn bodies(&self, lib: &Library) -> Vec<Body> {
        self.parts
            .iter()
            .filter_map(|p| {
                let [bx, by, _, bh] = outline_bbox(self, p)?;
                let loops = loops(&split(self, p).body)
                    .into_iter()
                    .map(|l| l.into_iter().map(|q| [q[0] - bx, by + bh - q[1]]).collect())
                    .collect();
                let m = p.matrix();
                let inv = [0, 1, 2].map(|r| [0, 1, 2].map(|c| m[c][r]));
                Some(Body {
                    id: p.id,
                    loops,
                    t: self.part_thickness(p, lib),
                    part: p.clone(),
                    inv,
                    bounds: self.part_bounds(p, lib)?,
                })
            })
            .collect()
    }

    /// Check every pair of parts for interference and contact, and every part for floating.
    pub fn check_assembly(&self, lib: &Library) -> Report {
        let bodies = self.bodies(lib);
        let mut report = Report::default();
        let mut touching: Vec<u64> = Vec::new();
        for (i, a) in bodies.iter().enumerate() {
            for b in &bodies[i + 1..] {
                let lo = [0, 1, 2].map(|k| a.bounds[0][k].max(b.bounds[0][k]) - TOUCH);
                let hi = [0, 1, 2].map(|k| a.bounds[1][k].min(b.bounds[1][k]) + TOUCH);
                if (0..3).any(|k| hi[k] < lo[k]) {
                    continue;
                }
                let (clash, touch) = sample(a, b, lo, hi);
                if touch {
                    touching.extend([a.id, b.id]);
                }
                match clash {
                    Some(c) => report.interference.push(c),
                    None if touch => report.contacts.push([a.id, b.id]),
                    None => {}
                }
            }
        }
        for b in &bodies {
            if b.bounds[0][2] < -TOUCH {
                report.below_floor.push(b.id);
            } else if b.bounds[0][2] > TOUCH && !touching.contains(&b.id) {
                report.floating.push(b.id);
            }
        }
        report
    }
}

/// Sample the box [lo, hi]: the overlap of `a` and `b` if they cut into each other, and whether
/// they touch.
fn sample(a: &Body, b: &Body, lo: V3, hi: V3) -> (Option<Clash>, bool) {
    let size = [0, 1, 2].map(|k| hi[k] - lo[k]);
    let volume = size.iter().map(|s| s.max(FINEST)).product::<f64>();
    let step = (volume / SAMPLES).cbrt().max(FINEST);
    let n = size.map(|s| ((s / step).ceil() as usize).max(1));
    let cell = [0, 1, 2].map(|k| size[k] / n[k] as f64);
    let (mut count, mut touch, mut hit) = (0usize, false, Vec::new());
    for i in 0..n[0] {
        for j in 0..n[1] {
            for k in 0..n[2] {
                let p = [
                    lo[0] + (i as f64 + 0.5) * cell[0],
                    lo[1] + (j as f64 + 0.5) * cell[1],
                    lo[2] + (k as f64 + 0.5) * cell[2],
                ];
                if !a.holds(p, -TOUCH) || !b.holds(p, -TOUCH) {
                    continue;
                }
                touch = true;
                if a.holds(p, SKIN) && b.holds(p, SKIN) {
                    count += 1;
                    hit.push(p);
                }
            }
        }
    }
    let clash = (count > 0).then(|| {
        let [mn, mx] = bounds(hit.into_iter());
        let pad = cell.map(|c| c / 2.0);
        Clash {
            a: a.id,
            b: b.id,
            volume: count as f64 * cell.iter().map(|c| c.max(FINEST)).product::<f64>(),
            region: [
                [0, 1, 2].map(|k| mn[k] - pad[k]),
                [0, 1, 2].map(|k| mx[k] + pad[k]),
            ],
        }
    });
    (clash, touch)
}

#[cfg(test)]
mod tests {
    use crate::library::Library;
    use crate::model::{Contour, Document, Op, Shape};

    fn box_doc(front_y: f64) -> (Document, [u64; 3]) {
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
        let lid = d.add_part("lid", vec![bottom], &lib).unwrap();
        d.s.part_mut(b).unwrap().position = [0.0; 3];
        let fp = d.s.part_mut(f).unwrap();
        (fp.rotation, fp.position) = ([90.0, 0.0, 0.0], [0.0, front_y, 3.0]);
        d.s.part_mut(lid).unwrap().position = [0.0, 0.0, 80.0];
        (d, [b, f, lid])
    }

    #[test]
    fn touching_parts_and_floating_ones() {
        let (d, [b, f, lid]) = box_doc(3.0);
        let r = d.s.check_assembly(&Library::default());
        assert!(r.interference.is_empty(), "{r:?}");
        assert_eq!(r.contacts, vec![[b, f]]);
        assert_eq!(r.floating, vec![lid]);
        assert!(r.below_floor.is_empty());
    }

    #[test]
    fn a_front_pushed_into_the_bottom_clashes() {
        // The front stands 1 mm lower than the bottom's top: a 100 × 3 × 1 mm overlap.
        let (mut d, [b, f, _]) = box_doc(3.0);
        d.s.part_mut(f).unwrap().position[2] = 2.0;
        let r = d.s.check_assembly(&Library::default());
        let c = &r.interference[0];
        assert_eq!((c.a, c.b), (b, f));
        assert!((240.0..320.0).contains(&c.volume), "{}", c.volume);
        assert!(
            (c.region[0][2] - 2.0).abs() < 0.1 && (c.region[1][2] - 3.0).abs() < 0.1,
            "{:?}",
            c.region
        );
        d.s.part_mut(b).unwrap().position[2] = -1.0;
        assert_eq!(d.s.check_assembly(&Library::default()).below_floor, vec![b]);
    }
}

