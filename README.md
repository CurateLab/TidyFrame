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
- Trockenlauf, Journal, „Letzten Lauf rückgängig“, Cache (fortsetzbar)
- Es wird nie gelöscht, nur verschoben, Größe bzw. Hash werden geprüft
- GUI mit CPU/RAM/GPU in Prozent und Regler „TidyFrame darf verwenden“ (Rechenkerne live änderbar)
- Deutsch/Englisch (Oberfläche und Ordnernamen)

Geplant für v0.2: Personenerkennung (YOLO), Themen per CLIP, HEIC, GPU über ONNX Runtime, Installer. Siehe [Fahrplan](docs/ROADMAP.md).

## Benutzung

```powershell
tidyframe.exe                         # Oberfläche
tidyframe.exe D:\Fotos                # Trockenlauf: zeigt nur, was passieren würde
tidyframe.exe D:\Fotos --apply        # wirklich verschieben
tidyframe.exe D:\Fotos --undo         # letzten Lauf rückgängig
tidyframe.exe D:\Fotos --limit 50 --lang en --threshold 6
```

Ordner kann auch per Drag-and-Drop auf das Fenster gezogen werden.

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
