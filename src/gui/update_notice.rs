//! The update check at start (see `crate::update`): it runs in the background, and a newer release
//! shows a small window with a link to its page. Failures (offline, GitHub down) stay silent.

use super::App;
use crate::update::{self, Release};
use eframe::egui;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

/// Check in the background; the answer comes over the channel.
pub(super) fn start(ctx: &egui::Context) -> Receiver<Option<Release>> {
    let (tx, rx) = channel();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        _ = tx.send(update::check(&crate::library::sources::Net).ok().flatten());
        ctx.request_repaint();
    });
    rx
}

impl App {
    pub(super) fn update_notice(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.update_check {
            match rx.try_recv() {
                Ok(found) => {
                    self.new_release = found;
                    self.update_check = None;
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => self.update_check = None,
            }
        }
        let Some(r) = self.new_release.clone() else { return };
        let (mut open, mut done) = (true, false);
        egui::Window::new("A new Scriber")
            .id(self.popouts.id("update"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .pivot(egui::Align2::RIGHT_TOP)
            .default_pos(self.canvas_rect.right_top() + egui::vec2(-12.0, 12.0))
            .show(ctx, |ui| {
                ui.label(format!("Scriber {} is out (this is {}).", r.version, env!("CARGO_PKG_VERSION")));
                ui.horizontal(|ui| {
                    if ui.button("Download…").on_hover_text(&r.url).clicked() {
                        if let Err(e) = super::export_3d::opener(std::path::Path::new(&r.url), false) {
                            self.message = format!("Cannot open {}: {e}", r.url);
                        }
                        done = true;
                    }
                    done |= ui.button("Later").clicked();
                });
                ui.label(egui::RichText::new("Settings → Updates turns this check off.").weak().small());
            });
        if !open || done {
            self.new_release = None;
        }
    }
}
