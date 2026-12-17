//! Look: dark, cards with rounded corners, turquoise accent (like CompareCraft and LabPower).
use eframe::egui::{self, Color32, CornerRadius, Margin, Stroke};

// Strong contrast: deep background, cards clearly set apart, bright text.
pub const BG: Color32 = Color32::from_rgb(13, 14, 18);
pub const PANEL: Color32 = Color32::from_rgb(20, 22, 27);
pub const CARD: Color32 = Color32::from_rgb(28, 31, 38);
pub const BORDER: Color32 = Color32::from_rgb(62, 68, 80);
pub const ACCENT: Color32 = Color32::from_rgb(32, 201, 172);
pub const MUTED: Color32 = Color32::from_rgb(170, 176, 188);
/// Normal text (the egui default is a dull grey 140).
pub const TEXT: Color32 = Color32::from_rgb(232, 235, 240);
/// Background of the log console.
pub const CONSOLE: Color32 = Color32::from_rgb(9, 10, 13);
pub const BLUE: Color32 = Color32::from_rgb(77, 150, 255);

pub fn apply(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = PANEL;
    v.extreme_bg_color = CONSOLE;
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    v.widgets.hovered.fg_stroke = Stroke::new(1.5_f32, Color32::WHITE);
    v.widgets.active.fg_stroke = Stroke::new(1.5_f32, Color32::WHITE);
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER);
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
    v.widgets.inactive.bg_fill = Color32::from_rgb(44, 48, 58);
    v.widgets.inactive.weak_bg_fill = Color32::from_rgb(44, 48, 58);
    v.widgets.hovered.bg_fill = Color32::from_rgb(58, 63, 76);
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(58, 63, 76);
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

/// Primary button in the accent colour; grey when disabled, so it never looks active.
pub fn primary_button(ui: &mut egui::Ui, enabled: bool, text: &str) -> egui::Response {
    let (fill, fg) = if enabled { (ACCENT, Color32::from_rgb(8, 30, 26)) } else { (Color32::from_rgb(40, 44, 52), Color32::from_rgb(110, 116, 128)) };
    ui.add_enabled(enabled, egui::Button::new(egui::RichText::new(text).strong().color(fg)).fill(fill).min_size(egui::vec2(120.0, 30.0)))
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

/// A quiet `action_button` (not the next step).
pub fn action_button_quiet(ui: &mut egui::Ui, enabled: bool, text: &str) -> egui::Response {
    action_button(ui, enabled, false, text)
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

/// Small slide switch (36 × 20) for settings rows; painted only, the row handles the click.
fn mini_switch(ui: &egui::Ui, rect: egui::Rect, on: bool, enabled: bool, id: egui::Id) {
    let t = ui.ctx().animate_bool(id, on);
    let track = if on { ACCENT } else { Color32::from_rgb(64, 69, 80) };
    let track = if enabled { track } else { track.gamma_multiply(0.4) };
    ui.painter().rect_filled(rect, rect.height() / 2.0, track);
    let r = rect.height() / 2.0 - 3.0;
    let x = egui::lerp(rect.left() + r + 3.0..=rect.right() - r - 3.0, t);
    ui.painter().circle_filled(egui::pos2(x, rect.center().y), r, if enabled { Color32::WHITE } else { Color32::from_gray(150) });
}

/// Settings row: title and a muted description on the left, a switch on the right; the whole row
/// is clickable and lights up on hover. `on = None` shows a fixed "always" tag instead of a switch.
pub fn option_row(ui: &mut egui::Ui, on: Option<&mut bool>, title: &str, desc: &str, enabled: bool, always: &str) -> egui::Response {
    let w = ui.available_width();
    let pad = egui::vec2(12.0, 9.0);
    let text_w = w - 2.0 * pad.x - 56.0;
    let col = |c: Color32| if enabled { c } else { c.gamma_multiply(0.45) };
    let g_title = ui.painter().layout(title.to_string(), egui::FontId::proportional(14.5), col(Color32::from_gray(235)), text_w);
    let g_desc = (!desc.is_empty()).then(|| ui.painter().layout(desc.to_string(), egui::FontId::proportional(12.5), col(MUTED), text_w));
    let h = pad.y * 2.0 + g_title.size().y + g_desc.as_ref().map(|g| g.size().y + 2.0).unwrap_or(0.0);
    let sense = if enabled && on.is_some() { egui::Sense::click() } else { egui::Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, h), sense);
    if resp.hovered() && enabled && on.is_some() {
        ui.painter().rect_filled(rect, 8.0, Color32::from_white_alpha(6));
    }
    let mut y = rect.top() + pad.y;
    ui.painter().galley(egui::pos2(rect.left() + pad.x, y), g_title.clone(), Color32::WHITE);
    y += g_title.size().y + 2.0;
    if let Some(g) = g_desc {
        ui.painter().galley(egui::pos2(rect.left() + pad.x, y), g, Color32::WHITE);
    }
    let sw = egui::Rect::from_center_size(egui::pos2(rect.right() - pad.x - 18.0, rect.center().y), egui::vec2(36.0, 20.0));
    match on {
        Some(on) => {
            if resp.clicked() {
                *on = !*on;
            }
            mini_switch(ui, sw, *on, enabled, resp.id.with("sw"));
        }
        None => {
            ui.painter().text(egui::pos2(rect.right() - pad.x, rect.center().y), egui::Align2::RIGHT_CENTER, always, egui::FontId::proportional(12.0), MUTED);
        }
    }
    if enabled && sense == egui::Sense::click() {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    }
}

/// Group of settings rows in a framed box with a small heading above it.
pub fn section<R>(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.label(egui::RichText::new(title.to_uppercase()).size(11.0).strong().color(MUTED));
    ui.add_space(4.0);
    egui::Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(4))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;
            add(ui)
        })
        .inner
}

/// Thin divider between rows of a section.
pub fn row_divider(ui: &mut egui::Ui) {
    let (r, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 1.0), egui::Sense::hover());
    ui.painter().hline(r.left() + 12.0..=r.right() - 12.0, r.center().y, Stroke::new(1.0_f32, BORDER));
}

/// Segmented control: one choice out of a few, the chosen segment filled in the accent colour.
pub fn segmented<T: PartialEq + Copy>(ui: &mut egui::Ui, value: &mut T, options: &[(T, &str)], enabled: bool) {
    let seg_w = 96.0;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(seg_w * options.len() as f32, 30.0), egui::Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 8.0, Color32::from_rgb(24, 26, 31));
    p.rect_stroke(rect, 8.0, Stroke::new(1.0_f32, BORDER), egui::StrokeKind::Inside);
    for (k, (v, name)) in options.iter().enumerate() {
        let r = egui::Rect::from_min_size(rect.min + egui::vec2(seg_w * k as f32, 0.0), egui::vec2(seg_w, 30.0)).shrink(3.0);
        let resp = ui.interact(r, ui.id().with(("seg", k)), if enabled { egui::Sense::click() } else { egui::Sense::hover() });
        let chosen = *value == *v;
        if chosen {
            ui.painter().rect_filled(r, 6.0, if enabled { ACCENT } else { ACCENT.gamma_multiply(0.35) });
        } else if resp.hovered() && enabled {
            ui.painter().rect_filled(r, 6.0, Color32::from_white_alpha(10));
        }
        let col = if chosen { Color32::from_rgb(8, 30, 26) } else if enabled { Color32::from_gray(210) } else { Color32::from_gray(110) };
        ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, *name, egui::FontId::proportional(13.5), col);
        if resp.clicked() {
            *value = *v;
        }
    }
}
