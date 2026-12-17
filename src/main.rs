use clap::Parser;
use std::path::PathBuf;
use std::sync::Arc;
use tidyframe::config::{Bucket, Config, Lang, ALL_BUCKETS};
use tidyframe::pipeline::{self, Progress};
use tidyframe::resources::Budget;
use tidyframe::{execute, gui};

#[cfg(windows)]
extern "system" {
    fn FreeConsole() -> i32;
}

/// Offline photo sorter / Offline-Foto-Sortierer. Without a folder the GUI starts / Ohne Ordner startet die Oberfläche.
#[derive(Parser)]
#[command(version, about)]
struct Args {
    /// Folder to sort / Ordner, der sortiert werden soll
    folder: Option<PathBuf>,
    /// Really move files (without it: dry run only) / Wirklich verschieben (sonst nur Trockenlauf)
    #[arg(long)]
    apply: bool,
    /// Undo the last run / Letzten Lauf rückgängig machen
    #[arg(long)]
    undo: bool,
    /// Move every photo/video from all subfolders up into the folder and remove empty subfolders (dry run without --apply) /
    /// Alle Fotos/Videos aus Unterordnern in den Ordner holen, leere Unterordner entfernen (ohne --apply nur Trockenlauf)
    #[arg(long)]
    flatten: bool,
    /// Language of folder names and messages: de or en / Sprache: de oder en
    #[arg(long, default_value = "en")]
    lang: String,
    /// Share of the PC in percent (1-100) / Anteil des PCs in Prozent
    #[arg(long, default_value_t = 75)]
    limit: usize,
    /// Similarity: maximum distance 0-64 / Ähnlichkeit: maximaler Abstand
    #[arg(long, default_value_t = 6)]
    threshold: u32,
    /// Find content groups automatically and sort into subjects/<group> / Inhaltsgruppen selbst finden und nach motive/<gruppe> sortieren
    #[arg(long, alias = "classify")]
    by_class: bool,
    /// Thoroughness of the content look: 1 fast, 2 normal, 3 thorough / Gründlichkeit: 1 schnell, 2 normal, 3 gründlich
    #[arg(long, default_value_t = 2)]
    detail: u8,
    /// Sort out technically unusable photos (blurred, shaken, badly exposed, misfires) into rejected/<reason> /
    /// Unbrauchbare Fotos (unscharf, verwackelt, falsch belichtet, Fehlauslösung) nach aussortiert/<grund> verschieben
    #[arg(long)]
    cull: bool,
    /// Culling strictness: 1 loose, 2 normal, 3 strict / Strenge: 1 locker, 2 normal, 3 streng
    #[arg(long, default_value_t = 2)]
    cull_level: u8,
    /// Only these criteria, comma separated: blur,shake,dark,bright,misfire / Nur diese Kriterien
    #[arg(long, value_delimiter = ',')]
    cull_only: Vec<String>,
    /// Blurred below this sharpness of the sharpest region (default 10) / Unscharf unter dieser Schärfe
    #[arg(long)]
    cull_sharp: Option<f32>,
    /// Underexposed when the brightest 1 % stays below this (0-255, default 45) / Zu dunkel unter diesem Wert
    #[arg(long)]
    cull_dark: Option<f32>,
    /// Overexposed from this share of blown-out pixels (0-1, default 0.5) / Zu hell ab diesem Anteil
    #[arg(long)]
    cull_bright: Option<f32>,
    /// Also move the usable photos, into selected / Auch die brauchbaren Fotos nach verwendet verschieben
    #[arg(long)]
    cull_move_kept: bool,
    /// Do not look for similar images (only exact copies) / Keine ähnlichen Bilder suchen
    #[arg(long)]
    no_similar: bool,
    /// Show debug log lines / Detail-Protokoll anzeigen
    #[arg(long)]
    verbose: bool,
    /// Start immediately in the GUI / In der Oberfläche sofort starten
    #[arg(long)]
    start: bool,
    /// Open the GUI (also with folder) / Oberfläche starten
    #[arg(long)]
    gui: bool,
    /// Ask GitHub whether a newer version exists (only this request is sent) / Nach Updates suchen
    #[arg(long)]
    check_update: bool,
}

fn main() -> anyhow::Result<()> {
    let a = Args::parse();
    if a.check_update {
        tidyframe::config::set_lang(Lang::parse(&a.lang));
        let mine = tidyframe::update::current();
        match tidyframe::update::check().map_err(|e| anyhow::anyhow!(e))? {
            tidyframe::update::Check::UpToDate { latest } => println!("{} ({mine}; {latest})", tidyframe::tr!("TidyFrame ist aktuell", "TidyFrame is up to date")),
            tidyframe::update::Check::Newer { latest, url, .. } => println!("{} {latest} ({mine}): {url}", tidyframe::tr!("Neue Version verfügbar:", "New version available:")),
        }
        return Ok(());
    }
    if a.folder.is_none() || a.gui {
        #[cfg(windows)]
        unsafe {
            FreeConsole();
        }
        gui::run(a.folder, a.start, a.by_class, a.cull, Lang::parse(&a.lang)).map_err(|e| anyhow::anyhow!("{e}"))?;
        return Ok(());
    }
    // Without a terminal (pipe/script) log lines go straight to stderr; otherwise the dashboard shows them.
    tidyframe::config::set_lang(Lang::parse(&a.lang));
    tidyframe::log::set_stderr(!std::io::IsTerminal::is_terminal(&std::io::stderr()));
    let root = a.folder.unwrap();
    if a.undo {
        println!("{}", tidyframe::tr!("{} Dateien zurückgeholt", "{} files restored", execute::undo_last(&root)?));
        return Ok(());
    }
    if a.flatten {
        let moves = tidyframe::flatten::plan(&root);
        for m in &moves {
            println!("{} → {}", m.from.display(), m.to.display());
        }
        if !a.apply {
            println!("{}", tidyframe::tr!("Trockenlauf: {} Dateien würden in den Ordner geholt (mit --apply ausführen)", "Dry run: {} files would be moved up (run with --apply)", moves.len()));
            return Ok(());
        }
        let o = tidyframe::flatten::run(&root, &moves)?;
        println!("{}", tidyframe::tr!("{} verschoben, {} übersprungen, {} leere Ordner entfernt", "{} moved, {} skipped, {} empty folders removed", o.moved, o.skipped, o.dirs_removed));
        return Ok(());
    }
    let mut cfg = Config::new(root);
    cfg.dry_run = !a.apply;
    cfg.lang = Lang::parse(&a.lang);
    cfg.similar_threshold = a.threshold.min(12);
    cfg.by_class = a.by_class;
    cfg.detail = a.detail.clamp(1, 3);
    cfg.similar = !a.no_similar;
    cfg.cull = a.cull;
    cfg.cull_move_kept = a.cull_move_kept;
    let mut cs = tidyframe::quality::CullSettings::default().with_strictness(a.cull_level);
    if !a.cull_only.is_empty() {
        let on = |k: &str| a.cull_only.iter().any(|x| x.trim().eq_ignore_ascii_case(k));
        (cs.blur, cs.shake, cs.dark, cs.bright, cs.misfire) = (on("blur"), on("shake"), on("dark"), on("bright"), on("misfire"));
        if !cs.any() {
            anyhow::bail!("--cull-only: blur, shake, dark, bright, misfire");
        }
    }
    if let Some(v) = a.cull_sharp {
        cs.min_sharp = v;
    }
    if let Some(v) = a.cull_dark {
        cs.dark_p99 = v;
    }
    if let Some(v) = a.cull_bright {
        cs.bright_share = v;
    }
    cfg.cull_settings = cs;
    let budget = Budget::new(a.limit);
    println!("{}", tidyframe::tr!("Rechenkerne: {} von {} ({} %)", "Cores: {} of {} ({} %)", budget.threads(), budget.cores(), budget.percent()));
    let progress = Arc::new(Progress::default());
    use std::io::IsTerminal;
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let live = std::io::stderr().is_terminal();
    let h = if live {
        Some(tidyframe::cli::dashboard(progress.clone(), budget.clone(), stop.clone(), a.verbose))
    } else {
        None
    };
    let result = pipeline::run(&cfg, &budget, &progress);
    stop.store(true, std::sync::atomic::Ordering::SeqCst);
    if let Some(h) = h {
        let _ = h.join();
    }
    let rep = result?;
    eprintln!();
    println!("{}", tidyframe::tr!("Gefunden: {}", "Found: {}", rep.scanned));
    for b in ALL_BUCKETS.into_iter().filter(|b| (cfg.by_class || !b.is_subject()) && (cfg.cull || *b != Bucket::Rejected) && (cfg.cull_move_kept || *b != Bucket::Selected)) {
        println!("{}: {}", b.dir(cfg.lang), rep.count(b));
        if b == Bucket::Rejected {
            let mut by: std::collections::BTreeMap<String, usize> = Default::default();
            for m in rep.moves.iter().filter(|m| m.bucket == b) {
                *by.entry(m.group.clone().unwrap_or_default()).or_default() += 1;
            }
            for (g, n) in by {
                println!("  {}/{g}: {n}", b.dir(cfg.lang));
            }
        }
    }
    for g in &rep.groups {
        println!("  {}/{}: {}", Bucket::Subjects.dir(cfg.lang), g.name, g.files.len());
    }
    println!("{}", if rep.dry_run { tidyframe::tr!("Trockenlauf: nichts verschoben (mit --apply ausführen)", "Dry run: nothing moved (run with --apply)") } else { tidyframe::tr!("Verschoben: {}", "Moved: {}", rep.applied) });
    Ok(())
}
