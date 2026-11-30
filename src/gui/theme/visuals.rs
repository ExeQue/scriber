//! A theme as egui's look: panels, windows, buttons, text fields, selection and links.

use super::Theme;
use super::palette::{mix, readable};
use eframe::egui::{self, Color32, CornerRadius, FontId, Margin, Style, Visuals, vec2};

pub fn visuals(t: &Theme) -> Visuals {
    let mut v = if t.dark { Visuals::dark() } else { Visuals::light() };
    let strong = mix(t.text, if t.dark { Color32::WHITE } else { Color32::BLACK }, 0.5);
    v.weak_text_color = Some(t.text_weak);
    v.hyperlink_color = readable(t.accent, t.panel, 3.0);
    v.panel_fill = t.panel;
    v.window_fill = t.panel;
    v.window_stroke.color = t.border;
    v.faint_bg_color = t.panel_alt;
    v.code_bg_color = t.panel_alt;
    v.extreme_bg_color = t.extreme;
    v.text_edit_bg_color = Some(t.extreme);
    v.warn_fg_color = t.warn;
    v.error_fg_color = t.error;
    v.selection.bg_fill = t.selection;
    v.selection.stroke.color = readable(t.text, t.selection, 4.5);
    v.text_cursor.stroke.color = t.accent;
    let w = &mut v.widgets;
    for (wv, lift, fg) in [(&mut w.noninteractive, 0.0, t.text), (&mut w.inactive, 0.10, t.text), (&mut w.hovered, 0.18, strong), (&mut w.active, 0.26, strong), (&mut w.open, 0.14, strong)] {
        let fill = mix(t.panel, t.text, lift);
        (wv.bg_fill, wv.weak_bg_fill) = (fill, fill);
        wv.fg_stroke.color = readable(fg, fill, 4.5);
    }
    w.noninteractive.bg_fill = t.panel;
    w.noninteractive.bg_stroke.color = t.border;
    w.hovered.bg_stroke.color = t.border;
    // The accent only where focus is: the pressed or focused widget and the text cursor.
    w.active.bg_stroke.color = t.accent;
    // Radii on a scale of three: controls 4, menus and popups 6, windows 8.
    for wv in [&mut w.noninteractive, &mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
        wv.corner_radius = CornerRadius::same(4);
    }
    v.menu_corner_radius = CornerRadius::same(6);
    v.window_corner_radius = CornerRadius::same(8);
    v
}

/// One type scale and spacing on a 4 px grid, the same for light and dark.
fn style(s: &mut Style) {
    use egui::{FontFamily::*, TextStyle};
    for (style, size, family) in [(TextStyle::Small, 11.0, Proportional), (TextStyle::Body, 13.0, Proportional), (TextStyle::Button, 13.0, Proportional), (TextStyle::Monospace, 12.0, Monospace), (TextStyle::Heading, 15.0, Proportional)] {
        s.text_styles.insert(style, FontId::new(size, family));
    }
    let sp = &mut s.spacing;
    sp.item_spacing = vec2(8.0, 4.0);
    sp.button_padding = vec2(8.0, 4.0);
    sp.menu_margin = Margin::same(4);
    sp.window_margin = Margin::same(8);
    sp.interact_size.y = 24.0;
}

pub fn apply(ctx: &egui::Context, t: &Theme) {
    let theme = if t.dark { egui::Theme::Dark } else { egui::Theme::Light };
    ctx.set_theme(theme);
    ctx.set_visuals_of(theme, visuals(t));
    ctx.all_styles_mut(style);
}
