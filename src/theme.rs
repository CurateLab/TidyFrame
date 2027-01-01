//! Look: cards with rounded corners in one of seventeen colour themes, light or dark.
use crate::palette::{self, Mode};
use eframe::egui::{self, Color32, CornerRadius, Margin, Stroke};

fn rgb(c: u32) -> Color32 {
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

/// Between two colours: 0 = the first, 1 = the second.
fn mix(a: u32, b: u32, share: f32) -> Color32 {
    rgb(a).lerp_to_gamma(rgb(b), share)
}

/// Uses a theme from now on, for the title bar too.
pub fn choose(ctx: &egui::Context, mode: Mode, id: &str) {
    let dark = match mode {
        Mode::Light => false,
        Mode::Dark => true,
        Mode::System => ctx.system_theme() == Some(egui::Theme::Dark),
    };
    palette::choose(id, dark);
    let (wish, bar) = match mode {
        Mode::Light => (egui::ThemePreference::Light, egui::SystemTheme::Light),
        Mode::Dark => (egui::ThemePreference::Dark, egui::SystemTheme::Dark),
        Mode::System => (egui::ThemePreference::System, egui::SystemTheme::SystemDefault),
    };
    ctx.set_theme(wish);
    ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(bar));
    apply(ctx);
}

/// Every frame: with "like Windows" take over a change of Windows.
pub fn follow(ctx: &egui::Context, mode: Mode, id: &str) {
    if mode == Mode::System && (ctx.system_theme() == Some(egui::Theme::Dark)) != palette::is_dark() {
        choose(ctx, mode, id);
    }
}

#[rustfmt::skip]
mod colours {
    use super::*;
    pub fn bg() -> Color32 { rgb(palette::bg()) }
    pub fn panel() -> Color32 { rgb(palette::header()) }
    pub fn surface() -> Color32 { rgb(palette::surface()) }
    pub fn border() -> Color32 { rgb(palette::line()) }
    /// Normal text.
    pub fn ink() -> Color32 { rgb(palette::text()) }
    pub fn muted() -> Color32 { rgb(palette::muted()) }
    /// Disabled text and symbols.
    pub fn faint() -> Color32 { mix(palette::surface(), palette::muted(), 0.6) }
    pub fn accent() -> Color32 { rgb(palette::accent()) }
    pub fn on_accent() -> Color32 { rgb(palette::on_accent()) }
    /// Background of the log console.
    pub fn console() -> Color32 { rgb(palette::input()) }
    pub fn button() -> Color32 { mix(palette::surface2(), palette::line(), 0.3) }
    pub fn hover() -> Color32 { mix(palette::surface2(), palette::line(), 0.9) }
    /// A switch that is off.
    pub fn off() -> Color32 { mix(palette::surface2(), palette::muted(), 0.4) }
    pub fn blue() -> Color32 { rgb(palette::blue()) }
    pub fn amber() -> Color32 { rgb(palette::amber()) }
    pub fn ok() -> Color32 { rgb(palette::ok()) }
    pub fn danger() -> Color32 { rgb(palette::danger()) }
    pub fn violet() -> Color32 { rgb(if palette::is_dark() { 0xBE8CF0 } else { 0x7A3FB5 }) }
    /// Lines of the load chart: CPU, RAM, GPU and GPU memory.
    pub fn series(i: usize) -> Color32 { [accent(), amber(), blue(), violet()][i] }
}
pub use colours::*;

/// What the user chose under "Design", kept in `%APPDATA%\TidyFrame\appearance.json`.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Look {
    /// "light" (default), "dark" or "system" (like Windows).
    pub mode: String,
    /// Id of the colour theme.
    pub colors: String,
}

impl Default for Look {
    fn default() -> Self {
        Look { mode: palette::DEFAULT_MODE.id().into(), colors: palette::DEFAULT_ID.into() }
    }
}

impl Look {
    fn file() -> Option<std::path::PathBuf> {
        let base = std::env::var_os("APPDATA").map(std::path::PathBuf::from);
        let base = base.or_else(|| std::env::var_os("HOME").map(|h| std::path::Path::new(&h).join(".config")))?;
        Some(base.join("TidyFrame").join("appearance.json"))
    }

    pub fn load() -> Look {
        Self::file().and_then(|f| std::fs::read(f).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub fn save(&self) {
        let Some(f) = Self::file() else { return };
        if let (Some(dir), Ok(b)) = (f.parent(), serde_json::to_vec_pretty(self)) {
            let _ = std::fs::create_dir_all(dir);
            let _ = std::fs::write(f, b);
        }
    }

    pub fn use_it(&self, ctx: &egui::Context) {
        choose(ctx, Mode::from_id(&self.mode), &self.colors);
    }

    pub fn follow_windows(&self, ctx: &egui::Context) {
        follow(ctx, Mode::from_id(&self.mode), &self.colors);
    }

    /// Choice of light or dark and of the theme; `name` gives the text for German and English.
    pub fn menu(&mut self, ui: &mut egui::Ui, name: impl Fn(&'static str, &'static str) -> &'static str) {
        let (mut mode, mut colors) = (Mode::from_id(&self.mode), palette::index(&self.colors));
        let before = (mode, colors);
        ui.horizontal(|ui| {
            for m in Mode::ALL {
                let text = match m {
                    Mode::Light => name("Hell", "Light"),
                    Mode::Dark => name("Dunkel", "Dark"),
                    Mode::System => name("Wie Windows", "Like Windows"),
                };
                if design_mark(ui, mode == m, text).clicked() {
                    mode = m;
                }
            }
        });
        ui.separator();
        // Two columns: one would be higher than a small window.
        let half = palette::ALL.len().div_ceil(2);
        egui::Grid::new("designs").num_columns(2).spacing([18.0, 4.0]).show(ui, |ui| {
            for (i, p) in (0..half).flat_map(|i| [i, i + half]).filter_map(|i| Some((i, palette::ALL.get(i)?))) {
                let german = match p.id {
                    "graphit" => "Graphit",
                    "messgeraet" => "Messgerät",
                    "stahlblau" => "Stahlblau",
                    "monochrom" => "Monochrom",
                    "arctic" => "Arktis",
                    "harbor" => "Hafen",
                    "mint" => "Minze",
                    "blue" => "Blau",
                    "coral" => "Koralle",
                    "plum" => "Pflaume",
                    _ => p.name,
                };
                if design_mark(ui, colors == i, name(german, p.name)).clicked() {
                    colors = i;
                }
                if i >= half {
                    ui.end_row();
                }
            }
        });
        ui.separator();
        if design_next(ui, name("Nächstes Design", "Next design")).clicked() {
            colors = (colors + 1) % palette::ALL.len();
        }
        if before != (mode, colors) {
            self.mode = mode.id().into();
            self.colors = palette::ALL[colors].id.into();
            self.use_it(ui.ctx());
            self.save();
        }
    }

    /// F12: the next design, shown and kept at once.
    pub fn next(&mut self, ctx: &egui::Context) {
        self.colors = palette::ALL[(palette::index(&self.colors) + 1) % palette::ALL.len()].id.into();
        self.use_it(ctx);
        self.save();
    }
}

/// Windows shows animations; switched off there, Flow moves nothing more slowly either.
fn animations() -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION};
        let mut on = 1_i32;
        // SAFETY: Windows writes one BOOL into `on`.
        unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut on).cast(), 0) };
        on != 0
    }
    #[cfg(not(windows))]
    true
}

fn apply(ctx: &egui::Context) {
    let mut v = if palette::is_dark() { egui::Visuals::dark() } else { egui::Visuals::light() };
    v.panel_fill = bg();
    v.window_fill = panel();
    v.extreme_bg_color = console();
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, ink());
    v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, ink());
    v.widgets.hovered.fg_stroke = Stroke::new(1.5_f32, ink());
    v.widgets.active.fg_stroke = Stroke::new(1.5_f32, ink());
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, border());
    v.faint_bg_color = surface();
    v.selection.bg_fill = accent().gamma_multiply(if palette::is_dark() { 0.55 } else { 0.3 });
    v.selection.stroke = Stroke::new(1.0_f32, ink());
    v.hyperlink_color = accent();
    let r = CornerRadius::same(8);
    for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.corner_radius = r;
    }
    v.widgets.noninteractive.bg_fill = surface();
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, border());
    v.widgets.inactive.bg_fill = button();
    v.widgets.inactive.weak_bg_fill = button();
    v.widgets.hovered.bg_fill = hover();
    v.widgets.hovered.weak_bg_fill = hover();
    v.widgets.active.bg_fill = accent().gamma_multiply(0.6);
    v.widgets.active.weak_bg_fill = v.widgets.hovered.weak_bg_fill;
    v.widgets.active.bg_stroke = Stroke::new(1.0_f32, accent());
    v.widgets.open.fg_stroke = Stroke::new(1.0_f32, ink());
    v.widgets.open.bg_fill = hover();
    v.widgets.open.weak_bg_fill = hover();
    ctx.set_visuals_of(egui::Theme::Light, v.clone());
    ctx.set_visuals_of(egui::Theme::Dark, v);
    let time = if palette::is_flow() && animations() { 0.25 } else { egui::Style::default().animation_time };
    ctx.all_styles_mut(|s| {
        s.animation_time = time;
        s.spacing.item_spacing = egui::vec2(10.0, 8.0);
        s.spacing.button_padding = egui::vec2(12.0, 6.0);
        s.spacing.slider_width = 160.0;
    });
}

/// Card with a heading.
pub fn card<R>(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::new()
        .fill(surface())
        .stroke(Stroke::new(1.0_f32, border()))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(egui::RichText::new(title.to_uppercase()).small().color(muted()).strong());
            ui.add_space(4.0);
            add(ui)
        })
        .inner
}

/// Primary button in the accent colour; grey when disabled, so it never looks active.
pub fn primary_button(ui: &mut egui::Ui, enabled: bool, text: &str) -> egui::Response {
    let (fill, fg) = if enabled { (accent(), on_accent()) } else { (button(), faint()) };
    ui.add_enabled(enabled, egui::Button::new(egui::RichText::new(text).strong().color(fg)).fill(fill).min_size(egui::vec2(120.0, 30.0)))
}

/// One size for every action button. `next` highlights the step the user should take now;
/// a disabled button is always quiet, so it never looks clickable.
pub fn action_button(ui: &mut egui::Ui, enabled: bool, next: bool, text: &str) -> egui::Response {
    let b = if next && enabled {
        egui::Button::new(egui::RichText::new(text).strong().color(on_accent())).fill(accent())
    } else {
        egui::Button::new(egui::RichText::new(text).strong()).fill(button()).stroke(Stroke::new(1.0_f32, border()))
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
            let track = if *on { accent() } else { off() };
            ui.painter().rect_filled(rect, 14.0, track);
            let x = egui::lerp(rect.left() + 14.0..=rect.right() - 14.0, t);
            ui.painter().circle_filled(egui::pos2(x, rect.center().y), 11.0, if *on { on_accent() } else { Color32::WHITE });
            ui.label(egui::RichText::new(label).strong().size(15.0));
            let (txt, col) = if *on { (on_text, accent()) } else { (off_text, muted()) };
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
        .fill(color.gamma_multiply(0.14))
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
        faint()
    } else if resp.hovered() {
        accent()
    } else {
        amber()
    };
    let p = ui.painter();
    p.rect_filled(rect, 6.0, if resp.hovered() { hover() } else { button() });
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
        ui.label(egui::RichText::new(text).color(muted()));
    });
}

/// Small slide switch (36 × 20) for settings rows; painted only, the row handles the click.
fn mini_switch(ui: &egui::Ui, rect: egui::Rect, on: bool, enabled: bool, id: egui::Id) {
    let t = ui.ctx().animate_bool(id, on);
    let track = if on { accent() } else { off() };
    let track = if enabled { track } else { track.gamma_multiply(0.4) };
    ui.painter().rect_filled(rect, rect.height() / 2.0, track);
    let r = rect.height() / 2.0 - 3.0;
    let x = egui::lerp(rect.left() + r + 3.0..=rect.right() - r - 3.0, t);
    ui.painter().circle_filled(egui::pos2(x, rect.center().y), r, if on { on_accent() } else if enabled { Color32::WHITE } else { Color32::from_gray(150) });
}

/// Settings row: title and a muted description on the left, a switch on the right; the whole row
/// is clickable and lights up on hover. `on = None` shows a fixed "always" tag instead of a switch.
pub fn option_row(ui: &mut egui::Ui, on: Option<&mut bool>, title: &str, desc: &str, enabled: bool, always: &str) -> egui::Response {
    let w = ui.available_width();
    let pad = egui::vec2(12.0, 9.0);
    let text_w = w - 2.0 * pad.x - 56.0;
    let col = |c: Color32| if enabled { c } else { c.gamma_multiply(0.45) };
    let g_title = ui.painter().layout(title.to_string(), egui::FontId::proportional(14.5), col(ink()), text_w);
    let g_desc = (!desc.is_empty()).then(|| ui.painter().layout(desc.to_string(), egui::FontId::proportional(12.5), col(muted()), text_w));
    let h = pad.y * 2.0 + g_title.size().y + g_desc.as_ref().map(|g| g.size().y + 2.0).unwrap_or(0.0);
    let sense = if enabled && on.is_some() { egui::Sense::click() } else { egui::Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, h), sense);
    if resp.hovered() && enabled && on.is_some() {
        ui.painter().rect_filled(rect, 8.0, ink().gamma_multiply(0.05));
    }
    let mut y = rect.top() + pad.y;
    ui.painter().galley(egui::pos2(rect.left() + pad.x, y), g_title.clone(), ink());
    y += g_title.size().y + 2.0;
    if let Some(g) = g_desc {
        ui.painter().galley(egui::pos2(rect.left() + pad.x, y), g, ink());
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
            ui.painter().text(egui::pos2(rect.right() - pad.x, rect.center().y), egui::Align2::RIGHT_CENTER, always, egui::FontId::proportional(12.0), muted());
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
    ui.label(egui::RichText::new(title.to_uppercase()).size(11.0).strong().color(muted()));
    ui.add_space(4.0);
    egui::Frame::new()
        .fill(surface())
        .stroke(Stroke::new(1.0_f32, border()))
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
    ui.painter().hline(r.left() + 12.0..=r.right() - 12.0, r.center().y, Stroke::new(1.0_f32, border()));
}

/// Segmented control: one choice out of a few, the chosen segment filled in the accent colour.
pub fn segmented<T: PartialEq + Copy>(ui: &mut egui::Ui, value: &mut T, options: &[(T, &str)], enabled: bool) {
    let seg_w = 96.0;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(seg_w * options.len() as f32, 30.0), egui::Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 8.0, panel());
    p.rect_stroke(rect, 8.0, Stroke::new(1.0_f32, border()), egui::StrokeKind::Inside);
    for (k, (v, name)) in options.iter().enumerate() {
        let r = egui::Rect::from_min_size(rect.min + egui::vec2(seg_w * k as f32, 0.0), egui::vec2(seg_w, 30.0)).shrink(3.0);
        let resp = ui.interact(r, ui.id().with(("seg", k)), if enabled { egui::Sense::click() } else { egui::Sense::hover() });
        let chosen = *value == *v;
        if chosen {
            ui.painter().rect_filled(r, 6.0, if enabled { accent() } else { accent().gamma_multiply(0.35) });
        } else if resp.hovered() && enabled {
            ui.painter().rect_filled(r, 6.0, ink().gamma_multiply(0.08));
        }
        let col = if chosen { on_accent() } else if enabled { ink() } else { faint() };
        ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, *name, egui::FontId::proportional(13.5), col);
        if resp.clicked() {
            *value = *v;
        }
    }
}

/// An entry of the menu "Design", drawn the same in all tools: a ring, with a dot when chosen.
pub fn design_mark(ui: &mut egui::Ui, on: bool, name: &str) -> egui::Response {
    ui.scope(|ui| {
        let ring = egui::Stroke::new(1.2_f32, ui.visuals().text_color().gamma_multiply(0.65));
        let dot = ui.visuals().hyperlink_color;
        let w = &mut ui.visuals_mut().widgets;
        for s in [&mut w.noninteractive, &mut w.inactive, &mut w.hovered, &mut w.active] {
            s.bg_fill = egui::Color32::TRANSPARENT;
            s.bg_stroke = ring;
        }
        let r = ui.radio(on, name);
        if on {
            let size = ui.spacing().icon_width;
            let middle = egui::pos2(r.rect.left() + size / 2.0, r.rect.center().y);
            ui.painter().circle_filled(middle, size / 4.0, dot);
        }
        r
    })
    .inner
}

/// The last entry of the menu "Design", plain like the others.
pub fn design_next(ui: &mut egui::Ui, name: &str) -> egui::Response {
    ui.scope(|ui| {
        let s = &mut ui.visuals_mut().widgets.inactive;
        s.weak_bg_fill = egui::Color32::TRANSPARENT;
        s.bg_stroke = egui::Stroke::NONE;
        let wide = egui::vec2(ui.available_width(), 0.0);
        ui.add(egui::Button::new(name).shortcut_text("F12").min_size(wide))
    })
    .inner
}
