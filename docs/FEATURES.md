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
| Similar images (perceptual hash, adjustable threshold) | ✅ | 0.4.0: every pair confirmed by the fine hash, no chains, flat images excluded; since 0.4.5 all in one folder without subfolders |
| Detect broken files | ✅ | |
| Dry run, journal, undo | ✅ | |
| Move all to root (flatten subfolders, remove empty ones) | ✅ | 0.2.2 |
| Hash cache, resumable | ✅ | `.tidyframe/` in the target folder |
| English/German (UI and folder names) | ✅ | |
| Light (default), dark or like Windows, seventeen colour themes; the photo area of the review stays dark | ✅ | button “Design”, `F12` for the next, kept in `%APPDATA%\TidyFrame\appearance.json` |
| Automatic content groups (CLIP via ONNX Runtime), chosen and renamed in a dialog after the analysis | ✅ | 0.3.0; `--by-class` / GUI switch; the model ships with the installer, not in the repo |
| Sort out unusable photos (culling): blurred (sharpest region, so bokeh stays), shaken (directional smear), badly under-/overexposed, misfires; criteria and strictness selectable, reason and measured value in the log | ✅ | 0.4.0; `--cull`, `--cull-level`, `--cull-only`; dialog before the analysis |
| Review view: tiles plus a large view, green tick / red cross per photo, J/Y keep, N sort out, Space toggle (all go on to the next photo; 0.4.1), arrow keys, Ctrl + wheel zoom up to full resolution, H/D view brighter/darker (display only), threshold sliders that re-judge at once (manual marks stay), photos upright; “Finish review” moves into `verwendet` / `aussortiert/<grund>` | ✅ | 0.4.0; images decoded in the background, small previews cached in `.tidyframe/thumbs` |
| Camera RAW (NEF, DNG, ARW, CR2, …) via the embedded JPEG preview | ✅ | 0.4.0; also for duplicates, similar images and content groups; RAW + JPEG of the same shot are never “similar” |
| Closed eyes, facial expression | 💡 | needs a face and eye model, see roadmap |
| Topics via CLIP | 🔜 | local, offline |
| HEIC decoding without the Windows extension | 🔜 | until then only hash duplicates |
| GPU inference (DirectML, any vendor; CPU fallback) | ✅ | 0.2.5; the AI stage about 5× faster on a GTX 1060 |
| Check for updates (only on click) and one-click install (SHA-256 checked, silent setup, restart) | ✅ | 0.3.1; `--check-update`; source: public repo TidyFrame-releases |
| Window opens completely inside the display (13 to 27 inch), content in proportion, back into view after a display change | ✅ | Windows only |
| Program icon embedded in the EXE, version in the title and `--version` | ✅ | 0.3.1 |
| Analysis depth for content groups (fast / normal / thorough), person before place | ✅ | 0.4.0; `--detail 1..3`, GUI slider |
| Timeline from folder to review, clickable chart legend, reset to defaults, next step highlighted | ✅ | 0.4.0 |
| Watch mode | 💡 | |
| Installer (Inno Setup) | ✅ | |

## Folder layout (English / German)

| Purpose | English (default) | German (`--lang de`) |
|---------|-------------------|----------------------|
| Exact duplicates, safe to delete | `_duplicates_2_delete` | `_duplikate_2_delete` |
| Similar, review yourself (all in one folder, no subfolders) | `similar_to_review` | `aehnlich_zum_pruefen` |
| Broken | `errors` | `fehler` |
| Unusable (culling), by reason | `rejected/blurred`, `rejected/shaken`, `rejected/too_dark`, `rejected/too_bright`, `rejected/misfire`, `rejected/by_hand` | `aussortiert/unscharf`, `aussortiert/verwackelt`, `aussortiert/zu_dunkel`, `aussortiert/zu_hell`, `aussortiert/fehlausloesung`, `aussortiert/manuell` |
| Kept after the review | `selected` | `verwendet` |
| Content groups (optional) | `subjects/<group>`, e.g. `subjects/documents`, `subjects/food` | `motive/<gruppe>`, e.g. `motive/dokumente`, `motive/essen` |
| Topics | `topics/<name>` | `themen/<Name>` |
