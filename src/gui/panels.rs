//! The panels around the canvas: menu bar, properties (right) and status bar (the ribbon is in ribbon/).

use super::App;
use super::snap::Aid;
use super::labels::{OPEN_SCORED, op_help, op_label};
use super::layers::layer_combo;
use crate::model::turn;
use crate::model::{BBox, Op, Shape, State, TabPlace, Tabs, Transform};
use eframe::egui::{self, RichText};

impl App {
    pub(super) fn menu(&mut self, ui: &mut egui::Ui) {
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button("File", |ui| {
                if ui.button("New  (Ctrl+N)").clicked() {
                    self.new_tab();
                }
                if ui.button("Open…  (Ctrl+O)").clicked() {
                    self.open_dialog(ui.ctx());
                }
                let recent = self.ws.recent();
                ui.add_enabled_ui(!recent.is_empty(), |ui| {
                    ui.menu_button("Open recent", |ui| {
                        for f in recent {
                            let name = f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                            let b = ui.add_enabled(f.is_file(), egui::Button::new(name)).on_hover_text(f.display().to_string());
                            if b.clicked() {
                                self.open_path(&f);
                            }
                        }
                    });
                });
                if ui.button("Close  (Ctrl+W)").clicked() {
                    self.close_tab(self.doc_id);
                }
                if ui.button("Save  (Ctrl+S)").clicked() {
                    self.save(ui.ctx(), false);
                }
                if ui.button("Save as…").clicked() {
                    self.save(ui.ctx(), true);
                }
                ui.separator();
                ui.menu_button("Import", |ui| {
                    if ui.button("Image…").clicked() {
                        self.import_image_dialog(ui.ctx());
                    }
                    if ui.button("SVG…").clicked() {
                        self.import_svg_dialog(ui.ctx());
                    }
                    if ui.button("DXF…").clicked() {
                        self.import_dxf_dialog(ui.ctx());
                    }
                    if ui.button("xTool Studio project (.xs)…").on_hover_text("Open the drawing, layers and settings of an xTool Studio project in a new tab").clicked() {
                        self.dialog.pick(ui.ctx(), super::Want::ImportXs, rfd::FileDialog::new().add_filter("xTool Studio project", &["xs"]));
                    }
                });
                ui.menu_button("Export", |ui| {
                    if ui.button("SVG for the laser…").clicked() {
                        self.export_svg(ui.ctx());
                    }
                    if ui.button("PNG…").clicked() {
                        self.export_png(ui.ctx());
                    }
                    if ui.button("DXF…").clicked() {
                        self.export_dxf(ui.ctx());
                    }
                    if ui.button("xTool Studio (.xs)…").clicked() {
                        self.export_xs(ui.ctx());
                    }
                });
                ui.separator();
                if ui.button("Quit").clicked() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
            ui.menu_button("Edit", |ui| {
                if ui.button("Undo  (Ctrl+Z)").clicked() {
                    self.doc.lock().undo();
                }
                if ui.button("Redo  (Ctrl+Y)").clicked() {
                    self.doc.lock().redo();
                }
                ui.separator();
                if ui.button("Cut  (Ctrl+X)").clicked() {
                    self.cut_selection(ui.ctx());
                }
                if ui.button("Copy  (Ctrl+C)").clicked() {
                    self.copy_selection(ui.ctx());
                }
                if ui.button("Paste  (Ctrl+V)").clicked() {
                    self.request_paste(ui.ctx(), None, false);
                }
                if ui.button("Paste in place  (Ctrl+Shift+V)").clicked() {
                    self.request_paste(ui.ctx(), None, true);
                }
                ui.separator();
                if ui.button("Duplicate  (Ctrl+D)").clicked() {
                    self.duplicate_selection();
                }
                if ui.button("Combine  (Ctrl+G)").clicked() {
                    self.combine_selection();
                }
                if ui.button("Break apart  (Ctrl+Shift+G)").clicked() {
                    self.break_apart_selection();
                }
                if ui.button("Delete  (Del)").clicked() {
                    self.delete_selection();
                }
                if ui.button("Select all  (Ctrl+A)").clicked() {
                    self.select_all();
                }
                ui.separator();
                if ui.button("Settings…  (Ctrl+,)").clicked() {
                    self.settings = Some(Default::default());
                }
            });
            ui.menu_button("AI agents", |ui| {
                if ui.button("Connect AI agents…").clicked() {
                    self.open_agents();
                }
            });
            ui.menu_button("Help", |ui| {
                if ui.button("Keyboard shortcuts").clicked() {
                    self.show_shortcuts = true;
                }
            });
        });
    }

    pub(super) fn properties(&mut self, ui: &mut egui::Ui) {
        let doc = self.doc.clone();
        let mut d = doc.lock();
        let before = d.s.clone();
        let sel = d.selection.clone();
        let mut changed = false;
        let mut action = None;
        let mut param_change = None;
        let param_edit = &mut self.param_edit;
        let hot = &mut self.hot_constraint;
        *hot = None;

        egui::ScrollArea::vertical().show(ui, |ui| {
            match sel.as_slice() {
                [] => {
                    ui.heading("Nothing selected");
                    ui.label("Pick a tool in the ribbon at the top and draw, or click a shape to change it.");
                }
                [id] => {
                    let metrics = d.item(*id).map(|i| i.shape.metrics());
                    let state = d.s.clone();
                    let item = d.item_mut(*id).unwrap();
                    ui.heading(if item.name.is_empty() { "Shape" } else { &item.name });
                    egui::Grid::new("item").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
                        ui.label("Name");
                        changed |= ui.text_edit_singleline(&mut item.name).changed();
                        ui.end_row();
                        ui.label("Layer");
                        if let Some(l) = layer_combo(ui, "item-layer", &state, Some(item.layer)) {
                            item.layer = l;
                            changed = true;
                        }
                        ui.end_row();
                        let op = state.layer(item.layer).map_or(Op::Cut, |l| l.op);
                        ui.label("");
                        let what = if op == Op::Engrave && !item.shape.has_area() { OPEN_SCORED.to_string() } else { format!("Laser: {}", op_label(op)) };
                        ui.label(RichText::new(what).weak().small()).on_hover_text(op_help(op));
                        ui.end_row();
                    });
                    ui.separator();
                    changed |= shape_editor(ui, &mut item.shape);
                    let item = d.item_mut(*id).unwrap();
                    if matches!(item.shape, Shape::Path { .. }) {
                        ui.separator();
                        changed |= tabs_editor(ui, &mut item.tabs);
                    }
                    ui.separator();
                    ui.label("Note");
                    changed |= ui.add(egui::TextEdit::multiline(&mut item.note).desired_rows(2).desired_width(f32::INFINITY)).changed();
                    if let Some(m) = metrics {
                        ui.separator();
                        metrics_ui(ui, m.bbox, m.length, m.area);
                    }
                }
                many => {
                    ui.heading(format!("{} {}", many.len(), "shapes selected"));
                    let layers: Vec<u64> = d.s.items.iter().filter(|i| sel.contains(&i.id)).map(|i| i.layer).collect();
                    let shared = layers.first().copied().filter(|l| layers.iter().all(|m| m == l));
                    ui.horizontal(|ui| {
                        ui.label("Move to layer");
                        let state = d.s.clone();
                        if let Some(l) = layer_combo(ui, "sel-layer", &state, shared) {
                            d.s.items.iter_mut().filter(|i| sel.contains(&i.id)).for_each(|i| i.layer = l);
                            changed = true;
                        }
                    });
                    let len: f64 = d.s.items.iter().filter(|i| sel.contains(&i.id)).map(|i| i.shape.metrics().length).sum();
                    if let Some(b) = d.bbox(&sel) {
                        ui.separator();
                        metrics_ui(ui, b, len, None);
                    }
                }
            }
            if !sel.is_empty() && d.s.constraints.iter().any(|c| c.refs.iter().any(|r| sel.contains(&r.item()))) {
                ui.separator();
                let state = d.s.clone();
                param_change = super::constraint_list::constraint_rows(ui, param_edit, &state, &sel, hot);
            }
            if !sel.is_empty() {
                ui.separator();
                // The angle the selection shares; typing turns it about its box centre.
                if let Some(a) = turn::shared_rotation(d.s.items.iter().filter(|i| sel.contains(&i.id))) {
                    ui.horizontal(|ui| {
                        ui.label("Angle");
                        let mut x = a;
                        let r = ui.add(egui::DragValue::new(&mut x).speed(0.5).max_decimals(2).suffix("°"));
                        if r.on_hover_text("Turns the selection about the centre of its box (clockwise is positive).").changed() {
                            changed |= d.set_rotation(&sel, x).is_ok();
                        }
                    });
                }
                ui.horizontal_wrapped(|ui| {
                    // Lucide icons (see lucide.rs): rotate-cw, flip-horizontal-2, flip-vertical-2, copy, combine, ungroup, trash-2.
                    let buttons: [(&str, Action); 7] = [
                        ("\u{e14d} Rotate 90°", Action::Transform(Transform { rotate: 90.0, ..Default::default() })),
                        ("\u{e362} Mirror", Action::Transform(Transform { mirror_x: true, ..Default::default() })),
                        ("\u{e364} Flip", Action::Transform(Transform { mirror_y: true, ..Default::default() })),
                        ("\u{e0a2} Duplicate", Action::Duplicate),
                        ("\u{e451} Combine", Action::Combine),
                        ("\u{e46c} Break apart", Action::BreakApart),
                        ("\u{e18e} Delete", Action::Delete),
                    ];
                    for (label, a) in buttons {
                        if ui.button(label).clicked() {
                            action = Some(a);
                        }
                    }
                });
            }

            ui.add_space(12.0);
            ui.heading("Material");
            ui.horizontal(|ui| {
                ui.label("Width");
                changed |= ui.add(egui::DragValue::new(&mut d.s.width).range(1.0..=5000.0).suffix(" mm")).changed();
                ui.label("Height");
                changed |= ui.add(egui::DragValue::new(&mut d.s.height).range(1.0..=5000.0).suffix(" mm")).changed();
            });
            let totals = laser_totals(&d.s);
            if !totals.is_empty() {
                ui.label(RichText::new(totals).small());
            }
            ui.add_space(8.0);
            ui.label("Notes");
            changed |= ui.add(egui::TextEdit::multiline(&mut d.s.notes).desired_rows(5).desired_width(f32::INFINITY)).changed();
        });

        // One undo step per edit: the first change after the panel was idle saves the state from before it.
        let busy = ui.ctx().memory(|m| m.focused().is_some()) || ui.input(|i| i.pointer.any_down());
        if changed {
            if !self.panel_editing {
                d.push_undo(before);
            }
            d.touch();
            self.panel_editing = true;
        } else if !busy {
            self.panel_editing = false;
        }
        drop(d);

        if let Some(c) = param_change {
            self.apply_param_change(c);
        }
        match action {
            Some(Action::Transform(t)) => self.transform_selection(t),
            Some(Action::Duplicate) => self.duplicate_selection(),
            Some(Action::Combine) => self.combine_selection(),
            Some(Action::BreakApart) => self.break_apart_selection(),
            Some(Action::Delete) => self.delete_selection(),
            None => {}
        }
    }

    pub(super) fn status_bar(&mut self, ui: &mut egui::Ui, pointer: Option<[f64; 2]>) {
        // Right side first (fixed width), then the hint in whatever space is left, cut off if too long.
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            // MCP: a live status dot, then quiet text (right to left: the text goes in first).
            let (connected, label, tip) = match &self.mcp {
                Ok(port) => (true, format!("MCP {port}"), "AI agents can connect.".to_string()),
                Err(e) => (false, "MCP off".to_string(), format!("AI agents cannot connect (is Scriber already running?): {e}")),
            };
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.label(RichText::new(label).monospace().weak());
                let (dot, _) = ui.allocate_exact_size(egui::vec2(6.0, 6.0), egui::Sense::hover());
                let t = crate::gui::theme::get();
                ui.painter().circle_filled(dot.center(), 3.0, if connected { t.ok } else { t.error });
            })
            .response
            .on_hover_text(tip);
            ui.add_space(4.0);
            ui.spacing_mut().item_spacing.x = 4.0;
            for a in Aid::ALL.into_iter().rev() {
                // POLAR's angle step: the arrow next to it (or a right-click on it).
                if a == Aid::Polar {
                    ui.menu_button("▾", |ui| self.polar_menu(ui)).response.on_hover_text("Polar angle step");
                }
                let r = keycap(ui, self.aid_on(a), a.label()).on_hover_text(a.help());
                if r.clicked() {
                    self.toggle(a);
                }
                if a == Aid::Polar {
                    r.context_menu(|ui| self.polar_menu(ui));
                }
            }
            ui.spacing_mut().item_spacing.x = 8.0;
            // 96 DPI screen: 3.78 points per mm is 100 %. Fixed-width mono, so the numbers don't jump.
            let real = super::zoom::real_size_zoom(self.screen_px_per_mm, self.ppp);
            let one_to_one = if (self.view.zoom / real - 1.0).abs() < 0.005 { " (1:1)" } else { "" };
            let zoom = format!("{:>4.0} %{one_to_one:<6}", self.view.zoom / super::zoom::POINTS_PER_MM * 100.0);
            if ui.add(egui::Label::new(RichText::new(zoom).monospace().weak()).sense(egui::Sense::click())).on_hover_text("Click for 1:1: the drawing at its real size (Ctrl+1)").clicked() {
                self.zoom_real_size();
            }
            if let Some(p) = pointer {
                ui.label(RichText::new(format!("{:>8.2}, {:>8.2}", p[0], p[1])).monospace().weak());
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                let text = match () {
                    _ if !self.message.is_empty() => self.message.clone(),
                    _ if self.three_d.is_some() => "3D view: click a part to change it in the panel on the right. 3D view again goes back to the drawing.".into(),
                    _ => self.tool.hint(self.draft.len()).to_string(),
                };
                ui.add(egui::Label::new(RichText::new(&text).weak()).truncate()).on_hover_text(text);
            });
        });
    }
}

/// A drafting aid's toggle as a small mono keycap: on, plain text on a faint fill with a firmer
/// edge; off, weak text and the plain border.
fn keycap(ui: &mut egui::Ui, on: bool, label: &str) -> egui::Response {
    let galley = ui.painter().layout_no_wrap(label.to_string(), egui::FontId::monospace(11.0), egui::Color32::PLACEHOLDER);
    let pad = egui::vec2(6.0, 2.0);
    let (rect, response) = ui.allocate_exact_size(galley.size() + pad * 2.0, egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), on, label));
    let v = ui.visuals();
    let border = v.widgets.noninteractive.bg_stroke.color;
    let (fill, edge, fg) = if on {
        (v.faint_bg_color, crate::gui::theme::palette::mix(border, v.text_color(), 0.35), v.text_color())
    } else {
        (egui::Color32::TRANSPARENT, border, v.weak_text_color())
    };
    let fill = if response.hovered() { v.widgets.hovered.weak_bg_fill } else { fill };
    ui.painter().rect(rect, 4, fill, egui::Stroke::new(1.0, edge), egui::StrokeKind::Inside);
    ui.painter().galley(rect.min + pad, galley, fg);
    response
}

/// Buttons under the properties that act on the selection (run after the panel lets go of the document).
enum Action {
    Transform(Transform),
    Duplicate,
    Combine,
    BreakApart,
    Delete,
}

fn metrics_ui(ui: &mut egui::Ui, b: BBox, length: f64, area: Option<f64>) {
    egui::Grid::new("metrics").num_columns(2).show(ui, |ui| {
        ui.label("Size");
        ui.label(format!("{:.2} × {:.2} mm", b[2], b[3]));
        ui.end_row();
        ui.label("Position");
        ui.label(format!("x {:.2}, y {:.2} mm", b[0], b[1]));
        ui.end_row();
        ui.label("Line length");
        ui.label(format!("{length:.2} mm"));
        ui.end_row();
        if let Some(a) = area {
            ui.label("Area");
            ui.label(format!("{:.2} cm²", a / 100.0));
            ui.end_row();
        }
    });
}

/// "Cut: 1234 mm   Score: 56 mm   Engrave: 12 cm²" for the whole document (open engrave lines count as score).
fn laser_totals(s: &State) -> String {
    let mut parts: Vec<String> = [Op::Cut, Op::Score]
        .iter()
        .filter_map(|op| {
            let len: f64 = s.shown().filter(|i| s.effective_op(i) == *op && matches!(i.shape, Shape::Path { .. } | Shape::Text { .. })).map(|i| i.shape.metrics().length).sum();
            (len > 0.0).then(|| format!("{}: {:.0} mm", op_label(*op), len))
        })
        .collect();
    let area: f64 = s.shown().filter(|i| s.engraves_area(i)).filter_map(|i| i.shape.metrics().area).sum();
    if area > 0.0 {
        parts.push(format!("{}: {:.1} cm²", op_label(Op::Engrave), area / 100.0));
    }
    parts.join("   ")
}

fn field_label(key: &str) -> String {
    let label = match key {
        "w" => "Width",
        "h" => "Height",
        "size" => "Size",
        "text" => "Text",
        "rotation" => "Rotation",
        "offset" => "Distance",
        "font" => "Font",
        "bold" => "Bold",
        "italic" => "Italic",
        _ => return key.to_string(),
    };
    label.to_string()
}

/// Edit any shape's numbers and text through its JSON form, so every shape kind gets a form for free.
/// Tabs: on or off, how they are spread and how long each is.
fn tabs_editor(ui: &mut egui::Ui, tabs: &mut Option<Tabs>) -> bool {
    let mut on = tabs.is_some();
    let mut changed = ui
        .checkbox(&mut on, "Tabs")
        .on_hover_text("Leave short pieces of the line uncut, so the part stays in the sheet until you break it out.")
        .changed();
    if changed {
        *tabs = on.then_some(Tabs { size: 0.2, place: TabPlace::Distance { distance: 20.0 } });
    }
    let Some(t) = tabs else { return changed };
    egui::Grid::new("tabs").num_columns(2).spacing([8.0, 4.0]).show(ui, |ui| {
        ui.label("Place");
        let by_count = matches!(t.place, TabPlace::Count { .. });
        ui.horizontal(|ui| {
            if ui.selectable_label(!by_count, "Every").clicked() && by_count {
                t.place = TabPlace::Distance { distance: 20.0 };
                changed = true;
            }
            if ui.selectable_label(by_count, "Count").clicked() && !by_count {
                t.place = TabPlace::Count { count: 2 };
                changed = true;
            }
        });
        ui.end_row();
        match &mut t.place {
            TabPlace::Distance { distance } => {
                ui.label("Distance");
                changed |= ui.add(egui::DragValue::new(distance).speed(0.5).range(1.0..=10_000.0).max_decimals(2).suffix(" mm")).changed();
            }
            TabPlace::Count { count } => {
                ui.label("Per contour");
                changed |= ui.add(egui::DragValue::new(count).speed(0.1).range(1..=1000)).changed();
            }
        }
        ui.end_row();
        ui.label("Tab size");
        changed |= ui.add(egui::DragValue::new(&mut t.size).speed(0.05).range(0.05..=50.0).max_decimals(2).suffix(" mm")).changed();
        ui.end_row();
    });
    changed
}

fn shape_editor(ui: &mut egui::Ui, shape: &mut Shape) -> bool {
    let mut v = serde_json::to_value(&*shape).unwrap();
    let mut changed = false;
    let obj = v.as_object_mut().unwrap();
    if obj["kind"] == "text" {
        // Left out of the JSON while false; show them anyway.
        for key in ["bold", "italic"] {
            obj.entry(key).or_insert(false.into());
        }
    }
    egui::Grid::new("shape").num_columns(2).spacing([8.0, 4.0]).show(ui, |ui| {
        for (key, val) in obj.iter_mut().filter(|(k, _)| !matches!(k.as_str(), "kind" | "image" | "contours" | "rotation")) {
            ui.label(field_label(key));
            if key == "font" {
                let mut font = val.as_str().unwrap_or_default().to_string();
                if super::fonts::font_picker(ui, "shape-font", &mut font) {
                    *val = font.into();
                    changed = true;
                }
            } else if let Some(mut b) = val.as_bool() {
                if ui.checkbox(&mut b, "").changed() {
                    *val = b.into();
                    changed = true;
                }
            } else if let Some(n) = val.as_f64() {
                let mut x = n;
                let suffix = if key == "rotation" { "°" } else { " mm" };
                if ui.add(egui::DragValue::new(&mut x).speed(0.1).max_decimals(3).suffix(suffix)).changed() {
                    *val = x.into();
                    changed = true;
                }
            } else if let Some(s) = val.as_str() {
                let mut s = s.to_string();
                if ui.text_edit_singleline(&mut s).changed() {
                    *val = s.into();
                    changed = true;
                }
            }
            ui.end_row();
        }
    });
    if let Some(contours) = obj.get_mut("contours").and_then(|v| v.as_array_mut()) {
        for (ci, contour) in contours.iter_mut().enumerate() {
            let count = contour["vertices"].as_array().map_or(0, Vec::len);
            let title = format!("{} {} ({count} {})", "Contour", ci + 1, "points");
            egui::CollapsingHeader::new(title).id_salt(("contour", ci)).show(ui, |ui| {
                let mut closed = contour["closed"].as_bool().unwrap_or(false);
                if ui.checkbox(&mut closed, "Closed").changed() {
                    contour["closed"] = closed.into();
                    changed = true;
                }
                for (i, vert) in contour["vertices"].as_array_mut().into_iter().flatten().enumerate() {
                    ui.horizontal(|ui| {
                        ui.label(format!("{}", i + 1));
                        for k in ["x", "y", "bulge"] {
                            let mut x = vert[k].as_f64().unwrap_or(0.0);
                            let prefix = if k == "bulge" { "arc " } else if k == "x" { "x " } else { "y " };
                            let speed = if k == "bulge" { 0.01 } else { 0.1 };
                            if ui.add(egui::DragValue::new(&mut x).speed(speed).max_decimals(3).prefix(prefix)).changed() {
                                vert[k] = x.into();
                                changed = true;
                            }
                        }
                    });
                }
            });
        }
    }
    if changed && let Ok(s) = serde_json::from_value(v) {
        *shape = s;
    }
    changed
}
