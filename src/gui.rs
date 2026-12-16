use crate::config::{Bucket, Config, Lang, ALL_BUCKETS};
use crate::execute;
use crate::log::{self, Level};
use crate::pipeline::{self, Progress, Report, Step};
use crate::resources::{Budget, Monitor, Stats};
use crate::theme;
use eframe::egui::{self, Color32, Pos2, Shape, Stroke, Vec2};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

type Shared = Arc<Mutex<Option<Result<Report, String>>>>;

pub struct App {
    folder: Option<PathBuf>,
    dry_run: bool,
    lang: Lang,
    threshold: u32,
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
    monitor: Monitor,
    stats: Stats,
    last_sample: Instant,
}

impl App {
    pub fn new(folder: Option<PathBuf>) -> Self {
        App {
            folder,
            dry_run: true,
            lang: Lang::De,
            threshold: 6,
            limit: 75,
            ram_limit: 25,
            gpu_limit: 75,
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
            monitor: Monitor::new(),
            stats: Stats::default(),
            last_sample: Instant::now() - Duration::from_secs(5),
        }
    }

    fn start(&mut self) {
        let Some(root) = self.folder.clone() else { return };
        let mut cfg = Config::new(root);
        cfg.dry_run = self.dry_run;
        cfg.lang = self.lang;
        cfg.similar_threshold = self.threshold;
        let (budget, progress, result) = (self.budget.clone(), self.progress.clone(), self.result.clone());
        self.running = true;
        self.report = None;
        self.message.clear();
        std::thread::spawn(move || {
            let r = pipeline::run(&cfg, &budget, &progress).map_err(|e| e.to_string());
            *result.lock().unwrap() = Some(r);
        });
    }

    /// Runder Messer; Farbe wechselt mit der Last (grün → gelb → rot). Innerer Bogen: Anteil von TidyFrame.
    fn gauge(ui: &mut egui::Ui, label: &str, total: Option<f32>, own: Option<f32>, na: &str) {
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(108.0, 122.0), egui::Sense::hover());
        let painter = ui.painter_at(rect);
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
        let track = ui.visuals().widgets.noninteractive.bg_fill.gamma_multiply(1.6);
        painter.add(Shape::line(arc(r, 1.0), Stroke::new(10.0_f32, track)));
        let text_col = ui.visuals().text_color();
        match total {
            Some(t) => {
                painter.add(Shape::line(arc(r, t / 100.0), Stroke::new(10.0_f32, load_color(t))));
                if let Some(o) = own {
                    painter.add(Shape::line(arc(r - 11.0, o / 100.0), Stroke::new(4.0_f32, Color32::from_rgb(70, 150, 255))));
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
        let min = self.log_level;
        let follow = self.log_follow;
        log::with_entries(|all| {
            let idx: Vec<usize> = (0..all.len()).filter(|&i| all[i].level >= min).collect();
            let row_h = ui.text_style_height(&egui::TextStyle::Monospace);
            egui::ScrollArea::both().auto_shrink([false, false]).stick_to_bottom(follow).show_rows(ui, row_h, idx.len(), |ui, range| {
                for i in range {
                    let e = &all[idx[i]];
                    let col = match e.level {
                        Level::Error => Color32::LIGHT_RED,
                        Level::Warn => Color32::from_rgb(230, 190, 60),
                        Level::Debug => ui.visuals().text_color().gamma_multiply(0.55),
                        Level::Info => ui.visuals().text_color(),
                    };
                    ui.add(egui::Label::new(egui::RichText::new(e.line()).monospace().color(col)).extend());
                }
            });
        });
    }
}

fn tr(l: Lang, de: &'static str, en: &'static str) -> &'static str {
    if l == Lang::De { de } else { en }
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
        crate::config::set_lang(self.lang);
        if self.last_sample.elapsed() > Duration::from_millis(1000) {
            self.stats = self.monitor.sample();
            self.last_sample = Instant::now();
        }
        ctx.request_repaint_after(Duration::from_millis(500));
        if self.autostart {
            self.autostart = false;
            self.start();
        }
        if let Some(f) = ctx.input(|i| i.raw.dropped_files.first().and_then(|d| d.path.clone())) {
            self.folder = Some(if f.is_dir() { f } else { f.parent().map(|p| p.to_path_buf()).unwrap_or(f) });
        }
        if let Some(r) = self.result.lock().unwrap().take() {
            self.running = false;
            match r {
                Ok(rep) => self.report = Some(rep),
                Err(e) => self.message = e,
            }
        }

        let l = self.lang;
        let step = self.progress.step();
        let stage = match step {
            Step::Scan => tr(l, "Suchen", "Scanning"),
            Step::Quick => tr(l, "Stufe 1: Schnellprüfung", "Stage 1: quick check"),
            Step::Exact => tr(l, "Stufe 2: Inhalt vergleichen", "Stage 2: compare content"),
            Step::Decode => tr(l, "Stufe 3: Bilder grob prüfen", "Stage 3: coarse image check"),
            Step::Refine => tr(l, "Stufe 4: unklare Fälle fein prüfen", "Stage 4: fine check of unclear cases"),
            Step::Plan => tr(l, "Planen", "Planning"),
            Step::Move => tr(l, "Verschieben", "Moving"),
            _ => tr(l, "Läuft", "Running"),
        };

        // Kopfzeile
        egui::TopBottomPanel::top("header")
            .frame(egui::Frame::new().fill(theme::PANEL).inner_margin(egui::Margin::symmetric(16, 10)).stroke(Stroke::new(1.0_f32, theme::BORDER)))
            .show(ctx, |ui| {
                let title = |app: &Self, ui: &mut egui::Ui| {
                    ui.label(egui::RichText::new("TidyFrame").size(20.0).strong());
                    if app.running {
                        theme::pill(ui, theme::ACCENT, stage);
                    } else if app.report.is_some() {
                        theme::pill(ui, Color32::from_rgb(60, 190, 90), tr(l, "Fertig", "Done"));
                    } else {
                        theme::pill(ui, theme::MUTED, tr(l, "Bereit", "Ready"));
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
            });

        // Statuszeile
        egui::TopBottomPanel::bottom("status")
            .exact_height(26.0)
            .frame(egui::Frame::new().fill(theme::PANEL).inner_margin(egui::Margin::symmetric(16, 4)))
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
                    .color(theme::MUTED),
                );
            });

        if self.show_log {
            egui::TopBottomPanel::bottom("log")
                .resizable(true)
                .default_height(190.0)
                .min_height(80.0)
                .frame(egui::Frame::new().fill(theme::PANEL).inner_margin(egui::Margin::symmetric(16, 8)).stroke(Stroke::new(1.0_f32, theme::BORDER)))
                .show(ctx, |ui| {
                    self.log_panel(ui);
                });
        }
        egui::CentralPanel::default().frame(egui::Frame::new().fill(theme::BG).inner_margin(egui::Margin::same(16))).show(ctx, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                if ui.available_width() >= 820.0 {
                    // Breit: Einstellungen links, Fortschritt und Ergebnis rechts.
                    ui.columns(2, |cols| {
                        self.controls(&mut cols[0]);
                        self.results(&mut cols[1]);
                    });
                } else {
                    self.controls(ui);
                    ui.add_space(10.0);
                    self.results(ui);
                }
            });
        });
    }
}

impl App {
    fn header_controls(&mut self, ui: &mut egui::Ui) {
        let l = self.lang;
        if self.running {
            if ui.button(tr(l, "Abbrechen", "Cancel")).clicked() {
                self.progress.cancel.store(true, std::sync::atomic::Ordering::SeqCst);
            }
        } else {
            let label = if self.dry_run { tr(l, "Plan erstellen", "Create plan") } else { tr(l, "Sortieren", "Sort") };
            if theme::primary_button(ui, self.folder.is_some(), label).clicked() {
                self.start();
            }
        }
        ui.selectable_value(&mut self.lang, Lang::En, "EN");
        ui.selectable_value(&mut self.lang, Lang::De, "DE");
        ui.checkbox(&mut self.show_log, tr(l, "Protokoll", "Log"));
    }

    fn controls(&mut self, ui: &mut egui::Ui) {
        let l = self.lang;
        theme::card(ui, tr(l, "Ordner", "Folder"), |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui.add_enabled(!self.running, egui::Button::new(tr(l, "Ordner wählen …", "Choose folder …"))).clicked() {
                    if let Some(p) = rfd::FileDialog::new().pick_folder() {
                        self.folder = Some(p);
                    }
                }
                if ui.add_enabled(!self.running && self.folder.is_some(), egui::Button::new(tr(l, "Letzten Lauf rückgängig", "Undo last run"))).clicked() {
                    self.message = match execute::undo_last(self.folder.as_ref().unwrap()) {
                        Ok(n) => format!("{} {}", n, tr(l, "Dateien zurückgeholt", "files restored")),
                        Err(e) => e.to_string(),
                    };
                }
            });
            match &self.folder {
                Some(p) => ui.label(egui::RichText::new(p.display().to_string()).monospace()),
                None => ui.label(egui::RichText::new(tr(l, "… oder Ordner hierher ziehen", "… or drop a folder here")).color(theme::MUTED)),
            };
        });
        ui.add_space(10.0);
        theme::card(ui, tr(l, "Optionen", "Options"), |ui| {
            let dry_label = tr(l, "Trockenlauf (nur anzeigen, nichts verschieben)", "Dry run (preview only, move nothing)");
            ui.checkbox(&mut self.dry_run, dry_label);
            ui.horizontal_wrapped(|ui| {
                ui.label(tr(l, "Ähnlichkeit (Abstand)", "Similarity (distance)"));
                ui.add(egui::Slider::new(&mut self.threshold, 0..=16));
            });
        });
        ui.add_space(10.0);
        theme::card(ui, tr(l, "Leistung des PCs (blau innen: TidyFrame)", "PC performance (blue inner arc: TidyFrame)"), |ui| {
            let s = self.stats;
            let na = tr(l, "nicht auslesbar", "not available");
            ui.horizontal_wrapped(|ui| {
                Self::gauge(ui, "CPU", Some(s.cpu_total), Some(s.cpu_self), na);
                Self::gauge(ui, "RAM", Some(s.ram_total), Some(s.ram_self), na);
                Self::gauge(ui, "GPU", s.gpu, None, na);
                Self::gauge(ui, tr(l, "Datenträger", "Disk"), s.disk, None, na);
            });
            ui.add_space(6.0);
            ui.label(egui::RichText::new(tr(l, "TidyFrame darf verwenden", "TidyFrame may use").to_uppercase()).small().color(theme::MUTED).strong());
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
            ui.label(egui::RichText::new(tr(l, "GPU-Anteil wirkt bei der KI-Analyse (v0.2)", "GPU share applies to AI analysis (v0.2)")).small().color(theme::MUTED));
        });
    }

    fn results(&mut self, ui: &mut egui::Ui) {
        let l = self.lang;
        if self.running {
            theme::card(ui, tr(l, "Fortschritt", "Progress"), |ui| {
                let p = &self.progress;
                let done = p.done.load(std::sync::atomic::Ordering::SeqCst);
                let total = p.total.load(std::sync::atomic::Ordering::SeqCst);
                ui.label(egui::RichText::new(format!("{:.0} %", p.percent())).monospace().size(28.0).strong());
                ui.add(egui::ProgressBar::new(p.percent() / 100.0).fill(theme::ACCENT).desired_width(ui.available_width()));
                let eta = p.eta_secs().map(|s| format!("{}:{:02}", s / 60, s % 60)).unwrap_or_else(|| "–".into());
                ui.label(format!("{done}/{total} · {:.1} {} · {} {}", p.rate(), tr(l, "Bilder/s", "images/s"), tr(l, "Restzeit", "ETA"), eta));
                ui.label(egui::RichText::new(p.current.lock().unwrap().clone()).small().color(theme::MUTED));
            });
            ui.add_space(10.0);
        }
        if !self.message.is_empty() {
            theme::card(ui, tr(l, "Meldung", "Message"), |ui| {
                ui.colored_label(Color32::LIGHT_RED, &self.message);
            });
            ui.add_space(10.0);
        }
        if let Some(rep) = &self.report {
            theme::card(ui, tr(l, "Ergebnis", "Result"), |ui| {
                let stay = rep.scanned.saturating_sub(rep.moves.len());
                let heading = if rep.dry_run {
                    tr(l, "Das ist nur ein Plan, es wurde nichts verändert.", "This is only a plan, nothing was changed.")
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
                let explain = |b: Bucket| match (b, l) {
                    (Bucket::Duplicates, Lang::De) => "exakt gleiche Datei wie ein Original, sicher löschbar",
                    (Bucket::Duplicates, Lang::En) => "exact same file as an original, safe to delete",
                    (Bucket::Similar, Lang::De) => "sieht fast gleich aus wie ein Original, bitte selbst ansehen",
                    (Bucket::Similar, Lang::En) => "looks almost like an original, please review yourself",
                    (Bucket::Errors, Lang::De) => "Datei ist kaputt oder nicht lesbar",
                    (Bucket::Errors, Lang::En) => "file is broken or unreadable",
                };
                for b in ALL_BUCKETS {
                    let n = rep.count(b);
                    if n > 0 {
                        ui.label(format!("• {} × {} „{}“: {}", n, tr(l, "Ordner", "folder"), b.dir(l), explain(b)));
                    }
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
                        };
                        ui.monospace(format!("{tag} {}{}", m.from.display(), m.keep.as_ref().map(|k| format!("  ←  {}", k.display())).unwrap_or_default()));
                    }
                });
            });
        } else if !self.running {
            theme::card(ui, tr(l, "Ergebnis", "Result"), |ui| {
                ui.label(egui::RichText::new(tr(l, "Wähle einen Ordner und erstelle einen Plan. Erst im Trockenlauf wird nichts verändert.", "Choose a folder and create a plan. A dry run changes nothing.")).color(theme::MUTED));
            });
        }
    }
}

pub fn run(folder: Option<PathBuf>, autostart: bool) -> eframe::Result<()> {
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1000.0, 640.0])
            .with_min_inner_size([360.0, 480.0])
            .with_drag_and_drop(true),
        ..Default::default()
    };
    eframe::run_native("TidyFrame", opts, Box::new(move |cc| { crate::theme::apply(&cc.egui_ctx); Ok(Box::new({ let mut a = App::new(folder.clone()); a.autostart = autostart; a })) }))
}
