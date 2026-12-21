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
  classify.rs    Content fingerprint per image (CLIP ViT-B/32 image encoder via ONNX Runtime)
  groups.rs      Automatic content groups: topics from the built-in vocabulary, series via k-means
  raw.rs         Camera RAW: embedded JPEG previews (TIFF IFDs / SubIFDs, otherwise JPEG marker walk)
  quality.rs     Culling measurements (sharpness, motion, exposure) and verdicts
  review.rs      Review view (tiles, large view, background decoding, marks → moves)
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
4. **Execute** (not in a dry run): `rename` within the same folder tree (same drive, content stays unchanged), size is verified after the move, one journal line per move. The file's subfolder below the chosen folder is kept (`102APPLE/IMG.JPG` goes to `errors/102APPLE/IMG.JPG`), except for similar images and content groups: they lie directly in `similar_to_review` and `subjects/<group>`. Undo removes folders it leaves empty.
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
| 5 | Content groups (only with `--by-class` or the switch in the GUI), only images that would otherwise stay | expensive (AI), embedding cached | Topic probability ≥ 0.6 → that topic; unsure images: k-means, a uniform cluster (mean similarity ≥ 0.8) joins the topic of its centre; groups smaller than max(3, n/200) are dropped |

| Culling (only with `--cull` or the dialog) | Measurements on the decoded image (during stage 3, or for cached images afterwards) | cheap once decoded; cached | Unusable photos → `rejected/<reason>`; they are never the original of a similar set |

Results of every stage are cached; a new run skips whatever is already known.

## Culling (v0.4)

Only measurements, no model. The image (for RAW files the largest embedded preview) is scaled once to 1536 px on the long side (stage 3 computes the coarse and fine hash, the measurements and the review preview all from this one reduction: shrinking a 24-megapixel photo costs far more than decoding it; 154 NEFs: 14.2 s → 5.6 s), converted to grey and cut into 64 px tiles; tiles whose gradient (RMS) is below 3 grey levels count as sky or noise and are left out.

- **Sharpness**: Laplacian RMS per tile; the photo's value is the mean of its best 1 % of tiles (at least 3). So the sharpest region decides; a subject in focus in front of a deliberately blurred background is kept.
- **Edge steepness**: second / first derivative in the sharpest 5 % of tiles (≈ 1 / edge width, independent of contrast).
- **Motion**: the same ratio per direction (0°, 45°, 90°, 135°); directions with little gradient are left out, so stripes and horizons do not count as smear. Softest / steepest direction = balance.
- **Exposure**: histogram: 1st/99th percentile, share of pixels ≥ 250.

Verdict (normal strictness; loose ×0.8, strict ×1.25 on the sharpness limits): misfire if the brightness spread is < 6 or the brightest 1 % is < 12; underexposed if the brightest 1 % is < 45; overexposed if ≥ 50 % of the pixels are blown out; blurred if the sharpest region is < 10, or < 16 with edge steepness < 0.88; such a photo counts as shaken when its balance is < 0.68.

Calibration: 436 Nikon Z 6II NEFs of a holiday (154 kept and 282 sorted out by LightCraft's sharpness/series check). Normal strictness sorts out 9 of them, all visibly blurred or shaken at 50 % (e.g. a moving baby, a shaken photo in front of a white tree, a scene of pure bokeh); portraits with a soft background stay. LightCraft's 282 were mostly burst duplicates or measured on the whole image; TidyFrame leaves series to “similar images”.

Moves: the review marks become the plan (`Review::moves`): kept → `selected`, sorted out → `rejected/<reason>` (`by_hand` if the user rejected a photo the measurement found usable). Journal and undo as for every move.

Planned along the same pattern (v0.3 and later):

- **People**: small YOLO model at low resolution for all images. Clearly a person (high score) or clearly none (very low score) is decided at once; only the grey zone goes to a larger model or a higher resolution. This keeps the high recall without checking all images expensively.
- **Topics (CLIP)**: compute the image vector once; if the distance to the best topic is clearly larger than to the second best, it is decided, otherwise a finer check with higher resolution or multiple crops.
- **HEIC**: read the embedded preview first (rough), full decoding only when needed.

## ML (v0.2)

ONNX Runtime via the `ort` crate with `load-dynamic`: `onnxruntime.dll` is only loaded when the subject stage starts, and the program also runs without it. Model and DLL are placed next to the EXE in `models/`, ship with the installer and never go into Git (`tools/fetch_model.ps1` downloads them with SHA-256 verification). Reason for the dynamic loading: the prebuilt static libraries of `ort` require an MSVC newer than 14.41.

Content groups: CLIP ViT-B/32 image encoder (OpenAI CLIP, MIT; fp16 ONNX export of Xenova/clip-vit-base-patch32), input 224×224 (shortest side, centre crop, CLIP normalisation, EXIF orientation applied), output a 512-dimensional vector that is cached as f16/base64. The vocabulary (`tools/clip/labels.tsv`, about 180 words in about 20 topics) is embedded as CLIP text vectors (`src/clip_labels.bin`, built by `tools/clip/make_labels.py`). Per image the word probabilities (softmax, scale 100) are summed per topic. Sessions: on the GPU (DirectML) three sessions while the CPU workers decode; on the CPU the cores are split. The GPU slider inserts pauses between images (duty cycle, live). The analysis lists the groups; in the GUI the user ticks and renames them, and “Sort” passes exactly those files (`Config::groups`), so sorting does not search again.
