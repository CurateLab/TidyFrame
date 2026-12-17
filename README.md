# TidyFrame

Offline photo sorter written in Rust. Finds duplicates by **content** (never by name), similar images and broken files, and sorts them into subfolders. Everything runs locally, without cloud, without Python.

![TidyFrame: GUI with load gauges and sliders](docs/images/gui.png)

*GUI with demo data: PC load in percent and sliders for how much of it TidyFrame may use. Wide window: two columns.*

![Narrow window: single column](docs/images/gui-schmal.png)

*Narrow window: single column, bars and sliders use the full width.*

## Features (v0.2)

- Exact duplicates (BLAKE3) → `_duplicates_2_delete` (safe to delete)
- Similar images (perceptual hash) → `similar_to_review` (review them yourself)
- Broken files → `errors`
- Optionally by content → `subjects/<group>`: automatic content groups (local AI model CLIP ViT-B/32, offline): every image is compared with a built-in vocabulary bundled into topics such as documents, screens, food, electronics, people, children, animals, vehicles, nature, beach; a topic becomes a group only if enough photos match it surely. After the analysis you tick the groups to keep and can rename them; images without a sure group stay where they are
- Two steps in the GUI: choose a folder (nothing starts by itself), “Analyze” shows what would happen without changing anything, “Sort” then moves the findings into the folders. Plus a journal, “Undo last run” and a cache (resumable)
- “Move all to root”: pulls every photo and video out of all subfolders into the chosen folder and removes the empty subfolders, to sort again from scratch (other files and hidden folders stay; undo works)
- Nothing is ever deleted, only moved; size or hash is verified
- GUI with round gauges for CPU, RAM, GPU (any vendor via Windows counters) and disk, green/yellow/red depending on load; the inner blue part is TidyFrame's share
- Slider “TidyFrame may use” for CPU (cores, live), RAM (limit for image data loaded at the same time) and GPU (applies to the AI analysis)
- Log viewer: every decision with its reason, filterable, can be copied and saved; additionally `.tidyframe/log.txt` in the folder
- English and German (UI and folder names). English is the default; use `--lang de` (or the language switch in the GUI) for German messages and the German folder names `_duplikate_2_delete`, `aehnlich_zum_pruefen`, `fehler`, `motive/<gruppe>` (e.g. `motive/dokumente`, `motive/essen`)

Since 0.2.5 the AI stage runs on the GPU (DirectML, any vendor; CPU fallback), by default up to 80 %. Since 0.3.0 the groups are found from the image content (CLIP). Planned: HEIC. See the [roadmap](docs/ROADMAP.md).

## Usage

```powershell
tidyframe.exe                         # GUI
tidyframe.exe D:\Photos               # dry run: only shows what would happen
tidyframe.exe D:\Photos --apply       # really move
tidyframe.exe D:\Photos --undo        # undo the last run
tidyframe.exe D:\Photos --flatten     # dry run: move all photos/videos from subfolders back up
tidyframe.exe D:\Photos --flatten --apply  # ... and remove the empty subfolders (undo works)
tidyframe.exe D:\Photos --by-class    # also find content groups (dry run; --apply moves all groups found)
tidyframe.exe D:\Photos --limit 50 --lang de --threshold 6 --verbose   # log on stderr
tidyframe.exe D:\Photos --gui --start # open the GUI and create the plan right away
```

In the console TidyFrame shows a live dashboard (colored bars for CPU, RAM, GPU, disk, stage, progress, time left) and the most important log lines.

A folder can also be dragged and dropped onto the window.

Analysis works in stages: cheap checks first, exact checks only for unclear cases (see [architecture](docs/ARCHITECTURE.md)).

## Installer

The installer (Inno Setup, no administrator rights, English and German) is attached to the release as `TidyFrame-Setup-<version>.exe`. To build it yourself: `tools\build_installer.bat` (needs [Inno Setup 6](https://jrsoftware.org/isinfo.php) and Python with Pillow for the graphics).

## Building

Requires the Rust toolchain and a C linker (MSVC Build Tools or LLVM-MinGW with the toolchain `stable-x86_64-pc-windows-gnullvm`).

```powershell
cargo test
cargo build --release
```

## Documentation

[Requirements](docs/REQUIREMENTS.md) · [Features](docs/FEATURES.md) · [Architecture](docs/ARCHITECTURE.md) · [Roadmap](docs/ROADMAP.md)

## Branch names

Branches are named `xxx/yyy` (lowercase, two levels, e.g. `feat/personen`). Checked by the local hook; run `tools\git_hooks_einrichten.bat` once.

## License

MIT
