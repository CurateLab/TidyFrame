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
        gui::run(a.folder, a.start, a.by_class, Lang::parse(&a.lang)).map_err(|e| anyhow::anyhow!("{e}"))?;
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
    for b in ALL_BUCKETS.into_iter().filter(|b| cfg.by_class || !b.is_subject()) {
        println!("{}: {}", b.dir(cfg.lang), rep.count(b));
    }
    for g in &rep.groups {
        println!("  {}/{}: {}", Bucket::Subjects.dir(cfg.lang), g.name, g.files.len());
    }
    println!("{}", if rep.dry_run { tidyframe::tr!("Trockenlauf: nichts verschoben (mit --apply ausführen)", "Dry run: nothing moved (run with --apply)") } else { tidyframe::tr!("Verschoben: {}", "Moved: {}", rep.applied) });
    Ok(())
}
