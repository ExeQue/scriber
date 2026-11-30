//! The laser preview as SVG (rendered to PNG): the material, burned areas, lines and loose pieces.

use crate::model::preview::{mark, palette, scene};
use crate::model::{Op, Shape, State};
use base64::Engine;
use std::fmt::Write;

/// `<defs>` with the pattern `#texture`: the texture's picture at its size in mm, repeating, or as
/// 2 × 2 copies with every other one mirrored. None without a picture.
fn pattern(t: &crate::library::textures::Texture) -> Option<String> {
    use crate::library::textures::Tiling;
    let img = crate::library::textures::load(t)?.image.clone()?;
    // At most 2048 px a side, as in the editor's preview.
    let side = img.width().max(img.height());
    let img = if side > 2048 { image::imageops::thumbnail(&img, (img.width() * 2048 / side).max(1), (img.height() * 2048 / side).max(1)) } else { img };
    let mut png = std::io::Cursor::new(Vec::new());
    img.write_to(&mut png, image::ImageFormat::Png).ok()?;
    let href = format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(png.into_inner()));
    let [w, h] = t.size;
    let copy = |transform: &str| format!("<image href=\"{href}\" width=\"{w}\" height=\"{h}\" preserveAspectRatio=\"none\" transform=\"{transform}\"/>");
    let (pw, ph, images) = match t.tiling {
        Tiling::Repeat => (w, h, copy("")),
        Tiling::Mirror => (2.0 * w, 2.0 * h, [copy(""), copy(&format!("translate({} 0) scale(-1 1)", 2.0 * w)), copy(&format!("translate(0 {}) scale(1 -1)", 2.0 * h)), copy(&format!("translate({} {}) scale(-1 -1)", 2.0 * w, 2.0 * h))].concat()),
    };
    Some(format!("<defs><pattern id=\"texture\" patternUnits=\"userSpaceOnUse\" width=\"{pw}\" height=\"{ph}\">{images}</pattern></defs>\n"))
}

pub(super) fn hex([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// `px` is one pixel in mm: lines are a pixel wide and the pieces' shadow two pixels.
pub(super) fn svg(s: &State, px: f64) -> String {
    let (w, h) = (s.width, s.height);
    let lib = crate::library::get();
    let p = palette(s, &lib);
    let sc = scene(s);
    let mut out = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}mm\" height=\"{h}mm\" viewBox=\"0 0 {w} {h}\">\n");
    // The material's texture as a pattern on the sheet: the sheet, the pieces and the engraving show it.
    let texture = s.material.as_deref().and_then(|m| lib.material(m)).and_then(|m| m.texture.clone());
    let textured = texture.as_ref().and_then(|t| pattern(t)).map(|defs| out.push_str(&defs)).is_some();
    let sheet = if textured { "url(#texture)".to_string() } else { hex(p.sheet) };
    writeln!(out, "<rect width=\"{w}\" height=\"{h}\" fill=\"{sheet}\"/>").unwrap();
    let shadow = 2.0 * px;
    // Every piece cut free lies on what it was cut from, with a shadow: no holes.
    for (c, depth) in &sc.pieces {
        let d = super::svg::path_data(c);
        writeln!(out, "<path d=\"{d}\" fill=\"#000\" fill-opacity=\"0.35\" transform=\"translate({shadow} {shadow})\"/>").unwrap();
        if textured {
            // Lighter as the plain pieces are: white over the texture.
            let lift = if depth.is_multiple_of(2) { 0.15 } else { 0.3 };
            writeln!(out, "<path d=\"{d}\" fill=\"{sheet}\"/><path d=\"{d}\" fill=\"#fff\" fill-opacity=\"{lift}\"/>").unwrap();
        } else {
            writeln!(out, "<path d=\"{d}\" fill=\"{}\"/>", hex(p.level(*depth))).unwrap();
        }
    }
    for item in &sc.engraved {
        if let Shape::Image { image, x, y, w, h, rotation } = &item.shape {
            let Some(img) = s.images.get(image) else { continue };
            // Burned like an engraved area of the same layer: its burn colour, as opaque as the pixel is dark.
            let Some(mask) = crate::export::image::burn_mask(&img.png, mark(s, &lib, &p, item, p.burn)) else { continue };
            let mut png = std::io::Cursor::new(Vec::new());
            if mask.write_to(&mut png, image::ImageFormat::Png).is_err() {
                continue;
            }
            let b64 = base64::engine::general_purpose::STANDARD.encode(png.into_inner());
            let (cx, cy) = (x + w / 2.0, y + h / 2.0);
            writeln!(out, "<image x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" preserveAspectRatio=\"none\" transform=\"rotate({rotation} {cx} {cy})\" href=\"data:image/png;base64,{b64}\"/>").unwrap();
            continue;
        }
        let d: Vec<String> = item.shape.laser_contours().iter().map(super::svg::path_data).collect();
        let burnt = mark(s, &lib, &p, item, p.burn);
        if textured {
            // The texture, darkened as the burn darkens the plain sheet (multiplied).
            let k: [u8; 3] = std::array::from_fn(|i| (((burnt[i] as f32 + 1.0) / (p.sheet[i] as f32 + 1.0)).min(1.0) * 255.0) as u8);
            writeln!(out, "<path d=\"{0}\" fill=\"{sheet}\" fill-rule=\"evenodd\"/><path d=\"{0}\" fill=\"{1}\" fill-rule=\"evenodd\" style=\"mix-blend-mode:multiply\"/>", d.join(" "), hex(k)).unwrap();
        } else {
            writeln!(out, "<path d=\"{}\" fill=\"{}\" fill-rule=\"evenodd\"/>", d.join(" "), hex(burnt)).unwrap();
        }
    }
    for (c, op, item) in &sc.lines {
        let color = if *op == Op::Cut { p.cut } else { mark(s, &lib, &p, item, p.score) };
        writeln!(out, "<path d=\"{}\" fill=\"none\" stroke=\"{}\" stroke-width=\"{px}\"/>", super::svg::path_data(c), hex(color)).unwrap();
    }
    out.push_str("</svg>\n");
    out
}
