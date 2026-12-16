use crate::config::{Bucket, Config, Lang, ALL_BUCKETS};
use crate::execute;
use crate::pipeline::{self, Progress, Report, Step};
use crate::resources::{Budget, Monitor, Stats};
use eframe::egui;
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

    fn tr(&self, de: &'static str, en: &'static str) -> &'static str {
        if self.lang == Lang::De { de } else { en }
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

    fn usage_bar(ui: &mut egui::Ui, label: &str, total: f32, own: f32) {
        ui.label(label);
        ui.add(
            egui::ProgressBar::new((total / 100.0).clamp(0.0, 1.0))
                .text(format!("PC {:.0} %  ·  TidyFrame {:.0} %", total, own))
                .desired_width(ui.available_width()),
        );
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _f: &mut eframe::Frame) {
        if self.last_sample.elapsed() > Duration::from_millis(1000) {
            self.stats = self.monitor.sample();
            self.last_sample = Instant::now();
        }
        ctx.request_repaint_after(Duration::from_millis(500));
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

        egui::CentralPanel::default().show(ctx, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.heading("TidyFrame");
                    ui.separator();
                    ui.selectable_value(&mut self.lang, Lang::De, "Deutsch");
                    ui.selectable_value(&mut self.lang, Lang::En, "English");
                });
                ui.separator();
                if ui.available_width() >= 820.0 {
                    // Breit: Einstellungen links, Fortschritt und Ergebnis rechts.
                    ui.columns(2, |cols| {
                        self.controls(&mut cols[0]);
                        self.results(&mut cols[1]);
                    });
                } else {
                    self.controls(ui);
                    self.results(ui);
                }
            });
        });
    }
}

impl App {
    fn controls(&mut self, ui: &mut egui::Ui) {
                // Ordner
                ui.horizontal_wrapped(|ui| {
                    if ui.add_enabled(!self.running, egui::Button::new(self.tr("Ordner wählen …", "Choose folder …"))).clicked() {
                        if let Some(p) = rfd::FileDialog::new().pick_folder() {
                            self.folder = Some(p);
                        }
                    }
                    match &self.folder {
                        Some(p) => ui.monospace(p.display().to_string()),
                        None => ui.weak(self.tr("… oder Ordner hierher ziehen", "… or drop a folder here")),
                    };
                });

                ui.add_space(6.0);
                let dry_label = self.tr("Trockenlauf (nur anzeigen, nichts verschieben)", "Dry run (preview only, move nothing)");
                ui.checkbox(&mut self.dry_run, dry_label);
                ui.horizontal_wrapped(|ui| {
                    ui.label(self.tr("Ähnlichkeit (Abstand)", "Similarity (distance)"));
                    ui.add(egui::Slider::new(&mut self.threshold, 0..=16));
                });

                // Leistung
                ui.add_space(8.0);
                ui.group(|ui| {
                    ui.strong(self.tr("Leistung des PCs", "PC performance"));
                    let s = self.stats;
                    Self::usage_bar(ui, "CPU", s.cpu_total, s.cpu_self);
                    Self::usage_bar(ui, "RAM", s.ram_total, s.ram_self);
                    match s.gpu {
                        Some(g) => Self::usage_bar(ui, "GPU", g, 0.0),
                        None => {
                            ui.label("GPU");
                            ui.weak(self.tr("nicht auslesbar", "not available"));
                        }
                    }
                    ui.add_space(4.0);
                    ui.label(self.tr("TidyFrame darf verwenden:", "TidyFrame may use:"));
                    if ui.add(egui::Slider::new(&mut self.limit, 1..=100).suffix(" %").trailing_fill(true)).changed() {
                        self.budget.set_percent(self.limit);
                    }
                    ui.weak(format!(
                        "{} {} / {}",
                        self.tr("Rechenkerne:", "Cores:"),
                        self.budget.threads(),
                        self.budget.cores()
                    ));
                });

                // Start / Abbruch
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    if self.running {
                        if ui.button(self.tr("Abbrechen", "Cancel")).clicked() {
                            self.progress.cancel.store(true, std::sync::atomic::Ordering::SeqCst);
                        }
                    } else if ui
                        .add_enabled(self.folder.is_some(), egui::Button::new(if self.dry_run { self.tr("Plan erstellen", "Create plan") } else { self.tr("Sortieren", "Sort") }))
                        .clicked()
                    {
                        self.start();
                    }
                    if ui.add_enabled(!self.running && self.folder.is_some(), egui::Button::new(self.tr("Letzten Lauf rückgängig", "Undo last run"))).clicked() {
                        self.message = match execute::undo_last(self.folder.as_ref().unwrap()) {
                            Ok(n) => format!("{} {}", n, self.tr("Dateien zurückgeholt", "files restored")),
                            Err(e) => e.to_string(),
                        };
                    }
                });

    }

    fn results(&mut self, ui: &mut egui::Ui) {
                if self.running {
                    let p = &self.progress;
                    let name = match p.step() {
                        Step::Scan => self.tr("Suchen", "Scanning"),
                        Step::Analyze => self.tr("Analysieren", "Analyzing"),
                        Step::Plan => self.tr("Planen", "Planning"),
                        Step::Move => self.tr("Verschieben", "Moving"),
                        _ => "",
                    };
                    let done = p.done.load(std::sync::atomic::Ordering::SeqCst);
                    let total = p.total.load(std::sync::atomic::Ordering::SeqCst);
                    ui.add(egui::ProgressBar::new(p.percent() / 100.0).text(format!("{name}: {done}/{total} · {:.0} %", p.percent())));
                    let eta = p.eta_secs().map(|s| format!("{}:{:02}", s / 60, s % 60)).unwrap_or_else(|| "–".into());
                    ui.label(format!("{:.1} {} · {} {}", p.rate(), self.tr("Bilder/s", "images/s"), self.tr("Restzeit", "ETA"), eta));
                    ui.weak(p.current.lock().unwrap().clone());
                }
                if !self.message.is_empty() {
                    ui.colored_label(egui::Color32::LIGHT_RED, &self.message);
                }

                if let Some(rep) = &self.report {
                    ui.add_space(8.0);
                    ui.separator();
                    ui.strong(format!(
                        "{}: {} · {} {}",
                        self.tr("Gefunden", "Found"),
                        rep.scanned,
                        rep.moves.len(),
                        if rep.dry_run { self.tr("würden verschoben", "would be moved") } else { self.tr("verschoben", "moved") }
                    ));
                    for b in ALL_BUCKETS {
                        ui.label(format!("{}: {}", b.dir(self.lang), rep.count(b)));
                    }
                    ui.add_space(4.0);
                    egui::CollapsingHeader::new(self.tr("Einzelheiten", "Details")).show(ui, |ui| {
                        for m in rep.moves.iter().take(2000) {
                            let tag = match m.bucket {
                                Bucket::Duplicates => "=",
                                Bucket::Similar => "≈",
                                Bucket::Errors => "!",
                            };
                            ui.monospace(format!("{tag} {}", m.from.display()));
                        }
                    });
                }
    }
}

pub fn run(folder: Option<PathBuf>) -> eframe::Result<()> {
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1000.0, 640.0])
            .with_min_inner_size([360.0, 480.0])
            .with_drag_and_drop(true),
        ..Default::default()
    };
    eframe::run_native("TidyFrame", opts, Box::new(move |_| Ok(Box::new(App::new(folder.clone())))))
}
