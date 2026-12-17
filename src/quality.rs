//! Culling: technically unusable photos (blurred, shaken, badly exposed, misfires).
//!
//! Only measurements, no AI: the image (for RAW files the camera's embedded preview) is scaled to
//! `SIZE` pixels on the long side and cut into square tiles. For every tile with structure the
//! sharpness is measured; the photo counts as sharp when its **sharpest region** is sharp, so a
//! subject in focus in front of a deliberately blurred background is kept. Measurements are cached
//! (`Analysis::quality`); the thresholds are applied afterwards and can change without measuring again.
use image::{DynamicImage, GrayImage};
use serde::{Deserialize, Serialize};

/// Version of the measurement; a different one in the cache is measured again.
pub const VERSION: u8 = 2;
/// Long side of the image the measurements are made on.
pub const SIZE: u32 = 1536;
/// Tile edge in pixels (at `SIZE`).
const TILE: u32 = 64;
/// Minimal gradient (RMS, grey levels) for a tile to count as structure rather than sky or noise.
const STRUCT: f32 = 3.0;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Default)]
pub struct Quality {
    #[serde(default)]
    pub v: u8,
    /// Sharpness of the sharpest region: mean over the best tiles of the Laplacian RMS (grey levels).
    pub sharp: f32,
    /// Median sharpness over all tiles with structure (whole image).
    pub sharp_all: f32,
    /// Directional balance in the sharpest region: softest / steepest edges over four directions
    /// (1 = equally sharp in all directions; small = smeared in one direction).
    pub motion: f32,
    /// Direction with the softest edges (degrees: 0, 45, 90, 135) = direction of the smear.
    pub motion_dir: u16,
    /// Edge steepness in the sharpest region (second / first derivative, ≈ 1 / edge width).
    #[serde(default)]
    pub edge: f32,
    /// Share of tiles with structure.
    pub content: f32,
    /// Mean, standard deviation and 1st / 99th percentile of the brightness (0..255).
    pub mean: f32,
    pub std: f32,
    pub p01: f32,
    pub p99: f32,
    /// Share of nearly black (< 10) and blown out (≥ 250) pixels.
    pub black: f32,
    pub clipped: f32,
    /// Distinct colours (5 bits per channel) on a 256 px copy, and the share of the most common
    /// one: charts, screenshots and documents have few colours and large single-colour areas.
    #[serde(default)]
    pub colors: u32,
    #[serde(default)]
    pub top_color: f32,
}

/// A graphic (chart, screenshot, document, drawing) rather than a photo: its white areas do not
/// count as overexposed.
pub fn is_graphic(q: &Quality) -> bool {
    // Measured: charts and screenshots 59–73 colours with 66–82 % in one colour, receipts
    // 141–173 / 63 %; photos (436 NEF/JPG) at least 208 colours, and those with one dominant
    // colour (> 40 %) at least 436.
    q.v >= 2 && q.colors < GRAPHIC_COLORS && q.top_color > 0.4
}

/// Below this many distinct colours (and with one colour covering > 40 %) an image is a graphic.
pub const GRAPHIC_COLORS: u32 = 300;

/// Why a photo is unusable. The folder below `_unusable` / `_unbrauchbar` is named after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Reason {
    /// Nearly a single colour, nearly black or no structure: lens cap, bag, ground.
    Misfire,
    Underexposed,
    Overexposed,
    /// Smeared in one direction (camera shake or a moving subject).
    Shaken,
    /// Nowhere sharp.
    Blurred,
    /// Marked by the user in the review.
    Manual,
}

impl Reason {
    pub fn folder(self, lang: crate::config::Lang) -> &'static str {
        use crate::config::Lang::*;
        match (self, lang) {
            (Reason::Misfire, De) => "fehlausloesung",
            (Reason::Misfire, En) => "misfire",
            (Reason::Underexposed, De) => "zu_dunkel",
            (Reason::Underexposed, En) => "too_dark",
            (Reason::Overexposed, De) => "zu_hell",
            (Reason::Overexposed, En) => "too_bright",
            (Reason::Shaken, De) => "verwackelt",
            (Reason::Shaken, En) => "shaken",
            (Reason::Blurred, De) => "unscharf",
            (Reason::Blurred, En) => "blurred",
            (Reason::Manual, De) => "manuell",
            (Reason::Manual, En) => "by_hand",
        }
    }
    pub fn label(self) -> String {
        match self {
            Reason::Misfire => crate::tr!("Fehlauslösung", "misfire"),
            Reason::Underexposed => crate::tr!("stark unterbelichtet", "badly underexposed"),
            Reason::Overexposed => crate::tr!("stark überbelichtet", "badly overexposed"),
            Reason::Shaken => crate::tr!("verwackelt", "shaken"),
            Reason::Blurred => crate::tr!("unscharf", "blurred"),
            Reason::Manual => crate::tr!("von Hand aussortiert", "rejected by hand"),
        }
    }
}

/// Which criteria are checked, and the thresholds. `Default` is the "normal" strictness with every
/// criterion on; `with_strictness` derives looser / stricter thresholds. Calibrated on Nikon Z 6II
/// NEF previews (holiday photos, 436 images): see docs/ARCHITECTURE.md.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CullSettings {
    pub blur: bool,
    pub shake: bool,
    pub dark: bool,
    pub bright: bool,
    pub misfire: bool,
    /// Blurred when the sharpest region stays below this (Laplacian RMS, grey levels at 1536 px).
    pub min_sharp: f32,
    /// … or when its edges are this soft (steepness, ≈ 1 / edge width) and the region is below `soft_sharp`.
    pub min_edge: f32,
    pub soft_sharp: f32,
    /// A blurred photo counts as shaken (rather than out of focus) when its directional balance is below this.
    pub shake_balance: f32,
    /// Underexposed when even the brightest 1 % stays below this (0..255).
    pub dark_p99: f32,
    /// Overexposed when at least this share of pixels is blown out.
    pub bright_share: f32,
    /// Misfire when the brightness varies less than this (standard deviation).
    pub flat_std: f32,
}

impl Default for CullSettings {
    fn default() -> Self {
        CullSettings {
            blur: true,
            shake: true,
            dark: true,
            bright: true,
            misfire: true,
            min_sharp: 10.0,
            min_edge: 0.88,
            soft_sharp: 16.0,
            shake_balance: 0.68,
            dark_p99: 45.0,
            bright_share: 0.5,
            flat_std: 6.0,
        }
    }
}

impl CullSettings {
    /// 1 = loose (only obvious cases), 2 = normal, 3 = strict. Criteria stay as they are.
    pub fn with_strictness(self, level: u8) -> Self {
        let d = CullSettings::default();
        let k = match level {
            0 | 1 => 0.8,
            2 => 1.0,
            _ => 1.25,
        };
        let e = match level {
            0 | 1 => 0.95,
            2 => 1.0,
            _ => 1.08,
        };
        CullSettings {
            min_sharp: d.min_sharp * k,
            soft_sharp: d.soft_sharp * k,
            min_edge: d.min_edge * e,
            dark_p99: d.dark_p99 * k,
            bright_share: (d.bright_share / k).min(0.95),
            flat_std: d.flat_std * k,
            ..self
        }
    }
    pub fn any(&self) -> bool {
        self.blur || self.shake || self.dark || self.bright || self.misfire
    }
}

/// All measured values as one line (log, review).
pub fn values(q: &Quality) -> String {
    crate::tr!(
        "Schärfe {:.1}, Kanten {:.2}, Balance {:.2}, Helligkeit Ø {:.0} (1 %: {:.0}, 99 %: {:.0}), ausgefressen {:.1} %",
        "sharpness {:.1}, edges {:.2}, balance {:.2}, brightness mean {:.0} (1 %: {:.0}, 99 %: {:.0}), blown out {:.1} %",
        q.sharp, q.edge, q.motion, q.mean, q.p01, q.p99, q.clipped * 100.0
    )
}

/// Verdict with the measured value as text for the log, or `None` = usable.
pub fn verdict(q: &Quality, s: &CullSettings) -> Option<(Reason, String)> {
    if s.misfire && (q.std < s.flat_std || q.p99 < 12.0) {
        return Some((Reason::Misfire, crate::tr!("Helligkeit fast gleichmäßig (Streuung {:.1}, hellste 1 % {:.0})", "brightness almost uniform (spread {:.1}, brightest 1 % {:.0})", q.std, q.p99)));
    }
    if s.dark && q.p99 < s.dark_p99 {
        return Some((Reason::Underexposed, crate::tr!("selbst die hellsten 1 % nur {:.0} von 255, {:.0} % fast schwarz", "even the brightest 1 % only {:.0} of 255, {:.0} % almost black", q.p99, q.black * 100.0)));
    }
    // Charts, screenshots and documents: their white areas are intended, not blown out.
    if s.bright && q.clipped >= s.bright_share && !is_graphic(q) {
        return Some((Reason::Overexposed, crate::tr!("{:.0} % der Pixel ausgefressen (≥ 250)", "{:.0} % of the pixels blown out (≥ 250)", q.clipped * 100.0)));
    }
    if q.content < 0.02 && q.sharp < s.soft_sharp {
        // No edges anywhere: with real contrast it is a photo that is entirely out of focus,
        // otherwise a misfire (ground, bag, fog on the lens).
        let r = if q.std >= 2.0 * s.flat_std && s.blur { Some(Reason::Blurred) } else if s.misfire { Some(Reason::Misfire) } else { None };
        if let Some(r) = r {
            return Some((r, crate::tr!("kaum Struktur ({:.1} % der Fläche mit Kanten)", "hardly any structure ({:.1} % of the area has edges)", q.content * 100.0)));
        }
    }
    // Strongly smeared in one direction: also a little above the softness limits.
    let smeared = s.shake && q.motion < s.shake_balance * 0.66 && q.sharp < s.soft_sharp * 1.5;
    let soft = q.sharp < s.min_sharp || (q.edge < s.min_edge && q.sharp < s.soft_sharp) || smeared;
    if !soft {
        return None;
    }
    let what = crate::tr!("schärfste Stelle {:.1} (Grenze {:.1}), Kantensteilheit {:.2} (Grenze {:.2})", "sharpest region {:.1} (limit {:.1}), edge steepness {:.2} (limit {:.2})", q.sharp, s.min_sharp, q.edge, s.min_edge);
    let shaken = q.motion < s.shake_balance;
    if s.shake && (shaken || !s.blur) {
        // Without the "blurred" criterion only clearly directional smear counts.
        if !shaken {
            return None;
        }
        return Some((Reason::Shaken, format!("{what}, {}", crate::tr!("Richtung {}° (Balance {:.2})", "direction {}° (balance {:.2})", q.motion_dir, q.motion))));
    }
    if s.blur {
        return Some((Reason::Blurred, what));
    }
    None
}

/// Grey image with the long side at `SIZE` (smaller images keep their size).
pub fn prepare(img: &DynamicImage) -> GrayImage {
    let small = if img.width().max(img.height()) > SIZE { img.thumbnail(SIZE, SIZE) } else { img.clone() };
    small.to_luma8()
}

pub fn measure(img: &DynamicImage) -> Quality {
    let mut q = measure_gray(&prepare(img));
    let (c, top) = colours(img);
    q.colors = c;
    q.top_color = top;
    q
}

/// Distinct colours (5 bits per channel) and the share of the most common one, on a 256 px copy.
fn colours(img: &DynamicImage) -> (u32, f32) {
    let t = img.thumbnail(256, 256).to_rgb8();
    let mut bins = vec![0u32; 1 << 15];
    for p in t.pixels() {
        bins[((p[0] as usize >> 3) << 10) | ((p[1] as usize >> 3) << 5) | (p[2] as usize >> 3)] += 1;
    }
    let n = (t.width() * t.height()).max(1) as f32;
    let distinct = bins.iter().filter(|&&b| b > 0).count() as u32;
    let top = bins.iter().copied().max().unwrap_or(0) as f32 / n;
    (distinct, top)
}

/// All measurements on a grey image.
pub fn measure_gray(g: &GrayImage) -> Quality {
    let (w, h) = (g.width() as usize, g.height() as usize);
    let px = g.as_raw();
    let mut q = Quality { v: VERSION, motion: 1.0, ..Default::default() };
    if w < 8 || h < 8 {
        return q;
    }
    // Brightness
    let mut hist = [0u64; 256];
    for &p in px {
        hist[p as usize] += 1;
    }
    let n = px.len() as f64;
    let mean = hist.iter().enumerate().map(|(v, c)| v as f64 * *c as f64).sum::<f64>() / n;
    let var = hist.iter().enumerate().map(|(v, c)| (v as f64 - mean).powi(2) * *c as f64).sum::<f64>() / n;
    let pct = |f: f64| {
        let mut acc = 0u64;
        for (v, c) in hist.iter().enumerate() {
            acc += c;
            if acc as f64 >= f * n {
                return v as f32;
            }
        }
        255.0
    };
    q.mean = mean as f32;
    q.std = var.sqrt() as f32;
    q.p01 = pct(0.01);
    q.p99 = pct(0.99);
    q.black = (hist[..10].iter().sum::<u64>() as f64 / n) as f32;
    q.clipped = (hist[250..].iter().sum::<u64>() as f64 / n) as f32;

    // Tiles: Laplacian RMS (sharpness), gradient RMS (structure) and, per direction, the edge
    // steepness (second / first derivative ≈ 1 / edge width) for motion blur.
    let at = |x: usize, y: usize| px[y * w + x] as f32;
    let t = TILE as usize;
    let (tx, ty) = ((w - 2) / t, (h - 2) / t);
    struct Tile {
        lap: f32,
        g1: [f32; 4],
        g2: [f32; 4],
    }
    // Directions 0°, 45°, 90°, 135° as pixel steps (y grows downwards).
    const DIRS: [(isize, isize); 4] = [(1, 0), (1, -1), (0, 1), (1, 1)];
    let mut tiles: Vec<Tile> = Vec::new();
    let total = (tx * ty).max(1);
    for by in 0..ty {
        for bx in 0..tx {
            let (mut l2, mut gg) = (0f64, 0f64);
            let (mut g1, mut g2) = ([0f64; 4], [0f64; 4]);
            let mut cnt = 0f64;
            for y in (1 + by * t)..(1 + (by + 1) * t) {
                for x in (1 + bx * t)..(1 + (bx + 1) * t) {
                    let c = at(x, y);
                    let (e, wv, s, nn) = (at(x + 1, y), at(x - 1, y), at(x, y + 1), at(x, y - 1));
                    let lap = 4.0 * c - e - wv - s - nn;
                    l2 += (lap * lap) as f64;
                    let (dx, dy) = ((e - wv) * 0.5, (s - nn) * 0.5);
                    gg += (dx * dx + dy * dy) as f64;
                    for (k, (ux, uy)) in DIRS.iter().enumerate() {
                        let a = at((x as isize + ux) as usize, (y as isize + uy) as usize);
                        let b = at((x as isize - ux) as usize, (y as isize - uy) as usize);
                        let d1 = (a - b) * 0.5;
                        let d2 = a - 2.0 * c + b;
                        g1[k] += (d1 * d1) as f64;
                        g2[k] += (d2 * d2) as f64;
                    }
                    cnt += 1.0;
                }
            }
            if (gg / cnt).sqrt() as f32 >= STRUCT {
                tiles.push(Tile { lap: (l2 / cnt).sqrt() as f32, g1: g1.map(|v| (v / cnt) as f32), g2: g2.map(|v| (v / cnt) as f32) });
            }
        }
    }
    q.content = tiles.len() as f32 / total as f32;
    if tiles.is_empty() {
        return q;
    }
    tiles.sort_by(|a, b| b.lap.total_cmp(&a.lap));
    q.sharp_all = tiles[tiles.len() / 2].lap;
    // The sharpest region: the best 1 % of all tiles, at least 3 (a small subject is enough).
    let k = (total / 100).max(3).min(tiles.len());
    q.sharp = tiles[..k].iter().map(|t| t.lap).sum::<f32>() / k as f32;
    // Motion blur: in the sharpest region (best 5 %, at least 6 tiles) the edges are much softer
    // along one direction than across it. Stripes or a horizon only lack edges in one direction;
    // directions with little gradient are left out, so they do not count as smeared.
    let k = (total / 20).max(6).min(tiles.len());
    let (mut g1, mut g2) = ([0f32; 4], [0f32; 4]);
    for tl in &tiles[..k] {
        for j in 0..4 {
            g1[j] += tl.g1[j];
            g2[j] += tl.g2[j];
        }
    }
    let gmax = g1.iter().copied().fold(0f32, f32::max).max(1e-6);
    // Steepness per direction; diagonal steps are √2 long, which makes their ratio √2 larger.
    let steep: Vec<(usize, f32)> = (0..4)
        .filter(|&j| g1[j] >= 0.2 * gmax)
        .map(|j| (j, (g2[j] / g1[j].max(1e-6)).sqrt() / if j % 2 == 1 { std::f32::consts::SQRT_2 } else { 1.0 }))
        .collect();
    let (jmin, smin) = steep.iter().copied().min_by(|a, b| a.1.total_cmp(&b.1)).unwrap_or((0, 1.0));
    let smax = steep.iter().map(|s| s.1).fold(0f32, f32::max).max(1e-6);
    q.motion = smin / smax;
    q.motion_dir = [0u16, 45, 90, 135][jmin];
    q.edge = (g2.iter().sum::<f32>() / g1.iter().sum::<f32>().max(1e-6)).sqrt();
    q
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Luma;

    /// A test picture like a sharp photo: overlapping discs of different size and grey (edges in
    /// every direction), 768×512.
    fn texture() -> GrayImage {
        let mut seed = 12345u32;
        let mut rnd = |m: u32| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            (seed >> 8) % m
        };
        let discs: Vec<(i32, i32, i32, u8)> = (0..400).map(|_| (rnd(768) as i32, rnd(512) as i32, 4 + rnd(30) as i32, (20 + rnd(210)) as u8)).collect();
        GrayImage::from_fn(768, 512, |x, y| {
            let (x, y) = (x as i32, y as i32);
            let v = discs.iter().rev().find(|d| (x - d.0).pow(2) + (y - d.1).pow(2) <= d.2 * d.2).map(|d| d.3).unwrap_or(128);
            Luma([v])
        })
    }

    fn box_blur(g: &GrayImage, rx: i32, ry: i32) -> GrayImage {
        let (w, h) = (g.width() as i32, g.height() as i32);
        GrayImage::from_fn(g.width(), g.height(), |x, y| {
            let (mut s, mut n) = (0u32, 0u32);
            for dy in -ry..=ry {
                for dx in -rx..=rx {
                    let (xx, yy) = ((x as i32 + dx).clamp(0, w - 1), (y as i32 + dy).clamp(0, h - 1));
                    s += g.get_pixel(xx as u32, yy as u32)[0] as u32;
                    n += 1;
                }
            }
            Luma([(s / n) as u8])
        })
    }

    #[test]
    fn sharp_texture_is_usable() {
        let q = measure_gray(&texture());
        assert!(q.sharp > 16.0, "{q:?}");
        assert!(q.motion > 0.5, "{q:?}");
        assert_eq!(verdict(&q, &CullSettings::default()), None);
    }

    #[test]
    fn blurred_texture_is_blurred() {
        let q = measure_gray(&box_blur(&texture(), 6, 6));
        let v = verdict(&q, &CullSettings::default());
        assert_eq!(v.map(|x| x.0), Some(Reason::Blurred), "{q:?}");
    }

    #[test]
    fn horizontal_smear_is_shaken() {
        let q = measure_gray(&box_blur(&texture(), 5, 0));
        assert!(q.motion < 0.68, "{q:?}");
        assert_eq!(q.motion_dir, 0);
        assert_eq!(verdict(&q, &CullSettings::default()).map(|x| x.0), Some(Reason::Shaken), "{q:?}");
    }

    #[test]
    fn sharp_subject_on_blurred_background_is_kept() {
        // Background strongly blurred, a sharp patch (the subject) in the middle.
        let sharp = texture();
        let mut g = box_blur(&sharp, 8, 8);
        for y in 180..330 {
            for x in 300..470 {
                g.put_pixel(x, y, *sharp.get_pixel(x, y));
            }
        }
        let q = measure_gray(&g);
        assert!(q.sharp_all < q.sharp / 2.0, "{q:?}");
        assert_eq!(verdict(&q, &CullSettings::default()), None, "{q:?}");
    }

    #[test]
    fn exposure_and_misfire() {
        let s = CullSettings::default();
        let black = GrayImage::from_pixel(600, 400, Luma([3]));
        assert_eq!(verdict(&measure_gray(&black), &s).map(|x| x.0), Some(Reason::Misfire));
        let dark = GrayImage::from_fn(600, 400, |x, y| Luma([((x / 5 + y / 5) % 30) as u8]));
        assert_eq!(verdict(&measure_gray(&dark), &s).map(|x| x.0), Some(Reason::Underexposed));
        let white = GrayImage::from_fn(600, 400, |x, y| Luma([if (x / 4 + y / 4) % 5 == 0 { 120 } else { 255 }]));
        assert_eq!(verdict(&measure_gray(&white), &s).map(|x| x.0), Some(Reason::Overexposed));
        // Night shot: mostly dark but with bright lights stays.
        let mut night = texture();
        for p in night.pixels_mut() {
            p[0] /= 6;
        }
        for y in 100..140 {
            for x in 100..400 {
                night.put_pixel(x, y, Luma([if (x / 3) % 2 == 0 { 240 } else { 30 }]));
            }
        }
        assert_eq!(verdict(&measure_gray(&night), &s), None);
    }

    #[test]
    fn strictness_orders_thresholds() {
        let d = CullSettings::default();
        let (a, b, c) = (d.with_strictness(1), d.with_strictness(2), d.with_strictness(3));
        assert!(a.min_sharp < b.min_sharp && b.min_sharp < c.min_sharp);
        assert_eq!(b, d);
        let off = CullSettings { blur: false, shake: false, ..d.with_strictness(3) };
        assert!(!off.blur && off.dark && off.min_sharp == c.min_sharp);
    }

    #[test]
    fn charts_and_screenshots_are_not_judged() {
        // White background with a few coloured bars: 70 % blown out, but a graphic.
        let img = DynamicImage::ImageRgb8(image::RgbImage::from_fn(1200, 800, |x, y| {
            if (200..1000).contains(&x) && y > 500 && (x / 100) % 2 == 0 { image::Rgb([40, 110, 200]) } else if y == 400 { image::Rgb([0, 0, 0]) } else { image::Rgb([255, 255, 255]) }
        }));
        let q = measure(&img);
        assert!(q.clipped > 0.5, "{}", q.clipped);
        assert!(is_graphic(&q), "colors {} top {}", q.colors, q.top_color);
        assert_eq!(verdict(&q, &CullSettings::default()), None);
    }
}
