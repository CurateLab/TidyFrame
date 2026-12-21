# Requirements

Status: project start. Source: the user's specifications and lessons from the earlier Python tool.
Priority: **M** = must (v0.1), **S** = should (v0.2), **K** = could (later).

## Scope

| ID | Requirement | Prio |
|----|-------------|------|
| R-01 | Programming language Rust, a single program (`tidyframe.exe`) | M |
| R-02 | Standalone and offline: no cloud, no Claude or Python runtime, no telemetry | M |
| R-03 | Goal: sort as fast as possible (parallel, cache, only necessary work) | M |
| R-04 | Responsive GUI that never freezes while working and adapts to window size and DPI | M |
| R-05 | Additionally a CLI for scripts and automation | M |
| R-06 | Windows 10/11 x64 first; keep the code platform-neutral | M |
| R-07 | Installer following the user's convention (Inno Setup, no admin, uninstall entry) | S |

## Invocation and input

| ID | Requirement | Prio |
|----|-------------|------|
| A-01 | Folder path as CLI parameter | M |
| A-02 | Folder via drag and drop onto the window and onto the EXE | M |
| A-03 | Folder selection dialog in the GUI | M |
| A-04 | In-place sorting into subfolders of the chosen folder; the original subfolder structure is kept below each target folder, except for similar images and content groups, which lie flat in one folder each | M |
| A-05 | Recursive reading of images; own target folders and `.tidyframe` are skipped | M |
| A-06 | Watch mode: monitor an inbox folder and sort new images automatically | K |

## Performance and resources

| ID | Requirement | Prio |
|----|-------------|------|
| P-01 | GUI permanently shows the PC load in percent: CPU, RAM, GPU (as far as readable) | M |
| P-02 | Slider “TidyFrame may use” in percent (CPU cores, RAM budget, GPU share); takes effect immediately, also during a run | M |
| P-03 | Separate display: load of the whole PC and TidyFrame's share | M |
| P-04 | Parallel batch processing (thread pool of the size allowed by the slider) | M |
| P-05 | Cache (path, size, modification time → hash): unchanged files are never read again | M |
| P-06 | GPU acceleration for image analysis (ONNX Runtime: CUDA/DirectML) with CPU fallback | S |
| P-07 | Progress: step, counter, percent, images/s, time left, current file | M |

## Sorting

| ID | Requirement | Prio |
|----|-------------|------|
| S-01 | Duplicates always by content, never by name | M |
| S-02 | Exact duplicates (hash) → `_duplicates_2_delete` (German: `_duplikate_2_delete`) | M |
| S-03 | Similar images (perceptual hash) → `similar_to_review` (German: `aehnlich_zum_pruefen`) | M |
| S-04 | Broken/unreadable files → `errors` (German: `fehler`) | M |
| S-05 | Content groups found from the images themselves (no predefined classes to enter), chosen and renamed by the user after the analysis → `subjects/<group>` (German: `motive/<gruppe>`) | S |
| S-06 | Topic sorting locally via CLIP into topic folders | S |
| S-07 | HEIC/HEIF readable without the Windows extension | S |
| S-08 | Folder convention: `_2_delete` = safe to delete; `_to_review` (German: `_zum_pruefen`) = the user reviews it | M |
| S-09 | Folder names switchable English / German | M |

## Safety and procedure

| ID | Requirement | Prio |
|----|-------------|------|
| V-01 | Never delete, only move; the original is preserved, content verified by hash | M |
| V-02 | Dry run: shows the plan, changes nothing | M |
| V-03 | Journal of every move; “Undo” for the last run | M |
| V-04 | Restartable: an interrupted run resumes via cache/journal | M |
| V-05 | No name collisions: identical target names are numbered | M |
| V-06 | Tests only with copies, never on real backups | M |
| V-07 | No personal data, tokens or local paths in the repo or in screenshots | M |

## Quality

| ID | Requirement | Prio |
|----|-------------|------|
| Q-01 | Automated tests for the core (hash, similarity, planner, moving, journal) | M |
| Q-02 | CI on GitHub (build, test, clippy, fmt) | M |
| Q-03 | README with current screenshots (demo data) under `docs/images/` | M |
| Q-04 | Branch names `xxx/yyy` for pull requests (local hook) | M |
