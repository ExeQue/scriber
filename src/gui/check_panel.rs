//! The pre-flight check in the ribbon's Laser tab: Preview and Check buttons, and a small window listing the
//! warnings; clicking one selects its shapes and zooms to them. A window rather than a modal, so the
//! drawing stays usable while the list is open.

use super::App;
use crate::library::{self, Library};
use crate::model::Document;
use crate::model::preflight::{self, JobTime, Severity, Warning};
use eframe::egui::{self, Color32, RichText};

#[derive(Default)]
pub(super) struct Check {
    pub open: bool,
    /// The document revision and library the warnings were made for.
    key: Option<(u64, Library)>,
    warnings: Vec<Warning>,
    time: JobTime,
}

impl Check {
    /// Another document is shown: run the check again.
    pub fn forget(&mut self) {
        self.key = None;
    }

    /// Run the check again when the document or the library changed.
    fn refresh(&mut self, d: &Document) {
        let lib = library::get();
        if self.key.as_ref().is_some_and(|(rev, l)| *rev == d.rev && *l == *lib) {
            return;
        }
        self.warnings = preflight::check(&d.s, &lib);
        self.time = preflight::job_time(&d.s, &lib);
        self.key = Some((d.rev, lib.clone()));
    }
}

/// Seconds as "1 h 05 min", "12 min 30 s" or "45 s".
fn duration(secs: f64) -> String {
    let s = secs.round() as u64;
    match (s / 3600, s / 60 % 60, s % 60) {
        (0, 0, s) => format!("{s} s"),
        (0, m, s) => format!("{m} min {s:02} s"),
        (h, m, _) => format!("{h} h {m:02} min"),
    }
}

fn color(s: Severity) -> Color32 {
    match s {
        Severity::Error => crate::gui::theme::get().error,
        Severity::Warning => crate::gui::theme::get().warn,
    }
}

impl App {
    /// The Preview toggle and the Check button with the number of warnings.
    pub(super) fn preview_and_check_buttons(&mut self, ui: &mut egui::Ui, d: &Document) {
        if super::icons::pill(ui, self.preview.is_some(), None, "Preview").on_hover_text(format!("Show only what the laser makes ({})", super::shortcuts::preview_key())).clicked() {
            self.toggle_preview();
        }
        ui.add_space(4.0);
        self.check.refresh(d);
        let w = &self.check.warnings;
        let dot = w.first().map(|w| color(w.severity)).unwrap_or(crate::gui::theme::get().ok);
        let label = if w.is_empty() { "Check".to_string() } else { format!("Check ({})", w.len()) };
        if super::icons::pill(ui, self.check.open, Some(dot), &label).on_hover_text("Things that could go wrong on the laser").clicked() {
            self.check.open = !self.check.open;
        }
    }

    pub(super) fn check_window(&mut self, ctx: &egui::Context) {
        if !self.check.open {
            return;
        }
        let mut open = true;
        let mut pick = None;
        egui::Window::new("Check before lasering").id(self.popouts.id("check"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(360.0)
            .pivot(egui::Align2::RIGHT_TOP)
            .default_pos(self.canvas_rect.right_top() + egui::vec2(-12.0, 12.0))
            .show(ctx, |ui| {
                let t = &self.check.time;
                if t.total > 0.0 {
                    let parts: Vec<String> = [("cut", t.cut), ("score", t.score), ("engrave", t.engrave)].into_iter().filter(|(_, v)| *v > 0.0).map(|(n, v)| format!("{n} {}", duration(v))).collect();
                    ui.label(format!("Laser time about {} ({})", duration(t.total), parts.join(", ")))
                        .on_hover_text("The time the beam is on, from the lengths, engraved areas, speeds, passes and lines per cm. Moves between shapes, acceleration and overscan are not counted, so the job takes longer.");
                    if !t.unknown.is_empty() {
                        ui.label(format!("Not counted: {} without a laser setting.", if t.unknown.len() == 1 { "1 shape".to_string() } else { format!("{} shapes", t.unknown.len()) }));
                    }
                    ui.separator();
                }
                if self.check.warnings.is_empty() {
                    ui.label("Nothing found. The drawing looks ready for the laser.");
                }
                for (k, w) in self.check.warnings.iter().enumerate() {
                    let icon = match w.severity {
                        Severity::Error => super::lucide::CIRCLE_ALERT,
                        Severity::Warning => super::lucide::TRIANGLE_ALERT,
                    };
                    let mut text = egui::text::LayoutJob::default();
                    RichText::new(format!("{icon}  ")).color(color(w.severity)).append_to(&mut text, ui.style(), egui::FontSelection::Default, egui::Align::Center);
                    RichText::new(&w.text).append_to(&mut text, ui.style(), egui::FontSelection::Default, egui::Align::Center);
                    if ui.add(egui::Button::new(text).frame(false).wrap()).on_hover_text("Select and show these shapes").clicked() {
                        pick = Some(k);
                    }
                }
            });
        self.check.open = open;
        let Some(ids) = pick.map(|k| self.check.warnings[k].items.clone()) else { return };
        let b = {
            let mut d = self.doc.lock();
            d.selection = ids.into_iter().filter(|id| d.item(*id).is_some()).collect();
            d.bbox(&d.selection)
        };
        self.preview = None;
        if let Some(b) = b {
            self.zoom_to(b);
        }
    }
}
