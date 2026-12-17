# Roadmap

- **v0.1.0**: Core (scan, hash, duplicates, similar, errors), dry run, journal/undo, cache, CLI, GUI with load gauges and sliders, DE/EN, Windows build, installer (Inno Setup), GitHub release.
- **v0.2.0**: Subjects (people, animals, vehicles, food) with YOLOX-S via ONNX Runtime ✅
- **v0.2.5**: GPU via ONNX Runtime + DirectML in the installer (done).
- **v0.3.0**: Automatic content groups with CLIP and a choice dialog ✅ (replaces YOLOX-S); GPU default 80 %.
- **v0.3.1**: Check for updates (on click), one-click install of a new version, icon embedded in the EXE; builds published in the public repo TidyFrame-releases ✅
- **v0.4.0**: Culling: sort out technically unusable photos (blurred, shaken, badly exposed, misfires) with a criteria dialog and a review view (tick / cross, J/Y/N, zoom); camera RAW via the embedded preview ✅. Similar images without chains (one folder per original), content groups on by default with analysis depth and person before place, timeline, clickable chart legend, reset to defaults ✅
- **later**: HEIC.
- **later (culling)**: closed eyes. Needs a face detector plus an eye-state classifier that runs locally via ONNX Runtime and whose licence allows shipping (candidates to check: a small face detector such as YuNet/SCRFD, MIT/Apache, plus an eye-open/closed classifier trained on an openly licensed set like CEW). Not built in yet because no model with a clear licence was at hand; a half solution would sort out good photos. Also later: sharpness measured on the detected face instead of the sharpest region, ranking within a burst.
- **later**: Watch mode.

Note: The earlier Python tool (README/SKILL) was not at the given path when the project started; the requirements come from the user's description. Details such as thresholds will be adjusted when comparing with the old tool.
