//! 3D: the assembly view, where to look from, and the parts (made of shapes from the drawing).

use super::{App, Icon, button, panel};
use eframe::egui::Ui;

impl App {
    pub(super) fn three_d_tab(&mut self, ui: &mut Ui) {
        let on = self.three_d.is_some();
        panel(ui, "View", |ui| {
            if button(ui, true, false, on, Icon::Glyph(crate::gui::lucide::BOX), "3D view")
                .on_hover_text("3D view\nSee the parts put together (click again for the drawing)")
                .clicked()
            {
                self.toggle_3d();
            }
            ui.add_enabled_ui(on, |ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    if self.small(
                        ui,
                        false,
                        Icon::Glyph(crate::gui::lucide::MAXIMIZE),
                        "Fit",
                        "Show every part (or press Z)",
                    ) && let Some(v) = &mut self.three_d
                    {
                        v.fit();
                    }
                    let ortho = self.three_d.as_ref().is_some_and(|v| v.ortho());
                    if self.small(
                        ui,
                        ortho,
                        Icon::Glyph(crate::gui::lucide::SQUARE),
                        "Parallel",
                        "No perspective: parallel edges stay parallel",
                    ) && let Some(v) = &mut self.three_d
                    {
                        v.toggle_ortho();
                    }
                });
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    let shaded = self.three_d.as_ref().is_some_and(|v| v.shaded);
                    if self.small(
                        ui,
                        shaded,
                        Icon::Glyph(crate::gui::lucide::SUN),
                        "Shaded",
                        "Sunlight with shadows on a floor: how the finished piece looks",
                    ) && let Some(v) = &mut self.three_d
                    {
                        v.shaded = !v.shaded;
                    }
                    let floor = self.three_d.as_ref().is_some_and(|v| v.floor);
                    if self.small(
                        ui,
                        floor,
                        Icon::Glyph(crate::gui::lucide::GRID),
                        "Floor",
                        "Show the floor (its grid, or the floor the shadows fall on)",
                    ) && let Some(v) = &mut self.three_d
                    {
                        v.floor = !v.floor;
                    }
                    let textures = self.three_d.as_ref().is_some_and(|v| v.textures);
                    if self.small(
                        ui,
                        textures,
                        Icon::Glyph(crate::gui::lucide::LAYERS),
                        "Textures",
                        "Show the materials' textures (set in Machines & materials)",
                    ) && let Some(v) = &mut self.three_d
                    {
                        v.textures = !v.textures;
                    }
                });
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    let edges = self.three_d.as_ref().is_some_and(|v| v.edges);
                    if self.small(
                        ui,
                        edges,
                        Icon::Glyph(crate::gui::lucide::SQUARE),
                        "Edges",
                        "Draw the parts' outline edges (a selected part keeps them)",
                    ) && let Some(v) = &mut self.three_d
                    {
                        v.edges = !v.edges;
                    }
                    let white = self.three_d.as_ref().is_some_and(|v| v.white);
                    if self.small(
                        ui,
                        white,
                        Icon::Glyph(crate::gui::lucide::RECTANGLE_HORIZONTAL),
                        "White",
                        "A white background behind the parts, also in the pictures and GIFs saved from the view",
                    ) && let Some(v) = &mut self.three_d
                    {
                        v.white = !v.white;
                    }
                });
            });
        });
        panel(ui, "Look from", |ui| {
            ui.add_enabled_ui(on, |ui| {
                for column in [["iso", "front", "top"], ["right", "left", "back"]] {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        for name in column {
                            let label = format!("{}{}", name[..1].to_uppercase(), &name[1..]);
                            if self.small(
                                ui,
                                false,
                                Icon::Glyph(crate::gui::lucide::BOX),
                                &label,
                                &format!("Look at the assembly from the {name}"),
                            ) && let Some(v) = &mut self.three_d
                            {
                                v.look_from(name);
                            }
                        }
                    });
                }
            });
        });
        panel(ui, "Parts", |ui| {
            let has_selection = !self.doc.lock().selection.is_empty();
            let add = ui
                .add_enabled_ui(has_selection, |ui| {
                    button(ui, true, false, false, Icon::Glyph(crate::gui::lucide::PACKAGE_PLUS), "Add part")
                })
                .inner;
            if add.on_hover_text("Add part\nMake a part of the shapes selected in 2D: its cut outline (with holes) as thick as the material, engraving on top").on_disabled_hover_text("Add part\nSelect the shapes of a part in 2D first").clicked() {
                self.add_part();
            }
            let picked = !self.chosen_parts().is_empty();
            ui.add_enabled_ui(on && picked, |ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    if self.small(
                        ui,
                        false,
                        Icon::Glyph(crate::gui::lucide::COPY),
                        "Duplicate",
                        "Copy the selected parts (Ctrl+D)",
                    ) {
                        self.duplicate_parts();
                    }
                    if self.small(
                        ui,
                        false,
                        Icon::Glyph(crate::gui::lucide::TRASH),
                        "Delete",
                        "Remove the selected parts (Del); their shapes stay in the drawing",
                    ) {
                        self.delete_parts();
                    }
                    if self.small(
                        ui,
                        false,
                        Icon::Glyph(crate::gui::lucide::PENCIL),
                        "Edit in 2D",
                        "Go to the drawing with the part's shapes selected",
                    ) && let Some(id) = self.chosen_parts().first().copied()
                    {
                        self.edit_part_in_2d(id);
                    }
                });
            });
        });
        panel(ui, "Constrain", |ui| {
            use crate::model::assembly::MateKind;
            let mating = self
                .three_d
                .as_ref()
                .and_then(|v| v.mating.as_ref().map(|m| m.kind));
            ui.add_enabled_ui(on, |ui| {
                for column in [[(MateKind::Mate, crate::gui::lucide::ARROW_RIGHT_LEFT, "The faces touch, facing each other"), (MateKind::Flush, crate::gui::lucide::ALIGN_START, "The faces lie in one plane, facing the same way")], [(MateKind::Angle, crate::gui::lucide::TRIANGLE_RIGHT, "The faces stand at an angle (set it in the panel)"), (MateKind::Insert, crate::gui::lucide::CIRCLE_DOT, "Two circles share an axis and meet: a peg in a hole")]] {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        for (kind, glyph, tip) in column {
                            let label = crate::gui::view3d::kind_label(kind);
                            if self.small(ui, mating == Some(kind), Icon::Glyph(glyph), label, &format!("{tip}. Click the face that stays, then the face of the part to move.")) {
                                self.start_mate(kind);
                            }
                        }
                    });
                }
            });
        });
        panel(ui, "Inspect", |ui| {
            ui.add_enabled_ui(on, |ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    let v = self.three_d.as_ref();
                    let (labels, clashes, exploded) = (
                        v.is_some_and(|v| v.labels),
                        v.is_some_and(|v| v.clashes),
                        v.is_some_and(|v| v.explode > 0.0),
                    );
                    if self.small(
                        ui,
                        labels,
                        Icon::Glyph(crate::gui::lucide::HASH),
                        "Labels",
                        "Write each part's id and name on it",
                    ) && let Some(v) = &mut self.three_d
                    {
                        v.labels = !v.labels;
                    }
                    if self.small(
                        ui,
                        clashes,
                        Icon::Glyph(crate::gui::lucide::TRIANGLE_ALERT),
                        "Interference",
                        "Show parts that cut into each other in red, and list them in the panel",
                    ) && let Some(v) = &mut self.three_d
                    {
                        v.clashes = !v.clashes;
                    }
                    if self.small(
                        ui,
                        exploded,
                        Icon::Glyph(crate::gui::lucide::EXPAND),
                        "Explode",
                        "Move the parts apart to see how they go together (amount in the panel)",
                    ) && let Some(v) = &mut self.three_d
                    {
                        let now = ui.input(|i| i.time);
                        let to = if v.explode > 0.0 { 0.0 } else { 0.6 };
                        v.explode_to(to, now);
                    }
                });
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    if self.small(ui, false, Icon::Glyph(crate::gui::lucide::CUBOID), "Export STL", "Save the assembly as an STL file (mm) for 3D printing or another CAD program") {
                        self.export_stl(ui.ctx());
                    }
                    if self.small(ui, self.png.open, Icon::Glyph(crate::gui::lucide::FILE_IMAGE), "Export PNG", "Save a picture of the view as you see it, at a size you choose: shaded, see-through parts, exploded and all. The view shows the frame it takes.") {
                        self.png.open = !self.png.open;
                    }
                    if self.small(ui, self.gif.open, Icon::Glyph(crate::gui::lucide::ROTATE_3D), "Export GIF", "Save the view turning round as an animated GIF: size, frame rate, length and turn in the window") {
                        self.gif.open = !self.gif.open;
                    }
                });
            });
        });
        panel(ui, "Turn and place", |ui| {
            let picked = on && !self.chosen_parts().is_empty();
            ui.add_enabled_ui(picked, |ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    for (axis, name) in ["X", "Y", "Z"].iter().enumerate() {
                        if self.small(ui, false, Icon::Glyph(crate::gui::lucide::ROTATE_3D), &format!("Turn {name}"), &format!("Turn the selected parts 90° about the {name} axis, each around its middle")) {
                            self.turn_parts(axis, 90.0);
                        }
                    }
                });
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    if self.small(ui, false, Icon::Glyph(crate::gui::lucide::RECTANGLE_HORIZONTAL), "Lay flat", "Lay the selected parts flat on the floor") {
                        self.lay_flat_parts();
                    }
                    if self.small(ui, false, Icon::Glyph(crate::gui::lucide::ARROW_DOWN_TO_LINE), "On floor", "Lower or raise the selected parts onto the floor") {
                        self.drop_parts();
                    }
                });
            });
        });
    }
}
