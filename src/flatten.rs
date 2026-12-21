//! "Flatten": moves every photo and video from the subfolders of a folder up into the folder itself,
//! then removes the subfolders that are empty afterwards. Nothing is deleted except empty
//! folders; every move is journaled, so "Undo last run" brings the files back (and recreates
//! the folders).
use crate::execute::{free_name, move_verified, new_journal, JournalEntry};
use crate::log;
use anyhow::Result;
use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

/// Extensions that are moved besides images: videos and Apple edit sidecars.
const OTHER_MEDIA: [&str; 10] = ["mov", "mp4", "m4v", "avi", "mkv", "3gp", "mts", "wmv", "mpg", "aae"];

/// Photos, videos and `.aae` sidecars. Other files (logs, CSV, JSON of other tools) stay put.
pub fn is_media(p: &Path) -> bool {
    crate::scan::is_image(p)
        || p.extension().and_then(|e| e.to_str()).map(|e| OTHER_MEDIA.contains(&e.to_ascii_lowercase().as_str())).unwrap_or(false)
}

/// Hidden folders (`.tidyframe`, `.git`, …) are never entered.
fn hidden(e: &walkdir::DirEntry) -> bool {
    e.depth() > 0 && e.file_type().is_dir() && e.file_name().to_str().map(|n| n.starts_with('.')).unwrap_or(false)
}

/// One planned move: a file below a subfolder and its new place directly in the root.
#[derive(Debug, Clone)]
pub struct FlatMove {
    pub from: PathBuf,
    pub to: PathBuf,
}

/// Plans the moves without touching anything. Name clashes get `_1`, `_2`, … like elsewhere.
pub fn plan(root: &Path) -> Vec<FlatMove> {
    let mut taken: HashSet<PathBuf> = HashSet::new();
    let mut out = Vec::new();
    let walker = WalkDir::new(root).sort_by_file_name().into_iter().filter_entry(|e| !hidden(e));
    for e in walker.flatten() {
        if e.depth() < 2 || !e.file_type().is_file() || !is_media(e.path()) {
            continue;
        }
        let name = e.file_name();
        let mut to = free_name(root, name);
        if taken.contains(&to) {
            let p = Path::new(name);
            let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("file").to_string();
            let ext = p.extension().and_then(|s| s.to_str()).map(|s| s.to_string());
            for n in 1.. {
                let cand = root.join(match &ext {
                    Some(x) => format!("{stem}_{n}.{x}"),
                    None => format!("{stem}_{n}"),
                });
                if !cand.exists() && !taken.contains(&cand) {
                    to = cand;
                    break;
                }
            }
        }
        taken.insert(to.clone());
        out.push(FlatMove { from: e.path().to_path_buf(), to });
    }
    out
}

/// Result of a flatten run.
#[derive(Debug, Default)]
pub struct Outcome {
    pub moved: usize,
    pub skipped: usize,
    pub dirs_removed: usize,
}

/// Executes the plan, writes a journal (undo works as for a sort run) and removes empty subfolders.
pub fn run(root: &Path, moves: &[FlatMove]) -> Result<Outcome> {
    let mut jf = new_journal(root)?;
    let mut o = Outcome::default();
    for m in moves {
        // The planned name may have been taken meanwhile: pick a free one again.
        let to = if m.to.exists() { free_name(root, m.to.file_name().unwrap_or_default()) } else { m.to.clone() };
        match move_verified(&m.from, &to) {
            Ok(()) => {
                log::info(crate::tr!("Verschoben: {} → {}", "Moved: {} → {}", m.from.display(), to.display()));
                writeln!(jf, "{}", serde_json::to_string(&JournalEntry { from: m.from.clone(), to })?)?;
                jf.flush()?;
                o.moved += 1;
            }
            Err(e) => {
                log::error(crate::tr!("Übersprungen: {} ({})", "Skipped: {} ({})", m.from.display(), e));
                o.skipped += 1;
            }
        }
    }
    o.dirs_removed = remove_empty_dirs(root);
    Ok(o)
}

/// Removes every empty folder below `root` (deepest first). Hidden folders are kept.
/// `remove_dir` only succeeds on empty folders, so no file can be lost here.
pub fn remove_empty_dirs(root: &Path) -> usize {
    let mut dirs: Vec<PathBuf> = WalkDir::new(root)
        .min_depth(1)
        .into_iter()
        .filter_entry(|e| !hidden(e))
        .flatten()
        .filter(|e| e.file_type().is_dir())
        .map(|e| e.into_path())
        .collect();
    dirs.sort_by_key(|d| std::cmp::Reverse(d.components().count()));
    let mut n = 0;
    for d in dirs {
        if std::fs::remove_dir(&d).is_ok() {
            log::info(crate::tr!("Leeren Ordner entfernt: {}", "Removed empty folder: {}", d.display()));
            n += 1;
        }
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::STATE_DIR;
    use std::fs;

    /// Sorted by TidyFrame or by hand before: everything ends up flat in the chosen folder.
    #[test]
    fn flatten_after_a_sort_run_and_own_folders() {
        use crate::{config::{Bucket, Lang}, plan::PlannedMove};
        let d = tempfile::tempdir().unwrap();
        let r = d.path();
        fs::create_dir_all(r.join("own/2026")).unwrap();
        for n in ["a.NEF", "b.NEF", "c.NEF", "own/2026/d.NEF"] {
            fs::write(r.join(n), n.as_bytes()).unwrap();
        }
        let mv = |n: &str, bucket, group: Option<&str>| PlannedMove { from: r.join(n), bucket, keep: None, group: group.map(String::from) };
        let moves = [mv("a.NEF", Bucket::Similar, None), mv("b.NEF", Bucket::Subjects, Some("beach")), mv("c.NEF", Bucket::Rejected, Some("blurred"))];
        crate::execute::run(r, Lang::En, &moves, |_, _| {}).unwrap();
        let o = run(r, &plan(r)).unwrap();
        assert_eq!((o.moved, o.skipped), (4, 0));
        for n in ["a.NEF", "b.NEF", "c.NEF", "d.NEF"] {
            assert!(r.join(n).exists(), "{n}");
        }
        let dirs: Vec<_> = fs::read_dir(r).unwrap().flatten().filter(|e| e.path().is_dir()).map(|e| e.file_name()).collect();
        assert_eq!(dirs, [STATE_DIR], "no folders left");
    }

    #[test]
    fn flatten_moves_up_renames_clashes_removes_empty_and_undoes() {
        let d = tempfile::tempdir().unwrap();
        let r = d.path();
        fs::create_dir_all(r.join("a/b")).unwrap();
        fs::create_dir_all(r.join("c")).unwrap();
        fs::create_dir_all(r.join("empty/deeper")).unwrap();
        fs::create_dir_all(r.join(STATE_DIR)).unwrap();
        fs::write(r.join("IMG.JPG"), b"root").unwrap();
        fs::write(r.join("a/b/IMG.JPG"), b"ab").unwrap();
        fs::write(r.join("c/IMG.JPG"), b"c").unwrap();
        fs::write(r.join("c/note.txt"), b"t").unwrap();
        fs::create_dir_all(r.join("d")).unwrap();
        fs::write(r.join(STATE_DIR).join("cache.json"), b"{}").unwrap();
        fs::create_dir_all(r.join("_log")).unwrap();
        fs::write(r.join("_log/journal.jsonl"), b"x").unwrap();
        fs::write(r.join("c/clip.MOV"), b"v").unwrap();

        let p = plan(r);
        assert_eq!(p.len(), 3, "{p:?}");
        let o = run(r, &p).unwrap();
        assert_eq!((o.moved, o.skipped), (3, 0));
        assert!(r.join("_log/journal.jsonl").exists(), "other tools' files stay");
        assert_eq!(fs::read(r.join("IMG.JPG")).unwrap(), b"root");
        assert_eq!(fs::read(r.join("IMG_1.JPG")).unwrap(), b"ab");
        assert_eq!(fs::read(r.join("IMG_2.JPG")).unwrap(), b"c");
        assert!(r.join("clip.MOV").exists());
        assert!(r.join("c/note.txt").exists(), "non-media stays, so c/ stays");
        assert!(!r.join("a").exists() && !r.join("d").exists() && !r.join("empty").exists());
        assert!(r.join(STATE_DIR).join("cache.json").exists());

        assert_eq!(crate::execute::undo_last(r).unwrap(), 3);
        assert!(r.join("IMG.JPG").exists(), "undo never removes the chosen folder's own files");
        assert_eq!(fs::read(r.join("a/b/IMG.JPG")).unwrap(), b"ab");
        assert_eq!(fs::read(r.join("c/IMG.JPG")).unwrap(), b"c");
        assert_eq!(fs::read(r.join("IMG.JPG")).unwrap(), b"root");
    }
}
