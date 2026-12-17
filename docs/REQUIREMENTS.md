# Anforderungen

Stand: Projektstart. Quelle: Vorgaben des Nutzers und Erkenntnisse aus dem früheren Python-Tool.
Priorität: **M** = muss (v0.1), **S** = soll (v0.2), **K** = kann (später).

## Rahmen

| ID | Anforderung | Prio |
|----|-------------|------|
| R-01 | Programmiersprache Rust, ein einzelnes Programm (`tidyframe.exe`) | M |
| R-02 | Standalone und offline: keine Cloud, keine Claude- oder Python-Laufzeit, keine Telemetrie | M |
| R-03 | Ziel: so schnell wie möglich sortieren (parallel, Cache, nur nötige Arbeit) | M |
| R-04 | Responsive GUI, die beim Arbeiten nie einfriert und sich an Fenstergröße und DPI anpasst | M |
| R-05 | Zusätzlich CLI für Skripte und Automatisierung | M |
| R-06 | Windows 10/11 x64 zuerst; Code plattformneutral halten | M |
| R-07 | Installer nach Nutzer-Konvention (Inno Setup, ohne Admin, Deinstallationseintrag) | S |

## Aufruf und Eingabe

| ID | Anforderung | Prio |
|----|-------------|------|
| A-01 | Ordnerpfad als CLI-Parameter | M |
| A-02 | Ordner per Drag-and-Drop auf Fenster und auf die EXE | M |
| A-03 | Ordnerauswahl-Dialog in der GUI | M |
| A-04 | Sortierung in-place in Unterordnern des gewählten Ordners | M |
| A-05 | Rekursives Einlesen der Bilder; eigene Zielordner und `.tidyframe` werden übersprungen | M |
| A-06 | Überwachungsmodus: Eingangsordner beobachten und neue Bilder automatisch sortieren | K |

## Leistung und Ressourcen

| ID | Anforderung | Prio |
|----|-------------|------|
| P-01 | GUI zeigt dauerhaft die PC-Auslastung in Prozent: CPU, RAM, GPU (soweit auslesbar) | M |
| P-02 | Regler „TidyFrame darf verwenden“ in Prozent (CPU-Kerne, RAM-Budget, GPU-Anteil); wirkt sofort und auch im Lauf | M |
| P-03 | Anzeige getrennt: Auslastung des gesamten PCs und Anteil von TidyFrame | M |
| P-04 | Parallele Batch-Verarbeitung (Thread-Pool in der vom Regler erlaubten Größe) | M |
| P-05 | Cache (Pfad, Größe, Änderungszeit → Hash): unveränderte Dateien werden nie erneut gelesen | M |
| P-06 | GPU-Beschleunigung für Bildanalyse (ONNX Runtime: CUDA/DirectML) mit CPU-Fallback | S |
| P-07 | Fortschritt: Schritt, Zähler, Prozent, Bilder/s, Restzeit, aktuelle Datei | M |

## Sortierung

| ID | Anforderung | Prio |
|----|-------------|------|
| S-01 | Duplikate immer nach Inhalt, nie nach Namen | M |
| S-02 | Exakte Duplikate (Hash) → `_duplikate_2_delete` | M |
| S-03 | Ähnliche Bilder (Perceptual Hash) → `aehnlich_zum_pruefen` | M |
| S-04 | Defekte/unlesbare Dateien → `fehler` | M |
| S-05 | Personenerkennung mit hoher Empfindlichkeit (YOLO; Ziel ~56/57 Recall, Fehlalarme sind ok) → `motive/personen`; dazu Tiere, Fahrzeuge, Essen | S |
| S-06 | Themensortierung lokal per CLIP in Themenordner | S |
| S-07 | HEIC/HEIF lesbar ohne Windows-Erweiterung | S |
| S-08 | Ordner-Konvention: `_2_delete` = sicher löschbar; `_zum_pruefen` = Nutzer sichtet selbst | M |
| S-09 | Ordnernamen umschaltbar Deutsch / Englisch | M |

## Sicherheit und Ablauf

| ID | Anforderung | Prio |
|----|-------------|------|
| V-01 | Nie löschen, nur verschieben; Original bleibt erhalten, Inhalt hash-geprüft | M |
| V-02 | Trockenlauf: zeigt den Plan, ändert nichts | M |
| V-03 | Journal jeder Verschiebung; „Rückgängig“ für den letzten Lauf | M |
| V-04 | Wieder startbar: abgebrochener Lauf setzt per Cache/Journal fort | M |
| V-05 | Keine Namenskollisionen: bei gleichem Zielnamen wird nummeriert | M |
| V-06 | Tests nur mit Kopien, nie an echten Sicherungen | M |
| V-07 | Keine persönlichen Daten, Tokens oder lokalen Pfade im Repo und in Screenshots | M |

## Qualität

| ID | Anforderung | Prio |
|----|-------------|------|
| Q-01 | Automatische Tests für Kern (Hash, Ähnlichkeit, Planer, Verschieben, Journal) | M |
| Q-02 | CI auf GitHub (Build, Test, clippy, fmt) | M |
| Q-03 | README mit aktuellen Screenshots (Demo-Daten) unter `docs/images/` | M |
| Q-04 | Bei Pull Requests Branch-Namen `xxx/yyy` (lokaler Hook) | M |
