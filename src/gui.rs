use crate::config::{Bucket, Config, Lang};
use crate::execute;
use crate::log::{self, Level};
use crate::pipeline::{self, Progress, Report, Step};
use crate::resources::{Budget, Monitor, Stats};
use crate::theme;
use eframe::egui::{self, Color32, Pos2, Shape, Stroke, Vec2};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Size of the window on a display with room enough; the contents were laid out for it.
pub(crate) const SIZE: [f32; 2] = [1000.0, 640.0];
/// Smallest size of the window; the title bar comes on top.
pub(crate) const LEAST_SIZE: [f32; 2] = [360.0, 480.0];

type Shared = Arc<Mutex<Option<Result<Report, String>>>>;

pub struct App {
    /// Keeps the window on the display.
    #[cfg(windows)]
    fit: Option<crate::window_fit::ScreenFit>,
    folder: Option<PathBuf>,
    dry_run: bool,
    lang: Lang,
    threshold: u32,
    by_class: bool,
    /// Thoroughness of the content look (1 fast … 3 thorough).
    detail: u8,
    limit: usize,
    ram_limit: usize,
    gpu_limit: usize,
    show_log: bool,
    autostart: bool,
    log_level: Level,
    log_follow: bool,
    budget: Budget,
    progress: Arc<Progress>,
    result: Shared,
    running: bool,
    report: Option<Report>,
    message: String,
    /// The message reports a success (green) rather than an error or hint (red).
    message_ok: bool,
    monitor: Monitor,
    stats: Stats,
    last_sample: Instant,
    hist: [std::collections::VecDeque<f32>; 4],
    /// Which signals are shown (CPU, RAM, GPU, disk) in the gauges and the history chart.
    chart_show: [bool; 4],
    report_at: Option<Instant>,
    thumbs: std::collections::HashMap<PathBuf, Option<egui::TextureHandle>>,
    /// Planned "flatten" moves waiting for confirmation.
    flat_plan: Option<Vec<crate::flatten::FlatMove>>,
    /// Per found content group: accepted?, folder name (editable). Same order as `report.groups`.
    group_choice: Vec<(bool, String)>,
    /// Answer of a running "check for updates" (only on request).
    update_check: Arc<Mutex<Option<Result<crate::update::Check, String>>>>,
    update_running: bool,
    /// Release page of a newer version, shown as a button in the message card.
    update_url: Option<String>,
    /// Installer of the newer version ("Install now").
    update_setup: Option<crate::update::Asset>,
    /// Running download: bytes so far, and the result (checked setup file or error).
    update_bytes: Arc<std::sync::atomic::AtomicU64>,
    update_download: Arc<Mutex<Option<Result<PathBuf, String>>>>,
    update_downloading: bool,
    /// Culling: sort out unusable photos, which criteria, how strict (1..3).
    cull: bool,
    cull_settings: crate::quality::CullSettings,
    cull_level: u8,
    /// Thresholds set with the sliders in the review; used instead of the strictness level.
    cull_custom: Option<crate::quality::CullSettings>,
    /// Look for similar images.
    similar_on: bool,
    /// The "what should be judged?" dialog before an analysis.
    criteria_open: bool,
    /// Culling review after the analysis; `review_open` shows it instead of the overview.
    review: Option<crate::review::Review>,
    review_open: bool,
    /// Light or dark, and the colour theme.
    look: theme::Look,
}

impl App {
    pub fn new(folder: Option<PathBuf>) -> Self {
        App {
            #[cfg(windows)]
            fit: None,
            folder,
            dry_run: true,
            lang: Lang::En,
            threshold: 6,
            // Content groups are on by default; the switch turns them off.
            by_class: true,
            detail: 2,
            limit: 75,
            ram_limit: 25,
            gpu_limit: 80,
            show_log: true,
            autostart: false,
            log_level: Level::Info,
            log_follow: true,
            budget: Budget::new(75),
            progress: Arc::new(Progress::default()),
            result: Arc::new(Mutex::new(None)),
            running: false,
            report: None,
            message: String::new(),
            message_ok: false,
            monitor: Monitor::new(),
            stats: Stats::default(),
            last_sample: Instant::now() - Duration::from_secs(5),
            hist: Default::default(),
            chart_show: [true; 4],
            report_at: None,
            thumbs: Default::default(),
            flat_plan: None,
            group_choice: Vec::new(),
            update_check: Arc::new(Mutex::new(None)),
            update_running: false,
            update_url: None,
            update_setup: None,
            update_bytes: Arc::new(std::sync::atomic::AtomicU64::new(0)),
            update_download: Arc::new(Mutex::new(None)),
            update_downloading: false,
            cull: true,
            cull_settings: Default::default(),
            cull_level: 2,
            cull_custom: None,
            similar_on: true,
            criteria_open: false,
            review: None,
            review_open: false,
            look: theme::Look::load(),
        }
    }

    /// Selects a folder without starting anything: the analysis runs only on "Analyze",
    /// so "Move all to root" can be used on its own.
    fn set_folder(&mut self, p: PathBuf) {
        self.folder = Some(p);
        self.report = None;
        self.review = None;
        self.review_open = false;
        self.flat_plan = None;
        self.message.clear();
        self.message_ok = false;
    }

    /// After the files went back (undo, move all to root): nothing of the old result is valid.
    fn forget_result(&mut self) {
        self.report = None;
        self.review = None;
        self.review_open = false;
        self.group_choice.clear();
        self.thumbs.clear();
        self.flat_plan = None;
    }

    fn start(&mut self) {
        let Some(root) = self.folder.clone() else { return };
        let mut cfg = Config::new(root);
        cfg.dry_run = self.dry_run;
        cfg.lang = self.lang;
        cfg.similar_threshold = self.threshold;
        cfg.by_class = self.by_class;
        cfg.detail = self.detail;
        cfg.similar = self.similar_on;
        cfg.cull = self.cull && self.cull_settings.any();
        cfg.cull_settings = self.effective_cull();
        // Sorting after an analysis: move exactly its plan, with the groups the user accepted under
        // their names, instead of analysing again. The timeline then only runs the last stage.
        let plan = if self.dry_run { None } else { self.report.as_ref().filter(|r| r.dry_run && self.folder.is_some()).map(|rep| self.chosen_plan(rep)) };
        if let Some(rep) = self.report.as_ref().filter(|_| plan.is_some()) {
            cfg.by_class = rep.by_class;
            cfg.cull = rep.cull;
        }
        if plan.is_none() {
            self.review = None;
        }
        self.review_open = false;
        let (budget, progress, result) = (self.budget.clone(), self.progress.clone(), self.result.clone());
        self.running = true;
        self.report = None;
        self.message.clear();
        self.message_ok = false;
        std::thread::spawn(move || {
            let r = match plan {
                Some((moves, scanned, groups)) => pipeline::apply(&cfg, moves, scanned, groups, &progress),
                None => pipeline::run(&cfg, &budget, &progress),
            };
            *result.lock().unwrap() = Some(r.map_err(|e| e.to_string()));
        });
    }

    /// The analysis' plan as the user chose it: all non-group moves, plus the ticked content
    /// groups under their (possibly renamed) folder names.
    fn chosen_plan(&self, rep: &Report) -> (Vec<crate::plan::PlannedMove>, usize, Vec<pipeline::FoundGroup>) {
        let mut moves = Vec::new();
        let mut groups = Vec::new();
        for m in &rep.moves {
            // Culling moves come from the review marks below.
            if matches!(m.bucket, Bucket::Rejected | Bucket::Selected) {
                continue;
            }
            if !m.bucket.is_subject() {
                moves.push(m.clone());
                continue;
            }
            let k = rep.groups.iter().position(|g| Some(&g.name) == m.group.as_ref());
            if let Some((true, name)) = k.and_then(|k| self.group_choice.get(k)) {
                let mut m = m.clone();
                m.group = Some(crate::groups::folder_name(name));
                moves.push(m);
            }
        }
        for (g, (on, name)) in rep.groups.iter().zip(&self.group_choice) {
            if *on {
                groups.push(pipeline::FoundGroup { name: crate::groups::folder_name(name), files: g.files.clone(), cohesion: g.cohesion });
            }
        }
        if let Some(rv) = self.review.as_ref().filter(|_| rep.cull) {
            moves.extend(rv.moves(self.lang));
        } else {
            moves.extend(rep.moves.iter().filter(|m| m.bucket == Bucket::Rejected).cloned());
        }
        (moves, rep.scanned, groups)
    }

    /// Thresholds for the next analysis: the review's sliders if used, else the strictness level;
    /// the criteria (on/off) always come from the dialog.
    fn effective_cull(&self) -> crate::quality::CullSettings {
        let c = self.cull_settings;
        match self.cull_custom {
            Some(t) => crate::quality::CullSettings { blur: c.blur, shake: c.shake, dark: c.dark, bright: c.bright, misfire: c.misfire, ..t },
            None => c.with_strictness(self.cull_level),
        }
    }

    /// Number of moves "Sort" would make (chosen groups and the review marks included).
    fn planned_count(&self) -> usize {
        self.report.as_ref().map(|r| self.chosen_plan(r).0.len()).unwrap_or(0)
    }

    /// "What should be judged?": shown when "Analyze" is clicked.
    fn criteria_dialog(&mut self, ctx: &egui::Context) {
        if !self.criteria_open {
            return;
        }
        let l = self.lang;
        let mut start = false;
        let mut close = false;
        let frame = egui::Frame::new()
            .fill(theme::panel())
            .stroke(Stroke::new(1.0_f32, theme::border()))
            .corner_radius(14.0)
            .shadow(egui::Shadow { offset: [0, 12], blur: 40, spread: 0, color: Color32::from_black_alpha(150) });
        egui::Modal::new(egui::Id::new("criteria")).frame(frame).backdrop_color(Color32::from_black_alpha(170)).show(ctx, |ui| {
            let w = (ctx.screen_rect().width() - 24.0).min(640.0);
            ui.set_width(w);
            ui.spacing_mut().item_spacing.y = 0.0;
            // Header
            egui::Frame::new().inner_margin(egui::Margin { left: 24, right: 24, top: 20, bottom: 16 }).show(ui, |ui| {
                ui.set_width(w - 48.0);
                ui.label(egui::RichText::new(tr(l, "Analyse einrichten", "Set up the analysis")).size(21.0).strong().color(theme::ink()));
                ui.add_space(4.0);
                ui.label(egui::RichText::new(tr(l, "Die Analyse liest nur. Verschoben wird erst, wenn du die Prüfung abschließt oder „Sortieren“ wählst.", "The analysis only reads. Files move only when you finish the review or choose “Sort”.")).size(13.0).color(theme::muted()));
            });
            let (r, _) = ui.allocate_exact_size(Vec2::new(w, 1.0), egui::Sense::hover());
            ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.0_f32, theme::border()));
            // Body: scrolls where the window is lower than the dialog, so that title and buttons stay in sight
            egui::ScrollArea::vertical().max_height((ctx.screen_rect().height() - 190.0).max(120.0)).show(ui, |ui| {
                egui::Frame::new().inner_margin(egui::Margin::symmetric(24, 18)).show(ui, |ui| {
                    ui.set_width(w - 48.0);
                    let always = tr(l, "immer", "always");
                    theme::section(ui, tr(l, "Aufräumen", "Tidy up"), |ui| {
                        theme::option_row(ui, None, tr(l, "Exakte Kopien und defekte Dateien", "Exact copies and broken files"), tr(l, "Byte-gleiche Dateien und Bilder, die sich nicht öffnen lassen.", "Byte-identical files and images that cannot be opened."), true, always);
                        theme::row_divider(ui);
                        theme::option_row(ui, Some(&mut self.similar_on), tr(l, "Ähnliche Bilder", "Similar images"), tr(l, "Serienbilder, bearbeitete und verkleinerte Fassungen desselben Fotos.", "Bursts, edited and resized versions of the same photo."), true, always);
                        theme::row_divider(ui);
                        theme::option_row(ui, Some(&mut self.by_class), tr(l, "Nach Bildinhalt gruppieren", "Group by content"), tr(l, "Ein lokales KI-Modell (CLIP) fasst ähnliche Motive zu benannten Gruppen zusammen.", "A local AI model (CLIP) puts similar subjects into named groups."), true, always);
                    });
                    ui.add_space(18.0);
                    theme::section(ui, tr(l, "Unbrauchbare Fotos", "Unusable photos"), |ui| {
                        theme::option_row(ui, Some(&mut self.cull), tr(l, "Technisch unbrauchbare Fotos finden", "Find technically unusable photos"), tr(l, "Gemessen, ohne KI. Danach prüfst du jedes Foto selbst.", "Measured, no AI. You then review every photo yourself."), true, always);
                        let on = self.cull;
                        let s = &mut self.cull_settings;
                        let crit: [(&mut bool, &str, &str); 5] = [
                            (&mut s.blur, tr(l, "Unscharf", "Blurred"), tr(l, "Nirgends im Bild scharf. Ein gewollt unscharfer Hintergrund zählt nicht.", "Sharp nowhere. A deliberately blurred background does not count.")),
                            (&mut s.shake, tr(l, "Verwackelt", "Shaken"), tr(l, "Bewegungsunschärfe in eine Richtung.", "Motion blur in one direction.")),
                            (&mut s.dark, tr(l, "Stark unterbelichtet", "Badly underexposed"), tr(l, "Selbst die hellsten Stellen bleiben fast schwarz.", "Even the brightest parts stay almost black.")),
                            (&mut s.bright, tr(l, "Stark überbelichtet", "Badly overexposed"), tr(l, "Große Teile des Bildes ausgefressen weiß.", "Large parts of the photo blown out white.")),
                            (&mut s.misfire, tr(l, "Fehlauslösung", "Misfire"), tr(l, "Fast einfarbig, schwarz oder ohne erkennbaren Inhalt.", "Almost one colour, black or without visible content.")),
                        ];
                        for (flag, t, d) in crit {
                            theme::row_divider(ui);
                            ui.horizontal(|ui| {
                                ui.add_space(20.0);
                                ui.vertical(|ui| {
                                    theme::option_row(ui, Some(flag), t, d, on, always);
                                });
                            });
                        }
                        theme::row_divider(ui);
                        egui::Frame::new().inner_margin(egui::Margin { left: 32, right: 12, top: 12, bottom: 12 }).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            let dim = |c: Color32| if on { c } else { c.gamma_multiply(0.45) };
                            if self.cull_custom.is_some() {
                                ui.horizontal(|ui| {
                                    ui.label(egui::RichText::new(tr(l, "Eigene Schwellen aus der Prüfansicht", "Own thresholds from the review")).size(14.5).color(dim(theme::accent())));
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        if ui.add_enabled(on, egui::Button::new(tr(l, "Zurücksetzen", "Reset"))).clicked() {
                                            self.cull_custom = None;
                                        }
                                    });
                                });
                            } else {
                                ui.horizontal(|ui| {
                                    ui.vertical(|ui| {
                                        ui.label(egui::RichText::new(tr(l, "Strenge", "Strictness")).size(14.5).color(dim(theme::ink())));
                                        let d = match self.cull_level {
                                            1 => tr(l, "Nur eindeutig misslungene Fotos.", "Only clearly failed photos."),
                                            2 => tr(l, "Ausgewogen, empfohlen.", "Balanced, recommended."),
                                            _ => tr(l, "Auch grenzwertig weiche Fotos.", "Also borderline soft photos."),
                                        };
                                        ui.label(egui::RichText::new(d).size(12.5).color(dim(theme::muted())));
                                    });
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        theme::segmented(ui, &mut self.cull_level, &[(1u8, tr(l, "Locker", "Loose")), (2, tr(l, "Normal", "Normal")), (3, tr(l, "Streng", "Strict"))], on);
                                    });
                                });
                            }
                        });
                    });
                });
            });
            // Footer
            egui::Frame::new()
                .fill(theme::panel())
                .corner_radius(egui::CornerRadius { nw: 0, ne: 0, sw: 14, se: 14 })
                .inner_margin(egui::Margin::symmetric(24, 14))
                .show(ui, |ui| {
                    ui.set_width(w - 48.0);
                    ui.horizontal(|ui| {
                        let s = &self.cull_settings;
                        let n = [s.blur, s.shake, s.dark, s.bright, s.misfire].iter().filter(|b| **b).count();
                        let summary = if self.cull {
                            format!("{} · {n} {}", self.folder.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_default(), tr(l, "Kriterien", "criteria"))
                        } else {
                            self.folder.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
                        };
                        ui.label(egui::RichText::new(summary).size(12.5).color(theme::muted()));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 10.0;
                            if theme::primary_button(ui, true, tr(l, "Analyse starten", "Start analysis")).on_hover_text(tr(l, "Eingabetaste", "Enter")).clicked() {
                                start = true;
                            }
                            if ui.add(egui::Button::new(tr(l, "Abbrechen", "Cancel")).min_size(Vec2::new(96.0, 30.0))).on_hover_text("Esc").clicked() {
                                close = true;
                            }
                        });
                    });
                });
        });
        if ctx.input(|i| i.key_pressed(egui::Key::Enter)) {
            start = true;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            close = true;
        }
        if start {
            self.criteria_open = false;
            self.dry_run = true;
            self.start();
        } else if close {
            self.criteria_open = false;
        }
    }

    /// Round gauge; the colour changes with the load (green → yellow → red). Inner arc: TidyFrame's share.
    fn gauge(ui: &mut egui::Ui, label: &str, total: Option<f32>, own: Option<f32>, na: &str) {
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(108.0, 122.0), egui::Sense::hover());
        let painter = ui.painter_at(rect);
        let total = total.map(|t| ui.ctx().animate_value_with_time(egui::Id::new(("gauge", label)), t, 0.4));
        let c = Pos2::new(rect.center().x, rect.top() + 56.0);
        let r = 46.0;
        let arc = |radius: f32, frac: f32| -> Vec<Pos2> {
            let (start, sweep) = (135f32.to_radians(), 270f32.to_radians() * frac.clamp(0.0, 1.0));
            let n = ((sweep / 0.06) as usize).max(2);
            (0..=n).map(|i| {
                let a = start + sweep * i as f32 / n as f32;
                Pos2::new(c.x + radius * a.cos(), c.y + radius * a.sin())
            }).collect()
        };
        let track = theme::border();
        painter.add(Shape::line(arc(r, 1.0), Stroke::new(10.0_f32, track)));
        let text_col = ui.visuals().text_color();
        match total {
            Some(t) => {
                painter.add(Shape::line(arc(r, t / 100.0), Stroke::new(10.0_f32, load_color(t))));
                if let Some(o) = own {
                    painter.add(Shape::line(arc(r - 11.0, o / 100.0), Stroke::new(4.0_f32, theme::blue())));
                }
                painter.text(c, egui::Align2::CENTER_CENTER, format!("{:.0} %", t), egui::FontId::monospace(22.0), text_col);
            }
            None => {
                painter.text(c, egui::Align2::CENTER_CENTER, "–", egui::FontId::monospace(22.0), text_col.gamma_multiply(0.5));
            }
        }
        painter.text(Pos2::new(c.x, rect.bottom() - 26.0), egui::Align2::CENTER_CENTER, label, egui::FontId::proportional(14.0), text_col);
        let sub = match (total, own) {
            (Some(_), Some(o)) => format!("TidyFrame {:.0} %", o),
            (Some(_), None) => String::new(),
            _ => na.to_string(),
        };
        painter.text(Pos2::new(c.x, rect.bottom() - 9.0), egui::Align2::CENTER_CENTER, sub, egui::FontId::proportional(11.0), text_col.gamma_multiply(0.6));
        if let Some(t) = total {
            resp.on_hover_text(format!("PC {:.0} %{}", t, own.map(|o| format!(" · TidyFrame {:.0} %", o)).unwrap_or_default()));
        }
    }

    fn log_panel(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.strong(tr(self.lang, "Protokoll", "Log"));
            ui.selectable_value(&mut self.log_level, Level::Debug, tr(self.lang, "Alles", "All"));
            ui.selectable_value(&mut self.log_level, Level::Info, "Info");
            ui.selectable_value(&mut self.log_level, Level::Warn, tr(self.lang, "Warnungen", "Warnings"));
            ui.checkbox(&mut self.log_follow, tr(self.lang, "Mitlaufen", "Follow"));
            if ui.button(tr(self.lang, "Kopieren", "Copy")).clicked() {
                ui.ctx().copy_text(log::text(self.log_level));
            }
            if ui.button(tr(self.lang, "Speichern …", "Save …")).clicked() {
                if let Some(p) = rfd::FileDialog::new().set_file_name("tidyframe-log.txt").save_file() {
                    let _ = std::fs::write(p, log::text(self.log_level));
                }
            }
            if ui.button(tr(self.lang, "Leeren", "Clear")).clicked() {
                log::clear();
            }
        });
        // No separator line: the framed console below sets itself apart and keeps the edges aligned.
        ui.add_space(2.0);
        let min = self.log_level;
        let follow = self.log_follow;
        // Own console box: a darker ground and a frame set the output apart from the controls.
        egui::Frame::new()
            .fill(theme::console())
            .stroke(Stroke::new(1.0_f32, theme::border()))
            .corner_radius(egui::CornerRadius::same(8))
            .inner_margin(egui::Margin::symmetric(10, 6))
            .show(ui, |ui| {
                log::with_entries(|all| {
                    let idx: Vec<usize> = (0..all.len()).filter(|&i| all[i].level >= min).collect();
                    let row_h = ui.text_style_height(&egui::TextStyle::Monospace);
                    egui::ScrollArea::both().auto_shrink([false, false]).scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible).stick_to_bottom(follow).show_rows(ui, row_h, idx.len(), |ui, range| {
                        for i in range {
                            let e = &all[idx[i]];
                            let col = match e.level {
                                Level::Error => theme::danger(),
                                Level::Warn => theme::amber(),
                                Level::Debug => ui.visuals().text_color().gamma_multiply(0.55),
                                Level::Info => ui.visuals().text_color(),
                            };
                            ui.add(egui::Label::new(egui::RichText::new(e.line()).monospace().color(col)).extend());
                        }
                    });
                });
            });
    }
}

fn tr(l: Lang, de: &'static str, en: &'static str) -> &'static str {
    if l == Lang::De { de } else { en }
}

const HIST_LEN: usize = 300;

/// Opens a folder like a double click (ShellExecute "open"). Spawning `explorer.exe` from the
/// GUI process failed silently on some systems, so this uses the shell and reports errors.
fn open_in_explorer(p: &std::path::Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        let w = |s: &std::ffi::OsStr| s.encode_wide().chain([0]).collect::<Vec<u16>>();
        let path = w(p.as_os_str());
        let verb = w(std::ffi::OsStr::new("open"));
        let r = unsafe {
            windows_sys::Win32::UI::Shell::ShellExecuteW(
                std::ptr::null_mut(),
                verb.as_ptr(),
                path.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL,
            )
        } as isize;
        // ShellExecute returns a value > 32 on success.
        if r > 32 { Ok(()) } else { Err(format!("ShellExecute {r}")) }
    }
    #[cfg(not(windows))]
    {
        std::process::Command::new("xdg-open").arg(p).spawn().map(|_| ()).map_err(|e| e.to_string())
    }
}

/// Progress as one beam across all stages: finished stages are filled, the current one fills
/// by its own share, a pulsing head marks the position. Stages that do not run are left out.
/// Progress beam over the stages of a run. `waiting`: the analysis is finished and only the last
/// stage ("Move", i.e. "Sort") is still open; nothing runs, so nothing pulses.
#[allow(clippy::too_many_arguments)]
fn timeline(ui: &mut egui::Ui, step: Step, frac: f32, by_class: bool, cull: bool, moving: bool, waiting: bool, l: Lang) {
    let mut stages: Vec<(&[Step], &str)> = vec![
        (&[Step::Scan], tr(l, "Suchen", "Scan")),
        (&[Step::Quick], tr(l, "Schnell", "Quick")),
        (&[Step::Exact], tr(l, "Inhalt", "Content")),
        (&[Step::Decode], tr(l, "Bild", "Image")),
    ];
    if cull {
        stages.push((&[Step::Cull], tr(l, "Qualität", "Quality")));
    }
    stages.extend::<[(&[Step], &str); 1]>([
        // The fine check runs inside the plan, so both share one point.
        (&[Step::Refine, Step::Plan], tr(l, "Plan", "Plan")),
    ]);
    if by_class {
        stages.push((&[Step::Classify], tr(l, "Gruppen", "Groups")));
    }
    if moving {
        stages.push((&[Step::Move], tr(l, "Verschieben", "Move")));
        // Last point: the run is through and the folders can be looked at.
        stages.push((&[Step::Done], tr(l, "Ansehen", "Review")));
    } else {
        // Analysis only: the last point shows that the run is through.
        stages.push((&[Step::Done], tr(l, "Fertig", "Done")));
    }
    let n = stages.len() as f32;
    let cur = if waiting {
        n - 2.0
    } else if step == Step::Done {
        n
    } else {
        match stages.iter().position(|(s, _)| s.contains(&step)) {
            Some(i) => i as f32 + frac.clamp(0.0, 1.0),
            None => stages.iter().position(|(s, _)| s[0] > step).unwrap_or(stages.len()) as f32,
        }
    };
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 46.0), egui::Sense::hover());
    let painter = ui.painter_at(rect.expand(4.0));
    let x0 = rect.left() + 14.0;
    let x1 = rect.right() - 14.0;
    let y = rect.top() + 16.0;
    let x_at = |v: f32| x0 + (x1 - x0) * v / n;
    let t = ui.input(|i| i.time) as f32;
    // Track and filled part.
    painter.line_segment([egui::pos2(x0, y), egui::pos2(x1, y)], Stroke::new(6.0_f32, theme::border()));
    let head = x_at(cur);
    painter.line_segment([egui::pos2(x0, y), egui::pos2(head, y)], Stroke::new(6.0_f32, theme::accent()));
    // Stage points with names below.
    for (i, (_, name)) in stages.iter().enumerate() {
        let x = x_at(i as f32 + 0.5);
        let done = cur >= i as f32 + 1.0;
        let active = !waiting && step != Step::Idle && !done && cur >= i as f32;
        let (fill, text) = if done {
            (theme::accent(), theme::ok())
        } else if active {
            (theme::ink(), theme::ink())
        } else {
            (theme::off(), theme::muted())
        };
        painter.circle_filled(egui::pos2(x, y), 7.0, fill);
        if done {
            // Painted tick (the default font has no ✓ glyph).
            let c = theme::on_accent();
            painter.line_segment([egui::pos2(x - 3.5, y + 0.2), egui::pos2(x - 1.0, y + 2.8)], Stroke::new(1.6_f32, c));
            painter.line_segment([egui::pos2(x - 1.0, y + 2.8), egui::pos2(x + 3.8, y - 2.8)], Stroke::new(1.6_f32, c));
        }
        painter.text(egui::pos2(x, y + 14.0), egui::Align2::CENTER_TOP, *name, egui::FontId::proportional(12.0), text);
    }
    // Pulsing head.
    if step != Step::Done && !waiting {
        let k = 0.5 + 0.5 * (t * 4.0).sin().abs();
        painter.circle_filled(egui::pos2(head, y), 9.0 + 5.0 * k, theme::accent().gamma_multiply(0.25 * k));
        painter.circle_filled(egui::pos2(head, y), 5.0, Color32::WHITE);
    }
    ui.ctx().request_repaint_after(Duration::from_millis(60));
}

/// Tile with a large number.
fn stat_tile(ui: &mut egui::Ui, width: f32, value: f32, color: Color32, title: &str, hint: &str, tip: &str) -> egui::Response {
    let inner = egui::Frame::new()
        .fill(color.gamma_multiply(0.10))
        .stroke(Stroke::new(1.0_f32, color.gamma_multiply(0.45)))
        .corner_radius(egui::CornerRadius::same(10))
        .inner_margin(egui::Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.set_width(width - 22.0);
            ui.scope(|ui| {
                ui.set_max_width(width - 22.0 - 28.0); // leave room on the right for the folder icon
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(format!("{:.0}", value)).monospace().size(22.0).strong().color(color));
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.add(egui::Label::new(egui::RichText::new(title).strong()).truncate());
                        ui.add(egui::Label::new(egui::RichText::new(hint).small().color(theme::muted())).truncate());
                    });
                });
            });
        });
    let resp = ui.interact(inner.response.rect, egui::Id::new(("tile", title)), egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tip);
    let r = inner.response.rect;
    if resp.hovered() {
        ui.painter().rect_stroke(r, 10.0, Stroke::new(1.5_f32, color), egui::StrokeKind::Inside);
    }
    // Folder icon on the right: shows that the tile is clickable
    let col = if resp.hovered() { color } else { color.gamma_multiply(0.7) };
    let c = Pos2::new(r.right() - 20.0, r.center().y);
    let pt = ui.painter();
    pt.rect_filled(egui::Rect::from_min_size(Pos2::new(c.x - 8.0, c.y - 6.0), Vec2::new(7.0, 3.0)), 1.0, col);
    pt.rect_filled(egui::Rect::from_min_size(Pos2::new(c.x - 8.0, c.y - 3.5), Vec2::new(16.0, 10.0)), 2.0, col);
    resp
}


/// Large history chart (line plot) with grid, axis and legend. It fills the visible height left
/// below the legend, minus `reserve`, so the time axis is never hidden behind the log panel.
fn big_chart(ui: &mut egui::Ui, hist: &[std::collections::VecDeque<f32>; 4], show: &mut [bool; 4], names: [&str; 4], l: Lang, reserve: f32) {
    // Clickable legend with current values: a click hides or shows the signal,
    // a double click shows this signal alone (and again all of them).
    ui.horizontal_wrapped(|ui| {
        for i in 0..4 {
            let v = hist[i].back().copied().unwrap_or(0.0);
            let on = show[i];
            let col = if on { theme::series(i) } else { theme::off() };
            let mut text = egui::RichText::new(format!("{} {:.0} %", names[i], v));
            text = if on { text.strong() } else { text.strikethrough().color(theme::faint()) };
            let resp = ui
                .horizontal(|ui| {
                    let (dot, _) = ui.allocate_exact_size(Vec2::splat(12.0), egui::Sense::hover());
                    if on {
                        ui.painter().circle_filled(dot.center(), 5.0, col);
                    } else {
                        ui.painter().circle_stroke(dot.center(), 4.5, Stroke::new(1.5_f32, col));
                    }
                    ui.label(text);
                })
                .response;
            let resp = ui
                .interact(resp.rect, ui.id().with(("legend", i)), egui::Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(tr(l, "Klick: ein-/ausblenden · Doppelklick: nur dieses Signal", "Click: show/hide · double click: this signal alone"));
            if resp.double_clicked() {
                let alone = (0..4).all(|j| j == i || !show[j]);
                *show = if alone { [true; 4] } else { std::array::from_fn(|j| j == i) };
            } else if resp.clicked() {
                show[i] = !show[i];
            }
            ui.add_space(14.0);
        }
    });
    // Measured after the legend, which may wrap onto more lines in a narrow window.
    // Measured against the visible area (the clip rect of the column's scroll area), so the
    // time axis ends above the log panel however the cards above are laid out.
    let visible = ui.clip_rect().bottom().min(ui.max_rect().bottom()) - ui.cursor().top();
    // A low floor: a high one (it was 180) overflows the visible area in a smaller window and
    // cuts the time axis off. Only below this does the column have to be scrolled.
    let height = (visible - reserve).max(90.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), egui::Sense::hover());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 8.0, theme::panel());
    let plot = egui::Rect::from_min_max(Pos2::new(rect.left() + 38.0, rect.top() + 8.0), Pos2::new(rect.right() - 10.0, rect.bottom() - 20.0));
    let y_of = |v: f32| plot.bottom() - plot.height() * (v / 100.0).clamp(0.0, 1.0);
    for pct in [0, 25, 50, 75, 100] {
        let y = y_of(pct as f32);
        p.line_segment([Pos2::new(plot.left(), y), Pos2::new(plot.right(), y)], Stroke::new(1.0_f32, theme::border()));
        p.text(Pos2::new(plot.left() - 6.0, y), egui::Align2::RIGHT_CENTER, format!("{pct} %"), egui::FontId::proportional(10.0), theme::muted());
    }
    let secs = HIST_LEN as f32;
    for k in 0..=5 {
        let x = plot.left() + plot.width() * k as f32 / 5.0;
        let label = if k == 5 { tr(l, "jetzt", "now").to_string() } else { format!("-{}:{:02}", ((5 - k) as f32 * secs / 5.0) as u32 / 60, ((5 - k) as f32 * secs / 5.0) as u32 % 60) };
        p.text(Pos2::new(x, plot.bottom() + 4.0), egui::Align2::CENTER_TOP, label, egui::FontId::proportional(10.0), theme::muted());
    }
    let x_of = |i: usize, n: usize| plot.right() - plot.width() * (n - 1 - i) as f32 / (HIST_LEN - 1) as f32;
    for (si, h) in hist.iter().enumerate() {
        let n = h.len();
        if n < 2 || !show[si] {
            continue;
        }
        let pts: Vec<Pos2> = h.iter().enumerate().map(|(i, v)| Pos2::new(x_of(i, n), y_of(*v))).collect();
        if si == 0 {
            // Area under the CPU line: one quad per segment (the outline is not convex).
            let col = theme::series(0).gamma_multiply(0.10);
            let mut mesh = egui::Mesh::default();
            for w in pts.windows(2) {
                let i = mesh.vertices.len() as u32;
                for q in [w[0], w[1], Pos2::new(w[1].x, plot.bottom()), Pos2::new(w[0].x, plot.bottom())] {
                    mesh.colored_vertex(q, col);
                }
                mesh.add_triangle(i, i + 1, i + 2);
                mesh.add_triangle(i, i + 2, i + 3);
            }
            p.add(Shape::mesh(mesh));
        }
        p.add(Shape::line(pts, Stroke::new(1.8_f32, theme::series(si))));
    }
    // Crosshair with values on hover
    if let Some(pos) = resp.hover_pos() {
        if plot.contains(pos) {
            p.line_segment([Pos2::new(pos.x, plot.top()), Pos2::new(pos.x, plot.bottom())], Stroke::new(1.0_f32, theme::muted()));
            let back = ((plot.right() - pos.x) / plot.width() * (HIST_LEN - 1) as f32).round() as usize;
            let mut txt = String::new();
            for i in 0..4 {
                let n = hist[i].len();
                if back < n && show[i] {
                    txt.push_str(&format!("{} {:.0} %  ", names[i], hist[i][n - 1 - back]));
                }
            }
            if !txt.is_empty() {
                p.text(Pos2::new(plot.left() + 6.0, plot.top() + 2.0), egui::Align2::LEFT_TOP, format!("-{back} s   {txt}"), egui::FontId::monospace(11.0), theme::ink());
            }
        }
    }
}

fn load_color(pct: f32) -> Color32 {
    let f = (pct / 100.0).clamp(0.0, 1.0);
    let (g, y, r) = ((60.0, 190.0, 90.0), (235.0, 195.0, 40.0), (225.0, 60.0, 50.0));
    let lerp = |a: (f32, f32, f32), b: (f32, f32, f32), t: f32| {
        Color32::from_rgb((a.0 + (b.0 - a.0) * t) as u8, (a.1 + (b.1 - a.1) * t) as u8, (a.2 + (b.2 - a.2) * t) as u8)
    };
    if f < 0.5 { lerp(g, y, f / 0.5) } else { lerp(y, r, (f - 0.5) / 0.5) }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _f: &mut eframe::Frame) {
        #[cfg(windows)]
        if let Some(f) = self.fit.as_mut() {
            f.update(ctx);
        }
        self.look.follow_windows(ctx);
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::F12)) {
            self.look.next(ctx);
        }
        crate::config::set_lang(self.lang);
        self.poll_update_check(ctx);
        if self.last_sample.elapsed() > Duration::from_millis(1000) {
            self.stats = self.monitor.sample();
            let s = self.stats;
            for (h, v) in self.hist.iter_mut().zip([Some(s.cpu_total), Some(s.ram_total), s.gpu, s.disk]) {
                if h.len() >= HIST_LEN {
                    h.pop_front();
                }
                h.push_back(v.unwrap_or(0.0));
            }
            self.last_sample = Instant::now();
        }
        ctx.request_repaint_after(Duration::from_millis(500));
        if self.autostart {
            self.autostart = false;
            self.dry_run = true;
            self.start();
        }
        if let Some(f) = ctx.input(|i| i.raw.dropped_files.first().and_then(|d| d.path.clone())) {
            if !self.running {
                self.set_folder(if f.is_dir() { f } else { f.parent().map(|p| p.to_path_buf()).unwrap_or(f) });
            }
        }
        if let Some(r) = self.result.lock().unwrap().take() {
            self.running = false;
            match r {
                Ok(rep) => {
                    if rep.dry_run {
                        self.group_choice = rep.groups.iter().map(|g| (true, g.name.clone())).collect();
                        // Culling: straight into the review.
                        if rep.cull && !rep.review.is_empty() {
                            self.review = Some(crate::review::Review::new(ctx, rep.review.clone(), self.effective_cull()));
                            self.review_open = true;
                        }
                    } else {
                        self.review = None;
                    }
                    self.report = Some(rep);
                    self.report_at = Some(Instant::now());
                }
                Err(e) => {
                    self.message = e;
                    self.message_ok = false;
                }
            }
        }

        let l = self.lang;
        let step = self.progress.step();
        let stage = match step {
            Step::Scan => tr(l, "Suchen", "Scanning"),
            Step::Quick => tr(l, "Stufe 1: Schnellprüfung", "Stage 1: quick check"),
            Step::Exact => tr(l, "Stufe 2: Inhalt vergleichen", "Stage 2: compare content"),
            Step::Decode => tr(l, "Stufe 3: Bilder grob prüfen", "Stage 3: coarse image check"),
            Step::Cull => tr(l, "Unbrauchbare suchen", "Finding unusable photos"),
            Step::Refine => tr(l, "Stufe 4: unklare Fälle fein prüfen", "Stage 4: fine check of unclear cases"),
            Step::Plan => tr(l, "Planen", "Planning"),
            Step::Classify => tr(l, "Stufe 5: Bildinhalte erkennen", "Stage 5: look at the image content"),
            Step::Move => tr(l, "Verschieben", "Moving"),
            _ => tr(l, "Läuft", "Running"),
        };

        // Header
        egui::TopBottomPanel::top("header")
            .frame(egui::Frame::new().fill(theme::panel()).inner_margin(egui::Margin::symmetric(16, 10)).stroke(Stroke::new(1.0_f32, theme::border())))
            .show(ctx, |ui| {
                let title = |app: &Self, ui: &mut egui::Ui| {
                    ui.label(egui::RichText::new("TidyFrame").size(20.0).strong());
                    ui.label(egui::RichText::new(concat!("v", env!("CARGO_PKG_VERSION"))).color(theme::muted()));
                    if app.running {
                        ui.add(egui::Spinner::new().size(18.0).color(theme::accent()));
                        theme::pill(ui, theme::accent(), stage);
                    } else if let Some(rep) = &app.report {
                        // Say clearly what is done and what is still open.
                        // Same count as on the Sort button: without groups the user unticked.
                        let n = app.planned_count();
                        if rep.dry_run && n > 0 {
                            theme::badge(ui, theme::amber(), &format!("{} · {} {}", tr(l, "Analyse fertig – noch nichts verschoben", "Analysis done – nothing moved yet"), n, tr(l, "bereit zum Sortieren", "ready to sort")));
                        } else if rep.dry_run && !rep.moves.is_empty() {
                            theme::badge(ui, theme::amber(), tr(l, "Analyse fertig – nichts ausgewählt", "Analysis done – nothing selected"));
                        } else if rep.dry_run {
                            theme::badge(ui, theme::ok(), tr(l, "Analyse fertig – nichts zu sortieren", "Analysis done – nothing to sort"));
                        } else {
                            theme::badge(ui, theme::ok(), &format!("✔ {} {} {}", tr(l, "Sortiert:", "Sorted:"), rep.applied, tr(l, "Dateien verschoben", "files moved")));
                        }
                    } else {
                        theme::pill(ui, theme::muted(), tr(l, "Bereit", "Ready"));
                    }
                };
                if ui.available_width() >= 640.0 {
                    ui.horizontal(|ui| {
                        title(self, ui);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| self.header_controls(ui));
                    });
                } else {
                    ui.horizontal(|ui| title(self, ui));
                    ui.horizontal_wrapped(|ui| self.header_controls(ui));
                }
                // Full-width bar below the header while a run is active.
                if self.running {
                    ui.add_space(6.0);
                    let bar = egui::ProgressBar::new(self.progress.percent() / 100.0).fill(theme::accent()).desired_width(ui.available_width()).desired_height(6.0);
                    // Without a total yet (still searching) the bar pulses instead of sitting at 0 %.
                    ui.add(if self.progress.total.load(std::sync::atomic::Ordering::SeqCst) == 0 { bar.animate(true) } else { bar });
                }
            });
        if self.running {
            ctx.request_repaint_after(Duration::from_millis(50));
        }

        // Status bar
        egui::TopBottomPanel::bottom("status")
            .exact_height(26.0)
            .frame(egui::Frame::new().fill(theme::panel()).inner_margin(egui::Margin::symmetric(16, 4)))
            .show(ctx, |ui| {
                ui.label(
                    egui::RichText::new(format!(
                        "{} {}/{} · RAM {} MB · v{}",
                        tr(l, "Rechenkerne", "Cores"),
                        self.budget.threads(),
                        self.budget.cores(),
                        self.budget.ram_cap_bytes() / 1_048_576,
                        env!("CARGO_PKG_VERSION")
                    ))
                    .small()
                    .color(theme::muted()),
                );
            });

        if self.show_log {
            egui::TopBottomPanel::bottom("log")
                .resizable(true)
                .default_height(190.0)
                .min_height(80.0)
                .frame(egui::Frame::new().fill(theme::panel()).inner_margin(egui::Margin::symmetric(16, 8)).stroke(Stroke::new(1.0_f32, theme::border())))
                .show(ctx, |ui| {
                    self.log_panel(ui);
                });
        }
        self.criteria_dialog(ctx);
        egui::CentralPanel::default().frame(egui::Frame::new().fill(theme::bg()).inner_margin(egui::Margin::same(16))).show(ctx, |ui| {
            if self.review_open && !self.running {
                if let Some(rv) = self.review.as_mut() {
                    let action = rv.show(ui, l);
                    if rv.tuned {
                        // Criteria switched in the review count for the dialog too.
                        let t = rv.settings;
                        self.cull_custom = Some(t);
                        (self.cull_settings.blur, self.cull_settings.shake, self.cull_settings.dark, self.cull_settings.bright, self.cull_settings.misfire) = (t.blur, t.shake, t.dark, t.bright, t.misfire);
                    }
                    match action {
                        crate::review::Action::Close => self.review_open = false,
                        crate::review::Action::Finish => {
                            self.dry_run = false;
                            self.start();
                        }
                        crate::review::Action::None => {}
                    }
                    return;
                }
            }
            if ui.available_width() >= 820.0 {
                // Wide: two docked columns, each scrolls on its own (no gap on the left).
                ui.columns(2, |cols| {
                    egui::ScrollArea::vertical().id_salt("col_left").auto_shrink([false, false]).show(&mut cols[0], |ui| self.controls(ui));
                    egui::ScrollArea::vertical().id_salt("col_right").auto_shrink([false, false]).show(&mut cols[1], |ui| self.results(ui));
                });
            } else {
                egui::ScrollArea::vertical().id_salt("col_single").auto_shrink([false, false]).show(ui, |ui| {
                    self.controls(ui);
                    ui.add_space(10.0);
                    self.results(ui);
                });
            }
        });
    }
}

impl App {
    /// Analyze / Review / Sort (or Cancel while running): in the header and in the folder panel.
    /// `rtl`: the header lays out right to left, so the order is reversed there.
    fn main_actions(&mut self, ui: &mut egui::Ui, rtl: bool) {
        let l = self.lang;
        if self.running {
            let what = if self.dry_run { tr(l, "Analysiert", "Analyzing") } else { tr(l, "Sortiert", "Sorting") };
            // Shown as: Cancel, spinner, "Analyzing … 42 %" (added in reverse in the right-to-left header).
            let status = |ui: &mut egui::Ui, pct: f32| {
                let text = egui::RichText::new(format!("{what} … {pct:.0} %")).strong().color(theme::accent());
                if rtl {
                    ui.label(text);
                    ui.add(egui::Spinner::new().size(16.0).color(theme::accent()));
                } else {
                    ui.add(egui::Spinner::new().size(16.0).color(theme::accent()));
                    ui.label(text);
                }
            };
            let pct = self.progress.percent();
            if rtl {
                status(ui, pct);
            }
            if theme::action_button_quiet(ui, true, tr(l, "Abbrechen", "Cancel")).clicked() {
                self.progress.cancel.store(true, std::sync::atomic::Ordering::SeqCst);
            }
            if !rtl {
                status(ui, pct);
            }
            return;
        }
        // Two steps: first analysis (changes nothing), then sorting (moves into the folders).
        // Count without the content groups the user did not accept.
        let n = self.planned_count();
        let can_sort = self.report.as_ref().map(|r| r.dry_run).unwrap_or(false) && n > 0;
        let mut order = [0u8, 1, 2]; // analyze, review, sort
        if rtl {
            order.reverse();
        }
        for k in order {
            match k {
                0 => {
                    // The next step is highlighted: Analyze until there is a result, then Sort.
                    let label = tr(l, "Analysieren", "Analyze");
                    let b = theme::action_button(ui, self.folder.is_some(), !can_sort, label);
                    if b.on_hover_text(tr(l, "Wählt die Kriterien und sieht alle Bilder an. Verändert nichts.", "Choose the criteria and look at every photo. Changes nothing."))
                        .clicked()
                    {
                        self.criteria_open = true;
                    }
                }
                1 => {
                    if let Some(rv) = self.review.as_ref().filter(|_| !self.review_open && can_sort) {
                        let (k, o) = rv.counts();
                        if theme::action_button_quiet(ui, true, &format!("{} ({k} / {o})", tr(l, "Prüfen", "Review"))).on_hover_text(tr(l, "Zurück zur Prüfansicht (behalten / aussortiert): jedes Bild markieren.", "Back to the review (kept / sorted out): mark every photo.")).clicked() {
                            self.review_open = true;
                        }
                    }
                }
                _ => {
                    let sort_label = if can_sort { format!("{} ({n})", tr(l, "Sortieren", "Sort")) } else { tr(l, "Sortieren", "Sort").to_string() };
                    let b = theme::action_button(ui, can_sort, true, &sort_label);
                    if b.on_hover_text(tr(l, "Verschiebt die gefundenen Dateien in die Ordner. Es wird nichts gelöscht.", "Moves the findings into the folders. Nothing is deleted.")).clicked() {
                        self.dry_run = false;
                        self.start();
                    }
                }
            }
        }
    }

    fn header_controls(&mut self, ui: &mut egui::Ui) {
        let l = self.lang;
        // Analyze / Sort live in the folder panel only (one place, next to the folder).
        ui.selectable_value(&mut self.lang, Lang::En, "EN");
        ui.selectable_value(&mut self.lang, Lang::De, "DE");
        ui.menu_button("Design", |ui| self.look.menu(ui, |de, en| tr(l, de, en)));
        ui.checkbox(&mut self.show_log, tr(l, "Protokoll", "Log"));
        let label = if self.update_running { tr(l, "Suche Updates …", "Checking …") } else { tr(l, "Nach Updates suchen", "Check for updates") };
        if ui
            .add_enabled(!self.update_running, egui::Button::new(label))
            .on_hover_text(tr(
                l,
                "Fragt bei GitHub nach der neuesten Version. Nur auf Knopfdruck; es werden keine Bilder oder Daten übertragen.",
                "Asks GitHub for the newest version. Only when clicked; no images or data are sent.",
            ))
            .clicked()
        {
            self.start_update_check(ui.ctx().clone());
        }
    }

    /// Back to the values a fresh start uses (see `App::new`).
    fn reset_settings(&mut self) {
        let d = (6, true, 2, 75, 25, 80);
        (self.threshold, self.by_class, self.detail, self.limit, self.ram_limit, self.gpu_limit) = d;
        self.budget.set_percent(self.limit);
        self.budget.set_ram_percent(self.ram_limit);
        self.budget.set_gpu_percent(self.gpu_limit);
        log::info(crate::tr!("Einstellungen auf Standardwerte zurückgesetzt", "Settings reset to defaults"));
    }

    fn start_update_check(&mut self, ctx: egui::Context) {
        self.update_running = true;
        let slot = self.update_check.clone();
        log::info(crate::tr!("Suche nach Updates (GitHub) …", "Checking for updates (GitHub) …"));
        std::thread::spawn(move || {
            let r = crate::update::check();
            *slot.lock().unwrap() = Some(r);
            ctx.request_repaint();
        });
    }

    fn start_update_download(&mut self, ctx: egui::Context) {
        let Some(asset) = self.update_setup.clone() else { return };
        self.update_downloading = true;
        let (bytes, slot) = (self.update_bytes.clone(), self.update_download.clone());
        log::info(crate::tr!("Lade {} …", "Downloading {} …", asset.url));
        std::thread::spawn(move || {
            let r = crate::update::download(&asset, &bytes);
            *slot.lock().unwrap() = Some(r);
            ctx.request_repaint();
        });
    }

    /// Download finished: start the setup and quit, so it can replace the files.
    fn poll_update_download(&mut self, ctx: &egui::Context) {
        if !self.update_downloading {
            return;
        }
        let Some(r) = self.update_download.lock().unwrap().take() else {
            ctx.request_repaint_after(Duration::from_millis(200));
            return;
        };
        self.update_downloading = false;
        let l = self.lang;
        match r.and_then(|setup| crate::update::install(&setup).map(|_| setup)) {
            Ok(setup) => {
                log::info(crate::tr!("Starte Installation {} und beende TidyFrame", "Starting the setup {} and closing TidyFrame", setup.display()));
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Err(e) => {
                self.message_ok = false;
                self.message = format!("{} ({e})", tr(l, "Update fehlgeschlagen, es wurde nichts verändert.", "Update failed, nothing was changed."));
                log::error(self.message.clone());
            }
        }
    }

    fn poll_update_check(&mut self, ctx: &egui::Context) {
        self.poll_update_download(ctx);
        if !self.update_running {
            return;
        }
        let Some(r) = self.update_check.lock().unwrap().take() else {
            ctx.request_repaint_after(Duration::from_millis(200));
            return;
        };
        self.update_running = false;
        let l = self.lang;
        let mine = crate::update::current();
        match r {
            Ok(crate::update::Check::Newer { latest, url, setup }) => {
                self.message_ok = true;
                self.message = format!("{} {latest} ({} {mine}).", tr(l, "Neue Version verfügbar:", "New version available:"), tr(l, "installiert:", "installed:"));
                self.update_url = Some(url);
                self.update_setup = setup;
            }
            Ok(crate::update::Check::UpToDate { latest }) => {
                self.message_ok = true;
                self.message = format!("{} ({mine}; {} {latest}).", tr(l, "TidyFrame ist aktuell", "TidyFrame is up to date"), tr(l, "neueste Version:", "newest release:"));
                self.update_url = None;
            }
            Err(e) => {
                self.message_ok = false;
                self.message = format!("{} ({e})", tr(l, "Update-Prüfung fehlgeschlagen. Keine Internetverbindung?", "Update check failed. No internet connection?"));
                self.update_url = None;
            }
        }
        log::info(self.message.clone());
    }

    fn controls(&mut self, ui: &mut egui::Ui) {
        let l = self.lang;
        theme::card(ui, tr(l, "Ordner und Optionen", "Folder and options"), |ui| {
            // 1. Folder
            ui.horizontal_wrapped(|ui| {
                if theme::action_button(ui, !self.running, self.folder.is_none(), tr(l, "Ordner wählen …", "Choose folder …")).clicked() {
                    if let Some(p) = rfd::FileDialog::new().pick_folder() {
                        self.set_folder(p);
                    }
                }
                match &self.folder {
                    Some(p) => ui.label(egui::RichText::new(p.display().to_string()).monospace()),
                    None => ui.label(egui::RichText::new(tr(l, "… oder Ordner hierher ziehen", "… or drop a folder here")).color(theme::muted())),
                };
            });
            // 2. What happens: analyze, review, sort – right below the folder, no trip to the header.
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                self.main_actions(ui, false);
            });
            ui.add_space(6.0);
            ui.separator();
            // 3. Settings
            ui.label(egui::RichText::new(tr(l, "EINSTELLUNGEN", "SETTINGS")).small().strong().color(theme::muted()));
            ui.horizontal_wrapped(|ui| {
                ui.label(tr(l, "Ähnlichkeit (Abstand)", "Similarity (distance)"));
                ui.add(egui::Slider::new(&mut self.threshold, 0..=12)).on_hover_text(tr(l, "Wie verschieden zwei Bilder sein dürfen, um als ähnlich zu gelten: 0 = nur fast identische (z. B. Serienbilder), 12 = auch deutlich verschiedene. Empfohlen: 4–6.", "How different two images may be and still count as similar: 0 = only near-identical (e.g. burst shots), 12 = also clearly different ones. Recommended: 4–6."));
            });
            // A clearly visible slide switch (the plain checkbox was hard to see on the dark theme).
            ui.add_space(4.0);
            theme::switch(ui, &mut self.by_class, tr(l, "Nach Bildinhalt gruppieren", "Group by content"), tr(l, "EIN", "ON"), tr(l, "AUS", "OFF"))
                .on_hover_text(tr(l, "Ein lokales KI-Modell (CLIP) sieht sich jedes Bild an; ähnliche Inhalte werden zu Gruppen zusammengefasst und benannt. Nach der Analyse wählst du, welche Gruppen nach motive/<name> verschoben werden.", "A local AI model (CLIP) looks at every image; similar content is put into groups and named. After the analysis you choose which groups are moved into subjects/<name>."));
            if self.by_class {
                ui.label(egui::RichText::new(tr(l, "Analysetiefe", "Analysis depth")).strong());
                ui.horizontal(|ui| {
                    ui.label(tr(l, "Tempo", "Speed"));
                    ui.add(egui::Slider::new(&mut self.detail, 1..=3).show_value(false))
                        .on_hover_text(tr(l, "Wie oft die KI jedes Bild ansieht: 1 = nur die Bildmitte (schnell), 2 = auch das ganze Bild, 3 = ganzes Bild und Ausschnitte (findet Personen und Dinge am Rand sicherer, etwa 4× langsamer). Eine Änderung lässt die Bilder neu ansehen.", "How often the AI looks at each image: 1 = centre only (fast), 2 = also the whole image, 3 = whole image and crops (finds people and things off-centre more reliably, about 4× slower). A change makes it look at the images again."));
                    ui.label(tr(l, "Gründlichkeit", "Thoroughness"));
                    let name = match self.detail { 1 => tr(l, "schnell", "fast"), 2 => tr(l, "normal", "normal"), _ => tr(l, "gründlich", "thorough") };
                    ui.label(egui::RichText::new(name).strong().color(theme::accent()));
                });
            }
            ui.add_space(4.0);
            if ui
                .horizontal(|ui| theme::action_button(ui, !self.running, false, tr(l, "Standardwerte", "Reset to defaults")))
                .inner
                .on_hover_text(tr(l, "Setzt Ähnlichkeit, Gruppen, Analysetiefe und die CPU-/RAM-/GPU-Grenzen auf die Standardwerte zurück.", "Sets similarity, groups, analysis depth and the CPU/RAM/GPU limits back to their defaults."))
                .clicked()
            {
                self.reset_settings();
            }
            ui.add_space(4.0);
            ui.separator();
            // 4. Repair: undo, move everything back up
            ui.label(egui::RichText::new(tr(l, "ZURÜCK", "UNDO")).small().strong().color(theme::muted()));
            ui.horizontal_wrapped(|ui| {
                if theme::action_button_quiet(ui, !self.running && self.folder.is_some(), tr(l, "Letzten Lauf rückgängig", "Undo last run")).clicked() {
                    let res = execute::undo_last(self.folder.as_ref().unwrap());
                    self.message_ok = res.is_ok();
                    self.message = match res {
                        Ok(n) => format!("{} {}", n, tr(l, "Dateien zurückgeholt", "files restored")),
                        Err(e) => e.to_string(),
                    };
                    self.forget_result();
                }
                if theme::action_button_quiet(ui, !self.running && self.folder.is_some(), tr(l, "Alles in Root verschieben …", "Move all to root …"))
                    .on_hover_text(tr(l, "Holt alle Fotos und Videos aus allen Unterordnern (auch motive/…, aehnlich_pruefen, eigene Ordner) direkt in diesen Ordner und entfernt danach leere Unterordner. Andere Dateien und versteckte Ordner bleiben. So kann neu sortiert werden. Rückgängig möglich.", "Moves every photo and video from all subfolders (also subjects/…, similar_to_review, your own folders) directly into this folder, then removes empty subfolders (other files and hidden folders stay), so you can sort again from scratch. Can be undone."))
                    .clicked()
                {
                    let p = crate::flatten::plan(self.folder.as_ref().unwrap());
                    for m in p.iter().take(200) {
                        crate::log::info(format!("{} → {}", m.from.display(), m.to.display()));
                    }
                    self.flat_plan = Some(p);
                }
            });
            if let Some(p) = &self.flat_plan {
                let n = p.len();
                ui.horizontal_wrapped(|ui| {
                    if n == 0 {
                        ui.label(tr(l, "Keine Dateien in Unterordnern.", "No files in subfolders."));
                        if ui.button("OK").clicked() {
                            let removed = crate::flatten::remove_empty_dirs(self.folder.as_ref().unwrap());
                            self.message = format!("{removed} {}", tr(l, "leere Ordner entfernt", "empty folders removed"));
                            self.message_ok = true;
                            self.flat_plan = None;
                        }
                        return;
                    }
                    ui.label(egui::RichText::new(format!("{n} {}", tr(l, "Dateien würden in den Ordner geholt (Liste im Protokoll).", "files would be moved up (list in the log)."))).strong());
                    if theme::primary_button(ui, true, tr(l, "Jetzt zurückholen", "Move them now")).clicked() {
                        let plan = self.flat_plan.take().unwrap();
                        let res = crate::flatten::run(self.folder.as_ref().unwrap(), &plan);
                        self.message_ok = matches!(&res, Ok(o) if o.skipped == 0);
                        self.message = match res {
                            Ok(o) => format!(
                                "{} {}, {} {}, {} {}",
                                o.moved, tr(l, "zurückgeholt", "moved up"),
                                o.skipped, tr(l, "übersprungen", "skipped"),
                                o.dirs_removed, tr(l, "leere Ordner entfernt", "empty folders removed")
                            ),
                            Err(e) => e.to_string(),
                        };
                        self.forget_result();
                    }
                    if ui.button(tr(l, "Abbrechen", "Cancel")).clicked() {
                        self.flat_plan = None;
                    }
                });
            }
        });
        ui.add_space(10.0);
        theme::card(ui, tr(l, "Leistung des PCs (blau innen: TidyFrame)", "PC performance (blue inner arc: TidyFrame)"), |ui| {
            let s = self.stats;
            let na = tr(l, "nicht auslesbar", "not available");
            {
                let disk = tr(l, "Datenträger", "Disk");
                let items: [(&str, Option<f32>, Option<f32>); 4] =
                    [("CPU", Some(s.cpu_total), Some(s.cpu_self)), ("RAM", Some(s.ram_total), Some(s.ram_self)), ("GPU", s.gpu, None), (disk, s.disk, None)];
                // The limit sliders sit right of the gauges, so the chart below gets more height.
                const SLIDERS: f32 = 300.0;
                // Wide card: the sliders stand right of the four gauges; narrow card: they wrap below.
                let wide = ui.available_width() >= 4.0 * 116.0 + SLIDERS + 16.0;
                let side = if wide { SLIDERS } else { 0.0 };
                let per_row = (((ui.available_width() - side - 16.0) / 116.0) as usize).clamp(1, 4);
                ui.horizontal_wrapped(|ui| {
                    ui.label(egui::RichText::new(tr(l, "Anzeigen:", "Show:")).small().color(theme::muted()));
                    for (i, (label, _, _)) in items.iter().enumerate() {
                        ui.checkbox(&mut self.chart_show[i], *label);
                    }
                });
                let items: Vec<_> = items.into_iter().enumerate().filter(|(i, _)| self.chart_show[*i]).collect();
                ui.horizontal_wrapped(|ui| {
                // Gauges and the slider block share the width with equal gaps between them.
                ui.spacing_mut().item_spacing.x = 0.0;
                let cols = per_row.min(items.len().max(1)) as f32;
                let gap = ((ui.available_width() - cols * 108.0 - side) / cols).max(8.0);
                ui.vertical(|ui| {
                    for chunk in items.chunks(per_row) {
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = gap;
                            for (_i, (label, total, own)) in chunk {
                                ui.vertical(|ui| {
                                    Self::gauge(ui, label, *total, *own, na);
                                });
                            }
                        });
                    }
                });
                // Sliders sit at the right edge, or on their own line in a narrow card.
                if wide {
                    ui.add_space(gap);
                } else {
                    ui.end_row();
                }
                ui.vertical(|ui| {
                    ui.set_width(SLIDERS);
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.spacing_mut().slider_width = 180.0;
                    ui.label(egui::RichText::new(tr(l, "TidyFrame darf verwenden", "TidyFrame may use").to_uppercase()).small().color(theme::muted()).strong());
                    ui.horizontal_wrapped(|ui| {
                        ui.label("CPU");
                        if ui.add(egui::Slider::new(&mut self.limit, 1..=100).suffix(" %").trailing_fill(true)).changed() {
                            self.budget.set_percent(self.limit);
                            log::info(crate::tr!("CPU-Anteil auf {} % gestellt ({} von {} Kernen)", "CPU share set to {} % ({} of {} cores)", self.limit, self.budget.threads(), self.budget.cores()));
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.label("RAM");
                        if ui.add(egui::Slider::new(&mut self.ram_limit, 1..=90).suffix(" %").trailing_fill(true)).changed() {
                            self.budget.set_ram_percent(self.ram_limit);
                            log::info(crate::tr!("RAM-Limit auf {} % gestellt ({} MB für Bilddaten)", "RAM limit set to {} % ({} MB for image data)", self.ram_limit, self.budget.ram_cap_bytes() / 1_048_576));
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.label("GPU");
                        if ui.add(egui::Slider::new(&mut self.gpu_limit, 1..=100).suffix(" %").trailing_fill(true)).changed() {
                            self.budget.set_gpu_percent(self.gpu_limit);
                            log::info(crate::tr!("GPU-Anteil auf {} % gestellt", "GPU share set to {} %", self.gpu_limit));
                        }
                    });
                    ui.label(egui::RichText::new(tr(l, "GPU-Anteil wirkt bei der KI-Analyse (Inhaltsgruppen)", "GPU share applies to the AI analysis (content groups)")).small().color(theme::muted()));
                });
                });
            }
            ui.add_space(8.0);
            ui.label(egui::RichText::new(tr(l, "Verlauf der letzten 5 Minuten", "History of the last 5 minutes").to_uppercase()).small().color(theme::muted()).strong());
            // Room below the chart: the card's inner margin (14), its border and a little air.
            big_chart(ui, &self.hist, &mut self.chart_show, ["CPU", "RAM", "GPU", tr(l, "Datenträger", "Disk")], l, 24.0);
        });
    }

    /// Found content groups: after the analysis the user picks and names them; after sorting
    /// each group's folder can be opened.
    fn groups_card(&mut self, ui: &mut egui::Ui) {
        let l = self.lang;
        let Some(rep) = self.report.as_ref().filter(|r| r.by_class && !r.groups.is_empty()) else { return };
        let dry = rep.dry_run;
        let groups: Vec<(usize, f32, Vec<PathBuf>, String)> =
            rep.groups.iter().map(|g| (g.files.len(), g.cohesion, g.files.iter().take(5).cloned().collect(), g.name.clone())).collect();
        if self.group_choice.len() != groups.len() {
            self.group_choice = groups.iter().map(|g| (true, g.3.clone())).collect();
        }
        let ctx = ui.ctx().clone();
        let mut budget = 4usize;
        let mut open: Option<String> = None;
        theme::card(ui, tr(l, "Gefundene Gruppen", "Groups found"), |ui| {
            if dry {
                ui.label(tr(
                    l,
                    "TidyFrame hat diese Gruppen selbst gefunden. Hake an, welche übernommen werden, und ändere bei Bedarf den Namen. Nicht gewählte Bilder bleiben liegen.",
                    "TidyFrame found these groups by itself. Tick the ones to keep and change the name if you like. Images of unticked groups stay where they are.",
                ));
                ui.horizontal(|ui| {
                    if ui.small_button(tr(l, "Alle", "All")).clicked() {
                        self.group_choice.iter_mut().for_each(|c| c.0 = true);
                    }
                    if ui.small_button(tr(l, "Keine", "None")).clicked() {
                        self.group_choice.iter_mut().for_each(|c| c.0 = false);
                    }
                });
                ui.add_space(4.0);
            }
            // Fixed columns: [tick + name] [count] [samples] [folder], so the rows line up.
            // As many samples as fit, so the folder buttons never leave the card.
            let fit = ((ui.available_width() - 170.0 - 70.0 - 40.0 - 36.0) / 58.0).floor().clamp(1.0, 5.0) as usize;
            egui::Grid::new("groups_grid").num_columns(4).spacing([12.0, 6.0]).min_col_width(0.0).show(ui, |ui| {
                for (i, (n, cohesion, samples, name)) in groups.iter().enumerate() {
                    let samples = &samples[..samples.len().min(fit)];
                    ui.horizontal(|ui| {
                        ui.set_min_width(170.0);
                        ui.set_min_height(52.0);
                        if dry {
                            let c = &mut self.group_choice[i];
                            ui.checkbox(&mut c.0, "");
                            ui.add(egui::TextEdit::singleline(&mut c.1).desired_width(130.0));
                        } else {
                            ui.label(egui::RichText::new(name).strong());
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.set_min_width(70.0);
                        ui.set_min_height(52.0);
                        ui.label(format!("{n} {}", tr(l, "Bilder", "images")))
                            .on_hover_text(format!("{} {:.0} %", tr(l, "Sicherheit", "Confidence"), cohesion * 100.0));
                    });
                    ui.horizontal(|ui| {
                        for p in samples {
                            if let Some(t) = self.thumb(&ctx, p, &mut budget) {
                                ui.add(egui::Image::new(&t).fit_to_exact_size(egui::vec2(52.0, 52.0)).corner_radius(4.0))
                                    .on_hover_text(p.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default());
                            } else {
                                ui.add_sized([52.0, 52.0], egui::Label::new("…"));
                            }
                        }
                        // Fill the row up so the folder buttons stand in one column.
                        for _ in samples.len()..fit {
                            ui.add_space(52.0 + ui.spacing().item_spacing.x);
                        }
                    });
                    ui.horizontal(|ui| {
                    ui.set_min_height(52.0);
                    let tip = if dry { tr(l, "Ordner gibt es erst nach „Sortieren“", "The folder exists after “Sort”") } else { tr(l, "Ordner öffnen", "Open folder") };
                    if theme::folder_button(ui, !dry, tip).clicked() {
                        open = Some(name.clone());
                    }
                    });
                    ui.end_row();
                }
            });
        });
        ui.add_space(10.0);
        if let (Some(g), Some(root)) = (open, self.folder.clone()) {
            let p = [Lang::De, Lang::En].iter().map(|&x| root.join(Bucket::Subjects.rel(x)).join(&g)).find(|p| p.is_dir());
            match p {
                Some(p) => {
                    if let Err(e) = open_in_explorer(&p) {
                        self.message_ok = false;
                        self.message = format!("{}: {} ({e})", tr(l, "Ordner lässt sich nicht öffnen", "Cannot open the folder"), p.display());
                    }
                }
                None => {
                    self.message_ok = false;
                    self.message = format!("{}: {g}", tr(l, "Ordner nicht gefunden", "Folder not found"));
                }
            }
        }
    }

    fn thumb(&mut self, ctx: &egui::Context, path: &PathBuf, budget: &mut usize) -> Option<egui::TextureHandle> {
        if !self.thumbs.contains_key(path) {
            if *budget == 0 {
                ctx.request_repaint();
                return None;
            }
            *budget -= 1;
            // hashing::load reads camera RAW files (NEF …) through their embedded preview;
            // image::open could not, so every RAW showed only "…". Turned upright by EXIF.
            // After sorting the file lies somewhere else than the report's path says.
            let file = self.report.as_ref().and_then(|r| r.placed.get(path)).unwrap_or(path);
            let tex = crate::hashing::load(file).ok().map(|img| {
                let t = crate::hashing::upright(img.thumbnail(240, 240), crate::hashing::orientation(file)).to_rgba8();
                let size = [t.width() as usize, t.height() as usize];
                ctx.load_texture(path.to_string_lossy(), egui::ColorImage::from_rgba_unmultiplied(size, t.as_raw()), Default::default())
            });
            self.thumbs.insert(path.clone(), tex);
        }
        self.thumbs.get(path).cloned().flatten()
    }

    /// Image preview: original and copy (or similar image) side by side.
    fn gallery(&mut self, ui: &mut egui::Ui) {
        let l = self.lang;
        let Some(rep) = &self.report else { return };
        let mut pairs: Vec<(PathBuf, PathBuf, Bucket)> = rep.moves.iter().filter_map(|m| m.keep.clone().map(|k| (k, m.from.clone(), m.bucket))).collect();
        pairs.sort_by_key(|p| if p.2 == Bucket::Similar { 0 } else { 1 });
        pairs.truncate(60);
        if pairs.is_empty() {
            return;
        }
        ui.add_space(10.0);
        let ctx = ui.ctx().clone();
        let mut budget = 4usize;
        theme::card(ui, tr(l, "Vorschau: Original ↔ Fund", "Preview: original ↔ finding"), |ui| {
            egui::ScrollArea::vertical().id_salt("preview").max_height(340.0).auto_shrink([false, true]).show(ui, |ui| {
            let per_row = (((ui.available_width() - 4.0) / 262.0) as usize).max(1);
            for chunk in pairs.chunks(per_row) {
              ui.horizontal_top(|ui| {
                for (orig, found, bucket) in chunk {
                    let accent = if *bucket == Bucket::Similar { theme::blue() } else { theme::amber() };
                    egui::Frame::new()
                        .fill(theme::panel())
                        .stroke(Stroke::new(1.0_f32, accent.gamma_multiply(0.5)))
                        .corner_radius(egui::CornerRadius::same(10))
                        .inner_margin(egui::Margin::same(8))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                for (path, cap, col) in [
                                    (orig, tr(l, "Original", "Original"), theme::ok()),
                                    (found, if *bucket == Bucket::Similar { tr(l, "Ähnlich", "Similar") } else { tr(l, "Kopie", "Copy") }, accent),
                                ] {
                                    ui.vertical(|ui| {
                                        let tex = self.thumb(&ctx, path, &mut budget);
                                        let box_size = Vec2::new(110.0, 110.0);
                                        match tex {
                                            Some(t) => {
                                                let sz = t.size_vec2();
                                                let k = (box_size.x / sz.x).min(box_size.y / sz.y);
                                                ui.add(egui::Image::new(egui::load::SizedTexture::new(t.id(), sz * k)).corner_radius(6.0));
                                            }
                                            None => {
                                                let (r, _) = ui.allocate_exact_size(box_size, egui::Sense::hover());
                                                ui.painter().rect_filled(r, 6.0, theme::button());
                                                ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, "…", egui::FontId::proportional(18.0), theme::muted());
                                            }
                                        }
                                        ui.label(egui::RichText::new(cap).small().strong().color(col));
                                        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                                        let short: String = if name.chars().count() > 16 { format!("{}…", name.chars().take(15).collect::<String>()) } else { name };
                                        ui.label(egui::RichText::new(short).small().color(theme::muted()));
                                    });
                                }
                            });
                        });
                }
              });
            }
            });
        });
    }

    fn results(&mut self, ui: &mut egui::Ui) {
        let l = self.lang;
        let mut open_bucket: Option<Option<Bucket>> = None;
        if self.running {
            theme::card(ui, tr(l, "Fortschritt", "Progress"), |ui| {
                let p = &self.progress;
                let done = p.done.load(std::sync::atomic::Ordering::SeqCst);
                let total = p.total.load(std::sync::atomic::Ordering::SeqCst);
                let eta = p.eta_secs().map(|s| format!("{}:{:02}", s / 60, s % 60)).unwrap_or_else(|| "–".into());
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(format!("{:.0} %", p.percent())).monospace().size(18.0).strong());
                    ui.label(format!("{done}/{total} · {:.1} {} · {} {}", p.rate(), tr(l, "Bilder/s", "images/s"), tr(l, "Restzeit", "ETA"), eta));
                });
                timeline(ui, p.step(), p.percent() / 100.0, self.by_class, self.cull, !self.dry_run, false, l);
                ui.label(egui::RichText::new(p.current.lock().unwrap().clone()).small().color(theme::muted()));
            });
            ui.add_space(10.0);
        } else if let Some(rep) = &self.report {
            // The finished run keeps its timeline: what already ran is ticked; after an analysis
            // "Move" (= "Sort") is shown as still open.
            let (by_class, cull, dry, scanned) = (rep.by_class, rep.cull, rep.dry_run, rep.scanned);
            let n = if dry { self.planned_count() } else { rep.moves.len() };
            theme::card(ui, tr(l, "Fortschritt", "Progress"), |ui| {
                let head = if dry { tr(l, "Analyse fertig", "Analysis done") } else { tr(l, "Fertig", "Done") };
                let line = if !dry {
                    format!("{scanned} {} · {} · {}", tr(l, "Bilder geprüft", "images checked"), tr(l, "sortiert", "sorted"), tr(l, "Ordner können jetzt angesehen werden (Ordner-Symbol)", "folders can be reviewed now (folder icon)"))
                } else if n > 0 {
                    format!("{scanned} {} · {} {n} {}", tr(l, "Bilder geprüft", "images checked"), tr(l, "offen: „Sortieren“ verschiebt", "open: “Sort” moves"), tr(l, "Dateien", "files"))
                } else {
                    format!("{scanned} {} · {}", tr(l, "Bilder geprüft", "images checked"), tr(l, "nichts zu sortieren", "nothing to sort"))
                };
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(head).size(18.0).strong());
                    ui.label(line);
                });
                timeline(ui, Step::Done, 1.0, by_class, cull, true, dry && n > 0, l);
            });
            ui.add_space(10.0);
        } else {
            // Before the first run the timeline is shown too, with every step still open.
            theme::card(ui, tr(l, "Fortschritt", "Progress"), |ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(tr(l, "Bereit", "Ready")).size(18.0).strong());
                    let line = if self.folder.is_some() {
                        tr(l, "noch nichts gelaufen · „Analysieren“ startet", "nothing has run yet · “Analyze” starts")
                    } else {
                        tr(l, "noch nichts gelaufen · erst einen Ordner wählen", "nothing has run yet · choose a folder first")
                    };
                    ui.label(line);
                });
                timeline(ui, Step::Idle, 0.0, self.by_class, self.cull, true, false, l);
            });
            ui.add_space(10.0);
        }
        if !self.message.is_empty() {
            theme::card(ui, tr(l, "Meldung", "Message"), |ui| {
                let color = if self.message_ok { theme::accent() } else { theme::danger() };
                ui.colored_label(color, &self.message);
                if let Some(url) = self.update_url.clone() {
                    ui.horizontal(|ui| {
                        if self.update_downloading {
                            let size = self.update_setup.as_ref().map(|a| a.size).unwrap_or(0).max(1);
                            let got = self.update_bytes.load(std::sync::atomic::Ordering::Relaxed);
                            ui.add(egui::ProgressBar::new(got as f32 / size as f32).desired_width(220.0).text(format!("{} / {} MB", got >> 20, size >> 20)));
                        } else if !self.running && self.update_setup.is_some() {
                            let hint = tr(
                                l,
                                "Lädt den Installer, prüft die Prüfsumme, schließt TidyFrame, installiert in diesen Ordner und startet die neue Version.",
                                "Downloads the installer, checks its checksum, closes TidyFrame, installs into this folder and starts the new version.",
                            );
                            if theme::primary_button(ui, true, tr(l, "Jetzt installieren", "Install now")).on_hover_text(hint).clicked() {
                                self.start_update_download(ui.ctx().clone());
                            }
                        }
                        if ui.button(tr(l, "Download-Seite öffnen", "Open the download page")).clicked() {
                            if let Err(e) = open_in_explorer(std::path::Path::new(&url)) {
                                log::error(format!("{url}: {e}"));
                            }
                        }
                    });
                }
            });
            ui.add_space(10.0);
        }
        self.groups_card(ui);
        if let Some(rep) = &self.report {
            theme::card(ui, tr(l, "Ergebnis", "Result"), |ui| {
                let stay = rep.scanned.saturating_sub(rep.moves.len());
                let heading = if rep.dry_run {
                    tr(l, "Analyse fertig, es wurde noch nichts verändert. Mit „Sortieren“ (links unter dem Ordner) werden die Dateien in die Ordner verschoben.", "Analysis done, nothing was changed yet. Click “Sort” (left, below the folder) to move the files into the folders.")
                } else {
                    tr(l, "Fertig. Die Dateien wurden verschoben, nichts wurde gelöscht.", "Done. Files were moved, nothing was deleted.")
                };
                ui.label(egui::RichText::new(heading).strong());
                ui.label(format!(
                    "{} {} {} {} {} {}.",
                    rep.scanned,
                    tr(l, "Bilder geprüft:", "images checked:"),
                    stay,
                    tr(l, "bleiben unverändert liegen,", "stay where they are,"),
                    rep.moves.len(),
                    if rep.dry_run { tr(l, "würden verschoben", "would be moved") } else { tr(l, "wurden verschoben", "were moved") }
                ));
                ui.add_space(4.0);
                let k = self.report_at.map(|t| (t.elapsed().as_secs_f32() / 0.9).clamp(0.0, 1.0)).unwrap_or(1.0);
                let e = 1.0 - (1.0 - k).powi(3);
                if k < 1.0 {
                    ui.ctx().request_repaint();
                }
                let avail = ui.available_width();
                let per_row = ((avail / 140.0) as usize).clamp(1, 4);
                let w = (avail - 10.0 * (per_row as f32 - 1.0) - 1.0) / per_row as f32;
                let tiles = [
                    (Some(Bucket::Duplicates), rep.count(Bucket::Duplicates) as f32, theme::amber(), tr(l, "Kopien", "Copies"), tr(l, "sicher löschbar", "safe to delete")),
                    (Some(Bucket::Similar), rep.count(Bucket::Similar) as f32, theme::blue(), tr(l, "Ähnlich", "Similar"), tr(l, "bitte selbst ansehen", "please review")),
                    (Some(Bucket::Errors), rep.count(Bucket::Errors) as f32, theme::danger(), tr(l, "Defekt", "Broken"), tr(l, "nicht lesbar", "unreadable")),
                    (None, stay as f32, theme::ok(), tr(l, "Bleiben", "Kept"), tr(l, "unverändert", "untouched")),
                ];
                let subject_tiles = [(
                    Some(Bucket::Subjects),
                    rep.count(Bucket::Subjects) as f32,
                    theme::violet(),
                    tr(l, "Gruppen", "Groups"),
                    tr(l, "motive/…", "subjects/…"),
                )];
                let (rejected, selected) = match (&self.review, rep.dry_run) {
                    (Some(rv), true) => {
                        let (k, o) = rv.counts();
                        (o, k)
                    }
                    _ => (rep.count(Bucket::Rejected), rep.count(Bucket::Selected)),
                };
                let cull_tiles = [
                    (Some(Bucket::Rejected), rejected as f32, theme::danger(), tr(l, "Aussortiert", "Rejected"), tr(l, "unbrauchbar", "unusable")),
                    (Some(Bucket::Selected), selected as f32, theme::ok(), tr(l, "Verwendet", "Selected"), tr(l, "brauchbar", "usable")),
                ];
                let tiles: Vec<_> = tiles.into_iter().chain(subject_tiles.into_iter().filter(|_| rep.by_class)).chain(cull_tiles.into_iter().filter(|_| rep.cull)).collect();
                let tip = tr(l, "Klicken: Ordner im Explorer öffnen", "Click to open the folder in Explorer");
                for row in tiles.chunks(per_row) {
                    ui.horizontal(|ui| {
                        for (b, v, c, t, h) in row {
                            if stat_tile(ui, w, v * e, *c, t, h, tip).clicked() {
                                open_bucket = Some(*b);
                            }
                        }
                    });
                }
                if rep.moves.is_empty() {
                    ui.label(tr(l, "Nichts zu tun: keine Duplikate, keine ähnlichen, keine defekten Bilder.", "Nothing to do: no duplicates, similar or broken images."));
                }
                ui.add_space(4.0);
                egui::CollapsingHeader::new(tr(l, "Einzelheiten", "Details")).show(ui, |ui| {
                    for m in rep.moves.iter().take(2000) {
                        let tag = match m.bucket {
                            Bucket::Duplicates => "=",
                            Bucket::Similar => "≈",
                            Bucket::Errors => "!",
                            _ => "→",
                        };
                        ui.monospace(format!("{tag} {}{}", m.from.display(), m.keep.as_ref().map(|k| format!("  ←  {}", k.display())).unwrap_or_default()));
                    }
                });
            });
            self.gallery(ui);
        } else if !self.running {
            theme::card(ui, tr(l, "Ergebnis", "Result"), |ui| {
                ui.label(egui::RichText::new(tr(l, "Wähle einen Ordner (oder ziehe ihn ins Fenster). Dann „Analysieren“ (verändert nichts) und „Sortieren“ – oder „Alles in Root verschieben …“.", "Choose a folder (or drop it into the window). Then “Analyze” (changes nothing) and “Sort” – or “Move all to root …”.")).color(theme::muted()));
            });
        }
        if let (Some(b), Some(root)) = (open_bucket, self.folder.clone()) {
            // Target folder of the category (in the run's language or the current one), otherwise the chosen folder itself.
            let target = match b {
                Some(b) => [b.rel(Lang::De), b.rel(Lang::En)].iter().map(|d| root.join(d)).find(|p| p.is_dir()),
                None => Some(root.clone()),
            };
            match target {
                Some(p) => {
                    log::info(crate::tr!("Öffne Ordner im Explorer: {}", "Opening folder in Explorer: {}", p.display()));
                    if let Err(e) = open_in_explorer(&p) {
                        log::error(crate::tr!("Ordner lässt sich nicht öffnen: {} ({})", "Cannot open the folder: {} ({})", p.display(), e));
                        self.message_ok = false;
                        self.message = format!("{}: {}", tr(l, "Ordner lässt sich nicht öffnen", "Cannot open the folder"), p.display());
                    }
                }
                None => {
                    self.message_ok = false;
                    self.message = tr(l, "Dieser Ordner existiert noch nicht: Die Analyse verschiebt nichts. Klicke auf „Sortieren“, dann entsteht er.", "This folder does not exist yet: the analysis moves nothing. Click “Sort” and it will be created.").to_string();
                }
            }
        }
    }
}

/// Opens the window. `by_class`, `cull` and `lang` come from the command line (`--by-class`, `--cull`, `--lang`).
pub fn run(folder: Option<PathBuf>, autostart: bool, by_class: bool, cull: bool, lang: Lang) -> eframe::Result<()> {
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size(SIZE)
            .with_min_inner_size(LEAST_SIZE)
            .with_drag_and_drop(true)
            .with_icon(window_icon()),
        ..Default::default()
    };
    eframe::run_native(concat!("TidyFrame ", env!("CARGO_PKG_VERSION")), opts, Box::new(move |cc| { Ok(Box::new({ let mut a = App::new(folder.clone()); a.look.use_it(&cc.egui_ctx); #[cfg(windows)] { a.fit = crate::window_fit::ScreenFit::new(cc); } a.autostart = autostart; a.by_class |= by_class; if autostart { a.cull = cull } else { a.cull |= cull }; a.lang = lang; a })) }))
}

/// Window and taskbar icon (the same file that is embedded into the EXE).
fn window_icon() -> egui::IconData {
    image::load_from_memory_with_format(include_bytes!("../packaging/tidyframe.ico"), image::ImageFormat::Ico)
        .map(|i| {
            let i = i.to_rgba8();
            egui::IconData { width: i.width(), height: i.height(), rgba: i.into_raw() }
        })
        .unwrap_or_default()
}
