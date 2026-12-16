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

## Stufen-Kaskade: erst grob und schnell, nur bei Unklarheit genauer

Jede Stufe entscheidet, was sie sicher entscheiden kann; nur der unklare Rest geht in die nächste, teurere Stufe. Jede Stufe steht im Protokoll mit Zahlen.

| Stufe | Prüfung | Kosten | Entscheidet |
|-------|---------|--------|-------------|
| 1 | Dateigröße + Hash von Anfang und Ende (128 KB) | sehr billig, kein Dekodieren | Einzelstücke sind sicher keine exakten Duplikate |
| 2 | Voll-Hash (BLAKE3) nur bei Treffern aus Stufe 1 | Datei lesen | exakte Duplikate; Kopien werden danach nicht mehr dekodiert |
| 3 | Bild dekodieren, grober 64-Bit-Hash (nur Originale und Einzelstücke) | teuer | Abstand ≤ Schwelle/2: sicher ähnlich; > Schwelle×2: sicher verschieden |
| 4 | Feiner 256-Bit-Hash nur für die unklaren Paare dazwischen | teuer, aber selten | Abstand ≤ Schwelle×4 Bit: ähnlich |

Ergebnisse jeder Stufe liegen im Cache; ein neuer Lauf überspringt, was schon bekannt ist.

Geplant nach demselben Muster (v0.2):

- **Personen**: kleines YOLO-Modell mit niedriger Auflösung für alle Bilder. Eindeutig Person (hoher Wert) oder eindeutig keine (sehr niedriger Wert) wird sofort entschieden; nur der Graubereich geht an ein größeres Modell oder höhere Auflösung. So bleibt der hohe Recall, ohne alle Bilder teuer zu prüfen.
- **Themen (CLIP)**: Bild-Vektor einmal berechnen; ist der Abstand zum besten Thema deutlich größer als zum zweitbesten, ist es entschieden, sonst feinere Prüfung mit größerer Auflösung oder Mehrfach-Ausschnitten.
- **HEIC**: zuerst eingebettete Vorschau lesen (grob), volle Dekodierung nur bei Bedarf.

## ML (v0.2)

ONNX Runtime über die `ort`-Crate; Modelle (YOLO, CLIP) liegen neben der EXE im Ordner `models/` und werden bei der Installation mitgeliefert. Execution Provider: CUDA, DirectML, sonst CPU.

