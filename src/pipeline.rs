use crate::config::{Bucket, Config};
use crate::execute;
use crate::hashing::{self, Analysis, Cache, Decoded};
use crate::log;
use crate::plan::{self, Item, PlannedMove};
use crate::resources::Budget;
use crate::scan::{self, FileEntry};
use anyhow::{bail, Result};
use rayon::prelude::*;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Step {
    Idle,
    Scan,
    /// Stage 1: size and partial hash (cheap)
    Quick,
    /// Stage 2: full hash only for matches
    Exact,
    /// Stage 3: decode image, coarse hash
    Decode,
    /// Stage 4: fine check of unclear pairs
    Refine,
    Plan,
    /// Stage 5: detect subjects (only on request)
    Classify,
    Move,
    Done,
}

/// Shared progress; GUI and CLI read it.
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
    /// Subjects were detected and planned.
    pub by_class: bool,
}

impl Report {
    pub fn count(&self, b: Bucket) -> usize {
        self.moves.iter().filter(|m| m.bucket == b).count()
    }
}

/// Runs `f` for every element in parallel (cores per slider, memory per RAM limit).
fn par<T: Sync, R: Send>(
    pool: &rayon::ThreadPool,
    items: &[T],
    progress: &Progress,
    budget: &Budget,
    f: impl Fn(&T) -> R + Sync + Send,
) -> Option<Vec<R>> {
    let out: Vec<Option<R>> = pool.install(|| {
        items
            .par_iter()
            .map(|x| {
                if progress.cancel.load(Ordering::SeqCst) {
                    return None;
                }
                let _permit = budget.acquire();
                let r = f(x);
                progress.done.fetch_add(1, Ordering::SeqCst);
                Some(r)
            })
            .collect()
    });
    if progress.cancel.load(Ordering::SeqCst) { None } else { Some(out.into_iter().flatten().collect()) }
}

pub fn run(cfg: &Config, budget: &Budget, progress: &Arc<Progress>) -> Result<Report> {
    if !cfg.root.is_dir() {
        bail!(crate::tr!("Ordner nicht gefunden: {}", "Folder not found: {}", cfg.root.display()));
    }
    progress.cancel.store(false, Ordering::SeqCst);
    crate::config::set_lang(cfg.lang);
    log::set_file(&cfg.root.join(crate::config::STATE_DIR).join("log.txt"));
    log::info(crate::tr!(
        "Start: {} | {} | Ähnlichkeit ≤ {} | Rechenkerne {}/{} ({} %) | RAM-Limit {} % ({} MB) | GPU-Anteil {} %",
        "Start: {} | {} | similarity ≤ {} | cores {}/{} ({} %) | RAM limit {} % ({} MB) | GPU share {} %",
        cfg.root.display(),
        if cfg.dry_run { crate::tr!("Trockenlauf", "dry run") } else { crate::tr!("echtes Verschieben", "real move") },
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
    let mut an: Vec<Analysis> = files.iter().map(|f| cache.get(f).cloned().unwrap_or_else(|| Analysis::new(f))).collect();
    let cached = files.iter().filter(|f| cache.get(f).is_some()).count();
    log::info(crate::tr!("Gefunden: {} Bilder, davon {} schon im Cache (Stufen davon werden übersprungen)", "Found: {} images, {} already in the cache (their stages are skipped)", files.len(), cached));
    let pool = rayon::ThreadPoolBuilder::new().num_threads(budget.cores()).build()?;

    let save = |files: &[FileEntry], an: &[Analysis]| {
        let mut c = Cache::default();
        for (f, a) in files.iter().zip(an) {
            c.0.insert(f.path.to_string_lossy().to_string(), a.clone());
        }
        c.save(&cfg.root);
    };
    let cancelled = |files: &[FileEntry], an: &[Analysis]| -> Result<Report> {
        save(files, an);
        log::warn(crate::tr!("Abgebrochen; bisherige Ergebnisse im Cache gesichert, ein neuer Start setzt fort", "Cancelled; results so far are saved in the cache, a new start resumes"));
        bail!(crate::tr!("abgebrochen", "cancelled"))
    };

    // Stage 1: size + partial hash (reads only the start and end of each file)
    let todo: Vec<usize> = (0..files.len()).filter(|&i| an[i].partial.is_none()).collect();
    progress.begin(Step::Quick, todo.len());
    let Some(res) = par(&pool, &todo, progress, budget, |&i| hashing::partial_hash(&files[i].path, files[i].size)) else {
        return cancelled(&files, &an);
    };
    for (&i, r) in todo.iter().zip(res) {
        match r {
            Some(h) => an[i].partial = Some(h),
            None => {
                an[i].broken = true;
                log::warn(crate::tr!("Nicht lesbar: {}", "Unreadable: {}", files[i].path.display()));
            }
        }
    }
    let mut groups: HashMap<(u64, &str), Vec<usize>> = HashMap::new();
    for i in 0..files.len() {
        if let (false, Some(p)) = (an[i].broken, an[i].partial.as_deref()) {
            groups.entry((files[i].size, p)).or_default().push(i);
        }
    }
    let cand: Vec<usize> = groups.values().filter(|g| g.len() > 1).flatten().copied().filter(|&i| an[i].blake3.is_none()).collect();
    log::info(crate::tr!(
        "Schnellprüfung: {} Bilder sind einzigartig (Größe, Anfang und Ende passen zu keinem anderen) und müssen nicht verglichen werden; {} Bilder könnten Kopien sein und werden genau verglichen",
        "Quick check: {} images are unique (size, start and end match no other) and need no comparison; {} images may be copies and are compared in full",
        files.len() - groups.values().filter(|g| g.len() > 1).map(|g| g.len()).sum::<usize>(),
        cand.len()
    ));
    drop(groups);

    // Stage 2: full hash only for candidates
    progress.begin(Step::Exact, cand.len());
    let Some(res) = par(&pool, &cand, progress, budget, |&i| {
        let _m = budget.acquire_mem(files[i].size.min(1 << 20));
        hashing::full_hash(&files[i].path)
    }) else {
        return cancelled(&files, &an);
    };
    for (&i, r) in cand.iter().zip(res) {
        match r {
            Some(h) => an[i].blake3 = Some(h),
            None => an[i].broken = true,
        }
    }
    let mut exact: HashMap<&str, Vec<usize>> = HashMap::new();
    for i in 0..files.len() {
        if let (false, Some(h)) = (an[i].broken, an[i].blake3.as_deref()) {
            exact.entry(h).or_default().push(i);
        }
    }
    // For exact copies only the original is decoded.
    let mut skip = vec![false; files.len()];
    let mut dup_groups: Vec<(usize, Vec<usize>)> = Vec::new();
    for g in exact.values().filter(|g| g.len() > 1) {
        let rep = plan::best_index(&files, g);
        for &i in g {
            if i != rep {
                skip[i] = true;
            }
        }
        dup_groups.push((rep, g.clone()));
    }
    log::info(crate::tr!(
        "Genauer Vergleich: {} Gruppen identischer Dateien gefunden; {} Kopien davon müssen nicht mehr als Bild geöffnet werden",
        "Full comparison: {} groups of identical files found; {} copies of them need not be opened as images",
        dup_groups.len(),
        skip.iter().filter(|s| **s).count()
    ));
    drop(exact);

    // Stage 3: decode image, coarse hash (only originals and unique images)
    let dec: Vec<usize> = (0..files.len())
        .filter(|&i| !skip[i] && !an[i].broken && an[i].dhash.is_none() && !hashing::is_heif(&files[i].path))
        .collect();
    progress.begin(Step::Decode, dec.len());
    let Some(res) = par(&pool, &dec, progress, budget, |&i| {
        let _m = budget.acquire_mem(files[i].size);
        let t = std::time::Instant::now();
        let r = hashing::decode_coarse(&files[i].path);
        log::debug(crate::tr!("Dekodiert: {} ({} KB, {} ms)", "Decoded: {} ({} KB, {} ms)", files[i].path.display(), files[i].size / 1024, t.elapsed().as_millis()));
        r
    }) else {
        return cancelled(&files, &an);
    };
    for (&i, r) in dec.iter().zip(res) {
        match r {
            Decoded::Ok(h) => an[i].dhash = h,
            Decoded::Broken => {
                an[i].broken = true;
                log::warn(crate::tr!("Defekt oder unlesbar: {}", "Broken or unreadable: {}", files[i].path.display()));
            }
        }
    }
    // If the original is broken, all its exact copies are broken too.
    for (rep, g) in &dup_groups {
        if an[*rep].broken {
            for &i in g {
                an[i].broken = true;
            }
        }
    }
    save(&files, &an);

    // Plan incl. stage 4 (fine check of unclear pairs)
    progress.begin(Step::Plan, 0);
    let fine_new: std::sync::Mutex<HashMap<usize, [u64; 4]>> = std::sync::Mutex::new(HashMap::new());
    let items: Vec<Item> = files.iter().zip(&an).map(|(f, a)| Item { file: f, analysis: a }).collect();
    let fine = |idx: &[usize]| -> Vec<Option<[u64; 4]>> {
        let todo: Vec<usize> = idx.iter().copied().filter(|&i| an[i].fine.is_none()).collect();
        progress.begin(Step::Refine, todo.len());
        if let Some(res) = par(&pool, &todo, progress, budget, |&i| {
            let _m = budget.acquire_mem(files[i].size);
            hashing::decode_fine(&files[i].path)
        }) {
            let mut m = fine_new.lock().unwrap();
            for (&i, r) in todo.iter().zip(res) {
                if let Some(v) = r {
                    m.insert(i, v);
                }
            }
        }
        let m = fine_new.lock().unwrap();
        idx.iter().map(|i| an[*i].fine.or_else(|| m.get(i).copied())).collect()
    };
    let plan_pool = rayon::ThreadPoolBuilder::new().num_threads(budget.threads()).build()?;
    let moves = plan_pool.install(|| plan::build(&items, cfg.similar_threshold, &fine));
    drop(items);
    for (i, v) in fine_new.into_inner().unwrap() {
        an[i].fine = Some(v);
    }
    save(&files, &an);
    if progress.cancel.load(Ordering::SeqCst) {
        return cancelled(&files, &an);
    }
    let mut moves = moves;
    if cfg.by_class {
        if !classify_stage(&pool, &files, &mut an, &mut moves, budget, progress)? {
            return cancelled(&files, &an);
        }
        save(&files, &an);
    }
    const SHOWN: usize = 25;
    for (n, m) in moves.iter().enumerate() {
        let why = match (m.bucket, &m.keep) {
            (Bucket::Duplicates, Some(k)) => crate::tr!("identischer Inhalt wie {}", "identical content to {}", k.display()),
            (Bucket::Similar, Some(k)) => crate::tr!("ähnlich zu {}", "similar to {}", k.display()),
            (b, _) if b.is_subject() => crate::tr!("Motiv erkannt", "subject detected"),
            _ => crate::tr!("Datei defekt", "file is broken"),
        };
        let line = format!("{} {} → {} ({why})", crate::tr!("Plan:", "Plan:"), m.from.display(), m.bucket.rel(cfg.lang).display());
        if n < SHOWN {
            log::info(line);
        } else {
            log::debug(line);
        }
    }
    if moves.len() > SHOWN {
        log::info(crate::tr!("… und {} weitere Verschiebungen (alle sichtbar im Protokoll-Filter „Alles“ bzw. mit --verbose)", "… and {} more moves (all visible with the log filter \"All\" or with --verbose)", moves.len() - SHOWN));
    }
    log::info(crate::tr!("Plan fertig: {} Verschiebungen bei {} Bildern", "Plan ready: {} moves among {} images", moves.len(), files.len()));

    let mut report = Report { scanned: files.len(), moves, applied: 0, dry_run: cfg.dry_run, by_class: cfg.by_class };
    if !cfg.dry_run {
        progress.begin(Step::Move, report.moves.len());
        let applied = execute::run(&cfg.root, cfg.lang, &report.moves, |i, p| {
            progress.done.store(i + 1, Ordering::SeqCst);
            *progress.current.lock().unwrap() = p.display().to_string();
        })?;
        report.applied = applied.len();
        log::info(crate::tr!("Verschoben: {} Dateien (Journal in .tidyframe)", "Moved: {} files (journal in .tidyframe)", applied.len()));
    } else {
        log::info(crate::tr!("Trockenlauf: nichts verschoben", "Dry run: nothing moved"));
    }
    progress.begin(Step::Done, 0);
    Ok(report)
}

/// Stage 5: determine the subject of the images that would otherwise stay (originals and unique images)
/// and plan them into `subjects/<group>`. `false` = cancelled.
fn classify_stage(
    pool: &rayon::ThreadPool,
    files: &[FileEntry],
    an: &mut [Analysis],
    moves: &mut Vec<PlannedMove>,
    budget: &Budget,
    progress: &Progress,
) -> Result<bool> {
    use crate::classify::{self, Detector, Subject};
    let moved: std::collections::HashSet<&std::path::Path> = moves.iter().map(|m| m.from.as_path()).collect();
    let stays: Vec<usize> = (0..files.len()).filter(|&i| !an[i].broken && !moved.contains(files[i].path.as_path())).collect();
    drop(moved);
    let todo: Vec<usize> = stays.iter().copied().filter(|&i| an[i].subject.is_none() && !hashing::is_heif(&files[i].path)).collect();
    if !todo.is_empty() {
        let (Some(model), Some(_)) = (classify::find_model(), classify::find_runtime()) else {
            log::warn(crate::tr!(
                "Motive: Modell oder ONNX Runtime fehlt, Stufe übersprungen. Erwartet in: {} ({}, {}; der Installer liefert beides mit, sonst tools\\fetch_model.ps1)",
                "Subjects: model or ONNX Runtime missing, stage skipped. Expected in: {} ({}, {}; the installer ships both, else run tools\\fetch_model.ps1)",
                classify::models_hint().display(),
                classify::MODEL_FILE,
                classify::RUNTIME_FILE
            ));
            return Ok(true);
        };
        // One session per worker (ONNX Runtime needs &mut). With the GPU two sessions keep it busy
        // while the CPU workers only decode the images; on the CPU the cores are split up.
        let cpu_n = (budget.threads() / 4).clamp(1, 4);
        let first = match Detector::new(&model, 1, cfg!(feature = "gpu")) {
            Ok(d) if d.gpu => Ok(d),
            Ok(_) => Detector::new(&model, (budget.threads() / cpu_n).max(1), false),
            Err(e) => Err(e),
        };
        let first = match first {
            Ok(d) => d,
            Err(e) => {
                log::warn(crate::tr!("Motive: Modell lässt sich nicht laden, Stufe übersprungen ({})", "Subjects: cannot load the model, stage skipped ({})", e));
                return Ok(true);
            }
        };
        let on_gpu = first.gpu;
        let n = if on_gpu { 2 } else { cpu_n };
        let intra = if on_gpu { 1 } else { (budget.threads() / n).max(1) };
        let mut dets = vec![first];
        while dets.len() < n {
            match Detector::new(&model, intra, on_gpu) {
                Ok(d) => dets.push(d),
                Err(_) => break,
            }
        }
        let n = dets.len();
        log::info(crate::tr!(
            "Motive: {} Bilder werden geprüft ({} schon im Cache), Modell {} · {} Sitzung(en) × {} Kerne{}",
            "Subjects: checking {} images ({} already cached), model {} · {} session(s) × {} cores{}",
            todo.len(),
            stays.len() - todo.len(),
            model.display(),
            n,
            intra,
            if dets.iter().any(|d| d.gpu) { crate::tr!(" · GPU-Anteil {} %", " · GPU share {} %", budget.gpu_percent()) } else { String::new() }
        ));
        let free = Mutex::new(dets);
        progress.begin(Step::Classify, todo.len());
        let Some(res) = par(pool, &todo, progress, budget, |&i| {
            let _m = budget.acquire_mem(files[i].size.max(1 << 20));
            *progress.current.lock().unwrap() = files[i].path.display().to_string();
            // Decode on this CPU worker; only the network run needs a session.
            let prep = classify::prepare(&files[i].path)?;
            let mut d = loop {
                if let Some(d) = free.lock().unwrap().pop() {
                    break d;
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            };
            let t = Instant::now();
            let r = d.detect_prepared(&prep).ok().map(|x| classify::decide(&x));
            // GPU slider: pauses between images limit the share (applies live).
            if d.gpu {
                let p = budget.gpu_percent().clamp(1, 100) as u32;
                std::thread::sleep(t.elapsed() * (100 - p) / p);
            }
            free.lock().unwrap().push(d);
            log::debug(crate::tr!("Motiv: {} → {:?} ({} ms)", "Subject: {} → {:?} ({} ms)", files[i].path.display(), r, t.elapsed().as_millis()));
            r
        }) else {
            return Ok(false);
        };
        for (&i, r) in todo.iter().zip(res) {
            an[i].subject = r;
        }
    }
    let counts = plan_subjects(files, an, moves);
    let c = |s| counts.get(&s).copied().unwrap_or(0);
    log::info(crate::tr!(
        "Motive: {} Menschen · {} Tiere · {} Fahrzeuge · {} Essen · {} ohne klares Motiv (bleiben liegen)",
        "Subjects: {} people · {} animals · {} vehicles · {} food · {} without a clear subject (stay)",
        c(Subject::People),
        c(Subject::Animals),
        c(Subject::Vehicles),
        c(Subject::Food),
        c(Subject::Other)
    ));
    Ok(true)
}

/// Plans images with a detected subject into `subjects/<group>`; only those that would otherwise stay.
/// Returns the count per subject (including `Other`).
pub fn plan_subjects(files: &[FileEntry], an: &[Analysis], moves: &mut Vec<PlannedMove>) -> HashMap<crate::classify::Subject, usize> {
    let moved: std::collections::HashSet<std::path::PathBuf> = moves.iter().map(|m| m.from.clone()).collect();
    let mut counts = HashMap::new();
    for (f, a) in files.iter().zip(an) {
        let Some(s) = a.subject else { continue };
        if a.broken || moved.contains(&f.path) {
            continue;
        }
        *counts.entry(s).or_default() += 1;
        if let Some(b) = s.bucket() {
            moves.push(PlannedMove { from: f.path.clone(), bucket: b, keep: None });
        }
    }
    moves.sort_by(|a, b| a.from.cmp(&b.from));
    counts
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
        fs::copy(r.join("a.png"), r.join("copy.png")).unwrap();
        fs::write(r.join("broken.jpg"), b"nope").unwrap();
        let mut cfg = Config::new(r.to_path_buf());
        cfg.dry_run = true;
        let b = Budget::new(100);
        let p = Arc::new(Progress::default());
        let rep = run(&cfg, &b, &p).unwrap();
        assert_eq!(rep.count(Bucket::Duplicates), 1);
        assert_eq!(rep.count(Bucket::Errors), 1);
        assert!(r.join("copy.png").exists() || r.join("a.png").exists());
        assert_eq!(rep.applied, 0);
        cfg.dry_run = false;
        let rep = run(&cfg, &b, &p).unwrap();
        assert_eq!(rep.applied, 2);
        assert!(r.join("errors/broken.jpg").exists());
        assert_eq!(execute::undo_last(r).unwrap(), 2);
        assert!(r.join("broken.jpg").exists());
    }

    #[test]
    fn subjects_only_for_images_that_stay() {
        use crate::classify::Subject;
        let f = |n: &str| FileEntry { path: n.into(), size: 1, mtime: 1 };
        let a = |s: Option<Subject>, broken: bool| Analysis { subject: s, broken, ..Default::default() };
        let files = [f("child.jpg"), f("dog.jpg"), f("copy.jpg"), f("tree.jpg"), f("broken.jpg"), f("new.jpg")];
        let an = [
            a(Some(Subject::People), false),
            a(Some(Subject::Animals), false),
            a(Some(Subject::People), false), // already planned as a copy
            a(Some(Subject::Other), false),
            a(Some(Subject::Food), true),
            a(None, false), // not checked
        ];
        let mut moves = vec![PlannedMove { from: "copy.jpg".into(), bucket: Bucket::Duplicates, keep: Some("child.jpg".into()) }];
        let counts = plan_subjects(&files, &an, &mut moves);
        let get = |n: &str| moves.iter().filter(|m| m.from == std::path::Path::new(n)).map(|m| m.bucket).collect::<Vec<_>>();
        assert_eq!(get("child.jpg"), [Bucket::People]);
        assert_eq!(get("dog.jpg"), [Bucket::Animals]);
        assert_eq!(get("copy.jpg"), [Bucket::Duplicates]);
        assert!(get("tree.jpg").is_empty() && get("broken.jpg").is_empty() && get("new.jpg").is_empty());
        assert_eq!(counts[&Subject::People], 1);
        assert_eq!(counts[&Subject::Other], 1);
    }

    #[test]
    fn by_class_dry_run_moves_nothing() {
        // With a model (models/ in the project) the real detection runs; without a model the stage is skipped.
        let d = tempfile::tempdir().unwrap();
        let r = d.path();
        png(&r.join("a.png"), 0);
        png(&r.join("b.png"), 120);
        let mut cfg = Config::new(r.to_path_buf());
        cfg.by_class = true;
        let rep = run(&cfg, &Budget::new(50), &Arc::new(Progress::default())).unwrap();
        assert!(rep.by_class && rep.dry_run && rep.applied == 0);
        assert!(r.join("a.png").exists() && r.join("b.png").exists());
        assert!(!r.join("subjects").exists());
    }
}
