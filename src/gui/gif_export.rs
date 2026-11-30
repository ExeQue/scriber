//! 3D tab > Export GIF: a turntable of the 3D view as an animated GIF. The view as it is (shaded,
//! see-through parts, explode, section) turns once round; the GIF is made in the background.

use super::App;
use crate::export::render3d::Spin;
use eframe::egui;
use std::path::Path;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

/// Frame rates a GIF plays exactly: it keeps frame times in hundredths of a second.
const FPS: [u32; 7] = [50, 25, 20, 10, 5, 4, 2];

pub(super) struct GifExport {
    pub open: bool,
    size: [usize; 2],
    fps: u32,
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
            fps: 25,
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
            frames: (self.seconds * self.fps as f64).round().max(2.0) as usize,
            fps: self.fps as f64,
            degrees: if self.reverse { -self.degrees } else { self.degrees },
            explode_cycle: if self.explode { 0.6 } else { 0.0 },
            once: self.once,
        }
    }
}

impl App {
    pub(super) fn gif_window(&mut self, ctx: &egui::Context) {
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
        let mut open = true;
        let mut export = false;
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
                    egui::ComboBox::from_id_salt("gif-fps").selected_text(format!("{} fps", g.fps)).show_ui(ui, |ui| {
                        for f in FPS {
                            ui.selectable_value(&mut g.fps, f, format!("{f} fps"));
                        }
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
                        ui.label(format!("{} frames, {:.1} s", spin.frames, spin.frames as f64 / g.fps as f64));
                    }
                }
                ui.horizontal(|ui| {
                    let ready = spin.error(g.size).is_none() && g.running.is_none() && view_size.is_some();
                    export = ui.add_enabled(ready, egui::Button::new("Export…")).clicked();
                    if g.running.is_some() {
                        ui.spinner();
                        ui.label("Making the GIF…");
                    }
                });
            });
        self.gif.open = open;
        if export {
            self.dialog.save(ctx, super::Want::Export3dGif, rfd::FileDialog::new().add_filter("GIF", &["gif"]).set_file_name("assembly.gif"));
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
