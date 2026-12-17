# Übergabe für den Test auf der Workstation

Stand: v0.1.0 (Windows x64). Dieses Dokument sagt, was dort zu tun und zu prüfen ist.

## Installieren oder bauen

- Fertig: `TidyFrame-Setup-0.1.0.exe` aus dem Release (ohne Administratorrechte) oder die ZIP mit `tidyframe.exe`.
- Selbst bauen: Rust (stable) und ein Linker. Auf dem Entwicklungsrechner lief `stable-x86_64-pc-windows-gnullvm` mit LLVM-MinGW; mit den MSVC Build Tools geht auch `cargo build --release`. Der Installer entsteht mit `tools\build_installer.bat` (Inno Setup 6, Python mit Pillow für die Grafiken).

## Testablauf (nur mit Kopien, nie mit dem Original oder dem iPhone-Backup)

1. Einen Ordner mit einigen tausend Fotos **kopieren**.
2. `tidyframe.exe` starten, Kopie ins Fenster ziehen: Die Analyse startet sofort und verändert nichts.
3. Ergebnis ansehen (Kacheln, Vorschau, Protokoll). „Sortieren“ verschiebt in `_duplicates_2_delete`, `similar_to_review`, `errors`. „Undo last run“ holt alles zurück.
4. Konsole: `tidyframe.exe <Ordner> --verbose` zeigt dieselbe Auslastungsanzeige.

## Was auf der Workstation geprüft werden soll

- **Schwellen**: Stimmt die Aufteilung „sicher ähnlich / unklar / verschieden“ (`--threshold`, Standard 6)? Die Stufen sind in `docs/ARCHITECTURE.md` beschrieben.
- **CPU-Regler**: Nutzt TidyFrame bei 100 % alle logischen Kerne? Bei mehr als 64 Kernen (Windows-Prozessorgruppen) ist das ungetestet.
- **GPU-Anzeige**: Gezeigt wird bisher nur das erste NVIDIA-Gerät oder der Windows-Zähler (PDH). Mehrere GPUs sind ungetestet.
- **RAM-Regler**: Wirkt auf die Menge gleichzeitig geladener Bilddaten.
- **Tempo**: Bilder pro Sekunde (Anzeige im Fortschritt) auf großen echten Sammlungen messen; bisher nur ein synthetischer Satz mit 1666 Bildern (rund 4 s).

## Noch nicht enthalten (siehe docs/ROADMAP.md)

HEIC-Dekodierung (iPhone-Fotos bleiben vorerst liegen), Personenerkennung (YOLO), Themen (CLIP), GPU-Inferenz über ONNX Runtime, Watch-Modus.

## Dateien

- Protokoll: `<Ordner>\.tidyframe\log.txt`, Journal und Cache im selben Ordner `.tidyframe`.
- Sprache: Englisch ist Standard, Deutsch über den DE-Schalter oder `--lang de`.
