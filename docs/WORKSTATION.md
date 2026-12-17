# Handover for testing on the workstation

Status: v0.2.0 (Windows x64). This document lists what to do and what to check there.

## Install or build

- Ready-made: `TidyFrame-Setup-0.2.0.exe` from the release (no administrator rights) or the ZIP with `tidyframe.exe`.
- Build it yourself: Rust (stable) and a linker. On the development machine `stable-x86_64-pc-windows-gnullvm` with LLVM-MinGW was used; `cargo build --release` also works with the MSVC Build Tools. The installer is built with `tools\build_installer.bat` (Inno Setup 6, Python with Pillow for the graphics).

## Test procedure (only with copies, never with the originals or the iPhone backup)

1. **Copy** a folder with a few thousand photos.
2. Start `tidyframe.exe` and drag the copy onto the window, then click “Analyze”: it changes nothing.
3. Look at the result (tiles, preview, log). “Sort” moves files into `_duplicates_2_delete`, `similar_to_review`, `errors`. “Undo last run” brings everything back.
4. Console: `tidyframe.exe <folder> --verbose` shows the same load display.

## What to check on the workstation

- **Thresholds**: Is the split into “surely similar / unclear / different” right (`--threshold`, default 6)? The stages are described in `docs/ARCHITECTURE.md`.
- **CPU slider**: Does TidyFrame use all logical cores at 100 %? More than 64 cores (Windows processor groups) is untested.
- **GPU display**: So far only the first NVIDIA device or the Windows counter (PDH) is shown. Multiple GPUs are untested.
- **RAM slider**: Limits the amount of image data loaded at the same time.
- **Content groups** (`--by-class` or the “Group by content” switch): Are the groups right for real photos? Test with 600 random iPhone photos: 14 groups (documents and screens clean, food mostly right), about half the images stay without a sure group, 16 s on a GTX 1060. Thresholds in `src/groups.rs` (`SURE`, `SERIES`), words and topics in `tools/clip/labels.tsv`.
- **Speed**: Measure images per second (shown in the progress) on large real collections; so far only a synthetic set with 1666 images (about 4 s).

## Not included yet (see docs/ROADMAP.md)

HEIC decoding (iPhone photos stay where they are for now, also for content groups), watch mode.

## Files

- Log: `<folder>\.tidyframe\log.txt`, journal and cache in the same `.tidyframe` folder.
- Language: English is the default, German via the DE switch or `--lang de`.
