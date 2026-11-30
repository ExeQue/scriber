//! Lucide icons (https://lucide.dev, ISC licence, `assets/fonts/LUCIDE-LICENSE`), from the icon
//! font of `lucide-static` 0.460.0. The codepoints come from that version's `font/info.json`; when
//! the font is updated, look new ones up there (they change between versions).

use eframe::egui::{self, FontData, FontDefinitions, FontFamily, RichText, Ui};
use std::sync::Arc;

pub const EYE: &str = "\u{e0be}";
pub const EYE_OFF: &str = "\u{e0bf}";
pub const LOCK: &str = "\u{e10f}";
pub const LOCK_OPEN: &str = "\u{e110}";
pub const PLUS: &str = "\u{e141}";
pub const CHEVRON_UP: &str = "\u{e074}";
pub const CHEVRON_DOWN: &str = "\u{e071}";
pub const X: &str = "\u{e1b2}";
pub const PENCIL: &str = "\u{e1f9}";
pub const COPY: &str = "\u{e0a2}";
pub const PRINTER: &str = "\u{e145}";
pub const ZAP: &str = "\u{e1b4}";
pub const LAYERS: &str = "\u{e104}";
pub const MAXIMIZE: &str = "\u{e116}";
pub const CIRCLE_CHECK: &str = "\u{e226}";
pub const CIRCLE_ALERT: &str = "\u{e07b}";
pub const MESSAGE_SQUARE: &str = "\u{e11b}";
pub const REFRESH_CW: &str = "\u{e149}";
pub const GIT_BRANCH: &str = "\u{e0e5}";
pub const FOLDER_OUTPUT: &str = "\u{e33b}";
pub const ZOOM_IN: &str = "\u{e1b6}";
pub const RULER: &str = "\u{e14f}";
pub const CHECK: &str = "\u{e070}";
pub const TRASH: &str = "\u{e18e}"; // trash-2
pub const TRIANGLE_ALERT: &str = "\u{e193}";
pub const UNDO: &str = "\u{e2a1}"; // undo-2
pub const MAGNET: &str = "\u{e2b5}";
pub const LIBRARY: &str = "\u{e106}";
pub const HASH: &str = "\u{e0f2}";
pub const SQUARE: &str = "\u{e16b}";
pub const GRID: &str = "\u{e0ec}"; // grid-3x3
pub const SUN: &str = "\u{e17c}";

// Files
pub const FILE_CODE: &str = "\u{e0c7}";
pub const FILE_IMAGE: &str = "\u{e31d}";
pub const DRAFTING_COMPASS: &str = "\u{e52c}";

// 3D
pub const BOX: &str = "\u{e065}";
pub const CUBOID: &str = "\u{e529}";
pub const PACKAGE_PLUS: &str = "\u{e268}";
pub const ARROW_RIGHT_LEFT: &str = "\u{e41c}";
pub const ALIGN_START: &str = "\u{e274}"; // align-horizontal-justify-start
pub const TRIANGLE_RIGHT: &str = "\u{e4f2}";
pub const CIRCLE_DOT: &str = "\u{e349}";
pub const EXPAND: &str = "\u{e21a}";
pub const ROTATE_3D: &str = "\u{e2ea}";
pub const RECTANGLE_HORIZONTAL: &str = "\u{e37a}";
pub const ARROW_DOWN_TO_LINE: &str = "\u{e45a}";

/// Add the icon font after the default fonts, so its private-use codepoints work in any text.
pub fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert("lucide".into(), Arc::new(FontData::from_static(include_bytes!("../../assets/fonts/lucide.ttf"))));
    for family in [FontFamily::Proportional, FontFamily::Monospace] {
        fonts.families.entry(family).or_default().push("lucide".into());
    }
    ctx.set_fonts(fonts);
}

/// A flat icon button; `on` draws it on the selection surface (a toggle).
pub fn button(ui: &mut Ui, icon: &str, on: bool, tip: &str) -> egui::Response {
    let (fill, fg, line) = crate::gui::theme::get().on_surface();
    let button = if on {
        // `fill` and `stroke` turn the frame on, so only an "on" button gets them.
        egui::Button::new(RichText::new(icon).size(15.0).color(fg)).fill(fill).stroke(egui::Stroke::new(1.0, line))
    } else {
        egui::Button::new(RichText::new(icon).size(15.0)).frame(false)
    };
    ui.add(button.min_size(egui::vec2(22.0, 22.0))).on_hover_text(tip)
}

/// An ✕ for deleting, as in the library dialog: quiet, red only under the pointer.
pub fn delete(ui: &mut Ui, enabled: bool, tip: &str) -> egui::Response {
    ui.scope(|ui| {
        let v = ui.visuals_mut();
        v.widgets.inactive.fg_stroke.color = v.weak_text_color();
        for w in [&mut v.widgets.hovered, &mut v.widgets.active] {
            w.fg_stroke.color = v.error_fg_color;
        }
        ui.add_enabled(enabled, egui::Button::new(RichText::new(X).size(15.0)).frame(false).min_size(egui::vec2(22.0, 22.0))).on_hover_text(tip).on_disabled_hover_text(tip)
    })
    .inner
}
