# TidyFrame

Offline-Foto-Sortierer in Rust. Findet Duplikate nach **Inhalt** (nie nach Namen), ähnliche Bilder und defekte Dateien und sortiert sie in Unterordner. Alles lokal, ohne Cloud, ohne Python.

![TidyFrame: Oberfläche mit Leistungsanzeige und Regler](docs/images/gui.png)

*Oberfläche mit Demo-Daten: PC-Auslastung in Prozent und Regler, wie viel TidyFrame davon nutzen darf. Breites Fenster: zwei Spalten.*

![Schmales Fenster: einspaltig](docs/images/gui-schmal.png)

*Schmales Fenster: einspaltig, Balken und Regler nutzen die volle Breite.*

## Funktionen (v0.1)

- Exakte Duplikate (BLAKE3) → `_duplikate_2_delete` (sicher löschbar)
- Ähnliche Bilder (Perceptual Hash) → `aehnlich_zum_pruefen` (selbst sichten)
- Defekte Dateien → `fehler`
- Auf Wunsch nach Motiv: Menschen, Tiere, Fahrzeuge, Essen → `motive/personen`, `motive/tiere`, `motive/fahrzeuge`, `motive/essen` (lokales KI-Modell YOLOX-S, offline; Bilder ohne klares Motiv bleiben liegen)
- Zwei Schritte in der Oberfläche: Ordner wählen startet sofort die Analyse (verändert nichts), „Sortieren“ verschiebt dann in die Ordner. Dazu Journal, „Letzten Lauf rückgängig“, Cache (fortsetzbar)
- Es wird nie gelöscht, nur verschoben, Größe bzw. Hash werden geprüft
- GUI mit runden Gauges für CPU, RAM, GPU (jede Marke über Windows-Zähler) und Datenträger, je nach Last grün/gelb/rot; innen blau der Anteil von TidyFrame
- Regler „TidyFrame darf verwenden“ für CPU (Rechenkerne live), RAM (Limit für gleichzeitig geladene Bilddaten) und GPU (wirkt bei der KI-Analyse ab v0.2)
- Protokoll-Fenster: jede Entscheidung mit Grund, filterbar, kopier- und speicherbar; zusätzlich `.tidyframe/log.txt` im Ordner
- Deutsch/Englisch (Oberfläche und Ordnernamen)

Geplant für v0.2: Themen per CLIP, HEIC, GPU über ONNX Runtime (DirectML). Siehe [Fahrplan](docs/ROADMAP.md).

## Benutzung

```powershell
tidyframe.exe                         # Oberfläche
tidyframe.exe D:\Fotos                # Trockenlauf: zeigt nur, was passieren würde
tidyframe.exe D:\Fotos --apply        # wirklich verschieben
tidyframe.exe D:\Fotos --undo         # letzten Lauf rückgängig
tidyframe.exe D:\Fotos --by-class     # zusätzlich Motive erkennen (Trockenlauf; mit --apply verschieben)
tidyframe.exe D:\Fotos --limit 50 --lang de --threshold 6 --verbose   # Protokoll auf stderr
tidyframe.exe D:\Fotos --gui --start  # Oberfläche öffnen und sofort Plan erstellen
```

In der Konsole zeigt TidyFrame ein Live-Dashboard (farbige Balken für CPU, RAM, GPU, Datenträger, Stufe, Fortschritt, Restzeit) und die wichtigsten Protokollzeilen.

Ordner kann auch per Drag-and-Drop auf das Fenster gezogen werden.

## English

TidyFrame is an offline photo sorter written in Rust. It finds exact duplicates by content (never by name), similar images and broken files, and sorts them into subfolders (`_duplicates_2_delete`, `similar_to_review`, `errors`). Nothing is ever deleted, only moved; in the GUI choosing a folder starts the analysis at once (it changes nothing) and the “Sort” button then moves the findings; there is also a journal and an undo. The GUI and the console show live gauges for CPU, RAM, GPU and disk, a slider sets how much of the PC TidyFrame may use, and a log viewer explains every decision. Analysis works in stages: cheap checks first, exact checks only for unclear cases. English is the default; use `--lang de` (or the language switch in the GUI) for German folder names and messages.

```powershell
tidyframe.exe D:\Photos                     # dry run
tidyframe.exe D:\Photos --apply             # really move
tidyframe.exe D:\Photos --undo               # undo the last run
```

## Installer

Der Installer (Inno Setup, ohne Administratorrechte, Deutsch und Englisch) liegt im Release als `TidyFrame-Setup-<Version>.exe`. Selbst bauen: `tools\build_installer.bat` (braucht [Inno Setup 6](https://jrsoftware.org/isinfo.php) und Python mit Pillow für die Grafiken).

## Bauen

Rust-Toolchain und ein C-Linker nötig (MSVC Build Tools oder LLVM-MinGW mit Toolchain `stable-x86_64-pc-windows-gnullvm`).

```powershell
cargo test
cargo build --release
```

## Dokumentation

[Anforderungen](docs/REQUIREMENTS.md) · [Funktionen](docs/FEATURES.md) · [Architektur](docs/ARCHITECTURE.md) · [Fahrplan](docs/ROADMAP.md)

## Branch-Namen

Branches heißen `xxx/yyy` (klein, zweistufig, z. B. `feat/personen`). Geprüft vom lokalen Hook; einmalig `tools\git_hooks_einrichten.bat` ausführen.

## Lizenz

MIT
