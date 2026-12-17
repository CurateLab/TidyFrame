# Models

The files here are not in Git. `tools\fetch_model.ps1` downloads them and verifies the SHA-256,
`tools\build_installer.bat` calls the script and packs everything into `{app}\models\`.

| File | Purpose | Source | License | SHA-256 |
|------|---------|--------|---------|---------|
| `yolox_s.onnx` | Subjects (COCO-80 → people, animals, vehicles, food) | [YOLOX 0.1.1rc0](https://github.com/Megvii-BaseDetection/YOLOX/releases/tag/0.1.1rc0), Megvii | Apache-2.0 | `c5c2d13e…998063` |
| `onnxruntime.dll` | ONNX Runtime 1.24.4 with DirectML (GPU, falls back to CPU), loaded at runtime | NuGet [Microsoft.ML.OnnxRuntime.DirectML 1.24.4](https://www.nuget.org/packages/Microsoft.ML.OnnxRuntime.DirectML/1.24.4), Microsoft | MIT (`onnxruntime-LICENSE.txt`, `onnxruntime-ThirdPartyNotices.txt`) | `e7eedec6…97bff40` |
| `DirectML.dll` | DirectML 1.15.4, GPU backend for any vendor | NuGet [Microsoft.AI.DirectML 1.15.4](https://www.nuget.org/packages/Microsoft.AI.DirectML/1.15.4), Microsoft | Microsoft redistributable (`DirectML-LICENSE.txt`, `DirectML-ThirdPartyNotices.txt`) | `9c9e6d82…4e92da1` |

Search order: environment variables `TIDYFRAME_MODEL` and `ORT_DYLIB_PATH`, then `models\` next to
the EXE, then `models\` in the project folder. If something is missing, only the subject stage is skipped.

The GPU is used by default (feature `gpu`, DirectML). If no GPU can be used, TidyFrame logs a warning and
runs the model on the CPU. 1.24.4 is the newest ONNX Runtime release that ships DirectML.
