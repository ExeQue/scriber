//! Drawing the 3D assembly: a small software rasterizer with a depth buffer. The editor's 3D view
//! and the `export_3d_png` tool both use it, so what an agent looks at is what the person sees, and
//! it needs no graphics card. Faces are shaded flat; outline edges, engraving and scored lines are
//! drawn on top, a grid lies on the floor (z = 0).

use crate::library::{Category, Library};
use crate::model::State;
use crate::model::assembly::{Solid, SolidKey, V3};
use crate::model::preview::{colour_palette, sheet_palette};
use crate::library::textures::{self, Loaded};
use std::collections::HashMap;
use std::sync::Arc;

/// Where the assembly is looked at from. Z is up; `yaw` turns around it (0 = from the front, the
/// -Y side; 90 = from the right, +X), `pitch` is the angle above the floor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub target: V3,
    pub yaw: f64,
    pub pitch: f64,
    pub distance: f64,
    /// Parallel projection (no perspective): sizes do not shrink with distance.
    pub ortho: bool,
}

/// Vertical field of view, degrees.
const FOV: f64 = 35.0;
/// The named views: (name, yaw, pitch).
pub const VIEWS: [(&str, f64, f64); 7] = [
    ("iso", 35.0, 28.0),
    ("front", 0.0, 0.0),
    ("back", 180.0, 0.0),
    ("left", -90.0, 0.0),
    ("right", 90.0, 0.0),
    ("top", 0.0, 90.0),
    ("bottom", 0.0, -90.0),
];

impl Camera {
    /// A camera looking from (`yaw`, `pitch`) that shows all of `bounds` in a `w` × `h` image.
    pub fn fit(
        bounds: Option<[V3; 2]>,
        yaw: f64,
        pitch: f64,
        w: f64,
        h: f64,
        ortho: bool,
    ) -> Camera {
        let [lo, hi] = bounds.unwrap_or([[0.0; 3], [100.0, 100.0, 10.0]]);
        let target = [0, 1, 2].map(|k| (lo[k] + hi[k]) / 2.0);
        let mut cam = Camera {
            target,
            yaw,
            pitch,
            distance: 1.0,
            ortho,
        };
        // Far enough back that every corner of the box is in the picture, with a small margin:
        // a corner `x` across and `y` up from the target, `z` beyond it, needs the eye at least
        // |x| / (tan · aspect) - z away (|y| / tan - z upright). In parallel projection the
        // distance only sets the scale, so z does not count.
        let (r, u, f) = cam.basis();
        let tan = (FOV.to_radians() / 2.0).tan();
        let aspect = (w / h.max(1.0)).max(1e-3);
        let need = (0..8)
            .map(|k| {
                let c = [
                    if k & 1 == 0 { lo[0] } else { hi[0] },
                    if k & 2 == 0 { lo[1] } else { hi[1] },
                    if k & 4 == 0 { lo[2] } else { hi[2] },
                ];
                let v = sub(c, target);
                if ortho {
                    return (dot(v, r).abs() / (tan * aspect)).max(dot(v, u).abs() / tan);
                }
                // Its depth from the eye is the distance plus how far it lies beyond the target;
                // and it stays well in front of the eye.
                let beyond = dot(v, f);
                ((dot(v, r).abs() / (tan * aspect)).max(dot(v, u).abs() / tan) - beyond).max(10.0 - beyond)
            })
            .fold(1.0, f64::max);
        cam.distance = need * 1.06;
        cam
    }

    /// Unit vectors right, up and forward (into the screen).
    pub fn basis(&self) -> (V3, V3, V3) {
        let p = self.pitch.clamp(-89.9, 89.9).to_radians();
        let y = self.yaw.to_radians();
        let back = [p.cos() * y.sin(), -p.cos() * y.cos(), p.sin()];
        let f = [-back[0], -back[1], -back[2]];
        let r = norm(cross(f, [0.0, 0.0, 1.0]));
        let u = cross(r, f);
        (r, u, f)
    }

    pub fn eye(&self) -> V3 {
        let (_, _, f) = self.basis();
        [0, 1, 2].map(|k| self.target[k] - f[k] * self.distance)
    }

    /// Pixels per mm at the target, for an image `h` pixels high.
    pub fn scale(&self, h: f64) -> f64 {
        h / 2.0 / ((FOV.to_radians() / 2.0).tan() * self.distance)
    }
}

/// Screen position and depth of world points, for one camera and image size.
pub struct Projector {
    eye: V3,
    r: V3,
    u: V3,
    f: V3,
    cx: f64,
    cy: f64,
    focal: f64,
    ortho: Option<f64>,
}

/// Points closer than this to the eye are not drawn (mm).
const NEAR: f64 = 1.0;

impl Projector {
    pub fn new(cam: &Camera, w: f64, h: f64) -> Self {
        let (r, u, f) = cam.basis();
        let focal = h / 2.0 / (FOV.to_radians() / 2.0).tan();
        Self {
            eye: cam.eye(),
            r,
            u,
            f,
            cx: w / 2.0,
            cy: h / 2.0,
            focal,
            ortho: cam.ortho.then(|| cam.scale(h)),
        }
    }

    /// The world point at screen point (x, y) and depth `z` (as `project` gives it).
    fn unproject(&self, x: f64, y: f64, z: f64) -> V3 {
        let (sx, sy) = match self.ortho {
            Some(s) => ((x - self.cx) / s, (self.cy - y) / s),
            None => (
                (x - self.cx) * z / self.focal,
                (self.cy - y) * z / self.focal,
            ),
        };
        [0, 1, 2].map(|k| self.eye[k] + self.r[k] * sx + self.u[k] * sy + self.f[k] * z)
    }

    /// [x px, y px, depth mm]; None behind the eye.
    pub fn project(&self, p: V3) -> Option<[f64; 3]> {
        let v = sub(p, self.eye);
        let (x, y, z) = (dot(v, self.r), dot(v, self.u), dot(v, self.f));
        if let Some(s) = self.ortho {
            return Some([self.cx + x * s, self.cy - y * s, z]);
        }
        (z > NEAR).then(|| {
            [
                self.cx + x / z * self.focal,
                self.cy - y / z * self.focal,
                z,
            ]
        })
    }

    /// The world direction of an axis as a 2D screen direction (for the axes sign).
    pub fn direction(&self, d: V3) -> [f64; 2] {
        [dot(d, self.r), -dot(d, self.u)]
    }

    /// The world point on the level plane z = `z0` under screen point (x, y); None when the ray misses it.
    pub fn floor_point(&self, x: f64, y: f64, z0: f64) -> Option<V3> {
        let (origin, dir) = self.ray(x, y);
        if dir[2].abs() < 1e-9 {
            return None;
        }
        let t = (z0 - origin[2]) / dir[2];
        (t > 0.0).then(|| [0, 1, 2].map(|k| origin[k] + dir[k] * t))
    }

    /// The ray through screen point (x, y): where it starts and its unit direction.
    pub fn ray(&self, x: f64, y: f64) -> (V3, V3) {
        let (dx, dy) = (x - self.cx, self.cy - y);
        match self.ortho {
            Some(s) => (
                [0, 1, 2].map(|k| self.eye[k] + self.r[k] * dx / s + self.u[k] * dy / s),
                self.f,
            ),
            None => (
                self.eye,
                norm([0, 1, 2].map(|k| {
                    self.f[k] + self.r[k] * dx / self.focal + self.u[k] * dy / self.focal
                })),
            ),
        }
    }
}

/// What a part is drawn with.
#[derive(Clone)]
pub struct Colours {
    pub face: [u8; 3],
    /// The cut walls: charred on wood, else the face colour.
    pub wall: [u8; 3],
    pub edge: [u8; 3],
    pub burn: [u8; 3],
    pub score: [u8; 3],
    /// 1 = solid; less is see-through.
    pub alpha: f64,
    /// The material's texture on the top and bottom faces (see `library::textures`).
    pub texture: Option<Arc<Loaded>>,
}

/// The parts' geometry and colours, built once per document change. Each part's own shape is
/// kept between changes, so moving or turning parts only places them again.
#[derive(Default)]
pub struct Scene {
    pub parts: Vec<(Solid, Colours)>,
    pub bounds: Option<[V3; 2]>,
    /// Each part's label ("#id name"), by part id.
    pub names: HashMap<u64, String>,
    /// Boxes drawn in red over everything (interference found by the check).
    pub alerts: Vec<[V3; 2]>,
    /// Parts tinted red (they interfere).
    pub warn: Vec<u64>,
    local: HashMap<u64, (SolidKey, Solid)>,
    /// The sun's view of the parts, for shadows, and the sun's place and the picture's size it
    /// was made for (made again when the view turns).
    shadow: std::cell::RefCell<Option<(ShadowKey, Shadow)>>,
}

/// The sun's yaw and pitch (whole degrees) and the size of its depth picture.
type ShadowKey = (i64, i64, usize);

/// Where the sun is, from the viewer: degrees to the left (around Z) and above the floor. It
/// follows the view, so the side you look at is lit.
const SUN: (f64, f64) = (-40.0, 55.0);
/// Light every face gets, and how much more the sun adds (shaded look).
const AMBIENT: f64 = 0.5;
const DIRECT: f64 = 0.55;
/// Marks the floor in the part-id buffer (it takes shadows but is not a part).
const FLOOR: u64 = u64::MAX;

/// The sun's depth picture: how far it sees before hitting a part.
struct Shadow {
    pr: Projector,
    depth: Vec<f32>,
    px: usize,
    /// How much nearer than the sun's depth still counts as lit (mm).
    slack: f32,
}

impl Shadow {
    fn new(scene: &Scene, (yaw, pitch): (f64, f64), px: usize) -> Shadow {
        let b = floor_box(scene.bounds);
        let cam = Camera::fit(Some(b), yaw, pitch, px as f64, px as f64, true);
        let pr = Projector::new(&cam, px as f64, px as f64);
        let cmds: Vec<Cmd> = scene
            .parts
            .iter()
            .filter(|(_, c)| c.alpha >= 1.0)
            .flat_map(|(solid, _)| solid.faces.iter())
            .flat_map(|tri| Cmd::tri(&pr, tri, [0; 3], 1, 0.0, 0.0, 1.0))
            .collect();
        let mut buf = Buffers::new(px, px);
        in_bands(&mut buf, px, &|r: &mut Raster| {
            r.clear([0; 3]);
            r.perspective = false;
            cmds.iter().for_each(|c| r.run(c));
        });
        // Three samples' width (mm), at least 0.8 mm.
        let texel = pr.ortho.map_or(1.0, |s| 1.0 / s);
        Shadow {
            pr,
            depth: buf.depth,
            px,
            slack: (3.0 * texel).max(0.8) as f32,
        }
    }

    /// How much of the sun reaches a world point: 0 in shadow, 1 in the sun (soft at the edges).
    fn light(&self, p: V3) -> f32 {
        let Some([x, y, z]) = self.pr.project(p) else {
            return 1.0;
        };
        let (x, y) = (x as isize, y as isize);
        let (mut lit, mut n) = (0, 0);
        for dy in -1..=1 {
            for dx in -1..=1 {
                let (sx, sy) = (x + dx, y + dy);
                if sx < 0 || sy < 0 || sx >= self.px as isize || sy >= self.px as isize {
                    continue;
                }
                n += 1;
                // Some slack, so a face does not shadow itself: a sun picture's sample covers a
                // patch of a face that slopes away (stripes, "shadow acne") unless the slack grows
                // with the patch's size.
                if z as f32 <= self.depth[sy as usize * self.px + sx as usize] + self.slack {
                    lit += 1;
                }
            }
        }
        if n == 0 { 1.0 } else { lit as f32 / n as f32 }
    }
}

/// The floor around the parts (as the grid shows it), and the parts' box.
fn floor_box(b: Option<[V3; 2]>) -> [V3; 2] {
    let [lo, hi] = b.unwrap_or([[0.0; 3], [100.0, 100.0, 0.0]]);
    let pad = ((hi[0] - lo[0]).max(hi[1] - lo[1]) * 0.25).max(20.0);
    [
        [lo[0] - pad, lo[1] - pad, lo[2].min(0.0)],
        [hi[0] + pad, hi[1] + pad, hi[2].max(0.0)],
    ]
}

impl Scene {
    pub fn new(s: &State, lib: &Library) -> Scene {
        let mut scene = Scene::default();
        scene.update(s, lib);
        scene
    }

    /// Follow the document: rebuild the parts whose shape changed, place them all again.
    pub fn update(&mut self, s: &State, lib: &Library) {
        let material = s.material.as_deref().and_then(|id| lib.material(id));
        // The laser chars the walls it cuts through wood; acrylic, metal and the like stay clean.
        let chars = material.is_some_and(|m| matches!(m.category, Category::Wood | Category::Plywood));
        self.local.retain(|id, _| s.part(*id).is_some());
        let mut parts = Vec::with_capacity(s.parts.len());
        for p in &s.parts {
            let key = s.solid_key(p, lib);
            if self.local.get(&p.id).is_none_or(|(k, _)| *k != key) {
                self.local.insert(p.id, (key, s.local_solid(p, lib)));
            }
            let pal = p
                .color
                .map_or_else(|| sheet_palette(material, true), colour_palette);
            let burn = material
                .and_then(|m| m.burn_colour)
                .filter(|_| p.color.is_none())
                .unwrap_or(pal.burn);
            let edge = pal.sheet.map(|v| (v as f64 * 0.35) as u8);
            let wall = if chars { burn } else { pal.sheet };
            parts.push((
                self.local[&p.id].1.placed(p),
                Colours {
                    face: pal.sheet,
                    wall,
                    edge,
                    burn,
                    score: pal.score,
                    alpha: p.opacity.unwrap_or(1.0).clamp(0.05, 1.0),
                    // A part with its own colour shows that instead.
                    texture: material.and_then(|m| m.texture.as_ref()).filter(|_| p.color.is_none()).and_then(textures::load),
                },
            ));
        }
        self.parts = parts;
        self.bounds = s.assembly_bounds(lib);
        self.shadow = Default::default();
        self.names = s
            .parts
            .iter()
            .map(|p| {
                (
                    p.id,
                    if p.name.is_empty() {
                        format!("#{}", p.id)
                    } else {
                        format!("#{} {}", p.id, p.name)
                    },
                )
            })
            .collect();
    }

    /// Show the interference `check` found: the parts tinted red, the overlaps boxed.
    pub fn show_clashes(&mut self, report: &crate::model::assembly::Report) {
        self.alerts = report.interference.iter().map(|c| c.region).collect();
        self.warn = report
            .interference
            .iter()
            .flat_map(|c| [c.a, c.b])
            .collect();
    }

    /// A copy with every part moved away from the assembly's middle sideways and from its bottom
    /// upward, `factor` times its distance from there (an exploded view; 0 = as assembled).
    pub fn exploded(&self, factor: f64) -> Scene {
        let Some([lo, hi]) = self.bounds else {
            return self.copy();
        };
        let mid = [0, 1, 2].map(|k| (lo[k] + hi[k]) / 2.0);
        let mut out = self.copy();
        for (solid, _) in &mut out.parts {
            let Some([a, b]) = solid_bounds(solid) else {
                continue;
            };
            // Sideways from the middle, but up from the bottom: nothing goes through the floor,
            // and stacked layers spread upward.
            let from = [mid[0], mid[1], lo[2]];
            let d = [0, 1, 2].map(|k| ((a[k] + b[k]) / 2.0 - from[k]) * factor);
            solid.shift(d);
        }
        out.bounds = out.drawn_bounds().or(self.bounds);
        out
    }

    /// The box around what is drawn of the parts (after a section, what is left).
    fn drawn_bounds(&self) -> Option<[V3; 2]> {
        self.parts
            .iter()
            .filter_map(|(s, _)| solid_bounds(s))
            .reduce(|a, b| {
                [
                    [0, 1, 2].map(|k| a[0][k].min(b[0][k])),
                    [0, 1, 2].map(|k| a[1][k].max(b[1][k])),
                ]
            })
    }

    /// A copy cut open: everything with coordinate `axis` (0 = x, 1 = y, 2 = z) beyond `at` taken
    /// away (`keep_above`: below it), to look inside.
    pub fn sectioned(&self, axis: usize, at: f64, keep_above: bool) -> Scene {
        let side = |p: &V3| {
            if keep_above {
                p[axis] - at
            } else {
                at - p[axis]
            }
        };
        let mut out = self.copy();
        for (solid, _) in &mut out.parts {
            solid.faces = solid
                .faces
                .iter()
                .flat_map(|t| clip_triangle(t, &side))
                .collect();
            solid.marks = solid
                .marks
                .iter()
                .flat_map(|t| clip_triangle(t, &side))
                .collect();
            solid.edges = solid
                .edges
                .iter()
                .filter_map(|l| clip_line(l, &side))
                .collect();
            solid.scores = solid
                .scores
                .iter()
                .filter_map(|l| clip_line(l, &side))
                .collect();
        }
        out
    }

    pub fn copy(&self) -> Scene {
        Scene {
            parts: self.parts.clone(),
            bounds: self.bounds,
            names: self.names.clone(),
            alerts: self.alerts.clone(),
            warn: self.warn.clone(),
            local: HashMap::new(),
            shadow: Default::default(),
        }
    }
}

/// The box around a solid's faces.
fn solid_bounds(s: &Solid) -> Option<[V3; 2]> {
    (!s.faces.is_empty()).then(|| crate::model::assembly::bounds(s.faces.iter().flatten().copied()))
}

/// The part of a triangle where `side` ≥ 0, as triangles (Sutherland–Hodgman against one plane).
fn clip_triangle(t: &[V3; 3], side: &impl Fn(&V3) -> f64) -> Vec<[V3; 3]> {
    let d = t.each_ref().map(side);
    let mut poly: Vec<V3> = Vec::with_capacity(4);
    for k in 0..3 {
        let (a, b, da, db) = (t[k], t[(k + 1) % 3], d[k], d[(k + 1) % 3]);
        if da >= 0.0 {
            poly.push(a);
        }
        if (da >= 0.0) != (db >= 0.0) {
            let f = da / (da - db);
            poly.push([0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * f));
        }
    }
    (1..poly.len().saturating_sub(1))
        .map(|k| [poly[0], poly[k], poly[k + 1]])
        .collect()
}

fn clip_line(l: &[V3; 2], side: &impl Fn(&V3) -> f64) -> Option<[V3; 2]> {
    let (da, db) = (side(&l[0]), side(&l[1]));
    let cut = |f: f64| [0, 1, 2].map(|i| l[0][i] + (l[1][i] - l[0][i]) * f);
    match (da >= 0.0, db >= 0.0) {
        (true, true) => Some(*l),
        (false, false) => None,
        (true, false) => Some([l[0], cut(da / (da - db))]),
        (false, true) => Some([cut(da / (da - db)), l[1]]),
    }
}

/// A rendered picture: RGBA pixels and, per pixel, the id of the part drawn there (0 = none).
pub struct Frame {
    pub rgba: Vec<u8>,
    pub ids: Vec<u64>,
}

/// How the picture looks around the parts.
#[derive(Clone, Copy, Debug)]
pub struct Look {
    pub background: [u8; 3],
    pub grid: [u8; 3],
    /// Tint for the selected part.
    pub accent: [u8; 3],
    /// Write each part's label ("#id name") on it.
    pub labels: bool,
    /// Shaded: light from the sun with shadows, a floor, soft edges (a picture of the finished
    /// piece), instead of the plain working view.
    pub shaded: bool,
    /// Draw the floor (its grid, or the shaded floor with the shadows).
    pub floor: bool,
    /// Show the materials' textures.
    pub textures: bool,
    /// Draw the parts' outline edges.
    pub edges: bool,
}

impl Default for Look {
    fn default() -> Self {
        Look {
            background: [238, 238, 236],
            grid: [214, 214, 210],
            accent: [40, 110, 230],
            labels: false,
            shaded: false,
            floor: true,
            textures: true,
            edges: true,
        }
    }
}

/// Draw `scene` from `cam` into a `w` × `h` picture, `ss` samples per pixel side (antialiasing).
pub fn render(
    scene: &Scene,
    cam: &Camera,
    w: usize,
    h: usize,
    ss: usize,
    selected: &[u64],
    look: &Look,
) -> Frame {
    render_window(scene, cam, [w, h], [0, 0, w, h], ss, selected, look)
}

/// Draw the part `[x, y, w, h]` of what `cam` shows in a `full` picture (pixels): a cut-out at
/// that picture's scale, without drawing the rest.
pub fn render_window(
    scene: &Scene,
    cam: &Camera,
    full: [usize; 2],
    [x, y, w, h]: [usize; 4],
    ss: usize,
    selected: &[u64],
    look: &Look,
) -> Frame {
    let ss = ss.max(1);
    let (bw, bh) = (w * ss, h * ss);
    let mut pr = Projector::new(cam, (full[0] * ss) as f64, (full[1] * ss) as f64);
    pr.cx -= (x * ss) as f64;
    pr.cy -= (y * ss) as f64;
    let (_, _, fwd) = cam.basis();
    // A key light from above and to the left, plus a little light from the eye.
    let (cr, cu, _) = cam.basis();
    let key =
        norm([0, 1, 2].map(|k| -cr[k] * 0.35 + cu[k] * 0.5 - fwd[k] * 0.3 + [0.0, 0.0, 0.6][k]));
    let line_w = ss as f64;
    // Shaded: a fixed sun (shadows stay put while the view turns), a floor to cast them on.
    // Whole degrees, so the shadows are not made again for every small turn.
    let sun_at = ((cam.yaw + SUN.0).round(), SUN.1);
    let sun = {
        let (_, _, f) = Camera {
            target: [0.0; 3],
            yaw: sun_at.0,
            pitch: sun_at.1,
            distance: 1.0,
            ortho: true,
        }
        .basis();
        f.map(|v| -v)
    };
    // Solid parts first, then the see-through ones over them, farthest first.
    let mut order: Vec<&(Solid, Colours)> = scene.parts.iter().collect();
    let far = |s: &Solid| {
        solid_bounds(s).map_or(0.0, |[a, b]| {
            dot(sub([0, 1, 2].map(|k| (a[k] + b[k]) / 2.0), cam.eye()), fwd)
        })
    };
    order.sort_by(|a, b| {
        (a.1.alpha < 1.0)
            .cmp(&(b.1.alpha < 1.0))
            .then(if a.1.alpha < 1.0 {
                far(&b.0).total_cmp(&far(&a.0))
            } else {
                std::cmp::Ordering::Equal
            })
    });
    // The sun's depth picture, made before the picture is split up (the scene keeps it).
    let mut cache = scene.shadow.borrow_mut();
    if look.shaded {
        // A coarser sun picture while the view moves (one sample per pixel).
        let px = if ss > 1 { 2048 } else { 1024 };
        let key = (sun_at.0 as i64, sun_at.1 as i64, px);
        if cache.as_ref().is_none_or(|(k, _)| *k != key) {
            *cache = Some((key, Shadow::new(scene, sun_at, px)));
        }
    }
    let shadow = cache.as_ref().filter(|_| look.shaded).map(|(_, s)| s);
    let (bounds, warn, alerts, names) = (scene.bounds, &scene.warn, &scene.alerts, &scene.names);
    // Everything projected once, in drawing order; then drawn into bands of rows side by side.
    let mut cmds: Vec<Cmd> = Vec::new();
    {
        if look.shaded && look.floor {
            let [lo, hi] = floor_box(bounds);
            // The floor is the background where the sun reaches it: only the shadows show.
            let lit = DIRECT as f32 * sun[2] as f32;
            let q = [
                [lo[0], lo[1], 0.0],
                [hi[0], lo[1], 0.0],
                [hi[0], hi[1], 0.0],
                [lo[0], hi[1], 0.0],
            ];
            for tri in [[q[0], q[1], q[2]], [q[0], q[2], q[3]]] {
                cmds.extend(Cmd::tri(&pr, &tri, look.background, FLOOR, 0.0, lit, 1.0));
            }
        }
        if !look.shaded && look.floor {
            floor_grid(&mut cmds, &pr, bounds, look.grid, line_w);
        }
        for (solid, c) in &order {
            let alpha = c.alpha as f32;
            let chosen = selected.contains(&solid.part);
            let warned = warn.contains(&solid.part);
            let tint = |rgb: [u8; 3], t: f64| match () {
                _ if chosen => mix(rgb, look.accent, t),
                _ if warned => mix(rgb, ALERT, t * 1.5),
                _ => rgb,
            };
            // The material's texture on the top and bottom (not when tinted or switched off).
            let texture = c.texture.clone().filter(|_| look.textures && !chosen && !warned);
            let ratio = |to: [u8; 3]| -> [f32; 3] { std::array::from_fn(|k| (to[k] as f32 + 1.0) / (c.face[k] as f32 + 1.0)) };
            // The world directions in which sheet x and y grow (for the bump map's slope).
            let [tx, ty, _] = solid.to_sheet.map(|r| [r[0], r[1], r[2]]);
            for tri in &solid.faces {
                let mut n = norm(cross(sub(tri[1], tri[0]), sub(tri[2], tri[0])));
                let wall = dot(n, solid.up).abs() < 0.5;
                let base = if wall { c.wall } else { c.face };
                let mut lit = 0.0;
                let light = if look.shaded {
                    // The side of the face we see.
                    if dot(n, fwd) > 0.0 {
                        n = n.map(|v| -v);
                    }
                    let direct = DIRECT * dot(n, sun).max(0.0);
                    lit = direct as f32;
                    AMBIENT + 0.08 * dot(n, fwd).abs() + direct
                } else {
                    0.55 + 0.33 * dot(n, key).abs() + 0.17 * dot(n, fwd).abs()
                };
                let rgb = tint(base, 0.3).map(|v| (v as f64 * light).min(255.0) as u8);
                let made = Cmd::tri(&pr, tri, rgb, solid.part, 0.0, lit, alpha);
                match texture.as_ref() {
                    // A cut wall with the side picture: along the sheet axis the wall runs
                    // with, up through the thickness.
                    Some(t) if wall && t.side.is_some() => {
                        let axis = if dot(n, tx).abs() > dot(n, ty).abs() { 1 } else { 0 };
                        let tl = TexLook { tex: t.clone(), plain: c.wall.map(|v| v as f32), tint: [1.0; 3], light: light as f32, bump: [0.0; 2], side: Some((axis, solid.thickness)) };
                        cmds.extend(made.into_iter().map(|m| m.textured(&pr, solid, &tl)));
                    }
                    Some(t) if !wall => {
                        // The light the bump map's slope takes away: the light's share along
                        // sheet x and y (a 1 mm high bump), on the side the face shows.
                        let (l, w) = if look.shaded { (sun, if dot(n, sun) > 0.0 { DIRECT } else { 0.0 }) } else { (key, 0.33 * dot(n, key).signum()) };
                        let side = dot(n, solid.up).signum();
                        let tl = TexLook {
                            tex: t.clone(),
                            plain: c.face.map(|v| v as f32),
                            tint: [1.0; 3],
                            light: light as f32,
                            bump: [(w * side * dot(tx, l)) as f32, (w * side * dot(ty, l)) as f32],
                            side: None,
                        };
                        cmds.extend(made.into_iter().map(|m| m.textured(&pr, solid, &tl)));
                    }
                    _ => cmds.extend(made),
                }
            }
            for tri in &solid.marks {
                let made = Cmd::tri(&pr, tri, tint(c.burn, 0.2), solid.part, 2e-4, 0.0, alpha);
                match &texture {
                    // Engraving darkens the texture as the burn colour darkens the plain sheet,
                    // in the light the face gets.
                    Some(t) => {
                        let n = norm(cross(sub(tri[1], tri[0]), sub(tri[2], tri[0])));
                        let light = if look.shaded {
                            AMBIENT + 0.08 * dot(n, fwd).abs() + DIRECT * dot(if dot(n, fwd) > 0.0 { n.map(|v| -v) } else { n }, sun).max(0.0)
                        } else {
                            0.55 + 0.33 * dot(n, key).abs() + 0.17 * dot(n, fwd).abs()
                        };
                        let tl = TexLook { tex: t.clone(), plain: c.face.map(|v| v as f32), tint: ratio(c.burn), light: light as f32, bump: [0.0; 2], side: None };
                        cmds.extend(made.into_iter().map(|m| m.textured(&pr, solid, &tl)));
                    }
                    None => cmds.extend(made),
                }
            }
            let score_look = texture.as_ref().map(|t| TexLook { tex: t.clone(), plain: c.face.map(|v| v as f32), tint: ratio(c.score), light: 1.0, bump: [0.0; 2], side: None });
            for l in &solid.scores {
                let made = Cmd::line(&pr, l, tint(c.score, 0.2), line_w, 1e-3, alpha);
                cmds.extend(made.map(|m| match &score_look {
                    Some(tl) => m.textured(&pr, solid, tl),
                    None => m,
                }));
            }
            let edge = match () {
                _ if chosen => look.accent,
                // Soft edges: enough to read the parts, not a drawing.
                _ if look.shaded => mix(c.edge, c.face, 0.6),
                _ => c.edge,
            };
            for l in solid.edges.iter().filter(|_| look.edges || chosen) {
                cmds.extend(Cmd::line(&pr, l, edge, line_w, 1e-3, alpha));
            }
        }
    }
    let draw = |r: &mut Raster| {
        r.clear(look.background);
        r.perspective = pr.ortho.is_none();
        for c in &cmds {
            r.run(c);
        }
        r.alpha = 1.0;
        if let Some(shadow) = shadow {
            for i in 0..r.rgb.len() {
                let d = r.depth[i];
                if r.ids[i] == 0 || !d.is_finite() || r.lit[i] <= 0.0 {
                    continue;
                }
                let p = pr.unproject((i % bw) as f64 + 0.5, (r.oy + i / bw) as f64 + 0.5, d as f64);
                let seen = shadow.light(p);
                if seen < 1.0 {
                    // Take away the part of the light the sun gave.
                    let k = (AMBIENT as f32 + r.lit[i] * seen) / (AMBIENT as f32 + r.lit[i]);
                    r.rgb[i] = r.rgb[i].map(|v| (v as f32 * k) as u8);
                }
            }
        }
        // Overlaps show through everything.
        for [lo, hi] in alerts {
            let c = |k: usize| {
                [
                    if k & 1 == 0 { lo[0] } else { hi[0] },
                    if k & 2 == 0 { lo[1] } else { hi[1] },
                    if k & 4 == 0 { lo[2] } else { hi[2] },
                ]
            };
            for (a, b) in [
                (0, 1),
                (2, 3),
                (4, 5),
                (6, 7),
                (0, 2),
                (1, 3),
                (4, 6),
                (5, 7),
                (0, 4),
                (1, 5),
                (2, 6),
                (3, 7),
            ] {
                r.line(&pr, &[c(a), c(b)], ALERT, line_w * 2.0, 1.0);
            }
        }
        if look.labels {
            for (solid, _) in &order {
                let (Some([a, b]), Some(name)) = (solid_bounds(solid), names.get(&solid.part))
                else {
                    continue;
                };
                if let Some(at) = pr.project([0, 1, 2].map(|k| (a[k] + b[k]) / 2.0)) {
                    r.label([at[0], at[1]], name, 13.0 * ss as f64, look.background);
                }
            }
        }
    };
    let mut buf = Buffers::new(bw, bh);
    let bands = in_bands(&mut buf, ss, &draw);
    buf.finish(w, h, ss, bands)
}

/// Draw into `buf` in bands of rows side by side, one per thread (a small picture is one band);
/// a band's height is a multiple of `ss` (whole pixels). Returns how many bands it used.
fn in_bands(buf: &mut Buffers, ss: usize, draw: &(dyn Fn(&mut Raster) + Sync)) -> usize {
    let (bw, bh) = (buf.w, buf.rgb.len() / buf.w.max(1));
    let h = bh / ss.max(1);
    let threads = std::thread::available_parallelism().map_or(1, |t| t.get());
    let bands = threads.min((bw * bh / 100_000).max(1)).min(h.max(1));
    let rows = h.div_ceil(bands) * ss;
    let parts = buf.bands(rows);
    if parts.len() == 1 {
        parts.into_iter().for_each(|mut r| draw(&mut r));
    } else {
        std::thread::scope(|scope| {
            for mut r in parts {
                scope.spawn(move || draw(&mut r));
            }
        });
    }
    bands
}

/// The colour of interference.
const ALERT: [u8; 3] = [220, 40, 40];

/// Grid lines on the floor every 10 mm (100 mm lines darker), around the parts.
fn floor_grid(cmds: &mut Vec<Cmd>, pr: &Projector, b: Option<[V3; 2]>, rgb: [u8; 3], w: f64) {
    let [lo, hi] = b.unwrap_or([[0.0; 3], [100.0, 100.0, 0.0]]);
    let pad = ((hi[0] - lo[0]).max(hi[1] - lo[1]) * 0.25).max(20.0);
    let step = 10.0;
    let (x0, x1) = (
        ((lo[0] - pad) / step).floor() * step,
        ((hi[0] + pad) / step).ceil() * step,
    );
    let (y0, y1) = (
        ((lo[1] - pad) / step).floor() * step,
        ((hi[1] + pad) / step).ceil() * step,
    );
    let strong = rgb.map(|v| v.saturating_sub(22));
    let mut x = x0;
    while x <= x1 + 1e-9 {
        let c = if (x / 100.0).round() * 100.0 == x {
            strong
        } else {
            rgb
        };
        cmds.extend(Cmd::line(pr, &[[x, y0, 0.0], [x, y1, 0.0]], c, w * 0.75, 1e-3, 1.0));
        x += step;
    }
    let mut y = y0;
    while y <= y1 + 1e-9 {
        let c = if (y / 100.0).round() * 100.0 == y {
            strong
        } else {
            rgb
        };
        cmds.extend(Cmd::line(pr, &[[x0, y, 0.0], [x1, y, 0.0]], c, w * 0.75, 1e-3, 1.0));
        y += step;
    }
}

/// A triangle or line projected once and drawn into every band it crosses.
enum Cmd {
    Tri {
        p: [[f64; 3]; 3],
        rgb: [u8; 3],
        id: u64,
        bias: f64,
        sun: f32,
        alpha: f32,
        /// Its rows: lowest and highest y.
        y: [f64; 2],
        tex: Option<Box<Tex>>,
    },
    Line {
        p: [[f64; 3]; 2],
        rgb: [u8; 3],
        width: f64,
        bias: f64,
        alpha: f32,
        y: [f64; 2],
        tex: Option<Box<Tex>>,
    },
}

/// How a part's material texture colours a triangle or line, per sample.
#[derive(Clone)]
struct TexLook {
    tex: Arc<Loaded>,
    /// The colour without a picture (a bump map alone).
    plain: [f32; 3],
    /// The picture's colour is multiplied by this (1 on the face; darker for engraving and scores).
    tint: [f32; 3],
    /// The light on the face (as the plain colour gets it).
    light: f32,
    /// How the bump map's slope along sheet x and y takes light away.
    bump: [f32; 2],
    /// A cut wall: its side picture, along sheet x (0) or y (1), up through `thickness` mm.
    side: Option<(usize, f64)>,
}

/// A `TexLook` with where the corners lie on the sheet (mm, and height in the material); a line
/// uses the first two.
struct Tex {
    look: TexLook,
    at: [[f64; 3]; 3],
}

impl Tex {
    /// The colour at weights `w` of the corners.
    fn colour(&self, w: [f64; 3]) -> [u8; 3] {
        let p: [f64; 3] = std::array::from_fn(|k| w[0] * self.at[0][k] + w[1] * self.at[1][k] + w[2] * self.at[2][k]);
        let (x, y) = (p[0], p[1]);
        let t = &self.look;
        if let Some((axis, thickness)) = t.side {
            let base = t.tex.side_colour(p[axis], p[2] / thickness.max(1e-9)).unwrap_or(t.plain);
            return std::array::from_fn(|k| (base[k] * t.tint[k] * t.light.max(0.0)).clamp(0.0, 255.0) as u8);
        }
        let base = t.tex.colour(x, y).unwrap_or(t.plain);
        let mut light = t.light;
        if let Some([sx, sy]) = t.tex.slope(x, y) {
            light -= sx as f32 * t.bump[0] + sy as f32 * t.bump[1];
        }
        std::array::from_fn(|k| (base[k] * t.tint[k] * light.max(0.0)).clamp(0.0, 255.0) as u8)
    }
}

impl Cmd {
    /// A world triangle projected. One that reaches behind the eye is cut a little in front of the
    /// near plane, so the part in front still shows (and every corner projects).
    fn tri(pr: &Projector, tri: &[V3; 3], rgb: [u8; 3], id: u64, bias: f64, sun: f32, alpha: f32) -> Vec<Cmd> {
        let make = |t: &[V3; 3]| {
            let (Some(a), Some(b), Some(c)) = (pr.project(t[0]), pr.project(t[1]), pr.project(t[2])) else {
                return None;
            };
            let y = [a[1].min(b[1]).min(c[1]), a[1].max(b[1]).max(c[1])];
            Some(Cmd::Tri { p: [a, b, c], rgb, id, bias, sun, alpha, y, tex: None })
        };
        match make(tri) {
            Some(c) => vec![c],
            None if pr.ortho.is_none() => {
                let side = |p: &V3| dot(sub(*p, pr.eye), pr.f) - NEAR * 1.5;
                clip_triangle(tri, &side).iter().filter_map(make).collect()
            }
            None => Vec::new(),
        }
    }

    /// A world line projected, the part behind the eye cut off.
    fn line(pr: &Projector, l: &[V3; 2], rgb: [u8; 3], width: f64, bias: f64, alpha: f32) -> Option<Cmd> {
        let l = if pr.ortho.is_none() {
            let side = |p: &V3| dot(sub(*p, pr.eye), pr.f) - NEAR * 1.5;
            clip_line(l, &side)?
        } else {
            *l
        };
        let (a, b) = (pr.project(l[0])?, pr.project(l[1])?);
        Some(Cmd::Line { p: [a, b], rgb, width, bias, alpha, y: [a[1].min(b[1]), a[1].max(b[1])], tex: None })
    }

    /// Coloured by a texture: where its corners lie on `solid`'s sheet, from their projection.
    fn textured(mut self, pr: &Projector, solid: &Solid, look: &TexLook) -> Cmd {
        let sheet = |q: [f64; 3]| solid.sheet(pr.unproject(q[0], q[1], q[2]));
        match &mut self {
            Cmd::Tri { p, tex, .. } => *tex = Some(Box::new(Tex { look: look.clone(), at: p.map(sheet) })),
            Cmd::Line { p, tex, .. } => {
                let (a, b) = (sheet(p[0]), sheet(p[1]));
                *tex = Some(Box::new(Tex { look: look.clone(), at: [a, b, b] }));
            }
        }
        self
    }
}

/// The colour, depth and part id buffers.
/// A picture's colour, depth, part id and sunlight per sample.
struct Buffers {
    w: usize,
    rgb: Vec<[u8; 3]>,
    depth: Vec<f32>,
    ids: Vec<u64>,
    lit: Vec<f32>,
}

impl Buffers {
    /// Average `ss` × `ss` samples into each pixel, in `bands` bands of rows side by side.
    fn finish(&self, w: usize, h: usize, ss: usize, bands: usize) -> Frame {
        let mut rgba = vec![0u8; w * h * 4];
        let mut ids = vec![0u64; w * h];
        let rows = h.div_ceil(bands.max(1)).max(1);
        let n = (ss * ss) as u32;
        let band = |y0: usize, rgba: &mut [u8], out: &mut [u64]| {
            for (dy, (line, idl)) in rgba.chunks_mut(w * 4).zip(out.chunks_mut(w)).enumerate() {
                let y = y0 + dy;
                for x in 0..w {
                    let mut sum = [0u32; 3];
                    for sy in 0..ss {
                        let row = (y * ss + sy) * self.w + x * ss;
                        for p in &self.rgb[row..row + ss] {
                            (0..3).for_each(|k| sum[k] += p[k] as u32);
                        }
                    }
                    let px = &mut line[x * 4..x * 4 + 4];
                    px[..3].copy_from_slice(&sum.map(|v| (v / n) as u8));
                    px[3] = 255;
                    let id = self.ids[(y * ss + ss / 2) * self.w + x * ss + ss / 2];
                    idl[x] = if id == FLOOR { 0 } else { id };
                }
            }
        };
        if bands <= 1 {
            band(0, &mut rgba, &mut ids);
        } else {
            let band = &band;
            std::thread::scope(|scope| {
                for (k, (c, i)) in rgba.chunks_mut(w * 4 * rows).zip(ids.chunks_mut(w * rows)).enumerate() {
                    scope.spawn(move || band(k * rows, c, i));
                }
            });
        }
        Frame { rgba, ids }
    }

    /// Zeroed (cheap to get from the system); each band fills in the background and an empty
    /// depth itself (`Raster::clear`), side by side.
    fn new(w: usize, h: usize) -> Self {
        Buffers { w, rgb: vec![[0; 3]; w * h], depth: vec![0.0; w * h], ids: vec![0; w * h], lit: vec![0.0; w * h] }
    }

    /// The picture as bands of `rows` rows, to draw into side by side.
    fn bands(&mut self, rows: usize) -> Vec<Raster<'_>> {
        let rows = rows.max(1);
        let n = self.w * rows;
        let w = self.w;
        self.rgb
            .chunks_mut(n)
            .zip(self.depth.chunks_mut(n))
            .zip(self.ids.chunks_mut(n))
            .zip(self.lit.chunks_mut(n))
            .enumerate()
            .map(|(k, (((rgb, depth), ids), lit))| Raster {
                w,
                h: rgb.len() / w,
                oy: k * rows,
                rgb,
                depth,
                ids,
                lit,
                perspective: true,
                sun: 0.0,
                alpha: 1.0,
            })
            .collect()
    }
}

/// One band of rows of a picture's buffers, to draw into.
struct Raster<'a> {
    w: usize,
    h: usize,
    /// The first row of the picture this band holds (rows `oy`..`oy + h`).
    oy: usize,
    rgb: &'a mut [[u8; 3]],
    depth: &'a mut [f32],
    ids: &'a mut [u64],
    /// Depth is interpolated as 1/z (perspective) or z (parallel).
    perspective: bool,
    /// The sun's share of the light for triangles drawn next, and per sample (shaded look).
    sun: f32,
    lit: &'a mut [f32],
    /// Below 1: what is drawn next is blended over what is there and hides nothing behind it.
    alpha: f32,
}

impl Raster<'_> {
    /// Background everywhere, nothing in front.
    fn clear(&mut self, bg: [u8; 3]) {
        self.rgb.fill(bg);
        self.depth.fill(f32::INFINITY);
    }

    /// Draw a line where it is not behind a face (see `Cmd::line`).
    fn line(&mut self, pr: &Projector, l: &[V3; 2], rgb: [u8; 3], width: f64, bias: f64) {
        self.perspective = pr.ortho.is_none();
        if let Some(c) = Cmd::line(pr, l, rgb, width, bias, self.alpha) {
            self.run(&c);
        }
    }

    /// Draw one command where it crosses this band.
    fn run(&mut self, c: &Cmd) {
        let (top, bottom) = (self.oy as f64, (self.oy + self.h) as f64);
        match *c {
            Cmd::Tri { p, rgb, id, bias, sun, alpha, y, ref tex } if y[1] >= top && y[0] < bottom => {
                (self.sun, self.alpha) = (sun, alpha);
                self.fill(p, rgb, id, bias, tex.as_deref());
            }
            Cmd::Line { p, rgb, width, bias, alpha, y, ref tex } if y[1] >= top - width && y[0] < bottom + width => {
                self.alpha = alpha;
                self.stroke(p, rgb, width, bias, tex.as_deref());
            }
            _ => {}
        }
    }

    /// Fill a projected triangle where it is nearer than what is there. `bias` pulls it toward the
    /// eye (a fraction of its depth), so marks on a face win over the face.
    fn fill(&mut self, [a, b, c]: [[f64; 3]; 3], rgb: [u8; 3], id: u64, bias: f64, tex: Option<&Tex>) {
        let area = (b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1]);
        if area.abs() < 1e-12 {
            return;
        }
        let (top, bottom) = (self.oy as f64, (self.oy + self.h) as f64);
        let y0 = a[1].min(b[1]).min(c[1]).floor().max(top);
        let y1 = a[1].max(b[1]).max(c[1]).ceil().min(bottom - 1.0);
        if y1 < y0 {
            return;
        }
        let q = |p: [f64; 3]| if self.perspective { 1.0 / p[2] } else { p[2] };
        let (qa, qb, qc) = (q(a), q(b), q(c));
        let k = 1.0 - bias;
        // Barycentric weights are linear along a row: w = c + d·x. The row's span is where all
        // three are at least 0.
        let (da, db) = ((b[1] - c[1]) / area, (c[1] - a[1]) / area);
        let dc = -da - db;
        let wmax = self.w as f64 - 1.0;
        for y in y0 as usize..=y1 as usize {
            let py = y as f64 + 0.5;
            let ca = (b[0] * (c[1] - py) - c[0] * (b[1] - py)) / area;
            let cb = (c[0] * (a[1] - py) - a[0] * (c[1] - py)) / area;
            let cc = 1.0 - ca - cb;
            let (mut lo, mut hi) = (0.0f64, wmax);
            for (c0, d) in [(ca, da), (cb, db), (cc, dc)] {
                // c0 + d·(x + 0.5) ≥ 0
                if d.abs() < 1e-15 {
                    if c0 < 0.0 {
                        hi = -1.0;
                    }
                } else if d > 0.0 {
                    lo = lo.max((-c0 / d - 0.5).ceil());
                } else {
                    hi = hi.min((-c0 / d - 0.5).floor());
                }
            }
            if hi < lo {
                continue;
            }
            let row = (y - self.oy) * self.w;
            for x in lo as usize..=hi as usize {
                let px = x as f64 + 0.5;
                let (wa, wb) = (ca + da * px, cb + db * px);
                let wc = 1.0 - wa - wb;
                // Rounding at the span's ends.
                if wa < -1e-9 || wb < -1e-9 || wc < -1e-9 {
                    continue;
                }
                let qi = wa * qa + wb * qb + wc * qc;
                let z = if self.perspective { 1.0 / qi } else { qi } * k;
                let i = row + x;
                // Textured: the weights in the world (perspective-correct), for the sheet point.
                let rgb = match tex {
                    Some(t) if (z as f32) < self.depth[i] => t.colour(if self.perspective {
                        [wa * qa / qi, wb * qb / qi, wc * qc / qi]
                    } else {
                        [wa, wb, wc]
                    }),
                    _ => rgb,
                };
                if self.alpha < 1.0 {
                    if (z as f32) < self.depth[i] {
                        self.rgb[i] = blend(self.rgb[i], rgb, self.alpha);
                        self.ids[i] = id;
                    }
                } else if (z as f32) < self.depth[i] {
                    self.depth[i] = z as f32;
                    self.rgb[i] = rgb;
                    self.ids[i] = id;
                    self.lit[i] = self.sun;
                }
            }
        }
    }

    /// Draw a projected line `width` px wide where it is not behind a face (with a depth `bias`
    /// toward the eye). Its samples are a fixed step apart along the whole line, so a band or a
    /// window draws the same pixels as the whole picture.
    fn stroke(&mut self, [a, b]: [[f64; 3]; 2], rgb: [u8; 3], width: f64, bias: f64, tex: Option<&Tex>) {
        let half = ((width - 1.0) / 2.0).max(0.0);
        let (lo, hi) = (-(half.floor() as isize), half.ceil() as isize);
        // Only the stretch over this band (with room for the width): t0..t1 along a → b.
        let m = half + 2.0;
        let (mut t0, mut t1) = (0.0f64, 1.0f64);
        for (p, d, min, max) in [
            (a[0], b[0] - a[0], -m, self.w as f64 + m),
            (a[1], b[1] - a[1], self.oy as f64 - m, (self.oy + self.h) as f64 + m),
        ] {
            if d.abs() < 1e-12 {
                if p < min || p > max {
                    return;
                }
            } else {
                let (u, v) = ((min - p) / d, (max - p) / d);
                t0 = t0.max(u.min(v));
                t1 = t1.min(u.max(v));
            }
        }
        if t1 < t0 {
            return;
        }
        let n = (b[0] - a[0]).abs().max((b[1] - a[1]).abs()).ceil().max(1.0);
        let (s0, s1) = ((t0 * n).floor() as usize, (t1 * n).ceil() as usize);
        let q = |p: [f64; 3]| if self.perspective { 1.0 / p[2] } else { p[2] };
        let (qa, qb) = (q(a), q(b));
        let (top, bottom) = (self.oy as isize, (self.oy + self.h) as isize);
        for s in s0..=s1 {
            let t = s as f64 / n;
            let (x, y) = (a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t);
            let qi = qa + (qb - qa) * t;
            let z = (if self.perspective { 1.0 / qi } else { qi }) * (1.0 - bias);
            let rgb = tex.map_or(rgb, |x| {
                let tw = if self.perspective { (1.0 - t) * qa / qi } else { 1.0 - t };
                x.colour([tw, 1.0 - tw, 0.0])
            });
            for dy in lo..=hi {
                for dx in lo..=hi {
                    let (px, py) = (x.floor() as isize + dx, y.floor() as isize + dy);
                    if px < 0 || py < top || px >= self.w as isize || py >= bottom {
                        continue;
                    }
                    let i = (py - top) as usize * self.w + px as usize;
                    if (z as f32) <= self.depth[i] {
                        self.rgb[i] = blend(self.rgb[i], rgb, self.alpha);
                    }
                }
            }
        }
    }

    /// Fill a screen triangle over everything (no depth test).
    fn fill2d(&mut self, t: [[f64; 2]; 3], rgb: [u8; 3]) {
        let [a, b, c] = t;
        let area = (b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1]);
        if area.abs() < 1e-12 {
            return;
        }
        let x0 = a[0].min(b[0]).min(c[0]).floor().max(0.0) as usize;
        let y0 = a[1].min(b[1]).min(c[1]).floor().max(self.oy as f64) as usize;
        let x1 = (a[0].max(b[0]).max(c[0]).ceil() as isize).min(self.w as isize - 1);
        let y1 = (a[1].max(b[1]).max(c[1]).ceil() as isize).min((self.oy + self.h) as isize - 1);
        if x1 < 0 || y1 < y0 as isize {
            return;
        }
        for y in y0..=y1 as usize {
            for x in x0..=x1 as usize {
                let (px, py) = (x as f64 + 0.5, y as f64 + 0.5);
                let wa = ((b[0] - px) * (c[1] - py) - (c[0] - px) * (b[1] - py)) / area;
                let wb = ((c[0] - px) * (a[1] - py) - (a[0] - px) * (c[1] - py)) / area;
                if wa >= 0.0 && wb >= 0.0 && wa + wb <= 1.0 {
                    self.rgb[(y - self.oy) * self.w + x] = rgb;
                }
            }
        }
    }

    /// Write `text` `size` px high, centred on `at`, on a plate of colour `plate`.
    fn label(&mut self, at: [f64; 2], text: &str, size: f64, plate: [u8; 3]) {
        use crate::model::text;
        let g = text::glyphs(&text::Style {
            text,
            font: text::DEFAULT_FONT,
            size: size.to_bits(),
            bold: true,
            italic: false,
        });
        let Some([gx, gy, gw, gh]) = g.bbox else {
            return;
        };
        let (ox, oy) = (at[0] - gx - gw / 2.0, at[1] - gy - gh / 2.0);
        let pad = size * 0.3;
        let (l, t, r, b) = (
            at[0] - gw / 2.0 - pad,
            at[1] - gh / 2.0 - pad,
            at[0] + gw / 2.0 + pad,
            at[1] + gh / 2.0 + pad,
        );
        let ink = if plate.iter().map(|v| *v as u32).sum::<u32>() > 380 {
            [30, 30, 30]
        } else {
            [235, 235, 235]
        };
        self.fill2d([[l, t], [r, t], [r, b]], plate);
        self.fill2d([[l, t], [r, b], [l, b]], plate);
        let outline: Vec<Vec<crate::model::Point>> =
            g.contours.iter().map(|c| c.flatten(size / 200.0)).collect();
        if let Some((v, idx)) = crate::model::geom::tessellate(&outline) {
            for tri in idx.chunks(3) {
                let p = |k: usize| {
                    [
                        v[tri[k] as usize][0] as f64 + ox,
                        v[tri[k] as usize][1] as f64 + oy,
                    ]
                };
                self.fill2d([p(0), p(1), p(2)], ink);
            }
        }
    }

}

/// What `png` draws and from where.
#[derive(Clone, Debug)]
pub struct Shot {
    pub yaw: f64,
    pub pitch: f64,
    pub ortho: bool,
    pub size: [usize; 2],
    pub highlight: Vec<u64>,
    pub labels: bool,
    /// Exploded view: parts moved apart by this times their distance from the middle (0 = none).
    pub explode: f64,
    /// Cut open: (axis 0/1/2, at mm, keep the side above instead of below).
    pub section: Option<(usize, f64, bool)>,
    /// Run the interference check and show what it finds in red.
    pub clashes: bool,
    /// Sunlight, shadows and a floor (see `Look::shaded`).
    pub shaded: bool,
    /// Draw the floor.
    pub floor: bool,
    /// Show the materials' textures.
    pub textures: bool,
    /// Draw the parts' outline edges.
    pub edges: bool,
    /// The background colour; none = light grey.
    pub background: Option<[u8; 3]>,
    /// Parts drawn see-through for this picture only (the parts' own opacity otherwise).
    pub ghost: Vec<u64>,
    /// How solid the ghosted parts are, 0.05 to 1.
    pub ghost_opacity: f64,
}

impl Default for Shot {
    fn default() -> Self {
        let (_, yaw, pitch) = VIEWS[0];
        Shot {
            yaw,
            pitch,
            ortho: false,
            size: [1024, 768],
            highlight: Vec::new(),
            labels: false,
            explode: 0.0,
            section: None,
            clashes: false,
            shaded: false,
            floor: true,
            textures: true,
            edges: true,
            background: None,
            ghost: Vec::new(),
            ghost_opacity: 0.25,
        }
    }
}

/// The assembly as a PNG.
pub fn png(s: &State, lib: &Library, shot: &Shot) -> anyhow::Result<Vec<u8>> {
    let [w, h] = shot.size;
    anyhow::ensure!(
        (16..=4096).contains(&w) && (16..=4096).contains(&h),
        "width and height must be 16 to 4096 pixels"
    );
    let mut scene = shot_scene(s, lib, shot);
    if shot.explode != 0.0 {
        scene = scene.exploded(shot.explode);
    }
    let mut fit = scene.bounds;
    if let Some((axis, at, above)) = shot.section {
        scene = scene.sectioned(axis, at, above);
        // The camera fits what is left, so a section is a close-up of that part.
        fit = scene.drawn_bounds().or(fit);
    }
    let cam = Camera::fit(
        fit,
        shot.yaw,
        shot.pitch,
        w as f64,
        h as f64,
        shot.ortho,
    );
    let f = render(&scene, &cam, w, h, 2, &shot.highlight, &shot.look());
    let img = image::RgbaImage::from_raw(w as u32, h as u32, f.rgba)
        .ok_or_else(|| anyhow::anyhow!("bad image size"))?;
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png)?;
    Ok(out.into_inner())
}

/// The document's parts with the shot's ghosts and clashes, before explode and section.
fn shot_scene(s: &State, lib: &Library, shot: &Shot) -> Scene {
    let mut scene = Scene::new(s, lib);
    for (solid, c) in &mut scene.parts {
        if shot.ghost.contains(&solid.part) {
            c.alpha = c.alpha.min(shot.ghost_opacity.clamp(0.05, 1.0));
        }
    }
    if shot.clashes {
        scene.show_clashes(&s.check_assembly(lib));
    }
    scene
}

impl Shot {
    fn look(&self) -> Look {
        Look {
            labels: self.labels,
            shaded: self.shaded,
            floor: self.floor,
            textures: self.textures,
            edges: self.edges,
            background: self.background.unwrap_or(Look::default().background),
            ..Look::default()
        }
    }
}

/// A turntable: the view turns about the upright axis through the assembly's middle.
#[derive(Clone, Debug)]
pub struct Spin {
    /// Pictures in the animation.
    pub frames: usize,
    /// Frames per second, 1 to 50. A GIF keeps frame times in hundredths of a second, so only
    /// 100 / n is exact (50, 33.3, 25, 20, 16.7, …, 1); `delay` says what the GIF plays at.
    pub fps: f64,
    /// How far the view turns over the animation, in degrees (360 = once round; negative turns the
    /// other way, 0 stands still).
    pub degrees: f64,
    /// Explode out to this and back in once during the animation (0 = keep the shot's explode).
    pub explode_cycle: f64,
    /// Play once instead of looping forever.
    pub once: bool,
}

impl Default for Spin {
    fn default() -> Self {
        Spin {
            frames: 72,
            fps: 25.0,
            degrees: 360.0,
            explode_cycle: 0.0,
            once: false,
        }
    }
}

impl Spin {
    /// The frame time the GIF stores (hundredths of a second) and the frame rate that gives.
    pub fn delay(&self) -> (u16, f64) {
        let cs = (100.0 / self.fps).round().clamp(2.0, 100.0) as u16;
        (cs, 100.0 / cs as f64)
    }

    /// What is wrong with these numbers or this picture size, if anything.
    pub fn error(&self, [w, h]: [usize; 2]) -> Option<String> {
        if !(2..=720).contains(&self.frames) {
            return Some("frames must be 2 to 720".into());
        }
        if !(1.0..=50.0).contains(&self.fps) {
            return Some("fps must be 1 to 50".into());
        }
        if !self.degrees.is_finite() || !self.explode_cycle.is_finite() || !(0.0..=10.0).contains(&self.explode_cycle) {
            return Some("degrees must be a number and explode_cycle 0 to 10".into());
        }
        if !(16..=2048).contains(&w) || !(16..=2048).contains(&h) {
            return Some("a GIF's width and height must be 16 to 2048 pixels".into());
        }
        let pixels = self.frames * w * h;
        (pixels > GIF_MAX_PIXELS).then(|| {
            format!(
                "{} frames of {w} × {h} is too much for a GIF ({} million pixels, at most {}); use fewer frames or a smaller size",
                self.frames,
                pixels / 1_000_000,
                GIF_MAX_PIXELS / 1_000_000
            )
        })
    }
}

/// The highest frame rate a GIF of `seconds` at `size` pixels can have: a rate it plays exactly
/// (100 / n, as it keeps frame times in hundredths of a second: 50, 33.3, 25, 20, 16.7, …) that
/// keeps frames × width × height within `GIF_MAX_PIXELS`; 1 fps when none does.
pub fn suggested_fps(seconds: f64, [w, h]: [usize; 2]) -> f64 {
    (2..=100)
        .map(|n| 100.0 / n as f64)
        .find(|fps| (seconds * fps).round() * ((w * h) as f64) <= GIF_MAX_PIXELS as f64)
        .unwrap_or(1.0)
}

/// Where an export of `size` pixels lies in a view of `view` (any unit): the largest rectangle of
/// its shape, centred ([x, y, w, h] in the view's unit), and the window of a picture the view's
/// shape to draw so that rectangle comes out at `size` (see `render_window`).
pub fn export_frame(view: [f64; 2], size: [usize; 2]) -> ([f64; 4], [usize; 2], [usize; 4]) {
    let [vw, vh] = view.map(|v| v.max(1.0));
    let [w, h] = size;
    let a = w as f64 / h as f64;
    let (fw, fh) = if vw / vh > a { (vh * a, vh) } else { (vw, vw / a) };
    let k = w as f64 / fw;
    let full = [((vw * k).round() as usize).max(w), ((vh * k).round() as usize).max(h)];
    let at = [(full[0] - w) / 2, (full[1] - h) / 2, w, h];
    ([(vw - fw) / 2.0, (vh - fh) / 2.0, fw, fh], full, at)
}

/// The most pixels (frames × width × height) a GIF may have: about 400 frames of 800 × 600.
pub const GIF_MAX_PIXELS: usize = 200_000_000;

/// A camera from (`yaw`, `pitch`) far enough back that `bounds` fits all through a turn of
/// `degrees`, so the picture does not zoom while it turns.
pub fn fit_turn(bounds: Option<[V3; 2]>, yaw: f64, pitch: f64, w: f64, h: f64, ortho: bool, degrees: f64) -> Camera {
    let mut cam = Camera::fit(bounds, yaw, pitch, w, h, ortho);
    for k in 1..=36 {
        let c = Camera::fit(bounds, yaw + degrees * k as f64 / 36.0, pitch, w, h, ortho);
        cam.distance = cam.distance.max(c.distance);
    }
    cam
}

/// An animated GIF of `base` turning: frame k looks from `cam` turned by degrees × k / frames
/// about Z. `explode` and `section` are applied to every frame, as in the 3D view. With `view`
/// (a view's size), each frame is what the view's export frame shows (see `export_frame`).
#[allow(clippy::too_many_arguments)]
pub fn turntable(
    base: &Scene,
    explode: f64,
    section: Option<(usize, f64, bool)>,
    cam: Camera,
    look: &Look,
    size: [usize; 2],
    view: Option<[f64; 2]>,
    highlight: &[u64],
    spin: &Spin,
) -> anyhow::Result<Vec<u8>> {
    if let Some(e) = spin.error(size) {
        anyhow::bail!(e);
    }
    let [w, h] = size;
    // From a view: the frame it shows (see `export_frame`); else the whole picture.
    let (full, window) = view.map_or((size, [0, 0, w, h]), |v| {
        let (_, full, at) = export_frame(v, size);
        (full, at)
    });
    let n = spin.frames;
    // Exploded parts reach further: the floor (and its shadows) covers them at the widest.
    let peak = base.exploded(explode.max(spin.explode_cycle));
    let floor = [base.bounds, peak.bounds]
        .into_iter()
        .flatten()
        .reduce(|a, b| [[0, 1, 2].map(|k| a[0][k].min(b[0][k])), [0, 1, 2].map(|k| a[1][k].max(b[1][k]))]);
    let frame = |base: &Scene, k: usize| {
        let t = k as f64 / n as f64;
        let e = if spin.explode_cycle > 0.0 {
            spin.explode_cycle * (1.0 - (t * std::f64::consts::TAU).cos()) / 2.0
        } else {
            explode
        };
        let mut scene = base.exploded(e);
        if let Some((axis, at, above)) = section {
            scene = scene.sectioned(axis, at, above);
        }
        scene.bounds = floor;
        let cam = Camera {
            yaw: cam.yaw + spin.degrees * t,
            ..cam
        };
        render_window(&scene, &cam, full, window, 2, highlight, look).rgba
    };
    // Frames are drawn side by side; each thread has its own copy (a scene keeps a shadow cache).
    let threads = std::thread::available_parallelism().map_or(1, |t| t.get()).min(n);
    let chunk = n.div_ceil(threads);
    let mut frames: Vec<Vec<u8>> = vec![Vec::new(); n];
    std::thread::scope(|scope| {
        for (c, out) in frames.chunks_mut(chunk).enumerate() {
            let base = base.copy();
            let frame = &frame;
            scope.spawn(move || {
                for (j, f) in out.iter_mut().enumerate() {
                    *f = frame(&base, c * chunk + j);
                }
            });
        }
    });
    use image::codecs::gif::{GifEncoder, Repeat};
    let (cs, _) = spin.delay();
    let mut out = Vec::new();
    {
        let mut enc = GifEncoder::new_with_speed(&mut out, 10);
        enc.set_repeat(if spin.once { Repeat::Finite(0) } else { Repeat::Infinite })?;
        for rgba in frames {
            let img = image::RgbaImage::from_raw(w as u32, h as u32, rgba)
                .ok_or_else(|| anyhow::anyhow!("bad image size"))?;
            let delay = image::Delay::from_numer_denom_ms(cs as u32 * 10, 1);
            enc.encode_frame(image::Frame::from_parts(img, 0, 0, delay))?;
        }
    }
    Ok(out)
}

/// The camera for a turntable of `base` that starts at (`yaw`, `pitch`): the parts stay in the
/// picture all the way round, exploded as far as the animation goes (with a section: what is left).
#[allow(clippy::too_many_arguments)]
pub fn turntable_camera(
    base: &Scene,
    explode: f64,
    section: Option<(usize, f64, bool)>,
    (yaw, pitch): (f64, f64),
    [w, h]: [usize; 2],
    ortho: bool,
    spin: &Spin,
) -> Camera {
    let mut peak = base.exploded(explode.max(spin.explode_cycle));
    let mut fit = [base.bounds, peak.bounds]
        .into_iter()
        .flatten()
        .reduce(|a, b| [[0, 1, 2].map(|k| a[0][k].min(b[0][k])), [0, 1, 2].map(|k| a[1][k].max(b[1][k]))]);
    if let Some((axis, at, above)) = section {
        peak = peak.sectioned(axis, at, above);
        fit = peak.drawn_bounds().or(fit);
    }
    fit_turn(fit, yaw, pitch, w as f64, h as f64, ortho, spin.degrees)
}

/// The assembly as a turntable GIF: `shot` is the first frame.
pub fn gif(s: &State, lib: &Library, shot: &Shot, spin: &Spin) -> anyhow::Result<Vec<u8>> {
    if let Some(e) = spin.error(shot.size) {
        anyhow::bail!(e);
    }
    let base = shot_scene(s, lib, shot);
    let cam = turntable_camera(&base, shot.explode, shot.section, (shot.yaw, shot.pitch), shot.size, shot.ortho, spin);
    turntable(&base, shot.explode, shot.section, cam, &shot.look(), shot.size, None, &shot.highlight, spin)
}

fn blend(under: [u8; 3], over: [u8; 3], alpha: f32) -> [u8; 3] {
    if alpha >= 1.0 {
        return over;
    }
    [0, 1, 2].map(|k| (under[k] as f32 + (over[k] as f32 - under[k] as f32) * alpha).round() as u8)
}

fn mix(a: [u8; 3], b: [u8; 3], t: f64) -> [u8; 3] {
    [0, 1, 2].map(|k| (a[k] as f64 + (b[k] as f64 - a[k] as f64) * t).round() as u8)
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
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

fn norm(a: V3) -> V3 {
    let l = len(a);
    if l < 1e-12 {
        [0.0, 0.0, 0.0]
    } else {
        a.map(|v| v / l)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Contour, Document, Op, Shape};

    fn panel_doc() -> (Document, u64) {
        let lib = Library::default();
        let mut d = Document::new(200.0, 200.0);
        let a = d.add(
            "plate",
            Op::Cut,
            Shape::path(Contour::rect(0.0, 0.0, 60.0, 40.0, 0.0)),
        );
        let id = d.add_part("plate", vec![a], &lib).unwrap();
        (d, id)
    }

    #[test]
    fn the_part_is_drawn_where_the_camera_looks() {
        let (d, id) = panel_doc();
        let lib = Library::default();
        let scene = Scene::new(&d.s, &lib);
        let cam = Camera::fit(scene.bounds, 0.0, 90.0, 200.0, 200.0, true);
        let f = render(&scene, &cam, 200, 200, 1, &[], &Look::default());
        // From the top, the plate fills the middle and the corners show the background.
        assert_eq!(f.ids[100 * 200 + 100], id);
        assert_eq!(f.ids[0], 0);
        assert_eq!(&f.rgba[..3], &Look::default().background);
        let covered = f.ids.iter().filter(|i| **i == id).count() as f64 / (200.0 * 200.0);
        // 60 × 40 mm seen from above, fitted with a margin: a good share of the picture, not all of it.
        assert!((0.2..0.8).contains(&covered), "{covered}");
        // Selected, it takes the accent tint.
        let sel = render(&scene, &cam, 200, 200, 1, &[id], &Look::default());
        assert_ne!(
            sel.rgba[(100 * 200 + 100) * 4..][..3],
            f.rgba[(100 * 200 + 100) * 4..][..3]
        );
    }

    #[test]
    fn a_kept_scene_follows_moves_and_edits() {
        let (mut d, id) = panel_doc();
        let lib = Library::default();
        let mut scene = Scene::new(&d.s, &lib);
        let same = |scene: &Scene, d: &Document| {
            let fresh = Scene::new(&d.s, &lib);
            scene.bounds == fresh.bounds
                && scene
                    .parts
                    .iter()
                    .zip(&fresh.parts)
                    .all(|(a, b)| a.0.faces == b.0.faces && a.0.edges == b.0.edges)
        };
        d.s.part_mut(id).unwrap().rotation = [90.0, 0.0, 30.0];
        d.s.part_mut(id).unwrap().position = [5.0, 6.0, 7.0];
        scene.update(&d.s, &lib);
        assert!(same(&scene, &d), "moved and turned");
        let item = d.s.part(id).unwrap().items[0];
        d.item_mut(item).unwrap().shape = Shape::path(Contour::rect(0.0, 0.0, 30.0, 30.0, 0.0));
        scene.update(&d.s, &lib);
        assert!(same(&scene, &d), "its shape changed");
        d.s.part_mut(id).unwrap().thickness = Some(6.0);
        scene.update(&d.s, &lib);
        assert!(same(&scene, &d), "its thickness changed");
        d.delete_parts(&[id]);
        scene.update(&d.s, &lib);
        assert!(scene.parts.is_empty() && scene.local.is_empty());
    }

    #[test]
    fn png_of_every_view() {
        let (d, _) = panel_doc();
        let lib = Library::default();
        for (_, yaw, pitch) in VIEWS {
            let png = png(
                &d.s,
                &lib,
                &Shot {
                    yaw,
                    pitch,
                    size: [64, 48],
                    labels: true,
                    explode: 0.5,
                    section: Some((0, 30.0, false)),
                    clashes: true,
                    ..Shot::default()
                },
            )
            .unwrap();
            assert_eq!(&png[1..4], b"PNG");
        }
        assert!(
            png(
                &d.s,
                &lib,
                &Shot {
                    size: [8, 8],
                    ..Shot::default()
                }
            )
            .is_err()
        );
    }

    #[test]
    fn cut_walls_are_charred_on_wood_only() {
        use crate::library::Material;
        // The plate made 40 mm thick, seen from the front: its front wall fills the middle.
        let wall = |category: Category| {
            let (mut d, id) = panel_doc();
            let mut lib = Library::default();
            lib.put_material(Material {
                id: "m".into(),
                name: "m".into(),
                category,
                thickness: 3.0,
                notes: String::new(),
                source: String::new(),
                color: Some([220, 180, 130]),
                burn_colour: None,
                settings: vec![],
                texture: None,
            });
            d.s.material = Some("m".into());
            d.s.part_mut(id).unwrap().thickness = Some(40.0);
            let scene = Scene::new(&d.s, &lib);
            let cam = Camera::fit(scene.bounds, 0.0, 5.0, 200.0, 200.0, true);
            let f = render(&scene, &cam, 200, 200, 1, &[], &Look::default());
            let i = 100 * 200 + 100;
            assert_eq!(f.ids[i], id);
            f.rgba[i * 4..][..3].iter().map(|v| *v as u32).sum::<u32>()
        };
        let (wood, mdf, acrylic) = (wall(Category::Wood), wall(Category::Plywood), wall(Category::Acrylic));
        assert!(wood * 2 < acrylic, "{wood} {acrylic}");
        assert_eq!(wood, mdf);
    }

    #[test]
    fn a_section_frames_what_is_left() {
        let (mut d, id) = panel_doc();
        let lib = Library::default();
        // A second plate far away: the whole assembly is wide, the first plate small in it.
        let items = d.s.part(id).unwrap().items.clone();
        let far = d.add_part("far", items, &lib).unwrap();
        d.s.part_mut(far).unwrap().position = [1000.0, 0.0, 0.0];
        let cover = |section| {
            let shot = Shot {
                yaw: 0.0,
                pitch: 90.0,
                ortho: true,
                size: [100, 100],
                section,
                floor: false,
                ..Shot::default()
            };
            let png = png(&d.s, &lib, &shot).unwrap();
            let img = image::load_from_memory(&png).unwrap().to_rgb8();
            let bg = image::Rgb(Look::default().background);
            img.pixels().filter(|p| **p != bg).count()
        };
        let (whole, cut) = (cover(None), cover(Some((0, 100.0, false))));
        assert!(cut > whole * 4, "{whole} {cut}");
    }

    #[test]
    fn a_turntable_gif_turns_once_round() {
        use image::AnimationDecoder;
        let (d, _) = panel_doc();
        let spin = Spin {
            frames: 8,
            fps: 20.0,
            ..Spin::default()
        };
        let shot = Shot {
            size: [64, 48],
            ..Shot::default()
        };
        let gif = gif(&d.s, &Library::default(), &shot, &spin).unwrap();
        let frames = image::codecs::gif::GifDecoder::new(std::io::Cursor::new(gif))
            .unwrap()
            .into_frames()
            .collect_frames()
            .unwrap();
        assert_eq!(frames.len(), 8);
        assert_eq!(frames[0].delay().numer_denom_ms(), (50, 1), "20 fps = 5 hundredths");
        // The view turns: a quarter of the way round the plate looks different.
        assert_ne!(frames[0].buffer(), frames[2].buffer());
        assert_eq!(spin.delay(), (5, 20.0));
        // As fast as the size allows, at a rate the GIF plays exactly.
        assert_eq!(suggested_fps(4.0, [800, 600]), 50.0);
        assert_eq!(suggested_fps(6.0, [1080, 1080]), 100.0 / 4.0);
        assert_eq!(suggested_fps(10.0, [1920, 1080]), 100.0 / 11.0);
        assert_eq!(suggested_fps(60.0, [2048, 2048]), 1.0);
        assert_eq!(Spin { fps: 30.0, ..spin.clone() }.delay().0, 3);
    }

    #[test]
    fn an_export_frame_is_the_view_cut_out() {
        // A wide view, a square export: the frame is the view's middle square.
        let (frame, full, at) = export_frame([200.0, 100.0], [300, 300]);
        assert_eq!((frame, full, at), ([50.0, 0.0, 100.0, 100.0], [600, 300], [150, 0, 300, 300]));
        // The cut-out is pixel for pixel the middle of the whole picture.
        let (d, _) = panel_doc();
        let scene = Scene::new(&d.s, &Library::default());
        let cam = Camera::fit(scene.bounds, 30.0, 40.0, 60.0, 30.0, false);
        let whole = render(&scene, &cam, 60, 30, 1, &[], &Look::default());
        let part = render_window(&scene, &cam, [60, 30], [15, 0, 30, 30], 1, &[], &Look::default());
        for y in 0..30 {
            assert_eq!(part.rgba[y * 30 * 4..][..30 * 4], whole.rgba[(y * 60 + 15) * 4..][..30 * 4]);
        }
    }

    /// Timing on a real project: `SCRIBER_BENCH=file.scrbr cargo test bench_render -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn bench_render() {
        let Ok(path) = std::env::var("SCRIBER_BENCH") else { return };
        let d = Document::open(std::path::Path::new(&path)).unwrap();
        let lib = Library::default();
        let scene = Scene::new(&d.s, &lib);
        let far = Camera::fit(scene.bounds, -30.0, 25.0, 1600.0, 1000.0, false);
        // Close to the foot, looking at its middle.
        let [lo, hi] = scene.bounds.unwrap();
        let foot = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, 40.0];
        let close = Camera { target: foot, distance: 120.0, ..far };
        for (name, cam) in [("far", far), ("close", close)] {
            for (shaded, ss) in [(false, 1), (true, 1), (true, 2)] {
                let look = Look { shaded, ..Look::default() };
                render(&scene, &cam, 1600, 1000, ss, &[], &look);
                let best = (0..7)
                    .map(|_| {
                        let t = std::time::Instant::now();
                        render(&scene, &cam, 1600, 1000, ss, &[], &look);
                        t.elapsed().as_secs_f64()
                    })
                    .fold(f64::MAX, f64::min);
                println!("{name} shaded={shaded} ss={ss}: {:.0} ms (best of 7)", best * 1000.0);
            }
        }
        let f = render(&scene, &close, 800, 500, 1, &[], &Look { shaded: true, ..Look::default() });
        let img = image::RgbaImage::from_raw(800, 500, f.rgba).unwrap();
        img.save(std::env::temp_dir().join("scriber-bench-close.png")).unwrap();
    }

    #[test]
    fn a_face_reaching_behind_the_eye_still_shows() {
        // The eye 5 mm above the plate's top, looking down at a slant: the plate's triangles reach
        // behind it, and the part in front is drawn (it used to vanish).
        let (d, id) = panel_doc();
        let scene = Scene::new(&d.s, &Library::default());
        let cam = Camera { target: [30.0, 20.0, 3.0], yaw: 0.0, pitch: 40.0, distance: 5.0, ortho: false };
        let f = render(&scene, &cam, 100, 80, 1, &[], &Look::default());
        assert!(f.ids.iter().filter(|i| **i == id).count() > 100 * 80 / 2);
    }

    #[test]
    fn a_texture_colours_the_faces_and_engraving_darkens_it() {
        use crate::library::Material;
        use crate::library::textures::{Texture, add_bytes};
        let img = image::RgbImage::from_pixel(2, 2, image::Rgb([40, 160, 220]));
        let mut png = std::io::Cursor::new(Vec::new());
        img.write_to(&mut png, image::ImageFormat::Png).unwrap();
        let name = add_bytes(png.get_ref()).unwrap();
        let (mut d, id) = panel_doc();
        let mut lib = Library::default();
        lib.put_material(Material {
            id: "m".into(),
            name: "m".into(),
            category: Category::Wood,
            thickness: 3.0,
            notes: String::new(),
            source: String::new(),
            color: Some([220, 180, 130]),
            burn_colour: None,
            settings: vec![],
            texture: Some(Texture { image: Some(name), bump: None, size: [20.0, 20.0], bump_strength: 0.5, tiling: Default::default(), side: None, side_length: 50.0 }),
        });
        d.s.material = Some("m".into());
        // An engraved square on the left half of the plate.
        let mark = d.add("mark", Op::Engrave, Shape::path(Contour::rect(5.0, 5.0, 20.0, 30.0, 0.0)));
        d.s.part_mut(id).unwrap().items.push(mark);
        let scene = Scene::new(&d.s, &lib);
        let cam = Camera::fit(scene.bounds, 0.0, 90.0, 200.0, 200.0, true);
        let px = |look: &Look, x: usize| {
            let f = render(&scene, &cam, 200, 200, 1, &[], look);
            let i = (100 * 200 + x) * 4;
            [f.rgba[i], f.rgba[i + 1], f.rgba[i + 2]]
        };
        let on = Look::default();
        // The plain face is blue from the picture; the engraving a darker blue.
        let (face, burnt) = (px(&on, 140), px(&on, 60));
        assert!(face[2] > face[0] + 60, "{face:?}");
        assert!(burnt[2] > burnt[0] && burnt[2] < face[2] - 40, "{burnt:?} {face:?}");
        // Switched off: the material's own colour.
        let off = px(&Look { textures: false, ..on }, 140);
        assert!(off[0] > off[2], "{off:?}");
    }

    #[test]
    fn a_side_picture_covers_the_cut_walls() {
        use crate::library::Material;
        use crate::library::textures::{Texture, add_bytes};
        // Green at the top of the picture (the top face), magenta at the bottom.
        let img = image::RgbImage::from_fn(4, 4, |_, y| image::Rgb(if y < 2 { [40, 200, 60] } else { [200, 40, 200] }));
        let mut png = std::io::Cursor::new(Vec::new());
        img.write_to(&mut png, image::ImageFormat::Png).unwrap();
        let name = add_bytes(png.get_ref()).unwrap();
        let (mut d, id) = panel_doc();
        let mut lib = Library::default();
        lib.put_material(Material {
            id: "m".into(),
            name: "m".into(),
            category: Category::Wood,
            thickness: 3.0,
            notes: String::new(),
            source: String::new(),
            color: Some([220, 180, 130]),
            burn_colour: None,
            settings: vec![],
            texture: Some(Texture { image: None, bump: None, size: [20.0, 20.0], bump_strength: 0.5, tiling: Default::default(), side: Some(name), side_length: 30.0 }),
        });
        d.s.material = Some("m".into());
        d.s.part_mut(id).unwrap().thickness = Some(40.0);
        let scene = Scene::new(&d.s, &lib);
        let cam = Camera::fit(scene.bounds, 0.0, 0.0, 200.0, 200.0, true);
        let f = render(&scene, &cam, 200, 200, 1, &[], &Look::default());
        // Seen from the front: the wall's upper half green, its lower half magenta.
        let at = |y: usize| {
            let col = (0..200).find(|y2| f.ids[y2 * 200 + 100] == id).unwrap() + y;
            let i = (col * 200 + 100) * 4;
            [f.rgba[i], f.rgba[i + 1], f.rgba[i + 2]]
        };
        let rows = (0..200).filter(|y| f.ids[y * 200 + 100] == id).count();
        let (top, bottom) = (at(rows / 5), at(rows * 4 / 5));
        assert!(top[1] > top[0] + 60 && bottom[0] > bottom[1] + 60, "{top:?} {bottom:?}");
    }

    #[test]
    fn floor_point_inverts_the_projection() {
        for ortho in [false, true] {
            let cam = Camera {
                target: [10.0, 20.0, 0.0],
                yaw: 30.0,
                pitch: 40.0,
                distance: 300.0,
                ortho,
            };
            let pr = Projector::new(&cam, 400.0, 300.0);
            let p = [35.0, -12.0, 0.0];
            let [x, y, _] = pr.project(p).unwrap();
            let back = pr.floor_point(x, y, 0.0).unwrap();
            assert!((0..3).all(|k| (back[k] - p[k]).abs() < 1e-6), "{back:?}");
        }
    }
}
