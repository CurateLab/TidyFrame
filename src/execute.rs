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

pub(crate) fn free_name(dir: &Path, name: &std::ffi::OsStr) -> PathBuf {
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

/// Moves with a size check; across drives, copies with a hash check.
pub(crate) fn move_verified(from: &Path, to: &Path) -> Result<()> {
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
    fs::remove_file(from)?; // only after the copy was verified successfully
    Ok(())
}

/// Target folder of a move: the bucket folder plus the file's subfolder below `root`,
/// so `root/102APPLE/IMG.JPG` goes to `root/similar_to_review/102APPLE/IMG.JPG`.
pub fn target_dir(root: &Path, lang: Lang, m: &PlannedMove) -> PathBuf {
    let sub = m.from.parent().and_then(|p| p.strip_prefix(root).ok()).unwrap_or(Path::new(""));
    let base = root.join(m.bucket.rel(lang));
    match &m.group {
        Some(g) => base.join(g).join(sub),
        None => base.join(sub),
    }
}

/// Executes the plan and writes a journal. Returns the moves actually made.
/// Creates a new journal file below `root/.tidyframe`; never overwrites an existing one.
pub(crate) fn new_journal(root: &Path) -> Result<fs::File> {
    let state = root.join(STATE_DIR);
    fs::create_dir_all(&state)?;
    let mut stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_secs();
    loop {
        let jpath = state.join(format!("journal-{stamp}.jsonl"));
        if !jpath.exists() && !jpath.with_extension("undone").exists() {
            return Ok(fs::File::create(&jpath)?);
        }
        stamp += 1;
    }
}

pub fn run(root: &Path, lang: Lang, moves: &[PlannedMove], mut on_step: impl FnMut(usize, &Path)) -> Result<Vec<JournalEntry>> {
    let mut jf = new_journal(root)?;
    let mut done = Vec::new();
    for (i, m) in moves.iter().enumerate() {
        on_step(i, &m.from);
        let dir = target_dir(root, lang, m);
        fs::create_dir_all(&dir)?;
        let name = m.from.file_name().with_context(|| crate::tr!("Dateiname fehlt", "missing file name"))?;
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

/// Undoes the last run. Returns the number of restored files.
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Bucket;

    #[test]
    fn target_keeps_subfolders() {
        let root = Path::new("R");
        let mv = |from: PathBuf| PlannedMove { from, bucket: Bucket::Similar, keep: None, group: None };
        let deep = mv(root.join("102APPLE").join("a").join("IMG_1.JPG"));
        assert_eq!(target_dir(root, Lang::En, &deep), root.join("similar_to_review").join("102APPLE").join("a"));
        let top = mv(root.join("IMG_2.JPG"));
        assert_eq!(target_dir(root, Lang::En, &top), root.join("similar_to_review"));
        let subj = PlannedMove { from: root.join("x").join("p.jpg"), bucket: Bucket::Subjects, keep: None, group: Some("platine".into()) };
        assert_eq!(target_dir(root, Lang::De, &subj), root.join("motive").join("platine").join("x"));
    }

    #[test]
    fn run_and_undo_with_subfolders() {
        let d = tempfile::tempdir().unwrap();
        let r = d.path();
        fs::create_dir_all(r.join("102APPLE")).unwrap();
        let f = r.join("102APPLE").join("IMG_1.JPG");
        fs::write(&f, b"x").unwrap();
        let moves = [PlannedMove { from: f.clone(), bucket: Bucket::Similar, keep: None, group: None }];
        let done = run(r, Lang::En, &moves, |_, _| {}).unwrap();
        assert_eq!(done[0].to, r.join("similar_to_review").join("102APPLE").join("IMG_1.JPG"));
        assert!(!f.exists());
        assert_eq!(undo_last(r).unwrap(), 1);
        assert!(f.exists());
    }
}
