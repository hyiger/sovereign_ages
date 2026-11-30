//! Visual theme for all egui UI (dark bronze), shared colours, procedural
//! icons drawn with the egui painter, and small reusable widgets (bars, cost
//! rows, framed panels).

use egui::{epaint, Align2, Color32, CornerRadius, FontId, Margin, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, Vec2};
use sovereign_sim::prelude::*;

/// Palette.
pub mod pal {
    use egui::Color32;
    pub const PANEL: Color32 = Color32::from_rgba_premultiplied(26, 22, 18, 240);
    pub const PANEL_SOLID: Color32 = Color32::from_rgb(30, 26, 21);
    pub const INSET: Color32 = Color32::from_rgb(12, 10, 8);
    pub const BRONZE: Color32 = Color32::from_rgb(166, 124, 68);
    pub const BRONZE_DIM: Color32 = Color32::from_rgb(98, 76, 46);
    pub const BRONZE_DARK: Color32 = Color32::from_rgb(58, 46, 30);
    pub const GOLD: Color32 = Color32::from_rgb(232, 186, 92);
    pub const TEXT: Color32 = Color32::from_rgb(232, 220, 196);
    pub const TEXT_DIM: Color32 = Color32::from_rgb(160, 146, 122);
    pub const TEXT_FAINT: Color32 = Color32::from_rgb(110, 100, 84);
    pub const RED: Color32 = Color32::from_rgb(222, 84, 64);
    pub const GREEN: Color32 = Color32::from_rgb(110, 196, 92);
    pub const AMBER: Color32 = Color32::from_rgb(244, 168, 40);
    pub const BLUE: Color32 = Color32::from_rgb(96, 156, 230);
    pub const BUTTON: Color32 = Color32::from_rgb(46, 38, 29);
    pub const BUTTON_HOVER: Color32 = Color32::from_rgb(72, 58, 40);
    pub const BUTTON_ACTIVE: Color32 = Color32::from_rgb(104, 80, 48);
}

pub fn apply(ctx: &egui::Context) {
    // Hack (bundled monospace font) covers arrows and geometric shapes missing from Ubuntu-Light
    let mut fonts = egui::FontDefinitions::default();
    if let Some(fam) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
        fam.push("Hack".to_owned());
    }
    ctx.set_fonts(fonts);
    ctx.set_theme(egui::Theme::Dark);
    // egui's browser-style Cmd/Ctrl +/-/0 zoom would swallow Cmd+0 (a control group) and
    // fight the UI-scale setting, which owns the zoom factor.
    ctx.options_mut(|o| o.zoom_with_keyboard = false);
    ctx.all_styles_mut(|style| {
        use egui::{FontFamily::Proportional, TextStyle};
        style.text_styles = [
            (TextStyle::Small, FontId::new(11.5, Proportional)),
            (TextStyle::Body, FontId::new(14.0, Proportional)),
            (TextStyle::Button, FontId::new(14.0, Proportional)),
            (TextStyle::Heading, FontId::new(22.0, Proportional)),
            (TextStyle::Monospace, FontId::new(13.0, egui::FontFamily::Monospace)),
        ]
        .into();
        style.spacing.item_spacing = Vec2::new(8.0, 5.0);
        style.spacing.button_padding = Vec2::new(10.0, 4.0);
        style.spacing.interact_size = Vec2::new(40.0, 22.0);
        style.spacing.window_margin = Margin::same(12);
        style.spacing.combo_width = 140.0;
        style.spacing.slider_width = 160.0;
        style.spacing.tooltip_width = 340.0;
        style.interaction.tooltip_delay = 0.25;
        style.interaction.selectable_labels = false;

        let v = &mut style.visuals;
        v.dark_mode = true;
        v.override_text_color = Some(pal::TEXT);
        v.window_corner_radius = CornerRadius::same(6);
        v.menu_corner_radius = CornerRadius::same(4);
        v.window_fill = Color32::from_rgb(28, 24, 19);
        v.window_stroke = Stroke::new(1.0, pal::BRONZE_DIM);
        v.window_shadow = epaint::Shadow { offset: [0, 6], blur: 18, spread: 0, color: Color32::from_black_alpha(150) };
        v.popup_shadow = epaint::Shadow { offset: [0, 3], blur: 10, spread: 0, color: Color32::from_black_alpha(140) };
        v.panel_fill = pal::PANEL;
        v.extreme_bg_color = pal::INSET;
        v.faint_bg_color = Color32::from_rgb(34, 29, 23);
        v.code_bg_color = pal::INSET;
        v.hyperlink_color = pal::GOLD;
        v.warn_fg_color = pal::AMBER;
        v.error_fg_color = pal::RED;
        v.selection.bg_fill = Color32::from_rgb(132, 96, 44);
        v.selection.stroke = Stroke::new(1.0, pal::GOLD);
        v.slider_trailing_fill = true;

        let w = &mut v.widgets;
        w.noninteractive.bg_fill = Color32::from_rgb(28, 24, 19);
        w.noninteractive.weak_bg_fill = Color32::from_rgb(28, 24, 19);
        w.noninteractive.bg_stroke = Stroke::new(1.0, pal::BRONZE_DARK);
        w.noninteractive.fg_stroke = Stroke::new(1.0, pal::TEXT);
        w.inactive.bg_fill = pal::BUTTON;
        w.inactive.weak_bg_fill = pal::BUTTON;
        w.inactive.bg_stroke = Stroke::new(1.0, pal::BRONZE_DARK);
        w.inactive.fg_stroke = Stroke::new(1.0, pal::TEXT);
        w.hovered.bg_fill = pal::BUTTON_HOVER;
        w.hovered.weak_bg_fill = pal::BUTTON_HOVER;
        w.hovered.bg_stroke = Stroke::new(1.0, pal::BRONZE);
        w.hovered.fg_stroke = Stroke::new(1.5, Color32::WHITE);
        w.active.bg_fill = pal::BUTTON_ACTIVE;
        w.active.weak_bg_fill = pal::BUTTON_ACTIVE;
        w.active.bg_stroke = Stroke::new(1.0, pal::GOLD);
        w.active.fg_stroke = Stroke::new(1.5, Color32::WHITE);
        w.open.bg_fill = pal::BUTTON_HOVER;
        w.open.weak_bg_fill = pal::BUTTON_HOVER;
        w.open.bg_stroke = Stroke::new(1.0, pal::BRONZE);
        for wv in [&mut w.noninteractive, &mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
            wv.corner_radius = CornerRadius::same(3);
        }
    });
}

/// Standard framed HUD panel.
pub fn panel_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(pal::PANEL)
        .stroke(Stroke::new(1.0, pal::BRONZE_DIM))
        .corner_radius(CornerRadius::same(5))
        .inner_margin(Margin::same(8))
        .shadow(epaint::Shadow { offset: [0, 2], blur: 8, spread: 0, color: Color32::from_black_alpha(120) })
}

/// Dark inset frame (lists, portraits).
pub fn inset_frame() -> egui::Frame {
    egui::Frame::new().fill(pal::INSET).stroke(Stroke::new(1.0, pal::BRONZE_DARK)).corner_radius(CornerRadius::same(3)).inner_margin(Margin::same(6))
}

pub fn player_color(c: (u8, u8, u8)) -> Color32 {
    Color32::from_rgb(c.0, c.1, c.2)
}

pub fn res_color(r: Resource) -> Color32 {
    match r {
        Resource::Food => Color32::from_rgb(214, 82, 60),
        Resource::Timber => Color32::from_rgb(170, 112, 60),
        Resource::Ore => Color32::from_rgb(150, 156, 168),
        Resource::Gold => Color32::from_rgb(240, 196, 64),
        Resource::Knowledge => Color32::from_rgb(92, 150, 236),
        Resource::Fuel => Color32::from_rgb(96, 84, 110),
    }
}

pub fn mul(c: Color32, k: f32) -> Color32 {
    Color32::from_rgba_premultiplied(
        (c.r() as f32 * k).min(255.0) as u8,
        (c.g() as f32 * k).min(255.0) as u8,
        (c.b() as f32 * k).min(255.0) as u8,
        c.a(),
    )
}

/// Map a point in the unit square of `r` to screen space.
#[inline]
fn u(r: Rect, x: f32, y: f32) -> Pos2 {
    Pos2::new(r.min.x + x * r.width(), r.min.y + y * r.height())
}

fn poly(p: &Painter, r: Rect, pts: &[(f32, f32)], fill: Color32) {
    p.add(Shape::convex_polygon(pts.iter().map(|&(x, y)| u(r, x, y)).collect(), fill, Stroke::NONE));
}

fn line(p: &Painter, r: Rect, a: (f32, f32), b: (f32, f32), w: f32, c: Color32) {
    p.line_segment([u(r, a.0, a.1), u(r, b.0, b.1)], Stroke::new(w * r.width(), c));
}

fn circ(p: &Painter, r: Rect, c: (f32, f32), rad: f32, fill: Color32) {
    p.circle_filled(u(r, c.0, c.1), rad * r.width(), fill);
}

fn ring(p: &Painter, r: Rect, c: (f32, f32), rad: f32, w: f32, col: Color32) {
    p.circle_stroke(u(r, c.0, c.1), rad * r.width(), Stroke::new(w * r.width(), col));
}

fn rect01(p: &Painter, r: Rect, x0: f32, y0: f32, x1: f32, y1: f32, fill: Color32) {
    p.rect_filled(Rect::from_min_max(u(r, x0, y0), u(r, x1, y1)), CornerRadius::ZERO, fill);
}

/// Draw a small resource glyph into `r` (square).
pub fn paint_res_icon(p: &Painter, r: Rect, res: Resource) {
    let c = res_color(res);
    let dark = mul(c, 0.55);
    match res {
        Resource::Food => {
            // grain sheaf: stalk + kernels
            line(p, r, (0.5, 0.95), (0.5, 0.25), 0.07, Color32::from_rgb(196, 160, 70));
            for (i, y) in [0.28f32, 0.45, 0.62].iter().enumerate() {
                let w = 0.2 - i as f32 * 0.02;
                p.add(Shape::ellipse_filled(u(r, 0.5 - w * 0.9, *y + 0.04), Vec2::new(w * 0.55, 0.09) * r.width(), Color32::from_rgb(232, 196, 90)));
                p.add(Shape::ellipse_filled(u(r, 0.5 + w * 0.9, *y + 0.04), Vec2::new(w * 0.55, 0.09) * r.width(), Color32::from_rgb(232, 196, 90)));
            }
            p.add(Shape::ellipse_filled(u(r, 0.5, 0.16), Vec2::new(0.08, 0.13) * r.width(), Color32::from_rgb(244, 210, 110)));
            circ(p, r, (0.5, 0.86), 0.05, c);
        }
        Resource::Timber => {
            // two stacked logs
            for (y, k) in [(0.62f32, 1.0f32), (0.36, 0.9)] {
                p.rect_filled(Rect::from_min_max(u(r, 0.14, y - 0.13), u(r, 0.8, y + 0.13)), CornerRadius::same((r.width() * 0.12) as u8), mul(c, k));
                circ(p, r, (0.8, y), 0.13, mul(Color32::from_rgb(222, 178, 120), k));
                ring(p, r, (0.8, y), 0.065, 0.03, mul(dark, k));
            }
        }
        Resource::Ore => {
            poly(p, r, &[(0.2, 0.55), (0.38, 0.22), (0.68, 0.18), (0.86, 0.45), (0.74, 0.82), (0.32, 0.86)], dark);
            poly(p, r, &[(0.3, 0.52), (0.42, 0.28), (0.64, 0.26), (0.76, 0.46), (0.66, 0.72), (0.38, 0.74)], c);
            poly(p, r, &[(0.42, 0.3), (0.62, 0.28), (0.52, 0.46)], Color32::from_rgb(214, 220, 232));
        }
        Resource::Gold => {
            circ(p, r, (0.5, 0.52), 0.4, dark);
            circ(p, r, (0.5, 0.5), 0.38, c);
            ring(p, r, (0.5, 0.5), 0.27, 0.06, mul(c, 0.75));
            circ(p, r, (0.42, 0.38), 0.07, Color32::from_rgb(255, 236, 170));
        }
        Resource::Knowledge => {
            // open book
            poly(p, r, &[(0.08, 0.3), (0.48, 0.22), (0.48, 0.82), (0.08, 0.86)], c);
            poly(p, r, &[(0.52, 0.22), (0.92, 0.3), (0.92, 0.86), (0.52, 0.82)], mul(c, 0.82));
            line(p, r, (0.5, 0.2), (0.5, 0.84), 0.05, Color32::from_rgb(220, 232, 255));
            for k in 0..3 {
                let y = 0.4 + k as f32 * 0.13;
                line(p, r, (0.16, y), (0.4, y - 0.03), 0.035, Color32::from_rgb(210, 226, 255));
                line(p, r, (0.6, y - 0.03), (0.84, y), 0.035, Color32::from_rgb(190, 210, 245));
            }
        }
        Resource::Fuel => {
            // oil drop
            poly(p, r, &[(0.5, 0.08), (0.74, 0.46), (0.26, 0.46)], Color32::from_rgb(40, 34, 48));
            circ(p, r, (0.5, 0.62), 0.27, Color32::from_rgb(40, 34, 48));
            circ(p, r, (0.5, 0.62), 0.22, c);
            poly(p, r, &[(0.5, 0.16), (0.68, 0.46), (0.32, 0.46)], c);
            circ(p, r, (0.42, 0.6), 0.06, Color32::from_rgb(200, 190, 220));
        }
    }
}

/// Five-pointed star.
pub fn paint_star(p: &Painter, r: Rect, c: Color32) {
    let pts: Vec<(f32, f32)> = (0..10)
        .map(|i| {
            let a = i as f32 * std::f32::consts::TAU / 10.0 - std::f32::consts::FRAC_PI_2;
            let rad = if i % 2 == 0 { 0.5 } else { 0.21 };
            (0.5 + a.cos() * rad, 0.54 + a.sin() * rad)
        })
        .collect();
    for i in 0..10 {
        poly(p, r, &[(0.5, 0.54), pts[i], pts[(i + 1) % 10]], c);
    }
}

pub fn paint_check(p: &Painter, r: Rect, c: Color32) {
    p.add(Shape::line(vec![u(r, 0.15, 0.55), u(r, 0.4, 0.8), u(r, 0.88, 0.22)], Stroke::new(r.width() * 0.16, c)));
}

pub fn paint_lock(p: &Painter, r: Rect, c: Color32) {
    rect01(p, r, 0.2, 0.46, 0.8, 0.9, c);
    p.add(Shape::line(
        (0..=10)
            .map(|i| {
                let a = std::f32::consts::PI * i as f32 / 10.0;
                u(r, 0.5 + a.cos() * 0.2, 0.46 - a.sin() * 0.26)
            })
            .collect(),
        Stroke::new(r.width() * 0.1, c),
    ));
}

pub fn paint_clock(p: &Painter, r: Rect, c: Color32) {
    ring(p, r, (0.5, 0.5), 0.4, 0.1, c);
    line(p, r, (0.5, 0.5), (0.5, 0.24), 0.09, c);
    line(p, r, (0.5, 0.5), (0.7, 0.58), 0.09, c);
}

/// Allocate a square and paint an icon with `f`.
pub fn icon(ui: &mut Ui, size: f32, f: impl FnOnce(&Painter, Rect)) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    f(ui.painter(), rect);
    resp
}

pub fn paint_pop_icon(p: &Painter, r: Rect, c: Color32) {
    circ(p, r, (0.5, 0.28), 0.17, c);
    p.rect_filled(Rect::from_min_max(u(r, 0.22, 0.5), u(r, 0.78, 0.95)), CornerRadius { nw: (r.width() * 0.25) as u8, ne: (r.width() * 0.25) as u8, sw: 1, se: 1 }, c);
}

/// Allocate a square and paint a resource icon.
pub fn res_icon(ui: &mut Ui, res: Resource, size: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    paint_res_icon(ui.painter(), rect, res);
    resp
}

/// Inline cost display: icon + amount per non-zero resource; red where unaffordable.
pub fn cost_row(ui: &mut Ui, cost: &Res, have: Option<&Res>) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        if cost.is_zero() {
            ui.label(egui::RichText::new("Free").color(pal::TEXT_DIM));
        }
        for (r, v) in cost.iter_nonzero() {
            res_icon(ui, r, 15.0);
            let short = have.is_some_and(|h| h[r] + 1e-3 < v);
            ui.label(egui::RichText::new(format!("{v:.0}")).color(if short { pal::RED } else { pal::TEXT }));
            ui.add_space(5.0);
        }
    });
}

/// Horizontal bar with optional centred text.
pub fn bar(ui: &mut Ui, frac: f32, size: Vec2, fill: Color32, text: Option<String>) -> Response {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    paint_bar(ui.painter(), rect, frac, fill, text);
    resp
}

pub fn paint_bar(p: &Painter, rect: Rect, frac: f32, fill: Color32, text: Option<String>) {
    p.rect_filled(rect, CornerRadius::same(2), pal::INSET);
    let mut f = rect;
    f.max.x = rect.min.x + rect.width() * frac.clamp(0.0, 1.0);
    if f.width() > 0.5 {
        p.rect_filled(f, CornerRadius::same(2), fill);
        // glossy top half
        let mut g = f;
        g.max.y = f.center().y;
        p.rect_filled(g, CornerRadius::same(2), Color32::from_white_alpha(24));
    }
    p.rect_stroke(rect, CornerRadius::same(2), Stroke::new(1.0, Color32::from_black_alpha(160)), StrokeKind::Inside);
    if let Some(t) = text {
        let fs = (rect.height() * 0.78).clamp(9.0, 13.0);
        p.text(rect.center() + Vec2::new(1.0, 1.0), Align2::CENTER_CENTER, &t, FontId::proportional(fs), Color32::from_black_alpha(200));
        p.text(rect.center(), Align2::CENTER_CENTER, t, FontId::proportional(fs), Color32::WHITE);
    }
}

pub fn hp_color(frac: f32) -> Color32 {
    if frac > 0.6 {
        Color32::from_rgb(84, 188, 72)
    } else if frac > 0.3 {
        Color32::from_rgb(226, 182, 48)
    } else {
        Color32::from_rgb(214, 64, 48)
    }
}

// ---------------------------------------------------------------------------
// Widget tags (scripted UI flows)
// ---------------------------------------------------------------------------

/// Record named widget rects so headless UI flows can click real widgets.
/// Off in normal play; `main.rs --flow` turns it on.
pub static TAGGING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[derive(Clone, Default)]
struct Tags(Vec<(String, Rect)>);

fn tags_id() -> egui::Id {
    egui::Id::unique("ui-widget-tags")
}

/// Remember `rect` (points) as the widget called `name` for this pass.
pub fn tag(ctx: &egui::Context, name: &str, rect: Rect) {
    if TAGGING.load(std::sync::atomic::Ordering::Relaxed) {
        ctx.data_mut(|d| d.get_temp_mut_or_default::<Tags>(tags_id()).0.push((name.to_string(), rect)));
    }
}

/// Forget the previous pass's tags (call at the start of each UI pass).
pub fn clear_tags(ctx: &egui::Context) {
    if TAGGING.load(std::sync::atomic::Ordering::Relaxed) {
        ctx.data_mut(|d| d.remove_temp::<Tags>(tags_id()));
    }
}

/// The rect of the widget tagged `name` in the last pass (the last one if several).
pub fn find_tag(ctx: &egui::Context, name: &str) -> Option<Rect> {
    ctx.data(|d| d.get_temp::<Tags>(tags_id())).and_then(|t| t.0.iter().rev().find(|(n, _)| n == name).map(|(_, r)| *r))
}

/// All tags of the last pass (diagnostics for failed flows).
pub fn tag_names(ctx: &egui::Context) -> Vec<String> {
    ctx.data(|d| d.get_temp::<Tags>(tags_id())).map(|t| t.0.iter().map(|(n, _)| n.clone()).collect()).unwrap_or_default()
}

/// A section heading in bronze small caps style.
pub fn heading(ui: &mut Ui, text: &str) {
    ui.label(egui::RichText::new(text.to_uppercase()).color(pal::BRONZE).size(12.0).strong());
}

/// Big menu button (main menu / pause menu).
pub fn menu_button(ui: &mut Ui, text: &str, width: f32, enabled: bool) -> Response {
    menu_button_impl(ui, text, width, enabled, false)
}

/// Emphasised menu button (the main action of a screen).
pub fn menu_button_primary(ui: &mut Ui, text: &str, width: f32, enabled: bool) -> Response {
    menu_button_impl(ui, text, width, enabled, true)
}

fn menu_button_impl(ui: &mut Ui, text: &str, width: f32, enabled: bool, primary: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 40.0), if enabled { Sense::click() } else { Sense::hover() });
    // a primary button confirms; egui's click event carries this to the audio engine
    resp.widget_info(|| egui::WidgetInfo::labeled(if primary { egui::Role::DefaultButton } else { egui::Role::Button }, enabled, text));
    if enabled && resp.hovered() {
        crate::audio::hover(resp.id);
    }
    tag(ui.ctx(), text, rect);
    let p = ui.painter();
    let hovered = enabled && resp.hovered();
    let pressed = enabled && resp.is_pointer_button_down_on();
    let fill = if pressed {
        pal::BUTTON_ACTIVE
    } else if hovered {
        pal::BUTTON_HOVER
    } else if primary && enabled {
        Color32::from_rgb(78, 58, 30)
    } else {
        pal::BUTTON
    };
    let stroke = if hovered || (primary && enabled) { Stroke::new(if primary { 1.5 } else { 1.0 }, pal::GOLD) } else { Stroke::new(1.0, pal::BRONZE_DIM) };
    p.rect(rect, CornerRadius::same(4), fill, stroke, StrokeKind::Inside);
    // inner bevel
    p.line_segment([rect.left_top() + Vec2::new(4.0, 2.0), rect.right_top() + Vec2::new(-4.0, 2.0)], Stroke::new(1.0, Color32::from_white_alpha(18)));
    // ornaments
    for x in [rect.left() + 14.0, rect.right() - 14.0] {
        let c = Pos2::new(x, rect.center().y);
        p.add(Shape::convex_polygon(
            vec![c + Vec2::new(0.0, -4.0), c + Vec2::new(4.0, 0.0), c + Vec2::new(0.0, 4.0), c + Vec2::new(-4.0, 0.0)],
            if hovered { pal::GOLD } else { pal::BRONZE_DIM },
            Stroke::NONE,
        ));
    }
    let col = if !enabled {
        pal::TEXT_FAINT
    } else if hovered {
        Color32::WHITE
    } else {
        pal::TEXT
    };
    p.text(rect.center(), Align2::CENTER_CENTER, text, FontId::proportional(17.0), col);
    resp
}

/// Ornamental horizontal divider.
pub fn divider(ui: &mut Ui, width: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 10.0), Sense::hover());
    let p = ui.painter();
    let y = rect.center().y;
    p.line_segment([Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)], Stroke::new(1.0, pal::BRONZE_DARK));
    let c = rect.center();
    p.add(Shape::convex_polygon(vec![c + Vec2::new(0.0, -4.0), c + Vec2::new(6.0, 0.0), c + Vec2::new(0.0, 4.0), c + Vec2::new(-6.0, 0.0)], pal::BRONZE, Stroke::NONE));
}

// ---------------------------------------------------------------------------
// Glyphs for units, buildings and commands
// ---------------------------------------------------------------------------

/// Pictogram for a unit class, drawn in `c` inside `r`.
pub fn paint_unit_glyph(p: &Painter, r: Rect, class: UnitClass, c: Color32) {
    let w = 0.09;
    match class {
        UnitClass::Worker => {
            // hammer
            line(p, r, (0.3, 0.82), (0.62, 0.36), w, c);
            poly(p, r, &[(0.46, 0.2), (0.8, 0.44), (0.72, 0.56), (0.38, 0.32)], c);
        }
        UnitClass::Scholar => {
            poly(p, r, &[(0.16, 0.28), (0.48, 0.22), (0.48, 0.8), (0.16, 0.84)], c);
            poly(p, r, &[(0.52, 0.22), (0.84, 0.28), (0.84, 0.84), (0.52, 0.8)], mul(c, 0.8));
        }
        UnitClass::Caravan | UnitClass::Supply => {
            rect01(p, r, 0.16, 0.32, 0.84, 0.64, c);
            circ(p, r, (0.3, 0.72), 0.1, c);
            circ(p, r, (0.7, 0.72), 0.1, c);
            if class == UnitClass::Supply {
                line(p, r, (0.5, 0.36), (0.5, 0.6), 0.06, Color32::from_black_alpha(160));
                line(p, r, (0.38, 0.48), (0.62, 0.48), 0.06, Color32::from_black_alpha(160));
            } else {
                poly(p, r, &[(0.2, 0.32), (0.5, 0.14), (0.8, 0.32)], mul(c, 0.8));
            }
        }
        UnitClass::FishingBoat => {
            poly(p, r, &[(0.12, 0.6), (0.88, 0.6), (0.72, 0.8), (0.28, 0.8)], c);
            line(p, r, (0.5, 0.6), (0.5, 0.18), 0.05, c);
            poly(p, r, &[(0.54, 0.2), (0.78, 0.52), (0.54, 0.52)], mul(c, 0.85));
        }
        UnitClass::Scout => {
            // eye
            p.add(Shape::ellipse_filled(u(r, 0.5, 0.5), Vec2::new(0.38, 0.2) * r.width(), c));
            circ(p, r, (0.5, 0.5), 0.13, Color32::from_black_alpha(200));
            circ(p, r, (0.46, 0.46), 0.04, c);
        }
        UnitClass::Spy => {
            poly(p, r, &[(0.14, 0.38), (0.86, 0.38), (0.8, 0.62), (0.2, 0.62)], c);
            circ(p, r, (0.34, 0.5), 0.07, Color32::from_black_alpha(220));
            circ(p, r, (0.66, 0.5), 0.07, Color32::from_black_alpha(220));
        }
        UnitClass::Leader => {
            // crown
            poly(p, r, &[(0.16, 0.72), (0.84, 0.72), (0.84, 0.36), (0.16, 0.36)], c);
            poly(p, r, &[(0.16, 0.4), (0.28, 0.2), (0.4, 0.4)], c);
            poly(p, r, &[(0.38, 0.4), (0.5, 0.14), (0.62, 0.4)], c);
            poly(p, r, &[(0.6, 0.4), (0.72, 0.2), (0.84, 0.4)], c);
            circ(p, r, (0.5, 0.54), 0.07, Color32::from_black_alpha(160));
        }
        UnitClass::LightInfantry => {
            // dagger
            poly(p, r, &[(0.5, 0.12), (0.6, 0.6), (0.4, 0.6)], c);
            line(p, r, (0.3, 0.62), (0.7, 0.62), 0.07, c);
            line(p, r, (0.5, 0.62), (0.5, 0.86), 0.09, c);
        }
        UnitClass::HeavyInfantry => {
            // spear + shield
            line(p, r, (0.72, 0.9), (0.72, 0.22), 0.06, c);
            poly(p, r, &[(0.72, 0.08), (0.8, 0.26), (0.64, 0.26)], c);
            poly(p, r, &[(0.18, 0.3), (0.56, 0.3), (0.56, 0.6), (0.37, 0.84), (0.18, 0.6)], c);
            line(p, r, (0.37, 0.34), (0.37, 0.76), 0.04, Color32::from_black_alpha(140));
        }
        UnitClass::RangedInfantry => {
            // bow
            p.add(Shape::line(
                (0..=12)
                    .map(|i| {
                        let a = -1.2 + 2.4 * i as f32 / 12.0;
                        u(r, 0.36 + a.cos() * 0.34, 0.5 + a.sin() * 0.38)
                    })
                    .collect(),
                Stroke::new(0.08 * r.width(), c),
            ));
            line(p, r, (0.48, 0.15), (0.48, 0.85), 0.025, c);
            line(p, r, (0.18, 0.5), (0.86, 0.5), 0.04, c);
            poly(p, r, &[(0.9, 0.5), (0.78, 0.42), (0.78, 0.58)], c);
        }
        UnitClass::LightCavalry | UnitClass::HeavyCavalry | UnitClass::RangedCavalry => {
            // horseshoe
            p.add(Shape::line(
                (0..=14)
                    .map(|i| {
                        let a = std::f32::consts::PI * (0.05 + 0.9 * i as f32 / 14.0);
                        u(r, 0.5 + a.cos() * 0.3, 0.55 - a.sin() * 0.32)
                    })
                    .collect(),
                Stroke::new(0.14 * r.width(), c),
            ));
            if class == UnitClass::HeavyCavalry {
                rect01(p, r, 0.3, 0.72, 0.7, 0.82, c);
            }
            if class == UnitClass::RangedCavalry {
                line(p, r, (0.5, 0.86), (0.5, 0.4), 0.04, c);
                poly(p, r, &[(0.5, 0.3), (0.58, 0.44), (0.42, 0.44)], c);
            }
        }
        UnitClass::Siege => {
            circ(p, r, (0.32, 0.72), 0.13, c);
            circ(p, r, (0.7, 0.72), 0.13, c);
            rect01(p, r, 0.18, 0.5, 0.84, 0.6, c);
            line(p, r, (0.4, 0.55), (0.76, 0.18), 0.07, c);
            circ(p, r, (0.78, 0.18), 0.08, c);
        }
        UnitClass::Artillery => {
            circ(p, r, (0.38, 0.7), 0.16, c);
            line(p, r, (0.3, 0.66), (0.86, 0.34), 0.13, c);
            circ(p, r, (0.38, 0.7), 0.06, Color32::from_black_alpha(160));
        }
        UnitClass::AntiAir => {
            for x in [0.32f32, 0.68] {
                line(p, r, (x, 0.84), (x, 0.3), 0.07, c);
                poly(p, r, &[(x, 0.12), (x + 0.12, 0.32), (x - 0.12, 0.32)], c);
            }
        }
        UnitClass::Armor => {
            p.rect_filled(Rect::from_min_max(u(r, 0.1, 0.56), u(r, 0.9, 0.8)), CornerRadius::same((r.width() * 0.1) as u8), c);
            rect01(p, r, 0.3, 0.38, 0.66, 0.56, c);
            line(p, r, (0.6, 0.46), (0.94, 0.4), 0.06, c);
        }
        UnitClass::LightShip | UnitClass::HeavyShip | UnitClass::Submarine => {
            if class == UnitClass::Submarine {
                p.add(Shape::ellipse_filled(u(r, 0.5, 0.62), Vec2::new(0.4, 0.13) * r.width(), c));
                rect01(p, r, 0.42, 0.36, 0.58, 0.56, c);
            } else {
                poly(p, r, &[(0.06, 0.58), (0.94, 0.58), (0.78, 0.8), (0.2, 0.8)], c);
                if class == UnitClass::LightShip {
                    line(p, r, (0.5, 0.58), (0.5, 0.14), 0.05, c);
                    poly(p, r, &[(0.24, 0.2), (0.76, 0.2), (0.7, 0.5), (0.3, 0.5)], mul(c, 0.85));
                } else {
                    rect01(p, r, 0.24, 0.42, 0.44, 0.58, c);
                    rect01(p, r, 0.56, 0.42, 0.76, 0.58, c);
                    line(p, r, (0.44, 0.47), (0.56, 0.36), 0.05, c);
                    rect01(p, r, 0.44, 0.24, 0.56, 0.58, c);
                }
            }
        }
        UnitClass::Fighter | UnitClass::Bomber => {
            let k = if class == UnitClass::Bomber { 1.0 } else { 0.8 };
            poly(p, r, &[(0.5, 0.1), (0.58, 0.3), (0.58, 0.86), (0.42, 0.86), (0.42, 0.3)], c);
            poly(p, r, &[(0.5, 0.36), (0.5 + 0.42 * k, 0.6), (0.5 + 0.42 * k, 0.66), (0.5, 0.56)], c);
            poly(p, r, &[(0.5, 0.36), (0.5, 0.56), (0.5 - 0.42 * k, 0.66), (0.5 - 0.42 * k, 0.6)], c);
            poly(p, r, &[(0.5, 0.74), (0.7, 0.86), (0.3, 0.86)], c);
        }
        UnitClass::Helicopter => {
            p.add(Shape::ellipse_filled(u(r, 0.42, 0.56), Vec2::new(0.22, 0.14) * r.width(), c));
            line(p, r, (0.6, 0.54), (0.92, 0.46), 0.06, c);
            line(p, r, (0.12, 0.3), (0.76, 0.3), 0.05, c);
            line(p, r, (0.44, 0.3), (0.44, 0.44), 0.05, c);
        }
    }
}

/// Pictogram for a building, chosen from its id/model key, falling back to its category.
pub fn paint_building_glyph(p: &Painter, r: Rect, b: &BuildingDef, c: Color32) {
    let key = if b.model.is_empty() { b.id.as_str() } else { b.model.as_str() };
    let has = |s: &str| key.contains(s) || b.id.contains(s);
    let dark = Color32::from_black_alpha(150);
    if b.category == BuildingCategory::Wonder || has("wonder") {
        poly(p, r, &[(0.5, 0.12), (0.9, 0.84), (0.1, 0.84)], c);
        line(p, r, (0.3, 0.5), (0.7, 0.5), 0.04, dark);
        line(p, r, (0.2, 0.68), (0.8, 0.68), 0.04, dark);
    } else if b.is_city || has("city") {
        poly(p, r, &[(0.1, 0.46), (0.5, 0.14), (0.9, 0.46)], c);
        rect01(p, r, 0.18, 0.46, 0.82, 0.86, c);
        rect01(p, r, 0.42, 0.6, 0.58, 0.86, dark);
    } else if has("farm") {
        for k in 0..4 {
            let y = 0.24 + k as f32 * 0.17;
            line(p, r, (0.12, y + 0.08), (0.88, y - 0.04), 0.08, c);
        }
    } else if has("lumber") {
        poly(p, r, &[(0.5, 0.1), (0.78, 0.56), (0.22, 0.56)], c);
        rect01(p, r, 0.44, 0.56, 0.56, 0.88, c);
    } else if has("mine") || has("well") || has("oil") {
        if has("well") || has("oil") {
            poly(p, r, &[(0.5, 0.1), (0.76, 0.86), (0.24, 0.86)], c);
            poly(p, r, &[(0.5, 0.3), (0.62, 0.74), (0.38, 0.74)], dark);
        } else {
            line(p, r, (0.24, 0.86), (0.7, 0.3), 0.08, c);
            p.add(Shape::line(
                (0..=10)
                    .map(|i| {
                        let a = std::f32::consts::PI * (0.15 + 0.7 * i as f32 / 10.0);
                        u(r, 0.6 + a.cos() * 0.34, 0.46 - a.sin() * 0.26)
                    })
                    .collect(),
                Stroke::new(0.09 * r.width(), c),
            ));
        }
    } else if has("academy") || has("library") || has("university") {
        poly(p, r, &[(0.14, 0.28), (0.48, 0.22), (0.48, 0.82), (0.14, 0.86)], c);
        poly(p, r, &[(0.52, 0.22), (0.86, 0.28), (0.86, 0.86), (0.52, 0.82)], mul(c, 0.8));
    } else if has("market") {
        line(p, r, (0.5, 0.14), (0.5, 0.84), 0.06, c);
        line(p, r, (0.18, 0.3), (0.82, 0.3), 0.06, c);
        poly(p, r, &[(0.08, 0.58), (0.36, 0.58), (0.22, 0.32)], c);
        poly(p, r, &[(0.64, 0.58), (0.92, 0.58), (0.78, 0.32)], c);
        rect01(p, r, 0.3, 0.82, 0.7, 0.9, c);
    } else if has("barracks") {
        line(p, r, (0.2, 0.2), (0.8, 0.8), 0.08, c);
        line(p, r, (0.8, 0.2), (0.2, 0.8), 0.08, c);
        line(p, r, (0.12, 0.66), (0.34, 0.88), 0.08, c);
        line(p, r, (0.88, 0.66), (0.66, 0.88), 0.08, c);
    } else if has("range") || has("archery") {
        paint_unit_glyph(p, r, UnitClass::RangedInfantry, c);
    } else if has("stable") {
        paint_unit_glyph(p, r, UnitClass::LightCavalry, c);
    } else if has("workshop") || has("factory") {
        circ(p, r, (0.5, 0.5), 0.3, c);
        for k in 0..8 {
            let a = k as f32 * std::f32::consts::TAU / 8.0;
            line(p, r, (0.5 + a.cos() * 0.26, 0.5 + a.sin() * 0.26), (0.5 + a.cos() * 0.42, 0.5 + a.sin() * 0.42), 0.12, c);
        }
        circ(p, r, (0.5, 0.5), 0.12, dark);
    } else if has("dock") || has("harbor") || has("port") {
        // anchor
        line(p, r, (0.5, 0.2), (0.5, 0.84), 0.08, c);
        ring(p, r, (0.5, 0.17), 0.08, 0.05, c);
        line(p, r, (0.32, 0.36), (0.68, 0.36), 0.07, c);
        p.add(Shape::line(
            (0..=12)
                .map(|i| {
                    let a = std::f32::consts::PI * (0.1 + 0.8 * i as f32 / 12.0);
                    u(r, 0.5 + a.cos() * 0.32, 0.56 + a.sin() * 0.28)
                })
                .collect(),
            Stroke::new(0.08 * r.width(), c),
        ));
    } else if has("tower") {
        rect01(p, r, 0.32, 0.3, 0.68, 0.88, c);
        for k in 0..3 {
            let x = 0.28 + k as f32 * 0.16;
            rect01(p, r, x, 0.16, x + 0.12, 0.3, c);
        }
        rect01(p, r, 0.45, 0.46, 0.55, 0.58, dark);
    } else if has("fort") || has("castle") {
        rect01(p, r, 0.1, 0.42, 0.9, 0.88, c);
        for k in 0..5 {
            let x = 0.1 + k as f32 * 0.17;
            rect01(p, r, x, 0.3, x + 0.1, 0.42, c);
        }
        rect01(p, r, 0.4, 0.62, 0.6, 0.88, dark);
    } else if b.government_seat || has("capitol") || has("palace") {
        p.add(Shape::line(
            (0..=12)
                .map(|i| {
                    let a = std::f32::consts::PI * i as f32 / 12.0;
                    u(r, 0.5 + a.cos() * 0.26, 0.42 - a.sin() * 0.24)
                })
                .collect(),
            Stroke::new(0.06 * r.width(), c),
        ));
        poly(p, r, &[(0.24, 0.42), (0.5, 0.18), (0.76, 0.42)], c);
        for k in 0..4 {
            let x = 0.2 + k as f32 * 0.19;
            rect01(p, r, x, 0.46, x + 0.07, 0.8, c);
        }
        rect01(p, r, 0.12, 0.8, 0.88, 0.88, c);
    } else {
        match b.category {
            BuildingCategory::Military => paint_unit_glyph(p, r, UnitClass::HeavyInfantry, c),
            BuildingCategory::Research => paint_res_icon(p, r, Resource::Knowledge),
            BuildingCategory::Economy => paint_res_icon(p, r, Resource::Gold),
            _ => {
                poly(p, r, &[(0.14, 0.46), (0.5, 0.18), (0.86, 0.46)], c);
                rect01(p, r, 0.22, 0.46, 0.78, 0.84, c);
            }
        }
    }
}

/// Glyphs for generic commands on the command card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CmdGlyph {
    Stop,
    AttackMove,
    Patrol,
    Explore,
    Aggressive,
    Defensive,
    StandGround,
    Passive,
    Garrison,
    Ungarrison,
    Delete,
    Rally,
    Market,
    Government,
    Era,
    Research,
    Upgrade,
    Ability,
}

pub fn paint_cmd_glyph(p: &Painter, r: Rect, g: CmdGlyph, c: Color32) {
    let dark = Color32::from_black_alpha(160);
    match g {
        CmdGlyph::Stop => {
            p.rect_filled(Rect::from_min_max(u(r, 0.24, 0.24), u(r, 0.76, 0.76)), CornerRadius::same((r.width() * 0.06) as u8), c);
        }
        CmdGlyph::AttackMove => {
            line(p, r, (0.2, 0.8), (0.66, 0.34), 0.08, c);
            poly(p, r, &[(0.84, 0.16), (0.76, 0.46), (0.54, 0.24)], c);
            line(p, r, (0.18, 0.56), (0.44, 0.82), 0.08, c);
        }
        CmdGlyph::Patrol => {
            p.add(Shape::line(
                (0..=16)
                    .map(|i| {
                        let a = 0.4 + 5.0 * i as f32 / 16.0;
                        u(r, 0.5 + a.cos() * 0.3, 0.5 + a.sin() * 0.3)
                    })
                    .collect(),
                Stroke::new(0.08 * r.width(), c),
            ));
            poly(p, r, &[(0.84, 0.36), (0.66, 0.34), (0.8, 0.54)], c);
        }
        CmdGlyph::Explore => {
            // compass: a ring and a needle swung off north
            ring(p, r, (0.5, 0.5), 0.36, 0.07, c);
            let (sa, ca) = (0.6f32.sin(), 0.6f32.cos());
            let tip = |k: f32| (0.5 + sa * k, 0.5 - ca * k);
            let side = |k: f32| (0.5 + ca * k, 0.5 + sa * k);
            poly(p, r, &[tip(0.3), side(0.09), side(-0.09)], pal::GOLD);
            poly(p, r, &[side(-0.09), side(0.09), tip(-0.3)], c);
            circ(p, r, (0.5, 0.5), 0.045, dark);
        }
        CmdGlyph::Aggressive => {
            line(p, r, (0.5, 0.86), (0.5, 0.3), 0.09, c);
            poly(p, r, &[(0.5, 0.1), (0.62, 0.32), (0.38, 0.32)], c);
            line(p, r, (0.3, 0.68), (0.7, 0.68), 0.08, c);
        }
        CmdGlyph::Defensive => {
            poly(p, r, &[(0.2, 0.2), (0.8, 0.2), (0.8, 0.52), (0.5, 0.88), (0.2, 0.52)], c);
            poly(p, r, &[(0.34, 0.3), (0.66, 0.3), (0.66, 0.5), (0.5, 0.72), (0.34, 0.5)], dark);
        }
        CmdGlyph::StandGround => {
            line(p, r, (0.3, 0.88), (0.3, 0.12), 0.07, c);
            poly(p, r, &[(0.33, 0.14), (0.82, 0.3), (0.33, 0.48)], c);
            line(p, r, (0.14, 0.88), (0.6, 0.88), 0.07, c);
        }
        CmdGlyph::Passive => {
            line(p, r, (0.3, 0.88), (0.3, 0.12), 0.07, c);
            poly(p, r, &[(0.33, 0.14), (0.8, 0.14), (0.8, 0.46), (0.33, 0.46)], Color32::from_rgb(236, 236, 230));
        }
        CmdGlyph::Garrison | CmdGlyph::Ungarrison => {
            poly(p, r, &[(0.1, 0.44), (0.42, 0.18), (0.74, 0.44)], c);
            rect01(p, r, 0.16, 0.44, 0.68, 0.86, c);
            let (a, b) = if g == CmdGlyph::Garrison { ((0.96, 0.66), (0.5, 0.66)) } else { ((0.44, 0.66), (0.94, 0.66)) };
            line(p, r, a, b, 0.08, pal::GOLD);
            let tip = b;
            let d = if g == CmdGlyph::Garrison { 1.0 } else { -1.0 };
            poly(p, r, &[(tip.0 - 0.02 * d, tip.1), (tip.0 + 0.14 * d, tip.1 - 0.12), (tip.0 + 0.14 * d, tip.1 + 0.12)], pal::GOLD);
        }
        CmdGlyph::Delete => {
            line(p, r, (0.24, 0.24), (0.76, 0.76), 0.12, pal::RED);
            line(p, r, (0.76, 0.24), (0.24, 0.76), 0.12, pal::RED);
        }
        CmdGlyph::Rally => {
            line(p, r, (0.32, 0.88), (0.32, 0.12), 0.07, c);
            poly(p, r, &[(0.35, 0.14), (0.84, 0.26), (0.35, 0.42)], pal::GOLD);
        }
        CmdGlyph::Market => paint_res_icon(p, r, Resource::Gold),
        CmdGlyph::Government => {
            poly(p, r, &[(0.14, 0.36), (0.5, 0.12), (0.86, 0.36)], c);
            for k in 0..4 {
                let x = 0.18 + k as f32 * 0.19;
                rect01(p, r, x, 0.4, x + 0.08, 0.78, c);
            }
            rect01(p, r, 0.1, 0.8, 0.9, 0.88, c);
        }
        CmdGlyph::Era => {
            // rising sun
            circ(p, r, (0.5, 0.66), 0.24, pal::GOLD);
            for k in 0..7 {
                let a = std::f32::consts::PI * (1.0 + k as f32 / 6.0);
                line(p, r, (0.5 + a.cos() * 0.32, 0.66 + a.sin() * 0.32), (0.5 + a.cos() * 0.44, 0.66 + a.sin() * 0.44), 0.06, pal::GOLD);
            }
            rect01(p, r, 0.08, 0.66, 0.92, 0.9, Color32::from_rgb(40, 32, 24));
            line(p, r, (0.08, 0.67), (0.92, 0.67), 0.04, c);
        }
        CmdGlyph::Research => {
            // flask
            poly(p, r, &[(0.42, 0.14), (0.58, 0.14), (0.58, 0.4), (0.82, 0.84), (0.18, 0.84), (0.42, 0.4)], c);
            poly(p, r, &[(0.3, 0.64), (0.7, 0.64), (0.78, 0.8), (0.22, 0.8)], Color32::from_rgb(100, 180, 230));
        }
        CmdGlyph::Upgrade => {
            poly(p, r, &[(0.5, 0.12), (0.86, 0.5), (0.64, 0.5), (0.64, 0.86), (0.36, 0.86), (0.36, 0.5), (0.14, 0.5)], pal::GOLD);
        }
        CmdGlyph::Ability => {
            // star burst
            let pts: Vec<(f32, f32)> = (0..10)
                .map(|i| {
                    let a = i as f32 * std::f32::consts::TAU / 10.0 - std::f32::consts::FRAC_PI_2;
                    let rad = if i % 2 == 0 { 0.42 } else { 0.18 };
                    (0.5 + a.cos() * rad, 0.5 + a.sin() * rad)
                })
                .collect();
            for i in 0..10 {
                let a = pts[i];
                let b = pts[(i + 1) % 10];
                poly(p, r, &[(0.5, 0.5), a, b], pal::GOLD);
            }
        }
    }
}

/// Portrait swatch: rounded square in player colour with the class glyph.
pub fn paint_portrait(p: &Painter, r: Rect, team_color: Color32, draw: impl FnOnce(&Painter, Rect)) {
    p.rect_filled(r, CornerRadius::same(4), mul(team_color, 0.35));
    let mut top = r;
    top.max.y = r.center().y;
    p.rect_filled(top, CornerRadius { nw: 4, ne: 4, sw: 0, se: 0 }, Color32::from_white_alpha(10));
    p.rect_stroke(r, CornerRadius::same(4), Stroke::new(1.5, mul(team_color, 0.9)), StrokeKind::Inside);
    draw(p, r.shrink(r.width() * 0.16));
}

/// Format a duration in seconds as m:ss.
pub fn fmt_secs(s: f32) -> String {
    let s = s.max(0.0).round() as u32;
    if s >= 60 {
        format!("{}:{:02}", s / 60, s % 60)
    } else {
        format!("{s}s")
    }
}

pub fn roman(n: u8) -> &'static str {
    ["0", "I", "II", "III", "IV", "V", "VI", "VII", "VIII", "IX", "X"].get(n as usize).copied().unwrap_or("?")
}
