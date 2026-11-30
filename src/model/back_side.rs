//! The back side's laser job, for double-sided parts. The sheet the parts are cut from is the jig:
//! after the front, the parts go back in their holes turned over (one by one, or the whole sheet),
//! and the back-side layers are engraved. This makes that job as a document of its own.

use super::layer::Back;
use super::{Document, Item, Layer, Op, Shape, State, Transform};

impl State {
    /// The back's job: the back-side layers' items on layers that laser the top (the side that faces
    /// the laser now), and the front's cut lines as No output guides to line the jig up with,
    /// mirrored about the sheet's middle when the whole sheet is turned over. Without front
    /// engraving, scores, parts or constraints. Err when there are no back-side layers, or some
    /// turn the parts and some the sheet (the back is one job, turned over one way).
    pub fn back_side(&self) -> Result<State, String> {
        let backs: Vec<&Layer> = self.layers.iter().filter(|l| l.back != Back::Front && Back::allowed(l.op)).collect();
        let Some(how) = backs.first().map(|l| l.back) else {
            return Err("there is no back-side layer: set a layer's back side (part or sheet) first".into());
        };
        if backs.iter().any(|l| l.back != how) {
            return Err("the back-side layers mix parts turned and sheet turned; the back is one job, turned over one way: set them all the same".into());
        }
        let mut out = State {
            width: self.width,
            height: self.height,
            items: Vec::new(),
            layers: Vec::new(),
            next_id: self.next_id,
            machine: self.machine.clone(),
            laser: self.laser.clone(),
            material: self.material.clone(),
            ..State::default()
        };
        // Its own layers stay as they are (their settings are the back's), now on the top.
        for l in backs {
            out.layers.push(Layer { back: Back::Front, visible: true, locked: false, ..l.clone() });
        }
        let guide = out.next_id;
        out.next_id += 1;
        out.layers.push(Layer::new(guide, "Front cuts (guide)", Op::NoOutput));
        let mut guides = Vec::new();
        for i in &self.items {
            if self.on_back(i) != Back::Front {
                if let Shape::Image { image, .. } = i.shape
                    && let Some(img) = self.images.get(&image)
                {
                    out.images.insert(image, img.clone());
                }
                out.items.push(i.clone());
            } else if self.visible(i) && self.effective_op(i) == Op::Cut && !matches!(i.shape, Shape::Guide(_) | Shape::Dimension { .. }) {
                guides.push(i.id);
                out.items.push(Item { layer: guide, tabs: None, ..i.clone() });
            }
        }
        if how == Back::Sheet {
            let mut d = Document { s: out, ..Document::default() };
            let flip = Transform { mirror_x: true, pivot: Some([self.width / 2.0, self.height / 2.0]), ..Default::default() };
            d.transform(&guides, &flip);
            out = d.s;
        }
        Ok(out)
    }
}

impl Document {
    /// The back's job (see `State::back_side`) as a new, unsaved document. Its file is meant to sit
    /// next to this one, named "<name>-back.scrbr".
    pub fn back_side_document(&self) -> Result<Document, String> {
        let s = self.s.back_side()?;
        let path = self.path.as_ref().map(|p| {
            let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            p.with_file_name(format!("{stem}-back.scrbr"))
        });
        Ok(Document { s, path, dirty: true, ..Document::default() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Contour, Op};

    #[test]
    fn the_back_job_keeps_the_back_and_guides_the_cuts() {
        let mut d = Document::new(200.0, 100.0);
        let plate = d.add("plate", Op::Cut, Shape::path(Contour::rect(10.0, 10.0, 40.0, 30.0, 0.0)));
        d.item_mut(plate).unwrap().tabs = Some(crate::model::Tabs { size: 0.2, place: crate::model::TabPlace::Count { count: 2 } });
        d.add("front", Op::Engrave, Shape::path(Contour::rect(15.0, 15.0, 5.0, 5.0, 0.0)));
        assert!(d.s.back_side().unwrap_err().contains("no back-side layer"));

        let back = d.add_layer("Back", Op::Engrave);
        d.s.layer_mut(back).unwrap().back = Back::Sheet;
        d.s.layer_mut(back).unwrap().visible = false;
        let mark = d.add_to(back, "mark", Shape::path(Contour::rect(160.0, 15.0, 5.0, 5.0, 0.0)));
        let s = d.s.back_side().unwrap();
        // The back layer, now on the top and shown, and the guide layer.
        assert_eq!(s.layers.len(), 2);
        assert_eq!((s.layers[0].back, s.layers[0].visible, s.layers[0].op), (Back::Front, true, Op::Engrave));
        assert_eq!(s.layers[1].op, Op::NoOutput);
        // The mark as drawn; the plate's cut line a guide without tabs, where the turned sheet has it.
        assert_eq!(s.items.len(), 2);
        assert_eq!(s.items.iter().find(|i| i.id == mark).unwrap().shape, d.item(mark).unwrap().shape);
        let guide = s.items.iter().find(|i| i.id == plate).unwrap();
        assert_eq!((guide.layer, guide.tabs), (s.layers[1].id, None));
        let [x, y, w, h] = guide.shape.metrics().bbox;
        assert!((x - 150.0).abs() < 1e-9 && (y - 10.0).abs() < 1e-9 && (w - 40.0).abs() < 1e-9 && (h - 30.0).abs() < 1e-9);

        // Parts turned one by one: the guides stay where they are.
        d.s.layer_mut(back).unwrap().back = Back::Part;
        let s = d.s.back_side().unwrap();
        assert!((s.items.iter().find(|i| i.id == plate).unwrap().shape.metrics().bbox[0] - 10.0).abs() < 1e-9);

        // The front job leaves a back layer out even while it is shown (3D shows it then).
        d.s.layer_mut(back).unwrap().visible = true;
        assert!(d.s.front_job().all(|i| i.id != mark));
        assert!(crate::model::preview::scene(&d.s).engraved.iter().all(|i| i.id != mark));
        assert!(crate::model::preflight::check(&d.s, &crate::library::Library::default()).iter().all(|w| !w.items.contains(&mark)));
        assert!(!crate::export::svg(&d.s, false).contains("Back"));
        let xs = crate::export::xs(&d.s, &crate::library::Library::default(), "t", false).unwrap();
        let svg_back = crate::export::svg(&s, false);
        assert!(svg_back.contains("Back"), "the back job lasers it");
        assert!(xs.elements > 0);

        // Mixed is refused.
        let other = d.add_layer("Back 2", Op::Score);
        d.s.layer_mut(other).unwrap().back = Back::Sheet;
        assert!(d.s.back_side().unwrap_err().contains("mix"));
    }
}
