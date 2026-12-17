use crate::config::is_managed_dir;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;
use walkdir::WalkDir;

pub const IMAGE_EXTS: [&str; 10] = [
    "jpg", "jpeg", "png", "gif", "bmp", "tif", "tiff", "webp", "heic", "heif",
];

#[derive(Clone, Debug)]
pub struct FileEntry {
    pub path: PathBuf,
    pub size: u64,
    pub mtime: u64,
}

pub fn is_image(p: &Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .map(|e| IMAGE_EXTS.contains(&e.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
        || crate::raw::is_raw(p)
}

/// All image files below `root`; our own target folders are skipped.
pub fn scan(root: &Path) -> Vec<FileEntry> {
    let mut out = Vec::new();
    let walker = WalkDir::new(root).into_iter().filter_entry(|e| {
        !(e.depth() > 0
            && e.file_type().is_dir()
            && e.file_name().to_str().map(is_managed_dir).unwrap_or(false))
    });
    for e in walker.flatten() {
        if !e.file_type().is_file() || !is_image(e.path()) {
            continue;
        }
        if let Ok(md) = e.metadata() {
            let mtime = md
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            out.push(FileEntry {
                path: e.path().to_path_buf(),
                size: md.len(),
                mtime,
            });
        }
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out
}
