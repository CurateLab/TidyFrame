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
    tidyframe::log::set_stderr(a.verbose);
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
    let p2 = progress.clone();
    let h = std::thread::spawn(move || {
        while p2.step() != pipeline::Step::Done {
            eprint!("\r{:?} {:.0} %  {:.1}/s   ", p2.step(), p2.percent(), p2.rate());
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
    });
    let rep = pipeline::run(&cfg, &budget, &progress)?;
    let _ = h.join();
    eprintln!();
    println!("Gefunden: {}", rep.scanned);
    for b in ALL_BUCKETS {
        println!("{}: {}", b.dir(cfg.lang), rep.count(b));
    }
    println!("{}", if rep.dry_run { "Trockenlauf: nichts verschoben (mit --apply ausführen)".to_string() } else { format!("Verschoben: {}", rep.applied) });
    Ok(())
}
