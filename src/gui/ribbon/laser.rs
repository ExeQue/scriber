//! Laser: the machine and material, export, and the machines & materials library. The layer
//! (operation) and the preview/check panels are used often, so they sit on the Home tab (built here).

use super::{App, Icon, panel};
use crate::gui::labels::{OPEN_SCORED, op_help, op_label, rgb};
use crate::gui::library_window::{Editor, pickers};
use crate::model::Op;
use eframe::egui::Ui;

impl App {
    pub(super) fn laser(&mut self, ui: &mut Ui) {
        let doc = self.doc.clone();
        if panel(ui, "Machine & material", |ui| pickers(ui, &mut doc.lock())) {
            self.library = Some(Editor::new(&doc.lock().s).on_materials());
        }
        panel(ui, "Export", |ui| {
            // Two rows a column: a third would push the panel's title below the others.
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                if self.small(ui, false, Icon::Glyph(crate::gui::lucide::FILE_CODE), "SVG for the laser", "Save the drawing as an SVG file for the laser software") {
                    self.export_svg(ui.ctx());
                }
                if self.small(ui, false, Icon::Glyph(crate::gui::lucide::DRAFTING_COMPASS), "DXF for CAD", "Save the drawing as a DXF file (mm, one DXF layer per layer) for CAD programs and laser software") {
                    self.export_dxf(ui.ctx());
                }
            });
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                if self.small(ui, false, Icon::Glyph(crate::gui::lucide::FILE_IMAGE), "PNG picture", "Save a picture of the drawing") {
                    self.export_png(ui.ctx());
                }
                if self.small(ui, false, Icon::Glyph(crate::gui::lucide::ZAP), "xTool Studio (.xs)", "Save an xTool Studio project with each layer's processing type, power, speed and passes") {
                    self.export_xs(ui.ctx());
                }
            });
            let has_back = doc.lock().s.layers.iter().any(|l| l.back != crate::model::layer::Back::Front && crate::model::layer::Back::allowed(l.op));
            ui.vertical(|ui| {
                ui.add_enabled_ui(has_back, |ui| {
                    if self.small(ui, false, Icon::Glyph(crate::gui::lucide::REFRESH_CW), "Back side job", "Open the back side's laser job for double-sided parts in a new tab: the back-side layers on top, and the front's cut lines as guides to line the jig up with (mirrored when the whole sheet is turned over). Needs a layer set to Back in the Layers panel.") {
                        self.back_side_job();
                    }
                });
            });
        });
        panel(ui, "Library", |ui| {
            if self.small(ui, false, Icon::Glyph(crate::gui::lucide::LIBRARY), "Machines & materials…", "Your laser cutters and the power and speed to use for each material") {
                self.library = Some(Editor::new(&doc.lock().s));
            }
        });
    }

    /// Preview and the pre-flight check (Home tab).
    pub(super) fn check_panel(&mut self, ui: &mut Ui) {
        let doc = self.doc.clone();
        let d = doc.lock();
        panel(ui, "Laser", |ui| {
            ui.vertical(|ui| self.preview_and_check_buttons(ui, &d));
        });
    }

    /// The layer of new or selected shapes, which sets what the laser does (Home tab): picks the
    /// current layer, or moves the selection to a layer.
    pub(super) fn operation_panel(&mut self, ui: &mut Ui) {
        let doc = self.doc.clone();
        let d = doc.lock();
        let sel = d.selection.clone();
        let items: Vec<(u64, bool)> = d.s.items.iter().filter(|i| sel.contains(&i.id)).map(|i| (i.layer, i.shape.has_area())).collect();
        // Show the selection's layer when they agree; otherwise the current layer for new shapes.
        let layer = match items.first() {
            None => Some(d.current_layer()),
            Some(first) => Some(first.0).filter(|l| items.iter().all(|i| i.0 == *l)),
        };
        let mut set_layer = None;
        let title = if items.is_empty() { "Layer for new shapes".to_string() } else { format!("Layer of {} selected", items.len()) };
        let open_shapes = items.iter().any(|i| !i.1);
        // A list, three to a column: swatch then name. The name stays in compact mode too, as a
        // bare swatch does not say which layer it is.
        panel(ui, &title, |ui| {
            for column in d.s.layers.chunks(3) {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    for l in column {
                        let mut tip = format!("{}\n{}: {}", l.name, op_label(l.op), op_help(l.op));
                        if l.op == Op::Engrave && open_shapes {
                            tip = format!("{tip}\n{OPEN_SCORED}");
                        }
                        if super::button(ui, false, false, layer == Some(l.id), Icon::Swatch(rgb(l.rgb())), &l.name).on_hover_text(tip).clicked() {
                            set_layer = Some(l.id);
                        }
                    }
                });
            }
        });
        drop(d);
        let Some(set_layer) = set_layer else { return };
        let mut d = doc.lock();
        if items.is_empty() {
            d.set_current_layer(set_layer);
            return;
        }
        d.checkpoint();
        d.move_to_layer(&sel, set_layer).ok();
    }
}
