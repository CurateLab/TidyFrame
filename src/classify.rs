//! Stage 5: a content fingerprint (CLIP image embedding) per image, via ONNX Runtime.
//! The groups themselves are found in `groups.rs`; nothing here knows any categories.
//!
//! The model (`clip_vision.onnx`, CLIP ViT-B/32 vision encoder, MIT) is not in the repo; it sits
//! next to the EXE in `models/` (installer) or is fetched with `tools/fetch_model.ps1`.
//! If it is missing, the stage is skipped.
use anyhow::{anyhow, Result};
use base64::Engine;
use image::imageops::FilterType;
use std::path::{Path, PathBuf};

pub const MODEL_FILE: &str = "clip_vision.onnx";
/// ONNX Runtime (MIT), loaded only when the stage starts.
pub const RUNTIME_FILE: &str = if cfg!(windows) { "onnxruntime.dll" } else { "libonnxruntime.so" };
/// Length of an embedding.
pub const DIM: usize = 512;
/// Model input size (square).
const SIZE: u32 = 224;
const MEAN: [f32; 3] = [0.481_454_66, 0.457_827_5, 0.408_210_73];
const STD: [f32; 3] = [0.268_629_54, 0.261_302_6, 0.275_777_1];

/// Looks for a file in `models/` next to the EXE, then in `models/` in the project (development).
fn find_in_models(name: &str) -> Option<PathBuf> {
    let exe_dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    [exe_dir.join("models"), PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("models")]
        .into_iter()
        .map(|d| d.join(name))
        .find(|p| p.is_file())
}

/// Model: `TIDYFRAME_MODEL`, otherwise `models/clip_vision.onnx`.
pub fn find_model() -> Option<PathBuf> {
    match std::env::var_os("TIDYFRAME_MODEL").map(PathBuf::from) {
        Some(p) => p.is_file().then_some(p),
        None => find_in_models(MODEL_FILE),
    }
}

/// ONNX Runtime: `ORT_DYLIB_PATH`, otherwise `models/onnxruntime.dll`.
pub fn find_runtime() -> Option<PathBuf> {
    match std::env::var_os("ORT_DYLIB_PATH").map(PathBuf::from) {
        Some(p) => p.is_file().then_some(p),
        None => find_in_models(RUNTIME_FILE),
    }
}

/// Where the model and runtime belong (for the message when they are missing).
pub fn models_hint() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|d| d.join("models")))
        .unwrap_or_else(|| PathBuf::from("models"))
}

/// Model inputs for one image at the given thoroughness (1..=3):
/// 1 = centre crop; 2 = plus the whole image (padded square); 3 = whole image plus three crops
/// along the long side (start, centre, end), so subjects off-centre are seen too.
pub fn views(img: &image::DynamicImage, detail: u8) -> Vec<Vec<f32>> {
    let mut out = vec![preprocess(img)];
    if detail >= 2 {
        // Whole image on a square canvas (grey padding), nothing cut off.
        let (w, h) = (img.width().max(1), img.height().max(1));
        let side = w.max(h);
        let mut canvas = image::RgbImage::from_pixel(side, side, image::Rgb([124, 116, 104]));
        image::imageops::overlay(&mut canvas, &img.to_rgb8(), ((side - w) / 2) as i64, ((side - h) / 2) as i64);
        out.push(preprocess(&image::DynamicImage::ImageRgb8(canvas)));
    }
    if detail >= 3 {
        let (w, h) = (img.width().max(1), img.height().max(1));
        let s = w.min(h);
        for k in [0u32, 2] {
            let (x, y) = if w >= h { ((w - s) * k / 2, 0) } else { (0, (h - s) * k / 2) };
            out.push(preprocess(&img.crop_imm(x, y, s, s)));
        }
    }
    out
}

/// CLIP input: shortest side to 224 (bicubic), centre crop 224×224, RGB, CHW, normalised.
pub fn preprocess(img: &image::DynamicImage) -> Vec<f32> {
    let (w, h) = (img.width().max(1), img.height().max(1));
    let k = SIZE as f32 / w.min(h) as f32;
    let (nw, nh) = (((w as f32 * k).round() as u32).max(SIZE), ((h as f32 * k).round() as u32).max(SIZE));
    let small = img.resize_exact(nw, nh, FilterType::CatmullRom).to_rgb8();
    let (x0, y0) = ((nw - SIZE) / 2, (nh - SIZE) / 2);
    let plane = (SIZE * SIZE) as usize;
    let mut out = vec![0f32; 3 * plane];
    for y in 0..SIZE {
        for x in 0..SIZE {
            let p = small.get_pixel(x0 + x, y0 + y);
            let i = (y * SIZE + x) as usize;
            for c in 0..3 {
                out[c * plane + i] = (p[c] as f32 / 255.0 - MEAN[c]) / STD[c];
            }
        }
    }
    out
}

/// Decodes one file (EXIF orientation applied) and prepares the model inputs; `None` if unreadable.
pub fn prepare_views(path: &Path, detail: u8) -> Option<Vec<Vec<f32>>> {
    let bytes = std::fs::read(path).ok()?;
    let mut img = image::load_from_memory(&bytes).ok()?;
    img = match exif_orientation(&bytes) {
        Some(3) => img.rotate180(),
        Some(6) => img.rotate90(),
        Some(8) => img.rotate270(),
        _ => img,
    };
    // Large photos are scaled down first: the views only need 224 pixels.
    if img.width().min(img.height()) > 4 * SIZE {
        img = img.resize(img.width() / 2, img.height() / 2, FilterType::Triangle);
    }
    Some(views(&img, detail))
}

/// Decodes one file (EXIF orientation applied) and prepares the model input; `None` if unreadable.
pub fn prepare(path: &Path) -> Option<Vec<f32>> {
    let bytes = std::fs::read(path).ok()?;
    let mut img = image::load_from_memory(&bytes).ok()?;
    img = match exif_orientation(&bytes) {
        Some(3) => img.rotate180(),
        Some(6) => img.rotate90(),
        Some(8) => img.rotate270(),
        _ => img,
    };
    Some(preprocess(&img))
}

/// EXIF orientation (1..8) of a JPEG, if present. Only the cases that matter for a centre crop.
fn exif_orientation(b: &[u8]) -> Option<u16> {
    let i = b.windows(6).take(65536).position(|w| w == b"Exif\0\0")? + 6;
    let t = b.get(i..)?;
    let le = t.get(0..2)? == b"II";
    let r16 = |o: usize| -> Option<u16> {
        let s = t.get(o..o + 2)?;
        Some(if le { u16::from_le_bytes([s[0], s[1]]) } else { u16::from_be_bytes([s[0], s[1]]) })
    };
    let r32 = |o: usize| -> Option<u32> {
        let s = t.get(o..o + 4)?;
        Some(if le { u32::from_le_bytes([s[0], s[1], s[2], s[3]]) } else { u32::from_be_bytes([s[0], s[1], s[2], s[3]]) })
    };
    let ifd = r32(4)? as usize;
    for n in 0..r16(ifd)? as usize {
        let e = ifd + 2 + n * 12;
        if r16(e)? == 0x0112 {
            return r16(e + 8);
        }
    }
    None
}

/// Embedding ↔ cache text: f16 little-endian, base64 (about 1.4 KB per image).
pub fn encode(v: &[f32]) -> String {
    let bytes: Vec<u8> = v.iter().flat_map(|&x| half::f16::from_f32(x).to_le_bytes()).collect();
    base64::engine::general_purpose::STANDARD_NO_PAD.encode(bytes)
}

pub fn decode(s: &str) -> Option<Vec<f32>> {
    let b = base64::engine::general_purpose::STANDARD_NO_PAD.decode(s).ok()?;
    (b.len() == DIM * 2).then(|| b.as_chunks::<2>().0.iter().map(|c| half::f16::from_le_bytes(*c).to_f32()).collect())
}

/// One-time ONNX Runtime environment for all sessions; loads the DLL on the first call.
fn env() -> Result<&'static ort::environment::Environment> {
    static ENV: std::sync::OnceLock<std::result::Result<ort::environment::Environment, String>> = std::sync::OnceLock::new();
    ENV.get_or_init(|| {
        let dll = find_runtime().ok_or_else(|| format!("{RUNTIME_FILE} fehlt / missing"))?;
        // DirectML.dll lies next to onnxruntime.dll (models\); let Windows find it there.
        #[cfg(windows)]
        if let Some(dir) = dll.parent() {
            use std::os::windows::ffi::OsStrExt;
            let w: Vec<u16> = dir.as_os_str().encode_wide().chain([0]).collect();
            unsafe { windows_sys::Win32::System::LibraryLoader::SetDllDirectoryW(w.as_ptr()) };
        }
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

/// Holds an ONNX Runtime session; `run` needs `&mut`, hence one session per worker.
pub struct Embedder {
    session: ort::session::Session,
    pub gpu: bool,
}

impl Embedder {
    pub fn new(model: &Path, intra_threads: usize, use_gpu: bool) -> Result<Self> {
        let e = |x: ort::Error<ort::session::builder::SessionBuilder>| anyhow!("{x}");
        let b = ort::session::Session::builder(env()?)?
            .with_intra_threads(intra_threads.max(1))
            .map_err(e)?
            .with_optimization_level(ort::session::builder::GraphOptimizationLevel::Level3)
            .map_err(e)?;
        #[cfg(feature = "gpu")]
        if use_gpu {
            // DirectML needs sequential execution and no memory pattern.
            let gpu = (|| -> Result<ort::session::Session> {
                let mut g = b
                    .clone()
                    .with_parallel_execution(false)
                    .map_err(e)?
                    .with_memory_pattern(false)
                    .map_err(e)?
                    .with_execution_providers([ort::ep::DirectML::default().build().error_on_failure()])
                    .map_err(e)?;
                g.commit_from_file(model).map_err(|x| anyhow!("{x}"))
            })();
            match gpu {
                Ok(session) => return Ok(Embedder { session, gpu: true }),
                Err(err) => crate::log::warn(crate::tr!("GPU (DirectML) nicht nutzbar, rechne auf der CPU: {}", "GPU (DirectML) not usable, using the CPU: {}", err)),
            }
        }
        let _ = use_gpu;
        let mut b = b;
        let session = b.commit_from_file(model).map_err(|x| anyhow!("{x}"))?;
        Ok(Embedder { session, gpu: false })
    }

    /// L2-normalised embedding of an input made by [`prepare`].
    pub fn embed(&mut self, input: Vec<f32>) -> Result<Vec<f32>> {
        let t = ort::value::Tensor::from_array(([1usize, 3, SIZE as usize, SIZE as usize], input.into_boxed_slice()))?;
        let out = self.session.run(ort::inputs![t])?;
        let (_, raw) = out[0].try_extract_tensor::<f32>()?;
        let mut v: Vec<f32> = raw.iter().take(DIM).copied().collect();
        let n = v.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-6);
        v.iter_mut().for_each(|x| *x /= n);
        Ok(v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preprocess_crops_and_normalises() {
        let img = image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(400, 300, image::Rgb([255, 255, 255])));
        let v = preprocess(&img);
        assert_eq!(v.len(), 3 * 224 * 224);
        assert!((v[0] - (1.0 - MEAN[0]) / STD[0]).abs() < 1e-4);
    }

    #[test]
    fn embedding_survives_the_cache() {
        let v: Vec<f32> = (0..DIM).map(|i| (i as f32 / DIM as f32) - 0.5).collect();
        let back = decode(&encode(&v)).unwrap();
        assert!(v.iter().zip(&back).all(|(a, b)| (a - b).abs() < 1e-3));
        assert!(decode("abc").is_none());
    }

    /// Runs the real model when it is present (models/ in the project).
    #[test]
    fn real_model_if_present() {
        let (Some(m), Some(_)) = (find_model(), find_runtime()) else { return };
        let mut e = Embedder::new(&m, 2, false).unwrap();
        let img = image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(300, 300, image::Rgb([200, 30, 30])));
        let v = e.embed(preprocess(&img)).unwrap();
        assert_eq!(v.len(), DIM);
        assert!((v.iter().map(|x| x * x).sum::<f32>() - 1.0).abs() < 1e-3);
    }
}
