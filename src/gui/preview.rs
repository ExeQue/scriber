//! Preview mode: the canvas shows only what the laser makes (see `model::preview`), on the material's
//! colour, with loose pieces shadowed (pieces cut from pieces in turns of shade). Nothing can be edited until it is turned off.

use super::App;
use super::geometry_cache::tessellate;
use crate::library::textures::{self, Texture, Tiling};
use crate::model::preview::{Palette, mark, palette, scene};
use crate::model::{Op, Point, Shape};
use eframe::egui::{self, Align2, Color32, FontId, PointerButton, Pos2, Rect, Stroke, vec2};

type Mesh = (Vec<[f32; 2]>, Vec<u32>);

/// The preview's geometry in mm, rebuilt when the document changes or the zoom needs other curves.
#[derive(Default)]
pub(super) struct Preview {
    key: Option<(u64, i32)>,
    /// Fill of each cut-out outline, and how deep it lies (see `model::preview::Scene`).
    pieces: Vec<(Option<Mesh>, usize)>,
    /// Each line with its op and the index of its item.
    lines: Vec<(Vec<Point>, Op, usize)>,
    /// Indices of the engraved items and images in the document.
    engraved: Vec<usize>,
    /// The material's texture picture on the GPU, and the texture it was made for.
    texture: Option<(Texture, egui::TextureHandle)>,
}

/// How much a piece lies lighter than the sheet (white over it, see `Palette::level`), by depth.
fn lift(depth: usize) -> f32 {
    if depth.is_multiple_of(2) { 0.15 } else { 0.3 }
}

/// Per channel, how a colour relates to the sheet's: a texture times this looks as the colour does
/// on the plain sheet (no lighter than the texture).
fn ratio(c: [u8; 3], sheet: [u8; 3]) -> Color32 {
    let k = |i: usize| ((c[i] as f32 + 1.0) / (sheet[i] as f32 + 1.0)).min(1.0);
    Color32::from_rgb((k(0) * 255.0) as u8, (k(1) * 255.0) as u8, (k(2) * 255.0) as u8)
}

impl Preview {
    /// The material's texture picture as a GPU texture (made again when it changes); None without
    /// a picture.
    fn texture(&mut self, ctx: &egui::Context, t: &Texture) -> Option<egui::TextureId> {
        if self.texture.as_ref().is_none_or(|(k, _)| k != t) {
            let loaded = textures::load(t)?;
            let img = loaded.image.as_ref()?;
            // At most 2048 px a side: the preview does not need more, and every GPU takes it.
            let img = if img.width().max(img.height()) > 2048 {
                image::imageops::thumbnail(img, (img.width() * 2048 / img.width().max(img.height())).max(1), (img.height() * 2048 / img.width().max(img.height())).max(1))
            } else {
                img.clone()
            };
            let colour = egui::ColorImage::from_rgb([img.width() as usize, img.height() as usize], img.as_raw());
            let wrap = match t.tiling {
                Tiling::Repeat => egui::TextureOptions::LINEAR_REPEAT,
                Tiling::Mirror => egui::TextureOptions::LINEAR_MIRRORED_REPEAT,
            };
            let handle = ctx.load_texture("material-texture", colour, wrap.with_mipmap_mode(Some(egui::TextureFilter::Linear)));
            self.texture = Some((t.clone(), handle));
        }
        self.texture.as_ref().map(|(_, h)| h.id())
    }
}

fn rgb([r, g, b]: [u8; 3]) -> Color32 {
    Color32::from_rgb(r, g, b)
}

impl Preview {
    /// Rebuild the meshes when the document changed or the zoom needs curves of another fineness
    /// (`tol` in mm, rounded down to a power of two so small zoom steps reuse them).
    fn update(&mut self, state: &crate::model::State, rev: u64, tol: f64) {
        let bucket = tol.log2().floor() as i32;
        if self.key == Some((rev, bucket)) {
            return;
        }
        let tol = 2f64.powi(bucket);
        let sc = scene(state);
        self.pieces = sc.pieces.iter().map(|(c, depth)| (tessellate(&[c.flatten(tol)]), *depth)).collect();
        let index = |id| state.items.iter().position(|i| i.id == id).unwrap_or_default();
        self.lines = sc.lines.iter().map(|(c, op, item)| (c.flatten(tol), *op, index(item.id))).collect();
        self.engraved = state.items.iter().enumerate().filter(|(_, i)| sc.engraved.iter().any(|e| e.id == i.id)).map(|(k, _)| k).collect();
        self.key = Some((rev, bucket));
    }
}

impl App {
    pub(super) fn toggle_preview(&mut self) {
        if self.preview.take().is_none() {
            self.cancel();
            self.three_d = None;
            self.preview = Some(Preview::default());
        }
    }

    /// The canvas in preview mode; pan and zoom still work, a click goes back to editing.
    pub(super) fn preview_canvas(&mut self, ui: &egui::Ui, rect: Rect, response: &egui::Response) {
        if response.clicked_by(PointerButton::Primary) {
            self.preview = None;
            return;
        }
        let (state, rev) = {
            let d = self.doc.lock();
            (d.s.clone(), d.rev)
        };
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, crate::gui::theme::get().canvas);
        let lib = crate::library::get();
        let p = palette(&state, &lib);
        let tol = super::canvas::curve_tol(self.view.zoom, ui.ctx().pixels_per_point());
        let mut preview = self.preview.take().unwrap_or_default();
        preview.update(&state, rev, tol);
        self.paint_preview(ui.ctx(), &painter, &state, &mut preview, &p, &lib, tol);
        self.preview = Some(preview);
        banner(&painter, rect);
    }

    fn paint_preview(&mut self, ctx: &egui::Context, painter: &egui::Painter, s: &crate::model::State, preview: &mut Preview, p: &Palette, lib: &crate::library::Library, tol: f64) {
        let sheet = Rect::from_min_max(self.w2s([0.0, 0.0]), self.w2s([s.width, s.height]));
        painter.rect_filled(sheet.translate(vec2(3.0, 3.0)), 2.0, Color32::from_black_alpha(60));
        let (origin, zoom) = (self.canvas_rect.min + self.view.offset, self.view.zoom);
        // The material's texture: the sheet, the pieces and the engraving show it.
        let texture = s.material.as_deref().and_then(|m| lib.material(m)).and_then(|m| m.texture.clone());
        let tex = texture.as_ref().and_then(|t| Some((preview.texture(ctx, t)?, t.size)));
        match tex {
            Some(t) => {
                let quad: Mesh = (vec![[0.0, 0.0], [s.width as f32, 0.0], [s.width as f32, s.height as f32], [0.0, s.height as f32]], vec![0, 1, 2, 0, 2, 3]);
                fill_textured(painter, &quad, t, Color32::WHITE, origin, zoom);
            }
            None => _ = painter.rect_filled(sheet, 0.0, rgb(p.sheet)),
        }
        let to_screen = move |q: &crate::model::Point| origin + vec2(q[0] as f32, q[1] as f32) * zoom;
        // Every piece cut free lies on what it was cut from, with a shadow: no holes. Pieces cut
        // from pieces take turns in shade, as xTool lifts them.
        for (mesh, depth) in &preview.pieces {
            let Some(mesh) = mesh else { continue };
            fill(painter, mesh, Color32::from_black_alpha(90), origin + vec2(2.0, 2.0), zoom);
            match tex {
                Some(t) => {
                    fill_textured(painter, mesh, t, Color32::WHITE, origin, zoom);
                    fill(painter, mesh, Color32::from_white_alpha((lift(*depth) * 255.0) as u8), origin, zoom);
                }
                None => fill(painter, mesh, rgb(p.level(*depth)), origin, zoom),
            }
        }
        for item in preview.engraved.iter().filter_map(|k| s.items.get(*k)) {
            if let Shape::Image { image, x, y, w, h, rotation } = &item.shape {
                let Some(img) = s.images.get(image) else { continue };
                let tex = self.texture(ctx, *image, img);
                let r = Rect::from_min_max(self.w2s([*x, *y]), self.w2s([x + w, y + h]));
                let mut mesh = egui::Mesh::with_texture(tex);
                // Burned like an engraved area of the same layer: its burn colour, as opaque as the pixel is dark.
                mesh.add_rect_with_uv(r, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), rgb(mark(s, lib, p, item, p.burn)));
                mesh.rotate(egui::emath::Rot2::from_angle(rotation.to_radians() as f32), r.center());
                painter.add(mesh);
            } else {
                let burnt = mark(s, lib, p, item, p.burn);
                let burn = rgb(burnt);
                let g = self.geometry.get(item, true, tol);
                if let Some(mesh) = &g.fill {
                    match tex {
                        // The texture, darkened as the burn darkens the plain sheet.
                        Some(t) => fill_textured(painter, mesh, t, ratio(burnt, p.sheet), origin, zoom),
                        None => fill(painter, mesh, burn, origin, zoom),
                    }
                }
                // Meshes have hard, stair-stepped edges; a hairline along the outline antialiases them.
                let edge = Stroke::new(1.0 / ctx.pixels_per_point(), burn);
                for line in &g.outline {
                    painter.add(egui::Shape::line(line.iter().map(to_screen).collect(), edge));
                }
            }
        }
        for (line, op, k) in &preview.lines {
            let color = match s.items.get(*k) {
                _ if *op == Op::Cut => p.cut,
                Some(item) => mark(s, lib, p, item, p.score),
                None => p.score,
            };
            painter.add(egui::Shape::line(line.iter().map(to_screen).collect(), Stroke::new(1.0, rgb(color))));
        }
    }
}

/// A triangle mesh in mm, filled with the texture `(id, size in mm)` times `tint`, the texture
/// lying on the sheet (mm 0,0 at `origin` on screen).
fn fill_textured(painter: &egui::Painter, (verts, indices): &Mesh, (id, size): (egui::TextureId, [f64; 2]), tint: Color32, origin: Pos2, zoom: f32) {
    let (sw, sh) = (size[0] as f32, size[1] as f32);
    let vertices = verts.iter().map(|v| egui::epaint::Vertex { pos: origin + vec2(v[0], v[1]) * zoom, uv: Pos2::new(v[0] / sw, v[1] / sh), color: tint }).collect();
    painter.add(egui::Mesh { indices: indices.clone(), vertices, texture_id: id });
}

/// A triangle mesh in mm, filled with `color`, with mm 0,0 at `origin` on screen.
fn fill(painter: &egui::Painter, (verts, indices): &Mesh, color: Color32, origin: Pos2, zoom: f32) {
    let vertices = verts.iter().map(|v| egui::epaint::Vertex { pos: origin + vec2(v[0], v[1]) * zoom, uv: egui::epaint::WHITE_UV, color }).collect();
    painter.add(egui::Mesh { indices: indices.clone(), vertices, texture_id: egui::TextureId::default() });
}

fn banner(painter: &egui::Painter, rect: Rect) {
    let pos = rect.center_top() + vec2(0.0, 12.0);
    let galley = painter.layout_no_wrap(format!("Preview — press {} or click to edit", super::shortcuts::preview_key()), FontId::proportional(14.0), Color32::WHITE);
    let r = Align2::CENTER_TOP.anchor_size(pos, galley.size());
    painter.rect_filled(r.expand2(vec2(10.0, 5.0)), 6.0, Color32::from_rgba_unmultiplied(0, 90, 140, 230));
    painter.galley(r.min, galley, Color32::WHITE);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gui::canvas::curve_tol;
    use crate::model::{Contour, Document};

    #[test]
    fn zooming_in_gives_finer_curves() {
        let mut d = Document::new(100.0, 100.0);
        d.add("disc", Op::Cut, Shape::path(Contour::circle(50.0, 50.0, 40.0)));
        let verts = |zoom: f32, ppp: f32| {
            let mut p = Preview::default();
            p.update(&d.s, 1, curve_tol(zoom, ppp));
            (p.pieces[0].0.as_ref().unwrap().0.len(), p.lines[0].0.len())
        };
        let (far, near) = (verts(2.0, 1.0), verts(50.0, 1.0));
        assert!(near.0 > far.0 && near.1 > far.1, "{far:?} vs {near:?}");
        assert!(verts(50.0, 2.0).1 > near.1, "a HiDPI screen gets finer curves too");
    }
}
