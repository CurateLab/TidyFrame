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

/// One size for every action button. `next` highlights the step the user should take now;
/// a disabled button is always quiet, so it never looks clickable.
pub fn action_button(ui: &mut egui::Ui, enabled: bool, next: bool, text: &str) -> egui::Response {
    let b = if next && enabled {
        egui::Button::new(egui::RichText::new(text).strong().color(Color32::from_rgb(8, 30, 26))).fill(ACCENT)
    } else {
        egui::Button::new(egui::RichText::new(text).strong()).fill(Color32::from_rgb(44, 48, 57)).stroke(Stroke::new(1.0_f32, BORDER))
    };
    ui.add_enabled(enabled, b.min_size(egui::vec2(150.0, 30.0)))
}

/// Large on/off slide switch with a label and ON/OFF text; the whole row is clickable.
pub fn switch(ui: &mut egui::Ui, on: &mut bool, label: &str, on_text: &str, off_text: &str) -> egui::Response {
    let resp = ui
        .horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(52.0, 28.0), egui::Sense::hover());
            let t = ui.ctx().animate_bool(ui.id().with("switch"), *on);
            let track = if *on { ACCENT } else { Color32::from_rgb(70, 75, 86) };
            ui.painter().rect_filled(rect, 14.0, track);
            let x = egui::lerp(rect.left() + 14.0..=rect.right() - 14.0, t);
            ui.painter().circle_filled(egui::pos2(x, rect.center().y), 11.0, Color32::WHITE);
            ui.label(egui::RichText::new(label).strong().size(15.0));
            let (txt, col) = if *on { (on_text, ACCENT) } else { (off_text, MUTED) };
            ui.label(egui::RichText::new(txt).strong().size(15.0).color(col));
        })
        .response;
    let resp = ui.interact(resp.rect, resp.id.with("click"), egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    if resp.clicked() {
        *on = !*on;
    }
    resp
}

/// Status badge: a filled, coloured label that stands out (e.g. "Analysis done – nothing moved yet").
pub fn badge(ui: &mut egui::Ui, color: Color32, text: &str) -> egui::Response {
    egui::Frame::new()
        .fill(color.gamma_multiply(0.18))
        .stroke(egui::Stroke::new(1.0_f32, color))
        .corner_radius(egui::CornerRadius::same(12))
        .inner_margin(egui::Margin::symmetric(10, 3))
        .show(ui, |ui| ui.label(egui::RichText::new(text).strong().color(color)))
        .response
}

/// Small square button with a painted folder symbol.
pub fn folder_button(ui: &mut egui::Ui, enabled: bool, tip: &str) -> egui::Response {
    let sense = if enabled { egui::Sense::click() } else { egui::Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(30.0, 26.0), sense);
    let resp = if enabled { resp.on_hover_cursor(egui::CursorIcon::PointingHand) } else { resp }.on_hover_text(tip);
    let col = if !enabled {
        Color32::from_gray(85)
    } else if resp.hovered() {
        ACCENT
    } else {
        Color32::from_rgb(200, 170, 90)
    };
    let p = ui.painter();
    p.rect_filled(rect, 6.0, if resp.hovered() { Color32::from_rgb(52, 58, 68) } else { Color32::from_rgb(40, 44, 52) });
    let c = rect.center();
    p.rect_filled(egui::Rect::from_min_size(egui::pos2(c.x - 9.0, c.y - 7.0), egui::vec2(8.0, 4.0)), 1.5, col);
    p.rect_filled(egui::Rect::from_min_size(egui::pos2(c.x - 9.0, c.y - 4.0), egui::vec2(18.0, 11.0)), 2.0, col);
    resp
}

/// Status indicator: coloured dot with text.
pub fn pill(ui: &mut egui::Ui, color: Color32, text: &str) {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
        ui.painter().circle_filled(rect.center(), 5.0, color);
        ui.label(egui::RichText::new(text).color(MUTED));
    });
}
