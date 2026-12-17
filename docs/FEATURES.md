# Features

Status: ✅ available (v0.2) · 🔜 planned v0.3 · 💡 idea

| Feature | Status | Note |
|---------|--------|------|
| CLI `tidyframe <folder>` with `--dry-run`, `--lang`, `--threads`/`--limit` | ✅ | |
| GUI with folder selection, drag and drop, progress | ✅ | egui, responsive |
| Gauges for CPU / RAM / GPU / disk, colored by load | ✅ | GPU via NVML or Windows counters (all vendors) |
| Log viewer with filter, copy, save | ✅ | also `.tidyframe/log.txt` |
| RAM limit for image data | ✅ | slider in percent |
| Slider “share for TidyFrame” in percent | ✅ | controls threads and batch size, can be changed live |
| Stage cascade: rough and fast first, finer only when unclear | ✅ | see architecture |
| Exact duplicates (BLAKE3) | ✅ | full hash only for hits from the quick check |
| Similar images (perceptual hash, adjustable threshold) | ✅ | |
| Detect broken files | ✅ | |
| Dry run, journal, undo | ✅ | |
| Move all to root (flatten subfolders, remove empty ones) | ✅ | 0.2.2 |
| Hash cache, resumable | ✅ | `.tidyframe/` in the target folder |
| English/German (UI and folder names) | ✅ | |
| Automatic content groups (CLIP via ONNX Runtime), chosen and renamed in a dialog after the analysis | ✅ | 0.3.0; `--by-class` / GUI switch; the model ships with the installer, not in the repo |
| Topics via CLIP | 🔜 | local, offline |
| HEIC decoding without the Windows extension | 🔜 | until then only hash duplicates |
| GPU inference (DirectML, any vendor; CPU fallback) | ✅ | 0.2.5; the AI stage about 5× faster on a GTX 1060 |
| Check for updates (only on click) and one-click install (SHA-256 checked, silent setup, restart) | ✅ | 0.3.1; `--check-update`; source: public repo TidyFrame-releases |
| Program icon embedded in the EXE, version in the title and `--version` | ✅ | 0.3.1 |
| Watch mode | 💡 | |
| Installer (Inno Setup) | ✅ | |

## Folder layout (English / German)

| Purpose | English (default) | German (`--lang de`) |
|---------|-------------------|----------------------|
| Exact duplicates, safe to delete | `_duplicates_2_delete` | `_duplikate_2_delete` |
| Similar, review yourself | `similar_to_review` | `aehnlich_zum_pruefen` |
| Broken | `errors` | `fehler` |
| Content groups (optional) | `subjects/<group>`, e.g. `subjects/documents`, `subjects/food` | `motive/<gruppe>`, e.g. `motive/dokumente`, `motive/essen` |
| Topics | `topics/<name>` | `themen/<Name>` |
