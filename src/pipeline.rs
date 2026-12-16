use crate::config::{Bucket, Config};
use crate::execute;
use crate::hashing::{analyze, Analysis, Cache};
use crate::log;
use crate::plan::{self, Item, PlannedMove};
use crate::resources::Budget;
use crate::scan::{self, FileEntry};
use anyhow::{bail, Result};
use rayon::prelude::*;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Idle,
    Scan,
    Analyze,
    Plan,
    Move,
    Done,
}

/// Geteilter Fortschritt; GUI und CLI lesen ihn.
pub struct Progress {
    pub step: Mutex<Step>,
    pub done: AtomicUsize,
    pub total: AtomicUsize,
    pub current: Mutex<String>,
    pub cancel: AtomicBool,
    started: Mutex<Instant>,
}

impl Default for Progress {
    fn default() -> Self {
        Progress {
            step: Mutex::new(Step::Idle),
            done: AtomicUsize::new(0),
            total: AtomicUsize::new(0),
            current: Mutex::new(String::new()),
            cancel: AtomicBool::new(false),
            started: Mutex::new(Instant::now()),
        }
    }
}

impl Progress {
    fn begin(&self, s: Step, total: usize) {
        *self.step.lock().unwrap() = s;
        self.done.store(0, Ordering::SeqCst);
        self.total.store(total, Ordering::SeqCst);
        *self.started.lock().unwrap() = Instant::now();
    }
    pub fn step(&self) -> Step {
        *self.step.lock().unwrap()
    }
    pub fn percent(&self) -> f32 {
        let t = self.total.load(Ordering::SeqCst);
        if t == 0 { 0.0 } else { self.done.load(Ordering::SeqCst) as f32 / t as f32 * 100.0 }
    }
    pub fn rate(&self) -> f32 {
        let secs = self.started.lock().unwrap().elapsed().as_secs_f32().max(0.001);
        self.done.load(Ordering::SeqCst) as f32 / secs
    }
    pub fn eta_secs(&self) -> Option<u64> {
        let r = self.rate();
        let left = self.total.load(Ordering::SeqCst).saturating_sub(self.done.load(Ordering::SeqCst));
        (r > 0.01).then(|| (left as f32 / r) as u64)
    }
}

#[derive(Debug, Default, Clone)]
pub struct Report {
    pub scanned: usize,
    pub moves: Vec<PlannedMove>,
    pub applied: usize,
    pub dry_run: bool,
}

impl Report {
    pub fn count(&self, b: Bucket) -> usize {
        self.moves.iter().filter(|m| m.bucket == b).count()
    }
}

pub fn run(cfg: &Config, budget: &Budget, progress: &Arc<Progress>) -> Result<Report> {
    if !cfg.root.is_dir() {
        bail!("Ordner nicht gefunden: {}", cfg.root.display());
    }
    progress.cancel.store(false, Ordering::SeqCst);
    log::set_file(&cfg.root.join(crate::config::STATE_DIR).join("log.txt"));
    log::info(format!(
        "Start: {} | {} | Ähnlichkeit ≤ {} | Rechenkerne {}/{} ({} %) | RAM-Limit {} % ({} MB) | GPU-Anteil {} %",
        cfg.root.display(),
        if cfg.dry_run { "Trockenlauf" } else { "echtes Verschieben" },
        cfg.similar_threshold,
        budget.threads(),
        budget.cores(),
        budget.percent(),
        budget.ram_percent(),
        budget.ram_cap_bytes() / 1_048_576,
        budget.gpu_percent()
    ));
    progress.begin(Step::Scan, 0);
    let files = scan::scan(&cfg.root);
    let cache = Cache::load(&cfg.root);
    let cached = files.iter().filter(|f| cache.get(f).is_some()).count();
    log::info(format!("Gefunden: {} Bilder, davon {} unverändert im Cache (werden nicht erneut gelesen)", files.len(), cached));

    progress.begin(Step::Analyze, files.len());
    let pool = rayon::ThreadPoolBuilder::new().num_threads(budget.cores()).build()?;
    let results: Vec<Option<(FileEntry, Analysis)>> = pool.install(|| {
        files
            .par_iter()
            .map(|f| {
                if progress.cancel.load(Ordering::SeqCst) {
                    return None;
                }
                let _permit = budget.acquire();
                let a = match cache.get(f) {
                    Some(a) => {
                        log::debug(format!("Cache: {}", f.path.display()));
                        a.clone()
                    }
                    None => {
                        let _mem = budget.acquire_mem(f.size);
                        let t = std::time::Instant::now();
                        let a = analyze(f);
                        log::debug(format!(
                            "Analysiert: {} ({} KB, {} ms, blake3 {}…, dHash {})",
                            f.path.display(),
                            f.size / 1024,
                            t.elapsed().as_millis(),
                            a.blake3.chars().take(8).collect::<String>(),
                            a.dhash.map(|h| format!("{h:016x}")).unwrap_or_else(|| "–".into())
                        ));
                        if a.broken {
                            log::warn(format!("Defekt oder unlesbar: {}", f.path.display()));
                        }
                        a
                    }
                };
                *progress.current.lock().unwrap() = f.path.display().to_string();
                progress.done.fetch_add(1, Ordering::SeqCst);
                Some((f.clone(), a))
            })
            .collect()
    });
    if progress.cancel.load(Ordering::SeqCst) {
        // Teilergebnisse in den Cache, damit ein neuer Start fortsetzt.
        let mut c = cache;
        for (f, a) in results.iter().flatten() {
            c.0.insert(f.path.to_string_lossy().to_string(), a.clone());
        }
        c.save(&cfg.root);
        log::warn("Abgebrochen; bisherige Ergebnisse im Cache gesichert, ein neuer Start setzt fort");
        bail!("abgebrochen");
    }
    let results: Vec<(FileEntry, Analysis)> = results.into_iter().flatten().collect();
    let mut c = cache;
    for (f, a) in &results {
        c.0.insert(f.path.to_string_lossy().to_string(), a.clone());
    }
    c.save(&cfg.root);

    progress.begin(Step::Plan, 0);
    let items: Vec<Item> = results.iter().map(|(f, a)| Item { file: f, analysis: a }).collect();
    let plan_pool = rayon::ThreadPoolBuilder::new().num_threads(budget.threads()).build()?;
    let moves = plan_pool.install(|| plan::build(&items, cfg.similar_threshold));
    for m in &moves {
        let why = match (m.bucket, &m.keep) {
            (Bucket::Duplicates, Some(k)) => format!("identischer Inhalt wie {}", k.display()),
            (Bucket::Similar, Some(k)) => format!("ähnlich zu {}", k.display()),
            _ => "Datei defekt".to_string(),
        };
        log::info(format!("Plan: {} → {} ({why})", m.from.display(), m.bucket.dir(cfg.lang)));
    }
    log::info(format!("Plan fertig: {} Verschiebungen bei {} Bildern", moves.len(), files.len()));

    let mut report = Report { scanned: files.len(), moves, applied: 0, dry_run: cfg.dry_run };
    if !cfg.dry_run {
        progress.begin(Step::Move, report.moves.len());
        let applied = execute::run(&cfg.root, cfg.lang, &report.moves, |i, p| {
            progress.done.store(i + 1, Ordering::SeqCst);
            *progress.current.lock().unwrap() = p.display().to_string();
        })?;
        report.applied = applied.len();
        log::info(format!("Verschoben: {} Dateien (Journal in .tidyframe)", applied.len()));
    } else {
        log::info("Trockenlauf: nichts verschoben");
    }
    progress.begin(Step::Done, 0);
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn png(path: &std::path::Path, shade: u8) {
        let img = image::RgbImage::from_fn(32, 32, |x, _| image::Rgb([shade.wrapping_add(x as u8 * 4), 10, 10]));
        img.save(path).unwrap();
    }

    #[test]
    fn end_to_end_and_undo() {
        let d = tempfile::tempdir().unwrap();
        let r = d.path();
        png(&r.join("a.png"), 0);
        fs::copy(r.join("a.png"), r.join("kopie.png")).unwrap();
        fs::write(r.join("kaputt.jpg"), b"nope").unwrap();
        let mut cfg = Config::new(r.to_path_buf());
        cfg.dry_run = true;
        let b = Budget::new(100);
        let p = Arc::new(Progress::default());
        let rep = run(&cfg, &b, &p).unwrap();
        assert_eq!(rep.count(Bucket::Duplicates), 1);
        assert_eq!(rep.count(Bucket::Errors), 1);
        assert!(r.join("kopie.png").exists() || r.join("a.png").exists());
        assert_eq!(rep.applied, 0);
        cfg.dry_run = false;
        let rep = run(&cfg, &b, &p).unwrap();
        assert_eq!(rep.applied, 2);
        assert!(r.join("fehler/kaputt.jpg").exists());
        assert_eq!(execute::undo_last(r).unwrap(), 2);
        assert!(r.join("kaputt.jpg").exists());
    }
}
