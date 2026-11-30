//! The 3D view: the assembly's parts drawn by `export::render3d` in place of the canvas, with the
//! parts panel beside it. Drag to turn the view, right- or middle-drag to pan, the wheel zooms.
//! Click a part to select it (Shift adds); drag a selected part to move it over the floor (Shift:
//! up and down). Double-click a part to edit its shapes in 2D.

mod nav_cube;

use super::App;
use crate::export::render3d::{Camera, Look, Projector, Scene, Spin, VIEWS, export_frame, render, render_window, turntable, turntable_camera};
use crate::library;
use crate::model::assembly::{FaceOn, MateKind, Part, Report, V3, describe};
use eframe::egui::{
    self, Align2, Color32, FontId, Key, Modifiers, PointerButton, Pos2, Rect, Sense, Stroke, Vec2,
    vec2,
};

/// Degrees the view turns per point dragged.
const TURN: f64 = 0.4;
/// Below this view angle (degrees above the floor) a dragged part follows the screen, not the floor.
const LOW: f64 = 20.0;
/// Pixels drawn while the view moves; bigger views are drawn smaller and scaled up meanwhile.
const BUSY_PIXELS: f32 = 1_200_000.0;
/// Seconds between the two clicks of a double-click.
const DOUBLE: f64 = 0.4;
/// Seconds after the last change before the view is redrawn smooth (antialiased).
const SETTLE: f64 = 0.15;

pub(super) struct View3d {
    cam: Camera,
    /// Keep every part in view (until the user turns, pans, zooms or moves a part).
    auto_fit: bool,
    scene: Scene,
    scene_rev: Option<u64>,
    texture: Option<egui::TextureHandle>,
    /// What the texture shows, so an unchanged view is not drawn again.
    drawn: Option<Drawn>,
    /// The part id per pixel of the last picture, and its size.
    ids: Vec<u64>,
    ids_size: [usize; 2],
    /// Its pixels per point.
    ids_density: f32,
    /// Selected part ids (view only: not saved, not part of undo).
    pub selected: Vec<u64>,
    drag: Option<Drag>,
    /// When the view or the parts last changed (for the smooth redraw after).
    changed_at: f64,
    /// The parts panel is in the middle of an edit (one undo step per edit).
    editing: bool,
    /// The part clicked last and when (for double-clicks).
    last_click: Option<(u64, f64)>,
    /// Write the parts' ids and names on them.
    pub labels: bool,
    /// Sunlight, shadows and a floor instead of the plain working view.
    pub shaded: bool,
    /// Draw the floor.
    pub floor: bool,
    /// Show the materials' textures.
    pub textures: bool,
    /// Draw the parts' outline edges.
    pub edges: bool,
    /// A white background (and the pictures saved from the view) instead of the theme's.
    pub white: bool,
    /// Show interference (parts that cut into each other) in red.
    pub clashes: bool,
    /// Exploded view (0 = as assembled), and a section (axis, at mm, keep above).
    pub explode: f64,
    /// An explode on its way: from, to, and when it started.
    explode_anim: Option<(f64, f64, f64)>,
    /// The part the context menu is for (None: the menu for the view).
    menu_part: Option<u64>,
    /// The view's size (points) and look last drawn, for saving a picture of it.
    size: [f64; 2],
    look: Look,
    pub section: Option<(usize, f64, bool)>,
    /// The size (pixels) of a PNG or GIF being set up: its frame is drawn over the view.
    pub export_frame: Option<[usize; 2]>,
    /// Picking the faces of a new mate.
    pub mating: Option<Mating>,
    /// What does not hold, after the last solve ("" = everything does).
    pub broken: String,
    /// The last check (when clashes are shown).
    report: Option<Report>,
    /// A check running in the background, for this document revision.
    checking: Option<(u64, std::sync::mpsc::Receiver<Report>)>,
    /// What is drawn: the scene exploded, cut open and with its clashes, and what it was made from.
    shown: Scene,
    shown_key: String,
    /// The face under the pointer while picking faces: where it is and its normal.
    hover_face: Option<(FaceOn, V3, V3)>,
    /// Which of the faces under the pointer is taken (Tab steps to the one behind), and where the
    /// pointer was when it was chosen.
    hover_other: (usize, [i32; 2]),
    /// Tab presses taken from egui's input while picking faces (see `raw_input_hook`).
    pub face_tabs: usize,
    /// The navigation cube in the top-right corner.
    nav: nav_cube::NavCube,
}

/// A mate being made: its kind and numbers, and the first face once picked.
pub(super) struct Mating {
    pub kind: MateKind,
    pub offset: f64,
    pub angle: f64,
    pub first: Option<(FaceOn, V3, V3)>,
}

/// A view setting picked in the context menu.
enum ViewToggle {
    Fit,
    Shaded,
    Floor,
    Textures,
    Edges,
    White,
    Labels,
    Explode,
    Clashes,
    Picture,
}

/// A button pressed in the parts panel, run after it is drawn.
enum PartAction {
    Turn(usize),
    LayFlat,
    OnFloor,
    Edit2d,
    Use2d,
    Duplicate,
    Delete,
}

/// What a picture was drawn from: document revision, camera, size and samples, selection, and the
/// view settings (labels, explode, section, clashes).
type Drawn = (u64, [u64; 6], [usize; 3], Vec<u64>, String);

enum Drag {
    Turn,
    Pan,
    /// Moving the selected parts over the level plane `z0`, from where the drag started.
    Move {
        z0: f64,
        start: V3,
        from: Vec<(u64, V3)>,
    },
    /// Moving them in the screen's plane (when the view is too flat to drag over the floor).
    Slide {
        from: Vec<(u64, V3)>,
    },
    Lift {
        from: Vec<(u64, V3)>,
    },
}

/// Pictures saved from the view are this many times its size.
const PICTURE_SCALE: f64 = 2.0;

/// How long an explode takes to glide out or in.
const EXPLODE_SECONDS: f64 = 0.6;

impl View3d {
    /// What the view's export frame for `size` pixels shows (see `export_frame`), as a PNG,
    /// without the selection's tint.
    pub fn picture(&self, size: [usize; 2]) -> anyhow::Result<Vec<u8>> {
        let [w, h] = size;
        let (_, full, at) = export_frame(self.size, size);
        // Smoothed edges (2 × 2 samples a pixel), but not for a huge picture: memory.
        let ss = if w * h > 4_000_000 { 1 } else { 2 };
        let f = render_window(&self.shown, &self.cam, full, at, ss, &[], &self.look);
        let img = image::RgbaImage::from_raw(w as u32, h as u32, f.rgba)
            .ok_or_else(|| anyhow::anyhow!("bad image size"))?;
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png)?;
        Ok(out.into_inner())
    }

    /// The view's size, twice over in pixels: a picture as sharp as the screen.
    pub fn picture_size(&self) -> [usize; 2] {
        self.size.map(|v| (v * PICTURE_SCALE).round().max(16.0) as usize)
    }

    /// The view's parts as an export draws them: with their clashes when shown, before explode
    /// and section.
    fn export_base(&self) -> Scene {
        let mut base = self.scene.copy();
        if let Some(r) = self.report.as_ref().filter(|_| self.clashes) {
            base.show_clashes(r);
        }
        base
    }

    /// Making a turntable GIF of the view's export frame for `size` (without the selection's
    /// tint), to run in the background. The first frame is what the frame shows now.
    pub fn gif_job(&self, size: [usize; 2], spin: Spin) -> impl FnOnce() -> anyhow::Result<Vec<u8>> + Send + 'static {
        let base = self.export_base();
        let (explode, section, look, cam, view) = (self.explode, self.section, self.look, self.cam, self.size);
        move || turntable(&base, explode, section, cam, &look, size, Some(view), &[], &spin)
    }

    /// Zoom and centre the view so its export frame for `size` holds the parts (all the way round a
    /// turn of `degrees`, exploded as far as `explode_cycle`).
    pub fn fit_export(&mut self, size: [usize; 2], degrees: f64, explode_cycle: f64) {
        let spin = Spin { degrees, explode_cycle, ..Spin::default() };
        let e = turntable_camera(&self.export_base(), self.explode, self.section, (self.cam.yaw, self.cam.pitch), size, self.cam.ortho, &spin);
        // The frame shows the export's picture at the view's scale: the view stands further back
        // as much as the frame is smaller than the view.
        let ([_, _, _, fh], _, _) = export_frame(self.size, size);
        self.cam = Camera { distance: e.distance * self.size[1] / fh.max(1.0), ..e };
        self.auto_fit = false;
    }

    /// Glide to an explode of `to` (0 = assembled).
    pub fn explode_to(&mut self, to: f64, now: f64) {
        self.explode_anim = Some((self.explode, to, now));
    }

    fn new() -> Self {
        let (_, yaw, pitch) = VIEWS[0];
        View3d {
            cam: Camera {
                target: [0.0; 3],
                yaw,
                pitch,
                distance: 300.0,
                ortho: false,
            },
            auto_fit: true,
            scene: Scene::default(),
            scene_rev: None,
            texture: None,
            drawn: None,
            ids: Vec::new(),
            ids_size: [0, 0],
            ids_density: 1.0,
            selected: Vec::new(),
            drag: None,
            changed_at: 0.0,
            editing: false,
            last_click: None,
            labels: false,
            shaded: false,
            floor: true,
            textures: true,
            edges: true,
            white: false,
            clashes: false,
            explode: 0.0,
            explode_anim: None,
            menu_part: None,
            size: [800.0, 600.0],
            look: Look::default(),
            section: None,
            export_frame: None,
            mating: None,
            broken: String::new(),
            report: None,
            checking: None,
            shown: Scene::default(),
            shown_key: String::new(),
            hover_face: None,
            hover_other: (0, [0, 0]),
            face_tabs: 0,
            nav: Default::default(),
        }
    }

    /// Look from a named view (see `VIEWS`), fitted.
    pub fn look_from(&mut self, name: &str) {
        if let Some((_, yaw, pitch)) = VIEWS.iter().find(|v| v.0 == name) {
            (self.cam.yaw, self.cam.pitch, self.auto_fit) = (*yaw, *pitch, true);
        }
    }

    pub fn fit(&mut self) {
        self.auto_fit = true;
    }

    /// Zoom in (`factor` > 1) or out on the middle of the view.
    pub fn zoom_by(&mut self, factor: f64) {
        self.cam.distance = (self.cam.distance / factor).clamp(5.0, 100_000.0);
        self.auto_fit = false;
    }

    pub fn ortho(&self) -> bool {
        self.cam.ortho
    }

    pub fn toggle_ortho(&mut self) {
        self.cam.ortho = !self.cam.ortho;
    }

    /// The part under a point of the view (`at` relative to its top-left, in points).
    fn pick(&self, at: Vec2) -> Option<u64> {
        let [w, h] = self.ids_size;
        let (x, y) = (
            (at.x * self.ids_density) as isize,
            (at.y * self.ids_density) as isize,
        );
        if x < 0 || y < 0 || x >= w as isize || y >= h as isize {
            return None;
        }
        Some(self.ids[y as usize * w + x as usize]).filter(|id| *id != 0)
    }
}

impl App {
    pub(super) fn toggle_3d(&mut self) {
        if self.three_d.take().is_none() {
            self.cancel();
            self.preview = None;
            self.three_d = Some(View3d::new());
        }
    }

    /// A new document is shown: start its 3D view afresh.
    pub(super) fn reset_3d(&mut self) {
        if self.three_d.is_some() {
            self.three_d = Some(View3d::new());
        }
    }

    pub(super) fn view3d_canvas(&mut self, ui: &mut egui::Ui) {
        let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        let ctx = ui.ctx().clone();
        let ppp = ctx.pixels_per_point();
        let now = ctx.input(|i| i.time);
        let Some(v) = self.three_d.as_mut() else {
            return;
        };
        {
            let mut d = self.doc.lock();
            if v.scene_rev != Some(d.rev) {
                let lib = library::get().clone();
                // Mates follow every change (a moved part, an edited 2D shape).
                let before = d.s.parts.clone();
                v.broken =
                    d.s.solve_mates(&lib)
                        .err()
                        .map(|b| describe(&b))
                        .unwrap_or_default();
                if d.s.parts != before {
                    d.touch();
                }
                v.scene.update(&d.s, &lib);
                v.report = None;
                v.scene_rev = Some(d.rev);
                v.selected.retain(|id| d.s.part(*id).is_some());
                v.changed_at = now;
            }
            // The check takes a while on big assemblies: it runs beside the view, which keeps
            // drawing; a check of an older revision is thrown away.
            if v.clashes && v.report.is_none() && v.checking.as_ref().is_none_or(|c| c.0 != d.rev) {
                let (tx, rx) = std::sync::mpsc::channel();
                let (s, lib) = (d.s.clone(), library::get().clone());
                std::thread::spawn(move || _ = tx.send(s.check_assembly(&lib)));
                v.checking = Some((d.rev, rx));
            }
            if let Some((rev, rx)) = &v.checking {
                match rx.try_recv() {
                    Ok(r) => {
                        if *rev == d.rev && v.clashes {
                            v.report = Some(r);
                            v.shown_key.clear();
                        }
                        v.checking = None;
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => {
                        ctx.request_repaint_after(std::time::Duration::from_millis(100))
                    }
                    Err(_) => v.checking = None,
                }
            }
        }
        // Explode glides out and back in.
        if let Some((from, to, start)) = v.explode_anim {
            let t = ((now - start) / EXPLODE_SECONDS).clamp(0.0, 1.0);
            let ease = t * t * (3.0 - 2.0 * t);
            v.explode = from + (to - from) * ease;
            v.changed_at = now;
            if t >= 1.0 {
                v.explode_anim = None;
            } else {
                ctx.request_repaint();
            }
        }
        let shown_key = format!(
            "{:?} {} {:?} {:?} {}",
            v.scene_rev, v.explode, v.section, v.clashes, v.labels
        );
        if shown_key != v.shown_key {
            let mut shown = v.scene.exploded(v.explode);
            if let Some(r) = v.report.as_ref().filter(|_| v.clashes) {
                shown.show_clashes(r);
            }
            if let Some((axis, at, above)) = v.section {
                shown = shown.sectioned(axis, at, above);
            }
            shown.bounds = v.scene.bounds;
            (v.shown, v.shown_key) = (shown, shown_key);
        }
        let (w, h) = (rect.width() as f64, rect.height() as f64);
        v.size = [w, h];
        if v.auto_fit {
            v.cam = match v.export_frame {
                // An export being set up: fit the parts in its frame.
                Some(size) => {
                    let e = Camera::fit(v.scene.bounds, v.cam.yaw, v.cam.pitch, size[0] as f64, size[1] as f64, v.cam.ortho);
                    let ([_, _, _, fh], _, _) = export_frame([w, h], size);
                    Camera { distance: e.distance * h / fh.max(1.0), ..e }
                }
                None => Camera::fit(v.scene.bounds, v.cam.yaw, v.cam.pitch, w, h, v.cam.ortho),
            };
        }
        let before = v.cam;
        v.nav.update(ui, rect, &mut v.cam, &mut v.auto_fit, now);

        // ---------- input ----------
        let shift = ui.input(|i| i.modifiers.shift);
        let origin = ui.input(|i| i.pointer.press_origin()).map(|p| p - rect.min);
        if response.drag_started_by(PointerButton::Primary) {
            let on = origin
                .and_then(|o| v.pick(o))
                .filter(|id| v.selected.contains(id));
            v.drag = Some(match (on, origin) {
                (Some(_), Some(o)) => {
                    let mut d = self.doc.lock();
                    d.checkpoint();
                    let from: Vec<(u64, V3)> = v
                        .selected
                        .iter()
                        .filter_map(|id| d.s.part(*id))
                        .map(|p| (p.id, p.position))
                        .collect();
                    let lib = library::get();
                    let z0 = v
                        .selected
                        .iter()
                        .filter_map(|id| d.s.part(*id))
                        .filter_map(|p| d.s.part_bounds(p, &lib))
                        .map(|[lo, hi]| (lo[2] + hi[2]) / 2.0)
                        .next()
                        .unwrap_or(0.0);
                    let pr = Projector::new(&v.cam, w, h);
                    match pr.floor_point(o.x as f64, o.y as f64, z0) {
                        Some(start) if !shift && v.cam.pitch.abs() >= LOW => {
                            Drag::Move { z0, start, from }
                        }
                        _ if !shift => Drag::Slide { from },
                        _ => Drag::Lift { from },
                    }
                }
                _ => Drag::Turn,
            });
        }
        if response.drag_started_by(PointerButton::Secondary)
            || response.drag_started_by(PointerButton::Middle)
        {
            v.drag = Some(Drag::Pan);
        }
        if response.dragged() {
            let delta = response.drag_delta();
            match &v.drag {
                Some(Drag::Turn) => {
                    v.cam.yaw -= delta.x as f64 * TURN;
                    v.cam.pitch = (v.cam.pitch + delta.y as f64 * TURN).clamp(-89.9, 89.9);
                    v.auto_fit = false;
                }
                Some(Drag::Pan) => {
                    let (r, u, _) = v.cam.basis();
                    let s = v.cam.scale(h);
                    for k in 0..3 {
                        v.cam.target[k] += (-delta.x as f64 * r[k] + delta.y as f64 * u[k]) / s;
                    }
                    v.auto_fit = false;
                }
                Some(Drag::Move { z0, start, from }) => {
                    let pr = Projector::new(&v.cam, w, h);
                    let at = response.interact_pointer_pos().map(|p| p - rect.min);
                    if let Some(p) = at.and_then(|a| pr.floor_point(a.x as f64, a.y as f64, *z0)) {
                        // Whole millimetres, so parts line up.
                        let (dx, dy) = ((p[0] - start[0]).round(), (p[1] - start[1]).round());
                        let mut d = self.doc.lock();
                        for (id, pos) in from {
                            if let Some(part) = d.s.part_mut(*id) {
                                part.position = [pos[0] + dx, pos[1] + dy, pos[2]];
                            }
                        }
                        d.touch();
                    }
                    v.auto_fit = false;
                }
                Some(Drag::Slide { from }) => {
                    // Seen from the side, the floor is too flat to drag over: follow the pointer in the screen's plane.
                    let total = origin
                        .zip(response.interact_pointer_pos().map(|p| p - rect.min))
                        .map_or(Vec2::ZERO, |(o, p)| p - o);
                    let (r, u, _) = v.cam.basis();
                    let sc = v.cam.scale(h);
                    let delta = [0, 1, 2]
                        .map(|k| ((total.x as f64 * r[k] - total.y as f64 * u[k]) / sc).round());
                    let mut d = self.doc.lock();
                    for (id, pos) in from {
                        if let Some(part) = d.s.part_mut(*id) {
                            part.position = [0, 1, 2].map(|k| pos[k] + delta[k]);
                        }
                    }
                    d.touch();
                    v.auto_fit = false;
                }
                Some(Drag::Lift { from }) => {
                    let total = origin
                        .zip(response.interact_pointer_pos().map(|p| p - rect.min))
                        .map_or(0.0, |(o, p)| (o.y - p.y) as f64);
                    let dz = (total / v.cam.scale(h)).round();
                    let mut d = self.doc.lock();
                    for (id, pos) in from {
                        if let Some(part) = d.s.part_mut(*id) {
                            part.position = [pos[0], pos[1], pos[2] + dz];
                        }
                    }
                    d.touch();
                    v.auto_fit = false;
                }
                None => {}
            }
        }
        if response.drag_stopped() {
            v.drag = None;
        }
        let mut double = None;
        if response.drag_started() {
            v.last_click = None;
        }
        // Picking faces for a mate: the face under the pointer, and a click takes it.
        let mut new_mate = None;
        v.hover_face = None;
        if v.mating.is_some()
            && let Some(at) = response.hover_pos().map(|p| p - rect.min)
            && let Some(id) = v.pick(at)
        {
            let d = self.doc.lock();
            let lib = library::get().clone();
            let (o, dir) = Projector::new(&v.cam, w, h).ray(at.x as f64, at.y as f64);
            let circles = v
                .mating
                .as_ref()
                .is_some_and(|m| m.kind == MateKind::Insert);
            // Tab: the next face under the pointer ("Select Other", as in Inventor).
            let spot = [at.x as i32, at.y as i32];
            if spot != v.hover_other.1 {
                v.hover_other = (0, spot);
            }
            v.hover_other.0 += std::mem::take(&mut v.face_tabs);
            // Within 8 points of a wall's edge, the wall: thin edges are easy to click.
            let snap = 8.0 / v.cam.scale(h).max(1e-9);
            let hits =
                d.s.part(id)
                    .map(|p| d.s.faces_at(p, &lib, o, dir, circles, snap))
                    .unwrap_or_default();
            if let Some(part) = d.s.part(id)
                && !hits.is_empty()
                && let Some((face, hit)) = hits.get(v.hover_other.0 % hits.len()).cloned()
                && let Ok(f) = d.s.part_face(part, &face, &lib)
            {
                v.hover_face = Some((FaceOn { part: id, face }, hit, f.placed(part).normal));
            }
        }
        let hover = v.hover_face.clone();
        if let Some(m) = v
            .mating
            .as_mut()
            .filter(|_| response.clicked_by(PointerButton::Primary))
        {
            match (hover, m.first.clone()) {
                (Some(f), None) => m.first = Some(f),
                (Some(f), Some(first)) if f.0.part != first.0.part => {
                    new_mate = Some((m.kind, first.0, f.0, m.offset, m.angle))
                }
                _ => {}
            }
        } else if response.clicked_by(PointerButton::Primary) {
            let hit = response
                .interact_pointer_pos()
                .and_then(|p| v.pick(p - rect.min));
            // A second click on the same part, soon and without a drag between: edit it in 2D.
            double = hit.filter(|id| {
                v.last_click
                    .is_some_and(|(last, t)| last == *id && now - t < DOUBLE)
            });
            v.last_click = hit.map(|id| (id, now));
            match (hit, shift) {
                (Some(id), true) if v.selected.contains(&id) => v.selected.retain(|s| *s != id),
                (Some(id), true) => v.selected.push(id),
                (Some(id), false) => v.selected = vec![id],
                (None, false) => v.selected.clear(),
                (None, true) => {}
            }
        }
        if response.hovered() {
            let (scroll, pinch) = ui.input(|i| (i.smooth_scroll_delta, i.zoom_delta()));
            let factor = pinch as f64 * (scroll.y as f64 * 0.0025).exp();
            if (factor - 1.0).abs() > 1e-4 {
                v.zoom_by(factor);
            }
        }
        if response.double_clicked_by(PointerButton::Middle) {
            v.auto_fit = true;
        }
        if v.cam != before {
            v.changed_at = now;
        }

        // ---------- picture ----------
        let busy = v.drag.is_some() || now - v.changed_at < SETTLE;
        let ss = if busy { 1 } else { 2 };
        // While moving, a big view (a 4K screen) is drawn at about BUSY_PIXELS and scaled up.
        let full = (w * h) as f32 * ppp * ppp;
        let density = if busy && full > BUSY_PIXELS {
            ppp * (BUSY_PIXELS / full).sqrt()
        } else {
            ppp
        };
        let (pw, ph) = (
            ((w as f32) * density).round().max(1.0) as usize,
            ((h as f32) * density).round().max(1.0) as usize,
        );
        let theme = super::theme::get();
        let (background, grid) = if v.white {
            // A soft white: pure white glares next to the parts.
            ([242, 241, 237], [222, 221, 216])
        } else {
            // A near-black canvas (dark themes) swallows the parts' shadows and edges: a dark grey.
            let c = theme.canvas;
            let dark = (c.r() as u32 + c.g() as u32 + c.b() as u32) < 3 * 50;
            let bg = if dark { c.lerp_to_gamma(Color32::from_rgb(64, 64, 68), 0.7) } else { c };
            (rgb(bg), rgb(bg.lerp_to_gamma(theme.text, 0.15)))
        };
        let look = Look {
            background,
            grid,
            accent: rgb(theme.selected),
            labels: v.labels,
            shaded: v.shaded,
            floor: v.floor,
            textures: v.textures,
            edges: v.edges,
        };
        v.look = look;
        let cam_key = [
            v.cam.target[0],
            v.cam.target[1],
            v.cam.target[2],
            v.cam.yaw,
            v.cam.pitch,
            v.cam.distance + if v.cam.ortho { 1e9 } else { 0.0 },
        ]
        .map(f64::to_bits);
        let key = (
            v.scene_rev.unwrap_or(0),
            cam_key,
            [pw, ph, ss],
            v.selected.clone(),
            format!("{} {} {} {} {} {}", v.shown_key, v.shaded, v.floor, v.textures, v.edges, v.white),
        );
        if v.drawn.as_ref() != Some(&key) || v.texture.is_none() {
            let frame = render(&v.shown, &v.cam, pw, ph, ss, &v.selected, &look);
            let img = egui::ColorImage::from_rgba_unmultiplied([pw, ph], &frame.rgba);
            match &mut v.texture {
                Some(t) => t.set(img, egui::TextureOptions::LINEAR),
                None => {
                    v.texture =
                        Some(ctx.load_texture("assembly-3d", img, egui::TextureOptions::LINEAR))
                }
            }
            (v.ids, v.ids_size, v.ids_density) = (frame.ids, [pw, ph], density);
            v.drawn = Some(key);
        }
        if busy {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(SETTLE));
        }
        let painter = ui.painter_at(rect);
        if let Some(t) = &v.texture {
            painter.image(
                t.id(),
                rect,
                Rect::from_min_max(Pos2::ZERO, egui::pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        // The frame an export being set up takes, the rest dimmed.
        if let Some(size) = v.export_frame {
            let ([x, y, fw, fh], _, _) = export_frame([w, h], size);
            let f = Rect::from_min_size(rect.min + vec2(x as f32, y as f32), vec2(fw as f32, fh as f32));
            let shade = Color32::from_black_alpha(100);
            for r in [
                Rect::from_min_max(rect.min, Pos2::new(rect.max.x, f.min.y)),
                Rect::from_min_max(Pos2::new(rect.min.x, f.max.y), rect.max),
                Rect::from_min_max(Pos2::new(rect.min.x, f.min.y), Pos2::new(f.min.x, f.max.y)),
                Rect::from_min_max(Pos2::new(f.max.x, f.min.y), Pos2::new(rect.max.x, f.max.y)),
            ] {
                painter.rect_filled(r, 0.0, shade);
            }
            painter.rect_stroke(f, 0.0, Stroke::new(1.5, theme.accent), egui::StrokeKind::Inside);
        }
        axes(&painter, rect, &v.cam, theme.text);
        v.nav.paint(&painter, rect, &v.cam);
        let hint = if v.scene.parts.is_empty() {
            "No parts yet. Select shapes in 2D, then 3D ▸ Add part."
        } else {
            "Drag: turn · Right-drag: pan · Wheel: zoom · Drag a selected part: move it (Shift: up/down) · Double-click: edit in 2D"
        };
        let hint = match &v.mating {
            Some(m) if m.first.is_none() => format!(
                "{}: click the face that stays (Esc cancels)",
                kind_label(m.kind)
            ),
            Some(m) => format!("{}: click the face of the part to move", kind_label(m.kind)),
            None => hint.to_string(),
        };
        painter.text(
            rect.left_top() + vec2(10.0, 8.0),
            Align2::LEFT_TOP,
            hint,
            FontId::proportional(12.0),
            theme.text_weak,
        );
        if !v.broken.is_empty() {
            painter.text(
                rect.left_top() + vec2(10.0, 26.0),
                Align2::LEFT_TOP,
                format!("Not holding: {}", v.broken),
                FontId::proportional(12.0),
                theme.error,
            );
        }
        // The picked and the pointed-at face: a dot and its normal.
        let pr = Projector::new(&v.cam, w, h);
        let marks = v
            .mating
            .as_ref()
            .and_then(|m| m.first.clone())
            .into_iter()
            .map(|f| (f, theme.selected))
            .chain(v.hover_face.clone().map(|f| (f, theme.accent)));
        let to_screen = |p: V3| {
            pr.project(p)
                .map(|q| rect.min + vec2(q[0] as f32, q[1] as f32))
        };
        let marks: Vec<_> = marks.collect();
        {
            // The whole face, outlined.
            let d = self.doc.lock();
            let lib = library::get().clone();
            for ((f, _, _), colour) in &marks {
                let Some(part) = d.s.part(f.part) else {
                    continue;
                };
                for ring in d.s.face_outline(part, &f.face, &lib) {
                    let pts: Vec<Pos2> = ring.iter().filter_map(|p| to_screen(*p)).collect();
                    if pts.len() == ring.len() && pts.len() > 1 {
                        painter.add(egui::Shape::closed_line(pts, Stroke::new(3.0, *colour)));
                    }
                }
            }
        }
        for ((_, at, n), colour) in marks {
            let tip = [0, 1, 2].map(|k| at[k] + n[k] * 12.0 / v.cam.scale(h).max(1e-9) * 2.0);
            if let (Some(a), Some(b)) = (pr.project(at), pr.project(tip)) {
                let (a, b) = (
                    rect.min + vec2(a[0] as f32, a[1] as f32),
                    rect.min + vec2(b[0] as f32, b[1] as f32),
                );
                painter.circle_filled(a, 5.0, colour);
                painter.arrow(a, b - a, Stroke::new(2.0, colour));
            }
        }
        if let Some((kind, a, b, offset, angle)) = new_mate {
            self.make_mate(kind, a, b, offset, angle);
        }
        if let Some(id) = double {
            self.edit_part_in_2d(id);
        }
        self.context_menu_3d(&response, rect);
    }

    /// Right-click (without dragging): the part's actions, or the view's on empty space.
    fn context_menu_3d(&mut self, response: &egui::Response, rect: Rect) {
        let Some(v) = self.three_d.as_mut() else {
            return;
        };
        if response.secondary_clicked() {
            let hit = response
                .interact_pointer_pos()
                .and_then(|p| v.pick(p - rect.min));
            if let Some(id) = hit.filter(|id| !v.selected.contains(id)) {
                v.selected = vec![id];
            }
            v.menu_part = hit;
        }
        let menu_part = v.menu_part;
        let doc = self.doc.clone();
        let chosen = v.selected.clone();
        let mut action = None;
        let mut view = None;
        response.context_menu(|ui| {
            let Some(id) = menu_part else {
                let Some(v) = self.three_d.as_ref() else {
                    return;
                };
                for (on, label, what) in [
                    (false, "Fit", ViewToggle::Fit),
                    (v.shaded, "Shaded", ViewToggle::Shaded),
                    (v.floor, "Floor", ViewToggle::Floor),
                    (v.textures, "Textures", ViewToggle::Textures),
                    (v.edges, "Edges", ViewToggle::Edges),
                    (v.white, "White background", ViewToggle::White),
                    (v.labels, "Labels", ViewToggle::Labels),
                    (v.explode > 0.0, "Explode", ViewToggle::Explode),
                    (v.clashes, "Interference", ViewToggle::Clashes),
                    (false, "Save picture…", ViewToggle::Picture),
                ] {
                    let text = if on {
                        format!("{} {label}", super::lucide::CHECK)
                    } else {
                        label.to_string()
                    };
                    if ui.button(text).clicked() {
                        view = Some(what);
                        ui.close();
                    }
                }
                return;
            };
            let (opacity, grounded, name) = {
                let d = doc.lock();
                let p = d.s.part(id);
                (
                    p.and_then(|p| p.opacity).unwrap_or(1.0),
                    p.is_some_and(|p| p.grounded),
                    p.map_or(String::new(), |p| {
                        if p.name.is_empty() {
                            format!("Part {}", p.id)
                        } else {
                            p.name.clone()
                        }
                    }),
                )
            };
            ui.label(
                egui::RichText::new(if chosen.len() > 1 {
                    format!("{} parts", chosen.len())
                } else {
                    name
                })
                .strong(),
            );
            ui.horizontal(|ui| {
                ui.label("Opacity");
                let mut o = opacity;
                let r = ui.add(egui::Slider::new(&mut o, 0.05..=1.0).max_decimals(2));
                if r.changed() {
                    let mut d = doc.lock();
                    // One undo step per drag (or per click).
                    if r.drag_started() || !r.dragged() {
                        d.checkpoint();
                    }
                    for pid in &chosen {
                        if let Some(p) = d.s.part_mut(*pid) {
                            p.opacity = (o < 1.0).then_some(o);
                        }
                    }
                    d.touch();
                }
            });
            let mut g = grounded;
            if ui
                .checkbox(&mut g, "Grounded")
                .on_hover_text("Mates never move it")
                .changed()
            {
                let mut d = doc.lock();
                d.checkpoint();
                for pid in &chosen {
                    if let Some(p) = d.s.part_mut(*pid) {
                        p.grounded = g;
                    }
                }
                d.touch();
            }
            ui.separator();
            ui.horizontal(|ui| {
                ui.label("Turn 90°");
                for (k, n) in ["X", "Y", "Z"].iter().enumerate() {
                    if ui.button(*n).clicked() {
                        action = Some(PartAction::Turn(k));
                    }
                }
            });
            for (label, a) in [
                ("Lay flat", PartAction::LayFlat),
                ("On floor", PartAction::OnFloor),
                ("Duplicate", PartAction::Duplicate),
                ("Edit in 2D", PartAction::Edit2d),
            ] {
                if ui.button(label).clicked() {
                    action = Some(a);
                    ui.close();
                }
            }
            ui.separator();
            if ui.button("Delete part").clicked() {
                action = Some(PartAction::Delete);
                ui.close();
            }
        });
        match action {
            Some(PartAction::Turn(axis)) => self.turn_parts(axis, 90.0),
            Some(PartAction::LayFlat) => self.lay_flat_parts(),
            Some(PartAction::OnFloor) => self.drop_parts(),
            Some(PartAction::Edit2d) => {
                if let Some(id) = menu_part {
                    self.edit_part_in_2d(id)
                }
            }
            Some(PartAction::Duplicate) => self.duplicate_parts(),
            Some(PartAction::Delete) => self.delete_parts(),
            Some(PartAction::Use2d) | None => {}
        }
        let now = response.ctx.input(|i| i.time);
        let mut save_picture = false;
        if let (Some(what), Some(v)) = (view, self.three_d.as_mut()) {
            match what {
                ViewToggle::Fit => v.fit(),
                ViewToggle::Shaded => v.shaded = !v.shaded,
                ViewToggle::Floor => v.floor = !v.floor,
                ViewToggle::Textures => v.textures = !v.textures,
                ViewToggle::Edges => v.edges = !v.edges,
                ViewToggle::White => v.white = !v.white,
                ViewToggle::Labels => v.labels = !v.labels,
                ViewToggle::Explode => {
                    let to = if v.explode > 0.0 { 0.0 } else { 0.6 };
                    v.explode_to(to, now);
                }
                ViewToggle::Clashes => v.clashes = !v.clashes,
                ViewToggle::Picture => save_picture = true,
            }
        }
        if save_picture {
            self.png.open = true;
        }
    }

    /// Keys in the 3D view: Delete removes the selected parts, Esc clears the selection, Z fits.
    pub(super) fn keys_3d(&mut self, ctx: &egui::Context) {
        if ctx.text_edit_focused() || self.settings.is_some() || self.confirm_close {
            return;
        }
        let consume = |mods: Modifiers, k: Key| ctx.input_mut(|i| i.consume_key(mods, k));
        let (ctrl, ctrl_shift) = (Modifiers::COMMAND, Modifiers::COMMAND | Modifiers::SHIFT);
        match () {
            _ if consume(ctrl_shift, Key::Z) || consume(ctrl, Key::Y) => _ = self.doc.lock().redo(),
            _ if consume(ctrl, Key::Z) => _ = self.doc.lock().undo(),
            _ if consume(ctrl_shift, Key::S) => self.save(ctx, true),
            _ if consume(ctrl, Key::S) => self.save(ctx, false),
            _ if consume(ctrl, Key::O) => self.open_dialog(ctx),
            _ if consume(ctrl, Key::D) => self.duplicate_parts(),
            _ if consume(Modifiers::NONE, Key::Delete)
                || consume(Modifiers::NONE, Key::Backspace) =>
            {
                self.delete_parts()
            }
            _ if consume(Modifiers::NONE, Key::Escape) => {
                if let Some(v) = &mut self.three_d
                    && v.mating.take().is_none()
                {
                    v.selected.clear();
                }
            }
            _ if consume(Modifiers::NONE, Key::Z) => {
                if let Some(v) = &mut self.three_d {
                    v.fit();
                }
            }
            _ => {}
        }
    }

    // ---------- mates ----------

    /// Start picking the two faces of a new mate.
    pub(super) fn start_mate(&mut self, kind: MateKind) {
        if self.three_d.is_none() {
            self.toggle_3d();
        }
        if let Some(v) = &mut self.three_d {
            let (offset, angle) = v
                .mating
                .as_ref()
                .map_or((0.0, 90.0), |m| (m.offset, m.angle));
            v.mating = Some(Mating {
                kind,
                offset,
                angle,
                first: None,
            });
        }
    }

    /// Add a mate as one undo step; on an error nothing changes and the status bar says why.
    fn make_mate(&mut self, kind: MateKind, a: FaceOn, b: FaceOn, offset: f64, angle: f64) {
        let lib = library::get().clone();
        let mut d = self.doc.lock();
        let before = d.s.clone();
        match d.add_mate(kind, a, b.clone(), offset, angle, &lib) {
            Ok(_) => {
                d.push_undo(before);
                drop(d);
                self.message = format!("{} added.", kind_label(kind));
                if let Some(v) = &mut self.three_d {
                    v.mating = None;
                    v.selected = vec![b.part];
                }
            }
            Err(e) => {
                d.s = before;
                d.touch();
                drop(d);
                self.message =
                    format!("Could not add the {}: {e}", kind_label(kind).to_lowercase());
                if let Some(m) = self.three_d.as_mut().and_then(|v| v.mating.as_mut()) {
                    m.first = None;
                }
            }
        }
    }

    // ---------- part commands (ribbon, panel and keys) ----------

    /// The selected parts' ids.
    pub(super) fn chosen_parts(&self) -> Vec<u64> {
        self.three_d
            .as_ref()
            .map(|v| v.selected.clone())
            .unwrap_or_default()
    }

    /// Make a part of the shapes selected in 2D and show it in 3D, selected.
    pub(super) fn add_part(&mut self) {
        let lib = library::get().clone();
        let result = {
            let mut d = self.doc.lock();
            let items = d.selection.clone();
            if items.is_empty() {
                Err(
                    "Select the shapes of a part first (its cut outline, holes and engraving)."
                        .to_string(),
                )
            } else {
                let before = d.s.clone();
                let name = d.item(items[0]).map(|i| i.name.clone()).unwrap_or_default();
                d.add_part(&name, items, &lib)
                    .inspect(|_| d.push_undo(before))
            }
        };
        match result {
            Ok(id) => {
                if self.three_d.is_none() {
                    self.toggle_3d();
                }
                if let Some(v) = &mut self.three_d {
                    v.selected = vec![id];
                    v.fit();
                }
                self.message =
                    "Part added. Turn and move it in the panel on the right, or drag it.".into();
            }
            Err(e) => self.message = e,
        }
    }

    /// Change the selected parts as one undo step.
    pub(super) fn on_parts(&mut self, f: impl Fn(&mut Part, &crate::model::State)) {
        let ids = self.chosen_parts();
        if ids.is_empty() {
            self.message =
                "Select a part first (click it in the 3D view or in the parts list).".into();
            return;
        }
        let mut d = self.doc.lock();
        d.checkpoint();
        let s = d.s.clone();
        for id in &ids {
            if let Some(p) = d.s.part_mut(*id) {
                f(p, &s);
            }
        }
        d.touch();
    }

    /// Turn the selected parts a quarter about a world axis, each around its own middle.
    pub(super) fn turn_parts(&mut self, axis: usize, degrees: f64) {
        let lib = library::get().clone();
        self.on_parts(|p, s| {
            let c = s.part_bounds(p, &lib).map_or(p.position, |[lo, hi]| {
                [0, 1, 2].map(|k| (lo[k] + hi[k]) / 2.0)
            });
            p.turn(axis, degrees, c);
        });
    }

    /// Put the selected parts down on the floor (their lowest point at z = 0).
    pub(super) fn drop_parts(&mut self) {
        let lib = library::get().clone();
        self.on_parts(|p, s| {
            if let Some([lo, _]) = s.part_bounds(p, &lib) {
                p.position[2] -= lo[2];
            }
        });
    }

    /// Lay the selected parts flat on the floor, keeping where they are.
    pub(super) fn lay_flat_parts(&mut self) {
        let lib = library::get().clone();
        self.on_parts(|p, s| {
            let lo = s.part_bounds(p, &lib).map_or(p.position, |[lo, _]| lo);
            p.rotation = [0.0; 3];
            p.position = [lo[0], lo[1], 0.0];
        });
    }

    pub(super) fn delete_parts(&mut self) {
        let ids = self.chosen_parts();
        if ids.is_empty() {
            return;
        }
        let mut d = self.doc.lock();
        d.checkpoint();
        d.delete_parts(&ids);
    }

    /// Copy the selected parts (beside the originals) and select the copies.
    pub(super) fn duplicate_parts(&mut self) {
        let ids = self.chosen_parts();
        if ids.is_empty() {
            return;
        }
        let lib = library::get().clone();
        let mut d = self.doc.lock();
        d.checkpoint();
        let mut new = Vec::new();
        for id in ids {
            let Some(mut p) = d.s.part(id).cloned() else {
                continue;
            };
            let width =
                d.s.part_bounds(&p, &lib)
                    .map_or(0.0, |[lo, hi]| hi[0] - lo[0]);
            p.id = d.new_id();
            p.position[0] += width + 10.0;
            new.push(p.id);
            d.s.parts.push(p);
        }
        d.touch();
        drop(d);
        if let Some(v) = &mut self.three_d {
            v.selected = new;
        }
    }

    /// Go back to 2D with the part's shapes selected and in view.
    pub(super) fn edit_part_in_2d(&mut self, id: u64) {
        let items = {
            let mut d = self.doc.lock();
            let items: Vec<u64> = d.s.part(id).map(|p| p.items.clone()).unwrap_or_default();
            d.selection = items
                .iter()
                .copied()
                .filter(|i| d.item(*i).is_some_and(|it| d.s.editable(it)))
                .collect();
            items
        };
        if !items.is_empty() {
            self.three_d = None;
            self.zoom_selection();
        }
    }

    /// Make the selected part out of the shapes selected in 2D instead.
    pub(super) fn use_2d_selection(&mut self, id: u64) {
        let mut d = self.doc.lock();
        let items = d.selection.clone();
        let mut test = match d.s.part(id) {
            Some(p) => p.clone(),
            None => return,
        };
        test.items = items.clone();
        if items.is_empty() || crate::model::assembly::outline_bbox(&d.s, &test).is_none() {
            drop(d);
            self.message = "Select the part's shapes in 2D first (a closed cut outline).".into();
            return;
        }
        d.checkpoint();
        d.s.part_mut(id).unwrap().items = items;
        d.touch();
    }

    // ---------- the parts panel ----------

    pub(super) fn assembly_panel(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical()
            .id_salt("assembly")
            .show(ui, |ui| self.assembly_panel_inner(ui));
    }

    /// Show settings, the interference check and the mates.
    fn inspect_panel(&mut self, ui: &mut egui::Ui) {
        let lib = library::get().clone();
        let state = self.doc.lock().s.clone();
        let name = |id: u64| {
            state.part(id).map_or(format!("#{id}"), |p| {
                if p.name.is_empty() {
                    format!("#{id}")
                } else {
                    p.name.clone()
                }
            })
        };
        let Some(v) = self.three_d.as_mut() else {
            return;
        };
        egui::CollapsingHeader::new("Show")
            .default_open(false)
            .show(ui, |ui| {
                ui.checkbox(&mut v.labels, "Labels")
                    .on_hover_text("Write each part's id and name on it");
                ui.horizontal(|ui| {
                    ui.label("Explode");
                    ui.add(egui::Slider::new(&mut v.explode, 0.0..=2.0).max_decimals(2))
                        .on_hover_text(
                            "Move the parts apart from the middle, to see how they go together",
                        );
                });
                ui.horizontal(|ui| {
                    let mut on = v.section.is_some();
                    if ui
                        .checkbox(&mut on, "Section")
                        .on_hover_text("Cut the assembly open to look inside")
                        .changed()
                    {
                        v.section = on.then(|| {
                            let mid = v.scene.bounds.map_or(0.0, |[lo, hi]| (lo[0] + hi[0]) / 2.0);
                            (0, mid.round(), false)
                        });
                    }
                    if let Some((axis, at, above)) = &mut v.section {
                        egui::ComboBox::from_id_salt("section_axis")
                            .width(40.0)
                            .selected_text(["X", "Y", "Z"][*axis])
                            .show_ui(ui, |ui| {
                                for (k, n) in ["X", "Y", "Z"].iter().enumerate() {
                                    ui.selectable_value(axis, k, *n);
                                }
                            });
                        ui.add(egui::DragValue::new(at).speed(0.5).suffix(" mm"));
                        ui.checkbox(above, "flip")
                            .on_hover_text("Keep the other side");
                    }
                });
            });
        egui::CollapsingHeader::new("Check")
            .default_open(v.clashes)
            .show(ui, |ui| {
                if ui
                    .checkbox(&mut v.clashes, "Show interference")
                    .on_hover_text(
                        "Parts that cut into each other turn red; each overlap gets a red box",
                    )
                    .changed()
                {
                    v.report = None;
                    v.shown_key.clear();
                }
                match v.report.as_ref().filter(|_| v.clashes) {
                    Some(r) => {
                        if r.interference.is_empty()
                            && r.floating.is_empty()
                            && r.below_floor.is_empty()
                        {
                            ui.colored_label(
                                super::theme::get().ok,
                                "No parts cut into each other, none float.",
                            );
                        }
                        for c in &r.interference {
                            ui.colored_label(
                                super::theme::get().error,
                                format!(
                                    "{} and {} overlap, about {:.0} mm³",
                                    name(c.a),
                                    name(c.b),
                                    c.volume
                                ),
                            );
                        }
                        for id in &r.floating {
                            ui.colored_label(
                                super::theme::get().warn,
                                format!("{} floats (touches nothing)", name(*id)),
                            );
                        }
                        for id in &r.below_floor {
                            ui.colored_label(
                                super::theme::get().warn,
                                format!("{} goes below the floor", name(*id)),
                            );
                        }
                    }
                    None if v.clashes => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(egui::RichText::new("Checking…").weak());
                        });
                    }
                    None => {
                        _ = ui
                            .label(egui::RichText::new("Turn it on to check the assembly.").weak())
                    }
                }
            });
        let mut picking = None;
        let mut remove = None;
        let mut edited = None;
        egui::CollapsingHeader::new(format!("Mates ({})", state.mates.len())).default_open(true).show(ui, |ui| {
            ui.horizontal(|ui| {
                for kind in [MateKind::Mate, MateKind::Flush, MateKind::Angle, MateKind::Insert] {
                    let on = v.mating.as_ref().is_some_and(|m| m.kind == kind);
                    let tip = match kind {
                        MateKind::Mate => "The faces touch, facing each other",
                        MateKind::Flush => "The faces lie in one plane, facing the same way",
                        MateKind::Angle => "The faces stand at an angle",
                        MateKind::Insert => "Two circles share an axis and meet (a peg in a hole)",
                    };
                    if ui.selectable_label(on, kind_label(kind)).on_hover_text(tip).clicked() {
                        picking = Some(kind);
                    }
                }
            });
            if let Some(m) = &mut v.mating {
                ui.horizontal(|ui| {
                    if m.kind == MateKind::Angle {
                        ui.label("Angle");
                        ui.add(egui::DragValue::new(&mut m.angle).speed(1.0).suffix("°"));
                    } else {
                        ui.label("Offset");
                        ui.add(egui::DragValue::new(&mut m.offset).speed(0.1).suffix(" mm"));
                    }
                });
                ui.label(egui::RichText::new(if m.first.is_none() { "Click the face that stays, then the face of the part to move. Esc cancels." } else { "Now click the face of the part to move." }).weak());
            }
            let errors = state.mate_errors(&lib);
            let only = v.selected.clone();
            for m in state.mates.iter().filter(|m| only.is_empty() || only.contains(&m.a.part) || only.contains(&m.b.part)) {
                ui.horizontal(|ui| {
                    let holds = errors.iter().find(|e| e.0 == m.id).is_some_and(|e| e.1.as_ref().is_ok_and(|x| *x < 1e-3));
                    let (mark, colour) = if holds { (super::lucide::CHECK, super::theme::get().ok) } else { (super::lucide::TRIANGLE_ALERT, super::theme::get().error) };
                    ui.colored_label(colour, mark).on_hover_text(if holds { "Holds".to_string() } else { errors.iter().find(|e| e.0 == m.id).map_or(String::new(), |e| e.1.as_ref().map_or_else(|x| x.clone(), |x| format!("{x:.3} off"))) });
                    ui.label(format!("{} {} → {}", kind_label(m.kind), name(m.a.part), name(m.b.part)));
                    let mut value = if m.kind == MateKind::Angle { m.angle } else { m.offset };
                    let r = ui.add(egui::DragValue::new(&mut value).speed(if m.kind == MateKind::Angle { 1.0 } else { 0.1 }).suffix(if m.kind == MateKind::Angle { "°" } else { " mm" }));
                    if r.changed() {
                        edited = Some((m.id, value, r.dragged() || r.has_focus()));
                    }
                    if ui.small_button(super::lucide::X).on_hover_text("Remove the mate (the parts stay where they are)").clicked() {
                        remove = Some(m.id);
                    }
                });
            }
        });
        if let Some(kind) = picking {
            self.start_mate(kind);
        }
        if let Some(id) = remove {
            let mut d = self.doc.lock();
            d.checkpoint();
            d.delete_mates(&[id]);
        }
        if let Some((id, value, _)) = edited {
            let editing = self.three_d.as_ref().is_some_and(|v| v.editing);
            let mut d = self.doc.lock();
            if !editing {
                d.checkpoint();
            }
            if let Some(m) = d.s.mates.iter_mut().find(|m| m.id == id) {
                if m.kind == MateKind::Angle {
                    m.angle = value
                } else {
                    m.offset = value
                }
            }
            d.touch();
            drop(d);
            if let Some(v) = &mut self.three_d {
                v.editing = true;
            }
        } else if !(ui.ctx().memory(|m| m.focused().is_some())
            || ui.input(|i| i.pointer.any_down()))
            && let Some(v) = &mut self.three_d
        {
            v.editing = false;
        }
    }

    fn assembly_panel_inner(&mut self, ui: &mut egui::Ui) {
        ui.heading("3D assembly");
        let selection = self.doc.lock().selection.len();
        ui.horizontal(|ui| {
            let add = ui.add_enabled(
                selection > 0,
                egui::Button::new(format!("{} Add part", super::lucide::PLUS)),
            );
            if add
                .on_hover_text("Make a part of the shapes selected in 2D")
                .on_disabled_hover_text("Select shapes in 2D first (switch back with 3D view)")
                .clicked()
            {
                self.add_part();
            }
        });
        ui.separator();
        self.inspect_panel(ui);
        ui.separator();
        let lib = library::get().clone();
        let (parts, state) = {
            let d = self.doc.lock();
            (d.s.parts.clone(), d.s.clone())
        };
        let Some(v) = self.three_d.as_mut() else {
            return;
        };
        if parts.is_empty() {
            ui.label(egui::RichText::new("A part is a shape from the drawing (a cut outline with its holes and engraving) made as thick as the material and placed in 3D. Select the shapes of one part in 2D, then Add part.").weak());
            return;
        }
        egui::ScrollArea::vertical()
            .id_salt("parts")
            .max_height(180.0)
            .show(ui, |ui| {
                for p in &parts {
                    let on = v.selected.contains(&p.id);
                    let size = crate::model::assembly::outline_bbox(&state, p)
                        .map(|[_, _, w, h]| {
                            format!("{w:.0} × {h:.0} × {:.1}", state.part_thickness(p, &lib))
                        })
                        .unwrap_or_default();
                    let name = if p.name.is_empty() {
                        format!("Part {}", p.id)
                    } else {
                        p.name.clone()
                    };
                    let r = ui.selectable_label(on, format!("{name}   {size} mm"));
                    if r.clicked() {
                        if ui.input(|i| i.modifiers.shift) {
                            if on {
                                v.selected.retain(|s| *s != p.id)
                            } else {
                                v.selected.push(p.id)
                            }
                        } else {
                            v.selected = vec![p.id];
                        }
                    }
                }
            });
        ui.separator();
        let chosen: Vec<u64> = v.selected.clone();
        let [id] = chosen.as_slice() else {
            if chosen.len() > 1 {
                ui.label(format!("{} parts selected", chosen.len()));
            } else {
                ui.label(egui::RichText::new("Click a part to change it.").weak());
            }
            return;
        };
        let id = *id;
        let Some(mut p) = parts.iter().find(|p| p.id == id).cloned() else {
            return;
        };
        let original = p.clone();
        let mut action = None;
        egui::Grid::new("part_props")
            .num_columns(2)
            .spacing([8.0, 6.0])
            .show(ui, |ui| {
                ui.label("Name");
                ui.text_edit_singleline(&mut p.name);
                ui.end_row();

                ui.label("Opacity");
                let mut o = p.opacity.unwrap_or(1.0);
                if ui
                    .add(egui::Slider::new(&mut o, 0.05..=1.0).max_decimals(2))
                    .on_hover_text("See-through parts show what is behind them and cast no shadow (pictures for assembly instructions)")
                    .changed()
                {
                    p.opacity = (o < 1.0).then_some(o);
                }
                ui.end_row();

                ui.label("Grounded");
                ui.checkbox(&mut p.grounded, "")
                    .on_hover_text("Mates never move a grounded part (the first part is grounded)");
                ui.end_row();

                ui.label("Thickness");
                ui.horizontal(|ui| {
                    let mut own = p.thickness.is_some();
                    let used = state.part_thickness(&original, &lib);
                    if ui
                        .checkbox(&mut own, "")
                        .on_hover_text("Its own thickness; off = the material's")
                        .changed()
                    {
                        p.thickness = own.then_some(used);
                    }
                    match &mut p.thickness {
                        Some(t) => {
                            _ = ui.add(
                                egui::DragValue::new(t)
                                    .range(0.1..=1000.0)
                                    .speed(0.1)
                                    .max_decimals(2)
                                    .suffix(" mm"),
                            )
                        }
                        None => _ = ui.label(format!("{used} mm (material)")),
                    }
                });
                ui.end_row();

                ui.label("Position");
                ui.horizontal(|ui| {
                    for (k, axis) in ["X", "Y", "Z"].iter().enumerate() {
                        ui.add(
                            egui::DragValue::new(&mut p.position[k])
                                .speed(0.5)
                                .max_decimals(2)
                                .prefix(format!("{axis} ")),
                        )
                        .on_hover_text("mm");
                    }
                });
                ui.end_row();

                ui.label("Rotation");
                ui.horizontal(|ui| {
                    for (k, axis) in ["X", "Y", "Z"].iter().enumerate() {
                        ui.add(
                            egui::DragValue::new(&mut p.rotation[k])
                                .speed(1.0)
                                .max_decimals(2)
                                .prefix(format!("{axis} "))
                                .suffix("°"),
                        )
                        .on_hover_text(
                            "Degrees about X, then Y, then Z (around the part's corner)",
                        );
                    }
                });
                ui.end_row();

                ui.label("Turn 90°");
                ui.horizontal(|ui| {
                    for (k, axis) in ["X", "Y", "Z"].iter().enumerate() {
                        if ui
                            .button(format!("{} {axis}", super::lucide::ROTATE_3D))
                            .on_hover_text(format!(
                                "Turn a quarter about the world {axis} axis, around its middle"
                            ))
                            .clicked()
                        {
                            action = Some(PartAction::Turn(k));
                        }
                    }
                });
                ui.end_row();

                ui.label("Place");
                ui.horizontal(|ui| {
                    if ui
                        .button("Lay flat")
                        .on_hover_text("Lie flat on the floor where it is")
                        .clicked()
                    {
                        action = Some(PartAction::LayFlat);
                    }
                    if ui
                        .button("On floor")
                        .on_hover_text("Lower or raise it until it stands on the floor")
                        .clicked()
                    {
                        action = Some(PartAction::OnFloor);
                    }
                });
                ui.end_row();

                ui.label("Colour");
                ui.horizontal(|ui| {
                    let mut own = p.color.is_some();
                    if ui
                        .checkbox(&mut own, "")
                        .on_hover_text("Its own colour; off = the material's")
                        .changed()
                    {
                        p.color = own.then_some([200, 200, 200]);
                    }
                    match &mut p.color {
                        Some(c) => _ = ui.color_edit_button_srgb(c),
                        None => _ = ui.label("material"),
                    }
                });
                ui.end_row();

                ui.label("Shapes");
                ui.horizontal(|ui| {
                    ui.label(format!("{}", p.items.len()));
                    if ui
                        .button("Edit in 2D")
                        .on_hover_text(
                            "Go to 2D with its shapes selected (or double-click the part)",
                        )
                        .clicked()
                    {
                        action = Some(PartAction::Edit2d);
                    }
                    if ui
                        .add_enabled(selection > 0, egui::Button::new("Use 2D selection"))
                        .on_hover_text("Make it of the shapes selected in 2D instead")
                        .clicked()
                    {
                        action = Some(PartAction::Use2d);
                    }
                });
                ui.end_row();
            });
        ui.horizontal(|ui| {
            if ui
                .button(format!("{} Duplicate", super::lucide::COPY))
                .on_hover_text("Ctrl+D")
                .clicked()
            {
                action = Some(PartAction::Duplicate);
            }
            if ui
                .button(format!("{} Delete part", super::lucide::TRASH))
                .on_hover_text("Del. Its shapes stay in the drawing.")
                .clicked()
            {
                action = Some(PartAction::Delete);
            }
        });

        // One undo step per edit: the first change after the panel was idle saves the state from before it.
        let busy = ui.ctx().memory(|m| m.focused().is_some()) || ui.input(|i| i.pointer.any_down());
        if p != original {
            let mut d = self.doc.lock();
            if !v.editing {
                d.checkpoint();
            }
            if let Some(target) = d.s.part_mut(id) {
                *target = p;
            }
            d.touch();
            v.editing = true;
        } else if !busy {
            v.editing = false;
        }
        match action {
            Some(PartAction::Turn(axis)) => self.turn_parts(axis, 90.0),
            Some(PartAction::LayFlat) => self.lay_flat_parts(),
            Some(PartAction::OnFloor) => self.drop_parts(),
            Some(PartAction::Edit2d) => self.edit_part_in_2d(id),
            Some(PartAction::Use2d) => self.use_2d_selection(id),
            Some(PartAction::Duplicate) => self.duplicate_parts(),
            Some(PartAction::Delete) => self.delete_parts(),
            None => {}
        }
    }
}

pub(super) fn kind_label(k: MateKind) -> &'static str {
    match k {
        MateKind::Mate => "Mate",
        MateKind::Flush => "Flush",
        MateKind::Angle => "Angle",
        MateKind::Insert => "Insert",
    }
}

/// The X, Y and Z axes as seen from the camera, in the bottom-left corner.
fn axes(painter: &egui::Painter, rect: Rect, cam: &Camera, text: Color32) {
    let pr = Projector::new(cam, 100.0, 100.0);
    let centre = rect.left_bottom() + vec2(42.0, -42.0);
    for (dir, name, colour) in [
        ([1.0, 0.0, 0.0], "X", Color32::from_rgb(220, 60, 60)),
        ([0.0, 1.0, 0.0], "Y", Color32::from_rgb(60, 170, 70)),
        ([0.0, 0.0, 1.0], "Z", Color32::from_rgb(60, 110, 230)),
    ] {
        let [x, y] = pr.direction(dir);
        let end = centre + vec2(x as f32, y as f32) * 26.0;
        painter.line_segment([centre, end], Stroke::new(2.0, colour));
        painter.text(
            centre + vec2(x as f32, y as f32) * 34.0,
            Align2::CENTER_CENTER,
            name,
            FontId::proportional(11.0),
            text,
        );
    }
}

fn rgb(c: Color32) -> [u8; 3] {
    [c.r(), c.g(), c.b()]
}
