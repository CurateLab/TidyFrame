# Modelle

Die Dateien hier liegen nicht im Git. `tools\fetch_model.ps1` lädt sie und prüft die SHA-256,
`tools\build_installer.bat` ruft das Skript auf und packt alles nach `{app}\models\`.

| Datei | Zweck | Quelle | Lizenz | SHA-256 |
|-------|-------|--------|--------|---------|
| `yolox_s.onnx` | Motive (COCO-80 → Menschen, Tiere, Fahrzeuge, Essen) | [YOLOX 0.1.1rc0](https://github.com/Megvii-BaseDetection/YOLOX/releases/tag/0.1.1rc0), Megvii | Apache-2.0 | `c5c2d13e…998063` |
| `onnxruntime.dll` | ONNX Runtime 1.32.0, CPU, wird zur Laufzeit geladen | [onnxruntime-win-x64-1.32.0.zip](https://github.com/microsoft/onnxruntime/releases/tag/v1.32.0), Microsoft | MIT (`onnxruntime-LICENSE.txt`, `onnxruntime-ThirdPartyNotices.txt`) | `348c3d29…75f042` |

Suchreihenfolge: Umgebungsvariablen `TIDYFRAME_MODEL` bzw. `ORT_DYLIB_PATH`, dann `models\` neben
der EXE, dann `models\` im Projektordner. Fehlt etwas, wird nur die Motiv-Stufe übersprungen.

GPU (Build mit `--features gpu`): statt der CPU-DLL die DirectML-Variante von ONNX Runtime
(NuGet `Microsoft.ML.OnnxRuntime.DirectML`, `onnxruntime.dll` + `DirectML.dll`) hier ablegen.
