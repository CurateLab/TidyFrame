use crate::config::{Bucket, Config};
use crate::execute;
use crate::hashing::{self, Analysis, Cache, Decoded};
use crate::log;
use crate::plan::{self, Item, PlannedMove};
use crate::quality::{self, Reason};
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
    /// Culling: measure sharpness and exposure (only on request)
    Cull,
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
    /// Where each moved file lies now (old path → new path); empty in a dry run.
    pub placed: HashMap<std::path::PathBuf, std::path::PathBuf>,
    pub dry_run: bool,
    /// Content groups were searched and planned.
    pub by_class: bool,
    /// Groups found in this run (folder name, files), largest first; all of them are planned.
    pub groups: Vec<FoundGroup>,
    /// Culling ran.
    pub cull: bool,
    /// Culling: every judged photo that is not an exact copy, broken or moved elsewhere, in file
    /// order, with the verdict; the review view starts from it.
    pub review: Vec<ReviewItem>,
}

/// One photo in the culling review.
#[derive(Debug, Clone)]
pub struct ReviewItem {
    pub path: std::path::PathBuf,
    /// Unusable according to the measurement (or the user's earlier choice), with the reason.
    pub reason: Option<crate::quality::Reason>,
    /// Measured values as text (also for usable photos).
    pub detail: String,
    /// Cached small upright preview (may be missing).
    pub thumb: std::path::PathBuf,
    /// The measurements, so the review can judge again with other thresholds.
    pub quality: Option<quality::Quality>,
}

/// A content group found by stage 5, as shown to the user for choosing.
#[derive(Debug, Clone)]
pub struct FoundGroup {
    pub name: String,
    /// Files, most typical first.
    pub files: Vec<std::path::PathBuf>,
    pub cohesion: f32,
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
    for (i, a) in an.iter().enumerate().take(files.len()) {
        if let (false, Some(h)) = (a.broken, a.blake3.as_deref()) {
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
        let thumb = cfg.cull.then(|| hashing::thumb_file(&cfg.root, &files[i]));
        let r = hashing::decode_coarse(&files[i].path, thumb.as_deref());
        log::debug(crate::tr!("Dekodiert: {} ({} KB, {} ms)", "Decoded: {} ({} KB, {} ms)", files[i].path.display(), files[i].size / 1024, t.elapsed().as_millis()));
        r
    }) else {
        return cancelled(&files, &an);
    };
    for (&i, r) in dec.iter().zip(res) {
        match r {
            Decoded::Ok(h, f, q) => {
                an[i].dhash = h;
                if f.is_some() {
                    an[i].fine = f;
                }
                if q.is_some() {
                    an[i].quality = q;
                }
            }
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

    // Culling: measurements for the images that were decoded earlier (cache) or with an old version.
    let mut rejected: HashMap<usize, String> = HashMap::new();
    let mut verdicts: HashMap<usize, (Option<Reason>, String)> = HashMap::new();
    if cfg.cull {
        let todo: Vec<usize> = (0..files.len())
            .filter(|&i| !skip[i] && !an[i].broken && an[i].quality.is_none_or(|q| q.v != quality::VERSION) && !hashing::is_heif(&files[i].path))
            .collect();
        progress.begin(Step::Cull, todo.len());
        let Some(res) = par(&pool, &todo, progress, budget, |&i| {
            let _m = budget.acquire_mem(files[i].size.min(64 << 20));
            *progress.current.lock().unwrap() = files[i].path.display().to_string();
            hashing::load(&files[i].path).ok().map(|img| {
                hashing::save_thumb(&img, &files[i].path, &hashing::thumb_file(&cfg.root, &files[i]));
                quality::measure(&img)
            })
        }) else {
            return cancelled(&files, &an);
        };
        for (&i, r) in todo.iter().zip(res) {
            an[i].quality = r;
        }
        save(&files, &an);
        let s = &cfg.cull_settings;
        let mut counts: HashMap<Reason, usize> = HashMap::new();
        let mut judged = 0;
        for i in 0..files.len() {
            if skip[i] || an[i].broken {
                continue;
            }
            let Some(q) = an[i].quality else { continue };
            judged += 1;
            let measured = quality::verdict(&q, s);
            let values = quality::values(&q);
            let v = match (cfg.cull_overrides.get(&files[i].path), measured) {
                (Some(false), _) => (None, values),
                (Some(true), Some((r, why))) => (Some(r), why),
                (Some(true), None) => (Some(Reason::Manual), values),
                (None, Some((r, why))) => (Some(r), why),
                (None, None) => (None, values),
            };
            if let Some(r) = v.0 {
                *counts.entry(r).or_default() += 1;
                rejected.insert(i, r.folder(cfg.lang).to_string());
            }
            verdicts.insert(i, v);
        }
        let mut c: Vec<_> = counts.into_iter().map(|(r, n)| format!("{} {n}", r.label())).collect();
        c.sort();
        log::info(crate::tr!(
            "Aussortieren: {} Bilder bewertet, {} unbrauchbar ({})",
            "Culling: {} images judged, {} unusable ({})",
            judged,
            rejected.len(),
            if c.is_empty() { "–".into() } else { c.join(", ") }
        ));
    }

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
    // All cores in the pool; the budget limits how many compare at once, live (CPU slider).
    let moves = pool.install(|| plan::build_with(&items, cfg.similar_threshold, &fine, &rejected, cfg.similar, Some(budget)));
    drop(items);
    for (i, v) in fine_new.into_inner().unwrap() {
        an[i].fine = Some(v);
    }
    save(&files, &an);
    if progress.cancel.load(Ordering::SeqCst) {
        return cancelled(&files, &an);
    }
    let mut moves = moves;
    let mut found = Vec::new();
    if cfg.by_class {
        match classify_stage(&pool, cfg, &files, &mut an, &mut moves, budget, progress)? {
            Some(g) => found = g,
            None => return cancelled(&files, &an),
        }
        save(&files, &an);
    }
    // Culling review: photos that stay or are unusable (not copies, broken, similar or grouped).
    let mut review = Vec::new();
    if cfg.cull {
        let elsewhere: std::collections::HashSet<&std::path::Path> = moves.iter().filter(|m| m.bucket != Bucket::Rejected).map(|m| m.from.as_path()).collect();
        let mut idx: Vec<usize> = verdicts.keys().copied().filter(|&i| !elsewhere.contains(files[i].path.as_path())).collect();
        idx.sort_unstable();
        for i in idx {
            let (reason, detail) = verdicts[&i].clone();
            if reason.is_none() && cfg.cull_move_kept {
                moves.push(PlannedMove { from: files[i].path.clone(), bucket: Bucket::Selected, keep: None, group: None });
            }
            review.push(ReviewItem { path: files[i].path.clone(), reason, detail, thumb: hashing::thumb_file(&cfg.root, &files[i]), quality: an[i].quality });
        }
    }
    let why_cull: HashMap<&std::path::Path, &str> = review.iter().filter(|r| r.reason.is_some()).map(|r| (r.path.as_path(), r.detail.as_str())).collect();
    const SHOWN: usize = 25;
    let mut hidden = 0;
    for (n, m) in moves.iter().enumerate() {
        let why = match (m.bucket, &m.keep) {
            (Bucket::Duplicates, Some(k)) => crate::tr!("identischer Inhalt wie {}", "identical content to {}", k.display()),
            (Bucket::Similar, Some(k)) => crate::tr!("ähnlich zu {}", "similar to {}", k.display()),
            (b, _) if b.is_subject() => crate::tr!("Inhaltsgruppe", "content group"),
            (Bucket::Rejected, _) => format!("{}: {}", crate::tr!("unbrauchbar", "unusable"), why_cull.get(m.from.as_path()).copied().unwrap_or("")),
            (Bucket::Selected, _) => crate::tr!("brauchbar", "usable"),
            _ => crate::tr!("Datei defekt", "file is broken"),
        };
        let mut to = m.bucket.rel(cfg.lang);
        if let Some(g) = &m.group {
            to.push(g);
        }
        let line = format!("{} {} → {} ({why})", crate::tr!("Plan:", "Plan:"), m.from.display(), to.display());
        // Unusable photos are always listed with their reason.
        if n < SHOWN || m.bucket == Bucket::Rejected {
            log::info(line);
        } else {
            log::debug(line);
            hidden += 1;
        }
    }
    if hidden > 0 {
        log::info(crate::tr!("… und {} weitere Verschiebungen (alle sichtbar im Protokoll-Filter „Alles“ bzw. mit --verbose)", "… and {} more moves (all visible with the log filter \"All\" or with --verbose)", hidden));
    }
    log::info(crate::tr!("Plan fertig: {} Verschiebungen bei {} Bildern", "Plan ready: {} moves among {} images", moves.len(), files.len()));

    drop(why_cull);
    let mut report = Report { scanned: files.len(), moves, applied: 0, placed: HashMap::new(), dry_run: cfg.dry_run, by_class: cfg.by_class, groups: found, cull: cfg.cull, review };
    if !cfg.dry_run {
        progress.begin(Step::Move, report.moves.len());
        let applied = execute::run(&cfg.root, cfg.lang, &report.moves, |i, p| {
            progress.done.store(i + 1, Ordering::SeqCst);
            *progress.current.lock().unwrap() = p.display().to_string();
        })?;
        report.applied = applied.len();
        log::info(crate::tr!("Verschoben: {} Dateien (Journal in .tidyframe)", "Moved: {} files (journal in .tidyframe)", applied.len()));
        report.placed = applied.into_iter().map(|e| (e.from, e.to)).collect();
    } else {
        log::info(crate::tr!("Trockenlauf: nichts verschoben", "Dry run: nothing moved"));
    }
    progress.begin(Step::Done, 0);
    Ok(report)
}

/// "Sort" after an analysis: moves exactly the analysis' plan (as the user chose it) without
/// analysing again, so the run only goes through the last stage, "Move".
pub fn apply(cfg: &Config, moves: Vec<PlannedMove>, scanned: usize, groups: Vec<FoundGroup>, progress: &Arc<Progress>) -> Result<Report> {
    if !cfg.root.is_dir() {
        bail!(crate::tr!("Ordner nicht gefunden: {}", "Folder not found: {}", cfg.root.display()));
    }
    progress.cancel.store(false, Ordering::SeqCst);
    crate::config::set_lang(cfg.lang);
    log::info(crate::tr!("Sortieren: {} Verschiebungen aus der Analyse", "Sort: {} moves from the analysis", moves.len()));
    progress.begin(Step::Move, moves.len());
    let applied = execute::run(&cfg.root, cfg.lang, &moves, |i, p| {
        progress.done.store(i + 1, Ordering::SeqCst);
        *progress.current.lock().unwrap() = p.display().to_string();
    })?;
    log::info(crate::tr!("Verschoben: {} Dateien (Journal in .tidyframe)", "Moved: {} files (journal in .tidyframe)", applied.len()));
    progress.begin(Step::Done, 0);
    Ok(Report { scanned, moves, applied: applied.len(), placed: applied.into_iter().map(|e| (e.from, e.to)).collect(), dry_run: false, by_class: cfg.by_class, groups, cull: cfg.cull, review: Vec::new() })
}

/// Stage 5: content fingerprints for the images that would otherwise stay (originals and unique
/// images), then automatic groups, planned into `subjects/<group>`. With `cfg.groups` (the user's
/// choice) nothing is searched; exactly those files are planned. `None` = cancelled.
fn classify_stage(
    pool: &rayon::ThreadPool,
    cfg: &Config,
    files: &[FileEntry],
    an: &mut [Analysis],
    moves: &mut Vec<PlannedMove>,
    budget: &Budget,
    progress: &Progress,
) -> Result<Option<Vec<FoundGroup>>> {
    use crate::classify::{self, Embedder};
    let detail = cfg.detail.clamp(1, 3);
    let moved: std::collections::HashSet<std::path::PathBuf> = moves.iter().map(|m| m.from.clone()).collect();
    let stays: Vec<usize> = (0..files.len()).filter(|&i| !an[i].broken && !moved.contains(&files[i].path)).collect();
    if let Some(chosen) = &cfg.groups {
        let stay_set: std::collections::HashSet<&std::path::Path> = stays.iter().map(|&i| files[i].path.as_path()).collect();
        let mut out = Vec::new();
        for (name, list) in chosen {
            let name = crate::groups::folder_name(name);
            let fs: Vec<_> = list.iter().filter(|p| stay_set.contains(p.as_path())).cloned().collect();
            for p in &fs {
                moves.push(PlannedMove { from: p.clone(), bucket: Bucket::Subjects, keep: None, group: Some(name.clone()) });
            }
            out.push(FoundGroup { name, files: fs, cohesion: 1.0 });
        }
        log::info(crate::tr!("Motive: {} ausgewählte Gruppen", "Subjects: {} chosen groups", out.len()));
        return Ok(Some(out));
    }
    let todo: Vec<usize> = stays
        .iter()
        .copied()
        .filter(|&i| {
            (an[i].embed.as_deref().and_then(classify::decode).is_none() || an[i].embed_detail.max(1) != detail) && !hashing::is_heif(&files[i].path)
        })
        .collect();
    if !todo.is_empty() {
        let (Some(model), Some(_)) = (classify::find_model(), classify::find_runtime()) else {
            log::warn(crate::tr!(
                "Motive: Modell oder ONNX Runtime fehlt, Stufe übersprungen. Erwartet in: {} ({}, {}; der Installer liefert beides mit, sonst tools\\fetch_model.ps1)",
                "Subjects: model or ONNX Runtime missing, stage skipped. Expected in: {} ({}, {}; the installer ships both, else run tools\\fetch_model.ps1)",
                classify::models_hint().display(),
                classify::MODEL_FILE,
                classify::RUNTIME_FILE
            ));
            return Ok(Some(Vec::new()));
        };
        // One session per worker (ONNX Runtime needs &mut). With the GPU a few sessions keep it busy
        // while the CPU workers decode; on the CPU the cores are split up.
        let cpu_n = (budget.threads() / 4).clamp(1, 4);
        let first = match Embedder::new(&model, 1, cfg!(feature = "gpu")) {
            Ok(d) if d.gpu => Ok(d),
            Ok(_) => Embedder::new(&model, (budget.threads() / cpu_n).max(1), false),
            Err(e) => Err(e),
        };
        let first = match first {
            Ok(d) => d,
            Err(e) => {
                log::warn(crate::tr!("Motive: Modell lässt sich nicht laden, Stufe übersprungen ({})", "Subjects: cannot load the model, stage skipped ({})", e));
                return Ok(Some(Vec::new()));
            }
        };
        let on_gpu = first.gpu;
        let n = if on_gpu { 3 } else { cpu_n };
        let intra = if on_gpu { 1 } else { (budget.threads() / n).max(1) };
        let mut dets = vec![first];
        while dets.len() < n {
            match Embedder::new(&model, intra, on_gpu) {
                Ok(d) => dets.push(d),
                Err(_) => break,
            }
        }
        let n = dets.len();
        log::info(crate::tr!(
            "Motive: {} Bilder werden angesehen ({} schon im Cache) · {} Sitzung(en){}",
            "Subjects: looking at {} images ({} already cached) · {} session(s){}",
            todo.len(),
            stays.len() - todo.len(),
            n,
            if on_gpu { crate::tr!(" auf der GPU (bis {} %)", " on the GPU (up to {} %)", budget.gpu_percent()) } else { crate::tr!(" auf der CPU", " on the CPU") }
        ));
        let free = Mutex::new(dets);
        progress.begin(Step::Classify, todo.len());
        let Some(res) = par(pool, &todo, progress, budget, |&i| {
            let _m = budget.acquire_mem(files[i].size.max(1 << 20));
            *progress.current.lock().unwrap() = files[i].path.display().to_string();
            // Decode on this CPU worker; only the network run needs a session.
            let inputs = classify::prepare_views(&files[i].path, detail)?;
            let mut d = loop {
                if let Some(d) = free.lock().unwrap().pop() {
                    break d;
                }
                std::thread::sleep(std::time::Duration::from_millis(2));
            };
            let t = Instant::now();
            // Several views: the mean of their (unit) vectors describes the whole image.
            let r = inputs.into_iter().map(|v| d.embed(v)).collect::<Result<Vec<_>>>().ok().map(|vs| {
                let mut m = vec![0f32; vs[0].len()];
                for v in &vs {
                    let n = v.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-6);
                    m.iter_mut().zip(v).for_each(|(a, b)| *a += b / n);
                }
                let n = m.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-6);
                m.iter_mut().for_each(|x| *x /= n);
                m
            });
            // GPU slider: pauses between images limit the share (applies live).
            if d.gpu {
                let p = budget.gpu_percent().clamp(1, 100) as u32;
                std::thread::sleep(t.elapsed() * (100 - p) / p);
            }
            free.lock().unwrap().push(d);
            r.map(|v| classify::encode(&v))
        }) else {
            return Ok(None);
        };
        for (&i, r) in todo.iter().zip(res) {
            an[i].embed = r;
            an[i].embed_detail = detail;
        }
    }
    let with: Vec<(usize, Vec<f32>)> = stays.iter().filter_map(|&i| an[i].embed.as_deref().and_then(classify::decode).map(|v| (i, v))).collect();
    let emb: Vec<Vec<f32>> = with.iter().map(|(_, v)| v.clone()).collect();
    let found = crate::groups::find(&emb, cfg.lang);
    let mut out = Vec::new();
    for g in found {
        let fs: Vec<_> = g.members.iter().map(|&k| files[with[k].0].path.clone()).collect();
        for p in &fs {
            moves.push(PlannedMove { from: p.clone(), bucket: Bucket::Subjects, keep: None, group: Some(g.name.clone()) });
        }
        out.push(FoundGroup { name: g.name, files: fs, cohesion: g.cohesion });
    }
    let grouped: usize = out.iter().map(|g| g.files.len()).sum();
    log::info(crate::tr!(
        "Motive: {} Gruppen gefunden ({}) · {} Bilder ohne Gruppe bleiben liegen",
        "Subjects: {} groups found ({}) · {} images without a group stay",
        out.len(),
        out.iter().map(|g| format!("{} {}", g.name, g.files.len())).collect::<Vec<_>>().join(", "),
        stays.len() - grouped
    ));
    Ok(Some(out))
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
    fn apply_moves_exactly_the_plan() {
        let d = tempfile::tempdir().unwrap();
        let r = d.path();
        png(&r.join("a.png"), 0);
        png(&r.join("b.png"), 120);
        let cfg = Config::new(r.to_path_buf());
        let moves = vec![PlannedMove { from: r.join("a.png"), bucket: Bucket::Subjects, keep: None, group: Some("docs".into()) }];
        let rep = apply(&cfg, moves, 2, Vec::new(), &Arc::new(Progress::default())).unwrap();
        assert_eq!((rep.applied, rep.dry_run, rep.scanned), (1, false, 2));
        assert!(r.join("subjects").join("docs").join("a.png").exists() && r.join("b.png").exists());
        assert_eq!(rep.placed.get(&r.join("a.png")), Some(&r.join("subjects").join("docs").join("a.png")));
        assert_eq!(execute::undo_last(r).unwrap(), 1);
    }

    #[test]
    fn chosen_groups_only_for_images_that_stay() {
        let d = tempfile::tempdir().unwrap();
        let r = d.path();
        png(&r.join("a.png"), 0);
        png(&r.join("b.png"), 120);
        png(&r.join("c.png"), 240);
        let mut cfg = Config::new(r.to_path_buf());
        cfg.by_class = true;
        cfg.groups = Some(vec![("Platine/1".into(), vec![r.join("a.png"), r.join("gone.png")]), ("leer".into(), vec![])]);
        cfg.dry_run = false;
        let rep = run(&cfg, &Budget::new(50), &Arc::new(Progress::default())).unwrap();
        assert_eq!(rep.groups[0].name, "Platine_1");
        assert_eq!(rep.groups[0].files, [r.join("a.png")]);
        let sub = r.join("subjects");
        assert!(sub.join("Platine_1").join("a.png").exists());
        assert_eq!(walkdir::WalkDir::new(&sub).into_iter().flatten().filter(|e| e.file_type().is_file()).count(), 1, "only the chosen file");
        execute::undo_last(r).unwrap();
        assert!(r.join("a.png").exists());
    }

    #[test]
    fn cull_dry_run_then_review_choice() {
        let d = tempfile::tempdir().unwrap();
        let r = d.path();
        // Sharp: crisp checker; misfire: black frame; blurred: smooth gradient with a little structure.
        image::GrayImage::from_fn(400, 300, |x, y| image::Luma([if (x / 3 + y / 3) % 2 == 0 { 30 } else { 220 }])).save(r.join("sharp.png")).unwrap();
        image::GrayImage::from_pixel(400, 300, image::Luma([2])).save(r.join("cap.png")).unwrap();
        image::GrayImage::from_fn(400, 300, |x, y| image::Luma([(40.0 + 60.0 * ((x as f32 / 40.0).sin() + (y as f32 / 50.0).cos())) as u8])).save(r.join("soft.png")).unwrap();
        let mut cfg = Config::new(r.to_path_buf());
        cfg.cull = true;
        let (b, p) = (Budget::new(50), Arc::new(Progress::default()));
        let rep = run(&cfg, &b, &p).unwrap();
        assert!(rep.cull && rep.dry_run && rep.applied == 0);
        let reason = |rep: &Report, n: &str| rep.review.iter().find(|x| x.path == r.join(n)).unwrap().reason;
        assert_eq!(reason(&rep, "sharp.png"), None);
        assert_eq!(reason(&rep, "cap.png"), Some(Reason::Misfire));
        assert_eq!(reason(&rep, "soft.png"), Some(Reason::Blurred), "{:?}", rep.review);
        assert!(r.join("cap.png").exists(), "dry run moves nothing");
        // The review decides: keep the soft one, reject the sharp one; kept photos go to "selected".
        cfg.cull_overrides = [(r.join("soft.png"), false), (r.join("sharp.png"), true)].into();
        cfg.cull_move_kept = true;
        cfg.dry_run = false;
        let rep = run(&cfg, &b, &p).unwrap();
        assert_eq!(rep.applied, 3);
        assert!(r.join("rejected").join("misfire").join("cap.png").exists());
        assert!(r.join("rejected").join("by_hand").join("sharp.png").exists());
        assert!(r.join("selected").join("soft.png").exists());
        assert_eq!(execute::undo_last(r).unwrap(), 3);
        assert!(r.join("cap.png").exists() && r.join("sharp.png").exists() && r.join("soft.png").exists());
    }

    #[test]
    fn by_class_dry_run_moves_nothing() {
        // With a model (models/ in the project) the real embedding runs; without a model the stage is skipped.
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
