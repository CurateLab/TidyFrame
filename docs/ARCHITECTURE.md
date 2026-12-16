# Architektur

Ein Cargo-Projekt, Bibliothek (`src/lib.rs`) plus Binary (`src/main.rs`). Die Bibliothek enthält die ganze Logik und kennt keine GUI. CLI und GUI sind dünne Schichten.

```
src/
  main.rs        Einstieg: ohne Argument GUI, mit Ordner CLI
  lib.rs
  config.rs      Optionen, Sprache, Ordnernamen
  resources.rs   Systemmonitor (CPU/RAM/GPU %) und Ressourcen-Budget (Regler)
  scan.rs        Dateien finden, Bildtypen erkennen
  hashing.rs     BLAKE3, Perceptual Hash (dHash), Cache
  plan.rs        Aus Analyse einen Verschiebeplan bauen
  execute.rs     Plan ausführen, Journal, Rückgängig
  pipeline.rs    Schritte, Fortschritt, Abbruch
  gui.rs         egui-Oberfläche
```

## Ablauf

1. **Scan**: rekursiv Bilddateien, eigene Zielordner und `.tidyframe` ausgenommen.
2. **Analyse** (parallel, Thread-Zahl aus dem Ressourcen-Budget):
   - BLAKE3 über den Dateiinhalt (Cache nach Pfad+Größe+Änderungszeit).
   - Bild dekodieren, verkleinert Perceptual Hash (dHash 64 Bit). Dekodierfehler → `fehler`.
3. **Plan**: gleiche BLAKE3 → exakte Duplikate (ein Original bleibt, Rest → `_duplikate_2_delete`). Hamming-Abstand ≤ Schwelle → `aehnlich_zum_pruefen` (nur die Nicht-Originale).
4. **Ausführen** (nicht im Trockenlauf): `rename` im selben Ordnerbaum (gleiches Laufwerk, Inhalt bleibt unverändert), Größe wird nach dem Verschieben geprüft, Journal-Zeile pro Verschiebung.
5. **Rückgängig**: Journal rückwärts abspielen.

## Ressourcen-Regler

Der Regler (1–100 %) ergibt ein `Budget`:

- Threads = `max(1, round(Kerne × Prozent))`, rayon-Pool, im Lauf per atomarem Wert nachstellbar (Worker prüfen vor jedem Datei-Batch, ob sie noch aktiv sein dürfen).
- Batch-Größe skaliert mit dem RAM-Anteil.
- GPU-Anteil (ab v0.2) begrenzt die Inferenz-Batchgröße.

Der Monitor (`sysinfo`, GPU via NVML wenn vorhanden) liefert jede Sekunde die Gesamtauslastung und den Anteil des eigenen Prozesses.

## Abhängigkeiten (Lizenzen kompatibel mit MIT/Apache-2.0)

`eframe/egui`, `rfd` (Dialog), `clap`, `walkdir`, `rayon`, `blake3`, `image`, `sysinfo`, `serde/serde_json`, `anyhow`, `nvml-wrapper` (optional zur Laufzeit). Czkawka: Lizenz noch zu prüfen; bisher werden nur Ideen übernommen (Hash-Stufen, dHash-Ähnlichkeit), kein Code.

## ML (v0.2)

ONNX Runtime über die `ort`-Crate; Modelle (YOLO, CLIP) liegen neben der EXE im Ordner `models/` und werden bei der Installation mitgeliefert. Execution Provider: CUDA, DirectML, sonst CPU.

