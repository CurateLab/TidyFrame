use clap::Parser;
use std::path::PathBuf;
use std::sync::Arc;
use tidyframe::config::{Config, Lang, ALL_BUCKETS};
use tidyframe::pipeline::{self, Progress};
use tidyframe::resources::Budget;
use tidyframe::{execute, gui};

#[cfg(windows)]
extern "system" {
    fn FreeConsole() -> i32;
}

/// Offline-Foto-Sortierer. Ohne Ordner startet die Oberfläche.
#[derive(Parser)]
#[command(version, about)]
struct Args {
    /// Ordner, der sortiert werden soll
    folder: Option<PathBuf>,
    /// Wirklich verschieben (ohne diese Option nur Trockenlauf)
    #[arg(long)]
    apply: bool,
    /// Letzten Lauf rückgängig machen
    #[arg(long)]
    undo: bool,
    /// Sprache der Ordnernamen: de oder en
    #[arg(long, default_value = "de")]
    lang: String,
    /// Anteil des PCs in Prozent (1-100)
    #[arg(long, default_value_t = 75)]
    limit: usize,
    /// Ähnlichkeit: maximaler Abstand 0-64
    #[arg(long, default_value_t = 6)]
    threshold: u32,
    /// Protokoll auf stderr ausgeben
    #[arg(long)]
    verbose: bool,
    /// In der Oberfläche sofort starten
    #[arg(long)]
    start: bool,
    /// Oberfläche starten (auch mit Ordner)
    #[arg(long)]
    gui: bool,
}

fn main() -> anyhow::Result<()> {
    let a = Args::parse();
    if a.folder.is_none() || a.gui {
        #[cfg(windows)]
        unsafe {
            FreeConsole();
        }
        gui::run(a.folder, a.start).map_err(|e| anyhow::anyhow!("{e}"))?;
        return Ok(());
    }
    // Ohne Terminal (Pipe/Skript) laufen Protokollzeilen direkt auf stderr, sonst zeigt sie das Dashboard.
    tidyframe::log::set_stderr(!std::io::IsTerminal::is_terminal(&std::io::stderr()));
    let root = a.folder.unwrap();
    if a.undo {
        println!("{} Dateien zurückgeholt", execute::undo_last(&root)?);
        return Ok(());
    }
    let mut cfg = Config::new(root);
    cfg.dry_run = !a.apply;
    cfg.lang = Lang::parse(&a.lang);
    cfg.similar_threshold = a.threshold;
    let budget = Budget::new(a.limit);
    println!("Rechenkerne: {} von {} ({} %)", budget.threads(), budget.cores(), budget.percent());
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
    println!("Gefunden: {}", rep.scanned);
    for b in ALL_BUCKETS {
        println!("{}: {}", b.dir(cfg.lang), rep.count(b));
    }
    println!("{}", if rep.dry_run { "Trockenlauf: nichts verschoben (mit --apply ausführen)".to_string() } else { format!("Verschoben: {}", rep.applied) });
    Ok(())
}
