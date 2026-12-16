# Funktionen

Status: ✅ in v0.1 · 🔜 geplant v0.2 · 💡 Idee

| Funktion | Status | Hinweis |
|----------|--------|---------|
| CLI `tidyframe <Ordner>` mit `--dry-run`, `--lang`, `--threads`/`--limit` | ✅ | |
| GUI mit Ordnerwahl, Drag-and-Drop, Fortschritt | ✅ | egui, responsive |
| Gauges CPU / RAM / GPU / Datenträger, nach Last eingefärbt | ✅ | GPU über NVML oder Windows-Zähler (alle Hersteller) |
| Protokoll-Fenster mit Filter, Kopieren, Speichern | ✅ | auch `.tidyframe/log.txt` |
| RAM-Limit für Bilddaten | ✅ | Regler in Prozent |
| Regler „Anteil für TidyFrame“ in Prozent | ✅ | steuert Threads und Batch-Größe, live änderbar |
| Stufen-Kaskade: grob und schnell zuerst, genauer nur bei Unklarheit | ✅ | siehe Architektur |
| Exakte Duplikate (BLAKE3) | ✅ | Voll-Hash nur bei Treffern aus der Schnellprüfung |
| Ähnliche Bilder (Perceptual Hash, einstellbare Schwelle) | ✅ | |
| Defekte Dateien erkennen | ✅ | |
| Trockenlauf, Journal, Rückgängig | ✅ | |
| Hash-Cache, fortsetzbar | ✅ | `.tidyframe/` im Zielordner |
| Deutsch/Englisch (Oberfläche und Ordnernamen) | ✅ | |
| Personenerkennung (YOLO via ONNX Runtime) | 🔜 | Modell wird separat abgelegt, nicht im Repo |
| Themen per CLIP | 🔜 | lokal, offline |
| HEIC-Dekodierung ohne Windows-Erweiterung | 🔜 | bis dahin nur Hash-Duplikate |
| GPU-Inferenz (CUDA/DirectML) | 🔜 | CPU-Fallback |
| Überwachungsmodus | 💡 | |
| Installer (Inno Setup) | 🔜 | |

## Ordnerlayout (Deutsch / Englisch)

| Zweck | Deutsch | Englisch |
|-------|---------|----------|
| Exakte Duplikate, sicher löschbar | `_duplikate_2_delete` | `_duplicates_2_delete` |
| Ähnliche, selbst sichten | `aehnlich_zum_pruefen` | `similar_to_review` |
| Defekt | `fehler` | `errors` |
| Personen | `personen` | `people` |
| Themen | `themen/<Name>` | `topics/<name>` |
