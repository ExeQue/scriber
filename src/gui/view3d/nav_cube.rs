//! The navigation cube in the 3D view's top-right corner, as in Inventor and SolidWorks. It turns
//! with the view. Click a face to look straight at it, an edge or a corner to look from between its
//! faces; drag it to turn the view. The home button beside it goes back to the starting view.

use super::TURN;
use crate::export::render3d::{Camera, VIEWS};
use eframe::egui::{
    self, FontId, Painter, PointerButton, Pos2, Rect, Sense, Shape, Stroke, Ui, vec2,
};

/// A direction from the cube's middle: each axis -1, 0 or 1 (a face, an edge or a corner).
type Dir = [i8; 3];
/// A camera direction: yaw and pitch, degrees.
type View = (f64, f64);

/// Half an edge of the cube, in points.
const HALF: f32 = 26.0;
/// The square the cube turns in (a corner-on cube is HALF·√3 across each way), and its margin.
const SIZE: f32 = HALF * 3.6;
const MARGIN: f32 = 8.0;
/// The home button's size.
const HOME: f32 = 20.0;
/// How far an edge or corner reaches into a face (the cube's half edge is 1).
const BAND: f64 = 0.3;
/// How long a turn to a clicked view takes.
const SECONDS: f64 = 0.25;

/// The faces: outward normal, label, and the face's own "right" (along the label's text).
const FACES: [(Dir, &str, [f64; 3]); 6] = [
    ([0, -1, 0], "Front", [1.0, 0.0, 0.0]),
    ([0, 1, 0], "Back", [-1.0, 0.0, 0.0]),
    ([1, 0, 0], "Right", [0.0, 1.0, 0.0]),
    ([-1, 0, 0], "Left", [0.0, -1.0, 0.0]),
    ([0, 0, 1], "Top", [1.0, 0.0, 0.0]),
    ([0, 0, -1], "Bottom", [1.0, 0.0, 0.0]),
];

#[derive(Default)]
pub(super) struct NavCube {
    /// The face, edge or corner under the pointer.
    hover: Option<Dir>,
    /// A turn on its way: from and to (yaw, pitch), and when it started.
    anim: Option<(View, View, f64)>,
    /// The view the turn set last; anything else moving the camera stops the turn.
    last: View,
}

impl NavCube {
    /// Take the pointer over the cube and its home button, and move `cam` on a turn on its way.
    /// Call after the view's own widget, so the cube is on top of it and keeps its clicks.
    pub fn update(&mut self, ui: &Ui, view: Rect, cam: &mut Camera, auto_fit: &mut bool, now: f64) {
        if self.anim.is_some() && (cam.yaw, cam.pitch) != self.last {
            self.anim = None;
        }
        let (cube, home) = rects(view);
        let id = ui.scope_id().with("nav-cube");
        let c = cube.center();
        let at = |p: Pos2| [((p.x - c.x) / HALF) as f64, ((p.y - c.y) / HALF) as f64];
        // Only the cube itself and the button take the pointer, not the rest of their square.
        let ctx = ui.ctx();
        let on = |r: Rect, shape: &dyn Fn(Pos2) -> bool| {
            ctx.pointer_latest_pos()
                .is_some_and(|p| r.contains(p) && shape(p))
        };
        let cube_on = on(cube, &|p| hit(cam, at(p)).is_some())
            || ctx.dragged_id() == Some(id)
            || ctx.input(|i| {
                i.pointer.any_down() && i.pointer.press_origin().is_some_and(|p| cube.contains(p))
            });
        let home_on = on(home, &|_| true);
        let resp = cube_on.then(|| ui.interact(cube, id, Sense::click_and_drag()));
        let home_resp = home_on.then(|| ui.interact(home, id.with("home"), Sense::click()));
        let resp = resp.as_ref();
        self.hover = resp
            .and_then(|r| r.hover_pos())
            .and_then(|p| hit(cam, at(p)));
        if let Some(resp) = resp.filter(|r| r.dragged_by(PointerButton::Primary)) {
            let d = resp.drag_delta();
            cam.yaw -= d.x as f64 * TURN;
            cam.pitch = (cam.pitch + d.y as f64 * TURN).clamp(-89.9, 89.9);
            *auto_fit = false;
            self.anim = None;
        }
        let to = if home_resp.is_some_and(|r| r.clicked()) {
            *auto_fit = true;
            Some((VIEWS[0].1, VIEWS[0].2))
        } else if let Some(resp) = resp.filter(|r| r.clicked()) {
            resp.interact_pointer_pos()
                .and_then(|p| hit(cam, at(p)))
                .map(|d| view_of(d, cam.yaw))
        } else {
            None
        };
        if let Some(to) = to {
            self.anim = Some(((cam.yaw, cam.pitch), to, now));
        }
        if let Some((from, to, start)) = self.anim {
            let t = ((now - start) / SECONDS).clamp(0.0, 1.0);
            (cam.yaw, cam.pitch) = blend(from, to, t);
            self.last = (cam.yaw, cam.pitch);
            if t >= 1.0 {
                self.anim = None;
            } else {
                ui.ctx().request_repaint();
            }
        }
    }

    /// Draw the cube as `cam` sees it, and the home button.
    pub fn paint(&self, painter: &Painter, view: Rect, cam: &Camera) {
        let theme = super::super::theme::get();
        let (cube, home) = rects(view);
        let c = cube.center();
        let (r, u, f) = cam.basis();
        let to_screen = |p: [f64; 3]| c + vec2(dot(p, r) as f32, -dot(p, u) as f32) * HALF;
        let edge = Stroke::new(1.0, theme.border);
        for (n, name, right) in FACES {
            let normal = n.map(f64::from);
            let facing = -dot(normal, f);
            if facing <= 1e-3 {
                continue;
            }
            // Faces turned away are shaded towards the text colour, so they read in any theme.
            let fill = theme
                .panel_alt
                .lerp_to_gamma(theme.text, (0.3 * (1.0 - facing)) as f32);
            let quad = |lo: [f64; 2], hi: [f64; 2]| -> Vec<Pos2> {
                [
                    [lo[0], lo[1]],
                    [hi[0], lo[1]],
                    [hi[0], hi[1]],
                    [lo[0], hi[1]],
                ]
                .iter()
                .map(|q| to_screen(on_face(n, *q)))
                .collect()
            };
            painter.add(Shape::convex_polygon(quad([-1.0; 2], [1.0; 2]), fill, edge));
            // The hovered face, edge or corner: its part of this face.
            if let Some(h) = self.hover {
                let (a, b) = others(n);
                if h[axis(n)] == n[axis(n)] {
                    let span = |k: i8| match k {
                        -1 => (-1.0, -1.0 + BAND),
                        0 => (-1.0 + BAND, 1.0 - BAND),
                        _ => (1.0 - BAND, 1.0),
                    };
                    let (sa, sb) = (span(h[a]), span(h[b]));
                    let lit = theme.accent.gamma_multiply(0.7);
                    painter.add(Shape::convex_polygon(
                        quad([sa.0, sb.0], [sa.1, sb.1]),
                        lit,
                        Stroke::NONE,
                    ));
                }
            }
            if facing > 0.25 {
                let colour = theme.text.gamma_multiply(facing.min(1.0) as f32);
                let galley =
                    painter.layout_no_wrap(name.into(), FontId::proportional(11.0), colour);
                let along = to_screen(right) - c;
                let angle = along.y.atan2(along.x);
                let half = galley.size() / 2.0;
                let (s, co) = angle.sin_cos();
                let mid = to_screen(normal);
                let pos = mid - vec2(half.x * co - half.y * s, half.x * s + half.y * co);
                painter.add(egui::epaint::TextShape::new(pos, galley, colour).with_angle(angle));
            }
        }
        // Home: a little house.
        let hover = painter
            .ctx()
            .pointer_hover_pos()
            .is_some_and(|p| home.contains(p));
        let ink = if hover { theme.accent } else { theme.text_weak };
        let h = home.shrink(4.0);
        let roof = h.top() + h.height() * 0.45;
        let house = vec![
            h.center_top(),
            Pos2::new(h.right(), roof),
            h.right_bottom(),
            h.left_bottom(),
            Pos2::new(h.left(), roof),
        ];
        painter.add(Shape::closed_line(house, Stroke::new(1.5, ink)));
    }
}

/// The cube's square in the top-right corner of `view`, and the home button left of its top.
fn rects(view: Rect) -> (Rect, Rect) {
    let cube = Rect::from_min_size(
        view.right_top() + vec2(-SIZE - MARGIN, MARGIN),
        vec2(SIZE, SIZE),
    );
    let home = cube.left_top() - vec2(HOME + 2.0, 0.0);
    (cube, Rect::from_min_size(home, vec2(HOME, HOME)))
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// The axis a face's normal is on.
fn axis(n: Dir) -> usize {
    (0..3).find(|k| n[*k] != 0).unwrap_or(0)
}

/// The two other axes.
fn others(n: Dir) -> (usize, usize) {
    match axis(n) {
        0 => (1, 2),
        1 => (0, 2),
        _ => (0, 1),
    }
}

/// The point at (`q[0]`, `q[1]`) on the face with normal `n`, along its two other axes.
fn on_face(n: Dir, q: [f64; 2]) -> [f64; 3] {
    let (a, b) = others(n);
    let mut p = n.map(f64::from);
    (p[a], p[b]) = (q[0], q[1]);
    p
}

/// The face, edge or corner of the cube (half edge 1) under a point of the screen, in half edges
/// from the cube's middle (y down), as `cam` sees it; None when the point is off the cube.
pub(super) fn hit(cam: &Camera, at: [f64; 2]) -> Option<Dir> {
    let (r, u, f) = cam.basis();
    // A parallel ray from in front of the cube, through the point.
    let o = [0, 1, 2].map(|k| r[k] * at[0] - u[k] * at[1] - f[k] * 5.0);
    let (mut near, mut far) = (f64::NEG_INFINITY, f64::INFINITY);
    for k in 0..3 {
        if f[k].abs() < 1e-12 {
            if o[k].abs() > 1.0 {
                return None;
            }
            continue;
        }
        let (a, b) = ((-1.0 - o[k]) / f[k], (1.0 - o[k]) / f[k]);
        near = near.max(a.min(b));
        far = far.min(a.max(b));
    }
    if near > far {
        return None;
    }
    let p = [0, 1, 2].map(|k| o[k] + f[k] * near);
    Some(p.map(|v| {
        if v > 1.0 - BAND {
            1
        } else if v < -1.0 + BAND {
            -1
        } else {
            0
        }
    }))
}

/// The (yaw, pitch) that looks at the cube's middle from `dir`. Straight down or up keeps the
/// current yaw, squared to the nearest side.
pub(super) fn view_of(dir: Dir, yaw: f64) -> View {
    let d = dir.map(f64::from);
    let len = dot(d, d).sqrt();
    let pitch = (d[2] / len).asin().to_degrees();
    let yaw = if d[0] == 0.0 && d[1] == 0.0 {
        (yaw / 90.0).round() * 90.0
    } else {
        d[0].atan2(-d[1]).to_degrees()
    };
    (yaw, pitch)
}

/// The view `t` (0..1) of the way from `from` to `to`, eased, turning the short way round.
fn blend(from: View, to: View, t: f64) -> View {
    let e = t * t * (3.0 - 2.0 * t);
    let dyaw = (to.0 - from.0 + 180.0).rem_euclid(360.0) - 180.0;
    (from.0 + dyaw * e, from.1 + (to.1 - from.1) * e)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cam(yaw: f64, pitch: f64) -> Camera {
        Camera {
            target: [0.0; 3],
            yaw,
            pitch,
            distance: 100.0,
            ortho: false,
        }
    }

    fn close(a: f64, b: f64) -> bool {
        ((a - b + 180.0).rem_euclid(360.0) - 180.0).abs() < 1e-6
    }

    #[test]
    fn faces_edges_and_corners_under_the_pointer() {
        let front = cam(0.0, 0.0);
        assert_eq!(hit(&front, [0.0, 0.0]), Some([0, -1, 0]));
        assert_eq!(hit(&front, [0.95, 0.0]), Some([1, -1, 0]));
        assert_eq!(hit(&front, [-0.95, 0.0]), Some([-1, -1, 0]));
        // Screen y is down: above the middle is the top edge.
        assert_eq!(hit(&front, [0.0, -0.95]), Some([0, -1, 1]));
        assert_eq!(hit(&front, [0.95, -0.95]), Some([1, -1, 1]));
        assert_eq!(hit(&front, [1.5, 0.0]), None);
        assert_eq!(hit(&cam(0.0, 90.0), [0.0, 0.0]), Some([0, 0, 1]));
        assert_eq!(hit(&cam(90.0, 0.0), [0.0, 0.0]), Some([1, 0, 0]));
        // Looking at a corner, its middle is the corner.
        let (y, p) = view_of([1, -1, 1], 0.0);
        assert_eq!(hit(&cam(y, p), [0.0, 0.0]), Some([1, -1, 1]));
    }

    #[test]
    fn named_faces_match_the_named_views() {
        for (n, name, _) in FACES {
            let (_, yaw, pitch) = VIEWS
                .iter()
                .find(|v| v.0 == name.to_lowercase())
                .copied()
                .unwrap_or(("", 0.0, 0.0));
            let (y, p) = view_of(n, 0.0);
            assert!(close(y, yaw) && close(p, pitch), "{name}: {y} {p}");
        }
    }

    #[test]
    fn top_looks_straight_down() {
        let (y, p) = view_of([0, 0, 1], 37.0);
        assert_eq!((y, p), (0.0, 90.0));
        let (_, _, f) = cam(y, p).basis();
        assert!(f[2] < -0.9999, "{f:?}");
        assert_eq!(view_of([0, 0, -1], 100.0), (90.0, -90.0));
    }

    #[test]
    fn corner_is_isometric_and_edge_is_45() {
        let (y, p) = view_of([1, -1, 1], 0.0);
        assert!(close(y, 45.0));
        assert!((p - (1.0f64 / 3.0f64.sqrt()).asin().to_degrees()).abs() < 1e-9);
        let (_, _, f) = cam(y, p).basis();
        let s = 1.0 / 3.0f64.sqrt();
        for (k, want) in [-s, s, -s].into_iter().enumerate() {
            assert!((f[k] - want).abs() < 1e-9, "{f:?}");
        }
        let (y, p) = view_of([0, -1, 1], 0.0);
        assert!(close(y, 0.0) && close(p, 45.0));
        let (y, p) = view_of([-1, 1, 0], 0.0);
        assert!(close(y, -135.0) && p.abs() < 1e-9);
    }

    #[test]
    fn turns_take_the_short_way() {
        assert_eq!(blend((350.0, 0.0), (10.0, 90.0), 0.0), (350.0, 0.0));
        let (y, p) = blend((350.0, 0.0), (10.0, 90.0), 1.0);
        assert!((y - 370.0).abs() < 1e-9 && (p - 90.0).abs() < 1e-9);
        let (y, _) = blend((350.0, 0.0), (10.0, 0.0), 0.5);
        assert!((y - 360.0).abs() < 1e-9);
    }
}
