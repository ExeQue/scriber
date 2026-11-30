//! ZOOM as in AutoCAD: zoom window, zoom previous (a short view history), zoom to the selection,
//! and Space + left drag to pan. Wheel zoom, middle drag and wheel double-click live in canvas.rs.

use super::{App, View};
use crate::model::BBox;
use eframe::egui::{self, Key, PointerButton, vec2};

/// How many earlier views ZOOM Previous can go back.
const HISTORY: usize = 30;
/// Room left around a zoomed box, in pixels.
const MARGIN: f32 = 30.0;
/// Points per mm on a 96 DPI screen: 100 %, and 1:1 until the screen is calibrated.
pub(super) const POINTS_PER_MM: f32 = 96.0 / 25.4;
/// A credit card's width in mm (ISO/IEC 7810 ID-1), the length the calibration is checked against.
pub(super) const CARD_MM: f32 = 85.6;

/// The zoom (points per mm) that shows the drawing at its real size: `px_per_mm` is the screen's
/// physical pixels per mm (None: not calibrated, take 96 DPI), `ppp` egui's pixels per point.
pub(super) fn real_size_zoom(px_per_mm: Option<f32>, ppp: f32) -> f32 {
    px_per_mm.map_or(POINTS_PER_MM, |px| px / ppp)
}

impl View {
    /// Keep the current view for ZOOM Previous.
    pub(super) fn remember(&mut self) {
        let now = (self.offset, self.zoom);
        if self.history.last() != Some(&now) {
            self.history.push(now);
            if self.history.len() > HISTORY {
                self.history.remove(0);
            }
        }
    }
}

impl App {
    /// Show the box `b` (mm) as large as fits in the canvas.
    pub(super) fn zoom_to(&mut self, b: BBox) {
        let rect = self.canvas_rect;
        let size = rect.size() - vec2(2.0 * MARGIN, 2.0 * MARGIN);
        // A point or a line still gets a sensible zoom.
        let (w, h) = (b[2].max(1.0) as f32, b[3].max(1.0) as f32);
        self.view.remember();
        self.view.auto_fit = false;
        self.view.zoom = (size.x / w).min(size.y / h).clamp(0.05, 400.0);
        let centre = vec2((b[0] + b[2] / 2.0) as f32, (b[1] + b[3] / 2.0) as f32);
        self.view.offset = rect.size() / 2.0 - centre * self.view.zoom;
    }

    /// 1:1: 10 mm in the drawing measures 10 mm on the screen (Settings → Appearance calibrates
    /// it), around the middle of the view.
    pub(super) fn zoom_real_size(&mut self) {
        let centre = self.canvas_rect.center();
        let before = self.s2w(centre);
        self.view.remember();
        self.view.zoom = real_size_zoom(self.screen_px_per_mm, self.ppp);
        self.view.offset += centre - self.w2s(before);
        self.view.auto_fit = false;
    }

    /// ZOOM Previous: back to the view before the last zoom or pan. False when there is none.
    pub(super) fn zoom_previous(&mut self) -> bool {
        let Some((offset, zoom)) = self.view.history.pop() else { return false };
        self.view.offset = offset;
        self.view.zoom = zoom;
        self.view.auto_fit = false;
        true
    }

    /// ZOOM Selection (or ZOOM Object): the selected items fill the view.
    pub(super) fn zoom_selection(&mut self) -> bool {
        let b = {
            let d = self.doc.lock();
            d.bbox(&d.selection)
        };
        b.map(|b| self.zoom_to(b)).is_some()
    }

    /// Space held with a left drag pans (unless Space types into a text field). Returns true while
    /// Space is held, so the drag does not also select or draw.
    pub(super) fn space_pan(&mut self, ui: &egui::Ui, response: &egui::Response) -> bool {
        let typing = self.takes_text() || (ui.ctx().text_edit_focused() && ui.ctx().memory(|m| m.focused()) != Some(super::command::input_id()));
        let held = !typing && ui.input(|i| i.key_down(Key::Space));
        if held && response.drag_started_by(PointerButton::Primary) {
            self.view.remember();
        }
        if held && response.dragged_by(PointerButton::Primary) {
            self.view.offset += response.drag_delta();
            self.view.auto_fit = false;
            self.space_panned = true;
        }
        held
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn real_size_follows_the_calibration_and_ui_scale() {
        // Not calibrated: 96 DPI, whatever the UI scale.
        assert_eq!(real_size_zoom(None, 1.0), POINTS_PER_MM);
        assert_eq!(real_size_zoom(None, 2.0), POINTS_PER_MM);
        // A 163 DPI screen (6.417 px per mm): at UI scale 1.5 one point is 1.5 pixels.
        let px = 163.0 / 25.4;
        let zoom = real_size_zoom(Some(px), 1.5);
        // 10 mm in the drawing = 10 * zoom points = 10 * zoom * 1.5 pixels = 10 mm of screen.
        assert!((10.0 * zoom * 1.5 / px - 10.0).abs() < 1e-4);
    }
}
