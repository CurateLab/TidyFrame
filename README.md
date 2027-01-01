# TidyFrame

Offline photo sorter written in Rust. Finds duplicates by **content** (never by name), similar images and broken files, and sorts them into subfolders. Everything runs locally, without cloud, without Python.

![TidyFrame after an analysis: groups found, results, PC load](docs/images/gui.png)

*After “Analyze” (demo pictures): the groups TidyFrame found by itself and what would be moved. Nothing has been changed yet.*

![The same window in the dark mode with the menu Design open](docs/images/gui-dark.png)

*Seventeen colour themes, each light and dark: button “Design”, or `F12` for the next one.*

## What TidyFrame does

TidyFrame tidies up a folder of photos (for example an old phone backup) so that you only have to look at what matters. You choose a folder; TidyFrame looks at every image and proposes where it belongs:

| Finding | How it is recognised | Folder (English / German) |
|---|---|---|
| **Exact copies** | Same content byte for byte (BLAKE3 hash), no matter the file name. The oldest file (on a tie the one with the shortest path) stays, the copies are moved | `_duplicates_2_delete` / `_duplikate_2_delete` |
| **Similar images** | Nearly the same picture (perceptual hash, every pair confirmed by a fine 256-bit hash): edited, resized or burst shots. No chains: each picture is only grouped with pictures similar to the original itself, and plain or empty-looking images (sky, black frames) are never “similar” | `similar_to_review` / `aehnlich_zum_pruefen`, all side by side in one folder |
| **Broken files** | The image cannot be decoded | `errors` / `fehler` |
| **Unusable photos** (optional, culling) | Measured, no AI: nowhere sharp (the sharpest region counts, so a subject in focus in front of a deliberately blurred background stays), smeared in one direction (shaken), badly under- or overexposed, misfires (nearly one colour, black, no content). Every verdict with its measured value in the log. You review every photo afterwards | `rejected/<reason>` / `aussortiert/<grund>`, e.g. `aussortiert/unscharf`; the photos you keep after the review: `selected` / `verwendet` |
| **Content groups** (optional) | A local AI model (CLIP) looks at each image and recognises what it shows. Topics such as documents and receipts, screenshots, food, electronics, people, children, animals, vehicles, nature, beach become groups by themselves when enough photos match them. A person in the picture counts more than the place: a child on the beach goes to children, not to beach. **Analysis depth** (fast / normal / thorough) sets how closely the AI looks: thorough also checks the whole image and its edges, so people off-centre are found more reliably (about 4× slower). On by default. You decide which groups to keep and how they are called | `subjects/<group>` / `motive/<gruppe>` |
| Everything else | Unique pictures without a sure group | stays where it is |

How it works for you:

1. **Choose a folder.** Nothing starts by itself.
2. **Analyze.** A dialog asks what should be judged: similar images, content groups, and which criteria for unusable photos (blurred, shaken, too dark, too bright, misfire) at which strictness (loose, normal, strict). TidyFrame only shows what it would do: counts, example pictures (original next to copy) and every decision with its reason in the log. No file is touched.
3. **Review** (when unusable photos are searched): every photo as a tile on the left, the chosen one large on the right, each marked with a green tick (keep) or a red cross (sort out). TidyFrame sets the first mark, you decide: arrow keys move, **J** or **Y** keeps, **N** sorts out, Space toggles (all three go on to the next photo), the mouse wheel scrolls the tiles, a click on the mark switches it. Ctrl + mouse wheel zooms into the photo (the full-size camera preview is loaded), dragging moves it, a double click switches between the whole photo and 100 %. **H** / **D** (or the slider below the photo) show it brighter or darker, to check a deliberately dark or bright photo; only the view changes. **Adjust thresholds …** opens sliders for every criterion (with this photo's measured value next to each); the marks change at once, photos you marked yourself keep your choice, and the next analysis uses the same thresholds. Photos are shown upright (EXIF orientation); the files are not changed. **Finish review** moves the kept photos into `verwendet` and the others into `aussortiert/<grund>`.
4. **Choose the groups.** Tick the content groups you want and rename them if you like (e.g. “documents” → “Receipts 2024”).
5. **Sort.** The files are moved into the folders. **Nothing is ever deleted**; every move is written to a journal, and “Undo last run” puts everything back.

More tools:

- **Move all to root** pulls every photo and video out of all subfolders back into the chosen folder and removes the empty folders, to sort again from scratch (undo works).
- **Check for updates** asks for a newer version only when you click it; **Install now** downloads it, checks its SHA-256 checksum, installs it and restarts TidyFrame.

![A newer version was found: install it with one click](docs/images/gui-update.png)

*“Check for updates” found a newer version: “Install now” or open the download page.*

## Features

- Camera RAW files (Nikon NEF, DNG, ARW, CR2, …): TidyFrame uses the JPEG preview the camera embedded in the file (for a Nikon Z 6II the full 6048×4024 preview); the raw data is never touched.
- Runs completely offline on your PC: no cloud, no account, no Python. The only network access is “Check for updates”, and only when you click it.
- Fast in stages: cheap checks first, exact checks only for unclear cases; results are cached, so a second run is quick and an interrupted run continues.
- AI analysis on the GPU (DirectML, any vendor), with a CPU fallback.
- Load gauges for CPU, RAM, GPU and disk; sliders decide how much of the PC TidyFrame may use (by default CPU 75 %, GPU 80 %). A history chart of the last 5 minutes: click a signal in the legend to hide or show it, double-click to see only that one.
- A timeline shows every stage from choosing the folder to “Review”: what has run, what is running and what is still open; it stays after the run. The next step (Choose folder → Analyze → Sort) is highlighted.
- **Reset to defaults** puts all settings back (similarity 6, groups on, analysis depth normal, CPU 75 %, RAM 25 %, GPU 80 %).
- Log viewer: every decision with its reason, filterable, can be copied and saved; additionally `.tidyframe/log.txt` in the folder.
- Light and dark in seventeen colour themes (Graphite, Instrument, Steel blue, Windows 11, Monochrome, Petrol, Arctic, One Dark Pro, Harbor, Islands, Flow, Mint, Blue, Gold, Coral, Plum, Nova; Flow also moves softly); TidyFrame starts light, “Like Windows” follows the setting of Windows. The choice is kept.
- English and German (UI and folder names); switch with EN/DE or `--lang de`.
- Command line with a live dashboard for scripts.
- The window opens completely visible on displays from 13 to 27 inch, its content scales in proportion, and it comes back into view after a display change (Windows).
- Version shown in the title; the program icon is embedded in the EXE.

Planned: HEIC (iPhone photos in HEIC format stay where they are for now). See the [roadmap](docs/ROADMAP.md).

## Download

Installers and portable ZIPs are published in the public repository [wikischwemler-ops/TidyFrame-releases](https://github.com/wikischwemler-ops/TidyFrame-releases/releases/latest). TidyFrame's update check also looks there.

## Usage

```powershell
tidyframe.exe                         # GUI
tidyframe.exe D:\Photos               # dry run: only shows what would happen
tidyframe.exe D:\Photos --apply       # really move
tidyframe.exe D:\Photos --undo        # undo the last run
tidyframe.exe D:\Photos --flatten     # dry run: move all photos/videos from subfolders back up
tidyframe.exe D:\Photos --flatten --apply  # ... and remove the empty subfolders (undo works)
tidyframe.exe D:\Photos --by-class    # also find content groups (dry run; --apply moves all groups found)
tidyframe.exe D:\Photos --cull       # also find unusable photos (dry run; reasons and values in the log)
tidyframe.exe D:\Photos --cull --cull-level 1 --cull-only blur,shake   # loose, only blurred and shaken
tidyframe.exe D:\Photos --cull --apply --cull-move-kept   # move: unusable → rejected/<reason>, the rest → selected
tidyframe.exe D:\Photos --gui --start --cull   # GUI: analyse right away and open the review
tidyframe.exe D:\Photos --limit 50 --lang de --threshold 6 --verbose   # log on stderr
tidyframe.exe D:\Photos --gui --start --by-class  # open the GUI and analyse right away
tidyframe.exe D:\Photos --by-class --detail 3     # analysis depth: 1 fast, 2 normal (default), 3 thorough
tidyframe.exe --check-update          # ask whether a newer version exists
tidyframe.exe --version
```

In the console TidyFrame shows a live dashboard (colored bars for CPU, RAM, GPU, disk, stage, progress, time left) and the most important log lines.

A folder can also be dragged and dropped onto the window.

Analysis works in stages: cheap checks first, exact checks only for unclear cases (see [architecture](docs/ARCHITECTURE.md)).

## Installer

The installer (Inno Setup, no administrator rights, English and German) is published as `TidyFrame-Setup-<version>.exe` in [TidyFrame-releases](https://github.com/wikischwemler-ops/TidyFrame-releases/releases). Release checklist: upload it there too, otherwise the update check does not see the version. To build it yourself: `tools\build_installer.bat` (needs [Inno Setup 6](https://jrsoftware.org/isinfo.php) and Python with Pillow for the graphics).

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
