//! Live console dashboard: gauges for CPU/RAM/GPU/disk, progress and log.
use crate::log::{self, Level};
use crate::pipeline::{Progress, Step};
use crate::resources::{Budget, Monitor, Stats};
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const LINES: usize = 7;

#[cfg(windows)]
pub fn enable_vt() {
    extern "system" {
        fn GetStdHandle(n: u32) -> isize;
        fn GetConsoleMode(h: isize, m: *mut u32) -> i32;
        fn SetConsoleMode(h: isize, m: u32) -> i32;
    }
    unsafe {
        for id in [-11i32 as u32, -12i32 as u32] {
            let h = GetStdHandle(id);
            let mut m = 0u32;
            if GetConsoleMode(h, &mut m) != 0 {
                SetConsoleMode(h, m | 0x0004); // ENABLE_VIRTUAL_TERMINAL_PROCESSING
            }
        }
    }
}
#[cfg(not(windows))]
pub fn enable_vt() {}

/// Green → yellow → red depending on load.
pub fn load_rgb(pct: f32) -> (u8, u8, u8) {
    let f = (pct / 100.0).clamp(0.0, 1.0);
    let (g, y, r) = ((60.0, 190.0, 90.0), (235.0, 195.0, 40.0), (225.0, 60.0, 50.0));
    let lerp = |a: (f32, f32, f32), b: (f32, f32, f32), t: f32| ((a.0 + (b.0 - a.0) * t) as u8, (a.1 + (b.1 - a.1) * t) as u8, (a.2 + (b.2 - a.2) * t) as u8);
    if f < 0.5 { lerp(g, y, f / 0.5) } else { lerp(y, r, (f - 0.5) / 0.5) }
}

pub fn bar(pct: f32, width: usize) -> String {
    let n = ((pct / 100.0).clamp(0.0, 1.0) * width as f32).round() as usize;
    let (r, g, b) = load_rgb(pct);
    format!("\x1b[38;2;{r};{g};{b}m{}\x1b[90m{}\x1b[0m", "█".repeat(n), "░".repeat(width - n))
}

fn gauge_line(label: &str, total: Option<f32>, own: Option<f32>) -> String {
    match total {
        Some(t) => format!("{label:<5} {} {:>3.0} %{}", bar(t, 30), t, own.map(|o| format!("   TidyFrame {o:.0} %")).unwrap_or_default()),
        None => format!("{label:<5} \x1b[90m{} {}\x1b[0m", "░".repeat(30), tr("nicht auslesbar", "not available")),
    }
}

fn tail(s: &str, n: usize) -> String {
    let c: Vec<char> = s.chars().collect();
    if c.len() <= n { s.to_string() } else { format!("…{}", c[c.len() - n + 1..].iter().collect::<String>()) }
}

fn tr(de: &'static str, en: &'static str) -> &'static str {
    if crate::config::lang() == crate::config::Lang::En { en } else { de }
}

fn step_name(s: Step) -> &'static str {
    match s {
        Step::Idle => tr("Start", "Start"),
        Step::Scan => tr("Suchen", "Scanning"),
        Step::Quick => tr("Stufe 1: Schnellprüfung", "Stage 1: quick check"),
        Step::Exact => tr("Stufe 2: Inhalt vergleichen", "Stage 2: compare content"),
        Step::Decode => tr("Stufe 3: Bilder grob prüfen", "Stage 3: coarse image check"),
        Step::Cull => tr("Unbrauchbare suchen", "Finding unusable photos"),
        Step::Refine => tr("Stufe 4: unklare Fälle fein prüfen", "Stage 4: fine check of unclear cases"),
        Step::Plan => tr("Planen", "Planning"),
        Step::Classify => tr("Stufe 5: Motive erkennen", "Stage 5: detect subjects"),
        Step::Move => tr("Verschieben", "Moving"),
        Step::Done => tr("Fertig", "Done"),
    }
}

fn draw(first: bool, p: &Progress, budget: &Budget, s: &Stats) {
    let mut e = std::io::stderr().lock();
    if !first {
        let _ = write!(e, "\x1b[{LINES}A");
    }
    let finished = p.step() == Step::Done;
    let done = p.done.load(Ordering::SeqCst);
    let total = p.total.load(Ordering::SeqCst);
    let pct = if finished { 100.0 } else { p.percent() };
    let eta = p.eta_secs().map(|x| format!("{}:{:02}", x / 60, x % 60)).unwrap_or_else(|| "–".into());
    let lines = [
        if finished { format!("\x1b[1mTidyFrame\x1b[0m  {}", tr("Fertig", "Done")) } else { format!("\x1b[1mTidyFrame\x1b[0m  {}   {done}/{total}   {:.1} {}   {} {eta}", step_name(p.step()), p.rate(), tr("Bilder/s", "images/s"), tr("Restzeit", "ETA")) },
        format!("{} {} {:>3.0} %", tr("Fortschritt", "Progress"), bar(pct, 30), pct),
        gauge_line("CPU", Some(s.cpu_total), Some(s.cpu_self)),
        gauge_line("RAM", Some(s.ram_total), Some(s.ram_self)),
        gauge_line("GPU", s.gpu, None),
        gauge_line(tr("Disk", "Disk"), s.disk, None),
        format!("\x1b[90m{} {}/{} ({} %) · {} {} % · {}\x1b[0m", tr("Kerne", "Cores"), budget.threads(), budget.cores(), budget.percent(), tr("RAM-Limit", "RAM limit"), budget.ram_percent(), tail(&p.current.lock().unwrap(), 70)),
    ];
    for l in lines {
        let _ = writeln!(e, "\x1b[2K{l}");
    }
    let _ = e.flush();
}

/// Runs in its own thread until `stop` is set.
pub fn dashboard(progress: Arc<Progress>, budget: Budget, stop: Arc<AtomicBool>, verbose: bool) -> std::thread::JoinHandle<()> {
    enable_vt();
    std::thread::spawn(move || {
        let mut mon = Monitor::new();
        let mut stats = Stats::default();
        let mut last_sample = Instant::now() - Duration::from_secs(5);
        let mut seen = 0u64;
        let mut first = true;
        let min = if verbose { Level::Debug } else { Level::Info };
        loop {
            if last_sample.elapsed() > Duration::from_millis(1000) {
                stats = mon.sample();
                last_sample = Instant::now();
            }
            let (entries, total) = log::since(seen, min);
            seen = total;
            if !first && !entries.is_empty() {
                // Clear the dashboard block, print log lines above it, redraw the block
                let mut e = std::io::stderr().lock();
                let _ = write!(e, "\x1b[{LINES}A");
                for _ in 0..LINES {
                    let _ = writeln!(e, "\x1b[2K");
                }
                let _ = write!(e, "\x1b[{LINES}A");
                for en in &entries {
                    let _ = writeln!(e, "\x1b[2K{}", en.line());
                }
                first = true;
            } else if first && !entries.is_empty() {
                let mut e = std::io::stderr().lock();
                for en in &entries {
                    let _ = writeln!(e, "{}", en.line());
                }
            }
            draw(first, &progress, &budget, &stats);
            first = false;
            if stop.load(Ordering::SeqCst) {
                break;
            }
            std::thread::sleep(Duration::from_millis(400));
        }
    })
}
