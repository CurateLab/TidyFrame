//! Camera RAW files (NEF, DNG, ARW, CR2, …): TidyFrame never develops the raw data; it uses the
//! JPEG preview the camera embedded in the file. A Nikon Z 6II NEF holds a 160 px thumbnail, a
//! 640×424 preview and a full-size JPEG (6048×4024). They are found through the TIFF structure
//! (IFD0, its SubIFDs, the EXIF IFD and the next-IFD chain); only if that finds nothing, the start
//! of the file is searched for JPEG markers and each hit is followed marker by marker to its end.
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// RAW extensions whose embedded preview is used.
pub const RAW_EXTS: [&str; 12] = ["nef", "nrw", "dng", "arw", "sr2", "cr2", "pef", "srw", "orf", "rw2", "raf", "cr3"];

pub fn is_raw(p: &Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .map(|e| RAW_EXTS.contains(&e.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

/// An embedded JPEG: byte range in the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Embedded {
    pub offset: u64,
    pub len: u64,
}

const MAX_IFDS: usize = 64;
const MAX_ENTRIES: usize = 2000;
/// How much of the file start the marker search reads at most (the previews sit near the start).
const SCAN_LIMIT: u64 = 32 << 20;

struct Tiff<'a, R: Read + Seek> {
    r: &'a mut R,
    le: bool,
    size: u64,
}

impl<R: Read + Seek> Tiff<'_, R> {
    fn bytes(&mut self, at: u64, n: usize) -> Option<Vec<u8>> {
        if at.checked_add(n as u64)? > self.size {
            return None;
        }
        self.r.seek(SeekFrom::Start(at)).ok()?;
        let mut b = vec![0u8; n];
        self.r.read_exact(&mut b).ok()?;
        Some(b)
    }
    fn u16(&self, b: &[u8]) -> u16 {
        if self.le { u16::from_le_bytes([b[0], b[1]]) } else { u16::from_be_bytes([b[0], b[1]]) }
    }
    fn u32(&self, b: &[u8]) -> u32 {
        if self.le { u32::from_le_bytes([b[0], b[1], b[2], b[3]]) } else { u32::from_be_bytes([b[0], b[1], b[2], b[3]]) }
    }
    /// Values of an entry as u32 list (SHORT, LONG, IFD types only).
    fn values(&mut self, e: &[u8]) -> Vec<u32> {
        let (typ, count) = (self.u16(&e[2..4]), self.u32(&e[4..8]) as usize);
        let width = match typ {
            3 => 2,
            4 | 13 => 4,
            _ => return Vec::new(),
        };
        let count = count.min(256);
        let data = if width * count <= 4 {
            e[8..12].to_vec()
        } else {
            match self.bytes(self.u32(&e[8..12]) as u64, width * count) {
                Some(b) => b,
                None => return Vec::new(),
            }
        };
        (0..count).map(|k| if width == 2 { self.u16(&data[k * 2..]) as u32 } else { self.u32(&data[k * 4..]) }).collect()
    }
}

/// Embedded JPEGs found through the TIFF structure (empty if the file is not TIFF-like).
fn tiff_previews<R: Read + Seek>(r: &mut R, size: u64) -> Vec<Embedded> {
    let mut head = [0u8; 8];
    if r.seek(SeekFrom::Start(0)).is_err() || r.read_exact(&mut head).is_err() {
        return Vec::new();
    }
    let le = match &head[0..2] {
        b"II" => true,
        b"MM" => false,
        _ => return Vec::new(),
    };
    let mut t = Tiff { r, le, size };
    // 42 = TIFF (NEF, DNG, ARW, CR2, …), 0x55 = RW2, 0x4F52/0x5352 = ORF.
    if !matches!(t.u16(&head[2..4]), 42 | 0x55 | 0x4F52 | 0x5352) {
        return Vec::new();
    }
    let mut todo = vec![t.u32(&head[4..8]) as u64];
    let mut seen = Vec::new();
    let mut out = Vec::new();
    while let Some(ifd) = todo.pop() {
        if ifd < 8 || ifd >= size || seen.contains(&ifd) || seen.len() >= MAX_IFDS {
            continue;
        }
        seen.push(ifd);
        let Some(nb) = t.bytes(ifd, 2) else { continue };
        let n = (t.u16(&nb) as usize).min(MAX_ENTRIES);
        let Some(entries) = t.bytes(ifd + 2, n * 12 + 4) else { continue };
        let (mut jpeg_off, mut jpeg_len, mut strip_off, mut strip_len, mut compression) = (None, None, None, None, 0);
        for k in 0..n {
            let e = &entries[k * 12..k * 12 + 12];
            match t.u16(&e[0..2]) {
                0x0103 => compression = t.values(e).first().copied().unwrap_or(0),
                0x0111 => strip_off = t.values(e).first().copied(),
                0x0117 => strip_len = t.values(e).first().copied(),
                0x0201 => jpeg_off = t.values(e).first().copied(),
                0x0202 => jpeg_len = t.values(e).first().copied(),
                0x014A | 0x8769 => todo.extend(t.values(e).into_iter().map(|v| v as u64)),
                _ => {}
            }
        }
        let next = t.u32(&entries[n * 12..]) as u64;
        if next != 0 {
            todo.push(next);
        }
        for (o, l) in [(jpeg_off, jpeg_len), if matches!(compression, 6 | 7) { (strip_off, strip_len) } else { (None, None) }] {
            if let (Some(o), Some(l)) = (o, l) {
                let (o, l) = (o as u64, l as u64);
                if l > 2 && o + l <= size && t.bytes(o, 2).as_deref() == Some(&[0xFF, 0xD8]) && !out.iter().any(|x: &Embedded| x.offset == o) {
                    out.push(Embedded { offset: o, len: l });
                }
            }
        }
    }
    out
}

/// End (exclusive) of the JPEG starting at `start` (`FF D8`), following the markers up to the
/// start of scan and then the entropy-coded data to `FF D9`. `None` if it is not a whole JPEG.
pub fn jpeg_end(b: &[u8], start: usize) -> Option<usize> {
    if b.get(start..start + 2)? != [0xFF, 0xD8] {
        return None;
    }
    let mut i = start + 2;
    loop {
        // Markers may be padded with extra FF bytes.
        while *b.get(i)? == 0xFF && *b.get(i + 1)? == 0xFF {
            i += 1;
        }
        if *b.get(i)? != 0xFF {
            return None;
        }
        let m = *b.get(i + 1)?;
        match m {
            0xD9 => return Some(i + 2),
            0x01 | 0xD0..=0xD7 => i += 2,
            _ => {
                let len = u16::from_be_bytes([*b.get(i + 2)?, *b.get(i + 3)?]) as usize;
                if len < 2 {
                    return None;
                }
                i += 2 + len;
                if m == 0xDA {
                    // Entropy-coded data: FF 00 is a stuffed byte, FF D0..D7 restart markers.
                    loop {
                        if *b.get(i)? == 0xFF {
                            match *b.get(i + 1)? {
                                0x00 | 0xD0..=0xD7 | 0xFF => i += if b[i + 1] == 0xFF { 1 } else { 2 },
                                _ => break,
                            }
                        } else {
                            i += 1;
                        }
                    }
                }
            }
        }
    }
}

/// Fallback: whole JPEGs in the first `SCAN_LIMIT` bytes (RAF, CR3 and unknown layouts).
fn scanned_previews<R: Read + Seek>(r: &mut R, size: u64) -> Vec<Embedded> {
    let n = size.min(SCAN_LIMIT) as usize;
    let mut b = vec![0u8; n];
    if r.seek(SeekFrom::Start(0)).is_err() || r.read_exact(&mut b).is_err() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut i = 0;
    while i + 3 < n {
        if b[i] == 0xFF && b[i + 1] == 0xD8 && b[i + 2] == 0xFF {
            if let Some(end) = jpeg_end(&b, i) {
                out.push(Embedded { offset: i as u64, len: (end - i) as u64 });
                i = end;
                continue;
            }
        }
        i += 1;
    }
    out
}

/// All embedded JPEG previews, largest first.
pub fn previews(path: &Path) -> Vec<Embedded> {
    let Ok(mut f) = File::open(path) else { return Vec::new() };
    let size = f.metadata().map(|m| m.len()).unwrap_or(0);
    let mut v = tiff_previews(&mut f, size);
    if v.is_empty() {
        v = scanned_previews(&mut f, size);
    }
    v.sort_by_key(|b| std::cmp::Reverse(b.len));
    v
}

/// Bytes of the largest embedded preview that decodes; `None` if there is none.
pub fn largest_preview(path: &Path) -> Option<image::DynamicImage> {
    let mut f = File::open(path).ok()?;
    for e in previews(path).into_iter().take(4) {
        let mut b = vec![0u8; e.len as usize];
        if f.seek(SeekFrom::Start(e.offset)).is_err() || f.read_exact(&mut b).is_err() {
            continue;
        }
        if let Ok(img) = image::load_from_memory_with_format(&b, image::ImageFormat::Jpeg) {
            if img.width() >= 64 && img.height() >= 64 {
                return Some(img);
            }
        }
    }
    None
}

/// EXIF orientation (1..8) of a TIFF-based RAW (tag 0x0112 in IFD0).
pub fn orientation(path: &Path) -> Option<u16> {
    let mut f = File::open(path).ok()?;
    let mut head = vec![0u8; 65536];
    let n = f.read(&mut head).ok()?;
    head.truncate(n);
    let le = match head.get(0..2)? {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let r16 = |o: usize| -> Option<u16> {
        let s = head.get(o..o + 2)?;
        Some(if le { u16::from_le_bytes([s[0], s[1]]) } else { u16::from_be_bytes([s[0], s[1]]) })
    };
    let r32 = |o: usize| -> Option<u32> {
        let s = head.get(o..o + 4)?;
        Some(if le { u32::from_le_bytes([s[0], s[1], s[2], s[3]]) } else { u32::from_be_bytes([s[0], s[1], s[2], s[3]]) })
    };
    let ifd = r32(4)? as usize;
    for k in 0..r16(ifd)? as usize {
        let e = ifd + 2 + k * 12;
        if r16(e)? == 0x0112 {
            return r16(e + 8);
        }
    }
    None
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A small real JPEG (solid grey), for building synthetic RAW files.
    pub fn jpeg(w: u32, h: u32) -> Vec<u8> {
        let img = image::RgbImage::from_fn(w, h, |x, y| image::Rgb([(x * 7) as u8, (y * 5) as u8, 90]));
        let mut out = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(img).write_to(&mut out, image::ImageFormat::Jpeg).unwrap();
        out.into_inner()
    }

    /// Minimal little-endian TIFF like a NEF: IFD0 (orientation 6, SubIFDs) → SubIFD with a JPEG.
    pub fn fake_nef(preview: &[u8], small: &[u8]) -> Vec<u8> {
        let mut b = Vec::new();
        b.extend_from_slice(b"II*\0");
        b.extend_from_slice(&8u32.to_le_bytes());
        let ifd0 = 8u32;
        let sub = ifd0 + 2 + 3 * 12 + 4;
        let data = sub + 2 + 2 * 12 + 4;
        let small_off = data + preview.len() as u32;
        let entry = |b: &mut Vec<u8>, tag: u16, typ: u16, count: u32, val: u32| {
            b.extend_from_slice(&tag.to_le_bytes());
            b.extend_from_slice(&typ.to_le_bytes());
            b.extend_from_slice(&count.to_le_bytes());
            b.extend_from_slice(&val.to_le_bytes());
        };
        b.extend_from_slice(&3u16.to_le_bytes());
        entry(&mut b, 0x0112, 3, 1, 6);
        entry(&mut b, 0x014A, 4, 1, sub);
        entry(&mut b, 0x0201, 4, 1, small_off); // small JPEG directly in IFD0
        b.extend_from_slice(&0u32.to_le_bytes());
        assert_eq!(b.len() as u32, sub);
        b.extend_from_slice(&2u16.to_le_bytes());
        entry(&mut b, 0x0201, 4, 1, data);
        entry(&mut b, 0x0202, 4, 1, preview.len() as u32);
        b.extend_from_slice(&0u32.to_le_bytes());
        b.extend_from_slice(preview);
        b.extend_from_slice(small);
        b.extend_from_slice(&[0u8; 64]); // "raw data"
        b
    }

    #[test]
    fn finds_preview_in_sub_ifd() {
        let big = jpeg(320, 200);
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("x.NEF");
        // The small one has no length tag, so only the SubIFD preview is taken.
        std::fs::write(&p, fake_nef(&big, &jpeg(16, 16))).unwrap();
        assert!(is_raw(&p));
        let v = previews(&p);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].len, big.len() as u64);
        let img = largest_preview(&p).unwrap();
        assert_eq!((img.width(), img.height()), (320, 200));
        assert_eq!(orientation(&p), Some(6));
    }

    #[test]
    fn marker_walk_finds_whole_jpegs() {
        let a = jpeg(80, 80);
        let mut b = b"FUJIFILMCCD-RAW junk".to_vec();
        let at = b.len();
        b.extend_from_slice(&a);
        b.extend_from_slice(&[0xFF, 0xD8, 0xFF, 0x00, 0x01]); // a broken start is skipped
        assert_eq!(jpeg_end(&b, at), Some(at + a.len()));
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("x.RAF");
        std::fs::write(&p, &b).unwrap();
        let v = previews(&p);
        assert_eq!(v, vec![Embedded { offset: at as u64, len: a.len() as u64 }]);
        assert!(largest_preview(&p).is_some());
    }

    #[test]
    fn not_a_raw() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("x.nef");
        std::fs::write(&p, b"nothing here").unwrap();
        assert!(previews(&p).is_empty() && largest_preview(&p).is_none());
    }
}
