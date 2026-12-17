use crate::config::{Lang, STATE_DIR};
use crate::log;
use crate::plan::PlannedMove;
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize, Debug)]
pub struct JournalEntry {
    pub from: PathBuf,
    pub to: PathBuf,
}

fn free_name(dir: &Path, name: &std::ffi::OsStr) -> PathBuf {
    let first = dir.join(name);
    if !first.exists() {
        return first;
    }
    let p = Path::new(name);
    let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("file");
    let ext = p.extension().and_then(|s| s.to_str());
    for n in 1.. {
        let cand = match ext {
            Some(e) => format!("{stem}_{n}.{e}"),
            None => format!("{stem}_{n}"),
        };
        let c = dir.join(cand);
        if !c.exists() {
            return c;
        }
    }
    unreachable!()
}

/// Verschiebt mit Größenprüfung; bei Laufwerkswechsel Kopie mit Hash-Prüfung.
fn move_verified(from: &Path, to: &Path) -> Result<()> {
    let size = fs::metadata(from)?.len();
    if fs::rename(from, to).is_ok() {
        if fs::metadata(to)?.len() != size {
            bail!(crate::tr!("Größe nach dem Verschieben stimmt nicht: {}", "Size mismatch after moving: {}", to.display()));
        }
        return Ok(());
    }
    let before = blake3::hash(&fs::read(from)?);
    fs::copy(from, to)?;
    if blake3::hash(&fs::read(to)?) != before {
        let _ = fs::remove_file(to);
        bail!(crate::tr!("Hash-Prüfung fehlgeschlagen: {}", "Hash check failed: {}", from.display()));
    }
    fs::remove_file(from)?; // erst nach erfolgreicher Prüfung der Kopie
    Ok(())
}

/// Führt den Plan aus und schreibt ein Journal. Gibt die tatsächlichen Verschiebungen zurück.
pub fn run(root: &Path, lang: Lang, moves: &[PlannedMove], mut on_step: impl FnMut(usize, &Path)) -> Result<Vec<JournalEntry>> {
    let state = root.join(STATE_DIR);
    fs::create_dir_all(&state)?;
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_secs();
    let jpath = state.join(format!("journal-{stamp}.jsonl"));
    let mut jf = fs::File::create(&jpath)?;
    let mut done = Vec::new();
    for (i, m) in moves.iter().enumerate() {
        on_step(i, &m.from);
        let dir = root.join(m.bucket.rel(lang));
        fs::create_dir_all(&dir)?;
        let name = m.from.file_name().context("Dateiname fehlt")?;
        let to = free_name(&dir, name);
        if let Err(e) = move_verified(&m.from, &to) {
            log::error(crate::tr!("Übersprungen: {} ({})", "Skipped: {} ({})", m.from.display(), e));
            continue;
        }
        log::info(crate::tr!("Verschoben: {} → {}", "Moved: {} → {}", m.from.display(), to.display()));
        let e = JournalEntry { from: m.from.clone(), to };
        writeln!(jf, "{}", serde_json::to_string(&e)?)?;
        jf.flush()?;
        done.push(e);
    }
    Ok(done)
}

/// Macht den letzten Lauf rückgängig. Gibt die Anzahl zurückgeholter Dateien zurück.
pub fn undo_last(root: &Path) -> Result<usize> {
    let state = root.join(STATE_DIR);
    let mut js: Vec<PathBuf> = fs::read_dir(&state)
        .with_context(|| crate::tr!("kein Journal vorhanden", "no journal found"))?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().map(|e| e == "jsonl").unwrap_or(false))
        .collect();
    js.sort();
    let Some(last) = js.pop() else { bail!(crate::tr!("kein Journal vorhanden", "no journal found")) };
    let text = fs::read_to_string(&last)?;
    let entries: Vec<JournalEntry> = text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
    let mut n = 0;
    for e in entries.iter().rev() {
        if e.to.exists() && !e.from.exists() {
            if let Some(d) = e.from.parent() {
                let _ = fs::create_dir_all(d);
            }
            if move_verified(&e.to, &e.from).is_ok() {
                log::info(crate::tr!("Zurückgeholt: {} → {}", "Restored: {} → {}", e.to.display(), e.from.display()));
                n += 1;
            }
        }
    }
    fs::rename(&last, last.with_extension("undone"))?;
    Ok(n)
}
