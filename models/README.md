# Models

The files here are not in Git. `tools\fetch_model.ps1` downloads them and verifies the SHA-256,
`tools\build_installer.bat` calls the script and packs everything into `{app}\models\`.

| File | Purpose | Source | License | SHA-256 |
|------|---------|--------|---------|---------|
| `yolox_s.onnx` | Subjects (COCO-80 → people, animals, vehicles, food) | [YOLOX 0.1.1rc0](https://github.com/Megvii-BaseDetection/YOLOX/releases/tag/0.1.1rc0), Megvii | Apache-2.0 | `c5c2d13e…998063` |
| `onnxruntime.dll` | ONNX Runtime 1.32.0, CPU, loaded at runtime | [onnxruntime-win-x64-1.32.0.zip](https://github.com/microsoft/onnxruntime/releases/tag/v1.32.0), Microsoft | MIT (`onnxruntime-LICENSE.txt`, `onnxruntime-ThirdPartyNotices.txt`) | `348c3d29…75f042` |

Search order: environment variables `TIDYFRAME_MODEL` and `ORT_DYLIB_PATH`, then `models\` next to
the EXE, then `models\` in the project folder. If something is missing, only the subject stage is skipped.

GPU (build with `--features gpu`): put the DirectML variant of ONNX Runtime here instead of the CPU DLL
(NuGet `Microsoft.ML.OnnxRuntime.DirectML`, `onnxruntime.dll` + `DirectML.dll`).
