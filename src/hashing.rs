//! Staged checksums: cheap first (size, partial hash), expensive only when needed (full hash, image).
use crate::config::STATE_DIR;
use crate::scan::FileEntry;
use image::imageops::FilterType;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

const PART: u64 = 64 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
pub struct Analysis {
    pub size: u64,
    pub mtime: u64,
    /// Stage 1: size + start + end (cheap).
    #[serde(default)]
    pub partial: Option<String>,
    /// Stage 2: full hash, only for matches from stage 1.
    #[serde(default)]
    pub blake3: Option<String>,
    /// Stage 3: coarse image hash (64 bits).
    #[serde(default)]
    pub dhash: Option<u64>,
    /// Stage 4: fine image hash (256 bits), only for unclear pairs.
    #[serde(default)]
    pub fine: Option<[u64; 4]>,
    #[serde(default)]
    pub broken: bool,
    /// Stage 5: content fingerprint (CLIP embedding, f16 base64), only when sorting by subject.
    #[serde(default)]
    pub embed: Option<String>,
    /// Thoroughness the embedding was made with (0 = old cache, same as 1).
    #[serde(default)]
    pub embed_detail: u8,
}

impl Analysis {
    pub fn new(f: &FileEntry) -> Self {
        Analysis { size: f.size, mtime: f.mtime, ..Default::default() }
    }
}

pub fn is_heif(path: &Path) -> bool {
    matches!(
        path.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).as_deref(),
        Some("heic") | Some("heif")
    )
}

/// Stage 1: reads only the start and end of the file.
pub fn partial_hash(path: &Path, size: u64) -> Option<String> {
    let mut f = std::fs::File::open(path).ok()?;
    let mut h = blake3::Hasher::new();
    h.update(&size.to_le_bytes());
    let mut buf = vec![0u8; PART.min(size) as usize];
    f.read_exact(&mut buf).ok()?;
    h.update(&buf);
    if size > PART {
        let tail = PART.min(size - PART);
        f.seek(SeekFrom::Start(size - tail)).ok()?;
        let mut t = vec![0u8; tail as usize];
        f.read_exact(&mut t).ok()?;
        h.update(&t);
    }
    Some(h.finalize().to_hex().to_string())
}

/// Stage 2: entire content, streamed.
pub fn full_hash(path: &Path) -> Option<String> {
    let f = std::fs::File::open(path).ok()?;
    let mut h = blake3::Hasher::new();
    h.update_reader(f).ok()?;
    Some(h.finalize().to_hex().to_string())
}

/// dHash: 9x8 grayscale, compares neighbouring pixels in each row.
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

/// Fine dHash: 17x16 grayscale, 256 bits.
pub fn fine_hash(img: &image::DynamicImage) -> [u64; 4] {
    let g = img.resize_exact(17, 16, FilterType::Lanczos3).to_luma8();
    let mut out = [0u64; 4];
    let mut i = 0;
    for y in 0..16 {
        for x in 0..16 {
            if g.get_pixel(x, y)[0] > g.get_pixel(x + 1, y)[0] {
                out[i / 64] |= 1 << (i % 64);
            }
            i += 1;
        }
    }
    out
}

pub fn hamming(a: u64, b: u64) -> u32 {
    (a ^ b).count_ones()
}

pub fn hamming_fine(a: &[u64; 4], b: &[u64; 4]) -> u32 {
    a.iter().zip(b).map(|(x, y)| hamming(*x, *y)).sum()
}

pub enum Decoded {
    /// Coarse hash (None for HEIC until decoding arrives in v0.2).
    Ok(Option<u64>),
    Broken,
}

/// Stage 3: read the image, decode it, compute the coarse hash.
pub fn decode_coarse(path: &Path) -> Decoded {
    let Ok(bytes) = std::fs::read(path) else { return Decoded::Broken };
    if bytes.is_empty() {
        return Decoded::Broken;
    }
    if is_heif(path) {
        return if bytes.len() > 12 && &bytes[4..8] == b"ftyp" { Decoded::Ok(None) } else { Decoded::Broken };
    }
    match image::load_from_memory(&bytes) {
        Ok(img) => Decoded::Ok(Some(dhash(&img))),
        Err(_) => Decoded::Broken,
    }
}

/// Stage 4: fine hash for unclear pairs.
pub fn decode_fine(path: &Path) -> Option<[u64; 4]> {
    let bytes = std::fs::read(path).ok()?;
    image::load_from_memory(&bytes).ok().map(|i| fine_hash(&i))
}

#[derive(Default, Serialize, Deserialize)]
pub struct Cache(pub HashMap<String, Analysis>);

impl Cache {
    fn file(root: &Path) -> std::path::PathBuf {
        root.join(STATE_DIR).join("cache2.json")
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
        assert_eq!(fine_hash(&a), fine_hash(&a.clone()));
    }

    #[test]
    fn partial_hash_differs_by_content() {
        let d = tempfile::tempdir().unwrap();
        let (a, b) = (d.path().join("a"), d.path().join("b"));
        std::fs::write(&a, vec![1u8; 200_000]).unwrap();
        std::fs::write(&b, vec![2u8; 200_000]).unwrap();
        assert_ne!(partial_hash(&a, 200_000), partial_hash(&b, 200_000));
        assert_eq!(partial_hash(&a, 200_000), partial_hash(&a, 200_000));
        assert_eq!(full_hash(&a), full_hash(&a));
    }
}
