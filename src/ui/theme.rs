//! Flat dark theme. Solid colors only, no gradients and no shadows. Status is always shown with
//! text as well as color.

use eframe::egui::{self, Color32};

pub const BG: Color32 = Color32::from_rgb(0x0E, 0x11, 0x16);
pub const PANEL: Color32 = Color32::from_rgb(0x15, 0x1A, 0x21);
pub const SURFACE: Color32 = Color32::from_rgb(0x1E, 0x25, 0x2F);
pub const BORDER: Color32 = Color32::from_rgb(0x32, 0x3B, 0x48);
pub const TEXT: Color32 = Color32::from_rgb(0xE6, 0xEA, 0xF0);
pub const MUTED: Color32 = Color32::from_rgb(0x9A, 0xA4, 0xB2);
pub const ACCENT: Color32 = Color32::from_rgb(0x4D, 0xA3, 0xFF);
pub const OK: Color32 = Color32::from_rgb(0x3D, 0xDC, 0x84);
pub const WARN: Color32 = Color32::from_rgb(0xFF, 0xB0, 0x20);
pub const DANGER: Color32 = Color32::from_rgb(0xFF, 0x5A, 0x5F);

pub fn apply(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = PANEL;
    v.window_fill = PANEL;
    v.extreme_bg_color = BG;
    v.faint_bg_color = SURFACE;
    v.window_shadow = egui::Shadow::NONE;
    v.popup_shadow = egui::Shadow::NONE;
    v.override_text_color = Some(TEXT);
    v.selection.bg_fill = ACCENT;
    v.selection.stroke = egui::Stroke::new(1.0, BG);
    v.hyperlink_color = ACCENT;
    let line = egui::Stroke::new(1.0, BORDER);
    v.widgets.noninteractive.bg_stroke = line;
    for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.bg_fill = SURFACE;
        w.weak_bg_fill = SURFACE;
        w.bg_stroke = line;
    }
    v.widgets.hovered.bg_fill = BORDER;
    v.widgets.hovered.weak_bg_fill = BORDER;
    ctx.set_visuals(v);
    ctx.style_mut(|s| {
        s.spacing.item_spacing = egui::vec2(8.0, 8.0);
        s.spacing.button_padding = egui::vec2(14.0, 7.0);
        s.text_styles.insert(egui::TextStyle::Body, egui::FontId::proportional(15.0));
        s.text_styles.insert(egui::TextStyle::Button, egui::FontId::proportional(15.0));
        s.text_styles.insert(egui::TextStyle::Heading, egui::FontId::proportional(20.0));
        s.text_styles.insert(egui::TextStyle::Monospace, egui::FontId::monospace(15.0));
    });
}

pub fn wear_color(pct: f32) -> Color32 {
    if pct >= 65.0 { DANGER } else if pct >= 45.0 { WARN } else { OK }
}
