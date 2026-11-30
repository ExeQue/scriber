//! 3D tab > Export PNG and Export GIF: a picture of the 3D view, or a turntable of it as an
//! animated GIF, at a chosen size. While a window is open the view shows the frame the export takes
//! (the rest dimmed), so what is in the frame is what is saved. The GIF is made in the background.

use super::App;
use crate::export::render3d::{Spin, suggested_fps};
use eframe::egui;
use std::path::Path;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

/// The Export PNG window.
#[derive(Default)]
pub(super) struct PngExport {
    pub open: bool,
    /// Pixels; the view's own size (twice over) until set.
    size: Option<[usize; 2]>,
}

pub(super) struct GifExport {
    pub open: bool,
    size: [usize; 2],
    fps: f64,
    /// The frame rate follows the suggestion for the length, turn and size.
    auto_fps: bool,
    seconds: f64,
    degrees: f64,
    /// Turn clockwise seen from above instead of counter-clockwise.
    reverse: bool,
    /// Explode out and back in once per loop.
    explode: bool,
    /// Play once instead of looping.
    once: bool,
    /// The GIF being made: its message when done.
    running: Option<Receiver<String>>,
}

impl Default for GifExport {
    fn default() -> Self {
        GifExport {
            open: false,
            size: [800, 600],
            fps: 25.0,
            auto_fps: true,
            seconds: 4.0,
            degrees: 360.0,
            reverse: false,
            explode: false,
            once: false,
            running: None,
        }
    }
}

impl GifExport {
    fn spin(&self) -> Spin {
        Spin {
            frames: (self.seconds * self.fps).round().max(2.0) as usize,
            fps: self.fps,
            degrees: if self.reverse { -self.degrees } else { self.degrees },
            explode_cycle: if self.explode { 0.6 } else { 0.0 },
            once: self.once,
        }
    }
}

impl App {
    /// The Export PNG and GIF windows, and the frame of the open one in the 3D view.
    pub(super) fn export_3d_windows(&mut self, ctx: &egui::Context) {
        self.gif_window(ctx);
        self.png_window(ctx);
        let frame = if self.gif.open {
            Some(self.gif.size)
        } else if self.png.open {
            self.png.size
        } else {
            None
        };
        if let Some(v) = &mut self.three_d {
            v.export_frame = frame;
        }
    }

    fn png_window(&mut self, ctx: &egui::Context) {
        if !self.png.open {
            return;
        }
        let view_size = self.three_d.as_ref().map(|v| v.picture_size());
        let size = self.png.size.get_or_insert(view_size.unwrap_or([1600, 1200]));
        let (mut open, mut export, mut fit) = (true, false, false);
        egui::Window::new("Export PNG")
            .id(self.popouts.id("png"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Size");
                    ui.add(egui::DragValue::new(&mut size[0]).range(16..=4096).suffix(" px"));
                    ui.label("×");
                    ui.add(egui::DragValue::new(&mut size[1]).range(16..=4096).suffix(" px"));
                    if let Some(s) = view_size
                        && ui.small_button("As the view").on_hover_text("The 3D view's size, twice over: as sharp as the screen").clicked()
                    {
                        *size = s.map(|v| v.clamp(16, 4096));
                    }
                });
                ui.label(egui::RichText::new("The frame in the view is what is saved.").weak().small());
                ui.horizontal(|ui| {
                    fit = ui.button("Fit").on_hover_text("Zoom and centre the view so the frame holds every part").clicked();
                    export = ui.add_enabled(view_size.is_some(), egui::Button::new("Export…")).clicked();
                });
            });
        self.png.open = open;
        let size = *size;
        if fit && let Some(v) = &mut self.three_d {
            v.fit_export(size, 0.0, 0.0);
        }
        if export {
            self.dialog.save(ctx, super::Want::Export3dPng, self.export_dialog("PNG", "png", "-assembly"));
        }
    }

    /// Save what the PNG window's frame shows.
    pub(super) fn export_3d_png_to(&mut self, path: &Path) {
        let Some(v) = &self.three_d else { return };
        let size = self.png.size.unwrap_or_else(|| v.picture_size());
        self.message = match v.picture(size).and_then(|b| Ok(std::fs::write(path, b)?)) {
            Ok(()) => format!("Exported {}", path.display()),
            Err(e) => format!("Export failed: {e}"),
        };
    }

    fn gif_window(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.gif.running {
            match rx.try_recv() {
                Ok(msg) => {
                    self.message = msg;
                    self.gif.running = None;
                }
                Err(TryRecvError::Empty) => ctx.request_repaint_after(std::time::Duration::from_millis(200)),
                Err(TryRecvError::Disconnected) => self.gif.running = None,
            }
        }
        if !self.gif.open {
            return;
        }
        let (mut open, mut export, mut fit) = (true, false, false);
        let view_size = self.three_d.as_ref().map(|v| v.picture_size());
        let g = &mut self.gif;
        egui::Window::new("Export GIF")
            .id(self.popouts.id("gif"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                egui::Grid::new("gif").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                    ui.label("Size");
                    ui.horizontal(|ui| {
                        ui.add(egui::DragValue::new(&mut g.size[0]).range(16..=2048).suffix(" px"));
                        ui.label("×");
                        ui.add(egui::DragValue::new(&mut g.size[1]).range(16..=2048).suffix(" px"));
                        if let Some(s) = view_size
                            && ui.small_button("As the view").on_hover_text("The 3D view's size").clicked()
                        {
                            g.size = s.map(|v| v.clamp(16, 2048));
                        }
                    });
                    ui.end_row();
                    ui.label("Frame rate");
                    ui.horizontal(|ui| {
                        if g.auto_fps {
                            g.fps = (suggested_fps(g.seconds, g.size) * 10.0).floor() / 10.0;
                        }
                        let typed = ui
                            .add(egui::DragValue::new(&mut g.fps).range(1.0..=50.0).speed(0.2).max_decimals(1).suffix(" fps"))
                            .on_hover_text("A GIF keeps frame times in hundredths of a second, so 100 / n fps (50, 33.3, 25, 20, 16.7, …) play exactly; other rates are rounded to the nearest of those times.")
                            .changed();
                        if typed {
                            g.auto_fps = false;
                        }
                        ui.checkbox(&mut g.auto_fps, "Auto").on_hover_text("The highest frame rate the length and size allow (frames × width × height at most 200 million pixels), at a rate the GIF plays exactly");
                    });
                    ui.end_row();
                    ui.label("Length");
                    ui.add(egui::DragValue::new(&mut g.seconds).range(0.2..=60.0).speed(0.1).fixed_decimals(1).suffix(" s"));
                    ui.end_row();
                    ui.label("Turn");
                    ui.horizontal(|ui| {
                        ui.add(egui::DragValue::new(&mut g.degrees).range(0.0..=1080.0).suffix("°"));
                        ui.checkbox(&mut g.reverse, "Other way");
                    });
                    ui.end_row();
                });
                ui.checkbox(&mut g.explode, "Explode out and back in");
                ui.checkbox(&mut g.once, "Play once (else it loops)");
                let spin = g.spin();
                ui.separator();
                match spin.error(g.size) {
                    Some(e) => {
                        ui.colored_label(crate::gui::theme::get().error, e);
                    }
                    None => {
                        let (cs, real) = spin.delay();
                        let rate = if (real - g.fps).abs() < 0.05 { String::new() } else { format!(", plays at {real:.1} fps") };
                        ui.label(format!("{} frames, {:.1} s{rate}", spin.frames, spin.frames as f64 * cs as f64 / 100.0));
                    }
                }
                ui.label(egui::RichText::new("The frame in the view is the first frame.").weak().small());
                ui.horizontal(|ui| {
                    fit = ui.button("Fit").on_hover_text("Zoom and centre the view so the frame holds every part all the way round (and exploded, when it explodes)").clicked();
                    let ready = spin.error(g.size).is_none() && g.running.is_none() && view_size.is_some();
                    export = ui.add_enabled(ready, egui::Button::new("Export…")).clicked();
                    if g.running.is_some() {
                        ui.spinner();
                        ui.label("Making the GIF…");
                    }
                });
            });
        self.gif.open = open;
        if fit && let Some(v) = &mut self.three_d {
            let spin = self.gif.spin();
            v.fit_export(self.gif.size, spin.degrees, spin.explode_cycle);
        }
        if export {
            self.dialog.save(ctx, super::Want::Export3dGif, self.export_dialog("GIF", "gif", "-assembly"));
        }
    }

    pub(super) fn export_3d_gif_to(&mut self, path: &Path) {
        let Some(v) = &self.three_d else { return };
        let job = v.gif_job(self.gif.size, self.gif.spin());
        let path = path.to_path_buf();
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let msg = match job().and_then(|g| Ok(std::fs::write(&path, &g).map(|()| g.len())?)) {
                Ok(n) => format!("Exported {} ({:.1} MB)", path.display(), n as f64 / 1e6),
                Err(e) => format!("Export failed: {e}"),
            };
            _ = tx.send(msg);
        });
        self.gif.running = Some(rx);
    }
}
