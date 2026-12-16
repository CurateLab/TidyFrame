use crate::config::STATE_DIR;
use crate::scan::FileEntry;
use image::imageops::FilterType;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Analysis {
    pub size: u64,
    pub mtime: u64,
    pub blake3: String,
    /// Perceptual Hash (dHash); `None` bei HEIC (bis v0.2) oder Fehler.
    pub dhash: Option<u64>,
    pub broken: bool,
}

pub fn is_heif(path: &Path) -> bool {
    matches!(
        path.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).as_deref(),
        Some("heic") | Some("heif")
    )
}

/// dHash: 9x8 Graustufen, Vergleich benachbarter Pixel je Zeile.
pub fn dhash(img: &image::DynamicImage) -> u64 {
    let g = img.resize_exact(9, 8, FilterType::Triangle).to_luma8();
    let mut h = 0u64;
    for y in 0..8 {
        for x in 0..8 {
            h <<= 1;
            if g.get_pixel(x, y)[0] > g.get_pixel(x + 1, y)[0] {
                h |= 1;
            }
        }
    }
    h
}

pub fn hamming(a: u64, b: u64) -> u32 {
    (a ^ b).count_ones()
}

/// Liest die Datei einmal, bildet Inhalts-Hash und prüft/hasht das Bild.
pub fn analyze(f: &FileEntry) -> Analysis {
    let bytes = match std::fs::read(&f.path) {
        Ok(b) => b,
        Err(_) => {
            return Analysis { size: f.size, mtime: f.mtime, blake3: String::new(), dhash: None, broken: true }
        }
    };
    let hash = blake3::hash(&bytes).to_hex().to_string();
    if bytes.is_empty() {
        return Analysis { size: f.size, mtime: f.mtime, blake3: hash, dhash: None, broken: true };
    }
    if is_heif(&f.path) {
        // Dekodierung folgt in v0.2; hier nur Kennung prüfen.
        let ok = bytes.len() > 12 && &bytes[4..8] == b"ftyp";
        return Analysis { size: f.size, mtime: f.mtime, blake3: hash, dhash: None, broken: !ok };
    }
    match image::load_from_memory(&bytes) {
        Ok(img) => Analysis { size: f.size, mtime: f.mtime, blake3: hash, dhash: Some(dhash(&img)), broken: false },
        Err(_) => Analysis { size: f.size, mtime: f.mtime, blake3: hash, dhash: None, broken: true },
    }
}

#[derive(Default, Serialize, Deserialize)]
pub struct Cache(pub HashMap<String, Analysis>);

impl Cache {
    fn file(root: &Path) -> std::path::PathBuf {
        root.join(STATE_DIR).join("cache.json")
    }
    pub fn load(root: &Path) -> Cache {
        std::fs::read(Self::file(root))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }
    pub fn save(&self, root: &Path) {
        let f = Self::file(root);
        if let Some(d) = f.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        if let Ok(b) = serde_json::to_vec(self) {
            let _ = std::fs::write(f, b);
        }
    }
    pub fn get(&self, f: &FileEntry) -> Option<&Analysis> {
        self.0
            .get(&f.path.to_string_lossy().to_string())
            .filter(|a| a.size == f.size && a.mtime == f.mtime && !a.broken)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hamming_counts_bits() {
        assert_eq!(hamming(0b1011, 0b0001), 2);
    }

    #[test]
    fn identical_images_same_hash() {
        let a = image::DynamicImage::new_rgb8(32, 32);
        assert_eq!(dhash(&a), dhash(&a.clone()));
    }
}
