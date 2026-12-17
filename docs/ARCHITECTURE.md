# Architecture

One Cargo project, a library (`src/lib.rs`) plus a binary (`src/main.rs`). The library contains all the logic and knows nothing about the GUI. CLI and GUI are thin layers.

```
src/
  main.rs        Entry point: no argument → GUI, with a folder → CLI
  lib.rs
  config.rs      Options, language, folder names
  resources.rs   System monitor (CPU/RAM/GPU %) and resource budget (sliders)
  scan.rs        Find files, detect image types
  hashing.rs     BLAKE3, perceptual hash (dHash), cache
  plan.rs        Build a move plan from the analysis
  classify.rs    Subject detection (YOLOX-S via ONNX Runtime), COCO → groups
  execute.rs     Execute the plan, journal, undo
  pipeline.rs    Steps, progress, cancellation
  gui.rs         egui GUI
```

## Flow

1. **Scan**: image files recursively, excluding the own target folders and `.tidyframe`.
2. **Analysis** (parallel, thread count from the resource budget):
   - BLAKE3 over the file content (cached by path + size + modification time).
   - Decode the image, perceptual hash on a downscaled copy (dHash 64 bit). Decoding errors → `errors` (German: `fehler`).
3. **Plan**: same BLAKE3 → exact duplicates (one original stays, the rest → `_duplicates_2_delete`, German: `_duplikate_2_delete`). Hamming distance ≤ threshold → `similar_to_review` (German: `aehnlich_zum_pruefen`), only the non-originals.
4. **Execute** (not in a dry run): `rename` within the same folder tree (same drive, content stays unchanged), size is verified after the move, one journal line per move. The file's subfolder below the chosen folder is kept: `102APPLE/IMG.JPG` goes to `similar_to_review/102APPLE/IMG.JPG`.
5. **Undo**: replay the journal backwards.

## Resource sliders

The slider (1–100 %) yields a `Budget`:

- Threads = `max(1, round(cores × percent))`, rayon pool, adjustable during a run via an atomic value (workers check before each file batch whether they may still be active).
- Batch size scales with the RAM share.
- GPU share (since v0.2) limits AI inference.

The monitor (`sysinfo`, GPU via NVML if available) reports the total load and the share of the own process every second.

## Dependencies (licenses compatible with MIT/Apache-2.0)

`eframe/egui`, `rfd` (dialog), `clap`, `walkdir`, `rayon`, `blake3`, `image`, `sysinfo`, `serde/serde_json`, `anyhow`, `nvml-wrapper` (optional at runtime). Czkawka: license still to be checked; so far only ideas are taken over (hash stages, dHash similarity), no code.

## Stage cascade: rough and fast first, finer only when unclear

Each stage decides what it can decide with certainty; only the unclear rest goes to the next, more expensive stage. Each stage appears in the log with numbers.

| Stage | Check | Cost | Decides |
|-------|-------|------|---------|
| 1 | File size + hash of start and end (128 KB) | very cheap, no decoding | Unique files are certainly not exact duplicates |
| 2 | Full hash (BLAKE3) only for hits from stage 1 | read the file | Exact duplicates; copies are not decoded afterwards |
| 3 | Decode the image, rough 64-bit hash (only originals and unique files) | expensive | Distance ≤ threshold/2: surely similar; > threshold×2: surely different |
| 4 | Fine 256-bit hash only for the unclear pairs in between | expensive, but rare | Distance ≤ threshold×4 bits: similar |
| 5 | Subject (only with `--by-class` or the switch in the GUI), only images that would otherwise stay | expensive (AI), result cached | Person ≥ 0.30 → people; otherwise best group ≥ 0.45 and ≥ 2 % of the image area; otherwise it stays |

Results of every stage are cached; a new run skips whatever is already known.

Planned along the same pattern (v0.3 and later):

- **People**: small YOLO model at low resolution for all images. Clearly a person (high score) or clearly none (very low score) is decided at once; only the grey zone goes to a larger model or a higher resolution. This keeps the high recall without checking all images expensively.
- **Topics (CLIP)**: compute the image vector once; if the distance to the best topic is clearly larger than to the second best, it is decided, otherwise a finer check with higher resolution or multiple crops.
- **HEIC**: read the embedded preview first (rough), full decoding only when needed.

## ML (v0.2)

ONNX Runtime via the `ort` crate with `load-dynamic`: `onnxruntime.dll` is only loaded when the subject stage starts, and the program also runs without it. Model and DLL are placed next to the EXE in `models/`, ship with the installer and never go into Git (`tools/fetch_model.ps1` downloads them with SHA-256 verification). Reason for the dynamic loading: the prebuilt static libraries of `ort` require an MSVC newer than 14.41.

Subject detection: YOLOX-S (Apache-2.0, not Ultralytics/AGPL), input 640×640 letterbox, output 8400×85 with grid decoding. The 80 COCO classes are mapped to people (person), vehicles (bicycle…boat), animals (bird…giraffe) and food (banana…cake); everything else is “no subject”. One session per worker (ONNX Runtime needs `&mut`), number of sessions and cores per session from the CPU slider; the RAM slider and cancellation work as in the other stages. With `--features gpu` (DirectML DLL required) one session on the GPU; the GPU slider inserts pauses between images (duty cycle, live). Execution provider: DirectML, otherwise CPU; CUDA later.
