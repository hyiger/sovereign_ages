//! Visual theme for all egui UI.

pub fn apply(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.window_corner_radius = egui::CornerRadius::same(6);
    v.panel_fill = egui::Color32::from_rgba_unmultiplied(18, 22, 30, 235);
    v.window_fill = egui::Color32::from_rgba_unmultiplied(22, 27, 36, 240);
    v.extreme_bg_color = egui::Color32::from_rgb(12, 14, 20);
    v.selection.bg_fill = egui::Color32::from_rgb(170, 130, 50);
    v.widgets.hovered.bg_fill = egui::Color32::from_rgb(60, 70, 90);
    ctx.set_visuals(v);
}
