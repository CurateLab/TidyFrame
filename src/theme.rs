//! Look: dark, cards with rounded corners, turquoise accent (like CompareCraft and LabPower).
use eframe::egui::{self, Color32, CornerRadius, Margin, Stroke};

pub const BG: Color32 = Color32::from_rgb(22, 24, 29);
pub const PANEL: Color32 = Color32::from_rgb(28, 30, 36);
pub const CARD: Color32 = Color32::from_rgb(33, 36, 43);
pub const BORDER: Color32 = Color32::from_rgb(50, 54, 63);
pub const ACCENT: Color32 = Color32::from_rgb(32, 201, 172);
pub const MUTED: Color32 = Color32::from_rgb(140, 146, 158);
pub const BLUE: Color32 = Color32::from_rgb(77, 150, 255);

pub fn apply(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = PANEL;
    v.extreme_bg_color = Color32::from_rgb(16, 18, 22);
    v.faint_bg_color = CARD;
    v.selection.bg_fill = ACCENT.gamma_multiply(0.55);
    v.selection.stroke = Stroke::new(1.0_f32, ACCENT);
    v.hyperlink_color = ACCENT;
    let r = CornerRadius::same(8);
    for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.corner_radius = r;
    }
    v.widgets.noninteractive.bg_fill = CARD;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    v.widgets.inactive.bg_fill = Color32::from_rgb(42, 45, 53);
    v.widgets.inactive.weak_bg_fill = Color32::from_rgb(42, 45, 53);
    v.widgets.hovered.bg_fill = Color32::from_rgb(52, 56, 66);
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(52, 56, 66);
    v.widgets.active.bg_fill = ACCENT.gamma_multiply(0.6);
    ctx.set_visuals(v);
    let mut s = (*ctx.style()).clone();
    s.spacing.item_spacing = egui::vec2(10.0, 8.0);
    s.spacing.button_padding = egui::vec2(12.0, 6.0);
    s.spacing.slider_width = 160.0;
    ctx.set_style(s);
}

/// Card with a heading.
pub fn card<R>(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(egui::RichText::new(title.to_uppercase()).small().color(MUTED).strong());
            ui.add_space(4.0);
            add(ui)
        })
        .inner
}

/// Primary button in the accent colour.
pub fn primary_button(ui: &mut egui::Ui, enabled: bool, text: &str) -> egui::Response {
    ui.add_enabled(
        enabled,
        egui::Button::new(egui::RichText::new(text).strong().color(Color32::from_rgb(8, 30, 26))).fill(ACCENT).min_size(egui::vec2(120.0, 30.0)),
    )
}

/// Status indicator: coloured dot with text.
pub fn pill(ui: &mut egui::Ui, color: Color32, text: &str) {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
        ui.painter().circle_filled(rect.center(), 5.0, color);
        ui.label(egui::RichText::new(text).color(MUTED));
    });
}
