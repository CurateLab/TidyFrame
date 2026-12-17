//! Stufe 5: Motiv erkennen (Menschen, Tiere, Fahrzeuge, Essen) mit YOLOX-S über ONNX Runtime.
//!
//! Das Modell (`yolox_s.onnx`, Apache-2.0) liegt nicht im Repo, sondern neben der EXE in `models/`
//! (Installer) oder wird mit `tools/fetch_model.ps1` geholt. Fehlt es, wird die Stufe übersprungen.
use crate::config::Bucket;
use anyhow::{anyhow, Result};
use image::imageops::FilterType;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const MODEL_FILE: &str = "yolox_s.onnx";
/// ONNX Runtime (MIT), wird erst beim Start der Stufe geladen.
pub const RUNTIME_FILE: &str = if cfg!(windows) { "onnxruntime.dll" } else { "libonnxruntime.so" };
/// Eingangsgröße des Modells (quadratisch).
const SIZE: u32 = 640;
/// Personen: niedrige Schwelle, hoher Recall (Fehlalarme sind ok, siehe S-05).
const PERSON_MIN: f32 = 0.30;
/// Andere Gruppen: Mindest-Wert und Mindest-Fläche, damit ein kleines Auto im Hintergrund kein „Fahrzeug-Foto“ macht.
const OTHER_MIN: f32 = 0.45;
const OTHER_MIN_AREA: f32 = 0.02;

/// Motiv eines Bildes; `Other` = nichts Eindeutiges erkannt (bleibt liegen).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Subject {
    People,
    Animals,
    Vehicles,
    Food,
    Other,
}

pub const SUBJECTS: [Subject; 4] = [Subject::People, Subject::Animals, Subject::Vehicles, Subject::Food];

impl Subject {
    pub fn bucket(self) -> Option<Bucket> {
        match self {
            Subject::People => Some(Bucket::People),
            Subject::Animals => Some(Bucket::Animals),
            Subject::Vehicles => Some(Bucket::Vehicles),
            Subject::Food => Some(Bucket::Food),
            Subject::Other => None,
        }
    }
}

/// COCO-80-Klassenindex → Motiv-Gruppe.
pub fn coco_group(id: usize) -> Subject {
    match id {
        0 => Subject::People,
        1..=8 => Subject::Vehicles,   // bicycle, car, motorcycle, airplane, bus, train, truck, boat
        14..=23 => Subject::Animals,  // bird, cat, dog, horse, sheep, cow, elephant, bear, zebra, giraffe
        46..=55 => Subject::Food,     // banana, apple, sandwich, orange, broccoli, carrot, hot dog, pizza, donut, cake
        _ => Subject::Other,
    }
}

/// Ein Treffer: COCO-Klasse, Wert (0..1), Flächenanteil am Bild (0..1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Det {
    pub class: usize,
    pub score: f32,
    pub area: f32,
}

/// Entscheidet das Motiv eines Bildes aus seinen Treffern.
/// Eine Person reicht (hoher Recall); sonst gewinnt die Gruppe mit dem höchsten Wert, wenn sie groß genug im Bild ist.
pub fn decide(dets: &[Det]) -> Subject {
    if dets.iter().any(|d| coco_group(d.class) == Subject::People && d.score >= PERSON_MIN) {
        return Subject::People;
    }
    dets.iter()
        .filter(|d| d.score >= OTHER_MIN && d.area >= OTHER_MIN_AREA)
        .map(|d| (coco_group(d.class), d.score))
        .filter(|(g, _)| *g != Subject::Other && *g != Subject::People)
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(g, _)| g)
        .unwrap_or(Subject::Other)
}

/// Sucht eine Datei in `models/` neben der EXE, dann in `models/` im Projekt (Entwicklung).
fn find_in_models(name: &str) -> Option<PathBuf> {
    let exe_dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    [exe_dir.join("models"), PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("models")]
        .into_iter()
        .map(|d| d.join(name))
        .find(|p| p.is_file())
}

/// Modell: `TIDYFRAME_MODEL`, sonst `models/yolox_s.onnx`.
pub fn find_model() -> Option<PathBuf> {
    match std::env::var_os("TIDYFRAME_MODEL").map(PathBuf::from) {
        Some(p) => p.is_file().then_some(p),
        None => find_in_models(MODEL_FILE),
    }
}

/// ONNX Runtime: `ORT_DYLIB_PATH`, sonst `models/onnxruntime.dll`.
pub fn find_runtime() -> Option<PathBuf> {
    match std::env::var_os("ORT_DYLIB_PATH").map(PathBuf::from) {
        Some(p) => p.is_file().then_some(p),
        None => find_in_models(RUNTIME_FILE),
    }
}

/// Wo Modell und Runtime hingehören (für die Meldung, wenn sie fehlen).
pub fn models_hint() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|d| d.join("models")))
        .unwrap_or_else(|| PathBuf::from("models"))
}

/// Letterbox auf 640×640 (grau 114), BGR, CHW, Werte 0..255 – so erwartet es das offizielle YOLOX-ONNX.
/// Gibt die Eingabe und den Skalierungsfaktor zurück.
pub fn preprocess(img: &image::DynamicImage) -> (Vec<f32>, f32) {
    let (w, h) = (img.width().max(1), img.height().max(1));
    let r = (SIZE as f32 / w as f32).min(SIZE as f32 / h as f32);
    let (nw, nh) = (((w as f32 * r).round() as u32).clamp(1, SIZE), ((h as f32 * r).round() as u32).clamp(1, SIZE));
    let small = img.resize_exact(nw, nh, FilterType::Triangle).to_rgb8();
    let plane = (SIZE * SIZE) as usize;
    let mut out = vec![114.0f32; 3 * plane];
    for (x, y, p) in small.enumerate_pixels() {
        let i = (y * SIZE + x) as usize;
        out[i] = p[2] as f32; // B
        out[plane + i] = p[1] as f32; // G
        out[2 * plane + i] = p[0] as f32; // R
    }
    (out, r)
}

/// Wertet die Rohausgabe [N, 85] aus (Gitter-Dekodierung für Strides 8/16/32).
pub fn postprocess(raw: &[f32], ratio: f32, img_w: u32, img_h: u32) -> Vec<Det> {
    const NC: usize = 85;
    let img_area = (img_w.max(1) as f32) * (img_h.max(1) as f32);
    let mut dets = Vec::new();
    let mut row = 0usize;
    for stride in [8u32, 16, 32] {
        let g = SIZE / stride;
        for _gy in 0..g {
            for _gx in 0..g {
                let Some(o) = raw.get(row * NC..(row + 1) * NC) else { return dets };
                row += 1;
                let obj = o[4];
                if obj < 0.1 {
                    continue;
                }
                let (cls, cs) = o[5..].iter().enumerate().fold((0, 0.0f32), |a, (i, &s)| if s > a.1 { (i, s) } else { a });
                let score = obj * cs;
                if score < 0.1 {
                    continue;
                }
                let s = stride as f32;
                let (bw, bh) = (o[2].exp() * s / ratio, o[3].exp() * s / ratio);
                let area = ((bw.min(img_w as f32)) * (bh.min(img_h as f32)) / img_area).clamp(0.0, 1.0);
                dets.push(Det { class: cls, score, area });
            }
        }
    }
    dets
}

/// Hält eine ONNX-Runtime-Sitzung; `run` braucht `&mut`, darum eine Sitzung pro Arbeiter.
pub struct Detector {
    session: ort::session::Session,
    pub gpu: bool,
}

/// Einmalige ONNX-Runtime-Umgebung für alle Sitzungen; lädt die DLL beim ersten Aufruf.
fn env() -> Result<&'static ort::environment::Environment> {
    static ENV: std::sync::OnceLock<std::result::Result<ort::environment::Environment, String>> = std::sync::OnceLock::new();
    ENV.get_or_init(|| {
        let dll = find_runtime().ok_or_else(|| format!("{RUNTIME_FILE} fehlt / missing"))?;
        ort::init_from(&dll)
            .map_err(|e| format!("{}: {e}", dll.display()))?
            .with_name("tidyframe")
            .with_telemetry(false)
            .build()
            .map_err(|e| e.to_string())
    })
    .as_ref()
    .map_err(|e| anyhow!("ONNX Runtime: {e}"))
}

impl Detector {
    pub fn new(model: &Path, intra_threads: usize, use_gpu: bool) -> Result<Self> {
        let e = |x: ort::Error<ort::session::builder::SessionBuilder>| anyhow!("{x}");
        let b = ort::session::Session::builder(env()?)?
            .with_intra_threads(intra_threads.max(1))
            .map_err(e)?
            .with_optimization_level(ort::session::builder::GraphOptimizationLevel::Level3)
            .map_err(e)?;
        #[cfg(feature = "gpu")]
        let (mut b, gpu) = if use_gpu {
            (b.with_execution_providers([ort::ep::DirectML::default().build()]).map_err(e)?, true)
        } else {
            (b, false)
        };
        #[cfg(not(feature = "gpu"))]
        let (mut b, gpu) = {
            let _ = use_gpu;
            (b, false)
        };
        let session = b.commit_from_file(model).map_err(|x| anyhow!("{x}"))?;
        Ok(Detector { session, gpu })
    }

    pub fn detect(&mut self, img: &image::DynamicImage) -> Result<Vec<Det>> {
        let (input, ratio) = preprocess(img);
        let t = ort::value::Tensor::from_array(([1usize, 3, SIZE as usize, SIZE as usize], input.into_boxed_slice()))?;
        let out = self.session.run(ort::inputs![t])?;
        let (_, raw) = out[0].try_extract_tensor::<f32>()?;
        Ok(postprocess(raw, ratio, img.width(), img.height()))
    }
}

/// Bild laden (verkleinert ist genug) und Motiv bestimmen.
pub fn classify_file(det: &mut Detector, path: &Path) -> Option<Subject> {
    let bytes = std::fs::read(path).ok()?;
    let img = image::load_from_memory(&bytes).ok()?;
    det.detect(&img).ok().map(|d| decide(&d))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(class: usize, score: f32, area: f32) -> Det {
        Det { class, score, area }
    }

    #[test]
    fn groups_from_coco() {
        assert_eq!(coco_group(0), Subject::People);
        assert_eq!(coco_group(2), Subject::Vehicles);
        assert_eq!(coco_group(8), Subject::Vehicles);
        assert_eq!(coco_group(16), Subject::Animals);
        assert_eq!(coco_group(53), Subject::Food);
        assert_eq!(coco_group(62), Subject::Other); // tv
        assert_eq!(coco_group(9), Subject::Other); // traffic light
    }

    #[test]
    fn person_wins_even_when_small_or_unsure() {
        assert_eq!(decide(&[d(16, 0.95, 0.5), d(0, 0.31, 0.001)]), Subject::People);
        assert_eq!(decide(&[d(0, 0.2, 0.5)]), Subject::Other);
    }

    #[test]
    fn best_group_with_enough_area() {
        assert_eq!(decide(&[d(2, 0.9, 0.01), d(15, 0.6, 0.2)]), Subject::Animals); // Auto zu klein
        assert_eq!(decide(&[d(2, 0.9, 0.3), d(15, 0.6, 0.2)]), Subject::Vehicles);
        assert_eq!(decide(&[d(53, 0.5, 0.1)]), Subject::Food);
        assert_eq!(decide(&[d(62, 0.99, 0.5)]), Subject::Other);
        assert_eq!(decide(&[]), Subject::Other);
    }

    #[test]
    fn letterbox_and_decode() {
        let img = image::DynamicImage::new_rgb8(1280, 640);
        let (inp, r) = preprocess(&img);
        assert_eq!(inp.len(), 3 * 640 * 640);
        assert!((r - 0.5).abs() < 1e-6);
        assert_eq!(inp[0], 0.0); // Bildinhalt oben links
        assert_eq!(inp[639 * 640], 114.0); // unten: Rand
        // Ein Treffer in der ersten Zelle: Hund, Box exp(ln 40)·8 = 320 px im Modell = 640 px im Bild
        let mut raw = vec![0.0f32; 8400 * 85];
        raw[2] = (40.0f32).ln();
        raw[3] = (40.0f32).ln();
        raw[4] = 0.9;
        raw[5 + 16] = 0.8;
        let dets = postprocess(&raw, r, 1280, 640);
        assert_eq!(dets.len(), 1);
        assert_eq!(dets[0].class, 16);
        assert!((dets[0].score - 0.72).abs() < 1e-5);
        assert!((dets[0].area - 0.5).abs() < 1e-3);
    }
}
